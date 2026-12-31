//! The kinds of item a rule can name (the class numbers RynthSort's files use), what each is
//! called, and how an item's kind is told.

/// An item's class number, as RynthSort's files keep it.
pub type Class = u16;

macro_rules! classes {
    ($($name:ident = $n:literal $text:literal),* $(,)?) => {
        $(pub const $name: Class = $n;)*
        const NAMES: &[&str] = &[$($text),*];
    };
}

classes! {
    UNKNOWN = 0 "Unknown", MELEE_WEAPON = 1 "Melee Weapon", ARMOR = 2 "Armor",
    CLOTHING = 3 "Clothing", JEWELRY = 4 "Jewelry", MONSTER = 5 "Monster", FOOD = 6 "Food",
    MONEY = 7 "Money", MISC = 8 "Misc", MISSILE_WEAPON = 9 "Missile Weapon",
    CONTAINER = 10 "Container", GEM = 11 "Gem", SPELL_COMPONENT = 12 "Spell Component",
    KEY = 13 "Key", PORTAL = 14 "Portal", TRADE_NOTE = 15 "Trade Note",
    MANA_STONE = 16 "Mana Stone", PLANT = 17 "Plant", BASE_COOKING = 18 "Base Cooking",
    BASE_ALCHEMY = 19 "Base Alchemy", BASE_FLETCHING = 20 "Base Fletching",
    CRAFTED_COOKING = 21 "Crafted Cooking", CRAFTED_ALCHEMY = 22 "Crafted Alchemy",
    CRAFTED_FLETCHING = 23 "Crafted Fletching", PLAYER = 24 "Player", VENDOR = 25 "Vendor",
    DOOR = 26 "Door", CORPSE = 27 "Corpse", LIFESTONE = 28 "Lifestone",
    HEALING_KIT = 29 "Healing Kit", LOCKPICK = 30 "Lockpick", CASTER = 31 "Wand Staff Orb",
    BUNDLE = 32 "Bundle", BOOK = 33 "Book", JOURNAL = 34 "Journal", SIGN = 35 "Sign",
    HOUSING = 36 "Housing", NPC = 37 "Npc", FOCI = 38 "Foci", SALVAGE = 39 "Salvage",
    UST = 40 "Ust", SERVICES = 41 "Services", SCROLL = 42 "Scroll",
}

/// The kinds the pickers offer, in RynthSort's order.
pub const CHOICES: [Class; 29] = [
    SPELL_COMPONENT,
    SALVAGE,
    GEM,
    MANA_STONE,
    KEY,
    HEALING_KIT,
    LOCKPICK,
    FOOD,
    SCROLL,
    TRADE_NOTE,
    MONEY,
    PLANT,
    BASE_ALCHEMY,
    BASE_COOKING,
    BASE_FLETCHING,
    CRAFTED_ALCHEMY,
    CRAFTED_COOKING,
    CRAFTED_FLETCHING,
    JEWELRY,
    ARMOR,
    CLOTHING,
    MELEE_WEAPON,
    MISSILE_WEAPON,
    CASTER,
    BUNDLE,
    BOOK,
    JOURNAL,
    UST,
    MISC,
];

/// "Spell Component", as a rule says it.
#[must_use]
pub fn label(class: Class) -> String {
    NAMES
        .get(usize::from(class))
        .map_or_else(|| format!("class {class}"), |n| (*n).to_owned())
}

/// "Components", "Gems", "Salvage": a kind as a pack's contents read.
#[must_use]
pub fn plural(class: Class) -> String {
    match class {
        SPELL_COMPONENT => "Components",
        GEM => "Gems",
        MANA_STONE => "Mana Stones",
        KEY => "Keys",
        HEALING_KIT => "Healing Kits",
        LOCKPICK => "Lockpicks",
        SCROLL => "Scrolls",
        TRADE_NOTE => "Trade Notes",
        PLANT => "Plants",
        MELEE_WEAPON => "Melee Weapons",
        MISSILE_WEAPON => "Missile Weapons",
        CASTER => "Casters",
        BOOK => "Books",
        JOURNAL => "Journals",
        _ => return label(class),
    }
    .to_owned()
}

/// "Spell components", "Mana stones": what a chip says.
#[must_use]
pub fn chip(class: Class) -> String {
    if class == SPELL_COMPONENT {
        return "Spell components".to_owned();
    }
    sentence(&plural(class))
}

/// "Mana Stones" as "Mana stones": each word after the first starts small.
fn sentence(text: &str) -> String {
    let mut after_space = false;
    text.chars()
        .map(|c| {
            let small = after_space;
            after_space = c == ' ';
            if small {
                c.to_ascii_lowercase()
            } else {
                c
            }
        })
        .collect()
}

/// A name rule's chip: `named "Opal"`.
#[must_use]
pub fn name_chip(name: &str) -> String {
    format!("named \"{name}\"")
}

