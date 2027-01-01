//! The panel's popups, as RynthAi's draws them: the options menu (opacity, size, the features'
//! shortcuts, what the panel shows), the character windows, a tab's side menu, a Loaded files
//! row's list and file menu, and My settings' pin list.
//!
//! Each is a box in the panel's colours with RynthAi's menu rows; a row the host has nothing
//! behind is greyed and says so.

use pyreal_ui_kit::draw::Rect;

use crate::dash::{show, slot};
use crate::drawers::{self, NOT_YET};
use crate::flat::{self, Look};
use crate::glyphs::Glyph;
use crate::icons::Canvas;
use crate::interface::{
    Drawer, FileAct, FileKind, FileRow, FileVerb, Output, Popup, Request, Setting, Side, State,
    View, Window,
};
use crate::theme::Theme;
use crate::ui::{Face, Ui};

const PAD: f32 = 5.0;
const ITEM_H: f32 = 24.0;
/// A group's name and hairline in the options menu, and the room above them.
const GROUP_H: f32 = 24.0;
const GROUP_TOP: f32 = 8.0;
/// Where a row's label starts, the room right of its column, and the least gap between the two.
const LABEL_X: f32 = 26.0;
const HINT_RIGHT: f32 = 8.0;
const HINT_GAP: f32 = 12.0;

/// What a menu row does.
#[derive(Debug, Clone)]
enum Act {
    Ask(Request),
    Prefs(fn(&mut State)),
    Drawer(Drawer),
    /// Open another popup where this one hangs, its name box holding the text given.
    Open(Popup, String),
    /// Nothing behind it here.
    None,
    /// Not ported to Pyreal yet: greyed, and left out of builds without the `unported` feature.
    Unported,
    /// Not usable now, and why (its tooltip).
    Not(String),
}

/// A menu row.
struct Item {
    icon: Glyph,
    label: String,
    hint: String,
    tip: String,
    act: Act,
}

impl Item {
    fn new(icon: Glyph, label: &str, hint: &str, tip: &str, act: Act) -> Self {
        Self {
            icon,
            label: label.to_owned(),
            hint: hint.to_owned(),
            tip: tip.to_owned(),
            act,
        }
    }
}

/// The open popup, over the panel and its drawers.
pub fn frame(ui: &mut Ui<'_, '_, '_>, view: &View, state: &mut State, out: &mut Output) {
    // The presses held back from what lies under the popup are the popup's.
    if let Some(m) = state.masked.take() {
        m.give(ui.ctx.input);
    }
    if !matches!(state.popup, Some((Popup::Pick(_), _))) {
        state.pick_for = None;
    }
    let Some((popup, at)) = state.popup else {
        state.popup_rect = None;
        return;
    };
    // A press outside the popup closes it (one that opened another leaves that one open).
    if state.popup_close.take() == Some(popup) {
        state.popup = None;
        state.popup_rect = None;
        return;
    }
    // Open, it is over every tooltip of what lies outside it: only its own show.
    ui.clear_tip();
    let rect = match popup {
        Popup::Options => options(ui, view, state, out, at),
        Popup::Char => list(
            ui,
            state,
            out,
            at,
            200.0,
            &ported_only(view, char_items(view)),
        ),
        Popup::Side(d) => {
            let right = drawers::side_of(state, d) == Side::Right;
            let items = [Item::new(
                if right {
                    Glyph::ArrowLeft
                } else {
                    Glyph::ArrowRight
                },
                if right {
                    "Move to the left edge"
                } else {
                    "Move to the right edge"
                },
                "",
                "Move this tab to the opposite edge of the dashboard.",
                Act::Drawer(d),
            )];
            list(ui, state, out, at, 170.0, &items)
        }
        Popup::Pick(kind) => pick(ui, view, state, out, at, kind),
        Popup::Files(kind) => list(ui, state, out, at, 190.0, &file_items(view, kind)),
        Popup::Name(kind, verb) => name_box(ui, view, state, out, at, kind, verb),
        Popup::Confirm(kind, verb) => confirm(ui, view, state, out, at, kind, verb),
        Popup::Pins => pins(ui, state, out, at),
        Popup::Hunt => crate::hunt::window(ui, view, state, out, at),
    };
    // Escape closes a menu or list that didn't take it itself; the Outdoor Hunt window's number
    // boxes see it without taking it.
    if popup != Popup::Hunt && ui.ctx.input.take_key(pyreal_ui_kit::input::vk::ESCAPE) {
        state.popup = None;
        state.popup_rect = None;
        return;
    }
    ui.ctx.input.popup(rect);
    state.popup_rect = Some(rect);
}

/// Where a box `w` by `h` hangs from `at`, kept inside the screen.
fn place(ui: &Ui<'_, '_, '_>, at: (f32, f32), w: f32, h: f32) -> (f32, f32) {
    let screen = ui.p.screen;
    let x = at.0.min(screen.0 - w).max(0.0).round();
    let y = at.1.min(screen.1 - h).max(0.0).round();
    (x, y)
}

/// The box's ground and frame. Under the drawn ground, a flat fill in the ground's colour (all
/// but the rounded corners) hides what lies under the popup, which the drawn ground's slight
/// see-through lets show.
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
    c.add_rect((r.x, r.y), (r.right(), r.bottom()), t.line, ui.px(4.0), 1.0);
}

/// A menu row at `y`: true when chosen.
fn item_row(ui: &mut Ui<'_, '_, '_>, c: &mut Canvas, it: &Item, x: f32, y: f32, w: f32) -> bool {
    let t = ui.t;
    let h = ui.px(ITEM_H);
    let r = Rect::new(x, y, w, h);
    let usable = !matches!(it.act, Act::None | Act::Not(_) | Act::Unported);
    let hit = ui.hit(&format!("menu {}", it.label), r, usable);
    if hit.over {
        if usable {
            if !it.tip.is_empty() {
                ui.tip_text(&it.tip);
            }
        } else {
            let (head, rest) = it.tip.split_once('\n').unwrap_or((&it.tip, ""));
            let mut lines: Vec<&str> = vec![rest];
            lines.retain(|l| !l.is_empty());
            lines.push(match &it.act {
                Act::Not(why) => why,
                _ => NOT_YET,
            });
            ui.tip(if head.is_empty() { &it.label } else { head }, &lines);
        }
    }
    if hit.over && usable {
        c.add_rect_filled((x, y), (x + w, y + h), t.key, ui.px(3.0));
    }
    let fg = if usable {
        if hit.over {
            t.text
        } else {
            t.dim
        }
    } else {
        t.faint
    };
    ui.glyph(c, it.icon, (x + ui.px(6.0), y), (ui.px(14.0), h), 13.0, fg);
    let lf = ui.style(Face::Narrow11, if usable { t.text } else { t.faint }, 0.0);
    ui.text(lf, x + ui.px(LABEL_X), y, h, &it.label);
    if !it.hint.is_empty() {
        let hf = ui.style(Face::Dash9, t.faint, 0.0);
        let hw = ui.measure(&hf, &it.hint);
        ui.text(hf, x + w - ui.px(HINT_RIGHT) - hw, y, h, &it.hint);
    }
    hit.click && usable
}

