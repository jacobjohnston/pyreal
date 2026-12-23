//! The sun kept where it belongs: none in sealed rooms, little through a building's walls, no disc
//! at night and none mirrored in falling water.

use glam::Vec3;
use pyreal_engine::renderer::{Calibration, Exposure};
use pyreal_engine::world::Area;
use pyreal_engine::{Camera, Engine, SkyLight};
use pyreal_primitives::num::math::{asinf, atan2f};

const SIZE: (u32, u32) = (320, 180);

/// The `n`th frame from `camera`, the bounce light begun again.
fn draw(engine: &mut Engine, camera: &Camera, light: &SkyLight, n: u32) -> Vec<u8> {
    engine.renderer.probe_frames = 0;
    let mut frame = Vec::new();
    for _ in 0..n {
        frame = engine.render_to_rgba(camera, light, SIZE).expect("a frame");
    }
    frame
}

/// Settles the eye on what `camera` sees and holds it there.
fn hold_exposure(engine: &mut Engine, camera: &Camera, light: &SkyLight) {
    engine.renderer.exposure = Exposure::Auto { compensation: 0.0 };
    engine.renderer.frame_seconds = Some(0.5);
    draw(engine, camera, light, 8);
    engine.renderer.exposure =
        Exposure::Manual(engine.renderer.post.read_state(&engine.gpu).exposure);
}

/// Each pixel's most changed channel.
fn changes<'a>(a: &'a [u8], b: &'a [u8]) -> impl Iterator<Item = u8> + 'a {
    let (a, b) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
    a.iter()
        .zip(b)
        .map(|(x, y)| (0..3).map(|c| x[c].abs_diff(y[c])).max().unwrap_or(0))
}

/// `light` with its sun moved under the ground.
fn sun_moved(light: &SkyLight) -> SkyLight {
    let mut moved = *light;
    moved.sun_dir = -Vec3::Z;
    moved
}

/// A camera in the middle of the room `id`, at eye height.
fn in_room(engine: &Engine, id: u32, yaw: f32) -> Camera {
    let v = engine
        .cells
        .cells()
        .iter()
        .find(|c| c.id == id)
        .and_then(|c| c.volume.as_ref())
        .expect("the room");
    Camera {
        position: Vec3::new(
            v.center.x,
            v.center.y,
            (v.min.z + 1.6).min(v.center.z.max(v.min.z + 0.8)),
        ),
        yaw,
        pitch: -0.15,
        far: 300.0,
        cell: Some(id),
        ..Camera::default()
    }
}

/// Where the sun stands changes nothing in a dungeon.
#[test]
fn the_sun_changes_nothing_in_a_sealed_dungeon() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let area = Area {
        center: 0x0007,
        radius: 0,
    };
    let mut engine = super::light::loaded(&store, &region, area);
    engine.renderer.lod_bias = 0.4;
    engine.renderer.air.level = 2;
    let noon = SkyLight::at(&region, 0, 0.5);
    let rooms: Vec<u32> = engine.cells.cells().iter().map(|c| c.id).collect();
    for &id in rooms.iter().step_by(rooms.len() / 8) {
        for yaw in [0.1, 3.2] {
            let camera = in_room(&engine, id, yaw);
            hold_exposure(&mut engine, &camera, &noon);
            assert!(!engine.visibility.outside(), "{id:08X} is sealed");
            let a = draw(&mut engine, &camera, &noon, 4);
            let b = draw(&mut engine, &camera, &sun_moved(&noon), 4);
            // Lively flames and noise alone.
            let lit = changes(&a, &b).filter(|&d| d > 24).count();
            assert_eq!(lit, 0, "{id:08X} toward {yaw}: pixels the sun changed");
        }
    }
}

