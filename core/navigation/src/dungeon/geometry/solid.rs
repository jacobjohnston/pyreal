//! The space a placed object fills, column by column, ported from RynthAi's `PlacedSolid.cs`. The
//! ground under the object is cut into 0.1 m squares, each with the height ranges where something
//! of it is. They come from a cross-section every 0.1 m up the object, a closed one filled and an
//! open one (a plane, a web's strands) drawn as its line only, and from every sloped or flat
//! triangle at its own height over each square it covers. A model is made once per setup and kept
//! by the map that made it, and a later copy that is the same solid turned about the vertical and
//! moved shares it. RynthAi keeps one cache for the whole session, so which copy a model is made
//! from depends on the dungeons walked before; here each map starts with none.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use pyreal_primitives::num::math::{atan2, cos, sin};
use pyreal_primitives::num::{to_i32_f64, to_i64_f64};
use pyreal_primitives::Vec3;

use super::WALKABLE_NZ;

/// Column size and cross-section spacing in metres (`Res`).
pub const RES: f64 = 0.1;
/// More columns than this (50 by 50 m) get coarser columns (`MaxColumns`).
const MAX_COLUMNS: f64 = 250_000.0;
/// More sections than this get coarser sections (`MaxLevels`).
const MAX_LEVELS: f64 = 1200.0;
/// A copy is the same model when every vertex is this near the model's once turned and moved
/// (`MatchTolerance`).
const MATCH_TOLERANCE: f64 = 0.02;
/// A walkable face is exposed when nothing of the object is between these heights over it
/// (`ExposedFrom`, `ExposedTo`).
const EXPOSED_FROM: f64 = 0.15;
const EXPOSED_TO: f64 = 0.6;
/// Cross-section ends this near are one point, a T-joint's rounding (`NodeSnap`).
const NODE_SNAP: f64 = 1e-3;
/// Past this many bytes of models the cache starts again (`CacheBytesMax`).
pub(crate) const CACHE_BYTES_MAX: i64 = 64 << 20;
/// At most this many bands are remembered per model.
const BANDS_KEPT: usize = 32;

/// The raster of a model: its corner, column size and size in columns.
#[derive(Debug, Clone, Copy)]
struct Raster {
    u0: f64,
    v0: f64,
    step: f64,
    nu: i32,
    nv: i32,
}

/// One object's solid model, in its own frame: metres from its first vertex, turned by
/// [`yaw`](Self::yaw) (`PlacedSolid`).
#[derive(Debug)]
pub struct PlacedSolid {
    /// The frame's turn from east for the copy it was made from, in radians.
    pub yaw: f64,
    /// Column size, [`RES`] unless the object is huge.
    pub step: f64,
    /// The raster's corner in the model frame.
    pub u0: f64,
    pub v0: f64,
    /// The raster's size in columns, with one empty column round.
    pub nu: i32,
    pub nv: i32,
    /// Its lowest and highest point, as height over the first vertex.
    pub min_w: f64,
    pub max_w: f64,
    /// A walkable face at its top (a bench's seat, a dais), for the step-over class.
    pub walkable_top: bool,
    start: Vec<usize>,
    ranges: Vec<f32>,
    refv: Vec<f32>,
    far: usize,
    walk_faces: Vec<usize>,
    walk_area: Vec<f32>,
    // ORDER-OK: lookup only.
    bands: Mutex<HashMap<(i64, i64), Arc<PlacedBand>>>,
}

/// What of an object is in a body's way at one band: its columns, its outline as
/// `u0, v0, u1, v1` per segment in the model frame, and its area (`PlacedBand`).
#[derive(Debug, Clone, Default)]
pub struct PlacedBand {
    pub cells: Vec<usize>,
    pub outline: Vec<f64>,
    pub area: f64,
}

impl PlacedBand {
    /// Nothing of the object in the band (`Empty`).
    #[must_use]
    pub fn empty(&self) -> bool {
        self.cells.is_empty()
    }
}

/// One placed copy of a [`PlacedSolid`]: the model turned by its yaw and moved to its first
/// vertex, with the box of its triangles (`PlacedShape`).
#[derive(Debug, Clone)]
pub struct PlacedShape {
    pub model: Arc<PlacedSolid>,
    pub ox: f64,
    pub oy: f64,
    pub oz: f64,
    pub yaw: f64,
    pub cos: f64,
    pub sin: f64,
    pub min_x: f64,
    pub min_y: f64,
    pub min_z: f64,
    pub max_x: f64,
    pub max_y: f64,
    pub max_z: f64,
}

/// The models a map has made, by setup, and roughly how much memory they hold.
#[derive(Debug, Default)]
pub(crate) struct ModelCache {
    // ORDER-OK: lookup only.
    pub by_setup: HashMap<u32, Vec<Arc<PlacedSolid>>>,
    pub bytes: i64,
}

impl ModelCache {
    /// How many models are kept (`CachedModels`).
    pub fn count(&self) -> usize {
        self.by_setup.values().map(Vec::len).sum()
    }
}

fn f(v: f32) -> f64 {
    f64::from(v)
}

/// The rounding C# `Math.Round` does: half to even.
pub(crate) fn round_even(v: f64) -> i64 {
    to_i64_f64(v.round_ties_even())
}

