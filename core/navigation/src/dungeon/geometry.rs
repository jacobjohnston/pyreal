//! The openings, floors and walls of a dungeon landblock, for laying routes, ported from RynthAi's
//! `DungeonGeometry.cs`. The cell graph says two cells share an opening; this says where it is, how
//! wide and which way it faces, from the portal polygons of the drawn cells, one in each of the two
//! cells at the same spot. A narrow opening gets points centred in front of it and beyond it, and
//! one 8 m wide or more joins two cells of one room. Floors (the collision polygons that face up)
//! and walls (the upright drawn polygons) say whether a straight line across a room stays on its
//! floor and clear of its walls, and how far a body standing somewhere is from anything it cannot
//! walk into. The objects the cells place ([`solid`]) join the walls by what they put in a body's
//! way. Everything is in metres in the landblock's own space, where RynthAi works in world units
//! 192 m a landblock further on, which buckets the 4 m grid the same.

mod placed;
pub mod solid;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use pyreal_primitives::num::math::{cos, sin};
use pyreal_primitives::num::to_i32_f64;
use pyreal_primitives::Vec3;

use super::floor_map::{FloorInput, FloorMap};
use super::graph::{Graph, Node};

pub use placed::{
    PlacedClass, PlacedInfo, PlacedObjectOptions, PLACED_BAND_HIGH, PLACED_BAND_LOW, STEP_OVER_TOP,
};
pub use solid::{PlacedBand, PlacedShape, PlacedSolid};

/// An opening at least this wide joins two cells of one room (`WideOpeningMeters`). Corridor and
/// doorway openings are about 5 m; 0x6346 has 5.3 m (568 pairs), 7 m (2), 10 m (60) and 14 m (35).
pub const WIDE_OPENING_METERS: f64 = 8.0;
/// Portal polygons in two cells are the same opening when their centres are this near
/// (`PairTolerance`).
const PAIR_TOLERANCE: f64 = 1.5;
/// A floor counts under a point when it is at most this far above it (`FloorAbove`).
const FLOOR_ABOVE: f64 = 1.0;
/// ... and at most this far below it (`FloorBelow`).
const FLOOR_BELOW: f64 = 4.0;
/// Walls that matter for a straight line reach into this band over the floor; lips and kerbs snag
/// at doorways, so it starts low (`WallBandLow`).
const WALL_BAND_LOW: f64 = 0.25;
/// The top of that band (`WallBandHigh`).
const WALL_BAND_HIGH: f64 = 1.8;
/// The walkable slope limit, `PhysicsGlobals.FloorZ` of 0.66417, about 48 degrees. A steeper floor
/// polygon is a slope a body slides off, so it bounds the floor (`WalkableNz`).
pub const WALKABLE_NZ: f64 = 0.664;
/// The clearance grid's bucket in metres (`GridCell`).
const GRID_CELL: f64 = 4.0;
/// Clearance is probed along this many directions (`ProbeDirs`).
pub const PROBE_DIRS: usize = 16;
/// ... in steps this long (`ProbeStep`).
const PROBE_STEP: f64 = 0.1;
/// The height change allowed between two probe steps 0.1 m apart. A 48 degree slope rises 0.11 and
/// a stair 0.25, more is a ledge (`ProbeMaxRise`).
const PROBE_MAX_RISE: f64 = 0.3;
/// A wall counts for clearance when it reaches into this band over the floor. Lower lips are
/// stepped over (`ClearWallLow`).
const CLEAR_WALL_LOW: f64 = 0.45;
/// The top of that band (`ClearWallHigh`).
const CLEAR_WALL_HIGH: f64 = 1.8;
/// Past this many remembered clearances the memory starts again.
const CLEARANCE_MEMO_MAX: usize = 200_000;
/// The clearance a floor needs somewhere to be stood on, a spot 0.7 m across.
pub const ROOM_TO_STAND: f64 = 0.35;
/// The grid [`DungeonGeometry::has_room_to_stand`] looks for that spot on.
const ROOM_TO_STAND_STEP: f64 = 0.25;

/// One opening between two cells (`DungeonDoorway`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Doorway {
    pub cell_a: u32,
    pub cell_b: u32,
    /// The centre of the opening at floor level, its z the lowest vertex.
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// The level unit normal, from `cell_a` into `cell_b`.
    pub nx: f64,
    pub ny: f64,
    /// The opening's level width.
    pub width: f64,
}

impl Doorway {
    /// The opening joins two cells of one room (`IsWide`).
    #[must_use]
    pub fn is_wide(&self) -> bool {
        self.width >= WIDE_OPENING_METERS
    }

    /// The normal out of `from_cell` through the opening (`NormalFrom`).
    #[must_use]
    pub fn normal_from(&self, from_cell: u32) -> (f64, f64) {
        if from_cell == self.cell_a {
            (self.nx, self.ny)
        } else {
            (-self.nx, -self.ny)
        }
    }
}

/// One portal polygon on its own: centre at floor level, level facing (either way round), width
/// and top, what `TryOpening` gives.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Opening {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub nx: f64,
    pub ny: f64,
    pub width: f64,
    pub top: f64,
}

/// A wall near a point, for inspection: its footprint, its height range at the nearest point and
/// its distance, what `WallsNear` lists.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallNear {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub z_min: f64,
    pub z_max: f64,
    pub dist: f64,
}

/// A wall's footprint and height range (`WallSeg`).
#[derive(Debug, Clone)]
struct WallSeg {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    z_min: f64,
    z_max: f64,
    /// The wall polygon, for its height at a point along it.
    poly: Option<Arc<[Vec3]>>,
}

impl WallSeg {
    /// The wall's height range straight above `(x, y)`, a point on its footprint. A wall over a
    /// ramp, or the face above an arch, doesn't reach down to the floor all along (`ZRangeAt`).
    fn z_range_at(&self, x: f64, y: f64) -> (f64, f64) {
        let Some(poly) = &self.poly else {
            return (self.z_min, self.z_max);
        };
        let (mut ux, mut uy) = (self.x1 - self.x0, self.y1 - self.y0);
        let len = (ux * ux + uy * uy).sqrt();
        if len < 1e-9 {
            return (self.z_min, self.z_max);
        }
        ux /= len;
        uy /= len;
        let s = (x - self.x0) * ux + (y - self.y0) * uy;
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        let n = poly.len();
        for i in 0..n {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            let sa = (f64::from(a.x) - self.x0) * ux + (f64::from(a.y) - self.y0) * uy;
            let sb = (f64::from(b.x) - self.x0) * ux + (f64::from(b.y) - self.y0) * uy;
            if s < sa.min(sb) - 1e-6 || s > sa.max(sb) + 1e-6 {
                continue;
            }
            if (sb - sa).abs() < 1e-9 {
                lo = lo.min(f64::from(a.z.min(b.z)));
                hi = hi.max(f64::from(a.z.max(b.z)));
                continue;
            }
            let z = f64::from(a.z) + f64::from(b.z - a.z) * (s - sa) / (sb - sa);
            lo = lo.min(z);
            hi = hi.max(z);
        }
        if lo <= hi {
            (lo, hi)
        } else {
            (self.z_min, self.z_max)
        }
    }
}

