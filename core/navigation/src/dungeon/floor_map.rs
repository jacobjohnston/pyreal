//! Where a character can stand in a dungeon, and how it gets from one spot to another, ported
//! from RynthAi's `DungeonFloorMap.cs` (2026-12-15).
//!
//! The patrol was laid on the list of cells that share an opening, at the cells' own origins.
//! Neither says what can be walked: an opening can lie over a 6 m shaft, an origin can hang over
//! the floor, several cells can share one origin, a cell can be nothing but air over a pit. This
//! is one answer, from what the client itself collides with (the cells' collision polygons and
//! the objects the cells place): a lattice of spots 0.5 m apart on every floor flat enough to
//! stand on, any number of floors over each other, each with how far the nearest wall, object or
//! drop is. Two spots next to each other are joined when the step between them is one the
//! character takes and their cells touch. Ramps, stairs, bridges and the tunnel under a bridge
//! need no rules of their own: they are floor like any other.
//!
//! RynthAi keeps the lattice landblock-local and answers in world units; here everything is in
//! the landblock's own metres (x east, y north, z up), so its corner `ox, oy` is 0. Read-only once
//! built. The searches use [`NetHeap`] so equal costs come out as .NET's `PriorityQueue` gives
//! them.

use std::cell::RefCell;
use std::collections::BTreeSet;
// ORDER-OK: lookup only, the cells' touches and the closed openings are asked, never walked.
use std::collections::{HashMap, HashSet};

use pyreal_primitives::num::to_i32_f64;
use pyreal_primitives::Vec3;

use super::geometry::edge_key;
use super::order::{NetHeap, NetMap, NetSet};

/// The lattice spacing (`Spacing`).
pub const SPACING: f64 = 0.5;
/// The steepest floor a character stands on (`WalkableNz`, `PhysicsGlobals.FloorZ`).
const WALKABLE_NZ: f64 = 0.664;
/// The highest step taken walking, the human setup's 0.6 m (`StepUp`) ...
const STEP_UP: f64 = 0.62;
/// ... and the same over a diagonal of the lattice, where a 48 degree slope rises 0.80 m
/// (`StepUpDiagonal`).
const STEP_UP_DIAGONAL: f64 = 0.85;
/// The body over the floor it stands on: what is in this band is in its way (`BodyLow`,
/// `BodyHigh`).
const BODY_LOW: f64 = 0.45;
const BODY_HIGH: f64 = 1.80;
/// A spot this near a wall isn't one to stand on; the body's radius is 0.48 m (`BodyRadius`).
pub const BODY_RADIUS: f64 = 0.45;
/// The room a body needs on the way: its radius, and a hair (`BodyFits`).
const BODY_FITS: f64 = 0.50;
/// The clearance of a spot beside a drop: the character stands there, the edge is half a step
/// on (`EdgeClear`).
const EDGE_CLEAR: f64 = 0.35;
/// Walls are measured exactly this far out; farther out, over the lattice (`WallReach`).
const WALL_REACH: f64 = 0.8;
/// The most clearance a spot is given (`MaxClear`).
pub const MAX_CLEAR: f64 = 4.0;
/// How far apart a wall is sampled (`WallSample`).
const WALL_SAMPLE: f64 = 0.2;
/// A dungeon spread over more columns than this has no map (`MaxColumns`).
const MAX_COLUMNS: i64 = 24_000_000;
/// Anything this low is walked over (`LowLip`).
const LOW_LIP: f64 = 0.12;
/// Cells joined by openings within this many steps of each other touch (`TouchSteps`).
const TOUCH_STEPS: usize = 3;
/// Floor with more floor over it, too low to stand under: nowhere to be (`Covered`).
const COVERED: f32 = -1.0;
/// No spot.
const NONE: u32 = u32::MAX;

/// The eight steps of the lattice, the four straight first (`Di`, `Dj`), and each one's way back
/// (`Back`).
const DI: [i64; 8] = [1, -1, 0, 0, 1, 1, -1, -1];
const DJ: [i64; 8] = [0, 0, 1, -1, 1, -1, 1, -1];
const BACK: [usize; 8] = [1, 0, 3, 2, 7, 6, 5, 4];

/// `v` in single precision, as RynthAi keeps a spot's height and clearance.
#[allow(clippy::cast_possible_truncation)] // a height or a distance in a landblock
const fn single(v: f64) -> f32 {
    v as f32
}

/// `n` as a lattice index.
fn idx(n: i64) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

/// A spot's number as stored.
fn stored(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(NONE)
}

#[allow(clippy::cast_precision_loss)] // lattice sizes are far under 2^52
const fn real(n: usize) -> f64 {
    n as f64
}

/// What a walk keeps out of besides walls (`Avoid`): cells (lava, acid), circles (portals, spots
/// it got stuck at), and openings closed for now (a shut door, something in the way that isn't
/// on the map), by [`edge_key`] of the two cells.
#[derive(Debug, Clone, Default)]
pub struct Avoid<'a> {
    pub cells: Option<&'a BTreeSet<u32>>,
    /// `(x, y, z, radius)`, kept out of on their level ([`Avoid::LEVEL_BAND`]).
    pub circles: Vec<(f64, f64, f64, f64)>,
    // ORDER-OK: lookup only.
    pub openings: Option<HashSet<u64>>,
}

impl Avoid<'_> {
    /// A circle keeps a walk out within this much of its height (`LevelBand`).
    pub const LEVEL_BAND: f64 = 3.0;
}

