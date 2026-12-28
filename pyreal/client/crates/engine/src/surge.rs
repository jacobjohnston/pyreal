//! Surges: a font of magical energy thrown up in bursts (the Power Forges' white columns).
//!
//! Retail's font (setup 0x02000C27, placed in the Power Forges, by the Guardian Lairs' stones and
//! in a few later dungeons) throws a picture of white jagged tendrils round a hollow heart up from
//! its foot eight times a second, each growing a hundredfold as it rises and fades over its two
//! and a half seconds. Its picture is grey and added, so [`crate::puffs::steam_of`] would take it
//! for steam ([`is_picture`] keeps it out). With the enhanced looks each of retail's particles is
//! drawn as a burst of its own ([`Burst`]): arcs of light struck out from its heart, jagged and
//! forking, that strike again and again as it rises, white at their cores. At the font's foot
//! stands a heart of light that throws sparks ([`spark`]). `shaders/surge.wgsl` draws them, one
//! card a burst, added, from a picture of arcs made here ([`picture`]) that it reads twice a pixel.
//!
//! Its light is part of the effect whatever draws its bursts ([`lamp`]): retail's violet for it,
//! whole and at the dats' strength, swelling and sinking a little ([`swell`]).

use glam::{Vec3, Vec4};

use pyreal_animation::MotionDriver;

use crate::particles::{Particles, MAX_PARTICLES};

/// The font's picture (and the one retail's software renderer drew), white tendrils round a
/// hollow heart.
pub const PICTURES: [u32; 2] = [0x0100_28B5, 0x0100_28AF];

/// A burst's card over its picture's reach, so its arcs' glow fades inside it.
const CARD: f32 = 1.15;
/// The foot's heart: its radius, metres, and its strength at its faintest and fullest.
const HEART_RADIUS: f32 = 0.4;
const HEART_HEIGHT: f32 = 0.15;
const HEART: (f32, f32) = (0.45, 0.85);
/// How long one swell of the heart and its lamp takes, seconds.
const SWELL: f64 = 1.7;
/// The font's light: retail's own lamp for it (violet, intensity 100, falloff 8), which is part of
/// the effect. It is lit here in that colour whole and at its strength, where the rule for a light
/// of a colour no lamp burns would pale it and hold it to a faint glow ([`lamp`]).
pub const LIGHT: Vec3 = Vec3::new(0.5776, 0.0, 1.0);
/// How high over the foot the light stands, metres, in a room and under the sky (where the whole
/// column lights the ground round it); the client's intensity it lights with at its fullest in each;
/// its falloff, metres; and its faintest, of its fullest.
const LAMP_HEIGHT: (f32, f32) = (1.6, 3.0);
const LAMP_INTENSITY: (f32, f32) = (20.0, 100.0);
const LAMP_FALLOFF: (f32, f32) = (8.0, 12.0);
const LAMP_LEAST: f32 = 0.8;
/// The colour of its light: white leaning to the violet of the lamp retail gives it.
pub const COLOUR: Vec3 = Vec3::new(0.8, 0.76, 1.0);
/// The sparks a font throws: how many are in the air at once, how long one flies (seconds), how
/// fast it leaves upward and outward (metres a second, least and most), its pull down (m/s²) and
/// its radius, metres.
pub const SPARKS: u32 = 16;
const SPARK_LIFE: f64 = 0.9;
const SPARK_UP: (f32, f32) = (2.2, 4.8);
const SPARK_OUT: (f32, f32) = (0.6, 2.6);
const SPARK_PULL: f32 = 9.8;
const SPARK_RADIUS: f32 = 0.028;

