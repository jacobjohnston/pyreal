//! A Frost Bolt's cold: retail's spinning star drawn as it is (the pack makes the star clear
//! ice, which glows evenly with the bolt's own light from inside, `fs_ice`), and with the enhanced
//! looks a softer light on what is round it ([`LIGHT`]), a ball of white light in the star only
//! where the lamps are not lit ([`core()`]), glints twinkling round it ([`glints`]), its
//! snowflakes drawn as a frost elemental's are
//! ([`crate::rime`]), each a point of ice ([`point`]) that now and then catches the light
//! ([`sparkle`]), motes of frost shed into its wake that sink and pale
//! ([`crate::spell_fire::Ember`] with `cold`), its light white and steady, and on impact a flash
//! of that light and a spray of motes.
//!
//! A Frost Bolt is retail's snowflake picture ([`FLAKES`]) on a stream emitted by the metre; its
//! impact is a burst of it. Without the enhanced looks its snowflakes are retail's pictures.

use glam::Vec3;
use pyreal_primitives::num::math;

/// Retail's snowflake, which a Frost Bolt streams and bursts with.
pub const FLAKES: [u32; 1] = [0x0100_112F];
/// The light inside the star: its radius over the stream's largest scale and its strength; the
/// faint light round it; its colour, white with a breath of ice.
pub const CORE_SIZE: f32 = 0.36;
pub const CORE_STRENGTH: f32 = 1.0;
pub const HALO_SIZE: f32 = 0.75;
pub const HALO_STRENGTH: f32 = 0.3;
pub const WHITE: Vec3 = Vec3::new(0.94, 0.97, 1.0);
/// How much of its setup's light a Frost Bolt lights what is round it with.
pub const LIGHT: f32 = 0.5;
/// How far toward the eye, over the scale, the light is drawn: the star's face, so the clear ice
/// in front of its middle does not hide it.
pub const FACE: f32 = 0.6;
/// The glints: how many, how far out over the scale, how big, and how fast they turn round it.
pub const GLINTS: u32 = 5;
const GLINT_OUT: f32 = 0.32;
pub const GLINT_SIZE: f32 = 0.06;
const GLINT_TURN: f32 = 2.2;
/// A flake's point of ice ([`crate::rime::FLAKE_LIGHT`]): how wide over the scale, least and most.
const POINT_SIZE: (f32, f32) = (0.02, 0.045);
/// The sparkles on its flakes ([`crate::rime::GLINT_LIGHT`]): one flake in this many, how wide
/// over the scale, and the least either is on screen, metres a metre away; no sparkle past this
/// far, metres.
pub const SPARKLE_ONE_IN: u32 = 2;
pub const SPARKLE_SIZE: f32 = 0.12;
pub const SPARKLE_LEAST: f32 = 0.0025;
pub const SPARKLE_FAR: f32 = 60.0;
/// How often a sparkle flares, radians a second, and how short its flare is (higher, shorter).
const SPARKLE_TWINKLE: f32 = 11.0;
const SPARKLE_FLARE: f32 = 5.0;

/// Whether `e` drawing picture `id` is a Frost Bolt's stream: its snowflake, by the metre.
#[must_use]
pub fn stream(id: u32, e: &pyreal_animation::data::ParticleEmitterInfo) -> bool {
    e.emitter_type & pyreal_animation::data::BIRTHRATE_PER_METER != 0 && FLAKES.contains(&id)
}

/// Whether `e` drawing picture `id` is a Frost Bolt's impact: a burst of its snowflake.
#[must_use]
pub fn burst(id: u32, e: &pyreal_animation::data::ParticleEmitterInfo) -> bool {
    crate::spell_fire::burst(e) && FLAKES.contains(&id)
}

/// Whether `e` drawing picture `id` sheds a Frost Bolt's snowflakes, which the enhanced looks
/// draw as points and glints of ice in place of their pictures.
#[must_use]
pub fn flakes(id: u32, e: &pyreal_animation::data::ParticleEmitterInfo) -> bool {
    stream(id, e) || burst(id, e)
}

/// 32 bits from a flake's seed.
fn mix(seed: u32) -> u32 {
    let mut h = seed.wrapping_mul(0x9E37_79B9);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h ^ (h >> 12)
}

/// How wide the point of ice of the flake seeded `seed` is, its stream `scale` at its largest,
/// seen from `far` metres: its own size, never so small it shimmers out.
#[must_use]
pub fn point(seed: u32, scale: f32, far: f32) -> f32 {
    #[allow(clippy::cast_precision_loss)] // 16 bits
    let u = (mix(seed) >> 16) as f32 / 65_535.0;
    ((POINT_SIZE.0 + (POINT_SIZE.1 - POINT_SIZE.0) * u) * scale).max(far * SPARKLE_LEAST)
}