/// A kind's color, as `0xRRGGBB`.
#[must_use]
pub const fn color(class: Class) -> u32 {
    match class {
        SPELL_COMPONENT => 0x2F_7FA6,
        SALVAGE => 0x9A_7330,
        GEM => 0x75_50B5,
        KEY => 0xA8_7B30,
        MANA_STONE => 0x2E_95AD,
        HEALING_KIT => 0x3F_8F50,
        LOCKPICK => 0x68_737F,
        FOOD => 0xA4_4A60,
        TRADE_NOTE => 0x8F_8A33,
        MONEY => 0xB1_8F30,
        MELEE_WEAPON | MISSILE_WEAPON | CASTER | BUNDLE => 0x5D_5568,
        SCROLL | BOOK | JOURNAL => 0x85_563F,
        PLANT | BASE_ALCHEMY | BASE_COOKING | BASE_FLETCHING | CRAFTED_ALCHEMY
        | CRAFTED_COOKING | CRAFTED_FLETCHING | UST => 0x6A_7F3A,
        _ => 0x56_606C,
    }
}

mod bits {
    pub const MELEE_WEAPON: u32 = 0x1;
    pub const ARMOR: u32 = 0x2;
    pub const CLOTHING: u32 = 0x4;
    pub const JEWELRY: u32 = 0x8;
    pub const CREATURE: u32 = 0x10;
    pub const FOOD: u32 = 0x20;
    pub const MONEY: u32 = 0x40;
    pub const MISC: u32 = 0x80;
    pub const MISSILE_WEAPON: u32 = 0x100;
    pub const CONTAINER: u32 = 0x200;
    pub const GEM: u32 = 0x800;
    pub const SPELL_COMPONENTS: u32 = 0x1000;
    pub const WRITABLE: u32 = 0x2000;
    pub const KEY: u32 = 0x4000;
    pub const CASTER: u32 = 0x8000;
    pub const PORTAL: u32 = 0x1_0000;
    pub const PROMISSORY_NOTE: u32 = 0x4_0000;
    pub const MANA_STONE: u32 = 0x8_0000;
    pub const SERVICE: u32 = 0x10_0000;
    pub const CRAFT_COOKING_BASE: u32 = 0x40_0000;
    pub const CRAFT_ALCHEMY_BASE: u32 = 0x80_0000;
    pub const CRAFT_FLETCHING_BASE: u32 = 0x200_0000;
    pub const CRAFT_ALCHEMY_INTERMEDIATE: u32 = 0x400_0000;
    pub const CRAFT_FLETCHING_INTERMEDIATE: u32 = 0x800_0000;
    pub const LIFE_STONE: u32 = 0x1000_0000;
    pub const TINKERING_TOOL: u32 = 0x2000_0000;
    pub const TINKERING_MATERIAL: u32 = 0x4000_0000;

    /// The public description's own bits.
    pub const IS_FOOD: u32 = 0x8000;
    pub const IS_HEALER: u32 = 0x1_0000;
    pub const IS_LOCKPICK: u32 = 0x2_0000;
}

/// An item's kind by its item type, its description's bits and its name.
#[must_use]
pub fn classify(item_type: u32, description: u32, name: &str) -> Class {
    if item_type & bits::CREATURE != 0 {
        return MONSTER;
    }
    if description & bits::IS_HEALER != 0 {
        return HEALING_KIT;
    }
    if description & bits::IS_LOCKPICK != 0 {
        return LOCKPICK;
    }
    if item_type == 0 {
        return if description & bits::IS_FOOD != 0 {
            FOOD
        } else {
            UNKNOWN
        };
    }
    let class = by_type(item_type);
    if class == BOOK && super::rules::holds(name, "Scroll") {
        return SCROLL;
    }
    if name
        .get(..7)
        .is_some_and(|n| n.eq_ignore_ascii_case("Foci of"))
    {
        return FOCI;
    }
    if class == MISC && description & bits::IS_FOOD != 0 {
        return FOOD;
    }
    class
}

/// The type bits, most telling first.
fn by_type(item_type: u32) -> Class {
    [
        (bits::PROMISSORY_NOTE, TRADE_NOTE),
        (bits::MANA_STONE, MANA_STONE),
        (bits::SPELL_COMPONENTS, SPELL_COMPONENT),
        (bits::GEM, GEM),
        (bits::KEY, KEY),
        (bits::LIFE_STONE, LIFESTONE),
        (bits::TINKERING_MATERIAL, SALVAGE),
        (bits::TINKERING_TOOL, UST),
        (bits::CRAFT_COOKING_BASE, BASE_COOKING),
        (bits::CRAFT_ALCHEMY_BASE, BASE_ALCHEMY),
        (bits::CRAFT_FLETCHING_BASE, BASE_FLETCHING),
        (bits::CRAFT_ALCHEMY_INTERMEDIATE, CRAFTED_ALCHEMY),
        (bits::CRAFT_FLETCHING_INTERMEDIATE, CRAFTED_FLETCHING),
        (bits::SERVICE, SERVICES),
        (bits::PORTAL, PORTAL),
        (bits::WRITABLE, BOOK),
        (bits::CONTAINER, CONTAINER),
        (bits::CASTER, CASTER),
        (bits::MISSILE_WEAPON, MISSILE_WEAPON),
        (bits::ARMOR, ARMOR),
        (bits::MELEE_WEAPON, MELEE_WEAPON),
        (bits::CLOTHING, CLOTHING),
        (bits::JEWELRY, JEWELRY),
        (bits::FOOD, FOOD),
        (bits::MONEY, MONEY),
        (bits::MISC, MISC),
    ]
    .into_iter()
    .find(|(bit, _)| item_type & bit != 0)
    .map_or(UNKNOWN, |(_, class)| class)
}
