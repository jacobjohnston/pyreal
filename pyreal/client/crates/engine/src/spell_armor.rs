//! Life Magic's armour and protection spells with the enhanced looks: Armor or an element's
//! Protection gathers plates in its retail colour that fly in and fall into place as an abstract suit of armour over the body, each part shelled in plates sized
//! to its own mesh and riding on it, so the suit has the creature's shape, over [`SECONDS`]
//! ([`assemble`]); Imperil or a Vulnerability shows that suit whole, then bursts it into shards of magic shrapnel
//! ([`shatter`]). The higher the spell's level, the more solid its armour ([`opacity`]). Retail's
//! own pictures for the cast are left out while it is drawn ([`dressing`]).
//!
//! A cast is told by its retail emitters ([`sign`]): each Shield Up or Down script grows or shrinks
//! retail's four shield panels of its colour round the body ([`SHIELDS`]): grey for Armor, Imperil
//! and Bludgeoning, red for Fire, orange for Piercing, yellow for Blade, green for Acid, blue for
//! Cold and purple for Lightning. Item Magic's armour spells (Impenetrability, Brittlemail, the
//! banes and lures) keep retail's look.

use glam::{Affine3A, Quat, Vec2, Vec3};
use pyreal_animation::data::{ParticleEmitterInfo, ParticleType};
use pyreal_primitives::num::math;

/// One colour of Life Magic's shields: the first of retail's four panels (the others follow it),
/// the star glints drawn in round them (the suit's card), its plates' colour (and theirs for a cast
/// the client knows is a Bludgeoning spell, which shares Armor's look), and its Shield Up and Shield
/// Down scripts (a player's table's, then the one 35 creature tables share), whose intensity
/// names the spell's level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shield {
    pub panels: u32,
    pub star: u32,
    pub colour: Vec3,
    pub bludgeoning: Vec3,
    pub up: [u32; 2],
    pub down: [u32; 2],
}

/// Every shield colour: grey (Armor and Imperil a dark steel, Bludgeoning a whiter one), red (Fire),
/// orange (Piercing), yellow (Blade), green (Acid), blue (Cold) and purple (Lightning). The colours
/// keep retail's panels' hues.
pub const SHIELDS: [Shield; 7] = [
    Shield {
        panels: 0x0100_1666,
        star: 0x0100_1098,
        colour: Vec3::new(0.42, 0.47, 0.58),
        bludgeoning: Vec3::new(0.92, 0.95, 1.0),
        up: [0x3300_068F, 0x3300_0693],
        down: [0x3300_0687, 0x3300_0698],
    },
    Shield {
        panels: 0x0100_1672,
        star: 0x0100_1097,
        colour: Vec3::new(1.0, 0.22, 0.12),
        bludgeoning: Vec3::new(1.0, 0.22, 0.12),
        up: [0x3300_069E, 0x3300_068B],
        down: [0x3300_068C, 0x3300_067E],
    },
    Shield {
        panels: 0x0100_166A,
        star: 0x0100_108C,
        colour: Vec3::new(1.0, 0.55, 0.12),
        bludgeoning: Vec3::new(1.0, 0.55, 0.12),
        up: [0x3300_0691, 0x3300_067F],
        down: [0x3300_0699, 0x3300_0697],
    },
    Shield {
        panels: 0x0100_167A,
        star: 0x0100_108A,
        colour: Vec3::new(1.0, 0.9, 0.25),
        bludgeoning: Vec3::new(1.0, 0.9, 0.25),
        up: [0x3300_069A, 0x3300_0684],
        down: [0x3300_069C, 0x3300_069D],
    },
    Shield {
        panels: 0x0100_1662,
        star: 0x0100_108B,
        colour: Vec3::new(0.45, 1.0, 0.2),
        bludgeoning: Vec3::new(0.45, 1.0, 0.2),
        up: [0x3300_0686, 0x3300_0688],
        down: [0x3300_0692, 0x3300_068A],
    },
    Shield {
        panels: 0x0100_1652,
        star: 0x0100_108E,
        colour: Vec3::new(0.25, 0.55, 1.0),
        bludgeoning: Vec3::new(0.25, 0.55, 1.0),
        up: [0x3300_0676, 0x3300_067C],
        down: [0x3300_0680, 0x3300_067D],
    },
    Shield {
        panels: 0x0100_166E,
        star: 0x0100_1093,
        colour: Vec3::new(0.72, 0.3, 1.0),
        bludgeoning: Vec3::new(0.72, 0.3, 1.0),
        up: [0x3300_0694, 0x3300_0685],
        down: [0x3300_069B, 0x3300_0696],
    },
];

/// The shield colour whose panels picture `id` is one of.
#[must_use]
pub fn shield_of(id: u32) -> Option<&'static Shield> {
    SHIELDS
        .iter()
        .find(|s| (s.panels..s.panels + 4).contains(&id))
}

/// The intensity a server sends with each level's spell (its first scarab's scale: lead for I up
/// to pyreal for VI, and VI's for VII and VIII, so those three look alike), and how solid the
/// armour is drawn at it, 0 faint to 1 solid. The one table to retune or flip.
pub const LEVELS: [(f32, f32); 6] = [
    (0.05, 0.25),
    (0.2, 0.4),
    (0.4, 0.55),
    (0.5, 0.7),
    (0.6, 0.85),
    (1.0, 1.0),
];

