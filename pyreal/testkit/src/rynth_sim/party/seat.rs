//! One player at their client: a real client on a thread of its own, following a script. The
//! script acts as the player's hands do, through the client's own requests; it reads what the
//! player would see (the chat, the trade window, who is in view).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;

use pyreal_client_contract::UiRequest;
use pyreal_client_runtime::frame_hook::{FrameHook, HookFrame, PluginQueryAnswer, SessionRequest};
use pyreal_client_runtime::travel::{TravelAllow, TravelRequest, TravelTarget};
use pyreal_plugin_host::automation::Ask;
use pyreal_primitives::time::LocalTime;
use pyreal_primitives::ObjectId;
use serde_json::{json, Value};

use super::super::{build_app, clock, server_addr, RunPaths, Scenario, SIM_HOST, SIM_PORT};
use super::navigate::Navigating;
use super::script::{Act, Player, Until, Way};

/// The client's requests go by this name of the world.
pub const WORLD: &str = "Sim";

/// A step for a client: what the server sent it, and what the server told of everyone.
#[derive(Debug)]
pub struct Frame {
    pub t: f64,
    pub datagrams: Vec<(u8, Vec<u8>)>,
    pub facts: Arc<Vec<Value>>,
    /// Everyone is in the world: the scripts begin.
    pub begin: bool,
}

/// What a client answers a step with.
#[derive(Debug, Default)]
pub struct Done {
    pub datagrams: Vec<(u8, Vec<u8>)>,
    pub console: Vec<String>,
    /// Events for the record, each with its `kind`.
    pub events: Vec<Value>,
    pub in_world: bool,
    /// Its script has no step left.
    pub finished: bool,
    /// Why it cannot go on.
    pub failed: Option<String>,
}

/// Who sits here.
#[derive(Debug, Clone)]
pub struct Seat {
    pub player: Player,
    pub account: String,
    pub folder: PathBuf,
    pub policy: Option<String>,
    pub paths: RunPaths,
    pub seed: u64,
    /// Everyone's object id, by name.
    pub ids: BTreeMap<String, u32>,
}

/// The trade window, as the player sees it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Window {
    open: bool,
    partner: String,
    /// Each side: item, class, stack.
    mine: Vec<(u32, u32, u32)>,
    theirs: Vec<(u32, u32, u32)>,
    i_accepted: bool,
    they_accepted: bool,
}

/// What the client shows this frame, and what the script asks of the next.
#[derive(Debug, Default)]
struct Shared {
    chat: Vec<String>,
    window: Window,
    seen: Vec<u32>,
    /// Items in the packs, not worn: item, class, stack.
    pack: Vec<(u32, u32, u32)>,
    combat: bool,
    in_world: bool,
    asks: Vec<UiRequest>,
    session: Vec<SessionRequest>,
    walk_to: Option<TravelTarget>,
    navigating: Option<Navigating>,
}

/// The plugin host's hook, watched, with the script's requests put in after it.
#[derive(Debug)]
struct Eyes {
    inner: Box<dyn FrameHook>,
    shared: Rc<RefCell<Shared>>,
    walks: u64,
}

