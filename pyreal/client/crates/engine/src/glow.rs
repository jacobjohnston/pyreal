//! Creatures' light: a wisp's trail, a rift's swirl and sparkles, an energy cluster's haze.
//!
//! Retail draws these as pictures of light, a soft coloured ball or a lens star, added to what is
//! behind. A creature's particle whose picture is one of these is drawn as light instead
//! ([`crate::particles::Look::Glow`]): a hot core whitening at its heart in a soft halo of the
//! picture's colour, a star with thin rays, bright enough to bloom. Each creature carries one lamp
//! of its light's colour where its light is, so the ground under a wisp lights as it flies.
//!
//! Which pictures are light is read from the pictures themselves: brightest at the middle and
//! falling away, either round (a ball) or rayed (a star). Fire's puffs, clouds, lightning and
//! tendrils are ragged or dark at the middle, and keep their own looks.

use glam::Vec3;
use pyreal_animation::data::{ParticleEmitterInfo, ParticleType};
use pyreal_assets::{GfxObj, Surface};
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_primitives::num::math;
use pyreal_primitives::DataId;

use crate::asset::texture::TextureSource;
use crate::lamps::decode;

/// A picture of light's shape: a soft ball, or a lens star.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlowKind {
    Ball = 0,
    Star = 1,
}

/// A picture of light: its shape, its colour (linear, brightest channel 1), how bright its heart
/// is (its brightest channel there, 0 to 1), so a faint haze stays faint, and how far out from its
/// middle half its light lies (over its half width), so a glow is as soft as its picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glow {
    pub kind: GlowKind,
    pub colour: Vec3,
    pub strength: f32,
    pub spread: f32,
}

impl Glow {
    /// Its look in a word: red, green and blue (4 bits each, gamma 2.2) at bits 20-31, its spread
    /// at bits 16-19 and its strength at bits 8-15; the particle's alpha takes bits 0-7.
    #[must_use]
    pub fn word(&self, alpha: f32) -> u32 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to the bits' most
        let q = |v: f32, most: f32| (v.clamp(0.0, 1.0) * most).round() as u32;
        let g = |v: f32| math::powf(v.max(0.0), 1.0 / 2.2);
        q(alpha, 255.0)
            | q(self.strength, 255.0) << 8
            | q(self.spread, 15.0) << 16
            | q(g(self.colour.z), 15.0) << 20
            | q(g(self.colour.y), 15.0) << 24
            | q(g(self.colour.x), 15.0) << 28
    }

    /// Whether it is a glint: a white star twinkling on what carries it (a gem golem's sparkles),
    /// drawn as light but lighting nothing round it.
    #[must_use]
    pub fn glint(&self) -> bool {
        self.kind == GlowKind::Star && self.colour.min_element() >= GLINT_WHITE
    }

    /// Whether it is of lamp or firelight's colour ([`crate::lamps::warm`]).
    #[must_use]
    pub fn warm(&self) -> bool {
        crate::lamps::warm(self.colour)
    }
}

/// The least of a glint's channels, its brightest 1: retail's white stars are 0.95 or more, its
/// palest coloured star 0.79.
const GLINT_WHITE: f32 = 0.9;

/// The default script of Asheron's spirits (setup 0x020009BB: the Emissary of Asheron, Asheron's
/// Servant, the Guardian Spirits), whose bodies are their glows alone.
const SPIRIT_SCRIPT: u32 = 0x3300_0A5C;
/// A spirit's glow picture, a soft cloud retail adds white.
pub const SPIRIT_PICTURE: u32 = 0x0100_205C;
/// A spirit's glows drawn as light: white with a lavender cast, at full strength. Added light, so
/// the eye holds its exposure; and a spirit carries no lamp.
pub const SPIRIT: Glow = Glow {
    kind: GlowKind::Ball,
    colour: Vec3::new(0.88, 0.84, 1.0),
    strength: 1.0,
    spread: 0.5,
};

/// Whether `driver` is one of Asheron's spirits, a figure of light ([`SPIRIT`]).
#[must_use]
pub fn spirit(driver: &pyreal_animation::MotionDriver) -> bool {
    driver
        .part_array
        .setup
        .as_ref()
        .and_then(|s| s.default_script)
        .is_some_and(|s| s.0 == SPIRIT_SCRIPT)
}

/// The strength an even glow is drawn at: the mean of a fading one's, which dims to half as it
/// ages (`particles.wgsl`'s `GLOW_AGE_DIM`).
pub const HELD: f32 = 0.75;