/// How solid a cast played at `intensity` is drawn ([`LEVELS`]): the first level at or above it, as
/// a script table resolves it; a cast of no known intensity is drawn at the highest.
#[must_use]
pub fn opacity(intensity: Option<f32>) -> f32 {
    let last = LEVELS[LEVELS.len() - 1].1;
    intensity.map_or(last, |i| {
        LEVELS
            .iter()
            .find(|(at, _)| i <= *at + 1e-4)
            .map_or(last, |(_, o)| *o)
    })
}

/// How long a buff takes to assemble, seconds; how long the whole suit holds after, and how long it
/// takes to fade.
pub const SECONDS: f32 = 1.5;
const HOLD: f32 = 0.3;
const FADE: f32 = 0.5;
/// A debuff: how long its suit takes to show, when it bursts, and when its last shard is gone.
const SHOW: f32 = 0.12;
pub const BURST: f32 = 0.35;
pub const BROKEN: f32 = 1.5;

/// The last plate leaves this long after the first, the rings from the feet up; a plate's own
/// leeway on that; how long one flies.
const STAGGER: f32 = 0.38;
const JITTER: f32 = 0.15;
pub const FLIGHT: f32 = 0.95;
/// Where a plate sets out, over the body's height: how far out, how far it swirls round the body
/// on its way, radians, and how much it overshoots into place.
const FAR: (f32, f32) = (1.0, 1.5);
const SWIRL: f32 = 1.3;
const SNAP: f32 = 1.4;
/// How long a plate's edge flashes on landing, seconds; and the sweep of light up the finished
/// suit: how long it takes and how wide it is, over the height.
const LANDING: f32 = 0.14;
const SWEEP: f32 = 0.3;
const SWEEP_WIDTH: f32 = 0.12;

/// A burst shard's speed out from its plate, up and sideways, metres a second for a body of
/// [`HUMAN`]'s height; its fall, metres a second a second; its spin, radians a second.
const OUT: (f32, f32) = (2.0, 3.6);
const LIFT: (f32, f32) = (0.6, 1.8);
const SIDE: f32 = 0.9;
const GRAVITY: f32 = 6.5;
const SPIN: (f32, f32) = (6.0, 14.0);
/// The height the speeds are given for.
const HUMAN: f32 = 1.84;

/// The suit's light at its strongest, and how far it reaches over the body's height.
pub const LAMP_INTENSITY: f32 = 0.12;
pub const LAMP_FALLOFF: f32 = 0.8;
/// The most suits on one body at once, the farthest a suit is drawn from the eye (past it the
/// cast is retail's), metres.
pub const BODY_MOST: usize = 3;
pub const REACH: f32 = 60.0;

/// A part's shell: how far round its mesh, a share of its width and a share of the body's size;
/// the flattest a ring is, its shorter half over its longer; the smallest part shelled, over the
/// body's size; the most rings along a part; the fewest and most plates round a ring; a plate's
/// share of its place (the gap between plates).
const MARGIN: f32 = 1.1;
const PAD: f32 = 0.025;
const FLATTEST: f32 = 0.5;
const SMALLEST: f32 = 0.1;
const LONGEST: u32 = 4;
const PLATES: (u32, u32) = (4, 12);
const FILL: f32 = 0.9;
/// How wide a plate is meant to be, over the body's size, and the most plates a suit has.
const PLATE: f32 = 0.11;
pub const MOST_PLATES: usize = 240;

/// Whether a cast raises the armour or lowers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Buff,
    Debuff,
}

impl Kind {
    /// How long its suit is drawn, seconds.
    #[must_use]
    pub fn seconds(self) -> f32 {
        match self {
            Self::Buff => SECONDS + HOLD + FADE,
            Self::Debuff => BROKEN,
        }
    }
}

/// What a cast is drawn as: buff or debuff, its colour (and a Bludgeoning spell's), the picture its
/// plates are drawn on, and the scripts its level and its spell are read from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sign {
    pub kind: Kind,
    pub colour: Vec3,
    pub bludgeoning: Vec3,
    pub card: u32,
    pub scripts: [u32; 2],
}

/// The cast an emitter drawing picture `id` starts, if it starts one: a shield's growing panels (a
/// buff) or its shrinking ones (a debuff).
#[must_use]
pub fn sign(id: u32, e: &ParticleEmitterInfo) -> Option<Sign> {
    if e.particle_type != ParticleType::ParabolicGvgagr {
        return None;
    }
    let shield = shield_of(id)?;
    let (kind, scripts) = if e.start_scale < e.final_scale {
        (Kind::Buff, shield.up)
    } else {
        (Kind::Debuff, shield.down)
    };
    Some(Sign {
        kind,
        colour: shield.colour,
        bludgeoning: shield.bludgeoning,
        card: shield.star,
        scripts,
    })
}

