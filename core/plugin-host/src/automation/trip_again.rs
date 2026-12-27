//! Navigate's trip planned again when it does not go as planned: a port of RynthNav's
//! `OnPortalRefused`, `LandedWherePlanned` and the give-up of `DriveIntoPortal`
//! (RynthNavPlugin.Ways.cs, .Settle.cs, .PortalAim.cs). A portal that turns the character away or
//! takes it nowhere, and a portal or recall that lands somewhere else, stop the route to the
//! waypoint; Navigate then asks for another way from where the character stands. A recall by an
//! item or a command that takes it nowhere is Pyreal's own case, as is a person who sends the
//! character on when talked to: RynthNav makes no such steps.

use pyreal_client_runtime::frame_hook::{HookFrame, Outcome};
use pyreal_client_runtime::travel::{PORTAL_REFUSALS, SENDER_STANDS, SENDER_WAIT};
use pyreal_navigation::Recall;
use pyreal_plugin_api::BotFeature;
use pyreal_primitives::Position;

use super::route_edit::{PlannedStep, Spot};
use crate::places;

/// A teleport landing this near the planned spot is it, metres (`LandingSlackUnits`).
const LANDING_SLACK: f64 = 120.0;
/// How long a portal that took the character nowhere is left out of the plans, seconds
/// (`RefusedForgetMs`).
const LEFT_OUT_FOR: f64 = 30.0 * 60.0;
/// How long an item or a command that took the character nowhere is, seconds: what refuses one (a
/// fight just over, a cooldown) is soon past.
const RECALL_OUT_FOR: f64 = 5.0 * 60.0;
/// How near a person's place the character sees whether they stand there, metres.
const PERSON_SEEN: f64 = 20.0;
/// How long a person not in sight there has to come into it, seconds.
const PERSON_LATE: f64 = 5.0;

/// What takes the character at a step of the trip.
#[derive(Debug, Clone, PartialEq)]
enum By {
    Portal(String),
    /// A person who sends the character on when talked to.
    Person(String),
    Spell,
    /// An item, or a command (`item` false), by its name.
    Used {
        name: String,
        recall: Recall,
        item: bool,
    },
    /// A wait after something that is no recall's command.
    Unknown,
}

/// What the plans leave out for a while.
#[derive(Debug, Clone, Copy, PartialEq)]
enum LeaveOut {
    Portal(Spot),
    Recall { recall: Recall, item: bool },
}

/// Where the person a step talks to is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stands {
    There,
    /// Only somebody of the name standing elsewhere is in sight: the route would talk to them.
    Elsewhere,
    /// Nobody of the name is in sight.
    Unseen,
}

/// Where a step of the trip takes the character.
#[derive(Debug, Clone, PartialEq)]
struct Teleport {
    by: By,
    from: Spot,
    /// Where it lets out, when the plan knows.
    lands: Option<Spot>,
}

/// The trip Navigate last made, watched as it is walked.
#[derive(Debug, Default)]
pub struct Trip {
    /// Each step's teleport, for the steps that have one.
    steps: Vec<Option<Teleport>>,
    /// The step walked to at the last look.
    at: Option<usize>,
    /// Since when the person talked to has not sent the character on, and since when nobody
    /// stands where they are to, frame clock seconds.
    talked: Option<f64>,
    absent: Option<f64>,
    /// How many times a trip was stopped to be planned again, and why the last one was.
    pub again: u32,
    pub why: String,
}

