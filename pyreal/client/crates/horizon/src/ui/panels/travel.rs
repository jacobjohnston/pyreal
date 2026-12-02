//! The Travel window: where to, the plan's steps and the way it is going, with Go, Set Waypoint
//! and Stop. It opens from the Map, the waypoint card, its key and `/travel`, where the window
//! manager places it.

use pyreal_client_contract::UiRequest;

use super::Windows;
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Painter, TextStyle};
use crate::ui::travel::{
    find, travel_allowed, Destination, StepKind, TravelState, Trip, FEATURE, REFUSED, WALK_ONLY_OFF,
};
use crate::ui::Outcome;

/// The Walk only box's caption.
const WALK_ONLY: &str = "Walk only: no fighting, looting or buffing on the way";

/// The text box's id among the window's.
const FIELD: u32 = 1;

impl Windows {
    /// Open the Travel window, on `to` when given: the way there is asked for at once.
    pub fn open_travel(&mut self, to: Option<Destination>, now: f64) {
        if let Some(to) = to {
            self.travel.chosen = Some(to);
            self.travel.typing.clear();
            self.travel.plan_wanted = true;
        }
        self.open(super::WindowId::Travel, now);
    }

    /// `@travel`, with what was typed after it: the Travel window opens, looking for that and
    /// picking the first place it finds. Nothing to say, but while Travel is held back, when it
    /// answers as for a command it does not know.
    pub fn travel_command(&mut self, to: &str, now: f64) -> String {
        if !self.offers(super::WindowId::Travel) {
            return pyreal_client_model::cmd::help::UNKNOWN_COMMAND.to_owned();
        }
        if !to.is_empty() {
            self.travel.typing = to.to_owned();
            self.travel.pick_first = true;
        }
        self.open(super::WindowId::Travel, now);
        String::new()
    }

    /// Ask for trip `go` (a [`UiRequest::TravelGo`]) to `to`. A walk-only trip turns fighting,
    /// looting and buffing off until it ends; a trip that replaces one keeps what that one held.
    pub fn start_trip(
        &mut self,
        to: String,
        go: UiRequest,
        state: &GameState,
        now: f64,
        out: &mut Outcome,
    ) {
        out.requests.push(go);
        let mut held = self.travel.trip.take().map(|t| t.held).unwrap_or_default();
        if self.travel.walk_only {
            for f in WALK_ONLY_OFF {
                let on = self.automation.view.features.get(&f).is_some_and(|v| v.on);
                if on && !held.contains(&f) {
                    self.automation.view.features.entry(f).or_default().on = false;
                    self.automation
                        .request(super::automation::AutomationRequest::Switch {
                            feature: f,
                            on: false,
                        });
                    held.push(f);
                }
            }
        }
        self.travel.trip = Some(Trip {
            to,
            asked_at: now,
            finished_before: state.travel.finished,
            seen_going: false,
            held,
        });
    }

    /// Follow the trip asked for: once it is over, the switches it turned off go back on.
    pub fn follow_trip(&mut self, t: &TravelState, in_world: bool, now: f64) {
        let Some(trip) = self.travel.trip.as_mut() else {
            return;
        };
        trip.seen_going |= t.going;
        if in_world && !trip.over(t, now) {
            return;
        }
        let Some(trip) = self.travel.trip.take() else {
            return;
        };
        for f in trip.held {
            let view = self.automation.view.features.entry(f).or_default();
            if !view.on {
                view.on = true;
                self.automation
                    .request(super::automation::AutomationRequest::Switch {
                        feature: f,
                        on: true,
                    });
            }
        }
    }

    /// A tooltip of Travel's, kept for tests.
    pub(crate) fn travel_tip(&mut self, title: &str, line: &str) {
        self.travel.texts.push(title.to_owned());
        self.travel.texts.push(line.to_owned());
        self.tip = Some((title.to_owned(), vec![line.to_owned()]));
    }

