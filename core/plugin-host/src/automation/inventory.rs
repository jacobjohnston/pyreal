//! Auto-Loot's and Auto-Sell's share of the client world: the inventory the engine reads, built
//! from the object model once a tick, with the player's marks, the loot profile's verdict on each
//! item (a few judged a frame, each kept until the item changes), what keeps an item from ever
//! being sold, the corpses of the character's own kills told apart by object id, the chests (never
//! house storage or a dropped pack), and the vendors in sight.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use pyreal_automation::weakness::Weakness;
use pyreal_automation::{
    Bag, Combine, Container, GroundObject, Inventory, ItemExtra, Judgement, Mark, NeverSell, Pack,
    RynthSettings, Shop, Source, Thing, Vendor, Verdict, Ware,
};
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_primitives::{ObjectId, Position};
use pyreal_rules::weenie::{bitfield, item_type};

use crate::loot::{Decided, LootAction, Profile};

/// The most items the loot profile judges in one frame.
pub const JUDGE_PER_FRAME: usize = 8;
/// How long a death waits for its corpse, in seconds.
const KILL_KEPT: f64 = 60.0;
/// How near a creature's last place its corpse must appear, in metres.
const CORPSE_NEAR: f32 = 5.0;
/// How far creatures, corpses and vendors are looked for, in metres.
const LOOK_RANGE: f32 = 80.0;
/// Int property 5, `EncumbranceVal`: the burden carried.
const ENCUMBRANCE_VAL: u32 = 5;
/// Int property 25, the character's level.
const LEVEL: u32 = 25;
/// Int property 114, `Attuned`: an attuned item can't be sold or given.
const ATTUNED: u32 = 114;
/// Int property 33, `Bonded`: 1 is bonded, which can't be traded.
const BONDED: u32 = 33;
/// Int property 230, `AugmentationIncreasedCarryingCapacity`.
const AUG_CARRYING_CAPACITY: u32 = 230;
/// Int property 20, the pyreals carried.
const COIN_VALUE: u32 = 20;
/// "Corpse of ", which a corpse's name begins with.
const CORPSE_OF: &str = "Corpse of ";
/// The bodies a character can have, from the character generation record and the barber.
const PLAYER_BODIES: [u32; 30] = [
    0x0200_0001,
    0x0200_004E,
    0x0200_1907,
    0x0200_196D,
    0x0200_196E,
    0x0200_196F,
    0x0200_1970,
    0x0200_19ED,
    0x0200_1A0C,
    0x0200_1A0E,
    0x0200_1A10,
    0x0200_1A12,
    0x0200_1A14,
    0x0200_1A16,
    0x0200_1A18,
    0x0200_1A1A,
    0x0200_1A20,
    0x0200_1A21,
    0x0200_1A5C,
    0x0200_1A5D,
    0x0200_1A5E,
    0x0200_1A5F,
    0x0200_1A96,
    0x0200_1A9C,
    0x0200_1A9D,
    0x0200_1A9E,
    0x0200_1A9F,
    0x0200_1AA0,
    0x0200_1AA1,
    0x0200_1AA2,
];
/// The public bitfield's door flag.
const BF_DOOR: u32 = 0x0000_1000;
/// Boolean property 3, `Locked`, which a chest's appraisal carries.
const LOCKED: u32 = 3;
/// Int property 38, `ResistLockpick`, and 173, `AppraisalLockpickSuccessPercent`.
const RESIST_LOCKPICK: u32 = 38;
const LOCKPICK_PERCENT: u32 = 173;
/// Int property 17, a rare's number, which its appraisal carries.
const RARE_ID: u32 = 17;
/// The icon underlay of a rare, without the picture table's number.
const RARE_UNDERLAY: u32 = 0x5B0C;
/// Int property 107, `ItemCurMana`, which an item's appraisal carries.
const ITEM_CUR_MANA: u32 = 107;
/// The effect a magical item shows.
const EFFECT_MAGICAL: u32 = 0x0000_0001;
/// The most rules that came close which "why" lists.
const NEAR_LINES: usize = 6;
/// How far off a thing on the ground is looked at, metres.
const GROUND_RANGE: f32 = 80.0;
/// String property 16, the long description, where a corpse names its killer.
const LONG_DESC: u32 = 16;
/// What a corpse's description says when it generated a rare.
const RARE_CORPSE: &str = "generated a rare item";

/// The burden carried and the burden the character carries at full speed.
pub(super) fn burden_of(
    world: &pyreal_client_model::World,
    q: &pyreal_client_model::Qualities,
) -> (u32, u32) {
    let strength = pyreal_rules::attributes::inq_attribute(q, 1, false)
        .map_or(10, |s| i32::try_from(s).unwrap_or(i32::MAX));
    let cap = pyreal_rules::burden::encumbrance_capacity_in(
        strength,
        q.inq_int(AUG_CARRYING_CAPACITY),
        &world.world_rules,
    );
    (
        u32::try_from(q.inq_int(ENCUMBRANCE_VAL).max(0)).unwrap_or(0),
        u32::try_from(cap.max(0)).unwrap_or(0),
    )
}

/// A creature's death the fights' events told, waiting for its corpse.
#[derive(Debug, Clone)]
struct Death {
    name: String,
    place: Option<Position>,
    at: f64,
    /// The character's own kill; false until its kill is told.
    own: bool,
    /// The corpse that took it.
    corpse: Option<ObjectId>,
}

/// What an item's verdict was judged on: it is judged again when any of these change.
/// Its class, stack and appraisal, and how many spells the character knows (a spell learned can
/// change what a scroll or a component is to the profile).
/// What a kept verdict was judged on: the item's class, stack size, appraisal, the count of known
/// spells, its own facts and the character's facts the profile reads.
type Stamp = (u32, u32, u64, usize, (bool, bool, bool), u64);

/// One rule of a loot profile in plain words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleWords {
    pub name: String,
    /// "Keep", "Salvage", "Sell", "Keep up to 5".
    pub action: String,
    pub conditions: Vec<String>,
}

/// What a rule does with an item, as the window says it.
#[must_use]
pub fn action_words(a: LootAction) -> String {
    match a {
        LootAction::NoLoot => "Leave".to_owned(),
        LootAction::Keep => "Keep".to_owned(),
        LootAction::Salvage => "Salvage".to_owned(),
        LootAction::Sell => "Sell".to_owned(),
        LootAction::Read => "Read".to_owned(),
        LootAction::User(n) => format!("Your action {n}"),
        LootAction::KeepUpTo(n) => format!("Keep up to {n}"),
    }
}

/// What the client keeps between frames for Auto-Loot and Auto-Sell.
#[derive(Debug, Default)]
pub struct Looting {
    profile: Option<(String, Profile)>,
    profile_error: Option<String>,
    /// The names on the Items window's weapons and items lists.
    listed: Vec<String>,
    verdicts: HashMap<ObjectId, (Stamp, Judgement)>,
    /// The player's marks by item id, from the interface.
    marks: BTreeMap<u32, Mark>,
    /// Loot Items Marked Keep: a carried item's Keep mark also marks items like it.
    like_kept: bool,
    /// The spot Camp holds and its Loot Reach, metres.
    pub leash: Option<(pyreal_automation::Place, f32)>,
    /// Deaths by the creature's id, each waiting for its corpse.
    deaths: BTreeMap<ObjectId, Death>,
    /// Each corpse's source as its death told it, decided when it is first seen.
    corpses: BTreeMap<ObjectId, Source>,
    /// The pets seen, by name: their owner's name and how near the owner is to the character
    /// (2 itself, 1 a fellow, 0 another), so a pet's kill is its owner's (RynthAi's pet kills).
    pet_owners: BTreeMap<String, (String, u8)>,
    /// Items still to judge at the last build.
    pub backlog: usize,
    /// Items judged at the last build.
    pub judged: usize,
    /// The players seen, by name, whose corpses are not looted.
    players: BTreeSet<String>,
    /// The other creatures seen, by name.
    creatures: BTreeSet<String>,
    /// The weakness tables, which name the world's creatures.
    tables: Option<Rc<RefCell<Weakness>>>,
    /// How long the last build took.
    pub took: std::time::Duration,
    /// Builds since the session began.
    pub builds: u64,
}

impl Looting {
    /// No loot profile, no marks.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The loot profile `name`, read from `text`; a profile that does not read is said on the row.
    pub fn set_profile(&mut self, name: &str, text: Option<&str>) {
        self.verdicts.clear();
        match text.map(Profile::read) {
            Some(Ok(p)) => {
                self.profile = Some((name.to_owned(), p));
                self.profile_error = None;
            }
            Some(Err(e)) => {
                self.profile = None;
                self.profile_error = Some(format!("{name} could not be read: {}.", e.0));
            }
            None => {
                self.profile = None;
                self.profile_error = Some(format!(
                    "{name} was not found in the RynthSuite Loot folder."
                ));
            }
        }
    }

    /// The same profile and marks: for Pickup with macro off, which loots while the looter
    /// itself is off.
    #[must_use]
    pub fn for_pickup(&self) -> Self {
        Self {
            profile: self.profile.clone(),
            profile_error: self.profile_error.clone(),
            marks: self.marks.clone(),
            ..Self::default()
        }
    }

    /// The weakness tables, which tell a creature's corpse from a player's by its name.
    pub fn set_tables(&mut self, tables: Rc<RefCell<Weakness>>) {
        self.tables = Some(tables);
    }

    /// The names on the Items window's weapons and items lists, which are kept.
    pub fn set_listed(&mut self, names: Vec<String>) {
        self.listed = names;
    }

    /// Whether a Keep mark on a carried item takes items like it (Loot Items Marked Keep).
    pub fn set_like_kept(&mut self, on: bool) {
        self.like_kept = on;
    }

    /// The profile's salvage combining, as Auto-Loot takes it.
    #[must_use]
    pub fn combine(&self) -> Option<Combine> {
        let sc = self.profile.as_ref()?.1.salvage_combine.as_ref()?;
        let ranges = |v: &[(i64, i64)]| -> Vec<(u32, u32)> {
            v.iter()
                .filter_map(|(a, b)| Some((u32::try_from(*a).ok()?, u32::try_from(*b).ok()?)))
                .collect()
        };
        Some(Combine {
            default: ranges(&sc.default),
            materials: sc
                .materials
                .iter()
                .filter_map(|(m, r)| Some((u32::try_from(*m).ok()?, ranges(r))))
                .collect(),
        })
    }

    /// The loot profile in use, by its file's name.
    #[must_use]
    pub fn profile_name(&self) -> Option<&str> {
        self.profile.as_ref().map(|(n, _)| n.as_str())
    }

    /// Why the loot profile did not read.
    pub(super) fn profile_trouble(&self) -> Option<&str> {
        self.profile_error.as_deref()
    }

