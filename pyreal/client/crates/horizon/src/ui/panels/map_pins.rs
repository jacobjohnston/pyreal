//! DreamWeave's pins on the map: each shown pin's mark with its tooltip, and what the right-click
//! menu does with them.

use super::dreamweave::native::pins_page::{draw_pin, ALL_SET, DIRECTIONS};
use super::dreamweave::pins::{Ask, TIP};
use super::map::{map_pixel, MapMenu, MENU_TIP};
use super::Windows;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;
use crate::ui::waypoint::{distance_text, Waypoint};
use crate::ui::Outcome;

/// The menu's choices: a pin set anywhere on the map, then those on a pin.
pub const SET_PIN: &str = "Set Pin";
pub const STOP_DIRECTIONS: &str = "Stop Directions";
pub const HIDE_PIN: &str = "Hide Pin";
pub const CLEAR_PIN: &str = "Clear Pin";
/// A pin's mark on the screen, in layout units a side.
const UNITS: f32 = 24.0;

impl Windows {
    /// Whether DreamWeave's pins can be set and shown.
    fn pins_on(&self, state: &GameState) -> bool {
        self.dreamweave_shown(state) && self.dreamweave.pins.on()
    }

    /// The shown pins' marks, over the places and under the waypoint.
    pub(super) fn map_pins(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
    ) {
        self.map_view.pin_marks.clear();
        if !self.pins_on(state) {
            return;
        }
        let side = UNITS * p.scale;
        p.list.push_clip(area);
        for (pin, w) in self.dreamweave.pins.shown() {
            let (x, y) = self.map_view.on_screen(area, map_pixel(w.ns, w.ew));
            if !area.contains(x, y) {
                continue;
            }
            let r = Rect::new(x - side / 2.0, y - side * TIP, side, side);
            draw_pin(p, &pin, r, 1.0);
            if ctx.over(&r) {
                let mut lines = Vec::new();
                if pin.quest {
                    lines.push("Quest pin.".to_owned());
                }
                if let Some(here) = state.here.filter(|_| !state.in_dungeon) {
                    lines.push(format!("{} away.", distance_text(w.way_from(here).1)));
                }
                lines.push(MENU_TIP.to_owned());
                self.map_view.waypoint_tip = Some((pin.name(), lines));
            }
            self.map_view.pin_marks.push((pin.slot, r));
        }
        p.list.pop_clip();
    }

    /// The pin whose mark is at `mouse`, and its place.
    pub(super) fn map_pin_at(&self, mouse: (f32, f32)) -> Option<(u8, Waypoint)> {
        let marks = &self.map_view.pin_marks;
        let (slot, _) = marks.iter().rfind(|(_, r)| r.contains(mouse.0, mouse.1))?;
        Some((*slot, self.dreamweave.pins.get(*slot)?.waypoint()?))
    }

    /// The menu's rows for pins, on pin `slot` or on none; each with why it is greyed.
    pub(super) fn map_pin_rows(
        &self,
        state: &GameState,
        slot: Option<u8>,
    ) -> Vec<(&'static str, Option<&'static str>)> {
        let pins = &self.dreamweave.pins;
        if !self.pins_on(state) {
            return Vec::new();
        }
        let Some(slot) = slot else {
            return vec![(SET_PIN, pins.free().is_none().then_some(ALL_SET))];
        };
        let way = if pins.way == Some(slot) {
            STOP_DIRECTIONS
        } else {
            DIRECTIONS
        };
        let mut rows = vec![(way, None), (HIDE_PIN, None)];
        if pins.get(slot).is_some_and(|p| !p.quest) {
            rows.push((CLEAR_PIN, None));
        }
        rows
    }

    /// What a choice of [`Self::map_pin_rows`] does.
    pub(super) fn map_pin_choose(
        &mut self,
        choice: &str,
        menu: &MapMenu,
        slot: Option<u8>,
        now: f64,
        out: &mut Outcome,
    ) {
        let dw = &mut self.dreamweave;
        let ask = match (choice, slot) {
            (SET_PIN, _) => dw
                .pins
                .free()
                .map(|s| Ask::Map(s, menu.place, menu.waypoint().label())),
            (HIDE_PIN, Some(s)) => Some(Ask::Hide(s)),
            (CLEAR_PIN, Some(s)) => Some(Ask::Clear(s)),
            // The way is read in the window.
            (DIRECTIONS | STOP_DIRECTIONS, Some(s)) => {
                dw.pin_way(s, out);
                if dw.pins.way.is_some() {
                    dw.page = super::dreamweave::native::QUESTS_PAGE;
                    dw.quest_view = super::dreamweave::native::PINS_VIEW;
                    self.open(super::WindowId::DreamWeave, now);
                }
                return;
            }
            _ => None,
        };
        if let Some(ask) = ask {
            dw.pin_ask(&ask, out);
        }
    }
}
