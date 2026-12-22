//! The Rolling Death balls (spells 2791 to 2794, setups 0x02000DDC to 0x02000DDF): retail rolls
//! the bare sphere with its coloured light and no particles at all. With the enhanced spell looks
//! each sheds its element as it rolls ([`element`]):
//! - fire: flames licking up off it and trailing a little behind, dark smoke rising
//!   from its back, embers thrown off it, and sparks sprayed back from where it grinds the floor;
//! - frost: a cold mist pouring off it and settling along the floor, flakes and glints of ice
//!   whirling in it as in a frost elemental's snow ([`crate::rime`]), and motes of frost;
//! - acid: a glowing green cloud trailing it, sinking and spreading as `puffs.wgsl` sinks acid;
//! - lightning: no trail, but arcs crackling off its surface and now and then down to the floor.
//!
//! What it sheds is left where it was shed, so it trails behind the ball, and is scaled to the
//! ball's size (its sorting sphere times its scale). A ball stops shedding once it bursts or is
//! gone (its part hidden, it dissolves, or it is no longer gathered), its flames and arcs dying with
//! it ([`Shows`]), and what it shed dies away on its own clock ([`Trails::step`]).
//!
//! When it bursts (hidden by its impact, or dissolving) it explodes in its colour ([`Trails::burst`]):
//! a flash of its light swelling from it ([`Burst`]), its element thrown out all round, and chunks
//! of it flying, tumbling and bouncing, each a small copy of its own model ([`Chunk`], [`place`]).
//!
//! The puffs are drawn as the creatures' vapour bodies are ([`crate::puffs`]), one volume a ball;
//! the embers, motes and sparks as balls of light ([`crate::spell_fire::Ember`],
//! [`crate::lava::Spark`]); the flames as fire puffs, one card each
//! ([`crate::particles::Look::Fire`], retail's flame puff), a braziers' bed of fire is; the arcs as a
//! lightning spell's
//! ([`crate::bolts::Strike::arc`]).

use std::collections::HashMap;

use glam::Vec3;
use pyreal_animation::MotionDriver;
use pyreal_primitives::num::math;

use crate::lava::Spark;
use crate::spell_fire::Ember;

/// A ball's element, which says what it sheds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Element {
    Acid,
    Fire,
    Frost,
    Lightning,
}

/// The sphere every Rolling Death ball is made of.
pub const SPHERE: u32 = 0x0100_2BA2;
/// The balls' rolls (their setups' default animations) and the element each rolls: Rolling
/// Death's 0x02000DDC to 0x02000DDF, and the half-size 0x02001689 to 0x0200168B.
pub const ROLLS: [(u32, Element); 7] = [
    (0x0300_094C, Element::Acid),
    (0x0300_094D, Element::Fire),
    (0x0300_094E, Element::Frost),
    (0x0300_094F, Element::Lightning),
    (0x0300_0BB4, Element::Acid),
    (0x0300_0BB5, Element::Lightning),
    (0x0300_0BB6, Element::Fire),
];

/// The element a setup of `parts` rolling `roll` is, if it is a Rolling Death ball.
#[must_use]
pub fn element_of(parts: &[pyreal_primitives::DataId], roll: Option<u32>) -> Option<Element> {
    if parts.len() != 1 || parts[0].0 != SPHERE {
        return None;
    }
    let roll = roll?;
    ROLLS.iter().find(|r| r.0 == roll).map(|r| r.1)
}

/// The element `driver` is, if it is a Rolling Death ball.
#[must_use]
pub fn element(driver: &MotionDriver) -> Option<Element> {
    let s = driver.part_array.setup.as_ref()?;
    element_of(&s.parts, s.default_animation.map(|a| a.0))
}

/// The ball's radius, metres: its sorting sphere at its scale.
#[must_use]
pub fn radius(driver: &MotionDriver) -> f32 {
    let r = driver
        .part_array
        .setup
        .as_ref()
        .map_or(0.8, |s| s.sorting_sphere.radius);
    (r * driver.scale).max(0.1)
}

/// The pictures a ball's effect draws on, each in the 2005 dats too: steam's (its smoke, tinted
/// [`SOOT`], and its mist), acid's, and the flame puff its embers, motes and sparks are drawn on.
pub const MIST_PICTURE: u32 = 0x0100_0FC3;
pub const ACID_PICTURE: u32 = 0x0100_162B;
pub const SPARK_PICTURE: u32 = crate::lava::SPARK_PICTURE;

/// The pictures element `e` draws on, which must be made ready before it is gathered: each
/// bursts in a flash on the flame puff's card.
#[must_use]
pub fn pictures(e: Element) -> &'static [u32] {
    match e {
        Element::Fire => &[MIST_PICTURE, SPARK_PICTURE],
        Element::Frost => &[MIST_PICTURE, SPARK_PICTURE],
        Element::Acid => &[ACID_PICTURE, SPARK_PICTURE],
        Element::Lightning => &[SPARK_PICTURE],
    }
}

/// Each element's colour (its light's, brightest channel one).
#[must_use]
pub fn colour(e: Element) -> Vec3 {
    match e {
        Element::Acid => Vec3::new(0.45, 1.0, 0.12),
        Element::Fire => Vec3::new(1.0, 0.42, 0.08),
        Element::Frost => Vec3::new(0.62, 0.84, 1.0),
        Element::Lightning => Vec3::new(0.72, 0.2, 1.0),
    }
}

/// The radius the rates below are set for, metres (Rolling Death's 0.8 m sphere at 2.25).
const SIZED_FOR: f32 = 1.8;

/// What one element sheds: puffs a second and a metre rolled, their life (seconds, least and
/// most), their radius at birth and at their end over the ball's, how fast they rise (sink,
/// below nought), metres a second, and how much of the ball's speed they keep.
struct Shedding {
    per_second: f32,
    per_metre: f32,
    life: (f32, f32),
    born: f32,
    grown: f32,
    rise: f32,
    carried: f32,
    /// Where on the ball they are born: how far up (nought its middle, one its top, below
    /// nought toward the floor) and how far back.
    up: f32,
    back: f32,
}

const SMOKE: Shedding = Shedding {
    per_second: 2.5,
    per_metre: 1.0,
    life: (1.6, 2.4),
    born: 0.36,
    grown: 0.8,
    rise: 1.5,
    carried: 0.15,
    up: 0.3,
    back: 1.2,
};
const MIST: Shedding = Shedding {
    per_second: 5.0,
    per_metre: 1.6,
    life: (1.6, 2.4),
    born: 0.34,
    grown: 0.9,
    rise: -0.5,
    carried: 0.3,
    up: -0.2,
    back: 0.5,
};
const CLOUD: Shedding = Shedding {
    per_second: 6.0,
    per_metre: 2.2,
    life: (2.6, 3.6),
    born: 0.38,
    grown: 0.7,
    rise: 0.05,
    carried: 0.2,
    up: 0.0,
    back: 0.65,
};

