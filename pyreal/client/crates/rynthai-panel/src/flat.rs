//! RynthSuite's flat look, shared by every RynthSuite view: the bare window with its title strip,
//! and the controls the dashboard draws in (keys, chips, segments, fields, lists, check boxes,
//! sliders, readout bands, section labels, table heads and rows), in the theme's colours.
//!
//! The controls are drawn straight to the painter, their rounded corners cut from small pictures
//! kept once a radius, so a window full of them costs no more than flat fills. Their words are
//! queued on the [`Ui`] and go over the shapes at [`Ui::flush_text`].

use pyreal_ui_kit::art::Sprite;
use pyreal_ui_kit::draw::{Argb, Rect, WHITE};
use pyreal_ui_kit::paint::{Align, Painter};
use pyreal_ui_kit::vector::{rasterise, Canvas};
use pyreal_ui_kit::widgets::{self as kit, Ctx, WindowOut, WindowState};

use crate::glyphs::{glyph, Glyph};
use crate::icons::{accent, mix};
use crate::theme::Theme;
use crate::ui::{Face, Ui};

/// A control's corners, in RynthAi pixels.
pub const RADIUS: f32 = 4.0;
/// The title strip's height.
pub const STRIP_H: f32 = 22.0;
/// The window's padding round its body.
pub const PAD: f32 = 8.0;
/// A control's height.
pub const CONTROL_H: f32 = 22.0;
/// A table row's height.
pub const ROW_H: f32 = 20.0;
/// A chip button's side.
pub const CHIP: f32 = 18.0;
/// The letters' spacing of a key's or a label's capitals, as a share of their size.
const CAPS_TRACK: f32 = 0.14;

/// How a key looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look<'w> {
    Plain,
    /// A switch that is on, or the choice made.
    Lit,
    /// It deletes or stops.
    Danger,
    /// It can't be used now: drawn faint, saying why on hover.
    Off(&'w str),
}

impl Look<'_> {
    const fn usable(self) -> bool {
        !matches!(self, Self::Off(_))
    }
}

/// How a table row stands out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RowMark {
    /// The row chosen.
    pub selected: bool,
    /// The row the work is at now: the step walked to, the rule that matched.
    pub active: bool,
}

// ── Shapes ───────────────────────────────────────────────────────────

/// `colour` as a fill draws it in the theme: as it is, or taking the art's scheme.
fn fill_colour(ui: &Ui<'_, '_, '_>, colour: Argb) -> Argb {
    if ui.t.fills_as_is(colour) {
        colour
    } else {
        ui.p.art.fill_colour(colour)
    }
}

/// `r` in whole pixels.
fn snapped(r: Rect) -> Rect {
    let (x, y) = (r.x.round(), r.y.round());
    Rect::new(
        x,
        y,
        (r.right().round() - x).max(0.0),
        (r.bottom().round() - y).max(0.0),
    )
}

/// The white rounded square of corner `c` pixels (`2c + 1` across), filled or as a one-pixel rim,
/// kept in the art once.
fn rounded_sprite(p: &Painter<'_>, c: u32, rim: bool) -> Option<Sprite> {
    let key = format!("rynth.flat.{}.{c}", if rim { "rim" } else { "fill" });
    p.art.cached(&key, || {
        let side = 2 * c + 1;
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few pixels.
        let (s, r) = (side as f32, c as f32);
        let mut canvas = Canvas::new();
        if rim {
            canvas.add_rect((0.5, 0.5), (s - 0.5, s - 0.5), WHITE, r, 1.0);
        } else {
            canvas.add_rect_filled((0.0, 0.0), (s, s), WHITE, r);
        }
        Some(rasterise(&canvas.ops, (0.0, 0.0), side, side))
    })
}

/// The part of `s` from `(x, y)`, `w` by `h` texels.
fn part(s: &Sprite, x: f32, y: f32, w: f32, h: f32) -> Sprite {
    Sprite {
        tex: s.tex,
        src: Rect::new(s.src.x + x, s.src.y + y, w, h),
        w,
        h,
        scale: 1.0,
    }
}

/// `r` with corners of `radius` screen pixels, filled in `colour` or (`rim`) edged by it.
fn rounded(ui: &mut Ui<'_, '_, '_>, r: Rect, radius: f32, colour: Argb, rim: bool) {
    let r = snapped(r);
    if r.w < 1.0 || r.h < 1.0 || colour >> 24 == 0 {
        return;
    }
    let most = (r.w.min(r.h) / 2.0).floor();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: a few pixels.
    let c = radius.round().clamp(0.0, most).max(0.0) as u32;
    let colour = fill_colour(ui, colour);
    if c == 0 {
        if rim {
            for e in [
                Rect::new(r.x, r.y, r.w, 1.0),
                Rect::new(r.x, r.bottom() - 1.0, r.w, 1.0),
                Rect::new(r.x, r.y, 1.0, r.h),
                Rect::new(r.right() - 1.0, r.y, 1.0, r.h),
            ] {
                ui.p.fill_as_is(e, colour);
            }
        } else {
            ui.p.fill_as_is(r, colour);
        }
        return;
    }
    let Some(s) = rounded_sprite(ui.p, c, rim) else {
        return;
    };
    #[allow(clippy::cast_precision_loss)] // LINT-OK: a few pixels.
    let cf = c as f32;
    let (mw, mh) = (r.w - 2.0 * cf, r.h - 2.0 * cf);
    let (x1, y1) = (r.right() - cf, r.bottom() - cf);
    let pieces = [
        (0.0, 0.0, cf, cf, r.x, r.y, cf, cf),
        (cf, 0.0, 1.0, cf, r.x + cf, r.y, mw, cf),
        (cf + 1.0, 0.0, cf, cf, x1, r.y, cf, cf),
        (0.0, cf, cf, 1.0, r.x, r.y + cf, cf, mh),
        (cf + 1.0, cf, cf, 1.0, x1, r.y + cf, cf, mh),
        (0.0, cf + 1.0, cf, cf, r.x, y1, cf, cf),
        (cf, cf + 1.0, 1.0, cf, r.x + cf, y1, mw, cf),
        (cf + 1.0, cf + 1.0, cf, cf, x1, y1, cf, cf),
    ];
    for (sx, sy, sw, sh, dx, dy, dw, dh) in pieces {
        if dw > 0.0 && dh > 0.0 {
            ui.p.sprite(&part(&s, sx, sy, sw, sh), Rect::new(dx, dy, dw, dh), colour);
        }
    }
    if !rim && mw > 0.0 && mh > 0.0 {
        ui.p.fill_as_is(Rect::new(r.x + cf, r.y + cf, mw, mh), colour);
    }
}

/// `r` filled in `colour`, its corners rounded `radius` RynthAi pixels.
pub fn fill(ui: &mut Ui<'_, '_, '_>, r: Rect, radius: f32, colour: Argb) {
    let radius = ui.px(radius);
    rounded(ui, r, radius, colour, false);
}

/// A one-pixel edge round `r` in `colour`, its corners rounded `radius` RynthAi pixels.
pub fn edge(ui: &mut Ui<'_, '_, '_>, r: Rect, radius: f32, colour: Argb) {
    let radius = ui.px(radius);
    rounded(ui, r, radius, colour, true);
}

/// A line across from `x` to `x + w` at `y`, one pixel, in `colour`.
pub fn hairline(ui: &mut Ui<'_, '_, '_>, x: f32, y: f32, w: f32, colour: Argb) {
    let colour = fill_colour(ui, colour);
    ui.p.fill_as_is(
        Rect::new(x.round(), y.round(), w.round().max(0.0), 1.0),
        colour,
    );
}

