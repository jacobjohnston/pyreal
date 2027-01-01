//! The RynthSuite Settings window: RynthAi's Settings ported as it is, a row for each of its
//! settings. The tabs and rows follow RynthAi's schema; a ported row reads and writes a Pyreal
//! setting (the engine's by name, Pyreal's own options, something to open or do); every other row
//! is greyed, takes no press and says Not ported yet; Hide not-ported rows leaves the greyed out;
//! the dashboard's Settings launcher opens it. These tests draw what isn't ported, as local and
//! preview builds do; a build without `rynth-unported` leaves it out, and the tests of that turn
//! it off. An instrument draws it into PNG files for a person to look at.

use std::sync::Arc;

use pyreal_automation::rynth_sort::{ScreenAsk, SortSettings};
use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::corpse::Corpse;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::{vk, InputFrame};
use pyreal_horizon::ui::panels::automation::{
    AutomationRequest, CombatRequest, CraftingView, FeatureView, HuntAsk, LootAsk, LootView,
    ReachView, RechargeAsk, RechargeView,
};
use pyreal_horizon::ui::panels::rynth_settings::{
    self, audit, ports, Bind, Client, Code, Cond, Kind, Port, Press, Row, Status, Val,
};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::scheme::ColourScheme;
use pyreal_horizon::ui::{HorizonUi, Outcome};
use pyreal_plugin_api::{BotFeature, BotRule};
use pyreal_rynthai_panel::{Setting, Unported};

use super::common::{breaks_text_rules, click_rect, in_world, ruled};
use crate::Harness;

/// RynthAi's tabs in its order, with those of the other plugins after them.
const TABS: [&str; 31] = [
    "Interface",
    "Game Client",
    "Hotkeys",
    "General",
    "Recharge",
    "Combat",
    "Spell Combat",
    "Ranges",
    "Navigation",
    "Buffing",
    "Looting",
    "Inventory",
    "Vendoring",
    "Crafting",
    "Sorting",
    "Item Order",
    "Records",
    "Translation",
    "Languages",
    "Channels",
    "Service",
    "Quests",
    "Timers",
    "Guide",
    "Ask",
    "About",
    "Terrain",
    "Light",
    "Markers",
    "Combat Text",
    "Diagnostics",
];

const LINES: [&str; 14] = [
    "health_below",
    "health_emergency_below",
    "stamina_to_health_below",
    "stamina_to_health_stamina",
    "stamina_below",
    "restam_to",
    "mana_below",
    "health_idle_below",
    "stamina_idle_below",
    "mana_idle_below",
    "health_others_below",
    "stamina_others_below",
    "mana_others_below",
    "recovery_retry_ms",
];

fn harness_and_art(scheme: ColourScheme) -> (Harness, Arc<Art>) {
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let art = Arc::new(Art::new(Arc::new(pieces)).with_scheme(scheme.scheme()));
    let options = HorizonOptions {
        colour_scheme: scheme,
        rynthsuite: true,
        ..HorizonOptions::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), options),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (1920.0, 1080.0),
    };
    // What isn't ported is drawn, as local and preview builds draw it.
    h.ui.windows.rynth_unported = Unported(true);
    (h, art)
}

/// The row of the port.
fn row_of(port: &Port) -> &'static Row {
    rynth_settings::setting_rows()
        .map(|(_, r)| r)
        .find(|r| r.id == port.id)
        .expect("its row")
}

/// The least and most of a number row, where Pyreal's or RynthAi's.
fn range_of(port: &Port, _key: &str) -> Option<(f64, f64)> {
    if let Some((lo, hi, _)) = port.range {
        return Some((lo, hi));
    }
    match row_of(port).kind {
        Kind::Int { min, max, .. } => Some((f64::from(min), f64::from(max))),
        Kind::Float { min, max, .. } => Some((f64::from(min), f64::from(max))),
        _ => None,
    }
}

/// A word the engine could hold for an engine row: RynthAi's default where Pyreal can hold it,
/// so the pictures show a window as it might stand.
fn word_of(port: &Port, key: &str, code: Code) -> String {
    let default = row_of(port).default_value();
    match code {
        Code::Flag => if default == Val::Bool(true) {
            "yes"
        } else {
            "no"
        }
        .to_owned(),
        Code::Num => {
            let (lo, hi) = range_of(port, key).expect("a number row");
            let n = match default {
                Val::Num(n) => n,
                _ => lo,
            };
            format!("{}", n.clamp(lo, hi))
        }
        // Minutes for a row of seconds, and metres for a row of yards.
        Code::Seconds => "5".to_owned(),
        Code::Yards => "1.83".to_owned(),
        Code::Words(words) => {
            let own = match default {
                Val::Pick(i) => words.get(i).filter(|w| !w.is_empty()),
                _ => None,
            };
            (*own
                .or_else(|| words.iter().find(|w| !w.is_empty()))
                .expect("a word"))
            .to_owned()
        }
        Code::Text => "Lugian Orb".to_owned(),
    }
}

/// The engine rows, with their keys and how they are worded.
fn engine_rows() -> impl Iterator<Item = (&'static Port, &'static str, Code)> {
    ports::PORTS.iter().filter_map(|p| match p.bind {
        Bind::Engine(key, code) => Some((p, key, code)),
        _ => None,
    })
}

/// A character in the world whose run controller has told every view the window reads.
pub(crate) fn fed(h: &mut Harness) {
    let a = &mut h.ui.windows.automation.view;
    a.combat.reach = Some(ReachView {
        monster: 50,
        ring: 5,
        blast: 0,
        nav_tenths: 15,
    });
    a.loot = Some(LootView {
        profiles: vec!["Standard".into(), "Rares".into()],
        profile: Some("Rares".into()),
        combine_bags: true,
    });
    a.knobs = engine_rows()
        .map(|(p, key, code)| (key, word_of(p, key, code)))
        .collect();
    // The looter's corpse range, which the dashboard's Corpse Max shows in yards.
    a.knobs.insert("rynth.range_max_yards", "20".to_owned());
    // Auto-Combat's Approach Range, which the dashboard's Ranges drawer shows.
    a.knobs.insert("combat.approach", "2".to_owned());
    a.recharge = Some(RechargeView {
        lines: LINES.iter().map(|k| (*k, 40)).collect(),
        failsafe_recall: false,
        held: [false; 3],
    });
    a.sort_settings = Some((&SortSettings::default()).into());
    a.crafting = Some(CraftingView {
        percent: 100,
        below: 2,
        up_to: 5,
        ..CraftingView::default()
    });
    for f in [BotFeature::Loot, BotFeature::SelfBuff] {
        a.features.insert(
            f,
            FeatureView {
                on: false,
                ..FeatureView::default()
            },
        );
    }
}

fn opened() -> (Harness, GameState) {
    let state = in_world();
    let (mut h, _) = harness_and_art(ColourScheme::Horizon);
    h.frame(&state);
    h.ui.windows.open_by_name("rynth-settings");
    fed(&mut h);
    for _ in 0..4 {
        h.frame(&state);
    }
    let _ = h.ui.windows.automation.take_requests();
    let _ = h.ui.windows.automation.take_combat_requests();
    (h, state)
}

fn find(h: &Harness, name: &str) -> Option<Rect> {
    h.ui.windows
        .rynth_settings
        .controls
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
}

fn control(h: &Harness, name: &str) -> Rect {
    find(h, name).unwrap_or_else(|| {
        let all: Vec<&String> =
            h.ui.windows
                .rynth_settings
                .controls
                .iter()
                .map(|(n, _)| n)
                .collect();
        panic!("no control {name:?} in {all:?}")
    })
}

fn shows(h: &Harness, text: &str) -> bool {
    h.ui.windows.rynth_settings.texts.iter().any(|t| t == text)
}

fn window(h: &Harness) -> Rect {
    h.ui.windows
        .rects(1.0)
        .into_iter()
        .find(|(w, _)| *w == WindowId::RynthSettings)
        .map(|(_, r)| r)
        .expect("open")
}

fn tab(h: &mut Harness, state: &GameState, name: &str) {
    let r = reach_tab(h, state, name);
    click_rect(h, state, r);
    assert_eq!(
        rynth_settings::tabs()[h.ui.windows.rynth_settings.tab].name,
        name
    );
}

/// Scrolls the sidebar until the tab `name` is in sight, and its place.
pub(crate) fn reach_tab(h: &mut Harness, state: &GameState, name: &str) -> Rect {
    let name = format!("tab {name}");
    let win = window(h);
    let r = control(h, &name);
    let top = control(h, "pyreal options").y;
    if r.y < top {
        h.ui.windows.rynth_settings.tab_scroll -= top - r.y;
    } else if r.bottom() > win.bottom() - 20.0 {
        h.ui.windows.rynth_settings.tab_scroll += r.bottom() - win.bottom() + 20.0;
    }
    h.frame(state);
    control(h, &name)
}

/// Scrolls the rows until the control `name` is in sight, and its place.
fn reach(h: &mut Harness, state: &GameState, name: &str) -> Rect {
    h.ui.windows.rynth_settings.scroll = 0.0;
    h.frame(state);
    let win = window(h);
    // The rows start under the summary band, or under the header where there is none.
    let top = find(h, "hide not ported")
        .or_else(|| find(h, "pyreal options"))
        .expect("the band or the header")
        .bottom()
        + 4.0;
    for _ in 0..80 {
        let r = control(h, name);
        if r.y >= top && r.bottom() < win.bottom() - 30.0 {
            return r;
        }
        h.ui.windows.rynth_settings.scroll += 120.0;
        h.frame(state);
        h.frame(state);
    }
    control(h, name)
}

/// Presses the control `name` where it stands.
fn press(h: &mut Harness, state: &GameState, name: &str) {
    let r = control(h, name);
    click_rect(h, state, r);
}

fn click(h: &mut Harness, state: &GameState, name: &str) {
    let r = reach(h, state, name);
    click_rect(h, state, r);
}

/// What the run controller was asked since the last call.
fn asked(h: &mut Harness) -> Vec<AutomationRequest> {
    h.ui.windows.automation.take_requests()
}

fn combat_asked(h: &mut Harness) -> Vec<CombatRequest> {
    h.ui.windows.automation.take_combat_requests()
}

