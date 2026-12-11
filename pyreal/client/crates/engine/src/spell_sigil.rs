//! Vital and weapon aura spells' sparks drawn as glowing sigils: retail's coloured stars keep their
//! flight, each drawn instead as a shape of light in its spell's colour (`shaders/particles.wgsl`).
//!
//! A vital spell (Heal, Harm, Revitalize, Enfeeble, Mana Boost, Mana Drain, the void's
//! Destructive Curse, Dirty Fighting's bleed) and each vital transfer bursts or draws in stars of
//! its vitals' colours: a red heart for Health, a yellow diamond for Stamina and a blue circle for
//! Mana. A weapon aura's swarm
//! (and the banes and lures that share its scripts) takes its aura's sign: a drop of blood for
//! Blood Drinker, a heart for Heart Seeker, a shield for Defender, chevrons for Swift Killer, a
//! star for Hermetic Link and a snowflake for the cold bane.

use glam::Vec3;
use pyreal_animation::data::{ParticleEmitterInfo, ParticleType};

use crate::glow::{Glow, GlowKind};

/// A sigil's shape, as the shader draws it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Shape {
    Heart = 0,
    Drop = 1,
    Shield = 2,
    Chevrons = 3,
    Star = 4,
    Snowflake = 5,
    Circle = 6,
    Diamond = 7,
}

/// Retail's coloured stars: red, orange, yellow, green, blue and purple.
const RED: u32 = 0x0100_10B2;
const ORANGE: u32 = 0x0100_10B9;
const YELLOW: u32 = 0x0100_10AD;
const GREEN: u32 = 0x0100_10AF;
const BLUE: u32 = 0x0100_10A3;
const PURPLE: u32 = 0x0100_10C2;

/// Each star's sigil colour (linear, brightest channel 1).
const COLOURS: [(u32, Vec3); 6] = [
    (RED, Vec3::new(1.0, 0.07, 0.05)),
    (ORANGE, Vec3::new(1.0, 0.5, 0.1)),
    (YELLOW, Vec3::new(1.0, 0.85, 0.2)),
    (GREEN, Vec3::new(0.3, 1.0, 0.12)),
    (BLUE, Vec3::new(0.1, 0.32, 1.0)),
    (PURPLE, Vec3::new(0.62, 0.18, 1.0)),
];

/// How much bigger a vital spell's sigil is drawn than retail's star, and an aura's; one in how
/// many of an aura's sparks is drawn (its swarm thick enough to read each sign); how bright a
/// sigil's heart, and how far its halo spreads (over its card's half width).
pub const SCALE: f32 = 1.6;
pub const AURA_SCALE: f32 = 3.2;
pub const AURA_KEEP: u32 = 3;
const STRENGTH: f32 = 1.0;
const SPREAD: f32 = 0.55;

/// What an emitter's sparks are drawn as: their shape, colour, and whether they are an aura's
/// ([`AURA_SCALE`], [`AURA_KEEP`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sigil {
    pub shape: Shape,
    pub colour: Vec3,
    pub aura: bool,
}

/// The sigil an emitter drawing picture `id` draws its particles as: a vital spell's burst (big
/// stars shrinking over a second) or draw (stars closing in over a second), or a weapon aura's
/// swarm (a second and a half, one every fortieth of a second).
#[must_use]
pub fn sigil(id: u32, e: &ParticleEmitterInfo) -> Option<Sigil> {
    let near = |a: f64, b: f64| (a - b).abs() < 0.01;
    let colour = COLOURS.iter().find(|c| c.0 == id)?.1;
    let vital = matches!(id, RED | YELLOW | BLUE)
        && near(e.lifespan, 1.0)
        && match e.particle_type {
            ParticleType::Explode => near(f64::from(e.start_scale), 1.5),
            ParticleType::Implode => near(f64::from(e.start_scale), 1.0),
            _ => false,
        };
    if vital {
        let shape = match id {
            RED => Shape::Heart,
            YELLOW => Shape::Diamond,
            _ => Shape::Circle,
        };
        return Some(Sigil {
            shape,
            colour,
            aura: false,
        });
    }
    let aura = e.particle_type == ParticleType::Swarm
        && near(f64::from(e.start_scale), 1.0)
        && near(e.lifespan, 1.5)
        && near(e.birthrate, 0.025);
    if !aura {
        return None;
    }
    let shape = match id {
        RED => Shape::Drop,
        ORANGE => Shape::Heart,
        YELLOW => Shape::Shield,
        GREEN => Shape::Chevrons,
        BLUE => Shape::Snowflake,
        _ => Shape::Star,
    };
    Some(Sigil {
        shape,
        colour,
        aura: true,
    })
}

