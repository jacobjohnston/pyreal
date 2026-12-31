//! RynthLua's window, RynthCore's LuaFace, in RynthSuite's look. The RynthAi panel's Lua key opens
//! it, and so does a script that waits for the player's yes. It has two tabs over one console:
//!
//! ```text
//!   [Scripts][Editor][Stop all]          1 running · RynthAi: loaded
//!    o  xp-tracker                  [Auto: off][Stop][Restart]
//!   xp-tracker  running                  [lock][Folder][Open in editor]
//!   Console · xp-tracker                              [Copy][Clear]
//!   [Lua to run inside xp-tracker (Enter)                    ][Exec]
//! ```
//!
//! What sits where and the words are RynthCore's; the question before a script's first run, what a
//! script may do, the lines that open the editor and the suggestions are Pyreal's.
//!
//! It only draws: the host's scripts come in a [`LuaView`] and what the player does goes out as
//! [`LuaRequest`]s.

mod editor;
mod words;

use std::sync::Arc;

use pyreal_client_contract::overlay::OverlayItem;
use pyreal_client_contract::window::{PopoutRequest, PopoutWindow};
use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::icons::mix;
use pyreal_rynthai_panel::theme::{fixed, Theme};
use pyreal_rynthai_panel::ui::{Face, Ui};
pub use pyreal_rynthai_panel::ScriptWindow;
use pyreal_ui_kit::draw::{Argb, DrawList};

use super::{WindowId, Windows};
use crate::draw::Rect;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;

/// When a script starts by itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LuaAuto {
    #[default]
    Off,
    /// With every character.
    Global,
    /// With the character in the world.
    Character,
}

/// One script of the list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LuaRow {
    pub name: String,
    pub description: String,
    /// It has a file; without one it is code run from the editor or `/lua exec`.
    pub file: bool,
    /// Its file is a folder's `index.lua`.
    pub folder: bool,
    pub running: bool,
    pub auto: LuaAuto,
    /// Why it last ended.
    pub ended: Option<String>,
    /// The last error it told.
    pub error: Option<String>,
    /// The keys of what it may do, and of what it was stopped from doing.
    pub may: Vec<&'static str>,
    pub denied: Vec<&'static str>,
}

/// The question before a script's first run, and again once its files changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LuaQuestion {
    pub name: String,
    pub changed: bool,
    /// The keys ticked for it before.
    pub ticked: Vec<&'static str>,
}

/// A script's console.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LuaConsole {
    pub name: String,
    /// A new number with each change.
    pub seq: u64,
    pub lines: Vec<String>,
}

/// The title strip over one of a script's own windows, in screen pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptStripView {
    pub rect: Rect,
    /// The close button, and whether the pointer is on it.
    pub close: Rect,
    pub over_close: bool,
    /// The same of its Pop Out button, where it has one: Dock on a window of its own.
    pub pop: Option<Rect>,
    pub over_pop: bool,
    pub out: bool,
    /// The window's name and its script's.
    pub name: String,
    pub script: String,
}

/// A script's window that is a window of the desktop's.
#[derive(Debug, Clone)]
pub struct ScriptPane {
    pub request: PopoutRequest,
    /// The window, once the window host has made it.
    pub window: Option<PopoutWindow>,
    /// What the script drew in it, under its strip and over it.
    pub under: Vec<OverlayItem>,
    pub over: Vec<OverlayItem>,
    /// Its strip, in the window's pixels, `scale` of them to one of the game window's.
    pub strip: ScriptStripView,
    pub scale: f32,
}

/// The scripts as the host has them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LuaView {
    pub rows: Vec<LuaRow>,
    pub question: Option<LuaQuestion>,
    /// What a script may be let do: each one's key and words.
    pub abilities: Vec<(&'static str, &'static str)>,
    /// What came of the last thing asked, and whether it is an error.
    pub said: Option<(String, bool)>,
    /// A character is in the world.
    pub character: bool,
    /// The console of [`LuaWindow::wanted_console`].
    pub console: Option<Arc<LuaConsole>>,
}

/// What the player asks of the scripts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LuaRequest {
    /// Start it from its file, again where it runs.
    Start(String),
    Stop(String),
    StopAll,
    Autostart(String, LuaAuto),
    /// Run a line inside a running script.
    Exec {
        name: String,
        code: String,
    },
    /// Run the editor's text as this script.
    Run {
        name: String,
        code: String,
    },
    Save {
        name: String,
        code: String,
    },
    Delete(String),
    Clear(String),
    /// The question's Run, with the keys ticked.
    Allow(Vec<&'static str>),
    Refuse,
    /// Let a script do something, or no longer.
    Grant {
        name: String,
        key: &'static str,
        on: bool,
    },
    /// Read the scripts folder again.
    Refresh,
    /// Show or hide a script's own window, by its number.
    ShowWindow {
        script: String,
        id: i64,
        on: bool,
    },
    /// Show the scripts folder in the system's file window.
    Folder,
    /// Hand over a script's text for the editor ([`LuaWindow::loaded`]).
    Open(String),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Scripts,
    Editor,
}

/// The smallest the window goes, RynthCore's, in RynthAi pixels with its frame.
const LEAST: (f32, f32) = (380.0, 360.0);
/// How far along its edges the corner the window is resized by reaches, in RynthAi pixels.
const GRIP: f32 = 22.0;

/// Where the window is held to be resized, its lower right at `(r, b)`: along both edges, in the
/// margin round its body, so that no key is under it.
fn grips((r, b): (f32, f32), px: f32) -> [Rect; 2] {
    let (long, wide) = (GRIP * px, flat::PAD * px);
    [
        Rect::new(r - long, b - wide, long, wide),
        Rect::new(r - wide, b - long, wide, long),
    ]
}

