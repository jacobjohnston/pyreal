//! RynthAi's tinkering calculator, ported from `TinkerMath.cs`, `TinkerCatalog.cs` and
//! `TinkerPlanner.cs`: the retail salvage each bench applies, the chance of each application,
//! and the plan for one item with the bag each step would use. It works out chances and applies
//! nothing.
//!
//! The chance is ACE's `RecipeManager.GetTinkerChance`:
//! `difficulty = floor((mod * 5 + item_work * mod * 2 - bag_work * wk * mod / 5) * attempt)`,
//! with `wk` 2 when the bag is at least as good as the item, then the 0.03 skill curve on the
//! buffed skill plus the luminance Craftsman bonus. An imbue is a third of that, plus 5 percent
//! for Charmed Smith. Where the Community Wiki disagrees with RynthAi, the wiki wins: Black Opal,
//! Fire Opal and Sunstone use Magic Item Tinkering on every bench, and Ivory, Leather, Sandstone
//! and Silk never fail. The servers' own salvage is not here, since each server keeps its own.

use std::collections::{BTreeMap, BTreeSet};

/// The tinkering skills, as the skill table numbers them.
pub const ITEM_TINKERING: u32 = 18;
pub const WEAPON_TINKERING: u32 = 28;
pub const ARMOR_TINKERING: u32 = 29;
pub const MAGIC_ITEM_TINKERING: u32 = 30;
/// The tink slots on an item.
pub const MAX_TINKS: u32 = 10;
/// The material id that stands for the rend matching the item's damage type.
pub const REND: u32 = 0;

/// The difficulty multiplier by how many times the item was already tinkered.
const ATTEMPT: [f64; 10] = [1.0, 1.1, 1.3, 1.6, 2.0, 2.5, 3.0, 3.5, 4.0, 4.5];

/// A tinkering bench, one a tab of the calculator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Bench {
    #[default]
    Armor,
    Melee,
    Missile,
    Caster,
    Jewelry,
    Items,
}

impl Bench {
    pub const ALL: [Self; 6] = [
        Self::Armor,
        Self::Melee,
        Self::Missile,
        Self::Caster,
        Self::Jewelry,
        Self::Items,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Armor => "Armor",
            Self::Melee => "Melee",
            Self::Missile => "Missile",
            Self::Caster => "Caster",
            Self::Jewelry => "Jewelry",
            Self::Items => "Items",
        }
    }

    /// The word `/ra tinker` and the character's file use.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Armor => "armor",
            Self::Melee => "melee",
            Self::Missile => "missile",
            Self::Caster => "caster",
            Self::Jewelry => "jewelry",
            Self::Items => "items",
        }
    }

    #[must_use]
    pub fn from_word(w: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|b| b.word().eq_ignore_ascii_case(w) || b.label().eq_ignore_ascii_case(w))
    }

    /// Whether the bench works on an item of this item type.
    #[must_use]
    pub const fn takes(self, item_type: u32) -> bool {
        const MELEE: u32 = 0x1;
        const ARMOR: u32 = 0x2;
        const CLOTHING: u32 = 0x4;
        const JEWELRY: u32 = 0x8;
        const MISSILE: u32 = 0x100;
        const CASTER: u32 = 0x8000;
        /// Food, money, containers, spell components, promissory notes and salvage.
        const NOT_ITEMS: u32 = 0x20 | 0x40 | 0x200 | 0x1000 | 0x4_0000 | 0x4000_0000;
        match self {
            Self::Armor => item_type & (ARMOR | CLOTHING) != 0,
            Self::Melee => item_type & MELEE != 0,
            Self::Missile => item_type & MISSILE != 0,
            Self::Caster => item_type & CASTER != 0,
            Self::Jewelry => item_type & JEWELRY != 0,
            Self::Items => item_type != 0 && item_type & NOT_ITEMS == 0,
        }
    }

    /// The salvage the bench applies, in the order a plan applies it: imbues first, then the
    /// repeatable tinks, then the one-time changes.
    #[must_use]
    pub const fn salvage(self) -> &'static [Salvage] {
        match self {
            Self::Armor => ARMOR_ROWS,
            Self::Melee => MELEE_ROWS,
            Self::Missile => MISSILE_ROWS,
            Self::Caster => CASTER_ROWS,
            Self::Jewelry => JEWELRY_ROWS,
            Self::Items => ITEM_ROWS,
        }
    }
}