/// The glyph `g`, `px` RynthAi pixels across, centred in `r`, in `colour`: drawn once in white
/// and kept, then tinted.
pub fn icon(ui: &mut Ui<'_, '_, '_>, g: Glyph, r: Rect, px: f32, colour: Argb) {
    let side = ui.px(px).round().max(4.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: a few pixels.
    let n = side as u32 + 2;
    let key = format!("rynth.flat.glyph.{g:?}.{n}");
    let made = ui.p.art.cached(&key, || {
        let mut c = Canvas::new();
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few pixels.
        let s = n as f32;
        glyph(&mut c, g, (0.0, 0.0), (s, s), side, WHITE);
        Some(rasterise(&c.ops, (0.0, 0.0), n, n))
    });
    if let Some(s) = made {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few pixels.
        let s_px = n as f32;
        let at = Rect::new(
            (r.x + (r.w - s_px) / 2.0).round(),
            (r.y + (r.h - s_px) / 2.0).round(),
            s_px,
            s_px,
        );
        let colour = ui.t.text_colour(ui.p.art, colour);
        let colour = fill_colour(ui, colour);
        ui.p.sprite(&s, at, colour);
    }
}

/// A small kept picture of a tick, for the check box.
fn tick(ui: &mut Ui<'_, '_, '_>, r: Rect, colour: Argb) {
    let side = r.w.min(r.h).round().max(6.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: a few pixels.
    let n = side as u32;
    let made = ui.p.art.cached(&format!("rynth.flat.tick.{n}"), || {
        let mut c = Canvas::new();
        let s = side;
        c.add_polyline(
            &[
                (s * 0.22, s * 0.52),
                (s * 0.42, s * 0.72),
                (s * 0.78, s * 0.3),
            ],
            WHITE,
            false,
            (s / 7.0).max(1.4),
        );
        Some(rasterise(&c.ops, (0.0, 0.0), n, n))
    });
    if let Some(s) = made {
        let colour = fill_colour(ui, colour);
        ui.p.sprite(&s, Rect::new(r.x.round(), r.y.round(), side, side), colour);
    }
}

/// A filled round of `radius` screen pixels centred at `at`.
fn disc(ui: &mut Ui<'_, '_, '_>, at: (f32, f32), radius: f32, colour: Argb) {
    let d = (2.0 * radius).round().max(2.0);
    let r = Rect::new((at.0 - d / 2.0).round(), (at.1 - d / 2.0).round(), d, d);
    rounded(ui, r, d / 2.0, colour, false);
}

// ── Words ────────────────────────────────────────────────────────────

/// `text` in capitals, spaced, as the dashboard's labels and keys are.
fn caps(text: &str) -> String {
    text.to_uppercase()
}

/// `text` cut with an ellipsis to fit `w` in `style`.
#[must_use]
pub fn fitted(
    ui: &Ui<'_, '_, '_>,
    style: &pyreal_ui_kit::paint::TextStyle,
    text: &str,
    w: f32,
) -> String {
    if ui.measure(style, text) <= w {
        return text.to_owned();
    }
    let mut s: Vec<char> = text.chars().collect();
    while !s.is_empty() {
        s.pop();
        let tried: String = s.iter().collect::<String>() + "\u{2026}";
        if ui.measure(style, &tried) <= w {
            return tried;
        }
    }
    String::new()
}

/// `label` centred in `r` in `face` and `colour`, capitals spaced when `spaced`.
fn centred(ui: &mut Ui<'_, '_, '_>, r: Rect, face: Face, colour: Argb, spaced: bool, label: &str) {
    let (text, track) = if spaced {
        (caps(label), CAPS_TRACK)
    } else {
        (label.to_owned(), 0.0)
    };
    let style = ui.style(face, colour, track);
    let shown = fitted(ui, &style, &text, r.w - ui.px(6.0));
    let w = ui.measure(&style, &shown);
    ui.text(style, (r.x + (r.w - w) / 2.0).round(), r.y, r.h, &shown);
}

/// A label in small spaced capitals at `x`, down the band from `y`, `h` tall, in `colour`; its
/// width.
pub fn label(ui: &mut Ui<'_, '_, '_>, x: f32, y: f32, h: f32, text: &str, colour: Argb) -> f32 {
    let style = ui.style(Face::NarrowBold11, colour, CAPS_TRACK + 0.04);
    ui.text(style, x, y, h, &caps(text))
}

/// A section's head across `w` from `x` at `y`: its name in spaced capitals and a hairline
/// running on after it. Where the next line starts.
pub fn section(ui: &mut Ui<'_, '_, '_>, x: f32, y: f32, w: f32, name: &str) -> f32 {
    let h = ui.px(16.0);
    let t = ui.t;
    let tw = label(ui, x, y, h, name, t.dim);
    let gap = ui.px(6.0);
    hairline(
        ui,
        x + tw + gap,
        y + h / 2.0,
        (w - tw - gap).max(0.0),
        t.line,
    );
    y + h + ui.px(4.0)
}

// ── Controls ─────────────────────────────────────────────────────────

/// The pointer on the control `name` over `r`, noted for tests; a control that can't be used
/// takes no click, and says why on hover.
fn hit(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    r: Rect,
    look: Look<'_>,
    title: &str,
) -> crate::ui::Hit {
    let h = ui.hit(name, r, look.usable());
    if let (Look::Off(why), true) = (look, h.over) {
        if !why.is_empty() {
            ui.tip(title, &[why]);
        }
    }
    h
}

/// A key's face over `r` for `look`; the colour its words take.
pub fn key_face(ui: &mut Ui<'_, '_, '_>, r: Rect, look: Look<'_>, over: bool, down: bool) -> Argb {
    let t = ui.t;
    let (ground, rim, words) = match look {
        Look::Plain => (
            t.key,
            if over {
                mix(t.line, t.accent, 0.5)
            } else {
                t.line
            },
            t.text,
        ),
        Look::Lit => (mix(t.bg, t.accent, 0.22), t.accent, t.accent),
        Look::Danger => (
            t.key,
            if over { accent::RED } else { t.line },
            accent::RED_LIGHT,
        ),
        Look::Off(_) => (t.inset, mix(t.line, t.bg, 0.4), t.faint),
    };
    let ground = if over && look.usable() {
        mix(ground, t.text, if down { 0.14 } else { 0.07 })
    } else {
        ground
    };
    fill(ui, r, RADIUS, ground);
    edge(ui, r, RADIUS, rim);
    words
}

/// A key with `label` in spaced capitals; `true` when clicked.
pub fn key(ui: &mut Ui<'_, '_, '_>, name: &str, r: Rect, label: &str, look: Look<'_>) -> bool {
    let h = hit(ui, name, r, look, label);
    let down = h.over && ui.ctx.input.down[0];
    let words = key_face(ui, r, look, h.over, down);
    centred(ui, r, Face::NarrowBold11, words, true, label);
    h.click
}

/// [`key`] with a tooltip of what it does.
pub fn key_tip(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    r: Rect,
    label: &str,
    look: Look<'_>,
    tip: &str,
) -> bool {
    let click = key(ui, name, r, label, look);
    if look.usable() && ui.ctx.over_quiet(&r) {
        ui.tip_text(tip);
    }
    click
}

/// A key bearing `g`, and the status light in its corner where `light` says (lit when on).
/// `true` when clicked.
#[allow(clippy::too_many_arguments)]
pub fn icon_key(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    r: Rect,
    g: Glyph,
    look: Look<'_>,
    light: Option<bool>,
    tip: &str,
) -> bool {
    let h = hit(ui, name, r, look, tip.split('\n').next().unwrap_or(tip));
    let down = h.over && ui.ctx.input.down[0];
    let colour = key_face(ui, r, look, h.over, down);
    icon(ui, g, r, 14.0, colour);
    if let Some(on) = light {
        let t = ui.t;
        let d = ui.px(2.5);
        let at = (r.right() - ui.px(5.0), r.y + ui.px(5.0));
        disc(
            ui,
            at,
            d,
            if on { t.accent } else { mix(t.line, t.bg, 0.2) },
        );
    }
    if h.over && look.usable() {
        ui.tip_text(tip);
    }
    h.click
}

/// A quiet button: an icon that lights on hover, as the dashboard's title buttons. `held` keeps
/// it lit (its menu is open). `true` when clicked.
pub fn chip(ui: &mut Ui<'_, '_, '_>, name: &str, r: Rect, g: Glyph, tip: &str, held: bool) -> bool {
    let h = ui.hit(name, r, true);
    let t = ui.t;
    if h.over || held {
        fill(ui, r, 3.0, t.key);
    }
    icon(ui, g, r, 12.0, if h.over || held { t.text } else { t.dim });
    if h.over {
        ui.tip_text(tip);
    }
    h.click
}

/// A caret's room at a key's right end, in RynthAi pixels.
pub const CARET_W: f32 = 18.0;

/// `label` in spaced capitals across `r`, after `g` where given and before a caret where `caret`,
/// the whole centred.
#[allow(clippy::too_many_arguments)]
pub fn key_words(
    ui: &mut Ui<'_, '_, '_>,
    r: Rect,
    g: Option<Glyph>,
    label: &str,
    caret: bool,
    colour: Argb,
) {
    let style = ui.style(Face::NarrowBold11, colour, CAPS_TRACK);
    let (lead, tail) = (
        if g.is_some() { ui.px(16.0) } else { 0.0 },
        if caret { ui.px(14.0) } else { 0.0 },
    );
    let shown = fitted(ui, &style, &caps(label), r.w - ui.px(10.0) - lead - tail);
    let w = ui.measure(&style, &shown);
    let x = (r.x + (r.w - w - lead - tail) / 2.0).round();
    if let Some(g) = g {
        icon(ui, g, Rect::new(x, r.y, ui.px(12.0), r.h), 11.0, colour);
    }
    ui.text(style, x + lead, r.y, r.h, &shown);
    if caret {
        let at = Rect::new(x + lead + w + ui.px(4.0), r.y, ui.px(10.0), r.h);
        icon(ui, Glyph::CaretDown, at, 9.0, colour);
    }
}

/// How wide a key must be for `label` in its spaced capitals, after `g` where given.
#[must_use]
pub fn key_width(ui: &Ui<'_, '_, '_>, g: Option<Glyph>, label: &str) -> f32 {
    let style = ui.style(Face::NarrowBold11, WHITE, CAPS_TRACK);
    let lead = if g.is_some() { ui.px(16.0) } else { 0.0 };
    ui.measure(&style, &caps(label)) + lead + ui.px(10.0)
}

/// A key with `g` before its label where given and a caret after it where `caret` (it opens a
/// menu), drawn as under the pointer while `held` (its menu is open). `true` when clicked.
#[allow(clippy::too_many_arguments)]
pub fn menu_key(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    r: Rect,
    g: Option<Glyph>,
    label: &str,
    look: Look<'_>,
    caret: bool,
    held: bool,
) -> bool {
    let h = hit(ui, name, r, look, label);
    let down = h.over && ui.ctx.input.down[0];
    let words = key_face(ui, r, look, h.over || (held && look.usable()), down);
    key_words(ui, r, g, label, caret, words);
    h.click
}

/// A key and a caret joined across `r`, the caret [`CARET_W`] wide at its right end: the key
/// does its own work, and the caret, named `{name} menu`, opens a menu of others. Each is drawn
/// by its own look; the caret as under the pointer while `held`. The key clicked, and the caret.
#[allow(clippy::too_many_arguments)]
pub fn split_key(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    r: Rect,
    g: Option<Glyph>,
    label: &str,
    looks: [Look<'_>; 2],
    held: bool,
) -> (bool, bool) {
    let cw = ui.px(CARET_W).round();
    let main = Rect::new(r.x, r.y, (r.w - cw).max(0.0), r.h);
    let side = Rect::new(main.right(), r.y, cw, r.h);
    let a = hit(ui, name, main, looks[0], label);
    let b = hit(ui, &format!("{name} menu"), side, looks[1], label);
    let down = ui.ctx.input.down[0];
    // One face for the pair, lit as the key is.
    let words = key_face(ui, r, looks[0], a.over, a.over && down);
    let t = ui.t;
    if (b.over && looks[1].usable()) || held {
        fill(
            ui,
            side.inset(1.0),
            3.0,
            mix(t.key, t.text, if b.over && down { 0.14 } else { 0.07 }),
        );
    }
    let rim = if looks[0] == Look::Lit {
        t.accent
    } else {
        t.line
    };
    let line = fill_colour(ui, mix(rim, t.bg, 0.4));
    ui.p.fill_as_is(
        Rect::new(side.x, r.y + ui.px(4.0), 1.0, r.h - ui.px(8.0)),
        line,
    );
    key_words(ui, main, g, label, false, words);
    let caret = if !looks[1].usable() {
        t.faint
    } else if b.over || held {
        t.text
    } else {
        words
    };
    icon(ui, Glyph::CaretDown, side, 9.0, caret);
    (a.click, b.click)
}

/// A row of joined choices across `r`, `chosen` lit; the one clicked, when it is not the one
/// chosen. Greyed with `why` where `why` is given.
pub fn segments(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    r: Rect,
    labels: &[&str],
    chosen: Option<usize>,
    why: Option<&str>,
) -> Option<usize> {
    segment_row(ui, name, r, labels, chosen, why, false)
}

/// [`segments`] that gives the chosen one too when it is clicked: page tabs, where the lit page's
/// tab takes you back to its start.
pub fn tabs(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    r: Rect,
    labels: &[&str],
    chosen: Option<usize>,
    why: Option<&str>,
) -> Option<usize> {
    segment_row(ui, name, r, labels, chosen, why, true)
}

/// [`segments`] and [`tabs`]: the chosen one clicked is given only where `again`.
fn segment_row(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    r: Rect,
    labels: &[&str],
    chosen: Option<usize>,
    why: Option<&str>,
    again: bool,
) -> Option<usize> {
    if labels.is_empty() {
        return None;
    }
    let t = ui.t;
    let usable = why.is_none();
    fill(ui, r, RADIUS, if usable { t.key } else { t.inset });
    #[allow(clippy::cast_precision_loss)] // LINT-OK: a few choices.
    let n = labels.len() as f32;
    let cell = r.w / n;
    let mut picked = None;
    for (i, l) in labels.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few choices.
        let x = (r.x + cell * i as f32).round();
        let next = (r.x + cell * (i + 1) as f32).round();
        let c = Rect::new(x, r.y, next - x, r.h);
        let look = match why {
            Some(w) => Look::Off(w),
            None => Look::Plain,
        };
        let h = hit(ui, &format!("{name} {l}"), c, look, l);
        let on = chosen == Some(i);
        if on {
            fill(ui, c, RADIUS, mix(t.bg, t.accent, 0.22));
            edge(ui, c, RADIUS, t.accent);
        } else if h.over && usable {
            fill(ui, c, RADIUS, mix(t.key, t.text, 0.07));
        }
        if i > 0 && !on && chosen != Some(i - 1) {
            let line = fill_colour(ui, t.line);
            ui.p.fill_as_is(Rect::new(x, r.y + ui.px(4.0), 1.0, r.h - ui.px(8.0)), line);
        }
        let colour = if !usable {
            t.faint
        } else if on {
            t.accent
        } else {
            t.text
        };
        centred(ui, c, Face::NarrowBold11, colour, true, l);
        if h.click && (again || !on) {
            picked = Some(i);
        }
    }
    edge(ui, r, RADIUS, t.line);
    picked
}

/// The box a value is shown or typed in over `r`: `inset` ground, the value in the accent
/// (`numeric`: in figures) from its left, or right-aligned when `right`. `focused` while it has
/// the keyboard.
#[allow(clippy::too_many_arguments)]
pub fn field(
    ui: &mut Ui<'_, '_, '_>,
    r: Rect,
    value: &str,
    numeric: bool,
    right: bool,
    usable: bool,
    focused: bool,
) {
    field_unit(ui, r, value, "", numeric, right, usable, focused);
}

/// [`field`] with `unit` in `dim` after the value ("175" then "yd").
#[allow(clippy::too_many_arguments)]
pub fn field_unit(
    ui: &mut Ui<'_, '_, '_>,
    r: Rect,
    value: &str,
    unit: &str,
    numeric: bool,
    right: bool,
    usable: bool,
    focused: bool,
) {
    let t = ui.t;
    fill(ui, r, 3.0, t.inset);
    edge(ui, r, 3.0, if focused { t.accent } else { t.line });
    let colour = if usable { t.accent } else { t.faint };
    let style = ui.style(
        if numeric {
            Face::Dash10
        } else {
            Face::Narrow11
        },
        colour,
        0.0,
    );
    let (unit_style, unit_w) = unit_room(ui, unit, usable);
    let room = r.w - ui.px(12.0) - unit_w;
    let shown = fitted(ui, &style, value, room);
    let w = ui.measure(&style, &shown);
    let x = if right {
        r.right() - ui.px(6.0) - w - unit_w
    } else {
        r.x + ui.px(6.0)
    };
    ui.text(style, x.round(), r.y, r.h, &shown);
    if unit_w > 0.0 {
        ui.text(
            unit_style,
            (x + w + ui.px(UNIT_GAP)).round(),
            r.y,
            r.h,
            unit,
        );
    }
}

/// The gap between a number and its unit, in RynthAi pixels.
const UNIT_GAP: f32 = 3.0;

/// The style `unit` is drawn in after a number, and the room it takes with its gap (none for no
/// unit).
fn unit_room(
    ui: &Ui<'_, '_, '_>,
    unit: &str,
    usable: bool,
) -> (pyreal_ui_kit::paint::TextStyle, f32) {
    let t = ui.t;
    let style = ui.style(Face::Narrow10, if usable { t.dim } else { t.faint }, 0.0);
    let w = if unit.is_empty() {
        0.0
    } else {
        ui.measure(&style, unit) + ui.px(UNIT_GAP)
    };
    (style, w)
}

/// A box that opens a list: its value and a caret. Lit (an accent edge and the caret turned up)
/// while its list is open: pass [`Look::Lit`] then. `true` when clicked.
pub fn dropdown(ui: &mut Ui<'_, '_, '_>, name: &str, r: Rect, value: &str, look: Look<'_>) -> bool {
    drop_box(ui, name, r, value, Shows::Set, look, false)
}

/// [`dropdown`] showing `value`, or `hint` in faint words while nothing is chosen (`None`).
pub fn dropdown_hint(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    r: Rect,
    value: Option<&str>,
    hint: &str,
    look: Look<'_>,
) -> bool {
    match value {
        Some(v) => drop_box(ui, name, r, v, Shows::Set, look, false),
        None => drop_box(ui, name, r, hint, Shows::Hint, look, false),
    }
}

/// A quiet dropdown for a table's row: its value (in the accent where `set` here, dim where it
/// follows something else) and a caret, edged only under the pointer or while its list is open
/// ([`Look::Lit`]). `true` when clicked.
pub fn cell_dropdown(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    r: Rect,
    value: &str,
    set: bool,
    look: Look<'_>,
) -> bool {
    let shows = if set { Shows::Set } else { Shows::Follows };
    drop_box(ui, name, r, value, shows, look, true)
}

/// What a dropdown's words are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shows {
    /// The value chosen here: in the accent.
    Set,
    /// A value that follows something else (a default, another rule): dim.
    Follows,
    /// Nothing chosen yet, its hint: faint.
    Hint,
}

/// A dropdown's edge: the accent while its list is open, half lit under the pointer.
fn drop_rim(t: Theme, look: Look<'_>, over: bool) -> Argb {
    match look {
        Look::Off(_) => t.line,
        Look::Lit => t.accent,
        _ if over => mix(t.line, t.accent, 0.5),
        _ => t.line,
    }
}

/// The dropdowns' one drawing: `value` as `shows` says and a caret, on the field's ground, or
/// only an edge under the pointer or while open where `quiet`.
fn drop_box(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    r: Rect,
    value: &str,
    shows: Shows,
    look: Look<'_>,
    quiet: bool,
) -> bool {
    let h = hit(ui, name, r, look, value);
    let usable = look.usable();
    let open = look == Look::Lit;
    let t = ui.t;
    let rim = drop_rim(t, look, h.over);
    if !quiet {
        fill(ui, r, 3.0, t.inset);
        edge(ui, r, 3.0, rim);
    } else if open || (h.over && usable) {
        edge(ui, r, 3.0, rim);
    }
    let colour = match (usable, shows) {
        (false, _) | (true, Shows::Hint) => t.faint,
        (true, Shows::Follows) => t.dim,
        (true, Shows::Set) => t.accent,
    };
    let caret = ui.px(16.0);
    let style = ui.style(Face::Narrow11, colour, 0.0);
    let shown = fitted(ui, &style, value, r.w - caret - ui.px(8.0));
    ui.text(style, (r.x + ui.px(6.0)).round(), r.y, r.h, &shown);
    let at = Rect::new(r.right() - caret - ui.px(2.0), r.y, caret, r.h);
    let (g, colour) = if open {
        (Glyph::CaretUp, t.accent)
    } else {
        (Glyph::CaretDown, if usable { t.dim } else { t.faint })
    };
    icon(ui, g, at, 10.0, colour);
    h.click
}

/// How a typed box shows its words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry<'w> {
    /// A number: in figures.
    pub numeric: bool,
    /// Where its words sit: against the left end, the right or in the middle.
    pub align: Align,
    /// Shown faint while it is empty and hasn't the keyboard.
    pub hint: &'w str,
    /// The most characters it holds.
    pub max: usize,
    /// Its unit, in `dim` after the number ("yd"); empty for none.
    pub unit: &'w str,
    /// A filter's box: a Clear button inside its right end while it holds text, and Escape
    /// empties it.
    pub clear: bool,
    /// Its characters are drawn as stars.
    pub secret: bool,
}

