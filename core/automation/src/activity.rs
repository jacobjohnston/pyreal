//! Activities: each offers what it wants with a priority, and the controller runs one at a time.

use std::time::Duration;

use pyreal_plugin_api::{BotFeature, LogCat};

/// A kind of line RynthAi's Settings > General > Chat Messages switches show in the chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Routine {
    /// `Looted [Keep] Pyreal`, for each item the looter picks up (Show Loot Pickups).
    LootPickup,
    /// Which loot rule an item matched (Show Loot Rule).
    LootRule,
    /// Why loot was or wasn't taken (Show Loot Details).
    LootDetail,
    /// `Casting: <spell>` for each buff and debuff (Show Casting).
    Casting,
    /// A rebuff done and the like (Show Progress Notes).
    Progress,
    /// What answers the player or needs them, shown whatever the switches say.
    Always,
}

use crate::action::Action;
use crate::clock::Budget;
use crate::world::Observation;

/// The fixed priority order: an earlier class always comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priority {
    Safety,
    Vitals,
    Buffs,
    Combat,
    Loot,
    Travel,
    Errands,
    Idle,
}

impl Priority {
    pub const ALL: [Self; 8] = [
        Self::Safety,
        Self::Vitals,
        Self::Buffs,
        Self::Combat,
        Self::Loot,
        Self::Travel,
        Self::Errands,
        Self::Idle,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Safety => "safety",
            Self::Vitals => "vitals",
            Self::Buffs => "buffs",
            Self::Combat => "combat",
            Self::Loot => "loot",
            Self::Travel => "travel",
            Self::Errands => "errands",
            Self::Idle => "idle",
        }
    }
}

/// Where an activity stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivityState {
    Idle,
    /// It wants a turn and a higher one has it.
    Wanting,
    Running,
    WaitingForServer,
    Done,
    /// The world's policy refuses it, and why.
    Refused(String),
    Failed(String),
}

impl ActivityState {
    /// Its name for the window and the log.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Wanting => "Wanting",
            Self::Running => "Running",
            Self::WaitingForServer => "Waiting for the server",
            Self::Done => "Done",
            Self::Refused(_) => "Refused",
            Self::Failed(_) => "Failed",
        }
    }

    /// Why it was refused or failed.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Refused(r) | Self::Failed(r) => Some(r),
            _ => None,
        }
    }
}

/// A sign of progress the watchdog watches for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Signal {
    /// The character's position changed.
    Moved,
    /// The target's health changed.
    TargetHealth,
    /// Experience or luminance was gained.
    Experience,
    /// A buff landed.
    BuffLanded,
    /// A queue entry (a buff request, a sale) was served.
    QueueServed,
}

/// The failure a walk that gave way to an activity before it is answered with.
pub const GAVE_WAY: &str = "gave way";
/// The failure a walk its own activity let go of is answered with.
pub const LET_GO: &str = "let go";

/// The host's failure for a movement the player or the server cut short.
pub const INTERRUPTED: &str = "interrupted";

/// The host's failure for a movement refused or cut short by the player's own trip from Travel.
pub const TRAVELLING: &str = "travelling";

/// The failure an action is answered with when the player takes the controls while it is under
/// way: it goes again once the hold ends, and counts as no failure of its own.
pub const PLAYER_TOOK_OVER: &str = "interrupted by the player";

/// What an activity wants, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Want {
    /// One line for the log and the status ("Strength Self runs out in a minute").
    pub why: String,
    /// A vital is under its line, or the floor is hurting the character: an action in flight of
    /// an activity that gives way to heals stops for it.
    pub urgent: bool,
    /// A corpse or chest near is to be looted: what [waits for loot](Self::waits_for_loot) goes
    /// after it.
    pub looting: bool,
    /// It waits until the corpses near are looted (a round of buffs with none running out soon).
    pub waits_for_loot: bool,
    /// It goes on with something begun (a corpse being looted): a turn given for starving
    /// carries on through it.
    pub under_way: bool,
}

impl Want {
    #[must_use]
    pub fn because(why: impl Into<String>) -> Self {
        Self {
            why: why.into(),
            urgent: false,
            looting: false,
            waits_for_loot: false,
            under_way: false,
        }
    }

    /// A want because a vital is under its line.
    #[must_use]
    pub fn urgent(why: impl Into<String>) -> Self {
        Self {
            urgent: true,
            ..Self::because(why)
        }
    }