/// A menu's width: `w` RynthAi pixels, or wider where a row's label and its column need it.
fn fit_width<'i>(ui: &Ui<'_, '_, '_>, w: f32, items: impl IntoIterator<Item = &'i Item>) -> f32 {
    let lf = ui.style(Face::Narrow11, ui.t.text, 0.0);
    let hf = ui.style(Face::Dash9, ui.t.faint, 0.0);
    let widest = items
        .into_iter()
        .map(|it| {
            let hint = if it.hint.is_empty() {
                0.0
            } else {
                ui.px(HINT_GAP) + ui.measure(&hf, &it.hint)
            };
            ui.px(LABEL_X) + ui.measure(&lf, &it.label) + hint + ui.px(HINT_RIGHT)
        })
        .fold(0.0, f32::max);
    ui.px(w).max((widest + 2.0 * ui.px(PAD)).ceil())
}

/// A group's name, small and faint, with a hairline from it to the right edge; where its rows
/// start.
fn group(ui: &mut Ui<'_, '_, '_>, c: &mut Canvas, name: &str, x: f32, y: f32, w: f32) -> f32 {
    let f = ui.style(Face::Narrow9, ui.t.faint, 0.16);
    let (top, h) = (y + ui.px(GROUP_TOP), ui.px(GROUP_H - GROUP_TOP - 3.0));
    let after = x + ui.px(6.0) + ui.text(f, x + ui.px(6.0), top, h, name) + ui.px(6.0);
    let ly = (top + h * 0.5 - ui.px(0.75)).round() + 0.5;
    c.add_line((after, ly), (x + w - ui.px(6.0), ly), ui.t.line, 1.0);
    y + ui.px(GROUP_H)
}

fn act(state: &mut State, out: &mut Output, a: Act) {
    match a {
        Act::Ask(r) => out.requests.push(r),
        Act::Open(p, text) => {
            let at = state.popup.map_or((0.0, 0.0), |(_, at)| at);
            state.file_name = text;
            state.file_focus = NAME_BOX;
            state.popup = Some((p, at));
        }
        Act::Prefs(f) => {
            f(state);
            out.prefs_changed = true;
        }
        Act::Drawer(d) => {
            if state
                .popup
                .is_some_and(|(p, _)| matches!(p, Popup::Side(_)))
            {
                drawers::move_side(state, d, out);
            } else {
                drawers::toggle(state, d, out);
            }
        }
        Act::None | Act::Not(_) | Act::Unported => {}
    }
}

/// `items` without the ones not ported yet, unless the host shows them.
fn ported_only(view: &View, mut items: Vec<Item>) -> Vec<Item> {
    if !view.unported {
        items.retain(|i| !matches!(i.act, Act::Unported));
    }
    items
}

/// A plain menu of `items`, `w` RynthAi pixels wide or as wide as its rows need.
fn list(
    ui: &mut Ui<'_, '_, '_>,
    state: &mut State,
    out: &mut Output,
    at: (f32, f32),
    w: f32,
    items: &[Item],
) -> Rect {
    let w = fit_width(ui, w, items);
    let pad = ui.px(PAD);
    let n = f32::from(u16::try_from(items.len()).unwrap_or(u16::MAX));
    let h = 2.0 * pad + n * ui.px(ITEM_H);
    let (x, y) = place(ui, at, w, h);
    let r = Rect::new(x, y, w, h);
    let mut g = Canvas::new();
    ground(ui, &mut g, r);
    show(ui, state, slot::POPUP, &g.ops, r);
    let mut c = Canvas::new();
    let mut iy = y + pad;
    let mut chosen = None;
    for it in items {
        if item_row(ui, &mut c, it, x + pad, iy, w - 2.0 * pad) {
            chosen = Some(it.act.clone());
        }
        iy += ui.px(ITEM_H);
    }
    show(ui, state, slot::POPUP_ART, &c.ops, r);
    ui.flush_text();
    if let Some(a) = chosen {
        // A row that opens another popup leaves that one open, where this one hung.
        let opens = matches!(a, Act::Open(..));
        act(state, out, a);
        if !opens {
            state.popup = None;
        }
    }
    r
}

// ── Options ───────────────────────────────────────────────────────────

/// The options menu's Pop out row, or its Dock row while the dashboard is out.
fn pop_out_item(view: &View) -> Item {
    let tip = "Open the dashboard in a separate window.";
    match (&view.pop_out.not, view.pop_out.on) {
        (Some(why), _) => Item::new(
            Glyph::ArrowSquareOut,
            "Pop Out",
            "",
            tip,
            Act::Not(why.clone()),
        ),
        (None, true) => Item::new(
            Glyph::ArrowSquareOut,
            "Dock",
            "",
            "Put the dashboard back in the game's window.",
            Act::Ask(Request::PopOut(false)),
        ),
        (None, false) => Item::new(
            Glyph::ArrowSquareOut,
            "Pop Out",
            "",
            tip,
            Act::Ask(Request::PopOut(true)),
        ),
    }
}

