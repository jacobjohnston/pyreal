//! The drawers on the panel's edges, as RynthAi's `DrawSide` and `DrawerPanel` draw them: a strip
//! of tabs on each edge (Ranges, Loaded files, Patrol and the Mini Remote on the left, Recharge
//! and My settings on the right, each movable to the other edge), and the open drawer of each
//! side sliding out beside its tabs. Recharge is this client's own drawer.
//!
//! RynthAi's Ranges, Patrol and My settings bodies are the Settings panel's rows (RynthCore draws
//! them); here they are RynthSuite's flat sliders, choices and boxes ([`crate::flat`]), in the
//! dashboard's look. A row the host has no setting for is drawn greyed and says so.

use std::cell::RefCell;

use pyreal_ui_kit::draw::{Argb, Rect};
use pyreal_ui_kit::input::vk;

use crate::dash::{chip_button, show, slot, CHIP, RADIUS};
use crate::flat::{self, Look};
use crate::glyphs::Glyph;
use crate::icons::Canvas;
use crate::interface::{
    Drawer, FileKind, FileRow, Key, Output, Popup, Request, Setting, Side, State, View, Window,
};
use crate::theme::{fixed, Theme};
use crate::ui::{Face, Ui};

pub const TAB_W: f32 = 19.0;
pub const TAB_H: f32 = 22.0;
pub const TAB_GAP: f32 = 2.0;
pub const SLIDE_SECONDS: f32 = 0.16;

/// Seconds at rest before the panel standing elsewhere (by more than [`MOVED`] pixels) is the
/// player's doing: a popped-out window has caught up by then.
const SETTLED: f32 = 0.3;
const MOVED: f32 = 2.0;
/// A settings row's height.
pub const ROW: f32 = 24.0;

/// Not in Pyreal yet: the tooltip line of a greyed control.
pub const NOT_YET: &str = "Not in Pyreal yet.";

/// A drawer's icon, title, note and tooltip.
#[must_use]
pub const fn def(d: Drawer) -> (Glyph, &'static str, Option<&'static str>, &'static str) {
    match d {
        Drawer::Ranges => (
            Glyph::Ruler,
            "RANGES",
            Some("meters"),
            "Ranges: monster range, nav point reach and more, and the selected monster.",
        ),
        Drawer::Files => (
            Glyph::Files,
            "LOADED FILES",
            None,
            "Loaded files: the settings profile, nav, loot, meta and buff pickers.",
        ),
        Drawer::Patrol => (
            Glyph::Footprints,
            "PATROL & ROUTES",
            None,
            "Patrol: the Dungeon Patrol settings, this dungeon's hazard cells, recorded hazards and saved routes.",
        ),
        Drawer::Remote => (
            Glyph::SquaresFour,
            "MINI REMOTE",
            None,
            "Mini Remote: session rates, attack target, summon, toggles, bank, rebuff.",
        ),
        Drawer::Recharge => (
            Glyph::Battery,
            "RECHARGE",
            Some("percent"),
            "Recharge: the health, stamina and mana lines in and out of fights, and Replenish Vitals.",
        ),
        Drawer::Pinned => (
            Glyph::Sliders,
            "MY SETTINGS",
            None,
            "Change pinned settings here. Right-click a setting in Settings or click + to pin it.",
        ),
        Drawer::Scripts => (
            Glyph::AppWindow,
            "SCRIPT WINDOWS",
            None,
            "Script windows: show or hide the windows of your running scripts.",
        ),
        Drawer::Report => (
            Glyph::Warning,
            "REPORT",
            None,
            "Open Report a Bug to describe a problem or suggest a feature.",
        ),
    }
}

/// A drawer's width in RynthAi pixels.
#[must_use]
pub const fn width(d: Drawer) -> f32 {
    match d {
        Drawer::Patrol => 290.0,
        Drawer::Ranges => 250.0,
        Drawer::Pinned => 300.0,
        Drawer::Files | Drawer::Scripts => 240.0,
        Drawer::Remote => 216.0,
        // Two columns, so all of it fits under the panel, and the margins and gap between.
        Drawer::Recharge => RECHARGE_W[0] + RECHARGE_W[1] + COLUMN_GAP + 16.0,
        Drawer::Report => 0.0,
    }
}

/// The drawers with a tab now: that of the scripts' windows only while there is one.
fn here(state: &State) -> impl Iterator<Item = Drawer> {
    let scripts = state.script_windows;
    Drawer::ALL
        .into_iter()
        .filter(move |d| scripts || *d != Drawer::Scripts)
}

/// The side `d`'s tab is on now.
#[must_use]
pub fn side_of(state: &State, d: Drawer) -> Side {
    let moved = state.prefs.moved.contains(&d);
    match (d.starts(), moved) {
        (Side::Left, false) | (Side::Right, true) => Side::Left,
        _ => Side::Right,
    }
}

/// Opens `d` (closing the other drawer on its side), or closes it when it is open.
pub fn toggle(state: &mut State, d: Drawer, out: &mut Output) {
    let side = side_of(state, d);
    let open = match side {
        Side::Left => &mut state.prefs.left,
        Side::Right => &mut state.prefs.right,
    };
    *open = if *open == Some(d) { None } else { Some(d) };
    out.prefs_changed = true;
}

/// Moves `d`'s tab to the other edge. Open, it opens there, closing the one open there.
pub fn move_side(state: &mut State, d: Drawer, out: &mut Output) {
    let open = [state.prefs.left, state.prefs.right].contains(&Some(d));
    if state.prefs.left == Some(d) {
        state.prefs.left = None;
    }
    if state.prefs.right == Some(d) {
        state.prefs.right = None;
    }
    if let Some(i) = state.prefs.moved.iter().position(|m| *m == d) {
        state.prefs.moved.remove(i);
    } else {
        state.prefs.moved.push(d);
    }
    if open {
        toggle(state, d, out);
    }
    out.prefs_changed = true;
}

/// Where the drawers put the panel in the window's body this frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct Layout {
    /// The panel's left edge from the body's: the left drawer shown and its tabs.
    pub dash_left: f32,
    /// What stands right of the panel: its tabs and the right drawer shown.
    pub right_extent: f32,
    /// Each side's drawer drawn and how much of it shows (screen pixels).
    pub shown: [(Option<Drawer>, f32); 2],
    /// Each side has tabs.
    pub tabs: [bool; 2],
    /// How far the panel moves this frame to make room for a drawer, or back as it goes in.
    pub slide: f32,
    /// How far each side's tabs, and its drawer beside them, stand in over the panel on a screen
    /// too narrow for them all.
    pub pushed: [f32; 2],
}

const fn index(side: Side) -> usize {
    match side {
        Side::Left => 0,
        Side::Right => 1,
    }
}

/// How far out a slide `t` of the way through is: fast, then slowing.
fn eased(t: f32) -> f32 {
    let u = 1.0 - t;
    1.0 - u * u * u
}

/// Steps the slides on and works out the layout round the panel, `width_px` wide from `left`. With
/// no room for a drawer beside its tabs the panel makes room, moving as the drawer slides, and
/// goes back as it goes in.
pub fn layout(ui: &Ui<'_, '_, '_>, state: &mut State, left: f32, width_px: f32) -> Layout {
    let mut l = Layout::default();
    let step = if ui.ctx.dt > 0.0 {
        pyreal_ui_kit::narrow(ui.ctx.dt) / SLIDE_SECONDS
    } else {
        1.0
    };
    let mut resting = true;
    for side in [Side::Left, Side::Right] {
        let i = index(side);
        l.tabs[i] = here(state).any(|d| side_of(state, d) == side);
        let open = match side {
            Side::Left => state.prefs.left,
            Side::Right => state.prefs.right,
        }
        .filter(|d| side_of(state, *d) == side && here(state).any(|h| h == *d));
        // One moved to the other edge is there now, not sliding in here.
        let gone = state.slide[i].1.is_some_and(|d| side_of(state, d) != side);
        let (t, key) = &mut state.slide[i];
        if gone {
            *key = None;
        }
        if open.is_some() && *key != open {
            *key = open;
            *t = 0.0;
        }
        let was = eased(*t);
        let target = if open.is_some() { 1.0 } else { 0.0 };
        resting &= (*t - target).abs() <= 0.0;
        if *t < target {
            *t = (*t + step).min(target);
        } else if *t > target {
            *t = (*t - step).max(target);
        }
        let ease = eased(*t);
        // The room kept goes from what it was to the drawer's own, so one drawer changed for
        // another doesn't send the panel back between them.
        let full = key.map_or(0.0, width);
        let room = &mut state.room[i];
        *room = if ease >= 1.0 {
            full
        } else if ease > was {
            *room + (full - *room) * (ease - was) / (1.0 - was)
        } else if was > 0.0 {
            *room * ease / was
        } else {
            *room
        };
        if *t <= 0.0 && open.is_none() {
            *key = None;
            *room = 0.0;
        }
        let shown = key.map_or(0.0, |d| (ui.px(width(d)) * ease).round());
        l.shown[i] = (*key, shown);
    }
    let tabs = l.tabs.map(|t| if t { ui.px(TAB_W) } else { 0.0 });
    // The panel as it stands from the screen's left edge.
    if let Some((from, to)) = state.screen {
        let (at, wide) = (left - from, to - from);
        let need = [0, 1].map(|i| tabs[i] + ui.px(state.room[i]).round().max(l.shown[i].1));
        state.rested = if resting {
            state.rested + pyreal_ui_kit::narrow(ui.ctx.dt)
        } else {
            0.0
        };
        let settled = resting && state.rested > SETTLED;
        // Standing elsewhere at rest, it was moved by the player: that is its place now. One in a
        // window of its own may be left across the screen's edge, and its drawers with it.
        if state.home.is_none() || (settled && (at - state.stood).abs() > MOVED) {
            state.home = Some(at);
            state.stood = at;
            state.edges = (
                (at - need[0]).min(0.0),
                (at + width_px + need[1] - wide).max(0.0),
            );
        }
        let (near, far) = if state.own_window {
            (state.edges.0, wide + state.edges.1)
        } else {
            (0.0, wide)
        };
        if !settled {
            let home = state.home.unwrap_or(at);
            let stand = home
                .max(near + need[0])
                .min(far - need[1] - width_px)
                .max(near)
                .round();
            l.slide = stand - state.stood;
            state.stood = stand;
        }
        if !state.own_window && need[0] + width_px + need[1] > wide {
            let at = if settled { at } else { state.stood };
            let room = [at, wide - at - width_px];
            l.pushed = [0, 1].map(|i| (tabs[i] + l.shown[i].1 - room[i]).max(0.0).round());
        }
    }
    [l.dash_left, l.right_extent] = [0, 1].map(|i| tabs[i] + l.shown[i].1 - l.pushed[i]);
    l
}