/// The object `setup` as placed: its triangles, three vertices each, as a model turned and moved
/// into place, the model made now or taken from `cache`; `None` for less than one triangle
/// (`PlacedSolid.Place`).
pub(crate) fn place(cache: &Mutex<ModelCache>, setup: u32, tris: &[Vec3]) -> Option<PlacedShape> {
    if tris.len() < 3 {
        return None;
    }
    let n = tris.len() - tris.len() % 3;
    let (ax, ay, az) = (f(tris[0].x), f(tris[0].y), f(tris[0].z));
    let (mut min_x, mut min_y, mut min_z) = (f64::MAX, f64::MAX, f64::MAX);
    let (mut max_x, mut max_y, mut max_z) = (f64::MIN, f64::MIN, f64::MIN);
    for p in &tris[..n] {
        let (x, y, z) = (f(p.x), f(p.y), f(p.z));
        if x < min_x {
            min_x = x;
        }
        if x > max_x {
            max_x = x;
        }
        if y < min_y {
            min_y = y;
        }
        if y > max_y {
            max_y = y;
        }
        if z < min_z {
            min_z = z;
        }
        if z > max_z {
            max_z = z;
        }
    }
    let mut found: Option<(Arc<PlacedSolid>, f64)> = None;
    {
        let c = cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(list) = c.by_setup.get(&setup) {
            for m in list {
                if m.vertex_count() == n {
                    if let Some(yaw) = m.matches(tris, n, ax, ay, az) {
                        found = Some((Arc::clone(m), yaw));
                        break;
                    }
                }
            }
        }
    }
    let (model, yaw) = if let Some(hit) = found {
        hit
    } else {
        let model = Arc::new(PlacedSolid::build(tris, n, ax, ay, az));
        let yaw = model.yaw;
        let mut c = cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if c.bytes + model.bytes() > CACHE_BYTES_MAX {
            c.by_setup.clear();
            c.bytes = 0;
        }
        c.by_setup
            .entry(setup)
            .or_default()
            .push(Arc::clone(&model));
        c.bytes += model.bytes();
        (model, yaw)
    };
    Some(PlacedShape::new(
        model, ax, ay, az, yaw, min_x, min_y, min_z, max_x, max_y, max_z,
    ))
}

/// One run of solid in one column, while the columns are made.
#[derive(Debug, Clone, Copy)]
struct Piece {
    col: usize,
    lo: f32,
    hi: f32,
}

impl PlacedSolid {
    /// How many vertices the model was made from (`VertexCount`).
    #[must_use]
    pub fn vertex_count(&self) -> usize {
        self.refv.len() / 3
    }

    /// How many exposed walkable faces it has (`WalkFaceCount`).
    #[must_use]
    pub fn walk_face_count(&self) -> usize {
        self.walk_faces.len()
    }

    /// The area of walkable face `k` (`WalkFaceArea`).
    #[must_use]
    pub fn walk_face_area(&self, k: usize) -> f64 {
        f(self.walk_area[k])
    }

    /// Roughly what the model holds in memory, in bytes (`Bytes`).
    #[must_use]
    pub fn bytes(&self) -> i64 {
        let n = self.start.len()
            + self.ranges.len()
            + self.refv.len()
            + self.walk_faces.len()
            + self.walk_area.len();
        160 + 4 * i64::try_from(n).unwrap_or(i64::MAX / 8)
    }

    /// The copy's turn from the far vertex, then every vertex checked (`Match`); the turn when it
    /// is this model.
    fn matches(&self, t: &[Vec3], n: usize, ax: f64, ay: f64, az: f64) -> Option<f64> {
        let rx = f(t[self.far].x) - ax;
        let ry = f(t[self.far].y) - ay;
        let fu = f(self.refv[3 * self.far]);
        let fv = f(self.refv[3 * self.far + 1]);
        let yaw = if fu * fu + fv * fv > 0.0025 && rx * rx + ry * ry > 0.0025 {
            atan2(ry, rx) - atan2(fv, fu)
        } else {
            self.yaw
        };
        let (c, s) = (cos(yaw), sin(yaw));
        for (k, p) in t.iter().enumerate().take(n) {
            let dx = f(p.x) - ax;
            let dy = f(p.y) - ay;
            if (dx * c + dy * s - f(self.refv[3 * k])).abs() > MATCH_TOLERANCE
                || (-dx * s + dy * c - f(self.refv[3 * k + 1])).abs() > MATCH_TOLERANCE
                || (f(p.z) - az - f(self.refv[3 * k + 2])).abs() > MATCH_TOLERANCE
            {
                return None;
            }
        }
        Some(yaw)
    }

    /// A model of the first `n` vertices of `t`, its frame following the commonest horizontal edge
    /// direction, so a box's sides fall along the columns (`Build`).
    #[allow(clippy::cast_possible_truncation)] // f64 to f32 is the model's own storage
    fn build(t: &[Vec3], n: usize, ax: f64, ay: f64, az: f64) -> Self {
        let (mut cs, mut sn) = (0.0_f64, 0.0_f64);
        let mut i = 0;
        while i + 2 < n {
            for e in 0..3 {
                let p = t[i + e];
                let q = t[i + (e + 1) % 3];
                let dx = f(q.x - p.x);
                let dy = f(q.y - p.y);
                let h = (dx * dx + dy * dy).sqrt();
                if h < 1e-4 {
                    continue;
                }
                let (c, s) = (dx / h, dy / h);
                let c2 = c * c - s * s;
                let s2 = 2.0 * c * s;
                cs += h * (c2 * c2 - s2 * s2);
                sn += h * 2.0 * c2 * s2;
            }
            i += 3;
        }
        let yaw = if cs * cs + sn * sn > 1e-12 {
            atan2(sn, cs) / 4.0
        } else {
            0.0
        };
        let (co, si) = (cos(yaw), sin(yaw));
        let mut refv = vec![0.0_f32; n * 3];
        for k in 0..n {
            let dx = f(t[k].x) - ax;
            let dy = f(t[k].y) - ay;
            refv[3 * k] = (dx * co + dy * si) as f32;
            refv[3 * k + 1] = (-dx * si + dy * co) as f32;
            refv[3 * k + 2] = (f(t[k].z) - az) as f32;
        }
        Self::from_ref(refv, yaw)
    }