/// How opaque a vital spell's sigil is at `t` (its age over its life): a drawn-in one grows
/// solid as it nears the body, fading only as it lands; a burst one thins as it flies out.
#[must_use]
pub fn shows(kind: ParticleType, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if kind == ParticleType::Implode {
        let rise = INWARD_FROM + (1.0 - INWARD_FROM) * smooth(t / INWARD_FULL);
        rise * smooth((1.0 - t) / LAND)
    } else {
        (1.0 - t) * (1.0 - t)
    }
}

/// A drawn-in sigil's opacity at birth, the share of its life it takes to grow solid, and the
/// share in which it fades as it lands.
const INWARD_FROM: f32 = 0.15;
const INWARD_FULL: f32 = 0.85;
const LAND: f32 = 0.08;

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// A sigil's light in `colour`, as its card's colour word carries it ([`Glow::word`]).
#[must_use]
pub fn light(colour: Vec3) -> Glow {
    Glow {
        kind: GlowKind::Ball,
        colour,
        strength: STRENGTH,
        spread: SPREAD,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emitter(kind: ParticleType, start: f32, life: f64, rate: f64) -> ParticleEmitterInfo {
        ParticleEmitterInfo {
            particle_type: kind,
            start_scale: start,
            final_scale: 0.1,
            lifespan: life,
            birthrate: rate,
            ..ParticleEmitterInfo::default()
        }
    }

    #[test]
    fn a_vital_spells_stars_are_its_vitals_signs_in_its_colour() {
        let burst = emitter(ParticleType::Explode, 1.5, 1.0, 0.0);
        let draw = emitter(ParticleType::Implode, 1.0, 1.0, 0.0);
        for (id, e, shape) in [
            (RED, &burst, Shape::Heart),
            (YELLOW, &draw, Shape::Diamond),
            (BLUE, &burst, Shape::Circle),
        ] {
            let s = sigil(id, e).unwrap();
            assert_eq!((s.shape, s.aura), (shape, false));
            assert_eq!(s.colour, COLOURS.iter().find(|c| c.0 == id).unwrap().1);
        }
        // The three vitals' colours apart.
        let c = |id| sigil(id, &burst).unwrap().colour;
        assert!(c(RED).x > 0.9 && c(YELLOW).y > 0.8 && c(BLUE).z > 0.9);
        // A smaller, shorter red burst is another spell's (a dirty fighting hit's), and stays
        // retail's.
        assert!(sigil(RED, &emitter(ParticleType::Explode, 0.48, 0.6, 0.0)).is_none());
        // Orange, green and purple stars are no vital's.
        assert!(sigil(ORANGE, &burst).is_none());
    }

    #[test]
    fn a_drawn_in_sigil_grows_solid_and_a_burst_one_thins() {
        let inward = |t| shows(ParticleType::Implode, t);
        let outward = |t| shows(ParticleType::Explode, t);
        assert!(inward(0.0) < 0.2 && inward(0.4) < inward(0.8) && inward(0.9) > 0.95);
        assert!(inward(1.0) < 1e-6);
        assert!((outward(0.0) - 1.0).abs() < 1e-6 && outward(0.5) < outward(0.2));
        assert!(outward(1.0) < 1e-6);
    }

    #[test]
    fn a_weapon_auras_swarm_takes_its_auras_sign() {
        let swarm = emitter(ParticleType::Swarm, 1.0, 1.5, 0.025);
        assert!(sigil(RED, &swarm).unwrap().aura);
        let shape = |id| sigil(id, &swarm).unwrap().shape;
        assert_eq!(shape(RED), Shape::Drop);
        assert_eq!(shape(ORANGE), Shape::Heart);
        assert_eq!(shape(YELLOW), Shape::Shield);
        assert_eq!(shape(GREEN), Shape::Chevrons);
        assert_eq!(shape(BLUE), Shape::Snowflake);
        assert_eq!(shape(PURPLE), Shape::Star);
        // A regeneration spell's slow swarm of the same stars stays retail's.
        assert!(sigil(RED, &emitter(ParticleType::Swarm, 1.2, 3.0, 0.033)).is_none());
        // Any other picture stays retail's.
        assert!(sigil(0x0100_10F9, &swarm).is_none());
    }
}
