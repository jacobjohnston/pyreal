//! RynthAi's stuck-cast breaker (`ActionPacer.StepBreaker`) and its way out of a Magic stance the
//! server answers only "too busy" in (`TickMagicBusyRecovery`).
//!
//! A server can hold a cast open for ever, waiting for the character to face its target, and
//! answers everything after it "too busy". A cast unanswered past its normal time is turned to
//! its target, then broken by a jump, then by a change to peace.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::activity::TOO_BUSY;
use crate::world::Place;

/// The longest a cast may stay unanswered by default (`StuckCastMs`).
pub const BREAK_AFTER: Duration = Duration::from_secs(8);
/// The most the setting takes.
pub const BREAK_AFTER_MOST: Duration = Duration::from_secs(20);
/// A cast's normal time from its send to its answer, and the floor of a learned one
/// (`DefaultCycleMs`).
pub const CYCLE: Duration = Duration::from_secs(3);
/// Each scarab past the first winds up once more, for less than this. Pyreal's own allowance:
/// a ring spell has several.
pub const WINDUP: Duration = Duration::from_secs(2);
/// Past its normal time: turn after this (`TurnAfterMs`), jump after this (`JumpAfterMs`).
pub const TURN_AFTER: Duration = Duration::from_secs(1);
pub const JUMP_AFTER: Duration = Duration::from_secs(2);
/// No jump for this long after a turn (`TurnGraceMs`).
pub const TURN_GRACE: Duration = Duration::from_millis(2500);
/// Facing the target within this many degrees, the turn is not what holds the cast.
const FACING: f32 = 10.0;
/// After a jump the character has landed once it is on the ground and this long has passed, or at
/// the most (`JumpLandMinMs`, `JumpLandMaxMs`).
const LAND_LEAST: Duration = Duration::from_millis(400);
const LAND_MOST: Duration = Duration::from_millis(1500);
/// The wait for an answer after landing, and after the change to peace (`BreakerWaitMaxMs`).
pub const ANSWER_WAIT: Duration = Duration::from_secs(3);
/// A cast this old is no longer taken as the server's (`StaleCastMs`).
pub const STALE: Duration = Duration::from_secs(21);
/// Nothing looked for this long (a freeze, a pause): a cast from before it is left alone
/// (`PollGapMs`).
pub const GAP: Duration = Duration::from_secs(5);
/// An answer later than this teaches nothing of a spell's normal time (`CastMaxMs`).
const LEARN_MOST: Duration = Duration::from_secs(7);

/// A cast of the engine's that went to the server.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpenCast {
    /// Tells it from the casts before it.
    pub serial: u64,
    pub spell: u32,
    /// How many scarabs its formula has, each a windup.
    pub scarabs: u32,
    /// Where its target stands; none for a cast on oneself.
    pub target: Option<Place>,
    /// How long ago it went.
    pub age: Duration,
    /// The server's answer, on the one look that sees it end: 0, or the refusal's code.
    pub answered: Option<u32>,
}

/// What a look goes by.
#[derive(Debug, Clone, Copy)]
pub struct Seen<'a> {
    pub cast: Option<&'a OpenCast>,
    pub here: Option<Place>,
    /// Degrees clockwise from north.
    pub heading: Option<f32>,
    pub airborne: bool,
    pub in_magic: bool,
    /// The player moves the character or casts by hand: the breaker's time stands still.
    pub by_hand: bool,
    /// Between places: nothing is broken and the cast is forgotten.
    pub in_portal: bool,
}

/// What the breaker does now, with how long the cast has gone unanswered.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// Turn to face this heading.
    Turn(f32, Duration),
    Jump(Duration),
    Peace(Duration),
    /// Nothing broke it: automation goes on.
    GiveUp(Duration),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Waiting,
    Turned,
    Jumped,
    Landed,
    Peace,
}

/// The cast watched.
#[derive(Debug, Clone, Copy)]
struct Watched {
    serial: u64,
    /// How long it has gone unanswered, the player's own time left out.
    waited: Duration,
    /// Some of its time was the player's.
    by_hand: bool,
    stage: Stage,
    /// How long the stage has lasted.
    in_stage: Duration,
    /// `waited` when the turn went out.
    turned: Option<Duration>,
}