    pub(super) fn travel_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let text = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let heading = TextStyle::new(Family::Heading, 20.0, 0xFFF3_D36C).edge(0xFF00_0000);
        let x = body.x + 12.0 * k;
        let w = body.w - 24.0 * k;
        let mut y = body.y + 8.0 * k;
        let (allowed, spells) = travel_allowed(state);
        if !allowed {
            let mut why = REFUSED.to_owned();
            if let Some(note) = state.feature_refusal(FEATURE).and_then(|_| {
                state
                    .world_policy
                    .notes
                    .as_deref()
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .map(str::to_owned)
            }) {
                why.push(' ');
                why.push_str(&note);
            }
            for line in p.wrap(&dim, &why, w) {
                p.text(&dim, x, y, &line);
                self.travel.texts.push(line.clone());
                y += 18.0 * k;
            }
            return;
        }
        let places = self.world_places(p.art, state);
        let mut said: Vec<String> = Vec::new();
        p.text(&text, x, y, "Where to?");
        self.travel.texts.push("Where to?".into());
        y += 22.0 * k;
        let field = Rect::new(x, y, w, 26.0 * k);
        let travel = &mut self.travel;
        let entered = kit::text_box(p, ctx, field, &mut travel.typing, &mut travel.focus, FIELD);
        if travel.typing.is_empty() && travel.focus != FIELD {
            p.text(
                &dim,
                field.x + 8.0 * k,
                field.y + 5.0 * k,
                "A town, a place or coordinates",
            );
        }
        y += 32.0 * k;
        let mut chose: Option<Destination> = None;
        let found = find(&places, &travel.typing);
        if entered || std::mem::take(&mut travel.pick_first) {
            chose = found.first().cloned();
        }
        for d in &found {
            let r = Rect::new(x, y, w, 24.0 * k);
            let over = ctx.over(&r);
            if over {
                p.fill(r, 0x40A0_7C48);
            }
            p.text(&text, r.x + 8.0 * k, r.y + 3.0 * k, &d.name);
            if over && ctx.input.clicked(&r) {
                chose = Some(d.clone());
            }
            y += 26.0 * k;
        }
        let mut replan = std::mem::take(&mut travel.plan_wanted);
        if let Some(d) = chose {
            travel.chosen = Some(d);
            travel.typing.clear();
            travel.focus = 0;
            replan = true;
        }
        let Some(dest) = travel.chosen.clone() else {
            if found.is_empty() {
                p.text(&dim, x, y, "Type where you want to go, then pick it.");
                self.travel
                    .texts
                    .push("Type where you want to go, then pick it.".into());
            }
            return;
        };
        y += 4.0 * k;
        p.text(&heading, x, y, &format!("To {}", dest.name));
        travel.texts.push(format!("To {}", dest.name));
        y += 30.0 * k;
        for (i, (caption, on)) in [
            ("Use Portals", &mut travel.portals),
            ("Use Recalls", &mut travel.recalls),
        ]
        .into_iter()
        .enumerate()
        {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: two boxes.
            let r = Rect::new(x + i as f32 * 150.0 * k, y, 140.0 * k, 24.0 * k);
            said.push(caption.to_owned());
            if let Some(now) = kit::check_row(p, ctx, r, *on, &text, caption) {
                *on = now;
                replan = true;
            }
        }
        y += 30.0 * k;
        let r = Rect::new(x, y, w, 24.0 * k);
        said.push(WALK_ONLY.to_owned());
        if let Some(now) = kit::check_row(p, ctx, r, travel.walk_only, &dim, WALK_ONLY) {
            travel.walk_only = now;
        }
        y += 34.0 * k;
        let ask = |go: bool| {
            let target = crate::ui::panels::map::position_at(dest.ns, dest.ew)?;
            let (portals, recalls) = (travel.portals, travel.recalls);
            Some(if go {
                UiRequest::TravelGo {
                    target,
                    portals,
                    recalls,
                    spells,
                }
            } else {
                UiRequest::TravelPlan {
                    target,
                    portals,
                    recalls,
                    spells,
                }
            })
        };
        if replan && !state.travel.going {
            if let Some(r) = ask(false) {
                out.requests.push(r);
            }
        }
        // The plan.
        let t = &state.travel;
        if replan || t.planning {
            p.text(&dim, x, y, "Finding the way.");
            y += 22.0 * k;
        } else if !t.steps.is_empty() {
            let minutes = (t.seconds / 60.0).round().max(1.0);
            let steps = t.steps.len();
            let words = if steps == 1 {
                "1 step".to_owned()
            } else {
                format!("{steps} steps")
            };
            let about = if minutes <= 1.0 {
                "about a minute".to_owned()
            } else {
                format!("about {minutes} minutes")
            };
            p.text(&heading, x, y, &format!("{words}, {about}"));
            said.push(format!("{words}, {about}"));
            y += 28.0 * k;
            let foot = body.bottom() - 70.0 * k;
            for (i, s) in t.steps.iter().enumerate() {
                let h = if s.detail.is_some() { 44.0 } else { 28.0 } * k;
                if y + h > foot {
                    p.text(&dim, x, y, &format!("And {} more.", steps - i));
                    y += 20.0 * k;
                    break;
                }
                let r = Rect::new(x, y, w, h);
                let now = t.going && t.step == i;
                p.fill(r, if now { 0x50A0_7C48 } else { 0x3000_0000 });
                let colour = match s.kind {
                    StepKind::Walk => 0xFFF3_D36C,
                    StepKind::Door => 0xFFE0_9050,
                    StepKind::Portal => 0xFFD0_90FF,
                    StepKind::Recall => 0xFFE8_B040,
                    StepKind::HandBack => 0xFF90_D0FF,
                };
                p.fill(Rect::new(r.x, r.y, 3.0 * k, r.h), colour);
                let num = TextStyle::new(Family::Numerals, 14.0, colour).edge(0xFF00_0000);
                p.text(&num, r.x + 10.0 * k, r.y + 5.0 * k, &(i + 1).to_string());
                let line = p.fit(&text, &s.text, w - 40.0 * k);
                p.text(&text, r.x + 30.0 * k, r.y + 4.0 * k, &line);
                said.push(s.text.clone());
                if let Some(d) = &s.detail {
                    let line = p.fit(&dim, d, w - 40.0 * k);
                    p.text(&dim, r.x + 30.0 * k, r.y + 24.0 * k, &line);
                    said.push(d.clone());
                }
                y += h + 4.0 * k;
            }
        }
        if let Some(ended) = &t.ended {
            p.text(&dim, x, y, ended);
            said.push(ended.clone());
        }
        // Go, the waypoint, and Stop.
        let row = body.bottom() - 40.0 * k;
        let bw = (w - 16.0 * k) / 3.0;
        let go_at = Rect::new(x, row, bw, 28.0 * k);
        let go = kit::button(p, ctx, go_at, "Go", !t.going)
            .then(|| ask(true))
            .flatten();
        self.travel.controls.push(("Go".into(), go_at));
        let set = Rect::new(x + bw + 8.0 * k, row, bw, 28.0 * k);
        self.travel.controls.push(("Set Waypoint".into(), set));
        if kit::button(p, ctx, set, "Set Waypoint", true) {
            let (ns, ew) = t.first.unwrap_or((dest.ns, dest.ew));
            out.waypoint_to = Some((ns, ew));
        }
        let stop = Rect::new(x + 2.0 * (bw + 8.0 * k), row, bw, 28.0 * k);
        self.travel.controls.push(("Stop".into(), stop));
        if kit::button_danger(p, ctx, stop, "Stop", t.going) {
            out.requests.push(UiRequest::TravelStop);
        }
        self.travel.texts.extend(said);
        if let Some(go) = go {
            self.start_trip(dest.name, go, state, ctx.time, out);
        }
    }
}