#[test]
fn it_opens_by_name_and_the_dashboards_settings_launcher_opens_it() {
    let (h, _) = opened();
    assert!(h.ui.windows.is_open(WindowId::RynthSettings));
    assert_eq!(
        WindowId::from_name("rynthai-settings"),
        Some(WindowId::RynthSettings)
    );
    // Pyreal's own Options stays its own window.
    assert!(!h.ui.windows.is_open(WindowId::Options));
}

#[test]
fn the_tabs_and_their_rows_are_rynthais_in_its_order() {
    let tabs = rynth_settings::tabs();
    let names: Vec<&str> = tabs.iter().map(|t| t.name).collect();
    assert_eq!(names, TABS);
    // The group headings stand over the first tab of each group.
    let groups: Vec<(&str, Option<&str>)> = tabs.iter().map(|t| (t.name, t.group)).collect();
    assert_eq!(groups[0].1, Some("RynthCore \u{b7} this PC"));
    assert_eq!(groups[3].1, Some("RynthAi \u{b7} saved in the profile"));
    assert_eq!(groups[14].1, Some("RynthSort \u{b7} this character"));
    assert_eq!(groups[16].1, Some("Global Inventory \u{b7} this PC"));
    assert_eq!(groups[17].1, Some("Chat Translate \u{b7} this PC"));
    assert_eq!(groups[21].1, Some("RynthOracle \u{b7} this PC"));
    assert_eq!(groups[26].1, Some("RynthVision \u{b7} this PC"));
    assert_eq!(groups[30].1, Some("Support"));
    assert_eq!(groups.iter().filter(|(_, g)| g.is_some()).count(), 8);
    // RynthAi's schema holds 353 rows a person can set or press, in 64 sections, and Pyreal adds
    // three beside its Arc Clearance: an arrow arc's length, and a spell arc's height and length.
    // RynthAi's AutoTrade, under Vendoring, is six rows and a section more.
    let rows: usize = tabs
        .iter()
        .map(|t| t.rows.iter().filter(|r| r.is_setting()).count())
        .sum();
    // RynthAi's 362, the 14 of Pyreal's own looter section (Drain With Macro Off is RynthAi's
    // Items panel's), the 5 for salvaging what you
    // carry, the 4 of route recording that RynthAi keeps out of its window, Record Spacing from
    // its Nav panel, Lines to Other Monsters, which RynthAi draws with Show Line of Sight, and
    // Pyreal's own No melee on monsters in lava or acid and Traverse Known Traps; less the 101 rows that can never do
    // anything in Pyreal, that RynthAi never reads or that Pyreal does its own way. The Hotkeys
    // editor and Remember Open Windows and Positions were among those, and they work in Pyreal
    // now, so they are counted again. The 7 of RynthAi's Crafting tab's Ammo part sit under
    // Missile Ammo Crafting. RynthAi's Patrol Follows Monsters and Attack Through Doors (both
    // 2026-12-11) came after the 362, and so did Keep Hunting After Death, Slayer Must Match
    // Element, Buff with the best melee-defense wand, Loot Salvage Without A UST, Walk to Corpse
    // Min before opening, Track Monster Locations and the 5 of Chat Messages. RynthAi's 2026-12-21
    // snapshot brought the 9 of Heal Others and Interface Text Size; its RynthCore toolbar rows
    // are among those Pyreal leaves out. The 9 of the Buff Bot are RynthAi's own rows under its
    // schema's. Fast Weapon Swap, the 2 of Debuff While Armed and Weapon Swaps Per Minute (its
    // Advanced Settings') too, and the 2 of Use When Passing. Debuffs only and Vulned monsters
    // first came with its 2026-12-22 snapshot. Follow Through Portals is Pyreal's own, as
    // RynthAi's follow takes the leader's portal with no switch, and so is Assist The Leader, as
    // RynthAi's follow only follows. So are the 20 of Safety Stops'
    // stops for deaths, hours, burden, kits, ammunition, vitae and the route's end, and the
    // recall after each stop. RynthAi's Stuck Cast Break was left out until
    // Pyreal could break a stuck cast. The 6 of Void Magic Debuffs are Pyreal's own. Show No
    // Components Warning came with its 2026-11-27 build. RynthOracle's 17 were on
    // its About, Guide and Ask tabs. The 5 of Crafting, RynthSort's 10, Global Inventory's 2
    // and Chat Translate's 21 were in those plugins' own windows. RynthVision's 15 are its own
    // window's, with Show Terrain Passability taken out of Navigation for them. The 2 of the
    // Day/Night Timer are Pyreal's, for RynthSuite's rows of its size and its window. The 5 of the
    // RynthCore Bar are its toolbar's 4 and Pyreal's switch. Mark Sell Loot As Junk is Pyreal's own.
    assert_eq!(
        rows,
        362 + 14 + 5 + 4 + 1 + 1 + 1 + 1 - 101
            + 2
            + 7
            + 1
            + 1
            + 11
            + 9
            + 1
            + 9
            + 4
            + 2
            + 1
            + 1
            + 22
            + 1
            + 6
            + 1
            + 17
            + 38
            + 14
            + 2
            + 5
            + 1
    );
    let sections: usize = tabs
        .iter()
        .map(|t| {
            t.rows
                .iter()
                .filter(|r| matches!(r.kind, Kind::Section))
                .count()
        })
        .sum();
    // Less the 11 sections left with no row; RynthAi's Monster Locations, Chat Messages, Heal
    // Others, the Buff Bot, Debuff While Armed and Use When Passing came after, and Pyreal's Void
    // Magic Debuffs, RynthOracle's ten and the 17 of Crafting, RynthSort, Global
    // Inventory and Chat Translate, then RynthVision's 4, the Day/Night Timer's and the
    // RynthCore Bar's.
    assert_eq!(
        sections,
        65 + 4 - 11 + 2 + 1 + 1 + 1 + 1 + 1 + 10 + 17 + 4 + 1 + 1
    );
    // Ids are unique, and every row a condition names is there.
    let mut ids: Vec<&str> = rynth_settings::setting_rows().map(|(_, r)| r.id).collect();
    ids.sort_unstable();
    let before = ids.len();
    ids.dedup();
    assert_eq!(before, ids.len(), "ids are unique");
    for (_, r) in tabs.iter().flat_map(|t| t.rows.iter().map(move |r| (t, r))) {
        match r.when {
            Cond::Is(i) | Cond::Not(i) | Cond::Eq(i, _) | Cond::Ne(i, _) | Cond::Filled(i) => {
                assert!(ids.binary_search(&i).is_ok(), "{} names {i}", r.label);
            }
            Cond::Always | Cond::Never => {}
        }
    }
}

#[test]
fn the_window_draws_the_sidebar_header_and_summary() {
    let (mut h, state) = opened();
    for name in TABS {
        control(&h, &format!("tab {name}"));
    }
    for group in [
        "RynthCore \u{b7} this PC",
        "RynthAi \u{b7} saved in the profile",
        "RynthSort \u{b7} this character",
        "Global Inventory \u{b7} this PC",
        "Chat Translate \u{b7} this PC",
        "RynthOracle \u{b7} this PC",
        "Support",
    ] {
        assert!(shows(&h, group), "{group}");
    }
    assert!(shows(&h, "Advanced Settings > Interface"));
    // Per-tab counts on the sidebar tabs that still miss something, and none on the others.
    let (ported, total) = ports::totals();
    for t in rynth_settings::tabs() {
        let (p, of) = ports::counts(t);
        let count = format!("{p}/{of}");
        assert_eq!(shows(&h, &count), p < of, "{} {count}", t.name);
    }
    assert!(rynth_settings::tabs().iter().any(|t| {
        let (p, of) = ports::counts(t);
        p == of
    }));
    tab(&mut h, &state, "Recharge");
    h.frame(&state);
    assert!(shows(&h, "Advanced Settings > Recharge"));
    // The summary band shows the counts in figures and says the rest when the pointer rests on it.
    assert!(shows(&h, &format!("{ported} / {total}")));
    let band = control(&h, "summary");
    h.move_to(band.x + 4.0, band.y + band.h / 2.0);
    for _ in 0..40 {
        h.frame(&state);
    }
    let recharge = &rynth_settings::tabs()[h.ui.windows.rynth_settings.tab];
    let (p, of) = ports::counts(recharge);
    let summary = format!("{ported} of {total} settings are ported (this tab {p} of {of}).");
    assert!(
        h.ui.windows
            .rynth_settings
            .texts
            .iter()
            .any(|t| t.contains(&summary)),
        "{summary} in {:?}",
        h.ui.windows.rynth_settings.texts
    );
    // Pyreal's own Options is a button away.
    press(&mut h, &state, "pyreal options");
    assert!(h.ui.windows.is_open(WindowId::Options));
}

#[test]
fn every_row_a_tab_shows_is_drawn() {
    let (mut h, state) = opened();
    for (i, t) in rynth_settings::tabs().iter().enumerate() {
        tab(&mut h, &state, t.name);
        h.frame(&state);
        for row in t.rows.iter().filter(|r| counted(r)) {
            if !matches!(row.when, Cond::Always) {
                continue;
            }
            let name = match row.kind {
                Kind::Int { .. } | Kind::Float { .. } => format!("{} box", row.id),
                Kind::Trace | Kind::Checks { .. } => format!("{} all on", row.id),
                _ => row.id.to_owned(),
            };
            assert!(
                find(&h, &name).is_some(),
                "tab {i} {}: {} has no control {name}",
                t.name,
                row.label
            );
        }
    }
}

/// The rows of the tabs named, which are not ported and are drawn.
/// A setting the window draws and counts: not one Pyreal leaves out on purpose.
fn counted(r: &Row) -> bool {
    r.is_setting() && ports::dropped(r.id).is_none()
}

fn greyed_rows(tabs: &[&str]) -> Vec<(&'static str, &'static str, &'static str)> {
    let mut out = Vec::new();
    for t in rynth_settings::tabs()
        .iter()
        .filter(|t| tabs.contains(&t.name))
    {
        for r in t.rows.iter().filter(|r| counted(r)) {
            if !matches!(r.when, Cond::Always) || ports::port_of(r.id).is_some() {
                continue;
            }
            let name = match r.kind {
                Kind::Int { .. } | Kind::Float { .. } => "up",
                Kind::Combo { .. } | Kind::Button { .. } | Kind::Bool { .. } => "",
                _ => continue,
            };
            out.push((t.name, r.id, name));
        }
    }
    out
}