/// The breaker.
#[derive(Debug, Clone)]
pub struct Breaker {
    /// The longest a cast may stay unanswered; zero breaks none.
    pub break_after: Duration,
    /// The normal time of each spell answered so far (`_cycleBySpell`).
    cycles: BTreeMap<u32, Duration>,
    watched: Option<Watched>,
    /// The last cast done with.
    over: Option<u64>,
    looked: Option<Duration>,
    /// How long the character has been in the air from the breaker's jump.
    in_air: Option<Duration>,
}

impl Default for Breaker {
    fn default() -> Self {
        Self {
            break_after: BREAK_AFTER,
            cycles: BTreeMap::new(),
            watched: None,
            over: None,
            looked: None,
            in_air: None,
        }
    }
}

impl Breaker {
    /// The normal time of a cast: the longest of its last answers, at least what its windups take.
    fn cycle(&self, cast: &OpenCast) -> Duration {
        let least = CYCLE + Self::windups(cast);
        self.cycles
            .get(&cast.spell)
            .map_or(least, |c| least.max(*c))
    }

    /// The time for the scarabs past the first.
    fn windups(cast: &OpenCast) -> Duration {
        WINDUP * cast.scarabs.saturating_sub(1).min(8)
    }

    /// Remember how long a cast took: a slow one counts at once and fades slowly (`NoteCycle`).
    fn learn(&mut self, spell: u32, took: Duration) {
        if took <= LEARN_MOST {
            let c = self.cycles.entry(spell).or_insert(took);
            *c = took.max((*c * 7 + took) / 8);
        }
    }

    /// Whether nothing starts now: a break is under way, or the character is in the air from one.
    #[must_use]
    pub fn holds(&self) -> bool {
        self.in_air.is_some() || self.watched.is_some_and(|w| w.stage >= Stage::Turned)
    }

    fn finish(&mut self) {
        self.over = self.watched.take().map(|w| w.serial).or(self.over);
    }

    /// One look at `now`.
    pub fn step(&mut self, now: Duration, seen: &Seen<'_>) -> Option<Step> {
        let passed = self
            .looked
            .replace(now)
            .map_or(Duration::ZERO, |t| now.saturating_sub(t));
        if let Some(air) = &mut self.in_air {
            *air += passed;
            if *air >= LAND_MOST || (*air >= LAND_LEAST && !seen.airborne) {
                self.in_air = None;
            }
        }
        let Some(cast) = seen.cast else {
            self.finish();
            return None;
        };
        if let Some(code) = cast.answered {
            let by_hand = self.watched.is_some_and(|w| w.by_hand);
            if code != TOO_BUSY && !by_hand {
                self.learn(cast.spell, cast.age);
            }
            self.finish();
            self.over = Some(cast.serial);
            return None;
        }
        if seen.in_portal || passed > GAP || cast.age >= STALE || self.break_after.is_zero() {
            self.finish();
            self.over = Some(cast.serial);
        }
        if self.over == Some(cast.serial) {
            return None;
        }
        let mut w = self
            .watched
            .filter(|w| w.serial == cast.serial)
            .unwrap_or(Watched {
                serial: cast.serial,
                waited: cast.age.saturating_sub(passed),
                by_hand: false,
                stage: Stage::Waiting,
                in_stage: Duration::ZERO,
                turned: None,
            });
        if seen.by_hand {
            w.by_hand = true;
            self.watched = Some(w);
            return None;
        }
        // The first look can come after less than a whole tick of the cast's own time.
        w.waited += passed.min(cast.age);
        w.in_stage += passed;
        let step = self.next(&mut w, cast, seen);
        self.watched = Some(w);
        if matches!(step, Some(Step::GiveUp(_))) {
            self.finish();
        }
        step
    }

