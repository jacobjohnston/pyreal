//! The Dungeon Map's map: the shared picture, marks and route of [`crate::ui::dungeon_view`], and
//! what a press on it does here, which is panning and the route's editing; the rotate key at its
//! top right and the right click menu, a step's and an administrator's Teleport Here.

use std::sync::Arc;

use pyreal_primitives::num::math::hypotf;
use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::ui::Ui;

use super::{Asks, Drag, MapMenu, HELD};
use crate::draw::Rect;
use crate::ui::awareness as aw;
use crate::ui::dungeon::Floors;
use crate::ui::dungeon_marks;
use crate::ui::dungeon_view::{self as dv, Placed, RouteMarks, Scene, View};
use crate::ui::game::GameState;
use crate::ui::panels::map_teleport::{self, TELEPORT_HERE};
use crate::ui::panels::navigation::{NavAt, NavRequest, NavView};
use crate::ui::panels::Windows;

/// How near the pointer a step is picked, and how far a press moves before it is a drag, in
/// RynthAi pixels.
const PICK: f32 = 8.0;
const DRAG_AFTER: f32 = 4.0;
/// The step menu's rows: each one's label.
const MENU: [&str; 4] = ["Delete", "Insert After", "Go Here Next", "Clear Selection"];

/// The legend's key at `r`, and the legend while it is pointed at or kept open; its box.
pub(in crate::ui::panels) fn legend_key(
    ui: &mut Ui<'_, '_, '_>,
    scene: &Scene<'_>,
    (places, radar, note): (&[dungeon_marks::Place], aw::Settings, Option<&str>),
    r: Rect,
    kept: &mut bool,
) -> Option<Rect> {
    let tip = format!("{}\n{}", dv::LEGEND, dv::LEGEND_TIP);
    if flat::icon_key(ui, "legend", r, Glyph::Info, Look::Plain, Some(*kept), &tip) {
        *kept = !*kept;
    }
    let over = ui.ctx.input.hover(&r);
    if !*kept && !over {
        return None;
    }
    if over {
        ui.clear_tip();
    }
    ui.flush_text();
    let corner = (r.x - ui.px(6.0), r.y);
    let at = dungeon_marks::legend(ui.p, scene, places, radar, corner, note);
    ui.note("legend box", at);
    Some(at)
}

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
        // Small, the game shows through where there are no rooms.
        let small = self.dungeon_window.settings.small();
        if small {
            ui.p.fill(area, 0x6016_1410);
        } else {
            flat::fill(ui, area.inset(-1.0), flat::RADIUS, t.line);
            ui.p.fill(area, 0xFF2D_2825);
        }
        ui.note("map", area);
        ui.flush_text();
        let (x, y, _) = state.local.unwrap_or((0.0, 0.0, 0.0));
        let k = ui.k;
        // The map alone has a finger's keys: the one in its other corner brings the switches back.
        let side = ui.px(if small { 34.0 } else { flat::CHIP + 6.0 });
        let edge = ui.px(6.0);
        let grow = Rect::new(area.x + edge, area.y + edge, side, side);
        let turn = dv::rotate_rect(area, side, ui.px(6.0));
        let legend = dv::legend_rect(area, side, ui.px(6.0));
        let mouse = ui.ctx.input.mouse;
        let free = ui.ctx.over(&area)
            && !turn.contains(mouse.0, mouse.1)
            && !(!small && legend.contains(mouse.0, mouse.1))
            && !self
                .dungeon_window
                .legend_at
                .is_some_and(|r| r.contains(mouse.0, mouse.1))
            && !(small && grow.contains(mouse.0, mouse.1));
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
        let seen = self.dungeon.seen(floors);
        let mut scene = Scene {
            floors,
            view: at,
            area,
            level,
            player,
            shows,
            seen: seen.as_deref(),
            k,
            pointer: free.then_some(mouse),
        };
        let placed = dv::placed(&scene, nav);
        let hovered = scene
            .pointer
            .and_then(|m| dv::nearest(&placed, &at, m, ui.px(PICK)));
        self.dungeon_presses(
            ui,
            nav,
            &scene,
            (&mut at, free, hovered, state.is_admin),
            asks,
        );
        scene.view = at;
        self.dungeon_window.view = Some(at);

        ui.p.list.push_clip(area);
        let mut turned = std::mem::take(&mut self.dungeon_window.turned);
        dv::picture(ui.p, &mut self.dungeon, &scene, &mut turned);
        self.dungeon_window.turned = turned;
        let stair = dv::stairs(&scene);
        let lie = dv::corpse_spots(floors, &self.waypoints.corpse);
        let (named, live) = dv::marks(ui.p, &scene, state, self.options_page.awareness, &lie);
        let (stones, on_stone) = dv::corpses(
            ui.p,
            &scene,
            state,
            &self.waypoints.corpse,
            self.options_page.awareness,
        );
        let place =
            dungeon_marks::draw(ui.p, &scene, &self.dungeon.places, &live, state.standing());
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
        self.dungeon_window.corpse_stones = stones;

        // The step under the pointer is named before anything else there.
        if let (Some(s), true) = (hovered, self.dungeon_window.menu.is_none()) {
            let (title, lines) = dv::step_tip(nav, floors, &s);
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            ui.tip(&title, &lines);
        } else if let (Some((id, (title, lines))), None) = (on_stone, hovered) {
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            ui.tip(&title, &lines);
            // A right click on the stone forgets the corpse, as on the radar.
            if self.dungeon_window.menu.is_none() && ui.ctx.input.right_clicked(&area) {
                self.waypoints.corpse.forget(id);
            }
        } else if let Some((title, lines)) = named {
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            ui.tip(&title, &lines);
        } else if let Some((title, lines)) = place {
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
        self.dungeon_window.legend_at = None;
        if !small {
            let scene = Scene {
                pointer: None,
                ..scene
            };
            let shows = &mut self.dungeon_window.settings.shows.legend;
            self.dungeon_window.legend_at = legend_key(
                ui,
                &scene,
                (
                    &self.dungeon.places,
                    self.options_page.awareness,
                    dungeon_marks::own_way(state.server_id.as_deref()),
                ),
                legend,
                shows,
            );
        }
        if small {
            let tip = "The whole window, with the levels and the route.";
            if flat::icon_key(
                ui,
                "show settings",
                grow,
                Glyph::ArrowsOut,
                Look::Plain,
                None,
                tip,
            ) {
                self.dungeon_window.settings.toolbar = true;
            }
        }
    }

    /// What the mouse does on the map: a drag pans it, and with Edit Route on a click adds or
    /// selects, a drag moves a step and a right click opens its menu. An administrator's right
    /// click, but on the corpse's stone, offers Teleport Here.
    fn dungeon_presses(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        nav: &NavView,
        scene: &Scene<'_>,
        (at, free, hovered, admin): (&mut View, bool, Option<Placed>, bool),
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
        // The small map has hardly a frame to take hold of: dragged anywhere, it moves.
        if w.settings.small() {
            w.drag = None;
            w.carried = free && ui.ctx.input.clicked(&area);
            return;
        }
        // The press is left to the corpse's stone where no menu takes it.
        let on_stone = w.corpse_stones.iter().any(|r| r.contains(mouse.0, mouse.1));
        let teleports = admin && (hovered.is_some() || !on_stone);
        if (w.editing || teleports) && free && ui.ctx.input.right_clicked(&area) {
            let step = hovered.filter(|_| w.editing).map(id_of);
            let teleport = teleports.then(|| map_teleport::dungeon_line(scene, at.under(mouse)));
            match (step, teleport) {
                (None, None) => {}
                (None, Some(Err(why))) => w.say(why, now),
                (step, teleport) => {
                    if step.is_some() {
                        w.selected = step;
                    }
                    w.menu = Some(MapMenu {
                        step,
                        at: mouse,
                        teleport: teleport.and_then(Result::ok),
                    });
                    w.menu_rect = None;
                }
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

    /// The right click menu, over everything else in the window: a step's rows, then an
    /// administrator's Teleport Here.
    pub(super) fn dungeon_menu(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        body: Rect,
        asks: &mut Asks,
        out: &mut crate::ui::Outcome,
    ) {
        let Some(menu) = self.dungeon_window.menu.clone() else {
            self.dungeon_window.menu_rect = None;
            return;
        };
        let anchor = Rect::new(menu.at.0, menu.at.1, 1.0, 1.0);
        let mut rows: Vec<(&str, &str)> = Vec::new();
        if menu.step.is_some() {
            rows.extend(MENU.iter().map(|l| (*l, "")));
        }
        if menu.teleport.is_some() {
            rows.push((TELEPORT_HERE, ""));
        }
        let (r, chosen) = flat::menu(ui, "menu", anchor, body, &rows, None);
        ui.ctx.input.popup(r);
        let w = &mut self.dungeon_window;
        w.menu_rect = Some(r);
        let Some(i) = chosen else { return };
        w.menu = None;
        w.menu_rect = None;
        match (menu.step, i) {
            (Some(id), 0) => {
                asks.push(NavRequest::Remove(vec![id]));
                w.selected = None;
            }
            (Some(id), 1) => {
                w.selected = Some(id);
                w.say("The next floor you click goes after this step.", ui.time());
            }
            (Some(id), 2) => asks.push(NavRequest::GoTo(id)),
            (Some(_), 3) => w.selected = None,
            _ => {
                if let Some(line) = menu.teleport {
                    let now = ui.time();
                    self.admin.send(&[line], None, now, out);
                }
            }
        }
    }
}