/// A window held by its lower right corner, from `held` on: the size the pointer gives it, in
/// RynthAi pixels, and whether it was let go. It stands at `(x, y)` on the screen and is `size`
/// layout units, `k` screen pixels each, drawn at `own` of the interface's size.
pub(super) fn drag_corner(
    ctx: &mut Ctx<'_>,
    held: &mut Option<(f32, f32)>,
    (x, y): (f32, f32),
    size: (f32, f32),
    (k, own): (f32, f32),
    least: (f32, f32),
) -> Option<((f32, f32), bool)> {
    let px = k * own;
    let corner = (x + size.0 * k, y + size.1 * k);
    let over = grips(corner, px).iter().any(|g| ctx.input.hover(g));
    let (mx, my) = ctx.input.mouse;
    if held.is_none() && ctx.input.pressed[0] && over {
        ctx.input.pressed[0] = false;
        *held = Some((corner.0 - mx, corner.1 - my));
    }
    let (dx, dy) = (*held)?;
    ctx.input.captured = true;
    let let_go = !ctx.input.down[0];
    if let_go {
        *held = None;
    }
    let want = (
        ((mx + dx - x) / px).max(least.0),
        ((my + dy - y) / px).max(least.1),
    );
    Some((want, let_go))
}

/// A window's size as the panel's settings keep it.
pub(super) fn whole((w, h): (f32, f32)) -> (i32, i32) {
    let whole = |n: f32| pyreal_primitives::num::to_i32(n.round());
    (whole(w), whole(h))
}

/// The corner's mark, in the margin round `panel`: an angle as the chat's, lit under the pointer
/// or while it is `held`.
pub(super) fn draw_corner(ui: &mut Ui<'_, '_, '_>, panel: Rect, theme: Theme, held: bool) {
    let pad = ui.px(flat::PAD);
    let (r, b) = (panel.right() + pad, panel.bottom() + pad);
    let over = grips((r, b), ui.px(1.0));
    let lit = held || over.iter().any(|g| ui.ctx.input.hover(g));
    let c = if lit { theme.accent } else { theme.dim };
    let (t, long) = (ui.px(2.0), ui.px(14.0));
    let (r, b) = (r - ui.px(3.0), b - ui.px(3.0));
    ui.fill(Rect::new(r - long, b - t, long, t), c);
    ui.fill(Rect::new(r - t, b - long, t, long), c);
}

/// `size`, or the smallest the window goes.
pub(super) fn at_least(size: (f32, f32)) -> (f32, f32) {
    (size.0.max(LEAST.0), size.1.max(LEAST.1))
}

/// The window's text boxes, for the keyboard.
const EXEC_FIELD: u32 = 0x0C4B_0001;
const NAME_FIELD: u32 = 0x0C4B_0002;
const CODE_FIELD: u32 = 0x0C4B_0003;

/// The name the editor's text runs by while it has none.
const EDITOR_NAME: &str = "editor";
const TYPE_A_NAME: &str = "Type a script name first.";

/// A console line as drawn: its text, its colour's kind, and the line of the script it points to.
type Wrapped = (String, Tone, Option<usize>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    Plain,
    /// `--- running x ---` and the like.
    Note,
    Error,
}

/// The window: which tab is open, the script chosen, and the editor.
#[derive(Debug, Default)]
pub struct LuaWindow {
    pub view: LuaView,
    /// The running scripts' own windows, for the dashboard's tab.
    pub windows: Vec<ScriptWindow>,
    asks: Vec<LuaRequest>,
    tab: Tab,
    /// The script whose console the Scripts tab shows.
    selected: String,
    list_scroll: f32,
    console_scroll: f32,
    /// How far down the console could be scrolled last frame: at its end it follows new lines.
    console_end: f32,
    /// The console's lines wrapped, and what they were wrapped from: name, change and width.
    wrapped: Vec<Wrapped>,
    wrapped_of: (String, u64, u32),
    exec: String,
    /// The Auto list open: its script and its key.
    auto_menu: Option<(String, Rect)>,
    /// The script whose permissions are shown.
    permits: Option<String>,
    /// The question's boxes as ticked now, for the question they are of.
    ticks: Option<(LuaQuestion, Vec<&'static str>)>,
    focus: u32,
    /// The corner is held: where the pointer was from it.
    resizing: Option<(f32, f32)>,
    /// Where lists and questions over the window were last frame: the pointer there is theirs.
    over_last: Vec<Rect>,
    edit: editor::Edit,
    /// The strips over the scripts' own windows, and each one's drawing this frame.
    pub strips: Vec<ScriptStripView>,
    pub strip_lists: Vec<DrawList>,
    /// The scripts' windows out of the game's, and each one's strip this frame.
    pub panes: Vec<ScriptPane>,
    pub pane_lists: Vec<DrawList>,
    /// The window's controls this frame by name, for tests.
    pub controls: Vec<(String, Rect)>,
}

/// The line of its own file an error of script `name` names: `error: name:12: what`.
fn error_line(name: &str, line: &str) -> Option<usize> {
    let rest = line.strip_prefix("error: ")?;
    let rest = rest
        .strip_prefix(name)
        .map(|r| r.strip_prefix("/index").unwrap_or(r))?;
    let rest = rest
        .strip_prefix(".lua")
        .unwrap_or(rest)
        .strip_prefix(':')?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok().filter(|n| *n > 0)
}

fn tone_of(line: &str) -> Tone {
    if line.starts_with("error: ") {
        Tone::Error
    } else if line.starts_with("--- ") && line.ends_with(" ---") {
        Tone::Note
    } else {
        Tone::Plain
    }
}

impl LuaWindow {
    /// The player's asks since the last call.
    pub fn take_requests(&mut self) -> Vec<LuaRequest> {
        std::mem::take(&mut self.asks)
    }

