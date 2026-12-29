//! Objects easing into view as they come into it, and short-lived ones fading as they go.
//!
//! Retail draws a server object the moment its create arrives and takes it away the moment its
//! delete does. Only an object the server spawns plays a Create script (0x58, a one-second fade
//! in with sparkles, in 94 of the 164 physics script tables) and only a decaying corpse a Destroy
//! (0x59). Anything else coming into range pops in, portals among them (they have no script
//! table), and a spell bolt that misses goes out at its delete with its trail.
//!
//! Here an object without a script of its own dissolves in over its [`Kind`]'s seconds in the
//! opaque pass: its instances carry [`APPEAR`] and the share left out in their sway word
//! ([`sway_word`]), and the G-buffer and the shadow casters leave out the pixels where a blotchy
//! noise over the model is under that share (`dissolved` in `gbuffer.wgsl`). A portal opens: its
//! vortex widens from its heart as it brightens ([`Show::width`]). A missile the server deletes
//! while it is still in flight (one that missed) is kept as a ghost (no collision, no pick) whose
//! emitters stop and whose particles finish their own lives while its model dissolves out over
//! [`VANISH_SECONDS`]. One that hit ends as retail ends it: a spell's impact hides it and plays its
//! Explode script, and an arrow is deleted as it touches. A spell piece whose impact has no
//! Explode script ([`has_impact`]: no ring's wave, nor a few walls' pieces) dissolves its model
//! out where it is hidden, and its leftover particles finish as a ghost at its delete. A ring's
//! dressing fades out as its wave ends ([`calming`]).
//!
//! What comes with the land at log-in or a teleport's arrival appears at once ([`Arrivals`]).

use pyreal_animation::MotionDriver;

/// The sway word's bit for an instance appearing or vanishing; the share left out is in its low
/// byte. A real sway's amount is a positive half float, so it never sets this bit, and a server
/// object's instances never sway.
pub const APPEAR: u32 = 0x8000;

/// Seconds a ghost's model takes to dissolve out.
pub const VANISH_SECONDS: f32 = 0.35;
/// The longest a ghost is kept, its particles' lives or not.
pub const GHOST_MOST: f32 = 2.0;
/// Seconds after the land loads at once (log-in, a teleport's arrival) during which what comes
/// into view appears at once.
pub const ARRIVAL_QUIET: f64 = 2.0;

/// What kind of thing comes into view, for how it comes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A portal: it opens.
    Portal,
    /// A creature, an NPC or another player.
    Creature,
    /// Anything else: an item on the ground, a door, a sign.
    Item,
}

impl Kind {
    /// The kind `driver` is, `creature` when its weenie is a creature's.
    #[must_use]
    pub fn of(driver: &MotionDriver, creature: bool) -> Self {
        if crate::gates::is_portal(driver) || crate::gates::disc_of(driver).is_some() {
            Self::Portal
        } else if creature {
            Self::Creature
        } else {
            Self::Item
        }
    }

    /// Seconds it takes to come into view.
    #[must_use]
    pub const fn seconds(self) -> f32 {
        match self {
            Self::Portal => 0.6,
            Self::Creature => 0.5,
            Self::Item => 0.35,
        }
    }
}

/// How far into its coming or going an object is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Show {
    /// Drawn whole.
    Whole,
    /// Coming into view, `age` seconds in.
    Coming { kind: Kind, age: f32 },
    /// Going, `age` seconds after its delete.
    Going { age: f32 },
}

impl Show {
    /// Starts coming into view as a `kind`.
    #[must_use]
    pub const fn coming(kind: Kind) -> Self {
        Self::Coming { kind, age: 0.0 }
    }

    /// `dt` seconds on; one that has come into view is whole.
    pub fn step(&mut self, dt: f32) {
        match self {
            Self::Whole => {}
            Self::Coming { kind, age } => {
                *age += dt.max(0.0);
                if *age >= kind.seconds() {
                    *self = Self::Whole;
                }
            }
            Self::Going { age } => *age += dt.max(0.0),
        }
    }

    /// The share of its model left out, 0 (whole) to 1 (none of it).
    #[must_use]
    pub fn left_out(&self) -> f32 {
        match *self {
            Self::Whole => 0.0,
            Self::Coming { kind, age } => 1.0 - smooth(age / kind.seconds()),
            Self::Going { age } => smooth(age / VANISH_SECONDS),
        }
    }

    /// How much its particles and lights show, 0 to 1. A ghost's particles fade by their own
    /// lives, and any still alive near the most a ghost is kept fade out before it goes.
    #[must_use]
    pub fn shown(&self) -> f32 {
        match *self {
            Self::Coming { kind, age } => smooth(age / kind.seconds()),
            Self::Whole => 1.0,
            Self::Going { age } => calming(age - (GHOST_MOST - VANISH_SECONDS)),
        }
    }

    /// How much of its lights' light shows: the square of [`Self::shown`] while it comes, so a
    /// bright light does not tint the ground before its object shows, and its model's share as
    /// a ghost goes.
    #[must_use]
    pub fn light(&self) -> f32 {
        let shown = self.shown();
        shown * shown * (1.0 - self.left_out())
    }

