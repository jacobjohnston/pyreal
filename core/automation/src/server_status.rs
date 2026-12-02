//! What the client tells a Dereth Network world of its automation: the features running and
//! whether the player is at the keyboard, sent when that changes and at most once every 10
//! seconds. The host sends it only to a world that agreed to the message.

use std::time::Duration;

use pyreal_plugin_api::BotFeature;

/// The automation the world is told of.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServerStatus {
    /// The features running now, in the policy document's order.
    pub running: Vec<BotFeature>,
    /// The player has given input within the policy's `attended_minutes`.
    pub at_keyboard: bool,
}

impl ServerStatus {
    /// The running features by their `[bots]` policy keys, as the message names them.
    #[must_use]
    pub fn keys(&self) -> Vec<String> {
        self.running.iter().map(|f| f.key().to_owned()).collect()
    }

    /// What a change is judged by: the keyboard counts only while something runs.
    fn seen(&self) -> (&[BotFeature], Option<bool>) {
        let at = (!self.running.is_empty()).then_some(self.at_keyboard);
        (&self.running, at)
    }
}

/// When to tell the world: a change from what it was last told, no sooner than [`Self::GAP`]
/// after the last message. Asked every frame, so the last state always arrives. Nothing is sent
/// until a feature has run; a world that hears nothing takes it that nothing runs.
#[derive(Debug, Clone, Default)]
pub struct StatusOutbox {
    sent: Option<ServerStatus>,
    sent_at: Option<Duration>,
}

impl StatusOutbox {
    /// The least time between two messages.
    pub const GAP: Duration = Duration::from_secs(10);

    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The message to send at `now` (the engine's steady time) for the status `now`, if any.
    pub fn offer(&mut self, now: Duration, status: &ServerStatus) -> Option<ServerStatus> {
        let told = self.sent.clone().unwrap_or_default();
        if status.seen() == told.seen() {
            return None;
        }
        if self
            .sent_at
            .is_some_and(|t| now.saturating_sub(t) < Self::GAP)
        {
            return None;
        }
        self.sent = Some(status.clone());
        self.sent_at = Some(now);
        Some(status.clone())
    }

    /// What the world was last told.
    #[must_use]
    pub fn last_sent(&self) -> Option<&ServerStatus> {
        self.sent.as_ref()
    }
}
