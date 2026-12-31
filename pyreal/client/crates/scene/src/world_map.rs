//! The world map's picture, drawn from the landblocks of whichever data the client plays with.
//!
//! The picture draws three of its pixels to a landcell, [`SIDE`] to a side, or [`FINE`] times that
//! for the closest views: the land in its terrain's colour shaded by its relief, the coasts, the
//! roads, the buildings and the sea ([`draw`], [`lines`]). The colours go by terrain name, so the
//! older data draws as the later does. The open sea is clear and the grid is left to whoever shows
//! the picture ([`grid_lines`]).
//!
//! A [`MapGrid`] holds the landblocks' vertices and buildings as read; [`MapGrid::prepare`] leaves
//! out the placeholder land and works out the shore and the shading once, into a [`WorldMap`], which
//! draws any window of the picture or the whole [`OVERVIEW`] a side, with the sea [`PAST`] its edges. [`MapBuild`] does the reading,
//! the preparing and the overview off the frame, on a thread of its own.

use std::collections::btree_map::{BTreeMap, Entry};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use pyreal_assets::world::{BuildInfo, CellLandblock};
use pyreal_assets::{GfxObj, Region};
use pyreal_dat::RetailDatStore;

pub mod draw;
pub mod lines;
pub mod rows;

/// Landcell vertices to a side of the world.
pub const VERTS: usize = 2041;
const LAST: usize = VERTS - 1;
/// The picture's pixels to a landcell.
pub const CELL_PX: usize = 3;
/// The picture's side, in its pixels.
pub const SIDE: usize = VERTS * CELL_PX;
/// A tile's side, in the picture's pixels.
pub const TILE: usize = 512;
/// How many times as large the picture is drawn for the closest views.
pub const FINE: usize = 3;
/// How far past each edge of the picture the sea by the coasts is drawn, in its pixels: past that
/// it is all open sea.
pub const PAST: usize = draw::PAST * CELL_PX;
/// The side of the whole picture shrunk.
pub const OVERVIEW: usize = 2048;
/// [`PAST`] in the shrunk picture's pixels, and that picture's side with it.
pub const OVERVIEW_PAST: usize = (PAST * OVERVIEW).div_ceil(SIDE);
pub const OVERVIEW_WIDE: usize = OVERVIEW + 2 * OVERVIEW_PAST;
/// Landblocks to a side of the world.
const BLOCKS: i32 = 255;
/// A landcell's side, in metres.
const CELL_M: f32 = 24.0;
/// Where 0E and 0N fall on the picture, in its pixels.
const ORIGIN: (f64, f64) = (3060.0, 3063.0);
/// The grid's spacing, in the picture's pixels: five units.
const GRID_EVERY: f64 = 150.0;

/// The open sea's colour, for the sea drawn under the picture and past its edges.
#[must_use]
pub fn sea_colour() -> [u8; 3] {
    draw::open_sea()
}

/// The colour of the grid's lines, drawn over the picture and past its edges.
#[must_use]
pub const fn grid_colour() -> [u8; 3] {
    draw::GRID_COLOR
}

/// How strongly the grid's lines are drawn over the picture made `times` as large, from 0 to 1.
#[must_use]
pub const fn grid_strength(times: usize) -> f32 {
    if times < FINE {
        draw::GRID_STRENGTH
    } else {
        draw::GRID_CLOSE
    }
}

/// The picture's columns, or its `rows`, the grid's lines stand on from `from` to `to`, on past
/// its edges, each a pixel wide.
#[must_use]
pub fn grid_lines(rows: bool, from: f32, to: f32) -> Vec<f32> {
    let origin = if rows { ORIGIN.1 } else { ORIGIN.0 };
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: a few dozen lines about the picture.
    let step = |at: f32| ((f64::from(at) - origin) / GRID_EVERY) as i32;
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: as above.
    let at = |n: i32| (origin + GRID_EVERY * f64::from(n)) as f32;
    (step(from) - 1..=step(to) + 1)
        .map(at)
        .filter(|at| *at >= from && *at < to)
        .collect()
}