    /// Ask for script `script`'s own window `id` to be shown or hidden.
    pub(super) fn show_window(&mut self, script: &str, id: i64, on: bool) {
        let script = script.to_owned();
        self.ask(LuaRequest::ShowWindow { script, id, on });
    }

    /// The script whose console the window shows, for the host to hand over.
    #[must_use]
    pub fn wanted_console(&self) -> &str {
        match self.tab {
            Tab::Scripts => &self.selected,
            Tab::Editor => self.edit.runs_as(),
        }
    }

    /// Whether a text box has the keyboard.
    #[must_use]
    pub fn typing(&self) -> bool {
        self.focus != 0
    }

    /// Whether Escape is the window's: a list, a question or a box open in it.
    #[must_use]
    pub fn takes_escape(&self) -> bool {
        self.focus != 0 || self.auto_menu.is_some() || self.permits.is_some() || self.edit.listing()
    }

    /// Whether a question or a script's permissions are up.
    #[must_use]
    pub fn asking(&self) -> bool {
        self.view.question.is_some() || self.permits.is_some()
    }

    /// Show the scripts, for a question that waits.
    pub fn show_question(&mut self) {
        self.tab = Tab::Scripts;
        self.auto_menu = None;
        self.permits = None;
        if let Some(q) = &self.view.question {
            self.selected.clone_from(&q.name);
        }
    }

    fn row(&self, name: &str) -> Option<&LuaRow> {
        let name = name.to_lowercase();
        self.view
            .rows
            .iter()
            .find(|r| r.name.to_lowercase() == name)
    }

    fn ask(&mut self, r: LuaRequest) {
        self.asks.push(r);
    }

    /// One frame over `area`.
    fn frame(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect) {
        // The pointer over a list or a question is its own.
        let real = (ui.ctx.input.mouse, ui.ctx.input.pressed, ui.ctx.input.wheel);
        let modal =
            self.view.question.is_some() || self.permits.is_some() || self.auto_menu.is_some();
        let masked = modal
            || self
                .over_last
                .iter()
                .any(|r| r.contains(real.0 .0, real.0 .1));
        if masked {
            ui.ctx.input.mouse = (-1.0e6, -1.0e6);
            ui.ctx.input.pressed = [false; 3];
            ui.ctx.input.wheel = 0.0;
        }
        if modal {
            self.focus = 0;
        }
        self.over_last.clear();
        let menu_was = self.auto_menu.is_some();
        let gap = ui.px(4.0);
        let head = Rect::new(area.x, area.y, area.w, ui.px(24.0));
        self.head(ui, head);
        let body = Rect::new(
            area.x,
            head.bottom() + gap,
            area.w,
            area.bottom() - head.bottom() - gap,
        );
        match self.tab {
            Tab::Scripts => self.scripts_tab(ui, body),
            Tab::Editor => self.editor_tab(ui, body),
        }
        ui.flush_text();
        if masked {
            ui.ctx.input.mouse = real.0;
            ui.ctx.input.pressed = real.1;
            ui.ctx.input.wheel = real.2;
        }
        if self.tab == Tab::Editor && !modal {
            self.draw_offers(ui);
        }
        self.draw_auto_menu(ui, area, menu_was);
        if self.view.question.is_some() {
            self.draw_question(ui, area);
        } else {
            self.ticks = None;
            self.draw_permits(ui, area);
        }
        ui.flush_text();
    }

    /// The tabs, Stop all and how many run.
    fn head(&mut self, ui: &mut Ui<'_, '_, '_>, r: Rect) {
        let t = ui.t;
        let gap = ui.px(4.0);
        let mut x = r.x;
        for (tab, g, label) in [
            (Tab::Scripts, Glyph::Files, "Scripts"),
            (Tab::Editor, Glyph::PencilSimple, "Editor"),
        ] {
            let w = flat::key_width(ui, Some(g), label) + ui.px(6.0);
            let look = if self.tab == tab {
                Look::Lit
            } else {
                Look::Plain
            };
            let at = Rect::new(x, r.y, w, r.h);
            if flat::menu_key(ui, label, at, Some(g), label, look, false, false) {
                self.tab = tab;
                self.auto_menu = None;
                self.focus = 0;
            }
            x += w + gap;
        }
        let running = self.view.rows.iter().filter(|r| r.running).count();
        if running >= 2 {
            let w = flat::key_width(ui, Some(Glyph::Stop), "Stop all") + ui.px(6.0);
            let at = Rect::new(x, r.y, w, r.h);
            if flat::menu_key(
                ui,
                "Stop all",
                at,
                Some(Glyph::Stop),
                "Stop all",
                Look::Lit,
                false,
                false,
            ) {
                self.ask(LuaRequest::StopAll);
            }
            if ui.ctx.over_quiet(&at) {
                ui.tip(
                    "Stop all",
                    &["Stop every running script. Also: /lua stop all"],
                );
            }
            x += w + gap;
        }
        let ai = "RynthAi: loaded";
        let some = ui.style(
            Face::Narrow10,
            if running > 0 { t.accent } else { t.dim },
            0.0,
        );
        let dim = ui.style(Face::Narrow10, t.dim, 0.0);
        let on = ui.style(Face::Narrow10, t.accent, 0.0);
        let count = format!("{running} running");
        let (cw, dw, aw) = (
            ui.measure(&some, &count),
            ui.measure(&dim, "  ·  "),
            ui.measure(&on, ai),
        );
        // With no room for both, the count alone.
        let whole = cw + dw + aw;
        if x + whole <= r.right() {
            let from = r.right() - whole;
            ui.text(some, from, r.y, r.h, &count);
            ui.text(dim, from + cw, r.y, r.h, "  ·  ");
            ui.text(on, from + cw + dw, r.y, r.h, ai);
            if ui.ctx.over_quiet(&Rect::new(from + cw + dw, r.y, aw, r.h)) {
                ui.tip(
                    ai,
                    &["RynthAi's script interface is there: scripts can use its macro, nav and meta features."],
                );
            }
        } else if x + cw <= r.right() {
            ui.text(some, r.right() - cw, r.y, r.h, &count);
        }
    }

