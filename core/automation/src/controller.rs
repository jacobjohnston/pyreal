//! The run controller: one decision a tick from the activities that want a turn, through the
//! policy gate, with one action in flight; and the switches the window drives.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::pace::{chat_line_fits, PLAYER_YIELD_SECS};
use pyreal_plugin_api::{gate, AutoDomain, BotFeature, Gate, GateContext, Reason, WorldPolicy};

use crate::action::{Action, ActionId, ActionKind, Body, RateLimits};
use crate::activity::{Activity, ActivityState, After, Answer, Report, Signal, Step, View};
use crate::clock::{Budget, Clock};
use crate::log::{LineKind, Log, LogLine};
use crate::status::{weight, ActivityStatus, FeatureStatus, GateKind, Held, Phase, Status};
use crate::watchdog::{spoken, Escalation, HardStop, Limits, Running, Verdict, Watch, Watchdog};
use crate::world::{Observation, World};

mod lease;

pub use lease::{Lease, LeaseNews};

/// How long movement and casting wait after the player takes the controls (the host's
/// `player_moving` time).
#[must_use]
pub fn player_yield() -> Duration {
    Duration::from_secs_f64(PLAYER_YIELD_SECS)
}

/// The engine's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub limits: Limits,
    pub rates: RateLimits,
    /// Each tick's share of time for an activity's work spread over ticks.
    pub tick_time: Duration,
    /// And of units of work.
    pub tick_units: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            limits: Limits::default(),
            rates: RateLimits::default(),
            tick_time: Duration::from_millis(2),
            tick_units: 64,
        }
    }
}

/// Auto-Combat's ways to hunt that may have nothing to run them: switching one on with none
/// says it comes later.
pub const LATER: [BotFeature; 3] = [
    BotFeature::CombatRoute,
    BotFeature::CombatRoam,
    BotFeature::CombatUnattended,
];

/// Features a character runs only one of at a time, and why.
pub const ONE_AT_A_TIME: [(BotFeature, BotFeature, &str); 2] = [
    (
        BotFeature::BuffBot,
        BotFeature::Shop,
        "A character runs Buff Others or the Shop, one at a time.",
    ),
    (
        BotFeature::CombatRoute,
        BotFeature::CombatRoam,
        "A character hunts a route or an area, one at a time.",
    ),
];

/// The player's input, as the client reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputKind {
    /// A movement key.
    Movement,
    /// A click on the world.
    WorldClick,
    /// A typed command or chat line.
    Command,
    /// The camera moved.
    Camera,
    /// Any other key or click.
    Other,
}

impl InputKind {
    /// Whether it takes the controls from automation for a few seconds.
    #[must_use]
    pub const fn takes_controls(self) -> bool {
        matches!(self, Self::Movement | Self::WorldClick | Self::Command)
    }
}

/// Why the chosen activity isn't acting this tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// The player has the controls (movement and casting wait).
    PlayerHasControls,
    /// Its kind of action has reached its rate limit.
    RateLimited(ActionKind),
}

/// Why the run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Ending {
    Player,
    Panic,
    Hard(HardStop),
}

struct Slot<C> {
    activity: Box<dyn Activity<C>>,
    state: ActivityState,
}

#[derive(Debug, Clone)]
struct InFlight {
    slot: usize,
    id: ActionId,
    sent: Duration,
    timeout: Duration,
    what: String,
    /// Its lines are routine detail.
    routine: bool,
    kind: ActionKind,
}

/// The automation engine for one character's session: the controller, the watchdog beside it
/// and the log.
pub struct Automation<W: World> {
    clock: Arc<dyn Clock>,
    settings: Settings,
    slots: Vec<Slot<W::Command>>,
    on: BTreeSet<BotFeature>,
    gates: BTreeMap<BotFeature, Gate>,
    away: BTreeSet<BotFeature>,
    away_since: Option<Duration>,
    paused: Option<Option<Duration>>,
    stopped: Option<String>,
    /// The watchdog's stop that ended the run, while it stays stopped.
    hard: Option<HardStop>,
    run_started: Option<Duration>,
    current: Option<usize>,
    current_why: String,
    in_flight: Option<InFlight>,
    pending: Option<(usize, Action<W::Command>)>,
    hold: Option<Hold>,
    last_input: Option<Duration>,
    controls_at: Option<Duration>,
    log_out_at: Option<Duration>,
    signals: BTreeSet<Signal>,
    watchdog: Watchdog,
    log: Log,
    max_session_hours: u32,
    /// Whether the character was a player killer at the last tick.
    player_killer: bool,
    sent: u64,
    /// The activities plugins hold, one holder each.
    leases: BTreeMap<BotFeature, Lease>,
    lease_news: Vec<LeaseNews>,
    /// How long the policy's `attended` lasts, as of the last tick.
    attended_for: Duration,
    /// Since when a feature has gone on while the player is away, carried by one that runs
    /// unattended.
    carried_since: Option<Duration>,
}

impl<W: World> Automation<W> {
    #[must_use]
    pub fn new(clock: Arc<dyn Clock>, settings: Settings, log: Log) -> Self {
        Self {
            watchdog: Watchdog::new(settings.limits.clone()),
            clock,
            settings,
            slots: Vec::new(),
            on: BTreeSet::new(),
            gates: BTreeMap::new(),
            away: BTreeSet::new(),
            away_since: None,
            paused: None,
            stopped: None,
            hard: None,
            run_started: None,
            current: None,
            current_why: String::new(),
            in_flight: None,
            pending: None,
            hold: None,
            last_input: None,
            controls_at: None,
            log_out_at: None,
            signals: BTreeSet::new(),
            log,
            max_session_hours: 0,
            player_killer: false,
            sent: 0,
            leases: BTreeMap::new(),
            lease_news: Vec::new(),
            attended_for: pyreal_plugin_api::BotPolicy::unpublished().attended_for(),
            carried_since: None,
        }
    }

    /// Add an activity; among activities of one priority, the one added first goes first.
    pub fn add(&mut self, activity: Box<dyn Activity<W::Command>>) {
        self.slots.push(Slot {
            activity,
            state: ActivityState::Idle,
        });
    }

