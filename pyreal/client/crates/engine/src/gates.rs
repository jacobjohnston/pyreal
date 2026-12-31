//! Portals in the world drawn as the mouth of a tunnel, with dust drawn into them.
//!
//! A portal's swirl is its setup's default script: a turning emitter whose pictures shrink as
//! they show, and a glow of the portal's colour. In place of those particles the portal is drawn
//! as one ball of the puffs' volume ([`crate::puffs::GATE`]): an opening standing in its doorway
//! onto a tunnel like the portal space it leads into ([`crate::portal`]), its walls wound with
//! bright filaments and bands streaming out from a far light, all in the portal's own colour.
//! `shaders/gates.wgsl` draws it.
//!
//! It lights its surroundings in its own colour ([`lamp`]), in place of its setup's own light, and
//! the portal space it leads into leans toward that colour ([`crate::portal::Palette::toward`]).
//!
//! Dust from round it drifts in and spirals into it, faster as it nears, lit as the dust it is
//! and turning purple as it enters ([`motes`]). A few dozen motes a portal at most, fewer with
//! distance and none past [`MOTE_FAR`].
//!
//! The portals are told by their setups' default scripts ([`SCRIPTS`]), which every era shares.
//! A broken or destroyed portal, a portal's swirl on a gem or an orb, and creatures that carry one
//! keep retail's look.
//!
//! A server may build a portal of its own from scenery (DreamWeave's world events do): retail's
//! swirl pictures worn as bodies ([`DISCS`]), stood upright and stacked, the smaller spinning the
//! faster. Such a stack is drawn as one portal as wide as its widest disc ([`stacked`]).

use glam::{Affine3A, Mat3, Vec3};
use pyreal_animation::data::ParticleType;
use pyreal_animation::hooks::HookKind;
use pyreal_animation::MotionDriver;
use pyreal_primitives::num::floor_to_i32;
use pyreal_primitives::num::math::{cosf, logf, powf, sinf};
use pyreal_primitives::DataId;

use crate::particles::{sprite_of, Drawn, Look, Sprite};

/// The portals' setups (each by its default script), with what they are.
pub const SCRIPTS: [(u32, u32, &str); 11] = [
    (0x3300_067A, 0x0200_01B3, "purple"),
    (0x3300_06FA, 0x0200_05D2, "blue"),
    (0x3300_06FB, 0x0200_05D3, "green"),
    (0x3300_06FC, 0x0200_05D4, "orange"),
    (0x3300_06FD, 0x0200_05D5, "red"),
    (0x3300_06FE, 0x0200_05D6, "yellow"),
    (0x3300_07A4, 0x0200_06F4, "white"),
    (0x3300_0952, 0x0200_08FD, "shadow"),
    (0x3300_0E06, 0x0200_1029, "red and shadow"),
    (0x3300_0E05, 0x0200_102A, "orange and shadow"),
    (0x3300_10EF, 0x0200_167E, "great purple"),
];

/// Retail's swirls as flat models, each with the script of the portal whose picture it wears. No
/// setup wears one: only a server's own scenery does.
pub const DISCS: [(u32, u32); 7] = [
    (0x0100_1BD5, 0x3300_067A),
    (0x0100_28C0, 0x3300_06FA),
    (0x0100_28BC, 0x3300_06FB),
    (0x0100_28BD, 0x3300_06FC),
    (0x0100_28BF, 0x3300_06FD),
    (0x0100_1CED, 0x3300_06FE),
    (0x0100_28BE, 0x3300_07A4),
];
/// A disc's half width at its own size (metres), and how far under its middle the ground its lamp
/// and dust stand on is taken to be, over that: its server may sink its edge in the ground.
const DISC_HALF: f32 = 0.725;
const DISC_BASE: f32 = 0.6;
/// A portal's radius over its widest disc's half width: its opening shows as far out as the disc's
/// swirl, which holds its strength to its edge.
const DISC_REACH: f32 = 1.09;
/// How far from level a disc may face (its axis's height) and still stand as a portal: one lying in
/// the sky as a storm of light keeps retail's look.
const DISC_LEVEL: f32 = 0.5;
/// How alike two discs of a stack face (a cosine), and how far apart they stand at most, across
/// their axis and along it (over the widest's half width).
const STACK_FACING: f32 = 0.98;
const STACK_APART: [f32; 2] = [0.2, 0.5];

/// How far its colour is reckoned from its picture's mean colour (a glow picture's mean is about
/// half its colour; a swirl's darker).
const GLOW_MEAN: f32 = 0.55;
const SWIRL_MEAN: f32 = 0.22;
/// Its radius over its swirl's reach: retail's swirl shows out to 0.68 of its reach (its largest
/// pictures are born unseen and fade in as they shrink), the portal's opening to 0.87 of its radius.
const REACH: f32 = 0.88;
/// How much deeper its colour is than its picture's mean, which the picture's dark edge greys: its
/// palest channel's share of its brightest is raised to this power, its hue kept.
const HUE: f32 = 1.6;
/// How deep the funnel its dust falls down is (over the radius).
const FUNNEL: f32 = 1.0;
/// The ball's reach over the disc's radius: a margin kept inside the card.
const BALL_REACH: f32 = 1.15;
/// Where a portal fades out, a share of its swirl's reach.
const FADE_FROM: f32 = 0.85;

