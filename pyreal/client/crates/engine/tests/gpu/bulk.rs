//! Objects drawn in bulk ([`pyreal_engine::bulk`]) make the picture they make one at a time.

use glam::Vec3;
use pyreal_engine::renderer::Exposure;
use pyreal_engine::world::Area;
use pyreal_engine::{Camera, SkyLight};

use super::light::{holtburg_eye, loaded};

const SIZE: (u32, u32) = (480, 270);
/// The most a channel may differ, of 255.
const STEPS: u8 = 4;

/// How many pixels differ between `a` and `b`, and the most a channel does.
fn differing(a: &[u8], b: &[u8]) -> (usize, u8) {
    let (a, b) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
    let differ = a.iter().zip(b).filter(|(a, b)| a != b);
    let most = |(a, b): (&[u8; 4], &[u8; 4])| (0..4).map(|c| a[c].abs_diff(b[c])).max();
    let most = differ.clone().filter_map(most).max().unwrap_or(0);
    (differ.count(), most)
}

/// Holtburg from a few places along a turning walk, its sun shadows drawn, one at a time, in bulk
/// and one at a time again.
#[test]
fn a_town_draws_alike_in_bulk_and_one_at_a_time() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let area = Area {
        center: 0xA9B4,
        radius: 1,
    };
    let mut e = loaded(&store, &region, area);
    e.renderer.anti_aliasing = false;
    e.renderer.exposure = Exposure::Manual(0.3);
    e.renderer.frame_seconds = Some(0.0);
    let start = holtburg_eye(&store, &region);
    let light = SkyLight::at(&region, 0, 0.4);
    for k in [0.0f32, 1.0, 2.0, 3.0, 4.0] {
        let camera = Camera {
            position: start.position + Vec3::new(0.4 * k, 0.8 * k, 0.0),
            yaw: start.yaw + 0.25 * k,
            ..start
        };
        let mut frame = |bulk: bool| {
            e.renderer.bulk_draws = bulk;
            // The view settles before the frame that counts.
            for _ in 0..3 {
                e.render_to_rgba(&camera, &light, SIZE).expect("a frame");
            }
            let seen = e.render_to_rgba(&camera, &light, SIZE).expect("a frame");
            (seen, e.renderer.object_draws)
        };
        let (single, (draws, calls)) = frame(false);
        let (bulk, (bulk_draws, bulk_calls)) = frame(true);
        let (again, _) = frame(false);
        println!(
            "view {k}: {draws} draws, {calls} and {bulk_calls} calls; bulk {:?}, again {:?}",
            differing(&single, &bulk),
            differing(&single, &again)
        );
        // Two frames of one view drawn the same way are a step or two apart.
        assert!(differing(&single, &bulk).1 <= STEPS, "view {k}");
        assert_eq!((draws, calls), (bulk_draws, draws));
        assert!(
            bulk_calls * 2 < draws,
            "{draws} draws in {bulk_calls} calls"
        );
    }
}

#[test]
fn this_card_draws_runs_right() {
    let gpu = pyreal_engine::Gpu::headless().expect("a GPU");
    let t = std::time::Instant::now();
    assert!(pyreal_engine::bulk::draws_right(&gpu));
    println!("checked in {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
}

#[test]
fn an_empty_scene_draws_in_bulk() {
    let mut e = super::engine();
    e.renderer.bulk_draws = true;
    for _ in 0..2 {
        e.render_to_rgba(&Camera::default(), &SkyLight::default(), (64, 64))
            .expect("a frame");
    }
    assert_eq!(e.renderer.object_draws, (0, 0));
}