/// The font's light over its foot `foot` in cell slot `cell`, `full` of its fullest (0 to 1): a
/// lamp of its own colour, neither paled nor capped, which a strike's lamp's rule lights in its
/// own colour under the sky, and which vapour and smoke take as any lamp's.
#[must_use]
pub fn lamp(foot: Vec3, cell: u32, full: f32) -> crate::lamps::Lamp {
    let pick = |p: (f32, f32)| {
        if cell == crate::cells::OUTSIDE {
            p.1
        } else {
            p.0
        }
    };
    let intensity = pick(LAMP_INTENSITY) * full;
    let room = crate::renderer::ROOM_LUX / crate::sky::SCENE_LUX;
    let range = pick(LAMP_FALLOFF) * crate::lamps::RANGE_OF_FALLOFF;
    crate::lamps::Lamp {
        position: foot + Vec3::Z * pick(LAMP_HEIGHT),
        colour: LIGHT,
        candela: intensity * room,
        range,
        retail: (LIGHT * intensity).extend(range),
        intensity,
        // A room's own coloured light: lit whole, and no magic light's.
        kind: crate::lamps::LampKind::Mood,
        ..crate::bolts::lamp(foot, LIGHT, 0.0, cell)
    }
}

/// The burst picture's side, pixels, and how far from an arc it keeps the distance, of the
/// picture's half (`surge.wgsl`'s `SURGE_KEPT`).
pub const PICTURE_SIDE: usize = 512;
pub const PICTURE_KEPT: f32 = 0.1;
/// The hollow heart's radius, of the picture's half; how many arcs and how many finer forks each
/// of the two sets strikes; where a fork begins, of the half; how far an arc's path wanders at a
/// coarse kink and a fine one, radians, and how many of each lie along the half; and how much
/// thinner an arc is drawn at its tip (a distance added, of the half).
const HOLLOW: f32 = 0.09;
const SET_ARCS: (u32, u32) = (4, 8);
const FORK_FROM: f32 = 0.27;
const KINK: (f32, f32) = (0.34, 0.12);
const KINKS: (f32, f32) = (6.0, 17.0);
const TAPER: f32 = 0.03;