/// The first row with no port the window draws, by its tab: `None` once every row is ported.
fn first_unported() -> Option<(&'static str, &'static str)> {
    rynth_settings::tabs().iter().find_map(|t| {
        t.rows
            .iter()
            .find(|r| {
                counted(r) && matches!(r.when, Cond::Always) && ports::port_of(r.id).is_none()
            })
            .map(|r| (t.name, r.id))
    })
}

/// With every row ported, no tab draws a row as not ported.
fn nothing_is_drawn_as_not_ported(h: &mut Harness, state: &GameState) {
    for t in rynth_settings::tabs() {
        tab(h, state, t.name);
        h.frame(state);
        assert!(!shows(h, "Not ported yet"), "{}", t.name);
    }
}

#[test]
fn a_row_with_nothing_behind_it_is_greyed_and_cannot_be_pressed_or_changed() {
    let (mut h, state) = opened();
    let before_prefs = h.ui.windows.rynthai.state.prefs.clone();
    let names: Vec<&str> = rynth_settings::tabs().iter().map(|t| t.name).collect();
    let greyed = greyed_rows(&names);
    if first_unported().is_none() {
        assert!(greyed.is_empty());
        nothing_is_drawn_as_not_ported(&mut h, &state);
        return;
    }
    for (tab_name, id, part) in greyed {
        tab(&mut h, &state, tab_name);
        let name = if part.is_empty() {
            id.to_owned()
        } else {
            format!("{id} {part}")
        };
        let at = reach(&mut h, &state, &name);
        click_rect(&mut h, &state, at);
        assert!(asked(&mut h).is_empty(), "{id} asked the run controller");
        assert!(combat_asked(&mut h).is_empty(), "{id} asked Auto-Combat");
        assert!(
            !h.ui.windows.rynth_settings.takes_escape(),
            "{id} opened a list"
        );
        assert!(
            !h.ui.windows.is_open(WindowId::Options),
            "{id} opened a window"
        );
    }
    assert_eq!(h.ui.windows.rynthai.state.prefs, before_prefs);
}

#[test]
fn a_greyed_row_carries_the_badge_and_a_tooltip_saying_what_is_missing() {
    let (mut h, state) = opened();
    let Some((tab_name, name)) = first_unported() else {
        nothing_is_drawn_as_not_ported(&mut h, &state);
        return;
    };
    tab(&mut h, &state, tab_name);
    h.frame(&state);
    assert!(shows(&h, "Not ported yet"));
    let r = reach(&mut h, &state, name);
    h.move_to(r.x + 4.0, r.y + 4.0);
    for _ in 0..40 {
        h.frame(&state);
    }
    let gap = ports::GAPS
        .iter()
        .find(|g| name.starts_with(g.prefix))
        .expect("a gap");
    let line = format!("Not ported yet. {}", gap.missing);
    assert!(
        shows(&h, &line),
        "{line} in {:?}",
        h.ui.windows.rynth_settings.texts
    );
}

#[test]
fn hide_not_ported_rows_leaves_only_the_rows_that_work() {
    let (mut h, state) = opened();
    assert!(!h.ui.windows.rynth_settings.hide_missing, "off at first");
    let unported = first_unported();
    let (tab_name, missing) = unported.unwrap_or(("Looting", ""));
    tab(&mut h, &state, tab_name);
    h.frame(&state);
    if unported.is_some() {
        assert!(find(&h, missing).is_some());
    }
    press(&mut h, &state, "hide not ported");
    h.frame(&state);
    assert!(h.ui.windows.rynth_settings.hide_missing);
    if unported.is_some() {
        assert!(find(&h, missing).is_none(), "left out");
    }
    assert!(!shows(&h, "Not ported yet"));
    // Every row on Ranges is ported, so every one stays.
    tab(&mut h, &state, "Ranges");
    h.frame(&state);
    for id in [
        "ranges/standard-ranges-yards/disengage-range",
        "ranges/corpse-acquisition-yards/corpse-min-yd",
        "ranges/standard-ranges-yards/monster-range",
        "ranges/standard-ranges-yards/ring-range",
        "ranges/corpse-acquisition-yards/corpse-max-yd",
    ] {
        assert!(find(&h, &format!("{id} box")).is_some(), "{id} kept");
    }
    // On Hotkeys the editor stays.
    tab(&mut h, &state, "Hotkeys");
    h.frame(&state);
    assert!(!shows(&h, "Not ported yet"));
    assert!(shows(&h, "Hotkeys On"));
    // Off again, they are back.
    tab(&mut h, &state, tab_name);
    h.frame(&state);
    press(&mut h, &state, "hide not ported");
    h.frame(&state);
    assert!(!h.ui.windows.rynth_settings.hide_missing);
    if unported.is_some() {
        assert!(shows(&h, "Not ported yet"));
        assert!(find(&h, missing).is_some());
    }
}

/// The window as a build without `rynth-unported` draws it: what isn't ported left out.
fn opened_without_unported() -> (Harness, GameState) {
    let (mut h, state) = opened();
    h.ui.windows.rynth_unported = Unported(false);
    for _ in 0..2 {
        h.frame(&state);
    }
    (h, state)
}

/// Whether the row `id` has a control drawn this frame: its own, or one named after it.
fn drawn(h: &Harness, id: &str) -> bool {
    let named = format!("{id} ");
    h.ui.windows
        .rynth_settings
        .controls
        .iter()
        .any(|(n, _)| n == id || n.starts_with(&named))
}

/// The headings of `tab` over settings that are all unported and always shown.
fn unported_sections(tab: &rynth_settings::Tab) -> Vec<&'static str> {
    let mut out = Vec::new();
    for (i, head) in tab.rows.iter().enumerate() {
        if !matches!(head.kind, Kind::Section) {
            continue;
        }
        let under: Vec<&Row> = tab.rows[i + 1..]
            .iter()
            .take_while(|r| !matches!(r.kind, Kind::Section))
            .filter(|r| counted(r))
            .collect();
        if !under.is_empty()
            && under
                .iter()
                .all(|r| ports::port_of(r.id).is_none() && matches!(r.when, Cond::Always))
        {
            out.push(head.label);
        }
    }
    out
}

#[test]
fn the_build_shows_what_isnt_ported_only_with_rynth_unported() {
    assert_eq!(Unported::default().0, cfg!(feature = "rynth-unported"));
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let art = Arc::new(Art::new(Arc::new(pieces)));
    let ui = HorizonUi::new(art, HorizonOptions::default());
    assert_eq!(ui.windows.rynth_unported, Unported::default());
}

#[test]
fn without_unported_no_unported_row_control_or_count_is_drawn() {
    let (mut h, state) = opened_without_unported();
    // No count on any tab, no summary band and no Hide not-ported rows.
    for t in rynth_settings::tabs() {
        let (p, of) = ports::counts(t);
        assert!(!shows(&h, &format!("{p}/{of}")), "{} {p}/{of}", t.name);
    }
    let (ported, total) = ports::totals();
    assert!(!shows(&h, &format!("{ported} / {total}")));
    assert!(find(&h, "summary").is_none());
    assert!(find(&h, "hide not ported").is_none());
    let mut kept = 0;
    let mut left_out = 0;
    for t in rynth_settings::tabs() {
        tab(&mut h, &state, t.name);
        h.frame(&state);
        assert!(!shows(&h, "Not ported yet"), "{}", t.name);
        assert!(!shows(&h, "NOT PORTED YET"), "{}", t.name);
        for row in t.rows.iter().filter(|r| counted(r)) {
            if ports::port_of(row.id).is_none() {
                assert!(!drawn(&h, row.id), "{} {} is drawn", t.name, row.id);
                left_out += 1;
            } else if matches!(row.when, Cond::Always) {
                assert!(drawn(&h, row.id), "{} {} is left out", t.name, row.id);
                kept += 1;
            }
        }
        // A heading over nothing but unported rows goes with them.
        for s in unported_sections(t) {
            assert!(!shows(&h, s), "{} heading {s}", t.name);
        }
    }
    assert_eq!(left_out, total - ported);
    assert!(kept > 200, "{kept} ported rows drawn");
}

#[test]
fn with_unported_every_unported_row_and_count_is_drawn() {
    let (mut h, state) = opened();
    for t in rynth_settings::tabs() {
        tab(&mut h, &state, t.name);
        h.frame(&state);
        let greyed = t.rows.iter().any(|r| {
            counted(r) && matches!(r.when, Cond::Always) && ports::port_of(r.id).is_none()
        });
        assert_eq!(shows(&h, "Not ported yet"), greyed, "{}", t.name);
        for row in t.rows.iter().filter(|r| counted(r)) {
            if matches!(row.when, Cond::Always) {
                assert!(drawn(&h, row.id), "{} {} is left out", t.name, row.id);
            }
        }
        for s in unported_sections(t) {
            assert!(shows(&h, s), "{} heading {s}", t.name);
        }
    }
    control(&h, "summary");
    control(&h, "hide not ported");
    tab(&mut h, &state, "General");
    let id = "general/safety-stops/leave-game-on-death";
    click(&mut h, &state, id);
    assert!(
        h.ui.windows.rynth_settings.takes_escape(),
        "the list is open"
    );
    assert!(find(&h, &format!("{id} item 0")).is_some());
}

#[test]
fn a_ported_number_writes_through_by_arrows_and_by_typing() {
    let (mut h, state) = opened();
    tab(&mut h, &state, "Recharge");
    let id = "recharge/in-combat-target-within-monster-range/heal-at";
    click(&mut h, &state, &format!("{id} up"));
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Recharge(RechargeAsk::Line(
            "health_below",
            41
        ))]
    );
    // Shown at once.
    let line =
        h.ui.windows
            .automation
            .view
            .recharge
            .as_ref()
            .expect("fed")
            .lines[0];
    assert_eq!(line, ("health_below", 41));
    for (typed, want) in [("55", 55), ("500", 100)] {
        click(&mut h, &state, &format!("{id} box"));
        h.input.chars = typed.chars().collect();
        h.frame(&state);
        h.input.keys.push(vk::ENTER);
        h.frame(&state);
        h.frame(&state);
        assert_eq!(
            asked(&mut h),
            [AutomationRequest::Recharge(RechargeAsk::Line(
                "health_below",
                want
            ))],
            "{typed}"
        );
    }
    // The number's box is big enough to use.
    let r = control(&h, &format!("{id} box"));
    assert!(r.w >= 60.0 && r.h >= 20.0, "{r:?}");
    // Another row of the same drawer asks its own line.
    click(
        &mut h,
        &state,
        "recharge/kits-potions/emergency-heal-at down",
    );
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Recharge(RechargeAsk::Line(
            "health_emergency_below",
            39
        ))]
    );
}