/// Whether picture `id`, started with a shield cast, is one of retail's pictures for it (its
/// panels or its stars), which its suit stands in for.
#[must_use]
pub fn dressing(id: u32) -> bool {
    shield_of(id).is_some() || SHIELDS.iter().any(|s| s.star == id)
}

/// A body part as a suit is fitted to it: which part, its mesh's least and most corner in its own
/// frame (scaled as drawn), metres, and its place in the body's frame (x right, y ahead, z up from
/// its feet) as it stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PartBox {
    pub part: usize,
    pub lo: Vec3,
    pub hi: Vec3,
    pub place: Affine3A,
}

/// A plate on its part: which part (`None` the body itself), its middle, its way out (unit) and
/// its way along the part (unit) in the part's frame, its half width and half height, metres, and
/// how far up the body it was at the cast (0 at the feet, 1 at the top).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mount {
    pub part: Option<usize>,
    pub at: Vec3,
    pub normal: Vec3,
    pub up: Vec3,
    pub half: Vec2,
    pub along: f32,
}

/// A body's suit: its plates on its parts, and the body's largest extent and middle at the cast.
#[derive(Debug, Clone, PartialEq)]
pub struct Shell {
    pub mounts: Vec<Mount>,
    pub size: f32,
    pub middle: Vec3,
}

/// The suit for a body of `parts`: each part a little more than [`SMALLEST`] shelled in rings of
/// plates round its longest way, as many rings as it is long. A body with no parts read is one
/// part, a box from its setup's `height` and `radius` at `scale`.
#[must_use]
pub fn shell(parts: &[PartBox], height: f32, radius: f32, scale: f32) -> Shell {
    // A body of many parts takes bigger plates, so no suit draws more than [`MOST_PLATES`].
    let first = shell_of(parts, height, radius, scale, PLATE);
    #[allow(clippy::cast_precision_loss)]
    let over = first.mounts.len() as f32 / MOST_PLATES as f32;
    if over <= 1.0 {
        return first;
    }
    let mut plate = PLATE * over.sqrt();
    loop {
        let mut s = shell_of(parts, height, radius, scale, plate);
        if s.mounts.len() <= MOST_PLATES || plate > 1.0 {
            // Past that, the parts named first (a body's trunk before its fingers).
            s.mounts.truncate(MOST_PLATES);
            return s;
        }
        plate *= 1.15;
    }
}

fn shell_of(parts: &[PartBox], height: f32, radius: f32, scale: f32, plate: f32) -> Shell {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let h = if height > 0.1 { height } else { HUMAN } * scale;
    let r = if radius > 0.05 {
        radius * scale
    } else {
        0.35 * h
    };
    let own = [PartBox {
        part: usize::MAX,
        lo: Vec3::new(-0.5 * r, -0.35 * r, 0.0),
        hi: Vec3::new(0.5 * r, 0.35 * r, h),
        place: Affine3A::IDENTITY,
    }];
    let parts = if parts.is_empty() { &own[..] } else { parts };
    let (lo, hi) = parts
        .iter()
        .flat_map(|b| (0..8).map(move |c| b.place.transform_point3(corner(b, c))))
        .fold(
            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
            |(l, m), p| (l.min(p), m.max(p)),
        );
    let size = (hi - lo).max_element().max(0.1);
    let tall = (hi.z - lo.z).max(1e-3);
    let mut mounts = Vec::new();
    for b in parts {
        let e = b.hi - b.lo;
        if e.max_element() < SMALLEST * size {
            continue;
        }
        // Round its longest way.
        let i = if e.x >= e.y && e.x >= e.z {
            0
        } else if e.y >= e.z {
            1
        } else {
            2
        };
        let ways = [Vec3::X, Vec3::Y, Vec3::Z];
        let (a, u, v) = (ways[i], ways[(i + 1) % 3], ways[(i + 2) % 3]);
        let (length, wide, deep) = (e[i], e[(i + 1) % 3], e[(i + 2) % 3]);
        let mut half = Vec2::new(wide, deep) * 0.5 * MARGIN + Vec2::splat(PAD * size);
        half = half.max(Vec2::splat(half.max_element() * FLATTEST));
        let middle = (b.lo + b.hi) * 0.5;
        // Plates near square, about [`PLATE`] of the body's size across.
        let round = std::f32::consts::PI * (1.5 * (half.x + half.y) - (half.x * half.y).sqrt());
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a few plates
        let mut n = (round / (plate * size))
            .round()
            .clamp(PLATES.0 as f32, PLATES.1 as f32) as u32;
        n += n % 2;
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        #[allow(clippy::cast_sign_loss)] // a few rings
        let rings = (length / (round / n as f32))
            .round()
            .clamp(1.0, LONGEST as f32) as u32;
        #[allow(clippy::cast_precision_loss)]
        let step = length / rings as f32;
        #[allow(clippy::cast_precision_loss)]
        let nf = n as f32;
        let part = (b.part != usize::MAX).then_some(b.part);
        for k in 0..rings {
            #[allow(clippy::cast_precision_loss)]
            let along = b.lo[i] + (k as f32 + 0.5) * step;
            for j in 0..n {
                #[allow(clippy::cast_precision_loss)]
                let t = (j as f32 + 0.5 * (k % 2) as f32) / nf * std::f32::consts::TAU;
                let (sn, cs) = (math::sinf(t), math::cosf(t));
                let normal = (u * (cs / half.x) + v * (sn / half.y)).normalize();
                let at = a * along
                    + u * (middle[(i + 1) % 3] + cs * half.x)
                    + v * (middle[(i + 2) % 3] + sn * half.y);
                let height = (b.place.transform_point3(at).z - lo.z) / tall;
                mounts.push(Mount {
                    part,
                    at,
                    normal,
                    up: a,
                    half: Vec2::new(round / nf * 0.5 * FILL, step * 0.5 * FILL),
                    along: height.clamp(0.0, 1.0),
                });
            }
        }
    }
    Shell {
        mounts,
        size,
        middle: (lo + hi) * 0.5,
    }
}

