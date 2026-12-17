//! Candeth Keep's blue pillars glowing and pulsing.
//!
//! Retail tops each pillar (setups 0x02000F8A to 0x02000F8C) with a blue glow born every 0.029 s
//! that shrinks to a third over its 0.03 s life: steady at 30 frames a second, strobing at any
//! faster rate. Here the glow is a steady blue orb ([`HUM`]) that brightens a little on a regular
//! beat ([`flare`]), lighting the cap as it does, and round it a deeper blue light swells and fades
//! slowly ([`pulse`]), lighting the cap with it. Retail's glow particles are not drawn.

use glam::Vec3;

/// The pillars, and the glow picture their caps carry.
pub const SETUPS: [u32; 3] = [0x0200_0F8A, 0x0200_0F8B, 0x0200_0F8C];
pub const GLOW: u32 = 0x0100_205D;

/// The orb's radius over the glow picture's half width at retail's largest, and its strength.
pub const HUM_SIZE: f32 = 0.2;
pub const HUM: f32 = 0.22;
/// The flare: how often it comes, seconds (half the pulse's swell); how long it takes to brighten
/// and to fade, seconds; how much it adds to the orb's strength, its radius and its whiteness; and
/// its light's share of a creature's at its brightest, and falloff, metres.
pub const FLARE_PERIOD: f64 = 0.65;
const FLARE_RISE: f32 = 0.09;
const FLARE_FADE: f32 = 0.09;
pub const FLARE: f32 = 0.13;
pub const FLARE_SIZE: f32 = 0.033;
pub const FLARE_WHITE: f32 = 0.17;
pub const FLASH_LAMP: f32 = 0.2;
pub const FLASH_FALLOFF: f32 = 4.0;
/// The pulse: how long one swell takes, seconds; its radius over the glow picture's half width at
/// retail's largest; its strength at its faintest and fullest; and its lamp's share of a
/// creature's light at its fullest, and falloff, metres.
pub const PULSE_PERIOD: f64 = 1.3;
pub const PULSE_SIZE: f32 = 0.45;
pub const PULSE_LEAST: f32 = 0.06;
pub const PULSE_MOST: f32 = 0.22;
pub const PULSE_LAMP: f32 = 0.45;
pub const PULSE_FALLOFF: f32 = 4.0;
/// How much of the green its deeper blue keeps.
const DEEP_GREEN: f32 = 0.45;
/// Each pillar's caps' middles in its own frame: on the column's axis (the middle of its top
/// ring), under the finial. Retail's glow stands 0.2 m off them.
const ONE_CAP: [Vec3; 1] = [Vec3::new(0.083, -0.143, 4.6)];
const TWO_CAPS: [Vec3; 2] = [Vec3::new(0.083, 1.257, 4.6), Vec3::new(0.083, -1.277, 4.6)];

/// The caps of pillar `setup` ([`SETUPS`]), in its own frame.
#[must_use]
pub fn caps(setup: u32) -> &'static [Vec3] {
    match setup {
        0x0200_0F8B => &ONE_CAP,
        0x0200_0F8A | 0x0200_0F8C => &TWO_CAPS,
        _ => &[],
    }
}

/// Whether `setup` is one of the pillars.
#[must_use]
pub fn is_pillar(setup: u32) -> bool {
    SETUPS.contains(&setup)
}

/// A pillar's seed from where it stands: the same every time its block loads.
#[must_use]
pub fn seed_at(cell: u32, at: Vec3) -> u32 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // centimetres in a block
    let (x, y) = ((at.x * 100.0) as u32, (at.y * 100.0) as u32);
    (cell ^ x.wrapping_mul(0x9E37_79B9) ^ y.wrapping_mul(0x85EB_CA77)) | 1
}

/// 0 to 1 from `seed` and a salt.
fn roll(seed: u32, salt: u32) -> f32 {
    let mut h = seed ^ salt.wrapping_mul(0x9E37_79B9);
    h = (h ^ (h >> 16)).wrapping_mul(0x7FEB_352D);
    h = (h ^ (h >> 15)).wrapping_mul(0x846C_A68B);
    h ^= h >> 16;
    #[allow(clippy::cast_precision_loss)] // 24 bits
    let v = (h & 0xFF_FFFF) as f32 / 16_777_215.0;
    v
}