impl Default for Entry<'static> {
    fn default() -> Self {
        Self::words()
    }
}

impl Entry<'static> {
    /// Words from the left, up to 64 characters.
    #[must_use]
    pub const fn words() -> Self {
        Self {
            numeric: false,
            align: Align::Left,
            hint: "",
            max: 64,
            unit: "",
            clear: false,
            secret: false,
        }
    }

    /// A number in figures against the right end.
    #[must_use]
    pub const fn figures() -> Self {
        Self {
            numeric: true,
            align: Align::Right,
            hint: "",
            max: 64,
            unit: "",
            clear: false,
            secret: false,
        }
    }
}

impl<'w> Entry<'w> {
    /// A filter's words, `hint` faint in it while it is empty, with a Clear button.
    #[must_use]
    pub const fn filter(hint: &'w str) -> Self {
        Self {
            numeric: false,
            align: Align::Left,
            hint,
            max: 64,
            unit: "",
            clear: true,
            secret: false,
        }
    }

    /// This with `unit` after its number.
    #[must_use]
    pub const fn with_unit(self, unit: &'w str) -> Self {
        Self { unit, ..self }
    }
}

/// A box over `r` that is typed into, in the field's look, focused while `focus` holds its `id`:
/// a press in it takes the keyboard, a press elsewhere or Escape lets it go, and typing and the
/// editing keys edit `text`. A filter's box ([`Entry::filter`]) has the kit's Clear
/// ([`kit::clear_control`]). `true` on the frame Enter is pressed in it.
#[allow(clippy::too_many_arguments)]
pub fn entry(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    r: Rect,
    text: &mut String,
    focus: &mut u32,
    id: u32,
    entry: Entry<'_>,
) -> bool {
    use pyreal_ui_kit::{edit, input::vk};
    ui.note(name, r);
    {
        let input = &mut *ui.ctx.input;
        input
            .nav
            .note(r, pyreal_ui_kit::nav::Kind::Text, &input.occluders);
    }
    let clear = if entry.clear {
        kit::clear_control(ui.ctx, r, text, focus, id)
    } else {
        kit::Clear::default()
    };
    let mut pressed_in = false;
    if ui.ctx.input.pressed[0] {
        if ui.ctx.input.hover(&r) {
            *focus = id;
            pressed_in = true;
            ui.ctx.input.pressed[0] = false;
            ui.ctx.input.captured = true;
        } else if *focus == id {
            *focus = 0;
        }
    }
    let over = ui.ctx.over(&r);
    let focused = *focus == id;
    let t = ui.t;
    fill(ui, r, 3.0, t.inset);
    let rim = if focused {
        t.accent
    } else if over {
        mix(t.line, t.accent, 0.5)
    } else {
        t.line
    };
    edge(ui, r, 3.0, rim);
    let trail = clear.at.map_or(0.0, |at| at.w - ui.px(6.0));
    if let Some(at) = clear.at {
        ui.note(&format!("{name} clear"), at);
        let colour = fill_colour(ui, if clear.over { t.text } else { t.dim });
        kit::clear_mark(ui.p, at, colour);
        if clear.over {
            ui.tip(kit::CLEAR_TIP.0, &[kit::CLEAR_TIP.1]);
        }
    }
    let face = if entry.numeric {
        Face::Dash10
    } else {
        Face::Narrow11
    };
    let pad = ui.px(6.0);
    let (unit_style, unit_w) = unit_room(ui, entry.unit, true);
    let inner = Rect::new(
        r.x + pad,
        r.y,
        (r.w - 2.0 * pad - unit_w - trail).max(0.0),
        r.h,
    );
    // Where the words run: the whole box, or a line narrower than it against its end or middle.
    let placed =
        |ui: &Ui<'_, '_, '_>, style: &pyreal_ui_kit::paint::TextStyle, words: &str| -> Rect {
            let w = ui.measure(style, words);
            if w + ui.px(3.0) >= inner.w {
                return inner;
            }
            match entry.align {
                Align::Left => inner,
                Align::Right => Rect::new(inner.right() - w - ui.px(3.0), inner.y, w, inner.h),
                Align::Centre => Rect::new(inner.x + (inner.w - w) / 2.0, inner.y, w, inner.h),
            }
        };
    if !focused {
        if text.is_empty() {
            let style = ui.style(Face::Narrow11, t.faint, 0.0);
            let shown = fitted(ui, &style, entry.hint, inner.w);
            ui.text(style, inner.x, r.y, r.h, &shown);
            return false;
        }
        let style = ui.style(face, t.accent, 0.0);
        let shown = fitted(ui, &style, &stars(text, entry.secret), inner.w);
        let at = placed(ui, &style, &shown);
        ui.text(style, at.x, r.y, r.h, &shown);
        if unit_w > 0.0 {
            let end = at.x + ui.measure(&style, &shown) + ui.px(UNIT_GAP);
            ui.text(unit_style, end.round(), r.y, r.h, entry.unit);
        }
        if shown != *text && over && !entry.secret {
            ui.tip(text, &[]);
        }
        return false;
    }
    ui.ctx.input.text_focus = true;
    let style = ui.style(face, t.text, 0.0);
    edit::begin(ui.ctx.input, edit::line_key(r, id), text);
    let words = stars(text, entry.secret);
    let area = placed(ui, &style, &words);
    let double = pressed_in && ui.ctx.input.double;
    edit::pointer(ui.p, ui.ctx.input, &style, &words, area, pressed_in, double);
    edit::keys(ui.ctx.input, text, entry.max);
    let entered = ui.ctx.input.take_key(vk::ENTER);
    if ui.ctx.input.take_key(vk::ESCAPE) {
        *focus = 0;
    }
    let top = ui.p.text_top(&style, r.y, r.h);
    let caret_top = (r.y + (r.h - ui.p.line_height(&style)) / 2.0).round();
    let blink = *focus == id && (ui.ctx.time * 2.0).fract() < 0.5;
    let words = stars(text, entry.secret);
    let area = placed(ui, &style, &words);
    if unit_w > 0.0 {
        let end = (area.x + ui.measure(&style, &words)).min(inner.right()) + ui.px(UNIT_GAP);
        ui.text(unit_style, end.round(), r.y, r.h, entry.unit);
    }
    let selection = selection_colour(ui);
    edit::draw_selected(
        ui.p,
        &mut ui.ctx.input.edit,
        &style,
        &words,
        area,
        top,
        caret_top,
        blink,
        selection,
    );
    entered
}

