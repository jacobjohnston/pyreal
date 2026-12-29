//! A coloured editor of several lines for source text, in RynthSuite's look. It is RynthCore's
//! `CodeEditor` as the Meta panel's Source view sets it up, ImGuiColorTextEdit with line numbers
//! down its left, a tab four columns wide, the caret's line lit, no wrapping and a scroll bar. Its
//! owner says what colour each piece of a line is.
//!
//! The arrows move the caret, Shift extends the selection and Control moves by words. Home and End
//! go to the ends of the caret's line, or of the text with Control. Page Up and Page Down move a
//! page. Enter starts a new line indented as the one it leaves, and Tab puts in a tab. Typing
//! replaces the selection, and Backspace and Delete remove it or the character beside the caret.
//! Control with A selects everything, with C copies, with X cuts, with V pastes, with Z undoes and
//! with Y redoes. A press places the caret, a drag selects and a double-click selects a word.
//! While its owner holds the list keys, as the Meta panel does with its completion list open, Up,
//! Down, Page Up, Page Down, Enter, Tab and Escape are left to the owner.

use pyreal_ui_kit::draw::{Argb, Rect};
use pyreal_ui_kit::input::{is_typed, vk};

use crate::flat;
use crate::theme::Theme;
use crate::ui::{Face, Ui};

/// How many columns a tab takes, as RynthCore sets its editor.
pub const TAB: usize = 4;

/// The keys the editor answers beyond the kit's.
pub mod key {
    pub const PAGE_UP: usize = 0x21;
    pub const PAGE_DOWN: usize = 0x22;
    pub const INSERT: usize = 0x2D;
    pub const A: usize = 0x41;
    pub const C: usize = 0x43;
    pub const V: usize = 0x56;
    pub const X: usize = 0x58;
    pub const Y: usize = 0x59;
    pub const Z: usize = 0x5A;
}

/// The keys left to the owner while it holds them.
const HELD_KEYS: [usize; 7] = [
    vk::UP,
    vk::DOWN,
    key::PAGE_UP,
    key::PAGE_DOWN,
    vk::ENTER,
    vk::TAB,
    vk::ESCAPE,
];

/// How many changes the undo list keeps.
const UNDO_STEPS: usize = 200;

/// The One Dark colours, for source of any kind.
pub mod one_dark {
    use pyreal_ui_kit::draw::Argb;

    pub const GROUND: Argb = 0xFF28_2C34;
    pub const TEXT: Argb = 0xFFAB_B2BF;
    pub const COMMENT: Argb = 0xFF7F_848E;
    pub const RED: Argb = 0xFFE0_6C75;
    pub const GREEN: Argb = 0xFF98_C379;
    pub const YELLOW: Argb = 0xFFE5_C07B;
    pub const BLUE: Argb = 0xFF61_AFEF;
    pub const PURPLE: Argb = 0xFFC6_78DD;
    pub const CYAN: Argb = 0xFF56_B6C2;
    pub const ORANGE: Argb = 0xFFD1_9A66;
    pub const LINE_NUMBER: Argb = 0xFF63_6D83;
    pub const LINE: Argb = 0xFF31_353F;
    pub const LINE_IDLE: Argb = 0xFF2C_313C;
    pub const SELECTION: Argb = 0xFF3E_4451;
    pub const CARET: Argb = 0xFF52_8BFF;
}

/// The colours an editor is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeLook {
    /// Text no piece colours.
    pub text: Argb,
    pub number: Argb,
    pub ground: Argb,
    pub edge: Argb,
    /// The edge while the editor has the keyboard.
    pub edge_focus: Argb,
    /// The caret's line while the editor has the keyboard, and while it hasn't.
    pub line: Argb,
    pub line_idle: Argb,
    pub selection: Argb,
    pub caret: Argb,
}

impl CodeLook {
    /// The editor in One Dark under every scheme, its edge the theme's line (the accent with the
    /// keyboard).
    #[must_use]
    pub const fn of(t: &Theme) -> Self {
        Self {
            text: one_dark::TEXT,
            number: one_dark::LINE_NUMBER,
            ground: one_dark::GROUND,
            edge: t.line,
            edge_focus: t.accent,
            line: one_dark::LINE,
            line_idle: one_dark::LINE_IDLE,
            selection: one_dark::SELECTION,
            caret: one_dark::CARET,
        }
    }
}

/// A piece of a line in its own colour, by byte offsets into the line.
pub type Span = (usize, usize, Argb);

