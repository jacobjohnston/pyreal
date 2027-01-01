//! The panel itself, top to bottom as RynthAi's `InstrumentDashboard` draws it: the header (RYNTH,
//! the run's light and word, the bars' buttons, lock, options and minimize), the activity line, the
//! controls (RUN / STOP, the five feature keys, sorting's key, Force rebuff), the launchers, the
//! footer, and the vitals' and the target's bars.
//!
//! Every measure is RynthAi's, in its pixels at the panel's size ([`Ui::px`]).

use pyreal_ui_kit::draw::{Argb, Rect};
use pyreal_ui_kit::paint::TextStyle;
use pyreal_ui_kit::vector::{Op, Recolour};

use crate::glyphs::Glyph;
use crate::icons::{
    self, buff_halo, combat_crossed, loot_chest, meta_states, mix, nav_trail, sort_grid, Canvas, Pt,
};
use crate::interface::{
    Drawer, Key, Masked, NavKind, Output, Popup, Prefs, Request, Run, Setting, Stance, State,
    Switch, Target, View, Window,
};
use crate::theme::{fixed, Theme};
use crate::ui::{rect, Face, Ui};

pub const PAD_X: f32 = 8.0;
pub const PAD_TOP: f32 = 7.0;
pub const PAD_BOTTOM: f32 = 8.0;
pub const RADIUS: f32 = 4.0;
pub const ROW_H: f32 = 20.0;
pub const GAP: f32 = 6.0;
pub const READOUT_H: f32 = 20.0;
pub const CTL_H: f32 = 30.0;
pub const RUN_W: f32 = 56.0;
pub const KEY_W: f32 = 27.0;
pub const KEY_GAP: f32 = 2.0;
pub const FR_W: f32 = 30.0;
pub const TRAY_H: f32 = 24.0;
pub const FOOT_H: f32 = 12.0;
pub const CHIP: f32 = 18.0;
pub const CHIP_GAP: f32 = 1.0;
/// A vital's row, the gap to the next, its label's room, its numbers', and the gaps between.
pub const VITAL_H: f32 = 12.0;
pub const VITAL_GAP: f32 = 3.0;
pub const VITAL_LABEL_W: f32 = 16.0;
pub const VITAL_NUMBER_W: f32 = 62.0;
pub const VITAL_COL_GAP: f32 = 7.0;
/// The vitals' bars and the target's segments, how many of those, and the target's name's row.
pub const BAR_H: f32 = 6.0;
pub const SEGMENTS: u8 = 15;
pub const TARGET_H: f32 = 13.0;
/// The panel's width: the controls' row at RynthAi's measures, with the sorting key.
pub const WIDTH: f32 =
    2.0 * PAD_X + RUN_W + 2.0 * GAP + 6.0 * KEY_W + 5.0 * KEY_GAP + KEY_GAP + FR_W + 10.0;
/// How long the Meta key's burst lasts when the meta's state changes.
pub const META_FLASH_SECONDS: f64 = 0.8;

/// The pictures the panel keeps, by slot in [`State::pictures`].
pub mod slot {
    pub const DASH: usize = 0;
    pub const LED: usize = 1;
    /// The five feature keys, then sorting's.
    pub const KEYS: usize = 2;
    pub const ACTIVITY: usize = 8;
    pub const DRAWER: [usize; 2] = [9, 10];
    pub const TABS: [usize; 2] = [11, 12];
    pub const POPUP: usize = 13;
    /// The drawers' icons and boxes, over their widgets.
    pub const DRAWER_ART: [usize; 2] = [14, 15];
    pub const POPUP_ART: usize = 16;
    /// The vitals' and the target's bars, which change more often than the panel under them.
    pub const BARS: usize = 17;
    pub const COUNT: usize = 18;
}

/// The features of the five keys, in order.
const KEYS: [Key; 5] = [
    Key::Combat,
    Key::Buffing,
    Key::Navigation,
    Key::Looting,
    Key::Meta,
];

/// Each key's name and what its right-click opens.
const SUBSYSTEMS: [(&str, &str); 5] = [
    (
        "Combat",
        "the Monsters window (weapons, spells and rules per monster)",
    ),
    ("Buffing", "the Settings window on its Buffing tab"),
    ("Navigation", "the Navigation window (routes)"),
    ("Looting", "the Loot Editor on the loot profile in use"),
    ("Meta (the macro rules)", "the Meta window"),
];

/// The activities the line and the keys know, by the activity with the turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    Combat,
    Looting,
    Navigating,
    Buffing,
    Healing,
    RestoringMana,
    RestoringStamina,
    Idle,
    Other,
}

impl Activity {
    /// The activity of the automation's activity `id` (`doing`: what it says it does).
    #[must_use]
    pub fn of(view: &View) -> (Self, String) {
        if !view.run.runs() {
            return (Self::Idle, "Idle".to_owned());
        }
        let Some((id, doing)) = &view.acting else {
            return (Self::Idle, "Idle".to_owned());
        };
        let says = doing.as_deref().unwrap_or("").to_lowercase();
        let a = match id.as_str() {
            "auto-combat" => Self::Combat,
            "auto-loot" => Self::Looting,
            "auto-buff" | "assist-buff" | "buff-others" | "buff-others-own" => Self::Buffing,
            "auto-heal" | "assist-heal" if says.contains("mana") => Self::RestoringMana,
            "auto-heal" | "assist-heal" if says.contains("stamina") => Self::RestoringStamina,
            "auto-heal" | "assist-heal" => Self::Healing,
            "hunt-route" | "hunt-area" | "follow" | "keep-hunting" | "death-recovery"
            | "corpse-recovery" | "escape-hazards" => Self::Navigating,
            _ => Self::Other,
        };
        let word = match a {
            Self::Combat => "Combat",
            Self::Looting => "Looting",
            Self::Navigating => "Navigating",
            Self::Buffing => "Buffing",
            Self::Healing => "Healing",
            Self::RestoringMana => "Restoring mana",
            Self::RestoringStamina => "Restoring stamina",
            Self::Idle => "Idle",
            Self::Other => doing.as_deref().unwrap_or(id.as_str()),
        };
        (a, word.trim_end_matches('.').to_owned())
    }

    /// Its colour and icon on the activity line.
    fn style(self, t: &Theme) -> (Argb, Option<Glyph>) {
        match self {
            Self::Combat => (fixed::HP_TEXT, Some(Glyph::Sword)),
            Self::Looting => (fixed::GOLD, Some(Glyph::Bag)),
            Self::Navigating => (t.text, Some(Glyph::Sneaker)),
            Self::Buffing => (fixed::VIOLET, Some(Glyph::Sparkle)),
            Self::Healing => (fixed::HP_TEXT, Some(Glyph::Heart)),
            Self::RestoringMana => (fixed::MN_TEXT, Some(Glyph::Drop)),
            Self::RestoringStamina => (fixed::ST_TEXT, Some(Glyph::Lightning)),
            Self::Idle => (t.dim, None),
            Self::Other => (t.text, None),
        }
    }
}

