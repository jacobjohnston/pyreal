//! A copy of what a record needs of the world, taken a few objects a frame, so the record itself
//! is made on the writer's thread and no frame waits for it.
//!
//! The copy is a [`World`] with only the character's part in it, which [`super::record`] reads as
//! it would the whole one. Play goes on while it is taken, so it is done only once every item in
//! it has been looked at again, in one round with nothing changed, and found where it was copied.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pyreal_client_model::weenie::Weenie;
use pyreal_client_model::World;
use pyreal_primitives::ObjectId;
use serde_json::Value;

use super::Occasion;

/// The most items copied in one frame.
pub const COPIES: usize = 8;

/// Objects of the world looked through in one frame for a carried item no pack lists; the bucket
/// that reaches it is finished.
pub const SCANS: usize = 256;

/// The most copied items looked at again in one frame.
pub const CHECKS: usize = 64;

/// Rounds of looking again before the copy is taken as it is.
const ROUNDS: usize = 50;

/// What one frame's step did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Work {
    pub copied: usize,
    pub scanned: usize,
    pub checked: usize,
}

/// Where an item is and how much of it there is: what must hold still for a record to have
/// nothing twice.
#[derive(PartialEq)]
struct Stand(Option<ObjectId>, Option<ObjectId>, Option<u16>, Option<u16>);

fn stand(world: &World, id: ObjectId) -> Option<Stand> {
    let d = &world.weenie(id)?.pwd;
    Some(Stand(
        d.container_id,
        d.wielder_id,
        d.stack_size,
        d.structure,
    ))
}

/// What servers' windows keep of the character, by name.
pub type Parts = BTreeMap<String, Arc<Value>>;

/// A copy being taken for one record.
#[derive(Debug)]
pub struct Gather {
    pub occasion: Occasion,
    player: ObjectId,
    copy: World,
    parts: Parts,
    /// The items copied or about to be, and the same in the order they are looked at again.
    known: BTreeSet<ObjectId>,
    order: Vec<ObjectId>,
    /// How many of `order` are copied.
    copied: usize,
    /// The next bucket of the world's objects to look through.
    bucket: usize,
    /// How much of the character itself is copied.
    character: u8,
    /// The next item to look at again, how many in a row were as copied, and how many in all.
    next: usize,
    same: usize,
    checked: usize,
}

impl Gather {
    /// A copy of the character in `world` to take; `None` with none there.
    #[must_use]
    pub fn new(world: &World, occasion: Occasion) -> Option<Self> {
        let player = world.player?;
        world.weenie(player)?;
        let mut copy = World::new();
        copy.player = Some(player);
        Some(Self {
            occasion,
            player,
            copy,
            parts: Parts::new(),
            known: BTreeSet::from([player]),
            order: Vec::new(),
            copied: 0,
            bucket: 0,
            character: 0,
            next: 0,
            same: 0,
            checked: 0,
        })
    }

    /// The whole copy at once, for a character on its way out.
    #[must_use]
    pub fn whole(world: &World, parts: &Parts, occasion: Occasion) -> Option<(World, Parts)> {
        let mut g = Self::new(world, occasion)?;
        g.follow(world, parts);
        while !g.filled(world) {
            g.fill(world);
        }
        Some(g.done())
    }

    /// The copy, and the parts that go with it.
    #[must_use]
    pub fn done(self) -> (World, Parts) {
        (self.copy, self.parts)
    }

    /// One frame's work. Whether the copy is done, as `world` is now.
    pub fn step(&mut self, world: &World, parts: &Parts) -> (Work, bool) {
        if self.follow(world, parts) {
            self.same = 0;
        }
        if !self.filled(world) {
            return (self.fill(world), false);
        }
        let mut work = Work::default();
        while self.same < self.order.len() && work.checked < CHECKS && work.copied < COPIES {
            let id = self.order[self.next % self.order.len()];
            self.next += 1;
            work.checked += 1;
            if stand(world, id) == stand(&self.copy, id) {
                self.same += 1;
            } else {
                self.copy_object(world, id);
                work.copied += 1;
                self.same = 0;
            }
        }
        self.checked += work.checked;
        let done = self.same >= self.order.len() || self.checked > ROUNDS * self.order.len();
        (work, done)
    }

