//! The manual stance hold (`RynthAiPlugin.StanceHold.cs`): Peace Mode When Idle leaves a combat
//! stance the player took alone until the looter next goes to open a corpse.

use pyreal_client_contract::combat_mode::NONCOMBAT;

/// The first stances read after a login are the ones the character had, in seconds.
const SETTLE: f64 = 5.0;
/// How long a stance RynthSuite asked for explains the change into it (`OurModeEchoMs`).
const ECHO: f64 = 5.0;
/// And how long an item it used or wielded explains any change (`OurWieldFollowMs`).
const FOLLOWS: f64 = 3.0;

/// What RynthSuite last sent that changes the stance, as the action queue noted it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Ours {
    /// Into a combat stance or to peace, and when.
    pub stance: Option<(bool, f64)>,
    /// An item used or wielded.
    pub item: Option<f64>,
    /// How many times a corpse was opened.
    pub corpses: u32,
}

impl Ours {
    fn explains(&self, combat: bool, now: f64) -> bool {
        self.stance
            .is_some_and(|(to, at)| to == combat && now - at <= ECHO)
            || self.item.is_some_and(|at| now - at <= FOLLOWS)
    }
}

/// The hold, and what it last saw.
#[derive(Debug, Default)]
pub(crate) struct StanceHold {
    active: bool,
    since: Option<f64>,
    seen: Option<u32>,
    running: bool,
    corpses: u32,
    deaths: u32,
}

impl StanceHold {
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// One frame: the stance now, whether automation runs, and the ends of a hold: a start or
    /// stop of the macro, a death, a portal, the looter's next corpse, or peace.
    pub fn step(
        &mut self,
        now: f64,
        stance: u32,
        running: bool,
        (deaths, portal): (u32, bool),
        ours: &Ours,
    ) {
        let since = *self.since.get_or_insert(now);
        if running != self.running
            || portal
            || deaths != self.deaths
            || ours.corpses != self.corpses
        {
            self.active = false;
        }
        (self.running, self.deaths, self.corpses) = (running, deaths, ours.corpses);
        let was = self.seen.replace(stance);
        if was.is_none_or(|w| w == stance) || ours.explains(stance != NONCOMBAT, now) {
            return;
        }
        self.active = stance != NONCOMBAT && running && !portal && now - since >= SETTLE;
    }
}

#[cfg(test)]
mod tests {
    use super::{Ours, StanceHold, NONCOMBAT};
    use pyreal_client_contract::combat_mode::{MAGIC, MELEE};

    /// The hold after `stances` read a second apart from the tenth second, automation running.
    fn after(stances: &[u32], ours: &Ours) -> StanceHold {
        let mut h = StanceHold::default();
        h.step(0.0, NONCOMBAT, true, (0, false), &Ours::default());
        let mut now = 10.0;
        for s in stances {
            h.step(now, *s, true, (0, false), ours);
            now += 1.0;
        }
        h
    }

    #[test]
    fn a_combat_stance_the_player_takes_is_held_until_peace() {
        assert!(after(&[MELEE], &Ours::default()).is_active());
        assert!(after(&[MELEE, MELEE, MAGIC], &Ours::default()).is_active());
        assert!(!after(&[MELEE, NONCOMBAT], &Ours::default()).is_active());
    }

    #[test]
    fn a_stance_of_rynthsuites_own_starts_no_hold_and_ends_none() {
        let own = |stance, item| Ours {
            stance,
            item,
            corpses: 0,
        };
        assert!(!after(&[MELEE], &own(Some((true, 6.0)), None)).is_active());
        assert!(!after(&[MAGIC], &own(None, Some(8.0))).is_active());
        // Its last word was peace, or long ago: the player's.
        assert!(after(&[MELEE], &own(Some((false, 9.5)), None)).is_active());
        assert!(after(&[MELEE], &own(Some((true, 4.0)), None)).is_active());
        assert!(after(&[MELEE, NONCOMBAT], &own(Some((false, 10.5)), None)).is_active());
    }

    #[test]
    fn a_hold_ends_with_the_macro_a_death_a_portal_and_the_next_corpse() {
        let still = Ours::default();
        let opened = Ours {
            corpses: 1,
            ..still
        };
        for (running, at, ours) in [
            (false, (0, false), &still),
            (true, (1, false), &still),
            (true, (0, true), &still),
            (true, (0, false), &opened),
        ] {
            let mut h = after(&[MELEE], &still);
            h.step(12.0, MELEE, running, at, ours);
            assert!(!h.is_active(), "{running} {at:?} {ours:?}");
        }
    }

    #[test]
    fn the_stance_a_character_logs_in_with_or_takes_while_stopped_is_not_held() {
        let mut h = StanceHold::default();
        h.step(0.0, NONCOMBAT, true, (0, false), &Ours::default());
        h.step(1.0, MELEE, true, (0, false), &Ours::default());
        assert!(!h.is_active());
        let mut h = StanceHold::default();
        h.step(0.0, NONCOMBAT, false, (0, false), &Ours::default());
        h.step(10.0, MELEE, false, (0, false), &Ours::default());
        assert!(!h.is_active());
    }
}
