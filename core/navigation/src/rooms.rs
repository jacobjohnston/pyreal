//! Rooms: a dungeon's walkable floor split into rooms a patrol visits, and which rooms join.
//!
//! A room is a set of the region's patches on about one floor, near enough to its first patch
//! that a character standing at its middle sees most of it. Rooms are grown in walking order from
//! the patch the patrol starts on, so a room never spans two floors a stair joins and the rooms
//! a body can't walk to are left out. Two rooms join where a place of one steps into the other,
//! and, given the region's drops off its ledges ([`RoomBuild::with_drops`]), one leads to another
//! it drops into: so the rooms below a landing a portal sets the body down on are rooms too.
//!
//! The graph is built a slice at a time, as the region is ([`RoomBuild::advance`]): a unit of work
//! is a place of a patch read, a place on a patch's rim looked out from, or a patch put in a room.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use pyreal_primitives::{CellId, Position, Vec3};

use crate::region::Region;
use crate::vmath::{dist, dist_xy};

/// How far a room reaches from its first patch's middle, across, metres.
pub const ROOM_REACH: f32 = 12.0;

/// How far a room's floor may rise or fall from its first patch's, metres.
pub const ROOM_RISE: f32 = 2.5;

/// The least floor a room keeps, square metres; a smaller one is folded into a neighbour.
pub const ROOM_LEAST: f32 = 6.0;

/// One room.
#[derive(Debug, Clone, PartialEq)]
pub struct Room {
    /// The place to stand nearest the room's middle.
    pub centre: Position,
    /// The interior cells its floor lies in, in id order.
    pub cells: Vec<CellId>,
    /// Its walkable floor, square metres.
    pub area: f32,
    /// How far its floor rises from its lowest patch to its highest, metres.
    pub rise: f32,
    /// The rooms a body steps into from it, in index order.
    pub neighbours: Vec<u32>,
}

/// A dungeon's rooms, as a patrol visits them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RoomGraph {
    pub rooms: Vec<Room>,
    /// The room the build started from.
    pub start: u32,
}

impl RoomGraph {
    /// How many rooms.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rooms.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rooms.is_empty()
    }

    /// The room `p` stands in: of the rooms whose cells hold its cell, the one with the nearest
    /// middle; `None` in a cell no room holds.
    #[must_use]
    pub fn room_at(&self, p: &Position) -> Option<u32> {
        let mut best: Option<(f32, u32)> = None;
        for (i, r) in self.rooms.iter().enumerate() {
            if r.cells.binary_search(&p.cell).is_err() {
                continue;
            }
            let d = dist(r.centre.frame.origin, p.frame.origin);
            if best.is_none_or(|(b, _)| d < b) {
                best = Some((d, u32::try_from(i).unwrap_or(u32::MAX)));
            }
        }
        best.map(|(_, i)| i)
    }

    /// Steps through joined rooms from `from` to every room, by index; `u32::MAX` for one no
    /// step reaches.
    #[must_use]
    pub fn hops(&self, from: u32) -> Vec<u32> {
        let mut out = vec![u32::MAX; self.rooms.len()];
        let Some(first) = out.get_mut(from as usize) else {
            return out;
        };
        *first = 0;
        let mut queue = VecDeque::from([from]);
        while let Some(i) = queue.pop_front() {
            let next = out[i as usize] + 1;
            for &j in &self.rooms[i as usize].neighbours {
                if out[j as usize] == u32::MAX {
                    out[j as usize] = next;
                    queue.push_back(j);
                }
            }
        }
        out
    }
}

/// Why a dungeon has no rooms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NoRooms {
    /// The region is the outdoors, which has no rooms.
    #[error("the outdoors has no rooms")]
    Outdoors,
    /// Nowhere near the start can the body stand.
    #[error("no place to stand near the start")]
    NoStart,
}

impl NoRooms {
    /// The word a caller is told: `outdoors` or `no_place`.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Outdoors => "outdoors",
            Self::NoStart => "no_place",
        }
    }
}

