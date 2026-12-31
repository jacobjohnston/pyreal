//! The planner: regions built on first use and kept, the objects that come and go, and the plan.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use pyreal_physics::globals::FLOOR_Z;
use pyreal_physics::source::SetupGeometry;
use pyreal_primitives::num::floor_to_i32;
use pyreal_primitives::{CellId, ObjectId, Position, Quat, Vec3};

use crate::path::{global, global_distance, NavPath, NoPath, Waypoint, WaypointAction};
use crate::region::{block_xy, Region, LAND_CELL};
use crate::search::{Gate, Gates, Steps};
use crate::solids::{object_shapes, Shape};
use crate::source::{NavConfig, NavSource};
use crate::task::{Task, Want};
use crate::vmath::{dist, sub};
use crate::walk::{CheckReport, SegmentCheck};

/// A portal to the outdoors.
const OUTDOORS: u32 = 0xFFFF_FFFF;

/// What an approach pays for each metre its end stands short of the destination, in metres of
/// walking: the route goes to the destination itself whenever it can, unless only by a long way
/// round, and otherwise ends as near it as the body gets.
pub(crate) const SHORT_COST: f32 = 20.0;

/// How far above or below the destination an approach may end: about a body's height.
pub(crate) const NEAR_RISE: f32 = 2.0;

/// What an interior cell's portals join it to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Joined {
    /// The land, somewhere: the cell is inside a building.
    Outdoors,
    /// Only interior cells: one part of a dungeon, named by its lowest cell.
    Part(u32),
}

/// Where a door stands, as far as the world model knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoorState {
    /// Open: the route walks through.
    Open,
    /// Closed: the route opens it on the way, at a cost.
    Closed,
    /// Locked: the route goes another way or not at all.
    Locked,
    /// Not known: planned as closed.
    Unknown,
}

/// What an object in the way is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObstacleKind {
    /// Something the route goes around.
    Solid,
    /// A door.
    Door(DoorState),
    /// A creature standing or ambling about: the route goes round it where it can, and through
    /// where it cannot, since the creature will move.
    Creature,
    /// A portal the walk is not taking: never passed, and kept [`PORTAL_CLEARANCE`] metres further
    /// off than a solid object, since touching it takes the body away.
    Portal,
    /// A harmful spot the server places and never shows, a trap's pressure plate: the route goes
    /// round it where it can and over it only where there is no way round. Its own reach, in
    /// centimetres from where it stands; the body's clearance is added as for any obstacle, and
    /// [`crate::NavConfig::trap_sway`] round that.
    Trap(u16),
}

/// How much further than a solid object's a portal the walk is not taking is kept off, metres:
/// room for the body's steering to swing without touching it.
pub const PORTAL_CLEARANCE: f32 = 1.0;

/// How far under a trap's place its keep-out begins, metres; it stands four times that high, over
/// a body's height.
const TRAP_HEIGHT: f32 = 0.5;

/// How far a portal whose body has no collision shapes is kept off, metres from its place.
const PORTAL_BODY: f32 = 1.0;

/// How far from a way's middle a door stands in it, metres.
const DOOR_IN_WAY: f32 = 2.0;

/// An object that is not baked into the world: a door, a chest, a creature, anything the server
/// places.
#[derive(Debug, Clone)]
pub struct Obstacle {
    /// The object.
    pub id: ObjectId,
    /// Where it stands.
    pub position: Position,
    /// Its collision half.
    pub setup: Arc<SetupGeometry>,
    /// Its scale.
    pub scale: f32,
    /// What it is.
    pub kind: ObstacleKind,
}

impl Obstacle {
    /// Whether the object stands within `clear` metres of the way through `way` (places walked
    /// in order) at a body's height over it: by its own shapes, a wall's, a statue's, wherever
    /// they reach, not only by where it stands, so a large object whose middle is well off the
    /// way is in it where its shapes cross it. One with no shapes is in it within `clear` of
    /// where it stands.
    #[must_use]
    pub fn near_way(&self, way: &[Position], clear: f32) -> bool {
        /// How far apart the way is looked at, metres.
        const STEP: f32 = 0.5;
        let mut frame = self.position.frame;
        frame.origin = global(&self.position);
        let shapes = object_shapes(&self.setup, &frame, self.scale, FLOOR_Z, |_| {});
        let agent = crate::source::Agent::human();
        let heights = agent.test_heights(agent.step_up);
        // Where its shapes reach, `clear` further out: only the way's places there are looked at.
        let (lo, hi) = shapes.iter().map(Shape::bounds).fold(
            (frame.origin, frame.origin),
            |(lo, hi), (a, b)| {
                (
                    Vec3::new(lo.x.min(a.x), lo.y.min(a.y), lo.z.min(a.z)),
                    Vec3::new(hi.x.max(b.x), hi.y.max(b.y), hi.z.max(b.z)),
                )
            },
        );
        let near = |p: Vec3| {
            if p.x < lo.x - clear || p.x > hi.x + clear || p.y < lo.y - clear || p.y > hi.y + clear
            {
                return false;
            }
            if shapes.is_empty() {
                let (dx, dy) = (p.x - frame.origin.x, p.y - frame.origin.y);
                return dx * dx + dy * dy < clear * clear && (p.z - frame.origin.z).abs() < 3.0;
            }
            heights.iter().any(|h| {
                let at = Vec3::new(p.x, p.y, p.z + h);
                shapes.iter().any(|s| s.dist_sq(at) < clear * clear)
            })
        };
        let points: Vec<Vec3> = way.iter().map(global).collect();
        if let [only] = points.as_slice() {
            return near(*only);
        }
        points.windows(2).any(|w| {
            let d = sub(w[1], w[0]);
            let length = dist(w[0], w[1]);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            // LINT-OK: a count of half-metre steps along one stretch of a walk.
            let steps = (length / STEP).ceil().max(1.0) as u32;
            (0..=steps).any(|i| {
                #[allow(clippy::cast_precision_loss)]
                let f = i as f32 / steps as f32;
                near(Vec3::new(
                    w[0].x + d.x * f,
                    w[0].y + d.y * f,
                    w[0].z + d.z * f,
                ))
            })
        })
    }
}

/// Whether the way through `way` (places walked in order) comes within `clear` metres of the
/// fenced cell `cell`: into its square, `clear` further out, for a land cell; through it, for an
/// interior cell.
#[must_use]
pub fn fence_near_way(cell: CellId, way: &[Position], clear: f32) -> bool {
    /// How far apart the way is looked at, metres.
    const STEP: f32 = 0.5;
    let index = cell.0 & 0xFFFF;
    if index >= 0x0100 {
        return way.iter().any(|p| p.cell == cell);
    }
    if !(1..=0x40).contains(&index) {
        return false;
    }
    let (cx, cy) = ((index - 1) / 8, (index - 1) % 8);
    #[allow(clippy::cast_precision_loss)]
    let lo = global(&Position::new(
        cell,
        pyreal_primitives::Frame::new(
            Vec3::new(cx as f32 * LAND_CELL, cy as f32 * LAND_CELL, 0.0),
            Quat::IDENTITY,
        ),
    ));
    let inside = |p: Vec3| {
        p.x > lo.x - clear
            && p.x < lo.x + LAND_CELL + clear
            && p.y > lo.y - clear
            && p.y < lo.y + LAND_CELL + clear
    };
    let points: Vec<Vec3> = way
        .iter()
        .filter(|p| p.cell.0 & 0xFFFF < 0x0100)
        .map(global)
        .collect();
    if let [only] = points.as_slice() {
        return inside(*only);
    }
    points.windows(2).any(|w| {
        let d = sub(w[1], w[0]);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: a count of half-metre steps along one stretch of a walk.
        let steps = (dist(w[0], w[1]) / STEP).ceil().max(1.0) as u32;
        (0..=steps).any(|i| {
            #[allow(clippy::cast_precision_loss)]
            let f = i as f32 / steps as f32;
            inside(Vec3::new(w[0].x + d.x * f, w[0].y + d.y * f, 0.0))
        })
    })
}

/// Whether the barrier round land cell `cell` reaches the land of the landblock `(dx, dy)` from
/// its own: its own landblock's always, the one beside it only across the edge the cell lies on.
/// The room a route keeps is far less than a land cell.
fn reaches(cell: u32, (dx, dy): (i32, i32)) -> bool {
    let index = cell & 0xFFFF;
    #[allow(clippy::cast_possible_wrap)]
    let (cx, cy) = (((index - 1) / 8) as i32, ((index - 1) % 8) as i32);
    let along = |d: i32, c: i32| match d {
        0 => true,
        -1 => c == 0,
        1 => c == 7,
        _ => false,
    };
    along(dx, cx) && along(dy, cy)
}

/// Whether the barrier round land cell `cell` reaches the land of a landblock of window
/// `(x0, y0, x1, y1)`.
fn reaches_window(cell: u32, (x0, y0, x1, y1): (i32, i32, i32, i32)) -> bool {
    if !(1..=0x40).contains(&(cell & 0xFFFF)) {
        return false;
    }
    let (bx, by) = block_xy(cell >> 16);
    (-1..=1).any(|dx| {
        (-1..=1).any(|dy| {
            let (x, y) = (bx + dx, by + dy);
            (x0..=x1).contains(&x) && (y0..=y1).contains(&y) && reaches(cell, (dx, dy))
        })
    })
}

/// The drops off a region's ledges: the places a body lands on, by the place it stands at, in
/// place order so tied drops resolve the same way every time.
type LedgeDrops = BTreeMap<u32, Vec<u32>>;

/// A cell waiting in [`NavWorld::dungeon_walk`]'s search: how far, its id and its origin;
/// nearest first.
struct Near(f32, u32, Vec3);

