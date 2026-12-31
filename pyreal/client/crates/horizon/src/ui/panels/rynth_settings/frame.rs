//! The RynthSuite Settings window's frame: RynthAi's tab sidebar (its groups and tabs, each with
//! how many of its rows are ported where some are not), the header and summary band, then the
//! tab's rows in RynthAi's order, all in RynthSuite's flat look. Where what isn't ported is not
//! shown ([`super::Data::unported`]), the counts, the band and the unported rows and choices are
//! left out.

use pyreal_rynthai_panel::flat::{self, Entry, Look, RowMark};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::ui::Face;
use pyreal_ui_kit::widgets::paragraphs;

use super::bind::Bind;
use super::draw::{Ask, Pen, NUMBER_W, OFF};
use super::ports::{self, Status};
use super::{tabs, Kind, Row, Tab, Val};
use crate::draw::Rect;
use crate::ui::panels::WindowId;
use pyreal_plugin_api::{LogCat, TraceLevel, TraceLevels};

/// What the badge on a row with nothing behind it says.
pub(super) const BADGE: &str = "Not ported yet";

/// Sizes in RynthAi pixels: the sidebar's width and a tab's height.
const SIDE: f32 = 168.0;
const TAB_H: f32 = 22.0;
/// A row's pieces' widths and heights.
const BADGE_W: f32 = 96.0;
const BADGE_H: f32 = 16.0;
const GAP: f32 = 8.0;
const CHECK_H: f32 = 24.0;
/// A text row's box: room for an address or a list of names.
const LONG: Entry<'static> = Entry {
    max: 256,
    ..Entry::words()
};
/// A grid of switches goes three to a row.
const GRID_COLUMNS: usize = 3;
const LINE_H: f32 = 26.0;
const LIST_W: f32 = 180.0;
const ITEM_H: f32 = 22.0;

/// What was pressed in a grid of switches: All on, All off or one of them.
enum Grid {
    All,
    None,
    One(usize, bool),
}

/// How tall a row with a grid of `n` switches is, in RynthAi pixels.
fn grid_height(n: usize) -> f32 {
    let lines = n.div_ceil(GRID_COLUMNS);
    26.0 + flat::CONTROL_H + 4.0 + f32::from(u8::try_from(lines).unwrap_or(6)) * CHECK_H
}

/// The words the summary band's tooltip says.
fn summary(tab: &Tab) -> String {
    let (all, of) = ports::totals();
    let (here, total) = ports::counts(tab);
    format!(
        "{all} of {of} settings are ported (this tab {here} of {total}). The rest are drawn as RynthAi draws them, grayed, and say Not ported yet. They show what is still to build."
    )
}