/// One cell's part of the floor walked to: its best spot to stand, the clearest then the middle,
/// and its size in spots (`CellFloor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellFloor {
    pub spot: usize,
    pub size: usize,
}

/// The cells' collision polygons, the triangles of what they place and the openings the floor
/// map is built from, kept until it is first asked for.
#[derive(Debug, Clone, Default)]
pub struct FloorInput {
    /// Every collision polygon of the cells, whatever way it faces, each with its cell.
    pub polys: Vec<(u32, Vec<Vec3>)>,
    /// The triangles of what the cells place, three vertices each, each piece with its cell.
    pub objects: Vec<(u32, Vec<Vec3>)>,
    /// The cells that share an opening, from the dat (no ledge closed).
    pub openings: Vec<(u32, u32)>,
}

/// One collision polygon in doubles, with its unit normal and plane `n.p = d`.
struct Poly {
    cell: u32,
    x: Vec<f64>,
    y: Vec<f64>,
    z: Vec<f64>,
    nx: f64,
    ny: f64,
    nz: f64,
    d: f64,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

impl Poly {
    fn of(cell: u32, v: &[Vec3]) -> Option<Self> {
        let n = v.len();
        let mut p = Self {
            cell,
            x: Vec::with_capacity(n),
            y: Vec::with_capacity(n),
            z: Vec::with_capacity(n),
            nx: 0.0,
            ny: 0.0,
            nz: 0.0,
            d: 0.0,
            min_x: f64::MAX,
            min_y: f64::MAX,
            max_x: f64::MIN,
            max_y: f64::MIN,
        };
        let (mut cx, mut cy, mut cz) = (0.0, 0.0, 0.0);
        for q in v {
            let (x, y, z) = (f64::from(q.x), f64::from(q.y), f64::from(q.z));
            if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                return None;
            }
            p.x.push(x);
            p.y.push(y);
            p.z.push(z);
            cx += x;
            cy += y;
            cz += z;
            p.min_x = p.min_x.min(x);
            p.max_x = p.max_x.max(x);
            p.min_y = p.min_y.min(y);
            p.max_y = p.max_y.max(y);
        }
        let (mut nx, mut ny, mut nz) = (0.0, 0.0, 0.0);
        for i in 0..n {
            let j = (i + 1) % n;
            nx += (p.y[i] - p.y[j]) * (p.z[i] + p.z[j]);
            ny += (p.z[i] - p.z[j]) * (p.x[i] + p.x[j]);
            nz += (p.x[i] - p.x[j]) * (p.y[i] + p.y[j]);
        }
        let len = (nx * nx + ny * ny + nz * nz).sqrt();
        if len < 1e-6 {
            return None;
        }
        p.nx = nx / len;
        p.ny = ny / len;
        p.nz = nz / len;
        let nf = real(n);
        p.d = p.nx * cx / nf + p.ny * cy / nf + p.nz * cz / nf;
        Some(p)
    }

    fn height_at(&self, x: f64, y: f64) -> f64 {
        (self.d - self.nx * x - self.ny * y) / self.nz
    }

    /// The x range of the polygon at `y` (it is convex), `None` when `y` is outside it.
    fn span(&self, y: f64) -> Option<(f64, f64)> {
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        let n = self.x.len();
        for i in 0..n {
            let j = (i + 1) % n;
            let (ya, yb) = (self.y[i], self.y[j]);
            if y < ya.min(yb) || y > ya.max(yb) {
                continue;
            }
            if (yb - ya).abs() < 1e-9 {
                lo = lo.min(self.x[i].min(self.x[j]));
                hi = hi.max(self.x[i].max(self.x[j]));
                continue;
            }
            let x = self.x[i] + (self.x[j] - self.x[i]) * (y - ya) / (yb - ya);
            lo = lo.min(x);
            hi = hi.max(x);
        }
        (lo <= hi).then_some((lo, hi))
    }
}

/// A search's own numbers for every spot, kept between searches: a lap is some hundred of them
/// (`Search`).
#[derive(Default)]
struct Search {
    g: Vec<f32>,
    from: Vec<u32>,
    round: Vec<u32>,
    now: u32,
}

thread_local! {
    static SEARCH: RefCell<Search> = RefCell::new(Search::default());
}

/// The floor map of a dungeon landblock (`DungeonFloorMap`).
pub struct FloorMap {
    x0: f64,
    y0: f64,
    nx: usize,
    ny: usize,
    /// Column to its first spot.
    head: Vec<u32>,
    next: Vec<u32>,
    col: Vec<u32>,
    z: Vec<f32>,
    clear: Vec<f32>,
    cell: Vec<u32>,
    // ORDER-OK: lookup only.
    touch: HashMap<u32, HashSet<u32>>,
    // ORDER-OK: lookup only.
    near: HashMap<u32, HashSet<u32>>,
}

impl std::fmt::Debug for FloorMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FloorMap")
            .field("spots", &self.count())
            .field("columns", &(self.nx, self.ny))
            .finish_non_exhaustive()
    }
}

impl FloorMap {
    // ── Building ────────────────────────────────────────────────────────────

