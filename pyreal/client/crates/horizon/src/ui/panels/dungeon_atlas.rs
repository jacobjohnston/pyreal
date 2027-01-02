//! RynthSuite's Dungeon Atlas: the map of any dungeon, looked up by name or landblock, in place of
//! RynthAi's ACMAPS Maps window. Each dungeon is drawn as the other dungeon maps draw it, whole and
//! with everything in it marked. This Dungeon keeps to the one the player is in.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pyreal_primitives::num::math::hypotf;
use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::dungeon_window::map::legend_key;
use super::{WindowId, Windows};
use crate::draw::Rect;
use crate::ui::dungeon::{self, Floors};
use crate::ui::dungeon_lookup::{unnamed, Entry, Lookup};
use crate::ui::dungeon_marks;
use crate::ui::dungeon_view::{self as dv, Scene, Shows, Sight, View};
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;

/// The settings file, in the interface's settings folder.
const FILE: &str = "horizon-dungeon-atlas.txt";
/// The search box's keyboard id.
const FIND_FIELD: u32 = 0x0C4A_B000;
/// A control's height and the room between controls, in RynthAi pixels.
const CONTROL: f32 = 22.0;
const GAP: f32 = 6.0;
/// The list's width and a row of it.
const LIST: f32 = 210.0;
const ROW: f32 = 20.0;
/// How far a press moves before it is a drag, in RynthAi pixels.
const DRAG_AFTER: f32 = 3.0;

/// What the window keeps between runs, apart from the Dungeon Map's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub all_levels: bool,
    /// The legend stays open.
    pub legend: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            all_levels: Shows::default().all_levels,
            legend: false,
        }
    }
}

impl Settings {
    /// The settings file's text.
    #[must_use]
    pub fn to_text(self) -> String {
        format!("all_levels={}\nlegend={}\n", self.all_levels, self.legend)
    }

    /// The settings a file holds; lines it cannot read keep what they were.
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
                "all_levels" => s.all_levels = on,
                "legend" => s.legend = on,
                _ => {}
            }
        }
        s
    }
}

/// The window's state between frames.
#[derive(Debug)]
pub struct DungeonAtlas {
    /// The dungeon picked from the list; `None` keeps to the one the player is in.
    pub picked: Option<u16>,
    /// The list is open, what is typed over it and how far it is scrolled.
    pub list_open: bool,
    pub find: String,
    scroll: f32,
    /// The dungeons listed, by their place among all, for the words and the list they are of.
    found: Option<(String, Arc<Vec<Entry>>, Vec<usize>)>,
    /// The box takes the keyboard on the next frame.
    focus: bool,
    pub lookup: Lookup,
    pub sight: Sight,
    /// What is kept between runs, as last saved, and where.
    pub settings: Settings,
    saved: Settings,
    path: Option<PathBuf>,
    /// The part of a dungeon the map was last drawn for.
    part: Option<(u16, u16)>,
    /// Where the pointer was while it drags the map, and whether it has moved.
    drag: Option<((f32, f32), bool)>,
    legend_at: Option<Rect>,
    /// The controls drawn this frame by name and the lines of text shown, for tests.
    pub controls: Vec<(String, Rect)>,
    pub texts: Vec<String>,
}

impl Default for DungeonAtlas {
    fn default() -> Self {
        Self {
            picked: None,
            list_open: true,
            find: String::new(),
            scroll: 0.0,
            found: None,
            focus: false,
            lookup: Lookup::default(),
            sight: Sight::default(),
            settings: Settings::default(),
            saved: Settings::default(),
            path: None,
            part: None,
            drag: None,
            legend_at: None,
            controls: Vec::new(),
            texts: Vec::new(),
        }
    }
}

impl DungeonAtlas {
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
            self.saved = self.settings;
        }
        self.path = Some(path);
    }

    /// Write the settings when they have changed.
    fn keep(&mut self) {
        if self.settings == self.saved {
            return;
        }
        self.saved = self.settings;
        if let Some(path) = &self.path {
            if let Err(e) = std::fs::write(path, self.settings.to_text()) {
                tracing::warn!("the Dungeon Atlas's settings were not kept: {e}");
            }
        }
    }

    /// The list open with `words` in its box, which gets the keyboard.
    pub fn look_for(&mut self, words: &str) {
        words.trim().clone_into(&mut self.find);
        self.list_open = true;
        self.focus = true;
        self.scroll = 0.0;
    }
}

