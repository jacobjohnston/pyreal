//! The land field and where it says the water lies.

use glam::{Vec2, Vec3};
use pyreal_engine::land::{BlockLand, LandField};
use pyreal_engine::water::WaterTable;

/// One block of flat land at height 10 with a pond of standing water (type 17) over the vertices
/// `lo..=hi` each way, a marsh (type 4) round it when `marsh`.
fn pond(lo: usize, hi: usize, marsh: bool) -> LandField {
    let mut heights = [10.0; 81];
    let mut terrain = [1u16 << 2; 81];
    for x in 0..9 {
        for y in 0..9 {
            let k = x * 9 + y;
            if (lo..=hi).contains(&x) && (lo..=hi).contains(&y) {
                terrain[k] = 17 << 2;
                heights[k] = 9.0;
            } else if marsh {
                terrain[k] = 4 << 2;
            }
        }
    }
    let mut f = LandField::new((10, 10), (1, 1), Vec2::ZERO);
    f.add_block(&BlockLand {
        block: (10, 10),
        heights,
        terrain,
        buildings: Vec::new(),
        footprints: Vec::new(),
        clearings: Vec::new(),
        drawn: None,
    });
    f.finish(&WaterTable::default());
    f
}

/// The water's edge runs halfway between a water vertex and the land beside it; inside, the water
/// lies at its vertices' own height, and on the bank beside it at the water's level.
#[test]
fn the_edge_runs_halfway_to_the_land_and_the_water_lies_level() {
    let f = pond(3, 5, false);
    let (level, inside) = f.water_at(Vec2::new(96.0, 96.0)).expect("in the field");
    assert!(
        (level - 9.0).abs() < 1e-5 && inside > 30.0,
        "{level} {inside}"
    );
    // Halfway from the pond's last vertex (x 5) to the land (x 6).
    let (_, edge) = f
        .water_at(Vec2::new(5.5 * 24.0, 96.0))
        .expect("in the field");
    assert!(edge.abs() < 1e-3, "{edge}");
    let (bank, out) = f
        .water_at(Vec2::new(5.9 * 24.0, 96.0))
        .expect("in the field");
    assert!(out < 0.0 && (bank - 9.0).abs() < 1e-5, "{bank} {out}");
    assert_eq!(f.bodies.len(), 1);
}

/// A point under the water, as a wading body's feet are, is raised to its level; one over it (on a
/// bridge) or on the land beside it keeps its height.
#[test]
fn a_point_under_the_water_is_raised_to_its_level() {
    let f = pond(3, 5, false);
    let height = |x: f32, z: f32| f.over_water(Vec3::new(x * 24.0, 96.0, z)).z;
    for sunk in [8.1, 3.0] {
        assert!((height(4.0, sunk) - 9.0).abs() < 1e-5, "{sunk}");
    }
    assert!((height(4.0, 12.0) - 12.0).abs() < 1e-5);
    assert!((height(5.9, 8.5) - 8.5).abs() < 1e-5);
}

/// A bank between a pool at 0 and one at 30 above it keeps the upper pool level at the top of the
/// fall, rather than dipping into the ground toward the lower one.
#[test]
fn the_upper_pool_stays_level_at_the_top_of_a_fall() {
    let mut heights = [32.0; 81];
    let mut terrain = [1u16 << 2; 81];
    for x in 0..9 {
        for y in 0..=5 {
            let k = x * 9 + y;
            terrain[k] = 17 << 2;
            heights[k] = if x <= 2 { 0.0 } else { 30.0 };
        }
    }
    let mut f = LandField::new((10, 10), (1, 1), Vec2::ZERO);
    f.add_block(&BlockLand {
        block: (10, 10),
        heights,
        terrain,
        buildings: Vec::new(),
        footprints: Vec::new(),
        clearings: Vec::new(),
        drawn: None,
    });
    f.finish(&WaterTable::default());
    let (level, inside) = f
        .water_at(Vec2::new(3.2 * 24.0, 5.45 * 24.0))
        .expect("in the field");
    assert!(
        inside > 0.0 && (level - 30.0).abs() < 1e-4,
        "{level} {inside}"
    );
}

