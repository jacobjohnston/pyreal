//! One move at a time: what counts as its answer, and how long to hold off after a refusal.

use super::plan::{MoveKind, SortMove};

/// A move with no answer by then has failed.
pub const TIMEOUT_MS: i64 = 5000;
/// An item that could not be moved is left alone this long.
pub const BLOCK_MS: i64 = 60_000;
/// The longest hold after refusals in a row.
pub const MAX_BACKOFF_MS: i64 = 30_000;

/// The server's refusal of a move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The character is too busy, or did too much at once: not the item's fault.
    TooBusy,
    Refused,
}

/// What the client says about the moved item.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Observed {
    /// Gone when it joined a stack.
    pub exists: bool,
    /// The pack it is in; `None` when the client cannot say.
    pub container: Option<u32>,
    /// It is worn or wielded.
    pub worn: bool,
    pub stack: u32,
    /// Its slot in the pack it was sent to.
    pub slot: Option<usize>,
    /// The server refused the move.
    pub refusal: Option<Refusal>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Pending,
    Done,
    Refused,
    TooBusy,
    TimedOut,
}

/// The move that is out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InFlight {
    pub mv: SortMove,
    pub sent_at: i64,
}

impl InFlight {
    /// How it stands. A move inside one pack is not told by the item's pack: a join is done when
    /// the item is gone or smaller, a change of slot when it sits at its slot or left the pack.
    #[must_use]
    pub fn outcome(&self, o: &Observed, now: i64) -> Outcome {
        let mv = &self.mv;
        let smaller = o.stack < mv.item.stack;
        let there = o.container == Some(mv.dest_id);
        let done = !o.exists
            || match mv.kind {
                MoveKind::Stack => smaller,
                MoveKind::Reorder => {
                    (there && o.slot == mv.place) || (!there && o.container.is_some())
                }
                MoveKind::Route => (there && !o.worn) || (mv.merge_into != 0 && smaller),
            };
        if done {
            return Outcome::Done;
        }
        match o.refusal {
            Some(Refusal::TooBusy) => Outcome::TooBusy,
            Some(Refusal::Refused) => Outcome::Refused,
            None if now - self.sent_at >= TIMEOUT_MS => Outcome::TimedOut,
            None => Outcome::Pending,
        }
    }
}

/// The hold before the next move after failures in a row: 2 s, 4 s, 8 s and so on.
#[must_use]
pub fn backoff_ms(failures: u32) -> i64 {
    if failures == 0 {
        return 0;
    }
    (2000_i64 << (failures - 1).min(10)).min(MAX_BACKOFF_MS)
}