/// A portal as it is drawn: the middle of its disc, its facing (the disc's own), its radius
/// and the ground under it (render space); its colour and its heart's (linear, the brightest
/// channel at most 1), a seed of its own, and a picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gate {
    pub centre: Vec3,
    pub axis: Vec3,
    pub radius: f32,
    pub base: f32,
    pub colour: Vec3,
    pub heart: Vec3,
    pub seed: u32,
    /// The picture its dust is drawn with (its first emitter's).
    pub sprite: u32,
    /// How many times as far out as a plain portal's its dust starts.
    pub spread: f32,
}

/// A swirl worn as a body: the part wearing it, its portal's script, its middle, the axis it faces
/// along, its half width (metres), and how much of it its server's translucency leaves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Disc {
    pub part: usize,
    pub script: u32,
    pub centre: Vec3,
    pub axis: Vec3,
    pub half: f32,
    pub seen: f32,
}

/// The swirl `driver` wears as a body standing upright, where its parts are posed; none where its
/// server gave it another picture, whose colour is no portal's.
#[must_use]
pub fn disc_of(driver: &MotionDriver) -> Option<Disc> {
    driver
        .part_array
        .parts
        .iter()
        .enumerate()
        .find_map(|(part, p)| {
            let script = DISCS.iter().find(|d| d.0 == p.gfxobj_id.0)?.1;
            let repainted = p
                .surface_overrides
                .as_ref()
                .is_some_and(|o| !o.texture_maps.is_empty());
            if repainted || crate::body::part_hidden(p) {
                return None;
            }
            let t = crate::asset::object::frame_affine(&p.pos);
            let axis = Vec3::from(t.matrix3.z_axis).normalize_or(Vec3::Z);
            (axis.z.abs() <= DISC_LEVEL).then(|| Disc {
                part,
                script,
                centre: t.translation.into(),
                axis,
                half: DISC_HALF * p.gfxobj_scale.x.max(1e-3),
                seen: 1.0 - p.material.map_or(0.0, |m| m.translucency),
            })
        })
}

/// A [`Disc`] gathered to be drawn, in render space: its portal's look, the cell it is seen
/// through, how wide it has opened, and how much it and its light show.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Worn {
    pub disc: Disc,
    pub look: GateLook,
    pub cell: u32,
    pub width: f32,
    pub shown: f32,
    pub light: f32,
}

/// The portals `worn` make, each with its widest disc: discs facing one way about one middle are one
/// portal, of its widest's colour, its far light its next colour's.
#[must_use]
pub fn stacked(mut worn: Vec<Worn>) -> Vec<(Gate, Worn)> {
    worn.sort_by(|a, b| b.disc.half.total_cmp(&a.disc.half));
    let mut out: Vec<(Gate, Worn)> = Vec::new();
    for w in worn {
        let d = &w.disc;
        let own = out.iter_mut().find(|(_, first)| {
            let f = &first.disc;
            let off = d.centre - f.centre;
            let along = off.dot(f.axis);
            f.axis.dot(d.axis).abs() >= STACK_FACING
                && (off - f.axis * along).length() <= STACK_APART[0] * f.half
                && along.abs() <= STACK_APART[1] * f.half
        });
        match own {
            Some((g, first)) => {
                if g.heart == first.look.heart && d.script != first.disc.script {
                    g.heart = w.look.colour;
                }
            }
            None => out.push((portal_of(&w), w)),
        }
    }
    out
}

impl Worn {
    /// How much its portal's light shows: one narrower than a plain portal lights by its area.
    #[must_use]
    pub fn lit(&self) -> f32 {
        let share = self.disc.half * DISC_REACH / (self.look.reach * REACH);
        self.light * (share * share).min(1.0)
    }
}

/// The portal disc `w` makes alone.
fn portal_of(w: &Worn) -> Gate {
    let d = &w.disc;
    let radius = d.half * DISC_REACH;
    Gate {
        centre: d.centre,
        axis: d.axis,
        radius: radius * w.width,
        base: d.centre.z - d.half * DISC_BASE,
        colour: w.look.colour,
        heart: w.look.heart,
        seed: seed_at(d.centre),
        sprite: w.look.sprite,
        spread: (radius / (w.look.reach * REACH)).max(1.0),
    }
}

/// A portal's seed, a hash of its place.
fn seed_at(at: Vec3) -> u32 {
    #[allow(clippy::cast_sign_loss)] // a hash
    let word = |v: f32| floor_to_i32(v) as u32;
    word(at.x * 7.31).wrapping_mul(0x9E37_79B9) ^ word(at.y * 5.17).wrapping_mul(0x85EB_CA6B)
}

