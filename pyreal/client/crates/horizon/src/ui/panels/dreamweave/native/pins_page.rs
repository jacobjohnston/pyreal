//! The Quests page's Map Pins: DreamWeave's five pins, each with where it is, its directions and
//! its buttons, and the buttons that set a new one.

use pyreal_client_contract::UiRequest;

use super::super::pins::{self, Ask, Pin};
use super::super::quests::Route;
use super::super::DreamWeave;
use super::{Page, Styles, GOLD};
use crate::draw::Rect;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter};
use crate::ui::waypoint::distance_text;
use crate::ui::Outcome;

/// A pin's name while it is typed.
pub const NAME_FIELD: u32 = 0x0D57_0021;

/// The page's buttons.
pub const PIN_HERE: &str = "Pin Here";
pub const PIN_TARGET: &str = "Pin Target";
pub const CLEAR_ALL: &str = "Clear All";
pub const DIRECTIONS: &str = "Directions";
pub const STOP: &str = "Stop";
/// Why no more can be set.
pub const ALL_SET: &str = "All five pins are in use. Clear a pin to add another.";

/// Where `pin` is, in words, from a character at `here`.
fn whereabouts(pin: &Pin, here: Option<(f64, f64)>) -> String {
    if pin.elsewhere {
        return "In another realm".to_owned();
    }
    let Some(w) = pin.waypoint() else {
        return match pin.place.as_str() {
            "" => "Indoors".to_owned(),
            place => format!("In {place}"),
        };
    };
    let place = pyreal_client_model::cmd::waypoint::place_text(w.ns, w.ew);
    match here {
        Some(at) => format!("{place}  ·  {} away", distance_text(w.way_from(at).1)),
        None => place,
    }
}

impl DreamWeave {
    /// Ask the server for a change to the pins.
    pub fn pin_ask(&mut self, ask: &Ask, out: &mut Outcome) {
        if self.pins.on() {
            match ask {
                Ask::Clear(slot) => self.pins.cleared = Some(*slot),
                Ask::ClearAll => self.pins.cleared = Some(0),
                _ => {}
            }
            out.requests
                .push(UiRequest::DreamWeaveMessage(ask.message()));
        }
    }

    pub(super) fn pins_view(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        self.pins.buttons.clear();
        if !self.pins.on() {
            let says = if self.pins.disabled {
                "Map pins are disabled on DreamWeave."
            } else {
                "Map pins have not yet been received from DreamWeave."
            };
            p.text(&st.dim, r.x, r.y, says);
            return;
        }
        let free = self.pins.free();
        let target = pg.state.target.as_ref().map(|t| (t.id, t.name.clone()));
        let button = |i: f32| Rect::new(r.x + i * 118.0 * k, r.y, 110.0 * k, 26.0 * k);
        for (i, (label, can, says)) in (0u8..).zip([
            (
                PIN_HERE,
                free.is_some(),
                "Place a pin at your current location.",
            ),
            (
                PIN_TARGET,
                free.is_some() && target.is_some(),
                "Place a pin at your target's location.",
            ),
            (
                CLEAR_ALL,
                self.pins.list.iter().any(|p| !p.quest),
                "Clear all personal pins. The quest pin remains.",
            ),
        ]) {
            let b = button(f32::from(i));
            self.pins.buttons.push((0, label, b));
            if ctx.over(&b) {
                let says = if free.is_none() && i < 2 {
                    ALL_SET
                } else {
                    says
                };
                self.tip = Some((label.to_owned(), vec![says.to_owned()]));
            }
            if !kit::button(p, ctx, b, label, can) {
                continue;
            }
            match (label, free, &target) {
                (PIN_HERE, Some(s), _) => {
                    self.pin_ask(&Ask::Here(s, pins::name_here(pg.state, s)), out);
                }
                (PIN_TARGET, Some(s), Some((id, name))) => {
                    self.pin_ask(&Ask::Target(s, *id, name.clone()), out);
                }
                (CLEAR_ALL, ..) => self.pins.clearing = true,
                _ => {}
            }
        }
        let says = "The server saves your pins and displays them in the web client.";
        let note = Rect::new(r.x + 362.0 * k, r.y, r.w - 362.0 * k, 26.0 * k);
        p.text_in(&st.dim, note, Align::Left, says);
        let mut y = r.y + 40.0 * k;
        // How the last directions ended, while none are shown.
        if let (None, Some(Route::Cleared(why))) = (self.pins.way, &self.pins.route) {
            let says = super::super::quests::reason_words(*why);
            if !says.is_empty() {
                p.text(&st.text, r.x, y, says);
                y += 22.0 * k;
            }
        }
        for slot in 1..=pins::SLOTS {
            y = self.pin_row(p, ctx, Rect::new(r.x, y, r.w, 44.0 * k), slot, pg, st, out);
        }
    }