/// One floor polygon of the landblock with its plane and box (`FloorPoly`).
#[derive(Debug, Clone)]
struct FloorPoly {
    v: Arc<[Vec3]>,
    /// The unit normal and a point on the plane.
    nx: f64,
    ny: f64,
    nz: f64,
    px: f64,
    py: f64,
    pz: f64,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
    walkable: bool,
    /// The cell it is the floor of.
    cell: u32,
}

impl FloorPoly {
    fn height_at(&self, x: f64, y: f64) -> f64 {
        self.pz - (self.nx * (x - self.px) + self.ny * (y - self.py)) / self.nz
    }
}

/// One portal polygon: centre, floor height, mean height, level normal and width (`PortalPoly`).
#[derive(Debug, Clone, Copy, Default)]
struct PortalPoly {
    x: f64,
    y: f64,
    z: f64,
    centre_z: f64,
    nx: f64,
    ny: f64,
    width: f64,
}

/// A grid of 4 m buckets, each the indices of what crosses it, in the order they were added.
// ORDER-OK: lookup only.
type Grid = HashMap<(i32, i32), Vec<usize>>;

/// The openings, floors and walls of one dungeon landblock (`DungeonGeometry`).
#[derive(Debug, Default)]
pub struct DungeonGeometry {
    /// Kept in the order they were paired, as RynthAi's dictionary walks them.
    doorways: Vec<Doorway>,
    // ORDER-OK: lookup only.
    doorway_at: HashMap<u64, usize>,
    // ORDER-OK: lookup only.
    floors: HashMap<u32, Vec<Arc<[Vec3]>>>,
    // ORDER-OK: lookup only.
    walls: HashMap<u32, Vec<WallSeg>>,
    floor_all: Vec<FloorPoly>,
    floor_grid: Grid,
    wall_all: Vec<WallSeg>,
    wall_grid: Grid,
    placed_base: placed::PlacedLayer,
    placed_overlay: Option<placed::PlacedLayer>,
    // ORDER-OK: lookup only.
    clearance_memo: Mutex<HashMap<(i64, i64, i64, i64), f64>>,
    models: Mutex<solid::ModelCache>,
    /// Where a character can stand ([`FloorMap`]), built when first asked for
    /// (`FloorMapSource`, `FloorMap`).
    floor_map: Mutex<FloorSlot>,
    /// Each cell's neighbours in the dungeon's own graph, its ledges and blocked doorways closed
    /// (`_cachedGraph`): what a patrol's graph has closed besides is told from it.
    // ORDER-OK: lookup only.
    whole_graph: HashMap<u32, Vec<u32>>,
}

/// The floor map of a geometry: none to build, what to build it from, or built (`None` when the
/// dungeon gave none).
#[derive(Debug, Default)]
enum FloorSlot {
    #[default]
    Absent,
    Pending(Box<FloorInput>),
    Built(Option<Arc<FloorMap>>),
}

/// The order-free key of the cells `a` and `b` (`EdgeKey`).
#[must_use]
pub fn edge_key(a: u32, b: u32) -> u64 {
    if a < b {
        (u64::from(a) << 32) | u64::from(b)
    } else {
        (u64::from(b) << 32) | u64::from(a)
    }
}

fn grid_of(v: f64) -> i32 {
    to_i32_f64((v / GRID_CELL).floor())
}

impl DungeonGeometry {
    // ── Building ────────────────────────────────────────────────────────────

    /// The geometry for a cell graph (`Build`). `portal_polys` are the drawn polygons that are
    /// portals, `floor_polys` the collision floor polygons, `wall_polys` the other drawn polygons
    /// (only the upright ones are used), each with its cell and in the landblock's space. Any may
    /// be empty, which gives fewer doorways or no floor or wall checks.
    #[must_use]
    pub fn build(
        graph: &Graph,
        portal_polys: &[(u32, Vec<Vec3>)],
        floor_polys: &[(u32, Vec<Vec3>)],
        wall_polys: &[(u32, Vec<Vec3>)],
    ) -> Self {
        let mut g = Self::default();

        for (cell, v) in floor_polys {
            if v.len() < 3 || !is_upward_floor(v) {
                continue; // the floor list holds ceilings too
            }
            let v: Arc<[Vec3]> = Arc::from(v.as_slice());
            g.floors.entry(*cell).or_default().push(Arc::clone(&v));
            g.add_floor_to_grid(v, *cell);
        }

        for (cell, v) in wall_polys {
            if v.len() < 3 {
                continue;
            }
            let Some(seg) = try_wall_footprint(v) else {
                continue;
            };
            g.walls.entry(*cell).or_default().push(seg.clone());
            g.add_wall_to_grid(seg);
        }

        // ORDER-OK: lookup only.
        let mut portals: HashMap<u32, Vec<PortalPoly>> = HashMap::new();
        for (cell, v) in portal_polys {
            if v.len() < 3 {
                continue;
            }
            if let Some(pp) = try_portal_poly(v) {
                portals.entry(*cell).or_default().push(pp);
            }
        }

        for node in graph.values() {
            for &nb in &node.neighbors {
                if nb <= node.cell {
                    continue; // each edge once
                }
                let Some(other) = graph.get(&nb) else {
                    continue;
                };
                let (Some(a_list), Some(b_list)) = (portals.get(&node.cell), portals.get(&nb))
                else {
                    continue;
                };
                if let Some(door) = try_match(&g, node, other, a_list, b_list) {
                    let key = edge_key(node.cell, nb);
                    if let Some(&i) = g.doorway_at.get(&key) {
                        g.doorways[i] = door;
                    } else {
                        g.doorway_at.insert(key, g.doorways.len());
                        g.doorways.push(door);
                    }
                }
            }
        }
        g
    }

    /// What the floor map is built from when it is first asked for (`FloorMapSource`).
    pub fn set_floor_input(&mut self, input: FloorInput) {
        *self
            .floor_map
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            FloorSlot::Pending(Box::new(input));
    }

    /// Remembers the dungeon's own graph, for [`whole_neighbors`](Self::whole_neighbors).
    pub fn set_whole_graph(&mut self, graph: &Graph) {
        self.whole_graph = graph
            .values()
            .map(|n| (n.cell, n.neighbors.clone()))
            .collect();
    }

    /// The dungeon's own graph as each cell's neighbours, empty when none was given.
    // ORDER-OK: lookup only.
    #[must_use]
    pub fn whole_neighbors(&self) -> &HashMap<u32, Vec<u32>> {
        &self.whole_graph
    }

    /// Sets the floor map outright, `None` for a geometry without one.
    pub fn set_floor_map(&mut self, map: Option<FloorMap>) {
        *self
            .floor_map
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            FloorSlot::Built(map.map(Arc::new));
    }