/// `text`, or a star for each of its characters.
fn stars(text: &str, secret: bool) -> std::borrow::Cow<'_, str> {
    if secret {
        "*".repeat(text.chars().count()).into()
    } else {
        text.into()
    }
}

/// The selection in a typed box: the accent, seen through.
fn selection_colour(ui: &Ui<'_, '_, '_>) -> Argb {
    fill_colour(ui, Theme::a(ui.t.accent, 0.4))
}

/// A choice stepped through by the arrows at either end of a field over `r`, `names[at]` shown
/// between them. The choice stepped to, when an arrow is clicked.
pub fn stepper(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    r: Rect,
    names: &[&str],
    at: usize,
    look: Look<'_>,
) -> Option<usize> {
    if names.is_empty() {
        return None;
    }
    let n = names.len();
    let at = at.min(n - 1);
    let usable = look.usable();
    let t = ui.t;
    ui.note(name, r);
    field(ui, r, "", false, false, usable, false);
    let side = (r.h * 0.75).round().min((r.w / 4.0).floor());
    let mut stepped = None;
    for (i, (g, word)) in [(Glyph::CaretLeft, "previous"), (Glyph::CaretRight, "next")]
        .into_iter()
        .enumerate()
    {
        let b = if i == 0 {
            Rect::new(r.x, r.y, side, r.h)
        } else {
            Rect::new(r.right() - side, r.y, side, r.h)
        };
        let h = hit(ui, &format!("{name} {word}"), b, look, names[at]);
        if h.over && usable {
            fill(ui, b.inset(1.0), 3.0, t.key);
        }
        let colour = if !usable {
            t.faint
        } else if h.over {
            t.accent
        } else {
            t.dim
        };
        icon(ui, g, b, 10.0, colour);
        if h.click && usable {
            stepped = Some(if i == 0 {
                (at + n - 1) % n
            } else {
                (at + 1) % n
            });
        }
    }
    let mid = Rect::new(r.x + side, r.y, (r.w - 2.0 * side).max(0.0), r.h);
    centred(
        ui,
        mid,
        Face::Narrow11,
        if usable { t.accent } else { t.faint },
        false,
        names[at],
    );
    stepped
}

/// The room a scroll bar takes at an area's right, in RynthAi pixels.
pub const SCROLL_W: f32 = 8.0;

/// A scrolling area: the wheel over `area` moves `offset` through `content` pixels of height, and
/// a thin bar named `name` along its right edge shows where it is, its thumb dragged. The room the
/// bar takes, with a gap; none while everything fits.
pub fn scroll(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    area: Rect,
    content: f32,
    offset: &mut f32,
) -> f32 {
    let max = (content - area.h).max(0.0);
    if ui.ctx.input.hover(&area) && ui.ctx.input.wheel != 0.0 {
        *offset -= ui.ctx.input.wheel * ui.px(48.0);
        ui.ctx.input.wheel = 0.0;
    }
    // The pad's focus moving through the list scrolls it just as far as the focus needs.
    if let Some((r, by)) = ui.ctx.input.pad.scroll_list {
        if (r.x - area.x).abs() < 1.0 && (r.y - area.y).abs() < 1.0 && (r.w - area.w).abs() < 1.0 {
            *offset += by;
            ui.ctx.input.pad.scroll_list = None;
        }
    }
    *offset = offset.clamp(0.0, max);
    if max <= 0.0 {
        return 0.0;
    }
    {
        let input = &mut *ui.ctx.input;
        input
            .nav
            .list(area, *offset > 0.0, *offset < max, &input.occluders);
    }
    let t = ui.t;
    let w = ui.px(SCROLL_W).round();
    let bar = Rect::new(area.right() - w, area.y, w, area.h);
    ui.note(name, bar);
    let over = ui.ctx.over_quiet(&bar);
    let held = hold(ui.ctx, bar);
    let thumb_h = (area.h * area.h / content).max(ui.px(16.0)).min(area.h);
    if held {
        let room = (area.h - thumb_h).max(1.0);
        let along = (ui.ctx.input.mouse.1 - area.y - thumb_h / 2.0) / room;
        *offset = (along.clamp(0.0, 1.0) * max).round();
    }
    let x = (bar.right() - ui.px(3.0)).round();
    let line = ui.px(2.0).round().max(2.0);
    fill(
        ui,
        Rect::new(x, area.y, line, area.h),
        1.0,
        mix(t.line, t.bg, 0.3),
    );
    let y = area.y + (area.h - thumb_h) * (*offset / max);
    let colour = if held {
        t.accent
    } else if over {
        t.dim
    } else {
        mix(t.line, t.dim, 0.5)
    };
    let tw = ui.px(4.0).round().max(3.0);
    fill(
        ui,
        Rect::new(x + (line - tw) / 2.0, y, tw, thumb_h),
        2.0,
        colour,
    );
    w + ui.px(4.0)
}

/// A check box and its label across `r`; the new value when clicked (on the box or the label).
pub fn check(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    r: Rect,
    text: &str,
    on: bool,
    look: Look<'_>,
) -> Option<bool> {
    let h = hit(ui, name, r, look, text);
    let t = ui.t;
    let usable = look.usable();
    let side = ui.px(14.0).round();
    let b = Rect::new(r.x, (r.y + (r.h - side) / 2.0).round(), side, side);
    if on {
        fill(ui, b, 3.0, mix(t.bg, t.accent, 0.3));
        edge(ui, b, 3.0, if usable { t.accent } else { t.line });
        tick(ui, b, if usable { t.accent } else { t.faint });
    } else {
        fill(ui, b, 3.0, t.inset);
        edge(ui, b, 3.0, unticked_rim(t, h.over, usable));
    }
    let style = ui.style(Face::Narrow11, if usable { t.text } else { t.faint }, 0.0);
    let x = b.right() + ui.px(7.0);
    let shown = fitted(ui, &style, text, r.right() - x);
    ui.text(style, x, r.y, r.h, &shown);
    (h.click && usable).then_some(!on)
}

