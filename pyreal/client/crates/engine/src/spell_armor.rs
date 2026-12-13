//! Life Magic's armour and protection spells with the enhanced looks: Armor or an element's
//! Protection gathers hexagonal plates in its retail colour that fly in and fall into place as a
//! honeycomb capsule round the whole body over [`SECONDS`] ([`assemble`]); Imperil or a Vulnerability
//! shows that capsule whole, then bursts it into shards of magic shrapnel ([`shatter`]). The higher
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

/// The pill round a body: how far out from the body's box it reaches, a share of its half widths
/// and a share of the body's size; its flattest round, its shorter half over its longer; a plate's
/// share of its place (the gap between plates).
const MARGIN: f32 = 1.15;
const PAD: f32 = 0.03;
const FLATTEST: f32 = 0.75;
const FILL: f32 = 0.9;
/// How much of its lower end the capsule sinks into the ground, so it bows in under the feet.
const SINK: f32 = 0.3;
/// How much bigger the pill grows, at most, to hold every corner of the body; how many turns a
/// row of plates tries.
const GROW: f32 = 2.0;
const TURNS: u32 = 8;
/// The sizes a plate tries, biggest first, where a whole one would lie over another.
const SIZES: [f32; 6] = [1.0, 0.9, 0.8, 0.7, 0.6, 0.5];
/// The smaller sizes a plate filling a hole may also take.
const SMALLER: [f32; 2] = [0.45, 0.4];
/// How many more places round a row the hole filling tries than the row has plates.
const FINER: u32 = 6;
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

/// A plate on the body: which part it rides on (`None` the body itself, as a pill's do), its
/// middle, its way out (unit) and its way toward the pill's far end (unit) in that frame, its half
/// width and half height, metres, and how far up the body it was at the cast (0 at the feet, 1 at
/// the top).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mount {
    pub part: Option<usize>,
    pub at: Vec3,
    pub normal: Vec3,
    pub up: Vec3,
    pub half: Vec2,
    pub along: f32,
}

/// A body's suit: its plates, and the body's largest extent and middle at the cast.
#[derive(Debug, Clone, PartialEq)]
pub struct Shell {
    pub mounts: Vec<Mount>,
    pub size: f32,
    pub middle: Vec3,
}

/// Suits already fitted, by the size of the body they were fitted to (to [`FITTED_GRAIN`]), so a
/// body cast on again takes its suit at once; at most [`FITTED_MOST`] kept.
#[derive(Debug, Default)]
pub struct Fitted {
    // ORDER-OK: looked up by size, never iterated.
    shells: std::collections::HashMap<[i32; 9], Shell>,
}

const FITTED_GRAIN: f32 = 0.02;
const FITTED_MOST: usize = 64;

impl Fitted {
    /// [`shell`], from those already fitted where it can be.
    pub fn shell(&mut self, parts: &[PartBox], height: f32, radius: f32, scale: f32) -> Shell {
        let (lo, hi) = parts
            .iter()
            .flat_map(|b| (0..8).map(move |c| b.place.transform_point3(corner(b, c))))
            .fold((Vec3::ZERO, Vec3::ZERO), |(l, m), p| (l.min(p), m.max(p)));
        // Sizes in grains.
        let key = [lo.x, lo.y, lo.z, hi.x, hi.y, hi.z, height, radius, scale]
            .map(|v| num::to_i32((v / FITTED_GRAIN).round()));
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

/// The suit for a body of `parts`: a pill round the whole body, its longest way through the pill's
/// ends, laid with a honeycomb of hexagonal plates, none on another, none under its feet. A body
/// with no parts read is a box from its setup's `height` and `radius` at `scale`.
#[must_use]
pub fn shell(parts: &[PartBox], height: f32, radius: f32, scale: f32) -> Shell {
    // A long body takes bigger plates, so no suit draws more than [`MOST_PLATES`].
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
            // Past that, its middle first.
            s.mounts.truncate(MOST_PLATES);
            return s;
        }
        plate *= 1.15;
    }
}