/// Whether `e` never fades its picture and never ends: retail holds its light even, so a particle
/// that dimmed as it aged would jump back as the next took its place.
#[must_use]
pub fn even(e: &ParticleEmitterInfo) -> bool {
    e.total_particles <= 0
        && e.total_seconds <= 0.0
        && (e.start_trans - e.final_trans).abs() <= FADE
}

/// The least change of a picture's translucency that fades it.
const FADE: f32 = 0.1;

/// Whether `e` holds one picture still and never without it, as retail's lamps and braziers hold
/// their halo: each particle stands where the last did and is followed as it ends. One
/// whose particles come further apart than they last blinks.
#[must_use]
pub fn steady(e: &ParticleEmitterInfo) -> bool {
    crate::particles::is_light_sprite(e)
        && even(e)
        && e.emitter_type & pyreal_animation::data::BIRTHRATE_PER_SEC != 0
        && matches!(e.particle_type, ParticleType::Still | ParticleType::Unknown)
        && e.birthrate <= e.lifespan - e.lifespan_rand.abs()
}

/// Whether `e`, drawing `glow`, is a lamp's halo: a ball of firelight's colour held still
/// ([`steady`]) and fixed in the world. A magic lamp's, a white one, a star, and a glow carried on a
/// weapon or a creature are not, nor one renewed so quickly it shimmers.
#[must_use]
pub fn halo(glow: Option<&Glow>, e: &ParticleEmitterInfo) -> bool {
    glow.is_some_and(|g| g.kind == GlowKind::Ball && g.warm() && g.colour.z < WHITE_BLUE)
        && steady(e)
        && e.is_parent_local == 0
        && e.lifespan >= SHIMMER
}

/// Whether `driver` may be a lamp: not a creature, jointed and moved by a motion table (a burning
/// golem keeps its glow), nor a column of magic stars, held as steady as its light.
#[must_use]
pub fn lamp(
    driver: &pyreal_animation::MotionDriver,
    glow_of: impl Fn(&ParticleEmitterInfo) -> Option<Glow>,
) -> bool {
    let creature = driver.motion_table.table().is_some() && crate::puffs::solid_body(driver);
    !creature
        && !driver
            .particles
            .iter()
            .any(|e| steady(&e.info) && glow_of(&e.info).is_some_and(|g| g.kind == GlowKind::Star))
}

/// The least blue of a glow too white for firelight's.
const WHITE_BLUE: f32 = 0.6;
/// The shortest life of a halo's particle, seconds: retail's shimmering glows' last a tenth or less.
const SHIMMER: f64 = 0.5;

/// What a lamp's halo of `seed` is multiplied by at `now`, about 1 on average and never past full
/// strength ([`HELD`]): a flame's wander and gusts, as the world's own lamps' halos move
/// (`flicker.wgsl`'s flame, for a light reaching 6 m).
#[must_use]
pub fn sway(seed: u32, now: f64) -> f32 {
    let n = |channel: u32, rate: f64| noise(seed, channel, now * rate);
    let wander = n(0, 3.35) * 0.57 + n(1, 3.35 * 2.13) * 0.29 + n(2, 3.35 * 4.37) * 0.14;
    let gust = (n(3, 0.31) - 0.25).max(0.0) / 0.75;
    (1.0 + 0.32 * wander - 0.14 * gust * gust).min(1.0 / HELD)
}

/// Gradient noise at `t`, -1 to 1, for a light's `seed` and `channel` (`flicker.wgsl`'s
/// `flame_noise`).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // the whole and the rest of a time
fn noise(seed: u32, channel: u32, t: f64) -> f32 {
    let at = t.floor();
    let (f, i) = ((t - at) as f32, at as i64 as u32);
    let slope = |i: u32| {
        let mut h = i
            .wrapping_mul(0x9E37_79B1)
            .wrapping_add(seed)
            .wrapping_add(channel.wrapping_mul(0x85EB_CA77));
        h = (h ^ h >> 15).wrapping_mul(0xC2B2_AE3D);
        h = (h ^ h >> 13).wrapping_mul(0x27D4_EB2F);
        h ^= h >> 16;
        #[allow(clippy::cast_precision_loss)] // a slope of the noise
        let v = h as f32 / u32::MAX as f32;
        v * 4.0 - 2.0
    };
    let (a, b) = (slope(i) * f, slope(i.wrapping_add(1)) * (f - 1.0));
    let s = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    (a + (b - a) * s).clamp(-1.0, 1.0)
}