/// The top of something `h` tall that stands from `y`: higher where it would go past the bottom of
/// the screen. A window of the panel's own grows to hold it.
fn on_screen(ui: &Ui<'_, '_, '_>, state: &State, y: f32, h: f32) -> f32 {
    if state.own_window {
        y
    } else {
        y.min((ui.p.screen.1 - h).max(0.0).floor())
    }
}

/// Where side `side`'s tabs stand beside the panel `dash`: centred down it, and on the screen.
fn tabs_area(ui: &Ui<'_, '_, '_>, state: &State, l: &Layout, side: Side, dash: Rect) -> Rect {
    let (tw, th, gap) = (ui.px(TAB_W), ui.px(TAB_H), ui.px(TAB_GAP));
    let pushed = l.pushed[index(side)];
    let x = match side {
        Side::Left => dash.x - tw + pushed,
        Side::Right => dash.right() - pushed,
    };
    let n = here(state).filter(|d| side_of(state, *d) == side);
    let h = (n.fold(0.0, |h, _| h + th + gap) - gap).max(1.0);
    let y = (dash.y + (dash.h - h) * 0.5).round();
    // A window of the panel's own starts at the panel's top.
    let y = if state.own_window {
        y.max(dash.y)
    } else {
        on_screen(ui, state, y, h).max(0.0)
    };
    Rect::new(x, y, tw, h)
}

/// The part slid out of side `side`'s drawer `d`, and the left edge the whole of it is drawn from:
/// its leading edge comes out first.
fn panel_area(
    ui: &Ui<'_, '_, '_>,
    view: &View,
    state: &State,
    l: &Layout,
    side: Side,
    d: Drawer,
    dash: Rect,
) -> (Rect, f32) {
    let i = index(side);
    let (shown, tw) = (l.shown[i].1, ui.px(TAB_W));
    let (win_x, x) = match side {
        Side::Left => {
            let x = dash.x - tw - shown + l.pushed[i];
            (x, x)
        }
        Side::Right => {
            let x = dash.right() + tw - l.pushed[i];
            (x, x + shown - ui.px(width(d)))
        }
    };
    let chrome = ui.px(7.0) + ui.px(20.0) + ui.px(5.0) + ui.px(8.0);
    let h = (chrome + body_height(ui, view, state, d)).ceil();
    let y = on_screen(ui, state, dash.y, h);
    (Rect::new(win_x.round(), y, shown, h), x)
}

/// Whether `at` is on tabs or a drawer that stand over the panel `dash`, whose own controls are
/// under them.
pub fn over_panel(
    ui: &Ui<'_, '_, '_>,
    view: &View,
    state: &State,
    l: &Layout,
    dash: Rect,
    at: (f32, f32),
) -> bool {
    [Side::Left, Side::Right].into_iter().any(|side| {
        let i = index(side);
        l.pushed[i] > 0.0
            && (tabs_area(ui, state, l, side, dash).contains(at.0, at.1)
                || l.shown[i].0.is_some_and(|d| {
                    panel_area(ui, view, state, l, side, d, dash)
                        .0
                        .contains(at.0, at.1)
                }))
    })
}

/// The tabs and the open drawers beside the panel at `dash`; the height they reach to from its
/// top.
pub fn frame(
    ui: &mut Ui<'_, '_, '_>,
    view: &View,
    state: &mut State,
    out: &mut Output,
    l: &Layout,
    dash: Rect,
) -> f32 {
    let mut reach: f32 = 0.0;
    for side in [Side::Left, Side::Right] {
        let i = index(side);
        if !l.tabs[i] {
            continue;
        }
        let area = tabs_area(ui, state, l, side, dash);
        tabs(ui, view, state, out, side, area);
        let from_panel = |r: Rect| Rect::new(r.x - dash.x, r.y - dash.y, r.w, r.h);
        state.parts.push(from_panel(area));
        reach = reach.max(area.bottom() - dash.y);
        if let (Some(d), shown) = l.shown[i] {
            if shown >= 1.0 {
                let area = panel_area(ui, view, state, l, side, d, dash);
                panel(ui, view, state, out, i, d, area);
                state.parts.push(from_panel(area.0));
                reach = reach.max(area.0.bottom() - dash.y);
            }
        }
    }
    reach
}

fn tabs(
    ui: &mut Ui<'_, '_, '_>,
    view: &View,
    state: &mut State,
    out: &mut Output,
    side: Side,
    area: Rect,
) {
    let t = ui.t;
    let (tw, th, gap) = (ui.px(TAB_W), ui.px(TAB_H), ui.px(TAB_GAP));
    let right = side == Side::Right;
    let (x, top) = (area.x, area.y);
    let r = ui.px(3.0);
    let mut c = Canvas::new();
    let mut y = top;
    let bg = Theme::a(t.bg, state.prefs.opacity.clamp(0.1, 1.0));
    for d in here(state).collect::<Vec<_>>() {
        if side_of(state, d) != side {
            continue;
        }
        let at = Rect::new(x, y, tw, th);
        let slides = d.slides();
        let open = match side {
            _ if !slides => view.is_open(Window::ReportProblem),
            Side::Left => state.prefs.left == Some(d),
            Side::Right => state.prefs.right == Some(d),
        };
        let hit = ui.hit(&format!("tab {}", d.key()), at, true);
        let (icon, _, _, tip) = def(d);
        if hit.over {
            let head = if !slides {
                tip.to_owned()
            } else if open {
                "Hide the drawer.".to_owned()
            } else {
                format!("{tip} Click to slide it out.")
            };
            let full = format!(
                "{head}\nRight-click: move it to the {} edge.",
                if right { "left" } else { "right" }
            );
            ui.tip_text(&full);
        }
        if hit.click {
            if slides {
                toggle(state, d, out);
            } else {
                out.requests.push(Request::Toggle(Window::ReportProblem));
            }
        }
        if hit.right {
            state.popup = Some((Popup::Side(d), ui.ctx.input.mouse));
        }
        // Rounded on the outer side: the inner side squared where it meets the panel.
        c.add_rect_filled((at.x, at.y), (at.right(), at.bottom()), bg, r);
        let sq = if right { at.x } else { at.right() - r };
        c.add_rect_filled((sq, at.y), (sq + r, at.bottom()), bg, 0.0);
        let (bmin, bmax) = if right {
            ((at.x - r, at.y), (at.right(), at.bottom()))
        } else {
            ((at.x, at.y), (at.right() + r, at.bottom()))
        };
        c.add_rect(bmin, bmax, t.line, r, 1.0);
        if open {
            let ex = if right { at.x } else { at.right() - ui.px(2.0) };
            c.add_rect_filled(
                (ex, at.y + ui.px(3.0)),
                (ex + ui.px(2.0), at.bottom() - ui.px(3.0)),
                t.accent,
                0.0,
            );
        }
        let fg = if slides {
            t.text
        } else {
            Theme::a(fixed::GOLD, if hit.over || open { 1.0 } else { 0.7 })
        };
        ui.glyph(&mut c, icon, (at.x, at.y), (tw, th), 12.0, fg);
        y += th + gap;
    }
    // Cut to the strip of tabs: each tab's frame reaches past its inner edge by its rounding,
    // so that edge is open where it meets the panel and nothing is drawn over the panel (as
    // RynthAi's tabs window cuts it).
    state.tab_areas[index(side)] = Some(area);
    show(ui, state, slot::TABS[index(side)], &c.ops, area);
}

