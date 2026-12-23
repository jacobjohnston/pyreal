//! The Outdoor Hunt window, as RynthAi's (`RynthAiPlugin.OutdoorHunt.cs`, `HuntPanelBody`),
//! opened by a right-click on the Hunt launcher: Start hunting here or Stop hunting, what the hunt
//! is doing, Hunt On Login, Keep Hunting After Death, the Hunt Range and the Hunt Radius, roaming
//! when nothing is in range, and which monster it goes for.
//!
//! A number is typed into its box (a click selects it, Enter or a press elsewhere enters it,
//! Escape leaves it) or dragged on its slider, which runs on RynthAi's logarithmic scale. A
//! setting the host has none of is drawn greyed, and its tooltip says why.

use std::cell::RefCell;

use pyreal_primitives::num::math::{logf, powf};
use pyreal_ui_kit::draw::Rect;
use pyreal_ui_kit::input::vk;
use pyreal_ui_kit::paint::TextStyle;

use crate::dash::{chip_button, show, slot, CHIP};
use crate::drawers::NOT_YET;
use crate::flat::{self, Look};
use crate::glyphs::Glyph;
use crate::icons::Canvas;
use crate::interface::{HuntSet, Key, Output, Request, State, Switch, View};
use crate::theme::Theme;
use crate::ui::{Face, Ui};

/// The window's width, in RynthAi pixels.
pub const WIDTH: f32 = 320.0;
const PAD: f32 = 10.0;
/// A row of a label and its box, a button or a check box.
const ROW: f32 = 26.0;
/// A slider under its row.
const SLIDER_H: f32 = 22.0;
/// The box a number is typed into.
const NUMBER_W: f32 = 76.0;
/// A line of wrapped text.
const LINE_H: f32 = 14.0;
const GAP: f32 = 6.0;
const HEAD_H: f32 = 20.0;

/// The Hunt Range's least and most, yards (RynthAi's `OutdoorHuntRangeMin` and `Max`).
pub const RANGE: (f32, f32) = (10.0, 2000.0);
/// The Hunt Radius's most, yards; 0 is anywhere.
pub const RADIUS_MOST: f32 = 2000.0;

/// Go for's choices: each one's name and what it does, as RynthAi's `HuntPickWords`.
pub const PICKS: [(&str, &str); 3] = [
    ("Nearest", "goes for the nearest monster"),
    (
        "Biggest pack",
        "prioritizes larger groups of monsters, favoring nearby groups unless a more distant group \
         is substantially larger",
    ),
    (
        "Most XP",
        "prioritizes the group with the highest estimated XP based on previous kills, using \
         average XP for unfamiliar monsters",
    ),
];

const RANGE_SAYS: &str =
    "How far it goes for the next monster. It only knows the ones the game has \
     shown you (roughly the landblocks round you), so past a few hundred meters it means all of \
     them.";
const RADIUS_SAYS: &str = "How far from where it started it may roam. Anywhere: no limit.";
const ROAM_TIP: &str = "With no monster in range it walks round the Hunt Radius (the Hunt Range \
     round the start when the radius is Anywhere), and goes for the first monster that comes in \
     range. Off: it waits where it is.";
/// Keep Hunting After Death's tooltip.
pub const AFTER_DEATH_TIP: &str =
    "After a death: rebuff, go back and hunt on. In Pyreal it is Keep Hunting While I Am \
     Away. Travel Back To My Corpse in RynthSuite Settings chooses whether it recovers your \
     items first.";
const FOOTER: &str = "Click a number to type one, then press Enter; or drag its slider.";

/// The Hunt Range's place along its slider, 0 to 1 (logarithmic, as RynthAi's).
#[must_use]
pub fn range_along(v: f32) -> f32 {
    (logf(v.clamp(RANGE.0, RANGE.1) / RANGE.0) / logf(RANGE.1 / RANGE.0)).clamp(0.0, 1.0)
}

