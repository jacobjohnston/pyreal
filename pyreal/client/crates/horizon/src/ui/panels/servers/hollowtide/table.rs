//! The lists on Hollowtide's pages: a row of small captions, then rows of text in columns, each
//! perhaps with a button at its right end.

use super::super::shell::{bar_room, View};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::{Align, TextStyle};

/// A row's height, in layout units.
pub const ROW: f32 = 26.0;
/// The captions' height.
const HEAD: f32 = 22.0;
/// Within the well, round the rows.
const PAD: f32 = 4.0;

/// A column: its caption, its width in layout units, and which side its text stands on. The one
/// of width zero takes what the others leave.
#[derive(Debug, Clone, Copy)]
pub struct Column(pub &'static str, pub f32, pub Align);

/// What a cell's colour says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Plain,
    Dim,
    /// In this colour.
    Of(u32),
}

/// A row: each column's text, and the button at its end.
#[derive(Debug, Clone, Default)]
pub struct Row {
    pub cells: Vec<(String, Tone)>,
    pub button: Option<&'static str>,
    /// The player's own.
    pub yours: bool,
}

impl Row {
    #[must_use]
    pub fn of<const N: usize>(cells: [String; N]) -> Self {
        Self {
            cells: cells.map(|c| (c, Tone::Plain)).into(),
            ..Self::default()
        }
    }

    /// The cell at `at` toned.
    #[must_use]
    pub fn tone(mut self, at: usize, tone: Tone) -> Self {
        if let Some(c) = self.cells.get_mut(at) {
            c.1 = tone;
        }
        self
    }

    /// With a button at its end.
    #[must_use]
    pub const fn button(mut self, label: Option<&'static str>) -> Self {
        self.button = label;
        self
    }
}

/// The height a list of `rows` takes with none out of sight, in layout units.
#[must_use]
#[allow(clippy::cast_precision_loss)] // LINT-OK: tens of rows.
pub fn height(rows: usize) -> f32 {
    HEAD + ROW * rows as f32 + 2.0 * PAD
}

/// Draws `rows` from `r`'s top, scrolled in `offset` where they don't all fit; where the list
/// ends and the row whose button was pressed. Each button is noted in `controls`, for tests.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    v: &mut View<'_, '_, '_>,
    columns: &[Column],
    rows: &[Row],
    offset: &mut f32,
    controls: &mut Vec<(String, Rect)>,
    r: Rect,
) -> (f32, Option<usize>) {
    let k = v.k();
    let row_h = ROW * k;
    let well = Rect::new(r.x, r.y, r.w, (height(rows.len()) * k).min(r.h));
    kit::well(v.p, well);
    let inner = Rect::new(
        well.x + PAD * k,
        well.y + PAD * k,
        well.w - 2.0 * PAD * k,
        well.h - 2.0 * PAD * k,
    );
    let head = HEAD * k;
    let area = Rect::new(inner.x, inner.y + head, inner.w, (inner.h - head).max(0.0));
    #[allow(clippy::cast_precision_loss)] // LINT-OK: tens of rows.
    let content = row_h * rows.len() as f32;
    let scrolled = kit::scroll(v.p, v.ctx, area, content, offset);
    let w = inner.w - bar_room(v.p, area, content);
    // The buttons' room, as wide as the widest of them.
    let button_w = rows
        .iter()
        .filter_map(|r| r.button)
        .map(|b| (kit::button_label_width(v.p, b) + 20.0 * k).max(74.0 * k))
        .fold(0.0_f32, f32::max);
    let gap = 10.0 * k;
    let set: f32 = columns.iter().map(|c| c.1 * k + gap).sum();
    let ends = if button_w > 0.0 { button_w + gap } else { 0.0 };
    let rest = (w - 6.0 * k - set - ends).max(0.0);
    let places: Vec<(f32, f32)> = columns
        .iter()
        .scan(inner.x + 6.0 * k, |x, c| {
            let wide = if c.1 > 0.0 { c.1 * k } else { rest };
            let at = (*x, wide);
            *x += wide + gap;
            Some(at)
        })
        .collect();
    let st = v.st;
    for (c, (x, wide)) in columns.iter().zip(&places) {
        v.cut(&st.small, Rect::new(*x, inner.y, *wide, head), c.2, c.0);
    }
    let mut pressed = None;
    v.p.list.push_clip(area);
    let mut y = area.y - scrolled;
    for (i, row) in rows.iter().enumerate() {
        let line = Rect::new(inner.x, y, w, row_h);
        y += row_h;
        if line.bottom() <= area.y || line.y >= area.bottom() {
            continue;
        }
        if row.yours {
            v.p.fill(line, 0x40C8_A862);
        } else if i % 2 == 0 {
            v.p.fill(line, 0x10FF_FFFF);
        }
        for (((text, tone), c), (x, wide)) in row.cells.iter().zip(columns).zip(&places) {
            let style: TextStyle = match tone {
                Tone::Plain => st.text,
                Tone::Dim => st.dim,
                Tone::Of(colour) => st.text.colour(*colour),
            };
            v.cut(&style, Rect::new(*x, line.y, *wide, row_h), c.2, text);
        }
        if let Some(label) = row.button {
            let b = Rect::new(
                line.right() - button_w - 4.0 * k,
                line.y + 2.0 * k,
                button_w,
                row_h - 4.0 * k,
            );
            // A button cut by the list's edge is not pressed through it.
            let whole = b.y >= area.y - 1.0 && b.bottom() <= area.bottom() + 1.0;
            controls.push((label.to_owned(), b));
            if kit::button(v.p, v.ctx, b, label, true) && whole {
                pressed = Some(i);
            }
        }
    }
    v.p.list.pop_clip();
    (well.bottom(), pressed)
}

/// A bar across `r` with `text` on it and a rule in `colour` at its left.
pub fn bar(v: &mut View<'_, '_, '_>, r: Rect, colour: u32, text: &str) {
    let k = v.k();
    v.p.fill(r, 0x18FF_FFFF);
    v.p.fill(Rect::new(r.x, r.y, 2.0 * k, r.h), colour);
    let words = Rect::new(r.x + 10.0 * k, r.y, r.w - 16.0 * k, r.h);
    let style = v.st.text;
    v.cut(&style, words, Align::Left, text);
}

/// A well over `r` with `text` in the middle, for a list with nothing in it.
pub fn empty(v: &mut View<'_, '_, '_>, r: Rect, text: &str) {
    kit::well(v.p, r);
    let style = v.st.dim;
    v.cut(&style, r, Align::Centre, text);
}

/// A button as wide as its words from `x`, or ending there with `ends`; whether it was pressed,
/// and its place.
pub fn button(
    v: &mut View<'_, '_, '_>,
    (x, y): (f32, f32),
    ends: bool,
    label: &str,
    enabled: bool,
    controls: &mut Vec<(String, Rect)>,
) -> (bool, Rect) {
    let k = v.k();
    let w = (kit::button_label_width(v.p, label) + 24.0 * k).max(74.0 * k);
    let b = Rect::new(if ends { x - w } else { x }, y, w, 24.0 * k);
    controls.push((label.to_owned(), b));
    (kit::button(v.p, v.ctx, b, label, enabled), b)
}
