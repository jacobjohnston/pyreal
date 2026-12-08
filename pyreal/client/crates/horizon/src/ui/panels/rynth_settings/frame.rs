//! The RynthAi Settings window's frame: RynthAi's tab sidebar (its groups and tabs, each with how
//! many of its rows are ported), the header and summary, then the tab's rows in RynthAi's order.

use pyreal_rynthai_panel::theme::Theme;

use super::bind::Bind;
use super::draw::{Ask, Look, Pen, AMBER, SMALL, TEXT};
use super::ports::{self, Status};
use super::{tabs, Kind, Row, Tab, Val};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::panels::WindowId;

/// What the badge on a row with nothing behind it says.
pub(super) const BADGE: &str = "Not ported yet";

/// The sidebar's width, in layout units: RynthAi's.
const SIDE: f32 = 150.0;
/// A row's pieces' widths and heights.
const BADGE_W: f32 = 104.0;
const BADGE_H: f32 = 18.0;
const GAP: f32 = 8.0;
const BOOL_H: f32 = 26.0;
const LINE_H: f32 = 30.0;

/// The words the summary says.
fn summary(tab: &Tab) -> String {
    let (all, of) = ports::totals();
    let (here, total) = ports::counts(tab);
    format!(
        "{all} of {of} settings are ported (this tab {here} of {total}). The rest are drawn as RynthAi draws them, greyed, and say Not ported yet. They show what is still to build."
    )
}

impl Pen<'_, '_, '_, '_> {
    pub(super) fn frame(&mut self, body: Rect) {
        self.escape();
        let covered = self.cover();
        if self.s.tab >= tabs().len() {
            self.s.tab = 0;
        }
        let side_w = self.u(SIDE);
        let side = Rect::new(body.x, body.y, side_w, body.h);
        let main = Rect::new(side.right(), body.y, body.w - side_w, body.h);
        self.sidebar(side);
        let open_at = self.content(main);
        self.uncover(covered);
        self.s.popup_rect = None;
        if let (Some(id), Some(anchor)) = (self.s.picking, open_at) {
            self.list(body, anchor, id);
        } else if self.s.picking.is_some() {
            // Its row scrolled out of sight, went, or the tab changed.
            self.s.picking = None;
        }
        self.pin_menu(body);
    }

    /// The groups' headings and the tabs, each with how many of its rows are ported.
    fn sidebar(&mut self, r: Rect) {
        self.fill(r, self.t.inset | 0xFF00_0000);
        let rim = Rect::new(
            r.right() - self.u(1.0).max(1.0),
            r.y,
            self.u(1.0).max(1.0),
            r.h,
        );
        self.fill(rim, self.t.line);
        let mut y = r.y + self.u(6.0);
        let x = r.x + self.u(4.0);
        let w = r.w - self.u(10.0);
        let h = self.u(28.0);
        for (i, tab) in tabs().iter().enumerate() {
            if let Some(group) = tab.group {
                if i > 0 {
                    y += self.u(8.0);
                }
                // The longest heading is wider than a tab: it takes the sidebar's whole width,
                // and a smaller letter where that is still too little.
                let heading = Rect::new(r.x + self.u(3.0), y, r.w - self.u(6.0), self.u(16.0));
                let mut size = SMALL - 2.5;
                while size > SMALL - 5.0
                    && self.p.measure(&self.style(size, self.t.faint), group) > heading.w
                {
                    size -= 0.5;
                }
                self.text(heading, size, self.t.faint, Align::Left, group);
                y += self.u(18.0);
            }
            let tab_rect = Rect::new(x, y, w, h);
            let (over, click) = self.hit(&format!("tab {}", tab.name), tab_rect, true);
            let sel = i == self.s.tab;
            let ground = if sel {
                Theme::a(self.t.accent, 0.22)
            } else if over {
                Theme::a(self.t.text, 0.08)
            } else {
                self.t.key
            };
            self.fill(tab_rect, ground);
            self.rim(tab_rect, if sel { self.t.accent } else { self.t.line });
            let (ported, total) = ports::counts(tab);
            let count = format!("{ported}/{total}");
            let count_w = self.u(40.0);
            let name = Rect::new(
                tab_rect.x + self.u(6.0),
                tab_rect.y,
                tab_rect.w - count_w - self.u(8.0),
                tab_rect.h,
            );
            let colour = if sel { self.t.accent } else { self.t.dim };
            self.text(name, SMALL + 1.0, colour, Align::Left, tab.name);
            let counted = Rect::new(
                tab_rect.right() - count_w - self.u(4.0),
                tab_rect.y,
                count_w,
                tab_rect.h,
            );
            let c = if ported > 0 {
                self.t.accent
            } else {
                self.t.faint
            };
            self.text(counted, SMALL - 1.0, c, Align::Right, &count);
            if over {
                let says = format!("{ported} of {total} settings on this tab are ported.");
                self.tip(tab.name, &[&says]);
            }
            if click && !sel {
                self.s.tab = i;
                self.s.scroll = 0.0;
                self.s.picking = None;
                self.s.pin_menu = None;
                self.s.typing.clear();
            }
            y += h + self.u(2.0);
        }
    }