    /// A want to loot a corpse or chest near.
    #[must_use]
    pub fn looting(why: impl Into<String>) -> Self {
        Self {
            looting: true,
            ..Self::because(why)
        }
    }

    /// The same want, going on with something begun.
    #[must_use]
    pub const fn begun(mut self) -> Self {
        self.under_way = true;
        self
    }

    /// The same want, waiting until the corpses near are looted.
    #[must_use]
    pub const fn after_loot(mut self) -> Self {
        self.waits_for_loot = true;
        self
    }
}

/// What a running activity does next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step<C> {
    /// Send this action.
    Act(Action<C>),
    /// Still working out what to do, over more ticks (its budget for this one is spent).
    Working,
    /// Finished, and how.
    Done(String),
    Failed(String),
}

/// How an action ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Done,
    /// The server said no.
    Failed(String),
    /// No answer in the action's time.
    TimedOut,
    /// The client or the policy did not let it go.
    Refused(String),
}

/// The game's refusal for a spell that fizzled.
pub const FIZZLED: u32 = 0x0402;
/// The game's "You're too busy!".
pub const TOO_BUSY: u32 = 0x001D;
/// The game's refusal of an attack or a spell in the air.
pub const IN_THE_AIR: u32 = 0x04EB;
/// The game's code for a skill too low to use or wield something.
pub const SKILL_TOO_LOW: u32 = 0x0468;
/// The game's "The lock is already unlocked."
pub const ALREADY_UNLOCKED: u32 = 0x04AF;
/// The game's refusal for a spell whose components are missing.
pub const NO_COMPONENTS: u32 = 0x0400;

impl Answer {
    /// Whether it gave way to an activity before it, to the player or to the player's trip,
    /// rather than failing.
    #[must_use]
    pub fn gave_way(&self) -> bool {
        matches!(self, Self::Failed(w) if w == GAVE_WAY || w == PLAYER_TOOK_OVER || w == TRAVELLING)
    }

    /// The game's refusal code a failure carries ("failed (0x0402)").
    #[must_use]
    pub fn code(&self) -> Option<u32> {
        let Self::Failed(why) = self else {
            return None;
        };
        let hex = why.split("0x").nth(1)?;
        let hex: String = hex.chars().take_while(char::is_ascii_hexdigit).collect();
        u32::from_str_radix(&hex, 16).ok()
    }

    /// Whether it says nothing of the method or the target: no answer in time, a fizzle, or the
    /// character too busy.
    #[must_use]
    pub fn is_soft(&self) -> bool {
        match self {
            Self::TimedOut => true,
            Self::Failed(why) => why == "busy" || matches!(self.code(), Some(FIZZLED | TOO_BUSY)),
            Self::Done | Self::Refused(_) => false,
        }
    }
}

/// What an activity makes of an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum After {
    /// More to do: it keeps its turn while it still wants it.
    More,
    Done(String),
    Failed(String),
}

/// What a feature's row in the window says of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Its settings in a line ("Profile Standard. Rebuff 5 minutes before a buff ends.").
    pub settings: Option<String>,
    /// What it is doing, or does next.
    pub doing: Option<String>,
    /// What it is doing is a problem the player should see (a full pack).
    pub warning: bool,
    /// What stops it working now (short of components, a vital nothing restores): its row's
    /// one warning line.
    pub problem: Option<String>,
    /// How long what it uses lasts ("Components for about 296 more rounds."): in its row's
    /// tooltip, and after what it is doing on the Low-Power card.
    pub supplies: Option<String>,
    /// What it can't do and why, and the rest of its detail: its row's tooltip.
    pub notes: Vec<String>,
    /// Buttons on its row the player can press in and out (Auto-Heal's hold on each vital).
    pub toggles: Vec<Toggle>,
}

/// A button on a feature's row that stays pressed in until pressed again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Toggle {
    pub label: String,
    /// Pressed in.
    pub on: bool,
    /// Its tooltip.
    pub tip: String,
}

/// A round of buffs under way, which Auto-Heal keeps out of the way of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BuffRun {
    /// The mana a buff waits to have, in points, while one waits.
    pub waits_for: Option<u32>,
}

/// How far a monster in sight counts as a fight, in metres: Auto-Combat's own reach by default.
pub const FIGHT_RANGE: f32 = 20.0;

