//! The drawers on the panel's edges, as RynthAi's `DrawSide` and `DrawerPanel` draw them: a strip
//! of tabs on each edge (Ranges, Loaded files, Patrol and the Mini Remote on the left, Recharge
//! and My settings on the right, each movable to the other edge), and the open drawer of each
//! side sliding out beside its tabs. Recharge is this client's own drawer.
//!
//! RynthAi's Ranges, Patrol and My settings bodies are the Settings panel's rows (RynthCore draws
//! them); here they are the kit's sliders, choices and boxes, so they look like the client's own
//! settings. A row the host has no setting for is drawn greyed and says so.

use std::cell::RefCell;

use pyreal_ui_kit::draw::{Argb, Rect};
use pyreal_ui_kit::input::vk;
use pyreal_ui_kit::paint::Align;
use pyreal_ui_kit::widgets;

use crate::dash::{chip_button, show, slot, CHIP, RADIUS};
use crate::glyphs::Glyph;
use crate::icons::{mix, Canvas};
use crate::interface::{
    Drawer, FileKind, FileRow, Key, Output, Popup, Request, Setting, Side, State, View, Window,
};
use crate::theme::{fixed, Theme};
use crate::ui::{Face, Ui};

pub const TAB_W: f32 = 19.0;
pub const TAB_H: f32 = 22.0;
pub const TAB_GAP: f32 = 2.0;
pub const TABS_TOP: f32 = 30.0;
pub const SLIDE_SECONDS: f32 = 0.16;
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
            Some("yards"),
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
            "Mini Remote: session rates, attack target, summon, item slots, toggles, bank, rebuff.",
        ),
        Drawer::Recharge => (
            Glyph::Battery,
            "RECHARGE",
            Some("percent"),
            "Recharge: the health, stamina and mana lines in and out of fights, and No recharge for now.",
        ),
        Drawer::Pinned => (
            Glyph::Sliders,
            "MY SETTINGS",
            None,
            "My settings: the settings you pinned, to change them without opening Settings.\nPin one by right-clicking it in Settings, or with + in the drawer.",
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
        Drawer::Files => 240.0,
        Drawer::Remote => 216.0,
        // Two columns, so all of it fits under the panel, and the margins and gap between.
        Drawer::Recharge => RECHARGE_W[0] + RECHARGE_W[1] + COLUMN_GAP + 16.0,
    }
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

/// Moves `d`'s tab to the other edge (closed).
pub fn move_side(state: &mut State, d: Drawer, out: &mut Output) {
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
}

const fn index(side: Side) -> usize {
    match side {
        Side::Left => 0,
        Side::Right => 1,
    }
}

/// Steps the slides on and works out the layout.
pub fn layout(ui: &Ui<'_, '_, '_>, state: &mut State) -> Layout {
    let mut l = Layout::default();
    let step = if ui.ctx.dt > 0.0 {
        pyreal_ui_kit::narrow(ui.ctx.dt) / SLIDE_SECONDS
    } else {
        1.0
    };
    for side in [Side::Left, Side::Right] {
        let i = index(side);
        l.tabs[i] = Drawer::ALL.iter().any(|d| side_of(state, *d) == side);
        let open = match side {
            Side::Left => state.prefs.left,
            Side::Right => state.prefs.right,
        }
        .filter(|d| side_of(state, *d) == side);
        let (t, key) = &mut state.slide[i];
        if open.is_some() && *key != open {
            *key = open;
            *t = 0.0;
        }
        let target = if open.is_some() { 1.0 } else { 0.0 };
        if *t < target {
            *t = (*t + step).min(target);
        } else if *t > target {
            *t = (*t - step).max(target);
        }
        if *t <= 0.0 && open.is_none() {
            *key = None;
        }
        let u = 1.0 - *t;
        let ease = 1.0 - u * u * u;
        let shown = key.map_or(0.0, |d| (ui.px(width(d)) * ease).round());
        l.shown[i] = (*key, shown);
    }
    let tab = ui.px(TAB_W);
    l.dash_left = l.shown[0].1 + if l.tabs[0] { tab } else { 0.0 };
    l.right_extent = l.shown[1].1 + if l.tabs[1] { tab } else { 0.0 };
    l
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
        reach = reach.max(tabs(ui, state, out, side, dash));
        if let (Some(d), shown) = l.shown[i] {
            if shown >= 1.0 {
                reach = reach.max(panel(ui, view, state, out, side, d, shown, dash));
            }
        }
    }
    reach
}