/// One state of the text, for undo and redo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Snap {
    chars: Vec<char>,
    caret: usize,
}

/// The editor's text, caret, selection, scroll and change count, which its owner keeps.
#[derive(Debug, Clone, Default)]
pub struct CodeEditor {
    chars: Vec<char>,
    /// The caret, and the other end of the selection, as characters.
    caret: usize,
    anchor: usize,
    scroll: f32,
    scroll_x: f32,
    changes: u32,
    clean: u32,
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    dragging: bool,
    focus_asked: bool,
    /// The caret moved, so the view follows it.
    follow: bool,
    /// The bottom left of the caret's cell on screen, as last drawn.
    caret_at: (f32, f32),
    /// The owner holds the list keys.
    pub keys_held: bool,
}

impl CodeEditor {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Puts `text` in place of the text, with no undo behind it. The editor is clean after it.
    pub fn set_text(&mut self, text: &str) {
        self.chars = text.replace("\r\n", "\n").chars().collect();
        self.caret = self.caret.min(self.chars.len());
        self.anchor = self.caret;
        self.undo.clear();
        self.redo.clear();
        self.changes = self.changes.wrapping_add(1);
        self.clean = self.changes;
        self.follow = true;
    }

    #[must_use]
    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    /// Counts the changes to the text, its edits, undos, redos and new texts.
    #[must_use]
    pub const fn change_count(&self) -> u32 {
        self.changes
    }

    /// Whether it was edited since the last new text or [`Self::mark_clean`].
    #[must_use]
    pub const fn is_dirty(&self) -> bool {
        self.changes != self.clean
    }

    pub fn mark_clean(&mut self) {
        self.clean = self.changes;
    }

    /// The editor takes the keyboard at its next draw.
    pub fn request_focus(&mut self) {
        self.focus_asked = true;
    }

    /// The bottom left of the caret's cell on screen, as last drawn.
    #[must_use]
    pub const fn cursor_screen_pos(&self) -> (f32, f32) {
        self.caret_at
    }

    /// The caret, as a character of the text.
    #[must_use]
    pub const fn caret(&self) -> usize {
        self.caret
    }

    /// The selection as a range of characters, empty when nothing is selected.
    #[must_use]
    pub fn selection(&self) -> std::ops::Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    /// Puts the caret at character `at`, selecting nothing.
    pub fn set_caret(&mut self, at: usize) {
        self.caret = at.min(self.chars.len());
        self.anchor = self.caret;
        self.follow = true;
    }

    /// Put the caret at the start of line `n`, counted from 1, and bring it into view.
    pub fn go_to_line(&mut self, n: usize) {
        let starts = line_starts(&self.chars);
        let at = starts[(n.max(1) - 1).min(starts.len() - 1)];
        self.set_caret(at);
        self.follow = true;
        self.focus_asked = true;
    }

    /// The caret's line from 0, and its column from 0 with each tab as wide as it is drawn.
    #[must_use]
    pub fn cursor(&self) -> (usize, usize) {
        let start = line_start(&self.chars, self.caret);
        let line = self.chars[..start].iter().filter(|c| **c == '\n').count();
        (line, column(&self.chars[start..self.caret]))
    }

    /// The caret's line up to the caret.
    #[must_use]
    pub fn line_prefix(&self) -> String {
        let start = line_start(&self.chars, self.caret);
        self.chars[start..self.caret].iter().collect()
    }

    /// The `bytes` bytes of UTF-8 before the caret, on its line, replaced by `text`, as one step
    /// to undo.
    pub fn replace_before_cursor(&mut self, bytes: usize, text: &str) {
        self.remember();
        let start = line_start(&self.chars, self.caret);
        let mut from = self.caret;
        let mut taken = 0;
        while from > start && taken < bytes {
            from -= 1;
            taken += self.chars[from].len_utf8();
        }
        let new: Vec<char> = text.chars().collect();
        let n = new.len();
        self.chars.splice(from..self.caret, new);
        self.caret = from + n;
        self.anchor = self.caret;
        self.changed();
    }

