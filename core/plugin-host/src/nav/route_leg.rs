//! RynthAi's route steering (its `NavigationEngine`), for a walk of a route's leg that goes
//! straight: it runs at the point while turning toward it, stands to turn only when the point is
//! well off to the side, rounds a corner by aiming toward the next point as it nears this one,
//! and counts a point it has gone by as reached rather than turning back to it. Automation's other
//! straight walks, to a corpse or a monster, turn and run the same way but must get within reach.

use pyreal_automation::command::Steering;
use pyreal_primitives::num::math;
use pyreal_primitives::Position;

use crate::places;

/// A point to be reached closely is reached within this far, metres, or its own reach if less.
const TIGHT_REACH: f64 = 1.0;
/// And gone by within no more than this many times that.
const TIGHT_SWEEP: f64 = 1.5;
/// The turn angles of a point to be reached closely, so it comes in straight.
const TIGHT_STOP_TURN: f64 = 8.0;
const TIGHT_RESUME_TURN: f64 = 3.0;
/// Corners are not rounded up to this reach, metres; past it, this much more of them is rounded
/// for each metre of reach, up to the Lookahead setting. A small reach would be cut past else.
const ROUND_FROM: f64 = 1.0;
const ROUND_PER_METRE: f64 = 2.0;
/// An approach shorter than this gives no direction to have gone by a point in, metres.
const PASS_LEAST_LEG: f64 = 1.0;
/// How much farther off than it came is going away again, metres.
const SWEEP_SLACK: f64 = 0.3;
/// The run is asked for again this often while it runs, seconds (RynthAi's `HeartbeatMs`): a
/// cast, a stance change or the server can stop it without a word.
const RUN_AGAIN_SECS: f64 = 0.5;
/// The most one frame turns for, seconds: after a stall it does not swing round at once.
const LONGEST_FRAME: f64 = 0.1;
/// The first frame's length, taken as RynthAi's own tick.
const FIRST_FRAME: f64 = 1.0 / 30.0;
/// Indoors, a point more than this above or below the character is on another level, metres
/// (`LevelReachM`).
pub const OTHER_LEVEL: f64 = 2.5;
/// Nearer its point than this, the way it comes at it says nothing of a turn, metres.
const SLIDE_LEAST: f64 = 0.05;

/// What a frame of a leg does: whether it runs, the heading it takes, and whether the run is
/// asked for again this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drive {
    pub run: bool,
    pub heading: Option<f32>,
    pub run_again: bool,
}

/// One leg's steering.
#[derive(Debug, Clone)]
pub struct RouteLeg {
    steering: Steering,
    next: Option<Position>,
    /// Whether the corner toward `next` is rounded.
    round: bool,
    tight: bool,
    /// Not a route's leg: reached only within its reach, never by going by.
    walk: bool,
    /// Turns in place first, as after a teleport.
    turn_first: bool,
    /// Where it set out from, for the way it comes at the point.
    from: Option<(f64, f64)>,
    closest: f64,
    turning: bool,
    last: Option<f64>,
    /// When the run was last asked for.
    ran_at: Option<f64>,
}

fn xy(p: &Position) -> (f64, f64) {
    let (x, y, _) = places::global(p);
    (x, y)
}

fn apart(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
}

/// Whether the point `at` is on another level than the character at `me` (RynthAi's
/// `OtherLevel`, Tusker Cave 0x5B46 on Mattekar, 2026-12-14): arrival, passing a point and the
/// sweep-pass judged across the ground, so a point on the floor 10 m overhead counted as reached
/// by standing under it. Indoors only, and only for a point whose height was recorded (exactly 0
/// is a route file's "not recorded").
#[must_use]
#[allow(clippy::float_cmp)]
pub fn other_level(me: &Position, at: &Position) -> bool {
    at.frame.origin.z != 0.0
        && !places::outdoors(me.cell)
        && (places::global(at).2 - places::global(me).2).abs() > OTHER_LEVEL
}

impl RouteLeg {
    /// The point the route goes on to after this one.
    #[must_use]
    pub fn next(&self) -> Option<Position> {
        self.next
    }