/// The options menu's groups in order, each a name and its rows, without the empty ones.
fn options_items(view: &View, state: &State) -> Vec<(&'static str, Vec<Item>)> {
    let has = |w| view.has(w);
    let open_or_none = |w: Window| {
        if has(w) {
            Act::Ask(Request::Toggle(w))
        } else {
            Act::None
        }
    };
    let open_or_unported = |w: Window| {
        if has(w) {
            Act::Ask(Request::Toggle(w))
        } else {
            Act::Unported
        }
    };
    let look = vec![
        pop_out_item(view),
        switch_item(view, Glyph::Battery, Setting::LowPowerBackground),
    ];
    let fight = vec![
        switch_item(view, Glyph::Crosshair, Setting::FightSelected),
        switch_item(view, Glyph::Flask, Setting::DebuffAll),
        replenish_item(view),
        Item::new(
            Glyph::Sword,
            drawers::spec(Setting::DirtyFighting).0,
            on_or_off(view.setting(Setting::DirtyFighting).map(|v| v > 0.5)),
            drawers::spec(Setting::DirtyFighting).2,
            open_or_none(Window::DirtyFighting),
        ),
    ];
    let windows = vec![
        Item::new(
            Glyph::Magnifier,
            "Find a Feature",
            "/ra find",
            "Open Find a Feature to search by name or function and go directly to a result.",
            open_or_unported(Window::FindFeature),
        ),
        Item::new(
            Glyph::Battery,
            "Active Gear",
            "/ra gear",
            "Which worn items have their magic on, their mana and how long it lasts.",
            open_or_none(Window::ActiveGear),
        ),
        Item::new(
            Glyph::MapTrifold,
            "RynthVision",
            "/rv show",
            "Slope and water overlays, the radar range ring, the dungeon light, world markers and gains over your character.",
            open_or_none(Window::RynthVision),
        ),
        Item::new(
            Glyph::Stairs,
            "Dungeon Atlas",
            "/ra atlas",
            "The map of any dungeon, found by its name, with everything in it marked.",
            open_or_none(Window::DungeonAtlas),
        ),
        Item::new(
            Glyph::Hourglass,
            "Timed Commands",
            "/ra timed",
            "Set chat commands to run at regular intervals.",
            open_or_unported(Window::TimedCommands),
        ),
        Item::new(
            Glyph::SquaresFour,
            "Command Buttons",
            "/ra buttons",
            "Buttons that say a command.",
            open_or_none(Window::CommandButtons),
        ),
        Item::new(
            Glyph::Sun,
            "Day/Night Timer",
            "/ra daynight",
            "A small timer on the screen: day or night in Dereth now, and the real time until the next dawn or dusk.",
            open_or_none(Window::DayNight),
        ),
        Item::new(
            Glyph::DotsSixVertical,
            "RynthCore Bar",
            "/ra bar",
            "A row of small icons on the screen that opens and closes RynthSuite's windows.",
            open_or_none(Window::Bar),
        ),
        Item::new(
            Glyph::Coins,
            "Trade Shop",
            "/ra tradeshop",
            "Open Trade Shop to sell items and respond to buyers' tells.",
            open_or_unported(Window::TradeShop),
        ),
    ];
    let stuck = vec![
        Item::new(
            Glyph::Info,
            "Why Is It Doing That?",
            "/ra why",
            "Says in chat what the macro is doing and why.",
            Act::Ask(Request::Why),
        ),
        Item::new(
            Glyph::X,
            "Clear Busy",
            "/ra clearbusy",
            "Clear the busy state and stop the character at its current location.",
            Act::Ask(Request::ClearBusy),
        ),
    ];
    let on = |b: bool| if b { "ON" } else { "OFF" };
    let shows = vec![
        Item::new(
            Glyph::Info,
            "Show Bot Activity",
            on(state.prefs.show_activity),
            "Show the macro's current action below the header.",
            Act::Prefs(|s| s.prefs.show_activity = !s.prefs.show_activity),
        ),
        Item::new(
            Glyph::Hourglass,
            "Show FPS and Timers",
            on(state.prefs.show_footer),
            "The footer: frame rate, version and uptimes.",
            Act::Prefs(|s| s.prefs.show_footer = !s.prefs.show_footer),
        ),
    ];
    [
        ("LOOK", look),
        ("FIGHT", fight),
        ("WINDOWS", windows),
        ("WHEN STUCK", stuck),
        ("SHOW", shows),
    ]
    .into_iter()
    .map(|(name, items)| (name, ported_only(view, items)))
    .filter(|(_, items)| !items.is_empty())
    .collect()
}

/// A switch's state as its row shows it; nothing while the host hasn't it.
const fn on_or_off(on: Option<bool>) -> &'static str {
    match on {
        Some(true) => "ON",
        Some(false) => "OFF",
        None => "",
    }
}

/// A setting of the Settings window as an ON or OFF row: greyed while the host hasn't it.
fn switch_item(view: &View, icon: Glyph, s: Setting) -> Item {
    let (label, _, tip) = drawers::spec(s);
    let on = view.setting(s).map(|v| v > 0.5);
    Item::new(
        icon,
        label,
        on_or_off(on),
        &format!("{tip}\nThe same switch is in the Settings window."),
        on.map_or_else(
            || Act::Not("It is set once a character is in the world.".to_owned()),
            |on| Act::Ask(Request::Set(s, if on { 0.0 } else { 1.0 })),
        ),
    )
}

/// Replenish Vitals: health, stamina and mana switched together. SOME when the Recharge drawer
/// has only some of them on.
fn replenish_item(view: &View) -> Item {
    let ticked: Vec<bool> = [
        Setting::ReplenishHealth,
        Setting::ReplenishStamina,
        Setting::ReplenishMana,
    ]
    .into_iter()
    .filter_map(|s| view.setting(s))
    .map(|v| v > 0.5)
    .collect();
    let all = !ticked.is_empty() && ticked.iter().all(|t| *t);
    let hint = match (ticked.is_empty(), all, ticked.contains(&true)) {
        (true, ..) => "",
        (_, true, _) => "ON",
        (_, _, true) => "SOME",
        _ => "OFF",
    };
    Item::new(
        Glyph::Cross,
        "Replenish Vitals",
        hint,
        "Automatically restore health, stamina and mana. Toggle each vital under Recharge. Turning this off keeps your settings and leaves Emergency Heal At active.",
        if ticked.is_empty() {
            Act::None
        } else {
            Act::Ask(Request::Replenish(!all))
        },
    )
}

fn options(
    ui: &mut Ui<'_, '_, '_>,
    view: &View,
    state: &mut State,
    out: &mut Output,
    at: (f32, f32),
) -> Rect {
    let pad = ui.px(PAD);
    let groups = options_items(view, state);
    let rows = || groups.iter().flat_map(|(_, items)| items);
    let w = fit_width(ui, 232.0, rows());
    let step_h = ui.px(24.0);
    let count = |n: usize| f32::from(u16::try_from(n).unwrap_or(u16::MAX));
    let h = 2.0 * pad
        + 2.0 * step_h
        + count(groups.len()) * ui.px(GROUP_H)
        + count(rows().count()) * ui.px(ITEM_H);
    // Hung from the ⋯ button's right edge.
    let (x, y) = place(ui, (at.0 - w, at.1), w, h);
    let r = Rect::new(x, y, w, h);
    let mut g = Canvas::new();
    ground(ui, &mut g, r);
    show(ui, state, slot::POPUP, &g.ops, r);
    let mut c = Canvas::new();
    let (ix, iw) = (x + pad, w - 2.0 * pad);
    let mut iy = y + pad;

    // OPACITY and SIZE, each stepped.
    let opacity = pyreal_primitives::num::to_i32(state.prefs.opacity * 100.0);
    if let Some(v) = step_row(
        ui,
        &mut c,
        "OPACITY",
        &format!("{opacity}%"),
        opacity,
        (10, 100),
        10,
        ix,
        iy,
        iw,
    ) {
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: 10 to 100.
        let o = v as f32 / 100.0;
        state.prefs.opacity = o;
        out.prefs_changed = true;
    }
    iy += step_h;
    let size = i32::try_from(state.prefs.size).unwrap_or(100);
    if let Some(v) = step_row(
        ui,
        &mut c,
        "SIZE",
        &format!("{size}%"),
        size,
        (50, 200),
        10,
        ix,
        iy,
        iw,
    ) {
        state.prefs.size = u32::try_from(v).unwrap_or(100);
        out.prefs_changed = true;
    }
    iy += step_h;
    let mut chosen = None;
    for (name, items) in &groups {
        iy = group(ui, &mut c, name, ix, iy, iw);
        for it in items {
            if item_row(ui, &mut c, it, ix, iy, iw) {
                chosen = Some(it.act.clone());
            }
            iy += ui.px(ITEM_H);
        }
    }
    show(ui, state, slot::POPUP_ART, &c.ops, r);
    ui.flush_text();
    if let Some(a) = chosen {
        // The show switches leave the menu open, as RynthAi's do.
        let stays = matches!(a, Act::Prefs(_));
        act(state, out, a);
        if !stays {
            state.popup = None;
        }
    }
    r
}

