//! A spell's flame: a bolt's stream of flame puffs (emitted by the metre, riding the bolt) and the
//! burst it ends in (a finite spray). Both are drawn as retail's puffs ([`crate::roles::spell_flame`]
//! keeps them from the body-fire role), so a bolt keeps retail's size at each level and its shape.
//!
//! With the enhanced looks the flame burns hotter round its puffs:
//! - a yellow-hot core glowing where the stream's puffs burn brightest ([`core()`]), growing with them;
//! - embers shed into its wake ([`Ember`]), a share of its puffs each throwing one off that keeps
//!   some of the bolt's speed, then slows, rises and cools from yellow to red;
//! - its light flickering in its colour ([`light`]);
//! - on impact a flash of that light ([`flash`]) and a spray of embers thrown out from the burst.
//!
//! Frost's motes ([`crate::spell_frost`]) are embers too, cold ones.
//!
//! The core and the embers are balls of light ([`crate::particles::Look::Heat`]) drawn on the
//! puffs' own card; the embers are kept and stepped by [`crate::particles::Particles`].

use glam::Vec3;
use pyreal_animation::data::{ParticleEmitterInfo, BIRTHRATE_PER_METER};
use pyreal_primitives::num::math;

/// The most embers alive at once, and how long a puff's seed is remembered once it shed one.
pub const MOST: usize = 384;
pub const REMEMBERED: f64 = 3.0;
/// A stream sheds an ember for one puff in this many, a burst for one in this many.
pub const SHED_EVERY: u32 = 1;
pub const BURST_EVERY: u32 = 1;
/// An ember's life, seconds, least and most.
const LIFE: (f32, f32) = (0.6, 1.3);
/// An ember's radius over its stream's puffs' starting scale, and its least, metres.
const EMBER_SIZE: f32 = 0.05;
const EMBER_LEAST: f32 = 0.05;
/// The share of its bolt's speed an ember keeps as it is shed, so the wake trails close behind.
const CARRIED: f32 = 0.55;
/// How fast an ember is thrown off a stream and out of a burst, metres a second; how fast it
/// rises, metres a second each second; and how fast the air slows it, a share a second.
const SHED_SPEED: f32 = 0.9;
const BURST_SPEED: f32 = 5.0;
const RISE: f32 = 0.9;
const DRAG: f32 = 2.5;
/// How fast a mote of frost sinks, metres a second each second.
const SINK: f32 = 0.7;
/// A mote of frost's last colour, the pale of ice.
const FROST: Vec3 = Vec3::new(0.72, 0.86, 1.0);
/// The core's radius over the stream's puffs' starting scale, and how bright it is; and the faint
/// heat round it, as wide over the scale and as bright.
const CORE_SIZE: f32 = 0.17;
const CORE_STRENGTH: f32 = 0.85;
pub const HALO_SIZE: f32 = 0.55;
pub const HALO_STRENGTH: f32 = 0.3;
/// The colour a flame burns at its hottest, and how much of it the core and a new ember take.
const HOT: Vec3 = Vec3::new(1.0, 0.88, 0.55);
const WHITE_HOT: f32 = 0.65;
/// How bright an ember burns, and how far out half a ball's light lies (over its half width).
pub const EMBER_STRENGTH: f32 = 0.9;
pub const SPREAD: f32 = 0.33;
/// Embers' last colour, a dull red.
const COOL: Vec3 = Vec3::new(0.7, 0.07, 0.01);
/// How long an impact's flash lasts, seconds, and its light's intensity and falloff at the
/// largest burst (scaled by the burst's puffs).
pub const FLASH_SECONDS: f32 = 0.6;
pub const FLASH_INTENSITY: f32 = 9.0;
pub const FLASH_FALLOFF: f32 = 9.0;

/// Whether `e` is a bolt's stream: emitted by the metre, riding its bolt.
#[must_use]
pub fn stream(e: &ParticleEmitterInfo) -> bool {
    e.emitter_type & BIRTHRATE_PER_METER != 0 && e.is_parent_local != 0
}

/// Whether `e` is a burst: a finite spray, as an impact's is.
#[must_use]
pub fn burst(e: &ParticleEmitterInfo) -> bool {
    e.total_particles > 0 && e.emitter_type & BIRTHRATE_PER_METER == 0
}

/// A spark left by a spell's flame, render space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ember {
    pub at: Vec3,
    pub velocity: Vec3,
    pub born: f64,
    pub life: f32,
    pub radius: f32,
    pub seed: u32,
    pub cell: u32,
    /// Its flame's colour, brightest channel one.
    pub fire: Vec3,
    /// The picture whose card it is drawn on.
    pub sprite: u32,
    /// A mote of frost ([`crate::spell_frost`]): sinking, white to the pale of ice, twinkling.
    pub cold: bool,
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