/// The lamp a creature's light carries: a magic light's most, reaching a few metres.
pub const LAMP_INTENSITY: f32 = crate::lamps::MAGIC_INTENSITY;
pub const LAMP_FALLOFF: f32 = 5.0;
/// A held thing's light (a staff's crystal): a quarter of a creature's, a glow and not a torch.
pub const HELD_SHARE: f32 = 0.25;
pub const HELD_INTENSITY: f32 = LAMP_INTENSITY * HELD_SHARE;

/// The lamp a body's light carries, of `colour`: a creature's, or a held thing's (`held`).
#[must_use]
pub fn carried_source(colour: Vec3, held: bool) -> crate::lamps::LampSource {
    crate::lamps::LampSource {
        client_offset: None,
        kind: crate::lamps::LampKind::Glow,
        offset: Vec3::ZERO,
        colour: colour / colour.max_element().max(1e-6),
        intensity: if held { HELD_INTENSITY } else { LAMP_INTENSITY },
        falloff: LAMP_FALLOFF,
        flicker: crate::lamps::Flicker::Steady,
        shadows: false,
    }
}

/// How many lamps light from the flames or sparks a solid body wears, how long each stays with one
/// (seconds), and how far out from the body's middle it stands, metres: past the limb it is on.
pub const WORN_LAMPS: usize = 3;
const WORN_STAY: f64 = 0.9;
const WORN_OUT: f32 = 0.6;
/// The light of the sparks or flames a solid body wears, all its lamps' together.
const SPARKS_INTENSITY: f32 = 1.2 * LAMP_INTENSITY;
/// The share of it small flames give.
pub const FLAMES_SHARE: f32 = 0.35;
/// The share of it sparks keep where arcs light the body too, and an arc's at a full flash.
pub const ARCING_SHARE: f32 = 0.3;
const ARC_SHARE: f32 = 1.3;

/// Where the light of what a solid body wears at `spots` stands at `now`, and each lamp's share of
/// it: a lamp swells and fades at one spot, then moves to another, the shares always one together.
/// `middle` is the body's, `seed` its own.
#[must_use]
pub fn worn(spots: &[Vec3], middle: Vec3, seed: u32, now: f64) -> [(Vec3, f32); WORN_LAMPS] {
    std::array::from_fn(|k| {
        #[allow(clippy::cast_precision_loss)] // a few lamps
        let turn = now / WORN_STAY + k as f64 / WORN_LAMPS as f64;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // any number will do
        let (stay, along, lamp) = (turn.floor() as i64 as u32, turn.fract() as f32, k as u32);
        let mut h = seed ^ stay.wrapping_mul(0x9E37_79B9) ^ lamp.wrapping_mul(0x85EB_CA6B);
        h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
        h ^= h >> 13;
        let at = spots
            .get(h as usize % spots.len().max(1))
            .map_or(middle, |s| {
                *s + ((*s - middle) * Vec3::new(1.0, 1.0, 0.0)).normalize_or_zero() * WORN_OUT
            });
        let swell = pyreal_primitives::num::math::sinf(along * std::f32::consts::PI);
        (at, swell * swell / 1.5)
    })
}

/// The lamps ([`worn`]) of a solid body's sparks or flames in `colour`, `share` as strong as sparks',
/// crackling.
#[must_use]
pub fn spark_lamps(
    spots: &[Vec3],
    (middle, cell): (Vec3, u32),
    (colour, share): (Vec3, f32),
    seed: u32,
    now: f64,
) -> [crate::lamps::Lamp; WORN_LAMPS] {
    use pyreal_primitives::num::math::sinf;
    #[allow(clippy::cast_possible_truncation)] // seconds of a crackle
    let t = (now % 1000.0) as f32 + (seed & 0xFF) as f32;
    let crackle = 1.0 + 0.35 * sinf(t * 23.0) * sinf(t * 8.7);
    worn(spots, middle, seed, now).map(|(at, part)| {
        let source = crate::lamps::LampSource {
            intensity: SPARKS_INTENSITY * share * part * crackle,
            ..carried_source(colour, false)
        };
        let at = glam::Affine3A::from_translation(at);
        // Their own colour, unpaled, as a held crystal's.
        crate::lamps::Lamp {
            colour: source.colour,
            ..crate::lamps::place(&source, &at, cell, u32::MAX)
        }
    })
}

