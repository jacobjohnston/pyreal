//! Loot profiles: the `.utl` rule files players already have, read and matched natively.
//!
//! The file format and the matching are ported from VTClassic, the MIT-licensed loot plugin for
//! the retail client (Copyright (c) 2009-2010 VirindiPlugins; its notice is in
//! `docs/plugins/THIRD-PARTY.md`).
//!
//! A profile is a list of rules, tried in file order; the first rule all of whose requirements an
//! item meets decides the item's action (keep, salvage, sell, keep up to a count, …). An item no
//! rule matches is not looted. Some requirements read what only an appraisal tells (an item's
//! spells, its workmanship); [`Profile::needs_appraisal`] answers whether an item must be
//! appraised before the profile can decide, so that items it can decide from what every client
//! sees are never appraised.
//!
//! What this client cannot read is never matched: the colour and palette requirements (the client
//! keeps no palettes for items in containers) and the requirements computed from the character's
//! buffs. A rule holding one of them never matches.

use std::collections::HashMap;

use regex_automata::meta;

use crate::automation::files::utl;
use crate::pattern::{HELD, PATTERN_SIZE};
use crate::reads;
use pyreal_automation::KeepMatch;
use pyreal_client_model::World;
use pyreal_primitives::ObjectId;

/// What a matching rule says to do with the item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LootAction {
    NoLoot,
    Keep,
    Salvage,
    Sell,
    Read,
    /// One of the five actions a profile leaves to the player.
    User(u8),
    /// Keep until the character holds this many.
    KeepUpTo(i32),
}

impl LootAction {
    fn from_code(code: i32, data: i32) -> Self {
        match code {
            1 => Self::Keep,
            2 => Self::Salvage,
            3 => Self::Sell,
            4 => Self::Read,
            5..=9 => Self::User(u8::try_from(code - 4).unwrap_or(1)),
            10 => Self::KeepUpTo(data),
            _ => Self::NoLoot,
        }
    }

    /// The action's name for plugins.
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Self::NoLoot => "none".into(),
            Self::Keep => "keep".into(),
            Self::Salvage => "salvage".into(),
            Self::Sell => "sell".into(),
            Self::Read => "read".into(),
            Self::User(n) => format!("user{n}"),
            Self::KeepUpTo(_) => "keep_up_to".into(),
        }
    }
}

/// One requirement of a rule.
#[derive(Debug, Clone)]
enum Req {
    SpellName(Pattern),
    StringValue(Pattern, u32),
    IntLe(i64, u32),
    IntGe(i64, u32),
    FloatLe(f64, u32),
    FloatGe(f64, u32),
    /// Never matches (the retail plugin never implemented it).
    DamagePercent,
    Class(u32),
    SpellCount(i64),
    SpellMatch(Pattern, Option<Pattern>, i64),
    MinDamage(f64),
    IntFlag(i64, u32),
    IntEq(i64, u32),
    IntNe(i64, u32),
    SkillGe(i64, u32),
    PackSlotsGe(i64),
    LevelGe(i64),
    LevelLe(i64),
    BaseSkill(u32, i64, i64),
    /// A rule switched off in the editor.
    Disabled(bool),
    /// VTank's buffed and calculated values (types 2000 to 2008), each with its threshold.
    Buffed(Buffed),
    /// Pyreal's own requirements (types 7000 to 7002), and whether the item must be so.
    Pyreal(PyrealReq, bool),
    /// A DreamWeave item mod read from the Use text (types 7003 and 7004): a mod whose name
    /// matches, with a roll (`by_roll`) or a first number of at least `least`.
    Mod {
        name: Pattern,
        least: f64,
        by_roll: bool,
    },
    /// A requirement this client cannot evaluate: never matches.
    Unsupported,
    /// A colour requirement, which this client can't read: it never matches, except that the
    /// Rynth looter takes a similar-colour one as met, as RynthAi does.
    Colour {
        similar: bool,
    },
}

/// VTank's "Buffed" and "Calc'd" requirements: an item as it will be once wielded, its own
/// cantrips added, and a weapon with its tinks left spent.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Buffed {
    /// 2000: the middle of its buffed damage range.
    MedianDamage(f64),
    /// 2001: a launcher's damage as VTank figures it.
    MissileDamage(f64),
    /// 2003: an integer property with its cantrips.
    Long(f64, u32),
    /// 2005: a fraction property with its cantrips.
    Double(f64, u32),
    /// 2006: damage over time with every tink left on damage.
    TinkedDamage(f64),
    /// 2007: its ratings together.
    TotalRatings(f64),
    /// 2008: whether its tinks reach a melee defense and attack, then a damage over time.
    TinkedTarget(f64, f64, f64),
}

impl Buffed {
    /// The requirement of `ty` from its body's lines; `None` when they don't read.
    fn read(ty: i64, lines: &[&str]) -> Option<Self> {
        let f = |i: usize| lines.get(i)?.trim().parse::<f64>().ok();
        let k = |i: usize| lines.get(i)?.trim().parse::<u32>().ok();
        Some(match ty {
            2000 => Self::MedianDamage(f(0)?),
            2001 => Self::MissileDamage(f(0)?),
            2003 => Self::Long(f(0)?, k(1)?),
            2005 => Self::Double(f(0)?, k(1)?),
            2006 => Self::TinkedDamage(f(0)?),
            2007 => Self::TotalRatings(f(0)?),
            2008 => Self::TinkedTarget(f(0)?, f(1)?, f(2)?),
            _ => return None,
        })
    }
}

