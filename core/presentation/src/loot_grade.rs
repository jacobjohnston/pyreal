//! Item modifier grades: how good each of an item's modifiers is.
//!
//! A value is graded alone, against everything the world's loot generator rolls for that modifier
//! on that kind of item, with every loot tier counted equally: the top 40% is Fine, 15% Superior,
//! 5% Epic and 1% Legendary, and anything at or past where Legendary starts is Legendary. Any item
//! is graded, loot or not. Values the loot generator adds to an item's own (2005 and Launch damage,
//! and every world's speed and protections) are graded only for items whose own values are known.
//! The generator's tables are in [`crate::loot_grade_tables`], made by `tools/loot-grades`.

use crate::loot_grade_tables::{
    Base, Cut, EOR_BASES, EOR_CUTS, INFILTRATION_BASES, INFILTRATION_CUTS, LAUNCH_BASES,
    LAUNCH_CUTS,
};
use pyreal_client_contract::{AppraisalView, LootGrades};
use pyreal_primitives::EraId;

/// Equip-mask bits the armor and item-level tables are chosen by.
const SHIELD: u32 = 0x0020_0000;
const HEAD: u32 = 0x0000_0001;
const HANDS: u32 = 0x0000_0020;
const FEET: u32 = 0x0000_0100;
const BODY_ARMOR: u32 = 0x0000_7E1E;
const CLOAK: u32 = 0x0800_0000;
const SIGILS: u32 = 0x7000_0000;

/// Slots of the fire, cold, acid and lightning protections in [`AppraisalView::armor_mods`].
const ELEMENT_SLOTS: [usize; 4] = [4, 3, 5, 7];

/// Skills the End of Retail melee scripts are named by.
const TWO_HANDED_COMBAT: u32 = 41;
const HEAVY_WEAPONS: u32 = 44;
const LIGHT_WEAPONS: u32 = 45;
const FINESSE_WEAPONS: u32 = 46;

/// The held slot casters go in.
const HELD: u32 = 0x0100_0000;
/// `AttackType` bits of the double and triple strikes.
const MULTI_STRIKE: u32 = 0x79E0;
/// `AttackType` bits of the slashes.
const SLASHES: u32 = 0x1C64;

/// An item no table knows: no values of its own.
static NO_BASE: Base = Base {
    wcid: 0,
    kind: "",
    damage: -1,
    weapon_time: -1,
    variance: f64::NAN,
    armor_level: -1,
    damage_mod: f64::NAN,
    offense: f64::NAN,
    defense: f64::NAN,
    vs: [f64::NAN; 4],
};

/// What kind of item a modifier's table is chosen by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Unarmed,
    Sword,
    SwordMs,
    Axe,
    Mace,
    Spear,
    Dagger,
    DaggerMs,
    Staff,
    TwoHandedSpear,
    TwoHandedSword,
    Bow,
    Crossbow,
    Atlatl,
    Thrown,
    Caster,
}

/// The kind of an item no table knows, from its weapon type, skill and attacks.
fn family(p: &AppraisalView) -> Option<Family> {
    if p.mana_conversion_mod.is_some()
        || p.elemental_damage_mod.is_some()
        || (p.weapon.is_none() && p.valid_locations & HELD != 0)
    {
        return Some(Family::Caster);
    }
    let w = p.weapon?;
    let attacks = p
        .attack_type
        .and_then(|a| u32::try_from(a).ok())
        .unwrap_or(0);
    let multi = attacks & MULTI_STRIKE != 0;
    // The weapon type, else the pre-2012 skill the weapon uses.
    let by_type = match p.weapon_type {
        Some(1) => Some(Family::Unarmed),
        Some(2) => Some(Family::Sword),
        Some(3) => Some(Family::Axe),
        Some(4) => Some(Family::Mace),
        Some(5) => Some(Family::Spear),
        Some(6) => Some(Family::Dagger),
        Some(7) => Some(Family::Staff),
        Some(8) => Some(Family::Bow),
        Some(9) => Some(Family::Crossbow),
        Some(10) => Some(if launcher(p) {
            Family::Atlatl
        } else {
            Family::Thrown
        }),
        Some(11) => Some(if attacks & SLASHES == 0 && attacks != 0 {
            Family::TwoHandedSpear
        } else {
            Family::TwoHandedSword
        }),
        _ => None,
    };
    let f = by_type.or(match w.weapon_skill {
        1 => Some(Family::Axe),
        2 => Some(Family::Bow),
        3 => Some(Family::Crossbow),
        4 => Some(Family::Dagger),
        5 => Some(Family::Mace),
        9 => Some(Family::Spear),
        10 => Some(Family::Staff),
        11 => Some(Family::Sword),
        12 => Some(if launcher(p) {
            Family::Atlatl
        } else {
            Family::Thrown
        }),
        13 => Some(Family::Unarmed),
        _ => None,
    })?;
    Some(match f {
        Family::Sword if multi => Family::SwordMs,
        Family::Dagger if multi => Family::DaggerMs,
        f => f,
    })
}