/// Lays the distance to the piece `a` to `b` (picture space, -1 to 1) into `field`, `thin` added
/// at each end, wherever it is nearer than what is there.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)] // pixels of a small picture
fn lay(field: &mut [f32], a: glam::Vec2, b: glam::Vec2, thin: (f32, f32)) {
    let n = PICTURE_SIDE as f32;
    let px = |v: f32| ((v * 0.5 + 0.5) * n).clamp(0.0, n - 1.0) as usize;
    let (lo, hi) = (a.min(b) - PICTURE_KEPT, a.max(b) + PICTURE_KEPT);
    let ab = b - a;
    for y in px(lo.y)..=px(hi.y) {
        for x in px(lo.x)..=px(hi.x) {
            let p = glam::Vec2::new(x as f32 + 0.5, y as f32 + 0.5) / n * 2.0 - 1.0;
            let t = ((p - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
            let d = p.distance(a + ab * t) + thin.0 + (thin.1 - thin.0) * t;
            let at = &mut field[y * PICTURE_SIDE + x];
            *at = at.min(d);
        }
    }
}

/// One arc laid into `field`: struck out along `way` from `from` of the half to `len`, its path
/// wandering further the further out it is, by a coarse kink and a fine one, each a jagged line
/// through numbers dealt by `rnd`; fading over its last two fifths.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)] // a few dozen knots
fn strike(field: &mut [f32], rnd: &mut impl FnMut() -> f32, way: f32, (from, len): (f32, f32)) {
    let knots = |n: f32, rnd: &mut dyn FnMut() -> f32| -> Vec<f32> {
        (0..=n.ceil() as usize + 1).map(|_| rnd() - 0.5).collect()
    };
    let (coarse, fine) = (knots(KINKS.0, rnd), knots(KINKS.1, rnd));
    let jagged = |k: &[f32], x: f32| {
        let i = x.floor() as usize;
        k[i] + (k[i + 1] - k[i]) * (x - x.floor())
    };
    let smooth = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let at = |r: f32| {
        let wander = (jagged(&coarse, r * KINKS.0) * KINK.0 + jagged(&fine, r * KINKS.1) * KINK.1)
            * 1.6
            * smooth((r - HOLLOW) / (0.45 - HOLLOW));
        let (s, c) = pyreal_primitives::num::math::sin_cosf(way + wander);
        glam::Vec2::new(c, s) * r
    };
    let thin = |r: f32| TAPER * smooth((r - len * 0.6) / (len * 0.4));
    let steps = ((len - from) / 0.012).ceil().max(1.0) as u32;
    for k in 0..steps {
        let (r0, r1) = (
            from + (len - from) * k as f32 / steps as f32,
            from + (len - from) * (k + 1) as f32 / steps as f32,
        );
        lay(field, at(r0), at(r1), (thin(r0), thin(r1)));
    }
}

/// The burst picture, made here: two sets of arcs struck out from a hollow heart and two of finer
/// forks further out (red and blue the arcs, green and alpha the forks), each kept as the distance
/// to its nearest (1 on it, 0 at [`PICTURE_KEPT`] off and beyond), so `surge.wgsl` draws arcs as
/// fine as the pixel at any size from two reads of it.
#[must_use]
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)] // bytes of a small picture
pub fn picture() -> crate::asset::texture::TexturePixels {
    use crate::asset::texture::{PixelLayout, TexturePixels};
    let n = PICTURE_SIDE;
    let mut seed = 0x5EED_0C27_u64;
    let mut rnd = move || {
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    };
    let mut level = vec![0u8; n * n * 4];
    for channel in 0..4usize {
        let fork = channel % 2 == 1;
        let count = if fork { SET_ARCS.1 } else { SET_ARCS.0 };
        let mut field = vec![f32::MAX; n * n];
        let turned = rnd();
        for arc in 0..count {
            // Each in its share of the round, anywhere in it.
            let way =
                (arc as f32 + turned + (rnd() - 0.5) * 0.8) / count as f32 * std::f32::consts::TAU;
            let len = (0.5 + 0.5 * rnd()) * if fork { 0.9 } else { 0.97 };
            let from = if fork {
                FORK_FROM + 0.15 * rnd()
            } else {
                HOLLOW
            };
            strike(&mut field, &mut rnd, way, (from, len.max(from + 0.1)));
        }
        for (i, d) in field.iter().enumerate() {
            let v = (1.0 - d / PICTURE_KEPT).clamp(0.0, 1.0);
            level[i * 4 + channel] = (v * 255.0).round() as u8;
        }
    }
    // Its smaller levels, each the mean of four.
    let mut levels = vec![level];
    let mut side = n;
    while side > 4 {
        let (last, half) = (&levels[levels.len() - 1], side / 2);
        let mut next = vec![0u8; half * half * 4];
        for y in 0..half {
            for x in 0..half {
                for c in 0..4 {
                    let at = |dx: usize, dy: usize| {
                        u32::from(last[((y * 2 + dy) * side + x * 2 + dx) * 4 + c])
                    };
                    next[(y * half + x) * 4 + c] =
                        ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8;
                }
            }
        }
        levels.push(next);
        side = half;
    }
    TexturePixels {
        width: n as u32,
        height: n as u32,
        layout: PixelLayout::Rgba8 { srgb: false },
        levels,
    }
}

/// Makes the burst picture ready, once ([`Surges::picture`]), and pins it: no mesh draws it, so
/// a sweep would free it and it is never made again.
pub fn prepare(engine: &mut crate::Engine) {
    if engine.particles.surges.picture.is_none() {
        let slot = engine.materials.add_texture(&engine.gpu, &picture()).ok();
        if let Some(slot) = slot {
            engine.materials.pin_texture(slot);
        }
        engine.particles.surges.picture = slot;
    }
}

/// The most bursts and feet gathered in a frame: those past them are not drawn.
const BURSTS_MOST: usize = 4096;
const FEET_MOST: usize = 256;

/// A record's kind, as `surge.wgsl` reads it: a burst, a foot's heart or a spark.
const BURST: f32 = 0.0;
const HEART_KIND: f32 = 1.0;
const SPARK: f32 = 2.0;

