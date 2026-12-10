//! The placed-object layers of the dungeon map, ported from the placed-object half of RynthAi's
//! `DungeonGeometry.cs`. What a dungeon's cells place (an altar, a statue, a pillar) is in none of
//! the cells' walls and floors, so walks went through them. Each object is a solid model measured
//! against a body, from the feet plus the map's step (0.45 m) to the top of the human setup's upper
//! sphere (1.83 m), at the floor it stands on. That footprint's outline becomes walls filed under
//! every cell whose floor it covers, and a point inside it has no room. The objects of the data
//! files sit in the base layer. A second layer, of objects found at run time and tagged with where
//! they came from, can replace it or leave without the base being built again.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use pyreal_primitives::num::to_i32_f64;
use pyreal_primitives::Vec3;

use super::solid::{self, PlacedBand, PlacedShape};
use super::{add_wall_to, grid_of, inside_polygon_2d, DungeonGeometry, Grid, WallSeg};

/// The body a placed object is measured against, over the floor a walker stands on: from the
/// map's own step (`PlacedBandLow`) ...
pub const PLACED_BAND_LOW: f64 = 0.45;
/// ... to the top of the human setup 0x02000001's upper sphere, 1.35 plus 0.48 (`PlacedBandHigh`).
pub const PLACED_BAND_HIGH: f64 = 1.83;
/// The human setup's step-up height. An object no taller over its floor, with a top to stand on,
/// is a step-over (`StepOverTop`).
pub const STEP_OVER_TOP: f64 = 0.60;
/// A connector chain climbs at most this high from one walkable face to the next
/// (`ConnectorRise`) ...
const CONNECTOR_RISE: f64 = 0.6;
/// ... between faces at most this far apart (`ConnectorGap`) ...
const CONNECTOR_GAP: f64 = 0.3;
/// ... stepping down at most this far (`ConnectorDrop`) ...
const CONNECTOR_DROP: f64 = 1.5;
/// ... and makes a connector when it reaches this high over the object's floor
/// (`ConnectorReach`).
const CONNECTOR_REACH: f64 = 1.0;
/// A slab has walkable faces of this many square metres (`SlabArea`) ...
const SLAB_AREA: f64 = 1.0;
/// ... raised this far over its floor, or no floor under it (`SlabRaised`) ...
const SLAB_RAISED: f64 = 1.0;
/// ... and the map has no floor within this of most of them (`SlabFloorNear`).
const SLAB_FLOOR_NEAR: f64 = 0.3;
/// The floor an object stands on is looked for this far over its lowest point
/// (`PlacedFloorSearchUp`) ...
const PLACED_FLOOR_SEARCH_UP: f64 = 2.0;
/// ... and this far under it (`PlacedFloorSearchDown`).
const PLACED_FLOOR_SEARCH_DOWN: f64 = 3.0;
/// A cell's floor this near an object's floor, under its footprint, gets the object's walls too
/// (`PlacedCellFloorBand`).
const PLACED_CELL_FLOOR_BAND: f64 = 2.0;
/// The connector chain's grid bucket in metres.
const REACH_BUCKET: f64 = 2.0;

/// What a placed object is to a body on the floor it stands on (`PlacedClass`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PlacedClass {
    /// In the body band, and nothing else here: walked round.
    Obstacle,
    /// Its top no more than the step-up (0.60 m) over its floor, with somewhere to stand on it.
    StepOver,
    /// Walkable faces climbed onto from its floor reaching 1 m and more (stairs, ramps,
    /// platforms), or a slab that is a floor the map lacks.
    Connector,
    /// All of it under the band.
    Low,
    /// All of it over the band.
    Overhead,
    /// Nothing of it in the band, though it reaches both under and over it (an arch's beam with
    /// no posts).
    Clear,
}