/// Pixels of the picture, four bytes to a pixel in blue, green, red, alpha order.
#[derive(Clone, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl std::fmt::Debug for Pixels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Pixels({}x{})", self.width, self.height)
    }
}

/// The world's landcell vertices as the landblocks give them: the height, the terrain and whether
/// a road passes.
#[derive(Clone)]
pub struct MapGrid {
    /// Each terrain's name, by its index.
    names: Vec<String>,
    heights: [f32; 256],
    /// Height-table index, by vertex, row by row from the south.
    height: Vec<u8>,
    /// Terrain index, `u8::MAX` where no landblock was read.
    kind: Vec<u8>,
    road: Vec<bool>,
    /// How many landblocks were read.
    pub blocks: usize,
    /// Where each building stands and how it is turned, by its model.
    standing: Vec<Standing>,
    /// The ground each building's model covers.
    covers: BTreeMap<u32, Covers>,
}

/// A building as the landblock stands it: its model, its place in landcells from the world's
/// south-west corner, and which way its own east points.
#[derive(Clone, Copy, Debug)]
struct Standing {
    model: u32,
    at: [f32; 2],
    east: [f32; 2],
}

/// The ground a model covers about its own origin, in meters: its south-west and north-east.
#[derive(Clone, Copy, Debug)]
struct Covers([f32; 2], [f32; 2]);

impl std::fmt::Debug for MapGrid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MapGrid")
            .field("terrains", &self.names.len())
            .field("blocks", &self.blocks)
            .finish_non_exhaustive()
    }
}

impl MapGrid {
    /// A world with no land, over terrains named `names` and the height table `heights`.
    #[must_use]
    pub fn new(names: Vec<String>, heights: [f32; 256]) -> Self {
        Self {
            names,
            heights,
            height: vec![0; VERTS * VERTS],
            kind: vec![u8::MAX; VERTS * VERTS],
            road: vec![false; VERTS * VERTS],
            blocks: 0,
            standing: Vec::new(),
            covers: BTreeMap::new(),
        }
    }

    /// A world with no land, over the region's terrains and heights.
    #[must_use]
    pub fn of_region(region: &Region) -> Self {
        let names = region
            .terrain_types
            .iter()
            .map(|t| t.terrain_name.clone())
            .collect();
        Self::new(names, pyreal_terrain::land::mesh::height_table(region))
    }

    /// Set vertex `(x, y)`, counted from the south-west: its terrain index, height-table index and
    /// road.
    pub fn set(&mut self, (x, y): (usize, usize), kind: u8, height: u8, road: bool) {
        if x <= LAST && y <= LAST {
            let i = y * VERTS + x;
            self.kind[i] = kind;
            self.height[i] = height;
            self.road[i] = road;
        }
    }

    /// Lay landblock `(bx, by)`'s vertices on the grid.
    pub fn add_landblock(&mut self, (bx, by): (usize, usize), land: &CellLandblock) {
        for x in 0..9 {
            for y in 0..9 {
                let kind = u8::try_from(land.terrain_type(x, y)).unwrap_or(u8::MAX);
                let height = land.height[x * 9 + y];
                self.set((bx * 8 + x, by * 8 + y), kind, height, land.road(x, y) != 0);
            }
        }
        self.blocks += 1;
    }

    /// Every landblock the store's cell file holds, laid on a grid over its region.
    ///
    /// # Errors
    /// The region does not read, or the cell file holds no landblock.
    pub fn read(store: &RetailDatStore) -> Result<Self, String> {
        let mut grid = Self::start_read(store)?;
        for bx in 0..BLOCKS {
            grid.read_column(store, bx);
        }
        grid.finish_read()
    }

    fn start_read(store: &RetailDatStore) -> Result<Self, String> {
        let region = pyreal_world_data::landblock::load_region(store).map_err(|e| e.to_string())?;
        Ok(Self::of_region(&region))
    }