/// Where spark `k` of the font seeded `seed` is at `clock`, from its foot, and its age (0 to 1 of
/// its flight; 1 once it has landed): thrown up and outward from the foot, falling back, each on
/// its own beat and thrown anew another way each time.
#[must_use]
pub fn spark(seed: u32, k: u32, clock: f64) -> (Vec3, f32) {
    use crate::particles::unit;
    let own = seed ^ k.wrapping_mul(0x9E37_79B9);
    let beat = clock / SPARK_LIFE + f64::from(unit(own));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // which throw, wrapped
    let throw = own ^ ((beat.floor() as i64 as u32).wrapping_mul(0x85EB_CA6B));
    #[allow(clippy::cast_possible_truncation)] // under a second
    let t = (beat.fract() * SPARK_LIFE) as f32;
    let turn = unit(throw ^ 1) * std::f32::consts::TAU;
    let out = SPARK_OUT.0 + (SPARK_OUT.1 - SPARK_OUT.0) * unit(throw ^ 2);
    let up = SPARK_UP.0 + (SPARK_UP.1 - SPARK_UP.0) * unit(throw ^ 3);
    // It flies until it is back at the height it left from.
    let flight = 2.0 * up / SPARK_PULL;
    let t = t.min(flight);
    let (s, c) = pyreal_primitives::num::math::sin_cosf(turn);
    (
        Vec3::new(c * out * t, s * out * t, up * t - 0.5 * SPARK_PULL * t * t),
        t / flight,
    )
}

/// Whether picture `gfx` is the font's.
#[must_use]
pub fn is_picture(gfx: u32) -> bool {
    PICTURES.contains(&gfx)
}

/// Whether an emitter of the font's picture throws its bursts: endless, each swelling many times
/// over as it rises. (The same picture drawn in, shrinking, is retail's own.)
#[must_use]
pub fn is_surge(e: &pyreal_animation::data::ParticleEmitterInfo) -> bool {
    let s = crate::puffs::Stream::of(e);
    s.endless && s.final_scale >= s.start_scale * 4.0 && s.rise > 1.0
}

/// One burst: where its heart is, its reach (metres), its age (0 to 1), its strength (retail's
/// opacity), its seed and its cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Burst {
    pub at: Vec3,
    pub reach: f32,
    pub age: f32,
    pub strength: f32,
    pub seed: u32,
    pub cell: u32,
}

/// A font's foot: where it stands, its cell, its seed, and whether its heart and sparks are
/// drawn (its bursts being arcs) or its light alone is lit (its bursts retail's pictures).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Foot {
    pub at: Vec3,
    pub cell: u32,
    pub seed: u32,
    pub arcs: bool,
}

/// The frame's bursts and feet, their records in the instance list (first, how many), and the
/// fonts' lights ([`lamp`]), which the physical calibration lights: the client's own lights the
/// dats' lamp whole already.
#[derive(Debug, Default)]
pub struct Surges {
    pub bursts: Vec<Burst>,
    pub feet: Vec<Foot>,
    pub range: (u32, u32),
    pub lamps: Vec<crate::lamps::Lamp>,
    /// The burst picture's texture slot ([`picture`]), once it is made ([`prepare`]): without it
    /// a font's bursts are retail's pictures.
    pub picture: Option<u32>,
}

/// How full the heart and the lamp of the font seeded `seed` are at `clock`, 0 to 1: a slow
/// swell with a quicker tremor on it, never a strobe.
#[must_use]
pub fn swell(seed: u32, clock: f64) -> f32 {
    use pyreal_primitives::num::math::sinf;
    let phase = f64::from(crate::particles::unit(seed));
    #[allow(clippy::cast_possible_truncation)] // a share of a swell
    let u = ((clock / SWELL + phase) % 1.0) as f32 * std::f32::consts::TAU;
    (0.5 + 0.36 * sinf(u) + 0.14 * sinf(u * 3.0 + 1.3)).clamp(0.0, 1.0)
}