/// How often a salvage can go on one item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Up to the free tink slots.
    Tink,
    /// One imbue an item, of any kind.
    Imbue,
    /// One application.
    Once,
}

/// One salvage a bench applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Salvage {
    /// The material id, or [`REND`].
    pub material: u32,
    pub name: &'static str,
    pub kind: Kind,
    /// What it does, in the wiki's words.
    pub effect: &'static str,
    /// The skill it uses, and none when it needs no skill and never fails.
    pub skill: Option<u32>,
    /// It takes one of the item's tink slots.
    pub slot: bool,
}

const fn imbue(material: u32, name: &'static str, effect: &'static str, skill: u32) -> Salvage {
    Salvage {
        material,
        name,
        kind: Kind::Imbue,
        effect,
        skill: Some(skill),
        slot: true,
    }
}

const fn tink(material: u32, name: &'static str, effect: &'static str, skill: u32) -> Salvage {
    Salvage {
        material,
        name,
        kind: Kind::Tink,
        effect,
        skill: Some(skill),
        slot: true,
    }
}

const fn once(
    material: u32,
    name: &'static str,
    effect: &'static str,
    skill: Option<u32>,
    slot: bool,
) -> Salvage {
    Salvage {
        material,
        name,
        kind: Kind::Once,
        effect,
        skill,
        slot,
    }
}

/// The material ids the rules below use.
pub mod material {
    pub const CERAMIC: u32 = 1;
    pub const PORCELAIN: u32 = 2;
    pub const LINEN: u32 = 4;
    pub const SATIN: u32 = 5;
    pub const SILK: u32 = 6;
    pub const VELVET: u32 = 7;
    pub const WOOL: u32 = 8;
    pub const AGATE: u32 = 10;
    pub const AQUAMARINE: u32 = 13;
    pub const AZURITE: u32 = 14;
    pub const BLACK_GARNET: u32 = 15;
    pub const BLACK_OPAL: u32 = 16;
    pub const BLOODSTONE: u32 = 17;
    pub const CARNELIAN: u32 = 18;
    pub const CITRINE: u32 = 19;
    pub const EMERALD: u32 = 21;
    pub const FIRE_OPAL: u32 = 22;
    pub const GREEN_GARNET: u32 = 23;
    pub const HEMATITE: u32 = 25;
    pub const IMPERIAL_TOPAZ: u32 = 26;
    pub const JET: u32 = 27;
    pub const LAPIS_LAZULI: u32 = 28;
    pub const LAVENDER_JADE: u32 = 29;
    pub const MALACHITE: u32 = 30;
    pub const MOONSTONE: u32 = 31;
    pub const ONYX: u32 = 32;
    pub const OPAL: u32 = 33;
    pub const PERIDOT: u32 = 34;
    pub const RED_GARNET: u32 = 35;
    pub const RED_JADE: u32 = 36;
    pub const ROSE_QUARTZ: u32 = 37;
    pub const SMOKEY_QUARTZ: u32 = 40;
    pub const SUNSTONE: u32 = 41;
    pub const WHITE_SAPPHIRE: u32 = 47;
    pub const YELLOW_TOPAZ: u32 = 49;
    pub const ZIRCON: u32 = 50;
    pub const IVORY: u32 = 51;
    pub const LEATHER: u32 = 52;
    pub const ARMOREDILLO: u32 = 53;
    pub const REEDSHARK: u32 = 55;
    pub const BRASS: u32 = 57;
    pub const BRONZE: u32 = 58;
    pub const COPPER: u32 = 59;
    pub const GOLD: u32 = 60;
    pub const IRON: u32 = 61;
    pub const SILVER: u32 = 63;
    pub const STEEL: u32 = 64;
    pub const ALABASTER: u32 = 66;
    pub const GRANITE: u32 = 67;
    pub const MARBLE: u32 = 68;
    pub const SANDSTONE: u32 = 70;
    pub const EBONY: u32 = 73;
    pub const MAHOGANY: u32 = 74;
    pub const OAK: u32 = 75;
    pub const PINE: u32 = 76;
    pub const TEAK: u32 = 77;
}

