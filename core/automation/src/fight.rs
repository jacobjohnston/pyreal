//! Whether the character is in a fight: one judgement the controller makes each tick for Auto-Buff's
//! wait, Auto-Loot's waits and turns, and whether combat is engaged.
//!
//! A monster counts when it is reachable: in sight or it struck the character in the last few
//! seconds, on the character's floor, and not one the server said was out of reach. A monster
//! behind a wall or a door that has not struck counts for nothing, however near.

use std::collections::BTreeMap;
use std::time::Duration;

use pyreal_plugin_api::combat::{CombatEvent, Side};

use crate::activity::{Fight, FIGHT_RANGE};
use crate::combat::{Field, Monster};
use crate::world::{Observation, Place};

/// How near a reachable monster is close, in metres: combat comes first and loot waits.
pub const CLOSE: f32 = 5.0;
/// How long after a blow, a miss or a spell at the character the one who sent it counts.
pub const STRUCK_WITHIN: Duration = Duration::from_secs(4);
/// How long after Auto-Combat's last attack or cast its target counts as locked.
pub const LOCKED_FOR: Duration = Duration::from_secs(3);
/// Indoors, a monster this much higher or lower than the character is on another floor.
const INDOOR_RISE: f32 = 2.5;
/// Outdoors, a monster this much higher or lower, and steeper than [`FLOOR_SLOPE`], is on a ledge.
const FLOOR_RISE: f32 = 3.0;
const FLOOR_SLOPE: f32 = 0.75;
/// Health under this percent of its most is very low: the heals keep the turn and Stay alive steps back.
pub const LOW_HEALTH: u32 = 30;

/// Whether a cell is inside a building or a dungeon.
const fn indoors(cell: u32) -> bool {
    cell & 0xFFFF >= 0x0100
}

/// Whether `there`, `distance` metres off, is on another floor than `here` or on a ledge above or
/// below it. Indoors, a floor above or below is another cell of the same building or dungeon; in
/// one cell a slope joins them.
#[must_use]
pub fn other_floor(here: &Place, there: &Place, distance: f32) -> bool {
    let rise = (there.z - here.z).abs();
    if indoors(there.cell)
        && indoors(here.cell)
        && there.cell >> 16 == here.cell >> 16
        && there.cell != here.cell
        && rise > INDOOR_RISE
    {
        return true;
    }
    if rise <= FLOOR_RISE {
        return false;
    }
    let flat = if there.cell >> 16 == here.cell >> 16 {
        ((there.x - here.x).powi(2) + (there.y - here.y).powi(2)).sqrt()
    } else {
        (distance * distance - rise * rise).max(0.0).sqrt()
    };
    rise > FLOOR_SLOPE * flat
}

/// Whether `m` is reachable from `here`: in sight or `struck` lately, on the same floor, and not
/// `out_of_reach`.
#[must_use]
pub fn reachable(m: &Monster, here: Option<&Place>, struck: bool, out_of_reach: bool) -> bool {
    let floor = match (here, m.place.as_ref()) {
        (Some(h), Some(p)) => !other_floor(h, p, m.distance),
        _ => true,
    };
    (m.seen() || struck) && floor && !out_of_reach && m.health.is_none_or(|h| h > 0.0)
}

/// Who struck the character lately, from the fights' events.
#[derive(Debug, Clone, Default)]
pub struct Strikes {
    /// The last blow, miss or spell at the character.
    last: Option<Duration>,
    by_id: BTreeMap<u32, Duration>,
    /// By name, for a blow whose sender could not be told by id.
    by_name: BTreeMap<String, Duration>,
}

impl Strikes {
    /// Note the tick's events.
    pub fn note(&mut self, events: &[CombatEvent], now: Duration) {
        for e in events {
            let (CombatEvent::Damage {
                side: Side::Taken,
                other,
                name,
                ..
            }
            | CombatEvent::Evaded {
                side: Side::Taken,
                other,
                name,
            }
            | CombatEvent::Resisted {
                side: Side::Taken,
                other,
                name,
            }) = e
            else {
                if let CombatEvent::Kill { id, .. } = e {
                    self.by_id.remove(id);
                }
                continue;
            };
            self.last = Some(now);
            match other {
                Some(id) => {
                    self.by_id.insert(*id, now);
                }
                None => {
                    self.by_name.insert(name.clone(), now);
                }
            }
        }
        let fresh = |t: &Duration| now.saturating_sub(*t) < STRUCK_WITHIN;
        self.by_id.retain(|_, t| fresh(t));
        self.by_name.retain(|_, t| fresh(t));
    }

    /// Whether anything struck the character lately.
    #[must_use]
    pub fn any(&self, now: Duration) -> bool {
        self.last
            .is_some_and(|t| now.saturating_sub(t) < STRUCK_WITHIN)
    }

