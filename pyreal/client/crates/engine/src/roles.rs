//! Roles: what each emitter of a body is, decided once for its emitter and its picture.
//!
//! A creature's look is its emitters'. Each is told by its picture and how its particles behave
//! ([`role_of`]): liquid, a volume of vapour or smoke, flame, lightning, light, a lamp's light
//! sprite, or a picture drawn as it is. The answer is kept for the emitter's info and picture
//! ([`Particles::role`]), so an emitter keeps its role while others come and go (a spell's, a
//! summoning's), and one whose picture is not ready yet is asked again until it is. Fire
//! ([`crate::body_fire`]), the volumes ([`crate::puffs`]), lightning ([`crate::bolts`]), liquid
//! and light ([`crate::glow`]) all read it, and so do a body's lamps ([`Particles::setup_lamps`]).
//! A spell's flame is never fire, nor a bolt's stream of smoke a volume: they stay retail's puffs
//! ([`spell_flame`], [`crate::spell_fire`]); a broad ball of light held still is no fire either
//! ([`held_glow`]); a Whirling Blade's sparkles stay retail's glints
//! ([`crate::spell_blade::sparkle`]).

use std::sync::Arc;

use glam::Vec3;
use pyreal_animation::data::ParticleEmitterInfo;
use pyreal_animation::particles::ParticleEmitter;
use pyreal_animation::MotionDriver;

use crate::lamps::{Lamp, LampKind};
use crate::particles::{blob_of, is_light_sprite, sprite_of, Particles, Sprite};

/// How an emitter of a body is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Role {
    /// As its picture, as [`crate::particles::look_of`] draws it.
    Picture,
    /// One steady additive sprite standing for a lamp's light.
    Light,
    /// Liquid ([`blob_of`]): which.
    Blob(u8),
    /// One of the body's volumes ([`crate::puffs`]): its kind.
    Volume(u8),
    /// Flame ([`crate::body_fire`]): its colour.
    Fire(Vec3),
    /// Lightning, in a body with a volume ([`crate::bolts`]); alone, as [`lone`] says.
    Bolt,
    /// Light, a ball (0) or a star (1) ([`crate::glow`]).
    Glow(u8),
    /// A rod of light held still, drawn as a beam ([`crate::beams`]).
    Beam,
}

/// The role of an emitter `e` drawing picture `id` (`sprite`).
#[must_use]
pub fn role_of(id: u32, sprite: &Sprite, e: &ParticleEmitterInfo) -> Role {
    if crate::surge::is_picture(id) {
        // A font of energy's bursts are grey and added as steam is ([`crate::surge`]).
        Role::Picture
    } else if let Some(b) = blob_of(id) {
        Role::Blob(b)
    } else if crate::spell_acid::liquid(id, e) {
        Role::Blob(crate::spell_acid::KIND)
    } else if let Some(k) =
        crate::puffs::smoke_of(sprite, e).or_else(|| crate::puffs::kind_of(sprite, e))
    {
        // A bolt's stream of smoke stays retail's puffs, tapering behind it; a crystal's cold
        // stars are retail's too.
        if crate::spell_fire::stream(e) || crate::lobes::pictured(k) {
            Role::Picture
        } else {
            Role::Volume(k)
        }
    } else if crate::bolts::is_bolt(sprite, e) {
        Role::Bolt
    } else if (sprite.fire.is_some() && (spell_flame(e) || held_glow(sprite, e)))
        || crate::spell_blade::sparkle(id, e)
    {
        Role::Picture
    } else if let Some(c) = sprite.fire {
        Role::Fire(c)
    } else if sprite.beam.is_some() && crate::beams::still(e) {
        Role::Beam
    } else {
        lone(sprite, e)
    }
}

/// Whether `e` is a spell's flame (a bolt's stream or its burst, [`crate::spell_fire`]), drawn as
/// retail's puffs rather than as a body of fire.
#[must_use]
pub fn spell_flame(e: &ParticleEmitterInfo) -> bool {
    crate::spell_fire::stream(e) || crate::spell_fire::burst(e)
}

