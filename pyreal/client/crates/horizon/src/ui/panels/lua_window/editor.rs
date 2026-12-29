//! The Lua window's Editor tab: a script's text in One Dark with what can be typed at the caret,
//! its name, and Run, Stop, Save, New and Delete.

use pyreal_rynthai_panel::code::{CodeEditor, CodeLook};
use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::icons::mix;
use pyreal_rynthai_panel::ui::{Face, Ui};
use pyreal_ui_kit::input::vk;

use super::words::{self, Inside, Offer};
use super::{
    offer_colour, LuaRequest, LuaWindow, Tab, CODE_FIELD, EDITOR_NAME, NAME_FIELD, TYPE_A_NAME,
};
use crate::draw::Rect;

/// The suggestions shown at once.
const ROWS: usize = 8;

/// The Editor tab's own: the text, its name, and the suggestions.
#[derive(Debug, Default)]
pub(super) struct Edit {
    code: CodeEditor,
    /// The name box, which Run and Save go by.
    name: String,
    /// A script asked for, and the line to go to once it is here.
    waits: Option<(String, Option<usize>)>,
    /// A script to be opened over text not saved: the second click opens it.
    replaces: Option<String>,
    /// What each line begins inside, for the text as of this change.
    begins: Vec<Inside>,
    begins_of: Option<u32>,
    offers: Vec<Offer>,
    chosen: usize,
    /// The change the suggestions are for.
    offered_of: u32,
    /// A word beside the console's name, whether it is a problem, and until when.
    note: Option<(String, bool, f64)>,
}

impl Edit {
    /// The name its text runs by.
    pub(super) fn runs_as(&self) -> &str {
        let name = self.name.trim();
        if name.is_empty() {
            EDITOR_NAME
        } else {
            name
        }
    }

    pub(super) fn listing(&self) -> bool {
        !self.offers.is_empty()
    }

    pub(super) fn note(&self, now: f64) -> Option<(String, bool)> {
        self.note
            .as_ref()
            .filter(|(_, _, until)| now < *until)
            .map(|(text, bad, _)| (text.clone(), *bad))
    }

    fn say(&mut self, text: String, bad: bool, now: f64) {
        self.note = Some((text, bad, now + 8.0));
    }
}

impl LuaWindow {
    /// Bring script `name` into the editor, at `line` where given. Text not saved is kept until it
    /// is asked for twice.
    pub(super) fn open(&mut self, name: &str, line: Option<usize>) {
        let here = self.edit.name.trim().eq_ignore_ascii_case(name);
        self.tab = Tab::Editor;
        if here
            && (line.is_some() || self.edit.code.is_dirty())
            && !self.edit.code.text().is_empty()
        {
            if let Some(line) = line {
                self.edit.code.go_to_line(line);
            }
            return;
        }
        if self.edit.code.is_dirty()
            && !self.edit.code.text().trim().is_empty()
            && self.edit.replaces.as_deref() != Some(name)
        {
            self.edit.replaces = Some(name.to_owned());
            let text = format!("Not saved yet. Open {name} again to drop these changes.");
            self.edit.note = Some((text, true, f64::MAX));
            return;
        }
        self.edit.waits = Some((name.to_owned(), line));
        self.ask(LuaRequest::Open(name.to_owned()));
    }

    /// The text of a script asked for with [`LuaRequest::Open`], or none when it can't be read.
    pub fn loaded(&mut self, name: &str, text: Option<String>) {
        let Some((_, line)) = self.edit.waits.take_if(|(n, _)| n == name) else {
            return;
        };
        self.edit.replaces = None;
        let Some(text) = text else {
            self.edit.note = Some((format!("{name} could not be read."), true, f64::MAX));
            return;
        };
        self.edit.note = None;
        self.edit.code.set_text(&text);
        self.edit.code.mark_clean();
        self.edit.code.request_focus();
        if let Some(line) = line {
            self.edit.code.go_to_line(line);
        }
        name.clone_into(&mut self.edit.name);
        self.edit.offers.clear();
        self.edit.offered_of = self.edit.code.change_count();
    }