/// What the computer glyph by the RynthCore group says.
const PC_TIP: &str = "These settings apply to all characters on this PC";
/// What the person glyph by the RynthAi group says.
const CHARACTER_TIP: &str = "These settings are kept for each character";
const PROFILE_TIP: &str = "Settings are per character\nTo reuse them on another character on this server, save a profile under Loaded files in RynthAi.";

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
        self.ui.flush_text();
    }

    /// A group's heading: its name in small capitals, and at its right end a glyph for where its
    /// settings are kept, which says so on hover.
    fn group(&mut self, x: f32, y: f32, w: f32, group: &str) {
        use pyreal_rynthai_panel::glyphs::Glyph;
        let h = self.u(16.0);
        let (name, rest) = group.split_once(" \u{b7} ").unwrap_or((group, ""));
        let t = self.ui.t;
        flat::label(&mut self.ui, x, y, h, name, t.dim);
        self.s.texts.push(group.to_owned());
        let kept = match rest {
            "this PC" => Some((Glyph::Desktop, "kept on this PC", PC_TIP)),
            "this character" => Some((Glyph::User, "kept for this character", CHARACTER_TIP)),
            "saved in the profile" => Some((Glyph::User, "kept for each character", PROFILE_TIP)),
            _ => None,
        };
        if let Some((glyph, name, tip)) = kept {
            let r = Rect::new(x + w - h, y, h, h);
            flat::icon(&mut self.ui, glyph, r, 12.0, t.dim);
            let hit = self.ui.hit(name, r, true);
            if hit.over {
                self.ui.tip_text(tip);
            }
        }
    }

    /// The groups' headings and the tabs, each with how many of its rows are ported.
    fn sidebar(&mut self, r: Rect) {
        let t = self.ui.t;
        self.ui
            .fill(Rect::new(r.right() - 1.0, r.y, 1.0, r.h), t.line);
        let (tall, shown) = self.tabs_height();
        let mut offset = self.s.tab_scroll;
        if std::mem::take(&mut self.s.show_selected) {
            let room = self.u(TAB_H + 19.0);
            offset = offset.max(shown + room - r.h).min((shown - room).max(0.0));
        }
        let area = Rect::new(r.x, r.y, r.w - self.u(2.0), r.h);
        let bar = flat::scroll(&mut self.ui, "tabs scroll", area, tall, &mut offset);
        self.s.tab_scroll = offset;
        self.ui.flush_text();
        self.ui.p.list.push_clip(area);
        let occluded = self.ui.ctx.input.occluders.len();
        let big = self.u(2000.0);
        self.ui.ctx.input.occluders.extend([
            Rect::new(area.x, area.y - big, area.w, big),
            Rect::new(area.x, area.bottom(), area.w, big),
        ]);
        let mut y = r.y - offset;
        let x = r.x;
        let w = r.w - self.u(10.0).max(bar + self.u(4.0));
        let h = self.u(TAB_H);
        for (i, tab) in tabs().iter().enumerate() {
            if let Some(group) = tab.group {
                if i > 0 {
                    y += self.u(10.0);
                }
                self.group(x, y, w, group);
                y += self.u(19.0);
            }
            let tab_rect = Rect::new(x, y, w, h);
            let hit = self.ui.hit(&format!("tab {}", tab.name), tab_rect, true);
            let sel = i == self.s.tab;
            if sel {
                let mark = RowMark {
                    selected: true,
                    active: false,
                };
                flat::table_row(&mut self.ui, tab_rect, 0, mark);
            } else if hit.over {
                flat::fill(&mut self.ui, tab_rect, 3.0, t.key);
            }
            // A tab with every row ported has no count.
            let (ported, total) = ports::counts(tab);
            let counted = self.data.unported && ported < total;
            let mut cx = tab_rect.right() - self.u(2.0);
            if counted {
                let count = format!("{ported}/{total}");
                let cs = self.ui.style(
                    Face::Dash9,
                    if sel {
                        t.accent
                    } else if ported > 0 {
                        t.dim
                    } else {
                        t.faint
                    },
                    0.0,
                );
                let cw = self.ui.measure(&cs, &count);
                cx = tab_rect.right() - self.u(6.0) - cw;
                self.ui.text(cs, cx, tab_rect.y, tab_rect.h, &count);
            }
            let name = Rect::new(
                tab_rect.x + self.u(9.0),
                tab_rect.y,
                cx - tab_rect.x - self.u(13.0),
                tab_rect.h,
            );
            let colour = if sel { t.accent } else { t.text };
            self.words(name, Face::Narrow11, colour, tab.name);
            if hit.over && counted {
                let says = format!("{ported} of {total} settings on this tab are ported.");
                self.ui.tip(tab.name, &[&says]);
            }
            if hit.click && !sel {
                self.s.tab = i;
                self.s.scroll = 0.0;
                self.s.picking = None;
                self.s.pin_menu = None;
                self.s.typing.clear();
            }
            y += h + self.u(1.0);
        }
        self.ui.flush_text();
        self.ui.ctx.input.occluders.truncate(occluded);
        self.ui.p.list.pop_clip();
    }

    /// How tall the sidebar's groups and tabs are together, and how far down the tab shown is.
    fn tabs_height(&self) -> (f32, f32) {
        let (mut y, mut shown) = (0.0, 0.0);
        for (i, tab) in tabs().iter().enumerate() {
            if tab.group.is_some() {
                y += self.u(if i > 0 { 29.0 } else { 19.0 });
            }
            if i == self.s.tab {
                shown = y;
            }
            y += self.u(TAB_H + 1.0);
        }
        (y, shown)
    }

    /// All On and All Off under the row `id`'s name, and its switches (their names, their words
    /// and whether they are on) three to a row down from `top`; what was pressed.
    fn check_grid(
        &mut self,
        id: &str,
        (x, right, top): (f32, f32, f32),
        switches: &[(&str, String, bool)],
        look: Look<'_>,
    ) -> Option<Grid> {
        let mut pressed = None;
        let ch = self.u(flat::CONTROL_H);
        let a = Rect::new(x, top, self.u(76.0), ch);
        if flat::key(&mut self.ui, &format!("{id} all on"), a, "All on", look) {
            pressed = Some(Grid::All);
        }
        let b = Rect::new(a.right() + self.u(4.0), a.y, self.u(76.0), ch);
        if flat::key(&mut self.ui, &format!("{id} all off"), b, "All off", look) {
            pressed = Some(Grid::None);
        }
        let top = a.bottom() + self.u(4.0);
        let column = (right - x) / 3.0;
        for (i, (name, text, on)) in switches.iter().enumerate() {
            let (col, line) = (i % GRID_COLUMNS, i / GRID_COLUMNS);
            let at = Rect::new(
                x + column * f32::from(u8::try_from(col).unwrap_or(0)),
                top + self.u(CHECK_H) * f32::from(u8::try_from(line).unwrap_or(0)),
                column,
                self.u(CHECK_H),
            );
            if let Some(v) = flat::check(&mut self.ui, &format!("{id} {name}"), at, text, *on, look)
            {
                pressed = Some(Grid::One(i, v));
            }
        }
        pressed
    }

    /// The header, summary band and rows of the tab shown; where the open list hangs from, if its
    /// row was drawn.
    fn content(&mut self, main: Rect) -> Option<Rect> {
        let pad = self.u(10.0);
        let r = Rect::new(main.x + pad, main.y, main.w - pad, main.h);
        let tab = &tabs()[self.s.tab];
        let t = self.ui.t;
        let mut y = r.y;
        // The header: where this is, and Pyreal's own options a key away.
        let h = self.u(flat::CONTROL_H);
        let tw = flat::label(&mut self.ui, r.x, y, h, "Advanced Settings", t.dim);
        let arrow = Rect::new(r.x + tw + self.u(4.0), y, self.u(12.0), h);
        flat::icon(&mut self.ui, Glyph::ArrowRight, arrow, 9.0, t.faint);
        let style = self.ui.style(Face::NarrowBold13, t.accent, 0.16);
        self.ui.text(
            style,
            arrow.right() + self.u(4.0),
            y,
            h,
            &tab.name.to_uppercase(),
        );
        self.s
            .texts
            .push(format!("Advanced Settings > {}", tab.name));
        let key_w = self.u(116.0);
        let options = Rect::new(r.right() - key_w, y, key_w, h);
        if flat::key_tip(
            &mut self.ui,
            "pyreal options",
            options,
            "Pyreal Options",
            Look::Plain,
            "Pyreal Options\nAdjust graphics, sound, camera and key bindings.",
        ) {
            self.asks.push(Ask::Open(WindowId::Options));
        }
        y += h + self.u(6.0);
        if self.data.unported {
            y = self.summary_band(tab, r, y);
        }
        self.ui.flush_text();
        self.rows(tab, r, y)
    }

    /// The summary band at `y`: how much is ported, and leaving out what has nothing behind it.
    /// Where the rows start under it.
    fn summary_band(&mut self, tab: &Tab, r: Rect, y: f32) -> f32 {
        let t = self.ui.t;
        let band = Rect::new(r.x, y, r.w, self.u(26.0));
        flat::readout(&mut self.ui, band);
        self.ui.note("summary", band);
        let (all, of) = ports::totals();
        let (here, total) = ports::counts(tab);
        let mut x = band.x + self.u(10.0);
        for (word, figures) in [
            ("Ported", format!("{all} / {of}")),
            ("This tab", format!("{here} / {total}")),
        ] {
            x += flat::label(&mut self.ui, x, band.y, band.h, word, t.dim) + self.u(7.0);
            let fs = self.ui.style(Face::Dash10, t.accent, 0.04);
            x += self.ui.text(fs, x, band.y, band.h, &figures) + self.u(18.0);
        }
        let label = "Hide not-ported rows";
        let ls = self.ui.style(Face::Narrow11, t.text, 0.0);
        let check_w = self.u(24.0) + self.ui.measure(&ls, label);
        let toggle = Rect::new(
            band.right() - self.u(10.0) - check_w,
            band.y,
            check_w,
            band.h,
        );
        if let Some(on) = flat::check(
            &mut self.ui,
            "hide not ported",
            toggle,
            label,
            self.s.hide_missing,
            Look::Plain,
        ) {
            self.s.hide_missing = on;
        }
        if self.ui.ctx.over_quiet(&toggle) {
            self.ui
                .tip(label, &["Show only settings supported by Pyreal."]);
        }
        if self.ui.ctx.over_quiet(&band) {
            let words = summary(tab);
            self.ui.tip("Settings ported", &[&words]);
        }
        y + band.h + self.u(4.0)
    }

    /// The rows of the tab shown in a scrolling area under `y`; where the open list hangs from,
    /// if its row was drawn.
    fn rows(&mut self, tab: &'static Tab, r: Rect, y: f32) -> Option<Rect> {
        // The rows, in a scrolling area.
        let area = Rect::new(r.x, y, r.w, (r.bottom() - y).max(self.u(40.0)));
        let mut offset = self.s.scroll;
        let bar = flat::scroll(
            &mut self.ui,
            "rows scroll",
            area,
            self.s.content,
            &mut offset,
        );
        self.s.scroll = offset;
        self.ui.p.list.push_clip(area);
        let occluded = self.ui.ctx.input.occluders.len();
        let big = self.u(2000.0);
        self.ui.ctx.input.occluders.extend([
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
        self.ui.flush_text();
        self.ui.ctx.input.occluders.truncate(occluded);
        self.ui.p.list.pop_clip();
        anchor
    }

    /// The rows of `tab` that are drawn now, by their place: RynthAi decides this every frame
    /// from the rows' values, and here also from Hide not-ported rows, which is always on where
    /// what isn't ported is not shown.
    fn visible(&self, tab: &Tab) -> Vec<usize> {
        let leave_out = self.s.hide_missing || !self.data.unported;
        let drawn = |row: &Row| {
            self.data.holds(row.when)
                && ports::dropped(row.id).is_none()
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
            let under = &tab.rows[at..end];
            // One with only words under it, such as About's, leaves nothing out.
            let any = under.iter().any(|r| r.is_setting() && drawn(r))
                || !under.iter().any(Row::is_setting);
            // A heading over rows that are all left out by their conditions (RynthILT's Vaulted
            // Dungeons, which Pyreal has not) is left out with them.
            let held = tab.rows[at..end].iter().any(|r| {
                !matches!(r.kind, Kind::Section | Kind::Spacer)
                    && self.data.holds(r.when)
                    && ports::dropped(r.id).is_none()
            });
            for (i, row) in tab.rows[at..end].iter().enumerate() {
                let k = &mut keep[at + i];
                *k = match row.kind {
                    Kind::Section | Kind::Spacer => held && (!leave_out || any),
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
                *y += self.u(8.0);
                self.s.texts.push(row.label.to_owned());
                *y = flat::section(&mut self.ui, r.x, *y, r.w, row.label) + self.u(2.0);
                None
            }
            Kind::Spacer => {
                *y += self.u(6.0);
                None
            }
            Kind::Note => {
                let t = self.ui.t;
                let style = self.ui.style(Face::Narrow10, t.faint, 0.0);
                let lines: Vec<String> = paragraphs(row.label)
                    .iter()
                    .flat_map(|para| self.ui.p.wrap(&style, para, r.w))
                    .collect();
                let line_h = self.u(14.0);
                *y += self.u(2.0);
                for line in &lines {
                    self.ui.text(style, r.x, *y, line_h, line);
                    *y += line_h;
                }
                *y += self.u(4.0);
                None
            }
            Kind::Status => None,
            Kind::Says => {
                let style = self.ui.style(Face::Narrow11, self.ui.t.dim, 0.0);
                let says = self.data.says.get(row.id).cloned().unwrap_or_default();
                let line_h = self.u(16.0);
                *y += self.u(2.0);
                for para in says.lines().filter(|l| !l.trim().is_empty()) {
                    self.s.texts.push(para.to_owned());
                    for line in self.ui.p.wrap(&style, para, r.w) {
                        self.ui.text(style, r.x, *y, line_h, &line);
                        *y += line_h;
                    }
                }
                *y += self.u(4.0);
                None
            }
            // The hotkeys editor draws as tall as its list and editor are.
            Kind::Hotkeys if ports::port_of(row.id).is_some() => {
                self.hotkeys(row.id, r, y);
                None
            }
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
        let look = if usable { Look::Plain } else { OFF };
        let height = match row.kind {
            Kind::Bool { .. } => CHECK_H,
            Kind::Text { .. } | Kind::Secret { .. } => 48.0,
            Kind::Trace => grid_height(LogCat::ALL.len()),
            Kind::Checks { items, .. } => grid_height(items.len()),
            _ => LINE_H,
        };
        let h = self.u(height);
        let row_rect = Rect::new(r.x, *y, r.w, h);
        let badge_w = self.badge_w(BADGE_W);
        let ctl_right = r.right() - badge_w - self.u(GAP);
        let ch = self.u(flat::CONTROL_H);
        // A control `w` wide at the row's right, centred down a line `line` tall from the top.
        let ctl = |w: f32, line: f32, this: &Self| {
            Rect::new(
                ctl_right - this.u(w),
                (row_rect.y + (line - ch) / 2.0).round(),
                this.u(w),
                ch,
            )
        };
        let indent = row.label.len() - row.label.trim_start().len();
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: a few spaces.
        let indent_w = self.u(12.0) * (indent as f32 / 3.0).ceil();
        let label = row.label.trim();
        let t = self.ui.t;
        let label_colour = if usable { t.text } else { t.faint };
        let top_line = self.u(20.0);
        let mut anchor = None;
        match row.kind {
            Kind::Bool { .. } => {
                let on = matches!(value, Val::Bool(true));
                let style = self.ui.style(Face::Narrow11, label_colour, 0.0);
                let w =
                    (self.u(28.0) + self.ui.measure(&style, label)).min(ctl_right - r.x - indent_w);
                let at = Rect::new(r.x + indent_w, row_rect.y, w, row_rect.h);
                if let Some(v) = flat::check(&mut self.ui, row.id, at, label, on, look) {
                    if usable {
                        self.asks.push(Ask::Set(row.id, Val::Bool(v)));
                    }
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
                let (lo, hi, st) = port.and_then(|p| p.range).unwrap_or((lo, hi, st));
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
                let c = ctl(NUMBER_W, h, self);
                let label_rect = Rect::new(
                    r.x + indent_w,
                    row_rect.y,
                    (c.x - r.x - indent_w - self.u(GAP)).max(self.u(40.0)),
                    row_rect.h,
                );
                let (label, unit) = split_unit(label);
                self.words(label_rect, Face::Narrow11, label_colour, label);
                let range = (lo, hi, st);
                if let Some(v) = self.number(row.id, label, unit, c, n, range, whole, usable) {
                    self.asks.push(Ask::Set(row.id, Val::Num(v)));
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
                let c = ctl(LIST_W, h, self);
                let label_rect = Rect::new(
                    r.x + indent_w,
                    row_rect.y,
                    (c.x - r.x - indent_w - self.u(GAP)).max(self.u(40.0)),
                    row_rect.h,
                );
                self.words(label_rect, Face::Narrow11, label_colour, label);
                let shown = names.get(pick).cloned().unwrap_or_default();
                let open = self.s.picking == Some(row.id);
                let shown_look = if open && usable { Look::Lit } else { look };
                if flat::dropdown(&mut self.ui, row.id, c, &shown, shown_look) {
                    self.s.pick_scroll = None;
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
            Kind::Secret { hint } => {
                let line = Rect::new(r.x, row_rect.y, ctl_right - r.x, top_line);
                self.words(line, Face::Narrow11, label_colour, label);
                let b = Rect::new(r.x, row_rect.y + top_line, ctl_right - r.x, ch);
                let kind = Entry {
                    secret: true,
                    ..LONG
                };
                if let Some(text) = self.typed(row.id, b, "", kind).filter(|_| usable) {
                    self.asks.push(Ask::Set(row.id, Val::Text(text)));
                }
                if !self.s.typing.iter().any(|t| t.key == row.id) {
                    let inner = Rect::new(b.x + self.u(6.0), b.y, b.w - self.u(12.0), b.h);
                    self.words(inner, Face::Narrow11, t.faint, hint);
                }
            }
            Kind::Text { default, hint } => {
                let line = Rect::new(r.x, row_rect.y, ctl_right - r.x, top_line);
                self.words(line, Face::Narrow11, label_colour, label);
                let b = Rect::new(r.x, row_rect.y + top_line, ctl_right - r.x, ch);
                let shown = match &value {
                    Val::Text(t) if !t.is_empty() => t.as_str(),
                    _ => "",
                };
                let inner = Rect::new(b.x + self.u(6.0), b.y, b.w - self.u(12.0), b.h);
                if usable {
                    if let Some(text) = self.typed(row.id, b, shown, LONG) {
                        self.asks.push(Ask::Set(row.id, Val::Text(text)));
                    }
                    if shown.is_empty() && !self.s.typing.iter().any(|t| t.key == row.id) {
                        self.words(inner, Face::Narrow11, t.faint, hint);
                    }
                } else {
                    let _ = self.ui.hit(row.id, b, false);
                    let words = if shown.is_empty() && default.is_empty() {
                        hint
                    } else {
                        shown
                    };
                    flat::field(&mut self.ui, b, words, false, false, false, false);
                }
            }
            Kind::Colour { default } => {
                let sw = ctl(44.0, h, self);
                let sw = Rect::new(sw.x, sw.y + self.u(3.0), sw.w, sw.h - self.u(6.0));
                let colour = match value {
                    // LINT-OK: a colour kept as a number.
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    Val::Num(n) if port.is_some() => n as u32 | 0xFF00_0000,
                    _ => default | 0xFF00_0000,
                };
                let hex = crate::rynth_colours::word(colour);
                let b = Rect::new(sw.x - self.u(96.0), sw.y - self.u(3.0), self.u(90.0), ch);
                let label_rect = Rect::new(
                    r.x,
                    row_rect.y,
                    (b.x - r.x - self.u(GAP)).max(self.u(40.0)),
                    row_rect.h,
                );
                self.words(label_rect, Face::Narrow11, label_colour, label);
                if usable {
                    if let Some(text) = self.typed(row.id, b, &hex, Entry::figures()) {
                        if let Some(c) = crate::rynth_colours::parse(&text) {
                            self.asks.push(Ask::Set(row.id, Val::Num(f64::from(c))));
                        }
                    }
                } else if port.is_some() {
                    let _ = self.ui.hit(row.id, b, false);
                    flat::field(&mut self.ui, b, &hex, true, true, false, false);
                }
                // The colour itself, faint while nothing is behind it.
                let (name, look) = if port.is_some() {
                    (format!("{} swatch", row.id), Look::Plain)
                } else {
                    (row.id.to_owned(), OFF)
                };
                let _ = flat::swatch(&mut self.ui, &name, sw, colour, look);
            }
            Kind::Button { caption } => {
                let caption = port.and_then(|p| p.caption).unwrap_or(caption);
                let style = self.ui.style(Face::NarrowBold11, t.text, 0.16);
                let w = (self.ui.measure(&style, &caption.to_uppercase()) + self.u(24.0))
                    .max(self.u(96.0));
                let c = Rect::new(ctl_right - w, (row_rect.y + (h - ch) / 2.0).round(), w, ch);
                let label_rect = Rect::new(
                    r.x + indent_w,
                    row_rect.y,
                    (c.x - r.x - indent_w - self.u(GAP)).max(self.u(40.0)),
                    row_rect.h,
                );
                self.words(label_rect, Face::Narrow11, label_colour, label);
                if flat::key(&mut self.ui, row.id, c, caption, look) && usable {
                    match opens {
                        Some(id) => self.asks.push(Ask::Open(id)),
                        None => self.asks.push(Ask::Set(row.id, Val::Bool(true))),
                    }
                }
            }
            Kind::Trace => {
                let line = Rect::new(r.x, row_rect.y, ctl_right - r.x, top_line);
                self.words(line, Face::Narrow11, label_colour, label);
                let levels = match &value {
                    Val::Text(words) => TraceLevels::parse(words),
                    _ => TraceLevels::default(),
                };
                let switches: Vec<_> = LogCat::ALL
                    .into_iter()
                    .map(|c| {
                        let text = if levels.get(c) == TraceLevel::Info {
                            format!("{} +log", c.name())
                        } else {
                            c.name().to_owned()
                        };
                        (c.name(), text, levels.traced(c))
                    })
                    .collect();
                let place = (r.x, ctl_right, row_rect.y + top_line + self.u(2.0));
                let pressed = self.check_grid(row.id, place, &switches, look);
                if let Some(pressed) = pressed.filter(|_| usable) {
                    let mut now = levels;
                    match pressed {
                        Grid::All => {
                            for c in LogCat::ALL.into_iter().filter(|c| !levels.traced(*c)) {
                                now.set(c, TraceLevel::Trace);
                            }
                        }
                        Grid::None => now = TraceLevels::default(),
                        Grid::One(i, true) => now.set(LogCat::ALL[i], TraceLevel::Trace),
                        Grid::One(i, false) => now.set(LogCat::ALL[i], TraceLevel::Off),
                    }
                    self.asks.push(Ask::Set(row.id, Val::Text(now.to_words())));
                }
            }
            Kind::Checks { items, .. } => {
                let line = Rect::new(r.x, row_rect.y, ctl_right - r.x, top_line);
                self.words(line, Face::Narrow11, label_colour, label);
                let words = match &value {
                    Val::Text(words) => words.as_str(),
                    _ => "",
                };
                let mut switches: Vec<_> = items
                    .iter()
                    .map(|name| {
                        (
                            *name,
                            (*name).to_owned(),
                            words.split(',').any(|w| w == *name),
                        )
                    })
                    .collect();
                let place = (r.x, ctl_right, row_rect.y + top_line + self.u(2.0));
                let pressed = self.check_grid(row.id, place, &switches, look);
                if let Some(pressed) = pressed.filter(|_| usable) {
                    match pressed {
                        Grid::All => switches.iter_mut().for_each(|s| s.2 = true),
                        Grid::None => switches.iter_mut().for_each(|s| s.2 = false),
                        Grid::One(i, on) => switches[i].2 = on,
                    }
                    let on: Vec<&str> = switches.iter().filter(|s| s.2).map(|s| s.0).collect();
                    self.asks.push(Ask::Set(row.id, Val::Text(on.join(","))));
                }
            }
            _ => {}
        }
        // The badge, and what the row says when the pointer rests on it.
        let tag = Rect::new(
            r.right() - badge_w,
            (row_rect.y + (row_rect.h.min(self.u(LINE_H)) - self.u(BADGE_H)) / 2.0).round(),
            badge_w,
            self.u(BADGE_H),
        );
        match st {
            Some(Status::Ported(_)) => {
                if let Some(why) = &held {
                    let says = if live { "Held" } else { "No character" };
                    let style = self.ui.style(Face::Narrow9, t.dim, 0.12);
                    let shown = says.to_uppercase();
                    let w = self.ui.measure(&style, &shown);
                    self.ui
                        .text(style, tag.right() - w - self.u(2.0), tag.y, tag.h, &shown);
                    self.s.texts.push(says.to_owned());
                    if self.ui.ctx.over_quiet(&row_rect) {
                        let mut lines = vec![why.as_str(), row.tip];
                        lines.retain(|l| !l.is_empty());
                        self.ui.tip(label, &lines);
                    }
                } else if self.ui.ctx.over_quiet(&row_rect) {
                    let mut lines = vec![row.tip];
                    lines.retain(|l| !l.is_empty());
                    if let Some(p) = port {
                        if !p.note.is_empty() {
                            lines.push(p.note);
                        }
                    }
                    self.ui.tip(label, &lines);
                }
                // A setting the dashboard also keeps can be pinned there.
                if let (Some(p), true) = (port, usable) {
                    if p.pin.is_some() && self.ui.ctx.input.right_clicked(&row_rect) {
                        self.s.pin_menu = Some((row.id, self.ui.ctx.input.mouse));
                    }
                }
            }
            _ => {
                self.badge(tag);
                if self.ui.ctx.over_quiet(&row_rect) {
                    let missing = match st {
                        Some(Status::Missing(g)) => g.missing,
                        _ => "Pyreal does not support this setting yet.",
                    };
                    let first = format!("{BADGE}. {missing}");
                    let mut lines = vec![first.as_str(), row.tip];
                    lines.retain(|l| !l.is_empty());
                    self.ui.tip(label, &lines);
                }
            }
        }
        *y += h;
        anchor
    }

    /// The list of the combo row `id` open under `anchor`, each item with its place.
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
        let current = match self.data.value(row) {
            Val::Pick(i) => i,
            _ => 0,
        };
        let line = self.u(ITEM_H);
        let pad = self.u(4.0);
        let room = body.h - self.u(20.0) - 2.0 * pad;
        let fits = usize::try_from(pyreal_primitives::num::to_i32((room / line).floor()))
            .unwrap_or(0)
            .clamp(1, names.len().max(1));
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: a list of a few dozen.
        let (tall, all) = (line * fits as f32, line * names.len() as f32);
        let h = tall + 2.0 * pad;
        let w = anchor.w.max(self.u(LIST_W));
        let x = (anchor.right() - w).max(body.x);
        let under = anchor.bottom() + self.u(2.0);
        let y = if under + h <= body.bottom() {
            under
        } else {
            (anchor.y - h - self.u(2.0)).max(body.y)
        };
        let r = Rect::new(x, y, w, h);
        self.s.popup_rect = Some(r);
        self.ui.ctx.over_quiet(&r);
        flat::popup(&mut self.ui, r);
        // A longer list scrolls, and opens with the choice in use in sight.
        let area = Rect::new(r.x + pad, r.y + pad, w - 2.0 * pad, tall);
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: a list of a few dozen.
        let mut offset = self
            .s
            .pick_scroll
            .unwrap_or_else(|| line * (current as f32 + 0.5) - tall / 2.0);
        let bar = flat::scroll(&mut self.ui, "list scroll", area, all, &mut offset);
        self.s.pick_scroll = Some(offset);
        let first =
            usize::try_from(pyreal_primitives::num::to_i32((offset / line).round())).unwrap_or(0);
        for (place, (n, name)) in names.iter().enumerate().skip(first).take(fits).enumerate() {
            #[allow(clippy::cast_precision_loss)]
            // LINT-OK: a list of a few dozen.
            let ir = Rect::new(area.x, area.y + line * place as f32, area.w - bar, line);
            let item = format!("{id} item {n}");
            if flat::menu_row(&mut self.ui, &item, ir, name, n == current, Look::Plain) {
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
        let pad = self.u(4.0);
        let w = self.u(190.0);
        let h = self.u(ITEM_H) + 2.0 * pad;
        let x = mx.min(body.right() - w).max(body.x);
        let y = my.min(body.bottom() - h).max(body.y);
        let r = Rect::new(x, y, w, h);
        self.s.popup_rect = Some(r);
        self.ui.ctx.over_quiet(&r);
        flat::popup(&mut self.ui, r);
        let item = Rect::new(r.x + pad, r.y + pad, r.w - 2.0 * pad, r.h - 2.0 * pad);
        let click = flat::menu_row(&mut self.ui, "pin menu", item, label, pinned, Look::Plain);
        if self.ui.ctx.over_quiet(&item) {
            let says = if pinned {
                "Unpin from My settings without changing the setting."
            } else {
                "Adds it to the My settings drawer on the dashboard, for quick changes."
            };
            self.ui.tip(label, &[says]);
        }
        if click {
            self.asks.push(Ask::Pin(pin));
            self.s.pin_menu = None;
            self.s.popup_rect = None;
        }
    }
}

/// A number row's label and the unit RynthAi writes after it in brackets ("Hunt Range (yd)"),
/// which the row shows dim after the number instead.
fn split_unit(label: &str) -> (&str, &str) {
    const UNITS: [&str; 9] = ["yd", "m", "s", "sec", "ms", "min", "days", "cells", "%"];
    label
        .strip_suffix(')')
        .and_then(|l| l.rsplit_once(" ("))
        .filter(|(_, u)| UNITS.contains(u))
        .unwrap_or((label, ""))
}