    fn line(&mut self, kind: LineKind, text: &str) {
        self.log.push(LogLine::new(self.clock.wall(), kind, text));
    }

    /// A line of routine detail: in the Automation window's Log, off the chat's Automation tab.
    fn detail(&mut self, kind: LineKind, text: &str) {
        self.log
            .push(LogLine::new(self.clock.wall(), kind, text).routine());
    }

    #[must_use]
    pub fn log(&self) -> &Log {
        &self.log
    }

    // The switches the window drives
    // ---------------------------------------------------------------------------------------------

    /// Turn a feature on or off. Only the player's own switch calls this, so it counts as input.
    /// It takes over a feature a plugin turned on; one a plugin runs itself stays the plugin's.
    ///
    /// # Errors
    /// The policy's sentence when the world does not allow the feature, or the plugin running it.
    pub fn set_feature(&mut self, world: &mut W, f: BotFeature, on: bool) -> Result<(), String> {
        self.last_input = Some(self.clock.now());
        if let Some(l) = self.leases.get(&f) {
            if l.runs {
                if on {
                    let why = format!("{} is run by {} now.", f.name(), l.name);
                    self.line(
                        LineKind::Refusal,
                        &format!("{} was not turned on. {why}", f.name()),
                    );
                    return Err(why);
                }
                return Ok(());
            }
            let why = if on {
                "You took it over."
            } else {
                "You turned it off."
            };
            self.revoke(f, why);
        }
        self.switch(world, f, on, true)
    }

    /// Turn a feature on or off, for the player or a plugin.
    fn switch(
        &mut self,
        world: &mut W,
        f: BotFeature,
        on: bool,
        by_player: bool,
    ) -> Result<(), String> {
        let now = self.clock.now();
        if !on {
            // Keep Hunting and the ways of hunting go off with Auto-Combat.
            let inside: Vec<BotFeature> = self
                .on
                .iter()
                .copied()
                .filter(|u| f == BotFeature::Combat && u.needs() == Some(f))
                .collect();
            for u in inside {
                let _ = self.switch(world, u, false, by_player);
            }
            if self.on.remove(&f) {
                self.line(LineKind::Note, &format!("{} was turned off.", f.name()));
                self.drop_feature(world, f, &ActivityState::Idle);
                if self.on.is_empty() {
                    self.run_started = None;
                    self.paused = None;
                }
            }
            return Ok(());
        }
        if self.on.contains(&f) {
            return Ok(());
        }
        if let Some((other, rule)) = ONE_AT_A_TIME
            .iter()
            .find_map(|(a, b, rule)| {
                (f == *a)
                    .then_some((*b, *rule))
                    .or((f == *b).then_some((*a, *rule)))
            })
            .filter(|(o, _)| self.on.contains(o))
        {
            let why = format!("{} is running. {rule}", other.name());
            self.line(
                LineKind::Refusal,
                &format!("{} was not turned on. {why}", f.name()),
            );
            return Err(why);
        }
        if f.runs_unattended() {
            return self.switch_unattended(world, f, by_player);
        }
        if LATER.contains(&f) && !self.slots.iter().any(|s| s.activity.feature() == Some(f)) {
            let why = format!("{} comes in a later update.", f.name());
            self.line(
                LineKind::Refusal,
                &format!("{} was not turned on. {why}", f.name()),
            );
            return Err(why);
        }
        let g = self.gate_now(world, f, None, self.player_killer);
        if !by_player
            && matches!(g, Gate::AtTheKeyboard { .. })
            && !self.attended(world.policy(), now)
        {
            return Err(g.sentence().unwrap_or_default());
        }
        if let Gate::NotAllowed { .. } = g {
            let sentence = g.sentence().unwrap_or_default();
            self.set_state(f, &ActivityState::Refused(sentence.clone()));
            self.line(
                LineKind::Refusal,
                &format!("{} was not turned on. {sentence}", f.name()),
            );
            return Err(sentence);
        }
        // A way of hunting goes with the fighting it hunts for.
        if let Some(inside) = f.needs().filter(|n| *n == BotFeature::Combat) {
            self.switch(world, inside, true, by_player)?;
        }
        if self.on.is_empty() {
            self.run_started = Some(now);
            self.stopped = None;
            self.hard = None;
            self.log_out_at = None;
        }
        self.on.insert(f);
        for s in &mut self.slots {
            if s.activity.feature() == Some(f) {
                s.state = ActivityState::Idle;
            }
        }
        self.gates.insert(f, g);
        self.line(LineKind::Note, &format!("{} was turned on.", f.name()));
        Ok(())
    }

    /// Turn on a feature that runs while nobody is at the keyboard: only where the world allows it
    /// outright, and with the feature it runs inside turned on first.
    fn switch_unattended(
        &mut self,
        world: &mut W,
        f: BotFeature,
        by_player: bool,
    ) -> Result<(), String> {
        if !self.slots.iter().any(|s| s.activity.feature() == Some(f)) {
            let why = format!("{} comes in a later update.", f.name());
            self.line(
                LineKind::Refusal,
                &format!("{} was not turned on. {why}", f.name()),
            );
            return Err(why);
        }
        let g = self.gate_now(world, f, None, self.player_killer);
        if !g.is_allowed() {
            let sentence = g.sentence().unwrap_or_default();
            self.set_state(f, &ActivityState::Refused(sentence.clone()));
            self.line(
                LineKind::Refusal,
                &format!("{} was not turned on. {sentence}", f.name()),
            );
            return Err(sentence);
        }
        if let Some(inside) = f.needs() {
            self.switch(world, inside, true, by_player)?;
        }
        if self.on.is_empty() {
            self.run_started = Some(self.clock.now());
            self.stopped = None;
            self.hard = None;
            self.log_out_at = None;
        }
        self.on.insert(f);
        self.set_state(f, &ActivityState::Idle);
        self.gates.insert(f, g);
        self.line(LineKind::Note, &format!("{} was turned on.", f.name()));
        Ok(())
    }

