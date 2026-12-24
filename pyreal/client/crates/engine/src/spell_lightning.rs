//! A bolt of lightning's crackle: retail's streak and sparks drawn as they are, and with the
//! enhanced looks forked arcs of its own colour lashing back from its head as it flies
//! ([`arc`]), a core of light there ([`core`]), its light flickering in its colour, and on impact
//! arcs thrown out all round ([`burst_arcs`]).
//!
//! A bolt's streak is one of retail's lightning streaks emitted by the metre ([`streak`]); its
//! impact is a burst of retail's yellow lightning star
//! ([`IMPACT_STARS`]). The arcs are strikes ([`crate::bolts::Strike::arc`]) held to the bolt, so
//! `bolts.wgsl` draws them and their flashes light round them.

use glam::Vec3;

use crate::bolts::Strike;

/// Retail's lightning streaks: a bolt's (Lightning Bolt, Lightning Barrage, Os' Wall). The
/// Lightning Ring's band is not one: its arcs would knot at its middle.
pub const STREAKS: [u32; 1] = [0x0100_1732];
/// The pictures a bolt of lightning's impact bursts with: retail's yellow lightning star.
pub const IMPACT_STARS: [u32; 1] = [0x0100_111A];
/// A lightning bolt's colour when its streak is not there to give one (a violet).
pub const VIOLET: Vec3 = Vec3::new(0.55, 0.2, 1.0);
/// How strong an arc is against a creature's strike, which its cloud dims.
pub const STRENGTH: f32 = 0.6;
/// How often an arc's brightness jumps, a share of its life, and how deep it dips.
const FLICKER_STEPS: f32 = 7.0;
const FLICKER_DIP: f32 = 0.6;
/// How often a flying bolt throws an arc, seconds, and how long one lasts.
pub const ARC_EVERY: f64 = 0.04;
pub const ARC_LIFE: f32 = 0.28;
/// The most arcs one bolt has alive.
pub const BODY_MOST: usize = 10;
/// An arc's length over the streak's largest scale; how far it turns off straight back; and how
/// far back along the streak it may start, over the same scale.
const ARC_REACH: f32 = 0.32;
const ARC_SPREAD: f32 = 0.9;
const ARC_ALONG: f32 = 0.3;
/// An impact's arcs: their length over the burst's largest scale, how long they last, and how
/// many for its smallest and largest bursts.
const BURST_REACH: f32 = 0.3;
pub const BURST_LIFE: f32 = 0.4;
const BURST_ARCS: (f32, f32) = (3.0, 7.0);
/// The core's radius over the streak's largest scale and its strength; its halo's.
pub const CORE_SIZE: f32 = 0.09;
pub const CORE_STRENGTH: f32 = 0.95;
pub const HALO_SIZE: f32 = 0.3;
pub const HALO_STRENGTH: f32 = 0.35;
/// How white its core burns.
const WHITE_HOT: f32 = 0.6;

/// Whether `e` drawing picture `id` is a bolt's streak: emitted by the metre, one of retail's
/// lightning streaks ([`STREAKS`]).
#[must_use]
pub fn streak(id: u32, e: &pyreal_animation::data::ParticleEmitterInfo) -> bool {
    e.emitter_type & pyreal_animation::data::BIRTHRATE_PER_METER != 0 && STREAKS.contains(&id)
}

/// The arcs' colour from a streak's picture `colour`: as saturated as a violet's.
#[must_use]
pub fn arc_colour(colour: Vec3) -> Vec3 {
    let c = colour / colour.max_element().max(1e-6);
    let grey = c.min_element();
    // Its whitest share taken out, so the strike's own whitening leaves it purple.
    ((c - Vec3::splat(grey * 0.7)) / (1.0 - grey * 0.7).max(1e-3)).max(Vec3::ZERO)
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
    let (s, c) = pyreal_primitives::num::math::sin_cosf(a);
    Vec3::new(r * c, r * s, z)
}

/// The seed of the arc a body seeded `body` throws in time slot `slot`.
#[must_use]
pub fn arc_seed(body: u32, slot: u64) -> u32 {
    #[allow(clippy::cast_possible_truncation)] // a slot's low bits
    let s = slot as u32;
    (body ^ s.wrapping_mul(0x85EB_CA77)).wrapping_mul(0xC2B2_AE3D) | 1
}

