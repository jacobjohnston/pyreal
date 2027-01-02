//! RynthVision's window, in RynthSuite's look: quick switches for its ground overlays, light and
//! gains, and the markers. The Settings key opens the same page of `RynthSuite` Settings. `/rv` is answered here too.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use pyreal_client_contract::feedback::Feedback;
use pyreal_client_contract::UiRequest;
use pyreal_client_model::chat::text_type;
use pyreal_primitives::Position;
use pyreal_rynthai_panel::flat::{self, Entry, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::crafting::wrapped;
use super::rynth_settings::{GAINS_TAB, LIGHT_TAB, MARKERS_TAB, TERRAIN_TAB};
use super::{WindowId, Windows};
use crate::draw::Rect;
use crate::land_view::{self, Strength};
use crate::rynth_vision::light::{self, Place, Scope, Tone};
use crate::rynth_vision::markers::{self, Marker, Markers};
use crate::rynth_vision::words::{self, LightWord, MarkWord, Word};
use crate::rynth_vision::{self as vision, Settings};
use crate::ui::gains::Gain;
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;
use crate::ui::waypoint::distance_text;
use crate::ui::Outcome;

/// The marker's name box.
const NAME_FIELD: u32 = 0x0C4A_B000;
/// The window's tabs, by the name of the page of settings each opens.
const TABS: [&str; 4] = [TERRAIN_TAB, LIGHT_TAB, MARKERS_TAB, GAINS_TAB];
const LIGHT: usize = 1;
const MARKERS: usize = 2;
/// How often the markers' file is looked at, seconds: another client may have saved it.
const LOOK_EVERY: f64 = 10.0;
/// The most markers `/rv mark list` tells.
const LIST_MOST: usize = 20;
const NOT_HERE: &str = "You aren't in the world yet.";
const FULL: &str = "This server has 500 markers. Remove one first.";

/// Where the character is this frame, as the client tells it.
#[derive(Debug, Clone, Default)]
pub struct Here {
    pub at: Option<Position>,
    pub place: Place,
    /// The world's ambient light without the light and with it, `0xRRGGBB`.
    pub ambient: Option<(u32, u32)>,
    /// The selected thing's name and place, while it stands in the world.
    pub selected: Option<(String, Position)>,
}

/// The window, and the markers behind it.
#[derive(Debug, Default)]
pub struct VisionWindow {
    pub tab: usize,
    pub markers: Markers,
    pub here: Here,
    /// The name this server's markers are kept under.
    pub server: String,
    /// The words after each `/rv` not yet answered.
    pub commands: Vec<String>,
    /// The markers' file, when it was last read or written, and when to look at it next.
    file: Option<PathBuf>,
    seen: Option<SystemTime>,
    look_at: f64,
    name: String,
    picked: Option<String>,
    scroll: f32,
    /// The window's controls and words this frame, for tests.
    pub controls: Vec<(String, Rect)>,
    pub texts: Vec<String>,
}

impl VisionWindow {
    /// The suite's folder, which RynthVision keeps its own folder in.
    pub fn set_folder(&mut self, suite: &Path) {
        let file = suite.join("RynthVision").join("rynthvision-markers.txt");
        if self.file.as_ref() != Some(&file) {
            self.markers = Markers::default();
            (self.file, self.seen, self.look_at) = (Some(file), None, 0.0);
        }
    }

    /// Takes in the file where it changed since it was last read.
    fn take_in(&mut self) {
        let Some(file) = &self.file else { return };
        let Ok(changed) = std::fs::metadata(file).and_then(|m| m.modified()) else {
            return;
        };
        if self.seen == Some(changed) {
            return;
        }
        if let Some(text) = pyreal_rynth_oracle::files::read(file) {
            self.seen = Some(changed);
            self.markers.merge(Markers::parse(&text));
        }
    }

    /// Saves the markers over the file, with what another client saved to it taken in first.
    fn save(&mut self) -> Result<(), String> {
        self.seen = None;
        self.take_in();
        let Some(file) = &self.file else {
            return Err("There is no folder to save the markers in.".to_owned());
        };
        pyreal_rynth_oracle::files::write(file, &self.markers.to_text())
            .map_err(|e| format!("The markers weren't saved: {e}"))?;
        self.seen = std::fs::metadata(file).and_then(|m| m.modified()).ok();
        Ok(())
    }

    /// The markers to draw from where the character stands, nearest first.
    #[must_use]
    pub fn near(&self, s: &Settings) -> Vec<(Marker, f32)> {
        match &self.here.at {
            Some(at) if s.markers => self.markers.near(&self.server, at, s.marker_range),
            _ => Vec::new(),
        }
    }

    pub(super) fn takes_escape(&self) -> bool {
        self.picked.is_some()
    }
}

/// The name the markers of the server the character is on are kept under.
#[must_use]
pub fn server_of(state: &GameState) -> String {
    state.world.clone().unwrap_or_else(|| state.address.clone())
}

/// A change to one marker, from the window or `/rv`.
enum Change {
    Remove,
    Rename(String),
}

impl Windows {
    /// RynthVision's frame, its window open or not: the markers' file read again and `/rv`
    /// answered.
    pub fn rynth_vision_follow(&mut self, state: &GameState, now: f64, out: &mut Outcome) {
        if !self.rynthsuite {
            self.vision.commands.clear();
            return;
        }
        self.vision.server = server_of(state);
        if let (Some((name, _)), Some(t)) = (&mut self.vision.here.selected, &state.target) {
            name.clone_from(&t.name);
        }
        if now >= self.vision.look_at {
            self.vision.look_at = now + LOOK_EVERY;
            self.vision.take_in();
        }
        for line in std::mem::take(&mut self.vision.commands) {
            for text in self.vision_word(&line, state, now, out) {
                out.requests.push(UiRequest::DisplayChatText {
                    feedback: Feedback::LOCAL,
                    channel: text_type::DEFAULT,
                    text,
                });
            }
        }
    }

    /// What the dungeon light does now, for its page of settings.
    pub(super) fn vision_light_says(&self) -> String {
        let here = &self.vision.here;
        self.options_page
            .vision
            .light
            .status(here.place, here.ambient)
    }

    /// One of RynthVision's settings set and saved.
    fn vision_set(&mut self, key: &str, value: String, out: &mut Outcome) {
        if !self.options_page.vision.set(key, &value) {
            self.options_page.land_view.set(key, &value);
        }
        out.settings.push((key.to_owned(), value));
    }

    fn show_vision(&mut self, tab: usize, now: f64) {
        self.vision.tab = tab;
        self.open(WindowId::RynthVision, now);
    }

    /// Its markers, for the page of settings' Open.
    pub(super) fn show_vision_markers(&mut self, now: f64) {
        self.show_vision(MARKERS, now);
    }

    /// `/rv` with `line` after it: the answer's lines.
    fn vision_word(
        &mut self,
        line: &str,
        state: &GameState,
        now: f64,
        out: &mut Outcome,
    ) -> Vec<String> {
        let on_off = |on: bool| if on { "on" } else { "off" };
        let (l, v) = (self.options_page.land_view, self.options_page.vision);
        let mut turn = |w: &mut Self, name: &str, key: &str, on: bool| {
            w.vision_set(key, on.to_string(), out);
            vec![format!("{name} {}.", on_off(on))]
        };
        match words::read(line) {
            Word::Say(text) => vec![text],
            Word::State => vec![
                format!(
                    "RynthVision: radar rings {}, unclimbable slopes {}, impassable water {}, dungeon light {}, markers {}.",
                    on_off(v.ring),
                    on_off(l.slopes),
                    on_off(l.water),
                    on_off(v.light.on),
                    on_off(v.markers)
                ),
                words::USAGE.to_owned(),
            ],
            Word::Show => {
                self.open(WindowId::RynthVision, now);
                Vec::new()
            }
            Word::Radar => turn(self, "Radar rings", vision::RING_KEY, !v.ring),
            Word::Slopes => turn(self, "Unclimbable slopes", land_view::SLOPES_KEY, !l.slopes),
            Word::Water => turn(self, "Impassable water", land_view::WATER_KEY, !l.water),
            Word::Traps => turn(self, "Traps and hazard floors", land_view::TRAPS_KEY, !l.traps),
            Word::Gains(gain, on) => {
                let each = [
                    (Gain::Experience, vision::XP_KEY, v.xp),
                    (Gain::Luminance, vision::LUMINANCE_KEY, v.luminance),
                    (Gain::Radiance, vision::RADIANCE_KEY, v.radiance),
                ];
                // Turned over together, they are all off once any was on.
                let any = each.iter().any(|(_, _, was)| *was);
                each.iter()
                    .filter(|(g, _, _)| gain.is_none_or(|one| one == *g))
                    .flat_map(|(g, key, was)| {
                        let to = on.unwrap_or(if gain.is_some() { !was } else { !any });
                        turn(self, &format!("{} gains", g.word()), key, to)
                    })
                    .collect()
            }
            Word::Light(word) => self.vision_light_word(&word, now, out),
            Word::Mark(word) => self.vision_mark_word(word, state, now, out),
        }
    }

    fn vision_light_word(&mut self, word: &LightWord, now: f64, out: &mut Outcome) -> Vec<String> {
        let was = self.options_page.vision.light;
        match word {
            LightWord::Show => {
                self.show_vision(LIGHT, now);
                return Vec::new();
            }
            LightWord::Status => return vec![was.summary(), self.vision_light_says()],
            LightWord::Switch(on) => {
                let on = on.unwrap_or(!was.on);
                self.vision_set(vision::LIGHT_KEY, on.to_string(), out);
            }
            // A strength asked for is a light asked for.
            LightWord::Strength(n) => {
                self.vision_set(vision::LIGHT_STRENGTH_KEY, n.to_string(), out);
                self.vision_set(vision::LIGHT_KEY, "true".to_owned(), out);
            }
            LightWord::Scope(s) => {
                self.vision_set(vision::LIGHT_SCOPE_KEY, s.word().to_owned(), out);
            }
            LightWord::Tone(t) => {
                self.vision_set(vision::LIGHT_COLOUR_KEY, t.word().to_owned(), out);
            }
        }
        vec![self.options_page.vision.light.summary()]
    }

    fn vision_mark_word(
        &mut self,
        word: MarkWord,
        state: &GameState,
        now: f64,
        out: &mut Outcome,
    ) -> Vec<String> {
        let server = server_of(state);
        let v = self.options_page.vision;
        let shown = |on: bool, range: f32| {
            format!(
                "Markers {}, seen within {}.",
                if on { "on" } else { "off" },
                distance_text(f64::from(range))
            )
        };
        match word {
            MarkWord::Show => {
                self.show_vision(MARKERS, now);
                return Vec::new();
            }
            MarkWord::Switch(on) => {
                self.vision_set(vision::MARKERS_KEY, on.to_string(), out);
                return vec![shown(on, v.marker_range)];
            }
            MarkWord::Range(n) => {
                self.vision_set(vision::MARKER_RANGE_KEY, n.to_string(), out);
                return vec![shown(v.markers, self.options_page.vision.marker_range)];
            }
            _ if !state.in_world => return vec![NOT_HERE.to_owned()],
            _ => {}
        }
        let at = self.vision.here.at;
        let said = match word {
            MarkWord::Status => {
                let n = self.vision.markers.of(&server).count();
                return vec![
                    format!("{} {n} on this server.", shown(v.markers, v.marker_range)),
                    words::MARK_USAGE.to_owned(),
                ];
            }
            MarkWord::List => return self.vision_list(&server),
            MarkWord::Here(name) => self.vision_mark(&server, &name, false),
            MarkWord::Target(name) => self.vision_mark(&server, &name, true),
            MarkWord::Remove(name) => {
                self.vision_change(&server, &name, at.as_ref(), Change::Remove)
            }
            MarkWord::Rename(name, to) => {
                self.vision_change(&server, &name, at.as_ref(), Change::Rename(to))
            }
            MarkWord::Show | MarkWord::Switch(_) | MarkWord::Range(_) => return Vec::new(),
        };
        vec![said.unwrap_or_else(|e| e)]
    }

    fn vision_list(&self, server: &str) -> Vec<String> {
        let listed = self
            .vision
            .markers
            .listed(server, self.vision.here.at.as_ref());
        if listed.is_empty() {
            return vec![
                "No markers on this server yet. /rv mark <name> marks where you stand.".to_owned(),
            ];
        }
        let mut lines = vec![format!("Markers on this server: {}.", listed.len())];
        lines.extend(listed.iter().take(LIST_MOST).map(|(m, far)| {
            let far = far.map_or_else(
                || "in another place".to_owned(),
                |d| distance_text(f64::from(d)),
            );
            format!("  {}, {far}", m.name)
        }));
        if listed.len() > LIST_MOST {
            lines.push(format!(
                "  and {} more in the RynthVision window.",
                listed.len() - LIST_MOST
            ));
        }
        lines
    }

    /// Marks where the character stands, or the `selected` thing.
    fn vision_mark(&mut self, server: &str, name: &str, selected: bool) -> Result<String, String> {
        let w = &mut self.vision;
        let (name, at) = if selected {
            let (own, at) = w
                .here
                .selected
                .clone()
                .ok_or("Select something in the world first.")?;
            (
                if name.trim().is_empty() {
                    own
                } else {
                    name.to_owned()
                },
                at,
            )
        } else {
            (name.to_owned(), w.here.at.ok_or(NOT_HERE)?)
        };
        let made = w
            .markers
            .add(server, &name, &at, SystemTime::now())
            .ok_or(FULL)?;
        w.save()?;
        let hidden = if self.options_page.vision.markers {
            ""
        } else {
            " Markers are hidden: /rv mark on shows them."
        };
        Ok(format!("Marked '{}'.{hidden}", made.name))
    }

    /// Changes the marker `name` names.
    fn vision_change(
        &mut self,
        server: &str,
        name: &str,
        here: Option<&Position>,
        change: Change,
    ) -> Result<String, String> {
        let m = self
            .vision
            .markers
            .pick(server, name, here)
            .ok_or_else(|| format!("No marker called '{name}' on this server."))?;
        let said = match &change {
            Change::Remove => format!("Removed the marker '{}'.", m.name),
            Change::Rename(to) => format!("'{}' is now '{}'.", m.name, markers::clean(to)),
        };
        self.vision_apply(&m.id, change)?;
        Ok(said)
    }

    fn vision_apply(&mut self, id: &str, change: Change) -> Result<(), String> {
        let (w, now) = (&mut self.vision, SystemTime::now());
        let any = match change {
            Change::Remove => w.markers.remove(id, now),
            Change::Rename(to) => w.markers.rename(id, &to, now),
        };
        if any {
            w.save()?;
        }
        Ok(())
    }

    /// The window's body, in RynthSuite's look at the RynthAi panel's size.
    pub(super) fn rynth_vision_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        panel: Rect,
        out: &mut Outcome,
    ) {
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let size = self.drawn_size();
        let now = ctx.time;
        let pressed = ctx.input.pressed[0] || ctx.input.pressed[1];
        let mut ui = Ui::with_theme(p, &mut ctx.kit, size, theme);
        let (gap, ctl) = (ui.px(6.0), ui.px(flat::CONTROL_H));
        let key = Rect::new(panel.right() - ctl, panel.y, ctl, ctl);
        let tab = self.vision.tab.min(TABS.len() - 1);
        let tabs = Rect::new(panel.x, panel.y, key.x - gap - panel.x, ctl);
        if let Some(chosen) = flat::tabs(&mut ui, "tab", tabs, &TABS, Some(tab), None) {
            self.vision.tab = chosen;
        }
        if flat::icon_key(
            &mut ui,
            "Settings",
            key,
            Glyph::Gear,
            Look::Plain,
            None,
            "Settings\nOpens this page of RynthSuite Settings.",
        ) {
            self.rynth_settings.show_tab(TABS[tab]);
            self.open(WindowId::RynthSettings, now);
        }
        let top = tabs.bottom() + ui.px(8.0);
        let body = Rect::new(panel.x, top, panel.w, (panel.bottom() - top).max(0.0));
        match tab {
            0 => self.vision_terrain(&mut ui, body, out),
            LIGHT => self.vision_light(&mut ui, body, out),
            MARKERS => self.vision_markers(&mut ui, body, state, out),
            _ => self.vision_gains(&mut ui, body, out),
        }
        ui.flush_text();
        let (controls, texts, tip) = ui.finish();
        self.vision.controls = controls;
        self.vision.texts = texts;
        if tip.is_some() {
            self.tip = tip;
        }
        if ctx.input.hover(&panel) && pressed {
            ctx.input.captured = true;
        }
    }

    /// Switches down from `y`, each with what it does on hover; where the next line starts.
    fn vision_checks(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        (x, mut y, w): (f32, f32, f32),
        rows: &[(&str, &str, bool, &str)],
        out: &mut Outcome,
    ) -> f32 {
        let h = ui.px(flat::CONTROL_H);
        for (name, key, on, tip) in rows {
            let r = Rect::new(x, y, w, h);
            if let Some(on) = flat::check(ui, name, r, name, *on, Look::Plain) {
                self.vision_set(key, on.to_string(), out);
            }
            if ui.ctx.over_quiet(&r) {
                ui.tip(name, &[tip]);
            }
            y += h + ui.px(4.0);
        }
        y
    }

    /// A slider over `(least, most)` with its caption before it and `shown` after it; the value
    /// it is dragged to, in whole steps.
    #[allow(clippy::too_many_arguments)]
    fn vision_slider(
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        (x, y, w): (f32, f32, f32),
        value: f32,
        (least, most): (f32, f32),
        step: f32,
        shown: &str,
    ) -> Option<f32> {
        let h = ui.px(flat::CONTROL_H);
        let (before, after) = (ui.px(92.0), ui.px(54.0));
        let style = ui.style(Face::Narrow11, ui.t.dim, 0.0);
        ui.text(style, x, y, h, name);
        let track = Rect::new(x + before, y, (w - before - after).max(ui.px(40.0)), h);
        let along = (value - least) / (most - least);
        let to = flat::slider(ui, name, track, along, Look::Plain);
        let style = ui.style(Face::Narrow11, ui.t.text, 0.0);
        ui.text(style, track.right() + ui.px(8.0), y, h, shown);
        to.map(|t| ((least + t * (most - least)) / step).round() * step)
            .filter(|v| (v - value).abs() > f32::EPSILON)
    }

    /// A note's lines from `y`; where the next line starts.
    fn vision_note(ui: &mut Ui<'_, '_, '_>, (x, mut y, w): (f32, f32, f32), text: &str) -> f32 {
        let h = ui.px(16.0);
        let style = ui.style(Face::Narrow11, ui.t.dim, 0.0);
        for line in wrapped(ui, &style, w, text) {
            ui.text(style, x, y, h, &line);
            y += h;
        }
        y + ui.px(4.0)
    }

    fn vision_terrain(&mut self, ui: &mut Ui<'_, '_, '_>, r: Rect, out: &mut Outcome) {
        let l = self.options_page.land_view;
        let v = self.options_page.vision;
        let y = flat::section(ui, r.x, r.y, r.w, "Ground Overlays");
        let rows = [
            (
                "Unclimbable Slopes",
                land_view::SLOPES_KEY,
                l.slopes,
                "Color ground too steep to climb.",
            ),
            (
                "Impassable Water",
                land_view::WATER_KEY,
                l.water,
                "Color water your character can't enter.",
            ),
            (
                "Traps And Hazard Floors",
                land_view::TRAPS_KEY,
                l.traps,
                "Color hidden traps and the lava and acid floors that navigation keeps away from.",
            ),
            (
                "Radar Rings",
                vision::RING_KEY,
                v.ring,
                "Draw the radar's rings on the land around you, at the distances chosen for Radar Rings in Settings > Interface. They show outdoors.",
            ),
        ];
        let y = self.vision_checks(ui, (r.x, y, r.w), &rows, out);
        let look = Rect::new(r.x, y, ui.px(180.0).min(r.w), ui.px(flat::CONTROL_H));
        let chosen = Some(l.look.pick());
        if let Some(i) = flat::tabs(ui, "look", look, &["Subtle", "Visible"], chosen, None) {
            let word = Strength::from_pick(i).word().to_owned();
            self.vision_set(land_view::LOOK_KEY, word, out);
        }
    }

    fn vision_light(&mut self, ui: &mut Ui<'_, '_, '_>, r: Rect, out: &mut Outcome) {
        let s = self.options_page.vision.light;
        let step = ui.px(flat::CONTROL_H + 8.0);
        let rows = [(
            "Dungeon Light",
            vision::LIGHT_KEY,
            s.on,
            "Brighten dark places so you can see without a torch. Only your own screen changes.",
        )];
        let mut y = self.vision_checks(ui, (r.x, r.y, r.w), &rows, out) + ui.px(4.0);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: 0 to 100.
        let (strength, most) = (s.strength as f32, light::STRENGTH.1 as f32);
        if let Some(to) = Self::vision_slider(
            ui,
            "Strength",
            (r.x, y, r.w),
            strength,
            (0.0, most),
            1.0,
            &format!("{}%", s.strength),
        ) {
            self.vision_set(vision::LIGHT_STRENGTH_KEY, to.to_string(), out);
        }
        y += step;
        let h = ui.px(flat::CONTROL_H);
        let tones = Rect::new(r.x, y, r.w, h);
        let names = ["White", "Torch", "Moon"];
        if let Some(i) = flat::tabs(ui, "tone", tones, &names, Some(s.tone as usize), None) {
            let tone = Tone::ALL.get(i).copied().unwrap_or_default();
            self.vision_set(vision::LIGHT_COLOUR_KEY, tone.word().to_owned(), out);
        }
        y += step;
        let places = Rect::new(r.x, y, r.w, h);
        let names = ["Dungeons", "Indoors", "Everywhere"];
        if let Some(i) = flat::tabs(ui, "where", places, &names, Some(s.scope as usize), None) {
            let scope = Scope::ALL.get(i).copied().unwrap_or_default();
            self.vision_set(vision::LIGHT_SCOPE_KEY, scope.word().to_owned(), out);
        }
        y += step;
        let says = self.vision_light_says();
        Self::vision_note(ui, (r.x, y, r.w), &says);
    }

    fn vision_gains(&mut self, ui: &mut Ui<'_, '_, '_>, r: Rect, out: &mut Outcome) {
        let v = self.options_page.vision;
        let y = flat::section(ui, r.x, r.y, r.w, "Gains Over Your Character");
        let rows = [
            (
                "Experience",
                vision::XP_KEY,
                v.xp,
                "Show the experience you gain as a number that rises over your character.",
            ),
            (
                "Luminance",
                vision::LUMINANCE_KEY,
                v.luminance,
                "Show the luminance you gain as a number that rises over your character.",
            ),
            (
                "Radiance",
                vision::RADIANCE_KEY,
                v.radiance,
                "Show the Radiance you gain, on servers that have it.",
            ),
        ];
        let y = self.vision_checks(ui, (r.x, y, r.w), &rows, out);
        Self::vision_note(
            ui,
            (r.x, y + ui.px(4.0), r.w),
            "Damage, healing, health bars and names over creatures are in Settings > Interface.",
        );
    }

    #[allow(clippy::too_many_lines)]
    fn vision_markers(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        r: Rect,
        state: &GameState,
        out: &mut Outcome,
    ) {
        let v = self.options_page.vision;
        let server = server_of(state);
        let (gap, h) = (ui.px(6.0), ui.px(flat::CONTROL_H));
        let rows = [(
            "Show Markers",
            vision::MARKERS_KEY,
            v.markers,
            "Draw your markers in the world: a ring on the ground with the name and distance above it.",
        )];
        let mut y = self.vision_checks(ui, (r.x, r.y, r.w), &rows, out);
        if let Some(to) = Self::vision_slider(
            ui,
            "Marker Range",
            (r.x, y, r.w),
            v.marker_range,
            markers::RANGE,
            10.0,
            &distance_text(f64::from(v.marker_range)),
        ) {
            self.vision_set(vision::MARKER_RANGE_KEY, to.to_string(), out);
        }
        y += h + ui.px(8.0);
        // The picked marker, while it is still there.
        let picked = self
            .vision
            .picked
            .clone()
            .and_then(|id| self.vision.markers.get(&id).cloned());
        if picked.is_none() {
            self.vision.picked = None;
        }
        let mut said: Option<Result<(), String>> = None;
        let mut name = self.vision.name.clone();
        let entered = flat::entry(
            ui,
            "name",
            Rect::new(r.x, y, r.w, h),
            &mut name,
            &mut self.typing_field,
            NAME_FIELD,
            Entry {
                hint: "Marker name",
                max: markers::MAX_NAME,
                ..Entry::words()
            },
        );
        self.vision.name = name;
        y += h + gap;
        let half = (r.w - gap) / 2.0;
        let (left, right) = (
            Rect::new(r.x, y, half, h),
            Rect::new(r.x + half + gap, y, half, h),
        );
        if let Some(m) = &picked {
            let named = !self.vision.name.trim().is_empty();
            let look = if named {
                Look::Plain
            } else {
                Look::Off("Type a name first.")
            };
            let rename = flat::key_tip(
                ui,
                "Rename",
                left,
                "Rename",
                look,
                "Rename\nGives the chosen marker this name.",
            );
            if (rename || entered) && named {
                let to = self.vision.name.clone();
                said = Some(self.vision_apply(&m.id, Change::Rename(to)));
                self.vision_let_go();
            }
            if flat::key_tip(
                ui,
                "Done",
                right,
                "Done",
                Look::Plain,
                "Done\nLeaves the chosen marker as it is.",
            ) {
                self.vision_let_go();
            }
        } else {
            let here = if state.in_world && self.vision.here.at.is_some() {
                Look::Plain
            } else {
                Look::Off(NOT_HERE)
            };
            let selected = if self.vision.here.selected.is_some() {
                Look::Plain
            } else {
                Look::Off("Select something in the world first.")
            };
            let mark = flat::key_tip(
                ui,
                "Mark Here",
                left,
                "Mark Here",
                here,
                "Mark Here\nPuts a marker where you stand. Without a name it is numbered.",
            );
            let target = flat::key_tip(ui, "Mark Selected", right, "Mark Selected", selected, "Mark Selected\nPuts a marker where the selected creature or object stands. Without a name it takes that one's.");
            if (mark || target || entered) && state.in_world {
                let name = std::mem::take(&mut self.vision.name);
                said = Some(self.vision_mark(&server, &name, target).map(|_| ()));
                if self.typing_field == NAME_FIELD {
                    self.typing_field = 0;
                }
            }
        }
        if let Some(Err(why)) = said {
            out.requests.push(UiRequest::DisplayChatText {
                feedback: Feedback::LOCAL,
                channel: text_type::DEFAULT,
                text: why,
            });
        }
        let top = left.bottom() + ui.px(8.0);
        let list = Rect::new(r.x, top, r.w, (r.bottom() - top).max(0.0));
        self.vision_marker_list(ui, list, &server, state, out);
    }

    /// The picked marker let go of, and its name with it.
    fn vision_let_go(&mut self) {
        self.vision.picked = None;
        self.vision.name.clear();
        if self.typing_field == NAME_FIELD {
            self.typing_field = 0;
        }
    }

    /// Escape in the window lets the picked marker go.
    pub(super) fn vision_escape(&mut self) -> bool {
        let any = self.vision.takes_escape();
        if any {
            self.vision_let_go();
        }
        any
    }

    fn vision_marker_list(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        area: Rect,
        server: &str,
        state: &GameState,
        out: &mut Outcome,
    ) {
        let t = ui.t;
        if !state.in_world {
            Self::vision_note(ui, (area.x, area.y, area.w), NOT_HERE);
            return;
        }
        let listed = self
            .vision
            .markers
            .listed(server, self.vision.here.at.as_ref());
        if listed.is_empty() {
            let none = "No markers on this server yet. Mark Here puts one where you stand.";
            Self::vision_note(ui, (area.x, area.y, area.w), none);
            return;
        }
        let row_h = ui.px(26.0);
        let w = area.w - ui.px(flat::SCROLL_W + 4.0);
        let side = ui.px(flat::CONTROL_H);
        let far_w = ui.px(64.0);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: at most 500 rows.
        let content = row_h * listed.len() as f32;
        flat::scroll(ui, "scroll", area, content, &mut self.vision.scroll);
        let offset = self.vision.scroll;
        ui.flush_text();
        ui.p.list.push_clip(area);
        let mut removed = None;
        for (n, (m, far)) in listed.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: at most 500 rows.
            let y = area.y - offset + n as f32 * row_h;
            let band = Rect::new(area.x, y, w, row_h);
            if band.bottom() < area.y || band.y > area.bottom() {
                ui.ctx.input.nav.note_hidden(band);
                continue;
            }
            let mark = flat::RowMark {
                selected: self.vision.picked.as_ref() == Some(&m.id),
                active: false,
            };
            flat::table_row(ui, band, n, mark);
            let cy = y + (row_h - side) / 2.0;
            let gone = Rect::new(band.right() - side - ui.px(2.0), cy, side, side);
            if flat::icon_key(
                ui,
                &format!("remove {n}"),
                gone,
                Glyph::Trash,
                Look::Danger,
                None,
                "Remove\nRemoves this marker.",
            ) {
                removed = Some(m.id.clone());
            }
            let far_x = gone.x - ui.px(6.0) - far_w;
            let name_x = band.x + ui.px(8.0);
            let name_w = far_x - name_x - ui.px(6.0);
            let style = ui.style(Face::Narrow11, t.text, 0.0);
            let fit = flat::fitted(ui, &style, &m.name, name_w);
            ui.text(style, name_x, y, row_h, &fit);
            let far = far.map_or_else(|| "elsewhere".to_owned(), |d| distance_text(f64::from(d)));
            let style = ui.style(Face::Narrow11, t.dim, 0.0);
            ui.text(style, far_x, y, row_h, &far);
            let words = Rect::new(band.x, y, gone.x - band.x, row_h);
            if ui.hit(&format!("marker {n}"), words, true).click {
                self.vision.picked = Some(m.id.clone());
                self.vision.name.clone_from(&m.name);
            }
            if ui.ctx.over_quiet(&words) {
                ui.tip(&m.name, &["Click to rename it."]);
            }
        }
        ui.flush_text();
        ui.p.list.pop_clip();
        if let Some(id) = removed {
            if self.vision.picked.as_ref() == Some(&id) {
                self.vision_let_go();
            }
            if let Err(text) = self.vision_apply(&id, Change::Remove) {
                out.requests.push(UiRequest::DisplayChatText {
                    feedback: Feedback::LOCAL,
                    channel: text_type::DEFAULT,
                    text,
                });
            }
        }
    }
}
