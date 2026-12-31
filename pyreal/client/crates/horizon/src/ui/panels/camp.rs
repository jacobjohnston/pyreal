//! RynthSuite's Camp window (RynthAi's `RynthAiPlugin.CampWindow.cs`): Camp started and stopped,
//! what it is doing, this dungeon's spots marked and forgotten, and how far it fights and loots
//! from the one it holds. The run controller finds the spots and walks to them
//! (`pyreal_plugin_host::automation::camp`); each key says one of the `/ra camp` words.

use pyreal_rynthai_panel::flat::{self, Look, RowMark};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::theme::{fixed, Theme};
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::automation::{AutomationRequest, CampSpotView, CampView};
use super::crafting::wrapped;
use super::rynth_settings::{Code, Val};
use super::Windows;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;

const FELLOWS: &str = "hunt.camp_fellows";

const START_TIP: &str = "Start camping here\nTakes a free spot in this dungeon, walks there once and holds it. Your character fights and loots near the spot and goes back to it. Also /ra camp on.";
const STOP_TIP: &str = "Stop camping\nYour character stays where it is. A run that Camp started goes back to how it was. Also /ra camp off.";
const MARK_TIP: &str = "Mark this spot\nKeeps the place you stand on as a camp spot of this dungeon, for this server. Also /ra camp mark, with a name after it if you like.";
const NONE_YET: &str = "None yet. Stand on a spot and press Mark This Spot. Camp also learns spots by itself where it sees monsters appear, while it is on or this window is open.";
const OUTDOORS: &str =
    "Camp works inside a dungeon. Its spots are kept for each server and dungeon.";
const LEARNING_TIP: &str = "While Camp is on or this window is open, it notes where monsters appear. A place where that happens often enough becomes a learned spot.";
const FELLOWS_TIP: &str = "Fellows count as other players\nOn: a spot with a member of your fellowship near it is taken. Off: you can share one with your fellowship.";

/// A distance the window sets: its label, setting, least and most, and what it does.
struct Distance {
    label: &'static str,
    key: &'static str,
    least: f64,
    most: f64,
    says: &'static str,
}

const DISTANCES: [Distance; 3] = [
    Distance {
        label: "Empty Radius",
        key: "hunt.camp_empty",
        least: 3.0,
        most: 60.0,
        says: "A spot with another player this near is taken. Someone who comes after you hold a spot doesn't move you.",
    },
    Distance {
        label: "Fight Radius",
        key: "hunt.camp_fight",
        least: 0.0,
        most: 60.0,
        says: "While you hold a spot, monsters farther than this from it are left alone. At 0, Monster Range decides.",
    },
    Distance {
        label: "Loot Reach",
        key: "hunt.camp_loot",
        least: 1.0,
        most: 30.0,
        says: "While you hold a spot, corpses and items on the ground farther than this from it are left alone.",
    },
];

/// The window's own state.
#[derive(Debug, Default)]
pub struct CampWindow {
    /// How far the window and its list are scrolled.
    scroll: f32,
    list_scroll: f32,
    /// The distance being typed, by its place in [`DISTANCES`] from 1, and its words.
    focus: u32,
    typing: String,
    /// Its controls and texts this frame, for tests.
    pub controls: Vec<(String, Rect)>,
    pub texts: Vec<String>,
}

impl CampWindow {
    /// Escape lets the box being typed into go first.
    #[must_use]
    pub const fn takes_escape(&self) -> bool {
        self.focus != 0
    }

    /// The window is closed: its box is let go.
    pub fn closed(&mut self) {
        self.focus = 0;
    }
}

/// How a spot stands: its words, their color, and a sentence on it for its tooltip.
fn stands(s: &CampSpotView, empty: f64) -> (String, u32, String) {
    match (s.players, s.unreachable) {
        (0, false) => ("Free".to_owned(), fixed::ST_TEXT, String::new()),
        (0, true) => (
            "No way there".to_owned(),
            fixed::GOLD,
            "Your character can't walk there now.".to_owned(),
        ),
        (n, _) => {
            let players = if n == 1 { "player" } else { "players" };
            (
                format!("Taken by {n} {players}"),
                fixed::HP_TEXT,
                format!("{n} other {players} within {empty:.0} meters of it."),
            )
        }
    }
}

