//! The Meta panel's Source view, RynthCore's MetaFace Source view: the .af text in a coloured
//! editor with line numbers and a tab four columns wide. Control with Space lists what can be typed
//! at the caret, and so does a colon and a space, as after "IF: ". Apply sends the text and shows
//! the host's answer. Edits not applied stay through a change of view, and Revert loads the meta's
//! text again.

use pyreal_rynthai_panel::code::{CodeEditor, CodeLook, Span};
use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::ui::{Face, Ui};
use pyreal_ui_kit::draw::Argb;
use pyreal_ui_kit::input::vk;

use super::model::source::{MetaSourceEditor, SourceTone, Suggestion, SuggestionKind};
use super::{box_id, fit, MetaFace, Pal, View};
use crate::draw::Rect;
use crate::ui::panels::automation::{MetaCmd, MetaEditView};

/// The completion list's rows shown at once.
const ROWS: usize = MetaSourceEditor::COMPLETION_ROWS;
const SOURCE_BOX: &str = "source";

/// The completion list: what it offers, what shows for the word typed, the row chosen and the
/// first in sight, the caret's line, and the line up to where the word starts.
#[derive(Debug, Clone, Default)]
pub(super) struct Completion {
    pub(super) open: bool,
    items: Vec<Suggestion>,
    shown: Vec<usize>,
    sel: usize,
    top: usize,
    line: usize,
    anchor: String,
    word: String,
}

/// A completion item's colour.
fn kind_colour(pal: &Pal, kind: SuggestionKind) -> Argb {
    match kind {
        SuggestionKind::Struct => pal.teal,
        SuggestionKind::Cond => pal.amber,
        _ => pal.text_dim,
    }
}

/// The source text's colours by kind, from the theme: keywords in the accent, conditions in the
/// highlight, actions and the rest in the words' colour, numbers and braces muted, notes faint.
fn tone_colour(pal: &Pal, tone: SourceTone) -> Argb {
    match tone {
        SourceTone::Struct => pal.teal,
        SourceTone::Condition => pal.amber,
        SourceTone::Action => pal.text_dim,
        SourceTone::Number | SourceTone::Brace => pal.mute,
        SourceTone::Comment => pal.faint,
    }
}

impl MetaFace {
    pub(super) fn show_source(&mut self) {
        if self.view == View::Source {
            return;
        }
        self.view = View::Source;
        match &self.editor {
            None => {
                self.editor = Some(CodeEditor::new());
                let text = self.data.source_text.clone();
                self.load_source(&text);
            }
            Some(ed) if !ed.is_dirty() && self.source_baseline != self.data.source_text => {
                let text = self.data.source_text.clone();
                self.load_source(&text);
            }
            _ => {}
        }
        if let Some(ed) = &mut self.editor {
            ed.request_focus();
        }
    }