/// The puffs a ball sheds by its element, if any, and their kind ([`crate::puffs`]).
fn shedding(e: Element) -> Option<(&'static Shedding, u8, u32)> {
    match e {
        Element::Fire => Some((&SMOKE, crate::puffs::SMOKE, MIST_PICTURE)),
        Element::Frost => Some((&MIST, crate::puffs::FROST, MIST_PICTURE)),
        Element::Acid => Some((&CLOUD, crate::puffs::ACID, ACID_PICTURE)),
        Element::Lightning => None,
    }
}

/// The fire's smoke: a sooty grey, which the ball's own light warms (`pack::smoke_of` lightens it
/// by its white picture's).
pub const SOOT: Vec3 = Vec3::new(0.085, 0.07, 0.06);

/// How far from the eye a ball sheds and its trail is drawn, metres.
pub const DISTANCE: f32 = 120.0;
/// The bodies a burst's arcs belong to, one a ball, counted down from the top: they outlive the
/// ball that burst.
pub const BURST_BODY: usize = usize::MAX - 0x10_0000;
/// The volume groups the balls' puffs are drawn in, past the bodies' and the embers'.
pub const GROUP: u32 = 0x4100_0000;

/// How strong a puff of `kind` is drawn at `age`: smoke swells in and fades as a creature's;
/// frost's mist, which the shader does not fade by age, eased in and out; acid at its own strength,
/// which `puffs.wgsl` eases.
#[must_use]
pub fn strength(kind: u8, age: f32) -> f32 {
    let ease = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    match kind {
        crate::puffs::SMOKE => 0.6 * crate::puffs::smoke_swell(age),
        crate::puffs::FROST => 0.2 * ease(age / 0.1) * (1.0 - ease((age - 0.35) / 0.65)),
        _ => 0.22,
    }
}

/// Embers a second and a metre, motes of frost a second and a metre, and sparks a metre rolled.
const EMBERS: (f32, f32) = (80.0, 10.0);
const MOTES: (f32, f32) = (60.0, 10.0);
const SPARKS_PER_METRE: f32 = 14.0;
/// An ember's or mote's life (seconds) and radius over the ball's, least and most.
const EMBER_LIFE: (f32, f32) = (0.8, 1.8);
const EMBER_SIZE: (f32, f32) = (0.025, 0.06);
/// How fast an ember is thrown off, metres a second over the ball's radius, and how much of its
/// speed it keeps.
const EMBER_THROW: f32 = 0.6;
const EMBER_CARRIED: f32 = 0.3;
/// A spark's life, radius over the ball's, and how fast it sprays back and up, metres a second.
const SPARK_LIFE: (f32, f32) = (0.3, 0.75);
const SPARK_SIZE: (f32, f32) = (0.012, 0.026);
const SPARK_THROW: (f32, f32) = (2.0, 5.5);
/// The fire's flames, fire puffs licking up off its upper half: how many a second and a metre
/// rolled, their life (seconds), their radius at birth and at their largest over the ball's, how
/// fast they climb (metres a second) and how much of the ball's speed they keep, so they trail a
/// little behind it.
const FLAMES: (f32, f32) = (80.0, 10.0);
const FLAME_LIFE: (f32, f32) = (0.4, 0.7);
const FLAME_SIZE: (f32, f32) = (0.16, 0.32);
const FLAME_RISE: f32 = 2.6;
const FLAME_CARRIED: f32 = 0.7;
/// How many fire puffs a fire ball's burst throws, how big over its radius, and how fast.
const BURST_FLAMES: u32 = 18;
const BURST_FLAME_SIZE: (f32, f32) = (0.45, 0.8);
const BURST_FLAME_THROW: (f32, f32) = (2.5, 6.0);
/// The lightning: how often an arc leaps off it (seconds), how long one lasts, its length over
/// the ball's radius, least and most; how often one strikes the floor, and how long that is.
pub const ARC_EVERY: f64 = 0.015;
pub const ARC_LIFE: f32 = 0.2;
const ARC_REACH: (f32, f32) = (0.5, 1.4);
pub const GROUND_EVERY: u64 = 14;
const GROUND_REACH: f32 = 2.0;
/// The most arcs one ball has alive, and how strong an arc is.
pub const ARCS_MOST: usize = 20;
pub const ARC_STRENGTH: f32 = 1.0;

/// A burst's flash: how long it lasts, seconds, how big it swells from and to over the ball's
/// radius, and its light's intensity and falloff (metres) at a ball of [`SIZED_FOR`].
pub const BURST_SECONDS: f32 = 0.55;
const BURST_FROM: f32 = 0.9;
const BURST_TO: f32 = 2.4;
pub const BURST_LAMP: (f32, f32) = (16.0, 14.0);
/// What a burst throws out, at a ball of [`SIZED_FOR`]: embers or motes, sparks, puffs; and how
/// fast, metres a second.
const BURST_EMBERS: u32 = 140;
const BURST_SPARKS: u32 = 90;
const BURST_PUFFS: u32 = 14;
const BURST_THROW: (f32, f32) = (3.0, 8.0);
const BURST_PUFF_THROW: (f32, f32) = (1.5, 3.5);
/// The chunks a burst throws: how many, their half widths over the ball's radius (least and most),
/// how fast they fly out, metres a second, how long they last, seconds; and how they bounce.
pub const CHUNKS: u32 = 14;
const CHUNK_SIZE: (f32, f32) = (0.08, 0.2);
const CHUNK_THROW: (f32, f32) = (3.0, 8.0);
const CHUNK_LIFE: (f32, f32) = (1.6, 2.8);
const CHUNK_SPIN: (f32, f32) = (3.0, 12.0);
const CHUNK_BOUNCE: f32 = 0.35;
const CHUNK_SKID: f32 = 0.6;
const GRAVITY: f32 = 9.8;
/// A lightning ball's burst: arcs a slot, for how long, and their length over its radius.
pub const BURST_ARCS: u32 = 1;
pub const BURST_ARC_SECONDS: f32 = 0.3;
const BURST_REACH: (f32, f32) = (0.9, 1.9);

/// The most puffs, embers and sparks alive at once, every ball's together.
pub const MOST_PUFFS: usize = 200;
pub const MOST_EMBERS: usize = 720;
pub const MOST_SPARKS: usize = 480;
pub const MOST_FLAMES: usize = 240;
/// A flame's kind, past the vapours' ([`crate::puffs`]): drawn as a fire puff.
pub const FLAME: u8 = u8::MAX;
/// How long a ball unseen is remembered, seconds: past that it is gone.
const FORGOTTEN: f64 = 0.3;
/// The longest step a ball's shedding covers, seconds, and the farthest it can have moved in one
/// (past that it was placed anew, not rolled).
const LONGEST_STEP: f64 = 0.1;
const FARTHEST: f32 = 6.0;

/// A ball as it was last seen.
#[derive(Debug, Clone)]
struct Ball {
    element: Element,
    at: Vec3,
    radius: f32,
    velocity: Vec3,
    seen: f64,
    /// What it still owes of its puffs, embers, sparks and flames (a share of one).
    owed: [f32; 4],
    /// Its own number, which its puffs' volume and seeds are made from, and where its puffs'
    /// noise is laid out from (where it was first seen), so the trail holds still.
    trail: u32,
    anchor: Vec3,
    shed: u32,
    cell: u32,
    /// Whether it has burst ([`Trails::burst`]).
    burst: bool,
    object: u32,
}