    /// `s` typed over the selection. A line break starts a new line indented as the caret's.
    pub fn type_text(&mut self, s: &str) {
        let s = s.replace("\r\n", "\n");
        let new: Vec<char> = s
            .chars()
            .filter(|c| *c == '\n' || *c == '\t' || is_typed(*c))
            .collect();
        if new.is_empty() && self.selection().is_empty() {
            return;
        }
        self.remember();
        self.cut_selection();
        for c in new {
            if c == '\n' {
                let start = line_start(&self.chars, self.caret);
                let indent: Vec<char> = self.chars[start..self.caret]
                    .iter()
                    .take_while(|c| **c == ' ' || **c == '\t')
                    .copied()
                    .collect();
                self.chars.insert(self.caret, '\n');
                self.caret += 1;
                let n = indent.len();
                self.chars.splice(self.caret..self.caret, indent);
                self.caret += n;
            } else {
                self.chars.insert(self.caret, c);
                self.caret += 1;
            }
        }
        self.anchor = self.caret;
        self.changed();
    }

    /// Text put in at the caret as it is, line breaks and all, as a paste is.
    pub fn paste(&mut self, s: &str) {
        let s = s.replace("\r\n", "\n");
        let new: Vec<char> = s
            .chars()
            .filter(|c| *c == '\n' || *c == '\t' || is_typed(*c))
            .collect();
        self.remember();
        self.cut_selection();
        let n = new.len();
        self.chars.splice(self.caret..self.caret, new);
        self.caret += n;
        self.anchor = self.caret;
        self.changed();
    }

    /// Key `k` with Shift and Control as given, `page` lines to a page. What it copied, for the
    /// clipboard, and whether it asks for the clipboard's text.
    pub fn key(&mut self, k: usize, shift: bool, ctrl: bool, page: usize) -> Keyed {
        let len = self.chars.len();
        let sel = self.selection();
        let mut out = Keyed::default();
        let to = match k {
            vk::LEFT if !shift && !sel.is_empty() => Some(sel.start),
            vk::RIGHT if !shift && !sel.is_empty() => Some(sel.end),
            vk::LEFT if ctrl => Some(word_left(&self.chars, self.caret)),
            vk::RIGHT if ctrl => Some(word_right(&self.chars, self.caret)),
            vk::LEFT => Some(self.caret.saturating_sub(1)),
            vk::RIGHT => Some((self.caret + 1).min(len)),
            vk::UP => Some(self.lines_away(-1)),
            vk::DOWN => Some(self.lines_away(1)),
            key::PAGE_UP => Some(self.lines_away(-isize::try_from(page).unwrap_or(1))),
            key::PAGE_DOWN => Some(self.lines_away(isize::try_from(page).unwrap_or(1))),
            vk::HOME if ctrl => Some(0),
            vk::END if ctrl => Some(len),
            vk::HOME => Some(line_start(&self.chars, self.caret)),
            vk::END => Some(line_end(&self.chars, self.caret)),
            _ => None,
        };
        if let Some(to) = to {
            self.caret = to;
            if !shift {
                self.anchor = to;
            }
            self.follow = true;
            return out;
        }
        match k {
            vk::BACK | vk::DELETE if shift && k == vk::DELETE && !sel.is_empty() => {
                out.copied = Some(self.chars[sel].iter().collect());
                self.remember();
                self.cut_selection();
                self.changed();
            }
            vk::BACK | vk::DELETE => {
                let range = if !sel.is_empty() {
                    sel
                } else if k == vk::BACK {
                    let from = if ctrl {
                        word_left(&self.chars, self.caret)
                    } else {
                        self.caret.saturating_sub(1)
                    };
                    from..self.caret
                } else {
                    let to = if ctrl {
                        word_right(&self.chars, self.caret)
                    } else {
                        (self.caret + 1).min(len)
                    };
                    self.caret..to
                };
                if !range.is_empty() {
                    self.remember();
                    self.chars.drain(range.clone());
                    self.caret = range.start;
                    self.anchor = self.caret;
                    self.changed();
                }
            }
            vk::ENTER => self.type_text("\n"),
            vk::TAB => self.type_text("\t"),
            key::A if ctrl => {
                self.anchor = 0;
                self.caret = len;
            }
            key::C | key::INSERT if ctrl && !sel.is_empty() => {
                out.copied = Some(self.chars[sel].iter().collect());
            }
            key::X if ctrl && !sel.is_empty() => {
                out.copied = Some(self.chars[sel].iter().collect());
                self.remember();
                self.cut_selection();
                self.changed();
            }
            key::V if ctrl => out.paste = true,
            key::INSERT if shift => out.paste = true,
            key::Z if ctrl && shift => self.redo(),
            key::Z if ctrl => self.undo(),
            key::Y if ctrl => self.redo(),
            _ => out.unused = true,
        }
        out
    }

