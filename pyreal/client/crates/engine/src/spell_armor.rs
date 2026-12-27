//! Life Magic's armour and protection spells with the enhanced looks: Armor or an element's
//! Protection gathers triangular plates in its retail colour that fly in and fall into place as a
//! faceted shell close round the body's own shape over [`SECONDS`] ([`assemble`]), its corners
//! riding the body's parts so it bends as they move ([`shell`], [`plates`]); Imperil or a
//! Vulnerability shows that shell whole, then bursts it into shards of magic shrapnel, none too big,
//! that fly free of its parts ([`shatter`]). The higher
//! the spell's level, the more solid its armour ([`opacity`]). Retail's own pictures for the cast
//! are left out while it is drawn ([`dressing`]).
//!
//! A cast is told by its retail emitters ([`sign`]): each Shield Up or Down script grows or shrinks
//! retail's four shield panels of its colour round the body ([`SHIELDS`]): grey for Armor, Imperil
//! and Bludgeoning, red for Fire, orange for Piercing, yellow for Blade, green for Acid, blue for
//! Cold and purple for Lightning. Item Magic's armour spells (Impenetrability, Brittlemail, the
//! banes and lures) glow with their signs instead ([`crate::spell_sigil`]).

use glam::{Affine3A, Quat, Vec2, Vec3};
use pyreal_animation::data::{ParticleEmitterInfo, ParticleType};
use pyreal_primitives::num::{self, math};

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

/// Every shield colour: grey (Armor and Imperil a charcoal, Bludgeoning a light grey), red (Fire),
/// orange (Piercing), yellow (Blade), green (Acid), blue (Cold) and purple (Lightning). They are
/// retail's panels' hues in a deep shade, on the steps a spark's packed colour keeps.
pub const SHIELDS: [Shield; 7] = [
    Shield {
        panels: 0x0100_1666,
        star: 0x0100_1098,
        colour: Vec3::new(0.133, 0.133, 0.133),
        bludgeoning: Vec3::new(0.612, 0.612, 0.612),
        up: [0x3300_068F, 0x3300_0693],
        down: [0x3300_0687, 0x3300_0698],
    },
    Shield {
        panels: 0x0100_1672,
        star: 0x0100_1097,
        colour: Vec3::new(0.612, 0.055, 0.029),
        bludgeoning: Vec3::new(0.612, 0.055, 0.029),
        up: [0x3300_069E, 0x3300_068B],
        down: [0x3300_068C, 0x3300_067E],
    },
    Shield {
        panels: 0x0100_166A,
        star: 0x0100_108C,
        colour: Vec3::new(0.612, 0.325, 0.029),
        bludgeoning: Vec3::new(0.612, 0.325, 0.029),
        up: [0x3300_0691, 0x3300_067F],
        down: [0x3300_0699, 0x3300_0697],
    },
    Shield {
        panels: 0x0100_167A,
        star: 0x0100_108A,
        colour: Vec3::new(0.612, 0.612, 0.055),
        bludgeoning: Vec3::new(0.612, 0.612, 0.055),
        up: [0x3300_069A, 0x3300_0684],
        down: [0x3300_069C, 0x3300_069D],
    },
    Shield {
        panels: 0x0100_1662,
        star: 0x0100_108B,
        colour: Vec3::new(0.251, 0.505, 0.029),
        bludgeoning: Vec3::new(0.251, 0.505, 0.029),
        up: [0x3300_0686, 0x3300_0688],
        down: [0x3300_0692, 0x3300_068A],
    },
    Shield {
        panels: 0x0100_1652,
        star: 0x0100_108E,
        colour: Vec3::new(0.029, 0.187, 0.612),
        bludgeoning: Vec3::new(0.029, 0.187, 0.612),
        up: [0x3300_0676, 0x3300_067C],
        down: [0x3300_0680, 0x3300_067D],
    },
    Shield {
        panels: 0x0100_166E,
        star: 0x0100_1093,
        colour: Vec3::new(0.41, 0.029, 0.612),
        bludgeoning: Vec3::new(0.41, 0.029, 0.612),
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

/// The last plate leaves this long after the first, from the feet up; a plate's own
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

/// How far the plates stand off the body, over its size, and at least how far, metres; how far
/// round a joint the parts' shapes melt together, over its size; how much of each part box's
/// thinnest half its corners are rounded by.
const GAP: f32 = 0.035;
const GAP_LEAST: f32 = 0.03;
const MELT: f32 = 0.06;
const ROUND: f32 = 0.8;
/// How many places round and along the body its wrap is measured at; the most steps a ray takes
/// in to the body.
const ROUND_STEPS: usize = 48;
const ALONG_STEPS: usize = 96;
const MARCH: u32 = 64;
/// How many times its wrap is smoothed.
const SMOOTHING: u32 = 4;
/// How long a plate's sides are meant to be, over the body's size, and the most plates a suit has.
const PLATE: f32 = 0.126;
pub const MOST_PLATES: usize = 240;
/// A plate's share of its place (the gap between plates).
const FILL: f32 = 0.84;
/// The longest a thrown shard's sides are, metres, and the most triangles a burst suit breaks into
/// (two shards each): past it they are all let be longer.
const SHARD: f32 = 0.32;
const MOST_BROKEN: usize = 720;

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

/// A triangular plate: its corners in its suit's [`Shell::corners`], its base's two then its
/// point, whether its point is up the body, and how far up the body it was at the cast (0 at the
/// feet, 1 at the top).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Facet {
    pub corners: [u32; 3],
    pub up: bool,
    pub along: f32,
}

/// A plate's corner: the part it rides on (`None` the body itself) and its place in that part's
/// frame. Plates side by side share corners, so the suit bends with the body and never parts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corner {
    pub part: Option<usize>,
    pub at: Vec3,
}

/// A body's suit: its plates, their corners, and the body's largest extent and middle at the
/// cast.
#[derive(Debug, Clone, PartialEq)]
pub struct Shell {
    pub facets: Vec<Facet>,
    pub corners: Vec<Corner>,
    pub size: f32,
    pub middle: Vec3,
}

