//! The names the loot editor shows for a profile's numbers: object classes, item properties,
//! materials, skills, armour sets, damage types and wield requirements. Any number not named here
//! is shown and typed as a number. Skill, set and damage type names are the appraisal's own
//! ([`pyreal_presentation::appraisal`]); object classes are the numbers VTank's profiles store,
//! as `pyreal-plugin-host`'s reader names them (the shell's tests hold the two lists together).

use pyreal_presentation::appraisal;

/// Every object class by its number, as loot profiles store them.
pub const CLASSES: [&str; 43] = [
    "Unknown",
    "Melee Weapon",
    "Armor",
    "Clothing",
    "Jewelry",
    "Monster",
    "Food",
    "Money",
    "Misc",
    "Missile Weapon",
    "Container",
    "Gem",
    "Spell Component",
    "Key",
    "Portal",
    "Trade Note",
    "Mana Stone",
    "Plant",
    "Base Cooking",
    "Base Alchemy",
    "Base Fletching",
    "Crafted Cooking",
    "Crafted Alchemy",
    "Crafted Fletching",
    "Player",
    "Vendor",
    "Door",
    "Corpse",
    "Lifestone",
    "Healing Kit",
    "Lockpick",
    "Wand, Staff or Orb",
    "Bundle",
    "Book",
    "Journal",
    "Sign",
    "Housing",
    "Npc",
    "Foci",
    "Salvage",
    "Ust",
    "Services",
    "Scroll",
];

/// The first integer and fraction keys of the figures kept outside the property tables, as the
/// retail client's plugins number them.
pub const INT_EXTRA: i64 = 0x0D00_0000;
pub const FLOAT_EXTRA: i64 = 0x0A00_0000;

/// Whole-number properties a profile names, by key.
pub const LONG_KEYS: [(i64, &str); 34] = [
    (5, "Burden"),
    (19, "Value"),
    (25, "Level"),
    (28, "Armor level"),
    (33, "Bonded"),
    (44, "Damage"),
    (45, "Damage type"),
    (105, "Workmanship"),
    (106, "Spellcraft"),
    (107, "Mana"),
    (108, "Most mana"),
    (109, "Arcane lore difficulty"),
    (114, "Attuned"),
    (131, "Material"),
    (158, "Wield requirement"),
    (159, "Wield skill"),
    (160, "Wield difficulty"),
    (166, "Slayer creature type"),
    (171, "Times tinkered"),
    (179, "Imbued effect"),
    (265, "Armor set"),
    (353, "Weapon type"),
    (370, "Damage rating"),
    (371, "Damage resist rating"),
    (372, "Critical rating"),
    (373, "Critical resist rating"),
    (374, "Critical damage rating"),
    (375, "Critical damage resist rating"),
    (376, "Healing boost rating"),
    (379, "Vitality rating"),
    (INT_EXTRA, "Class (weenie)"),
    (INT_EXTRA + 6, "Stack size"),
    (INT_EXTRA + 26, "Item type"),
    (INT_EXTRA + 34, "Most damage"),
];

/// Fraction properties a profile names, by key.
pub const DOUBLE_KEYS: [(i64, &str); 11] = [
    (29, "Melee defense bonus"),
    (62, "Attack bonus"),
    (63, "Damage bonus"),
    (144, "Mana conversion bonus"),
    (152, "Elemental damage bonus"),
    (FLOAT_EXTRA + 9, "Workmanship"),
    (FLOAT_EXTRA + 11, "Damage variance"),
    (FLOAT_EXTRA + 12, "Attack bonus (weapon)"),
    (FLOAT_EXTRA + 13, "Missile speed"),
    (FLOAT_EXTRA + 14, "Damage modifier"),
    (FLOAT_EXTRA + 8, "Use radius"),
];

/// Text properties a profile names, by key.
pub const STRING_KEYS: [(i64, &str); 4] = [
    (1, "Name"),
    (7, "Inscription"),
    (8, "Inscribed by"),
    (16, "Description"),
];

/// Materials by number.
pub const MATERIALS: [&str; 78] = [
    "None",
    "Ceramic",
    "Porcelain",
    "Cloth",
    "Linen",
    "Satin",
    "Silk",
    "Velvet",
    "Wool",
    "Gem",
    "Agate",
    "Amber",
    "Amethyst",
    "Aquamarine",
    "Azurite",
    "Black Garnet",
    "Black Opal",
    "Bloodstone",
    "Carnelian",
    "Citrine",
    "Diamond",
    "Emerald",
    "Fire Opal",
    "Green Garnet",
    "Green Jade",
    "Hematite",
    "Imperial Topaz",
    "Jet",
    "Lapis Lazuli",
    "Lavender Jade",
    "Malachite",
    "Moonstone",
    "Onyx",
    "Opal",
    "Peridot",
    "Red Garnet",
    "Red Jade",
    "Rose Quartz",
    "Ruby",
    "Sapphire",
    "Smoky Quartz",
    "Sunstone",
    "Tiger Eye",
    "Tourmaline",
    "Turquoise",
    "White Jade",
    "White Quartz",
    "White Sapphire",
    "Yellow Garnet",
    "Yellow Topaz",
    "Zircon",
    "Ivory",
    "Leather",
    "Armoredillo Hide",
    "Gromnie Hide",
    "Reedshark Hide",
    "Metal",
    "Brass",
    "Bronze",
    "Copper",
    "Gold",
    "Iron",
    "Pyreal",
    "Silver",
    "Steel",
    "Stone",
    "Alabaster",
    "Granite",
    "Marble",
    "Obsidian",
    "Sandstone",
    "Serpentine",
    "Wood",
    "Ebony",
    "Mahogany",
    "Oak",
    "Pine",
    "Teak",
];

