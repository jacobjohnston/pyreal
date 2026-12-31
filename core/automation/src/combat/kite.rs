//! Pulling a monster away before fighting it, as RynthAi's Kite "Pull away" does
//! (`CombatManager.Kite.cs`): a blow to tag it, so it follows; then the character runs away from
//! it, waiting whenever it falls behind, until it has been dragged the settings' metres from where
//! it stood; then it is fought where it is. A pull that takes too long or stops gaining ground
//! ends, and the monster is fought there. A monster is pulled once.

use std::time::Duration;

use pyreal_plugin_api::AutoDomain;

use super::{act, MonsterRule, Sent, State};
use crate::action::ActionKind;
use crate::activity::Step;
use crate::command::Command;
use crate::world::Place;

use super::Monster;

/// The shortest pull, metres, as RynthAi's.
pub const LEAST_PULL: f32 = 3.0;
/// The tag's longest wait for its blow to land.
const TAG_FOR: Duration = Duration::from_millis(2500);
/// A pull ends after this long, however far it got.
const PULL_FOR: Duration = Duration::from_secs(20);
/// A pull that gains less than this many metres...
const PROGRESS: f32 = 0.75;
/// ...in this long is blocked or leashed, and ends.
const NO_PROGRESS_FOR: Duration = Duration::from_secs(4);
/// The character waits for the monster once it is this much nearer than the fight keeps it.
const CATCH_UP_SLACK: f32 = 1.5;
/// Each run away goes this many metres before the pull is weighed again...
const STEP: f32 = 5.0;
/// ...and no run goes for less than this.
const LEAST_STEP: f32 = 0.5;
/// A run step is given this long.
const STEP_FOR: Duration = Duration::from_secs(4);
/// Monsters remembered as pulled; past this the list starts again.
const KITED_KEPT: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    /// A blow first, so the monster follows.
    Tag,
    /// Running away.
    Flee,
}

/// The pull under way.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Kite {
    pub id: u32,
    pub phase: Phase,
    /// Where the monster stood when the pull began.
    pub origin: Option<Place>,
    pub started: Duration,
    /// The farthest it has been dragged, and when that last grew.
    pub best: f32,
    pub progress_at: Duration,
    /// A blow of the character's landed on it since the pull began.
    pub tagged: bool,
}

/// Whether `rule` (as fought, the rule for anything else filled in) pulls its monster away.
#[must_use]
pub fn pulls(rule: &MonsterRule) -> bool {
    rule.kite == Some(true)
}

impl State {
    /// A blow of the character's landed on `id`.
    pub(super) fn kite_tagged(&mut self, id: u32) {
        if let Some(k) = self.kite.as_mut().filter(|k| k.id == id) {
            k.tagged = true;
        }
    }

    /// The pull ends; the monster is fought where it stands from now on.
    fn kite_done(&mut self, why: &str, m: &Monster) {
        if self.kited.len() >= KITED_KEPT {
            self.kited.clear();
        }
        self.kited.insert(m.id);
        self.kite = None;
        self.detail_on(m.id, "kite done", format!("Pulled {} away: {why}.", m.name));
    }
}

/// The pull's step against `m`, fought by `rule`: `None` lets the fight go on (no pull, the tag's
/// blow, or the pull over), else the run away or the wait for the monster to follow.
pub(super) fn step<C: From<Command>>(
    s: &mut State,
    m: &Monster,
    rule: &MonsterRule,
    here: Option<Place>,
    now: Duration,
) -> Option<Step<C>> {
    if s.kite.as_ref().is_some_and(|k| k.id != m.id) {
        s.kite = None;
    }
    if !pulls(rule) || s.kited.contains(&m.id) {
        s.kite = None;
        return None;
    }
    let here = here?;
    let tag_first = s.settings.kite_tag_first;
    let k = s.kite.get_or_insert_with(|| Kite {
        id: m.id,
        phase: if tag_first { Phase::Tag } else { Phase::Flee },
        origin: m.place.or(Some(here)),
        started: now,
        best: 0.0,
        progress_at: now,
        tagged: false,
    });
    if k.phase == Phase::Tag {
        if !k.tagged && now.saturating_sub(k.started) < TAG_FOR {
            return None;
        }
        k.phase = Phase::Flee;
        k.progress_at = now;
    }
    let pulled = match (k.origin, m.place) {
        (Some(o), Some(p)) => o.across(&p),
        _ => k.best,
    };
    let goal = s.settings.kite_metres.max(LEAST_PULL);
    let started = k.started;
    if pulled >= goal {
        s.kite_done(&format!("dragged {pulled:.0} meters"), m);
        return None;
    }
    if now.saturating_sub(started) > PULL_FOR {
        s.kite_done(&format!("time ran out at {pulled:.0} meters"), m);
        return None;
    }
    let k = s.kite.as_mut()?;
    if pulled > k.best + PROGRESS {
        k.best = pulled;
        k.progress_at = now;
    } else if now.saturating_sub(k.progress_at) > NO_PROGRESS_FOR {
        s.kite_done(&format!("it stopped following at {pulled:.0} meters"), m);
        return None;
    }
    // The monster fell behind: wait for it.
    // Never so far that the fight would let it go.
    let catch_up = (s.settings.range + s.settings.kept_past() - CATCH_UP_SLACK).max(1.0);
    let room = catch_up - m.distance;
    if room < LEAST_STEP {
        s.say(
            format!("Pulling {} away: waiting for it to follow.", m.name),
            false,
        );
        return Some(Step::Working);
    }
    let to = away(here, m.place?, room.min(STEP));
    s.say(
        format!("Pulling {} away ({pulled:.0} of {goal:.0} meters).", m.name),
        false,
    );
    s.sent = Some(Sent::Kite(m.id));
    Some(Step::Act(
        act(
            ActionKind::Move,
            AutoDomain::Nav,
            Command::MoveTo {
                object: None,
                place: to,
                range: 1.0,
                drops: false,
            },
            &format!("pulling {} away", m.name),
        )
        .with_timeout(STEP_FOR),
    ))
}

/// The place `metres` from `here`, straight away from `from`.
fn away(here: Place, from: Place, metres: f32) -> Place {
    let (hx, hy, _) = here.global();
    let (fx, fy, _) = from.global();
    let (mut dx, mut dy) = (hx - fx, hy - fy);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.001 {
        (dx, dy) = (0.0, -1.0);
    } else {
        dx /= len;
        dy /= len;
    }
    if here.indoors() {
        Place {
            x: here.x + dx * metres,
            y: here.y + dy * metres,
            ..here
        }
    } else {
        here.offset(dx * metres, dy * metres)
    }
}