    /// The header, summary and rows of the tab shown; where the open list hangs from, if its row
    /// was drawn.
    fn content(&mut self, main: Rect) -> Option<Rect> {
        let pad = self.u(10.0);
        let r = Rect::new(
            main.x + pad,
            main.y + pad,
            main.w - 2.0 * pad,
            main.h - 2.0 * pad,
        );
        let tab = &tabs()[self.s.tab];
        let mut y = r.y;
        // The header.
        let h = self.u(28.0);
        let button_w = self.u(130.0);
        let title = Rect::new(r.x, y, r.w - button_w - self.u(8.0), h);
        let header = format!("Advanced Settings > {}", tab.name);
        self.text(title, TEXT + 1.0, self.t.accent, Align::Left, &header);
        let options = Rect::new(r.right() - button_w, y, button_w, h);
        if self.button("pyreal options", options, "Pyreal Options", Look::Plain) {
            self.asks.push(Ask::Open(WindowId::Options));
        }
        if self.ctx.over_quiet(&options) {
            self.tip(
                "Pyreal Options",
                &["Opens Pyreal's own settings window: graphics, sound, controls and key bindings."],
            );
        }
        y += h + self.u(2.0);
        self.fill(Rect::new(r.x, y, r.w, self.u(1.0).max(1.0)), self.t.line);
        y += self.u(6.0);
        // The summary.
        let style = self.style(SMALL, self.t.dim);
        let words = summary(tab);
        let lines = self.p.wrap(&style, &words, r.w);
        let line_h = self.u(17.0);
        for line in &lines {
            self.text(
                Rect::new(r.x, y, r.w, line_h),
                SMALL,
                self.t.dim,
                Align::Left,
                line,
            );
            y += line_h;
        }
        y += self.u(2.0);
        // Leaving out what has nothing behind it.
        let box_h = self.u(24.0);
        let label = "Hide not-ported rows";
        let label_w = self.p.measure(&self.style(TEXT, self.t.text), label);
        let toggle = Rect::new(r.x, y, self.u(24.0) + label_w, box_h);
        if self.dot(
            "hide not ported",
            Rect::new(r.x, y, self.u(18.0), box_h),
            self.s.hide_missing,
            true,
        ) {
            self.s.hide_missing = !self.s.hide_missing;
        }
        let text = Rect::new(r.x + self.u(20.0), y, label_w + self.u(4.0), box_h);
        self.text(text, TEXT, self.t.text, Align::Left, label);
        let (_, click) = self.hit("hide not ported label", toggle, true);
        if click {
            self.s.hide_missing = !self.s.hide_missing;
        }
        if self.ctx.over_quiet(&toggle) {
            self.tip(
                label,
                &["Leaves out the rows that have nothing behind them in Pyreal yet, so only the settings that work are left."],
            );
        }
        y += box_h + self.u(6.0);
        // The rows, in a scrolling area.
        let area = Rect::new(r.x, y, r.w, (r.bottom() - y).max(self.u(40.0)));
        let mut offset = self.s.scroll;
        kit::scroll(self.p, self.ctx, area, self.s.content, &mut offset);
        self.s.scroll = offset;
        let bar = if self.s.content > area.h {
            self.u(20.0)
        } else {
            0.0
        };
        self.p.list.push_clip(area);
        let occluded = self.ctx.input.occluders.len();
        let big = self.u(2000.0);
        self.ctx.input.occluders.extend([
            Rect::new(area.x, area.y - big, area.w, big),
            Rect::new(area.x, area.bottom(), area.w, big),
        ]);
        let inner = Rect::new(area.x, area.y, area.w - bar, area.h);
        let start = area.y - offset;
        let mut y = start;
        let mut anchor = None;
        let shown = self.visible(tab);
        let mut last_spacer = true;
        for i in shown {
            let row = &tab.rows[i];
            if matches!(row.kind, Kind::Spacer) {
                if last_spacer {
                    continue;
                }
                last_spacer = true;
            } else {
                last_spacer = false;
            }
            if let Some(a) = self.row(row, inner, &mut y) {
                anchor = Some(a);
            }
        }
        self.s.content = y - start + self.u(10.0);
        self.ctx.input.occluders.truncate(occluded);
        self.p.list.pop_clip();
        anchor
    }