/// Whether a setup whose default script is `script` is a portal's.
#[must_use]
pub fn is_portal_script(script: DataId) -> bool {
    SCRIPTS.iter().any(|s| s.0 == script.0)
}

/// Whether `driver` is a portal's.
#[must_use]
pub fn is_portal(driver: &MotionDriver) -> bool {
    script_of(driver).is_some()
}

/// The default script of portal `driver`, if it is one.
#[must_use]
pub fn script_of(driver: &MotionDriver) -> Option<u32> {
    let script = driver.part_array.setup.as_ref()?.default_script?;
    is_portal_script(script).then_some(script.0)
}

/// The portal `driver` is, moved by `offset` into render space, once its pictures are ready
/// (`sprites`); `None` when it is no portal.
#[must_use]
pub fn gate_of(
    driver: &MotionDriver,
    sprites: &std::collections::HashMap<u32, Option<Sprite>>,
    offset: Vec3,
) -> Option<Gate> {
    let setup = driver.part_array.setup.as_ref()?;
    let script = setup.default_script.filter(|s| is_portal_script(*s))?;
    let look = look_of(&*driver.assets, script, |id| {
        sprites
            .get(&id)
            .map(|s| s.as_ref().map(|s| (s.colour, s.half)))
    })?;
    // Placed and sized as its turning swirl is: in the middle of its swirl's emitter, as wide as its
    // swirl's picture as it starts (whose edge fades as the tunnel's mouth does). Else by its frame.
    let (centre, axis) = driver
        .particles
        .iter()
        .find(|e| e.info.particle_type == ParticleType::ParabolicLvlalr)
        .map_or_else(
            || {
                let t = crate::asset::object::frame_affine(&driver.particle_parent_frame());
                (
                    Vec3::from(t.translation),
                    Vec3::from(t.matrix3.y_axis).normalize_or(Vec3::Y),
                )
            },
            |e| crate::particles::whirl(driver, e),
        );
    let scale = driver.part_array.scale.x.max(1e-3);
    let ground = driver.particle_parent_frame().origin;
    let radius = look.reach * REACH * scale;
    let centre = centre + offset;
    Some(Gate {
        centre,
        axis,
        radius,
        base: ground.z + offset.z,
        colour: look.colour,
        heart: look.heart,
        seed: seed_at(Vec3::new(ground.x, ground.y, ground.z)),
        sprite: look.sprite,
        spread: 1.0,
    })
}

/// The picture portal script `script`'s dust is drawn with, its first emitter's.
#[must_use]
pub fn picture_of(
    assets: &dyn pyreal_animation::data::AnimAssets,
    script: DataId,
) -> Option<DataId> {
    emitters(assets, script).first().map(|e| sprite_of(e))
}

/// A portal's look from its script: its colour and its heart's, its swirl's reach (its widest
/// picture's half width at its starting scale, metres), and the picture its dust is drawn with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GateLook {
    pub colour: Vec3,
    pub heart: Vec3,
    pub reach: f32,
    pub sprite: u32,
}

/// The look of the portal whose default script is `script`, its pictures' mean colours and half
/// widths as `picture_of` gives them (`None` while one is not yet known, `Some(None)` when it has
/// none).
#[must_use]
pub fn look_of(
    assets: &dyn pyreal_animation::data::AnimAssets,
    script: DataId,
    picture_of: impl Fn(u32) -> Option<Option<(Vec3, f32)>>,
) -> Option<GateLook> {
    // Its colours as its script starts them (not every one of them may be live): its hue its
    // swirls' (the pictures retail draws; its glows' are software-only and of other hues), its
    // brightness its glows'.
    let (mut glows, mut swirls, mut sprite) = (Vec::new(), Vec::new(), None);
    let mut reach = 0.0f32;
    for e in emitters(assets, script) {
        let id = sprite_of(&e).0;
        let (c, half) = picture_of(id)??;
        match e.particle_type {
            ParticleType::ParabolicLvgagr => glows.push(c / GLOW_MEAN),
            ParticleType::ParabolicLvlalr if e.final_scale < e.start_scale * 0.3 => {
                swirls.push(c / SWIRL_MEAN);
                reach = reach.max(half * e.start_scale);
            }
            _ => continue,
        }
        sprite.get_or_insert(id);
    }
    let hues = if swirls.is_empty() { &glows } else { &swirls };
    let lights = if glows.is_empty() { &swirls } else { &glows };
    Some(GateLook {
        colour: held(*hues.first()?, *lights.first()?),
        heart: held(*hues.last()?, *lights.last()?),
        reach: (reach > 0.0).then_some(reach)?,
        sprite: sprite?,
    })
}

/// Colour `hue` as bright as `light` (its brightest channel, at most 1), deepened as its picture
/// shows it: its palest channel's share raised to [`HUE`], the others as far from its brightest in
/// step, so its hue holds.
#[must_use]
pub fn held(hue: Vec3, light: Vec3) -> Vec3 {
    let most = hue.max_element().max(1e-4);
    let h = hue / most;
    let least = h.min_element();
    let k = if least < 1.0 {
        (1.0 - powf(least, HUE)) / (1.0 - least)
    } else {
        1.0
    };
    (Vec3::ONE - (Vec3::ONE - h) * k) * light.max_element().min(1.0)
}