/// The height of a drawer's body, in screen pixels.
fn body_height(ui: &Ui<'_, '_, '_>, view: &View, state: &State, d: Drawer) -> f32 {
    let row = ui.px(ROW);
    let settings = |of: &[Setting]| of.iter().map(|s| setting_height(ui, view, *s)).sum::<f32>();
    match d {
        Drawer::Files => 6.0 * ui.px(22.0) + 5.0 * ui.px(4.0),
        Drawer::Ranges => ui.px(MONSTER_H) + ui.px(6.0) + settings(&RANGES),
        Drawer::Patrol => {
            let routes = view.patrol.routes.len().max(1);
            let n = f32::from(u16::try_from(routes.min(8)).unwrap_or(8));
            ui.px(26.0)
                + ui.px(SECTION)
                + settings(&PATROL)
                + 2.0 * ui.px(SECTION)
                + 2.0 * row
                // The hazard cell keys.
                + ui.px(26.0)
                + ui.px(SECTION)
                + n * ui.px(20.0)
        }
        Drawer::Remote => remote_height(ui, view),
        Drawer::Scripts => script_windows_height(ui, view),
        Drawer::Report => 0.0,
        Drawer::Recharge => RECHARGE
            .iter()
            .map(|column| {
                column
                    .iter()
                    .map(|(_, list)| ui.px(SECTION) + settings(list))
                    .sum::<f32>()
            })
            .fold(0.0_f32, f32::max),
        Drawer::Pinned => {
            if state.prefs.pinned.is_empty() {
                ui.px(64.0)
            } else {
                settings(&state.prefs.pinned)
            }
        }
    }
}

fn panel(
    ui: &mut Ui<'_, '_, '_>,
    view: &View,
    state: &mut State,
    out: &mut Output,
    i: usize,
    d: Drawer,
    (visible, x): (Rect, f32),
) {
    let t = ui.t;
    let full = ui.px(width(d));
    let (top, h) = (visible.y, visible.h);

    // The ground, as the panel's.
    let mut g = Canvas::new();
    let bg = Theme::a(t.bg, state.prefs.opacity.clamp(0.1, 1.0));
    let k = ui.k;
    let (min, max) = ((x.round(), top), (x.round() + full, top + h));
    g.add_rect_filled(min, max, bg, RADIUS * k);
    g.add_line(
        (min.0 + RADIUS * k, min.1 + 1.5),
        (max.0 - RADIUS * k, min.1 + 1.5),
        Theme::a(fixed::WHITE, 0.05),
        1.0,
    );
    g.add_rect(min, max, t.line, RADIUS * k, 1.0);
    show(ui, state, slot::DRAWER[i], &g.ops, visible);

    ui.p.list.push_clip(visible);
    let mut c = Canvas::new();
    let x0 = min.0 + ui.px(8.0);
    let w = full - 2.0 * ui.px(8.0);
    let mut y = top + ui.px(7.0);
    y = header(ui, &mut c, state, out, d, x0, y, w);
    y += ui.px(5.0);
    match d {
        Drawer::Ranges => ranges(ui, view, state, out, x0, y, w),
        Drawer::Files => files(ui, view, state, out, x0, y, w),
        Drawer::Patrol => patrol(ui, view, state, out, x0, y, w),
        Drawer::Remote => remote(ui, view, state, out, x0, y, w),
        Drawer::Recharge => recharge(ui, view, out, x0, y),
        Drawer::Pinned => pinned(ui, view, state, out, x0, y, w),
        Drawer::Scripts => script_windows(ui, view, out, (x0, y), w),
        Drawer::Report => {}
    }
    show(ui, state, slot::DRAWER_ART[i], &c.ops, visible);
    ui.flush_text();
    ui.p.list.pop_clip();
}

#[allow(clippy::too_many_arguments)]
fn header(
    ui: &mut Ui<'_, '_, '_>,
    c: &mut Canvas,
    state: &mut State,
    out: &mut Output,
    d: Drawer,
    x0: f32,
    y: f32,
    w: f32,
) -> f32 {
    let t = ui.t;
    let h = ui.px(20.0);
    let (icon, title, note, _) = def(d);
    ui.glyph(c, icon, (x0, y), (ui.px(12.0), h), 12.0, t.dim);
    // NarrowBold11 at ten elevenths, spaced .18.
    let mut tf = ui.style(Face::NarrowBold11, t.text, 0.18);
    tf.points *= 10.0 / 11.0;
    tf.tracking *= 10.0 / 11.0;
    let tx = x0 + ui.px(18.0);
    let tw = ui.text(tf, tx, y, h, title);
    if let Some(note) = note {
        let nf = ui.style(Face::Narrow9, t.faint, 0.0);
        ui.text(nf, tx + tw + ui.px(6.0), y + ui.px(1.0), h, note);
    }
    let chip = ui.px(CHIP);
    let cx = x0 + w - chip;
    let cy = y + (h - chip) * 0.5;
    if chip_button(
        ui,
        c,
        &format!("close {}", d.key()),
        Glyph::X,
        (cx, cy),
        t.faint,
        "Close the drawer",
        false,
    ) {
        match side_of(state, d) {
            Side::Left => state.prefs.left = None,
            Side::Right => state.prefs.right = None,
        }
        out.prefs_changed = true;
    }
    if d == Drawer::Pinned
        && chip_button(
            ui,
            c,
            "pin list",
            Glyph::Plus,
            (cx - chip - ui.px(2.0), cy),
            t.accent,
            "Choose which settings to pin.",
            matches!(state.popup, Some((Popup::Pins, _))),
        )
    {
        state.popup = Some((Popup::Pins, (cx - chip, cy + chip + ui.px(2.0))));
    }
    y + h
}

// ── Settings rows (Ranges, Patrol, My settings) ───────────────────────

/// How a setting is set.
#[derive(Debug, Clone, Copy)]
pub enum Kind {
    /// A number from `lo` to `hi` in steps of `step`.
    Range { lo: f32, hi: f32, step: f32 },
    /// One of the names, by its place.
    Choice(&'static [&'static str]),
    /// On or off.
    Check,
}