    /// Read the landblocks of column `bx`, south to north, and the buildings they stand.
    fn read_column(&mut self, store: &RetailDatStore, bx: i32) {
        use pyreal_client_runtime::world_build::{read_landblock, read_lbi};
        for by in 0..BLOCKS {
            let Some(land) = read_landblock(store, bx, by) else {
                continue;
            };
            #[allow(clippy::cast_sign_loss)] // LINT-OK: both within 0..255.
            self.add_landblock((bx as usize, by as usize), &land);
            if land.lbi_exists == 0 {
                continue;
            }
            let Some(info) = read_lbi(store, bx, by) else {
                continue;
            };
            self.add_buildings((bx, by), &info.buildings, |model| {
                use pyreal_assets::Decode as _;
                use pyreal_primitives::AssetSource as _;
                let bytes = store.read(model).ok()?;
                GfxObj::decode_payload_in(store.era_of(model), model, &bytes).ok()
            });
        }
    }

    /// Add the buildings landblock `(bx, by)` stands, each at its place and drawn at the size of
    /// its model, which `model` reads; one whose model does not read is not drawn.
    pub fn add_buildings(
        &mut self,
        (bx, by): (i32, i32),
        buildings: &[BuildInfo],
        model: impl Fn(pyreal_primitives::DataId) -> Option<GfxObj>,
    ) {
        for b in buildings {
            let at = (b.frame.origin.x, b.frame.origin.y);
            let covers = match self.covers.entry(b.id.0) {
                Entry::Occupied(known) => Some(*known.get()),
                Entry::Vacant(new) => model(b.id).and_then(|m| covers(&m)).map(|c| *new.insert(c)),
            };
            if covers.is_some() {
                self.stand_building((bx, by), b.id.0, at, b.frame.rotation);
            }
        }
    }

    /// Stand `model` on the picture at `(x, y)` meters into landblock `(bx, by)`, turned by
    /// `turned`.
    fn stand_building(
        &mut self,
        (bx, by): (i32, i32),
        model: u32,
        (x, y): (f32, f32),
        turned: pyreal_primitives::Quat,
    ) {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: within 0..255.
        let cells = |block: i32, m: f32| block as f32 * 8.0 + m / CELL_M;
        let q = turned;
        // The model's own east on the map: buildings stand upright, so its length is all but 1.
        let east = [
            1.0 - 2.0 * (q.y * q.y + q.z * q.z),
            2.0 * (q.x * q.y + q.w * q.z),
        ];
        self.standing.push(Standing {
            model,
            at: [cells(bx, x), cells(by, y)],
            east,
        });
    }

    /// The ground each building covers. A bridge is a row of buildings, some of them on its banks
    /// and piers: one of a model that stands over water, beside one that does, is part of it.
    fn footprints(&self, water: &[bool]) -> Vec<lines::Footprint> {
        /// How near a bridge's pieces stand, in landcells.
        const BESIDE: f32 = 1.6;
        let mut models = Vec::new();
        let mut all: Vec<lines::Footprint> = Vec::new();
        for b in &self.standing {
            let Some(&Covers(low, high)) = self.covers.get(&b.model) else {
                continue;
            };
            let [ex, ey] = b.east;
            let middle = [0, 1].map(|c| (low[c] + high[c]) / 2.0 / CELL_M);
            let middle = [
                b.at[0] + middle[0] * ex - middle[1] * ey,
                b.at[1] + middle[0] * ey + middle[1] * ex,
            ];
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            // LINT-OK: held to the world.
            let vertex = |v: f32| (v.max(0.0).round() as usize).min(LAST);
            models.push(b.model);
            all.push(lines::Footprint {
                middle,
                east: b.east,
                half: [0, 1].map(|c| (high[c] - low[c]) / 2.0 / CELL_M),
                over_water: self.wet(water, vertex(middle[1]) * VERTS + vertex(middle[0])),
            });
        }
        let mut over: BTreeMap<u32, Vec<[f32; 2]>> = BTreeMap::new();
        for (model, b) in models.iter().zip(&all).filter(|(_, b)| b.over_water) {
            over.entry(*model).or_default().push(b.middle);
        }
        let wet: Vec<[f32; 2]> = over.values().flatten().copied().collect();
        for (model, b) in models.iter().zip(&mut all) {
            b.over_water |= over.contains_key(model)
                && wet.iter().any(|at| {
                    (at[0] - b.middle[0]).abs() <= BESIDE && (at[1] - b.middle[1]).abs() <= BESIDE
                });
        }
        all
    }