/// The Hunt Range at `t` along its slider, whole yards.
#[must_use]
pub fn range_at(t: f32) -> f32 {
    (RANGE.0 * powf(RANGE.1 / RANGE.0, t.clamp(0.0, 1.0)))
        .round()
        .clamp(RANGE.0, RANGE.1)
}

/// The Hunt Radius's place along its slider, 0 (anywhere) to 1.
#[must_use]
pub fn radius_along(v: f32) -> f32 {
    let top = RADIUS_MOST / 10.0 + 1.0;
    (logf(v.clamp(0.0, RADIUS_MOST) / 10.0 + 1.0) / logf(top)).clamp(0.0, 1.0)
}

/// The Hunt Radius at `t` along its slider, whole yards; under one is anywhere (0).
#[must_use]
pub fn radius_at(t: f32) -> f32 {
    let top = RADIUS_MOST / 10.0 + 1.0;
    let v = (10.0 * (powf(top, t.clamp(0.0, 1.0)) - 1.0)).round();
    if v < 1.0 {
        0.0
    } else {
        v.min(RADIUS_MOST)
    }
}

/// The number typed as `text`, within `lo` and `hi`; "anywhere" is 0 where `lo` is. `None` for
/// what is no number.
#[must_use]
pub fn typed(text: &str, lo: f32, hi: f32) -> Option<f32> {
    let t = text.trim();
    let t = t
        .strip_suffix("yd")
        .or_else(|| t.strip_suffix('m'))
        .unwrap_or(t)
        .trim();
    if lo <= 0.0 && (t.eq_ignore_ascii_case("anywhere") || t.is_empty()) {
        return Some(0.0);
    }
    t.replace(',', ".")
        .parse::<f32>()
        .ok()
        .filter(|n| n.is_finite())
        .map(|n| {
            let n = n.round().clamp(lo, hi);
            if lo <= 0.0 && n < 1.0 {
                0.0
            } else {
                n
            }
        })
}

