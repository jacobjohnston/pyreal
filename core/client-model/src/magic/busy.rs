//! Giving up on a busy count the server never answers.
//!
//! Retail's busy count waits for ever: every action that raises it is lowered only by its own
//! answer (`0x01C7 UseDone`, attack-done, the appraisal, the shop's reply), so an answer that
//! never comes leaves the hourglass up until the character logs out. This watch ends it instead:
//!
//! - [`BUSY_TIMEOUT`] seconds after the count last changed, whatever raised it;
//! - [`WALKED_AWAY_GRACE`] seconds after the player took control back from the server's walk to
//!   something they used. ACE answers that at once for most characters, but holds the answer
//!   for a PK or PK Lite one until the character stands still.
//!
//! The share a teleport holds is never ended here: the teleport lowers it itself.

use crate::magic::MagicState;
use crate::world::World;
use pyreal_primitives::LocalTime;

/// Seconds an unchanged busy count is waited on. ACE gives up its walk to a used object after
/// 15 s and answers then; this leaves room for the use's own motion after a long walk.
pub const BUSY_TIMEOUT: f64 = 20.0;
/// Seconds a use is waited on after the player walked away from the server's approach to it.
pub const WALKED_AWAY_GRACE: f64 = 2.0;

/// What [`World::end_overdue_busy`] watches between frames.
#[derive(Debug, Clone, Default)]
pub struct BusyWatch {
    /// Every raise of the busy count, ever.
    raises: u64,
    /// The count, the raises and the use-dones as last seen, and when one of them last changed.
    seen: (u32, u64, u32),
    since: Option<LocalTime>,
    /// A use's answer is awaited: one the server may walk the player to first.
    use_awaited: bool,
    /// The key retakes counted when last seen.
    retakes: u64,
    /// When the player took control back from the server while a use was awaited.
    walked_away: Option<LocalTime>,
}

impl BusyWatch {
    /// Nothing waited on, from the state `seen`.
    fn reset(&mut self, seen: (u32, u64, u32), retakes: u64) {
        *self = Self {
            raises: self.raises,
            seen,
            retakes,
            ..Self::default()
        };
    }
}

impl crate::World {
    /// End the busy state at once, as RynthAi's Clear Busy does when it sticks: every action
    /// still awaited is given up on. The count it had.
    pub fn clear_busy(&mut self) -> u32 {
        let count = self.magic.busy_count;
        let raises = self.magic.busy_watch.raises;
        let retakes = self.magic.busy_watch.retakes;
        self.magic.busy_count = 0;
        self.magic.casts_unanswered = 0;
        self.magic.casting = false;
        self.magic.cast_seen = None;
        let done = self.magic.uses_done;
        self.magic.busy_watch.reset((0, raises, done), retakes);
        count
    }
}

/// A busy state the client gave up on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BusyEnd {
    /// How many unanswered actions were ended.
    pub ended: u32,
    /// Seconds since the count, its raises or the use-dones last changed.
    pub waited: f64,
    /// Ended because the player walked away from the server's approach.
    pub walked_away: bool,
}

impl MagicState {
    /// Raises the busy count for an action whose answer is awaited.
    pub fn raise_busy(&mut self) {
        self.busy_count += 1;
        self.busy_watch.raises += 1;
    }
}

impl World {
    /// Raises the busy count for a use the server answers, remembered as one the player can walk
    /// away from.
    pub fn raise_busy_for_use(&mut self) {
        self.magic.raise_busy();
        self.magic.busy_watch.use_awaited = true;
    }

    /// Whether a use's answer is awaited.
    #[must_use]
    pub fn use_awaited(&self) -> bool {
        self.magic.busy_count > 0 && self.magic.busy_watch.use_awaited
    }

    /// Whether the server has yet to answer an action or an item request.
    #[must_use]
    pub fn answer_awaited(&self) -> bool {
        self.magic.busy_count > 0 || !self.request_lock.is_idle()
    }