/// A family's kind as an era's tables name it.
const fn kind_name(era: EraId, f: Family) -> &'static str {
    match era {
        EraId::Eor => match f {
            Family::Unarmed => "Unarmed",
            Family::Sword => "Sword",
            Family::SwordMs => "SwordMS",
            Family::Axe => "Axe",
            Family::Mace => "Mace",
            Family::Spear => "Spear",
            Family::Dagger => "Dagger",
            Family::DaggerMs => "DaggerMS",
            Family::Staff => "Staff",
            Family::TwoHandedSpear => "TwoHandedSpear",
            Family::TwoHandedSword => "TwoHandedSword",
            Family::Bow => "Bow",
            Family::Crossbow => "Crossbow",
            Family::Atlatl | Family::Thrown => "Atlatl",
            Family::Caster => "Caster",
        },
        EraId::Infiltration => match f {
            Family::Unarmed => "unarmed",
            Family::Sword | Family::TwoHandedSword => "sword",
            Family::SwordMs => "sword_ms",
            Family::Axe => "axe",
            Family::Mace => "mace",
            Family::Spear | Family::TwoHandedSpear => "spear",
            Family::Dagger => "dagger",
            Family::DaggerMs => "dagger_ms",
            Family::Staff => "staff",
            Family::Bow => "bow",
            Family::Crossbow => "crossbow",
            Family::Atlatl | Family::Thrown => "atlatl",
            Family::Caster => "caster",
        },
        EraId::Launch => match f {
            Family::Unarmed => "unarmed",
            Family::Sword | Family::SwordMs | Family::TwoHandedSword => "swords",
            Family::Axe => "axes",
            Family::Mace => "maces",
            Family::Spear | Family::TwoHandedSpear => "spears",
            Family::Dagger | Family::DaggerMs => "daggers",
            Family::Staff => "staves",
            Family::Bow => "bows",
            Family::Crossbow => "crossbows",
            Family::Atlatl | Family::Thrown => "thrown",
            Family::Caster => "casters",
        },
    }
}

/// One world era's tables.
struct Tables {
    cuts: &'static [(&'static str, Cut)],
    bases: &'static [Base],
}

impl Tables {
    fn of(era: EraId) -> Self {
        match era {
            EraId::Eor => Self {
                cuts: EOR_CUTS,
                bases: EOR_BASES,
            },
            EraId::Infiltration => Self {
                cuts: INFILTRATION_CUTS,
                bases: INFILTRATION_BASES,
            },
            EraId::Launch => Self {
                cuts: LAUNCH_CUTS,
                bases: LAUNCH_BASES,
            },
        }
    }

    fn base(&self, wcid: u32) -> Option<&'static Base> {
        self.bases
            .binary_search_by_key(&wcid, |b| b.wcid)
            .ok()
            .map(|i| &self.bases[i])
    }

    fn grade(&self, key: &str, v: f64) -> Option<u8> {
        let i = self.cuts.binary_search_by_key(&key, |(k, _)| k).ok()?;
        grade(&self.cuts[i].1, v)
    }
}

/// The grade of `v`: 1 Fine to 4 Legendary, or `None` for plain.
fn grade(c: &Cut, v: f64) -> Option<u8> {
    const EPS: f64 = 1e-4;
    if !v.is_finite() {
        return None;
    }
    let reaches = |t: f64| {
        if c.higher {
            v >= t - EPS
        } else {
            v <= t + EPS
        }
    };
    // Past the best the generator rolls (tinkering, another server's loot) is Legendary.
    if (c.higher && v > c.best + EPS) || (!c.higher && v < c.best - EPS) {
        return Some(4);
    }
    (0..4)
        .rev()
        .find(|&g| !c.at[g].is_nan() && reaches(c.at[g]))
        .map(|g| u8::try_from(g + 1).unwrap_or(1))
}