use material as m;

const WEAPON_IMBUES: [Salvage; 4] = [
    imbue(
        m::BLACK_OPAL,
        "Black Opal",
        "Critical Strike",
        MAGIC_ITEM_TINKERING,
    ),
    imbue(
        m::FIRE_OPAL,
        "Fire Opal",
        "Crippling Blow",
        MAGIC_ITEM_TINKERING,
    ),
    imbue(
        m::SUNSTONE,
        "Sunstone",
        "Armor Rending",
        MAGIC_ITEM_TINKERING,
    ),
    imbue(
        REND,
        "Rend",
        "Rending matches the weapon's damage type",
        WEAPON_TINKERING,
    ),
];

const ARMOR_ROWS: &[Salvage] = &[
    imbue(m::PERIDOT, "Peridot", "+1 Melee Defense", ARMOR_TINKERING),
    imbue(
        m::YELLOW_TOPAZ,
        "Yellow Topaz",
        "+1 Missile Defense",
        ARMOR_TINKERING,
    ),
    imbue(m::ZIRCON, "Zircon", "+1 Magic Defense", ARMOR_TINKERING),
    tink(m::STEEL, "Steel", "+20 armor level", ARMOR_TINKERING),
    tink(
        m::ALABASTER,
        "Alabaster",
        "+0.2 pierce protection",
        ARMOR_TINKERING,
    ),
    tink(
        m::BRONZE,
        "Bronze",
        "+0.2 slash protection",
        ARMOR_TINKERING,
    ),
    tink(
        m::MARBLE,
        "Marble",
        "+0.2 bludgeon protection",
        ARMOR_TINKERING,
    ),
    tink(
        m::ARMOREDILLO,
        "Armoredillo Hide",
        "+0.4 acid protection",
        ARMOR_TINKERING,
    ),
    tink(
        m::CERAMIC,
        "Ceramic",
        "+0.4 fire protection",
        ARMOR_TINKERING,
    ),
    tink(m::WOOL, "Wool", "+0.4 cold protection", ARMOR_TINKERING),
    tink(
        m::REEDSHARK,
        "Reedshark Hide",
        "+0.4 lightning protection",
        ARMOR_TINKERING,
    ),
    once(
        m::COPPER,
        "Copper",
        "Activation skill changes to Melee Defense",
        Some(ITEM_TINKERING),
        true,
    ),
    once(
        m::SILVER,
        "Silver",
        "Activation skill changes to Missile Defense",
        Some(ITEM_TINKERING),
        true,
    ),
];

const MELEE_ROWS: &[Salvage] = &[
    WEAPON_IMBUES[0],
    WEAPON_IMBUES[1],
    WEAPON_IMBUES[2],
    WEAPON_IMBUES[3],
    tink(m::BRASS, "Brass", "+1% melee defense", WEAPON_TINKERING),
    tink(
        m::GRANITE,
        "Granite",
        "-20% damage variance",
        WEAPON_TINKERING,
    ),
    tink(m::IRON, "Iron", "+1 maximum damage", WEAPON_TINKERING),
    tink(
        m::OAK,
        "Oak",
        "Weapon speed improves by 50",
        WEAPON_TINKERING,
    ),
    tink(m::VELVET, "Velvet", "+1% attack", WEAPON_TINKERING),
];