    /// Whether `f` goes on while the player is away: a feature that runs unattended inside it
    /// is on and allowed.
    fn carried(&self, f: BotFeature) -> bool {
        self.on.iter().any(|u| {
            u.runs_unattended()
                && u.needs() == Some(f)
                && self.gates.get(u).is_some_and(Gate::is_allowed)
        })
    }

    /// The watchdog's limits, changed while it runs: the deaths, the player's own session limit
    /// and the logout after a stop.
    pub fn set_limits(&mut self, limits: Limits) {
        if limits != self.settings.limits {
            self.settings.limits = limits.clone();
            self.watchdog.limits = limits;
        }
    }

    /// The player pressed toggle `index` of `f`'s row in or out; it counts as input.
    pub fn set_toggle(&mut self, f: BotFeature, index: usize, on: bool) {
        self.last_input = Some(self.clock.now());
        for s in &mut self.slots {
            if s.activity.feature() == Some(f) {
                s.activity.set_toggle(index, on);
            }
        }
        self.drain_notes();
    }

    /// The player changed setting `key` of `f` from the window; it counts as input. The first of
    /// its activities that takes the setting keeps it.
    ///
    /// # Errors
    /// Why no activity of `f` took it.
    pub fn set_option(&mut self, f: BotFeature, key: &str, value: &str) -> Result<(), String> {
        self.last_input = Some(self.clock.now());
        let mut why = format!("{} has no setting {key}.", f.name());
        let mut taken = false;
        for s in &mut self.slots {
            if s.activity.feature() == Some(f) && !taken {
                match s.activity.set_option(key, value) {
                    Ok(()) => taken = true,
                    // An activity's own reason outranks another's "no such setting".
                    Err(w) if !w.ends_with(&format!("no setting {key}.")) => why = w,
                    Err(_) => {}
                }
            }
        }
        self.drain_notes();
        if taken {
            self.detail(
                LineKind::Note,
                &format!("{}: {key} was set to {value}.", f.name()),
            );
            Ok(())
        } else {
            Err(why)
        }
    }

    /// Pause until [`Self::resume`].
    pub fn pause(&mut self, world: &mut W) {
        self.pause_until(world, None);
    }

    /// Pause until [`Self::resume`], the log saying `why` in place of "Paused by you."
    pub fn pause_because(&mut self, world: &mut W, why: &str) {
        if self.on.is_empty() {
            return;
        }
        self.paused = Some(None);
        self.pending = None;
        world.halt();
        self.line(LineKind::Stop, why);
    }

    /// Pause for `d`; it resumes by itself.
    pub fn pause_for(&mut self, world: &mut W, d: Duration) {
        let until = self.clock.now() + d;
        self.pause_until(world, Some(until));
    }

    fn pause_until(&mut self, world: &mut W, until: Option<Duration>) {
        if self.on.is_empty() {
            return;
        }
        self.paused = Some(until);
        self.pending = None;
        world.halt();
        let text = match until {
            None => "Paused by you.".to_owned(),
            Some(t) => format!(
                "Paused by you for {}.",
                spoken(t.saturating_sub(self.clock.now()))
            ),
        };
        self.line(LineKind::Stop, &text);
    }

    pub fn resume(&mut self) {
        if self.paused.take().is_some() {
            self.line(LineKind::Note, "Resumed by you.");
        }
    }

    /// Stop every feature, and every activity a plugin runs.
    pub fn stop_all(&mut self, world: &mut W) {
        if !self.on.is_empty() || !self.leases.is_empty() {
            self.end(world, Ending::Player);
        }
    }

    /// Stop every feature and ask for peace mode.
    pub fn panic(&mut self, world: &mut W) {
        self.end(world, Ending::Panic);
    }

    /// The player pressed a key, clicked or moved the camera.
    pub fn note_input(&mut self, kind: InputKind) {
        let now = self.clock.now();
        self.last_input = Some(now);
        self.log_out_at = None;
        if !self.away.is_empty() {
            let names = names(&self.away);
            self.away.clear();
            self.away_since = None;
            self.line(
                LineKind::Note,
                &format!("{names} resumed because you are back at the keyboard."),
            );
        }
        // The Automation tab's bar says the player has the controls; the log stays quiet.
        if kind.takes_controls() {
            self.controls_at = Some(now);
        }
    }

    // The tick
    // ---------------------------------------------------------------------------------------------

    /// One tick: the watchdog's check when due, the policy, the server's answers, then one
    /// decision.
    pub fn tick(&mut self, world: &mut W) {
        self.tick_inner(world);
        self.drain_notes();
    }

    /// The activities' own lines for the log.
    fn drain_notes(&mut self) {
        let mut lines = Vec::new();
        for s in &mut self.slots {
            let name = s.activity.name().to_owned();
            for n in s.activity.take_notes() {
                lines.push(format!("{name}: {n}"));
            }
        }
        for l in lines {
            self.line(LineKind::Note, &l);
        }
    }