/// The grade a cantrip's name gives it: Minor Fine up to Legendary Legendary.
#[must_use]
pub fn cantrip_grade(name: &str) -> Option<u8> {
    let first = name.split_whitespace().next()?;
    match first {
        "Minor" => Some(1),
        "Major" => Some(2),
        "Epic" => Some(3),
        "Legendary" => Some(4),
        _ => None,
    }
}

/// The colour index a graded line is drawn in: 6 Fine to 9 Legendary. A value raised or lowered
/// by magic keeps its enchantment colour.
#[must_use]
pub fn graded_colour(enchanted: u8, grade: Option<u8>) -> u8 {
    if enchanted != 0 {
        return enchanted;
    }
    grade.map_or(0, |g| 5 + g.clamp(1, 4))
}

/// The grades of an appraised item that is `wcid` in a world of `era`. `spell_levels` gives each
/// item spell's raw id and level I to VIII.
#[must_use]
pub fn grade_item(
    p: &AppraisalView,
    era: EraId,
    wcid: u32,
    spell_levels: &[(u32, u32)],
) -> LootGrades {
    let t = Tables::of(era);
    let base = t.base(wcid).unwrap_or(&NO_BASE);
    let kind = if base.kind.is_empty() {
        family(p).map_or("", |f| kind_name(era, f))
    } else {
        base.kind
    };
    let mut g = LootGrades::default();
    match era {
        EraId::Eor => eor(&t, kind, base, p, &mut g),
        EraId::Infiltration => infiltration(&t, kind, base, p, &mut g),
        EraId::Launch => launch(&t, kind, base, p, &mut g),
    }
    armor(&t, era, base, p, &mut g);
    if era != EraId::Launch {
        g.workmanship = p
            .workmanship
            .and_then(|w| t.grade("workmanship", f64::from(w)));
    }
    if era == EraId::Eor {
        let rated = p
            .gear_ratings
            .iter()
            .flatten()
            .copied()
            .filter(|v| *v > 0)
            .max();
        let key = if p.armor_level.is_some_and(|a| a > 0) {
            "gear_rating_armor"
        } else {
            "gear_rating_clothing_jewelry"
        };
        g.ratings = rated.and_then(|v| t.grade(key, f64::from(v)));
        if let Some(l) = p.item_level.filter(|l| l.max_level > 0) {
            let key = if p.valid_locations & CLOAK != 0 {
                Some("cloak_max_level")
            } else if p.valid_locations & SIGILS != 0 {
                Some("aetheria_max_level")
            } else {
                None
            };
            g.item_level = key.and_then(|k| t.grade(k, f64::from(l.max_level)));
        }
    }
    if let Some(spells) = &p.magic.spells {
        for s in spells.iter().filter(|s| !s.enchantment) {
            let grade = cantrip_grade(&s.name).or_else(|| {
                spell_levels
                    .iter()
                    .find(|(id, _)| *id == s.raw_id)
                    .and_then(|(_, level)| t.grade("spell_level", f64::from(*level)))
            });
            if let Some(grade) = grade {
                g.spells.push((s.raw_id, grade));
            }
        }
    }
    g
}

/// Percent faster than the base speed.
fn speed(base: &Base, p: &AppraisalView) -> Option<f64> {
    let w = p.weapon?;
    (base.weapon_time > 0 && w.weapon_time >= 0)
        .then(|| (1.0 - f64::from(w.weapon_time) / f64::from(base.weapon_time)) * 100.0)
}

fn launcher(p: &AppraisalView) -> bool {
    p.valid_locations & 0x0040_0000 != 0
}

fn elemental_launcher(p: &AppraisalView) -> bool {
    p.elemental_damage_bonus.is_some_and(|n| n > 0)
}