    /// The floor map of the landblock, built the first time it is asked for, about half a second
    /// for a big dungeon; `None` without one (`FloorMap`).
    #[must_use]
    pub fn floor_map(&self) -> Option<Arc<FloorMap>> {
        let mut slot = self
            .floor_map
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let FloorSlot::Pending(input) = &*slot {
            let map = FloorMap::build(
                input.polys.iter().map(|(c, v)| (*c, v.as_slice())),
                input.objects.iter().map(|(c, v)| (*c, v.as_slice())),
                input.openings.iter().copied(),
            );
            *slot = FloorSlot::Built(map.map(Arc::new));
        }
        match &*slot {
            FloorSlot::Built(m) => m.clone(),
            _ => None,
        }
    }

    /// How many openings were paired (`DoorwayCount`).
    #[must_use]
    pub fn doorway_count(&self) -> usize {
        self.doorways.len()
    }

    /// How many cells have floor data (`FloorCellCount`).
    #[must_use]
    pub fn floor_cell_count(&self) -> usize {
        self.floors.len()
    }

    // ── Queries ─────────────────────────────────────────────────────────────

    /// The opening between cells `a` and `b`, either way round (`TryGetDoorway`).
    #[must_use]
    pub fn try_get_doorway(&self, a: u32, b: u32) -> Option<&Doorway> {
        self.doorway_at
            .get(&edge_key(a, b))
            .map(|&i| &self.doorways[i])
    }

    /// Every opening paired between two cells, in the order they were paired (`AllDoorways`). A
    /// closed ledge is gone from the graph and still here.
    #[must_use]
    pub fn all_doorways(&self) -> &[Doorway] {
        &self.doorways
    }