/// What a patch adds to a room.
#[derive(Debug, Clone, Default)]
struct Tally {
    /// Its middle, in region space.
    middle: Vec3,
    /// Its place nearest the middle.
    place: u32,
    /// The cells its places lie in.
    cells: Vec<CellId>,
    area: f32,
}

#[derive(Debug)]
enum Phase {
    /// Tallying patch `next`.
    Tally { next: u32 },
    /// Looking out from the rim of patch `next`, from rim column `col`.
    Join { next: u32, col: usize },
    /// Growing rooms in walking order.
    Grow,
    /// Folding the small rooms and finishing.
    Finish,
}

/// A room graph being built over a region, a slice at a time.
#[derive(Debug)]
pub struct RoomBuild {
    serial: u64,
    start: u32,
    phase: Phase,
    tallies: Vec<Tally>,
    joins: Vec<BTreeSet<u32>>,
    /// The patches each patch drops into off a ledge: one way.
    drops: Vec<BTreeSet<u32>>,
    /// The patches in walking order from the start, and how far the walk has got.
    order: Vec<u32>,
    /// Each patch's room.
    room_of: Vec<u32>,
    rooms: Vec<Vec<u32>>,
}

impl RoomBuild {
    /// Start building the rooms of `region`, the patrol starting at `start`.
    ///
    /// # Errors
    /// [`NoRooms`] says why there are none: the region is the outdoors, or there is nowhere to
    /// stand near the start.
    pub fn new(region: &Region, start: &Position) -> Result<Self, NoRooms> {
        if region.window().is_some() {
            return Err(NoRooms::Outdoors);
        }
        let place = region.nearest_place(start, 4.0).ok_or(NoRooms::NoStart)?;
        let start = region.patch_of(place).ok_or(NoRooms::NoStart)?;
        let n = region.patches.len();
        Ok(Self {
            serial: region.serial,
            start,
            phase: Phase::Tally { next: 0 },
            tallies: vec![Tally::default(); n],
            joins: vec![BTreeSet::new(); n],
            drops: vec![BTreeSet::new(); n],
            order: Vec::new(),
            room_of: vec![u32::MAX; n],
            rooms: Vec::new(),
        })
    }

    /// The drops off the region's ledges, by the place a body stands at and the places it lands
    /// on: a room leads to the rooms it drops into, one way.
    #[must_use]
    pub fn with_drops(
        mut self,
        region: &Region,
        drops: &std::collections::BTreeMap<u32, Vec<u32>>,
    ) -> Self {
        for (&ledge, lands) in drops {
            let Some(p) = region.patch_of(ledge) else {
                continue;
            };
            for &land in lands {
                if let Some(q) = region.patch_of(land).filter(|&q| q != p) {
                    if let Some(d) = self.drops.get_mut(p as usize) {
                        d.insert(q);
                    }
                }
            }
        }
        self
    }

    /// The region's serial number the build is over.
    #[must_use]
    pub const fn serial(&self) -> u64 {
        self.serial
    }

    /// Work on the build for up to `budget` units, taking what is spent; the graph once it is
    /// done.
    pub fn advance(&mut self, region: &Region, budget: &mut u64) -> Option<RoomGraph> {
        let n = u32::try_from(region.patches.len()).unwrap_or(0);
        while *budget > 0 {
            match &mut self.phase {
                Phase::Tally { next } => {
                    if *next >= n {
                        self.phase = Phase::Join { next: 0, col: 0 };
                        continue;
                    }
                    let p = *next;
                    let t = tally(region, p);
                    *budget = budget.saturating_sub(t.columns.max(1));
                    self.tallies[p as usize] = t.tally;
                    *next += 1;
                }
                Phase::Join { next, col } => {
                    if *next >= n {
                        self.order = walking_order(&self.joins, &self.drops, self.start);
                        self.phase = Phase::Grow;
                        continue;
                    }
                    let p = *next;
                    let patch = region.patches[p as usize];
                    let rim: Vec<(i32, i32)> = patch.rim().collect();
                    while *col < rim.len() && *budget > 0 {
                        let (ix, iy) = rim[*col];
                        *col += 1;
                        *budget -= 1;
                        let Some(i) = region.patch_place(p, ix, iy) else {
                            continue;
                        };
                        for j in region.neighbours(i) {
                            if let Some(q) = region.patch_of(j).filter(|&q| q != p) {
                                self.joins[p as usize].insert(q);
                                self.joins[q as usize].insert(p);
                            }
                        }
                    }
                    if *col >= rim.len() {
                        *next += 1;
                        *col = 0;
                    }
                }
                Phase::Grow => {
                    let Some(&seed) = self
                        .order
                        .iter()
                        .find(|&&p| self.room_of[p as usize] == u32::MAX)
                    else {
                        self.phase = Phase::Finish;
                        continue;
                    };
                    let spent = self.grow(seed);
                    *budget = budget.saturating_sub(spent.max(1));
                }
                Phase::Finish => {
                    *budget = budget.saturating_sub(1);
                    return Some(self.finish(region));
                }
            }
        }
        None
    }

