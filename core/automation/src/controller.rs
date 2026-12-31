//! The run controller: one decision a tick from the activities that want a turn, through the
//! policy gate, with one action in flight; and the switches the window drives.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::pace::{
    chat_line_fits, HAND_CAST_SECS, PLAYER_ACTIONS_TAKE_CONTROLS, PLAYER_YIELD_SECS,
};
use pyreal_plugin_api::{
    gate, AutoDomain, BotFeature, Gate, GateContext, LogCat, Reason, WorldPolicy,
};

use crate::action::{Action, ActionId, ActionKind, Body, RateLimits, CLIENT_REFUSED, HOST_TIMEOUT};
use crate::activity::{
    Activity, ActivityState, After, Answer, Priority, Report, Signal, Step, View, Want, GAVE_WAY,
    PLAYER_TOOK_OVER,
};
use crate::clock::{Budget, Clock};
use crate::log::{LineKind, Log, LogLine};
use crate::status::{weight, ActivityStatus, FeatureStatus, GateKind, Held, Phase, Status};
use crate::stuck_cast::{self, Breaker, BusyStance};
use crate::watchdog::{spoken, Escalation, HardStop, Limits, Running, Verdict, Watch, Watchdog};
use crate::world::{Observation, World};

mod chain;
mod holds;
mod lease;

pub use chain::{MetaKept, MetaSwitch, NAVIGATION};
pub use holds::BACK_AFTER;
pub use lease::{Lease, LeaseNews};

/// Said once a session when Boost Nav Priority keeps a fight or a corpse waiting behind a route.
pub const BOOST_NAV_NOTICE: &str = "Boost Nav Priority pauses combat and looting while following a route. Turn it off to hunt along the way.";

/// How long automated movement waits after the player's last input that takes the controls
/// ([`PLAYER_YIELD_SECS`]); each new input asks again. Fights, heals and buffs go on. The rule is
/// Pyreal's own: RynthAi waits for no movement of the player's.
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
pub const ONE_AT_A_TIME: [(BotFeature, BotFeature, &str); 1] = [(
    BotFeature::CombatRoute,
    BotFeature::CombatRoam,
    "A character hunts a route or an area, one at a time.",
)];

/// The player's input, as the client reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputKind {
    /// The player's own movement of the character: a key, a stick or a button that moved it.
    Movement,
    /// A click on the world.
    WorldClick,
    /// A typed command or chat line.
    Command,
    /// An action in the game: an attack, a cast, a use, a target chosen, a stance or a wield.
    Action,
    /// The player moved the camera alone: they are at the keyboard, and automation goes on.
    Camera,
    /// Any other key or click.
    Other,
}

impl InputKind {
    /// Whether it takes the controls from automation for a few seconds: the player's movement of
    /// the character, and their game actions only while [`PLAYER_ACTIONS_TAKE_CONTROLS`] is on.
    /// The camera never does.
    #[must_use]
    pub const fn takes_controls(self) -> bool {
        match self {
            Self::Movement => true,
            Self::WorldClick | Self::Action => PLAYER_ACTIONS_TAKE_CONTROLS,
            Self::Camera | Self::Command | Self::Other => false,
        }
    }
}

/// The player's input with what it was, for the log: "you moved forward".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerInput {
    pub kind: InputKind,
    pub source: Option<String>,
}

impl InputKind {
    /// This input, saying what it was.
    #[must_use]
    pub fn from_source(self, source: impl Into<String>) -> PlayerInput {
        PlayerInput {
            kind: self,
            source: Some(source.into()),
        }
    }
}

impl From<InputKind> for PlayerInput {
    fn from(kind: InputKind) -> Self {
        Self { kind, source: None }
    }
}

impl PlayerInput {
    /// What it was, in a few words.
    fn describe(&self) -> &str {
        self.source.as_deref().unwrap_or(match self.kind {
            InputKind::Movement => "you moved",
            InputKind::WorldClick => "you clicked on the world",
            InputKind::Command => "you typed a command",
            InputKind::Action => "you acted in the game",
            InputKind::Camera => "you moved the camera",
            InputKind::Other => "you pressed a key or a button",
        })
    }
}

/// Why the chosen activity isn't acting this tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// The player has the controls (movement waits; fights, heals and buffs go on).
    PlayerHasControls,
    /// The player is casting by hand.
    HandCast,
    /// Its kind of action has reached its rate limit.
    RateLimited(ActionKind),
}

/// An action held back, sent again while its activity still has the turn.
struct Pending<C> {
    slot: usize,
    action: Action<C>,
    /// When its activity chose it.
    since: Duration,
    by: Hold,
}

/// A held action older than this is chosen afresh once the player's hold ends, and a fight's walk
/// during it.
const STALE: Duration = Duration::from_secs(1);

/// The least time between two pieces of work beside the turn, across the activities.
pub const BACKGROUND_EVERY: Duration = Duration::from_secs(5);

/// The longest a request beside the turn holds the next one back.
pub const ASIDE_WAIT: Duration = Duration::from_secs(2);

/// Where a want ranks, the least first. Equal priorities go by a stated rule: one put after
/// another (a heal after combat, buffs after the loot run) last; then an urgent want first; then
/// an activity in its own class before one raised into it (Auto-Buff before Boost Loot); then,
/// of two raised, the one raised from further down (Boost Nav before Boost Loot, as RynthAi's
/// ActivityArbiter.Decide takes the route when both are on); then the one added first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    priority: Priority,
    after: bool,
    calm: bool,
    raised: bool,
    from: std::cmp::Reverse<Priority>,
    slot: usize,
}

/// Work beside the turn under way: its activity, its id and when it gives up.
#[derive(Debug, Clone, Copy)]
struct Background {
    slot: usize,
    id: ActionId,
    until: Duration,
}

/// How long a cast runs on the server once asked for: a heal waits this long for its answer
/// before stopping it (one with no answer by then is stopped).
const CAST_RUNS: Duration = Duration::from_millis(3500);

/// Whether an action in flight can stop for a heal: walks, uses, pick-ups, attacks and casts.
const fn interruptible(kind: ActionKind) -> bool {
    matches!(
        kind,
        ActionKind::Move
            | ActionKind::Use
            | ActionKind::PickUp
            | ActionKind::Attack
            | ActionKind::Cast
    )
}

/// Whether an activity waits out AutoVendor's errand: combat, looting, travel and errands, by
/// their own class, so Boost Nav or Boost Loot still waits. Heals and buffs go on (RynthAi runs
/// BuffManager ahead of AutoVendor's hold and no combat, looting or navigation during it).
fn waits_for_errand<C>(a: &dyn Activity<C>) -> bool {
    a.priority().max(a.class()) >= Priority::Combat
}

/// Why the run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Ending {
    /// Stopped by the player or by what `who` names. `players` is true when it was the player's
    /// own hands.
    Player {
        who: String,
        players: bool,
    },
    /// Stopped by the client itself, the line saying why.
    Because(String),
    /// The Automations switch in Options was turned off.
    Disabled,
    Panic,
    Hard(HardStop),
}

/// A run automation ended itself: what Start needs to go on with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndedItself {
    /// The line at the next login, when the run comes back paused.
    pub paused_line: String,
    /// What the meta had switched.
    pub meta: MetaKept,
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
    /// It waits while the player has the controls.
    yields: bool,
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
    /// The run ended without the player, until the host has read it.
    ended_itself: Option<EndedItself>,
    run_started: Option<Duration>,
    /// The run's start before this engine took it over ([`Self::go_on_run`]).
    went_on: Option<Duration>,
    current: Option<usize>,
    current_why: String,
    in_flight: Option<InFlight>,
    pending: Option<Pending<W::Command>>,
    hold: Option<Hold>,
    /// The last line saying who waits on what, so each wait is said once.
    waiting: Option<String>,
    /// The Boost Nav Priority notice was said this session.
    boost_nav_said: bool,
    last_input: Option<Duration>,
    controls_at: Option<Duration>,
    /// The player took the controls since the last tick: a yielding action in flight gives way.
    took_controls: bool,
    /// When the player last cast by hand, while automation waits for it.
    hand_cast_at: Option<Duration>,
    /// They cast since the last tick: a walk in flight stops.
    cast_by_hand: bool,
    log_out_at: Option<Duration>,
    signals: BTreeSet<Signal>,
    watchdog: Watchdog,
    log: Log,
    /// The activities' Chat Messages lines, until the client takes them.
    routine: Vec<(crate::activity::Routine, String)>,
    /// The spells the activities passed over for a component, until the client takes them.
    passed: Vec<crate::components::PassedOver>,
    max_session_hours: u32,
    /// Whether the character was a player killer at the last tick.
    player_killer: bool,
    sent: u64,
    /// The activities plugins hold, one holder each.
    leases: BTreeMap<BotFeature, Lease>,
    lease_news: Vec<LeaseNews>,
    /// Plugins holding an activity whose actions stop, the run paused or stopped.
    lease_stops: Vec<String>,
    /// How long the policy's `attended` lasts, as of the last tick.
    attended_for: Duration,
    /// Since when a feature has gone on while the player is away, carried by one that runs
    /// unattended.
    carried_since: Option<Duration>,
    fight: holds::FightSense,
    /// The hold from a death until a few seconds after the character is back.
    down: holds::Downtime,
    /// The hold while the player's own trip from Travel is under way, and a moment after.
    trip: holds::TripHold,
    heal_hold: holds::HealHold,
    /// Combat has the turn this tick because no heal is landing.
    heals_yield: bool,
    /// Since when each activity has wanted a turn and not had one.
    starving: BTreeMap<usize, Duration>,
    /// Those whose action waits for the player while Auto-Combat has something to fight: their
    /// turns are its until the player's hold ends.
    sidelined: BTreeSet<usize>,
    /// When Auto-Combat last attacked or cast: its target is locked a few seconds after.
    fought_at: Option<Duration>,
    /// Work beside the turn under way, and when the last was sent.
    background: Option<Background>,
    background_at: Option<Duration>,
    /// An activity's work while its feature is off, under way.
    off_duty: Option<Background>,
    /// The request beside the turn out now, and when it is given up on.
    aside: Option<(ActionId, Duration)>,
    /// The activity given a turn for starving and not yet taken: said once, not given again.
    granted: Option<usize>,
    /// The activity that took a turn for starving: it carries on through what it began.
    carried: Option<usize>,
    /// A corpse near was to be looted at the last decision.
    looting: bool,
    /// Its loot goes before combat.
    loot_first: bool,
    /// The full pack was said, while it stays full.
    pack_full_said: bool,
    /// The last action sent was a heal's, and when a heal's was last sent.
    last_sent_vitals: bool,
    last_vitals_at: Option<Duration>,
    /// While combat has the turn for the heals, a kit or potion may go next.
    kit_turn: bool,
    /// What each feature on was turned on by, where a keeper turned it on.
    by_meta: BTreeSet<BotFeature>,
    /// Features the meta rests, with the row's sentence.
    resting: BTreeMap<BotFeature, String>,
    /// The meta switched on.
    meta: Option<MetaSwitch>,
    /// Features turned on or off with another, for its one log line.
    joined: Vec<BotFeature>,
    /// The player's Enable RynthSuite switch: while it is off nothing starts.
    allowed: bool,
    /// The host's AutoVendor is at work: combat, looting, travel and errands wait.
    errand: bool,
    /// The health in percent and the heal line it is under, with the line's value, at the last
    /// tick: what a stop or pause says (RynthAi's MacroStopWho).
    health_line: Option<(u32, &'static str, u32)>,
    breaker: Breaker,
    busy_stance: BusyStance,
}