    fn tick_inner(&mut self, world: &mut W) {
        let now = self.clock.now();
        let mut obs = world.observe();
        obs.wall = Some(self.clock.wall());
        obs.server_advertise_minutes = world.policy().bots.advertise_minutes;
        self.max_session_hours = world.policy().bots.max_session_hours;
        self.attended_for = world.policy().bots.attended_for();
        self.player_killer = obs.player_killer;
        self.signals.extend(obs.signals.iter().copied());

        // The watchdog first, whatever the controller's state.
        if self.watchdog.due(now) {
            self.watch(world, &obs, now);
        }
        if self.log_out_at.is_some_and(|t| now >= t) {
            self.log_out_at = None;
            if self.on.is_empty() && obs.connected {
                self.line(LineKind::Stop, "Logged out after the stop, as set.");
                world.log_out();
            }
        }
        if let Some(Some(until)) = self.paused {
            if now >= until {
                self.paused = None;
                self.line(
                    LineKind::Note,
                    "The timed pause ended, so automation resumed.",
                );
            }
        }
        if self
            .controls_at
            .is_some_and(|t| now.saturating_sub(t) >= player_yield())
        {
            self.controls_at = None;
        }
        self.check_gates(world, &obs, now);
        for s in &mut self.slots {
            let live = s
                .activity
                .feature()
                .is_some_and(|f| self.on.contains(&f) && !self.away.contains(&f));
            s.activity.set_live(live);
        }
        let view = View { now, world: &obs };
        for i in 0..self.slots.len() {
            let on = match self.slots[i].activity.feature() {
                None => !self.on.is_empty(),
                Some(f) => self.on.contains(&f),
            };
            if on {
                self.slots[i].activity.observe(&view);
            }
        }
        self.take_answer(world, &obs, now);
        // Every activity of a feature that is on sees the tick, whoever has the turn.
        let view = View { now, world: &obs };
        let on = &self.on;
        for s in &mut self.slots {
            if s.activity.feature().is_some_and(|f| on.contains(&f)) {
                s.activity.see(&view);
            }
        }
        if self.on.is_empty() || self.paused.is_some() {
            return;
        }
        self.ask_claude(world, obs.player_killer, now);
        self.give_way(world, &obs, now);
        if self.in_flight.is_some() {
            return;
        }
        self.decide(world, &obs, now);
    }

    /// A walk in flight of an activity that gives way stops for any enabled activity before it
    /// that wants a turn.
    fn give_way(&mut self, world: &mut W, obs: &Observation, now: Duration) {
        let Some(slot) = self.in_flight.as_ref().map(|fl| fl.slot) else {
            return;
        };
        if !self.slots[slot].activity.gives_way() {
            return;
        }
        let view = View { now, world: obs };
        let p = self.slots[slot].activity.priority();
        let mut first: Option<String> = None;
        for j in 0..self.slots.len() {
            if j == slot || !self.enabled(j) || self.slots[j].activity.priority() >= p {
                continue;
            }
            if self.slots[j].activity.want(&view).is_some() {
                first = Some(self.slots[j].activity.name().to_owned());
                break;
            }
        }
        let Some(other) = first else {
            return;
        };
        world.halt();
        self.in_flight = None;
        let name = self.slots[slot].activity.name().to_owned();
        self.detail(LineKind::Decision, &format!("{name} gave way to {other}."));
        let after = self.slots[slot]
            .activity
            .answered(&Answer::Failed(crate::activity::GAVE_WAY.into()), &view);
        self.apply(slot, after);
    }

    /// Each live activity's requests for Claude, gated again by their own feature in the support
    /// domain, handed to the world.
    fn ask_claude(&mut self, world: &mut W, pk: bool, now: Duration) {
        for i in 0..self.slots.len() {
            let Some(f) = self.slots[i].activity.feature() else {
                continue;
            };
            if !self.on.contains(&f) || self.away.contains(&f) {
                continue;
            }
            for out in self.slots[i].activity.requests(now) {
                let allowed = self.on.contains(&out.feature) && !self.away.contains(&out.feature);
                let g = self.gate_now(world, out.feature, Some(AutoDomain::Support), pk);
                let sent = if !allowed {
                    Err(format!("{} is not on.", out.feature.name()))
                } else if g.is_refused() {
                    Err(g
                        .sentence()
                        .unwrap_or_else(|| "This server does not allow this feature.".into()))
                } else {
                    world.ask_claude(&out)
                };
                if let Err(why) = sent {
                    self.line(
                        LineKind::Refusal,
                        &format!("A question for Claude was not sent: {why}"),
                    );
                    self.slots[i].activity.request_refused(out.id, &why);
                }
            }
        }
    }

    fn ctx(&self, obs_pk: bool, now: Duration) -> GateContext {
        GateContext {
            player_killer: obs_pk,
            running_for: self
                .run_started
                .map_or(Duration::ZERO, |t| now.saturating_sub(t)),
        }
    }

    fn gate_now(&self, world: &W, f: BotFeature, action: Option<AutoDomain>, pk: bool) -> Gate {
        let ctx = self.ctx(pk, self.clock.now());
        gate(world.policy(), world.policy_origin(), f, action, &ctx)
    }

    /// Whether `f`'s actions each wait for the player's click, so it counts as attended.
    fn clicks_attend(&self, f: BotFeature) -> bool {
        self.slots
            .iter()
            .any(|s| s.activity.feature() == Some(f) && s.activity.attended_by_clicks())
    }

    fn attended(&self, policy: &WorldPolicy, now: Duration) -> bool {
        self.last_input
            .is_some_and(|t| now.saturating_sub(t) < policy.bots.attended_for())
    }

