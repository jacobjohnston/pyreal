//! RynthAi's watch on a character still busy well after its fight ended (`AnimStuckWatch`): busy
//! [`IDLE_BUSY`] seconds with nothing to fight for [`NO_TARGET`] seconds is an episode, said once,
//! and its end is said with how long it lasted. A busy spell mid-fight, swing after swing, is
//! left alone. RynthAi keeps its flight recorder's packets at the first episode in a while, and
//! Pyreal has no flight recorder, so it only says so.

/// Busy this long, seconds, with no target for [`NO_TARGET`], is an episode (`IdleBusyMs`).
pub const IDLE_BUSY: f64 = 10.0;
/// Seconds with no target before a busy spell counts (`NoTargetMs`).
pub const NO_TARGET: f64 = 5.0;

/// What one look saw (`AnimStuckWatch.Step`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    None,
    /// An episode is first seen, busy this many seconds.
    Stuck(f64),
    /// An episode said ended, after this many seconds busy.
    Cleared(f64),
}

/// The watch (`AnimStuckWatch`).
#[derive(Debug, Clone, Default)]
pub struct AnimStuckWatch {
    busy_since: Option<f64>,
    no_target_since: Option<f64>,
    flagged: bool,
}

impl AnimStuckWatch {
    /// One look at `now`, seconds: whether the character is busy, and whether it has a target
    /// (`Sample`).
    pub fn sample(&mut self, now: f64, busy: bool, has_target: bool) -> Step {
        if has_target {
            self.no_target_since = None;
        } else if self.no_target_since.is_none() {
            self.no_target_since = Some(now);
        }
        if !busy {
            let busy_for = self.busy_since.take().map_or(0.0, |s| now - s);
            return if std::mem::take(&mut self.flagged) {
                Step::Cleared(busy_for)
            } else {
                Step::None
            };
        }
        let since = *self.busy_since.get_or_insert(now);
        let Some(no_target) = self.no_target_since.filter(|_| !self.flagged) else {
            return Step::None;
        };
        if now - since < IDLE_BUSY || now - no_target < NO_TARGET {
            return Step::None;
        }
        self.flagged = true;
        Step::Stuck(now - since)
    }

    /// The line for the log a look's step says, if any.
    #[must_use]
    pub fn line(step: Step) -> Option<String> {
        match step {
            Step::None => None,
            Step::Stuck(secs) => Some(format!(
                "The character has been busy for {secs:.1} s with nothing to fight."
            )),
            Step::Cleared(secs) => Some(format!(
                "The character is no longer busy, after {secs:.1} s."
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RynthAi's `AnimStuckWatchTests.Flags`: busy mid-fight is left alone, busy 10 s with no
    /// target for 5 s is said once, and a clear ends the episode with its length.
    #[test]
    fn busy_with_nothing_to_fight_is_said_once_and_its_end_with_how_long() {
        let mut w = AnimStuckWatch::default();
        // A long fight: busy for 60 s with a target the whole time.
        for k in 0..=600 {
            let t = f64::from(k) * 0.1;
            assert_eq!(w.sample(t, true, true), Step::None, "mid-fight at {t}");
        }
        // The kill at 60 s: still busy, no target. Not before 5 s without a target.
        assert_eq!(
            w.sample(64.9, true, false),
            Step::None,
            "4.9 s after the kill"
        );
        let Step::Stuck(secs) = w.sample(69.9, true, false) else {
            panic!("5 s after the kill, busy 70 s: said");
        };
        assert!((secs - 69.9).abs() < 1e-9);
        assert_eq!(w.sample(80.0, true, false), Step::None, "once an episode");
        let Step::Cleared(secs) = w.sample(90.0, false, false) else {
            panic!("a clear ends it");
        };
        assert!((secs - 90.0).abs() < 1e-9);
        assert_eq!(w.sample(90.1, false, false), Step::None);

        // Idle with a short busy spell, one gesture: never said.
        let mut w = AnimStuckWatch::default();
        w.sample(0.0, false, false);
        for k in 100..=190 {
            let t = f64::from(k) * 0.1;
            assert_eq!(w.sample(t, true, false), Step::None, "9 s busy at {t}");
        }
        assert_eq!(w.sample(19.1, false, false), Step::None, "a clear not said");
    }

    /// RynthAi's `AnimStuckWatchTests.DumpLimit`, without the dump: each episode is said.
    #[test]
    fn each_episode_is_said() {
        let mut w = AnimStuckWatch::default();
        w.sample(0.0, true, false);
        assert!(matches!(w.sample(10.0, true, false), Step::Stuck(_)));
        assert!(matches!(w.sample(11.0, false, false), Step::Cleared(_)));
        w.sample(12.0, true, false);
        assert!(matches!(w.sample(22.0, true, false), Step::Stuck(_)));
    }
}
