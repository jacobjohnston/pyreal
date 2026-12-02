//! What the client knows of the character's things, for looting and selling: the items carried
//! and in the open container, the packs and their room, the burden, the corpses and chests near
//! by (each by its object id), the vendors in sight and the open shop. The client reads it once a
//! tick, with each item's mark and its loot profile's verdict.

use std::collections::BTreeMap;

use crate::world::Place;

/// A mark the player put on an item (or on one of its class and name).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mark {
    Keep,
    Junk,
}

/// What a loot profile's rule says to do with an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Verdict {
    Keep,
    /// Keep until the character carries this many of its class.
    KeepUpTo(u32),
    Salvage,
    Sell,
    /// Keep it to read (a scroll) or for one of the player's own actions.
    Read,
    /// No rule takes it, or its rule says not to loot it.
    Leave,
    /// Only an appraisal of it can tell.
    Appraise,
}

impl Verdict {
    /// Whether an item with this verdict is looted.
    #[must_use]
    pub const fn loots(self) -> bool {
        matches!(
            self,
            Self::Keep | Self::KeepUpTo(_) | Self::Salvage | Self::Sell | Self::Read
        )
    }
}

/// The profile's verdict on an item, and the rule that gave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judgement {
    pub verdict: Verdict,
    /// The rule's name, when a rule decided it.
    pub rule: Option<String>,
}

/// A salvage bag's material, workmanship and units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bag {
    pub material: u32,
    pub workmanship: f32,
    pub units: u32,
}

/// One item: carried, or in the open container.
#[derive(Debug, Clone, PartialEq)]
pub struct Thing {
    pub id: u32,
    pub name: String,
    /// Its class (the weenie class id).
    pub class: u32,
    /// The pack or container it is in.
    pub container: u32,
    pub item_type: u32,
    pub stack: u32,
    /// The most one stack holds; 1 for an item that does not stack.
    pub max_stack: u32,
    pub burden: u32,
    pub value: u32,
    /// The player's mark: on this item, or for an item in a container, on a carried item of its
    /// class and name.
    pub mark: Option<Mark>,
    /// The loot profile's verdict; `None` while it is not judged yet.
    pub judged: Option<Judgement>,
    pub bag: Option<Bag>,
    /// A side pack.
    pub pack: bool,
    /// Worn or wielded.
    pub worn: bool,
    /// A vendor may buy it (not attuned, not worn).
    pub sellable: bool,
    /// Attuned, so it can't be traded or sold.
    pub attuned: bool,
    /// Bonded, so it can't be traded.
    pub bonded: bool,
    /// Its icon's id.
    pub icon: u32,
}

impl Thing {
    /// The verdict, when judged.
    #[must_use]
    pub fn verdict(&self) -> Option<Verdict> {
        self.judged.as_ref().map(|j| j.verdict)
    }
}

/// One of the character's packs: the main pack (the character) first, then the side packs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pack {
    pub id: u32,
    /// How many items it holds.
    pub slots: u32,
    /// How many it holds now.
    pub used: u32,
}

impl Pack {
    #[must_use]
    pub const fn free(&self) -> u32 {
        self.slots.saturating_sub(self.used)
    }
}

/// Whose a container is to loot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    /// The corpse of a creature the character killed.
    Own,
    /// The corpse of a creature a fellow killed.
    Fellow,
    /// A chest.
    Chest,
    /// The character's own corpse, which death recovery takes back.
    Mine,
}

/// A corpse or chest near the character.
#[derive(Debug, Clone, PartialEq)]
pub struct Container {
    pub id: u32,
    pub name: String,
    pub source: Source,
    /// Metres away.
    pub distance: f32,
    /// Its contents, known while it is open.
    pub open: bool,
    pub items: Vec<u32>,
}

/// A vendor in sight.
#[derive(Debug, Clone, PartialEq)]
pub struct Vendor {
    pub id: u32,
    pub name: String,
    pub distance: f32,
    pub place: Option<Place>,
}

/// One row of an open shop's wares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ware {
    pub id: u32,
    pub name: String,
    pub price: u32,
}