/// A pool at 60 whose ground falls away to 0 past its last vertex (a fall's brink): the pool
/// stops at that vertex rather than halfway out over the drop.
#[test]
fn a_pools_edge_stops_at_the_brink_of_a_fall() {
    let mut heights = [0.0; 81];
    let mut terrain = [1u16 << 2; 81];
    for x in 0..9 {
        for y in 0..=4 {
            let k = x * 9 + y;
            terrain[k] = 17 << 2;
            heights[k] = 60.0;
        }
    }
    let mut f = LandField::new((10, 10), (1, 1), Vec2::ZERO);
    f.add_block(&BlockLand {
        block: (10, 10),
        heights,
        terrain,
        buildings: Vec::new(),
        footprints: Vec::new(),
        clearings: Vec::new(),
        drawn: None,
    });
    f.finish(&WaterTable::default());
    let pool = |y: f32| f.pool_at(Vec2::new(4.0 * 24.0, y * 24.0));
    assert_eq!(pool(3.5), Some(60.0));
    assert_eq!(pool(4.1), None, "over the drop");
}

/// A body's look comes from its water's terrain type and its shore: the same pond is a clear lake
/// in grass and a swamp in a marsh.
#[test]
fn a_ponds_look_comes_from_its_shore() {
    let looks = pyreal_engine::water::default_looks();
    let lake = pond(2, 6, false);
    assert_eq!(looks[lake.bodies[0].look].name, "clear lake");
    let swamp = pond(2, 6, true);
    assert_eq!(looks[swamp.bodies[0].look].name, "swamp");
}

/// A body's swash (how far it runs up its shore) is its look's, carried by its water vertices and
/// the land beside them, so the water and the wet ground beside it move their edge together; a
/// swamp barely stirs, a lake runs up a fraction of a metre.
#[test]
fn the_land_beside_a_pond_carries_its_swash() {
    use pyreal_engine::land::{bits, SWASH_STEP};
    let looks = pyreal_engine::water::default_looks();
    let swash = |f: &LandField, x: i32, y: i32| {
        let i = f.index(80 + x, 80 + y).expect("in the field");
        #[allow(clippy::cast_precision_loss)]
        let s = ((f.word[i] >> bits::SWASH_SHIFT) & 63) as f32 * SWASH_STEP;
        s
    };
    for (f, look) in [
        (pond(3, 5, false), "clear lake"),
        (pond(3, 5, true), "swamp"),
    ] {
        let want = looks
            .iter()
            .find(|l| l.name == look)
            .expect("the look")
            .swash;
        // A water vertex, and the bank vertex beside it.
        for (x, y) in [(4, 4), (6, 4)] {
            assert!(
                (swash(&f, x, y) - want).abs() < SWASH_STEP * 0.5,
                "{look} at {x},{y}"
            );
        }
    }
    let lake = looks
        .iter()
        .find(|l| l.name == "clear lake")
        .expect("the lake")
        .swash;
    let sea = looks
        .iter()
        .find(|l| l.name == "shallow sea")
        .expect("the sea")
        .swash;
    assert!(
        (0.2..1.0).contains(&lake) && sea > 2.0 * lake,
        "{lake} {sea}"
    );
}

/// The ripple simulation steps at a fixed rate by the game clock: a held clock runs none, a long
/// pause only a few; its square follows the body nearest the eye.
#[test]
fn the_ripples_step_with_the_clock_and_follow_the_nearest_body() {
    use glam::Vec3;
    use pyreal_engine::water::{Sim, SIM_MOST_STEPS, SIM_STEP};
    let mut sim = Sim::default();
    let eye = Vec3::new(0.0, -5.0, 3.0);
    let body = [Vec3::new(4.0, 3.0, 0.0)];
    assert!(sim.plan(100.0, eye, &body, &[], 0.0, &[]).steps.is_empty());
    let two = sim.plan(100.0 + 2.0 * SIM_STEP + 1e-6, eye, &body, &[], 0.0, &[]);
    assert_eq!(two.steps.len(), 2);
    let held = sim.plan(100.0 + 2.0 * SIM_STEP + 1e-6, eye, &body, &[], 0.0, &[]);
    assert!(held.steps.is_empty());
    let plan = sim.plan(110.0, eye, &body, &[], 0.0, &[]);
    assert_eq!(plan.steps.len(), SIM_MOST_STEPS);
    let [x0, y0, side] = plan.area;
    assert!(
        x0 < 4.0 && 4.0 < x0 + side && y0 < 3.0 && 3.0 < y0 + side,
        "{:?}",
        plan.area
    );
}

