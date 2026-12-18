//! What the controller judges of the character each tick for every activity: whether it is in a
//! fight, and whether it is down (dead, or recalling after a death), when nothing acts.

use std::time::Duration;

use crate::activity::Fight;
use crate::combat::Monster;
use crate::fight::{self, Strikes, Threat};
use crate::world::Observation;

/// How long a fall in health counts as a fight.
const FELL_COUNTS: Duration = Duration::from_secs(5);
/// How long automation waits after a death, once the character is alive and out of portal space
/// (RynthAi's DeathSettleMs). A portal by itself holds nothing: RynthAi has no portal hold.
pub const BACK_AFTER: Duration = Duration::from_secs(5);

/// Reads the fight from the character, the reachable monsters about and the fall of its health.
#[derive(Debug, Default)]
pub(super) struct FightSense {
    health: Option<(u32, u32)>,
    fell_at: Option<Duration>,
    strikes: Strikes,
}

impl FightSense {
    pub(super) fn see(
        &mut self,
        obs: &Observation,
        now: Duration,
        out_of_reach: impl Fn(&Monster) -> bool,
    ) -> (Fight, Threat) {
        let c = obs.character.as_deref();
        if let Some(c) = c {
            if self
                .health
                .is_some_and(|(cur, most)| c.health.1 == most && c.health.0 < cur)
            {
                self.fell_at = Some(now);
            }
            self.health = Some(c.health);
        }
        self.strikes.note(&obs.combat, now);
        let (near, threat) = fight::judge(obs, &self.strikes, out_of_reach);
        let falling = self
            .fell_at
            .is_some_and(|t| now.saturating_sub(t) < FELL_COUNTS);
        (
            fight::fight(near, c.is_some_and(|c| c.fighting), falling),
            threat,
        )
    }
}

/// Why nothing acts for the character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Down {
    Dead,
    /// The client recalls the character after a death.
    Recall,
    /// The player's own trip from Travel.
    Trip,
}

/// What changed this tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Change {
    None,
    Started(Down),
    Ended(Down),
}

/// The hold from a death until [`BACK_AFTER`] after the character is alive and out of portal
/// space (RynthAiPlugin.Safety.cs, HoldForDeath).
#[derive(Debug, Default)]
pub(super) struct Downtime {
    deaths: Option<u32>,
    /// Why it holds, and since when the character has been back.
    hold: Option<(Down, Option<Duration>)>,
}

impl Downtime {
    pub(super) fn see(&mut self, obs: &Observation, now: Duration) -> Change {
        let died = self.deaths.is_some_and(|d| obs.deaths > d);
        self.deaths = Some(obs.deaths);
        let dead = died || obs.character.as_ref().is_some_and(|c| c.dead());
        let was = self.hold.map(|(d, _)| d);
        if dead {
            self.hold = Some((Down::Dead, None));
            return if was == Some(Down::Dead) {
                Change::None
            } else {
                Change::Started(Down::Dead)
            };
        }
        // Portal space on the way back from a death keeps the hold. Portal space by itself
        // starts none.
        if obs.portal_space || obs.recalling {
            return match &mut self.hold {
                Some((_, back)) => {
                    *back = None;
                    Change::None
                }
                None if obs.recalling => {
                    self.hold = Some((Down::Recall, None));
                    Change::Started(Down::Recall)
                }
                None => Change::None,
            };
        }
        let Some((down, back)) = &mut self.hold else {
            return Change::None;
        };
        let down = *down;
        if now.saturating_sub(*back.get_or_insert(now)) >= BACK_AFTER {
            self.hold = None;
            return Change::Ended(down);
        }
        Change::None
    }

    /// Why it holds now.
    pub(super) fn holding(&self) -> Option<Down> {
        self.hold.map(|(d, _)| d)
    }
}

/// How long automation waits after the player's own trip from Travel ends, out of portal space.
pub const AFTER_TRIP: Duration = Duration::from_secs(5);

/// The hold while the player's own trip from Travel is under way, until [`AFTER_TRIP`] after it
/// ends.
#[derive(Debug, Default)]
pub(super) struct TripHold {
    /// Holding, and since when the trip has been over.
    hold: Option<Option<Duration>>,
}

