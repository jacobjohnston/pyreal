//! Getting out of lava and acid: Escape Hazards, a safety activity on while Auto-Combat is.
//!
//! A floor of lava or acid hurts a character standing on it, and the server says so in chat
//! ("You suffer 12 points of damage from the lava!"). The character's own footsteps are kept, a
//! place every quarter second for the last 20 seconds; on the first hurt everything else waits and
//! the character walks back along them to where it stood before it was hurt, at least 2.5 m away
//! and clear of the spots that hurt it. Hurt again there, it goes further back. It ends once it
//! has got there and nothing has hurt it for 4 s, after 20 s with nothing hurting it, after 40 s
//! whatever happens, or when the character is somewhere else (dead, or through a portal). The
//! spots that hurt are kept for the session for choosing where to walk
//! back to. As in RynthAi, the route and the hunts' walks do not go round them: on 2026-12-09
//! walking round a spot pressed Drakkon into a dungeon wall for 12 minutes at a time.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use pyreal_plugin_api::{AutoDomain, BotFeature, LogCat};

use crate::action::{Action, ActionKind};
use crate::activity::{Activity, After, Answer, Priority, Report, Step, View, Want};
use crate::clock::Budget;
use crate::command::Command;
use crate::world::Place;

/// A floor's hurt as the server says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HazardHit {
    pub amount: u32,
    /// What hurt: "lava", "acid".
    pub what: String,
}

impl HazardHit {
    /// Whether it was a trap set off, told by the trap's own cast: it does no damage itself.
    #[must_use]
    pub fn set_off(&self) -> bool {
        self.amount == 0
    }

    /// The hurt a chat line tells, if it tells one: "You suffer N (points of) damage from (the)
    /// X", whatever comes between.
    #[must_use]
    pub fn read(line: &str) -> Option<Self> {
        let rest = line.trim().strip_prefix("You suffer ")?;
        let amount = crate::amount::read(rest.split_whitespace().next()?)?;
        let (_, from) = rest.split_once(" damage from ")?;
        let what = from
            .trim()
            .trim_start_matches("the ")
            .trim_end_matches(['!', '.'])
            .trim()
            .to_owned();
        (!what.is_empty()).then_some(Self { amount, what })
    }
}

/// How often a footstep is kept, and for how long.
const STEP_EVERY: Duration = Duration::from_millis(250);
const STEPS_KEPT: Duration = Duration::from_secs(20);
/// How long before the first hurt the place walked back to was stood at, at least.
const BEFORE_HURT: Duration = Duration::from_millis(750);
/// How far from where it was hurt the place walked back to is, at least, metres: twice as far
/// each time that place hurts too.
const BACK_AT_LEAST: f32 = 2.5;
/// How near a spot that hurt a place counts as on it, metres.
const HURT_NEAR: f32 = 2.0;
/// How far apart the footsteps walked back along are, metres.
const STEP_APART: f32 = 1.0;
/// With no footsteps, how far straight back it walks, metres.
const STRAIGHT_BACK: f32 = 4.0;
/// How long without a hurt ends an escape that has got back, and one that has not.
const QUIET: Duration = Duration::from_secs(4);
const QUIET_LONG: Duration = Duration::from_secs(20);
/// The longest an escape runs.
const LONGEST: Duration = Duration::from_secs(40);
/// How far from where an escape began the character is somewhere else, metres.
const ELSEWHERE: f32 = 60.0;

/// An escape under way.
#[derive(Debug, Clone)]
struct Escape {
    began: Duration,
    first_hit: Duration,
    last_hit: Duration,
    what: String,
    /// The footsteps still to walk back to, the next first.
    way: Vec<Place>,
    /// It has got to the last of them.
    back: bool,
    /// How far off the end of the way back is, at least, metres.
    far: f32,
    /// Where it was when the escape began, for telling it moved somewhere else.
    from: Place,
}

#[derive(Debug, Default)]
struct State {
    /// The player turned escaping off: the spots that hurt are still kept.
    off: bool,
    steps: VecDeque<(Duration, Place)>,
    escape: Option<Escape>,
    hurt: Vec<Place>,
    notes: Vec<String>,
    doing: Option<String>,
    sent: bool,
}

/// The client's hold on Escape Hazards.
#[derive(Debug, Clone)]
pub struct HazardHandle {
    s: Rc<RefCell<State>>,
}

