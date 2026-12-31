//! The rain's wet ground on Holtburg: the open ground changes as it soaks, while the ground under
//! a roof by the open shed and a room's floor do not.

use glam::{Vec2, Vec3};
use pyreal_engine::weather::Fall;
use pyreal_engine::world::{ground_height, load_area, Area, AssetLoader};
use pyreal_engine::{Camera, Engine, SkyLight};

const SIZE: (u32, u32) = (96, 96);

/// A few frames from `camera` with the ground `wet` (0 to 1) and no puddles, the clock held so
/// the drops and splashes stand still: the last.
fn look(engine: &mut Engine, camera: &Camera, light: &SkyLight, wet: f32) -> Vec<u8> {
    let mut rgba = Vec::new();
    for _ in 0..4 {
        engine.renderer.weather.wet = wet;
        engine.renderer.weather.puddles = 0.0;
        rgba = engine.render_to_rgba(camera, light, SIZE).expect("a frame");
    }
    rgba
}

fn mean_difference(a: &[u8], b: &[u8]) -> f64 {
    let sum: u64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| u64::from(x.abs_diff(*y)))
        .sum();
    #[allow(clippy::cast_precision_loss)]
    let m = sum as f64 / a.len().max(1) as f64;
    m
}

/// Writes `rgba` as `<name>.ppm` into $PYREAL_TEST_OUT, if set.
fn keep(name: &str, rgba: &[u8]) {
    let Some(dir) = std::env::var_os("PYREAL_TEST_OUT") else {
        return;
    };
    let mut out = format!("P6\n{} {}\n255\n", SIZE.0, SIZE.1).into_bytes();
    for p in rgba.as_chunks::<4>().0 {
        out.extend_from_slice(&p[..3]);
    }
    let _ = std::fs::write(std::path::Path::new(&dir).join(format!("{name}.ppm")), out);
}

/// How much soaking the ground changes the view from `camera`, and what two dry views differ by.
fn soaking(engine: &mut Engine, name: &str, camera: &Camera, light: &SkyLight) -> (f64, f64) {
    let dry = look(engine, camera, light, 0.0);
    let dry_again = look(engine, camera, light, 0.0);
    let wet = look(engine, camera, light, 1.0);
    keep(&format!("{name}-dry"), &dry);
    keep(&format!("{name}-wet"), &wet);
    (
        mean_difference(&dry, &wet),
        mean_difference(&dry, &dry_again),
    )
}

/// Looking down from a metre over `p` on Holtburg's ground.
fn down_at(
    store: &pyreal_dat::RetailDatStore,
    region: &pyreal_engine::world::Region,
    p: Vec2,
) -> Camera {
    let z = ground_height(store, region, 0xA9B4, p.x, p.y).expect("the ground");
    Camera {
        position: Vec3::new(p.x, p.y, z + 1.0),
        pitch: -1.5,
        fov_y: 0.7,
        far: 300.0,
        ..Camera::default()
    }
}

/// The roofs hold the shelter map's highest and lowest over each metre and 5 texels past it, nothing
/// standing past the map's edge.
fn roofs_hold_the_map(engine: &Engine) {
    use pyreal_engine::weather::{ROOFS_SIDE, SHELTER_SIDE};
    let (map, roofs) = engine.renderer.weather.read_roofs(&engine.gpu);
    let (side, past) = (SHELTER_SIDE as usize, 5);
    let step = side / ROOFS_SIDE as usize;
    let mut stood = 0;
    for (k, r) in roofs.as_chunks::<2>().0.iter().enumerate() {
        let (x, y) = (
            k % ROOFS_SIDE as usize * step,
            k / ROOFS_SIDE as usize * step,
        );
        let edge = x == 0 || y == 0 || x + step == side || y + step == side;
        let (mut high, mut low) = (1.0_f32, if edge { 1.0_f32 } else { 0.0 });
        for v in y.saturating_sub(past)..(y + step + past).min(side) {
            for d in &map[v * side + x.saturating_sub(past)..v * side + (x + step + past).min(side)]
            {
                high = high.min(*d);
                low = low.max(*d);
            }
        }
        assert_eq!(*r, [high, low], "at {x}, {y}");
        stood += usize::from(high < 1.0);
    }
    assert!(stood > 0, "something stands on the map");
}