    /// Gate every feature: a refused one stops, an attended one waits while the player is away.
    fn check_gates(&mut self, world: &mut W, obs: &Observation, now: Duration) {
        let ctx = self.ctx(obs.player_killer, now);
        let attended = self.attended(world.policy(), now);
        let gates: Vec<(BotFeature, Gate)> = BotFeature::ALL
            .into_iter()
            .map(|f| {
                (
                    f,
                    gate(world.policy(), world.policy_origin(), f, None, &ctx),
                )
            })
            .collect();
        if self.on.iter().any(|f| {
            gates.iter().any(|(g, gt)| {
                g == f
                    && matches!(
                        gt,
                        Gate::NotAllowed {
                            reason: Reason::SessionLimit(_),
                            ..
                        }
                    )
            })
        }) {
            self.end(
                world,
                Ending::Hard(HardStop::ServerSessionLimit(self.max_session_hours)),
            );
        }
        for (f, g) in &gates {
            if f.runs_unattended() {
                self.gates.insert(*f, g.clone());
            }
        }
        for (f, g) in gates {
            if self.on.contains(&f) {
                match &g {
                    Gate::NotAllowed { .. } => self.refuse(world, f, &g),
                    Gate::AtTheKeyboard { .. } if !attended && self.carried(f) => {
                        if self.away.remove(&f) {
                            self.line(
                                LineKind::Note,
                                &format!(
                                    "{} resumed because the server allows it while you are away.",
                                    f.name()
                                ),
                            );
                        }
                        if self.carried_since.is_none() {
                            self.carried_since = Some(now);
                            self.line(
                                LineKind::Note,
                                &format!(
                                    "{} goes on while you are away because {} is on.",
                                    f.name(),
                                    names(
                                        &self
                                            .on
                                            .iter()
                                            .copied()
                                            .filter(|u| u.runs_unattended())
                                            .collect()
                                    )
                                ),
                            );
                        }
                    }
                    Gate::AtTheKeyboard { .. } if !attended && !self.clicks_attend(f) => {
                        if self.away.insert(f) {
                            self.line(
                                LineKind::Stop,
                                &format!(
                                    "{} waits until you are back at the keyboard. This server allows it only while you are at the keyboard, and you have been away for {}.",
                                    f.name(),
                                    spoken(world.policy().bots.attended_for())
                                ),
                            );
                            if self.current_feature() == Some(f) {
                                self.pending = None;
                                world.halt();
                            }
                        }
                    }
                    _ => {
                        if self.away.remove(&f) {
                            self.line(
                                LineKind::Note,
                                &format!("{} resumed because the server now allows it.", f.name()),
                            );
                        }
                    }
                }
            } else if !g.is_refused() {
                for s in &mut self.slots {
                    if s.activity.feature() == Some(f)
                        && matches!(s.state, ActivityState::Refused(_))
                    {
                        s.state = ActivityState::Idle;
                    }
                }
            }
            self.gates.insert(f, g);
        }
        if attended {
            self.carried_since = None;
        }
        if !self.on.is_empty() && self.on.iter().all(|f| self.away.contains(f)) {
            self.away_since.get_or_insert(now);
        } else {
            self.away_since = None;
        }
        self.check_leases(world);
    }

    /// The policy refuses `f` while it is on: it stops at once and the player is told.
    fn refuse(&mut self, world: &mut W, f: BotFeature, g: &Gate) {
        let sentence = g.sentence().unwrap_or_default();
        self.on.remove(&f);
        self.away.remove(&f);
        self.drop_feature(world, f, &ActivityState::Refused(sentence.clone()));
        let text = match g {
            Gate::NotAllowed {
                reason: Reason::Feature(x),
                ..
            } if *x == f => format!("This server no longer allows {}. It has stopped.", f.name()),
            _ => format!("{sentence} {} has stopped.", f.name()),
        };
        self.line(LineKind::Refusal, &text);
        world.tell(&text);
        if self.on.is_empty() {
            self.run_started = None;
            self.paused = None;
        }
    }

    /// Stop `f`'s activities and leave them in `state`.
    fn drop_feature(&mut self, world: &mut W, f: BotFeature, state: &ActivityState) {
        let was_current = self.current_feature() == Some(f);
        if self
            .in_flight
            .as_ref()
            .is_some_and(|fl| self.slots[fl.slot].activity.feature() == Some(f))
        {
            self.in_flight = None;
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|(i, _)| self.slots[*i].activity.feature() == Some(f))
        {
            self.pending = None;
        }
        for s in &mut self.slots {
            if s.activity.feature() == Some(f) {
                s.activity.reset();
                s.state = state.clone();
            }
        }
        if was_current {
            self.current = None;
            self.hold = None;
            world.halt();
        }
    }

    fn set_state(&mut self, f: BotFeature, state: &ActivityState) {
        for s in &mut self.slots {
            if s.activity.feature() == Some(f) {
                s.state = state.clone();
            }
        }
    }

    fn current_feature(&self) -> Option<BotFeature> {
        self.current.and_then(|i| self.slots[i].activity.feature())
    }

    /// Whether activity `i` may take a turn.
    fn enabled(&self, i: usize) -> bool {
        let a = &self.slots[i].activity;
        if a.yields_to().is_some_and(|y| self.on.contains(&y)) {
            return false;
        }
        match a.feature() {
            None => !self.on.is_empty(),
            Some(f) => self.on.contains(&f) && !self.away.contains(&f),
        }
    }

    /// The server's answer to the action in flight, or its timeout.
    fn take_answer(&mut self, world: &W, obs: &Observation, now: Duration) {
        let Some(fl) = &self.in_flight else {
            return;
        };
        let answer = match obs.answers.iter().find(|(id, _)| *id == fl.id) {
            Some((_, Ok(()))) => Answer::Done,
            Some((_, Err(why))) => Answer::Failed(why.clone()),
            None if now.saturating_sub(fl.sent) >= fl.timeout => Answer::TimedOut,
            None => return,
        };
        let Some(fl) = self.in_flight.take() else {
            return;
        };
        let name = self.slots[fl.slot].activity.name().to_owned();
        let text = match &answer {
            Answer::Failed(why) => Some(format!(
                "{name}: {} did not work. {}",
                fl.what,
                failure_words(world, why)
            )),
            // A walk ends in the client, which gives up on it; anything else waits on the game.
            Answer::TimedOut if fl.kind == ActionKind::Move => Some(format!(
                "{name}: {} did not finish within {}.",
                fl.what,
                spoken(fl.timeout)
            )),
            Answer::TimedOut => Some(format!(
                "{name}: {} had no answer from the game within {}.",
                fl.what,
                spoken(fl.timeout)
            )),
            Answer::Done | Answer::Refused(_) => None,
        };
        match text {
            Some(t) if fl.routine => self.detail(LineKind::Decision, &t),
            Some(t) => self.line(LineKind::Decision, &t),
            None => {}
        }
        let view = View { now, world: obs };
        let after = self.slots[fl.slot].activity.answered(&answer, &view);
        self.apply(fl.slot, after);
    }