/// The panel and its drawers in the window's body.
pub fn frame(
    ui: &mut Ui<'_, '_, '_>,
    body: Rect,
    view: &View,
    state: &mut State,
    out: &mut Output,
) {
    if state.pictures.len() < slot::COUNT {
        state.pictures.resize_with(slot::COUNT, Default::default);
    }
    note_meta_state(view, state, ui.time());
    // The frame rate, eased.
    let dt = ui.ctx.dt;
    if dt > 0.0 {
        let fps = pyreal_ui_kit::narrow(1.0 / dt);
        state.fps = if state.fps <= 0.0 {
            fps
        } else {
            state.fps + (fps - state.fps) * 0.1
        };
    }
    state.fps_wide = state.fps >= if state.fps_wide { 90.0 } else { 99.5 };

    // The drawers slide first. The panel stands where it stood, or aside for a drawer: the
    // window's body was placed for last frame's left drawer, so the panel is drawn that far in,
    // and the window moves by the difference before the next frame, when the body is placed for
    // this one.
    let width = ui.px(WIDTH).round();
    let stood = (body.x + state.dash_left).round();
    state.script_windows = !view.script_windows.is_empty();
    let layout = crate::drawers::layout(ui, state, stood, width);
    out.shift = layout.slide - (layout.dash_left - state.dash_left);
    let origin = (stood + layout.slide, body.y.round());
    state.dash_left = layout.dash_left;

    // The pointer on tabs or a drawer standing over the panel is theirs, not the panel's.
    let mouse = ui.ctx.input.mouse;
    let edge = Rect::new(origin.0, origin.1, width, state.dash_size.1);
    let held = crate::drawers::over_panel(ui, view, state, &layout, edge, mouse)
        .then(|| Masked::hold(ui.ctx.input));

    let mut c = Canvas::new();
    let x0 = origin.0 + ui.px(PAD_X);
    let w = width - 2.0 * ui.px(PAD_X);
    let mut y = origin.1 + ui.px(PAD_TOP);
    let mut keys: Vec<KeyArt> = Vec::new();
    y = header(ui, &mut c, view, state, out, x0, y, w);
    y += ui.px(GAP);
    let (activity, word) = Activity::of(view);
    let mut line_icon = None;
    if state.prefs.show_activity {
        let (ny, icon) = readout(ui, &mut c, view, activity, &word, out, x0, y, w);
        line_icon = icon;
        y = ny;
        y += ui.px(GAP);
    }
    y = controls(ui, &mut c, view, state, activity, out, &mut keys, x0, y, w);
    if !state.prefs.minimized {
        y += ui.px(GAP);
        y = launchers(ui, &mut c, view, state, out, x0, y, w);
        if state.prefs.show_footer {
            y += ui.px(GAP);
            y = footer(ui, view, state, x0, y, w);
        }
    }
    let mut on_top = Canvas::new();
    let mut struck = Vec::new();
    if state.prefs.show_vitals || state.prefs.show_target {
        let at = Across {
            panel: (origin.0, width),
            x0,
            w,
        };
        let prefs = &state.prefs;
        (y, struck) = bars(ui, &mut on_top, view, prefs, out, at, y);
    }
    y += ui.px(PAD_BOTTOM);
    let height = (y - origin.1).ceil();

    // The ground: the window's own, at the player's opacity under the panel, and its hairline.
    let mut ground = Canvas::new();
    let k = ui.k;
    let bg = Theme::a(ui.t.bg, state.prefs.opacity.clamp(0.1, 1.0));
    let (min, max) = (origin, (origin.0 + width, origin.1 + height));
    ground.add_rect_filled(min, max, bg, RADIUS * k);
    ground.add_line(
        (min.0 + RADIUS * k, min.1 + 1.5),
        (max.0 - RADIUS * k, min.1 + 1.5),
        Theme::a(fixed::WHITE, 0.05),
        1.0,
    );
    ground.add_rect(min, max, ui.t.line, RADIUS * k, 1.0);
    ground.ops.append(&mut c.ops);
    let dash = Rect::new(origin.0, origin.1, width, height);
    show(ui, state, slot::DASH, &ground.ops, dash);
    show(ui, state, slot::BARS, &on_top.ops, dash);

    // The LED, the keys' icons and the activity line's icon move: each a picture of its own.
    led(ui, state, view, origin);
    for (i, art) in keys.iter().enumerate() {
        draw_key_art(ui, state, view, activity, slot::KEYS + i, art);
    }
    if let Some((at, colour)) = line_icon {
        activity_icon(ui, state, view, activity, at, colour);
    }
    ui.flush_text();
    for r in struck {
        ui.fill(r, ui.t.text);
    }

    // The drawers, then the popup over everything.
    if let Some(m) = held {
        m.give(ui.ctx.input);
    }
    let dash_h = height;
    state.parts = vec![Rect::new(0.0, 0.0, width, height)];
    let drawn = crate::drawers::frame(ui, view, state, out, &layout, dash);
    let tall = dash_h.max(drawn);
    crate::menus::frame(ui, view, state, out);
    ui.flush_text();
    let total_w = layout.dash_left + width + layout.right_extent;
    state.body = Some((total_w / ui.p.scale, tall / ui.p.scale));
    state.dash_size = (width, dash_h);
}

/// Draws the shapes `ops` (in screen pixels) as the panel's picture `slot` over `at`.
pub fn show(ui: &mut Ui<'_, '_, '_>, state: &mut State, slot: usize, ops: &[Op], at: Rect) {
    let x0 = at.x.floor();
    let y0 = at.y.floor();
    let local = translated(ops, (-x0, -y0));
    if let Some(p) = state.pictures.get_mut(slot) {
        draw_picture(ui.p, &ui.t, p, &local, at);
    }
}

/// `pic` drawn from `ops` over `at`, its shapes taking the scheme where the theme does.
fn draw_picture(
    painter: &mut pyreal_ui_kit::paint::Painter<'_>,
    t: &Theme,
    pic: &mut pyreal_ui_kit::vector::Picture,
    ops: &[Op],
    at: Rect,
) {
    let kept = t.scheme_own();
    let how = if t.as_is {
        Recolour::AsIs
    } else {
        Recolour::Keeping(&kept)
    };
    pic.draw_local_as(painter, ops, at, how);
}

/// `ops` moved by `d`.
#[must_use]
pub fn translated(ops: &[Op], d: Pt) -> Vec<Op> {
    let m = |p: Pt| (p.0 + d.0, p.1 + d.1);
    ops.iter()
        .map(|op| match op.clone() {
            Op::Line {
                a,
                b,
                colour,
                width,
            } => Op::Line {
                a: m(a),
                b: m(b),
                colour,
                width,
            },
            Op::Polyline {
                pts,
                closed,
                colour,
                width,
            } => Op::Polyline {
                pts: pts.into_iter().map(m).collect(),
                closed,
                colour,
                width,
            },
            Op::Fill { pts, colour } => Op::Fill {
                pts: pts.into_iter().map(m).collect(),
                colour,
            },
            Op::Disc {
                c,
                r,
                segments,
                colour,
            } => Op::Disc {
                c: m(c),
                r,
                segments,
                colour,
            },
            Op::Ring {
                c,
                r,
                segments,
                colour,
                width,
            } => Op::Ring {
                c: m(c),
                r,
                segments,
                colour,
                width,
            },
            Op::Frame {
                min,
                max,
                rounding,
                colour,
                width,
            } => Op::Frame {
                min: m(min),
                max: m(max),
                rounding,
                colour,
                width,
            },
            Op::Box {
                min,
                max,
                rounding,
                colour,
            } => Op::Box {
                min: m(min),
                max: m(max),
                rounding,
                colour,
            },
        })
        .collect()
}

/// Moves the Meta key's ring on when the meta's state changes (the first state seen moves it
/// not).
fn note_meta_state(view: &View, state: &mut State, now: f64) {
    if state.meta_seen.as_deref() == Some(view.meta_state.as_str()) {
        return;
    }
    if state.meta_seen.is_some() {
        state.meta_node = (state.meta_node + 1) % meta_states::NODES;
        state.meta_flash_at = now;
    } else {
        state.meta_flash_at = -100.0;
    }
    state.meta_seen = Some(view.meta_state.clone());
}

/// How far the Meta key's burst has gone (0..1), or -1 for none.
fn meta_flash(state: &State, now: f64) -> f32 {
    let f = pyreal_ui_kit::narrow((now - state.meta_flash_at) / META_FLASH_SECONDS);
    if (0.0..1.0).contains(&f) {
        f
    } else {
        -1.0
    }
}

// ── Header ────────────────────────────────────────────────────────────

const DRAG_TIP: &str = "Drag to move the dashboard. Right-click for options.";