impl Trip {
    /// The trip along `steps` is taken up.
    pub fn planned(&mut self, steps: &[(PlannedStep, Spot)]) {
        self.forget();
        // The command said just before, and where: the wait after it is its recall.
        let mut said: Option<(&str, Spot)> = None;
        self.steps = steps
            .iter()
            .map(|(step, at)| {
                let before = said.take();
                let mut from = *at;
                let (by, lands) = match step {
                    // The plan gives a portal it has no way out for its own spot.
                    PlannedStep::Portal { name, exit, sender } => {
                        let lands = (off(exit, at) > 1.0).then_some(*exit);
                        let by = if *sender { By::Person } else { By::Portal };
                        (by(name.clone()), lands)
                    }
                    PlannedStep::Recall { lands, .. } => (By::Spell, *lands),
                    PlannedStep::Item {
                        name,
                        recall,
                        lands,
                    } => {
                        let by = By::Used {
                            name: format!("The {name}"),
                            recall: *recall,
                            item: true,
                        };
                        (by, Some(*lands))
                    }
                    // The wait after a command recall, at where it lands.
                    PlannedStep::Pause(_) => {
                        let command =
                            before.and_then(|(l, at)| Some((l, at, Recall::of_command(l)?)));
                        let by = command.map_or(By::Unknown, |(line, at, recall)| {
                            from = at;
                            By::Used {
                                name: line.to_owned(),
                                recall,
                                item: false,
                            }
                        });
                        (by, Some(*at))
                    }
                    PlannedStep::Chat(line) => {
                        said = Some((line, *at));
                        return None;
                    }
                    PlannedStep::Point => return None,
                };
                Some(Teleport { by, from, lands })
            })
            .collect();
    }

    /// Any other route is no trip.
    pub fn forget(&mut self) {
        self.steps.clear();
        self.at = None;
        self.talked = None;
        self.absent = None;
    }

    /// The person step `next` talks to, and where they stand, while the character at `here` is
    /// near enough to see them.
    fn person(&self, next: Option<usize>, here: Option<Spot>) -> Option<(&str, Spot)> {
        let t = self.steps.get(next?)?.as_ref()?;
        let By::Person(name) = &t.by else {
            return None;
        };
        (off(&here?, &t.from) < PERSON_SEEN).then_some((name, t.from))
    }

    /// The person of the step walked to is where `seen` says, and was talked to and has not sent
    /// the character on yet (`waits`), at `now`: why the trip is to be planned again without them.
    fn person_step(
        &mut self,
        (name, stands): (String, Spot),
        seen: Stands,
        waits: bool,
        now: f64,
    ) -> Option<(String, Option<LeaveOut>)> {
        if !waits {
            self.talked = None;
        }
        if seen == Stands::There {
            self.absent = None;
        }
        let why = if waits {
            let since = *self.talked.get_or_insert(now);
            (now - since > SENDER_WAIT).then(|| {
                format!(
                    "{name} did not send your character on. Their reply in chat may explain why."
                )
            })
        } else if seen != Stands::There {
            let since = *self.absent.get_or_insert(now);
            (seen == Stands::Elsewhere || now - since > PERSON_LATE)
                .then(|| format!("{name} was not found."))
        } else {
            None
        }?;
        Some((why, Some(LeaveOut::Portal(stands))))
    }

    /// The trip walks to step `next` (or has `ended`), the character at `here`, a portal's refusal
    /// `refused` answered this frame: why it is to be planned again, and what to leave out.
    fn look(
        &mut self,
        next: Option<usize>,
        ended: bool,
        here: Option<Spot>,
        refused: Option<&str>,
    ) -> Option<(String, Option<LeaveOut>)> {
        let was = self.at;
        self.at = next.filter(|_| !ended);
        let step = |i: Option<usize>| self.steps.get(i?)?.as_ref();
        if let (Some(why), Some(t)) = (refused, step(next).filter(|_| !ended)) {
            let (By::Portal(name) | By::Person(name)) = &t.by else {
                return None;
            };
            return Some((format!("{name} denied entry. {why}"), None));
        }
        // The step before was left, or the trip ended on it.
        let t = step(was).filter(|_| self.at != was)?;
        let (here, lands) = (here?, t.lands?);
        if off(&here, &lands) <= LANDING_SLACK {
            return None;
        }
        let stayed = off(&here, &t.from) <= LANDING_SLACK;
        Some(match (&t.by, stayed) {
            (By::Portal(name), true) => (
                format!("{name} did not transport your character."),
                Some(LeaveOut::Portal(t.from)),
            ),
            (By::Person(name), true) => (
                format!("{name} did not send your character on."),
                Some(LeaveOut::Portal(t.from)),
            ),
            (By::Portal(name) | By::Person(name) | By::Used { name, .. }, false) => {
                (format!("{name} led to an unexpected destination."), None)
            }
            (By::Used { name, recall, item }, true) => (
                format!("{name} did not work."),
                Some(LeaveOut::Recall {
                    recall: *recall,
                    item: *item,
                }),
            ),
            (By::Spell | By::Unknown, _) => {
                ("The recall led to an unexpected destination.".into(), None)
            }
        })
    }
}