/// A puff a ball shed, render space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Puff {
    pub at: Vec3,
    pub velocity: Vec3,
    pub born: f64,
    pub life: f32,
    /// Its radius at its birth and at its end, metres.
    pub radius: (f32, f32),
    pub seed: u32,
    pub cell: u32,
    pub kind: u8,
    pub sprite: u32,
    /// The ball's number and its noise's place ([`Ball::anchor`]).
    pub trail: u32,
    pub anchor: Vec3,
    /// The floor it may not sink through.
    pub floor: f32,
}

impl Puff {
    /// How far through its life it is at `now`, 0 to 1 (past 1 it is gone).
    #[must_use]
    pub fn age(&self, now: f64) -> f32 {
        #[allow(clippy::cast_possible_truncation)] // a puff's seconds
        let t = (now - self.born) as f32;
        t / self.life.max(1e-3)
    }

    /// Its radius at `age`: swelling fast, then slowly.
    #[must_use]
    pub fn reach(&self, age: f32) -> f32 {
        let a = age.clamp(0.0, 1.0);
        let k = 1.0 - (1.0 - a) * (1.0 - a);
        self.radius.0 + (self.radius.1 - self.radius.0) * k
    }

    /// Moves it `dt` seconds: slowed by the air, its own rise kept; held over the floor.
    pub fn step(&mut self, dt: f32, rise: f32) {
        let drag = (1.0 - 1.6 * dt).max(0.0);
        self.velocity.x *= drag;
        self.velocity.y *= drag;
        self.velocity.z += (rise - self.velocity.z) * (1.0 - drag);
        self.at += self.velocity * dt;
        self.at.z = self.at.z.max(self.floor);
    }
}

/// The Rolling Death balls seen lately and what they shed.
#[derive(Debug, Default)]
pub struct Trails {
    // ORDER-OK: looked up by body, and swept by age.
    balls: HashMap<u32, Ball>,
    pub puffs: Vec<Puff>,
    /// The fire balls' flames, fire puffs ([`FLAME`]).
    pub flames: Vec<Puff>,
    pub embers: Vec<Ember>,
    pub sparks: Vec<Spark>,
    /// The balls that burst lately, each flashing as it goes, and the chunks of them flying.
    pub bursts: Vec<Burst>,
    pub chunks: Vec<Chunk>,
    /// Each ball's model as the scene draws it, by object: its mesh and that mesh's centre and
    /// radius ([`place`]).
    // ORDER-OK: looked up by object.
    meshes: HashMap<u32, (crate::scene::MeshId, Vec3, f32)>,
    placed: f64,
    next: u32,
    stepped: f64,
}

/// A chunk of a ball that burst, flying out, tumbling, bouncing on the floor, then shrinking
/// away: drawn as a small copy of the ball's own model, squashed, by an instance of its own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Chunk {
    pub at: Vec3,
    pub velocity: Vec3,
    pub turn: glam::Quat,
    /// Its tumble: its axis times radians a second.
    pub spin: Vec3,
    /// Its half widths, metres, along its own axes.
    pub size: Vec3,
    pub born: f64,
    pub life: f32,
    pub floor: f32,
    pub object: u32,
    pub cell: u32,
    /// The scene's instance drawing it, once placed.
    pub instance: Option<u32>,
}

impl Chunk {
    /// How far through its life it is at `now`, 0 to 1 (past 1 it is gone).
    #[must_use]
    pub fn age(&self, now: f64) -> f32 {
        #[allow(clippy::cast_possible_truncation)] // a chunk's seconds
        let t = (now - self.born) as f32;
        t / self.life.max(1e-3)
    }

    /// Moves it `dt` seconds: falling, tumbling, and bouncing off the floor it was thrown over,
    /// losing most of its speed each time.
    pub fn step(&mut self, dt: f32) {
        self.velocity.z -= GRAVITY * dt;
        self.at += self.velocity * dt;
        let low = self.floor + self.size.min_element();
        if self.at.z < low {
            self.at.z = low;
            if self.velocity.z < 0.0 {
                self.velocity.z *= -CHUNK_BOUNCE;
                self.velocity.x *= CHUNK_SKID;
                self.velocity.y *= CHUNK_SKID;
                self.spin *= CHUNK_SKID;
            }
        }
        let a = self.spin * dt;
        if a.length_squared() > 1e-12 {
            self.turn = (glam::Quat::from_scaled_axis(a) * self.turn).normalize();
        }
    }

    /// How much of its size shows at `age`: whole, then shrinking away at its end.
    #[must_use]
    pub fn shown(age: f32) -> f32 {
        let t = ((age - 0.75) / 0.25).clamp(0.0, 1.0);
        1.0 - t * t * (3.0 - 2.0 * t)
    }
}

/// A ball bursting in its colour ([`Trails::burst`]): where, how big, when, and its number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Burst {
    pub element: Element,
    pub at: Vec3,
    pub radius: f32,
    pub born: f64,
    pub cell: u32,
    pub trail: u32,
}

impl Burst {
    /// How far through its flash it is at `now`, 0 to 1 (past 1 it is over).
    #[must_use]
    pub fn age(&self, now: f64) -> f32 {
        #[allow(clippy::cast_possible_truncation)] // a burst's seconds
        let t = (now - self.born) as f32;
        t / BURST_SECONDS
    }

    /// Its flash at `age`: a ball of its colour swelling from the ball's size, whitest at once,
    /// and how bright it is, dying away; and its light's share of [`BURST_LAMP`].
    #[must_use]
    pub fn flash(&self, age: f32) -> (f32, Vec3, f32, f32) {
        let a = age.clamp(0.0, 1.0);
        let swell = 1.0 - (1.0 - a) * (1.0 - a);
        let radius = self.radius * (BURST_FROM + (BURST_TO - BURST_FROM) * swell);
        let colour = colour(self.element).lerp(Vec3::ONE, 0.6 * (1.0 - a));
        let quick = (a / 0.06).clamp(0.0, 1.0);
        let strength = quick * (1.0 - a) * (1.0 - a);
        (radius, colour, strength, quick * (1.0 - a))
    }

    /// The burst's arcs' seed in time slot `slot` and the `k`th of that slot.
    #[must_use]
    pub fn arc_seed(&self, slot: u64, k: u32) -> u32 {
        crate::spell_lightning::arc_seed(seed(self.trail, 0x00B0_0000 | k), slot)
    }