/// The weapon's most damage, as VTank's MaxDamage reads it.
const MAX_DAMAGE: u32 = reads::INT_EXTRA + 0x22;
/// A weapon's damage spread, its damage bonus and its attack bonus.
const VARIANCE: u32 = reads::FLOAT_EXTRA + 11;
const ATTACK_BONUS: u32 = reads::FLOAT_EXTRA + 12;
const DAMAGE_MOD: u32 = reads::FLOAT_EXTRA + 14;
/// Cantrips and what each adds: Minor to Legendary Blood Thirst (most damage), Impenetrability
/// (armor), Defender (melee defense), Heart Thirst (attack) and Spirit Thirst (elemental).
const MAX_DAMAGE_CANTRIPS: [(u32, f64); 4] = [(2598, 2.0), (2586, 4.0), (4661, 7.0), (6089, 10.0)];
const ARMOR_CANTRIPS: [(u32, f64); 4] = [(2604, 20.0), (2592, 40.0), (4667, 60.0), (6095, 80.0)];
const DEFENSE_CANTRIPS: [(u32, f64); 5] = [
    (2600, 0.03),
    (3985, 0.04),
    (2588, 0.05),
    (4663, 0.07),
    (6091, 0.09),
];
const ATTACK_CANTRIPS: [(u32, f64); 4] = [(2603, 0.03), (2591, 0.05), (4666, 0.07), (6094, 0.09)];
const ELEMENTAL_CANTRIPS: [(u32, f64); 4] =
    [(3251, 0.01), (3250, 0.03), (4670, 0.05), (6098, 0.07)];
/// Hermetic Link cantrips, which multiply the mana conversion bonus.
const MANA_CONVERSION_CANTRIPS: [(u32, f64); 6] = [
    (3201, 1.05),
    (3199, 1.10),
    (3202, 1.15),
    (3200, 1.20),
    (6086, 1.25),
    (6087, 1.30),
];

/// What the item's own cantrips in `table` add.
fn cantrips(world: &World, item: ObjectId, table: &[(u32, f64)]) -> f64 {
    reads::spells(world, item)
        .into_iter()
        .filter_map(|s| table.iter().find(|(c, _)| *c == s).map(|(_, a)| *a))
        .sum()
}

/// An integer property. A weapon's own come in its appraisal's weapon profile under no number, and
/// are read by the game's as RynthAi reads them.
fn int_of(world: &World, item: ObjectId, key: u32) -> Option<i64> {
    reads::int(world, item, key).or_else(|| {
        let w = world.appraisal.get(item)?.weapon_profile.as_ref()?;
        match key {
            44 => Some(i64::from(w.weapon_damage)),
            45 => Some(i64::from(w.damage_type)),
            48 => Some(i64::from(w.weapon_skill)),
            49 => Some(i64::from(w.weapon_time)),
            _ => None,
        }
    })
}

/// A fraction property, with those of the weapon and armor profiles as [`int_of`] reads them.
fn float_of(world: &World, item: ObjectId, key: u32) -> Option<f64> {
    reads::float(world, item, key).or_else(|| {
        let a = world.appraisal.get(item)?;
        let weapon = a.weapon_profile.as_ref();
        let armor = a.armor_profile.as_ref();
        match key {
            13 => armor.map(|x| f64::from(x.mod_vs_slash)),
            14 => armor.map(|x| f64::from(x.mod_vs_pierce)),
            15 => armor.map(|x| f64::from(x.mod_vs_bludgeon)),
            16 => armor.map(|x| f64::from(x.mod_vs_cold)),
            17 => armor.map(|x| f64::from(x.mod_vs_fire)),
            18 => armor.map(|x| f64::from(x.mod_vs_acid)),
            19 => armor.map(|x| f64::from(x.mod_vs_electric)),
            165 => armor.map(|x| f64::from(x.mod_vs_nether)),
            21 => weapon.map(|x| x.weapon_length),
            22 => weapon.map(|x| x.damage_variance),
            26 => weapon.map(|x| x.max_velocity),
            62 => weapon.map(|x| x.weapon_offense),
            63 => weapon.map(|x| x.damage_mod),
            _ => None,
        }
    })
}

/// An integer property with the item's own cantrips.
#[allow(clippy::cast_precision_loss)]
fn buffed_long(world: &World, item: ObjectId, key: u32) -> f64 {
    let v = int_of(world, item, key).unwrap_or(0) as f64;
    match key {
        MAX_DAMAGE | 44 => v + cantrips(world, item, &MAX_DAMAGE_CANTRIPS),
        28 => v + cantrips(world, item, &ARMOR_CANTRIPS),
        _ => v,
    }
}

/// A fraction property with the item's own cantrips (mana conversion multiplied by them).
fn buffed_double(world: &World, item: ObjectId, key: u32) -> f64 {
    let v = float_of(world, item, key).unwrap_or(0.0);
    match key {
        144 => reads::spells(world, item)
            .into_iter()
            .filter_map(|s| MANA_CONVERSION_CANTRIPS.iter().find(|(c, _)| *c == s))
            .fold(v, |v, (_, m)| v * m),
        29 => v + cantrips(world, item, &DEFENSE_CANTRIPS),
        ATTACK_BONUS | 62 => v + cantrips(world, item, &ATTACK_CANTRIPS),
        152 => v + cantrips(world, item, &ELEMENTAL_CANTRIPS),
        _ => v,
    }
}

/// Damage over time as VTank figures it: a tenth of blows critical at double damage.
fn damage_over_time(max: f64, variance: f64) -> f64 {
    max * ((1.0 - 0.1) * (2.0 - variance) / 2.0 + 0.1 * 2.0)
}

/// Tinks the item can still take: ten less those done, one kept for an imbue it lacks; none
/// without a material.
fn tinks_left(world: &World, item: ObjectId) -> u32 {
    let int = |k: u32| int_of(world, item, k).unwrap_or(0);
    if int(131) == 0 {
        return 0;
    }
    let left = u32::try_from((10 - int(171)).max(0)).unwrap_or(0);
    let imbued = [179, 303, 304, 305, 306].iter().any(|k| int(*k) != 0);
    if imbued {
        left
    } else {
        left.saturating_sub(1)
    }
}

/// `tinks` spent on damage (iron +1, or granite's spread times 0.8, whichever helps more), and
/// the damage over time with Blood Drinker's 24.
fn tinked_damage(mut max: f64, mut variance: f64, tinks: u32) -> f64 {
    for _ in 0..tinks {
        let iron = damage_over_time(max + 1.0 + 24.0, variance);
        let granite = damage_over_time(max + 24.0, variance * 0.8);
        if iron >= granite {
            max += 1.0;
        } else {
            variance *= 0.8;
        }
    }
    damage_over_time(max + 24.0, variance)
}