/// A model's water the square reaches rides in each step, its box and level after the bodies; one
/// far off does not.
#[test]
fn the_ripples_take_a_models_water_near_them() {
    use glam::Vec3;
    use pyreal_engine::water::{ModelWater, Sim, SIM_POOLS, SIM_STEP, STEP_BYTES};
    let pond = ModelWater {
        object: 1,
        min: Vec2::new(2.0, 1.0),
        max: Vec2::new(8.0, 6.0),
        level: 260.0,
    };
    let far = ModelWater {
        min: Vec2::new(200.0, 200.0),
        max: Vec2::new(210.0, 210.0),
        ..pond
    };
    let mut sim = Sim::default();
    let eye = Vec3::new(4.0, 3.0, 262.0);
    let _ = sim.plan(100.0, eye, &[], &[], 0.0, &[pond, far]);
    let plan = sim.plan(100.0 + SIM_STEP + 1e-6, eye, &[], &[], 0.0, &[pond, far]);
    let step = &plan.steps[0];
    assert_eq!(step.len(), STEP_BYTES);
    let word = |at: usize| u32::from_le_bytes(step[at..at + 4].try_into().expect("four bytes"));
    let float = |at: usize| f32::from_bits(word(at));
    assert_eq!(word(56), 1, "one water taken");
    let pools = STEP_BYTES - SIM_POOLS * 20;
    assert_eq!(
        [
            float(pools),
            float(pools + 4),
            float(pools + 8),
            float(pools + 12)
        ],
        [2.0, 1.0, 8.0, 6.0]
    );
    assert_eq!(float(pools + SIM_POOLS * 16), 260.0);
}

/// Landscape Smoothing's offset in the land field: the cover reads it at the drawn ground's own
/// spacing, the drawn ground stands that far over retail's, and a body on it is lifted by it, one
/// high in the air not; without it nothing moves.
#[test]
fn the_drawn_offset_lifts_the_ground_and_what_stands_on_it() {
    use glam::Vec3;
    use pyreal_engine::drawn::{BLOCK_SIDE, SUB};
    assert!(pyreal_engine::renderer::source::cover()
        .contains(&format!("const DRAWN_SUB: i32 = {SUB};")));
    let mut f = LandField::new((10, 10), (1, 1), Vec2::ZERO);
    let block = BlockLand {
        block: (10, 10),
        heights: [10.0; 81],
        terrain: [1u16 << 2; 81],
        buildings: Vec::new(),
        footprints: Vec::new(),
        clearings: Vec::new(),
        drawn: None,
    };
    f.add_block(&block);
    f.finish(&WaterTable::default());
    let p = Vec2::new(50.0, 70.0);
    assert_eq!(f.drawn_offset(p), 0.0);
    assert_eq!(f.lift(Vec3::new(50.0, 70.0, 10.0)), 0.0);
    let mut g = LandField::new((10, 10), (1, 1), Vec2::ZERO);
    g.add_block(&BlockLand {
        drawn: Some(std::sync::Arc::new(vec![0.75; BLOCK_SIDE * BLOCK_SIDE])),
        ..block
    });
    g.finish(&WaterTable::default());
    assert_eq!(g.drawn.len(), BLOCK_SIDE * BLOCK_SIDE);
    assert!((g.drawn_offset(p) - 0.75).abs() < 1e-5);
    assert!((g.drawn_height(p).unwrap() - 10.75).abs() < 1e-5);
    assert!((g.lift(Vec3::new(50.0, 70.0, 10.0)) - 0.75).abs() < 1e-5);
    assert_eq!(g.lift(Vec3::new(50.0, 70.0, 30.0)), 0.0);
}

