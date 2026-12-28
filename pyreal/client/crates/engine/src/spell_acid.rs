//! An Acid Stream's acid. With the enhanced looks, on every Effects Method but Original
//! ([`crate::particles::Particles::acid_bolts`]), retail's glob gives way to one body of glowing
//! green liquid at the bolt's front ([`head`], kind [`KIND`] of
//! [`crate::particles::Look::Blob`]): balls run together that bend what is behind them, mirror the
//! sky and drip as blood does. In place of the bubbles it streams it sheds puffs of acid cloud
//! along its path, far fewer than the bubbles ([`Wakes`], [`puff`]): on Volumetric the nearest
//! bolts' marched as an acid elemental's cloud is ([`crate::puffs::ACID`], [`marched`]), the rest
//! and on Enhanced all of them a soft card each ([`crate::puffs::WAKE`], [`thinned`] in a crowd).
//! The splash it bursts in is balls of the liquid.

use glam::Vec3;
use pyreal_animation::data::{ParticleEmitterInfo, BIRTHRATE_PER_METER};
use pyreal_animation::MotionDriver;

/// Retail's acid bubble, which an Acid Stream streams, and the splash its impact bursts with.
pub const ACID: [u32; 2] = [0x0100_1614, 0x0100_1132];
/// The liquid kind `blobs.wgsl` draws acid as: after water (0) and blood (1).
pub const KIND: u8 = 2;
/// Retail's glob, the model an Acid Stream flies as: its nose toward +y.
pub const GLOB: u32 = 0x0100_1131;

/// Whether `e` drawing picture `id` is an acid spell's liquid: retail's acid bubble or splash on
/// a stream emitted by the metre or a burst.
#[must_use]
pub fn liquid(id: u32, e: &ParticleEmitterInfo) -> bool {
    ACID.contains(&id) && (stream(id, e) || crate::spell_fire::burst(e))
}

/// Whether `e` drawing picture `id` is an acid spell's stream: retail's acid bubble by the metre.
#[must_use]
pub fn stream(id: u32, e: &ParticleEmitterInfo) -> bool {
    ACID.contains(&id) && e.emitter_type & BIRTHRATE_PER_METER != 0
}

/// Whether `driver` flies as retail's glob.
#[must_use]
pub fn is_glob(driver: &MotionDriver) -> bool {
    driver
        .part_array
        .parts
        .first()
        .is_some_and(|p| p.gfxobj_id.0 == GLOB)
}

/// The head: how many balls it is, its nose's radius, how much smaller each ball is than the one
/// before it and how far back it stands, over that one's radius. Its taper comes to a point 0.77
/// back, as retail's glob does, 0.15 thick at its nose; all over the glob's scale.
pub const HEAD: usize = 14;
const NOSE: f32 = 0.17;
const TAPER: f32 = 0.88;
const BACK: f32 = 0.77;
/// How far its tail sways, over the scale, and how fast.
const SWAY: f32 = 0.03;
const SWAY_RATE: f32 = 9.0;

/// The head of a glob grown to `scale` at `seconds`: each ball's place in the glob's own frame
/// and its radius, nose first, its tail swaying a little behind its nose.
#[must_use]
pub fn head(scale: f32, seed: u32, seconds: f64) -> [(Vec3, f32); HEAD] {
    use pyreal_primitives::num::math::{cosf, sinf};
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)] // a sway's phase
    let t = (seconds % 3600.0) as f32 * SWAY_RATE + (seed % 997) as f32;
    let (mut back, mut radius, mut k) = (0.0f32, NOSE, 0.0f32);
    [(); HEAD].map(|()| {
        // The nose holds still: the sway grows down the tail.
        let out = SWAY * back / BACK;
        let at = Vec3::new(
            sinf(t + k * 0.9) * out,
            -back,
            cosf(t * 0.8 + k * 1.1) * out,
        );
        let ball = (at * scale, radius * scale);
        back += radius * BACK * (1.0 - TAPER) / NOSE;
        radius *= TAPER;
        k += 1.0;
        ball
    })
}