    pub(super) fn load_source(&mut self, text: &str) {
        if let Some(ed) = &mut self.editor {
            ed.set_text(text);
            self.last_change = ed.change_count();
        }
        text.clone_into(&mut self.source_baseline);
        self.source_stale = false;
        self.close_completion();
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn source_view(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect) {
        let pal = Pal::of(&ui.t);
        let (x, w) = (area.x, area.w);
        let h22 = ui.px(22.0);
        let mut y = area.y;

        // File: name                Saved
        let ind_w = self.save_indicator_width(ui, false);
        let label = ui.style(Face::Narrow10, pal.amber, 0.0);
        let shown = fit(
            ui,
            &label,
            &self.source_file_label,
            (w - ind_w - ui.px(8.0)).max(ui.px(10.0)),
        );
        ui.text(label, x, y, h22, &shown);
        self.save_indicator(ui, Rect::new(x + w - ind_w, y, ind_w, h22));
        y += h22 + ui.px(4.0);
        y = Self::separator(ui, x, y, w) + ui.px(4.0);
        self.mode_row(ui, x, y, w);
        y += h22 + ui.px(4.0);
        y = Self::separator(ui, x, y, w) + ui.px(4.0);

        self.update_apply_timeout();
        let show_msg = !self.msg.is_empty()
            && (self.apply_seq_before.is_some() || self.now - self.msg_at < 8.0);
        if show_msg {
            let style = ui.style(
                Face::Narrow10,
                if self.msg_ok { pal.ok } else { pal.danger },
                0.0,
            );
            let lh = ui.p.line_height(&style);
            for line in ui.p.wrap(&style, &self.msg, w) {
                ui.text(style, x, y, lh, &line);
                y += lh;
            }
            y += ui.px(4.0);
        }
        if self.source_stale {
            let style = ui.style(Face::Narrow10, pal.amber, 0.0);
            let lh = ui.p.line_height(&style);
            ui.text(
                style,
                x,
                y,
                lh,
                "The meta changed since you started editing. Revert loads it.",
            );
            y += lh + ui.px(4.0);
        }
        if self.editor.is_none() {
            self.editor = Some(CodeEditor::new());
            let text = self.data.source_text.clone();
            self.load_source(&text);
        }

        let buttons_h = ui.px(26.0);
        let editor_h = (area.bottom() - y - buttons_h - ui.px(4.0)).max(ui.px(60.0));
        let look = CodeLook::of(&ui.t);
        let colour = |line: &str| -> Vec<Span> {
            MetaSourceEditor::line_tokens(line)
                .into_iter()
                .map(|t| (t.start, t.end, tone_colour(&pal, t.tone)))
                .collect()
        };
        let mut ed = self.editor.take().unwrap_or_default();
        let mut focus = self.focus;
        let focused = ed.draw(
            ui,
            "source editor",
            Rect::new(x, y, w, editor_h),
            &mut focus,
            box_id(SOURCE_BOX),
            &look,
            &colour,
        );
        self.focus = focus;
        self.editor = Some(ed);
        self.source_after_render(ui, focused);
        y += editor_h + ui.px(2.0) + ui.px(4.0);

        let apply_w = self.btn_w(ui, Some(Glyph::Check), "Apply", 0.0) + ui.px(2.0);
        if self.button(
            ui,
            "apply",
            Rect::new(x, y, apply_w, h22),
            Some(Glyph::Check),
            "Apply",
            Look::Lit,
        ) {
            self.apply();
        }
        let revert_w = self.btn_w(ui, Some(Glyph::Undo), "Revert", 0.0) + ui.px(2.0);
        if self.button(
            ui,
            "revert source",
            Rect::new(x + apply_w + ui.px(6.0), y, revert_w, h22),
            Some(Glyph::Undo),
            "Revert",
            Look::Plain,
        ) {
            let text = self.data.source_text.clone();
            self.load_source(&text);
            if let Some(ed) = &mut self.editor {
                ed.request_focus();
            }
        }
    }

    fn apply(&mut self) {
        let Some(ed) = &self.editor else {
            return;
        };
        let text = ed.text();
        self.apply_seq_before = Some(self.data.apply.seq);
        self.apply_sent_at = self.now;
        // Apply puts every rule anew and enters the current state again: the one reload, never
        // sent by the autosave.
        self.send_edit(MetaCmd::SetSource(text));
        self.set_msg("Applying…", true);
    }

    /// The first view with a newer apply result carries this apply's answer.
    pub(super) fn check_apply_result(&mut self, fresh: &MetaEditView) {
        let Some(before) = self.apply_seq_before else {
            return;
        };
        if fresh.apply.seq <= before {
            return;
        }
        self.apply_seq_before = None;
        let (text, ok) = (fresh.apply.text.clone(), fresh.apply.ok);
        self.set_msg(&text, ok);
        if ok {
            if let Some(ed) = &mut self.editor {
                // Applied: the editor's text is the meta now.
                ed.mark_clean();
                fresh.source_text.clone_into(&mut self.source_baseline);
                self.source_stale = false;
            }
        }
    }

    fn update_apply_timeout(&mut self) {
        if self.apply_seq_before.is_none() || self.now - self.apply_sent_at <= 3.0 {
            return;
        }
        self.apply_seq_before = None;
        self.set_msg("Sent. The result is said in chat.", true);
    }

    fn set_msg(&mut self, text: &str, ok: bool) {
        text.clone_into(&mut self.msg);
        self.msg_ok = ok;
        self.msg_at = self.now;
    }

    // =====================================================================
    //  Completion
    // =====================================================================

    fn source_after_render(&mut self, ui: &mut Ui<'_, '_, '_>, focused: bool) {
        let Some(ed) = &self.editor else {
            return;
        };
        let cursor = ed.cursor();
        let moved = self.cursor != Some(cursor);
        if moved {
            self.cursor = Some(cursor);
            self.cursor_label = format!("Ln {}, Col {}", cursor.0 + 1, cursor.1 + 1);
        }
        let change = ed.change_count();
        let typed = change != self.last_change;
        self.last_change = change;
        let ctrl_space = focused && ui.ctx.input.ctrl && ui.ctx.input.take_key(vk::SPACE);
        if focused {
            // The space key's own press is the editor's typing, not the game's.
            ui.ctx.input.take_key(vk::SPACE);
        }
        if ctrl_space {
            self.open_completion(None);
        } else if typed && focused && !self.comp.open {
            // A colon and a space, as "IF: ", list what can follow.
            let prefix = ed.line_prefix();
            if MetaSourceEditor::opens_by_itself(&prefix) {
                self.open_completion(Some(prefix));
            }
        } else if self.comp.open && (typed || moved) {
            self.update_completion();
        }
        if self.comp.open && focused {
            self.completion_keys(ui);
        }
        if let Some(ed) = &mut self.editor {
            ed.keys_held = self.comp.open;
        }
    }

    fn open_completion(&mut self, prefix: Option<String>) {
        let Some(ed) = &self.editor else {
            return;
        };
        let prefix = prefix.unwrap_or_else(|| ed.line_prefix());
        let start = MetaSourceEditor::word_start(&prefix);
        self.comp.anchor = prefix[..start].to_owned();
        self.comp.word = prefix[start..].to_owned();
        self.comp.line = ed.cursor().0;
        self.comp.items =
            MetaSourceEditor::suggestions(&prefix, &self.data.states, &self.completion_navs);
        if self.comp.items.is_empty() {
            self.close_completion();
            return;
        }
        self.comp.open = true;
        self.comp.shown = MetaSourceEditor::filter(&self.comp.items, &self.comp.word);
        if self.comp.shown.is_empty() {
            self.close_completion();
            return;
        }
        self.comp.sel = 0;
        self.comp.top = 0;
    }

    fn update_completion(&mut self) {
        let Some(ed) = &self.editor else {
            return;
        };
        let prefix = ed.line_prefix();
        if ed.cursor().0 != self.comp.line || !prefix.starts_with(&self.comp.anchor) {
            self.close_completion();
            return;
        }
        self.comp.word = prefix[self.comp.anchor.len()..].to_owned();
        self.comp.shown = MetaSourceEditor::filter(&self.comp.items, &self.comp.word);
        if self.comp.shown.is_empty() {
            self.close_completion();
            return;
        }
        self.comp.sel = self.comp.sel.min(self.comp.shown.len() - 1);
    }

    pub(super) fn close_completion(&mut self) {
        self.comp.open = false;
        self.comp.items.clear();
        self.comp.shown.clear();
        if let Some(ed) = &mut self.editor {
            ed.keys_held = false;
        }
    }

    fn accept(&mut self, shown_index: usize) {
        let Some(&i) = self.comp.shown.get(shown_index) else {
            return;
        };
        let text = self.comp.items[i].text.clone();
        let bytes = self.comp.word.len();
        self.close_completion();
        if let Some(ed) = &mut self.editor {
            ed.replace_before_cursor(bytes, &text);
            // Its own insert doesn't open the list again.
            self.last_change = ed.change_count();
            ed.request_focus();
        }
    }

    /// The list's keys, which the editor leaves while it is open.
    fn completion_keys(&mut self, ui: &mut Ui<'_, '_, '_>) {
        let n = self.comp.shown.len();
        let input = &mut *ui.ctx.input;
        if input.take_key(vk::DOWN) {
            self.comp.sel = (self.comp.sel + 1).min(n - 1);
        }
        if input.take_key(vk::UP) {
            self.comp.sel = self.comp.sel.saturating_sub(1);
        }
        if input.take_key(pyreal_rynthai_panel::code::key::PAGE_DOWN) {
            self.comp.sel = (self.comp.sel + ROWS).min(n - 1);
        }
        if input.take_key(pyreal_rynthai_panel::code::key::PAGE_UP) {
            self.comp.sel = self.comp.sel.saturating_sub(ROWS);
        }
        if input.take_key(vk::ESCAPE) {
            self.close_completion();
            return;
        }
        if input.take_key(vk::ENTER) || input.take_key(vk::TAB) {
            let sel = self.comp.sel;
            self.accept(sel);
        }
    }

    /// The completion list under the caret, over everything.
    pub(super) fn draw_completion(&mut self, ui: &mut Ui<'_, '_, '_>) {
        if !self.comp.open {
            return;
        }
        let pal = Pal::of(&ui.t);
        let n = self.comp.shown.len();
        let rows = n.min(ROWS);
        let row_h = ui.px(18.0);
        let width = ui.px(260.0);
        let (cx, cy) = self
            .editor
            .as_ref()
            .map_or((0.0, 0.0), CodeEditor::cursor_screen_pos);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: ten rows.
        let h = rows as f32 * row_h + ui.px(6.0);
        let (sw, sh) = ui.p.screen;
        let mut y = cy + ui.px(2.0);
        if y + h > sh {
            // Over the line instead.
            y -= h + ui.px(20.0);
        }
        let x = cx.clamp(0.0, (sw - width).max(0.0));
        let r = Rect::new(x, y, width, h);
        if self.comp.sel < self.comp.top {
            self.comp.top = self.comp.sel;
        }
        if self.comp.sel >= self.comp.top + ROWS {
            self.comp.top = self.comp.sel + 1 - ROWS;
        }
        self.comp.top = self.comp.top.min(n.saturating_sub(ROWS));
        let hovered = ui.ctx.input.hover(&r);
        if hovered && ui.ctx.input.wheel != 0.0 {
            let by = if ui.ctx.input.wheel > 0.0 { -3 } else { 3 };
            #[allow(clippy::cast_possible_wrap, clippy::cast_sign_loss)] // LINT-OK: a list's rows.
            let top = (self.comp.top as isize + by).clamp(0, n.saturating_sub(ROWS) as isize);
            #[allow(clippy::cast_sign_loss)] // LINT-OK: clamped to 0 and up.
            {
                self.comp.top = top as usize;
            }
            ui.ctx.input.wheel = 0.0;
        }
        flat::popup(ui, r);
        let iw = width - ui.px(6.0);
        let mut accept = None;
        for k in 0..rows {
            let i = self.comp.top + k;
            if i >= n {
                break;
            }
            let item = self.comp.items[self.comp.shown[i]].clone();
            #[allow(clippy::cast_precision_loss)] // LINT-OK: ten rows.
            let ir = Rect::new(x + ui.px(3.0), y + ui.px(3.0) + k as f32 * row_h, iw, row_h);
            let hit = ui.hit(&format!("completion {}", item.text), ir, true);
            let sel = i == self.comp.sel;
            if sel || hit.over {
                flat::fill(ui, ir, 2.0, if sel { pal.pick_sel } else { pal.btn_fill });
            }
            let code = ui.style(Face::Code12, kind_colour(&pal, item.kind), 0.0);
            ui.text(code, ir.x + ui.px(4.0), ir.y, row_h, &item.text);
            let small = ui.style(Face::Narrow9, pal.mute, 0.0);
            let desc = item.kind.label();
            let dw = ui.measure(&small, desc);
            ui.text(small, ir.right() - dw - ui.px(4.0), ir.y, row_h, desc);
            if hit.click {
                accept = Some(i);
            }
        }
        ui.flush_text();
        ui.ctx.input.popup(r);
        self.popups_last.push(r);
        let focused = self.focus == box_id(SOURCE_BOX);
        if let Some(i) = accept {
            self.accept(i);
        } else if !focused && !hovered && !ui.ctx.input.down[0] {
            self.close_completion();
        }
    }
}