    #[allow(clippy::too_many_lines, clippy::cast_possible_truncation)]
    fn from_ref(refv: Vec<f32>, yaw: f64) -> Self {
        let nvx = refv.len() / 3;
        let nt = nvx / 3;
        let (mut min_u, mut min_v, mut min_w) = (f64::MAX, f64::MAX, f64::MAX);
        let (mut max_u, mut max_v, mut max_w) = (f64::MIN, f64::MIN, f64::MIN);
        let mut far = -1.0_f64;
        let mut far_k = 0;
        for k in 0..nvx {
            let (u, v, w) = (f(refv[3 * k]), f(refv[3 * k + 1]), f(refv[3 * k + 2]));
            min_u = min_u.min(u);
            max_u = max_u.max(u);
            min_v = min_v.min(v);
            max_v = max_v.max(v);
            min_w = min_w.min(w);
            max_w = max_w.max(w);
            if u * u + v * v > far {
                far = u * u + v * v;
                far_k = k;
            }
        }
        let mut step = RES;
        while ((max_u - min_u) / step + 3.0) * ((max_v - min_v) / step + 3.0) > MAX_COLUMNS {
            step *= 2.0;
        }
        let u0 = (min_u / step).floor() * step - step;
        let v0 = (min_v / step).floor() * step - step;
        let nu = to_i32_f64(((max_u - u0) / step).floor()) + 2;
        let nv = to_i32_f64(((max_v - v0) / step).floor()) + 2;
        let ras = Raster {
            u0,
            v0,
            step,
            nu,
            nv,
        };
        let ncol = usize::try_from(nu * nv).unwrap_or(0);
        let mut pieces: Vec<Piece> = Vec::new();

        // Cross-sections at z_k = (k + 0.5) * lstep, the ones with a vertex under and one at or
        // over them.
        let mut lstep = step;
        if (max_w - min_w) / lstep > MAX_LEVELS {
            lstep = (max_w - min_w) / MAX_LEVELS;
        }
        let k_first = to_i32_f64((min_w / lstep - 0.5).floor()) + 1;
        let k_last = to_i32_f64((max_w / lstep - 0.5).floor());
        let nl = (k_last - k_first + 1).max(0);
        if nl > 0 {
            let nlu = usize::try_from(nl).unwrap_or(0);
            let span = |tri: usize| -> (i32, i32) {
                let z0 = f(refv[9 * tri + 2].min(refv[9 * tri + 5].min(refv[9 * tri + 8])));
                let z1 = f(refv[9 * tri + 2].max(refv[9 * tri + 5].max(refv[9 * tri + 8])));
                let k0 = k_first.max(to_i32_f64((z0 / lstep - 0.5).floor()) + 1);
                let k1 = k_last.min(to_i32_f64((z1 / lstep - 0.5).floor()));
                (k0, k1)
            };
            let mut off = vec![0_usize; nlu + 1];
            for tri in 0..nt {
                let (k0, k1) = span(tri);
                for k in k0..=k1 {
                    off[usize::try_from(k - k_first + 1).unwrap_or(0)] += 1;
                }
            }
            for l in 0..nlu {
                off[l + 1] += off[l];
            }
            let mut by_level = vec![0_usize; off[nlu]];
            let mut fill_at = off.clone();
            for tri in 0..nt {
                let (k0, k1) = span(tri);
                for k in k0..=k1 {
                    let slot = usize::try_from(k - k_first).unwrap_or(0);
                    by_level[fill_at[slot]] = tri;
                    fill_at[slot] += 1;
                }
            }

            let mut run_lo = vec![0.0_f32; ncol];
            let mut run_hi = vec![f32::NAN; ncol];
            let mut stamp = vec![0_i32; ncol];
            let mut marked: Vec<usize> = Vec::new();
            let mut section = Section::new(ras);
            for l in 0..nl {
                let lu = usize::try_from(l).unwrap_or(0);
                let z = (f64::from(k_first + l) + 0.5) * lstep;
                section.begin(l + 1, &mut marked);
                for &tri in &by_level[off[lu]..off[lu + 1]] {
                    section.cut(&refv, tri, z);
                }
                section.mark(&mut stamp, &mut marked);
                let zf = z as f32;
                for &c in &marked {
                    if !run_hi[c].is_nan() && f(zf - run_hi[c]) <= lstep * 1.01 {
                        run_hi[c] = zf;
                        continue;
                    }
                    if !run_hi[c].is_nan() {
                        pieces.push(Piece {
                            col: c,
                            lo: run_lo[c],
                            hi: run_hi[c],
                        });
                    }
                    run_lo[c] = zf;
                    run_hi[c] = zf;
                }
            }
            for c in 0..ncol {
                if !run_hi[c].is_nan() {
                    pieces.push(Piece {
                        col: c,
                        lo: run_lo[c],
                        hi: run_hi[c],
                    });
                }
            }
        }

        // Sloped and flat triangles at their own height over every column centre they cover.
        for tri in 0..nt {
            let (au, av, aw) = (f(refv[9 * tri]), f(refv[9 * tri + 1]), f(refv[9 * tri + 2]));
            let (bu, bv, bw) = (
                f(refv[9 * tri + 3]),
                f(refv[9 * tri + 4]),
                f(refv[9 * tri + 5]),
            );
            let (cu, cv, cw) = (
                f(refv[9 * tri + 6]),
                f(refv[9 * tri + 7]),
                f(refv[9 * tri + 8]),
            );
            let d = (bv - cv) * (au - cu) + (cu - bu) * (av - cv);
            if d.abs() < 1e-9 {
                continue; // upright: its cross-sections have it
            }
            let i0 = 0.max(to_i32_f64(((au.min(bu.min(cu)) - u0) / step - 0.5).ceil()));
            let i1 = (nu - 1).min(to_i32_f64(((au.max(bu.max(cu)) - u0) / step - 0.5).floor()));
            let j0 = 0.max(to_i32_f64(((av.min(bv.min(cv)) - v0) / step - 0.5).ceil()));
            let j1 = (nv - 1).min(to_i32_f64(((av.max(bv.max(cv)) - v0) / step - 0.5).floor()));
            for j in j0..=j1 {
                let y = v0 + (f64::from(j) + 0.5) * step;
                for i in i0..=i1 {
                    let x = u0 + (f64::from(i) + 0.5) * step;
                    let l1 = ((bv - cv) * (x - cu) + (cu - bu) * (y - cv)) / d;
                    let l2 = ((cv - av) * (x - cu) + (au - cu) * (y - cv)) / d;
                    let l3 = 1.0 - l1 - l2;
                    if l1 < -1e-9 || l2 < -1e-9 || l3 < -1e-9 {
                        continue;
                    }
                    let w = (l1 * aw + l2 * bw + l3 * cw) as f32;
                    pieces.push(Piece {
                        col: usize::try_from(j * nu + i).unwrap_or(0),
                        lo: w,
                        hi: w,
                    });
                }
            }
        }

        // Each column's pieces sorted and joined where less than a section apart.
        pieces.sort_by(|a, b| a.col.cmp(&b.col).then(a.lo.total_cmp(&b.lo)));
        let mut start = vec![0_usize; ncol + 1];
        let mut ranges: Vec<f32> = Vec::with_capacity(pieces.len());
        let gap = lstep * 1.01 + 1e-4;
        let mut at = 0;
        for (c, s) in start.iter_mut().enumerate().take(ncol) {
            *s = ranges.len() / 2;
            if at >= pieces.len() || pieces[at].col != c {
                continue;
            }
            let mut lo = pieces[at].lo;
            let mut hi = pieces[at].hi;
            at += 1;
            while at < pieces.len() && pieces[at].col == c {
                if f(pieces[at].lo) <= f(hi) + gap {
                    if pieces[at].hi > hi {
                        hi = pieces[at].hi;
                    }
                    at += 1;
                    continue;
                }
                ranges.push(lo);
                ranges.push(hi);
                lo = pieces[at].lo;
                hi = pieces[at].hi;
                at += 1;
            }
            ranges.push(lo);
            ranges.push(hi);
        }
        start[ncol] = ranges.len() / 2;

        let mut solid = Self {
            yaw,
            step,
            u0,
            v0,
            nu,
            nv,
            min_w,
            max_w,
            walkable_top: false,
            start,
            ranges,
            refv,
            far: far_k,
            walk_faces: Vec::new(),
            walk_area: Vec::new(),
            bands: Mutex::new(HashMap::new()),
        };

        // Walkable faces, either way up, with nothing of the object just over them.
        let mut walk = Vec::new();
        let mut walk_area = Vec::new();
        let mut top_area = 0.0;
        let r = &solid.refv;
        for tri in 0..nt {
            let (au, av, aw) = (f(r[9 * tri]), f(r[9 * tri + 1]), f(r[9 * tri + 2]));
            let (bu, bv, bw) = (
                f(r[9 * tri + 3]) - au,
                f(r[9 * tri + 4]) - av,
                f(r[9 * tri + 5]) - aw,
            );
            let (cu, cv, cw) = (
                f(r[9 * tri + 6]) - au,
                f(r[9 * tri + 7]) - av,
                f(r[9 * tri + 8]) - aw,
            );
            let nx = bv * cw - bw * cv;
            let ny = bw * cu - bu * cw;
            let nz = bu * cv - bv * cu;
            let len = (nx * nx + ny * ny + nz * nz).sqrt();
            if len < 1e-9 || nz.abs() / len < WALKABLE_NZ {
                continue;
            }
            let mu = au + (bu + cu) / 3.0;
            let mv = av + (bv + cv) / 3.0;
            let mw = aw + (bw + cw) / 3.0;
            if solid.solid_at(mu, mv, mw + EXPOSED_FROM, mw + EXPOSED_TO) {
                continue;
            }
            walk.push(tri);
            walk_area.push((nz.abs() / 2.0) as f32);
            let top = aw.max((aw + bw).max(aw + cw));
            if top >= max_w - 0.1 {
                top_area += nz.abs() / 2.0;
            }
        }
        solid.walk_faces = walk;
        solid.walk_area = walk_area;
        solid.walkable_top = top_area >= 0.05;
        solid
    }