    /// The floor map of a landblock (`Build`): `cell_polys` the cells' collision polygons (any
    /// facing), `objects` the triangles of what the cells place (three vertices each),
    /// `openings` the cells that share an opening. `None` when there is no floor or the dungeon
    /// is too spread out for it.
    #[must_use]
    pub fn build<'a>(
        cell_polys: impl IntoIterator<Item = (u32, &'a [Vec3])>,
        objects: impl IntoIterator<Item = (u32, &'a [Vec3])>,
        openings: impl IntoIterator<Item = (u32, u32)>,
    ) -> Option<Self> {
        let mut polys = Vec::new();
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        let mut add = |cell: u32, v: &[Vec3]| {
            if let Some(p) = Poly::of(cell, v) {
                min_x = min_x.min(p.min_x);
                max_x = max_x.max(p.max_x);
                min_y = min_y.min(p.min_y);
                max_y = max_y.max(p.max_y);
                polys.push(p);
            }
        };
        for (cell, v) in cell_polys {
            if v.len() >= 3 {
                add(cell, v);
            }
        }
        for (cell, t) in objects {
            for tri in t.as_chunks::<3>().0 {
                add(cell, tri);
            }
        }
        if polys.is_empty() {
            return None;
        }

        // Columns halfway between the half metres: the cells' walls and seams are on whole ones.
        let x0 = min_x.floor() - 1.0 + SPACING / 2.0;
        let y0 = min_y.floor() - 1.0 + SPACING / 2.0;
        let nx = pyreal_primitives::num::to_i64_f64((max_x - x0) / SPACING) + 3;
        let ny = pyreal_primitives::num::to_i64_f64((max_y - y0) / SPACING) + 3;
        if nx <= 0 || ny <= 0 || nx.saturating_mul(ny) > MAX_COLUMNS {
            return None;
        }
        let (nx, ny) = (idx(nx), idx(ny));
        let mut m = Self {
            x0,
            y0,
            nx,
            ny,
            head: vec![NONE; nx * ny],
            next: Vec::with_capacity(4096),
            col: Vec::with_capacity(4096),
            z: Vec::with_capacity(4096),
            clear: Vec::with_capacity(4096),
            cell: Vec::with_capacity(4096),
            touch: HashMap::new(),
            near: HashMap::new(),
        };
        for (a, b) in openings {
            m.touch.entry(a).or_default().insert(b);
            m.touch.entry(b).or_default().insert(a);
        }
        m.find_near();

        for p in polys.iter().filter(|p| p.nz >= WALKABLE_NZ) {
            m.add_floor(p);
        }
        if m.count() == 0 {
            return None;
        }
        m.clear.fill(single(MAX_CLEAR));
        m.drop_covered();
        for p in polys.iter().filter(|p| p.nz < WALKABLE_NZ) {
            m.add_wall(p);
        }
        m.spread_clearance();
        Some(m)
    }

    /// How many spots the map has (`Count`).
    #[must_use]
    pub fn count(&self) -> usize {
        self.z.len()
    }

    fn cx(&self, x: f64) -> i64 {
        i64::from(to_i32_f64(((x - self.x0) / SPACING + 0.5).floor()))
    }

    fn cy(&self, y: f64) -> i64 {
        i64::from(to_i32_f64(((y - self.y0) / SPACING + 0.5).floor()))
    }

    fn px(&self, col: u32) -> f64 {
        self.x0 + real(col as usize % self.nx) * SPACING
    }

    fn py(&self, col: u32) -> f64 {
        self.y0 + real(col as usize / self.nx) * SPACING
    }

    /// The rows from `lo` to `hi`, inside the lattice.
    fn rows(&self, lo: i64, hi: i64) -> std::ops::RangeInclusive<i64> {
        lo.max(0)..=hi.min(i64::try_from(self.ny).unwrap_or(i64::MAX) - 1)
    }

    /// The columns from `lo` to `hi`, inside the lattice.
    fn cols(&self, lo: i64, hi: i64) -> std::ops::RangeInclusive<i64> {
        lo.max(0)..=hi.min(i64::try_from(self.nx).unwrap_or(i64::MAX) - 1)
    }

    /// The spots of column `(i, j)`, the last added first.
    fn column(&self, i: i64, j: i64) -> Chain<'_> {
        Chain {
            next: &self.next,
            at: self.head[idx(j) * self.nx + idx(i)],
        }
    }

    fn add_floor(&mut self, p: &Poly) {
        const EPS: f64 = 2e-3;
        let nx = i64::try_from(self.nx).unwrap_or(i64::MAX);
        for j in self.rows(self.cy(p.min_y), self.cy(p.max_y)) {
            #[allow(clippy::cast_precision_loss)]
            let y = self.y0 + j as f64 * SPACING;
            let Some((lo, hi)) = p.span(y) else {
                continue;
            };
            let mut i = i64::from(to_i32_f64(((lo - EPS - self.x0) / SPACING).ceil())).max(0);
            while i < nx {
                #[allow(clippy::cast_precision_loss)]
                let x = self.x0 + i as f64 * SPACING;
                if x > hi + EPS {
                    break;
                }
                self.add_spot(idx(j) * self.nx + idx(i), p.height_at(x, y), p.cell);
                i += 1;
            }
        }
    }

    fn add_spot(&mut self, col: usize, z: f64, cell: u32) {
        let mut k = self.head[col];
        while k != NONE {
            let ku = k as usize;
            if self.cell[ku] == cell && (f64::from(self.z[ku]) - z).abs() < 0.1 {
                if z > f64::from(self.z[ku]) {
                    self.z[ku] = single(z);
                }
                return;
            }
            k = self.next[ku];
        }
        let n = self.count();
        self.z.push(single(z));
        self.cell.push(cell);
        self.col.push(stored(col));
        self.next.push(self.head[col]);
        self.clear.push(0.0);
        self.head[col] = stored(n);
    }