/// Why a start is refused while the Enable RynthSuite switch is off.
pub const AUTOMATIONS_OFF: &str = "RynthSuite is turned off in Options.";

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
            ended_itself: None,
            run_started: None,
            went_on: None,
            current: None,
            current_why: String::new(),
            in_flight: None,
            pending: None,
            hold: None,
            waiting: None,
            boost_nav_said: false,
            last_input: None,
            controls_at: None,
            took_controls: false,
            hand_cast_at: None,
            cast_by_hand: false,
            log_out_at: None,
            signals: BTreeSet::new(),
            log,
            routine: Vec::new(),
            passed: Vec::new(),
            max_session_hours: 0,
            player_killer: false,
            sent: 0,
            leases: BTreeMap::new(),
            lease_news: Vec::new(),
            lease_stops: Vec::new(),
            attended_for: pyreal_plugin_api::BotPolicy::unpublished().attended_for(),
            carried_since: None,
            fight: holds::FightSense::default(),
            down: holds::Downtime::default(),
            trip: holds::TripHold::default(),
            heal_hold: holds::HealHold::default(),
            heals_yield: false,
            starving: BTreeMap::new(),
            sidelined: BTreeSet::new(),
            fought_at: None,
            background: None,
            background_at: None,
            off_duty: None,
            aside: None,
            granted: None,
            carried: None,
            looting: false,
            loot_first: false,
            pack_full_said: false,
            last_sent_vitals: false,
            last_vitals_at: None,
            kit_turn: false,
            by_meta: BTreeSet::new(),
            resting: BTreeMap::new(),
            meta: None,
            joined: Vec::new(),
            allowed: true,
            errand: false,
            health_line: None,
            breaker: Breaker::default(),
            busy_stance: BusyStance::default(),
        }
    }

    /// Add an activity; among activities of one rank, the one added first goes first ([`Rank`]).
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

    /// A line in `cat`.
    fn line_in(&mut self, cat: LogCat, kind: LineKind, text: &str) {
        self.log
            .push(LogLine::new(self.clock.wall(), kind, text).in_cat(cat));
    }

    /// A line of routine detail in `cat`.
    fn detail_in(&mut self, cat: LogCat, kind: LineKind, text: &str) {
        self.log.push(
            LogLine::new(self.clock.wall(), kind, text)
                .in_cat(cat)
                .routine(),
        );
    }

    /// A line about the activity in slot `i`, in its category.
    fn line_of(&mut self, i: usize, kind: LineKind, text: &str) {
        let cat = self.slots[i].activity.log_cat();
        self.line_in(cat, kind, text);
    }

    /// A line of routine detail about the activity in slot `i`, in its category.
    fn detail_of(&mut self, i: usize, kind: LineKind, text: &str) {
        let cat = self.slots[i].activity.log_cat();
        self.detail_in(cat, kind, text);
    }

    #[must_use]
    pub fn log(&self) -> &Log {
        &self.log
    }

    pub fn log_mut(&mut self) -> &mut Log {
        &mut self.log
    }

    /// The wall time now, as the log's lines carry it.
    #[must_use]
    pub fn wall(&self) -> crate::clock::WallTime {
        self.clock.wall()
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
        // The player's own switch now, whoever turned it on.
        self.by_meta.remove(&f);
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
        self.switch_in(world, f, on, by_player, false)
    }

    /// Turn a feature on or off; `joined`, it is named in the line of what took it along.
    fn switch_in(
        &mut self,
        world: &mut W,
        f: BotFeature,
        on: bool,
        by_player: bool,
        joined: bool,
    ) -> Result<(), String> {
        let now = self.clock.now();
        if !on {
            let mark = self.joined.len();
            // Keep Hunting While I Am Away goes off with Auto-Combat.
            let inside: Vec<BotFeature> = self
                .on
                .iter()
                .copied()
                .filter(|u| f == BotFeature::Combat && u.goes_with() == Some(f))
                .collect();
            for u in inside {
                let _ = self.switch(world, u, false, by_player);
            }
            if self.on.remove(&f) {
                self.by_meta.remove(&f);
                self.resting.remove(&f);
                if joined {
                    self.joined.push(f);
                } else {
                    let with = self.joined.split_off(mark);
                    self.line(LineKind::Note, &with_line(f, "off", &with));
                }
                self.drop_feature(world, f, &ActivityState::Idle);
                if self.on.is_empty() {
                    self.run_started = None;
                }
            }
            return Ok(());
        }
        if self.on.contains(&f) {
            return Ok(());
        }
        if !self.allowed {
            return Err(AUTOMATIONS_OFF.to_owned());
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
        // A chain is as strict as its strictest part.
        if let Some(why) = self.chain_refusal(world, f, by_player) {
            self.set_state(f, &ActivityState::Refused(why.clone()));
            self.line(
                LineKind::Refusal,
                &format!("{} was not turned on. {why}", f.name()),
            );
            return Err(why);
        }
        if self.on.is_empty() {
            self.run_started = Some(self.went_on.unwrap_or(now));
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
        let mark = self.joined.len();
        if joined {
            self.joined.push(f);
        }
        self.keep_on(world, f, by_player);
        if !joined {
            let with = self.joined.split_off(mark);
            self.line(LineKind::Note, &with_line(f, "on", &with));
        }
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
            self.run_started = Some(self.went_on.unwrap_or(self.clock.now()));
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

    /// Take over the run of `old`, an engine on the same clock with other settings: what is turned
    /// on before the first tick goes on with its hours and its deaths.
    pub fn go_on_run(&mut self, old: &Self) {
        self.went_on = old.run_started;
        self.watchdog.go_on_from(&old.watchdog);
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
        // Picking a looter: an action the other one has held back is not sent.
        if taken && key == "looter" {
            if let Some(p) = self
                .pending
                .take_if(|p| self.slots[p.slot].activity.feature() == Some(f))
            {
                self.slots[p.slot].activity.reset();
                self.hold = None;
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
        self.pause_until(world, None, "you", true);
    }

    /// Pause until [`Self::resume`], asked by `who` ("the meta"): the line says who, and a health
    /// under a heal line with it. `players` is false where the player's own hands did not ask.
    pub fn pause_by(&mut self, world: &mut W, who: &str, players: bool) {
        self.pause_until(world, None, who, players);
    }

    /// Pause until [`Self::resume`], the log saying `why` in place of "Paused by you."
    pub fn pause_because(&mut self, world: &mut W, why: &str) {
        self.paused = Some(None);
        self.pending = None;
        world.end_fight();
        self.drop_walk();
        self.drop_attack();
        self.stop_lease_holders();
        self.line(LineKind::Stop, why);
    }

    /// Pause for `d`; it resumes by itself.
    pub fn pause_for(&mut self, world: &mut W, d: Duration) {
        let until = self.clock.now() + d;
        self.pause_until(world, Some(until), "you", true);
    }

    fn pause_until(&mut self, world: &mut W, until: Option<Duration>, who: &str, players: bool) {
        self.paused = Some(until);
        self.pending = None;
        world.end_fight();
        self.drop_walk();
        self.drop_attack();
        self.stop_lease_holders();
        let text = match until {
            None => format!("Paused by {who}."),
            Some(t) => format!(
                "Paused by {who} for {}.",
                spoken(t.saturating_sub(self.clock.now()))
            ),
        };
        let text = text + &self.stop_tail("paused", players);
        self.line(LineKind::Stop, &text);
    }

    /// What a stop or pause adds when health is under a heal line: no heal goes meanwhile, and
    /// it is flagged when the player's own hands did not stop it (RynthAi's DescribeMacroStop).
    fn stop_tail(&self, how: &str, players: bool) -> String {
        let Some((hp, line, value)) = self.health_line else {
            return String::new();
        };
        let mut t = format!(
            " Health is {hp}%, under {line} {value}%, and no heal goes while automation is {how}."
        );
        if !players {
            t.push_str(" It was not you who stopped it, and a heal was due.");
        }
        t
    }

    pub fn resume(&mut self) {
        if self.paused.take().is_some() {
            self.line(LineKind::Note, "Resumed by you.");
        }
    }

    /// End a pause the client itself made ([`Self::pause_because`]), the log saying `why`.
    pub fn resume_because(&mut self, why: &str) {
        if self.paused.take().is_some() {
            self.line(LineKind::Note, why);
        }
    }

    /// The Automations switch: turning it off stops everything that runs and refuses every start
    /// until it is turned on, which starts nothing by itself.
    pub fn set_allowed(&mut self, world: &mut W, allowed: bool) {
        if self.allowed == allowed {
            return;
        }
        self.allowed = allowed;
        if !allowed && (!self.on.is_empty() || !self.leases.is_empty() || self.meta.is_some()) {
            self.end(world, Ending::Disabled);
        }
        if !allowed {
            self.end_off_duty();
            self.paused = None;
        }
    }

    /// Whether the Automations switch is on.
    #[must_use]
    pub const fn is_allowed(&self) -> bool {
        self.allowed
    }

    /// The host's AutoVendor begins or ends its work at a vendor. While it works, activities that
    /// fight, loot, travel or run errands wait, and one of them in flight stops.
    pub fn set_errand(&mut self, world: &mut W, on: bool) {
        self.errand = on;
        if !on {
            return;
        }
        let slots = &self.slots;
        let waits = |slot: usize| waits_for_errand(slots[slot].activity.as_ref());
        self.pending.take_if(|p| waits(p.slot));
        if let Some(fl) = self.in_flight.take_if(|fl| waits(fl.slot)) {
            world.halt();
            self.slots[fl.slot].activity.reset();
            self.slots[fl.slot].state = ActivityState::Idle;
        }
    }

    /// Whether an activity of a feature that is on is on a vendor trip of its own.
    #[must_use]
    pub fn on_vendor_trip(&self) -> bool {
        self.slots.iter().any(|s| {
            s.activity.feature().is_some_and(|f| self.on.contains(&f))
                && s.activity.on_vendor_trip()
        })
    }

    /// Stop every feature, and every activity a plugin runs.
    pub fn stop_all(&mut self, world: &mut W) {
        self.stop_all_by(world, "you", true);
    }

    /// [`Self::stop_all`], asked by `who`: the line says who, and a health under a heal line
    /// with it. `players` is false where the player's own hands did not ask.
    pub fn stop_all_by(&mut self, world: &mut W, who: &str, players: bool) {
        if !self.on.is_empty() || !self.leases.is_empty() || self.meta.is_some() {
            self.end(
                world,
                Ending::Player {
                    who: who.to_owned(),
                    players,
                },
            );
        }
        self.end_off_duty();
        // A pause set with every switch off goes too.
        self.paused = None;
    }

    /// [`Self::stop_all`] by the client itself, the log saying `why` in place of "Stopped by you."
    pub fn stop_because(&mut self, world: &mut W, why: &str) {
        if !self.on.is_empty() || !self.leases.is_empty() || self.meta.is_some() {
            self.end(world, Ending::Because(why.to_owned()));
        }
        self.end_off_duty();
        self.paused = None;
    }

    /// Stop every feature and ask for peace mode.
    pub fn panic(&mut self, world: &mut W) {
        self.end(world, Ending::Panic);
    }

    /// Whether the player pressed, clicked or moved within `within`.
    #[must_use]
    pub fn input_within(&self, within: Duration) -> bool {
        self.last_input
            .is_some_and(|t| self.clock.now().saturating_sub(t) < within)
    }

    /// The player pressed a key, clicked or moved the camera.
    pub fn note_input(&mut self, input: impl Into<PlayerInput>) {
        let input = input.into();
        let kind = input.kind;
        let now = self.clock.now();
        self.last_input = Some(now);
        self.log_out_at = None;
        if !self.away.is_empty() {
            let names = names(&self.away);
            self.away.clear();
            self.away_since = None;
            self.line(
                LineKind::Note,
                &format!("{names} resumed. You are back at the keyboard."),
            );
        }
        // The Automation tab's bar says the player has the controls; the log names what started
        // the hold in one detail line.
        if kind.takes_controls() {
            let new_hold = self
                .controls_at
                .is_none_or(|t| now.saturating_sub(t) >= player_yield());
            if new_hold && (!self.on.is_empty() || !self.leases.is_empty()) {
                let text = format!("You took the controls: {}.", input.describe());
                self.detail(LineKind::Note, &text);
            }
            self.controls_at = Some(now);
            self.took_controls = true;
        }
    }

    /// The player cast a spell by hand: nothing but an emergency heal starts until a few seconds
    /// after the last one, as in RynthAi, so that their next is not refused as too busy.
    pub fn note_hand_cast(&mut self) {
        if self.hand_cast_at.is_none() && !self.on.is_empty() {
            self.detail(
                LineKind::Note,
                "Manual casting detected. Automation resumes 3 seconds after your last cast.",
            );
        }
        self.hand_cast_at = Some(self.clock.now());
        self.cast_by_hand = true;
    }

    /// Whether activity `i`'s action waits for the player's casts by hand.
    fn waits_for_hand_cast(&self, i: usize, action: &Action<W::Command>, view: &View<'_>) -> bool {
        self.hand_cast_at.is_some()
            && (action.waits_for_player()
                || matches!(action.kind, ActionKind::Use | ActionKind::PickUp))
            && !self.slots[i].activity.emergency(view)
    }

    /// The player's hold is over, and nothing waits on it.
    fn end_controls(&mut self) {
        self.controls_at = None;
        if self.hold == Some(Hold::PlayerHasControls) {
            self.hold = None;
        }
    }

    // The tick
    // ---------------------------------------------------------------------------------------------

    /// One tick: the watchdog's check when due, the policy, the server's answers, then one
    /// decision.
    pub fn tick(&mut self, world: &mut W) {
        self.went_on = None;
        self.tick_inner(world);
        let stop = self.slots.iter_mut().find_map(|s| s.activity.stops_run());
        if let Some(why) = stop {
            self.drain_notes();
            if !self.on.is_empty() {
                self.pause_because(world, &why);
            }
        }
        let over = self.slots.iter_mut().find_map(|s| s.activity.ends_run());
        if let Some(why) = over {
            self.drain_notes();
            self.stop_because(world, &why);
        }
        self.drain_notes();
    }

    /// The activities' own lines for the log.
    /// The Chat Messages lines since the last call.
    pub fn take_routine(&mut self) -> Vec<(crate::activity::Routine, String)> {
        std::mem::take(&mut self.routine)
    }

    /// The spells passed over for a missing component since the last call.
    pub fn take_passed(&mut self) -> Vec<crate::components::PassedOver> {
        std::mem::take(&mut self.passed)
    }

    fn drain_notes(&mut self) {
        let mut lines = Vec::new();
        let mut details = Vec::new();
        for s in &mut self.slots {
            let name = s.activity.name().to_owned();
            let cat = s.activity.log_cat();
            for n in s.activity.take_notes() {
                lines.push((cat, format!("{name}: {n}")));
            }
            for n in s.activity.take_details() {
                details.push((cat, format!("{name}: {n}")));
            }
            self.routine.extend(s.activity.take_routine());
            // Kept for a client that takes them; a run that never does holds only the last few.
            let over = self.routine.len().saturating_sub(200);
            self.routine.drain(..over);
            self.passed.extend(s.activity.take_passed());
            let over = self.passed.len().saturating_sub(200);
            self.passed.drain(..over);
        }
        for (cat, l) in lines {
            self.line_in(cat, LineKind::Note, &l);
        }
        for (cat, l) in details {
            self.detail_in(cat, LineKind::Note, &l);
        }
    }

    fn tick_inner(&mut self, world: &mut W) {
        let now = self.clock.now();
        let took_controls = std::mem::take(&mut self.took_controls);
        let cast_by_hand = std::mem::take(&mut self.cast_by_hand);
        let mut obs = world.observe();
        obs.wall = Some(self.clock.wall());
        let (slots, on) = (&self.slots, &self.on);
        let (fight, mut threat) = self.fight.see(&obs, now, |m| {
            slots.iter().any(|s| {
                s.activity.feature().is_some_and(|f| on.contains(&f)) && s.activity.out_of_reach(m)
            })
        });
        threat.locked = self
            .fought_at
            .is_some_and(|t| now.saturating_sub(t) < crate::fight::LOCKED_FOR);
        // Heal At from the activity that heals, switched on or not (RynthAi reads its setting),
        // and Monster Range from Auto-Combat while it runs.
        if let Some(at) = self.slots.iter().find_map(|s| s.activity.heal_at()) {
            obs.heal_at = Some(at);
        }
        if let Some(lines) = self.slots.iter().find_map(|s| s.activity.vital_lines()) {
            obs.vital_lines = Some(lines);
        }
        obs.turn = self.current.map(|i| self.slots[i].activity.id().to_owned());
        let range = self
            .slots
            .iter()
            .filter(|s| {
                s.activity.feature().is_some_and(|f| {
                    self.on.contains(&f)
                        && !self.away.contains(&f)
                        && !self.resting.contains_key(&f)
                })
            })
            .find_map(|s| s.activity.monster_range());
        threat.in_range = range.is_some_and(|r| crate::fight::within_range(&obs, &threat, r));
        threat.combat_on = range.is_some();
        obs.fight = fight;
        obs.threat = threat;
        let down = self.down.see(&obs, now);
        let trip = self.trip.see(&obs, now);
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
            self.end_controls();
        }
        if self
            .hand_cast_at
            .is_some_and(|t| now.saturating_sub(t).as_secs_f64() >= HAND_CAST_SECS)
        {
            self.hand_cast_at = None;
        }
        let (on, away, resting) = (&self.on, &self.away, &self.resting);
        let running = |f| on.contains(&f) && !away.contains(&f) && !resting.contains_key(&f);
        for s in &mut self.slots {
            s.activity.follow(&running);
        }
        self.check_gates(world, &obs, now);
        for i in 0..self.slots.len() {
            let live = self.slots[i].activity.feature().is_some() && self.runs(i);
            self.slots[i].activity.set_live(live);
        }
        let view = View { now, world: &obs };
        let on = &self.on;
        let run = self.slots.iter_mut().find_map(|s| {
            let running = s.activity.feature().is_some_and(|f| {
                on.contains(&f) && !self.away.contains(&f) && !self.resting.contains_key(&f)
            });
            running.then(|| s.activity.buff_run(&view)).flatten()
        });
        obs.buff_run = run;
        obs.run_going = !self.on.is_empty() && self.paused.is_none();
        obs.route_boosted = (0..self.slots.len()).any(|i| {
            let a = &self.slots[i].activity;
            self.runs(i) && a.class() == Priority::Travel && a.priority() < Priority::Combat
        });
        // The looting turn before the activities see the tick: Auto-Heal's lines go by it.
        obs.looting = self.looting;
        obs.loot_first = self.loot_first;
        let view = View { now, world: &obs };
        for i in 0..self.slots.len() {
            let on = match self.slots[i].activity.feature() {
                None => !self.on.is_empty(),
                Some(f) => {
                    self.on.contains(&f)
                        || self.slots[i]
                            .activity
                            .runs_under()
                            .is_some_and(|u| self.on.contains(&u))
                }
            };
            if on {
                self.slots[i].activity.observe(&view);
            }
        }
        self.take_answer(&mut *world, &obs, now);
        self.take_background(&obs, now);
        // Every activity of a feature that is on sees the tick, whoever has the turn.
        let view = View { now, world: &obs };
        let on = &self.on;
        for s in &mut self.slots {
            let under = s.activity.runs_under().is_some_and(|u| on.contains(&u));
            if s.activity.feature().is_some_and(|f| on.contains(&f)) || under {
                s.activity.see(&view);
            } else if s.activity.feature().is_some() {
                s.activity.see_off(&view);
            }
        }
        let hp = obs.character.as_deref().and_then(|c| {
            let (cur, most) = c.health;
            (most > 0).then(|| u32::try_from(u64::from(cur) * 100 / u64::from(most)).unwrap_or(100))
        });
        self.health_line = hp.and_then(|hp| {
            self.slots
                .iter()
                .find_map(|s| s.activity.health_line(&view))
                .map(|(line, value)| (hp, line, value))
        });
        self.take_off_duty(&obs, now);
        self.send_off_duty(world, &obs, now);
        if self.on.is_empty() || self.paused.is_some() {
            return;
        }
        self.went_down(world, down);
        if self.down.holding().is_some() {
            return;
        }
        self.went_down(world, trip);
        if self.trip.holding() {
            return;
        }
        self.heal_turn(&mut obs, now);
        if took_controls {
            self.yield_to_player(world, &obs, now, |fl| fl.yields);
        }
        if cast_by_hand {
            self.yield_to_player(world, &obs, now, |fl| fl.kind == ActionKind::Move);
        }
        if self.break_stuck_cast(world, &obs, now) {
            return;
        }
        self.let_go(world, &obs, now);
        self.give_way(world, &obs, now);
        self.pre_empt(world, &obs, now);
        if self.in_flight.is_none() {
            self.decide(world, &obs, now);
        }
        self.send_background(world, &obs, now);
        self.send_aside(world, &obs, now);
    }

    /// The longest a cast may stay unanswered before it is broken; zero breaks none.
    pub fn set_stuck_cast_break(&mut self, after: Duration) {
        self.breaker.break_after = after.min(stuck_cast::BREAK_AFTER_MOST);
    }

    /// RynthAi's stuck-cast breaker, and its way out of a Magic stance that answers only "too
    /// busy". Whether nothing else goes this tick.
    fn break_stuck_cast(&mut self, world: &mut W, obs: &Observation, now: Duration) -> bool {
        let in_magic = obs
            .character
            .as_ref()
            .is_some_and(|c| c.stance == crate::character::Stance::Magic);
        let by_hand = self.controls_at.is_some() || self.hand_cast_at.is_some();
        let step = self.breaker.step(
            now,
            &stuck_cast::Seen {
                cast: obs.open_cast.as_ref(),
                here: obs.position,
                heading: obs.heading,
                airborne: obs.airborne,
                in_magic,
                by_hand,
                in_portal: obs.portal_space || obs.arriving,
            },
        );
        match step {
            Some(stuck_cast::Step::Turn(heading, waited)) => {
                world.face(heading);
                let text = format!(
                    "No cast response for {}. Turning to face the target.",
                    spoken(waited)
                );
                self.detail_in(LogCat::General, LineKind::Decision, &text);
            }
            Some(stuck_cast::Step::Jump(waited)) => {
                world.jump();
                let text = format!(
                    "No cast response for {}. Jumping to interrupt the cast.",
                    spoken(waited)
                );
                self.line(LineKind::Note, &text);
            }
            Some(stuck_cast::Step::Peace(waited)) => {
                self.let_time_out(world, obs, now);
                world.peace();
                let text = format!(
                    "Still no cast response after {}. Switching to peace mode.",
                    spoken(waited)
                );
                self.line(LineKind::Note, &text);
            }
            Some(stuck_cast::Step::GiveUp(waited)) => {
                let text = format!(
                    "No cast response for {}. Resuming automation.",
                    spoken(waited)
                );
                self.line(LineKind::Note, &text);
            }
            None => {}
        }
        let free = self.in_flight.is_none()
            && obs.open_cast.is_none()
            && !by_hand
            && obs.character.as_ref().is_some_and(|c| !c.busy);
        if self.busy_stance.step(now, in_magic, free) {
            world.peace();
            self.line(
                LineKind::Note,
                "The server repeatedly reported that your character was busy. Switching to peace mode and back.",
            );
        }
        self.breaker.holds() || self.busy_stance.holds()
    }

    /// The action in flight is given up on, so what comes next does not wait behind it.
    fn let_time_out(&mut self, world: &mut W, obs: &Observation, now: Duration) {
        let Some(fl) = self.in_flight.take() else {
            return;
        };
        world.timed_out(fl.id);
        let view = View { now, world: obs };
        let after = self.slots[fl.slot]
            .activity
            .answered(&Answer::TimedOut, &view);
        self.apply(fl.slot, after);
    }

    /// The character died, or is back: from a death nothing goes on until a few seconds after it
    /// is alive and out of portal space. Portal space by itself holds nothing (RynthAi has no
    /// portal hold). The player's own trip from Travel holds the same way.
    fn went_down(&mut self, world: &mut W, change: holds::Change) {
        use holds::{Change, Down};
        match change {
            Change::None => {}
            Change::Started(down) => {
                if down != Down::Recall {
                    self.line(
                        LineKind::Note,
                        if down == Down::Dead {
                            "Automation waits while the character is dead, until 5 seconds after it is back."
                        } else {
                            "Automation waits while your trip from Travel is under way, until 5 seconds after it ends."
                        },
                    );
                    world.halt();
                    if let Some(fl) = self.in_flight.take() {
                        self.slots[fl.slot].activity.reset();
                        self.slots[fl.slot].state = ActivityState::Idle;
                    }
                    self.current = None;
                } else {
                    self.detail(
                        LineKind::Decision,
                        "Automation waits while the character recalls after its death.",
                    );
                }
                if let Some(p) = self.pending.take() {
                    self.slots[p.slot].activity.reset();
                    self.slots[p.slot].state = ActivityState::Idle;
                }
                self.hold = None;
                self.waiting = None;
            }
            Change::Ended(Down::Dead) => {
                self.line(
                    LineKind::Note,
                    "The character is back, so automation goes on.",
                );
            }
            Change::Ended(Down::Recall) => self.detail(
                LineKind::Decision,
                "The recall after the death is done, so automation goes on.",
            ),
            Change::Ended(Down::Trip) => {
                self.line(
                    LineKind::Note,
                    "Your trip from Travel is over, so automation goes on.",
                );
            }
        }
    }

    /// Under a heal line in a fight with no heal landing for a while, combat has the turn for a few
    /// seconds; a heal by kit or potion still goes.
    fn heal_turn(&mut self, obs: &mut Observation, now: Duration) {
        let view = View { now, world: obs };
        let mut under = false;
        let mut under_way = false;
        for j in 0..self.slots.len() {
            if !self.enabled(j) || self.slots[j].activity.priority() != Priority::Vitals {
                continue;
            }
            // Only health under a heal line counts, where the activity can say.
            let urgent = self.slots[j].activity.want(&view).is_some_and(|w| w.urgent);
            let a = &self.slots[j].activity;
            under_way |= a.heal_under_way(now);
            if a.heal_due(&view).unwrap_or(urgent) {
                under = true;
                break;
            }
        }
        let health = obs.character.as_ref().map(|c| c.health);
        match self.heal_hold.see(under, obs.fight.on(), health, now, under_way) {
            holds::HealChange::None => {}
            holds::HealChange::Started => self.detail(
                LineKind::Decision,
                "No heal has landed for 6 seconds in the fight, so combat has the turn for 5 seconds. Kits and potions still go.",
            ),
            holds::HealChange::Ended(why) => self.detail(
                LineKind::Decision,
                &format!("The heals have the turn again because {why}."),
            ),
        }
        self.heals_yield = self.heal_hold.released(now);
        obs.heal_hold = self.heals_yield;
        self.kit_turn = !self.last_sent_vitals
            && self
                .last_vitals_at
                .is_none_or(|t| now.saturating_sub(t) >= holds::KIT_EVERY);
    }

    /// Where activity `i`'s want ranks. While combat has the turn for the heals, a heal that
    /// changes the stance goes after it, and a kit or potion takes turns with combat; while a
    /// corpse near is to be looted, what waits for loot goes after it.
    fn rank(&self, i: usize, want: &Want, looting: bool) -> Rank {
        let a = &self.slots[i].activity;
        let p = a.priority();
        let after_combat = self.heals_yield
            && p == Priority::Vitals
            && a.heals_next()
            && (!a.next_is_kit_or_potion() || !self.kit_turn);
        let after_loot = looting && want.waits_for_loot && p < Priority::Loot;
        let (priority, after) = if after_combat {
            (Priority::Combat, true)
        } else if after_loot {
            (Priority::Loot, true)
        } else {
            (p, false)
        };
        Rank {
            priority,
            after,
            calm: !want.urgent,
            raised: p < a.class(),
            from: std::cmp::Reverse(a.class().max(p)),
            slot: i,
        }
    }

    /// Whether activity `i` is Auto-Combat's fighting.
    fn fights(&self, i: usize) -> bool {
        let a = &self.slots[i].activity;
        a.feature() == Some(BotFeature::Combat) && a.priority() == Priority::Combat
    }

    /// Whether activity `i` is Auto-Heal or Auto-Buff, which walk nowhere.
    fn heals_or_buffs(&self, i: usize) -> bool {
        matches!(
            self.slots[i].activity.feature(),
            Some(BotFeature::Vitals | BotFeature::SelfBuff)
        )
    }

    /// Whether activity `i`'s action waits while the player has the controls. As in RynthAi,
    /// Auto-Heal and Auto-Buff go on, and so do Auto-Combat's stances, wields, turns, casts and
    /// attacks; its walks wait.
    fn waits_for_player(&self, i: usize, action: &Action<W::Command>) -> bool {
        action.waits_for_player()
            && !self.heals_or_buffs(i)
            && !(self.fights(i) && action.domain == Some(AutoDomain::Combat))
    }

    /// An action in flight that waits for the player stops when the player takes the controls,
    /// and goes again once the hold ends.
    fn yield_to_player(
        &mut self,
        world: &mut W,
        obs: &Observation,
        now: Duration,
        stops: impl Fn(&InFlight) -> bool,
    ) {
        let Some(fl) = self.in_flight.take_if(|fl| stops(fl)) else {
            return;
        };
        world.halt();
        let name = self.slots[fl.slot].activity.name().to_owned();
        self.detail_of(
            fl.slot,
            LineKind::Decision,
            &format!("{name} gave way to you."),
        );
        let view = View { now, world: obs };
        let after = self.slots[fl.slot]
            .activity
            .answered(&Answer::Failed(PLAYER_TOOK_OVER.into()), &view);
        self.apply(fl.slot, after);
    }

    /// A walk or use in flight its own activity no longer wants stops.
    fn let_go(&mut self, world: &mut W, obs: &Observation, now: Duration) {
        let Some(fl) = self.in_flight.clone() else {
            return;
        };
        let slot = fl.slot;
        let view = View { now, world: obs };
        if !self.slots[slot].activity.lets_go(&view) {
            return;
        }
        if fl.kind == ActionKind::Move {
            world.halt();
        } else {
            world.cancel(fl.id);
        }
        self.in_flight = None;
        let name = self.slots[slot].activity.name().to_owned();
        self.detail_of(
            slot,
            LineKind::Decision,
            &format!("{name} let go of {}.", fl.what),
        );
        let after = self.slots[slot]
            .activity
            .answered(&Answer::Failed(crate::activity::LET_GO.into()), &view);
        self.apply(slot, after);
    }

    /// A walk in flight, or any action of an activity that gives way, stopped by a halt: no answer
    /// comes for it, so it is dropped and the activity starts afresh.
    fn drop_walk(&mut self) {
        let Some((slot, kind)) = self.in_flight.as_ref().map(|fl| (fl.slot, fl.kind)) else {
            return;
        };
        if kind == ActionKind::Move || self.slots[slot].activity.gives_way() {
            self.in_flight = None;
            self.slots[slot].activity.reset();
        }
    }

    /// An attack in flight aborted by a pause: no answer comes for it, so it is dropped and goes
    /// again once automation resumes.
    fn drop_attack(&mut self) {
        let Some(fl) = self.in_flight.take_if(|fl| fl.kind == ActionKind::Attack) else {
            return;
        };
        let view = View {
            now: self.clock.now(),
            world: &Observation::default(),
        };
        let after = self.slots[fl.slot]
            .activity
            .answered(&Answer::Failed(PLAYER_TOOK_OVER.into()), &view);
        self.apply(fl.slot, after);
    }

    /// A walk in flight of an activity that gives way stops for any enabled activity before it
    /// that wants a turn, or for the one it yields to.
    fn give_way(&mut self, world: &mut W, obs: &Observation, now: Duration) {
        let Some(slot) = self.in_flight.as_ref().map(|fl| fl.slot) else {
            return;
        };
        if !self.slots[slot].activity.gives_way() {
            return;
        }
        let view = View { now, world: obs };
        let p = self.slots[slot].activity.priority();
        let mut first = self.waits_on(slot).map(str::to_owned);
        for j in 0..self.slots.len() {
            if first.is_some() {
                break;
            }
            if j == slot || !self.enabled(j) || self.slots[j].activity.priority() >= p {
                continue;
            }
            if self.slots[j].activity.want(&view).is_some() {
                first = Some(self.slots[j].activity.name().to_owned());
            }
        }
        let Some(other) = first else {
            return;
        };
        world.halt();
        self.in_flight = None;
        let name = self.slots[slot].activity.name().to_owned();
        self.detail_of(
            slot,
            LineKind::Decision,
            &format!("{name} gave way to {other}."),
        );
        let after = self.slots[slot]
            .activity
            .answered(&Answer::Failed(GAVE_WAY.into()), &view);
        self.apply(slot, after);
    }

    /// An action in flight stops for a want that may cut in: an urgent want of another, for an
    /// activity that gives way to heals; Auto-Combat wanting a turn, for a walk or use of an
    /// activity that gives way to fights and lets it cut in. Any other activity before it that
    /// wants a turn waits, and the log says so.
    fn pre_empt(&mut self, world: &mut W, obs: &Observation, now: Duration) {
        let Some(fl) = self.in_flight.as_ref() else {
            return;
        };
        let (slot, id, kind, what) = (fl.slot, fl.id, fl.kind, fl.what.clone());
        let a = &self.slots[slot].activity;
        let p = a.priority();
        // A cast just begun runs on the server whatever the client does: a heal waits for its
        // answer rather than stopping it and queueing behind it.
        let committed = kind == ActionKind::Cast && now.saturating_sub(fl.sent) < CAST_RUNS;
        let heals_first = a.gives_way_to_heals() && interruptible(kind) && !committed;
        // Combat takes the turn from a loot walk or open at Monster Range (RynthAi's arbiter).
        // A turn given for starving gives way only to a monster close or striking.
        let fights_first = a.gives_way_to_fights()
            && matches!(kind, ActionKind::Move | ActionKind::Use)
            && a.fight_cuts_in(&obs.threat, self.carried == Some(slot));
        let view = View { now, world: obs };
        // Each want before its rank: a priority may change with the want.
        let mut wants: Vec<(usize, Want)> = Vec::new();
        for j in 0..self.slots.len() {
            if j == slot || !self.enabled(j) {
                continue;
            }
            let aj = &self.slots[j].activity;
            let may = aj.priority().min(aj.class()) < p
                || (heals_first && aj.priority() <= Priority::Vitals)
                || (fights_first && self.fights(j));
            if !may {
                continue;
            }
            if let Some(w) = self.slots[j].activity.want(&view) {
                wants.push((j, w));
            }
        }
        // The loot run under way counts, its action in flight.
        let looting =
            wants.iter().any(|(_, w)| w.looting) || (self.looting && self.current == Some(slot));
        let mut cut_in = None;
        let mut waiter = None;
        for (j, w) in &wants {
            let j = *j;
            // A want that waits for the loot (the corpse wait) never cuts into it.
            if fights_first && self.fights(j) && !w.waits_for_loot {
                cut_in = Some(j);
                break;
            }
            let r = self.rank(j, w, looting);
            let after_combat = r.after && r.priority == Priority::Combat;
            let yields = self.heals_yield && self.slots[j].activity.priority() == Priority::Vitals;
            if after_combat
                || yields
                || (r.priority >= p && !(heals_first && r.priority <= Priority::Vitals))
            {
                continue;
            }
            if w.urgent && heals_first {
                cut_in = Some(j);
                break;
            }
            waiter.get_or_insert(j);
        }
        let name = self.slots[slot].activity.name().to_owned();
        let Some(j) = cut_in else {
            if let Some(j) = waiter {
                let other = self.slots[j].activity.name().to_owned();
                self.say_wait(format!("{other} waits until {name} has finished {what}."));
            }
            return;
        };
        world.cancel(id);
        self.in_flight = None;
        let other = self.slots[j].activity.name().to_owned();
        self.waiting = None;
        self.detail_of(
            slot,
            LineKind::Decision,
            &format!("{name} gave way to {other}: {what} was stopped."),
        );
        let after = self.slots[slot]
            .activity
            .answered(&Answer::Failed(GAVE_WAY.into()), &view);
        self.apply(slot, after);
    }

    /// Boost Nav Priority put the route ahead of a fight or a corpse that wanted a turn: said
    /// once a session, as the flag may have come on quietly (RynthAi's `NoteBoostNavSkip`).
    fn note_boost_nav(&mut self, world: &mut W, chosen: usize, wants: &[Option<Want>]) {
        let a = &self.slots[chosen].activity;
        if self.boost_nav_said || a.class() != Priority::Travel || a.priority() >= Priority::Combat
        {
            return;
        }
        let skipped = wants
            .iter()
            .enumerate()
            .filter(|(j, w)| *j != chosen && w.is_some())
            .find_map(|(j, _)| match self.slots[j].activity.class() {
                Priority::Combat => Some("a fight"),
                Priority::Loot => Some("a corpse"),
                _ => None,
            });
        let Some(skipped) = skipped else {
            return;
        };
        self.boost_nav_said = true;
        self.detail(
            LineKind::Note,
            &format!("{BOOST_NAV_NOTICE} It skipped {skipped}."),
        );
        world.tell(BOOST_NAV_NOTICE);
    }

    /// A routine line saying who waits on what, once for each wait.
    fn say_wait(&mut self, text: String) {
        if self.waiting.as_deref() != Some(text.as_str()) {
            self.detail(LineKind::Decision, &text);
            self.waiting = Some(text);
        }
    }

    /// What the gate weighs now: the character's PK status and how long the run has gone.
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
        // A meta runs only where Auto-Combat and what it needs are allowed, switched on or not.
        if self.meta.is_some() {
            let refused = std::iter::once(BotFeature::Combat)
                .chain(BotFeature::Combat.needs_allowed().iter().copied())
                .find(|c| {
                    gates
                        .iter()
                        .any(|(f, g)| f == c && matches!(g, Gate::NotAllowed { .. }))
                });
            if let Some(f) = refused {
                self.meta_off(world, Some(&format!("It needs {}.", f.name())));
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
                    Gate::AtTheKeyboard { .. } if !attended => {
                        if self.away.insert(f) {
                            self.line(
                                LineKind::Stop,
                                &format!(
                                    "{} paused after {} of inactivity. This server requires attended play. The feature resumes automatically when you return to the keyboard.",
                                    f.name(),
                                    spoken(world.policy().bots.attended_for())
                                ),
                            );
                            if self.current_feature() == Some(f) {
                                self.pending = None;
                                world.end_fight();
                                self.drop_walk();
                                self.drop_attack();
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
        self.by_meta.remove(&f);
        self.resting.remove(&f);
        // A chain is as strict as its strictest part: what needs `f` stops with it.
        let keepers: Vec<BotFeature> = self
            .on
            .iter()
            .copied()
            .filter(|k| k.needs_allowed().contains(&f))
            .collect();
        for k in keepers {
            let why = format!(
                "{} needs {}, which this server doesn't allow.",
                k.name(),
                f.name()
            );
            self.refuse_for(world, k, &why);
        }
        if self.on.is_empty() {
            self.run_started = None;
        }
    }

    /// `f` stops because a feature it needs was refused.
    fn refuse_for(&mut self, world: &mut W, f: BotFeature, why: &str) {
        let inside: Vec<BotFeature> = self
            .on
            .iter()
            .copied()
            .filter(|u| u.goes_with() == Some(f))
            .collect();
        for u in inside {
            self.on.remove(&u);
            self.by_meta.remove(&u);
            self.resting.remove(&u);
            self.drop_feature(world, u, &ActivityState::Idle);
        }
        self.on.remove(&f);
        self.away.remove(&f);
        self.by_meta.remove(&f);
        self.resting.remove(&f);
        self.drop_feature(world, f, &ActivityState::Refused(why.to_owned()));
        let text = format!("{why} {} has stopped.", f.name());
        self.line(LineKind::Refusal, &text);
        world.tell(&text);
    }

    /// Stop `f`'s activities, and those running under it alone, and leave them in `state`.
    fn drop_feature(&mut self, world: &mut W, f: BotFeature, state: &ActivityState) {
        let hit: Vec<bool> = self
            .slots
            .iter()
            .map(|s| {
                let a = &s.activity;
                a.feature() == Some(f)
                    || (a.runs_under() == Some(f)
                        && a.feature().is_none_or(|own| !self.on.contains(&own)))
            })
            .collect();
        let was_current = self.current.is_some_and(|i| hit[i]);
        if self.in_flight.as_ref().is_some_and(|fl| hit[fl.slot]) {
            self.in_flight = None;
        }
        if self.pending.as_ref().is_some_and(|p| hit[p.slot]) {
            self.pending = None;
        }
        // A feature that only rests stays on.
        let off = !self.on.contains(&f);
        for (s, hit) in self.slots.iter_mut().zip(hit) {
            if !hit {
                continue;
            }
            s.activity.reset();
            if off && s.activity.feature() == Some(f) {
                s.activity.switched_off();
            }
            if s.activity.feature() == Some(f) {
                s.state = state.clone();
            } else {
                s.state = ActivityState::Idle;
            }
        }
        if was_current {
            self.current = None;
            self.hold = None;
            world.halt();
        }
        // An attack repeats after its answer, whichever activity has the turn.
        if off && f == BotFeature::Combat {
            world.end_attack();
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
        if self.errand && waits_for_errand(a.as_ref()) {
            return false;
        }
        match a.feature() {
            None => !self.on.is_empty(),
            Some(_) => self.runs(i),
        }
    }

    /// Whether activity `i`'s feature runs (on, not away and not resting), or, with its own
    /// switched off, the feature it also runs under does. One whose own is on but waits (away,
    /// resting) waits whole.
    fn runs(&self, i: usize) -> bool {
        let running = |f: BotFeature| {
            self.on.contains(&f) && !self.away.contains(&f) && !self.resting.contains_key(&f)
        };
        let a = &self.slots[i].activity;
        if self.waits_on(i).is_some() {
            return false;
        }
        let own_off = a.feature().is_none_or(|f| !self.on.contains(&f));
        a.feature().is_some_and(running) || (own_off && a.runs_under().is_some_and(running))
    }

    /// The name of what activity `i` yields to, while that holds it.
    fn waits_on(&self, i: usize) -> Option<&str> {
        let y = self.slots[i].activity.yields_to()?;
        let runs =
            self.on.contains(&y) && !self.away.contains(&y) && !self.resting.contains_key(&y);
        let mut of = self.slots.iter().map(|s| &s.activity);
        runs.then(|| of.find(|a| a.feature() == Some(y) && a.holds_travel()))?
            .map(|a| a.name())
    }

    /// The server's answer to the action in flight, or its timeout.
    fn take_answer(&mut self, world: &mut W, obs: &Observation, now: Duration) {
        let Some(fl) = &self.in_flight else {
            return;
        };
        let answer = match obs.answers.iter().find(|(id, _)| *id == fl.id) {
            Some((_, Ok(()))) => Answer::Done,
            // The host queue gave up waiting: no answer, not a failure.
            Some((_, Err(why))) if why == HOST_TIMEOUT => Answer::TimedOut,
            Some((_, Err(why))) => Answer::Failed(why.clone()),
            // A route leg the navigation is still walking has no timeout.
            None if obs.working == Some(fl.id) => return,
            None if now.saturating_sub(fl.sent) >= fl.timeout => {
                // The engine's own time ran out: the world lets go of the action, so the next
                // one does not wait behind it.
                world.timed_out(fl.id);
                Answer::TimedOut
            }
            None => return,
        };
        let Some(fl) = self.in_flight.take() else {
            return;
        };
        if answer.code() == Some(crate::activity::NO_COMPONENTS) {
            self.watchdog.no_components(now);
        }
        match fl.kind {
            ActionKind::Mode if answer == Answer::Done => {
                let stance = obs.character.as_ref().map(|c| c.stance);
                self.busy_stance
                    .changed(now, stance == Some(crate::character::Stance::Magic));
            }
            // Only the server's own word counts: done, or a refusal with its code.
            ActionKind::Cast | ActionKind::Use
                if answer == Answer::Done || answer.code().is_some() =>
            {
                let busy = answer.code() == Some(crate::activity::TOO_BUSY);
                self.busy_stance.answered(now, busy);
            }
            _ => {}
        }
        let name = self.slots[fl.slot].activity.name().to_owned();
        // The host can give up before the action's own time is over.
        let waited = now.saturating_sub(fl.sent).min(fl.timeout);
        let waited = spoken(waited + Duration::from_millis(500));
        let text = match &answer {
            Answer::Failed(why) => Some(format!(
                "{name}: {} did not work. {}",
                fl.what,
                failure_words(world, why)
            )),
            // A walk ends in the client, which gives up on it; anything else waits on the game.
            Answer::TimedOut if fl.kind == ActionKind::Move => Some(format!(
                "{name}: {} did not finish within {}.",
                fl.what, waited
            )),
            Answer::TimedOut => Some(format!(
                "{name}: {} had no answer from the game within {}.",
                fl.what, waited
            )),
            Answer::Done | Answer::Refused(_) => None,
        };
        match text {
            Some(t) if fl.routine => self.detail_of(fl.slot, LineKind::Decision, &t),
            Some(t) => self.line_of(fl.slot, LineKind::Decision, &t),
            None => {}
        }
        let view = View { now, world: obs };
        let after = self.slots[fl.slot].activity.answered(&answer, &view);
        self.apply(fl.slot, after);
    }

    /// The answer to the work beside the turn, or its timeout.
    fn take_background(&mut self, obs: &Observation, now: Duration) {
        let Some(b) = self.background else {
            return;
        };
        let answer = match obs.answers.iter().find(|(id, _)| *id == b.id) {
            Some((_, Ok(()))) => Answer::Done,
            Some((_, Err(why))) if why == HOST_TIMEOUT => Answer::TimedOut,
            Some((_, Err(why))) => Answer::Failed(why.clone()),
            None if now >= b.until => Answer::TimedOut,
            None => return,
        };
        self.background = None;
        let view = View { now, world: obs };
        self.slots[b.slot]
            .activity
            .background_answered(&answer, &view);
    }

    /// The answer to an activity's work while its feature is off, or its timeout.
    fn take_off_duty(&mut self, obs: &Observation, now: Duration) {
        let Some(b) = self.off_duty else {
            return;
        };
        let answer = match obs.answers.iter().find(|(id, _)| *id == b.id) {
            Some((_, Ok(()))) => Answer::Done,
            Some((_, Err(why))) if why == HOST_TIMEOUT => Answer::TimedOut,
            Some((_, Err(why))) => Answer::Failed(why.clone()),
            None if now >= b.until => Answer::TimedOut,
            None => return,
        };
        self.off_duty = None;
        let view = View { now, world: obs };
        self.slots[b.slot]
            .activity
            .off_duty_answered(&answer, &view);
    }

    /// A stop ends what goes on with the run paused or off.
    fn end_off_duty(&mut self) {
        for s in &mut self.slots {
            s.activity.run_ended();
        }
    }

    /// Whether the run lets an activity work while its feature is off: RynthSuite on, not paused,
    /// not after the watchdog's stop, not while dead, a Travel trip lands or AutoVendor works.
    fn may_work_off_duty(&self) -> bool {
        self.paused.is_none() && self.may_work_asked()
    }

    /// Whether the run lets a pass the player asked for go off the turn: paused or not, but not
    /// with RynthSuite off, after the watchdog's stop, while dead, while a Travel trip lands or
    /// while AutoVendor works.
    fn may_work_asked(&self) -> bool {
        self.allowed
            && self.hard.is_none()
            && self.down.holding().is_none()
            && !self.trip.holding()
            && !self.errand
    }

    /// Whether an activity whose feature is off, or one with a pass the player asked for, has
    /// work, so the client reads what it needs.
    #[must_use]
    pub fn off_duty_wanted(&self) -> bool {
        let paused = self.paused.is_some();
        self.slots.iter().any(|s| {
            let a = &s.activity;
            let Some(f) = a.feature() else {
                return false;
            };
            if self.leases.contains_key(&f) {
                return false;
            }
            let off = !self.on.contains(&f) || (paused && a.off_duty_paused());
            let may = self.may_work_off_duty() || (paused && a.off_duty_paused());
            (self.may_work_asked() && a.asked_pending())
                || (may && self.may_work_asked() && off && a.off_duty_wanted())
        })
    }

    /// An activity's work while its feature is off (RynthAi's "with macro off"): one at a time,
    /// through the server's gate as the feature's own would go, and only with the player at the
    /// keyboard where the server asks for that.
    fn send_off_duty(&mut self, world: &mut W, obs: &Observation, now: Duration) {
        if self.off_duty.is_some() || !self.may_work_asked() {
            return;
        }
        let paused = self.paused.is_some();
        let view = View { now, world: obs };
        for i in 0..self.slots.len() {
            let Some(f) = self.slots[i].activity.feature() else {
                continue;
            };
            // A feature that runs takes its own turn, and a plugin's runs it. Paused, only what the
            // player asked for goes, and the work that goes with the macro off, as RynthAi's Pets
            // tab's.
            let asked = self.slots[i].activity.asked_pending();
            let always = self.slots[i].activity.off_duty_paused();
            if self.leases.contains_key(&f)
                || (self.on.contains(&f) && !paused)
                || (paused && !asked && !always)
            {
                continue;
            }
            let Some(action) = self.slots[i].activity.off_duty(&view) else {
                continue;
            };
            let name = self.slots[i].activity.name().to_owned();
            let g = self.gate_now(world, f, action.domain, obs.player_killer);
            let refused = match g {
                Gate::Allowed => None,
                Gate::AtTheKeyboard { .. } if self.attended(world.policy(), now) => None,
                _ => Some(g.sentence().unwrap_or_default()),
            };
            let sent = match refused {
                Some(why) => Err(why),
                None => world.send(&action),
            };
            match sent {
                Ok(id) => {
                    self.sent += 1;
                    self.detail_of(
                        i,
                        LineKind::Decision,
                        &format!("{name}, while its feature is off: {}.", action.what),
                    );
                    self.off_duty = Some(Background {
                        slot: i,
                        id,
                        until: now + action.timeout,
                    });
                }
                Err(why) => {
                    self.detail_of(
                        i,
                        LineKind::Refusal,
                        &format!("{name}: {} was not sent: {why}", action.what),
                    );
                    self.slots[i]
                        .activity
                        .off_duty_answered(&Answer::Refused(why), &view);
                }
            }
            return;
        }
    }

    /// Work beside the turn (a worn item read): one at a time, at most one every
    /// [`BACKGROUND_EVERY`], never held in flight and never in the way of the turn.
    fn send_background(&mut self, world: &mut W, obs: &Observation, now: Duration) {
        if self.background.is_some() {
            return;
        }
        let paced = self
            .background_at
            .is_some_and(|t| now.saturating_sub(t) < BACKGROUND_EVERY);
        let view = View { now, world: obs };
        for i in 0..self.slots.len() {
            if !self.enabled(i) {
                continue;
            }
            let activity = &mut self.slots[i].activity;
            let now_action = activity.background_now(&view);
            let unpaced = now_action.is_some();
            let Some(action) = now_action.or_else(|| {
                if paced {
                    None
                } else {
                    activity.background(&view)
                }
            }) else {
                continue;
            };
            // A stance change beside the turn waits for the player too.
            if (self.waits_for_player(i, &action) && self.controls_at.is_some())
                || self.waits_for_hand_cast(i, &action, &view)
            {
                self.slots[i]
                    .activity
                    .background_answered(&Answer::Refused(PLAYER_TOOK_OVER.into()), &view);
                continue;
            }
            let name = self.slots[i].activity.name().to_owned();
            let refused = action.domain.and_then(|d| {
                let f = self.slots[i].activity.feature()?;
                let g = self.gate_now(world, f, Some(d), obs.player_killer);
                g.is_refused().then(|| g.sentence().unwrap_or_default())
            });
            let sent = match refused {
                Some(why) => Err(why),
                None => world.send(&action),
            };
            if !unpaced {
                self.background_at = Some(now);
            }
            match sent {
                Ok(id) => {
                    self.sent += 1;
                    self.detail_of(i, LineKind::Decision, &format!("{name}: {}.", action.what));
                    self.background = Some(Background {
                        slot: i,
                        id,
                        until: now + action.timeout,
                    });
                }
                Err(why) => {
                    self.detail_of(
                        i,
                        LineKind::Refusal,
                        &format!("{name}: {} was not sent: {why}", action.what),
                    );
                    self.slots[i]
                        .activity
                        .background_answered(&Answer::Refused(why), &view);
                }
            }
            return;
        }
    }

    /// A request beside the turn (a corpse's description): the next goes once the last is
    /// answered or [`ASIDE_WAIT`] has gone by.
    fn send_aside(&mut self, world: &mut W, obs: &Observation, now: Duration) {
        if let Some((id, until)) = self.aside {
            if now < until && !obs.answers.iter().any(|(a, _)| *a == id) {
                return;
            }
            self.aside = None;
        }
        let view = View { now, world: obs };
        for i in 0..self.slots.len() {
            if !self.enabled(i) {
                continue;
            }
            let Some(action) = self.slots[i].activity.aside(&view) else {
                continue;
            };
            let name = self.slots[i].activity.name().to_owned();
            let refused = action.domain.and_then(|d| {
                let f = self.slots[i].activity.feature()?;
                let g = self.gate_now(world, f, Some(d), obs.player_killer);
                g.is_refused().then(|| g.sentence().unwrap_or_default())
            });
            let sent = match refused {
                Some(why) => Err(why),
                None => world.send(&action),
            };
            match sent {
                Ok(id) => {
                    self.sent += 1;
                    self.detail_of(i, LineKind::Decision, &format!("{name}: {}.", action.what));
                    self.aside = Some((id, now + ASIDE_WAIT));
                }
                Err(why) => self.detail_of(
                    i,
                    LineKind::Refusal,
                    &format!("{name}: {} was not sent: {why}", action.what),
                ),
            }
            return;
        }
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
                    self.detail_of(
                        i,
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
                    self.line_of(
                        i,
                        LineKind::Decision,
                        &format!("{name}: {}", sentence(&why)),
                    );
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

    /// One decision: the highest activity that wants a turn takes it. An action held back is
    /// sent again only while its activity still has the turn.
    #[allow(clippy::too_many_lines)]
    fn decide(&mut self, world: &mut W, obs: &Observation, now: Duration) {
        let view = View { now, world: obs };
        // One that can't choose again sends its held action first.
        if let Some(p) = self
            .pending
            .take_if(|p| !self.slots[p.slot].activity.replans())
        {
            if self.enabled(p.slot) {
                self.try_send(world, obs, p.slot, p.action, p.since, now);
                return;
            }
        }
        // Every want first, then the ranks: a priority may change with the want.
        let mut wants: Vec<Option<Want>> = Vec::with_capacity(self.slots.len());
        for i in 0..self.slots.len() {
            if !self.enabled(i) {
                self.starving.remove(&i);
                self.granted = self.granted.filter(|g| *g != i);
                if matches!(
                    self.slots[i].state,
                    ActivityState::Wanting | ActivityState::Running
                ) {
                    self.slots[i].state = ActivityState::Idle;
                }
                wants.push(None);
                continue;
            }
            wants.push(self.slots[i].activity.want(&view));
        }
        let looting = wants.iter().flatten().any(|w| w.looting);
        self.looting = looting;
        self.loot_first = wants.iter().zip(&self.slots).any(|(w, s)| {
            w.as_ref().is_some_and(|w| w.looting) && s.activity.priority() < Priority::Combat
        });
        let to_fight = (0..wants.len()).any(|i| wants[i].is_some() && self.fights(i));
        if self.controls_at.is_none() || !to_fight {
            self.sidelined.clear();
        } else if let Some(p) = &self.pending {
            if p.by == Hold::PlayerHasControls && !self.fights(p.slot) {
                self.sidelined.insert(p.slot);
            }
        }
        let mut best: Option<(usize, Rank, String, bool)> = None;
        let mut whys: BTreeMap<usize, String> = BTreeMap::new();
        let mut ranks: BTreeMap<usize, Rank> = BTreeMap::new();
        for (i, want) in wants.iter().enumerate() {
            if !self.enabled(i) {
                continue;
            }
            match want {
                Some(_) if self.sidelined.contains(&i) => {}
                Some(w) => {
                    let rank = self.rank(i, w, looting);
                    ranks.insert(i, rank);
                    let s = &mut self.slots[i];
                    if !matches!(
                        s.state,
                        ActivityState::Running | ActivityState::WaitingForServer
                    ) {
                        s.state = ActivityState::Wanting;
                    }
                    self.starving.entry(i).or_insert(now);
                    whys.insert(i, w.why.clone());
                    if best.as_ref().is_none_or(|(_, bp, _, _)| rank < *bp) {
                        best = Some((i, rank, w.why.clone(), w.urgent));
                    }
                }
                None => {
                    self.starving.remove(&i);
                    // Its want dropped: a later starving is a new turn.
                    self.granted = self.granted.filter(|g| *g != i);
                    let s = &mut self.slots[i];
                    if matches!(s.state, ActivityState::Wanting | ActivityState::Running) {
                        s.state = ActivityState::Idle;
                    }
                }
            }
        }
        let mut by_starving = false;
        if let Some((j, waited)) = self.starved(best.as_ref(), &ranks, obs, now) {
            by_starving = true;
            // Said when given; a held action keeping it waiting doesn't give it again.
            let fresh = self.granted != Some(j);
            self.granted = Some(j);
            if let (true, Some((i, ..))) = (fresh, &best) {
                let text = format!(
                    "{} waited {} behind {}, so it has a turn.",
                    self.slots[j].activity.name(),
                    spoken(Duration::from_secs(waited.as_secs().max(1))),
                    self.slots[*i].activity.name()
                );
                self.detail_of(j, LineKind::Decision, &text);
            }
            best = Some((j, ranks[&j], whys.remove(&j).unwrap_or_default(), false));
        } else if let Some(j) = self.carried.filter(|j| {
            wants[*j].as_ref().is_some_and(|w| w.under_way)
                && best.as_ref().is_some_and(|(b, br, _, urgent)| {
                    *b != *j
                        && !*urgent
                        && br.priority != Priority::Safety
                        && ranks.get(j).is_some_and(|r| *r > *br)
                })
                && !obs.threat.close
        }) {
            // A starved turn carries on through what it began (a corpse opened is looted).
            by_starving = true;
            best = Some((j, ranks[&j], whys.remove(&j).unwrap_or_default(), false));
        }
        if let Some(p) = self.pending.take().filter(|p| self.enabled(p.slot)) {
            let mine = ranks
                .get(&p.slot)
                .copied()
                .unwrap_or_else(|| self.rank(p.slot, &Want::because(String::new()), looting));
            let higher = best
                .as_ref()
                .filter(|(j, bp, _, _)| {
                    *j != p.slot
                        && (self.sidelined.contains(&p.slot)
                            || (bp.priority, bp.after) < (mine.priority, mine.after))
                })
                .map(|(j, ..)| *j);
            // A fight's held walk is chosen again while the player still has the controls: there
            // may be something to attack by now.
            let fight_goes_on = self.controls_at.is_some() && self.fights(p.slot);
            let over = match p.by {
                Hold::PlayerHasControls => self.controls_at.is_none() || fight_goes_on,
                Hold::HandCast => self.hand_cast_at.is_none(),
                Hold::RateLimited(_) => false,
            };
            let fits = self.slots[p.slot].activity.still_fits(&view);
            let stale = !fits || (over && now.saturating_sub(p.since) >= STALE);
            if higher.is_none() && !stale {
                self.current = Some(p.slot);
                self.slots[p.slot].state = ActivityState::Running;
                self.try_send(world, obs, p.slot, p.action, p.since, now);
                return;
            }
            let name = self.slots[p.slot].activity.name().to_owned();
            let text = match higher {
                Some(j) => format!(
                    "{name}: {} gave way to {}.",
                    p.action.what,
                    self.slots[j].activity.name()
                ),
                None if !fits => format!(
                    "{name} skipped {} because it no longer applies.",
                    p.action.what
                ),
                None => format!(
                    "{name} reconsidered {} after {}.",
                    p.action.what,
                    if p.by == Hold::HandCast {
                        "you cast by hand"
                    } else {
                        "you had the controls"
                    }
                ),
            };
            if higher.is_some() || !fight_goes_on {
                self.detail_of(p.slot, LineKind::Decision, &text);
                self.waiting = None;
            }
            let why = if higher.is_some() || !fits {
                GAVE_WAY
            } else {
                PLAYER_TOOK_OVER
            };
            let after = self.slots[p.slot]
                .activity
                .answered(&Answer::Failed(why.into()), &view);
            self.apply(p.slot, after);
        }
        let Some((i, _, why, _)) = best else {
            self.current = None;
            self.carried = None;
            return;
        };
        self.note_boost_nav(world, i, &wants);
        self.starving.remove(&i);
        // The turn is taken.
        self.granted = self.granted.filter(|g| *g != i);
        self.carried = by_starving.then_some(i);
        if self.current != Some(i) {
            if let Some(old) = self.current {
                if matches!(self.slots[old].state, ActivityState::Running) {
                    self.slots[old].state = ActivityState::Wanting;
                }
            }
            self.current = Some(i);
            let a = &self.slots[i].activity;
            let text = format!("Chose {}: {why}", a.name());
            self.detail_of(i, LineKind::Decision, &text);
        }
        self.current_why = why;
        self.hold = None;
        self.slots[i].state = ActivityState::Running;
        let clock = Arc::clone(&self.clock);
        let mut budget = Budget::new(&*clock, self.settings.tick_time, self.settings.tick_units);
        let step = self.slots[i].activity.next(&view, &mut budget);
        match step {
            Step::Act(action) => self.try_send(world, obs, i, action, now, now),
            Step::Working => {}
            Step::Done(why) => self.apply(i, After::Done(why)),
            Step::Failed(why) => self.apply(i, After::Failed(why)),
        }
    }

    /// The activity that has waited past its cap behind `best`, the longest first; never ahead of
    /// an urgent want or a safety one, nor while a reachable monster is close or one strikes the
    /// character from further off (RynthAi's IsLootStarvedTurn, IsBeingHitByScanned).
    fn starved(
        &self,
        best: Option<&(usize, Rank, String, bool)>,
        ranks: &BTreeMap<usize, Rank>,
        obs: &Observation,
        now: Duration,
    ) -> Option<(usize, Duration)> {
        let (bi, brank, _, urgent) = best?;
        if *urgent || brank.priority == Priority::Safety || obs.threat.pressing() {
            return None;
        }
        self.starving
            .iter()
            .filter(|(j, _)| {
                *j != bi
                    && ranks
                        .get(j)
                        .is_some_and(|r| (r.priority, r.after) > (brank.priority, brank.after))
            })
            .filter_map(|(j, since)| {
                let cap = self.slots[*j].activity.starves_after()?;
                let waited = now.saturating_sub(*since);
                (waited >= cap).then_some((*j, waited))
            })
            .max_by_key(|(_, w)| *w)
    }

    /// Send an action chosen at `since`, through the action gate, the player's controls and its
    /// rate limit.
    fn try_send(
        &mut self,
        world: &mut W,
        obs: &Observation,
        i: usize,
        action: Action<W::Command>,
        since: Duration,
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
                && !self.carried(f);
            if g.is_refused() || away {
                let sentence = g.sentence().unwrap_or_default();
                self.line_of(
                    i,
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
                self.line_of(
                    i,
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
        let yields = self.waits_for_player(i, &action);
        let held = if self.waits_for_hand_cast(i, &action, &view) {
            Some(Hold::HandCast)
        } else if yields && self.controls_at.is_some() {
            Some(Hold::PlayerHasControls)
        } else if !self.settings.rates.ready(action.kind, now) {
            Some(Hold::RateLimited(action.kind))
        } else {
            None
        };
        if let Some(by) = held {
            self.say_wait(match by {
                Hold::PlayerHasControls => {
                    format!("{name} deferred {} during manual movement.", action.what)
                }
                Hold::HandCast => {
                    format!("{name} deferred {} during manual casting.", action.what)
                }
                Hold::RateLimited(kind) => format!(
                    "{name} waits a moment before the next {}: {}.",
                    kind.name(),
                    action.what
                ),
            });
            self.hold = Some(by);
            self.pending = Some(Pending {
                slot: i,
                action,
                since,
                by,
            });
            return;
        }
        self.hold = None;
        self.waiting = None;
        match world.send(&action) {
            Ok(id) => {
                self.settings.rates.note(action.kind, now);
                self.sent += 1;
                self.last_sent_vitals = self.slots[i].activity.priority() == Priority::Vitals;
                if self.fights(i) && matches!(action.kind, ActionKind::Attack | ActionKind::Cast) {
                    self.fought_at = Some(now);
                }
                if self.last_sent_vitals {
                    self.last_vitals_at = Some(now);
                }
                let text = format!("{name}: {}.", action.what);
                if action.is_routine() {
                    self.detail_of(i, LineKind::Decision, &text);
                } else {
                    self.line_of(i, LineKind::Decision, &text);
                }
                self.slots[i].state = ActivityState::WaitingForServer;
                self.in_flight = Some(InFlight {
                    slot: i,
                    id,
                    sent: now,
                    timeout: action.timeout,
                    routine: action.is_routine(),
                    yields,
                    kind: action.kind,
                    what: action.what,
                });
            }
            Err(why) => {
                self.line_of(
                    i,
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
            .filter(|_| {
                self.paused.is_none()
                    // Waiting out the limit on moves is no progress, nor a reason to forget there
                    // has been none.
                    && matches!(self.hold, None | Some(Hold::RateLimited(_)))
                    && self.down.holding().is_none()
                    && !self.trip.holding()
            })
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
        let looting = self.on.contains(&BotFeature::Loot);
        let full = obs.pack_full && looting && !vendor_trip;
        if full && !self.pack_full_said && !self.watchdog.limits.pack_full_stops {
            let text = "Your pack is full and Auto-Sell can't make room, so Auto-Loot stops looting until there is room. The rest of automation goes on.";
            self.line(LineKind::Note, text);
            world.tell(text);
        }
        self.pack_full_said = full;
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
        self.ended_itself = match &ending {
            Ending::Hard(stop) => Some(stop.paused_line()),
            Ending::Because(why) => Some(format!("Automation is paused after a stop. {why}")),
            Ending::Player { .. } | Ending::Disabled | Ending::Panic => None,
        }
        .map(|paused_line| EndedItself {
            paused_line,
            meta: self.meta_kept(),
        });
        self.end_off_duty();
        for s in &mut self.slots {
            s.activity.reset();
            s.activity.switched_off();
            if !matches!(s.state, ActivityState::Refused(_)) {
                s.state = ActivityState::Idle;
            }
        }
        if let Some(m) = self.meta.take() {
            self.line_in(
                LogCat::Meta,
                LineKind::Note,
                &format!("The meta {} was turned off with the rest.", m.name),
            );
        }
        self.on.clear();
        self.by_meta.clear();
        self.resting.clear();
        self.joined.clear();
        self.away.clear();
        self.away_since = None;
        self.in_flight = None;
        self.background = None;
        self.pending = None;
        self.current = None;
        self.hold = None;
        self.paused = None;
        self.run_started = None;
        world.end_fight();
        let sentence = match &ending {
            Ending::Player { who, players } => {
                format!("Stopped by {who}.") + &self.stop_tail("stopped", *players)
            }
            Ending::Because(why) => why.clone() + &self.stop_tail("stopped", false),
            Ending::Disabled => "Stopped because RynthSuite was turned off.".to_owned(),
            Ending::Panic => {
                "Stopped by the panic key. Peace mode was asked for.".to_owned()
                    + &self.stop_tail("stopped", true)
            }
            Ending::Hard(stop) => stop.sentence(),
        };
        if !matches!(
            ending,
            Ending::Player { .. } | Ending::Because(_) | Ending::Disabled
        ) {
            world.peace();
        }
        self.stop_lease_holders();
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
            Ending::Player { .. } | Ending::Because(_) | Ending::Disabled | Ending::Panic => None,
        };
    }

    // What the window shows
    // ---------------------------------------------------------------------------------------------

    /// The run as a whole.
    #[must_use]
    pub fn phase(&self) -> Phase {
        match self.paused {
            Some(until) => Phase::Paused { until },
            None if self.on.is_empty() && self.meta.is_none() => {
                self.stopped.clone().map_or(Phase::Off, Phase::Stopped)
            }
            None => Phase::Running,
        }
    }

    /// The watchdog's stop that ended the run, while nothing has been turned on since.
    #[must_use]
    pub fn hard_stop(&self) -> Option<&HardStop> {
        self.hard.as_ref()
    }

    /// The run automation ended itself since the last call.
    pub fn take_ended_itself(&mut self) -> Option<EndedItself> {
        self.ended_itself.take()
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

    /// Whether the player has the controls: movement, casts and uses wait ([`player_yield`]).
    #[must_use]
    pub const fn player_has_controls(&self) -> bool {
        self.controls_at.is_some()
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
                    resting: self.resting.get(&f).cloned(),
                    by_meta: self.turned_on_by_meta(f),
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
            controls_since: self.controls_at.filter(|_| phase == Phase::Running),
            hold_left: self
                .controls_at
                .filter(|_| phase == Phase::Running)
                .map(|t| player_yield().saturating_sub(self.clock.now().saturating_sub(t))),
            log_out_at: self.log_out_at,
            phase,
            features,
            activities,
            log_file_error: self.log.file_error().map(str::to_owned),
            context: self.ctx(self.player_killer, self.clock.now()),
            meta: self.meta.clone(),
            meta_gate: self.chain_gate(BotFeature::Combat),
            turn: self.current.map(|i| self.slots[i].activity.id().to_owned()),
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
                "Paused until you return to the keyboard. This server requires attended play for {}.",
                names(&self.away)
            );
        }
        let trip = self.trip.holding().then_some(holds::Down::Trip);
        match self.down.holding().or(trip) {
            Some(holds::Down::Dead) => {
                return "Waiting while the character is dead.".to_owned();
            }
            Some(holds::Down::Recall) => {
                return "Waiting while the character recalls after its death.".to_owned();
            }
            Some(holds::Down::Trip) => {
                return "Waiting while your trip from Travel is under way.".to_owned();
            }
            None => {}
        }
        let Some(i) = self.current else {
            return "Waiting for something to do.".to_owned();
        };
        let name = self.slots[i].activity.name();
        match self.hold {
            Some(Hold::PlayerHasControls) => {
                return "Manual movement detected. Automated movement will resume after a short delay."
                    .to_owned()
            }
            Some(Hold::HandCast) => {
                return "Manual casting detected. Automation resumes 3 seconds after your last cast."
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
        // The host says so when the player moves the character and when the server does.
        crate::activity::INTERRUPTED => {
            "The move was cut short, by you or by the server.".to_owned()
        }
        CLIENT_REFUSED => "The game client did not send it.".to_owned(),
        "teleported_too_recently" => {
            "The server repeatedly rejected portal travel because the previous portal was used too recently.".to_owned()
        }
        "target_gone" => "The target is gone.".to_owned(),
        crate::activity::TRAVELLING => "A trip was under way.".to_owned(),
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

/// "Auto-Combat was turned on.", or "..., with Auto-Heal." naming what went with it.
fn with_line(f: BotFeature, how: &str, with: &[BotFeature]) -> String {
    if with.is_empty() {
        format!("{} was turned {how}.", f.name())
    } else {
        format!(
            "{} was turned {how}, with {}.",
            f.name(),
            chain::listed(with)
        )
    }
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