/// One placed object as the map took it (`PlacedInfo`).
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedInfo {
    pub setup: u32,
    pub cell: u32,
    pub class: PlacedClass,
    /// It went on the map.
    pub on_map: bool,
    pub min_x: f64,
    pub min_y: f64,
    pub min_z: f64,
    pub max_x: f64,
    pub max_y: f64,
    pub max_z: f64,
    /// The floor it stands on.
    pub floor: f64,
    /// That floor is the map's.
    pub floor_found: bool,
    /// Its footprint in the body band at its floor, in square metres.
    pub footprint_area: f64,
    /// Where it came from.
    pub source: String,
}

/// Which placed objects go on the map, by their [`PlacedInfo`].
pub type KeepFn = Box<dyn Fn(&PlacedInfo) -> bool + Send + Sync>;

/// Which placed objects go on the map, and the tag their layer gets (`PlacedObjectOptions`).
#[derive(Default)]
pub struct PlacedObjectOptions {
    /// `None` keeps obstacles, step-overs and connectors, whatever is in the body band at its
    /// floor.
    pub keep: Option<KeepFn>,
    /// Where the objects came from, `dats` for the base layer when not given.
    pub source: Option<String>,
}

impl std::fmt::Debug for PlacedObjectOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlacedObjectOptions")
            .field("keep", &self.keep.is_some())
            .field("source", &self.source)
            .finish()
    }
}

/// One placed object of a layer (`PlacedObj`).
#[derive(Debug, Clone)]
pub(super) struct PlacedObj {
    setup: u32,
    cell: u32,
    pub(super) shape: PlacedShape,
    band: Arc<PlacedBand>,
    floor: f64,
    reach_high: f64,
    floor_found: bool,
    on_map: bool,
    pub(super) class: PlacedClass,
    source: String,
}

impl PlacedObj {
    fn info(&self) -> PlacedInfo {
        let s = &self.shape;
        PlacedInfo {
            setup: self.setup,
            cell: self.cell,
            class: self.class,
            on_map: self.on_map,
            min_x: s.min_x,
            min_y: s.min_y,
            min_z: s.min_z,
            max_x: s.max_x,
            max_y: s.max_y,
            max_z: s.max_z,
            floor: self.floor,
            floor_found: self.floor_found,
            footprint_area: self.band.area,
            source: self.source.clone(),
        }
    }
}

/// One list of placed objects with its grid (`PlacedLayer`). The base layer's walls are the map's
/// walls, and an overlay keeps its own.
#[derive(Debug, Default)]
pub(super) struct PlacedLayer {
    source: String,
    own_walls: bool,
    all: Vec<PlacedObj>,
    /// Indices into `all` of the objects on the map.
    on_map: Vec<usize>,
    /// Indices into `on_map`.
    grid: Grid,
    pub(super) walls: Vec<WallSeg>,
    pub(super) wall_grid: Grid,
    // ORDER-OK: lookup only.
    pub(super) cell_walls: HashMap<u32, Vec<WallSeg>>,
}

impl PlacedLayer {
    fn new(source: &str, own_walls: bool) -> Self {
        Self {
            source: source.to_owned(),
            own_walls,
            ..Self::default()
        }
    }

    /// Something of one of its objects is in a walker's band over the floor `h` at `(x, y)`,
    /// counting only the classes `which` takes (`InsideLayer`).
    fn inside(&self, x: f64, y: f64, h: f64, which: Option<&dyn Fn(PlacedClass) -> bool>) -> bool {
        if self.on_map.is_empty() {
            return false;
        }
        let Some(list) = self.grid.get(&(grid_of(x), grid_of(y))) else {
            return false;
        };
        let (lo, hi) = (h + PLACED_BAND_LOW, h + PLACED_BAND_HIGH);
        list.iter().any(|&i| {
            let p = &self.all[self.on_map[i]];
            which.is_none_or(|w| w(p.class)) && p.shape.solid_in(x, y, lo, hi)
        })
    }
}

