//! The world from straight above for the radar: Holtburg's ground and houses drawn, a drudge
//! standing in the middle left out, and the main view's own frame unchanged by it.

use std::sync::Arc;

use glam::{Vec2, Vec3};
use pyreal_engine::above::AboveView;
use pyreal_engine::body::Body;
use pyreal_engine::stream::Stream;
use pyreal_engine::world::{ground_height, load_area, Area, AssetLoader};
use pyreal_engine::{Camera, Engine, SkyLight};
use pyreal_primitives::{DataId, Frame, Quat, Vec3 as DVec3};
use pyreal_world_data::anim_assets::DatAnimAssets;

use super::engine;

/// A drudge, which moves by motion table 0x09000008.
const DRUDGE: DataId = DataId(0x0200_07DD);

/// The picture `view` asks for, waited for.
fn above(engine: &mut Engine, view: AboveView, light: &SkyLight) -> Vec<u8> {
    assert!(engine.draw_above(view, light).expect("the picture starts"));
    assert!(
        !engine.draw_above(view, light).expect("a second ask"),
        "a picture on its way is not started again"
    );
    engine.gpu.wait();
    let (drawn, rgba) = engine.take_above().expect("the picture is back");
    assert_eq!(drawn, view);
    assert_eq!(rgba.len(), (view.size * view.size * 4) as usize);
    rgba
}

/// A frame's dither moves a pixel by a level from one frame to the next, so pictures are the same
/// when no channel is further apart than this.
const NOISE: u8 = 2;

/// How many pixels of `a` and `b` are further apart than [`NOISE`] in any channel.
fn apart(a: &[u8], b: &[u8]) -> usize {
    a.as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .filter(|(x, y)| (0..3).any(|c| x[c].abs_diff(y[c]) > NOISE))
        .count()
}

/// Saves `rgba` (`size` square) as a PPM under `PYREAL_ABOVE_OUT`, when it names a folder.
fn keep(name: &str, rgba: &[u8], size: u32) {
    let Ok(dir) = std::env::var("PYREAL_ABOVE_OUT") else {
        return;
    };
    let mut ppm = format!("P6 {size} {size} 255\n").into_bytes();
    for px in rgba.as_chunks::<4>().0 {
        ppm.extend_from_slice(&px[..3]);
    }
    std::fs::write(std::path::Path::new(&dir).join(format!("{name}.ppm")), ppm)
        .expect("the picture is written");
}

#[test]
fn holtburg_from_above_shows_the_town_and_leaves_out_a_drudge() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut engine = engine();
    engine.renderer.exposure = pyreal_engine::renderer::Exposure::Manual(1.0);
    let mut loader = AssetLoader::default();
    load_area(
        &mut engine,
        &mut loader,
        &store,
        &region,
        Area {
            center: 0xA9B4,
            radius: 1,
        },
    );
    let (x, y) = (96.0, 60.0);
    let z = ground_height(&store, &region, 0xA9B4, x, y).expect("the ground");
    let light = SkyLight::at(&region, 0, 0.5);
    let wide = AboveView {
        centre: Vec3::new(x, y, z),
        across: 300.0,
        size: 256,
    };
    let town = above(&mut engine, wide, &light);
    keep("holtburg-300", &town, wide.size);
    // The ground and the roofs: many colours, none of it the empty sky.
    let mut colours: Vec<[u8; 3]> = town
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| [p[0] >> 3, p[1] >> 3, p[2] >> 3])
        .collect();
    colours.sort_unstable();
    colours.dedup();
    assert!(colours.len() > 200, "{} colours", colours.len());

    // The pictures the radar asks for at its full reach and zoomed out twice, to look at;
    // `PYREAL_ABOVE_SIZE` sets both sides in pixels.
    if std::env::var("PYREAL_ABOVE_OUT").is_ok() {
        let side = |d: u32| {
            std::env::var("PYREAL_ABOVE_SIZE")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(d)
        };
        for (across, size) in [(225.0, side(384)), (875.0, side(512))] {
            let view = AboveView {
                across,
                size,
                ..wide
            };
            let rgba = above(&mut engine, view, &light);
            keep(&format!("holtburg-{across}"), &rgba, size);
        }
    }
    let near = AboveView {
        across: 40.0,
        ..wide
    };
    let main_camera = Camera {
        position: Vec3::new(x, y, z + 60.0),
        pitch: -1.2,
        far: 300.0,
        ..Camera::default()
    };
    let main_before = engine
        .render_to_rgba(&main_camera, &light, (160, 90))
        .expect("a frame");
    let empty = above(&mut engine, near, &light);
    keep("empty-40", &empty, near.size);
    let mut body = Body::new(
        Arc::new(DatAnimAssets::new(Arc::clone(&store))),
        DRUDGE,
        None,
        Frame::new(DVec3::new(x, y, z), Quat::IDENTITY),
    )
    .expect("a drudge");
    body.place(&mut engine, &mut loader, &store);
    let with_drudge = above(&mut engine, near, &light);
    keep("drudge-40", &with_drudge, near.size);
    assert_eq!(
        apart(&empty, &with_drudge),
        0,
        "the drudge is left out of the picture from above"
    );
    // The main view sees it from the same height; the picture from above did not disturb it.
    let seen = Camera {
        position: Vec3::new(
            x,
            y - 0.01,
            z + 40.0 / 2.0 / pyreal_primitives::num::math::tanf(15f32.to_radians()),
        ),
        pitch: -89.9f32.to_radians(),
        fov_y: 30f32.to_radians(),
        far: 400.0,
        ..Camera::default()
    };
    let main_drudge = engine
        .render_to_rgba(&seen, &light, (256, 256))
        .expect("a frame");
    body.remove_all(&mut engine);
    // Its far shadow stays for the one frame that cascade sits out (`shadows::Turns`).
    engine
        .render_to_rgba(&seen, &light, (256, 256))
        .expect("a frame");
    let main_empty = engine
        .render_to_rgba(&seen, &light, (256, 256))
        .expect("a frame");
    assert!(
        apart(&main_drudge, &main_empty) > 20,
        "the main view draws the drudge where the picture from above does not"
    );
    let main_after = engine
        .render_to_rgba(&main_camera, &light, (160, 90))
        .expect("a frame");
    assert_eq!(
        apart(&main_before, &main_after),
        0,
        "the main view's frame is the same after pictures from above"
    );
}