    /// The column holding `(u, v)`, or `None` off the raster (`ColumnAt`).
    #[must_use]
    pub fn column_at(&self, u: f64, v: f64) -> Option<usize> {
        let i = to_i32_f64(((u - self.u0) / self.step).floor());
        let j = to_i32_f64(((v - self.v0) / self.step).floor());
        if i < 0 || j < 0 || i >= self.nu || j >= self.nv {
            None
        } else {
            usize::try_from(j * self.nu + i).ok()
        }
    }

    /// Something solid in the column at `(u, v)` between heights `lo` and `hi`, model frame
    /// (`SolidAt`).
    #[must_use]
    pub fn solid_at(&self, u: f64, v: f64, lo: f64, hi: f64) -> bool {
        self.column_at(u, v)
            .is_some_and(|c| self.solid_in(c, lo, hi))
    }

    fn solid_in(&self, c: usize, lo: f64, hi: f64) -> bool {
        (self.start[c]..self.start[c + 1])
            .any(|r| f(self.ranges[2 * r]) <= hi && f(self.ranges[2 * r + 1]) >= lo)
    }

    /// The highest top of something solid in the column at `(u, v)` no higher than `w_max`, model
    /// frame, or minus infinity: what a body could stand on there (`TopAtMost`).
    #[must_use]
    pub fn top_at_most(&self, u: f64, v: f64, w_max: f64) -> f64 {
        let mut best = f64::NEG_INFINITY;
        let Some(c) = self.column_at(u, v) else {
            return best;
        };
        for r in self.start[c]..self.start[c + 1] {
            let hi = f(self.ranges[2 * r + 1]);
            if hi <= w_max && hi > best {
                best = hi;
            }
        }
        best
    }