#[allow(clippy::too_many_arguments)]
fn header(
    ui: &mut Ui<'_, '_, '_>,
    c: &mut Canvas,
    view: &View,
    state: &mut State,
    out: &mut Output,
    x0: f32,
    y: f32,
    w: f32,
) -> f32 {
    let row_h = ui.px(ROW_H);
    let chip = ui.px(CHIP);
    let chip_gap = ui.px(CHIP_GAP);
    // Pop Out stands first while the dashboard can go out, and Dock while it is out.
    let pop_chip = view.pop_out.not.is_none();
    let popped = view.pop_out.on;
    let chips = if pop_chip { 7.0 } else { 6.0 };
    let chips_w = chips * chip + (chips - 1.0) * chip_gap;
    let t = ui.t;

    // The row left of the buttons: its right-click opens the options.
    let drag = Rect::new(x0, y, (w - chips_w - ui.px(4.0)).max(1.0), row_h);
    let hit = ui.hit("header", drag, true);
    if hit.over {
        if state.prefs.locked {
            ui.tip_text("Click the lock to move the dashboard. Right-click for options.");
        } else {
            ui.tip_text(DRAG_TIP);
        }
    }
    if hit.right {
        state.popup = Some((Popup::Options, ui.ctx.input.mouse));
    }
    // A press on it takes hold of the dashboard, unless it is locked: the host moves it.
    if hit.click && !state.prefs.locked {
        out.drag = true;
    }

    // RYNTH: the R in the accent, the rest in the text colour, spaced out.
    let r_style = ui.style(Face::NarrowBold13, t.accent, 0.22);
    let mut x = x0 + ui.text(r_style, x0, y, row_h, "R") + r_style.tracking * ui.p.scale;
    let ynth = ui.style(Face::NarrowBold13, t.text, 0.22);
    x += ui.text(ynth, x, y, row_h, "YNTH");

    // The run's light (drawn as its own picture: it breathes) and its word.
    x += ui.px(10.0);
    let run = view.run.runs();
    let word = ui.style(Face::Narrow10, if run { t.accent } else { t.faint }, 0.14);
    ui.text(
        word,
        x + ui.px(11.0),
        y,
        row_h,
        if run { "RUNNING" } else { "STOPPED" },
    );

    // The buttons: pop out or dock, the target's bar, the vitals', lock, options, minimize, close.
    let mut cx = x0 + w - chips_w;
    let cy = y + (row_h - chip) * 0.5;
    if pop_chip {
        let (id, glyph, tip) = if popped {
            ("dock", Glyph::ArrowSquareIn, "Dock")
        } else {
            ("pop out", Glyph::ArrowSquareOut, "Pop Out")
        };
        if chip_button(ui, c, id, glyph, (cx, cy), t.text, tip, false) {
            out.requests.push(Request::PopOut(!popped));
        }
        cx += chip + chip_gap;
    }
    for (id, glyph, on, tip) in [
        (
            "target bar",
            Glyph::Crosshair,
            state.prefs.show_target,
            [
                "Click to show your target's name and health at the bottom.",
                "Click to hide your target's name and health at the bottom.",
            ],
        ),
        (
            "vitals bars",
            Glyph::Heartbeat,
            state.prefs.show_vitals,
            [
                "Click to show your health, stamina and mana at the bottom.",
                "Click to hide your health, stamina and mana at the bottom.",
            ],
        ),
    ] {
        let fg = if on { t.text } else { t.faint };
        if chip_button(ui, c, id, glyph, (cx, cy), fg, tip[usize::from(on)], false) {
            if id == "target bar" {
                state.prefs.show_target = !on;
            } else {
                state.prefs.show_vitals = !on;
            }
            out.prefs_changed = true;
        }
        cx += chip + chip_gap;
    }
    let locked = state.prefs.locked;
    if chip_button(
        ui,
        c,
        "lock",
        if locked { Glyph::Lock } else { Glyph::LockOpen },
        (cx, cy),
        if locked { t.hi } else { t.text },
        if locked {
            "Locked in place. Click to unlock the dashboard."
        } else {
            "Click to lock the dashboard in place."
        },
        false,
    ) {
        state.prefs.locked = !locked;
        out.prefs_changed = true;
    }
    cx += chip + chip_gap;
    let menu_open = matches!(state.popup, Some((Popup::Options, _)));
    if chip_button(
        ui,
        c,
        "options",
        Glyph::DotsThree,
        (cx, cy),
        t.text,
        if view.unported {
            "Options: opacity, size, Find a Feature."
        } else {
            "Adjust opacity, size, shortcuts and dashboard content."
        },
        menu_open,
    ) {
        state.popup = if menu_open {
            None
        } else {
            Some((Popup::Options, (cx + chip, cy + chip + ui.px(4.0))))
        };
    }
    cx += chip + chip_gap;
    let min = state.prefs.minimized;
    if chip_button(
        ui,
        c,
        "minimize",
        if min {
            Glyph::ArrowsOut
        } else {
            Glyph::ArrowsIn
        },
        (cx, cy),
        t.text,
        if min { "Expand" } else { "Minimize" },
        false,
    ) {
        state.prefs.minimized = !min;
        out.prefs_changed = true;
    }
    cx += chip + chip_gap;
    if chip_button(
        ui,
        c,
        "close",
        Glyph::X,
        (cx, cy),
        t.text,
        "Close the dashboard. Reopen it from RynthSuite in the Character menu.",
        false,
    ) {
        out.close = true;
    }
    // Where the light goes, for its picture.
    state.led_at = (x + ui.px(3.0), y + row_h * 0.5);
    y + row_h
}

/// A quiet header button: an icon that lights on hover. True when clicked.
#[allow(clippy::too_many_arguments)]
pub fn chip_button(
    ui: &mut Ui<'_, '_, '_>,
    c: &mut Canvas,
    name: &str,
    icon: Glyph,
    pos: Pt,
    colour: Argb,
    tip: &str,
    held: bool,
) -> bool {
    let size = ui.px(CHIP);
    let r = Rect::new(pos.0, pos.1, size, size);
    let hit = ui.hit(name, r, true);
    if hit.over {
        ui.tip_text(tip);
    }
    if hit.over || held {
        c.add_rect_filled(pos, (pos.0 + size, pos.1 + size), ui.t.key, ui.px(3.0));
    }
    let fg = if hit.over { ui.t.text } else { colour };
    ui.glyph(c, icon, pos, (size, size), 12.0, fg);
    hit.click
}

fn led(ui: &mut Ui<'_, '_, '_>, state: &mut State, view: &View, _origin: Pt) {
    let at = state.led_at;
    let k = ui.k;
    let mut c = Canvas::new();
    let t = ui.t;
    if view.run.runs() {
        let pulse = 0.55 + 0.45 * icons::sin(icons::clock(ui.time()) * std::f32::consts::TAU / 2.6);
        c.add_circle_filled(at, 5.5 * k, Theme::a(t.accent, 0.10 + 0.12 * pulse), 20);
        c.add_circle_filled(at, 3.0 * k, t.accent, 16);
    } else {
        c.add_circle_filled(at, 3.0 * k, t.inset, 16);
        c.add_circle(at, 3.0 * k, t.line, 16, 1.0);
    }
    let r = 7.0 * k;
    let area = Rect::new(
        (at.0 - r).floor(),
        (at.1 - r).floor(),
        2.0 * r + 2.0,
        2.0 * r + 2.0,
    );
    show(ui, state, slot::LED, &c.ops, area);
}

// ── Activity line ─────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
fn readout(
    ui: &mut Ui<'_, '_, '_>,
    c: &mut Canvas,
    view: &View,
    activity: Activity,
    word: &str,
    out: &mut Output,
    x0: f32,
    y: f32,
    w: f32,
) -> (f32, Option<(Pt, Argb)>) {
    let t = ui.t;
    let h = ui.px(READOUT_H);
    let (min, max) = ((x0, y), (x0 + w, y + h));
    let r = ui.px(3.0);
    c.add_rect_filled(min, max, t.inset, r);
    c.add_line(
        (min.0 + r, min.1 + 1.5),
        (max.0 - r, min.1 + 1.5),
        Theme::a(fixed::BLACK, 0.45),
        1.0,
    );
    c.add_line(
        (min.0 + r, min.1 + 2.5),
        (max.0 - r, min.1 + 2.5),
        Theme::a(fixed::BLACK, 0.18),
        1.0,
    );
    c.add_rect(min, max, mix(t.inset, t.line, 0.75), r, 1.0);
    c.add_line(
        (min.0 + r, max.1 + 0.5),
        (max.0 - r, max.1 + 0.5),
        Theme::a(fixed::WHITE, 0.04),
        1.0,
    );

    let (colour, glyph) = activity.style(&t);
    let mut tx = x0 + ui.px(7.0);
    let clip = rect((min.0 + ui.px(3.0), min.1), (max.0 - ui.px(3.0), max.1));
    let mut icon = None;
    if let Some(g) = glyph {
        let centre = (tx + ui.px(11.0) * 0.5, y + h * 0.5);
        match activity {
            Activity::Buffing | Activity::Combat | Activity::Navigating | Activity::Looting => {
                icon = Some((centre, colour));
            }
            _ => ui.glyph(c, g, (tx, y), (ui.px(11.0), h), 11.0, colour),
        }
        tx += ui.px(11.0) + ui.px(5.0);
    }
    let mono = ui.style(Face::Dash10, colour, 0.06);
    ui.text_clipped(mono, tx, y, h, &word.to_uppercase(), clip);

    // The meta's state on the right: META faint, then the state.
    let state_style = ui.style(Face::Dash10, t.dim, 0.0);
    let state_w = ui.measure(&state_style, &view.meta_state);
    let small = ui.style(Face::Dash9, t.faint, 0.12);
    let label_w = ui.measure(&small, "META");
    let sx = x0 + w - ui.px(7.0) - state_w;
    ui.text_clipped(state_style, sx, y, h, &view.meta_state, clip);
    ui.text_clipped(small, sx - ui.px(5.0) - label_w, y, h, "META", clip);

    let hit = ui.hit("activity", rect(min, max), true);
    if hit.over {
        let mut lines = vec![format!("Meta state: {}", view.meta_state)];
        if !view.run_line.is_empty() {
            lines.insert(0, view.run_line.clone());
        }
        if view.nav_priority {
            lines.push(
                "Boost Nav Priority is on. While following a route, the macro skips combat and looting but continues to buff and heal.".to_owned(),
            );
        }
        lines.push("Click: why it's doing that, in chat.".to_owned());
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        ui.tip(&format!("Bot activity: {word}"), &refs);
    }
    if hit.click {
        out.requests.push(Request::Why);
    }
    (y + h, icon)
}