fn eor(t: &Tables, kind: &str, base: &Base, p: &AppraisalView, g: &mut LootGrades) {
    let defense = |slot: usize| p.defense_mods[slot];
    if kind == "Caster" {
        g.mana_conversion = p
            .mana_conversion_mod
            .and_then(|m| t.grade("caster_mana_conversion", m));
        g.caster_elemental = p
            .elemental_damage_mod
            .and_then(|m| t.grade("caster_elemental", m));
        g.defense[0] = defense(0).and_then(|v| t.grade("caster_defense", v));
    } else if let Some(w) = p.weapon {
        if matches!(kind, "Bow" | "Crossbow" | "Atlatl") || launcher(p) {
            let kind = kind.to_ascii_lowercase();
            let element = if elemental_launcher(p) {
                "elemental"
            } else {
                "non_elemental"
            };
            g.damage_mod = t.grade(
                &format!("missile_damage_mod/{kind}_{element}"),
                w.damage_mod,
            );
            g.elemental_bonus = p.elemental_damage_bonus.and_then(|n| {
                t.grade(
                    &format!("missile_elemental_bonus/{kind}_elemental"),
                    f64::from(n),
                )
            });
            g.damage = g.elemental_bonus;
            g.defense[0] = defense(0).and_then(|v| t.grade("missile_defense", v));
        } else if let Some((script, short)) = eor_melee_scripts(kind, w.weapon_skill) {
            g.damage = t.grade(
                &format!("melee_damage/{script}"),
                f64::from(w.weapon_damage),
            );
            g.variance = t.grade(&format!("melee_variance/{script}"), w.damage_variance);
            g.offense = t.grade(&format!("melee_offense/{short}"), w.weapon_offense);
            g.defense[0] = defense(0).and_then(|v| t.grade(&format!("melee_defense/{short}"), v));
        }
        g.speed = speed(base, p).and_then(|v| t.grade("speed_pct_faster", v));
        for slot in 1..3 {
            g.defense[slot] = defense(slot).and_then(|v| t.grade("missile_magic_defense", v));
        }
    }
}

/// The End of Retail damage script and offense and defense script of a melee weapon kind with
/// `skill`, as ACE names them.
fn eor_melee_scripts(kind: &str, skill: u32) -> Option<(String, &'static str)> {
    let (name, short) = match kind {
        "Axe" => ("axe", "axe"),
        "Dagger" => ("dagger", "dagger"),
        "DaggerMS" => ("dagger_ms", "dagger"),
        "Mace" => ("mace", "mace"),
        "MaceJitte" => ("mace_jitte", "mace_jitte"),
        "Spear" => ("spear", "spear"),
        "Staff" => ("staff", "staff"),
        "Sword" => ("sword", "sword"),
        "SwordMS" => ("sword_ms", "sword"),
        "Unarmed" => ("unarmed", "unarmed"),
        "TwoHandedAxe" => ("cleaver", "two_handed_axe"),
        "TwoHandedMace" => ("cleaver", "two_handed_mace"),
        "TwoHandedSword" => ("cleaver", "two_handed_sword"),
        "TwoHandedSpear" => ("spear", "two_handed_spear"),
        _ => return None,
    };
    let group = match skill {
        HEAVY_WEAPONS => "heavy",
        LIGHT_WEAPONS | FINESSE_WEAPONS => "light_finesse",
        TWO_HANDED_COMBAT => "two_handed",
        _ => return None,
    };
    Some((format!("{group}_{name}"), short))
}

fn infiltration(t: &Tables, kind: &str, base: &Base, p: &AppraisalView, g: &mut LootGrades) {
    let defense = |slot: usize| p.defense_mods[slot];
    if kind == "caster" || kind == "Caster" {
        g.mana_conversion = p
            .mana_conversion_mod
            .and_then(|m| t.grade("caster_mana_conversion", m));
        g.caster_elemental = p
            .elemental_damage_mod
            .and_then(|m| t.grade("caster_elemental", m));
        g.defense[0] = defense(0).and_then(|v| t.grade("caster_defense", v));
        return;
    }
    let Some(w) = p.weapon else { return };
    if kind.starts_with("bow") || kind.starts_with("crossbow") || kind.starts_with("atlatl") {
        let family = kind.split('_').next().unwrap_or(kind);
        let script = if elemental_launcher(p) {
            format!("{family}_elemental")
        } else {
            format!("{kind}_non_elemental")
        };
        g.damage_mod = t.grade(&format!("missile_damage_mod/{script}"), w.damage_mod);
        g.elemental_bonus = p.elemental_damage_bonus.and_then(|n| {
            t.grade(
                &format!("missile_elemental_bonus/{family}_elemental"),
                f64::from(n),
            )
        });
        g.damage = g.elemental_bonus;
        g.defense[0] = defense(0).and_then(|v| t.grade("missile_defense", v));
    } else {
        let short = kind.trim_end_matches("_ms");
        if base.damage >= 0 {
            g.damage = t.grade(
                &format!("melee_damage_above_base/{kind}"),
                f64::from(w.weapon_damage - base.damage),
            );
        }
        // A weapon whose variance did not roll keeps its own and stays plain.
        if base.variance.is_nan() || (w.damage_variance - base.variance).abs() > 1e-4 {
            g.variance = t.grade(
                &format!("melee_variance_when_rolled/{kind}"),
                w.damage_variance,
            );
        }
        if !base.offense.is_nan() {
            g.offense = t.grade(
                &format!("melee_attack_above_base/{short}"),
                w.weapon_offense - base.offense,
            );
        }
        if !base.defense.is_nan() {
            g.defense[0] = defense(0).and_then(|v| {
                t.grade(
                    &format!("melee_defense_above_base/{short}"),
                    v - base.defense,
                )
            });
        }
        for slot in 1..3 {
            g.defense[slot] = defense(slot).and_then(|v| t.grade("melee_missile_magic_defense", v));
        }
    }
    g.speed = speed(base, p).and_then(|v| t.grade("speed_pct_faster", v));
}