/// An unticked box's edge: lifted toward the text so it shows on the window's ground, the accent
/// under the pointer, the plain line when it can't be used.
fn unticked_rim(t: Theme, over: bool, usable: bool) -> Argb {
    match (usable, over) {
        (false, _) => t.line,
        (true, true) => t.accent,
        (true, false) => mix(t.line, t.text, 0.4),
    }
}

/// A slider across `r` at `along` (0 to 1): a hairline track, the accent up to the knob, and a
/// small round knob. Where the pointer holds it, while it does.
pub fn slider(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    r: Rect,
    along: f32,
    look: Look<'_>,
) -> Option<f32> {
    let t = ui.t;
    let along = along.clamp(0.0, 1.0);
    let usable = look.usable();
    let knob = ui.px(5.0);
    let (x0, x1) = (r.x + knob, r.right() - knob);
    let mid = (r.y + r.h / 2.0).round();
    let track = Rect::new(x0, mid - 1.0, x1 - x0, 2.0);
    fill(ui, track, 1.0, mix(t.line, t.bg, 0.2));
    let kx = x0 + (x1 - x0) * along;
    fill(
        ui,
        Rect::new(x0, mid - 1.0, kx - x0, 2.0),
        1.0,
        if usable { t.accent } else { t.faint },
    );
    ui.note(name, r);
    let held = usable && hold(ui.ctx, r);
    disc(ui, (kx, mid), knob, if usable { t.accent } else { t.faint });
    disc(
        ui,
        (kx, mid),
        knob - 2.0,
        if held { t.hi } else { mix(t.bg, t.accent, 0.5) },
    );
    if let (Look::Off(why), true) = (look, ui.ctx.over_quiet(&r)) {
        if !why.is_empty() {
            ui.tip(name, &[why]);
        }
    }
    ui.ctx.input.nav.note(
        r,
        pyreal_ui_kit::nav::Kind::Slider { x0, x1, t: along },
        &ui.ctx.input.occluders.clone(),
    );
    held.then(|| ((ui.ctx.input.mouse.0 - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0))
}

/// Whether the pointer holds the control over `r`: pressed on it, and not let go since.
fn hold(ctx: &mut Ctx<'_>, r: Rect) -> bool {
    let key = (u64::from(r.x.to_bits()) << 32) | u64::from(r.y.to_bits() ^ r.w.to_bits());
    if !ctx.input.down[0] && ctx.input.held == Some(key) {
        ctx.input.held = None;
    }
    let holding = ctx.input.held == Some(key) && ctx.input.down[0];
    if holding || (ctx.over(&r) && ctx.input.pressed[0]) {
        ctx.input.held = Some(key);
        ctx.input.pressed[0] = false;
        ctx.input.captured = true;
        return true;
    }
    false
}

/// The dark band the dashboard shows what is happening in, over `r`.
pub fn readout(ui: &mut Ui<'_, '_, '_>, r: Rect) {
    let t = ui.t;
    fill(ui, r, RADIUS, t.inset);
    edge(ui, r, RADIUS, mix(t.line, t.bg, 0.3));
}

/// [`dropdown`] whose value says whether it is set here: in the accent where it is, dim where it
/// follows something else (a default, another rule). `true` when clicked.
pub fn dropdown_set(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    r: Rect,
    value: &str,
    set: bool,
    look: Look<'_>,
) -> bool {
    let shows = if set { Shows::Set } else { Shows::Follows };
    drop_box(ui, name, r, value, shows, look, false)
}

/// A popup's ground over `r`, as the dashboard's menus: solid, with the line colour's edge.
pub fn popup(ui: &mut Ui<'_, '_, '_>, r: Rect) {
    if let Some(seen) = pyreal_ui_kit::draw::current_clip().map_or(Some(r), |c| c.intersect(&r)) {
        ui.ctx.input.popup(seen);
    }
    let t = ui.t;
    fill(ui, r, RADIUS, t.bg | 0xFF00_0000);
    edge(ui, r, RADIUS, t.line);
}

/// A row of a popup's list over `r`: lit under the pointer, the one chosen (`on`) in the accent
/// with a tick, and one that can't be chosen faint, saying why on hover. `true` when chosen.
pub fn menu_row(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    r: Rect,
    label: &str,
    on: bool,
    look: Look<'_>,
) -> bool {
    let h = hit(ui, name, r, look, label);
    let usable = look.usable();
    let t = ui.t;
    if h.over && usable {
        fill(ui, r, 3.0, t.key);
    }
    let mark = ui.px(18.0);
    if on {
        let side = ui.px(12.0).round();
        let b = Rect::new(
            r.x + (mark - side) / 2.0 + ui.px(2.0),
            (r.y + (r.h - side) / 2.0).round(),
            side,
            side,
        );
        tick(ui, b, t.accent);
    }
    let colour = if !usable {
        t.faint
    } else if on {
        t.accent
    } else if h.over {
        t.text
    } else {
        mix(t.dim, t.text, 0.5)
    };
    let style = ui.style(Face::Narrow11, colour, 0.0);
    let x = r.x + mark + ui.px(4.0);
    let shown = fitted(ui, &style, label, r.right() - x - ui.px(4.0));
    ui.text(style, x.round(), r.y, r.h, &shown);
    h.click && usable
}

/// Minus and plus keys at either end of `r`, named `names` and drawn as `looks`, for a number
/// shown or typed between them: the room between them, and -1 or 1 on the frame one is clicked.
pub fn plus_minus(
    ui: &mut Ui<'_, '_, '_>,
    names: [&str; 2],
    r: Rect,
    looks: [Look<'_>; 2],
) -> (Rect, i32) {
    let side = r.h.min((r.w / 3.0).floor());
    let gap = ui.px(2.0).round();
    let minus = Rect::new(r.x, r.y, side, r.h);
    let plus = Rect::new(r.right() - side, r.y, side, r.h);
    let mut step = 0;
    for (b, g, name, look, by) in [
        (minus, Glyph::Minus, names[0], looks[0], -1),
        (plus, Glyph::Plus, names[1], looks[1], 1),
    ] {
        let h = hit(ui, name, b, look, name);
        let down = h.over && ui.ctx.input.down[0];
        let colour = key_face(ui, b, look, h.over, down);
        icon(ui, g, b, 10.0, colour);
        if h.click {
            step = by;
        }
    }
    let mid = Rect::new(
        minus.right() + gap,
        r.y,
        (plus.x - minus.right() - 2.0 * gap).max(0.0),
        r.h,
    );
    (mid, step)
}

/// The colour `colour` itself over `r`, never recoloured to the scheme, edged by the hairline (lit
/// under the pointer); faint when it can't be used. `true` when clicked.
pub fn swatch(ui: &mut Ui<'_, '_, '_>, name: &str, r: Rect, colour: Argb, look: Look<'_>) -> bool {
    let h = hit(ui, name, r, look, name);
    let t = ui.t;
    let usable = look.usable();
    let shown = if usable {
        colour | 0xFF00_0000
    } else {
        Theme::a(colour, 0.45)
    };
    let inset = ui.px(1.5).round().max(1.0);
    let inner = snapped(Rect::new(
        r.x + inset,
        r.y + inset,
        r.w - 2.0 * inset,
        r.h - 2.0 * inset,
    ));
    ui.p.fill_as_is(inner, shown);
    edge(ui, r, 3.0, if h.over && usable { t.accent } else { t.line });
    h.click && usable
}

/// A small tile of `colour` as it is with `mark` in white over it, faded when `faded`: a command
/// button's face, not a control.
pub fn tile(ui: &mut Ui<'_, '_, '_>, r: Rect, colour: Argb, mark: &str, faded: bool) {
    let shown = if faded {
        Theme::a(colour, 0.45)
    } else {
        colour | 0xFF00_0000
    };
    let r = snapped(r);
    let radius = ui.px(3.0);
    rounded(ui, r, radius, shown, false);
    let rim = Theme::a(0xFF00_0000, if faded { 0.3 } else { 0.55 });
    rounded(ui, r, radius, rim, true);
    let white = Theme::a(WHITE, if faded { 0.5 } else { 1.0 });
    let style = ui.style(Face::NarrowBold11, white, 0.0).as_is(true);
    let w = ui.measure(&style, mark);
    ui.text(style, (r.x + (r.w - w) / 2.0).round(), r.y, r.h, mark);
}

/// A row of a [`menu`], in RynthAi pixels.
pub const MENU_ROW: f32 = 24.0;

/// A popup list hung under `anchor` (over it where `within` has no room below): a [`menu_row`]
/// for each of `rows`, its label and what it does (said on hover), each named `{name} {label}`,
/// the `chosen` one ticked. The list's box, and the row clicked.
pub fn menu(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    anchor: Rect,
    within: Rect,
    rows: &[(&str, &str)],
    chosen: Option<usize>,
) -> (Rect, Option<usize>) {
    // What was queued goes under the list.
    ui.flush_text();
    let t = ui.t;
    let pad = ui.px(5.0);
    let row_h = ui.px(MENU_ROW);
    let style = ui.style(Face::Narrow11, t.text, 0.0);
    let widest = rows
        .iter()
        .map(|(l, _)| ui.measure(&style, l))
        .fold(0.0, f32::max);
    let w = anchor.w.max(widest + ui.px(40.0)).max(ui.px(120.0)).round();
    #[allow(clippy::cast_precision_loss)] // LINT-OK: a few rows.
    let h = (2.0 * pad + row_h * rows.len() as f32).round();
    let x = anchor.x.min(within.right() - w).max(within.x).round();
    let under = anchor.bottom() + ui.px(2.0);
    let y = if under + h <= within.bottom() {
        under
    } else {
        (anchor.y - h - ui.px(2.0)).max(within.y)
    }
    .round();
    let r = Rect::new(x, y, w, h);
    ui.ctx.over_quiet(&r);
    popup(ui, r);
    let mut clicked = None;
    for (i, (label, says)) in rows.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few rows.
        let ir = Rect::new(x + pad, y + pad + row_h * i as f32, w - 2.0 * pad, row_h);
        let row = format!("{name} {label}");
        if menu_row(ui, &row, ir, label, chosen == Some(i), Look::Plain) {
            clicked = Some(i);
        }
        if !says.is_empty() && ui.ctx.over_quiet(&ir) {
            ui.tip(label, &[says]);
        }
    }
    ui.flush_text();
    (r, clicked)
}

/// A table's head over `r`: the title colour, and each column's name in small spaced capitals
/// from its `x` (screen pixels).
pub fn table_head(ui: &mut Ui<'_, '_, '_>, r: Rect, columns: &[(&str, f32)]) {
    let t = ui.t;
    let ground = fill_colour(ui, t.title);
    ui.p.fill_as_is(snapped(r), ground);
    hairline(ui, r.x, r.bottom() - 1.0, r.w, t.line);
    let style = ui.style(Face::NarrowBold11, t.dim, CAPS_TRACK + 0.04);
    for (name, x) in columns {
        ui.text(style, *x, r.y, r.h, &caps(name));
    }
}

/// Row `i` of a table over `r`: every other row a shade lighter, the chosen one tinted with an
/// accent edge, the active one in the highlight, and the one under the pointer lifted.
pub fn table_row(ui: &mut Ui<'_, '_, '_>, r: Rect, i: usize, mark: RowMark) {
    let t = ui.t;
    let r = snapped(r);
    let ground = if mark.selected {
        Some(mix(t.bg, t.accent, 0.16))
    } else if mark.active {
        Some(mix(t.bg, t.hi, 0.12))
    } else if i % 2 == 1 {
        Some(mix(t.bg, WHITE, 0.03))
    } else {
        None
    };
    let ground = if ui.ctx.over_quiet(&r) {
        Some(mix(ground.unwrap_or(t.bg), t.text, 0.06))
    } else {
        ground
    };
    if let Some(g) = ground {
        let g = fill_colour(ui, g);
        ui.p.fill_as_is(r, g);
    }
    if mark.selected || mark.active {
        let e = fill_colour(ui, if mark.selected { t.accent } else { t.hi });
        ui.p.fill_as_is(Rect::new(r.x, r.y, ui.px(2.0).round().max(2.0), r.h), e);
    }
}

// ── The window ───────────────────────────────────────────────────────

/// The window's ground over `r`: the theme's background at `opacity`, its edge and a faint light
/// along its top.
pub fn ground(ui: &mut Ui<'_, '_, '_>, r: Rect, opacity: f32) {
    let t = ui.t;
    let bg = Theme::a(t.bg, opacity.clamp(0.0, 1.0));
    fill(ui, r, RADIUS, bg);
    // One fainter than the player can choose has an edge as faint.
    let line = if opacity < 0.1 {
        Theme::a(t.line, 0.25)
    } else {
        t.line
    };
    edge(ui, r, RADIUS, line);
    let round = ui.px(RADIUS);
    let light = fill_colour(ui, Theme::a(WHITE, 0.05));
    ui.p.fill_as_is(
        Rect::new(
            (r.x + round).round(),
            r.y.round() + 1.0,
            (r.w - 2.0 * round).round(),
            1.0,
        ),
        light,
    );
}

/// What a RynthSuite window's frame says it needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame<'w> {
    pub title: &'w str,
    pub glyph: Glyph,
    /// The ground's opacity: the dashboard's.
    pub opacity: f32,
    /// The size its strip and padding are drawn at, in percent: the dashboard's Size for a window
    /// whose contents follow it, else 100.
    pub size: u32,
}

