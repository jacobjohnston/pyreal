//! The dungeon map: the floors of the dungeon the player is in, from its cells in the data, by
//! level. The cells the player's cell reaches through its doorways are read off the frame
//! ([`read_floors`]); each floor polygon facing up is a floor, and the cells fall into levels by
//! the height of their lowest floor. The level shown is drawn whole and the levels behind it lit
//! and faint; the rooms the player has walked through are lit, and kept per character. Both maps
//! draw it through [`super::dungeon_view`].

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use pyreal_dat::RetailDatStore;
use pyreal_primitives::num::math::hypotf;

use crate::art::Image;

/// The world policy's key for the dungeon map, on the Map and under the radar.
pub const FEATURE: &str = "dungeon_map";

/// How steep a polygon may face and still be a floor: the normal's upward part.
const FLOOR_UP: f32 = 0.6;
/// Below this a floor is a ramp.
const FLAT_UP: f32 = 0.98;
/// How far apart in height two cells' floors stand to be on different levels, in metres.
const LEVEL_GAP: f32 = 4.0;
/// The most pixels a metre the picture is drawn at, and the most pixels to its side.
const MOST_PER_METRE: f32 = 6.0;
const MOST_SIDE: f32 = 1600.0;

/// One floor triangle, in landblock metres.
#[derive(Debug, Clone, Copy)]
struct Tri {
    pts: [(f32, f32); 3],
    /// Each corner's height.
    z: [f32; 3],
    cell: u16,
    level: u8,
    ramp: bool,
}

/// A flat room for [`Floors::of_rooms`]: its cell, its edges and its height.
#[doc(hidden)]
pub type Room = (u16, (f32, f32, f32, f32), f32);

/// A dungeon's floors, read from its cells.
#[derive(Debug)]
pub struct Floors {
    pub block: u16,
    /// The cells read: a portal can lead to cells of the landblock these don't reach.
    cells: BTreeSet<u16>,
    /// Each level's lowest floor height, lowest first.
    pub levels: Vec<f32>,
    tris: Vec<Tri>,
    /// West, south, east and north edges, in landblock metres.
    pub bounds: (f32, f32, f32, f32),
    cell_level: HashMap<u16, usize>,
    /// The stairs: each flight of a run of ramps that rises a metre or more.
    pub stairs: Vec<Stair>,
}

/// A flight of ramps: where it is stepped onto from below and above in landblock metres, a little
/// way in from its lowest and highest edges, the way up at its foot and down at its top (unit
/// steps by its slope there), and the heights of the foot and top of the run of ramps it is in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stair {
    pub foot: (f32, f32),
    pub top: (f32, f32),
    pub up_way: (f32, f32),
    pub down_way: (f32, f32),
    pub low: f32,
    pub high: f32,
}

impl Floors {
    /// Whether the cell `cell` (its low 16 bits) is one of those read.
    #[must_use]
    pub fn has(&self, cell: u16) -> bool {
        self.cells.contains(&cell)
    }

    /// The part of the landblock read: its lowest cell, the same from whichever cell it is read.
    #[must_use]
    pub fn part(&self) -> (u16, u16) {
        (self.block, self.cells.first().copied().unwrap_or(0))
    }

    /// The level of the cell `cell` (its low 16 bits), or of the height `z` where the cell has
    /// no floor of its own.
    #[must_use]
    pub fn level_of(&self, cell: u16, z: f32) -> usize {
        self.cell_level
            .get(&cell)
            .copied()
            .unwrap_or_else(|| self.levels.iter().rposition(|l| z + 1.0 >= *l).unwrap_or(0))
    }

    /// The level of something standing at `(x, y)` (landblock metres) at height `z`: of the
    /// levels with floor under it, the highest it stands on as [`Self::level_of`] bands them.
    #[must_use]
    pub fn level_at(&self, (x, y): (f32, f32), z: f32) -> usize {
        let inside = |t: &Tri| {
            let [a, b, c] = t.pts;
            let side =
                |p: (f32, f32), q: (f32, f32)| (q.0 - p.0) * (y - p.1) - (q.1 - p.1) * (x - p.0);
            let (d1, d2, d3) = (side(a, b), side(b, c), side(c, a));
            !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
        };
        let under: BTreeSet<usize> = self
            .tris
            .iter()
            .filter(|t| inside(t))
            .map(|t| usize::from(t.level))
            .collect();
        let band = |l: &usize| self.levels.get(*l).is_some_and(|h| z + 1.0 >= *h);
        match (under.iter().rev().find(|l| band(l)), under.first()) {
            (Some(l), _) | (None, Some(l)) => *l,
            (None, None) => self.level_of(0, z),
        }
    }

    /// Floors of flat rectangular rooms, for tests and pictures of the windows: each room's cell,
    /// its west, south, east and north edges in landblock metres, and its height. Rooms are given
    /// lowest first, and each new height is a level.
    #[doc(hidden)]
    #[must_use]
    pub fn of_rooms(block: u16, rooms: &[Room]) -> Self {
        let mut levels: Vec<f32> = Vec::new();
        let mut tris = Vec::new();
        let mut cell_level = HashMap::new();
        let mut bounds = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for &(cell, (w, s, e, n), z) in rooms {
            if levels.last().is_none_or(|l| z - l > LEVEL_GAP) {
                levels.push(z);
            }
            let level = levels.len() - 1;
            cell_level.insert(cell, level);
            bounds = (
                bounds.0.min(w),
                bounds.1.min(s),
                bounds.2.max(e),
                bounds.3.max(n),
            );
            for pts in [[(w, s), (e, s), (e, n)], [(w, s), (e, n), (w, n)]] {
                tris.push(Tri {
                    pts,
                    z: [z; 3],
                    cell,
                    level: u8::try_from(level).unwrap_or(u8::MAX),
                    ramp: false,
                });
            }
        }
        Self {
            block,
            cells: rooms.iter().map(|r| r.0).collect(),
            levels,
            tris,
            bounds,
            cell_level,
            stairs: Vec::new(),
        }
    }

    /// The height of level `level`'s floor at `(x, y)` (landblock metres), the highest where
    /// two stand over each other; `None` where the level has no floor there.
    #[must_use]
    pub fn floor_z(&self, level: usize, at: (f32, f32)) -> Option<f32> {
        self.floor_cell(level, at).map(|(_, z)| z)
    }

    /// The room (its low 16 bits) and height of level `level`'s floor at `(x, y)` (landblock
    /// metres), the highest where two stand over each other.
    #[must_use]
    pub fn floor_cell(&self, level: usize, (x, y): (f32, f32)) -> Option<(u16, f32)> {
        self.tris
            .iter()
            .filter(|t| usize::from(t.level) == level)
            .filter_map(|t| {
                let [a, b, c] = t.pts;
                let d = (b.1 - c.1) * (a.0 - c.0) + (c.0 - b.0) * (a.1 - c.1);
                if d.abs() < 1e-9 {
                    return None;
                }
                let u = ((b.1 - c.1) * (x - c.0) + (c.0 - b.0) * (y - c.1)) / d;
                let v = ((c.1 - a.1) * (x - c.0) + (a.0 - c.0) * (y - c.1)) / d;
                let w = 1.0 - u - v;
                (u >= -1e-4 && v >= -1e-4 && w >= -1e-4)
                    .then(|| (t.cell, u * t.z[0] + v * t.z[1] + w * t.z[2]))
            })
            .reduce(|a, b| if b.1 > a.1 { b } else { a })
    }