/// How much cap `cap` of the pillar seeded `seed` flares at `clock`, 0 to 1: once every
/// [`FLARE_PERIOD`], brightening smoothly and fading away, each cap on its own phase.
#[must_use]
pub fn flare(seed: u32, cap: u32, clock: f64) -> f32 {
    let phase = f64::from(roll(seed ^ cap.wrapping_mul(0x27D4_EB2F), 13));
    #[allow(clippy::cast_possible_truncation)] // seconds into a beat
    let t = (((clock / FLARE_PERIOD + phase) % 1.0) * FLARE_PERIOD) as f32;
    if t < FLARE_RISE {
        let u = t / FLARE_RISE;
        u * u * (3.0 - 2.0 * u)
    } else {
        pyreal_primitives::num::math::expf(-(t - FLARE_RISE) / FLARE_FADE)
    }
}

/// The pulse at `clock` for the pillar seeded `seed`, 0 to 1: a slow, smooth swell and fade,
/// lingering a little at its faintest.
#[must_use]
pub fn pulse(seed: u32, clock: f64) -> f32 {
    let phase = f64::from(roll(seed, 12));
    #[allow(clippy::cast_possible_truncation)] // a share of a swell
    let u = ((clock / PULSE_PERIOD + phase) % 1.0) as f32;
    let s = 0.5 - 0.5 * pyreal_primitives::num::math::cosf(u * std::f32::consts::TAU);
    s * s * (3.0 - 2.0 * s)
}

/// The pulse's deeper blue from the glow picture's `colour`: its hue with the white taken out and
/// less green.
#[must_use]
pub fn deep(colour: Vec3) -> Vec3 {
    let c = colour / colour.max_element().max(1e-6);
    let grey = c.min_element();
    let c = ((c - Vec3::splat(grey)) / (1.0 - grey).max(1e-3)).max(Vec3::ZERO);
    let c = Vec3::new(c.x * DEEP_GREEN, c.y * DEEP_GREEN, c.z);
    c / c.max_element().max(1e-6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flare_comes_on_a_regular_beat_and_never_jumps() {
        let step = 1.0 / 60.0;
        let seen: Vec<f32> = (0..600)
            .map(|k| flare(0x1234_5671, 0, 100.0 + f64::from(k) * step))
            .collect();
        assert!(seen.iter().all(|f| (0.0..=1.0).contains(f)));
        // Smooth from frame to frame, even where a beat starts again.
        let most = seen
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max);
        assert!(most < 0.3, "{most} a frame");
        // Regular: each peak a beat after the last.
        let peaks: Vec<usize> = (1..seen.len() - 1)
            .filter(|&k| seen[k] > seen[k - 1] && seen[k] >= seen[k + 1] && seen[k] > 0.9)
            .collect();
        assert!(peaks.len() >= 12, "{peaks:?}");
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let beat = (FLARE_PERIOD * 60.0).round() as usize;
        assert!(peaks
            .windows(2)
            .all(|w| w[1] - w[0] + 1 >= beat && w[1] - w[0] <= beat + 1));
        // Its caps keep their own phases.
        assert!((flare(9, 0, 50.0) - flare(9, 1, 50.0)).abs() > 1e-3);
    }

    #[test]
    fn the_flare_is_a_third_of_what_it_was() {
        assert!((FLARE - 0.4 / 3.0).abs() < 0.01 && FLARE < HUM);
    }

    #[test]
    fn the_pulse_swells_and_fades_slowly() {
        let step = 1.0 / 60.0;
        let seen: Vec<f32> = (0..600)
            .map(|k| pulse(77, 100.0 + f64::from(k) * step))
            .collect();
        let lo = seen.iter().copied().fold(1.0f32, f32::min);
        let hi = seen.iter().copied().fold(0.0f32, f32::max);
        assert!(lo < 0.02 && hi > 0.98, "{lo} {hi}");
        // Smooth: no frame jumps more than a slow swell allows.
        let most = seen
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max);
        assert!(most < 0.08, "{most} a frame");
        // A swell lasts over a second, not a strobe's hundredths: few turns in ten seconds.
        let turns = seen
            .windows(3)
            .filter(|w| (w[1] - w[0]) * (w[2] - w[1]) < 0.0)
            .count();
        assert!(turns <= 20, "{turns} turns");
    }

    #[test]
    fn the_pulse_is_a_deeper_blue_than_the_glow() {
        let pale = Vec3::new(0.45, 0.55, 1.0);
        let d = deep(pale);
        assert!(d.z > 0.99 && d.x < 0.05 && d.y < 0.1, "{d:?}");
    }

    #[test]
    fn the_pillars_are_the_three_setups() {
        assert!(SETUPS.iter().all(|&s| is_pillar(s) && !caps(s).is_empty()));
        assert!(!is_pillar(0x0200_0F8D));
    }
}