/// A stepped row: its label, − value +. The new value when stepped.
#[allow(clippy::too_many_arguments)]
fn step_row(
    ui: &mut Ui<'_, '_, '_>,
    c: &mut Canvas,
    label: &str,
    value: &str,
    v: i32,
    (lo, hi): (i32, i32),
    step: i32,
    x: f32,
    y: f32,
    w: f32,
) -> Option<i32> {
    let t = ui.t;
    let h = ui.px(24.0);
    let lf = ui.style(Face::Narrow9, t.faint, 0.16);
    ui.text(lf, x + ui.px(6.0), y, h, label);
    let s = ui.px(18.0);
    let vw = ui.px(40.0);
    let plus = Rect::new(x + w - ui.px(4.0) - s, y + (h - s) * 0.5, s, s);
    let minus = Rect::new(plus.x - vw - s, plus.y, s, s);
    let mut got = None;
    for (r, g, d, name) in [
        (minus, Glyph::Minus, -step, "less"),
        (plus, Glyph::Plus, step, "more"),
    ] {
        let can = (v + d).clamp(lo, hi) != v;
        let hit = ui.hit(&format!("{label} {name}"), r, can);
        c.add_rect_filled((r.x, r.y), (r.right(), r.bottom()), t.key, ui.px(3.0));
        c.add_rect((r.x, r.y), (r.right(), r.bottom()), t.line, ui.px(3.0), 1.0);
        let fg = if !can {
            t.faint
        } else if hit.over {
            t.text
        } else {
            t.dim
        };
        ui.glyph(c, g, (r.x, r.y), (r.w, r.h), 10.0, fg);
        if hit.click {
            got = Some((v + d).clamp(lo, hi));
        }
    }
    let vf = ui.style(Face::Dash10, t.text, 0.0);
    let tw = ui.measure(&vf, value);
    ui.text(vf, minus.right() + (vw - tw) * 0.5, y, h, value);
    got
}

// ── Character windows ─────────────────────────────────────────────────

fn char_items(view: &View) -> Vec<Item> {
    let win = |icon, label: &str, w: Window| {
        let act = if view.has(w) {
            Act::Ask(Request::Toggle(w))
        } else {
            Act::None
        };
        Item::new(
            icon,
            label,
            if view.is_open(w) { "OPEN" } else { "" },
            "",
            act,
        )
    };
    // RynthOracle's: its command stands where the others say they are open.
    let oracle = |icon, label: &str, command: &str, w: Window| {
        let act = if view.has(w) {
            Act::Ask(Request::Toggle(w))
        } else {
            Act::None
        };
        let says = if view.is_open(w) { "OPEN" } else { command };
        Item::new(icon, label, says, "", act)
    };
    let mut items = vec![
        oracle(Glyph::User, "Character", "/ro character", Window::Character),
        Item::new(
            Glyph::SquaresFour,
            "Mini Remote",
            "",
            "The Mini Remote drawer.",
            Act::Drawer(Drawer::Remote),
        ),
        win(Glyph::Sparkle, "Spells", Window::Spells),
        oracle(Glyph::Scroll, "Quests", "/ro", Window::Quests),
        oracle(Glyph::Hourglass, "Quest Timers", "/ro timers", Window::QuestTimers),
        Item::new(
            Glyph::Heart,
            "Pets",
            "/ra pets",
            "Open Pets in the Items window to view essences, combat pet summon order, healing pets and cosmetic pets.",
            if view.has(Window::Pets) {
                Act::Ask(Request::Open(Window::Pets))
            } else {
                Act::None
            },
        ),
        Item::new(
            Glyph::Flask,
            "Crafting",
            "/ra kits",
            "Opens the Crafting window: Auto-confirm crafting, and Make Kits for Plentiful Healing Kits.",
            if view.has(Window::Crafting) {
                Act::Ask(Request::Toggle(Window::Crafting))
            } else {
                Act::Unported
            },
        ),
        oracle(Glyph::User, "Fellowship", "/ro fellowship", Window::Fellowship),
        win(Glyph::Star, "Skills", Window::Skills),
        win(Glyph::Backpack, "Inventory", Window::Inventory),
        Item::new(
            Glyph::SortAscending,
            "Item Count",
            "",
            "Enable Item Counts and open Inventory. Right-click an item to track it on screen.",
            if view.has(Window::ItemCounts) {
                Act::Ask(Request::Open(Window::ItemCounts))
            } else {
                Act::None
            },
        ),
        Item::new(
            Glyph::Globe,
            "Global Inventory",
            "/ra ginv",
            "Search Global Inventory for items carried or equipped by your characters and items in storage containers they have opened.",
            if view.has(Window::GlobalInventory) {
                Act::Ask(Request::Toggle(Window::GlobalInventory))
            } else {
                Act::Unported
            },
        ),
    ];
    // A server's own window shows only on its server.
    if view.has(Window::DreamWeave) {
        items.push(Item::new(
            Glyph::Globe,
            "DreamWeave",
            if view.is_open(Window::DreamWeave) { "OPEN" } else { "" },
            "DreamWeave's own window: the server, its bank, your offline bonus, the leaderboards and your class ability points.",
            Act::Ask(Request::Toggle(Window::DreamWeave)),
        ));
    }
    items
}

// ── Loaded files ──────────────────────────────────────────────────────

/// A file menu's verb as its row says it.
#[must_use]
pub const fn verb_words(v: FileVerb) -> &'static str {
    match v {
        FileVerb::Save => "Save",
        FileVerb::SaveAs => "Save As",
        FileVerb::New => "New",
        FileVerb::Rename => "Rename",
        FileVerb::Delete => "Move to Deleted",
        FileVerb::Folder => "Open folder",
        FileVerb::Reload => "Reload",
        FileVerb::Import => "Import",
    }
}

/// A row's file in words.
#[must_use]
pub const fn kind_words(k: FileKind) -> &'static str {
    match k {
        FileKind::Profile => "profile",
        FileKind::Nav => "route",
        FileKind::Loot => "loot profile",
        FileKind::Meta => "meta",
        FileKind::Buffs => "buff profile",
        FileKind::Layout => "layout",
    }
}

