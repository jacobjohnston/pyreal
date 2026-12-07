//! Auto-Loot's and Auto-Sell's share of the client world: the inventory the engine reads, built
//! from the object model once a tick, with the player's marks, the loot profile's verdict on each
//! item (a few judged a frame, each kept until the item changes), what keeps an item from ever
//! being sold, the corpses of the character's own kills told apart by object id, the chests (never
//! house storage or a dropped pack), and the vendors in sight.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use pyreal_automation::{
    Bag, Combine, Container, Inventory, Judgement, LootSettings, Mark, NeverSell, Pack, Shop,
    Source, Thing, Vendor, Verdict, Ware,
};
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_primitives::{ObjectId, Position};
use pyreal_rules::weenie::{bitfield, item_type};

use crate::loot::{LootAction, Profile};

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
/// The public bitfield's door flag.
const BF_DOOR: u32 = 0x0000_1000;
/// Boolean property 3, `Locked`, which a chest's appraisal carries.
const LOCKED: u32 = 3;
/// String property 16, the long description, where a corpse names its killer.
const LONG_DESC: u32 = 16;
/// What a corpse's description says when it generated a rare.
const RARE_CORPSE: &str = "generated a rare item";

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
type Stamp = (u32, u32, u64, usize);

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
    verdicts: HashMap<ObjectId, (Stamp, Judgement)>,
    /// The player's marks by item id, from the interface.
    marks: BTreeMap<u32, Mark>,
    /// Deaths by the creature's id, each waiting for its corpse.
    deaths: BTreeMap<ObjectId, Death>,
    /// Each corpse's source as its death told it, decided when it is first seen.
    corpses: BTreeMap<ObjectId, Source>,
    /// Items still to judge at the last build.
    pub backlog: usize,
    /// Items judged at the last build.
    pub judged: usize,
    /// How long the last build took.
    pub took: std::time::Duration,
    /// Builds since the session began.
    pub builds: u64,
    /// The level VIII spells by id with their recipes, once the spell table answers.
    viii: Option<Vec<(u32, &'static crate::loot::viii::Recipe)>>,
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
            inv.burden = u32::try_from(q.inq_int(ENCUMBRANCE_VAL).max(0)).unwrap_or(0);
            let strength = pyreal_rules::attributes::inq_attribute(q, 1, false)
                .map_or(10, |s| i32::try_from(s).unwrap_or(i32::MAX));
            let cap = pyreal_rules::burden::encumbrance_capacity_in(
                strength,
                q.inq_int(AUG_CARRYING_CAPACITY),
                &world.world_rules,
            );
            inv.capacity = u32::try_from(cap.max(0)).unwrap_or(0);
            inv.coins = u64::try_from(q.inq_int(COIN_VALUE).max(0)).unwrap_or(0);
        }
        // Marks on carried items also mark items of their class and name elsewhere.
        let mut by_kind: BTreeMap<(u32, String), Mark> = BTreeMap::new();
        for (id, m) in &self.marks {
            if let Some(w) = world.weenie(ObjectId(*id)) {
                by_kind.insert((w.pwd.wcid, w.pwd.name.clone()), *m);
            }
        }
        let ch = self.matcher_character(frame);
        let viii = self.viii_needs(frame);
        let known = world
            .player_qualities()
            .and_then(|q| q.spell_book.as_ref())
            .map_or(0, std::collections::BTreeMap::len);
        let mut budget = JUDGE_PER_FRAME;
        let mut backlog = 0;
        let mut judged = 0;
        // The open container's items first: looting waits on them.
        let open = world.ground_object;
        let mut ids: Vec<(ObjectId, bool)> = Vec::new();
        if let Some(c) = open {
            if let Some(contents) = world.inventory(c) {
                ids.extend(
                    contents
                        .items
                        .iter()
                        .chain(&contents.containers)
                        .map(|i| (*i, false)),
                );
            }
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
            let stamp: Stamp = (w.pwd.wcid, stack, world.appraisal.delivery(id), known);
            let unknown_spell = pyreal_client_model::inventory::scrolls::scroll_spell(&w.pwd)
                .filter(|s| world.knows_spell(*s) == Some(false));
            let learn = learn_of(frame, &w.pwd);
            let viii_need = viii.get(w.pwd.name.as_str()).copied();
            let facts = ItemFacts {
                unknown_spell: unknown_spell.is_some(),
                learnable: learn.is_some(),
                viii_needed: viii_need.is_some_and(|n| n > 0),
            };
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
                    key: w.pwd.obj_type & item_type::KEY != 0
                        && w.pwd.bitfield & bitfield::LOCKPICK == 0,
                },
            );
            if w.pwd.obj_type & item_type::TINKERING_TOOL != 0
                && container != 0
                && inv.salvage_tool.is_none()
            {
                inv.salvage_tool = Some(id.0);
            }
        }
        self.verdicts.retain(|id, _| inv.items.contains_key(&id.0));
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
    /// kill or another's. One of the character's own name, killed by another, is its own.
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
        let mut containers = Vec::new();
        let mut vendors = Vec::new();
        for (id, w) in world.tables.weenies.iter() {
            if id == me || w.pwd.container_id.is_some() || w.pwd.wielder_id.is_some() {
                continue;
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
                let described = world.appraisal.get(id).is_some();
                let desc = crate::reads::string(world, id, LONG_DESC).unwrap_or_default();
                let killer = killer_of(&desc);
                let by_me = killer.is_some() && killer.as_deref() == my_name.as_deref();
                let by_fellow = killer.as_deref().is_some_and(|k| {
                    fellows
                        .as_ref()
                        .is_some_and(|f| f.members.iter().any(|m| bare_name(&m.name) == k))
                });
                let guess = *self.corpses.entry(id).or_insert_with(|| {
                    Self::source_of(&mut self.deaths, id, &w.pwd.name, &at, fellowship)
                });
                let source = if mine.as_deref() == Some(w.pwd.name.as_str()) && !by_me {
                    Source::Mine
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
                    place: Some(place_of(&at)),
                    use_radius: w.pwd.use_radius,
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
                    place: Some(place_of(&at)),
                    use_radius: w.pwd.use_radius,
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
    fn matcher_character(&self, frame: &HookFrame<'_>) -> crate::loot::Character {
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
        let viii = self.viii_needs(frame);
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
        let mut items = Vec::new();
        for (id, place) in &places {
            let Some(w) = world.weenie(*id) else { continue };
            items.push(TestedItem {
                id: id.0,
                name: w.pwd.name.clone(),
                place: place.clone(),
                decided: profile.decide(world, &char_for(*id), *id),
            });
        }
        let focus = focus.and_then(|id| {
            let w = world.weenie(id)?;
            let c = char_for(id);
            Some(FocusTest {
                id: id.0,
                name: w.pwd.name.clone(),
                appraised: world.appraisal.get(id).is_some(),
                decided: profile.decide(world, &c, id),
                reqs: profile.check(world, &c, id),
            })
        });
        (items, focus)
    }

    /// The profile's verdict on `item`; for a Sell verdict, also whether it is sure and whether a
    /// Keep rule may keep the item.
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
        if profile.needs_appraisal(frame.world, &ch, item) {
            return Judgement::new(Verdict::Appraise, None);
        }
        let Some(rule) = profile.classify(frame.world, &ch, item) else {
            return Judgement::new(Verdict::Leave, None);
        };
        let mut j = Judgement::new(verdict_of(rule.action), Some(rule.name.clone()));
        if j.verdict == Verdict::Sell {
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
    /// How many of each level VIII component the spells the character doesn't know, in schools
    /// it has trained, need: one of its quill, ink and glyph each. Empty in a world from before
    /// Ancient Powers (no aetheria either), and before the spell table answers.
    fn viii_needs(&mut self, frame: &HookFrame<'_>) -> BTreeMap<&'static str, u32> {
        use pyreal_client_runtime::scroll_learning::school_skill;
        let mut need = BTreeMap::new();
        let world = frame.world;
        let view = frame.view;
        if !world.era_features.aetheria {
            return need;
        }
        if self.viii.is_none() {
            // The spell table answers for Strength Other I once it is read.
            if view.spell(1).is_none() {
                return need;
            }
            self.viii = Some(
                crate::loot::viii::RECIPES
                    .iter()
                    .filter_map(|r| Some((*view.spells_named(r.spell).first()?, r)))
                    .collect(),
            );
        }
        let skills = view.skills();
        for (id, r) in self.viii.iter().flatten() {
            let trained = view
                .spell(*id)
                .and_then(|s| school_skill(s.school))
                .is_some_and(|k| skills.iter().any(|s| s.id == k && s.sac >= 2));
            if trained && world.knows_spell(*id) == Some(false) {
                for c in [r.quill, r.ink, r.glyph] {
                    *need.entry(c).or_insert(0) += 1;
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

/// Auto-Loot's settings and its profile's file name, from `auto-loot.toml`: `profile`,
/// `fellows`, `all_corpses`, `own_corpse`, `chests`, `range`, `combine_bags`, `tidy`, `reserve`,
/// `learn_spells`, `boost` and `loot_from` (my kills, fellowship or all corpses).
#[must_use]
pub fn loot_settings(text: &str) -> (LootSettings, Option<String>, Option<String>) {
    let mut s = LootSettings::default();
    let doc: toml::Table = match text.parse() {
        Ok(d) => d,
        Err(e) => {
            return (
                s,
                None,
                Some(format!("auto-loot.toml could not be read: {e}")),
            )
        }
    };
    let flag = |k: &str, d: bool| doc.get(k).and_then(toml::Value::as_bool).unwrap_or(d);
    s.fellows = flag("fellows", s.fellows);
    s.all_corpses = flag("all_corpses", s.all_corpses);
    s.own_corpse = flag("own_corpse", s.own_corpse);
    s.learn_spells = flag("learn_spells", s.learn_spells);
    s.boost = flag("boost", s.boost);
    // Loot From, by name, over the two switches.
    if let Some(v) = doc.get("loot_from").and_then(toml::Value::as_str) {
        s.set_loot_from(v);
    }
    s.chests = flag("chests", s.chests);
    s.combine_bags = flag("combine_bags", s.combine_bags);
    s.tidy = flag("tidy", s.tidy);
    let whole = |k: &str, lo: i64, hi: i64| {
        doc.get(k)
            .and_then(toml::Value::as_integer)
            .map(|v| u64::try_from(v.clamp(lo, hi)).unwrap_or(0))
    };
    if let Some(n) = whole("chest_reset_seconds", 5, 600) {
        s.chest_reset = Duration::from_secs(n);
    }
    if let Some(n) = whole("empty_wait_ms", 500, 10_000) {
        s.open_wait = Duration::from_millis(n);
    }
    if let Some(n) = whole("assess_wait_ms", 500, 10_000) {
        s.appraisal_wait = Duration::from_millis(n);
    }
    if let Some(n) = whole("open_retry_ms", 1000, 60_000) {
        s.open_retry = Duration::from_millis(n);
    }
    if let Some(m) = doc
        .get("walk_within")
        .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
        .filter(|m| m.is_finite())
    {
        #[allow(clippy::cast_possible_truncation)]
        let m = m.clamp(0.5, 20.0) as f32;
        s.walk_within = m;
    }
    if let Some(n) = doc.get("reserve").and_then(toml::Value::as_integer) {
        s.reserve = u32::try_from(n.clamp(0, 10)).unwrap_or(2);
    }
    if let Some(r) = doc
        .get("range")
        .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
    {
        #[allow(clippy::cast_possible_truncation)]
        let r = r.clamp(1.0, 60.0) as f32;
        s.range = r;
    }
    let profile = doc
        .get("profile")
        .and_then(toml::Value::as_str)
        .map(str::to_owned);
    (s, profile, None)
}

#[cfg(test)]
mod tests {
    use super::{is_chest, loot_settings, never_sell, verdict_of};
    use crate::loot::LootAction;
    use pyreal_automation::{NeverSell, Verdict};
    use pyreal_client_contract::SellSafety;
    use pyreal_client_model::Weenie;
    use pyreal_primitives::ObjectId;
    use pyreal_rules::weenie::{bitfield, item_type};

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
    fn auto_loot_toml_names_the_profile_and_the_options_and_keeps_the_rest_by_default() {
        let (s, profile, why) = loot_settings(
            "profile = \"Loot.utl\"\nfellows = true\nchests = true\nrange = 35\nsalvage = false\n",
        );
        assert_eq!(profile.as_deref(), Some("Loot.utl"));
        assert!(why.is_none());
        // An older file's salvage switch is passed over: salvaging follows the profile.
        assert!(s.fellows && s.chests && s.combine_bags && s.tidy);
        assert!((s.range - 35.0).abs() < f32::EPSILON);
        // A range past what is sensible is held to 60 metres.
        let (s, _, _) = loot_settings("range = 900\n");
        assert!((s.range - 60.0).abs() < f32::EPSILON);
        let (s, profile, why) = loot_settings("profile = [");
        assert!(profile.is_none() && why.is_some());
        assert!(!s.fellows);
        assert!(!s.all_corpses && s.own_corpse && s.reserve == 2 && s.learn_spells);
        let (s, _, _) = loot_settings("all_corpses = true\nown_corpse = false\nreserve = 4\n");
        assert!(s.all_corpses && !s.own_corpse && s.reserve == 4);
    }

    #[test]
    fn auto_loot_toml_reads_loot_from_by_name() {
        let from = |text: &str| {
            let (s, _, why) = loot_settings(text);
            assert!(why.is_none());
            (s.fellows, s.all_corpses)
        };
        assert_eq!(from("loot_from = \"fellowship\"\n"), (true, false));
        assert_eq!(from("loot_from = \"All Corpses\"\n"), (true, true));
        assert_eq!(
            from("fellows = true\nloot_from = \"my kills\"\n"),
            (false, false)
        );
        // A name it doesn't know leaves the switches as they are.
        assert_eq!(
            from("fellows = true\nloot_from = \"friends\"\n"),
            (true, false)
        );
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
}
