//! Vital and weapon aura spells' sparks drawn as glowing sigils: retail's coloured stars keep their
//! flight, each drawn instead as a shape of light in its spell's colour (`shaders/particles.wgsl`).
//!
//! A vital spell (Heal, Harm, Revitalize, Enfeeble, Mana Boost, Mana Drain, the void's
//! Destructive Curse, Dirty Fighting's bleed), each vital transfer and each regeneration spell
//! bursts, draws in or swarms stars of its vitals' colours: a red drop of blood for Health, a
//! yellow diamond for Stamina and a blue circle for Mana. The void's curses send black wisps.
//!
//! A weapon aura's swarm, and an armor bane's or lure's (they share its scripts by colour), takes
//! the sign of what its spell changes where the client knows the spell ([`aura_shape`]): a drop of
//! blood for damage, a star for elemental damage, a heart for attack, a shield for defense,
//! chevrons for speed, a circle for mana conversion; a flame, snowflake, lightning bolt, bubbles,
//! arrowhead, blade or hammer for its armor's resistance to fire, cold, lightning, acid, piercing,
//! slashing or bludgeoning; a steel plate for Impenetrability, cracked for Brittlemail. Otherwise
//! its colour's weapon aura's sign.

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
    Void = 8,
    Flame = 9,
    Bolt = 10,
    Bubbles = 11,
    Arrowhead = 12,
    Blade = 13,
    Hammer = 14,
    /// Its own picture's shape, lit as a sigil's ([`crate::spell_marks`]).
    Picture = 15,
    Triangle = 16,
    CrackedTriangle = 17,
}

/// Retail's coloured stars: red, orange, yellow, green, blue and purple.
const RED: u32 = 0x0100_10B2;
const ORANGE: u32 = 0x0100_10B9;
const YELLOW: u32 = 0x0100_10AD;
const GREEN: u32 = 0x0100_10AF;
const BLUE: u32 = 0x0100_10A3;
const PURPLE: u32 = 0x0100_10C2;
/// Retail's white star (Impenetrability's and Brittlemail's).
const WHITE: u32 = 0x0100_10F9;
/// The void's dark star.
const VOID: u32 = 0x0100_10F7;
/// The void wisp's faint fringe.
const VOID_COLOUR: Vec3 = Vec3::new(0.22, 0.04, 0.5);

/// Each star's sigil colour (linear, brightest channel 1).
const COLOURS: [(u32, Vec3); 7] = [
    (RED, Vec3::new(1.0, 0.07, 0.05)),
    (ORANGE, Vec3::new(1.0, 0.5, 0.1)),
    (YELLOW, Vec3::new(1.0, 0.85, 0.2)),
    (GREEN, Vec3::new(0.3, 1.0, 0.12)),
    (BLUE, Vec3::new(0.1, 0.32, 1.0)),
    (PURPLE, Vec3::new(0.62, 0.18, 1.0)),
    (WHITE, Vec3::new(0.42, 0.55, 0.85)),
];