    /// Back to the text before the last change.
    pub fn undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            let now = Snap {
                chars: std::mem::take(&mut self.chars),
                caret: self.caret,
            };
            self.redo.push(now);
            self.chars = s.chars;
            self.set_caret(s.caret);
            self.changes = self.changes.wrapping_add(1);
        }
    }

    /// The last change undone, made again.
    pub fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            let now = Snap {
                chars: std::mem::take(&mut self.chars),
                caret: self.caret,
            };
            self.undo.push(now);
            self.chars = s.chars;
            self.set_caret(s.caret);
            self.changes = self.changes.wrapping_add(1);
        }
    }

    /// The character at the same column `by` lines away, or the end of the text that way.
    fn lines_away(&self, by: isize) -> usize {
        let start = line_start(&self.chars, self.caret);
        let col = column(&self.chars[start..self.caret]);
        let mut s = start;
        let mut left = by;
        while left < 0 {
            if s == 0 {
                return 0;
            }
            s = line_start(&self.chars, s - 1);
            left += 1;
        }
        while left > 0 {
            let e = line_end(&self.chars, s);
            if e >= self.chars.len() {
                return self.chars.len();
            }
            s = e + 1;
            left -= 1;
        }
        let e = line_end(&self.chars, s);
        s + index_at_column(&self.chars[s..e], col)
    }

    fn remember(&mut self) {
        self.undo.push(Snap {
            chars: self.chars.clone(),
            caret: self.caret,
        });
        if self.undo.len() > UNDO_STEPS {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn cut_selection(&mut self) {
        let sel = self.selection();
        if !sel.is_empty() {
            self.chars.drain(sel.clone());
            self.caret = sel.start;
            self.anchor = sel.start;
        }
    }

    fn changed(&mut self) {
        self.changes = self.changes.wrapping_add(1);
        self.follow = true;
    }

    /// The editor over `r`, named `name` for tests, focused while `focus` holds `id`, its lines
    /// coloured by `colour` (each line's number from 0 and its text; byte offsets into it). Whether
    /// it has the keyboard.
    #[allow(clippy::too_many_lines, clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        r: Rect,
        focus: &mut u32,
        id: u32,
        look: &CodeLook,
        colour: &dyn Fn(usize, &str) -> Vec<Span>,
    ) -> bool {
        ui.note(name, r);
        if self.focus_asked {
            *focus = id;
            self.focus_asked = false;
        }
        // The source's colours are drawn as they are, whatever the scheme.
        let theme = ui.t;
        ui.t.as_is = true;
        flat::fill(ui, r, 3.0, look.ground);
        ui.t.as_is = theme.as_is;
        let edge = if *focus == id {
            look.edge_focus
        } else {
            look.edge
        };
        flat::edge(ui, r, 3.0, edge);
        ui.t.as_is = true;
        let style = ui.style(Face::Code12, look.text, 0.0);
        let line_h = ui.p.line_height(&style).round().max(1.0);
        let starts = line_starts(&self.chars);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a text's lines.
        let content_h = starts.len() as f32 * line_h + ui.px(4.0);
        let numbers = ui.measure(&style, &format!(" {} ", starts.len()));
        let gutter = numbers + ui.px(10.0);
        let inner = Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: rows shown.
        let page = ((inner.h / line_h).floor() as usize).max(1);

        // The keys, while it has the keyboard.
        let mut focused = *focus == id;
        if focused {
            ui.ctx.input.text_focus = true;
            let (shift, ctrl) = (ui.ctx.input.shift, ui.ctx.input.ctrl);
            // Control with Space is the owner's, as RynthCore's completion key.
            if ctrl && ui.ctx.input.keys.contains(&vk::SPACE) {
                ui.ctx.input.chars.retain(|c| *c != ' ');
            }
            let typed: String = ui.ctx.input.chars.drain(..).collect();
            if !typed.is_empty() && !ctrl {
                self.type_text(&typed);
            }
            let keys = std::mem::take(&mut ui.ctx.input.keys);
            for k in keys {
                if (self.keys_held && HELD_KEYS.contains(&k)) || k == vk::ESCAPE || k == vk::SPACE {
                    ui.ctx.input.keys.push(k);
                    continue;
                }
                let out = self.key(k, shift, ctrl, page);
                if let Some(c) = out.copied {
                    ui.ctx.input.copied = Some(c);
                }
                if out.paste {
                    if let Some(t) = ui.ctx.input.paste.take() {
                        self.paste(&t);
                    }
                }
                if out.unused {
                    ui.ctx.input.keys.push(k);
                }
            }
        }

        // The view follows the caret.
        let starts = line_starts(&self.chars);
        let (line, col) = self.cursor();
        if self.follow {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a text's lines.
            let top = line as f32 * line_h;
            if top < self.scroll {
                self.scroll = top;
            } else if top + line_h > self.scroll + inner.h {
                self.scroll = top + line_h - inner.h;
            }
        }
        ui.t.as_is = theme.as_is;
        let bar = flat::scroll(
            ui,
            &format!("{name} scroll"),
            inner,
            content_h,
            &mut self.scroll,
        );
        ui.t.as_is = true;
        let text_area = Rect::new(inner.x, inner.y, (inner.w - bar).max(0.0), inner.h);
        let text_x = text_area.x + gutter;
        let view_w = (text_area.right() - text_x - ui.px(4.0)).max(1.0);
        let shown_of = |chars: &[char]| -> String { expand(chars) };
        if self.follow {
            let s = line_start(&self.chars, self.caret);
            let x = ui.measure(&style, &shown_of(&self.chars[s..self.caret]));
            if x < self.scroll_x {
                self.scroll_x = x;
            } else if x > self.scroll_x + view_w {
                self.scroll_x = x - view_w;
            }
            self.follow = false;
        }
        let top = text_area.y - self.scroll;

        // The pointer: a press places the caret, a drag selects, a double-click takes a word.
        let at_pointer = |ui: &Ui<'_, '_, '_>, chars: &[char], starts: &[usize]| -> usize {
            let (mx, my) = ui.ctx.input.mouse;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: a row.
            let n = (((my - top) / line_h).floor().max(0.0) as usize).min(starts.len() - 1);
            let s = starts[n];
            let e = line_end(chars, s);
            let shown: Vec<char> = expand(&chars[s..e]).chars().collect();
            let col =
                pyreal_ui_kit::edit::char_at(ui.p, &style, &shown, mx - text_x + self.scroll_x);
            s + index_at_column(&chars[s..e], col)
        };
        let input = &ui.ctx.input;
        if input.pressed[0] {
            if input.hover(&text_area) {
                *focus = id;
                focused = true;
                let double = input.double;
                let shift = input.shift;
                let at = at_pointer(ui, &self.chars, &starts);
                if double {
                    let s = word_left(&self.chars, (at + 1).min(self.chars.len()));
                    let s = if self.chars.get(at).copied().is_some_and(is_word) {
                        s
                    } else {
                        at
                    };
                    self.anchor = s;
                    self.caret = word_end(&self.chars, s);
                    self.dragging = false;
                } else {
                    self.caret = at;
                    if !shift {
                        self.anchor = at;
                    }
                    self.dragging = true;
                }
                ui.ctx.input.pressed[0] = false;
                ui.ctx.input.captured = true;
            } else if *focus == id && !input.hover(&r) {
                *focus = 0;
                focused = false;
            }
        } else if self.dragging {
            if ui.ctx.input.down[0] {
                self.caret = at_pointer(ui, &self.chars, &starts);
                self.follow = true;
            } else {
                self.dragging = false;
            }
        }

        // The lines in sight.
        let sel = self.selection();
        let blink = focused && (ui.ctx.time * 2.0).fract() < 0.5;
        ui.flush_text();
        ui.p.list.push_clip(text_area);
        let number_style = ui.style(Face::Code12, look.number, 0.0);
        for (n, &s) in starts.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a text's lines.
            let y = top + n as f32 * line_h;
            if y + line_h < text_area.y || y > text_area.bottom() {
                continue;
            }
            let e = line_end(&self.chars, s);
            if n == line {
                let fill = if focused { look.line } else { look.line_idle };
                ui.fill(Rect::new(text_area.x, y, text_area.w, line_h), fill);
            }
            let label = (n + 1).to_string();
            let lw = ui.measure(&number_style, &label);
            ui.text_clipped(
                number_style,
                text_x - ui.px(10.0) - lw,
                y,
                line_h,
                &label,
                text_area,
            );
            let clip = Rect::new(text_x, text_area.y, view_w + ui.px(4.0), text_area.h);
            let x0 = text_x - self.scroll_x;
            // The selection on this line, and a little past its end where it runs on.
            let (a, b) = (sel.start.max(s), sel.end.min(e));
            let past = sel.end > e && sel.start <= e;
            if a < b || past {
                let xa = x0 + ui.measure(&style, &shown_of(&self.chars[s..a.min(e)]));
                let xb = x0 + ui.measure(&style, &shown_of(&self.chars[s..b.max(a).min(e)]));
                let xb = if past { xb + ui.px(5.0) } else { xb };
                ui.p.list.push_clip(clip);
                ui.fill(Rect::new(xa, y, xb - xa, line_h), look.selection);
                ui.p.list.pop_clip();
            }
            // The text in its colours.
            let text: String = self.chars[s..e].iter().collect();
            let mut tone: Vec<Argb> = vec![look.text; e - s];
            for (from, to, c) in colour(n, &text) {
                for (i, (at, _)) in text.char_indices().enumerate() {
                    if at >= from && at < to {
                        tone[i] = c;
                    }
                }
            }
            let mut i = 0;
            while i < tone.len() {
                let mut j = i + 1;
                while j < tone.len() && tone[j] == tone[i] {
                    j += 1;
                }
                let before = column(&self.chars[s..s + i]);
                let piece = expand_from(&self.chars[s + i..s + j], before);
                if !piece.trim().is_empty() {
                    let x = x0 + ui.measure(&style, &shown_of(&self.chars[s..s + i]));
                    let st = ui.style(Face::Code12, tone[i], 0.0);
                    ui.text_clipped(st, x, y, line_h, &piece, clip);
                }
                i = j;
            }
            if n == line {
                let x = x0 + ui.measure(&style, &shown_of(&self.chars[s..self.caret]));
                self.caret_at = (x, y + line_h);
                if blink {
                    ui.p.list.push_clip(clip);
                    let w = ui.px(1.2).max(1.0);
                    ui.fill(Rect::new(x, y + 1.0, w, line_h - 2.0), look.caret);
                    ui.p.list.pop_clip();
                }
            }
        }
        ui.flush_text();
        ui.p.list.pop_clip();
        ui.t = theme;
        let _ = col;
        focused
    }
}