    pub(super) fn editor_tab(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect) {
        let gap = ui.px(4.0);
        let ctl = ui.px(flat::CONTROL_H);
        let top = Rect::new(area.x, area.y, area.w, ctl);
        self.edit_head(ui, top);
        let name = Rect::new(area.x, top.bottom() + gap, area.w, ctl);
        self.name_row(ui, name);
        // The console keeps five lines or so, the text the rest.
        let console_h = (area.h * 0.32).clamp(ui.px(90.0), ui.px(170.0)).round();
        let console = Rect::new(area.x, area.bottom() - console_h, area.w, console_h);
        let code = Rect::new(
            area.x,
            name.bottom() + gap,
            area.w,
            (console.y - gap - name.bottom() - gap).max(ui.px(40.0)),
        );
        self.code(ui, code);
        let of = self.edit.runs_as().to_owned();
        self.console(ui, console, &of);
    }

    /// What is being edited, Run and Stop.
    fn edit_head(&mut self, ui: &mut Ui<'_, '_, '_>, r: Rect) {
        let t = ui.t;
        let name = self.edit.runs_as().to_owned();
        let row = self.row(&name).cloned();
        let running = row.as_ref().is_some_and(|r| r.running);
        let gap = ui.px(4.0);
        let w = ui.px(64.0);
        let stop = Rect::new(r.right() - w, r.y, w, r.h);
        let run = Rect::new(stop.x - gap - w, r.y, w, r.h);
        let tip = format!("Run the editor's text as {name} (replaces a running copy).");
        if flat::menu_key(
            ui,
            "run",
            run,
            Some(Glyph::Play),
            "Run",
            Look::Plain,
            false,
            false,
        ) {
            let code = self.edit.code.text();
            self.ask(LuaRequest::Run {
                name: name.clone(),
                code,
            });
        }
        if ui.ctx.over_quiet(&run) {
            ui.tip("Run", &[&tip]);
        }
        let look = if running { Look::Lit } else { Look::Off("") };
        if flat::menu_key(
            ui,
            "stop",
            stop,
            Some(Glyph::Stop),
            "Stop",
            look,
            false,
            false,
        ) {
            self.ask(LuaRequest::Stop(name.clone()));
        }
        let mut words = format!("Editing: {name}");
        if self.edit.code.is_dirty() {
            words.push_str(" (unsaved)");
        }
        if running {
            words.push_str(" · running");
        } else if let Some(why) = row.and_then(|r| r.ended) {
            words.push_str(" · ");
            words.push_str(&why);
        }
        let style = ui.style(Face::Narrow11, if running { t.accent } else { t.hi }, 0.0);
        let room = run.x - gap - r.x;
        let shown = ui.p.fit(&style, &words, room);
        ui.text(style, r.x, r.y, r.h, &shown);
        if shown != words && ui.ctx.over_quiet(&Rect::new(r.x, r.y, room, r.h)) {
            ui.tip(&words, &[]);
        }
    }

