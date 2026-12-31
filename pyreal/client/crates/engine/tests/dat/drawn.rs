//! Landscape Smoothing over the retail dats: the drawn ground is retail's height plus the drawn
//! offset of `pyreal_terrain::land::drawn`, and retail's own triangles with it off.

use glam::{Vec2, Vec3};
use pyreal_engine::drawn::{Around, BLOCK_SIDE, STEP, SUB};
use pyreal_engine::land::LandField;
use pyreal_engine::terrain::build_block;
use pyreal_engine::world::Planner;
use pyreal_terrain::land::drawn::{retail_height, sample, BlockField};
use pyreal_terrain::land::mesh::height_table;
use pyreal_world_data::landblock::load_region;

use super::Requests;

/// Holtburg's block planned and its ground built, with Landscape Smoothing or without: every
/// vertex at retail's height plus the offset the terrain crate works out (nought with it off), the
/// offset rounding the ground somewhere and nought on the town's pins; the land field draws the
/// same heights and lifts a body standing there by about the offset.
#[test]
fn the_drawn_ground_is_retails_height_and_the_offset_and_retails_own_with_it_off() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = load_region(&store).expect("the region");
    let table = height_table(&region);
    let block = (0xA9, 0xB4);
    let started = std::time::Instant::now();
    let plain = Planner::new(&region).block(&store, &region, block);
    let plain_ms = started.elapsed().as_secs_f64() * 1e3;
    let started = std::time::Instant::now();
    let smooth = Planner::new(&region)
        .smoothing(2)
        .block(&store, &region, block);
    let smooth_ms = started.elapsed().as_secs_f64() * 1e3;
    eprintln!("Holtburg planned in {plain_ms:.1} ms, {smooth_ms:.1} ms smoothed");
    assert!(plain.drawn.is_none() && plain.land.as_ref().unwrap().drawn.is_none());
    let field: &BlockField = smooth.drawn.as_deref().expect("its drawn offset");
    let src = Around {
        records: &smooth.around,
        table: &table,
    };
    let lb = smooth.record.as_ref().expect("Holtburg's record");
    let corner = Vec2::new(0xA9 as f32, 0xB4 as f32) * 192.0;
    let retail = |p: Vec2| retail_height(&src, corner.x + p.x, corner.y + p.y);

    let off = build_block(
        lb,
        &region,
        &table,
        0xA9,
        0xB4,
        &|_, _| None,
        0,
        &mut Requests::default(),
        None,
    );
    assert_eq!(off.mesh.triangle_count(), 128);
    for v in &off.mesh.vertices {
        let p = Vec2::new(v.position[0], v.position[1]);
        assert!((v.position[2] - retail(p)).abs() < 5e-3, "{p}");
    }

    let on = build_block(
        lb,
        &region,
        &table,
        0xA9,
        0xB4,
        &|_, _| None,
        0,
        &mut Requests::default(),
        smooth.ground.as_deref(),
    );
    assert!((128..128 * SUB * SUB).contains(&on.mesh.triangle_count()));
    let mut most: f32 = 0.0;
    for v in &on.mesh.vertices {
        let p = Vec2::new(v.position[0], v.position[1]);
        let offset = sample(&field.offset, p.x, p.y);
        assert!((v.position[2] - (retail(p) + offset)).abs() < 5e-3, "{p}");
        most = most.max(offset.abs());
    }
    assert!(most > 0.2, "the offset rounds nothing: {most}");
    // The town's buildings keep their ground.
    let info = smooth.info.as_ref().expect("Holtburg's buildings");
    for b in &info.buildings {
        let (x, y) = (b.frame.origin.x, b.frame.origin.y);
        assert!(sample(&field.offset, x, y).abs() < 1e-4, "{x} {y}");
    }

    let mut land = LandField::new(block, (1, 1), Vec2::ZERO);
    land.add_block(smooth.land.as_ref().unwrap());
    land.finish(&pyreal_engine::water::WaterTable::default());
    let k = 37 * BLOCK_SIDE + 21;
    assert!(land.drawn.len() == BLOCK_SIDE * BLOCK_SIDE);
    let p = Vec2::new(21.0 * STEP, 37.0 * STEP) + Vec2::splat(0.5);
    let z = land.drawn_height(p).expect("in the field");
    assert!((z - (retail(p) + land.drawn_offset(p))).abs() < 5e-3);
    assert!((land.drawn_offset(p) - land.drawn[k]).abs() < 0.5);
    let lift = land.lift(p.extend(retail(p)));
    assert!((lift - land.drawn_offset(p)).abs() < 0.3, "{lift}");
    let none = LandField::new(block, (1, 1), Vec2::ZERO);
    assert_eq!(none.lift(Vec3::new(10.0, 10.0, 0.0)), 0.0);
}

/// Zaikhal's data keeps ten pillars of a shrine about 122 m under the town's grass. Landscape
/// Smoothing moves them with the ground and leaves them buried.
#[test]
fn pillars_buried_under_a_town_stay_buried() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = load_region(&store).expect("the region");
    let table = height_table(&region);
    let block = (0x80, 0x90);
    let plan = Planner::new(&region)
        .smoothing(3)
        .block(&store, &region, block);
    let src = Around {
        records: &plan.around,
        table: &table,
    };
    let corner = Vec2::new(0x80 as f32, 0x90 as f32) * 192.0;
    let info = plan.info.as_ref().expect("Zaikhal's objects");
    assert_eq!(plan.static_lifts.len(), info.objects.len());
    let mut buried = 0;
    for (o, lift) in info.objects.iter().zip(&plan.static_lifts) {
        let at = o.frame.origin;
        let ground = retail_height(&src, corner.x + at.x, corner.y + at.y);
        if ground - at.z > 100.0 {
            assert!(lift.abs() < 5.0, "{:?} is lifted {lift} m", o.id);
            buried += 1;
        }
    }
    assert_eq!(buried, 10);
}