impl TripHold {
    pub(super) fn see(&mut self, obs: &Observation, now: Duration) -> Change {
        if obs.travelling {
            return if self.hold.replace(None).is_some() {
                Change::None
            } else {
                Change::Started(Down::Trip)
            };
        }
        let Some(over) = &mut self.hold else {
            return Change::None;
        };
        if obs.portal_space {
            *over = None;
            return Change::None;
        }
        if now.saturating_sub(*over.get_or_insert(now)) >= AFTER_TRIP {
            self.hold = None;
            return Change::Ended(Down::Trip);
        }
        Change::None
    }

    pub(super) fn holding(&self) -> bool {
        self.hold.is_some()
    }
}

/// How long under a heal line in a fight with no heal landing before combat has the turn.
pub const HEAL_GIVE_UP: Duration = Duration::from_secs(6);
/// How long combat has it then.
pub const HEAL_RELEASE: Duration = Duration::from_secs(5);
/// While combat has it, a kit or potion goes between combat's actions at most this often.
pub const KIT_EVERY: Duration = Duration::from_millis(2500);
/// The rise in health, in percent of its most, that counts as a heal landing.
const HEAL_RISE: u32 = 3;
/// How long a heal's want may stop being urgent (it waits to see its kit land) and still count
/// as under the line.
const UNDER_GRACE: Duration = Duration::from_secs(5);

/// What changed in the heal hold this tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HealChange {
    None,
    Started,
    Ended(&'static str),
}

/// The heal hold: under a heal line in a fight with no heal landing for [`HEAL_GIVE_UP`], combat
/// has the turn for [`HEAL_RELEASE`]; a heal that needs no stance change still goes. Never with
/// health under [`fight::LOW_HEALTH`].
#[derive(Debug, Default)]
pub(super) struct HealHold {
    since: Option<Duration>,
    /// The lowest health since then, in percent.
    low: u32,
    until: Option<Duration>,
    /// When a heal last wanted a turn urgently.
    under_at: Option<Duration>,
}

impl HealHold {
    pub(super) fn see(
        &mut self,
        under: bool,
        fight: bool,
        health: Option<(u32, u32)>,
        now: Duration,
        under_way: bool,
    ) -> HealChange {
        let pct = match health {
            Some((cur, most)) if most > 0 => {
                u32::try_from(u64::from(cur) * 100 / u64::from(most)).unwrap_or(100)
            }
            _ => return self.reset("health is not known"),
        };
        if under {
            self.under_at = Some(now);
        }
        let under = self
            .under_at
            .is_some_and(|t| now.saturating_sub(t) < UNDER_GRACE);
        if !under {
            return self.reset("no vital is under its line");
        }
        if !fight {
            return self.reset("the fight is over");
        }
        // Very low, the heals keep the turn: a kit that failed is tried again before any attack.
        if pct < fight::LOW_HEALTH {
            self.since = Some(now);
            self.low = pct;
            return if self.until.take().is_some() {
                HealChange::Ended("health is very low")
            } else {
                HealChange::None
            };
        }
        if self.since.is_none() {
            self.since = Some(now);
            self.low = pct;
            return HealChange::None;
        }
        if pct >= self.low + HEAL_RISE {
            self.since = Some(now);
            self.low = pct;
            return if self.until.take().is_some() {
                HealChange::Ended("a heal landed")
            } else {
                HealChange::None
            };
        }
        self.low = self.low.min(pct);
        if let Some(t) = self.until {
            if now < t {
                return HealChange::None;
            }
            self.until = None;
            self.since = Some(now);
            return HealChange::Ended("its 5 seconds are over");
        }
        // A kit whose use is out, or a caster on its way for a heal, puts the turn off.
        if !under_way
            && self
                .since
                .is_some_and(|t| now.saturating_sub(t) >= HEAL_GIVE_UP)
        {
            self.until = Some(now + HEAL_RELEASE);
            return HealChange::Started;
        }
        HealChange::None
    }

    fn reset(&mut self, why: &'static str) -> HealChange {
        self.since = None;
        if self.until.take().is_some() {
            HealChange::Ended(why)
        } else {
            HealChange::None
        }
    }

    /// Whether combat has the turn now.
    pub(super) fn released(&self, now: Duration) -> bool {
        self.until.is_some_and(|t| now < t)
    }
}