    /// Its arcs this frame (a lightning ball's): [`BURST_ARCS`] a slot of [`ARC_EVERY`] for its
    /// first [`BURST_ARC_SECONDS`], thrown out from its surface all round, relative to its middle.
    #[must_use]
    pub fn arcs(&self, now: f64) -> Vec<(u32, crate::bolts::Strike)> {
        #[allow(clippy::cast_possible_truncation)] // a burst's seconds
        let t = (now - self.born) as f32;
        if self.element != Element::Lightning || !(0.0..BURST_ARC_SECONDS).contains(&t) {
            return Vec::new();
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // slots of time
        let slot = (now / ARC_EVERY).max(0.0) as u64;
        (0..BURST_ARCS)
            .map(|k| {
                let s = self.arc_seed(slot, k);
                let out = direction(s);
                let len = self.radius * between(BURST_REACH, roll(s, 3));
                let strike = crate::bolts::Strike::arc(
                    s,
                    out * self.radius * 0.9,
                    out,
                    len,
                    colour(Element::Lightning),
                );
                (s, strike)
            })
            .collect()
    }
}

/// How a ball shows this frame: whether it sheds its vapour (drawn as a volume) and its fire,
/// whether it is going (it burst or went, and dissolves: it sheds nothing more), how much of it
/// shows (one, whole), which its flames and arcs die with, and the object its model's instances
/// carry, whose mesh its chunks are made of when it bursts ([`place`]; nought for none).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shows {
    pub puffs: bool,
    pub flames: bool,
    pub going: bool,
    pub whole: f32,
    pub object: u32,
}

impl Shows {
    pub const WHOLE: Self = Self {
        puffs: true,
        flames: true,
        going: false,
        whole: 1.0,
        object: 0,
    };
}

/// What a ball shows this frame, riding it: its arcs' seeds and strikes, relative to its middle.
#[derive(Debug, Default)]
pub struct Rolled {
    pub arcs: Vec<(u32, crate::bolts::Strike)>,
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

fn between(range: (f32, f32), t: f32) -> f32 {
    range.0 + (range.1 - range.0) * t
}

/// A direction from `seed`, evenly over the sphere.
fn direction(seed: u32) -> Vec3 {
    let z = roll(seed, 1) * 2.0 - 1.0;
    let a = roll(seed, 2) * std::f32::consts::TAU;
    let r = (1.0 - z * z).max(0.0).sqrt();
    let (s, c) = math::sin_cosf(a);
    Vec3::new(r * c, r * s, z)
}

/// A seed from a ball's number and a count.
fn seed(trail: u32, n: u32) -> u32 {
    (trail.wrapping_mul(0x2C1B_3C6D) ^ n.wrapping_mul(0x9E37_79B9)).wrapping_mul(0x85EB_CA77) | 1
}

/// The ball's way ahead: its roll's, or none while it stands.
fn ahead(velocity: Vec3) -> Vec3 {
    let flat = velocity.truncate();
    if flat.length() > 0.2 {
        flat.normalize().extend(0.0)
    } else {
        Vec3::ZERO
    }
}

/// A place on the ball's surface for `seed`, `up` and `back` as [`Shedding`] says, scattered.
fn on_surface(seed: u32, ahead: Vec3, up: f32, back: f32) -> Vec3 {
    (direction(seed) + Vec3::Z * up - ahead * back).normalize_or(Vec3::Z)
}

impl Trails {
    /// How many balls are remembered.
    #[must_use]
    pub fn balls(&self) -> usize {
        self.balls.len()
    }

    /// Ball `body` of `element`, its middle at `at` and `radius` wide, in cell slot `cell`, seen
    /// at `now`, showing as `shows` says: sheds what it owes since it was last seen, and what rides
    /// it this frame.
    #[allow(clippy::too_many_arguments)]
    pub fn roll(
        &mut self,
        body: u32,
        element: Element,
        at: Vec3,
        radius: f32,
        cell: u32,
        now: f64,
        shows: Shows,
    ) -> Rolled {
        let next = &mut self.next;
        let ball = self.balls.entry(body).or_insert_with(|| {
            *next = next.wrapping_add(1);
            Ball {
                element,
                at,
                radius,
                velocity: Vec3::ZERO,
                seen: now,
                owed: [0.0; 4],
                trail: *next & 0xF_FFFF,
                anchor: at,
                shed: 0,
                cell,
                burst: false,
                object: shows.object,
            }
        });
        #[allow(clippy::cast_possible_truncation)] // a frame's seconds
        let dt = (now - ball.seen).clamp(0.0, LONGEST_STEP) as f32;
        let moved = at - ball.at;
        let placed = moved.length() > FARTHEST || ball.element != element;
        if placed {
            ball.element = element;
            ball.velocity = Vec3::ZERO;
        } else if dt > 1e-4 {
            let v = moved / dt;
            ball.velocity = ball.velocity.lerp(v, (dt * 12.0).min(1.0));
        }
        let metres = if placed { 0.0 } else { moved.length() };
        ball.at = at;
        ball.radius = radius;
        ball.cell = cell;
        ball.object = shows.object;
        ball.seen = now;
        let size = radius / SIZED_FOR;
        let many = (size * size).clamp(0.25, 4.0);
        let ahead = ahead(ball.velocity);
        // A ball going sheds nothing more.
        let sheds = !shows.going;
        let floor = at.z - radius;
        // Its vapour.
        if let (true, Some((s, kind, sprite))) = (shows.puffs && sheds, shedding(element)) {
            ball.owed[0] += (s.per_second * dt + s.per_metre * metres) * many;
            while ball.owed[0] >= 1.0 {
                ball.owed[0] -= 1.0;
                ball.shed = ball.shed.wrapping_add(1);
                let k = seed(ball.trail, ball.shed);
                if self.puffs.len() >= MOST_PUFFS {
                    continue;
                }
                let out = on_surface(k, ahead, s.up, s.back);
                let born = s.born * radius * between((0.75, 1.25), roll(k, 7));
                let place = at + out * radius * 0.85;
                self.puffs.push(Puff {
                    at: Vec3::new(place.x, place.y, place.z.max(floor + born * 0.5)),
                    velocity: ball.velocity * s.carried + out * 0.4 * size,
                    born: now,
                    life: between(s.life, roll(k, 8)),
                    radius: (born, s.grown * radius * between((0.8, 1.2), roll(k, 9))),
                    seed: k & 0x1_FFFF,
                    cell,
                    kind,
                    sprite,
                    trail: ball.trail,
                    anchor: ball.anchor,
                    floor: floor + born * 0.4,
                });
            }
        }
        // Its embers (fire) or motes (frost), and the fire's sparks where it grinds the floor.
        let motes = match element {
            Element::Fire => Some((EMBERS, false)),
            Element::Frost => Some((MOTES, true)),
            _ => None,
        };
        if let (true, Some(((per_second, per_metre), cold))) = (sheds, motes) {
            ball.owed[1] += (per_second * dt + per_metre * metres) * many;
            while ball.owed[1] >= 1.0 {
                ball.owed[1] -= 1.0;
                ball.shed = ball.shed.wrapping_add(1);
                let k = seed(ball.trail, ball.shed);
                if self.embers.len() >= MOST_EMBERS {
                    continue;
                }
                let out = on_surface(k, ahead, if cold { -0.2 } else { 0.4 }, 0.3);
                let throw = out * EMBER_THROW * radius * (0.3 + roll(k, 3));
                self.embers.push(Ember {
                    at: at + out * radius * 0.95,
                    velocity: ball.velocity * EMBER_CARRIED + throw,
                    born: now,
                    life: between(EMBER_LIFE, roll(k, 4)),
                    radius: radius * between(EMBER_SIZE, roll(k, 5) * roll(k, 6)),
                    seed: k,
                    cell,
                    fire: colour(element),
                    sprite: SPARK_PICTURE,
                    cold,
                });
            }
        }
        if element == Element::Fire && sheds && ahead != Vec3::ZERO {
            ball.owed[2] += SPARKS_PER_METRE * metres * many;
            while ball.owed[2] >= 1.0 {
                ball.owed[2] -= 1.0;
                ball.shed = ball.shed.wrapping_add(1);
                let k = seed(ball.trail, ball.shed);
                if self.sparks.len() >= MOST_SPARKS {
                    continue;
                }
                // Sprayed back and up from under it, fanned out to the sides.
                let side = Vec3::new(-ahead.y, ahead.x, 0.0) * (roll(k, 1) * 2.0 - 1.0) * 0.8;
                let dir = (-ahead + side + Vec3::Z * between((0.2, 0.9), roll(k, 2)))
                    .normalize_or(Vec3::Z);
                let under = at - Vec3::Z * radius * 0.97 - ahead * radius * 0.1;
                self.sparks.push(Spark {
                    at: under + side * radius * 0.25,
                    velocity: dir * between(SPARK_THROW, roll(k, 3)) * size.sqrt(),
                    born: now,
                    life: between(SPARK_LIFE, roll(k, 4)),
                    radius: radius * between(SPARK_SIZE, roll(k, 5)),
                    seed: k,
                    cell,
                    sprite: SPARK_PICTURE,
                });
            }
        }
        // Its flames, licking up off its upper half.
        if element == Element::Fire && shows.flames && sheds {
            ball.owed[3] += (FLAMES.0 * dt + FLAMES.1 * metres) * many;
            while ball.owed[3] >= 1.0 {
                ball.owed[3] -= 1.0;
                ball.shed = ball.shed.wrapping_add(1);
                let k = seed(ball.trail, ball.shed);
                if self.flames.len() >= MOST_FLAMES {
                    continue;
                }
                let out = on_surface(k, ahead, 1.1, 0.2);
                let born = radius * FLAME_SIZE.0 * between((0.8, 1.2), roll(k, 7));
                self.flames.push(Puff {
                    at: at + out * radius * 1.02,
                    velocity: ball.velocity * FLAME_CARRIED + out * 0.6 * size,
                    born: now,
                    life: between(FLAME_LIFE, roll(k, 8)),
                    radius: (
                        born,
                        radius * FLAME_SIZE.1 * between((0.8, 1.2), roll(k, 9)),
                    ),
                    seed: k & 0x1_FFFF,
                    cell,
                    kind: FLAME,
                    sprite: SPARK_PICTURE,
                    trail: ball.trail,
                    anchor: ball.anchor,
                    floor,
                });
            }
        }
        let mut rolled = Rolled::default();
        if element == Element::Lightning && shows.whole > 0.01 {
            rolled.arcs = arcs_of(ball, now);
        }
        rolled
    }