    /// A spot on the floor of room `cell` (its low 16 bits), in landblock metres with its
    /// level's height: the middle of its first floor triangle.
    #[must_use]
    pub fn spot_in(&self, cell: u16) -> Option<(f32, f32, f32)> {
        let t = self.tris.iter().find(|t| t.cell == cell)?;
        let (x, y) = t
            .pts
            .iter()
            .fold((0.0, 0.0), |(x, y), p| (x + p.0 / 3.0, y + p.1 / 3.0));
        Some((x, y, *self.levels.get(usize::from(t.level))?))
    }

    /// The stairs that lead from level `level` to another, with whether each goes up: up from its
    /// foot on the level, or down from its top on it.
    #[must_use]
    pub fn stairs_from(&self, level: usize) -> Vec<(Stair, bool)> {
        let band = |z: f32| self.levels.iter().rposition(|l| z + 1.0 >= *l).unwrap_or(0);
        self.stairs
            .iter()
            .filter_map(|s| match (band(s.low), band(s.high)) {
                (lo, hi) if lo == level && hi > level => Some((*s, true)),
                (lo, hi) if hi == level && lo < level => Some((*s, false)),
                _ => None,
            })
            .collect()
    }

    /// The rooms on level `level`, by their low 16 bits.
    #[must_use]
    pub fn rooms_on(&self, level: usize) -> Vec<u16> {
        let mut rooms: Vec<u16> = self
            .cell_level
            .iter()
            .filter(|(_, l)| **l == level)
            .map(|(c, _)| *c)
            .collect();
        rooms.sort_unstable();
        rooms
    }

    /// How many pixels a metre the picture is drawn at, and its side in pixels.
    #[must_use]
    pub fn scale(&self) -> (f32, (usize, usize)) {
        let (w, s, e, n) = self.bounds;
        let (mw, mh) = ((e - w).max(1.0) + 8.0, (n - s).max(1.0) + 8.0);
        let ppm = MOST_PER_METRE.min(MOST_SIDE / mw.max(mh));
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: pixels.
        let size = ((mw * ppm).ceil() as usize, (mh * ppm).ceil() as usize);
        (ppm, size)
    }

    /// The landblock metres of the picture's top left corner.
    #[must_use]
    pub fn origin(&self) -> (f32, f32) {
        (self.bounds.0 - 4.0, self.bounds.3 + 4.0)
    }

    /// Which level and cell each of the picture's pixels is floor of, a grid a level.
    fn grid(&self) -> Vec<Vec<(u16, bool)>> {
        let (ppm, (w, h)) = self.scale();
        let origin = self.origin();
        let mut grid = vec![vec![(0u16, false); w * h]; self.levels.len()];
        for t in &self.tris {
            let pts = t
                .pts
                .map(|(x, y)| ((x - origin.0) * ppm, (origin.1 - y) * ppm));
            let lo = pts
                .iter()
                .map(|p| p.1)
                .fold(f32::MAX, f32::min)
                .floor()
                .max(0.0);
            #[allow(clippy::cast_precision_loss)] // LINT-OK: pixels.
            let hi = pts
                .iter()
                .map(|p| p.1)
                .fold(f32::MIN, f32::max)
                .ceil()
                .min(h as f32);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: pixels.
            for y in lo as usize..hi.max(0.0) as usize {
                #[allow(clippy::cast_precision_loss)] // LINT-OK: pixels.
                let yc = y as f32 + 0.5;
                let mut xs = [0.0f32; 3];
                let mut n = 0;
                for i in 0..3 {
                    let (a, b) = (pts[i], pts[(i + 1) % 3]);
                    if (a.1 <= yc) != (b.1 <= yc) && n < 3 {
                        xs[n] = a.0 + (yc - a.1) / (b.1 - a.1) * (b.0 - a.0);
                        n += 1;
                    }
                }
                if n < 2 {
                    continue;
                }
                let (xa, xb) = (xs[0].min(xs[1]), xs[0].max(xs[1]));
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                // LINT-OK: pixels.
                let (from, to) = (
                    (xa - 0.5).round().max(0.0) as usize,
                    ((xb + 0.5).round().max(0.0) as usize).min(w),
                );
                let row = &mut grid[usize::from(t.level)][y * w..(y + 1) * w];
                for px in &mut row[from.min(to)..to] {
                    *px = (t.cell, t.ramp);
                }
            }
        }
        grid
    }
}

/// Where a thing `dx` metres to the player's right and `dy` ahead stands, in landblock metres east
/// and north of a player at `at` facing `heading` degrees clockwise from north.
#[must_use]
pub fn spot_of(at: (f32, f32), heading: f32, dx: f32, dy: f32) -> (f32, f32) {
    use pyreal_primitives::num::math::{cosf, sinf};
    let h = heading.to_radians();
    let (s, c) = (sinf(h), cosf(h));
    (at.0 + dx * c + dy * s, at.1 + dy * c - dx * s)
}

/// How a marker `off` levels above the level shown (below where negative) is drawn: its opacity,
/// or `None` where it is left out. One level away is dimmed, two or more fainter still and only
/// with All Levels on; the selection is always drawn whole.
#[must_use]
pub fn marker_opacity(off: isize, all_levels: bool, selected: bool) -> Option<f32> {
    match off.unsigned_abs() {
        _ if selected => Some(1.0),
        0 => Some(1.0),
        1 => Some(0.55),
        _ if all_levels => Some(0.3),
        _ => None,
    }
}

/// The tooltip line for a marker `off` levels above the level shown (below where negative):
/// "One level up", "Two levels down"; `None` on the level shown.
#[must_use]
pub fn level_phrase(off: isize) -> Option<String> {
    const WORDS: [&str; 9] = [
        "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine",
    ];
    let n = off.unsigned_abs();
    let count = WORDS
        .get(n.checked_sub(1)?)
        .map_or_else(|| n.to_string(), |w| (*w).to_owned());
    let way = if off > 0 { "up" } else { "down" };
    Some(if n == 1 {
        format!("{count} level {way}")
    } else {
        format!("{count} levels {way}")
    })
}

/// A floor polygon's corners in landblock metres, its cell, and whether it is a ramp.
type Floor = (Vec<(f32, f32, f32)>, u16, bool);

/// The way up `poly` by its slope in landblock metres, longer the larger and steeper it is.
fn uphill(poly: &[(f32, f32, f32)]) -> (f32, f32) {
    let mut n = (0.0, 0.0, 0.0);
    for (i, a) in poly.iter().enumerate() {
        let b = poly[(i + 1) % poly.len()];
        n.0 += (a.1 - b.1) * (a.2 + b.2);
        n.1 += (a.2 - b.2) * (a.0 + b.0);
        n.2 += (a.0 - b.0) * (a.1 + b.1);
    }
    if n.2 < 0.0 {
        (n.0, n.1)
    } else {
        (-n.0, -n.1)
    }
}