    fn next(&mut self, w: &mut Watched, cast: &OpenCast, seen: &Seen<'_>) -> Option<Step> {
        let cycle = self.cycle(cast);
        let most = self.break_after + Self::windups(cast);
        let mut jump_at = (cycle + JUMP_AFTER).min(most);
        let turn_at = (cycle + TURN_AFTER).min(jump_at);
        let enter = |w: &mut Watched, stage| {
            w.stage = stage;
            w.in_stage = Duration::ZERO;
        };
        if w.stage == Stage::Waiting && w.waited >= turn_at && w.waited < jump_at {
            enter(w, Stage::Turned);
            let to = heading_to_face(cast, seen)?;
            w.turned = Some(w.waited);
            return Some(Step::Turn(to, w.waited));
        }
        // The turn gets its time first.
        if let Some(t) = w.turned {
            jump_at = jump_at.max((t + TURN_GRACE).min(most));
        }
        match w.stage {
            Stage::Waiting | Stage::Turned if w.waited >= jump_at => {
                enter(w, Stage::Jumped);
                self.in_air = Some(Duration::ZERO);
                Some(Step::Jump(w.waited))
            }
            Stage::Jumped if self.in_air.is_none() => {
                enter(w, Stage::Landed);
                None
            }
            Stage::Landed if w.in_stage >= ANSWER_WAIT => {
                if !seen.in_magic {
                    return Some(Step::GiveUp(w.waited));
                }
                enter(w, Stage::Peace);
                Some(Step::Peace(w.waited))
            }
            Stage::Peace if w.in_stage >= ANSWER_WAIT => Some(Step::GiveUp(w.waited)),
            _ => None,
        }
    }
}

/// The heading to the cast's target, unless the character faces it already.
fn heading_to_face(cast: &OpenCast, seen: &Seen<'_>) -> Option<f32> {
    let (there, here, heading) = (cast.target?, seen.here?, seen.heading?);
    if here.across(&there) < 0.01 {
        return None;
    }
    let to = crate::combat::bearing(here, there);
    (crate::combat::off_by(to, heading) >= FACING).then_some(to)
}

/// "Too busy" answers this soon after the engine's own change into Magic count toward the way
/// out (`MagicBusyWindowMs`), and how many start it (`MagicBusyAnswersToRecover`).
const ENTRY_WINDOW: Duration = Duration::from_secs(5);
const ENTRY_ANSWERS: u32 = 2;
/// Nothing but "too busy" for this long, this often, starts it too (`MagicBusyRunMs`,
/// `MagicBusyRunAnswers`).
const RUN: Duration = Duration::from_secs(20);
const RUN_ANSWERS: u32 = 5;
/// At most one in this long (`MagicBusyRecoverCooldownMs`).
const AGAIN_AFTER: Duration = Duration::from_secs(60);
/// The longest wait for the client to read peace (`MagicBusyPeaceWaitMs`).
const PEACE_WAIT: Duration = Duration::from_secs(3);

/// The way out of a Magic stance the server answers only "too busy" in: to peace once, and the
/// activities take the stance up again.
#[derive(Debug, Clone, Copy, Default)]
pub struct BusyStance {
    /// When the engine last changed into Magic, and the "too busy" answers since.
    entered: Option<(Duration, u32)>,
    /// The first of an unbroken run of "too busy" answers, and how many.
    run: Option<(Duration, u32)>,
    last: Option<Duration>,
    /// The change to peace went out.
    leaving: Option<Duration>,
}

impl BusyStance {
    /// The engine's own change of stance was answered.
    pub fn changed(&mut self, now: Duration, in_magic: bool) {
        self.entered = in_magic.then_some((now, 0));
        self.run = None;
    }

    /// The server answered a cast or a use of the engine's.
    pub fn answered(&mut self, now: Duration, too_busy: bool) {
        if !too_busy {
            self.entered = None;
            self.run = None;
            return;
        }
        if let Some((_, n)) = self
            .entered
            .as_mut()
            .filter(|(t, _)| now.saturating_sub(*t) <= ENTRY_WINDOW)
        {
            *n += 1;
        }
        self.run.get_or_insert((now, 0)).1 += 1;
    }