/// Corner `c` (0 to 7) of part `b`'s box in its own frame.
fn corner(b: &PartBox, c: u32) -> Vec3 {
    Vec3::new(
        if c & 1 == 0 { b.lo.x } else { b.hi.x },
        if c & 2 == 0 { b.lo.y } else { b.hi.y },
        if c & 4 == 0 { b.lo.z } else { b.hi.z },
    )
}

/// A plate where its part stands now, in the body's frame: its middle, its way out (unit), its way
/// along its part (unit), its half width and half height, metres, and how far up the body it was.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plate {
    pub at: Vec3,
    pub normal: Vec3,
    pub up: Vec3,
    pub half: Vec2,
    pub along: f32,
}

impl Plate {
    /// Its way across (unit), so that across, out and up turn as x, y and z do.
    #[must_use]
    pub fn across(&self) -> Vec3 {
        self.normal.cross(self.up)
    }
}

/// The suit's plates where their parts stand now: `place` gives each part's place in the body's
/// frame (`None` the body itself); a plate whose part has none is left out.
#[must_use]
pub fn plates(shell: &Shell, place: impl Fn(Option<usize>) -> Option<Affine3A>) -> Vec<Plate> {
    shell
        .mounts
        .iter()
        .filter_map(|m| {
            let p = place(m.part)?;
            let normal = p.transform_vector3(m.normal).try_normalize()?;
            // Upright as the part turns, square to the way out.
            let up = p.transform_vector3(m.up);
            let up = (up - normal * normal.dot(up)).try_normalize()?;
            Some(Plate {
                at: p.transform_point3(m.at),
                normal,
                up,
                half: m.half,
                along: m.along,
            })
        })
        .collect()
}

/// One piece of a suit as drawn: its middle in the body's frame, its half extents across and up
/// (their lengths the piece's half width and half height), its way out (unit), its shape (0 whole,
/// 1 and 2 the halves either side of its diagonal), how much of it shows and how bright its edge
/// flashes, each 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub at: Vec3,
    pub across: Vec3,
    pub up: Vec3,
    pub normal: Vec3,
    pub shape: u8,
    pub shows: f32,
    pub flash: f32,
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

fn between(r: (f32, f32), t: f32) -> f32 {
    r.0 + (r.1 - r.0) * t
}

