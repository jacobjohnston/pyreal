//! The Dungeon Map's map: the shared picture, marks and route of [`crate::ui::dungeon_view`], and
//! what a press on it does here, which is panning and the route's editing; the rotate key at its
//! top right and the step menu.

use std::sync::Arc;

use pyreal_primitives::num::math::hypotf;
use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::ui::Ui;

use super::{Asks, Drag, HELD};
use crate::draw::Rect;
use crate::ui::dungeon::Floors;
use crate::ui::dungeon_view::{self as dv, Placed, RouteMarks, Scene, View};
use crate::ui::game::GameState;
use crate::ui::panels::navigation::{NavAt, NavRequest, NavView};
use crate::ui::panels::Windows;

/// How near the pointer a step is picked, and how far a press moves before it is a drag, in
/// RynthAi pixels.
const PICK: f32 = 8.0;
const DRAG_AFTER: f32 = 4.0;
/// The step menu's rows: each one's label.
const MENU: [&str; 4] = ["Delete", "Insert After", "Go Here Next", "Clear Selection"];

impl Windows {
    /// The map itself: its picture, what is on it and what a press on it does.
    pub(super) fn dungeon_area(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        state: &GameState,
        nav: &NavView,
        floors: &Arc<Floors>,
        (area, level, player): (Rect, usize, usize),
        asks: &mut Asks,
    ) {
        let t = ui.t;
        flat::fill(ui, area.inset(-1.0), flat::RADIUS, t.line);
        ui.p.fill(area, 0xFF16_1410);
        ui.note("map", area);
        ui.flush_text();
        let (x, y, _) = state.local.unwrap_or((0.0, 0.0, 0.0));
        let k = ui.k;
        let side = ui.px(flat::CHIP + 6.0);
        let turn = dv::rotate_rect(area, side, ui.px(6.0));
        let mouse = ui.ctx.input.mouse;
        let free = ui.ctx.over(&area) && !turn.contains(mouse.0, mouse.1);
        let w = &mut self.dungeon_window;
        if free {
            w.sight.wheel(ui.ctx.input.wheel);
        }
        let shows = w.settings.shows;
        let rotate = shows.rotate && !w.editing;
        let heading = if rotate { state.heading } else { 0.0 };
        let mut at = View::of(
            floors,
            area,
            w.sight.centre.unwrap_or((x, y)),
            w.sight.zoom,
            heading,
        );
        let mut scene = Scene {
            floors,
            view: at,
            area,
            level,
            player,
            shows,
            k,
            pointer: free.then_some(mouse),
        };
        let placed = dv::placed(&scene, nav);
        let hovered = scene
            .pointer
            .and_then(|m| dv::nearest(&placed, &at, m, ui.px(PICK)));
        self.dungeon_presses(ui, nav, &scene, (&mut at, free, hovered), asks);
        scene.view = at;
        self.dungeon_window.view = Some(at);

        ui.p.list.push_clip(area);
        let mut turned = std::mem::take(&mut self.dungeon_window.turned);
        dv::picture(ui.p, &mut self.dungeon, &scene, &mut turned);
        self.dungeon_window.turned = turned;
        let stair = dv::stairs(ui.p, &scene, self.options_page.awareness);
        let corpse = self.waypoints.corpse.active;
        let lies = corpse
            .and_then(|c| dv::corpse_spot(floors, &c))
            .map(|l| l.0);
        let named = dv::marks(ui.p, &scene, state, self.options_page.awareness, lies);
        let stone = dv::corpse(
            ui.p,
            &scene,
            state,
            corpse.as_ref(),
            self.options_page.awareness,
        );
        let w = &self.dungeon_window;
        let marks = RouteMarks {
            selected: w.selected,
            held: w
                .drag
                .filter(|d| d.moved)
                .and_then(|d| d.step.map(|s| (s, d.at))),
            hovered: hovered.map(|s| s.index),
        };
        self.dungeon_window.drawn = dv::route(ui.p, &scene, nav, &placed, marks);
        dv::you(ui.p, &scene, state);
        ui.p.list.pop_clip();
        let (stone, stone_tip) = stone.unzip();
        self.dungeon_window.corpse_stone = stone;

        // The step under the pointer is named before anything else there.
        if let (Some(s), None) = (hovered, self.dungeon_window.menu) {
            let (title, lines) = dv::step_tip(nav, floors, &s);
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            ui.tip(&title, &lines);
        } else if let (Some((title, lines)), None) = (stone_tip.flatten(), hovered) {
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            ui.tip(&title, &lines);
            // A right click on the stone forgets the corpse, as on the radar.
            if self.dungeon_window.menu.is_none() && ui.ctx.input.right_clicked(&area) {
                self.waypoints.corpse.forget();
            }
        } else if let Some((title, lines)) = named {
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            ui.tip(&title, &lines);
        } else if let Some(name) = stair {
            ui.tip(&name, &[]);
        }
        let look = if self.dungeon_window.editing {
            Look::Off(HELD)
        } else {
            Look::Plain
        };
        let tip = if shows.rotate {
            "Rotate\nTurned to the way you face. Click for north up."
        } else {
            "Rotate\nNorth is up. Click to turn the map to the way you face."
        };
        if flat::icon_key(
            ui,
            "rotate",
            turn,
            Glyph::ArrowClockwise,
            look,
            Some(shows.rotate),
            tip,
        ) {
            self.dungeon_window.settings.shows.rotate = !shows.rotate;
        }
    }

