//! RynthAi's limits on a fight's weapon swaps: Weapon Swaps Per Minute (its `WeaponSwapTracker`
//! window cap), and the detour a melee or missile fight makes to a caster for its debuffs, Swap to
//! a wand for debuffs (its `DebuffWandDetour`). Both are pure: the fight says what it sees and
//! when, and does what they allow.
//!
//! A detour goes to the caster, casts the debuffs due, then takes the weapon back. Swapping is
//! bounded here: one detour per monster in a fight, a pause after one that cast nothing and at
//! most a few of those a minute, and a rest after one that did not finish.

use std::collections::{BTreeSet, VecDeque};
use std::time::Duration;

/// The span Weapon Swaps Per Minute counts in.
pub const SWAP_WINDOW: Duration = Duration::from_secs(60);
/// A detour whose caster is not ready in this long gives up.
pub const TO_CASTER: Duration = Duration::from_secs(8);
/// The debuffs of a detour are cast for at most this long.
pub const CASTING: Duration = Duration::from_secs(15);
/// A detour still wanting the caster this long after it began gives up.
pub const DETOUR_MOST: Duration = Duration::from_secs(25);
/// A detour whose weapon is not back in this long with a monster to fight gives up.
pub const BACK_MOST: Duration = Duration::from_secs(10);
/// After a detour that cast nothing, none for this long.
pub const WASTED_GAP: Duration = Duration::from_secs(10);
/// At most this many detours that cast nothing in [`SWAP_WINDOW`].
pub const WASTED_MOST: usize = 3;
/// After a detour gives up, none for this long.
pub const BACKOFF: Duration = Duration::from_secs(60);
/// With no monster to fight for this long, the fight is over and each monster may have a detour
/// in the next.
pub const FIGHT_OVER: Duration = Duration::from_secs(5);
/// Monsters remembered as having had their detour; past this the list starts again.
const KEPT: usize = 256;

/// The fight's weapon swaps that landed lately.
#[derive(Debug, Clone, Default)]
pub struct SwapBook {
    landed: VecDeque<Duration>,
    /// The monster the last swap was for.
    last_for: Option<u32>,
}

impl SwapBook {
    /// A swap for monster `on` landed.
    pub fn landed(&mut self, on: u32, now: Duration) {
        self.trim(now);
        self.landed.push_back(now);
        self.last_for = Some(on);
    }

    /// The swaps landed within [`SWAP_WINDOW`] before `now`.
    #[must_use]
    pub fn count(&self, now: Duration) -> usize {
        self.landed
            .iter()
            .filter(|t| now.saturating_sub(**t) < SWAP_WINDOW)
            .count()
    }

    /// Whether a swap for monster `on` waits because `limit` swaps landed within the window
    /// (0 sets no limit). A weapon the monster's own rule picks, for another monster than the
    /// last swap's, is never held.
    #[must_use]
    pub fn holds(&self, limit: u32, on: u32, own_pick: bool, now: Duration) -> bool {
        if limit == 0 || (own_pick && self.last_for.is_some_and(|l| l != on)) {
            return false;
        }
        self.count(now) >= usize::try_from(limit).unwrap_or(usize::MAX)
    }

    fn trim(&mut self, now: Duration) {
        while self
            .landed
            .front()
            .is_some_and(|t| now.saturating_sub(*t) >= SWAP_WINDOW)
        {
            self.landed.pop_front();
        }
    }
}

/// Where a detour is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Leg {
    #[default]
    Idle,
    /// Taking up the caster and going into the magic stance.
    ToCaster,
    /// Casting the debuffs due.
    Casting,
    /// Taking the weapon back.
    Back,
}

/// The detour to a caster for debuffs.
#[derive(Debug, Clone, Default)]
pub struct Detour {
    pub leg: Leg,
    started: Duration,
    leg_at: Duration,
    /// The monsters that had their detour in this fight.
    done: BTreeSet<u32>,
    /// When the detours that cast nothing ended.
    wasted: VecDeque<Duration>,
    cast: bool,
    gave_up: bool,
    /// When the last detour ended, and whether it cast nothing.
    last_end: Option<(Duration, bool)>,
    backoff_until: Duration,
    no_target_since: Option<Duration>,
    /// Detours begun, and those given up.
    pub detours: u32,
    pub give_ups: u32,
}

