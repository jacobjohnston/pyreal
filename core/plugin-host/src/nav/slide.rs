//! How far the character runs on after the run is let go, as RynthAi's navigation measures it
//! (`NavigationEngine.Slide.cs`, 2026-12-15, Crystalline 0x00C7 on Mattekar).
//!
//! A stop doesn't take hold at once: the character ran on 0.7 to 1.6 m past the point it turned at,
//! into the wall beside the corner, and from there at the next point along that wall. How long it
//! runs on is measured at every stop, so each client and run speed gets its own; a client that
//! stops at once measures next to nothing, and nothing changes there. A route's point with a sharp
//! turn after it is then left that much sooner, so that the slide ends on it
//! ([`super::route_leg::RouteLeg::arrived`]).

/// No movement this long, seconds: it stands (`SlideStillMs`).
const STILL_SECS: f64 = 0.08;
/// A measured slide shorter than this changes nothing, seconds; none is longer than the most
/// (`SlideMinSec`, `SlideMaxSec`).
pub const LEAST_SECS: f64 = 0.04;
pub const MOST_SECS: f64 = 0.4;
/// A move farther than this between two frames is no run: a teleport, metres (RynthAi's 5 yards).
const JUMP: f64 = 4.5;
/// A move shorter than this is standing, metres.
const MOVED: f64 = 0.01;
/// A run's speed is taken only over moves this close together, seconds.
const RUN_FRAME: f64 = 0.25;
/// Slower than this, metres a second, it wasn't running: no slide is measured (RynthAi's 1 yd/s).
const LEAST_RUN: f64 = 0.9;
/// How much of each new measure the running averages take.
const EASE: f64 = 0.3;
/// After a point is reached, the straight walk to the next is first looked at once the slide
/// would have ended, this many times its length on (`_straightLookAt`).
const LOOK_AFTER: f64 = 1.25;

/// The slide's measure, across walks.
#[derive(Debug, Clone, Default)]
pub struct Slide {
    /// How long it runs on after a stop, seconds, averaged.
    secs: f64,
    /// How fast it runs, metres a second, averaged.
    speed: f64,
    /// Whether the run was on at the last frame, and since when.
    running: bool,
    run_since: f64,
    /// Where it was at the last frame it moved, and when.
    last: Option<(f64, f64)>,
    moved_at: f64,
    /// A stop being measured: where the run was let go, how fast it ran, and when.
    stop: Option<((f64, f64), f64, f64)>,
}

fn apart(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
}

impl Slide {
    /// A frame with the character at `at` (metres across the ground) and the run on when
    /// `running`: the run's speed while it runs, and the slide once it stands after a stop
    /// (`NoteSlide`, `SlideStopped`).
    pub fn note(&mut self, at: (f64, f64), running: bool, now: f64) {
        if running && !self.running {
            self.run_since = now;
        }
        if !running && self.running && self.speed >= LEAST_RUN {
            if let Some(last) = self.last {
                self.stop = Some((last, self.speed, now));
            }
        }
        self.running = running;
        let step = self.last.map_or(f64::MAX, |l| apart(l, at));
        let since = now - self.moved_at;
        if step > JUMP {
            self.last = Some(at);
            self.moved_at = now;
            self.stop = None;
            self.speed = 0.0;
            return;
        }
        if step >= MOVED {
            if running && since > 0.0 && since < RUN_FRAME {
                self.speed += (step / since - self.speed) * EASE;
            }
            self.last = Some(at);
            self.moved_at = now;
            return;
        }
        let Some((from, speed, when)) = self.stop else {
            return;
        };
        if since < STILL_SECS || now - when < STILL_SECS {
            return;
        }
        let secs = (apart(from, at) / speed).clamp(0.0, MOST_SECS);
        // The first measure is taken whole.
        let ease = if self.secs == 0.0 { 1.0 } else { EASE };
        self.secs += (secs - self.secs) * ease;
        self.stop = None;
    }

    /// How long it runs on after a stop, seconds.
    #[cfg(test)]
    #[must_use]
    pub const fn secs(&self) -> f64 {
        self.secs
    }

