//! The way over the land between two places too far apart for one window: the terrain triangles a
//! body walks on ([`crate::land_areas`]'s rule), joined edge to edge and searched from one end to the
//! other, so each window of a long route aims at ground the walk reaches.
//!
//! The terrain alone decides, as for the land's areas: a cliff parts the land here even where a
//! stair climbs it, and a wall parts nothing. Each window's own search walks round what stands on
//! the land, and where it can't reach the goal, the sides its reach ends at
//! ([`unreached_sides`]) are kept from the way, which then goes round them.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::sync::Arc;

use pyreal_physics::land::LandblockCollision;
use pyreal_primitives::num::floor_to_i32;
use pyreal_primitives::LandblockId;

use crate::land_areas::{edge_owner, triangle, walked, Edge, CELLS, CELL_LENGTH, TRIANGLES};

/// How far round the two ends' landblocks the way may go, in landblocks.
const MARGIN_BLOCKS: i32 = 6;

/// The most triangles the search settles before it gives up.
const MAX_SETTLED: usize = 600_000;

/// How far round an end the way may start or finish, in land cells: an end on a steep triangle
/// starts on the walked ones beside it.
const END_CELLS: i32 = 2;

/// A landblock's side, metres.
const BLOCK: f32 = CELL_LENGTH * 8.0;

/// How far above or below an end the ground under it may be for the way to start or finish on
/// it, metres: the foot of a cliff below a place on its top is not that place.
const END_RISE: f32 = 6.0;

/// One triangle: its landblock's x and y, and its index in the landblock.
pub(crate) type Tri = (i32, i32, usize);

/// How far above or below its triangle a reached place may stand and still be on it, metres.
const ON_GROUND: f32 = 2.0;

/// One landblock's walked triangles and diagonals, or none.
type Block = Option<([bool; TRIANGLES], [bool; CELLS * CELLS])>;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Open(f32, Tri);

impl Eq for Open {}

impl Ord for Open {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.total_cmp(&self.0)
    }
}

