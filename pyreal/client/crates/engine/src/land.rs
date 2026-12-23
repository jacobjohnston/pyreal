//! The land as the GPU reads it beside the ground's triangles: one record per landscape vertex
//! of the loaded area (its height, terrain type, road, the cut of its cell, whether a building
//! stands there) and where the water lies.
//!
//! Retail draws water as ordinary ground: terrain types 16 to 20 are water, and a cell with a
//! water corner blends the water's picture in. Here the water is its own surface, laid at
//! retail's height: a water vertex's own height, and on the land beside it the level of the
//! water about it, so the water stays level up to a rising bank. Where it ends is a distance per
//! vertex (how far inside the water, negative on land): halfway between a water vertex and the
//! land beside it, rounded about lone water vertices, as retail's blend of the two pictures puts
//! it. Connected water vertices are one body, described by a [`crate::water::WaterLook`] picked
//! from its terrain types and its shore's.

use glam::{Vec2, Vec3};
use pyreal_terrain::consts::CELL_SIZE;
use pyreal_terrain::land::mesh::sw_to_ne_cut;
use pyreal_terrain::land::water::{road_bits, terrain_type, SurfChar, TERRAIN_SURF_CHAR};

/// Vertices along a block's side, its last shared with the next block.
const BLOCK_VERTICES: usize = 9;
/// How far from the water the distance is worked out, vertices; past it, the same.
const REACH: i32 = 10;

/// The record word's fields (`w` of a texel).
pub mod bits {
    /// The terrain type, 0 to 31.
    pub const TYPE: u32 = 0x1F;
    /// The road's two bits, shifted.
    pub const ROAD_SHIFT: u32 = 5;
    /// The cell whose south-west corner this is cuts south-west to north-east.
    pub const SW_TO_NE: u32 = 1 << 7;
    /// A building stands on the cell whose south-west corner this is.
    pub const BUILDING: u32 = 1 << 8;
    /// The water look's index, four bits.
    pub const LOOK_SHIFT: u32 = 9;
    /// The body's size class: its reach in eight-metre steps, seven bits.
    pub const SIZE_SHIFT: u32 = 13;
    /// The vertex is water.
    pub const WATER: u32 = 1 << 20;
    /// How far the body's swash runs up its shore, in [`super::SWASH_STEP`]s, six bits.
    pub const SWASH_SHIFT: u32 = 21;
    /// How steeply the bank rises from the water here ([`super::bank_rise`]), five bits.
    pub const BANK_SHIFT: u32 = 27;
}

/// The step the swash's run-up is kept in, metres.
pub const SWASH_STEP: f32 = 0.05;
/// The steepest bank kept, metres up a metre across; finer steps for gentle banks.
pub const BANK_MOST: f32 = 1.6;
/// How far over the level the ground stands where the still water stops showing against a bank.
pub const BANK_CLEAR: f32 = 0.05;
/// How far the ground beside a water vertex falls below it, metres, to be a brink its edge stops at.
const BRINK_DROP: f32 = 4.0;
/// How far over a pool's level the land at the end of its edge may stand and the fall still reach
/// along it, as far as the pool's water is painted.
const BRINK_RISE: f32 = 12.0;
/// Metres about a corner of a brink's line its water turns over from one piece's way to the next's.
const BRINK_TURN: f32 = 3.0;
/// Steps along a land edge the pool's reach along it is looked for at, and how far in from the
/// edge, metres, the pool must lie.
const BRINK_STEPS: usize = 24;
const BRINK_IN: f32 = 0.3;
/// How nearly two pieces of a pool's edge face the same way (cosine) to be one brink.
const BRINK_JOINS: f32 = 0.6;
/// How near a bigger fall's edge a smaller one facing another way lies, metres, to yield to it.
const BRINK_YIELDS: f32 = 30.0;
/// The steepest a pool's level lies across a triangle and is still a pool, metres up a metre
/// across (the shader's `WATER_TILT_MOST`).
const TILT_MOST: f32 = 0.12;
/// The steepest painted water lies and still runs as water; steeper, it falls (the shader's
/// `WATER_TILT_FALLS`).
const TILT_FALLS: f32 = 0.75;
/// How far under a pool's level the ground beside it lies before the pool is not drawn over it,
/// metres (the shader's `LW_POOL_OVER`).
const POOL_OVER: f32 = 0.5;
/// Painted running water left ground ([`pyreal_terrain::land::water::drawn_words`]): a fall's face.
pub const FALL_TYPE: u32 = 22;
/// How far past a fall's foot a pool lying level beside it reaches, metres: as far as past one of
/// its own vertices, so its shore lies where retail's painted water ends; the face hides the rest.
pub const FOOT_REACH: f32 = CELL_SIZE * 0.5;
/// How far over or under a fall's foot the pool beside it lies and still reaches it, metres.
const FOOT_LEVEL: f32 = 2.0;

/// The bank's rise (metres up a metre across) a word's five bits keep.
#[must_use]
pub fn bank_rise(code: u32) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let c = (code & 31) as f32 / 31.0;
    c * c * BANK_MOST
}

/// How far out from the drawn edge (halfway to the land) the still water stops showing against a
/// bank rising `rise` from a water vertex: retail's triangles lift the ground over the level from
/// the vertex on.
#[must_use]
pub fn bank_shift(rise: f32) -> f32 {
    (CELL_SIZE * 0.5 - BANK_CLEAR / rise.max(1e-4)).max(0.0)
}

/// One block's worth of what the field is built from.
#[derive(Debug, Clone)]
pub struct BlockLand {
    /// Its grid position.
    pub block: (i32, i32),
    /// Each vertex's height and terrain word, `vx * 9 + vy`.
    pub heights: [f32; 81],
    pub terrain: [u16; 81],
    /// The cells (`i * 8 + j`) a building stands on.
    pub buildings: Vec<usize>,
    /// Its buildings' footprints, block-local.
    pub footprints: Vec<Footprint>,
    /// Its statics' and scenery's ground clearings, block-local: each one's foot (x, y, z) and
    /// radius ([`crate::cover::clearing_radius`]).
    pub clearings: Vec<glam::Vec4>,
    /// Its drawn offset at the drawn ground's full vertices, as its triangles lay it
    /// ([`crate::terrain::DrawnGround::offsets`]), with Landscape Smoothing.
    pub drawn: Option<std::sync::Arc<Vec<f32>>>,
}

/// A building's footprint: where its frame stands, the way its own x axis faces, and its walls'
/// box in its own frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Footprint {
    pub at: Vec2,
    pub axis: Vec2,
    pub low: Vec2,
    pub high: Vec2,
}