    // =====================================================================
    //  Scripts
    // =====================================================================

    fn scripts_tab(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect) {
        let gap = ui.px(4.0);
        let ctl = ui.px(flat::CONTROL_H);
        let row_h = ui.px(26.0);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a folder of scripts.
        let rows = self.view.rows.len().max(1) as f32;
        // Up to eight scripts, and never so many that the console has no room.
        let under = 3.0 * (ctl + gap) + ui.px(110.0);
        let list_h = (row_h * rows.min(8.0) + 2.0)
            .min((area.h - under).max(2.0 * row_h))
            .round();
        let list = Rect::new(area.x, area.y, area.w, list_h);
        self.script_list(ui, list, row_h);
        let state = Rect::new(area.x, list.bottom() + gap, area.w, ctl);
        self.state_line(ui, state);
        let exec = Rect::new(area.x, area.bottom() - ctl, area.w, ctl);
        let console = Rect::new(
            area.x,
            state.bottom() + gap,
            area.w,
            exec.y - gap - state.bottom() - gap,
        );
        let name = self.selected.clone();
        self.console(ui, console, &name);
        self.exec_line(ui, exec);
    }

    fn script_list(&mut self, ui: &mut Ui<'_, '_, '_>, list: Rect, row_h: f32) {
        let t = ui.t;
        flat::fill(ui, list, 2.0, t.inset);
        flat::edge(ui, list, 2.0, t.line);
        let inner = list.inset(1.0);
        if self.view.rows.is_empty() {
            let style = ui.style(Face::Narrow11, t.dim, 0.0);
            let words = "No scripts yet: write one in the Editor tab and Save.";
            let shown = ui.p.fit(&style, words, inner.w - ui.px(16.0));
            ui.text(style, inner.x + ui.px(8.0), inner.y, row_h, &shown);
            return;
        }
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a folder of scripts.
        let content = row_h * self.view.rows.len() as f32;
        let bar = flat::scroll(ui, "list scroll", inner, content, &mut self.list_scroll);
        let w = inner.w - bar;
        ui.flush_text();
        ui.p.list.push_clip(inner);
        let rows = self.view.rows.clone();
        for (n, row) in rows.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a folder of scripts.
            let y = inner.y - self.list_scroll + n as f32 * row_h;
            let band = Rect::new(inner.x, y, w, row_h);
            if band.bottom() <= inner.y || band.y >= inner.bottom() {
                ui.ctx.input.nav.note_hidden(band);
                continue;
            }
            self.script_row(ui, band, n, row);
        }
        ui.flush_text();
        ui.p.list.pop_clip();
    }

    fn script_row(&mut self, ui: &mut Ui<'_, '_, '_>, band: Rect, n: usize, row: &LuaRow) {
        let t = ui.t;
        let mark = flat::RowMark {
            selected: row.name == self.selected,
            ..flat::RowMark::default()
        };
        flat::table_row(ui, band, n, mark);
        let (gap, h) = (ui.px(3.0), ui.px(20.0));
        let y = band.y + (band.h - h) / 2.0;
        let mut right = band.right() - ui.px(2.0);
        let mut next = |w: f32| {
            right -= w;
            let r = Rect::new(right, y, w, h);
            right -= gap;
            r
        };
        // Restart, Run or Stop, Auto, from the right.
        let at = next(flat::key_width(ui, None, "Restart"));
        let look = if row.running && row.file {
            Look::Plain
        } else if row.running {
            Look::Off("Not saved: run it again from the Editor.")
        } else {
            Look::Off("It isn't running.")
        };
        let key = format!("restart {}", row.name);
        if flat::key_tip(
            ui,
            &key,
            at,
            "Restart",
            look,
            "Restart\nStop it and start it again from its file.",
        ) {
            self.ask(LuaRequest::Start(row.name.clone()));
        }
        let at = next(flat::key_width(ui, Some(Glyph::Stop), "Stop") + ui.px(6.0));
        if row.running {
            let key = format!("stop {}", row.name);
            if flat::menu_key(
                ui,
                &key,
                at,
                Some(Glyph::Stop),
                "Stop",
                Look::Lit,
                false,
                false,
            ) {
                self.ask(LuaRequest::Stop(row.name.clone()));
            }
        } else {
            let look = if row.file {
                Look::Plain
            } else {
                Look::Off("Not saved: run it again from the Editor.")
            };
            let key = format!("run {}", row.name);
            if flat::menu_key(ui, &key, at, Some(Glyph::Play), "Run", look, false, false) {
                self.selected.clone_from(&row.name);
                self.ask(LuaRequest::Start(row.name.clone()));
            }
        }
        let auto = match row.auto {
            LuaAuto::Off => "Auto: off",
            LuaAuto::Global => "Auto: all",
            LuaAuto::Character => "Auto: char",
        };
        let at = next(flat::key_width(ui, None, "Auto: char"));
        let look = if !row.file {
            Look::Off("Save it to a file to autostart it.")
        } else if row.auto == LuaAuto::Off {
            Look::Plain
        } else {
            Look::Lit
        };
        let key = format!("auto {}", row.name);
        let tip = "Autostart\nStart at login: off, on every character (global), or on this character only.";
        if flat::key_tip(ui, &key, at, auto, look, tip) {
            self.auto_menu = Some((row.name.clone(), at));
        }
        // The rest of the row chooses the script.
        let main = Rect::new(band.x, band.y, (right - band.x).max(0.0), band.h);
        let dot = ui.px(7.0).round();
        let colour = if row.running {
            t.accent
        } else if row.error.is_some() {
            fixed::HP_TEXT
        } else {
            mix(t.line, t.dim, 0.35)
        };
        let dot_x = band.x + ui.px(8.0);
        flat::fill(
            ui,
            Rect::new(dot_x, (band.y + (band.h - dot) / 2.0).round(), dot, dot),
            4.0,
            colour,
        );
        let name = ui.style(
            Face::Narrow11,
            if mark.selected { t.accent } else { t.text },
            0.0,
        );
        let x = dot_x + dot + ui.px(7.0);
        let shown = ui.p.fit(&name, &row.name, main.right() - x);
        let used = ui.text(name, x, band.y, band.h, &shown);
        let dx = x + used + ui.px(8.0);
        if !row.description.is_empty() && dx + ui.px(24.0) < main.right() {
            let faint = ui.style(Face::Narrow10, t.faint, 0.0);
            let shown =
                ui.p.fit(&faint, &one_line(&row.description), main.right() - dx);
            ui.text(faint, dx, band.y, band.h, &shown);
        }
        let hit = ui.hit(&format!("script {}", row.name), main, true);
        if hit.click {
            self.selected.clone_from(&row.name);
        }
        if hit.over {
            let kind = if !row.file {
                "Not saved (the editor or /lua exec)".to_owned()
            } else if row.folder {
                format!("Folder script ({}/index.lua)", row.name)
            } else {
                format!("Single file ({}.lua)", row.name)
            };
            let about = one_line(&row.description);
            let mut lines: Vec<&str> = Vec::new();
            if !about.is_empty() {
                lines.push(&about);
            }
            lines.push(&kind);
            lines.push("Click to show its console.");
            ui.tip(&row.name, &lines);
        }
    }