/// Whether `item` meets the buffed requirement `b`, its values compared in single precision as
/// VTank compares them.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn buffed(b: &Buffed, world: &World, item: ObjectId) -> bool {
    let single = |v: f64| v as f32;
    let variance = || float_of(world, item, VARIANCE).unwrap_or(0.0);
    match *b {
        Buffed::MedianDamage(t) => {
            let max = buffed_long(world, item, MAX_DAMAGE);
            max > 0.0 && (max - variance() * max + max) / 2.0 >= t
        }
        Buffed::MissileDamage(t) => {
            let m = float_of(world, item, DAMAGE_MOD).unwrap_or(0.0);
            let elemental = int_of(world, item, 204).unwrap_or(0) as f64;
            m > 0.0
                && single(
                    buffed_long(world, item, MAX_DAMAGE) + (m - 1.0) * 100.0 / 3.0 + elemental,
                ) >= single(t)
        }
        Buffed::Long(t, k) => buffed_long(world, item, k) >= t,
        Buffed::Double(t, k) => single(buffed_double(world, item, k)) >= single(t),
        Buffed::TinkedDamage(t) => {
            let max = buffed_long(world, item, MAX_DAMAGE);
            max > 0.0
                && single(tinked_damage(max, variance(), tinks_left(world, item))) >= single(t)
        }
        Buffed::TotalRatings(t) => {
            let total: i64 = [370, 371, 372, 373, 374, 375, 376, 379]
                .iter()
                .map(|k| int_of(world, item, *k).unwrap_or(0))
                .sum();
            total as f64 >= t
        }
        Buffed::TinkedTarget(dot, def, atk) => {
            let max = buffed_long(world, item, MAX_DAMAGE);
            if max <= 0.0 {
                return false;
            }
            let mut tinks = tinks_left(world, item);
            let mut reach = |mut v: f64, target: f64| {
                while tinks > 0 && single(v) < single(target) {
                    v += 0.01;
                    tinks -= 1;
                }
                single(v) >= single(target)
            };
            reach(buffed_double(world, item, 29), def)
                && reach(buffed_double(world, item, ATTACK_BONUS), atk)
                && single(tinked_damage(max, variance(), tinks)) >= single(dot)
        }
    }
}

/// Pyreal's own requirements, which no VTank type covers. VTank and RynthAi use no type from
/// 7000 up, and a reader that skips an unknown type by its length reads past them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PyrealReq {
    /// 7000: a scroll of a spell the character doesn't know.
    SpellUnknown,
    /// 7001: a scroll of a spell the character doesn't know and can learn now.
    Learnable,
    /// 7002: a quill, ink or glyph an unknown level VIII spell in a trained school needs.
    ViiiNeeded,
}

impl PyrealReq {
    /// The requirement of type `ty`.
    #[must_use]
    pub const fn of(ty: i64) -> Option<Self> {
        match ty {
            7000 => Some(Self::SpellUnknown),
            7001 => Some(Self::Learnable),
            7002 => Some(Self::ViiiNeeded),
            _ => None,
        }
    }
}

/// Pyreal's requirement types for a DreamWeave item mod: 7003 by its roll, 7004 by its number.
const MOD_ROLL: i64 = 7003;
const MOD_NUMBER: i64 = 7004;
/// The Use text's string property, where DreamWeave writes an item's mods.
const USE_TEXT: u32 = 0x0E;

/// Whether `item` has a DreamWeave mod named as `name` matches, its roll (`by_roll`) or its
/// first number at least `least`.
fn has_mod(world: &World, item: ObjectId, name: &Pattern, least: f64, by_roll: bool) -> bool {
    let text = reads::string(world, item, USE_TEXT).unwrap_or_default();
    pyreal_presentation::item_mods::read(&text)
        .iter()
        .filter(|l| name.is_match(&l.name))
        .any(|l| {
            if by_roll {
                l.is_mod() && l.roll.map_or(0.0, f64::from) >= least
            } else {
                l.compared() && l.value.unwrap_or(0.0) >= least
            }
        })
}

/// What the matcher needs to know about the character.
#[derive(Debug, Clone, Default)]
pub struct Character {
    pub level: i64,
    /// Each skill's current (buffed) and base level, by skill id.
    pub skills: std::collections::BTreeMap<u32, (i64, i64)>,
    /// Free item slots in the main pack.
    pub main_pack_free: i64,
    /// The names of the spells the matcher may be asked about, by spell id (the host fills in the
    /// spells of the item being matched).
    pub spell_names: std::collections::BTreeMap<u32, String>,
    /// The item being matched is a scroll of a spell the character doesn't know.
    pub item_spell_unknown: bool,
    /// ... and can learn now.
    pub item_learnable: bool,
    /// The item is a component an unknown level VIII spell in a trained school needs.
    pub item_viii_needed: bool,
}

/// One rule.
#[derive(Debug, Clone)]
pub struct Rule {
    pub name: String,
    pub action: LootAction,
    reqs: Vec<Req>,
    /// Keep # per day: the window in hours a Keep # rule counts its pickups over, from the
    /// profile's `RynthKeepPerDay` block (RynthAi's `LootPerDay`).
    pub per_day: Option<u32>,
}

impl Rule {
    /// The rule's requirements in plain words, in the order the profile lists them: what an
    /// item (or the character) must be for the rule to decide it.
    #[must_use]
    pub fn conditions(&self) -> Vec<String> {
        self.reqs.iter().filter_map(Req::words).collect()
    }
}

/// A property of an item a loot profile names, by its kind and key, in words.
fn property(kind: &str, key: u32) -> String {
    let named = match (kind, key) {
        ("text", 1) => Some("its name"),
        ("number", 5) => Some("its burden"),
        ("number", 19) => Some("its value"),
        ("number", 25) => Some("its level"),
        ("number", 28) => Some("its armor level"),
        ("number", 44) => Some("its damage"),
        ("number", 105) => Some("its workmanship"),
        ("number", 106) => Some("its spellcraft"),
        ("number", 107) => Some("its mana"),
        ("number", 108) => Some("its most mana"),
        ("number", 109) => Some("its arcane lore difficulty"),
        ("number", 131) => Some("its material"),
        ("number", 158) => Some("its wield requirement"),
        ("number", 159) => Some("its wield skill"),
        ("number", 160) => Some("its wield difficulty"),
        ("fraction", 29) => Some("its melee defense bonus"),
        ("fraction", 62) => Some("its attack bonus"),
        ("fraction", 63) => Some("its damage bonus"),
        _ => None,
    };
    named.map_or_else(|| format!("its {kind} property {key}"), str::to_owned)
}