    /// Which of `items` the loot profile's first matching rule gives `action`.
    ///
    /// # Errors
    /// There is no profile to say, and why.
    pub(super) fn marked(
        &mut self,
        frame: &HookFrame<'_>,
        items: &[u32],
        action: LootAction,
    ) -> Result<BTreeSet<u32>, String> {
        let matcher = self.matcher(frame);
        let Some((_, profile)) = &self.profile else {
            return Err(match &self.profile_error {
                Some(why) => format!("The loot profile {}", why.trim_end_matches('.')),
                None => "No loot profile is picked".to_owned(),
            });
        };
        Ok(items
            .iter()
            .filter(|id| {
                let item = ObjectId(**id);
                let ch = matcher.of(frame, item);
                profile
                    .classify(frame.world, &ch, item)
                    .is_some_and(|r| r.action == action)
            })
            .copied()
            .collect())
    }

    /// No loot profile: only the Keep marks are looted.
    pub fn clear_profile(&mut self) {
        self.verdicts.clear();
        self.profile = None;
        self.profile_error = None;
    }

    /// The profile's rules in plain words, in its order: each one's name, what it does and
    /// what an item must be for it.
    #[must_use]
    pub fn rules(&self) -> Vec<RuleWords> {
        self.profile.as_ref().map_or_else(Vec::new, |(_, p)| {
            p.rules
                .iter()
                .map(|r| RuleWords {
                    name: r.name.clone(),
                    action: action_words(r.action),
                    conditions: r.conditions(),
                })
                .collect()
        })
    }

    /// The player's Keep and Junk marks, by item id.
    pub fn set_marks(&mut self, marks: BTreeMap<u32, Mark>) {
        self.marks = marks;
    }

    /// The inventory now, judging at most [`JUDGE_PER_FRAME`] items not judged before.
    #[allow(clippy::too_many_lines)]
    pub fn build(&mut self, frame: &HookFrame<'_>) -> Inventory {
        let started = std::time::Instant::now();
        let inv = self.build_inner(frame);
        self.took = started.elapsed();
        self.builds += 1;
        inv
    }

    #[allow(clippy::too_many_lines)]
    fn build_inner(&mut self, frame: &HookFrame<'_>) -> Inventory {
        let world = frame.world;
        let view = frame.view;
        let now = frame.local_time;
        let mut inv = Inventory {
            profile: self.profile.as_ref().map(|(n, _)| n.clone()),
            profile_error: self.profile_error.clone(),
            combine: self.combine(),
            ready: world.ready_for_inventory_request().is_ok(),
            busy: world.item_run.is_some() || world.loot_all.is_some(),
            leash: self.leash,
            ..Inventory::default()
        };
        let Some(me) = world.player else {
            return inv;
        };
        // Packs: the main pack, then the side packs.
        let mut packs = vec![me];
        packs.extend(view.contained_containers(me).iter().copied());
        for p in &packs {
            let slots = view
                .items_capacity(*p)
                .or_else(|| {
                    world
                        .weenie(*p)
                        .and_then(|w| w.pwd.items_capacity)
                        .map(i32::from)
                })
                .unwrap_or(if *p == me { 102 } else { 24 });
            let used = view.container_contents(*p).len();
            inv.packs.push(Pack {
                id: p.0,
                slots: u32::try_from(slots.max(0)).unwrap_or(0),
                used: u32::try_from(used).unwrap_or(u32::MAX),
            });
        }
        if let Some(q) = world.player_qualities() {
            (inv.burden, inv.capacity) = burden_of(world, q);
            inv.coins = u64::try_from(q.inq_int(COIN_VALUE).max(0)).unwrap_or(0);
        }
        let by_kind = self.kind_marks(world, self.like_kept);
        let ch = self.matcher_character(frame);
        let viii = Self::viii_needs(frame);
        let known = world
            .player_qualities()
            .and_then(|q| q.spell_book.as_ref())
            .map_or(0, std::collections::BTreeMap::len);
        let ch_key = self
            .profile
            .as_ref()
            .map_or(0, |(_, p)| p.character_key(&ch));
        let mut budget = JUDGE_PER_FRAME;
        let mut backlog = 0;
        let mut judged = 0;
        // The open container's items first: looting waits on them.
        // The client takes one as open when it asks: it is once the server lists what it holds.
        let open = world
            .ground_object
            .filter(|c| world.inventory(*c).is_some());
        let mut ids: Vec<(ObjectId, bool)> = Vec::new();
        if let Some(contents) = open.and_then(|c| world.inventory(c)) {
            ids.extend(
                contents
                    .items
                    .iter()
                    .chain(&contents.containers)
                    .map(|i| (*i, false)),
            );
        }
        for p in &packs {
            ids.extend(view.container_contents(*p).iter().map(|i| (*i, false)));
        }
        for p in packs.iter().skip(1) {
            ids.push((*p, true));
        }
        for (i, _) in view.equipment(me) {
            ids.push((*i, false));
        }
        // The looter also judges what lies on the ground.
        inv.ground = ground(frame, me);
        ids.extend(
            inv.ground
                .iter()
                .filter(|g| g.carried)
                .map(|g| (ObjectId(g.id), false)),
        );
        for (id, is_pack) in ids {
            let Some(w) = world.weenie(id) else { continue };
            let worn = w.pwd.wielder_id == Some(me);
            let container = if worn {
                me.0
            } else {
                w.pwd.container_id.map_or(0, |c| c.0)
            };
            let stack = u32::from(w.pwd.stack_size.unwrap_or(1)).max(1);
            let mark = self.marks.get(&id.0).copied().or_else(|| {
                (Some(ObjectId(container)) == open)
                    .then(|| by_kind.get(&(w.pwd.wcid, w.pwd.name.clone())).copied())
                    .flatten()
            });
            let unknown_spell = pyreal_client_model::inventory::scrolls::scroll_spell(&w.pwd)
                .filter(|s| world.knows_spell(*s) == Some(false));
            let learn = learn_of(frame, &w.pwd);
            let viii_need = viii.get(w.pwd.name.as_str()).copied();
            let facts = ItemFacts {
                unknown_spell: unknown_spell.is_some(),
                learnable: learn.is_some(),
                viii_needed: viii_need.is_some_and(|n| n > 0),
            };
            let stamp: Stamp = (
                w.pwd.wcid,
                stack,
                world.appraisal.delivery(id),
                known,
                (facts.unknown_spell, facts.learnable, facts.viii_needed),
                ch_key,
            );
            let judgement = match self.verdicts.get(&id) {
                Some((s, j)) if *s == stamp => Some(j.clone()),
                _ if is_pack || worn => Some(Judgement::new(Verdict::Leave, None)),
                _ if budget == 0 => {
                    backlog += 1;
                    None
                }
                _ => {
                    budget -= 1;
                    judged += 1;
                    let j = self.judge(frame, &ch, id, facts);
                    self.verdicts.insert(id, (stamp, j.clone()));
                    Some(j)
                }
            };
            let bag = (w.pwd.obj_type & item_type::TINKERING_MATERIAL != 0).then(|| Bag {
                material: w.pwd.material_type.unwrap_or(0),
                workmanship: w.pwd.workmanship.unwrap_or(0.0),
                units: u32::from(w.pwd.structure.unwrap_or(0)),
            });
            let attuned = crate::reads::int(world, id, ATTUNED).unwrap_or(0) != 0;
            let safety = view.sell_safety(id);
            inv.items.insert(
                id.0,
                Thing {
                    id: id.0,
                    name: w.pwd.name.clone(),
                    class: w.pwd.wcid,
                    container,
                    item_type: w.pwd.obj_type,
                    stack,
                    max_stack: u32::from(w.pwd.max_stack_size.unwrap_or(1)).max(1),
                    burden: u32::from(w.pwd.burden.unwrap_or(0)),
                    value: w.pwd.value.unwrap_or(0),
                    mark,
                    judged: judgement,
                    bag,
                    pack: is_pack,
                    worn,
                    sellable: !attuned && !worn && !safety.unsellable,
                    attuned,
                    bonded: crate::reads::int(world, id, BONDED).unwrap_or(0) == 1,
                    icon: w.pwd.icon_id,
                    appraised: safety.appraised,
                    never_sell: never_sell(&safety, w.pwd.obj_type),
                    learn,
                    unknown_spell,
                    key: w.pwd.obj_type & item_type::KEY != 0
                        && w.pwd.bitfield & bitfield::LOCKPICK == 0,
                    lockpick: w.pwd.bitfield & bitfield::LOCKPICK != 0,
                    extra: ItemExtra {
                        listed: self
                            .listed
                            .iter()
                            .any(|n| n.trim().eq_ignore_ascii_case(&w.pwd.name)),
                        rare: safety.rare
                            || w.pwd
                                .icon_underlay_id
                                .is_some_and(|u| u & 0x00FF_FFFF == RARE_UNDERLAY)
                            || crate::reads::int(world, id, RARE_ID).is_some_and(|n| n > 0),
                        retained: safety.retained,
                        material: w.pwd.material_type.unwrap_or(0),
                        workmanship: w.pwd.workmanship.unwrap_or(0.0),
                        mana: crate::reads::int(world, id, ITEM_CUR_MANA)
                            .and_then(|m| u32::try_from(m).ok())
                            .unwrap_or(0),
                        magic: w.pwd.effects.is_some_and(|e| e & EFFECT_MAGICAL != 0),
                        slots: w.pwd.location.filter(|_| worn).unwrap_or(0),
                    },
                },
            );
            // The tool must be carried: one lying in an open corpse or chest is no use.
            if w.pwd.obj_type & item_type::TINKERING_TOOL != 0
                && inv.is_pack(container)
                && inv.salvage_tool.is_none()
            {
                inv.salvage_tool = Some(id.0);
            }
        }
        self.verdicts.retain(|id, _| inv.items.contains_key(&id.0));
        // What the player has on the sell list, in a trade or splitting stays where it is.
        inv.open = open.map(|c| c.0);
        inv.trading = world.trade.open;
        inv.held = inv
            .items
            .keys()
            .copied()
            .filter(|id| world.trade_offered(ObjectId(*id)))
            .chain(world.shop.sell_list.iter().map(|(id, _)| id.0))
            .chain(world.shop.pending_sell_split.map(|p| p.placeholder.0))
            .chain(world.trade.pending_split.map(|p| p.source.0))
            .collect();
        self.backlog = backlog;
        self.judged = judged;
        self.look_around(frame, &mut inv, open, now);
        if let (Some(vendor), true) = (world.shop.vendor_id, world.shop.is_open()) {
            let sell = world.shop.profile.sell_price;
            inv.shop = Some(Shop {
                vendor: vendor.0,
                buys: world.shop.profile.item_types,
                wares: world
                    .shop
                    .stock
                    .iter()
                    .map(|p| {
                        let unit =
                            f64::from(pyreal_client_model::vendor::unit_value(&p.pwd).max(0));
                        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                        let price = (unit * f64::from(sell)).round().max(0.0) as u32;
                        Ware {
                            id: p.iid.0,
                            name: p.pwd.name.clone(),
                            price,
                        }
                    })
                    .collect(),
            });
        }
        inv
    }