    /// Ball `body` bursting at `now` in its colour, once: its flash ([`Burst`]), and its element
    /// thrown out all round (fire's embers, sparks and smoke, frost's mist and motes, acid's
    /// cloud; lightning's arcs come from [`Burst::arcs`]). False if it is unknown or burst before.
    pub fn burst(&mut self, body: u32, now: f64) -> bool {
        let Some(ball) = self.balls.get_mut(&body) else {
            return false;
        };
        if ball.burst {
            return false;
        }
        ball.burst = true;
        ball.seen = now;
        let (element, at, r, cell, trail, anchor, object) = (
            ball.element,
            ball.at,
            ball.radius,
            ball.cell,
            ball.trail,
            ball.anchor,
            ball.object,
        );
        let size = r / SIZED_FOR;
        let many = |n: u32| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a few hundred
            let k = (f32::from(u16::try_from(n).unwrap_or(u16::MAX))
                * (size * size).clamp(0.25, 4.0)) as u32;
            k
        };
        self.bursts.push(Burst {
            element,
            at,
            radius: r,
            born: now,
            cell,
            trail,
        });
        let motes = match element {
            Element::Fire => Some(false),
            Element::Frost => Some(true),
            _ => None,
        };
        if let Some(cold) = motes {
            for k in 0..many(BURST_EMBERS) {
                if self.embers.len() >= MOST_EMBERS {
                    break;
                }
                let s = seed(trail, 0x00A0_0000 | k);
                let out = direction(s);
                self.embers.push(Ember {
                    at: at + out * r * 0.9,
                    velocity: out * between(BURST_THROW, roll(s, 3)) * size.sqrt(),
                    born: now,
                    life: between(EMBER_LIFE, roll(s, 4)),
                    radius: r * between(EMBER_SIZE, roll(s, 5) * roll(s, 6)),
                    seed: s,
                    cell,
                    fire: colour(element),
                    sprite: SPARK_PICTURE,
                    cold,
                });
            }
        }
        // Chunks of it fly, once the scene has shown which model it is drawn with.
        if object != 0 && self.meshes.contains_key(&object) {
            for k in 0..CHUNKS {
                let s = seed(trail, 0x00E0_0000 | k);
                let out = (direction(s) + Vec3::Z * 0.6).normalize_or(Vec3::Z);
                let half = r * between(CHUNK_SIZE, roll(s, 3));
                let squash = Vec3::new(
                    1.0,
                    between((0.55, 1.0), roll(s, 4)),
                    between((0.4, 0.8), roll(s, 5)),
                );
                let axis = direction(s ^ 0x2F6B_1C3D);
                self.chunks.push(Chunk {
                    at: at + out * r * 0.6,
                    velocity: out * between(CHUNK_THROW, roll(s, 6)) * size.sqrt(),
                    turn: glam::Quat::from_scaled_axis(direction(s ^ 0x7A1E_55C3) * 3.0),
                    spin: axis * between(CHUNK_SPIN, roll(s, 7)),
                    size: squash * half,
                    born: now,
                    life: between(CHUNK_LIFE, roll(s, 8)),
                    floor: at.z - r,
                    object,
                    cell,
                    instance: None,
                });
            }
        }
        if element == Element::Fire {
            for k in 0..many(BURST_FLAMES) {
                if self.flames.len() >= MOST_FLAMES {
                    break;
                }
                let s = seed(trail, 0x00F0_0000 | k);
                let out = (direction(s) + Vec3::Z * 0.3).normalize_or(Vec3::Z);
                let big = r * between(BURST_FLAME_SIZE, roll(s, 3));
                self.flames.push(Puff {
                    at: at + out * r * 0.5,
                    velocity: out * between(BURST_FLAME_THROW, roll(s, 4)) * size.sqrt(),
                    born: now,
                    life: between(FLAME_LIFE, roll(s, 5)) * 1.2,
                    radius: (big * 0.6, big),
                    seed: s & 0x1_FFFF,
                    cell,
                    kind: FLAME,
                    sprite: SPARK_PICTURE,
                    trail,
                    anchor,
                    floor: at.z - r,
                });
            }
            for k in 0..many(BURST_SPARKS) {
                if self.sparks.len() >= MOST_SPARKS {
                    break;
                }
                let s = seed(trail, 0x00C0_0000 | k);
                let out = (direction(s) + Vec3::Z * 0.4).normalize_or(Vec3::Z);
                self.sparks.push(Spark {
                    at: at + out * r * 0.9,
                    velocity: out * between(BURST_THROW, roll(s, 3)) * 1.3 * size.sqrt(),
                    born: now,
                    life: between(SPARK_LIFE, roll(s, 4)) * 1.5,
                    radius: r * between(SPARK_SIZE, roll(s, 5)),
                    seed: s,
                    cell,
                    sprite: SPARK_PICTURE,
                });
            }
        }
        if let Some((sh, kind, sprite)) = shedding(element) {
            let floor = at.z - r;
            for k in 0..many(BURST_PUFFS) {
                if self.puffs.len() >= MOST_PUFFS {
                    break;
                }
                let s = seed(trail, 0x00D0_0000 | k);
                let out = (direction(s) + Vec3::Z * 0.3).normalize_or(Vec3::Z);
                let born = sh.born * r * between((0.9, 1.3), roll(s, 7));
                let place = at + out * r * 0.6;
                self.puffs.push(Puff {
                    at: Vec3::new(place.x, place.y, place.z.max(floor + born * 0.5)),
                    velocity: out * between(BURST_PUFF_THROW, roll(s, 3)) * size,
                    born: now,
                    life: between(sh.life, roll(s, 8)),
                    radius: (born, sh.grown * r * between((1.0, 1.4), roll(s, 9))),
                    seed: s & 0x1_FFFF,
                    cell,
                    kind,
                    sprite,
                    trail,
                    anchor,
                    floor: floor + born * 0.4,
                });
            }
        }
        true
    }