fn tabs(
    ui: &mut Ui<'_, '_, '_>,
    state: &mut State,
    out: &mut Output,
    side: Side,
    dash: Rect,
) -> f32 {
    let t = ui.t;
    let (tw, th, gap) = (ui.px(TAB_W), ui.px(TAB_H), ui.px(TAB_GAP));
    let right = side == Side::Right;
    let x = if right { dash.right() } else { dash.x - tw };
    let top = dash.y + ui.px(TABS_TOP);
    let r = ui.px(3.0);
    let mut c = Canvas::new();
    let mut y = top;
    let bg = Theme::a(t.bg, state.prefs.opacity.clamp(0.1, 1.0));
    for d in Drawer::ALL {
        if side_of(state, d) != side {
            continue;
        }
        let at = Rect::new(x, y, tw, th);
        let open = match side {
            Side::Left => state.prefs.left == Some(d),
            Side::Right => state.prefs.right == Some(d),
        };
        let hit = ui.hit(&format!("tab {}", d.key()), at, true);
        let (icon, _, _, tip) = def(d);
        if hit.over {
            let head = if open {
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
            toggle(state, d, out);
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
        ui.glyph(
            &mut c,
            icon,
            (at.x, at.y),
            (tw, th),
            12.0,
            if open || hit.over { t.text } else { t.faint },
        );
        y += th + gap;
    }
    // Cut to the strip of tabs: each tab's frame reaches past its inner edge by its rounding,
    // so that edge is open where it meets the panel and nothing is drawn over the panel (as
    // RynthAi's tabs window cuts it).
    let area = Rect::new(x, top, tw, (y - gap - top).max(1.0));
    state.tab_areas[index(side)] = Some(area);
    show(ui, state, slot::TABS[index(side)], &c.ops, area);
    y - gap - dash.y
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
                + ui.px(SECTION)
                + n * ui.px(20.0)
        }
        Drawer::Remote => remote_height(ui, view),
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

#[allow(clippy::too_many_arguments)]
fn panel(
    ui: &mut Ui<'_, '_, '_>,
    view: &View,
    state: &mut State,
    out: &mut Output,
    side: Side,
    d: Drawer,
    shown: f32,
    dash: Rect,
) -> f32 {
    let t = ui.t;
    let i = index(side);
    let full = ui.px(width(d));
    let tw = ui.px(TAB_W);
    let right = side == Side::Right;
    // The part slid out, beside the tabs; the panel drawn whole, its leading edge out first.
    let win_x = if right {
        dash.right() + tw
    } else {
        dash.x - tw - shown
    };
    let x = if right { win_x + shown - full } else { win_x };
    let chrome = ui.px(7.0) + ui.px(20.0) + ui.px(5.0) + ui.px(8.0);
    let body = body_height(ui, view, state, d);
    let h = (chrome + body).ceil();
    let top = dash.y;
    let visible = Rect::new(win_x.round(), top, shown, h);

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
        Drawer::Ranges => ranges(ui, &mut c, view, state, out, x0, y, w),
        Drawer::Files => files(ui, &mut c, view, state, out, x0, y, w),
        Drawer::Patrol => patrol(ui, &mut c, view, state, out, x0, y, w),
        Drawer::Remote => remote(ui, &mut c, view, state, out, x0, y, w),
        Drawer::Recharge => recharge(ui, &mut c, view, out, x0, y),
        Drawer::Pinned => pinned(ui, &mut c, view, state, out, x0, y, w),
    }
    show(ui, state, slot::DRAWER_ART[i], &c.ops, visible);
    ui.flush_text();
    ui.p.list.pop_clip();
    h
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
            "Pin or unpin settings: a list of every setting that can go here.",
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
                lo: 1.0,
                hi: 200.0,
                step: 1.0,
            },
            "How far away a monster may be to be fought.",
        ),
        Setting::NavReach => (
            "Nav point reach",
            Kind::Range {
                lo: 0.5,
                hi: 20.0,
                step: 0.1,
            },
            "How near a route's point, or a leader followed, counts as reached.",
        ),
        Setting::RingRange => (
            "Ring range",
            Kind::Range {
                lo: 1.0,
                hi: 50.0,
                step: 1.0,
            },
            "How far a ring spell reaches round the character.",
        ),
        Setting::ApproachRange => (
            "Approach range",
            Kind::Range {
                lo: 1.0,
                hi: 50.0,
                step: 1.0,
            },
            "RynthAi's combat never reads this: the attack itself walks you in.",
        ),
        Setting::Blast => (
            "Blast (0 = off)",
            Kind::Range {
                lo: 0.0,
                hi: 100.0,
                step: 1.0,
            },
            "A monster counts toward a blast out to this far; 0 sets no limit of its own: the \
             fight's range counts.",
        ),
        Setting::CorpseRange => (
            "Corpse range",
            Kind::Range {
                lo: 0.5,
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
            "How far it sees along a corridor when sweeping by sight.",
        ),
        Setting::SkipDeadEnds => (
            "Skip dead ends up to",
            Kind::Range {
                lo: 0.0,
                hi: 30.0,
                step: 1.0,
            },
            "Dead ends shorter than this are left out of the patrol.",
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
                hi: 2.0,
                step: 0.25,
            },
            "How far from the walls it walks.",
        ),
        Setting::HealAt => (
            "Heal At",
            PERCENT,
            "In a fight, health under this percent is restored.",
        ),
        Setting::EmergencyHealAt => (
            "Emergency Heal At",
            PERCENT,
            "Under this health percent, kits and potions come first. 0 = off.",
        ),
        Setting::StaminaToHealthAt => (
            "Stamina To Health At",
            PERCENT,
            "Under this health percent, Stamina to Health goes first. 0 = never cast it.",
        ),
        Setting::StaminaToHealthStamina => (
            "Stamina To Health Min Stamina",
            PERCENT,
            "Stamina to Health is cast only while stamina is over this percent.",
        ),
        Setting::RestamAt => (
            "Re-stam At",
            PERCENT,
            "In a fight, stamina under this percent is restored.",
        ),
        Setting::RestamTo => (
            "Re-stam To",
            PERCENT,
            "A recharge begun under Re-stam At goes on up to this stamina. 0 = one recharge.",
        ),
        Setting::GetManaAt => (
            "Get Mana At",
            PERCENT,
            "In a fight, mana under this percent is restored. Never set, it is 40 with a magic \
             skill trained, and mana isn't watched without one.",
        ),
        Setting::TopHp => (
            "Top HP",
            PERCENT,
            "Between fights, health under this percent is topped off.",
        ),
        Setting::TopStam => (
            "Top Stam",
            PERCENT,
            "Between fights, stamina under this percent is topped off.",
        ),
        Setting::TopMana => (
            "Top Mana",
            PERCENT,
            "Between fights, mana under this percent is topped off.",
        ),
        Setting::NoHealthRecharge => (
            "No health recharge",
            Kind::Check,
            "Health isn't recharged for now. The settings are kept, and Emergency Heal At still \
             heals.",
        ),
        Setting::NoStaminaRecharge => (
            "No stamina recharge",
            Kind::Check,
            "Stamina isn't recharged for now. The settings are kept.",
        ),
        Setting::NoManaRecharge => (
            "No mana recharge",
            Kind::Check,
            "Mana isn't recharged for now. The settings are kept.",
        ),
        Setting::HealOthers => (
            "Heal Others",
            PERCENT,
            "A fellow's or your other character's health under this percent is healed with Heal \
             Other, when it is in view within 20 metres. Your own vitals come first. 0 = off.",
        ),
        Setting::RestamOthers => (
            "Re-stam Others",
            PERCENT,
            "A fellow's or your other character's stamina under this percent is restored with \
             Revitalize Other, in view within 20 metres. 0 = off.",
        ),
        Setting::InfuseOthers => (
            "Infuse Others",
            PERCENT,
            "A fellow's or your other character's mana under this percent is restored with Mana \
             Boost Other, in view within 20 metres. 0 = off.",
        ),
        Setting::RecoveryRetry => (
            "Recovery Retry (ms)",
            Kind::Range {
                lo: 1000.0,
                hi: 5000.0,
                step: 100.0,
            },
            "A heal, Revitalize, Stamina to Health or Stamina to Mana the server refuses for mana \
             is cast again after this long, up to 20 times, while Mana Conversion may roll its \
             cost lower. Untrained, casting waits 10 seconds. Pyreal casts at most once a second.",
        ),
        Setting::FailsafeRecall => (
            "HP Failsafe Recall",
            Kind::Check,
            "Under Emergency Heal At with no heal landing, after the jump that breaks a stuck \
             cast, cast Lifestone Recall too.",
        ),
        Setting::WalkIntoRooms => (
            "Walk into rooms from",
            Kind::Range {
                lo: 3.0,
                hi: 40.0,
                step: 1.0,
            },
            "Rooms wider than this are walked into. Smaller ones are only looked into from the doorway.",
        ),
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

