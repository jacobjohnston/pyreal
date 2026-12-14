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
    /// only its own planner's walks, never a saved route.
    pub fn arrived(&mut self, me: &Position, at: &Position, range: f64) -> bool {
        let (here, point) = (xy(me), xy(at));
        let d = apart(here, point);
        if d < self.reach(range) {
            return true;
        }
        // The first frame on the point: where the approach starts, for the pass-through rule.
        self.from.get_or_insert(here);
        if !self.walk
            && (self.passed(here, point, range)
                || (self.closest < self.sweep(range) && d > self.closest + SWEEP_SLACK))
        {
            return true;
        }
        self.closest = self.closest.min(d);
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
