//! How the Rynth looter reads a profile: RynthAi's `VTankLootEvaluator`.
//!
//! Rules are tried in order and the first that matches wins, except that a Keep or Keep # rule
//! further down wins over a Salvage rule. Without an appraisal, a rule asking what only an
//! appraisal tells waits for it, unless something already known fails it.

use pyreal_client_model::World;
use pyreal_primitives::ObjectId;

use super::{int_needs_appraisal, matches, Character, Decided, LootAction, Profile, Req, Rule};
use crate::reads;

/// The property numbers an object's public description carries.
const PUBLIC_INTS: [u32; 23] = [
    1, 4, 5, 6, 7, 9, 10, 11, 12, 16, 18, 19, 50, 51, 91, 92, 94, 95, 131, 133, 151, 152, 280,
];
/// Int property 179, `ImbuedEffect`, and 303 to 306, an item's later imbues.
const IMBUES: [u32; 5] = [179, 303, 304, 305, 306];
/// Float property 54, `UseRadius`.
const USE_RADIUS: u32 = 54;
const BOOK: u32 = 33;
const SCROLL: u32 = 42;

/// Whether a condition reads what only an appraisal holds.
fn needs_id(q: &Req) -> bool {
    match q {
        // These never need it: some can't match at all.
        Req::Class(_)
        | Req::Disabled(_)
        | Req::DamagePercent
        | Req::Colour { .. }
        | Req::Unsupported
        | Req::SkillGe(..)
        | Req::PackSlotsGe(_)
        | Req::LevelGe(_)
        | Req::LevelLe(_)
        | Req::BaseSkill(..)
        | Req::Pyreal(..) => false,
        Req::StringValue(_, k) => *k != 1,
        Req::IntLe(_, k)
        | Req::IntGe(_, k)
        | Req::IntFlag(_, k)
        | Req::IntEq(_, k)
        | Req::IntNe(_, k) => {
            if *k >= reads::INT_EXTRA {
                // The scroll's spell comes with the object too.
                int_needs_appraisal(*k) && *k != reads::INT_EXTRA + 8
            } else {
                !PUBLIC_INTS.contains(k)
            }
        }
        Req::FloatLe(_, k) | Req::FloatGe(_, k) => {
            ![USE_RADIUS, reads::FLOAT_EXTRA + 8, reads::FLOAT_EXTRA + 9].contains(k)
        }
        _ => true,
    }
}

/// An integer property, from the public description where no appraisal has given it.
fn public_int(world: &World, item: ObjectId, key: u32) -> i64 {
    if let Some(v) = reads::int(world, item, key) {
        return v;
    }
    let Some(w) = world.weenie(item) else {
        return 0;
    };
    let d = &w.pwd;
    let v: Option<u32> = match key {
        1 => Some(d.obj_type),
        4 => d.priority,
        6 => d.items_capacity.map(u32::from),
        7 => d.containers_capacity.map(u32::from),
        9 => d.valid_locations,
        10 => d.location,
        11 => d.max_stack_size.map(u32::from),
        12 => d.stack_size.map(u32::from),
        16 => d.useability,
        18 => d.effects,
        50 => d.ammo_type.map(u32::from),
        51 => d.combat_use.map(u32::from),
        91 => d.max_structure.map(u32::from),
        92 => d.structure.map(u32::from),
        94 => d.target_type,
        95 => d.blip_color.map(u32::from),
        133 => d.radar_enum.map(u32::from),
        151 => d.hook_type.map(u32::from),
        152 => d.hook_item_types,
        280 => d.cooldown_id,
        _ => None,
    };
    v.map_or(0, i64::from)
}

/// One condition, as RynthAi judges it. `unit` divides the value and burden, for one unit of a
/// stack.
fn holds(q: &Req, world: &World, ch: &Character, item: ObjectId, unit: i64) -> bool {
    let int = |k: u32| {
        if k == IMBUES[0] {
            // Every imbue the item has.
            return IMBUES
                .iter()
                .fold(0, |v, k| v | public_int(world, item, *k));
        }
        let v = public_int(world, item, k);
        if k == 5 || k == 19 {
            v / unit.max(1)
        } else {
            v
        }
    };
    #[allow(clippy::cast_possible_truncation)]
    let single = |v: f64| v as f32;
    let float = |k: u32| {
        reads::float(world, item, k).unwrap_or_else(|| {
            world
                .weenie(item)
                .filter(|_| k == USE_RADIUS)
                .and_then(|w| w.pwd.use_radius)
                .map_or(0.0, f64::from)
        })
    };
    match q {
        // Colours can't be compared here, so a similar colour counts as met.
        Req::Colour { similar } => *similar,
        Req::IntLe(v, k) => int(*k) <= *v,
        Req::IntGe(v, k) => int(*k) >= *v,
        Req::IntFlag(v, k) => int(*k) & *v != 0,
        Req::IntEq(v, k) => int(*k) == *v,
        Req::IntNe(v, k) => int(*k) != *v,
        Req::FloatLe(v, k) => single(float(*k)) <= single(*v),
        Req::FloatGe(v, k) => single(float(*k)) >= single(*v),
        // A Book rule takes scrolls too, and a Scroll rule a book that is a scroll.
        Req::Class(c) => world.weenie(item).is_some_and(|w| {
            let is = reads::class_of(w).0;
            is == *c
                || (*c == BOOK && is == SCROLL)
                || (*c == SCROLL && is == BOOK && w.pwd.name.starts_with("Scroll"))
        }),
        q => matches(q, world, ch, item),
    }
}