    fn name_row(&mut self, ui: &mut Ui<'_, '_, '_>, r: Rect) {
        let gap = ui.px(4.0);
        let name = self.edit.name.trim().to_owned();
        let row = self.row(&name).filter(|r| r.file).cloned();
        let folder = row.as_ref().is_some_and(|r| r.folder);
        let mut right = r.right();
        for (g, label) in [
            (Glyph::Trash, "Delete"),
            (Glyph::Plus, "New"),
            (Glyph::FloppyDisk, "Save"),
        ] {
            let w = flat::key_width(ui, Some(g), label);
            let at = Rect::new(right - w, r.y, w, r.h);
            right = at.x - gap;
            let look = match label {
                "Delete" if folder => {
                    Look::Off("Folder scripts are deleted from the scripts folder.")
                }
                "Delete" if row.is_none() => Look::Off(""),
                _ => Look::Plain,
            };
            let key = label.to_lowercase();
            if flat::menu_key(ui, &key, at, Some(g), label, look, false, false) {
                self.name_key(label, &name, ui.time());
            }
            if ui.ctx.over_quiet(&at) {
                match label {
                    "Delete" if row.is_some() && !folder => {
                        ui.tip(label, &["Renames it to .lua.bak."]);
                    }
                    "Save" if folder => ui.tip(label, &["Saves its index.lua."]),
                    _ => {}
                }
            }
        }
        let bx = Rect::new(r.x, r.y, right - r.x, r.h);
        flat::entry(
            ui,
            "name",
            bx,
            &mut self.edit.name,
            &mut self.focus,
            NAME_FIELD,
            flat::Entry {
                hint: "Script name...",
                max: 100,
                ..flat::Entry::words()
            },
        );
    }

    fn name_key(&mut self, label: &str, name: &str, now: f64) {
        match label {
            "Save" if name.is_empty() => self.edit.say(TYPE_A_NAME.to_owned(), true, now),
            "Save" => {
                let code = self.edit.code.text();
                self.edit.code.mark_clean();
                self.edit.note = None;
                self.ask(LuaRequest::Save {
                    name: name.to_owned(),
                    code,
                });
            }
            "New" => {
                let dirty = self.edit.code.is_dirty() && !self.edit.code.text().trim().is_empty();
                if dirty && self.edit.replaces.as_deref() != Some("") {
                    self.edit.replaces = Some(String::new());
                    let text = "Not saved yet. Click New again to drop these changes.";
                    self.edit.say(text.to_owned(), true, now);
                    return;
                }
                self.edit.replaces = None;
                self.edit.note = None;
                self.edit.name.clear();
                self.edit.code.set_text("");
                self.edit.code.mark_clean();
                self.edit.offers.clear();
            }
            _ => self.ask(LuaRequest::Delete(name.to_owned())),
        }
    }

    fn code(&mut self, ui: &mut Ui<'_, '_, '_>, r: Rect) {
        let t = ui.t;
        let edit = &mut self.edit;
        let change = edit.code.change_count();
        if edit.begins_of != Some(change) {
            edit.begins = words::begins(&edit.code.text());
            edit.begins_of = Some(change);
        }
        let begins = std::mem::take(&mut edit.begins);
        let look = CodeLook::of(&t);
        let colour =
            |n: usize, line: &str| words::spans(line, begins.get(n).copied().unwrap_or_default()).0;
        let focused = edit
            .code
            .draw(ui, "code", r, &mut self.focus, CODE_FIELD, &look, &colour);
        edit.begins = begins;
        if focused {
            // Escape leaves the text; the space key's own press is typing.
            let ctrl_space = ui.ctx.input.ctrl && ui.ctx.input.take_key(vk::SPACE);
            ui.ctx.input.take_key(vk::SPACE);
            if edit.offers.is_empty() && ui.ctx.input.take_key(vk::ESCAPE) {
                self.focus = 0;
            }
            self.follow_offers(ctrl_space);
            self.offer_keys(ui);
        } else {
            self.edit.offers.clear();
        }
        self.edit.code.keys_held = !self.edit.offers.is_empty();
        let (line, col) = self.edit.code.cursor();
        let style = ui.style(Face::Narrow10, t.dim, 0.0);
        let words = format!("Ln {}, Col {}", line + 1, col + 1);
        let w = ui.measure(&style, &words);
        let h = ui.px(16.0);
        let at = Rect::new(
            r.right() - w - ui.px(18.0),
            r.bottom() - h - 1.0,
            w + ui.px(8.0),
            h,
        );
        ui.fill(at, look.ground);
        ui.text(style, at.x + ui.px(4.0), at.y, h, &words);
    }