/// Scenery moves with the drawn ground and keeps its depth in it: on the ground, sunk into it or
/// buried far under it, it is lifted by the offset alone; high over it, not at all.
#[test]
fn scenery_under_the_ground_keeps_its_depth() {
    use pyreal_assets::CellLandblock;
    use pyreal_engine::drawn::{scenery_lift, Around};
    use pyreal_terrain::land::drawn::Knobs;
    let records = [(
        (10, 10),
        Some(CellLandblock {
            id: pyreal_primitives::DataId(0x0A0A_FFFF),
            lbi_exists: 0,
            terrain: [1u16 << 2; 81],
            height: [10; 81],
        }),
    )];
    let table = std::array::from_fn(|i| f32::from(u8::try_from(i).unwrap()));
    let src = Around {
        records: &records,
        table: &table,
    };
    let lift = |z: f32| {
        let at = Vec3::new(50.0, 70.0, z);
        scenery_lift(&|_, _| 0.75, &src, (10, 10), at, &Knobs::default())
    };
    for z in [10.0, 9.5, 8.0, -112.0] {
        assert!((lift(z) - 0.75).abs() < 1e-5, "{z}: {}", lift(z));
    }
    assert_eq!(lift(30.0), 0.0);
}

/// A fall from a pool at 60 down a face (painted running water, type 22) to a pool at 0: the
/// lower pool reaches `FOOT_REACH` past the fall's foot, so the water meets the face rather than
/// stopping halfway with a shore between; painted water with no pool level beside it keeps its
/// halfway edge.
#[test]
fn a_pool_runs_up_to_a_falls_foot() {
    use pyreal_engine::land::{FALL_TYPE, FOOT_REACH};
    let mut heights = [0.0; 81];
    let mut terrain = [1u16 << 2; 81];
    let fall = u16::try_from(FALL_TYPE).expect("a terrain type") << 2;
    for x in 0..9 {
        for y in 0..9 {
            let k = x * 9 + y;
            (terrain[k], heights[k]) = match y {
                0..=3 => (17 << 2, 60.0),
                4 => (fall, 0.0),
                _ => (17 << 2, 0.0),
            };
        }
    }
    // Painted water up on the bank at 30, beside no water level with it.
    terrain[8 * 9 + 2] = fall;
    heights[8 * 9 + 2] = 30.0;
    let mut f = LandField::new((10, 10), (1, 1), Vec2::ZERO);
    f.add_block(&BlockLand {
        block: (10, 10),
        heights,
        terrain,
        buildings: Vec::new(),
        footprints: Vec::new(),
        clearings: Vec::new(),
        drawn: None,
    });
    f.finish(&WaterTable::default());
    let foot = 4 * 9 + 4;
    assert!(f.is_fall(foot));
    assert!(
        (f.inside[foot] - FOOT_REACH).abs() < 1e-5,
        "{}",
        f.inside[foot]
    );
    let inside = |y: f32| {
        f.water_at(Vec2::new(96.0, y * 24.0))
            .expect("in the field")
            .1
    };
    assert!(
        inside(4.5) > 0.0,
        "halfway to the foot is water: {}",
        inside(4.5)
    );
    assert!(inside(4.0) > 0.0, "so is the foot: {}", inside(4.0));
    assert!(f.inside[2 * 9 + 8] <= -12.0, "{}", f.inside[2 * 9 + 8]);
    assert!((f.fall_share(Vec2::new(96.0, 96.0)) - 1.0).abs() < 1e-5);
    assert!(f.fall_share(Vec2::new(96.0, 6.0 * 24.0)).abs() < 1e-5);
}

/// A fall only three vertices wide, from a pool at 60 to a pool at 0, with grass along the cliff's
/// base beside its foot: the pool reaches the foot and the ground all along the cliff's base
/// under the pool above; no pool lies down the face, one does in the pool's cell.
#[test]
fn a_pool_runs_along_the_cliffs_base_beside_a_falls_foot() {
    use pyreal_engine::land::{FALL_TYPE, FOOT_REACH};
    let mut heights = [0.0; 81];
    let mut terrain = [1u16 << 2; 81];
    let fall = u16::try_from(FALL_TYPE).expect("a terrain type") << 2;
    for x in 0..9 {
        for y in 0..9 {
            let k = x * 9 + y;
            (terrain[k], heights[k]) = match y {
                0..=3 => (17 << 2, 60.0),
                4 if (3..=5).contains(&x) => (fall, 0.0),
                4 => (1 << 2, 0.0),
                _ => (17 << 2, 0.0),
            };
        }
    }
    let mut f = LandField::new((10, 10), (1, 1), Vec2::ZERO);
    f.add_block(&BlockLand {
        block: (10, 10),
        heights,
        terrain,
        buildings: Vec::new(),
        footprints: Vec::new(),
        clearings: Vec::new(),
        drawn: None,
    });
    f.finish(&WaterTable::default());
    let at = |x: usize| 4 * 9 + x;
    for x in 1..=7 {
        assert!(f.feet[at(x)], "({x}, 4)");
        assert!(
            (f.inside[at(x)] - FOOT_REACH).abs() < 1e-5,
            "({x}, 4): {}",
            f.inside[at(x)]
        );
    }
    assert!((f.fall_share(Vec2::new(48.0, 96.0)) - 1.0).abs() < 1e-5);
    assert!(
        f.no_pool(Vec2::new(4.5 * 24.0, 3.5 * 24.0)),
        "down the face"
    );
    assert!(
        !f.no_pool(Vec2::new(4.5 * 24.0, 4.5 * 24.0)),
        "the pool below"
    );
}