impl HazardHandle {
    /// Whether an escape is under way.
    #[must_use]
    pub fn escaping(&self) -> bool {
        self.s.borrow().escape.is_some()
    }

    /// Walk out of lava and acid, or not; the spots that hurt are kept either way.
    pub fn set_on(&self, on: bool) {
        let mut s = self.s.borrow_mut();
        s.off = !on;
        if s.off {
            s.escape = None;
            s.doing = None;
        }
    }
}

/// Escape Hazards, and the client's hold on it.
#[must_use]
pub fn escape_hazards() -> (HazardEscape, HazardHandle) {
    let s = Rc::new(RefCell::new(State::default()));
    let escape = HazardEscape {
        s: Rc::clone(&s),
        with: BotFeature::Combat,
    };
    (escape, HazardHandle { s })
}

/// The activity.
#[derive(Debug)]
pub struct HazardEscape {
    s: Rc<RefCell<State>>,
    /// The switch it is going with.
    with: BotFeature,
}

impl State {
    /// The way back from `here`: the footsteps from the nearest to the newest stood at before
    /// the first hurt, `far` metres off and clear of the spots that hurt, a metre apart. With none
    /// so far off, to the furthest back.
    fn way_back(&self, here: &Place, first_hit: Duration, far: f32) -> Vec<Place> {
        let block = here.cell >> 16;
        let before = first_hit.saturating_sub(BEFORE_HURT);
        let clear = |p: &Place| self.hurt.iter().all(|h| h.across(p) > HURT_NEAR);
        let mut steps: Vec<&(Duration, Place)> = self
            .steps
            .iter()
            .rev()
            .filter(|(_, p)| p.cell >> 16 == block)
            .collect();
        // Hurt again on the way out: the footsteps behind it lead back in.
        let near = steps
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| a.1.distance(here).total_cmp(&b.1.distance(here)))
            .map_or(0, |(i, _)| i);
        steps.drain(..near);
        let mut way: Vec<Place> = Vec::new();
        let mut end = None;
        for (t, p) in &steps {
            if way.last().is_none_or(|l| l.across(p) >= STEP_APART) {
                way.push(*p);
            }
            if *t <= before && p.across(here) >= BACK_AT_LEAST && clear(p) {
                end = Some((*p, way.len()));
                if p.across(here) >= far {
                    break;
                }
            }
        }
        match end {
            Some((e, n)) => {
                way.truncate(n);
                if way.last() != Some(&e) {
                    way.push(e);
                }
                way.retain(|p| p.across(here) > 0.5);
                way
            }
            None => {
                // No footstep far enough back: straight back the way it came.
                let came = steps
                    .iter()
                    .find(|(_, p)| p.across(here) >= 0.5)
                    .map(|(_, p)| *p);
                came.map(|c| {
                    let (dx, dy) = (c.x - here.x, c.y - here.y);
                    let d = (dx * dx + dy * dy).sqrt().max(1e-3);
                    vec![here.offset(dx / d * STRAIGHT_BACK, dy / d * STRAIGHT_BACK)]
                })
                .unwrap_or_default()
            }
        }
    }
}

impl<C: From<Command>> Activity<C> for HazardEscape {
    fn log_cat(&self) -> LogCat {
        LogCat::Navigation
    }

    fn id(&self) -> &str {
        "escape-hazards"
    }

    fn name(&self) -> &str {
        "Escape Hazards"
    }

    fn priority(&self) -> Priority {
        Priority::Safety
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(self.with)
    }

    // It goes with whatever walks the character: fighting, a route or an area.
    fn follow(&mut self, running: &dyn Fn(BotFeature) -> bool) {
        self.with = [
            BotFeature::Combat,
            BotFeature::CombatRoute,
            BotFeature::CombatRoam,
        ]
        .into_iter()
        .find(|f| running(*f))
        .unwrap_or(BotFeature::Combat);
    }