/// Whether `rule` asks for an exact colour.
fn exact_colour(rule: &Rule) -> bool {
    rule.reqs
        .iter()
        .any(|q| matches!(q, Req::Colour { similar: false }))
}

/// Whether `rule` takes `item`: `None` it does not; `Some(true)` it can't be told without an
/// appraisal; `Some(false)` it does.
fn takes(
    rule: &Rule,
    world: &World,
    ch: &Character,
    item: ObjectId,
    appraised: bool,
    unit: i64,
) -> Option<bool> {
    let mut waits = false;
    for q in &rule.reqs {
        if !appraised && needs_id(q) {
            waits = true;
        } else if !holds(q, world, ch, item, unit) {
            return None;
        }
    }
    Some(waits)
}

/// Why the profile decides an item as it does, for "why wasn't this looted?".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Why {
    pub decided: Decided,
    /// The rules above the one that decided that came close, by place, each with the first
    /// condition the item failed.
    pub near: Vec<(usize, String)>,
    /// A switched-off rule, by place, that would have taken the item.
    pub switched_off: Option<usize>,
}

impl Profile {
    /// How the Rynth looter comes to its word on `item`.
    #[must_use]
    pub fn explain_rynth(&self, world: &World, ch: &Character, item: ObjectId) -> Why {
        let appraised = world.appraisal.get(item).is_some();
        let decided = self.decide_rynth(world, ch, item);
        let end = match decided {
            Decided::Rule(i) => i,
            Decided::Appraise | Decided::Nothing => self.rules.len(),
        };
        let mut near = Vec::new();
        let mut switched_off = None;
        for (i, rule) in self.rules.iter().enumerate().take(end) {
            let off = rule.reqs.iter().any(|q| matches!(q, Req::Disabled(true)));
            // Without the appraisal its values read 0, so only what is known is judged.
            let known = rule
                .reqs
                .iter()
                .filter(|q| !matches!(q, Req::Disabled(_)) && (appraised || !needs_id(q)));
            if off {
                if appraised
                    && switched_off.is_none()
                    && known.clone().all(|q| holds(q, world, ch, item, 1))
                {
                    switched_off = Some(i);
                }
                continue;
            }
            let mut passed = 0;
            for q in known {
                if holds(q, world, ch, item, 1) {
                    passed += 1;
                    continue;
                }
                if passed > 0 {
                    near.push((i, q.words().unwrap_or_default()));
                }
                break;
            }
        }
        Why {
            decided,
            near,
            switched_off,
        }
    }
}

fn keeps(a: LootAction) -> bool {
    matches!(a, LootAction::Keep | LootAction::KeepUpTo(_))
}

impl Profile {
    /// What the Rynth looter does with `item`.
    #[must_use]
    pub fn decide_rynth(&self, world: &World, ch: &Character, item: ObjectId) -> Decided {
        let appraised = world.appraisal.get(item).is_some();
        let decided = |i: usize, waits: bool| {
            if waits {
                Decided::Appraise
            } else {
                Decided::Rule(i)
            }
        };
        for (i, rule) in self.rules.iter().enumerate() {
            let Some(waits) = takes(rule, world, ch, item, appraised, 1) else {
                continue;
            };
            if rule.action == LootAction::Salvage && !waits {
                // An exact colour can't be compared here: a Keep rule asking for one is
                // taken to have it, wherever it stands, so nothing it may mean is salvaged.
                let kept = self
                    .rules
                    .iter()
                    .enumerate()
                    .filter(|(j, r)| keeps(r.action) && (*j > i || exact_colour(r)))
                    .find_map(|(j, r)| {
                        let mut r = r.clone();
                        r.reqs
                            .retain(|q| !matches!(q, Req::Colour { similar: false }));
                        Some((j, takes(&r, world, ch, item, appraised, 1)?))
                    });
                if let Some((j, waits)) = kept {
                    return decided(j, waits);
                }
            }
            return decided(i, waits);
        }
        Decided::Nothing
    }

    /// The Keep # rules that one unit of `item` meets, each by its key.
    #[must_use]
    pub fn keep_counts(&self, world: &World, ch: &Character, item: ObjectId) -> Vec<String> {
        let appraised = world.appraisal.get(item).is_some();
        let unit = world
            .weenie(item)
            .and_then(|w| w.pwd.stack_size)
            .map_or(1, i64::from)
            .max(1);
        self.rules
            .iter()
            .enumerate()
            .filter(|(_, r)| matches!(r.action, LootAction::KeepUpTo(_)))
            .filter(|(_, r)| takes(r, world, ch, item, appraised, unit) == Some(false))
            .map(|(i, r)| pyreal_automation::inventory::keep_key(&r.name, i))
            .collect()
    }
}
