//! The land's passability on the retail landblocks, in each era: read off the original
//! triangles, so a slope Landscape Smoothing flattens, a crease it rounds and a landblock of water
//! keep the server's answer at every smoothing level, and a straight walk across them is judged
//! the same way.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use pyreal_client_runtime::sight::{Sight, Snag};
use pyreal_navigation::passability::{land_passability, triangle_corners, Footing};
use pyreal_navigation::NavConfig;
use pyreal_physics::geom::polygon::PolySide;
use pyreal_physics::globals::FLOOR_Z;
use pyreal_physics::LandSource;
use pyreal_primitives::{CellId, Frame, LandblockId, ObjectId, Position, Quat, Vec3};
use pyreal_terrain::land::drawn::{self, BlockField, GroundSource, Knobs, Vertex};
use pyreal_world_data::land_source::DatLandSource;

use crate::common::{load_from, store_of, Dungeon, Era};

/// An era's land, loaded once.
fn land(era: Era) -> Arc<DatLandSource> {
    type Once = OnceLock<Arc<DatLandSource>>;
    static LANDS: [Once; 3] = [Once::new(), Once::new(), Once::new()];
    let i = Era::ALL.iter().position(|e| *e == era).unwrap_or(0);
    Arc::clone(LANDS[i].get_or_init(|| {
        let store = store_of(era);
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        Arc::new(DatLandSource::new(store, &region).expect("height table"))
    }))
}

/// The original landscape as the drawn ground reads it.
struct Ground<'a>(&'a dyn LandSource);

impl GroundSource for Ground<'_> {
    fn vertex(&self, gx: i32, gy: i32) -> Option<Vertex> {
        let look = |bx: i32, by: i32| {
            let id = LandblockId::new(u8::try_from(bx).ok()?, u8::try_from(by).ok()?);
            let b = self.0.landblock(id)?;
            let (i, j) = (
                usize::try_from(gx - bx * 8).ok()?,
                usize::try_from(gy - by * 8).ok()?,
            );
            (i <= 8 && j <= 8).then(|| Vertex {
                height: b.vertices[i * 9 + j].z,
                word: b.terrain[i * 9 + j],
            })
        };
        let (bx, by) = (gx.div_euclid(8), gy.div_euclid(8));
        look(bx, by)
            .or_else(|| look(bx - 1, by))
            .or_else(|| look(bx, by - 1))
            .or_else(|| look(bx - 1, by - 1))
    }
}

/// The drawn ground at one Landscape Smoothing level.
struct Drawn<'a> {
    ground: Ground<'a>,
    knobs: Knobs,
    fields: HashMap<(i32, i32), BlockField>,
}

impl<'a> Drawn<'a> {
    fn new(land: &'a dyn LandSource, level: u8) -> Self {
        Self {
            ground: Ground(land),
            knobs: Knobs::smoothing(level).expect("a smoothing level"),
            fields: HashMap::new(),
        }
    }

    /// The drawn height at world `(x, y)`: the original and the offset.
    fn height(&mut self, x: f32, y: f32) -> f32 {
        let b = (
            pyreal_primitives::num::floor_to_i32(x / 192.0),
            pyreal_primitives::num::floor_to_i32(y / 192.0),
        );
        let field = self
            .fields
            .entry(b)
            .or_insert_with(|| drawn::block_field(&self.ground, b, &[], &self.knobs));
        #[allow(clippy::cast_precision_loss)]
        let (lx, ly) = (x - b.0 as f32 * 192.0, y - b.1 as f32 * 192.0);
        drawn::retail_height(&self.ground, x, y) + field.at(lx, ly).0
    }

    /// Whether the drawn ground at `(x, y)` leans past the walkable slope, over a metre either way.
    fn steep(&mut self, x: f32, y: f32) -> bool {
        let dx = (self.height(x + 1.0, y) - self.height(x - 1.0, y)) / 2.0;
        let dy = (self.height(x, y + 1.0) - self.height(x, y - 1.0)) / 2.0;
        1.0 / (dx * dx + dy * dy + 1.0).sqrt() < FLOOR_Z
    }
}

/// A pinned triangle: its landblock, cell and triangle, its footing on the original land, and
/// the share of its points (in hundredths) the drawn ground at Low, Medium and High judges the
/// other way at least.
struct Spot {
    block: u16,
    cell: (usize, usize),
    which: usize,
    footing: Footing,
    drawn_wrong: [usize; 3],
}

const SPOTS: [Spot; 5] = [
    // A slope just past the limit (normal 0.662 up) that smoothing flattens.
    Spot {
        block: 0x4830,
        cell: (7, 5),
        which: 0,
        footing: Footing::Steep,
        drawn_wrong: [60, 90, 95],
    },
    Spot {
        block: 0x4831,
        cell: (6, 0),
        which: 0,
        footing: Footing::Steep,
        drawn_wrong: [60, 80, 90],
    },
    // Ground just inside the limit (0.666 up) beside a crease smoothing rounds onto it.
    Spot {
        block: 0x4832,
        cell: (0, 6),
        which: 1,
        footing: Footing::Floor,
        drawn_wrong: [55, 70, 75],
    },
    Spot {
        block: 0x4532,
        cell: (1, 3),
        which: 0,
        footing: Footing::Floor,
        drawn_wrong: [45, 65, 70],
    },
    // A landblock entirely of water beside wading water: flat, and no body walks into it.
    Spot {
        block: 0x7B63,
        cell: (0, 3),
        which: 0,
        footing: Footing::Water,
        drawn_wrong: [95, 95, 95],
    },
];

