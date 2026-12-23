//! A 1999 world whose region lays its land with snow's ground ([`pyreal_engine::snowed`]), as a
//! server's winter does: its meadow is drawn with End of Retail's snow, and the grass, flowers and
//! the pack's plants thin out on it.

use std::sync::Arc;

use glam::Vec3;
use pyreal_dat::RetailDatStore;
use pyreal_engine::world::{ground_height, load_area, Area, AssetLoader, Region};
use pyreal_engine::{Camera, SkyLight};

/// A meadow west of Holtburg, all grass.
const MEADOW: u16 = 0xA9B3;

/// What the meadow shows: the frame's mean brightness below the horizon, the grass's clumps, the
/// flowers and the pack's plants.
struct Meadow {
    luma: f64,
    clumps: u32,
    flowers: u32,
    plants: u32,
}

fn meadow(store: &RetailDatStore, region: &Region) -> Meadow {
    let mut engine = super::engine();
    let mut loader = AssetLoader::with_pack(pyreal_engine::pack::EnginePack::new(Arc::new(
        super::cover::grass_pack(),
    )));
    load_area(
        &mut engine,
        &mut loader,
        store,
        region,
        Area {
            center: MEADOW,
            radius: 1,
        },
    );
    let world = engine.renderer.world_origin;
    let z = ground_height(store, region, MEADOW, 90.0, 90.0).expect("the ground");
    let camera = Camera {
        position: Vec3::new(
            f32::from(MEADOW >> 8) * 192.0 + 90.0 - world.x,
            f32::from(MEADOW & 0xFF) * 192.0 + 90.0 - world.y,
            z + 2.0,
        ),
        pitch: -0.5,
        far: 300.0,
        ..Camera::default()
    };
    let light = SkyLight::at(region, 0, 0.5);
    let (w, h) = (320usize, 180usize);
    let mut rgba = Vec::new();
    for _ in 0..3 {
        engine.renderer.clock += 1.0 / 60.0;
        rgba = engine
            .render_to_rgba(&camera, &light, (320, 180))
            .expect("a frame");
    }
    let cover = engine.renderer.cover.as_ref().expect("the pack's cover");
    let [near, middle, far] = cover.read_clumps(&engine.gpu);
    let (flowers, _) = cover.read_scatter(&engine.gpu);
    let plants = cover.read_counts(&engine.gpu).iter().flatten().sum();
    // The lower half, all ground.
    let lower = &rgba[w * h / 2 * 4..];
    let sum: f64 = lower
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]))
        .sum();
    #[allow(clippy::cast_precision_loss)]
    let luma = sum / (lower.len() / 4) as f64;
    Meadow {
        luma,
        clumps: near + middle + far,
        flowers,
        plants,
    }
}

/// The meadow under the world's own region is green and grassy; under a winter region it is
/// white, with a tenth or so of the grass, flowers and plants left.
fn winter_lays_the_meadow_with_snow(world: &str, store: &RetailDatStore) {
    let region = pyreal_world_data::landblock::load_region(store).expect("the region");
    let mut winter = region.clone();
    let land = pyreal_engine::snowed::land_types(&winter);
    pyreal_engine::snowed::lay_snow(&mut winter, &land);
    let green = meadow(store, &region);
    let white = meadow(store, &winter);
    eprintln!(
        "{world}: luma {:.1} -> {:.1}, clumps {} -> {}, flowers {} -> {}, plants {} -> {}",
        green.luma,
        white.luma,
        green.clumps,
        white.clumps,
        green.flowers,
        white.flowers,
        green.plants,
        white.plants
    );
    assert!(
        green.clumps > 1000 && green.plants > 100,
        "{world}: the meadow grows"
    );
    assert!(
        white.luma > green.luma + 30.0,
        "{world}: snow is drawn: {:.1} against {:.1}",
        white.luma,
        green.luma
    );
    assert!(
        white.clumps * 4 < green.clumps,
        "{world}: the grass thins out"
    );
    assert!(
        white.flowers * 4 <= green.flowers,
        "{world}: the flowers thin out"
    );
    assert!(
        white.plants * 4 < green.plants,
        "{world}: the plants thin out"
    );
}

/// An older world's files with End of Retail's beside them, as the client opens them.
fn with_later(dir: &std::path::Path) -> RetailDatStore {
    RetailDatStore::open_classic_with_modern(dir, &pyreal_dat::testing::dat_dir())
        .expect("the older files with End of Retail's beside")
}

#[test]
fn a_winter_region_lays_the_1999_meadow_with_snow() {
    let launch = pyreal_dat::testing::launch_dat_dir().expect("PYREAL_TEST_LAUNCH_DAT_DIR");
    winter_lays_the_meadow_with_snow("1999 with End of Retail", &with_later(&launch));
}

#[test]
fn a_winter_region_lays_the_1999_meadow_with_snow_without_later_files() {
    let store = pyreal_dat::testing::open_launch_store_or_fail();
    winter_lays_the_meadow_with_snow("1999 alone", &store);
}

#[test]
fn a_winter_region_lays_the_2005_meadow_with_snow() {
    let classic = pyreal_dat::testing::classic_dat_dir().expect("PYREAL_TEST_PRETOD_DAT_DIR");
    winter_lays_the_meadow_with_snow("2005 with End of Retail", &with_later(&classic));
}

#[test]
fn a_winter_region_lays_the_end_of_retail_meadow_with_snow() {
    let store = pyreal_dat::testing::open_store_or_fail();
    winter_lays_the_meadow_with_snow("End of Retail", &store);
}