/// What a key did beyond the text: what it copied, whether it asks for the clipboard's text, and
/// whether the editor has no use for it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Keyed {
    pub copied: Option<String>,
    pub paste: bool,
    pub unused: bool,
}

/// Where each line starts, as characters.
fn line_starts(chars: &[char]) -> Vec<usize> {
    let mut out = vec![0];
    for (i, c) in chars.iter().enumerate() {
        if *c == '\n' {
            out.push(i + 1);
        }
    }
    out
}

/// The start of the line `at` is on.
#[must_use]
pub fn line_start(chars: &[char], at: usize) -> usize {
    let at = at.min(chars.len());
    chars[..at]
        .iter()
        .rposition(|c| *c == '\n')
        .map_or(0, |i| i + 1)
}

/// The end of the line `at` is on, before its line break.
#[must_use]
pub fn line_end(chars: &[char], at: usize) -> usize {
    let at = at.min(chars.len());
    chars[at..]
        .iter()
        .position(|c| *c == '\n')
        .map_or(chars.len(), |i| at + i)
}

/// How many columns the start of a line `chars` takes, a tab reaching the next stop.
#[must_use]
pub fn column(chars: &[char]) -> usize {
    chars.iter().fold(0, |col, c| next_column(col, *c))
}

fn next_column(col: usize, c: char) -> usize {
    if c == '\t' {
        (col / TAB + 1) * TAB
    } else {
        col + 1
    }
}