/// How far apart two spots are on the map, metres.
fn off(a: &Spot, b: &Spot) -> f64 {
    pyreal_primitives::num::math::hypot(a.east - b.east, a.north - b.north)
}

fn spot(p: &Position) -> Spot {
    let (east, north, up) = places::global(p);
    Spot {
        east,
        north,
        up,
        cell: Some(p.cell.0),
    }
}

/// The words of a portal's refusal answered this frame.
fn refusal(frame: &HookFrame<'_>) -> Option<String> {
    frame.outcomes.iter().find_map(|o| {
        let (Outcome::WeenieError { code } | Outcome::UseDone { failure: code }) = o else {
            return None;
        };
        PORTAL_REFUSALS.contains(code).then(|| {
            pyreal_client_contract::chat::failure::handle_failure_event(*code, "").map_or_else(
                || "The server rejected the request.".to_owned(),
                |m| m.body.trim_end().to_owned(),
            )
        })
    })
}

impl super::Native {
    /// One frame of watching the trip: stopped, with a line, when it is to be planned again.
    pub(super) fn trip_again_step(&mut self, frame: &HookFrame<'_>, nav: &mut crate::nav::Nav) {
        let on = self.route_edit.to_waypoint
            && self.nav_is_hunts()
            && self.engine.is_on(BotFeature::CombatRoute)
            && self.route_edit.points().len() == self.trip.steps.len();
        if !on {
            self.trip.at = None;
            return;
        }
        let here = frame.places.player().map(|p| spot(&p));
        let refused = refusal(frame);
        let ended = self.hunt.route_finished();
        let next = self.hunt.next_point();
        let again = self.trip.look(next, ended, here, refused.as_deref());
        let again = again.or_else(|| self.trip_person_step(frame, next.filter(|_| !ended), here));
        let Some((why, leave_out)) = again else {
            return;
        };
        match leave_out {
            Some(LeaveOut::Portal(s)) => {
                if let Ok(at) = s.place() {
                    nav.leave_portal_out(at, LEFT_OUT_FOR);
                }
            }
            Some(LeaveOut::Recall { recall, item }) => {
                nav.leave_recall_out(recall, item, RECALL_OUT_FOR);
            }
            None => {}
        }
        self.trip.forget();
        self.trip.again += 1;
        self.trip.why.clone_from(&why);
        self.asks
            .push(super::Ask::Switch(BotFeature::CombatRoute, false));
        self.tell(format!("Navigate: {why} Searching for an alternate route."));
    }

    /// The person the trip's step `next` talks to, watched: that they stand where they are to,
    /// and that they send the character on once talked to.
    fn trip_person_step(
        &mut self,
        frame: &HookFrame<'_>,
        next: Option<usize>,
        here: Option<Spot>,
    ) -> Option<(String, Option<LeaveOut>)> {
        if frame.session.portal_space {
            return None;
        }
        let Some((name, stands)) = self.trip.person(next, here) else {
            (self.trip.talked, self.trip.absent) = (None, None);
            return None;
        };
        let name = name.to_owned();
        let mut seen = Stands::Unseen;
        for (id, w) in frame.world.tables.weenies.iter() {
            if !w.pwd.name.eq_ignore_ascii_case(&name) {
                continue;
            }
            let Some(at) = frame.places.object(id) else {
                continue;
            };
            if off(&spot(&at), &stands) < f64::from(SENDER_STANDS) {
                seen = Stands::There;
                break;
            }
            seen = Stands::Elsewhere;
        }
        let waits = self.hunt.waits_for_portal();
        self.trip
            .person_step((name, stands), seen, waits, frame.local_time)
    }

    /// How many times a trip was stopped to be planned again, and why the last one was.
    #[must_use]
    pub fn nav_trip_again(&self) -> (u32, &str) {
        (self.trip.again, &self.trip.why)
    }
}

#[cfg(test)]
#[path = "trip_again_tests.rs"]
mod tests;