impl PartialEq for Near {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o).is_eq()
    }
}

impl Eq for Near {}

impl PartialOrd for Near {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Near {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        o.0.total_cmp(&self.0).then_with(|| o.1.cmp(&self.1))
    }
}

/// The planner over one source.
#[derive(Debug)]
pub struct NavWorld<S> {
    pub(crate) source: S,
    pub(crate) config: NavConfig,
    pub(crate) regions: Vec<Region>,
    obstacles: BTreeMap<u32, Obstacle>,
    /// The cells a house's barrier keeps the body out of: land cells and interior cells.
    fenced: BTreeSet<u32>,
    /// The floor surfaces known to hurt (lava, acid), by landblock: the dungeon cells floored
    /// with one are kept out of routes.
    hazards: BTreeMap<u16, BTreeSet<u32>>,
    /// The cells the server's list floors with lava or acid, kept out of routes while traps are
    /// walls ([`NavConfig::traps_block`]).
    pools: BTreeSet<u32>,
    /// Routes found to have no way since anything changed, by their ends to two metres at the
    /// start and half a metre at the goal: a walk asking again each step is answered at once.
    pub(crate) failed: HashMap<crate::task::FailKey, NoPath>,
    /// Places were taken out ([`Self::block_ahead`]) and not yet put back.
    pub(crate) blocked: bool,
    /// The sides between terrain triangles that a window's search could not cross, from one it
    /// reached to one it did not: the way over the land ([`crate::land_way`]) does not cross them
    /// either.
    pub(crate) way_blocked: HashSet<(crate::land_way::Tri, crate::land_way::Tri)>,
    /// The serial number the last region built was given.
    pub(crate) serial: u64,
    /// The stretches of floor of each dungeon region asked about, by its serial: a label per
    /// clear place ([`Region::components`]).
    sets: std::cell::RefCell<HashMap<u64, Arc<HashMap<u32, u32>>>>,
    /// The drops off the ledges of each dungeon region asked about, by its serial: the places
    /// each ledge place lands on ([`Region::ledge_drops`]).
    ledges: std::cell::RefCell<HashMap<u64, Arc<LedgeDrops>>>,
    /// How far each cell of a dungeon is walked to from a cell asked about, by that cell
    /// ([`Self::dungeon_walk`]).
    walks: std::cell::RefCell<HashMap<u32, Arc<HashMap<u32, f32>>>>,
    /// The land's areas, once worked out: which outdoor places a walk joins.
    land_areas: Option<Arc<crate::LandAreas>>,
}

impl<S: NavSource> NavWorld<S> {
    /// A planner over `source`, with nothing built yet.
    pub fn new(source: S, config: NavConfig) -> Self {
        Self {
            source,
            config,
            regions: Vec::new(),
            obstacles: BTreeMap::new(),
            fenced: BTreeSet::new(),
            hazards: BTreeMap::new(),
            pools: BTreeSet::new(),
            failed: HashMap::new(),
            blocked: false,
            way_blocked: HashSet::new(),
            serial: 0,
            sets: std::cell::RefCell::new(HashMap::new()),
            ledges: std::cell::RefCell::new(HashMap::new()),
            walks: std::cell::RefCell::new(HashMap::new()),
            land_areas: None,
        }
    }

    /// Hand over the land's areas: from now on a place outdoors is in its area's realm
    /// ([`crate::journey::Realm::Land`]) rather than the one outdoors.
    pub fn set_land_areas(&mut self, areas: Arc<crate::LandAreas>) {
        self.land_areas = Some(areas);
    }

    /// The land's areas, once handed over.
    #[must_use]
    pub fn land_areas(&self) -> Option<&Arc<crate::LandAreas>> {
        self.land_areas.as_ref()
    }

    /// The outdoor realm of `p`, on the land or in a building on it: its area once the areas are
    /// known and one is near, else the outdoors whole.
    fn outdoor_realm(&self, p: &Position) -> crate::journey::Realm {
        self.land_areas
            .as_ref()
            .and_then(|a| a.area_at(p))
            .map_or(crate::journey::Realm::Outdoors, crate::journey::Realm::Land)
    }

    /// The configuration.
    pub const fn config(&self) -> &NavConfig {
        &self.config
    }

    /// The source.
    pub const fn source(&self) -> &S {
        &self.source
    }

    /// The region a route starting in `cell` is planned in, built now if it has not been: the
    /// dungeon holding an interior cell, or the outdoors (the cell's landblock and its margin) for
    /// a land cell or a building's interior.
    ///
    /// # Errors
    /// [`NoPath::NoCell`] for a cell the source cannot supply.
    pub fn region(&mut self, cell: CellId) -> Result<&Region, NoPath> {
        let p = Position::new(cell, pyreal_primitives::Frame::default());
        let i = self.region_index(&p, &p)?;
        Ok(&self.regions[i])
    }

    /// The region a route from `from` to `to` is planned in, built now if it has not been.
    ///
    /// # Errors
    /// [`NoPath`] says why there is none.
    pub fn region_between(&mut self, from: &Position, to: &Position) -> Result<&Region, NoPath> {
        let i = self.region_index(from, to)?;
        Ok(&self.regions[i])
    }

    /// What an interior cell's portals join it to, inside its landblock: the land somewhere (a
    /// building's inside), or only other interior cells (one part of a dungeon). `None` for a cell
    /// the source cannot supply.
    fn joined(&self, cell: CellId) -> Option<Joined> {
        let mut seen = std::collections::BTreeSet::from([cell.0]);
        let mut queue = VecDeque::from([cell.0]);
        while let Some(id) = queue.pop_front() {
            let g = self.source.env_cell(CellId(id))?;
            for p in &g.portals {
                if p.other_cell_id == OUTDOORS {
                    return Some(Joined::Outdoors);
                }
                if p.other_cell_id & 0xFFFF_0000 == id & 0xFFFF_0000 && seen.insert(p.other_cell_id)
                {
                    queue.push_back(p.other_cell_id);
                }
            }
        }
        Some(Joined::Part(seen.first().copied().unwrap_or(cell.0)))
    }

    /// Where the building or the dungeon that interior cell `cell` is in opens onto the land: its
    /// doorway the fewest rooms away. `None` where its rooms open only onto each other, or for a
    /// cell the source cannot supply.
    #[must_use]
    pub fn way_out(&self, cell: CellId) -> Option<Position> {
        let mut seen = BTreeSet::from([cell.0]);
        let mut queue = VecDeque::from([cell.0]);
        while let Some(id) = queue.pop_front() {
            let g = self.source.env_cell(CellId(id))?;
            if let Some(at) = crate::cells::land_doorway(&g) {
                let frame = pyreal_primitives::Frame::new(at, Quat::IDENTITY);
                return Some(Position::new(CellId(id), frame));
            }
            for p in &g.portals {
                if p.other_cell_id & 0xFFFF_0000 == id & 0xFFFF_0000 && seen.insert(p.other_cell_id)
                {
                    queue.push_back(p.other_cell_id);
                }
            }
        }
        None
    }