impl Footprint {
    /// How far `p` lies outside the walls, metres; nought inside.
    #[must_use]
    pub fn gap(&self, p: Vec2) -> f32 {
        let d = p - self.at;
        let l = Vec2::new(d.dot(self.axis), d.dot(self.axis.perp()));
        (self.low - l).max(l - self.high).max(Vec2::ZERO).length()
    }
}

/// How far past a building's walls the cover keeps thinner (`cover.wgsl`'s clearing, with its
/// wander).
pub const CLEARING_REACH: f32 = 3.5;

/// One body of water: its vertices' look and how far it reaches.
#[derive(Debug, Clone, PartialEq)]
pub struct Body {
    /// Its water vertices.
    pub vertices: usize,
    /// The look it was given ([`crate::water::WaterTable`]'s index).
    pub look: usize,
    /// How far it reaches across, metres.
    pub reach: f32,
}

/// The land of the loaded area, one record per vertex, east then north.
#[derive(Debug, Clone, Default)]
pub struct LandField {
    /// The first vertex's world vertex coordinates (block times eight).
    pub first: (i32, i32),
    /// Vertices across and along.
    pub side: (usize, usize),
    /// Where the first vertex lies in render space.
    pub origin: Vec2,
    pub height: Vec<f32>,
    pub word: Vec<u32>,
    /// How far inside the water each vertex is, metres, negative on land.
    pub inside: Vec<f32>,
    /// The water's level at each vertex (on land, the water beside it).
    pub level: Vec<f32>,
    /// The ground a pool reaches up to under a fall: its foot and the cliff's base beside it.
    pub feet: Vec<bool>,
    /// The stretches of the pools' edges their water falls over ([`Self::find_brinks`]).
    pub brinks: Vec<Brink>,
    pub bodies: Vec<Body>,
    /// The loaded buildings' footprints, in render space.
    pub footprints: Vec<Footprint>,
    /// The loaded statics' and scenery's ground clearings, in render space.
    pub clearings: Vec<glam::Vec4>,
    /// The drawn ground's offset at its full vertices ([`crate::drawn::SUB`] a cell), east then north;
    /// empty without Landscape Smoothing.
    pub drawn: Vec<f32>,
    /// The shore field ([`crate::shore`]), when built.
    pub shore: Option<std::sync::Arc<crate::shore::ShoreField>>,
}

/// A stretch of a pool's edge its water falls over: along `line` (render space, the drop on its
/// right) at the pool's `level`, each piece of it falling toward its own of `dirs`, the pool's
/// water of look `look`.
#[derive(Debug, Clone, PartialEq)]
pub struct Brink {
    pub line: Vec<Vec2>,
    pub dirs: Vec<Vec2>,
    /// Its highest level, and its level at each point of `line` (it steps down between shelves).
    pub level: f32,
    pub levels: Vec<f32>,
    /// How far the land under it falls at most, metres.
    pub drop: f32,
    /// Its pool's look ([`crate::water::WaterTable`]'s index).
    pub look: usize,
}

impl Brink {
    /// Its length along its line, metres.
    #[must_use]
    pub fn length(&self) -> f32 {
        self.line.windows(2).map(|p| p[0].distance(p[1])).sum()
    }

    /// The point `s` metres along its line (before its start and past its end, straight on), and
    /// the way its water falls there, turning over [`BRINK_TURN`] about a corner.
    #[must_use]
    pub fn along(&self, s: f32) -> (Vec2, Vec2) {
        let last = self.dirs.len() - 1;
        let mut from = 0.0;
        for (k, p) in self.line.windows(2).enumerate() {
            let piece = p[0].distance(p[1]);
            if s <= from + piece || k == last {
                let at = p[0] + (p[1] - p[0]) / piece.max(1e-6) * (s - from);
                let (before, after) = (s - from, from + piece - s);
                let other = if before < after && k > 0 {
                    Some((self.dirs[k - 1], before))
                } else if after <= before && k < last {
                    Some((self.dirs[k + 1], after))
                } else {
                    None
                };
                let dir = match other {
                    Some((d, near)) if near < BRINK_TURN => {
                        let own = 0.5 + 0.5 * (near / BRINK_TURN).max(0.0);
                        (self.dirs[k] * own + d * (1.0 - own)).normalize_or(self.dirs[k])
                    }
                    _ => self.dirs[k],
                };
                return (at, dir);
            }
            from += piece;
        }
        (self.line[0], self.dirs[0])
    }

    /// Its level `s` metres along its line.
    #[must_use]
    pub fn level_at(&self, s: f32) -> f32 {
        let mut from = 0.0;
        for (k, p) in self.line.windows(2).enumerate() {
            let piece = p[0].distance(p[1]);
            if s <= from + piece {
                let t = ((s - from) / piece.max(1e-6)).clamp(0.0, 1.0);
                return self.levels[k] + (self.levels[k + 1] - self.levels[k]) * t;
            }
            from += piece;
        }
        self.levels[self.levels.len() - 1]
    }

    /// How far render-space `p` lies from its line, metres.
    #[must_use]
    pub fn distance(&self, p: Vec2) -> f32 {
        self.line
            .windows(2)
            .map(|l| {
                let along = l[1] - l[0];
                let t = ((p - l[0]).dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0);
                (l[0] + along * t).distance(p)
            })
            .fold(f32::MAX, f32::min)
    }
}

impl LandField {
    /// An empty field over `blocks` blocks a side from block `first`, the first vertex at
    /// `origin` in render space.
    #[must_use]
    pub fn new(first_block: (i32, i32), blocks: (usize, usize), origin: Vec2) -> Self {
        let side = (blocks.0 * 8 + 1, blocks.1 * 8 + 1);
        let n = side.0 * side.1;
        Self {
            first: (first_block.0 * 8, first_block.1 * 8),
            side,
            origin,
            height: vec![0.0; n],
            word: vec![0; n],
            inside: vec![-(REACH as f32) * CELL_SIZE; n],
            level: vec![0.0; n],
            feet: vec![false; n],
            brinks: Vec::new(),
            bodies: Vec::new(),
            footprints: Vec::new(),
            clearings: Vec::new(),
            drawn: Vec::new(),
            shore: None,
        }
    }

    /// The field moved `by` in render space, with everything it keeps there.
    pub fn translate(&mut self, by: Vec2) {
        self.origin += by;
        for f in &mut self.footprints {
            f.at += by;
        }
        for c in &mut self.clearings {
            *c += by.extend(0.0).extend(0.0);
        }
        for b in &mut self.brinks {
            for p in &mut b.line {
                *p += by;
            }
        }
    }