/// An object class's name in words: `MeleeWeapon` as "melee weapon".
fn class_words(n: u32) -> String {
    let Some(name) = crate::reads::class_name(n) else {
        return format!("class {n}");
    };
    let mut out = String::new();
    for (i, ch) in name.chars().enumerate() {
        if ch.is_ascii_uppercase() && i > 0 {
            out.push(' ');
        }
        out.push(ch.to_ascii_lowercase());
    }
    out
}

impl Req {
    /// The requirement in plain words; nothing for a rule's switch when it is on.
    fn words(&self) -> Option<String> {
        Some(match self {
            Self::SpellName(rx) => format!("a spell whose name matches \"{}\"", rx.as_str()),
            Self::StringValue(rx, k) => {
                format!("{} matches \"{}\"", property("text", *k), rx.as_str())
            }
            Self::IntLe(v, k) => format!("{} at most {v}", property("number", *k)),
            Self::IntGe(v, k) => format!("{} at least {v}", property("number", *k)),
            Self::IntFlag(v, k) => {
                format!("{} has any of the flags {v:#X}", property("number", *k))
            }
            Self::IntEq(v, k) => format!("{} is {v}", property("number", *k)),
            Self::IntNe(v, k) => format!("{} is not {v}", property("number", *k)),
            Self::FloatLe(v, k) => format!("{} at most {v}", property("fraction", *k)),
            Self::FloatGe(v, k) => format!("{} at least {v}", property("fraction", *k)),
            Self::DamagePercent => "a damage share (never matches)".to_owned(),
            Self::Class(c) => format!("its class is {}", class_words(*c)),
            Self::SpellCount(n) => format!("at least {n} spells"),
            Self::SpellMatch(does, not, n) => match not {
                Some(not) => format!(
                    "at least {n} spells matching \"{}\" and not \"{}\"",
                    does.as_str(),
                    not.as_str()
                ),
                None => format!("at least {n} spells matching \"{}\"", does.as_str()),
            },
            Self::MinDamage(v) => format!("its least damage at least {v}"),
            Self::SkillGe(v, k) => format!("the character's skill {k} at least {v}"),
            Self::PackSlotsGe(v) => format!("at least {v} free slots in the pack"),
            Self::LevelGe(v) => format!("the character's level at least {v}"),
            Self::LevelLe(v) => format!("the character's level at most {v}"),
            Self::BaseSkill(s, lo, hi) => {
                format!("the character's base skill {s} from {lo} to {hi}")
            }
            Self::Disabled(true) => "switched off in the profile (never matches)".to_owned(),
            Self::Disabled(false) => return None,
            Self::Unsupported | Self::Colour { .. } => {
                "a color (not read by this client: never matches)".to_owned()
            }
            Self::Pyreal(p, want) => {
                let what = match p {
                    PyrealReq::SpellUnknown => "a scroll of a spell the character doesn't know",
                    PyrealReq::Learnable => {
                        "a scroll of a spell the character doesn't know and can learn now"
                    }
                    PyrealReq::ViiiNeeded => {
                        "a component a level VIII spell the character doesn't know needs"
                    }
                };
                if *want {
                    format!("it is {what}")
                } else {
                    format!("it is not {what}")
                }
            }
            Self::Mod {
                name,
                least,
                by_roll,
            } => format!(
                "a DreamWeave mod matching \"{}\" with a {} of at least {least}",
                name.as_str(),
                if *by_roll { "roll" } else { "number" }
            ),
            Self::Buffed(b) => match b {
                Buffed::MedianDamage(v) => format!("its buffed middle damage at least {v}"),
                Buffed::MissileDamage(v) => format!("its buffed missile damage at least {v}"),
                Buffed::Long(v, k) => {
                    format!("{} with its cantrips at least {v}", property("number", *k))
                }
                Buffed::Double(v, k) => {
                    format!(
                        "{} with its cantrips at least {v}",
                        property("fraction", *k)
                    )
                }
                Buffed::TinkedDamage(v) => format!("its damage with its tinks left at least {v}"),
                Buffed::TotalRatings(v) => format!("its ratings together at least {v}"),
                Buffed::TinkedTarget(d, m, a) => format!(
                    "its tinks left reach melee defense {m} and attack {a}, then damage {d}"
                ),
            },
        })
    }
}

/// A read profile.
#[derive(Debug, Clone)]
pub struct Profile {
    pub rules: Vec<Rule>,
    /// The profile's salvage combining, when it has a block of it.
    pub salvage_combine: Option<SalvageCombine>,
}

/// A whole-number workmanship range, both ends counted: `1-6` is 1 to 6, `10` is 10 alone.
pub type WorkRange = (i64, i64);

/// Which salvage bags of one material may be combined: those whose workmanship falls in one
/// range of the material's own list, else of the profile's default list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SalvageCombine {
    /// The ranges for a material the profile names no ranges of.
    pub default: Vec<WorkRange>,
    /// Each material's own ranges, by material number, in the profile's order.
    pub materials: Vec<(i64, Vec<WorkRange>)>,
}

/// A list of workmanship ranges as a profile writes it (`1-6,7,8,9,10`); a part that is not one
/// is left out.
fn work_ranges(text: &str) -> Vec<WorkRange> {
    text.split(',')
        .filter_map(|part| {
            let part = part.trim();
            let (a, b) = part.split_once('-').unwrap_or((part, part));
            let (a, b): (i64, i64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
            Some((a.min(b), a.max(b)))
        })
        .collect()
}

/// Why a profile did not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(pub String);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "could not read the loot profile: {}", self.0)
    }
}

/// A requirement's pattern and the text it was read from.
#[derive(Debug, Clone)]
struct Pattern {
    rx: meta::Regex,
    text: String,
}

impl Pattern {
    fn is_match(&self, s: &str) -> bool {
        self.rx.is_match(s)
    }

    fn as_str(&self) -> &str {
        &self.text
    }
}

/// The patterns a profile has compiled, each once, and the compiled size it has left.
struct Compiled {
    seen: HashMap<String, Pattern>,
    left: usize,
}