    /// Pin `slot`'s row, and its directions under it; where the next row starts.
    #[allow(clippy::too_many_arguments)]
    fn pin_row(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        slot: u8,
        pg: &mut Page<'_>,
        st: &Styles,
        out: &mut Outcome,
    ) -> f32 {
        let k = p.scale;
        let Some(pin) = self.pins.get(slot).cloned() else {
            let x = r.x + 30.0 * k;
            p.text(
                &st.dim,
                x,
                r.y + 4.0 * k,
                &format!("Pin {slot} is not set."),
            );
            return r.y + 26.0 * k;
        };
        let alpha = if pin.hidden { 0.4 } else { 1.0 };
        let mark = Rect::new(r.x, r.y + 4.0 * k, 24.0 * k, 24.0 * k);
        draw_pin(p, &pin, mark, alpha);
        let here = pg.state.here.filter(|_| !pg.state.in_dungeon);
        let (tx, tw) = (r.x + 30.0 * k, r.w - 30.0 * k - 4.0 * 84.0 * k);
        let naming = self.pins.renaming.as_mut().filter(|(s, _)| *s == slot);
        let typing = naming.is_some();
        if let Some((_, name)) = naming {
            let field = Rect::new(tx, r.y, tw.min(260.0 * k), 24.0 * k);
            kit::text_box(p, ctx, field, name, pg.typing, NAME_FIELD);
            while name.len() > pins::NAME_BYTES {
                name.pop();
            }
        } else {
            let name = p.fit(&st.card, &pin.name(), tw);
            p.text(&st.card, tx, r.y, &name);
            let mut line = whereabouts(&pin, here);
            if pin.quest {
                line.push_str("  ·  quest pin");
            }
            if pin.hidden {
                line.push_str("  ·  hidden");
            }
            let line = p.fit(&st.dim, &line, tw);
            p.text(&st.dim, tx, r.y + 19.0 * k, &line);
        }
        let way = self.pins.way == Some(slot);
        // Its buttons, from the right; the quest's pin is the server's to name and clear.
        let labels = if typing {
            ["", "", "Save", "Cancel"]
        } else {
            [
                if way { STOP } else { DIRECTIONS },
                if pin.hidden { "Show" } else { "Hide" },
                if pin.quest { "" } else { "Rename" },
                if pin.quest { "" } else { "Clear" },
            ]
        };
        for (i, label) in (0u8..).zip(labels).filter(|(_, l)| !l.is_empty()) {
            let x = r.right() - (4.0 - f32::from(i)) * 84.0 * k;
            let b = Rect::new(x, r.y + 4.0 * k, 80.0 * k, 26.0 * k);
            self.pins.buttons.push((slot, label, b));
            let can = label != DIRECTIONS || !pin.elsewhere;
            if !kit::button_lit(p, ctx, b, label, can, label == STOP) {
                continue;
            }
            match label {
                DIRECTIONS | STOP => self.pin_way(slot, out),
                "Hide" => self.pin_ask(&Ask::Hide(slot), out),
                "Show" => self.pin_ask(&Ask::Show(slot), out),
                "Rename" => self.pins.renaming = Some((slot, pin.label.clone())),
                "Save" => {
                    if let Some((_, name)) = self.pins.renaming.take() {
                        self.pin_ask(&Ask::Rename(slot, name), out);
                    }
                }
                "Cancel" => self.pins.renaming = None,
                _ => self.pin_ask(&Ask::Clear(slot), out),
            }
        }
        let mut y = r.bottom();
        if way {
            match self.pins.route.clone() {
                Some(Route::Legs { current, legs }) => {
                    for (j, leg) in (0u8..).zip(&legs) {
                        let mut style = st.dim;
                        if j == current {
                            style.colour = GOLD;
                        }
                        let text = format!("{}. {}", u16::from(j) + 1, leg.label);
                        self.linked_line(p, ctx, &style, tx, y, 17.0 * k, &text, out);
                        y += 17.0 * k;
                    }
                }
                _ => {
                    p.text(&st.dim, tx, y, "Calculating directions...");
                    y += 17.0 * k;
                }
            }
            y += 6.0 * k;
        }
        y
    }

    /// Show the directions to pin `slot`, or stop showing them.
    pub fn pin_way(&mut self, slot: u8, out: &mut Outcome) {
        if self.pins.on() {
            let was = self.pins.way;
            let mut asks = self.pins.toggle_way(slot);
            if let Some(s) = was {
                self.watch.stop(s);
            }
            // The ask is numbered, so an answer to an older one is told apart.
            if self.pins.way == Some(slot) {
                asks.pop();
                asks.push(self.watch.ask(slot));
            }
            out.requests
                .extend(asks.into_iter().map(UiRequest::DreamWeaveMessage));
        }
    }
}

/// `pin`'s mark filling `r`.
pub fn draw_pin(p: &mut Painter<'_>, pin: &Pin, r: Rect, alpha: f32) {
    if let Some(s) = p.art.cached(pins::PICTURE_KEY, || Some(pins::picture())) {
        p.sprite(&s, r, crate::draw::with_alpha(pin.color(), alpha));
    }
}