/// Suits already fitted, by where the body's parts stood (to [`FITTED_GRAIN`]), so a body cast on
/// again in the same pose takes its suit at once; at most [`FITTED_MOST`] kept.
#[derive(Debug, Default)]
pub struct Fitted {
    // ORDER-OK: looked up by pose, never iterated.
    shells: std::collections::HashMap<Vec<i32>, Shell>,
}

const FITTED_GRAIN: f32 = 0.02;
const FITTED_MOST: usize = 64;

impl Fitted {
    /// [`shell`], from those already fitted where it can be.
    pub fn shell(&mut self, parts: &[PartBox], height: f32, radius: f32, scale: f32) -> Shell {
        // In grains, four corners of each part's box: a corner rides its part, so a suit fitted in
        // another pose of the same size would be bent from the start.
        let grains = |v: f32| num::to_i32((v / FITTED_GRAIN).round());
        let mut key = [height, radius, scale].map(grains).to_vec();
        for b in parts {
            key.push(i32::try_from(b.part).unwrap_or(i32::MAX));
            for c in [0, 1, 2, 4] {
                let p = b.place.transform_point3(corner(b, c));
                key.extend(p.to_array().map(grains));
            }
        }
        if let Some(s) = self.shells.get(&key) {
            return s.clone();
        }
        let s = shell(parts, height, radius, scale);
        if self.shells.len() >= FITTED_MOST {
            self.shells.clear();
        }
        self.shells.insert(key, s.clone());
        s
    }
}

/// The suit for a body of `parts`: triangular plates laid close round the body's own shape, edge to
/// edge, none under its feet, each corner riding on the part it lies on. A body with no parts read
/// is a box from its setup's `height` and `radius` at `scale`.
#[must_use]
pub fn shell(parts: &[PartBox], height: f32, radius: f32, scale: f32) -> Shell {
    let wrap = Wrap::round(parts, height, radius, scale);
    // A long body takes bigger plates, so no suit draws more than [`MOST_PLATES`].
    let first = wrap.lay(PLATE);
    #[allow(clippy::cast_precision_loss)]
    let over = first.facets.len() as f32 / MOST_PLATES as f32;
    if over <= 1.0 {
        return first;
    }
    let mut plate = PLATE * over.sqrt();
    loop {
        let s = wrap.lay(plate);
        if s.facets.len() <= MOST_PLATES {
            return s;
        }
        plate *= 1.1;
    }
}

/// A part as the suit is fitted to it: its box in its own frame, its corners rounded, and the
/// sphere round it in the body's frame.
#[derive(Clone, Copy)]
struct Blob {
    part: Option<usize>,
    to_part: Affine3A,
    middle: Vec3,
    half: Vec3,
    round: f32,
    centre: Vec3,
    reach: f32,
}

impl Blob {
    fn of(b: &PartBox) -> Self {
        let middle = (b.lo + b.hi) * 0.5;
        let half = ((b.hi - b.lo) * 0.5).max(Vec3::splat(1e-3));
        Self {
            part: (b.part != usize::MAX).then_some(b.part),
            to_part: b.place.inverse(),
            middle,
            half,
            round: ROUND * half.min_element(),
            centre: b.place.transform_point3(middle),
            reach: half.length(),
        }
    }

    /// How far body-frame point `p` is outside it (less than nothing inside).
    fn distance(&self, p: Vec3) -> f32 {
        let q = (self.to_part.transform_point3(p) - self.middle).abs() - (self.half - self.round);
        q.max(Vec3::ZERO).length() + q.max_element().min(0.0) - self.round
    }
}

/// How far `p` is outside the parts, melted together over `melt` where they meet.
fn outside(blobs: &[Blob], p: Vec3, melt: f32) -> f32 {
    let mut d = f32::MAX;
    for b in blobs {
        // Never nearer than the sphere round it: one that far off changes nothing.
        if d < f32::MAX && (p - b.centre).length() - b.reach > d + melt {
            continue;
        }
        let e = b.distance(p);
        d = if d == f32::MAX {
            e
        } else {
            let h = (melt - (d - e).abs()).max(0.0) / melt;
            d.min(e) - h * h * melt * 0.25
        };
    }
    d
}

/// The body's wrap: the parts' shape a gap out, as rays from an upright line through its middle
/// meet it, first sideways up the line from its feet, then over the top from the line's top.
/// `points` holds where each ray of [`ALONG_STEPS`] + 1 rows of [`ROUND_STEPS`] meets it, and
/// `run` how far up the wrap each row is on the mean of its outlines.
struct Wrap {
    blobs: Vec<Blob>,
    foot: Vec3,
    side: f32,
    end: f32,
    points: Vec<Vec3>,
    run: Vec<f32>,
    lo: Vec3,
    tall: f32,
    size: f32,
}