/// A box showing `shown` that a number can be typed into. A click gives it the keyboard with the
/// number selected, so typing replaces it; Enter or a press anywhere else enters it and Escape
/// leaves it as it was. The text to enter, on the frame it is entered.
fn number_box(
    ui: &mut Ui<'_, '_, '_>,
    of: (Drawer, Setting),
    r: Rect,
    shown: &str,
) -> Option<String> {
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
        widgets::text_box_aligned(ui.p, ui.ctx, r, &mut text, &mut focus, ID, Align::Right);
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
        widgets::text_box_aligned(
            ui.p,
            ui.ctx,
            r,
            &mut typing.text,
            &mut focus,
            ID,
            Align::Right,
        );
        return (typing.text != typing.was).then_some(typing.text);
    }
    let escaped = ui.ctx.input.keys.contains(&vk::ESCAPE);
    let before = typing.text.clone();
    let mut focus = ID;
    let entered = widgets::text_box_aligned(
        ui.p,
        ui.ctx,
        r,
        &mut typing.text,
        &mut focus,
        ID,
        Align::Right,
    );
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
    let bw = ui.px(NUMBER_W);
    let field = Rect::new(x0 + w - bw, y + ui.px(2.0), bw, h - ui.px(4.0));
    let track = Rect::new(x0 + ui.px(6.0), y + h, w - ui.px(12.0), ui.px(SLIDER_H));
    labelled(ui, label, Rect::new(x0, y, tw, h), field);
    ui.note(&format!("setting {label}"), track);
    if ui.ctx.over_quiet(&Rect::new(x0, y, w, h + track.h)) {
        ui.tip(label, &[tip, "Type a number and press Enter, or drag."]);
    }
    let mut set = |n: f32| {
        if (n - v).abs() > f32::EPSILON {
            out.requests.push(Request::Set(of.1, n));
        }
    };
    if let Some(text) = number_box(ui, of, field, &number(v, step)) {
        if let Some(n) = typed_number(&text, lo, hi, step) {
            set(n);
        }
    }
    let at = (v - lo) / (hi - lo).max(f32::EPSILON);
    if let Some(at) = widgets::track_slider(ui.p, ui.ctx, track, at) {
        set(snap(lo + at * (hi - lo), lo, hi, step));
    }
    y + h + track.h
}