impl FrameHook for Eyes {
    fn step(&mut self, frame: &mut HookFrame<'_>) {
        let mut s = self.shared.borrow_mut();
        if let Some(n) = s.navigating.as_mut() {
            n.follow(frame.travel);
            if let Some(ask) = n.ask.take() {
                frame.travel(ask);
            }
        }
        s.chat.extend(frame.chat.iter().map(|m| m.body.clone()));
        let before = frame.printed().len();
        self.inner.step(frame);
        s.chat
            .extend(frame.printed()[before..].iter().map(|m| m.body.clone()));
        let stack =
            |w: &pyreal_client_model::Weenie| u32::from(w.pwd.stack_size.unwrap_or(1)).max(1);
        let t = frame.view.trade();
        let side = |rows: &[pyreal_client_contract::view::TradeRow]| {
            rows.iter()
                .map(|r| {
                    frame
                        .world
                        .weenie(r.item)
                        .map_or((r.item.0, 0, 0), |w| (r.item.0, w.pwd.wcid, stack(w)))
                })
                .collect()
        };
        s.window = Window {
            // A trade the partner closed leaves its window up, empty and with no partner.
            open: t.open && t.partner.is_some(),
            partner: t.partner_name.clone(),
            mine: side(&t.self_rows),
            theirs: side(&t.partner_rows),
            i_accepted: t.accepted,
            they_accepted: t.partner_accepted,
        };
        s.combat = frame.view.combat_mode() != pyreal_client_contract::combat_mode::NONCOMBAT;
        s.in_world = frame.session.phase
            == pyreal_client_runtime::frame_hook::SessionPhase::InWorld
            && !frame.session.portal_space
            && frame.places.player().is_some();
        s.seen.clear();
        s.pack.clear();
        let me = frame.world.player;
        for (id, w) in frame.world.tables.weenies.iter() {
            if w.is_player() && !frame.places.out_of_world(id) {
                s.seen.push(id.0);
            }
            let holder = w.pwd.container_id;
            let mine = holder.is_some()
                && (holder == me
                    || holder
                        .and_then(|c| frame.world.weenie(c))
                        .is_some_and(|c| c.pwd.container_id == me));
            if mine && w.pwd.wielder_id.is_none_or(|x| x.0 == 0) {
                s.pack.push((id.0, w.pwd.wcid, stack(w)));
            }
        }
        // The tables keep no order of their own; the script's picks must not depend on it.
        s.pack.sort_unstable();
        for r in std::mem::take(&mut s.asks) {
            frame.request(r);
        }
        for r in std::mem::take(&mut s.session) {
            frame.session_request(r);
        }
        if let Some(to) = s.walk_to.take() {
            self.walks += 1;
            frame.travel(TravelRequest::Go {
                id: self.walks,
                target: to,
                allow: TravelAllow {
                    portals: matches!(to, TravelTarget::Cell(_)),
                    spells: false,
                    items: false,
                    commands: false,
                    drops: true,
                    fall_share: 0.0,
                    ends_when_stuck: false,
                    cross_traps: true,
                    remembers_creatures: true,
                },
            });
        }
    }

    fn plugin_list(&self) -> Option<String> {
        self.inner.plugin_list()
    }

    fn plugin_query(&self, asked: &str) -> Option<PluginQueryAnswer> {
        self.inner.plugin_query(asked)
    }

    fn wants_messages(&self) -> bool {
        self.inner.wants_messages()
    }

    fn wants_ticks(&self) -> bool {
        self.inner.wants_ticks()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self.inner.as_any()
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self.inner.as_any_mut()
    }
}

/// Numbers in an order the seed alone decides (splitmix64).
#[derive(Debug)]
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        usize::try_from(z % (n.max(1) as u64)).unwrap_or(0)
    }
}

/// Where the script stands.
struct Script {
    next: usize,
    /// Since when the step has been waited for.
    from: f64,
    /// What came since then.
    chat: Vec<String>,
    log: Vec<String>,
    facts: Vec<(String, String)>,
    fight: Option<(String, Option<u32>)>,
    fight_next: f64,
    /// Until when, whom, and when the next button is pressed.
    chaos: Option<(f64, String, f64)>,
    /// The seller asked for a trade, and until when this one is kept up.
    invited: bool,
    visit: f64,
    /// Items this step already put in the trade.
    added: Vec<u32>,
    logged_off: bool,
}

/// Seconds without a word of portal space before a player counts as in the world.
const PORTAL_ENDS: f64 = 3.0;

/// Seconds a random buyer keeps one trade open, and the classes it pays with.
const VISIT: f64 = 25.0;
const MONEY: [u32; 2] = [273, 20630];

/// Seconds between two blows of a `fight`.
const FIGHT_EACH: f64 = 2.0;

fn say(line: String) -> UiRequest {
    UiRequest::ChatLine {
        text: line,
        window: 0,
    }
}