    /// The openings whose centre is within `r` of `(x, y)` and less than `dz` from height `z`
    /// (`DoorwaysNear`, whose `dz` defaults to 2).
    pub fn doorways_near(
        &self,
        x: f64,
        y: f64,
        z: f64,
        r: f64,
        dz: f64,
    ) -> impl Iterator<Item = &Doorway> + '_ {
        self.doorways.iter().filter(move |d| {
            (d.x - x) * (d.x - x) + (d.y - y) * (d.y - y) <= r * r && (d.z - z).abs() < dz
        })
    }

    /// The floor polygons that face up, each with its cell, in the order they were given. These
    /// are the floors the navigation planner looks a waypoint's cell up in
    /// (`GetDungeonMapFloorPolygons` kept to `IsUpwardFloor`).
    pub fn floor_polygons(&self) -> impl Iterator<Item = (u32, &[Vec3])> + '_ {
        self.floor_all.iter().map(|f| (f.cell, &*f.v))
    }

    /// The cell has floor data (`HasFloor`).
    #[must_use]
    pub fn has_floor(&self, cell: u32) -> bool {
        self.floors.contains_key(&cell)
    }

    /// Somewhere on the cell's floor a body has [`ROOM_TO_STAND`] all round. The top of a
    /// balustrade, 0.5 m wide, has floor data and no room.
    #[must_use]
    pub fn has_room_to_stand(&self, cell: u32) -> bool {
        let Some((x0, y0, x1, y1)) = self.try_cell_floor_bounds(cell) else {
            return false;
        };
        let step = ROOM_TO_STAND_STEP;
        let mut x = x0 + step / 2.0;
        while x < x1 {
            let mut y = y0 + step / 2.0;
            while y < y1 {
                if let Some(h) = self.try_cell_floor_height(cell, x, y, 0.0) {
                    if self.clearance(x, y, h, ROOM_TO_STAND) >= ROOM_TO_STAND - 1e-9 {
                        return true;
                    }
                }
                y += step;
            }
            x += step;
        }
        false
    }

    /// `(x, y)` is on one of the cell's floor polygons, that floor at most 1 m above and 4 m
    /// below `z`. False when the cell has no floor data (`OnCellFloor`).
    #[must_use]
    pub fn on_cell_floor(&self, cell: u32, x: f64, y: f64, z: f64) -> bool {
        let Some(list) = self.floors.get(&cell) else {
            return false;
        };
        list.iter().any(|v| {
            if !inside_polygon_2d(v, x, y) {
                return false;
            }
            let dz = z - floor_z_at(v);
            (-FLOOR_ABOVE..=FLOOR_BELOW).contains(&dz)
        })
    }

    /// The height of the cell's floor at `(x, y)`, the polygon nearest `z_ref` in height if
    /// several are under it. `None` off the cell's floor or with no floor data
    /// (`TryCellFloorHeight`).
    #[must_use]
    pub fn try_cell_floor_height(&self, cell: u32, x: f64, y: f64, z_ref: f64) -> Option<f64> {
        let list = self.floors.get(&cell)?;
        let mut best = f64::MAX;
        let mut h = 0.0;
        for v in list {
            if !inside_polygon_2d(v, x, y) {
                continue;
            }
            let (nx, ny, nz) = newell_normal(v);
            if nz.abs() < 1e-9 {
                continue;
            }
            let (mut px, mut py, mut pz) = (0.0, 0.0, 0.0);
            for q in v.iter() {
                px += f64::from(q.x);
                py += f64::from(q.y);
                pz += f64::from(q.z);
            }
            let n = len_f64(v.len());
            px /= n;
            py /= n;
            pz /= n;
            let fh = pz - (nx * (x - px) + ny * (y - py)) / nz;
            if (fh - z_ref).abs() < best {
                best = (fh - z_ref).abs();
                h = fh;
            }
        }
        (best < f64::MAX).then_some(h)
    }

    /// The box round the cell's floor polygons as `(min_x, min_y, max_x, max_y)`. `None` with no
    /// floor data (`TryCellFloorBounds`).
    #[must_use]
    pub fn try_cell_floor_bounds(&self, cell: u32) -> Option<(f64, f64, f64, f64)> {
        let list = self.floors.get(&cell)?;
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for v in list {
            for q in v.iter() {
                min_x = min_x.min(f64::from(q.x));
                max_x = max_x.max(f64::from(q.x));
                min_y = min_y.min(f64::from(q.y));
                max_y = max_y.max(f64::from(q.y));
            }
        }
        (min_x <= max_x).then_some((min_x, min_y, max_x, max_y))
    }

    /// `(x, y)` is on the floor of any of `cells`, or none of them has floor data to check
    /// against (`OnFloorOfAny`).
    #[must_use]
    pub fn on_floor_of_any(&self, cells: &[u32], x: f64, y: f64, z: f64) -> bool {
        let mut any_floor = false;
        for &c in cells {
            if !self.floors.contains_key(&c) {
                continue;
            }
            any_floor = true;
            if self.on_cell_floor(c, x, y, z) {
                return true;
            }
        }
        !any_floor
    }

    /// A body can walk the straight line from `(x0, y0)` to `(x1, y1)` inside `cells`, one room.
    /// The line and two lines `clearance` to either side stay on the room's floor, sampled every
    /// half metre, and cross none of its walls reaching into knee to head height (`SegmentClear`,
    /// whose `clearance` defaults to 0.5).
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn segment_clear(
        &self,
        cells: &[u32],
        x0: f64,
        y0: f64,
        z0: f64,
        x1: f64,
        y1: f64,
        z1: f64,
        clearance: f64,
    ) -> bool {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-6 {
            return true;
        }
        let ox = -dy / len * clearance;
        let oy = dx / len * clearance;

        let check_floor = cells.iter().any(|c| self.floors.contains_key(c));
        if check_floor {
            let steps = 1.max(to_i32_f64((len / 0.5).ceil()));
            for i in 0..=steps {
                let t = f64::from(i) / f64::from(steps);
                let (x, y, z) = (x0 + dx * t, y0 + dy * t, z0 + (z1 - z0) * t);
                if !self.on_floor_of_any(cells, x, y, z)
                    || !self.on_floor_of_any(cells, x + ox, y + oy, z)
                    || !self.on_floor_of_any(cells, x - ox, y - oy, z)
                {
                    return false;
                }
            }
        }

        // Walls: the cells' own and the placed objects' filed under them, and an overlay's.
        let z_lo = z0.min(z1) + WALL_BAND_LOW;
        let z_hi = z0.max(z1) + WALL_BAND_HIGH;
        let crossed = |by_cell: &HashMap<u32, Vec<WallSeg>>| {
            cells.iter().any(|c| {
                by_cell.get(c).is_some_and(|list| {
                    list.iter().any(|w| {
                        if w.z_max < z_lo || w.z_min > z_hi {
                            return false;
                        }
                        segments_cross(x0, y0, x1, y1, w.x0, w.y0, w.x1, w.y1)
                            || segments_cross(
                                x0 + ox,
                                y0 + oy,
                                x1 + ox,
                                y1 + oy,
                                w.x0,
                                w.y0,
                                w.x1,
                                w.y1,
                            )
                            || segments_cross(
                                x0 - ox,
                                y0 - oy,
                                x1 - ox,
                                y1 - oy,
                                w.x0,
                                w.y0,
                                w.x1,
                                w.y1,
                            )
                    })
                })
            })
        };
        if crossed(&self.walls) {
            return false;
        }
        self.placed_overlay
            .as_ref()
            .is_none_or(|o| !crossed(&o.cell_walls))
    }

    // ── Clearance from walls ────────────────────────────────────────────────

    fn add_floor_to_grid(&mut self, v: Arc<[Vec3]>, cell: u32) {
        let (nx, ny, nz) = newell_normal(&v);
        let len = (nx * nx + ny * ny + nz * nz).sqrt();
        if len < 1e-9 || nz <= 1e-9 {
            return;
        }
        let (mut sx, mut sy, mut sz) = (0.0, 0.0, 0.0);
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for p in v.iter() {
            let (x, y, z) = (f64::from(p.x), f64::from(p.y), f64::from(p.z));
            sx += x;
            sy += y;
            sz += z;
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        let n = len_f64(v.len());
        let f = FloorPoly {
            v,
            cell,
            nx: nx / len,
            ny: ny / len,
            nz: nz / len,
            px: sx / n,
            py: sy / n,
            pz: sz / n,
            min_x,
            min_y,
            max_x,
            max_y,
            walkable: nz / len >= WALKABLE_NZ,
        };
        let idx = self.floor_all.len();
        for gx in grid_of(f.min_x)..=grid_of(f.max_x) {
            for gy in grid_of(f.min_y)..=grid_of(f.max_y) {
                self.floor_grid.entry((gx, gy)).or_default().push(idx);
            }
        }
        self.floor_all.push(f);
    }

    fn add_wall_to_grid(&mut self, w: WallSeg) {
        add_wall_to(&mut self.wall_all, &mut self.wall_grid, w);
    }

    /// The floor under `(x, y)` nearest `z_ref` in height, at most `up` above and `down` below
    /// it, of any cell, with whether it is flat enough to stand on (`FloorUnder`).
    fn floor_under(&self, x: f64, y: f64, z_ref: f64, up: f64, down: f64) -> Option<(f64, bool)> {
        self.floor_under_exact(x, y, z_ref, up, down)
            // A point exactly on the seam between two polygons can fall outside both.
            .or_else(|| self.floor_under_exact(x + 1.3e-3, y + 0.7e-3, z_ref, up, down))
    }

    fn floor_under_exact(
        &self,
        x: f64,
        y: f64,
        z_ref: f64,
        up: f64,
        down: f64,
    ) -> Option<(f64, bool)> {
        let list = self.floor_grid.get(&(grid_of(x), grid_of(y)))?;
        let mut best = f64::MAX;
        let mut out = (0.0, false);
        for &i in list {
            let f = &self.floor_all[i];
            if x < f.min_x || x > f.max_x || y < f.min_y || y > f.max_y {
                continue;
            }
            if !inside_polygon_2d(&f.v, x, y) {
                continue;
            }
            let fh = f.height_at(x, y);
            let dz = fh - z_ref;
            if dz > up || dz < -down {
                continue;
            }
            if dz.abs() < best {
                best = dz.abs();
                out = (fh, f.walkable);
            }
        }
        (best < f64::MAX).then_some(out)
    }

    /// `(x, y)` stands on walkable floor of any cell about height `z` (`OnWalkableFloor`).
    #[must_use]
    pub fn on_walkable_floor(&self, x: f64, y: f64, z: f64) -> bool {
        self.floor_under(x, y, z, FLOOR_ABOVE, FLOOR_BELOW)
            .is_some_and(|(_, w)| w)
    }

    /// How far, up to `max_r`, a body at `(x, y)` with its floor about `z` is from the nearest
    /// wall or edge of the walkable floor. It is 0 off the floor, in or behind a wall or on a
    /// slope too steep to stand on. Where there is no floor data near the point only walls are
    /// measured (`Clearance`, whose `max_r` defaults to 3).
    #[must_use]
    pub fn clearance(&self, x: f64, y: f64, z: f64, max_r: f64) -> f64 {
        let under = self.floor_under(x, y, z, FLOOR_ABOVE, FLOOR_BELOW);
        let floor_known = under.is_some();
        let h0 = match under {
            Some((_, false)) => return 0.0,
            Some((h, true)) => h,
            None => {
                if self.floor_near(x, y, z) {
                    return 0.0; // past the floor's edge, in or behind a wall
                }
                z
            }
        };
        if self.inside_placed(x, y, h0) {
            return 0.0; // inside an altar or a statue, its middle far from its sides
        }
        let mut best = max_r;
        let mut k = 0;
        while k < PROBE_DIRS && best > 0.0 {
            let a = probe_angle(k);
            best = best.min(self.free_run(x, y, h0, cos(a), sin(a), best, floor_known));
            k += 1;
        }
        best.min(self.wall_distance(x, y, h0 + CLEAR_WALL_LOW, h0 + CLEAR_WALL_HIGH, best))
    }

    /// Forgets every clearance worked out so far, after the map's walls or objects change
    /// (`InvalidateClearance`).
    pub fn invalidate_clearance(&self) {
        self.clearance_memo
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }

    /// [`clearance`](Self::clearance) remembered to the centimetre and its height to the
    /// decimetre, since a patrol asks for the same spots again and again (`ClearanceMemo`).
    #[must_use]
    pub fn clearance_memo(&self, x: f64, y: f64, z: f64, max_r: f64) -> f64 {
        let key = (
            solid::round_even(x * 100.0),
            solid::round_even(y * 100.0),
            solid::round_even(z * 10.0),
            solid::round_even(max_r * 100.0),
        );
        {
            let m = self
                .clearance_memo
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(&c) = m.get(&key) {
                return c;
            }
        }
        let c = self.clearance(x, y, z, max_r);
        let mut m = self
            .clearance_memo
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if m.len() > CLEARANCE_MEMO_MAX {
            m.clear();
        }
        m.insert(key, c);
        c
    }

    /// Moves `(x, y)` to where a body has `want` clearance, at most `max_move` from where it
    /// started, staying on walkable floor and on the floor of `cells` when given. Each probe that
    /// hits something within reach pushes the other way. Between two walls nearer than twice
    /// `want` it ends on the middle line. A point off the floor first goes to the nearest floor.
    /// Returns the clearance where it ends; the point is left alone when nothing is better
    /// (`PushClear`).
    #[allow(clippy::too_many_lines)]
    pub fn push_clear(
        &self,
        x: &mut f64,
        y: &mut f64,
        z: f64,
        want: f64,
        max_move: f64,
        cells: Option<&[u32]>,
    ) -> f64 {
        let reach = want + 0.5;
        let (ox, oy) = (*x, *y);
        let mut c = self.clearance_memo(*x, *y, z, reach);
        if c >= want {
            return c;
        }
        let allowed = |px: f64, py: f64| {
            (px - ox) * (px - ox) + (py - oy) * (py - oy) <= max_move * max_move + 1e-9
                && self.on_walkable_floor(px, py, z)
                && cells.is_none_or(|cs| self.on_floor_of_any(cs, px, py, z))
        };

        if c <= 0.0 && !self.on_walkable_floor(*x, *y, z) {
            // Off the floor: the ring nearest the point that has floor with any room, its best.
            let mut found = false;
            let mut r = 0.1;
            while r <= max_move + 1e-9 && !found {
                let (mut bx, mut by, mut bc) = (0.0, 0.0, 0.0);
                for k in 0..PROBE_DIRS {
                    let a = probe_angle(k);
                    let px = ox + cos(a) * r;
                    let py = oy + sin(a) * r;
                    if !allowed(px, py) {
                        continue;
                    }
                    let pc = self.clearance_memo(px, py, z, reach);
                    if pc > bc {
                        bc = pc;
                        bx = px;
                        by = py;
                    }
                }
                if bc > 0.0 {
                    *x = bx;
                    *y = by;
                    c = bc;
                    found = true;
                }
                r += 0.1;
            }
            if !found {
                return c;
            }
        }

        let mut iter = 0;
        while iter < 16 && c < want {
            iter += 1;
            let runs = self.probe_runs(*x, *y, z, reach);
            let (mut vx, mut vy) = (0.0, 0.0);
            for (k, run) in runs.iter().enumerate() {
                let push = want - run;
                if push <= 0.0 {
                    continue;
                }
                let a = probe_angle(k);
                vx -= cos(a) * push;
                vy -= sin(a) * push;
            }
            let vl = (vx * vx + vy * vy).sqrt();
            if vl < 1e-9 {
                break;
            }
            vx /= vl;
            vy /= vl;
            let mut moved = false;
            let mut step = 0.05_f64.max(want - c);
            while step >= 0.02 && !moved {
                let px = *x + vx * step;
                let py = *y + vy * step;
                if allowed(px, py) {
                    let pc = self.clearance_memo(px, py, z, reach);
                    if pc > c + 0.01 {
                        *x = px;
                        *y = py;
                        c = pc;
                        moved = true;
                    }
                }
                step *= 0.5;
            }
            if !moved {
                break;
            }
        }
        if c >= want {
            return c;
        }

        // The push found no way out, the point right on a wall line or a floor corner: the
        // nearest spot round it that has the clearance, else the clearest spot within reach.
        let (mut rx, mut ry, mut rc) = (*x, *y, c);
        let mut r = 0.1;
        while r <= max_move + 1e-9 && rc < want {
            for k in 0..PROBE_DIRS {
                let a = probe_angle(k);
                let px = *x + cos(a) * r;
                let py = *y + sin(a) * r;
                if !allowed(px, py) {
                    continue;
                }
                let pc = self.clearance_memo(px, py, z, reach);
                if pc > rc + 0.02 {
                    rx = px;
                    ry = py;
                    rc = pc;
                }
            }
            r += 0.1;
        }
        if rc > c {
            *x = rx;
            *y = ry;
            c = rc;
        }
        c
    }

    /// The least clearance, up to `max_r`, along the straight walk from p0 to p1 leaving out
    /// `skip_ends` at each end, sampled every 0.4 m following the floor up and down ramps, and
    /// where it is least, as `(least, x, y, z)`. It is `max_r` when the walk is shorter than its
    /// two ends (`LegClearance`).
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn leg_clearance(
        &self,
        x0: f64,
        y0: f64,
        z0: f64,
        x1: f64,
        y1: f64,
        z1: f64,
        max_r: f64,
        skip_ends: f64,
    ) -> (f64, f64, f64, f64) {
        let (mut wx, mut wy, mut wz) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5, (z0 + z1) * 0.5);
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len = (dx * dx + dy * dy).sqrt();
        if len <= 2.0 * skip_ends {
            return (max_r, wx, wy, wz);
        }
        let steps = 1.max(to_i32_f64(((len - 2.0 * skip_ends) / 0.4).ceil()));
        let mut best = max_r;
        let mut zf = z0;
        for i in 0..=steps {
            let d = skip_ends + (len - 2.0 * skip_ends) * f64::from(i) / f64::from(steps);
            let t = d / len;
            let (x, y, zl) = (x0 + dx * t, y0 + dy * t, z0 + (z1 - z0) * t);
            zf = self
                .try_floor_height(x, y, zf, 0.6)
                .or_else(|| self.try_floor_height(x, y, zl, 0.6))
                .unwrap_or(zl);
            let c = self.clearance_memo(x, y, zf, max_r);
            if c < best {
                best = c;
                wx = x;
                wy = y;
                wz = zf;
            }
        }
        (best, wx, wy, wz)
    }

    /// The distances, up to `max_r`, from `(x, y)` to the first wall or floor edge along each of
    /// the 16 probe directions, `k` times 22.5 degrees from east anticlockwise (`ProbeRuns`).
    #[must_use]
    pub fn probe_runs(&self, x: f64, y: f64, z: f64, max_r: f64) -> [f64; PROBE_DIRS] {
        let mut runs = [0.0; PROBE_DIRS];
        let under = self.floor_under(x, y, z, FLOOR_ABOVE, FLOOR_BELOW);
        let h0 = match under {
            Some((_, false)) => return runs,
            Some((h, true)) => h,
            None => z,
        };
        for (k, run) in runs.iter_mut().enumerate() {
            let a = probe_angle(k);
            *run = self.free_run(x, y, h0, cos(a), sin(a), max_r, under.is_some());
        }
        runs
    }

    /// Any floor, steep or not, about the point's height within 2 m of a point that has none
    /// under it. The point is past the floor's edge, and not in a cell whose floor the dats don't
    /// give (`FloorNear`).
    fn floor_near(&self, x: f64, y: f64, z: f64) -> bool {
        let mut r = 0.5;
        while r <= 2.0 + 1e-9 {
            for k in 0..8 {
                let a = f64::from(k) * std::f64::consts::PI / 4.0;
                if self
                    .floor_under(x + cos(a) * r, y + sin(a) * r, z, FLOOR_ABOVE, 1.5)
                    .is_some()
                {
                    return true;
                }
            }
            r += 0.5;
        }
        false
    }

    /// The height of the floor of any cell under `(x, y)` nearest `z_ref`, within `band` above or
    /// below it (`TryFloorHeight`).
    #[must_use]
    pub fn try_floor_height(&self, x: f64, y: f64, z_ref: f64, band: f64) -> Option<f64> {
        self.floor_under(x, y, z_ref, band, band).map(|(h, _)| h)
    }

    /// The distance along `(dx, dy)` from `(x, y)` to the first wall crossed or the first step off
    /// the walkable floor, following the floor's height. It is `max_r` when nothing is hit
    /// (`FreeRun`).
    #[allow(clippy::too_many_arguments)]
    fn free_run(
        &self,
        x: f64,
        y: f64,
        h0: f64,
        dx: f64,
        dy: f64,
        max_r: f64,
        check_floor: bool,
    ) -> f64 {
        let (mut px, mut py, mut ph, mut prev_r) = (x, y, h0, 0.0);
        let n = to_i32_f64((max_r / PROBE_STEP - 1e-9).ceil());
        for i in 1..=n {
            let r = (f64::from(i) * PROBE_STEP).min(max_r);
            let (qx, qy) = (x + dx * r, y + dy * r);
            let mut qh = ph;
            if check_floor {
                match self.floor_under(qx, qy, ph, PROBE_MAX_RISE, PROBE_MAX_RISE) {
                    Some((h, true)) => qh = h,
                    _ => return prev_r + (r - prev_r) * 0.5,
                }
            }
            if let Some(t) = self.wall_hit(
                px,
                py,
                qx,
                qy,
                ph.min(qh) + CLEAR_WALL_LOW,
                ph.max(qh) + CLEAR_WALL_HIGH,
            ) {
                return prev_r + (r - prev_r) * t;
            }
            px = qx;
            py = qy;
            ph = qh;
            prev_r = r;
        }
        max_r
    }

    /// The first wall reaching into `z_lo..z_hi` that the segment p0 to p1 crosses, as a fraction
    /// along it (`WallHit`).
    fn wall_hit(&self, x0: f64, y0: f64, x1: f64, y1: f64, z_lo: f64, z_hi: f64) -> Option<f64> {
        let mut t = 1.0;
        let mut hit = wall_hit_in(
            &self.wall_all,
            &self.wall_grid,
            (x0, y0, x1, y1),
            z_lo,
            z_hi,
            &mut t,
        );
        if let Some(ov) = self.placed_overlay.as_ref().filter(|o| !o.walls.is_empty()) {
            hit |= wall_hit_in(
                &ov.walls,
                &ov.wall_grid,
                (x0, y0, x1, y1),
                z_lo,
                z_hi,
                &mut t,
            );
        }
        hit.then_some(t)
    }

    /// Line of sight between two points on the floor: no wall of the landblock reaching into knee
    /// to head height between them, whichever cells the walls belong to. Floors aren't looked at,
    /// as a monster sees across a gap (`SightClear`).
    #[must_use]
    pub fn sight_clear(&self, x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> bool {
        self.wall_hit(
            x0,
            y0,
            x1,
            y1,
            z0.min(z1) + WALL_BAND_LOW,
            z0.max(z1) + WALL_BAND_HIGH,
        )
        .is_none()
    }

    /// A point on the cell's floor, the centre of its biggest floor polygon. `None` when the dats
    /// give the cell no floor and its origin stands in (`TryCellFloorCentre`).
    #[must_use]
    pub fn try_cell_floor_centre(&self, cell: u32) -> Option<(f64, f64, f64)> {
        let list = self.floors.get(&cell)?;
        let mut best_area = -1.0;
        let mut out = (0.0, 0.0, 0.0);
        for v in list {
            if v.len() < 3 {
                continue;
            }
            let (ox, oy) = (f64::from(v[0].x), f64::from(v[0].y));
            let (mut area, mut cx, mut cy, mut cz) = (0.0, 0.0, 0.0, 0.0);
            for i in 0..v.len() {
                let a = v[i];
                let b = v[(i + 1) % v.len()];
                area += (f64::from(a.x) - ox) * (f64::from(b.y) - oy)
                    - (f64::from(b.x) - ox) * (f64::from(a.y) - oy);
                cx += f64::from(a.x);
                cy += f64::from(a.y);
                cz += f64::from(a.z);
            }
            let area = area.abs() * 0.5;
            if area <= best_area {
                continue;
            }
            best_area = area;
            let n = len_f64(v.len());
            out = (cx / n, cy / n, cz / n);
        }
        (best_area > 0.0).then_some(out)
    }

    /// The walls within `r` of `(x, y)`, for inspection (`WallsNear`).
    #[must_use]
    pub fn walls_near(&self, x: f64, y: f64, r: f64) -> Vec<WallNear> {
        let mut res = Vec::new();
        let mut from = |all: &[WallSeg], grid: &Grid| {
            // ORDER-OK: lookup only.
            let mut seen = std::collections::HashSet::new();
            for gx in grid_of(x - r)..=grid_of(x + r) {
                for gy in grid_of(y - r)..=grid_of(y + r) {
                    let Some(list) = grid.get(&(gx, gy)) else {
                        continue;
                    };
                    for &i in list {
                        if !seen.insert(i) {
                            continue;
                        }
                        let w = &all[i];
                        let (d, cx, cy) = point_seg_dist(x, y, w.x0, w.y0, w.x1, w.y1);
                        let (lo, hi) = w.z_range_at(cx, cy);
                        if d <= r {
                            res.push(WallNear {
                                x0: w.x0,
                                y0: w.y0,
                                x1: w.x1,
                                y1: w.y1,
                                z_min: lo,
                                z_max: hi,
                                dist: d,
                            });
                        }
                    }
                }
            }
        };
        from(&self.wall_all, &self.wall_grid);
        if let Some(o) = &self.placed_overlay {
            from(&o.walls, &o.wall_grid);
        }
        res
    }

    /// The exact distance from `(x, y)` to the nearest wall reaching into `z_lo..z_hi`, up to
    /// `max_r` (`WallDistance`).
    fn wall_distance(&self, x: f64, y: f64, z_lo: f64, z_hi: f64, max_r: f64) -> f64 {
        let mut best = wall_distance_in(&self.wall_all, &self.wall_grid, x, y, z_lo, z_hi, max_r);
        if let Some(ov) = self.placed_overlay.as_ref().filter(|o| !o.walls.is_empty()) {
            best = wall_distance_in(&ov.walls, &ov.wall_grid, x, y, z_lo, z_hi, best);
        }
        best
    }
}