/// Landscape Smoothing at High over the three by three blocks round Holtburg and round Arwic: the
/// drawn ground adds under half the triangles of the full 2 m mesh, lays every full vertex within
/// the strays of it (closer where a pin holds it), and two blocks put the same vertices on the
/// edge they share.
#[test]
#[allow(clippy::cast_possible_truncation)] // tenths of a metre along a block
fn the_drawn_ground_draws_fewer_triangles_within_a_few_centimetres_of_the_full_mesh() {
    use pyreal_engine::terrain::{STRAY_HEIGHT, STRAY_PINNED};
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = load_region(&store).expect("the region");
    let table = height_table(&region);
    for (x, y) in [(0xA9, 0xB4), (0xC6, 0xA9)] {
        let mut planner = Planner::new(&region).smoothing(3);
        let (mut added, mut full) = (0, 0);
        // Each block's vertices on its west and south edges, and on its east and north ones.
        let mut edges = std::collections::HashMap::new();
        for b in (x - 1..=x + 1).flat_map(|bx| (y - 1..=y + 1).map(move |by| (bx, by))) {
            let plan = planner.block(&store, &region, b);
            let lb = plan.record.as_ref().expect("a record");
            let heights = |gx: i32, gy: i32| -> Option<f32> {
                let (_, r) = plan
                    .around
                    .iter()
                    .find(|(k, _)| *k == (gx.div_euclid(8), gy.div_euclid(8)))?;
                let i = usize::try_from(gx.rem_euclid(8) * 9 + gy.rem_euclid(8)).ok()?;
                Some(table[usize::from(r.as_ref()?.height[i])])
            };
            let ground = plan.ground.as_deref().expect("its drawn ground");
            let g = build_block(
                lb,
                &region,
                &table,
                b.0,
                b.1,
                &heights,
                0,
                &mut Requests::default(),
                Some(ground),
            );
            added += g.mesh.triangle_count() - 128;
            full += 128 * SUB * SUB - 128;
            let field = plan.drawn.as_deref().expect("its offset");
            for v in 0..BLOCK_SIDE {
                for u in 0..BLOCK_SIDE {
                    let (px, py) = (u as f32 * STEP, v as f32 * STEP);
                    let (want, w) = field.at(px, py);
                    let stray = if w > 0.0 { STRAY_HEIGHT } else { STRAY_PINNED };
                    let got = ground.offsets[v * BLOCK_SIDE + u];
                    assert!(
                        (got - want).abs() <= stray + 1e-3,
                        "{b:?} {px} {py}: {got} {want}"
                    );
                }
            }
            let along = |axis: usize, at: f32| {
                let mut t: Vec<i32> = g
                    .mesh
                    .vertices
                    .iter()
                    .filter(|v| v.position[axis] == at)
                    .map(|v| (v.position[1 - axis] * 10.0).round() as i32)
                    .collect();
                t.sort_unstable();
                t.dedup();
                t
            };
            edges.insert((b, 0), (along(0, 0.0), along(1, 0.0)));
            edges.insert((b, 1), (along(0, 192.0), along(1, 192.0)));
        }
        let mut shared = 0;
        for (&(b, _), (east, north)) in edges.iter().filter(|(k, _)| k.1 == 1) {
            if let Some((west, _)) = edges.get(&((b.0 + 1, b.1), 0)) {
                assert_eq!(east, west, "{b:?} east");
                shared += 1;
            }
            if let Some((_, south)) = edges.get(&((b.0, b.1 + 1), 0)) {
                assert_eq!(north, south, "{b:?} north");
                shared += 1;
            }
        }
        assert_eq!(shared, 12);
        eprintln!("{x:X}{y:X}: {added} triangles added over retail, {full} at the full mesh");
        assert!(added * 2 < full, "{added} of {full}");
    }
}

/// Rithwic's bridge at High: its two end pieces (0x01000D71 in 0xC98C, 0x01000D72 in 0xC88C) rest
/// on the banks four metres over their piers' feet, and the ground under each end keeps retail's
/// height, where it had been drawn a metre under the end with the river showing between.
#[test]
fn rithwics_bridge_ends_keep_retails_ground() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = load_region(&store).expect("the region");
    let mut planner = Planner::new(&region).smoothing(3);
    for (block, x, y) in [((0xC9, 0x8C), 72.0, 185.0), ((0xC8, 0x8C), 168.0, 176.0)] {
        let plan = planner.block(&store, &region, block);
        let field = plan.drawn.as_deref().expect("its drawn offset");
        let (offset, weight) = field.at(x, y);
        assert!(
            weight < 1e-3 && offset.abs() < 0.01,
            "{block:?}: {offset} {weight}"
        );
        let ground = plan.ground.as_deref().expect("its drawn ground");
        assert!(ground.offset_at(x, y).abs() < 0.05, "{block:?}");
    }
}
