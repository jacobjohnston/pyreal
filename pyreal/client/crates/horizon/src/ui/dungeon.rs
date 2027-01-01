//! The dungeon map: the floors of the dungeon the player is in, from its cells in the data, by
//! level. The cells the player's cell reaches through its doorways are read off the frame
//! ([`read_floors`]); each floor polygon facing up is a floor, and the cells fall into levels by
//! the height of their lowest floor. The rooms the player has walked through are kept per
//! character, and the rest is under fog until then, or drawn too with Spoilers on.
//! `dungeon_paint` paints a level, `dungeon_marks` marks what stands on it, and the maps draw
//! both through [`super::dungeon_view`].

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use pyreal_dat::RetailDatStore;
use pyreal_primitives::num::math::hypotf;

use super::dungeon_paint::Painted;
use crate::art::Image;

/// The world policy's key for the dungeon map, on the Map and under the radar.
pub const FEATURE: &str = "dungeon_map";

/// How steep a polygon may face and still be a floor: the normal's upward part.
pub(super) const FLOOR_UP: f32 = 0.6;
/// Below this a floor is a ramp.
pub(super) const FLAT_UP: f32 = 0.98;
/// How far apart in height two cells' floors stand to be on different levels, in metres.
const LEVEL_GAP: f32 = 4.0;
/// The most pixels a metre the picture is drawn at, and the most pixels to its side.
pub(super) const MOST_PER_METRE: f32 = 6.0;
const MOST_SIDE: f32 = 1600.0;
/// The rock drawn past the floors on each side, in metres.
const MARGIN: f32 = 8.0;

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
    /// The bridges whose level is not their room's: the room, their heights and their level.
    bridges: Vec<(u16, (f32, f32), usize)>,
    /// The stairs: each flight of a run of ramps that rises a metre or more.
    pub stairs: Vec<Stair>,
    /// The ways between its cells.
    doorways: Vec<Doorway>,
    /// The rooms' ground and what stands in them, as they are painted.
    pub(super) rooms: super::dungeon_paint::Rooms,
    quick: Quick,
}

/// What the floors are looked up by each frame, made the first time it is asked for.
#[derive(Debug, Default)]
struct Quick {
    tiles: OnceLock<Tiles>,
    /// The ways out of each cell.
    ways: OnceLock<HashMap<u16, Vec<Doorway>>>,
    boxes: OnceLock<Vec<(u16, [f32; 4])>>,
}

/// The side of a tile, in metres.
const TILE: f32 = 5.0;

/// The floor triangles over each tile of the ground.
#[derive(Debug)]
struct Tiles {
    corner: (f32, f32),
    wide: usize,
    over: Vec<Vec<u32>>,
}

impl Tiles {
    fn new(tris: &[Tri]) -> Self {
        // A hair round each triangle, for a spot on its edge.
        let edges = |t: &Tri| {
            t.pts.iter().fold(
                (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
                |(w, s, e, n), p| {
                    let hair = 0.05;
                    (
                        w.min(p.0 - hair),
                        s.min(p.1 - hair),
                        e.max(p.0 + hair),
                        n.max(p.1 + hair),
                    )
                },
            )
        };
        let all = tris
            .iter()
            .map(edges)
            .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
            .unwrap_or((0.0, 0.0, 0.0, 0.0));
        let corner = (all.0, all.1);
        let (wide, high) = (
            tile(all.2 - all.0).unwrap_or(0) + 1,
            tile(all.3 - all.1).unwrap_or(0) + 1,
        );
        let mut over = vec![Vec::new(); wide * high];
        for (i, t) in (0u32..).zip(tris) {
            let (w, s, e, n) = edges(t);
            let at = |v: f32, from: f32| tile(v - from).unwrap_or(0);
            for y in at(s, corner.1)..=at(n, corner.1) {
                for x in at(w, corner.0)..=at(e, corner.0) {
                    over[y * wide + x].push(i);
                }
            }
        }
        Self { corner, wide, over }
    }

    /// The triangles that may be over `(x, y)`, in their order.
    fn at(&self, (x, y): (f32, f32)) -> &[u32] {
        let spot = tile(x - self.corner.0).zip(tile(y - self.corner.1));
        spot.filter(|(x, _)| *x < self.wide)
            .and_then(|(x, y)| self.over.get(y * self.wide + x))
            .map_or(&[], Vec::as_slice)
    }
}

/// Which tile `along` metres from the first's edge is in; none before it.
fn tile(along: f32) -> Option<usize> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: some hundreds.
    (along >= 0.0).then(|| (along / TILE) as usize)
}

/// A way from one cell to another: a doorway, or what moves whoever steps on it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Doorway {
    pub from: u16,
    pub to: u16,
    /// Where it is left by, and where it comes out: the same spot for a doorway.
    pub at: (f32, f32),
    pub out: (f32, f32),
    /// How wide it is, in metres.
    pub wide: f32,
    /// It leads one way alone.
    pub one_way: bool,
}

/// The rooms explored: those walked through with what is open to them, and the rooms past their
/// doorways, seen a little way in.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Seen {
    pub rooms: BTreeSet<u16>,
    pub past: BTreeSet<u16>,
}