    /// Grow a room from `seed` over joined patches not yet in a room, within reach and rise of
    /// the seed. Answers the patches it took.
    fn grow(&mut self, seed: u32) -> u64 {
        let id = u32::try_from(self.rooms.len()).unwrap_or(u32::MAX);
        let origin = self.tallies[seed as usize].middle;
        let mut members = vec![seed];
        self.room_of[seed as usize] = id;
        let mut queue = VecDeque::from([seed]);
        while let Some(p) = queue.pop_front() {
            for &q in &self.joins[p as usize] {
                if self.room_of[q as usize] != u32::MAX {
                    continue;
                }
                let m = self.tallies[q as usize].middle;
                if dist_xy(m, origin) <= ROOM_REACH && (m.z - origin.z).abs() <= ROOM_RISE {
                    self.room_of[q as usize] = id;
                    members.push(q);
                    queue.push_back(q);
                }
            }
        }
        let taken = u64::try_from(members.len()).unwrap_or(u64::MAX);
        self.rooms.push(members);
        taken
    }

    /// Fold the small rooms into the neighbour they share the most patches' edges with, and make
    /// the graph.
    fn finish(&mut self, region: &Region) -> RoomGraph {
        let area = |members: &[u32], t: &[Tally]| -> f32 {
            members.iter().map(|&p| t[p as usize].area).sum()
        };
        // Fold, smallest first, until every room is big enough or stands alone.
        let mut alone: BTreeSet<usize> = BTreeSet::new();
        loop {
            let small = (0..self.rooms.len())
                .filter(|&r| {
                    !self.rooms[r].is_empty()
                        && !alone.contains(&r)
                        && area(&self.rooms[r], &self.tallies) < ROOM_LEAST
                })
                .min_by(|&a, &b| {
                    area(&self.rooms[a], &self.tallies)
                        .total_cmp(&area(&self.rooms[b], &self.tallies))
                        .then(a.cmp(&b))
                });
            let Some(r) = small else { break };
            let mut shared: BTreeMap<u32, usize> = BTreeMap::new();
            for &p in &self.rooms[r] {
                for &q in &self.joins[p as usize] {
                    let other = self.room_of[q as usize];
                    if other != u32::MAX && other as usize != r {
                        *shared.entry(other).or_default() += 1;
                    }
                }
            }
            let Some((&into, _)) = shared
                .iter()
                .max_by_key(|(k, v)| (**v, std::cmp::Reverse(**k)))
            else {
                alone.insert(r);
                continue;
            };
            let moved = std::mem::take(&mut self.rooms[r]);
            for &p in &moved {
                self.room_of[p as usize] = into;
            }
            self.rooms[into as usize].extend(moved);
        }
        // Number the rooms left in walking order of their first patch.
        let mut index = vec![u32::MAX; self.rooms.len()];
        let mut kept: Vec<usize> = Vec::new();
        for &p in &self.order {
            let r = self.room_of[p as usize] as usize;
            if r < index.len() && index[r] == u32::MAX && !self.rooms[r].is_empty() {
                index[r] = u32::try_from(kept.len()).unwrap_or(u32::MAX);
                kept.push(r);
            }
        }
        let mut rooms: Vec<Room> = Vec::with_capacity(kept.len());
        for &r in &kept {
            let members = &self.rooms[r];
            let total = area(members, &self.tallies).max(f32::EPSILON);
            let mut middle = Vec3::ZERO;
            for &p in members {
                let t = &self.tallies[p as usize];
                middle.x += t.middle.x * t.area / total;
                middle.y += t.middle.y * t.area / total;
                middle.z += t.middle.z * t.area / total;
            }
            let nearest = members
                .iter()
                .min_by(|&&a, &&b| {
                    dist(self.tallies[a as usize].middle, middle)
                        .total_cmp(&dist(self.tallies[b as usize].middle, middle))
                })
                .copied()
                .unwrap_or(members[0]);
            let cells: BTreeSet<CellId> = members
                .iter()
                .flat_map(|&p| self.tallies[p as usize].cells.iter().copied())
                .collect();
            let mut neighbours: BTreeSet<u32> = BTreeSet::new();
            for &p in members {
                for &q in self.joins[p as usize].iter().chain(&self.drops[p as usize]) {
                    let other = self.room_of[q as usize] as usize;
                    if other != r && other < index.len() && index[other] != u32::MAX {
                        neighbours.insert(index[other]);
                    }
                }
            }
            let (low, high) = members.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &p| {
                let z = self.tallies[p as usize].middle.z;
                (lo.min(z), hi.max(z))
            });
            rooms.push(Room {
                centre: region.position(self.tallies[nearest as usize].place),
                cells: cells.into_iter().collect(),
                area: total,
                rise: high - low,
                neighbours: neighbours.into_iter().collect(),
            });
        }
        let start = self
            .room_of
            .get(self.start as usize)
            .and_then(|&r| index.get(r as usize))
            .copied()
            .filter(|&i| i != u32::MAX)
            .unwrap_or(0);
        RoomGraph { rooms, start }
    }
}

