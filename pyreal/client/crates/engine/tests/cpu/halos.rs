//! How a lamp's halo moves ([`pyreal_engine::glow::sway`]).

use pyreal_engine::glow::{sway, HELD};

const RATE: f64 = 60.0;

/// A minute of a light of `seed`, 60 times a second.
fn minute(seed: u32) -> Vec<f32> {
    (0..3600)
        .map(|k| sway(seed, 312_876_716.0 + f64::from(k) / RATE))
        .collect()
}

#[allow(clippy::cast_precision_loss)] // a few thousand frames
fn mean(v: &[f32]) -> f32 {
    v.iter().sum::<f32>() / v.len() as f32
}

/// How alike `a` and `b` move, 1 in step.
fn alike(a: &[f32], b: &[f32]) -> f32 {
    let (ma, mb) = (mean(a), mean(b));
    let of = |x: &[f32], mx: f32, y: &[f32], my: f32| -> f32 {
        x.iter().zip(y).map(|(x, y)| (x - mx) * (y - my)).sum()
    };
    of(a, ma, b, mb) / (of(a, ma, a, ma) * of(b, mb, b, mb)).sqrt()
}

/// A halo keeps its brightness on average, never strobes or goes dark, never clips, and has no
/// beat of a second, as its particles have; and no two keep step.
#[test]
fn a_halo_sways_unevenly_about_its_own_brightness() {
    let runs: Vec<Vec<f32>> = (1..=24).map(|s| minute(s * 7919)).collect();
    let all = runs.concat();
    assert!((mean(&all) - 1.0).abs() < 0.04, "mean {}", mean(&all));
    for v in &runs {
        let (lo, hi) = v
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, h), x| (l.min(*x), h.max(*x)));
        assert!(lo > 0.4 && hi * HELD < 1.0 + 1e-6, "{lo} to {hi}");
        let step = v
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(step < 0.08, "jumps {step} in a frame");
        for beat in [60, 62] {
            let k = alike(&v[..3600 - beat], &v[beat..]);
            assert!(k < 0.9, "repeats after {beat} frames: {k}");
        }
    }
    for w in runs.windows(2) {
        let k = alike(&w[0], &w[1]);
        assert!(k < 0.75, "two lights in step, {k}");
    }
}
