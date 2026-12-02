//! Auto-Loot's and Auto-Sell's share of the client world: the inventory the engine reads, built
//! from the object model once a tick, with the player's marks, the loot profile's verdict on each
//! item (a few judged a frame, each kept until the item changes), the corpses of the character's
//! own kills told apart by object id, and the vendors in sight.

use std::collections::{BTreeMap, HashMap};

use pyreal_automation::{
    Bag, Combine, Container, Inventory, Judgement, LootSettings, Mark, Pack, Restock, SellSettings,
    Shop, Source, Thing, Vendor, Verdict, Ware,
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

/// A creature's death the fights' events told, waiting for its corpse.
#[derive(Debug, Clone)]
struct Death {
    name: String,
    place: Option<Position>,
    at: f64,
    /// The character's own kill.
    own: bool,
}

/// What an item's verdict was judged on: it is judged again when any of these change.
type Stamp = (u32, u32, u64);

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
    /// Each corpse's source, decided when it is first seen; `None` for one not to loot.
    corpses: BTreeMap<ObjectId, Option<Source>>,
    /// Items still to judge at the last build.
    pub backlog: usize,
    /// Items judged at the last build.
    pub judged: usize,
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
                self.profile_error =
                    Some(format!("{name} was not found in the automation folder."));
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
            let stamp: Stamp = (w.pwd.wcid, stack, world.appraisal.delivery(id));
            let judgement = match self.verdicts.get(&id) {
                Some((s, j)) if *s == stamp => Some(j.clone()),
                _ if is_pack || worn => Some(Judgement {
                    verdict: Verdict::Leave,
                    rule: None,
                }),
                _ if budget == 0 => {
                    backlog += 1;
                    None
                }
                _ => {
                    budget -= 1;
                    judged += 1;
                    let j = self.judge(frame, &ch, id);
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
                    sellable: !attuned && !worn,
                    attuned,
                    bonded: crate::reads::int(world, id, BONDED).unwrap_or(0) == 1,
                    icon: w.pwd.icon_id,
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

    /// The corpses and chests near by, and the vendors in sight: a corpse that appears where a
    /// creature the fights' events told dead lay is that death's, the character's own kill or
    /// another's; one of the character's own name is its own.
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
        let fellowship = frame.view.fellowship().is_some();
        let mine = world
            .weenie(me)
            .map(|w| format!("{CORPSE_OF}{}", w.pwd.name));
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
                let source = match self.corpses.get(&id) {
                    _ if mine.as_deref() == Some(w.pwd.name.as_str()) => Some(Source::Mine),
                    Some(s) => *s,
                    None => {
                        let s = Self::source_of(&mut self.deaths, &w.pwd.name, &at, fellowship);
                        self.corpses.insert(id, s);
                        s
                    }
                };
                if let Some(source) = source {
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
                    });
                }
            } else if bits & bitfield::VENDOR != 0 {
                vendors.push(Vendor {
                    id: id.0,
                    name: w.pwd.name.clone(),
                    distance: metres,
                    place: Some(place_of(&at)),
                });
            } else if ty & item_type::CONTAINER != 0 {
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
    /// fellow's; each death claims one corpse.
    fn source_of(
        deaths: &mut BTreeMap<ObjectId, Death>,
        name: &str,
        at: &Position,
        fellowship: bool,
    ) -> Option<Source> {
        let of = name.strip_prefix(CORPSE_OF)?;
        let (id, own) = deaths
            .iter()
            .filter(|(_, d)| d.name == of)
            .filter_map(|(id, d)| {
                let m = pyreal_primitives::position::distance(d.place.as_ref()?, at);
                (m <= CORPSE_NEAR).then_some((*id, d.own, m))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)))
            .map(|(id, own, _)| (id, own))?;
        deaths.remove(&id);
        if own {
            Some(Source::Own)
        } else {
            fellowship.then_some(Source::Fellow)
        }
    }

    /// The fights' kills, each with where its creature lay, to match its corpse.
    pub fn note_kills(&mut self, events: &[pyreal_plugin_api::CombatEvent], frame: &HookFrame<'_>) {
        for e in events {
            if let pyreal_plugin_api::CombatEvent::Kill { id, name, own } = e {
                let id = ObjectId(*id);
                self.deaths.insert(
                    id,
                    Death {
                        name: name.clone(),
                        place: frame.places.object(id),
                        at: frame.local_time,
                        own: *own,
                    },
                );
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

    /// The profile's verdict on `item`.
    fn judge(
        &self,
        frame: &HookFrame<'_>,
        ch: &crate::loot::Character,
        item: ObjectId,
    ) -> Judgement {
        let Some((_, profile)) = &self.profile else {
            return Judgement {
                verdict: Verdict::Leave,
                rule: None,
            };
        };
        let mut ch = ch.clone();
        for s in crate::reads::spells(frame.world, item) {
            if let Some(e) = frame.view.spell(s) {
                ch.spell_names.insert(s, e.name);
            }
        }
        if profile.needs_appraisal(frame.world, &ch, item) {
            return Judgement {
                verdict: Verdict::Appraise,
                rule: None,
            };
        }
        match profile.classify(frame.world, &ch, item) {
            Some(rule) => Judgement {
                verdict: verdict_of(rule.action),
                rule: Some(rule.name.clone()),
            },
            None => Judgement {
                verdict: Verdict::Leave,
                rule: None,
            },
        }
    }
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
/// `fellows`, `chests`, `range`, `salvage`, `combine_bags` and `tidy`.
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
    s.chests = flag("chests", s.chests);
    s.salvage = flag("salvage", s.salvage);
    s.combine_bags = flag("combine_bags", s.combine_bags);
    s.tidy = flag("tidy", s.tidy);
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

/// Auto-Sell's settings, from `auto-sell.toml`: `junk`, `profile`, `free_slots`,
/// `burden_percent`, `vendor`, and `[[restock]]` rows of `name` and `count`.
#[must_use]
pub fn sell_settings(text: &str) -> (SellSettings, Option<String>) {
    let mut s = SellSettings::default();
    let doc: toml::Table = match text.parse() {
        Ok(d) => d,
        Err(e) => return (s, Some(format!("auto-sell.toml could not be read: {e}"))),
    };
    let flag = |k: &str, d: bool| doc.get(k).and_then(toml::Value::as_bool).unwrap_or(d);
    let int = |k: &str| doc.get(k).and_then(toml::Value::as_integer);
    s.junk = flag("junk", s.junk);
    s.profile = flag("profile", s.profile);
    if let Some(n) = int("free_slots") {
        s.free_slots = u32::try_from(n.clamp(0, 100)).unwrap_or(2);
    }
    if let Some(n) = int("burden_percent") {
        s.burden_percent = u32::try_from(n.clamp(0, 300)).unwrap_or(0);
    }
    s.vendor = doc
        .get("vendor")
        .and_then(toml::Value::as_str)
        .map(str::to_owned);
    if let Some(rows) = doc.get("restock").and_then(toml::Value::as_array) {
        for r in rows.iter().filter_map(toml::Value::as_table) {
            if let (Some(name), Some(count)) = (
                r.get("name").and_then(toml::Value::as_str),
                r.get("count").and_then(toml::Value::as_integer),
            ) {
                s.restock.push(Restock {
                    name: name.to_owned(),
                    count: u32::try_from(count.clamp(0, 10_000)).unwrap_or(0),
                });
            }
        }
    }
    (s, None)
}

#[cfg(test)]
mod tests {
    use super::{loot_settings, sell_settings, verdict_of};
    use crate::loot::LootAction;
    use pyreal_automation::{Restock, Verdict};

    #[test]
    fn auto_loot_toml_names_the_profile_and_the_options_and_keeps_the_rest_by_default() {
        let (s, profile, why) = loot_settings(
            "profile = \"Loot.utl\"\nfellows = true\nchests = true\nrange = 35\nsalvage = false\n",
        );
        assert_eq!(profile.as_deref(), Some("Loot.utl"));
        assert!(why.is_none());
        assert!(s.fellows && s.chests && !s.salvage && s.combine_bags && s.tidy);
        assert!((s.range - 35.0).abs() < f32::EPSILON);
        // A range past what is sensible is held to 60 metres.
        let (s, _, _) = loot_settings("range = 900\n");
        assert!((s.range - 60.0).abs() < f32::EPSILON);
        let (s, profile, why) = loot_settings("profile = [");
        assert!(profile.is_none() && why.is_some());
        assert!(!s.fellows && s.salvage);
    }

    #[test]
    fn auto_sell_toml_reads_its_options_and_restock_list() {
        let (s, why) = sell_settings(
            "junk = true\nprofile = false\nfree_slots = 5\nburden_percent = 150\nvendor = \"Agnes the Grocer\"\n[[restock]]\nname = \"Mana Charge\"\ncount = 5\n[[restock]]\nname = \"Healing Kit\"\n",
        );
        assert!(why.is_none());
        assert!(s.junk && !s.profile);
        assert_eq!((s.free_slots, s.burden_percent), (5, 150));
        assert_eq!(s.vendor.as_deref(), Some("Agnes the Grocer"));
        // A row with no count is left out.
        assert_eq!(
            s.restock,
            [Restock {
                name: "Mana Charge".into(),
                count: 5
            }]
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