impl Wrap {
    fn round(parts: &[PartBox], height: f32, radius: f32, scale: f32) -> Self {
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
        let gap = (GAP * size).max(GAP_LEAST);
        let melt = MELT * size;
        let blobs: Vec<Blob> = parts.iter().map(Blob::of).collect();
        let middle = (lo + hi) * 0.5;
        let foot = Vec3::new(middle.x, middle.y, lo.z);
        let end = (0.5 * (hi.x - lo.x).max(hi.y - lo.y)).clamp(0.05, 0.5 * tall);
        let side = (tall - end).max(0.0);
        let far = (hi - lo).length() + 2.0 * gap;
        let mut wrap = Self {
            blobs,
            foot,
            side,
            end,
            points: Vec::with_capacity((ALONG_STEPS + 1) * ROUND_STEPS),
            run: Vec::with_capacity(ALONG_STEPS + 1),
            lo,
            tall,
            size,
        };
        let length = side + end * std::f32::consts::FRAC_PI_2;
        for j in 0..=ALONG_STEPS {
            #[allow(clippy::cast_precision_loss)]
            let u = length * j as f32 / ALONG_STEPS as f32;
            let reach: Vec<Option<f32>> = (0..ROUND_STEPS)
                .map(|i| {
                    let (o, d) = wrap.ray(u, theta(i));
                    // In from far out to where the wrap is first met.
                    let mut t = far;
                    for _ in 0..MARCH {
                        let f = outside(&wrap.blobs, o + d * t, melt) - gap;
                        if f < 1e-3 * size {
                            return Some(t.max(0.0));
                        }
                        t -= f.max(1e-3 * size);
                        if t < 0.0 {
                            return None;
                        }
                    }
                    None
                })
                .collect();
            // Each row's outline seen from above taken round its outside, over the gaps between
            // legs and between an arm and the body: a ray then meets that outline.
            let flat = wrap.ray(u, 0.0).1.truncate().length();
            let reach: Vec<Option<f32>> = if flat > 0.25 {
                let seen: Vec<Vec2> = (0..ROUND_STEPS)
                    .filter_map(|i| {
                        let (_, d) = wrap.ray(u, theta(i));
                        Some((d * reach[i]?).truncate())
                    })
                    .collect();
                let hull = hull(seen);
                (0..ROUND_STEPS)
                    .map(|i| {
                        let way = Vec2::new(math::cosf(theta(i)), math::sinf(theta(i)));
                        let r = out_to(&hull, way).or(reach[i].map(|t| t * flat))?;
                        Some(r.max(reach[i].map_or(0.0, |t| t * flat)) / flat)
                    })
                    .collect()
            } else {
                reach
            };
            // A ray that meets nothing (between two legs) is bridged straight across from the
            // rays either side that do.
            let met: Vec<usize> = (0..ROUND_STEPS).filter(|&i| reach[i].is_some()).collect();
            let hit = |i: usize| {
                let (o, d) = wrap.ray(u, theta(i));
                o + d * reach[i].unwrap_or(0.0)
            };
            let row: Vec<Vec3> = (0..ROUND_STEPS)
                .map(|i| {
                    if reach[i].is_some() || met.is_empty() {
                        return hit(i);
                    }
                    let after = met
                        .iter()
                        .find(|&&m| m > i)
                        .or(met.first())
                        .copied()
                        .unwrap_or(i);
                    let before = met
                        .iter()
                        .rev()
                        .find(|&&m| m < i)
                        .or(met.last())
                        .copied()
                        .unwrap_or(i);
                    let span = |a: usize, b: usize| (b + ROUND_STEPS - a) % ROUND_STEPS;
                    let (a, b) = (span(before, i), span(i, after));
                    #[allow(clippy::cast_precision_loss)]
                    let w = a as f32 / (a + b).max(1) as f32;
                    hit(before).lerp(hit(after), w)
                })
                .collect();
            wrap.points.extend(row);
            let up = if j == 0 {
                0.0
            } else {
                let (a, b) = (
                    &wrap.points[(j - 1) * ROUND_STEPS..j * ROUND_STEPS],
                    &wrap.points[j * ROUND_STEPS..],
                );
                #[allow(clippy::cast_precision_loss)]
                let mean =
                    a.iter().zip(b).map(|(p, q)| p.distance(*q)).sum::<f32>() / ROUND_STEPS as f32;
                wrap.run[j - 1] + mean
            };
            wrap.run.push(up);
        }
        wrap.smooth(gap, melt);
        wrap
    }

    /// Its bumps from ray to ray smoothed out [`SMOOTHING`] times, never into the body, and how
    /// far up each row is measured again.
    fn smooth(&mut self, gap: f32, melt: f32) {
        let n = ROUND_STEPS;
        for _ in 0..SMOOTHING {
            let was = self.points.clone();
            // Its ground row round its feet alone; its top, where the rays meet, as it is.
            for j in 0..ALONG_STEPS {
                for i in 0..n {
                    let at = |j: usize, i: usize| was[j * n + i];
                    let round = at(j, (i + 1) % n) + at(j, (i + n - 1) % n);
                    let mean = if j == 0 {
                        round * 0.5
                    } else {
                        (round + at(j - 1, i) + at(j + 1, i)) * 0.25
                    };
                    let p = at(j, i).lerp(mean, 0.5);
                    if outside(&self.blobs, p, melt) > 0.5 * gap {
                        self.points[j * n + i] = p;
                    }
                }
            }
        }
        for j in 1..=ALONG_STEPS {
            let (a, b) = (
                &self.points[(j - 1) * n..j * n],
                &self.points[j * n..(j + 1) * n],
            );
            #[allow(clippy::cast_precision_loss)]
            let mean = a.iter().zip(b).map(|(p, q)| p.distance(*q)).sum::<f32>() / n as f32;
            self.run[j] = self.run[j - 1] + mean;
        }
    }

    /// The ray `u` along the line and `th` round: where it starts and its way.
    fn ray(&self, u: f32, th: f32) -> (Vec3, Vec3) {
        let flat = Vec3::new(math::cosf(th), math::sinf(th), 0.0);
        if u <= self.side {
            return (self.foot + Vec3::Z * u, flat);
        }
        let a = ((u - self.side) / self.end).min(std::f32::consts::FRAC_PI_2);
        (
            self.foot + Vec3::Z * self.side,
            flat * math::cosf(a) + Vec3::Z * math::sinf(a),
        )
    }

    /// How far up the wrap its top is.
    fn length(&self) -> f32 {
        self.run[ALONG_STEPS]
    }