/// Gathers emitter `e`'s foot, whose light is lit, and with `arcs` its bursts, for the body
/// `driver` in `cell` standing `offset` from where it was stepped: those within its picture's
/// `reach` of `eye` and inside `planes`.
pub fn gather(
    (driver, cell, offset): (&MotionDriver, u32, Vec3),
    e: &pyreal_animation::particles::ParticleEmitter,
    (reach, half, bound): (f32, f32, f32),
    (eye, planes): (Vec3, &[Vec4]),
    arcs: bool,
    out: &mut Surges,
) {
    let o = driver.particle_parent_frame().origin;
    let foot = Vec3::new(o.x, o.y, o.z) + offset;
    let largest = e.info.start_scale.max(e.info.final_scale);
    if foot.distance(eye) / largest <= reach && out.feet.len() < FEET_MOST {
        out.feet.push(Foot {
            at: foot,
            cell,
            seed: crate::pillar_glow::seed_at(cell, foot),
            arcs,
        });
    }
    if !arcs {
        return;
    }
    for p in e.live() {
        if p.translucency >= 1.0 || p.scale <= 0.0 || out.bursts.len() >= BURSTS_MOST {
            continue;
        }
        let at = Vec3::new(p.frame.origin.x, p.frame.origin.y, p.frame.origin.z) + offset;
        if at.distance(eye) / p.scale > reach
            || !crate::particles::in_view(planes, at, p.scale, bound)
        {
            continue;
        }
        #[allow(clippy::cast_possible_truncation)] // a particle's share of its life
        let age = (p.lifetime / p.lifespan.max(1e-3)).clamp(0.0, 1.0) as f32;
        out.bursts.push(Burst {
            at,
            reach: p.scale * half * CARD,
            age,
            strength: (1.0 - p.translucency).clamp(0.0, 1.0),
            seed: crate::particles::seed_of(p),
            cell,
        });
    }
}

/// A record's rows: its centre and reach; its age, strength, seed (16 bits) and kind; the font's
/// colour and the clock. Its material word is the burst picture's slot.
fn rows(
    at: Vec3,
    reach: f32,
    (age, strength): (f32, f32),
    seed: u32,
    kind: f32,
    clock: f32,
) -> [f32; 12] {
    #[allow(clippy::cast_precision_loss)] // 16 bits
    let seed = (seed & 0xFFFF) as f32;
    [
        at.x, at.y, at.z, reach, age, strength, seed, kind, COLOUR.x, COLOUR.y, COLOUR.z, clock,
    ]
}

