//! The Navigation card under the radar: the route automation walks or records, with the step walked
//! to, the way to it on a compass, the step after it and how far is left, and the waypoint followed,
//! with Navigate (while RynthSuite is on), and End Navigation while a route is walked or Clear
//! Waypoint while only the waypoint is followed. A HUD layout element of its own ("waypoint"); the trackers
//! under the radar stand under it while it is at its own place.

use super::Hud;
use crate::art::Family;
use crate::draw::{Rect, WHITE};
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::panels::Windows;
use crate::ui::travel::{Destination, REFUSED};
use crate::ui::waypoint::distance_text;
use crate::ui::Outcome;
use pyreal_client_model::cmd::waypoint::place_text;

/// What the card and the HUD Layout window call it.
pub const TITLE: &str = "Navigation";
/// The card's width, its height with a waypoint alone and both rows of buttons, and how far down
/// the screen it stands, in layout units.
pub const WIDTH: f32 = 250.0;
pub const HEIGHT: f32 = 150.0;
pub const TOP: f32 = 272.0;
/// The card's buttons, top to bottom.
pub const NAVIGATE: &str = crate::ui::travel::NAVIGATE;
pub const END: &str = "End Navigation";
pub const CLEAR: &str = "Clear Waypoint";
/// A button: its label, whether it can be pressed, and why not.
type Button = (&'static str, bool, Option<&'static str>);

/// The compass's size beside the route's lines, and beside a waypoint alone, in layout units.
const COMPASS: f32 = 56.0;
const SMALL_COMPASS: f32 = 40.0;
/// The compass's ring: its picture's key and side, and the gold it is drawn in.
const RING_KEY: &str = "navigation.compass-ring";
const RING_SIDE: u32 = 128;
const RING_GOLD: u32 = 0xFFC8_A468;

/// A thin white circle a little inside its picture's edge, tinted where it is drawn.
fn ring_image() -> crate::art::Image {
    let side = RING_SIDE as usize;
    let mut bgra = vec![0; side * side * 4];
    #[allow(clippy::cast_precision_loss)] // LINT-OK: within the picture's few pixels.
    let half = side as f32 / 2.0;
    let (radius, width) = (half - 4.0, 2.2);
    for (i, px) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: within the picture's few pixels.
        let (x, y) = (
            (i % side) as f32 + 0.5 - half,
            (i / side) as f32 + 0.5 - half,
        );
        let off = ((x * x + y * y).sqrt() - radius).abs();
        let a = (width - off + 0.5).clamp(0.0, 1.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: a coverage in 0..1 scaled to a byte.
        px.copy_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
    }
    crate::art::Image {
        width: RING_SIDE,
        height: RING_SIDE,
        bgra,
    }
}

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

/// The card's height for a route's `lines`, a waypoint with or without the row of Navigate, and
/// End Navigation at the foot, in layout units.
fn height(lines: Option<usize>, waypoint: Option<bool>) -> f32 {
    #[allow(clippy::cast_precision_loss)] // LINT-OK: a handful of lines.
    let route = lines.map_or(0.0, |n| 20.0 + n as f32 * 18.0 + 6.0);
    let both = if lines.is_some() && waypoint.is_some() {
        10.0
    } else {
        0.0
    };
    let wp = match waypoint {
        Some(true) => 46.0 + 32.0,
        Some(false) => 46.0,
        None => 6.0,
    };
    36.0 + route + both + wp + 26.0 + 10.0
}

