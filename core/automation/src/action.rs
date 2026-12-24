//! What an activity asks the world to do, and how fast each kind may be asked.

use std::collections::BTreeMap;
use std::time::Duration;

use pyreal_plugin_api::pace::Pace;
use pyreal_plugin_api::AutoDomain;

/// How much longer than the host queue the engine waits, so the queue's own timeout answers first.
pub const HOST_GRACE: Duration = Duration::from_secs(1);

/// RynthAi's longest wait for the server to answer a use of something in the world, such as a
/// corpse or a door (`ActionPacer.WorldUseMaxMs`).
pub const WORLD_USE_MOST: Duration = Duration::from_millis(5000);
/// RynthAi's longest wait for the server to answer a use of something carried
/// (`ActionPacer.ItemUseMaxMs`).
pub const ITEM_USE_MOST: Duration = Duration::from_millis(3500);
/// RynthAi's longest wait for the server to answer a cast (`ActionPacer.CastMaxMs`).
pub const CAST_MOST: Duration = Duration::from_millis(7000);
/// RynthAi's longest wait for the client to read a stance change (`ActionPacer.ModeMaxMs`).
pub const MODE_MOST: Duration = Duration::from_millis(2000);

/// The host queue's answer for an action it gave up waiting on, which the engine reads as
/// [`crate::Answer::TimedOut`].
pub const HOST_TIMEOUT: &str = "timeout";
/// How the host answers an action the client's own checks kept from the server.
pub const CLIENT_REFUSED: &str = "refused by the client";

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

    /// Whether it waits while the player has the controls: movement, casting, attacks and
    /// stance changes.
    #[must_use]
    pub const fn yields_to_player(self) -> bool {
        matches!(
            self,
            Self::Move | Self::Cast | Self::Attack | Self::Recall | Self::Mode
        )
    }

    /// How long the server is given to answer, when the activity does not say. A use, a cast and
    /// a stance change have RynthAi's times (`ActionPacer`), and when one runs out the host lets
    /// go of it (see [`crate::World::timed_out`]). The rest have the host queue's time for the
    /// longest of the kind's commands, and [`HOST_GRACE`] for its answer to come.
    #[must_use]
    pub fn default_timeout(self) -> Duration {
        use pyreal_plugin_api::pace::timeout as t;
        let host = match self {
            // Walks and recalls are the host's movement, which has no queue time.
            Self::Move => return Duration::from_secs(30),
            Self::Recall => return Duration::from_secs(20),
            Self::Chat => return Duration::from_secs(2),
            // A use is of something in the world or carried, and the longer of the two is kept.
            Self::Use => return WORLD_USE_MOST.max(ITEM_USE_MOST),
            Self::Cast => return CAST_MOST,
            Self::Mode => return MODE_MOST,
            Self::Give | Self::Vendor => t::OTHER,
            Self::Attack => t::ATTACK,
            // A pick-up is a take or a join.
            Self::PickUp => t::TAKE.max(t::OTHER),
            Self::Trade => t::TRADE_OPEN.max(t::OTHER),
        };
        Duration::from_secs_f64(host) + HOST_GRACE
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
    /// It waits while the player has the controls, whatever its kind: a wield or a swap of what
    /// the character holds.
    pub yields: bool,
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
            yields: false,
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
            yields: false,
        }
    }

    /// The same, as routine detail.
    #[must_use]
    pub fn routine(mut self) -> Self {
        self.routine = true;
        self
    }

    /// The same, waiting while the player has the controls (a wield, putting a weapon back).
    #[must_use]
    pub fn yielding(mut self) -> Self {
        self.yields = true;
        self
    }

    /// Whether it waits while the player has the controls.
    #[must_use]
    pub const fn waits_for_player(&self) -> bool {
        self.yields || self.kind.yields_to_player()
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
        let (s, ms) = (Duration::from_secs, Duration::from_millis);
        let mut r = Self {
            paces: BTreeMap::new(),
        };
        for (kind, most, window) in [
            (ActionKind::Move, 4, s(1)),
            // RynthAi's Spell Cast Interval; an attack spell's own wait is Auto-Combat's.
            (ActionKind::Cast, 1, ms(400)),
            (ActionKind::Attack, 2, s(1)),
            (ActionKind::Use, 2, s(1)),
            (ActionKind::PickUp, 4, s(1)),
            (ActionKind::Give, 1, s(1)),
            (ActionKind::Trade, 1, s(2)),
            (ActionKind::Vendor, 2, s(1)),
            (ActionKind::Chat, 3, s(3)),
            // RynthAi's ModeSettleMs: the stance's animation before the next change.
            (ActionKind::Mode, 1, ms(800)),
            (ActionKind::Recall, 1, s(10)),
        ] {
            r = r.with(kind, most, window);
        }
        r
    }
}