const MISSILE_ROWS: &[Salvage] = &[
    WEAPON_IMBUES[0],
    WEAPON_IMBUES[1],
    WEAPON_IMBUES[2],
    WEAPON_IMBUES[3],
    tink(m::BRASS, "Brass", "+1% melee defense", WEAPON_TINKERING),
    tink(
        m::OAK,
        "Oak",
        "Weapon speed improves by 50",
        WEAPON_TINKERING,
    ),
    tink(
        m::MAHOGANY,
        "Mahogany",
        "+4% damage modifier",
        WEAPON_TINKERING,
    ),
];

const CASTER_ROWS: &[Salvage] = &[
    WEAPON_IMBUES[0],
    WEAPON_IMBUES[1],
    WEAPON_IMBUES[2],
    imbue(
        REND,
        "Rend",
        "Rending matches the casting weapon's element",
        WEAPON_TINKERING,
    ),
    tink(
        m::GREEN_GARNET,
        "Green Garnet",
        "+1% elemental damage",
        MAGIC_ITEM_TINKERING,
    ),
    tink(m::OPAL, "Opal", "+1% mana conversion", MAGIC_ITEM_TINKERING),
    tink(m::BRASS, "Brass", "+1% melee defense", WEAPON_TINKERING),
];

const JEWELRY_ROWS: &[Salvage] = &[
    imbue(m::AGATE, "Agate", "Minor Focus", MAGIC_ITEM_TINKERING),
    imbue(
        m::AZURITE,
        "Azurite",
        "Wizard's Intellect",
        MAGIC_ITEM_TINKERING,
    ),
    imbue(
        m::BLOODSTONE,
        "Bloodstone",
        "Minor Endurance",
        MAGIC_ITEM_TINKERING,
    ),
    imbue(
        m::CARNELIAN,
        "Carnelian",
        "Minor Strength",
        MAGIC_ITEM_TINKERING,
    ),
    imbue(
        m::CITRINE,
        "Citrine",
        "Minor Stamina Gain",
        MAGIC_ITEM_TINKERING,
    ),
    imbue(
        m::HEMATITE,
        "Hematite",
        "Warrior's Vitality",
        MAGIC_ITEM_TINKERING,
    ),
    imbue(
        m::LAPIS_LAZULI,
        "Lapis Lazuli",
        "Minor Willpower",
        MAGIC_ITEM_TINKERING,
    ),
    imbue(
        m::LAVENDER_JADE,
        "Lavender Jade",
        "Minor Mana Gain",
        MAGIC_ITEM_TINKERING,
    ),
    imbue(
        m::MALACHITE,
        "Malachite",
        "Warrior's Vigor",
        MAGIC_ITEM_TINKERING,
    ),
    imbue(
        m::RED_JADE,
        "Red Jade",
        "Minor Health Gain",
        MAGIC_ITEM_TINKERING,
    ),
    imbue(
        m::ROSE_QUARTZ,
        "Rose Quartz",
        "Minor Quickness",
        MAGIC_ITEM_TINKERING,
    ),
    imbue(
        m::SMOKEY_QUARTZ,
        "Smokey Quartz",
        "Minor Coordination",
        MAGIC_ITEM_TINKERING,
    ),
];

const ITEM_ROWS: &[Salvage] = &[
    tink(m::GOLD, "Gold", "+25% value", ITEM_TINKERING),
    tink(m::PINE, "Pine", "-25% value", ITEM_TINKERING),
    tink(m::LINEN, "Linen", "-25% burden", ITEM_TINKERING),
    tink(
        m::MOONSTONE,
        "Moonstone",
        "+500 maximum mana",
        ITEM_TINKERING,
    ),
    once(
        m::SILK,
        "Silk",
        "Removes the allegiance rank requirement",
        None,
        true,
    ),
    once(
        m::TEAK,
        "Teak",
        "Heritage becomes Aluvian",
        Some(ITEM_TINKERING),
        true,
    ),
    once(
        m::EBONY,
        "Ebony",
        "Heritage becomes Gharu'ndim",
        Some(ITEM_TINKERING),
        true,
    ),
    once(
        m::PORCELAIN,
        "Porcelain",
        "Heritage becomes Sho",
        Some(ITEM_TINKERING),
        true,
    ),
    once(
        m::SATIN,
        "Satin",
        "Heritage becomes Viamontian",
        Some(ITEM_TINKERING),
        true,
    ),
    once(m::IVORY, "Ivory", "Removes Attuned", None, false),
    once(m::LEATHER, "Leather", "Retained", None, false),
    once(m::SANDSTONE, "Sandstone", "Removes Retained", None, false),
];