/// Past the exact cells the picture from above draws a far land of its own, with none in the world:
/// no hole to the empty sky out to its corners, and none of it where the exact cells reach alone.
#[test]
fn a_wide_picture_from_above_has_ground_past_the_exact_cells_without_far_terrain() {
    let (store, region) = super::stream::setup();
    let mut engine = engine();
    engine.renderer.exposure = pyreal_engine::renderer::Exposure::Manual(1.0);
    let mut loader = AssetLoader::default();
    // The shortest Landscape Draw Distance: no far terrain past the square.
    let mut stream = Stream::new(Arc::clone(&store), Arc::clone(&region), 4, 4, &loader);
    let (block, eye) = ((0xA9, 0xB4), Vec2::new(96.0, 60.0));
    super::stream::settle(&mut stream, &mut engine, &mut loader, block, eye);
    assert!(engine.far.is_none(), "no far terrain at this distance");
    let z = ground_height(&store, &region, 0xA9B4, eye.x, eye.y).expect("the ground");
    let light = SkyLight::at(&region, 0, 0.5);
    let view = AboveView {
        centre: stream.block_origin(block) + eye.extend(z),
        across: 3450.0,
        size: 256,
    };
    let bare = above(&mut engine, view, &light);
    assert!(
        !stream.land_above(&mut engine, &mut loader, block, view.across / 2.0),
        "asked for, and not there at once"
    );
    wait_for_land(
        &mut stream,
        &mut engine,
        &mut loader,
        block,
        eye,
        view.across,
    );
    assert!(engine.far.is_none(), "the world itself has no more land");
    let whole = above(&mut engine, view, &light);
    keep("holtburg-bare-3450", &bare, view.size);
    keep("holtburg-whole-3450", &whole, view.size);
    // The outer eighth all round lies past the square: one flat colour without the land.
    let rim = |rgba: &[u8]| {
        let n = view.size as usize;
        let mut c: Vec<[u8; 3]> = (0..n * n)
            .filter(|i| {
                let (x, y) = (i % n, i / n);
                x.min(n - 1 - x).min(y.min(n - 1 - y)) < n / 8
            })
            .map(|i| [rgba[i * 4] >> 3, rgba[i * 4 + 1] >> 3, rgba[i * 4 + 2] >> 3])
            .collect();
        c.sort_unstable();
        c.dedup();
        c.len()
    };
    let (bare, whole) = (rim(&bare), rim(&whole));
    assert!(
        whole > 60 && whole > bare * 4,
        "{bare} colours, then {whole}"
    );
}