    fn drop_covered(&mut self) {
        for col in 0..self.head.len() {
            let mut k = self.head[col];
            while k != NONE {
                let ku = k as usize;
                let mut n = self.head[col];
                while n != NONE {
                    let nu = n as usize;
                    let dz = f64::from(self.z[nu] - self.z[ku]);
                    if dz > 0.1 && dz < BODY_HIGH && self.touches(self.cell[ku], self.cell[nu]) {
                        self.clear[ku] = COVERED;
                        break;
                    }
                    n = self.next[nu];
                }
                k = self.next[ku];
            }
        }
    }

    /// A wall, a ceiling, a slope too steep to stand on: spots whose body band it reaches get
    /// their distance to it. Only the cells it belongs to or touches: the game tests a body
    /// against the cells it is in (`AddWall`).
    fn add_wall(&mut self, p: &Poly) {
        let h = (p.nx * p.nx + p.ny * p.ny).sqrt();
        let n = p.x.len();
        if h > 0.97 {
            // Upright: along its foot, with its height range there.
            let (ux, uy) = (-p.ny / h, p.nx / h);
            let (bx, by) = (p.x[0], p.y[0]);
            let s: Vec<f64> = (0..n)
                .map(|i| (p.x[i] - bx) * ux + (p.y[i] - by) * uy)
                .collect();
            let s_lo = s.iter().copied().fold(f64::MAX, f64::min);
            let s_hi = s.iter().copied().fold(f64::MIN, f64::max);
            let steps = to_i32_f64(((s_hi - s_lo) / WALL_SAMPLE).ceil()).max(1);
            for k in 0..=steps {
                let at = s_lo + (s_hi - s_lo) * f64::from(k) / f64::from(steps);
                let (mut lo, mut hi) = (f64::MAX, f64::MIN);
                for i in 0..n {
                    let j = (i + 1) % n;
                    let (a, b) = (s[i], s[j]);
                    if at < a.min(b) - 1e-6 || at > a.max(b) + 1e-6 {
                        continue;
                    }
                    if (b - a).abs() < 1e-9 {
                        lo = lo.min(p.z[i].min(p.z[j]));
                        hi = hi.max(p.z[i].max(p.z[j]));
                        continue;
                    }
                    let z = p.z[i] + (p.z[j] - p.z[i]) * (at - a) / (b - a);
                    lo = lo.min(z);
                    hi = hi.max(z);
                }
                if lo <= hi {
                    self.near_solid(bx + ux * at, by + uy * at, lo, hi, p.cell);
                }
            }
            return;
        }
        // Leaning: the spots under (or in) it, and its edges.
        if p.nz.abs() > 0.05 {
            let nx = i64::try_from(self.nx).unwrap_or(i64::MAX);
            for j in self.rows(self.cy(p.min_y), self.cy(p.max_y)) {
                #[allow(clippy::cast_precision_loss)]
                let y = self.y0 + j as f64 * SPACING;
                let Some((lo, hi)) = p.span(y) else {
                    continue;
                };
                let mut i = i64::from(to_i32_f64(((lo - self.x0) / SPACING).ceil())).max(0);
                while i < nx {
                    #[allow(clippy::cast_precision_loss)]
                    let x = self.x0 + i as f64 * SPACING;
                    if x > hi {
                        break;
                    }
                    let z = p.height_at(x, y);
                    // How far on, level, the leaning face is met: the body is stopped beside
                    // it, not only under it.
                    let mut k = self.head[idx(j) * self.nx + idx(i)];
                    while k != NONE {
                        let ku = k as usize;
                        k = self.next[ku];
                        if !self.touches(self.cell[ku], p.cell) {
                            continue;
                        }
                        let over = z - f64::from(self.z[ku]);
                        let slope = h / p.nz.abs().max(0.05); // rise a metre on
                        let gap = if over < BODY_LOW {
                            (BODY_LOW - over) / slope
                        } else if over > BODY_HIGH {
                            (over - BODY_HIGH) / slope
                        } else {
                            0.0
                        };
                        if gap < WALL_REACH && f64::from(self.clear[ku]) > gap {
                            self.clear[ku] = single(gap);
                        }
                    }
                    i += 1;
                }
            }
        }
        for i in 0..n {
            let j = (i + 1) % n;
            let (dx, dy, dz) = (p.x[j] - p.x[i], p.y[j] - p.y[i], p.z[j] - p.z[i]);
            let len = (dx * dx + dy * dy + dz * dz).sqrt();
            let steps = to_i32_f64((len / WALL_SAMPLE).ceil()).max(1);
            for k in 0..=steps {
                let t = f64::from(k) / f64::from(steps);
                let z = p.z[i] + dz * t;
                self.near_solid(p.x[i] + dx * t, p.y[i] + dy * t, z, z, p.cell);
            }
        }
    }

    /// Something solid from height `lo` to `hi` at `(x, y)` (`Near`).
    fn near_solid(&mut self, x: f64, y: f64, lo: f64, hi: f64, cell: u32) {
        for j in self.rows(self.cy(y - WALL_REACH), self.cy(y + WALL_REACH)) {
            for i in self.cols(self.cx(x - WALL_REACH), self.cx(x + WALL_REACH)) {
                let mut k = self.head[idx(j) * self.nx + idx(i)];
                if k == NONE {
                    continue;
                }
                #[allow(clippy::cast_precision_loss)]
                let (dx, dy) = (
                    self.x0 + i as f64 * SPACING - x,
                    self.y0 + j as f64 * SPACING - y,
                );
                let d = (dx * dx + dy * dy).sqrt();
                if d >= WALL_REACH {
                    continue;
                }
                while k != NONE {
                    let ku = k as usize;
                    k = self.next[ku];
                    let zk = f64::from(self.z[ku]);
                    if d >= f64::from(self.clear[ku])
                        || lo >= zk + BODY_HIGH
                        || hi <= zk + LOW_LIP
                        || !self.touches(self.cell[ku], cell)
                    {
                        continue;
                    }
                    if hi > zk + BODY_LOW {
                        self.clear[ku] = single(d);
                        continue;
                    }
                    // Lower than the body, no floor on its top to step onto (a root, a sharp
                    // edge): it can stop a walk and may not, so the spot stays, as one to go
                    // round where there is room.
                    if f64::from(self.clear[ku]) > BODY_RADIUS + 0.01 && !self.floor_at(x, y, hi) {
                        self.clear[ku] = single(d.max(BODY_RADIUS + 0.01));
                    }
                }
            }
        }
    }