/// A RynthSuite window's frame, in the dashboard's look: the bare ground, a title strip with the
/// window's glyph and name in spaced capitals, and quiet buttons for Pop Out (where the state
/// offers it) and Close. Dragged by its strip, faded in as every window is; `size` in layout
/// units. It reports as the kit's window frame does.
pub fn window(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    state: &mut WindowState,
    t: Theme,
    frame: Frame<'_>,
    size: (f32, f32),
    default_pos: (f32, f32),
) -> WindowOut {
    p.surface();
    let k = p.scale;
    let (w, h) = (size.0 * k, size.1 * k);
    let (mut x, mut y) = state.pos.unwrap_or(default_pos);
    if let Some((gx, gy)) = state.grab {
        if ctx.input.down[0] {
            x = ctx.input.mouse.0 - gx;
            y = ctx.input.mouse.1 - gy;
            ctx.input.captured = true;
        } else {
            state.grab = None;
        }
    }
    x = if w < p.screen.0 {
        x.clamp(0.0, p.screen.0 - w)
    } else {
        0.0
    };
    y = if h < p.screen.1 {
        y.clamp(0.0, p.screen.1 - h)
    } else {
        0.0
    };
    state.pos = Some((x, y));
    let rect = Rect::new(x, y, w, h);
    ctx.input
        .nav
        .layer(rect, frame.title, pyreal_ui_kit::nav::PanelKind::Window);
    // The opening fade.
    let age = (ctx.time - state.opened_at).max(0.0);
    let fade_before = p.fade;
    p.fade *= pyreal_ui_kit::narrow((age / 0.12).min(1.0));
    let mut ui = Ui::with_theme(p, ctx, frame.size, t);
    let ks = ui.k;
    ground(&mut ui, rect, frame.opacity);
    let pad = ui.px(PAD);
    let strip = Rect::new(x + pad, y + ui.px(4.0), w - 2.0 * pad, ui.px(STRIP_H));
    let mark = Rect::new(strip.x, strip.y, ui.px(14.0), strip.h);
    icon(&mut ui, frame.glyph, mark, 12.0, t.dim);
    let style = ui.style(Face::NarrowBold11, t.text, 0.18);
    let chip_side = ui.px(CHIP);
    let chips = if state.pop_out { 2.0 } else { 1.0 };
    let room = strip.w - ui.px(20.0) - chips * (chip_side + ui.px(2.0));
    let title = fitted(&ui, &style, &caps(frame.title), room);
    ui.text(style, strip.x + ui.px(20.0), strip.y, strip.h, &title);
    let cy = strip.y + (strip.h - chip_side) / 2.0;
    let close_at = Rect::new(strip.right() - chip_side, cy, chip_side, chip_side);
    let mut closed = !state.no_close && chip(&mut ui, "close", close_at, Glyph::X, "Close", false);
    let pop_out_at = state.pop_out.then(|| {
        Rect::new(
            close_at.x - chip_side - ui.px(2.0),
            cy,
            chip_side,
            chip_side,
        )
    });
    let pop_out = pop_out_at.is_some_and(|at| {
        if state.popped {
            chip(&mut ui, "dock", at, Glyph::ArrowSquareIn, "Dock", false)
        } else {
            chip(
                &mut ui,
                "pop out",
                at,
                Glyph::ArrowSquareOut,
                "Pop Out",
                false,
            )
        }
    });
    ui.flush_text();
    let _ = ui.finish();
    // The pad's cancel closes the window it has the focus in.
    if !state.no_close
        && ctx
            .input
            .pad
            .close
            .is_some_and(|r| (r.x - rect.x).abs() < 1.0 && (r.y - rect.y).abs() < 1.0)
    {
        ctx.input.pad.close = None;
        closed = true;
    }
    p.fade = fade_before;
    if ctx.input.hover(&rect) {
        ctx.hot = true;
        let (mx, my) = ctx.input.mouse;
        let on_chip = close_at.contains(mx, my) || pop_out_at.is_some_and(|a| a.contains(mx, my));
        let header = Rect::new(x, y, w, strip.bottom() - y);
        if ctx.input.pressed[0] && header.contains(mx, my) && !on_chip {
            state.grab = Some((mx - x, my - y));
        }
        if ctx.input.pressed[0] || ctx.input.pressed[1] {
            ctx.input.captured = true;
        }
    }
    if closed {
        state.open = false;
    }
    let top = strip.bottom() + (PAD / 2.0) * ks;
    WindowOut {
        body: Rect::new(
            x + PAD * ks,
            top,
            w - 2.0 * PAD * ks,
            (y + h - PAD * ks - top).max(0.0),
        ),
        rect,
        closed,
        minimize: false,
        pop_out,
        pop_out_at,
        title_doubled: false,
    }
}

#[cfg(test)]
mod tests {
    use pyreal_ui_kit::art::Art;
    use pyreal_ui_kit::colours::Colours;
    use pyreal_ui_kit::draw::DrawList;
    use pyreal_ui_kit::input::InputFrame;

    use super::*;

    #[test]
    fn a_key_s_width_takes_its_capitals_and_its_glyph() {
        drawn((0.0, 0.0), false, |ui| {
            let bare = key_width(ui, None, "Save");
            let longer = key_width(ui, None, "Save As");
            let glyphed = key_width(ui, Some(Glyph::Plus), "Save");
            assert!(longer >= bare, "{longer} {bare}");
            assert!(bare >= ui.px(10.0), "room either side of the words");
            assert!((glyphed - bare - ui.px(16.0)).abs() < 0.01);
            assert_eq!(
                key_width(ui, None, "save"),
                bare,
                "spaced capitals either way"
            );
        });
    }