    /// How fast it runs, metres a second, averaged.
    #[must_use]
    pub const fn speed(&self) -> f64 {
        self.speed
    }

    /// How far on it would run if the run were let go now, metres: none standing, or with no
    /// slide worth the name measured; and just set off, no longer than it has run.
    #[must_use]
    pub fn run_on(&self, now: f64) -> f64 {
        if !self.running || self.secs < LEAST_SECS {
            return 0.0;
        }
        self.secs.min((now - self.run_since).max(0.0)) * self.speed
    }

    /// How long after a point is reached the straight walk to the next is first looked at,
    /// seconds: from where the slide ends.
    #[must_use]
    pub fn look_after(&self) -> f64 {
        self.secs * LOOK_AFTER
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs east at 5 m/s from x = 0 for `secs`, a frame each 1/30 s, then lets go and slides
    /// `slide` metres over `slide_secs`, then stands.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn run_and_stop(s: &mut Slide, t0: f64, secs: f64, slide: f64, slide_secs: f64) -> f64 {
        let dt = 1.0 / 30.0;
        let mut t = t0;
        let mut x = 0.0;
        while t < t0 + secs {
            s.note((x, 0.0), true, t);
            t += dt;
            x += 5.0 * dt;
        }
        // Let go where it was last seen running.
        let from = x - 5.0 * dt;
        let frames = (slide_secs / dt).ceil();
        for k in 1..=frames as u32 {
            s.note((from + slide * f64::from(k) / frames, 0.0), false, t);
            t += dt;
        }
        for _ in 0..10 {
            s.note((from + slide, 0.0), false, t);
            t += dt;
        }
        t
    }

    #[test]
    fn the_slide_is_how_long_it_runs_on_at_its_speed_and_eases_toward_each_new_stop() {
        let mut s = Slide::default();
        let t = run_and_stop(&mut s, 0.0, 2.0, 1.0, 0.2);
        // 1 m at 5 m/s: 0.2 s, the first measure taken whole.
        assert!((s.secs() - 0.2).abs() < 0.03, "{}", s.secs());
        assert!((s.look_after() - 0.25).abs() < 0.04);
        // A shorter stop moves it a third of the way.
        let before = s.secs();
        run_and_stop(&mut s, t, 2.0, 0.25, 0.1);
        assert!(s.secs() < before && s.secs() > 0.1, "{}", s.secs());
        // Never more than the most, however far it slid.
        let mut far = Slide::default();
        run_and_stop(&mut far, 0.0, 2.0, 4.0, 0.5);
        assert!(far.secs() <= MOST_SECS + 1e-9, "{}", far.secs());
    }

    #[test]
    fn it_runs_on_only_while_running_and_no_farther_than_it_has_run() {
        let mut s = Slide::default();
        let t = run_and_stop(&mut s, 0.0, 2.0, 1.0, 0.2);
        assert_eq!(s.run_on(t), 0.0, "standing");
        // Set off again: 0.1 s in, no more than 0.1 s of slide.
        s.note((10.0, 0.0), true, t);
        s.note((10.0 + 5.0 / 30.0, 0.0), true, t + 1.0 / 30.0);
        s.note((10.0 + 10.0 / 30.0, 0.0), true, t + 2.0 / 30.0);
        s.note((10.0 + 15.0 / 30.0, 0.0), true, t + 0.1);
        let early = s.run_on(t + 0.1);
        assert!(early > 0.0 && early <= 0.1 * 5.0 + 1e-6, "{early}");
        // Well under way: the whole slide at its speed, about a metre.
        assert!(
            (s.run_on(t + 2.0) - 1.0).abs() < 0.2,
            "{}",
            s.run_on(t + 2.0)
        );
        // A client that stops at once measures nothing worth the name.
        let mut sharp = Slide::default();
        let t = run_and_stop(&mut sharp, 0.0, 2.0, 0.0, 0.0);
        sharp.note((0.0, 0.0), true, t);
        assert_eq!(sharp.run_on(t + 1.0), 0.0);
    }
}