    fn apply(&mut self, i: usize, after: After) {
        let name = self.slots[i].activity.name().to_owned();
        match after {
            After::More => self.slots[i].state = ActivityState::Running,
            // Its why as a sentence; nothing when it has none to add.
            After::Done(why) => {
                self.slots[i].state = ActivityState::Done;
                if !why.trim().is_empty() {
                    // Not "{name}: ...": the report reads those lines as the activity's own notes.
                    self.detail(
                        LineKind::Decision,
                        &format!("{name} finished: {}", sentence(&why)),
                    );
                }
                self.finish(i);
            }
            After::Failed(why) => {
                // A refusal already said why on the line before.
                let said = self
                    .log
                    .last()
                    .is_some_and(|l| l.kind == LineKind::Refusal && l.text.contains(why.trim()));
                if !why.trim().is_empty() && !said {
                    self.line(LineKind::Decision, &format!("{name}: {}", sentence(&why)));
                }
                self.slots[i].state = ActivityState::Failed(why);
                self.finish(i);
            }
        }
    }

    fn finish(&mut self, i: usize) {
        if self.current == Some(i) {
            self.current = None;
            self.hold = None;
        }
    }

    /// One decision: the highest activity that wants a turn takes it.
    fn decide(&mut self, world: &mut W, obs: &Observation, now: Duration) {
        let view = View { now, world: obs };
        if let Some((i, action)) = self.pending.take() {
            if self.enabled(i) {
                self.try_send(world, obs, i, action, now);
                return;
            }
        }
        let mut best: Option<(usize, crate::activity::Priority, String)> = None;
        for i in 0..self.slots.len() {
            if !self.enabled(i) {
                if matches!(
                    self.slots[i].state,
                    ActivityState::Wanting | ActivityState::Running
                ) {
                    self.slots[i].state = ActivityState::Idle;
                }
                continue;
            }
            let s = &mut self.slots[i];
            match s.activity.want(&view) {
                Some(w) => {
                    if !matches!(
                        s.state,
                        ActivityState::Running | ActivityState::WaitingForServer
                    ) {
                        s.state = ActivityState::Wanting;
                    }
                    let p = s.activity.priority();
                    if best.as_ref().is_none_or(|(_, bp, _)| p < *bp) {
                        best = Some((i, p, w.why));
                    }
                }
                None => {
                    if matches!(s.state, ActivityState::Wanting | ActivityState::Running) {
                        s.state = ActivityState::Idle;
                    }
                }
            }
        }
        let Some((i, _, why)) = best else {
            self.current = None;
            return;
        };
        if self.current != Some(i) {
            if let Some(old) = self.current {
                if matches!(self.slots[old].state, ActivityState::Running) {
                    self.slots[old].state = ActivityState::Wanting;
                }
            }
            self.current = Some(i);
            let a = &self.slots[i].activity;
            let text = format!("Chose {}: {why}", a.name());
            self.detail(LineKind::Decision, &text);
        }
        self.current_why = why;
        self.hold = None;
        self.slots[i].state = ActivityState::Running;
        let clock = Arc::clone(&self.clock);
        let mut budget = Budget::new(&*clock, self.settings.tick_time, self.settings.tick_units);
        let step = self.slots[i].activity.next(&view, &mut budget);
        match step {
            Step::Act(action) => self.try_send(world, obs, i, action, now),
            Step::Working => {}
            Step::Done(why) => self.apply(i, After::Done(why)),
            Step::Failed(why) => self.apply(i, After::Failed(why)),
        }
    }

    /// Send an action, through the action gate, the player's controls and its rate limit.
    fn try_send(
        &mut self,
        world: &mut W,
        obs: &Observation,
        i: usize,
        action: Action<W::Command>,
        now: Duration,
    ) {
        let name = self.slots[i].activity.name().to_owned();
        let view = View { now, world: obs };
        let also = self.slots[i].activity.also_gated_by().to_vec();
        let features = self.slots[i].activity.feature().into_iter().chain(also);
        for (f, d) in features.filter_map(|f| action.domain.map(|d| (f, d))) {
            let g = self.gate_now(world, f, Some(d), obs.player_killer);
            let away = matches!(g, Gate::AtTheKeyboard { .. })
                && !self.attended(world.policy(), now)
                && !self.carried(f)
                && !self.clicks_attend(f);
            if g.is_refused() || away {
                let sentence = g.sentence().unwrap_or_default();
                self.line(
                    LineKind::Refusal,
                    &format!("{name}: {} was refused. {sentence}", action.what),
                );
                let after = self.slots[i]
                    .activity
                    .answered(&Answer::Refused(sentence), &view);
                self.apply(i, after);
                return;
            }
        }
        if let Body::Line(text) = &action.body {
            if !chat_line_fits(text) {
                let why = "a chat line is one line of at most 400 characters".to_owned();
                self.line(
                    LineKind::Refusal,
                    &format!("{name}: {} was refused: {why}.", action.what),
                );
                let after = self.slots[i]
                    .activity
                    .answered(&Answer::Refused(why), &view);
                self.apply(i, after);
                return;
            }
        }
        if action.kind.yields_to_player() && self.controls_at.is_some() {
            self.hold = Some(Hold::PlayerHasControls);
            self.pending = Some((i, action));
            return;
        }
        if !self.settings.rates.ready(action.kind, now) {
            self.hold = Some(Hold::RateLimited(action.kind));
            self.pending = Some((i, action));
            return;
        }
        self.hold = None;
        match world.send(&action) {
            Ok(id) => {
                self.settings.rates.note(action.kind, now);
                self.sent += 1;
                let text = format!("{name}: {}.", action.what);
                if action.is_routine() {
                    self.detail(LineKind::Decision, &text);
                } else {
                    self.line(LineKind::Decision, &text);
                }
                self.slots[i].state = ActivityState::WaitingForServer;
                self.in_flight = Some(InFlight {
                    slot: i,
                    id,
                    sent: now,
                    timeout: action.timeout,
                    routine: action.is_routine(),
                    kind: action.kind,
                    what: action.what,
                });
            }
            Err(why) => {
                self.line(
                    LineKind::Refusal,
                    &format!("{name}: {} was not sent: {why}", action.what),
                );
                let after = self.slots[i]
                    .activity
                    .answered(&Answer::Refused(why), &view);
                self.apply(i, after);
            }
        }
    }

    // The watchdog
    // ---------------------------------------------------------------------------------------------