    /// The centre of column `c`, model frame (`ColumnCentre`).
    #[must_use]
    pub fn column_centre(&self, c: usize) -> (f64, f64) {
        let nu = usize::try_from(self.nu).unwrap_or(1);
        #[allow(clippy::cast_precision_loss)]
        let (i, j) = ((c % nu) as f64, (c / nu) as f64);
        (
            self.u0 + (i + 0.5) * self.step,
            self.v0 + (j + 0.5) * self.step,
        )
    }

    /// Walkable face `k`'s three corners, model frame (`WalkFace`).
    #[must_use]
    pub fn walk_face(&self, k: usize) -> [f64; 9] {
        let t = 9 * self.walk_faces[k];
        std::array::from_fn(|i| f(self.refv[t + i]))
    }

    /// What is in a body's way between heights `lo` and `hi`, model frame: the columns, and their
    /// outline round every filled patch. Remembered per band (`Band`).
    pub fn band(&self, lo: f64, hi: f64) -> Arc<PlacedBand> {
        let key = (round_even(lo * 100.0), round_even(hi * 100.0));
        {
            let b = self
                .bands
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(have) = b.get(&key) {
                return Arc::clone(have);
            }
        }
        let ncol = self.start.len() - 1;
        let mut mask = vec![false; ncol];
        let mut cells = Vec::new();
        for (c, m) in mask.iter_mut().enumerate() {
            if self.solid_in(c, lo, hi) {
                *m = true;
                cells.push(c);
            }
        }
        let outline = if cells.is_empty() {
            Vec::new()
        } else {
            self.outline(&mask)
        };
        #[allow(clippy::cast_precision_loss)]
        let area = cells.len() as f64 * self.step * self.step;
        let band = Arc::new(PlacedBand {
            cells,
            outline,
            area,
        });
        let mut b = self
            .bands
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if b.len() < BANDS_KEPT {
            b.insert(key, Arc::clone(&band));
        }
        band
    }

    /// Marching squares over the column centres, each filled patch's edge half way between a
    /// filled centre and an empty one, chained into loops and thinned to within 0.4 of a column
    /// (`Outline`).
    fn outline(&self, mask: &[bool]) -> Vec<f64> {
        let nu = self.nu;
        let m = |i: i32, j: i32| mask[usize::try_from(j * nu + i).unwrap_or(0)];
        let h = |i: i32, j: i32| 2 * (j * nu + i);
        let vt = |i: i32, j: i32| 2 * (j * nu + i) + 1;
        // Kept in the order the ends are first met, as RynthAi's dictionary walks them.
        let mut keys: Vec<i32> = Vec::new();
        // ORDER-OK: lookup only, the order is in `keys`.
        let mut link: HashMap<i32, (i32, i32)> = HashMap::new();
        let mut add = |a: i32, b: i32| {
            for (x, y) in [(a, b), (b, a)] {
                if let Some(l) = link.get_mut(&x) {
                    *l = (l.0, y);
                } else {
                    link.insert(x, (y, -1));
                    keys.push(x);
                }
            }
        };
        for j in 0..self.nv - 1 {
            for i in 0..nu - 1 {
                let code = i32::from(m(i, j))
                    | (i32::from(m(i + 1, j)) << 1)
                    | (i32::from(m(i + 1, j + 1)) << 2)
                    | (i32::from(m(i, j + 1)) << 3);
                if code == 0 || code == 15 {
                    continue;
                }
                let (b, r, t, l) = (h(i, j), vt(i + 1, j), h(i, j + 1), vt(i, j));
                match code {
                    1 | 14 => add(l, b),
                    2 | 13 => add(b, r),
                    3 | 12 => add(l, r),
                    4 | 11 => add(r, t),
                    6 | 9 => add(b, t),
                    7 | 8 => add(t, l),
                    5 => {
                        add(l, b);
                        add(r, t);
                    }
                    10 => {
                        add(b, r);
                        add(t, l);
                    }
                    _ => {}
                }
            }
        }
        let at = |id: i32| -> (f64, f64) {
            let idx = id >> 1;
            let (i, j) = (f64::from(idx % nu), f64::from(idx / nu));
            if id & 1 == 0 {
                (
                    self.u0 + (i + 1.0) * self.step,
                    self.v0 + (j + 0.5) * self.step,
                )
            } else {
                (
                    self.u0 + (i + 0.5) * self.step,
                    self.v0 + (j + 1.0) * self.step,
                )
            }
        };
        let mut out = Vec::new();
        // ORDER-OK: lookup only.
        let mut done: std::collections::HashSet<i32> = std::collections::HashSet::new();
        let mut lu = Vec::new();
        let mut lv = Vec::new();
        for &start in &keys {
            if done.contains(&start) {
                continue;
            }
            lu.clear();
            lv.clear();
            let mut prev = -1;
            let mut cur = start;
            loop {
                done.insert(cur);
                let (u, v) = at(cur);
                lu.push(u);
                lv.push(v);
                let (a, b) = link[&cur];
                let next = if a == prev { b } else { a };
                if next < 0 || next == start || done.contains(&next) {
                    break;
                }
                prev = cur;
                cur = next;
            }
            thin(&lu, &lv, 0.4 * self.step, &mut out);
        }
        out
    }
}