/// `0..n` in groups, each holding those `joined` links to one another through the group.
fn groups(n: usize, joined: impl Fn(usize, usize) -> bool) -> Vec<Vec<usize>> {
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    let mut group: Vec<usize> = (0..n).collect();
    for i in 0..n {
        for j in i + 1..n {
            if joined(i, j) {
                let (a, b) = (root(&mut group, i), root(&mut group, j));
                group[a] = b;
            }
        }
    }
    let mut out: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..n {
        let r = root(&mut group, i);
        out.entry(r).or_default().push(i);
    }
    out.into_values().collect()
}

/// The stairs among `polys`: the ramps joined where they share a corner, each run that rises a
/// metre or more, a stair for each flight in it (its ramps that slope the same way).
fn stairs_of(polys: &[Floor]) -> Vec<Stair> {
    let ramps: Vec<&Vec<(f32, f32, f32)>> = polys.iter().filter(|p| p.2).map(|p| &p.0).collect();
    let near = |a: &(f32, f32, f32), b: &(f32, f32, f32)| {
        (a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05 && (a.2 - b.2).abs() < 0.05
    };
    let touch = |i: usize, j: usize| ramps[i].iter().any(|a| ramps[j].iter().any(|b| near(a, b)));
    let unit = |v: (f32, f32)| {
        let l = hypotf(v.0, v.1);
        (l > 1e-4).then(|| (v.0 / l, v.1 / l))
    };
    let ways: Vec<(f32, f32)> = ramps
        .iter()
        .map(|r| unit(uphill(r)).unwrap_or((0.0, 0.0)))
        .collect();
    let heights = |of: &[usize]| {
        of.iter()
            .flat_map(|i| ramps[*i].iter())
            .fold((f32::MAX, f32::MIN), |(lo, hi), p| {
                (lo.min(p.2), hi.max(p.2))
            })
    };
    let mut stairs = Vec::new();
    for run in groups(ramps.len(), touch) {
        let (low, high) = heights(&run);
        if high - low < 1.0 {
            continue;
        }
        // Within a run, ramps touching that slope within about 20 degrees of each other.
        let same_way = |a: usize, b: usize| {
            let (u, v) = (ways[run[a]], ways[run[b]]);
            touch(run[a], run[b]) && u.0 * v.0 + u.1 * v.1 > 0.94
        };
        for flight in groups(run.len(), same_way) {
            let flight: Vec<usize> = flight.into_iter().map(|i| run[i]).collect();
            let (foot_z, top_z) = heights(&flight);
            if top_z - foot_z < 0.25 {
                continue;
            }
            // The middle of the corners at height `z`, each counted once, and the way up the
            // ramps that reach it by their slope (split ramps agree; a diagonal doesn't count).
            let edge = |z: f32| {
                let mut at: Vec<(f32, f32)> = Vec::new();
                let mut rise = (0.0, 0.0);
                for r in flight.iter().map(|i| ramps[*i]) {
                    let on = |p: &&(f32, f32, f32)| (p.2 - z).abs() < 0.1;
                    if !r.iter().any(|p| on(&p)) {
                        continue;
                    }
                    for p in r.iter().filter(on) {
                        if !at
                            .iter()
                            .any(|q| (q.0 - p.0).abs() < 0.05 && (q.1 - p.1).abs() < 0.05)
                        {
                            at.push((p.0, p.1));
                        }
                    }
                    let up = uphill(r);
                    rise = (rise.0 + up.0, rise.1 + up.1);
                }
                #[allow(clippy::cast_precision_loss)] // LINT-OK: a few corners.
                let n = at.len().max(1) as f32;
                let mid = at
                    .iter()
                    .fold((0.0, 0.0), |m, p| (m.0 + p.0 / n, m.1 + p.1 / n));
                (mid, rise)
            };
            let ((foot_edge, rise_foot), (top_edge, rise_top)) = (edge(foot_z), edge(top_z));
            let across = (top_edge.0 - foot_edge.0, top_edge.1 - foot_edge.1);
            let straight = unit(across).unwrap_or((0.0, 1.0));
            let up_way = unit(rise_foot).unwrap_or(straight);
            let up_top = unit(rise_top).unwrap_or(straight);
            // In from each edge by a quarter of the flight, no more than a few steps.
            let inset = (hypotf(across.0, across.1) / 4.0).min(2.5);
            stairs.push(Stair {
                foot: (
                    foot_edge.0 + up_way.0 * inset,
                    foot_edge.1 + up_way.1 * inset,
                ),
                top: (top_edge.0 - up_top.0 * inset, top_edge.1 - up_top.1 * inset),
                up_way,
                down_way: (-up_top.0, -up_top.1),
                low,
                high,
            });
        }
    }
    stairs
}

/// The floors of the dungeon cell `start` (its low 16 bits) is in, of landblock `block`: every
/// cell its doorways reach inside the landblock. `None` where the landblock has no cells.
#[must_use]
pub fn read_floors(store: &RetailDatStore, block: u16, start: u16) -> Option<Floors> {
    use pyreal_primitives::frame::localtoglobal;
    use pyreal_world_data::env_cells::{physics_geometry, EnvCellLoader};
    let cells = EnvCellLoader::new().load_block(store, block);
    let by_id: HashMap<u16, &pyreal_world_data::env_cells::DecodedCell> = cells
        .iter()
        .map(|d| (u16::try_from(d.id.0 & 0xFFFF).unwrap_or(0), d))
        .collect();
    // The cells the start reaches through doorways that stay indoors, either way through each.
    let mut links: HashMap<u16, Vec<u16>> = HashMap::new();
    for (id, d) in &by_id {
        for p in &d.cell.portals {
            if p.other_cell_id != u32::MAX {
                if let Ok(next) = u16::try_from(p.other_cell_id & 0xFFFF) {
                    links.entry(*id).or_default().push(next);
                    links.entry(next).or_default().push(*id);
                }
            }
        }
    }
    let mut reached = BTreeSet::new();
    let mut queue = VecDeque::from([start]);
    while let Some(id) = queue.pop_front() {
        if !by_id.contains_key(&id) || !reached.insert(id) {
            continue;
        }
        queue.extend(links.get(&id).into_iter().flatten().copied());
    }
    if reached.is_empty() {
        return None;
    }
    let mut polys: Vec<Floor> = Vec::new();
    for id in &reached {
        let g = physics_geometry(by_id[id]);
        for poly in &g.physics_polygons {
            let pts: Vec<(f32, f32, f32)> = poly
                .vertices
                .iter()
                .map(|v| {
                    let w = localtoglobal(&g.frame, *v);
                    (w.x, w.y, w.z)
                })
                .collect();
            if pts.len() < 3 {
                continue;
            }
            let (a, b) = (
                (
                    pts[1].0 - pts[0].0,
                    pts[1].1 - pts[0].1,
                    pts[1].2 - pts[0].2,
                ),
                (
                    pts[2].0 - pts[0].0,
                    pts[2].1 - pts[0].1,
                    pts[2].2 - pts[0].2,
                ),
            );
            let n = (
                a.1 * b.2 - a.2 * b.1,
                a.2 * b.0 - a.0 * b.2,
                a.0 * b.1 - a.1 * b.0,
            );
            let len = (n.0 * n.0 + n.1 * n.1 + n.2 * n.2).sqrt().max(1e-6);
            let up = n.2 / len;
            if up >= FLOOR_UP {
                polys.push((pts, *id, up < FLAT_UP));
            }
        }
    }
    let mut low: BTreeMap<u16, f32> = BTreeMap::new();
    for (pts, cell, _) in &polys {
        let z = pts.iter().map(|p| p.2).fold(f32::MAX, f32::min);
        let e = low.entry(*cell).or_insert(z);
        *e = e.min(z);
    }
    let mut zs: Vec<f32> = low.values().copied().collect();
    zs.sort_by(f32::total_cmp);
    let mut levels: Vec<f32> = Vec::new();
    for z in zs {
        if levels.last().is_none_or(|l| z - l > LEVEL_GAP) {
            levels.push(z);
        }
    }
    let cell_level: HashMap<u16, usize> = low
        .iter()
        .map(|(c, z)| (*c, levels.iter().rposition(|l| z + 0.01 >= *l).unwrap_or(0)))
        .collect();
    let stairs = stairs_of(&polys);
    let mut bounds = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    let mut tris = Vec::new();
    for (pts, cell, ramp) in polys {
        let level = u8::try_from(cell_level.get(&cell).copied().unwrap_or(0)).unwrap_or(u8::MAX);
        for p in &pts {
            bounds = (
                bounds.0.min(p.0),
                bounds.1.min(p.1),
                bounds.2.max(p.0),
                bounds.3.max(p.1),
            );
        }
        for i in 1..pts.len() - 1 {
            tris.push(Tri {
                pts: [
                    (pts[0].0, pts[0].1),
                    (pts[i].0, pts[i].1),
                    (pts[i + 1].0, pts[i + 1].1),
                ],
                z: [pts[0].2, pts[i].2, pts[i + 1].2],
                cell,
                level,
                ramp,
            });
        }
    }
    Some(Floors {
        block,
        cells: reached,
        levels,
        tris,
        bounds,
        cell_level,
        stairs,
    })
}

/// How the picture is drawn: the level whole, the others behind it, and which rooms are lit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub level: usize,
    /// Every level behind it, rather than the one above and the one below alone.
    pub all_levels: bool,
    /// Every room lit, rather than those walked through.
    pub all_lit: bool,
}