/// The shop open now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shop {
    pub vendor: u32,
    /// The item types it buys.
    pub buys: u32,
    pub wares: Vec<Ware>,
}

/// What the client knows of the character's things this tick.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Inventory {
    /// Carried items and those in the open container, by id.
    pub items: BTreeMap<u32, Thing>,
    /// The main pack first.
    pub packs: Vec<Pack>,
    pub burden: u32,
    /// The burden the character carries at full speed; the server takes up to three times it.
    pub capacity: u32,
    pub coins: u64,
    /// Corpses and chests near by, nearest first.
    pub containers: Vec<Container>,
    /// Vendors in sight, nearest first.
    pub vendors: Vec<Vendor>,
    pub shop: Option<Shop>,
    /// A salvaging tool in the pack.
    pub salvage_tool: Option<u32>,
    /// The loot profile in use, by its file's name; and why it could not be read.
    pub profile: Option<String>,
    pub profile_error: Option<String>,
    /// The client is ready for an item to be used or moved (no attack swing, no item request
    /// under way). The stance does not matter.
    pub ready: bool,
    /// Another run of item moves is going (Loot All, Tidy, loot sorting).
    pub busy: bool,
}

/// The most the server lets a character carry, as a multiple of its capacity.
pub const MOST_BURDEN: u32 = 3;

impl Inventory {
    /// The main pack's id: the character's.
    #[must_use]
    pub fn me(&self) -> Option<u32> {
        self.packs.first().map(|p| p.id)
    }

    /// Whether `container` is one of the character's packs.
    #[must_use]
    pub fn is_pack(&self, container: u32) -> bool {
        self.packs.iter().any(|p| p.id == container)
    }

    /// The items the character carries in its packs (not worn).
    pub fn carried(&self) -> impl Iterator<Item = &Thing> + '_ {
        self.items
            .values()
            .filter(|t| !t.worn && self.is_pack(t.container))
    }

    /// How many of `class` the character carries, by stack.
    #[must_use]
    pub fn carried_of_class(&self, class: u32) -> u32 {
        self.items
            .values()
            .filter(|t| t.class == class && (t.worn || self.is_pack(t.container)))
            .map(|t| t.stack)
            .sum()
    }

    /// Free slots across every pack.
    #[must_use]
    pub fn free_slots(&self) -> u32 {
        self.packs.iter().map(Pack::free).sum()
    }

    /// No pack has room for another item.
    #[must_use]
    pub fn pack_full(&self) -> bool {
        !self.packs.is_empty() && self.free_slots() == 0
    }

    /// The burden as a share of capacity, in percent.
    #[must_use]
    pub fn burden_percent(&self) -> u32 {
        if self.capacity == 0 {
            return 0;
        }
        u32::try_from(u64::from(self.burden) * 100 / u64::from(self.capacity)).unwrap_or(u32::MAX)
    }

    /// Whether carrying `thing` too would put the character past what the server takes.
    #[must_use]
    pub fn too_heavy(&self, thing: &Thing) -> bool {
        self.capacity > 0
            && u64::from(self.burden) + u64::from(thing.burden)
                > u64::from(self.capacity) * u64::from(MOST_BURDEN)
    }

    /// Where `thing` goes: a carried stack of its class with room for all of it, else the
    /// first pack with a free slot.
    #[must_use]
    pub fn room_for(&self, thing: &Thing) -> Option<Room> {
        if thing.max_stack > 1 {
            if let Some(s) = self.carried().find(|c| {
                c.id != thing.id
                    && c.class == thing.class
                    && c.class != 0
                    && c.name == thing.name
                    && c.stack + thing.stack <= c.max_stack
            }) {
                return Some(Room::Join(s.id));
            }
        }
        self.packs
            .iter()
            .find(|p| p.free() > 0)
            .map(|p| Room::Pack(p.id))
    }
}

/// Where an item goes into the character's packs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Room {
    /// Onto this carried stack.
    Join(u32),
    /// Into this pack.
    Pack(u32),
}
