//! Retail's lava drawn live, with the acid's ooze (Animated Magma & Acid, under Enhanced Lighting).
//!
//! - **Lava sheets** ([`crate::asset::material::is_lava_sheet`], `SurfaceKind::Lava`): the
//!   dungeons' pools, drawn by `gbuffer.wgsl`'s `lava` from no picture. Their open edge takes the
//!   acid's lip ([`crate::ooze`]).
//! - **Glowing ground** ([`glowing_types`]): the volcano ground's cracks pulse and swell gently, once a
//!   minute or so a surge rolls in over all of them from far off, and now and then a patch of them flares,
//!   lighting the ground round it ([`flare_lamps`]). The sites and their beats here are `gbuffer.wgsl`'s
//!   `volcano_flare`'s, from the same hash and clock.
//! - **Sparks** ([`Spark`]): bursts of sparks, of any size up to three times the smallest, pop at
//!   random spots on the lava sheets near the eye ([`burst_site`]), as often for each square metre
//!   of lava wherever it is, arcing up and falling back, on the boiling magma's burst's picture
//!   ([`SPARK_PICTURE`]). Retail's boiling magma ([`BOILING`]) puffs as it always has.

use glam::{Affine3A, Vec2, Vec3};
use pyreal_primitives::num::math;

use crate::lamps::{Flicker, Lamp, LampKind, LampSource};
use crate::land::LandField;

/// The pictures of ground whose cracks glow: Volcano1's in every era (end of retail's black rock
/// with its cracks, 1999's cinder with its embers).
pub const GLOWING_GROUND: [u32; 1] = [0x0500_181F];

/// The flare sites' spacing, metres (it divides a block), and how far a flare brightens the cracks
/// round its site.
pub const FLARE_CELL: f32 = 12.0;
pub const FLARE_REACH: f32 = 7.0;
/// The beats a site flares on, seconds: each divides the clock's ten-minute wrap.
pub const FLARE_BEATS: [f32; 6] = [40.0, 50.0, 60.0, 75.0, 100.0, 120.0];
/// Where on its beat's wave a flare starts (it peaks at the wave's top), and the share of sites
/// that flare at all.
pub const FLARE_FROM: f32 = 0.7;
pub const FLARE_SHARE: f32 = 0.6;
/// A flare's light at its height: as bright as this share of a fire's, reaching this far
/// (the client's falloff), this high over the ground.
pub const FLARE_LIGHT: f32 = 0.35;
pub const FLARE_FALLOFF: f32 = 6.0;
pub const FLARE_HIGH: f32 = 1.0;
/// A flare's light's colour, linear.
pub const FLARE_COLOUR: Vec3 = Vec3::new(1.0, 0.42, 0.1);
/// How near the eye a flare lights.
pub const FLARE_NEAR: f32 = 60.0;

/// The terrain types of `region` whose ground glows ([`GLOWING_GROUND`]).
#[must_use]
pub fn glowing_types(region: &crate::world::Region) -> u32 {
    let Some(merge) = region.land_surf.tex_merge.as_ref() else {
        return 0;
    };
    merge
        .terrain_desc
        .iter()
        .filter(|d| d.terrain_type < 32 && GLOWING_GROUND.contains(&d.tex_gid.0))
        .fold(0, |m, d| m | (1 << d.terrain_type))
}

/// `gbuffer.wgsl`'s `ooze_hash`: four hashes of lattice point `k` wrapped every `period` points.
#[must_use]
pub fn hash(k: [i32; 3], period: [i32; 3]) -> [f32; 4] {
    let w = |i: usize| (k[i].rem_euclid(period[i])).cast_unsigned();
    let mut h = w(0)
        .wrapping_mul(1_664_525)
        .wrapping_add(w(1).wrapping_mul(1_013_904_223))
        .wrapping_add(w(2).wrapping_mul(2_654_435_761))
        .wrapping_add(0x9E37_79B9);
    h = (h ^ (h >> 16)).wrapping_mul(0x7FEB_352D);
    h = (h ^ (h >> 15)).wrapping_mul(0x846C_A68B);
    let a = h ^ (h >> 16);
    let b = a.wrapping_mul(0x27D4_EB2D);
    #[allow(clippy::cast_precision_loss)] // 16 bits
    [a, b, b ^ (a >> 7), a ^ (b << 3)].map(|v| (v & 0xFFFF) as f32 / 65535.0)
}