    /// The road vertices to draw: those the data marks, but for a patch of road that never touches
    /// land, left on the sea's floor.
    fn roads_ashore(&self, water: &[bool]) -> Vec<bool> {
        let mut road = self.road.clone();
        let mut seen = vec![false; road.len()];
        for start in 0..self.road.len() {
            if !self.road[start] || seen[start] {
                continue;
            }
            seen[start] = true;
            let mut patch = vec![start];
            let mut next = 0;
            while next < patch.len() {
                let (x, y) = (patch[next] % VERTS, patch[next] / VERTS);
                for ny in y.saturating_sub(1)..=(y + 1).min(LAST) {
                    for nx in x.saturating_sub(1)..=(x + 1).min(LAST) {
                        let n = ny * VERTS + nx;
                        if self.road[n] && !seen[n] {
                            seen[n] = true;
                            patch.push(n);
                        }
                    }
                }
                next += 1;
            }
            if patch.iter().all(|&i| self.wet(water, i)) {
                for i in patch {
                    road[i] = false;
                }
            }
        }
        road
    }

    fn finish_read(self) -> Result<Self, String> {
        if self.blocks == 0 {
            return Err("the cell file holds no landblock".to_owned());
        }
        Ok(self)
    }

    /// Whether each terrain is water, by its index.
    fn water_kinds(&self) -> Vec<bool> {
        self.names
            .iter()
            .map(|n| n.to_ascii_lowercase().contains("water"))
            .collect()
    }

    /// Whether vertex `i` is water: a water terrain, or no landblock's.
    fn wet(&self, water: &[bool], i: usize) -> bool {
        water
            .get(usize::from(self.kind[i]))
            .copied()
            .unwrap_or(true)
    }

    /// Leave out the land no one was meant to see, as sea: each patch of land that reaches the
    /// world's edge, the four placeholder deserts in the far north, and any patch of a landblock's
    /// vertices or more that is all one terrain on dead-flat ground (the older data's sand in the
    /// far north; the real ones, islets, are a few dozen at most). Returns what it left out.
    pub fn drop_placeholder_land(&mut self) -> Vec<Placeholder> {
        /// The south-west corners of the placeholder deserts, east and north.
        const DESERTS: [(f64, f64); 4] =
            [(77.5, 78.5), (90.7, 69.1), (-102.0, 97.7), (-96.2, 98.1)];
        let water = self.water_kinds();
        let sea = self
            .names
            .iter()
            .position(|n| n == "WaterDeepSea")
            .or_else(|| water.iter().position(|w| *w))
            .and_then(|i| u8::try_from(i).ok())
            .unwrap_or(u8::MAX);
        let mut seen = vec![false; VERTS * VERTS];
        let mut patch: Vec<u32> = Vec::new();
        let mut dropped = Vec::new();
        for start in 0..VERTS * VERTS {
            if seen[start] || self.wet(&water, start) {
                continue;
            }
            seen[start] = true;
            patch.clear();
            patch.push(index(start));
            let mut next = 0;
            while next < patch.len() {
                let i = patch[next] as usize;
                next += 1;
                let (x, y) = (i % VERTS, i / VERTS);
                for ny in y.saturating_sub(1)..=(y + 1).min(LAST) {
                    for nx in x.saturating_sub(1)..=(x + 1).min(LAST) {
                        let n = ny * VERTS + nx;
                        if !seen[n] && !self.wet(&water, n) {
                            seen[n] = true;
                            patch.push(index(n));
                        }
                    }
                }
            }
            let (mut x0, mut y0, mut x1, mut y1) = (VERTS, VERTS, 0, 0);
            let first = patch[0] as usize;
            let (mut flat, mut one_kind) = (true, true);
            for &i in &patch {
                let i = i as usize;
                let (x, y) = (i % VERTS, i / VERTS);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                flat &= self.heights[usize::from(self.height[i])]
                    == self.heights[usize::from(self.height[first])];
                one_kind &= self.kind[i] == self.kind[first];
            }
            let why = if x0 == 0 || y0 == 0 || x1 == LAST || y1 == LAST {
                Why::Edge
            } else if DESERTS
                .iter()
                .any(|&(e, n)| (at(x0) - e).abs() < 0.06 && (at(y0) - n).abs() < 0.06)
            {
                Why::Desert
            } else if flat && one_kind && patch.len() >= 81 {
                Why::Flat
            } else {
                continue;
            };
            for &i in &patch {
                self.kind[i as usize] = sea;
                self.road[i as usize] = false;
            }
            dropped.push(Placeholder {
                vertices: patch.len(),
                why,
                south_west: (at(x0), at(y0)),
                north_east: (at(x1), at(y1)),
            });
        }
        dropped
    }