/// A setting's label, how it is set and its tooltip.
#[must_use]
pub const fn spec(s: Setting) -> (&'static str, Kind, &'static str) {
    const PERCENT: Kind = Kind::Range {
        lo: 0.0,
        hi: 100.0,
        step: 1.0,
    };
    const COVERAGE: &[&str] = &[
        "Whole dungeon",
        "Loops only",
        "Everything",
        "Sweep (by sight)",
    ];
    match s {
        Setting::MonsterRange => (
            "Monster range",
            Kind::Range {
                lo: 2.0,
                hi: 200.0,
                step: 1.0,
            },
            "Maximum range for engaging a monster.",
        ),
        Setting::NavReach => (
            "Nav point reach",
            Kind::Range {
                lo: 0.5,
                hi: 20.0,
                step: 0.1,
            },
            "Distance at which the macro considers a nav point or follow target reached.",
        ),
        Setting::RingRange => (
            "Ring range",
            Kind::Range {
                lo: 0.0,
                hi: 50.0,
                step: 1.0,
            },
            "Cast a ring spell when the number of monsters within this distance reaches Min Ring Targets. Count the current target only if it is within range. Set to 0 to disable ring spells.",
        ),
        Setting::ApproachRange => (
            "Approach range",
            Kind::Range {
                lo: 1.0,
                hi: 50.0,
                step: 1.0,
            },
            "How close to get when pathing to a monster outside line of sight.",
        ),
        Setting::Blast => (
            "Blast (0 = off)",
            Kind::Range {
                lo: 0.0,
                hi: 100.0,
                step: 1.0,
            },
            "Count monsters within this distance in the blast's fan. Set to 0 to remove the Min \
             Blast Targets requirement. At 0, rules with no spell shape selected do not cast \
             blasts.",
        ),
        Setting::CorpseRange => (
            "Corpse range",
            Kind::Range {
                lo: 1.0,
                hi: 50.0,
                step: 0.5,
            },
            "How far away a corpse may be to be looted.",
        ),
        Setting::Coverage => (
            "Coverage",
            Kind::Choice(COVERAGE),
            "What the dungeon patrol walks.",
        ),
        Setting::SightDistance => (
            "Sight distance",
            Kind::Range {
                lo: 5.0,
                hi: 60.0,
                step: 1.0,
            },
            "Set the distance covered by each Sweep stop. A cell counts if it is within range, on roughly the same level and visible from the stop. Longer distances allow wider spacing between stops.",
        ),
        Setting::SkipDeadEnds => (
            "Skip dead ends up to",
            Kind::Range {
                lo: 0.0,
                hi: 30.0,
                step: 1.0,
            },
            "Skip dead ends with this many cells or fewer.",
        ),
        Setting::AvoidHazards => (
            "Avoid lava/acid floors",
            Kind::Check,
            "The patrol keeps off floors that hurt.",
        ),
        Setting::DistanceFromWalls => (
            "Distance from walls",
            Kind::Range {
                lo: 0.5,
                hi: 4.0,
                step: 0.25,
            },
            "How far from the walls it walks.",
        ),
        Setting::HealAt => (
            "Heal At",
            PERCENT,
            "Heal below this health percentage in combat.",
        ),
        Setting::EmergencyHealAt => (
            "Emergency Heal At",
            PERCENT,
            "Prioritize kits and potions below this health percentage. Set to 0 to disable.",
        ),
        Setting::StaminaToHealthAt => (
            "Stamina To Health At",
            PERCENT,
            "Prioritize Stamina to Health below this health percentage. Set to 0 to disable the spell.",
        ),
        Setting::StaminaToHealthStamina => (
            "Stamina To Health Min Stamina",
            PERCENT,
            "Cast Stamina to Health only above this stamina percentage.",
        ),
        Setting::RestamAt => (
            "Re-stam At",
            PERCENT,
            "Restore stamina below this percentage in combat.",
        ),
        Setting::RestamTo => (
            "Re-stam To",
            PERCENT,
            "Below Re-stam At, restore stamina to this percentage with up to four recharges. Set this value at or below Re-stam At for a single recharge.",
        ),
        Setting::GetManaAt => (
            "Get Mana At",
            PERCENT,
            "Restore mana below this percentage in combat. By default, the threshold is 40% with a \
             trained magic skill. Without one, the macro ignores mana by default.",
        ),
        Setting::TopHp => (
            "Top HP",
            PERCENT,
            "Top off health below this percentage between fights.",
        ),
        Setting::TopStam => (
            "Top Stam",
            PERCENT,
            "Top off stamina below this percentage between fights.",
        ),
        Setting::TopMana => (
            "Top Mana",
            PERCENT,
            "Top off mana below this percentage between fights.",
        ),
        Setting::ReplenishHealth => (
            "Replenish Health",
            Kind::Check,
            "Restore health automatically. Turning this off keeps your settings and leaves \
             Emergency Heal At active.",
        ),
        Setting::ReplenishStamina => (
            "Replenish Stamina",
            Kind::Check,
            "Restore stamina automatically. Turning this off keeps your settings.",
        ),
        Setting::ReplenishMana => (
            "Replenish Mana",
            Kind::Check,
            "Restore mana automatically. Turning this off keeps your settings.",
        ),
        Setting::HealOthers => (
            "Heal Others",
            PERCENT,
            "Cast Heal Other when a fellowship member or one of your other characters falls below \
             this health percentage within Heal Others Range. Your vitals take priority. Enable \
             Heal Others under Recharge in Settings. Set to 0 to disable.",
        ),
        Setting::RestamOthers => (
            "Re-stam Others",
            PERCENT,
            "Cast Revitalize Other when a fellowship member or one of your other characters falls \
             below this stamina percentage within Heal Others Range. Enable Heal Others under \
             Recharge in Settings. Set to 0 to disable.",
        ),
        Setting::InfuseOthers => (
            "Infuse Others",
            PERCENT,
            "Cast Infuse Mana Other when a fellowship member or one of your other characters falls \
             below this mana percentage within Heal Others Range and your mana exceeds the \
             configured minimum. Enable Heal Others under Recharge in Settings. Set to 0 to \
             disable.",
        ),
        Setting::RecoveryRetry => (
            "Recovery Retry",
            Kind::Range {
                lo: 1000.0,
                hi: 5000.0,
                step: 100.0,
            },
            "Set the retry interval for heals, Revitalize, Stamina to Health and Stamina to Mana \
             when the server rejects a cast for insufficient mana. With Mana Conversion trained, \
             each attempt may cost less. Pyreal casts at most once per second and stops retrying \
             after 20 consecutive refusals. Without training, the spell family pauses for 2 \
             seconds instead.",
        ),
        Setting::FailsafeRecall => (
            "HP Failsafe Recall",
            Kind::Check,
            "If you are below Emergency Heal At and healing fails, jump to break the stuck cast, \
             then cast Lifestone Recall.",
        ),
        Setting::FightSelected => (
            "Fight Selected Monster First",
            Kind::Check,
            "Attack your selected monster first, up to disengage range.",
        ),
        Setting::DebuffAll => (
            "Debuff Monsters First",
            Kind::Check,
            "Debuff all monsters in range before attacking.",
        ),
        Setting::DirtyFighting => (
            "Dirty Fighting Heights",
            Kind::Check,
            "Aim attacks at the height of the next Dirty Fighting effect the target is without. \
             Click to choose the order and see how it stands.",
        ),
        Setting::LowPowerBackground => (
            "Low-Power Background Mode",
            Kind::Check,
            "This saves power and memory while Pyreal is in the background. While another window \
             is active, world rendering is replaced with a character information card.",
        ),
        Setting::WalkIntoRooms => (
            "Walk into rooms from",
            Kind::Range {
                lo: 3.0,
                hi: 40.0,
                step: 1.0,
            },
            "Enter rooms wider than this. Scan smaller rooms from the doorway.",
        ),
    }
}

/// Whether the list of `kind`'s files hangs open under `field`.
fn list_open(state: &State, kind: FileKind, field: Rect) -> bool {
    matches!(state.popup, Some((Popup::Pick(k), at)) if k == kind && (at.0 - field.x).abs() < 1.0)
}

/// The unit shown dim after a number setting's value.
#[must_use]
pub const fn unit(s: Setting) -> &'static str {
    match s {
        Setting::MonsterRange
        | Setting::NavReach
        | Setting::RingRange
        | Setting::ApproachRange
        | Setting::Blast
        | Setting::SightDistance
        | Setting::DistanceFromWalls
        | Setting::WalkIntoRooms => "m",
        Setting::CorpseRange => "yd",
        Setting::SkipDeadEnds => "cells",
        Setting::RecoveryRetry => "ms",
        Setting::HealAt
        | Setting::EmergencyHealAt
        | Setting::StaminaToHealthAt
        | Setting::StaminaToHealthStamina
        | Setting::RestamAt
        | Setting::RestamTo
        | Setting::GetManaAt
        | Setting::TopHp
        | Setting::TopStam
        | Setting::TopMana
        | Setting::HealOthers
        | Setting::RestamOthers
        | Setting::InfuseOthers => "%",
        _ => "",
    }
}

/// `v` on the nearest step of `step` from `lo`.
#[must_use]
pub fn snap(v: f32, lo: f32, hi: f32, step: f32) -> f32 {
    if step <= 0.0 {
        return v.clamp(lo, hi);
    }
    (lo + ((v - lo) / step).round() * step).clamp(lo, hi)
}

/// The height under a number's label that its slider takes.
const SLIDER_H: f32 = 20.0;
/// The width of the box a number is typed into.
const NUMBER_W: f32 = 64.0;

/// How tall `s`'s row is: a number the host has takes a second line, for its slider.
fn setting_height(ui: &Ui<'_, '_, '_>, view: &View, s: Setting) -> f32 {
    match (spec(s).1, view.setting(s)) {
        (Kind::Range { .. }, Some(_)) => ui.px(ROW) + ui.px(SLIDER_H),
        _ => ui.px(ROW),
    }
}

/// `v` as its box shows it: with the decimals `step` needs.
fn number(v: f32, step: f32) -> String {
    if step >= 1.0 {
        format!("{v:.0}")
    } else if (step * 10.0).fract() < 1e-3 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    }
}

/// The number typed as `text`, on its steps within its range; `None` for what is no number.
fn typed_number(text: &str, lo: f32, hi: f32, step: f32) -> Option<f32> {
    text.trim()
        .replace(',', ".")
        .parse::<f32>()
        .ok()
        .filter(|n| n.is_finite())
        .map(|n| snap(n, lo, hi, step))
}

/// A number being typed into a range's box. Kept here rather than in [`State`]: a running client
/// takes a rebuilt panel only while `State` keeps its shape.
struct Typing {
    /// The box: the drawer it is in and its setting.
    of: (Drawer, Setting),
    text: String,
    /// What the box showed when it took the keyboard.
    was: String,
    /// The press that gave it the keyboard is still down.
    taking: bool,
    /// The left button was down when the box was last drawn.
    down: bool,
    /// When it was last drawn: one not drawn for a while (its drawer closed) is forgotten.
    at: f64,
}

/// How long a box may go undrawn and keep what was typed into it, in seconds.
const TYPING_KEPT: f64 = 0.5;

thread_local! {
    static TYPING: RefCell<Vec<Typing>> = const { RefCell::new(Vec::new()) };
}

/// Whether one of the drawers' number boxes drawn at `now` has the keyboard.
#[must_use]
pub fn typing(now: f64) -> bool {
    TYPING.with(|all| all.borrow().iter().any(|t| t.at >= now))
}