    /// Whether to go to peace now. `free` is whether nothing of the engine's is under way.
    pub fn step(&mut self, now: Duration, in_magic: bool, free: bool) -> bool {
        if self
            .leaving
            .is_some_and(|t| !in_magic || now.saturating_sub(t) >= PEACE_WAIT)
        {
            self.leaving = None;
        }
        if !in_magic {
            self.entered = None;
            self.run = None;
            return false;
        }
        let at_entry = self.entered.is_some_and(|(_, n)| n >= ENTRY_ANSWERS);
        let long = self
            .run
            .is_some_and(|(t, n)| n >= RUN_ANSWERS && now.saturating_sub(t) >= RUN);
        if !(at_entry || long) || !free {
            return false;
        }
        if self
            .last
            .is_some_and(|t| now.saturating_sub(t) < AGAIN_AFTER)
        {
            self.entered = None;
            return false;
        }
        *self = Self {
            last: Some(now),
            leaving: Some(now),
            ..Self::default()
        };
        true
    }

    /// Whether nothing starts now: the change to peace has yet to show.
    #[must_use]
    pub const fn holds(&self) -> bool {
        self.leaving.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// The breaker looked at every 50 ms, with a cast sent at 10 s.
    struct Bench {
        breaker: Breaker,
        now: Duration,
        sent: Duration,
        cast: OpenCast,
        heading: f32,
        in_magic: bool,
        by_hand: bool,
    }

    impl Bench {
        fn new() -> Self {
            let mut b = Self {
                breaker: Breaker::default(),
                now: ms(9_950),
                sent: ms(10_000),
                cast: OpenCast {
                    serial: 1,
                    spell: 1237,
                    scarabs: 1,
                    target: Some(Place {
                        x: 10.0,
                        ..Place::default()
                    }),
                    age: Duration::ZERO,
                    answered: None,
                },
                heading: 90.0,
                in_magic: true,
                by_hand: false,
            };
            b.breaker.step(b.now, &b.seen(None));
            b
        }

        fn seen<'a>(&self, cast: Option<&'a OpenCast>) -> Seen<'a> {
            Seen {
                cast,
                here: Some(Place::default()),
                heading: Some(self.heading),
                airborne: false,
                in_magic: self.in_magic,
                by_hand: self.by_hand,
                in_portal: false,
            }
        }

        /// Look until the cast is `age` milliseconds old: each step taken, with the age then.
        fn until(&mut self, age: u64) -> Vec<(u64, Step)> {
            let mut out = Vec::new();
            while self.now < self.sent + ms(age) {
                self.now += ms(50);
                self.cast.age = self.now - self.sent;
                let cast = self.cast;
                if let Some(s) = self.breaker.step(self.now, &self.seen(Some(&cast))) {
                    out.push((u64::try_from(cast.age.as_millis()).expect("short"), s));
                }
            }
            out
        }