#[test]
fn ranges_hunting_and_the_corpse_range_write_through_in_their_own_units() {
    let (mut h, state) = opened();
    tab(&mut h, &state, "Ranges");
    click(
        &mut h,
        &state,
        "ranges/standard-ranges-yards/monster-range up",
    );
    let asks = combat_asked(&mut h);
    assert_eq!(asks.len(), 1, "{asks:?}");
    assert!(matches!(
        asks[0],
        CombatRequest::Reach(pyreal_horizon::ui::panels::automation::ReachAsk::Monster(
            51
        ))
    ));
    // The corpse range is in yards on RynthAi's row and in metres in Pyreal.
    click(
        &mut h,
        &state,
        "ranges/corpse-acquisition-yards/corpse-max-yd box",
    );
    h.input.chars = "50".chars().collect();
    h.frame(&state);
    h.input.keys.push(vk::ENTER);
    h.frame(&state);
    h.frame(&state);
    let asks = asked(&mut h);
    assert_eq!(
        asks,
        [AutomationRequest::Knob(
            "rynth.range_max_yards",
            "50".into()
        )]
    );
    tab(&mut h, &state, "Navigation");
    click(&mut h, &state, "navigation/outdoor-hunt/hunt-range-yd up");
    let asks = combat_asked(&mut h);
    assert!(
        matches!(&asks[..], [CombatRequest::Hunt(HuntAsk::Range(n))] if *n > 0),
        "{asks:?}"
    );
    // Record Spacing is the route recorder's, in tenths of a metre, 1 to 50 metres.
    click(
        &mut h,
        &state,
        "navigation/route-recording/record-spacing-m up",
    );
    assert_eq!(
        combat_asked(&mut h),
        [CombatRequest::Nav(
            pyreal_horizon::ui::panels::navigation::NavRequest::Spacing(55)
        )]
    );
    assert_eq!(h.ui.windows.navigation.view.spacing_tenths, 55);
}

/// Types `text` into the box of the number row `id`.
fn type_into(h: &mut Harness, state: &GameState, id: &str, text: &str) {
    click(h, state, &format!("{id} box"));
    h.input.chars = text.chars().collect();
    h.frame(state);
    h.input.keys.push(vk::ENTER);
    h.frame(state);
    h.frame(state);
}

#[test]
fn the_ranges_go_as_low_as_the_engine_takes_and_no_lower() {
    use pyreal_horizon::ui::panels::automation::ReachAsk;
    let (mut h, state) = opened();
    tab(&mut h, &state, "Ranges");
    // Ring Range's tooltip offers 0 to turn rings off.
    type_into(
        &mut h,
        &state,
        "ranges/standard-ranges-yards/ring-range",
        "0",
    );
    let asks = combat_asked(&mut h);
    assert!(
        matches!(&asks[..], [CombatRequest::Reach(ReachAsk::Ring(0))]),
        "{asks:?}"
    );
    type_into(
        &mut h,
        &state,
        "ranges/standard-ranges-yards/monster-range",
        "1",
    );
    let asks = combat_asked(&mut h);
    assert!(
        matches!(&asks[..], [CombatRequest::Reach(ReachAsk::Monster(2))]),
        "{asks:?}"
    );
    let corpse = "ranges/corpse-acquisition-yards/corpse-max-yd";
    type_into(&mut h, &state, corpse, "0.5");
    let key = "rynth.range_max_yards";
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Knob(key, "1".to_owned())]
    );
    click(&mut h, &state, &format!("{corpse} down"));
    assert_eq!(asked(&mut h), [], "it is at its least");
}

#[test]
fn switches_and_lists_write_through_and_a_choice_pyreal_cant_do_is_greyed() {
    let (mut h, state) = opened();
    tab(&mut h, &state, "Buffing");
    click(&mut h, &state, "buffing/top/enable-buffing");
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Switch {
            feature: BotFeature::SelfBuff,
            on: true
        }]
    );
    tab(&mut h, &state, "Looting");
    // The profile list is the folder's, with the Keep marks only first.
    click(&mut h, &state, "looting/top/loot-profile");
    assert!(
        h.ui.windows.rynth_settings.takes_escape(),
        "the list is open"
    );
    press(&mut h, &state, "looting/top/loot-profile item 1");
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Loot(LootAsk::Profile(Some(
            "Standard".into()
        )))]
    );
    // Loot From: RynthAi's three choices, all of them Pyreal's.
    click(&mut h, &state, "looting/corpse-ownership/loot-from");
    press(&mut h, &state, "looting/corpse-ownership/loot-from item 2");
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Knob(
            "rynth.loot_from",
            "all corpses".into()
        )]
    );
    // Targeting: RynthAi's four rankings and Pyreal's own.
    tab(&mut h, &state, "Combat");
    click(&mut h, &state, "combat/targeting/targeting");
    press(&mut h, &state, "combat/targeting/targeting item 3");
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Knob(
            "combat.ranking",
            "least_turning".into()
        )]
    );
    click(&mut h, &state, "combat/targeting/targeting");
    press(&mut h, &state, "combat/targeting/targeting item 4");
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Knob("combat.ranking", "attacker".into())]
    );
    // Stop Macro On Death is Staying Safe's Stop.
    tab(&mut h, &state, "General");
    click(&mut h, &state, "general/safety-stops/stop-macro-on-death");
    let asks = combat_asked(&mut h);
    assert!(
        matches!(&asks[..], [CombatRequest::StaySafe(c)] if c.after_death == 2),
        "{asks:?}"
    );
    // Leave Game On Death's Exit the game logs out and closes the game.
    click(&mut h, &state, "general/safety-stops/leave-game-on-death");
    press(
        &mut h,
        &state,
        "general/safety-stops/leave-game-on-death item 2",
    );
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Knob(
            "safe.leave_on_death",
            "exit".into()
        )]
    );
}

#[test]
fn patrol_on_login_and_hunt_on_login_are_one_or_the_other() {
    let (mut h, state) = opened();
    tab(&mut h, &state, "General");
    click(&mut h, &state, "general/starting-up/patrol-on-login");
    assert_eq!(
        combat_asked(&mut h),
        [CombatRequest::Hunt(HuntAsk::PatrolOnLogin(true))]
    );
    let hunt = &h.ui.windows.automation.view.combat.hunt;
    assert!(hunt.patrol_on_login && !hunt.on_login);
    click(&mut h, &state, "general/starting-up/hunt-on-login");
    assert_eq!(
        combat_asked(&mut h),
        [CombatRequest::Hunt(HuntAsk::OnLogin(true))]
    );
    let hunt = &h.ui.windows.automation.view.combat.hunt;
    assert!(
        hunt.on_login && !hunt.patrol_on_login,
        "ticking one clears the other"
    );
}

#[test]
fn vaulted_dungeons_and_its_heading_are_left_out() {
    let (mut h, state) = opened();
    tab(&mut h, &state, "General");
    for _ in 0..40 {
        h.ui.windows.rynth_settings.scroll += 120.0;
        h.frame(&state);
    }
    assert!(find(&h, "general/server-features/vaulted-dungeons").is_none());
    assert!(!shows(&h, "Server Features"));
    assert!(!shows(&h, "Vaulted Dungeons"));
}

#[test]
fn the_retail_toolbar_s_place_rows_and_heading_are_left_out() {
    let ids = [
        "interface/in-the-retail-toolbar-s-place/shortcut-bar-size",
        "interface/in-the-retail-toolbar-s-place/game-panel-buttons-size",
        "interface/in-the-retail-toolbar-s-place/selection-size",
    ];
    for id in ids {
        assert!(ports::dropped(id).is_some(), "{id} is left out");
        assert!(ports::port_of(id).is_none(), "{id} has no port");
    }
    for (mut h, state) in [opened(), opened_without_unported()] {
        tab(&mut h, &state, "Interface");
        h.frame(&state);
        for id in ids {
            assert!(find(&h, id).is_none(), "{id} is drawn");
        }
        assert!(!shows(&h, "In The Retail Toolbar's Place"));
        assert!(!shows(&h, "Shortcut bar size"));
    }
}

#[test]
fn a_ported_row_without_a_character_is_greyed_and_asks_nothing() {
    let state = in_world();
    let (mut h, _) = harness_and_art(ColourScheme::Horizon);
    h.frame(&state);
    h.ui.windows.open_by_name("rynth-settings");
    for _ in 0..4 {
        h.frame(&state);
    }
    tab(&mut h, &state, "Recharge");
    click(
        &mut h,
        &state,
        "recharge/in-combat-target-within-monster-range/heal-at up",
    );
    assert!(asked(&mut h).is_empty());
}

#[test]
fn every_ported_row_resolves_to_a_setting_pyreal_has() {
    assert!(ports::mistakes().is_empty(), "{:?}", ports::mistakes());
    let state = in_world();
    let (mut h, _) = harness_and_art(ColourScheme::Horizon);
    h.frame(&state);
    fed(&mut h);
    let live = h.ui.windows.rynth_live(&state);
    for port in ports::PORTS {
        match port.bind {
            Bind::Open(id) => assert!(h.ui.windows.offers(id)),
            _ => assert!(live.contains_key(port.id), "{} has no value", port.id),
        }
        // A dashboard setting has its entry in My settings.
        if let Some(s) = port.pin {
            assert_eq!(port.bind, Bind::Setting(s), "{}", port.id);
        }
        let row = rynth_settings::setting_rows()
            .map(|(_, r)| r)
            .find(|r| r.id == port.id)
            .expect("its row");
        if let (Some(Val::Num(n)), Some((min, max))) = (
            live.get(port.id),
            match port.bind {
                Bind::Engine(key, _) => range_of(port, key),
                _ => range_of(port, ""),
            },
        ) {
            assert!(
                *n >= min - 1.0 && *n <= max + 1.0,
                "{}: {n} outside {min} to {max}",
                row.id
            );
        }
    }
    // Every row has a port or says what it lacks.
    for (_, r) in rynth_settings::setting_rows().filter(|(_, r)| counted(r)) {
        assert!(ports::status(r.id).is_some(), "{}", r.id);
    }
    let ported = rynth_settings::setting_rows()
        .filter(|(_, r)| matches!(ports::status(r.id), Some(Status::Ported(_))))
        .count();
    assert_eq!(ported, ports::PORTS.len());
}