/// A box showing `shown` that a number can be typed into. A click gives it the keyboard with the
/// number selected, so typing replaces it; Enter or a press anywhere else enters it and Escape
/// leaves it as it was. The text to enter, on the frame it is entered.
fn number_box(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    of: (Drawer, Setting),
    r: Rect,
    shown: &str,
) -> Option<String> {
    let figures = flat::Entry::figures().with_unit(unit(of.1));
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

/// A number's setting on two lines: its label and a box to type the number into, then a slider
/// the drawer's whole width.
#[allow(clippy::too_many_arguments)]
fn range_row(
    ui: &mut Ui<'_, '_, '_>,
    out: &mut Output,
    of: (Drawer, Setting),
    v: f32,
    (lo, hi, step): (f32, f32, f32),
    x0: f32,
    y: f32,
    w: f32,
) -> f32 {
    let t = ui.t;
    let h = ui.px(ROW);
    let (label, _, tip) = spec(of.1);
    let lf = ui.style(Face::Narrow11, t.dim, 0.0);
    let tw = ui.text(lf, x0, y, h, label);
    // Wider where the number and its unit need it.
    let unit_w = match unit(of.1) {
        "" => 0.0,
        u => ui.measure(&ui.style(Face::Narrow10, t.dim, 0.0), u) + ui.px(3.0),
    };
    let figures_w = ui.measure(&ui.style(Face::Dash10, t.accent, 0.0), &number(hi, step));
    let bw = ui.px(NUMBER_W).max(figures_w + unit_w + ui.px(14.0)).ceil();
    let field = Rect::new(x0 + w - bw, y + ui.px(2.0), bw, h - ui.px(4.0));
    let track = Rect::new(x0 + ui.px(6.0), y + h, w - ui.px(12.0), ui.px(SLIDER_H));
    labelled(ui, label, Rect::new(x0, y, tw, h), field);
    if ui.ctx.over_quiet(&Rect::new(x0, y, w, h + track.h)) {
        ui.tip(label, &[tip, "Type a number and press Enter, or drag."]);
    }
    let mut set = |n: f32| {
        if (n - v).abs() > f32::EPSILON {
            out.requests.push(Request::Set(of.1, n));
        }
    };
    let name = format!("field {label}");
    if let Some(text) = number_box(ui, &name, of, field, &number(v, step)) {
        if let Some(n) = typed_number(&text, lo, hi, step) {
            set(n);
        }
    }
    let at = (v - lo) / (hi - lo).max(f32::EPSILON);
    if let Some(at) = flat::slider(ui, &format!("setting {label}"), track, at, Look::Plain) {
        set(snap(lo + at * (hi - lo), lo, hi, step));
    }
    y + h + track.h
}

/// A setting's row: its label, its control, greyed where the host has no such setting.
#[allow(clippy::too_many_arguments)]
fn setting_row(
    ui: &mut Ui<'_, '_, '_>,
    view: &View,
    out: &mut Output,
    (d, s): (Drawer, Setting),
    x0: f32,
    y: f32,
    w: f32,
) -> f32 {
    let t = ui.t;
    let h = ui.px(ROW);
    let (label, kind, tip) = spec(s);
    let value = view.setting(s);
    if let (Some(v), Kind::Range { lo, hi, step }) = (value, kind) {
        return range_row(ui, out, (d, s), v, (lo, hi, step), x0, y, w);
    }
    let usable = value.is_some();
    let lf = ui.style(Face::Narrow11, if usable { t.dim } else { t.faint }, 0.0);
    // One column for the labels, wide enough for the longest: each of the Recharge drawer's
    // columns, whose names run longer, keeps one of its own.
    let group = recharge_column(s);
    let longest = Setting::ALL
        .iter()
        .filter(|s| recharge_column(**s) == group)
        .map(|s| ui.measure(&lf, spec(*s).0))
        .fold(0.0_f32, f32::max);
    let lw = (w * 0.46).max(longest + ui.px(8.0)).round();
    let tw = ui.text(lf, x0, y, h, label);
    let row = Rect::new(x0, y, w, h);
    let control = Rect::new(x0 + lw, y + ui.px(2.0), w - lw, h - ui.px(4.0));
    labelled(ui, label, Rect::new(x0, y, tw, h), control);
    let Some(v) = value else {
        // Greyed: the row says what it would be, and that it isn't here.
        let hit = ui.hit(&format!("setting {label}"), row, false);
        if hit.over {
            ui.tip(label, &[tip, NOT_YET]);
        }
        flat::field(ui, control, "-", true, false, false, false);
        return y + h;
    };
    // The row only shows the tooltip: a press on it is left for the control, which takes it.
    ui.note(&format!("setting {label}"), row);
    if ui.ctx.over_quiet(&row) {
        ui.tip(label, &[tip]);
    }
    match kind {
        // A number the host has returned above, on its own two lines.
        Kind::Range { .. } => {}
        Kind::Choice(names) => {
            let at = usize::try_from(pyreal_primitives::num::to_i32(v.max(0.0).round()))
                .unwrap_or(0)
                .min(names.len() - 1);
            if let Some(n) = flat::stepper(
                ui,
                &format!("choice {label}"),
                control,
                names,
                at,
                Look::Plain,
            ) {
                #[allow(clippy::cast_precision_loss)]
                // LINT-OK: four choices.
                out.requests.push(Request::Set(s, n as f32));
            }
        }
        Kind::Check => {
            let name = format!("check {label}");
            if let Some(on) = flat::check(ui, &name, control, "", v > 0.5, Look::Plain) {
                out.requests
                    .push(Request::Set(s, if on { 1.0 } else { 0.0 }));
            }
        }
    }
    y + h
}

// ── Ranges ────────────────────────────────────────────────────────────

const MONSTER_H: f32 = 34.0;
const RANGES: [Setting; 6] = [
    Setting::MonsterRange,
    Setting::NavReach,
    Setting::RingRange,
    Setting::ApproachRange,
    Setting::Blast,
    Setting::CorpseRange,
];

#[allow(clippy::too_many_arguments)]
fn ranges(
    ui: &mut Ui<'_, '_, '_>,
    view: &View,
    _state: &mut State,
    out: &mut Output,
    x0: f32,
    mut y: f32,
    w: f32,
) {
    let t = ui.t;
    // The selected monster, in an inset.
    let h = ui.px(MONSTER_H);
    flat::readout(ui, Rect::new(x0, y, w, h));
    let small = ui.style(Face::Narrow9, t.faint, 0.14);
    ui.text(
        small,
        x0 + ui.px(8.0),
        y + ui.px(2.0),
        ui.px(12.0),
        "SELECTED MONSTER",
    );
    let (name, colour) = match &view.selected {
        Some(n) => (n.as_str(), t.text),
        None => ("None selected", t.faint),
    };
    let nf = ui.style(Face::Narrow11, colour, 0.0);
    let clip = Rect::new(x0 + ui.px(4.0), y, w - ui.px(8.0), h);
    ui.text_clipped(
        nf,
        x0 + ui.px(8.0),
        y + ui.px(13.0),
        ui.px(18.0),
        name,
        clip,
    );
    y += h + ui.px(6.0);
    for s in RANGES {
        y = setting_row(ui, view, out, (Drawer::Ranges, s), x0, y, w);
    }
}

// ── Loaded files ──────────────────────────────────────────────────────

const FILE_ROWS: [(FileKind, &str); 6] = [
    (FileKind::Profile, "PROFILE"),
    (FileKind::Nav, "NAV"),
    (FileKind::Loot, "LOOT"),
    (FileKind::Meta, "META"),
    (FileKind::Buffs, "BUFFS"),
    (FileKind::Layout, "LAYOUT"),
];

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn files(
    ui: &mut Ui<'_, '_, '_>,
    view: &View,
    state: &mut State,
    out: &mut Output,
    x0: f32,
    mut y: f32,
    w: f32,
) {
    let t = ui.t;
    let h = ui.px(22.0);
    let gap = ui.px(4.0);
    // The labels' column, wide enough for the longest.
    let lf = ui.style(Face::Narrow9, t.faint, 0.14);
    let lw = FILE_ROWS
        .iter()
        .map(|(_, l)| ui.measure(&lf, l))
        .fold(0.0_f32, f32::max)
        .ceil()
        + ui.px(8.0);
    for (kind, label) in FILE_ROWS {
        let row = view.file(kind).cloned().unwrap_or_else(|| FileRow {
            not: Some(missing_row(kind).to_owned()),
            ..FileRow::default()
        });
        let usable = row.not.is_none();
        let tw = ui.text(lf, x0, y, h, label);
        let extra = match kind {
            FileKind::Loot => 2.0,
            FileKind::Buffs => 1.0,
            _ => 0.0,
        };
        let fx = x0 + lw;
        let fw = w - lw - extra * (h + gap) - (h + gap);
        let field = Rect::new(fx, y, fw, h);
        labelled(ui, label, Rect::new(x0, y, tw, h), field);
        let current = row
            .chosen
            .and_then(|i| row.items.get(i))
            .map_or("(none)", String::as_str);
        let open = list_open(state, kind, field);
        let look = match (usable, open) {
            (false, _) => Look::Off(""),
            (true, true) => Look::Lit,
            (true, false) => Look::Plain,
        };
        let chosen = row
            .chosen
            .and_then(|i| row.items.get(i))
            .map(String::as_str);
        let click =
            flat::dropdown_hint(ui, &format!("file {label}"), field, chosen, "(none)", look);
        if ui.ctx.over_quiet(&field) {
            let mut lines: Vec<&str> = vec![current];
            if let Some(why) = &row.not {
                lines.push(why);
            } else {
                lines.push("Click: pick another.");
            }
            ui.tip(&format!("{} file", title_case(label)), &lines);
        }
        if click {
            state.popup = Some((Popup::Pick(kind), (fx, y + h + ui.px(2.0))));
        }
        let mut bx = fx + fw + gap;
        if kind == FileKind::Loot {
            // The loot mode's star: lit while only rares are looted.
            let at = Rect::new(bx, y, h, h);
            let mode = view.loot_rares.as_ref();
            let on = mode.is_some_and(|m| m.on);
            let usable = mode.is_some_and(|m| m.not.is_none());
            let says = if on {
                "Looting rares and needed mana stones. Click to use the loot profile."
            } else {
                "Using the loot profile. Click to loot only rares and needed mana stones."
            };
            let why = match mode {
                Some(m) => m.not.clone(),
                None => Some(NOT_YET.to_owned()),
            };
            let tip = match why {
                Some(w) => format!("{says}\n{w}"),
                None => says.to_owned(),
            };
            if small_key(ui, "loot mode", at, Glyph::Star, on, usable, &tip) && usable {
                out.requests.push(Request::LootRares(!on));
            }
            bx += h + gap;
            let at = Rect::new(bx, y, h, h);
            let has = view.has(Window::LootRules);
            let open = view.is_open(Window::LootRules);
            let tip = "Loot Editor: the loot profile in use.";
            if small_key(ui, "loot editor", at, Glyph::TreasureChest, open, has, tip) {
                out.requests.push(Request::Toggle(Window::LootRules));
            }
            bx += h + gap;
        }
        if kind == FileKind::Buffs {
            let at = Rect::new(bx, y, h, h);
            let has = view.has(Window::Spells);
            let open = view.is_open(Window::Spells);
            let tip = "Spells: the spell list and buff profiles.";
            if small_key(ui, "spells", at, Glyph::Sparkle, open, has, tip) {
                out.requests.push(Request::Toggle(Window::Spells));
            }
            bx += h + gap;
        }
        let at = Rect::new(bx, y, h, h);
        let open = matches!(state.popup, Some((Popup::Files(k), _)) if k == kind);
        let name = format!("file menu {label}");
        if small_key(
            ui,
            &name,
            at,
            Glyph::DotsThree,
            open,
            true,
            &file_menu_tip(&row),
        ) {
            state.popup = Some((Popup::Files(kind), (bx, y + h + ui.px(2.0))));
        }
        y += h + gap;
    }
}

/// A file menu key's tooltip: the menu's rows that can be used for this file.
#[must_use]
pub fn file_menu_tip(row: &FileRow) -> String {
    let usable: Vec<&str> = crate::interface::FileVerb::ALL
        .iter()
        .filter(|v| row.can(**v))
        .map(|v| crate::menus::verb_words(*v))
        .collect();
    if usable.is_empty() {
        "No file actions available.".to_owned()
    } else {
        format!("This file's menu: {}.", usable.join(", "))
    }
}

/// Why a row the host gives nothing for can't be used.
const fn missing_row(_kind: FileKind) -> &'static str {
    "No character in the world."
}