/// The frame's bursts, hearts and sparks as records after everything else in the list, and the
/// fonts' lights ([`Surges::lamps`]).
pub fn records(p: &mut Particles) {
    let first = u32::try_from(p.instances.len()).unwrap_or(0);
    // The clock wrapped, so its seconds keep their fractions as a float.
    #[allow(clippy::cast_possible_truncation)] // under 4096
    let clock = (p.clock % 4096.0) as f32;
    let surges = std::mem::take(&mut p.surges);
    p.surges.picture = surges.picture;
    let slot = surges.picture.unwrap_or(0);
    let mut out = Vec::with_capacity(surges.bursts.len() + surges.feet.len() * 17);
    let mut lamps = Vec::with_capacity(surges.feet.len());
    for b in &surges.bursts {
        let r = rows(b.at, b.reach, (b.age, b.strength), b.seed, BURST, clock);
        out.push((r, b.strength, b.cell));
    }
    for f in &surges.feet {
        let s = swell(f.seed, p.clock);
        lamps.push(lamp(f.at, f.cell, LAMP_LEAST + (1.0 - LAMP_LEAST) * s));
        if !f.arcs {
            continue;
        }
        let heart = HEART.0 + (HEART.1 - HEART.0) * s;
        let at = f.at + Vec3::Z * HEART_HEIGHT;
        let r = rows(at, HEART_RADIUS, (0.0, heart), f.seed, HEART_KIND, clock);
        out.push((r, heart, f.cell));
        for k in 0..SPARKS {
            let (from_foot, age) = spark(f.seed, k, p.clock);
            if age >= 1.0 {
                continue;
            }
            let r = rows(
                at + from_foot,
                SPARK_RADIUS,
                (age, 1.0),
                f.seed ^ k,
                SPARK,
                clock,
            );
            out.push((r, 1.0, f.cell));
        }
    }
    let room = MAX_PARTICLES.saturating_sub(p.instances.len());
    for (r, strength, cell) in out.into_iter().take(room) {
        p.instances.push((p.drawn.len() + p.records.len(), slot));
        p.records.push((r, strength, cell, 1));
    }
    p.surges.range = (first, u32::try_from(p.instances.len()).unwrap_or(0) - first);
    p.surges.lamps = lamps;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_swell_is_slow_and_never_jumps() {
        let step = 1.0 / 60.0;
        let seen: Vec<f32> = (0..600)
            .map(|k| swell(0x1234_5671, 100.0 + f64::from(k) * step))
            .collect();
        assert!(seen.iter().all(|f| (0.0..=1.0).contains(f)));
        let most = seen
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max);
        assert!(most < 0.06, "{most} a frame");
        let lo = seen.iter().copied().fold(1.0f32, f32::min);
        let hi = seen.iter().copied().fold(0.0f32, f32::max);
        assert!(lo < 0.2 && hi > 0.8, "{lo} {hi}");
        // Two fonts keep their own phases.
        assert!((swell(9, 50.0) - swell(77, 50.0)).abs() > 1e-3);
    }

    #[test]
    fn the_fonts_light_is_its_violet_whole_where_a_magic_lamp_is_paled_and_held() {
        use crate::lamps::{place, Flicker, LampKind, LampSource, RANGE_OF_FALLOFF};
        // The dats' lamp for the font, as the rule for a light no lamp burns places it outdoors.
        let dats = place(
            &LampSource {
                client_offset: None,
                kind: LampKind::Authored,
                offset: Vec3::ZERO,
                colour: LIGHT,
                intensity: 100.0,
                falloff: 8.0,
                flicker: Flicker::Steady,
                shadows: false,
            },
            &glam::Affine3A::IDENTITY,
            crate::cells::OUTSIDE,
            7,
        );
        assert!(dats.colour.y > 0.05, "paled toward grey: {:?}", dats.colour);
        let foot = Vec3::new(30.0, 40.0, 12.0);
        for cell in [crate::cells::OUTSIDE, 5] {
            let own = lamp(foot, cell, 1.0);
            assert_eq!(own.colour, LIGHT, "its violet whole");
            assert!(own.colour.y.abs() < 1e-6 && own.colour.z > own.colour.x);
            assert!(
                own.candela > dats.candela * 4.0,
                "{} {}",
                own.candela,
                dats.candela
            );
            // A strike's lamp's rule lights it in its own colour under the sky, and no magic
            // light's rule holds it or keeps it from vapour.
            assert!(own.flash && own.kind == LampKind::Mood && own.cell == cell);
            assert_eq!(own.retail.truncate(), LIGHT * own.intensity);
            assert!((own.range - own.retail.w).abs() < 1e-6);
            assert!(own.position.z > foot.z + 1.0 && own.position.truncate() == foot.truncate());
        }
        // Under the sky it lights at the dats' own strength, from higher, and reaches further.
        let (sky, room) = (lamp(foot, crate::cells::OUTSIDE, 1.0), lamp(foot, 5, 1.0));
        assert!((sky.intensity - 100.0).abs() < 1e-4 && sky.intensity > room.intensity);
        assert!(sky.position.z > room.position.z);
        assert!((sky.range - 12.0 * RANGE_OF_FALLOFF).abs() < 1e-4 && sky.range > room.range);
        // It sinks no lower than four fifths of its fullest.
        assert!((lamp(foot, 5, LAMP_LEAST).intensity / room.intensity - LAMP_LEAST).abs() < 1e-5);
    }

    #[test]
    fn the_burst_picture_keeps_arcs_round_a_hollow_heart() {
        let p = picture();
        let n = PICTURE_SIDE;
        assert_eq!((p.width as usize, p.height as usize), (n, n));
        assert_eq!(
            p.layout,
            crate::asset::texture::PixelLayout::Rgba8 { srgb: false }
        );
        // Each smaller level a quarter of the one before, down to four pixels a side.
        assert_eq!(p.levels.len(), 8);
        for (k, l) in p.levels.iter().enumerate() {
            assert_eq!(l.len(), (n >> k) * (n >> k) * 4, "level {k}");
        }
        let at = |x: f32, y: f32| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // inside the picture
            let px = |v: f32| ((v * 0.5 + 0.5) * n as f32) as usize;
            let i = (px(y).min(n - 1) * n + px(x).min(n - 1)) * 4;
            [
                p.levels[0][i],
                p.levels[0][i + 1],
                p.levels[0][i + 2],
                p.levels[0][i + 3],
            ]
        };
        // Nothing at its corners or its heart; forks begin further out than arcs.
        assert_eq!(at(-0.99, -0.99), [0; 4]);
        assert_eq!(at(0.99, 0.99), [0; 4]);
        let heart = at(0.0, 0.0);
        assert!(heart[0] < 64 && heart[2] < 64, "{heart:?}");
        assert_eq!((heart[1], heart[3]), (0, 0), "no fork at the heart");
        // Every set has arcs: pixels on one, and far more off any.
        for c in 0..4 {
            let on = p.levels[0]
                .iter()
                .skip(c)
                .step_by(4)
                .filter(|&&v| v > 240)
                .count();
            let off = p.levels[0]
                .iter()
                .skip(c)
                .step_by(4)
                .filter(|&&v| v == 0)
                .count();
            assert!(on > 400, "set {c}: {on} on an arc");
            assert!(off > n * n / 3, "set {c}: {off} off every arc");
        }
        // The same picture every time.
        assert_eq!(p, picture());
    }

    #[test]
    fn the_fonts_picture_is_told_by_its_id() {
        assert!(is_picture(0x0100_28B5) && is_picture(0x0100_28AF));
        // Steam's own puff, and the font's blue and purple kin.
        assert!(!is_picture(0x0100_0FC3) && !is_picture(0x0100_28B0) && !is_picture(0x0100_168C));
    }

    #[test]
    fn a_spark_is_thrown_up_and_out_and_falls_back_near_the_foot() {
        let seed = 0x0BAD_5EED;
        let (mut highest, mut lowest, mut widest) = (0.0f32, 0.0f32, 0.0f32);
        for k in 0..SPARKS {
            let mut last: Option<(Vec3, f32)> = None;
            for frame in 0..600 {
                let (at, age) = spark(seed, k, 50.0 + f64::from(frame) / 60.0);
                assert!((0.0..=1.0).contains(&age));
                highest = highest.max(at.z);
                lowest = lowest.min(at.z);
                widest = widest.max(at.truncate().length());
                // Within one throw it moves a little a frame, and never back toward the foot.
                if let Some((before, was)) = last.filter(|l| l.1 < age) {
                    assert!(
                        at.distance(before) < 0.12,
                        "{} a frame",
                        at.distance(before)
                    );
                    assert!(at.truncate().length() >= before.truncate().length() - 1e-4);
                    let _ = was;
                }
                last = Some((at, age));
            }
        }
        assert!(highest > 0.8 && highest < 1.5, "{highest}");
        assert!(lowest > -1e-3, "it dies where it lands: {lowest}");
        assert!(widest > 1.0 && widest < 2.6, "{widest}");
        // Each spark is thrown its own way, and another way the next time.
        let a = spark(seed, 0, 50.0).0;
        assert!(a.distance(spark(seed, 1, 50.0).0) > 1e-3);
        let dir = |clock: f64| {
            let at = spark(seed, 0, clock).0.truncate();
            at / at.length().max(1e-6)
        };
        let phase = 1.0 - f64::from(crate::particles::unit(seed));
        let (first, second) = (
            dir((phase + 0.5) * SPARK_LIFE),
            dir((phase + 1.5) * SPARK_LIFE),
        );
        assert!(first.distance(second) > 1e-3);
    }
}