/// The sun on the land outside brings a closed corner of a house next to nothing through its walls.
#[test]
fn a_houses_walls_keep_the_suns_bounce_out() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let area = Area {
        center: 0xA9B4,
        radius: 0,
    };
    let mut engine = super::light::loaded(&store, &region, area);
    if !engine.gpu.rays() {
        eprintln!("no ray queries: no bounce light to test");
        return;
    }
    engine.renderer.bloom = 0.0;
    let noon = SkyLight::at(&region, 0, 0.5);
    for id in [0xA9B4_0112, 0xA9B4_0124] {
        let camera = in_room(&engine, id, 0.4);
        hold_exposure(&mut engine, &camera, &noon);
        let a = draw(&mut engine, &camera, &noon, 14);
        let b = draw(&mut engine, &camera, &sun_moved(&noon), 14);
        let points = super::light::world_points(&engine, &camera, SIZE);
        let indoors: Vec<f64> = changes(&a, &b)
            .zip(&points)
            .filter(|(_, p)| {
                p.is_some_and(|p| {
                    let before = p + (camera.position - p).normalize_or_zero() * 0.05;
                    engine.cells.cell_at(before).is_some()
                })
            })
            .map(|(d, _)| f64::from(d))
            .collect();
        #[allow(clippy::cast_precision_loss)]
        let mean = indoors.iter().sum::<f64>() / indoors.len().max(1) as f64;
        assert!(indoors.len() > 10_000, "{id:08X}: the room fills the view");
        assert!(
            mean < 0.8,
            "{id:08X}: the sun changed the room by {mean:.2}"
        );
    }
}

/// The dats' sun stands over the horizon all night; the sky without Enhanced Lighting shows its
/// disc by day alone.
#[test]
fn no_sun_hangs_in_the_night_sky() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut engine = super::engine();
    engine.renderer.calibration = Calibration::Retail;
    let white = |engine: &mut Engine, time: f32| {
        let light = SkyLight::at(&region, 0, time);
        let d = light.sun_dir;
        let camera = Camera {
            position: Vec3::new(96.0, 60.0, 50.0),
            yaw: atan2f(-d.x, d.y),
            pitch: asinf(d.z),
            ..Camera::default()
        };
        let frame = draw(engine, &camera, &light, 2);
        let (pixels, _) = frame.as_chunks::<4>();
        pixels
            .iter()
            .filter(|p| p[..3].iter().all(|&c| c > 200))
            .count()
    };
    assert!(white(&mut engine, 0.5) > 20, "the noon sun shows");
    assert_eq!(white(&mut engine, 0.0), 0, "a sun at midnight");
}

/// Falling water mirrors the sky without a round sun in it, which no shadow would hide.
#[test]
fn falling_water_mirrors_no_sun_disc() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let area = Area {
        center: 0xF418,
        radius: 1,
    };
    let mut engine = super::light::loaded(&store, &region, area);
    engine.renderer.bloom = 0.0;
    let brinks = &engine.land.as_ref().expect("the land").brinks;
    let fall = brinks.get(2).expect("the fall");
    let (mid, first, last) = (
        fall.line[fall.line.len() / 2],
        fall.line[0],
        fall.line[fall.line.len() - 1],
    );
    let foot = fall.level - fall.drop;
    let side = (last - first).normalize_or(glam::Vec2::X).perp();
    let at = (mid - side * 22.0).extend(foot + 4.0);
    let to = (mid.extend(foot + fall.drop * 0.5) - at).normalize();
    let camera = Camera {
        position: at,
        yaw: atan2f(-to.x, to.y),
        pitch: asinf(to.z),
        far: 600.0,
        ..Camera::default()
    };
    let noon = SkyLight::at(&region, 0, 0.5);
    hold_exposure(&mut engine, &camera, &noon);
    engine.renderer.frame_seconds = Some(0.0);
    let a = draw(&mut engine, &camera, &noon, 3);
    // The physical light takes nothing from the dats' sun colour but the disc.
    let mut none = noon;
    none.sun = Vec3::ZERO;
    let b = draw(&mut engine, &camera, &none, 3);
    let disc = changes(&a, &b).filter(|&d| d > 4).count();
    assert!(disc < 20, "{disc} pixels of a mirrored sun");
}