    /// The corpses and chests near by, and the vendors in sight. A corpse whose description has
    /// come is the kill of the one its "Killed by X." line names; before that, one that appears
    /// where a creature the fights' events told dead lay is that death's, the character's own
    /// kill or another's. One of the character's own name, killed by another, is its own, and
    /// another player's is told by [`Self::players_corpse`] whoever killed it.
    fn look_around(
        &mut self,
        frame: &HookFrame<'_>,
        inv: &mut Inventory,
        open: Option<ObjectId>,
        now: f64,
    ) {
        let world = frame.world;
        let Some(me) = world.player else { return };
        let Some(here) = frame.places.player() else {
            return;
        };
        let fellows = frame.view.fellowship();
        let fellowship = fellows.is_some();
        let my_name = world.weenie(me).map(|w| bare_name(&w.pwd.name).to_owned());
        let mine = my_name.as_ref().map(|n| format!("{CORPSE_OF}{n}"));
        let is_fellow = |name: &str| {
            fellows
                .as_ref()
                .is_some_and(|f| f.members.iter().any(|m| bare_name(&m.name) == name))
        };
        // Every name is noted first, so a corpse beside the one it names is told at once.
        for (id, w) in world.tables.weenies.iter() {
            if id == me || w.pwd.obj_type & item_type::CREATURE == 0 {
                continue;
            }
            let seen = if w.is_player() {
                &mut self.players
            } else {
                &mut self.creatures
            };
            let name = bare_name(&w.pwd.name);
            if !seen.contains(name) {
                seen.insert(name.to_owned());
            }
        }
        let mut containers = Vec::new();
        let mut vendors = Vec::new();
        for (id, w) in world.tables.weenies.iter() {
            if id == me || w.pwd.container_id.is_some() || w.pwd.wielder_id.is_some() {
                continue;
            }
            if let Some(owner) = w.pwd.pet_owner.filter(|o| o.0 != 0) {
                let owner_name = world
                    .weenie(owner)
                    .map(|o| bare_name(&o.pwd.name).to_owned());
                if let Some(owner_name) = owner_name {
                    let rank = if owner == me {
                        2
                    } else {
                        u8::from(is_fellow(&owner_name))
                    };
                    let pet = bare_name(&w.pwd.name).to_owned();
                    // A stranger's pet of the same name never takes a nearer owner's place.
                    if self.pet_owners.get(&pet).is_none_or(|(_, r)| *r <= rank) {
                        self.pet_owners.insert(pet, (owner_name, rank));
                    }
                }
            }
            let Some(at) = frame.places.object(id) else {
                continue;
            };
            let metres = pyreal_primitives::position::distance(&here, &at);
            if metres > LOOK_RANGE {
                continue;
            }
            let bits = w.pwd.bitfield;
            let ty = w.pwd.obj_type;
            if bits & bitfield::CORPSE != 0 {
                let body = world.tables.physics.get(id).map_or(0, |p| p.setup_id);
                let of = w.pwd.name.strip_prefix(CORPSE_OF).map(bare_name);
                let players = of.is_some_and(|n| {
                    Some(n) != my_name.as_deref() && (is_fellow(n) || self.players_corpse(n, body))
                });
                let described = world.appraisal.get(id).is_some();
                let desc = crate::reads::string(world, id, LONG_DESC).unwrap_or_default();
                let killer = killer_of(&desc);
                let owner = killer.as_deref().and_then(|k| {
                    pet_kill_owner(k, my_name.as_deref(), &is_fellow, &self.pet_owners)
                });
                let credited = owner.as_deref().or(killer.as_deref());
                let by_me = credited.is_some() && credited == my_name.as_deref();
                let by_fellow = credited.is_some_and(is_fellow);
                let guess = *self.corpses.entry(id).or_insert_with(|| {
                    Self::source_of(&mut self.deaths, id, &w.pwd.name, &at, fellowship)
                });
                let source = if mine.as_deref() == Some(w.pwd.name.as_str()) && !by_me {
                    Source::Mine
                } else if players {
                    Source::Player
                } else if killer.is_some() {
                    if by_me {
                        Source::Own
                    } else if by_fellow {
                        Source::Fellow
                    } else {
                        Source::Other
                    }
                } else {
                    guess
                };
                containers.push(Container {
                    id: id.0,
                    name: w.pwd.name.clone(),
                    source,
                    distance: metres,
                    open: open == Some(id),
                    items: world
                        .inventory(id)
                        .map(|i| i.items.iter().chain(&i.containers).map(|x| x.0).collect())
                        .unwrap_or_default(),
                    described,
                    killer,
                    rare: desc.contains(RARE_CORPSE),
                    locked: false,
                    locked_now: false,
                    place: Some(place_of(&at)),
                    use_radius: w.pwd.use_radius,
                    resist: None,
                    pick_percent: None,
                });
            } else if bits & bitfield::VENDOR != 0 {
                vendors.push(Vendor {
                    id: id.0,
                    name: w.pwd.name.clone(),
                    distance: metres,
                    place: Some(place_of(&at)),
                });
            } else if ty & item_type::CONTAINER != 0 && is_chest(w) {
                containers.push(Container {
                    id: id.0,
                    name: w.pwd.name.clone(),
                    source: Source::Chest,
                    distance: metres,
                    open: open == Some(id),
                    items: world
                        .inventory(id)
                        .map(|i| i.items.iter().chain(&i.containers).map(|x| x.0).collect())
                        .unwrap_or_default(),
                    described: world.appraisal.get(id).is_some(),
                    killer: None,
                    rare: false,
                    locked: crate::reads::boolean(world, id, LOCKED) == Some(true),
                    // An unlock and a re-lock reach the flag at once, and never the appraisal.
                    locked_now: bits & bitfield::OPENABLE == 0,
                    place: Some(place_of(&at)),
                    use_radius: w.pwd.use_radius,
                    resist: crate::reads::int(world, id, RESIST_LOCKPICK)
                        .and_then(|v| u32::try_from(v).ok()),
                    pick_percent: crate::reads::int(world, id, LOCKPICK_PERCENT)
                        .and_then(|v| u32::try_from(v).ok()),
                });
            }
        }
        self.deaths
            .retain(|_, d| now - d.at < KILL_KEPT && now >= d.at);
        self.corpses.retain(|id, _| world.weenie(*id).is_some());
        containers.sort_by(|a, b| a.distance.total_cmp(&b.distance).then(a.id.cmp(&b.id)));
        vendors.sort_by(|a, b| a.distance.total_cmp(&b.distance).then(a.id.cmp(&b.id)));
        inv.containers = containers;
        inv.vendors = vendors;
    }

    /// Whether the corpse of `name`, not the character, is a player's. The server does not say, so
    /// it goes by a player of the name seen, else by a player's body with the name of no creature
    /// seen or in the weakness tables.
    fn players_corpse(&self, name: &str, body: u32) -> bool {
        if self.players.contains(name) {
            return true;
        }
        let creature = || {
            self.creatures.contains(name)
                || self
                    .tables
                    .as_ref()
                    .is_some_and(|t| t.borrow().has_creature(name) == Some(true))
        };
        PLAYER_BODIES.contains(&body) && !creature()
    }

    /// Whose corpse named `name` at `at` is: the death of a creature of its name that lay
    /// nearest it, within a few metres, the character's own kill or, in a fellowship, a
    /// fellow's; each death claims one corpse. Any other is [`Source::Other`].
    fn source_of(
        deaths: &mut BTreeMap<ObjectId, Death>,
        corpse: ObjectId,
        name: &str,
        at: &Position,
        fellowship: bool,
    ) -> Source {
        Self::death_of(deaths, corpse, name, at, fellowship).unwrap_or(Source::Other)
    }