/// A wake's puffs are the bolt's own, not retail's bubbles one for one (60 to 88 a bolt): it sheds
/// one every [`SPACING`] metres from a point [`BEHIND`] its nose, each living [`LIFE`] seconds.
/// The highest spells' reach [`REACH`] metres once swelled, lower ones' less ([`reach`]).
pub const SPACING: f32 = 0.55;
const BEHIND: f32 = 0.45;
pub const LIFE: f32 = 0.9;
const REACH: f32 = 0.72;
/// The stream's scale of the highest spells' bubbles, which [`REACH`] is for.
const HIGHEST: f32 = 3.0;
/// How small a puff is born (a share of its reach) and how long it takes to swell (a share of its
/// life), how much of its reach it has lost by its end, its strength (an acid cloud's is whole at
/// one half), how far off its bolt's path it is shed and how fast it drifts, metres a second.
const PUFF_BORN_SMALL: f32 = 0.5;
const PUFF_SWELL: f32 = 0.08;
const PUFF_TAPER: f32 = 0.5;
const PUFF_STRENGTH: f32 = 0.5;
const PUFF_ASIDE: f32 = 0.12;
const PUFF_DRIFT: f32 = 0.25;
/// Where in a cloud ball's eased birth (`puffs.wgsl`'s `PUFF_BIRTH`, a share of its life) a puff
/// starts: half come in, so the cloud begins at the head and is whole a little way behind it.
const PUFF_BORN: f32 = 0.06;
/// How much of the sinking `puffs.wgsl` gives an acid ball over its life (its `ACID_SINK`) a puff
/// is given back: its life is short, and its wake droops a little, not a metre.
const SINK: f32 = 0.9;
const SINK_BACK: f32 = 0.6;
/// The most puffs alive at once, every bolt's together; how long a bolt not seen is forgotten
/// after, seconds; and the longest wait between two sights of it, and the fastest it flies
/// (metres a second), that are still one flight (a new bolt may take a gone one's number).
pub const MOST: usize = 4000;
const FORGOTTEN: f64 = 1.0;
const GAP: f64 = 0.25;
const FASTEST: f32 = 60.0;

/// The reach of a wake's puffs for a stream whose bubbles are born at `scale`: wider the higher
/// the spell, as retail's bubbles are.
#[must_use]
pub fn reach(scale: f32) -> f32 {
    REACH * (scale / HIGHEST).clamp(0.2, 1.0).sqrt()
}

/// What a puff of `reach` is at `age` (0 to 1 of its life): its reach, its strength, the age it
/// is drawn at and how far it is lifted. It swells out of the head, then thins and narrows to
/// nothing, as retail's bubbles shrink.
#[must_use]
pub fn puff(reach: f32, age: f32) -> (f32, f32, f32, f32) {
    let age = age.clamp(0.0, 1.0);
    let left = 1.0 - age;
    let swell = (age / PUFF_SWELL).min(1.0);
    let swelled = PUFF_BORN_SMALL + (1.0 - PUFF_BORN_SMALL) * swell * swell * (3.0 - 2.0 * swell);
    let drawn = PUFF_BORN + (1.0 - PUFF_BORN) * age;
    (
        reach * swelled * (1.0 - PUFF_TAPER * age),
        PUFF_STRENGTH * left * left.sqrt().sqrt(),
        drawn,
        SINK_BACK * SINK * drawn * (0.4 + 0.6 * drawn),
    )
}

/// A puff of a wake, render space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Puff {
    pub at: Vec3,
    pub drift: Vec3,
    pub born: f64,
    pub reach: f32,
    pub seed: u32,
    pub cell: u32,
    /// The bolt that shed it, and how far off it is drawn.
    pub bolt: u32,
    pub seen: f32,
}

impl Puff {
    /// How far through its life it is at `now`, 0 to 1.
    #[must_use]
    pub fn age(&self, now: f64) -> f32 {
        #[allow(clippy::cast_possible_truncation)] // a puff's seconds
        let age = ((now - self.born) as f32 / LIFE).clamp(0.0, 1.0);
        age
    }