    /// The rooms of the dungeon or building `p` is in, and the ways between them ([`crate::cells`]),
    /// its region built where it has not been; the land's (none) for a place outdoors. `None` for
    /// a cell the source cannot supply.
    pub fn cells(&mut self, p: &Position) -> Option<crate::cells::Rooms> {
        use crate::cells::{measure_portal, Room, Rooms, RoomsKind, Way, MAX_ROOM_CELLS};
        if p.cell.0 & 0xFFFF < 0x0100 {
            return Some(Rooms::outdoors());
        }
        let kind = if self.opens_outdoors(p.cell)? {
            RoomsKind::Building
        } else {
            RoomsKind::Dungeon
        };
        // The cells its portals join inside the landblock, and each portal: its two cells (the
        // second `None` for the land), its middle and its width.
        let block = p.cell.0 & 0xFFFF_0000;
        let mut cells = vec![p.cell.0];
        let mut seen = BTreeSet::from([p.cell.0]);
        let mut portals: BTreeMap<(u32, Option<u32>), (Vec3, f32)> = BTreeMap::new();
        let mut i = 0;
        while i < cells.len() {
            let id = cells[i];
            i += 1;
            let Some(g) = self.source.env_cell(CellId(id)) else {
                continue;
            };
            for portal in &g.portals {
                let (at, width) = measure_portal(&portal.portal, &g.frame);
                let key = if portal.other_cell_id == OUTDOORS {
                    (id, None)
                } else if portal.other_cell_id & 0xFFFF_0000 == block {
                    let other = portal.other_cell_id;
                    if seen.len() < MAX_ROOM_CELLS && seen.insert(other) {
                        cells.push(other);
                    }
                    (id.min(other), Some(id.max(other)))
                } else {
                    continue;
                };
                let e = portals.entry(key).or_insert((at, width));
                if width > e.1 {
                    *e = (at, width);
                }
            }
        }
        cells.sort_unstable();
        let room_of: BTreeMap<u32, u32> = cells.iter().zip(1..).map(|(c, r)| (*c, r)).collect();
        // What a body finds at each: from the places of the region, where it is built.
        let mut middles: BTreeMap<u32, Position> = BTreeMap::new();
        let mut sizes: BTreeMap<u32, f32> = BTreeMap::new();
        let mut walks: BTreeSet<(u32, u32)> = BTreeSet::new();
        let mut drops: BTreeMap<(u32, u32), f32> = BTreeMap::new();
        let index = {
            let at = Position::new(p.cell, pyreal_primitives::Frame::default());
            self.region_index(&at, &at).ok()
        };
        let ledges = index.map(|i| self.drops_of(&self.regions[i]));
        let built = index.map(|i| &self.regions[i]).map(|region| {
            let spacing = region.spacing();
            let mut held: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
            for id in region.places() {
                let place = region.place(id);
                if place.clear && room_of.contains_key(&place.cell.0) {
                    held.entry(place.cell.0).or_default().push(id);
                }
            }
            for (cell, ids) in &held {
                #[allow(clippy::cast_precision_loss)] // a count of places
                let n = ids.len() as f32;
                let points: Vec<Vec3> = ids.iter().map(|i| region.node_point(*i)).collect();
                let mid = Vec3::new(
                    points.iter().map(|q| q.x).sum::<f32>() / n,
                    points.iter().map(|q| q.y).sum::<f32>() / n,
                    points.iter().map(|q| q.z).sum::<f32>() / n,
                );
                let nearest = ids
                    .iter()
                    .zip(&points)
                    .min_by(|a, b| dist(*a.1, mid).total_cmp(&dist(*b.1, mid)))
                    .map(|(i, _)| *i);
                if let Some(i) = nearest {
                    let mut at = region.position(i);
                    at.cell = CellId(*cell);
                    middles.insert(*cell, at);
                }
                sizes.insert(*cell, n * spacing * spacing);
                for i in ids {
                    for j in region.neighbours(*i) {
                        let other = region.place(j).cell.0;
                        if other != *cell && room_of.contains_key(&other) {
                            walks.insert((*cell.min(&other), *cell.max(&other)));
                        }
                    }
                }
            }
            for (&stand, lands) in ledges.as_deref().into_iter().flatten() {
                let from = region.place(stand).cell.0;
                for &land in lands {
                    let to = region.place(land).cell.0;
                    if from == to || !room_of.contains_key(&from) || !room_of.contains_key(&to) {
                        continue;
                    }
                    let height = region.node_point(stand).z - region.node_point(land).z;
                    let e = drops.entry((from, to)).or_insert(height);
                    *e = e.min(height);
                }
            }
        });
        let rooms = cells
            .iter()
            .map(|c| Room {
                id: room_of[c],
                cells: vec![CellId(*c)],
                middle: middles.get(c).copied(),
                size: sizes.get(c).copied().unwrap_or(0.0),
            })
            .collect();
        let mut ways = Vec::new();
        for ((a, b), (at, width)) in portals {
            let place = Position::new(CellId(a), pyreal_primitives::Frame::new(at, Quat::IDENTITY));
            let door = self
                .obstacles
                .values()
                .filter(|o| matches!(o.kind, ObstacleKind::Door(_)))
                .find(|o| global_distance(&o.position, &place) <= DOOR_IN_WAY)
                .map(|o| o.id);
            let mut way = Way {
                a: room_of[&a],
                b: b.map(|b| room_of[&b]),
                at: place,
                width,
                door,
                drop: None,
                one_way: false,
                blocked: false,
            };
            if let (Some(b), Some(())) = (b, built) {
                if !walks.contains(&(a, b)) {
                    // Down from one into the other, the room above first; neither, nothing goes
                    // through.
                    match (drops.get(&(a, b)), drops.get(&(b, a))) {
                        (Some(h), _) => {
                            way.drop = Some(*h);
                            way.one_way = true;
                        }
                        (None, Some(h)) => {
                            way.a = room_of[&b];
                            way.b = Some(room_of[&a]);
                            way.drop = Some(*h);
                            way.one_way = true;
                        }
                        (None, None) => way.blocked = true,
                    }
                }
            }
            ways.push(way);
        }
        Some(Rooms { kind, rooms, ways })
    }

    /// Whether an interior cell is reached from the outdoors: its cells open onto the land
    /// somewhere, so it is a building's inside rather than a dungeon.
    pub(crate) fn opens_outdoors(&self, cell: CellId) -> Option<bool> {
        self.joined(cell).map(|j| j == Joined::Outdoors)
    }

    /// Where a body standing at `p` can walk: the area of the land it is on (with the buildings
    /// there), or the outdoors whole where the areas are not known, or the part of a dungeon its
    /// cells join, which is not always the whole dungeon. `None` for a cell the source cannot
    /// supply.
    pub fn realm(&self, p: &Position) -> Option<crate::journey::Realm> {
        if p.cell.0 & 0xFFFF < 0x0100 {
            return Some(self.outdoor_realm(p));
        }
        Some(match self.joined(p.cell)? {
            // The land over a room says nothing: a dungeon walked into runs on under other areas.
            Joined::Outdoors => self.outdoor_realm(self.way_out(p.cell).as_ref().unwrap_or(p)),
            Joined::Part(lowest) => crate::journey::Realm::Part(CellId(lowest)),
        })
    }

    /// The dungeon region built round `p`, if one is.
    pub(crate) fn dungeon_at(&self, p: &Position) -> Option<&Region> {
        self.regions
            .iter()
            .find(|r| r.window.is_none() && r.covers(p))
    }

    /// Whether nothing but the floor decides a route: no object, fence, hurting floor or place
    /// taken out stands in the way, so every start on one stretch of floor fares alike.
    pub(crate) fn floor_only(&self) -> bool {
        self.obstacles.is_empty()
            && self.fenced.is_empty()
            && self.hazards.is_empty()
            && (self.pools.is_empty() || !self.config.traps_block)
            && !self.blocked
    }

    /// The labels of the stretches of floor of a dungeon region, worked out once.
    pub(crate) fn sets_of(&self, region: &Region) -> Arc<HashMap<u32, u32>> {
        let mut sets = self.sets.borrow_mut();
        // A region built again is a new serial; the old ones' labels go with them.
        sets.retain(|serial, _| self.regions.iter().any(|r| r.serial == *serial));
        Arc::clone(
            sets.entry(region.serial)
                .or_insert_with(|| Arc::new(region.components().0)),
        )
    }

    /// The rooms of the dungeon region round `at`, a patrol starting there, to be built a slice
    /// at a time: through its doorways, and on down the drops off its ledges.
    ///
    /// # Errors
    /// The region is not built ([`NoPath`] as [`Self::region`] answers), or has no rooms
    /// ([`crate::NoRooms`], as a word).
    pub fn room_build(&mut self, at: &Position) -> Result<crate::RoomBuild, String> {
        let i = self
            .regions
            .iter()
            .position(|r| r.covers(at) && r.window().is_none());
        let Some(i) = i else {
            // The land's region round it: a building's inside, or the land itself.
            let land = self.regions.iter().any(|r| r.covers(at));
            return Err(if land { "outdoors" } else { "no_place" }.to_owned());
        };
        let region = &self.regions[i];
        let drops = self.drops_of(region);
        crate::RoomBuild::new(region, at)
            .map(|b| b.with_drops(region, &drops))
            .map_err(|e| e.word().to_owned())
    }

    /// The drops off a dungeon region's ledges, by the place a body stands at, worked out once.
    pub(crate) fn drops_of(&self, region: &Region) -> Arc<LedgeDrops> {
        let mut ledges = self.ledges.borrow_mut();
        ledges.retain(|serial, _| self.regions.iter().any(|r| r.serial == *serial));
        Arc::clone(ledges.entry(region.serial).or_insert_with(|| {
            Arc::new(
                region
                    .dungeon_solids(&self.source, &self.config)
                    .map(|solids| region.ledge_drops(&solids, &self.config))
                    .unwrap_or_default(),
            )
        }))
    }

    /// Every drop off the ledges of the dungeon region built round `p`: where a body stands at
    /// the edge and where it lands, by the places' numbers.
    #[doc(hidden)]
    #[must_use]
    pub fn drop_ends(&self, p: &Position) -> Vec<(Position, Position)> {
        let Some(region) = self.dungeon_at(p) else {
            return Vec::new();
        };
        let mut links: Vec<(u32, u32)> = self
            .drops_of(region)
            .iter()
            .flat_map(|(&from, to)| to.iter().map(move |&to| (from, to)))
            .collect();
        links.sort_unstable();
        links
            .into_iter()
            .map(|(from, to)| (region.position(from), region.position(to)))
            .collect()
    }

    /// Where a body standing at `p` can walk to, finer than [`Self::realm`] where the dungeon's
    /// places are built: the stretch of floor of its part that a walk joins. `None` outdoors, or
    /// where no dungeon region is built round `p`.
    #[must_use]
    pub fn walk_set(&self, p: &Position) -> Option<crate::journey::Realm> {
        let crate::journey::Realm::Part(part) = self.realm(p)? else {
            return None;
        };
        let region = self.dungeon_at(p)?;
        let place = region.nearest_place(p, 2.0)?;
        let set = *self.sets_of(region).get(&place)?;
        Some(crate::journey::Realm::Set { part, set })
    }

    /// How far a body walks from `from` to `to` in one dungeon, metres: the shortest way through
    /// its cells' portals, cell origin to cell origin. `None` for a place outdoors, two landblocks,
    /// or cells no portals join.
    #[must_use]
    pub fn dungeon_walk(&self, from: &Position, to: &Position) -> Option<f32> {
        let inside = |p: &Position| p.cell.0 & 0xFFFF >= 0x0100;
        if !inside(from) || !inside(to) || from.cell.0 >> 16 != to.cell.0 >> 16 {
            return None;
        }
        let between = *self.cell_walks(from.cell)?.get(&to.cell.0)?;
        let origin = |c: CellId| self.source.env_cell(c).map(|g| g.frame.origin);
        Some(
            dist(from.frame.origin, origin(from.cell)?)
                + between
                + dist(origin(to.cell)?, to.frame.origin),
        )
    }