/// The arc seeded `seed` from `head` (relative to its body) of a bolt flying along `ahead`, its
/// streak `scale` at its largest: lashing back past the streak, turned off straight by a share.
#[must_use]
pub fn arc(seed: u32, head: Vec3, ahead: Vec3, scale: f32, colour: Vec3) -> Strike {
    let back = -ahead.normalize_or(Vec3::NEG_Y);
    let dir = (back + direction(seed) * ARC_SPREAD).normalize_or(back);
    let len = ARC_REACH * scale * (0.6 + 0.8 * roll(seed, 3));
    let start = head + back * ARC_ALONG * scale * roll(seed, 4) * roll(seed, 5);
    Strike::arc(seed, start, dir, len, colour)
}

/// How often a solid body wrapped in sparks throws an arc between them, seconds, the share of those
/// it lets pass, how long one lasts, how strong it is, and the most it has alive.
pub const WORN_EVERY: f64 = 0.13;
const WORN_REST: f32 = 0.3;
pub const WORN_LIFE: f32 = 0.34;
pub const WORN_STRENGTH: f32 = 0.6;
pub const WORN_MOST: usize = 4;
/// How far apart the two sparks an arc joins may be, and how far out from the body it stands,
/// shares of how far the sparks reach.
const WORN_JUMP: (f32, f32) = (0.12, 0.45);
const WORN_CLEAR: f32 = 0.05;
/// How far off a body's arcs are thrown, metres.
pub const WORN_DISTANCE: f32 = 60.0;

/// The arc seeded `seed` over a solid body wearing sparks at `sparks`, from one to another near it,
/// clear of the body, all relative to where it stands; `None` when it rests or none are near.
#[must_use]
pub fn worn_arc(seed: u32, sparks: &[Vec3], colour: Vec3) -> Option<Strike> {
    if roll(seed, 6) < WORN_REST {
        return None;
    }
    let (low, high) = sparks
        .iter()
        .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(l, h), &s| {
            (l.min(s), h.max(s))
        });
    let reach = (high - low).max_element();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let pick = |n: usize, salt| ((roll(seed, salt) * n as f32) as usize).min(n.saturating_sub(1));
    let from = *sparks.get(pick(sparks.len(), 7))?;
    let near: Vec<Vec3> = sparks
        .iter()
        .copied()
        .filter(|s| {
            let d = s.distance(from);
            d >= WORN_JUMP.0 * reach && d <= WORN_JUMP.1 * reach && d > 1e-3
        })
        .collect();
    let to = *near.get(pick(near.len(), 8))?;
    let clear = |s: Vec3| s + s.with_z(0.0).normalize_or_zero() * WORN_CLEAR * reach;
    let (from, to) = (clear(from), clear(to));
    Some(Strike::fine(seed, from, to, colour))
}