/// Whether Reload asks first: it puts back what changed since the file was saved.
const fn reload_asks(k: FileKind) -> bool {
    matches!(k, FileKind::Profile | FileKind::Layout)
}

/// The extensions a file's name may end in, left out where names are typed and compared.
const EXTENSIONS: [&str; 5] = [".toml", ".nav", ".utl", ".met", ".af"];

/// A file's name without its extension.
#[must_use]
pub fn stem(name: &str) -> &str {
    let lower = name.to_ascii_lowercase();
    for ext in EXTENSIONS {
        if lower.len() > ext.len() && lower.ends_with(ext) {
            return &name[..name.len() - ext.len()];
        }
    }
    name
}

/// What the name typed comes to for a file menu's `verb` on `row`: `Ok(true)` when Save As would
/// replace another file (it asks first), `Ok(false)` when it can be used as it is, else why not.
///
/// # Errors
/// Nothing is typed, it is the file's name already, or New or Rename would take another's.
pub fn name_check(
    row: &FileRow,
    kind: FileKind,
    verb: FileVerb,
    typed: &str,
) -> Result<bool, String> {
    let t = stem(typed.trim()).trim();
    if t.is_empty() {
        return Err("Type a name.".into());
    }
    let current = row.current().map(stem);
    if current == Some(t) {
        return Err(match verb {
            FileVerb::SaveAs => "That is its name now: Save keeps it.".into(),
            _ => "That is its name now.".into(),
        });
    }
    let other = row
        .items
        .iter()
        .enumerate()
        .any(|(i, n)| Some(i) != row.chosen && stem(n).eq_ignore_ascii_case(t));
    match (verb, other) {
        (FileVerb::SaveAs, true) => Ok(true),
        (_, true) => Err(format!(
            "There is a {} of that name: pick another.",
            kind_words(kind)
        )),
        _ => Ok(false),
    }
}

fn file_items(view: &View, kind: FileKind) -> Vec<Item> {
    let row = view.file(kind).cloned().unwrap_or_default();
    let word = kind_words(kind);
    let current = row.current().unwrap_or_default();
    let act = |v: FileVerb, then: Act| {
        if row.can(v) {
            then
        } else if let Some(why) = row.why_not(v) {
            Act::Not(why.to_owned())
        } else {
            Act::None
        }
    };
    let open = |p: Popup, text: &str| Act::Open(p, text.to_owned());
    let mut items = vec![
        Item::new(
            Glyph::Files,
            "Save",
            "",
            &format!("Save the {word} in use to its file."),
            act(FileVerb::Save, Act::Ask(Request::File(kind, FileAct::Save))),
        ),
        Item::new(
            Glyph::Files,
            "Save As",
            "",
            &format!("Save the current {word} under a new name and switch to the copy."),
            act(
                FileVerb::SaveAs,
                open(Popup::Name(kind, FileVerb::SaveAs), ""),
            ),
        ),
        Item::new(
            Glyph::Plus,
            "New",
            "",
            &format!("Start a new {word}."),
            act(FileVerb::New, open(Popup::Name(kind, FileVerb::New), "")),
        ),
        Item::new(
            Glyph::Code,
            "Rename",
            "",
            &format!("Rename the {word} in use."),
            act(
                FileVerb::Rename,
                open(Popup::Name(kind, FileVerb::Rename), stem(current)),
            ),
        ),
        Item::new(
            Glyph::X,
            "Move to Deleted",
            "",
            &format!("Move the current {word} to the adjacent Deleted folder."),
            act(
                FileVerb::Delete,
                open(Popup::Confirm(kind, FileVerb::Delete), ""),
            ),
        ),
        Item::new(
            Glyph::ArrowSquareOut,
            "Open folder",
            "",
            "Open the folder these files are in.",
            act(FileVerb::Folder, Act::Ask(Request::OpenFolder(kind))),
        ),
        Item::new(
            Glyph::ArrowsClockwise,
            "Reload",
            "",
            &format!("Read the {word} in use again from its file."),
            act(
                FileVerb::Reload,
                if reload_asks(kind) {
                    open(Popup::Confirm(kind, FileVerb::Reload), "")
                } else {
                    Act::Ask(Request::Reload(kind))
                },
            ),
        ),
    ];
    if kind == FileKind::Profile {
        items.push(Item::new(
            Glyph::ArrowSquareIn,
            "Import",
            "",
            "Import a RynthAi (.json) or Virindi Tank (.usd) file as a new profile. Pyreal loads the profile immediately. Enabled features wait until you start the macro.",
            act(
                FileVerb::Import,
                Act::Ask(Request::File(kind, FileAct::Import)),
            ),
        ));
    }
    items
}

/// The name box's focus id in the kit's terms.
const NAME_BOX: u32 = 0x5259_4e03;

/// Close a file popup, its box letting go of the keyboard.
fn close_file_popup(state: &mut State) {
    state.popup = None;
    state.file_focus = 0;
}

/// Two keys at the foot of a popup: the first (yes) usable when `can`. Which was clicked.
#[allow(clippy::too_many_arguments)]
fn two_keys(
    ui: &mut Ui<'_, '_, '_>,
    yes: &str,
    no: &str,
    can: bool,
    x: f32,
    y: f32,
    w: f32,
) -> (bool, bool) {
    let h = ui.px(22.0);
    let kw = ui.px(76.0);
    let gap = ui.px(6.0);
    let no_r = Rect::new(x + w - kw, y, kw, h);
    let yes_r = Rect::new(no_r.x - gap - kw, y, kw, h);
    let look = if can { Look::Plain } else { Look::Off("") };
    let yes_hit = flat::key(ui, "file yes", yes_r, yes, look);
    let no_hit = flat::key(ui, "file no", no_r, no, Look::Plain);
    (yes_hit && can, no_hit)
}