/// The emitters `script` starts itself.
fn emitters(
    assets: &dyn pyreal_animation::data::AnimAssets,
    script: DataId,
) -> Vec<std::sync::Arc<pyreal_animation::data::ParticleEmitterInfo>> {
    assets.script(script).map_or_else(Vec::new, |s| {
        s.steps
            .iter()
            .filter_map(|step| match &step.hook.kind {
                HookKind::CreateParticle(c) | HookKind::CreateBlockingParticle(c) => {
                    assets.emitter_info(c.emitter_info_id)
                }
                _ => None,
            })
            .collect()
    })
}

/// The pictures the script of portal `driver` (or of the swirl it wears) draws, for
/// [`crate::particles::prepare_sprite`].
#[must_use]
pub fn pictures(driver: &MotionDriver) -> Vec<DataId> {
    let script = driver
        .part_array
        .setup
        .as_ref()
        .and_then(|s| s.default_script)
        .filter(|s| is_portal_script(*s))
        .or_else(|| disc_of(driver).map(|d| DataId(d.script)));
    match script {
        Some(s) => emitters(&*driver.assets, s)
            .iter()
            .map(|e| sprite_of(e))
            .collect(),
        None => Vec::new(),
    }
}

/// Gate `g`'s ball and its dust as the particles draw them, seen through cell `cell` from `eye` at
/// `now`, `shown` as much as it shows, as body `group`.
#[must_use]
pub fn drawn(
    g: &Gate,
    cell: u32,
    eye: Vec3,
    now: f64,
    air: Air,
    shown: f32,
    group: u32,
) -> Vec<Drawn> {
    if shown <= 0.0 {
        return Vec::new();
    }
    // Its disc carries its own axis (the shader lays it flat in its doorway, its tunnel running away
    // from the eye, with a line of glow along its plane near edge on); its dust is drawn in about the
    // axis the eye sees.
    let mut out = vec![Drawn {
        sprite: g.sprite,
        transform: ball(g),
        alpha: shown,
        cell,
        distance: g.centre.distance(eye),
        light: false,
        look: Look::Puff(crate::puffs::GATE),
        age: 0.0,
        seed: crate::puffs::tint_bits(g.colour),
        group,
    }];
    let dust = air.dust();
    out.extend(motes(g, now, eye, air).into_iter().map(|m| {
        let alpha = m.alpha * shown;
        Drawn {
            sprite: g.sprite,
            transform: streaked(m),
            alpha,
            cell,
            distance: m.at.distance(eye),
            light: false,
            look: Look::Mote,
            age: 0.0,
            seed: mote_word(dust, m.purple, alpha),
            group,
        }
    }));
    out
}

/// The light a portal gives: of its colour (a dark one's dimmer), from low in its disc, washing the
/// ground round it; its falloff (metres); indoors as bright as a magic light this many times over;
/// how far its colour is paled (a magic light's is paled more); and how high over its ground it
/// stands.
const LAMP_FALLOFF: f32 = 8.0;
const LAMP_GAIN: f32 = 4.0;
const LAMP_PALING: f32 = 0.15;
const LAMP_HIGH: f32 = 1.2;

/// Gate `g`'s lamp in cell slot `cell`, `shown` as much as it shows.
#[must_use]
pub fn lamp(g: &Gate, cell: u32, shown: f32) -> crate::lamps::Lamp {
    let most = g.colour.max_element().max(1e-4);
    let colour = g.colour / most;
    let source = crate::lamps::LampSource {
        client_offset: None,
        kind: crate::lamps::LampKind::Portal,
        offset: Vec3::ZERO,
        colour,
        intensity: crate::lamps::MAGIC_INTENSITY,
        falloff: LAMP_FALLOFF,
        flicker: crate::lamps::Flicker::Steady,
        shadows: false,
    };
    let at = Vec3::new(g.centre.x, g.centre.y, g.base + LAMP_HIGH);
    let mut l = crate::lamps::place(&source, &Affine3A::from_translation(at), cell, u32::MAX);
    let luma = colour.dot(Vec3::new(0.2126, 0.7152, 0.0722));
    l.colour = colour.lerp(Vec3::splat(luma), LAMP_PALING);
    l.candela *= LAMP_GAIN * most.min(1.0) * shown;
    l
}

/// How much of a portal shows at `distance` from the eye, its swirl reaching `reach`.
#[must_use]
pub fn shown(distance: f32, reach: f32) -> f32 {
    1.0 - smooth((distance - reach * FADE_FROM) / (reach * (1.0 - FADE_FROM)).max(1e-3))
}