    /// The chosen script's name and state, and the keys for its folder, its text and what it may do.
    fn state_line(&mut self, ui: &mut Ui<'_, '_, '_>, r: Rect) {
        let t = ui.t;
        let gap = ui.px(4.0);
        let mut right = r.right();
        let row = self.row(&self.selected).cloned();
        if let Some(row) = &row {
            let g = Glyph::PencilSimple;
            let w = flat::key_width(ui, Some(g), "Open in editor");
            let at = Rect::new(right - w, r.y, w, r.h);
            let look = if row.file {
                Look::Plain
            } else {
                Look::Off("It has no file to open.")
            };
            if flat::menu_key(
                ui,
                "open",
                at,
                Some(g),
                "Open in editor",
                look,
                false,
                false,
            ) {
                self.open(&row.name.clone(), None);
            }
            right = at.x - gap;
        }
        let g = Glyph::Files;
        let w = flat::key_width(ui, Some(g), "Folder");
        let at = Rect::new(right - w, r.y, w, r.h);
        if flat::menu_key(
            ui,
            "folder",
            at,
            Some(g),
            "Folder",
            Look::Plain,
            false,
            false,
        ) {
            self.ask(LuaRequest::Folder);
        }
        if ui.ctx.over_quiet(&at) {
            ui.tip("Folder", &["Open the folder your scripts are in."]);
        }
        right = at.x - gap;
        if let Some(row) = &row {
            let at = Rect::new(right - r.h, r.y, r.h, r.h);
            let wants = !row.denied.is_empty();
            let look = if wants { Look::Lit } else { Look::Plain };
            let g = if wants { Glyph::Lock } else { Glyph::LockOpen };
            let tip = if wants {
                "What it may do\nIt was stopped from doing something you haven't ticked."
            } else {
                "What it may do\nTick what this script may do in the game."
            };
            if flat::icon_key(ui, "permits", at, g, look, None, tip) {
                self.permits = Some(row.name.clone());
            }
            right = at.x - gap;
        }
        let Some(row) = row else {
            let style = ui.style(Face::Narrow11, t.dim, 0.0);
            let shown =
                ui.p.fit(&style, "Click a script to see its console.", right - r.x);
            ui.text(style, r.x, r.y, r.h, &shown);
            return;
        };
        let name = ui.style(Face::Narrow11, t.accent, 0.0);
        let shown = ui.p.fit(&name, &row.name, (right - r.x) * 0.6);
        let used = ui.text(name, r.x, r.y, r.h, &shown);
        let (state, colour) = if row.running {
            ("running".to_owned(), t.accent)
        } else {
            match &row.ended {
                Some(why) => (why.clone(), t.hi),
                None => ("stopped".to_owned(), t.hi),
            }
        };
        let style = ui.style(Face::Narrow10, colour, 0.0);
        let x = r.x + used + ui.px(8.0);
        let shown = ui.p.fit(&style, &one_line(&state), right - x);
        ui.text(style, x, r.y, r.h, &shown);
        let whole = Rect::new(r.x, r.y, right - r.x, r.h);
        if shown != state && ui.ctx.over_quiet(&whole) {
            ui.tip(&row.name, &[&state]);
        }
    }