        /// The server answers, and the next cast of the spell goes out.
        fn answer(&mut self, code: u32) {
            self.cast.answered = Some(code);
            let cast = self.cast;
            self.breaker.step(self.now, &self.seen(Some(&cast)));
            self.now += ms(50);
            self.sent = self.now;
            self.cast.serial += 1;
            self.cast.answered = None;
        }
    }

    fn kinds(steps: &[(u64, Step)]) -> Vec<(u64, &'static str)> {
        steps
            .iter()
            .map(|(t, s)| {
                let k = match s {
                    Step::Turn(..) => "turn",
                    Step::Jump(_) => "jump",
                    Step::Peace(_) => "peace",
                    Step::GiveUp(_) => "give up",
                };
                (*t, k)
            })
            .collect()
    }

    #[test]
    fn a_cast_never_answered_is_turned_to_its_target_then_jumped_then_ended_by_peace() {
        let mut b = Bench::new();
        b.heading = 0.0;
        let steps = b.until(16_000);
        assert_eq!(
            kinds(&steps),
            [
                (4000, "turn"),
                (6500, "jump"),
                (9900, "peace"),
                (12_900, "give up")
            ]
        );
        assert_eq!(
            steps[0].1,
            Step::Turn(90.0, ms(4000)),
            "east, to the target"
        );
        assert!(!b.breaker.holds(), "automation goes on");
    }

    #[test]
    fn one_facing_its_target_is_jumped_two_seconds_past_its_normal_time() {
        let mut b = Bench::new();
        assert_eq!(kinds(&b.until(5500)), [(5000, "jump")]);
        assert!(b.breaker.holds());
        b.answer(crate::activity::FIZZLED);
        assert!(!b.breaker.holds(), "landed and answered");
    }

    #[test]
    fn out_of_the_magic_stance_no_change_to_peace_is_asked_for() {
        let mut b = Bench::new();
        b.in_magic = false;
        assert_eq!(kinds(&b.until(16_000)), [(5000, "jump"), (8400, "give up")]);
    }

    #[test]
    fn a_slow_cast_is_left_alone_and_a_slower_one_is_learned() {
        let mut b = Bench::new();
        assert_eq!(b.until(3900), [], "answered before the turn");
        b.answer(0);
        assert_eq!(b.until(4850), [], "0.9 s past the 3.9 s it took last");
        b.answer(0);
        assert_eq!(b.until(5800), []);
    }

    #[test]
    fn a_ring_spells_windups_are_allowed_for() {
        let mut b = Bench::new();
        b.cast.scarabs = 6;
        assert_eq!(b.until(11_600), [], "the longest cast there is");
        b.cast.scarabs = 1;
        assert_eq!(kinds(&b.until(11_650)), [(11_650, "jump")]);
    }

    #[test]
    fn the_setting_caps_the_wait_and_zero_breaks_nothing() {
        let mut b = Bench::new();
        b.breaker.break_after = ms(3500);
        assert_eq!(kinds(&b.until(3600)), [(3500, "jump")]);
        let mut b = Bench::new();
        b.breaker.break_after = Duration::ZERO;
        assert_eq!(b.until(30_000), []);
        assert!(!b.breaker.holds());
    }

    #[test]
    fn its_time_stands_still_while_the_player_moves() {
        let mut b = Bench::new();
        assert_eq!(b.until(3000), []);
        b.by_hand = true;
        assert_eq!(b.until(9000), []);
        b.by_hand = false;
        assert_eq!(kinds(&b.until(11_500)), [(11_000, "jump")]);
    }

    #[test]
    fn a_cast_from_before_a_freeze_is_left_alone() {
        let mut b = Bench::new();
        assert_eq!(b.until(1000), []);
        b.now += ms(6000);
        assert_eq!(b.until(20_000), []);
    }

    #[test]
    fn two_too_busy_answers_after_the_change_into_magic_go_to_peace_once_a_minute() {
        let mut b = BusyStance::default();
        b.changed(ms(1000), true);
        b.answered(ms(2000), true);
        assert!(!b.step(ms(2000), true, true), "one is a normal answer");
        b.answered(ms(3000), true);
        assert!(!b.step(ms(3000), true, false), "something is under way");
        assert!(b.step(ms(3000), true, true));
        assert!(b.holds());
        assert!(!b.step(ms(3500), false, true));
        assert!(!b.holds(), "peace shows");
        b.changed(ms(4000), true);
        b.answered(ms(4500), true);
        b.answered(ms(5000), true);
        assert!(!b.step(ms(5000), true, true), "not again so soon");
    }

    #[test]
    fn twenty_seconds_of_nothing_but_too_busy_go_to_peace_and_an_answer_ends_the_run() {
        let mut b = BusyStance::default();
        for t in [0, 5000, 10_000, 15_000, 19_000] {
            b.answered(ms(t), true);
            assert!(!b.step(ms(t), true, true), "{t}");
        }
        assert!(b.step(ms(20_000), true, true));
        let mut b = BusyStance::default();
        for t in [0, 5000, 10_000, 15_000] {
            b.answered(ms(t), true);
        }
        b.answered(ms(16_000), false);
        b.answered(ms(17_000), true);
        assert!(!b.step(ms(30_000), true, true));
    }
}