/// The box a name is typed into for Save As, New or Rename: what the name comes to under it,
/// OK and Cancel. Enter is OK and Escape Cancel. Save As over another file asks first.
#[allow(clippy::too_many_arguments)]
fn name_box(
    ui: &mut Ui<'_, '_, '_>,
    view: &View,
    state: &mut State,
    out: &mut Output,
    at: (f32, f32),
    kind: FileKind,
    verb: FileVerb,
) -> Rect {
    let t = ui.t;
    if ui.ctx.input.take_key(pyreal_ui_kit::input::vk::ESCAPE) {
        close_file_popup(state);
        return Rect::new(at.0, at.1, 0.0, 0.0);
    }
    let row = view.file(kind).cloned().unwrap_or_default();
    let w = ui.px(260.0);
    let pad = ui.px(PAD) + ui.px(2.0);
    let line_h = ui.px(18.0);
    let box_h = ui.px(22.0);
    let h = 2.0 * pad + line_h + box_h + line_h + ui.px(6.0) + ui.px(22.0);
    let (x, y) = place(ui, at, w, h);
    let r = Rect::new(x, y, w, h);
    let mut g = Canvas::new();
    ground(ui, &mut g, r);
    show(ui, state, slot::POPUP, &g.ops, r);
    let iw = w - 2.0 * pad;
    let mut iy = y + pad;
    let word = kind_words(kind);
    let title = match verb {
        FileVerb::SaveAs => format!("Save As: the {word}'s new name"),
        FileVerb::Rename => format!("Rename the {word} to"),
        _ => format!("New: the new {word}'s name"),
    };
    let tf = ui.style(Face::Narrow11, t.text, 0.0);
    ui.text(tf, x + pad, iy, line_h, &title);
    iy += line_h;
    let field = Rect::new(x + pad, iy, iw, box_h);
    let entered = flat::entry(
        ui,
        "file name",
        field,
        &mut state.file_name,
        &mut state.file_focus,
        NAME_BOX,
        flat::Entry::words(),
    );
    iy += box_h;
    let check = name_check(&row, kind, verb, &state.file_name);
    let (said, colour) = match &check {
        Err(why) => (why.clone(), t.faint),
        Ok(true) => (
            "That name is taken: you'll be asked first.".to_owned(),
            t.dim,
        ),
        Ok(false) => (
            "Letters, digits, spaces, - _ and ' are kept.".to_owned(),
            t.faint,
        ),
    };
    let sf = ui.style(Face::Narrow10, colour, 0.0);
    ui.text_clipped(sf, x + pad, iy, line_h, &said, r);
    iy += line_h + ui.px(6.0);
    let ok_word = match verb {
        FileVerb::Rename => "Rename",
        FileVerb::New => "Make",
        _ => "Save",
    };
    let (ok, cancel) = two_keys(ui, ok_word, "Cancel", check.is_ok(), x + pad, iy, iw);
    ui.flush_text();
    if ok || (entered && check.is_ok()) {
        let name = state.file_name.trim().to_owned();
        match (verb, check) {
            (FileVerb::SaveAs, Ok(true)) => {
                state.popup = Some((Popup::Confirm(kind, FileVerb::SaveAs), at));
                state.file_focus = 0;
            }
            (FileVerb::SaveAs, _) => {
                out.requests.push(Request::File(
                    kind,
                    FileAct::SaveAs {
                        name,
                        replace: false,
                    },
                ));
                close_file_popup(state);
            }
            (FileVerb::Rename, _) => {
                out.requests
                    .push(Request::File(kind, FileAct::Rename(name)));
                close_file_popup(state);
            }
            _ => {
                out.requests.push(Request::File(kind, FileAct::New(name)));
                close_file_popup(state);
            }
        }
    } else if cancel {
        close_file_popup(state);
    }
    r
}

/// A file menu's yes or no: Move to Deleted, Save As over another file, Reload over changes.
#[allow(clippy::too_many_arguments)]
fn confirm(
    ui: &mut Ui<'_, '_, '_>,
    view: &View,
    state: &mut State,
    out: &mut Output,
    at: (f32, f32),
    kind: FileKind,
    verb: FileVerb,
) -> Rect {
    let t = ui.t;
    if ui.ctx.input.take_key(pyreal_ui_kit::input::vk::ESCAPE) {
        close_file_popup(state);
        return Rect::new(at.0, at.1, 0.0, 0.0);
    }
    let row = view.file(kind).cloned().unwrap_or_default();
    let current = row.current().unwrap_or("this file").to_owned();
    let typed = state.file_name.trim().to_owned();
    let (title, line, yes) = match verb {
        FileVerb::Delete => (
            format!("Move {current} to Deleted?"),
            "You can restore it from the Deleted folder.",
            "Move",
        ),
        FileVerb::SaveAs => (
            format!("Replace {typed}?"),
            "Its old copy is kept in the Deleted folder.",
            "Replace",
        ),
        _ => (
            format!("Read {current} again?"),
            "Discard changes since the last save.",
            "Reload",
        ),
    };
    let w = ui.px(270.0);
    let pad = ui.px(PAD) + ui.px(2.0);
    let line_h = ui.px(18.0);
    let h = 2.0 * pad + 2.0 * line_h + ui.px(6.0) + ui.px(22.0);
    let (x, y) = place(ui, at, w, h);
    let r = Rect::new(x, y, w, h);
    let mut g = Canvas::new();
    ground(ui, &mut g, r);
    show(ui, state, slot::POPUP, &g.ops, r);
    let iw = w - 2.0 * pad;
    let tf = ui.style(Face::Narrow11, t.text, 0.0);
    ui.text_clipped(tf, x + pad, y + pad, line_h, &title, r);
    let lf = ui.style(Face::Narrow10, t.dim, 0.0);
    ui.text_clipped(lf, x + pad, y + pad + line_h, line_h, line, r);
    let (ok, no) = two_keys(
        ui,
        yes,
        "Cancel",
        true,
        x + pad,
        y + pad + 2.0 * line_h + ui.px(6.0),
        iw,
    );
    ui.flush_text();
    if ok {
        out.requests.push(match verb {
            FileVerb::Delete => Request::File(kind, FileAct::Delete),
            FileVerb::SaveAs => Request::File(
                kind,
                FileAct::SaveAs {
                    name: typed,
                    replace: true,
                },
            ),
            _ => Request::Reload(kind),
        });
        close_file_popup(state);
    } else if no {
        close_file_popup(state);
    }
    r
}

/// The search box's focus id in the kit's terms.
const PICK_SEARCH: u32 = 0x5259_4e02;

/// The rows a file list shows for the search `words`, as `(index in items, name)`: those whose
/// name holds the words, whatever their case, in alphabetical order with any "(none)" first.
#[must_use]
pub fn pick_rows<'a>(items: &'a [String], words: &str) -> Vec<(usize, &'a str)> {
    let words = words.trim().to_lowercase();
    let mut rows: Vec<(usize, &str)> = items
        .iter()
        .enumerate()
        .filter(|(_, n)| words.is_empty() || n.to_lowercase().contains(&words))
        .map(|(i, n)| (i, n.as_str()))
        .collect();
    rows.sort_by(|a, b| {
        let none = |n: &str| !n.trim().eq_ignore_ascii_case("(none)");
        (none(a.1), a.1.to_lowercase(), a.0).cmp(&(none(b.1), b.1.to_lowercase(), b.0))
    });
    rows
}

