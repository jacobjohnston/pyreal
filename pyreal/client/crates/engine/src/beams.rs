//! Beams of light: an emitter that lays one long, thin rod of a luminous colour and holds it still.
//!
//! Retail draws such a rod as it is, a faint line of its colour fading as its particle does. Here
//! it is a beam ([`beam_of`], [`still`]): a white-hot core of the rod's own width in a soft halo of
//! its colour, bright enough to bloom, shooting out along its length as it is born, with pulses
//! running along it, and fading on retail's clock. Its light falls from the whole rod ([`lamp`]), so
//! it lights the ground under it and what it touches. `shaders/beams.wgsl` draws it.

use glam::{Affine3A, Vec3};
use pyreal_assets::{GfxObj, Surface};
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_primitives::DataId;

use crate::asset::texture::TextureSource;
use crate::lamps::decode;

/// A rod drawn as a beam: its half length and its radius along its own x (picture units), and its
/// colour (linear, brightest channel 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beam {
    pub half: f32,
    pub radius: f32,
    pub colour: Vec3,
}

/// How many times longer than it is thick a rod must be, and its least length (picture units).
const SLENDER: f32 = 40.0;
const LEAST_LENGTH: f32 = 1.0;
/// The least luminosity of a beam's surfaces.
const LUMINOUS: f32 = 0.5;