/// The rend gem for a weapon's damage type or a caster's element: slash and pierce take the
/// slash rend, and none when the type has no rend.
#[must_use]
pub const fn rend_for(damage_type: u32) -> Option<u32> {
    if damage_type & 0x400 != 0 {
        return None;
    }
    match damage_type {
        1 | 3 => Some(m::IMPERIAL_TOPAZ),
        2 => Some(m::BLACK_GARNET),
        4 => Some(m::WHITE_SAPPHIRE),
        8 => Some(m::AQUAMARINE),
        16 => Some(m::RED_GARNET),
        32 => Some(m::EMERALD),
        64 => Some(m::JET),
        _ => None,
    }
}

/// The rend gems' names, for a plan's steps.
#[must_use]
pub const fn rend_name(material: u32) -> &'static str {
    match material {
        m::IMPERIAL_TOPAZ => "Imperial Topaz",
        m::BLACK_GARNET => "Black Garnet",
        m::WHITE_SAPPHIRE => "White Sapphire",
        m::AQUAMARINE => "Aquamarine",
        m::RED_GARNET => "Red Garnet",
        m::EMERALD => "Emerald",
        m::JET => "Jet",
        _ => "Rend",
    }
}

/// ACE's `GetMaterialMod`: how hard the material is to apply.
#[must_use]
pub const fn material_mod(material: u32) -> f64 {
    match material {
        m::GOLD | m::OAK => 10.0,
        m::ALABASTER
        | m::ARMOREDILLO
        | m::BRASS
        | m::BRONZE
        | m::CERAMIC
        | m::GRANITE
        | m::LINEN
        | m::MARBLE
        | m::MOONSTONE
        | m::OPAL
        | m::PINE
        | m::REEDSHARK
        | m::VELVET
        | m::WOOL => 11.0,
        m::EBONY
        | m::GREEN_GARNET
        | m::IRON
        | m::MAHOGANY
        | m::PORCELAIN
        | m::SATIN
        | m::STEEL
        | m::TEAK => 12.0,
        m::BLOODSTONE
        | m::CARNELIAN
        | m::CITRINE
        | m::HEMATITE
        | m::LAVENDER_JADE
        | m::MALACHITE
        | m::RED_JADE
        | m::ROSE_QUARTZ => 25.0,
        _ => 20.0,
    }
}

/// The difficulty of one application, none once the item has all its tinks.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: floored, at least 0.
pub fn difficulty(material: u32, item_work: f64, bag_work: f64, tinks: u32) -> Option<u32> {
    let attempt = *ATTEMPT.get(tinks as usize)?;
    let k = material_mod(material);
    let wk = if bag_work >= item_work { 2.0 } else { 1.0 };
    let d = (k * 5.0 + item_work * k * 2.0 - bag_work * wk * k / 5.0) * attempt;
    Some(d.floor().max(0.0) as u32)
}

/// What raises a character's chances beyond the buffed skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Bonus {
    /// The luminance Craftsman augmentation, added to the skill.
    pub craft: u32,
    /// Charmed Smith augmentations, 5 percent each on an imbue.
    pub imbue: u32,
}

/// A tinkering skill: its buffed value and whether it is trained; `known` false while the
/// skills are not read yet.
pub type Skill = crate::kits::Skill;