/// A direction from `seed`, evenly over the sphere.
fn direction(seed: u32) -> Vec3 {
    let z = roll(seed, 1) * 2.0 - 1.0;
    let a = roll(seed, 2) * std::f32::consts::TAU;
    let r = (1.0 - z * z).max(0.0).sqrt();
    let (s, c) = math::sin_cosf(a);
    Vec3::new(r * c, r * s, z)
}

/// The ember a puff of a flame `scale` at its start sheds at `at` (render space) at `now`: off a
/// stream gently, keeping a share of its bolt's `speed`; out of a burst from `centre` fast.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn shed(
    seed: u32,
    at: Vec3,
    scale: f32,
    fire: Vec3,
    now: f64,
    cell: u32,
    centre: Option<Vec3>,
    speed: Vec3,
) -> Ember {
    let velocity = speed * CARRIED
        + match centre {
            Some(c) => {
                let out = (at - c).normalize_or(direction(seed));
                (out + direction(seed) * 0.5).normalize_or(out)
                    * BURST_SPEED
                    * (0.5 + roll(seed, 3))
            }
            None => direction(seed) * SHED_SPEED * (0.4 + roll(seed, 3)),
        };
    Ember {
        at,
        velocity,
        born: now,
        life: LIFE.0 + (LIFE.1 - LIFE.0) * roll(seed, 4),
        radius: (EMBER_SIZE * scale * (0.4 + 1.2 * roll(seed, 5) * roll(seed, 6))).max(EMBER_LEAST),
        seed,
        cell,
        fire,
        sprite: 0,
        cold: false,
    }
}

impl Ember {
    /// How far through its life it is at `now`, 0 to 1 (past 1 it is out).
    #[must_use]
    pub fn age(&self, now: f64) -> f32 {
        #[allow(clippy::cast_possible_truncation)] // seconds of an ember's life
        let t = (now - self.born) as f32;
        t / self.life.max(1e-3)
    }

    /// Moves it `dt` seconds: slowed by the air, rising as it burns (sinking, a mote of frost).
    pub fn step(&mut self, dt: f32) {
        self.velocity *= (1.0 - DRAG * dt).max(0.0);
        self.velocity.z += if self.cold { -SINK } else { RISE } * dt;
        self.at += self.velocity * dt;
    }

    /// Its colour at `age`: white-hot, its flame's colour, then a dull red; and how much light it
    /// gives, dying at its end.
    #[must_use]
    pub fn glow(&self, age: f32) -> (Vec3, f32) {
        let a = age.clamp(0.0, 1.0);
        if self.cold {
            // White, paling to ice, twinkling as it turns.
            #[allow(clippy::cast_precision_loss)]
            let twinkle = 0.6 + 0.4 * math::sinf(a * 40.0 + (self.seed % 628) as f32 * 0.01).abs();
            return (
                Vec3::ONE.lerp(FROST, a),
                (1.0 - smooth(0.5, 1.0, a)) * twinkle,
            );
        }
        let hot = self.fire.lerp(HOT, WHITE_HOT);
        let colour = if a < 0.3 {
            hot.lerp(self.fire, a / 0.3)
        } else {
            self.fire.lerp(COOL, (a - 0.3) / 0.7)
        };
        let fade = 1.0 - smooth(0.6, 1.0, a);
        // A quick flicker, its own beat.
        #[allow(clippy::cast_precision_loss)]
        let beat = 0.8 + 0.2 * math::sinf(a * 23.0 + (self.seed % 628) as f32 * 0.01);
        (colour, fade * beat)
    }
}

/// A stream's core at its head `at`: its radius, colour and strength, flickering on `seconds`.
#[must_use]
pub fn core(scale: f32, fire: Vec3, seed: u32, seconds: f64) -> (f32, Vec3, f32) {
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)] // a beat's phase
    let t = (seconds % 3600.0) as f32 + (seed % 997) as f32 * 0.37;
    let flicker = 0.88 + 0.07 * math::sinf(t * 31.0) + 0.05 * math::sinf(t * 17.3);
    (
        CORE_SIZE * scale,
        fire.lerp(HOT, WHITE_HOT),
        CORE_STRENGTH * flicker,
    )
}

/// The share of an impact's flash `seconds` after its burst began: quick to its height, then
/// fading.
#[must_use]
pub fn flash(seconds: f32) -> f32 {
    if seconds <= 0.0 || seconds >= FLASH_SECONDS {
        return 0.0;
    }
    let t = seconds / FLASH_SECONDS;
    smooth(0.0, 0.06, t) * (1.0 - t)
}

/// How near the eye a spell's ball of light shows, over its radius: none with the eye inside it,
/// whole from [`NEAR_WHOLE`] radii out, so a bolt leaving the caster does not fill the view.
pub const NEAR_NONE: f32 = 1.0;
pub const NEAR_WHOLE: f32 = 3.0;

