//! How fast automation may act, for plugins and the native engine alike: the chat line limits and
//! how long automated movement waits after the player moves the character themselves.

use std::collections::VecDeque;

/// The longest chat line automation may send, in characters.
pub const CHAT_LINE_MAX: usize = 400;
/// The most chat lines automation may send in any [`CHAT_WINDOW_SECS`].
pub const CHAT_LINES: usize = 3;
/// The window [`CHAT_LINES`] counts over, in seconds.
pub const CHAT_WINDOW_SECS: f64 = 3.0;
/// Seconds after the player moves the character themselves during which automated movement (and,
/// for the native engine, casting outside a fight) waits. The rule is Pyreal's own: RynthAi's 3 s
/// holds follow a shortcut press and a cast by hand, and none follows the player's movement.
pub const PLAYER_YIELD_SECS: f64 = 3.0;
/// Seconds after the player's last cast by hand during which RynthSuite starts nothing but an
/// emergency heal, so that their next cast is not refused as too busy (RynthAi's `HandCastHoldMs`).
pub const HAND_CAST_SECS: f64 = 3.0;
/// Whether the player's game actions that move nothing (a cast, an attack, a use, a target chosen,
/// a click on the world) start that wait too. Off, only the player's movement of the character does.
/// Moving the camera alone never starts it.
pub const PLAYER_ACTIONS_TAKE_CONTROLS: bool = false;

/// How long the host's action queue waits for an action's answer, in seconds after it is sent:
/// the one table the queue and the native engine both time actions by.
pub mod timeout {
    /// A selection, an inscription, a vendor closed, an option or an answer to a question.
    pub const QUICK: f64 = 2.0;
    /// An appraisal or a stance change.
    pub const APPRAISE: f64 = 5.0;
    pub const MODE: f64 = 5.0;
    /// An attack: a target out of reach is walked to first, and the server gives that 15 s.
    pub const ATTACK: f64 = 20.0;
    /// An item taken from the world (a corpse, a chest, the ground), walked to by the server.
    pub const TAKE: f64 = 20.0;
    /// A use on a target (a healing kit used in a fighting stance takes some ten seconds).
    pub const USE_ON: f64 = 20.0;
    pub const TRADE_OPEN: f64 = 20.0;
    /// A cast, a use and anything else.
    pub const OTHER: f64 = 10.0;
}

/// Whether `text` is one chat line automation may send: not empty, one line, at most
/// [`CHAT_LINE_MAX`] characters.
#[must_use]
pub fn chat_line_fits(text: &str) -> bool {
    !text.is_empty() && text.len() <= CHAT_LINE_MAX && !text.contains(['\n', '\r'])
}

/// At most `most` sends in any `window` seconds, on a clock in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Pace {
    most: usize,
    window: f64,
    sent: VecDeque<f64>,
}

impl Pace {
    #[must_use]
    pub fn new(most: usize, window: f64) -> Self {
        Self {
            most: most.max(1),
            window,
            sent: VecDeque::new(),
        }
    }

    /// The chat limit: [`CHAT_LINES`] in any [`CHAT_WINDOW_SECS`].
    #[must_use]
    pub fn chat() -> Self {
        Self::new(CHAT_LINES, CHAT_WINDOW_SECS)
    }

    /// The most sends in a window, and the window in seconds.
    #[must_use]
    pub fn limit(&self) -> (usize, f64) {
        (self.most, self.window)
    }

    fn forget(&mut self, now: f64) {
        while self.sent.front().is_some_and(|t| now - t >= self.window) {
            self.sent.pop_front();
        }
    }

    /// Whether a send at `now` keeps to the limit.
    pub fn ready(&mut self, now: f64) -> bool {
        self.forget(now);
        self.sent.len() < self.most
    }

    /// How many sends at `now` still keep to the limit.
    pub fn room(&mut self, now: f64) -> usize {
        self.forget(now);
        self.most.saturating_sub(self.sent.len())
    }

    /// Note a send at `now`.
    pub fn note(&mut self, now: f64) {
        self.sent.push_back(now);
    }

    /// Note a send at `now` if it keeps to the limit; whether it did.
    pub fn try_send(&mut self, now: f64) -> bool {
        let ok = self.ready(now);
        if ok {
            self.note(now);
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::{chat_line_fits, Pace, CHAT_LINE_MAX};

    #[test]
    fn chat_lines_are_three_in_any_three_seconds() {
        let mut p = Pace::chat();
        assert!(p.try_send(0.0) && p.try_send(0.1) && p.try_send(0.2));
        assert!(
            !p.try_send(2.9),
            "a fourth within three seconds of the first"
        );
        assert!(p.try_send(3.0), "the first has left the window");
        assert!(!p.try_send(3.05));
        assert!(p.try_send(3.1));
    }

    #[test]
    fn a_chat_line_is_one_line_of_at_most_400_characters() {
        assert!(chat_line_fits("hello"));
        assert!(chat_line_fits(&"a".repeat(CHAT_LINE_MAX)));
        assert!(!chat_line_fits(&"a".repeat(CHAT_LINE_MAX + 1)));
        assert!(!chat_line_fits(""));
        assert!(!chat_line_fits("two\nlines"));
        assert!(!chat_line_fits("cr\r"));
    }

    #[test]
    fn a_pace_of_zero_still_lets_one_through() {
        let mut p = Pace::new(0, 1.0);
        assert!(p.try_send(0.0));
        assert!(!p.try_send(0.5));
    }
}