impl Windows {
    /// Camp turned on or off by its key or its window: shown at once, and asked of the client.
    pub(super) fn camp_switch(&mut self, on: bool) {
        if let Some(c) = &mut self.automation.view.camp {
            c.on = on;
        }
        self.automation_word(&["camp", if on { "on" } else { "off" }]);
    }

    /// The window's body, in RynthSuite's look at the RynthAi panel's size.
    pub(super) fn camp_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        panel: Rect,
    ) {
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let size = self.drawn_size();
        let pressed = ctx.input.pressed[0] || ctx.input.pressed[1];
        let mut ui = Ui::with_theme(p, &mut ctx.kit, size, theme);
        self.camp_body(&mut ui, state, panel);
        ui.flush_text();
        let (controls, texts, tip) = ui.finish();
        self.camp.controls = controls;
        self.camp.texts = texts;
        if tip.is_some() {
            self.tip = tip;
        }
        if ctx.input.hover(&panel) && pressed {
            ctx.input.captured = true;
        }
    }

    /// The setting `key` as the engine has it now.
    fn camp_setting(&self, key: &str, code: Code) -> Option<Val> {
        code.read(self.automation.view.knobs.get(key)?)
    }

    /// The setting `key` set: shown at once, and asked of the client.
    fn set_camp(&mut self, key: &'static str, code: Code, val: &Val) {
        if let Some(word) = code.write(val) {
            self.automation.view.knobs.insert(key, word.clone());
            self.automation.request(AutomationRequest::Knob(key, word));
        }
    }

    fn camp_body(&mut self, ui: &mut Ui<'_, '_, '_>, state: &GameState, panel: Rect) {
        let t = ui.t;
        let view = self.automation.view.camp.clone().unwrap_or_default();
        let (gap, ctl, line_h) = (ui.px(6.0), ui.px(flat::CONTROL_H), ui.px(16.0));
        let row_h = ui.px(flat::ROW_H);
        let w = panel.w - ui.px(flat::SCROLL_W + 4.0);
        let bold = ui.style(Face::Narrow11, status_colour(&view, t), 0.0);
        let plain = ui.style(Face::Narrow11, t.text, 0.0);
        let dim = ui.style(Face::Narrow11, t.dim, 0.0);
        let status = if view.status.is_empty() {
            "Off."
        } else {
            &view.status
        };
        let status = wrapped(ui, &bold, w, status);
        let detail = wrapped(ui, &plain, w, &view.detail);
        let empty = match (view.in_dungeon, view.spots.is_empty()) {
            (false, _) => wrapped(ui, &dim, w, OUTDOORS),
            (true, true) => wrapped(ui, &dim, w, NONE_YET),
            _ => Vec::new(),
        };
        let lines = status.len() + detail.len();
        // What the list leaves, in a window tall enough; else three rows, and the window scrolls.
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few dozen lines and rows.
        let (said, unlisted, rows) = (
            line_h * lines as f32,
            line_h * empty.len() as f32,
            row_h * view.spots.len() as f32,
        );
        let spots_h = |list: f32| match (view.in_dungeon, view.spots.is_empty()) {
            (false, _) => unlisted + gap,
            (true, true) => ctl + gap + unlisted + line_h + gap,
            _ => ctl + gap + row_h + list + 2.0 * gap + line_h,
        };
        let settings_h = ui.px(20.0) + 4.0 * (ctl + ui.px(4.0)) + line_h;
        let fixed_h = ctl + gap + said + gap + settings_h;
        let least = rows.min(3.0 * row_h);
        let room = panel.h - fixed_h - spots_h(0.0);
        // Whole rows of a list that scrolls.
        let list_h = if room < rows {
            ((room / row_h).floor() * row_h).max(least)
        } else {
            rows
        };
        let content = fixed_h + spots_h(list_h);

        // The wheel over the list moves the list, not the window round it.
        let list_y = panel.y - self.camp.scroll + ctl + gap + said + gap + ctl + gap + row_h;
        let over_list = rows > list_h
            && ui
                .ctx
                .input
                .hover(&Rect::new(panel.x, list_y, panel.w, list_h));
        let wheel = ui.ctx.input.wheel;
        if over_list {
            ui.ctx.input.wheel = 0.0;
        }
        flat::scroll(ui, "scroll", panel, content, &mut self.camp.scroll);
        if over_list {
            ui.ctx.input.wheel = wheel;
        }
        ui.flush_text();
        ui.p.list.push_clip(panel);
        let mut y = panel.y - self.camp.scroll;

        self.camp_key(ui, state, &view, Rect::new(panel.x, y, w, ctl));
        y += ctl + gap;
        for (style, lines) in [(bold, &status), (plain, &detail)] {
            for l in lines {
                ui.text(style, panel.x, y, line_h, l);
                y += line_h;
            }
        }
        y += gap;

        if view.in_dungeon {
            self.camp_spots_head(ui, &view, Rect::new(panel.x, y, w, ctl));
            y += ctl + gap;
        }
        for l in &empty {
            ui.text(dim, panel.x, y, line_h, l);
            y += line_h;
        }
        if view.in_dungeon {
            if !view.spots.is_empty() {
                self.camp_list(ui, &view, Rect::new(panel.x, y, w, row_h + list_h), panel);
                y += row_h + list_h + gap;
            }
            let count = |n: String, one: bool, word: &str| {
                format!("{n} {word}{}", if one { "" } else { "s" })
            };
            let mut learnt = format!(
                "Learning: {}, {}.",
                count(
                    view.spawn_points.to_string(),
                    view.spawn_points == 1,
                    "spawn point"
                ),
                count(view.sightings.to_string(), view.sightings == 1, "sighting"),
            );
            if !view.map {
                learnt += " The dungeon's map is still loading.";
            }
            let r = Rect::new(panel.x, y, w, line_h);
            let shown = flat::fitted(ui, &dim, &learnt, w);
            ui.text(dim, r.x, y, line_h, &shown);
            if ui.ctx.over_quiet(&r) {
                ui.tip(&learnt, &[LEARNING_TIP]);
            }
            y += line_h;
        }
        y += gap;
        self.camp_settings(ui, state, &view, Rect::new(panel.x, y, w, settings_h));
        ui.flush_text();
        ui.p.list.pop_clip();
    }

    /// Start camping here, or Stop camping.
    fn camp_key(&mut self, ui: &mut Ui<'_, '_, '_>, state: &GameState, v: &CampView, r: Rect) {
        let (label, look, tip) = if v.on {
            ("Stop Camping", Look::Lit, STOP_TIP)
        } else if state.in_dungeon {
            ("Start Camping Here", Look::Plain, START_TIP)
        } else {
            (
                "Start Camping Here",
                Look::Off("You're not in a dungeon."),
                START_TIP,
            )
        };
        if flat::key_tip(ui, "camp", r, label, look, tip) {
            self.camp_switch(!v.on);
        }
    }

    /// The spots' heading and Mark This Spot.
    fn camp_spots_head(&mut self, ui: &mut Ui<'_, '_, '_>, v: &CampView, r: Rect) {
        let t = ui.t;
        let mark_w = ui.px(120.0);
        let name = format!("Spots in this dungeon ({:04X})", v.landblock);
        flat::label(ui, r.x, r.y, r.h, &name, t.dim);
        let mark = Rect::new(r.right() - mark_w, r.y, mark_w, r.h);
        if flat::key_tip(ui, "mark", mark, "Mark This Spot", Look::Plain, MARK_TIP) {
            self.automation_word(&["camp", "mark"]);
        }
    }

    /// The spots, a row each under the table's head, in `r` within the window's `panel`.
    fn camp_list(&mut self, ui: &mut Ui<'_, '_, '_>, v: &CampView, r: Rect, panel: Rect) {
        let t = ui.t;
        let row_h = ui.px(flat::ROW_H);
        let pad = ui.px(6.0);
        let head = Rect::new(r.x, r.y, r.w, row_h);
        let area = Rect::new(r.x, r.y + row_h, r.w, r.h - row_h);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few dozen rows.
        let content = row_h * v.spots.len() as f32;
        let bar = flat::scroll(
            ui,
            "spots scroll",
            area,
            content,
            &mut self.camp.list_scroll,
        );
        let offset = self.camp.list_scroll;
        let w = area.w - bar;
        // Forget at the end, then how far it is and how it stands; the name takes the rest.
        let forget_x = area.x + w - row_h;
        let far_x = forget_x - ui.px(62.0);
        let stands_x = far_x - ui.px(134.0);
        flat::table_head(
            ui,
            head,
            &[("Spot", area.x + pad), ("Now", stands_x), ("Away", far_x)],
        );
        let empty = match self.camp_setting(DISTANCES[0].key, Code::Num) {
            Some(Val::Num(n)) => n,
            _ => 0.0,
        };
        ui.flush_text();
        ui.p.list.push_clip(area);
        let mut forget = None;
        for (n, s) in v.spots.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few dozen rows.
            let y = area.y - offset + n as f32 * row_h;
            let band = Rect::new(area.x, y, w, row_h);
            // The part of the row that shows, in the list and in the window.
            let top = y.max(area.y).max(panel.y);
            let end = band.bottom().min(area.bottom()).min(panel.bottom());
            if end <= top {
                ui.ctx.input.nav.note_hidden(band);
                continue;
            }
            let seen = |x: f32, to: f32| Rect::new(x, top, to - x, end - top);
            let mark = RowMark {
                selected: s.chosen,
                active: false,
            };
            flat::table_row(ui, band, n, mark);
            let (now, colour, why) = stands(s, empty);
            let name = if s.chosen { t.accent } else { t.text };
            for (text, colour, x, to) in [
                (s.label.as_str(), name, area.x + pad, stands_x),
                (now.as_str(), colour, stands_x, far_x),
                (&format!("{} m", s.distance), t.text, far_x, forget_x),
            ] {
                let style = ui.style(Face::Narrow11, colour, 0.0);
                let shown = flat::fitted(ui, &style, text, to - x - pad);
                ui.text(style, x, y, row_h, &shown);
            }
            ui.note(&format!("spot {}", s.id), seen(area.x, forget_x));
            if ui.ctx.over_quiet(&seen(area.x, forget_x)) {
                let stand = format!("Your character stands at {}.", s.note);
                let mut lines = Vec::new();
                if s.chosen && v.holding {
                    lines.push("Camp holds this spot.");
                } else if s.chosen {
                    lines.push("Camp is on its way to this spot.");
                }
                if !why.is_empty() {
                    lines.push(&why);
                }
                if !s.note.is_empty() {
                    lines.push(&stand);
                }
                ui.tip(&s.label, &lines);
            }
            let tip = if s.marked {
                format!(
                    "Forget this spot\nTakes the spot you marked off the list. Also /ra camp forget {}.",
                    s.id
                )
            } else {
                format!(
                    "Forget this spot\nThis learned spot is not offered again in this dungeon. Also /ra camp forget {}.",
                    s.id
                )
            };
            let key = seen(forget_x, area.x + w);
            if flat::chip(
                ui,
                &format!("forget {}", s.id),
                key,
                Glyph::Trash,
                &tip,
                false,
            ) {
                forget = Some(s.id.clone());
            }
        }
        ui.flush_text();
        ui.p.list.pop_clip();
        if let Some(id) = forget {
            self.automation_word(&["camp", "forget", &id]);
        }
    }

    /// The three distances, whether fellows count, and where the spots are kept.
    fn camp_settings(&mut self, ui: &mut Ui<'_, '_, '_>, state: &GameState, v: &CampView, r: Rect) {
        let t = ui.t;
        let (ctl, step) = (ui.px(flat::CONTROL_H), ui.px(4.0));
        let mut y = flat::section(ui, r.x, r.y, r.w, "Distances");
        let held = "These are set once a character is in the world.";
        for (i, d) in DISTANCES.iter().enumerate() {
            let value = match self.camp_setting(d.key, Code::Num) {
                Some(Val::Num(n)) if state.in_world => Some(n),
                _ => None,
            };
            self.camp_distance(ui, i, d, value.ok_or(held), Rect::new(r.x, y, r.w, ctl));
            y += ctl + step;
        }
        let on = match self.camp_setting(FELLOWS, Code::Flag) {
            Some(Val::Bool(on)) if state.in_world => Some(on),
            _ => None,
        };
        let look = if on.is_some() {
            Look::Plain
        } else {
            Look::Off(held)
        };
        let row = Rect::new(r.x, y, r.w, ctl);
        let label = "Fellows count as other players";
        if let Some(set) = flat::check(ui, "fellows", row, label, on.unwrap_or(false), look) {
            self.set_camp(FELLOWS, Code::Flag, &Val::Bool(set));
        }
        if on.is_some() && ui.ctx.over_quiet(&row) {
            ui.tip_text(FELLOWS_TIP);
        }
        y += ctl + step;
        if v.in_dungeon && !v.path.is_empty() {
            let faint = ui.style(Face::Narrow10, t.faint, 0.0);
            let kept = Rect::new(r.x, y, r.w, ui.px(16.0));
            let shown = flat::fitted(ui, &faint, &format!("Kept in {}", v.path), r.w);
            ui.text(faint, kept.x, y, kept.h, &shown);
            if ui.ctx.over_quiet(&kept) {
                ui.tip("Where this dungeon's spots are kept", &[&v.path]);
            }
        }
    }

    /// One distance: its label, its slider and the box it is typed into. `value` is why it can't
    /// be set while it has none.
    fn camp_distance(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        i: usize,
        d: &Distance,
        value: Result<f64, &str>,
        r: Rect,
    ) {
        let t = ui.t;
        let (gap, box_w) = (ui.px(8.0), ui.px(128.0));
        let label_w = ui.px(100.0);
        let field = Rect::new(r.right() - box_w, r.y, box_w, r.h);
        let track = Rect::new(
            r.x + label_w,
            r.y,
            (field.x - gap - r.x - label_w).max(0.0),
            r.h,
        );
        flat::label(ui, r.x, r.y, r.h, d.label, t.dim);
        let now = match value {
            Ok(n) => n,
            Err(why) => {
                flat::slider(ui, d.label, track, 0.0, Look::Off(why));
                flat::field(ui, field, "", false, false, false, false);
                return;
            }
        };
        if ui.ctx.over_quiet(&r) {
            ui.tip(d.label, &[d.says]);
        }
        let span = d.most - d.least;
        #[allow(clippy::cast_possible_truncation)] // LINT-OK: 0 to 1.
        let along = ((now - d.least) / span) as f32;
        let slid = flat::slider(ui, d.label, track, along, Look::Plain)
            .map(|a| f64::from(a).mul_add(span, d.least));
        let id = u32::try_from(i).unwrap_or(0) + 1;
        let typed = self.camp_typed(ui, d, id, field, now);
        if let Some(n) = slid.or(typed) {
            let n = n.round().clamp(d.least, d.most);
            if (n - now).abs() > 0.5 {
                self.set_camp(d.key, Code::Num, &Val::Num(n));
            }
        }
    }

    /// The box the distance is typed into: Enter or a press elsewhere sets it, Escape leaves it.
    fn camp_typed(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        d: &Distance,
        id: u32,
        r: Rect,
        now: f64,
    ) -> Option<f64> {
        let was = self.camp.focus == id;
        let mut text = if was {
            std::mem::take(&mut self.camp.typing)
        } else if now < 0.5 {
            "Monster Range".to_owned()
        } else {
            format!("{now:.0}")
        };
        let escaped = was
            && ui
                .ctx
                .input
                .keys
                .contains(&pyreal_ui_kit::input::vk::ESCAPE);
        let name = format!("{} box", d.label);
        let kind = if was || now >= 0.5 {
            flat::Entry::figures().with_unit("m")
        } else {
            flat::Entry::words()
        };
        let entered = flat::entry(ui, &name, r, &mut text, &mut self.camp.focus, id, kind);
        let focused = self.camp.focus == id;
        if focused && !was {
            // The number is selected, so typing replaces it.
            text = format!("{now:.0}");
            ui.ctx.input.edit.anchor = 0;
            ui.ctx.input.edit.caret = text.chars().count();
        }
        if focused && !entered {
            self.camp.typing = text;
            return None;
        }
        if focused {
            self.camp.focus = 0;
        }
        (was && !escaped)
            .then(|| text.trim().parse::<f64>().ok())?
            .filter(|n| n.is_finite())
    }
}

/// The status line's color: at rest, on its spot, on its way or waiting.
fn status_colour(v: &CampView, t: Theme) -> u32 {
    if !v.on {
        t.dim
    } else if v.holding {
        fixed::ST_TEXT
    } else if v.spots.iter().any(|s| s.chosen) {
        t.accent
    } else {
        t.hi
    }
}
