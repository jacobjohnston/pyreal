//! A see-through ground over another surface's UI blurs it as it blurs the world: the overlay
//! gives it a later round and clears the picture under it, and the composite shows the window
//! behind blurred under the one in front, not sharp through it.

use pyreal_engine::overlay::{Blend, Overlay, Sampling, Vertex};
use pyreal_engine::{Camera, SkyLight};

const WHITE: u64 = 1;
const SIZE: (u32, u32) = (256, 144);
/// The window behind (opaque, striped) and the one in front (half see-through), in pixels: left,
/// top, right, bottom.
const BACK: [u32; 4] = [16, 16, 160, 128];
const FRONT: [u32; 4] = [96, 40, 240, 136];

/// `r` (pixels) as two triangles in `colour`.
fn quad(r: [u32; 4], colour: u32) -> Vec<Vertex> {
    #[allow(clippy::cast_precision_loss)]
    let v = |x: u32, y: u32| Vertex {
        position: [
            x as f32 / SIZE.0 as f32 * 2.0 - 1.0,
            1.0 - y as f32 / SIZE.1 as f32 * 2.0,
            0.0,
        ],
        colour,
        uv: [0.5, 0.5],
        grey: 0.0,
    };
    let (a, b, c, d) = (v(r[0], r[1]), v(r[2], r[1]), v(r[2], r[3]), v(r[0], r[3]));
    vec![a, b, c, a, c, d]
}

/// White stripes two pixels wide, two apart, over `r`: what a blur takes away.
fn stripes(r: [u32; 4]) -> Vec<Vertex> {
    (r[0]..r[2])
        .step_by(4)
        .flat_map(|x| quad([x, r[1], (x + 2).min(r[2]), r[3]], 0xFFFF_FFFF))
        .collect()
}

fn ground(r: [u32; 4]) -> (u32, u32, u32, u32) {
    (r[0], r[1], r[2] - r[0], r[3] - r[1])
}

/// The two windows, the back one's surface first.
fn draw(o: &mut Overlay) {
    let s = Sampling::default();
    o.begin();
    o.push_backdrop(ground(BACK), 1.0, 1);
    o.push(WHITE, Blend::Image, s, &quad(BACK, 0xFF20_2020), None);
    o.push(WHITE, Blend::Image, s, &stripes(BACK), None);
    o.push_backdrop(ground(FRONT), 1.0, 2);
    o.push(WHITE, Blend::Image, s, &quad(FRONT, 0x8040_4040), None);
}

/// How far the columns of `rgba` (`SIZE`) over `r` stray from their mean, mean over the rows:
/// high for sharp stripes, low for blurred ones.
fn stripe_contrast(rgba: &[u8], r: [u32; 4]) -> f64 {
    let at = |x: u32, y: u32| f64::from(rgba[((y * SIZE.0 + x) * 4) as usize]);
    let mut sum = 0.0;
    let mut n = 0.0;
    for y in r[1]..r[3] {
        let row: Vec<f64> = (r[0]..r[2]).map(|x| at(x, y)).collect();
        #[allow(clippy::cast_precision_loss)]
        let mean = row.iter().sum::<f64>() / row.len() as f64;
        sum += row.iter().map(|v| (v - mean).abs()).sum::<f64>();
        #[allow(clippy::cast_precision_loss)]
        {
            n += row.len() as f64;
        }
    }
    sum / n
}

#[test]
fn a_window_over_a_window_blurs_it_and_the_flat_draw_shows_it_sharp() {
    let mut engine = super::engine();
    let mut overlay = Overlay::new(&engine.gpu);
    overlay.upload(&engine.gpu, WHITE, 1, 1, &[vec![255, 255, 255, 255]]);
    let camera = Camera {
        far: 100.0,
        ..Camera::default()
    };
    // Where both windows are, clear of the front one's edges by more than the blur's reach.
    let both = [112, 56, 152, 120];
    // Where the back window is alone.
    let alone = [24, 24, 88, 120];
    let mut look = |layered: bool| {
        draw(&mut overlay);
        let ui = overlay.finish_layered(&engine.gpu, SIZE, layered);
        let rounds: Vec<u32> = ui.backdrops.iter().map(|b| b.round).collect();
        let below = ui.below.is_some();
        let picture =
            pyreal_engine::read_texture(&engine.gpu, overlay.texture().expect("the picture"), 4);
        engine.renderer.ui = Some(ui);
        let out = engine
            .render_to_rgba(&camera, &SkyLight::default(), SIZE)
            .expect("a frame");
        // The picture's alpha where both windows are.
        let alpha = picture[((88 * SIZE.0 + 130) * 4 + 3) as usize];
        (rounds, below, alpha, out)
    };
    let (rounds, below, alpha, flat) = look(false);
    assert_eq!((rounds, below), (vec![0, 0], false));
    assert_eq!(alpha, 255, "drawn flat, the back window is under the front");
    let (rounds, below, alpha, layered) = look(true);
    assert_eq!((rounds, below), (vec![0, 1], true));
    assert!(
        alpha.abs_diff(0x80) <= 2,
        "the picture is cleared under the front window: {alpha}"
    );
    let (sharp, blurred) = (
        stripe_contrast(&flat, both),
        stripe_contrast(&layered, both),
    );
    let (alone_flat, alone_layered) = (
        stripe_contrast(&flat, alone),
        stripe_contrast(&layered, alone),
    );
    eprintln!(
        "stripes under the front window: flat {sharp:.1}, layered {blurred:.1}; alone {alone_flat:.1}, {alone_layered:.1}"
    );
    assert!(sharp > 20.0, "drawn flat, the stripes show sharp: {sharp}");
    assert!(
        blurred < sharp / 4.0,
        "layered, the stripes are blurred away: {blurred} against {sharp}"
    );
    assert!(
        (alone_layered - alone_flat).abs() < 1.0,
        "the back window itself is as sharp either way: {alone_flat} {alone_layered}"
    );
}

#[test]
fn windows_side_by_side_need_no_later_round() {
    let engine = super::engine();
    let mut overlay = Overlay::new(&engine.gpu);
    overlay.upload(&engine.gpu, WHITE, 1, 1, &[vec![255, 255, 255, 255]]);
    let s = Sampling::default();
    overlay.begin();
    let left = [8, 8, 120, 136];
    let right = [136, 8, 248, 136];
    overlay.push_backdrop(ground(left), 1.0, 1);
    overlay.push(WHITE, Blend::Image, s, &quad(left, 0xFF20_2020), None);
    overlay.push_backdrop(ground(right), 1.0, 2);
    overlay.push(WHITE, Blend::Image, s, &quad(right, 0xFF20_2020), None);
    let ui = overlay.finish_layered(&engine.gpu, SIZE, true);
    let rounds: Vec<u32> = ui.backdrops.iter().map(|b| b.round).collect();
    assert_eq!(rounds, vec![0, 0]);
    assert!(ui.below.is_none());
}