/// Gate `g`'s ball as the puffs' list carries it: its centre, its reach in `x_axis.x`, its seed in
/// `x_axis.y`, its axis where a whirl's is (`y_axis.y`, `z_axis.z`, `x_axis.z`), its radius in
/// `y_axis.z` and its heart's colour in the entries left (`y_axis.x`, `z_axis.x`, `z_axis.y`).
/// Its colour rides in its seed ([`crate::puffs::tint_bits`]).
#[must_use]
pub fn ball(g: &Gate) -> Affine3A {
    #[allow(clippy::cast_precision_loss)] // a share
    let phase = (g.seed >> 8) as f32 / 16_777_216.0;
    Affine3A {
        matrix3: Mat3::from_cols(
            Vec3::new(
                g.radius * BALL_REACH / crate::puffs::PUFF_SIZE,
                phase,
                g.axis.z,
            ),
            Vec3::new(g.heart.x, g.axis.x, g.radius),
            Vec3::new(g.heart.y, g.heart.z, g.axis.y),
        )
        .into(),
        translation: g.centre.into(),
    }
}

/// The most dust motes a portal draws, how far away it draws them at all and at all of them
/// (metres), and their least and greatest radius.
pub const MOTES: u32 = 36;
pub const MOTE_FAR: f32 = 40.0;
const MOTE_NEAR: f32 = 14.0;
const MOTE_SIZE: [f32; 2] = [0.035, 0.06];
/// How long a mote takes to be drawn in (seconds, least and most), how far out (metres) and how
/// high (over the ground) it starts, how many turns it makes as it closes in, and the share of a
/// trip it takes to show.
const MOTE_TRIP: [f32; 2] = [4.6, 7.7];
const MOTE_FROM: [f32; 2] = [2.2, 7.0];
const MOTE_HIGH: f32 = 2.2;
const MOTE_SPIN: f32 = 1.3;
const MOTE_SHOW: f32 = 0.15;
/// How a trip's way closes: the share left goes as the share of time left to this power, so a
/// mote drifts at first and plunges at the end.
const MOTE_FALL: f32 = 0.22;
/// Where (over the disc's radius) a mote crosses into the portal and turns purple, and over how
/// far: sharply, as over an edge.
const MOTE_HORIZON: [f32; 2] = [1.0, 0.15];
/// How near the heart (over the disc's radius) a mote is swallowed.
const MOTE_SWALLOWED: f32 = 0.3;
/// The share of a mote the disc hides when it is behind it.
const MOTE_HIDDEN: f32 = 0.7;

/// The air round the portals: how hard it rains and snows, and how much of the land is snowy.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Air {
    pub rain: f32,
    pub snow: f32,
    pub snowy: f32,
}

impl Air {
    /// The dust's colour: dry earth's, snow's on snowy land or in snowfall, darker in the wet.
    #[must_use]
    pub fn dust(&self) -> Vec3 {
        let dry = Vec3::new(0.62, 0.55, 0.44);
        let white = Vec3::new(0.85, 0.87, 0.9);
        let c = dry.lerp(white, self.snow.max(self.snowy).clamp(0.0, 1.0));
        c * (1.0 - 0.45 * self.rain.clamp(0.0, 1.0))
    }

    /// The share of the motes drawn: the rain lays the dust.
    #[must_use]
    pub fn stirred(&self) -> f32 {
        1.0 - 0.6 * self.rain.clamp(0.0, 1.0)
    }
}

/// One dust mote: where it is, its radius, how much of it shows, how purple it has turned, and
/// how far it moves while the eye takes it in (its streak).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mote {
    pub at: Vec3,
    pub radius: f32,
    pub alpha: f32,
    pub purple: f32,
    pub streak: Vec3,
}

/// How long the eye takes a mote in, seconds: how long its streak is.
const MOTE_GLIMPSE: f32 = 0.05;

