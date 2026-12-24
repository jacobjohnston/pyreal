//! The bot simulator: an emulated Asheron's Call server the real client and its automation engine
//! run against, at real time, any multiple of it, or as fast as the machine allows.
//!
//! A [`Sim`] is the scripted world of [`crate::plugins`] (the real session, object stream, HUD,
//! interaction layer and plugin host, with the server's plain answers) plus a [`World`] that
//! answers the client's attacks, casts, kits and potions the way a server does: monsters that
//! wander, aggro, chase and strike with damage types and resist by the weakness tables, corpses a
//! moment after a death and "Killed by" their killer, the character's vitals regenerating, its
//! death, vitae and the lifestone, fizzles by skill against difficulty, mana, components, busy
//! refusals and range, and a [`Net`] with latency, jitter and lost or late answers.
//!
//! It steps a fixed 30 frames a second of sim time. Every random choice comes from the seed
//! ([`rng`]), and the engine reads the frame clock alone (the plugin host's steady clock), so a
//! seed gives the same run at every [`Speed`]; the speed only paces the steps against the wall
//! clock. Headless tests run at [`Speed::Max`].
//!
//! A [`scenario`] sets a world up, switches features on, runs, and checks outcomes; its
//! [`Report`] counts kills and deaths, heal latency, the longest stall, the time held for the
//! player, items sold and kept, rooms covered and every automation log line with its sim time.
//! [`coverage`] maps each feature, activity and high-impact gap row to its scenarios, and fails
//! when a feature has none. `cargo xtask sim <scenario> [--speed N|max] [--seed S]` runs one.

pub mod coverage;
mod kit;
pub mod net;
pub mod report;
pub mod retail;
pub mod rng;
pub mod scenario;
pub mod scenarios;
pub mod scenarios_arcs;
pub mod scenarios_fights;
pub mod scenarios_hold;
pub mod scenarios_lanes;
pub mod scenarios_metas;
pub mod scenarios_nav;
pub mod scenarios_order;
pub mod scenarios_retail;
pub mod scenarios_travel;
pub mod scenarios_world;
pub mod watch;
pub mod world;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use pyreal_automation::LineKind;
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::Ask;

pub use net::Net;
pub use report::{Check, Logged, Metrics, Report, Room, WALL_START_MS};
pub use scenario::{Activity, Pace, Scenario};
pub use world::{Me, MobKind, MobSpec, Style, World};

use crate::plugins::{PluginRun, ScriptedObject, FRAME_RATE};

/// The component a simulated cast takes when components are counted: Prismatic Taper, its
/// component id and weenie class here. A scenario's tapers carry the class.
pub const TAPER: (u32, u32) = (188, 1625);

/// Spell components the client counts: the catalogue knows the taper, the world asks for
/// components, every buff's formula names the taper, and the pack's tapers are counted under it.
fn components_in_pack(run: &mut PluginRun, objects: &[ScriptedObject]) {
    use pyreal_client_model::magic::{
        ComponentBase, ComponentCatalogue, SPELL_COMPONENTS_REQUIRED,
    };
    let w = run.world_mut();
    w.magic.catalogue = ComponentCatalogue::new(
        [TAPER],
        [(
            TAPER.0,
            ComponentBase {
                name: "Prismatic Taper".into(),
                category: 0,
                icon: 0,
                burn: pyreal_rules::magic::ten_thousandths(1.0),
            },
        )],
    );
    if let Some(q) = w.player_qualities_mut() {
        q.bools
            .get_or_insert_with(Default::default)
            .insert(SPELL_COMPONENTS_REQUIRED, true);
    }
    let me = w.player.map_or(crate::plugins::SCRIPTED_PLAYER, |p| p.0);
    for o in objects
        .iter()
        .filter(|o| o.obj_type & pyreal_rules::weenie::item_type::SPELL_COMPONENTS != 0)
    {
        w.server_says_move_item(
            pyreal_primitives::ObjectId(o.id),
            pyreal_primitives::ObjectId(me),
            0,
            pyreal_primitives::ObjectId(0),
            0,
            true,
            &mut pyreal_client_model::NullSink,
        );
    }
}

