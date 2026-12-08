//! The land's passability round a place, as the server judges it: each terrain triangle within a
//! radius is walkable floor, floor under water the body wades, ground too steep to stand on, or a
//! landblock of water that stops a walking body ([`Footing`]). It is read off the original
//! landblock triangles (the cell's height grid and its split), never the drawn ground, so it is
//! the same whatever Landscape Smoothing draws.
//!
//! The nearest triangles come first and at most a given number are kept, so whoever draws them
//! bounds the work by the radius and the count.

use std::sync::Arc;

use pyreal_physics::land::LandblockCollision;
use pyreal_physics::LandSource;
use pyreal_primitives::{LandblockId, Position, Vec3};

pub use pyreal_physics::Footing;

/// A land cell's side, metres.
pub const CELL: f32 = 24.0;

/// One land cell within the radius: where it is, how it is split, and what its two triangles are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LandCell {
    /// The cell's place in the world's grid of cells, east and north (a landblock's is its
    /// coordinates times eight).
    pub gx: i32,
    pub gy: i32,
    /// Its diagonal runs south-west to north-east.
    pub sw_to_ne: bool,
    /// Its two triangles' footing, in [`triangle_corners`]' order; `None` for one beyond the
    /// radius or the count.
    pub footing: [Option<Footing>; 2],
    /// For each triangle, a bit per edge (edge `e` runs from corner `e` to the next) where it
    /// meets a triangle a body can't cross onto from it, or the other way: the edges nav will not
    /// cross.
    pub walls: [u8; 2],
}

/// The land's passability round a place.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LandPassability {
    /// The cells holding a triangle kept, nearest first.
    pub cells: Vec<LandCell>,
    /// The triangles kept.
    pub triangles: usize,
}

impl LandPassability {
    /// The kept triangles' footing, with their corners in world metres (east, north, the
    /// original height), nearest first by cell.
    pub fn triangles<'a>(
        &'a self,
        land: &'a dyn LandSource,
    ) -> impl Iterator<Item = ([Vec3; 3], Footing)> + 'a {
        self.cells.iter().flat_map(move |c| {
            let block = block_of(land, c.gx, c.gy);
            (0..2).filter_map(move |t| {
                let f = c.footing[t]?;
                let corners = triangle_corners(c.sw_to_ne, t).map(|(dx, dy)| {
                    let (vx, vy) = (c.gx + dx, c.gy + dy);
                    let z = block.as_ref().map_or(0.0, |b| vertex_height(b, vx, vy));
                    #[allow(clippy::cast_precision_loss)]
                    Vec3::new(vx as f32 * CELL, vy as f32 * CELL, z)
                });
                Some((corners, f))
            })
        })
    }
}

/// A triangle's corners as steps from its cell's south-west corner, in the order the physics
/// keeps them (`LandblockCollision::polygons`).
#[must_use]
pub const fn triangle_corners(sw_to_ne: bool, which: usize) -> [(i32, i32); 3] {
    match (sw_to_ne, which) {
        (true, 0) => [(0, 0), (1, 0), (1, 1)],
        (true, _) => [(0, 0), (1, 1), (0, 1)],
        (false, 0) => [(0, 0), (1, 0), (0, 1)],
        (false, _) => [(1, 1), (0, 1), (1, 0)],
    }
}

/// The landblock holding global cell `(gx, gy)`.
fn block_of(land: &dyn LandSource, gx: i32, gy: i32) -> Option<Arc<LandblockCollision>> {
    let (bx, by) = (
        u8::try_from(gx.div_euclid(8)).ok()?,
        u8::try_from(gy.div_euclid(8)).ok()?,
    );
    land.landblock(LandblockId::new(bx, by))
}

/// The original height of global vertex `(vx, vy)` from `block`, which holds it or touches it.
fn vertex_height(block: &LandblockCollision, vx: i32, vy: i32) -> f32 {
    let (bx, by) = (i32::from(block.id.x()) * 8, i32::from(block.id.y()) * 8);
    let (i, j) = ((vx - bx).clamp(0, 8), (vy - by).clamp(0, 8));
    #[allow(clippy::cast_sign_loss)]
    block
        .vertices
        .get(i as usize * 9 + j as usize)
        .map_or(0.0, |v| v.z)
}

/// The footing at world `(x, y)` metres; `None` where no landblock is held.
fn footing_at(land: &dyn LandSource, x: f32, y: f32) -> Option<Footing> {
    let (gx, gy) = (
        pyreal_primitives::num::floor_to_i32(x / CELL),
        pyreal_primitives::num::floor_to_i32(y / CELL),
    );
    let block = block_of(land, gx, gy)?;
    let (bx, by) = (
        f32::from(block.id.x()) * 192.0,
        f32::from(block.id.y()) * 192.0,
    );
    block.footing_at(Vec3::new(x - bx, y - by, 0.0))
}