impl Compiled {
    fn new() -> Self {
        Self {
            seen: HashMap::new(),
            left: HELD,
        }
    }

    /// A profile's pattern, ignoring case as VTank does, or, when it is not a valid pattern, the
    /// text itself matched literally.
    /// One past [`PATTERN_SIZE`], or past what the profile has left of [`HELD`], is refused.
    fn pattern(&mut self, s: &str) -> Result<Pattern, ReadError> {
        if let Some(p) = self.seen.get(s) {
            return Ok(p.clone());
        }
        let limit = PATTERN_SIZE.min(self.left);
        let built = match crate::pattern::build(s, true, limit) {
            Err(e) if e.size_limit().is_none() => {
                crate::pattern::build(&regex::escape(s), true, limit)
            }
            r => r,
        };
        let rx = built.map_err(|_| {
            ReadError(if limit < PATTERN_SIZE {
                format!(
                    "the profile's patterns are too large together (over {} MiB compiled)",
                    HELD >> 20
                )
            } else {
                let start: String = s.chars().take(40).collect();
                format!(
                    "the pattern {start:?} is too large (over {} MiB compiled)",
                    PATTERN_SIZE >> 20
                )
            })
        })?;
        self.left = self.left.saturating_sub(rx.memory_usage());
        let p = Pattern {
            rx,
            text: s.to_owned(),
        };
        self.seen.insert(s.to_owned(), p.clone());
        Ok(p)
    }
}

/// The lines of a profile, with byte offsets, for the length-coded requirement bodies.
struct Lines<'a> {
    text: &'a str,
    at: usize,
    compiled: Compiled,
}

impl<'a> Lines<'a> {
    fn line(&mut self) -> Result<&'a str, ReadError> {
        if self.at >= self.text.len() {
            return Err(ReadError("it ends early".into()));
        }
        let rest = &self.text[self.at..];
        let (line, used) = match rest.find('\n') {
            Some(i) => (&rest[..i], i + 1),
            None => (rest, rest.len()),
        };
        self.at += used;
        Ok(line.strip_suffix('\r').unwrap_or(line))
    }

    fn int(&mut self) -> Result<i64, ReadError> {
        let l = self.line()?;
        l.trim()
            .parse()
            .map_err(|_| ReadError(format!("{l:?} is not a whole number")))
    }

    fn float(&mut self) -> Result<f64, ReadError> {
        // Profiles written with a decimal comma read the same.
        Ok(self.line()?.trim().replace(',', ".").parse().unwrap_or(0.0))
    }

    fn key(&mut self) -> Result<u32, ReadError> {
        let v = self.int()?;
        u32::try_from(v).map_err(|_| ReadError(format!("{v} is not a property key")))
    }

    fn regex(&mut self) -> Result<Pattern, ReadError> {
        let line = self.line()?;
        self.compiled.pattern(line)
    }

    fn eof(&self) -> bool {
        self.at >= self.text.len()
    }
}

/// `e`, saying which rule it is in.
fn in_rule(name: &str, e: ReadError) -> ReadError {
    ReadError(format!("rule {name:?}: {}", e.0))
}

/// Whether [`read_req`] reads requirement type `ty`.
fn known(ty: i64) -> bool {
    matches!(ty, 0..=17 | 1000..=1004 | 9999)
}

/// The colour and palette requirements, which name an item's colours.
const COLOURS: [i64; 4] = [14, 15, 16, 17];

fn read_req(ty: i64, l: &mut Lines<'_>) -> Result<Req, ReadError> {
    if COLOURS.contains(&ty) {
        // Their bodies are read and dropped: the client keeps no palettes for these items.
        let lines = match ty {
            14 => 5,
            15 => 6,
            16 => 6,
            _ => 2,
        };
        for _ in 0..lines {
            l.line()?;
        }
        return Ok(Req::Colour { similar: ty != 17 });
    }
    Ok(match ty {
        0 => Req::SpellName(l.regex()?),
        1 => {
            let rx = l.regex()?;
            Req::StringValue(rx, l.key()?)
        }
        2 | 3 | 11 | 12 | 13 => {
            let v = l.int()?;
            let k = l.key()?;
            match ty {
                2 => Req::IntLe(v, k),
                3 => Req::IntGe(v, k),
                11 => Req::IntFlag(v, k),
                12 => Req::IntEq(v, k),
                _ => Req::IntNe(v, k),
            }
        }
        4 | 5 => {
            let v = l.float()?;
            let k = l.key()?;
            if ty == 4 {
                Req::FloatLe(v, k)
            } else {
                Req::FloatGe(v, k)
            }
        }
        6 => {
            l.float()?;
            Req::DamagePercent
        }
        7 => Req::Class(l.key()?),
        8 => Req::SpellCount(l.int()?),
        9 => {
            let does = l.regex()?;
            let not = l.line()?;
            let not = if not.trim().is_empty() {
                None
            } else {
                Some(l.compiled.pattern(not)?)
            };
            Req::SpellMatch(does, not, l.int()?)
        }
        10 => Req::MinDamage(l.float()?),
        1000 => {
            let v = l.int()?;
            Req::SkillGe(v, l.key()?)
        }
        1001 => Req::PackSlotsGe(l.int()?),
        1002 => Req::LevelGe(l.int()?),
        1003 => Req::LevelLe(l.int()?),
        1004 => {
            let skill = l.key()?;
            let min = l.int()?;
            Req::BaseSkill(skill, min, l.int()?)
        }
        9999 => Req::Disabled(l.line()? == "true"),
        other => return Err(ReadError(format!("requirement type {other} has no reader"))),
    })
}