/// `text` broken into lines no wider than `w`, at its spaces.
fn wrap(ui: &Ui<'_, '_, '_>, style: &TextStyle, text: &str, w: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let tried = if line.is_empty() {
            word.to_owned()
        } else {
            format!("{line} {word}")
        };
        if !line.is_empty() && ui.measure(style, &tried) > w {
            lines.push(std::mem::replace(&mut line, word.to_owned()));
        } else {
            line = tried;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Wrapped `text` from `y`; where it ends.
fn said(ui: &mut Ui<'_, '_, '_>, style: TextStyle, text: &str, x0: f32, y: f32, w: f32) -> f32 {
    let h = ui.px(LINE_H);
    let mut y = y;
    for l in wrap(ui, &style, text, w) {
        ui.text(style, x0, y, h, &l);
        y += h;
    }
    y
}

fn said_height(ui: &Ui<'_, '_, '_>, style: &TextStyle, text: &str, w: f32) -> f32 {
    let n = wrap(ui, style, text, w).len();
    f32::from(u16::try_from(n).unwrap_or(u16::MAX)) * ui.px(LINE_H)
}

/// What the window says under its button, and the colour it says it in.
fn status(view: &View) -> (String, bool) {
    let w = &view.hunt_window;
    if !view.hunt.on {
        return ("Off.".to_owned(), false);
    }
    let line = if w.status.trim().is_empty() {
        "Waiting for a monster in range.".to_owned()
    } else {
        w.status.clone()
    };
    (line, true)
}

/// How tall the window is, in screen pixels.
fn height(ui: &Ui<'_, '_, '_>, view: &View, w: f32) -> f32 {
    let t = ui.t;
    let text = ui.style(Face::Narrow10, t.dim, 0.0);
    let (line, on) = status(view);
    let note = view.hunt_window.note.as_deref().filter(|_| on);
    let pick = view.hunt_window.pick.unwrap_or(0).min(PICKS.len() - 1);
    let mut h = ui.px(PAD) + ui.px(HEAD_H) + ui.px(GAP);
    h += ui.px(ROW) + ui.px(GAP);
    h += said_height(ui, &ui.style(Face::Narrow11, t.text, 0.0), &line, w);
    if let Some(n) = note {
        h += said_height(ui, &text, n, w);
    }
    h += ui.px(GAP) + 2.0 * ui.px(ROW) + ui.px(9.0);
    for says in [RANGE_SAYS, RADIUS_SAYS] {
        h += ui.px(ROW) + ui.px(SLIDER_H) + said_height(ui, &text, says, w) + ui.px(GAP);
    }
    h += ui.px(ROW) + ui.px(GAP);
    h += ui.px(18.0) + ui.px(ROW) + ui.px(4.0);
    h += said_height(ui, &text, &format!("It {}.", PICKS[pick].1), w);
    h += ui.px(9.0) + said_height(ui, &text, FOOTER, w) + ui.px(PAD);
    h.ceil()
}

/// Where a box `w` by `h` hangs from `at`, kept inside the screen.
fn place(ui: &Ui<'_, '_, '_>, at: (f32, f32), w: f32, h: f32) -> (f32, f32) {
    let screen = ui.p.screen;
    let x = at.0.min(screen.0 - w).max(0.0).round();
    let y = at.1.min(screen.1 - h).max(0.0).round();
    (x, y)
}

/// The window, hanging from `at`; where it is.
pub fn window(
    ui: &mut Ui<'_, '_, '_>,
    view: &View,
    state: &mut State,
    out: &mut Output,
    at: (f32, f32),
) -> Rect {
    let t = ui.t;
    let full = ui.px(WIDTH);
    let x0 = ui.px(PAD);
    let w = full - 2.0 * x0;
    let h = height(ui, view, w);
    let (x, y) = place(ui, at, full, h);
    let r = Rect::new(x, y, full, h);
    let mut g = Canvas::new();
    ground(ui, &mut g, r);
    show(ui, state, slot::POPUP, &g.ops, r);
    let mut c = Canvas::new();
    let x0 = x + x0;
    let mut y = y + ui.px(PAD);
    y = header(ui, &mut c, state, x0, y, w);
    y += ui.px(GAP);

    // Start hunting here, or Stop hunting.
    let sw = &view.hunt;
    let b = Rect::new(x0, y, w, ui.px(ROW));
    let label = if sw.on {
        "Stop hunting"
    } else {
        "Start hunting here"
    };
    let look = match (&sw.not, sw.on) {
        (Some(_), _) => Look::Off(""),
        (None, true) => Look::Lit,
        (None, false) => Look::Plain,
    };
    if flat::key(ui, "hunt start", b, label, look) {
        out.requests.push(Request::Switch(Key::Hunt, !sw.on));
    }
    if ui.ctx.over_quiet(&b) {
        match &sw.not {
            Some(why) => ui.tip(label, &[why.as_str()]),
            None => ui.tip_text(if sw.on {
                "Stop hunting."
            } else {
                "Hunt from here: walk from monster to monster round obstacles. In a dungeon \
                 it starts Dungeon Patrol."
            }),
        }
    }
    y += ui.px(ROW) + ui.px(GAP);

    // What it is doing.
    let (line, on) = status(view);
    let colour = if on { t.accent } else { t.faint };
    y = said(ui, ui.style(Face::Narrow11, colour, 0.0), &line, x0, y, w);
    let text = ui.style(Face::Narrow10, t.dim, 0.0);
    if let Some(n) = view.hunt_window.note.as_deref().filter(|_| on) {
        y = said(ui, text, n, x0, y, w);
    }
    y += ui.px(GAP);

    // Hunt On Login and Keep Hunting After Death.
    let hw = &view.hunt_window;
    y = check(
        ui,
        out,
        (
            "Hunt On Login",
            "At login, turn on Auto-Combat and hunting outdoors where the character stands. In \
             a dungeon it starts Dungeon Patrol.",
        ),
        &hw.on_login,
        HuntSet::OnLogin,
        x0,
        y,
        w,
    );
    y = check(
        ui,
        out,
        ("Keep Hunting After Death", AFTER_DEATH_TIP),
        &hw.after_death,
        HuntSet::AfterDeath,
        x0,
        y,
        w,
    );
    y = rule(ui, &mut c, x0, y, w);

    // Hunt Range and Hunt Radius.
    y = number(ui, out, Number::Range, hw.range, x0, y, w);
    y = said(ui, text, RANGE_SAYS, x0, y, w) + ui.px(GAP);
    y = number(ui, out, Number::Radius, hw.radius, x0, y, w);
    y = said(ui, text, RADIUS_SAYS, x0, y, w) + ui.px(GAP);

    // Roam when nothing is in range.
    let roam = hw
        .roam
        .map_or_else(|| Switch::not(NOT_YET), |on| Switch { on, not: None });
    y = check(
        ui,
        out,
        ("Roam when nothing is in range", ROAM_TIP),
        &roam,
        HuntSet::Roam,
        x0,
        y,
        w,
    );
    y += ui.px(GAP);

    // Go for.
    let bold = ui.style(Face::Narrow11, t.text, 0.0);
    ui.text(bold, x0, y, ui.px(18.0), "Go for");
    y += ui.px(18.0);
    let pick = hw.pick.map(|p| p.min(PICKS.len() - 1));
    let strip = Rect::new(x0, y, w, ui.px(ROW));
    let names = PICKS.map(|(name, _)| name);
    let why = pick.is_none().then_some("");
    if let Some(i) = flat::segments(ui, "go for", strip, &names, pick, why) {
        out.requests.push(Request::Hunt(HuntSet::Pick(i)));
    }
    // Each choice says what it does; greyed, that it isn't in Pyreal.
    let cell = strip.w / 3.0;
    for (i, (name, does)) in PICKS.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: three choices.
        let (a, b) = (
            (strip.x + cell * i as f32).round(),
            (strip.x + cell * (i + 1) as f32).round(),
        );
        if ui.ctx.over_quiet(&Rect::new(a, strip.y, b - a, strip.h)) {
            let tip = format!("It {does}.");
            match pick {
                Some(_) => ui.tip(name, &[tip.as_str()]),
                None => ui.tip(name, &[tip.as_str(), NOT_YET]),
            }
        }
    }
    y += ui.px(ROW) + ui.px(4.0);
    let does = PICKS[pick.unwrap_or(0)].1;
    y = said(ui, text, &format!("It {does}."), x0, y, w);
    y = rule(ui, &mut c, x0, y, w);
    said(ui, ui.style(Face::Narrow10, t.faint, 0.0), FOOTER, x0, y, w);

    show(ui, state, slot::POPUP_ART, &c.ops, r);
    ui.flush_text();
    r
}