/// A closed loop thinned, Douglas-Peucker on its two halves, and added as segments (`Thin`).
fn thin(u: &[f64], v: &[f64], tol: f64, out: &mut Vec<f64>) {
    let n = u.len();
    if n < 2 {
        return;
    }
    if n <= 3 {
        for i in 0..n {
            let k = (i + 1) % n;
            out.extend_from_slice(&[u[i], v[i], u[k], v[k]]);
        }
        return;
    }
    let mut far = 0;
    let mut best = -1.0;
    for i in 1..n {
        let d = (u[i] - u[0]) * (u[i] - u[0]) + (v[i] - v[0]) * (v[i] - v[0]);
        if d > best {
            best = d;
            far = i;
        }
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[far] = true;
    dp(u, v, tol, &mut keep, 0, far);
    dp(u, v, tol, &mut keep, far, n);
    let mut first = None;
    let mut last: Option<usize> = None;
    for i in 0..n {
        if !keep[i] {
            continue;
        }
        if first.is_none() {
            first = Some(i);
        }
        if let Some(l) = last {
            out.extend_from_slice(&[u[l], v[l], u[i], v[i]]);
        }
        last = Some(i);
    }
    if let (Some(fi), Some(l)) = (first, last) {
        if l != fi {
            out.extend_from_slice(&[u[l], v[l], u[fi], v[fi]]);
        }
    }
}

/// One half of [`thin`]: indices along the loop, `b > a`, `b` may be `n` (the start again).
fn dp(u: &[f64], v: &[f64], tol: f64, keep: &mut [bool], a: usize, b: usize) {
    if b - a < 2 {
        return;
    }
    let n = u.len();
    let (ax, ay, bx, by) = (u[a % n], v[a % n], u[b % n], v[b % n]);
    let (dx, dy) = (bx - ax, by - ay);
    let len = (dx * dx + dy * dy).sqrt();
    let mut at = None;
    let mut worst = tol;
    for i in a + 1..b {
        let px = u[i % n] - ax;
        let py = v[i % n] - ay;
        let d = if len < 1e-12 {
            (px * px + py * py).sqrt()
        } else {
            (px * dy - py * dx).abs() / len
        };
        if d > worst {
            worst = d;
            at = Some(i);
        }
    }
    let Some(at) = at else {
        return;
    };
    keep[at % n] = true;
    dp(u, v, tol, keep, a, at);
    dp(u, v, tol, keep, at, b);
}

/// One cross-section: its segments, which of them close round (filled) and which are open lines
/// (`PlacedSolid.Section`).
#[derive(Debug)]
struct Section {
    m: Raster,
    seg: Vec<f64>,
    seg_node: Vec<usize>,
    // ORDER-OK: lookup only.
    node_at: HashMap<(i64, i64), usize>,
    node_u: Vec<f64>,
    node_v: Vec<f64>,
    parent: Vec<usize>,
    degree: Vec<i32>,
    cross: Vec<f64>,
    stamp_value: i32,
}

impl Section {
    fn new(m: Raster) -> Self {
        Self {
            m,
            seg: Vec::new(),
            seg_node: Vec::new(),
            node_at: HashMap::new(),
            node_u: Vec::new(),
            node_v: Vec::new(),
            parent: Vec::new(),
            degree: Vec::new(),
            cross: Vec::new(),
            stamp_value: 0,
        }
    }

    fn begin(&mut self, stamp_value: i32, marked: &mut Vec<usize>) {
        self.stamp_value = stamp_value;
        marked.clear();
        self.seg.clear();
        self.seg_node.clear();
        self.node_at.clear();
        self.node_u.clear();
        self.node_v.clear();
        self.parent.clear();
        self.degree.clear();
    }

    /// Where triangle `tri` crosses `z`, a vertex at `z` counting as over it. Each edge is
    /// interpolated from its lower end, so the two triangles sharing an edge meet at the very same
    /// point (`Cut`).
    fn cut(&mut self, r: &[f32], tri: usize, z: f64) {
        let (mut au, mut av, mut bu, mut bv) = (0.0, 0.0, 0.0, 0.0);
        let mut n = 0;
        for e in 0..3 {
            let mut p = 9 * tri + 3 * e;
            let mut q = 9 * tri + 3 * ((e + 1) % 3);
            let p_up = f(r[p + 2]) >= z;
            let q_up = f(r[q + 2]) >= z;
            if p_up == q_up {
                continue;
            }
            if p_up {
                std::mem::swap(&mut p, &mut q);
            }
            let t = (z - f(r[p + 2])) / f(r[q + 2] - r[p + 2]);
            let u = f(r[p]) + f(r[q] - r[p]) * t;
            let v = f(r[p + 1]) + f(r[q + 1] - r[p + 1]) * t;
            if n == 0 {
                au = u;
                av = v;
            } else {
                bu = u;
                bv = v;
            }
            n += 1;
        }
        if n != 2 || (au - bu) * (au - bu) + (av - bv) * (av - bv) < 1e-10 {
            return;
        }
        let a = self.node(au, av);
        let b = self.node(bu, bv);
        if a == b {
            return;
        }
        self.seg.extend_from_slice(&[au, av, bu, bv]);
        self.seg_node.push(a);
        self.seg_node.push(b);
        self.degree[a] += 1;
        self.degree[b] += 1;
        self.union(a, b);
    }

    fn node(&mut self, u: f64, v: f64) -> usize {
        let qu = to_i64_f64((u / NODE_SNAP).floor());
        let qv = to_i64_f64((v / NODE_SNAP).floor());
        for du in -1..=1 {
            for dv in -1..=1 {
                if let Some(&id) = self.node_at.get(&(qu + du, qv + dv)) {
                    if (self.node_u[id] - u).abs() <= NODE_SNAP
                        && (self.node_v[id] - v).abs() <= NODE_SNAP
                    {
                        return id;
                    }
                }
            }
        }
        let nid = self.node_u.len();
        self.node_u.push(u);
        self.node_v.push(v);
        self.parent.push(nid);
        self.degree.push(0);
        self.node_at.insert((qu, qv), nid);
        nid
    }

    fn find(&mut self, mut a: usize) -> usize {
        while self.parent[a] != a {
            self.parent[a] = self.parent[self.parent[a]];
            a = self.parent[a];
        }
        a
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent[ra] = rb;
        }
    }

    /// Closed pieces filled, each on its own so two overlapping parts don't cancel out, open ones
    /// drawn as lines (`Mark`).
    fn mark(&mut self, stamp: &mut [i32], marked: &mut Vec<usize>) {
        let ns = self.seg_node.len() / 2;
        if ns == 0 {
            return;
        }
        // ORDER-OK: lookup only.
        let mut open = std::collections::HashSet::new();
        for i in 0..self.degree.len() {
            if self.degree[i] & 1 != 0 {
                let r = self.find(i);
                open.insert(r);
            }
        }
        // The pieces in the order their first segment came, as RynthAi's dictionary keeps them.
        let mut comps: Vec<(usize, Vec<usize>)> = Vec::new();
        // ORDER-OK: lookup only.
        let mut comp_of: HashMap<usize, usize> = HashMap::new();
        for s in 0..ns {
            let root = self.find(self.seg_node[2 * s]);
            let k = *comp_of.entry(root).or_insert_with(|| {
                comps.push((root, Vec::new()));
                comps.len() - 1
            });
            comps[k].1.push(s);
        }
        for (root, segs) in &comps {
            if open.contains(root) {
                for &s in segs {
                    self.line(s, stamp, marked);
                }
                continue;
            }
            let (mut u0, mut v0, mut u1, mut v1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for &s in segs {
                let g = &self.seg[4 * s..4 * s + 4];
                u0 = u0.min(g[0].min(g[2]));
                u1 = u1.max(g[0].max(g[2]));
                v0 = v0.min(g[1].min(g[3]));
                v1 = v1.max(g[1].max(g[3]));
            }
            let filled = self.fill(segs, v0, v1, stamp, marked);
            // A closed piece thinner than two columns may cover no column centre: its line too.
            if filled == 0 || (u1 - u0).min(v1 - v0) < 2.0 * self.m.step {
                for &s in segs {
                    self.line(s, stamp, marked);
                }
            }
        }
    }

    /// Even-odd over the piece's own segments, by column centre; how many centres are inside
    /// (`Fill`).
    fn fill(
        &mut self,
        segs: &[usize],
        v_min: f64,
        v_max: f64,
        stamp: &mut [i32],
        marked: &mut Vec<usize>,
    ) -> usize {
        let m = self.m;
        let mut count = 0;
        let j0 = 0.max(to_i32_f64(((v_min - m.v0) / m.step - 0.5).ceil()));
        let j1 = (m.nv - 1).min(to_i32_f64(((v_max - m.v0) / m.step - 0.5).floor()));
        for j in j0..=j1 {
            let vc = m.v0 + (f64::from(j) + 0.5) * m.step;
            self.cross.clear();
            for &s in segs {
                let (sv0, sv1) = (self.seg[4 * s + 1], self.seg[4 * s + 3]);
                if (sv0 > vc) == (sv1 > vc) {
                    continue;
                }
                let (su0, su1) = (self.seg[4 * s], self.seg[4 * s + 2]);
                self.cross
                    .push(su0 + (vc - sv0) * (su1 - su0) / (sv1 - sv0));
            }
            if self.cross.len() < 2 {
                continue;
            }
            self.cross.sort_by(f64::total_cmp);
            let mut c = 0;
            while c + 1 < self.cross.len() {
                let i0 = 0.max(to_i32_f64(((self.cross[c] - m.u0) / m.step - 0.5).ceil()));
                let i1 = (m.nu - 1).min(to_i32_f64(
                    ((self.cross[c + 1] - m.u0) / m.step - 0.5).floor(),
                ));
                for i in i0..=i1 {
                    self.stamp_col(usize::try_from(j * m.nu + i).unwrap_or(0), stamp, marked);
                    count += 1;
                }
                c += 2;
            }
        }
        count
    }

    /// Every column the segment passes through, sampled at a quarter column (`Line`).
    fn line(&self, s: usize, stamp: &mut [i32], marked: &mut Vec<usize>) {
        let m = self.m;
        let (u0, v0, u1, v1) = (
            self.seg[4 * s],
            self.seg[4 * s + 1],
            self.seg[4 * s + 2],
            self.seg[4 * s + 3],
        );
        let len = ((u1 - u0) * (u1 - u0) + (v1 - v0) * (v1 - v0)).sqrt();
        let n = 1.max(to_i32_f64((len / (m.step * 0.25)).ceil()));
        for k in 0..=n {
            let u = u0 + (u1 - u0) * f64::from(k) / f64::from(n);
            let v = v0 + (v1 - v0) * f64::from(k) / f64::from(n);
            let i = to_i32_f64(((u - m.u0) / m.step).floor()).clamp(0, m.nu - 1);
            let j = to_i32_f64(((v - m.v0) / m.step).floor()).clamp(0, m.nv - 1);
            self.stamp_col(usize::try_from(j * m.nu + i).unwrap_or(0), stamp, marked);
        }
    }

    fn stamp_col(&self, c: usize, stamp: &mut [i32], marked: &mut Vec<usize>) {
        if stamp[c] == self.stamp_value {
            return;
        }
        stamp[c] = self.stamp_value;
        marked.push(c);
    }
}

impl PlacedShape {
    #[allow(clippy::too_many_arguments)]
    fn new(
        model: Arc<PlacedSolid>,
        ox: f64,
        oy: f64,
        oz: f64,
        yaw: f64,
        min_x: f64,
        min_y: f64,
        min_z: f64,
        max_x: f64,
        max_y: f64,
        max_z: f64,
    ) -> Self {
        Self {
            model,
            ox,
            oy,
            oz,
            yaw,
            cos: cos(yaw),
            sin: sin(yaw),
            min_x,
            min_y,
            min_z,
            max_x,
            max_y,
            max_z,
        }
    }

    /// `(x, y)` in the model's frame (`ToModel`).
    #[must_use]
    pub fn to_model(&self, x: f64, y: f64) -> (f64, f64) {
        let (dx, dy) = (x - self.ox, y - self.oy);
        (
            dx * self.cos + dy * self.sin,
            -dx * self.sin + dy * self.cos,
        )
    }

    /// `(u, v)` of the model's frame in the landblock (`ToWorld`).
    #[must_use]
    pub fn to_world(&self, u: f64, v: f64) -> (f64, f64) {
        (
            self.ox + u * self.cos - v * self.sin,
            self.oy + u * self.sin + v * self.cos,
        )
    }

    /// Something of it at `(x, y)` between heights `z_lo` and `z_hi` (`SolidIn`).
    #[must_use]
    pub fn solid_in(&self, x: f64, y: f64, z_lo: f64, z_hi: f64) -> bool {
        if x < self.min_x - 0.1
            || x > self.max_x + 0.1
            || y < self.min_y - 0.1
            || y > self.max_y + 0.1
            || z_hi < self.min_z
            || z_lo > self.max_z
        {
            return false;
        }
        let (u, v) = self.to_model(x, y);
        self.model.solid_at(u, v, z_lo - self.oz, z_hi - self.oz)
    }

    /// The highest top of it at `(x, y)` no higher than `z_max`, or minus infinity
    /// (`TopAtMost`).
    #[must_use]
    pub fn top_at_most(&self, x: f64, y: f64, z_max: f64) -> f64 {
        if x < self.min_x - 0.1
            || x > self.max_x + 0.1
            || y < self.min_y - 0.1
            || y > self.max_y + 0.1
            || z_max < self.min_z
        {
            return f64::NEG_INFINITY;
        }
        let (u, v) = self.to_model(x, y);
        self.model.top_at_most(u, v, z_max - self.oz) + self.oz
    }

    /// What of it is in the way between heights `z_lo` and `z_hi` (`Band`).
    #[must_use]
    pub fn band(&self, z_lo: f64, z_hi: f64) -> Arc<PlacedBand> {
        self.model.band(z_lo - self.oz, z_hi - self.oz)
    }

    /// The centre of column `c` in the landblock (`CellCentre`).
    #[must_use]
    pub fn cell_centre(&self, c: usize) -> (f64, f64) {
        let (u, v) = self.model.column_centre(c);
        self.to_world(u, v)
    }

    /// Walkable face `k`: its box and height range, `(min_x, min_y, max_x, max_y, z0, z1)`
    /// (`WalkFace`).
    #[must_use]
    pub fn walk_face(&self, k: usize) -> (f64, f64, f64, f64, f64, f64) {
        let w = self.model.walk_face(k);
        let (ax, ay) = self.to_world(w[0], w[1]);
        let (bx, by) = self.to_world(w[3], w[4]);
        let (cx, cy) = self.to_world(w[6], w[7]);
        (
            ax.min(bx.min(cx)),
            ay.min(by.min(cy)),
            ax.max(bx.max(cx)),
            ay.max(by.max(cy)),
            self.oz + w[2].min(w[5].min(w[8])),
            self.oz + w[2].max(w[5].max(w[8])),
        )
    }

    /// Walkable face `k`'s centre (`WalkFaceCentre`).
    #[must_use]
    pub fn walk_face_centre(&self, k: usize) -> (f64, f64, f64) {
        let w = self.model.walk_face(k);
        let (x, y) = self.to_world((w[0] + w[3] + w[6]) / 3.0, (w[1] + w[4] + w[7]) / 3.0);
        (x, y, self.oz + (w[2] + w[5] + w[8]) / 3.0)
    }
}