/// One walkable face of the connector chain: its object, box and height range.
#[derive(Debug, Clone, Copy)]
struct Face {
    obj: usize,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
    z0: f64,
    z1: f64,
}

fn keep_by_default(p: &PlacedInfo) -> bool {
    matches!(
        p.class,
        PlacedClass::Obstacle | PlacedClass::StepOver | PlacedClass::Connector
    )
}

impl DungeonGeometry {
    /// The object `setup` as placed, its triangles three vertices each, as a model of this map's
    /// turned and moved into place (`PlacedSolid.Place`). `None` for less than one triangle.
    #[must_use]
    pub fn place_solid(&self, setup: u32, tris: &[Vec3]) -> Option<PlacedShape> {
        solid::place(&self.models, setup, tris)
    }

    /// How many solid models this map has made (`PlacedSolid.CachedModels`).
    #[must_use]
    pub fn cached_models(&self) -> usize {
        self.models
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .count()
    }

    /// How many placed objects stand in the way at body height, on the map, both layers
    /// (`PlacedCount`).
    #[must_use]
    pub fn placed_count(&self) -> usize {
        self.placed_base.on_map.len() + self.placed_overlay.as_ref().map_or(0, |o| o.on_map.len())
    }

    /// Every placed object given to the map, both layers, with its class, whether it went on the
    /// map, its box and floor (`PlacedObjects`).
    #[must_use]
    pub fn placed_objects(&self) -> Vec<PlacedInfo> {
        self.placed_layers()
            .flat_map(|l| l.all.iter().map(PlacedObj::info))
            .collect()
    }

    fn placed_layers(&self) -> impl Iterator<Item = &PlacedLayer> {
        std::iter::once(&self.placed_base).chain(self.placed_overlay.as_ref())
    }

    /// Adds the objects the cells place, each `(setup, cell, triangles)` with its triangles three
    /// vertices each, closed or open, to the base layer. Each one's footprint in the body band at
    /// its floor becomes walls, and inside it is no room. What isn't in the band there, or what
    /// `options` leaves out, goes on the list only. Returns how many went on the map
    /// (`AddPlacedObjects`).
    pub fn add_placed_objects<'a>(
        &mut self,
        objects: impl IntoIterator<Item = (u32, u32, &'a [Vec3])>,
        options: Option<&PlacedObjectOptions>,
    ) -> usize {
        let mut layer = std::mem::take(&mut self.placed_base);
        if layer.source.is_empty() {
            layer.source = "dats".to_owned();
        }
        let n = self.add_placed_to(&mut layer, objects, options);
        self.placed_base = layer;
        n
    }

    /// Replaces the overlay layer, objects found at run time, with `objects`, classified and
    /// walled the same way with its walls kept apart from the map's, so it can go again. Returns
    /// how many went on the map (`SetPlacedOverlay`).
    pub fn set_placed_overlay<'a>(
        &mut self,
        objects: impl IntoIterator<Item = (u32, u32, &'a [Vec3])>,
        options: Option<&PlacedObjectOptions>,
    ) -> usize {
        let source = options
            .and_then(|o| o.source.as_deref())
            .unwrap_or("overlay");
        let mut layer = PlacedLayer::new(source, true);
        let n = self.add_placed_to(&mut layer, objects, options);
        self.placed_overlay = Some(layer);
        self.invalidate_clearance();
        n
    }

    /// Drops the overlay layer, leaving the cells and the dats' objects (`ClearPlacedOverlay`).
    pub fn clear_placed_overlay(&mut self) {
        if self.placed_overlay.take().is_some() {
            self.invalidate_clearance();
        }
    }