/// A patch's tally, and the columns read for it.
struct Tallied {
    tally: Tally,
    columns: u64,
}

/// A patch's middle, its place nearest the middle, its cells and its floor.
fn tally(region: &Region, p: u32) -> Tallied {
    let patch = region.patches[p as usize];
    let s = region.spacing;
    let (x0, y0) = (i32::from(patch.x0), i32::from(patch.y0));
    let (w, h) = (i32::from(patch.w), i32::from(patch.h));
    let mut cells: BTreeSet<CellId> = BTreeSet::new();
    let mut first = None;
    for ix in x0..x0 + w {
        for iy in y0..y0 + h {
            if let Some(i) = region.patch_place(p, ix, iy) {
                cells.insert(region.place(i).cell);
                first.get_or_insert(i);
            }
        }
    }
    let place = region
        .patch_place(p, x0 + w / 2, y0 + h / 2)
        .or(first)
        .unwrap_or(0);
    let point = region.node_point(place);
    let middle = Vec3::new(
        (f32::from(patch.x0) + (f32::from(patch.w) - 1.0) / 2.0) * s,
        (f32::from(patch.y0) + (f32::from(patch.h) - 1.0) / 2.0) * s,
        point.z,
    );
    Tallied {
        tally: Tally {
            middle,
            place,
            cells: cells.into_iter().collect(),
            area: f32::from(patch.w) * f32::from(patch.h) * s * s,
        },
        columns: u64::from(patch.w) * u64::from(patch.h),
    }
}

/// The patches joined to `start`, or dropped into on the way, in the order a walk from it
/// reaches them.
fn walking_order(joins: &[BTreeSet<u32>], drops: &[BTreeSet<u32>], start: u32) -> Vec<u32> {
    let mut seen = vec![false; joins.len()];
    let mut out = Vec::new();
    let Some(s) = seen.get_mut(start as usize) else {
        return out;
    };
    *s = true;
    let mut queue = VecDeque::from([start]);
    while let Some(p) = queue.pop_front() {
        out.push(p);
        for &q in joins[p as usize].iter().chain(&drops[p as usize]) {
            if !seen[q as usize] {
                seen[q as usize] = true;
                queue.push_back(q);
            }
        }
    }
    out
}