    /// The distance from the nearest land, in landcells, at each vertex and [`draw::PAST`] the
    /// world's edges: two chamfer passes.
    fn shore_distance(&self, water: &[bool]) -> Vec<f32> {
        use draw::{PAST, WIDE};
        let mut d = vec![f32::MAX; WIDE * WIDE];
        for (y, row) in d.chunks_mut(WIDE).skip(PAST).take(VERTS).enumerate() {
            for (x, d) in row[PAST..PAST + VERTS].iter_mut().enumerate() {
                if !self.wet(water, y * VERTS + x) {
                    *d = 0.0;
                }
            }
        }
        let diagonal = std::f32::consts::SQRT_2;
        let at = |x: usize, y: usize| y * WIDE + x;
        for y in 0..WIDE {
            for x in 0..WIDE {
                let mut best = d[at(x, y)];
                if x > 0 {
                    best = best.min(d[at(x - 1, y)] + 1.0);
                }
                if y > 0 {
                    best = best.min(d[at(x, y - 1)] + 1.0);
                    if x > 0 {
                        best = best.min(d[at(x - 1, y - 1)] + diagonal);
                    }
                    if x < WIDE - 1 {
                        best = best.min(d[at(x + 1, y - 1)] + diagonal);
                    }
                }
                d[at(x, y)] = best;
            }
        }
        for y in (0..WIDE).rev() {
            for x in (0..WIDE).rev() {
                let mut best = d[at(x, y)];
                if x < WIDE - 1 {
                    best = best.min(d[at(x + 1, y)] + 1.0);
                }
                if y < WIDE - 1 {
                    best = best.min(d[at(x, y + 1)] + 1.0);
                    if x < WIDE - 1 {
                        best = best.min(d[at(x + 1, y + 1)] + diagonal);
                    }
                    if x > 0 {
                        best = best.min(d[at(x - 1, y + 1)] + diagonal);
                    }
                }
                d[at(x, y)] = best;
            }
        }
        // Past the band every distance draws alike.
        for v in &mut d {
            *v = v.min(draw::FAR_FROM_SHORE);
        }
        d
    }

    /// Each vertex's light ([`draw::light`]).
    fn shading(&self) -> Vec<f32> {
        draw::light(|i| self.heights[usize::from(self.height[i])])
    }

    /// The placeholder land left out, and the shore and the shading worked out: everything the
    /// picture is drawn from.
    #[must_use]
    pub fn prepare(mut self) -> WorldMap {
        self.drop_placeholder_land();
        let water = self.water_kinds();
        let distance = self.shore_distance(&water);
        let light = self.shading();
        WorldMap::new(self, water, &distance, &light)
    }
}