#[allow(clippy::cast_precision_loss)]
fn len_f64(n: usize) -> f64 {
    n as f64
}

/// Probe direction `k` in radians from east.
fn probe_angle(k: usize) -> f64 {
    len_f64(k) * (2.0 * std::f64::consts::PI / len_f64(PROBE_DIRS))
}

fn add_wall_to(all: &mut Vec<WallSeg>, grid: &mut Grid, w: WallSeg) {
    let idx = all.len();
    for gx in grid_of(w.x0.min(w.x1))..=grid_of(w.x0.max(w.x1)) {
        for gy in grid_of(w.y0.min(w.y1))..=grid_of(w.y0.max(w.y1)) {
            grid.entry((gx, gy)).or_default().push(idx);
        }
    }
    all.push(w);
}

/// The first wall of one list the segment crosses (`WallHitIn`), `t` the fraction to beat.
fn wall_hit_in(
    all: &[WallSeg],
    grid: &Grid,
    (x0, y0, x1, y1): (f64, f64, f64, f64),
    z_lo: f64,
    z_hi: f64,
    t: &mut f64,
) -> bool {
    let mut hit = false;
    let (bx0, bx1, by0, by1) = (x0.min(x1), x0.max(x1), y0.min(y1), y0.max(y1));
    // Every bucket the step touches, and a wall is in every bucket its own box touches.
    for gx in grid_of(bx0)..=grid_of(bx1) {
        for gy in grid_of(by0)..=grid_of(by1) {
            let Some(list) = grid.get(&(gx, gy)) else {
                continue;
            };
            for &i in list {
                let w = &all[i];
                if w.z_max < z_lo || w.z_min > z_hi {
                    continue;
                }
                if (w.x0 < bx0 && w.x1 < bx0)
                    || (w.x0 > bx1 && w.x1 > bx1)
                    || (w.y0 < by0 && w.y1 < by0)
                    || (w.y0 > by1 && w.y1 > by1)
                {
                    continue;
                }
                let Some(s) = segment_param(x0, y0, x1, y1, w.x0, w.y0, w.x1, w.y1) else {
                    continue;
                };
                if s >= *t {
                    continue;
                }
                let (lo, hi) = w.z_range_at(x0 + (x1 - x0) * s, y0 + (y1 - y0) * s);
                if hi < z_lo || lo > z_hi {
                    continue;
                }
                *t = s;
                hit = true;
            }
        }
    }
    hit
}

