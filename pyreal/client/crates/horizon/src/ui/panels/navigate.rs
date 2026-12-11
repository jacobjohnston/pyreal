//! Navigate: the place made the waypoint, the way there asked of the journey planner, and the plan
//! opened in RynthSuite's Navigation window as its To Waypoint route, which Hunting a route walks
//! with no file. It is asked from the Map, the Navigation card, its key, `@travel` and To Waypoint
//! in the Navigation window's route list, and by Go To My Corpse, whose route is walked at once.

use pyreal_plugin_api::BotFeature;

use super::automation::{AutomationRequest, CombatRequest};
use super::navigation::NavRequest;
use super::{WindowId, Windows};
use crate::art::Art;
use crate::ui::game::GameState;
use crate::ui::travel::{
    find, navigate_allowed, plan_request, route_of, spot_of, Destination, Pending, PLAN_WAIT,
};
use crate::ui::Outcome;

impl Windows {
    /// Whether Navigate is offered: while RynthSuite's Navigation window is.
    #[must_use]
    pub fn offers_navigate(&self) -> bool {
        self.offers(WindowId::Navigation)
    }

    /// Navigate to `to`: it is made the waypoint, the way there is asked of the planner, and once
    /// it answers the Navigation window opens on To Waypoint. Nothing while Navigate isn't
    /// offered or the world turns it off.
    pub fn navigate(&mut self, to: Destination, state: &GameState, now: f64, out: &mut Outcome) {
        self.navigate_with(to, state, now, out, false);
    }

    /// [`Self::navigate`], and the route walked once made when `start`.
    pub fn navigate_with(
        &mut self,
        to: Destination,
        state: &GameState,
        now: f64,
        out: &mut Outcome,
        start: bool,
    ) {
        let (allowed, spells) = navigate_allowed(state);
        if !self.offers_navigate() || !allowed {
            return;
        }
        let same = self
            .waypoints
            .active
            .as_ref()
            .is_some_and(|w| w.ns == to.ns && w.ew == to.ew);
        if !same {
            self.waypoints.set(crate::ui::waypoint::Waypoint {
                ns: to.ns,
                ew: to.ew,
                name: Some(to.name.clone()),
            });
        }
        let Some(ask) = plan_request(&to, spells) else {
            return;
        };
        out.requests.push(ask);
        self.navigate.walks = start;
        self.navigate.pending = Some(Pending {
            to,
            answers: state.travel.answers,
            asked_at: now,
            start,
        });
    }

    /// Whether a walk Navigate started by itself is planned or under way: Hunting a route on with
    /// no route file or patrol of its own.
    #[must_use]
    pub fn navigate_walking(&self) -> bool {
        if self.navigate.pending.as_ref().is_some_and(|p| p.start) {
            return true;
        }
        let a = &self.automation.view;
        let on = a
            .features
            .get(&BotFeature::CombatRoute)
            .is_some_and(|v| v.on);
        self.navigate.walks && on && a.combat.hunt.route.is_none() && !a.combat.hunt.patrol
    }

    /// Navigate's walk stopped: the plan waited for dropped and Hunting a route turned off.
    pub fn stop_navigate_walk(&mut self) {
        self.navigate.pending = None;
        self.navigate.walks = false;
        self.automation.request(AutomationRequest::Switch {
            feature: BotFeature::CombatRoute,
            on: false,
        });
    }

    /// `@travel`, with what was typed after it: Navigate to the first place it finds, or to the
    /// waypoint when nothing was typed. Answered as a command it does not know while Navigate
    /// isn't offered.
    pub fn travel_command(&mut self, to: &str) -> String {
        if !self.offers_navigate() {
            return pyreal_client_model::cmd::help::UNKNOWN_COMMAND.to_owned();
        }
        if to.trim().is_empty() && self.waypoints.active.is_none() {
            return "Name a place to go to, as @travel Holtburg, or set a waypoint first."
                .to_owned();
        }
        self.navigate.typed = Some(to.trim().to_owned());
        String::new()
    }

    /// Follow Navigate: a typed `@travel` is looked up, and a plan answered is opened in the
    /// Navigation window as a new route, or its reason shown there when there is no way.
    pub fn follow_navigate(&mut self, art: &Art, state: &GameState, now: f64, out: &mut Outcome) {
        if let Some(typed) = self.navigate.typed.take() {
            let to = if typed.is_empty() {
                self.waypoints.active.as_ref().map(|w| Destination {
                    name: w.label(),
                    ns: w.ns,
                    ew: w.ew,
                })
            } else {
                find(&self.world_places(art, state), &typed)
                    .into_iter()
                    .next()
            };
            match to {
                Some(to) => self.navigate(to, state, now, out),
                None => self.navigate_said(format!("No place called {typed} was found."), now),
            }
        }
        let Some(pending) = self.navigate.pending.clone() else {
            return;
        };
        if !state.in_world {
            self.navigate.pending = None;
            return;
        }
        if state.travel.answers == pending.answers {
            if now - pending.asked_at > PLAN_WAIT {
                self.navigate.pending = None;
                let name = &pending.to.name;
                self.navigate_said(format!("No way to {name} was found in time."), now);
            }
            return;
        }
        self.navigate.pending = None;
        let name = pending.to.name;
        let legs = match &state.travel.plan {
            Some(Ok(legs)) => legs,
            Some(Err(why)) => {
                self.navigate_said(format!("No way to {name} was found. {why}"), now);
                return;
            }
            None => return,
        };
        let ground = |p: &pyreal_primitives::Position| super::map::ground_height(art, p);
        let spot = |ns: f64, ew: f64| super::map::position_at(ns, ew).map(|p| spot_of(&p, &ground));
        let here = state.here.and_then(|(ns, ew)| spot(ns, ew));
        let Some(to) = spot(pending.to.ns, pending.to.ew) else {
            return;
        };
        let route = route_of(legs, here, to, &ground);
        let n = route.steps.len();
        let mut said = format!(
            "To {name}: {n} step{} from where you stand. {}",
            if n == 1 { "" } else { "s" },
            if pending.start {
                "Walking it now."
            } else {
                "Start walks it."
            }
        );
        for note in &route.notes {
            said.push(' ');
            said.push_str(note);
        }
        self.navigation.note = None;
        self.open(WindowId::Navigation, now);
        self.automation
            .combat_request(CombatRequest::Nav(NavRequest::NewRoute {
                steps: route.steps,
                said,
                to_waypoint: true,
            }));
        if pending.start {
            self.automation.request(AutomationRequest::Switch {
                feature: BotFeature::CombatRoute,
                on: true,
            });
        }
    }

    /// The Navigation window opened with `line` in its foot.
    fn navigate_said(&mut self, line: String, now: f64) {
        self.navigation.note = Some(line);
        self.open(WindowId::Navigation, now);
    }
}