    fn death_of(
        deaths: &mut BTreeMap<ObjectId, Death>,
        corpse: ObjectId,
        name: &str,
        at: &Position,
        fellowship: bool,
    ) -> Option<Source> {
        let of = name.strip_prefix(CORPSE_OF)?;
        let (id, own) = deaths
            .iter()
            .filter(|(_, d)| d.name == of && d.corpse.is_none())
            .filter_map(|(id, d)| {
                let m = pyreal_primitives::position::distance(d.place.as_ref()?, at);
                (m <= CORPSE_NEAR).then_some((*id, d.own, m))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)))
            .map(|(id, own, _)| (id, own))?;
        if let Some(d) = deaths.get_mut(&id) {
            d.corpse = Some(corpse);
        }
        if own {
            Some(Source::Own)
        } else {
            fellowship.then_some(Source::Fellow)
        }
    }

    /// The fights' deaths, each with where its creature lay, to match its corpse: a death is
    /// noted when its health goes to nothing, before its corpse, and the kill told later makes it
    /// the character's own, its corpse too if one took it already.
    pub fn note_kills(&mut self, events: &[pyreal_plugin_api::CombatEvent], frame: &HookFrame<'_>) {
        use pyreal_plugin_api::CombatEvent as E;
        for e in events {
            match e {
                E::Health { id, fraction } if *fraction <= 0.0 => {
                    let id = ObjectId(*id);
                    let Some(w) = frame.world.weenie(id) else {
                        continue;
                    };
                    if w.pwd.obj_type & item_type::CREATURE == 0 || self.deaths.contains_key(&id) {
                        continue;
                    }
                    self.deaths.insert(
                        id,
                        Death {
                            name: w.pwd.name.clone(),
                            place: frame.places.object(id),
                            at: frame.local_time,
                            own: false,
                            corpse: None,
                        },
                    );
                }
                E::Kill { id, name, own } => {
                    let id = ObjectId(*id);
                    let place = frame.places.object(id);
                    let d = self.deaths.entry(id).or_insert_with(|| Death {
                        name: name.clone(),
                        place,
                        at: frame.local_time,
                        own: false,
                        corpse: None,
                    });
                    d.own = *own;
                    d.place = d.place.or(place);
                    if let (true, Some(c)) = (*own, d.corpse) {
                        self.corpses.insert(c, Source::Own);
                    }
                }
                _ => {}
            }
        }
    }

    /// What the matcher needs of the character, the item's spells aside.
    pub(super) fn matcher_character(&self, frame: &HookFrame<'_>) -> crate::loot::Character {
        let view = frame.view;
        let mut ch = crate::loot::Character {
            level: frame
                .world
                .player_qualities()
                .map_or(0, |q| i64::from(q.inq_int(LEVEL))),
            ..crate::loot::Character::default()
        };
        for s in view.skills() {
            ch.skills
                .insert(s.id, (i64::from(s.effective), i64::from(s.level)));
        }
        if let Some(p) = frame.world.player {
            let cap = view.items_capacity(p).unwrap_or(102);
            let used = i32::try_from(view.container_contents(p).len()).unwrap_or(i32::MAX);
            ch.main_pack_free = i64::from(cap.saturating_sub(used).max(0));
        }
        ch
    }

    /// What a profile other than Auto-Loot's (AutoTrade's) is matched with.
    pub(super) fn matcher(&mut self, frame: &HookFrame<'_>) -> Matcher {
        Matcher {
            character: self.matcher_character(frame),
            viii: Self::viii_needs(frame),
        }
    }

    /// Why a meta's give of every match leaves an item to the profile: see [`Profile::kept`].
    pub(crate) fn kept_by_profile(
        &mut self,
        frame: &HookFrame<'_>,
        item: ObjectId,
        asked: bool,
    ) -> Option<&'static str> {
        self.profile.as_ref()?;
        let ch = self.matcher(frame).of(frame, item);
        let (_, profile) = self.profile.as_ref()?;
        profile.kept(frame.world, &ch, item, asked)
    }

    /// Whether the player marked the item Keep.
    pub(super) fn marked_keep(&self, item: ObjectId) -> bool {
        self.marks.get(&item.0) == Some(&Mark::Keep)
    }

    /// The loot editor's test: what `profile` (the one being edited, not the one in use) does with
    /// each item carried and in the open corpse or chest, and, for `focus` (the item selected),
    /// how each requirement of each rule fares on it.
    pub(crate) fn test_items(
        &mut self,
        frame: &HookFrame<'_>,
        profile: &Profile,
        focus: Option<ObjectId>,
    ) -> (
        Vec<super::loot_edit::TestedItem>,
        Option<super::loot_edit::FocusTest>,
    ) {
        use super::loot_edit::{FocusTest, TestedItem};
        let world = frame.world;
        let view = frame.view;
        let Some(me) = world.player else {
            return (Vec::new(), None);
        };
        let ch = self.matcher_character(frame);
        let viii = Self::viii_needs(frame);
        // The item's own facts and spell names, as Auto-Loot judges it.
        let char_for = |id: ObjectId| {
            let mut c = ch.clone();
            if let Some(w) = world.weenie(id) {
                c.item_spell_unknown =
                    pyreal_client_model::inventory::scrolls::scroll_spell(&w.pwd)
                        .is_some_and(|s| world.knows_spell(s) == Some(false));
                c.item_learnable = learn_of(frame, &w.pwd).is_some();
                c.item_viii_needed = viii.get(w.pwd.name.as_str()).is_some_and(|n| *n > 0);
            }
            for s in crate::reads::spells(world, id) {
                if let Some(e) = view.spell(s) {
                    c.spell_names.insert(s, e.name);
                }
            }
            c
        };
        let mut places: Vec<(ObjectId, String)> = Vec::new();
        if let Some(c) = world.ground_object {
            let name = world
                .weenie(c)
                .map_or_else(|| "The open container".to_owned(), |w| w.pwd.name.clone());
            if let Some(contents) = world.inventory(c) {
                places.extend(contents.items.iter().map(|i| (*i, name.clone())));
            }
        }
        let mut packs = vec![me];
        packs.extend(view.contained_containers(me).iter().copied());
        for (n, p) in packs.iter().enumerate() {
            let name = if n == 0 {
                "Main pack".to_owned()
            } else {
                format!("Side pack {n}")
            };
            places.extend(
                view.container_contents(*p)
                    .iter()
                    .filter(|i| !packs.contains(i))
                    .map(|i| (*i, name.clone())),
            );
        }
        let decide = |c: &crate::loot::Character, id: ObjectId| profile.decide_rynth(world, c, id);
        let mut items = Vec::new();
        for (id, place) in &places {
            let Some(w) = world.weenie(*id) else { continue };
            items.push(TestedItem {
                id: id.0,
                name: w.pwd.name.clone(),
                place: place.clone(),
                decided: decide(&char_for(*id), *id),
            });
        }
        let focus = focus.and_then(|id| {
            let w = world.weenie(id)?;
            let c = char_for(id);
            Some(FocusTest {
                id: id.0,
                name: w.pwd.name.clone(),
                appraised: world.appraisal.get(id).is_some(),
                decided: decide(&c, id),
                reqs: profile.check(world, &c, id),
            })
        });
        (items, focus)
    }

    /// The marks that items of a class and name take from marked items of their kind: Junk always,
    /// Keep with Loot Items Marked Keep on or no profile. Junk wins where the two conflict.
    fn kind_marks(
        &self,
        world: &pyreal_client_model::World,
        like_kept: bool,
    ) -> BTreeMap<(u32, String), Mark> {
        let like_kept = like_kept || self.profile.is_none();
        let mut by_kind: BTreeMap<(u32, String), Mark> = BTreeMap::new();
        for (id, m) in &self.marks {
            if *m == Mark::Keep && !like_kept {
                continue;
            }
            if let Some(w) = world.weenie(ObjectId(*id)) {
                let e = by_kind
                    .entry((w.pwd.wcid, w.pwd.name.clone()))
                    .or_insert(*m);
                if *m == Mark::Junk {
                    *e = Mark::Junk;
                }
            }
        }
        by_kind
    }

    /// "Why wasn't this looted?": what the Rynth looter makes of `item`, and how, in lines for
    /// the player.
    pub(crate) fn why(
        &mut self,
        frame: &HookFrame<'_>,
        settings: &RynthSettings,
        named: &[String],
        item: ObjectId,
    ) -> Vec<String> {
        let world = frame.world;
        let Some(w) = world.weenie(item) else {
            return vec!["Select an item first.".to_owned()];
        };
        let appraised = world.appraisal.get(item).is_some();
        let name = w.pwd.name.clone();
        let mut lines = vec![format!(
            "Why: the {name} ({}).",
            if appraised {
                "appraised"
            } else {
                "not appraised yet"
            }
        )];
        if frame.view.sell_safety(item).rare
            || w.pwd
                .icon_underlay_id
                .is_some_and(|u| u & 0x00FF_FFFF == RARE_UNDERLAY)
        {
            lines.push("It is a rare, which is always taken.".to_owned());
            return lines;
        }
        // A mark on this item, or on a carried one of its kind.
        let own = self.marks.get(&item.0).copied();
        let kind = || {
            self.kind_marks(world, settings.loot_like_kept)
                .get(&(w.pwd.wcid, name.clone()))
                .copied()
        };
        let left = format!("You marked a {name} you carry Junk, so items like it are left.");
        // Mark Sell Loot As Junk: a Sell rule still takes what is like a Junk item.
        let mut junked = false;
        let line = match own {
            Some(Mark::Keep) => Some("You marked it Keep, so it is taken.".to_owned()),
            Some(Mark::Junk) => Some("You marked it Junk, so it is left.".to_owned()),
            None => match kind() {
                Some(Mark::Keep) => Some(format!(
                    "You marked a {name} you carry Keep, so items like it are taken."
                )),
                Some(Mark::Junk) => {
                    junked = settings.mark_sell_junk && !settings.rares_mode;
                    (!junked).then(|| left.clone())
                }
                None => None,
            },
        };
        if let Some(line) = line {
            lines.push(line);
            return lines;
        }
        // The Items list's stones are the looter's where it names any, tapping off too.
        let stone = if junked {
            false
        } else if named.is_empty() {
            settings.mana_tapping && pyreal_automation::is_mana_stone(&name)
        } else {
            name.to_ascii_lowercase().starts_with("eternal mana")
                || named.iter().any(|n| n.eq_ignore_ascii_case(name.trim()))
        };
        if settings.rares_mode && !stone {
            lines.push(
                "Loot Mode is rares: only rares and needed mana stones are taken.".to_owned(),
            );
            return lines;
        }
        if !junked && settings.read_unknown_scrolls && learn_of(frame, &w.pwd).is_some() {
            lines.push("It teaches a spell you can learn, so one copy is taken.".to_owned());
            return lines;
        }
        if stone {
            lines.push(format!(
                "It is a mana stone: taken while you carry fewer than {}.",
                settings.mana_stones_keep
            ));
            return lines;
        }
        let ch = self.matcher_character(frame);
        let viii = Self::viii_needs(frame);
        let Some((file, profile)) = &self.profile else {
            lines.push(if junked {
                left
            } else {
                "No loot profile is loaded, so only rares and marks are taken.".to_owned()
            });
            return lines;
        };
        let mut ch = ch;
        ch.item_spell_unknown = pyreal_client_model::inventory::scrolls::scroll_spell(&w.pwd)
            .is_some_and(|s| world.knows_spell(s) == Some(false));
        ch.item_learnable = learn_of(frame, &w.pwd).is_some();
        ch.item_viii_needed = viii.get(w.pwd.name.as_str()).is_some_and(|n| *n > 0);
        for s in crate::reads::spells(world, item) {
            if let Some(e) = frame.view.spell(s) {
                ch.spell_names.insert(s, e.name);
            }
        }
        let why = profile.explain_rynth(world, &ch, item);
        let sells = match why.decided {
            Decided::Rule(i) => profile.rules[i].action == LootAction::Sell,
            Decided::Appraise => true,
            Decided::Nothing => false,
        };
        if junked && !sells {
            lines.push(left);
            return lines;
        }
        // How many are carried towards a Keep # rule that is at its count.
        let full = match why.decided {
            Decided::Rule(i) => match (profile.rules[i].action, profile.rules[i].per_day) {
                (LootAction::KeepUpTo(n), None) => {
                    let key = pyreal_automation::inventory::keep_key(&profile.rules[i].name, i);
                    let have = self.counted_for(frame, &key);
                    (i64::from(have) >= i64::from(n)).then_some(have)
                }
                _ => None,
            },
            _ => None,
        };
        let named = |i: usize| {
            format!(
                "rule {} of {} \"{}\" ({})",
                i + 1,
                profile.rules.len(),
                profile.rules[i].name,
                action_words(profile.rules[i].action)
            )
        };
        lines.push(match why.decided {
            Decided::Rule(i) => match full {
                Some(have) => format!(
                    "{file}: {} matches, but you carry {have}, so no more are taken.",
                    named(i)
                ),
                None => format!("{file}: {} takes it.", named(i)),
            },
            Decided::Appraise => {
                format!("{file}: a rule needs its appraisal. Appraise it and ask again.")
            }
            Decided::Nothing => format!("{file}: no rule matches."),
        });
        if settings.mana_tapping && why.decided == Decided::Nothing {
            lines.push(format!(
                "Mana tapping still takes it with {} mana or more and an empty stone ready.",
                settings.mana_tap_min
            ));
        }
        if let Some(i) = why.switched_off {
            lines.push(format!(
                "Switched off in the profile: {} would take it.",
                named(i)
            ));
        }
        if why.near.is_empty() {
            lines.push("No rule above that came close.".to_owned());
        } else {
            lines.push("Rules that came close, with the first thing each wanted:".to_owned());
            for (i, wanted) in why.near.iter().take(NEAR_LINES) {
                lines.push(format!("{}: {wanted}", named(*i)));
            }
            if why.near.len() > NEAR_LINES {
                lines.push(format!("and {} more.", why.near.len() - NEAR_LINES));
            }
        }
        lines
    }

    /// How many units carried are judged to count towards the Keep # rule of the key `rule`, as of
    /// the last inventory built.
    fn counted_for(&self, frame: &HookFrame<'_>, rule: &str) -> u32 {
        let Some(me) = frame.world.player else {
            return 0;
        };
        std::iter::once(me)
            .chain(frame.view.contained_containers(me).iter().copied())
            .flat_map(|p| frame.view.container_contents(p).iter())
            .filter(|id| {
                self.verdicts
                    .get(id)
                    .is_some_and(|(_, j)| j.counts_for.iter().any(|r| r == rule))
            })
            .filter_map(|id| frame.world.weenie(*id))
            .map(|w| u32::from(w.pwd.stack_size.unwrap_or(1)).max(1))
            .sum()
    }

    /// The profile's verdict on `item`; for a Sell verdict, and for the Rynth looter's Salvage
    /// verdict, also whether it is sure and whether a Keep rule may keep the item.
    fn judge(
        &self,
        frame: &HookFrame<'_>,
        ch: &crate::loot::Character,
        item: ObjectId,
        facts: ItemFacts,
    ) -> Judgement {
        let Some((_, profile)) = &self.profile else {
            return Judgement::new(Verdict::Leave, None);
        };
        let mut ch = ch.clone();
        ch.item_spell_unknown = facts.unknown_spell;
        ch.item_learnable = facts.learnable;
        ch.item_viii_needed = facts.viii_needed;
        for s in crate::reads::spells(frame.world, item) {
            if let Some(e) = frame.view.spell(s) {
                ch.spell_names.insert(s, e.name);
            }
        }
        let mut j = rynth_judgement(profile, frame.world, &ch, item);
        if matches!(j.verdict, Verdict::Sell | Verdict::Salvage) {
            let sale = profile.sale(frame.world, &ch, item);
            j.certain = sale.certain;
            j.kept_by = sale.kept_by.map(|(r, how)| pyreal_automation::KeptBy {
                rule: r.name.clone(),
                how,
            });
        }
        j
    }
}