#[test]
fn a_dashboard_setting_is_pinned_from_its_row_and_other_rows_offer_nothing() {
    let (mut h, state) = opened();
    tab(&mut h, &state, "Ranges");
    let r = reach(
        &mut h,
        &state,
        "ranges/standard-ranges-yards/monster-range box",
    );
    h.move_to(r.x - 100.0, r.y + r.h / 2.0);
    h.frame(&state);
    h.input.pressed[1] = true;
    h.frame(&state);
    h.frame(&state);
    let item = control(&h, "pin menu");
    click_rect(&mut h, &state, item);
    assert_eq!(
        h.ui.windows.rynthai.state.prefs.pinned,
        [Setting::MonsterRange]
    );
    // Pressed again it is taken out.
    let r = reach(
        &mut h,
        &state,
        "ranges/standard-ranges-yards/monster-range box",
    );
    h.move_to(r.x - 100.0, r.y + r.h / 2.0);
    h.frame(&state);
    h.input.pressed[1] = true;
    h.frame(&state);
    h.frame(&state);
    press(&mut h, &state, "pin menu");
    assert!(h.ui.windows.rynthai.state.prefs.pinned.is_empty());
    // A row the dashboard has no entry for has no menu.
    tab(&mut h, &state, "Navigation");
    let r = reach(&mut h, &state, "navigation/outdoor-hunt/hunt-range-yd box");
    h.move_to(r.x - 100.0, r.y + r.h / 2.0);
    h.frame(&state);
    h.input.pressed[1] = true;
    h.frame(&state);
    h.frame(&state);
    assert!(find(&h, "pin menu").is_none());
}

#[test]
fn a_per_monster_button_opens_the_monsters_window() {
    let (mut h, state) = opened();
    tab(&mut h, &state, "Spell Combat");
    click(
        &mut h,
        &state,
        "spell-combat/attack-spell-shapes-default-monster/per-monster",
    );
    assert!(h.ui.windows.is_open(WindowId::Monsters));
    let (mut h, state) = opened();
    tab(&mut h, &state, "Spell Combat");
    click(
        &mut h,
        &state,
        "spell-combat/void-magic-debuffs-default-monster/other-debuffs",
    );
    assert!(h.ui.windows.is_open(WindowId::Monsters));
}

#[test]
fn the_audit_is_written_from_the_tables_and_matches_the_file_kept_with_the_code() {
    let text = audit::markdown();
    let (ported, total) = ports::totals();
    assert!(text.contains(&format!("{ported} of {total} settings are ported")));
    for t in TABS {
        assert!(text.contains(&format!("## {t} (")), "{t}");
    }
    assert!(text.contains("## What to build next"));
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../docs/rynthai-settings-port.md");
    if std::env::var_os("PYREAL_UPDATE_AUDIT").is_some() {
        std::fs::write(&path, &text).expect("the audit is written");
    }
    let kept = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        kept == text,
        "docs/rynthai-settings-port.md is out of date: run this test with PYREAL_UPDATE_AUDIT=1"
    );
}

#[test]
fn what_the_port_says_for_itself_follows_the_text_rules() {
    let mut all: Vec<String> = Vec::new();
    for g in ports::GAPS {
        all.push(g.missing.to_owned());
        all.push(g.group.to_owned());
    }
    for p in ports::PORTS {
        all.push(p.note.to_owned());
        all.push(p.bind.says());
        all.extend(p.items.iter().map(|s| (*s).to_owned()));
        all.extend(p.caption.map(str::to_owned));
    }
    all.extend(
        [
            rynth_settings::NO_CHARACTER,
            rynth_settings::LAYOUT_OPEN,
            rynth_settings::NO_CORPSE,
            rynth_settings::NOTHING_POPPED,
            rynth_settings::NO_FOLDER,
        ]
        .map(str::to_owned),
    );
    let bad: Vec<String> = all
        .iter()
        .filter_map(|t| breaks_text_rules(t).map(|why| format!("{why}: {t}")))
        .collect();
    assert!(bad.is_empty(), "{bad:#?}");
    let (mut h, state) = opened();
    for t in ["Combat", "Recharge", "Looting"] {
        tab(&mut h, &state, t);
        h.frame(&state);
        for line in &h.ui.windows.rynth_settings.texts {
            // RynthAi's own labels and tooltips are kept as they are; the port's sentences are not.
            if line.starts_with("Not ported yet.") || line.contains("settings are ported") {
                assert_eq!(breaks_text_rules(line), None, "{line:?}");
            }
        }
    }
}

#[test]
fn every_control_is_big_enough() {
    let (mut h, state) = opened();
    for t in ["Recharge", "Looting", "Navigation"] {
        tab(&mut h, &state, t);
        h.frame(&state);
        for (name, r) in &h.ui.windows.rynth_settings.controls {
            // The scroll bars are thin, as the dashboard's are: the wheel moves the rows and tabs too.
            if name.ends_with("label") || name.ends_with(" scroll") {
                continue;
            }
            assert!(r.h >= 16.0 && r.w >= 16.0, "{name}: {r:?}");
        }
    }
}

/// A value for the row other than the one it shows, as the window would hand it over.
fn another(port: &Port, key: &str, code: Code, shown: &Val) -> Val {
    match (code, shown) {
        (Code::Flag, Val::Bool(b)) => Val::Bool(!b),
        (Code::Num, Val::Num(n)) => {
            let (lo, hi) = range_of(port, key).expect("a number row");
            Val::Num(if (*n - hi).abs() < 0.5 {
                lo
            } else {
                hi.round()
            })
        }
        (Code::Seconds, Val::Num(n)) => Val::Num(n + 120.0),
        (Code::Yards, Val::Num(n)) => Val::Num(n + 1.0),
        (Code::Words(words), Val::Pick(at)) => Val::Pick(
            words
                .iter()
                .enumerate()
                .position(|(i, w)| i != *at && !w.is_empty())
                // A list of one choice writes that choice.
                .unwrap_or(*at),
        ),
        (Code::Text, Val::Text(_)) => Val::Text("Portal Gem".to_owned()),
        other => panic!("{}: {other:?}", port.id),
    }
}

#[test]
fn every_engine_row_reads_the_engines_value_and_asks_for_the_new_one() {
    let (mut h, state) = opened();
    let mut rows = 0;
    for (port, key, code) in engine_rows() {
        // As the character's file starts.
        fed(&mut h);
        let live = h.ui.windows.rynth_live(&state);
        let word = word_of(port, key, code);
        let shown = live.get(port.id).expect("read").clone();
        assert_eq!(Some(&shown), code.read(&word).as_ref(), "{key}");
        let new = another(port, key, code, &shown);
        let word = code.write(&new).expect("a word");
        let mut out = Outcome::default();
        h.ui.windows
            .rynth_write(&state, port.id, &new, 0.0, &mut out);
        assert_eq!(
            asked(&mut h),
            [AutomationRequest::Knob(key, word.clone())],
            "{key}"
        );
        // Shown at once, as the engine will say it.
        assert_eq!(
            h.ui.windows.automation.view.knobs.get(key),
            Some(&word),
            "{key}"
        );
        let after = h.ui.windows.rynth_live(&state);
        let read = after.get(port.id).expect("read");
        match (read, &new) {
            (Val::Num(a), Val::Num(b)) => assert!((a - b).abs() < 0.02, "{key}: {a} {b}"),
            _ => assert_eq!(read, &new, "{key}"),
        }
        rows += 1;
    }
    assert_eq!(rows, engine_rows().count());
    assert!(rows > 160, "{rows}");
}

#[test]
fn engine_rows_are_greyed_with_no_character_and_where_the_world_refuses_them() {
    let (mut h, _) = harness_and_art(ColourScheme::Horizon);
    let state = in_world();
    h.frame(&state);
    // No character has told its settings.
    let live = h.ui.windows.rynth_live(&state);
    for (port, key, _) in engine_rows() {
        assert!(!live.contains_key(port.id), "{key}");
    }
    h.ui.windows.open_by_name("rynth-settings");
    for _ in 0..4 {
        h.frame(&state);
    }
    tab(&mut h, &state, "Combat");
    click(&mut h, &state, "combat/targeting/target-lock");
    assert!(asked(&mut h).is_empty());

    // A world that refuses Auto-Loot holds its rows.
    let (mut h, _) = harness_and_art(ColourScheme::Horizon);
    let state = ruled(&[(BotFeature::Loot, BotRule::Deny)]);
    h.frame(&state);
    h.ui.windows.open_by_name("rynth-settings");
    fed(&mut h);
    for _ in 0..4 {
        h.frame(&state);
    }
    let _ = asked(&mut h);
    tab(&mut h, &state, "Looting");
    click(&mut h, &state, "looting/top/boost-loot-priority");
    assert!(asked(&mut h).is_empty());
}

#[test]
fn auto_cram_is_held_while_rynth_sorts_auto_sort_is_on() {
    const ROW: &str = "inventory/packs/enable-autocram";
    let (mut h, state) = opened();
    assert!(!h.ui.windows.rynth_held(&state).contains_key(ROW));
    h.ui.windows.automation.view.auto_sort = true;
    let held = h.ui.windows.rynth_held(&state);
    assert!(held[ROW].contains("RynthSort"), "{held:?}");
}

#[test]
fn every_choice_of_a_list_has_a_word_pyreal_writes() {
    for (port, key, code) in engine_rows() {
        let Code::Words(words) = code else { continue };
        let items = match row_of(port).kind {
            _ if !port.items.is_empty() => port.items.len(),
            Kind::Combo { items, .. } => items.len(),
            _ => panic!("{key} is no list"),
        };
        assert_eq!(words.len(), items, "{key}");
        for (i, word) in words.iter().enumerate() {
            assert!(!word.is_empty(), "{key} choice {i} has no word");
            assert!(code.write(&Val::Pick(i)).is_some(), "{key} {i}");
        }
    }
}