/// A file list: a search box on top, focused as it opens, and the files under it in
/// alphabetical order, cut to what holds the words typed. Enter picks the first, Escape closes
/// it, and a long list scrolls.
fn pick(
    ui: &mut Ui<'_, '_, '_>,
    view: &View,
    state: &mut State,
    out: &mut Output,
    at: (f32, f32),
    kind: FileKind,
) -> Rect {
    let t = ui.t;
    if state.pick_for != Some(kind) {
        state.pick_for = Some(kind);
        state.pick_search.clear();
        state.pick_focus = PICK_SEARCH;
        state.popup_scroll = 0.0;
    }
    // Escape closes the list, from its box or not.
    if ui.ctx.input.take_key(pyreal_ui_kit::input::vk::ESCAPE) {
        state.popup = None;
        state.pick_for = None;
        state.pick_focus = 0;
        return Rect::new(at.0, at.1, 0.0, 0.0);
    }
    let row = view.file(kind).cloned().unwrap_or_default();
    let w = ui.px(200.0);
    let pad = ui.px(PAD);
    let ih = ui.px(22.0);
    let sh = ui.px(22.0);
    // Its height is the whole list's, so it does not jump as the words cut it.
    let shown = row.items.len().clamp(1, 12);
    let n = f32::from(u16::try_from(shown).unwrap_or(12));
    let h = 3.0 * pad + sh + n * ih;
    let (x, y) = place(ui, at, w, h);
    let r = Rect::new(x, y, w, h);
    let mut g = Canvas::new();
    ground(ui, &mut g, r);
    show(ui, state, slot::POPUP, &g.ops, r);
    let search = Rect::new(x + pad, y + pad, w - 2.0 * pad, sh);
    let entered = flat::entry(
        ui,
        "pick search",
        search,
        &mut state.pick_search,
        &mut state.pick_focus,
        PICK_SEARCH,
        flat::Entry::filter("Search"),
    );
    let rows = pick_rows(&row.items, &state.pick_search);
    let area = Rect::new(
        x + pad,
        search.bottom() + pad,
        w - 2.0 * pad,
        h - 3.0 * pad - sh,
    );
    let content = f32::from(u16::try_from(rows.len()).unwrap_or(u16::MAX)) * ih;
    flat::scroll(ui, "list scroll", area, content, &mut state.popup_scroll);
    let off = state.popup_scroll;
    // The search box's words, before the list's clip.
    ui.flush_text();
    let mut c = Canvas::new();
    ui.p.list.push_clip(area);
    let mut chosen = None;
    if rows.is_empty() {
        let f = ui.style(Face::Narrow11, t.faint, 0.0);
        let words = if row.items.is_empty() {
            "No files."
        } else {
            "No file holds those words."
        };
        ui.text(f, area.x + ui.px(6.0), area.y, ih, words);
    }
    for (place_in, (i, name)) in rows.iter().enumerate() {
        let iy = area.y - off + f32::from(u16::try_from(place_in).unwrap_or(u16::MAX)) * ih;
        if iy + ih < area.y || iy > area.bottom() {
            continue;
        }
        let ir = Rect::new(area.x, iy, area.w - ui.px(8.0), ih);
        let hit = ui.hit(&format!("pick {name}"), ir, true);
        let lit = row.chosen == Some(*i);
        if hit.over || lit {
            c.add_rect_filled((ir.x, ir.y), (ir.right(), ir.bottom()), t.key, ui.px(3.0));
        }
        let f = ui.style(Face::Narrow11, if lit { t.accent } else { t.text }, 0.0);
        ui.text_clipped(f, ir.x + ui.px(6.0), iy, ih, name, area);
        if hit.click {
            chosen = Some(*i);
        }
    }
    if entered && !state.pick_search.trim().is_empty() {
        chosen = chosen.or_else(|| rows.first().map(|(i, _)| *i));
    }
    show(ui, state, slot::POPUP_ART, &c.ops, r);
    ui.flush_text();
    ui.p.list.pop_clip();
    if let Some(i) = chosen {
        out.requests.push(Request::Choose(kind, i));
        state.popup = None;
        state.pick_for = None;
        state.pick_focus = 0;
        state.popup_scroll = 0.0;
    }
    r
}

// ── My settings' pins ─────────────────────────────────────────────────

/// The pin list shows this many rows at once; a longer one scrolls.
const PINS_SHOWN: usize = 14;

fn pins(ui: &mut Ui<'_, '_, '_>, state: &mut State, out: &mut Output, at: (f32, f32)) -> Rect {
    let t = ui.t;
    let w = ui.px(240.0);
    let pad = ui.px(PAD);
    let ih = ui.px(22.0);
    let words = state.search.to_lowercase();
    let shown: Vec<Setting> = Setting::ALL
        .into_iter()
        .filter(|s| words.is_empty() || drawers::spec(*s).0.to_lowercase().contains(&words))
        .collect();
    let n = f32::from(u16::try_from(shown.len().clamp(1, PINS_SHOWN)).unwrap_or(1));
    let h = 2.0 * pad + ui.px(26.0) + n * ih;
    let (x, y) = place(ui, (at.0 - w, at.1), w, h);
    let r = Rect::new(x, y, w, h);
    let mut g = Canvas::new();
    ground(ui, &mut g, r);
    show(ui, state, slot::POPUP, &g.ops, r);
    let search = Rect::new(x + pad, y + pad, w - 2.0 * pad, ui.px(22.0));
    flat::entry(
        ui,
        "pin search",
        search,
        &mut state.search,
        &mut state.search_focus,
        0x5259_4e01,
        flat::Entry::filter("Search"),
    );
    let mut c = Canvas::new();
    let area = Rect::new(x + pad, y + pad + ui.px(26.0), w - 2.0 * pad, n * ih);
    let content = f32::from(u16::try_from(shown.len()).unwrap_or(u16::MAX)) * ih;
    flat::scroll(ui, "list scroll", area, content, &mut state.popup_scroll);
    let off = state.popup_scroll;
    // The search box's words, before the list's clip.
    ui.flush_text();
    ui.p.list.push_clip(area);
    let mut iy = area.y - off;
    let mut toggled = None;
    for s in shown {
        // Only rows wholly in view.
        if iy + 0.5 < area.y || iy + ih > area.bottom() + 0.5 {
            iy += ih;
            continue;
        }
        let label = drawers::spec(s).0;
        let ir = Rect::new(area.x, iy, area.w - ui.px(8.0), ih);
        let hit = ui.hit(&format!("pin {label}"), ir, true);
        let pinned = state.prefs.pinned.contains(&s);
        if hit.over {
            c.add_rect_filled((ir.x, ir.y), (ir.right(), ir.bottom()), t.key, ui.px(3.0));
            ui.tip_text(if pinned {
                "Pinned to My settings. Click to unpin it."
            } else {
                "Click to pin it to My settings."
            });
        }
        ui.glyph(
            &mut c,
            Glyph::Pin,
            (ir.x + ui.px(4.0), iy),
            (ui.px(14.0), ih),
            12.0,
            if pinned { t.accent } else { t.faint },
        );
        let f = ui.style(Face::Narrow11, if pinned { t.text } else { t.dim }, 0.0);
        ui.text(f, ir.x + ui.px(24.0), iy, ih, label);
        if hit.click {
            toggled = Some(s);
        }
        iy += ih;
    }
    show(ui, state, slot::POPUP_ART, &c.ops, r);
    ui.flush_text();
    ui.p.list.pop_clip();
    if let Some(s) = toggled {
        if let Some(i) = state.prefs.pinned.iter().position(|p| *p == s) {
            state.prefs.pinned.remove(i);
        } else {
            state.prefs.pinned.push(s);
        }
        out.prefs_changed = true;
    }
    r
}