/// How strongly the levels next to the one shown are drawn behind it, and those beyond.
pub const NEAR_LEVEL: f32 = 0.10;
pub const FAR_LEVEL: f32 = 0.06;

/// The picture of `floors` drawn as `look` says, the rooms `walked` lit: BGRA, its side as
/// [`Floors::scale`] gives it. The other levels are drawn lit and faint, so their walls and ramps
/// show, nearer ones over farther.
#[must_use]
pub fn picture(floors: &Floors, look: Look, walked: &BTreeSet<u16>) -> Image {
    let (_, (w, h)) = floors.scale();
    let grid = floors.grid();
    let mut px = vec![0u8; w * h * 4];
    let mut behind: Vec<usize> = (0..grid.len())
        .filter(|l| *l != look.level && (look.all_levels || l.abs_diff(look.level) == 1))
        .collect();
    behind.sort_by_key(|l| std::cmp::Reverse(l.abs_diff(look.level)));
    for lvl in behind {
        let opacity = if lvl.abs_diff(look.level) == 1 {
            NEAR_LEVEL
        } else {
            FAR_LEVEL
        };
        whole_level(&mut px, &grid[lvl], (w, h), opacity, |_| true);
    }
    if let Some(g) = grid.get(look.level) {
        whole_level(&mut px, g, (w, h), 1.0, |c| {
            look.all_lit || walked.contains(&c)
        });
    }
    image_of(w, h, px)
}

/// `c` (red, green, blue and opacity) laid over pixel `i` of `px`.
fn put(px: &mut [u8], i: usize, c: [u8; 4]) {
    let a = f32::from(c[3]) / 255.0;
    for k in 0..3 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: a channel.
        {
            px[i * 4 + k] = (f32::from(px[i * 4 + k]) * (1.0 - a) + f32::from(c[2 - k]) * a) as u8;
        }
    }
    px[i * 4 + 3] = px[i * 4 + 3].max(c[3]);
}

/// One level's rooms with their walls and ramps, `opacity` of the whole, the rooms `lit` lit.
fn whole_level(
    px: &mut [u8],
    g: &[(u16, bool)],
    (w, h): (usize, usize),
    opacity: f32,
    lit: impl Fn(u16) -> bool,
) {
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let (c, ramp) = g[i];
            if c == 0 {
                continue;
            }
            let empty = |dx: isize, dy: isize| {
                let (nx, ny) = (x.checked_add_signed(dx), y.checked_add_signed(dy));
                match (nx, ny) {
                    (Some(nx), Some(ny)) if nx < w && ny < h => g[ny * w + nx].0 == 0,
                    _ => true,
                }
            };
            let edge = empty(0, 1) || empty(1, 0) || empty(0, -1) || empty(-1, 0);
            let mut colour: [u8; 4] = match (edge, ramp, lit(c)) {
                (true, _, true) => [236, 222, 184, 255],
                (true, _, false) => [150, 140, 118, 255],
                (false, true, true) => [176, 142, 96, 240],
                (false, true, false) => [104, 88, 66, 220],
                (false, false, true) => [146, 132, 104, 235],
                (false, false, false) => [82, 76, 66, 215],
            };
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            // LINT-OK: a channel.
            {
                colour[3] = (f32::from(colour[3]) * opacity) as u8;
            }
            if opacity < 1.0 {
                // The colour as it is: mixed into the empty picture as well as drawn faint, it
                // would be too dark to see.
                px[i * 4..i * 4 + 4].copy_from_slice(&[colour[2], colour[1], colour[0], colour[3]]);
            } else {
                put(px, i, colour);
            }
        }
    }
}

fn image_of(w: usize, h: usize, bgra: Vec<u8>) -> Image {
    Image {
        width: u32::try_from(w).unwrap_or(0),
        height: u32::try_from(h).unwrap_or(0),
        bgra,
    }
}