/// The nearest wall of one list (`WallDistanceIn`).
fn wall_distance_in(
    all: &[WallSeg],
    grid: &Grid,
    x: f64,
    y: f64,
    z_lo: f64,
    z_hi: f64,
    max_r: f64,
) -> f64 {
    let mut best = max_r;
    for gx in grid_of(x - max_r)..=grid_of(x + max_r) {
        for gy in grid_of(y - max_r)..=grid_of(y + max_r) {
            let Some(list) = grid.get(&(gx, gy)) else {
                continue;
            };
            for &i in list {
                let w = &all[i];
                if w.z_max < z_lo || w.z_min > z_hi {
                    continue;
                }
                // Its box farther off than the best so far: no nearer point on it.
                if (w.x0 < x - best && w.x1 < x - best)
                    || (w.x0 > x + best && w.x1 > x + best)
                    || (w.y0 < y - best && w.y1 < y - best)
                    || (w.y0 > y + best && w.y1 > y + best)
                {
                    continue;
                }
                let (d, cx, cy) = point_seg_dist(x, y, w.x0, w.y0, w.x1, w.y1);
                if d >= best {
                    continue;
                }
                let (lo, hi) = w.z_range_at(cx, cy);
                if hi < z_lo || lo > z_hi {
                    continue;
                }
                best = d;
            }
        }
    }
    best
}