    /// The rows of `tab` that are drawn now, by their place: RynthAi decides this every frame
    /// from the rows' values, and here also from Hide not-ported rows.
    fn visible(&self, tab: &Tab) -> Vec<usize> {
        let leave_out = self.s.hide_missing;
        let drawn = |row: &Row| {
            self.data.holds(row.when)
                && !(leave_out && row.is_setting() && ports::port_of(row.id).is_none())
        };
        // A section is drawn while something under it is, when rows are being left out.
        let mut keep = vec![true; tab.rows.len()];
        let mut at = 0;
        while at < tab.rows.len() {
            let mut end = at + 1;
            while end < tab.rows.len() && !matches!(tab.rows[end].kind, Kind::Section) {
                end += 1;
            }
            let any = tab.rows[at..end].iter().any(|r| r.is_setting() && drawn(r));
            for (i, row) in tab.rows[at..end].iter().enumerate() {
                let k = &mut keep[at + i];
                *k = match row.kind {
                    Kind::Section | Kind::Spacer => !leave_out || any,
                    Kind::Note => self.data.holds(row.when) && (!leave_out || any),
                    _ => drawn(row),
                };
            }
            at = end;
        }
        keep.iter()
            .enumerate()
            .filter(|(_, k)| **k)
            .map(|(i, _)| i)
            .collect()
    }

    /// One row at `*y`; where its list hangs from, if its list is the one open.
    fn row(&mut self, row: &Row, r: Rect, y: &mut f32) -> Option<Rect> {
        match row.kind {
            Kind::Section => {
                *y += self.u(4.0);
                let h = self.u(24.0);
                let bar = Rect::new(r.x, *y, r.w, h);
                self.fill(bar, self.t.key);
                let text = Rect::new(bar.x + self.u(6.0), bar.y, bar.w - self.u(12.0), bar.h);
                self.text(text, TEXT, self.t.hi, Align::Left, row.label);
                *y += h + self.u(4.0);
                None
            }
            Kind::Spacer => {
                *y += self.u(8.0);
                None
            }
            Kind::Note => {
                let style = self.style(SMALL, self.t.faint);
                let lines = self.p.wrap(&style, row.label, r.w);
                let line_h = self.u(16.0);
                *y += self.u(2.0);
                for line in &lines {
                    self.text(
                        Rect::new(r.x, *y, r.w, line_h),
                        SMALL,
                        self.t.faint,
                        Align::Left,
                        line,
                    );
                    *y += line_h;
                }
                *y += self.u(4.0);
                None
            }
            Kind::Status => None,
            _ => self.setting(row, r, y),
        }
    }

