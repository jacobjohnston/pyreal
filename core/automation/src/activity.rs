//! Activities: each offers what it wants with a priority, and the controller runs one at a time.

use std::time::Duration;

use pyreal_plugin_api::BotFeature;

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

/// What an activity wants, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Want {
    /// One line for the log and the status ("Strength Self runs out in a minute").
    pub why: String,
}

impl Want {
    #[must_use]
    pub fn because(why: impl Into<String>) -> Self {
        Self { why: why.into() }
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
    /// A feature with a page of its own: what the page shows.
    pub page: Option<Page>,
}

/// What a feature's own page shows, beyond its row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    BuffOthers(Box<crate::buff_others::Desk>),
    Shop(Box<crate::shop::ShopDesk>),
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
    /// The feature the world's policy gates it by; `None` for one that never acts.
    fn feature(&self) -> Option<BotFeature>;
    /// What counts as progress for it; one with none is never escalated.
    fn signals(&self) -> &[Signal] {
        &[]
    }
    /// Other features whose gate each of its actions must pass too (a restock trip is a vendor
    /// trip as well).
    fn also_gated_by(&self) -> &[BotFeature] {
        &[]
    }
    /// A feature that does its work while on: this activity waits meanwhile.
    fn yields_to(&self) -> Option<BotFeature> {
        None
    }
    /// Each of its actions waits for the player's own click, so its feature counts as attended
    /// while the player is away (the Shop with Confirm Each Sale on).
    fn attended_by_clicks(&self) -> bool {
        false
    }
    /// Its walks stop for any activity before it that wants a turn: the walk is answered
    /// [`GAVE_WAY`] and the other has its turn at once.
    fn gives_way(&self) -> bool {
        false
    }
    /// Each tick, before it observes: whether its feature is on and may act now (allowed, and not
    /// waiting for the player to come back).
    fn set_live(&mut self, _live: bool) {}
    /// Each tick's observation while its feature is on, whatever the controller is doing, so
    /// what comes once (a tell) is never missed.
    fn observe(&mut self, _view: &View<'_>) {}
    /// Requests for Claude due now, while its feature is on and automation isn't paused. The
    /// controller gates each by its feature and hands it to the world.
    fn requests(&mut self, _now: Duration) -> Vec<crate::ai::Outgoing> {
        Vec::new()
    }
    /// A request it made was not sent, and why.
    fn request_refused(&mut self, _id: u64, _why: &str) {}
    /// How long without progress before the watchdog steps in.
    fn stall_after(&self) -> Duration {
        Duration::from_secs(60)
    }
    /// Each tick while its feature is on, whether or not it is asked what it wants: the tick's
    /// events are its to read.
    fn see(&mut self, _view: &View<'_>) {}
    /// What it wants now, if anything.
    fn want(&mut self, view: &View<'_>) -> Option<Want>;
    /// Its turn: what it does next, within `budget` for work spread over ticks.
    fn next(&mut self, view: &View<'_>, budget: &mut Budget<'_>) -> Step<C>;
    /// The answer to its action.
    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After;
    /// Forget any work in hand: it was stopped, refused or told to try again.
    fn reset(&mut self) {}
    /// Lines for the log since it was last asked (a buff skipped, components short).
    fn take_notes(&mut self) -> Vec<String> {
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
