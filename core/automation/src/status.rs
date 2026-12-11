//! The status snapshot the Automation window and the chat window's Automation tab show.

use std::time::Duration;

use pyreal_plugin_api::{BotFeature, Gate, GateContext};

use crate::activity::{ActivityState, Priority, Report};
use crate::controller::Lease;

/// The run as a whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    /// No feature is on.
    Off,
    Running,
    /// Paused by the player; a timed pause resumes by itself `until` (the engine's steady time).
    Paused {
        until: Option<Duration>,
    },
    /// Stopped by the player, a panic or the watchdog, and why.
    Stopped(String),
}

/// Why a run that is on waits instead of acting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// The player has the controls: movement and casting wait a few seconds.
    Controls,
    /// Every feature on waits for the player to come back to the keyboard.
    Away,
}

/// What the world's policy says of a feature now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GateKind {
    Allowed,
    AtTheKeyboard,
    NotAllowed,
}

impl GateKind {
    #[must_use]
    pub fn of(g: &Gate) -> Self {
        match g {
            Gate::Allowed => Self::Allowed,
            Gate::AtTheKeyboard { .. } => Self::AtTheKeyboard,
            Gate::NotAllowed { .. } => Self::NotAllowed,
        }
    }
}

/// One feature's box in the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatureStatus {
    pub feature: BotFeature,
    pub on: bool,
    pub gate: GateKind,
    /// The policy's sentence for it, when it isn't simply allowed.
    pub sentence: Option<String>,
    /// It waits for the player to come back to the keyboard.
    pub away: bool,
    /// The state of its activities, the one that matters most.
    pub state: ActivityState,
    /// What its row says: its first activity's report that says anything.
    pub report: Report,
    /// The plugin that runs it, or that turned it on, if one did.
    pub lease: Option<Lease>,
    /// Why the meta rests it ("Resting: the meta's state Sell turned fighting off."), while it does.
    pub resting: Option<String>,
    /// The meta turned it on, and it goes off with the meta.
    pub by_meta: bool,
}

/// One activity's row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityStatus {
    pub id: String,
    pub name: String,
    pub priority: Priority,
    pub feature: Option<BotFeature>,
    pub state: ActivityState,
    pub report: Report,
}

/// Everything the window shows of the engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// One line: what it is doing, or why it paused or stopped.
    pub line: String,
    pub paused: bool,
    pub phase: Phase,
    /// Why the run waits while it runs, if it does.
    pub held: Option<Held>,
    /// When the player last acted while they hold the controls, on the engine's clock: the hold
    /// ends [`crate::player_yield`] after it.
    pub controls_since: Option<Duration>,
    /// How much of that hold is left, on the engine's clock.
    pub hold_left: Option<Duration>,
    /// When a watchdog stop logs the character out, on the engine's clock, while that is pending.
    pub log_out_at: Option<Duration>,
    /// Every feature, in the policy document's order.
    pub features: Vec<FeatureStatus>,
    pub activities: Vec<ActivityStatus>,
    /// Why the log file isn't being written, if it isn't.
    pub log_file_error: Option<String>,
    /// What the gate is asked with now: the player killer status and how long the run has gone.
    pub context: GateContext,
    /// The meta switched on, if one is.
    pub meta: Option<crate::controller::MetaSwitch>,
    /// The strictest gate of the meta's chain: Auto-Combat and what it keeps on.
    pub meta_gate: GateKind,
    /// The activity the controller gave the turn, by its id, as RynthAi's arbiter writes
    /// `BotAction`. None when no activity wants it.
    pub turn: Option<String>,
}

impl Status {
    #[must_use]
    pub fn feature(&self, f: BotFeature) -> Option<&FeatureStatus> {
        self.features.iter().find(|s| s.feature == f)
    }

    #[must_use]
    pub fn activity(&self, id: &str) -> Option<&ActivityStatus> {
        self.activities.iter().find(|s| s.id == id)
    }
}

/// How much a state matters, for a feature with several activities.
pub(crate) const fn weight(s: &ActivityState) -> u8 {
    match s {
        ActivityState::Refused(_) => 6,
        ActivityState::Failed(_) => 5,
        ActivityState::WaitingForServer => 4,
        ActivityState::Running => 3,
        ActivityState::Wanting => 2,
        ActivityState::Done => 1,
        ActivityState::Idle => 0,
    }
}