/// A portal polygon's centre, level normal and width (`TryPortalPoly`).
fn try_portal_poly(v: &[Vec3]) -> Option<PortalPoly> {
    let (nx, ny, nz) = newell_normal(v);
    let len = (nx * nx + ny * ny + nz * nz).sqrt();
    if len < 1e-6 {
        return None;
    }
    let (mut hx, mut hy) = (nx / len, ny / len);
    let h = (hx * hx + hy * hy).sqrt();
    // A floor or ceiling portal (a shaft) has no level facing and is no doorway.
    if h < 0.5 {
        return None;
    }
    hx /= h;
    hy /= h;
    // Width along the opening. The centre is at the middle of that span, the mean along the
    // normal, at the lowest vertex.
    let (px, py) = (-hy, hx);
    let (mut min_s, mut max_s, mut sum_n, mut min_z, mut sum_z) =
        (f64::MAX, f64::MIN, 0.0, f64::MAX, 0.0);
    for p in v {
        let (x, y, z) = (f64::from(p.x), f64::from(p.y), f64::from(p.z));
        let s = x * px + y * py;
        if s < min_s {
            min_s = s;
        }
        if s > max_s {
            max_s = s;
        }
        sum_n += x * hx + y * hy;
        if z < min_z {
            min_z = z;
        }
        sum_z += z;
    }
    let n = len_f64(v.len());
    let mid_s = (min_s + max_s) * 0.5;
    let mean_n = sum_n / n;
    Some(PortalPoly {
        x: px * mid_s + hx * mean_n,
        y: py * mid_s + hy * mean_n,
        z: min_z,
        centre_z: sum_z / n,
        nx: hx,
        ny: hy,
        width: max_s - min_s,
    })
}

/// One portal polygon on its own, as a building's door to the outside with no twin in another
/// cell: its centre at floor level, its level facing either way round, its width and its top.
/// `None` for a floor or ceiling portal (`TryOpening`).
#[must_use]
pub fn try_opening(v: &[Vec3]) -> Option<Opening> {
    if v.len() < 3 {
        return None;
    }
    let pp = try_portal_poly(v)?;
    let top = v.iter().fold(f64::MIN, |t, p| t.max(f64::from(p.z)));
    Some(Opening {
        x: pp.x,
        y: pp.y,
        z: pp.z,
        nx: pp.nx,
        ny: pp.ny,
        width: pp.width,
        top,
    })
}

