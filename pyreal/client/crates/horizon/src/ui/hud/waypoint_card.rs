//! The waypoint card under the radar while a waypoint is followed: its name and how far it is,
//! with Travel, Walk There and Clear. A HUD layout element of its own ("waypoint"); the trackers
//! under the radar stand under it while it is at its own place.

use super::Hud;
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Painter, TextStyle};
use crate::ui::panels::Windows;
use crate::ui::travel::{walk_allowed, walk_to, Destination, REFUSED};
use crate::ui::waypoint::distance_text;
use crate::ui::Outcome;
use pyreal_client_model::cmd::waypoint::place_text;

/// The card's width and height, and how far down the screen it stands, in layout units.
pub const WIDTH: f32 = 250.0;
pub const HEIGHT: f32 = 100.0;
pub const TOP: f32 = 272.0;
/// The card's buttons, left to right.
pub const TRAVEL: &str = "Travel";
pub const WALK_THERE: &str = "Walk There";
pub const CLEAR: &str = "Clear";

/// Where the card stands unless the HUD layout moves it: under the radar, at the trackers' edge.
#[must_use]
pub fn card_rect(scale: f32, screen: (f32, f32)) -> Rect {
    Rect::new(
        screen.0 - (26.0 + WIDTH) * scale,
        TOP * scale,
        WIDTH * scale,
        HEIGHT * scale,
    )
}

impl Hud {
    /// The card, while a waypoint is followed; a sample while the HUD is laid out. Its bottom, at
    /// its own place, is where the trackers under the radar start.
    pub(super) fn waypoint_card(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        windows: &mut Windows,
        editing: bool,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let r = card_rect(k, p.screen);
        let heading =
            TextStyle::new(Family::Body, 12.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let text = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let Some(w) = windows.waypoints.active.clone() else {
            if editing {
                kit::plain_ground(p, r);
                p.text(&heading, r.x + 10.0 * k, r.y + 4.0 * k, "Waypoint");
                p.text(
                    &dim,
                    r.x + 10.0 * k,
                    r.y + 26.0 * k,
                    "Shows while a waypoint is set.",
                );
                windows.waypoint_card_bottom = Some(r.bottom());
            }
            return;
        };
        windows.waypoint_card_bottom = Some(r.bottom());
        kit::plain_ground(p, r);
        if ctx.over(&r) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
        let inner = r.w - 20.0 * k;
        p.text(&heading, r.x + 10.0 * k, r.y + 4.0 * k, "Waypoint");
        let name = p.fit(&text, &w.label(), inner);
        p.text(&text, r.x + 10.0 * k, r.y + 22.0 * k, &name);
        let way = state.here.map(|here| w.way_from(here));
        let place = place_text(w.ns, w.ew);
        let line = match (&w.name, way) {
            (Some(_), Some((_, m))) => format!("{place}. {} away.", distance_text(m)),
            (None, Some((_, m))) => format!("{} away.", distance_text(m)),
            (Some(_), None) => format!("{place}."),
            (None, None) => String::new(),
        };
        let line = p.fit(&dim, &line, inner);
        p.text(&dim, r.x + 10.0 * k, r.y + 42.0 * k, &line);
        let travel = &mut windows.travel;
        travel.texts.extend([name, line]);
        let words = Rect::new(r.x, r.y, r.w, 60.0 * k);
        if ctx.over(&words) {
            let mut lines = vec![crate::ui::waypoint::set_text(&w)];
            if let Some((_, metres)) = way {
                lines.push(format!("{} away.", distance_text(metres)));
            }
            self.tip("Waypoint", lines);
        }
        // Travel, Walk There and Clear; a feature the world turns off is greyed.
        let outdoors = !state.in_dungeon && state.explore.is_none();
        let mut buttons: Vec<(&str, bool, Option<&str>)> = Vec::new();
        if travel.enabled {
            let ok = crate::ui::travel::travel_allowed(state).0;
            buttons.push((TRAVEL, ok, (!ok).then_some(REFUSED)));
        }
        if self.walk_to.enabled {
            let ok = walk_allowed(state);
            let why = if !ok {
                Some(REFUSED)
            } else if !outdoors {
                Some("You can walk to a waypoint only from outdoors.")
            } else {
                None
            };
            buttons.push((WALK_THERE, ok && outdoors, why));
        }
        buttons.push((CLEAR, true, None));
        // Each button as wide as its label and an even margin, narrowed to fit the card.
        let gap = 6.0 * k;
        #[allow(clippy::cast_precision_loss)] // LINT-OK: three buttons.
        let n = buttons.len() as f32;
        let labels: f32 = buttons
            .iter()
            .map(|(l, _, _)| kit::button_label_width(p, l))
            .sum();
        let margin = ((inner - gap * (n - 1.0) - labels) / n).clamp(4.0 * k, 24.0 * k);
        let mut x = r.x + 10.0 * k;
        let y = r.y + 64.0 * k;
        for (label, enabled, why) in buttons {
            let bw = kit::button_label_width(p, label) + margin;
            let b = Rect::new(x, y, bw, 26.0 * k);
            x += bw + gap;
            windows.travel.controls.push((label.to_owned(), b));
            windows.travel.texts.push(label.to_owned());
            if let (Some(why), true) = (why, ctx.over(&b)) {
                windows.travel.texts.push(why.to_owned());
                self.tip(label, vec![why.to_owned()]);
            }
            if !kit::button(p, ctx, b, label, enabled) {
                continue;
            }
            match label {
                TRAVEL => windows.open_travel(
                    Some(Destination {
                        name: w.label(),
                        ns: w.ns,
                        ew: w.ew,
                    }),
                    ctx.time,
                ),
                WALK_THERE => {
                    if let Some(go) = walk_to(w.ns, w.ew) {
                        windows.start_trip(w.label(), go, state, ctx.time, out);
                    }
                }
                _ => windows.waypoints.clear(),
            }
        }
    }
}