    /// Where on it `s` up and `th` round is.
    fn spot(&self, s: f32, th: f32) -> Vec3 {
        let s = s.clamp(0.0, self.length());
        let j = self.run.partition_point(|&r| r <= s).clamp(1, ALONG_STEPS);
        let f = (s - self.run[j - 1]) / (self.run[j] - self.run[j - 1]).max(1e-9);
        #[allow(clippy::cast_precision_loss)]
        let x = th.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * ROUND_STEPS as f32;
        let i0 = num::floor_to_i32(x).rem_euclid(num::to_i32(ROUND_STEPS as f32));
        #[allow(clippy::cast_sign_loss)] // rem_euclid
        let i0 = i0 as usize;
        let i1 = (i0 + 1) % ROUND_STEPS;
        #[allow(clippy::cast_precision_loss)]
        let g = x - x.floor();
        let at = |j: usize, i: usize| self.points[j * ROUND_STEPS + i];
        let row = |j: usize| at(j, i0).lerp(at(j, i1), g);
        row(j - 1).lerp(row(j), f)
    }

    /// The angles round its outline `s` up that part that outline into `n` equal steps, shifted
    /// by `shift` of a step, and the outline's whole length.
    fn even_round(&self, s: f32, n: u32, shift: f32) -> (Vec<f32>, f32) {
        let mut run = Vec::with_capacity(ROUND_STEPS + 1);
        run.push(0.0);
        for k in 1..=ROUND_STEPS {
            let (a, b) = (self.spot(s, theta(k - 1)), self.spot(s, theta(k)));
            run.push(run[k - 1] + a.distance(b));
        }
        let total = run[ROUND_STEPS];
        #[allow(clippy::cast_precision_loss)]
        let angles = (0..n)
            .map(|j| {
                let want = ((j as f32 + shift) / n as f32).rem_euclid(1.0) * total;
                let k = run.partition_point(|&r| r <= want).clamp(1, ROUND_STEPS);
                let f = (want - run[k - 1]) / (run[k] - run[k - 1]).max(1e-9);
                (k as f32 - 1.0 + f) / ROUND_STEPS as f32 * std::f32::consts::TAU
            })
            .collect();
        (angles, total)
    }

    /// Its triangles: bands up it from the ground, each a ring of triangles about `plate` of the
    /// body's size along each side, points up and down in turn, their corners on the rings at the
    /// band's foot and top, so they cover it whole whatever its shape.
    fn lay(&self, plate: f32) -> Shell {
        let (lo, tall, size) = (self.lo, self.tall, self.size);
        let wide = plate * size;
        let length = self.length();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a few bands
        let bands = ((length / (wide * 0.866_025_4)).round() as u32).max(1);
        // Each ring's corners, evenly round it, every other ring half a side round, and where
        // round it each is (a share of its turn).
        #[allow(clippy::cast_precision_loss)]
        let rings: Vec<(Vec<Vec3>, Vec<f32>)> = (0..=bands)
            .map(|k| {
                let s = length * k as f32 / bands as f32;
                let (_, round) = self.even_round(s, 1, 0.0);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a few
                let n = if k == bands {
                    1
                } else {
                    ((round / wide).round() as u32).max(3)
                };
                let shift = 0.5 * (k % 2) as f32;
                let (angles, _) = self.even_round(s, n, shift);
                let at = angles.iter().map(|&th| self.spot(s, th)).collect();
                let share = (0..n).map(|j| (j as f32 + shift) / n as f32).collect();
                (at, share)
            })
            .collect();
        let mut laid = Vec::new();
        // Each ring's first corner among them all.
        let firsts: Vec<usize> = rings
            .iter()
            .scan(0, |n, (r, _)| {
                let at = *n;
                *n += r.len();
                Some(at)
            })
            .collect();
        for k in 0..bands as usize {
            let ((a, fa), (b, fb)) = (&rings[k], &rings[k + 1]);
            #[allow(clippy::cast_possible_truncation)] // a few hundred corners
            let (ia, ib) = (
                |i: usize| (firsts[k] + i % a.len()) as u32,
                |j: usize| (firsts[k + 1] + j % b.len()) as u32,
            );
            let (na, nb) = (a.len(), b.len());
            // The top ring's corner nearest the foot's first, then each step to whichever
            // ring's next corner comes first round.
            let start = (0..nb)
                .min_by(|&x, &y| {
                    let d = |j: usize| (fb[j] - fa[0] + 0.5).rem_euclid(1.0) - 0.5;
                    d(x).abs().total_cmp(&d(y).abs())
                })
                .unwrap_or(0);
            let first = fa[0] + ((fb[start] - fa[0] + 0.5).rem_euclid(1.0) - 0.5);
            #[allow(clippy::cast_precision_loss)]
            let (at_a, at_b) = (
                |i: usize| fa[0] + i as f32 / na as f32,
                |j: usize| first + j as f32 / nb as f32,
            );
            let (mut i, mut j) = (0, 0);
            while i < na || j < nb {
                let up = j == nb || (i < na && at_a(i + 1) <= at_b(j + 1));
                let c = if up {
                    i += 1;
                    [ia(i - 1), ia(i), ib(start + j)]
                } else {
                    j += 1;
                    [ib(start + j - 1), ib(start + j), ia(i)]
                };
                let corner = |n: u32| {
                    let n = n as usize;
                    let k = firsts.partition_point(|&f| f <= n) - 1;
                    rings[k].0[n - firsts[k]]
                };
                let [p, q, r] = c.map(corner);
                // None with no area (two corners at the top in one).
                if triangle(p, q, r, up, 0.0).is_some() {
                    laid.push(Facet {
                        corners: c,
                        up,
                        along: (((p + q + r).z / 3.0 - lo.z) / tall).clamp(0.0, 1.0),
                    });
                }
            }
        }
        let corners = rings.iter().flat_map(|(r, _)| r.iter().copied()).collect();
        Shell {
            facets: laid,
            corners: self.ridden(corners),
            size,
            middle: Vec3::new(self.foot.x, self.foot.y, lo.z + 0.5 * tall),
        }
    }

    /// Each corner on the part nearest it, in that part's frame.
    fn ridden(&self, corners: Vec<Vec3>) -> Vec<Corner> {
        corners
            .into_iter()
            .map(|at| match self.nearest(at) {
                Some(&Blob {
                    part: Some(k),
                    to_part,
                    ..
                }) => Corner {
                    part: Some(k),
                    at: to_part.transform_point3(at),
                },
                _ => Corner { part: None, at },
            })
            .collect()
    }