/// The level a dungeon looked up opens on: the one it is arrived on, or the one with most rooms.
fn first_level(lookup: &Lookup, floors: &Floors) -> usize {
    lookup
        .map
        .places
        .iter()
        .find(|m| m.kind == dungeon_marks::Kind::Arrive && floors.has(m.cell))
        .map(|m| floors.level_of(m.cell, m.z))
        .or_else(|| (0..floors.levels.len()).max_by_key(|l| floors.rooms_on(*l).len()))
        .unwrap_or(0)
}

impl Windows {
    /// The Dungeon Atlas window's body.
    pub(super) fn dungeon_atlas_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
    ) {
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let size = self.drawn_size();
        let mut ui = Ui::with_theme(p, ctx, size, theme);
        self.dungeon_atlas.texts.clear();
        // The dungeon to show, and the player's room where it is theirs.
        let standing = state.cell.filter(|_| state.in_dungeon).and_then(|c| {
            Some((
                u16::try_from(c >> 16).ok()?,
                u16::try_from(c & 0xFFFF).ok()?,
            ))
        });
        let allowed = state.allows_feature(dungeon::FEATURE);
        let block = self
            .dungeon_atlas
            .picked
            .or_else(|| standing.map(|(b, _)| b))
            .filter(|_| allowed);
        let here = standing.filter(|(b, _)| block == Some(*b)).map(|(_, r)| r);
        let entries = self.dungeon_atlas.lookup.entries(ui.p.art, state.era_id);
        if let Some(block) = block {
            let a = &mut self.dungeon_atlas;
            a.lookup.show(ui.p.art, (state.era_id, block), here);
            if let Some(room) = here.filter(|_| a.picked.is_none()) {
                a.lookup.pick_room(room);
            }
        }
        let inner = Rect::new(
            body.x + ui.px(8.0),
            body.y + ui.px(6.0),
            body.w - ui.px(16.0),
            body.h - ui.px(12.0),
        );
        let entry = block.and_then(|b| entries.iter().find(|e| e.block == b));
        let (gap, h) = (ui.px(GAP), ui.px(CONTROL));
        self.atlas_top(
            &mut ui,
            Rect::new(inner.x, inner.y, inner.w, h),
            (block, entry),
        );
        let line = Rect::new(inner.x, inner.y + h, inner.w, ui.px(18.0));
        let floors = self
            .dungeon_atlas
            .lookup
            .map
            .floors
            .clone()
            .filter(|f| block == Some(f.block));
        let says = if !allowed {
            "The server has disabled the dungeon map.".to_owned()
        } else if block.is_none() {
            "You are not in a dungeon. Pick one from Maps.".to_owned()
        } else if floors.is_none() && self.dungeon_atlas.lookup.is_reading() {
            "Reading the dungeon's rooms.".to_owned()
        } else if floors.is_none() {
            "This dungeon has no rooms in your data files.".to_owned()
        } else {
            let note = dungeon_marks::original_way(state.server_id.as_deref());
            let entrance = entry.map_or("", |e| e.entrance.as_str());
            let need = self.dungeon_atlas.lookup.map.places.iter();
            let need = need
                .filter(|m| m.kind == dungeon_marks::Kind::Need)
                .map(|m| m.name.clone());
            match note {
                Some(note) => note.to_owned(),
                None => (!entrance.is_empty())
                    .then(|| format!("Entrance at {entrance}."))
                    .into_iter()
                    .chain(need)
                    .collect::<Vec<_>>()
                    .join(" "),
            }
        };
        self.atlas_line(&mut ui, line, &says);
        let top = line.bottom() + ui.px(2.0);
        let mut area = Rect::new(inner.x, top, inner.w, inner.bottom() - top);
        if self.dungeon_atlas.list_open {
            let w = ui.px(LIST).min(area.w * 0.6);
            let list = Rect::new(area.x, area.y, w, area.h);
            area = Rect::new(list.right() + gap, area.y, area.w - w - gap, area.h);
            self.atlas_list(&mut ui, list, &entries, block);
        }
        // The map's controls are under it alone.
        let foot = Rect::new(area.x, area.bottom() - h, area.w, h);
        if floors.is_some() {
            area.h = (area.h - h - gap).max(ui.px(40.0));
        }
        match floors {
            Some(floors) => {
                let player = here.map(|room| {
                    let (_, _, z) = state.local.unwrap_or((0.0, 0.0, 0.0));
                    floors.level_of(room, z)
                });
                let player = player.filter(|_| here.is_some_and(|room| floors.has(room)));
                let level = self.atlas_sight(&floors, player);
                self.atlas_map(&mut ui, state, &floors, area, (level, player));
                self.atlas_foot(&mut ui, foot, &floors, (level, player.is_some()), state);
            }
            None => {
                let t = ui.t;
                flat::fill(&mut ui, area, flat::RADIUS, t.inset);
                flat::edge(&mut ui, area, flat::RADIUS, t.line);
            }
        }
        ui.flush_text();
        let (controls, texts, tip) = ui.finish();
        self.dungeon_atlas.keep();
        self.dungeon_atlas.controls = controls;
        self.dungeon_atlas.texts.extend(texts);
        if self.tip.is_none() {
            self.tip = tip;
        }
    }

    /// The top row: the dungeon's name, the part of it shown, This Dungeon and Maps.
    fn atlas_top(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        row: Rect,
        (block, entry): (Option<u16>, Option<&Entry>),
    ) {
        let gap = ui.px(GAP);
        let a = &mut self.dungeon_atlas;
        let mut right = row.right();
        let mut cell = |ui: &Ui<'_, '_, '_>, label: &str| {
            let w = Self::dungeon_key_w(ui, label);
            let r = Rect::new(right - w, row.y, w, row.h);
            right = r.x - gap;
            r
        };
        let lit = |on: bool| if on { Look::Lit } else { Look::Plain };
        let r = cell(ui, "Maps");
        let tip = "Every dungeon there is. Pick one to see its map.";
        if Self::dungeon_key(ui, "maps", r, "Maps", lit(a.list_open), tip) {
            a.list_open = !a.list_open;
        }
        let r = cell(ui, "This Dungeon");
        let tip = "The map of the dungeon you are in, as you go from one to another.";
        if Self::dungeon_key(ui, "this", r, "This Dungeon", lit(a.picked.is_none()), tip) {
            a.picked = None;
            a.sight.here();
        }
        let (part, parts) = a.lookup.part();
        if parts > 1 && block.is_some() {
            let label = format!("Part {} of {parts}", part + 1);
            let r = cell(ui, &label);
            let tip = "This dungeon has parts with no way between them on foot. Shows the next.";
            if Self::dungeon_key(ui, "part", r, &label, Look::Plain, tip) {
                a.lookup.pick(part + 1);
            }
        }
        let name = match (block, entry) {
            (_, Some(e)) => e.label(),
            (Some(b), None) => unnamed(b),
            (None, None) => "Dungeon Atlas".to_owned(),
        };
        let style = ui.style(Face::NarrowBold13, ui.t.text, 0.0);
        let room = right - row.x;
        let shown = flat::fitted(ui, &style, &name, room);
        ui.text(style, row.x, row.y, row.h, &shown);
        if shown != name && ui.ctx.over_quiet(&Rect::new(row.x, row.y, room, row.h)) {
            ui.tip(&name, &[]);
        }
        a.texts.push(name);
    }

    /// The line under it, `says`, whole on hover where it is cut.
    fn atlas_line(&mut self, ui: &mut Ui<'_, '_, '_>, r: Rect, says: &str) {
        let style = ui.style(Face::Narrow11, ui.t.dim, 0.0);
        let shown = flat::fitted(ui, &style, says, r.w);
        ui.text(style, r.x, r.y, r.h, &shown);
        if shown != says && ui.ctx.over_quiet(&r) {
            ui.tip(says, &[]);
        }
        self.dungeon_atlas.texts.push(says.to_owned());
    }

    /// The list of dungeons at the map's left, those the box's words are in.
    fn atlas_list(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        r: Rect,
        entries: &Arc<Vec<Entry>>,
        shown: Option<u16>,
    ) {
        let a = &mut self.dungeon_atlas;
        let field = Rect::new(r.x, r.y, r.w, ui.px(CONTROL));
        if std::mem::take(&mut a.focus) {
            self.typing_field = FIND_FIELD;
        }
        let before = a.find.clone();
        let entered = flat::entry(
            ui,
            "find",
            field,
            &mut a.find,
            &mut self.typing_field,
            FIND_FIELD,
            flat::Entry {
                max: 60,
                ..flat::Entry::filter("Find a dungeon")
            },
        );
        if a.find != before {
            a.scroll = 0.0;
        }
        if ui.ctx.over_quiet(&field) {
            ui.tip(
                "Find a dungeon",
                &["Type part of its name, its landblock such as 01E1, or its entrance's coordinates."],
            );
        }
        // Looked for again only once the words or the list have changed.
        let same = |f: &(String, Arc<Vec<Entry>>, _)| f.0 == a.find && Arc::ptr_eq(&f.1, entries);
        if !a.found.as_ref().is_some_and(same) {
            let words: Vec<String> = a.find.split_whitespace().map(str::to_lowercase).collect();
            let found = (0..entries.len())
                .filter(|i| entries[*i].matches(&words))
                .collect();
            a.found = Some((a.find.clone(), Arc::clone(entries), found));
        }
        let found = a.found.as_ref().map_or(&[][..], |f| &f.2);
        let count = match found.len() {
            0 if entries.is_empty() => "No list for this world".to_owned(),
            0 => "No dungeon matches".to_owned(),
            1 => "1 dungeon".to_owned(),
            n => format!("{n} dungeons"),
        };
        let line_h = ui.px(18.0);
        let t = ui.t;
        flat::label(ui, r.x + ui.px(2.0), field.bottom(), line_h, &count, t.dim);
        a.texts.push(count);
        let top = field.bottom() + line_h;
        let area = Rect::new(r.x, top, r.w, r.bottom() - top);
        flat::fill(ui, area, flat::RADIUS, t.inset);
        flat::edge(ui, area, flat::RADIUS, t.line);
        ui.note("dungeons", area);
        let area = area.inset(ui.px(3.0));
        let row_h = ui.px(ROW);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: two thousand rows.
        let all = found.len() as f32 * row_h;
        let bar = flat::scroll(ui, "dungeons scroll", area, all, &mut a.scroll);
        let first = usize::try_from(pyreal_primitives::num::to_i32((a.scroll / row_h).floor()))
            .unwrap_or(0);
        let mut chosen = (entered && found.len() == 1).then(|| entries[found[0]].block);
        ui.flush_text();
        ui.p.list.push_clip(area);
        for (i, e) in found.iter().map(|i| &entries[*i]).enumerate().skip(first) {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: two thousand rows.
            let y = area.y + i as f32 * row_h - a.scroll;
            if y >= area.bottom() {
                break;
            }
            let row = Rect::new(area.x, y, area.w - bar, row_h);
            let label = e.label();
            let on = shown == Some(e.block);
            if flat::menu_row(
                ui,
                &format!("dungeon {:04X}", e.block),
                row,
                &label,
                on,
                Look::Plain,
            ) {
                chosen = Some(e.block);
            }
            if ui.ctx.input.hover(&row) {
                let landblock = format!("Landblock {:04X}.", e.block);
                let entrance = format!("Entrance at {}.", e.entrance);
                let lines: &[&str] = if e.entrance.is_empty() {
                    &[&landblock]
                } else {
                    &[&entrance, &landblock]
                };
                ui.tip(&label, lines);
            }
        }
        ui.flush_text();
        ui.p.list.pop_clip();
        if let Some(block) = chosen {
            a.picked = Some(block);
        }
    }

    /// The level to show of `floors`, the view set afresh for another part; `player` is the
    /// player's level where they are in it.
    fn atlas_sight(&mut self, floors: &Floors, player: Option<usize>) -> usize {
        let a = &mut self.dungeon_atlas;
        if a.part != Some(floors.part()) {
            a.part = Some(floors.part());
            a.drag = None;
            a.sight = Sight::default();
        }
        let start = player.unwrap_or_else(|| first_level(&a.lookup, floors));
        a.sight.level_shown(floors, start)
    }

    /// The map: its picture, its marks and, in the player's own dungeon, what the game has sent.
    fn atlas_map(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        state: &GameState,
        floors: &Floors,
        area: Rect,
        (level, player): (usize, Option<usize>),
    ) {
        let t = ui.t;
        flat::fill(ui, area.inset(-1.0), flat::RADIUS, t.line);
        ui.p.fill(area, 0xFF2D_2825);
        ui.note("map", area);
        ui.flush_text();
        let note = dungeon_marks::original_way(state.server_id.as_deref());
        let radar = self.options_page.awareness;
        let side = ui.px(flat::CHIP + 6.0);
        let legend = dv::rotate_rect(area, side, ui.px(6.0));
        let mouse = ui.ctx.input.mouse;
        let a = &mut self.dungeon_atlas;
        let free = ui.ctx.over(&area)
            && !legend.contains(mouse.0, mouse.1)
            && !a.legend_at.is_some_and(|r| r.contains(mouse.0, mouse.1));
        let (w, s, e, n) = floors.bounds;
        let whole = ((w + e) / 2.0, (s + n) / 2.0);
        let (x, y, _) = state.local.unwrap_or((0.0, 0.0, 0.0));
        // Zoomed all the way out the dungeon stands in the middle; nearer, the player does.
        let rest = if player.is_some() && a.sight.zoom > dv::ZOOM.0 {
            (x, y)
        } else {
            whole
        };
        let view =
            |sight: &Sight| View::of(floors, area, sight.centre.unwrap_or(rest), sight.zoom, 0.0);
        if free && ui.ctx.input.wheel != 0.0 {
            // The spot under the pointer stays under it.
            let spot = view(&a.sight).under(mouse);
            a.sight.wheel(ui.ctx.input.wheel);
            let now = view(&a.sight);
            let (ox, oy) = now.under(mouse);
            a.sight.centre = Some((now.centre.0 + spot.0 - ox, now.centre.1 + spot.1 - oy));
        }
        if free && ui.ctx.input.clicked(&area) {
            a.drag = Some((mouse, false));
        }
        if let Some((from, moved)) = a.drag {
            let by = (mouse.0 - from.0, mouse.1 - from.1);
            if !ui.ctx.input.down[0] {
                a.drag = None;
            } else if moved || hypotf(by.0, by.1) > ui.px(DRAG_AFTER) {
                let at = view(&a.sight);
                a.sight.pan(&at, by);
                a.drag = Some((mouse, true));
            }
        }
        let scene = Scene {
            floors,
            view: view(&a.sight),
            area,
            level,
            player: player.unwrap_or(level),
            shows: Shows {
                route: false,
                all_levels: a.settings.all_levels,
                ..Shows::default()
            },
            seen: None,
            k: ui.k,
            pointer: free.then_some(mouse),
        };
        ui.p.list.push_clip(area);
        dv::picture(ui.p, &mut a.lookup.map, &scene);
        let stair = dv::stairs(&scene);
        let (named, live) = if player.is_some() {
            dv::marks(ui.p, &scene, state, radar, &[])
        } else {
            (None, Vec::new())
        };
        let you = state.standing().filter(|_| player.is_some());
        let place = dungeon_marks::draw(ui.p, &scene, &a.lookup.map.places, &live, you);
        if player.is_some() {
            dv::you(ui.p, &scene, state);
        }
        ui.p.list.pop_clip();
        if let Some((title, lines)) = named.or(place).or(stair.map(|s| (s, Vec::new()))) {
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            ui.tip(&title, &lines);
        }
        a.legend_at = legend_key(
            ui,
            &scene,
            (&a.lookup.map.places, radar, note),
            legend,
            &mut a.settings.legend,
        );
    }

    /// The bottom row: the levels, the zoom and Fit, and Follow in the player's own dungeon.
    fn atlas_foot(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        row: Rect,
        floors: &Floors,
        (shown, inside): (usize, bool),
        state: &GameState,
    ) {
        let gap = ui.px(GAP);
        let a = &mut self.dungeon_atlas;
        let open: Vec<usize> = (0..floors.levels.len()).collect();
        let (count, level) = dungeon::place_among(&open, shown);
        let mut x = row.x;
        let key = |ui: &Ui<'_, '_, '_>, x: &mut f32| {
            let r = Rect::new(*x, row.y, ui.px(27.0), row.h);
            *x = r.right() + ui.px(2.0);
            r
        };
        for (name, g, can, up, tip) in [
            (
                "up",
                Glyph::CaretUp,
                level + 1 < count,
                true,
                "Up one level",
            ),
            ("down", Glyph::CaretDown, level > 0, false, "Down one level"),
        ] {
            let r = key(ui, &mut x);
            let look = if can { Look::Plain } else { Look::Off("") };
            if flat::icon_key(ui, name, r, g, look, None, tip) {
                a.sight.step(shown, up, &open);
            }
        }
        let words = format!("Level {} of {count}", count - level);
        let t = ui.t;
        x += gap;
        x += flat::label(ui, x, row.y, row.h, &words, t.dim) + gap * 2.0;
        a.texts.push(words);
        let all = a.settings.all_levels;
        if let Some(on) = Self::dungeon_check(
            ui,
            ("all levels", &mut x, row.y),
            "Show All Levels",
            (all, Look::Plain),
            "Every level shows faint behind the one shown.",
        ) {
            a.settings.all_levels = on;
        }
        x += gap;
        let (least, most) = dv::ZOOM;
        for (name, g, can, turned, tip) in [
            (
                "zoom out",
                Glyph::Minus,
                a.sight.zoom > least,
                -1.0,
                "Zoom Out",
            ),
            ("zoom in", Glyph::Plus, a.sight.zoom < most, 1.0, "Zoom In"),
        ] {
            let r = key(ui, &mut x);
            let look = if can { Look::Plain } else { Look::Off("") };
            if flat::icon_key(ui, name, r, g, look, None, tip) {
                a.sight.wheel(turned);
            }
        }
        x += gap;
        let r = Rect::new(x, row.y, Self::dungeon_key_w(ui, "Fit"), row.h);
        x = r.right() + gap * 2.0;
        if Self::dungeon_key(
            ui,
            "fit",
            r,
            "Fit",
            Look::Plain,
            "The whole dungeon in view.",
        ) {
            let level = a.sight.level;
            a.sight = Sight {
                level,
                ..Sight::default()
            };
        }
        if inside {
            let follows = a.sight.is_here() && a.sight.zoom > least;
            if let Some(on) = Self::dungeon_check(
                ui,
                ("follow", &mut x, row.y),
                "Follow",
                (follows, Look::Plain),
                "Keep the map on you and on your level, zoomed in. Dragging the map turns this off.",
            ) {
                let zoom = a.sight.zoom;
                a.sight.here();
                a.sight.zoom = if on { zoom.max(2.5) } else { zoom };
                if !on {
                    a.sight.centre = state.local.map(|(x, y, _)| (x, y));
                }
            }
        }
    }

    /// `/ra atlas` with the words after it: hide closes the window, and any others are looked for.
    pub(super) fn atlas_word(&mut self, rest: &str, now: f64) {
        match rest {
            "hide" | "close" | "off" => {
                self.close(WindowId::DungeonAtlas);
                return;
            }
            // The last three are RynthAi's own words for its folder of pictures.
            "" | "show" | "open" | "on" | "folder" | "scan" | "announce" => {}
            words => self.dungeon_atlas.look_for(words),
        }
        self.open(WindowId::DungeonAtlas, now);
    }
}