    fn add_placed_to<'a>(
        &mut self,
        layer: &mut PlacedLayer,
        objects: impl IntoIterator<Item = (u32, u32, &'a [Vec3])>,
        options: Option<&PlacedObjectOptions>,
    ) -> usize {
        let source = options
            .and_then(|o| o.source.clone())
            .unwrap_or_else(|| layer.source.clone());
        let mut batch: Vec<PlacedObj> = Vec::new();
        for (setup, cell, tris) in objects {
            let Some(shape) = self.place_solid(setup, tris) else {
                continue;
            };
            // The floor it stands on, under its middle near its lowest point, or its lowest point
            // when there is none. A statue's mesh can reach a metre and more under the floor.
            let under = self.floor_under(
                (shape.min_x + shape.max_x) / 2.0,
                (shape.min_y + shape.max_y) / 2.0,
                shape.min_z,
                PLACED_FLOOR_SEARCH_UP,
                PLACED_FLOOR_SEARCH_DOWN,
            );
            let floor = under.map_or(shape.min_z, |(f, _)| f);
            let band = shape.band(floor + PLACED_BAND_LOW, floor + PLACED_BAND_HIGH);
            batch.push(PlacedObj {
                setup,
                cell,
                shape,
                band,
                floor,
                reach_high: f64::NEG_INFINITY,
                floor_found: under.is_some(),
                on_map: false,
                class: PlacedClass::Obstacle,
                source: source.clone(),
            });
        }
        reach_up(&mut batch);
        let mut added = 0;
        for mut p in batch {
            p.class = self.classify(&p);
            let idx = layer.all.len();
            let on = !p.band.empty()
                && options
                    .and_then(|o| o.keep.as_ref())
                    .map_or_else(|| keep_by_default(&p.info()), |k| k(&p.info()));
            p.on_map = on;
            layer.all.push(p);
            if on {
                self.put_on_map(layer, idx);
                added += 1;
            }
        }
        if added > 0 {
            self.invalidate_clearance();
        }
        added
    }

    /// The object's class at its floor (`Classify`).
    fn classify(&self, p: &PlacedObj) -> PlacedClass {
        let top = p.shape.max_z - p.floor;
        let bottom = p.shape.min_z - p.floor;
        if p.band.empty() {
            if self.is_slab(p, bottom) {
                return PlacedClass::Connector;
            }
            return if top < PLACED_BAND_LOW {
                PlacedClass::Low
            } else if bottom > PLACED_BAND_HIGH {
                PlacedClass::Overhead
            } else {
                PlacedClass::Clear
            };
        }
        if p.reach_high >= CONNECTOR_REACH {
            return PlacedClass::Connector;
        }
        if top <= STEP_OVER_TOP && p.shape.model.walkable_top {
            return PlacedClass::StepOver;
        }
        PlacedClass::Obstacle
    }

    /// A slab that is a floor the map doesn't have: stepping stones over a pit, a raised
    /// platform's floor plate (`IsSlab`).
    fn is_slab(&self, p: &PlacedObj, bottom: f64) -> bool {
        if p.floor_found && bottom <= SLAB_RAISED {
            return false;
        }
        let m = &p.shape.model;
        let (mut area, mut missing) = (0.0, 0.0);
        for k in 0..m.walk_face_count() {
            let a = m.walk_face_area(k);
            area += a;
            let (x, y, z) = p.shape.walk_face_centre(k);
            if self.try_floor_height(x, y, z, SLAB_FLOOR_NEAR).is_none() {
                missing += a;
            }
        }
        area >= SLAB_AREA && missing >= area / 2.0
    }