/// Play `seat` until the steps stop coming.
pub fn play(seat: &Seat, steps: &Receiver<Frame>, answers: &Sender<Done>) {
    if let Err(why) = sit(seat, steps, answers) {
        let _ = answers.send(Done {
            failed: Some(why),
            ..Done::default()
        });
    }
}

#[allow(clippy::too_many_lines)]
fn sit(seat: &Seat, steps: &Receiver<Frame>, answers: &Sender<Done>) -> Result<(), String> {
    let time = clock::SharedTime::default();
    let settings = seat.folder.join("settings");
    let mut app = build_app(
        &seat.paths,
        &settings,
        &seat.player.name,
        &seat.account,
        seat.policy.clone(),
        &time,
        false,
    )?;
    let shared: Rc<RefCell<Shared>> = Rc::default();
    if let Some(host) = app.install_frame_hook(Box::new(super::super::chat::NoHook)) {
        app.install_frame_hook(Box::new(Eyes {
            inner: host,
            shared: shared.clone(),
            walks: 0,
        }));
    }
    let net = pyreal_client_runtime::net::ClientNetwork::new(
        &format!("{SIM_HOST}:{SIM_PORT}"),
        SIM_PORT,
        &seat.account,
        "sim",
        u32::try_from(seat.seed & 0xFFFF_FFFF).unwrap_or(1),
    )
    .map_err(|e| format!("{e:?}"))?;
    app.attach_relay_network(net)
        .map_err(|_| "the client already has a network".to_owned())?;
    // Ready.
    answers.send(Done::default()).map_err(|e| e.to_string())?;

    let mut dice = Dice(seat.seed);
    let mut script = Script {
        next: 0,
        from: 0.0,
        chat: Vec::new(),
        log: Vec::new(),
        facts: Vec::new(),
        fight: None,
        fight_next: 0.0,
        chaos: None,
        invited: false,
        visit: 0.0,
        added: Vec::new(),
        logged_off: false,
    };
    let mut link = true;
    let mut begun = false;
    // When it was last out of the world or in portal space, whose tunnel outlasts the teleport.
    let mut portal_at = 0.0_f64;
    let mut window = Window::default();
    let mut last_log: Option<(u64, String)> = None;
    while let Ok(f) = steps.recv() {
        let t = f.t;
        time.set(t);
        let mut done = Done::default();
        if let Some(net) = app.network_mut() {
            for (port, bytes) in f.datagrams {
                if link {
                    net.feed(&bytes, server_addr(port), LocalTime(t));
                }
            }
        }
        if !app.frame() {
            // Logging off ends a client that came up to play one character.
            done.events
                .push(json!({"kind": "client", "text": "The client ended."}));
            done.finished = true;
            done.in_world = true;
            if !script.logged_off {
                done.failed = Some("the client shut itself down".into());
            }
            loop {
                if answers.send(std::mem::take(&mut done)).is_err() || steps.recv().is_err() {
                    return Ok(());
                }
                done.finished = true;
                done.in_world = true;
            }
        }
        let out = app
            .network_mut()
            .map(|n| n.take_outgoing())
            .unwrap_or_default();
        if link {
            done.datagrams = out
                .into_iter()
                .map(|(bytes, to)| (u8::from(to.port() == SIM_PORT + 1), bytes))
                .collect();
        }
        for line in std::mem::take(&mut shared.borrow_mut().chat) {
            let line = plain(&line);
            script.invited |= line.contains("Open a trade with the seller");
            if line.starts_with("In Portal Space") {
                portal_at = t;
                continue;
            }
            done.events.push(json!({"kind": "chat", "text": line}));
            script.chat.push(line);
        }
        if let Some(n) = pyreal_client::plugins::host_mut(&mut app).and_then(|h| h.automation()) {
            for text in new_lines(n.engine.log().lines(), &mut last_log) {
                done.events.push(json!({"kind": "log", "text": text}));
                script.log.push(text);
            }
        }
        let died = f
            .facts
            .iter()
            .any(|f| f["kind"] == "died" && f["who"] == seat.player.name.as_str());
        let here = app
            .world
            .as_ref()
            .and_then(|w| w.character.as_ref())
            .map(|c| c.position());
        if let (Some(n), Some(at)) = (shared.borrow_mut().navigating.as_mut(), here) {
            if let Some(host) = pyreal_client::plugins::host_mut(&mut app) {
                done.events.extend(n.frame(host, &at, died, t));
            }
        }
        script.facts.extend(f.facts.iter().filter_map(|f| {
            Some((
                f.get("who")?.as_str()?.to_owned(),
                f.get("kind")?.as_str()?.to_owned(),
            ))
        }));
        {
            let s = shared.borrow();
            if !s.in_world {
                portal_at = t;
            }
            done.in_world = t - portal_at > PORTAL_ENDS;
            if s.window != window {
                window = s.window.clone();
                let side = |v: &[(u32, u32, u32)]| {
                    v.iter()
                        .map(|(_, c, n)| format!("{c}x{n}"))
                        .collect::<Vec<_>>()
                };
                done.events.push(json!({
                    "kind": "window", "open": window.open, "partner": window.partner,
                    "mine": side(&window.mine), "theirs": side(&window.theirs),
                    "i_accepted": window.i_accepted, "they_accepted": window.they_accepted,
                }));
            }
        }
        if f.begin && !begun {
            begun = true;
            script.from = t;
            script.chat.clear();
            script.log.clear();
            script.facts.clear();
        }
        if begun {
            if let Some(step) = seat.player.steps.get(script.next) {
                let waited = t - script.from;
                let until = step.until.as_deref().map(Until::parse).transpose()?;
                let came = until
                    .as_ref()
                    .is_none_or(|u| holds(u, &script, &shared.borrow(), &window, seat));
                let late = waited >= step.after + step.max_wait;
                if waited >= step.after && (came || late) {
                    if !came {
                        done.events.push(json!({
                            "kind": if step.or_go_on { "script" } else { "stuck" },
                            "text": format!(
                                "step {}: {:.0} s without \"{}\"",
                                script.next + 1, step.max_wait, step.until.as_deref().unwrap_or("")
                            ),
                        }));
                    }
                    done.events.push(json!({
                        "kind": "script",
                        "text": format!("step {}: {} {:?}", script.next + 1, step.say, step.act),
                    }));
                    script.added.clear();
                    for a in &step.act {
                        act(
                            &Act::parse(a)?,
                            seat,
                            &mut script,
                            &shared,
                            &mut app,
                            &mut link,
                            &mut done,
                            t,
                        )?;
                    }
                    script.next += 1;
                    script.from = t;
                    script.chat.clear();
                    script.log.clear();
                    script.facts.clear();
                }
            }
            keep_on(seat, &mut script, &shared, &window, &mut dice, &mut done, t);
        }
        done.finished = begun && script.next >= seat.player.steps.len() && script.chaos.is_none();
        if answers.send(done).is_err() {
            break;
        }
    }
    pyreal_client::plugins::flush(&mut app);
    Ok(())
}

