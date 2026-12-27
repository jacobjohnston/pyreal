//! Navigate: the place made the waypoint, the way there asked of the journey planner, and the plan
//! opened in RynthSuite's Navigation window as its To Waypoint route, which Hunting a route walks
//! with no file. It is asked from the Map, the Navigation card, its key, `@travel` and To Waypoint
//! in the Navigation window's route list, and by Go To My Corpse, whose route is walked at once.
//! A place's button is [`Windows::navigate_button`], and its press [`Windows::navigate_pressed`].

use pyreal_plugin_api::BotFeature;

use super::automation::{AutomationRequest, CombatRequest};
use super::navigation::NavRequest;
use super::{WindowId, Windows};
use crate::art::Art;
use crate::ui::game::GameState;
use crate::ui::travel::{
    find, navigate_allowed, plan_request, route_of, spot_of, Destination, NavigateButton, Pending,
    MAX_REPLANS, NAVIGATE, NAVIGATE_SAYS, NAVIGATION, NAVIGATION_SAYS, PLAN_WAIT, REFUSED,
};
use crate::ui::Outcome;
use pyreal_primitives::Position;

/// How near a place on a list is to a spot for it to stand there, metres.
const SAME_SPOT: f64 = 2.0;

impl Windows {
    /// Whether Navigate is offered: while RynthSuite's Navigation window is.
    #[must_use]
    pub fn offers_navigate(&self) -> bool {
        self.offers(WindowId::Navigation)
    }

    /// Whether the character is on the way to `to`: the route there is walked, paused or waiting at
    /// a portal, or is planned and will be walked with no press of Start.
    #[must_use]
    pub fn navigating_to(&self, to: &Destination) -> bool {
        let a = &self.automation.view;
        let hunt = &a.combat.hunt;
        let on = a
            .features
            .get(&BotFeature::CombatRoute)
            .is_some_and(|v| v.on);
        let n = &self.navigate;
        let walked = n
            .journey
            .as_ref()
            .filter(|_| on && hunt.to_waypoint)
            .is_some_and(|j| j.is_same_place(to));
        let planned = n
            .pending
            .as_ref()
            .filter(|p| p.start || (on && hunt.meta_says.is_none()))
            .is_some_and(|p| p.to.is_same_place(to));
        walked || planned
    }

    /// The button or menu row Navigate has for `to`: Navigation while the character is on the way
    /// there, else Navigate, greyed where the world turns it off. `None` while it isn't offered.
    #[must_use]
    pub fn navigate_button(&self, to: &Destination, state: &GameState) -> Option<NavigateButton> {
        if !self.offers_navigate() {
            return None;
        }
        Some(if self.navigating_to(to) {
            NavigateButton {
                label: NAVIGATION,
                enabled: true,
                says: NAVIGATION_SAYS,
            }
        } else {
            let enabled = navigate_allowed(state).0;
            NavigateButton {
                label: NAVIGATE,
                enabled,
                says: if enabled { NAVIGATE_SAYS } else { REFUSED },
            }
        })
    }

    /// [`Self::navigate_button`] pressed: the Navigation window opened on the journey under way to
    /// `to`, which goes on as it was, else [`Self::navigate`].
    pub fn navigate_pressed(
        &mut self,
        to: Destination,
        state: &GameState,
        now: f64,
        out: &mut Outcome,
    ) {
        if self.navigating_to(&to) {
            self.navigation.note = None;
            self.open(WindowId::Navigation, now);
        } else {
            self.navigate(to, state, now, out);
        }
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
        let Some(ask) = plan_request(&to, self.stands_at(&to), spells) else {
            return;
        };
        out.requests.push(ask);
        self.navigate.walks = start;
        self.navigate.replans = 0;
        self.navigate.pending = Some(Pending {
            to,
            answers: state.travel.answers,
            asked_at: now,
            start,
        });
    }