/// What a weapon's or an armour's wield requirement (key 158) asks.
pub const WIELD_REQUIREMENTS: [(i64, &str); 12] = [
    (1, "Skill"),
    (2, "Base skill"),
    (3, "Attribute"),
    (4, "Base attribute"),
    (5, "Vital"),
    (6, "Base vital"),
    (7, "Level"),
    (8, "Skill trained"),
    (9, "Property"),
    (10, "Flag"),
    (11, "Creature type"),
    (12, "Heritage"),
];

/// The damage types an item's damage type (key 45) holds, each a flag.
pub const DAMAGE_TYPES: [i64; 9] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x400, 0x800];

/// A list a number is chosen from: each choice's number and name.
pub type Choices = Vec<(i64, String)>;

/// The classes, by number.
#[must_use]
pub fn classes() -> Choices {
    CLASSES
        .iter()
        .enumerate()
        .map(|(n, c)| (i64::try_from(n).unwrap_or(0), (*c).to_owned()))
        .collect()
}

/// The skills, by number.
#[must_use]
pub fn skills() -> Choices {
    (1..=54)
        .filter_map(|n| Some((i64::from(n), appraisal::skill_to_string(n)?.to_owned())))
        .collect()
}

/// The armour and jewellery sets, by number.
#[must_use]
pub fn sets() -> Choices {
    (1..=255)
        .filter_map(|n| Some((i64::from(n), appraisal::equipment_set_name(n)?.to_owned())))
        .collect()
}

/// The materials, by number.
#[must_use]
pub fn materials() -> Choices {
    MATERIALS
        .iter()
        .enumerate()
        .skip(1)
        .map(|(n, m)| (i64::try_from(n).unwrap_or(0), (*m).to_owned()))
        .collect()
}

fn listed(table: &[(i64, &str)]) -> Choices {
    table.iter().map(|(k, n)| (*k, (*n).to_owned())).collect()
}

/// The keys of a kind of property.
#[must_use]
pub fn long_keys() -> Choices {
    listed(&LONG_KEYS)
}

#[must_use]
pub fn double_keys() -> Choices {
    listed(&DOUBLE_KEYS)
}

#[must_use]
pub fn string_keys() -> Choices {
    listed(&STRING_KEYS)
}

/// The names a whole-number property's values have, where they are names: a material, a skill,
/// a set, a damage type, a wield requirement.
#[must_use]
pub fn values_of(key: i64) -> Option<Choices> {
    Some(match key {
        131 => materials(),
        159 => skills(),
        265 => sets(),
        158 => listed(&WIELD_REQUIREMENTS),
        45 => DAMAGE_TYPES
            .iter()
            .map(|d| {
                (
                    *d,
                    appraisal::damage_type_to_string(u32::try_from(*d).unwrap_or(0)),
                )
            })
            .collect(),
        _ => return None,
    })
}

/// `n`'s name in `choices`, or the number itself.
#[must_use]
pub fn name_in(choices: &[(i64, String)], n: i64) -> String {
    choices
        .iter()
        .find(|(k, _)| *k == n)
        .map_or_else(|| n.to_string(), |(_, s)| s.clone())
}

/// A whole-number property's name.
#[must_use]
pub fn long_key(k: i64) -> String {
    LONG_KEYS
        .iter()
        .find(|(n, _)| *n == k)
        .map_or_else(|| format!("Property {k}"), |(_, s)| (*s).to_owned())
}

#[must_use]
pub fn double_key(k: i64) -> String {
    DOUBLE_KEYS
        .iter()
        .find(|(n, _)| *n == k)
        .map_or_else(|| format!("Fraction {k}"), |(_, s)| (*s).to_owned())
}

#[must_use]
pub fn string_key(k: i64) -> String {
    STRING_KEYS
        .iter()
        .find(|(n, _)| *n == k)
        .map_or_else(|| format!("Text {k}"), |(_, s)| (*s).to_owned())
}

#[must_use]
pub fn class(n: i64) -> String {
    usize::try_from(n)
        .ok()
        .and_then(|i| CLASSES.get(i))
        .map_or_else(|| format!("Class {n}"), |c| (*c).to_owned())
}

#[must_use]
pub fn skill(n: i64) -> String {
    u32::try_from(n)
        .ok()
        .and_then(appraisal::skill_to_string)
        .map_or_else(|| format!("Skill {n}"), str::to_owned)
}

/// A whole-number property's value as its name, where it has one: "Iron", not 61.
#[must_use]
pub fn value_of(key: i64, v: i64) -> String {
    values_of(key).map_or_else(|| v.to_string(), |c| name_in(&c, v))
}
