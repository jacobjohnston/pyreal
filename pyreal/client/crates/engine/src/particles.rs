//! Particles: the client's own emitters on the CPU, drawn as instanced cards turned to the eye.
//!
//! Nothing here simulates a particle. A placed object whose setup names a default script is a
//! host, a `pyreal-animation` [`MotionDriver`] set up from that setup, as the client's scene holds
//! a scripted static (`EmitterHost`): each frame its parts are placed, its scripts run (their
//! hooks start the emitters), and its [`pyreal_animation::particles::ParticleManager`] steps every
//! emitter by the retail rules (births from the shared `ran2` stream, closed-form paths, the
//! draw-distance gate). A spell's or a portal's emitter is the same: a script played on a host.
//!
//! What is drawn: each live particle is its emitter's graphics object (usually one quad) at the
//! particle's frame and uniform scale, turned to the eye as its degrade mode turns it (the
//! client's `calc_draw_frame`), with `1 - translucency` as its alpha, cut at its degrade level's
//! end. The particles are sorted far to near and handed to the GPU as one instance list; runs of
//! one picture become one instanced draw, merged by distance with the translucent objects.

use std::collections::HashMap;
use std::sync::Arc;

use glam::{Affine3A, Vec3, Vec4};
use pyreal_animation::data::AnimAssets;
use pyreal_animation::hooks::HookKind;
use pyreal_animation::MotionDriver;
use pyreal_dat::RetailDatStore;
use pyreal_primitives::num::math::{cosf, hypotf, sinf};
use pyreal_primitives::{DataId, Frame, ServerTime};

use crate::scene::{Draw, MeshId, PipelineKind};

/// The most particles drawn a frame.
pub const MAX_PARTICLES: usize = 32 << 10;
/// One particle's bytes on the GPU: its transform's rows, its material word (the turn's mode in
/// the top byte), its alpha (a glow's colour word), its cell and its flags (1: a lamp's light sprite,
/// its seed 1 when warm).
pub const PARTICLE_SIZE: u64 = 64;
/// The most cards drawn by their place in the particles' buffer (`particles.wgsl` `vs_card`), past
/// the particles; the corners each has there, and their bytes.
pub const MAX_CARDS: usize = 1 << 10;
pub const CARD_CORNERS: usize = 4;
/// A card's two triangles by its corners.
pub const CARD_INDICES: [u16; 6] = [0, 1, 2, 0, 2, 3];
/// The most cards one picture's draw is laid on: a longer mesh is drawn from the pools.
pub const CARD_PIECES: usize = 4;
pub const CARD_SIZE: u64 = 2 * PARTICLE_SIZE;
/// How far from the eye a host is stepped with its particles drawn, metres (the client's
/// particle degrade distance when its picture names none).
pub const DRAW_DISTANCE: f32 = 100.0;

/// One emitter picture: its mesh in the pools, how it turns to the eye, and how far (over its
/// scale) it is drawn.
#[derive(Debug, Clone)]
pub struct Sprite {
    pub mesh: MeshId,
    pub draws: Vec<Draw>,
    /// Each draw's cards in the particles' buffer ([`Particles::card_places`]), if any.
    pub cards: Vec<Option<(u32, u32)>>,
    pub mode: u32,
    /// Its near level's end over the particle's scale, metres; past it nothing is drawn.
    pub reach: f32,
    /// Its colour and shape, which say whether it draws smoke or mist ([`Look`]).
    pub tone: crate::lamps::Tone,
    /// Its half width, the mean colour of what shows of it, and whether it is long and thin: which
    /// say whether a creature's puffs are smoke or dust ([`crate::puffs::smoke_of`]) and its
    /// pictures lightning ([`crate::bolts`]).
    pub size: f32,
    pub colour: Vec3,
    pub slender: bool,
    /// Its picture's half width over the particle's scale, metres.
    pub half: f32,
    /// Its mesh's farthest point from the particle, over its scale, metres (a sky dome's is a
    /// kilometre): how far past the view's sides a particle may stand and still show.
    pub bound: f32,
    /// The colour of the flame it draws, if it is one ([`crate::body_fire`]).
    pub fire: Option<Vec3>,
    /// It pictures light, a ball or a star, which a creature's particle is drawn as ([`Look::Glow`]).
    pub glow: Option<crate::glow::Glow>,
    /// Its picture's alpha never falls to nought at its edge (a cloud's), so many of it show
    /// faint squares: the picture loses that floor and its card fades at its rim ([`soft_edge`]).
    pub soft: bool,
    /// It is a rod of light, drawn as a beam where its emitter holds it still ([`crate::beams`]).
    pub beam: Option<crate::beams::Beam>,
    /// The colour of the lightning it pictures, if it does ([`crate::bolts::lightning_picture`]).
    pub spark: Option<Vec3>,
}

impl Sprite {
    /// Whether any of its draws adds its light.
    #[must_use]
    pub fn additive(&self) -> bool {
        self.draws.iter().any(additive)
    }
}

/// A scripted or animated static: its driver, where it stands (render space), its cell slot and
/// object; an animated one's parts' instances (each its part's index), the clock its animation
/// last stepped at, and the turn its animation gives it a step (a gull wheeling round its spot).
pub struct Host {
    pub driver: MotionDriver,
    /// The setup it places (none for a script played at a frame).
    pub setup: DataId,
    pub frame: Frame,
    pub cell: u32,
    pub object: u32,
    pub animated: bool,
    pub instances: Vec<(usize, u32)>,
    pub stepped: Option<f64>,
    pub omega: pyreal_primitives::Vec3,
    /// Its fire is drawn as flames ([`crate::flames`]).
    pub flamed: bool,
    /// Its fire is a bed of retail's fire puffs, drawn as fire ([`Look::Fire`]).
    pub puffed: bool,
    /// Its bed of fire is a hearth's or a wreath's, drawn as a body of fire
    /// ([`crate::body_fire::hearth`], [`crate::body_fire::wreath`]) while flames are.
    pub hearth: bool,
    /// It holds nothing but retail's snowfall ([`is_snowfall`]): no longer stepped.
    pub quiet: bool,
    /// Its emitters are a waterfall's ([`crate::falls::is_fall`]): not stepped or drawn while falls
    /// are drawn.
    pub fall: bool,
    /// It is a shadow's ([`crate::body::shadow_parts`]): its eyes glow ([`is_eye`]).
    pub shadow: bool,
    /// The level faces of a basin's water on its parts ([`crate::fountains::pool_faces`]), where
    /// its jets land.
    pub pools: Vec<crate::fountains::PoolFace>,
    /// Where its own streams meet that water ([`crate::fountains::spills`]): rung there.
    pub spills: Vec<crate::fountains::Spill>,
    /// Where the streams of the pack model drawn for it leave, and how fast, in its own frame
    /// ([`crate::fountains::own_water`]): drawn in place of its jets.
    pub spouts: Vec<(glam::Vec3, glam::Vec3)>,
    /// The colour those streams lean toward ([`crate::fountains::hue_bits`]); 0 for clear.
    pub spout_hue: u32,
    /// Which of a lighthouse beacon's hosts it is, if it is one ([`crate::beacons::is_beacon`]).
    pub beacon: Option<u8>,
}

/// Where a placed setup stands, to the centimetre and a thousandth of a turn and of its scale: two
/// with one key are copies of each other ([`twin_key`]).
pub type TwinKey = [i32; 10];

/// A placed setup's [`TwinKey`] (none for a script played at a frame): copies of one setup in one
/// cell at one place, turned alike and as large, draw their volume once, laid over itself once for
/// each copy (`puffs.wgsl`'s `puff_copies`).
#[must_use]
pub fn twin_key(setup: DataId, cell: u32, frame: &Frame, scale: f32) -> Option<TwinKey> {
    if setup.0 == 0 {
        return None;
    }
    let q = |v: f32, k: f32| pyreal_primitives::num::to_i32((v * k).round()); // rounded metres and turns
    let (o, r) = (frame.origin, frame.rotation);
    // A turn and its negation turn alike.
    let s = if r.w < 0.0 { -1.0 } else { 1.0 };
    #[allow(clippy::cast_possible_wrap)] // compared, never read as numbers
    Some([
        setup.0 as i32,
        cell as i32,
        q(o.x, 100.0),
        q(o.y, 100.0),
        q(o.z, 100.0),
        q(r.w * s, 1000.0),
        q(r.x * s, 1000.0),
        q(r.y * s, 1000.0),
        q(r.z * s, 1000.0),
        q(scale, 1000.0),
    ])
}

/// The shortest step an animated static takes (the physics quantum's, less its tolerance) and the
/// longest gap it steps over rather than starting again.
const STEP_SHORTEST: f64 = 1.0 / 30.0 - 0.002;
const STEP_LONGEST: f64 = 2.0;

/// The seed the lava's bursts of sparks are drawn from ([`crate::lava::pop`]).
const SPARK_SEED: u32 = 0x1A7A_5EED;

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host")
            .field("origin", &self.frame.origin)
            .field("emitters", &self.driver.particles.len())
            .finish_non_exhaustive()
    }
}

/// How a particle is drawn: as its picture, as a billow of smoke ([`is_smoke`]) or as a bank of
/// mist ([`is_mist`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Picture,
    Smoke,
    Mist,
    /// Liquid ([`blob_of`]): water, or blood.
    Blob(u8),
    /// A body's vapour, one volume ([`crate::puffs`]): its kind.
    Puff(u8),
    /// A creature's light ([`crate::glow`]): its shape, a ball (0) or a star (1).
    Glow(u8),
    /// A frost elemental's snowflake (0) or glint of ice (1) ([`crate::rime`]), drawn as light.
    Flake(u8),
    /// A puff of a bed of fire (a brazier's, a pyre's): churning flame rising through it, hot
    /// while it is young and cooling to red as it ages.
    Fire,
    /// A speck of dust drawn into a portal ([`crate::gates`]): its look's word in its seed.
    Mote,
    /// A lighthouse beacon's part ([`crate::beacons`]): retail's pictures drawn as white light,
    /// its heart or its shaft.
    Beacon(u8),
    /// A crystal shard's sparkle ([`crate::sparks`]) as light in the crystal's colour (12 bits): a
    /// mote, or the haze about it.
    Spark {
        tint: u16,
        mote: bool,
    },
    /// A spell's flame's heat ([`crate::spell_fire`]): its core or an ember, a ball of light in
    /// its colour (12 bits) at its strength.
    Heat {
        tint: u16,
        strength: u8,
    },
    /// Haze bending what is behind it ([`crate::spell_haze`]): its kind (a ring, a shell, a void
    /// ball or a void shell). Drawn with the ice; its transform carries its centre, radius and axis.
    Haze {
        kind: u8,
    },
    /// A rod of light drawn as a beam ([`crate::beams`]).
    Beam,
    /// A panel of an armour spell's suit ([`crate::spell_armor`]): flat, in its colour (12 bits),
    /// whole or either half (`shape`), its edge flashing (`flash`, of 255), how solid (`solid`, of
    /// 15).
    Shard {
        tint: u16,
        shape: u8,
        flash: u8,
        solid: u8,
    },
    /// A veil of mist ([`is_veil`]): its pictures, added at retail's strength.
    Veil,
    /// A vital or weapon aura spell's spark ([`crate::spell_sigil`]): a shape of light in its
    /// colour (12 bits).
    Sigil {
        tint: u16,
        shape: u8,
        aura: bool,
    },
}

/// A spell's heat in `colour` at `strength` (0 to 1) ([`Look::Heat`]).
fn heat(colour: Vec3, strength: f32) -> Look {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to 255
    let strength = (strength.clamp(0.0, 1.0) * 255.0).round() as u8;
    Look::Heat {
        tint: crate::sparks::pack(colour),
        strength,
    }
}

/// A Candeth Keep pillar `h`'s glow ([`crate::pillar_glow`]) at `(clock, eye, detail)`: each
/// cap's deep blue pulse and its light, and its orb, flaring on its beat with a little light.
fn pillar_glow(
    h: &Host,
    group: u32,
    sprites: &HashMap<u32, Option<Sprite>>,
    (clock, eye, detail): (f64, Vec3, f32),
    drawn: &mut Vec<Drawn>,
    lamps: &mut Vec<crate::lamps::Lamp>,
) {
    use crate::pillar_glow as ck;
    let Some(Some(sprite)) = sprites.get(&ck::GLOW) else {
        return;
    };
    // Retail's glow's largest scale, if the pillar's script runs, which says how far it shows.
    let Some(scale) = h
        .driver
        .particles
        .iter()
        .find(|e| sprite_of(&e.info).0 == ck::GLOW)
        .map(|e| e.info.start_scale.max(e.info.final_scale))
    else {
        return;
    };
    let o = h.frame.origin;
    let seed = ck::seed_at(h.cell, Vec3::new(o.x, o.y, o.z));
    let place = crate::asset::object::object_affine(&h.frame, h.driver.scale);
    let colour = crate::spell_lightning::arc_colour(sprite.colour);
    let deep = ck::deep(sprite.colour);
    let pulse = ck::pulse(seed, clock);
    let ball = |at: Vec3, radius: f32, look: Look| Drawn {
        sprite: ck::GLOW,
        transform: Affine3A::from_scale_rotation_translation(
            Vec3::splat(radius),
            glam::Quat::IDENTITY,
            at,
        ),
        alpha: 1.0,
        cell: h.cell,
        distance: at.distance(eye),
        light: false,
        look,
        age: 0.0,
        seed,
        group,
    };
    let light = |at: Vec3, colour: Vec3, share: f32, falloff: f32| {
        let mut source = crate::glow::carried_source(colour, false);
        source.intensity *= share;
        source.falloff = falloff;
        crate::lamps::place(&source, &Affine3A::from_translation(at), h.cell, u32::MAX)
    };
    for (k, &cap) in (0u32..).zip(ck::caps(h.setup.0)) {
        let at = place.transform_point3(cap);
        if at.distance(eye) / scale > sprite.reach * detail {
            continue;
        }
        let pulsing = ck::PULSE_LEAST + (ck::PULSE_MOST - ck::PULSE_LEAST) * pulse;
        drawn.push(ball(at, scale * ck::PULSE_SIZE, heat(deep, pulsing)));
        lamps.push(light(
            at,
            deep,
            ck::PULSE_LAMP * (0.25 + 0.75 * pulse),
            ck::PULSE_FALLOFF,
        ));
        let f = ck::flare(seed, k, clock);
        let hum = ck::HUM + ck::FLARE * f;
        let tint = colour.lerp(Vec3::ONE, ck::FLARE_WHITE * f);
        let radius = scale * (ck::HUM_SIZE + ck::FLARE_SIZE * f);
        drawn.push(ball(at, radius, heat(tint, hum)));
        if f > 1e-3 {
            lamps.push(light(at, colour, ck::FLASH_LAMP * f, ck::FLASH_FALLOFF));
        }
    }
}

/// Whether a look is laid over what is behind it whatever its picture: mist and dust.
fn laid(look: Look) -> bool {
    matches!(look, Look::Mist | Look::Mote)
}

/// The sprites drawn as liquid, and which: the water golems' (0) and the blood golems' (1).
const BLOB_SPRITES: [(u32, u8); 2] = [(0x0100_1BBE, 0), (0x0100_3BA3, 1)];
/// The most balls of one body merged as one liquid.
pub const BLOB_RUN: usize = 255;
/// The mark of a body's second drawing, while it goes from marched to summed or back.
const EASED_GROUP: u32 = 0x4000_0000;
/// A steam ball's reach over its scale (`puffs.wgsl`'s `PUFF_SIZE`).
const PUFF_REACH: f32 = 0.85;

/// A blood ball's radius a unit of its particle's scale, as `blobs.wgsl`'s `BLOOD_SIZE`; any
/// other liquid's, as its `BLOB_SIZE`.
const BLOOD_SIZE: f32 = 0.28;
const BLOB_SIZE: f32 = 0.42;
/// An acid spell's, as `blobs.wgsl`'s `ACID_SIZE`.
const ACID_SIZE: f32 = 0.1;

/// A liquid ball's radius a unit of its particle's scale, by its kind.
fn ball_size(kind: u8) -> f32 {
    match kind {
        1 => BLOOD_SIZE,
        crate::spell_acid::KIND => ACID_SIZE,
        _ => BLOB_SIZE,
    }
}
/// Blood drips: each ball may start one a beat (seconds), one beat in `DRIP_ODDS`; a drop swells
/// under its ball for `DRIP_HANG` s, then falls; its radius, metres; at most this many at once.
const DRIP_BEAT: f64 = 0.8;
const DRIP_ODDS: u32 = 2;
const DRIP_HANG: f32 = 0.55;
const DRIP_RADIUS: [f32; 2] = [0.022, 0.04];
const DRIP_MOST: usize = 256;
const GRAVITY: f32 = 9.8;

/// A drop of blood dripping from a blood golem: hanging under its ball as it swells, then falling
/// until it reaches the body's feet.
#[derive(Debug, Clone, Copy)]
struct Drip {
    /// The ball it hangs from (its seed) and where under it (a share of its radius, x and y).
    ball: u32,
    under: [f32; 2],
    group: u32,
    cell: u32,
    at: Vec3,
    fall: f32,
    radius: f32,
    born: f64,
    floor: f32,
    hung: bool,
    /// Its liquid's kind and the picture its ball drew.
    kind: u8,
    sprite: u32,
}

/// A number from 0 to 1 dealt by `h`.
pub(crate) fn unit(h: u32) -> f32 {
    let mut x = h.wrapping_mul(0x9E37_79B9);
    x ^= x >> 16;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    #[allow(clippy::cast_precision_loss)] // 16 bits
    let u = (x >> 16) as f32 / 65535.0;
    u
}

/// The liquid an emitter's sprite `id` stands for, if it is drawn as liquid.
#[must_use]
pub fn blob_of(id: u32) -> Option<u8> {
    BLOB_SPRITES.iter().find(|b| b.0 == id).map(|b| b.1)
}

/// How many frames' vapour [`Particles::recent_vapour`] keeps.
pub const RECENT_FRAMES: usize = 4;

/// A run of vapour balls in the instance list: the first, how many, and its balls' mean distance.
pub type PuffRun = (u32, u32, f32);

/// One drawn particle, before it goes to the GPU.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drawn {
    /// Its picture (the emitter's graphics object id).
    pub sprite: u32,
    pub transform: Affine3A,
    pub alpha: f32,
    pub cell: u32,
    /// Distance from the eye, metres.
    pub distance: f32,
    /// One additive sprite standing for a lamp's light (drawn warm and flickering).
    pub light: bool,
    pub look: Look,
    /// How far through its life, 0 to 1, and a seed of its own.
    pub age: f32,
    pub seed: u32,
    /// The body or host it came from: liquid merges only with its own.
    pub group: u32,
}

/// One instanced draw of a run of particles with one picture, sorted with the translucent
/// objects by `distance`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Batch {
    pub draw: Draw,
    /// Its card's place in the particles' buffer ([`Particles::card_corners`]), if it has one.
    pub card: Option<u32>,
    pub first: u32,
    pub count: u32,
    pub distance: f32,
}

/// `batches` with those that nothing is drawn between joined, and where each one's instances were:
/// all whose cards are in the particles' buffer, and those of one mesh and one blend. The laid ones
/// keep their order; light added to light comes out the same in any. `between` is how far all else
/// that is drawn among them is, which goes before a batch no farther than itself.
#[must_use]
pub fn joined(batches: &[Batch], between: &mut [f32]) -> (Vec<Batch>, Vec<(u32, u32)>) {
    between.sort_unstable_by(|a, b| b.total_cmp(a));
    let mut out: Vec<Batch> = Vec::with_capacity(batches.len());
    let mut from = Vec::with_capacity(batches.len());
    // Those in the buffer first, then by mesh.
    let card = |b: &Batch| match b.card {
        Some(_) => (0, 0),
        None => (b.draw.first_index, b.draw.index_count),
    };
    let one = |a: &Batch, b: &Batch| match (a.card, b.card) {
        (Some(_), Some(_)) => true,
        (None, None) => card(a) == card(b) && additive(&a.draw) == additive(&b.draw),
        _ => false,
    };
    let (mut k, mut passed, mut first) = (0, 0, 0);
    let mut stretch: Vec<&Batch> = Vec::new();
    while k < batches.len() {
        let far = batches[k].distance;
        while between.get(passed).is_some_and(|d| *d >= far) {
            passed += 1;
        }
        let next = between.get(passed).copied().unwrap_or(f32::MIN);
        stretch.clear();
        stretch.push(&batches[k]);
        k += 1;
        while let Some(b) = batches.get(k).filter(|b| next < b.distance) {
            stretch.push(b);
            k += 1;
        }
        for light in stretch.chunk_by_mut(|a, b| additive(&a.draw) == additive(&b.draw)) {
            if additive(&light[0].draw) {
                light.sort_by_key(|b| (b.card.is_none(), card(b)));
            }
        }
        for (n, b) in stretch.iter().enumerate() {
            match out.last_mut().filter(|_| n > 0) {
                Some(last) if one(last, b) => last.count += b.count,
                _ => out.push(Batch {
                    first,
                    distance: far,
                    ..**b
                }),
            }
            from.push((b.first, b.count));
            first += b.count;
        }
    }
    (out, from)
}

/// Writes each batch's instances in `bytes` ([`Particles::bytes`]) their card's place and their
/// blend over their cell, of which the shader asks only whether there is one.
pub fn mark_cards(bytes: &mut [u8], batches: &[Batch]) {
    #[allow(clippy::cast_possible_truncation)] // 64
    let size = PARTICLE_SIZE as usize;
    for b in batches {
        let word = u32::from(additive(&b.draw)) << 1 | b.card.unwrap_or(0) << 2;
        for i in b.first as usize..(b.first + b.count) as usize {
            let at = i * size + CELL_AT;
            if let Some(w) = bytes.get_mut(at..at + 4) {
                let indoor = u32::from(*w != [0; 4]);
                w.copy_from_slice(&(word | indoor).to_le_bytes());
            }
        }
    }
}

/// Puts the batches' instances, first in `bytes`, in the order [`joined`] draws them.
pub fn move_joined(bytes: &mut [u8], moved: &[(u32, u32)]) {
    #[allow(clippy::cast_possible_truncation)] // 64
    let size = PARTICLE_SIZE as usize;
    let mut out = Vec::with_capacity(bytes.len());
    for &(first, count) in moved {
        let at = first as usize * size;
        out.extend_from_slice(&bytes[at..at + count as usize * size]);
    }
    bytes[..out.len()].copy_from_slice(&out);
}