impl PartialOrd for Open {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// The middle of a triangle's land cell, in metres from the world's corner.
#[allow(clippy::cast_precision_loss)]
fn middle((bx, by, t): Tri) -> (f32, f32) {
    let cell = t / 2;
    let (cx, cy) = (cell / CELLS, cell % CELLS);
    (
        bx as f32 * BLOCK + (cx as f32 + 0.5) * CELL_LENGTH,
        by as f32 * BLOCK + (cy as f32 + 0.5) * CELL_LENGTH,
    )
}

fn apart(a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (a.0 - b.0, a.1 - b.1);
    (dx * dx + dy * dy).sqrt()
}

/// The land cell holding a point, counted from the world's corner.
fn cell_of(p: (f32, f32)) -> (i32, i32) {
    (
        floor_to_i32(p.0 / CELL_LENGTH),
        floor_to_i32(p.1 / CELL_LENGTH),
    )
}

/// The way over the land from `from` to `to` (metres from the world's corner, and their heights),
/// as the middles of the land cells it crosses, in order; `None` when the land within
/// [`MARGIN_BLOCKS`] of the two ends joins no walked triangle round one end to one round the other.
/// The sides between triangles in `blocked` are not crossed.
pub(crate) fn land_way(
    land: &dyn Fn(LandblockId) -> Option<Arc<LandblockCollision>>,
    wade: bool,
    blocked: &std::collections::HashSet<(Tri, Tri)>,
    (from, from_z): ((f32, f32), f32),
    (to, to_z): ((f32, f32), f32),
) -> Option<Vec<(f32, f32)>> {
    let per = i32::try_from(CELLS).unwrap_or(8);
    let (fa, ta) = (cell_of(from), cell_of(to));
    let (lo_x, hi_x) = (
        (fa.0.min(ta.0) / per - MARGIN_BLOCKS).max(0),
        (fa.0.max(ta.0) / per + MARGIN_BLOCKS).min(0xFE),
    );
    let (lo_y, hi_y) = (
        (fa.1.min(ta.1) / per - MARGIN_BLOCKS).max(0),
        (fa.1.max(ta.1) / per + MARGIN_BLOCKS).min(0xFE),
    );
    let mut blocks: HashMap<(i32, i32), Block> = HashMap::new();
    let mut block = |bx: i32, by: i32| -> Block {
        if bx < lo_x || bx > hi_x || by < lo_y || by > hi_y {
            return None;
        }
        *blocks.entry((bx, by)).or_insert_with(|| {
            let id = LandblockId::new(u8::try_from(bx).ok()?, u8::try_from(by).ok()?);
            walked(land(id)?.as_ref(), wade)
        })
    };
    // Where the way starts or finishes round an end: the walked triangle under it, else the
    // nearest ring of land cells round it with walked triangles at about its height there.
    let mut round = |c: (i32, i32), at: (f32, f32), z: f32| -> Vec<Tri> {
        if let Some(t) = under(land, at) {
            if block(t.0, t.1).is_some_and(|(w, _)| w[t.2]) {
                return vec![t];
            }
        }
        for r in 0..=END_CELLS {
            let mut out = Vec::new();
            for gx in c.0 - r..=c.0 + r {
                for gy in c.1 - r..=c.1 + r {
                    if (gx - c.0).abs() != r && (gy - c.1).abs() != r {
                        continue;
                    }
                    let (bx, by) = (gx.div_euclid(per), gy.div_euclid(per));
                    let Some((w, _)) = block(bx, by) else {
                        continue;
                    };
                    let (cx, cy) = (
                        usize::try_from(gx.rem_euclid(per)).unwrap_or(0),
                        usize::try_from(gy.rem_euclid(per)).unwrap_or(0),
                    );
                    let Some(collision) = collision_at(land, bx, by) else {
                        continue;
                    };
                    #[allow(clippy::cast_precision_loss)]
                    let (lx, ly) = (at.0 - bx as f32 * BLOCK, at.1 - by as f32 * BLOCK);
                    for which in 0..2 {
                        let t = triangle(cx, cy, which);
                        let n = collision.polygons[t].plane.normal;
                        let ground = -(collision.polygons[t].plane.d + n.x * lx + n.y * ly) / n.z;
                        if w[t] && (ground - z).abs() <= END_RISE {
                            out.push((bx, by, t));
                        }
                    }
                }
            }
            if !out.is_empty() {
                return out;
            }
        }
        Vec::new()
    };
    let starts = round(fa, from, from_z);
    let ends: std::collections::HashSet<Tri> = round(ta, to, to_z).into_iter().collect();
    if starts.is_empty() || ends.is_empty() {
        return None;
    }
    let mut cost: HashMap<Tri, f32> = HashMap::new();
    let mut came: HashMap<Tri, Tri> = HashMap::new();
    let mut open = BinaryHeap::new();
    for s in starts {
        let g = apart(middle(s), from);
        cost.insert(s, g);
        open.push(Open(g + apart(middle(s), to), s));
    }
    let mut settled = std::collections::HashSet::new();
    while let Some(Open(_, n)) = open.pop() {
        if !settled.insert(n) {
            continue;
        }
        if settled.len() > MAX_SETTLED {
            return None;
        }
        if ends.contains(&n) {
            let mut tris = vec![n];
            let mut at = n;
            while let Some(&p) = came.get(&at) {
                tris.push(p);
                at = p;
            }
            tris.reverse();
            let mut way: Vec<(f32, f32)> = Vec::new();
            for t in tris {
                let m = middle(t);
                if way.last() != Some(&m) {
                    way.push(m);
                }
            }
            return Some(way);
        }
        let g = cost[&n];
        for next in neighbours(n, &mut block) {
            if blocked.contains(&(n, next)) {
                continue;
            }
            let ng = g + apart(middle(n), middle(next));
            if cost.get(&next).is_none_or(|&old| ng < old) {
                cost.insert(next, ng);
                came.insert(next, n);
                open.push(Open(ng + apart(middle(next), to), next));
            }
        }
    }
    None
}

/// The walked triangles that share an edge with triangle `n`, itself walked.
fn neighbours(n: Tri, block: &mut dyn FnMut(i32, i32) -> Block) -> Vec<Tri> {
    let (bx, by, t) = n;
    let Some((_, split)) = block(bx, by) else {
        return Vec::new();
    };
    let (cell, which) = (t / 2, t % 2);
    let (cx, cy) = (cell / CELLS, cell % CELLS);
    let s = split[cell];
    let mut out = Vec::with_capacity(4);
    let other = triangle(cx, cy, 1 - which);
    if block(bx, by).is_some_and(|(w, _)| w[other]) {
        out.push((bx, by, other));
    }
    let last = CELLS - 1;
    for (edge, facing) in [
        (Edge::South, Edge::North),
        (Edge::North, Edge::South),
        (Edge::West, Edge::East),
        (Edge::East, Edge::West),
    ] {
        if edge_owner(s, edge) != which {
            continue;
        }
        // The cell over the edge, in this landblock or the next.
        let (nbx, nby, ncx, ncy) = match edge {
            Edge::South if cy == 0 => (bx, by - 1, cx, last),
            Edge::South => (bx, by, cx, cy - 1),
            Edge::North if cy == last => (bx, by + 1, cx, 0),
            Edge::North => (bx, by, cx, cy + 1),
            Edge::West if cx == 0 => (bx - 1, by, last, cy),
            Edge::West => (bx, by, cx - 1, cy),
            Edge::East if cx == last => (bx + 1, by, 0, cy),
            Edge::East => (bx, by, cx + 1, cy),
        };
        let Some((nw, nsplit)) = block(nbx, nby) else {
            continue;
        };
        let nt = triangle(ncx, ncy, edge_owner(nsplit[CELLS * ncx + ncy], facing));
        if nw[nt] {
            out.push((nbx, nby, nt));
        }
    }
    out
}

/// The sides a search that reached only the places `reached` (metres from the world's corner, and
/// heights) could not cross within the window of landblocks `(x0, y0, x1, y1)`: from each walked
/// triangle a reached place stands on to each walked one beside it, in the window, that none does.
pub(crate) fn unreached_sides(
    land: &dyn Fn(LandblockId) -> Option<Arc<LandblockCollision>>,
    wade: bool,
    reached: &[((f32, f32), f32)],
    (x0, y0, x1, y1): (i32, i32, i32, i32),
) -> Vec<(Tri, Tri)> {
    let mut blocks: HashMap<(i32, i32), Block> = HashMap::new();
    let mut collisions: HashMap<(i32, i32), Option<Arc<LandblockCollision>>> = HashMap::new();
    let mut on = std::collections::HashSet::new();
    for &(p, z) in reached {
        let key = (floor_to_i32(p.0 / BLOCK), floor_to_i32(p.1 / BLOCK));
        let c = collisions
            .entry(key)
            .or_insert_with(|| collision_at(land, key.0, key.1))
            .clone();
        let Some(c) = c else { continue };
        let Some(t) = under_in(Some(&c), key, p) else {
            continue;
        };
        let poly = &c.polygons[t.2];
        #[allow(clippy::cast_precision_loss)]
        let (lx, ly) = (p.0 - key.0 as f32 * BLOCK, p.1 - key.1 as f32 * BLOCK);
        let n = poly.plane.normal;
        let ground = -(poly.plane.d + n.x * lx + n.y * ly) / n.z;
        if (ground - z).abs() <= ON_GROUND {
            on.insert(t);
        }
    }
    let mut block = |bx: i32, by: i32| -> Block {
        if bx < x0 || bx > x1 || by < y0 || by > y1 {
            return None;
        }
        *blocks.entry((bx, by)).or_insert_with(|| {
            let id = LandblockId::new(u8::try_from(bx).ok()?, u8::try_from(by).ok()?);
            walked(land(id)?.as_ref(), wade)
        })
    };
    let mut sides = Vec::new();
    for &t in &on {
        if !block(t.0, t.1).is_some_and(|(w, _)| w[t.2]) {
            continue;
        }
        for u in neighbours(t, &mut block) {
            if !on.contains(&u) {
                sides.push((t, u));
                sides.push((u, t));
            }
        }
    }
    sides
}

/// Landblock `bx, by`'s collision, when it is in the world and the data.
fn collision_at(
    land: &dyn Fn(LandblockId) -> Option<Arc<LandblockCollision>>,
    bx: i32,
    by: i32,
) -> Option<Arc<LandblockCollision>> {
    land(LandblockId::new(
        u8::try_from(bx).ok()?,
        u8::try_from(by).ok()?,
    ))
}

/// The terrain triangle under a point (metres from the world's corner).
fn under(
    land: &dyn Fn(LandblockId) -> Option<Arc<LandblockCollision>>,
    p: (f32, f32),
) -> Option<Tri> {
    let key = (floor_to_i32(p.0 / BLOCK), floor_to_i32(p.1 / BLOCK));
    let c = collision_at(land, key.0, key.1)?;
    under_in(Some(&c), key, p)
}

/// [`under`] in landblock `key`'s collision `c`.
fn under_in(c: Option<&LandblockCollision>, key: (i32, i32), p: (f32, f32)) -> Option<Tri> {
    let c = c?;
    #[allow(clippy::cast_precision_loss)]
    let local =
        pyreal_primitives::Vec3::new(p.0 - key.0 as f32 * BLOCK, p.1 - key.1 as f32 * BLOCK, 0.0);
    let (cx, cy) = (
        usize::try_from(floor_to_i32(local.x / CELL_LENGTH))
            .unwrap_or(0)
            .min(CELLS - 1),
        usize::try_from(floor_to_i32(local.y / CELL_LENGTH))
            .unwrap_or(0)
            .min(CELLS - 1),
    );
    let index = u16::try_from(CELLS * cx + cy + 1).ok()?;
    let (a, _) = c.cell_polygons(index)?;
    let poly = c.find_terrain_poly(index, local)?;
    Some((
        key.0,
        key.1,
        triangle(cx, cy, usize::from(!std::ptr::eq(a, poly))),
    ))
}