/// A setting's row: its label, its control, greyed where the host has no such setting.
#[allow(clippy::too_many_arguments)]
fn setting_row(
    ui: &mut Ui<'_, '_, '_>,
    c: &mut Canvas,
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
        c.add_rect(
            (control.x, control.y),
            (control.right(), control.bottom()),
            mix(t.bg, t.line, 0.55),
            ui.px(3.0),
            1.0,
        );
        let df = ui.style(Face::Dash9, t.faint, 0.0);
        ui.text(df, control.x + ui.px(6.0), y, h, "\u{2014}");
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
            if let Some(n) = widgets::stepper(ui.p, ui.ctx, control, names, at) {
                #[allow(clippy::cast_precision_loss)]
                // LINT-OK: four choices.
                out.requests.push(Request::Set(s, n as f32));
            }
        }
        Kind::Check => {
            if let Some(on) = widgets::checkbox(ui.p, ui.ctx, control, v > 0.5) {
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
    c: &mut Canvas,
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
    let r = ui.px(3.0);
    c.add_rect_filled((x0, y), (x0 + w, y + h), t.inset, r);
    c.add_rect((x0, y), (x0 + w, y + h), mix(t.inset, t.line, 0.75), r, 1.0);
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
        y = setting_row(ui, c, view, out, (Drawer::Ranges, s), x0, y, w);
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
    c: &mut Canvas,
    view: &View,
    state: &mut State,
    out: &mut Output,
    x0: f32,
    mut y: f32,
    w: f32,
) {
    let t = ui.t;
    let h = ui.px(22.0);
    let r = ui.px(3.0);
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
        let hit = ui.hit(&format!("file {label}"), field, usable);
        let current = row
            .chosen
            .and_then(|i| row.items.get(i))
            .map_or("(none)", String::as_str);
        if hit.over {
            let mut lines: Vec<&str> = vec![current];
            if let Some(why) = &row.not {
                lines.push(why);
            } else {
                lines.push("Click: pick another.");
            }
            ui.tip(&format!("{} file", title_case(label)), &lines);
        }
        if hit.click {
            state.popup = Some((Popup::Pick(kind), (fx, y + h + ui.px(2.0))));
        }
        c.add_rect_filled((fx, y), (fx + fw, y + h), t.inset, r);
        c.add_rect(
            (fx, y),
            (fx + fw, y + h),
            if hit.over {
                mix(t.line, t.accent, 0.45)
            } else {
                t.line
            },
            r,
            1.0,
        );
        let vf = ui.style(Face::Narrow11, if usable { t.text } else { t.faint }, 0.0);
        let clip = Rect::new(fx, y, (fw - ui.px(16.0)).max(1.0), h);
        ui.text_clipped(vf, fx + ui.px(7.0), y, h, current, clip);
        ui.glyph(
            c,
            Glyph::CaretDown,
            (fx + fw - ui.px(16.0), y),
            (ui.px(10.0), h),
            10.0,
            t.dim,
        );
        let mut bx = fx + fw + gap;
        if kind == FileKind::Loot {
            // The loot mode's star: Pyreal has no rares-only mode, so greyed.
            let at = Rect::new(bx, y, h, h);
            let hit = ui.hit("loot mode", at, false);
            if hit.over {
                ui.tip(
                    "Loot Mode: the loot profile.",
                    &["Click: loot only rares and needed mana stones.", NOT_YET],
                );
            }
            small_key(ui, c, at, Glyph::Star, false, hit.over, false);
            bx += h + gap;
            let at = Rect::new(bx, y, h, h);
            let has = view.has(Window::LootRules);
            let hit = ui.hit("loot editor", at, has);
            if hit.over {
                ui.tip_text("Loot Editor: the loot profile in use.");
            }
            if hit.click {
                out.requests.push(Request::Toggle(Window::LootRules));
            }
            small_key(
                ui,
                c,
                at,
                Glyph::TreasureChest,
                view.is_open(Window::LootRules),
                hit.over,
                !has,
            );
            bx += h + gap;
        }
        if kind == FileKind::Buffs {
            let at = Rect::new(bx, y, h, h);
            let has = view.has(Window::Spells);
            let hit = ui.hit("spells", at, has);
            if hit.over {
                ui.tip_text("Spells: the spell list and buff profiles.");
            }
            if hit.click {
                out.requests.push(Request::Toggle(Window::Spells));
            }
            small_key(
                ui,
                c,
                at,
                Glyph::Sparkle,
                view.is_open(Window::Spells),
                hit.over,
                !has,
            );
            bx += h + gap;
        }
        let at = Rect::new(bx, y, h, h);
        let hit = ui.hit(&format!("file menu {label}"), at, true);
        if hit.over {
            ui.tip_text(&file_menu_tip(&row));
        }
        if hit.click {
            state.popup = Some((Popup::Files(kind), (bx, y + h + ui.px(2.0))));
        }
        small_key(
            ui,
            c,
            at,
            Glyph::DotsThree,
            matches!(state.popup, Some((Popup::Files(k), _)) if k == kind),
            hit.over,
            false,
        );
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
        "This file's menu: nothing in it can be used now.".to_owned()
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

/// A small square key with an icon.
#[allow(clippy::fn_params_excessive_bools)]
fn small_key(
    ui: &Ui<'_, '_, '_>,
    c: &mut Canvas,
    at: Rect,
    icon: Glyph,
    lit: bool,
    hot: bool,
    greyed: bool,
) {
    let t = ui.t;
    let r = ui.px(3.0);
    let (p, e) = ((at.x, at.y), (at.right(), at.bottom()));
    c.add_rect_filled(
        p,
        e,
        if lit {
            mix(t.bg, t.accent, 0.16)
        } else {
            t.key
        },
        r,
    );
    c.add_rect(p, e, if lit { t.accent } else { t.line }, r, 1.0);
    let fg = if greyed {
        t.faint
    } else if lit {
        t.accent
    } else if hot {
        t.text
    } else {
        t.dim
    };
    ui.glyph(c, icon, p, (at.w, at.h), 12.0, fg);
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

fn section(ui: &mut Ui<'_, '_, '_>, c: &mut Canvas, title: &str, x0: f32, y: f32, w: f32) -> f32 {
    let t = ui.t;
    let h = ui.px(SECTION);
    let f = ui.style(Face::Narrow9, t.faint, 0.16);
    let tw = ui.text(f, x0, y + ui.px(4.0), h - ui.px(4.0), title);
    let ly = (y + ui.px(4.0) + (h - ui.px(4.0)) * 0.5).round() + 0.5;
    c.add_line((x0 + tw + ui.px(6.0), ly), (x0 + w, ly), t.line, 1.0);
    y + h
}

#[allow(clippy::too_many_arguments)]
fn patrol(
    ui: &mut Ui<'_, '_, '_>,
    c: &mut Canvas,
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
    let label = if sw.on {
        "\u{25a0} Stop patrol"
    } else {
        "\u{25b6} Start patrol"
    };
    if widgets::button(ui.p, ui.ctx, at, label, usable) {
        out.requests.push(Request::Switch(Key::Patrol, !sw.on));
    }
    if ui.ctx.over_quiet(&at) {
        match &sw.not {
            Some(why) => ui.tip("Dungeon patrol", &[why.as_str()]),
            None => ui.tip_text("Dungeon patrol: walk the whole dungeon, fighting and looting."),
        }
    }
    ui.note("patrol start", at);
    y += ui.px(26.0);
    y = section(ui, c, "SETTINGS", x0, y, w);
    for s in PATROL {
        y = setting_row(ui, c, view, out, (Drawer::Patrol, s), x0, y, w);
    }
    y = section(ui, c, "THIS DUNGEON", x0, y, w);
    let lf = ui.style(Face::Narrow11, t.dim, 0.0);
    let line = match &view.patrol.dungeon {
        Some(lb) => format!("Landblock {lb}"),
        None => "Not in a dungeon.".to_owned(),
    };
    ui.text(lf, x0, y, ui.px(ROW), &line);
    y += ui.px(ROW);
    let hf = ui.style(Face::Narrow11, t.faint, 0.0);
    ui.text(hf, x0, y, ui.px(ROW), "Hazard cells: not in Pyreal yet");
    let hit = ui.hit("hazard cells", Rect::new(x0, y, w, ui.px(ROW)), false);
    if hit.over {
        ui.tip(
            "This dungeon's hazard cells",
            &["Mark or unmark the cells the patrol keeps off.", NOT_YET],
        );
    }
    y += ui.px(ROW);
    y = section(ui, c, "RECORDED HAZARDS (0)", x0, y, w);
    y = section(
        ui,
        c,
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
    // Stats (3 rows), target, pet, the two buttons, the loot profile, the slots, rebuff.
    3.0 * ui.px(18.0)
        + ui.px(6.0)
        + 2.0 * ui.px(20.0)
        + ui.px(6.0)
        + ui.px(22.0)
        + ui.px(6.0)
        + ui.px(22.0)
        + ui.px(6.0)
        + ui.px(SECTION)
        + 5.0 * ui.px(30.0)
        + ui.px(6.0)
        + ui.px(22.0)
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn remote(
    ui: &mut Ui<'_, '_, '_>,
    c: &mut Canvas,
    view: &View,
    state: &mut State,
    out: &mut Output,
    x0: f32,
    mut y: f32,
    w: f32,
) {
    let t = ui.t;
    let r = ui.px(3.0);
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
    ui.text(pf, x0 + remote_label_w(ui), y, rh, pet);
    y += rh + ui.px(6.0);

    // Reset the numbers, and the report.
    let bh = ui.px(22.0);
    let half = (w - ui.px(4.0)) / 2.0;
    let reset = Rect::new(x0, y, half, bh);
    if widgets::button(ui.p, ui.ctx, reset, "Reset XP", view.remote.can_reset) {
        out.requests.push(Request::ResetRates);
    }
    ui.note("reset xp", reset);
    if ui.ctx.over_quiet(&reset) {
        ui.tip_text("Start the session's numbers again.");
    }
    let report = Rect::new(x0 + half + ui.px(4.0), y, half, bh);
    let has = view.has(Window::Automation);
    if widgets::button(ui.p, ui.ctx, report, "Rates", has) {
        out.requests.push(Request::Toggle(Window::Automation));
    }
    ui.note("rates", report);
    if ui.ctx.over_quiet(&report) {
        ui.tip_text("The XP tracker: the session's numbers in full.");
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
    let hit = ui.hit("remote loot", field, row.not.is_none());
    if hit.over {
        ui.tip("Loot profile", &[current, "Click: pick another."]);
    }
    if hit.click {
        state.popup = Some((
            Popup::Pick(FileKind::Loot),
            (field.x, field.bottom() + ui.px(2.0)),
        ));
    }
    c.add_rect_filled(
        (field.x, field.y),
        (field.right(), field.bottom()),
        t.inset,
        r,
    );
    c.add_rect(
        (field.x, field.y),
        (field.right(), field.bottom()),
        if hit.over {
            mix(t.line, t.accent, 0.45)
        } else {
            t.line
        },
        r,
        1.0,
    );
    let vf = ui.style(Face::Narrow11, t.text, 0.0);
    let clip = Rect::new(field.x, y, field.w - ui.px(16.0), bh);
    ui.text_clipped(vf, field.x + ui.px(7.0), y, bh, current, clip);
    ui.glyph(
        c,
        Glyph::CaretDown,
        (field.right() - ui.px(16.0), y),
        (ui.px(10.0), bh),
        10.0,
        t.dim,
    );
    y += bh + ui.px(6.0);

    // The item slots: RynthAi's quick-use slots, which Pyreal has not.
    y = section(ui, c, "ITEM SLOTS", x0, y, w);
    let s = ui.px(28.0);
    let gap = ((w - 6.0 * s) / 5.0).max(0.0);
    let slots = Rect::new(x0, y, w, 5.0 * ui.px(30.0));
    for row in 0..5u8 {
        for col in 0..6u8 {
            let sx = x0 + f32::from(col) * (s + gap);
            let sy = y + f32::from(row) * ui.px(30.0);
            c.add_rect_filled((sx, sy), (sx + s, sy + s), t.inset, r);
            c.add_rect((sx, sy), (sx + s, sy + s), mix(t.bg, t.line, 0.55), r, 1.0);
        }
    }
    let hit = ui.hit("item slots", slots, false);
    if hit.over {
        ui.tip(
            "Item slots",
            &["Drop an item here to use it with a click.", NOT_YET],
        );
    }
    y += 5.0 * ui.px(30.0) + ui.px(6.0);

    // Rebuff (both keys: Pyreal's recasts the item buffs and banes with the rest), and
    // translate, which isn't in Pyreal.
    let third = (w - 2.0 * ui.px(4.0)) / 3.0;
    for (i, (label, tip)) in [
        ("Rebuff", "Recast every buff now. Right-click: cancel."),
        (
            "Full CFB",
            "Recast every buff now, item buffs and banes too, as Rebuff does here. Right-click: cancel.",
        ),
        ("Translate", "Translate chat."),
    ]
    .into_iter()
    .enumerate()
    {
        let fi = f32::from(u8::try_from(i).unwrap_or(0));
        let at = Rect::new(x0 + fi * (third + ui.px(4.0)), y, third, bh);
        let rebuffs = i < 2;
        let usable = rebuffs && view.buffing.on;
        if widgets::button(ui.p, ui.ctx, at, label, usable) {
            out.requests.push(Request::ForceRebuff(true));
        }
        if usable && ui.ctx.input.right_clicked(&at) {
            out.requests.push(Request::ForceRebuff(false));
        }
        ui.note(&format!("remote {label}"), at);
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
/// No recharge for now from its menu, and the two recharge settings of its Spell Combat tab.
const RECHARGE: [&[(&str, &[Setting])]; 2] = [
    &[
        (
            "SELF VITALS (%)",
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
            "TOP-OFF VITALS (%)",
            &[Setting::TopHp, Setting::TopStam, Setting::TopMana],
        ),
        (
            "NO RECHARGE FOR NOW",
            &[
                Setting::NoHealthRecharge,
                Setting::NoStaminaRecharge,
                Setting::NoManaRecharge,
            ],
        ),
        (
            "HELPER SETTINGS (%)",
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

fn recharge(
    ui: &mut Ui<'_, '_, '_>,
    c: &mut Canvas,
    view: &View,
    out: &mut Output,
    x0: f32,
    y: f32,
) {
    let mut x = x0;
    for (column, width) in RECHARGE.into_iter().zip(RECHARGE_W) {
        let w = ui.px(width);
        let mut y = y;
        for (title, list) in column {
            y = section(ui, c, title, x, y, w);
            for s in *list {
                y = setting_row(ui, c, view, out, (Drawer::Recharge, *s), x, y, w);
            }
        }
        x += w + ui.px(COLUMN_GAP);
    }
}

// ── My settings ───────────────────────────────────────────────────────

const PIN_EMPTY: &str =
    "Pin the settings you change most. Click + above and pick them from the list.";

#[allow(clippy::too_many_arguments)]
fn pinned(
    ui: &mut Ui<'_, '_, '_>,
    c: &mut Canvas,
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
        y = setting_row(ui, c, view, out, (Drawer::Pinned, s), x0, y, w);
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
        toggle(&mut s, Drawer::Files, &mut out);
        assert_eq!(s.prefs.right, Some(Drawer::Files));
        assert!(out.prefs_changed);
    }
}