    /// Whether `m` struck the character lately: by its id, or by its name where the blow had none.
    #[must_use]
    pub fn by(&self, m: &Monster) -> bool {
        self.by_id.contains_key(&m.id) || self.by_name.contains_key(&m.name)
    }

    /// Whether something struck the character lately from no monster `f` holds.
    #[must_use]
    pub fn unplaced(&self, f: &Field) -> bool {
        !self.by_name.is_empty() || self.by_id.keys().any(|id| f.monster(*id).is_none())
    }
}

/// What the controller judges of the monsters about, each tick.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Threat {
    /// The monsters about are known (Auto-Combat is on): without them only the blows tell.
    pub known: bool,
    /// A reachable monster stands within [`CLOSE`].
    pub close: bool,
    /// A reachable monster struck the character lately.
    pub striking: bool,
    /// Something struck the character lately from no monster the field holds.
    pub unplaced: bool,
    /// Auto-Combat attacked or cast in the last [`LOCKED_FOR`]: its target is locked.
    pub locked: bool,
    /// A reachable monster in sight stands within Auto-Combat's Monster Range while Auto-Combat
    /// runs (RynthAi's HasEngageableTarget). Filled by the controller each tick.
    pub in_range: bool,
    /// Auto-Combat runs with a Monster Range. Filled by the controller each tick.
    pub combat_on: bool,
    /// The reachable monsters, by id.
    pub reachable: Vec<u32>,
}

impl Threat {
    /// The fight is engaged: a reachable monster close or striking, or combat's target locked.
    /// Boost Loot never goes ahead of it.
    #[must_use]
    pub const fn engaged(&self) -> bool {
        self.close || self.striking || self.locked
    }

    /// A reachable monster is close or striking: a loot walk or open stops for combat.
    #[must_use]
    pub const fn pressing(&self) -> bool {
        self.close || self.striking
    }

    /// The character was struck lately by a reachable monster or one the field doesn't hold: a
    /// hunt's walk waits for the fight.
    #[must_use]
    pub const fn struck(&self) -> bool {
        self.striking || self.unplaced
    }

    /// A fight is on for the item chores: a monster within Monster Range, or the fight engaged
    /// (RynthAi's FightIsOn, RynthAiPlugin.Chores.cs).
    #[must_use]
    pub const fn fight_is_on(&self) -> bool {
        self.in_range || self.engaged()
    }

    /// No reachable monster is close, as far as the client knows.
    #[must_use]
    pub const fn clear(&self) -> bool {
        self.known && !self.close
    }
}

/// The fight from the monsters about and the blows at the character: why it is a fight for
/// Auto-Buff's wait, and the threat for loot and combat. `out_of_reach` says which monsters the
/// server said were out of reach.
#[must_use]
pub fn judge(
    obs: &Observation,
    strikes: &Strikes,
    out_of_reach: impl Fn(&Monster) -> bool,
) -> (bool, Threat) {
    let here = obs.position.as_ref();
    let mut t = Threat::default();
    let mut near = false;
    if let Some(f) = obs.field.as_ref() {
        t.known = true;
        t.unplaced = strikes.unplaced(f);
        for m in &f.monsters {
            let struck = strikes.by(m);
            if !reachable(m, here, struck, out_of_reach(m)) {
                continue;
            }
            t.reachable.push(m.id);
            t.close |= m.distance <= CLOSE;
            t.striking |= struck;
            near |= m.distance <= CLOSE || (m.seen() && m.distance <= FIGHT_RANGE);
        }
    }
    (near, t)
}

/// Whether a reachable monster in sight stands within `range` metres: Auto-Combat's Monster Range,
/// never under a metre (CombatManager.HasCloseThreat).
#[must_use]
pub fn within_range(obs: &Observation, threat: &Threat, range: f32) -> bool {
    let range = range.max(1.0);
    obs.field.as_ref().is_some_and(|f| {
        f.monsters
            .iter()
            .any(|m| threat.reachable.contains(&m.id) && m.seen() && m.distance <= range)
    })
}

/// Whether the character's health is under Heal At (RynthAi's BuffManager.BuffsWaitForFight
/// `hurt`): a line over 0, and a health known and over 0.
#[must_use]
pub fn under_heal_at(obs: &Observation) -> bool {
    let (Some(at), Some(c)) = (obs.heal_at, obs.character.as_deref()) else {
        return false;
    };
    let (cur, most) = c.health;
    at > 0 && most > 0 && cur > 0 && u64::from(cur) * 100 < u64::from(most) * u64::from(at)
}

/// Why it is a fight, from what [`judge`] found and the character.
#[must_use]
pub fn fight(near: bool, fighting: bool, health_falling: bool) -> Fight {
    if near {
        Fight::MonsterNear
    } else if fighting {
        Fight::Fighting
    } else if health_falling {
        Fight::HealthFalling
    } else {
        Fight::None
    }
}