/// The distance from `p` to the triangle `t`, flat.
fn distance(p: (f32, f32), t: &[(f32, f32); 3]) -> f32 {
    let inside = {
        let side =
            |a: (f32, f32), b: (f32, f32)| (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
        let s = [side(t[0], t[1]), side(t[1], t[2]), side(t[2], t[0])];
        s.iter().all(|v| *v >= 0.0) || s.iter().all(|v| *v <= 0.0)
    };
    if inside {
        return 0.0;
    }
    (0..3)
        .map(|e| {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len2 = (dx * dx + dy * dy).max(1e-9);
            let u = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
            let (qx, qy) = (a.0 + u * dx - p.0, a.1 + u * dy - p.1);
            (qx * qx + qy * qy).sqrt()
        })
        .fold(f32::INFINITY, f32::min)
}

/// The world metres east and north of `at`.
#[must_use]
pub fn world_xy(at: &Position) -> (f32, f32) {
    let b = at.cell.landblock();
    (
        f32::from(b.x()) * 192.0 + at.frame.origin.x,
        f32::from(b.y()) * 192.0 + at.frame.origin.y,
    )
}

/// The land's passability within `radius` metres of `at`, the nearest `most` triangles at most.
/// Indoors (a dungeon or a building's cells) there is no land to judge, and none is given.
#[must_use]
pub fn land_passability(
    land: &dyn LandSource,
    at: &Position,
    radius: f32,
    most: usize,
) -> LandPassability {
    if !at.cell.is_outdoor() || radius <= 0.0 || most == 0 {
        return LandPassability::default();
    }
    let p = world_xy(at);
    let reach = pyreal_primitives::num::floor_to_i32(radius / CELL) + 1;
    let (cx, cy) = (
        pyreal_primitives::num::floor_to_i32(p.0 / CELL),
        pyreal_primitives::num::floor_to_i32(p.1 / CELL),
    );
    // Every triangle within the radius, by its distance.
    let mut near: Vec<(f32, i32, i32, usize)> = Vec::new();
    for gx in cx - reach..=cx + reach {
        for gy in cy - reach..=cy + reach {
            let Some(block) = block_of(land, gx, gy) else {
                continue;
            };
            let (i, j) = ((gx.rem_euclid(8)) as usize, (gy.rem_euclid(8)) as usize);
            let Some(&cut) = block.split.get(i * 8 + j) else {
                continue;
            };
            for t in 0..2 {
                #[allow(clippy::cast_precision_loss)]
                let corners = triangle_corners(cut, t)
                    .map(|(dx, dy)| ((gx + dx) as f32 * CELL, (gy + dy) as f32 * CELL));
                let d = distance(p, &corners);
                if d <= radius {
                    near.push((d, gx, gy, t));
                }
            }
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.truncate(most);
    let mut out = LandPassability {
        cells: Vec::new(),
        triangles: near.len(),
    };
    let mut index: std::collections::HashMap<(i32, i32), usize> = std::collections::HashMap::new();
    for &(_, gx, gy, t) in &near {
        let Some(block) = block_of(land, gx, gy) else {
            continue;
        };
        let (i, j) = ((gx.rem_euclid(8)) as usize, (gy.rem_euclid(8)) as usize);
        let cut = block.split[i * 8 + j];
        let Some(footing) = block.footing(i, j, t) else {
            continue;
        };
        let k = *index.entry((gx, gy)).or_insert_with(|| {
            out.cells.push(LandCell {
                gx,
                gy,
                sw_to_ne: cut,
                footing: [None, None],
                walls: [0, 0],
            });
            out.cells.len() - 1
        });
        let cell = &mut out.cells[k];
        cell.footing[t] = Some(footing);
        cell.walls[t] = walls(land, gx, gy, cut, t, footing);
    }
    out
}

/// The edges of triangle `t` of global cell `(gx, gy)`, footing `here`, that part ground a body
/// walks from ground it doesn't: the footing just across each edge's middle decides.
fn walls(land: &dyn LandSource, gx: i32, gy: i32, cut: bool, t: usize, here: Footing) -> u8 {
    #[allow(clippy::cast_precision_loss)]
    let c =
        triangle_corners(cut, t).map(|(dx, dy)| ((gx + dx) as f32 * CELL, (gy + dy) as f32 * CELL));
    let mid = (
        (c[0].0 + c[1].0 + c[2].0) / 3.0,
        (c[0].1 + c[1].1 + c[2].1) / 3.0,
    );
    let mut bits = 0;
    for e in 0..3 {
        let (a, b) = (c[e], c[(e + 1) % 3]);
        let m = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
        // A quarter metre past the edge, away from the triangle's middle.
        let (ox, oy) = (m.0 - mid.0, m.1 - mid.1);
        let len = (ox * ox + oy * oy).sqrt().max(1e-6);
        let across = footing_at(land, m.0 + ox / len * 0.25, m.1 + oy / len * 0.25);
        if across.is_some_and(|f| f.walkable() != here.walkable()) {
            bits |= 1 << e;
        }
    }
    bits
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_physics::globals::LAND_HEIGHT_TABLE_LEN;
    use pyreal_physics::land::VERTEX_COUNT;
    use pyreal_physics::source::StaticLandSource;
    use pyreal_primitives::{CellId, Frame};

    /// A source of one landblock at `(0x20, 0x20)` whose vertex `(x, y)` is table step `h(x, y)`
    /// (two metres a step), all of terrain word `word`.
    fn source(h: impl Fn(usize, usize) -> u8, word: u16) -> StaticLandSource {
        let mut table = [0.0_f32; LAND_HEIGHT_TABLE_LEN];
        for (i, v) in table.iter_mut().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            {
                *v = i as f32 * 2.0;
            }
        }
        let mut height = [0_u8; VERTEX_COUNT];
        for x in 0..9 {
            for y in 0..9 {
                height[x * 9 + y] = h(x, y);
            }
        }
        let mut s = StaticLandSource::new(table);
        s.add_block(
            LandblockCollision::build(
                LandblockId::new(0x20, 0x20),
                Box::new(height),
                Box::new([word; VERTEX_COUNT]),
                false,
                8,
                &table,
            )
            .expect("a full block"),
        );
        s
    }

    fn at(x: f32, y: f32) -> Position {
        let (cx, cy) = (
            pyreal_physics::landdefs::cell_of(x),
            pyreal_physics::landdefs::cell_of(y),
        );
        let index = u32::try_from(cx * 8 + cy + 1).expect("inside the block");
        let frame = Frame::new(Vec3::new(x, y, 0.0), pyreal_primitives::Quat::IDENTITY);
        Position::new(CellId(0x2020_0000 | index), frame)
    }

    #[test]
    fn a_cliff_is_steep_its_foot_is_floor_and_a_wall_parts_them() {
        // Flat but for a rise of 28 m over the cell column x = 4.
        let land = source(|x, _| if x >= 5 { 14 } else { 0 }, 0);
        let p = land_passability(&land, &at(96.0, 96.0), 30.0, 10_000);
        assert!(p.triangles > 0);
        for c in &p.cells {
            let want = if c.gx.rem_euclid(8) == 4 {
                Footing::Steep
            } else {
                Footing::Floor
            };
            for f in c.footing.iter().flatten() {
                assert_eq!(*f, want, "cell {} {}", c.gx, c.gy);
            }
        }
        let walled = p.cells.iter().filter(|c| c.walls.iter().any(|w| *w != 0));
        assert!(walled.clone().count() > 0);
        assert!(walled
            .clone()
            .all(|c| (3..=5).contains(&c.gx.rem_euclid(8))));
    }

    #[test]
    fn the_nearest_triangles_are_kept_first() {
        let land = source(|_, _| 0, 0);
        let all = land_passability(&land, &at(100.0, 100.0), 60.0, 10_000);
        let few = land_passability(&land, &at(100.0, 100.0), 60.0, 6);
        assert_eq!(few.triangles, 6);
        assert!(all.triangles > 6);
        // The cell stood in comes first.
        assert_eq!(
            (few.cells[0].gx, few.cells[0].gy),
            (0x20 * 8 + 4, 0x20 * 8 + 4)
        );
        let corners: Vec<_> = few.triangles(&land).collect();
        assert_eq!(corners.len(), 6);
        assert!(corners.iter().all(|(_, f)| *f == Footing::Floor));
    }

    #[test]
    fn a_block_of_water_stops_and_indoors_has_no_land() {
        let land = source(|_, _| 3, 16 << 2);
        let p = land_passability(&land, &at(50.0, 50.0), 20.0, 100);
        assert!(p
            .cells
            .iter()
            .flat_map(|c| c.footing.iter().flatten())
            .all(|f| *f == Footing::Water));
        let mut inside = at(50.0, 50.0);
        inside.cell = CellId(0x2020_0100);
        assert_eq!(
            land_passability(&land, &inside, 20.0, 100),
            LandPassability::default()
        );
    }
}