    /// Floor at height `z` by `(x, y)`: the tread over a stair's riser (`FloorAt`).
    fn floor_at(&self, x: f64, y: f64, z: f64) -> bool {
        for j in self.rows(self.cy(y - 0.4), self.cy(y + 0.4)) {
            for i in self.cols(self.cx(x - 0.4), self.cx(x + 0.4)) {
                if self
                    .column(i, j)
                    .any(|k| (f64::from(self.z[k]) - z).abs() <= 0.15)
                {
                    return true;
                }
            }
        }
        false
    }

    /// Cells near enough to share floor or have a wall in each other's way: joined by openings
    /// within [`TOUCH_STEPS`] of each other. A hall's floor belongs to the cells under it, so
    /// from one to the next goes down, over and up again through the air above (`Touches`).
    fn touches(&self, a: u32, b: u32) -> bool {
        a == b || self.near.get(&a).is_some_and(|n| n.contains(&b))
    }

    fn find_near(&mut self) {
        // ORDER-OK: lookup only.
        let mut all: HashMap<u32, HashSet<u32>> = HashMap::with_capacity(self.touch.len());
        for &c in self.touch.keys() {
            // ORDER-OK: lookup only.
            let mut near: HashSet<u32> = HashSet::from([c]);
            let mut edge = vec![c];
            for _ in 0..TOUCH_STEPS {
                let mut next = Vec::new();
                for e in &edge {
                    for &n in self.touch.get(e).into_iter().flatten() {
                        if near.insert(n) {
                            next.push(n);
                        }
                    }
                }
                edge = next;
            }
            all.insert(c, near);
        }
        self.near = all;
    }

    /// The spot next to `k` in direction `d` (0-3 straight, 4-7 diagonal) that is one step
    /// away (`Beside`).
    fn beside(&self, k: usize, d: usize) -> Option<usize> {
        let col = self.col[k] as usize;
        let i = i64::try_from(col % self.nx).unwrap_or(0) + DI[d];
        let j = i64::try_from(col / self.nx).unwrap_or(0) + DJ[d];
        if i < 0 || j < 0 || idx(i) >= self.nx || idx(j) >= self.ny {
            return None;
        }
        let lim = if d < 4 { STEP_UP } else { STEP_UP_DIAGONAL };
        let mut best = f64::MAX;
        let mut at = None;
        for n in self.column(i, j) {
            let mut dz = f64::from((self.z[n] - self.z[k]).abs());
            if dz > lim || self.clear[n] < 0.0 || !self.touches(self.cell[k], self.cell[n]) {
                continue;
            }
            if self.cell[n] != self.cell[k] {
                dz += 0.05; // two cells' floors at one height: each goes on in its own
            }
            if dz < best {
                best = dz;
                at = Some(n);
            }
        }
        at
    }

    /// A spot a body stands on (`Open`).
    fn open(&self, k: usize) -> bool {
        #[allow(clippy::float_cmp)] // the exact value given to a spot beside a drop
        let edge = self.clear[k] == single(EDGE_CLEAR);
        f64::from(self.clear[k]) >= BODY_RADIUS || edge
    }

    /// From the walls (exact up to [`WALL_REACH`]) and the drops outwards over the lattice
    /// (`SpreadClearance`).
    fn spread_clearance(&mut self) {
        let mut queue: NetHeap<usize> = NetHeap::new();
        for k in 0..self.count() {
            if self.clear[k] < 0.0 {
                continue;
            }
            if f64::from(self.clear[k]) >= WALL_REACH {
                self.clear[k] = single(MAX_CLEAR);
                if (0..4).any(|d| self.beside(k, d).is_none()) {
                    self.clear[k] = single(EDGE_CLEAR);
                }
            }
            if f64::from(self.clear[k]) < MAX_CLEAR {
                queue.enqueue(k, f64::from(self.clear[k]));
            }
        }
        while let Some((k, c)) = queue.dequeue() {
            if c > f64::from(self.clear[k]) {
                continue;
            }
            let c = single(c);
            for d in 0..8 {
                let Some(n) = self.beside(k, d) else {
                    continue;
                };
                let step = if d < 4 {
                    single(SPACING)
                } else {
                    single(SPACING * std::f64::consts::SQRT_2)
                };
                let nc = c + step;
                if nc >= self.clear[n] {
                    continue;
                }
                self.clear[n] = nc;
                queue.enqueue(n, f64::from(nc));
            }
        }
    }

    // ── What a walk must keep out of ────────────────────────────────────────