fn smooth(a: f32, b: f32, t: f32) -> f32 {
    let x = ((t - a) / (b - a)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// A random turn from `seed`: about a random axis, up to half a turn.
fn tumble(seed: u32) -> Quat {
    let axis = Vec3::new(
        roll(seed, 11) - 0.5,
        roll(seed, 12) - 0.5,
        roll(seed, 13) - 0.5,
    )
    .try_normalize()
    .unwrap_or(Vec3::X);
    Quat::from_axis_angle(axis, (0.4 + 0.6 * roll(seed, 14)) * std::f32::consts::PI)
}

/// When plate `k`, `along` the way up the body, leaves and lands, seconds into the cast, for a
/// suit of `seed`: the feet's first.
#[must_use]
pub fn flight(along: f32, seed: u32, k: usize) -> (f32, f32) {
    #[allow(clippy::cast_possible_truncation)] // a plate's number
    let leaves = STAGGER * along.clamp(0.0, 1.0) + JITTER * roll(seed, k as u32);
    (leaves, leaves + FLIGHT)
}

/// The buff's pieces `t` seconds into the cast, one a plate of `plates`, for a body of `size` and a
/// suit of `seed`; none past its end.
#[must_use]
pub fn assemble(plates: &[Plate], size: f32, seed: u32, t: f32) -> Vec<Piece> {
    if !(0.0..Kind::Buff.seconds()).contains(&t) {
        return Vec::new();
    }
    let swirl = if roll(seed, 1) < 0.5 { -SWIRL } else { SWIRL };
    let fade = 1.0 - smooth(SECONDS + HOLD, SECONDS + HOLD + FADE, t);
    // The sweep of light up the finished suit.
    let sweep = (t - SECONDS) / SWEEP;
    let mut out = Vec::with_capacity(plates.len());
    for (k, p) in plates.iter().enumerate() {
        #[allow(clippy::cast_possible_truncation)] // a plate's number
        let s = seed ^ (k as u32).wrapping_mul(0x2545_F491);
        let (leaves, lands) = flight(p.along, seed, k);
        if t < leaves {
            continue;
        }
        let u = ((t - leaves) / FLIGHT).clamp(0.0, 1.0);
        // Eased in, overshooting a little and settling ([`SNAP`]).
        let e = 1.0 + (SNAP + 1.0) * (u - 1.0).powi(3) + SNAP * (u - 1.0).powi(2);
        let turn = 1.0 - (1.0 - u).powi(3);
        // Round the body in a spiral: from far out and a swirl back, at a height of its own.
        let a0 = math::atan2f(p.at.y, p.at.x);
        let r1 = Vec2::new(p.at.x, p.at.y).length();
        let r0 = between(FAR, roll(s, 2)) * size + r1;
        let z0 = p.at.z + (roll(s, 3) - 0.35) * 0.6 * size;
        let a = a0 + swirl * (1.0 - turn) * (0.6 + 0.4 * roll(s, 4));
        let r = r0 + (r1 - r0) * e;
        let z = z0 + (p.at.z - z0) * e;
        let at = Vec3::new(math::cosf(a) * r, math::sinf(a) * r, z);
        let twist = tumble(s).slerp(Quat::IDENTITY, turn);
        let grow = 0.35 + 0.65 * turn;
        let landed = t - lands;
        let mut flash = if landed >= 0.0 {
            math::expf(-landed / LANDING)
        } else {
            0.0
        };
        let band = p.along - sweep;
        if (0.0..=1.4).contains(&sweep) {
            flash = flash.max(0.7 * math::expf(-(band * band) / (SWEEP_WIDTH * SWEEP_WIDTH)));
        }
        out.push(Piece {
            at,
            across: twist * p.across() * p.half.x * grow,
            up: twist * p.up * p.half.y * grow,
            normal: twist * p.normal,
            shape: 0,
            shows: smooth(0.0, 0.18, u) * fade,
            flash: flash * fade,
        });
    }
    out
}

/// The debuff's pieces `t` seconds into the cast: the suit whole and cracking until [`BURST`],
/// then each plate broken in two and thrown out, falling and spinning, gone by [`BROKEN`].
#[must_use]
pub fn shatter(plates: &[Plate], size: f32, seed: u32, t: f32) -> Vec<Piece> {
    if !(0.0..BROKEN).contains(&t) {
        return Vec::new();
    }
    let shows = smooth(0.0, SHOW, t);
    if t < BURST {
        return plates
            .iter()
            .enumerate()
            .map(|(k, p)| {
                #[allow(clippy::cast_possible_truncation)] // a plate's number
                let s = seed ^ (k as u32).wrapping_mul(0x2545_F491);
                // Cracks running through it: its edge flickering brighter toward the burst.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a step
                let beat = (t * 30.0) as u32;
                let crack = smooth(BURST * 0.4, BURST, t) * roll(s, 20 + beat);
                Piece {
                    at: p.at,
                    across: p.across() * p.half.x,
                    up: p.up * p.half.y,
                    normal: p.normal,
                    shape: 0,
                    shows,
                    flash: crack,
                }
            })
            .collect();
    }
    let tau = t - BURST;
    let life = (BROKEN - BURST).max(1e-3);
    let k_speed = (size / HUMAN).sqrt();
    let mut out = Vec::with_capacity(plates.len() * 2);
    for (k, p) in plates.iter().enumerate() {
        #[allow(clippy::cast_possible_truncation)] // a plate's number
        let s0 = seed ^ (k as u32).wrapping_mul(0x2545_F491);
        for half in 1..=2u8 {
            let s = s0 ^ u32::from(half).wrapping_mul(0x68E3_1DA4);
            let away = if half == 1 { -1.0 } else { 1.0 };
            let corner = (p.across() + p.up).normalize() * away;
            let v = (p.normal * between(OUT, roll(s, 5))
                + Vec3::Z * between(LIFT, roll(s, 6))
                + p.across() * (roll(s, 7) - 0.5) * 2.0 * SIDE
                + corner * 0.5)
                * k_speed;
            let at = p.at + v * tau - Vec3::Z * 0.5 * GRAVITY * k_speed * tau * tau;
            let axis = Vec3::new(roll(s, 8) - 0.5, roll(s, 9) - 0.5, roll(s, 10) - 0.5)
                .try_normalize()
                .unwrap_or(Vec3::Z);
            let spin = Quat::from_axis_angle(axis, between(SPIN, roll(s, 11)) * tau);
            let shrink = 1.0 - 0.45 * tau / life;
            out.push(Piece {
                at,
                across: spin * p.across() * p.half.x * shrink,
                up: spin * p.up * p.half.y * shrink,
                normal: spin * p.normal,
                shape: half,
                shows: 1.0 - smooth(0.35, 1.0, tau / life),
                flash: math::expf(-tau / 0.1),
            });
        }
    }
    out
}

/// How strong the light the suit gives off is, `t` seconds into a cast of `kind`: growing as the
/// buff's plates land, a flash as the debuff's suit bursts.
#[must_use]
pub fn light(kind: Kind, t: f32) -> f32 {
    match kind {
        Kind::Buff => {
            smooth(0.4, SECONDS, t) * (1.0 - smooth(SECONDS + HOLD, SECONDS + HOLD + FADE, t))
        }
        Kind::Debuff if t < BURST => 0.4 * smooth(0.0, SHOW, t),
        Kind::Debuff => 1.6 * math::expf(-(t - BURST) / 0.2),
    }
}

/// A suit being drawn on a body: its cast, when its script began on the body's clock (which
/// names it), when on the frame's clock, its plates on the body's parts, its own seed and how
/// solid it is drawn ([`opacity`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Suit {
    pub sign: Sign,
    pub began: f64,
    pub start: f64,
    pub shell: Shell,
    pub seed: u32,
    pub opacity: f32,
}

impl Suit {
    /// Its pieces `t` seconds into its cast, its plates where their parts stand now.
    #[must_use]
    pub fn pieces(&self, plates: &[Plate], t: f32) -> Vec<Piece> {
        match self.sign.kind {
            Kind::Buff => assemble(plates, self.shell.size, self.seed, t),
            Kind::Debuff => shatter(plates, self.shell.size, self.seed, t),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part's box `lo`..`hi` in its own frame, its middle at `at` in the body's.
    fn part(k: usize, lo: [f32; 3], hi: [f32; 3], at: [f32; 3]) -> PartBox {
        let (lo, hi) = (Vec3::from(lo), Vec3::from(hi));
        PartBox {
            part: k,
            lo: lo - (lo + hi) * 0.5,
            hi: hi - (lo + hi) * 0.5,
            place: Affine3A::from_translation(Vec3::from(at)),
        }
    }

    /// A man `k` times his size: legs, body, arms, head and a finger.
    fn man(k: f32) -> Vec<PartBox> {
        let b = |n, lo: [f32; 3], hi: [f32; 3]| {
            let (l, h) = (Vec3::from(lo) * k, Vec3::from(hi) * k);
            part(n, l.into(), h.into(), ((l + h) * 0.5).into())
        };
        vec![
            b(0, [-0.2, -0.1, 0.0], [-0.02, 0.1, 0.95]),
            b(1, [0.02, -0.1, 0.0], [0.2, 0.1, 0.95]),
            b(2, [-0.22, -0.14, 0.95], [0.22, 0.14, 1.5]),
            b(3, [-0.3, -0.08, 0.85], [-0.18, 0.08, 1.5]),
            b(4, [0.18, -0.08, 0.85], [0.3, 0.08, 1.5]),
            b(5, [-0.11, -0.12, 1.5], [0.11, 0.12, 1.84]),
            b(6, [0.3, 0.0, 0.84], [0.32, 0.02, 0.86]),
        ]
    }

    /// A four-legged beast: a long body, four legs and a head ahead.
    fn beast() -> Vec<PartBox> {
        let mut v = vec![
            part(0, [-0.4, -1.0, 0.7], [0.4, 1.0, 1.3], [0.0, 0.0, 1.0]),
            part(5, [-0.2, 1.0, 0.9], [0.2, 1.5, 1.4], [0.0, 1.25, 1.15]),
        ];
        for (k, (x, y)) in [(-0.3, -0.8), (0.3, -0.8), (-0.3, 0.8), (0.3, 0.8)]
            .iter()
            .enumerate()
        {
            v.push(part(
                k + 1,
                [x - 0.1, y - 0.1, 0.0],
                [x + 0.1, y + 0.1, 0.7],
                [*x, *y, 0.35],
            ));
        }
        v
    }

    fn at_cast(s: &Shell, parts: &[PartBox]) -> Vec<Plate> {
        plates(s, |k| match k {
            Some(k) => parts.iter().find(|p| p.part == k).map(|p| p.place),
            None => Some(Affine3A::IDENTITY),
        })
    }

    #[test]
    fn each_part_is_shelled_in_plates_of_its_own_size() {
        for parts in [man(1.0), man(0.65), man(1.8), beast()] {
            let s = shell(&parts, 0.0, 0.0, 1.0);
            for b in &parts {
                let mine: Vec<&Mount> =
                    s.mounts.iter().filter(|m| m.part == Some(b.part)).collect();
                let e = b.hi - b.lo;
                if e.max_element() < SMALLEST * s.size {
                    assert!(mine.is_empty(), "a finger is left bare");
                    continue;
                }
                assert!(mine.len() >= 4, "part {} has {}", b.part, mine.len());
                // Round the part's own mesh, close to it, facing out from its middle.
                let slack = e * (MARGIN - 1.0) + Vec3::splat(PAD * s.size + 1e-3);
                for m in mine {
                    let fits = m.at.abs().cmple(e * 0.5 + slack).all();
                    assert!(fits, "part {}: {m:?}", b.part);
                    assert!(m.normal.dot(m.at) > 0.0);
                    assert!(m.normal.dot(m.up).abs() < 1e-4);
                }
            }
        }
        // A body of many parts takes bigger plates.
        let mut many = beast();
        for k in 0..40 {
            #[allow(clippy::cast_precision_loss)]
            let x = k as f32 * 0.05;
            many.push(part(
                10 + k,
                [x, 0.0, 1.0],
                [x + 0.3, 0.3, 1.8],
                [x, 0.0, 1.4],
            ));
        }
        assert!(shell(&many, 0.0, 0.0, 1.0).mounts.len() <= MOST_PLATES);
        // The plates grow with the body.
        let small = shell(&man(0.65), 0.0, 0.0, 1.0).mounts[0].half;
        let big = shell(&man(1.8), 0.0, 0.0, 1.0).mounts[0].half;
        assert!(big.x > small.x && big.y > small.y);
    }

    #[test]
    fn the_suit_has_the_creatures_shape() {
        // A man's legs are shelled up and down, a beast's body along its length, its legs each in
        // their own plates.
        let m = shell(&man(1.0), 0.0, 0.0, 1.0);
        assert!(m
            .mounts
            .iter()
            .filter(|p| p.part == Some(0))
            .all(|p| p.up == Vec3::Z));
        let b = shell(&beast(), 0.0, 0.0, 1.0);
        assert!(b
            .mounts
            .iter()
            .filter(|p| p.part == Some(0))
            .all(|p| p.up == Vec3::Y));
        for leg in 1..=4 {
            assert!(b.mounts.iter().filter(|p| p.part == Some(leg)).count() >= 4);
        }
        // How far up the body each plate is.
        let feet = m
            .mounts
            .iter()
            .filter(|p| p.part == Some(0))
            .map(|p| p.along);
        let head = m
            .mounts
            .iter()
            .filter(|p| p.part == Some(5))
            .map(|p| p.along);
        assert!(feet.fold(0.0, f32::max) < head.fold(1.0, f32::min));
    }

    #[test]
    fn the_plates_ride_on_their_parts() {
        let parts = man(1.0);
        let s = shell(&parts, 0.0, 0.0, 1.0);
        let still = at_cast(&s, &parts);
        // The right arm swings forward: its plates go with it, the rest stay.
        let swung = plates(&s, |k| match k {
            Some(4) => Some(
                Affine3A::from_translation(Vec3::new(0.24, 0.0, 1.5))
                    * Affine3A::from_rotation_x(1.2)
                    * Affine3A::from_translation(Vec3::new(0.0, 0.0, -0.325)),
            ),
            Some(k) => parts.iter().find(|p| p.part == k).map(|p| p.place),
            None => None,
        });
        assert_eq!(still.len(), swung.len());
        let mut forward = (0.0, 0.0);
        for ((a, b), m) in still.iter().zip(&swung).zip(&s.mounts) {
            if m.part == Some(4) {
                forward = (forward.0 + b.at.y - a.at.y, forward.1 + 1.0);
                assert!((b.normal.length() - 1.0).abs() < 1e-4 && b.normal.dot(b.up).abs() < 1e-4);
            } else {
                assert!(a.at.distance(b.at) < 1e-5);
            }
        }
        assert!(
            forward.1 > 0.0 && forward.0 / forward.1 > 0.1,
            "{forward:?}"
        );
    }

    #[test]
    fn a_body_with_no_parts_takes_a_shell_from_its_setup() {
        let s = shell(&[], 1.84, 0.68, 1.0);
        assert!((s.size - 1.84).abs() < 1e-3);
        assert!(!s.mounts.is_empty() && s.mounts.iter().all(|m| m.part.is_none()));
        let plates = plates(&s, |_| Some(Affine3A::IDENTITY));
        assert_eq!(plates.len(), s.mounts.len());
        assert!((shell(&[], 0.0, 0.0, 1.0).size - HUMAN).abs() < 1e-3);
    }

    #[test]
    fn a_buff_flies_together_in_a_second_and_a_half() {
        for parts in [man(1.0), man(0.65), man(1.8), beast()] {
            let s = shell(&parts, 0.0, 0.0, 1.0);
            let plates = at_cast(&s, &parts);
            // Nothing yet at the start, then plates on their way, far out.
            assert!(assemble(&plates, s.size, 7, 0.0).len() < plates.len() / 4);
            assert!(!assemble(&plates, s.size, 7, 0.3).is_empty());
            let near = |q: &Piece, p: &Plate| q.at.distance(p.at) < 0.01 * s.size;
            // Every plate is in its place, whole and flat, by the end.
            let done = assemble(&plates, s.size, 7, SECONDS);
            assert_eq!(done.len(), plates.len());
            for (q, p) in done.iter().zip(&plates) {
                assert!(near(q, p), "{q:?} {p:?}");
                assert!((q.normal - p.normal).length() < 1e-3);
                assert!((q.across.length() - p.half.x).abs() < 1e-3);
                assert!(q.shows > 0.99);
            }
            // Before it lands, a plate is away from its place.
            let mid = assemble(&plates, s.size, 7, 0.5);
            assert!(mid.iter().zip(&plates).any(|(q, p)| !near(q, p)));
            // Then it fades, and is gone.
            let fading = assemble(&plates, s.size, 7, SECONDS + HOLD + FADE * 0.5);
            assert!(fading.iter().all(|q| q.shows < 0.9 && q.shows > 0.1));
            assert!(assemble(&plates, s.size, 7, Kind::Buff.seconds()).is_empty());
        }
        // The feet's plates leave first, and every plate has landed by the time the suit is whole.
        assert!(flight(0.0, 7, 0).0 < flight(1.0, 7, 0).0);
        for k in 0..256 {
            #[allow(clippy::cast_precision_loss)]
            let along = (k % 11) as f32 / 10.0;
            assert!(flight(along, 99, k).1 <= SECONDS + 1e-4);
        }
    }

    #[test]
    fn a_landing_plate_flashes() {
        let parts = man(1.0);
        let s = shell(&parts, 0.0, 0.0, 1.0);
        let plates = at_cast(&s, &parts);
        let (_, lands) = flight(plates[0].along, 3, 0);
        let at = |t| assemble(&plates, s.size, 3, t)[0].flash;
        assert!(at(lands) > 0.95);
        assert!(at(lands + 0.3) < 0.2);
    }

    #[test]
    fn a_debuff_starts_whole_and_bursts_into_shrapnel() {
        for parts in [man(1.0), man(0.65), man(1.8), beast()] {
            let s = shell(&parts, 0.0, 0.0, 1.0);
            let plates = at_cast(&s, &parts);
            let whole = shatter(&plates, s.size, 5, 0.2);
            assert_eq!(whole.len(), plates.len());
            for (q, p) in whole.iter().zip(&plates) {
                assert_eq!(q.at, p.at);
                assert_eq!(q.shape, 0);
                assert!(q.shows > 0.99);
            }
            // Burst: each plate in two halves, flying out from where it stood.
            let shards = shatter(&plates, s.size, 5, BURST + 0.4);
            assert_eq!(shards.len(), plates.len() * 2);
            for (q, p) in shards.iter().zip(plates.iter().flat_map(|p| [p, p])) {
                assert!(q.shape == 1 || q.shape == 2);
                let out = (q.at - p.at).dot(p.normal);
                assert!(out > 0.2 * (s.size / HUMAN).sqrt(), "{out}");
            }
            // Gone by the end.
            let late = shatter(&plates, s.size, 5, BROKEN - 0.01);
            assert!(late.iter().all(|q| q.shows < 0.05));
            assert!(shatter(&plates, s.size, 5, BROKEN).is_empty());
        }
    }

    #[test]
    fn the_casts_are_told_by_their_retail_emitters() {
        let mut grow = ParticleEmitterInfo {
            particle_type: ParticleType::ParabolicGvgagr,
            start_scale: 0.1,
            final_scale: 1.5,
            ..ParticleEmitterInfo::default()
        };
        for shield in &SHIELDS {
            for k in 0..4 {
                let buff = sign(shield.panels + k, &grow).unwrap();
                assert_eq!(buff.kind, Kind::Buff);
                assert_eq!(
                    (buff.card, buff.colour, buff.scripts),
                    (shield.star, shield.colour, shield.up)
                );
                assert!(dressing(shield.panels + k) && dressing(shield.star));
            }
        }
        grow.start_scale = 1.5;
        grow.final_scale = 0.1;
        let fire = sign(SHIELDS[1].panels + 2, &grow).unwrap();
        assert_eq!((fire.kind, fire.scripts), (Kind::Debuff, SHIELDS[1].down));
        // Every colour its own, each a shade of its own hue.
        for (a, b) in SHIELDS.iter().zip(SHIELDS.iter().skip(1)) {
            assert!(a.colour.distance(b.colour) > 0.2 && a.panels != b.panels);
        }
        // Bludgeoning shares Armor's look: its steel is whiter, Armor's darker; no other colour
        // has a second shade.
        let grey = &SHIELDS[0];
        assert!(grey.bludgeoning.min_element() > grey.colour.max_element());
        assert!(SHIELDS[1..].iter().all(|s| s.bludgeoning == s.colour));
        // The panels as anything but a cast's, and Impenetrability's white swarm, are not.
        let swarm = ParticleEmitterInfo {
            particle_type: ParticleType::Swarm,
            total_particles: 30,
            ..ParticleEmitterInfo::default()
        };
        assert!(sign(0x0100_10F9, &swarm).is_none());
        grow.particle_type = ParticleType::Explode;
        assert!(sign(SHIELDS[0].panels, &grow).is_none());
        assert!(!dressing(0x0100_10F9));
    }

    #[test]
    fn the_higher_the_level_the_more_solid_the_armour() {
        // The scarab scales a server sends for levels I to VI (VII and VIII send VI's).
        let levels = [0.05, 0.2, 0.4, 0.5, 0.6, 1.0];
        let solid: Vec<f32> = levels.iter().map(|&i| opacity(Some(i))).collect();
        assert!(solid.windows(2).all(|w| w[0] < w[1]), "{solid:?}");
        assert!(
            solid[0] <= 0.3 && (solid[5] - 1.0).abs() < 1e-6,
            "{solid:?}"
        );
        // Between two levels it takes the next; past the last, and unknown, the most solid.
        assert!((opacity(Some(0.3)) - opacity(Some(0.4))).abs() < 1e-6);
        assert!((opacity(Some(2.0)) - 1.0).abs() < 1e-6);
        assert!((opacity(None) - 1.0).abs() < 1e-6);
    }
}
