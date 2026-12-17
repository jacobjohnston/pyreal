//! `ParticleManager`.
//!
//! The one rule worth stating twice: **"blocking" has nothing to do with collision.**
//! A blocking spawn returns 0 and creates nothing when an emitter with that id already exists,
//! whereas a non-blocking spawn takes the slot. That is what
//! stops a repeated buff from re-seeding its glow every time it is refreshed.

use std::collections::BTreeMap;
use std::sync::Arc;

use pyreal_primitives::num::rng::Ran2;
use pyreal_primitives::Frame;

use crate::data::ParticleEmitterInfo;

use super::emitter::{EmitterContext, ParticleEmitter, NO_PART};

/// The first id the manager gives an emitter created without one: past every slot a script names,
/// so a spell's slot never replaces a creature's own emitters.
pub const AUTO_EMITTER_ID: u32 = 0x8000_0000;

/// The most emitters moved out of their slot to play out that one object keeps; past it the oldest
/// goes, so a burst of spells landing at once stays bounded.
pub const MOST_PLAYING_OUT: usize = 8;

/// Particle emitters indexed by id, with a counter for the next emitter id.
///
/// ORDER-OK: a `BTreeMap` replaces a hash table. The observed iteration order is
/// `(key >> 16 ^ key) % table_size`, which is not reproducible without the table size, and nothing
/// observable depends on it: each emitter updates independently, and the only
/// cross-emitter interaction is creation and destruction by explicit id.
#[derive(Debug, Default, Clone)]
pub struct ParticleManager {
    next_emitter_id: u32,
    emitters: BTreeMap<u32, ParticleEmitter>,
    /// Emitters moved out of their slot to play out, oldest first.
    playing_out: std::collections::VecDeque<u32>,
}