    fn watch(&mut self, world: &mut W, obs: &Observation, now: Duration) {
        let running = self
            .current
            .filter(|_| self.paused.is_none() && self.hold.is_none())
            .and_then(|i| {
                let a = &self.slots[i].activity;
                matches!(
                    self.slots[i].state,
                    ActivityState::Running | ActivityState::WaitingForServer
                )
                .then(|| Running {
                    id: a.id().to_owned(),
                    name: a.name().to_owned(),
                    signals: a.signals().to_vec(),
                    stall_after: a.stall_after(),
                    may_recall: world.can_recall()
                        && a.feature().is_none_or(|f| {
                            !self
                                .gate_now(world, f, Some(AutoDomain::Nav), obs.player_killer)
                                .is_refused()
                        }),
                })
            });
        let vendor_trip = self.on.contains(&BotFeature::VendorTrip)
            && !self
                .gate_now(world, BotFeature::VendorTrip, None, obs.player_killer)
                .is_refused();
        let signals = std::mem::take(&mut self.signals);
        let verdict = self.watchdog.check(&Watch {
            now,
            world: obs,
            signals: &signals,
            run_started: self.run_started.filter(|_| !self.on.is_empty()),
            running: running.as_ref(),
            max_session_hours: self.max_session_hours,
            needs_pack_room: self.on.contains(&BotFeature::Loot),
            vendor_trip,
            away_since: self.away_since,
        });
        match verdict {
            Verdict::Fine => {}
            Verdict::Stop(stop) => self.end(world, Ending::Hard(stop)),
            Verdict::Escalate {
                step,
                activity,
                place,
                stalled_for,
            } => {
                self.line(
                    LineKind::Decision,
                    &format!(
                        "{activity} made no progress for {}, so automation is {}.",
                        spoken(stalled_for),
                        step.doing()
                    ),
                );
                match step {
                    Escalation::Retry => {
                        if let Some(i) = self.current {
                            self.slots[i].activity.reset();
                        }
                        self.in_flight = None;
                        self.pending = None;
                    }
                    Escalation::Unstick => world.unstick(),
                    Escalation::LastGoodPlace => {
                        if let Some(p) = place {
                            world.go_to(&p);
                        }
                    }
                    Escalation::Recall => {
                        if !world.recall() {
                            self.line(LineKind::Note, "There was no recall to use.");
                        }
                    }
                    Escalation::Stop => {}
                }
            }
        }
    }

    /// The run ends: every feature off, nothing in flight, movement and casting stopped; a panic
    /// or a stop the player didn't ask for also goes to peace mode.
    fn end(&mut self, world: &mut W, ending: Ending) {
        let now = self.clock.now();
        for s in &mut self.slots {
            s.activity.reset();
            if !matches!(s.state, ActivityState::Refused(_)) {
                s.state = ActivityState::Idle;
            }
        }
        self.on.clear();
        self.away.clear();
        self.away_since = None;
        self.in_flight = None;
        self.pending = None;
        self.current = None;
        self.hold = None;
        self.paused = None;
        self.run_started = None;
        world.halt();
        let sentence = match &ending {
            Ending::Player => "Stopped by you.".to_owned(),
            Ending::Panic => "Stopped by the panic key. Peace mode was asked for.".to_owned(),
            Ending::Hard(stop) => stop.sentence(),
        };
        if !matches!(ending, Ending::Player) {
            world.peace();
        }
        let held: Vec<BotFeature> = self.leases.keys().copied().collect();
        for f in held {
            self.revoke(f, &sentence);
        }
        self.line(LineKind::Stop, &sentence);
        if let Ending::Hard(_) = ending {
            world.tell(&sentence);
            self.log.save_crash_record();
            self.log_out_at = self.settings.limits.log_out_after.map(|d| now + d);
        }
        self.stopped = Some(sentence);
        self.hard = match ending {
            Ending::Hard(stop) => Some(stop),
            Ending::Player | Ending::Panic => None,
        };
    }

    // What the window shows
    // ---------------------------------------------------------------------------------------------

    /// The run as a whole.
    #[must_use]
    pub fn phase(&self) -> Phase {
        if self.on.is_empty() {
            return self.stopped.clone().map_or(Phase::Off, Phase::Stopped);
        }
        match self.paused {
            Some(until) => Phase::Paused { until },
            None => Phase::Running,
        }
    }

    /// The watchdog's stop that ended the run, while nothing has been turned on since.
    #[must_use]
    pub fn hard_stop(&self) -> Option<&HardStop> {
        self.hard.as_ref()
    }

    /// Whether `f` is on.
    #[must_use]
    pub fn is_on(&self, f: BotFeature) -> bool {
        self.on.contains(&f)
    }

    /// Whether any feature is on.
    #[must_use]
    pub fn any_on(&self) -> bool {
        !self.on.is_empty()
    }

    /// The state of the activity `id`.
    #[must_use]
    pub fn state_of(&self, id: &str) -> Option<&ActivityState> {
        self.slots
            .iter()
            .find(|s| s.activity.id() == id)
            .map(|s| &s.state)
    }

    /// The activity that has the turn.
    #[must_use]
    pub fn current(&self) -> Option<&str> {
        self.current.map(|i| self.slots[i].activity.id())
    }

    /// Why the activity with the turn isn't acting, if it isn't.
    #[must_use]
    pub fn hold(&self) -> Option<Hold> {
        self.hold
    }

    /// Whether an action is waiting for the server.
    #[must_use]
    pub fn in_flight(&self) -> bool {
        self.in_flight.is_some()
    }

    /// How many actions were sent.
    #[must_use]
    pub fn actions_sent(&self) -> u64 {
        self.sent
    }

    #[must_use]
    pub fn watchdog(&self) -> &Watchdog {
        &self.watchdog
    }