#[cfg(test)]
mod tests {
    use super::pick_rows;

    fn names(items: &[String], words: &str) -> Vec<String> {
        pick_rows(items, words)
            .into_iter()
            .map(|(_, n)| n.to_owned())
            .collect()
    }

    /// The files are listed alphabetically whatever their case, "(none)" first, each with its
    /// place in the host's list.
    #[test]
    fn a_file_list_is_alphabetical_with_none_first() {
        let items: Vec<String> = ["Zebra", "(none)", "apple", "Mango", "banana"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        assert_eq!(
            names(&items, ""),
            ["(none)", "apple", "banana", "Mango", "Zebra"]
        );
        assert_eq!(pick_rows(&items, "")[1], (2, "apple"));
    }

    /// The words cut the list to the names that hold them, whatever the case.
    #[test]
    fn the_search_words_cut_the_list() {
        let items: Vec<String> = ["Zebra loop", "alpha run", "Mid route", "(none)"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        assert_eq!(names(&items, "RO"), ["Mid route"]);
        assert_eq!(names(&items, " l "), ["alpha run", "Zebra loop"]);
        assert!(names(&items, "xyz").is_empty());
    }

    /// A server's own window is in the Character menu only where the host has it.
    #[test]
    fn the_dreamweave_entry_shows_only_on_dreamweave() {
        use crate::interface::Window;
        let entry = |view: &View| {
            super::char_items(view)
                .into_iter()
                .any(|i| i.label == "DreamWeave")
        };
        assert!(!entry(&View::default()));
        let on = View {
            has: vec![Window::DreamWeave],
            ..View::default()
        };
        assert!(entry(&on));
    }

    use super::{file_items, name_check, stem, Act};
    use crate::interface::{FileAct, FileKind, FileRow, FileVerb, Popup, Request, View};

    fn row(items: &[&str], chosen: Option<usize>) -> FileRow {
        FileRow {
            items: items.iter().map(|s| (*s).to_owned()).collect(),
            chosen,
            not: None,
            verbs: Vec::new(),
        }
    }

    /// A file's stem drops the extensions these files use, and only those.
    #[test]
    fn a_files_stem_drops_its_extension() {
        assert_eq!(stem("Main.toml"), "Main");
        assert_eq!(stem("loop.NAV"), "loop");
        assert_eq!(stem("hunt.met"), "hunt");
        assert_eq!(stem("v2.5"), "v2.5");
        assert_eq!(stem(".toml"), ".toml");
    }

    /// A name typed is refused when empty or the file's own; New and Rename refuse another's,
    /// and Save As over another asks first.
    #[test]
    fn a_typed_name_is_checked_against_the_files() {
        let r = row(&["Main.toml", "Tank.toml"], Some(0));
        let k = FileKind::Profile;
        assert!(name_check(&r, k, FileVerb::SaveAs, "  ").is_err());
        assert!(name_check(&r, k, FileVerb::Rename, "Main").is_err());
        assert!(name_check(&r, k, FileVerb::SaveAs, "Main.toml").is_err());
        assert_eq!(name_check(&r, k, FileVerb::SaveAs, "tank"), Ok(true));
        assert!(name_check(&r, k, FileVerb::New, "TANK").is_err());
        assert!(name_check(&r, k, FileVerb::Rename, "Tank").is_err());
        assert_eq!(name_check(&r, k, FileVerb::New, "Solo"), Ok(false));
        assert_eq!(name_check(&r, k, FileVerb::Rename, "main two"), Ok(false));
        // A case-only rename is the file's own name in other letters: it is allowed.
        assert_eq!(name_check(&r, k, FileVerb::Rename, "MAIN"), Ok(false));
    }

    /// The menu's rows follow the host's verbs: a verb it can do acts, one it gives a reason for
    /// is greyed with that reason, one it leaves out does nothing.
    #[test]
    fn the_file_menu_follows_the_hosts_verbs() {
        let mut r = row(&["Main.toml"], Some(0));
        r.verbs = vec![
            (FileVerb::Save, None),
            (FileVerb::SaveAs, None),
            (FileVerb::Rename, None),
            (FileVerb::Delete, None),
            (FileVerb::Folder, None),
            (FileVerb::Reload, None),
            (FileVerb::New, Some("Not here.".into())),
            (FileVerb::Import, None),
        ];
        let mut view = View::default();
        view.files.push((FileKind::Profile, r));
        let items = file_items(&view, FileKind::Profile);
        assert_eq!(items.len(), 8);
        assert_eq!(items[7].label, "Import");
        assert!(matches!(
            &items[7].act,
            Act::Ask(Request::File(FileKind::Profile, FileAct::Import))
        ));
        assert!(matches!(
            &items[0].act,
            Act::Ask(Request::File(FileKind::Profile, FileAct::Save))
        ));
        assert!(matches!(
            &items[1].act,
            Act::Open(Popup::Name(FileKind::Profile, FileVerb::SaveAs), t) if t.is_empty()
        ));
        assert!(matches!(&items[2].act, Act::Not(why) if why == "Not here."));
        assert!(matches!(
            &items[3].act,
            Act::Open(Popup::Name(FileKind::Profile, FileVerb::Rename), t) if t == "Main"
        ));
        assert!(matches!(
            &items[4].act,
            Act::Open(Popup::Confirm(FileKind::Profile, FileVerb::Delete), _)
        ));
        assert!(matches!(
            &items[5].act,
            Act::Ask(Request::OpenFolder(FileKind::Profile))
        ));
        // A profile's Reload puts back what changed: it asks first.
        assert!(matches!(
            &items[6].act,
            Act::Open(Popup::Confirm(FileKind::Profile, FileVerb::Reload), _)
        ));
        // A row the host gives no verbs has nothing usable in its menu.
        let none = file_items(&View::default(), FileKind::Nav);
        assert!(none.iter().all(|i| matches!(i.act, Act::None)));
    }

    /// The file key's tooltip names only the menu rows that can be used.
    #[test]
    fn the_file_keys_tooltip_names_what_can_be_used() {
        let mut r = row(&["a.nav"], Some(0));
        r.verbs = vec![
            (FileVerb::Folder, None),
            (FileVerb::Reload, None),
            (FileVerb::Save, Some("no".into())),
        ];
        assert_eq!(
            crate::drawers::file_menu_tip(&r),
            "This file's menu: Open folder, Reload."
        );
    }
}