/// The light inside the star, its stream `scale` at its largest: its radius and strength, a slow
/// shimmer on `seconds`.
#[must_use]
pub fn core(scale: f32, seed: u32, seconds: f64) -> (f32, f32) {
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)] // a beat's phase
    let t = (seconds % 3600.0) as f32 + (seed % 997) as f32 * 0.37;
    (
        CORE_SIZE * scale,
        CORE_STRENGTH * (0.92 + 0.08 * math::sinf(t * 7.0)),
    )
}

/// The glints round the star at `seconds`: each one's place from its middle and how much it
/// shows, turning round it and twinkling on and off.
#[must_use]
pub fn glints(scale: f32, seed: u32, seconds: f64) -> Vec<(Vec3, f32)> {
    #[allow(clippy::cast_possible_truncation)] // seconds into a turn
    let t = (seconds % 3600.0) as f32;
    (0..GLINTS)
        .map(|k| {
            #[allow(clippy::cast_precision_loss)]
            let kf = k as f32;
            let phase = kf / GLINTS as f32 * std::f32::consts::TAU + (seed % 97) as f32;
            let a = phase + t * GLINT_TURN;
            let tilt = math::sinf(phase * 1.7) * 0.8;
            let r = GLINT_OUT * scale;
            let at = Vec3::new(math::cosf(a) * r, math::sinf(a) * r * 0.6, tilt * r * 0.7);
            let blink = math::sinf(t * (5.0 + kf) + phase).max(0.0);
            (at, blink * blink)
        })
        .collect()
}

/// How much the flake seeded `seed` sparkles at `seconds`: a crystal that catches the light for a
/// moment and goes dark. Most flakes never do.
#[must_use]
pub fn sparkle(seed: u32, seconds: f64) -> f32 {
    let h = mix(seed);
    if !h.is_multiple_of(SPARKLE_ONE_IN) {
        return 0.0;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)] // a beat's phase
    let (t, phase) = ((seconds % 3600.0) as f32, ((h >> 8) % 6283) as f32 * 0.001);
    math::powf(
        math::sinf(t * SPARKLE_TWINKLE + phase).max(0.0),
        SPARKLE_FLARE,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_of_the_flakes_sparkle_each_for_a_moment() {
        let shows = |seed: u32| -> Vec<f32> {
            (0..120)
                .map(|k| sparkle(seed, f64::from(k) * 0.01))
                .collect()
        };
        let sparkling = (0..300u32)
            .filter(|&s| shows(s).iter().any(|&v| v > 0.5))
            .count();
        assert!((110..190).contains(&sparkling), "{sparkling} of 300");
        // One that sparkles is dark most of the time, and no two flare together.
        let (a, b) = (shows(0), shows(2));
        let lit = |v: &[f32]| v.iter().filter(|&&x| x > 0.1).count();
        assert!(lit(&a) > 5 && lit(&a) < 60, "{}", lit(&a));
        assert!(a.iter().zip(&b).any(|(x, y)| (x - y).abs() > 0.3));
        assert!(a.iter().all(|v| (0.0..=1.0).contains(v)));
    }

    #[test]
    fn a_flakes_point_is_small_and_never_shimmers_out() {
        let near: Vec<f32> = (0..50).map(|s| point(s, 1.0, 5.0)).collect();
        assert!(near.iter().all(|r| (0.02..=0.045).contains(r)));
        assert!(near.iter().any(|r| *r < 0.03) && near.iter().any(|r| *r > 0.035));
        assert!(point(7, 2.0, 5.0) > point(7, 1.0, 5.0));
        assert!((point(7, 1.0, 100.0) - 100.0 * SPARKLE_LEAST).abs() < 1e-6);
    }

    #[test]
    fn the_core_grows_with_the_star() {
        let (small, _) = core(1.0, 3, 1.0);
        let (large, s) = core(2.0, 3, 1.0);
        assert!(large > small && s > 0.8);
    }

    #[test]
    fn the_glints_turn_round_the_star_and_twinkle() {
        let a = glints(2.0, 9, 1.0);
        let b = glints(2.0, 9, 1.2);
        assert_eq!(a.len(), GLINTS as usize);
        assert!(
            a.iter().zip(&b).any(|(x, y)| x.0.distance(y.0) > 0.05),
            "they turn"
        );
        assert!(a.iter().all(|(p, _)| p.length() < GLINT_OUT * 2.0 * 1.3));
        assert!(a.iter().chain(&b).any(|g| g.1 < 0.05) && a.iter().chain(&b).any(|g| g.1 > 0.5));
    }
}