/// The lamp of an arc over a solid body in `colour`, `glow` as [`crate::bolts::glow`] has it: out
/// from the body's `middle` past `at`, where the arc is.
#[must_use]
pub fn arc_lamp(
    at: Vec3,
    (middle, cell): (Vec3, u32),
    colour: Vec3,
    glow: f32,
) -> crate::lamps::Lamp {
    let out = ((at - middle) * Vec3::new(1.0, 1.0, 0.0)).normalize_or_zero() * WORN_OUT;
    let source = crate::lamps::LampSource {
        intensity: SPARKS_INTENSITY * ARC_SHARE * glow,
        ..carried_source(colour, false)
    };
    let at = glam::Affine3A::from_translation(at + out);
    crate::lamps::Lamp {
        colour: source.colour,
        ..crate::lamps::place(&source, &at, cell, u32::MAX)
    }
}

/// `lamp` as a held thing's light: its sprite's own `colour`, unpaled, so a purple crystal lights
/// purple.
#[must_use]
pub fn held_lamp(mut lamp: crate::lamps::Lamp, colour: Vec3) -> crate::lamps::Lamp {
    lamp.held = true;
    lamp.colour = colour;
    lamp
}

/// Rings from the middle a picture is measured in, and sectors round its middle band.
const RINGS: usize = 8;
const SECTORS: usize = 16;

/// The most a ball's brightness varies round its middle band (over its mean), and the least of
/// its brightness its rings explain; the most a star's rings may leave unexplained, and how much
/// its brightness varies round (its rays) or how much brighter its heart is than the ring past it.
const BALL_ROUND: f32 = 0.1;
/// The same for a ball drawn off its card's middle, whose own middle is found only roughly.
const BALL_OFF_ROUND: f32 = 0.15;
const BALL_SYMMETRY: f32 = 0.8;
const STAR_SYMMETRY: f32 = 0.5;
const STAR_RAYS: f32 = 0.5;
const STAR_POINT: f32 = 3.0;

/// Graphics object `gfx`'s picture of light, when every surface adds its light and its picture is
/// a ball or a star.
#[must_use]
pub fn glow_of(store: &RetailDatStore, gfx: DataId) -> Option<Glow> {
    let obj: GfxObj = decode(store, DbType::GfxObj, gfx)?;
    let surfs: Vec<Surface> = obj
        .surfaces
        .iter()
        .filter_map(|s| decode::<Surface>(store, DbType::Surface, *s))
        .collect();
    if surfs.is_empty() || surfs.iter().any(|s| s.surface_type & 0x1_0000 == 0) {
        return None;
    }
    let (w, h, px) = TextureSource::new(store)
        .bgra(surfs[0].orig_texture_id?)
        .ok()?;
    measure(w, h, &px)
}

/// A picture's [`Glow`], from its texels (blue, green, red, alpha; rows from the top). A ball
/// drawn off its card's middle looks rayed from there: it is measured about its own light's.
#[must_use]
pub fn measure(w: u32, h: u32, px: &[u8]) -> Option<Glow> {
    let g = measure_about(w, h, px, glam::Vec2::ZERO, BALL_ROUND)?;
    if g.kind == GlowKind::Ball {
        return Some(g);
    }
    measure_about(w, h, px, middle(w, h, px), BALL_OFF_ROUND)
        .filter(|b| b.kind == GlowKind::Ball)
        .or(Some(g))
}

/// A texel's colour (linear) and its brightness.
fn light(p: &[u8]) -> (Vec3, f32) {
    let lin = |c: u8| math::powf(f32::from(c) / 255.0, 2.2);
    let c = Vec3::new(lin(p[2]), lin(p[1]), lin(p[0])) * (f32::from(p[3]) / 255.0);
    (c, c.dot(Vec3::new(0.2126, 0.7152, 0.0722)))
}