/// The box's ground and frame, as the popups' (a flat fill under the drawn ground hides what
/// lies under the window).
fn ground(ui: &mut Ui<'_, '_, '_>, c: &mut Canvas, r: Rect) {
    let t = ui.t;
    let round = ui.px(4.0).ceil();
    let solid = t.bg | 0xFF00_0000;
    ui.fill(
        Rect::new(r.x + round, r.y + 1.0, r.w - 2.0 * round, r.h - 2.0),
        solid,
    );
    ui.fill(
        Rect::new(r.x + 1.0, r.y + round, r.w - 2.0, r.h - 2.0 * round),
        solid,
    );
    c.add_rect_filled(
        (r.x, r.y),
        (r.right(), r.bottom()),
        Theme::a(t.bg, 0.98),
        ui.px(4.0),
    );
    c.add_rect(
        (r.x, r.y),
        (r.right(), r.bottom()),
        t.accent,
        ui.px(4.0),
        1.0,
    );
}

/// The title and the close button.
fn header(
    ui: &mut Ui<'_, '_, '_>,
    c: &mut Canvas,
    state: &mut State,
    x0: f32,
    y: f32,
    w: f32,
) -> f32 {
    let t = ui.t;
    let h = ui.px(HEAD_H);
    ui.glyph(c, Glyph::Footprints, (x0, y), (ui.px(12.0), h), 12.0, t.dim);
    let mut tf = ui.style(Face::NarrowBold11, t.text, 0.18);
    tf.points *= 10.0 / 11.0;
    tf.tracking *= 10.0 / 11.0;
    ui.text(tf, x0 + ui.px(18.0), y, h, "OUTDOOR HUNT");
    let chip = ui.px(CHIP);
    if chip_button(
        ui,
        c,
        "close hunt",
        Glyph::X,
        (x0 + w - chip, y + (h - chip) * 0.5),
        t.faint,
        "Close the Outdoor Hunt window.",
        false,
    ) {
        state.popup = None;
    }
    y + h
}

