//! What a character's inventory file keeps (RynthInventory's `InventoryModel`): one snapshot per
//! character per server, its carried and worn items and the storage it saw open.

use serde::{Deserialize, Serialize};

use pyreal_rules::weenie::item_type as t;

/// The file's format.
pub const FORMAT: u32 = 1;

/// Where an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Equipped,
    #[default]
    Pack,
    Storage,
}

/// One item, as the client had it without asking the server for anything.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ItemRecord {
    pub id: u32,
    pub wcid: u32,
    pub name: String,
    /// The icon and the pictures under and over it; 0 for none.
    pub icon: u32,
    pub underlay: u32,
    pub overlay: u32,
    pub stack: u32,
    /// Its item type flags.
    pub item_type: u32,
    pub place: Place,
    /// Where it is inside the character or the storage, outermost first: "Main pack", "Sack".
    pub path: Vec<String>,
    /// The slots it is worn in; 0 when not worn.
    pub slot: u32,
    pub material: String,
    pub workmanship: Option<f64>,
    pub value: Option<i32>,
    pub burden: Option<i32>,
    pub armor_level: Option<i32>,
    /// Uses left and the most uses, for kits and the like; 0 for none.
    pub uses: u32,
    pub max_uses: u32,
    /// Its gear ratings by property id, known once it was assessed.
    pub ratings: Vec<(u32, i32)>,
    pub spells: Vec<String>,
    /// On DreamWeave, its mods as assessed, each "Precision [88%]: +21.9% critical chance".
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mods: Vec<String>,
    /// The client had its assessment when it was recorded.
    pub identified: bool,
}

/// A recorded mod's name: what stands before its roll or its colon.
#[must_use]
pub fn mod_name(m: &str) -> &str {
    let name = m.split_once(": ").map_or(m, |(name, _)| name);
    name.rsplit_once(" [").map_or(name, |(name, _)| name)
}

/// A container outside the character (house storage, a chest named as storage) as last seen
/// open.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StorageRecord {
    pub id: u32,
    pub name: String,
    /// Where it is, in words: "Storage near 42.1N, 33.6E".
    pub label: String,
    /// When it was seen open, in seconds since 1970.
    pub seen: u64,
    pub items: Vec<ItemRecord>,
}

/// Everything one character owned when it was last recorded, and the storage it opened.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Snapshot {
    pub format: u32,
    /// The world's name, as the server gave it.
    pub server: String,
    /// The server's address, which names the file.
    pub address: String,
    pub account: String,
    pub character: String,
    /// When the carried items were recorded, in seconds since 1970.
    pub scanned: u64,
    pub items: Vec<ItemRecord>,
    pub storage: Vec<StorageRecord>,
}

impl Snapshot {
    /// The server and the character, which the merged view joins on.
    #[must_use]
    pub fn key(&self) -> String {
        key(&self.server, &self.character)
    }

    /// The newest time anything in it was seen.
    #[must_use]
    pub fn newest(&self) -> u64 {
        self.storage
            .iter()
            .map(|s| s.seen)
            .fold(self.scanned, u64::max)
    }

    /// A hash of what it holds, the times left out, so an unchanged record isn't written again.
    #[must_use]
    pub fn content_hash(&self) -> u64 {
        use std::hash::{Hash as _, Hasher as _};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let mut items = self.clone();
        items.scanned = 0;
        for s in &mut items.storage {
            s.seen = 0;
        }
        serde_json::to_string(&items)
            .unwrap_or_default()
            .hash(&mut h);
        h.finish()
    }
}

/// A server and a character name as one key, ignoring case and spacing in the server's name.
#[must_use]
pub fn key(server: &str, character: &str) -> String {
    format!(
        "{}\u{1f}{}",
        server_key(server),
        character.trim().to_lowercase()
    )
}

/// A server's name as a key: its letters and figures in lower case, so "Infinite Leaftide" and
/// "InfiniteLeaftide" are one server.
#[must_use]
pub fn server_key(server: &str) -> String {
    server
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The category filter's groups, in its order, with their names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    Weapon,
    Caster,
    Armor,
    Clothing,
    Jewelry,
    Salvage,
    Components,
    Gem,
    ManaStone,
    Money,
    Key,
    Food,
    Pack,
    Crafting,
    Misc,
}