    /// A portal's vortex's width as it opens, a share of its own: from a fifth, quickly at first.
    #[must_use]
    pub fn width(&self) -> f32 {
        match *self {
            Self::Coming {
                kind: Kind::Portal,
                age,
            } => {
                let x = (age / Kind::Portal.seconds()).clamp(0.0, 1.0);
                let opened = 1.0 - (1.0 - x) * (1.0 - x) * (1.0 - x);
                0.2 + 0.8 * opened
            }
            _ => 1.0,
        }
    }

    /// Whether a ghost is gone: its model dissolved and `particles` false (none left), or kept
    /// as long as a ghost is.
    #[must_use]
    pub fn gone(&self, particles: bool) -> bool {
        match *self {
            Self::Going { age } => age >= GHOST_MOST || (age >= VANISH_SECONDS && !particles),
            _ => false,
        }
    }
}

/// An instance's sway word `sway` (none, or a posed body's [`crate::scene::SKINNED`]) for an
/// object with `left_out` of it left out.
#[must_use]
pub fn sway_word(sway: u32, left_out: f32) -> u32 {
    let base = sway & !(APPEAR | 0xFF);
    if left_out <= 0.0 {
        return base;
    }
    let share = pyreal_primitives::num::to_i32((left_out.min(1.0) * 255.0).ceil());
    base | APPEAR | u32::try_from(share.clamp(1, 255)).unwrap_or(255)
}

/// The sway word of a piece of a model that wakes ([`crate::waking`]): `left_out` of it left out,
/// and glowing by `glow` of its materials' own, the share short of it in the third byte.
#[must_use]
pub fn show_word(left_out: f32, glow: f32) -> u32 {
    let short = pyreal_primitives::num::to_i32((1.0 - glow.clamp(0.0, 1.0)) * 255.0);
    let short = u32::try_from(short).unwrap_or(0);
    match (sway_word(0, left_out), short) {
        (word, 0) => word,
        (word, short) => word | APPEAR | short << 16,
    }
}

/// Lamp `l` showing `by` of its light.
pub fn dim(l: &mut crate::lamps::Lamp, by: f32) {
    let by = by.clamp(0.0, 1.0);
    l.candela *= by;
    l.intensity *= by;
    l.retail = (l.retail.truncate() * by).extend(l.retail.w);
}

/// Whether `driver` is fading or growing by a script of its own (retail's Create, Hide or UnHide
/// script), which then shows it as retail does.
#[must_use]
pub fn own_fade(driver: &MotionDriver) -> bool {
    use pyreal_animation::driver::FpHookKind as K;
    driver
        .fp_hooks
        .iter()
        .any(|h| matches!(h.kind, K::Translucency | K::PartTranslucency | K::Scaling))
}

/// Lets go of a deleted object's effects: its emitters stop, and what they made finishes its life.
pub fn let_go(driver: &mut MotionDriver) {
    driver.particles.stop_all();
}

/// Explode, a spell's impact, is script type 0x5 in every era's tables.
pub const EXPLODE: u32 = 0x5;

/// Whether `driver`'s script table has an impact of its own (an Explode script), which plays as
/// its spell piece is hidden where it hits. No ring's wave has one, nor Bed of Blades', Spike
/// Strafe's or Hammering Crawler's pieces.
#[must_use]
pub fn has_impact(driver: &MotionDriver) -> bool {
    driver
        .script_table
        .and_then(|t| driver.assets.script_table(t))
        .is_some_and(|t| t.scripts.contains_key(&EXPLODE))
}

/// Whether `driver`'s parts are all hidden (no-draw), as a spell's impact hides its piece.
#[must_use]
pub fn hidden(driver: &MotionDriver) -> bool {
    let parts = &driver.part_array.parts;
    !parts.is_empty()
        && parts
            .iter()
            .all(pyreal_animation::parts::PhysicsPart::no_draw)
}

/// Whether a spell piece on `driver` has ended in an impact of its own, which then stands for
/// its going: hidden, with an Explode script.
#[must_use]
pub fn ended_in_impact(driver: &MotionDriver) -> bool {
    hidden(driver) && has_impact(driver)
}

/// How much of a spell's own dressing shows `since` seconds after its piece stopped, its band
/// ended or its object went: it fades out over [`VANISH_SECONDS`].
#[must_use]
pub fn calming(since: f32) -> f32 {
    1.0 - smooth(since / VANISH_SECONDS)
}

/// When the land last loaded at once, so that what comes with it is not eased in.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Arrivals {
    clock: f64,
    quiet_until: f64,
    /// Nothing seen yet: the first objects come with the first land.
    started: bool,
}

impl Arrivals {
    /// `dt` seconds on.
    pub fn tick(&mut self, dt: f64) {
        self.clock += dt.max(0.0);
    }

    /// The land is loading at once, or a jump is being placed: what comes into view from now
    /// until [`ARRIVAL_QUIET`] after the last such frame appears at once.
    pub fn arriving(&mut self) {
        self.started = true;
        self.quiet_until = self.clock + ARRIVAL_QUIET;
    }

