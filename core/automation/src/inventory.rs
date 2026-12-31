//! What the client knows of the character's things, for looting and selling: the items carried
//! and in the open container, the packs and their room, the burden, the corpses and chests near
//! by (each by its object id), the vendors in sight and the open shop. The client reads it once a
//! tick, with each item's mark and its loot profile's verdict.

use std::collections::{BTreeMap, BTreeSet};

use crate::world::Place;

/// A mark the player put on an item (or on one of its class and name).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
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
    /// The deciding rule surely matched: no rule before it might match too.
    pub certain: bool,
    /// A Keep or Keep # rule that matches the item or might: it is never sold.
    pub kept_by: Option<KeptBy>,
    /// The Keep # rules, each by its key, that one unit of the item meets: what the looter
    /// counts it towards.
    pub counts_for: Vec<String>,
    /// The key of the Keep # rule that decided it, its own even where two rules share a name.
    pub count_key: Option<String>,
    /// Keep # per day: the key its pickups are counted under and the window in hours, for a Keep
    /// # rule with one.
    pub per_day: Option<(String, u32)>,
}

/// A Keep or Keep # rule that keeps an item from being sold, and how it matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptBy {
    pub rule: String,
    pub how: KeepMatch,
}

/// How a Keep rule matches an item a Sell rule would sell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeepMatch {
    Matches,
    /// It might: something it asks only an appraisal shows, and the item has none.
    Unappraised,
    /// It might: it asks something this client can't read, such as an item's colours.
    Unreadable,
}

impl Judgement {
    /// `verdict` by the rule `rule`, decided for certain and kept by no rule.
    #[must_use]
    pub fn new(verdict: Verdict, rule: Option<String>) -> Self {
        Self {
            verdict,
            rule,
            certain: true,
            kept_by: None,
            counts_for: Vec::new(),
            count_key: None,
            per_day: None,
        }
    }
}

/// What a Keep # rule's items are counted under: its place in the profile and its name, so rules
/// of one name count apart.
#[must_use]
pub fn keep_key(name: &str, index: usize) -> String {
    format!("{}:{name}", index + 1)
}

/// Why an item is never sold, whatever the profile or its mark says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NeverSell {
    Rare,
    Tinkered,
    Imbued,
    Retained,
    Inscribed,
    TradeNote,
    Money,
}

impl NeverSell {
    /// What the item is, for a line: "a rare", "tinkered".
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::Rare => "a rare",
            Self::Tinkered => "tinkered",
            Self::Imbued => "imbued",
            Self::Retained => "retained",
            Self::Inscribed => "inscribed",
            Self::TradeNote => "a trade note",
            Self::Money => "money",
        }
    }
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
    /// A vendor may buy it (not attuned, not worn, not marked unsellable).
    pub sellable: bool,
    /// Attuned, so it can't be traded or sold.
    pub attuned: bool,
    /// Bonded, so it can't be traded.
    pub bonded: bool,
    /// Its icon's id.
    pub icon: u32,
    /// Appraised: what only an appraisal tells (tinkered, imbued, inscribed) is known.
    pub appraised: bool,
    /// Why it is never sold, if anything says so.
    pub never_sell: Option<NeverSell>,
    /// A scroll of a spell the character does not know and can learn now: the spell.
    pub learn: Option<u32>,
    /// A key (not a lockpick).
    pub key: bool,
    pub lockpick: bool,
    /// A scroll of a spell the character doesn't know, learnable now or not: the spell.
    pub unknown_spell: Option<u32>,
    /// What only the Rynth looter reads.
    pub extra: ItemExtra,
}

/// Facts of an item the Rynth looter reads.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ItemExtra {
    /// A rare: its rare underlay, or its appraisal's rare id.
    pub rare: bool,
    /// Retained, as an appraisal says: the server does not salvage it.
    pub retained: bool,
    /// Its material, 0 for none.
    pub material: u32,
    /// Its workmanship, 0 when it has none.
    pub workmanship: f32,
    /// The mana it holds, as its appraisal says; 0 when none is known.
    pub mana: u32,
    /// It shows the magical effect, as a charged mana stone does.
    pub magic: bool,
    /// Its name is on the Items window's weapons or items lists.
    pub listed: bool,
    /// The equip slots it is worn in, 0 when it is not worn.
    pub slots: u32,
}

/// Something lying in the world, which the Rynth looter may pick up or use.
#[derive(Debug, Clone, PartialEq)]
pub struct GroundObject {
    pub id: u32,
    pub name: String,
    /// Metres from the character.
    pub distance: f32,
    pub place: Option<crate::world::Place>,
    /// It can be carried; otherwise it is only used (a container, a thing fixed in place).
    pub carried: bool,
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
    /// Another corpse: someone else's kill, or one whose killer is not known yet.
    Other,
    /// A chest.
    Chest,
    /// The character's own corpse, which death recovery takes back.
    Mine,
    /// Another player's corpse, never looted.
    Player,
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
    /// A corpse's description has come (its appraisal), so its killer is known when it names one.
    pub described: bool,
    /// The killer its description names ("Killed by X.").
    pub killer: Option<String>,
    /// Its description says it generated a rare.
    pub rare: bool,
    /// A chest its appraisal says is locked.
    pub locked: bool,
    /// A chest locked as the server last said, appraised or not.
    pub locked_now: bool,
    /// Where it lies, for the walk to it.
    pub place: Option<Place>,
    /// The server's use radius for it, metres, when it says one.
    pub use_radius: Option<f32>,
    /// A chest's lock resistance to a lockpick, and the server's chance for the character's
    /// Lockpick skill in percent, as its appraisal says.
    pub resist: Option<u32>,
    pub pick_percent: Option<u32>,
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
    /// The loot profile's salvage combining, when it has a block of it.
    pub combine: Option<crate::loot::Combine>,
    /// The client is ready for an item to be used or moved (no attack swing, no item request
    /// under way). The stance does not matter.
    pub ready: bool,
    /// Another run of item moves is going (Loot All, Tidy, loot sorting).
    pub busy: bool,
    /// What lies in the world near by, nearest first. Only for the Rynth looter.
    pub ground: Vec<GroundObject>,
    /// The spot Camp holds and its Loot Reach, metres: corpses and what lies farther from the
    /// spot are left. Only for the Rynth looter.
    pub leash: Option<(crate::world::Place, f32)>,
    /// The container open on the ground now, whatever it is: a corpse, a chest, a pack.
    pub open: Option<u32>,
    /// A trade window is open.
    pub trading: bool,
    /// Items on the shop's sell list, offered in a trade or waiting on a split: never moved.
    pub held: BTreeSet<u32>,
}

/// The most the server lets a character carry, as a multiple of its capacity.
pub const MOST_BURDEN: u32 = 3;

/// Free slots the looter keeps for weapon swaps, one for each hand: only a rare is looted into
/// them. RynthAi's looter stops with one of its two left, too few to put away two weapons.
pub const LOOT_RESERVE: u32 = 2;

impl Inventory {
    /// Whether something at `place` lies past Camp's Loot Reach.
    #[must_use]
    pub fn past_leash(&self, place: Option<&crate::world::Place>) -> bool {
        self.leash
            .as_ref()
            .zip(place)
            .is_some_and(|((spot, reach), at)| at.across(spot) > *reach)
    }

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

    /// Looting stops for want of room: only the slots kept for weapon swaps are left.
    #[must_use]
    pub fn loot_full(&self) -> bool {
        !self.packs.is_empty() && self.free_slots() <= LOOT_RESERVE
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
                    && !self.held.contains(&c.id)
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