/// Whether the character is in a fight, as the controller judges it each tick for the activities
/// that wait for one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fight {
    #[default]
    None,
    /// A monster in sight within [`FIGHT_RANGE`].
    MonsterNear,
    /// The character is attacking, or was hurt lately.
    Fighting,
    /// The character's health fell in the last few seconds.
    HealthFalling,
}

impl Fight {
    #[must_use]
    pub const fn on(self) -> bool {
        !matches!(self, Self::None)
    }

    /// Why it is a fight, for the log.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::None => "there is no fight",
            Self::MonsterNear => "a monster is within 20 meters",
            Self::Fighting => "the character is fighting",
            Self::HealthFalling => "something is hurting the character",
        }
    }
}

/// What an activity sees when asked.
#[derive(Debug, Clone, Copy)]
pub struct View<'a> {
    /// The engine's steady time.
    pub now: Duration,
    pub world: &'a Observation,
}

/// One thing the engine can do. Auto-Buff, Auto-Heal and the rest are activities; this crate
/// ships only [`IdleActivity`] and test activities.
pub trait Activity<C> {
    /// Its stable name in the log ("auto-buff").
    fn id(&self) -> &str;
    /// Its name for the player ("Auto-Buff").
    fn name(&self) -> &str;
    fn priority(&self) -> Priority;
    /// Its own class, which [`Self::priority`] may raise for a while (Boost Loot): among equal
    /// ranks, one in its own class goes first.
    fn class(&self) -> Priority {
        self.priority()
    }
    /// The feature the world's policy gates it by; `None` for one that never acts.
    fn feature(&self) -> Option<BotFeature>;
    /// Told which features are running before each tick, for one that goes with whichever of
    /// several is on: [`Self::feature`] then answers with that one.
    fn follow(&mut self, _running: &dyn Fn(BotFeature) -> bool) {}
    /// A feature besides its own that it also runs under, doing only part of its work while its
    /// own is off (Auto-Buff's Recharge Items runs with Auto-Heal). [`Self::follow`] tells it
    /// which of the two runs.
    fn runs_under(&self) -> Option<BotFeature> {
        None
    }
    /// What counts as progress for it; one with none is never escalated.
    fn signals(&self) -> &[Signal] {
        &[]
    }
    /// Other features whose gate each of its actions must pass too (Keep Hunting's looting is
    /// Auto-Loot's as well).
    fn also_gated_by(&self) -> &[BotFeature] {
        &[]
    }
    /// It is trading with a vendor on a trip of its own: AutoVendor leaves that vendor to it.
    fn on_vendor_trip(&self) -> bool {
        false
    }
    /// A feature that does its work while it runs: this activity waits meanwhile.
    fn yields_to(&self) -> Option<BotFeature> {
        None
    }
    /// Whether the activities that yield to its feature wait for it now.
    fn holds_travel(&self) -> bool {
        false
    }
    /// Its walks stop for any activity before it that wants a turn: the walk is answered
    /// [`GAVE_WAY`] and the other has its turn at once.
    fn gives_way(&self) -> bool {
        false
    }
    /// Its actions in flight stop for an [urgent](Want::urgent) want of another activity, of any
    /// priority: the action is answered [`GAVE_WAY`] and the heal has its turn at once.
    fn gives_way_to_heals(&self) -> bool {
        false
    }
    /// Its want is a health emergency: its actions go even while the player casts by hand.
    fn emergency(&self, _: &View<'_>) -> bool {
        false
    }
    /// Its next action uses a kit or a potion, which changes no stance: it keeps its place while
    /// combat has the turn because no heal is landing.
    fn next_is_kit_or_potion(&self) -> bool {
        false
    }
    /// How long it may want a turn behind the activities before it before it has one; none for
    /// one that waits as long as they want.
    fn starves_after(&self) -> Option<Duration> {
        None
    }
    /// Its walks and uses in flight stop for Auto-Combat when combat wants a turn and
    /// [`Self::fight_cuts_in`] says so: the action is answered [`GAVE_WAY`].
    fn gives_way_to_fights(&self) -> bool {
        false
    }
    /// Whether Auto-Combat wanting a turn stops its walk or use in flight, given the monsters
    /// about and whether the turn it has was given for starving. RynthAi gives combat the tick
    /// whenever a monster is within Monster Range, by the arbiter's default order in
    /// RynthAiPlugin.cs. A starved turn gives way only to a monster close or striking
    /// (IsLootStarvedTurn).
    fn fight_cuts_in(&self, threat: &crate::fight::Threat, starved: bool) -> bool {
        threat.pressing() || !starved
    }
    /// Whether health is under a heal line in a fight now: the controller's heal hold counts only
    /// that. `None` lets an urgent want stand for it.
    fn heal_due(&self, _view: &View<'_>) -> Option<bool> {
        None
    }
    /// A heal under way that combat's turn would break: a kit in use, or a caster on its way to
    /// hand for a heal. The heal hold waits for it.
    fn heal_under_way(&self, _now: Duration) -> bool {
        false
    }
    /// Its next action is for health: while combat has the turn for the heals, only that goes
    /// after combat.
    fn heals_next(&self) -> bool {
        true
    }
    /// Its Heal At, for the activity that heals: what buffs and Boost Loot weigh health against.
    fn heal_at(&self) -> Option<u32> {
        None
    }
    /// Its lines for the vitals, for the activity that heals. The ammunition top-off waits while
    /// a vital is under one.
    fn vital_lines(&self) -> Option<crate::heal::VitalLines> {
        None
    }
    /// The health line health is under now and its value, by its name ("Heal At"), for the line
    /// that says who stopped automation (RynthAi's BuffManager.HealLineNow).
    fn health_line(&self, _view: &View<'_>) -> Option<(&'static str, u32)> {
        None
    }
    /// Its Monster Range in metres, for Auto-Combat: a reachable monster within it is a fight
    /// for the item chores and for a loot walk in flight.
    fn monster_range(&self) -> Option<f32> {
        None
    }
    /// Its answers take [`GAVE_WAY`] as "choose again": an action of its own held back is dropped
    /// for an activity before it that wants a turn, rather than sent first.
    /// The round of buffs it has under way, if it keeps one up: asked of each feature that is on
    /// and running before any activity observes the tick.
    fn buff_run(&mut self, _view: &View<'_>) -> Option<BuffRun> {
        None
    }