/// A line across, under what is above it.
fn rule(ui: &Ui<'_, '_, '_>, c: &mut Canvas, x0: f32, y: f32, w: f32) -> f32 {
    let ly = (y + ui.px(4.0)).round() + 0.5;
    c.add_line((x0, ly), (x0 + w, ly), ui.t.line, 1.0);
    y + ui.px(9.0)
}

/// A check box and its label; greyed, with why, where the host has none.
#[allow(clippy::too_many_arguments)]
fn check(
    ui: &mut Ui<'_, '_, '_>,
    out: &mut Output,
    (label, tip): (&str, &str),
    sw: &Switch,
    ask: fn(bool) -> HuntSet,
    x0: f32,
    y: f32,
    w: f32,
) -> f32 {
    let t = ui.t;
    let h = ui.px(ROW);
    let row = Rect::new(x0, y, w, h);
    let usable = sw.not.is_none();
    // The box and its label, a click on either ticking it.
    let tw = ui.measure(&ui.style(Face::Narrow11, t.text, 0.0), label);
    let boxed = Rect::new(x0, y, (ui.px(23.0) + tw).min(w), h);
    let look = if usable { Look::Plain } else { Look::Off("") };
    if let Some(on) = flat::check(ui, &format!("check {label}"), boxed, label, sw.on, look) {
        out.requests.push(Request::Hunt(ask(on)));
    }
    let side = ui.px(14.0).round();
    let tick = Rect::new(x0, (y + (h - side) / 2.0).round(), side, side);
    ui.note(&format!("field {label}"), tick);
    if ui.ctx.over_quiet(&row) {
        match &sw.not {
            Some(why) => ui.tip(label, &[tip, why.as_str()]),
            None => ui.tip(label, &[tip]),
        }
    }
    y + h
}

/// The two numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Number {
    Range,
    Radius,
}

impl Number {
    /// Its label, its preset's name and value, and its least and most.
    const fn spec(self) -> (&'static str, &'static str, f32, f32, f32) {
        match self {
            Self::Range => ("Hunt Range", "Max", RANGE.1, RANGE.0, RANGE.1),
            Self::Radius => ("Hunt Radius", "Anywhere", 0.0, 0.0, RADIUS_MOST),
        }
    }

    fn shown(self, v: f32) -> String {
        if self == Self::Radius && v < 1.0 {
            "anywhere".to_owned()
        } else {
            format!("{v:.0}")
        }
    }

    /// The unit after the number shown for `v`.
    fn unit(self, v: f32) -> &'static str {
        if self == Self::Radius && v < 1.0 {
            ""
        } else {
            "m"
        }
    }

    fn along(self, v: f32) -> f32 {
        match self {
            Self::Range => range_along(v),
            Self::Radius => radius_along(v),
        }
    }

    fn at(self, t: f32) -> f32 {
        match self {
            Self::Range => range_at(t),
            Self::Radius => radius_at(t),
        }
    }

    fn ask(self, v: f32) -> HuntSet {
        match self {
            Self::Range => HuntSet::Range(v),
            Self::Radius => HuntSet::Radius(v),
        }
    }
}

