//! RynthAi's route steering (its `NavigationEngine`), for a walk of a route's leg that goes
//! straight: it runs at the point while turning toward it, stands to turn only when the point is
//! well off to the side, rounds a corner by aiming toward the next point as it nears this one,
//! and counts a point it has gone by as reached rather than turning back to it.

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
/// With no walk to the next point from where it would turn, it goes on to this near the point,
/// metres, for at most this long, seconds.
const HELD_REACH: f64 = 0.5;
const HELD_SECS: f64 = 4.0;
/// The most one frame turns for, seconds: after a stall it does not swing round at once.
const LONGEST_FRAME: f64 = 0.1;
/// The first frame's length, taken as RynthAi's own tick.
const FIRST_FRAME: f64 = 1.0 / 30.0;

/// What a frame of a leg does: whether it runs, and the heading it takes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drive {
    pub run: bool,
    pub heading: Option<f32>,
}

/// One leg's steering.
#[derive(Debug, Clone)]
pub struct RouteLeg {
    steering: Steering,
    next: Option<Position>,
    tight: bool,
    /// Where it set out from, for the way it comes at the point.
    from: Option<(f64, f64)>,
    closest: f64,
    turning: bool,
    last: Option<f64>,
    held_since: Option<f64>,
    held: bool,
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

    #[must_use]
    pub fn new(steering: Steering, next: Option<Position>, tight: bool) -> Self {
        Self {
            steering,
            next,
            tight,
            from: None,
            closest: f64::MAX,
            turning: false,
            last: None,
            held_since: None,
            held: false,
        }
    }

    /// Whether it goes on running past its point to the next.
    #[must_use]
    pub const fn runs_on(&self) -> bool {
        self.next.is_some() && !self.tight
    }

    fn reach(&self, range: f64) -> f64 {
        if self.tight {
            range.min(TIGHT_REACH)
        } else {
            range
        }
    }

    fn sweep(&self, range: f64) -> f64 {
        let times = f64::from(self.steering.sweep).max(1.0);
        self.reach(range)
            * if self.tight {
                times.min(TIGHT_SWEEP)
            } else {
                times
            }
    }

    /// Whether the point `at` was gone by: it is behind, and near enough to the side.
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

    /// Whether the point `at` is reached from `me`: within `range` of it, gone by, or come near
    /// and going away again. `walks` answers whether a straight walk goes from `me` to a place:
    /// where it would turn for a next point there is no walk to, it goes on to this one first.
    pub fn arrived(
        &mut self,
        me: &Position,
        at: &Position,
        range: f64,
        now: f64,
        walks: impl Fn(&Position) -> bool,
    ) -> bool {
        let (here, point) = (xy(me), xy(at));
        let d = apart(here, point);
        let leaving = d <= self.reach(range)
            || self.passed(here, point, range)
            || (self.closest < self.sweep(range) && d > self.closest + SWEEP_SLACK);
        self.from.get_or_insert(here);
        self.held = false;
        if leaving {
            let corner = self.next.filter(|_| !self.tight && d > HELD_REACH);
            if corner.is_some_and(|next| !walks(&next) && walks(at)) {
                let since = *self.held_since.get_or_insert(now);
                self.held = now - since <= HELD_SECS;
            }
            if !self.held {
                return true;
            }
        }
        self.closest = self.closest.min(d);
        false
    }

    /// The frame's steering toward `at`.
    #[allow(clippy::cast_possible_truncation)]
    pub fn drive(&mut self, me: &Position, at: &Position, range: f64, now: f64) -> Drive {
        let s = self.steering;
        let (here, mut aim) = (xy(me), xy(at));
        let d = apart(here, aim);
        let rounding = (ROUND_PER_METRE * (self.reach(range) - ROUND_FROM))
            .clamp(0.0, f64::from(s.lookahead).max(0.0));
        if let Some(next) = self.next.filter(|_| !self.tight && !self.held) {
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
        } else {
            self.turning = off > stop.max(resume);
        }

        let frame = self
            .last
            .map_or(FIRST_FRAME, |t| (now - t).clamp(0.0, LONGEST_FRAME));
        self.last = Some(now);
        let most = f64::from(s.turn_rate).max(10.0) * frame;
        Drive {
            run: !self.turning,
            heading: (off > dead)
                .then(|| (heading + error.clamp(-most, most)).rem_euclid(360.0) as f32),
        }
    }
}