/// A chat line as it reads, without the marks that make a name a link.
fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find("<Tell:").or_else(|| rest.find("<\\Tell>")) {
        out.push_str(&rest[..at]);
        rest = rest[at..].split_once('>').map_or("", |(_, r)| r);
    }
    out.push_str(rest);
    out
}

/// The log's lines after `last`, which moves to the newest.
fn new_lines<'a>(
    lines: impl ExactSizeIterator<Item = &'a pyreal_automation::LogLine>,
    last: &mut Option<(u64, String)>,
) -> Vec<String> {
    const NEWEST: usize = 256;
    let skip = lines.len().saturating_sub(NEWEST);
    let tail: Vec<_> = lines.skip(skip).collect();
    let from = last.as_ref().map_or(0, |(ms, text)| {
        tail.iter()
            .rposition(|l| l.at.unix_ms == *ms && l.text == *text)
            .map_or(0, |i| i + 1)
    });
    if let Some(l) = tail[from..].last() {
        *last = Some((l.at.unix_ms, l.text.clone()));
    }
    tail[from..].iter().map(|l| l.text.clone()).collect()
}

fn holds(u: &Until, script: &Script, s: &Shared, w: &Window, seat: &Seat) -> bool {
    match u {
        Until::Chat(words) => script.chat.iter().any(|l| l.contains(words.as_str())),
        Until::Log(words) => script.log.iter().any(|l| l.contains(words.as_str())),
        Until::Sees(who) => seat.ids.get(who).is_some_and(|id| s.seen.contains(id)),
        Until::TradeOpen => w.open,
        Until::TradeClosed => !w.open,
        Until::Theirs(n) => w.theirs.len() >= *n,
        Until::Mine(n) => w.mine.len() >= *n,
        Until::TheyAccepted => w.open && w.they_accepted,
        Until::IAccepted => w.open && w.i_accepted,
        Until::Combat(on) => s.combat == *on,
        Until::InWorld(on) => s.in_world == *on,
        Until::Navigated => s.navigating.as_ref().is_some_and(Navigating::over),
        Until::Fact(who, kind) => script.facts.iter().any(|(a, b)| a == who && b == kind),
    }
}