    /// Where it is at `now`: drifted from where it was shed.
    #[must_use]
    pub fn place(&self, now: f64) -> Vec3 {
        #[allow(clippy::cast_possible_truncation)] // a puff's seconds
        let seconds = (now - self.born) as f32;
        self.at + self.drift * seconds
    }
}

/// 0 to 1 from `seed` and a salt.
fn roll(seed: u32, salt: u32) -> f32 {
    crate::particles::unit(seed ^ salt.wrapping_mul(0x9E37_79B9))
}

/// The acid bolts' wakes: the puffs they have shed, and where each bolt last shed one and last
/// was, and when.
#[derive(Debug, Default)]
pub struct Wakes {
    pub puffs: Vec<Puff>,
    // ORDER-OK: looked up by bolt, never iterated for what is drawn.
    bolts: std::collections::HashMap<u32, (Vec3, Vec3, f64)>,
}

impl Wakes {
    /// Bolt `bolt` seen at `at` at `now`: sheds the puffs its flight since it last shed one is
    /// owed, each of `reach` and drawn out to `seen` metres. Once a frame a bolt.
    pub fn shed(&mut self, bolt: u32, at: Vec3, now: f64, cell: u32, reach: f32, seen: f32) {
        let Some(&(shed, was, then)) = self.bolts.get(&bolt) else {
            self.bolts.insert(bolt, (at, at, now));
            return;
        };
        if then >= now {
            return;
        }
        let flown = at - was;
        #[allow(clippy::cast_possible_truncation)] // a frame's seconds
        let dt = (now - then) as f32;
        if now - then > GAP || flown.length() > FASTEST * dt {
            self.bolts.insert(bolt, (at, at, now));
            return;
        }
        // From a little behind its nose, so its head stands clear of its cloud.
        let tail = at - flown.normalize_or_zero() * BEHIND;
        let owed = tail - shed;
        let along = owed.normalize_or_zero();
        // Only on behind it: the tail starts behind where the bolt was first seen.
        let steps = if owed.dot(flown) > 0.0 {
            (owed.length() / SPACING).floor()
        } else {
            0.0
        };
        let mut last = shed;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a few
        for k in 1..=steps as u32 {
            if self.puffs.len() >= MOST {
                break;
            }
            #[allow(clippy::cast_precision_loss)] // a few
            let place = shed + along * SPACING * k as f32;
            last = place;
            let seed = (bolt ^ place.x.to_bits()).wrapping_mul(0x85EB_CA6B) ^ place.y.to_bits();
            let aside = Vec3::new(roll(seed, 1), roll(seed, 2), roll(seed, 3)) * 2.0 - Vec3::ONE;
            let drift = Vec3::new(roll(seed, 4), roll(seed, 5), roll(seed, 6)) * 2.0 - Vec3::ONE;
            self.puffs.push(Puff {
                at: place + aside * PUFF_ASIDE,
                drift: drift * PUFF_DRIFT,
                born: now,
                reach,
                seed,
                cell,
                bolt,
                seen,
            });
        }
        self.bolts.insert(bolt, (last, at, now));
    }

    /// Lets go of the puffs that have lived their lives at `now`, and of the bolts not seen lately.
    pub fn step(&mut self, now: f64) {
        self.puffs
            .retain(|p| now >= p.born && now - p.born < f64::from(LIFE));
        self.bolts.retain(|_, b| (now - b.2).abs() <= FORGOTTEN);
    }
}

/// The most bolts whose wakes are marched at once, and how much of the screen their volumes'
/// cards may cover between them, each volume's counted whole (a bolt 8 m off is a fifth, one
/// leaving its caster nine tenths): 100 in the air march no more than a few do, and one flying
/// past the eye does not fill the view with a march.
pub const MARCHED: usize = 4;
pub const MARCHED_SHARE: f32 = 1.0;
/// The most puffs drawn as cards at once: past it one in two, three or four is kept
/// ([`thinned`]).
pub const CARDS: usize = 4000;
/// A wake's volumes: its puffs born within this many seconds are one, so each volume's card is
/// no longer than a short run of its flight; and the group marks of a bolt's wake, its volume's
/// number in the low bits ([`group`]).
pub const VOLUME_SECONDS: f64 = 0.3;
pub const GROUP: u32 = 0x2000_0000;
const VOLUMES: u32 = 16;