    /// A route's leg: `next` is run on to, its corner rounded when `round`.
    #[must_use]
    pub fn new(steering: Steering, next: Option<Position>, round: bool, tight: bool) -> Self {
        Self {
            steering,
            next,
            round,
            tight,
            walk: false,
            turn_first: false,
            from: None,
            closest: f64::MAX,
            turning: false,
            last: None,
            ran_at: None,
        }
    }

    /// The steering of a straight walk that is not a route's leg.
    #[must_use]
    pub fn walk(steering: Steering) -> Self {
        Self {
            walk: true,
            ..Self::new(steering, None, false, false)
        }
    }

    /// It turns in place until it faces the point, from any angle past the one it runs again at,
    /// as RynthAi's first steer after a teleport.
    #[must_use]
    pub const fn turning_first(mut self) -> Self {
        self.turn_first = true;
        self
    }

    /// Whether it goes on running past its point to the next. RynthAi never stops between two
    /// points it walks to, a doorway point included.
    #[must_use]
    pub const fn runs_on(&self) -> bool {
        self.next.is_some()
    }

    /// Whether its point is to be reached closely (a doorway, a jump's edge).
    #[must_use]
    pub const fn tight(&self) -> bool {
        self.tight
    }

    /// The turn it stands for, degrees (`TurnEnterNow`).
    fn stop_turn(&self) -> f64 {
        let stop = f64::from(self.steering.stop_turn).max(5.0);
        if self.tight {
            stop.min(TIGHT_STOP_TURN)
        } else {
            stop
        }
    }

    /// Where the character at `here` would stand if the run were let go now, `run_on` metres on
    /// toward `point`, when the turn onto the next point is sharp enough to stand for; else `here`
    /// (RynthAi's `DistWithSlide`, Crystalline on Mattekar, 2026-12-15: it ran on 0.7 to 1.6 m past
    /// its corners, into the wall). Leaving a point is judged from there, the steering from where
    /// it is.
    #[must_use]
    pub fn slid(&self, here: (f64, f64), point: (f64, f64), run_on: f64) -> (f64, f64) {
        let d = apart(here, point);
        let Some(next) = self
            .next
            .filter(|_| !self.walk && run_on > 0.0 && d >= SLIDE_LEAST)
        else {
            return here;
        };
        let next = xy(&next);
        if apart(next, point) < 0.01 {
            return here;
        }
        let on = math::atan2(next.0 - point.0, next.1 - point.1);
        let come = math::atan2(point.0 - here.0, point.1 - here.1);
        let mut turn = (on - come).to_degrees().abs();
        if turn > 180.0 {
            turn = 360.0 - turn;
        }
        if turn <= self.stop_turn() {
            return here;
        }
        let t = (run_on / d).min(1.0);
        (
            here.0 + (point.0 - here.0) * t,
            here.1 + (point.1 - here.1) * t,
        )
    }

    fn reach(&self, range: f64) -> f64 {
        if self.tight {
            range.min(TIGHT_REACH)
        } else {
            range
        }
    }

    /// How near a point counts as come by when the walk turns away from it.
    pub(super) fn sweep(&self, range: f64) -> f64 {
        let times = f64::from(self.steering.sweep).max(1.0);
        self.reach(range)
            * if self.tight {
                times.min(TIGHT_SWEEP)
            } else {
                times
            }
    }

    /// Whether the point `at` was gone by: it is behind, and near enough to the side (RynthAi's
    /// `PassedThrough`).
    fn passed(&self, me: (f64, f64), at: (f64, f64), range: f64) -> bool {
        let Some(from) = self.from.filter(|_| !self.tight) else {
            return false;
        };
        let len = apart(from, at);
        if len < PASS_LEAST_LEG {
            return false;
        }
        let (ux, uy) = ((at.0 - from.0) / len, (at.1 - from.1) / len);
        let (ax, ay) = (me.0 - at.0, me.1 - at.1);
        ax * ux + ay * uy > 0.0 && (ax * uy - ay * ux).abs() <= self.sweep(range)
    }