/// Why a patch of land was left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// It reaches the world's edge.
    Edge,
    /// It is one of the placeholder deserts in the far north.
    Desert,
    /// It is a landblock or more of one terrain, with no rise or fall.
    Flat,
}

/// A patch of land left out: how many vertices, why, and its corners east and north.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placeholder {
    pub vertices: usize,
    pub why: Why,
    pub south_west: (f64, f64),
    pub north_east: (f64, f64),
}

/// Where vertex `v` stands on either axis, in the game's units.
fn at(v: usize) -> f64 {
    #[allow(clippy::cast_precision_loss)] // LINT-OK: a vertex within 0..2041.
    let v = v as f64;
    v / 10.0 - 101.95
}

/// Vertex index `i` as the patches keep it.
fn index(i: usize) -> u32 {
    u32::try_from(i).unwrap_or(u32::MAX)
}

/// The ground `model` covers, from its corners.
fn covers(model: &GfxObj) -> Option<Covers> {
    let mut corners = model.vertex_array.vertices.iter().map(|v| v.position);
    let first = corners.next()?;
    let from = Covers([first.x, first.y], [first.x, first.y]);
    Some(corners.fold(from, |Covers(low, high), p| {
        Covers(
            [low[0].min(p.x), low[1].min(p.y)],
            [high[0].max(p.x), high[1].max(p.y)],
        )
    }))
}

/// The world as the picture is drawn from it.
#[derive(Debug)]
pub struct WorldMap {
    land: draw::Land,
}

impl WorldMap {
    fn new(grid: MapGrid, water: Vec<bool>, distance: &[f32], light: &[f32]) -> Self {
        let lines = lines::Lines::new(&grid.roads_ashore(&water), &grid.footprints(&water));
        Self {
            land: draw::Land::new(&grid.names, water, grid.kind, distance, light, lines),
        }
    }

    /// The whole picture `side` pixels a side, to draw from.
    #[must_use]
    pub const fn sheet(&self, side: usize) -> draw::Sheet<'_> {
        draw::Sheet {
            land: &self.land,
            side,
            grid: false,
        }
    }

    /// The `w`×`h` window at pixel `(x0, y0)` of the picture made `times` as large.
    #[must_use]
    pub fn window_at(&self, times: usize, at: (usize, usize), size: (usize, usize)) -> Pixels {
        rows::window(&self.sheet(SIDE * times), at, size)
    }

    /// The `w`×`h` window of the picture at pixel `(x0, y0)`.
    #[must_use]
    pub fn window(&self, at: (usize, usize), size: (usize, usize)) -> Pixels {
        self.window_at(1, at, size)
    }

    /// Tile `(col, row)` of the picture made `times` as large: its [`TILE`]-pixel square there,
    /// which may lie past the picture's edges.
    #[must_use]
    pub fn tile(&self, times: usize, (col, row): (i32, i32)) -> Pixels {
        let part = Part {
            sheet: self.sheet(SIDE * times),
            corner: [col, row].map(|n| i64::from(n) * signed(TILE)),
            size: TILE,
            opaque: false,
        };
        rows::window(&part, (0, 0), (TILE, TILE))
    }

    /// The map `across` meters across and `size` pixels a side about `(ns, ew)`, in the game's
    /// units, with the sea drawn under it and past its edges.
    #[must_use]
    pub fn about(&self, (ns, ew): (f64, f64), across: f32, size: usize) -> Pixels {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few hundred pixels.
        let half = size as f64 / 2.0;
        let step = f64::from(across / CELL_M) / (2.0 * half).max(1.0);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: 2041.
        let whole = VERTS as f64;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: held to a picture's sides.
        let side = (whole / step).clamp(1.0, 1e6).round() as usize;
        #[allow(clippy::cast_precision_loss)] // LINT-OK: at most a million.
        let step = whole / side as f64;
        // Landcells from the picture's west and north edges.
        let (west, north) = ((ew - at(0)) * 10.0 + 0.5, whole - 0.5 - (ns - at(0)) * 10.0);
        #[allow(clippy::cast_possible_truncation)] // LINT-OK: within a few pictures.
        let corner = [west, north].map(|v| (v / step - half).round() as i64);
        let part = Part {
            sheet: self.sheet(side),
            corner,
            size,
            opaque: true,
        };
        rows::window(&part, (0, 0), (size, size))
    }

    /// The whole picture drawn [`OVERVIEW`] a side, with [`OVERVIEW_PAST`] more on each.
    #[must_use]
    pub fn overview(&self) -> Pixels {
        rows::window(
            &self.overview_part(),
            (0, 0),
            (OVERVIEW_WIDE, OVERVIEW_WIDE),
        )
    }

    fn overview_part(&self) -> Part<'_> {
        Part {
            sheet: self.sheet(OVERVIEW),
            corner: [-signed(OVERVIEW_PAST); 2],
            size: OVERVIEW_WIDE,
            opaque: false,
        }
    }
}