/// The chance, 0 to 1, of one application of `s` at `skill` on an item of `item_work` with
/// `tinks` tinks, from a bag of `bag_work`. None when it can't be tried: the skill is not
/// trained or not read yet, or the item has all its tinks.
#[must_use]
#[allow(clippy::too_many_arguments)] // LINT-OK: ACE's own inputs.
pub fn chance(
    s: &Salvage,
    material: u32,
    skill: Skill,
    item_work: f64,
    bag_work: f64,
    tinks: u32,
    bonus: Bonus,
    foolproof: bool,
) -> Option<f64> {
    if s.slot && tinks >= MAX_TINKS {
        return None;
    }
    if foolproof || s.skill.is_none() {
        return Some(1.0);
    }
    if !skill.known || !skill.trained {
        return None;
    }
    let d = difficulty(material, item_work, bag_work, tinks)?;
    let c = crate::heal::skill_chance(skill.buffed + bonus.craft, d, 0.03);
    Some(if s.kind == Kind::Imbue {
        (c / 3.0 + 0.05 * f64::from(bonus.imbue)).min(1.0)
    } else {
        c
    })
}

/// A chance as the server's question shows it, a whole percent.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: 0 to 100.
pub fn percent(chance: f64) -> u32 {
    (chance.clamp(0.0, 1.0) * 100.0).round() as u32
}

/// What the calculator knows of an item.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Item {
    pub id: u32,
    pub name: String,
    pub item_type: u32,
    /// The item's workmanship.
    pub workmanship: f64,
    /// How many times it was tinkered, none until it is assessed.
    pub tinks: Option<u32>,
    /// Whether it is imbued, none until it is assessed.
    pub imbued: Option<bool>,
    /// The weapon's damage type or the caster's element, 0 when not known.
    pub damage_type: u32,
    pub retained: bool,
    pub max_mana: u32,
}

/// A full bag of salvage in the pack.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Bag {
    pub id: u32,
    pub material: u32,
    /// The bag's workmanship, the average of what went in.
    pub workmanship: f64,
    pub foolproof: bool,
}

/// Whether a bag's name says it can't fail.
#[must_use]
pub fn is_foolproof(name: &str) -> bool {
    name.to_ascii_lowercase().contains("foolproof")
}

/// One application in a plan.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub salvage: Salvage,
    /// The material it resolves to (a rend to the item's gem).
    pub material: u32,
    /// The item's tinks before it.
    pub tinks: u32,
    /// The bag it would use, and its workmanship.
    pub bag: Option<(u32, f64)>,
    /// The chance with that bag, none when it can't be tried or no bag is carried.
    pub chance: Option<f64>,
    /// Why it has no chance, empty when it has one.
    pub why: String,
}

impl Step {
    /// The name of what is applied.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        if self.salvage.material == REND {
            rend_name(self.material)
        } else {
            self.salvage.name
        }
    }
}

/// The skill table's name of a tinkering skill.
#[must_use]
pub const fn skill_name(skill: u32) -> &'static str {
    match skill {
        ITEM_TINKERING => "Item Tinkering",
        WEAPON_TINKERING => "Weapon Tinkering",
        ARMOR_TINKERING => "Armor Tinkering",
        MAGIC_ITEM_TINKERING => "Magic Item Tinkering",
        _ => "Tinkering",
    }
}