    /// Puts object `idx` of `layer` on the map: in the layer's grid, its outline as walls under
    /// every cell it covers (`PutOnMap`).
    fn put_on_map(&mut self, layer: &mut PlacedLayer, idx: usize) {
        let on_idx = layer.on_map.len();
        layer.on_map.push(idx);
        let (s, cells, floor, band) = {
            let p = &layer.all[idx];
            (
                p.shape.clone(),
                self.cells_under(p),
                p.floor,
                Arc::clone(&p.band),
            )
        };
        for gx in grid_of(s.min_x - 0.1)..=grid_of(s.max_x + 0.1) {
            for gy in grid_of(s.min_y - 0.1)..=grid_of(s.max_y + 0.1) {
                layer.grid.entry((gx, gy)).or_default().push(on_idx);
            }
        }
        // The band at its floor, no higher or lower than the object itself. A walker on the floor
        // over a block under a door sill is above its sides, and nowhere beside them.
        let z_lo = (floor + PLACED_BAND_LOW).max(s.min_z);
        let z_hi = (floor + PLACED_BAND_HIGH).min(s.max_z);
        let o = &band.outline;
        let mut k = 0;
        while k + 3 < o.len() {
            let (x0, y0) = s.to_world(o[k], o[k + 1]);
            let (x1, y1) = s.to_world(o[k + 2], o[k + 3]);
            let w = WallSeg {
                x0,
                y0,
                x1,
                y1,
                z_min: z_lo,
                z_max: z_hi,
                poly: None,
            };
            if layer.own_walls {
                add_wall_to(&mut layer.walls, &mut layer.wall_grid, w.clone());
            } else {
                self.add_wall_to_grid(w.clone());
            }
            let by_cell = if layer.own_walls {
                &mut layer.cell_walls
            } else {
                &mut self.walls
            };
            for &c in &cells {
                by_cell.entry(c).or_default().push(w.clone());
            }
            k += 4;
        }
    }

    /// The object's own cell, and every cell with a floor under its footprint near its floor's
    /// height (`CellsUnder`).
    fn cells_under(&self, p: &PlacedObj) -> Vec<u32> {
        let mut cells = vec![p.cell];
        let s = &p.shape;
        // ORDER-OK: lookup only.
        let mut tested = HashSet::new();
        let mut centres: Option<Vec<(f64, f64)>> = None;
        for gx in grid_of(s.min_x)..=grid_of(s.max_x) {
            for gy in grid_of(s.min_y)..=grid_of(s.max_y) {
                let Some(list) = self.floor_grid.get(&(gx, gy)) else {
                    continue;
                };
                for &fi in list {
                    let f = &self.floor_all[fi];
                    if !tested.insert(fi) || cells.contains(&f.cell) {
                        continue;
                    }
                    if f.max_x < s.min_x
                        || f.min_x > s.max_x
                        || f.max_y < s.min_y
                        || f.min_y > s.max_y
                    {
                        continue;
                    }
                    let centres = centres.get_or_insert_with(|| {
                        p.band.cells.iter().map(|&c| s.cell_centre(c)).collect()
                    });
                    for &(x, y) in centres.iter() {
                        if x < f.min_x
                            || x > f.max_x
                            || y < f.min_y
                            || y > f.max_y
                            || !inside_polygon_2d(&f.v, x, y)
                        {
                            continue;
                        }
                        if (f.height_at(x, y) - p.floor).abs() > PLACED_CELL_FLOOR_BAND {
                            continue;
                        }
                        cells.push(f.cell);
                        break;
                    }
                }
            }
        }
        cells
    }

    /// A walker at `(x, y)` on a floor at `floor_z` is inside a placed object: something of one
    /// is there between that floor plus 0.45 and plus 1.83 m (`InsidePlaced`).
    #[must_use]
    pub fn inside_placed(&self, x: f64, y: f64, floor_z: f64) -> bool {
        self.placed_layers().any(|l| l.inside(x, y, floor_z, None))
    }

    /// [`inside_placed`](Self::inside_placed) counting only the objects whose class `which` takes,
    /// a step-over or a connector (`InsidePlaced` with a class filter).
    #[must_use]
    pub fn inside_placed_which(
        &self,
        x: f64,
        y: f64,
        floor_z: f64,
        which: &dyn Fn(PlacedClass) -> bool,
    ) -> bool {
        self.placed_layers()
            .any(|l| l.inside(x, y, floor_z, Some(which)))
    }