    /// Steps what the balls shed to `now`, and forgets the balls not seen lately and what has
    /// died away.
    pub fn step(&mut self, now: f64) {
        #[allow(clippy::cast_possible_truncation)] // a frame's seconds
        let dt = (now - self.stepped).clamp(0.0, LONGEST_STEP) as f32;
        self.stepped = now;
        self.balls.retain(|_, b| now - b.seen <= FORGOTTEN);
        self.bursts.retain(|b| b.age(now) < 1.0);
        self.puffs.retain_mut(|p| {
            let rise = match p.kind {
                crate::puffs::SMOKE => SMOKE.rise,
                crate::puffs::FROST => MIST.rise,
                _ => CLOUD.rise,
            };
            p.step(dt, rise);
            p.age(now) < 1.0
        });
        self.flames.retain_mut(|f| {
            f.step(dt, FLAME_RISE);
            f.age(now) < 1.0
        });
        self.embers.retain_mut(|e| {
            e.step(dt);
            e.age(now) < 1.0
        });
        self.sparks.retain_mut(|s| {
            s.step(dt);
            s.age(now) < 1.0
        });
    }

    /// Whether anything shed is still alive.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.puffs.is_empty()
            && self.flames.is_empty()
            && self.embers.is_empty()
            && self.sparks.is_empty()
            && self.bursts.is_empty()
            && self.chunks.is_empty()
    }
}

/// Moves what the balls shed and threw into the room each now stands in, so the room it came from
/// does not cut it off at the edge of its window on the screen
/// ([`crate::cells::CellGraph::room_near`]); what stands outdoors, or past every room, stays.
pub fn rehome(trails: &mut Trails, cells: &crate::cells::CellGraph) {
    use crate::scene::CELL_BITS;
    let home = |cell: u32, at: Vec3| {
        let slot = cell & CELL_BITS;
        if slot == crate::cells::OUTSIDE {
            return cell;
        }
        cells
            .room_near(slot, at)
            .map_or(cell, |s| (cell & !CELL_BITS) | s)
    };
    for p in trails.puffs.iter_mut().chain(trails.flames.iter_mut()) {
        p.cell = home(p.cell, p.at);
    }
    for e in &mut trails.embers {
        e.cell = home(e.cell, e.at);
    }
    for s in &mut trails.sparks {
        s.cell = home(s.cell, s.at);
    }
    for c in &mut trails.chunks {
        c.cell = home(c.cell, c.at);
    }
}

/// Places the balls' chunks in `scene` at `now`, each a small copy of its ball's model ([`Chunk`]):
/// learns each rolling ball's model from the scene's instance carrying its object (not a posed
/// body's own mesh, which goes with it), steps the chunks, and adds, moves and removes their
/// instances, each seen through the rooms it reaches from its own ([`rehome`],
/// [`crate::cells::CellGraph::body_slot`]).
pub fn place(
    trails: &mut Trails,
    scene: &mut crate::scene::Scene,
    cells: &mut crate::cells::CellGraph,
    now: f64,
) {
    #[allow(clippy::cast_possible_truncation)] // a frame's seconds
    let dt = (now - trails.placed).clamp(0.0, LONGEST_STEP) as f32;
    trails.placed = now;
    let wanted: Vec<u32> = trails
        .balls
        .values()
        .filter(|b| !b.burst && b.object != 0 && !trails.meshes.contains_key(&b.object))
        .map(|b| b.object)
        .collect();
    if !wanted.is_empty() {
        let pinned: Vec<crate::scene::MeshId> = scene.pinned().collect();
        let found: Vec<(u32, crate::scene::MeshId)> = scene
            .dynamic_instances()
            .filter(|(_, i)| wanted.contains(&i.object) && !pinned.contains(&i.mesh))
            .map(|(_, i)| (i.object, i.mesh))
            .collect();
        for (object, mesh) in found {
            let (centre, radius) = scene.chain_sphere(mesh);
            if radius > 1e-3 {
                trails
                    .meshes
                    .entry(object)
                    .or_insert((mesh, centre, radius));
            }
        }
    }
    let meshes = &trails.meshes;
    trails.chunks.retain_mut(|c| {
        c.step(dt);
        let age = c.age(now);
        let Some(&(mesh, centre, radius)) = meshes.get(&c.object) else {
            if let Some(i) = c.instance.take() {
                scene.remove_instance(i);
            }
            return false;
        };
        if age >= 1.0 || scene.mesh(mesh).is_none() {
            if let Some(i) = c.instance.take() {
                scene.remove_instance(i);
            }
            return false;
        }
        let scale = c.size * Chunk::shown(age) / radius;
        let room = c.cell & crate::scene::CELL_BITS;
        let seen = (c.cell & !crate::scene::CELL_BITS)
            | if room == crate::cells::OUTSIDE {
                room
            } else {
                cells.body_slot(room, c.at, c.size.max_element())
            };
        let t = glam::Affine3A::from_scale_rotation_translation(
            scale,
            c.turn,
            c.at - c.turn * (scale * centre),
        );
        match c.instance {
            Some(i) => {
                scene.set_transform(i, t);
                scene.set_cell(i, seen);
            }
            None => {
                c.instance = scene
                    .add_dynamic(crate::scene::Instance::at(mesh, t, c.object, seen))
                    .ok();
            }
        }
        true
    });
    // Forget the models of the balls gone whose chunks are gone too.
    let (balls, chunks) = (&trails.balls, &trails.chunks);
    trails.meshes.retain(|o, _| {
        balls.values().any(|b| b.object == *o) || chunks.iter().any(|c| c.object == *o)
    });
}

