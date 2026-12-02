//! What an activity asks the world to do, and how fast each kind may be asked.

use std::collections::BTreeMap;
use std::time::Duration;

use pyreal_plugin_api::pace::Pace;
use pyreal_plugin_api::AutoDomain;

/// The kinds of action, each with its own rate limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ActionKind {
    Move,
    Cast,
    Attack,
    Use,
    PickUp,
    Give,
    Trade,
    Vendor,
    Chat,
    Mode,
    Recall,
}

impl ActionKind {
    pub const ALL: [Self; 11] = [
        Self::Move,
        Self::Cast,
        Self::Attack,
        Self::Use,
        Self::PickUp,
        Self::Give,
        Self::Trade,
        Self::Vendor,
        Self::Chat,
        Self::Mode,
        Self::Recall,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Move => "move",
            Self::Cast => "cast",
            Self::Attack => "attack",
            Self::Use => "use",
            Self::PickUp => "pick up",
            Self::Give => "give",
            Self::Trade => "trade",
            Self::Vendor => "vendor",
            Self::Chat => "chat",
            Self::Mode => "combat mode",
            Self::Recall => "recall",
        }
    }

    /// Whether it waits while the player has the controls: movement and casting.
    #[must_use]
    pub const fn yields_to_player(self) -> bool {
        matches!(self, Self::Move | Self::Cast | Self::Attack | Self::Recall)
    }

    /// How long the server is given to answer, when the activity does not say.
    #[must_use]
    pub const fn default_timeout(self) -> Duration {
        Duration::from_secs(match self {
            Self::Move | Self::Trade => 30,
            Self::Cast | Self::Vendor => 10,
            Self::Recall => 20,
            Self::Attack | Self::Use | Self::PickUp | Self::Give | Self::Mode => 5,
            Self::Chat => 2,
        })
    }
}

/// What an action carries: a chat line, which the controller checks against the chat limits,
/// or the world's own command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body<C> {
    Line(String),
    Command(C),
}

/// One action for the world, with what the log calls it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action<C> {
    pub kind: ActionKind,
    /// The `[automation]` domain it acts in, for the action gate.
    pub domain: Option<AutoDomain>,
    pub body: Body<C>,
    /// How long the server is given to answer.
    pub timeout: Duration,
    /// What it does, for the log and the status line ("casting Strength Self").
    pub what: String,
    /// Routine detail, kept off the chat's Automation tab: a look such as reading an item's mana.
    /// Movement, attacks, stances, pick-ups, trades, vendors and tells always are.
    pub routine: bool,
}

impl<C> Action<C> {
    /// The world's `command`.
    #[must_use]
    pub fn command(
        kind: ActionKind,
        domain: Option<AutoDomain>,
        command: C,
        what: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            domain,
            body: Body::Command(command),
            timeout: kind.default_timeout(),
            what: what.into(),
            routine: false,
        }
    }

    /// A chat line.
    #[must_use]
    pub fn say(line: impl Into<String>, what: impl Into<String>) -> Self {
        Self {
            kind: ActionKind::Chat,
            domain: Some(AutoDomain::Social),
            body: Body::Line(line.into()),
            timeout: ActionKind::Chat.default_timeout(),
            what: what.into(),
            routine: false,
        }
    }

    /// The same, as routine detail.
    #[must_use]
    pub fn routine(mut self) -> Self {
        self.routine = true;
        self
    }

    /// Whether its log lines are routine detail, kept off the chat's Automation tab.
    #[must_use]
    pub const fn is_routine(&self) -> bool {
        self.routine
            || matches!(
                self.kind,
                ActionKind::Move
                    | ActionKind::Attack
                    | ActionKind::Mode
                    | ActionKind::PickUp
                    | ActionKind::Give
                    | ActionKind::Trade
                    | ActionKind::Vendor
                    | ActionKind::Chat
            )
    }

    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

/// The world's name for an action it sent, which its answer carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ActionId(pub u64);

/// The rate limit of each kind of action: at most so many in any window.
#[derive(Debug, Clone, PartialEq)]
pub struct RateLimits {
    paces: BTreeMap<ActionKind, Pace>,
}

impl RateLimits {
    /// The limit for `kind`: at most `most` in any `window`.
    #[must_use]
    pub fn with(mut self, kind: ActionKind, most: usize, window: Duration) -> Self {
        let pace = if kind == ActionKind::Chat {
            // Never looser than the chat limit plugins keep to.
            let (m, w) = Pace::chat().limit();
            Pace::new(most.min(m), window.as_secs_f64().max(w))
        } else {
            Pace::new(most, window.as_secs_f64())
        };
        self.paces.insert(kind, pace);
        self
    }

    /// Whether an action of `kind` may go at `now`.
    pub fn ready(&mut self, kind: ActionKind, now: Duration) -> bool {
        self.paces
            .get_mut(&kind)
            .is_none_or(|p| p.ready(now.as_secs_f64()))
    }

    /// Note an action of `kind` sent at `now`.
    pub fn note(&mut self, kind: ActionKind, now: Duration) {
        if let Some(p) = self.paces.get_mut(&kind) {
            p.note(now.as_secs_f64());
        }
    }
}

impl Default for RateLimits {
    fn default() -> Self {
        let s = Duration::from_secs;
        let mut r = Self {
            paces: BTreeMap::new(),
        };
        for (kind, most, window) in [
            (ActionKind::Move, 4, s(1)),
            (ActionKind::Cast, 1, s(1)),
            (ActionKind::Attack, 2, s(1)),
            (ActionKind::Use, 2, s(1)),
            (ActionKind::PickUp, 4, s(1)),
            (ActionKind::Give, 1, s(1)),
            (ActionKind::Trade, 1, s(2)),
            (ActionKind::Vendor, 2, s(1)),
            (ActionKind::Chat, 3, s(3)),
            (ActionKind::Mode, 1, s(2)),
            (ActionKind::Recall, 1, s(10)),
        ] {
            r = r.with(kind, most, window);
        }
        r
    }
}