    fn observe(&mut self, view: &View<'_>) {
        let now = view.now;
        let mut s = self.s.borrow_mut();
        let Some(here) = view.world.position else {
            return;
        };
        for hit in &view.world.hazard_hits {
            s.hurt.push(here);
            if s.hurt.len() > 200 {
                s.hurt.remove(0);
            }
            if s.off {
                continue;
            }
            match s.escape.as_mut() {
                Some(e) => {
                    e.last_hit = now;
                    if e.back {
                        // Hurt where it got back to: further back.
                        e.back = false;
                        e.far *= 2.0;
                        e.way.clear();
                    }
                }
                None => {
                    s.notes.push(if hit.set_off() {
                        format!("Set off the {}: walking back out of it.", hit.what)
                    } else {
                        format!(
                            "Hurt by the {} for {}: walking back out of it.",
                            hit.what, hit.amount
                        )
                    });
                    s.escape = Some(Escape {
                        began: now,
                        first_hit: now,
                        last_hit: now,
                        what: hit.what.clone(),
                        way: Vec::new(),
                        back: false,
                        far: BACK_AT_LEAST,
                        from: here,
                    });
                }
            }
        }
        if s.escape.is_none()
            && s.steps
                .back()
                .is_none_or(|(t, _)| now.saturating_sub(*t) >= STEP_EVERY)
        {
            s.steps.push_back((now, here));
            while s
                .steps
                .front()
                .is_some_and(|(t, _)| now.saturating_sub(*t) > STEPS_KEPT)
            {
                s.steps.pop_front();
            }
        }
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let now = view.now;
        let mut s = self.s.borrow_mut();
        let e = s.escape.as_ref()?;
        let here = view.world.position;
        // Dead, or through a portal: far from where it began (not a landblock's edge crossed).
        let elsewhere = here.is_none_or(|h| h.distance(&e.from) > ELSEWHERE);
        let quiet = now.saturating_sub(e.last_hit);
        let over = elsewhere
            || (e.back && quiet >= QUIET)
            || quiet >= QUIET_LONG
            || now.saturating_sub(e.began) >= LONGEST;
        if over {
            let what = e.what.clone();
            s.escape = None;
            s.steps.clear();
            s.doing = None;
            s.notes.push(format!("Out of the {what}."));
            return None;
        }
        // Urgent, as a heal under its line: an attack or walk under way stops for it at once.
        Some(Want::urgent(format!("Getting out of the {}.", e.what)))
    }

    fn next(&mut self, view: &View<'_>, _budget: &mut Budget<'_>) -> Step<C> {
        let mut s = self.s.borrow_mut();
        let Some(here) = view.world.position else {
            return Step::Working;
        };
        let Some(e) = s.escape.clone() else {
            return Step::Done("out of it".into());
        };
        let mut way = e.way;
        if way.is_empty() && !e.back {
            way = s.way_back(&here, e.first_hit, e.far);
            if way.is_empty() {
                // Nowhere known to go: wait it out.
                return Step::Working;
            }
        }
        // Footsteps passed are dropped.
        while way.len() > 1 && way.first().is_some_and(|p| p.across(&here) <= STEP_APART) {
            way.remove(0);
        }
        let Some(&next) = way.first() else {
            if let Some(x) = s.escape.as_mut() {
                x.back = true;
            }
            return Step::Working;
        };
        let last = way.len() == 1;
        let within = if last { 0.6 } else { STEP_APART };
        if next.across(&here) <= within {
            way.remove(0);
            let back = way.is_empty();
            if let Some(x) = s.escape.as_mut() {
                x.way = way;
                x.back = back;
            }
            return Step::Working;
        }
        if let Some(x) = s.escape.as_mut() {
            x.way = way;
        }
        s.sent = true;
        s.doing = Some(format!("Walking back out of the {}.", e.what));
        Step::Act(
            Action::command(
                ActionKind::Move,
                Some(AutoDomain::Nav),
                C::from(Command::Walk {
                    to: next,
                    within,
                    drops: true,
                }),
                format!("walking back out of the {}", e.what),
            )
            .with_timeout(Duration::from_secs(10)),
        )
    }

    fn answered(&mut self, answer: &Answer, _view: &View<'_>) -> After {
        let mut s = self.s.borrow_mut();
        s.sent = false;
        if !matches!(answer, Answer::Done) {
            // That footstep is no way back: the next.
            if let Some(e) = s.escape.as_mut() {
                if e.way.len() > 1 {
                    e.way.remove(0);
                }
            }
        }
        After::More
    }

    fn reset(&mut self) {
        self.s.borrow_mut().sent = false;
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.s.borrow_mut().notes)
    }

    fn report(&self) -> Report {
        let s = self.s.borrow();
        Report {
            settings: Some("Walks back out of lava and acid that hurt the character.".into()),
            doing: s.doing.clone(),
            ..Report::default()
        }
    }
}