/// How bright a spell's arc is at `age` (0 to 1 of its life): at its brightest at once, dying
/// away, its brightness jumping as it crackles.
#[must_use]
pub fn flicker(age: f32, seed: u32) -> f32 {
    if !(0.0..1.0).contains(&age) {
        return 0.0;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a step of its life
    let step = (age * FLICKER_STEPS) as u32;
    let jump = 1.0 - FLICKER_DIP * roll(seed, 10 + step);
    let fade = (1.0 - age) * (1.0 - age).sqrt();
    jump * fade
}

/// How many arcs a burst `scale` at its largest throws: more the bigger it is.
#[must_use]
pub fn burst_count(scale: f32) -> u32 {
    let t = ((scale - 1.0) / 4.0).clamp(0.0, 1.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a handful
    let n = (BURST_ARCS.0 + (BURST_ARCS.1 - BURST_ARCS.0) * t).round() as u32;
    n
}

/// The arcs a burst seeded `seed` at `centre` (relative to its body), `scale` at its largest,
/// throws out all round, each with its own seed.
#[must_use]
pub fn burst_arcs(seed: u32, centre: Vec3, scale: f32, colour: Vec3) -> Vec<(u32, Strike)> {
    (0..burst_count(scale))
        .map(|k| {
            let s = arc_seed(seed, u64::from(k) + 1);
            let len = BURST_REACH * scale * (0.6 + 0.8 * roll(s, 3));
            (s, Strike::arc(s, centre, direction(s), len, colour))
        })
        .collect()
}

/// Its core's colour: the bolt's own, whitened.
#[must_use]
pub fn core_colour(colour: Vec3) -> Vec3 {
    let c = colour / colour.max_element().max(1e-6);
    c.lerp(Vec3::ONE, WHITE_HOT)
}

/// The colour a bolt's light takes from its streak: its own, brightest channel one, paled a
/// little.
#[must_use]
pub fn light(colour: Vec3) -> Vec3 {
    let c = (colour / colour.max_element().max(1e-6)).lerp(Vec3::ONE, 0.2);
    c / c.max_element().max(1e-6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worn_arc_joins_two_sparks_near_each_other() {
        // Eight sparks up a body 2 m tall, by turns on either side of it.
        let sparks: Vec<Vec3> = (0..8u8)
            .map(|k| {
                Vec3::new(
                    if k % 2 == 0 { 0.3 } else { -0.3 },
                    0.0,
                    f32::from(k) * 0.28,
                )
            })
            .collect();
        let arcs: Vec<Strike> = (0..200)
            .filter_map(|k| worn_arc(arc_seed(7, k), &sparks, VIOLET))
            .collect();
        assert!((100..180).contains(&arcs.len()), "{} of 200", arcs.len());
        for a in &arcs {
            let len = a.chord.0.distance(a.chord.1);
            assert!((0.2..1.3).contains(&len), "{len} m");
            let near = |p: Vec3| sparks.iter().any(|s| s.distance(p) < 0.12);
            assert!(near(a.chord.0) && near(a.chord.1));
            assert!(a.chord.0.x.abs() > 0.3, "clear of the body");
        }
        assert!((0..50).all(|k| worn_arc(arc_seed(7, k), &sparks[..1], VIOLET).is_none()));
    }

    #[test]
    fn an_arc_lashes_back_from_the_head() {
        let ahead = Vec3::new(15.0, 0.0, 0.0);
        let mut back = 0;
        for k in 0..100u64 {
            let s = arc(arc_seed(9, k), Vec3::ZERO, ahead, 3.8, VIOLET);
            back += usize::from((s.chord.1 - s.chord.0).x < 0.0);
            assert!(!s.pieces.is_empty());
        }
        assert!(back > 85, "{back} of 100 lash back");
    }

    #[test]
    fn a_bigger_burst_throws_more_and_longer_arcs() {
        let small = burst_arcs(5, Vec3::ZERO, 1.2, VIOLET);
        let large = burst_arcs(5, Vec3::ZERO, 5.0, VIOLET);
        assert!(large.len() > small.len());
        let reach = |a: &[(u32, Strike)]| {
            a.iter()
                .map(|(_, s)| (s.chord.1 - s.chord.0).length())
                .sum::<f32>()
                / a.len() as f32
        };
        assert!(reach(&large) > reach(&small));
    }

    #[test]
    fn each_slot_of_a_body_throws_its_own_arc() {
        let seeds: std::collections::HashSet<u32> = (0..500).map(|k| arc_seed(77, k)).collect();
        assert_eq!(seeds.len(), 500);
    }

    #[test]
    fn an_arc_crackles_bright_then_dies() {
        let early: f32 = (0..20).map(|k| flicker(0.02, k)).sum::<f32>() / 20.0;
        let late: f32 = (0..20).map(|k| flicker(0.9, k)).sum::<f32>() / 20.0;
        assert!(early > 0.5 && late < 0.1 && flicker(1.0, 3) == 0.0);
        assert!(
            (0..50).any(|k| (flicker(0.3, k) - flicker(0.3, k + 1)).abs() > 0.1),
            "it jumps"
        );
    }

    #[test]
    fn the_core_burns_whiter_than_the_bolt() {
        let c = core_colour(VIOLET);
        assert!(c.y > VIOLET.y && c.x > VIOLET.x && c.z <= 1.0);
    }
}