/// The opening two cells share, from their portal polygons (`TryMatch`).
fn try_match(
    g: &DungeonGeometry,
    a: &Node,
    b: &Node,
    a_list: &[PortalPoly],
    b_list: &[PortalPoly],
) -> Option<Doorway> {
    let (ax, ay, bx, by) = (a.x, a.y, b.x, b.y);
    let (mid_x, mid_y) = ((ax + bx) * 0.5, (ay + by) * 0.5);
    let mut best = f64::MAX;
    let mut hit: Option<PortalPoly> = None;
    for pa in a_list {
        for pb in b_list {
            let (dx, dy, dz) = (pa.x - pb.x, pa.y - pb.y, pa.centre_z - pb.centre_z);
            if dx * dx + dy * dy + dz * dz > PAIR_TOLERANCE * PAIR_TOLERANCE {
                continue;
            }
            // Two cells sharing more than one opening: the one nearest the line between them.
            let dm = (pa.x - mid_x) * (pa.x - mid_x) + (pa.y - mid_y) * (pa.y - mid_y);
            if dm < best {
                best = dm;
                hit = Some(*pa);
            }
        }
    }
    let hit = hit?;
    let (mut nx, mut ny) = (hit.nx, hit.ny);
    // Oriented from a to b. The floors decide when they can: a step back from the opening must be
    // on a's floor, a step forward on b's.
    let side = |cell: u32, sx: f64, sy: f64, ox: f64, oy: f64| -> i32 {
        if g.on_cell_floor(cell, sx, sy, hit.z) {
            1
        } else if g.on_cell_floor(cell, ox, oy, hit.z) {
            -1
        } else {
            0
        }
    };
    let mut vote = 0;
    if g.has_floor(a.cell) {
        vote += side(a.cell, hit.x - nx, hit.y - ny, hit.x + nx, hit.y + ny);
    }
    if g.has_floor(b.cell) {
        vote += side(b.cell, hit.x + nx, hit.y + ny, hit.x - nx, hit.y - ny);
    }
    if vote == 0 {
        vote = if (bx - ax) * nx + (by - ay) * ny >= 0.0 {
            1
        } else {
            -1
        };
    }
    if vote < 0 {
        nx = -nx;
        ny = -ny;
    }
    Some(Doorway {
        cell_a: a.cell,
        cell_b: b.cell,
        x: hit.x,
        y: hit.y,
        z: hit.z,
        nx,
        ny,
        width: hit.width,
    })
}

/// An upright polygon's footprint and height range (`TryWallFootprint`).
fn try_wall_footprint(v: &[Vec3]) -> Option<WallSeg> {
    let (nx, ny, nz) = newell_normal(v);
    let len = (nx * nx + ny * ny + nz * nz).sqrt();
    if len < 1e-6 || nz.abs() / len > 0.5 {
        return None; // a floor, ceiling or ramp, no wall
    }
    let h = (nx * nx + ny * ny).sqrt();
    if h < 1e-9 {
        return None;
    }
    let (px, py) = (-ny / h, nx / h); // along the wall
    let (mut min_s, mut max_s, mut min_z, mut max_z) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    let (mut sx0, mut sy0, mut sx1, mut sy1) = (0.0, 0.0, 0.0, 0.0);
    for p in v {
        let (x, y, z) = (f64::from(p.x), f64::from(p.y), f64::from(p.z));
        let s = x * px + y * py;
        if s < min_s {
            min_s = s;
            sx0 = x;
            sy0 = y;
        }
        if s > max_s {
            max_s = s;
            sx1 = x;
            sy1 = y;
        }
        if z < min_z {
            min_z = z;
        }
        if z > max_z {
            max_z = z;
        }
    }
    if max_s - min_s < 0.05 {
        return None;
    }
    Some(WallSeg {
        x0: sx0,
        y0: sy0,
        x1: sx1,
        y1: sy1,
        z_min: min_z,
        z_max: max_z,
        poly: Some(Arc::from(v)),
    })
}

/// A polygon facing up, anticlockwise seen from above (`IsUpwardFloor`). The floor list keeps
/// every near-level collision polygon, ceilings included.
#[must_use]
pub fn is_upward_floor(v: &[Vec3]) -> bool {
    let (nx, ny, nz) = newell_normal(v);
    let len = (nx * nx + ny * ny + nz * nz).sqrt();
    len > 1e-6 && nz / len >= 0.4
}

/// The polygon's Newell normal, unnormalised (`NewellNormal`). Each term is worked in single
/// precision and summed in double, as RynthAi's single-precision vertices make it.
pub(crate) fn newell_normal(v: &[Vec3]) -> (f64, f64, f64) {
    let (mut nx, mut ny, mut nz) = (0.0, 0.0, 0.0);
    let n = v.len();
    for i in 0..n {
        let a = v[i];
        let b = v[(i + 1) % n];
        nx += f64::from((a.y - b.y) * (a.z + b.z));
        ny += f64::from((a.z - b.z) * (a.x + b.x));
        nz += f64::from((a.x - b.x) * (a.y + b.y));
    }
    (nx, ny, nz)
}

/// The mean height of a polygon's vertices (`FloorZAt`).
fn floor_z_at(v: &[Vec3]) -> f64 {
    let z: f64 = v.iter().map(|p| f64::from(p.z)).sum();
    z / len_f64(v.len())
}

/// `(x, y)` is inside the polygon seen from above, even-odd (`InsidePolygon2D`).
#[must_use]
pub fn inside_polygon_2d(v: &[Vec3], x: f64, y: f64) -> bool {
    let mut inside = false;
    let n = v.len();
    if n == 0 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = (f64::from(v[i].x), f64::from(v[i].y));
        let (xj, yj) = (f64::from(v[j].x), f64::from(v[j].y));
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// The distance from `p` to the segment a to b, and the nearest point on it (`PointSegDist`).
fn point_seg_dist(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> (f64, f64, f64) {
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 < 1e-12 {
        0.0
    } else {
        (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0)
    };
    let (cx, cy) = (ax + dx * t, ay + dy * t);
    (
        ((cx - px) * (cx - px) + (cy - py) * (cy - py)).sqrt(),
        cx,
        cy,
    )
}

/// Where segment a to b meets segment c to d, as a fraction along a to b, touching counting
/// (`SegmentParam`).
#[allow(clippy::too_many_arguments)]
fn segment_param(
    ax: f64,
    ay: f64,
    bx: f64,
    by: f64,
    cx: f64,
    cy: f64,
    dx: f64,
    dy: f64,
) -> Option<f64> {
    let (rx, ry, sx, sy) = (bx - ax, by - ay, dx - cx, dy - cy);
    let den = rx * sy - ry * sx;
    if den.abs() < 1e-12 {
        return None;
    }
    let (qx, qy) = (cx - ax, cy - ay);
    let t = (qx * sy - qy * sx) / den;
    let u = (qx * ry - qy * rx) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
}

/// A proper crossing of two segments seen from above, a touch at an end not counting
/// (`SegmentsCross`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn segments_cross(
    ax: f64,
    ay: f64,
    bx: f64,
    by: f64,
    cx: f64,
    cy: f64,
    dx: f64,
    dy: f64,
) -> bool {
    let d1 = cross(cx, cy, dx, dy, ax, ay);
    let d2 = cross(cx, cy, dx, dy, bx, by);
    let d3 = cross(ax, ay, bx, by, cx, cy);
    let d4 = cross(ax, ay, bx, by, dx, dy);
    ((d1 > 1e-9 && d2 < -1e-9) || (d1 < -1e-9 && d2 > 1e-9))
        && ((d3 > 1e-9 && d4 < -1e-9) || (d3 < -1e-9 && d4 > 1e-9))
}

fn cross(ax: f64, ay: f64, bx: f64, by: f64, px: f64, py: f64) -> f64 {
    (bx - ax) * (py - ay) - (by - ay) * (px - ax)
}