/// Whether `e` holds one broad ball of light still (a Festival Stone's haze): a glow, not a fire,
/// though its picture is near a flame puff's. A torch's glow is smaller, and burns with it.
#[must_use]
pub fn held_glow(sprite: &Sprite, e: &ParticleEmitterInfo) -> bool {
    is_light_sprite(e) && 2.0 * sprite.half * e.start_scale >= crate::lamps::BROAD
}

/// The role of an emitter that is no volume, fire or lightning: light, a lamp's sprite or a picture.
#[must_use]
pub fn lone(sprite: &Sprite, e: &ParticleEmitterInfo) -> Role {
    match sprite.glow {
        Some(g) if sprite.additive() => Role::Glow(g.kind as u8),
        _ if sprite.additive() && is_light_sprite(e) => Role::Light,
        _ => Role::Picture,
    }
}

/// The fewest parts of a solid body that burn when it is wrapped in fire.
const WRAPPED_PARTS: usize = 8;

/// Whether `driver` is a solid body wrapped in fire (a burning knight), its emitters' `roles` in
/// order. Its flames are drawn as retail's pictures: as a body of fire they are thinner than the
/// limbs they are on, and hidden by them.
#[must_use]
pub fn wrapped(driver: &MotionDriver, roles: &[Option<Role>]) -> bool {
    let mut parts: Vec<u32> = driver
        .particles
        .iter()
        .zip(roles)
        .filter(|(_, r)| matches!(r, Some(Role::Fire(_))))
        .map(|(e, _)| e.part_index)
        .collect();
    parts.sort_unstable();
    parts.dedup();
    parts.len() >= WRAPPED_PARTS
        && crate::puffs::solid_body(driver)
        && !crate::body_fire::molten_core(driver)
}

/// The colour of the light an emitter's sparks shed on the solid body that wears them: an endless
/// stream of retail's lightning.
#[must_use]
pub fn spark(sprite: &Sprite, e: &ParticleEmitterInfo) -> Option<glam::Vec3> {
    sprite
        .spark
        .filter(|_| e.total_particles <= 0 && e.total_seconds <= 0.0)
}

/// The roles kept: each by its emitter info (held, so its address is never another's) and picture.
// ORDER-OK: looked up by emitter, never iterated.
pub type Roles = std::collections::HashMap<(usize, u32), (Arc<ParticleEmitterInfo>, Role)>;

impl Particles {
    /// Emitter `e`'s role, kept once its picture is ready; `None` while it is not, or when the
    /// picture draws nothing.
    pub fn role(&mut self, e: &ParticleEmitter) -> Option<Role> {
        let id = sprite_of(&e.info).0;
        let key = (Arc::as_ptr(&e.info) as usize, id);
        if let Some((_, r)) = self.roles.get(&key) {
            return Some(*r);
        }
        let r = role_of(id, self.sprites.get(&id)?.as_ref()?, &e.info);
        self.roles.insert(key, (Arc::clone(&e.info), r));
        Some(r)
    }

    /// Emitter `e`'s role as kept, or as it would be.
    #[must_use]
    pub fn role_now(&self, e: &ParticleEmitter) -> Option<Role> {
        let id = sprite_of(&e.info).0;
        match self.roles.get(&(Arc::as_ptr(&e.info) as usize, id)) {
            Some((_, r)) => Some(*r),
            None => Some(role_of(id, self.sprites.get(&id)?.as_ref()?, &e.info)),
        }
    }

    /// What `driver`'s emitters carry: whether any burns as fire, and any light of its own (a
    /// glow other than a glint, an acid cloud's).
    #[must_use]
    pub fn carries(&self, driver: &MotionDriver) -> (bool, bool) {
        let (mut fire, mut light) = (false, false);
        let molten = crate::body_fire::molten_core(driver);
        let solid = self.smoke && crate::puffs::solid_body(driver);
        let shown = |e: &&ParticleEmitter| !crate::eye_glow::stands_for(driver, e);
        for e in driver.particles.iter().filter(shown) {
            light |= solid
                && self
                    .sprites
                    .get(&sprite_of(&e.info).0)
                    .and_then(|s| spark(s.as_ref()?, &e.info))
                    .is_some();
            match self.role_now(e) {
                Some(Role::Fire(_)) => fire |= self.fire_bodies && !molten,
                Some(Role::Glow(_)) => {
                    let glint = self
                        .sprites
                        .get(&sprite_of(&e.info).0)
                        .and_then(|s| s.as_ref()?.glow)
                        .is_some_and(|g| g.glint());
                    light |= !glint;
                }
                Some(Role::Volume(crate::puffs::ACID)) => light |= self.smoke,
                _ => {}
            }
        }
        (fire, light)
    }