/// A number on two lines: its label, the box it is typed into and its preset, then its slider
/// the window's width.
#[allow(clippy::too_many_arguments)]
fn number(
    ui: &mut Ui<'_, '_, '_>,
    out: &mut Output,
    n: Number,
    value: Option<f32>,
    x0: f32,
    y: f32,
    w: f32,
) -> f32 {
    let t = ui.t;
    let h = ui.px(ROW);
    let (label, preset, preset_v, lo, hi) = n.spec();
    let usable = value.is_some();
    let lf = ui.style(Face::Narrow11, if usable { t.text } else { t.faint }, 0.0);
    let tw = ui.text(lf, x0, y, h, label);
    let pf = ui.style(Face::Narrow11, t.text, 0.0);
    let pw = (ui.measure(&pf, preset) + ui.px(20.0)).ceil();
    let bw = ui.px(NUMBER_W);
    let preset_r = Rect::new(x0 + w - pw, y + ui.px(1.0), pw, h - ui.px(2.0));
    let field = Rect::new(
        preset_r.x - ui.px(6.0) - bw,
        y + ui.px(1.0),
        bw,
        h - ui.px(2.0),
    );
    let track = Rect::new(x0 + ui.px(6.0), y + h, w - ui.px(12.0), ui.px(SLIDER_H));
    ui.note(&format!("label {label}"), Rect::new(x0, y, tw, h));
    ui.note(&format!("field {label}"), field);
    let Some(v) = value else {
        let hit = ui.hit(
            &format!("setting {label}"),
            Rect::new(x0, y, w, h + track.h),
            false,
        );
        if hit.over {
            ui.tip(label, &[NOT_YET]);
        }
        flat::field(ui, field, "-", true, true, false, false);
        flat::slider(ui, &format!("slider {label}"), track, 0.0, Look::Off(""));
        return y + h + track.h;
    };
    if ui.ctx.over_quiet(&Rect::new(x0, y, w, h + track.h)) {
        let says = match n {
            Number::Range => "How far it goes for the next monster.",
            Number::Radius => "How far from where it started it may roam.",
        };
        ui.tip(label, &[says, "Click the number to type one, or drag."]);
    }
    let mut set = |m: f32| {
        if (m - v).abs() > 0.5 {
            out.requests.push(Request::Hunt(n.ask(m)));
        }
    };
    let shown = (n.shown(v), n.unit(v));
    if let Some(text) = number_box(ui, &format!("field {label}"), n, field, shown) {
        if let Some(m) = typed(&text, lo, hi) {
            set(m);
        }
    }
    if flat::key(
        ui,
        &format!("preset {preset}"),
        preset_r,
        preset,
        Look::Plain,
    ) {
        set(preset_v);
    }
    if let Some(at) = flat::slider(
        ui,
        &format!("setting {label}"),
        track,
        n.along(v),
        Look::Plain,
    ) {
        set(n.at(at));
    }
    y + h + track.h
}

// ── The boxes a number is typed into ─────────────────────────────────

/// A number being typed. Kept here rather than in [`State`]: a running client takes a rebuilt
/// panel only while `State` keeps its shape.
struct Typing {
    of: Number,
    text: String,
    /// What the box showed when it took the keyboard.
    was: String,
    /// The press that gave it the keyboard is still down.
    taking: bool,
    /// The left button was down when the box was last drawn.
    down: bool,
    /// When it was last drawn: one not drawn for a while (the window closed) is forgotten.
    at: f64,
}

/// How long a box may go undrawn and keep what was typed into it, in seconds.
const TYPING_KEPT: f64 = 0.5;

thread_local! {
    static TYPING: RefCell<Vec<Typing>> = const { RefCell::new(Vec::new()) };
}

/// Whether one of the Outdoor Hunt window's number boxes drawn at `now` has the keyboard.
#[must_use]
pub fn typing(now: f64) -> bool {
    TYPING.with(|all| all.borrow().iter().any(|t| t.at >= now))
}