    /// Where `to` stands, in its cell and at its height, when it is a corpse marked on the land
    /// or one of the world's places: the one of its name, else the nearest.
    fn stands_at(&self, to: &Destination) -> Option<Position> {
        let off = |ns: f64, ew: f64| {
            pyreal_primitives::num::math::hypot(ns - to.ns, ew - to.ew)
                * crate::ui::waypoint::METRES_PER_UNIT
        };
        let marker = &self.waypoints.corpse;
        let corpses = marker.record().into_iter();
        for c in corpses.chain(marker.shown().rev().map(|m| m.corpse)) {
            if let (false, Some(cell), Some(z)) = (c.in_dungeon, c.cell, c.z) {
                if off(c.ns, c.ew) <= SAME_SPOT {
                    let (x, y) = super::map::local_in(cell, c.ns, c.ew);
                    return Some(Position::new(
                        pyreal_primitives::CellId(cell),
                        pyreal_primitives::Frame::new(
                            pyreal_primitives::Vec3::new(x, y, z),
                            pyreal_primitives::Quat::IDENTITY,
                        ),
                    ));
                }
            }
        }
        self.map_view
            .places_read()
            .iter()
            .filter_map(|p| Some((p, off(p.ns, p.ew), p.at?)))
            .filter(|(_, off, _)| *off <= SAME_SPOT)
            .min_by(|(a, x, _), (b, y, _)| {
                let other = |p: &super::map::Place| !p.name.eq_ignore_ascii_case(&to.name);
                other(a).cmp(&other(b)).then(x.total_cmp(y))
            })
            .map(|(_, _, at)| at)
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

    /// `@travel`, with what was typed after it: Navigate pressed for the first place it finds, or
    /// for the waypoint when nothing was typed. Answered as a command it does not know while
    /// Navigate isn't offered.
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

    /// The trip was stopped by a portal that refused the character or a landing far off: another
    /// way is planned from here and walked, [`MAX_REPLANS`] times at most (RynthNav's
    /// `ReplanTrip`).
    fn trip_again(&mut self, state: &GameState, now: f64, out: &mut Outcome) {
        let again = self.automation.view.combat.hunt.trip_again.0;
        if std::mem::replace(&mut self.navigate.seen_again, again) >= again {
            return;
        }
        let Some(to) = self.navigate.journey.clone() else {
            return;
        };
        let (walks, replans) = (self.navigate.walks, self.navigate.replans);
        if replans >= MAX_REPLANS {
            let why = &self.automation.view.combat.hunt.trip_again.1;
            let said = format!(
                "Navigation stopped. {why} The route has already been recalculated {MAX_REPLANS} times."
            );
            self.navigate_said(said, now);
            return;
        }
        self.navigate_with(to, state, now, out, true);
        self.navigate.walks = walks;
        self.navigate.replans = replans + 1;
    }

    /// Follow Navigate: a typed `@travel` is looked up, and a plan answered is opened in the
    /// Navigation window as a new route, or its reason shown there when there is no way.
    pub fn follow_navigate(&mut self, art: &Art, state: &GameState, now: f64, out: &mut Outcome) {
        if std::mem::take(&mut self.navigate.replan) {
            if let Some(to) = self.waypoints.active.as_ref().map(Destination::from) {
                self.navigate(to, state, now, out);
            }
        }
        if let Some(typed) = self.navigate.typed.take() {
            let to = if typed.is_empty() {
                self.waypoints.active.as_ref().map(Destination::from)
            } else {
                find(&self.world_places(art, state), &typed)
                    .into_iter()
                    .next()
            };
            match to {
                Some(to) => self.navigate_pressed(to, state, now, out),
                None => self.navigate_said(format!("No place called {typed} was found."), now),
            }
        }
        self.trip_again(state, now, out);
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
                self.navigate_said(format!("Timed out finding a route to {name}."), now);
            }
            return;
        }
        self.navigate.pending = None;
        let name = &pending.to.name;
        let legs = match &state.travel.plan {
            Some(Ok(legs)) => legs,
            Some(Err(why)) => {
                let mut said = format!("No route to {name}. {why}");
                // Planned again: what stopped the trip says more than what is left without it.
                if self.navigate.replans > 0 {
                    let stopped = &self.automation.view.combat.hunt.trip_again.1;
                    said = format!("{stopped} {said}");
                }
                self.navigate_said(said, now);
                return;
            }
            None => return,
        };
        let ground = |p: &pyreal_primitives::Position| super::map::ground_height(art, p);
        let spot = |ns: f64, ew: f64| super::map::position_at(ns, ew).map(|p| spot_of(&p, &ground));
        let here = state.here.and_then(|(ns, ew)| spot(ns, ew));
        let planned = state.travel.to.as_ref().map(|p| spot_of(p, &ground));
        let Some(to) = planned.or_else(|| spot(pending.to.ns, pending.to.ew)) else {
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
        self.navigate.journey = Some(pending.to);
        if self.navigate.replans == 0 {
            self.open(WindowId::Navigation, now);
        } else {
            let why = &self.automation.view.combat.hunt.trip_again.1;
            said = format!("{why} {said}");
        }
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