    fn kept(&self, v: Option<&Avoid<'_>>, k: usize) -> bool {
        let Some(v) = v else {
            return false;
        };
        if v.cells.is_some_and(|c| c.contains(&self.cell[k])) {
            return true;
        }
        if v.circles.is_empty() {
            return false;
        }
        let (x, y) = (self.px(self.col[k]), self.py(self.col[k]));
        let z = f64::from(self.z[k]);
        v.circles.iter().any(|&(cx, cy, cz, r)| {
            (z - cz).abs() <= Avoid::LEVEL_BAND && (x - cx) * (x - cx) + (y - cy) * (y - cy) < r * r
        })
    }

    fn passes(&self, v: Option<&Avoid<'_>>, a: usize, b: usize) -> bool {
        let Some(open) = v.and_then(|v| v.openings.as_ref()) else {
            return true;
        };
        self.cell[a] == self.cell[b] || !open.contains(&edge_key(self.cell[a], self.cell[b]))
    }

    // ── Asking it ───────────────────────────────────────────────────────────

    /// The cell a spot is on (`CellOf`).
    #[must_use]
    pub fn cell_of(&self, spot: usize) -> u32 {
        self.cell[spot]
    }

    /// How far a spot is from the nearest wall or drop, up to [`MAX_CLEAR`], negative for one
    /// covered over (`ClearOf`).
    #[must_use]
    pub fn clear_of(&self, spot: usize) -> f64 {
        f64::from(self.clear[spot])
    }

    /// Where a spot is (`At`).
    #[must_use]
    pub fn at(&self, spot: usize) -> (f64, f64, f64) {
        (
            self.px(self.col[spot]),
            self.py(self.col[spot]),
            f64::from(self.z[spot]),
        )
    }

    /// The spot a character at `(x, y, z)` stands on: the nearest one it fits on within `reach`
    /// and `band` of its height, its own level first (`Stand`).
    #[must_use]
    pub fn stand(&self, x: f64, y: f64, z: f64, reach: f64, band: f64) -> Option<usize> {
        let mut best = f64::MAX;
        let mut at = None;
        for j in self.rows(self.cy(y - reach), self.cy(y + reach)) {
            for i in self.cols(self.cx(x - reach), self.cx(x + reach)) {
                for k in self.column(i, j) {
                    let dz = (f64::from(self.z[k]) - z).abs();
                    if dz > band || !self.open(k) {
                        continue;
                    }
                    #[allow(clippy::cast_precision_loss)]
                    let (dx, dy) = (
                        self.x0 + i as f64 * SPACING - x,
                        self.y0 + j as f64 * SPACING - y,
                    );
                    let d = (dx * dx + dy * dy).sqrt() + dz;
                    if d < best {
                        best = d;
                        at = Some(k);
                    }
                }
            }
        }
        at
    }

    /// Every spot a character can walk to from `start` (`Reach`).
    #[must_use]
    pub fn reach(&self, start: usize, avoid: Option<&Avoid<'_>>) -> Vec<bool> {
        let mut seen = vec![false; self.count()];
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(k) = stack.pop() {
            for d in 0..8 {
                let Some(n) = self.walk(k, d) else {
                    continue;
                };
                if seen[n] || self.kept(avoid, n) || !self.passes(avoid, k, n) {
                    continue;
                }
                seen[n] = true;
                stack.push(n);
            }
        }
        seen
    }

    /// One step of a walk: the spot beside `k`, when a body gets there and back, a diagonal
    /// only between two open sides. A step that only goes one way (off something onto what is
    /// under it) is no part of a walk: the lap has to come back (`Walk`).
    fn walk(&self, k: usize, d: usize) -> Option<usize> {
        let n = self.half(k, d)?;
        (self.half(n, BACK[d]) == Some(k)).then_some(n)
    }

    fn half(&self, k: usize, d: usize) -> Option<usize> {
        let n = self.beside(k, d).filter(|&n| self.open(n))?;
        if d < 4 {
            return Some(n);
        }
        let a = self.beside(k, if DI[d] > 0 { 0 } else { 1 });
        let b = self.beside(k, if DJ[d] > 0 { 2 } else { 3 });
        match (a, b) {
            (Some(a), Some(b)) if self.open(a) && self.open(b) => Some(n),
            _ => None,
        }
    }

    /// The cells with floor in `reached`, each with its best spot to stand, and which of them
    /// join: the walk from one to the next stays on the floor (`CellsOf`). Both in the order
    /// RynthAi's dictionaries walk them, the order the cells' spots were first reached.
    #[must_use]
    pub fn cells_of(
        &self,
        reached: &[bool],
        avoid: Option<&Avoid<'_>>,
    ) -> (NetMap<u32, CellFloor>, NetMap<u32, NetSet<u32>>) {
        let mut sum: NetMap<u32, (f64, f64, usize)> = NetMap::new();
        let mut joins: NetMap<u32, NetSet<u32>> = NetMap::new();
        for k in 0..self.count() {
            if !reached[k] {
                continue;
            }
            let c = self.cell[k];
            let (x, y) = (self.px(self.col[k]), self.py(self.col[k]));
            let s = sum.get_or_insert_with(c, || (0.0, 0.0, 0));
            *s = (s.0 + x, s.1 + y, s.2 + 1);
            // As Reach walks: some cells are only entered at a slant.
            for d in 0..8 {
                let Some(n) = self.walk(k, d) else {
                    continue;
                };
                if !reached[n] || self.cell[n] == c || !self.passes(avoid, k, n) {
                    continue;
                }
                joins
                    .get_or_insert_with(c, NetSet::new)
                    .insert(self.cell[n]);
            }
        }
        let mut best: NetMap<u32, (usize, f64)> = NetMap::new();
        for (k, &on) in reached.iter().enumerate().take(self.count()) {
            if !on {
                continue;
            }
            let c = self.cell[k];
            let Some(&(sx, sy, n)) = sum.get(&c) else {
                continue;
            };
            let (dx, dy) = (
                self.px(self.col[k]) - sx / real(n),
                self.py(self.col[k]) - sy / real(n),
            );
            let score = f64::from(self.clear[k]).min(2.5) * 2.0 - (dx * dx + dy * dy).sqrt();
            if best.get(&c).is_none_or(|b| score > b.1) {
                best.insert(c, (k, score));
            }
        }
        let mut cells = NetMap::new();
        for (c, &(k, _)) in best.iter() {
            let size = sum.get(&c).map_or(0, |s| s.2);
            cells.insert(c, CellFloor { spot: k, size });
        }
        (cells, joins)
    }