/// Moved in render space, the field takes its falls' edges, footprints and clearings with it.
#[test]
fn a_moved_field_moves_its_fall_edges_with_it() {
    use pyreal_engine::land::{Brink, Footprint};
    let mut f = LandField::new((10, 10), (1, 1), Vec2::new(5.0, 6.0));
    f.brinks.push(Brink {
        line: vec![Vec2::new(10.0, 10.0), Vec2::new(20.0, 10.0)],
        dirs: vec![Vec2::Y],
        level: 4.0,
        levels: vec![4.0, 4.0],
        drop: 3.0,
        look: 0,
    });
    f.footprints.push(Footprint {
        at: Vec2::new(1.0, 1.0),
        axis: Vec2::X,
        low: Vec2::ZERO,
        high: Vec2::ONE,
    });
    f.clearings.push(glam::Vec4::new(2.0, 2.0, 1.0, 0.0));
    let by = Vec2::new(1536.0, -768.0);
    f.translate(by);
    assert_eq!(f.origin, Vec2::new(5.0, 6.0) + by);
    assert_eq!(
        f.brinks[0].line,
        [Vec2::new(10.0, 10.0) + by, Vec2::new(20.0, 10.0) + by]
    );
    assert_eq!(f.brinks[0].levels, [4.0, 4.0]);
    assert_eq!(f.footprints[0].at, Vec2::new(1.0, 1.0) + by);
    assert_eq!(
        f.clearings[0],
        glam::Vec4::new(2.0 + by.x, 2.0 + by.y, 1.0, 0.0)
    );
}