/// West of Yaraq the open sea is one tone: what lies at the near square's edge does not run on over
/// the far sea's bed.
#[test]
fn the_far_sea_is_as_dark_beside_a_headland_as_beside_open_water() {
    let (store, region) = super::stream::setup();
    let mut engine = engine();
    engine.renderer.exposure = pyreal_engine::renderer::Exposure::Manual(1.0);
    let mut loader = AssetLoader::default();
    let mut stream = Stream::new(Arc::clone(&store), Arc::clone(&region), 4, 4, &loader);
    let (block, eye) = ((0x7D, 0x64), Vec2::new(96.0, 96.0));
    super::stream::settle(&mut stream, &mut engine, &mut loader, block, eye);
    let across = 3450.0;
    wait_for_land(&mut stream, &mut engine, &mut loader, block, eye, across);
    let view = AboveView {
        centre: stream.block_origin(block) + eye.extend(0.0),
        across,
        size: 512,
    };
    let rgba = above(&mut engine, view, &SkyLight::at(&region, 0, 0.5));
    keep("yaraq-sea-3450", &rgba, view.size);
    // The mean green of the sea's pixels 10 to 80 across in these rows.
    let green = |rows: std::ops::Range<usize>| {
        let n = rows.len() * 70;
        let of = |y: usize| (10..80).map(move |x| (y * 512 + x) * 4 + 1);
        let sum: u32 = rows.flat_map(of).map(|i| u32::from(rgba[i])).sum();
        f64::from(sum) / n as f64
    };
    // Level with a headland at the square's edge, then with open water there.
    let (land, water) = (green(165..187), green(196..212));
    assert!((land - water).abs() < 2.0, "{land:.1} and {water:.1}");
}