impl Profile {
    /// The character's facts that the rules read (free pack slots, level, skills), as one number
    /// that changes when one of them does.
    #[must_use]
    pub fn character_key(&self, ch: &Character) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for q in self.rules.iter().flat_map(|r| &r.reqs) {
            match q {
                Req::PackSlotsGe(_) => (0u8, ch.main_pack_free).hash(&mut h),
                Req::LevelGe(_) | Req::LevelLe(_) => (1u8, ch.level).hash(&mut h),
                Req::SkillGe(_, s) => (2u8, *s, ch.skills.get(s).map(|v| v.0)).hash(&mut h),
                Req::BaseSkill(s, ..) => (3u8, *s, ch.skills.get(s).map(|v| v.1)).hash(&mut h),
                _ => {}
            }
        }
        h.finish()
    }

    /// Read a profile's text.
    ///
    /// # Errors
    /// The text is not a profile.
    pub fn read(text: &str) -> Result<Self, ReadError> {
        let mut l = Lines {
            text,
            at: 0,
            compiled: Compiled::new(),
        };
        Self::read_lines(&mut l).map_err(|e| {
            // Where it stopped: the line after the last one read.
            let line = text[..l.at.min(text.len())].matches('\n').count() + 1;
            ReadError(format!("{} (line {line})", e.0))
        })
    }

    /// The next rule.
    fn read_rule(l: &mut Lines<'_>, version: i64) -> Result<Rule, ReadError> {
        let name = l.line()?.to_owned();
        if version >= 1 {
            // The rule's custom expression, which matching does not use.
            l.line()?;
        }
        let big = l.line()?;
        let parts: Vec<i64> = big
            .split(';')
            .map(|p| {
                p.trim()
                    .parse()
                    .map_err(|_| ReadError(format!("rule {name:?}: {big:?}")))
            })
            .collect::<Result<_, _>>()?;
        if parts.len() < 2 {
            return Err(ReadError(format!("rule {name:?} has no action")));
        }
        let code = i32::try_from(parts[1]).unwrap_or(0);
        let data = if code == 10 {
            i32::try_from(l.int()?).unwrap_or(i32::MAX)
        } else {
            0
        };
        let mut reqs = Vec::new();
        for &ty in &parts[2..] {
            if version >= 1 {
                // Each requirement's body is preceded by its length. A requirement this
                // reader knows is read line by line, as its own lines say (so a profile whose
                // line ends were changed still reads); one it does not know is skipped by
                // its length and never matches.
                let len = usize::try_from(l.int()?)
                    .map_err(|_| ReadError(format!("rule {name:?}: a negative length")))?;
                if known(ty) {
                    reqs.push(read_req(ty, l).map_err(|e| in_rule(&name, e))?);
                } else {
                    let end = utl::body_end(l.text, l.at, len, version);
                    let mut body = Vec::new();
                    while l.at < end {
                        body.push(l.line()?);
                    }
                    reqs.push(if let Some(p) = PyrealReq::of(ty) {
                        // One line: 1 the item must be so, 0 it must not.
                        Req::Pyreal(p, body.first().is_none_or(|b| b.trim() != "0"))
                    } else if matches!(ty, MOD_ROLL | MOD_NUMBER) {
                        // Two lines: the mod's name as a pattern, then the least roll or number.
                        let pattern = body.first().copied().unwrap_or_default();
                        let least = body.get(1).map(|v| v.trim().replace(',', "."));
                        Req::Mod {
                            name: l.compiled.pattern(pattern).map_err(|e| in_rule(&name, e))?,
                            least: least.and_then(|v| v.parse().ok()).unwrap_or(0.0),
                            by_roll: ty == MOD_ROLL,
                        }
                    } else if (2000..=2008).contains(&ty) {
                        Buffed::read(ty, &body).map_or(Req::Unsupported, Req::Buffed)
                    } else {
                        Req::Unsupported
                    });
                }
            } else {
                reqs.push(read_req(ty, l).map_err(|e| in_rule(&name, e))?);
            }
        }
        Ok(Rule {
            name,
            action: LootAction::from_code(code, data),
            reqs,
            per_day: None,
        })
    }

    fn read_lines(l: &mut Lines<'_>) -> Result<Self, ReadError> {
        let first = l.line()?;
        let (version, count) = if first.trim() == "UTL" {
            let v = l.int()?;
            if v > 1 {
                return Err(ReadError(format!("file version {v} is newer than 1")));
            }
            (v, l.int()?)
        } else {
            (
                0,
                first
                    .trim()
                    .parse::<i64>()
                    .map_err(|_| ReadError("it starts with neither UTL nor a rule count".into()))?,
            )
        };
        let mut rules = Vec::new();
        for _ in 0..count {
            rules.push(Self::read_rule(l, version)?);
        }
        // A count too small loses no rule: what still reads as one is one, as in RynthAi.
        while rules.len() < utl::MAX_RULES && utl::starts_rule(l.text, l.at, version) {
            let at = l.at;
            let Ok(r) = Self::read_rule(l, version) else {
                l.at = at;
                break;
            };
            rules.push(r);
        }
        // Extra blocks follow, each its name, its length and its body: salvage combining and
        // Keep # per day are read, any other is skipped by its length. One that does not read is
        // passed over, the rules kept.
        let mut salvage_combine = None;
        while !l.eof() {
            let name = l.line()?.trim();
            // A line with no length after it is no block's name.
            let at = l.at;
            let Some(len) = l.int().ok().and_then(|n| usize::try_from(n).ok()) else {
                l.at = at;
                continue;
            };
            let end = utl::block_end(l.text, l.at, name, len);
            if name == utl::SALVAGE_BLOCK {
                salvage_combine = Self::read_salvage_combine(l).ok().or(salvage_combine);
            } else if name == utl::PER_DAY_BLOCK {
                let _ = Self::read_per_day(l, &mut rules);
            }
            l.at = end;
        }
        Ok(Self {
            rules,
            salvage_combine,
        })
    }

    /// RynthAi's Keep # per day block's body: its format, then for each rule its index, name and
    /// hours. An entry whose rule is not a Keep # of that name at that index is not applied.
    fn read_per_day(l: &mut Lines<'_>, rules: &mut [Rule]) -> Result<(), ReadError> {
        if l.line()?.trim() != "1" {
            return Err(ReadError("a Keep # per day block of another format".into()));
        }
        let n = l.int()?;
        for _ in 0..n.clamp(0, 100_000) {
            let at = l.int()?;
            let name = l.line()?.to_owned();
            let hours = l.int()?;
            let Some(r) = usize::try_from(at).ok().and_then(|i| rules.get_mut(i)) else {
                continue;
            };
            if matches!(r.action, LootAction::KeepUpTo(_)) && r.name == name {
                let h = pyreal_automation::rynth_loot::per_day::clamp(hours);
                r.per_day = (h > 0).then_some(h);
            }
        }
        Ok(())
    }

    /// A salvage combining block's body: its version, the default ranges, then each material's
    /// number and its ranges.
    fn read_salvage_combine(l: &mut Lines<'_>) -> Result<SalvageCombine, ReadError> {
        let _version = l.int()?;
        let default = work_ranges(l.line()?);
        let count = l.int()?;
        if count > utl::MOST_MATERIALS {
            return Err(ReadError(format!(
                "too many materials to combine ({count})"
            )));
        }
        let mut materials = Vec::new();
        for _ in 0..count.max(0) {
            let material = l.int()?;
            materials.push((material, work_ranges(l.line()?)));
        }
        Ok(SalvageCombine { default, materials })
    }

    /// The first rule `item` meets, or `None`: the item is not looted.
    #[must_use]
    pub fn classify(&self, world: &World, ch: &Character, item: ObjectId) -> Option<&Rule> {
        self.rules
            .iter()
            .find(|r| r.reqs.iter().all(|q| matches(q, world, ch, item)))
    }

    /// Whether the profile keeps `item`, as RynthAi's `IsKeptByLootProfile`: the first rule it meets
    /// is a Keep or a Keep #. "unread" when only an appraisal tells, unless one was `asked` for.
    #[must_use]
    pub fn kept(
        &self,
        world: &World,
        ch: &Character,
        item: ObjectId,
        asked: bool,
    ) -> Option<&'static str> {
        if !asked && self.needs_appraisal(world, ch, item) {
            return Some("unread");
        }
        self.classify(world, ch, item)
            .is_some_and(|r| matches!(r.action, LootAction::Keep | LootAction::KeepUpTo(_)))
            .then_some("kept by the loot profile")
    }

    /// Whether `item` must be appraised before the profile can decide it. An item already
    /// appraised never needs it.
    #[must_use]
    pub fn needs_appraisal(&self, world: &World, ch: &Character, item: ObjectId) -> bool {
        if world.appraisal.get(item).is_some() {
            return false;
        }
        let mut walking: Option<LootAction> = None;
        for r in &self.rules {
            if walking.is_some_and(|a| a != r.action) {
                return true;
            }
            match early(r, world, ch, item) {
                Some(true) => return false,
                Some(false) => {}
                None => walking = Some(r.action),
            }
        }
        walking.is_some()
    }

    /// What the profile does with `item`, by the rule's place: as [`Profile::classify`], or that
    /// an appraisal must come first ([`Profile::needs_appraisal`]).
    #[must_use]
    pub fn decide(&self, world: &World, ch: &Character, item: ObjectId) -> Decided {
        if self.needs_appraisal(world, ch, item) {
            return Decided::Appraise;
        }
        self.rules
            .iter()
            .position(|r| r.reqs.iter().all(|q| matches(q, world, ch, item)))
            .map_or(Decided::Nothing, Decided::Rule)
    }

    /// How each requirement of each rule fares on `item`, in the profile's order: `Some(true)`
    /// met, `Some(false)` not, `None` only an appraisal can tell. A requirement this client can't
    /// read is never met. The loot editor's test shows it.
    #[must_use]
    pub fn check(&self, world: &World, ch: &Character, item: ObjectId) -> Vec<Vec<Option<bool>>> {
        let appraised = world.appraisal.get(item).is_some();
        self.rules
            .iter()
            .map(|r| {
                r.reqs
                    .iter()
                    .map(|q| match q {
                        Req::DamagePercent | Req::Unsupported | Req::Colour { .. } => Some(false),
                        q if appraised => Some(matches(q, world, ch, item)),
                        q => early_req(q, world, ch, item),
                    })
                    .collect()
            })
            .collect()
    }

    /// What the profile says to a sale of `item`: whether the rule that decides it surely
    /// matched, and the first Keep or Keep # rule that matches it or might. A requirement this
    /// client can't read might match, and so does one only an appraisal tells while `item` has
    /// none.
    #[must_use]
    pub fn sale(&self, world: &World, ch: &Character, item: ObjectId) -> Sale<'_> {
        let appraised = world.appraisal.get(item).is_some();
        let mut sale = Sale {
            certain: true,
            kept_by: None,
        };
        let mut decided = false;
        for r in &self.rules {
            let keep = matches!(r.action, LootAction::Keep | LootAction::KeepUpTo(_));
            if decided && (!keep || sale.kept_by.is_some()) {
                continue;
            }
            let Some(how) = for_sale(r, world, ch, item, appraised) else {
                continue;
            };
            if keep && sale.kept_by.is_none() {
                sale.kept_by = Some((r, how));
            }
            if !decided {
                decided = true;
                sale.certain = how == KeepMatch::Matches;
            }
        }
        sale
    }
}