impl Detour {
    /// The weapon choice is the caster.
    #[must_use]
    pub fn wants_caster(&self) -> bool {
        matches!(self.leg, Leg::ToCaster | Leg::Casting)
    }

    #[must_use]
    pub fn active(&self) -> bool {
        self.leg != Leg::Idle
    }

    /// Why no detour may start now for monster `key`, or `None` to start one. `hit`: a monster
    /// is hitting the character and Skip Swaps Under Attack is on.
    pub fn why_not(&mut self, key: u32, hit: bool, now: Duration) -> Option<String> {
        if self.active() {
            return Some("a debuff swap is in progress".into());
        }
        if hit {
            return Some("a nearby monster recently hit you".into());
        }
        if self.done.contains(&key) {
            return Some("a debuff swap was already attempted this fight".into());
        }
        if now < self.backoff_until {
            return Some(
                "the previous swap did not finish. Further swaps are paused for one minute".into(),
            );
        }
        if let Some((at, true)) = self.last_end {
            if now.saturating_sub(at) < WASTED_GAP {
                return Some("the last swap ended recently without a cast".into());
            }
        }
        while self
            .wasted
            .front()
            .is_some_and(|t| now.saturating_sub(*t) >= SWAP_WINDOW)
        {
            self.wasted.pop_front();
        }
        if self.wasted.len() >= WASTED_MOST {
            return Some(format!(
                "{} swaps ended without a cast in the last minute",
                self.wasted.len()
            ));
        }
        None
    }

    /// A detour begins for monster `key` while fighting `fight`.
    pub fn start(&mut self, key: u32, fight: u32, now: Duration) {
        if self.done.len() >= KEPT {
            self.done.clear();
        }
        self.done.insert(key);
        self.done.insert(fight);
        self.leg = Leg::ToCaster;
        self.started = now;
        self.leg_at = now;
        self.cast = false;
        self.gave_up = false;
        self.no_target_since = None;
        self.detours += 1;
    }

    /// A debuff went out during the detour.
    pub fn cast(&mut self) {
        if self.active() {
            self.cast = true;
        }
    }

    /// Each fight turn: `target` the monster fought, `ready` the caster in hand in the magic
    /// stance. A line to log when the detour changed.
    pub fn tick(&mut self, target: Option<u32>, ready: bool, now: Duration) -> Option<String> {
        match target {
            None => {
                self.no_target_since.get_or_insert(now);
            }
            Some(id) => {
                self.no_target_since = None;
                if self.wants_caster() {
                    self.done.insert(id);
                }
            }
        }
        let quiet = self
            .no_target_since
            .map_or(Duration::ZERO, |t| now.saturating_sub(t));
        match self.leg {
            Leg::Idle => {
                if quiet >= FIGHT_OVER {
                    self.done.clear();
                }
                None
            }
            Leg::ToCaster if ready => {
                self.leg = Leg::Casting;
                self.leg_at = now;
                None
            }
            Leg::ToCaster if now.saturating_sub(self.leg_at) > TO_CASTER => {
                Some(self.give_up(now, "the casting weapon was not ready in time"))
            }
            Leg::Casting if now.saturating_sub(self.leg_at) > CASTING => {
                self.back(now);
                Some("Debuffing timed out. Re-equipping the previous weapon.".into())
            }
            Leg::ToCaster | Leg::Casting if now.saturating_sub(self.started) > DETOUR_MOST => {
                Some(self.give_up(now, "it took too long"))
            }
            Leg::Back if target.is_none() && quiet >= BACK_MOST => {
                self.end(now, true);
                None
            }
            Leg::Back if target.is_some() && now.saturating_sub(self.leg_at) > BACK_MOST => {
                self.gave_up = true;
                Some(self.end(now, false))
            }
            _ => None,
        }
    }

    /// The debuffs are done: the weapon goes back.
    pub fn back(&mut self, now: Duration) {
        if self.wants_caster() {
            self.leg = Leg::Back;
            self.leg_at = now;
        }
    }