/// The streamed land's picture from above has its land once the planners answer.
fn wait_for_land(
    stream: &mut Stream,
    engine: &mut Engine,
    loader: &mut AssetLoader,
    block: (i32, i32),
    eye: Vec2,
    across: f32,
) {
    for _ in 0..10_000 {
        stream.update(engine, loader, block, eye);
        if stream.land_above(engine, loader, block, across / 2.0) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("the land never came");
}

/// Not a claim: the pictures the radar asks for at each zoom over streamed land, into
/// `PYREAL_ABOVE_OUT`, and with `PYREAL_ABOVE_TIMES` set the cost of each, still and on a run.
/// `PYREAL_ABOVE_SPOTS` names the places ("name:A9B4:96:60,..."), `PYREAL_ABOVE_PACK` the base
/// pack, `PYREAL_ABOVE_FAR` the far terrain's blocks (12), `PYREAL_ABOVE_ACROSS` the metres
/// across ("225,875,1725,3450").
#[test]
#[ignore = "an instrument: set PYREAL_ABOVE_OUT"]
fn draw_the_land_under_the_radar_at_each_zoom_and_time_it() {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    if var("PYREAL_ABOVE_OUT").is_none() {
        return;
    }
    let spots = var("PYREAL_ABOVE_SPOTS").unwrap_or_else(|| "holtburg:A9B4:96:60".into());
    let far = var("PYREAL_ABOVE_FAR").map_or(12, |v| v.parse().expect("blocks"));
    let widths: Vec<f32> = var("PYREAL_ABOVE_ACROSS")
        .unwrap_or_else(|| "225,875,1725,3450".into())
        .split(',')
        .map(|v| v.parse().expect("metres"))
        .collect();
    let (store, region) = super::stream::setup();
    let light = SkyLight::at(&region, 0, 0.5);
    let mut engine = engine();
    let mut loader = var("PYREAL_ABOVE_PACK").map_or_else(AssetLoader::default, |p| {
        let pack = pyreal_engine::pack::EnginePack::open(std::path::Path::new(&p));
        AssetLoader::with_pack(pack.expect("the pack"))
    });
    loader.snowy_types = Some(pyreal_engine::weather::snowy_types(&region));
    for spot in spots.split(',') {
        let f: Vec<&str> = spot.split(':').collect();
        let id = u16::from_str_radix(f[1], 16).expect("a block");
        let block = (i32::from(id >> 8), i32::from(id & 0xFF));
        let eye = Vec2::new(f[2].parse().expect("x"), f[3].parse().expect("y"));
        engine.clear_world(&mut loader);
        let mut stream = Stream::new(Arc::clone(&store), Arc::clone(&region), 4, far, &loader);
        stream.finish(&mut engine, &mut loader, block, eye);
        let z = ground_height(&store, &region, id, eye.x, eye.y).expect("the ground");
        let camera = |stream: &Stream, at: Vec2| Camera {
            position: stream.block_origin(block) + at.extend(z + 3.0),
            pitch: -0.1,
            far: 2500.0,
            ..Camera::default()
        };
        let still = camera(&stream, eye);
        engine
            .render_to_rgba(&still, &light, (1920, 1080))
            .expect("a frame");
        for &across in &widths {
            let t = std::time::Instant::now();
            if across / 2.0 > pyreal_engine::above::EXACT_REACH {
                wait_for_land(&mut stream, &mut engine, &mut loader, block, eye, across);
            }
            let land_ms = t.elapsed().as_secs_f64() * 1e3;
            let view = AboveView {
                centre: stream.block_origin(block) + eye.extend(z),
                across,
                size: 512,
            };
            let rgba = above(&mut engine, view, &light);
            keep(&format!("{}-{across}", f[0]), &rgba, view.size);
            println!("{} {across} m: land ready in {land_ms:.1} ms", f[0]);
            if var("PYREAL_ABOVE_TIMES").is_none() {
                continue;
            }
            let (mut cpu, mut whole) = (Vec::new(), Vec::new());
            for _ in 0..60 {
                engine.gpu.wait();
                let t = std::time::Instant::now();
                engine.draw_above(view, &light).expect("a picture");
                cpu.push(t.elapsed().as_secs_f64() * 1e3);
                engine.gpu.wait();
                whole.push(t.elapsed().as_secs_f64() * 1e3);
                engine.take_above();
            }
            for v in [&mut cpu, &mut whole] {
                v.sort_by(f64::total_cmp);
            }
            let held = pyreal_engine::memory::device_memory(&engine.gpu).map_or(0, |m| m.used);
            println!(
                "{} {across} m: a picture {:.2} ms on the processor, {:.2} ms with the card (median), {:.2} ms (95th); {} MB held",
                f[0], cpu[30], whole[30], whole[57], held >> 20
            );
        }
        if var("PYREAL_ABOVE_TIMES").is_none() {
            continue;
        }
        // A run of 400 m east, two thirds of a metre a frame, with no picture and at each zoom,
        // each asked for again a fifth of the radar's reach on, as the radar does.
        for across in std::iter::once(0.0).chain(widths.iter().copied()) {
            engine.clear_world(&mut loader);
            engine.drop_above();
            let mut stream = Stream::new(Arc::clone(&store), Arc::clone(&region), 4, far, &loader);
            stream.finish(&mut engine, &mut loader, block, eye);
            let (mut frames, mut pictures, mut last) = (Vec::new(), 0, f32::MIN);
            for n in 0..600u16 {
                let on = f32::from(n) / 1.5;
                let at = eye + Vec2::new(on, 0.0);
                #[allow(clippy::cast_possible_truncation)] // LINT-OK: a few blocks.
                let now = (block.0 + (at.x / 192.0).floor() as i32, block.1);
                let within = Vec2::new(at.x.rem_euclid(192.0), at.y);
                let t = std::time::Instant::now();
                stream.update(&mut engine, &mut loader, now, within);
                let wide = across / 2.0 > pyreal_engine::above::EXACT_REACH;
                if across > 0.0
                    && on - last >= across / 2.0 / 1.4 * 0.2
                    && (!wide || stream.land_above(&mut engine, &mut loader, now, across / 2.0))
                {
                    let centre = stream.block_origin(now) + within.extend(z);
                    let view = AboveView {
                        centre,
                        across,
                        size: 512,
                    };
                    engine.draw_above(view, &light).expect("a picture");
                    (pictures, last) = (pictures + 1, on);
                }
                let eye = Camera {
                    position: stream.block_origin(now) + within.extend(z + 3.0),
                    ..still
                };
                engine
                    .render_to_rgba(&eye, &light, (1920, 1080))
                    .expect("a frame");
                engine.take_above();
                frames.push(t.elapsed().as_secs_f64() * 1e3);
            }
            let mean = frames.iter().sum::<f64>() / 600.0;
            frames.sort_by(f64::total_cmp);
            println!(
                "{} run {across} m: {pictures} pictures; a frame {mean:.2} ms (mean), {:.2} ms (99th), {:.2} ms (most)",
                f[0], frames[593], frames[599]
            );
        }
    }
}