/// What a profile does with one item: see [`Profile::decide`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decided {
    /// Only an appraisal can tell.
    Appraise,
    /// The rule at this place decides it.
    Rule(usize),
    /// No rule matches: it is not looted.
    Nothing,
}

/// A profile's word on selling an item: see [`Profile::sale`].
#[derive(Debug, Clone, Copy)]
pub struct Sale<'a> {
    pub certain: bool,
    /// The first Keep or Keep # rule that matches or might, and how.
    pub kept_by: Option<(&'a Rule, KeepMatch)>,
}

/// A rule's decision on `item` for a sale: `None` it cannot match; it matches, or it might
/// because an appraisal is wanted or because it asks what this client can't read.
fn for_sale(
    r: &Rule,
    world: &World,
    ch: &Character,
    item: ObjectId,
    appraised: bool,
) -> Option<KeepMatch> {
    let (mut unappraised, mut unreadable) = (false, false);
    for q in &r.reqs {
        let d = match q {
            Req::DamagePercent | Req::Unsupported | Req::Colour { .. } => {
                unreadable = true;
                continue;
            }
            q if appraised => Some(matches(q, world, ch, item)),
            q => early_req(q, world, ch, item),
        };
        match d {
            Some(false) => return None,
            None => unappraised = true,
            Some(true) => {}
        }
    }
    Some(if unappraised {
        KeepMatch::Unappraised
    } else if unreadable {
        KeepMatch::Unreadable
    } else {
        KeepMatch::Matches
    })
}