/// The steps the counts ask for on `item`, in the bench's order: a tink is cut to the free
/// slots, an item takes one imbue, and each step uses its own bag, the one with the best chance
/// (the lowest workmanship on a tie, so better bags are kept). `counts` is how many of each
/// material, by [`Salvage::material`]. A step failing still uses its slot and its bag, so the
/// later steps' chances are the same either way.
#[must_use]
pub fn plan(
    bench: Bench,
    item: &Item,
    counts: &BTreeMap<u32, u32>,
    skill: &dyn Fn(u32) -> Skill,
    bags: &[Bag],
    bonus: Bonus,
) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut tinks = item.tinks.unwrap_or(0);
    let mut imbued = item.imbued.unwrap_or(false);
    let mut used = BTreeSet::new();
    for s in bench.salvage() {
        let mut n = counts.get(&s.material).copied().unwrap_or(0);
        if s.kind != Kind::Tink {
            n = n.min(1);
        }
        if n == 0 {
            continue;
        }
        let material = if s.material == REND {
            match rend_for(item.damage_type) {
                Some(g) => g,
                None => continue,
            }
        } else {
            s.material
        };
        let applies = match s.material {
            m::MOONSTONE => item.max_mana > 0,
            // The wiki's Covenant Armor: "It cannot be tinkered with steel."
            m::STEEL => !item.name.contains("Covenant"),
            m::LEATHER => !item.retained,
            m::SANDSTONE => item.retained,
            _ => true,
        };
        if !applies || (s.kind == Kind::Imbue && imbued) {
            continue;
        }
        if s.kind == Kind::Imbue {
            imbued = true;
        }
        if s.slot {
            n = n.min(MAX_TINKS.saturating_sub(tinks));
        }
        for _ in 0..n {
            let pick = pick_bag(s, material, item, tinks, skill, bags, &used, bonus, None);
            let (bag, c) = match pick {
                Some((b, c)) => {
                    used.insert(b.id);
                    (Some((b.id, b.workmanship)), Some(c))
                }
                None => (None, None),
            };
            let why = if c.is_some() {
                String::new()
            } else {
                no_chance_why(s, skill)
            };
            steps.push(Step {
                salvage: *s,
                material,
                tinks,
                bag,
                chance: c,
                why,
            });
            if s.slot {
                tinks += 1;
            }
        }
    }
    steps
}

/// The bag a step of `s` (resolved to `material`) uses on `item` at `tinks`, and its chance, from
/// the full bags not in `used`. With a `floor` in percent: the lowest workmanship bag that
/// reaches it, so better bags are kept for harder tinks. Without one: the best chance, the lowest
/// workmanship on a tie.
#[must_use]
#[allow(clippy::too_many_arguments)] // LINT-OK: a step's inputs.
pub fn pick_bag<'b>(
    s: &Salvage,
    material: u32,
    item: &Item,
    tinks: u32,
    skill: &dyn Fn(u32) -> Skill,
    bags: &'b [Bag],
    used: &BTreeSet<u32>,
    bonus: Bonus,
    floor: Option<u32>,
) -> Option<(&'b Bag, f64)> {
    let sk = s.skill.map_or_else(Skill::default, skill);
    let fits = bags
        .iter()
        .filter(|b| b.material == material && !used.contains(&b.id))
        .filter_map(|b| {
            chance(
                s,
                material,
                sk,
                item.workmanship,
                b.workmanship,
                tinks,
                bonus,
                b.foolproof,
            )
            .map(|c| (b, c))
        });
    match floor {
        Some(f) => fits
            .filter(|(_, c)| percent(*c) >= f)
            .min_by(|(a, _), (b, _)| a.workmanship.total_cmp(&b.workmanship)),
        None => fits.max_by(|(a, ca), (b, cb)| {
            ca.total_cmp(cb)
                .then_with(|| b.workmanship.total_cmp(&a.workmanship))
        }),
    }
}

/// Why a step of `s` has no chance: its skill, or no bag.
#[must_use]
pub fn no_chance_why(s: &Salvage, skill: &dyn Fn(u32) -> Skill) -> String {
    match s.skill.map(|k| (k, skill(k))) {
        Some((k, sk)) if !sk.known => format!("{} data is unavailable", skill_name(k)),
        Some((k, sk)) if !sk.trained => format!("{} is not trained", skill_name(k)),
        _ => "no full salvage bag is available in your packs".to_owned(),
    }
}

/// The chance every step works, none when one has no chance.
#[must_use]
pub fn all_work(steps: &[Step]) -> Option<f64> {
    steps
        .iter()
        .try_fold(1.0, |acc, s| s.chance.map(|c| acc * c))
}

pub mod runner;

#[cfg(test)]
mod tests;
