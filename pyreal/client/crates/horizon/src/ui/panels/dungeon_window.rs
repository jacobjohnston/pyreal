//! The Dungeon Map window: RynthAi's dungeon map and its route editor (RynthCore's
//! `DungeonMapFace.cs`) over the floors [`crate::ui::dungeon`] reads and the route open in the
//! Navigation window, drawn in RynthSuite's flat kit at the dashboard's size.
//!
//! The map itself is the Map's Dungeon tab's, through [`crate::ui::dungeon_view`]: the level shown
//! as far as it is explored, or whole with Spoilers on, the levels behind it faint, what the game has sent and the route. The window adds Follow
//! and the route's editing: with Edit Route on, a click on a floor adds a waypoint after the step
//! selected, a step is dragged to move it, and a right click on a step offers the rest. Changes go
//! out as the Navigation window's [`CombatRequest::Nav`], so they reach Hunting a route at once and
//! the file when it is saved.

pub(super) mod map;
mod route;

use std::path::{Path, PathBuf};

use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::automation::CombatRequest;
use super::navigation::{NavRequest, NavView};
use super::{WindowId, Windows};
use crate::draw::Rect;
use crate::ui::awareness as aw;
use crate::ui::dungeon;
use crate::ui::dungeon_view::{Shows, Sight, Turned, View};
use crate::ui::game::GameState;
use crate::ui::input::vk;
use crate::ui::kit::Ctx;
use crate::ui::paint::{Align, Painter};

/// How long what the window says stays, seconds.
const MESSAGE_FOR: f64 = 4.0;
/// The Save As name box.
const NAME_FIELD: u32 = 0x0C4A_7A00;
/// The settings file, in the interface's settings folder.
const FILE: &str = "horizon-dungeon-map.txt";
/// A control's height and the room between controls, in RynthAi pixels.
const CONTROL: f32 = 22.0;
const GAP: f32 = 6.0;
/// What the map says while Edit Route holds it.
const HELD: &str = "The map holds still, north up, while Edit Route is on.";

/// A right click's menu on the map: the step it is on with Edit Route on, where it opened, and an
/// administrator's Teleport Here line for the floor there.
#[derive(Debug, Clone)]
struct MapMenu {
    step: Option<u64>,
    at: (f32, f32),
    teleport: Option<String>,
}

/// What the window keeps between runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// The switches over the map show.
    pub toolbar: bool,
    pub shows: Shows,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            // On a touch screen the map opens small, over the game being played.
            toolbar: !crate::scale::touch(),
            shows: Shows::default(),
        }
    }
}

/// The window's size on a touch screen while it is the map alone, in layout units.
pub const SMALL: (f32, f32) = (320.0, 300.0);

impl Settings {
    /// The map alone, small, with none of the window's controls: on a touch screen, with the
    /// switches hidden.
    #[must_use]
    pub fn small(&self) -> bool {
        !self.toolbar && crate::scale::touch()
    }

    /// The settings file's text.
    #[must_use]
    pub fn to_text(&self) -> String {
        let s = self.shows;
        format!(
            "toolbar={}\nroute={}\nrotate={}\nall_levels={}\nlegend={}\n",
            self.toolbar, s.route, s.rotate, s.all_levels, s.legend
        )
    }

    /// The settings a file holds; lines it cannot read, or no longer uses, keep what they were.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            let on = match value.trim() {
                "true" => true,
                "false" => false,
                _ => continue,
            };
            match key.trim() {
                "toolbar" => s.toolbar = on,
                "route" => s.shows.route = on,
                "rotate" => s.shows.rotate = on,
                "all_levels" => s.shows.all_levels = on,
                "legend" => s.shows.legend = on,
                _ => {}
            }
        }
        s
    }
}

/// A press on the map that has not been let go.
#[derive(Debug, Clone, Copy)]
struct Drag {
    /// The step pressed on, when editing; else the map itself.
    step: Option<u64>,
    from: (f32, f32),
    at: (f32, f32),
    moved: bool,
}

/// What is asked before something is lost.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Confirm {
    /// Open this route, or start a new one for `None`, dropping unsaved changes.
    Drop(Option<String>),
    /// Save over the route of this name.
    Replace(String),
}

