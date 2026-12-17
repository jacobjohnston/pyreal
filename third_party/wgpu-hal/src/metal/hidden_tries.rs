//! Pyreal: when the key window AppKit calls hidden is tried for a drawable anyway.
//!
//! Plain `std`, so its tests run on their own:
//! `rustc --edition 2021 --test src/metal/hidden_tries.rs -o <dir>/hidden_tries && <dir>/hidden_tries`.

use core::time::Duration;
use std::time::Instant;

/// Each try that waits out `nextDrawable()` skips the window for twice as long as the last, up
/// to about a minute. The window becoming key again, or AppKit calling it visible, starts afresh.
#[derive(Debug)]
pub(crate) struct HiddenTries {
    was_key: bool,
    /// The window is skipped until then.
    skip_until: Option<Instant>,
    /// How long the next try that waits skips for.
    backoff: Duration,
}

impl HiddenTries {
    const FIRST: Duration = Duration::from_secs(1);
    const LONGEST: Duration = Duration::from_secs(64);
    /// A try that takes longer than this waited for the display.
    pub(crate) const SLOW: Duration = Duration::from_millis(250);

    pub(crate) const fn new() -> Self {
        Self {
            was_key: false,
            skip_until: None,
            backoff: Self::FIRST,
        }
    }

    /// AppKit calls the window visible.
    pub(crate) fn visible(&mut self) {
        self.skip_until = None;
        self.backoff = Self::FIRST;
    }

    /// Whether a window AppKit calls hidden is tried now: only the key window, and not while a
    /// try that waited is being sat out.
    pub(crate) fn tries(&mut self, key: bool, now: Instant) -> bool {
        if key && !self.was_key {
            self.visible();
        }
        self.was_key = key;
        key && self.skip_until.is_none_or(|t| now >= t)
    }

    /// A try found no drawable, or waited for one.
    pub(crate) fn timed_out(&mut self, now: Instant) {
        self.skip_until = Some(now + self.backoff);
        self.backoff = (self.backoff * 2).min(Self::LONGEST);
    }
}

#[cfg(test)]
mod tests {
    use super::HiddenTries;
    use core::time::Duration;
    use std::time::Instant;

    #[test]
    fn only_the_key_window_is_tried_while_appkit_calls_it_hidden() {
        let now = Instant::now();
        let mut t = HiddenTries::new();
        assert!(!t.tries(false, now));
        // Clicked to the front: tried at once, and every frame while drawables come.
        assert!(t.tries(true, now));
        assert!(t.tries(true, now + Duration::from_millis(16)));
        // A try that waited is told apart well before the first sit-out ends.
        assert!(HiddenTries::SLOW < HiddenTries::FIRST);
    }

    #[test]
    fn a_try_that_waits_sits_out_longer_each_time() {
        let now = Instant::now();
        let mut t = HiddenTries::new();
        assert!(t.tries(true, now));
        t.timed_out(now);
        assert!(!t.tries(true, now + Duration::from_millis(999)));
        assert!(t.tries(true, now + Duration::from_secs(1)));
        let later = now + Duration::from_secs(2);
        t.timed_out(later);
        assert!(!t.tries(true, later + Duration::from_millis(1999)));
        assert!(t.tries(true, later + Duration::from_secs(2)));
        for _ in 0..10 {
            t.timed_out(later);
        }
        assert!(!t.tries(true, later + HiddenTries::LONGEST - Duration::from_millis(1)));
        assert!(t.tries(true, later + HiddenTries::LONGEST));
    }

    #[test]
    fn coming_back_to_the_front_or_into_view_starts_afresh() {
        let now = Instant::now();
        let mut t = HiddenTries::new();
        assert!(t.tries(true, now));
        t.timed_out(now);
        t.timed_out(now);
        // Away and clicked back.
        assert!(!t.tries(false, now));
        assert!(t.tries(true, now));
        t.timed_out(now);
        t.visible();
        assert!(t.tries(true, now));
        t.timed_out(now);
        assert!(t.tries(true, now + Duration::from_secs(1)));
    }
}