    /// `f` drawn once with the pointer at `at`, pressed there when `press`.
    fn drawn<R>(at: (f32, f32), press: bool, f: impl FnOnce(&mut Ui<'_, '_, '_>) -> R) -> R {
        let mut input = InputFrame {
            mouse: at,
            down: [press, false, false],
            pressed: [press, false, false],
            ..InputFrame::default()
        };
        drawn_with(&mut input, f)
    }

    /// `f` drawn once with `input`.
    fn drawn_with<R>(input: &mut InputFrame, f: impl FnOnce(&mut Ui<'_, '_, '_>) -> R) -> R {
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
        f(&mut ui)
    }

    const KEY: Rect = Rect {
        x: 10.0,
        y: 10.0,
        w: 80.0,
        h: 22.0,
    };

    #[test]
    fn a_key_takes_a_click_unless_it_is_off() {
        assert!(drawn((20.0, 20.0), true, |ui| key(
            ui,
            "go",
            KEY,
            "Go",
            Look::Plain
        )));
        assert!(drawn((20.0, 20.0), true, |ui| key(
            ui,
            "go",
            KEY,
            "Go",
            Look::Lit
        )));
        assert!(!drawn((20.0, 20.0), true, |ui| key(
            ui,
            "go",
            KEY,
            "Go",
            Look::Off("Select a step first.")
        )));
        assert!(!drawn((200.0, 20.0), true, |ui| key(
            ui,
            "go",
            KEY,
            "Go",
            Look::Plain
        )));
    }

    #[test]
    fn a_menu_key_takes_a_click_and_a_split_key_tells_its_caret_from_its_key() {
        assert!(drawn((20.0, 20.0), true, |ui| menu_key(
            ui,
            "route",
            KEY,
            None,
            "Route",
            Look::Plain,
            true,
            false
        )));
        assert!(!drawn((20.0, 20.0), true, |ui| menu_key(
            ui,
            "add",
            KEY,
            Some(Glyph::Plus),
            "Add",
            Look::Off("Not now."),
            true,
            false
        )));
        // The caret is the key's last CARET_W pixels.
        let looks = [Look::Lit, Look::Plain];
        assert_eq!(
            drawn((20.0, 20.0), true, |ui| split_key(
                ui, "start", KEY, None, "Start", looks, false
            )),
            (true, false)
        );
        assert_eq!(
            drawn((KEY.right() - 4.0, 20.0), true, |ui| split_key(
                ui, "start", KEY, None, "Start", looks, false
            )),
            (false, true)
        );
        // Each part takes no click while its own look is off.
        let off = [Look::Off("Add a step first."), Look::Plain];
        assert_eq!(
            drawn((20.0, 20.0), true, |ui| split_key(
                ui, "start", KEY, None, "Start", off, false
            )),
            (false, false)
        );
        let off = [Look::Plain, Look::Off("Nothing to go to.")];
        assert_eq!(
            drawn((KEY.right() - 4.0, 20.0), true, |ui| split_key(
                ui, "start", KEY, None, "Start", off, false
            )),
            (false, false)
        );
    }

    #[test]
    fn an_off_key_says_why_on_hover() {
        let tip = drawn((20.0, 20.0), false, |ui| {
            key(ui, "go", KEY, "Go", Look::Off("Select a step first."));
            ui.tooltip().cloned()
        });
        assert_eq!(
            tip,
            Some(("Go".to_owned(), vec!["Select a step first.".to_owned()]))
        );
    }

    #[test]
    fn a_row_of_choices_gives_the_one_clicked_but_not_the_one_chosen() {
        let r = Rect::new(0.0, 0.0, 300.0, 22.0);
        let labels = ["Once", "Loop", "There and back"];
        assert_eq!(
            drawn((50.0, 10.0), true, |ui| segments(
                ui,
                "end",
                r,
                &labels,
                Some(1),
                None
            )),
            Some(0)
        );
        assert_eq!(
            drawn((150.0, 10.0), true, |ui| segments(
                ui,
                "end",
                r,
                &labels,
                Some(1),
                None
            )),
            None
        );
        assert_eq!(
            drawn((250.0, 10.0), true, |ui| segments(
                ui,
                "end",
                r,
                &labels,
                Some(1),
                Some("A follow route has no end.")
            )),
            None
        );
    }

    #[test]
    fn a_tab_gives_the_chosen_one_too() {
        let r = Rect::new(0.0, 0.0, 200.0, 22.0);
        let labels = ["Rules", "Items"];
        let at = |x: f32, chosen| {
            drawn((x, 10.0), true, |ui| {
                tabs(ui, "page", r, &labels, chosen, None)
            })
        };
        assert_eq!(at(50.0, Some(0)), Some(0), "the lit one takes you back");
        assert_eq!(at(150.0, Some(0)), Some(1));
        assert_eq!(
            drawn((50.0, 10.0), true, |ui| tabs(
                ui,
                "page",
                r,
                &labels,
                Some(0),
                Some("Not now.")
            )),
            None
        );
    }

    #[test]
    fn a_check_box_turns_over_where_it_or_its_label_is_clicked() {
        let r = Rect::new(0.0, 0.0, 200.0, 22.0);
        assert_eq!(
            drawn((150.0, 10.0), true, |ui| check(
                ui,
                "roam",
                r,
                "Roam",
                false,
                Look::Plain
            )),
            Some(true)
        );
        assert_eq!(
            drawn((5.0, 10.0), true, |ui| check(
                ui,
                "roam",
                r,
                "Roam",
                true,
                Look::Plain
            )),
            Some(false)
        );
        assert_eq!(
            drawn((5.0, 10.0), true, |ui| check(
                ui,
                "roam",
                r,
                "Roam",
                true,
                Look::Off("No.")
            )),
            None
        );
    }

    #[test]
    fn a_slider_gives_where_it_is_held() {
        let r = Rect::new(0.0, 0.0, 210.0, 20.0);
        let at = drawn((155.0, 10.0), true, |ui| {
            slider(ui, "range", r, 0.2, Look::Plain)
        })
        .expect("held where it was pressed");
        assert!((at - 0.75).abs() < 0.01, "{at}");
        assert_eq!(
            drawn((155.0, 10.0), false, |ui| slider(
                ui,
                "range",
                r,
                0.2,
                Look::Plain
            )),
            None
        );
    }

    /// The window's frame drawn once with the pointer at `at`, pressed there when `press`.
    fn framed(state: &mut WindowState, at: (f32, f32), down: bool, press: bool) -> WindowOut {
        let art = Art::empty();
        let mut list = DrawList::default();
        let colours = Colours::default();
        let mut input = InputFrame {
            mouse: at,
            down: [down, false, false],
            pressed: [press, false, false],
            ..InputFrame::default()
        };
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
            input: &mut input,
            colours: &colours,
            hot: false,
        };
        let t = Theme::pyreal(0xFFFF_FFFF, 0xFFC8_C4BA);
        let frame = Frame {
            title: "Navigation",
            glyph: Glyph::Footprints,
            opacity: 1.0,
            size: 100,
        };
        window(
            &mut p,
            &mut ctx,
            state,
            t,
            frame,
            (400.0, 300.0),
            (100.0, 100.0),
        )
    }

    #[test]
    fn the_window_is_moved_by_its_strip_and_its_body_lies_under_it() {
        let mut s = WindowState {
            open: true,
            ..WindowState::default()
        };
        let out = framed(&mut s, (200.0, 110.0), true, true);
        assert!(s.grab.is_some(), "a press on the strip takes hold");
        assert!(
            out.body.y >= out.rect.y + STRIP_H,
            "{:?} in {:?}",
            out.body,
            out.rect
        );
        assert!(out.body.bottom() <= out.rect.bottom());
        let out = framed(&mut s, (260.0, 150.0), true, false);
        assert_eq!((out.rect.x, out.rect.y), (160.0, 140.0));
        framed(&mut s, (260.0, 150.0), false, false);
        assert!(s.grab.is_none(), "let go, it stays");
        // A press in the body takes no hold.
        framed(&mut s, (300.0, 300.0), true, true);
        assert!(s.grab.is_none());
    }

    #[test]
    fn the_close_button_closes_it_and_pop_out_is_there_only_when_offered() {
        let mut s = WindowState {
            open: true,
            ..WindowState::default()
        };
        let out = framed(&mut s, (0.0, 0.0), false, false);
        assert!(out.pop_out_at.is_none());
        let close = (
            out.rect.right() - PAD - CHIP / 2.0,
            out.rect.y + 4.0 + STRIP_H / 2.0,
        );
        let out = framed(&mut s, close, true, true);
        assert!(out.closed && !s.open && s.grab.is_none());
        let mut s = WindowState {
            open: true,
            pop_out: true,
            ..WindowState::default()
        };
        let out = framed(&mut s, (0.0, 0.0), false, false);
        let pip = out.pop_out_at.expect("offered");
        let out = framed(&mut s, (pip.x + 4.0, pip.y + 4.0), true, true);
        assert!(out.pop_out && !out.closed && s.open);
    }

    #[test]
    fn an_entry_takes_the_keyboard_where_pressed_and_gives_its_text_on_enter() {
        let r = Rect::new(10.0, 10.0, 120.0, 22.0);
        let mut text = "20".to_owned();
        let mut focus = 0;
        let mut input = InputFrame {
            mouse: (300.0, 20.0),
            down: [true, false, false],
            pressed: [true, false, false],
            ..InputFrame::default()
        };
        // A press elsewhere leaves it be.
        let entered = drawn_with(&mut input, |ui| {
            entry(ui, "range", r, &mut text, &mut focus, 7, Entry::figures())
        });
        assert!(!entered && focus == 0);
        input.mouse = (40.0, 20.0);
        input.pressed = [true, false, false];
        drawn_with(&mut input, |ui| {
            entry(ui, "range", r, &mut text, &mut focus, 7, Entry::figures())
        });
        assert_eq!(focus, 7, "a press in it takes the keyboard");
        input.pressed = [false; 3];
        input.down = [false; 3];
        input.chars = vec!['5'];
        input.keys = vec![pyreal_ui_kit::input::vk::ENTER];
        let entered = drawn_with(&mut input, |ui| {
            entry(ui, "range", r, &mut text, &mut focus, 7, Entry::figures())
        });
        assert!(entered, "Enter enters it");
        assert!(
            text.len() == 3 && text.contains('5'),
            "typed in where pressed: {text}"
        );
        input.keys = vec![pyreal_ui_kit::input::vk::ESCAPE];
        drawn_with(&mut input, |ui| {
            entry(ui, "range", r, &mut text, &mut focus, 7, Entry::figures())
        });
        assert_eq!(focus, 0, "Escape lets it go");
    }

    #[test]
    fn a_stepper_steps_on_and_back_round_its_choices() {
        let r = Rect::new(0.0, 0.0, 150.0, 22.0);
        let names = ["Whole dungeon", "Loops only", "Everything"];
        let step = |at: (f32, f32), from: usize, look: Look<'_>| {
            drawn(at, true, |ui| {
                stepper(ui, "coverage", r, &names, from, look)
            })
        };
        assert_eq!(step((140.0, 10.0), 0, Look::Plain), Some(1));
        assert_eq!(step((140.0, 10.0), 2, Look::Plain), Some(0));
        assert_eq!(step((8.0, 10.0), 0, Look::Plain), Some(2));
        assert_eq!(step((75.0, 10.0), 0, Look::Plain), None, "the name itself");
        assert_eq!(step((140.0, 10.0), 0, Look::Off("No.")), None);
    }

    #[test]
    fn a_scrolled_list_keeps_within_its_content_and_its_thumb_drags_it() {
        let area = Rect::new(0.0, 0.0, 200.0, 100.0);
        let mut off = 0.0;
        let mut input = InputFrame {
            mouse: (50.0, 50.0),
            wheel: -10.0,
            ..InputFrame::default()
        };
        drawn_with(&mut input, |ui| {
            scroll(ui, "list scroll", area, 300.0, &mut off)
        });
        assert!((off - 200.0).abs() < 0.01, "{off}");
        // Content that fits doesn't scroll.
        let mut off = 40.0;
        drawn((50.0, 50.0), false, |ui| {
            scroll(ui, "list scroll", area, 80.0, &mut off)
        });
        assert!(off.abs() < 0.01);
        // Dragged to the bar's top.
        let mut off = 200.0;
        drawn((198.0, 0.0), true, |ui| {
            scroll(ui, "list scroll", area, 300.0, &mut off)
        });
        assert!(off.abs() < 0.01, "{off}");
    }