    /// What can be typed at the caret, after each change and on Control with Space.
    fn follow_offers(&mut self, asked: bool) {
        let edit = &mut self.edit;
        let change = edit.code.change_count();
        if change == edit.offered_of && !asked {
            return;
        }
        edit.offered_of = change;
        edit.chosen = 0;
        let prefix = edit.code.line_prefix();
        let start = words::word_start(&prefix);
        let typed = prefix.len() - start;
        let after_dot = prefix[..start].ends_with(['.', ':']);
        edit.offers = if asked || after_dot || typed >= 2 {
            words::offers(&prefix)
        } else {
            Vec::new()
        };
    }

    fn offer_keys(&mut self, ui: &mut Ui<'_, '_, '_>) {
        let n = self.edit.offers.len();
        if n == 0 {
            return;
        }
        let input = &mut *ui.ctx.input;
        if input.take_key(vk::DOWN) {
            self.edit.chosen = (self.edit.chosen + 1) % n;
        }
        if input.take_key(vk::UP) {
            self.edit.chosen = (self.edit.chosen + n - 1) % n;
        }
        if input.take_key(vk::ESCAPE) {
            self.edit.offers.clear();
            return;
        }
        if input.take_key(vk::TAB) || input.take_key(vk::ENTER) {
            self.accept(self.edit.chosen);
        }
    }

    fn accept(&mut self, i: usize) {
        let edit = &mut self.edit;
        if let Some(o) = edit.offers.get(i).copied() {
            let prefix = edit.code.line_prefix();
            let typed = prefix.len() - words::word_start(&prefix);
            edit.code.replace_before_cursor(typed, o.word);
            edit.offered_of = edit.code.change_count();
            edit.code.request_focus();
        }
        edit.offers.clear();
    }

    /// The suggestions under the caret, over everything.
    pub(super) fn draw_offers(&mut self, ui: &mut Ui<'_, '_, '_>) {
        let n = self.edit.offers.len();
        if n == 0 {
            return;
        }
        let t = ui.t;
        let rows = n.min(ROWS);
        let row_h = ui.px(18.0);
        let w = ui.px(220.0);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few rows.
        let h = rows as f32 * row_h + ui.px(6.0);
        let (cx, cy) = self.edit.code.cursor_screen_pos();
        let (sw, sh) = ui.p.screen;
        let x = cx.clamp(0.0, (sw - w).max(0.0));
        let mut y = cy + ui.px(2.0);
        if y + h > sh {
            y -= h + ui.px(20.0);
        }
        let r = Rect::new(x, y, w, h);
        flat::popup(ui, r);
        let top = self.edit.chosen.saturating_sub(ROWS - 1).min(n - rows);
        let mut clicked = None;
        for k in 0..rows {
            let i = top + k;
            let o = self.edit.offers[i];
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few rows.
            let at = Rect::new(
                x + ui.px(3.0),
                y + ui.px(3.0) + k as f32 * row_h,
                w - ui.px(6.0),
                row_h,
            );
            let hit = ui.hit(&format!("offer {}", o.word), at, true);
            if i == self.edit.chosen {
                flat::fill(ui, at, 2.0, mix(t.bg, t.accent, 0.16));
            } else if hit.over {
                flat::fill(ui, at, 2.0, t.key);
            }
            let small = ui.style(Face::Narrow9, t.dim, 0.0);
            let kw = ui.measure(&small, o.kind);
            ui.text(small, at.right() - kw - ui.px(4.0), at.y, row_h, o.kind);
            let code = ui.style(Face::Code12, offer_colour(o.kind, &t), 0.0);
            let shown = ui.p.fit(&code, o.word, at.w - kw - ui.px(14.0));
            ui.text(code, at.x + ui.px(4.0), at.y, row_h, &shown);
            if hit.click {
                clicked = Some(i);
            }
        }
        ui.flush_text();
        self.over_last.push(r);
        if let Some(i) = clicked {
            self.accept(i);
        }
    }
}