/// The part of `floors`' picture `image` round `(x, y)` (landblock metres) on a radar of
/// `radius` pixels reaching `range` metres, north up and cut round.
#[must_use]
pub fn round(floors: &Floors, image: &Image, (x, y): (f32, f32), range: f32, radius: f32) -> Image {
    let (ppm, _) = floors.scale();
    let origin = floors.origin();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: hundreds.
    let side = (2.0 * radius).ceil().max(2.0) as usize;
    #[allow(clippy::cast_precision_loss)] // LINT-OK: hundreds of pixels.
    let half = side as f32 / 2.0;
    let (iw, ih) = (image.width as usize, image.height as usize);
    let mut bgra = vec![0u8; side * side * 4];
    for row in 0..side {
        for col in 0..side {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: hundreds of pixels.
            let (px, py) = (col as f32 + 0.5 - half, row as f32 + 0.5 - half);
            if pyreal_primitives::num::math::hypotf(px, py) > half {
                continue;
            }
            let (mx, my) = (x + px / half * range, y - py / half * range);
            let (fx, fy) = ((mx - origin.0) * ppm, (origin.1 - my) * ppm);
            if fx < 0.0 || fy < 0.0 {
                continue;
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: pixels.
            let (ix, iy) = (fx as usize, fy as usize);
            if ix >= iw || iy >= ih {
                continue;
            }
            let (from, to) = ((iy * iw + ix) * 4, (row * side + col) * 4);
            bgra[to..to + 4].copy_from_slice(&image.bgra[from..from + 4]);
        }
    }
    Image {
        width: u32::try_from(side).unwrap_or(0),
        height: u32::try_from(side).unwrap_or(0),
        bgra,
    }
}

/// Teleport Here's line, or why there is none.
pub type TeleportLine = Result<String, &'static str>;

/// The dungeon map's state across frames: the floors read, the rooms walked, and the view.
#[derive(Debug, Default)]
pub struct DungeonMap {
    /// The floors being read, of which landblock.
    job: Option<(u16, std::thread::JoinHandle<Option<Floors>>)>,
    pub floors: Option<Arc<Floors>>,
    /// A landblock whose floors could not be read, not to be tried again.
    failed: Option<u16>,
    /// The rooms walked through, by landblock, and where they are kept.
    walked: BTreeMap<u16, BTreeSet<u16>>,
    path: Option<PathBuf>,
    kept_for: Option<String>,
    unsaved: bool,
    saved_at: f64,
    /// Whether the player was in a dungeon last frame, and in which landblock.
    was_in: bool,
    was_block: Option<u16>,
    /// The Map window shows the dungeon, rather than the world.
    pub showing: bool,
    /// Where the Map's Dungeon tab looks, and what it shows.
    pub sight: super::dungeon_view::Sight,
    pub shows: super::dungeon_view::Shows,
    /// Where the pointer was while it drags the Map's picture.
    pub drag: Option<(f32, f32)>,
    /// The Map's picture turned to the player's heading.
    pub turned: super::dungeon_view::Turned,
    /// The Dungeon tab's controls drawn this frame by name, and the route's steps drawn by
    /// number and where, for tests.
    pub controls: Vec<(&'static str, crate::draw::Rect)>,
    pub steps: Vec<(u64, (f32, f32))>,
    /// The player's corpses' stones drawn on the Dungeon tab this frame, the oldest first.
    pub corpse_stones: Vec<crate::draw::Rect>,
    /// An administrator's right-click menu on the Dungeon tab: where it opened, and Teleport
    /// Here's line or why it has none; its row as drawn this frame, and why it is greyed.
    pub menu: Option<((f32, f32), TeleportLine)>,
    pub menu_row: Option<(crate::draw::Rect, Option<&'static str>)>,
    /// The pictures drawn, of which part of which landblock and how, newest last: the maps' and
    /// the radar's.
    drawn: Vec<(String, (u16, u16), Look, usize)>,
    serial: u64,
}

/// How many pictures are kept: the Map's, the Dungeon Map's, the radar's and one changing.
const KEPT: usize = 4;

impl DungeonMap {
    /// Keep up with the frame: read the floors of a dungeon the player enters, open the Map on it
    /// the first time, and note the room the player is in.
    pub fn follow(
        &mut self,
        state: &crate::ui::game::GameState,
        art: &crate::art::Art,
        dir: Option<&std::path::Path>,
        who: &str,
        time: f64,
    ) {
        use crate::art::AcArt as _;
        self.load_for(dir, who);
        let inside = state.in_dungeon && state.allows_feature(FEATURE);
        let Some(cell) = state.cell.filter(|_| inside) else {
            if self.was_in {
                self.save();
            }
            self.was_in = false;
            self.was_block = None;
            self.showing = false;
            return;
        };
        let (block, room) = (
            u16::try_from(cell >> 16).unwrap_or(0),
            u16::try_from(cell & 0xFFFF).unwrap_or(0),
        );
        if room < 0x0100 {
            return;
        }
        if !self.was_in {
            self.showing = true;
            self.sight.level = None;
            self.sight.centre = None;
        }
        // A portal to another dungeon, or to a part of this one its doorways don't reach: the
        // level and view chosen were the last part's, and its floors are read anew.
        let elsewhere = self
            .floors
            .as_ref()
            .is_some_and(|f| f.block == block && !f.has(room));
        if elsewhere {
            self.floors = None;
        }
        if self.was_block != Some(block) || elsewhere {
            self.sight.level = None;
            self.sight.centre = None;
            self.drag = None;
        }
        self.was_in = true;
        self.was_block = Some(block);
        if self.walked.entry(block).or_default().insert(room) {
            self.unsaved = true;
        }
        if self.unsaved && time - self.saved_at > 10.0 {
            self.save();
            self.saved_at = time;
        }
        let have = self
            .floors
            .as_ref()
            .is_some_and(|f| f.block == block && f.has(room));
        if let Some((b, job)) = &self.job {
            if job.is_finished() {
                let b = *b;
                if let Some((_, job)) = self.job.take() {
                    match job.join().ok().flatten() {
                        // Read for a part the player has portaled out of.
                        Some(f) if f.block == block && !f.has(room) => {}
                        Some(f) => self.floors = Some(Arc::new(f)),
                        None => self.failed = Some(b),
                    }
                }
            }
        } else if !have && self.failed != Some(block) {
            if let Some(store) = art.ac_data() {
                self.job = Some((
                    block,
                    std::thread::spawn(move || read_floors(&store, block, room)),
                ));
            }
        }
    }

    /// How many pictures have been drawn: a new one changes it.
    #[must_use]
    pub const fn pictures(&self) -> u64 {
        self.serial
    }

    /// The rooms walked through in landblock `block`.
    #[must_use]
    pub fn walked(&self, block: u16) -> Option<&BTreeSet<u16>> {
        self.walked.get(&block)
    }

    /// The level the Map shows where the player stands in `cell` at height `z`.
    #[must_use]
    pub fn level_shown(&self, cell: Option<u32>, z: f32) -> usize {
        let Some(f) = &self.floors else { return 0 };
        self.sight.level_shown(f, self.level_of_player(cell, z))
    }

    /// The level the player stands on, in `cell` at height `z`, whatever level the map shows.
    #[must_use]
    pub fn level_of_player(&self, cell: Option<u32>, z: f32) -> usize {
        self.floors.as_ref().map_or(0, |f| {
            f.level_of(
                cell.map_or(0, |c| u16::try_from(c & 0xFFFF).unwrap_or(0)),
                z,
            )
        })
    }

    /// The picture as `look` draws it, kept by the art while it is one of the last few wanted.
    pub fn picture_sprite(
        &mut self,
        art: &crate::art::Art,
        look: Look,
    ) -> Option<crate::art::Sprite> {
        let floors = Arc::clone(self.floors.as_ref()?);
        let walked = self.walked.get(&floors.block).cloned().unwrap_or_default();
        let wanted = (floors.part(), look, walked.len());
        let at = match self
            .drawn
            .iter()
            .position(|(_, b, l, n)| (*b, *l, *n) == wanted)
        {
            Some(at) => at,
            None => {
                if self.drawn.len() >= KEPT {
                    let (key, ..) = self.drawn.remove(0);
                    art.let_go(&key);
                }
                self.serial += 1;
                let key = format!("dungeon.picture.{}", self.serial);
                let image = picture(&floors, look, &walked);
                art.cached(&key, || Some(image));
                self.drawn.push((key, floors.part(), look, walked.len()));
                self.drawn.len() - 1
            }
        };
        let (key, ..) = self.drawn.get(at)?;
        art.cached(key, || None)
    }

    fn load_for(&mut self, dir: Option<&std::path::Path>, who: &str) {
        if who.is_empty() || self.kept_for.as_deref() == Some(who) {
            return;
        }
        self.save();
        self.path = dir.map(|d| d.join(file_name(who)));
        self.walked = self
            .path
            .as_ref()
            .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok())
            .map(|t| parse(&t))
            .unwrap_or_default();
        self.kept_for = Some(who.to_owned());
        self.unsaved = false;
    }

    fn save(&mut self) {
        if !self.unsaved {
            return;
        }
        self.unsaved = false;
        if let Some(path) = &self.path {
            if let Err(e) = std::fs::write(path, to_text(&self.walked)) {
                tracing::warn!("the dungeon rooms walked were not kept: {e}");
            }
        }
    }
}

/// The file a character's walked rooms are kept in.
#[must_use]
pub fn file_name(who: &str) -> String {
    let safe: String = who
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("horizon-dungeon-rooms-{safe}.txt")
}

/// The walked rooms' file: a line a landblock, its id and its rooms in hex.
#[must_use]
pub fn to_text(walked: &BTreeMap<u16, BTreeSet<u16>>) -> String {
    walked
        .iter()
        .map(|(b, rooms)| {
            let rooms: Vec<String> = rooms.iter().map(|r| format!("{r:04X}")).collect();
            format!("{b:04X} {}\n", rooms.join(" "))
        })
        .collect()
}

/// The walked rooms a file holds; lines it cannot read are passed over.
#[must_use]
pub fn parse(text: &str) -> BTreeMap<u16, BTreeSet<u16>> {
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let block = u16::from_str_radix(words.next()?, 16).ok()?;
            Some((
                block,
                words
                    .filter_map(|w| u16::from_str_radix(w, 16).ok())
                    .collect(),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_walked_rooms_read_back_as_they_were_kept() {
        let mut walked = BTreeMap::new();
        walked.insert(0x01F6, BTreeSet::from([0x0100, 0x0123]));
        walked.insert(0x0083, BTreeSet::from([0x0150]));
        assert_eq!(parse(&to_text(&walked)), walked);
        assert_eq!(
            parse("zz 0100\n01F6 0100 nope\n"),
            BTreeMap::from([(0x01F6, BTreeSet::from([0x0100]))])
        );
    }

    #[test]
    fn a_square_room_over_another_is_two_levels_its_floor_lit_once_walked() {
        let square = |z: f32, cell: u16, level: u8| {
            [
                Tri {
                    pts: [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)],
                    z: [z; 3],
                    cell,
                    level,
                    ramp: false,
                },
                Tri {
                    pts: [(0.0, 0.0), (10.0, 10.0), (0.0, 10.0)],
                    z: [z; 3],
                    cell,
                    level,
                    ramp: false,
                },
            ]
            .map(|t| (t, z))
        };
        let tris: Vec<Tri> = square(0.0, 0x100, 0)
            .into_iter()
            .chain(square(6.0, 0x101, 1))
            .map(|(t, _)| t)
            .collect();
        let floors = Floors {
            block: 1,
            cells: BTreeSet::from([0x100, 0x101]),
            levels: vec![0.0, 6.0],
            tris,
            bounds: (0.0, 0.0, 10.0, 10.0),
            cell_level: HashMap::from([(0x100, 0), (0x101, 1)]),
            stairs: Vec::new(),
        };
        assert_eq!(floors.level_of(0x101, 6.0), 1);
        assert_eq!(floors.level_of(0x999, 7.0), 1);
        let (ppm, (w, h)) = floors.scale();
        assert_eq!(ppm, MOST_PER_METRE);
        assert_eq!((w, h), (108, 108));
        let look = Look {
            level: 0,
            all_levels: false,
            all_lit: false,
        };
        let dark = picture(&floors, look, &BTreeSet::new());
        let lit = picture(&floors, look, &BTreeSet::from([0x100]));
        let middle = (54 * w + 54) * 4;
        // A room not walked is dark, walked it is lit; outside the room nothing is drawn.
        assert!(lit.bgra[middle] > dark.bgra[middle]);
        assert_eq!(lit.bgra[3], 0);
    }

    /// Three square rooms stacked 6 m apart, and a fourth room on the bottom level beside them
    /// with nothing over it.
    fn stacked() -> Floors {
        let square = |(x0, x1): (f32, f32), cell: u16, level: u8| {
            [
                [(x0, 0.0), (x1, 0.0), (x1, 10.0)],
                [(x0, 0.0), (x1, 10.0), (x0, 10.0)],
            ]
            .map(|pts| Tri {
                pts,
                z: [6.0 * f32::from(level); 3],
                cell,
                level,
                ramp: false,
            })
        };
        let tris = [
            square((0.0, 10.0), 0x100, 0),
            square((0.0, 10.0), 0x101, 1),
            square((0.0, 10.0), 0x102, 2),
            square((10.0, 20.0), 0x103, 0),
        ]
        .concat();
        Floors {
            block: 1,
            cells: BTreeSet::from([0x100, 0x101, 0x102, 0x103]),
            levels: vec![0.0, 6.0, 12.0],
            tris,
            bounds: (0.0, 0.0, 20.0, 10.0),
            cell_level: HashMap::from([(0x100, 0), (0x101, 1), (0x102, 2), (0x103, 0)]),
            stairs: Vec::new(),
        }
    }

    #[test]
    fn a_marker_ahead_of_a_player_facing_east_stands_east_on_the_floor_there() {
        let near =
            |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1e-4 && (a.1 - b.1).abs() < 1e-4;
        assert!(near(spot_of((5.0, 5.0), 0.0, 2.0, 10.0), (7.0, 15.0)));
        assert!(near(spot_of((5.0, 5.0), 90.0, 0.0, 10.0), (15.0, 5.0)));
        assert!(near(spot_of((5.0, 5.0), 90.0, 3.0, 0.0), (5.0, 2.0)));
        // Only the bottom level has floor to the east, so a marker there up high is on it.
        let floors = stacked();
        let spot = spot_of((5.0, 5.0), 90.0, 0.0, 10.0);
        assert_eq!(floors.level_at(spot, 9.0), 0);
    }

    #[test]
    fn another_dungeon_s_picture_is_drawn_anew_and_its_level_is_not_carried_over() {
        let art = crate::art::Art::new(Arc::new(crate::pieces::Pieces::built_in()));
        let look = Look {
            level: 0,
            all_levels: false,
            all_lit: false,
        };
        let mut map = DungeonMap {
            floors: Some(Arc::new(stacked())),
            ..DungeonMap::default()
        };
        map.walked.insert(1, BTreeSet::from([0x100]));
        map.picture_sprite(&art, look);
        let mut other = stacked();
        other.block = 2;
        map.floors = Some(Arc::new(other));
        map.walked.insert(2, BTreeSet::from([0x100]));
        map.picture_sprite(&art, look);
        assert_eq!(map.pictures(), 2);

        // A level chosen past the last of a smaller dungeon is shown as its top.
        let mut one = stacked();
        one.levels.truncate(1);
        map.floors = Some(Arc::new(one));
        map.sight.level = Some(2);
        assert_eq!(map.level_shown(None, 0.0), 0);

        // A portal straight from one dungeon to another follows the player again.
        let mut state = crate::ui::game::GameState {
            in_world: true,
            in_dungeon: true,
            cell: Some(1 << 16 | 0x0100),
            ..Default::default()
        };
        map.follow(&state, &art, None, "", 0.0);
        map.sight.level = Some(2);
        map.sight.centre = Some((1.0, 1.0));
        map.follow(&state, &art, None, "", 0.0);
        assert_eq!(map.sight.level, Some(2));
        state.cell = Some(2 << 16 | 0x0100);
        map.follow(&state, &art, None, "", 0.0);
        assert_eq!((map.sight.level, map.sight.centre), (None, None));
    }

    #[test]
    fn a_portal_to_a_part_of_the_dungeon_its_doorways_do_not_reach_reads_that_part_anew() {
        let art = crate::art::Art::new(Arc::new(crate::pieces::Pieces::built_in()));
        let look = Look {
            level: 0,
            all_levels: false,
            all_lit: true,
        };
        let mut map = DungeonMap {
            floors: Some(Arc::new(stacked())),
            ..DungeonMap::default()
        };
        let mut state = crate::ui::game::GameState {
            in_world: true,
            in_dungeon: true,
            cell: Some(1 << 16 | 0x0101),
            ..Default::default()
        };
        map.follow(&state, &art, None, "", 0.0);
        map.sight.level = Some(2);
        map.sight.centre = Some((1.0, 1.0));
        // A room of the part read keeps its floors and the view chosen.
        state.cell = Some(1 << 16 | 0x0103);
        map.follow(&state, &art, None, "", 0.0);
        assert!(map.floors.is_some());
        assert_eq!(map.sight.level, Some(2));
        // A room of the same landblock outside it lets them go and follows the player again.
        state.cell = Some(1 << 16 | 0x01F6);
        map.follow(&state, &art, None, "", 0.0);
        assert!(map.floors.is_none());
        assert_eq!((map.sight.level, map.sight.centre), (None, None));
        // The other part's picture is drawn anew, though the landblock, look and rooms walked
        // are the same.
        map.floors = Some(Arc::new(stacked()));
        map.picture_sprite(&art, look);
        map.floors = Some(Arc::new(Floors::of_rooms(
            1,
            &[(0x01F6, (0.0, 0.0, 10.0, 10.0), 0.0)],
        )));
        map.picture_sprite(&art, look);
        assert_eq!(map.pictures(), 2);
        map.follow(&state, &art, None, "", 0.0);
        assert!(map.floors.as_ref().is_some_and(|f| f.has(0x01F6)));
    }

    #[test]
    fn a_marker_s_level_is_the_floor_it_stands_on_above_below_or_on_the_player_s() {
        let floors = stacked();
        let player = floors.level_of(0x101, 6.0);
        assert_eq!(player, 1);
        let off = |at: (f32, f32), z: f32| {
            isize::try_from(floors.level_at(at, z)).unwrap() - isize::try_from(player).unwrap()
        };
        // On the player's level, standing or a little under its floor.
        assert_eq!(off((5.0, 5.0), 6.0), 0);
        assert_eq!(off((5.0, 5.0), 5.5), 0);
        // Above and below, by the same bands as the rooms.
        assert_eq!(off((5.0, 5.0), 12.2), 1);
        assert_eq!(off((5.0, 5.0), 0.3), -1);
        // Up high where only the bottom level has floor is still the bottom level.
        assert_eq!(off((15.0, 5.0), 9.0), -1);
        // Off every floor it falls back to the heights alone.
        assert_eq!(off((50.0, 50.0), 12.0), 1);
    }

    #[test]
    fn a_level_s_floor_gives_its_height_and_the_levels_behind_are_drawn_fainter_farther_off() {
        let floors = stacked();
        assert_eq!(floors.floor_z(1, (5.0, 5.0)), Some(6.0));
        assert_eq!(floors.floor_z(0, (15.0, 5.0)), Some(0.0));
        assert_eq!(floors.floor_z(1, (15.0, 5.0)), None);
        let (ppm, (w, _)) = floors.scale();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let alpha = |image: &Image, x: f32| {
            let origin = floors.origin();
            let (px, py) = ((x - origin.0) * ppm, (origin.1 - 5.0) * ppm);
            image.bgra[(py as usize * w + px as usize) * 4 + 3]
        };
        let none = BTreeSet::new();
        // The room beside the stack is on the bottom level alone.
        let look = |level, all_levels| Look {
            level,
            all_levels,
            all_lit: false,
        };
        // The room beside the stack is on the bottom level, two below the top.
        let top = picture(&floors, look(2, false), &none);
        assert_eq!(alpha(&top, 15.0), 0, "two levels down is left out");
        assert!(alpha(&top, 5.0) > 200, "the level shown is drawn whole");
        let all = picture(&floors, look(2, true), &none);
        let far = alpha(&all, 15.0);
        assert!(far > 0 && far < 40, "faint with all levels: {far}");
        let middle = picture(&floors, look(1, false), &none);
        let near = alpha(&middle, 15.0);
        assert!(
            near > far && near < 60,
            "the level next to it a little less faint: {near}"
        );
    }

    #[test]
    fn a_square_ramp_cut_corner_to_corner_still_runs_the_way_it_slopes() {
        // Rising 4 m to the east over 8 m, as two triangles across its diagonal.
        let (sw, se, ne, nw) = (
            (0.0, 0.0, 0.0),
            (8.0, 0.0, 4.0),
            (8.0, 8.0, 4.0),
            (0.0, 8.0, 0.0),
        );
        let polys: Vec<Floor> = vec![
            (vec![sw, se, ne], 0x104, true),
            (vec![sw, ne, nw], 0x104, true),
        ];
        let stairs = stairs_of(&polys);
        assert_eq!(stairs.len(), 1, "{stairs:?}");
        let s = stairs[0];
        let near =
            |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1e-4 && (a.1 - b.1).abs() < 1e-4;
        assert!(
            near(s.up_way, (1.0, 0.0)) && near(s.down_way, (-1.0, 0.0)),
            "{s:?}"
        );
        assert!(near(s.foot, (2.0, 4.0)) && near(s.top, (6.0, 4.0)), "{s:?}");
    }

    #[test]
    fn an_l_of_two_flights_meeting_at_a_landing_is_two_stairs_each_its_own_way() {
        // East from 0 m to 3 m, then from the landing's far corner south to 6 m.
        let polys: Vec<Floor> = vec![
            (
                vec![
                    (3.0, 0.0, 3.0),
                    (0.0, 0.0, 0.0),
                    (0.0, -3.0, 0.0),
                    (3.0, -3.0, 3.0),
                ],
                0x14a,
                true,
            ),
            (
                vec![
                    (6.0, -3.0, 3.0),
                    (3.0, -3.0, 3.0),
                    (3.0, -6.0, 6.0),
                    (6.0, -6.0, 6.0),
                ],
                0x14b,
                true,
            ),
        ];
        let stairs = stairs_of(&polys);
        assert_eq!(stairs.len(), 2, "{stairs:?}");
        let ways: Vec<_> = stairs.iter().map(|s| s.up_way).collect();
        assert!(
            ways.contains(&(1.0, 0.0)) && ways.contains(&(0.0, -1.0)),
            "{ways:?}"
        );
        assert!(
            stairs.iter().all(|s| (s.low, s.high) == (0.0, 6.0)),
            "one run's levels"
        );
    }

    #[test]
    fn a_flight_of_ramps_is_one_stair_up_from_its_foot_and_down_from_its_top() {
        // Two ramps meeting halfway, rising from 0 m to 6 m, and a short slope on the floor.
        let ramp = |x0: f32, z0: f32, z1: f32| -> Floor {
            (
                vec![
                    (x0, 0.0, z0),
                    (x0 + 5.0, 0.0, z1),
                    (x0 + 5.0, 3.0, z1),
                    (x0, 3.0, z0),
                ],
                0x104,
                true,
            )
        };
        let polys = vec![
            ramp(0.0, 0.0, 3.0),
            ramp(5.0, 3.0, 6.0),
            ramp(30.0, 0.0, 0.5),
            (
                vec![(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (1.0, 1.0, 0.0)],
                0x100,
                false,
            ),
        ];
        let stairs = stairs_of(&polys);
        assert_eq!(stairs.len(), 1, "{stairs:?}");
        assert_eq!((stairs[0].low, stairs[0].high), (0.0, 6.0));
        // Stepped onto a quarter of the way in from each end, running east.
        assert_eq!((stairs[0].foot, stairs[0].top), ((2.5, 1.5), (7.5, 1.5)));
        assert_eq!(
            (stairs[0].up_way, stairs[0].down_way),
            ((1.0, 0.0), (-1.0, 0.0))
        );
        let mut floors = stacked();
        floors.stairs = stairs;
        let way = |level| {
            floors
                .stairs_from(level)
                .iter()
                .map(|s| s.1)
                .collect::<Vec<_>>()
        };
        assert_eq!(way(0), [true]);
        assert_eq!(way(1), [false]);
        assert!(way(2).is_empty());
    }

    /// The stairs' signs are drawn and named under the pointer, unless Stairs is unticked under
    /// Marker Visibility while it is Custom.
    #[test]
    fn stairs_are_drawn_unless_marker_visibility_leaves_them_out() {
        use crate::ui::awareness::{MarkerVisibility, Settings, STAIRS};
        use crate::ui::dungeon_view as dv;
        let ramp = |x0: f32, z0: f32, z1: f32| {
            (
                vec![
                    (x0, 0.0, z0),
                    (x0 + 5.0, 0.0, z1),
                    (x0 + 5.0, 3.0, z1),
                    (x0, 3.0, z0),
                ],
                0x104,
                true,
            )
        };
        let polys = vec![ramp(0.0, 0.0, 3.0), ramp(5.0, 3.0, 6.0)];
        let mut floors = stacked();
        floors.stairs = stairs_of(&polys);
        let stair = floors.stairs[0];
        let area = crate::draw::Rect::new(0.0, 0.0, 400.0, 400.0);
        let view = dv::View::of(&floors, area, stair.foot, 4.0, 0.0);
        let at = view.on(stair.foot);
        let scene = dv::Scene {
            floors: &floors,
            view,
            area,
            level: 0,
            player: 0,
            shows: dv::Shows::default(),
            k: 1.0,
            pointer: Some(at),
        };
        let art = crate::art::Art::empty();
        let mut list = crate::draw::DrawList::default();
        let mut draw = |shown: Settings| {
            list.quads.clear();
            let mut p = crate::ui::paint::Painter {
                list: &mut list,
                art: &art,
                scale: 1.0,
                screen: (400.0, 400.0),
                fade: 1.0,
            };
            let named = dv::stairs(&mut p, &scene, shown);
            (named, list.quads.len())
        };
        let (named, drawn) = draw(Settings::default());
        assert_eq!(named.as_deref(), Some("Stairs up"));
        assert!(drawn > 0, "the sign");
        let mut off = Settings::default();
        assert!(off.set(STAIRS.1, "false"));
        assert_eq!(draw(off), (None, 0), "left out under Custom");
        off.marker_visibility = Some(MarkerVisibility::All);
        assert!(draw(off).1 > 0, "All shows them");
    }

    #[test]
    fn markers_on_other_levels_are_dimmed_and_farther_ones_shown_only_with_all_levels() {
        assert_eq!(marker_opacity(0, false, false), Some(1.0));
        assert_eq!(marker_opacity(1, false, false), Some(0.55));
        assert_eq!(marker_opacity(-1, false, false), Some(0.55));
        assert_eq!(marker_opacity(2, false, false), None);
        assert_eq!(marker_opacity(-3, true, false), Some(0.3));
        // The selection stays whole however far it is.
        assert_eq!(marker_opacity(-1, false, true), Some(1.0));
        assert_eq!(marker_opacity(4, false, true), Some(1.0));
    }

    #[test]
    fn the_tooltip_names_a_marker_s_level_in_words() {
        assert_eq!(level_phrase(0), None);
        assert_eq!(level_phrase(1).as_deref(), Some("One level up"));
        assert_eq!(level_phrase(-1).as_deref(), Some("One level down"));
        assert_eq!(level_phrase(2).as_deref(), Some("Two levels up"));
        assert_eq!(level_phrase(-3).as_deref(), Some("Three levels down"));
        assert_eq!(level_phrase(12).as_deref(), Some("12 levels up"));
    }
}