    /// The drawn ground's vertices across and along.
    #[must_use]
    pub fn drawn_side(&self) -> (usize, usize) {
        let s = crate::drawn::SUB;
        (
            self.side.0.saturating_sub(1) * s + 1,
            self.side.1.saturating_sub(1) * s + 1,
        )
    }

    /// The index of world vertex `(gx, gy)`, when the field holds it.
    #[must_use]
    pub fn index(&self, gx: i32, gy: i32) -> Option<usize> {
        let (x, y) = (gx - self.first.0, gy - self.first.1);
        let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
        (x < self.side.0 && y < self.side.1).then_some(y * self.side.0 + x)
    }

    /// Lays one block's vertices in.
    pub fn add_block(&mut self, b: &BlockLand) {
        #[allow(clippy::cast_precision_loss)]
        let corner = self.origin
            + Vec2::new(
                (b.block.0 * 8 - self.first.0) as f32,
                (b.block.1 * 8 - self.first.1) as f32,
            ) * CELL_SIZE;
        self.footprints
            .extend(b.footprints.iter().map(|f| Footprint {
                at: f.at + corner,
                ..*f
            }));
        self.clearings.extend(
            b.clearings
                .iter()
                .map(|c| *c + glam::Vec4::new(corner.x, corner.y, 0.0, 0.0)),
        );
        if let Some(d) = &b.drawn {
            let (w, h) = self.drawn_side();
            if self.drawn.is_empty() {
                self.drawn = vec![0.0; w * h];
            }
            let s = crate::drawn::SUB;
            let n = crate::drawn::BLOCK_SIDE;
            let (ox, oy) = (b.block.0 * 8 - self.first.0, b.block.1 * 8 - self.first.1);
            if let (Ok(ox), Ok(oy)) = (usize::try_from(ox), usize::try_from(oy)) {
                for v in 0..n {
                    for u in 0..n {
                        let (x, y) = (ox * s + u, oy * s + v);
                        if x < w && y < h {
                            self.drawn[y * w + x] = d.get(v * n + u).copied().unwrap_or(0.0);
                        }
                    }
                }
            }
        }
        for vx in 0..BLOCK_VERTICES {
            for vy in 0..BLOCK_VERTICES {
                let (gx, gy) = (
                    b.block.0 * 8 + i32::try_from(vx).unwrap_or(0),
                    b.block.1 * 8 + i32::try_from(vy).unwrap_or(0),
                );
                let Some(i) = self.index(gx, gy) else {
                    continue;
                };
                let k = vx * BLOCK_VERTICES + vy;
                let word = b.terrain[k];
                let mut w = u32::try_from(terrain_type(word)).unwrap_or(0)
                    | (u32::from(road_bits(word)) << bits::ROAD_SHIFT);
                if sw_to_ne_cut(gx, gy) {
                    w |= bits::SW_TO_NE;
                }
                if vx < 8 && vy < 8 && b.buildings.contains(&(vx * 8 + vy)) {
                    w |= bits::BUILDING;
                }
                if TERRAIN_SURF_CHAR[terrain_type(word)] == SurfChar::Water {
                    w |= bits::WATER;
                }
                // A block's last row is the next block's first: a building there is kept.
                self.word[i] = w | (self.word[i] & bits::BUILDING);
                self.height[i] = b.heights[k];
            }
        }
    }