fn title_case(s: &str) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i == 0 {
            out.push(ch);
        } else {
            out.extend(ch.to_lowercase());
        }
    }
    out
}

/// A small square key bearing `g`, lit while its window or menu is open; greyed where it can't be
/// used, its tooltip shown all the same. `true` when clicked.
fn small_key(
    ui: &mut Ui<'_, '_, '_>,
    name: &str,
    at: Rect,
    g: Glyph,
    lit: bool,
    usable: bool,
    tip: &str,
) -> bool {
    let look = match (usable, lit) {
        (false, _) => Look::Off(""),
        (true, true) => Look::Lit,
        (true, false) => Look::Plain,
    };
    let click = flat::icon_key(ui, name, at, g, look, None, tip);
    if !usable && ui.ctx.over_quiet(&at) {
        ui.tip_text(tip);
    }
    click
}

// ── Patrol ────────────────────────────────────────────────────────────

const SECTION: f32 = 22.0;
const PATROL: [Setting; 6] = [
    Setting::Coverage,
    Setting::SightDistance,
    Setting::SkipDeadEnds,
    Setting::AvoidHazards,
    Setting::DistanceFromWalls,
    Setting::WalkIntoRooms,
];

/// A section's head: its name in spaced capitals and a hairline after it.
fn section(ui: &mut Ui<'_, '_, '_>, title: &str, x0: f32, y: f32, w: f32) -> f32 {
    flat::section(ui, x0, y + ui.px(3.0), w, title);
    y + ui.px(SECTION)
}

#[allow(clippy::too_many_arguments)]
fn patrol(
    ui: &mut Ui<'_, '_, '_>,
    view: &View,
    _state: &mut State,
    out: &mut Output,
    x0: f32,
    mut y: f32,
    w: f32,
) {
    let t = ui.t;
    // Start patrol.
    let bh = ui.px(22.0);
    let at = Rect::new(x0, y, w, bh);
    let sw = &view.patrol_start;
    let usable = sw.not.is_none();
    let (label, look) = match (usable, sw.on) {
        (false, _) => ("Start patrol", Look::Off("")),
        (true, true) => ("Stop patrol", Look::Lit),
        (true, false) => ("Start patrol", Look::Plain),
    };
    if flat::key(ui, "patrol start", at, label, look) {
        out.requests.push(Request::Switch(Key::Patrol, !sw.on));
    }
    if ui.ctx.over_quiet(&at) {
        match &sw.not {
            Some(why) => ui.tip("Dungeon patrol", &[why.as_str()]),
            None => ui.tip_text(
                "Patrol the areas selected under Coverage, fighting and looting along the route.",
            ),
        }
    }
    y += ui.px(26.0);
    y = section(ui, "SETTINGS", x0, y, w);
    for s in PATROL {
        y = setting_row(ui, view, out, (Drawer::Patrol, s), x0, y, w);
    }
    y = section(ui, "THIS DUNGEON", x0, y, w);
    let lf = ui.style(Face::Narrow11, t.dim, 0.0);
    let line = match &view.patrol.dungeon {
        Some(lb) => format!("Landblock {lb}"),
        None => "Not in a dungeon.".to_owned(),
    };
    ui.text(lf, x0, y, ui.px(ROW), &line);
    y += ui.px(ROW);
    let hf = ui.style(Face::Narrow11, t.faint, 0.0);
    // Mark and Unmark the cell the character stands in.
    let inside = view.patrol.dungeon.is_some();
    let look = if inside { Look::Plain } else { Look::Off("") };
    let gap = ui.px(4.0);
    let half = (w - gap) / 2.0;
    let mark = Rect::new(x0, y, half, bh);
    let unmark = Rect::new(x0 + half + gap, y, half, bh);
    for (name, label, r, on) in [
        ("hazard mark", "Mark cell", mark, true),
        ("hazard unmark", "Unmark cell", unmark, false),
    ] {
        if flat::key(ui, name, r, label, look) && inside {
            out.requests.push(Request::Hazard(on));
        }
        if ui.ctx.over_quiet(&r) {
            let says = if on {
                "Mark your current cell as hazardous so Dungeon Patrol avoids it."
            } else {
                "Unmarks the cell you stand in."
            };
            if inside {
                ui.tip("This dungeon's hazard cells", &[says]);
            } else {
                ui.tip(
                    "This dungeon's hazard cells",
                    &[says, "You're not in a dungeon."],
                );
            }
        }
    }
    y += ui.px(26.0);
    ui.text(
        hf,
        x0,
        y,
        ui.px(ROW),
        "Stand on the lava or acid and press Mark cell.",
    );
    y += ui.px(ROW);
    y = section(ui, "RECORDED HAZARDS (0)", x0, y, w);
    y = section(
        ui,
        &format!("SAVED ROUTES ({})", view.patrol.routes.len()),
        x0,
        y,
        w,
    );
    if view.patrol.routes.is_empty() {
        ui.text(hf, x0, y, ui.px(20.0), "No saved routes.");
    }
    for name in view.patrol.routes.iter().take(8) {
        let rf = ui.style(Face::Narrow11, t.text, 0.0);
        ui.text(rf, x0 + ui.px(4.0), y, ui.px(20.0), name);
        y += ui.px(20.0);
    }
}

// ── Script windows ────────────────────────────────────────────────────

/// The scripts' windows listed at most.
const SCRIPT_WINDOWS: usize = 24;