    /// A setting's row: its controls, and the badge at its right end when Pyreal has no setting
    /// behind it.
    #[allow(clippy::too_many_lines)]
    fn setting(&mut self, row: &Row, r: Rect, y: &mut f32) -> Option<Rect> {
        let st = ports::status(row.id);
        let port = match st {
            Some(Status::Ported(p)) => Some(p),
            _ => None,
        };
        let live = self.data.live.contains_key(row.id);
        let held = self.data.held.get(row.id).cloned();
        let value = self.data.value(row);
        // A button that only opens a Pyreal window needs no character.
        let opens = match port.map(|p| p.bind) {
            Some(Bind::Open(id)) => Some(id),
            _ => None,
        };
        let usable = port.is_some() && (opens.is_some() || (live && held.is_none()));
        let height = match row.kind {
            Kind::Bool { .. } => BOOL_H,
            Kind::Text { .. } => 56.0,
            Kind::Hotkeys => 96.0,
            Kind::Trace => 64.0,
            _ => LINE_H,
        };
        let h = self.u(height);
        let row_rect = Rect::new(r.x, *y, r.w, h);
        let badge_w = self.u(BADGE_W);
        let ctl_right = r.right() - badge_w - self.u(GAP);
        let ctl = |w: f32, this: &Self| {
            Rect::new(ctl_right - this.u(w), row_rect.y, this.u(w), row_rect.h)
        };
        let indent = row.label.len() - row.label.trim_start().len();
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: a few spaces.
        let indent_w = self.u(10.0) * (indent as f32 / 3.0).ceil();
        let label = row.label.trim();
        let label_colour = if usable { self.t.text } else { self.t.faint };
        let mut anchor = None;
        match row.kind {
            Kind::Bool { .. } => {
                let on = matches!(value, Val::Bool(true));
                let style = self.style(TEXT, label_colour);
                let label_w = self.p.measure(&style, label);
                let hit_w = (self.u(22.0) + indent_w + label_w).min(ctl_right - r.x);
                let hit = Rect::new(r.x, row_rect.y, hit_w, row_rect.h);
                let dot = Rect::new(r.x + indent_w, row_rect.y, self.u(16.0), row_rect.h);
                let clicked = self.dot(row.id, dot, on, usable);
                let text = Rect::new(
                    dot.right() + self.u(4.0),
                    row_rect.y,
                    label_w + self.u(6.0),
                    row_rect.h,
                );
                self.text(text, TEXT, label_colour, Align::Left, label);
                let (_, click) = self.hit(&format!("{} label", row.id), hit, usable);
                if usable && (clicked || click) {
                    self.asks.push(Ask::Set(row.id, Val::Bool(!on)));
                }
            }
            Kind::Int { .. } | Kind::Float { .. } => {
                let (lo, hi, st, whole) = match row.kind {
                    Kind::Int { min, max, step, .. } => {
                        (f64::from(min), f64::from(max), f64::from(step), true)
                    }
                    Kind::Float { min, max, step, .. } => {
                        (f64::from(min), f64::from(max), f64::from(step), false)
                    }
                    _ => (0.0, 0.0, 1.0, true),
                };
                let (lo, hi, st) = self
                    .data
                    .ranges
                    .get(row.id)
                    .copied()
                    .or_else(|| {
                        // Pyreal's range is not the Rynth looter's.
                        port.filter(|_| !self.data.notes.contains_key(row.id))
                            .and_then(|p| p.range)
                    })
                    .unwrap_or((lo, hi, st));
                let n = match value {
                    Val::Num(n) => n,
                    _ => 0.0,
                };
                // A value set elsewhere beyond the row's range shows as it is.
                let (lo, hi) = if usable {
                    (lo.min(n), hi.max(n))
                } else {
                    (lo, hi)
                };
                let n = n.clamp(lo, hi);
                let label_rect = Rect::new(
                    r.x + indent_w,
                    row_rect.y,
                    (ctl_right - r.x - indent_w - self.u(if whole { 130.0 } else { 150.0 }))
                        .max(self.u(40.0)),
                    row_rect.h,
                );
                self.text(label_rect, TEXT, label_colour, Align::Left, label);
                let c = ctl(if whole { 126.0 } else { 146.0 }, self);
                let c = Rect::new(c.x, c.y + self.u(2.0), c.w, c.h - self.u(4.0));
                if usable {
                    if let Some(v) = self.number(row.id, c, n, (lo, hi, st), whole) {
                        self.asks.push(Ask::Set(row.id, Val::Num(v)));
                    }
                } else {
                    self.greyed_number(row.id, c, n, whole);
                }
            }
            Kind::Combo { items, .. } => {
                let names: Vec<String> = self
                    .data
                    .items
                    .get(row.id)
                    .cloned()
                    .unwrap_or_else(|| items.iter().map(|s| (*s).to_owned()).collect());
                let pick = match value {
                    Val::Pick(i) => i.min(names.len().saturating_sub(1)),
                    _ => 0,
                };
                let label_rect = Rect::new(
                    r.x + indent_w,
                    row_rect.y,
                    (ctl_right - r.x - indent_w - self.u(200.0)).max(self.u(40.0)),
                    row_rect.h,
                );
                self.text(label_rect, TEXT, label_colour, Align::Left, label);
                let c = ctl(190.0, self);
                let c = Rect::new(c.x, c.y + self.u(2.0), c.w, c.h - self.u(4.0));
                let shown = names.get(pick).cloned().unwrap_or_default();
                if self.choice(row.id, c, &shown, usable) {
                    self.s.picking = if self.s.picking == Some(row.id) {
                        None
                    } else {
                        Some(row.id)
                    };
                }
                if self.s.picking == Some(row.id) {
                    anchor = Some(c);
                }
            }
            Kind::Text { default, hint } => {
                self.text(
                    Rect::new(r.x, row_rect.y, ctl_right - r.x, self.u(22.0)),
                    TEXT,
                    label_colour,
                    Align::Left,
                    label,
                );
                let b = Rect::new(
                    r.x,
                    row_rect.y + self.u(24.0),
                    ctl_right - r.x,
                    self.u(26.0),
                );
                let shown = match &value {
                    Val::Text(t) if !t.is_empty() => t.as_str(),
                    _ => "",
                };
                if usable {
                    if let Some(text) = self.typed(row.id, b, shown, self.t.accent) {
                        self.asks.push(Ask::Set(row.id, Val::Text(text)));
                    }
                    if shown.is_empty() && !self.s.typing.iter().any(|t| t.key == row.id) {
                        let inner = Rect::new(b.x + self.u(6.0), b.y, b.w - self.u(12.0), b.h);
                        self.text(inner, SMALL + 1.0, self.t.faint, Align::Left, hint);
                    }
                } else {
                    let (_, _) = self.hit(row.id, b, false);
                    self.fill(b, self.t.inset | 0xFF00_0000);
                    self.rim(b, self.t.line);
                    let inner = Rect::new(b.x + self.u(6.0), b.y, b.w - self.u(12.0), b.h);
                    let words = if shown.is_empty() && default.is_empty() {
                        hint
                    } else {
                        shown
                    };
                    self.text(inner, SMALL + 1.0, self.t.faint, Align::Left, words);
                }
            }
            Kind::Colour { default } => {
                let label_rect =
                    Rect::new(r.x, row_rect.y, ctl_right - r.x - self.u(170.0), row_rect.h);
                self.text(label_rect, TEXT, label_colour, Align::Left, label);
                let sw = Rect::new(
                    ctl_right - self.u(52.0),
                    row_rect.y + self.u(4.0),
                    self.u(52.0),
                    row_rect.h - self.u(8.0),
                );
                let colour = match value {
                    // LINT-OK: a colour kept as a number.
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    Val::Num(n) if port.is_some() => n as u32 | 0xFF00_0000,
                    _ => default | 0xFF00_0000,
                };
                let hex = crate::rynth_colours::word(colour);
                let b = Rect::new(
                    sw.x - self.u(110.0),
                    row_rect.y + self.u(2.0),
                    self.u(102.0),
                    row_rect.h - self.u(4.0),
                );
                if usable {
                    if let Some(text) = self.typed(row.id, b, &hex, self.t.text) {
                        if let Some(c) = crate::rynth_colours::parse(&text) {
                            self.asks.push(Ask::Set(row.id, Val::Num(f64::from(c))));
                        }
                    }
                } else if port.is_some() {
                    let _ = self.hit(row.id, b, false);
                    let inner = Rect::new(b.x + self.u(6.0), b.y, b.w - self.u(12.0), b.h);
                    self.text(inner, SMALL + 1.0, self.t.faint, Align::Centre, &hex);
                }
                let swatch = if port.is_some() {
                    format!("{} swatch", row.id)
                } else {
                    row.id.to_owned()
                };
                let _ = self.hit(&swatch, sw, false);
                // The colour itself, never recoloured to the scheme.
                let shown = if port.is_some() {
                    colour
                } else {
                    Theme::a(colour, 0.45)
                };
                self.p.fill_as_is(sw, shown);
                self.rim(sw, self.t.line);
            }
            Kind::Button { caption } => {
                let caption = port.and_then(|p| p.caption).unwrap_or(caption);
                let label_rect = Rect::new(
                    r.x + indent_w,
                    row_rect.y,
                    ctl_right - r.x - self.u(200.0),
                    row_rect.h,
                );
                self.text(label_rect, TEXT, label_colour, Align::Left, label);
                let style = self.style(SMALL + 1.0, self.t.text);
                let w = (self.p.measure(&style, caption) + self.u(24.0)).max(self.u(110.0));
                let c = Rect::new(
                    ctl_right - w,
                    row_rect.y + self.u(2.0),
                    w,
                    row_rect.h - self.u(4.0),
                );
                let look = if usable { Look::Plain } else { Look::Greyed };
                if self.button(row.id, c, caption, look) && usable {
                    match opens {
                        Some(id) => self.asks.push(Ask::Open(id)),
                        None => self.asks.push(Ask::Set(row.id, Val::Bool(true))),
                    }
                }
            }
            Kind::Hotkeys => {
                self.text(
                    Rect::new(r.x, row_rect.y, ctl_right - r.x, self.u(22.0)),
                    TEXT,
                    label_colour,
                    Align::Left,
                    label,
                );
                let b = Rect::new(
                    r.x,
                    row_rect.y + self.u(24.0),
                    ctl_right - r.x,
                    self.u(68.0),
                );
                let _ = self.hit(row.id, b, false);
                self.fill(b, self.t.inset | 0xFF00_0000);
                self.rim(b, self.t.line);
                let line_h = self.u(17.0);
                let words = [
                    "RynthAi's list: an action, the keys that run it, Add, Clear and Reset.",
                    "Pyreal's keys are its own list on the Key Bindings page of Pyreal Options.",
                ];
                for (i, w) in words.iter().enumerate() {
                    #[allow(clippy::cast_precision_loss)]
                    // LINT-OK: two lines.
                    let ly = b.y + self.u(4.0) + line_h * i as f32;
                    self.text(
                        Rect::new(b.x + self.u(6.0), ly, b.w - self.u(12.0), line_h),
                        SMALL,
                        self.t.faint,
                        Align::Left,
                        w,
                    );
                }
                let open = Rect::new(
                    b.x + self.u(6.0),
                    b.bottom() - self.u(28.0),
                    self.u(190.0),
                    self.u(24.0),
                );
                if self.button(
                    "open key bindings",
                    open,
                    "Open Pyreal Options",
                    Look::Plain,
                ) {
                    self.asks.push(Ask::Open(WindowId::Options));
                }
            }
            Kind::Server => {
                self.text(
                    Rect::new(r.x, row_rect.y, ctl_right - r.x - self.u(200.0), row_rect.h),
                    TEXT,
                    label_colour,
                    Align::Left,
                    label,
                );
                let c = ctl(190.0, self);
                let c = Rect::new(c.x, c.y + self.u(2.0), c.w, c.h - self.u(4.0));
                self.choice(row.id, c, "(the connect screen picks)", false);
            }
            Kind::Trace => {
                self.text(
                    Rect::new(r.x, row_rect.y, ctl_right - r.x, self.u(22.0)),
                    TEXT,
                    label_colour,
                    Align::Left,
                    label,
                );
                let a = Rect::new(r.x, row_rect.y + self.u(26.0), self.u(80.0), self.u(24.0));
                self.button(&format!("{} all on", row.id), a, "All on", Look::Greyed);
                let b = Rect::new(a.right() + self.u(6.0), a.y, self.u(80.0), a.h);
                self.button(&format!("{} all off", row.id), b, "All off", Look::Greyed);
                let words = Rect::new(
                    b.right() + self.u(10.0),
                    a.y,
                    ctl_right - b.right() - self.u(10.0),
                    a.h,
                );
                self.text(
                    words,
                    SMALL,
                    self.t.faint,
                    Align::Left,
                    "RynthAi's trace categories, three to a row.",
                );
            }
            _ => {}
        }
        // The badge, and what the row says when the pointer rests on it.
        match st {
            Some(Status::Ported(_)) => {
                if let Some(why) = &held {
                    let tag = Rect::new(
                        r.right() - badge_w,
                        row_rect.y + (row_rect.h - self.u(BADGE_H)) / 2.0,
                        badge_w,
                        self.u(BADGE_H),
                    );
                    let says = if live { "Held" } else { "No character" };
                    self.text(tag, SMALL - 2.0, self.t.dim, Align::Right, says);
                    if self.ctx.over_quiet(&row_rect) {
                        let mut lines = vec![why.as_str()];
                        lines.extend(row.tip.lines());
                        self.tip(label, &lines);
                    }
                } else if self.ctx.over_quiet(&row_rect) {
                    let mut lines: Vec<&str> = row.tip.lines().collect();
                    if let Some(p) = port {
                        let note = self.data.notes.get(row.id).copied().unwrap_or(p.note);
                        if !note.is_empty() {
                            lines.push(note);
                        }
                    }
                    self.tip(label, &lines);
                }
                // A setting the dashboard also keeps can be pinned there.
                if let (Some(p), true) = (port, usable) {
                    if p.pin.is_some() && self.ctx.input.right_clicked(&row_rect) {
                        self.s.pin_menu = Some((row.id, self.ctx.input.mouse));
                    }
                }
            }
            _ => {
                let tag = Rect::new(
                    r.right() - badge_w,
                    row_rect.y + (row_rect.h - self.u(BADGE_H)) / 2.0,
                    badge_w,
                    self.u(BADGE_H),
                );
                self.badge(tag);
                if self.ctx.over_quiet(&row_rect) {
                    let missing = match st {
                        Some(Status::Missing(g)) => g.missing,
                        _ => "Pyreal has no setting for this yet.",
                    };
                    let first = format!("{BADGE}. {missing}");
                    let mut lines = vec![first.as_str()];
                    lines.extend(row.tip.lines());
                    self.tip(label, &lines);
                }
            }
        }
        *y += h;
        anchor
    }