/// The arcs `ball` throws this frame: one off its surface each [`ARC_EVERY`], now and then one
/// down to the floor, each with its own seed, relative to its middle.
fn arcs_of(ball: &Ball, now: f64) -> Vec<(u32, crate::bolts::Strike)> {
    let r = ball.radius;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // slots of time
    let slot = (now / ARC_EVERY).max(0.0) as u64;
    let s = crate::spell_lightning::arc_seed(ball.trail.wrapping_mul(0x9E37_79B9) | 1, slot);
    let c = colour(Element::Lightning);
    let strike = if slot.is_multiple_of(GROUND_EVERY) {
        // Down to the floor from its lower half, leaning out.
        let out = (direction(s) * Vec3::new(1.0, 1.0, 0.0)).normalize_or(Vec3::X);
        let from = (out * 0.7 - Vec3::Z * 0.7).normalize() * r;
        let dir = (out * 0.6 - Vec3::Z).normalize();
        crate::bolts::Strike::arc(s, from, dir, GROUND_REACH * r, c)
    } else {
        // Off its surface, out and along it.
        let out = direction(s);
        let along = direction(s ^ 0x5bd1_e995).cross(out).normalize_or(Vec3::X);
        let dir = (out + along * 0.9).normalize_or(out);
        let len = r * between(ARC_REACH, roll(s, 3));
        crate::bolts::Strike::arc(s, out * r * 0.97, dir, len, c)
    };
    vec![(s, strike)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_primitives::DataId;

    #[test]
    fn each_ball_rolls_its_own_element() {
        let ball = [DataId(SPHERE)];
        assert_eq!(element_of(&ball, Some(0x0300_094C)), Some(Element::Acid));
        assert_eq!(element_of(&ball, Some(0x0300_094D)), Some(Element::Fire));
        assert_eq!(element_of(&ball, Some(0x0300_094E)), Some(Element::Frost));
        assert_eq!(
            element_of(&ball, Some(0x0300_094F)),
            Some(Element::Lightning)
        );
        assert_eq!(
            element_of(&ball, None),
            None,
            "an unrolled ball (the thrown Ball of Fire)"
        );
        assert_eq!(element_of(&[DataId(0x0100_4906)], Some(0x0300_094E)), None);
        assert_eq!(
            element_of(&[DataId(SPHERE), DataId(SPHERE)], Some(0x0300_094E)),
            None
        );
    }

    /// A ball rolled at `speed` for `seconds` at 60 frames a second, then left.
    fn rolled(element: Element, speed: f32, seconds: f64) -> Trails {
        let mut t = Trails::default();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let frames = (seconds * 60.0).round() as u32;
        for k in 0..frames {
            let now = 100.0 + f64::from(k) / 60.0;
            #[allow(clippy::cast_possible_truncation)]
            let at = Vec3::new(speed * (now - 100.0) as f32, 0.0, 1.8);
            t.roll(7, element, at, 1.8, 0, now, Shows::WHOLE);
            t.step(now);
        }
        t
    }

    #[test]
    fn each_element_sheds_its_own_stuff() {
        let fire = rolled(Element::Fire, 4.0, 1.0);
        assert!(fire.puffs.len() > 4 && fire.puffs.iter().all(|p| p.kind == crate::puffs::SMOKE));
        assert!(fire.embers.len() > 40 && fire.embers.iter().all(|e| !e.cold));
        assert!(fire.sparks.len() > 20);
        let frost = rolled(Element::Frost, 4.0, 1.0);
        assert!(frost.puffs.len() > 8 && frost.puffs.iter().all(|p| p.kind == crate::puffs::FROST));
        assert!(frost.embers.len() > 30 && frost.embers.iter().all(|e| e.cold));
        assert!(frost.sparks.is_empty());
        let acid = rolled(Element::Acid, 4.0, 1.0);
        assert!(acid.puffs.len() > 8 && acid.puffs.iter().all(|p| p.kind == crate::puffs::ACID));
        assert!(acid.embers.is_empty() && acid.sparks.is_empty());
        let lightning = rolled(Element::Lightning, 4.0, 1.0);
        assert!(lightning.is_empty(), "lightning sheds nothing");
    }

    #[test]
    fn what_it_sheds_trails_behind_it() {
        for e in [Element::Fire, Element::Frost, Element::Acid] {
            let t = rolled(e, 4.0, 1.5);
            // The ball is at x 6 now.
            let mean = t.puffs.iter().map(|p| p.at.x).sum::<f32>() / t.puffs.len() as f32;
            assert!(mean < 4.5, "{e:?} trails: {mean}");
            assert!(t.puffs.iter().all(|p| p.at.z >= p.floor - 1e-4));
        }
    }

    #[test]
    fn a_bigger_ball_sheds_bigger_and_more() {
        let mut small = Trails::default();
        let mut large = Trails::default();
        for k in 0..60u32 {
            let now = f64::from(k) / 60.0;
            #[allow(clippy::cast_possible_truncation)]
            let x = 4.0 * now as f32;
            small.roll(
                1,
                Element::Acid,
                Vec3::new(x, 0.0, 0.9),
                0.9,
                0,
                now,
                Shows::WHOLE,
            );
            large.roll(
                1,
                Element::Acid,
                Vec3::new(x, 0.0, 1.8),
                1.8,
                0,
                now,
                Shows::WHOLE,
            );
        }
        assert!(large.puffs.len() > small.puffs.len() * 2);
        let widest = |t: &Trails| t.puffs.iter().map(|p| p.radius.1).fold(0.0, f32::max);
        assert!(widest(&large) > widest(&small) * 1.6);
    }

    #[test]
    fn a_ball_gone_sheds_no_more_and_its_trail_dies_away() {
        let mut t = rolled(Element::Fire, 4.0, 1.0);
        assert_eq!(t.balls(), 1);
        let (puffs, embers) = (t.puffs.len(), t.embers.len());
        // Unseen from here: it burst or was deleted.
        let mut now = 101.0;
        for _ in 0..30 {
            now += 1.0 / 60.0;
            t.step(now);
        }
        assert_eq!(t.balls(), 0, "forgotten");
        assert!(
            t.puffs.len() <= puffs && t.embers.len() < embers,
            "none shed since"
        );
        for _ in 0..(60 * 4) {
            now += 1.0 / 60.0;
            t.step(now);
        }
        assert!(t.is_empty(), "all died away within its longest life");
    }

    #[test]
    fn a_ball_dissolving_sheds_nothing_and_its_fire_dies_with_it() {
        let mut t = rolled(Element::Fire, 4.0, 1.0);
        let shed = (t.puffs.len(), t.embers.len(), t.sparks.len());
        let going = |whole| Shows {
            going: true,
            whole,
            ..Shows::WHOLE
        };
        let flames = t.flames.len();
        for (k, whole) in [0.9, 0.6, 0.3, 0.0].into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let now = 101.0 + k as f64 / 60.0;
            let at = Vec3::new(4.0 + 0.07 * k as f32, 0.0, 1.8);
            t.roll(7, Element::Fire, at, 1.8, 0, now, going(whole));
        }
        assert!(t.flames.len() == flames, "no more flames");
        assert!(t.puffs.len() <= shed.0 && t.embers.len() <= shed.1 && t.sparks.len() <= shed.2);
        let mut l = Trails::default();
        assert!(l
            .roll(9, Element::Lightning, Vec3::ZERO, 1.8, 0, 1.0, going(0.0))
            .arcs
            .is_empty());
    }

    #[test]
    fn the_fire_licks_up_off_it_and_trails_a_little() {
        let t = rolled(Element::Fire, 4.0, 1.0);
        assert!(t.flames.len() > 20 && t.flames.iter().all(|f| f.kind == FLAME));
        // The ball is at x 4, its middle 1.8 up; its flames ride its upper half, a little behind.
        let n = t.flames.len() as f32;
        let mean = t.flames.iter().fold(Vec3::ZERO, |m, f| m + f.at) / n;
        assert!(mean.z > 2.2 && mean.x < 4.0 && mean.x > 2.0, "{mean}");
        assert!(t.flames.iter().all(|f| f.life <= FLAME_LIFE.1 + 1e-4));
        let mut cold = Trails::default();
        let off = Shows {
            flames: false,
            ..Shows::WHOLE
        };
        cold.roll(3, Element::Fire, Vec3::ZERO, 1.8, 0, 1.0, off);
        cold.roll(3, Element::Fire, Vec3::X * 0.1, 1.8, 0, 1.1, off);
        assert!(cold.flames.is_empty());
    }

    #[test]
    fn lightning_arcs_off_its_surface_and_down_to_the_floor() {
        let mut t = Trails::default();
        let (mut off, mut down) = (0, 0);
        for k in 0..400u32 {
            let now = (f64::from(k) + 0.5) * ARC_EVERY;
            let ground = u64::from(k).is_multiple_of(GROUND_EVERY);
            for (_, s) in t
                .roll(5, Element::Lightning, Vec3::ZERO, 1.8, 0, now, Shows::WHOLE)
                .arcs
            {
                let (a, b) = s.chord;
                assert!((a.length() - 1.8).abs() < 0.2, "from its surface: {a}");
                if ground {
                    assert!(a.z < 0.0 && b.z < -1.8 * 1.5, "down to the floor: {b}");
                    down += 1;
                } else {
                    assert!(b.length() > a.length(), "out off it: {a} {b}");
                    off += 1;
                }
            }
        }
        assert!(off > 300 && down > 20, "{off} off it, {down} down");
    }

    #[test]
    fn a_ball_bursts_once_throwing_its_element_and_chunks_of_itself() {
        for e in [
            Element::Fire,
            Element::Frost,
            Element::Acid,
            Element::Lightning,
        ] {
            let mut t = Trails::default();
            let shows = Shows {
                object: 42,
                ..Shows::WHOLE
            };
            t.roll(7, e, Vec3::new(0.0, 0.0, 1.8), 1.8, 0, 100.0, shows);
            t.meshes
                .insert(42, (crate::scene::MeshId(1), Vec3::ZERO, 0.85));
            let before = (t.puffs.len(), t.embers.len(), t.sparks.len());
            assert!(t.burst(7, 100.1), "{e:?} bursts");
            assert!(!t.burst(7, 100.2), "{e:?} bursts once");
            assert!(!t.burst(8, 100.2), "an unknown ball does not");
            assert_eq!(t.bursts.len(), 1);
            assert_eq!(
                u32::try_from(t.chunks.len()).unwrap_or(0),
                CHUNKS,
                "{e:?} throws chunks of itself"
            );
            let (puffs, embers, sparks) = (
                t.puffs.len() - before.0,
                t.embers.len() - before.1,
                t.sparks.len() - before.2,
            );
            match e {
                Element::Fire => assert!(embers > 100 && sparks > 50 && puffs > 8),
                Element::Frost => {
                    assert!(embers > 100 && puffs > 8 && t.embers.iter().all(|m| m.cold));
                }
                Element::Acid => assert!(puffs > 8 && embers == 0 && sparks == 0),
                Element::Lightning => {
                    assert!(puffs + embers + sparks == 0);
                    let b = t.bursts[0];
                    assert!(
                        !b.arcs(100.15).is_empty() && b.arcs(100.6).is_empty(),
                        "it crackles out"
                    );
                }
            }
            if e != Element::Lightning {
                assert!(t.bursts[0].arcs(100.15).is_empty());
            }
        }
    }

    #[test]
    fn a_ball_with_no_model_seen_bursts_without_chunks() {
        let mut t = Trails::default();
        t.roll(7, Element::Acid, Vec3::ZERO, 1.8, 0, 1.0, Shows::WHOLE);
        assert!(t.burst(7, 1.1) && t.chunks.is_empty());
    }

    #[test]
    fn a_bursts_flash_swells_in_its_colour_and_dies_away() {
        let b = Burst {
            element: Element::Acid,
            at: Vec3::ZERO,
            radius: 1.8,
            born: 10.0,
            cell: 0,
            trail: 3,
        };
        let (r0, _, _, _) = b.flash(0.02);
        let (r1, c1, s1, l1) = b.flash(0.2);
        let (r2, c2, s2, l2) = b.flash(0.9);
        assert!(
            r0 < r1 && r1 < r2 && r0 >= 1.8 * 0.85,
            "it swells from the ball"
        );
        assert!(s1 > s2 && l1 > l2 && b.flash(1.0).2 == 0.0, "and dies away");
        assert!(c1.x < c1.y && c2.y > c2.x && c2.y > c2.z, "green");
        assert!((b.age(10.0 + f64::from(BURST_SECONDS)) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn a_chunk_falls_bounces_off_the_floor_and_shrinks_away() {
        let mut c = Chunk {
            at: Vec3::new(0.0, 0.0, 2.0),
            velocity: Vec3::new(4.0, 0.0, 5.0),
            turn: glam::Quat::IDENTITY,
            spin: Vec3::new(0.0, 6.0, 0.0),
            size: Vec3::splat(0.2),
            born: 0.0,
            life: 2.0,
            floor: 0.0,
            object: 1,
            cell: 0,
            instance: None,
        };
        let mut highest: f32 = 0.0;
        let mut bounced = false;
        for _ in 0..120 {
            let was = c.velocity.z;
            c.step(1.0 / 60.0);
            highest = highest.max(c.at.z);
            assert!(c.at.z >= 0.2 - 1e-4, "never through the floor");
            bounced |= was < 0.0 && c.velocity.z > 0.0;
        }
        assert!(highest > 3.0 && bounced && c.at.x > 2.0);
        assert!(
            c.turn.angle_between(glam::Quat::IDENTITY) > 0.1,
            "it tumbles"
        );
        assert!(Chunk::shown(0.5) == 1.0 && Chunk::shown(0.9) < 1.0 && Chunk::shown(1.0) == 0.0);
    }
}