/// Every host, every picture, and this frame's particles.
pub struct Particles {
    /// The dats as the animation code reads them; `None` leaves the world without particles.
    pub assets: Option<Arc<dyn AnimAssets>>,
    pub hosts: Vec<Host>,
    /// The emitters an art pack's ambience stands in for, which are not drawn.
    pub replaced: Vec<DataId>,
    /// Each emitter picture, by graphics object id (`None`: it draws nothing).
    // ORDER-OK: looked up by id, never iterated.
    pub sprites: HashMap<u32, Option<Sprite>>,
    /// The pictures' cards, by their corners' places and texture coordinates: pictures on one card
    /// are one draw ([`joined`]).
    // ORDER-OK: looked up, never iterated.
    pub cards: HashMap<Vec<u32>, u32>,
    /// The small cards' corners as the particles' buffer holds them, [`CARD_SIZE`] bytes each, and
    /// by a picture's first index the first of its cards there and how many it has.
    pub card_corners: Vec<u8>,
    // ORDER-OK: looked up, never iterated.
    pub card_places: HashMap<u32, (u32, u32)>,
    /// Whether particles are stepped and drawn.
    pub on: bool,
    /// Leave out the sprites that only stand for a lamp's light (the lamps light per pixel).
    pub skip_light_sprites: bool,
    /// The emitter pictures a flame stands for, left out of a flamed host while flames are drawn.
    // ORDER-OK: looked up by id, never iterated.
    pub flamed: std::collections::HashSet<u32>,
    /// The emitter pictures a bed of fire burns with, drawn as fire in a puffed host while flames
    /// are drawn.
    // ORDER-OK: looked up by id, never iterated.
    pub puffed: std::collections::HashSet<u32>,
    pub skip_flamed: bool,
    /// Last frame's: the particles drawn, their batches, and the live ones in all.
    pub drawn: Vec<Drawn>,
    pub batches: Vec<Batch>,
    pub live: usize,
    /// The GPU's particle list: each batch's particles (an index into `drawn`) with its material
    /// word (the material, the turn's mode in the top byte).
    pub instances: Vec<(usize, u32)>,
    /// Last frame's CPU time stepping the hosts and gathering the particles, ms.
    pub cpu_ms: f64,
    /// Whether smoke, mist and a creature's liquid, vapour, glow and frost are drawn as such
    /// ([`Look`]); off, every particle is its picture, as retail draws it. And the wind that drifts
    /// smoke (as [`crate::wind::wind`] gives it).
    pub smoke: bool,
    /// How vapour and liquid are drawn while `smoke` is on (Effects Method).
    pub method: crate::effects::Method,
    pub wind: Vec3,
    /// Whether portals are drawn as a tunnel's mouth with dust drawn into them ([`crate::gates`]); off,
    /// as retail draws their swirl. And the air the dust is in.
    pub portals: bool,
    /// How the object being gathered comes into view or goes ([`crate::appear`]): its particles'
    /// and lamps' share, and a portal's width.
    pub show: crate::appear::Show,
    /// The colour the object being gathered gives its smoke, fire and glow in place of their own
    /// (a brew's turning through the rainbow), if any.
    pub colour: Option<Vec3>,
    /// The object being gathered is lit by the pack's own lights, which stand in for the glow its
    /// particles carry.
    pub own_lights: bool,
    /// How much of the effects gathered from the next drivers shows, 0 to 1: their object's glow
    /// where its model wakes ([`crate::waking`]).
    pub glow: f32,
    /// The object the body being gathered is drawn as (its instances carry it), nought for none.
    pub object: u32,
    /// The object being gathered is out of view, its lights still lit: a thing the player holds,
    /// seen from their eyes.
    pub unseen: bool,
    /// Those colours by the body they were gathered for: this frame's so far, and those drawn.
    // ORDER-OK: looked up by body, never iterated.
    pub coloured: HashMap<u32, Vec3>,
    // ORDER-OK: looked up by body, never iterated.
    pub coloured_drawn: HashMap<u32, Vec3>,
    /// Whether the lighthouses' beacons are drawn as a magical white light ([`crate::beacons`]);
    /// off, as retail's added pictures.
    pub beacons: bool,
    /// Whether rods of light are drawn as beams that light what is round them ([`crate::beams`]),
    /// and Candeth Keep's pillars glow and pulse ([`crate::pillar_glow`]); off, as retail's faint rods and glow.
    pub beams: bool,
    /// Whether waterfalls are drawn as falling sheets of water ([`crate::falls`]); off, as
    /// retail's cards.
    pub falls: bool,
    /// How many times their own reach the falls are drawn ([`crate::falls::reach_scale`]).
    pub fall_scale: f32,
    /// Whether fountains' jets are drawn as streams of water ([`crate::fountains`]); off, as
    /// retail's bubbles.
    pub fountains: bool,
    pub air: crate::gates::Air,
    /// Each portal's colour as last drawn, by its default script, for the tunnel it leads into.
    // ORDER-OK: looked up by script, never iterated.
    pub portal_colours: HashMap<u32, Vec3>,
    /// What the pictures' reaches are scaled by: Object Detail's share, never under the game's.
    pub detail: f32,
    /// Particles of emitters the engine does not step (the client's own objects'), gathered for
    /// the next frame by [`Self::gather`]; drawn with the hosts' and emptied by the frame.
    pub external: Vec<Drawn>,
    /// The swirls worn as bodies gathered for the next frame ([`Self::gather`]), drawn as portals
    /// ([`crate::gates::stacked`]) and emptied by the frame.
    pub discs: Vec<crate::gates::Worn>,
    /// The jets of the client's fountains gathered for the next frame ([`Self::gather`]), drawn
    /// with the hosts' ([`crate::fountains::frame_jets`]) and emptied by the frame.
    pub body_jets: Vec<crate::fountains::BodyJets>,
    /// Bodies gathered since the last frame, which numbers each one's particles.
    pub gathered: u32,
    /// Who each of those with a volume is, by its number.
    // ORDER-OK: looked up by number, never iterated.
    pub bodies: HashMap<u32, u64>,
    /// The frame's view and projection where its crowds are held to a budget
    /// ([`crate::crowding`]); `None` draws every volume whole.
    pub crowd_view: Option<glam::Mat4>,
    pub crowd: crate::crowding::Crowd,
    /// The volumes (body and kind) drawn this frame in the summed pass in place of marched.
    // ORDER-OK: only looked up.
    pub eased: std::collections::HashSet<(u32, u8)>,
    /// The snow puffs gathered since the last frame, and how many flakes each sheds
    /// ([`crate::rime::shed`]).
    pub snow: (u32, f32),
    /// The liquid balls in the instance list: the first and how many ([`Look::Blob`]).
    pub blobs: (u32, u32),
    /// The heat hazes in the instance list, after the vapour: the first and how many
    /// ([`Look::Haze`]).
    pub hazes: (u32, u32),
    /// The vapour balls, after the liquid ([`Look::Puff`]).
    pub puffs: (u32, u32),
    /// Each run of vapour balls in `puffs` (first, how many) and how far its balls are on the
    /// whole, far to near, so it is drawn among the translucent in order.
    pub puff_runs: Vec<PuffRun>,
    /// The vapour balls' place in `drawn`, for [`Particles::vapour_bodies`].
    pub vapour: std::ops::Range<usize>,
    /// [`Particles::vapour_bodies`] of the last [`RECENT_FRAMES`] frames, newest last.
    pub recent_vapour: std::collections::VecDeque<Vec<(&'static str, u32, usize)>>,
    /// Lightning in a body's volume ([`crate::bolts`]): each strike by its particle's seed, kept
    /// for its own life, the strikes gathered since the last frame (body, where it stands, seed,
    /// brightness, cell, its lamp's share), the records that are no particle's (a strike's
    /// segments and lines: rows, alpha, cell, flags), the segments in the list, and this frame's
    /// strikes' lamps.
    // ORDER-OK: looked up by seed; a body's are sorted by seed before they are drawn.
    pub strikes: HashMap<u32, crate::bolts::Strike>,
    pub struck: Vec<(u32, Vec3, u32, f32, u32, f32)>,
    pub records: Vec<([f32; 12], f32, u32, u32)>,
    pub bolts: (u32, u32),
    pub flashes: Vec<crate::lamps::Lamp>,
    /// The fonts of energy's bursts gathered this frame, and their records ([`crate::surge`]).
    pub surges: crate::surge::Surges,
    /// Each body's volume run's material word this frame.
    // ORDER-OK: looked up by body, never iterated.
    pub run_words: HashMap<u32, u32>,
    /// Whether bodies of fire are drawn as fire, and those gathered for the next frame
    /// ([`crate::body_fire`]).
    pub fire_bodies: bool,
    /// Whether the lamps are lit (the renderer's): a Frost Bolt's clear star then glows with its
    /// own light from inside, and has no ball of light ([`crate::spell_frost`]).
    pub lamps_lit: bool,
    pub fires: Vec<crate::body_fire::BodyFire>,
    /// Spells' embers ([`crate::spell_fire::Ember`]), each with the picture whose card it is drawn
    /// on; the puffs that shed one (by seed) and when; and when they were last stepped.
    pub embers: Vec<crate::spell_fire::Ember>,
    pub shed: HashMap<u32, f64>,
    pub embers_at: f64,
    /// Whether sparks burst over the lava ([`crate::lava`]): while the lava is drawn live.
    pub lava: bool,
    /// The lava sheets, which [`crate::ooze::update`] keeps.
    pub lava_pools: Vec<crate::lava::Pool>,
    /// The sparks alive; the bursts so far and the next one's time; and when they were last
    /// stepped. Their picture is [`crate::lava::SPARK_PICTURE`], made ready while there is lava.
    pub sparks: Vec<crate::lava::Spark>,
    pub bursts: (u32, f64),
    pub sparks_at: f64,
    /// Each bolt's core as last gathered (by body) and when, which gives its speed.
    pub heads: HashMap<u32, (Vec3, f64)>,
    /// Each ring spell's wave as it last flew (by body), to fade its dressing out once it ends.
    pub waves: HashMap<u32, crate::spell_ring::Wave>,
    /// Whether spells are dressed with the enhanced looks: bolts' fire, frost, lightning, force and
    /// haze, ring spells' fronts and an Acid Stream's liquid and cloud ([`crate::spell_fire`] and the
    /// rest, [`Self::acid_bolts`]); off, they are retail's pictures.
    pub spells: bool,
    /// The Rolling Death balls seen lately and what they shed ([`crate::rolling_death`]).
    pub rolling: crate::rolling_death::Trails,
    /// The acid bolts' wakes ([`crate::spell_acid::Wakes`]).
    pub wakes: crate::spell_acid::Wakes,
    /// Whether a ring spell's waves are drawn as one spinning ring ([`crate::spell_ring::hoop`])
    /// in place of their bands; this frame's waves, and each wave's ring (by body) as last drawn.
    pub hoops: bool,
    pub pieces: Vec<crate::spell_ring::Piece>,
    pub rounds: HashMap<u32, crate::spell_ring::Round>,
    /// Strikes drawn as a ring, by body, and when last gathered: their trails stay left out.
    pub ringed: HashMap<u32, f64>,
    /// Whether Life Magic's armour and protection spells are drawn as a suit of armour
    /// ([`crate::spell_armor`]); off, as retail's shields and glints. And the suits being drawn, by body.
    pub armour: bool,
    // ORDER-OK: looked up by body, never iterated in order.
    pub suits: HashMap<u32, Vec<crate::spell_armor::Suit>>,
    /// Each body part's box (its graphics object's least and most corner), which a suit is fitted
    /// to ([`prepare_box`]); `None` for one that will not read.
    // ORDER-OK: looked up by graphics object, never iterated.
    pub part_boxes: HashMap<u32, Option<(Vec3, Vec3)>>,
    /// Suits already fitted, by body size.
    pub fitted: crate::spell_armor::Fitted,
    /// A spell's own dressing fades out as its piece ends ([`crate::appear::calming`]) and
    /// a ghost's particles fade at its end; off, they go at once as retail's do.
    pub fade_out: bool,
    /// The lamps the creatures gathered since the last frame carry, each where its light is
    /// ([`crate::glow`]); lit and emptied by the frame.
    pub glow_lamps: Vec<crate::lamps::Lamp>,
    /// Each body emitter's role ([`crate::roles`]).
    pub roles: crate::roles::Roles,
    /// The clock's seconds at the last step.
    pub clock: f64,
    /// Whether a lamp's halo that a body holds flickers ([`crate::glow::sway`]; Flame Flicker), set
    /// each frame from the renderer's.
    pub flicker: bool,
    /// Each palette's light colour, by palette id, which a crystal's sparkles take
    /// ([`crate::sparks`]); `None` for a palette of black or one that will not read.
    // ORDER-OK: looked up by palette, never iterated.
    pub tints: HashMap<u32, Option<Vec3>>,
    /// The blood dripping from blood golems.
    pub blood: Blood,
}

/// The clock at the last step and at the last drip, the blood dripping, and the feet of the
/// bodies gathered since the last frame that bleed (body number, height).
#[derive(Debug, Default)]
pub struct Blood {
    now: f64,
    dripped: f64,
    drips: Vec<Drip>,
    floors: Vec<(u32, f32)>,
}

impl std::fmt::Debug for Particles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Particles")
            .field("hosts", &self.hosts.len())
            .field("sprites", &self.sprites.len())
            .field("drawn", &self.drawn.len())
            .finish_non_exhaustive()
    }
}

impl Default for Particles {
    fn default() -> Self {
        Self {
            assets: None,
            hosts: Vec::new(),
            replaced: Vec::new(),
            sprites: HashMap::new(),
            cards: HashMap::new(),
            card_corners: Vec::new(),
            card_places: HashMap::new(),
            on: true,
            skip_light_sprites: false,
            flamed: std::collections::HashSet::new(),
            puffed: std::collections::HashSet::new(),
            skip_flamed: false,
            drawn: Vec::new(),
            batches: Vec::new(),
            live: 0,
            instances: Vec::new(),
            cpu_ms: 0.0,
            smoke: true,
            method: crate::effects::Method::default(),
            wind: Vec3::ZERO,
            portals: true,
            show: crate::appear::Show::Whole,
            colour: None,
            own_lights: false,
            glow: 1.0,
            object: 0,
            unseen: false,
            coloured: HashMap::new(),
            coloured_drawn: HashMap::new(),
            beacons: true,
            beams: true,
            falls: true,
            fall_scale: 1.0,
            fountains: false,
            air: crate::gates::Air::default(),
            portal_colours: HashMap::new(),
            detail: 1.0,
            external: Vec::new(),
            discs: Vec::new(),
            body_jets: Vec::new(),
            gathered: 0,
            bodies: HashMap::new(),
            crowd_view: None,
            crowd: crate::crowding::Crowd::default(),
            eased: std::collections::HashSet::new(),
            snow: (0, crate::rime::FLAKES as f32),
            blobs: (0, 0),
            hazes: (0, 0),
            puffs: (0, 0),
            puff_runs: Vec::new(),
            vapour: 0..0,
            recent_vapour: std::collections::VecDeque::new(),
            strikes: HashMap::new(),
            struck: Vec::new(),
            records: Vec::new(),
            bolts: (0, 0),
            surges: crate::surge::Surges::default(),
            flashes: Vec::new(),
            run_words: HashMap::new(),
            fire_bodies: true,
            lamps_lit: true,
            fires: Vec::new(),
            embers: Vec::new(),
            shed: HashMap::new(),
            embers_at: 0.0,
            lava: false,
            lava_pools: Vec::new(),
            sparks: Vec::new(),
            bursts: (0, 0.0),
            sparks_at: 0.0,
            heads: HashMap::new(),
            waves: HashMap::new(),
            spells: true,
            rolling: crate::rolling_death::Trails::default(),
            wakes: crate::spell_acid::Wakes::default(),
            hoops: true,
            pieces: Vec::new(),
            rounds: HashMap::new(),
            ringed: HashMap::new(),
            armour: true,
            suits: HashMap::new(),
            part_boxes: HashMap::new(),
            fitted: crate::spell_armor::Fitted::default(),
            fade_out: true,
            glow_lamps: Vec::new(),
            tints: HashMap::new(),
            roles: crate::roles::Roles::new(),
            clock: 0.0,
            flicker: true,
            blood: Blood::default(),
        }
    }
}

/// The emitter pictures script `id` can start, following the scripts it calls, a few deep.
#[must_use]
pub fn script_sprites(assets: &dyn AnimAssets, id: DataId) -> Vec<DataId> {
    let mut out = Vec::new();
    let mut todo = vec![(id, 0u32)];
    while let Some((s, depth)) = todo.pop() {
        let Some(script) = assets.script(s) else {
            continue;
        };
        for step in &script.steps {
            match &step.hook.kind {
                HookKind::CreateParticle(c) | HookKind::CreateBlockingParticle(c) => {
                    if let Some(e) = assets.emitter_info(c.emitter_info_id) {
                        out.push(sprite_of(&e));
                    }
                }
                HookKind::CallPes(p) if depth < 3 => todo.push((p.pes, depth + 1)),
                _ => {}
            }
        }
    }
    out.extend(ring_pictures(out.clone()));
    out.sort_by_key(|d| d.0);
    out.dedup();
    out
}

/// The pictures a ring spell's waves among `pictures` draw besides their bands
/// ([`crate::spell_ring::pictures`]).
fn ring_pictures(pictures: impl IntoIterator<Item = DataId>) -> Vec<DataId> {
    let ids: Vec<u32> = pictures.into_iter().map(|d| d.0).collect();
    crate::spell_ring::pictures(&ids)
        .into_iter()
        .map(DataId)
        .collect()
}

/// Whether an emitter shows one additive sprite standing for something's light: at most two
/// particles that hold their size and strength, where fire and smoke are many that grow and fade
/// (the client's scene leaves these out when lamps light per pixel).
#[must_use]
pub fn is_light_sprite(e: &pyreal_animation::data::ParticleEmitterInfo) -> bool {
    e.max_particles <= 2
        && (e.start_scale - e.final_scale).abs() < 0.5
        && (e.start_trans - e.final_trans).abs() < 0.02
}

/// How many times its picture a shadow's eyes glow, carried in the particle's alpha.
pub const EYE_GLOW: f32 = 3.0;

/// Whether a shadow's emitter shows its eyes: a steady, small additive sprite riding one of its
/// parts.
#[must_use]
pub fn is_eye(e: &pyreal_animation::particles::ParticleEmitter, additive: bool) -> bool {
    additive
        && is_light_sprite(&e.info)
        && e.info.is_parent_local != 0
        && e.part_index != pyreal_animation::particles::NO_PART
        && e.info.start_scale <= 0.25
}

/// Whether an emitter of a grey sprite makes smoke: a standing stream of particles that rise,
/// grow and fade over a few seconds (a chimney's, a fire's), drawn as lit billows.
#[must_use]
pub fn is_smoke(e: &pyreal_animation::data::ParticleEmitterInfo) -> bool {
    let rise = e.a.z * e.max_a + e.b.z * e.max_b + e.c.z * e.max_c;
    e.total_particles <= 0
        && e.total_seconds <= 0.0
        && e.max_particles >= 4
        && e.lifespan >= 2.0
        && e.final_scale > e.start_scale * 1.2
        && e.final_trans > e.start_trans
        && rise > 0.0
}

/// Whether an emitter is retail's standing snowfall: endless, born metres over its host and
/// falling fast. The weather draws the snow when it snows ([`crate::weather`]), so these are not
/// drawn.
#[must_use]
pub fn is_snowfall(e: &pyreal_animation::data::ParticleEmitterInfo) -> bool {
    let fall = e.a.z * e.max_a + e.b.z * e.max_b + e.c.z * e.max_c;
    e.total_particles <= 0
        && e.total_seconds <= 0.0
        && e.offset_dir.z > 0.9
        && e.max_offset >= 8.0
        && fall <= -2.0
}

/// Whether an emitter of a grey sheet lying flat makes ground mist: a standing patch of particles
/// that spread wide over a few seconds, drawn as a lit bank of mist.
#[must_use]
pub fn is_mist(e: &pyreal_animation::data::ParticleEmitterInfo) -> bool {
    e.total_particles <= 0
        && e.total_seconds <= 0.0
        && e.max_particles >= 4
        && e.lifespan >= 2.0
        && e.start_scale.max(e.final_scale) >= 2.0
}

/// Whether an emitter of a grey picture that adds its light makes a veil of mist: a standing stream
/// of wide puffs ([`is_mist`]) not lying flat, that spread and fade as they age (a dungeon's mist
/// 0x3200013A).
#[must_use]
pub fn is_veil(
    tone: crate::lamps::Tone,
    additive: bool,
    e: &pyreal_animation::data::ParticleEmitterInfo,
) -> bool {
    tone.grey
        && !tone.flat
        && additive
        && is_mist(e)
        && e.final_scale >= e.start_scale
        && e.final_trans > e.start_trans
}

/// Whether a placed object's emitter of picture `gfx` is drawn as a veil ([`is_veil`]) and not
/// as a volume ([`crate::puffs::placed_kind`]).
#[must_use]
pub fn placed_veil(
    store: &RetailDatStore,
    gfx: DataId,
    e: &pyreal_animation::data::ParticleEmitterInfo,
) -> bool {
    let additive =
        crate::lamps::decode::<pyreal_assets::GfxObj>(store, pyreal_dat::DbType::GfxObj, gfx)
            .is_some_and(|g| {
                g.surfaces.iter().any(|s| {
                    crate::lamps::decode::<pyreal_assets::Surface>(
                        store,
                        pyreal_dat::DbType::Surface,
                        *s,
                    )
                    .is_some_and(|s| s.surface_type & 0x1_0000 != 0)
                })
            });
    crate::puffs::placed_kind(store, gfx, e).is_none()
        && is_veil(crate::lamps::tone(store, gfx), additive, e)
}

/// The share of a veil's puff's life over which it fades in, and what its strength is raised by
/// so that it is as thick over its life as retail's, born whole and thinning (the mean of
/// `(1 - t)` over the mean of `(1 - t)` faded in).
const VEIL_RISE: f32 = 0.3;
const VEIL_GAIN: f32 = 0.5 / (0.5 - VEIL_RISE * 0.5 + VEIL_RISE * VEIL_RISE * 0.15);

/// How much of a veil's puff is drawn at `age` (0 to 1 of its life): none at its birth, rising
/// over [`VEIL_RISE`] of its life, so a wide puff does not appear in a frame.
#[must_use]
pub fn veil_rise(age: f32) -> f32 {
    let x = (age / VEIL_RISE).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x) * VEIL_GAIN
}

/// The flag bit a veil's particle carries (its seed's top bit, `particles.wgsl`'s `VEIL`).
const VEIL_FLAG: u32 = 1 << 29;

/// How an emitter's particles are drawn, smoke and mist being on (`shaped`).
#[must_use]
pub fn look_of(
    sprite: &Sprite,
    e: &pyreal_animation::data::ParticleEmitterInfo,
    shaped: bool,
) -> Look {
    let t = sprite.tone;
    if !shaped {
        Look::Picture
    } else if let Some(k) = crate::puffs::kind_of(sprite, e) {
        // A crystal's cold stars stay retail's pictures ([`crate::lobes::pictured`]).
        if crate::lobes::pictured(k) {
            Look::Picture
        } else {
            Look::Puff(k)
        }
    } else if (t.grey || t.cool) && t.flat && sprite.mode < 2 && is_mist(e) {
        Look::Mist
    } else if t.grey && !sprite.additive() && is_smoke(e) {
        Look::Smoke
    } else if is_veil(t, sprite.additive(), e) && sprite.fire.is_none() {
        Look::Veil
    } else {
        Look::Picture
    }
}

/// How far the wind carries smoke a second of its age, metres per unit of breeze; and how much
/// larger a billow is drawn than its particle at its birth and its death (its edge is soft, and
/// it spreads as it rises).
const SMOKE_DRIFT: f32 = 0.45;
const SMOKE_GROW: [f32; 2] = [1.0, 1.9];

/// A live particle's place, scale and age as smoke drifts it: carried downwind by more the older
/// it is, so the plume bends.
fn smoke_of(p: &pyreal_animation::particles::Particle, wind: Vec3) -> (Vec3, f32, f32) {
    #[allow(clippy::cast_possible_truncation)] // seconds of a particle's life
    let (age, life) = (p.lifetime as f32, p.lifespan.max(1e-3) as f32);
    let t = (age / life).clamp(0.0, 1.0);
    let drift = Vec3::new(wind.x, wind.y, 0.0) * SMOKE_DRIFT * age * (0.4 + 0.6 * t);
    (
        drift,
        p.scale * (SMOKE_GROW[0] + (SMOKE_GROW[1] - SMOKE_GROW[0]) * t),
        t,
    )
}

/// A live particle's transform and age (0 to 1) as `look` draws it: smoke drifted and spread
/// ([`smoke_of`]); mist a ball of the sheet's reach at its place, which the shader turns to the
/// eye; and its offset from where its emitter put it.
fn shape(
    look: Look,
    p: &pyreal_animation::particles::Particle,
    wind: Vec3,
) -> (Affine3A, f32, Vec3) {
    #[allow(clippy::cast_possible_truncation)] // a particle's share of its life
    let t = (p.lifetime / p.lifespan.max(1e-3)).clamp(0.0, 1.0) as f32;
    match look {
        Look::Picture => (affine(&p.frame, p.scale), 0.0, Vec3::ZERO),
        Look::Glow(_)
        | Look::Veil
        | Look::Flake(_)
        | Look::Fire
        | Look::Beacon(_)
        | Look::Spark { .. }
        | Look::Heat { .. }
        | Look::Haze { .. }
        | Look::Beam
        | Look::Shard { .. } => (affine(&p.frame, p.scale), t, Vec3::ZERO),
        Look::Sigil { aura, shape, .. } => {
            let k = if shape == crate::spell_sigil::Shape::Picture as u8 {
                crate::spell_marks::GROW
            } else if shape == crate::spell_sigil::Shape::Void as u8 {
                crate::spell_sigil::VOID_SCALE
            } else if aura {
                crate::spell_sigil::AURA_SCALE
            } else {
                crate::spell_sigil::SCALE
            };
            (affine(&p.frame, p.scale * k), t, Vec3::ZERO)
        }
        Look::Smoke => {
            let (drift, scale, age) = smoke_of(p, wind);
            let mut a = affine(&p.frame, scale);
            a.translation += glam::Vec3A::from(drift);
            (a, age, drift)
        }
        Look::Mist | Look::Blob(_) | Look::Puff(_) | Look::Mote => {
            let o = p.frame.origin;
            let reach = if look == Look::Puff(crate::puffs::SNOW) {
                crate::puffs::SNOW_REACH
            } else {
                1.0
            };
            let a = Affine3A::from_scale_rotation_translation(
                Vec3::splat(p.scale * reach),
                glam::Quat::IDENTITY,
                Vec3::new(o.x, o.y, o.z),
            );
            (a, t, Vec3::ZERO)
        }
    }
}

/// A fire puff's alpha word: its picture's colour (linear, brightest channel one), a byte each.
fn fire_word(colour: Vec3) -> u32 {
    let c = colour.max(Vec3::ZERO) / colour.max_element().max(1e-4);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to 255
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    byte(c.x) | byte(c.y) << 8 | byte(c.z) << 16
}

/// A stable seed for a particle, from what it was dealt at birth (an endless emitter re-bases
/// `birthtime` every update, so that cannot be used).
pub(crate) fn seed_of(p: &pyreal_animation::particles::Particle) -> u32 {
    #[allow(clippy::cast_possible_truncation)] // a hash of the birth's draws
    let life = (p.lifespan.to_bits() ^ (p.lifespan.to_bits() >> 32)) as u32;
    let mut h = 0x811C_9DC5u32;
    for w in [
        p.a.x.to_bits(),
        p.a.y.to_bits(),
        p.a.z.to_bits(),
        p.offset.x.to_bits(),
        p.offset.y.to_bits(),
        p.start_scale.to_bits(),
        p.final_scale.to_bits(),
        life,
    ] {
        h = (h ^ w).wrapping_mul(0x0100_0193);
        h ^= h >> 15;
    }
    h & 0x7_FFFF
}

/// The graphics object an emitter draws its particles with.
#[must_use]
pub fn sprite_of(e: &pyreal_animation::data::ParticleEmitterInfo) -> DataId {
    if e.hw_gfxobj_id.0 != 0 {
        e.hw_gfxobj_id
    } else {
        e.gfxobj_id
    }
}

/// Marks a puff's transform with where its body stands, `at` (its noise is laid out from there, so
/// it moves with the body and holds still while it stands): the offset from the puff, in the
/// entries a ball's transform leaves empty. `x_axis.y`, also empty, holds its emitter's largest
/// puff (its scale), which steam's noise is sized by.
fn anchor(t: &mut Affine3A, at: Vec3) {
    let o = at - Vec3::from(t.translation);
    t.matrix3.y_axis.x = o.x;
    t.matrix3.z_axis.x = o.y;
    t.matrix3.z_axis.y = o.z;
}

/// Where emitter `e` of `driver` stands and the axis its particles turn about (its frame's
/// forward): the part it hangs from, or the object itself.
pub(crate) fn whirl(
    driver: &MotionDriver,
    e: &pyreal_animation::particles::ParticleEmitter,
) -> (Vec3, Vec3) {
    let parent = driver
        .part_array
        .parts
        .get(e.part_index as usize)
        .filter(|_| e.part_index != pyreal_animation::particles::NO_PART)
        .map_or_else(|| driver.particle_parent_frame(), |p| p.pos);
    let t = crate::asset::object::frame_affine(&parent)
        * crate::asset::object::frame_affine(&e.parent_offset);
    (
        Vec3::from(t.translation),
        Vec3::from(t.matrix3.y_axis).normalize_or(Vec3::Y),
    )
}

/// A frame as a transform (its rotation and origin), scaled uniformly by `s`.
fn affine(f: &Frame, s: f32) -> Affine3A {
    crate::asset::object::frame_affine(f) * Affine3A::from_scale(Vec3::splat(s))
}