/// A compass on the radar's dark face: a single ring with north marked, turned with the character
/// as the radar turns, its chevron pointing `bearing` (radians clockwise from north) from facing
/// `heading` (degrees).
fn compass(p: &mut Painter<'_>, c: Rect, heading: f32, bearing: Option<f32>) {
    let k = p.scale;
    let centre = (c.x + c.w / 2.0, c.y + c.h / 2.0);
    if let Some(mask) = p.piece("minimap.mask") {
        p.sprite(&mask, c, 0x9020_2A34);
    } else {
        p.fill(c.inset(c.w * 0.1), 0x7028_3848);
    }
    if let Some(ring) = p.art.cached(RING_KEY, || Some(ring_image())) {
        p.sprite(&ring, c, RING_GOLD);
    }
    // North on the ring, set in the radar's letters over a dark edge.
    let a = (-heading).to_radians();
    #[allow(clippy::cast_precision_loss)] // LINT-OK: the ring's picture is a few pixels.
    let rr = c.w / 2.0 * (1.0 - 4.0 / (RING_SIDE as f32 / 2.0));
    let (lx, ly) = (
        centre.0 + pyreal_primitives::num::math::sinf(a) * rr,
        centre.1 - pyreal_primitives::num::math::cosf(a) * rr,
    );
    let style = TextStyle::new(Family::Heading, 13.0, 0xFFF5_EBD2).edge(0xFF14_120E);
    let lr = Rect::new(lx - 8.0 * k, ly - 8.0 * k, 16.0 * k, 16.0 * k);
    // A dark disc under the letter, so the ring runs behind it.
    match p.piece("minimap.mask") {
        Some(disc) => p.sprite(&disc, lr.inset(0.5 * k), 0xFF20_2A34),
        None => p.fill(lr.inset(3.0 * k), 0xFF20_2A34),
    }
    p.text_in(&style, lr, Align::Centre, "N");
    let Some(bearing) = bearing else { return };
    let a = bearing - heading.to_radians();
    let (sin, cos) = (
        pyreal_primitives::num::math::sinf(a),
        pyreal_primitives::num::math::cosf(a),
    );
    // The radar's waypoint chevron, out from the middle the way to the step.
    let out = c.w * 0.12;
    let (x, y) = (centre.0 + sin * out, centre.1 - cos * out);
    if let Some(chevron) = p.piece("target.marker") {
        let mh = c.h * 0.42;
        let mw = mh * chevron.w / chevron.h.max(1.0);
        // The chevron points down in its picture: turned half round, it points out.
        p.sprite_turned(
            &chevron,
            Rect::new(x - mw / 2.0, y - mh / 2.0, mw, mh),
            WHITE,
            a + std::f32::consts::PI,
        );
    } else if let Some(arrow) = p.art.cached(crate::ui::waypoint::ARROW_KEY, || {
        Some(crate::ui::waypoint::arrow_image())
    }) {
        let s = c.h * 0.4;
        p.sprite_turned(&arrow, Rect::new(x - s / 2.0, y - s / 2.0, s, s), WHITE, a);
    }
}