/// The character as a loot profile is matched against it, made for one item at a time.
pub(super) struct Matcher {
    character: crate::loot::Character,
    viii: BTreeMap<&'static str, u32>,
}

impl Matcher {
    pub(super) fn of(&self, frame: &HookFrame<'_>, item: ObjectId) -> crate::loot::Character {
        let world = frame.world;
        let mut c = self.character.clone();
        if let Some(w) = world.weenie(item) {
            c.item_spell_unknown = pyreal_client_model::inventory::scrolls::scroll_spell(&w.pwd)
                .is_some_and(|s| world.knows_spell(s) == Some(false));
            c.item_learnable = learn_of(frame, &w.pwd).is_some();
            c.item_viii_needed = self.viii.get(w.pwd.name.as_str()).is_some_and(|n| *n > 0);
        }
        for s in crate::reads::spells(world, item) {
            if let Some(e) = frame.view.spell(s) {
                c.spell_names.insert(s, e.name);
            }
        }
        c
    }
}

/// The profile's word on `item` as the Rynth looter takes it: any rule that matches loots it,
/// a Read rule only a scroll or a book, and the Keep # rules it counts towards are named.
fn rynth_judgement(
    profile: &Profile,
    world: &pyreal_client_model::World,
    ch: &crate::loot::Character,
    item: ObjectId,
) -> Judgement {
    let mut j = match profile.decide_rynth(world, ch, item) {
        Decided::Appraise => Judgement::new(Verdict::Appraise, None),
        Decided::Nothing => Judgement::new(Verdict::Leave, None),
        Decided::Rule(i) => {
            let rule = &profile.rules[i];
            let verdict = match rule.action {
                LootAction::User(_) => Verdict::Keep,
                LootAction::Read if !world.weenie(item).is_some_and(readable) => Verdict::Leave,
                a => verdict_of(a),
            };
            let mut j = Judgement::new(verdict, Some(rule.name.clone()));
            if let (LootAction::KeepUpTo(_), Some(h)) = (rule.action, rule.per_day) {
                j.per_day = Some((
                    pyreal_automation::rynth_loot::per_day::key(&rule.name, i),
                    h,
                ));
            }
            if let LootAction::KeepUpTo(_) = rule.action {
                j.count_key = Some(pyreal_automation::inventory::keep_key(&rule.name, i));
            }
            j
        }
    };
    j.counts_for = profile.keep_counts(world, ch, item);
    j
}

/// The physics-state bit of an object in flight.
const MISSILE_PS: u32 = 0x40;

/// What lies in the world near the character, nearest first: nothing carried or worn, and no
/// creature, player, corpse, vendor, portal, lifestone or door.
fn ground(frame: &HookFrame<'_>, me: ObjectId) -> Vec<GroundObject> {
    let Some(here) = frame.places.player() else {
        return Vec::new();
    };
    let mut found: Vec<GroundObject> = frame
        .world
        .tables
        .weenies
        .iter()
        .filter_map(|(id, w)| {
            if id == me || w.pwd.container_id.is_some() || w.pwd.wielder_id.is_some() {
                return None;
            }
            // A weapon or spell in flight is gone where it lands.
            let physics = frame.world.tables.physics.get(id);
            if physics.is_some_and(|p| p.state & MISSILE_PS != 0) {
                return None;
            }
            let bits = w.pwd.bitfield;
            let ty = w.pwd.obj_type;
            if bits & (bitfield::CORPSE | bitfield::VENDOR | bitfield::PLAYER | BF_DOOR) != 0
                || ty & (item_type::CREATURE | item_type::PORTAL | item_type::LIFESTONE) != 0
                || w.pwd.name.is_empty()
            {
                return None;
            }
            let at = frame.places.object(id)?;
            let distance = pyreal_primitives::position::distance(&here, &at);
            (distance <= GROUND_RANGE).then(|| GroundObject {
                id: id.0,
                name: w.pwd.name.clone(),
                distance,
                place: Some(place_of(&at)),
                carried: bits & bitfield::STUCK == 0 && ty & item_type::CONTAINER == 0,
            })
        })
        .collect();
    found.sort_by(|a, b| a.distance.total_cmp(&b.distance).then(a.id.cmp(&b.id)));
    found
}

/// A scroll or a book, which a Read rule can mean.
fn readable(w: &pyreal_client_model::Weenie) -> bool {
    matches!(crate::reads::class_of(w).0, 33 | 42) || w.pwd.name.starts_with("Scroll")
}

/// The spell a scroll teaches when the character does not know it and can learn it now: its school
/// trained and its skill enough for its level. Wherever the scroll is, carried or on a corpse, the
/// rule is RynthAi's, which wants the school trained even for the levels the game lets anyone read.
fn learn_of(frame: &HookFrame<'_>, pwd: &pyreal_protocol::types::PublicWeenieDesc) -> Option<u32> {
    use pyreal_client_runtime::scroll_learning::{school_skill, verdict, Verdict as Learn};
    let spell = pyreal_client_model::inventory::scrolls::scroll_spell(pwd)?;
    if frame.world.knows_spell(spell) != Some(false) {
        return None;
    }
    let view = frame.view;
    let school = view.spell(spell)?.school;
    let (power, _) = view.spell_cost(spell)?;
    let skill = school_skill(school)?;
    let skills = view.skills();
    let trained = skills.iter().any(|s| s.id == skill && s.sac >= 2);
    (trained && verdict(false, school, power, skills) == Learn::New).then_some(spell)
}

/// A name without the sigils (`+`) the server leaves out of a corpse's "Killed by" line.
fn bare_name(name: &str) -> &str {
    name.trim().trim_start_matches(['+', '@', '#']).trim()
}

/// Whose kill a corpse killed by `killer` is when `killer` is a pet: the owner seen, else the X of
/// an "X's Y" name that is the character or a fellow. `None` for the character's or a fellow's
/// own kill, or a killer that is no pet known.
fn pet_kill_owner(
    killer: &str,
    me: Option<&str>,
    is_fellow: &dyn Fn(&str) -> bool,
    pets: &BTreeMap<String, (String, u8)>,
) -> Option<String> {
    if Some(killer) == me || is_fellow(killer) {
        return None;
    }
    pets.get(killer).map(|(o, _)| o.clone()).or_else(|| {
        let (x, _) = killer.split_once("'s ")?;
        (Some(x) == me || is_fellow(x)).then(|| x.to_owned())
    })
}