    /// How far each cell of `cell`'s landblock its portals join it to is from it, origin to
    /// origin, worked out once per cell.
    fn cell_walks(&self, cell: CellId) -> Option<Arc<HashMap<u32, f32>>> {
        if let Some(w) = self.walks.borrow().get(&cell.0) {
            return Some(Arc::clone(w));
        }
        let start = self.source.env_cell(cell)?.frame.origin;
        let mut far: HashMap<u32, f32> = HashMap::from([(cell.0, 0.0)]);
        let mut open = std::collections::BinaryHeap::from([Near(0.0, cell.0, start)]);
        while let Some(Near(d, id, at)) = open.pop() {
            if far.get(&id).is_some_and(|&k| k < d) {
                continue;
            }
            let Some(g) = self.source.env_cell(CellId(id)) else {
                continue;
            };
            for p in &g.portals {
                let next = p.other_cell_id;
                if next == OUTDOORS || next & 0xFFFF_0000 != id & 0xFFFF_0000 {
                    continue;
                }
                let Some(n) = self.source.env_cell(CellId(next)) else {
                    continue;
                };
                let nd = d + dist(at, n.frame.origin);
                if far.get(&next).is_none_or(|&k| nd < k) {
                    far.insert(next, nd);
                    open.push(Near(nd, next, n.frame.origin));
                }
            }
        }
        let far = Arc::new(far);
        let mut walks = self.walks.borrow_mut();
        // A few dozen starts at most are asked about in a plan; past that, start afresh.
        if walks.len() >= 256 {
            walks.clear();
        }
        walks.insert(cell.0, Arc::clone(&far));
        Some(far)
    }

    /// The drops off the ledges of the dungeon region built round `p`, falls of at most
    /// `highest` metres: for each two stretches of floor one leads down between, the lowest.
    #[must_use]
    pub fn drops(&self, p: &Position, highest: f32) -> Vec<crate::journey::DropLink> {
        let Some(region) = self.dungeon_at(p) else {
            return Vec::new();
        };
        let sets = self.sets_of(region);
        let mut lowest: BTreeMap<(u32, u32), (f32, u32, u32)> = BTreeMap::new();
        for (&stand, lands) in self.drops_of(region).iter() {
            let Some(&from) = sets.get(&stand) else {
                continue;
            };
            for &land in lands {
                let Some(&to) = sets.get(&land) else { continue };
                let height = region.node_point(stand).z - region.node_point(land).z;
                if from == to || height > highest {
                    continue;
                }
                let e = lowest.entry((from, to)).or_insert((f32::MAX, stand, land));
                if height < e.0 {
                    *e = (height, stand, land);
                }
            }
        }
        let mut out: Vec<crate::journey::DropLink> = lowest
            .into_values()
            .map(|(height, stand, land)| crate::journey::DropLink {
                stand: region.position(stand),
                land: region.position(land),
                height,
            })
            .collect();
        out.sort_by(|a, b| a.height.total_cmp(&b.height));
        out
    }