/// How fast a run goes against the wall clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Speed {
    /// This many sim seconds a wall second (1.0 is real time).
    Times(f64),
    /// As fast as the machine allows.
    Max,
}

impl Speed {
    /// `max`, or a multiple of real time (`1`, `4`, `0.5`).
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        if s.eq_ignore_ascii_case("max") {
            return Some(Self::Max);
        }
        s.trim_end_matches(['x', 'X'])
            .parse::<f64>()
            .ok()
            .filter(|v| *v > 0.0)
            .map(Self::Times)
    }

    #[must_use]
    pub fn name(self) -> String {
        match self {
            Self::Max => "max".to_owned(),
            Self::Times(v) => format!("{v}x"),
        }
    }
}

/// How a scenario's world starts.
#[derive(Debug, Clone)]
pub struct Spec {
    /// The scenario's name, for its scratch folder.
    pub name: String,
    pub me: Me,
    /// The objects the scripted world starts with: the pack, the vendors, the doors.
    pub objects: Vec<ScriptedObject>,
    /// Where the character stands: map coordinates.
    pub at: (f64, f64),
    /// Files under the settings folder's `automation` folder, by relative path.
    pub files: Vec<(String, String)>,
    pub net: Net,
    /// The heal latency's line, a share of health.
    pub heal_line: f64,
    pub rooms: Vec<Room>,
    /// The scripted run made before the world is entered: heal spells, extra spells.
    pub prepare: Option<fn(PluginRun) -> PluginRun>,
    /// Plugins loaded before the world is entered.
    pub packages: Vec<pyreal_plugin_host::Package>,
    /// The client is on a local bus with other clients ([`Sim::add_peer`]).
    pub bus: bool,
    /// The character's object id.
    pub player_id: u32,
    /// Where the character stands, in place of `at`: indoors, say.
    pub start: Option<pyreal_primitives::Position>,
    /// Real floors and walls, from the retail data.
    pub geometry: Option<crate::plugins::GeometryRef>,
    /// How long every buff lasts, in the spell table and as it lands.
    pub buff_secs: Option<f64>,
}

impl Spec {
    /// A character named Alba at Holtburg's first cell with 400 of each vital and nothing else.
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            me: Me::new("Alba"),
            objects: Vec::new(),
            at: (42.10, 33.60),
            files: Vec::new(),
            net: Net::LOCAL,
            heal_line: 0.6,
            rooms: Vec::new(),
            prepare: None,
            packages: Vec::new(),
            bus: false,
            player_id: crate::plugins::SCRIPTED_PLAYER,
            start: None,
            geometry: None,
            buff_secs: None,
        }
    }
}

/// Another client in the same simulation, on the same local bus: a leader to follow, a client of
/// a several-character set. Its world is the scripted world alone.
#[derive(Debug)]
pub struct Peer {
    pub run: PluginRun,
    dir: pyreal_dat::testing::ScratchDir,
}

/// Which client: the simulation's own, or a peer by its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    Me,
    Peer(usize),
}

/// One simulated run: the client over the scripted world, the server's world, and what is
/// measured.
pub struct Sim {
    pub run: PluginRun,
    pub world: World,
    pub metrics: Metrics,
    pace: Pace,
    scenario: String,
    dir: Option<pyreal_dat::testing::ScratchDir>,
    started: Instant,
    paced_from: f64,
    requests_seen: usize,
    next_summary: f64,
    gap: Option<String>,
    /// Other clients on the bus.
    pub peers: Vec<Peer>,
    /// The requests the client sent, as lines, with their sim time.
    pub sent_at: Vec<(f64, String)>,
    bus: Option<pyreal_plugin_host::LocalBus>,
    /// Each step, one client's character is shown in another's world as object `id`.
    mirrors: Vec<(Who, Who, u32)>,
    /// The combat mode the body last took up, and when the client asked for the one it has.
    stance: (pyreal_client_model::combat::CombatMode, f64),
}