/// Flare site `k`'s place (render space, metres) and how far it flares at `lap` seconds into the
/// clock's ten-minute wrap, 0 to 1.
#[must_use]
pub fn flare(k: (i32, i32), lap: f32) -> (Vec2, f32) {
    let period = pyreal_primitives::num::to_i32(192.0 / FLARE_CELL);
    let h = hash([k.0, k.1, 3], [period, period, 8]);
    #[allow(clippy::cast_precision_loss)] // lattice points near the eye
    let at = (Vec2::new(k.0 as f32, k.1 as f32) + 0.25 + 0.5 * Vec2::new(h[0], h[1])) * FLARE_CELL;
    if h[3] >= FLARE_SHARE {
        return (at, 0.0);
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to 5
    let beat = FLARE_BEATS[((h[2] * 6.0) as usize).min(5)];
    let phase = hash([k.0, k.1, 4], [period, period, 8])[0];
    let s = 0.5 + 0.5 * math::sinf(std::f32::consts::TAU * (lap / beat + phase));
    let x = ((s - FLARE_FROM) / (1.0 - FLARE_FROM)).clamp(0.0, 1.0);
    (at, x * x * (3.0 - 2.0 * x))
}

/// The lamps of the flares now (`clock` seconds) on `land`'s glowing ground (terrain types
/// `glowing`) within [`FLARE_NEAR`] of `eye`.
#[must_use]
pub fn flare_lamps(land: &LandField, glowing: u32, eye: Vec3, clock: f64) -> Vec<Lamp> {
    if glowing == 0 {
        return Vec::new();
    }
    #[allow(clippy::cast_possible_truncation)] // within ten minutes
    let lap = (clock.rem_euclid(600.0)) as f32;
    let lo = ((eye.truncate() - FLARE_NEAR) / FLARE_CELL).floor();
    let hi = ((eye.truncate() + FLARE_NEAR) / FLARE_CELL).ceil();
    let (x0, y0) = (
        pyreal_primitives::num::floor_to_i32(lo.x),
        pyreal_primitives::num::floor_to_i32(lo.y),
    );
    let (x1, y1) = (
        pyreal_primitives::num::floor_to_i32(hi.x),
        pyreal_primitives::num::floor_to_i32(hi.y),
    );
    let mut out = Vec::new();
    for ky in y0..=y1 {
        for kx in x0..=x1 {
            let (at, f) = flare((kx, ky), lap);
            if f <= 0.01 || at.distance(eye.truncate()) > FLARE_NEAR || !glows_at(land, glowing, at)
            {
                continue;
            }
            let Some(ground) = land.height_at(at) else {
                continue;
            };
            let source = LampSource {
                client_offset: None,
                kind: LampKind::Vent,
                offset: Vec3::ZERO,
                colour: FLARE_COLOUR,
                intensity: FLARE_LIGHT * f,
                falloff: FLARE_FALLOFF,
                flicker: Flicker::Steady,
                shadows: false,
            };
            let place = Affine3A::from_translation(at.extend(ground + FLARE_HIGH));
            out.push(crate::lamps::place(&source, &place, 0, u32::MAX));
        }
    }
    out
}

/// Whether the land's vertex nearest render-space `p` is of a glowing terrain type.
fn glows_at(land: &LandField, glowing: u32, p: Vec2) -> bool {
    let q = ((p - land.origin) / pyreal_terrain::consts::CELL_SIZE).round();
    let (x, y) = (
        pyreal_primitives::num::floor_to_i32(q.x),
        pyreal_primitives::num::floor_to_i32(q.y),
    );
    land.index(land.first.0 + x, land.first.1 + y)
        .and_then(|i| land.word.get(i))
        .is_some_and(|w| glowing & (1 << (w & crate::land::bits::TYPE)) != 0)
}

/// Retail's boiling magma, by its setups' default scripts: the Boiling Magma marker
/// (0x02000485) and the bursts 0x020006A4 to 0x020006AA.
pub const BOILING: [u32; 7] = [
    0x3300_0253,
    0x3300_0783,
    0x3300_0784,
    0x3300_0785,
    0x3300_0786,
    0x3300_0787,
    0x3300_0788,
];

/// The picture a spark is drawn on: retail's boiling magma's burst's (its emitters' 0x32000417).
pub const SPARK_PICTURE: u32 = 0x0100_0FF4;

/// A lava sheet, render space: its square, its top, its outline and the cell slot it is seen
/// through; where sparks burst ([`burst_site`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Pool {
    pub lo: Vec2,
    pub hi: Vec2,
    pub top: f32,
    pub rings: Vec<Vec<Vec2>>,
    pub cell: u32,
}