#[test]
fn seconds_are_kept_as_minutes_and_yards_as_metres() {
    assert_eq!(Code::Seconds.read("5"), Some(Val::Num(300.0)));
    assert_eq!(Code::Seconds.write(&Val::Num(420.0)), Some("7".to_owned()));
    assert_eq!(Code::Yards.read("1.83"), Some(Val::Num(2.0)));
    assert_eq!(Code::Yards.write(&Val::Num(3.0)), Some("2.74".to_owned()));
    assert_eq!(Code::Flag.write(&Val::Bool(false)), Some("no".to_owned()));
    assert_eq!(
        Code::Text.write(&Val::Text("  Orb ".to_owned())),
        Some("Orb".to_owned())
    );
    assert_eq!(Code::Num.read("nonsense"), None);
}

#[test]
fn a_value_the_row_has_no_choice_for_is_listed_as_it_is() {
    let (mut h, state) = opened();
    h.ui.windows
        .automation
        .view
        .knobs
        .insert("recall.spell", "157".to_owned());
    let live = h.ui.windows.rynth_live(&state);
    assert_eq!(
        live.get("general/on-death/recall-spell"),
        Some(&Val::Pick(4))
    );
}

#[test]
fn a_text_row_is_typed_into() {
    let (mut h, state) = opened();
    // Recall Item shows while Recall On Death is Item.
    h.ui.windows
        .automation
        .view
        .knobs
        .insert("recall.after_death", "item".to_owned());
    h.ui.windows
        .automation
        .view
        .knobs
        .insert("recall.item", String::new());
    tab(&mut h, &state, "General");
    click(&mut h, &state, "general/on-death/recall-item");
    h.input.chars = "Orb".chars().collect();
    h.frame(&state);
    h.input.keys.push(vk::ENTER);
    h.frame(&state);
    h.frame(&state);
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Knob("recall.item", "Orb".into())]
    );
}

/// Sets the row `id` as the window does, and what it handed to the client.
fn set_row(h: &mut Harness, state: &GameState, id: &str, val: &Val) -> Outcome {
    let mut out = Outcome::default();
    h.ui.windows.rynth_write(state, id, val, 0.0, &mut out);
    out
}

fn bound(bind: Bind) -> &'static str {
    ports::PORTS
        .iter()
        .find(|p| p.bind == bind)
        .unwrap_or_else(|| panic!("no row is bound to {bind:?}"))
        .id
}

#[test]
fn pyreals_own_options_are_read_and_written() {
    let (mut h, state) = opened();
    let scale = bound(Bind::Client(Client::Scale));
    let out = set_row(&mut h, &state, scale, &Val::Pick(0));
    assert_eq!(out.settings, [("scale".to_owned(), "auto".to_owned())]);
    let out = set_row(&mut h, &state, scale, &Val::Pick(1));
    assert_eq!(out.settings[0].0, "scale");
    assert!(
        out.settings[0].1.parse::<f32>().is_ok(),
        "{:?}",
        out.settings
    );

    let marks = bound(Bind::Client(Client::Mark(
        pyreal_horizon::ui::panels::rynth_settings::MarkField::Guide,
    )));
    let was = h.ui.windows.options_page.nav_marks.guide;
    let out = set_row(&mut h, &state, marks, &Val::Bool(!was));
    assert_eq!(out.settings.len(), 1);
    assert_eq!(h.ui.windows.options_page.nav_marks.guide, !was);
    assert_eq!(h.ui.windows.rynth_live(&state)[marks], Val::Bool(!was));

    let low = bound(Bind::Client(Client::LowPower));
    for on in [true, false] {
        set_row(&mut h, &state, low, &Val::Bool(on));
        assert_eq!(h.ui.windows.rynth_live(&state)[low], Val::Bool(on));
    }

    let places = bound(Bind::Client(Client::RememberWindows));
    assert_eq!(h.ui.windows.rynth_live(&state)[places], Val::Bool(true));
    let out = set_row(&mut h, &state, places, &Val::Bool(false));
    assert_eq!(
        out.settings,
        [(
            pyreal_horizon::options::REMEMBER_WINDOWS_KEY.to_owned(),
            "false".to_owned()
        )]
    );
    assert_eq!(h.ui.windows.rynth_live(&state)[places], Val::Bool(false));
}

/// Takes the settings the window handed over, as the client does before the next frame.
fn keep(h: &mut Harness, out: &Outcome) {
    for (k, v) in &out.settings {
        h.ui.options.rynth_colours.set(k, v);
    }
}

#[test]
fn rynthsuites_theme_is_pyreals_or_custom_and_custom_keeps_the_players_colours() {
    use pyreal_horizon::rynth_colours::{self, THEME_KEY};
    let (mut h, state) = opened();
    let theme = bound(Bind::Client(Client::RynthTheme));
    let background = bound(Bind::Client(Client::RynthColour(2)));
    let reset = bound(Bind::Press(Press::ResetColours));
    // Pyreal's Theme: the colour rows show what the scheme draws and are held.
    let live = h.ui.windows.rynth_live(&state);
    assert_eq!(live[theme], Val::Pick(0));
    let shown = h.ui.windows.rynth_settings.scheme_colours.expect("drawn");
    assert_eq!(live[background], Val::Num(f64::from(shown.background)));
    assert!(h.ui.windows.rynth_held(&state).contains_key(background));
    // Custom starts from the colours on screen, so nothing jumps.
    let out = set_row(&mut h, &state, theme, &Val::Pick(1));
    assert_eq!(out.settings[0], (THEME_KEY.to_owned(), "custom".to_owned()));
    assert_eq!(out.settings.len(), 9, "the theme and the eight colours");
    keep(&mut h, &out);
    h.frame(&state);
    assert!(!h.ui.windows.rynth_held(&state).contains_key(background));
    assert_eq!(
        h.ui.windows.rynth_live(&state)[background],
        Val::Num(f64::from(shown.background))
    );
    // A colour typed is kept as it is, and drawn as it is.
    let out = set_row(
        &mut h,
        &state,
        background,
        &Val::Num(f64::from(0xFF10_2030u32)),
    );
    assert_eq!(
        out.settings,
        [(
            rynth_colours::COLOUR_KEYS[2].to_owned(),
            "#102030".to_owned()
        )]
    );
    keep(&mut h, &out);
    h.frame(&state);
    let custom = h.ui.options.rynth_colours.custom().expect("custom");
    assert_eq!(custom.background, 0xFF10_2030);
    // Reset puts the scheme's colours back; Pyreal's Theme keeps the player's for later.
    let out = set_row(&mut h, &state, reset, &Val::Bool(true));
    keep(&mut h, &out);
    assert_eq!(
        h.ui.options.rynth_colours.custom().map(|c| c.background),
        Some(shown.background)
    );
    let out = set_row(&mut h, &state, theme, &Val::Pick(0));
    assert_eq!(out.settings, [(THEME_KEY.to_owned(), "pyreal".to_owned())]);
    keep(&mut h, &out);
    assert!(h.ui.options.rynth_colours.custom().is_none());
    assert!(h.ui.options.rynth_colours.colours.is_some());
}

#[test]
fn the_land_rows_set_what_is_coloured_on_the_ground() {
    use pyreal_horizon::land_view::{MESH_FLOOR, STEEP, WATER};
    use pyreal_horizon::ui::panels::rynth_settings::{LandField, VisionField};
    let (mut h, state) = opened();
    assert!(
        h.ui.windows.options_page.land_view.shade().is_none(),
        "off until turned on"
    );
    let slopes = bound(Bind::Vision(VisionField::Slopes));
    let water = bound(Bind::Vision(VisionField::Water));
    let look = bound(Bind::Vision(VisionField::Look));
    assert_eq!(slopes, "terrain/ground-overlays/unclimbable-slopes");
    assert_eq!(h.ui.windows.rynth_live(&state)[slopes], Val::Bool(false));
    let out = set_row(&mut h, &state, slopes, &Val::Bool(true));
    assert_eq!(
        out.settings,
        [("rynth-vision-slopes".to_owned(), "true".to_owned())]
    );
    assert_eq!(h.ui.windows.rynth_live(&state)[slopes], Val::Bool(true));
    let shade = h.ui.windows.options_page.land_view.shade().expect("on");
    assert_eq!((shade.steep, shade.water, shade.floor), (STEEP, 0, 0));
    set_row(&mut h, &state, water, &Val::Bool(true));
    let out = set_row(&mut h, &state, look, &Val::Pick(0));
    assert_eq!(
        out.settings,
        [("rynth-vision-overlay-look".to_owned(), "subtle".to_owned())]
    );
    let subtle = h.ui.windows.options_page.land_view.shade().expect("on");
    assert!(subtle.steep >> 24 < STEEP >> 24, "fainter");
    set_row(&mut h, &state, look, &Val::Pick(1));
    let shade = h.ui.windows.options_page.land_view.shade().expect("on");
    assert_eq!((shade.steep, shade.water), (STEEP, WATER));

    let mesh = bound(Bind::Client(Client::Land(LandField::Mesh)));
    let radius = bound(Bind::Client(Client::Land(LandField::Radius)));
    let detail = bound(Bind::Client(Client::Land(LandField::Detail)));
    set_row(&mut h, &state, mesh, &Val::Bool(true));
    set_row(&mut h, &state, radius, &Val::Num(90.0));
    let out = set_row(&mut h, &state, detail, &Val::Num(1200.0));
    assert_eq!(out.settings[0].0, "rynth-navmesh-detail");
    assert_eq!(h.ui.windows.rynth_live(&state)[radius], Val::Num(90.0));
    let shade = h.ui.windows.options_page.land_view.shade().expect("on");
    assert_eq!(
        (shade.floor, shade.radius, shade.most),
        (MESH_FLOOR, 90.0, 1200)
    );
}

#[test]
fn the_hud_lock_row_opens_the_layout() {
    let (mut h, state) = opened();
    let lock = bound(Bind::Client(Client::HudLock));
    assert_eq!(h.ui.windows.rynth_live(&state)[lock], Val::Bool(true));
    set_row(&mut h, &state, lock, &Val::Bool(false));
    assert!(h.ui.windows.is_open(WindowId::Layout));
    h.frame(&state);
    set_row(&mut h, &state, lock, &Val::Bool(true));
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Layout));
}