    /// The part nearest body-frame point `p`, which a plate there rides on.
    fn nearest(&self, p: Vec3) -> Option<&Blob> {
        self.blobs
            .iter()
            .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
    }
}

/// The plate for triangle `p`, `q` (its base, on one ring) and `r` (its point, on the next ring
/// up if `up`, else down), `along` the body, drawn [`FILL`] of its size about its middle; none if
/// it has no area.
fn triangle(p: Vec3, q: Vec3, r: Vec3, up: bool, along: f32) -> Option<Plate> {
    let middle = (p + q + r) / 3.0;
    let [p, q, r] = [p, q, r].map(|c| middle + (c - middle) * FILL);
    flat(p, q, r, up, along)
}

/// The plate that is triangle `p`, `q`, `r` whole, as [`triangle`].
fn flat(p: Vec3, q: Vec3, r: Vec3, up: bool, along: f32) -> Option<Plate> {
    let base = (p + q) * 0.5;
    let rise = (r - base) * 0.5;
    let side = q - p;
    // Out: across its base and up to its point, turned out for one pointing down.
    let normal = side.cross(r - base).try_normalize()? * if up { 1.0 } else { -1.0 };
    let way =
        (rise - side.normalize_or_zero() * side.normalize_or_zero().dot(rise)).try_normalize()?;
    let across = normal.cross(way);
    let half = Vec2::new(0.5 * side.length(), rise.dot(way));
    if half.min_element() < 1e-5 {
        return None;
    }
    Some(Plate {
        at: base + rise,
        normal,
        up: way,
        half,
        along,
        lean: rise.dot(across) / half.x,
    })
}

/// The convex outline round `points`, its corners in turn.
fn hull(mut points: Vec<Vec2>) -> Vec<Vec2> {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    points.dedup_by(|a, b| a.distance(*b) < 1e-5);
    if points.len() < 3 {
        return points;
    }
    let turn = |o: Vec2, a: Vec2, b: Vec2| (a - o).perp_dot(b - o);
    let mut out: Vec<Vec2> = Vec::with_capacity(2 * points.len());
    for pass in [false, true] {
        let start = out.len();
        let walk = |p: Vec2, out: &mut Vec<Vec2>| {
            while out.len() >= start + 2 && turn(out[out.len() - 2], out[out.len() - 1], p) <= 0.0 {
                out.pop();
            }
            out.push(p);
        };
        if pass {
            points.iter().rev().for_each(|&p| walk(p, &mut out));
        } else {
            points.iter().for_each(|&p| walk(p, &mut out));
        }
        out.pop();
    }
    out
}

/// How far out from the middle along `way` (unit) the outline `hull` lies, at its farthest.
fn out_to(hull: &[Vec2], way: Vec2) -> Option<f32> {
    let n = hull.len();
    if n < 2 {
        return hull.first().map(|p| p.dot(way)).filter(|&r| r > 0.0);
    }
    (0..n)
        .filter_map(|k| {
            let (a, b) = (hull[k], hull[(k + 1) % n]);
            let e = b - a;
            let den = way.perp_dot(e);
            if den.abs() < 1e-9 {
                return None;
            }
            // Where the ray from the middle crosses edge a..b.
            let t = a.perp_dot(e) / den;
            let w = a.perp_dot(way) / den;
            (t > 0.0 && (-1e-5..=1.0 + 1e-5).contains(&w)).then_some(t)
        })
        .reduce(f32::max)
}

/// The angle of ray `i` of [`ROUND_STEPS`] round the line.
fn theta(i: usize) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let t = i as f32 / ROUND_STEPS as f32 * std::f32::consts::TAU;
    t
}

/// Corner `c` (0 to 7) of part `b`'s box in its own frame.
fn corner(b: &PartBox, c: u32) -> Vec3 {
    Vec3::new(
        if c & 1 == 0 { b.lo.x } else { b.hi.x },
        if c & 2 == 0 { b.lo.y } else { b.hi.y },
        if c & 4 == 0 { b.lo.z } else { b.hi.z },
    )
}

/// A plate where its corners stand now, in the body's frame: its middle, its way out (unit), its
/// way up (unit, toward its point), its half width and half height, metres, how far up the body it
/// was, and its point's lean, a share of its half width across from over its base's middle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plate {
    pub at: Vec3,
    pub normal: Vec3,
    pub up: Vec3,
    pub half: Vec2,
    pub along: f32,
    pub lean: f32,
}

impl Plate {
    /// Its way across (unit), so that across, out and up turn as x, y and z do.
    #[must_use]
    pub fn across(&self) -> Vec3 {
        self.normal.cross(self.up)
    }

    /// Its half extents across and up as drawn, up leaning to its point.
    #[must_use]
    pub fn sides(&self) -> (Vec3, Vec3) {
        let across = self.across() * self.half.x;
        (across, self.up * self.half.y + across * self.lean)
    }

    /// Its corners: its base's two, then its point.
    #[must_use]
    pub fn corners(&self) -> [Vec3; 3] {
        let (across, up) = self.sides();
        [self.at - up - across, self.at - up + across, self.at + up]
    }
}