impl Hud {
    /// The card, while a route is walked or recorded or a waypoint followed; its place while the
    /// HUD is laid out. Its bottom, at its own place, is where the trackers under the radar start.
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
        let at = card_rect(k, p.screen);
        let text = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let route = self.nav_card.clone();
        let waypoint = windows.waypoints.active.clone();
        if route.is_none() && waypoint.is_none() {
            if editing {
                crate::ui::layout::stand_in(p, at);
                windows.waypoint_card_bottom = Some(at.bottom());
            }
            return;
        }
        let lines = route.as_ref().map(|c| {
            1 + usize::from(c.place.is_some())
                + usize::from(c.next.is_some())
                + usize::from(c.left.is_some())
        });
        // Navigate on a row of its own over End Navigation.
        let row = waypoint.as_ref().map(|_| windows.offers_navigate());
        let r = Rect::new(at.x, at.y, at.w, height(lines, row) * k);
        windows.waypoint_card_bottom = Some(r.bottom());
        kit::card(p, r);
        if ctx.over(&r) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
        let inner = r.w - 24.0 * k;
        crate::ui::panels::tracker::card_title(p, ctx, r, TITLE);
        // The compass points where the radar's arrow and the ring round the character do.
        let aim = crate::ui::waypoint::target(route.as_ref(), state, waypoint.as_ref())
            .map(|(bearing, _)| bearing);
        let mut y = r.y + 36.0 * k;
        if let Some(c) = &route {
            // The route's lines beside the compass.
            let side = COMPASS * k;
            let wide = inner - side - 8.0 * k;
            let name = p.fit(&text, &c.route, wide);
            p.text(&text, r.x + 12.0 * k, y, &name);
            y += 20.0 * k;
            let said = [
                Some(&c.step),
                c.place.as_ref(),
                c.next.as_ref(),
                c.left.as_ref(),
            ];
            for line in said.into_iter().flatten() {
                let line = p.fit(&dim, line, wide);
                p.text(&dim, r.x + 12.0 * k, y, &line);
                y += 18.0 * k;
            }
            let ring = Rect::new(r.right() - 12.0 * k - side, r.y + 40.0 * k, side, side);
            compass(p, ring, state.heading, aim);
            y += 6.0 * k;
            if waypoint.is_some() {
                crate::ui::panels::tracker::fading_rule(
                    p,
                    r.x + 8.0 * k,
                    y + 2.0 * k,
                    r.w - 16.0 * k,
                    crate::ui::panels::tracker::RULE,
                );
                y += 10.0 * k;
            }
        }
        let mut placed: Vec<(Button, Rect)> = Vec::new();
        let gap = 6.0 * k;
        let margin = 20.0 * k;
        // A row of buttons centred on the card at `row_y`.
        let mut centred = |p: &mut Painter<'_>, row: Vec<Button>, row_y: f32| {
            let widths: Vec<f32> = row
                .iter()
                .map(|b| kit::button_label_width(p, b.0) + margin)
                .collect();
            #[allow(clippy::cast_precision_loss)] // LINT-OK: two buttons.
            let total = widths.iter().sum::<f32>() + gap * (row.len() as f32 - 1.0);
            let mut x = r.x + (r.w - total) / 2.0;
            for (button, w) in row.into_iter().zip(widths) {
                placed.push((button, Rect::new(x, row_y, w, 26.0 * k)));
                x += w + gap;
            }
        };
        let end_y = if let Some(w) = &waypoint {
            // A waypoint alone has the compass beside its two lines.
            let wide = if route.is_none() {
                let side = SMALL_COMPASS * k;
                let ring = Rect::new(r.right() - 12.0 * k - side, y + 2.0 * k, side, side);
                compass(p, ring, state.heading, aim);
                inner - side - 8.0 * k
            } else {
                inner
            };
            let name = p.fit(&text, &w.label(), wide);
            p.text(&text, r.x + 12.0 * k, y, &name);
            let way = state.here.map(|here| w.way_from(here));
            let place = place_text(w.ns, w.ew);
            let line = match (&w.name, way) {
                (Some(_), Some((_, m))) => format!("{place}. {} away.", distance_text(m)),
                (None, Some((_, m))) => format!("{} away.", distance_text(m)),
                (Some(_), None) => format!("{place}."),
                (None, None) => String::new(),
            };
            let line = p.fit(&dim, &line, wide);
            p.text(&dim, r.x + 12.0 * k, y + 20.0 * k, &line);
            windows.navigate.texts.extend([name, line]);
            let words = Rect::new(r.x, y - 4.0 * k, r.w, 40.0 * k);
            if ctx.over(&words) {
                let mut lines = vec![crate::ui::waypoint::set_text(w)];
                if let Some((_, metres)) = way {
                    lines.push(format!("{} away.", distance_text(metres)));
                }
                self.tip("Waypoint", lines);
            }
            // Navigate centred on a row; greyed when the world turns it off.
            let mut row: Vec<Button> = Vec::new();
            if windows.offers_navigate() {
                let ok = crate::ui::travel::navigate_allowed(state).0;
                row.push((NAVIGATE, ok, (!ok).then_some(REFUSED)));
            }
            if row.is_empty() {
                y + 46.0 * k
            } else {
                centred(p, row, y + 46.0 * k);
                y + 78.0 * k
            }
        } else {
            y + 6.0 * k
        };
        // At the foot, End Navigation stops what automation walks and keeps the waypoint; Clear
        // Waypoint, with nothing walked, clears the waypoint.
        let walking = route.is_some() || windows.navigating();
        centred(
            p,
            vec![(if walking { END } else { CLEAR }, true, None)],
            end_y,
        );
        for ((label, enabled, why), b) in placed {
            windows.navigate.controls.push((label.to_owned(), b));
            windows.navigate.texts.push(label.to_owned());
            if let (Some(why), true) = (why, ctx.over(&b)) {
                windows.navigate.texts.push(why.to_owned());
                self.tip(label, vec![why.to_owned()]);
            }
            if !kit::button(p, ctx, b, label, enabled) {
                continue;
            }
            match (label, &waypoint) {
                (NAVIGATE, Some(w)) => windows.navigate(
                    Destination {
                        name: w.label(),
                        ns: w.ns,
                        ew: w.ew,
                    },
                    state,
                    ctx.time,
                    out,
                ),
                (CLEAR, _) => windows.waypoints.clear(),
                _ => windows.end_navigation(),
            }
        }
    }
}