/// A number from 0 to 1 dealt by `h`.
fn unit(h: u32) -> f32 {
    let mut x = h.wrapping_mul(0x9E37_79B9);
    x ^= x >> 16;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    x = x.wrapping_mul(0xC2B2_AE35);
    x ^= x >> 16;
    #[allow(clippy::cast_precision_loss)] // 24 bits
    let u = (x >> 8) as f32 / 16_777_216.0;
    u
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The dust being drawn into gate `g` at `now` (seconds), seen from `eye`, in `air`: each mote on
/// a trip of its own from somewhere round the portal, closing in on the disc's middle and turning
/// about its axis ever faster as it nears, drawn into the disc's plane as it comes. A trip ends in
/// the portal and the next starts elsewhere.
#[must_use]
pub fn motes(g: &Gate, now: f64, eye: Vec3, air: Air) -> Vec<Mote> {
    let far = eye.distance(g.centre);
    let near = 1.0 - smooth((far - MOTE_NEAR) / (MOTE_FAR - MOTE_NEAR));
    if near <= 0.0 {
        return Vec::new();
    }
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let count = (MOTES as f32 * near.sqrt() * air.stirred()).ceil() as u32;
    let mut out = Vec::with_capacity(count as usize);
    let axis = view_axis(g, eye);
    for i in 0..count {
        let h = g.seed ^ i.wrapping_mul(0x27D4_EB2F);
        let trip = f64::from(MOTE_TRIP[0] + (MOTE_TRIP[1] - MOTE_TRIP[0]) * unit(h));
        let run = now / trip + f64::from(unit(h ^ 0x5bd1));
        #[allow(clippy::cast_possible_truncation)] // a trip's number and share
        let (n, t) = (run.floor() as i64 as u32, run.fract() as f32);
        let k = h ^ n.wrapping_mul(0x1656_67B1);
        let at = place(g, axis, k, t);
        #[allow(clippy::cast_possible_truncation)] // a trip's seconds
        let glimpse = MOTE_GLIMPSE / trip as f32;
        let streak = at - place(g, axis, k, (t - glimpse).max(0.0));
        let inside = inside(g, axis, at);
        // Shown as it starts, swallowed as it reaches the heart.
        let mut alpha = smooth(t / MOTE_SHOW) * smooth(inside / MOTE_SWALLOWED) * near;
        let purple = smooth((MOTE_HORIZON[0] - inside) / MOTE_HORIZON[1] + 0.5);
        // Behind the disc as the eye sees it: hidden by the swirl.
        let (de, dm) = ((eye - g.centre).dot(axis), (at - g.centre).dot(axis));
        if de * dm < 0.0 {
            let cross = eye + (at - eye) * (de / (de - dm));
            let r = cross.distance(g.centre) / g.radius;
            alpha *= 1.0 - MOTE_HIDDEN * (1.0 - smooth((r - 0.5) / 0.5));
        }
        if alpha <= 1e-3 {
            continue;
        }
        out.push(Mote {
            at,
            radius: MOTE_SIZE[0] + (MOTE_SIZE[1] - MOTE_SIZE[0]) * unit(k ^ 7),
            alpha,
            purple,
            streak,
        });
    }
    out
}

/// Mote `m` as the particles carry it: its radius in `x_axis.x`, its streak in the entries a
/// whirl's axis takes (`y_axis.y`, `z_axis.z`, `x_axis.z`).
#[must_use]
pub fn streaked(m: Mote) -> Affine3A {
    Affine3A {
        matrix3: Mat3::from_cols(
            Vec3::new(m.radius, 0.0, m.streak.z),
            Vec3::new(0.0, m.streak.x, 0.0),
            Vec3::new(0.0, 0.0, m.streak.y),
        )
        .into(),
        translation: m.at.into(),
    }
}

/// How square to the eye (a cosine, from and to) the flat disc gives way to a line of glow along
/// its plane, as the shader's `GATE_SWITCH`.
const SWITCH: [f32; 2] = [0.1, 0.4];

/// Gate `g`'s disc's axis seen from `eye`, as the shader draws it: its own facing laid level and
/// toward the eye's side, giving way to the eye itself as it is seen near edge on.
#[must_use]
pub fn view_axis(g: &Gate, eye: Vec3) -> Vec3 {
    let level = Vec3::new(g.axis.x, g.axis.y, 0.0).normalize_or(g.axis);
    let e = (eye - g.centre).normalize_or(level);
    let own = if level.dot(e) < 0.0 { -level } else { level };
    let flat = smooth((own.dot(e) - SWITCH[0]) / (SWITCH[1] - SWITCH[0]));
    e.lerp(own, flat).normalize_or(own)
}

/// Where the mote of trip `k` is `t` (0 to 1) of the way through it: it starts round the portal,
/// mostly low (the ground's dust), and closes in ever faster on the disc's middle, turning about
/// `axis` (the disc's as the eye sees it) as the swirl's arms do, faster the nearer it is, and drawn
/// into the disc's plane and down its funnel as it comes.
#[must_use]
pub fn place(g: &Gate, axis: Vec3, k: u32, t: f32) -> Vec3 {
    let turn = std::f32::consts::TAU * unit(k ^ 1);
    let out_by = (MOTE_FROM[0] + (MOTE_FROM[1] - MOTE_FROM[0]) * unit(k ^ 2)) * g.spread;
    let high = MOTE_HIGH * unit(k ^ 3) * unit(k ^ 3);
    let start = Vec3::new(
        g.centre.x + cosf(turn) * out_by,
        g.centre.y + sinf(turn) * out_by,
        g.base + 0.05 + high,
    );
    let d = start - g.centre;
    let along = d.dot(axis);
    let across = d - axis * along;
    // What is left of the way: a slow drift that quickens without end as it nears, as a fall
    // into a well does; and the turn so far, faster the nearer.
    let left = powf((1.0 - t).max(0.0), MOTE_FALL);
    let spun = MOTE_SPIN * std::f32::consts::TAU * logf(1.0 / (left + 0.06)) / logf(1.0 / 0.06);
    let turned = across * cosf(spun) - axis.cross(across) * sinf(spun);
    let wobble = Vec3::new(
        sinf(t * 9.0 + unit(k ^ 4) * 6.0),
        sinf(t * 7.0 + unit(k ^ 5) * 6.0),
        sinf(t * 8.0 + unit(k ^ 6) * 6.0),
    ) * (0.12 * left);
    let at = g.centre + turned * left + axis * (along * powf(left, 1.3)) + wobble;
    // Down the funnel as it nears the heart.
    let off = at - g.centre;
    let flat = (off - axis * off.dot(axis)).length() / g.radius;
    at + axis * sunk(flat, g.radius)
}

/// How far `at` is from gate `g`'s heart, over its radius: across `axis`, and off its funnel's
/// face along it.
#[must_use]
pub fn inside(g: &Gate, axis: Vec3, at: Vec3) -> f32 {
    let off = at - g.centre;
    let along = off.dot(axis);
    let flat = (off - axis * along).length() / g.radius;
    let behind = (along - sunk(flat, g.radius)) / g.radius;
    (flat * flat + behind * behind).sqrt()
}

/// How far the funnel the dust falls down lies behind the rim at `out` (over the radius) from the
/// middle: the heart sunk back away from the eye.
#[must_use]
pub fn sunk(out: f32, radius: f32) -> f32 {
    let x = 1.0 - out.min(1.0);
    -FUNNEL * radius * x * x
}

/// A mote's look in a word: its dust's colour (4 bits a channel, gamma 2.2) at bits 20-31, how
/// purple it is at bits 8-15 and how much of it shows at bits 0-7.
#[must_use]
pub fn mote_word(dust: Vec3, purple: f32, alpha: f32) -> u32 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to the bits' most
    let q = |v: f32, most: f32| (v.clamp(0.0, 1.0) * most).round() as u32;
    let g = |v: f32| powf(v.max(0.0), 1.0 / 2.2);
    q(alpha, 255.0)
        | q(purple, 255.0) << 8
        | q(g(dust.z), 15.0) << 20
        | q(g(dust.y), 15.0) << 24
        | q(g(dust.x), 15.0) << 28
}