/// The window's state between frames.
#[derive(Debug, Default)]
pub struct DungeonWindow {
    pub settings: Settings,
    /// The settings as the file holds them, and the file.
    saved: Settings,
    path: Option<PathBuf>,
    /// Where the map looks: its level, zoom and middle; following the player while its middle
    /// is `None`.
    pub sight: Sight,
    /// The part of a dungeon the map was last drawn for.
    block: Option<(u16, u16)>,
    /// The small map was just taken hold of, to be moved.
    pub carried: bool,
    /// Edit Route.
    pub editing: bool,
    /// Where the map looked before Edit Route held it, to go back to.
    held_from: Option<Sight>,
    /// The step selected on the map, by number.
    pub selected: Option<u64>,
    drag: Option<Drag>,
    /// The right click menu open on the map; its box as last drawn.
    menu: Option<MapMenu>,
    menu_rect: Option<Rect>,
    /// The list of routes, open under its box, its box as last drawn and how far it is scrolled.
    routes_open: bool,
    routes_anchor: Rect,
    routes_rect: Option<Rect>,
    routes_scroll: f32,
    /// The name typed for Save As.
    naming: Option<String>,
    confirm: Option<Confirm>,
    /// The steps there were when one was asked for, to select the new one.
    awaiting: Option<Vec<u64>>,
    said: Option<(String, f64)>,
    turned: Turned,
    /// The legend's box as last drawn, which the map under it leaves the pointer to.
    legend_at: Option<Rect>,
    /// The map's view as last drawn, for tests.
    pub view: Option<View>,
    /// The controls drawn this frame by name, for tests.
    pub controls: Vec<(String, Rect)>,
    /// The lines of text shown this frame, for tests.
    pub texts: Vec<String>,
    /// The route's steps drawn this frame, by number, and where.
    pub drawn: Vec<(u64, (f32, f32))>,
    /// The player's corpses' stones drawn this frame, the oldest first.
    pub corpse_stones: Vec<Rect>,
}

impl DungeonWindow {
    /// Read the settings kept in `dir`, once.
    pub fn load(&mut self, dir: Option<&Path>) {
        if self.path.is_some() {
            return;
        }
        let Some(path) = dir.map(|d| d.join(FILE)) else {
            return;
        };
        if let Ok(text) = pyreal_client_runtime::platform::files::read_to_string(&path) {
            self.settings = Settings::parse(&text);
            self.saved = self.settings.clone();
        }
        self.path = Some(path);
    }

    /// Write the settings when they have changed.
    fn keep(&mut self) {
        if self.settings == self.saved {
            return;
        }
        self.saved = self.settings.clone();
        if let Some(path) = &self.path {
            if let Err(e) = std::fs::write(path, self.settings.to_text()) {
                tracing::warn!("the Dungeon Map's settings were not kept: {e}");
            }
        }
    }

    /// The map stays centred on the player.
    #[must_use]
    pub const fn follows(&self) -> bool {
        self.sight.centre.is_none()
    }

    /// Escape is the window's own: it leaves a drag, a list or a question.
    #[must_use]
    pub fn takes_escape(&self) -> bool {
        self.drag.is_some()
            || self.menu.is_some()
            || self.routes_open
            || self.naming.is_some()
            || self.confirm.is_some()
    }

    /// Escape with a step selected in Edit Route lets it go. Whether it did.
    pub fn leave_page(&mut self) -> bool {
        self.editing && self.selected.take().is_some()
    }

    /// The window is closed: Edit Route is turned off and what was open in it is let go.
    pub fn closed(&mut self) {
        self.set_editing(false, None);
        self.drag = None;
        self.menu = None;
        self.routes_open = false;
        self.naming = None;
        self.confirm = None;
        self.said = None;
    }

    /// Turn Edit Route on or off. While on the map holds still, north up, on the level and
    /// about the middle `at` it shows.
    fn set_editing(&mut self, on: bool, at: Option<(usize, (f32, f32))>) {
        if on == self.editing {
            return;
        }
        self.editing = on;
        self.drag = None;
        self.menu = None;
        self.selected = None;
        self.awaiting = None;
        if on {
            self.held_from = Some(self.sight.clone());
            if let Some((level, centre)) = at {
                self.sight.level = Some(level);
                self.sight.centre = Some(centre);
            }
        } else if let Some(was) = self.held_from.take() {
            self.sight.level = was.level;
            self.sight.centre = was.centre;
        }
    }