    /// The list of the combo row `id` open under `anchor`, each item with its place; an item
    /// Pyreal can't do is greyed and says why.
    fn list(&mut self, body: Rect, anchor: Rect, id: &'static str) {
        let Some(row) = tabs()
            .iter()
            .flat_map(|t| t.rows.iter())
            .find(|r| r.id == id)
        else {
            self.s.picking = None;
            return;
        };
        let Kind::Combo { items, .. } = row.kind else {
            self.s.picking = None;
            return;
        };
        let names: Vec<String> = self
            .data
            .items
            .get(id)
            .cloned()
            .unwrap_or_else(|| items.iter().map(|s| (*s).to_owned()).collect());
        let port = ports::port_of(id);
        let current = match self.data.value(row) {
            Val::Pick(i) => i,
            _ => 0,
        };
        let line = self.u(26.0);
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: a list of a few dozen.
        let h = (line * names.len() as f32 + self.u(8.0)).min(body.h - self.u(20.0));
        let w = anchor.w.max(self.u(200.0));
        let x = (anchor.right() - w).max(body.x);
        let under = anchor.bottom() + self.u(2.0);
        let y = if under + h <= body.bottom() {
            under
        } else {
            (anchor.y - h - self.u(2.0)).max(body.y)
        };
        let r = Rect::new(x, y, w, h);
        self.s.popup_rect = Some(r);
        self.ctx.over_quiet(&r);
        self.fill(r, self.t.bg | 0xFF00_0000);
        self.rim(r, self.t.accent);
        for (n, name) in names.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            // LINT-OK: a list of a few dozen.
            let ir = Rect::new(
                r.x + self.u(4.0),
                r.y + self.u(4.0) + line * n as f32,
                w - self.u(8.0),
                line,
            );
            if ir.bottom() > r.bottom() {
                break;
            }
            let why = port.and_then(|p| {
                p.greyed_items
                    .iter()
                    .find(|(i, _)| *i == n)
                    .map(|(_, w)| *w)
            });
            let (over, click) = self.hit(&format!("{id} item {n}"), ir, why.is_none());
            if over && why.is_none() {
                self.fill(ir, 0x30FF_FFFF);
            }
            let colour = match (why, n == current) {
                (Some(_), _) => self.t.faint,
                (None, true) => self.t.accent,
                (None, false) => self.t.text,
            };
            let inner = Rect::new(ir.x + self.u(8.0), ir.y, ir.w - self.u(12.0), ir.h);
            self.text(inner, SMALL + 1.0, colour, Align::Left, name);
            if let (Some(why), true) = (why, over) {
                let says = format!("{BADGE}. {why}");
                self.tip(name, &[&says]);
            }
            if click {
                self.asks.push(Ask::Set(row.id, Val::Pick(n)));
                self.s.picking = None;
            }
        }
    }

    /// The menu a right-click on a setting the dashboard keeps opens: pin it to My settings, or
    /// take it out.
    fn pin_menu(&mut self, body: Rect) {
        let Some((id, (mx, my))) = self.s.pin_menu else {
            return;
        };
        let Some(pin) = ports::port_of(id).and_then(|p| p.pin) else {
            self.s.pin_menu = None;
            return;
        };
        let pinned = self.data.pinned.contains(&pin);
        let label = if pinned {
            "Remove from My settings"
        } else {
            "Pin to My settings"
        };
        let w = self.u(220.0);
        let h = self.u(34.0);
        let x = mx.min(body.right() - w).max(body.x);
        let y = my.min(body.bottom() - h).max(body.y);
        let r = Rect::new(x, y, w, h);
        self.s.popup_rect = Some(r);
        self.ctx.over_quiet(&r);
        self.fill(r, self.t.bg | 0xFF00_0000);
        self.rim(r, self.t.accent);
        let item = Rect::new(
            r.x + self.u(4.0),
            r.y + self.u(4.0),
            r.w - self.u(8.0),
            r.h - self.u(8.0),
        );
        let (over, click) = self.hit("pin menu", item, true);
        if over {
            self.fill(item, 0x30FF_FFFF);
            let says = if pinned {
                "Takes it out of the My settings drawer on the dashboard; the setting itself doesn't change."
            } else {
                "Adds it to the My settings drawer on the dashboard, for quick changes."
            };
            self.tip(label, &[says]);
        }
        let inner = Rect::new(item.x + self.u(6.0), item.y, item.w - self.u(12.0), item.h);
        self.text(
            inner,
            SMALL + 1.0,
            if pinned { AMBER } else { self.t.text },
            Align::Left,
            label,
        );
        if click {
            self.asks.push(Ask::Pin(pin));
            self.s.pin_menu = None;
            self.s.popup_rect = None;
        }
    }
}