    /// Whether an object first seen now comes with the land and is drawn at once.
    #[must_use]
    pub fn quiet(&self) -> bool {
        !self.started || self.clock < self.quiet_until
    }
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every kind comes into view within the 0.3 to 0.6 s asked for, portals the slowest, and
    /// is whole once its time is up.
    #[test]
    fn each_kind_comes_into_view_in_its_time() {
        for kind in [Kind::Portal, Kind::Creature, Kind::Item] {
            let t = kind.seconds();
            assert!((0.3..=0.6).contains(&t), "{kind:?} takes {t} s");
            let mut s = Show::coming(kind);
            assert!((s.left_out() - 1.0).abs() < 1e-6, "{kind:?} starts unseen");
            let mut last = s.left_out();
            let steps = 60;
            #[allow(clippy::cast_precision_loss)]
            let dt = t / steps as f32;
            for _ in 0..steps - 1 {
                s.step(dt);
                assert!(s.left_out() <= last + 1e-6, "{kind:?} never goes back");
                last = s.left_out();
            }
            assert!(matches!(s, Show::Coming { .. }), "{kind:?} still coming");
            s.step(dt * 1.01);
            assert_eq!(s, Show::Whole, "{kind:?} whole at {t} s");
            assert!(s.left_out().abs() < 1e-6 && (s.shown() - 1.0).abs() < 1e-6);
        }
        let half = Show::Coming {
            kind: Kind::Portal,
            age: Kind::Portal.seconds() * 0.25,
        };
        assert!(
            half.light() < half.shown() * 0.5,
            "lights come up after what shows"
        );
        assert!(Kind::Portal.seconds() > Kind::Creature.seconds());
        assert!(Kind::Creature.seconds() > Kind::Item.seconds());
    }

    /// A portal opens from a fifth of its width, wide before it is bright.
    #[test]
    fn a_portal_widens_as_it_opens() {
        let mut s = Show::coming(Kind::Portal);
        assert!((s.width() - 0.2).abs() < 1e-6);
        s.step(Kind::Portal.seconds() * 0.5);
        assert!(s.width() > 0.85 && s.width() < 1.0);
        assert!(s.width() > s.shown());
        assert!((Show::coming(Kind::Creature).width() - 1.0).abs() < 1e-6);
    }

    /// A ghost's model dissolves out in its time; it goes when its particles are done, or at the
    /// most a ghost is kept.
    #[test]
    fn a_ghost_dissolves_and_goes() {
        let mut s = Show::Going { age: 0.0 };
        assert!(s.left_out().abs() < 1e-6 && !s.gone(false));
        s.step(VANISH_SECONDS * 0.5);
        assert!(s.left_out() > 0.3 && s.left_out() < 0.7 && !s.gone(false));
        s.step(VANISH_SECONDS * 0.5);
        assert!((s.left_out() - 1.0).abs() < 1e-6);
        assert!(s.gone(false) && !s.gone(true));
        assert!((s.shown() - 1.0).abs() < 1e-6, "its particles show whole");
        s.step(GHOST_MOST - VANISH_SECONDS * 1.5);
        assert!(s.shown() < 1.0 && s.shown() > 0.0, "fading near its end");
        assert!(!s.gone(true));
        s.step(VANISH_SECONDS);
        assert!(
            s.gone(true) && s.shown().abs() < 1e-6,
            "gone with nothing left to pop"
        );
    }

    /// The share rides in the sway word's low byte with its bit, a posed body's bit kept.
    #[test]
    fn the_share_rides_in_the_sway_word() {
        let skinned = crate::scene::SKINNED;
        assert_eq!(sway_word(0, 0.0), 0);
        assert_eq!(sway_word(skinned, 0.0), skinned);
        assert_eq!(sway_word(0, 1.0), APPEAR | 255);
        assert_eq!(sway_word(skinned, 0.5), skinned | APPEAR | 128);
        assert_eq!(
            sway_word(0, 1e-4),
            APPEAR | 1,
            "never 0 while any is left out"
        );
        assert_eq!(sway_word(sway_word(skinned, 0.5), 0.0), skinned);
        // A real sway's half floats are positive: bit 15 is the amount's sign.
        assert_eq!(crate::scene::sway(1.0, 6.0) & APPEAR, 0);
    }

    /// What comes with the first land, or within the quiet after a load or a jump, appears at
    /// once; what comes later is eased in, and a jump quiets it again.
    #[test]
    fn what_comes_with_the_land_is_drawn_at_once() {
        let mut a = Arrivals::default();
        assert!(a.quiet(), "before any land");
        a.arriving();
        for _ in 0..10 {
            a.tick(0.1);
            assert!(a.quiet(), "within the quiet after log-in");
        }
        a.tick(ARRIVAL_QUIET);
        assert!(!a.quiet(), "a create while playing eases in");
        a.arriving();
        assert!(a.quiet(), "a teleport's arrival");
        // Portal space holds the quiet as long as it lasts.
        for _ in 0..50 {
            a.tick(0.1);
            a.arriving();
        }
        a.tick(ARRIVAL_QUIET - 0.1);
        assert!(a.quiet());
        a.tick(0.2);
        assert!(!a.quiet());
    }
}