/// Where the texel at `x`, `y` of a `w` by `h` picture lies, -1 to 1 across it.
#[allow(clippy::cast_precision_loss)] // a picture's texel counts
fn place(x: u32, y: u32, w: u32, h: u32) -> glam::Vec2 {
    glam::Vec2::new((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32) * 2.0 - 1.0
}

/// Where the middle of a picture's light lies, -1 to 1 across it.
#[must_use]
pub fn middle(w: u32, h: u32, px: &[u8]) -> glam::Vec2 {
    let (mut at, mut sum) = (glam::Vec2::ZERO, 0.0);
    for (i, p) in (0u32..).zip(px.as_chunks::<4>().0.iter().take((w * h) as usize)) {
        let l = light(p).1;
        at += place(i % w, i / w, w, h) * l;
        sum += l;
    }
    at / f32::max(sum, 1e-9)
}

/// A picture's [`Glow`] seen from `middle`, a ball varying at most `round` round its middle band.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)] // a picture's texel counts and places, and the ring or sector one falls in
fn measure_about(w: u32, h: u32, px: &[u8], middle: glam::Vec2, round: f32) -> Option<Glow> {
    if w == 0 || h == 0 || px.len() < (w * h * 4) as usize {
        return None;
    }
    let mut texels = Vec::with_capacity((w * h) as usize);
    let (mut colour, mut heart, mut heart_n) = (Vec3::ZERO, Vec3::ZERO, 0.0);
    for y in 0..h {
        for x in 0..w {
            let p = &px[((y * w + x) * 4) as usize..][..4];
            let (c, l) = light(p);
            colour += c * l;
            let d = place(x, y, w, h) - middle;
            if d.length() < 1.0 / RINGS as f32 {
                heart += c;
                heart_n += 1.0;
            }
            texels.push((d, l));
        }
    }
    let ring_of = |d: glam::Vec2| ((d.length() * RINGS as f32) as usize).min(RINGS - 1);
    let (mut ring, mut ring_n) = ([0f32; RINGS], [0f32; RINGS]);
    let (mut sector, mut sector_n) = ([0f32; SECTORS], [0f32; SECTORS]);
    for &(d, l) in &texels {
        ring[ring_of(d)] += l;
        ring_n[ring_of(d)] += 1.0;
        let r = d.length();
        if r > 0.3 && r < 0.7 {
            let turn = math::atan2f(d.y, d.x) / std::f32::consts::TAU + 0.5;
            let k = ((turn * SECTORS as f32) as usize).min(SECTORS - 1);
            sector[k] += l;
            sector_n[k] += 1.0;
        }
    }
    for (r, n) in ring.iter_mut().zip(ring_n) {
        *r /= n.max(1.0);
    }
    for (s, n) in sector.iter_mut().zip(sector_n) {
        *s /= n.max(1.0);
    }
    let mean = texels.iter().map(|t| t.1).sum::<f32>() / texels.len() as f32;
    let (mut spread, mut left) = (0.0, 0.0);
    for &(d, l) in &texels {
        spread += (l - mean).powi(2);
        left += (l - ring[ring_of(d)]).powi(2);
    }
    let symmetry = 1.0 - left / f32::max(spread, 1e-9);
    let around = sector.iter().sum::<f32>() / SECTORS as f32;
    let rays = (sector.iter().map(|s| (s - around).powi(2)).sum::<f32>() / SECTORS as f32).sqrt()
        / around.max(1e-6);
    // Brightest at the middle.
    if ring[0] <= 0.0 || ring.iter().any(|&r| r > ring[0]) || colour.max_element() <= 0.0 {
        return None;
    }
    let kind = if rays <= round && symmetry >= BALL_SYMMETRY {
        GlowKind::Ball
    } else if symmetry >= STAR_SYMMETRY && (rays >= STAR_RAYS || ring[0] >= STAR_POINT * ring[1]) {
        GlowKind::Star
    } else {
        return None;
    };
    // Half its light within: the rings' light summed outward, to where it passes half.
    let lit: Vec<f32> = ring.iter().zip(ring_n).map(|(r, n)| r * n).collect();
    let total = lit.iter().sum::<f32>().max(1e-9);
    let mut within = 0.0;
    let mut spread = 1.0;
    for (k, l) in lit.iter().enumerate() {
        if within + l >= total * 0.5 {
            spread = (k as f32 + (total * 0.5 - within) / l.max(1e-9)) / RINGS as f32;
            break;
        }
        within += l;
    }
    Some(Glow {
        kind,
        colour: colour / colour.max_element(),
        strength: (heart / f32::max(heart_n, 1.0)).max_element().min(1.0),
        spread: spread.clamp(1.0 / 15.0, 1.0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lamps of what a solid body wears share one light at every moment, each standing past a
    /// spot that is lit, and move on from spot to spot.
    #[test]
    fn worn_lamps_share_one_light_and_move_from_spot_to_spot() {
        let spots = [Vec3::X, Vec3::Y, -Vec3::X, Vec3::new(0.0, -1.0, 1.0)];
        let mut stood = std::collections::BTreeSet::new();
        for k in 0..400 {
            let lamps = worn(&spots, Vec3::ZERO, 7, f64::from(k) * 0.05);
            let sum: f32 = lamps.iter().map(|l| l.1).sum();
            assert!((sum - 1.0).abs() < 1e-4, "{sum}");
            for (at, _) in lamps {
                let near = |s: &Vec3| (s.distance(at) - WORN_OUT).abs() < 1e-4;
                stood.insert(spots.iter().position(near).expect("past a spot"));
            }
        }
        assert_eq!(stood.len(), spots.len());
        assert!(worn(&[], Vec3::Z, 7, 3.0).iter().all(|l| l.0 == Vec3::Z));
    }

    /// A held thing's light (Ethangar's Staff's crystal) lights a quarter as brightly as a
    /// creature's, over the same reach, in its own colour, and says so to the outdoor shading.
    #[test]
    fn a_held_things_light_is_a_quarter_of_a_creatures() {
        let at = glam::Affine3A::IDENTITY;
        let purple = Vec3::new(0.4, 0.09, 1.0);
        let creature = crate::lamps::place(&carried_source(purple, false), &at, 0, u32::MAX);
        let source = carried_source(purple, true);
        let held = held_lamp(
            crate::lamps::place(&source, &at, 0, u32::MAX),
            source.colour,
        );
        assert!((held.candela - creature.candela * HELD_SHARE).abs() < 1e-6 * creature.candela);
        assert!((held.range - creature.range).abs() < 1e-6);
        // Its own purple, where a creature's is paled toward grey.
        assert_eq!(held.colour, purple / purple.max_element());
        let spread = |c: Vec3| (c.max_element() - c.min_element()) / c.max_element();
        assert!(spread(held.colour) > spread(creature.colour) + 0.2);
        let flags = |l: &crate::lamps::Lamp| {
            let b = crate::lamps::lamp_bytes(l, 0, 0);
            u32::from_le_bytes([b[28], b[29], b[30], b[31]])
        };
        assert_eq!(flags(&held) & !(1 << 16), flags(&creature) & !(1 << 16));
        assert_ne!(flags(&held) & (1 << 16), 0);
        let wgsl = include_str!("shaders/lamp_types.wgsl");
        assert!(wgsl.contains(&format!("const HELD_SHARE: f32 = {HELD_SHARE:?};")));
    }

    /// A 32-texel square picture of `f` over its card (-1 to 1 across), blue-green.
    fn picture(f: impl Fn(f32, f32) -> f32) -> Vec<u8> {
        let mut px = Vec::new();
        for y in 0..32u8 {
            for x in 0..32u8 {
                let d = |i: u8| (f32::from(i) + 0.5) / 16.0 - 1.0;
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to 255
                let v = (f(d(x), d(y)).clamp(0.0, 1.0) * 255.0) as u8;
                px.extend_from_slice(&[v, v / 2, 0, 255]);
            }
        }
        px
    }

    #[test]
    fn a_soft_ball_a_rayed_star_and_a_ring_are_told_apart() {
        let ball = picture(|x, y| 1.0 - (x * x + y * y).sqrt());
        let star = picture(|x, y| {
            let ray = |a: f32, b: f32| (1.0 - a.abs()) * (1.0 - b.abs() * 12.0).max(0.0);
            (ray(x, y) + ray(y, x)).max(1.0 - (x * x + y * y).sqrt() * 6.0)
        });
        // The same soft ball drawn off its card's middle, and the star.
        let off = picture(|x, y| 1.0 - ((x - 0.1).powi(2) + (y + 0.12).powi(2)).sqrt() * 1.2);
        assert_eq!(measure(32, 32, &off).map(|g| g.kind), Some(GlowKind::Ball));
        let ring = picture(|x, y| 1.0 - ((x * x + y * y).sqrt() - 0.6).abs() * 4.0);
        assert_eq!(measure(32, 32, &ball).map(|g| g.kind), Some(GlowKind::Ball));
        assert_eq!(measure(32, 32, &star).map(|g| g.kind), Some(GlowKind::Star));
        assert_eq!(measure(32, 32, &ring), None);
        // From its card's middle it is no ball.
        let seen = measure_about(32, 32, &off, glam::Vec2::ZERO, BALL_ROUND).map(|g| g.kind);
        assert_ne!(seen, Some(GlowKind::Ball));
        let g = measure(32, 32, &ball).expect("a ball");
        assert!(
            g.colour.z > g.colour.y && g.colour.x < 0.01,
            "{:?}",
            g.colour
        );
        assert!(g.strength > 0.8, "{}", g.strength);
        let s = measure(32, 32, &star).expect("a star");
        assert!(g.spread > s.spread, "{} {}", g.spread, s.spread);
    }
}