    /// Take the packs' lists and the parts as they are now, and any item new in them to be copied.
    /// Whether anything had changed.
    fn follow(&mut self, world: &World, parts: &Parts) -> bool {
        let mut changed = self.follow_pack(world, self.player);
        let packs = world.inventory(self.player).map(|i| &i.containers);
        for pack in packs.into_iter().flatten() {
            changed |= self.follow_pack(world, *pack);
        }
        let same = |(name, part): (&String, &Arc<Value>)| {
            self.parts.get(name).is_some_and(|p| Arc::ptr_eq(p, part))
        };
        if self.parts.len() != parts.len() || !parts.iter().all(same) {
            self.parts.clone_from(parts);
            for part in parts.values() {
                let items = part.get("items").and_then(Value::as_array);
                for i in items.into_iter().flatten() {
                    let id = i.get("id").and_then(Value::as_u64);
                    if let Some(id) = id.and_then(|id| u32::try_from(id).ok()) {
                        self.add(ObjectId(id));
                    }
                }
            }
            changed = true;
        }
        changed
    }

    fn follow_pack(&mut self, world: &World, pack: ObjectId) -> bool {
        let now = world.inventory(pack);
        if now == self.copy.inventory(pack) {
            return false;
        }
        let Some(now) = now else {
            self.copy.tables.inventories.remove(pack);
            return true;
        };
        let worn = now.placements.iter().map(|p| &p.iid);
        for id in now.items.iter().chain(&now.containers).chain(worn) {
            self.add(*id);
        }
        self.copy.tables.inventories.insert(pack, now.clone());
        true
    }

    fn add(&mut self, id: ObjectId) {
        if self.known.insert(id) {
            self.order.push(id);
        }
    }

    /// Everything known of is copied, though it may have changed since.
    fn filled(&self, world: &World) -> bool {
        self.copied == self.order.len()
            && self.bucket >= world.tables.weenies.num_buckets()
            && self.character >= 3
    }

    /// The next of what is not copied yet: items, then a look through the world for more, then
    /// the character.
    fn fill(&mut self, world: &World) -> Work {
        let mut work = Work::default();
        if self.copied < self.order.len() {
            while work.copied < COPIES && self.copied < self.order.len() {
                self.copy_object(world, self.order[self.copied]);
                self.copied += 1;
                work.copied += 1;
            }
            return work;
        }
        let weenies = &world.tables.weenies;
        if self.bucket < weenies.num_buckets() {
            while work.scanned < SCANS && self.bucket < weenies.num_buckets() {
                for (id, w) in weenies.bucket(self.bucket) {
                    work.scanned += 1;
                    let held = w.pwd.container_id.or(w.pwd.wielder_id).is_some();
                    if held && !self.known.contains(&id) && world.top_owner(id) == self.player {
                        self.add(id);
                    }
                }
                self.bucket += 1;
            }
            return work;
        }
        match self.character {
            0 => self.copy_object(world, self.player),
            1 => self.copy.player_system = world.player_system.clone(),
            _ => {
                self.copy
                    .magic
                    .spell_table
                    .clone_from(&world.magic.spell_table);
                self.copy.allegiance = world.allegiance.clone();
                self.copy.fellowship.clone_from(&world.fellowship);
                self.copy.house.clone_from(&world.house);
                self.copy.contracts = world.contracts.clone();
            }
        }
        self.character += 1;
        work
    }

    /// `id` as `world` has it now, with its assessment.
    fn copy_object(&mut self, world: &World, id: ObjectId) {
        match world.weenie(id) {
            Some(w) => {
                let mut copy = Weenie::new(id);
                copy.pwd = w.pwd.clone();
                copy.qualities.clone_from(&w.qualities);
                self.copy.tables.weenies.insert(id, copy);
            }
            None => {
                self.copy.tables.weenies.remove(id);
            }
        }
        world.appraisal.copy_answer(id, &mut self.copy.appraisal);
    }
}