    /// The landblocks a walk from landblock `from` to landblock `to` crosses, both included: the
    /// cheapest chain over the land, round landblocks that are all water and dearer through
    /// steep ones. `None` when the land does not join them.
    #[must_use]
    pub fn corridor(&self, from: (i32, i32), to: (i32, i32)) -> Option<Vec<(i32, i32)>> {
        use std::collections::BinaryHeap;
        let passable = |b: (i32, i32)| -> Option<f32> {
            let id = pyreal_primitives::LandblockId(
                u16::try_from((b.0 << 8) | b.1)
                    .ok()
                    .filter(|_| (0..=0xFE).contains(&b.0) && (0..=0xFE).contains(&b.1))?,
            );
            let land = self.source.landblock(id)?;
            if land.water_type == pyreal_physics::land::WaterType::EntirelyWater {
                return None;
            }
            #[allow(clippy::cast_precision_loss)]
            let steep = land
                .polygons
                .iter()
                .filter(|p| p.plane.normal.z < FLOOR_Z)
                .count() as f32
                / land.polygons.len().max(1) as f32;
            Some(1.0 + 4.0 * steep)
        };
        #[derive(PartialEq)]
        struct Open(f32, (i32, i32));
        impl Eq for Open {}
        impl PartialOrd for Open {
            fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(o))
            }
        }
        impl Ord for Open {
            fn cmp(&self, o: &Self) -> std::cmp::Ordering {
                o.0.total_cmp(&self.0)
            }
        }
        let h = |b: (i32, i32)| {
            #[allow(clippy::cast_precision_loss)]
            let (dx, dy) = ((b.0 - to.0) as f32, (b.1 - to.1) as f32);
            (dx * dx + dy * dy).sqrt()
        };
        let mut cost: HashMap<(i32, i32), f32> = HashMap::from([(from, 0.0)]);
        let mut came: HashMap<(i32, i32), (i32, i32)> = HashMap::new();
        let mut open = BinaryHeap::from([Open(h(from), from)]);
        let mut seen = std::collections::HashSet::new();
        while let Some(Open(_, b)) = open.pop() {
            if !seen.insert(b) {
                continue;
            }
            if b == to {
                let mut chain = vec![to];
                let mut at = to;
                while let Some(&p) = came.get(&at) {
                    chain.push(p);
                    at = p;
                }
                chain.reverse();
                return Some(chain);
            }
            for (dx, dy) in [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (1, -1),
                (-1, 1),
                (-1, -1),
            ] {
                let n = (b.0 + dx, b.1 + dy);
                let Some(c) = passable(n) else { continue };
                let step = if dx != 0 && dy != 0 { 1.414 * c } else { c };
                let g = cost[&b] + step;
                if cost.get(&n).is_none_or(|&old| g < old) {
                    cost.insert(n, g);
                    came.insert(n, b);
                    open.push(Open(g + h(n), n));
                }
            }
        }
        None
    }

    /// Plan as far toward `to` as one region reaches: the whole way when both ends fit one window,
    /// else along the corridor of landblocks to the farthest place a window round `from` holds.
    /// The `bool` says whether the route ends at the goal; walk it and plan again from where it
    /// ends.
    ///
    /// # Errors
    /// [`NoPath`] says why there is none.
    pub fn plan_toward(
        &mut self,
        from: &Position,
        to: &Position,
    ) -> Result<(NavPath, bool), NoPath> {
        self.toward(from, to, None)
    }

    /// [`Self::plan_toward`] for something to be reached rather than stood on: the last window's
    /// route ends as [`Self::plan_near`] ends it, within `reach` of `to`.
    ///
    /// # Errors
    /// [`NoPath`] says why there is none.
    pub fn approach(
        &mut self,
        from: &Position,
        to: &Position,
        reach: f32,
    ) -> Result<(NavPath, bool), NoPath> {
        self.toward(from, to, Some(reach))
    }

    fn toward(
        &mut self,
        from: &Position,
        to: &Position,
        reach: Option<f32>,
    ) -> Result<(NavPath, bool), NoPath> {
        self.run_route(match reach {
            Some(r) => Task::approach(*from, *to, r, None),
            None => Task::route(*from, *to, None),
        })
    }

    /// Forget every region in a landblock: its cells were released or changed.
    pub fn forget_landblock(&mut self, landblock: u16) {
        self.failed.clear();
        self.way_blocked.clear();
        let (x, y) = block_xy(u32::from(landblock));
        self.regions.retain(|r| {
            let inside = r.window().map_or(r.origin == (x, y), |(x0, y0, x1, y1)| {
                (x0..=x1).contains(&x) && (y0..=y1).contains(&y)
            });
            !inside
        });
    }

    /// Take out the places just ahead of a body that stopped at `at` on its way to `toward`, as
    /// far round as the body is wide: walking through there failed, whatever the floor and the
    /// walls said. Routes planned from then on go another way. Answers how many places went out.
    pub fn block_ahead(&mut self, at: &Position, toward: &Position) -> usize {
        self.failed.clear();
        self.blocked = true;
        let Ok(ri) = self.region_index(at, at) else {
            return 0;
        };
        let radius = self.config.agent.radius;
        let stop = forward_of(at, toward, 0.4);
        let region = &mut self.regions[ri];
        let p = region.to_region(&stop);
        region.repair_around(p, radius)
    }

    /// Put back every place [`Self::block_ahead`] took out: with them out, no route remains.
    pub fn unblock(&mut self) -> usize {
        self.failed.clear();
        self.blocked = false;
        self.regions.iter_mut().map(Region::restore_repaired).sum()
    }

    /// Add or replace an object in the way.
    pub fn set_obstacle(&mut self, o: Obstacle) {
        self.failed.clear();
        self.obstacles.insert(o.id.0, o);
    }

    /// Take an object away.
    pub fn remove_obstacle(&mut self, id: ObjectId) {
        self.failed.clear();
        self.obstacles.remove(&id.0);
    }

    /// The cells a house's barrier keeps the body out of, replacing the last set: the route keeps
    /// the body's width and the margin clear of a fenced land cell's edges, and ends in no fenced
    /// cell, land or interior (a house's rooms open only onto its own land cell).
    ///
    /// An outdoor window a barrier that came or went reaches is built again when next wanted,
    /// with the barriers in it.
    /// The floor at `at`, an interior place, hurt the character: of the surfaces its cell's
    /// floors are drawn with, those few of the landblock's floors use (no more than a quarter of
    /// its cells the regions built hold, with a floor drawn at all) are marked as hurting there,
    /// and every cell floored with one is kept out of routes from then on, unless a route starts
    /// in it. The surfaces newly marked.
    pub fn learn_hazard(&mut self, at: &Position) -> Vec<u32> {
        self.failed.clear();
        if at.cell.0 & 0xFFFF < 0x0100 {
            return Vec::new();
        }
        let block = u16::try_from(at.cell.0 >> 16).unwrap_or(0);
        let own = self.source.floor_surfaces(at.cell);
        let cells: BTreeSet<u32> = self
            .regions
            .iter()
            .flat_map(Region::cells)
            .map(|c| c.0)
            .filter(|c| c >> 16 == u32::from(block) && c & 0xFFFF >= 0x0100)
            .collect();
        let floors: Vec<Vec<u32>> = cells
            .iter()
            .map(|&c| self.source.floor_surfaces(CellId(c)))
            .filter(|f| !f.is_empty())
            .collect();
        let known = self.hazards.entry(block).or_default();
        let mut new = Vec::new();
        for s in own {
            let used = floors.iter().filter(|f| f.contains(&s)).count();
            if used * 4 <= floors.len().max(1) && known.insert(s) {
                new.push(s);
            }
        }
        new
    }

    /// The floor surfaces known to hurt in landblock `block`.
    #[must_use]
    pub fn hazard_surfaces(&self, block: u16) -> Vec<u32> {
        self.hazards
            .get(&block)
            .map(|s| s.iter().copied().collect())
            .unwrap_or_default()
    }

    /// Mark `surfaces` as hurting in landblock `block`, as learned before.
    pub fn set_hazard_surfaces(&mut self, block: u16, surfaces: impl IntoIterator<Item = u32>) {
        self.failed.clear();
        self.hazards.entry(block).or_default().extend(surfaces);
    }

    /// The cells among `cells`, interior cells of landblock `block`, floored with a surface known
    /// to hurt ([`Self::learn_hazard`]): what a walk on a dungeon's floor map keeps out of.
    pub fn hurting_cells(&self, block: u16, cells: impl IntoIterator<Item = u32>) -> BTreeSet<u32> {
        let Some(h) = self.hazards.get(&block).filter(|h| !h.is_empty()) else {
            return BTreeSet::new();
        };
        cells
            .into_iter()
            .filter(|&c| {
                self.source
                    .floor_surfaces(CellId(c))
                    .iter()
                    .any(|s| h.contains(s))
            })
            .collect()
    }

    /// The objects set, in landblock `block`, where each stands and what it is: what a walk
    /// planned without the regions (a dungeon's floor map) must still keep off.
    /// Whether the known traps are walls ([`NavConfig::traps_block`]), and the trap's sway
    /// round its reach, for a walk planned outside the regions (the dungeon's floor map).
    #[must_use]
    pub fn trap_rule(&self) -> (bool, f32) {
        (self.config.traps_block, self.config.trap_sway)
    }

    /// How much further than a trap obstacle's reach the body's middle sets it off, metres.
    #[must_use]
    pub fn trap_body(&self) -> f64 {
        f64::from(self.config.agent.radius + self.config.margin)
    }

    /// The cells of landblock `block` the server's list floors with lava or acid.
    pub fn pools_in(&self, block: u16) -> impl Iterator<Item = u32> + '_ {
        self.pools
            .iter()
            .copied()
            .filter(move |c| c >> 16 == u32::from(block))
    }

    pub fn obstacles_in(&self, block: u16) -> impl Iterator<Item = (&Position, ObstacleKind)> {
        self.obstacles
            .values()
            .filter(move |o| o.position.cell.0 >> 16 == u32::from(block))
            .map(|o| (&o.position, o.kind))
    }

    /// The cells of `region` floored with a surface known to hurt.
    fn hazard_cells(&self, region: &Region) -> BTreeSet<u32> {
        if self.hazards.is_empty() {
            return BTreeSet::new();
        }
        region
            .cells()
            .filter(|c| c.0 & 0xFFFF >= 0x0100)
            .filter(|c| {
                let block = u16::try_from(c.0 >> 16).unwrap_or(0);
                self.hazards
                    .get(&block)
                    .is_some_and(|h| self.source.floor_surfaces(*c).iter().any(|s| h.contains(s)))
            })
            .map(|c| c.0)
            .collect()
    }

    /// Set the cells the server's list floors with lava or acid, replacing the last.
    pub fn set_pools(&mut self, cells: impl IntoIterator<Item = u32>) {
        let cells: BTreeSet<u32> = cells.into_iter().collect();
        if cells != self.pools {
            self.pools = cells;
            self.failed.clear();
        }
    }

    /// Make traps walls where they fire, or costs again ([`NavConfig::traps_block`]).
    pub fn set_traps_block(&mut self, on: bool) {
        if self.config.traps_block != on {
            self.config.traps_block = on;
            self.failed.clear();
        }
    }

    pub fn set_fenced_cells(&mut self, cells: impl IntoIterator<Item = CellId>) {
        self.failed.clear();
        let fenced: BTreeSet<u32> = cells.into_iter().map(|c| c.0).collect();
        let changed: Vec<u32> = fenced
            .symmetric_difference(&self.fenced)
            .copied()
            .filter(|c| (1..=0x40).contains(&(c & 0xFFFF)))
            .collect();
        self.fenced = fenced;
        self.regions.retain(|r| {
            r.window()
                .is_none_or(|w| !changed.iter().any(|&c| reaches_window(c, w)))
        });
    }

    /// The fenced land cells whose barriers reach the land of window `window`, in order.
    pub(crate) fn fences_for(&self, window: (i32, i32, i32, i32)) -> Vec<u32> {
        self.fenced
            .iter()
            .copied()
            .filter(|&c| reaches_window(c, window))
            .collect()
    }

    /// Whether place `i` of `region` stands in a fenced cell: no route ends there.
    pub(crate) fn fenced_place(&self, region: &Region, i: u32) -> bool {
        !self.fenced.is_empty() && self.fenced.contains(&region.position(i).cell.0)
    }

    pub(crate) fn steps(&self) -> Steps {
        Steps {
            max_rise: self.config.max_rise,
            max_drop: self.config.max_drop,
        }
    }

    /// The places each object stands on, with what passing it costs; and every place on a floor
    /// that hurts ([`Self::learn_hazard`]), or in a listed pool while traps are walls, but in the
    /// cell `spare` (where the route starts).
    pub(crate) fn gates(
        &self,
        region: &Region,
        spare: Option<CellId>,
    ) -> (HashMap<u32, Gate>, Vec<ObjectId>) {
        let mut gates = HashMap::new();
        let mut hurt = self.hazard_cells(region);
        if self.config.traps_block {
            hurt.extend(
                region
                    .cells()
                    .map(|c| c.0)
                    .filter(|c| self.pools.contains(c)),
            );
        }
        if let Some(c) = spare {
            hurt.remove(&c.0);
        }
        if !hurt.is_empty() {
            for i in region.places().filter(|i| i & crate::region::GROUND == 0) {
                if hurt.contains(&region.place(i).cell.0) {
                    gates.insert(i, Gate::Blocked);
                }
            }
        }
        let mut ids = Vec::new();
        let agent = &self.config.agent;
        let clear = agent.radius + self.config.margin;
        let body = clear;
        let heights = agent.test_heights(self.config.step_allowance);
        let s = region.spacing;
        for o in self.obstacles.values() {
            if !region.covers(&o.position) {
                continue;
            }
            let gate = match o.kind {
                ObstacleKind::Door(DoorState::Open) => continue,
                ObstacleKind::Solid
                | ObstacleKind::Door(DoorState::Locked)
                | ObstacleKind::Portal => Gate::Blocked,
                ObstacleKind::Creature => Gate::Penalty(self.config.creature_cost, 0.0),
                ObstacleKind::Trap(_) => Gate::Penalty(self.config.trap_cost, 0.0),
                ObstacleKind::Door(DoorState::Closed | DoorState::Unknown) => {
                    let idx = u16::try_from(ids.len()).unwrap_or(u16::MAX);
                    ids.push(o.id);
                    Gate::Door(idx, self.config.door_cost)
                }
            };
            let mut frame = o.position.frame;
            frame.origin = region.to_region(&o.position);
            let mut shapes: Vec<Shape> = object_shapes(&o.setup, &frame, o.scale, FLOOR_Z, |_| {});
            let clear = if o.kind == ObstacleKind::Portal {
                if shapes.is_empty() {
                    shapes.push(Shape::Sphere {
                        center: Vec3::new(
                            frame.origin.x,
                            frame.origin.y,
                            frame.origin.z + PORTAL_BODY,
                        ),
                        radius: PORTAL_BODY,
                    });
                }
                clear + PORTAL_CLEARANCE
            } else if let ObstacleKind::Trap(reach) = o.kind {
                // A plate has no body: an upright column of its reach round where it stands.
                shapes.clear();
                shapes.push(Shape::Cylinder {
                    low: Vec3::new(frame.origin.x, frame.origin.y, frame.origin.z - TRAP_HEIGHT),
                    radius: f32::from(reach) / 100.0,
                    height: 4.0 * TRAP_HEIGHT,
                });
                clear + self.config.trap_sway
            } else {
                clear
            };
            let trap = matches!(o.kind, ObstacleKind::Trap(_));
            for shape in &shapes {
                let (min, max) = shape.bounds();
                let x0 = floor_to_i32((min.x - clear) / s);
                let x1 = floor_to_i32((max.x + clear) / s) + 1;
                let y0 = floor_to_i32((min.y - clear) / s);
                let y1 = floor_to_i32((max.y + clear) / s) + 1;
                for ix in x0..=x1 {
                    for iy in y0..=y1 {
                        for i in region.column(ix, iy) {
                            let p = region.node_point(i);
                            let near = heights
                                .iter()
                                .map(|h| shape.dist_sq(Vec3::new(p.x, p.y, p.z + h)))
                                .fold(f32::MAX, f32::min);
                            if near >= clear * clear {
                                continue;
                            }
                            let gate = if trap {
                                let r = pyreal_primitives::num::math::hypotf(
                                    p.x - frame.origin.x,
                                    p.y - frame.origin.y,
                                );
                                self.trap_gate(near.sqrt(), r, body, (max.x - min.x) / 2.0)
                            } else {
                                gate
                            };
                            match (gates.get(&i).copied(), gate) {
                                (Some(Gate::Blocked), _) => {}
                                // Where two keep-outs meet, the dearer of each.
                                (Some(Gate::Penalty(c0, w0)), Gate::Penalty(c, w)) => {
                                    gates.insert(i, Gate::Penalty(c0.max(c), w0.max(w)));
                                }
                                _ => {
                                    gates.insert(i, gate);
                                }
                            }
                        }
                    }
                }
            }
        }
        (gates, ids)
    }

    /// The gate of a place `off` metres from a trap's column of `reach` and `r` level from its
    /// middle, the body's clearance `body` round it: within that, where the plate fires, it costs
    /// [`NavConfig::trap_cost`] to enter; in the sway round it only by the metre. Each metre is
    /// dearer the nearer the middle, so a way that cannot keep out passes as far off as it can.
    /// With [`NavConfig::traps_block`] it is a wall to half its sway.
    fn trap_gate(&self, off: f32, r: f32, body: f32, reach: f32) -> Gate {
        let c = &self.config;
        let band = c.trap_depth_cost / 4.0;
        if off < body + c.trap_sway / 2.0 && c.traps_block {
            Gate::Blocked
        } else if off < body {
            let depth = (1.0 - r / (reach + body)).clamp(0.0, 1.0);
            Gate::Penalty(c.trap_cost, band + (c.trap_depth_cost - band) * depth)
        } else {
            let t = (1.0 - (off - body) / c.trap_sway.max(0.01)).clamp(0.0, 1.0);
            Gate::Penalty(0.0, band * t)
        }
    }

    /// Plan a route from `from` to `to`: inside one dungeon, or outdoors across a window of
    /// landblocks and into and out of the buildings in it.
    ///
    /// # Errors
    /// [`NoPath`] says why there is none.
    pub fn plan(&mut self, from: &Position, to: &Position) -> Result<NavPath, NoPath> {
        self.run_route(Task::exact(*from, *to, Want::Route))
            .map(|(p, _)| p)
    }

    /// Plan a route from `from` to `to`, or, where the body cannot stand at `to` or walk there
    /// (a shopkeeper behind a counter, someone in a booth with a window to the street), to the
    /// place nearest it that the body can walk to, within `reach` across and a body's height up
    /// or down. The route's [`NavPath::goal_offset`] says how far short it ends.
    ///
    /// # Errors
    /// [`NoPath`] says why there is none: [`NoPath::NoStandingPlace`] for the goal when no place
    /// within `reach` is clear, [`NoPath::Unreachable`] when none of them is walked to.
    pub fn plan_near(
        &mut self,
        from: &Position,
        to: &Position,
        reach: f32,
    ) -> Result<NavPath, NoPath> {
        self.run_route(Task::exact(*from, *to, Want::Approach(reach)))
            .map(|(p, _)| p)
    }

    /// Plan a route and walk it with `check`, the body's own movement. A leg the body cannot
    /// walk straight is walked through the places the search went through instead; where even
    /// that fails, the places around where the body stopped are taken out and the route is
    /// planned again, up to `attempts` times.
    ///
    /// # Errors
    /// [`NoPath`] when no route remains; the report says what was tried.
    pub fn plan_checked(
        &mut self,
        from: &Position,
        to: &Position,
        check: &mut dyn SegmentCheck,
        attempts: usize,
    ) -> (Result<NavPath, NoPath>, CheckReport) {
        let mut report = CheckReport::default();
        for _ in 0..attempts.max(1) {
            report.plans += 1;
            let mut path = match self.plan(from, to) {
                Ok(p) => p,
                Err(e) => return (Err(e), report),
            };
            match walk_path(&mut path, check, &mut report) {
                Ok(()) => {
                    report.walked = true;
                    return (Ok(path), report);
                }
                Err(stopped) => {
                    let Ok(ri) = self.region_index(from, to) else {
                        return (Err(NoPath::Unreachable), report);
                    };
                    let radius = self.config.agent.radius;
                    let region = &mut self.regions[ri];
                    let at = region.to_region(&stopped);
                    report.repaired_places += region.repair_around(at, radius);
                }
            }
        }
        (Err(NoPath::Unreachable), report)
    }
}