    /// Which of `lamps`, its setup's placed where `driver`'s body stands, still light it: none
    /// while it burns (its fire's lamp stands for them), and not its emitters' glow while they
    /// carry their own ([`Self::gather`]).
    #[must_use]
    pub fn setup_lamps(&self, driver: &MotionDriver, mut lamps: Vec<Lamp>) -> Vec<Lamp> {
        // A portal drawn as a vortex carries its own light ([`crate::gates::lamp`]).
        if self.portals && crate::gates::is_portal(driver) || self.disc(driver).is_some() {
            lamps.clear();
            return lamps;
        }
        // A crystal's light is its motes', in its own colour ([`crate::sparks`]).
        if self.crystal_tint(driver).is_some() {
            lamps.clear();
        }
        match self.carries(driver) {
            (true, _) => lamps.clear(),
            (false, true) => lamps.retain(|l| l.kind != LampKind::Glow),
            (false, false) => {}
        }
        // A body of snow ([`crate::puffs::SNOW`]) is lit, not a light: its cold lights would pool
        // their colour on the ground round it.
        let snowy = self.smoke
            && driver
                .particles
                .iter()
                .any(|e| self.role_now(e) == Some(Role::Volume(crate::puffs::SNOW)));
        if snowy {
            lamps.clear();
        }
        // A bolt of flame lights in its flame's colour, flickering ([`crate::spell_fire::light`]).
        if let Some(fire) = self.spells.then(|| self.stream_fire(driver)).flatten() {
            for l in &mut lamps {
                l.colour = crate::spell_fire::light(fire);
                l.flicker = crate::lamps::Flicker::Lively;
            }
        }
        // A Frost Bolt's light is soft ([`crate::spell_frost::LIGHT`]).
        let frost_bolt = self.spells
            && driver
                .particles
                .iter()
                .any(|e| crate::spell_frost::stream(sprite_of(&e.info).0, &e.info));
        if frost_bolt {
            for l in &mut lamps {
                crate::appear::dim(l, crate::spell_frost::LIGHT);
            }
        }
        // A Force Bolt lights in its white gold ([`crate::spell_force`]).
        let force_bolt = self.spells
            && crate::spell_force::is_force(driver)
            && driver
                .particles
                .iter()
                .any(|e| crate::spell_haze::ring_stream(sprite_of(&e.info).0, &e.info));
        if force_bolt {
            for l in &mut lamps {
                l.colour = crate::spell_force::GOLD;
            }
        }
        // A bolt of lightning lights in its colour, flickering ([`crate::spell_lightning`]).
        if let Some(c) = self.spells.then(|| self.stream_lightning(driver)).flatten() {
            for l in &mut lamps {
                l.colour = crate::spell_lightning::light(c);
                l.flicker = crate::lamps::Flicker::Lively;
            }
        }
        lamps
    }

    /// The colour of `driver`'s bolt of lightning's streak ([`crate::spell_lightning`]), if it
    /// has one.
    #[must_use]
    pub fn stream_lightning(&self, driver: &MotionDriver) -> Option<Vec3> {
        driver.particles.iter().find_map(|e| {
            let id = sprite_of(&e.info).0;
            let s = self.sprites.get(&id)?.as_ref()?;
            crate::spell_lightning::streak(id, &e.info).then_some(s.colour)
        })
    }

    /// The flame colour of `driver`'s bolt stream ([`crate::spell_fire::stream`]), if it has one.
    #[must_use]
    pub fn stream_fire(&self, driver: &MotionDriver) -> Option<Vec3> {
        driver.particles.iter().find_map(|e| {
            let fire = self.sprites.get(&sprite_of(&e.info).0)?.as_ref()?.fire?;
            crate::spell_fire::stream(&e.info).then_some(fire)
        })
    }
}