/// The angles round an ellipse of half extents `half` that part its length into `n` equal steps,
/// shifted by `shift` of a step, and its whole length.
fn even_round(half: Vec2, n: u32, shift: f32) -> (Vec<f32>, f32) {
    const STEPS: usize = 96;
    let point = |t: f32| Vec2::new(math::cosf(t) * half.x, math::sinf(t) * half.y);
    let mut run = Vec::with_capacity(STEPS + 1);
    run.push(0.0);
    for k in 1..=STEPS {
        #[allow(clippy::cast_precision_loss)]
        let (t0, t1) = (
            (k - 1) as f32 / STEPS as f32 * std::f32::consts::TAU,
            k as f32 / STEPS as f32 * std::f32::consts::TAU,
        );
        run.push(run[k - 1] + point(t0).distance(point(t1)));
    }
    let total = run[STEPS];
    #[allow(clippy::cast_precision_loss)]
    let angles = (0..n)
        .map(|j| {
            let want = ((j as f32 + shift) / n as f32).rem_euclid(1.0) * total;
            let k = run.partition_point(|&r| r <= want).clamp(1, STEPS);
            let f = (want - run[k - 1]) / (run[k] - run[k - 1]).max(1e-9);
            (k as f32 - 1.0 + f) / STEPS as f32 * std::f32::consts::TAU
        })
        .collect();
    (angles, total)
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
    let corners: Vec<Vec3> = parts
        .iter()
        .flat_map(|b| (0..8).map(move |c| b.place.transform_point3(corner(b, c))))
        .collect();
    let pill = Pill::standing(&corners, lo, hi, size);
    // A honeycomb: hexagons about [`PLATE`] of the body's size across, a point up and down, each
    // row half a plate round from the last and set so their edges meet. Rows from the ground up,
    // so the capsule's sides are whole and its top takes what fits.
    let ground = pill.ground(lo.z);
    let (_, round) = even_round(pill.half, 1, 0.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a few plates
    let n = (round / (plate * size)).round().max(3.0) as u32;
    #[allow(clippy::cast_precision_loss)]
    let wide = round / n as f32;
    let tip = wide / 3f32.sqrt();
    let step = 1.5 * tip;
    let length = pill.length();
    let plate_at = |s: f32, th: f32, f: f32| {
        let (at, normal, up) = pill.point(s, th);
        Mount {
            part: None,
            at,
            normal,
            up,
            half: Vec2::new(0.5 * wide, tip) * FILL * f,
            along: ((at.z - lo.z) / tall).clamp(0.0, 1.0),
        }
    };
    let row_of = |s: f32| {
        let (ring, _, into) = pill.at(s);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a few plates
        let here = ((ring * round / wide).round() as u32).max(1);
        (here, into)
    };
    let mut laid = Laid::new(2.0 * tip * FILL);
    let most = num::floor_to_i32((length - ground) / step);
    for k in 0..=most {
        #[allow(clippy::cast_precision_loss)]
        let s = ground + k as f32 * step;
        let (here, into) = row_of(s);
        // A side row half a plate round from the last; a row of the top turned where it leaves
        // the fewest holes between the rows already laid.
        let turns = if into == 0.0 { 1 } else { TURNS };
        let mut best: Vec<Mount> = Vec::new();
        for turn in 0..turns {
            #[allow(clippy::cast_precision_loss)]
            let shift = 0.5 * k.rem_euclid(2) as f32 + turn as f32 / TURNS as f32;
            let (angles, _) = even_round(pill.half, here, shift);
            let mut row: Vec<Mount> = Vec::new();
            for th in angles {
                // As big as fits, down to the smallest of [`SIZES`].
                let fits = SIZES.iter().find_map(|&f| {
                    let plate = plate_at(s, th, f);
                    (!laid.clashes(&plate) && !row.iter().any(|m| overlap(m, &plate)))
                        .then_some(plate)
                });
                row.extend(fits);
            }
            let cover = |r: &[Mount]| r.iter().map(|m| m.half.x * m.half.y).sum::<f32>();
            if cover(&row) > cover(&best) {
                best = row;
            }
            if best.len() == here as usize && best.iter().all(|m| m.half.y >= tip * FILL * 0.999) {
                break;
            }
        }
        for m in best {
            laid.add(m);
        }
    }
    // Then what holes are left, on the rows and at quarters between them, each filled with the
    // biggest plate that fits.
    for k in 0..=4 * most + 3 {
        #[allow(clippy::cast_precision_loss)]
        let s = (ground + 0.25 * k as f32 * step).min(length);
        let (here, _) = row_of(s);
        let (angles, _) = even_round(pill.half, here * FINER, 0.0);
        for th in angles {
            // Most places are covered already: where the smallest will not fit, none will.
            if laid.clashes(&plate_at(s, th, SMALLER[SMALLER.len() - 1])) {
                continue;
            }
            let fits = SIZES
                .iter()
                .chain(&SMALLER)
                .map(|&f| plate_at(s, th, f))
                .find(|p| !laid.clashes(p));
            if let Some(p) = fits {
                laid.add(p);
            }
        }
    }
    Shell {
        mounts: laid.mounts,
        size,
        middle: (lo + hi) * 0.5,
    }
}

/// The plates laid so far, and which lie in each cell of a grid as wide as two of the biggest
/// plates are tall, so a plate is checked only against those near it.
struct Laid {
    mounts: Vec<Mount>,
    cell: f32,
    cells: std::collections::HashMap<[i32; 3], Vec<usize>>,
}

impl Laid {
    fn new(cell: f32) -> Self {
        Self {
            mounts: Vec::new(),
            cell: cell.max(1e-4),
            cells: std::collections::HashMap::new(),
        }
    }

    fn key(&self, p: Vec3) -> [i32; 3] {
        (p / self.cell).floor().as_ivec3().to_array()
    }

    /// Whether `m` lies over a plate already laid.
    fn clashes(&self, m: &Mount) -> bool {
        let [x, y, z] = self.key(m.at);
        (-1..=1).any(|dx| {
            (-1..=1).any(|dy| {
                (-1..=1).any(|dz| {
                    self.cells
                        .get(&[x + dx, y + dy, z + dz])
                        .is_some_and(|v| v.iter().any(|&j| overlap(&self.mounts[j], m)))
                })
            })
        })
    }

    fn add(&mut self, m: Mount) {
        let k = self.key(m.at);
        self.cells.entry(k).or_default().push(self.mounts.len());
        self.mounts.push(m);
    }
}

/// An upright pill round a body, in the body's frame: its middle, the half widths of its round,
/// how far its straight side runs up and down from the middle and how deep its rounded ends are.
/// A body's is a capsule standing on the ground with part of its lower end under it.
#[derive(Clone, Copy)]
struct Pill {
    middle: Vec3,
    half: Vec2,
    side: f32,
    end: f32,
}

impl Pill {
    /// A capsule round a body standing on the ground at the bottom of its box `lo`..`hi`: its
    /// round the body's footprint, its ends rounded, its lower one [`SINK`] of its depth under the
    /// ground, then grown to hold every one of `corners`.
    fn standing(corners: &[Vec3], lo: Vec3, hi: Vec3, size: f32) -> Self {
        let e = hi - lo;
        let half = Vec2::new(e.x, e.y) * 0.5 * MARGIN + Vec2::splat(PAD * size);
        let half = half.max(Vec2::splat(half.max_element() * FLATTEST));
        let top = e.z + PAD * size;
        let end = half.max_element().min(top / (2.0 - SINK));
        let sink = SINK * end;
        let side = (0.5 * (top + sink) - end).max(0.0);
        let middle = (lo + hi) * 0.5;
        Self {
            middle: Vec3::new(middle.x, middle.y, lo.z - sink + end + side),
            half,
            side,
            end,
        }
        .holding(corners)
    }

    /// How far along its outline from its bottom it comes up through the ground at height `z`.
    fn ground(&self, z: f32) -> f32 {
        let (mut a, mut b) = (0.0, 0.5 * self.length());
        for _ in 0..24 {
            let s = 0.5 * (a + b);
            if self.middle.z + self.at(s).1 < z {
                a = s;
            } else {
                b = s;
            }
        }
        b
    }

    /// Grown about its middle, by no more than [`GROW`], until it holds `points`.
    fn holding(self, points: &[Vec3]) -> Self {
        let grown = |f: f32| Self {
            half: self.half * f,
            side: self.side * f,
            end: self.end * f,
            ..self
        };
        let holds = |p: &Self| points.iter().all(|&q| p.holds(q));
        if holds(&self) {
            return self;
        }
        let (mut small, mut big) = (1.0, GROW);
        for _ in 0..12 {
            let f = 0.5 * (small + big);
            if holds(&grown(f)) {
                big = f;
            } else {
                small = f;
            }
        }
        grown(big)
    }

    /// Whether body-frame point `p` is inside it.
    fn holds(&self, p: Vec3) -> bool {
        let r = p - self.middle;
        let (u, v) = (r.x / self.half.x, r.y / self.half.y);
        let beyond = (r.z.abs() - self.side).max(0.0) / self.end.max(1e-6);
        u * u + v * v + beyond * beyond <= 1.0
    }

    /// Its outline from one end to the other, measured on its mean round.
    fn length(&self) -> f32 {
        let m = 0.5 * (self.half.x + self.half.y);
        2.0 * self.side
            + std::f32::consts::PI
                * 0.5
                * (m + self.end)
                * (1.0
                    + 3.0 * ((m - self.end) / (m + self.end)).powi(2)
                        / (10.0 + (4.0 - 3.0 * ((m - self.end) / (m + self.end)).powi(2)).sqrt()))
    }

    /// `s` along its outline from its bottom: how wide its round is there (1 its sides), how far
    /// up from its middle, and how far into a rounded end (0 on its sides).
    fn at(&self, s: f32) -> (f32, f32, f32) {
        let cap = 0.5 * (self.length() - 2.0 * self.side);
        let (sign, d) = if s < cap {
            (-1.0, cap - s)
        } else if s > cap + 2.0 * self.side {
            (1.0, s - cap - 2.0 * self.side)
        } else {
            return (1.0, s - cap - self.side, 0.0);
        };
        // Round the end, an angle in its quarter outline.
        let a = (d / cap.max(1e-6)).clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
        let into = math::sinf(a) * self.end;
        (math::cosf(a), sign * (self.side + into), sign * into)
    }

    /// Where on it `s` along and `th` round is, its way out and its way up its outline.
    fn point(&self, s: f32, th: f32) -> (Vec3, Vec3, Vec3) {
        let (a, u, v) = (Vec3::Z, Vec3::X, Vec3::Y);
        let spot = |s: f32| {
            let (ring, x, _) = self.at(s);
            self.middle
                + a * x
                + u * (math::cosf(th) * self.half.x * ring)
                + v * (math::sinf(th) * self.half.y * ring)
        };
        let (ring, _, into) = self.at(s);
        let at = spot(s);
        let flat =
            u * (math::cosf(th) * ring / self.half.x) + v * (math::sinf(th) * ring / self.half.y);
        let normal = (flat + a * (into / (self.end * self.end).max(1e-9)))
            .try_normalize()
            .unwrap_or(a);
        let ds = 0.01 * self.end.max(1e-3);
        let up = (spot(s + ds) - spot(s - ds)).try_normalize().unwrap_or(a);
        let up = (up - normal * normal.dot(up))
            .try_normalize()
            .unwrap_or_else(|| normal.any_orthonormal_vector());
        (at, normal, up)
    }
}

/// Whether hexagonal plates `a` and `b` lie over each other, seen on either one's face.
fn overlap(a: &Mount, b: &Mount) -> bool {
    over(a, b) || over(b, a)
}

/// Whether `b`'s middle is within the hexagon, as tall as both, that holds every middle `b` would
/// touch `a` at, on `a`'s face.
fn over(a: &Mount, b: &Mount) -> bool {
    let d = b.at - a.at;
    let reach = a.half.y + b.half.y;
    if d.length() >= reach {
        return false;
    }
    let across = a.normal.cross(a.up);
    let (x, y) = (d.dot(across).abs(), d.dot(a.up).abs());
    let flat = 3f32.sqrt() * 0.5 * reach;
    x < flat - 1e-4 && 0.5 * x + 3f32.sqrt() * 0.5 * y < flat - 1e-4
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
/// 1 and 2 the halves either side of the line from its top point to its bottom), how much of it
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

    /// The share of the suit's pill, above the feet, that no plate covers.
    fn bare(parts: &[PartBox], s: &Shell) -> f32 {
        let corners: Vec<Vec3> = parts
            .iter()
            .flat_map(|b| (0..8).map(move |c| b.place.transform_point3(corner(b, c))))
            .collect();
        let lo = corners.iter().fold(Vec3::splat(f32::MAX), |l, p| l.min(*p));
        let hi = corners.iter().fold(Vec3::splat(f32::MIN), |m, p| m.max(*p));
        let pill = Pill::standing(&corners, lo, hi, s.size);
        let (mut seen, mut missed) = (0u32, 0u32);
        for a in 0..60 {
            for t in 0..72 {
                #[allow(clippy::cast_precision_loss)]
                let (at, _, _) = pill.point(
                    pill.length() * (a as f32 + 0.5) / 60.0,
                    t as f32 / 72.0 * std::f32::consts::TAU,
                );
                if at.z < lo.z {
                    continue;
                }
                seen += 1;
                // Within a plate's place: the plate and its share of the gap round it.
                let covered = s.mounts.iter().any(|m| {
                    let d = at - m.at;
                    let r = m.half.y / FILL;
                    let (x, y) = (d.dot(m.normal.cross(m.up)).abs(), d.dot(m.up).abs());
                    let flat = 3f32.sqrt() * 0.5 * r;
                    d.length() < 1.2 * r && x < flat && 0.5 * x + 3f32.sqrt() * 0.5 * y < flat
                });
                missed += u32::from(!covered);
            }
        }
        #[allow(clippy::cast_precision_loss)]
        let share = missed as f32 / seen.max(1) as f32;
        share
    }

    #[test]
    fn the_suit_is_a_pill_round_the_whole_body() {
        for parts in [man(1.0), man(0.65), man(1.8), beast()] {
            let s = shell(&parts, 0.0, 0.0, 1.0);
            assert!(s.mounts.len() > 20);
            for m in &s.mounts {
                // On the body itself, facing out, none under its feet.
                assert_eq!(m.part, None);
                assert!(m.normal.dot(m.at - s.middle) > 0.0, "{m:?}");
                assert!(m.normal.dot(m.up).abs() < 1e-3);
                assert!(m.at.z >= 0.0);
            }
            // Every corner of the body above its feet is inside: the plate facing out past it
            // is further out than it.
            for b in &parts {
                for c in 0..8 {
                    let p = b.place.transform_point3(corner(b, c));
                    if p.z < 0.3 * s.size {
                        continue;
                    }
                    let out = (p - s.middle).normalize();
                    let wall = s
                        .mounts
                        .iter()
                        .max_by(|x, y| x.normal.dot(out).total_cmp(&y.normal.dot(out)))
                        .unwrap();
                    assert!(
                        (wall.at - s.middle).dot(out) > (p - s.middle).dot(out) - 0.05 * s.size,
                        "part {} corner {c}",
                        b.part
                    );
                }
            }
        }
        // It meets the ground bowed in under the body, its lowest plates still round the feet.
        for parts in [man(1.0), beast()] {
            let s = shell(&parts, 0.0, 0.0, 1.0);
            let low = s.mounts.iter().fold(f32::MAX, |l, m| l.min(m.at.z));
            let widest = |near: f32| {
                s.mounts
                    .iter()
                    .filter(|m| (m.at.z - near).abs() < 0.05 * s.size)
                    .map(|m| (m.at - s.middle).truncate().length())
                    .fold(0.0, f32::max)
            };
            assert!(widest(low) < 0.95 * widest(s.middle.z), "{low}");
        }
        for parts in [man(1.0), beast()] {
            let s = shell(&parts, 0.0, 0.0, 1.0);
            let low = s.mounts.iter().fold(f32::MAX, |l, m| l.min(m.at.z));
            let ring = s.mounts.iter().filter(|m| m.at.z < low + 0.15 * s.size);
            let (rlo, rhi) = ring.fold(
                (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
                |(l, h), m| (l.min(m.at), h.max(m.at)),
            );
            assert!(low < 0.1 * s.size, "{low}");
            for b in &parts {
                for c in 0..8 {
                    let p = b.place.transform_point3(corner(b, c));
                    if p.z < 0.05 * s.size {
                        assert!(
                            p.x > rlo.x && p.x < rhi.x && p.y > rlo.y && p.y < rhi.y,
                            "{p}"
                        );
                    }
                }
            }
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
        assert!(shell(&many, 0.0, 0.0, 1.0).mounts.len() <= MOST_PLATES);
        // The plates grow with the body.
        let small = shell(&man(0.65), 0.0, 0.0, 1.0).mounts[0].half;
        let big = shell(&man(1.8), 0.0, 0.0, 1.0).mounts[0].half;
        assert!(big.x > small.x && big.y > small.y);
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
    fn the_suit_has_the_creatures_shape() {
        // A man's capsule is tall and narrow, a beast's long and low.
        let extent = |s: &Shell| {
            s.mounts.iter().fold(
                (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
                |(l, h), m| (l.min(m.at), h.max(m.at)),
            )
        };
        let (lo, hi) = extent(&shell(&man(1.0), 0.0, 0.0, 1.0));
        assert!(hi.z - lo.z > 1.5 * (hi.x - lo.x));
        let (lo, hi) = extent(&shell(&beast(), 0.0, 0.0, 1.0));
        assert!(hi.y - lo.y > 1.3 * (hi.z - lo.z));
        // How far up the body each plate is.
        let m = shell(&man(1.0), 0.0, 0.0, 1.0);
        let low = m
            .mounts
            .iter()
            .min_by(|a, b| a.at.z.total_cmp(&b.at.z))
            .unwrap();
        let high = m
            .mounts
            .iter()
            .max_by(|a, b| a.at.z.total_cmp(&b.at.z))
            .unwrap();
        assert!(low.along < 0.1 && high.along > 0.9);
    }

    #[test]
    fn the_suit_stays_with_the_body() {
        let parts = man(1.0);
        let s = shell(&parts, 0.0, 0.0, 1.0);
        let still = at_cast(&s, &parts);
        // The right arm swings forward; the suit stays as it is round the body.
        let swung = plates(&s, |k| match k {
            Some(4) => Some(Affine3A::from_rotation_x(1.2)),
            Some(_) => None,
            None => Some(Affine3A::IDENTITY),
        });
        assert_eq!(still, swung);
        assert_eq!(still.len(), s.mounts.len());
    }

    #[test]
    fn the_plates_meet_in_a_honeycomb_and_never_overlap() {
        for parts in [man(1.0), man(0.65), man(1.8), beast()] {
            let s = shell(&parts, 0.0, 0.0, 1.0);
            let full = s.mounts[0].half;
            for (k, a) in s.mounts.iter().enumerate() {
                // Hexagons, as wide as their flats and as tall as their points, none bigger than
                // the middle row's and none less than two fifths.
                assert!((a.half.x / a.half.y - 3f32.sqrt() * 0.5).abs() < 1e-4);
                assert!(a.half.y <= full.y + 1e-5 && a.half.y >= 0.4 * full.y - 1e-5);
                for b in &s.mounts[k + 1..] {
                    assert!(!overlap(a, b), "{a:?} {b:?}");
                }
            }
            // Many plates are their full size (a capsule's rounded ends take smaller ones).
            let whole = s.mounts.iter().filter(|m| m.half == full).count();
            assert!(3 * whole > s.mounts.len(), "{whole} of {}", s.mounts.len());
            // And little of it bare, counting the gap round each plate as covered.
            let bare = bare(&parts, &s);
            assert!(bare < 0.18, "{bare}");
        }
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