/// Walk every leg; a failed leg is walked again through its places. `Err` carries the place
/// past which the body could not go.
fn walk_path(
    path: &mut NavPath,
    check: &mut dyn SegmentCheck,
    report: &mut CheckReport,
) -> Result<(), Position> {
    let Some(first) = path.waypoints.first().map(|w| w.position) else {
        return Ok(());
    };
    if !check.place(&first) {
        return Err(first);
    }
    let mut i = 0;
    while i + 1 < path.waypoints.len() {
        let target = path.waypoints[i + 1].position;
        let out = check.walk(&target);
        report.legs += 1;
        report.distance += out.distance;
        report.seconds += out.seconds;
        if out.reached {
            i += 1;
            continue;
        }
        report.failed_legs += 1;
        if path.legs[i].len() < 2 {
            // Already one place apart: there is nothing finer to walk.
            return Err(toward(&out.at, &target, 0.4));
        }
        // Walk the leg again through its places, from where it started.
        report.refined_legs += 1;
        if !check.place(&path.waypoints[i].position) {
            return Err(path.waypoints[i].position);
        }
        path.densify_leg(i);
    }
    Ok(())
}

/// The position `d` across from `a` toward `b`, at `a`'s height, in `a`'s cell.
fn forward_of(a: &Position, b: &Position, d: f32) -> Position {
    let (ga, gb) = (global(a), global(b));
    let (dx, dy) = (gb.x - ga.x, gb.y - ga.y);
    let l = (dx * dx + dy * dy).sqrt();
    let mut out = *a;
    if l > 1e-4 {
        out.frame.origin.x += dx * d / l;
        out.frame.origin.y += dy * d / l;
    }
    out
}