    /// The footprints as the cover reads them: each two vectors (where it stands and its axis; its
    /// box), then for each vertex's cell the first and count of its list, then the lists (each a
    /// footprint whose clearing reaches the cell). A field with none holds one far footprint.
    #[must_use]
    pub fn footprint_buffers(&self) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let (w, h) = self.side;
        let mut prints = Vec::new();
        let far = Footprint {
            at: Vec2::splat(-1.0e7),
            axis: Vec2::X,
            low: Vec2::ZERO,
            high: Vec2::ZERO,
        };
        for f in self.footprints.iter().chain([&far]) {
            for v in [
                f.at.x, f.at.y, f.axis.x, f.axis.y, f.low.x, f.low.y, f.high.x, f.high.y,
            ] {
                prints.extend(v.to_le_bytes());
            }
        }
        let mut lists: Vec<Vec<u32>> = vec![Vec::new(); w * h];
        for (k, f) in self.footprints.iter().enumerate() {
            let corners = [
                f.low,
                Vec2::new(f.high.x, f.low.y),
                f.high,
                Vec2::new(f.low.x, f.high.y),
            ]
            .map(|c| f.at + f.axis * c.x + f.axis.perp() * c.y);
            let lo = corners.iter().fold(Vec2::splat(f32::MAX), |a, c| a.min(*c)) - CLEARING_REACH;
            let hi = corners.iter().fold(Vec2::splat(f32::MIN), |a, c| a.max(*c)) + CLEARING_REACH;
            let cell = |v: Vec2| ((v - self.origin) / CELL_SIZE).floor();
            let (a, b) = (cell(lo), cell(hi));
            #[allow(clippy::cast_possible_truncation)]
            for y in (a.y as i64).max(0)..=(b.y as i64).min(h as i64 - 1) {
                for x in (a.x as i64).max(0)..=(b.x as i64).min(w as i64 - 1) {
                    #[allow(clippy::cast_sign_loss)]
                    lists[y as usize * w + x as usize].push(u32::try_from(k).unwrap_or(0));
                }
            }
        }
        let (mut ranges, mut list) = (Vec::with_capacity(w * h * 8), Vec::new());
        for l in &lists {
            let first = u32::try_from(list.len() / 4).unwrap_or(0);
            for v in [first, u32::try_from(l.len()).unwrap_or(0)] {
                ranges.extend(v.to_le_bytes());
            }
            for v in l {
                list.extend(v.to_le_bytes());
            }
        }
        list.extend(0u32.to_le_bytes());
        (prints, ranges, list)
    }

    /// Whether vertex `i` is water.
    #[must_use]
    pub fn is_water(&self, i: usize) -> bool {
        self.word[i] & bits::WATER != 0
    }

    /// Works out where the water lies: each vertex's distance inside it, the water's level, its
    /// bodies and their looks (picked from `looks` by its water's terrain types and its shore's).
    pub fn finish(&mut self, looks: &crate::water::WaterTable) {
        self.demote_steps();
        let (w, h) = (self.side.0, self.side.1);
        let at = |x: i32, y: i32| -> Option<usize> {
            (x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h)
                .then(|| y as usize * w + x as usize)
        };
        let half = CELL_SIZE * 0.5;
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let water = self.is_water(i);
                // The nearest vertex of the other kind.
                let mut best = f32::MAX;
                for dy in -REACH..=REACH {
                    for dx in -REACH..=REACH {
                        let (Ok(xi), Ok(yi)) = (i32::try_from(x), i32::try_from(y)) else {
                            continue;
                        };
                        let Some(j) = at(xi + dx, yi + dy) else {
                            continue;
                        };
                        if self.is_water(j) != water {
                            #[allow(clippy::cast_precision_loss)]
                            let d = ((dx * dx + dy * dy) as f32).sqrt() * CELL_SIZE;
                            best = best.min(d);
                        }
                    }
                }
                let d = if best == f32::MAX {
                    REACH as f32 * CELL_SIZE
                } else {
                    best
                };
                self.inside[i] = if water { d - half } else { half - d };
                // A water vertex's level is its height; a land vertex's, the highest water about it
                // not over its ground (the upper pool at a fall's top), else the lowest.
                self.level[i] = self.height[i];
                if !water {
                    let (mut low, mut under) = (f32::MAX, f32::MIN);
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            let (Ok(xi), Ok(yi)) = (i32::try_from(x), i32::try_from(y)) else {
                                continue;
                            };
                            if let Some(j) = at(xi + dx, yi + dy).filter(|&j| self.is_water(j)) {
                                low = low.min(self.height[j]);
                                if self.height[j] <= self.height[i] {
                                    under = under.max(self.height[j]);
                                }
                            }
                        }
                    }
                    if under > f32::MIN {
                        self.level[i] = under;
                    } else if low < f32::MAX {
                        self.level[i] = low;
                    }
                }
            }
        }
        self.reach_feet();
        self.find_bodies(looks);
        self.find_banks();
        self.find_brinks();
    }

    /// Whether vertex `i` is a fall's face or foot: painted running water left ground.
    #[must_use]
    pub fn is_fall(&self, i: usize) -> bool {
        !self.is_water(i) && self.word[i] & bits::TYPE == FALL_TYPE
    }

    /// How near render-space `p` lies to a fall's face or foot or the cliff's base beside it, 0
    /// to 1, bilinear between the vertices ([`Self::is_fall`], [`Self::feet`]); nought outside the
    /// field.
    #[must_use]
    pub fn fall_share(&self, p: Vec2) -> f32 {
        let q = (p - self.origin) / CELL_SIZE;
        let c = q.floor();
        let (x, y) = (
            pyreal_primitives::num::floor_to_i32(c.x),
            pyreal_primitives::num::floor_to_i32(c.y),
        );
        let f = q - c;
        let at = |dx: i32, dy: i32| {
            self.index(self.first.0 + x + dx, self.first.1 + y + dy)
                .map_or(0.0, |i| {
                    f32::from(u8::from(self.is_fall(i) || self.feet[i]))
                })
        };
        (at(0, 0) * (1.0 - f.x) + at(1, 0) * f.x) * (1.0 - f.y)
            + (at(0, 1) * (1.0 - f.x) + at(1, 1) * f.x) * f.y
    }

    /// Whether no water lies at render-space `p`, as the water's shader takes it: the water's
    /// level tilts across its triangle there more than [`TILT_FALLS`] (a face its water falls
    /// down), or more than [`TILT_MOST`] where a corner of its cell is land and its water
    /// corners lie level (the tilt is the land's, not water running down), or the ground lies
    /// more than
    /// [`POOL_OVER`] under it (land dropping away beside the pool, which it would run off). True
    /// outside the field.
    #[must_use]
    pub fn no_pool(&self, p: Vec2) -> bool {
        let q = (p - self.origin) / CELL_SIZE;
        let c = q.floor();
        let (x, y) = (
            pyreal_primitives::num::floor_to_i32(c.x),
            pyreal_primitives::num::floor_to_i32(c.y),
        );
        let mut at = [0usize; 4];
        for (k, (dx, dy)) in [(0, 0), (1, 0), (0, 1), (1, 1)].into_iter().enumerate() {
            let Some(i) = self.index(self.first.0 + x + dx, self.first.1 + y + dy) else {
                return true;
            };
            at[k] = i;
        }
        let cut = self.word[at[0]] & bits::SW_TO_NE != 0;
        let (l, g) = (at.map(|i| self.level[i]), at.map(|i| self.height[i]));
        let tilt = triangles_slope(cut, l, q - c).length() / CELL_SIZE;
        on_triangles(cut, l, q - c) - on_triangles(cut, g, q - c) > POOL_OVER
            || tilt > TILT_FALLS
            || (tilt > TILT_MOST && at.iter().any(|&i| !self.is_water(i)) && {
                let wet = at
                    .iter()
                    .filter(|&&i| self.is_water(i))
                    .map(|&i| self.height[i]);
                let (lo, hi) = wet.fold((f32::MAX, f32::MIN), |(lo, hi), h| (lo.min(h), hi.max(h)));
                hi - lo <= TILT_MOST * CELL_SIZE
            })
    }

    /// Whether the land at render-space `p` is a fall's own ground, which its water runs on
    /// across even where it lies level: a corner of its cell is a fall's ([`Self::is_fall`]).
    #[must_use]
    pub fn fall_ground_at(&self, p: Vec2) -> bool {
        let q = ((p - self.origin) / CELL_SIZE).floor();
        let (x, y) = (
            pyreal_primitives::num::floor_to_i32(q.x),
            pyreal_primitives::num::floor_to_i32(q.y),
        );
        [(0, 0), (1, 0), (0, 1), (1, 1)].iter().any(|&(dx, dy)| {
            self.index(self.first.0 + x + dx, self.first.1 + y + dy)
                .is_some_and(|i| self.is_fall(i))
        })
    }

    /// The level of the pool lying at render-space `p`, where one does ([`Self::water_at`] inside
    /// it and not [`Self::no_pool`]).
    #[must_use]
    pub fn pool_at(&self, p: Vec2) -> Option<f32> {
        self.water_at(p)
            .filter(|w| w.1 > 0.5 && !self.no_pool(p))
            .map(|w| w.0)
    }

    /// A lone water vertex on a step down a fall (no water level with it about it, a fall's
    /// vertex beside it and painted water more than [`BRINK_DROP`] under it beside it) is the
    /// fall's ground, not a pool perched on the cliff.
    fn demote_steps(&mut self) {
        let (w, h) = (self.side.0, self.side.1);
        let falls = |i: usize| self.word[i] & (bits::TYPE | bits::WATER) == FALL_TYPE;
        let steps: Vec<usize> = (0..w * h)
            .filter(|&i| {
                if !self.is_water(i) {
                    return false;
                }
                let (x, y) = (i % w, i / w);
                let about = (y.saturating_sub(1)..=(y + 1).min(h - 1))
                    .flat_map(|b| {
                        (x.saturating_sub(1)..=(x + 1).min(w - 1)).map(move |a| b * w + a)
                    })
                    .filter(|&j| j != i);
                let beside = [
                    (x > 0).then(|| i - 1),
                    (x + 1 < w).then(|| i + 1),
                    (y > 0).then(|| i - w),
                    (y + 1 < h).then(|| i + w),
                ];
                let drop = |j: usize| self.height[i] - self.height[j];
                !about
                    .clone()
                    .any(|j| self.is_water(j) && drop(j).abs() <= 1.0)
                    && beside.iter().flatten().any(|&j| falls(j))
                    && beside
                        .iter()
                        .flatten()
                        .any(|&j| (falls(j) || self.is_water(j)) && drop(j) > BRINK_DROP)
            })
            .collect();
        for i in steps {
            self.word[i] = (self.word[i] & !(bits::WATER | bits::TYPE)) | FALL_TYPE;
        }
    }

    /// The stretches of the pools' edges their water falls over ([`Brink`]): the land's own edges
    /// (cell sides and the cut across a cell) that lie level with a pool (or end on land up to
    /// [`BRINK_RISE`] over it), as far along as the pool lies against them ([`Self::pool_at`]),
    /// where the triangle on their other side drops more than [`BRINK_DROP`] and steeper than
    /// [`TILT_FALLS`]; joined end to end into lines, with the edge stepping down between two
    /// shelves' pools, and kept where the land under some piece is painted water. A smaller one
    /// close under a bigger one's edge and facing another way yields to it ([`BRINK_YIELDS`]).
    fn find_brinks(&mut self) {
        struct Piece {
            ends: [(usize, usize); 2],
            line: [Vec2; 2],
            whole: [bool; 2],
            dir: Vec2,
            level: [f32; 2],
            drop: f32,
            painted: bool,
            look: usize,
        }
        let (w, h) = (self.side.0, self.side.1);
        #[allow(clippy::cast_precision_loss)]
        let place = |v: (usize, usize)| self.origin + Vec2::new(v.0 as f32, v.1 as f32) * CELL_SIZE;
        let mut pieces: Vec<Piece> = Vec::new();
        // The edges between two shelves' pools, stepping down from one to the next.
        let mut ramps: Vec<Piece> = Vec::new();
        for y in 0..h.saturating_sub(1) {
            for x in 0..w.saturating_sub(1) {
                let c = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)];
                let triangles = if self.word[y * w + x] & bits::SW_TO_NE != 0 {
                    [[0, 1, 3], [0, 3, 2]]
                } else {
                    [[0, 1, 2], [3, 2, 1]]
                };
                for t in triangles {
                    for k in 0..3 {
                        let (p, q, r) = (c[t[k]], c[t[(k + 1) % 3]], c[t[(k + 2) % 3]]);
                        let i = |v: (usize, usize)| v.1 * w + v.0;
                        let Some(pool) = [p, q].into_iter().find(|&v| self.is_water(i(v))) else {
                            continue;
                        };
                        let level = self.height[i(pool)];
                        let (hp, hq, hr) =
                            (self.height[i(p)], self.height[i(q)], self.height[i(r)]);
                        let run = place(p).distance(place(q));
                        let painted =
                            self.is_fall(i(r)) || self.is_water(i(r)) || self.inside[i(r)] > 0.0;
                        if self.is_water(i(p))
                            && self.is_water(i(q))
                            && (hp - hq).abs() > TILT_FALLS * run
                            && hp.min(hq) - hr > BRINK_DROP
                        {
                            let across = (place(q) - place(p)).perp().normalize_or_zero();
                            let dir = if across.dot(place(r) - place(p)) < 0.0 {
                                -across
                            } else {
                                across
                            };
                            if hp.min(hq) - hr > TILT_FALLS * dir.dot(place(r) - place(p)) {
                                let (a, b) = if (place(q) - place(p)).perp().dot(dir) < 0.0 {
                                    (p, q)
                                } else {
                                    (q, p)
                                };
                                ramps.push(Piece {
                                    ends: [a, b],
                                    line: [place(a), place(b)],
                                    whole: [true, true],
                                    dir,
                                    level: [self.height[i(a)], self.height[i(b)]],
                                    drop: hp.max(hq) - hr,
                                    painted,
                                    look: ((self.word[i(pool)] >> bits::LOOK_SHIFT) & 0xF) as usize,
                                });
                            }
                            continue;
                        }
                        let fits = |v: (usize, usize)| {
                            let over = self.height[i(v)] - level;
                            over >= -1.0
                                && over <= if self.is_water(i(v)) { 1.0 } else { BRINK_RISE }
                        };
                        if !fits(p) || !fits(q) || level - self.height[i(r)] <= BRINK_DROP {
                            continue;
                        }
                        let across = (place(q) - place(p)).perp().normalize_or_zero();
                        let dir = if across.dot(place(r) - place(p)) < 0.0 {
                            -across
                        } else {
                            across
                        };
                        // A gentler face its water runs down as water.
                        if level - self.height[i(r)] <= TILT_FALLS * dir.dot(place(r) - place(p)) {
                            continue;
                        }
                        // The drop on the right of the way along it.
                        let (a, b) = if (place(q) - place(p)).perp().dot(dir) < 0.0 {
                            (p, q)
                        } else {
                            (q, p)
                        };
                        #[allow(clippy::cast_precision_loss)]
                        let at = |k: usize| {
                            place(a) + (place(b) - place(a)) * (k as f32 / BRINK_STEPS as f32)
                        };
                        // Looked for just inside the edge's ends, clear of the cells beside it.
                        let held = |k: usize| {
                            let inward = (place(b) - place(a)).normalize_or_zero()
                                * if k == 0 {
                                    0.05
                                } else if k == BRINK_STEPS {
                                    -0.05
                                } else {
                                    0.0
                                };
                            self.pool_at(at(k) + inward - dir * BRINK_IN).is_some()
                        };
                        let Some(first) = (0..=BRINK_STEPS).find(|&k| held(k)) else {
                            continue;
                        };
                        let last = (0..=BRINK_STEPS).rev().find(|&k| held(k)).unwrap_or(first);
                        if last == first {
                            continue;
                        }
                        pieces.push(Piece {
                            ends: [a, b],
                            line: [at(first), at(last)],
                            whole: [first == 0, last == BRINK_STEPS],
                            dir,
                            level: [level; 2],
                            drop: level - self.height[i(r)],
                            painted,
                            look: ((self.word[i(pool)] >> bits::LOOK_SHIFT) & 0xF) as usize,
                        });
                    }
                }
            }
        }
        // A ramp is a fall's where the edges of the shelves at both its ends are.
        for r in ramps {
            let joins = |end: usize| {
                pieces.iter().any(|o| {
                    o.whole[1 - end]
                        && o.ends[1 - end] == r.ends[end]
                        && (o.level[1 - end] - r.level[end]).abs() <= 1.0
                        && o.dir.dot(r.dir) >= 0.95
                })
            };
            if joins(0) && joins(1) {
                pieces.push(r);
            }
        }
        let next = |k: usize| {
            let a = &pieces[k];
            (0..pieces.len())
                .filter(|&j| {
                    let b = &pieces[j];
                    j != k
                        && a.whole[1]
                        && b.whole[0]
                        && a.ends[1] == b.ends[0]
                        && (a.level[1] - b.level[0]).abs() <= 1.0
                        && a.dir.dot(b.dir) >= BRINK_JOINS
                })
                .max_by(|&i, &j| {
                    a.dir
                        .dot(pieces[i].dir)
                        .total_cmp(&a.dir.dot(pieces[j].dir))
                })
        };
        let after: Vec<Option<usize>> = (0..pieces.len()).map(next).collect();
        let mut led = vec![false; pieces.len()];
        for n in after.iter().flatten() {
            led[*n] = true;
        }
        let mut brinks = Vec::new();
        let mut taken = vec![false; pieces.len()];
        for start in (0..pieces.len())
            .filter(|&k| !led[k])
            .chain(0..pieces.len())
        {
            if taken[start] {
                continue;
            }
            let mut chain = Vec::new();
            let mut k = Some(start);
            while let Some(i) = k.filter(|&i| !taken[i]) {
                taken[i] = true;
                chain.push(i);
                k = after[i];
            }
            if !chain.iter().any(|&i| pieces[i].painted) {
                continue;
            }
            let mut line = vec![pieces[chain[0]].line[0]];
            line.extend(chain.iter().map(|&i| pieces[i].line[1]));
            let mut levels = vec![pieces[chain[0]].level[0]];
            levels.extend(chain.iter().map(|&i| pieces[i].level[1]));
            brinks.push(Brink {
                line,
                dirs: chain.iter().map(|&i| pieces[i].dir).collect(),
                level: levels.iter().copied().fold(f32::MIN, f32::max),
                levels,
                drop: chain.iter().map(|&i| pieces[i].drop).fold(0.0, f32::max),
                look: pieces[chain[0]].look,
            });
        }
        // A smaller fall close under a bigger one's edge and facing another way is part of it.
        let size = |b: &Brink| b.length() * b.drop;
        let way = |b: &Brink| {
            b.dirs
                .iter()
                .fold(Vec2::ZERO, |s, d| s + *d)
                .normalize_or_zero()
        };
        let yields: Vec<bool> = brinks
            .iter()
            .map(|b| {
                let mid = b.along(b.length() * 0.5).0;
                brinks.iter().any(|o| {
                    size(o) > size(b)
                        && o.distance(mid) <= BRINK_YIELDS
                        && way(o).dot(way(b)) < BRINK_JOINS
                })
            })
            .collect();
        // A shelf's own edge under a higher fall's cascade is that fall's: its water runs on
        // over the shelf and down ([`crate::falls::SHELF_REACH`]).
        let under: Vec<bool> = brinks
            .iter()
            .map(|b| {
                let mid = b.along(b.length() * 0.5).0;
                brinks.iter().any(|o| {
                    o.level - b.level > BRINK_DROP && {
                        let near = o
                            .line
                            .windows(2)
                            .map(|l| {
                                let along = l[1] - l[0];
                                let t = ((mid - l[0]).dot(along)
                                    / along.length_squared().max(1e-6))
                                .clamp(0.0, 1.0);
                                l[0] + along * t
                            })
                            .min_by(|a, c| a.distance(mid).total_cmp(&c.distance(mid)))
                            .unwrap_or(o.line[0]);
                        near.distance(mid) <= crate::falls::SHELF_REACH
                            && (mid - near).dot(way(o)) > 0.0
                    }
                })
            })
            .collect();
        let yields: Vec<bool> = yields.iter().zip(&under).map(|(a, b)| *a || *b).collect();
        let mut keep = yields.iter().map(|y| !y);
        brinks.retain(|_| keep.next().unwrap_or(true));
        self.brinks = brinks;
    }

    /// A pool lying level beside a fall's foot reaches [`FOOT_REACH`] past it to meet the face,
    /// rather than stopping halfway with a shore between; so does the ground level with the foot
    /// or the pool beside it along the cliff's base, under the pool above: where its water lands.
    fn reach_feet(&mut self) {
        let (w, h) = (self.side.0, self.side.1);
        let around = |x: usize, y: usize| {
            (y.saturating_sub(1)..=(y + 1).min(h - 1)).flat_map(move |b| {
                (x.saturating_sub(1)..=(x + 1).min(w - 1)).map(move |a| b * w + a)
            })
        };
        let mut feet = vec![false; w * h];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                feet[i] = self.is_fall(i)
                    && around(x, y).any(|j| {
                        self.is_water(j) && (self.height[j] - self.height[i]).abs() <= FOOT_LEVEL
                    });
            }
        }
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let base = !feet[i]
                    && !self.is_water(i)
                    && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| {
                        let (Some(a), Some(b)) =
                            (x.checked_add_signed(dx), y.checked_add_signed(dy))
                        else {
                            return false;
                        };
                        a < w
                            && b < h
                            && (feet[b * w + a] || self.is_water(b * w + a))
                            && (self.height[b * w + a] - self.height[i]).abs() <= FOOT_LEVEL
                    })
                    && around(x, y)
                        .any(|j| self.is_water(j) && self.height[j] > self.height[i] + FOOT_LEVEL);
                if feet[i] || base {
                    self.inside[i] = self.inside[i].max(FOOT_REACH);
                    self.feet[i] = true;
                }
            }
        }
    }

    /// Each vertex beside the other kind: how steeply the bank rises across the water's edge
    /// there, kept in the word: for a land vertex the most up a metre across to the water beside
    /// it (a cliff's, not a beach's), for a water vertex the least to the land beside it, so a
    /// pool with level ground on one side reaches out over it. A drop beside the water raises
    /// none: no pool is drawn over one ([`Self::no_pool`]).
    fn find_banks(&mut self) {
        let (w, h) = (self.side.0, self.side.1);
        let mut out = self.word.clone();
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let water = self.is_water(i);
                let mut rise = if water { f32::MAX } else { 0.0f32 };
                for dy in -1isize..=1 {
                    for dx in -1isize..=1 {
                        let (Some(nx), Some(ny)) =
                            (x.checked_add_signed(dx), y.checked_add_signed(dy))
                        else {
                            continue;
                        };
                        if nx >= w || ny >= h {
                            continue;
                        }
                        let j = ny * w + nx;
                        if self.is_water(j) == water {
                            continue;
                        }
                        let (land, wet) = if water { (j, i) } else { (i, j) };
                        #[allow(clippy::cast_precision_loss)]
                        let across = ((dx * dx + dy * dy) as f32).sqrt() * CELL_SIZE;
                        let up = (self.height[land] - self.height[wet]).max(0.0);
                        rise = if water {
                            rise.min(up / across)
                        } else {
                            rise.max(up / across)
                        };
                    }
                }
                if rise == f32::MAX {
                    rise = 0.0;
                }
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let steps = (((rise.max(0.0) / BANK_MOST).sqrt() * 31.0).round() as u32).min(31);
                out[i] = (out[i] & !(31 << bits::BANK_SHIFT)) | (steps << bits::BANK_SHIFT);
            }
        }
        self.word = out;
    }

    /// How steeply the bank rises from the water at render-space `p` (metres up a metre across)
    /// and how far out from the drawn edge the still water stops showing ([`bank_shift`]),
    /// bilinear between the vertices.
    #[must_use]
    pub fn bank_at(&self, p: Vec2) -> (f32, f32) {
        let q = (p - self.origin) / CELL_SIZE;
        let c = q.floor();
        let (x, y) = (
            pyreal_primitives::num::floor_to_i32(c.x),
            pyreal_primitives::num::floor_to_i32(c.y),
        );
        let f = q - c;
        let at = |dx: i32, dy: i32| {
            let rise = self
                .index(self.first.0 + x + dx, self.first.1 + y + dy)
                .map_or(0.0, |i| bank_rise(self.word[i] >> bits::BANK_SHIFT));
            Vec2::new(rise, if rise > 0.0 { bank_shift(rise) } else { 0.0 })
        };
        let v = (at(0, 0) * (1.0 - f.x) + at(1, 0) * f.x) * (1.0 - f.y)
            + (at(0, 1) * (1.0 - f.x) + at(1, 1) * f.x) * f.y;
        (v.x, v.y)
    }

    /// Connected water vertices, each body given a look, a size class and its swash.
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    fn find_bodies(&mut self, looks: &crate::water::WaterTable) {
        let (w, h) = (self.side.0, self.side.1);
        let mut body = vec![usize::MAX; w * h];
        self.bodies.clear();
        for start in 0..w * h {
            if !self.is_water(start) || body[start] != usize::MAX {
                continue;
            }
            let id = self.bodies.len();
            let mut stack = vec![start];
            body[start] = id;
            let mut members = Vec::new();
            let mut water_types = [0u32; 32];
            let mut shore_types = [0u32; 32];
            let (mut lo, mut hi) = ((usize::MAX, usize::MAX), (0, 0));
            while let Some(i) = stack.pop() {
                members.push(i);
                let (x, y) = (i % w, i / w);
                lo = (lo.0.min(x), lo.1.min(y));
                hi = (hi.0.max(x), hi.1.max(y));
                water_types[(self.word[i] & bits::TYPE) as usize] += 1;
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < 0 || ny < 0 || nx as usize >= w || ny as usize >= h {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if self.is_water(j) {
                        if body[j] == usize::MAX {
                            body[j] = id;
                            stack.push(j);
                        }
                    } else {
                        shore_types[(self.word[j] & bits::TYPE) as usize] += 1;
                    }
                }
            }
            #[allow(clippy::cast_precision_loss)]
            let reach = ((hi.0 - lo.0).max(hi.1 - lo.1) + 1) as f32 * CELL_SIZE;
            let l = looks.pick(&water_types, &shore_types).min(15);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let size = ((reach / 8.0) as u32).min(127);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let swash = looks.looks.get(l).map_or(0, |k| {
                ((k.swash / SWASH_STEP).round().max(0.0) as u32).min(63)
            });
            for &i in &members {
                self.word[i] |= (u32::try_from(l).unwrap_or(0) << bits::LOOK_SHIFT)
                    | (size << bits::SIZE_SHIFT)
                    | (swash << bits::SWASH_SHIFT);
            }
            self.bodies.push(Body {
                vertices: members.len(),
                look: l,
                reach,
            });
        }
        // The land beside a body takes its look, so the edge of the water reads it.
        let looked: Vec<u32> = (0..w * h)
            .map(|i| {
                if self.is_water(i) {
                    return self.word[i];
                }
                let (x, y) = (i % w, i / w);
                let mut out = self.word[i];
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                        if nx < 0 || ny < 0 || nx as usize >= w || ny as usize >= h {
                            continue;
                        }
                        let j = ny as usize * w + nx as usize;
                        if self.is_water(j) {
                            let keep = (0xF << bits::LOOK_SHIFT)
                                | (0x7F << bits::SIZE_SHIFT)
                                | (0x3F << bits::SWASH_SHIFT);
                            out = (out & !keep) | (self.word[j] & keep);
                        }
                    }
                }
                out
            })
            .collect();
        self.word = looked;
    }

    /// The texels the GPU reads, four words a vertex: height, distance inside the water and the
    /// water's level as float bits, then the record word.
    #[must_use]
    pub fn texels(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.word.len() * 16);
        for i in 0..self.word.len() {
            for v in [
                self.height[i].to_bits(),
                self.inside[i].to_bits(),
                self.level[i].to_bits(),
                self.word[i],
            ] {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        out
    }

    /// Retail's height at render-space `p`, on its triangles, when the field holds it.
    #[must_use]
    pub fn height_at(&self, p: Vec2) -> Option<f32> {
        let q = (p - self.origin) / CELL_SIZE;
        let c = q.floor();
        let (x, y) = (
            pyreal_primitives::num::floor_to_i32(c.x),
            pyreal_primitives::num::floor_to_i32(c.y),
        );
        let i00 = self.index(self.first.0 + x, self.first.1 + y)?;
        let i10 = self.index(self.first.0 + x + 1, self.first.1 + y)?;
        let i01 = self.index(self.first.0 + x, self.first.1 + y + 1)?;
        let i11 = self.index(self.first.0 + x + 1, self.first.1 + y + 1)?;
        let h = |i: usize| self.height[i];
        Some(on_triangles(
            self.word[i00] & bits::SW_TO_NE != 0,
            [h(i00), h(i10), h(i01), h(i11)],
            q - c,
        ))
    }

    /// The drawn ground's offset at render-space `p`, as its triangles lay it; nought without
    /// Landscape Smoothing or outside the field.
    #[must_use]
    pub fn drawn_offset(&self, p: Vec2) -> f32 {
        if self.drawn.is_empty() {
            return 0.0;
        }
        let (w, h) = self.drawn_side();
        let q = (p - self.origin) / crate::drawn::STEP;
        let c = q.floor();
        let (x, y) = (
            pyreal_primitives::num::floor_to_i32(c.x),
            pyreal_primitives::num::floor_to_i32(c.y),
        );
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
            return 0.0;
        };
        if x + 1 >= w || y + 1 >= h {
            return 0.0;
        }
        let s = crate::drawn::SUB;
        let cut = self
            .index(
                self.first.0 + i32::try_from(x / s).unwrap_or(0),
                self.first.1 + i32::try_from(y / s).unwrap_or(0),
            )
            .is_some_and(|i| self.word[i] & bits::SW_TO_NE != 0);
        let d = |dx: usize, dy: usize| self.drawn[(y + dy) * w + x + dx];
        on_triangles(cut, [d(0, 0), d(1, 0), d(0, 1), d(1, 1)], q - c)
    }

    /// The drawn ground's height at render-space `p`: retail's and the offset.
    #[must_use]
    pub fn drawn_height(&self, p: Vec2) -> Option<f32> {
        Some(self.height_at(p)? + self.drawn_offset(p))
    }

    /// How far a body standing at render-space `at` is drawn above where physics puts it: the
    /// offset averaged over its stance, faded as it stands higher over retail's ground; never
    /// under the drawn ground there, but by the water (whose bed retail sinks bodies into).
    #[must_use]
    pub fn lift(&self, at: Vec3) -> f32 {
        if self.drawn.is_empty() {
            return 0.0;
        }
        let p = at.truncate();
        let Some(retail) = self.height_at(p) else {
            return 0.0;
        };
        let knobs = pyreal_terrain::land::drawn::Knobs::default();
        let keep = crate::drawn::keep(&knobs, at.z - retail);
        if keep <= 0.0 {
            return 0.0;
        }
        let near = pyreal_terrain::land::drawn::body_offset(
            |x, y| self.drawn_offset(Vec2::new(x, y)),
            p.x,
            p.y,
            &knobs,
        );
        let dry = self.water_at(p).is_none_or(|(_, inside)| inside < -3.0);
        let floor = if dry {
            retail + self.drawn_offset(p)
        } else {
            f32::MIN
        };
        pyreal_terrain::land::drawn::shift(
            at.z,
            pyreal_terrain::land::drawn::Drawn {
                offset: near,
                height: floor,
            },
            keep,
        )
    }

    /// The drawn offsets as the cover reads them: one float a vertex, or a lone nought without
    /// Landscape Smoothing.
    #[must_use]
    pub fn drawn_bytes(&self) -> Vec<u8> {
        if self.drawn.is_empty() {
            return vec![0; 4];
        }
        self.drawn.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    /// The water's level at render-space `p` on retail's triangles, and how far inside the water
    /// it lies (bilinear), when the field holds it.
    #[must_use]
    pub fn water_at(&self, p: Vec2) -> Option<(f32, f32)> {
        let q = (p - self.origin) / CELL_SIZE;
        let (cx, cy) = (q.x.floor(), q.y.floor());
        let (x, y) = (
            pyreal_primitives::num::floor_to_i32(cx),
            pyreal_primitives::num::floor_to_i32(cy),
        );
        let f = q - Vec2::new(cx, cy);
        let i00 = self.index(self.first.0 + x, self.first.1 + y)?;
        let i10 = self.index(self.first.0 + x + 1, self.first.1 + y)?;
        let i01 = self.index(self.first.0 + x, self.first.1 + y + 1)?;
        let i11 = self.index(self.first.0 + x + 1, self.first.1 + y + 1)?;
        let l = |i: usize| self.level[i];
        let level = on_triangles(
            self.word[i00] & bits::SW_TO_NE != 0,
            [l(i00), l(i10), l(i01), l(i11)],
            f,
        );
        let s = |i: usize| self.inside[i];
        let inside = (s(i00) * (1.0 - f.x) + s(i10) * f.x) * (1.0 - f.y)
            + (s(i01) * (1.0 - f.x) + s(i11) * f.x) * f.y;
        Some((level, inside))
    }

    /// `p` raised to the water's level where it lies under the water, as a wading body's feet do.
    #[must_use]
    pub fn over_water(&self, p: Vec3) -> Vec3 {
        match self.water_at(p.truncate()) {
            Some((level, inside)) if inside > 0.0 => p.with_z(p.z.max(level)),
            _ => p,
        }
    }
}