#[allow(clippy::too_many_arguments)]
fn act(
    a: &Act,
    seat: &Seat,
    script: &mut Script,
    shared: &Rc<RefCell<Shared>>,
    app: &mut pyreal_client::app::App,
    link: &mut bool,
    done: &mut Done,
    t: f64,
) -> Result<(), String> {
    let id = |who: &str| {
        let who = if who == "self" {
            &seat.player.name
        } else {
            who
        };
        seat.ids
            .get(who)
            .map(|i| ObjectId(*i))
            .ok_or_else(|| format!("no player is called {who}"))
    };
    let mut s = shared.borrow_mut();
    let host = pyreal_client::plugins::host_mut(app);
    match a {
        Act::Say(line) => s.asks.push(say(line.clone())),
        Act::Ra(words) => {
            if let Some(h) = host {
                h.automation_word(words.clone());
            }
        }
        Act::Switch(key, on) => {
            if let Some(h) = host {
                for f in Scenario::features(std::slice::from_ref(key))? {
                    h.ask_automation(Ask::Switch(f, *on));
                }
            }
        }
        Act::Press(hunt) => {
            if let Some(h) = host {
                let said = if *hunt {
                    super::super::press_hunt_key(h)
                } else {
                    super::super::press_patrol_key(h)
                };
                done.events.push(json!({"kind": "script", "text": said}));
            }
        }
        Act::Set(key, value) => {
            if let Some(h) = host {
                h.set_automation_knob(key, value);
            }
        }
        Act::Trade(who) => s.asks.push(UiRequest::Use(id(who)?)),
        Act::Add(class, n) => {
            let free = s.pack.iter().find(|(i, c, have)| {
                c == class
                    && n.is_none_or(|n| n == *have)
                    && !script.added.contains(i)
                    && !s.window.mine.iter().any(|m| m.0 == *i)
            });
            if let Some((item, ..)) = free.copied() {
                let at = s.window.mine.len() + script.added.len();
                script.added.push(item);
                s.asks.push(UiRequest::TradeAddItem {
                    item: ObjectId(item),
                    position: u32::try_from(at).unwrap_or(0),
                });
            } else {
                done.events.push(json!({
                    "kind": "stuck", "text": format!("has no {class} x{n:?} to put in the trade"),
                }));
            }
        }
        Act::Accept => {
            let r = accept(&s.window);
            s.asks.push(r);
        }
        Act::Decline => s.asks.push(UiRequest::TradeDecline),
        Act::Reset => s.asks.push(UiRequest::TradeReset),
        Act::Close => s.asks.push(UiRequest::TradeClose),
        Act::Stance(fight) => {
            if s.combat != *fight {
                s.asks.push(UiRequest::ToggleCombatMode);
            }
        }
        Act::Cast(spell, who) => {
            let who = id(who)?;
            // As a click on the spell bar: the player's own, not a hook's.
            for r in [
                UiRequest::Select(who),
                UiRequest::CastSpell { spell_id: *spell },
            ] {
                let _ = app.run_request(r, pyreal_primitives::LocalTime(t), &mut |_| {});
            }
        }
        Act::Attack(who) => swing(&mut s.asks, id(who)?),
        Act::Fight(whom) => {
            if let Some((who, _)) = whom {
                id(who)?;
            } else {
                s.asks.push(UiRequest::CombatAbortAttack);
            }
            script.fight.clone_from(whom);
            script.fight_next = t;
        }
        Act::Key(way, down) => {
            use pyreal_client_contract::actions::{movement as m, Action};
            let key = match way {
                Way::Forward => m::MOVE_FORWARD,
                Way::Back => m::MOVE_BACKWARD,
                Way::Left => m::TURN_LEFT,
                Way::Right => m::TURN_RIGHT,
            };
            app.inject_action(if *down {
                Action::begin(key)
            } else {
                Action::end(key)
            });
        }
        Act::Go(place) => s.walk_to = Some(TravelTarget::Place(position(place)?)),
        Act::Journey(cell) => {
            s.walk_to = Some(TravelTarget::Cell(pyreal_primitives::CellId(*cell)))
        }
        Act::Navigate(ns, ew, up) => {
            s.navigating = Some(Navigating::new((*ns, *ew, *up), &seat.paths.dats, t)?);
        }
        Act::TakeFellowship => s.asks.push(UiRequest::SetPlayerOption(
            pyreal_client_contract::PlayerOption::FellowshipAutoAcceptRequests,
            true,
        )),
        Act::Fellowship(name) => s.asks.push(UiRequest::FellowshipCreate {
            name: name.clone(),
            share_xp: true,
        }),
        Act::Recruit(who) => s
            .asks
            .push(UiRequest::FellowshipRecruit { target: id(who)? }),
        Act::LeaveFellowship => s.asks.push(UiRequest::FellowshipQuit { disband: false }),
        Act::Link(up) => *link = *up,
        Act::LogOff => {
            script.logged_off = true;
            s.session.push(SessionRequest::LogOff);
        }
        Act::Console(line) => done.console.push(line.replace("{me}", &seat.player.name)),
        Act::Chaos(secs, who) => {
            id(who)?;
            script.chaos = Some((t + secs, who.clone(), t));
        }
    }
    Ok(())
}