/// A doorway at least this wide joins two cells into one room, in metres.
const ONE_ROOM: f32 = 7.0;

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

    /// How many rooms were read.
    #[must_use]
    pub fn rooms(&self) -> usize {
        self.cells.len()
    }

    /// The level of the cell `cell`, where it has floor.
    pub(super) fn floor_level(&self, cell: u16) -> Option<usize> {
        self.cell_level.get(&cell).copied()
    }

    /// What is explored once the cells `walked` are: a hall is seen whole from any part of it.
    #[must_use]
    pub fn seen(&self, walked: &BTreeSet<u16>) -> Seen {
        let mut open: HashMap<u16, Vec<u16>> = HashMap::new();
        for d in self.doorways.iter().filter(|d| d.wide >= ONE_ROOM) {
            open.entry(d.from).or_default().push(d.to);
            open.entry(d.to).or_default().push(d.from);
        }
        let mut rooms = BTreeSet::new();
        let mut queue: VecDeque<u16> = walked.intersection(&self.cells).copied().collect();
        while let Some(cell) = queue.pop_front() {
            if rooms.insert(cell) {
                queue.extend(open.get(&cell).into_iter().flatten().copied());
            }
        }
        let past = self
            .doorways
            .iter()
            .filter(|d| !d.one_way)
            .flat_map(|d| [(d.from, d.to), (d.to, d.from)])
            .filter(|(a, b)| rooms.contains(a) && !rooms.contains(b))
            .map(|(_, b)| b)
            .collect();
        Seen { rooms, past }
    }

    /// The rooms on other levels that a doorway leads to from level `level`, and whether up, from
    /// the rooms `known` holds.
    pub(super) fn beyond(&self, level: usize, known: impl Fn(u16) -> bool) -> HashMap<u16, bool> {
        self.doorways
            .iter()
            .filter(|d| !d.one_way)
            .flat_map(|d| [(d.from, d.to), (d.to, d.from)])
            .filter(|(from, _)| self.floor_level(*from) == Some(level) && known(*from))
            .filter_map(|(_, to)| Some((to, self.floor_level(to)?)))
            .filter(|(_, l)| *l != level)
            .map(|(to, l)| (to, l > level))
            .collect()
    }

    /// The shortest way from the cell `from` to `to` through the doorways, inside `seen` where
    /// given: where each is left by and comes out, with the cells either side.
    #[must_use]
    pub fn way(&self, from: (u16, (f32, f32)), to: u16, seen: Option<&Seen>) -> Vec<Doorway> {
        use pyreal_primitives::num::math::hypotf;
        let out = self.quick.ways.get_or_init(|| {
            let mut out: HashMap<u16, Vec<Doorway>> = HashMap::new();
            for d in &self.doorways {
                out.entry(d.from).or_default().push(*d);
                if !d.one_way {
                    let back = Doorway {
                        from: d.to,
                        to: d.from,
                        at: d.out,
                        out: d.at,
                        ..*d
                    };
                    out.entry(d.to).or_default().push(back);
                }
            }
            out
        });
        let mut best: HashMap<u16, (f32, Option<Doorway>)> = HashMap::from([(from.0, (0.0, None))]);
        let mut open = vec![(0.0f32, from.0, from.1)];
        while let Some(next) = (0..open.len()).min_by(|a, b| open[*a].0.total_cmp(&open[*b].0)) {
            let (so_far, cell, spot) = open.swap_remove(next);
            if cell == to {
                break;
            }
            if best.get(&cell).is_some_and(|b| b.0 < so_far) {
                continue;
            }
            for d in out.get(&cell).into_iter().flatten() {
                if seen.is_some_and(|s| !s.rooms.contains(&d.to)) {
                    continue;
                }
                let far = so_far + hypotf(d.at.0 - spot.0, d.at.1 - spot.1).max(0.1);
                if best.get(&d.to).is_none_or(|b| far < b.0) {
                    best.insert(d.to, (far, Some(*d)));
                    open.push((far, d.to, d.out));
                }
            }
        }
        let mut steps = Vec::new();
        let mut at = to;
        while let Some((_, Some(d))) = best.get(&at) {
            steps.push(*d);
            at = d.from;
        }
        steps.reverse();
        steps
    }

    /// The floors collided with: each triangle, its lowest height, its cell and whether it slopes.
    pub(super) fn walked_on(&self) -> impl Iterator<Item = ([(f32, f32); 3], f32, u16, bool)> + '_ {
        self.tris
            .iter()
            .map(|t| (t.pts, t.z[0].min(t.z[1]).min(t.z[2]), t.cell, t.ramp))
    }

    /// The box round each room in landblock metres: west, south, east and north.
    pub(super) fn room_boxes(&self) -> &[(u16, [f32; 4])] {
        let boxes = &self.quick.boxes;
        boxes.get_or_init(|| super::dungeon_paint::boxes(self))
    }

    /// The part of the landblock read: its lowest cell, the same from whichever cell it is read.
    #[must_use]
    pub fn part(&self) -> (u16, u16) {
        (self.block, self.cells.first().copied().unwrap_or(0))
    }

    /// The bridges not on their own room's level alone: the room, their heights and the level.
    #[must_use]
    pub fn bridges(&self) -> &[(u16, (f32, f32), usize)] {
        &self.bridges
    }

    /// The level of the cell `cell` (its low 16 bits), of a bridge in it at the height `z`, or of
    /// the height where the cell has no floor of its own.
    #[must_use]
    pub fn level_of(&self, cell: u16, z: f32) -> usize {
        if let Some((_, _, level)) = self
            .bridges
            .iter()
            .find(|(c, (low, high), _)| *c == cell && z > low - 0.7 && z < high + 1.5)
        {
            return *level;
        }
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
        let band = |l: usize| self.levels.get(l).is_some_and(|h| z + 1.0 >= *h);
        let (mut on, mut lowest) = (None, None);
        for t in self.tris_at((x, y)).filter(|t| inside(t)) {
            let level = usize::from(t.level);
            lowest = Some(lowest.map_or(level, |l: usize| l.min(level)));
            if band(level) {
                on = on.max(Some(level));
            }
        }
        on.or(lowest).unwrap_or_else(|| self.level_of(0, z))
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
            bridges: Vec::new(),
            quick: Quick::default(),
            stairs: Vec::new(),
            doorways: Vec::new(),
            rooms: crate::ui::dungeon_paint::Rooms::default(),
        }
    }

    /// The height of level `level`'s floor at `(x, y)` (landblock metres), the highest where
    /// two stand over each other; `None` where the level has no floor there.
    #[must_use]
    pub fn floor_z(&self, level: usize, at: (f32, f32)) -> Option<f32> {
        self.floor_cell(level, at).map(|(_, z)| z)
    }

    /// The floor triangles that may be over `at`, in their order.
    fn tris_at(&self, at: (f32, f32)) -> impl Iterator<Item = &Tri> {
        let tiles = self.quick.tiles.get_or_init(|| Tiles::new(&self.tris));
        tiles.at(at).iter().map(|i| &self.tris[*i as usize])
    }

    /// The room (its low 16 bits) and height of level `level`'s floor at `(x, y)` (landblock
    /// metres), the highest where two stand over each other.
    #[must_use]
    pub fn floor_cell(&self, level: usize, (x, y): (f32, f32)) -> Option<(u16, f32)> {
        self.tris_at((x, y))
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
        let (mw, mh) = (
            (e - w).max(1.0) + 2.0 * MARGIN,
            (n - s).max(1.0) + 2.0 * MARGIN,
        );
        let ppm = MOST_PER_METRE.min(MOST_SIDE / mw.max(mh));
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: pixels.
        let size = ((mw * ppm).ceil() as usize, (mh * ppm).ceil() as usize);
        (ppm, size)
    }

    /// The landblock metres of the picture's top left corner.
    #[must_use]
    pub fn origin(&self) -> (f32, f32) {
        (self.bounds.0 - MARGIN, self.bounds.3 + MARGIN)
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

/// `levels` with those that hardly lie over each other made one, which `tris` and `cell_level`
/// are then on: a dungeon that only winds down is one level.
fn join_levels(levels: &mut Vec<f32>, tris: &mut [Tri], cell_level: &mut HashMap<u16, usize>) {
    let flat = tris
        .iter()
        .filter(|t| !t.ramp)
        .map(|t| (usize::from(t.level), t.pts[0], t.pts[1], t.pts[2]));
    // Counted from the highest.
    let joined = super::dungeon_paint::joined(levels.len(), flat);
    let last = joined.iter().max().copied().unwrap_or(0);
    let level = |l: usize| joined.get(l).map_or(0, |j| last - j);
    for t in tris.iter_mut() {
        t.level = u8::try_from(level(usize::from(t.level))).unwrap_or(u8::MAX);
    }
    for l in cell_level.values_mut() {
        *l = level(*l);
    }
    let mut lows = vec![f32::MAX; last + 1];
    for (l, z) in levels.iter().enumerate() {
        let low = &mut lows[level(l)];
        *low = low.min(*z);
    }
    *levels = lows;
}

/// Lays the bridges `decks` on their rooms' levels and on those of the floors they are walked onto
/// from, where they count as of one of that floor's rooms; those not on their room's level alone.
fn lay_bridges(
    decks: &[super::dungeon_paint::Deck],
    cell_level: &HashMap<u16, usize>,
    tris: &mut Vec<Tri>,
    rooms: &mut super::dungeon_paint::Rooms,
) -> Vec<(u16, (f32, f32), usize)> {
    let mut bridges = Vec::new();
    for d in decks {
        let mut on: BTreeMap<usize, u16> = BTreeMap::new();
        for cell in std::iter::once(d.cell()).chain(d.joins.iter().copied()) {
            if let Some(level) = cell_level.get(&cell) {
                on.entry(*level).or_insert(cell);
            }
        }
        for (level, cell) in on {
            rooms.bridge(d, cell);
            if cell != d.cell() {
                // A stair is on the other level only where it is about to reach it.
                let (low, high) = (d.ends().0.z, d.ends().1.z);
                let there = match cell_level.get(&d.cell()) {
                    Some(own) if d.climbs() && level > *own => (high - 0.5, high),
                    Some(_) if d.climbs() => (low, low),
                    _ => (low, high),
                };
                bridges.push((d.cell(), there, level));
            }
            for (t, ramp) in d.tops() {
                for i in 1..t.len().saturating_sub(1) {
                    let pts = [t[0], t[i], t[i + 1]];
                    tris.push(Tri {
                        pts: pts.map(|p| (p.x, p.y)),
                        z: pts.map(|p| p.z),
                        cell,
                        level: u8::try_from(level).unwrap_or(u8::MAX),
                        ramp,
                    });
                }
            }
        }
    }
    bridges
}

/// The doorways the cell `cell` of `d` has to cells after it, which have the same ones back.
fn doorways_of(d: &pyreal_world_data::env_cells::DecodedCell, cell: u16) -> Vec<Doorway> {
    use pyreal_primitives::num::math::hypotf;
    let shape = d.structure();
    d.cell
        .portals
        .iter()
        .filter(|p| p.other_cell_id != u32::MAX)
        .filter_map(|p| {
            let to = u16::try_from(p.other_cell_id & 0xFFFF).ok()?;
            let poly = shape
                .polygons
                .iter()
                .find(|q| i32::from(q.poly_id) == i32::from(p.polygon_id))?;
            let pts: Vec<(f32, f32)> = pyreal_world_data::env_cells::corners(shape, poly)
                .into_iter()
                .map(|v| {
                    let w = pyreal_primitives::frame::localtoglobal(&d.cell.frame, v);
                    (w.x, w.y)
                })
                .collect();
            let apart = |a: &(f32, f32), b: &(f32, f32)| hypotf(a.0 - b.0, a.1 - b.1);
            let wide = pts
                .iter()
                .flat_map(|a| pts.iter().map(move |b| apart(a, b)))
                .fold(0.0, f32::max);
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few corners.
            let n = pts.len().max(1) as f32;
            let at = pts
                .iter()
                .fold((0.0, 0.0), |m, q| (m.0 + q.0 / n, m.1 + q.1 / n));
            (to > cell).then_some(Doorway {
                from: cell,
                to,
                at,
                out: at,
                wide,
                one_way: false,
            })
        })
        .collect()
}

/// The floors of the dungeon cell `start` (its low 16 bits) is in, of landblock `block`: every
/// cell its doorways reach inside the landblock. `None` where the landblock has no cells.
#[must_use]
pub fn read_floors(store: &RetailDatStore, block: u16, start: u16) -> Option<Floors> {
    read_floors_through(store, block, start, &[])
}

/// [`read_floors`], going too through `ways`: from one cell to another with no doorway between.
#[must_use]
pub fn read_floors_through(
    store: &RetailDatStore,
    block: u16,
    start: u16,
    ways: &[Doorway],
) -> Option<Floors> {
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
    for w in ways {
        links.entry(w.from).or_default().push(w.to);
        links.entry(w.to).or_default().push(w.from);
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
    let mut doorways = ways.to_vec();
    for id in &reached {
        doorways.extend(doorways_of(by_id[id], *id));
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
    let mut rooms = super::dungeon_paint::read_ground(store, reached.iter().map(|c| by_id[c]));
    // The tops of walls and shafts are collided with and never seen: not levels of their own.
    let seen = rooms.cells();
    if polys.iter().any(|p| seen.contains(&p.1)) {
        polys.retain(|p| seen.contains(&p.1));
    }
    let mut low: BTreeMap<u16, f32> = BTreeMap::new();
    for (pts, cell, _) in &polys {
        let z = pts.iter().map(|p| p.2).fold(f32::MAX, f32::min);
        let e = low.entry(*cell).or_insert(z);
        *e = e.min(z);
    }
    let walked: Vec<(Vec<pyreal_primitives::Vec3>, u16)> = polys
        .iter()
        .map(|(pts, cell, _)| {
            let pts = pts
                .iter()
                .map(|p| pyreal_primitives::Vec3::new(p.0, p.1, p.2));
            (pts.collect(), *cell)
        })
        .collect();
    let decks = super::dungeon_paint::read_decks(store, reached.iter().map(|c| by_id[c]), &walked);
    // A room with no floor but its bridge is on the bridge's level.
    for d in &decks {
        low.entry(d.cell()).or_insert(d.ends().0.z);
    }
    let mut zs: Vec<f32> = low.values().copied().collect();
    zs.sort_by(f32::total_cmp);
    let mut levels: Vec<f32> = Vec::new();
    for z in zs {
        if levels.last().is_none_or(|l| z - l > LEVEL_GAP) {
            levels.push(z);
        }
    }
    let mut cell_level: HashMap<u16, usize> = low
        .iter()
        .map(|(c, z)| (*c, levels.iter().rposition(|l| z + 0.01 >= *l).unwrap_or(0)))
        .collect();
    let mut stairs = stairs_of(&polys);
    stairs.extend(decks.iter().filter(|d| d.climbs()).map(|d| {
        let (foot, top) = d.ends();
        Stair {
            foot: (foot.x, foot.y),
            top: (top.x, top.y),
            up_way: (0.0, 0.0),
            down_way: (0.0, 0.0),
            low: foot.z,
            high: top.z,
        }
    }));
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
    join_levels(&mut levels, &mut tris, &mut cell_level);
    rooms.furnish(store, reached.iter().map(|c| by_id[c]), &low, &decks);
    let bridges = lay_bridges(&decks, &cell_level, &mut tris, &mut rooms);
    Some(Floors {
        block,
        cells: reached,
        levels,
        tris,
        bounds,
        cell_level,
        bridges,
        stairs,
        doorways,
        rooms,
        quick: Quick::default(),
    })
}

/// How the picture is drawn: the level whole, the others behind it, and which rooms are lit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub level: usize,
    /// Every level behind it, rather than the one above and the one below alone.
    pub all_levels: bool,
}

/// How strongly the levels next to the one shown are drawn behind it, and those beyond.
pub const NEAR_LEVEL: f32 = 0.10;
pub const FAR_LEVEL: f32 = 0.06;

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

/// A drawing: the part of a landblock, which of its levels, and how many of the level's rooms are
/// drawn under the fog; none where the whole of it is.
type Sheet = ((u16, u16), usize, Option<usize>);
/// A picture kept: its key with the art, and the part, look, painting and rooms seen it shows.
type Drawn = (String, Shown);
type Shown = ((u16, u16), Look, u64, usize);

/// Whether two pictures are of one view, painted as more of it was explored.
fn same_view(a: &Shown, b: &Shown) -> bool {
    a.0 == b.0 && a.1 == b.1 && (a.3 == usize::MAX) == (b.3 == usize::MAX)
}

/// How many levels `open` has, and the place of `level` among them, the lowest first.
#[must_use]
pub fn place_among(open: &[usize], level: usize) -> (usize, usize) {
    let at = open.iter().filter(|l| **l < level).count();
    (open.len().max(1), at.min(open.len().saturating_sub(1)))
}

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
    /// The legend's box as last drawn on it, which the map under it leaves the pointer to.
    pub legend_at: Option<crate::draw::Rect>,
    /// Where the pointer was while it drags the Map's picture.
    pub drag: Option<(f32, f32)>,
    /// The Dungeon tab's controls drawn this frame by name, and the route's steps drawn by
    /// number and where, for tests.
    pub controls: Vec<(&'static str, crate::draw::Rect)>,
    pub steps: Vec<(u64, (f32, f32))>,
    /// The player's corpses' stones drawn on the Dungeon tab this frame, the oldest first.
    pub corpse_stones: Vec<crate::draw::Rect>,
    /// What stands in the dungeon, marked on the maps, and of which era's landblock it is.
    pub places: Vec<super::dungeon_marks::Place>,
    places_of: Option<(pyreal_primitives::EraId, u16, bool)>,
    /// What the player has come across in a world the lists built in don't hold for.
    pub met: super::dungeon_met::Met,
    /// An administrator's right-click menu on the Dungeon tab: where it opened, and Teleport
    /// Here's line or why it has none; its row as drawn this frame, and why it is greyed.
    pub menu: Option<((f32, f32), TeleportLine)>,
    pub menu_row: Option<(crate::draw::Rect, Option<&'static str>)>,
    /// The pictures drawn, of which part of which landblock and how, newest last: the maps' and
    /// the radar's.
    drawn: Vec<Drawn>,
    /// The drawings painted, of which part of which landblock, and the one being painted.
    painted: Vec<(Sheet, u64, Arc<Painted>)>,
    painting: Option<(Sheet, std::thread::JoinHandle<Painted>)>,
    /// The picture being put together from one.
    picturing: Option<(Shown, std::thread::JoinHandle<Vec<Image>>)>,
    /// The squares of them painted closer.
    close: super::dungeon_close::Close,
    serial: u64,
    /// What the pictures' keys start with, where not the dungeon stood in.
    keys: &'static str,
    /// Every room is drawn and everything in it marked, rather than what is explored alone.
    pub spoilers: bool,
    /// What is explored of the part read, once so many cells are walked.
    seen: Option<((u16, u16), usize, Arc<Seen>)>,
}

/// How many times a picture is halved for a map that draws it smaller.
const HALVED: usize = 2;

/// How many times smaller a picture halved `n` times is.
fn by_half(n: usize) -> f32 {
    if n > 1 {
        4.0
    } else {
        2.0
    }
}

/// The key of the picture under `key` halved `n` times.
fn sized(key: &str, n: usize) -> String {
    if n == 0 {
        key.to_owned()
    } else {
        format!("{key}.half{n}")
    }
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
        self.close.rest(art);
        let listed = super::dungeon_marks::listed(state);
        if !listed {
            self.met.load(state, dir);
        }
        let inside = state.in_dungeon && state.allows_feature(FEATURE);
        let Some(cell) = state.cell.filter(|_| inside) else {
            if self.was_in {
                self.save();
                self.met.save();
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
        let changed = !listed
            && self
                .floors
                .as_ref()
                .is_some_and(|f| f.block == block && self.met.look(state, f, time));
        if changed || self.places_of != Some((state.era_id, block, listed)) {
            self.places_of = Some((state.era_id, block, listed));
            self.places = if listed {
                super::dungeon_marks::text_of(art, state.era_id)
                    .map_or_else(Vec::new, |text| super::dungeon_marks::read(text, block))
            } else {
                self.met.of(block).to_vec()
            };
        }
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
                let ways = super::dungeon_marks::ways(&self.places, block);
                self.job = Some((
                    block,
                    std::thread::spawn(move || read_floors_through(&store, block, room, &ways)),
                ));
            }
        }
    }

    /// Keep its pictures apart from the other maps', under keys starting with `keys`.
    pub(super) const fn pictures_of(&mut self, keys: &'static str) {
        self.keys = keys;
    }

    /// How many pictures have been drawn: a new one changes it.
    #[must_use]
    pub const fn pictures(&self) -> u64 {
        self.serial
    }

    /// Whether a drawing or a picture is still being made off the frame.
    #[must_use]
    pub const fn at_work(&self) -> bool {
        self.painting.is_some() || self.picturing.is_some() || self.close.at_work()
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

    /// What is explored of `floors`; `None` with Spoilers on, when nothing is hidden.
    pub fn seen(&mut self, floors: &Floors) -> Option<Arc<Seen>> {
        if self.spoilers {
            return None;
        }
        let none = BTreeSet::new();
        let walked = self.walked.get(&floors.block).unwrap_or(&none);
        let of = (floors.part(), walked.len());
        match &self.seen {
            Some((part, n, seen)) if (*part, *n) == of => Some(Arc::clone(seen)),
            _ => {
                let seen = Arc::new(floors.seen(walked));
                self.seen = Some((of.0, of.1, Arc::clone(&seen)));
                Some(seen)
            }
        }
    }

    /// The levels of `floors` the maps step through, lowest first: those with a room explored, and
    /// the player's, `player`.
    pub fn levels_open(&mut self, floors: &Floors, player: usize) -> Vec<usize> {
        let seen = self.seen(floors);
        (0..floors.levels.len())
            .filter(|l| {
                *l == player
                    || seen
                        .as_ref()
                        .is_none_or(|s| s.rooms.iter().any(|c| floors.floor_level(*c) == Some(*l)))
            })
            .collect()
    }

    /// The level `level` of `floors` painted with what `seen` holds of it, and its number; its
    /// painting is begun where it is not, and the last one, `false`, is kept on until then.
    fn painting_of(
        &mut self,
        floors: &Arc<Floors>,
        level: usize,
        seen: Option<&Arc<Seen>>,
    ) -> Option<(bool, (u64, Arc<Painted>))> {
        if self
            .painting
            .as_ref()
            .is_some_and(|(_, job)| job.is_finished())
        {
            if let Some((of, job)) = self.painting.take() {
                if let Ok(done) = job.join() {
                    // The one before it under the fog is done with.
                    self.painted.retain(|(was, ..)| {
                        (was.0, was.1, was.2.is_some()) != (of.0, of.1, of.2.is_some())
                    });
                    if self.painted.len() >= KEPT {
                        self.painted.remove(0);
                    }
                    self.serial += 1;
                    self.painted.push((of, self.serial, Arc::new(done)));
                }
            }
        }
        let count = seen.map(|s| {
            s.rooms
                .iter()
                .filter(|c| floors.floor_level(**c) == Some(level))
                .count()
        });
        let wanted = (floors.part(), level, count);
        let have = |(was, ..): &&(Sheet, u64, Arc<Painted>)| {
            (was.0, was.1, was.2.is_some()) == (wanted.0, wanted.1, wanted.2.is_some())
        };
        let found = self
            .painted
            .iter()
            .find(have)
            .map(|(was, n, p)| (*was == wanted, (*n, Arc::clone(p))));
        if found.as_ref().is_none_or(|f| !f.0) && self.painting.is_none() {
            let (floors, seen) = (Arc::clone(floors), seen.cloned());
            let job = std::thread::Builder::new()
                .name("dungeon map".to_owned())
                .spawn(move || super::dungeon_paint::paint(&floors, level, seen.as_deref()));
            match job {
                Ok(job) => self.painting = Some((wanted, job)),
                Err(e) => tracing::warn!("the dungeon map's thread did not start: {e}"),
            }
        }
        found
    }

    /// The picture as `look` draws it, once painted, kept by the art while it is one of the last
    /// few wanted.
    pub fn picture_sprite(
        &mut self,
        art: &crate::art::Art,
        look: Look,
    ) -> Option<crate::art::Sprite> {
        let key = self.picture_key(art, look)?;
        art.cached(&key, || None)
    }

    /// The key [`Self::picture_sprite`]'s picture is kept under.
    fn picture_key(&mut self, art: &crate::art::Art, look: Look) -> Option<String> {
        let floors = Arc::clone(self.floors.as_ref()?);
        let seen = self.seen(&floors);
        if self
            .picturing
            .as_ref()
            .is_some_and(|(_, job)| job.is_finished())
        {
            if let Some((of, job)) = self.picturing.take() {
                if let Ok(sizes) = job.join() {
                    // The one before it of the same view is done with, or the oldest.
                    let before = self.drawn.iter().position(|(_, was)| same_view(was, &of));
                    let before = before.or((self.drawn.len() >= KEPT).then_some(0));
                    if let Some(before) = before {
                        let (key, _) = self.drawn.remove(before);
                        for n in 0..=HALVED {
                            art.let_go(&sized(&key, n));
                        }
                    }
                    self.serial += 1;
                    let key = format!("dungeon.picture.{}{}", self.keys, self.serial);
                    for (n, image) in (0..).zip(sizes) {
                        art.cached(&sized(&key, n), || Some(image));
                    }
                    self.drawn.push((key, of));
                }
            }
        }
        let (current, (painting, painted)) =
            self.painting_of(&floors, look.level, seen.as_ref())?;
        let known = seen.as_ref().map_or(usize::MAX, |s| s.rooms.len());
        let wanted = (floors.part(), look, painting, known);
        let exact = self.drawn.iter().position(|(_, of)| *of == wanted);
        let at = exact.or_else(|| self.drawn.iter().position(|(_, of)| same_view(of, &wanted)));
        if exact.is_none() && self.picturing.is_none() && (current || at.is_none()) {
            let job = std::thread::Builder::new()
                .name("dungeon picture".to_owned())
                .spawn(move || {
                    let whole =
                        super::dungeon_paint::picture(&floors, &painted, look, seen.as_deref());
                    let mut sizes = vec![whole];
                    for n in 0..HALVED {
                        sizes.push(super::dungeon_paint::halved(&sizes[n]));
                    }
                    sizes
                });
            match job {
                Ok(job) => self.picturing = Some((wanted, job)),
                Err(e) => tracing::warn!("the dungeon picture's thread did not start: {e}"),
            }
        }
        Some(self.drawn.get(at?)?.0.clone())
    }

    /// [`Self::picture_sprite`] drawn `shrunk` times smaller than it is, from a copy less than
    /// twice as large as that: a map's size changes as it zooms, so the device scales it.
    pub fn picture_shrunk(
        &mut self,
        art: &crate::art::Art,
        look: Look,
        shrunk: f32,
    ) -> Option<crate::art::Sprite> {
        let key = self.picture_key(art, look)?;
        let whole = art.cached(&key, || None)?;
        let Some(n) = (1..=HALVED).rev().find(|n| shrunk >= by_half(*n)) else {
            return Some(whole);
        };
        let small = art.cached(&sized(&key, n), || None)?;
        let by = by_half(n);
        // An odd picture's half has part of a pixel to spare.
        let src = crate::draw::Rect::new(0.0, 0.0, whole.src.w / by, whole.src.h / by);
        Some(crate::art::Sprite { src, ..small })
    }

    /// What a map of `look` is drawn of where `view` shows it on `area`: each picture, and the part
    /// of the floors it covers in metres from their north-west corner.
    pub(super) fn pieces(
        &mut self,
        art: &crate::art::Art,
        look: Look,
        view: &super::dungeon_view::View,
        area: crate::draw::Rect,
    ) -> Vec<(crate::art::Sprite, crate::draw::Rect)> {
        use crate::draw::Rect;
        let Some(floors) = self.floors.clone() else {
            return Vec::new();
        };
        let (ppm, (w, h)) = floors.scale();
        let whole = self.picture_shrunk(art, look, ppm / view.scale);
        let seen = self.seen(&floors);
        let painted = self.painting_of(&floors, look.level, seen.as_ref());
        let from = super::dungeon_close::From {
            floors: &floors,
            look,
            seen: seen.as_ref(),
            painted: painted.as_ref().filter(|p| p.0).map(|p| &p.1 .1),
            keys: self.keys,
        };
        #[allow(clippy::cast_precision_loss)] // LINT-OK: pixels.
        let all = Rect::new(0.0, 0.0, w as f32 / ppm, h as f32 / ppm);
        let Some(close) = self.close.pieces(art, from, view, area) else {
            return whole.map(|s| (s, all)).into_iter().collect();
        };
        let part = |r: Rect| {
            let (sprite, r) = (whole?, r.intersect(&all)?);
            let (x, y) = (sprite.src.w / all.w, sprite.src.h / all.h);
            let src = Rect::new(r.x * x, r.y * y, r.w * x, r.h * y);
            Some((crate::art::Sprite { src, ..sprite }, r))
        };
        close
            .into_iter()
            .filter_map(|(sprite, r)| sprite.map_or_else(|| part(r), |s| Some((s, r))))
            .collect()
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
    use crate::ui::dungeon_paint;

    /// The tiles give the floor that going through every triangle does, on their edges and past
    /// the dungeon's too.
    #[test]
    fn the_floor_under_a_spot_is_the_one_every_triangle_gives() {
        let rooms = [
            (0x100, (-12.0, -7.0, 31.0, 4.0), 0.0),
            (0x101, (5.0, -3.0, 8.5, 22.0), 0.0),
            (0x102, (10.0, 4.0, 20.0, 9.0), 6.0),
            (0x103, (-12.0, 2.0, 40.0, 3.0), 12.0),
        ];
        let floors = Floors::of_rooms(1, &rooms);
        let inside = |r: &Room, (x, y): (f32, f32)| {
            let (w, s, e, n) = r.1;
            x >= w && x <= e && y >= s && y <= n
        };
        for (col, row) in (-40..100).flat_map(|c| (-30..60).map(move |r| (c, r))) {
            let at = (f32::from(i16::try_from(col).unwrap()) / 2.0, {
                f32::from(i16::try_from(row).unwrap()) / 2.0
            });
            let under: Vec<usize> = rooms
                .iter()
                .filter(|r| inside(r, at))
                .map(|r| floors.cell_level[&r.0])
                .collect();
            for level in 0..3 {
                let z = floors.floor_z(level, at);
                let want = under.contains(&level).then(|| floors.levels[level]);
                assert!(
                    z.is_some() == want.is_some()
                        && z.zip(want).is_none_or(|(a, b)| (a - b).abs() < 1e-3),
                    "{at:?} on {level}: {z:?}, {want:?}"
                );
            }
            for z in [0.5, 6.5, 12.5] {
                let best = under.iter().rev().find(|l| z + 1.0 >= floors.levels[**l]);
                let want = best.or(under.first()).copied();
                let want = want.unwrap_or_else(|| floors.level_of(0, z));
                assert_eq!(floors.level_at(at, z), want, "{at:?} at {z}");
            }
        }
    }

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
    fn a_square_room_over_another_is_two_levels_its_floor_drawn_once_walked() {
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
            bridges: Vec::new(),
            quick: Quick::default(),
            stairs: Vec::new(),
            doorways: Vec::new(),
            rooms: crate::ui::dungeon_paint::Rooms::default(),
        };
        assert_eq!(floors.level_of(0x101, 6.0), 1);
        assert_eq!(floors.level_of(0x999, 7.0), 1);
        let (ppm, (w, h)) = floors.scale();
        assert_eq!(ppm, MOST_PER_METRE);
        assert_eq!((w, h), (156, 156));
        let look = Look {
            level: 0,
            all_levels: false,
        };
        let drawn = |walked: &[u16]| {
            let seen = floors.seen(&walked.iter().copied().collect());
            let painted = dungeon_paint::paint(&floors, 0, Some(&seen));
            dungeon_paint::picture(&floors, &painted, look, Some(&seen))
        };
        let (dark, lit) = (drawn(&[]), drawn(&[0x100]));
        let middle = (78 * w + 78) * 4 + 3;
        // A room not walked is not there, walked it is; the picture ends clear past the rock.
        assert_eq!((dark.bgra[middle], lit.bgra[middle]), (0, 255));
        assert_eq!(lit.bgra[3], 0);
    }

    /// The picture once it is painted.
    fn painted(map: &mut DungeonMap, art: &crate::art::Art, look: Look) {
        for _ in 0..2000 {
            let shown = map.picture_sprite(art, look).is_some();
            if shown && map.painting.is_none() && map.picturing.is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("the picture was not painted");
    }

    #[test]
    fn a_map_that_draws_the_picture_smaller_has_it_halved_and_lets_every_size_go() {
        let art = crate::art::Art::new(Arc::new(crate::pieces::Pieces::built_in()));
        let look = Look {
            level: 0,
            all_levels: false,
        };
        let mut map = DungeonMap {
            floors: Some(Arc::new(stacked())),
            ..DungeonMap::default()
        };
        map.walked.insert(1, BTreeSet::from([0x100]));
        painted(&mut map, &art, look);
        let held = |map: &mut DungeonMap, shrunk: f32| {
            let s = map.picture_shrunk(&art, look, shrunk).expect("painted");
            (s.tex, art.image(s.tex).expect("its pixels").width, s.src.w)
        };
        let whole = held(&mut map, 0.2);
        assert_eq!(held(&mut map, 1.9), whole);
        let (half, quarter) = (held(&mut map, 2.0), held(&mut map, 9.0));
        assert_eq!(half.1, whole.1.div_ceil(2));
        assert_eq!(quarter.1, half.1.div_ceil(2));
        assert_eq!((half.2 * 2.0, quarter.2 * 4.0), (whole.2, whole.2));
        // More of it explored, it is drawn anew.
        map.walked.insert(1, BTreeSet::from([0x100, 0x101]));
        painted(&mut map, &art, look);
        for (tex, ..) in [whole, half, quarter] {
            assert!(art.image(tex).is_none(), "the one before is let go");
        }
    }

    /// A hall of two cells, a corridor off it and a room past that, all in a row.
    fn hall() -> Floors {
        let mut floors = Floors::of_rooms(
            1,
            &[
                (0x100, (0.0, 0.0, 10.0, 10.0), 0.0),
                (0x101, (10.0, 0.0, 20.0, 10.0), 0.0),
                (0x102, (20.0, 3.0, 40.0, 6.0), 0.0),
                (0x103, (40.0, 0.0, 50.0, 10.0), 0.0),
            ],
        );
        let door = |from: u16, x: f32, wide: f32| Doorway {
            from,
            to: from + 1,
            at: (x, 5.0),
            out: (x, 5.0),
            wide,
            one_way: false,
        };
        floors.doorways = vec![
            door(0x100, 10.0, 10.0),
            door(0x101, 20.0, 3.0),
            door(0x102, 40.0, 3.0),
        ];
        floors
    }

    #[test]
    fn a_hall_is_seen_whole_and_the_corridor_off_it_only_a_little_way_in() {
        let floors = hall();
        let seen = floors.seen(&BTreeSet::from([0x100]));
        assert_eq!(seen.rooms, BTreeSet::from([0x100, 0x101]));
        assert_eq!(seen.past, BTreeSet::from([0x102]));
        let painted = dungeon_paint::paint(&floors, 0, Some(&seen));
        let look = Look {
            level: 0,
            all_levels: true,
        };
        let image = dungeon_paint::picture(&floors, &painted, look, Some(&seen));
        let (ppm, (w, _)) = floors.scale();
        let (west, north) = floors.origin();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let alpha = |x: f32, y: f32| {
            let (px, py) = ((x - west) * ppm, (north - y) * ppm);
            image.bgra[(py as usize * w + px as usize) * 4 + 3]
        };
        assert_eq!((alpha(5.0, 5.0), alpha(15.0, 5.0)), (255, 255));
        assert!(alpha(21.0, 4.5) > 150, "seen into from the doorway");
        assert_eq!((alpha(32.0, 4.5), alpha(45.0, 5.0)), (0, 0), "in the fog");
    }

    #[test]
    fn the_way_to_a_room_goes_through_the_doorways_and_not_through_the_fog() {
        let floors = hall();
        let to = |seen: Option<&Seen>| -> Vec<u16> {
            floors
                .way((0x100, (5.0, 5.0)), 0x103, seen)
                .iter()
                .map(|d| d.to)
                .collect()
        };
        assert_eq!(to(None), [0x101, 0x102, 0x103]);
        assert!(to(Some(&floors.seen(&BTreeSet::from([0x100])))).is_empty());
        let back = floors.way((0x103, (45.0, 5.0)), 0x102, None);
        assert_eq!((back[0].from, back[0].to), (0x103, 0x102));
    }

    #[test]
    fn a_level_is_stepped_to_once_a_room_on_it_is_walked_or_with_spoilers() {
        let mut map = DungeonMap::default();
        let floors = stacked();
        map.walked.insert(1, BTreeSet::from([0x100, 0x102]));
        assert_eq!(map.levels_open(&floors, 0), [0, 2]);
        map.sight.step(0, true, &[0, 2]);
        assert_eq!(map.sight.level, Some(2));
        assert_eq!(place_among(&[0, 2], 2), (2, 1));
        map.spoilers = true;
        assert_eq!(map.levels_open(&floors, 0), [0, 1, 2]);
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
            bridges: Vec::new(),
            quick: Quick::default(),
            stairs: Vec::new(),
            doorways: Vec::new(),
            rooms: crate::ui::dungeon_paint::Rooms::default(),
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
        };
        let mut map = DungeonMap {
            floors: Some(Arc::new(stacked())),
            ..DungeonMap::default()
        };
        map.walked.insert(1, BTreeSet::from([0x100]));
        painted(&mut map, &art, look);
        let mut other = stacked();
        other.block = 2;
        map.floors = Some(Arc::new(other));
        map.walked.insert(2, BTreeSet::from([0x100]));
        painted(&mut map, &art, look);
        assert_eq!(map.drawn.len(), 2);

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
        painted(&mut map, &art, look);
        map.floors = Some(Arc::new(Floors::of_rooms(
            1,
            &[(0x01F6, (0.0, 0.0, 10.0, 10.0), 0.0)],
        )));
        painted(&mut map, &art, look);
        assert_eq!(map.drawn.len(), 2);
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
        let bright = |image: &Image, x: f32| {
            let origin = floors.origin();
            let (px, py) = ((x - origin.0) * ppm, (origin.1 - 5.0) * ppm);
            let i = (py as usize * w + px as usize) * 4;
            // As it shows: its color as strong as it is opaque.
            u32::from(image.bgra[i + 2]) * u32::from(image.bgra[i + 3]) / 255
        };
        let picture = |look: Look| {
            let painted = dungeon_paint::paint(&floors, look.level, None);
            dungeon_paint::picture(&floors, &painted, look, None)
        };
        let look = |level, all_levels| Look { level, all_levels };
        // The room beside the stack is on the bottom level, two below the top.
        let bare = bright(&picture(look(2, false)), 17.0);
        let far = bright(&picture(look(2, true)), 17.0);
        assert!(far > bare, "faint with all levels: {far} on {bare}");
        let near = bright(&picture(look(1, false)), 17.0);
        assert!(
            near > far,
            "the level next to it a little less faint: {near}"
        );
        assert!(bright(&picture(look(0, false)), 17.0) > near + 30);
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

    #[test]
    fn stairs_are_named_under_the_pointer_where_they_are_explored() {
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
        let mut scene = dv::Scene {
            floors: &floors,
            view,
            area,
            level: 0,
            player: 0,
            shows: dv::Shows::default(),
            seen: None,
            k: 1.0,
            pointer: Some(at),
        };
        assert_eq!(dv::stairs(&scene).as_deref(), Some("Stairs up"));
        let none = Seen::default();
        scene.seen = Some(&none);
        assert_eq!(dv::stairs(&scene), None, "in the fog");
        scene.seen = None;
        scene.pointer = Some((at.0 + 40.0, at.1));
        assert_eq!(dv::stairs(&scene), None, "away from them");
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