/// How a value laid across a cell's two triangles ([`on_triangles`]) rises at `f`, per cell east
/// and north.
#[must_use]
pub fn triangles_slope(sw_to_ne: bool, [h00, h10, h01, h11]: [f32; 4], f: Vec2) -> Vec2 {
    if sw_to_ne {
        if f.x >= f.y {
            Vec2::new(h10 - h00, h11 - h10)
        } else {
            Vec2::new(h11 - h01, h01 - h00)
        }
    } else if f.x + f.y <= 1.0 {
        Vec2::new(h10 - h00, h01 - h00)
    } else {
        Vec2::new(h11 - h01, h11 - h10)
    }
}

/// A value across a cell's two triangles, as retail cuts it: the corners' `[sw, se, nw, ne]` at
/// `f` (0..1 east and north).
#[must_use]
pub fn on_triangles(sw_to_ne: bool, [h00, h10, h01, h11]: [f32; 4], f: Vec2) -> f32 {
    if sw_to_ne {
        if f.x >= f.y {
            h00 + f.x * (h10 - h00) + f.y * (h11 - h10)
        } else {
            h00 + f.y * (h01 - h00) + f.x * (h11 - h01)
        }
    } else if f.x + f.y <= 1.0 {
        h00 + f.x * (h10 - h00) + f.y * (h01 - h00)
    } else {
        h11 + (1.0 - f.x) * (h01 - h11) + (1.0 - f.y) * (h10 - h11)
    }
}