impl ParticleManager {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The number of emitters the manager holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.emitters.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.emitters.is_empty()
    }

    #[must_use]
    pub fn get(&self, id: u32) -> Option<&ParticleEmitter> {
        self.emitters.get(&id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &ParticleEmitter> {
        self.emitters.values()
    }

    /// An explicit id takes that slot. An emitter already there is **replaced**, unless it ends by
    /// itself ([`ParticleEmitter::ends_by_itself`]): that one moves to an id of its own and plays
    /// out, so a second spell landing in slot 1 does not cut the first one's effect short. Returns
    /// the id used, or `None` if creation failed.
    pub fn create_particle_emitter(
        &mut self,
        info: Arc<ParticleEmitterInfo>,
        part_index: u32,
        offset: Frame,
        emitter_id: u32,
        ctx: &EmitterContext,
        rng: &mut Ran2,
    ) -> Option<u32> {
        if emitter_id != 0 {
            if let Some(mut old) = self.emitters.remove(&emitter_id) {
                if old.ends_by_itself() {
                    old.id = self.next_auto_id();
                    self.playing_out.retain(|id| self.emitters.contains_key(id));
                    if self.playing_out.len() >= MOST_PLAYING_OUT {
                        if let Some(oldest) = self.playing_out.pop_front() {
                            self.emitters.remove(&oldest);
                        }
                    }
                    self.playing_out.push_back(old.id);
                    self.emitters.insert(old.id, old);
                }
            }
        }
        let id = if emitter_id == 0 {
            self.next_auto_id()
        } else {
            emitter_id
        };
        let e = ParticleEmitter::new(id, info, part_index, offset, ctx, rng)?;
        self.emitters.insert(id, e);
        Some(id)
    }

    /// The next id from [`AUTO_EMITTER_ID`] up.
    fn next_auto_id(&mut self) -> u32 {
        self.next_emitter_id = self.next_emitter_id.max(AUTO_EMITTER_ID - 1) + 1;
        self.next_emitter_id
    }

    /// Does nothing when the id
    /// is already live.
    pub fn create_blocking_particle_emitter(
        &mut self,
        info: Arc<ParticleEmitterInfo>,
        part_index: u32,
        offset: Frame,
        emitter_id: u32,
        ctx: &EmitterContext,
        rng: &mut Ran2,
    ) -> Option<u32> {
        if emitter_id != 0 && self.emitters.contains_key(&emitter_id) {
            return None;
        }
        self.create_particle_emitter(info, part_index, offset, emitter_id, ctx, rng)
    }

    /// Returns false for 0 and unknown ids.
    pub fn destroy_particle_emitter(&mut self, id: u32) -> bool {
        id != 0 && self.emitters.remove(&id).is_some()
    }

    /// The existing particles finish their
    /// lives.
    pub fn stop_particle_emitter(&mut self, id: u32) -> bool {
        match self.emitters.get_mut(&id) {
            Some(e) => {
                e.stop();
                true
            }
            None => false,
        }
    }

    /// Stops every emitter: none makes more, and what each has finishes its life.
    pub fn stop_all(&mut self) {
        for e in self.emitters.values_mut() {
            e.stop();
        }
    }

    /// Move every emitter's particles by `by`. See [`ParticleEmitter::translate`].
    pub fn translate(&mut self, by: pyreal_primitives::Vec3) {
        for e in self.emitters.values_mut() {
            e.translate(by);
        }
    }

    /// Update every emitter and delete the ones
    /// that report they are finished.
    pub fn update_particles(&mut self, ctx: &EmitterContext, rng: &mut Ran2) {
        self.update_particles_with_part_frames(ctx, |_| ctx.part_frame, rng);
    }

    /// The same update with the owning object's current part-array lookup.
    ///
    /// The client's own emitter update selects
    /// `parent->part_array->parts[part_index]->pos` separately for every emitter. The manager's
    /// context API keeps the parent object out of this crate; this callback is that indexed lookup.
    /// [`Self::update_particles`] remains the context-only entry point for direct consumers.
    pub fn update_particles_with_part_frames(
        &mut self,
        ctx: &EmitterContext,
        mut part_frame: impl FnMut(u32) -> Option<Frame>,
        rng: &mut Ran2,
    ) {
        let mut dead = Vec::new();
        for (id, e) in &mut self.emitters {
            let mut emitter_ctx = *ctx;
            emitter_ctx.part_frame = if e.part_index == NO_PART {
                None
            } else {
                part_frame(e.part_index)
            };
            if !e.update_particles(&emitter_ctx, rng) {
                dead.push(*id);
            }
        }
        for id in dead {
            self.emitters.remove(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::ParticleType;
    use pyreal_primitives::{DataId, Vec3};

    fn info() -> Arc<ParticleEmitterInfo> {
        let mut i = ParticleEmitterInfo {
            particle_type: ParticleType::Still,
            hw_gfxobj_id: DataId(0x0100_0001),
            max_particles: 2,
            initial_particles: 1,
            lifespan: 10.0,
            ..ParticleEmitterInfo::default()
        };
        i.init_end();
        Arc::new(i)
    }

    fn ctx() -> EmitterContext {
        EmitterContext {
            parent_frame: Frame::default(),
            part_frame: None,
            emitter_origin: Vec3::ZERO,
            now: 0.0,
            should_draw: true,
        }
    }

    /// ORACLE: the recovered particle behavior section 4 and
    /// section 5.
    #[test]
    fn an_explicit_id_replaces_but_a_blocking_create_does_not() {
        let mut m = ParticleManager::new();
        let mut rng = Ran2::new(1);
        assert_eq!(
            m.create_particle_emitter(info(), 0xFFFF_FFFF, Frame::default(), 7, &ctx(), &mut rng),
            Some(7)
        );
        assert_eq!(m.len(), 1);
        // Replacing resets the emitter, so `total_emitted` goes back to the initial burst.
        assert_eq!(
            m.create_particle_emitter(info(), 0xFFFF_FFFF, Frame::default(), 7, &ctx(), &mut rng),
            Some(7)
        );
        assert_eq!(m.len(), 1);
        assert_eq!(m.get(7).expect("emitter").total_emitted, 1);
        // The blocking form declines outright.
        assert_eq!(
            m.create_blocking_particle_emitter(
                info(),
                0xFFFF_FFFF,
                Frame::default(),
                7,
                &ctx(),
                &mut rng
            ),
            None
        );
        assert_eq!(m.len(), 1);
    }

    /// A second spell landing in slot 1 while the first one's finite emitter still runs: the first
    /// moves to an id of its own, keeps emitting and is reaped only after its last particle dies.
    #[test]
    fn a_finite_emitter_plays_out_when_its_slot_is_taken() {
        let finite = |total: i32| {
            let mut i = ParticleEmitterInfo {
                particle_type: ParticleType::Still,
                hw_gfxobj_id: DataId(0x0100_0001),
                max_particles: 20,
                initial_particles: 1,
                total_particles: total,
                emitter_type: crate::data::BIRTHRATE_PER_SEC,
                birthrate: 0.1,
                lifespan: 2.0,
                ..ParticleEmitterInfo::default()
            };
            i.init_end();
            Arc::new(i)
        };
        let mut m = ParticleManager::new();
        let mut rng = Ran2::new(1);
        let mut c = ctx();
        m.create_particle_emitter(finite(10), NO_PART, Frame::default(), 1, &c, &mut rng);
        for step in 1..=3 {
            c.now = f64::from(step) * 0.11;
            m.update_particles(&c, &mut rng);
        }
        let first = m.get(1).expect("first").total_emitted;
        assert!(first > 1 && first < 10, "the first is part way: {first}");

        m.create_particle_emitter(finite(5), NO_PART, Frame::default(), 1, &c, &mut rng);
        assert_eq!(m.len(), 2, "both run");
        assert_eq!(m.get(1).expect("second").info.total_particles, 5);
        let moved = m.iter().find(|e| e.id != 1).expect("the first keeps going");
        assert!(moved.id >= AUTO_EMITTER_ID);
        assert_eq!(moved.total_emitted, first);
        let moved = moved.id;

        // The first emits its remaining particles and then lets them finish.
        let mut gone = None;
        for step in 4..=200 {
            c.now = f64::from(step) * 0.11;
            m.update_particles(&c, &mut rng);
            match m.get(moved) {
                Some(e) => assert_eq!(e.id, moved),
                None => {
                    gone = Some(c.now);
                    break;
                }
            }
            if let Some(e) = m.get(moved) {
                if e.total_emitted == 10 {
                    assert!(e.stopped);
                }
            }
        }
        let gone = gone.expect("the first is reaped once played out");
        assert!(gone > 1.0 + 2.0, "it ran its ten particles' lives: {gone}");
    }

    /// A burst of spells in one slot keeps the newest in the slot and at most
    /// [`MOST_PLAYING_OUT`] of the earlier ones playing out, the latest of them.
    #[test]
    fn a_burst_in_one_slot_keeps_only_the_latest_playing_out() {
        let mut i = *info();
        i.total_seconds = 5.0;
        i.init_end();
        let i = Arc::new(i);
        let mut m = ParticleManager::new();
        let mut rng = Ran2::new(1);
        for _ in 0..20 {
            m.create_particle_emitter(
                Arc::clone(&i),
                NO_PART,
                Frame::default(),
                1,
                &ctx(),
                &mut rng,
            );
        }
        assert_eq!(m.len(), MOST_PLAYING_OUT + 1);
        let aside: Vec<u32> = m.iter().map(|e| e.id).filter(|id| *id != 1).collect();
        let first = AUTO_EMITTER_ID + u32::try_from(19 - MOST_PLAYING_OUT).unwrap_or(0);
        assert_eq!(aside.first().copied(), Some(first), "the oldest went first");
    }

    /// An id of 0 asks the manager to allocate one, from [`AUTO_EMITTER_ID`] up, which a script's
    /// slot 1 (a spell's) never replaces.
    #[test]
    fn a_zero_id_allocates_from_the_counter() {
        let mut m = ParticleManager::new();
        let mut rng = Ran2::new(1);
        assert_eq!(
            m.create_particle_emitter(info(), 0xFFFF_FFFF, Frame::default(), 0, &ctx(), &mut rng),
            Some(AUTO_EMITTER_ID)
        );
        assert_eq!(
            m.create_particle_emitter(info(), 0xFFFF_FFFF, Frame::default(), 0, &ctx(), &mut rng),
            Some(AUTO_EMITTER_ID + 1)
        );
        m.create_particle_emitter(info(), 0xFFFF_FFFF, Frame::default(), 1, &ctx(), &mut rng);
        assert_eq!(m.len(), 3);
    }

    /// Destroy removes; stop lets the existing particles finish and the emitter is reaped on the
    /// update after its last particle dies.
    #[test]
    fn destroy_removes_and_stop_lets_the_particles_finish() {
        let mut m = ParticleManager::new();
        let mut rng = Ran2::new(1);
        m.create_particle_emitter(info(), 0xFFFF_FFFF, Frame::default(), 5, &ctx(), &mut rng);
        assert!(m.stop_particle_emitter(5));
        assert!(m.get(5).expect("emitter").stopped);
        let mut c = ctx();
        c.now = 1.0;
        m.update_particles(&c, &mut rng);
        assert_eq!(m.len(), 1, "the particle is still alive");
        c.now = 100.0;
        m.update_particles(&c, &mut rng);
        assert!(m.is_empty(), "reaped once empty");

        m.create_particle_emitter(info(), 0xFFFF_FFFF, Frame::default(), 6, &ctx(), &mut rng);
        assert!(!m.destroy_particle_emitter(0), "id 0 is not a valid target");
        assert!(m.destroy_particle_emitter(6));
        assert!(m.is_empty());
    }

    /// The indexed update keeps the object-level sentinel on the parent frame, does not move a
    /// finite particle after its birth, and retains the ordinary stop/reap lifetime.
    #[test]
    fn indexed_update_preserves_no_part_finite_birth_and_stop() {
        let mut finite = *info();
        finite.total_particles = 1;
        finite.is_parent_local = 0;
        finite.init_end();

        let born_at = Frame::new(Vec3::new(1.0, 2.0, 3.0), Default::default());
        let mut initial = ctx();
        initial.parent_frame = born_at;
        let mut m = ParticleManager::new();
        let mut rng = Ran2::new(1);
        assert_eq!(
            m.create_particle_emitter(
                Arc::new(finite),
                NO_PART,
                Frame::default(),
                9,
                &initial,
                &mut rng,
            ),
            Some(9)
        );

        let mut moved = initial;
        moved.parent_frame = Frame::new(Vec3::new(40.0, 50.0, 60.0), Default::default());
        moved.now = 1.0;
        m.update_particles_with_part_frames(
            &moved,
            |_| panic!("NO_PART must not request an indexed part frame"),
            &mut rng,
        );
        let particle = m
            .get(9)
            .expect("finite emitter remains")
            .live()
            .next()
            .expect("particle");
        assert_eq!(particle.start_frame, born_at);
        assert_eq!(
            particle.frame, born_at,
            "finite particle remains in its birth frame"
        );

        assert!(m.stop_particle_emitter(9));
        moved.now = 100.0;
        m.update_particles_with_part_frames(
            &moved,
            |_| panic!("NO_PART must not request an indexed part frame"),
            &mut rng,
        );
        assert!(
            m.is_empty(),
            "stopped emitter is reaped after its finite particle expires"
        );
    }
}
