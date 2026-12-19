//! The Meta panel's timers, RynthCore's `MetaStateClock`. They are how long the meta has been in its
//! current state and the Watchdog's countdown, from RynthAi's state machine snapshot, counted on
//! between snapshots.

/// RynthAi's meta state machine as of the snapshot, how long the current state has run and the
/// Watchdog.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct MetaStateSnapshot {
    pub(crate) seconds_in_state: f64,
    pub(crate) watchdog_active: bool,
    pub(crate) watchdog_state: String,
    pub(crate) watchdog_seconds_remaining: f64,
}

/// Seconds in the current state and the Watchdog's countdown between snapshots. The snapshots come
/// every couple of seconds, and the clock counts on from the last one so the panel's timers tick
/// each second. A state picked in the panel starts at 0 until the next snapshot says otherwise.
#[derive(Debug, Clone, Default)]
pub(crate) struct MetaStateClock {
    last: Option<MetaStateSnapshot>,
    /// When the last snapshot came, in seconds.
    at: f64,
}

impl MetaStateClock {
    /// Whether a snapshot has come.
    #[must_use]
    pub(crate) fn known(&self) -> bool {
        self.last.is_some()
    }

    /// A snapshot came at `now`, in seconds.
    pub(crate) fn snapshot(&mut self, snap: Option<MetaStateSnapshot>, now: f64) {
        self.last = snap;
        self.at = now;
    }

    /// The panel set the state, so its clock starts again.
    pub(crate) fn state_set(&mut self, now: f64) {
        if self.last.is_none() {
            return;
        }
        self.last = Some(MetaStateSnapshot::default());
        self.at = now;
    }

    /// Seconds in the current state at `now`.
    #[must_use]
    pub(crate) fn seconds_in_state(&self, now: f64) -> f64 {
        self.last
            .as_ref()
            .map_or(0.0, |l| l.seconds_in_state + (now - self.at).max(0.0))
    }

    /// Seconds until the Watchdog fires, with its state, or -1 when none is set.
    #[must_use]
    pub(crate) fn watchdog_left(&self, now: f64) -> (f64, String) {
        let state = self
            .last
            .as_ref()
            .map(|l| l.watchdog_state.clone())
            .unwrap_or_default();
        match &self.last {
            Some(l) if l.watchdog_active => (
                (l.watchdog_seconds_remaining - (now - self.at).max(0.0)).max(0.0),
                state,
            ),
            _ => (-1.0, state),
        }
    }

    /// "42 s" under an hour, as rules count seconds, else "1:02:03".
    #[must_use]
    pub(crate) fn format(seconds: f64) -> String {
        // The cast saturates, as .NET's conversion of a double to a long does.
        #[allow(clippy::cast_possible_truncation)]
        let s = seconds.max(0.0) as i64;
        if s < 3600 {
            format!("{s} s")
        } else {
            format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_counts_on_between_snapshots() {
        let mut c = MetaStateClock::default();
        assert!(!c.known());
        assert_eq!(c.seconds_in_state(5.0), 0.0);
        c.state_set(5.0);
        assert!(!c.known());
        c.snapshot(
            Some(MetaStateSnapshot {
                seconds_in_state: 40.0,
                watchdog_active: true,
                watchdog_state: "Default".to_owned(),
                watchdog_seconds_remaining: 10.0,
            }),
            100.0,
        );
        assert!(c.known());
        assert_eq!(c.seconds_in_state(102.5), 42.5);
        assert_eq!(c.seconds_in_state(99.0), 40.0);
        assert_eq!(c.watchdog_left(104.0), (6.0, "Default".to_owned()));
        assert_eq!(c.watchdog_left(200.0).0, 0.0);
        c.state_set(110.0);
        assert_eq!(c.seconds_in_state(111.0), 1.0);
        assert_eq!(c.watchdog_left(111.0), (-1.0, String::new()));
    }

    #[test]
    fn seconds_read_plainly_under_an_hour_and_as_a_clock_above() {
        assert_eq!(MetaStateClock::format(42.9), "42 s");
        assert_eq!(MetaStateClock::format(-3.0), "0 s");
        assert_eq!(MetaStateClock::format(3599.0), "3599 s");
        assert_eq!(MetaStateClock::format(3723.0), "1:02:03");
    }
}