fn activity_icon(
    ui: &mut Ui<'_, '_, '_>,
    state: &mut State,
    view: &View,
    activity: Activity,
    at: Pt,
    colour: Argb,
) {
    let mut c = Canvas::new();
    let em = ui.px(11.0);
    let local = (em, em);
    let time = ui.time();
    match activity {
        Activity::Buffing => buff_halo::draw(
            &mut c,
            local,
            em,
            colour,
            buff_halo::Look::Casting,
            false,
            time,
        ),
        Activity::Combat => combat_crossed::draw(
            &mut c,
            local,
            em,
            colour,
            combat_crossed::Look::Fighting,
            stance(view.stance),
            false,
            time,
        ),
        Activity::Navigating => nav_trail::draw(
            &mut c,
            local,
            em,
            colour,
            nav_trail::Look::Moving,
            nav_kind(view.nav_kind),
            view.nav_priority,
            false,
            time,
        ),
        _ => loot_chest::draw(
            &mut c,
            local,
            em,
            colour,
            loot_chest::Look::Looting,
            view.loot_priority,
            ui.t.inset,
            false,
            time,
        ),
    }
    // Drawn at the icon's centre less its em, on whole pixels so it is drawn as RynthAi's.
    let (ox, oy) = ((at.0 - em).floor(), (at.1 - em).floor());
    let frac = (at.0 - em - ox, at.1 - em - oy);
    let ops = translated(&c.ops, frac);
    let area = Rect::new(ox, oy, 2.0 * em + 1.0, 2.0 * em + 1.0);
    if let Some(p) = state.pictures.get_mut(slot::ACTIVITY) {
        draw_picture(ui.p, &ui.t, p, &ops, area);
    }
}

fn stance(s: Stance) -> combat_crossed::Stance {
    match s {
        Stance::Melee => combat_crossed::Stance::Melee,
        Stance::Missile => combat_crossed::Stance::Missile,
        Stance::Magic => combat_crossed::Stance::Magic,
    }
}

fn nav_kind(k: NavKind) -> nav_trail::Kind {
    match k {
        NavKind::None => nav_trail::Kind::None,
        NavKind::Circular => nav_trail::Kind::Circular,
        NavKind::Linear => nav_trail::Kind::Linear,
        NavKind::Once => nav_trail::Kind::Once,
        NavKind::Follow => nav_trail::Kind::Follow,
        NavKind::Patrol => nav_trail::Kind::Patrol,
        NavKind::Hunt => nav_trail::Kind::Hunt,
    }
}

// ── Controls ──────────────────────────────────────────────────────────

/// A key whose icon is drawn over the panel: which, where, lit and hot.
#[derive(Debug, Clone, Copy)]
pub struct KeyArt {
    pub key: Key,
    pub at: Rect,
    pub on: bool,
    pub hot: bool,
}