/// The volume group of bolt `body`'s puff born at `born` seconds.
#[must_use]
pub fn group(body: u32, born: f64) -> u32 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a slot of time
    let slot = (born / VOLUME_SECONDS)
        .floor()
        .rem_euclid(f64::from(VOLUMES)) as u32;
    // Its number's bits spread: bodies' own differ in few of them.
    GROUP | (body.wrapping_mul(0x9E37_79B9) >> 8) << 4 | slot
}

/// The bolt a wake's volume `group` belongs to, whatever its volume.
#[must_use]
pub fn bolt(group: u32) -> u32 {
    group & !(VOLUMES - 1)
}

/// Which of the bolts (each its nearest puff's distance and its volumes' share of the screen) keep
/// a marched wake: the nearest that fit [`MARCHED_SHARE`] between them, [`MARCHED`] at most, the
/// earlier of two as near.
#[must_use]
pub fn marched(bolts: &[(f32, f32)]) -> Vec<bool> {
    let mut order: Vec<usize> = (0..bolts.len()).collect();
    order.sort_by(|&a, &b| bolts[a].0.total_cmp(&bolts[b].0).then(a.cmp(&b)));
    let mut out = vec![false; bolts.len()];
    let (mut kept, mut spent) = (0, 0.0);
    for k in order {
        if kept < MARCHED && spent + bolts[k].1 <= MARCHED_SHARE {
            kept += 1;
            spent += bolts[k].1;
            out[k] = true;
        }
    }
    out
}