fn accept(w: &Window) -> UiRequest {
    UiRequest::TradeAccept {
        displayed_self: w.mine.len(),
        displayed_partner: w.theirs.len(),
    }
}

fn swing(asks: &mut Vec<UiRequest>, who: ObjectId) {
    asks.extend([
        UiRequest::Select(who),
        UiRequest::CombatSetDesiredPower { position: 500 },
        UiRequest::CombatSetAttackHeight { height: 2 },
        UiRequest::CombatEndAttack { height: 2 },
    ]);
}

/// The fight and the chaos under way.
fn keep_on(
    seat: &Seat,
    script: &mut Script,
    shared: &Rc<RefCell<Shared>>,
    window: &Window,
    dice: &mut Dice,
    done: &mut Done,
    t: f64,
) {
    let mut s = shared.borrow_mut();
    if let Some((who, with)) = &script.fight {
        if t >= script.fight_next && s.in_world {
            script.fight_next = t + FIGHT_EACH;
            let target = seat.ids.get(who).copied().unwrap_or(0);
            if !s.combat {
                s.asks.push(UiRequest::ToggleCombatMode);
            } else if s.seen.contains(&target) {
                match with {
                    Some(spell) => {
                        s.asks.push(UiRequest::Select(ObjectId(target)));
                        s.asks.push(UiRequest::CastSpell { spell_id: *spell });
                    }
                    None => swing(&mut s.asks, ObjectId(target)),
                }
            }
        }
    }
    let Some((end, who, at)) = script.chaos.clone() else {
        return;
    };
    if t >= end {
        if window.open {
            s.asks.push(UiRequest::TradeClose);
        }
        script.chaos = None;
        return;
    }
    if t < at || !s.in_world {
        return;
    }
    #[allow(clippy::cast_precision_loss)]
    let wait = 0.1 + dice.below(25) as f64 / 10.0;
    script.chaos = Some((end, who.clone(), t + wait));
    let roll = dice.below(20);
    if !window.open {
        script.visit = t + VISIT;
    }
    let what = if window.open && t >= script.visit {
        s.asks.push(UiRequest::TradeClose);
        "leave"
    } else if window.open {
        match roll {
            0..=6 => {
                let free: Vec<(u32, u32)> = s
                    .pack
                    .iter()
                    .filter(|p| !window.mine.iter().any(|m| m.0 == p.0))
                    .map(|p| (p.0, p.1))
                    .collect();
                // Money more often than rubbish.
                let money: Vec<(u32, u32)> = free
                    .iter()
                    .filter(|p| MONEY.contains(&p.1))
                    .copied()
                    .collect();
                let from = if roll <= 4 && !money.is_empty() {
                    &money
                } else {
                    &free
                };
                if let Some((item, _)) = from.get(dice.below(from.len())).copied() {
                    s.asks.push(UiRequest::TradeAddItem {
                        item: ObjectId(item),
                        position: u32::try_from(window.mine.len()).unwrap_or(0),
                    });
                }
                "add"
            }
            7..=14 => {
                let r = accept(window);
                s.asks.push(r);
                "accept"
            }
            15 => {
                s.asks.push(UiRequest::TradeDecline);
                "decline"
            }
            16 => {
                s.asks.push(UiRequest::TradeReset);
                "reset"
            }
            17 => {
                s.asks.push(UiRequest::TradeClose);
                "close"
            }
            // Accept and pull the money back in the same breath.
            18 => {
                let r = accept(window);
                s.asks.push(r);
                s.asks.push(UiRequest::TradeReset);
                "accept and reset"
            }
            _ => {
                s.asks.push(say(format!("/tell {who}, !buy #1")));
                "buy"
            }
        }
    } else if script.invited {
        script.invited = false;
        if let Some(id) = seat.ids.get(&who) {
            s.asks.push(UiRequest::Use(ObjectId(*id)));
        }
        "trade as asked"
    } else {
        match roll {
            0..=2 => {
                let n = 1 + dice.below(3);
                s.asks.push(say(format!("/tell {who}, !buy #{n}")));
                "buy"
            }
            5 if dice.below(4) == 0 => {
                if let Some(id) = seat.ids.get(&who) {
                    s.asks.push(UiRequest::Use(ObjectId(*id)));
                }
                "trade"
            }
            17 => {
                s.asks.push(say(format!("/tell {who}, !list")));
                "list"
            }
            _ => "wait",
        }
    };
    done.events.push(json!({"kind": "chaos", "text": what}));
}

/// A place as the scenarios write it: `<cell> <x> <y> <z>`.
fn position(text: &str) -> Result<pyreal_primitives::Position, String> {
    let bad = || format!("\"{text}\" is no place");
    let mut words = text.split_whitespace();
    let cell = words
        .next()
        .and_then(|c| u32::from_str_radix(c.trim_start_matches("0x"), 16).ok())
        .ok_or_else(bad)?;
    let mut n = || {
        words
            .next()
            .and_then(|w| w.parse::<f32>().ok())
            .ok_or_else(bad)
    };
    let origin = pyreal_primitives::Vec3::new(n()?, n()?, n()?);
    Ok(pyreal_primitives::Position::new(
        pyreal_primitives::CellId(cell),
        pyreal_primitives::Frame::new(origin, pyreal_primitives::Quat::default()),
    ))
}