    /// Whether the point `at` is reached from `me`: nearer than `range`, gone by, or come near
    /// and going away again (RynthAi's arrival, pass-through and sweep-pass checks, in its order).
    /// A route's corner is never held for a straight walk to the point after it: RynthAi gates
    /// only its own planner's walks, never a saved route. A route's point is judged from where the
    /// character would stand after `run_on` metres of slide ([`Self::slid`]), and never reached,
    /// passed or come near from another level ([`other_level`]).
    pub fn arrived(&mut self, me: &Position, at: &Position, range: f64, run_on: f64) -> bool {
        let point = xy(at);
        let here = self.slid(xy(me), point, run_on);
        let d = apart(here, point);
        let other = !self.walk && other_level(me, at);
        if d < self.reach(range) && !other {
            return true;
        }
        // The first frame on the point: where the approach starts, for the pass-through rule.
        self.from.get_or_insert(here);
        if !self.walk
            && !other
            && (self.passed(here, point, range)
                || (self.closest < self.sweep(range) && d > self.closest + SWEEP_SLACK))
        {
            return true;
        }
        if !other {
            self.closest = self.closest.min(d);
        }
        false
    }

    /// The frame's steering toward `at` (RynthAi's `SteerToWaypoint` and `DriveHeading`).
    #[allow(clippy::cast_possible_truncation)]
    pub fn drive(&mut self, me: &Position, at: &Position, range: f64, now: f64) -> Drive {
        let s = self.steering;
        let (here, mut aim) = (xy(me), xy(at));
        let d = apart(here, aim);
        let rounding = (ROUND_PER_METRE * (self.reach(range) - ROUND_FROM))
            .clamp(0.0, f64::from(s.lookahead).max(0.0));
        if let Some(next) = self.next.filter(|_| !self.tight && self.round) {
            if d < rounding {
                let next = xy(&next);
                let t = 1.0 - d / rounding;
                aim = (aim.0 + (next.0 - aim.0) * t, aim.1 + (next.1 - aim.1) * t);
            }
        }
        let want = math::atan2(aim.0 - here.0, aim.1 - here.1)
            .to_degrees()
            .rem_euclid(360.0);
        let heading = places::heading(me);
        let error = places::turn(heading, want);
        let off = error.abs();

        let dead = f64::from(s.dead_zone).max(0.5);
        let mut stop = f64::from(s.stop_turn).max(5.0);
        let mut resume = f64::from(s.resume_turn).min(stop - 1.0).max(1.0);
        if self.tight {
            stop = stop.min(TIGHT_STOP_TURN);
            resume = resume.min(TIGHT_RESUME_TURN);
        }
        // Never inside the dead zone, where it would neither turn nor run.
        let resume = resume.max(dead + 0.5);
        if self.turning {
            self.turning = off > resume;
            if !self.turning {
                self.turn_first = false;
            }
        } else if off > stop.max(resume) || (self.turn_first && off > resume) {
            self.turning = true;
        } else {
            self.turn_first = false;
        }

        let frame = self
            .last
            .map_or(FIRST_FRAME, |t| (now - t).clamp(0.0, LONGEST_FRAME));
        self.last = Some(now);
        let most = f64::from(s.turn_rate).max(10.0) * frame;
        let run = !self.turning;
        let run_again = run && self.ran_at.is_none_or(|t| now - t > RUN_AGAIN_SECS);
        if run_again {
            self.ran_at = Some(now);
        } else if !run {
            self.ran_at = None;
        }
        Drive {
            run,
            heading: (off > dead)
                .then(|| (heading + error.clamp(-most, most)).rem_euclid(360.0) as f32),
            run_again,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_primitives::{CellId, Frame, Quat, Vec3};

    #[allow(clippy::cast_possible_truncation)]
    fn at(cell: u32, x: f64, y: f64, z: f64) -> Position {
        Position::new(
            CellId(cell),
            Frame::new(Vec3::new(x as f32, y as f32, z as f32), Quat::IDENTITY),
        )
    }

    const INSIDE: u32 = 0x5B46_0114;
    const LAND: u32 = 0xA9B4_0021;

    fn leg(next: Option<Position>) -> RouteLeg {
        RouteLeg::new(Steering::default(), next, true, false)
    }

    #[test]
    fn a_point_on_another_level_is_never_reached_passed_or_swept_from_under_it() {
        // Tusker Cave on Mattekar (RynthAi, 2026-12-14): two points of the room overhead were
        // "arrived" at by standing under them.
        let above = at(INSIDE, 10.3, 10.0, 10.0);
        let mut l = leg(None);
        assert!(!l.arrived(&at(INSIDE, 10.0, 10.0, 0.0), &above, 1.5, 0.0));
        // Walked straight under and past it: neither passed through nor swept by.
        for k in 0..40 {
            let x = 5.0 + f64::from(k) * 0.25;
            assert!(
                !l.arrived(&at(INSIDE, x, 10.0, 0.0), &above, 1.5, 0.0),
                "{x}"
            );
        }
        assert!(
            (l.closest - f64::MAX).abs() < f64::EPSILON,
            "no closest approach kept from another level"
        );
        // On its own level, or with its height not recorded, or outdoors: across the ground.
        let mut l = leg(None);
        assert!(l.arrived(&at(INSIDE, 10.0, 10.0, 8.5), &above, 1.5, 0.0));
        let unrecorded = at(INSIDE, 10.3, 10.0, 0.0);
        assert!(leg(None).arrived(&at(INSIDE, 10.0, 10.0, 6.0), &unrecorded, 1.5, 0.0));
        let hill = at(LAND, 10.3, 10.0, 10.0);
        assert!(leg(None).arrived(&at(LAND, 10.0, 10.0, 0.0), &hill, 1.5, 0.0));
        // Automation's own walks (to a corpse, a monster) are as they were.
        let mut walk = RouteLeg::walk(Steering::default());
        assert!(walk.arrived(&at(INSIDE, 10.0, 10.0, 0.0), &above, 1.5, 0.0));
        assert!(other_level(&at(INSIDE, 10.0, 10.0, 0.0), &above));
        assert!(!other_level(&at(INSIDE, 10.0, 10.0, 8.0), &above));
    }

    #[test]
    fn a_point_before_a_sharp_turn_is_left_as_far_sooner_as_the_slide_runs_on() {
        // Crystalline on Mattekar (RynthAi, 2026-12-15): the character ran on past its corners.
        let point = at(INSIDE, 10.0, 0.0, 0.0);
        let me = at(INSIDE, 8.0, 0.0, 0.0);
        let right_angle = Some(at(INSIDE, 10.0, 10.0, 0.0));
        let ahead = Some(at(INSIDE, 20.0, 0.0, 0.0));
        // The slide's end: 1.2 m on toward the point, 0.8 m short of it.
        let (h, p) = (xy(&me), xy(&point));
        let l = leg(right_angle);
        let (x, y) = l.slid(h, p, 1.2);
        assert!(
            (x - (h.0 + 1.2)).abs() < 1e-6 && (y - h.1).abs() < 1e-6,
            "({x},{y})"
        );
        // Never past the point itself.
        let (x, _) = l.slid(h, p, 5.0);
        assert!((x - p.0).abs() < 1e-6);
        // Reached within a metre from 2 m off, sliding 1.2 m; not with no slide.
        assert!(leg(right_angle).arrived(&me, &point, 1.0, 1.2));
        assert!(!leg(right_angle).arrived(&me, &point, 1.0, 0.0));
        // Straight on, or the last point, it runs through as before.
        assert!(!leg(ahead).arrived(&me, &point, 1.0, 1.2));
        assert!(!leg(None).arrived(&me, &point, 1.0, 1.2));
        // A turn within the stop-turn angle (20 degrees) is run through.
        let gentle = Some(at(INSIDE, 20.0, 3.0, 0.0));
        assert_eq!(leg(gentle).slid(h, p, 1.2), h);
        // Automation's own walks never slide early.
        let walk = RouteLeg::walk(Steering::default());
        assert_eq!(walk.slid(h, p, 1.2), h);
    }
}