/// Whether `q` lies within `rings` (inside an odd number of them).
fn inside(rings: &[Vec<Vec2>], q: Vec2) -> bool {
    let mut odd = false;
    for ring in rings {
        let n = ring.len();
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            if (a.y > q.y) != (b.y > q.y) && q.x < a.x + (q.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                odd = !odd;
            }
        }
    }
    odd
}

/// How near the eye a burst pops, metres; the seconds between bursts, the least and the most,
/// over [`BURST_LAVA`] square metres of lava that near (Mount Lethe's Magma Tubes' first pools:
/// seventeen sheets), more often over more and less over less, at most as often as over
/// [`BURST_MOST`] square metres.
pub const BURST_NEAR: f32 = 40.0;
const BURST_EVERY: (f32, f32) = (0.375, 1.0);
const BURST_LAVA: f32 = 1700.0;
const BURST_MOST: f32 = 5100.0;

/// `pools` within [`BURST_NEAR`] of `eye`, each with its area, square metres.
fn near(pools: &[Pool], eye: Vec3) -> Vec<(&Pool, f32)> {
    pools
        .iter()
        .filter(|p| {
            let c = eye.truncate().clamp(p.lo, p.hi);
            c.extend(p.top).distance(eye) < BURST_NEAR
        })
        .map(|p| (p, ((p.hi.x - p.lo.x) * (p.hi.y - p.lo.y)).max(0.01)))
        .collect()
}

/// How much lava of `pools` lies within [`BURST_NEAR`] of `eye`, square metres.
#[must_use]
pub fn near_lava(pools: &[Pool], eye: Vec3) -> f32 {
    near(pools, eye).iter().map(|(_, a)| a).sum()
}

/// Where burst `n` pops (render space) and the cell slot it is seen through: a random spot on one
/// of `pools` within [`BURST_NEAR`] of `eye`, the larger likelier; none while none is near.
#[must_use]
pub fn burst_site(pools: &[Pool], eye: Vec3, n: u32) -> Option<(Vec3, u32)> {
    let near = near(pools, eye);
    let total: f32 = near.iter().map(|(_, a)| a).sum();
    let mut pick = roll(n, 20) * total;
    let (pool, _) = *near.iter().find(|(_, a)| {
        pick -= a;
        pick <= 0.0
    })?;
    (0..8).find_map(|k| {
        let q = pool.lo + (pool.hi - pool.lo) * Vec2::new(roll(n, 21 + 2 * k), roll(n, 22 + 2 * k));
        inside(&pool.rings, q).then_some((q.extend(pool.top), pool.cell))
    })
}

/// The seconds after burst `n` until the next, with `lava` square metres of it near the eye
/// ([`near_lava`]); none while there is none.
#[must_use]
pub fn burst_gap(n: u32, lava: f32) -> Option<f64> {
    (lava > 0.0).then(|| {
        f64::from(
            between(BURST_EVERY, roll(n ^ 0x51ED_270B, 10)) * BURST_LAVA / lava.min(BURST_MOST),
        )
    })
}

/// A burst's sparks at its smallest, the least and the most; and how much bigger the biggest is,
/// in sparks and how far they fly (any size between as likely).
const POP_SPARKS: (u32, u32) = (8, 18);
const POP_BIGGEST: f32 = 3.0;
/// How fast a spark is thrown up and out, metres a second (the least and the most of each), how
/// fast it falls back, metres a second each second, and how fast the air slows it, a share a second.
const THROW_UP: (f32, f32) = (1.8, 3.6);
const THROW_OUT: (f32, f32) = (0.2, 1.1);
const FALL: f32 = 7.0;
const DRAG: f32 = 0.8;
/// A spark's life, seconds, and its radius, metres, the least and the most.
const LIFE: (f32, f32) = (0.6, 1.3);
const SIZE: (f32, f32) = (0.022, 0.045);
/// Its colours, linear: white-hot as it leaves, the lava's orange, and the dull red it dies to.
const HOT: Vec3 = Vec3::new(1.0, 0.66, 0.16);
const ORANGE: Vec3 = Vec3::new(1.0, 0.32, 0.02);
const RED: Vec3 = Vec3::new(0.55, 0.04, 0.0);
/// How bright a spark burns: as bright as a ball of heat is drawn ([`crate::particles::Look::Heat`]).
pub const SPARK_STRENGTH: f32 = 1.0;
/// The most sparks alive at once.
pub const MOST_SPARKS: usize = 512;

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