/// How much bigger a vital spell's sigil is drawn than retail's star, and an aura's; one in how
/// many of an aura's sparks is drawn (its swarm thick enough to read each sign); how bright a
/// sigil's heart, and how far its halo spreads (over its card's half width).
pub const SCALE: f32 = 1.6;
pub const AURA_SCALE: f32 = 3.2;
pub const AURA_KEEP: u32 = 3;
/// How much bigger a void curse's wisp is drawn than its dark star, and one in how many is drawn,
/// so its curse's own sparks show through.
pub const VOID_SCALE: f32 = 2.6;
pub const VOID_KEEP: u32 = 2;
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
/// stars shrinking over a second) or draw (stars closing in over a second), a regeneration spell's
/// swarm (three seconds raising, five lowering, thicker at higher levels), or a weapon
/// aura's swarm (a second and a half, one every fortieth of a second).
#[must_use]
pub fn sigil(id: u32, e: &ParticleEmitterInfo) -> Option<Sigil> {
    let near = |a: f64, b: f64| (a - b).abs() < 0.01;
    // A void curse's dark stars: Destructive Curse's burst, Festering Curse's slow swarm and
    // Weakening Curse's big one.
    let curse = id == VOID
        && match e.particle_type {
            ParticleType::Explode => near(f64::from(e.start_scale), 1.5) && near(e.lifespan, 1.0),
            ParticleType::Swarm => {
                (1.0..=2.0).contains(&e.start_scale)
                    && e.final_scale <= 0.1
                    && (near(e.lifespan, 5.0) || near(e.lifespan, 2.0) || near(e.lifespan, 2.5))
            }
            _ => false,
        };
    if curse {
        return Some(Sigil {
            shape: Shape::Void,
            colour: VOID_COLOUR,
            aura: false,
        });
    }
    let colour = COLOURS.iter().find(|c| c.0 == id)?.1;
    let vital = matches!(id, RED | YELLOW | BLUE)
        && near(e.lifespan, 1.0)
        && match e.particle_type {
            ParticleType::Explode => near(f64::from(e.start_scale), 1.5),
            ParticleType::Implode => near(f64::from(e.start_scale), 1.0),
            _ => false,
        };
    let regen = matches!(id, RED | YELLOW | BLUE)
        && e.particle_type == ParticleType::Swarm
        && (near(e.lifespan, 3.0) || near(e.lifespan, 5.0));
    if vital || regen {
        let shape = match id {
            RED => Shape::Drop,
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
        WHITE => Shape::Triangle,
        _ => Shape::Circle,
    };
    Some(Sigil {
        shape,
        colour,
        aura: true,
    })
}

/// The sign of an aura's sparks of picture `id` when the client knows its spell changes `aura`
/// (`pyreal_world_data::effect_numbering::aura_of`): `Some(None)` for retail's stars (a lock's
/// spell, a dispel), `None` where `aura` plays no such colour (another aura on the same body).
#[must_use]
pub fn aura_shape(aura: u8, id: u32) -> Option<Option<Shape>> {
    use pyreal_world_data::effect_numbering as n;
    let (colour, shape) = match aura {
        n::AURA_DAMAGE => (RED, Shape::Drop),
        n::AURA_ELEMENTAL => (RED, Shape::Star),
        n::AURA_ATTACK => (ORANGE, Shape::Heart),
        n::AURA_DEFENSE => (YELLOW, Shape::Shield),
        n::AURA_SPEED => (GREEN, Shape::Chevrons),
        n::AURA_MANA => (PURPLE, Shape::Circle),
        n::BANE_FIRE => (RED, Shape::Flame),
        n::BANE_COLD => (BLUE, Shape::Snowflake),
        n::BANE_ELECTRIC => (PURPLE, Shape::Bolt),
        n::BANE_ACID => (GREEN, Shape::Bubbles),
        n::ARMOR_UP => (WHITE, Shape::Triangle),
        n::ARMOR_DOWN => (WHITE, Shape::CrackedTriangle),
        n::BANE_PIERCING => (ORANGE, Shape::Arrowhead),
        n::BANE_SLASHING => (YELLOW, Shape::Blade),
        n::BANE_BLUDGEONING => (PURPLE, Shape::Hammer),
        n::AURA_OTHER => return Some(None),
        _ => return None,
    };
    (colour == id).then_some(Some(shape))
}

/// How opaque a vital spell's sigil from emitter `e` is at `t` (its age over its life): a drawn-in
/// one, or a raising regeneration's, grows solid as it nears the body, fading only as it lands; a
/// burst one, or a lowering regeneration's, thins as it flies out.
#[must_use]
pub fn shows(e: &ParticleEmitterInfo, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let arrives = match e.particle_type {
        ParticleType::Implode => true,
        ParticleType::Swarm => (e.lifespan - REGEN_RAISING).abs() < 0.01,
        _ => false,
    };
    if arrives {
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
/// A raising regeneration's swarm lives three seconds (a lowering one's five).
const REGEN_RAISING: f64 = 3.0;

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
            (RED, &burst, Shape::Drop),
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
        let draw = emitter(ParticleType::Implode, 1.0, 1.0, 0.0);
        let burst = emitter(ParticleType::Explode, 1.5, 1.0, 0.0);
        let inward = |t| shows(&draw, t);
        let outward = |t| shows(&burst, t);
        assert!(inward(0.0) < 0.2 && inward(0.4) < inward(0.8) && inward(0.9) > 0.95);
        assert!(inward(1.0) < 1e-6);
        assert!((outward(0.0) - 1.0).abs() < 1e-6 && outward(0.5) < outward(0.2));
        assert!(outward(1.0) < 1e-6);
        // A raising regeneration's swarm grows solid, a lowering one's thins.
        let raising = emitter(ParticleType::Swarm, 1.2, 3.0, 0.033);
        let lowering = emitter(ParticleType::Swarm, 1.2, 5.0, 0.033);
        assert!(shows(&raising, 0.1) < shows(&raising, 0.8));
        assert!(shows(&lowering, 0.1) > shows(&lowering, 0.8));
    }

    #[test]
    fn a_regeneration_spells_swarm_takes_its_vitals_sign() {
        for life in [3.0, 5.0] {
            let swarm = emitter(ParticleType::Swarm, 1.2, life, 0.033);
            let s = |id| sigil(id, &swarm).map(|s| (s.shape, s.aura));
            assert_eq!(s(RED), Some((Shape::Drop, false)));
            assert_eq!(s(YELLOW), Some((Shape::Diamond, false)));
            assert_eq!(s(BLUE), Some((Shape::Circle, false)));
            assert_eq!(s(GREEN), None);
        }
    }

    #[test]
    fn a_void_curses_dark_stars_are_the_void_sign() {
        let burst = emitter(ParticleType::Explode, 1.5, 1.0, 0.0);
        let fester = emitter(ParticleType::Swarm, 1.2, 5.0, 0.02);
        let weaken = emitter(ParticleType::Swarm, 2.0, 2.0, 0.1);
        for e in [&burst, &fester, &weaken] {
            assert_eq!(sigil(VOID, e).map(|s| s.shape), Some(Shape::Void));
        }
        // A void bolt's small dark stars stay retail's.
        assert!(sigil(VOID, &emitter(ParticleType::Explode, 0.3, 1.0, 0.2)).is_none());
        assert!(sigil(VOID, &emitter(ParticleType::Swarm, 0.6, 4.0, 0.067)).is_none());
    }

    #[test]
    fn a_known_auras_spell_names_its_sign() {
        use pyreal_world_data::effect_numbering as n;
        assert_eq!(aura_shape(n::BANE_FIRE, RED), Some(Some(Shape::Flame)));
        assert_eq!(aura_shape(n::AURA_DAMAGE, RED), Some(Some(Shape::Drop)));
        assert_eq!(
            aura_shape(n::BANE_BLUDGEONING, PURPLE),
            Some(Some(Shape::Hammer))
        );
        assert_eq!(aura_shape(n::AURA_MANA, PURPLE), Some(Some(Shape::Circle)));
        // Another colour's aura on the same body says nothing of this one.
        assert_eq!(aura_shape(n::BANE_FIRE, BLUE), None);
        // A lock's spell keeps retail's stars.
        assert_eq!(aura_shape(n::AURA_OTHER, GREEN), Some(None));
        // Impenetrability's plate, Brittlemail's cracked.
        assert_eq!(aura_shape(n::ARMOR_UP, WHITE), Some(Some(Shape::Triangle)));
        assert_eq!(
            aura_shape(n::ARMOR_DOWN, WHITE),
            Some(Some(Shape::CrackedTriangle))
        );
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
        assert_eq!(shape(PURPLE), Shape::Circle);
        assert_eq!(shape(WHITE), Shape::Triangle);
        // Any other picture stays retail's.
        assert!(sigil(0x0100_1234, &swarm).is_none());
    }
}
