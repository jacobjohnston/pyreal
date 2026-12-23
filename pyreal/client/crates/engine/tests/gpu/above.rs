//! The world from straight above for the radar: Holtburg's ground and houses drawn, a drudge
//! standing in the middle left out, and the main view's own frame unchanged by it.

use std::sync::Arc;

use glam::Vec3;
use pyreal_engine::above::AboveView;
use pyreal_engine::body::Body;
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