    /// A spot at height `z`, where a body stands or a recorded waypoint, is up on something
    /// placed. It reads as inside one for a walker on the map's floor under it at `floor_z`, and
    /// not at its own height, which is over that object's top (`OnTopOfPlaced`).
    #[must_use]
    pub fn on_top_of_placed(&self, x: f64, y: f64, z: f64, floor_z: f64) -> bool {
        z > floor_z && self.inside_placed(x, y, floor_z) && !self.inside_placed(x, y, z)
    }

    /// The placed objects on the map within `r` of `(x, y)`, for inspection: model, cell, box and
    /// floor as `(setup, cell, min_x, min_y, max_x, max_y, floor)` (`PlacedNear`).
    #[must_use]
    pub fn placed_near(&self, x: f64, y: f64, r: f64) -> Vec<(u32, u32, f64, f64, f64, f64, f64)> {
        let mut out = Vec::new();
        for layer in self.placed_layers() {
            for &i in &layer.on_map {
                let p = &layer.all[i];
                let s = &p.shape;
                if s.max_x >= x - r && s.min_x <= x + r && s.max_y >= y - r && s.min_y <= y + r {
                    out.push((p.setup, p.cell, s.min_x, s.min_y, s.max_x, s.max_y, p.floor));
                }
            }
        }
        out
    }
}

/// The connector chain: walkable faces reached from each object's floor a step up at a time,
/// across every object of the batch, and each object's highest reached face over its own floor
/// (`ReachUp`).
fn reach_up(batch: &mut [PlacedObj]) {
    let mut faces: Vec<Face> = Vec::new();
    for (o, p) in batch.iter().enumerate() {
        for k in 0..p.shape.model.walk_face_count() {
            let (min_x, min_y, max_x, max_y, z0, z1) = p.shape.walk_face(k);
            faces.push(Face {
                obj: o,
                min_x,
                min_y,
                max_x,
                max_y,
                z0,
                z1,
            });
        }
    }
    if faces.is_empty() {
        return;
    }
    let b = |v: f64| to_i32_f64((v / REACH_BUCKET).floor());
    let mut grid: Grid = HashMap::new();
    for (fi, f) in faces.iter().enumerate() {
        for gx in b(f.min_x)..=b(f.max_x) {
            for gy in b(f.min_y)..=b(f.max_y) {
                grid.entry((gx, gy)).or_default().push(fi);
            }
        }
    }
    let mut reached = vec![false; faces.len()];
    let mut queue = VecDeque::new();
    for (fi, f) in faces.iter().enumerate() {
        let fl = batch[f.obj].floor;
        if f.z0 - fl <= CONNECTOR_RISE && f.z1 - fl >= -CONNECTOR_RISE {
            reached[fi] = true;
            queue.push_back(fi);
        }
    }
    while let Some(fi) = queue.pop_front() {
        let f = faces[fi];
        for gx in b(f.min_x - CONNECTOR_GAP)..=b(f.max_x + CONNECTOR_GAP) {
            for gy in b(f.min_y - CONNECTOR_GAP)..=b(f.max_y + CONNECTOR_GAP) {
                let Some(l) = grid.get(&(gx, gy)) else {
                    continue;
                };
                for &g in l {
                    if reached[g] {
                        continue;
                    }
                    let h = faces[g];
                    if h.min_x > f.max_x + CONNECTOR_GAP
                        || h.max_x < f.min_x - CONNECTOR_GAP
                        || h.min_y > f.max_y + CONNECTOR_GAP
                        || h.max_y < f.min_y - CONNECTOR_GAP
                    {
                        continue;
                    }
                    if h.z0 > f.z1 + CONNECTOR_RISE || h.z1 < f.z0 - CONNECTOR_DROP {
                        continue;
                    }
                    reached[g] = true;
                    queue.push_back(g);
                }
            }
        }
    }
    for (fi, f) in faces.iter().enumerate() {
        if !reached[fi] {
            continue;
        }
        let p = &mut batch[f.obj];
        p.reach_high = p.reach_high.max(f.z1 - p.floor);
    }
}
