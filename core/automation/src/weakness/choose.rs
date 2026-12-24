//! Choosing by a row: the damage type that gets through best, the weapon or bomb that strikes
//! with it, and whether it is clearly better than the rest, for the vulnerability to cast first.

use pyreal_plugin_api::combat::DamageType;

use crate::combat::{Arm, Weapon};

use super::TYPES;

/// The best type is clearly better when its share is at least this many times every other's.
pub const CLEARLY_BETTER: f32 = 1.25;

/// Shares within this part of the larger one are a tie.
pub const TIED: f32 = 0.01;

/// A rending weapon's share of its type is counted this many times over: the server lets the
/// blow through as a vulnerability of the wielder's skill over 160 (melee) or 144 (missile), from
/// 1 to 2.5.
pub const RENDING: f32 = 1.5;

/// The type chosen and its share.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pick {
    pub damage: DamageType,
    pub share: f32,
    /// Its share is at least [`CLEARLY_BETTER`] times the others'.
    pub clearly: bool,
}

/// The fixed order with nothing known: fire, lightning, cold, acid, slash, pierce, bludgeon,
/// nether; nether first for a character of Void Magic and not War Magic.
#[must_use]
pub fn fixed_order(void_first: bool) -> Vec<DamageType> {
    let mut order = DamageType::ELEMENTS.to_vec();
    if void_first {
        order.retain(|t| *t != DamageType::Nether);
        order.insert(0, DamageType::Nether);
    }
    order
}

/// RynthAi's order with no weakness row at all: slash, fire, cold, lightning, acid, pierce,
/// bludgeon, nether; nether first for a character of Void Magic and not War Magic.
#[must_use]
pub fn fallback_order(void_first: bool) -> Vec<DamageType> {
    let mut order = vec![
        DamageType::Slash,
        DamageType::Fire,
        DamageType::Cold,
        DamageType::Lightning,
        DamageType::Acid,
        DamageType::Pierce,
        DamageType::Bludgeon,
        DamageType::Nether,
    ];
    if void_first {
        order.retain(|t| *t != DamageType::Nether);
        order.insert(0, DamageType::Nether);
    }
    order
}

pub(crate) fn tied(a: f32, b: f32) -> bool {
    (a - b).abs() <= TIED * a.abs().max(b.abs())
}

/// Of `can`, the type `share` says gets through best. Shares within [`TIED`] tie, and a tie goes
/// to the earlier type of `order`. It is clearly better when its share is at least
/// [`CLEARLY_BETTER`] times each other known type of `can`, or of the whole row when `can` holds
/// no other. `None` when no type of `can` has a share.
#[must_use]
pub fn best_type(
    can: &[DamageType],
    share: &dyn Fn(DamageType) -> Option<f32>,
    order: &[DamageType],
) -> Option<Pick> {
    let rank = |t: DamageType| order.iter().position(|o| *o == t).unwrap_or(usize::MAX);
    let mut best: Option<(DamageType, f32)> = None;
    for t in can {
        let Some(s) = share(*t) else {
            continue;
        };
        best = match best {
            None => Some((*t, s)),
            Some((b, bs)) if tied(s, bs) => {
                Some(if rank(*t) < rank(b) { (*t, s) } else { (b, bs) })
            }
            Some((_, bs)) if s > bs => Some((*t, s)),
            keep => keep,
        };
    }
    let (damage, s) = best?;
    let others = |from: &[DamageType]| -> Vec<f32> {
        from.iter()
            .filter(|t| **t != damage)
            .filter_map(|t| share(*t))
            .collect()
    };
    let mut rest = others(can);
    if rest.is_empty() {
        rest = others(&TYPES);
    }
    let clearly = !rest.is_empty() && rest.iter().all(|o| s >= o * CLEARLY_BETTER);
    Some(Pick {
        damage,
        share: s,
        clearly,
    })
}

/// What `w` is worth against a row: its best type and that type's share, a rending one counted
/// [`RENDING`] times. `None` when the row has none of its types.
#[must_use]
pub fn weapon_worth(
    w: &Weapon,
    share: &dyn Fn(DamageType) -> Option<f32>,
) -> Option<(DamageType, f32)> {
    let mut best: Option<(DamageType, f32)> = None;
    for t in DamageType::ELEMENTS {
        if w.strikes() & t.mask() == 0 {
            continue;
        }
        let Some(mut s) = share(t) else {
            continue;
        };
        if w.imbued & t.mask() != 0 {
            s *= RENDING;
        }
        if best.is_none_or(|(_, b)| s > b && !tied(s, b)) {
            best = Some((t, s));
        }
    }
    best
}

/// What a War or Void spell of `t` does from `caster`, as a share of the spell's damage, given
/// the share `share` of `t` that gets through: the caster's bonus counts for its own element and
/// a rending of `t` [`RENDING`] times, as the server works it. Nothing lifts a share of 0.
#[must_use]
pub fn cast_worth(caster: Option<&Weapon>, t: DamageType, share: f32) -> f32 {
    let Some(w) = caster.filter(|w| w.arm == Arm::Caster) else {
        return share;
    };
    let mut s = share;
    if w.damage == t.mask() {
        s *= w.elemental.unwrap_or(1.0);
    }
    if w.imbued & t.mask() != 0 {
        s *= RENDING;
    }
    s
}

/// The best of `weapons` against a row, with the type it strikes with: ties go to the one held,
/// then the lower id. `None` when the row has none of their types.
#[must_use]
pub fn best_weapon<'w>(
    weapons: impl Iterator<Item = &'w Weapon>,
    share: &dyn Fn(DamageType) -> Option<f32>,
) -> Option<(&'w Weapon, DamageType, f32)> {
    best_weapon_by(weapons, &|w| weapon_worth(w, share))
}

/// The best of `weapons` by `worth`, with the type it strikes with: ties go to the one held,
/// then the lower id. `None` when `worth` gives none of them a type.
#[must_use]
pub fn best_weapon_by<'w>(
    weapons: impl Iterator<Item = &'w Weapon>,
    worth: &dyn Fn(&Weapon) -> Option<(DamageType, f32)>,
) -> Option<(&'w Weapon, DamageType, f32)> {
    let mut best: Option<(&Weapon, DamageType, f32)> = None;
    for w in weapons {
        let Some((t, s)) = worth(w) else {
            continue;
        };
        let better = match best {
            None => true,
            Some((b, _, bs)) if tied(s, bs) => {
                (w.held, std::cmp::Reverse(w.id)) > (b.held, std::cmp::Reverse(b.id))
            }
            Some((_, _, bs)) => s > bs,
        };
        if better {
            best = Some((w, t, s));
        }
    }
    best
}

/// The best bomb among `weapons` (the thrown ones) against a row.
#[must_use]
pub fn best_bomb<'w>(
    weapons: &'w [Weapon],
    share: &dyn Fn(DamageType) -> Option<f32>,
) -> Option<(&'w Weapon, DamageType, f32)> {
    let bombs = weapons
        .iter()
        .filter(|w| w.arm == Arm::Thrown && !w.improvised);
    best_weapon(bombs, share)
}