fn signed(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// A square of a sheet by its north-west pixel, which may lie past the sheet's edges.
struct Part<'a> {
    sheet: draw::Sheet<'a>,
    corner: [i64; 2],
    size: usize,
    /// Whether the open sea is drawn, rather than left clear.
    opaque: bool,
}

impl rows::Rows for Part<'_> {
    fn size(&self) -> (usize, usize) {
        (self.size, self.size)
    }

    fn draw_row(&self, row: usize, first: usize, out: &mut [u8]) {
        let [x, y] = self.corner;
        self.sheet
            .draw_from(y + signed(row), x + signed(first), out);
        if self.opaque {
            for px in out.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
        }
    }
}

fn overview_pixels(bgra: Vec<u8>) -> Pixels {
    Pixels {
        width: u32::try_from(OVERVIEW_WIDE).unwrap_or(0),
        height: u32::try_from(OVERVIEW_WIDE).unwrap_or(0),
        bgra,
    }
}

/// A world map built: what tiles are drawn from, and the overview when it was asked for.
#[derive(Debug)]
pub struct Built {
    pub map: Arc<WorldMap>,
    pub overview: Option<Pixels>,
}

/// The work of a [`MapBuild`], a step at a time.
struct Steps {
    store: Arc<RetailDatStore>,
    overview: bool,
    stage: Stage,
}

enum Stage {
    Start,
    /// The landblocks read up to a column.
    Reading(MapGrid, i32),
    Placeholders(MapGrid),
    Shore(MapGrid),
    Shading(MapGrid, Vec<f32>),
    /// The overview drawn up to a row.
    Overview(Arc<WorldMap>, Vec<u8>, usize),
    Done,
}