    fn replans(&self) -> bool {
        self.gives_way() || self.gives_way_to_heals()
    }
    /// Whether its action held back can still go as it was decided.
    fn still_fits(&self, _view: &View<'_>) -> bool {
        true
    }
    /// Each tick its walk is in flight: whether it no longer wants it. The walk is stopped and
    /// answered [`LET_GO`] (a follow, which runs until stopped).
    fn lets_go(&mut self, _view: &View<'_>) -> bool {
        false
    }
    /// Work beside the turn that needs no movement (a worn item read): sent with nothing held in
    /// flight, at most one every few seconds across the activities, and never waited on.
    fn background(&mut self, _view: &View<'_>) -> Option<Action<C>> {
        None
    }
    /// Work beside the turn that is not held for the pacing of [`Self::background`], such as a pet
    /// summon, which RynthAi's heartbeat tries every tick. It is asked every tick with nothing
    /// beside the turn in flight, ahead of the paced work, and answered the same way.
    fn background_now(&mut self, _view: &View<'_>) -> Option<Action<C>> {
        None
    }
    /// The answer to its work beside the turn.
    fn background_answered(&mut self, _answer: &Answer, _view: &View<'_>) {}
    /// Work it does while its feature is off, as RynthAi's "with macro off" settings do (a drain
    /// into a mana stone): asked each tick its feature is off, never while the run is paused or
    /// after the watchdog's stop, and sent one at a time.
    fn off_duty(&mut self, _view: &View<'_>) -> Option<Action<C>> {
        None
    }
    /// The answer to its work while off.
    fn off_duty_answered(&mut self, _answer: &Answer, _view: &View<'_>) {}
    /// Whether its work while off goes while the run is paused too, as RynthAi's Pets tab keeps
    /// its healing and cosmetic pets with the macro off.
    fn off_duty_paused(&self) -> bool {
        false
    }
    /// Whether the player asked it for a pass that goes while the run is paused or its feature
    /// is off (RynthAi's /ra recharge and one-touch heals): [`Self::off_duty`] gives its steps
    /// then, never after the watchdog's stop and never while dead.
    fn asked_pending(&self) -> bool {
        false
    }
    /// Why the run stops now, once, if it does: Auto-Heal's recall went, and the run waits for
    /// the player as RynthAi's macro stays off after one.
    fn stops_run(&mut self) -> Option<String> {
        None
    }
    /// Why the run is over, once, if it is: the run stops as by [`Automation::stop_because`].
    ///
    /// [`Automation::stop_because`]: crate::Automation::stop_because
    fn ends_run(&mut self) -> Option<String> {
        None
    }

    /// Whether it has work while its feature is off, so the client reads what that needs (the
    /// pack, the chat) though the feature is off.
    fn off_duty_wanted(&self) -> bool {
        false
    }
    /// A request beside the turn that needs no movement and whose answer nothing waits on (a
    /// corpse's description, which RynthAi asks for as it scans): sent at once, one out at a
    /// time across the activities, never held for the pacing of uses and never in the way of
    /// the turn.
    fn aside(&mut self, _view: &View<'_>) -> Option<Action<C>> {
        None
    }
    /// Whether its fight passes `m` over (the server said it is out of reach, a door between): no
    /// fight for the others.
    fn out_of_reach(&self, _m: &crate::combat::Monster) -> bool {
        false
    }
    /// Each tick, before it observes: whether its feature is on and may act now (allowed, and not
    /// waiting for the player to come back).
    fn set_live(&mut self, _live: bool) {}
    /// Each tick's observation while its feature is on, whatever the controller is doing, so
    /// what comes once (a tell) is never missed.
    fn observe(&mut self, _view: &View<'_>) {}
    /// How long without progress before the watchdog steps in.
    fn stall_after(&self) -> Duration {
        Duration::from_secs(60)
    }
    /// Each tick while its feature is on, whether or not it is asked what it wants: the tick's
    /// events are its to read.
    fn see(&mut self, _view: &View<'_>) {}
    /// Each tick while its feature is off, for what its work while off reads of the tick.
    fn see_off(&mut self, _view: &View<'_>) {}
    /// What it wants now, if anything.
    fn want(&mut self, view: &View<'_>) -> Option<Want>;
    /// Its turn: what it does next, within `budget` for work spread over ticks.
    fn next(&mut self, view: &View<'_>, budget: &mut Budget<'_>) -> Step<C>;
    /// The answer to its action.
    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After;
    /// Forget any work in hand: it was stopped, refused or told to try again.
    fn reset(&mut self) {}
    /// Its feature was switched off, by the player, a stop or the world: whatever it was asked
    /// to do by hand is over. A pause is not this.
    fn switched_off(&mut self) {}
    /// The player's Stop All or the panic key, or the client's own stop, with the run on or not:
    /// what goes on with its feature off is over too.
    fn run_ended(&mut self) {}
    /// The category of its log lines.
    fn log_cat(&self) -> LogCat {
        LogCat::General
    }
    /// Lines for the log since it was last asked (a buff skipped, components short).
    fn take_notes(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// Routine lines since it was last asked (a wait begun or ended): in the window's Log, off
    /// the chat.
    fn take_details(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// The lines of RynthAi's Chat Messages kinds since it was last asked: each shown in the chat
    /// while its switch is on, and heard by the metas either way. Not added to the Log here.
    fn take_routine(&mut self) -> Vec<(Routine, String)> {
        Vec::new()
    }
    /// The spells passed over for a missing component since it was last asked.
    fn take_passed(&mut self) -> Vec<crate::components::PassedOver> {
        Vec::new()
    }
    /// What its row says.
    fn report(&self) -> Report {
        Report::default()
    }
    /// The player pressed its row's toggle `index` (of [`Report::toggles`]) in or out.
    fn set_toggle(&mut self, _index: usize, _on: bool) {}
    /// The player changed one of its settings from the window.
    ///
    /// # Errors
    /// Why the setting was not taken.
    fn set_option(&mut self, key: &str, _value: &str) -> Result<(), String> {
        Err(format!("{} has no setting {key}.", self.name()))
    }
}

/// The lowest activity: there is nothing else to do. It never acts.
#[derive(Debug, Clone, Copy, Default)]
pub struct IdleActivity;

impl<C> Activity<C> for IdleActivity {
    fn id(&self) -> &str {
        "idle"
    }

    fn name(&self) -> &str {
        "Idle"
    }

    fn priority(&self) -> Priority {
        Priority::Idle
    }

    fn feature(&self) -> Option<BotFeature> {
        None
    }

    fn want(&mut self, _: &View<'_>) -> Option<Want> {
        Some(Want::because("Nothing else to do."))
    }

    fn next(&mut self, _: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        Step::Working
    }

    fn answered(&mut self, _: &Answer, _: &View<'_>) -> After {
        After::More
    }
}
