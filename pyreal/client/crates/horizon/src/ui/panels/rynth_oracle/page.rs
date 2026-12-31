//! What RynthOracle's pages draw with: lines and controls laid out from the top down, a row at a
//! time, in areas that scroll.

use std::collections::{BTreeMap, BTreeSet};

use pyreal_rynth_oracle::places::Stop;
use pyreal_rynthai_panel::flat::{self, Entry, Look, RowMark, CONTROL_H, ROW_H};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::icons::mix;
use pyreal_rynthai_panel::theme::{fixed, Theme};
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::character::Raise;
use super::state::Oracle;
use crate::draw::{Argb, Rect};
use crate::ui::game::GameState;
use crate::ui::kit;

/// A line of text.
pub(super) const LINE: f32 = 16.0;
/// The room a field's name has.
const NAME_W: f32 = 124.0;
/// Between two controls.
const GAP: f32 = 6.0;

/// The pages' own state: how far each scrolls, what is folded and the list open.
#[derive(Debug, Default)]
pub struct Pages {
    scrolls: BTreeMap<&'static str, (f32, f32)>,
    /// The sections turned from how they start.
    folds: BTreeSet<&'static str>,
    /// The dropdown whose list is open, and where the list stood.
    pub menu: Option<(&'static str, Rect)>,
    /// The row picked from a list, for its dropdown to take.
    picked: Option<(&'static str, usize)>,
    /// What came of the last Go, Route or Arrow.
    pub nav_message: String,
    /// The session's numbers, for the Character tab.
    pub rates: Option<crate::ui::session_rates::Rates>,
    /// The Refresh row: the page asked for, what was asked and when.
    pub refresh: Option<super::Refreshed>,
}

/// Where a place's keys lead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Walk there.
    Go,
    /// Only plan it.
    Route,
    /// Only point at it.
    Arrow,
}

/// A dropdown's open list.
struct Menu {
    name: &'static str,
    anchor: Rect,
    rows: Vec<String>,
    chosen: usize,
}

/// A column of a table: its head and its width, or all that is left at 0.
pub(super) struct Column(pub &'static str, pub f32);

/// One frame's drawing of a window.
pub(super) struct Page<'x, 'p, 'a, 'd> {
    pub ui: Ui<'x, 'p, 'a>,
    pub o: &'d mut Oracle,
    pub g: &'d GameState,
    pub focus: &'d mut u32,
    /// The window's body.
    pub body: Rect,
    /// What the lines run across, and where the next one goes.
    pub area: Rect,
    pub x: f32,
    pub y: f32,
    in_row: bool,
    open: Option<(&'static str, Rect, f32)>,
    menu: Option<Menu>,
    menu_was: usize,
    /// A place whose key was pressed.
    pub way: Option<(Way, Stop)>,
    /// A raise whose key was pressed.
    pub raise: Option<Raise>,
}

impl<'x, 'p, 'a, 'd> Page<'x, 'p, 'a, 'd> {
    pub fn new(
        ui: Ui<'x, 'p, 'a>,
        o: &'d mut Oracle,
        g: &'d GameState,
        focus: &'d mut u32,
        body: Rect,
    ) -> Self {
        let mut page = Self {
            ui,
            o,
            g,
            focus,
            body,
            area: body,
            x: body.x,
            y: body.y,
            in_row: false,
            open: None,
            menu: None,
            menu_was: 0,
            way: None,
            raise: None,
        };
        page.menu_was = page.ui.ctx.input.occluders.len();
        if let Some((_, r)) = page.o.pages.menu {
            page.ui.ctx.input.occluders.push(r);
        }
        page
    }

    /// Draws the open list over the rest; the page's drawing is over.
    pub fn end(mut self) -> (Ui<'x, 'p, 'a>, Option<(Way, Stop)>, Option<Raise>) {
        self.close();
        self.ui.ctx.input.occluders.truncate(self.menu_was);
        let press = self.ui.ctx.input.pressed[0];
        match self.menu.take() {
            Some(m) => {
                let rows: Vec<(&str, &str)> = m.rows.iter().map(|r| (r.as_str(), "")).collect();
                self.ui.clear_tip();
                let (r, picked) = flat::menu(
                    &mut self.ui,
                    m.name,
                    m.anchor,
                    self.body,
                    &rows,
                    Some(m.chosen),
                );
                let inside = self.ui.ctx.input.hover(&r) || self.ui.ctx.input.hover(&m.anchor);
                self.o.pages.menu = if picked.is_some() || press && !inside {
                    None
                } else {
                    Some((m.name, r))
                };
                self.o.pages.picked = picked.map(|i| (m.name, i));
            }
            // Its dropdown isn't on the page any more.
            None => self.o.pages.menu = None,
        }
        (self.ui, self.way, self.raise)
    }

    pub fn u(&self, v: f32) -> f32 {
        self.ui.px(v)
    }

    pub fn t(&self) -> Theme {
        self.ui.t
    }

    /// Whether a band `h` tall at `y` shows.
    fn seen(&self, h: f32) -> bool {
        self.open
            .is_none_or(|(_, r, _)| self.y + h > r.y && self.y < r.bottom())
    }

    // ── Areas ────────────────────────────────────────────────────────

    /// Everything after this scrolls over `r`, until [`Self::close`].
    pub fn scrolled(&mut self, name: &'static str, r: Rect) {
        self.close();
        let (mut offset, content) = self.o.pages.scrolls.get(name).copied().unwrap_or_default();
        let bar = flat::scroll(&mut self.ui, name, r, content, &mut offset);
        self.o.pages.scrolls.insert(name, (offset, content));
        self.ui.flush_text();
        self.ui.p.list.push_clip(r);
        self.area = Rect::new(r.x, r.y, r.w - bar, r.h);
        self.x = r.x;
        self.y = (r.y - offset).round();
        self.open = Some((name, r, self.y));
    }

    /// Ends the scrolled area.
    pub fn close(&mut self) {
        self.end_row();
        let Some((name, r, top)) = self.open.take() else {
            return;
        };
        self.ui.flush_text();
        self.ui.p.list.pop_clip();
        let content = self.y - top;
        self.o.pages.scrolls.entry(name).or_default().1 = content;
        self.area = self.body;
        self.y = r.bottom();
        self.x = self.body.x;
    }

    /// What is left of the body under the last line.
    pub fn rest(&mut self) -> Rect {
        self.end_row();
        let h = (self.body.bottom() - self.y).max(0.0);
        Rect::new(self.body.x, self.y, self.body.w, h)
    }

    pub fn scroll_to_top(&mut self, name: &'static str) {
        self.o.pages.scrolls.remove(name);
    }

    // ── Lines ────────────────────────────────────────────────────────

    pub fn gap(&mut self, h: f32) {
        self.end_row();
        self.y += self.u(h);
    }

    /// `text` in `r`, cut to fit and whole on hover while cut; its width.
    pub fn words_in(&mut self, r: Rect, color: Argb, text: &str) -> f32 {
        let style = self.ui.style(Face::Narrow11, color, 0.0);
        let (shown, cut) = kit::end_ellipsis(self.ui.p, &style, text, r.w.max(0.0));
        if cut && self.ui.ctx.over_quiet(&r) {
            self.ui.tip(text, &[]);
        }
        self.ui.text(style, r.x, r.y, r.h, &shown)
    }

    /// A line of text of its own.
    pub fn line(&mut self, color: Argb, text: &str) {
        self.end_row();
        let h = self.u(LINE);
        if self.seen(h) {
            let r = Rect::new(self.area.x, self.y, self.area.w, h);
            self.words_in(r, color, text);
        }
        self.y += h;
    }

    /// [`Self::line`], and what `tip` says on hover.
    pub fn line_tip(&mut self, color: Argb, text: &str, tip: &str) {
        self.end_row();
        let r = Rect::new(self.area.x, self.y, self.area.w, self.u(LINE));
        if self.ui.ctx.over_quiet(&r) {
            self.ui.tip(text, &[tip]);
        }
        self.line(color, text);
    }

    /// Text over as many lines as it needs, `indent` in from the left.
    pub fn para_in(&mut self, indent: f32, color: Argb, text: &str) {
        self.end_row();
        let style = self.ui.style(Face::Narrow11, color, 0.0);
        let (h, x) = (self.u(LINE), self.area.x + self.u(indent));
        let w = (self.area.right() - x).max(1.0);
        for line in self.ui.p.wrap(&style, text, w) {
            if self.seen(h) {
                self.ui.text(style, x, self.y, h, &line);
            }
            self.y += h;
        }
    }

    pub fn para(&mut self, color: Argb, text: &str) {
        self.para_in(0.0, color, text);
    }

    /// A section's head.
    pub fn section(&mut self, name: &str) {
        self.gap(4.0);
        let h = self.u(20.0);
        if self.seen(h) {
            flat::section(&mut self.ui, self.area.x, self.y, self.area.w, name);
        }
        self.y += h;
    }

    /// A section that folds; whether it is open.
    pub fn fold(&mut self, id: &'static str, name: &str, open: bool) -> bool {
        self.gap(4.0);
        let open = open != self.o.pages.folds.contains(id);
        let r = Rect::new(self.area.x, self.y, self.area.w, self.u(20.0));
        if self.seen(r.h) {
            let hit = self.ui.hit(id, r, true);
            let t = self.t();
            let g = if open {
                Glyph::CaretDown
            } else {
                Glyph::CaretRight
            };
            let side = Rect::new(r.x, r.y, self.u(14.0), self.u(16.0));
            let color = if hit.over { t.accent } else { t.dim };
            flat::icon(&mut self.ui, g, side, 10.0, color);
            let x = side.right() + self.u(2.0);
            flat::section(&mut self.ui, x, r.y, r.right() - x, name);
            if hit.click && !self.o.pages.folds.remove(id) {
                self.o.pages.folds.insert(id);
            }
        }
        self.y += r.h;
        open
    }

    /// Pairs of a name and a value, two across while there is room.
    pub fn fields(&mut self, pairs: &[(&str, String)]) {
        self.end_row();
        let (h, name_w) = (self.u(LINE), self.u(NAME_W));
        let two = self.area.w >= self.u(440.0);
        let cell = if two { self.area.w / 2.0 } else { self.area.w };
        for (i, (name, value)) in pairs.iter().enumerate() {
            let right = two && i % 2 == 1;
            let x = self.area.x + if right { cell } else { 0.0 };
            if self.seen(h) {
                let t = self.t();
                self.words_in(Rect::new(x, self.y, name_w, h), t.dim, name);
                let r = Rect::new(x + name_w, self.y, cell - name_w - self.u(GAP), h);
                self.words_in(r, t.text, value);
            }
            if !two || right || i + 1 == pairs.len() {
                self.y += h;
            }
        }
    }

    /// A name, and a value beside it in `color`.
    pub fn field(&mut self, name: &str, color: Argb, value: &str) {
        self.end_row();
        let (h, name_w) = (self.u(LINE), self.u(NAME_W));
        if self.seen(h) {
            let dim = self.t().dim;
            let (x, y) = (self.area.x, self.y);
            self.words_in(Rect::new(x, y, name_w, h), dim, name);
            let r = Rect::new(x + name_w, y, self.area.w - name_w, h);
            self.words_in(r, color, value);
        }
        self.y += h;
    }

    /// A bar filled to `share` with `text` over it.
    pub fn bar(&mut self, share: f32, text: &str, tip: &str) {
        self.end_row();
        let r = Rect::new(self.area.x, self.y, self.area.w, self.u(16.0));
        if self.seen(r.h) {
            let t = self.t();
            flat::fill(&mut self.ui, r, 3.0, t.inset);
            let done = Rect::new(r.x, r.y, (r.w * share.clamp(0.0, 1.0)).round(), r.h);
            if done.w >= 1.0 {
                flat::fill(&mut self.ui, done, 3.0, mix(t.bg, t.accent, 0.4));
            }
            flat::edge(&mut self.ui, r, 3.0, t.line);
            let style = self.ui.style(Face::Narrow11, t.text, 0.0);
            let room = r.w - self.u(12.0);
            let (shown, cut) = kit::end_ellipsis(self.ui.p, &style, text, room);
            let w = self.ui.measure(&style, &shown);
            self.ui.text(style, r.x + (r.w - w) / 2.0, r.y, r.h, &shown);
            if self.ui.ctx.over_quiet(&r) && (cut || !tip.is_empty()) {
                let says: &[&str] = if tip.is_empty() { &[] } else { &[tip] };
                self.ui.tip(text, says);
            }
        }
        self.y += r.h + self.u(4.0);
    }

    // ── Rows of controls ─────────────────────────────────────────────

    /// Room for a control `w` wide in the row, which goes on under itself when it is full.
    fn place(&mut self, w: f32) -> Rect {
        let h = self.u(CONTROL_H).round();
        if !self.in_row {
            self.in_row = true;
            self.x = self.area.x;
        } else if self.x + w > self.area.right() + 0.5 {
            self.x = self.area.x;
            self.y += h + self.u(4.0);
        }
        let r = Rect::new(self.x, self.y, w.min(self.area.w), h);
        self.x += w + self.u(GAP);
        r
    }

    pub fn end_row(&mut self) {
        if std::mem::take(&mut self.in_row) {
            self.y += self.u(CONTROL_H).round() + self.u(4.0);
        }
        self.x = self.area.x;
    }

    /// Text in the row, across what is left of it at the most.
    pub fn say(&mut self, color: Argb, text: &str) {
        let style = self.ui.style(Face::Narrow11, color, 0.0);
        let left = if self.in_row {
            self.area.right() - self.x
        } else {
            self.area.w
        };
        let wide = self.ui.measure(&style, text) + 1.0;
        let w = if left > self.u(80.0) {
            wide.min(left)
        } else {
            wide
        };
        let r = self.place(w);
        if self.seen(r.h) {
            self.words_in(r, color, text);
        }
    }

    pub fn key_look(&mut self, name: &str, label: &str, look: Look<'_>, tip: &str) -> bool {
        let w = (flat::key_width(&self.ui, None, label) + self.u(8.0)).round();
        let r = self.place(w);
        if !self.seen(r.h) {
            return false;
        }
        let click = flat::menu_key(&mut self.ui, name, r, None, label, look, false, false);
        if !matches!(look, Look::Off(_)) && !tip.is_empty() && self.ui.ctx.over_quiet(&r) {
            self.ui.tip(label, &[tip]);
        }
        click
    }

    pub fn key(&mut self, name: &str, label: &str, tip: &str) -> bool {
        self.key_look(name, label, Look::Plain, tip)
    }

    /// A square key bearing `g`; the first line of `tip` is its name.
    pub fn icon_key(&mut self, name: &str, g: Glyph, tip: &str) -> bool {
        let side = self.u(CONTROL_H).round();
        let r = self.place(side);
        self.seen(r.h) && flat::icon_key(&mut self.ui, name, r, g, Look::Plain, None, tip)
    }

    /// A key that is one of a set, lit while it is the one.
    pub fn choice(&mut self, name: &str, label: &str, on: bool) -> bool {
        self.key_look(name, label, if on { Look::Lit } else { Look::Plain }, "")
    }

    /// A check box in the row; its new value when clicked.
    pub fn check(&mut self, name: &str, label: &str, on: bool, tip: &str) -> Option<bool> {
        let style = self.ui.style(Face::Narrow11, self.t().text, 0.0);
        let w = (self.ui.measure(&style, label) + self.u(26.0)).ceil();
        let r = self.place(w);
        if !self.seen(r.h) {
            return None;
        }
        if !tip.is_empty() && self.ui.ctx.over_quiet(&r) {
            self.ui.tip(label, &[tip]);
        }
        flat::check(&mut self.ui, name, r, label, on, Look::Plain)
    }

    /// A box typed into, `w` wide; whether Enter was pressed.
    pub fn entry(
        &mut self,
        name: &str,
        id: u32,
        w: f32,
        text: &mut String,
        kind: Entry<'_>,
        tip: &str,
    ) -> bool {
        let w = self.u(w).min(self.area.w);
        let r = self.place(w);
        if !self.seen(r.h) {
            return false;
        }
        let entered = flat::entry(&mut self.ui, name, r, text, self.focus, id, kind);
        if !tip.is_empty() && *self.focus != id && self.ui.ctx.over_quiet(&r) {
            self.ui.tip(tip, &[]);
        }
        entered
    }

    /// A list to pick from, `w` wide; the row picked.
    pub fn pick(
        &mut self,
        name: &'static str,
        w: f32,
        rows: &[String],
        chosen: usize,
    ) -> Option<usize> {
        let w = self.u(w).min(self.area.w);
        let r = self.place(w);
        let open = self.o.pages.menu.is_some_and(|(n, _)| n == name);
        let look = if open { Look::Lit } else { Look::Plain };
        let value = rows.get(chosen).map_or("", String::as_str);
        if self.seen(r.h) && flat::dropdown(&mut self.ui, name, r, value, look) {
            self.o.pages.menu = (!open).then_some((name, Rect::default()));
        }
        if self.o.pages.menu.is_some_and(|(n, _)| n == name) {
            self.menu = Some(Menu {
                name,
                anchor: r,
                rows: rows.to_vec(),
                chosen,
            });
        }
        let picked = self.o.pages.picked.filter(|(n, _)| *n == name);
        if picked.is_some() {
            self.o.pages.picked = None;
        }
        picked.map(|(_, i)| i)
    }

    /// `<` Page n of m `>`; the page to show.
    pub fn pager(&mut self, name: &str, page: usize, count: usize, size: usize) -> usize {
        let last = count.div_ceil(size).max(1) - 1;
        let page = page.min(last);
        let first = Look::Off("This is the first page.");
        let end = Look::Off("This is the last page.");
        let back = if page == 0 { first } else { Look::Plain };
        let on = if page == last { end } else { Look::Plain };
        let mut to = page;
        if self.key_look(&format!("{name} back"), "<", back, "") {
            to = page - 1;
        }
        let dim = self.t().dim;
        self.say(dim, &format!("Page {} of {}", page + 1, last + 1));
        if self.key_look(&format!("{name} on"), ">", on, "") {
            to = page + 1;
        }
        to
    }

    // ── Tables ───────────────────────────────────────────────────────

    /// Where each of `columns` stands: a width of 0 takes what the others leave.
    pub fn columns(&self, columns: &[Column]) -> Vec<Rect> {
        let pad = self.u(GAP);
        let open = columns.iter().filter(|c| c.1 == 0.0).count().max(1);
        let fixed: f32 = columns.iter().map(|c| self.u(c.1)).sum();
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few columns.
        let left = ((self.area.w - pad - fixed) / open as f32).max(self.u(60.0));
        let mut x = self.area.x + pad;
        columns
            .iter()
            .map(|c| {
                let w = if c.1 == 0.0 { left } else { self.u(c.1) };
                let r = Rect::new(x, 0.0, (w - pad).max(0.0), self.u(ROW_H).round());
                x += w;
                r
            })
            .collect()
    }

    pub fn table_head(&mut self, columns: &[Column], at: &[Rect]) {
        self.end_row();
        let h = self.u(ROW_H).round();
        if self.seen(h) {
            let heads: Vec<(&str, f32)> = columns
                .iter()
                .zip(at)
                .filter(|(c, _)| !c.0.is_empty())
                .map(|(c, r)| (c.0, r.x))
                .collect();
            let r = Rect::new(self.area.x, self.y, self.area.w, h);
            flat::table_head(&mut self.ui, r, &heads);
        }
        self.y += h;
    }

    /// Begins row `i` of a table: where it is, and whether it was clicked. `None` while it is out
    /// of sight.
    pub fn table_row(&mut self, name: &str, i: usize, selected: bool) -> Option<(f32, bool)> {
        let y = self.keyed_row(i, selected)?;
        Some((y, self.row_click(name, y)))
    }

    /// [`Self::table_row`] for a row with keys in it, which take a click before
    /// [`Self::row_click`] does.
    pub fn keyed_row(&mut self, i: usize, selected: bool) -> Option<f32> {
        self.end_row();
        let h = self.u(ROW_H).round();
        let r = Rect::new(self.area.x, self.y, self.area.w, h);
        let seen = self.seen(h);
        self.y += h;
        if !seen {
            return None;
        }
        let mark = RowMark {
            selected,
            active: false,
        };
        flat::table_row(&mut self.ui, r, i, mark);
        Some(r.y)
    }

    /// Whether the row at `y` was clicked.
    pub fn row_click(&mut self, name: &str, y: f32) -> bool {
        let r = Rect::new(self.area.x, y, self.area.w, self.u(ROW_H).round());
        self.ui.hit(name, r, true).click
    }

    /// `text` in the column `at` of the row at `y`.
    pub fn cell(&mut self, at: &Rect, y: f32, color: Argb, text: &str) {
        if at.w > 0.0 {
            self.words_in(Rect::new(at.x, y, at.w, at.h), color, text);
        }
    }

    /// "done" or a dash.
    pub fn done_cell(&mut self, at: &Rect, y: f32, done: bool) {
        let (color, text) = if done {
            (fixed::ST_TEXT, "done")
        } else {
            (self.t().faint, "-")
        };
        self.cell(at, y, color, text);
    }

    /// What a hover over the row at `y` says.
    pub fn row_tip(&mut self, y: f32, title: &str, lines: &[&str]) {
        let r = Rect::new(self.area.x, y, self.area.w, self.u(ROW_H));
        if self.ui.ctx.over_quiet(&r) {
            self.ui.tip(title, lines);
        }
    }
}
