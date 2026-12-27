//! The paths missiles and arc spells fly, which a straight line of sight does not see: an arrow
//! rises on its way to a far monster, and an arc spell rises higher, into a dungeon's ceiling that
//! the straight line passes under.
//!
//! The server (ACE, `Trajectory`) sends a missile at its weapon's speed on the low arc that lands
//! on the far end, and an arc spell at a fixed speed over the ground, as high as lands it there;
//! both fall under a gravity of 9.8. RynthAi judges its shots by the same paths.

/// Gravity on a missile or an arc spell, metres a second a second.
pub const GRAVITY: f32 = 9.8;

/// Launch speeds, metres a second, as RynthAi sets them: a bow's, a crossbow's, and an atlatl's or
/// a thrown weapon's.
pub const BOW_SPEED: f32 = 25.0;
pub const CROSSBOW_SPEED: f32 = 40.0;
pub const THROWN_SPEED: f32 = 22.0;

/// An arc spell's speed over the ground, metres a second.
pub const ARC_SPELL_SPEED: f32 = 40.0;

/// How far above the feet an arc spell leaves the caster, metres: at the head, where other
/// attacks leave from the body's middle.
pub const ARC_SPELL_FROM: f32 = 1.8;

/// How high up its target's body the server aims an arc spell, as a share of the body's height.
pub const ARC_SPELL_AIM: f32 = 5.0 / 6.0;

/// The radius an arc spell is swept at, metres.
pub const ARC_SPELL_RADIUS: f32 = 0.1;

/// Bodies nearer than this have an arc spell start at the caster's own edge, not ahead of it, metres.
pub const ARC_SPELL_CLOSE: f32 = 0.6;

/// A missile weapon's launch speed where it has none of its own, metres a second, what Use Fast
/// Missiles makes of a speed, and the fastest any object goes.
pub const NO_SPEED: f32 = 20.0;
pub const FAST_MISSILES: f32 = 1.2;
pub const TOP_SPEED: f32 = 50.0;

/// How high up its shooter's body the server has a missile leave, as a share of the body's height.
pub const MISSILE_FROM: f32 = 0.8454;

/// How high up both bodies a bolt spell leaves and is aimed, as a share of each one's height.
pub const BOLT_AT: f32 = 2.0 / 3.0;

/// The radius a missile is swept at, metres.
pub const MISSILE_RADIUS: f32 = 0.1;

/// Room a missile's path is given above itself at its middle, none at its ends, metres, until a
/// player sets it: its own size, and what its launch height and speed are not known to.
pub const CLEARANCE: f32 = 0.5;

/// A path that rises less than this above the straight line is flown as that line, metres.
pub const FLAT: f32 = 0.15;

/// How long a straight piece of a path is swept as, metres, and the fewest and most pieces.
const PIECE: f32 = 2.5;
const PIECES: (i32, i32) = (6, 24);

/// How a thing sent at a far end flies, and the `room` its path is given above itself at its
/// middle, none at its ends, metres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Flight {
    /// An arrow, a quarrel or a dart, sent at `speed` metres a second.
    Missile { speed: f32, room: f32 },
    /// An arc spell, going `speed` metres a second over the ground.
    Lob { speed: f32, room: f32 },
}

/// A flight solved from its start to its far end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Path {
    /// How far the far end is over the ground, metres.
    run: f32,
    /// The slope it leaves at, and how fast it bends: `height(x) = x * slope - bend * x * x`.
    slope: f32,
    bend: f32,
    /// Room given above it at its middle, metres.
    room: f32,
}

impl Flight {
    /// The path to a far end `run` metres off over the ground and `rise` metres higher; `None`
    /// when it is too far or too high to reach, or when there is no ground between to speak of.
    #[must_use]
    pub fn path(self, run: f32, rise: f32) -> Option<Path> {
        if !(run.is_finite() && rise.is_finite()) || run < 0.05 {
            return None;
        }
        let (slope, bend, room) = match self {
            Self::Missile { speed, room } => {
                let v2 = speed * speed;
                let under = v2 * v2 - GRAVITY * (GRAVITY * run * run + 2.0 * rise * v2);
                if under < 0.0 || v2 <= 0.0 {
                    return None;
                }
                let slope = (v2 - under.sqrt()) / (GRAVITY * run);
                (slope, GRAVITY * (1.0 + slope * slope) / (2.0 * v2), room)
            }
            Self::Lob { speed, room } => {
                if speed <= 0.0 {
                    return None;
                }
                let bend = GRAVITY / (2.0 * speed * speed);
                (rise / run + bend * run, bend, room)
            }
        };
        Some(Path {
            run,
            slope,
            bend,
            room,
        })
    }
}

