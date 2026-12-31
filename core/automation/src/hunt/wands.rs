//! Which caster in the pack a recall point holds next, as RynthNav's `WandChoice`: one the server
//! refuses, or that is not in hand after [`TRIES`], is left out for [`SKIP`] and the next tried.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::activity::{Answer, TOO_BUSY};

const TRIES: u32 = 3;
const SKIP: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Default)]
pub(super) struct WandChoice {
    skip_until: BTreeMap<u32, Duration>,
    asked: Option<u32>,
    tries: u32,
}

impl WandChoice {
    /// The tries are counted afresh: a caster is in hand, or the point is done with.
    pub(super) fn reset(&mut self) {
        (self.asked, self.tries) = (None, 0);
    }

    /// `caster` is asked for.
    pub(super) fn ask(&mut self, caster: u32) {
        if self.asked != Some(caster) {
            (self.asked, self.tries) = (Some(caster), 0);
        }
        self.tries += 1;
    }

    /// The answer to the caster asked for last.
    pub(super) fn answered(&mut self, answer: &Answer, now: Duration) {
        let Some(caster) = self.asked.filter(|_| !answer.gave_way()) else {
            return;
        };
        let refused = answer.code().is_some_and(|c| c != 0 && c != TOO_BUSY);
        if refused {
            self.skip(caster, now);
        }
    }

    /// The first of `casters` not left out.
    pub(super) fn pick(&mut self, casters: &[u32], now: Duration) -> Option<u32> {
        if let Some(caster) = self.asked.filter(|_| self.tries >= TRIES) {
            self.skip(caster, now);
        }
        casters
            .iter()
            .copied()
            .find(|c| self.skip_until.get(c).is_none_or(|t| now >= *t))
    }

    fn skip(&mut self, caster: u32, now: Duration) {
        self.skip_until.insert(caster, now + SKIP);
        self.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: [u32; 2] = [0x8000_0001, 0x8000_0002];

    fn refused(code: u32) -> Answer {
        Answer::Failed(format!("failed (0x{code:04X})"))
    }

    #[test]
    fn a_refused_wand_is_left_out_for_five_minutes_and_the_next_tried() {
        let mut w = WandChoice::default();
        let at = Duration::from_secs;
        assert_eq!(w.pick(&TWO, at(0)), Some(TWO[0]));
        w.ask(TWO[0]);
        w.answered(&refused(crate::activity::SKILL_TOO_LOW), at(1));
        assert_eq!(w.pick(&TWO, at(1)), Some(TWO[1]));
        w.ask(TWO[1]);
        w.answered(&refused(crate::activity::SKILL_TOO_LOW), at(2));
        assert_eq!(w.pick(&TWO, at(2)), None);
        assert_eq!(w.pick(&TWO, at(300)), None);
        assert_eq!(w.pick(&TWO, at(301)), Some(TWO[0]));
    }

    #[test]
    fn too_busy_is_no_refusal_and_a_wand_never_in_hand_goes_after_three_tries() {
        let mut w = WandChoice::default();
        let now = Duration::from_secs(1);
        for _ in 0..TRIES {
            assert_eq!(w.pick(&TWO, now), Some(TWO[0]));
            w.ask(TWO[0]);
            w.answered(&refused(TOO_BUSY), now);
        }
        assert_eq!(w.pick(&TWO, now), Some(TWO[1]));
    }
}