impl Category {
    pub const ALL: [Self; 15] = [
        Self::Weapon,
        Self::Caster,
        Self::Armor,
        Self::Clothing,
        Self::Jewelry,
        Self::Salvage,
        Self::Components,
        Self::Gem,
        Self::ManaStone,
        Self::Money,
        Self::Key,
        Self::Food,
        Self::Pack,
        Self::Crafting,
        Self::Misc,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Weapon => "Weapons",
            Self::Caster => "Casters",
            Self::Armor => "Armor",
            Self::Clothing => "Clothing",
            Self::Jewelry => "Jewelry",
            Self::Salvage => "Salvage",
            Self::Components => "Spell components",
            Self::Gem => "Gems",
            Self::ManaStone => "Mana Stones",
            Self::Money => "Pyreals and Trade Notes",
            Self::Key => "Keys",
            Self::Food => "Food",
            Self::Pack => "Packs",
            Self::Crafting => "Crafting",
            Self::Misc => "Misc",
        }
    }

    /// The group an item type is in, the most particular flag first.
    #[must_use]
    pub fn of(item_type: u32) -> Self {
        let has = |m: u32| item_type & m != 0;
        if has(t::PROMISSORY_NOTE) {
            Self::Money
        } else if has(t::MANASTONE) {
            Self::ManaStone
        } else if has(t::SPELL_COMPONENTS) {
            Self::Components
        } else if has(t::GEM) {
            Self::Gem
        } else if has(t::KEY) {
            Self::Key
        } else if has(t::TINKERING_MATERIAL) {
            Self::Salvage
        } else if has(t::TINKERING_TOOL
            | t::CRAFT_COOKING_BASE
            | t::CRAFT_ALCHEMY_BASE
            | t::CRAFT_FLETCHING_BASE
            | t::CRAFT_ALCHEMY_INTERMEDIATE
            | t::CRAFT_FLETCHING_INTERMEDIATE)
        {
            Self::Crafting
        } else if has(t::CONTAINER) {
            Self::Pack
        } else if has(t::CASTER) {
            Self::Caster
        } else if has(t::WEAPON) {
            Self::Weapon
        } else if has(t::ARMOR) {
            Self::Armor
        } else if has(t::CLOTHING) {
            Self::Clothing
        } else if has(t::JEWELRY) {
            Self::Jewelry
        } else if has(t::FOOD) {
            Self::Food
        } else if has(t::MONEY) {
            Self::Money
        } else {
            Self::Misc
        }
    }
}

/// The slots' names, by their bit.
const SLOTS: [(u32, &str); 31] = [
    (0x0000_0001, "Head"),
    (0x0000_0002, "Chest (shirt)"),
    (0x0000_0004, "Abdomen (pants)"),
    (0x0000_0008, "Upper arms (shirt)"),
    (0x0000_0010, "Lower arms (shirt)"),
    (0x0000_0020, "Hands"),
    (0x0000_0040, "Upper legs (pants)"),
    (0x0000_0080, "Lower legs (pants)"),
    (0x0000_0100, "Feet"),
    (0x0000_0200, "Chest"),
    (0x0000_0400, "Abdomen"),
    (0x0000_0800, "Upper arms"),
    (0x0000_1000, "Lower arms"),
    (0x0000_2000, "Upper legs"),
    (0x0000_4000, "Lower legs"),
    (0x0000_8000, "Neck"),
    (0x0001_0000, "Left wrist"),
    (0x0002_0000, "Right wrist"),
    (0x0004_0000, "Left ring"),
    (0x0008_0000, "Right ring"),
    (0x0010_0000, "Melee weapon"),
    (0x0020_0000, "Shield"),
    (0x0040_0000, "Missile weapon"),
    (0x0080_0000, "Ammunition"),
    (0x0100_0000, "Held"),
    (0x0200_0000, "Two-handed"),
    (0x0400_0000, "Trinket"),
    (0x0800_0000, "Cloak"),
    (0x1000_0000, "Blue aetheria"),
    (0x2000_0000, "Yellow aetheria"),
    (0x4000_0000, "Red aetheria"),
];

/// "Chest, Upper arms" for a piece worn in two slots; empty for none.
#[must_use]
pub fn slot_names(mask: u32) -> String {
    SLOTS
        .iter()
        .filter(|(bit, _)| mask & bit != 0)
        .map(|(_, n)| *n)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The name shown, searched and totalled: a salvage bag whose name doesn't say its material gets
/// it, as Steel and Iron are different things.
#[must_use]
pub fn shown_name(it: &ItemRecord) -> String {
    if Category::of(it.item_type) != Category::Salvage
        || it.material.is_empty()
        || it.name.to_lowercase().contains(&it.material.to_lowercase())
    {
        return it.name.clone();
    }
    format!("{} ({})", it.name, it.material)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_take_the_most_particular_flag_and_salvage_names_its_material() {
        assert_eq!(Category::of(t::MELEE_WEAPON), Category::Weapon);
        assert_eq!(Category::of(t::CASTER | t::MELEE_WEAPON), Category::Caster);
        assert_eq!(Category::of(t::MONEY | t::PROMISSORY_NOTE), Category::Money);
        assert_eq!(Category::of(0), Category::Misc);
        let bag = ItemRecord {
            name: "Salvage".into(),
            item_type: t::TINKERING_MATERIAL,
            material: "Steel".into(),
            ..ItemRecord::default()
        };
        assert_eq!(shown_name(&bag), "Salvage (Steel)");
        assert_eq!(slot_names(0x0000_0201), "Head, Chest");
        assert_eq!(
            key("Infinite Leaftide", "Bob"),
            key("infiniteleaftide", " bob ")
        );
    }

    #[test]
    fn the_content_hash_leaves_the_times_out() {
        let mut a = Snapshot {
            character: "Bob".into(),
            scanned: 1,
            items: vec![ItemRecord {
                name: "Pyreal".into(),
                stack: 5,
                ..ItemRecord::default()
            }],
            ..Snapshot::default()
        };
        let h = a.content_hash();
        a.scanned = 99;
        assert_eq!(a.content_hash(), h);
        a.items[0].stack = 6;
        assert_ne!(a.content_hash(), h);
    }
}