impl Steps {
    /// One step: a column of landblocks read, a stage of the preparing, or a band of the overview.
    /// `Some` once the build is done.
    fn step(&mut self) -> Option<Result<Built, String>> {
        let stage = std::mem::replace(&mut self.stage, Stage::Done);
        self.stage = match stage {
            Stage::Start => match MapGrid::start_read(&self.store) {
                Ok(grid) => Stage::Reading(grid, 0),
                Err(e) => return Some(Err(e)),
            },
            Stage::Reading(mut grid, bx) if bx < BLOCKS => {
                grid.read_column(&self.store, bx);
                Stage::Reading(grid, bx + 1)
            }
            Stage::Reading(grid, _) => match grid.finish_read() {
                Ok(grid) => Stage::Placeholders(grid),
                Err(e) => return Some(Err(e)),
            },
            Stage::Placeholders(mut grid) => {
                grid.drop_placeholder_land();
                Stage::Shore(grid)
            }
            Stage::Shore(grid) => {
                let distance = grid.shore_distance(&grid.water_kinds());
                Stage::Shading(grid, distance)
            }
            Stage::Shading(grid, distance) => {
                let light = grid.shading();
                let water = grid.water_kinds();
                let map = Arc::new(WorldMap::new(grid, water, &distance, &light));
                if !self.overview {
                    return Some(Ok(Built {
                        map,
                        overview: None,
                    }));
                }
                Stage::Overview(map, vec![0; OVERVIEW_WIDE * OVERVIEW_WIDE * 4], 0)
            }
            Stage::Overview(map, mut bgra, row) if row < OVERVIEW_WIDE => {
                let band = 16;
                let at = row * OVERVIEW_WIDE * 4;
                let end = ((row + band) * OVERVIEW_WIDE * 4).min(bgra.len());
                let part = map.overview_part();
                for (r, out) in bgra[at..end].chunks_mut(OVERVIEW_WIDE * 4).enumerate() {
                    rows::Rows::draw_row(&part, row + r, 0, out);
                }
                Stage::Overview(map, bgra, row + band)
            }
            Stage::Overview(map, bgra, _) => {
                return Some(Ok(Built {
                    map,
                    overview: Some(overview_pixels(bgra)),
                }));
            }
            Stage::Done => return Some(Err("the map was built already".to_owned())),
        };
        None
    }

    /// Every step until done or `stop` is set, the overview's bands shared among the machine's
    /// threads when `share` is set.
    fn run(mut self, share: bool, stop: &AtomicBool) -> Result<Built, String> {
        loop {
            if stop.load(Ordering::Relaxed) {
                return Err("the world map's build was stopped".to_owned());
            }
            if let (true, Stage::Overview(map, ..)) = (share, &self.stage) {
                let map = Arc::clone(map);
                let overview = map.overview();
                return Ok(Built {
                    map,
                    overview: Some(overview),
                });
            }
            if let Some(done) = self.step() {
                return done;
            }
        }
    }
}

/// A world map read, prepared and drawn off the frame; dropped, its thread stops.
pub struct MapBuild {
    done: std::sync::mpsc::Receiver<Result<Built, String>>,
    stop: Arc<AtomicBool>,
}

impl std::fmt::Debug for MapBuild {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MapBuild")
    }
}

impl Drop for MapBuild {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl MapBuild {
    /// Build the map from `store`'s landblocks, with its overview when `overview` is set, the
    /// overview shared among the machine's threads.
    #[must_use]
    pub fn start(store: Arc<RetailDatStore>, overview: bool) -> Self {
        Self::spawn(store, overview, true)
    }

    /// As [`MapBuild::start`], on its one thread alone: for a map built ahead of being asked for,
    /// which leaves the machine's other threads to the game.
    #[must_use]
    pub fn in_background(store: Arc<RetailDatStore>, overview: bool) -> Self {
        Self::spawn(store, overview, false)
    }

    fn spawn(store: Arc<RetailDatStore>, overview: bool, share: bool) -> Self {
        let steps = Steps {
            store,
            overview,
            stage: Stage::Start,
        };
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, done) = std::sync::mpsc::channel();
        let stopped = Arc::clone(&stop);
        let spawned = std::thread::Builder::new()
            .name("world map".to_owned())
            .spawn(move || {
                let _ = tx.send(steps.run(share, &stopped));
            });
        if let Err(e) = spawned {
            tracing::warn!("the world map's thread did not start: {e}");
        }
        Self { done, stop }
    }

    /// The map, once it is built.
    pub fn poll(&mut self) -> Option<Result<Built, String>> {
        match self.done.try_recv() {
            Ok(done) => Some(done),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Some(Err("the world map's thread stopped".to_owned()))
            }
        }
    }

    /// The map, waited for.
    pub fn wait(self) -> Result<Built, String> {
        self.done
            .recv()
            .unwrap_or_else(|_| Err("the world map's thread stopped".to_owned()))
    }
}

#[cfg(test)]
#[path = "world_map_tests.rs"]
mod tests;
