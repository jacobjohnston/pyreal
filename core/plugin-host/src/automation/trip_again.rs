//! Navigate's trip planned again when it does not go as planned: a port of RynthNav's
//! `OnPortalRefused`, `LandedWherePlanned` and the give-up of `DriveIntoPortal`
//! (RynthNavPlugin.Ways.cs, .Settle.cs, .PortalAim.cs). A portal that turns the character away or
//! takes it nowhere, and a portal or recall that lands somewhere else, stop the route to the
//! waypoint; Navigate then asks for another way from where the character stands.

use pyreal_client_runtime::frame_hook::{HookFrame, Outcome};
use pyreal_client_runtime::travel::PORTAL_REFUSALS;
use pyreal_plugin_api::BotFeature;
use pyreal_primitives::Position;

use super::route_edit::{PlannedStep, Spot};
use crate::places;

/// A teleport landing this near the planned spot is it, metres (`LandingSlackUnits`).
const LANDING_SLACK: f64 = 120.0;
/// How long a portal that took the character nowhere is left out of the plans, seconds
/// (`RefusedForgetMs`).
const LEFT_OUT_FOR: f64 = 30.0 * 60.0;

/// Where a step of the trip takes the character.
#[derive(Debug, Clone, PartialEq)]
struct Teleport {
    /// The portal's name; `None` for a recall.
    portal: Option<String>,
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
    /// How many times a trip was stopped to be planned again, and why the last one was.
    pub again: u32,
    pub why: String,
}

impl Trip {
    /// The trip along `steps` is taken up.
    pub fn planned(&mut self, steps: &[(PlannedStep, Spot)]) {
        self.at = None;
        self.steps = steps
            .iter()
            .map(|(step, at)| {
                let (portal, lands) = match step {
                    // The plan gives a portal it has no way out for its own spot.
                    PlannedStep::Portal { name, exit } => {
                        (Some(name.clone()), (off(exit, at) > 1.0).then_some(*exit))
                    }
                    PlannedStep::Recall { lands, .. } => (None, *lands),
                    // The wait after a command recall, at where it lands.
                    PlannedStep::Pause(_) => (None, Some(*at)),
                    PlannedStep::Point | PlannedStep::Chat(_) => return None,
                };
                Some(Teleport {
                    portal,
                    from: *at,
                    lands,
                })
            })
            .collect();
    }

    /// Any other route is no trip.
    pub fn forget(&mut self) {
        self.steps.clear();
        self.at = None;
    }

    /// The trip walks to step `next` (or has `ended`), the character at `here`, a portal's refusal
    /// `refused` answered this frame: why it is to be planned again, and the portal to leave out.
    fn look(
        &mut self,
        next: Option<usize>,
        ended: bool,
        here: Option<Spot>,
        refused: Option<&str>,
    ) -> Option<(String, Option<Spot>)> {
        let was = self.at;
        self.at = next.filter(|_| !ended);
        let step = |i: Option<usize>| self.steps.get(i?)?.as_ref();
        if let (Some(why), Some(t)) = (refused, step(next).filter(|_| !ended)) {
            let name = t.portal.as_ref()?;
            return Some((format!("{name} turned you away. {why}"), None));
        }
        // The step before was left, or the trip ended on it.
        let t = step(was).filter(|_| self.at != was)?;
        let (here, lands) = (here?, t.lands?);
        if off(&here, &lands) <= LANDING_SLACK {
            return None;
        }
        let stayed = off(&here, &t.from) <= LANDING_SLACK;
        Some(match (&t.portal, stayed) {
            (Some(name), true) => (format!("{name} did not take you anywhere."), Some(t.from)),
            (Some(name), false) => (
                format!("{name} took you somewhere else than expected."),
                None,
            ),
            (None, _) => ("The recall did not take you where expected.".into(), None),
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
                || "The server refused it.".to_owned(),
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
        let Some((why, leave_out)) = self.trip.look(next, ended, here, refused.as_deref()) else {
            return;
        };
        if let Some(at) = leave_out.and_then(|s| s.place().ok()) {
            nav.leave_portal_out(at, LEFT_OUT_FOR);
        }
        self.trip.forget();
        self.trip.again += 1;
        self.trip.why.clone_from(&why);
        self.asks
            .push(super::Ask::Switch(BotFeature::CombatRoute, false));
        self.tell(format!("Navigate: {why} Looking for another way."));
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