    /// Ends the busy state when its answer is overdue: once a frame, with `held` the share a
    /// teleport holds and `retakes` the count of key presses that took control back from the
    /// server. The casting state ends with it.
    pub fn end_overdue_busy(&mut self, now: LocalTime, held: u32, retakes: u64) -> Option<BusyEnd> {
        let count = self.magic.busy_count;
        let done = self.magic.uses_done;
        let w = &mut self.magic.busy_watch;
        let retook = std::mem::replace(&mut w.retakes, retakes) != retakes;
        let seen = (count, w.raises, done);
        if count <= held {
            w.reset(seen, retakes);
            return None;
        }
        if seen != w.seen || w.since.is_none() {
            // An answer with nothing new asked may be the use's own: no use is known to be awaited.
            let answered = count < w.seen.0 || done != w.seen.2;
            if answered && seen.1 == w.seen.1 {
                w.use_awaited = false;
            }
            w.walked_away = None;
            w.seen = seen;
            w.since = Some(now);
        }
        if retook && w.use_awaited && w.walked_away.is_none() {
            w.walked_away = Some(now);
        }
        let since = w.since.unwrap_or(now);
        let timed_out = now.0 - since.0 >= BUSY_TIMEOUT;
        let walked_away = w
            .walked_away
            .is_some_and(|t| now.0 - t.0 >= WALKED_AWAY_GRACE);
        if !timed_out && !walked_away {
            return None;
        }
        self.magic.busy_count = held;
        self.magic.casts_unanswered = 0;
        self.magic.casting = false;
        self.magic.cast_seen = None;
        self.magic.busy_watch.reset((held, seen.1, done), retakes);
        Some(BusyEnd {
            ended: count - held,
            waited: now.0 - since.0,
            walked_away: walked_away && !timed_out,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_primitives::ServerTime;

    fn at(t: f64) -> LocalTime {
        LocalTime(t)
    }

    /// Steps the watch every tenth of a second from `from` to `to`, and returns the first end.
    fn run(w: &mut World, from: f64, to: f64, held: u32, retakes: u64) -> Option<(f64, BusyEnd)> {
        let mut t = from;
        while t <= to + 1e-9 {
            if let Some(end) = w.end_overdue_busy(at(t), held, retakes) {
                return Some((t, end));
            }
            t += 0.1;
        }
        None
    }

    #[test]
    fn clear_busy_ends_the_busy_state_at_once_and_says_what_it_was() {
        let mut w = World::default();
        w.raise_busy_for_use();
        w.raise_busy_for_use();
        w.magic.casting = true;
        assert_eq!(w.clear_busy(), 2);
        assert_eq!(w.magic.busy_count, 0);
        assert!(!w.magic.casting);
        // Nothing is waited on, so the watch has nothing to end later.
        assert!(run(&mut w, 0.0, BUSY_TIMEOUT + 1.0, 0, 0).is_none());
        assert_eq!(w.clear_busy(), 0);
    }

    #[test]
    fn an_answer_is_awaited_from_the_request_to_the_servers_answer() {
        use crate::inventory::requests::InventoryRequest;
        let mut w = World::default();
        assert!(!w.answer_awaited());
        // A use, with something appraised on the way: both answers are waited for.
        w.raise_busy_for_use();
        w.magic.raise_busy();
        w.magic.busy_count -= 1;
        assert!(w.answer_awaited());
        w.magic.busy_count -= 1;
        assert!(!w.answer_awaited());
        // A pickup raises no busy count.
        let item = pyreal_primitives::ObjectId(0x8000_0001);
        w.request_lock
            .record(item, InventoryRequest::PickUp, ServerTime(1.0));
        assert!(w.answer_awaited());
        w.request_lock.clear();
        assert!(!w.answer_awaited());
    }

    #[test]
    fn a_use_the_server_never_answers_ends_after_the_timeout() {
        let mut w = World::default();
        w.raise_busy_for_use();
        assert_eq!(w.end_overdue_busy(at(0.0), 0, 0), None);
        assert!(run(&mut w, 0.1, BUSY_TIMEOUT - 0.2, 0, 0).is_none());
        assert_eq!(
            w.magic.busy_count, 1,
            "still waited on just before the timeout"
        );
        let (t, end) = run(&mut w, BUSY_TIMEOUT - 0.1, BUSY_TIMEOUT + 0.5, 0, 0).unwrap();
        assert!((t - BUSY_TIMEOUT).abs() < 0.15, "ended at {t}");
        assert_eq!(end.ended, 1);
        assert!(!end.walked_away);
        assert_eq!(w.magic.busy_count, 0);
    }

    #[test]
    fn walking_away_from_the_approach_ends_the_use_after_the_grace() {
        let mut w = World::default();
        w.raise_busy_for_use();
        assert!(run(&mut w, 0.0, 1.0, 0, 0).is_none());
        // A key takes control back from the server's walk at 1.1 s.
        assert!(run(&mut w, 1.1, 1.1 + WALKED_AWAY_GRACE - 0.2, 0, 1).is_none());
        let (t, end) = run(&mut w, 1.1 + WALKED_AWAY_GRACE - 0.1, 5.0, 0, 1).unwrap();
        assert!((t - (1.1 + WALKED_AWAY_GRACE)).abs() < 0.15, "ended at {t}");
        assert_eq!(end.ended, 1);
        assert!(end.walked_away);
        assert_eq!(w.magic.busy_count, 0);
    }

    #[test]
    fn an_answered_use_is_not_cut_short_and_needs_no_ending() {
        let mut w = World::default();
        w.raise_busy_for_use();
        // A long approach, answered 18 s in.
        assert!(run(&mut w, 0.0, 18.0, 0, 0).is_none());
        w.use_done(0);
        assert_eq!(w.magic.busy_count, 0);
        assert!(run(&mut w, 18.1, 60.0, 0, 0).is_none());
        // A key retake after the answer is no walk away from anything.
        w.raise_busy_for_use();
        w.use_done(0);
        assert!(run(&mut w, 60.1, 61.0, 0, 1).is_none());
    }

    #[test]
    fn each_answer_starts_the_wait_again() {
        let mut w = World::default();
        // Three actions answered one by one, 15 s apart: none waits the timeout unchanged.
        for _ in 0..3 {
            w.magic.busy_count += 1;
        }
        assert!(run(&mut w, 0.0, 15.0, 0, 0).is_none());
        w.use_done(0);
        assert!(run(&mut w, 15.1, 30.0, 0, 0).is_none());
        w.use_done(0);
        assert!(run(&mut w, 30.1, 45.0, 0, 0).is_none());
        assert_eq!(w.magic.busy_count, 1);
    }

    #[test]
    fn a_use_asked_for_in_the_frame_the_last_was_answered_waits_its_own_time() {
        let mut w = World::default();
        w.raise_busy_for_use();
        assert!(run(&mut w, 0.0, 15.0, 0, 0).is_none());
        // Answered, and the next use sent, between two frames: the count reads 1 throughout.
        w.use_done(0);
        w.raise_busy_for_use();
        assert!(run(&mut w, 15.1, 34.9, 0, 0).is_none());
        assert_eq!(w.magic.busy_count, 1);
        // An attack answered and the next swing begun between two frames is the same.
        let mut w = World::default();
        w.magic.raise_busy();
        assert!(run(&mut w, 0.0, 15.0, 0, 0).is_none());
        w.magic.busy_count -= 1;
        w.magic.raise_busy();
        assert!(run(&mut w, 15.1, 34.9, 0, 0).is_none());
    }

    #[test]
    fn a_retake_without_a_use_waits_the_full_timeout() {
        let mut w = World::default();
        // An attack's busy, and the player moves: that is no use walked away from.
        w.magic.busy_count += 1;
        assert!(run(&mut w, 0.0, 5.0, 0, 3).is_none());
        assert_eq!(w.magic.busy_count, 1);
    }

    #[test]
    fn a_teleport_keeps_its_share_and_the_rest_ends() {
        let mut w = World::default();
        // The teleport's share alone is never ended.
        w.magic.busy_count = 1;
        assert!(run(&mut w, 0.0, 60.0, 1, 0).is_none());
        assert_eq!(w.magic.busy_count, 1);
        // A use left unanswered across it ends, and the teleport's share stays.
        w.raise_busy_for_use();
        let (_, end) = run(&mut w, 60.1, 90.0, 1, 0).unwrap();
        assert_eq!(end.ended, 1);
        assert_eq!(w.magic.busy_count, 1);
    }

    #[test]
    fn ending_a_cast_s_busy_ends_the_cast() {
        let mut w = World::default();
        w.magic.busy_count = 1;
        w.magic.casts_unanswered = 1;
        w.magic.casting = true;
        assert!(run(&mut w, 0.0, BUSY_TIMEOUT + 0.5, 0, 0).is_some());
        assert!(!w.magic.casting);
        assert_eq!(w.magic.casts_unanswered, 0);
    }
}