/// The position `d` along the line from `a` to `b` (in `a`'s cell), or `b` if it is nearer.
fn toward(a: &Position, b: &Position, d: f32) -> Position {
    let (ga, gb) = (global(a), global(b));
    let l = dist(ga, gb);
    if l <= d || l <= 0.0 {
        return *b;
    }
    let v = sub(gb, ga);
    let mut out = *a;
    out.frame.origin = Vec3::new(
        a.frame.origin.x + v.x * d / l,
        a.frame.origin.y + v.y * d / l,
        a.frame.origin.z + v.z * d / l,
    );
    out
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_path(
    region: &Region,
    from: &Position,
    to: &Position,
    chain: &[u32],
    kept: &[u32],
    gates: &Gates,
    door_ids: &[ObjectId],
    steps: Steps,
) -> NavPath {
    let gate = |p: u32| gates.of(p);
    let mut waypoints = Vec::with_capacity(kept.len() + 1);
    let mut legs: Vec<Vec<Position>> = Vec::with_capacity(kept.len());
    let start = region.position(kept[0]);
    let mut from_body = *from;
    from_body.frame.rotation = Quat::IDENTITY;
    let start_apart = global_distance(from, &start) > region.spacing;
    waypoints.push(Waypoint {
        position: if start_apart { from_body } else { start },
        action: None,
    });
    if start_apart {
        waypoints.push(Waypoint {
            position: start,
            action: None,
        });
        legs.push(vec![start]);
    }
    let mut c = 0;
    for &k in &kept[1..] {
        let mut leg = Vec::new();
        while c + 1 < chain.len() {
            c += 1;
            leg.push(region.position(chain[c]));
            if chain[c] == k {
                break;
            }
        }
        // A waypoint followed by a door place: open the door here.
        if let (Gate::Free, Gate::Door(d, _)) = (gate(*chain_before(chain, c, &leg)), gate(k)) {
            if let Some(last) = waypoints.last_mut() {
                last.action = door_ids
                    .get(usize::from(d))
                    .map(|id| WaypointAction::OpenDoor(*id));
            }
        }
        waypoints.push(Waypoint {
            position: region.position(k),
            action: None,
        });
        legs.push(leg);
    }
    let goal_offset = waypoints
        .last()
        .map_or(0.0, |w| global_distance(&w.position, to));
    // How far each corner may be cut across: none at a door, nor through one.
    let points: Vec<Vec3> = waypoints
        .iter()
        .map(|w| region.to_region(&w.position))
        .collect();
    let mut cuts = vec![0.0; waypoints.len()];
    for i in 1..waypoints.len().saturating_sub(1) {
        if waypoints[i].action.is_none() {
            cuts[i] = region.corner_cut(points[i - 1], points[i], points[i + 1], steps, gates);
        }
    }
    NavPath {
        waypoints,
        legs,
        goal_offset,
        cuts,
    }
}

/// The place the chain stood on just before the leg that ends at index `c`.
fn chain_before<'a>(chain: &'a [u32], c: usize, leg: &[Position]) -> &'a u32 {
    let back = leg.len();
    &chain[c.saturating_sub(back)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journey::{plan_journey, JourneyConfig, Leg, Realm};
    use crate::path::End;
    use crate::portals::{EdgeSource, PortalEdge};
    use pyreal_physics::source::{CellPortal, EnvCellGeometry};
    use pyreal_physics::Polygon;
    use pyreal_primitives::{DataId, Frame};

    /// Rooms, their floors and walls.
    struct Rooms(Vec<Arc<EnvCellGeometry>>);

    impl NavSource for Rooms {
        fn env_cell(&self, cell: CellId) -> Option<Arc<EnvCellGeometry>> {
            self.0.iter().find(|c| c.id == cell).cloned()
        }
        fn setup(&self, _id: DataId) -> Option<Arc<SetupGeometry>> {
            None
        }
    }

    const CELL: CellId = CellId(0x0001_0100);

    /// A floor from `(x0, y0)` to `(x1, y1)`.
    fn floor(x0: f32, y0: f32, x1: f32, y1: f32) -> Polygon {
        Polygon::new(vec![
            Vec3::new(x0, y0, 0.0),
            Vec3::new(x1, y0, 0.0),
            Vec3::new(x1, y1, 0.0),
            Vec3::new(x0, y1, 0.0),
        ])
    }

    /// A wall from `(x0, y0)` to `(x1, y1)`, 2.5 m high.
    fn wall(x0: f32, y0: f32, x1: f32, y1: f32) -> Polygon {
        Polygon::new(vec![
            Vec3::new(x0, y0, 0.0),
            Vec3::new(x1, y1, 0.0),
            Vec3::new(x1, y1, 2.5),
            Vec3::new(x0, y0, 2.5),
        ])
    }

    /// A room 12 m by 6 m with a booth in its corner, `x` 8 to 12 and `y` 0 to 3, walled on its two
    /// inner sides; the wall along `y` 3 runs from `x` 8 to `gap`, open from there to the room's
    /// edge.
    fn room_with_booth(gap: f32) -> NavWorld<Rooms> {
        let cell = EnvCellGeometry {
            id: CELL,
            frame: Frame::default(),
            physics_polygons: vec![
                floor(0.0, 0.0, 12.0, 6.0),
                wall(8.0, 0.0, 8.0, 3.0),
                wall(8.0, 3.0, gap, 3.0),
            ],
            ..EnvCellGeometry::default()
        };
        NavWorld::new(Rooms(vec![Arc::new(cell)]), NavConfig::default())
    }

    fn at(x: f32, y: f32) -> Position {
        in_cell(CELL, x, y)
    }

    fn in_cell(cell: CellId, x: f32, y: f32) -> Position {
        Position::new(cell, Frame::new(Vec3::new(x, y, 0.0), Quat::IDENTITY))
    }

    fn end(p: &NavPath) -> Vec3 {
        p.waypoints
            .last()
            .expect("a route has an end")
            .position
            .frame
            .origin
    }

    /// A flat landblock at height 20.
    struct Land {
        land: Arc<pyreal_physics::LandblockCollision>,
        cells: Vec<Arc<EnvCellGeometry>>,
    }

    impl NavSource for Land {
        fn env_cell(&self, cell: CellId) -> Option<Arc<EnvCellGeometry>> {
            self.cells.iter().find(|c| c.id == cell).cloned()
        }
        fn setup(&self, _id: DataId) -> Option<Arc<SetupGeometry>> {
            None
        }
        fn landblock(
            &self,
            id: pyreal_primitives::LandblockId,
        ) -> Option<Arc<pyreal_physics::LandblockCollision>> {
            (self.land.id == id).then(|| Arc::clone(&self.land))
        }
    }

    /// From the land to a dungeon cell under it is disconnected, and says so rather than
    /// rebuilding the outdoor window for ever.
    #[test]
    fn a_route_from_the_land_to_a_dungeon_is_disconnected() {
        use pyreal_physics::globals::LAND_HEIGHT_TABLE_LEN;
        use pyreal_physics::land::VERTEX_COUNT;
        let mut table = [0.0_f32; LAND_HEIGHT_TABLE_LEN];
        table[10] = 20.0;
        let land = pyreal_physics::LandblockCollision::build(
            pyreal_primitives::LandblockId(0x1010),
            Box::new([10; VERTEX_COUNT]),
            Box::new([0; VERTEX_COUNT]),
            false,
            8,
            &table,
        )
        .expect("a flat block");
        let dungeon = CellId(0x1010_0105);
        let cell = EnvCellGeometry {
            id: dungeon,
            frame: Frame::default(),
            physics_polygons: vec![floor(0.0, 0.0, 10.0, 10.0)],
            ..EnvCellGeometry::default()
        };
        let config = NavConfig {
            margin_blocks: 0,
            ..NavConfig::default()
        };
        let mut nav = NavWorld::new(
            Land {
                land: Arc::new(land),
                cells: vec![Arc::new(cell)],
            },
            config,
        );
        let from = Position::new(
            CellId(0x1010_0001),
            Frame::new(Vec3::new(10.0, 10.0, 20.0), Quat::IDENTITY),
        );
        let to = in_cell(dungeon, 5.0, 5.0);
        let mut task = Task::route(from, to, None);
        let mut done = None;
        for _ in 0..20 {
            let mut budget = 2_000_000_u64;
            if let Some(d) = nav.advance(&mut task, &mut budget) {
                done = Some(d);
                break;
            }
        }
        assert!(
            matches!(
                done,
                Some(crate::task::Done::Route(Err(NoPath::Disconnected { .. })))
            ),
            "{done:?}"
        );
        // The land has no rooms to patrol, and says that it is the land.
        assert_eq!(nav.room_build(&from).err().as_deref(), Some("outdoors"));
    }

    #[test]
    fn an_approach_to_a_walled_in_place_ends_at_the_nearest_place_walked_to_within_reach() {
        let mut nav = room_with_booth(12.0);
        let (from, inside) = (at(2.0, 2.0), at(10.0, 1.5));
        assert_eq!(
            nav.plan(&from, &inside),
            Err(NoPath::Unreachable),
            "premise: the booth is walled in"
        );
        let route = nav.plan_near(&from, &inside, 2.5).expect("a route near it");
        let e = end(&route);
        assert!(e.y > 3.0, "the route ends outside the booth's wall: {e:?}");
        assert!(
            (e.x - 10.0).abs() < 0.3,
            "right across the wall from it: {e:?}"
        );
        assert!(
            route.goal_offset > 2.0 && route.goal_offset <= 2.5,
            "{}",
            route.goal_offset
        );
        // With nothing outside the booth within reach, there is no route.
        assert_eq!(nav.plan_near(&from, &inside, 1.0), Err(NoPath::Unreachable));
    }

    #[test]
    fn an_approach_goes_to_the_place_itself_through_a_way_in_even_round_the_far_side() {
        // The booth opens at its far corner: the place inside is reached round the wall, a longer
        // walk than to the wall's near side.
        let mut nav = room_with_booth(10.5);
        let (from, inside) = (at(2.0, 2.0), at(9.0, 1.5));
        let route = nav.plan_near(&from, &inside, 2.5).expect("a route in");
        let e = end(&route);
        assert!(
            e.y < 3.0 && e.x > 8.0,
            "the route ends inside the booth: {e:?}"
        );
        assert!(route.goal_offset < 0.3, "{}", route.goal_offset);
        assert!(
            route
                .waypoints
                .iter()
                .any(|w| w.position.frame.origin.x > 10.5),
            "through the opening"
        );
    }

    #[test]
    fn an_approach_with_no_clear_place_within_reach_has_no_standing_place() {
        let mut nav = room_with_booth(12.0);
        let off_the_floor =
            Position::new(CELL, Frame::new(Vec3::new(30.0, 30.0, 0.0), Quat::IDENTITY));
        assert_eq!(
            nav.plan_near(&at(2.0, 2.0), &off_the_floor, 2.5),
            Err(NoPath::NoStandingPlace(End::Goal))
        );
    }

    /// A route with no way is remembered: asked again from a step on, it is answered from memory,
    /// until anything in the world changes.
    #[test]
    fn a_route_with_no_way_is_answered_from_memory_until_the_world_changes() {
        let mut nav = room_with_booth(12.0);
        let off_the_floor =
            Position::new(CELL, Frame::new(Vec3::new(30.0, 30.0, 0.0), Quat::IDENTITY));
        assert!(
            nav.plan(&at(2.0, 2.0), &at(5.0, 2.0)).is_ok(),
            "the region built"
        );
        assert!(nav.failed.is_empty(), "a way is never remembered");
        let first = nav.plan(&at(2.0, 2.0), &off_the_floor);
        assert!(first.is_err());
        assert_eq!(nav.failed.len(), 1, "remembered");
        assert_eq!(nav.plan(&at(2.3, 2.0), &off_the_floor), first, "a step on");
        assert_eq!(nav.failed.len(), 1, "answered from memory");
        nav.set_obstacle(Obstacle {
            id: ObjectId(1),
            position: at(6.0, 5.0),
            setup: Arc::new(SetupGeometry::default()),
            scale: 1.0,
            kind: ObstacleKind::Solid,
        });
        assert!(nav.failed.is_empty(), "forgotten when the world changes");
    }

    /// A dungeon of three rooms: the first and second joined by a doorway, the third apart from
    /// both, though only a wall's width from the first.
    fn dungeon_of_two_parts() -> NavWorld<Rooms> {
        let (a, b, c) = (CELL, CellId(0x0001_0101), CellId(0x0001_0102));
        let doorway = |to: CellId| CellPortal {
            other_cell_id: to.0,
            portal: wall(12.0, 0.0, 12.0, 6.0),
            portal_side: true,
            other_portal_id: 0,
            exact_match: false,
        };
        let room = |id: CellId, floor: Polygon, portals: Vec<CellPortal>| {
            Arc::new(EnvCellGeometry {
                id,
                frame: Frame::default(),
                physics_polygons: vec![floor],
                portals,
                ..EnvCellGeometry::default()
            })
        };
        NavWorld::new(
            Rooms(vec![
                room(a, floor(0.0, 0.0, 12.0, 6.0), vec![doorway(b)]),
                room(b, floor(12.0, 0.0, 24.0, 6.0), vec![doorway(a)]),
                room(c, floor(0.0, 7.0, 12.0, 13.0), Vec::new()),
            ]),
            NavConfig::default(),
        )
    }

    #[test]
    fn a_dungeon_is_as_many_realms_as_parts_its_cells_join_and_a_journey_between_them_takes_its_portal(
    ) {
        let nav = dungeon_of_two_parts();
        let (a, b, c) = (CELL, CellId(0x0001_0101), CellId(0x0001_0102));
        let realm = |p: &Position| nav.realm(p);
        assert_eq!(realm(&in_cell(a, 2.0, 2.0)), Some(Realm::Part(a)));
        assert_eq!(
            realm(&in_cell(b, 20.0, 2.0)),
            Some(Realm::Part(a)),
            "joined"
        );
        assert_eq!(realm(&in_cell(c, 2.0, 10.0)), Some(Realm::Part(c)), "apart");
        // A portal in the first room sends to the third: the journey there walks to it and takes
        // it, though the third room is only a few metres from the start as the crow flies.
        let portal = PortalEdge {
            source: EdgeSource::Learned,
            wcid: Some(1),
            name: String::from("Portal"),
            from: in_cell(b, 22.0, 3.0),
            to: Some(in_cell(c, 10.0, 10.0)),
            verified: 0,
            uses: 0,
            failures: 0,
            levels: (None, None),
            retired: None,
            requires: Vec::new(),
            traits: Vec::new(),
        };
        let j = plan_journey(
            &in_cell(a, 2.0, 5.0),
            &in_cell(c, 2.0, 8.0),
            &[&portal],
            &[],
            &realm,
            &JourneyConfig::default(),
        )
        .expect("a journey");
        assert!(
            matches!(
                j.legs.as_slice(),
                [Leg::Walk { .. }, Leg::Portal { .. }, Leg::Walk { .. }]
            ),
            "{:?}",
            j.legs
        );
    }

    /// Rooms in a row, each with the surfaces its floor is drawn with.
    struct Floored {
        rooms: Vec<Arc<EnvCellGeometry>>,
        floors: HashMap<u32, Vec<u32>>,
    }

    impl NavSource for Floored {
        fn env_cell(&self, cell: CellId) -> Option<Arc<EnvCellGeometry>> {
            self.rooms.iter().find(|c| c.id == cell).cloned()
        }
        fn setup(&self, _id: DataId) -> Option<Arc<SetupGeometry>> {
            None
        }
        fn floor_surfaces(&self, cell: CellId) -> Vec<u32> {
            self.floors.get(&cell.0).cloned().unwrap_or_default()
        }
    }

    /// Five rooms 12 m by 6 m in a row along `x`, each joined to the next by a doorway the width
    /// of the room; the middle one floored with lava (`0x0800_0002`), the others with stone.
    fn row_with_lava() -> NavWorld<Floored> {
        let id = |i: u32| CellId(0x0001_0100 + i);
        let doorway = |x: f32, to: u32| CellPortal {
            other_cell_id: id(to).0,
            portal: wall(x, 0.0, x, 6.0),
            portal_side: true,
            other_portal_id: 0,
            exact_match: false,
        };
        #[allow(clippy::cast_precision_loss)]
        let rooms = (0..5_u32)
            .map(|i| {
                let x = 12.0 * i as f32;
                let mut portals = Vec::new();
                if i > 0 {
                    portals.push(doorway(x, i - 1));
                }
                if i < 4 {
                    portals.push(doorway(x + 12.0, i + 1));
                }
                Arc::new(EnvCellGeometry {
                    id: id(i),
                    frame: Frame::default(),
                    physics_polygons: vec![floor(x, 0.0, x + 12.0, 6.0)],
                    portals,
                    ..EnvCellGeometry::default()
                })
            })
            .collect();
        let floors = (0..5_u32)
            .map(|i| {
                (
                    id(i).0,
                    vec![if i == 2 { 0x0800_0002 } else { 0x0800_0001 }],
                )
            })
            .collect();
        NavWorld::new(Floored { rooms, floors }, NavConfig::default())
    }

    /// Hurt in the lava room, the planner marks its floor's surface, which one room in five uses,
    /// and keeps routes out of every room floored with it; a route starting in it walks out. Hurt
    /// on the stone, used by most rooms, nothing is marked.
    #[test]
    fn a_floor_that_hurt_is_learned_by_its_surface_and_its_rooms_kept_out_of_routes() {
        let mut nav = row_with_lava();
        let cell = |i: u32| CellId(0x0001_0100 + i);
        let (start, end) = (in_cell(cell(0), 2.0, 3.0), in_cell(cell(4), 56.0, 3.0));
        assert!(
            nav.plan(&start, &end).is_ok(),
            "through the lava room at first"
        );
        assert!(
            nav.learn_hazard(&in_cell(cell(1), 20.0, 3.0)).is_empty(),
            "stone is the dungeon's common floor"
        );
        assert_eq!(
            nav.learn_hazard(&in_cell(cell(2), 30.0, 3.0)),
            [0x0800_0002]
        );
        assert_eq!(nav.hazard_surfaces(0x0001), [0x0800_0002]);
        assert!(
            nav.plan(&start, &end).is_err(),
            "no way but through the lava"
        );
        assert!(
            nav.plan(&in_cell(cell(2), 30.0, 3.0), &end).is_ok(),
            "from inside it, out"
        );
    }

    /// A floor from `(x0, y0)` to `(x1, y1)`, rising from `z0` along `x0` to `z1` along `x1`.
    fn slope(x0: f32, y0: f32, x1: f32, y1: f32, z0: f32, z1: f32) -> Polygon {
        Polygon::new(vec![
            Vec3::new(x0, y0, z0),
            Vec3::new(x1, y0, z1),
            Vec3::new(x1, y1, z1),
            Vec3::new(x0, y1, z0),
        ])
    }

    /// A low floor 12 m by 10 m and beside it a high one a metre up, 8 m by 6 m; with `ramp`, a
    /// ramp beside the high floor rising from the low floor's level to the high floor's.
    fn ledge(ramp: bool) -> NavWorld<Rooms> {
        let mut floors = vec![
            slope(0.0, 0.0, 12.0, 10.0, 0.0, 0.0),
            slope(12.0, 0.0, 20.0, 6.0, 1.0, 1.0),
        ];
        if ramp {
            floors.push(slope(12.0, 6.0, 20.0, 10.0, 0.0, 1.0));
        }
        let cell = EnvCellGeometry {
            id: CELL,
            frame: Frame::default(),
            physics_polygons: floors,
            ..EnvCellGeometry::default()
        };
        NavWorld::new(Rooms(vec![Arc::new(cell)]), NavConfig::default())
    }

    #[test]
    fn a_ledge_higher_than_a_step_parts_the_patches_and_the_route_climbs_the_ramp_beside_it() {
        let low = at(2.0, 5.0);
        let high = Position::new(CELL, Frame::new(Vec3::new(18.0, 3.0, 1.0), Quat::IDENTITY));
        let mut nav = ledge(false);
        assert_eq!(
            nav.plan(&low, &high),
            Err(NoPath::Unreachable),
            "no way up the ledge"
        );
        let mut nav = ledge(true);
        let route = nav.plan(&low, &high).expect("a route up the ramp");
        assert!(
            route.legs.iter().flatten().any(|p| p.frame.origin.y > 6.0),
            "by the ramp: {:?}",
            route.waypoints
        );
        let region = nav.region(CELL).expect("built");
        let steps = nav_steps();
        let mut places = 0;
        for i in region.places().filter(|&i| region.is_clear(i)) {
            places += 1;
            let p = region.patch_of(i).expect("every clear place is in a patch");
            let (ix, iy, z) = region.column_and_z(i);
            assert_eq!(region.patch_place(p, ix, iy), Some(i));
            // Its neighbours in the patch are a step from it, up or down.
            for (dx, dy) in [(1, 0), (0, 1)] {
                if let Some(j) = region.patch_place(p, ix + dx, iy + dy) {
                    let dz = region.column_and_z(j).2 - z;
                    assert!(dz.abs() <= steps, "{dz} between neighbours of a patch");
                }
            }
        }
        assert!(
            region.patches.len() * 50 <= places,
            "{} patches for {places} places",
            region.patches.len()
        );
    }

    /// The step a patch's neighbouring places may differ by.
    fn nav_steps() -> f32 {
        let c = NavConfig::default();
        c.max_rise.min(c.max_drop)
    }

    #[test]
    fn a_barrier_reaches_its_own_landblock_and_those_across_the_edges_its_cell_lies_on() {
        let mut nav = ledge(true);
        // A cell inside landblock 0x1010, and the one in its far corner.
        let (inner, corner) = (0x1010_001B, 0x1010_0040);
        let alone = |x: i32, y: i32| (x, y, x, y);
        nav.set_fenced_cells([CellId(inner), CellId(corner)]);
        assert_eq!(nav.fences_for(alone(0x10, 0x10)), vec![inner, corner]);
        let across: Vec<(i32, i32)> = (0x0F..=0x11)
            .flat_map(|x| (0x0F..=0x11).map(move |y| (x, y)))
            .filter(|&(x, y)| (x, y) != (0x10, 0x10) && !nav.fences_for(alone(x, y)).is_empty())
            .collect();
        assert_eq!(
            across,
            vec![(0x10, 0x11), (0x11, 0x10), (0x11, 0x11)],
            "the corner cell's barrier reaches the three across its corner"
        );
        assert_eq!(nav.fences_for(alone(0x11, 0x11)), vec![corner]);
        assert_eq!(nav.fences_for((0x0E, 0x0E, 0x0F, 0x0F)), Vec::<u32>::new());
        // An interior cell fences no land.
        nav.set_fenced_cells([CellId(0x1010_0105)]);
        assert!(nav.fences_for(alone(0x10, 0x10)).is_empty());
    }
}