#[test]
fn the_buttons_do_what_they_say_and_wait_while_there_is_nothing_to_do() {
    let (mut h, state) = opened();
    let press_row = |p: Press| bound(Bind::Press(p));
    let yes = Val::Bool(true);

    // Under Pyreal's Theme the scheme sets the colours, so there are none to reset.
    let out = set_row(&mut h, &state, press_row(Press::ResetColours), &yes);
    assert!(out.settings.is_empty());

    // No corpse is on record: nothing happens.
    set_row(&mut h, &state, press_row(Press::MarkCorpse), &yes);
    assert!(h.ui.windows.waypoints.active.is_none());
    assert!(!h.ui.windows.is_open(WindowId::Map));

    h.ui.windows.waypoints.corpse.mark(
        Corpse {
            ns: 40.4,
            ew: 34.5,
            in_dungeon: false,
            cell: None,
            z: None,
        },
        0.0,
    );
    set_row(&mut h, &state, press_row(Press::MarkCorpse), &yes);
    assert!(h.ui.windows.waypoints.active.is_some());
    assert!(h.ui.windows.is_open(WindowId::Map));

    let out = set_row(&mut h, &state, press_row(Press::ItemCounts), &yes);
    assert_eq!(
        out.settings,
        [("item-counts".to_owned(), "true".to_owned())]
    );
    assert!(h.ui.windows.is_open(WindowId::Inventory));
}

/// Go To My Corpse asks the way to the corpse and walks it once planned, with no press of Start;
/// Stop drops the plan or turns the walk off. Both wait while there is nothing to do.
#[test]
fn go_to_my_corpse_walks_the_way_planned_and_stop_ends_the_walk() {
    use pyreal_client_contract::UiRequest;
    use pyreal_client_runtime::travel::TravelLeg;
    use pyreal_horizon::ui::panels::navigation::NavRequest;

    let (mut h, mut state) = opened();
    let go = bound(Bind::Press(Press::GoToCorpse));
    let stop = bound(Bind::Press(Press::StopCorpse));
    let yes = Val::Bool(true);
    let plan_of = |out: &Outcome| {
        out.requests.iter().find_map(|q| match q {
            UiRequest::TravelPlan { target, .. } => Some(*target),
            _ => None,
        })
    };
    let route = |on: bool| AutomationRequest::Switch {
        feature: BotFeature::CombatRoute,
        on,
    };

    // No corpse on record, and no walk to stop: nothing is asked.
    let out = set_row(&mut h, &state, go, &yes);
    assert!(plan_of(&out).is_none());
    set_row(&mut h, &state, stop, &yes);
    assert!(asked(&mut h).is_empty());

    h.ui.windows.waypoints.corpse.mark(
        Corpse {
            ns: 40.4,
            ew: 34.5,
            in_dungeon: false,
            cell: None,
            z: None,
        },
        0.0,
    );
    // Forgotten, an older corpse still marked is not gone to in its place.
    let newest = h.ui.windows.waypoints.corpse.mark(
        Corpse {
            ns: 12.0,
            ew: 30.0,
            in_dungeon: false,
            cell: None,
            z: None,
        },
        0.0,
    );
    h.ui.windows.waypoints.corpse.forget(newest);
    assert!(h.ui.windows.waypoints.corpse.newest().is_some());
    assert!(plan_of(&set_row(&mut h, &state, go, &yes)).is_none());
    h.ui.windows.waypoints.corpse.mark(
        Corpse {
            ns: 40.4,
            ew: 34.5,
            in_dungeon: false,
            cell: None,
            z: None,
        },
        0.0,
    );
    // A route with unsaved changes in the Navigation window is not dropped for it.
    h.ui.windows.navigation.view.dirty = true;
    assert!(plan_of(&set_row(&mut h, &state, go, &yes)).is_none());
    h.ui.windows.navigation.view.dirty = false;

    // Stop while the way is asked drops it.
    assert!(plan_of(&set_row(&mut h, &state, go, &yes)).is_some());
    set_row(&mut h, &state, stop, &yes);
    assert!(h.ui.windows.navigate.pending.is_none());
    assert_eq!(asked(&mut h), [route(false)]);

    let target = plan_of(&set_row(&mut h, &state, go, &yes)).expect("the way asked for");
    state.travel.answers += 1;
    state.travel.plan = Some(Ok(vec![TravelLeg::Walk {
        to: target,
        path: Vec::new(),
    }]));
    h.frame(&state);
    let asks = combat_asked(&mut h);
    let said = asks
        .iter()
        .find_map(|a| match a {
            CombatRequest::Nav(NavRequest::NewRoute {
                said,
                to_waypoint: true,
                ..
            }) => Some(said.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{asks:?}"));
    assert!(
        said.ends_with("1 step from where you stand. Walking it now."),
        "{said}"
    );
    assert!(asked(&mut h).contains(&route(true)));

    // Walking it, Stop turns Hunting a route off.
    h.ui.windows.automation.view.features.insert(
        BotFeature::CombatRoute,
        FeatureView {
            on: true,
            ..FeatureView::default()
        },
    );
    set_row(&mut h, &state, stop, &yes);
    assert_eq!(asked(&mut h), [route(false)]);
    // A route walked by Start is no walk of its own.
    set_row(&mut h, &state, stop, &yes);
    assert!(asked(&mut h).is_empty());
}

/// An instrument: the window on several of its tabs and with a list open, in Pyreal's two schemes
/// and in Custom colours, into `<PYREAL_UI_SHOTS>/rynth-settings-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_rynth_settings_window_for_a_person_to_look_at() {
    use pyreal_horizon::rynth_colours::{COLOUR_KEYS, THEME_KEY};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = in_world();
    let custom = [
        "#5BD6C8", "#F0E070", "#141C24", "#0E141A", "#222E3A", "#3A4A5A", "#E6EEF4", "#8A9AA8",
    ];
    for (scheme, scheme_name, own) in [
        (ColourScheme::Horizon, "horizon", false),
        (ColourScheme::ThroneOfDestiny, "throne", false),
        (ColourScheme::Horizon, "custom", true),
    ] {
        for (name, list) in [
            ("Recharge", None),
            ("Combat", None),
            ("Spell Combat", None),
            ("Combat", Some("combat/targeting/targeting")),
            ("Navigation", None),
            ("Looting", None),
            ("Interface", None),
            ("Inventory", None),
            ("Crafting", None),
            ("Sorting", None),
            ("Item Order", None),
            ("Records", None),
            ("Translation", None),
            ("Languages", None),
            ("Channels", None),
            ("Service", None),
            ("Quests", None),
            ("Timers", None),
            ("Guide", None),
            ("Ask", None),
            ("About", None),
            ("General", None),
        ] {
            let (mut h, art) = harness_and_art(scheme);
            h.ui.windows.rynth_unported = crate::ui_shots::unported();
            if own {
                h.ui.options.rynth_colours.set(THEME_KEY, "custom");
                for (k, v) in COLOUR_KEYS.iter().zip(custom) {
                    h.ui.options.rynth_colours.set(k, v);
                }
            }
            h.frame(&state);
            h.ui.windows.open_by_name("rynth-settings");
            fed(&mut h);
            // The timers' lines on, so the row under them shows.
            h.ui.windows.rynth_oracle.state.settings.alert_timers = name == "Timers";
            if name == "General" {
                // The stops on, so their lines and recalls show.
                let knobs = &mut h.ui.windows.automation.view.knobs;
                for (_, key, code) in engine_rows() {
                    if key.starts_with("recall.") && matches!(code, Code::Flag) {
                        knobs.insert(key, "yes".to_owned());
                    }
                }
                knobs.insert("recall.after_encumbered", "lifestone".to_owned());
                knobs.insert("recall.after_low_ammo", "2645".to_owned());
            }
            for _ in 0..20 {
                h.frame(&state);
            }
            tab(&mut h, &state, name);
            if name == "General" {
                reach(
                    &mut h,
                    &state,
                    "general/safety-stops/recall-after-other-stops",
                );
            }
            if let Some(id) = list {
                click(&mut h, &state, id);
            }
            for _ in 0..10 {
                h.frame(&state);
            }
            h.move_to(0.0, 0.0);
            h.frame(&state);
            crate::ui_shots::write(
                &dir.join(format!(
                    "rynth-settings-{}-{scheme_name}{}.png",
                    name.to_lowercase(),
                    if list.is_some() { "-list" } else { "" }
                )),
                &h,
                &art,
            );
        }
    }
}

#[test]
fn the_looters_buttons_on_the_looting_tab_send_their_words() {
    let (mut h, state) = opened();
    tab(&mut h, &state, "Looting");
    // There is one looter: nothing to pick.
    assert!(find(&h, "looting/looter/looter").is_none());
    click(&mut h, &state, "looting/looter/why-not-looted");
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Word(vec!["loot".into(), "why".into()])]
    );
    click(&mut h, &state, "looting/looter/level-viii-scrolls");
    h.frame(&state);
    // The Level VIII Scrolls window is the Spellbook's Research tab.
    assert!(h.ui.windows.is_open(WindowId::Actions));
    assert!(!h.ui.windows.is_open(WindowId::Scribe));
}

#[test]
fn salvaging_what_you_carry_shows_its_button_only_once_switched_on() {
    let (mut h, state) = opened();
    h.ui.windows
        .automation
        .view
        .knobs
        .insert("rynth.salvage_carried", "no".to_owned());
    tab(&mut h, &state, "Inventory");
    h.frame(&state);
    assert!(find(&h, "inventory/salvage-carried/salvage-them-now").is_none());
    click(
        &mut h,
        &state,
        "inventory/salvage-carried/list-what-would-go",
    );
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Word(vec!["autosalvage".into()])]
    );
    click(
        &mut h,
        &state,
        "inventory/salvage-carried/salvage-carried-items",
    );
    assert!(matches!(
        &asked(&mut h)[..],
        [AutomationRequest::Knob("rynth.salvage_carried", _)]
    ));
    h.frame(&state);
    click(&mut h, &state, "inventory/salvage-carried/salvage-them-now");
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Word(vec![
            "autosalvage".into(),
            "force".into()
        ])]
    );
}

#[test]
fn buffs_left_out_asks_for_the_list_in_chat() {
    let (mut h, state) = opened();
    tab(&mut h, &state, "Buffing");
    click(&mut h, &state, "buffing/top/buffs-left-out");
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Word(vec![
            "buff".into(),
            "skipped".into()
        ])]
    );
}

#[test]
fn ammo_to_make_lists_the_recipes_kinds_in_their_order() {
    use pyreal_automation::combat::fletching::recipes;
    let words = pyreal_horizon::ui::panels::rynth_settings::ports::AMMO_KIND_WORDS;
    assert_eq!(words[0], "highest");
    assert_eq!(&words[1..], recipes::tiers());
    for w in words {
        assert!(recipes::resolve_tier(w).is_some(), "{w}");
    }
}