/// Picture `gfx` as a beam, if it is one: a rod along its x many times longer than it is thick,
/// every surface of it luminous or added.
#[must_use]
pub fn beam_of(store: &RetailDatStore, gfx: DataId) -> Option<Beam> {
    let g = decode::<GfxObj>(store, DbType::GfxObj, gfx)?;
    let (lo, hi) = g.vertex_array.vertices.iter().fold(
        (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
        |(lo, hi), v| {
            let p = Vec3::new(v.position.x, v.position.y, v.position.z);
            (lo.min(p), hi.max(p))
        },
    );
    let size = hi - lo;
    let thick = size.y.max(size.z);
    // Drawn about its middle, which its particle stands at.
    let centred = (lo.x + hi.x).abs() < size.x * 0.05;
    if size.x < LEAST_LENGTH || size.x < thick * SLENDER || thick <= 0.0 || !centred {
        return None;
    }
    let src = TextureSource::new(store);
    let mut colour = Vec3::ZERO;
    for s in &g.surfaces {
        let surf = decode::<Surface>(store, DbType::Surface, *s)?;
        if surf.surface_type & 0x1_0000 == 0 && surf.luminosity < LUMINOUS {
            return None;
        }
        colour += surf
            .color_value
            .map(crate::lamps::argb_linear)
            .or_else(|| Some(Vec3::from(src.average_linear(surf.orig_texture_id?).ok()?)))?;
    }
    (colour.max_element() > 0.02).then(|| Beam {
        half: size.x * 0.5,
        radius: thick * 0.5,
        colour: colour / colour.max_element(),
    })
}

/// Whether emitter `e` holds its particles still where it lays them: none of its pushes moves them.
#[must_use]
pub fn still(e: &pyreal_animation::data::ParticleEmitterInfo) -> bool {
    let moves = |v: pyreal_primitives::Vec3, most: f32| {
        most.abs() > 1e-4 && (v.x.abs() + v.y.abs() + v.z.abs()) > 1e-4
    };
    !moves(e.a, e.max_a) && !moves(e.b, e.max_b) && !moves(e.c, e.max_c) && e.max_particles <= 4
}

/// How bright a beam is at `alpha` (1 - its particle's translucency) of `first` (its emitter's
/// first): whole at its birth, fading to nothing on retail's clock.
#[must_use]
pub fn strength(alpha: f32, first: f32) -> f32 {
    (alpha / first.max(1e-3)).clamp(0.0, 1.0)
}

/// A beam's light: its intensity and falloff (metres) round its rod, and how far its colour is paled
/// toward white (a bright light's colour washes out).
const LAMP_INTENSITY: f32 = crate::lamps::MAGIC_INTENSITY;
const LAMP_FALLOFF: f32 = 3.0;
const LAMP_PALING: f32 = 0.25;

/// The light of a beam of `colour` from `from` to `to` (render space) at `strength`: one lamp
/// lighting from the nearest point of its rod.
#[must_use]
pub fn lamp(
    from: Vec3,
    to: Vec3,
    colour: Vec3,
    strength: f32,
    cell: u32,
) -> Option<crate::lamps::Lamp> {
    if strength <= 0.01 {
        return None;
    }
    let source = crate::lamps::LampSource {
        client_offset: None,
        kind: crate::lamps::LampKind::Beam,
        offset: Vec3::ZERO,
        colour,
        intensity: LAMP_INTENSITY,
        falloff: LAMP_FALLOFF,
        flicker: crate::lamps::Flicker::Steady,
        shadows: false,
    };
    let at = Affine3A::from_translation((from + to) * 0.5);
    let mut l = crate::lamps::place(&source, &at, cell, u32::MAX);
    l.colour = colour.lerp(Vec3::ONE, LAMP_PALING);
    l.candela *= strength;
    l.intensity = strength;
    l.line = (to - from) * 0.5;
    l.seed = 1;
    Some(l)
}

/// How many points along a beam are kept above the drawn ground.
const GROUND_SAMPLES: usize = 8;

/// A rod from `from` to `to` laid on the drawn ground, `offset` its height over retail's at a
/// point: its ends lifted by the offset under them, and the whole by any bulge between them.
#[must_use]
pub fn laid(from: Vec3, to: Vec3, offset: &impl Fn(glam::Vec2) -> f32) -> (Vec3, Vec3) {
    let (lo, hi) = (offset(from.truncate()), offset(to.truncate()));
    #[allow(clippy::cast_precision_loss)] // a few samples
    let bulge = (1..GROUND_SAMPLES)
        .map(|k| {
            let t = k as f32 / GROUND_SAMPLES as f32;
            offset(from.lerp(to, t).truncate()) - (lo + (hi - lo) * t)
        })
        .fold(0.0f32, f32::max);
    (from + Vec3::Z * (lo + bulge), to + Vec3::Z * (hi + bulge))
}

impl crate::particles::Particles {
    /// Lays this frame's beams and their light on the ground as it is drawn ([`laid`]): a rod
    /// retail lays just over its ground stays over a smoothed one.
    pub fn lay_beams(&mut self, offset: impl Fn(glam::Vec2) -> f32) {
        for d in &mut self.drawn {
            if d.look != crate::particles::Look::Beam {
                continue;
            }
            let Some(Some(b)) = self
                .sprites
                .get(&d.sprite)
                .map(|s| s.as_ref().and_then(|s| s.beam))
            else {
                continue;
            };
            let mid = Vec3::from(d.transform.translation);
            let axis = Vec3::from(d.transform.matrix3.x_axis) * b.half;
            let (from, to) = laid(mid - axis, mid + axis, &offset);
            d.transform.translation = ((from + to) * 0.5).into();
            d.transform.matrix3.x_axis = ((to - from) / (2.0 * b.half)).into();
        }
        for l in &mut self.glow_lamps {
            if l.kind == crate::lamps::LampKind::Beam {
                let (from, to) = laid(l.position - l.line, l.position + l.line, &offset);
                l.position = (from + to) * 0.5;
                l.line = (to - from) * 0.5;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rod(beam: Option<Beam>) -> crate::particles::Sprite {
        crate::particles::Sprite {
            mesh: crate::scene::MeshId(0),
            draws: Vec::new(),
            cards: Vec::new(),
            mode: 0,
            reach: 1.0,
            tone: crate::lamps::Tone::default(),
            size: 2.5,
            colour: Vec3::new(0.0, 1.0, 1.0),
            slender: true,
            half: 2.5,
            bound: 2.5,
            fire: None,
            glow: None,
            soft: false,
            beam,
            spark: None,
        }
    }

    const CYAN: Beam = Beam {
        half: 2.5,
        radius: 0.013,
        colour: Vec3::new(0.0, 1.0, 1.0),
    };

    /// A rod of light held still is a beam; one its emitter pushes along stays retail's picture.
    #[test]
    fn a_still_rod_of_light_is_a_beam() {
        let mut e = pyreal_animation::data::ParticleEmitterInfo {
            max_particles: 1,
            ..Default::default()
        };
        assert_eq!(
            crate::roles::role_of(0x0100_413F, &rod(Some(CYAN)), &e),
            crate::roles::Role::Beam
        );
        assert_ne!(
            crate::roles::role_of(0x0100_413F, &rod(None), &e),
            crate::roles::Role::Beam
        );
        e.a = pyreal_primitives::Vec3::new(0.0, 0.0, 1.0);
        e.max_a = 2.0;
        assert!(!still(&e));
        assert_ne!(
            crate::roles::role_of(0x0100_413F, &rod(Some(CYAN)), &e),
            crate::roles::Role::Beam
        );
    }

    /// A beam is whole at its birth and fades on retail's clock: as its translucency rises from
    /// its emitter's first to one.
    #[test]
    fn a_beam_fades_as_retail_fades_its_rod() {
        assert!((strength(0.3, 0.3) - 1.0).abs() < 1e-6);
        assert!((strength(0.15, 0.3) - 0.5).abs() < 1e-6);
        assert!(strength(0.0, 0.3).abs() < 1e-6);
        assert!((strength(0.9, 0.3) - 1.0).abs() < 1e-6);
    }

    /// A beam's light is one lamp over its whole rod, as bright as the beam, and none once it
    /// has faded; its record carries the rod.
    #[test]
    fn a_beams_light_is_one_lamp_along_its_rod() {
        let (from, to) = (Vec3::new(10.0, 0.0, 1.0), Vec3::new(10.0, 15.0, 1.0));
        let l = lamp(from, to, CYAN.colour, 0.5, 0).expect("a lamp");
        assert_eq!(l.kind, crate::lamps::LampKind::Beam);
        assert!(l.position.distance(Vec3::new(10.0, 7.5, 1.0)) < 1e-5);
        assert!(l.line.distance(Vec3::new(0.0, 7.5, 0.0)) < 1e-5);
        assert!((l.reach() - (l.range + 7.5)).abs() < 1e-5);
        assert!((l.intensity - 0.5).abs() < 1e-6);
        assert!(
            l.colour.z > l.colour.x,
            "it keeps its colour: {:?}",
            l.colour
        );
        assert!(lamp(from, to, CYAN.colour, 0.0, 0).is_none());
        let b = crate::lamps::lamp_bytes(&l, 0, 0);
        let word =
            |k: usize| u32::from_le_bytes(b[k * 4..k * 4 + 4].try_into().unwrap_or_default());
        assert_eq!(f32::from_bits(word(9)), 7.5);
        assert_ne!(word(7) & (1 << 19), 0);
    }

    /// A rod is laid on the drawn ground: lifted by the offset at its ends, and as a whole by a
    /// bulge between them; on retail's ground it stays where it is.
    #[test]
    fn a_rod_is_laid_on_the_drawn_ground() {
        let (from, to) = (Vec3::new(0.0, 0.0, 0.1), Vec3::new(16.0, 0.0, 0.1));
        assert_eq!(laid(from, to, &|_| 0.0), (from, to));
        let (a, b) = laid(from, to, &|p| p.x * 0.01);
        assert!(
            (a.z - 0.1).abs() < 1e-5 && (b.z - 0.26).abs() < 1e-5,
            "{a} {b}"
        );
        let (a, b) = laid(from, to, &|p| {
            if (p.x - 8.0).abs() < 1.0 {
                0.3
            } else {
                0.0
            }
        });
        assert!(
            (a.z - 0.4).abs() < 1e-5 && (b.z - 0.4).abs() < 1e-5,
            "{a} {b}"
        );
    }
}