    /// The weapon is back in hand, or the detour ends without it (`quiet`): a line to log.
    pub fn end(&mut self, now: Duration, quiet: bool) -> String {
        let took = now.saturating_sub(self.started).as_secs_f32();
        let wasted = !self.cast || self.gave_up;
        if wasted {
            self.wasted.push_back(now);
        }
        self.last_end = Some((now, wasted));
        let rest = self.gave_up && !quiet;
        if rest {
            self.give_ups += 1;
            self.backoff_until = now + BACKOFF;
        }
        self.leg = Leg::Idle;
        self.gave_up = false;
        let mut line = format!("The debuff swap ended after {took:.1} seconds.");
        if rest {
            line.push_str(" The swap did not finish. Further swaps are paused for one minute.");
        }
        line
    }

    fn give_up(&mut self, now: Duration, why: &str) -> String {
        self.gave_up = true;
        self.leg = Leg::Back;
        self.leg_at = now;
        format!("The debuff swap ended because {why}. Re-equipping the previous weapon.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn the_swap_limit_counts_a_minute_and_a_new_monsters_own_pick_passes() {
        let mut b = SwapBook::default();
        for t in 0..4 {
            assert!(!b.holds(4, 1, false, s(t)));
            b.landed(1, s(t));
        }
        assert!(b.holds(4, 1, false, s(10)));
        assert!(b.holds(4, 1, true, s(10)), "the same monster is held");
        assert!(
            !b.holds(4, 2, true, s(10)),
            "a new monster's own pick is not"
        );
        assert!(b.holds(4, 2, false, s(10)));
        assert!(!b.holds(0, 1, false, s(10)), "0 sets no limit");
        assert!(
            !b.holds(4, 1, false, s(61)),
            "the first swap left the window"
        );
    }

    #[test]
    fn a_detour_runs_its_legs_once_a_monster_and_the_fight_ending_clears_that() {
        let mut d = Detour::default();
        assert_eq!(
            d.why_not(1, true, s(0)).as_deref(),
            Some("a nearby monster recently hit you")
        );
        assert!(d.why_not(1, false, s(0)).is_none());
        d.start(1, 1, s(0));
        assert!(d.wants_caster());
        d.tick(Some(1), true, s(1));
        assert_eq!(d.leg, Leg::Casting);
        d.cast();
        d.back(s(3));
        assert!(!d.wants_caster() && d.active());
        d.end(s(4), false);
        assert!(!d.active());
        assert_eq!(
            d.why_not(1, false, s(5)).as_deref(),
            Some("a debuff swap was already attempted this fight")
        );
        assert!(
            d.why_not(2, false, s(5)).is_none(),
            "a detour that cast is no hold"
        );
        d.tick(None, false, s(6));
        d.tick(None, false, s(12));
        assert!(d.why_not(1, false, s(12)).is_none(), "the fight is over");
    }

    #[test]
    fn detours_that_cast_nothing_pause_the_next_and_a_give_up_rests_a_minute() {
        let mut d = Detour::default();
        d.start(1, 1, s(0));
        d.back(s(1));
        d.end(s(2), false);
        assert!(d.why_not(2, false, s(5)).is_some(), "the last cast nothing");
        assert!(d.why_not(2, false, s(13)).is_none());
        for (i, t) in [13u64, 25, 37].into_iter().enumerate() {
            let key = 10 + u32::try_from(i).unwrap_or(0);
            d.start(key, key, s(t));
            d.back(s(t));
            d.end(s(t), false);
        }
        assert!(d
            .why_not(20, false, s(48))
            .is_some_and(|w| w.contains("in the last minute")));
        let mut g = Detour::default();
        g.start(1, 1, s(0));
        assert!(
            g.tick(Some(1), false, s(9)).is_some(),
            "the caster never came"
        );
        assert_eq!(g.leg, Leg::Back);
        g.end(s(10), false);
        assert_eq!(g.give_ups, 1);
        assert!(g
            .why_not(2, false, s(60))
            .is_some_and(|w| w.contains("did not finish")));
        assert!(g.why_not(2, false, s(71)).is_none());
    }
}