/// How `cards` puffs drawn as cards are thinned to [`CARDS`]: one in this many is kept, each this
/// much wider, so a crowd's cloud is as full with fewer of them.
#[must_use]
pub fn thinned(cards: usize) -> (u32, f32) {
    let keep = u32::try_from(cards.div_ceil(CARDS))
        .unwrap_or(4)
        .clamp(1, 4);
    #[allow(clippy::cast_precision_loss)] // 1 to 4
    let wider = pyreal_primitives::num::math::powf(keep as f32, 1.0 / 3.0);
    (keep, wider)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_acid_spells_stream_or_splash_is_liquid() {
        let by_metre = ParticleEmitterInfo {
            emitter_type: BIRTHRATE_PER_METER,
            ..ParticleEmitterInfo::default()
        };
        let splash = ParticleEmitterInfo {
            emitter_type: 1,
            total_particles: 30,
            ..ParticleEmitterInfo::default()
        };
        let endless = ParticleEmitterInfo {
            emitter_type: 1,
            ..ParticleEmitterInfo::default()
        };
        assert!(liquid(ACID[0], &by_metre) && liquid(ACID[1], &splash));
        assert!(stream(ACID[0], &by_metre) && !stream(ACID[1], &splash));
        assert!(
            !liquid(ACID[0], &endless),
            "a creature's endless bubbles stay pictures"
        );
        assert!(
            !liquid(0x0100_1BBE, &by_metre),
            "another picture is not acid"
        );
    }

    #[test]
    fn the_head_is_one_body_tapering_back_from_its_nose() {
        let balls = head(0.5, 7, 12.3);
        assert_eq!(
            balls[0].0,
            Vec3::ZERO,
            "the nose stands where the glob does"
        );
        for pair in balls.windows(2) {
            let ((a, ra), (b, rb)) = (pair[0], pair[1]);
            assert!(rb < ra, "each ball is smaller than the one before it");
            assert!(b.y < a.y, "and stands farther back");
            assert!(a.distance(b) < ra + rb, "and they run together");
        }
        // No longer or thicker than retail's glob at this scale, give or take a little.
        let (tail, tip) = balls[HEAD - 1];
        assert!(-tail.y + tip < 0.77 * 0.5 && balls[0].1 < 0.2 * 0.5);
    }

    #[test]
    fn a_puff_swells_then_narrows_and_thins_to_nothing() {
        let (r0, s0, a0, l0) = puff(0.6, 0.0);
        let (r1, s1, _, _) = puff(0.6, PUFF_SWELL);
        let (r2, s2, a2, l2) = puff(0.6, 1.0);
        assert!(
            r0 < r1 && r1 > 0.5 && r2 < r1 * 0.6,
            "born small, swelled, then narrowing"
        );
        assert!(
            s0 > s1 && s1 > 0.25 && s2 == 0.0,
            "thinning, gone by its end"
        );
        assert!(a0 > 0.0 && a0 < 0.12 && (a2 - 1.0).abs() < 1e-6);
        assert!(
            l0 < 0.03 && l2 > 0.4 && l2 < SINK,
            "given back most of its sinking"
        );
        assert!(reach(1.0) < reach(1.5) && (reach(3.0) - REACH).abs() < 1e-6);
    }

    #[test]
    fn a_bolt_sheds_a_puff_every_so_far_behind_it_and_far_fewer_than_bubbles() {
        let mut wakes = Wakes::default();
        // 14 m/s for a second and a half at 60 frames a second.
        for frame in 0..=90u32 {
            let t = f64::from(frame) / 60.0;
            #[allow(clippy::cast_possible_truncation)]
            let at = Vec3::new(14.0 * t as f32, 0.0, 1.5);
            wakes.shed(7, at, t, 0, REACH, 100.0);
            wakes.shed(7, at, t, 0, REACH, 100.0);
            wakes.step(t);
        }
        let alive = wakes.puffs.len();
        assert!(
            (18..=25).contains(&alive),
            "{alive} alive of a wake a second long"
        );
        let head = 14.0 * 1.5;
        assert!(wakes
            .puffs
            .iter()
            .all(|p| p.at.x < head - BEHIND + PUFF_ASIDE + 1e-3));
        let nearest = wakes
            .puffs
            .iter()
            .map(|p| head - p.at.x)
            .fold(f32::MAX, f32::min);
        assert!(nearest < BEHIND + SPACING + PUFF_ASIDE);
        // Its puffs live on after it lands, then go; so does its place.
        wakes.step(1.5 + f64::from(LIFE) + 0.01);
        assert!(wakes.puffs.is_empty());
        wakes.step(4.0);
        wakes.shed(7, Vec3::new(50.0, 0.0, 1.5), 4.0, 0, REACH, 100.0);
        assert!(
            wakes.puffs.is_empty(),
            "seen anew, it owes nothing for where it was"
        );
    }

    #[test]
    fn a_wakes_volumes_keep_their_puffs_and_their_bolt() {
        let a = group(5, 10.01);
        assert_eq!(a, group(5, 10.19), "born in one slot of time, one volume");
        assert_ne!(a, group(5, 10.21));
        assert_eq!(bolt(a), bolt(group(5, 11.7)));
        assert_ne!(bolt(a), bolt(group(6, 10.01)));
        assert_ne!(a & GROUP, 0);
    }

    #[test]
    fn only_the_nearest_bolts_wakes_are_marched() {
        let mut near: Vec<(f32, f32)> = (0..20u8).map(|k| (40.0 - f32::from(k), 0.05)).collect();
        near[3].0 = 1.0;
        let kept = marched(&near);
        assert_eq!(kept.iter().filter(|k| **k).count(), MARCHED);
        assert!(kept[3] && kept[19] && !kept[0]);
        assert!(marched(&[(9.0, 0.2), (2.0, 0.6)]).iter().all(|k| *k));
        // One that fills the view is cards, and those behind it are still marched.
        assert_eq!(
            marched(&[(1.0, 1.8), (5.0, 0.4), (6.0, 0.7)]),
            [false, true, false]
        );
    }

    #[test]
    fn a_crowds_cards_are_thinned_and_widened() {
        assert_eq!(thinned(CARDS), (1, 1.0));
        let (keep, wider) = thinned(CARDS * 2 + 1);
        assert_eq!(keep, 3);
        assert!(wider > 1.4 && wider < 1.5);
        assert_eq!(thinned(CARDS * 50).0, 4);
    }
}