fn launch(t: &Tables, kind: &str, base: &Base, p: &AppraisalView, g: &mut LootGrades) {
    let Some(w) = p.weapon else { return };
    let pct_over = |v: f64, b: f64| (b > 0.0).then(|| (v / b - 1.0) * 100.0);
    match kind {
        "bows" | "crossbows" => {
            if !base.damage_mod.is_nan() {
                g.damage_mod = pct_over(w.damage_mod, base.damage_mod)
                    .and_then(|v| t.grade("bow_damage_mod_bonus_pct", v));
            }
            g.defense[0] =
                defense_pct(base, p).and_then(|v| t.grade("missile_defense_bonus_pct", v));
        }
        "thrown" => {
            if base.damage >= 0 {
                g.damage = t.grade(
                    "thrown_damage_bonus",
                    f64::from(w.weapon_damage - base.damage),
                );
            }
            g.defense[0] =
                defense_pct(base, p).and_then(|v| t.grade("missile_defense_bonus_pct", v));
        }
        _ => {
            if base.damage >= 0 {
                g.damage = t.grade(
                    &format!("melee_damage_bonus/{kind}"),
                    f64::from(w.weapon_damage - base.damage),
                );
            }
            if !base.offense.is_nan() {
                g.offense = t.grade(
                    &format!("melee_attack_bonus_pct/{kind}"),
                    (w.weapon_offense - base.offense) * 100.0,
                );
            }
            g.defense[0] = defense_pct(base, p)
                .and_then(|v| t.grade(&format!("melee_defense_bonus_pct/{kind}"), v));
        }
    }
    g.speed = speed(base, p).and_then(|v| t.grade("speed_pct_faster", v));
}

/// A Launch weapon's rolled melee defense bonus, in percent over its own.
fn defense_pct(base: &Base, p: &AppraisalView) -> Option<f64> {
    let v = p.defense_mods[0]?;
    (!base.defense.is_nan()).then_some((v - base.defense) * 100.0)
}

fn armor(t: &Tables, era: EraId, base: &Base, p: &AppraisalView, g: &mut LootGrades) {
    let Some(al) = p.armor_level.filter(|a| *a > 0) else {
        return;
    };
    if era != EraId::Eor && base.armor_level <= 0 {
        return;
    }
    let loc = p.valid_locations;
    let shield = loc & SHIELD != 0;
    let extremity = loc & (HEAD | HANDS | FEET) != 0 && loc & BODY_ARMOR == 0;
    g.armor_level = match era {
        EraId::Eor => {
            let script = if shield {
                "shield_level"
            } else if extremity {
                "armor_level_extremity"
            } else {
                "armor_level_non_extremity"
            };
            t.grade(&format!("armor_level/{script}"), f64::from(al))
        }
        EraId::Infiltration => {
            let key = if shield {
                "shield_level_above_base"
            } else {
                "armor_level_above_base"
            };
            t.grade(key, f64::from(al - base.armor_level))
        }
        EraId::Launch => {
            let key = if shield {
                "shield_level_pct_above_base"
            } else {
                "armor_level_pct_above_base"
            };
            t.grade(
                key,
                (f64::from(al) / f64::from(base.armor_level) - 1.0) * 100.0,
            )
        }
    };
    if era == EraId::Launch {
        return;
    }
    if let Some(mods) = p.armor_mods {
        for (i, slot) in ELEMENT_SLOTS.into_iter().enumerate() {
            let own = base.vs[i];
            if own.is_nan() {
                continue;
            }
            let bonus = f64::from(mods[slot]) - own;
            if bonus > 0.005 {
                g.armor_mods[slot] = t.grade("armor_vs_element_bonus", bonus).or(Some(1));
            }
        }
    }
}

#[cfg(test)]
#[path = "loot_grade_tests.rs"]
mod tests;