/// X in a corpse's "Killed by X." line, without the rare sentence the server may add to it.
#[must_use]
pub fn killer_of(desc: &str) -> Option<String> {
    let at = desc.find("Killed by ")?;
    let rest = &desc[at + "Killed by ".len()..];
    let line = rest.lines().next().unwrap_or_default();
    let line = line.find("This corpse").map_or(line, |i| &line[..i]);
    let name = line.trim().trim_end_matches('.').trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Why an item is never sold, from what its description and appraisal say and its item type.
#[must_use]
pub fn never_sell(s: &pyreal_client_contract::SellSafety, item_type: u32) -> Option<NeverSell> {
    if s.rare {
        Some(NeverSell::Rare)
    } else if s.tinkered {
        Some(NeverSell::Tinkered)
    } else if s.imbued {
        Some(NeverSell::Imbued)
    } else if s.retained {
        Some(NeverSell::Retained)
    } else if s.inscribed {
        Some(NeverSell::Inscribed)
    } else if item_type & item_type::PROMISSORY_NOTE != 0 {
        Some(NeverSell::TradeNote)
    } else if item_type & item_type::MONEY != 0 {
        Some(NeverSell::Money)
    } else {
        None
    }
}

/// Whether a container lying in the world is a chest to loot: fixed in place (a dropped pack is
/// not), not a door or a player, and not house storage (a house's owner, or named Storage or a
/// hook).
#[must_use]
pub fn is_chest(w: &pyreal_client_model::Weenie) -> bool {
    let bits = w.pwd.bitfield;
    let name = w.pwd.name.trim().to_ascii_lowercase();
    let storage = name.contains("storage") || name == "hook" || name.ends_with(" hook");
    bits & bitfield::STUCK != 0
        && bits & (bitfield::PLAYER | bitfield::VENDOR | bitfield::CORPSE | BF_DOOR) == 0
        && w.pwd.house_owner_iid.is_none_or(|o| o.0 == 0)
        && !storage
}

/// A rule's action as the engine's verdict.
#[must_use]
pub fn verdict_of(a: LootAction) -> Verdict {
    match a {
        LootAction::NoLoot => Verdict::Leave,
        LootAction::Keep => Verdict::Keep,
        LootAction::Salvage => Verdict::Salvage,
        LootAction::Sell => Verdict::Sell,
        LootAction::Read | LootAction::User(_) => Verdict::Read,
        LootAction::KeepUpTo(n) => Verdict::KeepUpTo(u32::try_from(n.max(0)).unwrap_or(0)),
    }
}

/// What Pyreal's own profile requirements ask of an item.
#[derive(Debug, Clone, Copy, Default)]
struct ItemFacts {
    unknown_spell: bool,
    learnable: bool,
    viii_needed: bool,
}

impl Looting {
    /// The loot profile in use's Keep # per day rules: the key their pickups count under, the
    /// count and the window in hours.
    #[must_use]
    pub fn per_day_rules(&self) -> Vec<(String, u32, u32)> {
        let Some((_, p)) = &self.profile else {
            return Vec::new();
        };
        p.rules
            .iter()
            .enumerate()
            .filter_map(|(i, r)| match (r.action, r.per_day) {
                (LootAction::KeepUpTo(n), Some(h)) => Some((
                    pyreal_automation::rynth_loot::per_day::key(&r.name, i),
                    u32::try_from(n.max(0)).unwrap_or(0),
                    h,
                )),
                _ => None,
            })
            .collect()
    }
}

impl Looting {
    /// How many of each level VIII component the spells the character doesn't know, in schools
    /// it has trained, need: one of its quill, ink and glyph each. Empty in a world from before
    /// Ancient Powers (no aetheria either), and before the spell table answers.
    fn viii_needs(frame: &HookFrame<'_>) -> BTreeMap<&'static str, u32> {
        use pyreal_automation::scribe;
        use pyreal_client_runtime::scroll_learning::school_skill;
        let mut need = BTreeMap::new();
        let world = frame.world;
        if !world.era_features.aetheria {
            return need;
        }
        let skills = frame.view.skills();
        for r in scribe::recipes() {
            // A book not yet read counts as known.
            if scribe::known(r, &|s| world.knows_spell(s) != Some(false)) {
                continue;
            }
            let trained = r
                .spells
                .first()
                .and_then(|s| frame.view.spell(*s))
                .and_then(|s| school_skill(s.school))
                .is_some_and(|k| skills.iter().any(|s| s.id == k && s.sac >= 2));
            if trained {
                for class in [r.base, r.ink, r.glyph] {
                    *need.entry(scribe::name_of(class)).or_insert(0) += 1;
                }
            }
        }
        need
    }
}

/// A position as the engine's place.
#[must_use]
pub fn place_of(p: &Position) -> pyreal_automation::Place {
    pyreal_automation::Place {
        cell: p.cell.0,
        x: p.frame.origin.x,
        y: p.frame.origin.y,
        z: p.frame.origin.z,
    }
}

/// The engine's place as a position.
#[must_use]
pub fn position_of(p: &pyreal_automation::Place) -> Position {
    Position::new(
        pyreal_primitives::CellId(p.cell),
        pyreal_primitives::Frame {
            origin: pyreal_primitives::Vec3::new(p.x, p.y, p.z),
            ..pyreal_primitives::Frame::default()
        },
    )
}

/// The loot profile's file name, from `auto-loot.toml`'s `profile`, and why the file could not
/// be read.
#[must_use]
pub fn loot_profile(text: &str) -> (Option<String>, Option<String>) {
    match text.parse::<toml::Table>() {
        Ok(doc) => (
            doc.get("profile")
                .and_then(toml::Value::as_str)
                .map(str::to_owned),
            None,
        ),
        Err(e) => (None, Some(format!("auto-loot.toml could not be read: {e}"))),
    }
}

/// The looter's settings, from `auto-loot.toml`'s `rynth_` keys. A value that does not read is
/// said and its default kept.
#[must_use]
pub fn rynth_settings(text: &str) -> (RynthSettings, Vec<String>) {
    let mut s = RynthSettings::default();
    let mut problems = Vec::new();
    let Ok(doc) = text.parse::<toml::Table>() else {
        return (s, problems);
    };
    for key in pyreal_automation::RYNTH_KEYS {
        let Some(v) = doc.get(key) else { continue };
        let text = v.as_str().map_or_else(|| v.to_string(), ToOwned::to_owned);
        if let Err(why) = s.set(key, &text) {
            problems.push(format!("auto-loot.toml: {why}"));
        }
    }
    (s, problems)
}

#[cfg(test)]
mod tests {
    use super::{is_chest, loot_profile, never_sell, rynth_judgement, rynth_settings, verdict_of};
    use crate::loot::LootAction;
    use pyreal_automation::{NeverSell, Verdict};
    use pyreal_client_contract::SellSafety;
    use pyreal_client_model::Weenie;
    use pyreal_primitives::ObjectId;
    use pyreal_rules::weenie::{bitfield, item_type};

    /// A Keep rule that needs free pack slots judges an item again once their count changes.
    #[test]
    fn a_kept_verdict_is_judged_again_when_the_free_pack_slots_change() {
        use super::{HookFrame, Looting};
        use pyreal_client_model::{cmd::CommandInterp, objects::ObjectInventory, World};

        const PLAYER: ObjectId = ObjectId(1);
        const CHEST: ObjectId = ObjectId(2);
        const GEM: ObjectId = ObjectId(5);

        #[derive(Debug)]
        struct Pack(Vec<ObjectId>);

        impl pyreal_client_contract::GameView for Pack {
            fn player(&self) -> Option<ObjectId> {
                Some(PLAYER)
            }
            fn items_capacity(&self, _: ObjectId) -> Option<i32> {
                Some(7)
            }
            fn container_contents(&self, id: ObjectId) -> &[ObjectId] {
                if id == PLAYER {
                    &self.0
                } else {
                    &[]
                }
            }
        }

        let mut world = World::new();
        world.player = Some(PLAYER);
        world.ground_object = Some(CHEST);
        let mut gem = Weenie::new(GEM);
        gem.pwd.name = "Opal".into();
        gem.pwd.wcid = 77;
        gem.pwd.obj_type = item_type::GEM;
        gem.pwd.container_id = Some(CHEST);
        gem.valid = true;
        world.tables.weenies.insert(GEM, gem);
        world.tables.inventories.insert(
            CHEST,
            ObjectInventory {
                container: CHEST,
                items: vec![GEM],
                ..Default::default()
            },
        );

        // One Keep rule, requiring at least five free main-pack slots (1001).
        let new_looter = || {
            let mut loot = Looting::new();
            let profile = "UTL\r\n1\r\n1\r\nRoom\r\n\r\n0;1;1001\r\n3\r\n5\r\n";
            loot.set_profile("Room.utl", Some(profile));
            assert!(loot.profile_error.is_none());
            loot
        };
        let table = CommandInterp::new();
        let verdict = |loot: &mut Looting, used: usize, time: f64| {
            let pack = Pack([ObjectId(3), ObjectId(4), ObjectId(6)][..used].to_vec());
            let frame = HookFrame::new(&pack, &world, &table, time, time, &[], &[]);
            loot.build(&frame).items[&GEM.0]
                .judged
                .as_ref()
                .unwrap()
                .verdict
        };

        // Independent looters give the control verdict for each pack state.
        let mut gaining = new_looter();
        let mut losing = new_looter();
        let four_free = verdict(&mut gaining, 3, 1.0);
        let five_free = verdict(&mut losing, 2, 1.0);
        assert_eq!((four_free, five_free), (Verdict::Leave, Verdict::Keep));

        // Keep each cache warm and change only the main pack's occupancy.
        let gained = verdict(&mut gaining, 2, 2.0);
        let lost = verdict(&mut losing, 3, 2.0);
        assert_eq!((gained, lost), (five_free, four_free));
    }

    /// The server's unlock and re-lock of a chest reach the looter with the chest never appraised.
    #[test]
    fn a_chest_reads_locked_again_without_an_appraisal() {
        use super::{HookFrame, Looting};
        use pyreal_client_model::{cmd::CommandInterp, NullSink, StatType, StatValue, World};
        use pyreal_client_runtime::frame_hook::Places;
        use pyreal_primitives::Position;

        const CHEST: ObjectId = ObjectId(0x7000_0001);

        #[derive(Debug)]
        struct Me;
        impl pyreal_client_contract::GameView for Me {
            fn player(&self) -> Option<ObjectId> {
                Some(ObjectId(1))
            }
        }
        #[derive(Debug)]
        struct Here(Position);
        impl Places for Here {
            fn player(&self) -> Option<Position> {
                Some(self.0)
            }
            fn object(&self, _id: ObjectId) -> Option<Position> {
                Some(self.0)
            }
            fn autorun(&self) -> bool {
                false
            }
        }

        let mut world = World::new();
        world.player = Some(ObjectId(1));
        let mut chest = Weenie::new(CHEST);
        chest.pwd.name = "Legendary Chest".into();
        chest.pwd.obj_type = item_type::CONTAINER;
        chest.pwd.bitfield = bitfield::STUCK;
        chest.valid = true;
        world.tables.weenies.insert(CHEST, chest);
        let table = CommandInterp::new();
        let here = Here(crate::calls::list_tests::at(3, 31));
        let locked = |world: &World| {
            let frame = HookFrame::new(&Me, world, &table, 1.0, 1.0, &[], &[]).with_places(&here);
            let inv = Looting::new().build(&frame);
            assert!(!inv.containers[0].described);
            inv.containers[0].locked_now
        };
        assert!(locked(&world));
        let key = pyreal_client_model::StatKey::new(StatType::Bool, super::LOCKED);
        for (sequence, now) in [(1, false), (2, true)] {
            world.apply_stat_update(CHEST, key, StatValue::Bool(now), sequence, &mut NullSink);
            assert_eq!(locked(&world), now);
        }
    }

    /// A corpse the server refused to open stays the client's ground object, and is not open.
    #[test]
    fn a_container_asked_for_is_open_once_the_server_lists_what_it_holds() {
        use super::{HookFrame, Looting};
        use pyreal_client_model::{cmd::CommandInterp, objects::ObjectInventory, World};

        const CORPSE: ObjectId = ObjectId(2);

        #[derive(Debug)]
        struct Me;
        impl pyreal_client_contract::GameView for Me {
            fn player(&self) -> Option<ObjectId> {
                Some(ObjectId(1))
            }
        }

        let mut world = World::new();
        world.player = Some(ObjectId(1));
        world.ground_object = Some(CORPSE);
        let table = CommandInterp::new();
        let open = |world: &World| {
            let frame = HookFrame::new(&Me, world, &table, 1.0, 1.0, &[], &[]);
            Looting::new().build(&frame).open
        };
        assert_eq!(open(&world), None);
        world.tables.inventories.insert(
            CORPSE,
            ObjectInventory {
                container: CORPSE,
                ..Default::default()
            },
        );
        assert_eq!(open(&world), Some(CORPSE.0));
    }

    #[test]
    fn a_dagger_in_flight_is_not_an_item_on_the_ground() {
        use super::{ground, HookFrame};
        use pyreal_client_model::{cmd::CommandInterp, objects::PhysicsPresence, World};

        #[derive(Debug)]
        struct NoView;
        impl pyreal_client_contract::GameView for NoView {}
        struct Here;
        impl pyreal_client_runtime::frame_hook::Places for Here {
            fn player(&self) -> Option<pyreal_primitives::Position> {
                crate::places::from_coords(0.0, 0.0, 0.0)
            }
            fn object(&self, _: ObjectId) -> Option<pyreal_primitives::Position> {
                self.player()
            }
            fn autorun(&self) -> bool {
                false
            }
        }

        let mut world = World::new();
        for (id, state) in [(2, 0x0414), (3, 0x0454)] {
            let mut dagger = Weenie::new(ObjectId(id));
            dagger.pwd.name = "Throwing Dagger".into();
            world.tables.weenies.insert(ObjectId(id), dagger);
            let thing = PhysicsPresence {
                state,
                ..Default::default()
            };
            world.tables.physics.insert(ObjectId(id), thing);
        }
        let table = CommandInterp::new();
        let mut frame = HookFrame::new(&NoView, &world, &table, 1.0, 1.0, &[], &[]);
        frame.places = &Here;
        let found: Vec<u32> = ground(&frame, ObjectId(1)).iter().map(|g| g.id).collect();
        assert_eq!(found, [2]);
    }

    /// `/ra loot why` and chest pickup read conflicting marks on carried copies alike: Junk wins,
    /// except over a Sell rule with Mark Sell Loot As Junk on.
    #[test]
    fn loot_why_agrees_with_pickup_and_junk_wins_when_carried_marks_conflict() {
        use super::{Container, HookFrame, Looting, Mark, RynthSettings, Source};
        use pyreal_automation::{ChestPickup, Command, PickupStep};
        use pyreal_client_model::{cmd::CommandInterp, objects::ObjectInventory, World};
        use std::time::Duration;

        #[derive(Debug)]
        struct Pack;
        impl pyreal_client_contract::GameView for Pack {
            fn player(&self) -> Option<ObjectId> {
                Some(ObjectId(1))
            }
            fn container_contents(&self, id: ObjectId) -> &[ObjectId] {
                if id == ObjectId(1) {
                    &[ObjectId(3), ObjectId(4)]
                } else {
                    &[]
                }
            }
        }

        // Two carried copies and one unmarked copy in an open chest.
        let mut world = World::new();
        world.player = Some(ObjectId(1));
        world.ground_object = Some(ObjectId(2));
        for (id, owner) in [(3, 1), (4, 1), (5, 2)] {
            let mut item = Weenie::new(ObjectId(id));
            item.valid = true;
            item.pwd.name = "Opal".into();
            item.pwd.wcid = 77;
            item.pwd.obj_type = item_type::GEM;
            item.pwd.container_id = Some(ObjectId(owner));
            world.tables.weenies.insert(ObjectId(id), item);
        }
        world.tables.inventories.insert(
            ObjectId(2),
            ObjectInventory {
                container: ObjectId(2),
                items: vec![ObjectId(5)],
                ..Default::default()
            },
        );
        let table = CommandInterp::new();
        let frame = HookFrame::new(&Pack, &world, &table, 1.0, 1.0, &[], &[]);
        let settings = |mark_sell_junk| RynthSettings {
            loot_like_kept: true,
            pickup_chests: true,
            mark_sell_junk,
            ..Default::default()
        };
        // A rule for the opals by its action, 1 to keep and 3 to sell, and Mark Sell Loot As Junk.
        let cases = [
            (None, false),
            (Some(3), false),
            (Some(3), true),
            (Some(1), true),
        ];
        let marks = [
            (Mark::Keep, Mark::Keep),
            (Mark::Junk, Mark::Junk),
            (Mark::Keep, Mark::Junk),
            (Mark::Junk, Mark::Keep),
        ];
        let mut mismatches = Vec::new();
        for ((rule, on), (low, high)) in cases.into_iter().flat_map(|c| marks.map(|m| (c, m))) {
            let settings = settings(on);
            let mut loot = Looting::new();
            if let Some(action) = rule {
                let text =
                    format!("UTL\r\n1\r\n1\r\nOpals\r\n\r\n0;{action};1\r\n9\r\n^Opal$\r\n1\r\n");
                loot.set_profile("Opals.utl", Some(&text));
                assert!(loot.profile_error.is_none(), "{:?}", loot.profile_error);
            }
            loot.set_marks([(3, low), (4, high)].into_iter().collect());
            let why = loot.why(&frame, &settings, &[], ObjectId(5)).join(" ");
            let mut chest_loot = loot.for_pickup();
            chest_loot.set_like_kept(settings.loot_like_kept);
            let mut inv = chest_loot.build(&frame);
            // Supply the open chest and a ready client without a live session.
            inv.ready = true;
            inv.containers.push(Container {
                id: 2,
                name: "Chest".into(),
                source: Source::Chest,
                distance: 1.0,
                open: true,
                items: vec![5],
                described: false,
                killer: None,
                rare: false,
                locked: false,
                locked_now: false,
                place: None,
                use_radius: None,
                resist: None,
                pick_percent: None,
            });
            let mut pickup = ChestPickup::new(&settings, 2, Duration::ZERO);
            assert!(matches!(
                pickup.step(&inv, Duration::ZERO),
                PickupStep::Wait
            ));
            let action = match pickup.step(&inv, settings.content_settle) {
                PickupStep::Send(Command::Take { item: 5, .. }, _) => "taken",
                PickupStep::Done { took: 0, .. } => "left",
                other => panic!("unexpected pickup step: {other:?}"),
            };
            let junk = low == Mark::Junk || high == Mark::Junk;
            let sold = junk && on && rule == Some(3);
            assert_eq!(
                action,
                if junk && !sold { "left" } else { "taken" },
                "{low:?} {high:?} {rule:?} {on}"
            );
            let told = if sold {
                "(Sell) takes it.".to_owned()
            } else {
                format!("are {action}")
            };
            if !why.contains(&told) {
                mismatches.push((low, high, action, why));
            }
        }
        assert!(mismatches.is_empty(), "{mismatches:#?}");
    }

    /// `/ra loot why` says a Keep # rule at its count takes no more, and below it that it does.
    #[test]
    fn loot_why_says_when_a_keep_up_to_rule_is_at_its_count() {
        use super::{HookFrame, Looting, RynthSettings};
        use pyreal_client_model::{cmd::CommandInterp, World};

        #[derive(Debug)]
        struct Pack;
        impl pyreal_client_contract::GameView for Pack {
            fn player(&self) -> Option<ObjectId> {
                Some(ObjectId(1))
            }
            fn container_contents(&self, id: ObjectId) -> &[ObjectId] {
                if id == ObjectId(1) {
                    &[ObjectId(3)]
                } else {
                    &[]
                }
            }
        }

        let mut world = World::new();
        world.player = Some(ObjectId(1));
        for (id, owner, stack) in [(3, 1, 4), (5, 2, 1)] {
            let mut item = Weenie::new(ObjectId(id));
            item.valid = true;
            item.pwd.name = "Opal".into();
            item.pwd.wcid = 77;
            item.pwd.obj_type = item_type::GEM;
            item.pwd.stack_size = Some(stack);
            item.pwd.container_id = Some(ObjectId(owner));
            world.tables.weenies.insert(ObjectId(id), item);
        }
        let table = CommandInterp::new();
        let frame = HookFrame::new(&Pack, &world, &table, 1.0, 1.0, &[], &[]);
        for (most, wanted) in [
            (4, "matches, but you carry 4, so no more are taken."),
            (5, "takes it."),
        ] {
            let mut loot = Looting::new();
            let profile =
                format!("UTL\r\n1\r\n1\r\nOpals\r\n\r\n0;10;1\r\n{most}\r\n9\r\n^Opal$\r\n1\r\n");
            loot.set_profile("Opals.utl", Some(&profile));
            assert!(loot.profile_error.is_none(), "{:?}", loot.profile_error);
            let _ = loot.build(&frame);
            let why = loot.why(&frame, &RynthSettings::default(), &[], ObjectId(5));
            assert!(why.iter().any(|l| l.ends_with(wanted)), "{most}: {why:?}");
        }
    }

    #[test]
    fn a_pets_kill_is_its_owners() {
        let mut pets = std::collections::BTreeMap::new();
        pets.insert("Golem".to_owned(), ("Mira".to_owned(), 2));
        pets.insert("Bobs Wisp".to_owned(), ("Bob".to_owned(), 1));
        let fellow = |n: &str| n == "Bob";
        let owner = |k: &str| super::pet_kill_owner(k, Some("Mira"), &fellow, &pets);
        assert_eq!(
            owner("Golem").as_deref(),
            Some("Mira"),
            "seen with its owner"
        );
        assert_eq!(owner("Bobs Wisp").as_deref(), Some("Bob"));
        assert_eq!(
            owner("Mira's Sandstone Golem").as_deref(),
            Some("Mira"),
            "by its name"
        );
        assert_eq!(owner("Bob's Wisp").as_deref(), Some("Bob"));
        assert_eq!(owner("Zed's Wisp"), None, "a stranger's");
        assert_eq!(owner("Mira"), None, "the character's own kill");
        assert_eq!(owner("Drudge Skulker"), None);
    }

    #[test]
    fn another_players_corpse_is_told_from_a_monsters_and_from_ones_own() {
        use super::{HookFrame, Inventory, Looting, Rc, RefCell, Source, Weakness};
        use pyreal_client_model::objects::PhysicsPresence;
        use pyreal_primitives::{CellId, Frame, Position};
        #[derive(Debug)]
        struct NoView;
        impl pyreal_client_contract::GameView for NoView {}
        struct Here;
        impl pyreal_client_runtime::frame_hook::Places for Here {
            fn player(&self) -> Option<Position> {
                Some(Position::new(CellId(0x5D45_0231), Frame::default()))
            }
            fn object(&self, _: ObjectId) -> Option<Position> {
                self.player()
            }
            fn autorun(&self) -> bool {
                false
            }
        }
        const HUMAN: u32 = 0x0200_004E;
        const DRUDGE: u32 = 0x0200_07DD;
        for era in ["launch", "infiltration", "eor"] {
            let mut world = pyreal_client_model::World::new();
            world.player = Some(ObjectId(1));
            let mut put = |id: u32, name: &str, bits: u32, ty: u32, body: u32| {
                let mut w = pyreal_client_model::weenie::Weenie::new(ObjectId(id));
                w.pwd.name = name.into();
                w.pwd.bitfield = bits;
                w.pwd.obj_type = ty;
                world.tables.weenies.insert(ObjectId(id), w);
                world.tables.physics.insert(
                    ObjectId(id),
                    PhysicsPresence {
                        cell: None,
                        state: 0,
                        parent: None,
                        setup_id: body,
                    },
                );
            };
            put(1, "+Ethangar", bitfield::PLAYER, item_type::CREATURE, HUMAN);
            put(2, "Vessa", bitfield::PLAYER, item_type::CREATURE, DRUDGE);
            put(3, "Pack Bandit", 0, item_type::CREATURE, HUMAN);
            let corpses = [
                (10, "Corpse of Ethangar", HUMAN, Source::Mine),
                // A player seen, whatever body it wore.
                (11, "Corpse of Vessa", DRUDGE, Source::Player),
                // A name no table has on a player's body.
                (12, "Corpse of Marcus", HUMAN, Source::Player),
                (13, "Corpse of Drudge Skulker", DRUDGE, Source::Other),
                // Monsters with a human body: one the table names, one seen alive.
                (14, "Corpse of Lich", HUMAN, Source::Other),
                (15, "Corpse of Pack Bandit", HUMAN, Source::Other),
                // A world's own monster no table names.
                (16, "Corpse of Island Beast", DRUDGE, Source::Other),
            ];
            for (id, name, body, _) in corpses {
                put(id, name, bitfield::CORPSE, item_type::CONTAINER, body);
            }
            let table = pyreal_client_model::cmd::CommandInterp::new();
            let frame =
                HookFrame::new(&NoView, &world, &table, 1.0, 1.0, &[], &[]).with_places(&Here);
            let mut loot = Looting::new();
            loot.set_tables(Rc::new(RefCell::new(Weakness {
                pyreal: pyreal_automation::weakness::shipped(era),
                ..Weakness::default()
            })));
            let mut inv = Inventory::default();
            loot.look_around(&frame, &mut inv, None, 1.0);
            let got: Vec<_> = inv.containers.iter().map(|c| (c.id, c.source)).collect();
            assert_eq!(got, corpses.map(|(id, _, _, s)| (id, s)), "{era}");
        }
    }

    #[test]
    fn a_corpses_killer_is_read_from_its_description_without_the_rare_sentence() {
        use super::killer_of;
        assert_eq!(
            killer_of("Killed by Ethangar.").as_deref(),
            Some("Ethangar")
        );
        assert_eq!(
            killer_of("Killed by Ethangar. This corpse generated a rare item!").as_deref(),
            Some("Ethangar")
        );
        assert_eq!(
            killer_of("Killed by Drudge Skulker.\nCorpse will decay in 56s").as_deref(),
            Some("Drudge Skulker")
        );
        assert_eq!(killer_of("Killed by ."), None);
        assert_eq!(killer_of("A plain corpse."), None);
    }

    #[test]
    fn rares_tinkered_imbued_retained_inscribed_notes_and_money_are_never_sold() {
        let plain = SellSafety {
            appraised: true,
            ..SellSafety::default()
        };
        assert_eq!(never_sell(&plain, item_type::MELEE_WEAPON), None);
        for (s, why) in [
            (
                SellSafety {
                    rare: true,
                    ..plain
                },
                NeverSell::Rare,
            ),
            (
                SellSafety {
                    tinkered: true,
                    ..plain
                },
                NeverSell::Tinkered,
            ),
            (
                SellSafety {
                    imbued: true,
                    ..plain
                },
                NeverSell::Imbued,
            ),
            (
                SellSafety {
                    retained: true,
                    ..plain
                },
                NeverSell::Retained,
            ),
            (
                SellSafety {
                    inscribed: true,
                    ..plain
                },
                NeverSell::Inscribed,
            ),
        ] {
            assert_eq!(never_sell(&s, item_type::MELEE_WEAPON), Some(why));
        }
        assert_eq!(
            never_sell(&plain, item_type::PROMISSORY_NOTE),
            Some(NeverSell::TradeNote)
        );
        assert_eq!(never_sell(&plain, item_type::MONEY), Some(NeverSell::Money));
        // A rare not appraised yet is known by its underlay.
        let unseen = SellSafety {
            rare: true,
            ..SellSafety::default()
        };
        assert_eq!(
            never_sell(&unseen, item_type::JEWELRY),
            Some(NeverSell::Rare)
        );
    }

    #[test]
    fn a_chest_is_fixed_in_place_and_never_house_storage_a_door_or_a_dropped_pack() {
        let chest = |name: &str, bits: u32, owner: Option<u32>| {
            let mut w = Weenie::new(ObjectId(0x7000_0001));
            w.pwd.name = name.to_owned();
            w.pwd.obj_type = item_type::CONTAINER;
            w.pwd.bitfield = bits;
            w.pwd.house_owner_iid = owner.map(ObjectId);
            w
        };
        let fixed = bitfield::STUCK | bitfield::OPENABLE;
        assert!(is_chest(&chest("Chest", fixed, None)));
        assert!(is_chest(&chest("Chest", fixed, Some(0))));
        assert!(
            !is_chest(&chest("Chest", fixed, Some(0x5000_0001))),
            "a house's"
        );
        assert!(!is_chest(&chest("Storage", fixed, None)));
        assert!(!is_chest(&chest("Large Storage Chest", fixed, None)));
        assert!(!is_chest(&chest("Wall Hook", fixed, None)));
        assert!(!is_chest(&chest("Hook", fixed, None)));
        assert!(
            !is_chest(&chest("Sack", bitfield::OPENABLE, None)),
            "a dropped pack"
        );
        assert!(!is_chest(&chest("Door", fixed | 0x1000, None)));
        assert!(!is_chest(&chest("Thomas", fixed | bitfield::VENDOR, None)));
    }

    #[test]
    fn auto_loot_toml_names_the_profile() {
        let (profile, why) = loot_profile("profile = \"Loot.utl\"\nfellows = true\n");
        assert_eq!(profile.as_deref(), Some("Loot.utl"));
        assert!(why.is_none());
        let (profile, why) = loot_profile("profile = [");
        assert!(profile.is_none() && why.is_some());
        assert_eq!(loot_profile(""), (None, None));
    }

    #[test]
    fn each_rule_action_becomes_the_engines_verdict() {
        assert_eq!(verdict_of(LootAction::NoLoot), Verdict::Leave);
        assert_eq!(verdict_of(LootAction::Keep), Verdict::Keep);
        assert_eq!(verdict_of(LootAction::Salvage), Verdict::Salvage);
        assert_eq!(verdict_of(LootAction::Sell), Verdict::Sell);
        assert_eq!(verdict_of(LootAction::Read), Verdict::Read);
        assert_eq!(verdict_of(LootAction::User(2)), Verdict::Read);
        assert_eq!(verdict_of(LootAction::KeepUpTo(4)), Verdict::KeepUpTo(4));
        assert_eq!(verdict_of(LootAction::KeepUpTo(-1)), Verdict::KeepUpTo(0));
    }

    #[test]
    fn the_looter_is_set_from_auto_loot_toml() {
        let (s, problems) = rynth_settings("");
        assert!(problems.is_empty());
        assert_eq!(s, pyreal_automation::RynthSettings::default());
        // An older file's looter pick is passed over: there is one looter.
        let (s, problems) = rynth_settings(
            "looter = \"pyreal\"\nrynth_loot_from = \"all corpses\"\nrynth_boost = true\n\
             rynth_range_max_yards = 15\nrynth_open_retry_ms = 2000\nrynth_own_corpse = 7",
        );
        assert_eq!(s.loot_from, pyreal_automation::LootFrom::AllCorpses);
        assert!(s.boost && s.own_corpse);
        assert!((s.range_max_yards - 15.0).abs() < f32::EPSILON);
        assert_eq!(s.open_retry, std::time::Duration::from_secs(2));
        assert_eq!(problems.len(), 1, "{problems:?}");
    }

    #[test]
    fn the_rynth_looter_keeps_what_a_players_own_action_matches_and_reads_only_scrolls() {
        use pyreal_client_model::{Weenie, World};
        use pyreal_primitives::ObjectId;
        use pyreal_rules::weenie::item_type;
        // A rule with no condition, by its action's code: 4 reads, 5 is the player's action 1.
        let profile = |action: i32| {
            crate::loot::Profile::read(&format!("UTL\r\n1\r\n1\r\nAny\r\n\r\n0;{action}\r\n"))
                .expect("reads")
        };
        let mut w = World::new();
        let id = ObjectId(5);
        let mut it = Weenie::new(id);
        it.pwd.name = "Opal".into();
        it.pwd.obj_type = item_type::GEM;
        it.valid = true;
        w.tables.weenies.insert(id, it);
        let ch = crate::loot::Character::default();
        let judge = |action| rynth_judgement(&profile(action), &w, &ch, id).verdict;
        assert_eq!(judge(5), Verdict::Keep);
        assert_eq!(judge(4), Verdict::Leave, "a Read rule on a gem");
        assert_eq!(judge(0), Verdict::Leave);
        assert_eq!(
            verdict_of(LootAction::User(1)),
            Verdict::Read,
            "Pyreal's own"
        );
    }

    /// A level VIII component is needed while a scroll made with it teaches an unknown spell.
    #[test]
    fn a_level_viii_component_is_needed_until_every_spell_made_with_it_is_known() {
        use super::{HookFrame, Looting};
        use pyreal_client_contract::{SkillEntry, SpellEntry};
        use pyreal_client_model::{cmd::CommandInterp, Qualities, World};
        use pyreal_protocol::types::qualities::SpellBookPage;

        const SPELLS: [(u32, &str, u32); 7] = [
            (1, "Strength Other I", 4),
            (4395, "Aura of Incantation of Blood Drinker Self", 3),
            (4491, "Incantation of Mana Depletion Other", 2),
            (4494, "Incantation of Mana Renewal Self", 2),
            (5032, "Incantation of Two Handed Combat Mastery Self", 4),
            (5082, "Incantation of Two Handed Combat Ineptitude Other", 4),
            (5183, "Aura of Incantation of Blood Drinker Self", 3),
        ];

        #[derive(Debug)]
        struct View(Vec<SkillEntry>);
        impl pyreal_client_contract::GameView for View {
            fn skills(&self) -> &[SkillEntry] {
                &self.0
            }
            fn spell(&self, id: u32) -> Option<SpellEntry> {
                let (id, name, school) = SPELLS.into_iter().find(|s| s.0 == id)?;
                Some(SpellEntry {
                    id,
                    name: name.into(),
                    icon: None,
                    school,
                    level: 8,
                    icon_power: 0,
                    display_order: 0,
                    bitfield: 0,
                    category: 0,
                })
            }
        }
        // Creature Enchantment, Item Enchantment and Life Magic, trained.
        let skill = |id| SkillEntry {
            id,
            name: String::new(),
            description: String::new(),
            icon: None,
            min_level: 0,
            sac: 2,
            level: 0,
            effective: 0,
            vitae: 0,
            formula: pyreal_client_contract::view::SkillBaseFormula::default(),
        };
        let view = View(vec![skill(31), skill(32), skill(33)]);
        let table = CommandInterp::new();
        let needs = |known: &[u32], component: &str| {
            let mut world = World::new();
            let book = known.iter().map(|s| (*s, SpellBookPage::default()));
            world.player = Some(ObjectId(1));
            let mut me = Weenie::new(ObjectId(1));
            me.valid = true;
            world.tables.weenies.insert(ObjectId(1), me);
            world.set_player_desc(Qualities {
                spell_book: Some(book.collect()),
                ..Default::default()
            });
            let frame = HookFrame::new(&view, &world, &table, 1.0, 1.0, &[], &[]);
            let need = Looting::viii_needs(&frame);
            need.get(component).copied().unwrap_or(0)
        };
        let mana = "Glyph of Mana Regeneration";
        assert_eq!(needs(&[], mana), 2);
        assert_eq!(needs(&[4494], mana), 1);
        assert_eq!(needs(&[4491, 4494], mana), 0);
        // The scroll of Blood Drinker Self teaches the later of the two spells of its name.
        assert_eq!(needs(&[], "Glyph of Strength"), 1);
        assert_eq!(needs(&[5183], "Glyph of Strength"), 0);
        assert_eq!(needs(&[], "Glyph of Two Handed Combat"), 2);
        assert_eq!(needs(&[5032, 5082], "Glyph of Two Handed Combat"), 0);
    }
}