fn between(range: (f32, f32), t: f32) -> f32 {
    range.0 + (range.1 - range.0) * t
}

/// One spark of a pop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spark {
    pub at: Vec3,
    pub velocity: Vec3,
    pub born: f64,
    pub life: f32,
    pub radius: f32,
    pub seed: u32,
    pub cell: u32,
    /// The picture whose card it is drawn on: its boiling magma's puff's.
    pub sprite: u32,
}

impl Spark {
    /// How far through its life it is at `now`, 0 to 1 (past 1 it is out).
    #[must_use]
    pub fn age(&self, now: f64) -> f32 {
        #[allow(clippy::cast_possible_truncation)] // a spark's seconds
        let t = (now - self.born) as f32;
        t / self.life.max(1e-3)
    }

    /// Moves it `dt` seconds: falling back, slowed a little by the air.
    pub fn step(&mut self, dt: f32) {
        self.velocity *= (1.0 - DRAG * dt).max(0.0);
        self.velocity.z -= FALL * dt;
        self.at += self.velocity * dt;
    }

    /// Its colour at `age`, white-hot to orange to a dull red, and how much light it gives.
    #[must_use]
    pub fn glow(&self, age: f32) -> (Vec3, f32) {
        let a = age.clamp(0.0, 1.0);
        let colour = if a < 0.25 {
            HOT.lerp(ORANGE, a / 0.25)
        } else {
            ORANGE.lerp(RED, (a - 0.25) / 0.75)
        };
        let fade = 1.0 - ((a - 0.6) / 0.4).clamp(0.0, 1.0);
        (colour, fade * fade)
    }
}