#[test]
fn the_rain_wets_the_open_ground_and_not_under_a_roof_or_in_a_room() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut engine = super::engine();
    let mut loader = AssetLoader::default();
    load_area(
        &mut engine,
        &mut loader,
        &store,
        &region,
        Area {
            center: 0xA9B4,
            radius: 0,
        },
    );
    engine.renderer.weather.hard_types = pyreal_engine::weather::hard_types(&region);
    // A fixed exposure: the eye's adaptation runs on the wall clock between frames.
    engine.renderer.exposure = pyreal_engine::post::Exposure::Manual(1.0);
    let light = SkyLight::at(&region, 0, 0.5);
    // The open shed south of the square: rain falling round it, its shelter map drawn.
    let shed = Vec2::new(80.0, 113.0);
    let near = down_at(&store, &region, shed);
    engine.renderer.weather.falls(Fall::Rain, false);
    for _ in 0..8 {
        engine.renderer.clock += 1.0;
        engine.render_to_rgba(&near, &light, SIZE).expect("a frame");
    }
    let at = engine
        .renderer
        .shelter
        .expect("the shelter map is drawn in the rain");
    roofs_hold_the_map(&engine);
    let ground = |p: Vec2| ground_height(&store, &region, 0xA9B4, p.x, p.y);
    let grid: Vec<Vec2> = (0..=60)
        .flat_map(|j| {
            (0..=60).map(move |i| shed + Vec2::new(i as f32, j as f32) * 0.5 - Vec2::splat(15.0))
        })
        .collect();
    let over = engine
        .renderer
        .weather
        .shelter_heights(&engine.gpu, &at, &grid);
    let roofed = |k: usize| {
        let p = grid[k];
        over[k].zip(ground(p)).is_some_and(|(h, z)| h > z + 2.0)
    };
    // Deep under a roof: roofed a metre and a half round; wholly open: nothing within four metres.
    const SIDE: usize = 61;
    let all_round = |k: usize, reach: usize, f: &dyn Fn(usize) -> bool| {
        let (i, j) = (k % SIDE, k / SIDE);
        i >= reach
            && j >= reach
            && i + reach < SIDE
            && j + reach < SIDE
            && (j - reach..=j + reach).all(|y| (i - reach..=i + reach).all(|x| f(y * SIDE + x)))
    };
    let under = (0..grid.len())
        .find(|&k| all_round(k, 3, &roofed))
        .map(|k| grid[k])
        .expect("ground deep under the shed's roof");
    let open = (0..grid.len())
        .find(|&k| all_round(k, 8, &|k| over[k].is_none()))
        .map(|k| grid[k])
        .expect("open ground near the shed");

    let (wet, floor) = soaking(&mut engine, "open", &down_at(&store, &region, open), &light);
    eprintln!("open ground at {open}: soaked {wet:.2}, two dry frames {floor:.2}");
    assert!(
        wet > floor + 5.0,
        "the open ground soaks: {wet} against {floor}"
    );
    let (wet, floor) = soaking(
        &mut engine,
        "roof",
        &down_at(&store, &region, under),
        &light,
    );
    eprintln!("under the roof at {under}: soaked {wet:.2}, two dry frames {floor:.2}");
    assert!(
        wet < floor + 0.5,
        "the ground under the roof stays dry: {wet} against {floor}"
    );

    // A room of Holtburg's, looking down at its floor from inside it.
    let (id, eye) = engine
        .cells
        .cells()
        .iter()
        .find_map(|c| {
            let v = c.volume.as_ref()?;
            (v.max.z - v.min.z > 2.5)
                .then(|| (c.id, Vec3::new(v.center.x, v.center.y, v.min.z + 1.5)))
        })
        .expect("a room");
    let room = Camera {
        position: eye,
        pitch: -1.4,
        far: 300.0,
        cell: Some(id),
        ..Camera::default()
    };
    let (wet, floor) = soaking(&mut engine, "room", &room, &light);
    eprintln!("in room {id:#X}: soaked {wet:.2}, two dry frames {floor:.2}");
    assert!(
        wet < floor + 0.5,
        "nothing in the room is wet: {wet} against {floor}"
    );
}

/// The rain's wet ground and puddles go with the water: with it off, or in the client's own light,
/// soaked ground looks as it does dry, and nothing asks for the shelter map once the rain stops.
#[test]
fn the_ground_stays_dry_while_the_water_is_off() {
    use pyreal_engine::renderer::Calibration;
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut engine = super::engine();
    let mut loader = AssetLoader::default();
    load_area(
        &mut engine,
        &mut loader,
        &store,
        &region,
        Area {
            center: 0xA9B4,
            radius: 0,
        },
    );
    engine.renderer.exposure = pyreal_engine::post::Exposure::Manual(1.0);
    let light = SkyLight::at(&region, 0, 0.5);
    let camera = down_at(&store, &region, Vec2::new(130.0, 50.0));
    let mut look = |calibration, water, wet| {
        let mut rgba = Vec::new();
        for _ in 0..4 {
            let r = &mut engine.renderer;
            (r.calibration, r.water_on) = (calibration, water);
            (r.weather.wet, r.weather.puddles) = (wet, wet);
            rgba = engine
                .render_to_rgba(&camera, &light, SIZE)
                .expect("a frame");
        }
        (rgba, engine.renderer.shelter.is_some())
    };
    for (calibration, water, wets) in [
        (Calibration::Physical, true, true),
        (Calibration::Physical, false, false),
        (Calibration::Retail, true, false),
        (Calibration::Retail, false, false),
    ] {
        let (dry, _) = look(calibration, water, 0.0);
        let (wet, sheltered) = look(calibration, water, 1.0);
        let change = mean_difference(&dry, &wet);
        eprintln!("{calibration:?}, water {water}: soaked {change:.2}");
        assert_eq!(
            change > 2.0,
            wets,
            "{calibration:?}, water {water}: {change}"
        );
        assert!(
            wets || change < 0.5,
            "{calibration:?}, water {water}: {change}"
        );
        assert_eq!(sheltered, wets, "{calibration:?}, water {water}");
    }
}