fn script_windows_height(ui: &Ui<'_, '_, '_>, view: &View) -> f32 {
    let list = &view.script_windows;
    let heads = list.chunk_by(|a, b| a.script == b.script).count();
    let count = |n: usize| f32::from(u16::try_from(n).unwrap_or(u16::MAX));
    count(heads) * ui.px(SECTION) + count(list.len().min(SCRIPT_WINDOWS)) * ui.px(ROW)
}

/// Each running script's windows under its name, ticked while shown.
fn script_windows(
    ui: &mut Ui<'_, '_, '_>,
    view: &View,
    out: &mut Output,
    (x0, mut y): (f32, f32),
    w: f32,
) {
    let mut last = None;
    for s in view.script_windows.iter().take(SCRIPT_WINDOWS) {
        if last != Some(&s.script) {
            let style = ui.style(Face::Narrow10, ui.t.dim, 0.0);
            let shown = ui.p.fit(&style, &s.script, w);
            ui.text(style, x0, y, ui.px(SECTION), &shown);
            y += ui.px(SECTION);
            last = Some(&s.script);
        }
        let at = Rect::new(x0 + ui.px(4.0), y, w - ui.px(4.0), ui.px(ROW));
        let name = format!("script window {} {}", s.script, s.id);
        if let Some(on) =
            crate::flat::check(ui, &name, at, &s.name, s.shown, crate::flat::Look::Plain)
        {
            let ask = Request::ScriptWindow(s.script.clone(), s.id, on);
            out.requests.push(ask);
        }
        if let (Some(why), true) = (&s.error, ui.ctx.over_quiet(&at)) {
            ui.tip(
                &s.name,
                &[why, "Hide it and show it again to draw it again."],
            );
        }
        y += ui.px(ROW);
    }
}

// ── Mini Remote ───────────────────────────────────────────────────────

/// The Mini Remote's label column, wide enough for TARGET in its spaced capitals.
const REMOTE_LABEL_W: f32 = 60.0;

/// The Mini Remote's label column in screen pixels: [`REMOTE_LABEL_W`], or the widest of its
/// labels and a gap where that is wider.
fn remote_label_w(ui: &Ui<'_, '_, '_>) -> f32 {
    let lf = ui.style(Face::Narrow9, ui.t.faint, 0.14);
    ["TARGET", "PET", "LOOT"]
        .iter()
        .map(|l| ui.measure(&lf, l).ceil() + ui.px(8.0))
        .fold(ui.px(REMOTE_LABEL_W), f32::max)
}

/// Notes a row's label and the field it labels, for tests: the label must end before the field.
fn labelled(ui: &mut Ui<'_, '_, '_>, name: &str, label: Rect, field: Rect) {
    ui.note(&format!("label {name}"), label);
    ui.note(&format!("field {name}"), field);
}
const REMOTE_STATS: [&str; 6] = ["Time", "XP/h", "Lum/h", "Lum 5m", "Pass-up", "Kills/h"];