impl std::fmt::Debug for Sim {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sim")
            .field("scenario", &self.scenario)
            .field("now", &self.run.now())
            .finish_non_exhaustive()
    }
}

impl Sim {
    /// The world `spec` describes, entered and ready, at `pace`.
    ///
    /// # Panics
    /// When the scratch settings folder can't be made.
    #[must_use]
    pub fn new(pace: &Pace, spec: Spec) -> Self {
        let dir = pyreal_dat::testing::ScratchDir::new(&format!("sim-{}-{}", spec.name, pace.seed))
            .expect("a scratch folder");
        let auto = dir.path().join("automation");
        std::fs::create_dir_all(&auto).expect("the automation folder");
        for (path, text) in &spec.files {
            let p = auto.join(path);
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent).expect("a settings folder");
            }
            std::fs::write(p, text).expect("a settings file");
        }
        // The war spells and debuffs are cast at their target, as the game's are.
        let mut run = PluginRun::new()
            .with_player_id(spec.player_id)
            .with_creature_targets(&[23, 27]);
        if let Some(secs) = spec.buff_secs {
            run = run.with_buff_duration(secs);
        }
        if spec.me.components_in_pack {
            run = run.with_spell_comps(vec![TAPER.0]);
        }
        if let Some(f) = spec.prepare {
            run = f(run);
        }
        let bus = spec.bus.then(pyreal_plugin_host::LocalBus::new);
        if let Some(b) = &bus {
            run = run.with_peers(Box::new(b.endpoint()));
        }
        for p in &spec.packages {
            run.load(p.clone());
        }
        run.host().set_automation_dir(Some(dir.path().to_owned()));
        run.host().set_automation_wall(Some(WALL_START_MS));
        run.host().set_automation_steady(true);
        run.answer_externally(world::answers);
        if spec.net != Net::LOCAL {
            run.shape_replies(spec.net.shaper(pace.seed));
        }
        run.scripted_world(&spec.me.name, spec.objects.clone());
        run.places_mut().geometry.clone_from(&spec.geometry);
        match spec.start {
            Some(p) => run.place_player_at(p),
            None => run.place_player(spec.at.0, spec.at.1),
        }
        let v = |i: usize| {
            let x = spec.me.vitals[i];
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            (x.cur as u32, x.max)
        };
        run.set_vitals(v(0), v(1), v(2));
        for (skill, level) in &spec.me.skills {
            #[allow(clippy::cast_possible_truncation)]
            run.set_skill(skill, *level as i32);
        }
        if spec.me.components_in_pack {
            components_in_pack(&mut run, &spec.objects);
        }
        let mut world = World::new(pace.seed, spec.me.clone());
        world.buff_secs = spec.buff_secs;
        for o in spec.objects.iter().filter(|o| o.worn) {
            world.wielded.insert(o.id, o.locations.unwrap_or(0));
        }
        if pace.watch.is_some() {
            run.tap_events();
        }
        let metrics = Metrics::new(spec.heal_line, spec.rooms.clone());
        let now = run.now();
        Self {
            run,
            world,
            metrics,
            pace: pace.clone(),
            scenario: spec.name,
            dir: Some(dir),
            started: Instant::now(),
            paced_from: now,
            requests_seen: 0,
            next_summary: now + 60.0,
            gap: None,
            peers: Vec::new(),
            sent_at: Vec::new(),
            bus,
            mirrors: Vec::new(),
            stance: (pyreal_client_model::combat::CombatMode::NonCombat, 0.0),
        }
    }

    /// The scripted body takes up the stance of the client's combat mode a moment after it
    /// changes, as the character's motion does: the style the readiness checks read.
    fn take_stance(&mut self, now: f64) {
        use pyreal_client_model::combat::{CombatMode, MOTION_READY};
        let mode = self.run.world_mut().combat.combat_mode;
        if mode != self.stance.0 {
            self.stance = (mode, now);
            return;
        }
        if now - self.stance.1 < self.world.timings.stance {
            return;
        }
        let style = match mode {
            CombatMode::Missile => 0x8000_003F,
            CombatMode::Melee => 0x8000_003C,
            CombatMode::Magic => 0x8000_0049,
            _ => 0x8000_003D,
        };
        let c = &mut self.run.world_mut().combat;
        if c.current_style != style {
            c.current_style = style;
            c.forward_command = MOTION_READY;
        }
    }

    /// Another client on the bus playing `name` (object `id`) at map coordinates `at`, with
    /// `files` in its settings folder's `automation` folder: its place in [`Self::peers`].
    ///
    /// # Panics
    /// When the spec had no bus, or its scratch folder can't be made.
    pub fn add_peer(
        &mut self,
        name: &str,
        id: u32,
        at: (f64, f64),
        files: &[(&str, String)],
    ) -> usize {
        let bus = self.bus.as_ref().expect("a spec with a bus");
        let dir = pyreal_dat::testing::ScratchDir::new(&format!(
            "sim-{}-{}-{name}",
            self.scenario, self.pace.seed
        ))
        .expect("a scratch folder");
        let auto = dir.path().join("automation");
        std::fs::create_dir_all(&auto).expect("the automation folder");
        for (path, text) in files {
            std::fs::write(auto.join(path), text).expect("a settings file");
        }
        let mut run = PluginRun::new()
            .with_player_id(id)
            .with_peers(Box::new(bus.endpoint()));
        run.host().set_automation_dir(Some(dir.path().to_owned()));
        run.host().set_automation_wall(Some(WALL_START_MS));
        run.host().set_automation_steady(true);
        run.scripted_world(name, Vec::new());
        run.place_player(at.0, at.1);
        run.set_vitals((400, 400), (400, 400), (400, 400));
        self.peers.push(Peer { run, dir });
        self.peers.len() - 1
    }

    /// From now on, each step shows `from`'s character in `to`'s world as object `id`.
    pub fn mirror(&mut self, from: Who, to: Who, id: u32) {
        self.mirrors.push((from, to, id));
    }

    /// The client `who`.
    pub fn client(&mut self, who: Who) -> &mut PluginRun {
        match who {
            Who::Me => &mut self.run,
            Who::Peer(i) => &mut self.peers[i].run,
        }
    }

    /// Someone speaks to the character: `kind` is `tell`, `say` or `emote`; the client hears it
    /// at the next frame.
    pub fn hear(&mut self, kind: &str, from: &str, id: u32, text: &str) {
        let event =
            crate::plugins::speech(kind, from, id, self.run.now(), text, self.spec_player());
        self.run.reply_after(0.0, event);
    }

    fn spec_player(&self) -> u32 {
        self.run
            .stream()
            .world
            .player
            .map_or(crate::plugins::SCRIPTED_PLAYER, |p| p.0)
    }

    /// The character leads a fellowship `name` with `members` (object id and name), as the
    /// server's full update tells the client; at the next frame.
    pub fn fellowship(&mut self, name: &str, members: &[(u32, &str)]) {
        use pyreal_protocol::social::{Fellow, Fellowship, FellowshipFullUpdate, FellowshipLocks};
        let me = self.spec_player();
        let fellow = |n: &str| Fellow {
            name: n.into(),
            level: 50,
            max_health: 400,
            max_stamina: 400,
            max_mana: 400,
            current_health: 400,
            current_stamina: 400,
            current_mana: 400,
            ..Fellow::default()
        };
        let mut entries = vec![(me, fellow(&self.world.me.name))];
        entries.extend(members.iter().map(|(id, n)| (*id, fellow(n))));
        let update = FellowshipFullUpdate(Fellowship {
            members: pyreal_protocol::archive::PackedHash {
                table_size: 16,
                entries,
            },
            name: name.into(),
            leader: pyreal_primitives::ObjectId(me),
            share_xp: 1,
            even_xp_split: 0,
            open_fellow: 1,
            locked: 0,
            fellows_departed: pyreal_protocol::archive::PackedHash::default(),
            locks: FellowshipLocks::default(),
        });
        self.run.reply_after(0.0, crate::plugins::ui_event(&update));
    }

    /// An object of the scripted world stands at map coordinates `(ns, ew)` from now on.
    pub fn put(&mut self, id: u32, ns: f64, ew: f64) {
        if let Some(p) = pyreal_plugin_host::places::from_coords(ns, ew, 0.0) {
            self.run.places_mut().objects.insert(id, p);
        }
    }

    /// The scenario is expected to fail on this known gap.
    pub fn expect_gap(&mut self, gap: &str) {
        self.gap = Some(gap.to_owned());
    }

    /// Sim seconds since the start.
    #[must_use]
    pub fn now(&self) -> f64 {
        self.run.now()
    }

    /// The settings folder.
    #[must_use]
    pub fn settings_dir(&self) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.path().to_owned())
    }

    /// A monster of `spec` at map coordinates offset `(dns, dew)` metres from the character.
    pub fn spawn_near(&mut self, spec: &MobSpec, north: f64, east: f64) -> u32 {
        let (ns, ew, _) = self.run.player_place().unwrap_or((42.1, 33.6, 0.0));
        let unit = pyreal_plugin_host::places::UNIT;
        self.world
            .spawn_mob(&mut self.run, spec, ns + north / unit, ew + east / unit)
    }

    /// A feature switched on or off, as the Automation window does.
    pub fn switch(&mut self, f: BotFeature, on: bool) {
        self.run.host().ask_automation(Ask::Switch(f, on));
    }

    /// One fixed step: the world, the client's frame, the requests it sent, the measures.
    pub fn step(&mut self) {
        let dt = 1.0 / FRAME_RATE;
        let now = self.run.now() + dt;
        self.world.tick(&mut self.run, now, dt);
        self.run.step();
        self.world.read_requests(&mut self.run, now);
        self.take_stance(now);
        let fresh: Vec<pyreal_client_model::Request> =
            self.run.requests()[self.requests_seen..].to_vec();
        self.requests_seen = self.run.requests().len();
        self.sent_at
            .extend(fresh.iter().map(|r| (now, crate::plugins::intent_text(r))));
        if !fresh.is_empty() {
            let run = &self.run;
            self.metrics.requests(&fresh, |item| {
                run.sim_object(item)
                    .and_then(|o| o.container)
                    .filter(|c| *c != crate::plugins::SCRIPTED_PLAYER)
                    .and_then(|c| run.sim_object(c))
                    .map(|c| c.bitfield & pyreal_rules::weenie::bitfield::CORPSE != 0)
            });
        }
        let happened = self.world.take_happened();
        self.metrics.happened(&happened, &self.world.me.name);
        let (held, fights) = self.run.host().automation().map_or((false, false), |n| {
            (
                n.engine.hold() == Some(pyreal_automation::controller::Hold::PlayerHasControls),
                n.engine.is_on(BotFeature::Combat)
                    && matches!(n.engine.phase(), pyreal_automation::Phase::Running),
            )
        });
        let at = self.run.places().player;
        self.metrics.observe(&report::Observed {
            now,
            dt,
            health_share: self.world.me.health().share(),
            alive: self.world.me.alive(),
            chased: self.world.chased,
            fights,
            held,
            at: at.as_ref(),
        });
        for p in &mut self.peers {
            p.run.step();
        }
        for (from, to, id) in self.mirrors.clone() {
            let at = match from {
                Who::Me => self.run.places().player,
                Who::Peer(i) => self.peers[i].run.places().player,
            };
            if let Some(at) = at {
                self.client(to).places_mut().objects.insert(id, at);
            }
        }
        self.read_log();
        if let Some(w) = self.pace.watch.clone() {
            let events = self.run.take_tapped();
            w.0.borrow_mut().step(&self.run, &self.world, &events, now);
        }
        self.pace(now);
    }

    /// The automation log's new lines.
    fn read_log(&mut self) {
        let Some(n) = self.run.host().automation() else {
            return;
        };
        let lines: Vec<&pyreal_automation::LogLine> = n.engine.log().lines().collect();
        let last = self.metrics.log.last();
        let start = match last {
            None => 0,
            Some(l) => {
                let key = WALL_START_MS + l.at_ms;
                match lines
                    .iter()
                    .rposition(|x| x.at.unix_ms == key && x.text == l.text)
                {
                    Some(i) => i + 1,
                    None => 0,
                }
            }
        };
        for l in &lines[start..] {
            self.metrics.log.push(Logged {
                at_ms: l.at.unix_ms.saturating_sub(WALL_START_MS),
                kind: match l.kind {
                    LineKind::Decision => "decision",
                    LineKind::Refusal => "refusal",
                    LineKind::Stop => "stop",
                    LineKind::Note => "note",
                },
                text: l.text.clone(),
            });
        }
    }

    /// The wall clock kept to the speed, and the running summary.
    fn pace(&mut self, now: f64) {
        if self.pace.verbose && now >= self.next_summary {
            self.next_summary += 60.0;
            println!("{}", self.metrics.summary(now));
        }
        if let Speed::Times(x) = self.pace.speed {
            let due = Duration::from_secs_f64(((now - self.paced_from) / x).max(0.0));
            let spent = self.started.elapsed();
            if due > spent + Duration::from_millis(1) {
                std::thread::sleep(due - spent);
            }
        }
    }

    /// Run `secs` of sim time.
    pub fn run_for(&mut self, secs: f64) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let frames = (secs * FRAME_RATE).round() as u64;
        for _ in 0..frames {
            self.step();
        }
    }

    /// Run until `done` holds or `secs` of sim time pass: whether it held.
    pub fn run_until(&mut self, secs: f64, mut done: impl FnMut(&mut Self) -> bool) -> bool {
        let until = self.now() + secs;
        while self.now() < until {
            self.step();
            if done(self) {
                return true;
            }
        }
        false
    }

    /// An outcome the scenario asserts.
    pub fn check(&mut self, what: &str, ok: bool, detail: impl Into<String>) {
        self.metrics.checks.push(Check {
            what: what.to_owned(),
            ok,
            detail: if ok { String::new() } else { detail.into() },
        });
    }

    /// Whether an automation log line holds `text`.
    #[must_use]
    pub fn logged(&self, text: &str) -> bool {
        self.metrics.logged(text)
    }

    /// The last automation log lines, for a check's detail.
    #[must_use]
    pub fn log_tail(&self, n: usize) -> String {
        let l = &self.metrics.log;
        l[l.len().saturating_sub(n)..]
            .iter()
            .map(|x| format!("{:.1} {}", x.at(), x.text))
            .collect::<Vec<_>>()
            .join(" | ")
    }

    /// The requests the client sent, as lines (`use 0x…`, `cast …`).
    #[must_use]
    pub fn sent(&self) -> Vec<String> {
        self.run.sent()
    }

    /// Whether the engine has `f` on.
    pub fn is_on(&mut self, f: BotFeature) -> bool {
        self.run
            .host()
            .automation()
            .is_some_and(|n| n.engine.is_on(f))
    }

    /// The run's report.
    #[must_use]
    pub fn finish(mut self) -> Report {
        let now = self.now();
        self.metrics.close(now);
        if let Some(mut d) = self.dir.take() {
            let _ = d.cleanup();
        }
        for mut p in std::mem::take(&mut self.peers) {
            let _ = p.dir.cleanup();
        }
        Report {
            scenario: self.scenario.clone(),
            seed: self.pace.seed,
            speed: self.pace.speed.name(),
            sim_secs: now,
            wall_secs: self.started.elapsed().as_secs_f64(),
            metrics: std::mem::take(&mut self.metrics),
            gap: self.gap.clone(),
        }
    }
}