/// How much of a spell's ball of light of `radius` shows `distance` from the eye.
#[must_use]
pub fn near(distance: f32, radius: f32) -> f32 {
    let r = radius.max(1e-3);
    smooth(NEAR_NONE * r, NEAR_WHOLE * r, distance)
}

/// The colour a bolt's light takes from its flame: its own, paled a little toward the white it
/// burns at.
#[must_use]
pub fn light(fire: Vec3) -> Vec3 {
    let c = fire.lerp(Vec3::ONE, 0.25);
    c / c.max_element().max(1e-6)
}

fn smooth(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORANGE: Vec3 = Vec3::new(1.0, 0.22, 0.06);

    #[test]
    fn a_ball_of_light_fades_out_as_the_eye_comes_into_it() {
        assert!(near(0.5, 1.0) == 0.0 && near(1.0, 1.0) == 0.0);
        assert!(near(2.0, 1.0) > 0.0 && near(2.0, 1.0) < 1.0);
        assert!(near(3.0, 1.0) == 1.0 && near(30.0, 1.0) == 1.0);
    }

    #[test]
    fn a_stream_is_emitted_by_the_metre_and_a_burst_is_finite() {
        let mut e = ParticleEmitterInfo {
            emitter_type: BIRTHRATE_PER_METER,
            is_parent_local: 1,
            ..ParticleEmitterInfo::default()
        };
        assert!(stream(&e) && !burst(&e));
        e.emitter_type = 1;
        e.total_particles = 40;
        assert!(!stream(&e) && burst(&e));
        e.total_particles = 0;
        assert!(
            !stream(&e) && !burst(&e),
            "a creature's endless fire is neither"
        );
    }

    #[test]
    fn an_ember_rises_slows_and_cools_to_red_as_it_dies() {
        let mut e = shed(7, Vec3::ZERO, 3.0, ORANGE, 0.0, 0, None, Vec3::ZERO);
        let start = e.velocity.length();
        for _ in 0..30 {
            e.step(1.0 / 60.0);
        }
        assert!(e.velocity.z > -start, "it rises");
        let (young, bright) = e.glow(0.05);
        let (old, dim) = e.glow(0.95);
        assert!(young.y > old.y && young.z > old.z, "white-hot to red");
        assert!(bright > dim && dim < 0.2, "it dies away");
    }

    #[test]
    fn a_mote_of_frost_sinks_and_pales_to_ice() {
        let mut e = shed(5, Vec3::ZERO, 2.0, Vec3::ONE, 0.0, 0, None, Vec3::ZERO);
        e.cold = true;
        e.velocity = Vec3::ZERO;
        for _ in 0..30 {
            e.step(1.0 / 60.0);
        }
        assert!(e.at.z < 0.0, "it sinks");
        let (young, _) = e.glow(0.0);
        let (old, dim) = e.glow(0.95);
        assert!(
            young.x > old.x && old.z >= old.x,
            "white to the pale of ice"
        );
        assert!(dim < 0.3);
    }

    #[test]
    fn a_burst_throws_its_embers_out_and_faster_than_a_stream_sheds_them() {
        let c = Vec3::new(1.0, 2.0, 3.0);
        let mut faster = 0;
        for seed in 1..200u32 {
            let b = shed(
                seed,
                c + Vec3::X * 0.2,
                3.0,
                ORANGE,
                0.0,
                0,
                Some(c),
                Vec3::ZERO,
            );
            let s = shed(seed, c, 3.0, ORANGE, 0.0, 0, None, Vec3::ZERO);
            assert!(
                b.velocity.dot(Vec3::X) > -0.5 * b.velocity.length(),
                "outward, near enough"
            );
            faster += usize::from(b.velocity.length() > s.velocity.length());
        }
        assert!(faster > 180);
    }

    #[test]
    fn a_shed_ember_follows_its_bolt_for_a_while() {
        let speed = Vec3::new(15.0, 0.0, 0.0);
        let e = shed(11, Vec3::ZERO, 3.0, ORANGE, 0.0, 0, None, speed);
        assert!(e.velocity.x > 5.0 && e.velocity.x < speed.x);
    }

    #[test]
    fn the_flash_rises_quickly_and_is_gone_by_its_end() {
        assert!(flash(0.0) == 0.0 && flash(FLASH_SECONDS) == 0.0);
        assert!(flash(0.04) > flash(0.3));
        assert!(flash(0.04) > 0.5);
    }

    #[test]
    fn the_core_grows_with_the_stream_and_burns_whiter_than_its_flame() {
        let (small, c, s) = core(1.5, ORANGE, 3, 1.0);
        let (large, ..) = core(3.0, ORANGE, 3, 1.0);
        assert!(large > small);
        assert!(c.y > ORANGE.y && c.z > ORANGE.z && s > 0.7);
    }
}