/// `plates` broken across their longest sides until none is longer than [`SHARD`], or than it takes
/// to keep to [`MOST_BROKEN`]: a big plate bursts into more shards than a small one.
fn broken(plates: &[Plate]) -> Vec<Plate> {
    let room = MOST_BROKEN.max(plates.len());
    let mut most = SHARD;
    loop {
        let mut out = Vec::with_capacity(room);
        let mut left: Vec<Plate> = plates.iter().rev().copied().collect();
        while let Some(p) = left.pop() {
            if out.len() + left.len() >= room {
                break;
            }
            let c = p.corners();
            // Its longest side, and the corner across from it.
            let k = (0..3)
                .max_by(|&a, &b| {
                    let side = |k: usize| c[k].distance_squared(c[(k + 1) % 3]);
                    side(a).total_cmp(&side(b))
                })
                .unwrap_or(0);
            let (a, b, tip) = (c[k], c[(k + 1) % 3], c[(k + 2) % 3]);
            if a.distance(b) <= most {
                out.push(p);
                continue;
            }
            let half = (a + b) * 0.5;
            for (x, y) in [(half, b), (a, half)] {
                let up = (y - x).cross(tip - x).dot(p.normal) >= 0.0;
                left.extend(flat(x, y, tip, up, p.along));
            }
        }
        if left.is_empty() {
            return out;
        }
        most *= 1.15;
    }
}

/// The suit's plates where their corners' parts stand now: `place` gives each part's place in the
/// body's frame (`None` the body itself); a plate with a corner whose part has none is left out.
#[must_use]
pub fn plates(shell: &Shell, place: impl Fn(Option<usize>) -> Option<Affine3A>) -> Vec<Plate> {
    let corners: Vec<Option<Vec3>> = shell
        .corners
        .iter()
        .map(|c| Some(place(c.part)?.transform_point3(c.at)))
        .collect();
    shell
        .facets
        .iter()
        .filter_map(|f| {
            let [p, q, r] = f
                .corners
                .map(|n| corners.get(n as usize).copied().flatten());
            triangle(p?, q?, r?, f.up, f.along)
        })
        .collect()
}