/// A box showing `shown` and its unit that a number can be typed into. A click gives it the keyboard with the
/// number selected, so typing replaces it; Enter or a press anywhere else enters it and Escape
/// leaves it as it was. The text to enter, on the frame it is entered.
fn number_box(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    of: Number,
    r: Rect,
    (shown, unit): (String, &str),
) -> Option<String> {
    let shown = shown.as_str();
    let figures = flat::Entry::figures().with_unit(unit);
    const ID: u32 = 1;
    let now = ui.time();
    let down = ui.ctx.input.down[0];
    let held = TYPING.with(|all| {
        let mut all = all.borrow_mut();
        all.retain(|t| now - t.at < TYPING_KEPT);
        let i = all.iter().position(|t| t.of == of)?;
        Some(all.remove(i))
    });
    let Some(mut typing) = held else {
        let mut text = shown.to_owned();
        let mut focus = 0;
        flat::entry(ui, name, r, &mut text, &mut focus, ID, figures);
        if focus == ID {
            select_all(ui, &text);
            TYPING.with(|all| {
                all.borrow_mut().push(Typing {
                    of,
                    text,
                    was: shown.to_owned(),
                    taking: down,
                    down,
                    at: now,
                });
            });
        }
        return None;
    };
    // A press elsewhere enters it, whatever control took the press.
    let (mx, my) = ui.ctx.input.mouse;
    if down && !typing.down && !r.contains(mx, my) {
        let mut focus = 0;
        flat::entry(ui, name, r, &mut typing.text, &mut focus, ID, figures);
        return (typing.text != typing.was).then_some(typing.text);
    }
    let escaped = ui.ctx.input.keys.contains(&vk::ESCAPE);
    let before = typing.text.clone();
    let mut focus = ID;
    let entered = flat::entry(ui, name, r, &mut typing.text, &mut focus, ID, figures);
    if entered || focus != ID {
        return (!escaped && typing.text != typing.was).then_some(typing.text);
    }
    if typing.taking {
        if typing.text == before {
            select_all(ui, &typing.text);
            typing.taking = down;
        } else {
            typing.taking = false;
        }
    }
    typing.down = down;
    typing.at = now;
    TYPING.with(|all| all.borrow_mut().push(typing));
    None
}

/// Selects the whole of the line that has the keyboard.
fn select_all(ui: &mut Ui<'_, '_, '_>, text: &str) {
    ui.ctx.input.edit.anchor = 0;
    ui.ctx.input.edit.caret = text.chars().count();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sliders_run_on_rynthais_logarithmic_scale_and_come_back_to_their_numbers() {
        assert!((range_at(0.0) - 10.0).abs() < 0.5);
        assert!((range_at(1.0) - 2000.0).abs() < 0.5);
        for v in [10.0, 60.0, 175.0, 192.0, 500.0, 2000.0] {
            assert!((range_at(range_along(v)) - v).abs() <= 1.0, "{v}");
            assert!((radius_at(radius_along(v)) - v).abs() <= 1.0, "{v}");
        }
        // The middle of the range's slider is about 140 yards: the near ones get the room.
        assert!((range_at(0.5) - 141.0).abs() <= 1.0, "{}", range_at(0.5));
        assert!(radius_at(0.0) < 0.5, "the left end is anywhere");
        assert!(radius_along(0.0) < f32::EPSILON);
    }

    #[test]
    fn a_number_typed_is_kept_within_its_bounds_and_anywhere_is_none() {
        assert_eq!(typed("250", RANGE.0, RANGE.1), Some(250.0));
        assert_eq!(typed(" 80 yd ", 0.0, RADIUS_MOST), Some(80.0));
        assert_eq!(typed(" 80 m ", 0.0, RADIUS_MOST), Some(80.0));
        assert_eq!(typed("3", RANGE.0, RANGE.1), Some(10.0));
        assert_eq!(typed("99999", 0.0, RADIUS_MOST), Some(2000.0));
        assert_eq!(typed("anywhere", 0.0, RADIUS_MOST), Some(0.0));
        assert_eq!(typed("0.4", 0.0, RADIUS_MOST), Some(0.0));
        assert_eq!(typed("far", RANGE.0, RANGE.1), None);
        assert_eq!(typed("", RANGE.0, RANGE.1), None);
    }
}