    /// What the mouse does on the map: a drag pans it, and with Edit Route on a click adds or
    /// selects, a drag moves a step and a right click opens its menu.
    fn dungeon_presses(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        nav: &NavView,
        scene: &Scene<'_>,
        (at, free, hovered): (&mut View, bool, Option<Placed>),
        asks: &mut Asks,
    ) {
        let area = scene.area;
        let mouse = ui.ctx.input.mouse;
        let now = ui.time();
        let w = &mut self.dungeon_window;
        let id_of = |s: Placed| nav.points[s.index].id;
        // A right click while dragging calls the drag off.
        if ui.ctx.input.pressed[1] && w.drag.take().is_some() {
            ui.ctx.input.pressed[1] = false;
        }
        if w.editing && free && ui.ctx.input.right_clicked(&area) {
            if let Some(s) = hovered {
                w.selected = Some(id_of(s));
                w.menu = Some((id_of(s), mouse));
                w.menu_rect = None;
            }
        }
        if free && ui.ctx.input.clicked(&area) {
            w.drag = Some(Drag {
                step: hovered.filter(|_| w.editing).map(id_of),
                from: mouse,
                at: mouse,
                moved: false,
            });
        }
        let Some(mut d) = w.drag else { return };
        d.moved |= hypotf(mouse.0 - d.from.0, mouse.1 - d.from.1) > ui.px(DRAG_AFTER);
        if d.moved {
            if d.step.is_none() {
                w.sight.pan(at, (mouse.0 - d.at.0, mouse.1 - d.at.1));
                at.centre = w.sight.centre.unwrap_or(at.centre);
            }
            d.at = mouse;
        }
        if ui.ctx.input.down[0] {
            w.drag = Some(d);
            return;
        }
        w.drag = None;
        let spot = at.under(mouse);
        let floor = area
            .contains(mouse.0, mouse.1)
            .then(|| dv::floor_under(scene, spot))
            .flatten();
        let block = scene.floors.block;
        match (d.step, d.moved) {
            (None, false) if w.editing => match floor {
                Some(z) => {
                    let after = w.selected.map_or(NavAt::End, NavAt::After);
                    w.awaiting = Some(nav.points.iter().map(|s| s.id).collect());
                    asks.push(NavRequest::AddOnMap(dv::world(block, spot, z), after));
                }
                None => w.say("Click on a floor to add a step.", now),
            },
            (Some(id), false) => w.selected = (w.selected != Some(id)).then_some(id),
            (Some(id), true) => match floor {
                Some(z) => {
                    w.selected = Some(id);
                    asks.push(NavRequest::MoveOnMap(id, dv::world(block, spot, z)));
                }
                None => w.say("There is no floor there. The step stays put.", now),
            },
            _ => {}
        }
    }

    /// The menu of a right clicked step, over everything else in the window.
    pub(super) fn dungeon_menu(&mut self, ui: &mut Ui<'_, '_, '_>, body: Rect, asks: &mut Asks) {
        let Some((id, at)) = self.dungeon_window.menu else {
            self.dungeon_window.menu_rect = None;
            return;
        };
        let anchor = Rect::new(at.0, at.1, 1.0, 1.0);
        let rows: Vec<(&str, &str)> = MENU.iter().map(|l| (*l, "")).collect();
        let (r, chosen) = flat::menu(ui, "menu", anchor, body, &rows, None);
        ui.ctx.input.popup(r);
        let w = &mut self.dungeon_window;
        w.menu_rect = Some(r);
        let Some(i) = chosen else { return };
        w.menu = None;
        w.menu_rect = None;
        match i {
            0 => {
                asks.push(NavRequest::Remove(vec![id]));
                w.selected = None;
            }
            1 => {
                w.selected = Some(id);
                w.say("The next floor you click goes after this step.", ui.time());
            }
            2 => asks.push(NavRequest::GoTo(id)),
            _ => w.selected = None,
        }
    }
}
