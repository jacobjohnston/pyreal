//! Soft vapour summed, not marched (`pyreal_engine::vapour`): its groups, its balls' map, its
//! noise and what its shader reads of them.

use pyreal_engine::diagnose::Diagnose;
use pyreal_engine::puffs::KIND_NAMES;
use pyreal_engine::renderer::source;
use pyreal_engine::vapour::{
    block, groups, held, map, map_place, noise, size, slot, soft, BALLS, GROUPS, NOISE, ROWS,
};

/// Soft vapour is summed unless `diagnose.txt` asks for the march; the other kinds are never summed.
#[test]
fn soft_vapour_is_summed_unless_the_march_is_asked_for() {
    assert!(!Diagnose::parse("").marched);
    let d = Diagnose::parse("marched");
    assert!(d.marched);
    assert_eq!(d.words(), ["marched"]);
    let summed: Vec<&str> = (0u8..)
        .zip(KIND_NAMES)
        .filter(|&(k, _)| soft(k))
        .map(|(_, n)| n)
        .collect();
    assert_eq!(summed, ["steam", "frost", "smoke", "haze", "gas", "fume"]);
}

/// Past what the table holds, the farthest bodies are left to the march; a body not to be summed
/// (no balls) is never held.
#[test]
fn the_table_holds_the_nearest_bodies() {
    assert_eq!(held(&[3, 0, 5]), [true, false, true]);
    let most = u32::try_from(BALLS).unwrap();
    assert_eq!(held(&[10, most - 5, 5]), [false, true, true]);
    assert_eq!(held(&[4, most, 1]), [true, false, true]);
}

/// Bodies with nothing translucent between them are drawn at once; past the most groups the
/// farthest share one.
#[test]
fn bodies_are_grouped_by_what_stands_between_them() {
    let far = [40.0, 30.0, 20.0, 10.0];
    assert_eq!(groups(&far, &[], 8), [0, 0, 0, 0]);
    assert_eq!(groups(&far, &[50.0, 5.0], 8), [0, 0, 0, 0]);
    assert_eq!(groups(&far, &[25.0, 24.0], 8), [0, 0, 1, 1]);
    assert_eq!(groups(&far, &[35.0, 25.0, 15.0], 8), [0, 1, 2, 3]);
    assert_eq!(groups(&far, &[35.0, 25.0, 15.0], 2), [0, 0, 0, 1]);
    assert!(groups(&[], &[1.0], 8).is_empty());
}

/// A half float's value.
#[allow(clippy::cast_precision_loss)]
fn whole(b: &[u8]) -> f32 {
    let v = u16::from_le_bytes([b[0], b[1]]);
    let (e, m) = (i32::from(v >> 10 & 31), f32::from(v & 0x3FF));
    if e == 0 {
        return 0.0;
    }
    (1.0 + m / 1024.0) * 2f32.powi(e - 15)
}

/// The map's texel for each ball gives back its body's first particle, its place and its number.
#[test]
fn the_balls_map_finds_each_balls_body() {
    let bytes = map(&[(3000, 2), (7, 1)]);
    assert_eq!(bytes.len(), 1024 * 8, "whole rows");
    assert_eq!(map_place(&bytes), (784, 1024, 1));
    let texels: Vec<Vec<f32>> = bytes[..3 * 8]
        .chunks(8)
        .map(|t| t.chunks(2).map(whole).collect())
        .collect();
    let read: Vec<(f32, f32, f32)> = texels
        .iter()
        .map(|t| (t[0] * 128.0 + t[1], t[2], t[3]))
        .collect();
    assert_eq!(
        read,
        [(3000.0, 0.0, 2.0), (3000.0, 1.0, 2.0), (7.0, 0.0, 1.0)]
    );
}

/// The baked noise is between none and all, about even, and its tiles' borders carry on into it.
#[test]
fn the_baked_noise_is_even_and_wraps() {
    let bytes = noise();
    let (w, h) = (NOISE.0 as usize, NOISE.1 as usize);
    assert_eq!(bytes.len(), w * h * 8);
    let at = |x: usize, y: usize, c: usize| whole(&bytes[(y * w + x) * 8 + c * 2..]);
    let mut sum = 0.0;
    for y in 0..98 {
        for x in 0..98 {
            let v = at(x, y, 0);
            assert!((0.0..=1.0).contains(&v), "{v}");
            sum += v;
        }
        // A tile's first column is its last but one again.
        assert!((at(0, y, 0) - at(96, y, 0)).abs() < 1e-3);
        // The next slice is the next tile.
        assert!((at(5, y, 1) - at(98 + 5, y, 0)).abs() < 1e-3);
    }
    let mean = sum / (98.0 * 98.0);
    assert!((0.4..0.6).contains(&mean), "{mean}");
}

/// The small picture is as large at 2160 lines as at 1080, and holds each group.
#[test]
fn the_small_picture_stays_small() {
    assert_eq!(
        [block(720), block(1080), block(2160), block(4320)],
        [2, 2, 4, 4]
    );
    assert_eq!(size(1920, 1080), size(3840, 2160));
    assert_eq!(size(3840, 2160), (960 * 4, 540 * 2));
    assert_eq!(slot(3840, 2160, GROUPS - 1), (2880.0, 540.0, 960.0, 540.0));
}

/// The shader's numbers are the engine's.
#[test]
fn the_shader_reads_the_tables_the_engine_writes() {
    let wgsl = source::forward();
    assert!(wgsl.contains(&format!(
        "const VAPOUR_NOISE_SIZE: vec2<f32> = vec2<f32>({:.1}, {:.1});",
        f64::from(NOISE.0),
        f64::from(NOISE.1)
    )));
    assert!(wgsl.contains("const VAPOUR_MAP: vec2<i32> = vec2<i32>(1024, 784);"));
    assert_eq!(NOISE.1, 784 + 3);
    assert_eq!((BALLS, ROWS), (3 * 1024, 8));
}