/// The character of a line `chars` nearest column `col`.
#[must_use]
pub fn index_at_column(chars: &[char], col: usize) -> usize {
    let mut at = 0;
    for (i, c) in chars.iter().enumerate() {
        let next = next_column(at, *c);
        if 2 * col < at + next {
            return i;
        }
        at = next;
    }
    chars.len()
}

/// A line as drawn, its tabs spaces to the next stop.
#[must_use]
pub fn expand(chars: &[char]) -> String {
    expand_from(chars, 0)
}

/// [`expand`] for a piece of a line starting at column `from`.
fn expand_from(chars: &[char], from: usize) -> String {
    let mut out = String::new();
    let mut col = from;
    for c in chars {
        let next = next_column(col, *c);
        if *c == '\t' {
            out.extend(std::iter::repeat_n(' ', next - col));
        } else {
            out.push(*c);
        }
        col = next;
    }
    out
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn word_left(chars: &[char], at: usize) -> usize {
    let mut i = at.min(chars.len());
    while i > 0 && !is_word(chars[i - 1]) {
        i -= 1;
    }
    while i > 0 && is_word(chars[i - 1]) {
        i -= 1;
    }
    i
}

fn word_right(chars: &[char], at: usize) -> usize {
    let mut i = at.min(chars.len());
    while i < chars.len() && is_word(chars[i]) {
        i += 1;
    }
    while i < chars.len() && !is_word(chars[i]) {
        i += 1;
    }
    i
}

fn word_end(chars: &[char], at: usize) -> usize {
    let mut i = at.min(chars.len());
    while i < chars.len() && is_word(chars[i]) {
        i += 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use pyreal_ui_kit::art::Art;
    use pyreal_ui_kit::colours::Colours;
    use pyreal_ui_kit::draw::DrawList;
    use pyreal_ui_kit::input::InputFrame;
    use pyreal_ui_kit::paint::Painter;
    use pyreal_ui_kit::widgets::Ctx;

    use super::*;

    #[test]
    fn the_editor_is_one_dark_with_the_theme_s_edge() {
        let t = Theme::pyreal(0xFFFF_FFFF, 0xFFC8_C4BA);
        let look = CodeLook::of(&t);
        assert_eq!(
            (look.text, look.ground, look.edge),
            (one_dark::TEXT, one_dark::GROUND, t.line)
        );
        assert_eq!(look.edge_focus, t.accent);
    }

    fn editor(text: &str, caret: usize) -> CodeEditor {
        let mut e = CodeEditor::new();
        e.set_text(text);
        e.set_caret(caret);
        e
    }

    #[test]
    fn a_tab_reaches_the_next_stop_four_columns_on() {
        let line: Vec<char> = "\tab\tc".chars().collect();
        assert_eq!(column(&line[..1]), 4);
        assert_eq!(column(&line[..3]), 6);
        assert_eq!(column(&line[..4]), 8);
        assert_eq!(expand(&line), "    ab  c");
        assert_eq!(index_at_column(&line, 4), 1);
        assert_eq!(index_at_column(&line, 1), 0);
        assert_eq!(index_at_column(&line, 3), 1);
        assert_eq!(index_at_column(&line, 40), 5);
    }

    #[test]
    fn the_cursor_is_its_line_and_its_drawn_column() {
        let e = editor("STATE: {\n\tIF: Always", 13);
        assert_eq!(e.cursor(), (1, 7));
        assert_eq!(e.line_prefix(), "\tIF:");
    }

    #[test]
    fn enter_keeps_the_line_s_indent_and_tab_puts_in_a_tab() {
        let mut e = editor("\tIF: Always", 11);
        e.key(vk::ENTER, false, false, 10);
        assert_eq!(e.text(), "\tIF: Always\n\t");
        e.key(vk::TAB, false, false, 10);
        e.type_text("DO:");
        assert_eq!(e.text(), "\tIF: Always\n\t\tDO:");
        assert!(e.is_dirty());
        e.mark_clean();
        assert!(!e.is_dirty());
    }

    #[test]
    fn up_and_down_keep_the_column_and_home_and_end_go_to_the_line_s_ends() {
        let mut e = editor("abcdef\nab\nabcdef", 5);
        e.key(vk::DOWN, false, false, 10);
        assert_eq!(e.caret(), 9, "the end of the short line");
        e.key(vk::DOWN, false, false, 10);
        assert_eq!(e.caret(), 12);
        e.key(vk::HOME, false, false, 10);
        assert_eq!(e.caret(), 10);
        e.key(vk::END, true, false, 10);
        assert_eq!(e.selection(), 10..16);
        e.key(vk::HOME, false, true, 10);
        assert_eq!(e.caret(), 0);
        e.key(key::PAGE_DOWN, false, false, 10);
        assert_eq!(e.caret(), 16);
    }

    #[test]
    fn words_are_moved_over_and_deleted_whole_with_control() {
        let mut e = editor("SetState Hunt", 13);
        e.key(vk::LEFT, false, true, 10);
        assert_eq!(e.caret(), 9);
        e.key(vk::BACK, false, true, 10);
        assert_eq!(e.text(), "Hunt");
    }

    #[test]
    fn copy_cut_paste_undo_and_redo() {
        let mut e = editor("IF: Always", 0);
        e.key(key::A, false, true, 10);
        assert_eq!(e.selection(), 0..10);
        let c = e.key(key::C, false, true, 10);
        assert_eq!(c.copied.as_deref(), Some("IF: Always"));
        let x = e.key(key::X, false, true, 10);
        assert_eq!(x.copied.as_deref(), Some("IF: Always"));
        assert_eq!(e.text(), "");
        assert!(e.key(key::V, false, true, 10).paste);
        e.paste("DO: None\r\nDO: Chat");
        assert_eq!(e.text(), "DO: None\nDO: Chat");
        e.undo();
        assert_eq!(e.text(), "");
        e.undo();
        assert_eq!(e.text(), "IF: Always");
        e.redo();
        assert_eq!(e.text(), "");
        let before = e.change_count();
        e.key(key::Y, false, true, 10);
        assert_eq!(e.text(), "DO: None\nDO: Chat");
        assert_ne!(e.change_count(), before);
        assert!(e.key(vk::F12, false, false, 10).unused);
    }

    #[test]
    fn a_completion_replaces_the_word_before_the_caret() {
        let mut e = editor("IF: Alw", 7);
        e.replace_before_cursor(3, "Always");
        assert_eq!(e.text(), "IF: Always");
        assert_eq!(e.caret(), 10);
        e.undo();
        assert_eq!(e.text(), "IF: Alw");
    }

    /// `e` drawn once over a box at (10, 10) with `input`. Whether it has the keyboard.
    fn drawn(e: &mut CodeEditor, input: &mut InputFrame, focus: &mut u32) -> bool {
        let art = Art::empty();
        let mut list = DrawList::default();
        let colours = Colours::default();
        let mut p = Painter {
            list: &mut list,
            art: &art,
            scale: 1.0,
            screen: (800.0, 600.0),
            fade: 1.0,
        };
        let mut ctx = Ctx {
            time: 1.0,
            dt: 1.0 / 60.0,
            input,
            colours: &colours,
            hot: false,
        };
        let t = Theme::pyreal(0xFFFF_FFFF, 0xFFC8_C4BA);
        let mut ui = Ui::with_theme(&mut p, &mut ctx, 100, t);
        let look = CodeLook::of(&t);
        let colour = |_: usize, _: &str| -> Vec<Span> { vec![(0, 2, 0xFF00_FF00)] };
        e.draw(
            &mut ui,
            "code",
            Rect::new(10.0, 10.0, 300.0, 200.0),
            focus,
            7,
            &look,
            &colour,
        )
    }

    #[test]
    fn a_press_in_it_takes_the_keyboard_and_typing_goes_in() {
        let mut e = editor("IF: Always", 0);
        let mut focus = 0;
        let mut input = InputFrame {
            mouse: (200.0, 15.0),
            pressed: [true, false, false],
            down: [true, false, false],
            ..InputFrame::default()
        };
        assert!(drawn(&mut e, &mut input, &mut focus));
        assert_eq!(focus, 7);
        assert_eq!(e.caret(), 10, "past the end of the first line");
        let mut input = InputFrame {
            mouse: (200.0, 15.0),
            chars: vec!['!'],
            keys: vec![vk::ESCAPE],
            ..InputFrame::default()
        };
        assert!(drawn(&mut e, &mut input, &mut focus));
        assert_eq!(e.text(), "IF: Always!");
        assert_eq!(input.keys, vec![vk::ESCAPE], "Escape is the owner's");
        assert!(input.text_focus);
        let mut input = InputFrame {
            mouse: (700.0, 500.0),
            pressed: [true, false, false],
            ..InputFrame::default()
        };
        assert!(!drawn(&mut e, &mut input, &mut focus));
        assert_eq!(focus, 0);
    }

    #[test]
    fn held_keys_and_control_space_are_left_to_the_owner() {
        let mut e = editor("IF: ", 4);
        e.keys_held = true;
        let mut focus = 7;
        let mut input = InputFrame {
            keys: vec![vk::DOWN, vk::ENTER, vk::SPACE],
            chars: vec![' '],
            ctrl: true,
            ..InputFrame::default()
        };
        drawn(&mut e, &mut input, &mut focus);
        assert_eq!(e.text(), "IF: ");
        assert_eq!(input.keys, vec![vk::DOWN, vk::ENTER, vk::SPACE]);
        let (x, y) = e.cursor_screen_pos();
        assert!(x > 10.0 && y > 10.0);
    }
}