#[test]
fn a_list_longer_than_the_window_scrolls_to_its_last_choice() {
    let id = "combat/missile-ammo-crafting/ammo-to-make";
    let words = ports::AMMO_KIND_WORDS;
    let last = words.len() - 1;
    let (mut h, state) = opened();
    tab(&mut h, &state, "Combat");
    click(&mut h, &state, id);
    // It opens on the choice in use.
    let first = control(&h, &format!("{id} item 0"));
    h.move_to(first.x + first.w / 2.0, first.y + first.h / 2.0);
    for _ in 0..words.len() {
        h.input.wheel = -1.0;
        h.frame(&state);
    }
    h.input.wheel = 0.0;
    h.frame(&state);
    let r = control(&h, &format!("{id} item {last}"));
    assert!(r.bottom() <= window(&h).bottom(), "{r:?}");
    click_rect(&mut h, &state, r);
    let key = "combat.ammo_kind";
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Knob(key, words[last].to_owned())]
    );
    // With the last choice in use it opens there.
    let a = &mut h.ui.windows.automation.view;
    a.knobs.insert(key, words[last].to_owned());
    h.frame(&state);
    click(&mut h, &state, id);
    control(&h, &format!("{id} item {last}"));
}

#[test]
fn the_trace_categories_are_ticked_three_to_a_row_and_write_the_levels() {
    let (mut h, state) = opened();
    tab(&mut h, &state, "Diagnostics");
    h.frame(&state);
    let id = "diagnostics/trace-per-category/categories";
    let _ = reach(&mut h, &state, &format!("{id} Combat"));
    press(&mut h, &state, &format!("{id} Combat"));
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Knob("diag.trace", "Combat=1".into())]
    );
    press(&mut h, &state, &format!("{id} all on"));
    let all = asked(&mut h);
    let [AutomationRequest::Knob("diag.trace", words)] = &all[..] else {
        panic!("{all:?}");
    };
    assert_eq!(
        pyreal_plugin_api::TraceLevels::parse(words).to_words(),
        *words,
        "every category, read back the same"
    );
    assert!(
        words.starts_with("General=1,Commands=1,Combat=1"),
        "{words}"
    );
    press(&mut h, &state, &format!("{id} all off"));
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Knob("diag.trace", String::new())]
    );
    // Three to a row: the fourth category starts the second row.
    let first = find(&h, &format!("{id} General")).expect("drawn");
    let third = find(&h, &format!("{id} Combat")).expect("drawn");
    let fourth = find(&h, &format!("{id} Raycast")).expect("drawn");
    assert!(
        (first.y - third.y).abs() < 0.5 && fourth.y > first.y,
        "{first:?} {third:?} {fourth:?}"
    );
    assert!((fourth.x - first.x).abs() < 0.5);
}

/// A setting the dashboard's drawers show too takes the same numbers in both places.
#[test]
fn a_drawers_setting_has_the_same_range_as_its_row() {
    use pyreal_rynthai_panel::drawers::{spec, Kind as Drawer};
    let mut differ = Vec::new();
    let mut seen = 0;
    for (_, row) in rynth_settings::setting_rows() {
        let Some(Status::Ported(port)) = ports::status(row.id) else {
            continue;
        };
        let setting = match port.bind {
            Bind::Setting(s) => s,
            _ => match port.pin {
                Some(s) => s,
                None => continue,
            },
        };
        seen += 1;
        let (label, drawer, _) = spec(setting);
        let own = match row.kind {
            Kind::Int { min, max, step, .. } => {
                Some((f64::from(min), f64::from(max), f64::from(step)))
            }
            Kind::Float { min, max, step, .. } => {
                Some((f64::from(min), f64::from(max), f64::from(step)))
            }
            _ => None,
        };
        let window = port.range.or(own);
        let drawer = match drawer {
            Drawer::Range { lo, hi, step } => Some((f64::from(lo), f64::from(hi), f64::from(step))),
            _ => None,
        };
        let same = match (window, drawer) {
            (Some(w), Some(d)) => {
                (w.0 - d.0).abs() < 1e-4 && (w.1 - d.1).abs() < 1e-4 && (w.2 - d.2).abs() < 1e-4
            }
            (w, d) => w.is_none() == d.is_none(),
        };
        if !same {
            differ.push(format!("{label}: drawer {drawer:?}, {} {window:?}", row.id));
        }
    }
    assert!(differ.is_empty(), "{differ:#?}");
    assert!(seen > 15, "{seen}");
}

/// The dashboard's tooltips say what the engine does and name rows the window has.
#[test]
fn the_dashboards_tips_agree_with_the_rows() {
    let (_, _, ring) = pyreal_rynthai_panel::drawers::spec(Setting::RingRange);
    assert!(
        ring.contains("Count the current target only if it is within range"),
        "{ring}"
    );
    let death = pyreal_rynthai_panel::hunt::AFTER_DEATH_TIP;
    assert!(!death.contains("Auto-Combat tab"), "{death}");
    let row = rynth_settings::setting_rows()
        .map(|(_, r)| r)
        .find(|r| r.id == "looting/corpse-ownership/travel-back-to-my-corpse")
        .expect("its row");
    assert!(death.contains(row.label), "{death}");
}

/// The value row `id` shows now.
fn shown(h: &Harness, state: &GameState, id: &str) -> Val {
    h.ui.windows.rynth_live(state)[id].clone()
}

#[test]
fn rynth_sorts_rows_ask_the_sorter_and_its_handy_list_opens_in_its_window() {
    let (mut h, state) = opened();
    // They work while RynthSort's own window is shut.
    assert!(!h.ui.windows.is_open(WindowId::RynthSort));
    tab(&mut h, &state, "Sorting");
    click(&mut h, &state, "sorting/auto-sort/auto-sort");
    let sort = |a| AutomationRequest::Sort(a);
    assert_eq!(asked(&mut h), [sort(ScreenAsk::Auto(true))]);
    for (id, val, ask) in [
        (
            "sorting/auto-sort/sort-during-fights",
            Val::Bool(true),
            ScreenAsk::SortInCombat(true),
        ),
        (
            "sorting/timing/wait-before-new-loot-moves",
            Val::Num(12.0),
            ScreenAsk::SettleSecs(12),
        ),
        (
            "sorting/timing/leave-items-i-use-alone-for",
            Val::Num(0.0),
            ScreenAsk::HoldMins(0),
        ),
        (
            "sorting/timing/pause-between-moves",
            Val::Num(450.0),
            ScreenAsk::GapMs(450),
        ),
        (
            "item-order/inside-packs/put-items-in-order-inside-packs",
            Val::Bool(false),
            ScreenAsk::OrderInPacks(false),
        ),
        (
            "item-order/inside-packs/group-by-kind-first",
            Val::Bool(true),
            ScreenAsk::KindFirst(true),
        ),
        (
            "item-order/main-pack/keep-handy-items-at-the-front",
            Val::Bool(true),
            ScreenAsk::HandyFront(true),
        ),
    ] {
        let _ = set_row(&mut h, &state, id, &val);
        assert_eq!(asked(&mut h), [sort(ask)], "{id}");
        assert_eq!(shown(&h, &state, id), val, "{id}");
    }
    let out = set_row(
        &mut h,
        &state,
        "sorting/tidy-pack/use-rynthsort-for-tidy-pack",
        &Val::Bool(true),
    );
    let key = pyreal_horizon::options::RYNTHSORT_BAGS_KEY;
    assert_eq!(out.settings, [(key.to_owned(), "true".to_owned())]);
    tab(&mut h, &state, "Item Order");
    click(&mut h, &state, "item-order/main-pack/handy-list");
    assert!(h.ui.windows.is_open(WindowId::RynthSort));
}

#[test]
fn the_crafting_rows_send_their_words() {
    let (mut h, state) = opened();
    for (id, val, words) in [
        (
            "crafting/auto-confirm-crafting/auto-confirm-crafting",
            Val::Bool(true),
            "autoconfirm on",
        ),
        (
            "crafting/auto-confirm-crafting/lowest-chance",
            Val::Num(75.0),
            "autoconfirm 75",
        ),
        (
            "crafting/make-kits-when-low/make-kits-when-low",
            Val::Bool(true),
            "kits auto on",
        ),
        (
            "crafting/make-kits-when-low/when-fewer-than",
            Val::Num(4.0),
            "kits auto below 4",
        ),
        (
            "crafting/make-kits-when-low/make-up-to",
            Val::Num(9.0),
            "kits auto upto 9",
        ),
    ] {
        let _ = set_row(&mut h, &state, id, &val);
        let words = words.split(' ').map(str::to_owned).collect();
        assert_eq!(asked(&mut h), [AutomationRequest::Word(words)], "{id}");
        assert_eq!(shown(&h, &state, id), val, "{id}");
    }
}

#[test]
fn global_inventorys_rows_are_kept_in_its_file() {
    let d = std::env::temp_dir().join(format!("pyreal-records-rows-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let (mut h, state) = opened();
    h.ui.hud.settings_dir = Some(d.clone());
    h.frame(&state);
    let days = "records/inventory-records/mark-records-stale-after";
    let words = "records/storage/storage-container-words";
    let _ = set_row(&mut h, &state, days, &Val::Num(30.0));
    let _ = set_row(&mut h, &state, words, &Val::Text("chest, coffer".into()));
    let (mut h, state) = opened();
    h.ui.hud.settings_dir = Some(d.clone());
    h.frame(&state);
    assert_eq!(shown(&h, &state, days), Val::Num(30.0));
    assert_eq!(
        shown(&h, &state, words),
        Val::Text("chest, coffer".to_owned())
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_sidebar_scrolls_to_the_tab_a_plugins_gear_asks_for() {
    let (mut h, state) = opened();
    let foot = window(&h).bottom();
    assert!(
        control(&h, "tab Diagnostics").bottom() > foot,
        "off the foot"
    );
    assert!(h.ui.windows.rynth_settings.show_tab("Diagnostics"));
    h.frame(&state);
    let r = control(&h, "tab Diagnostics");
    assert!(r.bottom() < foot, "{r:?} under {foot}");
    assert!(h.ui.windows.rynth_settings.show_tab("Interface"));
    h.frame(&state);
    assert!(control(&h, "tab Interface").y > window(&h).y);
}