    #[test]
    fn a_dropdown_set_elsewhere_still_opens_unless_it_is_off() {
        assert!(drawn((20.0, 20.0), true, |ui| dropdown_set(
            ui,
            "weapon",
            KEY,
            "Default",
            false,
            Look::Plain
        )));
        assert!(!drawn((20.0, 20.0), true, |ui| dropdown_set(
            ui,
            "weapon",
            KEY,
            "Default",
            true,
            Look::Off("Nothing to choose.")
        )));
        let tip = drawn((20.0, 20.0), false, |ui| {
            dropdown_set(ui, "weapon", KEY, "Default", true, Look::Off("No."));
            ui.tooltip().cloned()
        });
        assert_eq!(tip, Some(("Default".to_owned(), vec!["No.".to_owned()])));
    }

    #[test]
    fn a_menu_row_is_chosen_unless_it_can_not_be() {
        let r = Rect::new(0.0, 0.0, 200.0, 22.0);
        assert!(drawn((50.0, 10.0), true, |ui| menu_row(
            ui,
            "item Fire",
            r,
            "Fire",
            false,
            Look::Plain
        )));
        assert!(drawn((50.0, 10.0), true, |ui| menu_row(
            ui,
            "item Fire",
            r,
            "Fire",
            true,
            Look::Plain
        )));
        assert!(!drawn((50.0, 10.0), true, |ui| menu_row(
            ui,
            "item Nether",
            r,
            "Nether",
            false,
            Look::Off("No such spell.")
        )));
        assert!(!drawn((50.0, 40.0), true, |ui| menu_row(
            ui,
            "item Fire",
            r,
            "Fire",
            false,
            Look::Plain
        )));
    }

    #[test]
    fn minus_and_plus_step_and_leave_the_room_between_them() {
        let r = Rect::new(0.0, 0.0, 100.0, 20.0);
        let names = ["range down", "range up"];
        let (mid, step) = drawn((5.0, 10.0), true, |ui| {
            plus_minus(ui, names, r, [Look::Plain, Look::Plain])
        });
        assert_eq!(step, -1);
        assert!(mid.x >= 20.0 && mid.right() <= 80.0, "{mid:?}");
        let (_, step) = drawn((95.0, 10.0), true, |ui| {
            plus_minus(ui, names, r, [Look::Plain, Look::Plain])
        });
        assert_eq!(step, 1);
        let (_, step) = drawn((50.0, 10.0), true, |ui| {
            plus_minus(ui, names, r, [Look::Plain, Look::Plain])
        });
        assert_eq!(step, 0);
        let (_, step) = drawn((95.0, 10.0), true, |ui| {
            plus_minus(ui, names, r, [Look::Off("No."), Look::Off("No.")])
        });
        assert_eq!(step, 0);
    }

    #[test]
    fn a_swatch_takes_a_click_unless_it_is_off() {
        let r = Rect::new(0.0, 0.0, 20.0, 20.0);
        assert!(drawn((5.0, 5.0), true, |ui| swatch(
            ui,
            "colour",
            r,
            0xFF20_8040,
            Look::Plain
        )));
        assert!(!drawn((5.0, 5.0), true, |ui| swatch(
            ui,
            "colour",
            r,
            0xFF20_8040,
            Look::Off("No.")
        )));
    }

    #[test]
    fn a_menu_hangs_under_its_box_and_gives_the_row_clicked() {
        let anchor = Rect::new(10.0, 10.0, 160.0, 22.0);
        let within = Rect::new(0.0, 0.0, 400.0, 400.0);
        let rows = [("Weapon", ""), ("Shield", "Put on first.")];
        let (r, _) = drawn((0.0, 0.0), false, |ui| {
            menu(ui, "kind", anchor, within, &rows, None)
        });
        assert!(r.y >= anchor.bottom(), "{r:?}");
        let second = (r.x + 20.0, r.y + 5.0 + MENU_ROW * 1.5);
        let (_, clicked) = drawn(second, true, |ui| {
            menu(ui, "kind", anchor, within, &rows, Some(0))
        });
        assert_eq!(clicked, Some(1));
    }

    #[test]
    fn a_number_shows_its_unit_dim_after_it() {
        let r = Rect::new(0.0, 0.0, 120.0, 22.0);
        let (lines, accent, dim) = drawn((300.0, 300.0), false, |ui| {
            field_unit(ui, r, "175", "yd", true, true, true, false);
            let mut text = "30".to_owned();
            let mut focus = 0;
            let e = Entry::figures().with_unit("%");
            entry(ui, "heal", r, &mut text, &mut focus, 3, e);
            let (a, d) = (
                ui.style(Face::Dash10, ui.t.accent, 0.0).colour,
                ui.style(Face::Narrow10, ui.t.dim, 0.0).colour,
            );
            (ui.queued(), a, d)
        });
        let colour = |w: &str| lines.iter().find(|l| l.0 == w).map(|l| l.1);
        assert_eq!(colour("175"), Some(accent));
        assert_eq!(colour("yd"), Some(dim));
        assert_eq!(colour("30"), Some(accent));
        assert_eq!(colour("%"), Some(dim));
        // No unit, no second line.
        let lines = drawn((300.0, 300.0), false, |ui| {
            field(ui, r, "175", true, true, true, false);
            ui.queued()
        });
        assert_eq!(lines.len(), 1);
    }

    #[test]
    fn an_unticked_box_has_an_edge_stronger_than_the_line() {
        let t = Theme::pyreal(0xFFFF_FFFF, 0xFFC8_C4BA);
        let far = |c: Argb| {
            (0..3)
                .map(|i| ((c >> (8 * i)) & 0xFF).abs_diff((t.bg >> (8 * i)) & 0xFF))
                .sum::<u32>()
        };
        let rim = unticked_rim(t, false, true);
        assert!(far(rim) > far(t.line), "{rim:08X} against {:08X}", t.line);
        assert_eq!(unticked_rim(t, true, true), t.accent);
        assert_eq!(unticked_rim(t, true, false), t.line);
    }

    #[test]
    fn a_dropdown_is_lit_while_its_list_is_open() {
        let t = Theme::pyreal(0xFFFF_FFFF, 0xFFC8_C4BA);
        assert_eq!(drop_rim(t, Look::Lit, false), t.accent);
        assert_eq!(drop_rim(t, Look::Plain, false), t.line);
        let hover = drop_rim(t, Look::Plain, true);
        assert!(
            hover != t.line && hover != t.accent,
            "half lit under the pointer"
        );
        assert_eq!(drop_rim(t, Look::Off("No."), true), t.line);
        // Lit, it still takes the click that closes it.
        assert!(drawn((20.0, 20.0), true, |ui| dropdown(
            ui,
            "kind",
            KEY,
            "Weapon",
            Look::Lit
        )));
    }

    #[test]
    fn a_dropdown_with_nothing_chosen_shows_its_hint_faint() {
        let (lines, faint, accent) = drawn((300.0, 300.0), false, |ui| {
            dropdown_hint(ui, "profile", KEY, None, "Choose a profile", Look::Plain);
            dropdown_hint(ui, "file", KEY, Some("Mine.utl"), "(none)", Look::Plain);
            let t = ui.t;
            let f = ui.style(Face::Narrow11, t.faint, 0.0).colour;
            let a = ui.style(Face::Narrow11, t.accent, 0.0).colour;
            (ui.queued(), f, a)
        });
        assert_eq!(lines[0].1, faint, "{lines:?}");
        assert_eq!(lines[1], ("Mine.utl".to_owned(), accent));
        // It still opens.
        assert!(drawn((20.0, 20.0), true, |ui| dropdown_hint(
            ui,
            "profile",
            KEY,
            None,
            "Choose a profile",
            Look::Plain
        )));
    }

    #[test]
    fn a_cell_dropdown_has_no_ground_and_an_edge_only_under_the_pointer() {
        let away = drawn((300.0, 300.0), false, |ui| {
            let before = ui.p.list.quads.len();
            cell_dropdown(ui, "pet", KEY, "Fire", true, Look::Plain);
            ui.p.list.quads.len() - before
        });
        let over = drawn((20.0, 20.0), false, |ui| {
            let before = ui.p.list.quads.len();
            cell_dropdown(ui, "pet", KEY, "Fire", true, Look::Plain);
            ui.p.list.quads.len() - before
        });
        let boxed = drawn((300.0, 300.0), false, |ui| {
            let before = ui.p.list.quads.len();
            dropdown(ui, "pet", KEY, "Fire", Look::Plain);
            ui.p.list.quads.len() - before
        });
        assert!(away < over, "{away} then {over} under the pointer");
        assert!(away < boxed, "{away} against a boxed {boxed}");
        assert!(drawn((20.0, 20.0), true, |ui| cell_dropdown(
            ui,
            "pet",
            KEY,
            "Fire",
            false,
            Look::Plain
        )));
    }

    #[test]
    fn a_table_row_lifts_under_the_pointer() {
        let r = Rect::new(0.0, 0.0, 200.0, 20.0);
        let ground = |at: (f32, f32), i: usize, mark: RowMark| {
            drawn(at, false, |ui| {
                let before = ui.p.list.quads.len();
                table_row(ui, r, i, mark);
                ui.p.list.quads[before..].first().map(|q| q.colour)
            })
        };
        let away = (300.0, 300.0);
        assert_eq!(ground(away, 0, RowMark::default()), None);
        assert!(ground((50.0, 10.0), 0, RowMark::default()).is_some());
        for (i, mark) in [
            (1, RowMark::default()),
            (
                0,
                RowMark {
                    selected: true,
                    active: false,
                },
            ),
        ] {
            assert_ne!(ground(away, i, mark), ground((50.0, 10.0), i, mark));
        }
    }

    #[test]
    fn a_whole_pixel_rect_stays_whole() {
        let r = snapped(Rect::new(10.4, 20.6, 30.2, 9.7));
        assert_eq!((r.x, r.y, r.w, r.h), (10.0, 21.0, 31.0, 9.0));
    }

    #[test]
    fn a_label_is_shown_in_capitals() {
        assert_eq!(caps("Run once"), "RUN ONCE");
    }
}