/// One piece of a suit as drawn: its middle in the body's frame, its half extents across and up
/// (their lengths the piece's half width and half height, up to its point), its way out (unit), its
/// shape (0 whole, 1 and 2 the halves either side of the line from its point to its base's
/// middle), how much of it
/// shows and how bright its edge flashes, each 0 to 1.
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
            across: twist * p.sides().0 * grow,
            up: twist * p.sides().1 * grow,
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
                    across: p.sides().0,
                    up: p.sides().1,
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
            let side = p.across() * away;
            let v = (p.normal * between(OUT, roll(s, 5))
                + Vec3::Z * between(LIFT, roll(s, 6))
                + p.across() * (roll(s, 7) - 0.5) * 2.0 * SIDE
                + side * 0.5)
                * k_speed;
            let at = p.at + v * tau - Vec3::Z * 0.5 * GRAVITY * k_speed * tau * tau;
            let axis = Vec3::new(roll(s, 8) - 0.5, roll(s, 9) - 0.5, roll(s, 10) - 0.5)
                .try_normalize()
                .unwrap_or(Vec3::Z);
            let spin = Quat::from_axis_angle(axis, between(SPIN, roll(s, 11)) * tau);
            let shrink = 1.0 - 0.45 * tau / life;
            out.push(Piece {
                at,
                across: spin * p.sides().0 * shrink,
                up: spin * p.sides().1 * shrink,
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
/// names it), when on the frame's clock, its plates on the body's parts, its own seed, how
/// solid it is drawn ([`opacity`]), and a debuff's plates as they stood when it burst.
#[derive(Debug, Clone, PartialEq)]
pub struct Suit {
    pub sign: Sign,
    pub began: f64,
    pub start: f64,
    pub shell: Shell,
    pub seed: u32,
    pub opacity: f32,
    pub burst: Option<Vec<Plate>>,
}

impl Suit {
    /// Its pieces `t` seconds into its cast, its plates where their parts stand now; a debuff's
    /// thrown shards are off the parts, and fly on from where the burst found them ([`broken`]).
    #[must_use]
    pub fn pieces(&mut self, plates: &[Plate], t: f32) -> Vec<Piece> {
        match self.sign.kind {
            Kind::Buff => assemble(plates, self.shell.size, self.seed, t),
            Kind::Debuff if t < BURST => shatter(plates, self.shell.size, self.seed, t),
            Kind::Debuff => {
                let thrown = self.burst.get_or_insert_with(|| broken(plates));
                shatter(thrown, self.shell.size, self.seed, t)
            }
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

    /// How far `p` is outside `parts` as the suit sees them.
    fn off(parts: &[PartBox], p: Vec3) -> f32 {
        let blobs: Vec<Blob> = parts.iter().map(Blob::of).collect();
        outside(&blobs, p, 1e-3)
    }

    #[test]
    fn the_suit_wraps_close_round_the_body() {
        for parts in [man(1.0), man(0.65), man(1.8), beast()] {
            let s = shell(&parts, 0.0, 0.0, 1.0);
            assert!(s.facets.len() > 20);
            let gap = (GAP * s.size).max(GAP_LEAST);
            // Its corners on the wrap, never under the feet nor in the body.
            for c in &s.corners {
                let k = c.part.and_then(|k| parts.iter().find(|p| p.part == k));
                let at = k.map_or(c.at, |p| p.place.transform_point3(c.at));
                assert!(at.z >= -1e-4, "{at}");
                assert!(off(&parts, at) > 0.25 * gap, "{} {at}", off(&parts, at));
            }
            // Its plates flat between them, facing away from the body.
            let plates = at_cast(&s, &parts);
            let mut near = 0;
            for p in &plates {
                let d = off(&parts, p.at);
                assert!(d > -0.5 * p.half.max_element(), "{d} {p:?}");
                assert!(off(&parts, p.at + p.normal * gap) > d, "{p:?}");
                assert!(p.normal.dot(p.up).abs() < 1e-3);
                near += usize::from(d < 2.5 * gap);
            }
            // Most a gap off the body (the rest bridge the hollows between its parts).
            assert!(near * 10 > plates.len() * 8, "{near} of {}", plates.len());
        }
        // A long body takes bigger plates.
        let mut many = beast();
        for k in 0..40 {
            #[allow(clippy::cast_precision_loss)]
            let x = k as f32 * 0.4;
            many.push(part(
                10 + k,
                [x, 0.0, 1.0],
                [x + 0.3, 0.3, 1.8],
                [x, 0.0, 1.4],
            ));
        }
        assert!(shell(&many, 0.0, 0.0, 1.0).facets.len() <= MOST_PLATES);
        // The plates grow with the body.
        let mean = |k: f32| {
            let parts = man(k);
            let p = at_cast(&shell(&parts, 0.0, 0.0, 1.0), &parts);
            #[allow(clippy::cast_precision_loss)]
            let n = p.len() as f32;
            p.iter().map(|p| p.half.x).sum::<f32>() / n
        };
        assert!(mean(1.8) > 2.0 * mean(0.65));
    }

    #[test]
    fn a_big_creatures_suit_keeps_to_its_own_body() {
        // A Lugian's size and a four-legged beast, a man standing a step from each.
        for (parts, step) in [(man(1.8), 0.5), (man(2.4), 0.6), (beast(), 0.5)] {
            let s = shell(&parts, 0.0, 0.0, 1.0);
            let plates = at_cast(&s, &parts);
            let gap = (GAP * s.size).max(GAP_LEAST);
            let (lo, hi) = parts
                .iter()
                .flat_map(|b| (0..8).map(move |c| b.place.transform_point3(corner(b, c))))
                .fold(
                    (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
                    |(l, m), p| (l.min(p), m.max(p)),
                );
            // Every plate, corners and all, inside the body's own box and its gap.
            let reach = gap + plates.iter().map(|p| p.half.y).fold(0.0, f32::max);
            for p in &plates {
                assert!(
                    p.at.cmpge(lo - reach).all() && p.at.cmple(hi + reach).all(),
                    "{p:?} past {lo} {hi}"
                );
            }
            // And none on the man beside it.
            let mut other = man(1.0);
            let x = hi.x + step + 0.3;
            for b in &mut other {
                b.place = Affine3A::from_translation(Vec3::new(x, 0.0, 0.0)) * b.place;
            }
            for p in &plates {
                assert!(off(&other, p.at) > 0.05, "{p:?} on the man at {x}");
            }
        }
    }

    #[test]
    fn a_body_cast_on_again_takes_its_suit_at_once() {
        let mut fitted = Fitted::default();
        let first = fitted.shell(&man(1.0), 0.0, 0.0, 1.0);
        assert_eq!(first, shell(&man(1.0), 0.0, 0.0, 1.0));
        assert_eq!(fitted.shell(&man(1.0), 0.0, 0.0, 1.0), first);
        assert_eq!(fitted.shells.len(), 1);
        // Another size is fitted anew.
        assert_ne!(fitted.shell(&man(1.8), 0.0, 0.0, 1.0), first);
        assert_eq!(fitted.shells.len(), 2);
    }

    #[test]
    fn a_body_in_another_pose_is_fitted_anew() {
        // One leg ahead, then the other: the same box round the whole body.
        let stride = |ahead: f32| {
            let mut parts = man(1.0);
            for (k, y) in [(0, ahead), (1, -ahead)] {
                parts[k].place = Affine3A::from_translation(Vec3::Y * y) * parts[k].place;
            }
            parts
        };
        let mut fitted = Fitted::default();
        let _ = fitted.shell(&stride(0.3), 0.0, 0.0, 1.0);
        let other = fitted.shell(&stride(-0.3), 0.0, 0.0, 1.0);
        assert_eq!(other, shell(&stride(-0.3), 0.0, 0.0, 1.0));
    }

    #[test]
    fn the_suit_has_the_creatures_shape() {
        // A man's suit is tall and narrow, a beast's long and low.
        let laid = |parts: &[PartBox]| at_cast(&shell(parts, 0.0, 0.0, 1.0), parts);
        let extent = |p: &[Plate]| {
            p.iter().fold(
                (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
                |(l, h), m| (l.min(m.at), h.max(m.at)),
            )
        };
        let (lo, hi) = extent(&laid(&man(1.0)));
        assert!(hi.z - lo.z > 1.5 * (hi.x - lo.x));
        let (lo, hi) = extent(&laid(&beast()));
        assert!(hi.y - lo.y > 1.3 * (hi.z - lo.z));
        // How far up the body each plate is.
        let m = laid(&man(1.0));
        let low = m.iter().min_by(|a, b| a.at.z.total_cmp(&b.at.z)).unwrap();
        let high = m.iter().max_by(|a, b| a.at.z.total_cmp(&b.at.z)).unwrap();
        assert!(low.along < 0.1 && high.along > 0.9, "{low:?} {high:?}");
    }

    #[test]
    fn the_plates_bend_with_the_parts_they_cover() {
        let parts = man(1.0);
        let s = shell(&parts, 0.0, 0.0, 1.0);
        let still = at_cast(&s, &parts);
        assert_eq!(still.len(), s.facets.len());
        assert!(s.corners.iter().all(|c| c.part.is_some()));
        // The right arm swings forward about its shoulder: the plates with a corner on it move,
        // the rest stay, and the suit stays whole.
        let shoulder = Vec3::new(0.24, 0.0, 1.5);
        let swing = Affine3A::from_translation(shoulder)
            * Affine3A::from_rotation_x(1.2)
            * Affine3A::from_translation(-shoulder);
        let swung = plates(&s, |k| {
            let k = k?;
            let p = parts.iter().find(|p| p.part == k)?.place;
            Some(if k == 4 { swing * p } else { p })
        });
        assert_eq!(swung.len(), still.len());
        let on_arm = |f: &Facet| {
            f.corners
                .iter()
                .any(|&c| s.corners[c as usize].part == Some(4))
        };
        assert!(s.facets.iter().any(on_arm));
        for ((f, a), b) in s.facets.iter().zip(&still).zip(&swung) {
            assert_eq!(on_arm(f), a.at.distance(b.at) > 1e-4, "{f:?}");
        }
    }

    #[test]
    fn the_plates_meet_edge_to_edge() {
        for parts in [man(1.0), man(0.65), man(1.8), beast()] {
            let s = shell(&parts, 0.0, 0.0, 1.0);
            // Each side is two plates' (one's along the ground), so the suit has no holes.
            let mut sides: std::collections::BTreeMap<(u32, u32), u32> =
                std::collections::BTreeMap::new();
            for f in &s.facets {
                let [a, b, c] = f.corners;
                assert!(a != b && b != c && a != c, "{f:?}");
                for (x, y) in [(a, b), (b, c), (c, a)] {
                    *sides.entry((x.min(y), x.max(y))).or_default() += 1;
                }
            }
            let place = |n: u32| {
                let c = s.corners[n as usize];
                c.part
                    .and_then(|k| parts.iter().find(|p| p.part == k))
                    .map_or(c.at, |p| p.place.transform_point3(c.at))
            };
            for (&(x, y), &n) in &sides {
                if n == 1 {
                    assert!(place(x).z.max(place(y).z) < 0.02 * s.size, "{x} {y}");
                } else {
                    assert_eq!(n, 2, "{x} {y}");
                }
            }
            // Its plates near the same size: none a sliver.
            let plates = at_cast(&s, &parts);
            #[allow(clippy::cast_precision_loss)]
            let mean = plates.iter().map(|p| p.half.x).sum::<f32>() / plates.len() as f32;
            let thin = plates.iter().filter(|p| p.half.y < 0.2 * mean).count();
            assert!(thin * 20 < plates.len(), "{thin} of {}", plates.len());
        }
    }

    #[test]
    fn a_body_with_no_parts_takes_a_shell_from_its_setup() {
        let s = shell(&[], 1.84, 0.68, 1.0);
        assert!((s.size - 1.84).abs() < 1e-3);
        assert!(!s.facets.is_empty() && s.corners.iter().all(|c| c.part.is_none()));
        let plates = plates(&s, |_| Some(Affine3A::IDENTITY));
        assert_eq!(plates.len(), s.facets.len());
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
    fn a_big_plate_bursts_into_more_shards() {
        let longest = |p: &Plate| {
            let [a, b, c] = p.corners();
            a.distance(b).max(b.distance(c)).max(c.distance(a))
        };
        let area = |v: &[Plate]| v.iter().map(|p| 2.0 * p.half.x * p.half.y).sum::<f32>();
        // A small plate, a large one and a long thin one, as a strike pulls them.
        let small = flat(Vec3::ZERO, Vec3::X * 0.15, Vec3::Z * 0.15, true, 0.5).unwrap();
        let large = flat(
            Vec3::ZERO,
            Vec3::X * 0.9,
            Vec3::new(0.3, 0.1, 1.1),
            true,
            0.5,
        )
        .unwrap();
        let long = flat(Vec3::ZERO, Vec3::X * 0.1, Vec3::Z * 3.0, false, 0.5).unwrap();
        for c in [Vec3::ZERO, Vec3::X * 0.9, Vec3::new(0.3, 0.1, 1.1)] {
            assert!(large.corners().iter().any(|q| q.distance(c) < 1e-5), "{c}");
        }
        assert_eq!(broken(&[small]), vec![small]);
        for p in [large, long] {
            let v = broken(&[p]);
            assert!(v.len() > 8 && v.iter().all(|q| longest(q) <= SHARD + 1e-5));
            // The same plate still: its area, its place up the body and its way out.
            assert!((area(&v) - area(&[p])).abs() < 1e-3 * area(&[p]));
            assert!(v
                .iter()
                .all(|q| q.normal.dot(p.normal) > 0.999 && q.along == p.along));
        }
        // A whole big creature's keep to the most, none left out.
        let parts = man(4.0);
        let plates = at_cast(&shell(&parts, 0.0, 0.0, 1.0), &parts);
        let v = broken(&plates);
        assert!(v.len() > plates.len() && v.len() <= MOST_BROKEN);
        assert!((area(&v) - area(&plates)).abs() < 1e-2 * area(&plates));
        let most = |v: &[Plate]| v.iter().map(longest).fold(0.0, f32::max);
        assert!(most(&v) < 0.8 * most(&plates));
    }

    #[test]
    fn thrown_shards_leave_the_moving_body() {
        let parts = man(1.0);
        let s = shell(&parts, 0.0, 0.0, 1.0);
        let still = at_cast(&s, &parts);
        // Both legs swing out while the shards fly.
        let mut moved = parts.clone();
        for (k, turn) in [(0, 0.9), (1, -0.9)] {
            let hip = Vec3::new(0.0, 0.0, 0.95);
            moved[k].place = Affine3A::from_translation(hip)
                * Affine3A::from_rotation_x(turn)
                * Affine3A::from_translation(-hip)
                * moved[k].place;
        }
        let moved = at_cast(&s, &moved);
        let suit = |kind| Suit {
            sign: Sign {
                kind,
                colour: Vec3::ONE,
                bludgeoning: Vec3::ONE,
                card: 0,
                scripts: [0; 2],
            },
            began: 0.0,
            start: 0.0,
            shell: s.clone(),
            seed: 5,
            opacity: 1.0,
            burst: None,
        };
        let mut u = suit(Kind::Debuff);
        // Whole, it bends with the body; burst, its shards fly as if the body had kept still.
        assert_eq!(u.pieces(&moved, 0.2), shatter(&moved, s.size, 5, 0.2));
        let thrown = broken(&still);
        assert_eq!(u.pieces(&still, BURST), shatter(&thrown, s.size, 5, BURST));
        for t in [BURST + 0.1, BURST + 0.6] {
            assert_eq!(u.pieces(&moved, t), shatter(&thrown, s.size, 5, t));
        }
        // A buff bends with the body to its end.
        let mut u = suit(Kind::Buff);
        let _ = u.pieces(&still, SECONDS);
        let held = SECONDS + 0.1;
        assert_eq!(u.pieces(&moved, held), assemble(&moved, s.size, 5, held));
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
        // Bludgeoning shares Armor's look: its grey is lighter, Armor's darker; no other colour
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