    /// The console's head and its lines, following new ones while it is at its end.
    fn console(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect, name: &str) {
        let t = ui.t;
        let gap = ui.px(4.0);
        let ctl = ui.px(flat::CONTROL_H);
        let console = self
            .view
            .console
            .clone()
            .filter(|c| c.name.eq_ignore_ascii_case(name));
        let empty = console.as_ref().is_none_or(|c| c.lines.is_empty());
        let mut right = area.right();
        for (g, label) in [(Glyph::Trash, "Clear"), (Glyph::Copy, "Copy")] {
            let w = flat::key_width(ui, Some(g), label);
            let at = Rect::new(right - w, area.y, w, ctl);
            let look = if empty { Look::Off("") } else { Look::Plain };
            if flat::menu_key(ui, label, at, Some(g), label, look, false, false) {
                match &console {
                    Some(c) if label == "Copy" => {
                        ui.ctx.input.copied = Some(c.lines.join("\n"));
                    }
                    Some(_) => self.ask(LuaRequest::Clear(name.to_owned())),
                    None => {}
                }
            }
            right = at.x - gap;
        }
        // What came of the last thing asked stands beside the console's name.
        let style = ui.style(Face::Narrow10, t.dim, 0.0);
        let title = if name.is_empty() {
            "Console".to_owned()
        } else {
            format!("Console · {name}")
        };
        let shown = ui.p.fit(&style, &title, right - area.x);
        let used = ui.text(style, area.x, area.y, ctl, &shown);
        let note = self.edit.note(ui.time()).or_else(|| self.view.said.clone());
        if let Some((said, bad)) = note {
            let x = area.x + used + ui.px(10.0);
            let style = ui.style(Face::Narrow10, if bad { t.hi } else { t.accent }, 0.0);
            let shown = ui.p.fit(&style, &said, right - x);
            if right - x > ui.px(30.0) {
                ui.text(style, x, area.y, ctl, &shown);
                let at = Rect::new(x, area.y, right - x, ctl);
                if shown != said && ui.ctx.over_quiet(&at) {
                    ui.tip(&said, &[]);
                }
            }
        }
        let y = area.y + ctl + gap;
        let ground = Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0));
        flat::fill(ui, ground, 2.0, t.inset);
        flat::edge(ui, ground, 2.0, t.line);
        let Some(console) = console else {
            self.wrapped.clear();
            self.wrapped_of = <(String, u64, u32)>::default();
            return;
        };
        self.console_lines(ui, ground.inset(ui.px(4.0)), &console);
    }

    fn console_lines(&mut self, ui: &mut Ui<'_, '_, '_>, inner: Rect, console: &LuaConsole) {
        let t = ui.t;
        let plain = ui.style(Face::Code10, t.text, 0.0);
        let line_h = ui.p.line_height(&plain).round().max(1.0);
        let wrap_w = inner.w - ui.px(flat::SCROLL_W + 6.0);
        let of = (console.name.clone(), console.seq, wrap_w.to_bits());
        if self.wrapped_of != of {
            if self.wrapped_of.0 != of.0 {
                self.console_scroll = f32::MAX;
                self.console_end = 0.0;
            }
            self.wrapped = console
                .lines
                .iter()
                .flat_map(|l| {
                    let (tone, at) = (tone_of(l), error_line(&console.name, l));
                    let mut parts = ui.p.wrap(&plain, &l.replace('\t', "    "), wrap_w);
                    if at.is_some() {
                        parts.push(String::new());
                    }
                    let last = parts.len() - 1;
                    parts
                        .into_iter()
                        .enumerate()
                        .map(move |(i, p)| (p, tone, at.filter(|_| i == last)))
                })
                .collect();
            self.wrapped_of = of;
        }
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a console's lines.
        let content = self.wrapped.len() as f32 * line_h;
        if self.console_scroll >= self.console_end - 1.0 {
            self.console_scroll = f32::MAX;
        }
        flat::scroll(ui, "console", inner, content, &mut self.console_scroll);
        self.console_end = (content - inner.h).max(0.0);
        ui.flush_text();
        ui.p.list.push_clip(inner);
        let mut open = None;
        for (n, (text, tone, at)) in self.wrapped.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a console's lines.
            let y = inner.y - self.console_scroll + n as f32 * line_h;
            if y + line_h <= inner.y || y >= inner.bottom() {
                continue;
            }
            if let Some(line) = at {
                let words = format!("Open line {line}");
                let style = ui.style(Face::Narrow10, t.accent, 0.0);
                let w = ui.measure(&style, &words);
                let r = Rect::new(inner.x, y, w, line_h);
                let hit = ui.hit(&format!("open line {line}"), r, true);
                ui.text(style, inner.x, y, line_h, &words);
                flat::hairline(ui, inner.x, y + line_h - 2.0, w, t.accent);
                if hit.click {
                    open = Some(*line);
                }
                continue;
            }
            let colour = match tone {
                Tone::Plain => t.text,
                Tone::Note => t.dim,
                Tone::Error => fixed::HP_TEXT,
            };
            let style = ui.style(Face::Code10, colour, 0.0);
            ui.text(style, inner.x, y, line_h, text);
        }
        ui.flush_text();
        ui.p.list.pop_clip();
        if let Some(line) = open {
            self.open(&console.name, Some(line));
        }
    }

    fn exec_line(&mut self, ui: &mut Ui<'_, '_, '_>, r: Rect) {
        let row = self.row(&self.selected);
        let runs = row.is_some_and(|r| r.running);
        let hint = match row {
            None => "Select a script to run code in it".to_owned(),
            Some(row) if runs => format!("Lua to run inside {} (Enter)", row.name),
            Some(row) => format!("Start {} to run code in it", row.name),
        };
        let w = flat::key_width(ui, None, "Exec") + ui.px(10.0);
        let at = Rect::new(r.right() - w, r.y, w, r.h);
        let bx = Rect::new(r.x, r.y, r.w - w - ui.px(4.0), r.h);
        let entered = flat::entry(
            ui,
            "exec",
            bx,
            &mut self.exec,
            &mut self.focus,
            EXEC_FIELD,
            flat::Entry {
                hint: &hint,
                max: 4000,
                ..flat::Entry::words()
            },
        );
        let look = if runs { Look::Plain } else { Look::Off("") };
        let tip = "Exec\nRuns the line inside the selected script: its globals, its state.";
        let clicked = flat::key_tip(ui, "Exec", at, "Exec", look, tip);
        if (entered || clicked) && runs && !self.exec.trim().is_empty() {
            let code = std::mem::take(&mut self.exec);
            let name = self.selected.clone();
            self.ask(LuaRequest::Exec { name, code });
        }
        if entered {
            // The box keeps the keyboard for the next line.
            self.focus = EXEC_FIELD;
        }
    }

    // =====================================================================
    //  Over the window
    // =====================================================================

    fn draw_auto_menu(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect, was: bool) {
        let Some((name, anchor)) = self.auto_menu.clone() else {
            return;
        };
        let now = self.row(&name).map_or(LuaAuto::Off, |r| r.auto);
        let mut rows = vec![("Off", ""), ("Every character (global)", "")];
        if self.view.character {
            rows.push(("This character", ""));
        }
        let chosen = Some(match now {
            LuaAuto::Off => 0,
            LuaAuto::Global => 1,
            LuaAuto::Character => 2,
        });
        let (r, clicked) = flat::menu(ui, "auto", anchor, area, &rows, chosen);
        self.over_last.push(r);
        if let Some(i) = clicked {
            let auto = [LuaAuto::Off, LuaAuto::Global, LuaAuto::Character][i];
            self.ask(LuaRequest::Autostart(name, auto));
            self.auto_menu = None;
            return;
        }
        let input = &mut *ui.ctx.input;
        let away = (input.pressed[0] || input.pressed[1]) && !input.hover(&r);
        if was && (away || input.take_key(pyreal_ui_kit::input::vk::ESCAPE)) {
            self.auto_menu = None;
        }
    }

    /// A box over the window: its title, a paragraph and the ticks. The one clicked, and where its
    /// keys go.
    fn tick_box(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        area: Rect,
        title: &str,
        words: &str,
        ticked: &[&'static str],
    ) -> (Option<(&'static str, bool)>, Rect) {
        ui.flush_text();
        // The window under it waits.
        let shade = Theme::a(ui.t.bg, 0.6);
        ui.fill(area, shade);
        let t = ui.t;
        let pad = ui.px(12.0);
        let (row_h, ctl) = (ui.px(24.0), ui.px(flat::CONTROL_H));
        let w = (area.w - ui.px(16.0)).min(ui.px(380.0));
        let head = ui.style(Face::NarrowBold13, t.accent, 0.0);
        let body = ui.style(Face::Narrow11, t.text, 0.0);
        let (head_h, body_h) = (ui.p.line_height(&head), ui.p.line_height(&body));
        let lines = ui.p.wrap(&body, words, w - 2.0 * pad);
        let abilities = self.view.abilities.clone();
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines.
        let h = 2.0 * pad
            + head_h
            + ui.px(8.0)
            + body_h * lines.len() as f32
            + ui.px(8.0)
            + row_h * abilities.len() as f32
            + ui.px(10.0)
            + ctl;
        let r = Rect::new(
            (area.x + (area.w - w) / 2.0).round(),
            (area.y + ((area.h - h) / 2.0).max(0.0)).round(),
            w,
            h.round(),
        );
        flat::popup(ui, r);
        self.over_last.push(area);
        let x = r.x + pad;
        let mut y = r.y + pad;
        let shown = ui.p.fit(&head, title, w - 2.0 * pad);
        ui.text(head, x, y, head_h, &shown);
        y += head_h + ui.px(8.0);
        for l in &lines {
            ui.text(body, x, y, body_h, l);
            y += body_h;
        }
        y += ui.px(8.0);
        let mut changed = None;
        for (key, label) in abilities {
            let at = Rect::new(x, y, w - 2.0 * pad, row_h);
            let on = ticked.contains(&key);
            if let Some(on) = flat::check(ui, &format!("may {key}"), at, label, on, Look::Plain) {
                changed = Some((key, on));
            }
            y += row_h;
        }
        (changed, Rect::new(x, y + ui.px(10.0), w - 2.0 * pad, ctl))
    }

    fn draw_question(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect) {
        let Some(q) = self.view.question.clone() else {
            return;
        };
        let mut ticked = match self.ticks.take() {
            Some((of, ticked)) if of == q => ticked,
            _ => q.ticked.clone(),
        };
        let words = if q.changed {
            "Its files changed since you last ran it. It can read what your character sees and draw \
             its own windows. Tick anything else it may do."
        } else {
            "This script came from outside Pyreal. It can read what your character sees and draw \
             its own windows. Tick anything else it may do."
        };
        let title = format!("Run {}?", q.name);
        let (changed, keys) = self.tick_box(ui, area, &title, words, &ticked);
        if let Some((key, on)) = changed {
            ticked.retain(|k| *k != key);
            if on {
                ticked.push(key);
            }
        }
        let gap = ui.px(6.0);
        let run_w = flat::key_width(ui, Some(Glyph::Play), "Run") + ui.px(16.0);
        let not_w = flat::key_width(ui, None, "Not now") + ui.px(12.0);
        let run = Rect::new(keys.right() - run_w, keys.y, run_w, keys.h);
        let not = Rect::new(run.x - gap - not_w, keys.y, not_w, keys.h);
        if flat::key(ui, "Not now", not, "Not now", Look::Plain) {
            self.ask(LuaRequest::Refuse);
        }
        if flat::menu_key(
            ui,
            "Allow",
            run,
            Some(Glyph::Play),
            "Run",
            Look::Lit,
            false,
            false,
        ) {
            self.ask(LuaRequest::Allow(ticked.clone()));
        }
        self.ticks = Some((q, ticked));
    }

    fn draw_permits(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect) {
        let Some(row) = self.permits.as_ref().and_then(|n| self.row(n)).cloned() else {
            self.permits = None;
            return;
        };
        let wants: Vec<&str> = self
            .view
            .abilities
            .iter()
            .filter(|(k, _)| row.denied.contains(k))
            .map(|(_, l)| *l)
            .collect();
        let words = if wants.is_empty() {
            "It can always read what your character sees and draw its own windows. Tick anything \
             else it may do."
                .to_owned()
        } else {
            format!(
                "It was stopped from doing this: {}. Tick it to let it.",
                wants.join("; ")
            )
        };
        let title = format!("What {} may do", row.name);
        let (changed, keys) = self.tick_box(ui, area, &title, &words, &row.may);
        if let Some((key, on)) = changed {
            let name = row.name.clone();
            self.ask(LuaRequest::Grant { name, key, on });
        }
        let w = flat::key_width(ui, None, "Done") + ui.px(16.0);
        let done = Rect::new(keys.right() - w, keys.y, w, keys.h);
        if flat::key(ui, "Done", done, "Done", Look::Lit)
            || ui.ctx.input.take_key(pyreal_ui_kit::input::vk::ESCAPE)
        {
            self.permits = None;
        }
    }
}

/// A strip: the window's name, its script's where it differs, and the close button.
fn draw_strip(ui: &mut Ui<'_, '_, '_>, s: &ScriptStripView) {
    let t = ui.t;
    let r = s.rect;
    ui.fill(r, Theme::a(t.bg, 1.0));
    flat::edge(ui, r, 0.0, t.line);
    let pad = ui.px(7.0);
    let keys = s.pop.map_or(s.close.x, |p| p.x);
    let room = keys - r.x - 2.0 * pad;
    let name = ui.style(Face::Narrow11, t.text, 0.0);
    let shown = ui.p.fit(&name, &one_line(&s.name), room);
    let used = ui.text(name, r.x + pad, r.y, r.h, &shown);
    if !s.script.eq_ignore_ascii_case(&s.name) && room - used > ui.px(30.0) {
        let script = ui.style(Face::Narrow10, t.dim, 0.0);
        let shown = ui.p.fit(&script, &s.script, room - used - pad);
        ui.text(script, r.x + 2.0 * pad + used, r.y, r.h, &shown);
    }
    let colour = |over| if over { t.accent } else { t.dim };
    if let Some(pop) = s.pop {
        let glyph = if s.out {
            Glyph::ArrowSquareIn
        } else {
            Glyph::ArrowSquareOut
        };
        flat::icon(ui, glyph, pop, 12.0, colour(s.over_pop));
    }
    flat::icon(ui, Glyph::X, s.close, 11.0, colour(s.over_close));
}

/// `text` on one line.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A colour for an offer by what it is.
fn offer_colour(kind: &str, t: &Theme) -> Argb {
    match kind {
        "function" => t.accent,
        "table" => t.hi,
        _ => t.text,
    }
}

impl Windows {
    /// The size the player gives the window by its lower right corner, kept with the dashboard's
    /// settings once it is let go. In layout units, `k` screen pixels each.
    pub(super) fn lua_resize(
        &mut self,
        ctx: &mut Ctx<'_>,
        frame: &crate::ui::kit::WindowState,
        size: (f32, f32),
        default_pos: (f32, f32),
        k: f32,
    ) -> (f32, f32) {
        let own = self.own_scale(WindowId::Lua);
        let at = frame.pos.unwrap_or(default_pos);
        let held = &mut self.lua.resizing;
        let Some((want, let_go)) = drag_corner(ctx, held, at, size, (k, own), LEAST) else {
            return size;
        };
        self.rynthai.state.prefs.lua = Some(whole(want));
        if let_go {
            self.rynthai.save();
        }
        (want.0 * own, want.1 * own)
    }

    /// The Lua window's body, at the RynthAi panel's size.
    pub(super) fn lua_window(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, panel: Rect) {
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let size = self.drawn_size();
        let pressed = ctx.input.pressed[0] || ctx.input.pressed[1];
        let popped = self.is_popped(WindowId::Lua);
        let mut ui = Ui::with_theme(p, &mut ctx.kit, size, theme);
        self.lua.frame(&mut ui, panel);
        // A window of its own on the desktop keeps its size.
        if !popped {
            draw_corner(&mut ui, panel, theme, self.lua.resizing.is_some());
        }
        let (controls, _, tip) = ui.finish();
        self.lua.controls = controls;
        if tip.is_some() {
            self.tip = tip;
        }
        if ctx.input.hover(&panel) && pressed {
            ctx.input.captured = true;
        }
    }

    /// The strips over the scripts' own windows, each drawn by itself for the shell to lay over
    /// its window.
    pub(crate) fn script_strips(
        &mut self,
        art: &crate::art::Art,
        ctx: &mut Ctx<'_>,
        screen: (f32, f32),
    ) {
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let strips = std::mem::take(&mut self.lua.strips);
        let mut draw = |s: &ScriptStripView, screen: (f32, f32), scale: f32| {
            let mut list = DrawList::default();
            let mut p = Painter {
                list: &mut list,
                art,
                scale,
                screen,
                fade: 1.0,
            };
            let mut ui = Ui::with_theme(&mut p, &mut ctx.kit, 100, theme);
            draw_strip(&mut ui, s);
            ui.flush_text();
            let _ = ui.finish();
            list
        };
        self.lua.strip_lists = strips.iter().map(|s| draw(s, screen, 1.0)).collect();
        let panes = self.lua.panes.iter().map(|pane| {
            let (w, h) = pane.window.as_ref().map_or((1, 1), |w| w.size);
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a window's pixels.
            let size = (w as f32, h as f32);
            draw(&pane.strip, size, pane.scale)
        });
        self.lua.pane_lists = panes.collect();
    }

    /// Open the Lua window for a question that waits in it.
    pub fn show_lua_question(&mut self, now: f64) {
        self.lua.show_question();
        self.open(WindowId::Lua, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_names_its_line() {
        assert_eq!(error_line("a b", "error: a b:12: no"), Some(12));
        assert_eq!(error_line("x", "error: x/index.lua:3: no"), Some(3));
        assert_eq!(error_line("x", "error: x/lib/a.lua:3: no"), None);
        assert_eq!(error_line("x", "error: other:3: no"), None);
        assert_eq!(error_line("x", "x:3: said"), None);
    }
}