/// A mote's word with its alpha scaled by `shown`, its colour and purple kept.
#[must_use]
pub fn faded_mote_word(word: u32, shown: f32) -> u32 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to 255
    let alpha =
        (f32::from(u8::try_from(word & 0xFF).unwrap_or(0)) * shown.clamp(0.0, 1.0)).round() as u32;
    word & !0xFF | alpha
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gate() -> Gate {
        Gate {
            centre: Vec3::new(10.0, 20.0, 1.35),
            axis: Vec3::Y,
            radius: 1.35,
            base: 0.0,
            colour: Vec3::new(0.6, 0.05, 1.0),
            heart: Vec3::new(0.6, 0.05, 1.0),
            seed: 1234,
            sprite: 0x0100_16C9,
            spread: 1.0,
        }
    }

    /// A purple disc `half` wide at `centre`, facing north.
    fn worn(centre: Vec3, half: f32) -> Worn {
        let colour = Vec3::new(0.6, 0.05, 1.0);
        Worn {
            disc: Disc {
                part: 0,
                script: 0x3300_067A,
                centre,
                axis: Vec3::Y,
                half,
                seen: 1.0,
            },
            look: GateLook {
                colour,
                heart: colour,
                reach: 3.625,
                sprite: 0x0100_16C9,
            },
            cell: 0,
            width: 1.0,
            shown: 1.0,
            light: 1.0,
        }
    }

    /// A stack of discs is one portal, its widest disc's in size, place and colour, its far light its
    /// next colour's; two portals side by side, back to back or across a corner stay apart.
    #[test]
    fn a_stack_of_discs_is_one_portal() {
        let at = Vec3::new(10.0, 20.0, 6.0);
        let gold = Vec3::new(1.0, 0.8, 0.1);
        let mut stack: Vec<Worn> = [1.7, 2.8, 4.1, 5.5, 6.9]
            .into_iter()
            .zip([0.8, 0.6, 0.4, 0.2, 0.0])
            .map(|(scale, along)| worn(at + Vec3::Y * along, scale * DISC_HALF))
            .collect();
        for w in stack.iter_mut().skip(1).step_by(2) {
            w.disc.script = 0x3300_06FE;
            w.look.colour = gold;
        }
        let one = stacked(stack.clone());
        let [(g, first)] = one.as_slice() else {
            panic!("{one:?}")
        };
        assert_eq!((g.centre, g.colour), (at, first.look.colour));
        assert_eq!(g.heart, gold);
        assert!((g.radius - 6.9 * DISC_HALF * DISC_REACH).abs() < 1e-5);
        assert!(g.spread > 1.0);
        // A great one lights as a plain portal does, a small one less.
        assert!((first.lit() - 1.0).abs() < 1e-6);
        assert!(worn(at, 1.7).lit() < 0.5);

        let beside = worn(at + Vec3::X * 12.0, 5.0);
        let behind = worn(at + Vec3::Y * 8.0, 5.0);
        let mut turned = worn(at, 5.0);
        turned.disc.axis = Vec3::X;
        stack.extend([beside, behind, turned]);
        assert_eq!(stacked(stack).len(), 4);
    }

    /// Every mote comes nearer the portal over its trip, ends inside the disc and purple, and is
    /// faster at the end than at the start.
    #[test]
    fn motes_close_in_faster_and_turn_purple() {
        let g = gate();
        let eye = Vec3::new(10.0, 12.0, 1.7);
        let step = 1.0 / 60.0;
        let mut ends = 0;
        for f in 0..600 {
            let now = 100.0 + f64::from(f) * step;
            let a = motes(&g, now, eye, Air::default());
            assert!(a.len() <= MOTES as usize);
            for m in &a {
                assert!(m.at.distance(g.centre) < MOTE_FROM[1] + MOTE_HIGH + 0.5);
                if inside(&g, view_axis(&g, eye), m.at) < 0.5 {
                    assert!(m.purple > 0.99, "{m:?}");
                    ends += 1;
                }
            }
        }
        assert!(ends > 0, "no mote reached the heart");
        // Each trip: closing slowly as it starts, fast as it ends, and ending at the heart.
        for k in 0..64 {
            let axis = view_axis(&g, eye);
            let throat = g.centre + axis * sunk(0.0, g.radius);
            let left = |t: f32| place(&g, axis, k, t).distance(throat);
            let (drift, plunge) = (
                (left(0.0) - left(0.5)) / 0.5,
                (left(0.95) - left(1.0)) / 0.05,
            );
            assert!(plunge > drift.abs() * 5.0, "trip {k}: {drift} {plunge}");
            assert!(place(&g, axis, k, 1.0).distance(throat) < 0.05, "trip {k}");
        }
    }

    /// No dust past the far distance, all of it near, and less in the rain.
    #[test]
    fn dust_thins_with_distance_and_rain() {
        let g = gate();
        let at = |d: f32| g.centre + Vec3::new(0.0, -d, 0.3);
        let n = |d: f32, air: Air| motes(&g, 50.0, at(d), air).len();
        assert_eq!(n(MOTE_FAR + 1.0, Air::default()), 0);
        let wet = Air {
            rain: 1.0,
            ..Air::default()
        };
        assert!(n(5.0, wet) < n(5.0, Air::default()));
        assert!(
            Air {
                snowy: 1.0,
                ..Air::default()
            }
            .dust()
            .min_element()
                > 0.8
        );
    }

    /// A mote's word carries its colour, its purple and its alpha.
    #[test]
    fn a_motes_word_holds_its_look() {
        let w = mote_word(Vec3::ONE, 1.0, 1.0);
        assert_eq!(w & 0xFF, 255);
        assert_eq!((w >> 8) & 0xFF, 255);
        assert_eq!(w >> 20, 0xFFF);
        let faded = faded_mote_word(w, 0.2);
        assert_eq!(faded & 0xFF, 51);
        assert_eq!(faded & !0xFF, w & !0xFF);
    }

    /// The portal's colour and its reach ride in its ball's empty entries.
    #[test]
    fn a_gates_ball_carries_its_axis_radius_and_heart() {
        let g = gate();
        let b = ball(&g);
        let m = b.matrix3;
        assert_eq!(Vec3::new(m.y_axis.y, m.z_axis.z, m.x_axis.z), g.axis);
        assert!((m.y_axis.z - g.radius).abs() < 1e-6);
        assert_eq!(Vec3::new(m.y_axis.x, m.z_axis.x, m.z_axis.y), g.heart);
        assert!(m.x_axis.x * crate::puffs::PUFF_SIZE >= g.radius);
    }

    /// All of the funnel lies within its radius of its middle, so within the outline of its ball.
    #[test]
    fn a_funnel_lies_within_its_ball() {
        let g = gate();
        for i in 0..=100_u8 {
            let out = f32::from(i) / 100.0;
            let far = pyreal_primitives::num::math::hypotf(out * g.radius, sunk(out, g.radius));
            assert!(far <= g.radius * 1.0001, "{out}: {far}");
        }
        assert!(ball(&g).matrix3.x_axis.x * crate::puffs::PUFF_SIZE > g.radius);
    }

    /// A portal's colour is deepened with its hue kept, so an orange portal stays orange and not
    /// red, and is as bright as its light says.
    #[test]
    fn a_portals_colour_keeps_its_hue() {
        let hue = |c: Vec3| {
            let (lo, hi) = (c.min_element(), c.max_element());
            let mid = c.x + c.y + c.z - lo - hi;
            (mid - lo) / (hi - lo)
        };
        let orange = Vec3::new(0.93, 0.21, 0.05);
        let held_orange = held(orange, Vec3::new(0.5, 0.1, 0.0));
        assert!(
            (hue(held_orange) - hue(orange)).abs() < 1e-4,
            "{held_orange}"
        );
        assert!((held_orange.max_element() - 0.5).abs() < 1e-6);
        let least = orange.min_element() / orange.max_element();
        assert!((held_orange.min_element() / 0.5 - powf(least, HUE)).abs() < 1e-4);
        assert_eq!(held(Vec3::splat(0.3), Vec3::splat(2.0)), Vec3::ONE);
    }
}