/// A smoothed cell drawn coarser than the full mesh at every level, its edges keeping its own
/// vertices and a neighbour's (inside a block) or only their own level's (on a block's border):
/// its triangles face up (or stand on edge) and tile it once without a gap, keep to one of
/// retail's two halves, and run along each edge from kept vertex to kept vertex, so the cell
/// beside it shares them.
#[test]
#[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)] // a cell's few full quads
fn a_coarser_drawn_cell_tiles_its_halves_and_meets_its_edges_kept_vertices() {
    use pyreal_engine::drawn::SUB;
    use pyreal_engine::terrain::{cell_triangles, grid_set, LEVELS};
    assert!(LEVELS.iter().all(|n| SUB.is_multiple_of(*n)));
    let check = |n: usize, edges: [u16; 4], sw_to_ne: bool| {
        let tris = cell_triangles(n, edges, sw_to_ne);
        let at = |p: (usize, usize)| glam::IVec2::new(p.0 as i32, p.1 as i32);
        let full = SUB as i32;
        let mut area = 0;
        for t in &tris {
            let (a, b, c) = (at(t[0]), at(t[1]), at(t[2]));
            let twice = (b - a).perp_dot(c - a);
            assert!(twice >= 0, "{n} {edges:?} {sw_to_ne}: {t:?}");
            area += twice;
            let half = |p: glam::IVec2| {
                if sw_to_ne {
                    (p.y <= p.x, p.y >= p.x)
                } else {
                    (p.x + p.y <= full, p.x + p.y >= full)
                }
            };
            let h = [half(a), half(b), half(c)];
            assert!(h.iter().all(|h| h.0) || h.iter().all(|h| h.1), "{t:?}");
        }
        assert_eq!(area, 2 * full * full, "{n} {edges:?} {sw_to_ne}");
        let on = |p: (usize, usize)| {
            [
                (p.1 == 0, p.0),
                (p.1 == SUB, p.0),
                (p.0 == 0, p.1),
                (p.0 == SUB, p.1),
            ]
        };
        // Each inner side is two triangles' and each outer one's alone, and the outer ones run
        // from kept vertex to kept vertex.
        let mut sides = std::collections::HashMap::new();
        for t in &tris {
            for k in 0..3 {
                *sides.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1;
            }
        }
        let mut along: [Vec<(usize, usize)>; 4] = Default::default();
        for (&(p, q), &count) in &sides {
            assert_eq!(count, 1, "{n} {edges:?} {sw_to_ne} {p:?} {q:?}");
            let outer = (0..4).find(|&k| on(p)[k].0 && on(q)[k].0);
            let back = sides.get(&(q, p)).copied().unwrap_or(0);
            assert_eq!(
                back,
                usize::from(outer.is_none()),
                "{n} {edges:?} {p:?} {q:?}"
            );
            if let Some(k) = outer {
                let (a, b) = (on(p)[k].1, on(q)[k].1);
                along[k].push((a.min(b), a.max(b)));
            }
        }
        for (k, segments) in along.iter_mut().enumerate() {
            segments.sort_unstable();
            let kept: Vec<usize> = (0..=SUB).filter(|t| edges[k] & (1 << t) != 0).collect();
            let want: Vec<(usize, usize)> = kept.windows(2).map(|w| (w[0], w[1])).collect();
            assert_eq!(*segments, want, "{n} {edges:?} {sw_to_ne} edge {k}");
        }
    };
    for n in LEVELS {
        let inside: Vec<u16> = LEVELS.iter().map(|&l| grid_set(n) | grid_set(l)).collect();
        let border: Vec<u16> = LEVELS.iter().map(|&l| grid_set(l)).collect();
        let any: Vec<u16> = inside.iter().chain(&border).copied().collect();
        // The other two edges: the cell's own vertices, and every vertex.
        let rest = [grid_set(n), grid_set(SUB)];
        for sw_to_ne in [true, false] {
            for &a in &any {
                for &b in &any {
                    for &c in &rest {
                        for &d in &rest {
                            check(n, [a, c, b, d], sw_to_ne);
                            check(n, [c, a, d, b], sw_to_ne);
                        }
                    }
                }
            }
        }
    }
}

/// A bridge whose piers stand 4 m under its deck on a riverbed and whose ends rest on banks at the
/// deck's height: the ground under each end is a join past its footprint, one box an end, and the
/// deck over the river is none.
#[test]
fn a_bridges_ends_on_its_banks_are_joins_past_its_footprint() {
    use glam::{Affine3A, Vec3};
    use pyreal_engine::drawn::joins;
    let mut vertices = Vec::new();
    for y in [-3.0, 3.0] {
        for x in [-2.0, 2.0] {
            vertices.push(Vec3::new(x, y, 0.0));
        }
        for x in [-12.0, -6.0, 0.0, 6.0, 12.0] {
            vertices.push(Vec3::new(x, y, 4.0));
        }
    }
    let fp = Some([-2.0, -3.0, 2.0, 3.0]);
    let at = Affine3A::from_translation(Vec3::new(50.0, 50.0, 10.0));
    let bank = |x: f32, _: f32| {
        Some(if (40.0..=60.0).contains(&x) {
            10.0
        } else {
            14.0
        })
    };
    let mut got = joins(&vertices, fp, &at, &bank);
    got.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert_eq!(
        got,
        vec![[-12.0, -3.0, -12.0, 3.0], [12.0, -3.0, 12.0, 3.0]]
    );
    // A long wall's foot on rising ground: boxes no longer than the span, end to end.
    let wall: Vec<Vec3> = (0..=40).map(|k| Vec3::new(k as f32, 0.0, 0.0)).collect();
    let boxes = joins(&wall, None, &at, &|_, _| Some(10.0));
    assert_eq!(boxes.len(), 4);
    assert!(boxes.iter().all(|b| b[2] - b[0] <= 12.0));
    let dry = |_: f32, _: f32| Some(4.0);
    assert!(joins(&vertices, fp, &at, &dry).is_empty());
}