    /// The straight walk from `(x0, y0, z0)` to `(x1, y1)`, followed over the floor spot by spot,
    /// every step one the character takes, `clear` from walls and drops all the way (the first
    /// and last half metre only where a body fits) (`StraightWalk`). The floor it ends on, which
    /// is how a point on a bridge overhead or in a tunnel underneath is told from one walked to;
    /// `None` when it leaves the floor or meets something.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn straight_walk(
        &self,
        x0: f64,
        y0: f64,
        z0: f64,
        x1: f64,
        y1: f64,
        clear: f64,
        avoid: Option<&Avoid<'_>>,
    ) -> Option<f64> {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len = (dx * dx + dy * dy).sqrt();
        let mut at = self.spot_at(x0, y0, z0, 1.5)?;
        let steps = to_i32_f64((len / (SPACING / 2.0)).ceil()).max(1);
        let mut before = self.room_at(x0, y0, z0);
        for s in 1..=steps {
            let t = f64::from(s) / f64::from(steps);
            let along = len * t;
            let (x, y) = (x0 + dx * t, y0 + dy * t);
            let n = self.spot_at(x, y, f64::from(self.z[at]), STEP_UP_DIAGONAL)?;
            if self.kept(avoid, n) {
                return None;
            }
            if n != at && (!self.touches(self.cell[at], self.cell[n]) || !self.passes(avoid, at, n))
            {
                return None;
            }
            let end = along < 0.5 || len - along < 0.5;
            // A body fits all the way, not only the room asked for.
            let stops = if end {
                !self.open(n) && !(s < 3 && self.clear[n] >= self.clear[at])
            } else {
                f64::from(self.clear[n]) < clear || !self.open(n)
            };
            if stops {
                return None;
            }
            // Between the spots too: a wall's corner standing out between two of them. From
            // beside one it may be walked away.
            let room = self.room_at(x, y, f64::from(self.z[n]));
            #[allow(clippy::float_cmp)] // the exact value given to a spot beside a drop
            let edge = self.clear[n] == single(EDGE_CLEAR);
            if room < BODY_FITS && !edge && !(along < 0.5 && room > before) {
                return None;
            }
            before = room;
            at = n;
        }
        Some(f64::from(self.z[at]))
    }

    /// Where a character too near a wall for the straight walk to `(x1, y1)` steps to first:
    /// walked straight to from `(x, y, z)`, the walk on from it clear, with room to miss it by
    /// half a metre where there is such a spot, the shortest way round. `None` within 2 m
    /// (`StepAside`).
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn step_aside(
        &self,
        x: f64,
        y: f64,
        z: f64,
        x1: f64,
        y1: f64,
        avoid: Option<&Avoid<'_>>,
    ) -> Option<usize> {
        const REACH: f64 = 2.0;
        const ROOMY: f64 = 0.95;
        let mut best = None;
        let mut least = f64::MAX;
        for j in self.cy(y - REACH)..=self.cy(y + REACH) {
            for i in self.cx(x - REACH)..=self.cx(x + REACH) {
                #[allow(clippy::cast_precision_loss)]
                let (sx, sy) = (self.x0 + i as f64 * SPACING, self.y0 + j as f64 * SPACING);
                let Some(k) = self.spot_at(sx, sy, z, 1.0).filter(|&k| self.open(k)) else {
                    continue;
                };
                let a = ((sx - x) * (sx - x) + (sy - y) * (sy - y)).sqrt();
                let cost = a
                    + ((x1 - sx) * (x1 - sx) + (y1 - sy) * (y1 - sy)).sqrt()
                    + 3.0 * (ROOMY - f64::from(self.clear[k])).max(0.0);
                if a > REACH || cost >= least {
                    continue;
                }
                if self.straight_walk(x, y, z, sx, sy, 0.0, avoid).is_none()
                    || self
                        .straight_walk(sx, sy, f64::from(self.z[k]), x1, y1, 0.0, avoid)
                        .is_none()
                {
                    continue;
                }
                least = cost;
                best = Some(k);
            }
        }
        best
    }

    /// The room at `(x, y)` itself, from the four spots round it; a spot in a wall has none
    /// (`RoomAt`).
    fn room_at(&self, x: f64, y: f64, z: f64) -> f64 {
        let mut fx = (x - self.x0) / SPACING;
        let mut fy = (y - self.y0) / SPACING;
        let (i, j) = (fx.floor(), fy.floor());
        fx -= i;
        fy -= j;
        let room = |di: f64, dj: f64| {
            self.spot_at(
                self.x0 + (i + di) * SPACING,
                self.y0 + (j + dj) * SPACING,
                z,
                STEP_UP_DIAGONAL,
            )
            .map_or(0.0, |k| f64::from(self.clear[k]))
        };
        (room(0.0, 0.0) * (1.0 - fx) + room(1.0, 0.0) * fx) * (1.0 - fy)
            + (room(0.0, 1.0) * (1.0 - fx) + room(1.0, 1.0) * fx) * fy
    }

    /// The spot of `(x, y)`'s column nearest in height to `z`, stood on or not (`SpotNear`).
    #[must_use]
    pub fn spot_near(&self, x: f64, y: f64, z: f64) -> Option<usize> {
        self.spot_at(x, y, z, f64::MAX)
    }

    /// The spot under `(x, y)`: its column's, nearest in height to `z` within `band`, none
    /// covered over (`SpotAt`).
    fn spot_at(&self, x: f64, y: f64, z: f64, band: f64) -> Option<usize> {
        let (i, j) = (self.cx(x), self.cy(y));
        if i < 0 || j < 0 || idx(i) >= self.nx || idx(j) >= self.ny {
            return None;
        }
        let mut best = band;
        let mut at = None;
        for k in self.column(i, j) {
            let dz = (f64::from(self.z[k]) - z).abs();
            if dz <= best && self.clear[k] >= 0.0 {
                best = dz;
                at = Some(k);
            }
        }
        at
    }

    /// The walk from spot `from` to spot `to`, spot by spot: the shortest, but keeping `want`
    /// metres from walls and drops where there is room. Nearer costs more, so a corridor is
    /// walked down its middle and a corner is taken wide. `None` when there is none (`Path`).
    #[must_use]
    pub fn path(
        &self,
        from: usize,
        to: usize,
        want: f64,
        avoid: Option<&Avoid<'_>>,
    ) -> Option<Vec<usize>> {
        SEARCH.with(|s| {
            let mut s = s.borrow_mut();
            let s = &mut *s;
            let count = self.count();
            if s.g.len() < count || s.now == u32::MAX {
                s.g = vec![0.0; count];
                s.from = vec![NONE; count];
                s.round = vec![0; count];
                s.now = 0;
            }
            s.now += 1;
            let now = s.now;
            let (tx, ty) = (self.px(self.col[to]), self.py(self.col[to]));
            let h = |k: usize| -> f32 {
                let (dx, dy) = (self.px(self.col[k]) - tx, self.py(self.col[k]) - ty);
                single((dx * dx + dy * dy).sqrt())
            };
            let mut open: NetHeap<usize> = NetHeap::new();
            s.g[from] = 0.0;
            s.from[from] = NONE;
            s.round[from] = now;
            open.enqueue(from, f64::from(h(from)));
            while let Some((k, f)) = open.dequeue() {
                if k == to {
                    let mut path = Vec::new();
                    let mut at = stored(to);
                    while at != NONE {
                        path.push(at as usize);
                        at = s.from[at as usize];
                    }
                    path.reverse();
                    return Some(path);
                }
                if single(f) > s.g[k] + h(k) + 1e-3 {
                    continue;
                }
                for d in 0..8 {
                    let Some(n) = self.walk(k, d) else {
                        continue;
                    };
                    if (n != to && self.kept(avoid, n)) || !self.passes(avoid, k, n) {
                        continue;
                    }
                    let step = if d < 4 {
                        SPACING
                    } else {
                        SPACING * std::f64::consts::SQRT_2
                    };
                    let short = (want - f64::from(self.clear[n])).max(0.0) / want.max(0.1);
                    let g = s.g[k]
                        + single(
                            step * (1.0 + 4.0 * short)
                                + f64::from((self.z[n] - self.z[k]).abs()) * 0.25,
                        );
                    if s.round[n] == now && g >= s.g[n] {
                        continue;
                    }
                    s.round[n] = now;
                    s.g[n] = g;
                    s.from[n] = stored(k);
                    open.enqueue(n, f64::from(g + h(n)));
                }
            }
            None
        })
    }

    /// `path` pulled straight: the fewest spots whose straight walks stay on the floor and keep
    /// `want` from walls and drops, or as much as the path itself had there. First and last
    /// included (`Pull`).
    #[must_use]
    pub fn pull(&self, path: &[usize], want: f64, avoid: Option<&Avoid<'_>>) -> Vec<usize> {
        let Some(&first) = path.first() else {
            return Vec::new();
        };
        let mut kept = vec![first];
        let mut at = 0;
        while at + 1 < path.len() {
            let mut best = at + 1;
            let mut least = want;
            // As far on as the walk stays straight; a little past a miss too (a corner's spots
            // come and go with the lattice).
            let mut misses = 0;
            let mut j = at + 1;
            while j < path.len() && misses < 24 {
                least = least.min(BODY_RADIUS.max(f64::from(self.clear[path[j]])));
                let a = self.at(path[at]);
                let b = self.at(path[j]);
                let room = want.min(least) - 0.1;
                let room = if room < BODY_RADIUS { EDGE_CLEAR } else { room };
                let ok = self
                    .straight_walk(a.0, a.1, a.2, b.0, b.1, room, avoid)
                    .is_some_and(|z| (z - b.2).abs() < 0.1);
                if ok {
                    best = j;
                    misses = 0;
                } else {
                    misses += 1;
                }
                j += 1;
            }
            kept.push(path[best]);
            at = best;
        }
        kept
    }
}

/// The spots of one column, the last added first.
struct Chain<'a> {
    next: &'a [u32],
    at: u32,
}

impl Iterator for Chain<'_> {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        if self.at == NONE {
            return None;
        }
        let k = self.at as usize;
        self.at = self.next[k];
        Some(k)
    }
}

#[cfg(test)]
#[path = "floor_map_tests.rs"]
pub(crate) mod tests;