impl Particles {
    /// Last frame's marched vapour bodies' balls by kind and picture, most first: what a device
    /// loss in the translucent pass was drawing (`acid`, `steam`, `smoke` and the rest).
    #[must_use]
    pub fn vapour_bodies(&self) -> Vec<(&'static str, u32, usize)> {
        const KINDS: [&str; 14] = crate::puffs::KIND_NAMES;
        let mut seen: Vec<(&'static str, u32, usize)> = Vec::new();
        for d in self.drawn.get(self.vapour.clone()).unwrap_or_default() {
            let Look::Puff(k) = d.look else { continue };
            let kind = KINDS.get(usize::from(k)).copied().unwrap_or("other");
            match seen.iter_mut().find(|s| s.0 == kind && s.1 == d.sprite) {
                Some(s) => s.2 += 1,
                None => seen.push((kind, d.sprite, 1)),
            }
        }
        seen.sort_by_key(|s| std::cmp::Reverse(s.2));
        seen
    }

    /// The last [`RECENT_FRAMES`] frames' [`Self::vapour_bodies`] together, each kind and picture
    /// at the most balls any of them drew, most first: a loss's GPU frame can trail the CPU's.
    #[must_use]
    pub fn recent_vapour_bodies(&self) -> Vec<(&'static str, u32, usize)> {
        let mut seen: Vec<(&'static str, u32, usize)> = Vec::new();
        for &(kind, sprite, n) in self.recent_vapour.iter().flatten() {
            match seen.iter_mut().find(|s| s.0 == kind && s.1 == sprite) {
                Some(s) => s.2 = s.2.max(n),
                None => seen.push((kind, sprite, n)),
            }
        }
        seen.sort_by_key(|s| std::cmp::Reverse(s.2));
        seen
    }

    /// Run `run`'s kind, picture and balls, for a draw's label.
    #[must_use]
    pub fn run_label(&self, run: PuffRun) -> String {
        let kind = crate::puffs::KIND_NAMES
            .get(usize::from(self.run_kind(run)))
            .copied()
            .unwrap_or("other");
        let sprite = self
            .instances
            .get(run.0 as usize)
            .and_then(|&(i, _)| self.drawn.get(i))
            .map_or(0, |d| d.sprite);
        format!("vapor {kind} {sprite:#010X} x{}", run.1)
    }

    /// A host for setup `setup` at `frame` (render space) and `scale`, in cell slot `cell`, a part
    /// of object `object`: when its setup names a default script. Whether one was made.
    pub fn spawn(
        &mut self,
        setup: DataId,
        frame: Frame,
        scale: f32,
        cell: u32,
        object: u32,
    ) -> bool {
        self.host(setup, frame, scale, cell, object, false)
    }

    /// [`Self::spawn`] for a setup with no script or animation too, its parts placed once and
    /// never stepped: a wall fountain whose stream rings its basin.
    pub fn hold(
        &mut self,
        setup: DataId,
        frame: Frame,
        scale: f32,
        cell: u32,
        object: u32,
    ) -> bool {
        self.host(setup, frame, scale, cell, object, true)
    }

    fn host(
        &mut self,
        setup: DataId,
        frame: Frame,
        scale: f32,
        cell: u32,
        object: u32,
        bare: bool,
    ) -> bool {
        let Some(assets) = self.assets.clone() else {
            return false;
        };
        if pyreal_dat::divine_type(setup) != Some(pyreal_dat::DbType::Setup) {
            return false;
        }
        let Some(data) = assets.setup(setup) else {
            return false;
        };
        let animated = data.default_animation.is_some();
        let still = data.default_script.is_none() && !animated;
        if still && !bare {
            return false;
        }
        let mut driver = MotionDriver::new(assets);
        if !driver.set_setup(data) {
            return false;
        }
        if (scale - 1.0).abs() > 1e-6 {
            driver.scale = scale;
            driver
                .part_array
                .set_scale_internal(pyreal_primitives::Vec3::new(scale, scale, scale));
        }
        driver.env.in_cell = true;
        driver.env.position = pyreal_primitives::Position::new(pyreal_primitives::CellId(0), frame);
        driver.update_parts(&frame);
        self.hosts.push(Host {
            driver,
            setup,
            frame,
            cell,
            object,
            animated,
            instances: Vec::new(),
            stepped: None,
            omega: pyreal_primitives::Vec3::ZERO,
            flamed: false,
            puffed: false,
            hearth: false,
            quiet: still,
            fall: false,
            shadow: false,
            pools: Vec::new(),
            spills: Vec::new(),
            spouts: Vec::new(),
            spout_hue: 0,
            beacon: None,
        });
        true
    }

    /// A host with no setup at `frame` playing script `script` (a spell's, a portal's): its
    /// emitters hang off the frame. Whether the script would play.
    pub fn play(&mut self, script: DataId, frame: Frame, cell: u32) -> bool {
        let Some(assets) = self.assets.clone() else {
            return false;
        };
        let mut driver = MotionDriver::new(assets);
        driver.env.in_cell = true;
        driver.env.position = pyreal_primitives::Position::new(pyreal_primitives::CellId(0), frame);
        driver.update_parts(&frame);
        if !driver.play_script_internal(script) {
            return false;
        }
        self.hosts.push(Host {
            driver,
            setup: DataId(0),
            frame,
            cell,
            object: u32::MAX,
            animated: false,
            instances: Vec::new(),
            stepped: None,
            omega: pyreal_primitives::Vec3::ZERO,
            flamed: false,
            puffed: false,
            hearth: false,
            quiet: false,
            fall: false,
            shadow: false,
            pools: Vec::new(),
            spills: Vec::new(),
            spouts: Vec::new(),
            spout_hue: 0,
            beacon: None,
        });
        true
    }

    /// The pictures setup `setup`'s default script can start (its meshes are wanted before the
    /// script runs).
    #[must_use]
    pub fn setup_sprites(&self, setup: DataId) -> Vec<DataId> {
        let Some(assets) = self.assets.as_deref() else {
            return Vec::new();
        };
        assets
            .setup(setup)
            .and_then(|s| s.default_script)
            .map_or_else(Vec::new, |s| script_sprites(assets, s))
    }

    /// Steps every host to `now` (seconds on the game's clock) as the client steps a scripted
    /// static: its parts placed, its scripts run, its emitters stepped (drawn within their
    /// distance of `eye`), its ramps advanced; the events it raised are dropped.
    pub fn step(&mut self, now: f64, eye: Vec3) {
        let started = std::time::Instant::now();
        self.clock = now;
        self.blood.now = now;
        for h in &mut self.hosts {
            if h.quiet || self.falls && h.fall {
                continue;
            }
            h.driver.cur_time = ServerTime(now);
            // An animated static's default animation steps with the world's quantum, turning by
            // its spin a step (the old scene's `EmitterHost::animate`).
            let mut advanced = false;
            if h.animated {
                match h.stepped {
                    Some(last) if now - last >= STEP_SHORTEST => {
                        if now - last <= STEP_LONGEST {
                            let _ =
                                pyreal_primitives::MotionSource::advance(&mut h.driver, now - last);
                            pyreal_primitives::frame::grotate(&mut h.frame, h.omega);
                            h.driver.env.position.frame = h.frame;
                            advanced = true;
                        }
                        h.stepped = Some(now);
                    }
                    Some(_) => {}
                    None => h.stepped = Some(now),
                }
            }
            h.driver.update_parts(&h.frame);
            if advanced {
                pyreal_primitives::MotionSource::process_hooks(&mut h.driver);
            }
            h.driver.update_scripts();
            let o = h.frame.origin;
            let far = Vec3::new(o.x, o.y, o.z).distance(eye);
            let reach = reach_of(&self.sprites, &h.driver, self.detail);
            h.driver.update_particles(far <= reach);
            h.driver.update_fp_hooks();
            for e in h.driver.take_events() {
                if let pyreal_animation::AnimEvent::SetOmega(axis) = e {
                    h.omega = axis;
                }
            }
            let _ = h.driver.take_effects();
            h.quiet = !h.animated
                && !h.driver.particles.is_empty()
                && h.driver.particles.iter().all(|e| is_snowfall(&e.info));
            h.fall = !h.animated && h.beacon.is_none() && crate::falls::is_fall(&h.driver);
        }
        self.cpu_ms = started.elapsed().as_secs_f64() * 1e3;
    }

    /// Moves the animated statics' part instances to where their animations put them.
    pub fn pose(&self, scene: &mut crate::scene::Scene) {
        for h in self.hosts.iter().filter(|h| !h.instances.is_empty()) {
            for &(k, id) in &h.instances {
                if let Some(p) = h.driver.part_array.parts.get(k) {
                    scene.set_transform(id, crate::body::part_affine(&p.pos, p.gfxobj_scale));
                }
            }
        }
    }

    /// The particle half of a moving object's tick, which the client's own step leaves to the
    /// presentation: its emitters stepped, drawn within their reach of `eye`, the object standing
    /// at `at` (a portal's swirl).
    pub fn step_object(&self, driver: &mut MotionDriver, at: Vec3, eye: Vec3) {
        let draw = at.distance(eye) <= self.reach(driver);
        driver.update_particles(draw);
    }

    /// How far from the eye `driver`'s emitters are stepped and drawn: the widest of their
    /// pictures' reaches.
    #[must_use]
    pub fn reach(&self, driver: &MotionDriver) -> f32 {
        reach_of(&self.sprites, driver, self.detail)
    }

    /// Notes portal `g`'s colour, `driver`'s.
    fn note_portal(&mut self, driver: &MotionDriver, g: &crate::gates::Gate) {
        if let Some(script) = crate::gates::script_of(driver) {
            self.portal_colours.insert(script, g.colour);
        }
    }

    /// The swirl `driver` wears that is drawn as a portal, its own model left out.
    #[must_use]
    pub fn disc(&self, driver: &MotionDriver) -> Option<crate::gates::Disc> {
        (self.on && self.portals)
            .then(|| crate::gates::disc_of(driver))
            .flatten()
    }

    /// Notes the swirl `driver` wears for the next frame's portals.
    fn note_disc(&mut self, driver: &MotionDriver, cell: u32, offset: Vec3) {
        let Some(mut disc) = self.disc(driver) else {
            return;
        };
        let look = crate::gates::look_of(&*driver.assets, DataId(disc.script), |id| {
            self.sprites
                .get(&id)
                .map(|s| s.as_ref().map(|s| (s.colour, s.half)))
        });
        disc.centre += offset;
        self.discs.extend(look.map(|look| crate::gates::Worn {
            disc,
            look,
            cell,
            width: self.show.width(),
            shown: self.show.shown() * self.glow * disc.seen,
            light: self.show.light() * self.glow * disc.seen,
        }));
    }

    /// The portals the gathered swirls make, seen from `eye`, and their lamps.
    fn stand_discs(&mut self, eye: Vec3) {
        for (g, w) in crate::gates::stacked(std::mem::take(&mut self.discs)) {
            let (clock, air, group) = (self.clock, self.air, self.gathered);
            self.external.extend(crate::gates::drawn(
                &g, w.cell, eye, clock, air, w.shown, group,
            ));
            let lit = w.lit();
            if lit > 0.0 {
                self.glow_lamps.push(crate::gates::lamp(&g, w.cell, lit));
            }
            self.gathered += 1;
        }
    }

    /// Draws portal `g` of the client's own outdoors in the next frame, `shown` of it, with its
    /// lamp; nothing where portals are drawn as retail's.
    pub fn stand_gate(&mut self, g: &crate::gates::Gate, cell: u32, eye: Vec3, shown: f32) {
        if !self.on || !self.portals || shown <= 0.0 {
            return;
        }
        let (clock, air, group) = (self.clock, self.air, self.gathered);
        self.external
            .extend(crate::gates::drawn(g, cell, eye, clock, air, shown, group));
        let mut lamp = crate::gates::lamp(g, cell, 1.0);
        crate::appear::dim(&mut lamp, shown);
        self.glow_lamps.push(lamp);
        self.gathered += 1;
    }

    /// The colour of a portal of `setup` as last drawn, if one has been.
    #[must_use]
    pub fn portal_colour(&self, setup: u32) -> Option<Vec3> {
        let setup = self.assets.as_ref()?.setup(DataId(setup))?;
        self.portal_colours.get(&setup.default_script?.0).copied()
    }

    /// The pictures of `driver`'s emitters (and a portal's script's) that are not ready to draw
    /// ([`prepare_sprite`]).
    #[must_use]
    pub fn missing_sprites(&self, driver: &MotionDriver) -> Vec<DataId> {
        let mut out: Vec<DataId> = driver
            .particles
            .iter()
            .map(|e| sprite_of(&e.info))
            .chain(crate::gates::pictures(driver))
            .chain(ring_pictures(
                driver.particles.iter().map(|e| sprite_of(&e.info)),
            ))
            .chain(
                crate::rolling_death::element(driver)
                    .filter(|_| self.spells)
                    .map_or(&[][..], crate::rolling_death::pictures)
                    .iter()
                    .map(|&g| DataId(g)),
            )
            .filter(|g| !self.sprites.contains_key(&g.0))
            .collect();
        out.sort_by_key(|g| g.0);
        out.dedup();
        out
    }

    /// The graphics objects of `driver`'s parts whose boxes an armour spell cast on it is fitted
    /// to and are not yet read ([`prepare_box`]); none while it has no such cast.
    #[must_use]
    pub fn missing_boxes(&self, driver: &MotionDriver) -> Vec<DataId> {
        let cast = self.spells
            && self.armour
            && driver.particles.iter().any(|e| {
                let id = sprite_of(&e.info).0;
                crate::spell_armor::sign(id, &e.info).is_some()
            });
        if !cast {
            return Vec::new();
        }
        let mut out: Vec<DataId> = driver
            .part_array
            .parts
            .iter()
            .map(|p| p.gfxobj_id)
            .filter(|g| g.0 != 0 && !self.part_boxes.contains_key(&g.0))
            .collect();
        out.sort_by_key(|g| g.0);
        out.dedup();
        out
    }

    /// The palette whose colour `driver`'s sparkles take, when it is a crystal shard and the
    /// colour is not yet read ([`prepare_tint`]).
    #[must_use]
    pub fn missing_tint(&self, driver: &MotionDriver) -> Option<DataId> {
        if !crate::sparks::crystal(driver) {
            return None;
        }
        crate::sparks::palette(driver).filter(|p| !self.tints.contains_key(&p.0))
    }

    /// The colour of `driver`'s light when it is a crystal shard whose palette's colour is read
    /// and its sparkles are drawn as light ([`crate::sparks`]).
    #[must_use]
    pub fn crystal_tint(&self, driver: &MotionDriver) -> Option<Vec3> {
        if !self.smoke || !crate::sparks::crystal(driver) {
            return None;
        }
        let p = crate::sparks::palette(driver)?;
        self.tints.get(&p.0).copied().flatten()
    }

    /// Drops what [`Self::gather`] gathered for a frame that isn't drawn (the world behind portal
    /// space), so it isn't piled into the next one.
    pub fn forget_gathered(&mut self) {
        self.external.clear();
        self.discs.clear();
        self.glow_lamps.clear();
        self.fires.clear();
        self.body_jets.clear();
        self.pieces.clear();
        self.struck.clear();
        self.coloured.clear();
        self.gathered = 0;
    }

    /// Adds the live particles of `driver`'s emitters, which the client steps, to the next
    /// frame's: each moved by `offset` into render space and seen through cell slot `cell`; a
    /// `shadow`'s eyes glow. Each emitter is drawn as its role says ([`crate::roles`]): its fire
    /// with the body's fire, its lightning as strikes in the body's volume. A `held` thing's light
    /// carries a held thing's lamp ([`crate::glow::HELD_INTENSITY`]). A fountain's jets (its setup's
    /// basin water, `pools`) are drawn as water, as a placed fountain's are.
    /// What it adds shows as much as [`Self::show`] says.
    #[allow(clippy::too_many_arguments)]
    pub fn gather(
        &mut self,
        driver: &MotionDriver,
        cell: u32,
        offset: Vec3,
        eye: Vec3,
        shadow: bool,
        held: bool,
        pools: &crate::fountains::Pools,
    ) {
        let (drawn, lamps, pieces, fires) = (
            self.external.len(),
            self.glow_lamps.len(),
            self.pieces.len(),
            self.fires.len(),
        );
        // ORDER-OK: only looked up.
        let struck: Option<std::collections::HashSet<u32>> =
            self.unseen.then(|| self.strikes.keys().copied().collect());
        let (jets, embers) = (self.body_jets.len(), self.embers.len());
        self.note_disc(driver, cell, offset);
        self.gather_whole(driver, cell, offset, eye, shadow, held, pools);
        if let Some(struck) = struck {
            // Only its lamps are kept.
            self.external.truncate(drawn);
            self.pieces.truncate(pieces);
            self.fires.truncate(fires);
            self.body_jets.truncate(jets);
            self.embers.truncate(embers);
            let body = std::ptr::from_ref(driver) as usize;
            self.strikes
                .retain(|k, s| struck.contains(k) && s.body != body);
        }
        let (shown, light) = (self.show.shown() * self.glow, self.show.light() * self.glow);
        if shown < 1.0 {
            for d in &mut self.external[drawn..] {
                d.alpha *= shown;
                // A mote's alpha rides in its word ([`crate::gates::mote_word`]).
                if d.look == Look::Mote {
                    d.seed = crate::gates::faded_mote_word(d.seed, shown);
                }
            }
            for p in &mut self.pieces[pieces..] {
                p.shows *= shown;
            }
        }
        if light < 1.0 {
            for l in &mut self.glow_lamps[lamps..] {
                crate::appear::dim(l, light);
            }
        }
        if self.own_lights {
            self.glow_lamps.truncate(lamps);
            for f in &mut self.fires[fires..] {
                f.unlit = true;
            }
        }
        if let Some(c) = self.colour {
            for d in &self.external[drawn..] {
                self.coloured.insert(d.group, c);
            }
            for f in &mut self.fires[fires..] {
                f.colour = crate::pack::flame_of(c);
            }
            for l in &mut self.glow_lamps[lamps..] {
                l.colour = c;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn gather_whole(
        &mut self,
        driver: &MotionDriver,
        cell: u32,
        offset: Vec3,
        eye: Vec3,
        shadow: bool,
        held: bool,
        pools: &crate::fountains::Pools,
    ) {
        use crate::roles::Role;
        // A portal is drawn as a tunnel's mouth, its swirl's particles left out; else as retail's swirl.
        let portal = crate::gates::is_portal(driver);
        let gate = portal
            .then(|| crate::gates::gate_of(driver, &self.sprites, offset))
            .flatten();
        if let Some(mut g) = gate {
            self.note_portal(driver, &g);
            g.radius *= self.show.width();
            if self.portals {
                let shown = crate::gates::shown(g.centre.distance(eye), self.reach(driver));
                let (clock, air, group) = (self.clock, self.air, self.gathered);
                self.external
                    .extend(crate::gates::drawn(&g, cell, eye, clock, air, shown, group));
                if shown > 0.0 {
                    self.glow_lamps.push(crate::gates::lamp(&g, cell, shown));
                }
                self.gathered += 1;
                return;
            }
        }
        let jets = self
            .fountains
            .then(|| crate::fountains::body_jets(driver, pools, cell, offset))
            .flatten();
        let jetted = jets.is_some();
        self.body_jets.extend(jets);
        // A ring spell's wave keeps retail's bubbles where its bolt's launch plays on it
        // ([`crate::spell_ring::keeps_bubbles`]).
        let ring = crate::spell_ring::on_ring(driver.particles.iter().map(|e| &*e.info));
        #[allow(clippy::cast_possible_truncation)] // a body's seed
        let seed = std::ptr::from_ref(driver) as usize as u32;
        self.bodies
            .insert(self.gathered, std::ptr::from_ref(driver) as usize as u64);
        let ringed = self.hoops && self.ringed.contains_key(&seed);
        if ringed {
            self.ringed.insert(seed, self.clock);
        }
        // A fountain's jets drawn as water have no other role: no cards, no fire, no lamp.
        // An armour spell's suit stands in for its retail pictures ([`crate::spell_armor`]).
        let dressed = if self.spells && self.armour {
            self.spell_armor(driver, cell, offset, eye)
        } else {
            Vec::new()
        };
        // Asheron's spirits are figures of light ([`crate::glow::SPIRIT`]).
        let spirit = self.smoke && crate::glow::spirit(driver);
        // A Syrup Elemental's sprites give way to its liquid ([`crate::syrup`]).
        let syrup = self.smoke && crate::syrup::is_syrup(driver);
        let roles: Vec<Option<Role>> = driver
            .particles
            .iter()
            .enumerate()
            .map(|(k, e)| {
                if jetted && crate::fountains::drawn_for(driver, &e.info)
                    || crate::eye_glow::stands_for(driver, e)
                    || dressed.get(k).copied().unwrap_or(false)
                    || syrup && sprite_of(&e.info).0 == crate::syrup::DROP
                    // A Frost Bolt's snowflakes are drawn as ice ([`Self::spell_frost`]).
                    || self.spells && crate::spell_frost::flakes(sprite_of(&e.info).0, &e.info)
                {
                    None
                } else if self.smoke
                    && self.hoops
                    && crate::spell_ring::streamed_band(sprite_of(&e.info).0, &e.info)
                {
                    // A ring's band is drawn round its cast's ring ([`Self::hoops`]).
                    None
                } else if self.smoke
                    && ringed
                    && crate::spell_ring::strike(sprite_of(&e.info).0, &e.info).is_some()
                {
                    None
                } else {
                    self.role(e)
                        .map(|r| crate::spell_ring::keeps_bubbles(r, ring))
                        .map(|r| match r {
                            Role::Picture
                                if spirit
                                    && sprite_of(&e.info).0 == crate::glow::SPIRIT_PICTURE =>
                            {
                                Role::Glow(crate::glow::GlowKind::Ball as u8)
                            }
                            r => r,
                        })
                }
            })
            .collect();
        let solid = crate::puffs::solid_body(driver);
        let wrapped = self.fire_bodies && crate::roles::wrapped(driver, &roles);
        // A molten body's fire is its glowing cracks: its flames are left out.
        if self.fire_bodies && !wrapped && !crate::body_fire::molten_core(driver) {
            let burning = driver
                .particles
                .iter()
                .zip(&roles)
                .filter_map(|(e, r)| match r {
                    Some(Role::Fire(c)) => Some((e, *c)),
                    _ => None,
                });
            if let Some(f) = crate::body_fire::gather(driver, burning, offset, cell) {
                self.fires.push(f);
            }
        }
        if self.spells {
            self.spell_fire(driver, cell, offset, eye);
        }
        let a = driver.particle_parent_frame().origin;
        let stands = Vec3::new(a.x, a.y, a.z) + offset;
        if self.spells {
            self.spell_lightning(driver, cell, offset, eye, stands);
            self.spell_haze(driver, cell, offset, eye);
            self.spell_frost(driver, cell, offset, eye);
            self.spell_force(driver, cell, offset, eye, stands);
            self.spell_ring(driver, cell, eye, stands);
            self.rolling_death(driver, cell, eye, stands);
        }
        let pictured = |r: Role| solid && r == Role::Volume(crate::puffs::SNOW);
        // A body with a volume has lightning in it ([`crate::bolts`]).
        let clouded = self.smoke
            && roles
                .iter()
                .flatten()
                .any(|&r| matches!(r, Role::Volume(_)) && !pictured(r));
        // A frost elemental's sparkles are glints in its snow: they light nothing round it.
        let snowy = self.smoke
            && roles
                .iter()
                .any(|r| matches!(r, Some(Role::Volume(crate::puffs::SNOW))));
        let body = std::ptr::from_ref(driver) as usize;
        // A crystal shard's sparkles are light in its own colour.
        let tint = self.crystal_tint(driver).map(crate::sparks::pack);
        // The creature's lamps, its light's and its acid's: where each is, weighed by its
        // emitters, and its colour.
        let mut lamps = [(Vec3::ZERO, Vec3::ZERO, 0.0f32); 2];
        // How much its lamp's halo sways now, which its light on what is round it follows.
        let mut halo_sways = 1.0;
        // The sparks and flames a solid body wears: where they are, and their colour.
        let mut sparks = (Vec::new(), Vec3::ZERO);
        // Where the sparks it wears are now, for the arcs between them.
        let mut worn: Vec<Vec3> = Vec::new();
        for ((e, role), slot) in driver.particles.iter().zip(&roles).zip(0u32..) {
            let id = sprite_of(&e.info).0;
            let (Some(role), Some(Some(sprite))) = (*role, self.sprites.get(&id)) else {
                continue;
            };
            let flame = match role {
                Role::Fire(c) if wrapped => Some(c),
                _ => None,
            };
            let shaped = self.smoke && !pictured(role) && flame.is_none();
            let role = match role {
                Role::Fire(_) if wrapped => Role::Picture,
                Role::Fire(_) if self.fire_bodies => continue,
                Role::Fire(_) => crate::roles::lone(sprite, &e.info),
                Role::Bolt if !clouded => crate::roles::lone(sprite, &e.info),
                Role::Volume(_) if !shaped => Role::Picture,
                Role::Blob(crate::spell_acid::KIND) if !self.acid_bolts() => Role::Picture,
                r => r,
            };
            // An acid spell's stream is its wake: puffs of its cloud it sheds along its path
            // ([`crate::spell_acid::Wakes`]), drawn once a frame ([`Self::acid_wakes`]).
            if role == Role::Blob(crate::spell_acid::KIND)
                && !portal
                && crate::spell_acid::stream(id, &e.info)
            {
                if !e.stopped {
                    let o = e.object_origin;
                    self.wakes.shed(
                        seed,
                        Vec3::new(o.x, o.y, o.z) + offset,
                        self.clock,
                        cell,
                        crate::spell_acid::reach(e.info.start_scale),
                        e.info.start_scale * sprite.reach,
                    );
                }
                continue;
            }
            if role == Role::Bolt {
                let now = self.clock;
                for p in e.live() {
                    let seed = seed_of(p);
                    if self.strikes.contains_key(&seed) {
                        continue;
                    }
                    if self.strikes.len() >= crate::bolts::MOST
                        || self.strikes.values().filter(|s| s.body == body).count()
                            >= crate::bolts::BODY_MOST
                    {
                        break;
                    }
                    #[allow(clippy::cast_possible_truncation)] // seconds of a particle's life
                    let life = (p.lifespan as f32).max(crate::bolts::STRIKE_LEAST);
                    let born = now - p.lifetime + f64::from(crate::bolts::delay(seed));
                    if now - born >= f64::from(life) {
                        continue;
                    }
                    let o = p.frame.origin;
                    let at = Vec3::new(o.x, o.y, o.z) + offset - stands;
                    let len = e.info.start_scale * sprite.size * 2.0;
                    let mut s = crate::bolts::Strike::grow(seed, at, len, sprite.colour);
                    (s.born, s.life, s.body) = (born, life, body);
                    // As strong as its picture is drawn at its birth (a golem's crackle faint).
                    s.strength = (1.0 - e.info.start_trans).clamp(0.0, 1.0);
                    self.strikes.insert(seed, s);
                }
                continue;
            }
            // A font of energy lights round it, and its bursts are drawn as arcs of light
            // ([`crate::surge`]).
            if crate::surge::is_picture(id) && crate::surge::is_surge(&e.info) {
                let size = (sprite.reach * self.detail, sprite.half, sprite.bound);
                let body = (driver, cell, offset);
                let arcs = self.smoke && self.surges.picture.is_some();
                let seen = arcs && !self.unseen;
                crate::surge::gather(body, e, size, (eye, &[]), seen, &mut self.surges);
                if arcs {
                    continue;
                }
            }
            let spark = crate::roles::spark(sprite, &e.info).filter(|_| solid && self.smoke);
            if let Some(c) = flame.or(spark).filter(|_| !e.stopped) {
                let o = e.object_origin;
                sparks.0.push(Vec3::new(o.x, o.y, o.z) + offset);
                sparks.1 += c;
            }
            if self.spells && spark.is_some() && !e.stopped {
                worn.extend(e.live().map(|p| {
                    let o = p.frame.origin;
                    Vec3::new(o.x, o.y, o.z) + offset - stands
                }));
            }
            let eyes = shadow && is_eye(e, sprite.additive());
            let (light, glow) = if eyes {
                (false, EYE_GLOW)
            } else {
                (role == Role::Light, 1.0)
            };
            if self.skip_light_sprites && light {
                continue;
            }
            // A vital or weapon aura spell's spark is a sigil of light ([`crate::spell_sigil`]).
            let sigil = (self.spells && !portal)
                .then(|| crate::spell_sigil::sigil(id, &e.info))
                .flatten();
            // An aura's sign, where the client knows which spell played its script: newest first.
            let sigil = sigil.and_then(|g| {
                if !g.aura {
                    return Some(g);
                }
                let known = driver
                    .intensities
                    .iter()
                    .rev()
                    .filter_map(|&(_, _, m)| {
                        m.checked_sub(pyreal_world_data::effect_numbering::MARK_AURA)
                    })
                    .find_map(|a| crate::spell_sigil::aura_shape(a, id));
                match known {
                    Some(Some(shape)) => Some(crate::spell_sigil::Sigil { shape, ..g }),
                    Some(None) => None,
                    None => Some(g),
                }
            });
            // A Dirty Fighting mark is its picture lit as a sigil ([`crate::spell_marks`]).
            let dirty = (self.spells && !portal)
                .then(|| crate::spell_marks::mark(id))
                .flatten();
            let look = match role {
                _ if portal || !self.smoke && dirty.is_none() && sigil.is_none() => Look::Picture,
                _ if dirty.is_some() => Look::Sigil {
                    tint: crate::sparks::pack(crate::spell_marks::LIGHT),
                    shape: crate::spell_marks::SHAPE as u8,
                    aura: false,
                },
                _ if sigil.is_some() => sigil.map_or(Look::Picture, |g| Look::Sigil {
                    tint: crate::sparks::pack(g.colour),
                    shape: g.shape as u8,
                    aura: g.aura,
                }),
                Role::Blob(b) => Look::Blob(b),
                Role::Volume(k) => Look::Puff(k),
                Role::Glow(g) if !eyes => Look::Glow(g),
                Role::Beam if self.beams => Look::Beam,
                _ => look_of(sprite, &e.info, shaped && !crate::surge::is_picture(id)),
            };
            let look = match (tint, crate::sparks::mote(id)) {
                (Some(tint), Some(mote)) => Look::Spark { tint, mote },
                _ => look,
            };
            // A creature's smoke or dust ([`crate::puffs::smoke_of`]) is thinned and swelled.
            let smoke = matches!(look, Look::Puff(k) if (crate::puffs::SMOKE..crate::puffs::HAZE).contains(&k));
            let stride = crate::puffs::stride(&e.info);
            let carried = match look {
                // A spirit's light is its glow alone: retail's spirit lights nothing.
                Look::Glow(_) if !snowy && id != crate::glow::SPIRIT_PICTURE => {
                    sprite.glow.filter(|g| !g.glint()).map(|g| (0, g.colour))
                }
                // A void wisp swallows light and sheds none.
                Look::Sigil { shape, .. } if shape == crate::spell_sigil::Shape::Void as u8 => None,
                Look::Spark { tint, .. } | Look::Sigil { tint, .. } => {
                    Some((0, crate::sparks::unpack(tint)))
                }
                Look::Puff(crate::puffs::ACID) => Some((1, sprite.colour)),
                _ => None,
            };
            // A lamp's halo sways as firelight ([`crate::glow::halo`]).
            let sways = if self.flicker
                && matches!(look, Look::Glow(_))
                && crate::glow::halo(sprite.glow.as_ref(), &e.info)
                && crate::glow::lamp(driver, |e| {
                    self.sprites.get(&sprite_of(e).0)?.as_ref()?.glow
                }) {
                let light = crate::body_fire::seed_of(driver) ^ slot.wrapping_mul(0x9E37_79B9);
                halo_sways = crate::glow::sway(light, self.clock);
                halo_sways
            } else {
                1.0
            };
            if let Some((k, colour)) = carried {
                // An emitter still emitting holds its lamp steady between particles (a Virindi's
                // twinkles); a stopped one's lasts while its particles show.
                let shows: f32 = if e.stopped || e.degraded_out {
                    e.live()
                        .map(|p| (1.0 - p.translucency).clamp(0.0, 1.0) * p.scale)
                        .sum()
                } else {
                    1.0
                };
                let o = e.object_origin;
                let l = &mut lamps[k];
                l.0 += Vec3::new(o.x, o.y, o.z) * shows;
                l.1 += colour * shows;
                l.2 += shows;
            }
            for p in e.live() {
                if p.translucency >= 1.0 || p.scale <= 0.0 {
                    continue;
                }
                let seed = seed_of(p);
                if smoke && !seed.is_multiple_of(stride) {
                    continue;
                }
                if matches!(look, Look::Sigil { aura: true, .. })
                    && !seed.is_multiple_of(crate::spell_sigil::AURA_KEEP)
                {
                    continue;
                }
                if matches!(look, Look::Sigil { shape, .. } if shape == crate::spell_sigil::Shape::Void as u8)
                    && !seed.is_multiple_of(crate::spell_sigil::VOID_KEEP)
                {
                    continue;
                }
                let o = p.frame.origin;
                let (mut transform, age, drift) = shape(look, p, self.wind);
                let at = Vec3::new(o.x, o.y, o.z) + offset + drift;
                let distance = at.distance(eye);
                // A crown's stream shows whole or not at all, not its shrunk old puffs first.
                let seen = if look == Look::Puff(crate::puffs::CROWN) {
                    e.info.start_scale
                } else {
                    p.scale
                };
                if distance / seen > sprite.reach * self.detail {
                    continue;
                }
                transform.translation += glam::Vec3A::from(offset);
                // Dirty Fighting's mark floats above its target, larger ([`crate::spell_marks`]).
                if let Some(k) = dirty {
                    let b = driver.particle_parent_frame().origin;
                    let height = driver.part_array.setup.as_ref().map_or(1.8, |s| s.height)
                        * driver.part_array.scale.z;
                    let base = Vec3::new(b.x, b.y, b.z) + offset;
                    // Side by side with the others showing over the same target.
                    let mut shown: Vec<usize> = driver
                        .particles
                        .iter()
                        .filter(|o| o.live().next().is_some())
                        .filter_map(|o| crate::spell_marks::mark(sprite_of(&o.info).0))
                        .collect();
                    shown.sort_unstable();
                    shown.dedup();
                    let slot = shown.iter().position(|&m| m == k).unwrap_or(0);
                    transform.translation =
                        crate::spell_marks::place(slot, shown.len(), base, height, eye).into();
                }
                let mut alpha = (1.0 - p.translucency).clamp(0.0, 1.0) * glow;
                // A glow retail never fades keeps one strength ([`crate::glow::even`]).
                let even = matches!(look, Look::Glow(_)) && crate::glow::even(&e.info);
                let age = if even { 0.0 } else { age };
                if even {
                    alpha *= crate::glow::HELD * sways;
                }
                // A beam's strength, and its light along it ([`crate::beams`]).
                if let (Look::Beam, Some(b)) = (look, sprite.beam) {
                    alpha = crate::beams::strength(alpha, 1.0 - e.info.start_trans);
                    let axis = Vec3::from(transform.matrix3.x_axis) * b.half;
                    let mid = Vec3::from(transform.translation);
                    self.glow_lamps.extend(crate::beams::lamp(
                        mid - axis,
                        mid + axis,
                        b.colour,
                        alpha,
                        cell,
                    ));
                }
                #[allow(clippy::cast_possible_truncation)] // a particle's first second
                let age = if look == Look::Beam {
                    (p.lifetime as f32).clamp(0.0, 1.0)
                } else {
                    age
                };
                if smoke {
                    let grown = sprite.size * crate::puffs::stride_reach(stride);
                    transform.matrix3 *= grown;
                    transform.matrix3.y_axis.z = e.info.start_scale.max(e.info.final_scale) * grown;
                    alpha *= crate::puffs::smoke_swell(age);
                }
                // A crown's puffs are balls that meet along their stream, spreading as they rise.
                if look == Look::Puff(crate::puffs::CROWN) {
                    let half = e.info.start_scale * sprite.size;
                    let (reach, keep) = crate::puffs::crown_ball(half, age);
                    transform.matrix3 =
                        glam::Mat3A::from_diagonal(Vec3::splat(reach / crate::puffs::PUFF_SIZE));
                    transform.matrix3.y_axis.z =
                        crate::puffs::crown_ball(half, 1.0).0 / crate::puffs::PUFF_SIZE;
                    alpha *= keep;
                }
                if look == Look::Veil {
                    alpha = (alpha * veil_rise(age)).min(1.0);
                }
                // A vital spell's sigil grows solid as it comes in, or thins as it bursts out.
                if let Look::Sigil { aura: false, .. } = look {
                    #[allow(clippy::cast_possible_truncation)] // a share of its life
                    let t = (p.lifetime / p.lifespan.max(1e-6)) as f32;
                    alpha = glow
                        * if dirty.is_some() {
                            crate::spell_marks::shows(t)
                        } else {
                            crate::spell_sigil::shows(&e.info, t)
                        };
                }
                // A scaled body's liquid grows with it, so its balls still meet; a spell's acid keeps
                // its bubbles' size whatever its glob is grown to, as retail's bubbles do.
                if matches!(look, Look::Blob(b) if b != crate::spell_acid::KIND) {
                    transform.matrix3 *= driver.scale;
                }
                // A crystal's mote is a small point of light, twinkling.
                if let Look::Spark { mote: true, .. } = look {
                    transform.matrix3 *= crate::sparks::MOTE_SIZE;
                    alpha *= crate::sparks::twinkle(seed_of(p), self.clock);
                }
                if let Look::Puff(_) = look {
                    let b = driver.particle_parent_frame().origin;
                    anchor(&mut transform, Vec3::new(b.x, b.y, b.z) + offset);
                    transform.matrix3.x_axis.y = e.info.start_scale.max(e.info.final_scale);
                }
                // A whirl turns about its emitter: laid out from it, its axis in the ball's last
                // empty entries.
                if look == Look::Puff(crate::puffs::VORTEX) {
                    let (centre, axis) = whirl(driver, e);
                    anchor(&mut transform, centre + offset);
                    transform.matrix3.y_axis.y = axis.x;
                    transform.matrix3.z_axis.z = axis.y;
                    transform.matrix3.x_axis.z = axis.z;
                }
                self.external.push(Drawn {
                    sprite: id,
                    transform,
                    alpha,
                    cell,
                    distance,
                    light,
                    look,
                    age,
                    seed,
                    group: self.gathered,
                });
                // Snow whirls round each of a frost elemental's puffs, and ice glints in it.
                if look == Look::Puff(crate::puffs::SNOW) {
                    #[allow(clippy::cast_possible_truncation)] // seconds of a particle's life
                    let seconds = p.lifetime as f32;
                    let centre = Vec3::new(o.x, o.y, o.z) + offset;
                    let reach = p.scale * sprite.half / crate::puffs::STEAM_HALF * PUFF_REACH;
                    self.snow.0 += 1;
                    let flakes = crate::rime::flakes(seed, seconds, age, reach, distance);
                    for (f, shown) in flakes.zip(crate::rime::shown(self.snow.1)) {
                        if f.alpha * shown <= 1e-3 {
                            continue;
                        }
                        let at = centre + f.offset;
                        let scale = f.radius / sprite.half.max(1e-3);
                        self.external.push(Drawn {
                            sprite: id,
                            transform: Affine3A::from_scale_rotation_translation(
                                Vec3::splat(scale),
                                glam::Quat::IDENTITY,
                                at,
                            ),
                            alpha: f.alpha * shown,
                            cell,
                            distance: at.distance(eye),
                            light: false,
                            look: Look::Flake(u8::from(f.glint)),
                            age,
                            seed,
                            group: self.gathered,
                        });
                    }
                }
            }
        }
        if syrup {
            self.syrup(driver, cell, offset, eye);
        }
        if self.acid_bolts() && !portal {
            self.acid_head(driver, cell, offset, eye);
        }
        let arcing =
            !worn.is_empty() && stands.distance(eye) < crate::spell_lightning::WORN_DISTANCE;
        if arcing {
            self.worn_arcs(body, &worn, sparks.1);
        }
        // Its strikes, each on its own clock, lasting after the particle that started it.
        let mut mine: Vec<(u32, f32, f32, bool)> = self
            .strikes
            .iter()
            .filter(|(_, s)| s.body == body)
            .map(|(&seed, s)| {
                #[allow(clippy::cast_possible_truncation)] // a share of a strike's life
                let age = ((self.clock - s.born) / f64::from(s.life)) as f32;
                (seed, age, s.strength, s.crackle)
            })
            .filter(|&(_, age, _, _)| (0.0..1.0).contains(&age))
            .collect();
        mine.sort_by_key(|m| m.0);
        for (seed, age, strength, crackle) in mine {
            let flash = if crackle {
                crate::spell_lightning::flicker(age, seed)
            } else {
                crate::bolts::flash(age, seed)
            } * strength;
            let mut glow = crate::bolts::glow(age) * strength;
            // An arc over a solid body lights it from outside the limb it is on.
            if arcing {
                if let Some(s) = self.strikes.get(&seed) {
                    let at = stands + (s.chord.0 + s.chord.1) * 0.5;
                    self.glow_lamps
                        .push(crate::glow::arc_lamp(at, (stands, cell), sparks.1, glow));
                    glow = 0.0;
                }
            }
            self.struck
                .push((self.gathered, stands, seed, flash, cell, glow));
        }
        if !sparks.0.is_empty() {
            self.glow_lamps.extend(crate::glow::spark_lamps(
                &sparks.0,
                (stands, cell),
                (
                    sparks.1,
                    if wrapped {
                        crate::glow::FLAMES_SHARE
                    } else if arcing {
                        crate::glow::ARCING_SHARE
                    } else {
                        1.0
                    },
                ),
                crate::body_fire::seed_of(driver),
                self.clock,
            ));
        }
        // A creature's light carries a magic light's lamp, its acid a wider green glow.
        for (k, (at, colour, weight)) in lamps.into_iter().enumerate() {
            if weight <= 0.0 {
                continue;
            }
            let mut source = if k == 0 {
                crate::glow::carried_source(colour, held)
            } else {
                crate::lamps::LampSource {
                    client_offset: None,
                    intensity: crate::puffs::ACID_GLOW_INTENSITY,
                    falloff: crate::puffs::ACID_GLOW_FALLOFF,
                    ..crate::glow::carried_source(colour, false)
                }
            };
            if k == 0 {
                source.intensity *= halo_sways;
            }
            // A dark crystal's light is as faint as its colour ([`crate::sparks::colour_of`]).
            if let (0, Some(t)) = (k, tint) {
                source.intensity *= crate::sparks::unpack(t).max_element();
            }
            let at = Affine3A::from_translation(at / weight + offset);
            let mut lamp = crate::lamps::place(&source, &at, cell, u32::MAX);
            if held && k == 0 {
                lamp = crate::glow::held_lamp(lamp, source.colour);
            }
            self.glow_lamps.push(lamp);
        }
        if driver
            .particles
            .iter()
            .any(|e| blob_of(sprite_of(&e.info).0) == Some(1))
        {
            let feet = driver.env.position.frame.origin.z + offset.z;
            self.blood.floors.push((self.gathered, feet));
        }
        self.gathered += 1;
    }

    /// A Syrup Elemental's balls of syrup ([`crate::syrup`]).
    fn syrup(&mut self, driver: &MotionDriver, cell: u32, offset: Vec3, eye: Vec3) {
        let parts: Vec<Option<Affine3A>> = driver
            .part_array
            .parts
            .iter()
            .map(|p| (!p.no_draw()).then(|| crate::body::part_affine(&p.pos, p.gfxobj_scale)))
            .collect();
        for b in crate::syrup::balls(&parts, self.clock) {
            let at = b.at + offset;
            self.external.push(Drawn {
                sprite: crate::syrup::DROP,
                transform: Affine3A::from_translation(at)
                    * Affine3A::from_scale(Vec3::splat(b.radius / BLOB_SIZE)),
                alpha: 1.0,
                cell,
                distance: at.distance(eye),
                light: false,
                look: Look::Blob(crate::syrup::KIND),
                age: b.age,
                seed: b.seed,
                group: self.gathered,
            });
        }
    }

    /// Whether an Acid Stream is a head of liquid trailing its cloud ([`crate::spell_acid`]): with
    /// the enhanced spell looks on every Effects Method but Original.
    #[must_use]
    pub fn acid_bolts(&self) -> bool {
        self.spells && self.smoke && self.method.enhanced()
    }

    /// An Acid Stream's head of liquid where its glob flies ([`crate::spell_acid::head`]),
    /// shrinking away as the glob fades.
    fn acid_head(&mut self, driver: &MotionDriver, cell: u32, offset: Vec3, eye: Vec3) {
        let Some(glob) = driver
            .part_array
            .parts
            .first()
            .filter(|p| crate::spell_acid::is_glob(driver) && !crate::body::part_hidden(p))
        else {
            return;
        };
        let frame = crate::body::part_affine(&glob.pos, glob.gfxobj_scale);
        let scale = frame.matrix3.y_axis.length();
        #[allow(clippy::cast_possible_truncation)] // a body's seed
        let seed = std::ptr::from_ref(driver) as usize as u32;
        let shows =
            (1.0 - self.show.left_out()) * (1.0 - glob.material.map_or(0.0, |m| m.translucency));
        let balls = crate::spell_acid::head(1.0, seed, self.clock);
        for (k, (local, radius)) in (0u32..).zip(balls) {
            let at = Vec3::from(frame.transform_point3a(local.into())) + offset;
            self.external.push(Drawn {
                sprite: crate::spell_acid::ACID[0],
                transform: Affine3A::from_translation(at)
                    * Affine3A::from_scale(Vec3::splat(radius * scale / ACID_SIZE)),
                alpha: shows.clamp(0.0, 1.0),
                cell,
                distance: at.distance(eye),
                light: false,
                look: Look::Blob(crate::spell_acid::KIND),
                age: 0.0,
                seed: seed.wrapping_mul(31).wrapping_add(k),
                group: self.gathered,
            });
        }
    }

    /// Steps the acid bolts' wakes to this frame and draws their puffs as acid cloud
    /// ([`crate::spell_acid::puff`]); [`Self::wakes`] says which are marched.
    fn acid_wakes(&mut self, eye: Vec3) {
        use crate::spell_acid as sa;
        let now = self.clock;
        self.wakes.step(now);
        for p in &self.wakes.puffs {
            let age = p.age(now);
            let (reach, alpha, drawn, lift) = sa::puff(p.reach, age);
            let at = p.place(now) + Vec3::Z * lift;
            let distance = at.distance(eye);
            // Thinned as the eye comes into it, so a puff about the eye does not veil the view.
            let alpha = alpha * crate::spell_fire::near(distance, reach);
            if alpha <= 0.0 || distance > p.seen * self.detail {
                continue;
            }
            let mut transform = Affine3A::from_scale_rotation_translation(
                Vec3::splat(reach / crate::puffs::PUFF_SIZE),
                glam::Quat::IDENTITY,
                at,
            );
            // Its churn hangs in the air where the bolt left it. It carries no largest puff,
            // which marks a wake for `puffs.wgsl`: it takes no lamps.
            anchor(&mut transform, Vec3::ZERO);
            self.external.push(Drawn {
                sprite: sa::ACID[0],
                transform,
                alpha,
                cell: p.cell,
                distance,
                light: false,
                look: Look::Puff(crate::puffs::ACID),
                age: drawn,
                seed: p.seed,
                group: sa::group(p.bolt, p.born),
            });
        }
    }

    /// Holds the acid spells' marched wakes among `puffs` to the nearest bolts
    /// ([`crate::spell_acid::marched`]): the rest's puffs, and every bolt's off Volumetric,
    /// are a card each ([`crate::puffs::WAKE`]), one run a bolt, thinned in a crowd
    /// ([`crate::spell_acid::thinned`]).
    fn wakes(&self, puffs: &mut Vec<Drawn>, eye: Vec3) {
        use crate::spell_acid as sa;
        let wake = |d: &Drawn| d.look == Look::Puff(crate::puffs::ACID) && d.sprite == sa::ACID[0];
        // Each bolt's nearest puff, and its volumes' balls.
        type Volumes = std::collections::BTreeMap<u32, Vec<(Vec3, f32)>>;
        let mut bolts: std::collections::BTreeMap<u32, (f32, Volumes)> = Default::default();
        for d in puffs.iter().filter(|d| wake(d)) {
            let b = bolts
                .entry(sa::bolt(d.group))
                .or_insert((f32::MAX, Volumes::new()));
            b.0 = b.0.min(d.distance);
            let reach = d.transform.matrix3.x_axis.x * crate::puffs::PUFF_SIZE;
            b.1.entry(d.group)
                .or_default()
                .push((d.transform.translation.into(), reach));
        }
        if bolts.is_empty() {
            return;
        }
        let measured: Vec<(f32, f32)> = bolts
            .values()
            .map(|(near, volumes)| {
                let share = self.crowd_view.map_or(0.0, |view| {
                    volumes
                        .values()
                        .map(|balls| crate::puffs::screen_share(balls, eye, view))
                        .sum()
                });
                (*near, share)
            })
            .collect();
        let kept = sa::marched(&measured);
        // ORDER-OK: only looked up.
        let kept: HashMap<u32, bool> = bolts.into_keys().zip(kept).collect();
        let mut cards = 0;
        for d in puffs.iter_mut().filter(|d| wake(d)) {
            let bolt = sa::bolt(d.group);
            if !self.method.marched() || !kept.get(&bolt).copied().unwrap_or(false) {
                d.look = Look::Puff(crate::puffs::WAKE);
                d.group = bolt;
                cards += 1;
            }
        }
        let (keep, wider) = sa::thinned(cards);
        if keep > 1 {
            puffs.retain_mut(|d| {
                if d.look != Look::Puff(crate::puffs::WAKE) {
                    return true;
                }
                // Its reach alone: the rest of its transform carries where its churn is laid from.
                d.transform.matrix3.x_axis.x *= wider;
                d.seed.is_multiple_of(keep)
            });
        }
    }

    /// The particles seen from `eye` inside `planes` (their cells' rectangles not empty, as
    /// `seen` says), far to near, at most [`MAX_PARTICLES`]; and the batches drawing them.
    pub fn collect(&mut self, eye: Vec3, planes: &[Vec4], seen: impl Fn(u32) -> bool) {
        let started = std::time::Instant::now();
        self.drawn.clear();
        self.live = 0;
        let replaced: Vec<Arc<pyreal_animation::data::ParticleEmitterInfo>> = self
            .assets
            .as_ref()
            .map(|a| {
                self.replaced
                    .iter()
                    .filter_map(|&e| a.emitter_info(e))
                    .collect()
            })
            .unwrap_or_default();
        // A setup placed more than once in one place (a vent, in some dungeons) draws its volume
        // once, by its first copy, laid over itself once for each copy ([`twin_key`]).
        // ORDER-OK: only looked up.
        let mut copies: HashMap<TwinKey, (usize, u32)> = HashMap::new();
        for (host, h) in self.hosts.iter().enumerate().filter(|(_, h)| seen(h.cell)) {
            if let Some(k) = twin_key(h.setup, h.cell, &h.frame, h.driver.scale) {
                copies.entry(k).or_insert((host, 0)).1 += 1;
            }
        }
        for (host, h) in self.hosts.iter().enumerate() {
            if !seen(h.cell) {
                continue;
            }
            // How many copies its volume stands for: none for a copy after the first.
            let copied = twin_key(h.setup, h.cell, &h.frame, h.driver.scale)
                .and_then(|k| copies.get(&k))
                .map_or(1, |&(first, n)| if first == host { n } else { 0 });
            let gate = crate::gates::gate_of(&h.driver, &self.sprites, Vec3::ZERO);
            if let Some(g) = &gate {
                if let Some(script) = crate::gates::script_of(&h.driver) {
                    self.portal_colours.insert(script, g.colour);
                }
            }
            if let Some(g) = gate.filter(|_| self.portals) {
                let reach = reach_of(&self.sprites, &h.driver, self.detail);
                let shown = crate::gates::shown(g.centre.distance(eye), reach);
                let group = 0x8000_0000 | u32::try_from(host).unwrap_or(0);
                if shown > 0.0 {
                    self.glow_lamps.push(crate::gates::lamp(&g, h.cell, shown));
                }
                for d in crate::gates::drawn(&g, h.cell, eye, self.clock, self.air, shown, group) {
                    let at = Vec3::from(d.transform.translation);
                    let r = d.transform.matrix3.x_axis.length() * 2.0;
                    if planes.iter().all(|q| q.truncate().dot(at) + q.w >= -r) {
                        self.drawn.push(d);
                    }
                }
                continue;
            }
            if self.falls && h.fall {
                continue;
            }
            if self.beacons && h.beacon == Some(crate::beacons::HEART) {
                let foot = Vec3::new(h.frame.origin.x, h.frame.origin.y, h.frame.origin.z);
                let sprite = h
                    .driver
                    .particles
                    .iter()
                    .map(|e| sprite_of(&e.info).0)
                    .find(|id| matches!(self.sprites.get(id), Some(Some(_))));
                if let Some(sprite) = sprite {
                    let group = 0x8000_0000 | u32::try_from(host).unwrap_or(0);
                    self.glow_lamps.push(crate::beacons::lamp(foot, h.cell));
                    self.drawn.extend(crate::beacons::drawn(
                        foot, sprite, h.cell, eye, planes, group,
                    ));
                }
            }
            // A Candeth Keep pillar's glow crackles ([`crate::pillar_glow`]).
            let pillar = self.beams && crate::pillar_glow::is_pillar(h.setup.0);
            if pillar {
                pillar_glow(
                    h,
                    0x8000_0000 | u32::try_from(host).unwrap_or(0),
                    &self.sprites,
                    (self.clock, eye, self.detail),
                    &mut self.drawn,
                    &mut self.glow_lamps,
                );
            }
            // A geyser's jet: its spray round its foot is drawn in its volume.
            let jet = self.smoke
                && h.driver.particles.iter().any(|e| {
                    crate::puffs::is_jet(&e.info)
                        && matches!(self.sprites.get(&sprite_of(&e.info).0), Some(Some(s))
                            if crate::puffs::kind_of(s, &e.info) == Some(crate::puffs::STEAM))
                });
            for e in h.driver.particles.iter() {
                let id = sprite_of(&e.info).0;
                let Some(Some(sprite)) = self.sprites.get(&id) else {
                    continue;
                };
                if replaced.iter().any(|r| **r == *e.info)
                    || pillar && id == crate::pillar_glow::GLOW
                {
                    continue;
                }
                if is_snowfall(&e.info)
                    || self.fountains && crate::fountains::drawn_for(&h.driver, &e.info)
                {
                    continue;
                }
                // A font of energy lights round it, and its bursts are drawn as arcs of light
                // ([`crate::surge`]).
                if crate::surge::is_picture(id) && crate::surge::is_surge(&e.info) {
                    let size = (sprite.reach * self.detail, sprite.half, sprite.bound);
                    let body = (&h.driver, h.cell, Vec3::ZERO);
                    let arcs = self.smoke && self.surges.picture.is_some();
                    crate::surge::gather(body, e, size, (eye, planes), arcs, &mut self.surges);
                    if arcs {
                        continue;
                    }
                }
                let eyes = h.shadow && is_eye(e, sprite.additive());
                let light = sprite.additive() && is_light_sprite(&e.info) && !eyes;
                let glow = if eyes { EYE_GLOW } else { 1.0 };
                if self.skip_light_sprites && light {
                    continue;
                }
                // A hearth's fire is drawn as a body of fire ([`crate::flames::Flames::hearths`]).
                if self.skip_flamed
                    && h.hearth
                    && sprite.fire.is_some()
                    && self.puffed.contains(&id)
                {
                    continue;
                }
                let fire = self.skip_flamed
                    && h.puffed
                    && !light
                    && sprite.fire.is_some()
                    && self.puffed.contains(&id);
                if self.skip_flamed
                    && (h.flamed || h.puffed)
                    && !fire
                    && (light || self.flamed.contains(&id))
                {
                    continue;
                }
                let beam = sprite
                    .beam
                    .filter(|_| self.beams && crate::beams::still(&e.info));
                let look = if fire {
                    Look::Fire
                } else if beam.is_some() {
                    Look::Beam
                } else if h.beacon.is_some() && self.beacons {
                    Look::Beacon(crate::beacons::WISP)
                } else if h.beacon.is_some() || h.fall {
                    // A waterfall's sheet and mist are never a volume.
                    Look::Picture
                } else {
                    blob_of(id).filter(|_| self.smoke).map_or_else(
                        || look_of(sprite, &e.info, self.smoke && !crate::surge::is_picture(id)),
                        Look::Blob,
                    )
                };
                let spray = jet
                    && matches!(look, Look::Picture | Look::Veil)
                    && crate::puffs::is_spray(sprite.tone, sprite.additive(), &e.info);
                let look = if spray {
                    Look::Puff(crate::puffs::STEAM)
                } else {
                    look
                };
                // A copy's volume is its first copy's.
                if copied == 0 && crate::puffs::copies_laid(look) {
                    continue;
                }
                // A swamp vent's wisps stand as one column over its mouth, whatever its puffs.
                if look == Look::Puff(crate::puffs::WISP) {
                    let foot = whirl(&h.driver, e).0;
                    let strength = crate::puffs::vent_strength(&e.info);
                    let top = e.info.start_scale.max(e.info.final_scale);
                    for (at, scale, u) in crate::puffs::wisp_column(foot, self.wind) {
                        self.live += 1;
                        let distance = at.distance(eye);
                        let r = scale * 2.0;
                        if distance / scale > sprite.reach * self.detail
                            || planes.iter().any(|q| q.truncate().dot(at) + q.w < -r)
                        {
                            continue;
                        }
                        let mut transform = Affine3A::from_scale_rotation_translation(
                            Vec3::splat(scale),
                            glam::Quat::IDENTITY,
                            at,
                        );
                        anchor(&mut transform, foot);
                        transform.matrix3.x_axis.y = top;
                        if copied > 1 {
                            #[allow(clippy::cast_precision_loss)] // a few
                            let n = copied as f32;
                            transform.matrix3.x_axis.z = n;
                        }
                        self.drawn.push(Drawn {
                            sprite: id,
                            transform,
                            alpha: strength,
                            cell: h.cell,
                            distance,
                            light: false,
                            look,
                            age: u,
                            seed: 0,
                            group: 0x8000_0000 | u32::try_from(host).unwrap_or(0),
                        });
                    }
                    continue;
                }
                let jet_puff = crate::puffs::is_jet(&e.info);
                for p in e.live() {
                    self.live += 1;
                    if p.translucency >= 1.0 || p.scale <= 0.0 {
                        continue;
                    }
                    let o = p.frame.origin;
                    let (mut transform, age, drift) = shape(look, p, self.wind);
                    // A haze, and a big vent's gas, keep one ball in a few, each grown to hold their
                    // volume.
                    let stride = match look {
                        Look::Puff(crate::puffs::HAZE) => crate::puffs::HAZE_STRIDE,
                        Look::Puff(crate::puffs::GAS) => crate::puffs::gas_stride(&e.info),
                        _ => 1,
                    };
                    if stride > 1 {
                        if !seed_of(p).is_multiple_of(stride) {
                            continue;
                        }
                        let k = crate::puffs::stride_reach(stride);
                        transform.matrix3.x_axis.x *= k;
                        transform.matrix3.y_axis.y *= k;
                        transform.matrix3.z_axis.z *= k;
                    }
                    if let Look::Puff(_) = look {
                        let b = h.driver.particle_parent_frame().origin;
                        anchor(&mut transform, Vec3::new(b.x, b.y, b.z));
                        transform.matrix3.x_axis.y = e.info.start_scale.max(e.info.final_scale);
                    }
                    let at = Vec3::new(o.x, o.y, o.z) + drift;
                    let distance = at.distance(eye);
                    // A beam lights what is round it, seen or not.
                    let lit = beam.map(|b| {
                        let strength =
                            crate::beams::strength(1.0 - p.translucency, 1.0 - e.info.start_trans);
                        let axis = Vec3::from(transform.matrix3.x_axis) * b.half;
                        self.glow_lamps.extend(crate::beams::lamp(
                            at - axis,
                            at + axis,
                            b.colour,
                            strength,
                            h.cell,
                        ));
                        (strength, axis.length())
                    });
                    if distance / p.scale > sprite.reach * self.detail {
                        continue;
                    }
                    // A beam reaches half its length from its centre; anything else, its picture's bound.
                    let seen = lit.map_or_else(
                        || in_view(planes, at, transform.matrix3.x_axis.length(), sprite.bound),
                        |l| {
                            planes
                                .iter()
                                .all(|q| q.truncate().dot(at) + q.w >= -(l.1 + 1.0))
                        },
                    );
                    if !seen {
                        continue;
                    }
                    let mut alpha =
                        lit.map_or((1.0 - p.translucency).clamp(0.0, 1.0) * glow, |l| l.0);
                    // A beam's age is its first second, which its shot along its length takes.
                    #[allow(clippy::cast_possible_truncation)] // a particle's first second
                    let age = if lit.is_some() {
                        (p.lifetime as f32).clamp(0.0, 1.0)
                    } else {
                        age
                    };
                    // A placed vent's, pool's or jet's steam is as thick as retail draws its puffs.
                    if look == Look::Puff(crate::puffs::STEAM) {
                        alpha = crate::puffs::placed_alpha(&e.info, alpha, age, spray);
                        // A jet's and its spray's balls are wider, and how thick each is beside
                        // its strength rides in its last empty entry.
                        if jet_puff || spray {
                            transform.matrix3.x_axis.x *= crate::puffs::JET_REACH;
                        } else if crate::puffs::is_pool(&e.info) {
                            transform.matrix3.x_axis.x *= crate::puffs::POOL_REACH;
                        }
                        if jet_puff {
                            transform.matrix3.y_axis.z = crate::puffs::jet_share(age);
                        } else if spray {
                            transform.matrix3.y_axis.z = crate::puffs::SPRAY_SHARE;
                        }
                    }
                    // A grate's fume is as strong as its pictures over the strongest of them: its
                    // thinness is the shader's.
                    // Its balls are wider, the least of them as wide as a hatch's opening, and
                    // stand higher, as retail's cards stand up out of the grate; its body stays.
                    if look == Look::Puff(crate::puffs::FUME) {
                        alpha /= crate::puffs::vent_strength(&e.info).max(1e-3);
                        let m = &mut transform.matrix3;
                        m.x_axis.x =
                            (m.x_axis.x * crate::puffs::FUME_REACH).max(crate::puffs::FUME_LEAST);
                        transform.translation.z += crate::puffs::FUME_LIFT;
                        transform.matrix3.z_axis.y -= crate::puffs::FUME_LIFT;
                    }
                    // Heavy gas pools as it ages: its mark rides in the same entry.
                    if look == Look::Puff(crate::puffs::GAS) && crate::puffs::gas_pools(&e.info) {
                        transform.matrix3.y_axis.z = 1.0;
                    }
                    // Its copies, in another empty entry.
                    if copied > 1 && crate::puffs::copies_laid(look) {
                        #[allow(clippy::cast_precision_loss)] // a few
                        let n = copied as f32;
                        transform.matrix3.x_axis.z = n;
                    }
                    // A veil's puff fades in rather than appearing whole.
                    if look == Look::Veil {
                        alpha = (alpha * veil_rise(age)).min(1.0);
                    }
                    self.drawn.push(Drawn {
                        sprite: id,
                        transform,
                        alpha,
                        cell: h.cell,
                        distance,
                        light,
                        look,
                        age,
                        seed: seed_of(p),
                        group: 0x8000_0000 | u32::try_from(host).unwrap_or(0),
                    });
                }
            }
        }
        self.stand_discs(eye);
        self.hoops(eye, planes);
        self.drip(eye);
        self.embers(eye);
        self.lava_sparks(eye);
        self.rolling_trails(eye);
        self.acid_wakes(eye);
        for d in std::mem::take(&mut self.external) {
            self.live += 1;
            let at = Vec3::from(d.transform.translation);
            let r = d.transform.matrix3.x_axis.length() * 2.0;
            if !seen(d.cell) || planes.iter().any(|q| q.truncate().dot(at) + q.w < -r) {
                continue;
            }
            self.drawn.push(d);
        }
        // Sorted by keys holding their places in the list: a particle is ten times the size of one.
        let mut order: Vec<u128> = (0u32..)
            .zip(&self.drawn)
            .map(|(i, d)| far_key(d, i))
            .collect();
        order.sort_unstable();
        // More than there is room for: the farthest go.
        let from = order.len().saturating_sub(MAX_PARTICLES);
        self.gathered = 0;
        self.coloured_drawn = std::mem::take(&mut self.coloured);
        // The vapour kinds `diagnose.txt` leaves out.
        let diagnose = crate::diagnose::get();
        // Liquid and vapour are drawn as balls with the ice, each body's run together: last in the
        // list, the vapour's bodies far to near.
        let gathered = std::mem::take(&mut self.drawn);
        self.drawn.reserve(order.len() - from);
        let (mut puffs, mut blobs, mut hazes) = (Vec::new(), Vec::new(), Vec::new());
        for key in &order[from..] {
            #[allow(clippy::cast_possible_truncation)] // its low bits
            let d = gathered[(*key as u32 & FAR_PLACE) as usize];
            match d.look {
                Look::Puff(k) if diagnose.kinds != 0 && diagnose.left_out(k) => {}
                Look::Puff(_) => puffs.push(d),
                Look::Blob(_) => blobs.push(d),
                Look::Haze { .. } => hazes.push(d),
                _ => self.drawn.push(d),
            }
        }
        self.snow = (0, crate::rime::shed(self.snow.0, self.snow.1));
        self.ease(&mut puffs, eye);
        self.wakes(&mut puffs, eye);
        // The nearest body first, whose balls hide the rest's.
        // ORDER-OK: looked up by group, never iterated.
        let mut near: HashMap<u32, f32> = HashMap::new();
        for d in &blobs {
            let n = near.entry(d.group).or_insert(f32::MAX);
            *n = n.min(d.distance);
        }
        blobs.sort_by(|a, b| {
            near[&a.group]
                .total_cmp(&near[&b.group])
                .then(a.group.cmp(&b.group))
        });
        // ORDER-OK: looked up by group, never iterated.
        let mut far: HashMap<u32, f32> = HashMap::new();
        for d in &puffs {
            let f = far.entry(d.group).or_insert(0.0);
            *f = f.max(d.distance);
        }
        let kind = |d: &Drawn| match d.look {
            Look::Puff(k) => k,
            _ => 0,
        };
        // Each body's biggest balls first: those a full gather keeps.
        puffs.sort_by(|a, b| {
            far[&b.group]
                .total_cmp(&far[&a.group])
                .then(a.group.cmp(&b.group))
                .then(kind(a).cmp(&kind(b)))
                .then(
                    b.transform
                        .matrix3
                        .x_axis
                        .length()
                        .total_cmp(&a.transform.matrix3.x_axis.length()),
                )
        });
        if self.crowd_view.is_some() {
            self.thin(&mut puffs);
        }
        // Steam's, haze's, gas's, fume's and wisps' seed is its picture's material (its colour); its ball is
        // as wide as its picture.
        for d in &mut puffs {
            if matches!(d.look, Look::Puff(k) if k == crate::puffs::STEAM || k == crate::puffs::FROST || k == crate::puffs::SNOW || k == crate::puffs::HAZE || k == crate::puffs::GAS || k == crate::puffs::FUME || k == crate::puffs::WISP)
            {
                if let Some(Some(s)) = self.sprites.get(&d.sprite) {
                    d.seed = s.draws.first().map_or(0, |m| m.material & 0x7_FFFF);
                    // Its scale and its emitter's largest puff, not the body's place.
                    let k = s.half / crate::puffs::STEAM_HALF;
                    let m = &mut d.transform.matrix3;
                    m.x_axis.x *= k;
                    m.y_axis.y *= k;
                    m.z_axis.z *= k;
                    m.x_axis.y *= k;
                    // Gas is born small and dense, retail's lumps, and fume faint at its grate:
                    // each swells by its size alone. A placed static's steam swelled as it was
                    // gathered.
                    if !matches!(
                        d.look,
                        Look::Puff(crate::puffs::GAS | crate::puffs::FUME | crate::puffs::WISP)
                    ) && (d.group & 0x8000_0000 == 0
                        || d.look != Look::Puff(crate::puffs::STEAM))
                    {
                        d.alpha *= crate::puffs::swell(d.age);
                    }
                }
            }
        }
        let liquid = self.drawn.len();
        let vapour = liquid + blobs.len();
        let haze = vapour + puffs.len();
        self.drawn.extend(blobs);
        self.drawn.extend(puffs);
        self.drawn.extend(hazes);
        // Runs of one picture, a batch per draw of it, each with its own copy of the run's
        // particles (most pictures are one quad of one surface). Mist is laid over, never added.
        self.batches.clear();
        self.instances.clear();
        let mut k = 0;
        while k < liquid {
            let id = self.drawn[k].sprite;
            let mist = laid(self.drawn[k].look);
            // A spell's heat is light, added whatever its card's picture draws as; so is a glint
            // of ice.
            let lit = |l: Look| matches!(l, Look::Heat { .. } | Look::Beam | Look::Flake(_));
            let heat = lit(self.drawn[k].look);
            // An armour spell's panel lies as it is placed, never turned to the eye.
            let shard = matches!(self.drawn[k].look, Look::Shard { .. });
            let sigil = matches!(self.drawn[k].look, Look::Sigil { .. });
            // Dust draws no picture: a run of motes is one draw, whatever their pictures.
            let dust = self.drawn[k].look == Look::Mote;
            let mut end = k + 1;
            while end < liquid
                && (self.drawn[end].sprite == id || dust && self.drawn[end].look == Look::Mote)
                && laid(self.drawn[end].look) == mist
                && lit(self.drawn[end].look) == heat
                && matches!(self.drawn[end].look, Look::Shard { .. }) == shard
                && matches!(self.drawn[end].look, Look::Sigil { .. }) == sigil
            {
                end += 1;
            }
            if let Some(Some(s)) = self.sprites.get(&id) {
                let draws = s.draws.iter().take(if dust { 1 } else { usize::MAX });
                for (n, d) in draws.enumerate() {
                    // Bit 31: its card fades out toward its edge ([`Sprite::soft`]).
                    let mode = if shard { 0 } else { s.mode };
                    let word = (d.material & 0xFF_FFFF)
                        | (mode << crate::scene::BILLBOARD_SHIFT)
                        | (u32::from(s.soft) << 31);
                    let mut draw = *d;
                    if mist {
                        draw.pipeline = PipelineKind::Translucent;
                    }
                    if heat {
                        draw.pipeline = PipelineKind::Additive;
                    }
                    // An armour spell's panel is laid over what is behind it, as solid as its level;
                    // a sigil's body so its colour holds over a light ground.
                    if shard || sigil {
                        draw.pipeline = PipelineKind::Translucent;
                    }
                    // Light may be added a card at a time, where that leaves the nearer their
                    // room; what is laid over keeps its order.
                    let spare =
                        MAX_PARTICLES.saturating_sub(self.instances.len() + self.drawn.len() - k);
                    let fits = |many: u32| (many as usize - 1) * (end - k) <= spare;
                    let (card, pieces) = match s.cards.get(n).copied().flatten() {
                        Some((first, many)) if many == 1 || additive(&draw) && fits(many) => {
                            (Some(first), many)
                        }
                        _ => (None, 1),
                    };
                    for piece in 0..pieces {
                        if self.instances.len() + (end - k) > MAX_PARTICLES {
                            break;
                        }
                        self.batches.push(Batch {
                            draw,
                            card: card.map(|c| c + piece),
                            first: u32::try_from(self.instances.len()).unwrap_or(0),
                            count: u32::try_from(end - k).unwrap_or(0),
                            distance: self.drawn[k].distance,
                        });
                        self.instances.extend((k..end).map(|i| (i, word)));
                    }
                }
            }
            k = end;
        }
        self.blobs = self.runs(liquid, vapour).0;
        self.records.clear();
        self.run_words.clear();
        let (puffs, mut runs) = self.runs(vapour, haze);
        runs.sort_by(|a, b| b.2.total_cmp(&a.2));
        self.puffs = puffs;
        self.puff_runs = runs;
        self.vapour = vapour..haze;
        if self.recent_vapour.len() == RECENT_FRAMES {
            self.recent_vapour.pop_front();
        }
        self.recent_vapour.push_back(self.vapour_bodies());
        // The hazes, one instance each.
        let first = u32::try_from(self.instances.len()).unwrap_or(0);
        let room = MAX_PARTICLES.saturating_sub(self.instances.len());
        self.instances
            .extend((haze..self.drawn.len()).take(room).map(|i| (i, 0)));
        self.hazes = (
            first,
            u32::try_from(self.instances.len()).unwrap_or(0) - first,
        );
        self.strike_segments();
        crate::surge::records(self);
        self.rolling_lamps();
        self.cpu_ms += started.elapsed().as_secs_f64() * 1e3;
    }

    /// Holds the marched bodies among `puffs` to a crowd's budget ([`crate::crowding`]): those past
    /// it are marked for the summed pass, one on its way there or back drawn by both.
    fn ease(&mut self, puffs: &mut Vec<Drawn>, eye: Vec3) {
        self.eased.clear();
        let keys = std::mem::take(&mut self.bodies);
        let Some(view_proj) = self.crowd_view else {
            return;
        };
        // Dust and whirls are summed whole on every method ([`crate::light_vapour`]), outside the
        // budget; `diagnose.txt`'s `dustcards` draws them as cards.
        let whole = |k: u8| crate::light_vapour::KINDS.contains(&k);
        if !crate::diagnose::get().dust_cards {
            self.eased.extend(puffs.iter().filter_map(|d| match d.look {
                Look::Puff(k) if whole(k) => Some((d.group, k)),
                _ => None,
            }));
        }
        let kind = |d: &Drawn| match d.look {
            // Snow is drawn light whatever the crowd ([`crate::lobes`]).
            Look::Puff(k) if crate::lobes::light(k) => None,
            Look::Puff(k) if crate::crowding::weight(k).is_some() && !whole(k) => {
                Some((d.group, k))
            }
            _ => None,
        };
        let mut of: std::collections::BTreeMap<(u32, u8), Vec<(Vec3, f32)>> = Default::default();
        for d in puffs.iter() {
            if let Some(k) = kind(d) {
                let t = &d.transform;
                let reach = t.matrix3.x_axis.x.abs() * PUFF_REACH;
                of.entry(k).or_default().push((t.translation.into(), reach));
            }
        }
        let bodies: Vec<crate::crowding::Body> = of
            .iter()
            .map(|(&(group, k), balls)| crate::crowding::Body {
                key: keys.get(&group).copied().unwrap_or(u64::from(group)) << 5 | u64::from(k),
                cost: crate::puffs::screen_share(balls, eye, view_proj)
                    * crate::crowding::weight(k).unwrap_or(0.0),
                distance: balls
                    .iter()
                    .map(|b| b.0.distance(eye))
                    .fold(f32::MAX, f32::min),
            })
            .collect();
        // ORDER-OK: only looked up.
        let eased: HashMap<(u32, u8), f32> = of
            .into_keys()
            .zip(self.crowd.settle(self.clock, &bodies))
            .filter(|(_, e)| *e > 0.0)
            .collect();
        let mut both = Vec::new();
        for d in puffs.iter_mut() {
            let Some((k, &e)) = kind(d).and_then(|k| Some((k, eased.get(&k)?))) else {
                continue;
            };
            if e >= 1.0 {
                self.eased.insert(k);
                continue;
            }
            let group = d.group ^ EASED_GROUP;
            self.eased.insert((group, k.1));
            both.push(Drawn {
                alpha: d.alpha * crate::crowding::fade(k.1, e),
                group,
                ..*d
            });
            d.alpha *= crate::crowding::fade(k.1, 1.0 - e);
        }
        puffs.extend(both);
    }

    /// Thins the summed bodies among `puffs`, each body's together and its biggest first, to what
    /// the summed pass has room for: one that did not fit would be marched.
    fn thin(&self, puffs: &mut Vec<Drawn>) {
        let kind = |d: &Drawn| match d.look {
            Look::Puff(k) => (d.group, k),
            _ => (d.group, 0),
        };
        let summed = |k: (u32, u8)| crate::vapour::soft(k.1) || self.eased.contains(&k);
        let balls: Vec<usize> = puffs
            .chunk_by(|a, b| kind(a) == kind(b))
            .map(|c| if summed(kind(&c[0])) { c.len() } else { 0 })
            .collect();
        if balls.iter().sum::<usize>() <= crate::vapour::BALLS {
            return;
        }
        let keep = crate::crowding::thinned(&balls, crate::vapour::BALLS);
        let mut out = Vec::with_capacity(puffs.len());
        for ((c, &n), &all) in puffs
            .chunk_by(|a, b| kind(a) == kind(b))
            .zip(&keep)
            .zip(&balls)
        {
            out.extend_from_slice(&c[..if all == 0 { c.len() } else { n }]);
        }
        *puffs = out;
    }

    /// Whether run `run` is drawn in the summed pass in place of marched, for its crowd's budget.
    #[must_use]
    pub fn run_eased(&self, run: PuffRun) -> bool {
        self.instances
            .get(run.0 as usize)
            .and_then(|&(i, _)| self.drawn.get(i))
            .is_some_and(|d| matches!(d.look, Look::Puff(k) if self.eased.contains(&(d.group, k))))
    }

    /// The balls `from..to` of `drawn` as instances, each body's run together: their material
    /// word the run's first instance, its length and its kind. Where they are in the list, and
    /// each run (first, how many, its balls' mean distance).
    fn runs(&mut self, from: usize, to: usize) -> ((u32, u32), Vec<PuffRun>) {
        let first = u32::try_from(self.instances.len()).unwrap_or(0);
        let mut runs = Vec::new();
        let mut lit = std::collections::HashSet::new();
        let mut k = from;
        while k < to && self.instances.len() < MAX_PARTICLES {
            let (group, look) = (self.drawn[k].group, self.drawn[k].look);
            let mut end = k + 1;
            while end < to
                && self.drawn[end].group == group
                && self.drawn[end].look == look
                && end - k < BLOB_RUN
            {
                end += 1;
            }
            let start = u32::try_from(self.instances.len()).unwrap_or(0);
            // A volume's strikes trail its first run, as lines of light (flag 1).
            let summed = matches!(look, Look::Puff(k) if self.eased.contains(&(group, k)));
            let lines: Vec<usize> = if matches!(look, Look::Puff(_)) && !summed && lit.insert(group)
            {
                self.strike_lines(group)
            } else {
                Vec::new()
            };
            // No more than the list has room for: the word's count is what the shaders read.
            let room = MAX_PARTICLES - self.instances.len();
            let n = (end - k + lines.len()).min(BLOB_RUN).min(room);
            let count = u32::try_from(n).unwrap_or(0);
            let kind = match self.drawn[k].look {
                Look::Blob(b) | Look::Puff(b) => u32::from(b),
                _ => 0,
            };
            let word = start | count << 15 | kind << 23;
            self.instances
                .extend((k..end).chain(lines).take(n).map(|i| (i, word)));
            self.run_words.insert(group, word);
            #[allow(clippy::cast_precision_loss)]
            let distance =
                self.drawn[k..end].iter().map(|d| d.distance).sum::<f32>() / (end - k) as f32;
            runs.push((start, count, distance));
            k = end;
        }
        let last = u32::try_from(self.instances.len()).unwrap_or(0);
        ((first, last - first), runs)
    }

    /// Body `group`'s strikes this frame as lines of light: records (their chords, their colour by
    /// their brightness), by their place past the particles.
    fn strike_lines(&mut self, group: u32) -> Vec<usize> {
        let mut out = Vec::new();
        for &(g, anchor, seed, flash, cell, _) in &self.struck {
            if g != group || flash <= 1e-3 {
                continue;
            }
            let Some(s) = self.strikes.get(&seed) else {
                continue;
            };
            let (a, b) = (anchor + s.chord.0, anchor + s.chord.1);
            let c = s.colour * flash;
            // Flag 1, then how many lines there are up to this one (`puff_count` in `bolts.wgsl`).
            let nth = u32::try_from(out.len() + 1).unwrap_or(0);
            out.push(self.drawn.len() + self.records.len());
            self.records.push((
                [a.x, a.y, a.z, 0.0, b.x, b.y, b.z, 0.0, c.x, c.y, c.z, 0.0],
                flash,
                cell,
                1 | nth << 1,
            ));
        }
        out
    }

    /// This frame's strikes' segments, after everything else in the list (each with its body's
    /// volume run, which dims it), and their lamps.
    fn strike_segments(&mut self) {
        let first = u32::try_from(self.instances.len()).unwrap_or(0);
        self.flashes.clear();
        // Each body's strikes light it as one lamp, no brighter than one strike's full flash.
        let mut lit: Vec<(u32, Vec3, Vec3, f32, u32)> = Vec::new();
        for &(group, anchor, seed, flash, cell, glow) in &self.struck {
            let Some(s) = self.strikes.get(&seed) else {
                continue;
            };
            if flash <= 1e-3 {
                continue;
            }
            let word = self.run_words.get(&group).copied().unwrap_or(u32::MAX);
            for piece in &s.pieces {
                if self.instances.len() >= MAX_PARTICLES {
                    break;
                }
                let (a, b) = (anchor + piece.a, anchor + piece.b);
                let c = s.colour;
                self.instances
                    .push((self.drawn.len() + self.records.len(), word));
                self.records.push((
                    [
                        a.x,
                        a.y,
                        a.z,
                        piece.width,
                        b.x,
                        b.y,
                        b.z,
                        piece.share,
                        c.x,
                        c.y,
                        c.z,
                        flash,
                    ],
                    flash,
                    cell,
                    1,
                ));
            }
            let mid = anchor + (s.chord.0 + s.chord.1) * 0.5;
            match lit.iter_mut().find(|l| l.0 == group) {
                Some(l) => {
                    l.1 += mid * glow;
                    l.2 += s.colour * glow;
                    l.3 += glow;
                }
                None => lit.push((group, mid * glow, s.colour * glow, glow, cell)),
            }
        }
        for (_, at, colour, flash, cell) in lit.into_iter().filter(|l| l.3 > 1e-3) {
            self.flashes.push(crate::bolts::lamp(
                at / flash,
                colour / flash,
                flash.min(crate::bolts::glow(0.2)),
                cell,
            ));
        }
        self.bolts = (
            first,
            u32::try_from(self.instances.len()).unwrap_or(0) - first,
        );
        self.struck.clear();
        let now = self.clock;
        self.strikes.retain(|_, s| now - s.born < f64::from(s.life));
    }

    /// A spell's flame on `driver` burning hotter round its puffs ([`crate::spell_fire`]): its
    /// stream's core at its head, the embers its puffs shed, and its burst's flash.
    fn spell_fire(&mut self, driver: &MotionDriver, cell: u32, offset: Vec3, eye: Vec3) {
        use crate::spell_fire as sf;
        #[allow(clippy::cast_possible_truncation)] // a body's seed
        let body = std::ptr::from_ref(driver) as usize as u32;
        for e in driver.particles.iter() {
            let id = sprite_of(&e.info).0;
            let Some(Some(sprite)) = self.sprites.get(&id) else {
                continue;
            };
            let (Some(fire), stream, burst) =
                (sprite.fire, sf::stream(&e.info), sf::burst(&e.info))
            else {
                continue;
            };
            // A ring's wave is dressed along its front ([`Self::spell_ring`]).
            if (!stream && !burst)
                || crate::spell_ring::wave(id, &e.info).is_some()
                || self.hoops && crate::spell_ring::streamed_band(id, &e.info)
            {
                continue;
            }
            let fire = fire / fire.max_element().max(1e-6);
            let scale = e.info.start_scale.max(e.info.final_scale);
            let half = sprite.half.max(1e-3);
            let place = |p: &pyreal_animation::particles::Particle| {
                let o = p.frame.origin;
                Vec3::new(o.x, o.y, o.z) + offset
            };
            let oldest = e.live().max_by(|a, b| a.lifetime.total_cmp(&b.lifetime));
            // The core where the puffs burn brightest: their places weighed by how much shows.
            let (sum, weight) = e.live().fold((Vec3::ZERO, 0.0f32), |(s, w), p| {
                let k = (1.0 - p.translucency).clamp(0.0, 1.0).powi(2) * p.scale;
                (s + place(p) * k, w + k)
            });
            let mut speed = Vec3::ZERO;
            if let (true, true) = (stream, weight > 1e-4) {
                let at = sum / weight;
                if let Some(&(was, then)) = self.heads.get(&body) {
                    #[allow(clippy::cast_possible_truncation)] // a frame's seconds
                    let dt = (self.clock - then) as f32;
                    if dt > 1e-4 && dt < 0.25 {
                        speed = (at - was) / dt;
                    }
                }
                self.heads.insert(body, (at, self.clock));
                let (r, colour, strength) = sf::core(scale, fire, body, self.clock);
                // The faint heat round it, then the core.
                for (r, strength) in [
                    (sf::HALO_SIZE * scale, sf::HALO_STRENGTH * strength),
                    (r, strength),
                ] {
                    self.external.push(Drawn {
                        sprite: id,
                        transform: Affine3A::from_scale_rotation_translation(
                            Vec3::splat(r / half),
                            glam::Quat::IDENTITY,
                            at,
                        ),
                        alpha: 1.0,
                        cell,
                        distance: at.distance(eye),
                        light: false,
                        look: heat(colour, strength),
                        age: 0.0,
                        seed: body,
                        group: self.gathered,
                    });
                }
            }
            let centre = burst.then(|| {
                let o = e.object_origin;
                Vec3::new(o.x, o.y, o.z) + offset
            });
            let every = if stream {
                sf::SHED_EVERY
            } else {
                sf::BURST_EVERY
            };
            for p in e.live() {
                let seed = seed_of(p);
                // A stream's puff sheds once it shows.
                if !seed.is_multiple_of(every)
                    || (1.0 - p.translucency) < 0.25
                    || self.shed.contains_key(&seed)
                    || self.embers.len() >= sf::MOST
                {
                    continue;
                }
                self.shed.insert(seed, self.clock);
                let mut ember =
                    sf::shed(seed, place(p), scale, fire, self.clock, cell, centre, speed);
                ember.sprite = id;
                self.embers.push(ember);
            }
            if let (Some(c), Some(first)) = (centre, oldest) {
                #[allow(clippy::cast_possible_truncation)] // seconds of a burst
                let k = sf::flash(first.lifetime as f32);
                if k > 0.0 {
                    let source = crate::lamps::LampSource {
                        client_offset: None,
                        kind: crate::lamps::LampKind::Flame,
                        offset: Vec3::ZERO,
                        colour: sf::light(fire),
                        intensity: sf::FLASH_INTENSITY * k,
                        falloff: sf::FLASH_FALLOFF,
                        flicker: crate::lamps::Flicker::Steady,
                        shadows: false,
                    };
                    let at = Affine3A::from_translation(c);
                    self.glow_lamps
                        .push(crate::lamps::place(&source, &at, cell, u32::MAX));
                }
            }
        }
    }

    /// A Rolling Death ball on `driver` shedding its element ([`crate::rolling_death`]), its
    /// middle at `stands`: its flames and arcs riding it this frame; what it sheds is drawn by
    /// [`Self::rolling_trails`]. A ball that has burst (its part hidden) sheds nothing.
    fn rolling_death(&mut self, driver: &MotionDriver, cell: u32, eye: Vec3, stands: Vec3) {
        use crate::rolling_death as rd;
        let Some(element) = rd::element(driver) else {
            return;
        };
        let body = std::ptr::from_ref(driver) as usize;
        #[allow(clippy::cast_possible_truncation)] // a body's seed
        let seed = body as u32;
        // A ball hidden by its impact bursts in its colour, and takes its own arcs with it.
        if crate::body::whole_hidden(driver) {
            self.rolling.burst(seed, self.clock);
            self.strikes.retain(|_, s| s.body != body);
            return;
        }
        if stands.distance(eye) > rd::DISTANCE {
            return;
        }
        // A ball dissolving once it burst or went sheds nothing, and its fire and arcs die with it.
        let going = matches!(self.show, crate::appear::Show::Going { .. });
        let whole = if going { self.show.shown() } else { 1.0 };
        // One dissolving, with no impact of its own, bursts as it begins to.
        if going {
            self.rolling.burst(seed, self.clock);
        }
        let rolled = self.rolling.roll(
            seed,
            element,
            stands,
            rd::radius(driver),
            cell,
            self.clock,
            rd::Shows {
                puffs: self.smoke,
                flames: self.fire_bodies,
                going,
                whole,
                object: self.object,
            },
        );
        for (s, mut arc) in rolled.arcs {
            if self.strikes.contains_key(&s)
                || self.strikes.len() >= crate::bolts::MOST
                || self.strikes.values().filter(|s| s.body == body).count() >= rd::ARCS_MOST
            {
                continue;
            }
            (arc.born, arc.life, arc.body, arc.strength, arc.crackle) = (
                self.clock,
                rd::ARC_LIFE,
                body,
                rd::ARC_STRENGTH * whole,
                true,
            );
            self.strikes.insert(s, arc);
        }
    }

    /// Steps what the Rolling Death balls shed to this frame and draws it: their puffs as each
    /// ball's volume, their embers, motes and sparks as balls of light ([`crate::rolling_death`]).
    fn rolling_trails(&mut self, eye: Vec3) {
        use crate::rolling_death as rd;
        let now = self.clock;
        self.rolling.step(now);
        let near = |at: Vec3| crate::spell_ring::near_fade(at.distance(eye));
        for p in &self.rolling.puffs {
            let Some(Some(sprite)) = self.sprites.get(&p.sprite) else {
                continue;
            };
            let age = p.age(now).clamp(0.0, 1.0);
            let reach = p.reach(age);
            let distance = p.at.distance(eye);
            if distance > rd::DISTANCE {
                continue;
            }
            let group = rd::GROUP | p.trail;
            let scale = reach / crate::puffs::PUFF_SIZE;
            let largest = p.radius.1 / crate::puffs::PUFF_SIZE;
            let mut transform = Affine3A::from_scale_rotation_translation(
                Vec3::splat(scale),
                glam::Quat::IDENTITY,
                p.at,
            );
            let mut alpha = rd::strength(p.kind, age);
            if p.kind == crate::puffs::SMOKE {
                transform.matrix3.y_axis.z = largest;
                self.coloured.insert(group, rd::SOOT);
            }
            anchor(&mut transform, p.anchor);
            transform.matrix3.x_axis.y = largest;
            alpha *= near(p.at).max(0.0);
            if alpha <= 0.01 || sprite.half <= 0.0 {
                continue;
            }
            self.external.push(Drawn {
                sprite: p.sprite,
                transform,
                alpha,
                cell: p.cell,
                distance,
                light: false,
                look: Look::Puff(p.kind),
                age,
                seed: p.seed,
                group,
            });
            // Frost's mist whirls flakes and glints of ice, as a frost elemental's snow does.
            if p.kind == crate::puffs::FROST {
                #[allow(clippy::cast_possible_truncation)] // a puff's seconds
                let seconds = (now - p.born) as f32;
                for f in crate::rime::flakes(p.seed, seconds, age, reach, distance) {
                    if f.alpha <= 1e-3 {
                        continue;
                    }
                    let at = p.at + f.offset;
                    self.external.push(Drawn {
                        sprite: p.sprite,
                        transform: Affine3A::from_scale_rotation_translation(
                            Vec3::splat(f.radius / sprite.half.max(1e-3)),
                            glam::Quat::IDENTITY,
                            at,
                        ),
                        alpha: f.alpha,
                        cell: p.cell,
                        distance: at.distance(eye),
                        light: false,
                        look: Look::Flake(u8::from(f.glint)),
                        age,
                        seed: p.seed,
                        group,
                    });
                }
            }
        }
        // The fire balls' flames, fire puffs each on its own card.
        for f in &self.rolling.flames {
            let Some(Some(sprite)) = self.sprites.get(&f.sprite) else {
                continue;
            };
            let age = f.age(now).clamp(0.0, 1.0);
            let distance = f.at.distance(eye);
            if distance > rd::DISTANCE {
                continue;
            }
            self.external.push(Drawn {
                sprite: f.sprite,
                transform: Affine3A::from_scale_rotation_translation(
                    Vec3::splat(f.reach(age) / sprite.half.max(1e-3)),
                    glam::Quat::IDENTITY,
                    f.at,
                ),
                alpha: 1.0,
                cell: f.cell,
                distance,
                light: false,
                look: Look::Fire,
                age,
                seed: f.seed,
                group: 0x4000_0000,
            });
        }
        let embers = self.rolling.embers.iter().map(|e| {
            let (colour, shows) = e.glow(e.age(now));
            (
                e.sprite,
                e.at,
                e.radius,
                e.cell,
                e.seed,
                colour,
                shows,
                crate::spell_fire::EMBER_STRENGTH,
            )
        });
        let sparks = self.rolling.sparks.iter().map(|s| {
            let (colour, shows) = s.glow(s.age(now));
            (
                s.sprite,
                s.at,
                s.radius,
                s.cell,
                s.seed,
                colour,
                shows,
                crate::lava::SPARK_STRENGTH,
            )
        });
        // Each burst's flash: a ball of its colour swelling and dying away.
        let flashes = self.rolling.bursts.iter().map(|b| {
            let (radius, colour, strength, _) = b.flash(b.age(now));
            let s = rd::SPARK_PICTURE;
            (s, b.at, radius, b.cell, b.trail, colour, 1.0, strength)
        });
        let lights: Vec<_> = embers.chain(sparks).chain(flashes).collect();
        for (id, at, radius, cell, seed, colour, shows, strength) in lights {
            let Some(Some(sprite)) = self.sprites.get(&id) else {
                continue;
            };
            let shows = shows * near(at);
            if shows <= 0.01 || strength <= 0.01 {
                continue;
            }
            self.external.push(Drawn {
                sprite: id,
                transform: Affine3A::from_scale_rotation_translation(
                    Vec3::splat(radius / sprite.half.max(1e-3)),
                    glam::Quat::IDENTITY,
                    at,
                ),
                alpha: shows,
                cell,
                distance: at.distance(eye),
                light: false,
                look: heat(colour, strength),
                age: 0.0,
                seed,
                group: 0x4000_0000,
            });
        }
        // A lightning ball's burst throws arcs all round for a moment, held where it burst.
        let bursts = self.rolling.bursts.clone();
        for b in &bursts {
            let body = rd::BURST_BODY - b.trail as usize;
            for (s, mut arc) in b.arcs(now) {
                if self.strikes.contains_key(&s) || self.strikes.len() >= crate::bolts::MOST {
                    continue;
                }
                (arc.born, arc.life, arc.body, arc.strength, arc.crackle) =
                    (now, rd::ARC_LIFE, body, rd::ARC_STRENGTH, true);
                self.strikes.insert(s, arc);
            }
            let mut mine: Vec<(u32, f32)> = self
                .strikes
                .iter()
                .filter(|(_, s)| s.body == body)
                .map(|(&seed, s)| {
                    #[allow(clippy::cast_possible_truncation)] // a share of a strike's life
                    let age = ((now - s.born) / f64::from(s.life)) as f32;
                    (seed, age)
                })
                .filter(|&(_, age)| (0.0..1.0).contains(&age))
                .collect();
            mine.sort_by_key(|m| m.0);
            for (seed, age) in mine {
                let strength = self.strikes.get(&seed).map_or(0.0, |s| s.strength);
                let flash = crate::spell_lightning::flicker(age, seed) * strength;
                let glow = crate::bolts::glow(age) * strength;
                self.struck
                    .push((rd::GROUP | b.trail, b.at, seed, flash, b.cell, glow));
            }
        }
    }

    /// The Rolling Death balls' bursts' light, with the strikes' flashes ([`Self::flashes`]).
    fn rolling_lamps(&mut self) {
        use crate::rolling_death as rd;
        let now = self.clock;
        for b in &self.rolling.bursts {
            let (_, colour, _, light) = b.flash(b.age(now));
            if light <= 1e-3 {
                continue;
            }
            let size = b.radius / 1.8;
            let source = crate::lamps::LampSource {
                client_offset: None,
                kind: crate::lamps::LampKind::Flame,
                offset: Vec3::ZERO,
                colour: crate::spell_fire::light(colour),
                intensity: rd::BURST_LAMP.0 * light,
                falloff: rd::BURST_LAMP.1 * size,
                flicker: crate::lamps::Flicker::Steady,
                shadows: false,
            };
            self.flashes.push(crate::lamps::place(
                &source,
                &Affine3A::from_translation(b.at),
                b.cell,
                u32::MAX,
            ));
        }
    }

    /// A bolt of lightning on `driver` crackling ([`crate::spell_lightning`]): its core, the arcs
    /// it throws back as it flies, and those its impact throws out, held to it at `stands`.
    fn spell_lightning(
        &mut self,
        driver: &MotionDriver,
        cell: u32,
        offset: Vec3,
        eye: Vec3,
        stands: Vec3,
    ) {
        use crate::spell_lightning as sl;
        let body = std::ptr::from_ref(driver) as usize;
        #[allow(clippy::cast_possible_truncation)] // a body's seed
        let seed = body as u32;
        let room = |strikes: &HashMap<u32, crate::bolts::Strike>| {
            strikes.len() < crate::bolts::MOST
                && strikes.values().filter(|s| s.body == body).count() < sl::BODY_MOST
        };
        let mut colour = None;
        for e in driver.particles.iter() {
            let id = sprite_of(&e.info).0;
            let Some(Some(sprite)) = self.sprites.get(&id) else {
                continue;
            };
            if !sl::streak(id, &e.info) {
                continue;
            }
            let c = sl::arc_colour(sprite.colour);
            colour = Some(c);
            let scale = e.info.start_scale.max(e.info.final_scale);
            let o = e.object_origin;
            let origin = Vec3::new(o.x, o.y, o.z) + offset;
            // Its speed, from where its emitter was last frame.
            let mut speed = Vec3::ZERO;
            if let Some(&(was, then)) = self.heads.get(&seed) {
                #[allow(clippy::cast_possible_truncation)] // a frame's seconds
                let dt = (self.clock - then) as f32;
                if dt > 1e-4 && dt < 0.25 {
                    speed = (origin - was) / dt;
                }
            }
            self.heads.insert(seed, (origin, self.clock));
            // Its head where the streak leads: most of its puffs behind it along the flight.
            let ahead = speed.normalize_or(Vec3::ZERO);
            let mut along: Vec<f32> = e
                .live()
                .map(|p| {
                    let q = p.frame.origin;
                    (Vec3::new(q.x, q.y, q.z) + offset - origin).dot(ahead)
                })
                .collect();
            along.sort_by(f32::total_cmp);
            let lead = along.get(along.len() * 85 / 100).copied().unwrap_or(0.0);
            let head = origin + ahead * lead.max(0.0);
            let half = sprite.half.max(1e-3);
            for (r, strength) in [
                (sl::HALO_SIZE * scale, sl::HALO_STRENGTH),
                (sl::CORE_SIZE * scale, sl::CORE_STRENGTH),
            ] {
                self.external.push(Drawn {
                    sprite: id,
                    transform: Affine3A::from_scale_rotation_translation(
                        Vec3::splat(r / half),
                        glam::Quat::IDENTITY,
                        head,
                    ),
                    alpha: 1.0,
                    cell,
                    distance: head.distance(eye),
                    light: false,
                    look: heat(sl::core_colour(c), strength),
                    age: 0.0,
                    seed,
                    group: self.gathered,
                });
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // slots of time
            let slot = (self.clock / sl::ARC_EVERY).max(0.0) as u64;
            let s = sl::arc_seed(seed, slot);
            if speed.length() > 0.5 && !self.strikes.contains_key(&s) && room(&self.strikes) {
                let mut arc = sl::arc(s, head - stands, speed, scale, c);
                #[allow(clippy::cast_precision_loss)] // slots of time
                let born = slot as f64 * sl::ARC_EVERY;
                (arc.born, arc.life, arc.body, arc.strength, arc.crackle) =
                    (born, sl::ARC_LIFE, body, sl::STRENGTH, true);
                self.strikes.insert(s, arc);
            }
        }
        for e in driver.particles.iter() {
            let id = sprite_of(&e.info).0;
            if !(crate::spell_fire::burst(&e.info) && sl::IMPACT_STARS.contains(&id)) {
                continue;
            }
            let Some(first) = e.live().max_by(|a, b| a.lifetime.total_cmp(&b.lifetime)) else {
                continue;
            };
            if first.lifetime > 0.1 {
                continue;
            }
            // Once a burst: its arcs are seeded by its body and its first particle.
            let burst = seed ^ seed_of(first);
            let scale = e.info.start_scale.max(e.info.final_scale);
            let o = e.object_origin;
            let centre = Vec3::new(o.x, o.y, o.z) + offset - stands;
            let c = colour.unwrap_or(sl::VIOLET);
            for (s, mut arc) in sl::burst_arcs(burst, centre, scale, c) {
                if self.strikes.contains_key(&s) || !room(&self.strikes) {
                    continue;
                }
                (arc.born, arc.life, arc.body, arc.strength, arc.crackle) =
                    (self.clock, sl::BURST_LIFE, body, sl::STRENGTH, true);
                self.strikes.insert(s, arc);
            }
        }
    }

    /// Throws the arcs that jump between the sparks a solid body wears
    /// ([`crate::spell_lightning::worn_arc`]), at `worn` from where it stands.
    fn worn_arcs(&mut self, body: usize, worn: &[Vec3], colour: Vec3) {
        use crate::spell_lightning as sl;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // slots of time
        let slot = (self.clock / sl::WORN_EVERY).max(0.0) as u64;
        #[allow(clippy::cast_possible_truncation)] // a body's seed
        let s = sl::arc_seed(body as u32, slot);
        if self.strikes.contains_key(&s)
            || self.strikes.len() >= crate::bolts::MOST
            || self.strikes.values().filter(|s| s.body == body).count() >= sl::WORN_MOST
        {
            return;
        }
        if let Some(mut arc) = sl::worn_arc(s, worn, sl::arc_colour(colour)) {
            #[allow(clippy::cast_precision_loss)] // slots of time
            let born = slot as f64 * sl::WORN_EVERY;
            (arc.born, arc.life, arc.body, arc.strength, arc.crackle) =
                (born, sl::WORN_LIFE, body, sl::WORN_STRENGTH, true);
            self.strikes.insert(s, arc);
        }
    }

    /// A spell on `driver` bending what is behind it ([`crate::spell_haze`]): a Shock Wave's heat
    /// round its ring and from its impact, a Nether Bolt's void round its core and into its impact.
    fn spell_haze(&mut self, driver: &MotionDriver, cell: u32, offset: Vec3, eye: Vec3) {
        use crate::spell_haze as sh;
        #[allow(clippy::cast_possible_truncation)] // a body's seed
        let seed = std::ptr::from_ref(driver) as usize as u32;
        // A Force Bolt shares Shock Wave's scripts but has a look of its own.
        let force = crate::spell_force::is_force(driver);
        for e in driver.particles.iter() {
            let id = sprite_of(&e.info).0;
            let Some(Some(sprite)) = self.sprites.get(&id) else {
                continue;
            };
            let o = e.object_origin;
            let at = Vec3::new(o.x, o.y, o.z) + offset;
            let scale = e.info.start_scale.max(e.info.final_scale);
            let haze = if sh::ring_stream(id, &e.info) && !force {
                let mut speed = Vec3::ZERO;
                if let Some(&(was, then)) = self.heads.get(&seed) {
                    #[allow(clippy::cast_possible_truncation)] // a frame's seconds
                    let dt = (self.clock - then) as f32;
                    if dt > 1e-4 && dt < 0.25 {
                        speed = (at - was) / dt;
                    }
                }
                self.heads.insert(seed, (at, self.clock));
                #[allow(clippy::cast_possible_truncation)] // seconds of a particle's life
                let life = e.info.lifespan as f32;
                (speed.length() > 0.5)
                    // The ring's mesh is one size at every level: the haze rides it there.
                    .then(|| (sh::ring(at, speed, sprite.half, 1.0, life), sh::RING))
            } else if sh::burst(id, &e.info) {
                // A Force Bolt's punch throws a shell of pressed air too ([`Self::spell_force`]).
                let first = e.live().map(|p| p.lifetime).fold(0.0f64, f64::max);
                #[allow(clippy::cast_possible_truncation)] // seconds of a burst
                let shell = sh::shell(at, scale, first as f32);
                shell.map(|s| (s, sh::SHELL))
            } else if sh::nether_stream(id, &e.info) {
                // Where its puffs show most, as a flame's core sits.
                let (sum, weight) = e.live().fold((Vec3::ZERO, 0.0f32), |(s, w), p| {
                    let k = (1.0 - p.translucency).clamp(0.0, 1.0).powi(2) * p.scale;
                    let q = p.frame.origin;
                    (s + (Vec3::new(q.x, q.y, q.z) + offset) * k, w + k)
                });
                (weight > 1e-4).then(|| (sh::void(sum / weight, scale), sh::VOID))
            } else if sh::nether_burst(id, &e.info) {
                let first = e.live().map(|p| p.lifetime).fold(0.0f64, f64::max);
                #[allow(clippy::cast_possible_truncation)] // seconds of a burst
                let shell = sh::implosion(at, scale, first as f32);
                shell.map(|s| (s, sh::VOID_SHELL))
            } else {
                None
            };
            let Some(((transform, strength), kind)) = haze else {
                continue;
            };
            self.external.push(Drawn {
                sprite: id,
                transform,
                alpha: strength,
                cell,
                distance: at.distance(eye),
                light: false,
                look: Look::Haze { kind },
                age: 0.0,
                seed,
                group: self.gathered,
            });
        }
    }

    /// A Frost Bolt on `driver` glowing white ([`crate::spell_frost`]): the light inside its star,
    /// the glints round it, the motes of frost it sheds, and its impact's flash and spray.
    fn spell_frost(&mut self, driver: &MotionDriver, cell: u32, offset: Vec3, eye: Vec3) {
        use crate::spell_frost as sf;
        #[allow(clippy::cast_possible_truncation)] // a body's seed
        let seed = std::ptr::from_ref(driver) as usize as u32;
        let mut lit = false;
        for e in driver.particles.iter() {
            let id = sprite_of(&e.info).0;
            let Some(Some(sprite)) = self.sprites.get(&id) else {
                continue;
            };
            let (stream, burst) = (sf::stream(id, &e.info), sf::burst(id, &e.info));
            if !stream && !burst {
                continue;
            }
            let o = e.object_origin;
            let at = Vec3::new(o.x, o.y, o.z) + offset;
            let scale = e.info.start_scale.max(e.info.final_scale);
            let half = sprite.half.max(1e-3);
            let glow = |look: Look, r: f32, alpha: f32, at: Vec3, out: &mut Vec<Drawn>, group| {
                out.push(Drawn {
                    sprite: id,
                    transform: Affine3A::from_scale_rotation_translation(
                        Vec3::splat(r / half),
                        glam::Quat::IDENTITY,
                        at,
                    ),
                    alpha,
                    cell,
                    distance: at.distance(eye),
                    light: false,
                    look,
                    age: 0.0,
                    seed,
                    group,
                });
            };
            // Its snowflakes, as a frost elemental's snow: each a point of ice, as faint as its
            // picture is, that now and then catches the light.
            for p in e.live() {
                let s = seed_of(p);
                let q = p.frame.origin;
                let flake = Vec3::new(q.x, q.y, q.z) + offset;
                let far = flake.distance(eye);
                let shown = (1.0 - p.translucency).clamp(0.0, 1.0);
                if shown <= 0.01 || far / p.scale > sprite.reach * self.detail {
                    continue;
                }
                let group = self.gathered;
                let point = sf::point(s, scale, far);
                glow(
                    Look::Flake(0),
                    point,
                    shown,
                    flake,
                    &mut self.external,
                    group,
                );
                let flare = sf::sparkle(s, self.clock) * shown;
                if flare > 0.02 && far < sf::SPARKLE_FAR {
                    let r = (sf::SPARKLE_SIZE * scale).max(far * sf::SPARKLE_LEAST);
                    glow(Look::Flake(1), r, flare, flake, &mut self.external, group);
                }
            }
            let mut speed = Vec3::ZERO;
            // One star a body: its first stream lights it.
            if stream && !lit {
                lit = true;
                if let Some(&(was, then)) = self.heads.get(&seed) {
                    #[allow(clippy::cast_possible_truncation)] // a frame's seconds
                    let dt = (self.clock - then) as f32;
                    if dt > 1e-4 && dt < 0.25 {
                        speed = (at - was) / dt;
                    }
                }
                self.heads.insert(seed, (at, self.clock));
                let group = self.gathered;
                // With the lamps lit its clear star glows with its own light from inside
                // (`fs_ice`). Without them a ball of light shines out through the ice, drawn at the
                // star's face toward the eye.
                if !self.lamps_lit {
                    let (r, strength) = sf::core(scale, seed, self.clock);
                    let face = at
                        + (eye - at).normalize_or(Vec3::Z)
                            * (sf::FACE * scale).min(at.distance(eye) / 3.0);
                    glow(
                        heat(sf::WHITE, sf::HALO_STRENGTH * strength),
                        sf::HALO_SIZE * scale,
                        1.0,
                        face,
                        &mut self.external,
                        group,
                    );
                    glow(
                        heat(sf::WHITE, strength),
                        r,
                        1.0,
                        face,
                        &mut self.external,
                        group,
                    );
                }
                for (g, shows) in sf::glints(scale, seed, self.clock) {
                    if shows > 0.02 {
                        let p =
                            at + g + (eye - at - g).normalize_or(Vec3::Z) * sf::FACE * scale * 0.5;
                        glow(
                            heat(Vec3::ONE, 1.0),
                            sf::GLINT_SIZE * scale,
                            shows,
                            p,
                            &mut self.external,
                            group,
                        );
                    }
                }
            } else if stream {
                continue;
            }
            // Motes of frost: from every other flake of its first stream, and every flake of a burst.
            let centre = burst.then_some(at);
            for p in e.live() {
                let s = seed_of(p);
                if (stream && !s.is_multiple_of(2))
                    || self.shed.contains_key(&s)
                    || self.embers.len() >= crate::spell_fire::MOST
                {
                    continue;
                }
                self.shed.insert(s, self.clock);
                let q = p.frame.origin;
                let mut mote = crate::spell_fire::shed(
                    s,
                    Vec3::new(q.x, q.y, q.z) + offset,
                    scale,
                    sf::WHITE,
                    self.clock,
                    cell,
                    centre,
                    speed,
                );
                (mote.sprite, mote.cold) = (id, true);
                self.embers.push(mote);
            }
            if burst {
                let first = e.live().map(|p| p.lifetime).fold(0.0f64, f64::max);
                #[allow(clippy::cast_possible_truncation)] // seconds of a burst
                let k = crate::spell_fire::flash(first as f32);
                if k > 0.0 {
                    let source = crate::lamps::LampSource {
                        client_offset: None,
                        kind: crate::lamps::LampKind::Flame,
                        offset: Vec3::ZERO,
                        colour: sf::WHITE,
                        intensity: crate::spell_fire::FLASH_INTENSITY * k,
                        falloff: crate::spell_fire::FLASH_FALLOFF,
                        flicker: crate::lamps::Flicker::Steady,
                        shadows: false,
                    };
                    let place = Affine3A::from_translation(at);
                    self.glow_lamps
                        .push(crate::lamps::place(&source, &place, cell, u32::MAX));
                }
            }
        }
    }

    /// A Force Bolt on `driver` pushing the air ([`crate::spell_force`]): the light round its dart,
    /// its streaks of speed and the ring of pressed air at its nose as it flies, held to it at
    /// `stands`; and its impact's flash and rays.
    fn spell_force(
        &mut self,
        driver: &MotionDriver,
        cell: u32,
        offset: Vec3,
        eye: Vec3,
        stands: Vec3,
    ) {
        use crate::spell_force as sf;
        use crate::spell_haze as sh;
        if !sf::is_force(driver) {
            return;
        }
        let body = std::ptr::from_ref(driver) as usize;
        #[allow(clippy::cast_possible_truncation)] // a body's seed
        let seed = body as u32;
        for e in driver.particles.iter() {
            let id = sprite_of(&e.info).0;
            let Some(Some(sprite)) = self.sprites.get(&id) else {
                continue;
            };
            let o = e.object_origin;
            let at = Vec3::new(o.x, o.y, o.z) + offset;
            let scale = e.info.start_scale.max(e.info.final_scale);
            let half = sprite.half.max(1e-3);
            if sh::ring_stream(id, &e.info) {
                let mut speed = Vec3::ZERO;
                if let Some(&(was, then)) = self.heads.get(&seed) {
                    #[allow(clippy::cast_possible_truncation)] // a frame's seconds
                    let dt = (self.clock - then) as f32;
                    if dt > 1e-4 && dt < 0.25 {
                        speed = (at - was) / dt;
                    }
                }
                self.heads.insert(seed, (at, self.clock));
                for (r, strength) in [
                    (sf::HALO_SIZE * scale, sf::HALO_STRENGTH),
                    (sf::CORE_SIZE * scale, sf::CORE_STRENGTH),
                ] {
                    self.external.push(Drawn {
                        sprite: id,
                        transform: Affine3A::from_scale_rotation_translation(
                            Vec3::splat(r / half),
                            glam::Quat::IDENTITY,
                            at,
                        ),
                        alpha: 1.0,
                        cell,
                        distance: at.distance(eye),
                        light: false,
                        look: heat(sf::GOLD, strength),
                        age: 0.0,
                        seed,
                        group: self.gathered,
                    });
                }
                if speed.length() < 0.5 {
                    continue;
                }
                // The ring of pressed air at its nose.
                #[allow(clippy::cast_possible_truncation)] // seconds of a particle's life
                let life = e.info.lifespan as f32;
                let ahead = speed.normalize_or(Vec3::Y);
                let nose = at + ahead * sf::NOSE_AHEAD * scale;
                let (transform, strength) =
                    sh::ring(nose, speed, half * sf::NOSE_REACH, scale, life);
                self.external.push(Drawn {
                    sprite: id,
                    transform,
                    alpha: strength,
                    cell,
                    distance: nose.distance(eye),
                    light: false,
                    look: Look::Haze { kind: sh::RING },
                    age: 0.0,
                    seed,
                    group: self.gathered,
                });
                // Its streaks of speed, in fine dashes fading back.
                for (p, shows) in sf::streaks(seed, speed, self.clock) {
                    if shows < 0.02 {
                        continue;
                    }
                    let q = at + p;
                    self.external.push(Drawn {
                        sprite: id,
                        transform: Affine3A::from_scale_rotation_translation(
                            Vec3::splat(sf::DASH_SIZE * scale / half),
                            glam::Quat::IDENTITY,
                            q,
                        ),
                        alpha: shows,
                        cell,
                        distance: q.distance(eye),
                        light: false,
                        look: heat(sf::GOLD, sf::DASH_STRENGTH),
                        age: 0.0,
                        seed,
                        group: self.gathered,
                    });
                }
            } else if sh::burst(id, &e.info) {
                let first = e.live().map(|p| p.lifetime).fold(0.0f64, f64::max);
                #[allow(clippy::cast_possible_truncation)] // seconds of a burst
                let seconds = first as f32;
                if seconds < 0.1 {
                    let s = crate::spell_lightning::arc_seed(seed ^ 0x0BA5_7000, 1);
                    if !self.strikes.contains_key(&s) && self.strikes.len() < crate::bolts::MOST {
                        let mut rays = sf::rays(s, at - stands, scale, sf::GOLD);
                        (rays.born, rays.life, rays.body) = (self.clock, sf::RAY_LIFE, body);
                        self.strikes.insert(s, rays);
                    }
                }
                let k = crate::spell_fire::flash(seconds);
                if k > 0.0 {
                    let source = crate::lamps::LampSource {
                        client_offset: None,
                        kind: crate::lamps::LampKind::Flame,
                        offset: Vec3::ZERO,
                        colour: sf::GOLD,
                        intensity: crate::spell_fire::FLASH_INTENSITY * k,
                        falloff: crate::spell_fire::FLASH_FALLOFF,
                        flicker: crate::lamps::Flicker::Steady,
                        shadows: false,
                    };
                    let place = Affine3A::from_translation(at);
                    self.glow_lamps
                        .push(crate::lamps::place(&source, &place, cell, u32::MAX));
                    // The punch's own light, a moment.
                    self.external.push(Drawn {
                        sprite: id,
                        transform: Affine3A::from_scale_rotation_translation(
                            Vec3::splat(sf::HALO_SIZE * scale * 1.5 / half),
                            glam::Quat::IDENTITY,
                            at,
                        ),
                        alpha: k,
                        cell,
                        distance: at.distance(eye),
                        light: false,
                        look: heat(sf::GOLD, sf::CORE_STRENGTH),
                        age: 0.0,
                        seed,
                        group: self.gathered,
                    });
                }
            }
        }
    }

    /// The suit for `driver` as its parts stand now, fitted to their mesh boxes
    /// ([`prepare_box`]), from those already fitted where it can be.
    pub fn fit(&mut self, driver: &MotionDriver) -> crate::spell_armor::Shell {
        fit(&self.part_boxes, &mut self.fitted, driver)
    }

    /// An armour spell on `driver` drawn as a suit of armour ([`crate::spell_armor`]): the casts
    /// its emitters show begin suits fitted to it, and its suits' pieces are drawn with their
    /// light. Which of its emitters are a drawn cast's retail pictures, by place, are left out.
    fn spell_armor(
        &mut self,
        driver: &MotionDriver,
        cell: u32,
        offset: Vec3,
        eye: Vec3,
    ) -> Vec<bool> {
        use crate::spell_armor as sa;
        #[allow(clippy::cast_possible_truncation)] // a body's seed
        let body = std::ptr::from_ref(driver) as usize as u32;
        let frame = driver.particle_parent_frame();
        let place = crate::asset::object::frame_affine(&frame);
        let stands = Vec3::from(place.translation) + offset;
        if stands.distance(eye) > sa::REACH {
            return Vec::new();
        }
        // The casts begun on it: each one's sign, when its script began, and how long ago.
        let mut found: Vec<(sa::Sign, f64, f64)> = Vec::new();
        for e in driver.particles.iter() {
            let id = sprite_of(&e.info).0;
            let Some(sign) = sa::sign(id, &e.info) else {
                continue;
            };
            if !found.iter().any(|f| (f.1 - e.creation_time).abs() < 0.05) {
                let age = (e.last_update_time - e.creation_time).max(0.0);
                found.push((sign, e.creation_time, age));
            }
        }
        let dressed = if found.is_empty() {
            Vec::new()
        } else {
            driver
                .particles
                .iter()
                .map(|e| {
                    let id = sprite_of(&e.info).0;
                    sa::dressing(id)
                        && found
                            .iter()
                            .any(|(_, began, _)| (e.creation_time - began).abs() < 0.05)
                })
                .collect()
        };
        if found.is_empty() && !self.suits.contains_key(&body) {
            return dressed;
        }
        let now = self.clock;
        let suits = self.suits.entry(body).or_default();
        for (sign, began, age) in found {
            if suits.len() >= sa::BODY_MOST || suits.iter().any(|u| u.began == began) {
                continue;
            }
            let shell = fit(&self.part_boxes, &mut self.fitted, driver);
            #[allow(clippy::cast_possible_truncation)] // a seed from the clock's bits
            let seed = body ^ (began.to_bits() as u32).wrapping_mul(0x9E37_79B9);
            // Its level, from the intensity its script was played at.
            let intensity = sign
                .scripts
                .iter()
                .find_map(|&s| driver.intensity_of(DataId(s)));
            // A Bludgeoning spell, where the client knows it, in its own shade.
            let bludgeoning = sign.scripts.iter().any(|&s| {
                driver.mark_of(DataId(s)) == pyreal_world_data::effect_numbering::MARK_BLUDGEONING
            });
            let sign = if bludgeoning {
                sa::Sign {
                    colour: sign.bludgeoning,
                    ..sign
                }
            } else {
                sign
            };
            suits.push(sa::Suit {
                sign,
                began,
                start: now - age,
                shell,
                seed,
                opacity: sa::opacity(intensity),
                burst: None,
            });
        }
        suits.retain(|u| now - u.start < f64::from(u.sign.kind.seconds()));
        let mut suits = std::mem::take(suits);
        for u in &mut suits {
            let Some(Some(card)) = self.sprites.get(&u.sign.card) else {
                continue;
            };
            let half = card.half.max(1e-3);
            #[allow(clippy::cast_possible_truncation)] // seconds into a cast
            let t = (now - u.start) as f32;
            let tint = crate::sparks::pack(u.sign.colour);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to 15
            let solid = (u.opacity.clamp(0.0, 1.0) * 15.0).round() as u8;
            let rot = place.matrix3;
            // Its plates where the body's parts stand now.
            let to_body = place.inverse();
            let now_plates = sa::plates(&u.shell, |k| match k {
                Some(k) => driver
                    .part_array
                    .parts
                    .get(k)
                    .map(|p| to_body * crate::asset::object::frame_affine(&p.pos)),
                None => Some(Affine3A::IDENTITY),
            });
            for (k, q) in u.pieces(&now_plates, t).iter().enumerate() {
                if q.shows <= 0.004 {
                    continue;
                }
                let at = place.transform_point3(q.at) + offset;
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to 255
                let flash = (q.flash.clamp(0.0, 1.0) * 255.0).round() as u8;
                #[allow(clippy::cast_possible_truncation)] // a piece's number
                let seed = u.seed ^ (k as u32).wrapping_mul(0x2545_F491);
                self.external.push(Drawn {
                    sprite: u.sign.card,
                    transform: Affine3A::from_cols(
                        (rot * q.across / half).into(),
                        (rot * q.normal).into(),
                        (rot * q.up / half).into(),
                        at.into(),
                    ),
                    alpha: q.shows,
                    cell,
                    distance: at.distance(eye),
                    light: false,
                    look: Look::Shard {
                        tint,
                        shape: q.shape,
                        flash,
                        solid,
                    },
                    age: 0.0,
                    seed,
                    group: self.gathered,
                });
            }
            let k = sa::light(u.sign.kind, t);
            if k > 0.01 {
                let source = crate::lamps::LampSource {
                    client_offset: None,
                    kind: crate::lamps::LampKind::Flame,
                    offset: Vec3::ZERO,
                    colour: u.sign.colour,
                    intensity: sa::LAMP_INTENSITY * k,
                    falloff: sa::LAMP_FALLOFF * u.shell.size,
                    flicker: crate::lamps::Flicker::Steady,
                    shadows: false,
                };
                let at =
                    Affine3A::from_translation(place.transform_point3(u.shell.middle) + offset);
                self.glow_lamps
                    .push(crate::lamps::place(&source, &at, cell, u32::MAX));
            }
        }
        if suits.is_empty() {
            self.suits.remove(&body);
        } else {
            self.suits.insert(body, suits);
        }
        dressed
    }

    /// A ring spell's wave on `driver` dressed as its bolt along its front ([`crate::spell_ring`]),
    /// its arcs held to it at `stands`; and gathered with its cast, whose ring its dressing
    /// lies along and spins with ([`Self::hoops`]).
    #[allow(clippy::too_many_lines)]
    fn spell_ring(&mut self, driver: &MotionDriver, cell: u32, eye: Vec3, stands: Vec3) {
        use crate::spell_ring as sr;
        use crate::spell_ring::Ring;
        let body = std::ptr::from_ref(driver) as usize;
        #[allow(clippy::cast_possible_truncation)] // a body's seed
        let seed = body as u32;
        // Its wave: a ring's band streamed along it, Shock Wave's puff, or a strike's trail.
        let Some(e) = driver.particles.iter().find(|e| {
            let id = sprite_of(&e.info).0;
            sr::wave(id, &e.info).is_some()
                || sr::streamed_band(id, &e.info)
                || self.hoops && sr::strike(id, &e.info).is_some()
        }) else {
            return;
        };
        let picture = sprite_of(&e.info).0;
        // A strike dresses as its ring, with that ring's band, once its cast rings round.
        let struck = sr::strike(picture, &e.info).filter(|_| self.hoops);
        let ring = sr::wave(picture, &e.info).or(struck);
        let id = struck.map_or(picture, sr::band_of);
        let band =
            (self.hoops && (struck.is_some() || sr::streamed_band(picture, &e.info))).then_some(id);
        // Its band rides the wave's body; its emitter's origin trails behind it.
        let head = stands;
        let mut speed = Vec3::ZERO;
        if let Some(&(was, then)) = self.heads.get(&seed) {
            #[allow(clippy::cast_possible_truncation)] // a frame's seconds
            let dt = (self.clock - then) as f32;
            if dt > 1e-4 && dt < 0.25 {
                speed = (head - was) / dt;
            }
        }
        self.heads.insert(seed, (head, self.clock));
        // Once it stops, its band ends or it goes, what it wears fades out where it was
        // heading, unless its impact stands for its going.
        let moving = speed.length() >= 0.5 && !e.stopped;
        let shows = if moving {
            let clock = self.clock;
            let w = self.waves.entry(seed).or_insert(sr::Wave {
                speed,
                calm: None,
                seen: clock,
                from: head,
                born: clock,
            });
            (w.speed, w.calm, w.seen) = (speed, None, clock);
            1.0
        } else {
            let fades = self.fade_out && !crate::appear::ended_in_impact(driver);
            let Some(w) = self.waves.get_mut(&seed).filter(|_| fades) else {
                return;
            };
            w.seen = self.clock;
            speed = w.speed;
            let since = *w.calm.get_or_insert(self.clock);
            #[allow(clippy::cast_possible_truncation)] // seconds of a fade
            let shows = crate::appear::calming((self.clock - since) as f32);
            if shows <= 0.0 {
                return;
            }
            shows
        };
        if let Some(w) = self.waves.get(&seed) {
            self.pieces.push(sr::Piece {
                seed,
                band,
                ring,
                head,
                ahead: speed,
                from: w.from,
                born: w.born,
                shows,
                cell,
                strike: struck.is_some(),
            });
        }
        let Some(ring) = ring else {
            return;
        };
        if struck.is_some() && !self.rounds.contains_key(&seed) {
            return;
        }
        let (Some(Some(sprite)), Some(Some(card))) =
            (self.sprites.get(&id), self.sprites.get(&sr::CARD))
        else {
            return;
        };
        // Along its cast's ring, spinning with it, once it has one; else straight across.
        let round = self.rounds.get(&seed).copied().filter(|_| self.hoops);
        let spun = round.map_or(0.0, |r| r.spun(self.clock));
        let ahead = Vec3::new(speed.x, speed.y, 0.0).normalize_or(Vec3::Y);
        let front = |u: f32| match round {
            Some(r) => r.front(head, u, spun),
            None => (sr::front(head, speed, u), ahead),
        };
        let edge = |u: f32| {
            let (at, out) = front(u);
            at + out * sr::EDGE_AHEAD + Vec3::Z * sr::EDGE_ABOVE
        };
        // How fast its ring carries a point on it round, metres a second.
        let whirl = |at: Vec3, out: Vec3| match round {
            Some(r) => {
                Vec3::Z.cross(out)
                    * sr::SPIN
                    * Vec3::new(at.x - r.centre.x, at.y - r.centre.y, 0.0).length()
            }
            None => Vec3::ZERO,
        };
        let (drawn, lamps) = (self.external.len(), self.glow_lamps.len());
        // Its glows, embers and motes are drawn on a card: its band is a curved mesh.
        let half = card.half.max(1e-3);
        let colour = sr::light(ring, sprite.fire.unwrap_or(sprite.colour));
        let group = self.gathered;
        let glow = |at: Vec3, r: f32, look: Look, alpha: f32| Drawn {
            sprite: sr::CARD,
            transform: Affine3A::from_scale_rotation_translation(
                Vec3::splat(r / half),
                glam::Quat::IDENTITY,
                at,
            ),
            alpha: alpha * sr::near_fade(at.distance(eye)),
            cell,
            distance: at.distance(eye),
            light: false,
            look,
            age: 0.0,
            seed,
            group,
        };
        // Its light on the ground, and the glow along its front.
        if let Some(c) = colour {
            let source = crate::lamps::LampSource {
                client_offset: None,
                kind: crate::lamps::LampKind::Flame,
                offset: Vec3::ZERO,
                colour: c,
                intensity: sr::LIGHT_INTENSITY,
                falloff: sr::LIGHT_FALLOFF,
                flicker: crate::lamps::Flicker::Steady,
                shadows: false,
            };
            let place = Affine3A::from_translation(head);
            self.glow_lamps
                .push(crate::lamps::place(&source, &place, cell, u32::MAX));
            for k in 0..sr::GLOWS {
                let (at, _) = front(sr::spaced(k, sr::GLOWS));
                self.external
                    .push(glow(at, sr::GLOW_SIZE, heat(c, sr::GLOW_STRENGTH), 1.0));
            }
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // slots of time
        let slot = (self.clock / sr::EVERY).max(0.0) as u64;
        let s = sr::slot_seed(seed, slot);
        let fresh = moving && !self.shed.contains_key(&s);
        let (at, out) = front(sr::along(s));
        // What it sheds flies on out and is flung round as its ring spins.
        let flung = speed + whirl(at, out) * sr::FLING;
        match ring {
            Ring::Flame | Ring::Frost if fresh && self.embers.len() < crate::spell_fire::MOST => {
                self.shed.insert(s, self.clock);
                let cold = ring == Ring::Frost;
                let c = colour.unwrap_or(Vec3::ONE);
                let size = if cold {
                    sr::MOTE_SCALE
                } else {
                    sr::EMBER_SCALE
                };
                let mut ember =
                    crate::spell_fire::shed(s, at, size, c, self.clock, cell, None, flung);
                (ember.sprite, ember.cold) = (sr::CARD, cold);
                self.embers.push(ember);
            }
            Ring::Acid
                if fresh
                    && slot.is_multiple_of(sr::DROP_ODDS)
                    && self.blood.drips.len() < DRIP_MOST =>
            {
                self.shed.insert(s, self.clock);
                self.blood.drips.push(Drip {
                    ball: s,
                    under: [0.0; 2],
                    group,
                    cell,
                    at,
                    fall: 0.0,
                    radius: DRIP_RADIUS[0] + (DRIP_RADIUS[1] - DRIP_RADIUS[0]) * unit(s ^ 0x3D),
                    born: self.clock,
                    floor: at.z - 3.0,
                    hung: false,
                    kind: crate::spell_acid::KIND,
                    sprite: crate::spell_acid::ACID[0],
                });
            }
            Ring::Lightning
                if fresh
                    && self.strikes.len() < crate::bolts::MOST
                    && self.strikes.values().filter(|a| a.body == body).count() < sr::ARC_MOST =>
            {
                self.shed.insert(s, self.clock);
                let c = crate::spell_lightning::arc_colour(sprite.colour);
                let mut arc = sr::arc(s, at - stands, out, c);
                #[allow(clippy::cast_precision_loss)] // slots of time
                let born = slot as f64 * sr::EVERY;
                (arc.born, arc.life, arc.body, arc.strength, arc.crackle) = (
                    born,
                    crate::spell_lightning::ARC_LIFE,
                    body,
                    crate::spell_lightning::STRENGTH,
                    true,
                );
                self.strikes.insert(s, arc);
            }
            Ring::Shock => {
                let ring = crate::spell_haze::RINGS[0];
                let ring_half = match self.sprites.get(&ring) {
                    Some(Some(r)) => Some(r.half.max(1e-3)),
                    _ => None,
                };
                for k in 0..sr::SHOCK_HOOPS {
                    let (at, out) = front(sr::spaced(k, sr::SHOCK_HOOPS));
                    // Shock Wave's ring across it, facing its flight.
                    if let Some(rh) = ring_half {
                        self.external.push(Drawn {
                            sprite: ring,
                            transform: Affine3A::from_scale_rotation_translation(
                                Vec3::splat(sr::SHOCK_REACH / rh),
                                glam::Quat::from_rotation_arc(Vec3::Y, out),
                                at,
                            ),
                            alpha: sr::SHOCK_RING_SHOWS * sr::near_fade(at.distance(eye)),
                            cell,
                            distance: at.distance(eye),
                            light: false,
                            look: Look::Picture,
                            age: 0.0,
                            seed,
                            group,
                        });
                    }
                    let (transform, strength) = crate::spell_haze::ring(
                        at,
                        out * speed.length(),
                        sr::SHOCK_REACH,
                        1.0,
                        sr::SHOCK_LIFE,
                    );
                    self.external.push(Drawn {
                        sprite: id,
                        transform,
                        alpha: strength,
                        cell,
                        distance: at.distance(eye),
                        light: false,
                        look: Look::Haze {
                            kind: crate::spell_haze::RING,
                        },
                        age: 0.0,
                        seed,
                        group,
                    });
                }
            }
            Ring::Force => {
                for k in 0..sr::STREAK_POINTS {
                    let u = sr::spaced(k, sr::STREAK_POINTS);
                    let from = edge(u);
                    let (at, out) = front(u);
                    let rush = (speed + whirl(at, out) * sr::FLING) * sr::STREAK_RUSH;
                    for (p, shows) in crate::spell_force::streaks(seed ^ k, rush, self.clock) {
                        if shows < 0.02 {
                            continue;
                        }
                        self.external.push(glow(
                            from + p,
                            sr::DASH_SIZE,
                            heat(sr::DASH, 1.0),
                            shows,
                        ));
                    }
                }
            }
            _ => {}
        }
        // Glints twinkling along a Blade Ring's front and a Frost Ring's.
        let glint = match ring {
            Ring::Blade => Some((sr::BLADE_GLINT, sr::BLADE_GLINT_SIZE)),
            Ring::Frost => Some((crate::spell_frost::WHITE, sr::GLINT_SIZE)),
            _ => None,
        };
        if let Some((c, r)) = glint {
            for (u, shows) in sr::glints(seed, self.clock) {
                if shows > 0.02 {
                    self.external.push(glow(edge(u), r, heat(c, 1.0), shows));
                }
            }
        }
        if shows < 1.0 {
            for d in &mut self.external[drawn..] {
                d.alpha *= shows;
            }
            for l in &mut self.glow_lamps[lamps..] {
                crate::appear::dim(l, shows);
            }
        }
    }

    /// Each ring spell's cast drawn as one ring ([`crate::spell_ring::hoop`]): its waves'
    /// bands laid round the circle they fly out on, spinning, with echoes behind it as it spins
    /// and a fainter hoop inside it spinning the other way. Notes each wave's ring for its
    /// dressing next frame.
    fn hoops(&mut self, eye: Vec3, planes: &[Vec4]) {
        use crate::spell_ring as sr;
        let mut pieces = std::mem::take(&mut self.pieces);
        pieces.sort_by_key(|p| p.seed);
        pieces.dedup_by_key(|p| p.seed);
        self.rounds.clear();
        let clock = self.clock;
        self.ringed.retain(|_, seen| clock - *seen < 1.0);
        for (round, members) in sr::casts(&pieces) {
            for &j in &members {
                self.rounds.insert(pieces[j].seed, round);
                if pieces[j].strike {
                    self.ringed.insert(pieces[j].seed, clock);
                }
            }
            let first = &pieces[members[0]];
            let shows = members.iter().map(|&j| pieces[j].shows).fold(0.0, f32::max);
            if shows <= 0.0 || round.radius < 0.05 {
                continue;
            }
            // A Shock Ring's wave is a puff, no band: its ring is heat haze lying round it.
            if first.ring == Some(sr::Ring::Shock) {
                for (k, (reach, strength)) in sr::SHOCK_HAZE.into_iter().enumerate() {
                    let r = round.radius * reach;
                    let at = round.centre + Vec3::Z * sr::EDGE_ABOVE;
                    if planes.iter().any(|q| q.truncate().dot(at) + q.w < -r * 1.5) {
                        continue;
                    }
                    self.live += 1;
                    self.drawn.push(Drawn {
                        sprite: sr::WAVES[4].0,
                        transform: Affine3A::from_scale_rotation_translation(
                            Vec3::splat(r),
                            round.tilt(),
                            at,
                        ),
                        alpha: strength * shows,
                        cell: first.cell,
                        distance: at.distance(eye),
                        light: false,
                        look: Look::Haze {
                            kind: crate::spell_haze::RING,
                        },
                        age: 0.0,
                        #[allow(clippy::cast_possible_truncation)] // a few
                        seed: first.seed ^ k as u32,
                        group: 0x4000_0001,
                    });
                }
            }
            if first.ring == Some(sr::Ring::Shock) {
                let picture = crate::spell_haze::RINGS[0];
                if let Some(Some(rs)) = self.sprites.get(&picture) {
                    let half = rs.half.max(1e-3);
                    let spun = round.spun(self.clock);
                    for (reach, strength) in sr::SHOCK_FLAT {
                        let r = round.radius * reach;
                        let at = round.centre + Vec3::Z * sr::EDGE_ABOVE;
                        if planes.iter().any(|q| q.truncate().dot(at) + q.w < -r * 1.5) {
                            continue;
                        }
                        self.live += 1;
                        self.drawn.push(Drawn {
                            sprite: picture,
                            transform: Affine3A::from_scale_rotation_translation(
                                Vec3::splat(r / (half * sr::SHOCK_FLAT_SPAN)),
                                round.tilt()
                                    * glam::Quat::from_rotation_z(spun * reach)
                                    * glam::Quat::from_rotation_arc(Vec3::Y, Vec3::Z),
                                at,
                            ),
                            alpha: strength * shows,
                            cell: first.cell,
                            distance: at.distance(eye),
                            light: false,
                            look: Look::Picture,
                            age: 0.0,
                            seed: first.seed,
                            group: 0x4000_0001,
                        });
                    }
                }
            }
            let Some(band) = first.band else {
                continue;
            };
            let spun = round.spun(self.clock);
            #[allow(clippy::cast_possible_truncation)] // a ring's few seconds
            let lean_at = spun * sr::WOBBLE_RATE;
            let lean = round.tilt()
                * glam::Quat::from_axis_angle(
                    Vec3::new(cosf(lean_at), sinf(lean_at), 0.0),
                    sr::WOBBLE,
                );
            let (centre, cell, seed) = (round.centre, first.cell, first.seed);
            // Its band's last streamed copies outlive its emitter: it holds a little longer.
            let shows = shows.sqrt();
            let mut put = |radius: f32, turn: f32, alpha: f32| {
                let (step, widen) = sr::hoop_step(radius);
                let Some(id) = sr::hoop_id(band, step) else {
                    return;
                };
                let Some(Some(sprite)) = self.sprites.get(&id) else {
                    return;
                };
                let bound = sprite.bound * widen;
                if planes
                    .iter()
                    .any(|q| q.truncate().dot(centre) + q.w < -bound)
                {
                    return;
                }
                self.live += 1;
                self.drawn.push(Drawn {
                    sprite: id,
                    transform: Affine3A::from_rotation_translation(lean, centre)
                        * Affine3A::from_rotation_z(turn)
                        * Affine3A::from_scale(Vec3::new(widen, widen, 1.0)),
                    alpha,
                    cell,
                    distance: centre.distance(eye),
                    light: false,
                    look: Look::Picture,
                    age: 0.0,
                    seed,
                    group: 0x4000_0001,
                });
            };
            for k in 0..=sr::ECHOES {
                #[allow(clippy::cast_precision_loss)] // a few
                let (k, n) = (k as f32, (sr::ECHOES + 1) as f32);
                let alpha = if k == 0.0 {
                    1.0
                } else {
                    sr::ECHO_SHOWS * (1.0 - k / n)
                };
                put(
                    (round.radius - round.speed * sr::TRAIL_EVERY * k).max(0.1),
                    spun - sr::SPIN * sr::ECHO_EVERY * k,
                    alpha * shows,
                );
            }
            put(
                round.radius * sr::INNER,
                spun * sr::INNER_SPIN,
                sr::INNER_SHOWS * shows,
            );
            // Streaks of light whipping round it, each trailing back round the ring.
            let colour = self.sprites.get(&band).and_then(Option::as_ref).map(|s| {
                let c = s.fire.unwrap_or(s.colour);
                match first.ring {
                    Some(r) => sr::light(r, c).unwrap_or(Vec3::ONE),
                    None => c / c.max_element().max(1e-6),
                }
            });
            let card = match self.sprites.get(&sr::CARD) {
                Some(Some(c)) => Some(c.half.max(1e-3)),
                _ => None,
            };
            if let (Some(c), Some(half)) = (colour, card) {
                for k in 0..sr::STREAKS {
                    #[allow(clippy::cast_precision_loss)] // a few
                    let at = spun * 1.6 + k as f32 * std::f32::consts::TAU / sr::STREAKS as f32;
                    for g in 0..sr::STREAK_GLOWS {
                        #[allow(clippy::cast_precision_loss)] // a few
                        let t = g as f32 / sr::STREAK_GLOWS as f32;
                        let a = at - t * sr::STREAK_TAIL;
                        let p =
                            lean * Vec3::new(
                                cosf(a) * round.radius,
                                sinf(a) * round.radius,
                                sr::EDGE_ABOVE,
                            ) + centre;
                        let r = sr::STREAK_SIZE * (1.0 - 0.6 * t);
                        self.external.push(Drawn {
                            sprite: sr::CARD,
                            transform: Affine3A::from_scale_rotation_translation(
                                Vec3::splat(r / half),
                                glam::Quat::IDENTITY,
                                p,
                            ),
                            alpha: shows * (1.0 - t) * sr::near_fade(p.distance(eye)),
                            cell,
                            distance: p.distance(eye),
                            light: false,
                            look: heat(c, sr::STREAK_STRENGTH),
                            age: 0.0,
                            seed,
                            group: 0x4000_0001,
                        });
                    }
                }
            }
        }
    }

    /// Bursts the lava's sparks when the time comes ([`crate::lava::burst_site`]), steps them to
    /// this frame and draws them ([`crate::lava::Spark`]).
    fn lava_sparks(&mut self, eye: Vec3) {
        let now = self.clock;
        #[allow(clippy::cast_possible_truncation)] // a frame's seconds
        let dt = (now - self.sparks_at).clamp(0.0, 0.1) as f32;
        self.sparks_at = now;
        let (n, next) = self.bursts;
        if self.lava && now >= next {
            let sprite = crate::lava::SPARK_PICTURE;
            if let (Some(Some(_)), Some((at, cell))) = (
                self.sprites.get(&sprite),
                crate::lava::burst_site(&self.lava_pools, eye, n),
            ) {
                if self.sparks.len() < crate::lava::MOST_SPARKS {
                    self.sparks
                        .extend(crate::lava::pop(SPARK_SEED, n, at, now, cell, sprite));
                }
            }
            // With no lava near, look again in a second.
            let lava = crate::lava::near_lava(&self.lava_pools, eye);
            let gap = crate::lava::burst_gap(n, lava).unwrap_or(1.0);
            self.bursts = (n.wrapping_add(1), now + gap);
        }
        self.sparks.retain_mut(|s| {
            s.step(dt);
            s.age(now) < 1.0
        });
        for s in &self.sparks {
            let Some(Some(sprite)) = self.sprites.get(&s.sprite) else {
                continue;
            };
            let (colour, shows) = s.glow(s.age(now));
            if shows <= 0.01 {
                continue;
            }
            self.external.push(Drawn {
                sprite: s.sprite,
                transform: Affine3A::from_scale_rotation_translation(
                    Vec3::splat(s.radius / sprite.half.max(1e-3)),
                    glam::Quat::IDENTITY,
                    s.at,
                ),
                alpha: shows,
                cell: s.cell,
                distance: s.at.distance(eye),
                light: false,
                look: heat(colour, crate::lava::SPARK_STRENGTH),
                age: 0.0,
                seed: s.seed,
                group: 0x4000_0000,
            });
        }
    }

    /// Steps the spells' embers to this frame and draws them ([`crate::spell_fire::Ember`]).
    fn embers(&mut self, eye: Vec3) {
        let now = self.clock;
        #[allow(clippy::cast_possible_truncation)] // a frame's seconds
        let dt = (now - self.embers_at).clamp(0.0, 0.1) as f32;
        self.embers_at = now;
        self.shed
            .retain(|_, t| now - *t < crate::spell_fire::REMEMBERED);
        self.heads.retain(|_, (_, t)| now - *t < 1.0);
        self.waves.retain(|_, w| now - w.seen < 1.0);
        self.suits.retain(|_, v| {
            v.retain(|u| now - u.start < f64::from(u.sign.kind.seconds()));
            !v.is_empty()
        });
        self.embers.retain_mut(|e| {
            e.step(dt);
            e.age(now) < 1.0
        });
        for e in &self.embers {
            let Some(Some(sprite)) = self.sprites.get(&e.sprite) else {
                continue;
            };
            let (colour, shows) = e.glow(e.age(now));
            // One drifting past the eye would fill the screen.
            let shows = shows * crate::spell_ring::near_fade(e.at.distance(eye));
            if shows <= 0.01 {
                continue;
            }
            self.external.push(Drawn {
                sprite: e.sprite,
                transform: Affine3A::from_scale_rotation_translation(
                    Vec3::splat(e.radius / sprite.half.max(1e-3)),
                    glam::Quat::IDENTITY,
                    e.at,
                ),
                alpha: shows,
                cell: e.cell,
                distance: e.at.distance(eye),
                light: false,
                look: heat(colour, crate::spell_fire::EMBER_STRENGTH),
                age: 0.0,
                seed: e.seed,
                group: 0x4000_0000,
            });
        }
    }

    /// Steps the blood dripping from the gathered blood balls and adds the drops to them: each
    /// ball now and then swells a drop under it, which lets go and falls to its body's feet.
    fn drip(&mut self, eye: Vec3) {
        let (now, last) = (self.blood.now, self.blood.dripped);
        self.blood.dripped = now;
        #[allow(clippy::cast_possible_truncation)] // a frame's seconds
        let dt = (now - last).clamp(0.0, 0.1) as f32;
        // Blood drips, and acid.
        let balls: Vec<(u32, Vec3, f32, u32, u32, u8, u32)> = self
            .external
            .iter()
            .filter_map(|d| match d.look {
                Look::Blob(k) if k == 1 || k == crate::spell_acid::KIND => Some((d, k)),
                _ => None,
            })
            .map(|(d, k)| {
                let r = d.transform.matrix3.x_axis.length() * ball_size(k) * d.alpha.sqrt();
                (
                    d.seed,
                    Vec3::from(d.transform.translation),
                    r,
                    d.group,
                    d.cell,
                    k,
                    d.sprite,
                )
            })
            .collect();
        let floors = std::mem::take(&mut self.blood.floors);
        if last > 0.0 && now > last {
            for &(seed, at, _, group, cell, kind, sprite) in &balls {
                let phase = f64::from(unit(seed)) * DRIP_BEAT;
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // beats
                let (k0, k1) = (
                    ((last + phase) / DRIP_BEAT) as u32,
                    ((now + phase) / DRIP_BEAT) as u32,
                );
                let h = seed ^ k1.wrapping_mul(0x2C1B_3C6D);
                if k1 == k0 || h % DRIP_ODDS != 0 || self.blood.drips.len() >= DRIP_MOST {
                    continue;
                }
                let floor = floors
                    .iter()
                    .find(|f| f.0 == group)
                    .map_or(at.z - 3.0, |f| f.1);
                let a = unit(h ^ 0x51) * std::f32::consts::TAU;
                let spread = 0.45 * unit(h ^ 0xA7).sqrt();
                self.blood.drips.push(Drip {
                    ball: seed,
                    under: [cosf(a) * spread, sinf(a) * spread],
                    group,
                    cell,
                    at,
                    fall: 0.0,
                    radius: DRIP_RADIUS[0] + (DRIP_RADIUS[1] - DRIP_RADIUS[0]) * unit(h ^ 0x3D),
                    born: now,
                    floor,
                    hung: true,
                    kind,
                    sprite,
                });
            }
        }
        let mut out = Vec::new();
        self.blood.drips.retain_mut(|d| {
            #[allow(clippy::cast_possible_truncation)] // seconds of a drop's life
            let age = (now - d.born) as f32;
            let mut r = d.radius;
            if d.hung {
                match balls.iter().find(|b| b.0 == d.ball) {
                    Some(&(_, at, br, group, cell, _, _)) if age < DRIP_HANG => {
                        let t = age / DRIP_HANG;
                        let grow = t * t * (3.0 - 2.0 * t);
                        r *= grow.max(0.05);
                        // Hangs from the ball's underside, sagging as it fills.
                        let down = (1.0 - hypotf(d.under[0], d.under[1])).max(0.0).sqrt();
                        d.at = at
                            + Vec3::new(
                                d.under[0] * br,
                                d.under[1] * br,
                                -down * br - r * 0.9 * grow,
                            );
                        d.group = group;
                        d.cell = cell;
                    }
                    _ => d.hung = false,
                }
            } else {
                d.fall += GRAVITY * dt;
                d.at.z -= d.fall * dt;
            }
            if d.at.z - r <= d.floor {
                return false;
            }
            out.push(Drawn {
                sprite: d.sprite,
                transform: Affine3A::from_scale_rotation_translation(
                    Vec3::splat(r / ball_size(d.kind)),
                    glam::Quat::IDENTITY,
                    d.at,
                ),
                alpha: 1.0,
                cell: d.cell,
                distance: d.at.distance(eye),
                light: false,
                look: Look::Blob(d.kind),
                age: 0.0,
                seed: d.ball,
                group: d.group,
            });
            true
        });
        self.external.extend(out);
    }

    /// Vapour run `run`'s balls ([`Self::puff_runs`]): each one's centre and reach, metres.
    #[must_use]
    pub fn run_balls(&self, run: PuffRun) -> Vec<(Vec3, f32)> {
        let (first, count) = (run.0 as usize, run.1 as usize);
        self.instances
            .get(first..first + count)
            .unwrap_or(&[])
            .iter()
            .filter_map(|&(i, _)| self.drawn.get(i))
            .map(|d| {
                (
                    Vec3::from(d.transform.translation),
                    d.transform.matrix3.x_axis.x * crate::puffs::PUFF_SIZE,
                )
            })
            .collect()
    }

    /// Vapour run `run`'s kind ([`crate::puffs`]).
    #[must_use]
    pub fn run_kind(&self, run: PuffRun) -> u8 {
        #[allow(clippy::cast_possible_truncation)] // five bits
        self.instances
            .get(run.0 as usize)
            .map_or(0, |&(_, word)| ((word >> 23) & 31) as u8)
    }

    /// This frame's particles as the GPU reads them.
    #[must_use]
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.instances.len() * 64);
        for &(i, word) in &self.instances {
            // A strike's record: its rows as they stand.
            if let Some((rows, alpha, cell, flags)) = i
                .checked_sub(self.drawn.len())
                .and_then(|r| self.records.get(r))
            {
                for v in rows {
                    out.extend_from_slice(&v.to_le_bytes());
                }
                for w in [word, alpha.to_bits(), *cell, *flags] {
                    out.extend_from_slice(&w.to_le_bytes());
                }
                continue;
            }
            let p = &self.drawn[i];
            let m = p.transform.matrix3;
            let t = p.transform.translation;
            for row in [
                [m.x_axis.x, m.y_axis.x, m.z_axis.x, t.x],
                [m.x_axis.y, m.y_axis.y, m.z_axis.y, t.y],
                [m.x_axis.z, m.y_axis.z, m.z_axis.z, t.z],
            ] {
                for v in row {
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to 1023
            let age = (p.age.clamp(0.0, 1.0) * 1023.0) as u32;
            // A light sprite's seed is whether its picture is warm (firelight) or a magic lamp's.
            let seed = if p.light {
                u32::from(
                    matches!(self.sprites.get(&p.sprite), Some(Some(s)) if crate::lamps::warm(s.colour)),
                )
            } else {
                p.seed
            };
            // The seed's 17 bits, then whether it is a glow and its shape; fire sets bits 0 and 1.
            // A volume's ball never has bit 0, which marks its run's strike lines.
            let ball = matches!(p.look, Look::Puff(_));
            let mut flags = u32::from((p.light && !ball) || p.look == Look::Fire)
                | u32::from(p.look == Look::Smoke || p.look == Look::Fire) << 1
                | age << 2
                | u32::from(p.look == Look::Mist) << 12
                | (seed & 0x1_FFFF) << 13
                | match p.look {
                    Look::Glow(kind) | Look::Flake(kind) => 1 << 30 | u32::from(kind) << 31,
                    Look::Sigil { .. } => 3 << 30,
                    Look::Spark { .. } | Look::Heat { .. } => 1 << 30,
                    _ => 0,
                };
            // A sigil's mark: light's, a star's and mist's bits, never a lamp's; its shape in its
            // seed's top five bits.
            if let Look::Sigil { shape, .. } = p.look {
                flags = (flags & !(1 | 31 << 25)) | 4096 | u32::from(shape & 31) << 25;
            }
            // A veil's mark in its seed's top bit.
            if p.look == Look::Veil {
                flags = (flags & !VEIL_FLAG) | VEIL_FLAG;
            }
            // A haze's kind.
            if let Look::Haze { kind } = p.look {
                flags = u32::from(kind);
            }
            // An armour spell's panel: light's bit and mist's without smoke's, and its shape.
            if let Look::Shard { shape, .. } = p.look {
                flags = SHARD_FLAGS | age << 2 | u32::from(shape & 3) << 13;
            }
            // A beam: smoke's bit and mist's at once without the light's, its age and seed.
            if p.look == Look::Beam {
                flags = BEAM_FLAGS | age << 2 | (p.seed & 0x1_FFFF) << 13;
            }
            // A beacon's part rides in its seed's low two bits, under bit 31 alone.
            if let Look::Beacon(part) = p.look {
                flags = 1 << 31 | age << 2 | ((p.seed << 2 | u32::from(part)) & 0x1_FFFF) << 13;
            }
            // Smoke and dust carry their picture's colour in place of their seed.
            let own = self.coloured_drawn.get(&p.group).copied();
            if let (Look::Puff(k), Some(Some(s))) = (p.look, self.sprites.get(&p.sprite)) {
                if (crate::puffs::SMOKE..crate::puffs::HAZE).contains(&k)
                    || k == crate::puffs::CROWN
                {
                    let c = own.map_or(s.colour, |c| crate::pack::smoke_of(c, s.colour));
                    flags = age << 2 | crate::puffs::tint_bits(c) << 16;
                }
            }
            // A portal's colour rides in its seed; a mote is mist and smoke at once, its look's
            // word its alpha ([`crate::gates`]).
            match p.look {
                Look::Puff(crate::puffs::GATE) => flags = p.seed << 16,
                Look::Mote => flags = 2 | 4096,
                _ => {}
            }
            // A glow's alpha word carries its picture's colour and strength ([`crate::glow::Glow::word`]).
            let alpha = match (p.look, self.sprites.get(&p.sprite)) {
                (Look::Mote, _) => p.seed,
                (Look::Glow(_), Some(Some(Sprite { glow: Some(g), .. }))) => g.word(p.alpha),
                (Look::Glow(_), _) if p.sprite == crate::glow::SPIRIT_PICTURE => {
                    crate::glow::SPIRIT.word(p.alpha)
                }
                (Look::Sigil { tint, .. }, _) => {
                    crate::spell_sigil::light(crate::sparks::unpack(tint)).word(p.alpha)
                }
                (Look::Spark { tint, mote }, s) => {
                    let own = s.and_then(|s| s.as_ref()).and_then(|s| s.glow);
                    crate::sparks::light(tint, mote, own).word(p.alpha)
                }
                (Look::Heat { tint, strength }, s) => {
                    // Faded as the eye comes into it.
                    let half = s.and_then(|s| s.as_ref()).map_or(1.0, |s| s.half);
                    let radius = p.transform.matrix3.x_axis.length() * half;
                    crate::glow::Glow {
                        kind: crate::glow::GlowKind::Ball,
                        colour: crate::sparks::unpack(tint),
                        strength: f32::from(strength) / 255.0,
                        spread: crate::spell_fire::SPREAD,
                    }
                    .word(p.alpha * crate::spell_fire::near(p.distance, radius))
                }
                (
                    Look::Shard {
                        tint, flash, solid, ..
                    },
                    _,
                ) => {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to 255
                    let shows = (p.alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
                    u32::from(tint) << 20
                        | u32::from(solid & 15) << 16
                        | u32::from(flash) << 8
                        | shows
                }
                (Look::Flake(0), _) => crate::rime::FLAKE_LIGHT.word(p.alpha),
                (Look::Flake(_), _) => crate::rime::GLINT_LIGHT.word(p.alpha),
                (Look::Fire, Some(Some(s))) => {
                    fire_word(own.map_or(s.fire.unwrap_or(Vec3::ONE), crate::pack::flame_of))
                }
                _ => p.alpha.to_bits(),
            };
            for w in [word, alpha, p.cell, flags] {
                out.extend_from_slice(&w.to_le_bytes());
            }
        }
        out
    }
}

/// Where a particle's record ([`Particles::bytes`]) holds its word, bytes in.
const WORD_AT: usize = 48;
/// And its cell.
const CELL_AT: usize = 56;

/// Marks each of `runs` in `bytes` ([`Particles::bytes`]) as marched at half size into its
/// quarter: each of its records' words takes the quarter, one more, at
/// [`crate::puffs::HALF_SHIFT`].
pub fn mark_halves(bytes: &mut [u8], runs: &[(PuffRun, u32)]) {
    #[allow(clippy::cast_possible_truncation)] // a record's size
    let size = PARTICLE_SIZE as usize;
    for &((first, count, _), quarter) in runs {
        for i in first as usize..(first + count) as usize {
            let at = i * size + WORD_AT;
            if let Some(w) = bytes.get_mut(at..at + 4) {
                let word = u32::from_le_bytes([w[0], w[1], w[2], w[3]])
                    | (quarter + 1) << crate::puffs::HALF_SHIFT;
                w.copy_from_slice(&word.to_le_bytes());
            }
        }
    }
}

/// An armour spell's panel's mark in its flags ([`Look::Shard`]): light's bit and mist's, which no
/// picture carries together (`particles.wgsl`'s `SHARD`).
const SHARD_FLAGS: u32 = 1 | 4096;

/// A beam's mark in its flags ([`Look::Beam`]): smoke's bit and mist's, which a mote of dust also
/// carries, with its own bit 0.
const BEAM_FLAGS: u32 = 1 | 2 | 4096;

/// How a particle draw blends: added to what is behind it (fire, glows, magic) or laid over it.
#[must_use]
pub fn additive(d: &Draw) -> bool {
    d.pipeline == PipelineKind::Additive
}

/// Reads the light colour of a shard drawn in palette `palette`, once, for its sparkles.
pub fn prepare_tint(engine: &mut crate::Engine, store: &RetailDatStore, palette: DataId) {
    let source = crate::asset::texture::TextureSource::new(store);
    let colour = source
        .palette_colours(palette)
        .and_then(|c| pyreal_codecs::palette::ExpandedPalette::from_dat(&c))
        .and_then(|p| {
            source
                .bgra_in(DataId(crate::sparks::PICTURE), Some(&p))
                .ok()
        })
        .and_then(|(_, _, px)| crate::sparks::colour_of(&px));
    engine.particles.tints.insert(palette.0, colour);
}

/// [`Particles::fit`], from the part boxes read and the suits already fitted.
fn fit(
    part_boxes: &HashMap<u32, Option<(Vec3, Vec3)>>,
    fitted: &mut crate::spell_armor::Fitted,
    driver: &MotionDriver,
) -> crate::spell_armor::Shell {
    let to_body = crate::asset::object::frame_affine(&driver.particle_parent_frame()).inverse();
    // Each part as it stands, in the body's own frame.
    let boxes: Vec<crate::spell_armor::PartBox> = driver
        .part_array
        .parts
        .iter()
        .enumerate()
        .filter_map(|(k, p)| {
            let (lo, hi) = (*part_boxes.get(&p.gfxobj_id.0)?)?;
            let s = Vec3::new(p.gfxobj_scale.x, p.gfxobj_scale.y, p.gfxobj_scale.z);
            Some(crate::spell_armor::PartBox {
                part: k,
                lo: lo * s,
                hi: hi * s,
                place: to_body * crate::asset::object::frame_affine(&p.pos),
            })
        })
        .collect();
    let (height, radius) = driver
        .part_array
        .setup
        .as_ref()
        .map_or((0.0, 0.0), |s| (s.height, s.radius));
    fitted.shell(&boxes, height, radius, driver.part_array.scale.z)
}

/// Reads body part `gfx`'s box, once, for an armour spell's suit ([`Particles::part_boxes`]).
pub fn prepare_box(particles: &mut Particles, store: &RetailDatStore, gfx: DataId) {
    if particles.part_boxes.contains_key(&gfx.0) {
        return;
    }
    let b = crate::lamps::decode::<pyreal_assets::GfxObj>(store, pyreal_dat::DbType::GfxObj, gfx)
        .and_then(|g| {
            let mut it = g
                .vertex_array
                .vertices
                .iter()
                .map(|v| Vec3::new(v.position.x, v.position.y, v.position.z));
            let first = it.next()?;
            Some(it.fold((first, first), |(l, m), p| (l.min(p), m.max(p))))
        });
    particles.part_boxes.insert(gfx.0, b);
}

/// Makes the picture `gfx` ready to draw, once: its mesh, its turn and its reach.
pub fn prepare_sprite(
    engine: &mut crate::Engine,
    loader: &mut crate::world::AssetLoader,
    store: &RetailDatStore,
    gfx: DataId,
) {
    if engine.particles.sprites.contains_key(&gfx.0) {
        return;
    }
    if crate::surge::is_picture(gfx.0) {
        crate::surge::prepare(engine);
    }
    // A ring's hoop is drawn as its band is.
    if let Some((band, step)) = crate::spell_ring::hoop_of(gfx.0) {
        prepare_sprite(engine, loader, store, DataId(band));
        let own = engine.particles.sprites.get(&band).cloned().flatten();
        let sprite = own.and_then(|own| {
            let (mesh, draws, cards) = carded(engine, loader, store, gfx)?;
            Some(Sprite {
                mesh,
                draws,
                cards,
                reach: DRAW_DISTANCE,
                bound: crate::spell_ring::hoop_radius(step) + own.bound,
                ..own
            })
        });
        engine.particles.sprites.insert(gfx.0, sprite);
        return;
    }
    let sprite = carded(engine, loader, store, gfx).map(|(mesh, draws, cards)| {
        let reach = crate::asset::object::degrade_chain(store, gfx)
            .iter()
            .find(|l| l.mesh.is_none())
            .map_or(DRAW_DISTANCE, |l| l.switch);
        let (size, colour, slender) = crate::puffs::picture(store, gfx);
        Sprite {
            mesh,
            draws,
            cards,
            mode: crate::asset::object::near_mode(store, gfx),
            reach,
            tone: crate::lamps::tone(store, gfx),
            size,
            colour,
            slender,
            half: crate::puffs::picture_half(store, gfx),
            bound: picture_bound(store, gfx),
            fire: crate::body_fire::fire_picture(store, gfx),
            glow: crate::glow::glow_of(store, gfx),
            soft: soft_edge(store, gfx),
            beam: crate::beams::beam_of(store, gfx),
            spark: crate::bolts::lightning_picture(store, gfx),
        }
    });
    engine.particles.sprites.insert(gfx.0, sprite);
}

/// Picture `gfx`'s mesh, its draws on the cards pictures share, and each one's place among them in
/// the particles' buffer.
#[allow(clippy::type_complexity)] // [`Sprite`]'s three
fn carded(
    engine: &mut crate::Engine,
    loader: &mut crate::world::AssetLoader,
    store: &RetailDatStore,
    gfx: DataId,
) -> Option<(MeshId, Vec<Draw>, Vec<Option<(u32, u32)>>)> {
    engine.scene.noted_cards = Some(Vec::new());
    let mut mesh = loader.mesh(engine, store, gfx, false);
    // One that something else placed first is made again for its corners.
    if mesh.is_some() && engine.scene.noted_cards.as_ref().is_some_and(Vec::is_empty) {
        mesh = loader.mesh_again(engine, store, gfx);
    }
    let noted = engine.scene.noted_cards.take().unwrap_or_default();
    let mesh = mesh?;
    let mut draws = engine.scene.mesh(mesh)?.draws.clone();
    for d in &mut draws {
        if let Some((_, corners)) = noted.iter().find(|c| c.0 == d.first_index) {
            d.first_index = shared_card(engine, corners).unwrap_or(d.first_index);
        }
    }
    let places = &engine.particles.card_places;
    let cards = draws.iter().map(|d| places.get(&d.first_index).copied());
    let cards = cards.collect();
    Some((mesh, draws, cards))
}

/// Where the one copy of the card with these corners (three to a triangle) starts in the pool of
/// indices. A particle's shader reads no more of a corner than its place and texture coordinate.
fn shared_card(engine: &mut crate::Engine, corners: &[crate::asset::mesh::Vertex]) -> Option<u32> {
    use crate::asset::mesh::{MeshData, Sides, SubMesh};
    let key: Vec<u32> = corners
        .iter()
        .flat_map(|v| v.position.into_iter().chain(v.uv))
        .map(f32::to_bits)
        .collect();
    if let Some(&first) = engine.particles.cards.get(&key) {
        return Some(first);
    }
    let count = u32::try_from(corners.len()).ok()?;
    let mut mesh = MeshData {
        vertices: corners.to_vec(),
        indices: (0..count).collect(),
        submeshes: vec![SubMesh {
            surface_index: 0,
            surface: None,
            sides: Sides::Both,
            first_index: 0,
            index_count: count,
        }],
        ..MeshData::default()
    };
    mesh.fit_bounds();
    let id = engine.scene.add_mesh(&engine.gpu, &mesh, |_| None).ok()?;
    // The pictures draw it, never an instance: kept from eviction, as `cards` is.
    engine.scene.pin(id);
    let first = u32::try_from(engine.scene.mesh(id)?.first_index).ok()?;
    let p = &mut engine.particles;
    if let Some(place) = p.keep_corners(corners) {
        p.card_places.insert(first, place);
    }
    p.cards.insert(key, first);
    Some(first)
}

impl Particles {
    /// Puts a small picture's corners (three to a triangle) with the others'
    /// ([`Self::card_corners`]): the first of its cards there and how many. Three corners to a
    /// record: a place and `u` to a row, then their `v`s.
    pub fn keep_corners(&mut self, corners: &[crate::asset::mesh::Vertex]) -> Option<(u32, u32)> {
        #[allow(clippy::cast_possible_truncation)] // 128
        let place = self.card_corners.len() / CARD_SIZE as usize;
        let mut cards = Vec::new();
        let mut triangles = corners.as_chunks::<3>().0.iter().peekable();
        while let Some(&[a, b, c]) = triangles.next() {
            // Two that share an edge are one card; a lone one's fourth corner is its third again.
            let fourth = triangles.peek().and_then(|next| card_of(&[a, b, c], next));
            cards.push(fourth.unwrap_or([a, b, c, c]));
            if fourth.is_some() {
                triangles.next();
            }
        }
        if !(1..=CARD_PIECES).contains(&cards.len()) || place + cards.len() > MAX_CARDS {
            return None;
        }
        for [a, b, c, d] in &cards {
            for three in [[a, b, c], [d, d, d]] {
                let rows = three
                    .iter()
                    .flat_map(|v| v.position.into_iter().chain([v.uv[0]]));
                let vs = three.iter().map(|v| v.uv[1]).chain([0.0]);
                for w in rows.chain(vs) {
                    self.card_corners.extend_from_slice(&w.to_le_bytes());
                }
            }
        }
        u32::try_from(place)
            .ok()
            .zip(u32::try_from(cards.len()).ok())
    }
}

/// The corners, as [`CARD_INDICES`] draws them, of the card two triangles make: they share an edge
/// and wind alike.
fn card_of(
    one: &[crate::asset::mesh::Vertex; 3],
    two: &[crate::asset::mesh::Vertex; 3],
) -> Option<[crate::asset::mesh::Vertex; CARD_CORNERS]> {
    type Corner = crate::asset::mesh::Vertex;
    let same = |a: &Corner, b: &Corner| a.position == b.position && a.uv == b.uv;
    (0..9).find_map(|k| {
        let [a, b, c] = std::array::from_fn(|i| one[(k / 3 + i) % 3]);
        let [d, e, f] = std::array::from_fn(|i| two[(k % 3 + i) % 3]);
        (same(&a, &d) && same(&c, &e)).then_some([a, b, c, f])
    })
}

/// The bits of [`far_key`] that hold a particle's place.
const FAR_PLACE: u32 = (1 << 31) - 1;

/// A particle's key, farthest first: its distance's, then its picture, whether it is laid over and
/// its place in the list, `i`.
fn far_key(d: &Drawn, i: u32) -> u128 {
    // As `f32::total_cmp` orders them, turned round.
    let bits = d.distance.to_bits();
    let near = if bits >> 31 == 0 {
        !bits & !(1 << 31)
    } else {
        bits
    };
    u128::from(near) << 64
        | u128::from(d.sprite) << 32
        | u128::from(u32::from(laid(d.look)) << 31 | i & FAR_PLACE)
}

/// Whether a particle at `at` drawn at `scale` may show inside `planes`: its picture's reach
/// ([`Sprite::bound`]) round it, and at least twice its scale for a card that turns to the eye.
#[must_use]
pub fn in_view(planes: &[Vec4], at: Vec3, scale: f32, bound: f32) -> bool {
    let r = scale * bound.max(2.0);
    planes.iter().all(|q| q.truncate().dot(at) + q.w >= -r)
}

/// How far picture `gfx`'s farthest vertex lies from its origin, metres ([`Sprite::bound`]).
#[must_use]
pub fn picture_bound(store: &RetailDatStore, gfx: DataId) -> f32 {
    crate::lamps::decode::<pyreal_assets::GfxObj>(store, pyreal_dat::DbType::GfxObj, gfx).map_or(
        0.0,
        |g| {
            g.vertex_array
                .vertices
                .iter()
                .map(|v| Vec3::new(v.position.x, v.position.y, v.position.z).length())
                .fold(0.0, f32::max)
        },
    )
}

/// Whether picture `gfx` shows a faint square at its card's edge: a blended picture whose alpha
/// stays over nought all round its border (at least [`EDGE_FLOOR`] at its faintest, under
/// [`EDGE_MOST`] on the whole) while its heart is solid ([`Sprite::soft`]).
#[must_use]
pub fn soft_edge(store: &RetailDatStore, gfx: DataId) -> bool {
    use pyreal_assets::{GfxObj, Surface};
    use pyreal_dat::DbType;
    let Some(g) = crate::lamps::decode::<GfxObj>(store, DbType::GfxObj, gfx) else {
        return false;
    };
    let source = crate::asset::texture::TextureSource::new(store);
    g.surfaces.iter().any(|s| {
        let Some(texture) = crate::lamps::decode::<Surface>(store, DbType::Surface, *s)
            .and_then(|s| s.orig_texture_id)
        else {
            return false;
        };
        let Ok((w, h, px)) = source.bgra_in(texture, None) else {
            return false;
        };
        let (w, h) = (w as usize, h as usize);
        let alpha = |x: usize, y: usize| px.get((y * w + x) * 4 + 3).copied().unwrap_or(0);
        let border: Vec<u8> = (0..w)
            .flat_map(|x| [alpha(x, 0), alpha(x, h.saturating_sub(1))])
            .chain((0..h).flat_map(|y| [alpha(0, y), alpha(w.saturating_sub(1), y)]))
            .collect();
        let faintest = border.iter().copied().min().unwrap_or(0);
        #[allow(clippy::cast_precision_loss)] // a picture's border
        let mean = border.iter().map(|&a| f32::from(a)).sum::<f32>() / border.len().max(1) as f32;
        let solid = (0..h).any(|y| (0..w).any(|x| alpha(x, y) >= 200));
        w > 2 && h > 2 && faintest >= EDGE_FLOOR && mean < EDGE_MOST && solid
    })
}

/// A border's faintest alpha that still shows as a square when many cards lie over one another,
/// and the most on the whole a soft-edged picture's border has (a cloud's, mostly clear).
const EDGE_FLOOR: u8 = 8;
const EDGE_MOST: f32 = 48.0;

/// The widest reach of `driver`'s emitters, at least [`DRAW_DISTANCE`]: each its picture's reach
/// at its particles' largest scale, so an emitter keeps on while any particle of it is drawn, and
/// at `detail` ([`Particles::detail`]).
fn reach_of(sprites: &HashMap<u32, Option<Sprite>>, driver: &MotionDriver, detail: f32) -> f32 {
    driver
        .particles
        .iter()
        .filter_map(|e| {
            let s = sprites
                .get(&sprite_of(&e.info).0)
                .and_then(Option::as_ref)?;
            Some(s.reach * e.info.start_scale.max(e.info.final_scale).max(1.0))
        })
        .fold(DRAW_DISTANCE, f32::max)
        * detail
}