    /// The snapshot for the window and the chat window's Automation tab.
    #[must_use]
    pub fn status(&self) -> Status {
        let attended = self
            .last_input
            .is_some_and(|t| self.clock.now().saturating_sub(t) < self.attended_for);
        let features = BotFeature::ALL
            .into_iter()
            .map(|f| {
                let g = self.gates.get(&f);
                let state = self
                    .slots
                    .iter()
                    .filter(|s| s.activity.feature() == Some(f))
                    .map(|s| &s.state)
                    .max_by_key(|s| weight(s))
                    .cloned()
                    .unwrap_or(ActivityState::Idle);
                let report = self
                    .slots
                    .iter()
                    .filter(|s| s.activity.feature() == Some(f))
                    .map(|s| s.activity.report())
                    .find(|r| *r != Report::default())
                    .unwrap_or_default();
                FeatureStatus {
                    feature: f,
                    on: self.on.contains(&f),
                    gate: g.map_or(GateKind::Allowed, GateKind::of),
                    sentence: g.and_then(Gate::sentence),
                    away: self.away.contains(&f) || self.lease_away(attended, f),
                    state,
                    report,
                    lease: self.leases.get(&f).cloned(),
                }
            })
            .collect();
        let activities = self
            .slots
            .iter()
            .map(|s| ActivityStatus {
                id: s.activity.id().to_owned(),
                name: s.activity.name().to_owned(),
                priority: s.activity.priority(),
                feature: s.activity.feature(),
                state: s.state.clone(),
                report: s.activity.report(),
            })
            .collect();
        let phase = self.phase();
        Status {
            line: self.status_line(&phase),
            paused: matches!(phase, Phase::Paused { .. }),
            held: self.held(&phase),
            phase,
            features,
            activities,
            log_file_error: self.log.file_error().map(str::to_owned),
            context: self.ctx(self.player_killer, self.clock.now()),
        }
    }

    /// What a Dereth Network world is told: the features running (on, the run not paused, and
    /// not waiting for the player) and whether the player is at the keyboard.
    #[must_use]
    pub fn server_status(&self) -> crate::ServerStatus {
        let now = self.clock.now();
        let at_keyboard = self
            .last_input
            .is_some_and(|t| now.saturating_sub(t) < self.attended_for);
        let running = if matches!(self.phase(), Phase::Running) {
            BotFeature::ALL
                .into_iter()
                .filter(|f| {
                    self.on.contains(f)
                        && !self.away.contains(f)
                        && !self.lease_away(at_keyboard, *f)
                })
                .collect()
        } else {
            Vec::new()
        };
        crate::ServerStatus {
            running,
            at_keyboard,
        }
    }

    fn held(&self, phase: &Phase) -> Option<Held> {
        if *phase != Phase::Running {
            return None;
        }
        if !self.away.is_empty() && self.on.iter().all(|f| self.away.contains(f)) {
            return Some(Held::Away);
        }
        // The whole time the player has the controls, not only while an action waits on them.
        (self.controls_at.is_some() || self.hold == Some(Hold::PlayerHasControls))
            .then_some(Held::Controls)
    }

    fn status_line(&self, phase: &Phase) -> String {
        let now = self.clock.now();
        match phase {
            Phase::Off => return "Automation is off.".to_owned(),
            Phase::Stopped(why) => return why.clone(),
            Phase::Paused { until: None } => return "Paused.".to_owned(),
            Phase::Paused { until: Some(t) } => {
                return format!(
                    "Paused. It resumes by itself in {}.",
                    spoken(Duration::from_secs(t.saturating_sub(now).as_secs().max(1)))
                )
            }
            Phase::Running => {}
        }
        if !self.away.is_empty() && self.on.iter().all(|f| self.away.contains(f)) {
            return format!(
                "Paused until you are back at the keyboard. This server allows {} only while you are at the keyboard.",
                names(&self.away)
            );
        }
        let Some(i) = self.current else {
            return "Waiting for something to do.".to_owned();
        };
        let name = self.slots[i].activity.name();
        match self.hold {
            Some(Hold::PlayerHasControls) => {
                return "You have the controls. Automated movement and casting wait a few seconds."
                    .to_owned()
            }
            Some(Hold::RateLimited(kind)) => {
                return format!("{name}: waiting a moment before the next {}.", kind.name())
            }
            None => {}
        }
        match (&self.slots[i].state, &self.in_flight) {
            (ActivityState::WaitingForServer, Some(fl)) => {
                format!("{name}: {}, waiting for the server.", fl.what)
            }
            _ => format!("{name}: {}", self.current_why),
        }
    }
}

/// Why an action did not work, as a sentence for the log: the host's short reasons in words,
/// and a refusal code as the game words it.
fn failure_words<W: World>(world: &W, why: &str) -> String {
    let code = why
        .strip_prefix("failed (0x")
        .or_else(|| why.strip_prefix("refused (0x"))
        .and_then(|r| r.strip_suffix(')'))
        .and_then(|h| u32::from_str_radix(h, 16).ok());
    if let Some(code) = code {
        return world
            .refusal_words(code)
            .unwrap_or_else(|| "The game refused it.".to_owned());
    }
    match why {
        "busy" => "The character was busy.".to_owned(),
        "stuck" => "The character got stuck.".to_owned(),
        "interrupted" => "You moved the character.".to_owned(),
        "refused by the client" => "The game client did not send it.".to_owned(),
        "target_gone" => "The target is gone.".to_owned(),
        "travelling" => "A trip was under way.".to_owned(),
        _ => sentence(why),
    }
}

/// `text` as a sentence: its first letter a capital and one full stop at its end.
fn sentence(text: &str) -> String {
    let mut s = text.trim().trim_end_matches('.').to_owned();
    if let Some(c) = s.get(..1) {
        s.replace_range(..1, &c.to_uppercase());
    }
    s.push('.');
    s
}

/// Features named for a sentence: "Auto-Buff", "Auto-Buff and Auto-Loot", "A, B and C".
fn names(set: &BTreeSet<BotFeature>) -> String {
    let v: Vec<&str> = set.iter().map(|f| f.name()).collect();
    match v.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

impl<W: World> std::fmt::Debug for Automation<W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Automation")
            .field("phase", &self.phase())
            .field("on", &self.on)
            .field("current", &self.current())
            .finish_non_exhaustive()
    }
}