fn switch_of(view: &View, key: Key) -> Switch {
    match key {
        Key::Combat => view.combat.clone(),
        Key::Buffing => view.buffing.clone(),
        Key::Navigation => view.navigation.clone(),
        Key::Looting => view.looting.clone(),
        Key::Meta => view.meta.clone(),
        Key::Sort => view.sort.clone().unwrap_or_default(),
        Key::Hunt => view.hunt.clone(),
        Key::Patrol => view.patrol_start.clone(),
        Key::Camp => view.camp.clone(),
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn controls(
    ui: &mut Ui<'_, '_, '_>,
    c: &mut Canvas,
    view: &View,
    state: &mut State,
    activity: Activity,
    out: &mut Output,
    keys: &mut Vec<KeyArt>,
    x0: f32,
    y: f32,
    w: f32,
) -> f32 {
    let t = ui.t;
    let h = ui.px(CTL_H);
    let r = ui.px(3.0);
    let run = view.run.runs();

    // RUN / STOP.
    let (rp, rs) = ((x0, y), (ui.px(RUN_W), h));
    let usable = view.run_not.is_none();
    let hit = ui.hit("run", Rect::new(rp.0, rp.1, rs.0, rs.1), usable);
    if hit.over {
        match &view.run_not {
            Some(why) => ui.tip(if run { "Running" } else { "Stopped" }, &[why.as_str()]),
            None if run => ui.tip_text("Macro running. Click to stop it."),
            None => ui.tip_text("Macro stopped. Click to start it."),
        }
    }
    if hit.click {
        out.requests.push(Request::Run(!run));
    }
    let hot = hit.over;
    let end = (rp.0 + rs.0, rp.1 + rs.1);
    if run {
        c.add_rect(
            (rp.0 - 1.0, rp.1 - 1.0),
            (end.0 + 1.0, end.1 + 1.0),
            Theme::a(t.accent, 0.12),
            r + 1.0,
            2.0,
        );
        c.add_rect_filled(rp, end, mix(t.bg, t.accent, 0.14), r);
        c.add_line(
            (rp.0 + r, rp.1 + 1.5),
            (end.0 - r, rp.1 + 1.5),
            Theme::a(t.accent, 0.20),
            1.0,
        );
        c.add_rect(
            rp,
            end,
            mix(t.bg, t.accent, if hot { 0.75 } else { 0.55 }),
            r,
            1.0,
        );
    } else {
        c.add_rect_filled(rp, end, t.key, r);
        c.add_line(
            (rp.0 + r, rp.1 + 1.5),
            (end.0 - r, rp.1 + 1.5),
            Theme::a(fixed::WHITE, 0.06),
            1.0,
        );
        c.add_rect(
            rp,
            end,
            if hot {
                mix(t.line, t.accent, 0.4)
            } else {
                t.line
            },
            r,
            1.0,
        );
    }
    {
        let fg = if !usable {
            t.faint
        } else if run {
            t.accent
        } else {
            t.text
        };
        let word = if run { "STOP" } else { "RUN" };
        let bf = ui.style(Face::NarrowBold11, fg, 0.14);
        let glyph = ui.px(9.0);
        let total = glyph + ui.px(6.0) + ui.measure(&bf, word);
        let gx = (rp.0 + (rs.0 - total) * 0.5).round();
        let gy = (rp.1 + (h - glyph) * 0.5).round();
        if run {
            c.add_rect_filled(
                (gx + glyph * 0.15, gy + glyph * 0.15),
                (gx + glyph * 0.85, gy + glyph * 0.85),
                fg,
                ui.px(1.0),
            );
        } else {
            c.add_triangle_filled(
                (gx + glyph * 0.2, gy + glyph * 0.1),
                (gx + glyph * 0.2, gy + glyph * 0.9),
                (gx + glyph * 0.9, gy + glyph * 0.5),
                fg,
            );
        }
        ui.text(bf, gx + glyph + ui.px(6.0), rp.1, h, word);
    }

    // The feature keys; with sorting, its key at the right beside Force rebuff.
    let sort = view.sort.is_some();
    let mut kw = ui.px(KEY_W);
    if sort {
        kw = kw.min(
            ((w - ui.px(RUN_W) - 2.0 * ui.px(GAP) - 5.0 * ui.px(KEY_GAP) - ui.px(FR_W)) / 6.0)
                .floor(),
        );
    }
    let mut kx = x0 + ui.px(RUN_W) + ui.px(GAP);
    for (i, key) in KEYS.into_iter().enumerate() {
        let sw = switch_of(view, key);
        let at = Rect::new(kx, y, kw, h);
        let hit = ui.hit(&format!("key {}", SUBSYSTEMS[i].0), at, true);
        if hit.over {
            key_tip(ui, view, i, &sw);
        }
        if hit.click && sw.not.is_none() {
            out.requests.push(Request::Switch(key, !sw.on));
        }
        if hit.right {
            let window = match key {
                Key::Combat => Some(Window::Monsters),
                Key::Buffing => Some(Window::Buffing),
                Key::Navigation => Some(Window::Routes),
                Key::Looting => Some(Window::LootRules),
                _ => Some(Window::Meta),
            };
            match window {
                Some(w) if view.has(w) => out.requests.push(Request::Toggle(w)),
                // Where the host has no Meta window, the meta is picked in the Loaded files drawer.
                Some(Window::Meta) => crate::drawers::toggle(state, Drawer::Files, out),
                Some(_) => {}
                None => crate::drawers::toggle(state, Drawer::Files, out),
            }
        }
        key_face(ui, c, sw.on, hit.over, at);
        keys.push(KeyArt {
            key,
            at,
            on: sw.on,
            hot: hit.over,
        });
        kx += kw + ui.px(KEY_GAP);
    }
    let keys_end = kx - ui.px(KEY_GAP);

    // Sorting, then Force rebuff, set apart at the right.
    let fp = (x0 + w - ui.px(FR_W), y);
    let fs = (ui.px(FR_W), h);
    let mut group = fp.0;
    if let Some(sw) = &view.sort {
        group = fp.0 - ui.px(KEY_GAP) - kw;
        let at = Rect::new(group, y, kw, h);
        let hit = ui.hit("key Sort", at, true);
        if hit.over {
            let head = if sw.on {
                "Auto-sort (RynthSort) on. Click to turn it off."
            } else {
                "Auto-sort (RynthSort) off. Click to turn it on."
            };
            let mut lines: Vec<&str> = Vec::new();
            if view.sorting {
                lines.push("Moving items now.");
            }
            if let Some(why) = &sw.not {
                lines.push(why);
            }
            lines.push("Right-click: RynthSort's window.");
            ui.tip(head, &lines);
        }
        if hit.click && sw.not.is_none() {
            out.requests.push(Request::Switch(Key::Sort, !sw.on));
        }
        if hit.right && view.has(Window::RynthSort) {
            out.requests.push(Request::Toggle(Window::RynthSort));
        }
        key_face(ui, c, sw.on, hit.over, at);
        keys.push(KeyArt {
            key: Key::Sort,
            at,
            on: sw.on,
            hot: hit.over,
        });
    }
    let lx = (group - ui.px(GAP))
        .max(keys_end + (group - keys_end) * 0.5)
        .round()
        - 0.5;
    c.add_line(
        (lx, y + (h - ui.px(18.0)) * 0.5),
        (lx, y + (h + ui.px(18.0)) * 0.5),
        t.line,
        1.0,
    );
    // Force rebuff, while Buffing is on.
    let at = Rect::new(fp.0, fp.1, fs.0, fs.1);
    let can = view.buffing.on;
    let hit = ui.hit("force rebuff", at, can);
    if hit.over {
        let title = "Rebuff now. Right-click to cancel.";
        if can {
            ui.tip(title, &[]);
        } else {
            ui.tip(title, &[REBUFF_OFF]);
        }
    }
    if hit.click {
        out.requests.push(Request::ForceRebuff(true));
    }
    if hit.right {
        out.requests.push(Request::ForceRebuff(false));
    }
    let end = (fp.0 + fs.0, fp.1 + fs.1);
    c.add_rect_filled(fp, end, t.key, r);
    c.add_line(
        (fp.0 + r, fp.1 + 1.5),
        (end.0 - r, fp.1 + 1.5),
        Theme::a(fixed::WHITE, 0.06),
        1.0,
    );
    c.add_rect(fp, end, t.line, r, 1.0);
    ui.glyph(
        c,
        Glyph::ArrowsClockwise,
        fp,
        fs,
        15.0,
        if !can {
            mix(t.hi, t.bg, 0.55)
        } else if hit.over {
            t.text
        } else {
            t.dim
        },
    );
    let _ = (state, activity);
    y + h
}

/// Force rebuff's tooltip line while Buffing is off.
pub const REBUFF_OFF: &str = "Turn Buffing on first.";

fn key_tip(ui: &mut Ui<'_, '_, '_>, view: &View, i: usize, sw: &Switch) {
    let (name, right) = SUBSYSTEMS[i];
    let head = if sw.on {
        format!("{name} on. Click to turn it off.")
    } else {
        format!("{name} off. Click to turn it on.")
    };
    let mut lines: Vec<String> = Vec::new();
    if let Some(why) = &sw.not {
        lines.push(why.clone());
    }
    if KEYS[i] == Key::Looting && view.loot_priority {
        lines.push(
            "Boost Loot Priority (gold chest) loots each corpse before the next fight.".to_owned(),
        );
    }
    if KEYS[i] == Key::Navigation && view.nav_priority {
        lines.push(
            "Boost Nav Priority (green trail) suspends combat and looting while following a route. Buffing and healing continue."
                .to_owned(),
        );
    }
    if KEYS[i] == Key::Meta {
        lines.push(if view.meta_loaded {
            format!(
                "Current meta state: {}. The ring flashes when the state changes.",
                view.meta_state
            )
        } else {
            "No meta is loaded.".to_owned()
        });
    }
    lines.push(format!("Right-click: {right}."));
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    ui.tip(&head, &refs);
}

/// A key's face: raised when on, flat and dim when off.
fn key_face(ui: &mut Ui<'_, '_, '_>, c: &mut Canvas, on: bool, _hot: bool, at: Rect) {
    let t = ui.t;
    let r = ui.px(3.0);
    let (pos, end) = ((at.x, at.y), (at.right(), at.bottom()));
    if on {
        c.add_rect_filled(pos, end, t.key, r);
        c.add_line(
            (pos.0 + r, pos.1 + 1.5),
            (end.0 - r, pos.1 + 1.5),
            Theme::a(fixed::WHITE, 0.06),
            1.0,
        );
        c.add_rect(pos, end, t.line, r, 1.0);
    } else {
        c.add_rect(pos, end, mix(t.bg, t.line, 0.55), r, 1.0);
    }
}

/// A key's icon and LED, its own picture: it moves while its feature works.
fn draw_key_art(
    ui: &mut Ui<'_, '_, '_>,
    state: &mut State,
    view: &View,
    activity: Activity,
    slot: usize,
    art: &KeyArt,
) {
    let t = ui.t;
    let k = ui.k;
    let mut c = Canvas::new();
    let ox = art.at.x.floor();
    let oy = art.at.y.floor();
    let centre = (
        art.at.x - ox + art.at.w * 0.5,
        art.at.y - oy + art.at.h * 0.5,
    );
    let fg = if art.on || art.hot { t.text } else { t.faint };
    let em = 15.0 * k;
    let time = ui.time();
    let on = art.on;
    match art.key {
        Key::Buffing => {
            let look = if !on {
                buff_halo::Look::Off
            } else if activity == Activity::Buffing {
                buff_halo::Look::Casting
            } else {
                buff_halo::Look::On
            };
            buff_halo::draw(&mut c, centre, em, fg, look, true, time);
        }
        Key::Combat => {
            let look = if !on {
                combat_crossed::Look::Off
            } else if activity == Activity::Combat {
                combat_crossed::Look::Fighting
            } else {
                combat_crossed::Look::On
            };
            combat_crossed::draw(
                &mut c,
                centre,
                em,
                fg,
                look,
                stance(view.stance),
                true,
                time,
            );
        }
        Key::Navigation => {
            let look = if !on {
                nav_trail::Look::Off
            } else if activity == Activity::Navigating {
                nav_trail::Look::Moving
            } else {
                nav_trail::Look::On
            };
            nav_trail::draw(
                &mut c,
                centre,
                em,
                fg,
                look,
                nav_kind(view.nav_kind),
                view.nav_priority,
                true,
                time,
            );
        }
        Key::Looting => {
            let look = if !on {
                loot_chest::Look::Off
            } else if activity == Activity::Looting {
                loot_chest::Look::Looting
            } else {
                loot_chest::Look::On
            };
            loot_chest::draw(
                &mut c,
                centre,
                em,
                fg,
                look,
                view.loot_priority,
                t.key,
                true,
                time,
            );
        }
        Key::Meta => {
            let look = if !on {
                meta_states::Look::Off
            } else if !view.meta_loaded {
                meta_states::Look::Empty
            } else if view.run.runs() {
                meta_states::Look::Running
            } else {
                meta_states::Look::On
            };
            let flash = meta_flash(state, time);
            meta_states::draw(
                &mut c,
                centre,
                em,
                fg,
                look,
                state.meta_node,
                flash,
                t.key,
                true,
                time,
            );
        }
        _ => {
            let look = if view.sorting {
                sort_grid::Look::Sorting
            } else if on {
                sort_grid::Look::On
            } else {
                sort_grid::Look::Off
            };
            sort_grid::draw(&mut c, centre, em, fg, look, true, time);
        }
    }
    // The LED, top right.
    let led = (art.at.x - ox + art.at.w - 6.0 * k, art.at.y - oy + 6.0 * k);
    if on {
        c.add_circle_filled(led, 4.0 * k, Theme::a(t.accent, 0.28), 12);
        c.add_circle_filled(led, 2.0 * k, t.accent, 12);
    } else {
        c.add_circle_filled(led, 2.0 * k, t.inset, 12);
        c.add_circle(led, 2.0 * k, t.line, 12, 1.0);
    }
    // The icons reach past their keys a little (the glows, the sparks): room round them.
    let m = (6.0 * k).ceil();
    let ops = translated(&c.ops, (m, m));
    let area = Rect::new(
        ox - m,
        oy - m,
        art.at.w + 2.0 * m + 1.0,
        art.at.h + 2.0 * m + 1.0,
    );
    if let Some(p) = state.pictures.get_mut(slot) {
        draw_picture(ui.p, &ui.t, p, &ops, area);
    }
}

// ── Launchers ─────────────────────────────────────────────────────────

/// A launcher: its icon, label and tooltip.
struct Launcher {
    icon: Glyph,
    label: &'static str,
    tip: &'static str,
}

const LAUNCHERS: [Launcher; 10] = [
    Launcher {
        icon: Glyph::FileCode,
        label: "Lua",
        tip: "Lua scripts",
    },
    Launcher {
        icon: Glyph::Skull,
        label: "Monsters",
        tip: "Monsters: weapons, spells and rules per monster",
    },
    Launcher {
        icon: Glyph::Gear,
        label: "Settings",
        tip: "Left- or right-click to open Settings.",
    },
    Launcher {
        icon: Glyph::MapPin,
        label: "Map",
        tip: "Show the Dungeon Map while in a dungeon. Right-click for the Dungeon Atlas, with the map of any dungeon.",
    },
    Launcher {
        icon: Glyph::Globe,
        label: "World",
        tip: "Show your location, route and points of interest on the map of Dereth.",
    },
    Launcher {
        icon: Glyph::Backpack,
        label: "Items",
        tip: "Items",
    },
    Launcher {
        icon: Glyph::Pin,
        label: "Camp",
        tip: "Click to start or stop camping here. Camp takes a free spot in this dungeon, walks there once and holds it. Right-click for its spots and how far it fights and loots.",
    },
    Launcher {
        icon: Glyph::Footprints,
        label: "Patrol",
        tip: "Click to start or stop Dungeon Patrol. Right-click for settings and routes.",
    },
    Launcher {
        icon: Glyph::Crosshair,
        label: "Hunt",
        tip: "Start or stop Outdoor Hunt at your current location. In a dungeon, this controls Dungeon Patrol instead. Right-click to adjust the search and roaming distances.",
    },
    Launcher {
        icon: Glyph::User,
        label: "Char",
        tip: "Click to open RynthOracle on your character. Right-click for all character panels.",
    },
];

/// The window a launcher opens, where it opens one.
const fn launcher_window(label: &str) -> Option<Window> {
    match label.as_bytes() {
        b"Lua" => Some(Window::Lua),
        b"Monsters" => Some(Window::Monsters),
        b"Settings" => Some(Window::Settings),
        b"Map" => Some(Window::DungeonMap),
        b"World" => Some(Window::WorldMap),
        b"Items" => Some(Window::Items),
        b"Char" => Some(Window::Character),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn launchers(
    ui: &mut Ui<'_, '_, '_>,
    c: &mut Canvas,
    view: &View,
    state: &mut State,
    out: &mut Output,
    x0: f32,
    y: f32,
    w: f32,
) -> f32 {
    let t = ui.t;
    let h = ui.px(TRAY_H);
    let r = ui.px(3.0);
    let world = view.has(Window::WorldMap);
    let shown: Vec<&Launcher> = LAUNCHERS
        .iter()
        .filter(|l| world || l.label != "World")
        .collect();
    #[allow(clippy::cast_precision_loss)]
    // LINT-OK: ten at most.
    let n = shown.len() as f32;
    let bw = w / n;
    let labels = bw >= ui.px(68.0);
    let mut slot = 0.0;
    for l in shown {
        let bx = (x0 + slot * bw).round();
        let ex = (x0 + (slot + 1.0) * bw).round();
        let (p, s) = ((bx, y), (ex - bx, h));
        let window = launcher_window(l.label);
        let (lit, usable, why) = match l.label {
            "Patrol" => (
                view.patrol_start.on
                    || state.prefs.left == Some(Drawer::Patrol)
                    || state.prefs.right == Some(Drawer::Patrol),
                view.patrol_start.not.is_none(),
                view.patrol_start.not.clone(),
            ),
            "Hunt" => (view.hunt.on, view.hunt.not.is_none(), view.hunt.not.clone()),
            "Camp" => (view.camp.on, view.camp.not.is_none(), view.camp.not.clone()),
            _ => {
                let w = window.unwrap_or(Window::Settings);
                (
                    view.is_open(w) || (l.label == "Char" && view.is_open(Window::Character)),
                    view.has(w),
                    (!view.has(w)).then(|| "Not in Pyreal yet.".to_owned()),
                )
            }
        };
        let at = Rect::new(p.0, p.1, s.0, s.1);
        // A right-click still works on a greyed launcher where it opens something of its own.
        let hit = ui.hit(&format!("launcher {}", l.label), at, true);
        if hit.over {
            let (head, rest) = l.tip.split_once('\n').unwrap_or((l.tip, ""));
            let mut lines: Vec<&str> = vec![rest];
            lines.retain(|l| !l.is_empty());
            if let Some(why) = &why {
                lines.push(why);
            }
            ui.tip(head, &lines);
        }
        if hit.click && usable {
            match l.label {
                "Patrol" => out
                    .requests
                    .push(Request::Switch(Key::Patrol, !view.patrol_start.on)),
                "Hunt" => out.requests.push(Request::Switch(Key::Hunt, !view.hunt.on)),
                "Camp" => out.requests.push(Request::Switch(Key::Camp, !view.camp.on)),
                _ => {
                    if let Some(w) = window {
                        out.requests.push(Request::Toggle(w));
                    }
                }
            }
        }
        if hit.right {
            match l.label {
                "Patrol" => crate::drawers::toggle(state, Drawer::Patrol, out),
                "Char" => state.popup = Some((Popup::Char, ui.ctx.input.mouse)),
                // RynthAi's Outdoor Hunt window (a second right-click closes it).
                "Hunt" => state.popup = Some((Popup::Hunt, ui.ctx.input.mouse)),
                "Camp" if view.has(Window::Camp) => {
                    out.requests.push(Request::Toggle(Window::Camp));
                }
                "Map" if view.has(Window::DungeonAtlas) => {
                    out.requests.push(Request::Toggle(Window::DungeonAtlas));
                }
                // Settings opens on either button, as the rest of the panel's windows do.
                "Settings" if usable => out.requests.push(Request::Toggle(Window::Settings)),
                _ => {}
            }
        }
        let first = slot == 0.0;
        let last = (slot + 1.0 - n).abs() < 0.5;
        if hit.over || lit {
            let fill = Rect::new(bx, y, ex - bx, h);
            let cut_l = if first { 0.0 } else { r };
            let cut_r = if last { 0.0 } else { r };
            // Rounded only at the tray's own ends: the inner corners squared by a plain fill.
            c.add_rect_filled((fill.x, fill.y), (fill.right(), fill.bottom()), t.key, r);
            if cut_l > 0.0 {
                c.add_rect_filled((bx, y), (bx + r, y + h), t.key, 0.0);
            }
            if cut_r > 0.0 {
                c.add_rect_filled((ex - r, y), (ex, y + h), t.key, 0.0);
            }
        }
        if !first {
            c.add_line(
                (bx + 0.5 - 0.5, y + 1.0),
                (bx + 0.5 - 0.5, y + h - 1.0),
                t.line,
                1.0,
            );
        }
        let fg = if usable { t.text } else { t.faint };
        if labels {
            let lf = ui.style(Face::Narrow10, fg, 0.0);
            let icon_box = ui.px(16.0);
            let lw = ui.measure(&lf, l.label);
            let cx = (bx + (s.0 - (icon_box + ui.px(4.0) + lw)) * 0.5).round();
            ui.glyph(c, l.icon, (cx, y), (icon_box, h), 14.0, fg);
            ui.text(lf, cx + icon_box + ui.px(4.0), y, h, l.label);
        } else {
            ui.glyph(c, l.icon, p, s, 14.0, fg);
        }
        if lit {
            c.add_rect_filled(
                (bx + s.0 * 0.5 - ui.px(5.0), y + h - ui.px(4.0)),
                (bx + s.0 * 0.5 + ui.px(5.0), y + h - ui.px(2.0)),
                t.accent,
                ui.px(1.0),
            );
        }
        slot += 1.0;
    }
    c.add_rect((x0, y), (x0 + w, y + h), t.line, r, 1.0);
    y + h
}

// ── Footer ────────────────────────────────────────────────────────────

/// A span as RynthAi's footer writes it: h:mm:ss, or m:ss under an hour.
#[must_use]
pub fn clock(seconds: f64) -> String {
    let s = pyreal_primitives::num::to_i64_f64(seconds.max(0.0).floor());
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h >= 1 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn footer(ui: &mut Ui<'_, '_, '_>, view: &View, state: &State, x0: f32, y: f32, w: f32) -> f32 {
    let t = ui.t;
    let h = ui.px(FOOT_H);
    let fps = pyreal_primitives::num::to_i32(state.fps.round()).min(999);
    let fps_text = if fps > 0 {
        format!("{fps} FPS")
    } else {
        "- FPS".to_owned()
    };
    let fps_col = if fps <= 0 {
        t.faint
    } else if fps >= 45 {
        fixed::ST_TEXT
    } else if fps >= 25 {
        fixed::GOLD
    } else {
        fixed::HP_TEXT
    };
    let f = ui.style(Face::Dash9, fps_col, 0.0);
    ui.text(f, x0, y, h, &fps_text);
    // What fits is decided from each figure's room at its widest digits, not its width this
    // frame, so nothing comes and goes as the frame rate and the seconds change.
    let fps_room = figure_w(ui, &f, if state.fps_wide { "000 FPS" } else { "00 FPS" });

    // Uptime, right: BOT 1:42:07 · CLI 3:10:44 (labels faint, the times dim).
    let now = ui.time();
    let bot = view
        .run_since
        .map_or_else(|| "0:00".to_owned(), |s| clock(now - s));
    let cli = clock(now - view.client_since);
    let faint = ui.style(Face::Dash9, t.faint, 0.0);
    let dim = ui.style(Face::Dash9, t.dim, 0.0);
    let parts = [
        ("BOT ", faint),
        (bot.as_str(), dim),
        (" \u{b7} CLI ", faint),
        (cli.as_str(), dim),
    ];
    let rooms = parts.map(|(s, st)| figure_w(ui, &st, s));
    let up_w: f32 = rooms.iter().sum();
    let mut ux = (x0 + w - up_w).round();
    let left_end = x0 + fps_room + ui.px(8.0);
    if ux > left_end {
        // Each part at the start of its room, so the labels stay put as the times count.
        let mut cx = ux;
        for ((s, st), room) in parts.into_iter().zip(rooms) {
            ui.text(st, cx, y, h, s);
            cx += room;
        }
    } else {
        ux = x0 + w;
    }
    // The version between them, or its number alone when it's short of room: centred on the
    // panel when there's room, else in the gap.
    let right = ux - ui.px(8.0);
    let short = view.version.rsplit_once(' ').map(|(_, n)| format!("v{n}"));
    let fits = [Some(view.version.clone()), short]
        .into_iter()
        .flatten()
        .filter(|v| !v.is_empty())
        .map(|v| (ui.measure(&faint, &v), v))
        .find(|(vw, _)| right - left_end >= *vw);
    if let Some((vw, v)) = fits {
        let mut vx = x0 + (w - vw) * 0.5;
        if vx < left_end || vx + vw > right {
            vx = left_end + (right - left_end - vw) * 0.5;
        }
        ui.text(faint, vx.round(), y, h, &v);
    }
    y + h
}

/// How wide `text` is in `style` with each digit as its widest digit.
fn figure_w(ui: &Ui<'_, '_, '_>, style: &TextStyle, text: &str) -> f32 {
    let widest = ('0'..='9')
        .map(|d| (ui.measure(style, d.encode_utf8(&mut [0; 4])), d))
        .fold((0.0, '0'), |a, b| if b.0 > a.0 { b } else { a })
        .1;
    let wide: String = text
        .chars()
        .map(|c| if c.is_ascii_digit() { widest } else { c })
        .collect();
    ui.measure(style, &wide)
}

// ── Bars: the vitals, then the target ─────────────────────────────────

/// The vitals' rows: each label, its control's name, its bar's colour, and its switch.
const VITALS: [(&str, &str, Argb, Setting); 3] = [
    ("HP", "vital health", fixed::HP, Setting::ReplenishHealth),
    ("ST", "vital stamina", fixed::ST, Setting::ReplenishStamina),
    ("MN", "vital mana", fixed::MN, Setting::ReplenishMana),
];

/// Where the bars stand: the panel's left edge and width, and its content's.
#[derive(Clone, Copy)]
struct Across {
    panel: (f32, f32),
    x0: f32,
    w: f32,
}

/// The bars over the panel's bottom edge, under a hairline: where they end, and the lines through
/// the labels of the vitals not replenished, drawn over the text.
fn bars(
    ui: &mut Ui<'_, '_, '_>,
    c: &mut Canvas,
    view: &View,
    prefs: &Prefs,
    out: &mut Output,
    at: Across,
    mut y: f32,
) -> (f32, Vec<Rect>) {
    let mut struck = Vec::new();
    y += ui.px(8.0);
    let (px, pw) = at.panel;
    let line = y.floor() + 0.5;
    c.add_line((px + 1.0, line), (px + pw - 1.0, line), ui.t.line, 1.0);
    y += ui.px(8.0);
    if prefs.show_vitals {
        for i in 0..VITALS.len() {
            if i > 0 {
                y += ui.px(VITAL_GAP);
            }
            y = vital(ui, c, view, out, i, (at.x0, y, at.w), &mut struck);
        }
    }
    if prefs.show_target {
        if prefs.show_vitals {
            y += ui.px(8.0);
        }
        y = target(ui, c, view.target.as_ref(), at.x0, y, at.w);
    }
    (y, struck)
}

/// A vital's row: its label, a bar with quarter ticks, and its numbers. The label is the vital's
/// Replenish switch, and its right-click all three's.
fn vital(
    ui: &mut Ui<'_, '_, '_>,
    c: &mut Canvas,
    view: &View,
    out: &mut Output,
    i: usize,
    (x0, y, w): (f32, f32, f32),
    struck: &mut Vec<Rect>,
) -> f32 {
    let t = ui.t;
    let (label, name, colour, setting) = VITALS[i];
    let (cur, max) = view.vitals[i];
    let h = ui.px(VITAL_H);
    #[allow(clippy::cast_precision_loss)]
    // LINT-OK: a vital.
    let full = if max == 0 {
        0.0
    } else {
        (cur as f32 / max as f32).clamp(0.0, 1.0)
    };
    let low = i == 0 && max > 0 && full < 0.25;
    if low {
        c.add_rect_filled(
            (x0 - ui.px(4.0), y - ui.px(1.0)),
            (x0 + w + ui.px(4.0), y + h + ui.px(1.0)),
            Theme::a(fixed::HP, 0.16),
            ui.px(2.0),
        );
    }

    let replenished = view.setting(setting).map(|v| v > 0.5);
    let held = replenished == Some(false);
    let lf = ui.style(
        Face::Narrow10,
        if held {
            t.faint
        } else if low {
            fixed::HP_LOW
        } else {
            colour
        },
        0.0,
    );
    let lw = ui.text(lf, x0, y, h, label);
    let area = Rect::new(
        x0 - ui.px(2.0),
        y - ui.px(1.0),
        ui.px(VITAL_LABEL_W + 4.0),
        h + ui.px(2.0),
    );
    let hit = ui.hit(name, area, replenished.is_some());
    let all = VITALS.iter().all(|v| view.setting(v.3) == Some(1.0));
    if hit.over {
        vital_tip(ui, setting, replenished, all);
    }
    if hit.click {
        out.requests
            .push(Request::Set(setting, if held { 1.0 } else { 0.0 }));
    }
    if hit.right {
        out.requests.push(Request::Replenish(!all));
    }
    if held {
        let thick = ui.px(1.0).round().max(1.0);
        struck.push(Rect::new(
            x0 - ui.px(1.0),
            (y + (h - thick) * 0.5).round(),
            lw + ui.px(2.0),
            thick,
        ));
    }

    let bx = x0 + ui.px(VITAL_LABEL_W + VITAL_COL_GAP);
    let bw = w - ui.px(VITAL_LABEL_W + VITAL_NUMBER_W + 2.0 * VITAL_COL_GAP);
    let by = (y + (h - ui.px(BAR_H)) * 0.5).round();
    let (min, end) = ((bx, by), (bx + bw, by + ui.px(BAR_H)));
    let r = ui.px(2.0);
    c.add_rect_filled(min, end, t.inset, r);
    if full > 0.0 {
        c.add_rect_filled(min, (bx + bw * full, end.1), colour, r);
    }
    for q in [0.25, 0.5, 0.75] {
        let tx = (bx + bw * q).round() + 0.5;
        c.add_line((tx, min.1), (tx, end.1), Theme::a(fixed::BLACK, 0.5), 1.0);
    }
    c.add_rect(min, end, Theme::a(fixed::BLACK, 0.4), r, 1.0);

    // What it is now bright and its most faint, against the right edge.
    let (now, most) = if max == 0 {
        ("--".to_owned(), "/--".to_owned())
    } else {
        (cur.to_string(), format!("/{max}"))
    };
    let faint = ui.style(Face::Dash10, t.faint, 0.0);
    let bright = ui.style(Face::Dash10, if low { fixed::HP_LOW } else { t.text }, 0.0);
    let mx = x0 + w - ui.measure(&faint, &most);
    ui.text(faint, mx, y, h, &most);
    let nx = mx - ui.measure(&bright, &now);
    ui.text(bright, nx, y, h, &now);
    y + h
}

fn vital_tip(ui: &mut Ui<'_, '_, '_>, setting: Setting, on: Option<bool>, all: bool) {
    let (label, _, tip) = crate::drawers::spec(setting);
    let title = match on {
        Some(true) => format!("{label} is on"),
        Some(false) => format!("{label} is off"),
        None => label.to_owned(),
    };
    let mut lines = vec![tip.to_owned()];
    match on {
        Some(on) => {
            lines.push(format!(
                "Click to turn it {}.",
                if on { "off" } else { "on" }
            ));
            lines.push(format!(
                "Right-click to turn Replenish Vitals {} for health, stamina and mana.",
                if all { "off" } else { "on" }
            ));
        }
        None => lines.push("It is set once a character is in the world.".to_owned()),
    }
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    ui.tip(&title, &lines);
}

/// The target's name and health, then its health in segments. The monster being fought has a
/// sword, a selection a crosshair.
fn target(
    ui: &mut Ui<'_, '_, '_>,
    c: &mut Canvas,
    of: Option<&Target>,
    x0: f32,
    mut y: f32,
    w: f32,
) -> f32 {
    let t = ui.t;
    let health = of.and_then(|o| o.health).map(|h| h.clamp(0.0, 1.0));
    let colour = match health {
        None => t.faint,
        Some(h) if h >= 0.66 => fixed::ST,
        Some(h) if h >= 0.33 => fixed::GOLD,
        Some(_) => fixed::HP,
    };
    let (h, icon) = (ui.px(TARGET_H), ui.px(11.0));
    let (glyph, fg) = if of.is_some_and(|o| o.fought) {
        (Glyph::Sword, fixed::HP_LOW)
    } else {
        (Glyph::Crosshair, t.dim)
    };
    ui.glyph(c, glyph, (x0, y), (icon, h), 11.0, fg);

    let numbers = ui.style(Face::Dash10, colour, 0.0);
    let percent = health.map_or_else(
        || "\u{2014}".to_owned(),
        |h| format!("{}%", pyreal_primitives::num::to_i32((h * 100.0).round())),
    );
    let pw = ui.measure(&numbers, &percent);
    ui.text(numbers, x0 + w - pw, y, h, &percent);
    let nx = x0 + icon + ui.px(5.0);
    let clip = Rect::new(
        nx,
        y - ui.px(2.0),
        (x0 + w - pw - ui.px(8.0) - nx).max(1.0),
        h + ui.px(4.0),
    );
    let name = ui.style(
        Face::Narrow10,
        if of.is_some() { t.text } else { t.faint },
        0.1,
    );
    let words = of.map_or_else(|| "NO TARGET".to_owned(), |o| o.name.to_uppercase());
    ui.text_clipped(name, nx, y, h, &words, clip);
    if ui.measure(&name, &words) > clip.w {
        let row = Rect::new(x0, y, w, h);
        if ui.hit("target", row, true).over {
            ui.tip_text(of.map_or("", |o| o.name.as_str()));
        }
    }
    y += h + ui.px(4.0);

    let gap = ui.px(2.0);
    let n = f32::from(SEGMENTS);
    let sw = (w - gap * (n - 1.0)) / n;
    let end = y + ui.px(BAR_H);
    for i in (0..SEGMENTS).map(f32::from) {
        let x = x0 + i * (sw + gap);
        let (a, b) = ((x.round(), y), ((x + sw).round(), end));
        if health.is_some_and(|h| i / n <= h) {
            c.add_rect_filled(a, b, colour, ui.px(1.0));
        } else {
            c.add_rect_filled(a, b, t.inset, ui.px(1.0));
            c.add_rect(a, b, Theme::a(fixed::WHITE, 0.035), ui.px(1.0), 1.0);
        }
    }
    end
}

/// The run state the light and RUN show, for tests.
#[must_use]
pub const fn runs(run: Run) -> bool {
    run.runs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_footer_clock_reads_as_rynthais() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(65.4), "1:05");
        assert_eq!(clock(3600.0 + 62.0), "1:01:02");
    }

    #[test]
    fn the_activity_comes_from_the_activity_with_the_turn() {
        let mut v = View {
            run: Run::Running,
            acting: Some(("auto-heal".into(), Some("Restoring mana.".into()))),
            ..View::default()
        };
        assert_eq!(
            Activity::of(&v),
            (Activity::RestoringMana, "Restoring mana".into())
        );
        v.acting = Some(("auto-combat".into(), Some("Fighting a drudge.".into())));
        assert_eq!(Activity::of(&v).0, Activity::Combat);
        v.run = Run::Paused;
        assert_eq!(Activity::of(&v).0, Activity::Idle);
    }

    #[test]
    fn the_meta_key_moves_on_and_flashes_when_the_state_changes_but_not_at_first() {
        let mut s = State::default();
        let mut v = View {
            meta_state: "Default".into(),
            ..View::default()
        };
        note_meta_state(&v, &mut s, 10.0);
        assert_eq!(s.meta_node, 0);
        assert!(meta_flash(&s, 10.0) < 0.0);
        v.meta_state = "Hunt".into();
        note_meta_state(&v, &mut s, 20.0);
        assert_eq!(s.meta_node, 1);
        assert!((meta_flash(&s, 20.4) - 0.5).abs() < 1e-3);
        assert!(meta_flash(&s, 21.0) < 0.0);
    }
}