impl Path {
    /// How far above its start the path is when `t` of the way over the ground, 0 to 1, with the
    /// room given it.
    #[must_use]
    pub fn height(&self, t: f32) -> f32 {
        let x = t * self.run;
        x * self.slope - self.bend * x * x + self.room * 4.0 * t * (1.0 - t)
    }

    /// The most it rises above the straight line from its start to its far end, metres, with no
    /// room given.
    #[must_use]
    pub fn sag(&self) -> f32 {
        // Above the line it is `x * (slope - rise / run) - bend * x * x`, and the line's own slope
        // is the path's less `bend * run`.
        self.bend * self.run * self.run / 4.0
    }

    /// The slope it leaves its start at.
    #[must_use]
    pub const fn leaves(&self) -> f32 {
        self.slope
    }

    /// How many straight pieces the path is swept as.
    #[must_use]
    pub fn pieces(&self) -> i32 {
        pyreal_primitives::num::floor_to_i32((self.run / PIECE).ceil()).clamp(PIECES.0, PIECES.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bows_arrow_rises_with_the_distance_and_lands_on_its_far_end() {
        let flight = Flight::Missile {
            speed: BOW_SPEED,
            room: CLEARANCE,
        };
        for (run, rise) in [(10.0, 0.0), (40.0, 0.0), (30.0, 4.0), (30.0, -6.0)] {
            let p = flight.path(run, rise).expect("in reach");
            assert!(p.height(0.0).abs() < 1e-4);
            assert!(
                (p.height(1.0) - rise).abs() < 1e-3,
                "{run} {rise}: {}",
                p.height(1.0)
            );
        }
        let sag = |run| flight.path(run, 0.0).expect("in reach").sag();
        assert!(sag(5.0) < FLAT, "{}", sag(5.0));
        // RynthAi's note: about 3.5 metres up at 40 metres.
        assert!((3.0..4.0).contains(&sag(40.0)), "{}", sag(40.0));
        assert!(flight.path(70.0, 0.0).is_none(), "past a bow's reach");
    }

    #[test]
    fn an_arc_spell_rises_a_little_over_a_metre_at_forty_metres() {
        let flight = Flight::Lob {
            speed: ARC_SPELL_SPEED,
            room: 0.0,
        };
        let p = flight.path(40.0, -0.8).expect("always in reach");
        assert!((p.height(1.0) + 0.8).abs() < 1e-3);
        assert!((p.sag() - 1.225).abs() < 0.01, "{}", p.sag());
        assert!(flight.path(14.0, 0.0).expect("near").sag() > FLAT);
        assert!(flight.path(13.0, 0.0).expect("near").sag() < FLAT);
    }

    #[test]
    fn room_lifts_a_paths_middle_and_leaves_its_ends() {
        for room in [0.0, 2.0] {
            for flight in [
                Flight::Missile {
                    speed: BOW_SPEED,
                    room,
                },
                Flight::Lob {
                    speed: ARC_SPELL_SPEED,
                    room,
                },
            ] {
                let p = flight.path(30.0, 0.0).expect("in reach");
                assert!(p.height(0.0).abs() < 1e-3 && p.height(1.0).abs() < 1e-3);
                assert!((p.height(0.5) - p.sag() - room).abs() < 0.01, "{flight:?}");
            }
        }
    }

    #[test]
    fn a_path_is_swept_in_six_to_twenty_four_pieces() {
        let pieces = |run| {
            Flight::Lob {
                speed: 40.0,
                room: 0.0,
            }
            .path(run, 0.0)
            .expect("a path")
            .pieces()
        };
        assert_eq!((pieces(3.0), pieces(30.0), pieces(500.0)), (6, 12, 24));
    }
}