/// The sparks of burst `n` from the source seeded `seed` at `at` (render space) at `now`.
#[must_use]
pub fn pop(seed: u32, n: u32, at: Vec3, now: f64, cell: u32, sprite: u32) -> Vec<Spark> {
    let s = seed ^ n.wrapping_mul(0x85EB_CA77);
    let big = 1.0 + (POP_BIGGEST - 1.0) * roll(s, 11);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a handful
    let count = ((POP_SPARKS.0 as f32 + roll(s, 1) * (POP_SPARKS.1 - POP_SPARKS.0 + 1) as f32)
        * big) as u32;
    // Thrown as much faster as reaches that much higher and wider.
    let throw = big.sqrt();
    // Where it bursts: a little way about its spot.
    let a = roll(s, 2) * std::f32::consts::TAU;
    let (sa, ca) = math::sin_cosf(a);
    let from = at + Vec3::new(ca, sa, 0.0) * 0.4 * roll(s, 3);
    (0..count)
        .map(|k| {
            let ks = s.wrapping_add(k.wrapping_mul(0x9E37_79B9));
            let b = roll(ks, 4) * std::f32::consts::TAU;
            let (sb, cb) = math::sin_cosf(b);
            let out = Vec2::new(cb, sb) * between(THROW_OUT, roll(ks, 5)) * throw;
            Spark {
                at: from,
                velocity: out.extend(between(THROW_UP, roll(ks, 6)) * throw),
                born: now,
                life: between(LIFE, roll(ks, 7)),
                radius: between(SIZE, roll(ks, 8) * roll(ks, 9)) * (1.0 + 0.25 * (big - 1.0)),
                seed: ks,
                cell,
                sprite,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flare_rises_and_falls_on_its_beat_and_some_sites_never_flare() {
        let mut flaring = 0;
        for k in 0..16 {
            let peak = (0..600)
                .map(|t| flare((k, 3), t as f32).1)
                .fold(0.0_f32, f32::max);
            let calm = (0..600)
                .filter(|&t| flare((k, 3), t as f32).1 == 0.0)
                .count();
            if peak > 0.0 {
                flaring += 1;
                assert!(peak > 0.95, "{k}: {peak}");
                // Flared less than half the time.
                assert!(calm > 300, "{k}: {calm}");
            }
        }
        assert!((4..16).contains(&flaring), "{flaring}");
    }

    #[test]
    fn the_sites_repeat_every_block_and_their_beats_every_ten_minutes() {
        let (a, fa) = flare((3, -5), 123.0);
        let (b, fb) = flare((3 + 16, -5), 123.0);
        assert!((b - a - Vec2::new(192.0, 0.0)).length() < 1e-3);
        assert!((fa - fb).abs() < 1e-6);
        assert!((flare((3, -5), 723.0).1 - fa).abs() < 1e-4);
    }

    #[test]
    fn a_pops_sparks_fly_up_and_fall_back_cooling() {
        let sparks = pop(7, 0, Vec3::ZERO, 10.0, 0, 1);
        assert!((8..=54).contains(&sparks.len()), "{}", sparks.len());
        for mut s in sparks {
            assert!(s.velocity.z > 1.0);
            let mut high = 0.0f32;
            for _ in 0..60 {
                s.step(1.0 / 60.0);
                high = high.max(s.at.z);
            }
            // Up a hand or more, and coming down by a second.
            assert!(high > 0.15 && s.velocity.z < 0.0, "{high} {}", s.velocity.z);
            let (young, bright) = s.glow(0.0);
            let (old, dim) = s.glow(0.95);
            assert!(young.y > old.y && bright > dim);
        }
        // As often as at Mount Lethe over as much lava, half as often over half, a third as long
        // between at most, and none over none.
        let gap = |lava| burst_gap(7, lava).unwrap();
        assert!((0.375..=1.0).contains(&gap(1700.0)));
        assert!((gap(850.0) - 2.0 * gap(1700.0)).abs() < 1e-6);
        assert!((gap(100_000.0) - gap(1700.0) / 3.0).abs() < 1e-6);
        assert!(burst_gap(7, 0.0).is_none());
        // Some bursts are much bigger than the smallest.
        let counts: Vec<usize> = (0..200)
            .map(|n| pop(7, n, Vec3::ZERO, 0.0, 0, 1).len())
            .collect();
        assert!(counts.iter().all(|&c| (8..=54).contains(&c)));
        assert!(counts.iter().any(|&c| c > 36), "{:?}", counts.iter().max());
    }

    #[test]
    fn bursts_pop_inside_a_near_sheets_outline_on_its_top() {
        // A triangle in its square: no burst in the square's empty half.
        let pools = [Pool {
            lo: Vec2::new(0.0, 0.0),
            hi: Vec2::new(10.0, 10.0),
            top: -65.5,
            rings: vec![vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(10.0, 0.0),
                Vec2::new(0.0, 10.0),
            ]],
            cell: 7,
        }];
        let eye = Vec3::new(5.0, 5.0, -63.0);
        let mut popped = 0;
        for n in 0..200 {
            if let Some((at, cell)) = burst_site(&pools, eye, n) {
                popped += 1;
                assert!(at.x + at.y <= 10.0 && at.x >= 0.0 && at.y >= 0.0, "{at}");
                assert!((at.z + 65.5).abs() < 1e-5 && cell == 7);
            }
        }
        assert!(popped > 150, "{popped}");
        assert!(burst_site(&pools, Vec3::new(80.0, 5.0, -63.0), 0).is_none());
        assert!(burst_site(&[], eye, 0).is_none());
    }

    #[test]
    fn the_hash_is_the_shaders() {
        // The WGSL's arithmetic by hand for lattice point (1, 2, 3), unwrapped.
        let h = hash([1, 2, 3], [16, 16, 8]);
        let mut x: u32 = 1_664_525_u32
            .wrapping_add(2_u32.wrapping_mul(1_013_904_223))
            .wrapping_add(3_u32.wrapping_mul(2_654_435_761))
            .wrapping_add(0x9E37_79B9);
        x = (x ^ (x >> 16)).wrapping_mul(0x7FEB_352D);
        x = (x ^ (x >> 15)).wrapping_mul(0x846C_A68B);
        let a = x ^ (x >> 16);
        #[allow(clippy::cast_precision_loss)]
        let want = (a & 0xFFFF) as f32 / 65535.0;
        assert!((h[0] - want).abs() < 1e-7);
        assert_eq!(hash([-15, 2, 3], [16, 16, 8]), h);
    }
}