/// Whether `k` is read only from an appraisal.
fn int_needs_appraisal(k: u32) -> bool {
    const X: u32 = reads::INT_EXTRA;
    !matches!(k, 10 | 19 | 91 | 92 | 131)
        && !matches!(
            k.wrapping_sub(X),
            0 | 1
                | 2
                | 4
                | 5
                | 6
                | 7
                | 9
                | 12
                | 13
                | 14
                | 15
                | 16
                | 17
                | 18
                | 20
                | 24
                | 25
                | 26
                | 27
                | 38
                | 41
                | 42
        )
}

fn float_needs_appraisal(k: u32) -> bool {
    let n = k.wrapping_sub(reads::FLOAT_EXTRA);
    !(n == 8 || n == 9)
}

fn magical(world: &World, item: ObjectId) -> bool {
    int_of(world, item, reads::INT_EXTRA + 16).unwrap_or(0) & 1 != 0
}

/// A rule's decision from what is known before an appraisal: `Some(true)` it matches, `Some(false)`
/// it cannot, `None` only an appraisal can tell.
fn early(r: &Rule, world: &World, ch: &Character, item: ObjectId) -> Option<bool> {
    let mut need = false;
    for q in &r.reqs {
        let d = match q {
            Req::DamagePercent | Req::Unsupported | Req::Colour { .. } => Some(false),
            q => early_req(q, world, ch, item),
        };
        match d {
            Some(false) => return Some(false),
            None => need = true,
            Some(true) => {}
        }
    }
    if need {
        None
    } else {
        Some(true)
    }
}

/// One requirement's decision from what is known before an appraisal, as [`early`] takes it.
fn early_req(q: &Req, world: &World, ch: &Character, item: ObjectId) -> Option<bool> {
    match q {
        Req::SpellName(_) | Req::SpellCount(_) | Req::SpellMatch(..) => {
            if magical(world, item) {
                None
            } else {
                Some(false)
            }
        }
        Req::StringValue(_, k) if *k != 1 && *k != 184_549_376 => None,
        Req::IntLe(_, k)
        | Req::IntGe(_, k)
        | Req::IntFlag(_, k)
        | Req::IntEq(_, k)
        | Req::IntNe(_, k)
            if int_needs_appraisal(*k) =>
        {
            None
        }
        Req::FloatLe(_, k) | Req::FloatGe(_, k) if float_needs_appraisal(*k) => None,
        // Every buffed value is the appraisal's, and so is the Use text.
        Req::Buffed(_) | Req::Mod { .. } => None,
        // A scroll's spell and a component's name are in its public description.
        Req::Pyreal(..) => Some(matches(q, world, ch, item)),
        Req::MinDamage(_) => {
            if world
                .weenie(item)
                .is_some_and(|w| reads::class_of(w).0 == 1)
            {
                None
            } else {
                Some(false)
            }
        }
        other => Some(matches(other, world, ch, item)),
    }
}

fn matches(q: &Req, world: &World, ch: &Character, item: ObjectId) -> bool {
    let int = |k: u32| int_of(world, item, k).unwrap_or(0);
    // Floats compare as the retail plugin compared them: in single precision.
    #[allow(clippy::cast_possible_truncation)]
    let single = |v: f64| v as f32;
    let float = |k: u32| float_of(world, item, k).unwrap_or(0.0);
    let spell_names = || -> Vec<String> {
        reads::spells(world, item)
            .into_iter()
            .map(|s| ch.spell_names.get(&s).cloned().unwrap_or_default())
            .collect()
    };
    match q {
        Req::SpellName(rx) => spell_names().iter().any(|n| rx.is_match(n)),
        Req::StringValue(rx, k) => rx.is_match(&reads::string(world, item, *k).unwrap_or_default()),
        Req::IntLe(v, k) => int(*k) <= *v,
        Req::IntGe(v, k) => int(*k) >= *v,
        Req::IntFlag(v, k) => int(*k) & *v > 0,
        Req::IntEq(v, k) => int(*k) == *v,
        Req::IntNe(v, k) => int(*k) != *v,
        Req::FloatLe(v, k) => single(float(*k)) <= single(*v),
        Req::FloatGe(v, k) => single(float(*k)) >= single(*v),
        Req::Class(c) => world
            .weenie(item)
            .is_some_and(|w| reads::class_of(w).0 == *c),
        Req::SpellCount(n) => i64::try_from(reads::spells(world, item).len()).unwrap_or(0) >= *n,
        Req::SpellMatch(does, not, n) => {
            let hits = spell_names()
                .iter()
                .filter(|s| does.is_match(s) && not.as_ref().is_none_or(|x| !x.is_match(s)))
                .count();
            i64::try_from(hits).unwrap_or(0) >= *n
        }
        Req::MinDamage(v) => {
            let max = int(reads::INT_EXTRA + 34);
            #[allow(clippy::cast_precision_loss)]
            let max = max as f64;
            max - float(reads::FLOAT_EXTRA + 11) * max >= *v
        }
        Req::SkillGe(v, s) => ch.skills.get(s).is_some_and(|(buffed, _)| buffed >= v),
        Req::PackSlotsGe(v) => ch.main_pack_free >= *v,
        Req::LevelGe(v) => ch.level >= *v,
        Req::LevelLe(v) => ch.level <= *v,
        Req::BaseSkill(s, lo, hi) => ch
            .skills
            .get(s)
            .is_some_and(|(_, base)| base >= lo && base <= hi),
        Req::Disabled(off) => !off,
        Req::Buffed(b) => buffed(b, world, item),
        Req::Mod {
            name,
            least,
            by_roll,
        } => has_mod(world, item, name, *least, *by_roll),
        Req::Pyreal(p, want) => {
            let is = match p {
                PyrealReq::SpellUnknown => ch.item_spell_unknown,
                PyrealReq::Learnable => ch.item_learnable,
                PyrealReq::ViiiNeeded => ch.item_viii_needed,
            };
            is == *want
        }
        Req::DamagePercent | Req::Unsupported | Req::Colour { .. } => false,
    }
}

mod buy;
mod rynth;
pub use rynth::Why;
pub mod viii;

#[cfg(test)]
mod tests;