/// The world point of `spot`'s triangle at its share `(u, v)` of the cell, when inside it.
fn point_in(land: &DatLandSource, spot: &Spot, u: f32, v: f32) -> Option<(f32, f32)> {
    let id = LandblockId(spot.block);
    let b = land.landblock(id)?;
    #[allow(clippy::cast_precision_loss)]
    let (lx, ly) = (
        (spot.cell.0 as f32 + u) * 24.0,
        (spot.cell.1 as f32 + v) * 24.0,
    );
    let k = spot.cell.0 * 8 + spot.cell.1;
    let local = Vec3::new(lx, ly, 0.0);
    let which = usize::from(!b.polygons[2 * k].point_in_poly2d(local, PolySide::Positive));
    (which == spot.which).then(|| {
        (
            f32::from(id.x()) * 192.0 + lx,
            f32::from(id.y()) * 192.0 + ly,
        )
    })
}

/// `spot`'s triangle's middle as a position on the ground.
fn middle(land: &DatLandSource, spot: &Spot) -> Position {
    let b = land.landblock(LandblockId(spot.block)).expect("the block");
    let cut = b.split[spot.cell.0 * 8 + spot.cell.1];
    let c = triangle_corners(cut, spot.which);
    #[allow(clippy::cast_precision_loss)]
    let (u, v) = (
        c.iter().map(|p| p.0).sum::<i32>() as f32 / 3.0,
        c.iter().map(|p| p.1).sum::<i32>() as f32 / 3.0,
    );
    #[allow(clippy::cast_precision_loss)]
    let local = Vec3::new(
        (spot.cell.0 as f32 + u) * 24.0,
        (spot.cell.1 as f32 + v) * 24.0,
        0.0,
    );
    let (z, _) = b.ground_at(local).expect("on the block");
    let index = u32::try_from(spot.cell.0 * 8 + spot.cell.1 + 1).expect("a land cell");
    Position::new(
        CellId((u32::from(spot.block) << 16) | index),
        Frame::new(Vec3::new(local.x, local.y, z), Quat::IDENTITY),
    )
}

#[test]
fn passability_keeps_the_original_answer_where_smoothing_changes_the_slope() {
    for era in Era::ALL {
        let l = land(era);
        let mut levels: Vec<Drawn> = (1..=3).map(|k| Drawn::new(&*l, k)).collect();
        for spot in &SPOTS {
            let name = format!("{} {:04X} {:?}", era.name(), spot.block, spot.cell);
            let b = l.landblock(LandblockId(spot.block)).expect("the block");
            assert_eq!(
                b.footing(spot.cell.0, spot.cell.1, spot.which),
                Some(spot.footing),
                "{name}: the original triangle"
            );
            // The drawn ground at each level judges much of the triangle the other way.
            let mut points = Vec::new();
            for a in 0..12 {
                for c in 0..12 {
                    #[allow(clippy::cast_precision_loss)]
                    let (u, v) = ((a as f32 + 0.5) / 12.0, (c as f32 + 0.5) / 12.0);
                    points.extend(point_in(&l, spot, u, v));
                }
            }
            for (k, d) in levels.iter_mut().enumerate() {
                let wrong = points
                    .iter()
                    .filter(|(x, y)| d.steep(*x, *y) == spot.footing.walkable())
                    .count();
                assert!(
                    wrong * 100 >= spot.drawn_wrong[k] * points.len(),
                    "{name}: level {} drawn wrong at {wrong} of {}",
                    k + 1,
                    points.len()
                );
            }
            // The passability round it, which no smoothing level reaches, keeps the original.
            let at = middle(&l, spot);
            let p = land_passability(&*l, &at, 30.0, 1000);
            let (bx, by) = (i32::from(spot.block >> 8), i32::from(spot.block & 0xFF));
            let (gx, gy) = (
                bx * 8 + i32::try_from(spot.cell.0).expect("small"),
                by * 8 + i32::try_from(spot.cell.1).expect("small"),
            );
            let cell = p.cells.first().expect("the cell stood in comes first");
            assert_eq!((cell.gx, cell.gy), (gx, gy), "{name}");
            assert_eq!(cell.footing[spot.which], Some(spot.footing), "{name}");
        }
    }
}