    fn say(&mut self, words: &str, now: f64) {
        self.said = Some((words.to_owned(), now));
    }

    /// The map is on `part` of a dungeon (its landblock and lowest cell): in another, it looks
    /// afresh.
    fn on_part(&mut self, part: (u16, u16), now: f64) {
        if self.block == Some(part) {
            return;
        }
        if self.block.is_some_and(|(b, _)| b != part.0) && self.editing {
            self.set_editing(false, None);
            self.say("Edit Route turned off. You went to another dungeon.", now);
        }
        self.held_from = None;
        self.block = Some(part);
        let zoom = self.sight.zoom;
        self.sight = Sight {
            zoom,
            ..Sight::default()
        };
    }
}

/// The route file Save As of `name` writes, as the route editor names it.
#[must_use]
pub fn route_file(name: &str) -> Option<String> {
    let cleaned: String = name
        .trim()
        .chars()
        .filter(|c| {
            !matches!(*c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control()
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').trim();
    let stem = cleaned
        .strip_suffix(".nav")
        .or_else(|| cleaned.strip_suffix(".NAV"))
        .unwrap_or(cleaned)
        .trim();
    (!stem.is_empty()).then(|| format!("{stem}.nav"))
}

/// The route in `view`'s folder that Save As of `name` would write over.
#[must_use]
pub fn would_replace(view: &NavView, name: &str) -> Option<String> {
    let file = route_file(name)?;
    if view
        .file
        .as_deref()
        .is_some_and(|f| f.eq_ignore_ascii_case(&file))
    {
        return None;
    }
    view.routes
        .iter()
        .find(|r| r.eq_ignore_ascii_case(&file))
        .cloned()
}

fn shown_name(file: &str) -> &str {
    file.strip_suffix(".nav")
        .or_else(|| file.strip_suffix(".NAV"))
        .unwrap_or(file)
}

/// The pointer and the press taken from under a list that is open, to give back to it.
#[derive(Debug, Clone, Copy)]
struct Covered {
    pressed: [bool; 3],
    mouse: (f32, f32),
    wheel: f32,
}

/// While a list or a menu is open over `r`, the pointer over it is kept from what lies under
/// it; a press anywhere else closes it, and is used up. Whether it closed, and what was taken.
fn cover(ui: &mut Ui<'_, '_, '_>, r: Option<Rect>) -> (bool, Option<Covered>) {
    let Some(r) = r else {
        return (false, None);
    };
    let input = &mut *ui.ctx.input;
    if r.contains(input.mouse.0, input.mouse.1) {
        let covered = Covered {
            pressed: input.pressed,
            mouse: input.mouse,
            wheel: input.wheel,
        };
        input.pressed = [false; 3];
        input.mouse = (-1.0e6, -1.0e6);
        input.wheel = 0.0;
        return (false, Some(covered));
    }
    if input.pressed[0] || input.pressed[1] {
        input.pressed = [false; 3];
        input.captured = true;
        return (true, None);
    }
    (false, None)
}

/// The pointer given back to the list drawn over the window.
fn uncover(ui: &mut Ui<'_, '_, '_>, covered: Option<Covered>) {
    if let Some(c) = covered {
        let input = &mut *ui.ctx.input;
        input.pressed = c.pressed;
        input.mouse = c.mouse;
        input.wheel = c.wheel;
        // Only the list's own tooltips show over it.
        ui.clear_tip();
    }
}

impl Windows {
    /// The Dungeon Map window's body.
    pub(super) fn dungeon_map_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut crate::ui::Outcome,
    ) {
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        // At the dashboard's size, as every RynthSuite view.
        let size = self.drawn_size();
        let mut ui = Ui::with_theme(p, ctx, size, theme);
        let view = self.navigation.view.clone();
        let w = &mut self.dungeon_window;
        w.texts.clear();
        w.drawn.clear();
        w.view = None;
        if w.selected
            .is_some_and(|id| !view.points.iter().any(|s| s.id == id))
        {
            w.selected = None;
        }
        // The step just added is the one the next is added after.
        if let Some(before) = &w.awaiting {
            if let Some(new) = view.points.iter().find(|s| !before.contains(&s.id)) {
                w.selected = Some(new.id);
                w.awaiting = None;
            }
        }
        if w.said
            .as_ref()
            .is_some_and(|(_, at)| ui.time() - at > MESSAGE_FOR)
        {
            w.said = None;
        }
        self.dungeon_escape(&mut ui);
        let w = &mut self.dungeon_window;
        let open = if w.routes_open {
            w.routes_rect
        } else {
            w.menu.as_ref().and(w.menu_rect)
        };
        let (closed, covered) = cover(&mut ui, open);
        if closed {
            w.routes_open = false;
            w.menu = None;
        }
        let mut asks = Vec::new();
        let inner = Rect::new(
            body.x + ui.px(8.0),
            body.y + ui.px(6.0),
            body.w - ui.px(16.0),
            body.h - ui.px(12.0),
        );
        let mut y = inner.y;
        let small = self.dungeon_window.settings.small();
        if small {
            self.dungeon_window.set_editing(false, None);
        } else {
            self.dungeon_route_bar(&mut ui, &view, inner, &mut y, &mut asks);
        }
        // Under a small map there is no line.
        let line = if small { 0.0 } else { ui.px(CONTROL) };
        let status = Rect::new(inner.x, inner.bottom() - line, inner.w, line);
        let here_block = state.cell.map(|c| c >> 16);
        let floors = self
            .dungeon
            .floors
            .clone()
            .filter(|f| here_block == Some(u32::from(f.block)));
        let why = if !state.allows_feature(dungeon::FEATURE) {
            Some("The server has disabled the dungeon map.")
        } else if !state.in_dungeon {
            Some("You are outdoors. The map shows while you are in a dungeon.")
        } else if floors.is_none() {
            Some("Reading the dungeon's rooms.")
        } else {
            None
        };
        match floors.filter(|_| why.is_none()) {
            Some(floors) => {
                self.dungeon_window.on_part(floors.part(), ui.time());
                let (x, y_at, z) = state.local.unwrap_or((0.0, 0.0, 0.0));
                let player = self.dungeon.level_of_player(state.cell, z);
                let level = self.dungeon_window.sight.level_shown(&floors, player);
                if self.dungeon_window.settings.toolbar {
                    let open = self.dungeon.levels_open(&floors, player);
                    let spoilers = self.dungeon.spoilers;
                    self.dungeon_toolbar(
                        &mut ui,
                        (&view, (x, y_at)),
                        (inner, &mut y),
                        (level, &open),
                    );
                    if self.dungeon.spoilers != spoilers {
                        let on = self.dungeon.spoilers.to_string();
                        out.settings.push((aw::SPOILERS_KEY.into(), on));
                    }
                }
                let area = Rect::new(
                    inner.x,
                    y,
                    inner.w,
                    (status.y - y - ui.px(GAP)).max(ui.px(40.0)),
                );
                self.dungeon_area(
                    &mut ui,
                    state,
                    &view,
                    &floors,
                    (area, level, player),
                    &mut asks,
                );
            }
            None => {
                self.dungeon_window.set_editing(false, None);
                let area = Rect::new(inner.x, y, inner.w, status.y - y - ui.px(GAP));
                let t = ui.t;
                if small {
                    ui.p.fill(area, 0x6016_1410);
                } else {
                    flat::fill(&mut ui, area, flat::RADIUS, t.inset);
                    flat::edge(&mut ui, area, flat::RADIUS, t.line);
                }
                let why = match why.unwrap_or_default() {
                    _ if small && !state.in_dungeon => "No map outdoors.",
                    why => why,
                };
                let style = ui.style(Face::Narrow11, t.dim, 0.0);
                let tw = ui.measure(&style, why);
                let at = area.y + (area.h - ui.px(CONTROL)) / 2.0;
                ui.text(style, area.x + (area.w - tw) / 2.0, at, ui.px(CONTROL), why);
                self.dungeon_window.texts.push(why.to_owned());
            }
        }
        if !small {
            self.dungeon_status(&mut ui, state, &view, status);
        }
        uncover(&mut ui, covered);
        ui.flush_text();
        self.dungeon_route_list(&mut ui, &view, body, &mut asks);
        self.dungeon_menu(&mut ui, body, &mut asks, out);
        ui.flush_text();
        let (controls, texts, tip) = ui.finish();
        let w = &mut self.dungeon_window;
        w.controls = controls;
        w.texts.extend(texts);
        if self.tip.is_none() {
            self.tip = tip;
        }
        self.dungeon_window.keep();
        for ask in asks {
            self.automation.combat_request(CombatRequest::Nav(ask));
        }
    }

    /// Escape leaves a drag, a list or a question, in that order; the windows let the selection go.
    fn dungeon_escape(&mut self, ui: &mut Ui<'_, '_, '_>) {
        let w = &mut self.dungeon_window;
        if !w.takes_escape() || !ui.ctx.input.take_key(vk::ESCAPE) {
            return;
        }
        if w.drag.take().is_some() || w.menu.take().is_some() {
            return;
        }
        if w.routes_open {
            w.routes_open = false;
        } else if w.confirm.take().is_some() || w.naming.take().is_some() {
            self.typing_field = 0;
        }
    }

    /// A key with `label` in spaced capitals, saying `tip` on hover where there is one.
    pub(super) fn dungeon_key(
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        r: Rect,
        label: &str,
        look: Look<'_>,
        tip: &str,
    ) -> bool {
        if tip.is_empty() {
            flat::key(ui, name, r, label, look)
        } else {
            flat::key_tip(ui, name, r, label, look, tip)
        }
    }

    /// A key's width for `label`.
    pub(super) fn dungeon_key_w(ui: &Ui<'_, '_, '_>, label: &str) -> f32 {
        let style = ui.style(Face::NarrowBold11, ui.t.text, 0.18);
        (ui.measure(&style, &label.to_uppercase()) + ui.px(20.0)).round()
    }

    /// A check box and its label, its width taken from `x` on; the new value when clicked.
    pub(super) fn dungeon_check(
        ui: &mut Ui<'_, '_, '_>,
        (name, x, y): (&str, &mut f32, f32),
        label: &str,
        (on, look): (bool, Look<'_>),
        tip: &str,
    ) -> Option<bool> {
        let style = ui.style(Face::Narrow11, ui.t.text, 0.0);
        let w = ui.measure(&style, label) + ui.px(24.0);
        let r = Rect::new(*x, y, w, ui.px(CONTROL));
        *x = r.right() + ui.px(GAP + 4.0);
        let now = flat::check(ui, name, r, label, on, look);
        if !matches!(look, Look::Off(_)) && !tip.is_empty() && ui.ctx.over_quiet(&r) {
            ui.tip(label, &[tip]);
        }
        now
    }

    /// The switches over the map: the levels and Here; the zoom, Follow, what shows, Edit Route,
    /// Markers and Hide.
    fn dungeon_toolbar(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        (view, player): (&NavView, (f32, f32)),
        (inner, y): (Rect, &mut f32),
        (shown, open): (usize, &[usize]),
    ) {
        let h = ui.px(CONTROL);
        let gap = ui.px(GAP);
        let editing = self.dungeon_window.editing;
        let (count, level) = dungeon::place_among(open, shown);
        // The levels.
        let mut x = inner.x;
        let row = *y;
        let (can_up, can_down) = (level + 1 < count, level > 0);
        for (name, g, can, up, tip) in [
            ("up", Glyph::CaretUp, can_up, true, "Up one level"),
            ("down", Glyph::CaretDown, can_down, false, "Down one level"),
        ] {
            let r = Rect::new(x, row, ui.px(27.0), h);
            x = r.right() + ui.px(2.0);
            let look = if can { Look::Plain } else { Look::Off("") };
            if flat::icon_key(ui, name, r, g, look, None, tip) {
                self.dungeon_window.sight.step(shown, up, open);
            }
        }
        let words = format!("Level {} of {count}", count - level);
        let t = ui.t;
        x += gap;
        x += flat::label(ui, x, row, h, &words, t.dim) + gap * 2.0;
        self.dungeon_window.texts.push(words);
        let w = Self::dungeon_key_w(ui, "Here");
        let here = Rect::new(x, row, w, h);
        x = here.right() + gap * 2.0;
        let lit = if self.dungeon_window.sight.is_here() {
            Look::Lit
        } else {
            Look::Plain
        };
        if Self::dungeon_key(
            ui,
            "here",
            here,
            "Here",
            lit,
            "Back to your level, centered on you, the whole dungeon in view.",
        ) {
            let s = &mut self.dungeon_window.sight;
            s.here();
            if editing {
                s.centre = Some(player);
            }
        }
        let all = self.dungeon_window.settings.shows.all_levels;
        if let Some(on) = Self::dungeon_check(
            ui,
            ("all levels", &mut x, row),
            "Show All Levels",
            (all, Look::Plain),
            "Every level shows faint behind the one shown.",
        ) {
            self.dungeon_window.settings.shows.all_levels = on;
        }
        let hide = "Hide these switches and give the map the room.";
        let folded = if crate::scale::touch() {
            let r = Rect::new(inner.right() - ui.px(40.0), row, ui.px(40.0), h);
            flat::icon_key(
                ui,
                "hide settings",
                r,
                Glyph::ArrowsIn,
                Look::Plain,
                None,
                hide,
            )
        } else {
            let chip = Rect::new(
                inner.right() - ui.px(flat::CHIP),
                row + (h - ui.px(flat::CHIP)) / 2.0,
                ui.px(flat::CHIP),
                ui.px(flat::CHIP),
            );
            flat::chip(ui, "hide settings", chip, Glyph::CaretUp, hide, false)
        };
        if folded {
            self.dungeon_window.settings.toolbar = false;
        }
        // The zoom, Follow, what shows, Edit Route and Markers.
        let row = row + h + gap;
        let mut x = inner.x;
        x += flat::label(ui, x, row, h, "Zoom", t.dim) + gap;
        let slider = Rect::new(x, row, ui.px(96.0), h);
        x = slider.right() + gap * 2.0;
        if let Some(along) = flat::slider(
            ui,
            "zoom",
            slider,
            self.dungeon_window.sight.along(),
            Look::Plain,
        ) {
            self.dungeon_window.sight.set_along(along);
        }
        let held = if editing {
            Look::Off(HELD)
        } else {
            Look::Plain
        };
        let follow = self.dungeon_window.follows();
        if let Some(on) = Self::dungeon_check(
            ui,
            ("follow", &mut x, row),
            "Follow",
            (follow, held),
            "Keep the map centered on you. Dragging the map turns this off.",
        ) {
            self.dungeon_window.sight.centre = (!on).then_some(player);
        }
        let shows = self.dungeon_window.settings.shows;
        if let Some(on) = Self::dungeon_check(
            ui,
            ("show route", &mut x, row),
            "Route",
            (shows.route, Look::Plain),
            "The route open in the Navigation window, step by step.",
        ) {
            self.dungeon_window.settings.shows.route = on;
            if !on {
                self.dungeon_window.set_editing(false, None);
            }
        }
        if let Some(on) = Self::dungeon_check(
            ui,
            ("spoilers", &mut x, row),
            aw::SPOILERS,
            (self.dungeon.spoilers, Look::Plain),
            aw::SPOILERS_TIP,
        ) {
            self.dungeon.spoilers = on;
        }
        let follows = view.end == super::navigation::NavEnd::Follow;
        let why = if !view.in_world {
            Some("No character in the world.")
        } else if follows {
            Some(
                "A follow route has no steps to edit. Hunting a route follows the player it names.",
            )
        } else {
            None
        };
        if why.is_some() {
            self.dungeon_window.set_editing(false, None);
        }
        let markers_w = Self::dungeon_key_w(ui, "Markers");
        let edit_w = Self::dungeon_key_w(ui, "Edit Route");
        let markers = Rect::new(inner.right() - markers_w, row, markers_w, h);
        let edit = Rect::new(markers.x - gap - edit_w, row, edit_w, h);
        let look = match why {
            Some(why) => Look::Off(why),
            None if editing => Look::Lit,
            None => Look::Plain,
        };
        if Self::dungeon_key(
            ui,
            "edit",
            edit,
            "Edit Route",
            look,
            "Click the map to add, move and delete the route's waypoints.",
        ) {
            if editing {
                self.dungeon_window.set_editing(false, None);
            } else {
                let centre = self.dungeon_window.sight.centre.unwrap_or(player);
                self.dungeon_window.settings.shows.route = true;
                self.dungeon_window.set_editing(true, Some((level, centre)));
            }
        }
        if Self::dungeon_key(
            ui,
            "markers",
            markers,
            "Markers",
            Look::Plain,
            "Opens the Interface settings, where the markers are chosen.",
        ) {
            self.open_marker_options(ui.time());
        }
        *y = row + h + gap;
    }

    /// The line under the map: what Edit Route does, or how long the route is, and on its right
    /// what was said last.
    fn dungeon_status(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        state: &GameState,
        view: &NavView,
        r: Rect,
    ) {
        let w = &self.dungeon_window;
        let on_map = w.block.is_some() && state.in_dungeon;
        let first = if w.editing && w.selected.is_some() {
            "Click the floor to insert a step after the selected one. Drag to move a step. Right-click for options."
                .to_owned()
        } else if w.editing {
            "Click a floor to add at the end. Click a step to select it. Drag a step to move it."
                .to_owned()
        } else if !view.in_world {
            "No character in the world.".to_owned()
        } else {
            let n = view.points.len();
            let steps = if n == 1 {
                "1 step".to_owned()
            } else {
                format!("{n} steps")
            };
            if on_map && w.settings.shows.route && n > 0 && w.drawn.is_empty() {
                format!("The route has {steps}. None are on the part of the map shown.")
            } else {
                format!("The route has {steps}.")
            }
        };
        let second = w
            .said
            .as_ref()
            .map(|(s, _)| s.clone())
            .or_else(|| view.meta_says.clone())
            .or_else(|| view.said.clone())
            .unwrap_or_default();
        let mut room = r;
        if !w.settings.toolbar {
            let kw = Self::dungeon_key_w(ui, "Show Settings");
            let b = Rect::new(r.right() - kw, r.y, kw, r.h);
            room.w -= kw + ui.px(GAP);
            if Self::dungeon_key(ui, "show settings", b, "Show Settings", Look::Plain, "") {
                self.dungeon_window.settings.toolbar = true;
            }
        }
        let t = ui.t;
        let (left, right) = if second.is_empty() {
            (room, None)
        } else {
            let half = (room.w / 2.0).round();
            (
                Rect::new(room.x, room.y, half - ui.px(GAP), room.h),
                Some(Rect::new(room.x + half, room.y, room.w - half, room.h)),
            )
        };
        self.dungeon_line(ui, left, &first, t.dim, Align::Left);
        if let Some(right) = right {
            self.dungeon_line(ui, right, &second, t.text, Align::Right);
        }
    }

    /// `text` in `r`, cut to fit and whole in a tooltip while cut.
    fn dungeon_line(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        r: Rect,
        text: &str,
        colour: u32,
        align: Align,
    ) {
        let style = ui.style(Face::Narrow11, colour, 0.0);
        let (shown, cut) = crate::ui::kit::end_ellipsis(ui.p, &style, text, r.w);
        let w = ui.measure(&style, &shown);
        let x = match align {
            Align::Right => r.right() - w,
            Align::Centre => r.x + (r.w - w) / 2.0,
            Align::Left => r.x,
        };
        ui.text(style, x.round(), r.y, r.h, &shown);
        self.dungeon_window.texts.push(text.to_owned());
        if cut && ui.ctx.over_quiet(&r) {
            ui.tip(text, &[]);
        }
    }

    /// Open the Navigation window beside the map, for the steps that are made where the
    /// character stands.
    fn dungeon_open_navigation(&mut self, now: f64) {
        self.open(WindowId::Navigation, now);
    }

    /// Open the Settings window on its Interface tab at the markers, where they are chosen.
    pub(super) fn open_marker_options(&mut self, now: f64) {
        self.show_marker_options(now);
    }
}

/// A route edit asked for from the map.
type Asks = Vec<NavRequest>;