fn remote_height(ui: &Ui<'_, '_, '_>, _view: &View) -> f32 {
    // Stats (3 rows), target, pet, the two buttons, the loot profile, rebuff.
    3.0 * ui.px(18.0)
        + ui.px(6.0)
        + 2.0 * ui.px(20.0)
        + ui.px(6.0)
        + ui.px(22.0)
        + ui.px(6.0)
        + ui.px(22.0)
        + ui.px(6.0)
        + ui.px(22.0)
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn remote(
    ui: &mut Ui<'_, '_, '_>,
    view: &View,
    state: &mut State,
    out: &mut Output,
    x0: f32,
    mut y: f32,
    w: f32,
) {
    let t = ui.t;
    // The session's numbers, two to a row.
    let cell = w / 2.0;
    let sh = ui.px(18.0);
    for (i, name) in REMOTE_STATS.iter().enumerate() {
        let col = if i % 2 == 0 { 0.0 } else { 1.0 };
        let row = f32::from(u8::try_from(i / 2).unwrap_or(0));
        let cx = x0 + col * cell;
        let cy = y + row * sh;
        let value = view
            .remote
            .stats
            .iter()
            .find(|(k, _)| k == name)
            .map_or("--", |(_, v)| v.as_str());
        let lf = ui.style(Face::Narrow9, t.faint, 0.14);
        let lw = ui.text(lf, cx, cy, sh, &name.to_uppercase());
        let vf = ui.style(Face::Dash10, t.text, 0.0);
        let vw = ui.measure(&vf, value);
        let vx = (cx + cell - ui.px(8.0) - vw).max(cx + lw + ui.px(4.0));
        ui.text(vf, vx, cy, sh, value);
        labelled(
            ui,
            name,
            Rect::new(cx, cy, lw, sh),
            Rect::new(vx, cy, vw, sh),
        );
    }
    y += 3.0 * sh + ui.px(6.0);

    // The target, by name and distance (no health bar: the panel shows none), and the pet.
    let lf = ui.style(Face::Narrow9, t.faint, 0.14);
    let rh = ui.px(20.0);
    let tw = ui.text(lf, x0, y, rh, "TARGET");
    labelled(
        ui,
        "TARGET",
        Rect::new(x0, y, tw, rh),
        Rect::new(x0 + remote_label_w(ui), y, w - remote_label_w(ui), rh),
    );
    let (name, dist) = view.remote.target.clone().map_or_else(
        || ("None".to_owned(), String::new()),
        |(n, d)| (n, d.map_or_else(String::new, |d| format!("{d:.1} yd"))),
    );
    let nf = ui.style(
        Face::Narrow11,
        if view.remote.target.is_some() {
            t.text
        } else {
            t.faint
        },
        0.0,
    );
    let df = ui.style(Face::Dash9, t.dim, 0.0);
    let dw = ui.measure(&df, &dist);
    let clip = Rect::new(
        x0 + remote_label_w(ui),
        y,
        (w - (remote_label_w(ui) + ui.px(4.0)) - dw).max(1.0),
        rh,
    );
    ui.text_clipped(nf, x0 + remote_label_w(ui), y, rh, &name, clip);
    ui.text(df, x0 + w - dw, y, rh, &dist);
    y += rh;
    let tw = ui.text(lf, x0, y, rh, "PET");
    labelled(
        ui,
        "PET",
        Rect::new(x0, y, tw, rh),
        Rect::new(x0 + remote_label_w(ui), y, w - remote_label_w(ui), rh),
    );
    // The pet out with its time left, else the next combat essence and how it stands, and the
    // Pet switch for summoning, as RynthAi's Mini Remote has them.
    let mut right = x0 + w;
    if let Some(on) = view.remote.pet_summon {
        let kw = ui.px(36.0);
        let kh = ui.px(18.0);
        let key = Rect::new(right - kw, y + (rh - kh) / 2.0, kw, kh);
        let look = if on { Look::Lit } else { Look::Plain };
        if flat::key(ui, "remote pet", key, "Pet", look) {
            out.requests.push(Request::SummonPets(!on));
        }
        if ui.ctx.over_quiet(&key) {
            ui.tip(
                "Pet",
                &["Summon combat pets near monsters using the settings under Pets in the Items window."],
            );
        }
        right = key.x - ui.px(6.0);
    }
    if let Some((note, tone)) = &view.remote.pet_note {
        let ink = match tone {
            crate::PetTone::Good => fixed::ST_TEXT,
            crate::PetTone::Busy => fixed::GOLD,
            crate::PetTone::Low => fixed::HP_TEXT,
            crate::PetTone::Quiet => t.dim,
        };
        let nf = ui.style(Face::Dash9, ink, 0.0);
        let nw = ui.measure(&nf, note);
        right -= nw;
        ui.text(nf, right, y, rh, note);
        right -= ui.px(4.0);
    }
    let pet = view.remote.pet.as_deref().unwrap_or("None");
    let pf = ui.style(
        Face::Narrow11,
        if view.remote.pet.is_some() {
            t.text
        } else {
            t.faint
        },
        0.0,
    );
    let px = x0 + remote_label_w(ui);
    let clip = Rect::new(px, y, (right - px).max(1.0), rh);
    ui.text_clipped(pf, px, y, rh, pet, clip);
    y += rh + ui.px(6.0);

    // Reset the numbers, and the report.
    let bh = ui.px(22.0);
    let half = (w - ui.px(4.0)) / 2.0;
    let reset = Rect::new(x0, y, half, bh);
    let off = |usable: bool| if usable { Look::Plain } else { Look::Off("") };
    if flat::key(
        ui,
        "reset xp",
        reset,
        "Reset XP",
        off(view.remote.can_reset),
    ) {
        out.requests.push(Request::ResetRates);
    }
    if ui.ctx.over_quiet(&reset) {
        ui.tip_text("Start the session's numbers again.");
    }
    let report = Rect::new(x0 + half + ui.px(4.0), y, half, bh);
    let tracker = Window::ExperienceTracker;
    let look = match (view.has(tracker), view.is_open(tracker)) {
        (false, _) => Look::Off(""),
        (true, true) => Look::Lit,
        (true, false) => Look::Plain,
    };
    if flat::key(ui, "rates", report, "Rates", look) {
        out.requests.push(Request::Toggle(tracker));
    }
    if ui.ctx.over_quiet(&report) {
        ui.tip_text("Show or hide the Experience Tracker window with detailed session statistics.");
    }
    y += bh + ui.px(6.0);

    // The loot profile.
    let row = view.file(FileKind::Loot).cloned().unwrap_or_default();
    let current = row
        .chosen
        .and_then(|i| row.items.get(i))
        .map_or("(none)", String::as_str);
    let tw = ui.text(lf, x0, y, bh, "LOOT");
    labelled(
        ui,
        "LOOT",
        Rect::new(x0, y, tw, bh),
        Rect::new(x0 + remote_label_w(ui), y, w - remote_label_w(ui), bh),
    );
    let field = Rect::new(x0 + remote_label_w(ui), y, w - remote_label_w(ui), bh);
    let look = if row.not.is_none() && list_open(state, FileKind::Loot, field) {
        Look::Lit
    } else {
        off(row.not.is_none())
    };
    let chosen = row
        .chosen
        .and_then(|i| row.items.get(i))
        .map(String::as_str);
    let click = flat::dropdown_hint(ui, "remote loot", field, chosen, "(none)", look);
    if ui.ctx.over_quiet(&field) {
        ui.tip("Loot profile", &[current, "Click: pick another."]);
    }
    if click {
        state.popup = Some((
            Popup::Pick(FileKind::Loot),
            (field.x, field.bottom() + ui.px(2.0)),
        ));
    }
    y += bh + ui.px(6.0);

    // Rebuff (both keys: Pyreal's recasts the item buffs and banes with the rest), and
    // Translate, which opens Chat Translate; it is left out where the host has none.
    let translate = view.remote.translate.as_ref();
    let keys = if translate.is_some() || view.unported {
        3
    } else {
        2
    };
    let n = f32::from(u8::try_from(keys).unwrap_or(3));
    let third = (w - (n - 1.0) * ui.px(4.0)) / n;
    for (i, (label, tip)) in [
        ("Rebuff", "Recast all buffs, including item buffs and banes. Right-click to cancel."),
        (
            "Full CFB",
            "Full CFB and Rebuff both recast all buffs, including item buffs and banes. Right-click to cancel.",
        ),
        ("Translate", "Translate chat."),
    ]
    .into_iter()
    .take(keys)
    .enumerate()
    {
        let fi = f32::from(u8::try_from(i).unwrap_or(0));
        let at = Rect::new(x0 + fi * (third + ui.px(4.0)), y, third, bh);
        let rebuffs = i < 2;
        if !rebuffs {
            if let Some((on, says)) = translate {
                let look = if *on { Look::Lit } else { Look::Plain };
                if flat::key(ui, &format!("remote {label}"), at, label, look) {
                    out.requests.push(Request::Toggle(Window::Translate));
                }
                if ui.ctx.over_quiet(&at) {
                    ui.tip("Chat Translate", &["Open Chat Translate.", says]);
                }
                continue;
            }
        }
        let usable = rebuffs && view.buffing.on;
        // The right-click first: the key takes it otherwise.
        if usable && ui.ctx.input.right_clicked(&at) {
            out.requests.push(Request::ForceRebuff(false));
        }
        if flat::key(ui, &format!("remote {label}"), at, label, off(usable)) {
            out.requests.push(Request::ForceRebuff(true));
        }
        if ui.ctx.over_quiet(&at) {
            let why = if !rebuffs {
                Some(NOT_YET)
            } else if usable {
                None
            } else {
                Some(crate::dash::REBUFF_OFF)
            };
            match why {
                Some(why) => ui.tip(label, &[tip, why]),
                None => ui.tip(label, &[tip]),
            }
        }
    }
}

// ── Recharge ──────────────────────────────────────────────────────────

/// RynthAi's Recharge settings by its groups, in the drawer's two columns: its Recharge tab,
/// Replenish Vitals from its menu, and the two recharge settings of its Spell Combat tab.
const RECHARGE: [&[(&str, &[Setting])]; 2] = [
    &[
        (
            "SELF VITALS",
            &[
                Setting::HealAt,
                Setting::EmergencyHealAt,
                Setting::StaminaToHealthAt,
                Setting::StaminaToHealthStamina,
                Setting::RestamAt,
                Setting::RestamTo,
                Setting::GetManaAt,
            ],
        ),
        (
            "SPELL COMBAT",
            &[Setting::RecoveryRetry, Setting::FailsafeRecall],
        ),
    ],
    &[
        (
            "TOP-OFF VITALS",
            &[Setting::TopHp, Setting::TopStam, Setting::TopMana],
        ),
        (
            "REPLENISH VITALS",
            &[
                Setting::ReplenishHealth,
                Setting::ReplenishStamina,
                Setting::ReplenishMana,
            ],
        ),
        (
            "HELPER SETTINGS",
            &[
                Setting::HealOthers,
                Setting::RestamOthers,
                Setting::InfuseOthers,
            ],
        ),
    ],
];

/// The Recharge drawer's columns' widths: the left holds the long names with their boxes.
const RECHARGE_W: [f32; 2] = [266.0, 222.0];
/// The space between them.
const COLUMN_GAP: f32 = 12.0;

/// The Recharge drawer's column `s` is in, or `None` for a setting of another drawer.
fn recharge_column(s: Setting) -> Option<usize> {
    RECHARGE
        .iter()
        .position(|column| column.iter().any(|(_, list)| list.contains(&s)))
}

fn recharge(ui: &mut Ui<'_, '_, '_>, view: &View, out: &mut Output, x0: f32, y: f32) {
    let mut x = x0;
    for (column, width) in RECHARGE.into_iter().zip(RECHARGE_W) {
        let w = ui.px(width);
        let mut y = y;
        for (title, list) in column {
            y = section(ui, title, x, y, w);
            for s in *list {
                y = setting_row(ui, view, out, (Drawer::Recharge, *s), x, y, w);
            }
        }
        x += w + ui.px(COLUMN_GAP);
    }
}

// ── My settings ───────────────────────────────────────────────────────

const PIN_EMPTY: &str = "Click + to pin frequently used settings.";

#[allow(clippy::too_many_arguments)]
fn pinned(
    ui: &mut Ui<'_, '_, '_>,
    view: &View,
    state: &mut State,
    out: &mut Output,
    x0: f32,
    mut y: f32,
    w: f32,
) {
    let t = ui.t;
    if state.prefs.pinned.is_empty() {
        let f = ui.style(Face::Narrow11, t.faint, 0.0);
        let lines = ui.p.wrap(&f, PIN_EMPTY, w);
        let lh = ui.p.line_height(&f);
        for l in lines {
            ui.text(f, x0, y, lh, &l);
            y += lh;
        }
        return;
    }
    for s in state.prefs.pinned.clone() {
        y = setting_row(ui, view, out, (Drawer::Pinned, s), x0, y, w);
    }
}

/// The colour a greyed control's word is drawn in.
#[must_use]
pub const fn greyed(t: &Theme) -> Argb {
    t.faint
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_number_lands_on_its_steps_and_nonsense_is_no_number() {
        assert_eq!(typed_number(" 35 ", 1.0, 200.0, 1.0), Some(35.0));
        assert_eq!(typed_number("999", 1.0, 200.0, 1.0), Some(200.0));
        assert_eq!(typed_number("1,25", 0.5, 2.0, 0.25), Some(1.25));
        assert_eq!(typed_number("", 1.0, 200.0, 1.0), None);
        assert_eq!(typed_number("inf", 1.0, 200.0, 1.0), None);
        assert_eq!(number(27.0, 1.0), "27");
        assert_eq!(number(3.0, 0.1), "3.0");
        assert_eq!(number(1.25, 0.25), "1.25");
    }

    #[test]
    fn a_setting_lands_on_its_steps_within_its_range() {
        assert!((snap(7.37, 0.5, 20.0, 0.1) - 7.4).abs() < 1e-4);
        assert!((snap(1.1, 0.5, 2.0, 0.25) - 1.0).abs() < 1e-4);
        assert!((snap(300.0, 1.0, 200.0, 1.0) - 200.0).abs() < 1e-4);
    }

    #[test]
    fn a_drawer_moved_to_the_other_edge_opens_there_and_closes_its_side() {
        let mut s = State::default();
        let mut out = Output::default();
        toggle(&mut s, Drawer::Ranges, &mut out);
        assert_eq!(s.prefs.left, Some(Drawer::Ranges));
        toggle(&mut s, Drawer::Files, &mut out);
        assert_eq!(s.prefs.left, Some(Drawer::Files));
        move_side(&mut s, Drawer::Files, &mut out);
        assert_eq!(s.prefs.left, None);
        assert_eq!(side_of(&s, Drawer::Files), Side::Right);
        assert_eq!(s.prefs.right, Some(Drawer::Files));
        toggle(&mut s, Drawer::Files, &mut out);
        move_side(&mut s, Drawer::Files, &mut out);
        assert_eq!((s.prefs.left, s.prefs.right), (None, None));
        assert!(out.prefs_changed);
    }
}