#[test]
fn passability_walls_part_the_flattened_slope_from_the_floor_beside_it() {
    for era in Era::ALL {
        let l = land(era);
        let at = middle(&l, &SPOTS[0]);
        let p = land_passability(&*l, &at, 30.0, 1000);
        let first = p.cells[0];
        assert_eq!(first.footing[0], Some(Footing::Steep), "{}", era.name());
        // Some of the steep triangle's edges meet walkable ground, and only those are walls.
        assert_ne!(first.walls[0], 0, "{}", era.name());
        assert_ne!(first.walls[0], 0b111, "{}", era.name());
        assert!(p.triangles <= 1000);
        let few = land_passability(&*l, &at, 30.0, 4);
        assert_eq!(few.triangles, 4);
        assert_eq!(few.cells[0], first, "{}", era.name());
    }
}

/// The landblocks round `centre` of an era, with their scenery and statics.
fn outdoors_of(era: Era, centre: u16) -> Dungeon {
    let (cx, cy) = (i32::from(centre >> 8), i32::from(centre & 0xFF));
    let mut blocks = vec![centre];
    for x in cx - 1..=cx + 1 {
        for y in cy - 1..=cy + 1 {
            let id = u16::try_from((x << 8) | y).expect("inside the world");
            if id != centre {
                blocks.push(id);
            }
        }
    }
    load_from(store_of(era), &blocks, true, NavConfig::default())
}

/// What stops a body at `a` walking straight to `b`.
fn straight(d: &mut Dungeon, a: &Position, b: &Position) -> Option<Result<(), Snag>> {
    let handle = d
        .world
        .create(ObjectId(0x5000_0004), Arc::clone(&d.player), true);
    let answer = Sight::new(&mut d.world, handle).straight(a, b);
    d.world.destroy(handle);
    answer
}

/// `p` moved `by` metres across its landblock, on the original ground.
fn moved(land: &DatLandSource, p: &Position, by: (f32, f32)) -> Position {
    let b = land.landblock(p.cell.landblock()).expect("the block");
    let local = Vec3::new(p.frame.origin.x + by.0, p.frame.origin.y + by.1, 0.0);
    let (z, _) = b.ground_at(local).expect("on the block");
    let mut q = *p;
    q.frame.origin = Vec3::new(local.x, local.y, z);
    q
}

/// The ground at block-local `(x, y)` of `block`.
fn on_ground(land: &DatLandSource, block: u16, x: f32, y: f32) -> Position {
    let index = u32::try_from(
        pyreal_physics::landdefs::cell_of(x) * 8 + pyreal_physics::landdefs::cell_of(y) + 1,
    )
    .expect("a land cell");
    let p = Position::new(
        CellId((u32::from(block) << 16) | index),
        Frame::new(Vec3::new(x, y, 0.0), Quat::IDENTITY),
    );
    moved(land, &p, (0.0, 0.0))
}

/// The way along `spot`'s triangle that stays level, a unit vector.
fn level_way(land: &DatLandSource, spot: &Spot) -> (f32, f32) {
    let b = land.landblock(LandblockId(spot.block)).expect("the block");
    let n = b.polygons[2 * (spot.cell.0 * 8 + spot.cell.1) + spot.which]
        .plane
        .normal;
    let len = (n.x * n.x + n.y * n.y).sqrt().max(1e-6);
    (-n.y / len, n.x / len)
}

#[test]
fn a_straight_walk_across_a_flattened_slope_is_steep_and_into_a_block_of_water_is_water() {
    for era in Era::ALL {
        let l = land(era);
        // Level across the face smoothing flattens: no step and no wall, but the land is steep.
        let spot = &SPOTS[0];
        let mut d = outdoors_of(era, spot.block);
        let mid = middle(&l, spot);
        let way = level_way(&l, spot);
        let (a, b) = (
            moved(&l, &mid, (-way.0 * 1.5, -way.1 * 1.5)),
            moved(&l, &mid, (way.0 * 1.5, way.1 * 1.5)),
        );
        assert!(
            matches!(straight(&mut d, &a, &b), Some(Err(Snag::Steep { .. }))),
            "{}: {:?}",
            era.name(),
            straight(&mut d, &a, &b)
        );
        // Level across ground just inside the limit, which smoothing steepens: still straight.
        for spot in &SPOTS[2..4] {
            let mut d = outdoors_of(era, spot.block);
            let mid = middle(&l, spot);
            let way = level_way(&l, spot);
            let (a, b) = (
                moved(&l, &mid, (-way.0 * 1.5, -way.1 * 1.5)),
                moved(&l, &mid, (way.0 * 1.5, way.1 * 1.5)),
            );
            let answer = straight(&mut d, &a, &b);
            assert_eq!(answer, Some(Ok(())), "{} {:04X}", era.name(), spot.block);
        }
        // From the wading water of 0x7A63 east into the landblock of water 0x7B63.
        let mut d = outdoors_of(era, 0x7A63);
        let a = on_ground(&l, 0x7A63, 188.0, 84.0);
        let b = on_ground(&l, 0x7B63, 3.0, 84.0);
        let answer = straight(&mut d, &a, &b);
        assert!(
            matches!(answer, Some(Err(Snag::Water { .. }))),
            "{}: {answer:?}",
            era.name()
        );
    }
}
