//! The RynthAi window: it opens from its name, draws RynthAi's dashboard with every section, its
//! keys switch the Automation window's features, its launchers open Pyreal's windows, its drawers
//! slide out and widen the window, its options menu opens, and what Pyreal has nothing behind is
//! greyed and asks for nothing. An instrument draws it, drawers open, beside Pyreal's own windows
//! in two colour schemes, into PNG files for a person to look at.

use std::sync::Arc;

use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::{vk, InputFrame};
use pyreal_horizon::ui::panels::automation::{
    AutomationRequest, BuffsView, CombatRequest, FeatureView, NamedAct, NamedKind, NamedRow,
    ReachAsk, ReachView, RechargeAsk, RechargeView, RunState,
};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::scheme::ColourScheme;
use pyreal_horizon::ui::HorizonUi;
use pyreal_plugin_api::BotFeature;
use pyreal_rynthai_panel::{Popup, Unported};

use super::common::in_world;
use crate::Harness;

fn harness(scheme: ColourScheme) -> Harness {
    harness_and_art(scheme).0
}

/// The interface in `scheme` with the client's own pieces, and the art it draws with.
pub(super) fn harness_and_art(scheme: ColourScheme) -> (Harness, Arc<Art>) {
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

/// A run with Combat, Auto-Buff and Auto-Loot on, Combat fighting.
pub(super) fn running(h: &mut Harness) {
    let v = &mut h.ui.windows.automation.view;
    v.run = RunState::Running;
    v.run_line = "Fighting a Drudge Skulker.".into();
    for f in [BotFeature::Combat, BotFeature::SelfBuff, BotFeature::Loot] {
        v.features.insert(
            f,
            FeatureView {
                on: true,
                ..FeatureView::default()
            },
        );
    }
    if let Some(c) = v.features.get_mut(&BotFeature::Combat) {
        c.doing = Some("Fighting a Drudge Skulker.".into());
    }
    v.turn = Some((
        "auto-combat".into(),
        Some("Fighting a Drudge Skulker.".into()),
    ));
}

fn open(h: &mut Harness, state: &GameState) {
    h.frame(state);
    h.ui.windows.open_by_name("rynthai");
    for _ in 0..30 {
        h.frame(state);
    }
}

pub(super) fn control(h: &Harness, name: &str) -> Rect {
    h.ui.windows
        .rynthai
        .state
        .controls
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
        .unwrap_or_else(|| panic!("no control {name}"))
}

pub(super) fn click(h: &mut Harness, state: &GameState, r: Rect) {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
}

#[test]
fn the_window_opens_by_its_name_with_every_section_of_the_dashboard() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    running(&mut h);
    open(&mut h, &state);
    assert!(h.ui.windows.is_open(WindowId::RynthAi));
    let texts = &h.ui.windows.rynthai.state.texts;
    for t in [
        "R",
        "YNTH",
        "RUNNING",
        "COMBAT",
        "STOP",
        "HP",
        "ST",
        "MN",
        "NO TARGET",
    ] {
        assert!(texts.iter().any(|x| x == t), "{t} is not drawn: {texts:?}");
    }
    for c in [
        "lock",
        "options",
        "minimize",
        "close",
        "activity",
        "run",
        "key Combat",
        "key Buffing",
        "key Navigation",
        "key Looting",
        "key Meta (the macro rules)",
        "key Sort",
        "force rebuff",
        "launcher Monsters",
        "launcher Char",
        "target bar",
        "vitals bars",
        "tab ranges",
        "tab files",
        "tab patrol",
        "tab remote",
        "tab recharge",
        "tab quick",
        "tab report",
    ] {
        control(&h, c);
    }
}

/// The activity line shows the activity the controller gave the turn, as RynthAi's shows its
/// arbiter's choice: Auto-Heal's line about its vitals is no turn, and with no turn it is Idle.
/// The interface in the Horizon scheme with Enable RynthSuite set to `rynthsuite`.
fn with_rynthsuite(rynthsuite: bool) -> Harness {
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let options = HorizonOptions {
        rynthsuite,
        ..HorizonOptions::default()
    };
    Harness {
        ui: HorizonUi::new(Arc::new(Art::new(Arc::new(pieces))), options),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (1920.0, 1080.0),
    }
}

#[test]
fn the_rynthsuite_key_opens_and_shuts_the_dashboard() {
    let state = in_world();
    let mut h = with_rynthsuite(true);
    h.frame(&state);
    let key = pyreal_client_contract::actions::pyreal::TOGGLE_RYNTHSUITE.0;
    h.input.actions.push(key);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::RynthAi), "from its key");
    h.input.actions.push(key);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::RynthAi), "and shut by it");
    assert_eq!(
        pyreal_horizon::ui::hud::window_key_action(WindowId::RynthAi),
        Some(key)
    );
}

#[test]
fn the_rynthsuite_key_does_nothing_while_rynthsuite_is_off() {
    let state = in_world();
    let mut h = with_rynthsuite(false);
    h.frame(&state);
    h.input
        .actions
        .push(pyreal_client_contract::actions::pyreal::TOGGLE_RYNTHSUITE.0);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::RynthAi));
}

#[test]
fn the_key_page_lists_rynthsuite_only_while_it_is_on() {
    use pyreal_client_contract::actions::pyreal as a;
    use pyreal_horizon::ui::game::{KeyBindingsView, KeyRow};
    let row = pyreal_input::presentation::ROWS
        .iter()
        .find(|r| r.action_name == "ToggleRynthSuite")
        .expect("a Key Bindings row");
    assert_eq!(row.label, "RynthSuite");
    assert!(row.shown(), "on the Key Bindings page");
    let view = || KeyBindingsView {
        rows: [
            a::TOGGLE_RYNTHSUITE,
            a::TOGGLE_COMMAND_BUTTONS,
            a::NAVIGATE,
            a::TOGGLE_BUG_REPORT,
        ]
        .into_iter()
        .map(|action| KeyRow {
            map: 0,
            action: action.0,
            group: 0,
            caption: String::new(),
            keys: vec![],
            changed: false,
        })
        .collect(),
        ..KeyBindingsView::default()
    };
    let listed = |rynthsuite| {
        let mut keys = view();
        pyreal_horizon::ui::hud::offer_rynthsuite_keys(&mut keys, rynthsuite);
        keys.rows.iter().map(|r| r.action).collect::<Vec<_>>()
    };
    assert_eq!(
        listed(true),
        [
            a::TOGGLE_RYNTHSUITE.0,
            a::TOGGLE_COMMAND_BUTTONS.0,
            a::NAVIGATE.0,
            a::TOGGLE_BUG_REPORT.0
        ]
    );
    assert_eq!(
        listed(false),
        [a::TOGGLE_BUG_REPORT.0],
        "RynthSuite's windows' keys"
    );
}

#[test]
fn the_activity_line_shows_what_holds_the_turn() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    running(&mut h);
    h.ui.windows.automation.view.features.insert(
        BotFeature::Vitals,
        FeatureView {
            on: true,
            doing: Some("Every vital it watches is above its line.".into()),
            ..FeatureView::default()
        },
    );
    open(&mut h, &state);
    let texts = &h.ui.windows.rynthai.state.texts;
    assert!(!texts.iter().any(|x| x == "HEALING"), "{texts:?}");

    h.ui.windows.automation.view.turn = None;
    h.frame(&state);
    let texts = &h.ui.windows.rynthai.state.texts;
    assert!(texts.iter().any(|x| x == "IDLE"), "{texts:?}");

    h.ui.windows.automation.view.turn = Some((
        "auto-heal".into(),
        Some("Healing with a Healing Kit.".into()),
    ));
    h.frame(&state);
    let texts = &h.ui.windows.rynthai.state.texts;
    assert!(texts.iter().any(|x| x == "HEALING"), "{texts:?}");

    h.ui.windows.automation.view.turn = Some((
        "auto-heal".into(),
        Some("Restoring mana with a mana stone.".into()),
    ));
    h.frame(&state);
    let texts = &h.ui.windows.rynthai.state.texts;
    assert!(texts.iter().any(|x| x == "RESTORING MANA"), "{texts:?}");
}

#[test]
fn a_key_switches_its_feature_and_run_pauses() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    running(&mut h);
    h.ui.windows.automation.view.combat.hunt.has_route = true;
    open(&mut h, &state);
    let _ = h.ui.windows.automation.take_requests();
    let key = control(&h, "key Navigation");
    click(&mut h, &state, key);
    let run = control(&h, "run");
    click(&mut h, &state, run);
    let asked = h.ui.windows.automation.take_requests();
    assert!(asked.contains(&AutomationRequest::Switch {
        feature: BotFeature::CombatRoute,
        on: true
    }));
    assert!(asked.contains(&AutomationRequest::Pause), "{asked:?}");
}

/// With no route chosen the Navigation key is greyed and says why, so it can't turn Hunting a
/// route on to walk nothing; a chosen route that doesn't read says what is wrong with it. Turned
/// on with no route (kept from the last session), it still turns off.
#[test]
fn the_navigation_key_is_greyed_with_no_route_and_still_turns_off() {
    use pyreal_horizon::ui::panels::rynthai::NO_ROUTE_CHOSEN;
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    running(&mut h);
    open(&mut h, &state);
    let _ = h.ui.windows.automation.take_requests();
    let key = control(&h, "key Navigation");
    h.move_to(key.x + key.w / 2.0, key.y + key.h / 2.0);
    h.frame(&state);
    h.frame(&state);
    let tip = h.ui.windows.tip().cloned().expect("the reason");
    assert!(tip.1.iter().any(|l| l == NO_ROUTE_CHOSEN), "{tip:?}");
    click(&mut h, &state, key);
    let asked = h.ui.windows.automation.take_requests();
    assert!(
        !asked.iter().any(|q| matches!(
            q,
            AutomationRequest::Switch {
                feature: BotFeature::CombatRoute,
                ..
            }
        )),
        "{asked:?}"
    );

    // A chosen route that doesn't read gives its own reason.
    let hunt = &mut h.ui.windows.automation.view.combat.hunt;
    hunt.routes = vec!["Broken.nav".into()];
    hunt.route = Some(0);
    hunt.route_line = "Broken.nav: not a route".into();
    h.move_to(0.0, 0.0);
    h.frame(&state);
    h.move_to(key.x + key.w / 2.0, key.y + key.h / 2.0);
    h.frame(&state);
    h.frame(&state);
    let tip = h.ui.windows.tip().cloned().expect("the reason");
    assert!(
        tip.1.iter().any(|l| l == "Broken.nav: not a route"),
        "{tip:?}"
    );

    // On with no route, it turns off.
    h.ui.windows
        .automation
        .view
        .features
        .entry(BotFeature::CombatRoute)
        .or_default()
        .on = true;
    h.frame(&state);
    click(&mut h, &state, key);
    let asked = h.ui.windows.automation.take_requests();
    assert!(
        asked.contains(&AutomationRequest::Switch {
            feature: BotFeature::CombatRoute,
            on: false
        }),
        "{asked:?}"
    );
}

#[test]
fn a_greyed_control_asks_for_nothing() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    let _ = h.ui.windows.automation.take_requests();
    // Force rebuff has nothing behind it while nothing is on.
    let r = control(&h, "force rebuff");
    click(&mut h, &state, r);
    assert!(h.ui.windows.automation.take_requests().is_empty());
}

#[test]
fn run_with_nothing_on_starts_auto_heal_so_the_bot_runs_with_every_key_off() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    let _ = h.ui.windows.automation.take_requests();
    let r = control(&h, "run");
    click(&mut h, &state, r);
    let asked = h.ui.windows.automation.take_requests();
    assert_eq!(
        asked,
        [
            AutomationRequest::Switch {
                feature: BotFeature::Vitals,
                on: true
            },
            AutomationRequest::Resume
        ]
    );
}

/// After automation stopped itself its keys stay lit, one pressed out is left off, and Start
/// asks for the rest alone.
#[test]
fn start_after_automation_stopped_itself_asks_for_what_waits() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    h.ui.windows.automation.view.run = RunState::Stopped;
    h.ui.windows.automation.view.waiting = [BotFeature::Combat, BotFeature::Loot].into();
    open(&mut h, &state);
    let _ = h.ui.windows.automation.take_requests();
    let r = control(&h, "key Combat");
    click(&mut h, &state, r);
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [AutomationRequest::Switch {
            feature: BotFeature::Combat,
            on: false
        }]
    );
    let r = control(&h, "run");
    click(&mut h, &state, r);
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [AutomationRequest::Resume]
    );
}

#[test]
fn the_ranges_ask_the_client() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    h.ui.windows.automation.view.combat.reach = Some(ReachView {
        monster: 20,
        ring: 5,
        blast: 0,
        nav_tenths: 30,
    });
    h.ui.windows
        .automation
        .view
        .knobs
        .insert("combat.approach", "2".to_owned());
    open(&mut h, &state);
    let tab = control(&h, "tab ranges");
    click(&mut h, &state, tab);
    for _ in 0..30 {
        h.frame(&state);
    }
    let _ = h.ui.windows.automation.take_combat_requests();
    // A click well along each slider, past its label.
    let set = |h: &mut Harness, name: &str| {
        let r = control(h, name);
        let at = Rect::new(r.x + r.w * 0.7, r.y, 2.0, r.h);
        click(h, &state, at);
        h.ui.windows.automation.take_combat_requests()
    };
    let asked = set(&mut h, "setting Monster range");
    assert!(
        matches!(asked[..], [CombatRequest::Reach(ReachAsk::Monster(m)), ..] if m > 40),
        "{asked:?}"
    );
    let shown = h.ui.windows.automation.view.combat.reach.expect("shown");
    assert!(shown.monster > 40, "shown at once: {shown:?}");
    let asked = set(&mut h, "setting Nav point reach");
    assert!(
        matches!(asked[..], [CombatRequest::Reach(ReachAsk::Nav(t)), ..] if t > 50),
        "{asked:?}"
    );
    let asked = set(&mut h, "setting Ring range");
    assert!(
        matches!(asked[..], [CombatRequest::Reach(ReachAsk::Ring(m)), ..] if m > 10),
        "{asked:?}"
    );
    let asked = set(&mut h, "setting Blast (0 = off)");
    assert!(
        matches!(asked[..], [CombatRequest::Reach(ReachAsk::Blast(m)), ..] if m > 20),
        "{asked:?}"
    );
    // Approach range is Auto-Combat's own setting, kept by the client.
    let _ = h.ui.windows.automation.take_requests();
    let r = control(&h, "setting Approach range");
    click(&mut h, &state, Rect::new(r.x + r.w * 0.7, r.y, 2.0, r.h));
    let asked = h.ui.windows.automation.take_requests();
    let metres = match &asked[..] {
        [AutomationRequest::Knob("combat.approach", w), ..] => w.parse::<f32>().expect("a number"),
        _ => panic!("{asked:?}"),
    };
    assert!(metres > 20.0, "{metres}");
}

#[test]
fn a_range_is_typed_into_its_box_entered_by_enter_or_a_press_elsewhere() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    h.ui.windows.automation.view.combat.reach = Some(ReachView {
        monster: 20,
        ring: 5,
        blast: 0,
        nav_tenths: 30,
    });
    open(&mut h, &state);
    let tab = control(&h, "tab ranges");
    click(&mut h, &state, tab);
    for _ in 0..30 {
        h.frame(&state);
    }
    let _ = h.ui.windows.automation.take_combat_requests();
    let type_into = |h: &mut Harness, name: &str, text: &str| {
        let r = control(h, name);
        click(h, &state, r);
        h.input.chars = text.chars().collect();
        h.frame(&state);
    };

    // The number shown is selected, so what is typed replaces it.
    type_into(&mut h, "field Monster range", "35");
    assert!(h.ui.windows.automation.take_combat_requests().is_empty());
    h.input.keys.push(vk::ENTER);
    h.frame(&state);
    let asked = h.ui.windows.automation.take_combat_requests();
    assert_eq!(asked, [CombatRequest::Reach(ReachAsk::Monster(35))]);

    // A press on another box enters it, and that box takes the keyboard.
    type_into(&mut h, "field Monster range", "50");
    type_into(&mut h, "field Ring range", "12");
    let asked = h.ui.windows.automation.take_combat_requests();
    assert_eq!(asked, [CombatRequest::Reach(ReachAsk::Monster(50))]);

    // So does a press on a slider drawn before the box.
    let r = control(&h, "setting Monster range");
    click(&mut h, &state, r);
    let asked = h.ui.windows.automation.take_combat_requests();
    assert!(
        asked.contains(&CombatRequest::Reach(ReachAsk::Ring(12))),
        "{asked:?}"
    );

    // Escape leaves the number as it was.
    type_into(&mut h, "field Ring range", "40");
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    h.frame(&state);
    assert!(h.ui.windows.automation.take_combat_requests().is_empty());
}

#[test]
fn a_number_box_with_the_keyboard_keeps_escape_and_the_hud_s_keys() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    h.ui.windows.automation.view.combat.reach = Some(ReachView {
        monster: 20,
        ring: 5,
        blast: 0,
        nav_tenths: 30,
    });
    open(&mut h, &state);
    let tab = control(&h, "tab ranges");
    click(&mut h, &state, tab);
    for _ in 0..30 {
        h.frame(&state);
    }
    let _ = h.ui.windows.automation.take_combat_requests();
    let r = control(&h, "field Monster range");
    click(&mut h, &state, r);
    h.input.chars = "35".chars().collect();
    h.frame(&state);
    h.frame(&state);
    assert!(h.ui.windows.has_text_focus(), "the box has the keyboard");
    assert!(h.ui.hud.other_text_focus, "T and F1 to F9 wait for it");
    // Escape leaves the box as it was, and the window stays open.
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::RynthAi));
    assert!(!h.ui.windows.has_text_focus() && !h.ui.hud.other_text_focus);
    assert!(h.ui.windows.automation.take_combat_requests().is_empty());
    // With nothing typed, Escape closes it.
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::RynthAi));
}

/// Auto-Heal's settings as the shell hands them over: RynthAi's defaults.
pub(super) fn recharge_view() -> RechargeView {
    RechargeView {
        lines: vec![
            ("health_below", 60),
            ("health_emergency_below", 30),
            ("stamina_to_health_below", 30),
            ("stamina_to_health_stamina", 20),
            ("stamina_below", 30),
            ("restam_to", 0),
            ("mana_below", 40),
            ("health_idle_below", 95),
            ("stamina_idle_below", 0),
            ("mana_idle_below", 95),
            ("health_others_below", 50),
            ("stamina_others_below", 10),
            ("mana_others_below", 10),
            ("recovery_retry_ms", 1000),
        ],
        failsafe_recall: false,
        held: [false; 3],
    }
}

/// The window open with its drawer `tab` out.
fn drawer_open(h: &mut Harness, state: &GameState, tab: &str) {
    open(h, state);
    let r = control(h, tab);
    click(h, state, r);
    for _ in 0..30 {
        h.frame(state);
    }
    let _ = h.ui.windows.automation.take_requests();
}

fn line(h: &Harness, key: &str) -> u32 {
    h.ui.windows
        .automation
        .view
        .recharge
        .as_ref()
        .and_then(|r| r.lines.iter().find(|(k, _)| *k == key))
        .map(|(_, v)| *v)
        .expect("a line")
}

#[test]
fn every_line_of_the_recharge_drawer_is_set_with_the_mouse() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    h.ui.windows.automation.view.recharge = Some(recharge_view());
    drawer_open(&mut h, &state, "tab recharge");
    // Where the window first opens, the whole drawer is on the screen.
    for (name, r) in &h.ui.windows.rynthai.state.controls {
        if name.starts_with("setting ") {
            assert!(
                r.x >= 0.0 && r.right() <= h.screen.0 && r.bottom() <= h.screen.1,
                "{name} is off the screen: {r:?}"
            );
        }
    }
    for (label, key) in [
        ("Heal At", "health_below"),
        ("Emergency Heal At", "health_emergency_below"),
        ("Stamina To Health At", "stamina_to_health_below"),
        ("Stamina To Health Min Stamina", "stamina_to_health_stamina"),
        ("Re-stam At", "stamina_below"),
        ("Re-stam To", "restam_to"),
        ("Get Mana At", "mana_below"),
        ("Top HP", "health_idle_below"),
        ("Top Stam", "stamina_idle_below"),
        ("Top Mana", "mana_idle_below"),
        ("Heal Others", "health_others_below"),
        ("Re-stam Others", "stamina_others_below"),
        ("Infuse Others", "mana_others_below"),
    ] {
        // A click three quarters along its slider.
        let r = control(&h, &format!("setting {label}"));
        let at = Rect::new(r.x + r.w * 0.75, r.y, 2.0, r.h);
        click(&mut h, &state, at);
        let asked = h.ui.windows.automation.take_requests();
        assert!(
            matches!(&asked[..], [AutomationRequest::Recharge(RechargeAsk::Line(k, v)), ..]
                if *k == key && (60..=90).contains(v)),
            "{label}: {asked:?}"
        );
        assert!((60..=90).contains(&line(&h, key)), "{label} shown at once");
    }
    // Recovery Retry runs from 1000 to 5000 milliseconds: three quarters along is about 4000.
    let r = control(&h, "setting Recovery Retry");
    click(&mut h, &state, Rect::new(r.x + r.w * 0.75, r.y, 2.0, r.h));
    let asked = h.ui.windows.automation.take_requests();
    assert!(
        matches!(&asked[..], [AutomationRequest::Recharge(RechargeAsk::Line("recovery_retry_ms", v)), ..]
            if (3500..=4500).contains(v)),
        "{asked:?}"
    );
    // A number typed into its box and entered.
    for (label, typed, key, want) in [
        ("Top Stam", "55", "stamina_idle_below", 55),
        ("Heal Others", "45", "health_others_below", 45),
        ("Recovery Retry", "2500", "recovery_retry_ms", 2500),
        // Under a second is a second: Pyreal casts at most once a second.
        ("Recovery Retry", "200", "recovery_retry_ms", 1000),
    ] {
        let r = control(&h, &format!("field {label}"));
        click(&mut h, &state, r);
        h.input.chars = typed.chars().collect();
        h.frame(&state);
        h.input.keys.push(vk::ENTER);
        h.frame(&state);
        assert_eq!(
            h.ui.windows.automation.take_requests(),
            [AutomationRequest::Recharge(RechargeAsk::Line(key, want))],
            "{label} {typed}"
        );
    }
}

#[test]
fn the_replenish_boxes_hold_and_resume_and_nothing_in_the_drawer_is_greyed() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    h.ui.windows.automation.view.recharge = Some(recharge_view());
    drawer_open(&mut h, &state, "tab recharge");
    let tick = |h: &mut Harness, label: &str| {
        let f = control(h, &format!("field {label}"));
        click(h, &state, Rect::new(f.x + 4.0, f.y, 8.0, f.h));
        h.ui.windows.automation.take_requests()
    };
    for (label, ask) in [
        ("Replenish Health", RechargeAsk::Hold("health", true)),
        ("Replenish Stamina", RechargeAsk::Hold("stamina", true)),
        ("Replenish Mana", RechargeAsk::Hold("mana", true)),
        ("HP Failsafe Recall", RechargeAsk::FailsafeRecall(true)),
        // Unticked, a second click lets go.
        ("Replenish Mana", RechargeAsk::Hold("mana", false)),
    ] {
        assert_eq!(
            tick(&mut h, label),
            [AutomationRequest::Recharge(ask)],
            "{label}"
        );
    }
    // The helper lines and Recovery Retry, greyed before, take a typed number too.
    for (label, key, want) in [
        ("Heal Others", "health_others_below", 40),
        ("Re-stam Others", "stamina_others_below", 40),
        ("Infuse Others", "mana_others_below", 40),
        ("Recovery Retry", "recovery_retry_ms", 3000),
    ] {
        let r = control(&h, &format!("field {label}"));
        click(&mut h, &state, r);
        h.input.chars = want.to_string().chars().collect();
        h.frame(&state);
        h.input.keys.push(vk::ENTER);
        h.frame(&state);
        assert_eq!(
            h.ui.windows.automation.take_requests(),
            [AutomationRequest::Recharge(RechargeAsk::Line(key, want))],
            "{label} is not greyed"
        );
    }
}

#[test]
fn replenish_vitals_in_the_menu_switches_all_three() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    let mut view = recharge_view();
    view.held = [true, false, false];
    h.ui.windows.automation.view.recharge = Some(view);
    open(&mut h, &state);
    let _ = h.ui.windows.automation.take_requests();
    // Only some on: the menu's row turns them all on; all on: it holds them all.
    for held in [false, true] {
        let r = control(&h, "options");
        click(&mut h, &state, r);
        let item = control(&h, "menu Replenish Vitals");
        click(&mut h, &state, item);
        assert_eq!(
            h.ui.windows.automation.take_requests(),
            [AutomationRequest::Recharge(RechargeAsk::Hold("all", held))]
        );
    }
}

#[test]
fn low_power_background_mode_is_switched_from_the_menu() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    for on in [true, false] {
        let r = control(&h, "options");
        click(&mut h, &state, r);
        let item = control(&h, "menu Low-Power Background Mode");
        click(&mut h, &state, item);
        assert_eq!(h.ui.windows.automation.low_power_switch, on);
    }
}

#[test]
fn force_rebuff_asks_while_buffing_is_on_and_a_right_click_cancels() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    running(&mut h);
    drawer_open(&mut h, &state, "tab remote");
    for c in ["force rebuff", "remote Rebuff", "remote Full CFB"] {
        let r = control(&h, c);
        click(&mut h, &state, r);
        assert_eq!(
            h.ui.windows.automation.take_requests(),
            [AutomationRequest::Rebuff(true)],
            "{c}"
        );
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        h.frame(&state);
        h.input.pressed[1] = true;
        h.frame(&state);
        assert_eq!(
            h.ui.windows.automation.take_requests(),
            [AutomationRequest::Rebuff(false)],
            "{c}, right-clicked"
        );
    }
}

#[test]
fn the_buffs_row_chooses_a_buff_profile_and_profile_and_layout_are_greyed() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    h.ui.windows.automation.view.buffs = Some(BuffsView {
        profiles: vec!["Mine".to_owned(), "Standard".to_owned()],
        chosen: "Standard".to_owned(),
    });
    drawer_open(&mut h, &state, "tab files");
    for c in ["file PROFILE", "file LAYOUT"] {
        let r = control(&h, c);
        click(&mut h, &state, r);
        assert!(h.ui.windows.rynthai.state.popup.is_none(), "{c} is greyed");
    }
    let r = control(&h, "file BUFFS");
    click(&mut h, &state, r);
    h.frame(&state);
    let pick = control(&h, "pick Mine");
    click(&mut h, &state, pick);
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [AutomationRequest::BuffProfile("Mine".to_owned())]
    );
    let chosen = h.ui.windows.automation.view.buffs.as_ref().expect("buffs");
    assert_eq!(chosen.chosen, "Mine", "shown at once");
}

/// Two named profiles, Main in use, and two layouts, none in use.
fn with_profiles(h: &mut Harness) {
    let v = &mut h.ui.windows.automation.view;
    v.profiles = Some(NamedRow {
        items: vec!["Main".to_owned(), "Tank".to_owned()],
        chosen: Some("Main".to_owned()),
    });
    v.layouts = Some(NamedRow {
        items: vec!["Wide".to_owned(), "Tall".to_owned()],
        chosen: None,
    });
}

/// A row's file menu opened and its row `item` pressed.
fn file_menu(h: &mut Harness, state: &GameState, row: &str, item: &str) {
    let r = control(h, &format!("file menu {row}"));
    click(h, state, r);
    h.frame(state);
    let r = control(h, &format!("menu {item}"));
    click(h, state, r);
    h.frame(state);
}

fn named(k: NamedKind, a: NamedAct) -> AutomationRequest {
    AutomationRequest::Named(k, a)
}

#[test]
fn the_profile_row_lists_the_named_profiles_and_loads_the_one_picked() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    with_profiles(&mut h);
    drawer_open(&mut h, &state, "tab files");
    let r = control(&h, "file PROFILE");
    click(&mut h, &state, r);
    h.frame(&state);
    let pick = control(&h, "pick Tank");
    click(&mut h, &state, pick);
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [named(NamedKind::Profile, NamedAct::Choose("Tank".into()))]
    );
}

#[test]
fn save_as_takes_a_typed_name_and_asks_before_replacing_another_profile() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    with_profiles(&mut h);
    drawer_open(&mut h, &state, "tab files");
    file_menu(&mut h, &state, "PROFILE", "Save As");
    control(&h, "file name");
    h.input.chars = "Solo".chars().collect();
    h.frame(&state);
    let ok = control(&h, "file yes");
    click(&mut h, &state, ok);
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [named(
            NamedKind::Profile,
            NamedAct::SaveAs {
                name: "Solo".into(),
                replace: false
            }
        )]
    );
    assert!(h.ui.windows.rynthai.state.popup.is_none());
    // Another profile's name: a yes or no first, and only yes replaces it.
    file_menu(&mut h, &state, "PROFILE", "Save As");
    h.input.chars = "Tank".chars().collect();
    h.frame(&state);
    let ok = control(&h, "file yes");
    click(&mut h, &state, ok);
    assert!(h.ui.windows.automation.take_requests().is_empty());
    assert!(matches!(
        h.ui.windows.rynthai.state.popup,
        Some((pyreal_rynthai_panel::Popup::Confirm(..), _))
    ));
    h.frame(&state);
    let yes = control(&h, "file yes");
    click(&mut h, &state, yes);
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [named(
            NamedKind::Profile,
            NamedAct::SaveAs {
                name: "Tank".into(),
                replace: true
            }
        )]
    );
}

#[test]
fn new_and_rename_refuse_a_name_in_use_and_take_another() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    with_profiles(&mut h);
    drawer_open(&mut h, &state, "tab files");
    // Rename starts from the name it has.
    file_menu(&mut h, &state, "PROFILE", "Rename");
    assert_eq!(h.ui.windows.rynthai.state.file_name, "Main");
    h.ui.windows.rynthai.state.file_name.clear();
    h.input.chars = "Tank".chars().collect();
    h.frame(&state);
    let ok = control(&h, "file yes");
    click(&mut h, &state, ok);
    assert!(
        h.ui.windows.automation.take_requests().is_empty(),
        "Tank is another's name"
    );
    let no = control(&h, "file no");
    click(&mut h, &state, no);
    assert!(h.ui.windows.rynthai.state.popup.is_none());
    file_menu(&mut h, &state, "PROFILE", "New");
    h.input.chars = "Solo".chars().collect();
    h.frame(&state);
    let ok = control(&h, "file yes");
    click(&mut h, &state, ok);
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [named(NamedKind::Profile, NamedAct::New("Solo".into()))]
    );
}

#[test]
fn move_to_deleted_and_a_profiles_reload_ask_first() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    with_profiles(&mut h);
    drawer_open(&mut h, &state, "tab files");
    file_menu(&mut h, &state, "PROFILE", "Move to Deleted");
    let no = control(&h, "file no");
    click(&mut h, &state, no);
    assert!(h.ui.windows.automation.take_requests().is_empty());
    file_menu(&mut h, &state, "PROFILE", "Move to Deleted");
    let yes = control(&h, "file yes");
    click(&mut h, &state, yes);
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [named(NamedKind::Profile, NamedAct::Delete)]
    );
    file_menu(&mut h, &state, "PROFILE", "Reload");
    assert!(h.ui.windows.automation.take_requests().is_empty());
    let yes = control(&h, "file yes");
    click(&mut h, &state, yes);
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [named(NamedKind::Profile, NamedAct::Reload)]
    );
}

/// Import asks the host's picker for a file, hands the engine what was read, and keeps the marks
/// the import set as this computer's settings; with no picker it is greyed.
#[test]
fn import_picks_another_tools_profile_for_the_engine() {
    use pyreal_horizon::ui::panels::file_exchange::{FileRequest, Subject};
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    with_profiles(&mut h);
    drawer_open(&mut h, &state, "tab files");
    file_menu(&mut h, &state, "PROFILE", "Import");
    assert!(h.ui.windows.exchange.requests.is_empty(), "no picker here");
    h.ui.windows.exchange.can_browse = true;
    h.ui.windows.rynthai.state.popup = None;
    h.frame(&state);
    file_menu(&mut h, &state, "PROFILE", "Import");
    assert_eq!(
        std::mem::take(&mut h.ui.windows.exchange.requests),
        [FileRequest::Import(Subject::Profile, &["json", "usd"])]
    );
    assert!(h.ui.windows.automation.take_requests().is_empty());
    for text in [
        Ok("{}".to_owned()),
        Err("That file is too large.".to_owned()),
    ] {
        h.ui.windows.exchange.file = "Mira.json".into();
        h.ui.windows.exchange.reply = Some((Subject::Profile, text.clone()));
        h.frame(&state);
        assert_eq!(
            h.ui.windows.automation.take_requests(),
            [named(
                NamedKind::Profile,
                NamedAct::Import {
                    file: "Mira.json".into(),
                    text
                }
            )]
        );
    }
    h.ui.windows.rynthai.imported_marks = vec![
        ("NavRingThickness", 3.0),
        ("NavLabelMode", 2.0),
        ("NavGuideLine", 1.0),
    ];
    let out = h.frame(&state);
    use pyreal_horizon::nav_marks::{GUIDE_KEY, LABELS_KEY, RING_KEY};
    assert_eq!(
        out.settings,
        [(RING_KEY, "3"), (LABELS_KEY, "2"), (GUIDE_KEY, "true")]
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
    );
    assert!(h.frame(&state).settings.is_empty(), "set once");
}

/// Not a claim: an instrument. With `PYREAL_UI_SHOTS` set, draws the Profile row's file menu open
/// into `<PYREAL_UI_SHOTS>/rynthai-profile-menu.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_profile_file_menu_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = in_world();
    let (mut h, art) = harness_and_art(ColourScheme::Horizon);
    running(&mut h);
    with_profiles(&mut h);
    h.ui.windows.exchange.can_browse = true;
    drawer_open(&mut h, &state, "tab files");
    let r = control(&h, "file menu PROFILE");
    click(&mut h, &state, r);
    h.frame(&state);
    let r = control(&h, "menu Import");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    for _ in 0..90 {
        h.frame(&state);
    }
    crate::ui_shots::write(&dir.join("rynthai-profile-menu.png"), &h, &art);
}

#[test]
fn a_layout_with_none_in_use_saves_as_and_greys_what_needs_one() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    with_profiles(&mut h);
    drawer_open(&mut h, &state, "tab files");
    for greyed in ["Save", "Rename", "Move to Deleted", "Reload"] {
        file_menu(&mut h, &state, "LAYOUT", greyed);
        assert!(
            h.ui.windows.automation.take_requests().is_empty(),
            "{greyed} has no layout to work on"
        );
        h.ui.windows.rynthai.state.popup = None;
        h.frame(&state);
    }
    file_menu(&mut h, &state, "LAYOUT", "Open folder");
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [named(NamedKind::Layout, NamedAct::OpenFolder)]
    );
}

#[test]
fn the_nav_menu_greys_save_and_new_and_opens_its_folder() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    with_routes(&mut h);
    h.ui.windows.automation.view.combat.hunt.route = Some(1);
    drawer_open(&mut h, &state, "tab files");
    for greyed in ["Save", "New"] {
        file_menu(&mut h, &state, "NAV", greyed);
        assert!(h.ui.windows.automation.take_requests().is_empty());
        h.ui.windows.rynthai.state.popup = None;
        h.frame(&state);
    }
    file_menu(&mut h, &state, "NAV", "Open folder");
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [named(NamedKind::Nav, NamedAct::OpenFolder)]
    );
    // Rename starts from the route's name.
    file_menu(&mut h, &state, "NAV", "Rename");
    assert_eq!(h.ui.windows.rynthai.state.file_name, "alpha run");
}

#[test]
fn the_buffs_menu_greys_its_file_verbs_and_reloads() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    h.ui.windows.automation.view.buffs = Some(BuffsView {
        profiles: vec!["Mine".to_owned()],
        chosen: "Mine".to_owned(),
    });
    drawer_open(&mut h, &state, "tab files");
    for greyed in ["Save", "Save As", "New", "Rename", "Move to Deleted"] {
        file_menu(&mut h, &state, "BUFFS", greyed);
        assert!(h.ui.windows.automation.take_requests().is_empty());
        assert!(
            !matches!(
                h.ui.windows.rynthai.state.popup,
                Some((
                    pyreal_rynthai_panel::Popup::Name(..)
                        | pyreal_rynthai_panel::Popup::Confirm(..),
                    _
                ))
            ),
            "{greyed} opens nothing"
        );
        h.ui.windows.rynthai.state.popup = None;
        h.frame(&state);
    }
    file_menu(&mut h, &state, "BUFFS", "Reload");
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [named(NamedKind::Buffs, NamedAct::Reload)]
    );
}

#[test]
fn a_recharge_line_is_pinned_from_the_scrolled_pin_list() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    h.ui.windows.automation.view.recharge = Some(recharge_view());
    drawer_open(&mut h, &state, "tab quick");
    let plus = control(&h, "pin list");
    click(&mut h, &state, plus);
    h.frame(&state);
    let first = control(&h, "pin Monster range");
    // The wheel brings the last of the list into view.
    h.move_to(first.x + 20.0, first.y + 4.0);
    for _ in 0..40 {
        h.input.wheel = -1.0;
        h.frame(&state);
    }
    let last = control(&h, "pin HP Failsafe Recall");
    click(&mut h, &state, last);
    assert_eq!(
        h.ui.windows.rynthai.state.prefs.pinned,
        [pyreal_rynthai_panel::Setting::FailsafeRecall]
    );
}

#[test]
fn a_launcher_opens_the_rynthai_settings_window() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    assert!(!h.ui.windows.is_open(WindowId::Options));
    let r = control(&h, "launcher Settings");
    click(&mut h, &state, r);
    assert!(h.ui.windows.is_open(WindowId::RynthSettings));
    assert!(!h.ui.windows.is_open(WindowId::Options));
}

#[test]
fn the_lua_launcher_opens_the_lua_window() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    let r = control(&h, "launcher Lua");
    click(&mut h, &state, r);
    assert!(h.ui.windows.is_open(WindowId::Lua));
}

#[test]
fn the_scripts_windows_have_a_tab_only_while_a_script_has_one() {
    use pyreal_horizon::ui::panels::lua_window::{LuaRequest, ScriptWindow};
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    let has = |h: &Harness, name: &str| {
        let of = &h.ui.windows.rynthai.state.controls;
        of.iter().any(|(n, _)| n == name)
    };
    assert!(!has(&h, "tab scripts"));
    let window = |id: i64, name: &str| ScriptWindow {
        script: "xp-tracker".into(),
        id,
        name: name.into(),
        shown: id == 1,
        error: None,
    };
    h.ui.windows.lua.windows = vec![window(1, "XP Tracker"), window(2, "Second")];
    h.frame(&state);
    let r = control(&h, "tab scripts");
    click(&mut h, &state, r);
    for _ in 0..30 {
        h.frame(&state);
    }
    let r = control(&h, "script window xp-tracker 2");
    click(&mut h, &state, r);
    let script = "xp-tracker".to_owned();
    let asked = LuaRequest::ShowWindow {
        script,
        id: 2,
        on: true,
    };
    assert_eq!(h.ui.windows.lua.take_requests(), [asked]);
    // Its last window gone, the tab and its drawer go too.
    h.ui.windows.lua.windows.clear();
    for _ in 0..30 {
        h.frame(&state);
    }
    assert!(!has(&h, "tab scripts") && !has(&h, "script window xp-tracker 2"));
}

#[test]
fn a_right_click_on_the_settings_launcher_opens_the_rynthai_settings_window() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    let r = control(&h, "launcher Settings");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(&state);
    h.input.pressed[1] = true;
    h.frame(&state);
    h.input.pressed[1] = false;
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::RynthSettings));
    assert!(!h.ui.windows.is_open(WindowId::Options));
}

#[test]
fn a_right_click_on_the_buffing_key_opens_settings_on_its_buffing_tab() {
    use pyreal_horizon::ui::panels::rynth_settings;
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    h.ui.windows.rynth_settings.show_tab("Combat");
    let r = control(&h, "key Buffing");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(&state);
    h.input.pressed[1] = true;
    h.frame(&state);
    h.input.pressed[1] = false;
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::RynthSettings));
    assert_eq!(
        rynth_settings::tabs()[h.ui.windows.rynth_settings.tab].name,
        "Buffing"
    );
}

/// The Sort key is RynthSort's, as in RynthAi: Loot Sorting's setting and window are left alone.
#[test]
fn the_sort_key_switches_rynthsorts_auto_sort_and_a_right_click_opens_its_window() {
    use pyreal_automation::rynth_sort::screen::ScreenAsk;
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    h.ui.windows.sort_loot = true;
    let r = control(&h, "key Sort");
    for on in [false, true] {
        h.ui.windows.automation.view.auto_sort = on;
        h.ui.windows.automation.view.sort_moving = on;
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        h.frame(&state);
        h.frame(&state);
        let (head, lines) = h.ui.windows.tip().cloned().expect("a tip");
        let word = if on {
            "on. Click to turn it off."
        } else {
            "off. Click to turn it on."
        };
        assert_eq!(head, format!("Auto-sort (RynthSort) {word}"));
        assert_eq!(lines.iter().any(|l| l == "Moving items now."), on);
        assert!(lines
            .iter()
            .any(|l| l == "Right-click: RynthSort's window."));
        let _ = h.ui.windows.automation.take_requests();
        let settings = click_settings(&mut h, &state, r);
        let asked = h.ui.windows.automation.take_requests();
        assert!(
            asked.contains(&AutomationRequest::Sort(ScreenAsk::Auto(!on))),
            "{asked:?}"
        );
        assert!(
            !settings.iter().any(|(k, _)| k == "sort-loot"),
            "{settings:?}"
        );
    }
    h.input.pressed[1] = true;
    h.frame(&state);
    h.input.pressed[1] = false;
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::RynthSort));
    assert!(!h.ui.windows.is_open(WindowId::LootSorting));
}

#[test]
fn the_sort_key_is_greyed_where_the_server_turns_auto_sort_off() {
    let mut state = in_world();
    let mut policy = pyreal_plugin_api::policy::WorldPolicy::default();
    policy.features.insert(
        "auto_sort".into(),
        pyreal_plugin_api::policy::FeatureRule::Deny,
    );
    state.world_policy = std::sync::Arc::new(policy);
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    let r = control(&h, "key Sort");
    let _ = h.ui.windows.automation.take_requests();
    click(&mut h, &state, r);
    let asked = h.ui.windows.automation.take_requests();
    assert!(
        !asked
            .iter()
            .any(|q| matches!(q, AutomationRequest::Sort(_))),
        "{asked:?}"
    );
}

#[test]
fn a_right_click_on_the_meta_key_opens_the_meta_window_with_its_rules() {
    use pyreal_horizon::ui::panels::automation::{MetaEditView, MetaRuleDto, MetasView};
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    let rule = |state: &str, condition: i32, action: i32, data: &str| MetaRuleDto {
        state: state.into(),
        condition,
        action,
        action_data: data.into(),
        ..MetaRuleDto::default()
    };
    h.ui.windows.automation.view.metas = Some(MetasView {
        files: vec![("4Hives.met".into(), "4Hives".into(), 2)],
        chosen: Some("4Hives.met".into()),
        on: true,
        seconds: Some(42),
        edit: Some(MetaEditView {
            current_state: "Hunt".into(),
            current_path: r"C:\Metas\4Hives.met".into(),
            rules: vec![
                rule("Hunt", 5, 2, "Sell"),
                rule("Sell", 1, 1, "/say selling"),
            ],
            files: vec![
                (String::new(), "-- None --".into()),
                ("4Hives.met".into(), "[met] 4Hives".into()),
            ],
            states: vec!["Default".into(), "Hunt".into(), "Sell".into()],
            seconds_in_state: 42,
            ..MetaEditView::default()
        }),
        ..MetasView::default()
    });
    open(&mut h, &state);
    let r = control(&h, "key Meta (the macro rules)");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(&state);
    h.input.pressed[1] = true;
    h.frame(&state);
    h.input.pressed[1] = false;
    h.frame(&state);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Meta));
    let names: Vec<&str> =
        h.ui.windows
            .meta_controls
            .iter()
            .map(|(n, _)| n.as_str())
            .collect();
    for want in [
        "file",
        "refresh",
        "reload",
        "save as",
        "mode visual",
        "meta on",
        "state Hunt",
        "state Sell",
        "rule 0",
        "rule 1",
        "current state",
        "new rule",
    ] {
        assert!(names.contains(&want), "{want} in {names:?}");
    }
}

#[test]
fn the_options_menu_opens_and_shuts_the_command_buttons_window() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    for opened in [true, false] {
        let r = control(&h, "options");
        click(&mut h, &state, r);
        let item = control(&h, "menu Command Buttons");
        click(&mut h, &state, item);
        assert_eq!(h.ui.windows.is_open(WindowId::CommandButtons), opened);
        assert!(!h.ui.windows.is_open(WindowId::Options));
    }
}

/// A click at the middle of `r`, and the settings its frames asked to change.
fn click_settings(h: &mut Harness, state: &GameState, r: Rect) -> Vec<(String, String)> {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let mut asked = h.frame(state).settings;
    h.press();
    asked.extend(h.frame(state).settings);
    h.release();
    asked.extend(h.frame(state).settings);
    asked
}

/// The options menu open, and its row `label` chosen.
fn options_row(h: &mut Harness, state: &GameState, label: &str) {
    let r = control(h, "options");
    click(h, state, r);
    let item = control(h, &format!("menu {label}"));
    click(h, state, item);
}

/// The Char launcher's menu open by its right-click.
fn char_menu(h: &mut Harness, state: &GameState) {
    let r = control(h, "launcher Char");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.input.pressed[1] = true;
    h.frame(state);
    h.frame(state);
}

#[test]
fn active_gear_in_the_options_menu_opens_its_window() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    assert!(!h.ui.windows.is_open(WindowId::ActiveGear));
    options_row(&mut h, &state, "Active Gear");
    assert!(h.ui.windows.is_open(WindowId::ActiveGear));
}

#[test]
fn global_inventory_in_the_char_menu_opens_its_window() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    assert!(!h.ui.windows.is_open(WindowId::GlobalInventory));
    char_menu(&mut h, &state);
    let item = control(&h, "menu Global Inventory");
    click(&mut h, &state, item);
    assert!(h.ui.windows.is_open(WindowId::GlobalInventory));
}

#[test]
fn the_mini_remotes_translate_key_opens_chat_translate_and_says_where_lines_go() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    drawer_open(&mut h, &state, "tab remote");
    let key = control(&h, "remote Translate");
    h.move_to(key.x + key.w / 2.0, key.y + key.h / 2.0);
    for _ in 0..40 {
        h.frame(&state);
    }
    let tip =
        h.ui.windows
            .tip()
            .map(|(_, lines)| lines.join(" "))
            .unwrap_or_default();
    assert!(
        tip.contains("Messages are sent to Google Cloud Translation for translation."),
        "{tip}"
    );
    click(&mut h, &state, key);
    assert!(h.ui.windows.is_open(WindowId::Translate));
}

#[test]
fn trade_shop_in_the_options_menu_opens_its_window() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    assert!(!h.ui.windows.is_open(WindowId::TradeShop));
    options_row(&mut h, &state, "Trade Shop");
    assert!(h.ui.windows.is_open(WindowId::TradeShop));
}

#[test]
fn day_night_timer_in_the_options_menu_shows_and_hides_it() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    assert!(!h.ui.windows.day_night_shown(), "off at first");
    options_row(&mut h, &state, "Day/Night Timer");
    assert!(h.ui.windows.day_night_shown());
    options_row(&mut h, &state, "Day/Night Timer");
    assert!(!h.ui.windows.day_night_shown());
}

#[test]
fn rynthcore_bar_in_the_options_menu_shows_and_hides_it() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    assert!(h.ui.windows.rynth_bar_shown(), "met with the dashboard");
    options_row(&mut h, &state, "RynthCore Bar");
    assert!(!h.ui.windows.rynth_bar_shown());
    options_row(&mut h, &state, "RynthCore Bar");
    assert!(h.ui.windows.rynth_bar_shown());
}

#[test]
fn timed_commands_in_the_options_menu_opens_its_window() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    assert!(!h.ui.windows.is_open(WindowId::TimedCommands));
    options_row(&mut h, &state, "Timed Commands");
    assert!(h.ui.windows.is_open(WindowId::TimedCommands));
}

#[test]
fn find_a_feature_in_the_options_menu_opens_its_window() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    assert!(!h.ui.windows.is_open(WindowId::FindFeature));
    options_row(&mut h, &state, "Find a Feature");
    assert!(h.ui.windows.is_open(WindowId::FindFeature));
}

#[test]
fn crafting_in_the_char_menu_opens_its_window() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    assert!(!h.ui.windows.is_open(WindowId::Crafting));
    char_menu(&mut h, &state);
    let item = control(&h, "menu Crafting");
    click(&mut h, &state, item);
    assert!(h.ui.windows.is_open(WindowId::Crafting));
}

#[test]
fn clear_busy_in_the_options_menu_asks_the_client_to_clear_its_busy_state() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    let r = control(&h, "options");
    click(&mut h, &state, r);
    let item = control(&h, "menu Clear Busy");
    h.move_to(item.x + item.w / 2.0, item.y + item.h / 2.0);
    h.frame(&state);
    h.press();
    let mut asked = h.frame(&state).requests;
    h.release();
    asked.extend(h.frame(&state).requests);
    let clears = asked
        .iter()
        .filter(|r| matches!(r, pyreal_client_contract::UiRequest::ClearBusy))
        .count();
    assert_eq!(clears, 1, "{asked:?}");
}

#[test]
fn dirty_fighting_heights_opens_its_window() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    assert!(!h.ui.windows.is_open(WindowId::DirtyFighting));
    options_row(&mut h, &state, "Dirty Fighting Heights");
    assert!(h.ui.windows.is_open(WindowId::DirtyFighting));
    // The row says whether the rotation is on, and opening the window changes nothing.
    assert!(h.ui.windows.automation.take_requests().is_empty());
}

#[test]
fn fight_selected_monster_first_and_debuff_monsters_first_show_and_set_their_settings() {
    use pyreal_rynthai_panel::Setting;
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    let _ = h.ui.windows.automation.take_requests();
    // With no value from the engine both are greyed and ask nothing.
    options_row(&mut h, &state, "Fight Selected Monster First");
    assert!(h.ui.windows.automation.take_requests().is_empty());
    // A greyed row leaves the menu open.
    h.ui.windows.rynthai.state.popup = None;
    h.frame(&state);
    let knobs = &mut h.ui.windows.automation.view.knobs;
    knobs.insert("combat.selected_first", "no".to_owned());
    knobs.insert("combat.debuff_all", "yes".to_owned());
    for (label, key, then) in [
        (
            "Fight Selected Monster First",
            "combat.selected_first",
            "yes",
        ),
        (
            "Fight Selected Monster First",
            "combat.selected_first",
            "no",
        ),
        ("Debuff Monsters First", "combat.debuff_all", "no"),
        ("Debuff Monsters First", "combat.debuff_all", "yes"),
    ] {
        options_row(&mut h, &state, label);
        assert_eq!(
            h.ui.windows.automation.take_requests(),
            [AutomationRequest::Knob(key, then.to_owned())],
            "{label}"
        );
        assert_eq!(h.ui.windows.automation.view.knobs[key], then, "{label}");
    }
    // The menu is shown the state in force.
    let view = &h.ui.windows.rynthai.view;
    assert_eq!(view.setting(Setting::FightSelected), Some(0.0));
    assert_eq!(view.setting(Setting::DebuffAll), Some(1.0));
}

#[test]
fn the_patrol_drawers_floor_and_wall_rows_set_what_the_settings_window_sets() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    let knobs = &mut h.ui.windows.automation.view.knobs;
    knobs.insert("hunt.avoid_floors", "yes".to_owned());
    knobs.insert("hunt.wall_metres", "1".to_owned());
    drawer_open(&mut h, &state, "tab patrol");
    let r = control(&h, "check Avoid lava/acid floors");
    click(&mut h, &state, r);
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [AutomationRequest::Knob(
            "hunt.avoid_floors",
            "no".to_owned()
        )]
    );
    let r = control(&h, "setting Distance from walls");
    click(&mut h, &state, Rect::new(r.x + r.w * 0.9, r.y, 2.0, r.h));
    let asked = h.ui.windows.automation.take_requests();
    let metres = match &asked[..] {
        [AutomationRequest::Knob("hunt.wall_metres", w), ..] => w.parse::<f32>().expect("a number"),
        _ => panic!("{asked:?}"),
    };
    // Up to 4 m since the floor map (2026-12-14); it was 2 m.
    assert!(metres > 1.0 && metres <= 4.0, "{metres}");
    assert_eq!(
        h.ui.windows.automation.view.knobs["hunt.wall_metres"],
        asked
            .iter()
            .rev()
            .find_map(|a| match a {
                AutomationRequest::Knob(_, w) => Some(w.clone()),
                _ => None,
            })
            .expect("asked")
    );
}

#[test]
fn rates_turns_the_experience_tracker_on_and_off() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    drawer_open(&mut h, &state, "tab remote");
    let r = control(&h, "rates");
    assert_eq!(
        click_settings(&mut h, &state, r),
        [("experience-tracker".to_owned(), "true".to_owned())]
    );
    h.ui.options.experience_tracker = true;
    h.frame(&state);
    assert_eq!(
        click_settings(&mut h, &state, r),
        [("experience-tracker".to_owned(), "false".to_owned())]
    );
}

#[test]
fn quest_timers_in_the_char_menu_opens_rynth_oracles_window() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    char_menu(&mut h, &state);
    let r = control(&h, "menu Quest Timers");
    click(&mut h, &state, r);
    assert!(h.ui.windows.is_open(WindowId::QuestTimers));
    assert!(!h.ui.windows.is_open(WindowId::Journal));
}

#[test]
fn char_shows_rynth_oracle_on_the_character_and_never_shuts_it() {
    use pyreal_rynth_oracle::command::Tab;
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    let dash = h.ui.windows.rects(1.0);
    let right = dash.iter().map(|(_, r)| r.right()).fold(0.0, f32::max);
    let mut s = h.ui.windows.state(WindowId::RynthOracle);
    s.pos = Some((right + 20.0, 20.0));
    h.ui.windows.set_state(WindowId::RynthOracle, s);
    for _ in 0..2 {
        let r = control(&h, "launcher Char");
        click(&mut h, &state, r);
        assert!(h.ui.windows.is_open(WindowId::RynthOracle));
        assert_eq!(h.ui.windows.rynth_oracle.state.tab(), Tab::Character);
    }
    assert!(!h.ui.windows.is_open(WindowId::Character));
    char_menu(&mut h, &state);
    let r = control(&h, "menu Fellowship");
    click(&mut h, &state, r);
    assert_eq!(h.ui.windows.rynth_oracle.state.tab(), Tab::Fellowship);
}

#[test]
fn item_count_turns_on_item_counts_and_opens_the_inventory() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    char_menu(&mut h, &state);
    let r = control(&h, "menu Item Count");
    assert_eq!(
        click_settings(&mut h, &state, r),
        [("item-counts".to_owned(), "true".to_owned())]
    );
    assert!(h.ui.windows.is_open(WindowId::Inventory));
}

#[test]
fn a_drawer_slides_out_and_widens_the_window_keeping_the_dashboard_still() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    let width = |h: &Harness| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::RynthAi)
            .map(|(_, r)| r)
            .expect("open")
    };
    let before = width(&h);
    let run_before = control(&h, "run");
    let tab = control(&h, "tab ranges");
    click(&mut h, &state, tab);
    for _ in 0..30 {
        h.frame(&state);
    }
    let after = width(&h);
    assert!(after.w > before.w + 200.0, "{before:?} then {after:?}");
    let run_after = control(&h, "run");
    assert!(
        (run_after.x - run_before.x).abs() < 2.0,
        "the dashboard moved: {run_before:?} then {run_after:?}"
    );
    control(&h, "setting Monster range");
}

#[test]
fn the_options_menu_opens_and_its_switches_change_what_shows() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    let r = control(&h, "options");
    click(&mut h, &state, r);
    let item = control(&h, "menu Show FPS and Timers");
    click(&mut h, &state, item);
    assert!(!h.ui.windows.rynthai.state.prefs.show_footer);
    control(&h, "menu Find a Feature");
}

/// The menu items and keys with nothing behind them in Pyreal.
const UNPORTED_OPTIONS: [&str; 0] = [];
const UNPORTED_CHAR: [&str; 0] = [];

#[test]
fn the_dashboard_leaves_out_what_isnt_ported_without_rynth_unported() {
    let state = in_world();
    for shown in [true, false] {
        let mut h = harness(ColourScheme::Horizon);
        h.ui.windows.rynth_unported = Unported(shown);
        running(&mut h);
        open(&mut h, &state);
        let has = |h: &Harness, name: &str| {
            h.ui.windows
                .rynthai
                .state
                .controls
                .iter()
                .any(|(n, _)| n == name)
        };
        let r = control(&h, "options");
        click(&mut h, &state, r);
        for item in UNPORTED_OPTIONS {
            assert_eq!(has(&h, &format!("menu {item}")), shown, "{item} {shown}");
        }
        // What works stays either way.
        assert!(has(&h, "menu Show FPS and Timers"));
        assert!(has(&h, "menu Command Buttons"));
        h.ui.windows.rynthai.state.popup = Some((Popup::Char, (900.0, 300.0)));
        h.frame(&state);
        h.frame(&state);
        for item in UNPORTED_CHAR {
            assert_eq!(has(&h, &format!("menu {item}")), shown, "{item} {shown}");
        }
        assert!(has(&h, "menu Character") && has(&h, "menu Inventory") && has(&h, "menu Pets"));
        assert!(has(&h, "menu Global Inventory"));
        h.ui.windows.rynthai.state.popup = None;
        h.frame(&state);
        drawer_open(&mut h, &state, "tab remote");
        // Translate is ported: its key shares the row with the two Rebuff keys either way.
        let rebuff = control(&h, "remote Rebuff");
        let translate = control(&h, "remote Translate");
        assert!((translate.w - rebuff.w).abs() < 1.0);
    }
}

/// The dashboard's menus that have a right-hand column (ON, OFF, OPEN, a command), and the plain
/// ones beside them.
fn menus_with_columns() -> Vec<Popup> {
    use pyreal_rynthai_panel::{Drawer, FileKind};
    let mut menus = vec![Popup::Options, Popup::Char, Popup::Side(Drawer::Remote)];
    menus.extend(
        [
            FileKind::Profile,
            FileKind::Nav,
            FileKind::Loot,
            FileKind::Meta,
            FileKind::Buffs,
            FileKind::Layout,
        ]
        .map(Popup::Files),
    );
    menus
}

/// The dashboard with every menu's switches set, so each shows its right-hand column.
fn menus_set(h: &mut Harness) {
    running(h);
    with_profiles(h);
    h.ui.windows.automation.view.recharge = Some(recharge_view());
    for (key, word) in [
        ("combat.selected_first", "yes"),
        ("combat.debuff_all", "no"),
    ] {
        h.ui.windows
            .automation
            .view
            .knobs
            .insert(key, word.to_owned());
    }
}

/// `popup` open at `size` percent, hung from near the screen's top right.
fn menu_open(h: &mut Harness, state: &GameState, popup: Popup, size: u32) {
    let rs = &mut h.ui.windows.rynthai.state;
    rs.prefs.size = size;
    rs.popup = Some((popup, (h.screen.0 - 40.0, 40.0)));
    h.move_to(1.0, h.screen.1 - 1.0);
    h.frame(state);
    h.frame(state);
}

#[test]
fn no_menu_label_runs_into_its_right_hand_column_at_any_size_or_interface_scale() {
    let state = in_world();
    // Every interface scale on a screen that offers them all, and 100% on a short screen, which
    // shrinks the interface.
    let cases = [
        ((4320.0, 2592.0), 1.0),
        ((4320.0, 2592.0), 1.5),
        ((4320.0, 2592.0), 2.0),
        ((4320.0, 2592.0), 3.0),
        ((1366.0, 768.0), 1.0),
    ];
    for (screen, step) in cases {
        let mut h = harness(ColourScheme::Horizon);
        h.screen = screen;
        h.ui.options.scale = Some(step);
        menus_set(&mut h);
        open(&mut h, &state);
        let layout = h.ui.layout_scale(screen);
        for size in (100..=200).step_by(10) {
            #[allow(clippy::cast_precision_loss)]
            let k = layout * size as f32 / 100.0;
            for popup in menus_with_columns() {
                menu_open(&mut h, &state, popup, size);
                let rs = &h.ui.windows.rynthai.state;
                let at = format!("{popup:?} at {size}% on {screen:?} at {step}");
                let mut rows = 0;
                for (name, row) in &rs.controls {
                    let Some(label) = name.strip_prefix("menu ") else {
                        continue;
                    };
                    rows += 1;
                    let in_row: Vec<&Rect> = rs
                        .text_spans
                        .iter()
                        .filter(|(_, r)| (r.y - row.y).abs() < 0.5 && r.x >= row.x - 0.5)
                        .filter(|(_, r)| r.x < row.right())
                        .map(|(_, r)| r)
                        .collect();
                    let text = rs
                        .text_spans
                        .iter()
                        .find(|(t, r)| t == label && in_row.contains(&r))
                        .map(|(_, r)| *r)
                        .unwrap_or_else(|| panic!("{label}: no label drawn, {at}"));
                    assert!(
                        text.right() <= row.right() + 0.5,
                        "{label} runs past its row, {at}"
                    );
                    for hint in in_row.iter().filter(|r| r.x > text.x + 0.5) {
                        assert!(
                            hint.x - text.right() >= 8.0 * k,
                            "{label} runs into its right-hand column ({:.1} px apart), {at}",
                            hint.x - text.right()
                        );
                        assert!(hint.right() <= row.right() + 0.5, "{label}'s column, {at}");
                    }
                }
                assert!(rows > 0, "no rows, {at}");
            }
        }
    }
}

/// Not a claim: an instrument. With `PYREAL_UI_SHOTS` set, draws the options menu at Sizes 100%,
/// 150% and 200% into `<PYREAL_UI_SHOTS>/rynthai-options-size-*.png`, cut to the menu.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_options_menu_at_its_sizes_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = in_world();
    let (mut h, art) = harness_and_art(ColourScheme::Horizon);
    h.screen = (1920.0, 1400.0);
    h.ui.windows.rynth_unported = crate::ui_shots::unported();
    menus_set(&mut h);
    open(&mut h, &state);
    for size in [100, 150, 200] {
        for (popup, name) in [(Popup::Options, "options"), (Popup::Char, "char")] {
            menu_open(&mut h, &state, popup, size);
            let r =
                h.ui.windows
                    .rynthai
                    .state
                    .popup_rect
                    .expect("the menu open");
            let part = Rect::new(r.x - 8.0, r.y - 8.0, r.w + 16.0, r.h + 16.0);
            crate::ui_shots::write_part(
                &dir.join(format!("rynthai-{name}-size-{size}.png")),
                &h,
                &art,
                Some(part),
            );
        }
    }
}

/// Not a claim: an instrument. With `PYREAL_UI_SHOTS` set, draws the RynthAi window running,
/// each drawer out, the options and Char menus open, and the window beside Automation and the Character
/// window, in the Horizon and Throne of Destiny schemes, into `<PYREAL_UI_SHOTS>/rynthai-*.png`.
/// The dashboard's plain ground beside its header, drawn in full, as `0xRRGGBB`.
fn dashboard_ground(h: &mut Harness, state: &GameState, art: &Art) -> u32 {
    h.ui.windows.rynthai.state.prefs.opacity = 1.0;
    for _ in 0..4 {
        h.frame(state);
    }
    let head = control(h, "header");
    let px = crate::ui_shots::pixels(h, art);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let at = (head.y + head.h / 2.0) as usize * h.screen.0 as usize + (head.x - 4.0) as usize;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let [r, g, b] = px[at].map(|c| c.round() as u32);
    r << 16 | g << 8 | b
}

/// Each channel of `a` and `b` within a step or two of the other's.
fn near(a: u32, b: u32) -> bool {
    [16, 8, 0]
        .iter()
        .all(|s| ((a >> s) & 0xFF).abs_diff((b >> s) & 0xFF) <= 2)
}

#[test]
fn the_dashboard_stands_on_a_windows_body_in_every_scheme_and_custom_colours_are_drawn_as_set() {
    use pyreal_ui_kit::colours::OWN_BODY;
    let state = in_world();
    let (mut h, art) = harness_and_art(ColourScheme::Horizon);
    open(&mut h, &state);
    let horizon = dashboard_ground(&mut h, &state, &art);
    assert!(near(horizon, OWN_BODY & 0x00FF_FFFF), "{horizon:06X}");
    // The scheme changed with the dashboard open: its ground is the scheme's body at once.
    for scheme in [ColourScheme::ThroneOfDestiny, ColourScheme::VirindiSickle] {
        let art = Arc::new(art.with_scheme(scheme.scheme()));
        h.ui.art = Arc::clone(&art);
        let ground = dashboard_ground(&mut h, &state, &art);
        assert!(
            near(ground, art.fill_colour(OWN_BODY) & 0x00FF_FFFF),
            "{ground:06X}"
        );
        assert!(
            !near(ground, horizon),
            "{} draws its own ground",
            scheme.name()
        );
    }
    // Custom: the player's background exactly, in any scheme.
    let mut colours = pyreal_horizon::rynth_colours::own();
    colours.background = 0xFF6A_1F8C;
    h.ui.options.rynth_colours = pyreal_horizon::rynth_colours::Settings {
        custom: true,
        colours: Some(colours),
    };
    let art = Arc::clone(&h.ui.art);
    assert_eq!(dashboard_ground(&mut h, &state, &art), 0x6A_1F8C);
}

#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_rynthai_window_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    for (scheme, name) in [
        (ColourScheme::Horizon, "horizon"),
        (ColourScheme::ThroneOfDestiny, "throne"),
    ] {
        let state = in_world();
        let (mut h, art) = harness_and_art(scheme);
        h.ui.windows.rynth_unported = crate::ui_shots::unported();
        running(&mut h);
        h.ui.windows.automation.view.combat.reach = Some(ReachView {
            monster: 27,
            ring: 5,
            blast: 0,
            nav_tenths: 30,
        });
        h.ui.windows.automation.view.recharge = Some(recharge_view());
        with_profiles(&mut h);
        with_routes(&mut h);
        h.ui.windows.automation.view.combat.hunt.route = Some(1);
        h.ui.windows.automation.view.buffs = Some(BuffsView {
            profiles: vec!["Mine".to_owned(), "Standard".to_owned()],
            chosen: "Standard".to_owned(),
        });
        for (key, word) in [
            ("hunt.avoid_floors", "yes"),
            ("hunt.wall_metres", "1"),
            ("combat.selected_first", "yes"),
            ("combat.debuff_all", "no"),
        ] {
            h.ui.windows
                .automation
                .view
                .knobs
                .insert(key, word.to_owned());
        }
        open(&mut h, &state);
        crate::ui_shots::write(&dir.join(format!("rynthai-{name}-dash.png")), &h, &art);
        for (tab, drawer) in [
            ("tab ranges", "ranges"),
            ("tab files", "files"),
            ("tab patrol", "patrol"),
            ("tab remote", "remote"),
            ("tab recharge", "recharge"),
            ("tab quick", "mysettings"),
        ] {
            let r = control(&h, tab);
            click(&mut h, &state, r);
            // The pointer away, so no tooltip covers the drawer.
            h.move_to(1900.0, 600.0);
            for _ in 0..30 {
                h.frame(&state);
            }
            crate::ui_shots::write(
                &dir.join(format!("rynthai-{name}-drawer-{drawer}.png")),
                &h,
                &art,
            );
            if drawer == "files" {
                // The Profile row's file menu, its Save As box, and the Nav row's menu.
                let r = control(&h, "file menu PROFILE");
                click(&mut h, &state, r);
                h.move_to(1900.0, 600.0);
                h.frame(&state);
                crate::ui_shots::write(
                    &dir.join(format!("rynthai-{name}-files-menu.png")),
                    &h,
                    &art,
                );
                let r = control(&h, "menu Save As");
                click(&mut h, &state, r);
                h.input.chars = "Tank".chars().collect();
                h.move_to(1900.0, 600.0);
                h.frame(&state);
                h.frame(&state);
                crate::ui_shots::write(
                    &dir.join(format!("rynthai-{name}-files-save-as.png")),
                    &h,
                    &art,
                );
                h.ui.windows.rynthai.state.popup = None;
                h.ui.windows.rynthai.state.file_focus = 0;
                h.frame(&state);
                let r = control(&h, "file menu NAV");
                click(&mut h, &state, r);
                // Over Save, for its greyed tooltip.
                h.frame(&state);
                let save = control(&h, "menu Save");
                h.move_to(save.x + save.w / 2.0, save.y + save.h / 2.0);
                for _ in 0..40 {
                    h.frame(&state);
                }
                crate::ui_shots::write(
                    &dir.join(format!("rynthai-{name}-files-nav-menu.png")),
                    &h,
                    &art,
                );
                h.ui.windows.rynthai.state.popup = None;
                h.move_to(1900.0, 600.0);
                h.frame(&state);
            }
        }
        let r = control(&h, "options");
        click(&mut h, &state, r);
        crate::ui_shots::write(&dir.join(format!("rynthai-{name}-options.png")), &h, &art);
        let r = control(&h, "options");
        click(&mut h, &state, r);
        char_menu(&mut h, &state);
        h.move_to(1900.0, 600.0);
        h.frame(&state);
        crate::ui_shots::write(&dir.join(format!("rynthai-{name}-char-menu.png")), &h, &art);
        h.ui.windows.rynthai.state.popup = None;
        h.frame(&state);
        // Beside Pyreal's own windows.
        h.ui.windows.open(WindowId::Character, 0.0);
        for _ in 0..30 {
            h.frame(&state);
        }
        crate::ui_shots::write(&dir.join(format!("rynthai-{name}-beside.png")), &h, &art);

        // A file list open over its drawer, then cut by a search.
        let (mut h, art) = harness_and_art(scheme);
        running(&mut h);
        nav_list_open(&mut h, &state);
        crate::ui_shots::write(&dir.join(format!("rynthai-{name}-list-open.png")), &h, &art);
        h.input.chars = "ro".chars().collect();
        h.frame(&state);
        h.frame(&state);
        crate::ui_shots::write(
            &dir.join(format!("rynthai-{name}-list-search.png")),
            &h,
            &art,
        );

        // The Mini Remote's loot list open over its drawer.
        let (mut h, art) = harness_and_art(scheme);
        running(&mut h);
        h.ui.windows.automation.view.loot =
            Some(pyreal_horizon::ui::panels::automation::loot::LootView {
                profiles: [
                    "Salvage",
                    "(none)",
                    "Rares only",
                    "keep pyreals",
                    "Mana stones",
                ]
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
                ..Default::default()
            });
        open(&mut h, &state);
        let tab = control(&h, "tab remote");
        click(&mut h, &state, tab);
        for _ in 0..30 {
            h.frame(&state);
        }
        let field = control(&h, "remote loot");
        click(&mut h, &state, field);
        h.frame(&state);
        crate::ui_shots::write(
            &dir.join(format!("rynthai-{name}-remote-loot-list.png")),
            &h,
            &art,
        );
    }
}

/// The panel's own rect without its padding: from its run key to the close button's right, and
/// down to its bottom.
fn dash(h: &Harness) -> Rect {
    let (run, close) = (control(h, "run"), control(h, "close"));
    let bottom = close.y + h.ui.windows.rynthai.state.dash_size.1 - 8.0;
    Rect::new(run.x, run.y, close.right() - run.x, bottom - run.y)
}

#[test]
fn the_drawer_tabs_are_cut_at_the_panels_edge_and_draw_nothing_over_it() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    let d = dash(&h);
    let areas = h.ui.windows.rynthai.state.tab_areas;
    let left = areas[0].expect("tabs on the left");
    let right = areas[1].expect("tabs on the right");
    // The panel's edges are its padding (8 px) out from its controls.
    assert!(
        left.right() <= d.x - 8.0 + 0.5,
        "{left:?} reaches over {d:?}"
    );
    assert!(
        right.x >= d.right() + 8.0 - 0.5,
        "{right:?} reaches over {d:?}"
    );
    // While a drawer slides out too.
    let tab = control(&h, "tab ranges");
    click(&mut h, &state, tab);
    h.frame(&state);
    let d = dash(&h);
    let left = h.ui.windows.rynthai.state.tab_areas[0].expect("tabs on the left");
    assert!(
        left.right() <= d.x - 8.0 + 0.5,
        "{left:?} reaches over {d:?}"
    );
}

#[test]
fn bare_it_has_no_title_bar_is_moved_by_its_header_and_closed_by_its_x() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    let rect = |h: &Harness| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::RynthAi)
            .map(|(_, r)| r)
            .expect("open")
    };
    // The window is the panel and its tabs: nothing over the header.
    let header = control(&h, "header");
    let before = rect(&h);
    assert!(
        header.y - before.y < 12.0,
        "a title bar over {header:?} in {before:?}"
    );
    // Dragged by the header.
    h.move_to(header.x + 20.0, header.y + 8.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.move_to(header.x + 120.0, header.y + 68.0);
    h.frame(&state);
    h.frame(&state);
    h.release();
    h.frame(&state);
    let after = rect(&h);
    assert!(
        (after.x - before.x - 100.0).abs() < 2.0,
        "{before:?} then {after:?}"
    );
    assert!(
        (after.y - before.y - 60.0).abs() < 2.0,
        "{before:?} then {after:?}"
    );
    // What is kept is where the dashboard itself stands, its drawers' tabs aside.
    let left = h.ui.windows.rynthai.state.dash_left;
    assert_eq!(
        h.ui.windows.rynthai.state.prefs.at,
        Some((
            pyreal_primitives::num::to_i32((after.x + left).round()),
            pyreal_primitives::num::to_i32(after.y.round())
        ))
    );
    // Locked, the header holds it still.
    let lock = control(&h, "lock");
    click(&mut h, &state, lock);
    let header = control(&h, "header");
    h.move_to(header.x + 20.0, header.y + 8.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.move_to(header.x + 220.0, header.y + 8.0);
    h.frame(&state);
    h.release();
    h.frame(&state);
    assert!((rect(&h).x - after.x).abs() < 0.5);
    // Closed by its X, and opened again from the menu's entry.
    let x = control(&h, "close");
    click(&mut h, &state, x);
    assert!(!h.ui.windows.is_open(WindowId::RynthAi));
}

/// The run key's place, which is the dashboard's: it must not move by a pixel.
pub(super) fn run_at(h: &Harness) -> (f32, f32) {
    let r = control(h, "run");
    (r.x, r.y)
}

/// `n` frames, the dashboard where `at` says on each.
fn still_for(h: &mut Harness, state: &GameState, n: usize, at: (f32, f32), what: &str) {
    for i in 0..n {
        h.frame(state);
        assert_eq!(run_at(h), at, "the dashboard moved on frame {i} of {what}");
    }
}

/// A click on the control `name`, the dashboard where `at` says on each of its frames.
fn click_still(h: &mut Harness, state: &GameState, name: &str, at: (f32, f32)) {
    let r = control(h, name);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    still_for(h, state, 1, at, name);
    h.press();
    still_for(h, state, 1, at, name);
    h.release();
    still_for(h, state, 1, at, name);
}

/// Open the window with the dashboard left at `saved` (and `left` out on the left), and give
/// where it stands, checked from its first frame on.
pub(super) fn open_at(
    h: &mut Harness,
    state: &GameState,
    saved: Option<(i32, i32)>,
    left: Option<pyreal_rynthai_panel::Drawer>,
) -> (f32, f32) {
    h.ui.windows.rynthai.state.prefs.at = saved;
    h.ui.windows.rynthai.state.prefs.left = left;
    h.frame(state);
    h.ui.windows.open_by_name("rynthai");
    h.frame(state);
    let at = run_at(h);
    still_for(h, state, 40, at, "opening");
    at
}

/// Where the dashboard was left, the drawer out on its left, and what that start is.
type Start = (
    Option<(i32, i32)>,
    Option<pyreal_rynthai_panel::Drawer>,
    &'static str,
);

#[test]
fn the_dashboard_stays_still_on_every_frame_as_drawers_open_slide_switch_and_close() {
    let state = in_world();
    // Where the window opens of itself, with just the room its widest drawers need at the
    // screen's left and right edges, and where it was left with a drawer out.
    let starts: [Start; 4] = [
        (None, None, "the window's own place"),
        (Some((310, 300)), None, "by the screen's left edge"),
        (Some((1087, 300)), None, "by the screen's right edge"),
        (
            Some((700, 200)),
            Some(pyreal_rynthai_panel::Drawer::Remote),
            "a saved place with the Mini Remote out",
        ),
    ];
    for (saved, left, what) in starts {
        let mut h = harness(ColourScheme::Horizon);
        let at = open_at(&mut h, &state, saved, left);
        if let Some((x, y)) = saved {
            // The run key sits inside the dashboard's padding.
            assert!(
                (f64::from(at.0) - f64::from(x) - 8.0).abs() < 2.0
                    && f64::from(at.1) - f64::from(y) < 80.0,
                "{what}: the dashboard is at {at:?}, not where it was left"
            );
        }
        for (tab, frames) in [
            ("tab ranges", 30),
            ("tab files", 30),
            ("tab patrol", 4),
            ("tab remote", 30),
            ("tab remote", 30),
            ("tab recharge", 30),
            ("tab quick", 30),
            ("tab ranges", 30),
            ("tab quick", 30),
            ("tab ranges", 30),
        ] {
            click_still(&mut h, &state, tab, at);
            still_for(&mut h, &state, frames, at, &format!("{what}, {tab}"));
        }
    }
}

/// Whether the control `name` is drawn.
pub(super) fn has(h: &Harness, name: &str) -> bool {
    let controls = &h.ui.windows.rynthai.state.controls;
    controls.iter().any(|(n, _)| n == name)
}

/// Whether `r` is wholly on a screen `w` wide.
fn across(r: Rect, w: f32) -> bool {
    r.x >= -0.5 && r.right() <= w + 0.5
}

/// Frames until the drawers are at rest: the dashboard moves one way only, `by` its sign, and what
/// is out stays on the screen.
fn slides(h: &mut Harness, state: &GameState, by: f32, what: &str) {
    let mut x = run_at(h).0;
    for i in 0..40 {
        h.frame(state);
        let now = run_at(h).0;
        assert!(
            (now - x) * by >= 0.0,
            "{what}: back from {x} to {now}, frame {i}"
        );
        x = now;
        for (name, r) in &h.ui.windows.rynthai.state.controls {
            if name.starts_with("tab ") {
                assert!(across(*r, h.screen.0), "{what}: {name} at {r:?}, frame {i}");
            }
        }
    }
}

/// Private #9: with no room for a drawer beside its tabs, the dashboard slides over to make it,
/// stays there as one drawer is changed for another, and goes back as the last goes in.
#[test]
fn the_dashboard_slides_over_for_a_drawer_with_no_room_and_back_as_it_closes() {
    let state = in_world();
    for (x, tabs, by) in [
        (0, ["ranges", "files", "patrol", "remote"].as_slice(), 1.0),
        (30, &["ranges", "files", "patrol", "remote"], 1.0),
        (1920 - 340, &["recharge", "quick"], -1.0),
    ] {
        let mut h = harness(ColourScheme::Horizon);
        let home = open_at(&mut h, &state, Some((x, 300)), None);
        let saved = h.ui.windows.rynthai.state.prefs.at;
        for name in tabs {
            let r = control(&h, &format!("tab {name}"));
            click(&mut h, &state, r);
            slides(&mut h, &state, by, name);
            let (d, close) = (dash(&h), control(&h, &format!("close {name}")));
            assert!(across(close, h.screen.0), "{x}: {name} at {close:?}");
            assert!(
                if by > 0.0 {
                    close.right() < d.x
                } else {
                    close.x > d.right()
                },
                "{x}: {name} at {close:?}, the dashboard at {d:?}"
            );
            assert!((run_at(&h).0 - home.0) * by > 50.0, "{x}: {name}");
            assert_eq!(h.ui.windows.rynthai.state.prefs.at, saved, "its place kept");
            click(&mut h, &state, close);
            slides(&mut h, &state, -by, name);
            assert_eq!(run_at(&h), home, "{x}: back after {name}");
        }
        // Changed for another, it goes straight from the one's place to the other's.
        let name = format!("tab {}", tabs[0]);
        let r = control(&h, &name);
        click(&mut h, &state, r);
        slides(&mut h, &state, by, &name);
        let (from, r) = (run_at(&h).0, control(&h, &format!("tab {}", tabs[1])));
        click(&mut h, &state, r);
        let mut seen = vec![from];
        for _ in 0..40 {
            h.frame(&state);
            seen.push(run_at(&h).0);
        }
        let to = *seen.last().expect("frames");
        assert!(
            seen.iter()
                .all(|x| (from.min(to)..=from.max(to)).contains(x)),
            "{seen:?}"
        );
    }
}

/// Dragged while a drawer is out, the dashboard stays where it was put as the drawer goes in, and
/// goes no nearer the edge than the drawer lets it.
#[test]
fn a_dashboard_dragged_with_a_drawer_out_stays_where_it_was_put() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    let _ = open_at(&mut h, &state, Some((0, 300)), None);
    let r = control(&h, "tab files");
    click(&mut h, &state, r);
    slides(&mut h, &state, 1.0, "files");
    let drag = |h: &mut Harness, dx: f32| {
        let head = control(h, "header");
        h.move_to(head.x + 20.0, head.y + 8.0);
        h.frame(&state);
        h.press();
        h.frame(&state);
        for i in 1_u8..=8 {
            h.move_to(head.x + 20.0 + dx * f32::from(i) / 8.0, head.y + 8.0);
            h.frame(&state);
        }
        h.release();
        h.frame(&state);
    };
    let before = run_at(&h).0;
    drag(&mut h, -200.0);
    assert!(
        (run_at(&h).0 - before).abs() < 1.0,
        "the drawer is in the way"
    );
    assert!(across(control(&h, "close files"), h.screen.0));
    drag(&mut h, 200.0);
    let put = run_at(&h);
    assert!(
        (put.0 - before - 200.0).abs() < 1.0,
        "{before} then {put:?}"
    );
    let r = control(&h, "close files");
    click(&mut h, &state, r);
    still_for(&mut h, &state, 40, put, "the drawer going in");
}

/// On a screen too narrow for the dashboard and the drawers on both its sides, a drawer opens over
/// the dashboard: on the screen, and a press on it is not the dashboard's under it.
#[test]
fn on_a_narrow_screen_a_drawer_opens_over_the_dashboard() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    h.screen.0 = 700.0;
    let _ = open_at(&mut h, &state, Some((0, 300)), None);
    for name in ["tab quick", "tab files"] {
        let r = control(&h, name);
        click(&mut h, &state, r);
        for _ in 0..40 {
            h.frame(&state);
        }
    }
    let (d, close) = (dash(&h), control(&h, "close files"));
    assert!(across(close, h.screen.0), "{close:?}");
    assert!(close.right() > d.x, "{close:?} is not over {d:?}");
    let locked = h.ui.windows.rynthai.state.prefs.locked;
    click(&mut h, &state, close);
    for _ in 0..40 {
        h.frame(&state);
    }
    assert!(!has(&h, "close files"), "put away");
    assert!(has(&h, "close quick"), "the other side's stays");
    assert_eq!(h.ui.windows.rynthai.state.prefs.locked, locked);
    assert!(h.ui.windows.is_open(WindowId::RynthAi));
}

/// Three routes, out of order, for the Nav row's list.
fn with_routes(h: &mut Harness) {
    h.ui.windows.automation.view.combat.hunt.routes = vec![
        "Zebra loop".to_owned(),
        "alpha run".to_owned(),
        "Mid route".to_owned(),
    ];
}

/// The Loaded files drawer out and the Nav row's list open over it.
fn nav_list_open(h: &mut Harness, state: &GameState) {
    with_routes(h);
    open(h, state);
    let tab = control(h, "tab files");
    click(h, state, tab);
    for _ in 0..30 {
        h.frame(state);
    }
    let nav = control(h, "file NAV");
    click(h, state, nav);
    h.frame(state);
}

#[test]
fn an_open_file_list_draws_over_the_drawers_and_takes_the_pointer_before_them() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    nav_list_open(&mut h, &state);
    let pr =
        h.ui.windows
            .rynthai
            .state
            .popup_rect
            .expect("the list is open");
    // The list's ground is solid: a flat fill of full alpha over its middle. After it, nothing
    // of the panel or its drawers is drawn over the list: what follows is cut to the list or
    // lies inside it.
    let quads = &h.list.quads;
    let (cx, cy) = (pr.x + pr.w / 2.0, pr.y + pr.h / 2.0);
    let ground = quads
        .iter()
        .position(|q| {
            q.tex.is_none()
                && q.colour >> 24 == 0xFF
                && q.dst.contains(cx, cy)
                && q.dst.w >= pr.w - 12.0
                && q.dst.h >= pr.h - 12.0
        })
        .expect("a solid ground under the list");
    let within = |r: &Rect| {
        r.x >= pr.x - 1.0
            && r.y >= pr.y - 1.0
            && r.right() <= pr.right() + 1.0
            && r.bottom() <= pr.bottom() + 1.0
    };
    for q in &quads[ground..] {
        if q.dst.intersect(&pr).is_some() {
            assert!(
                within(&q.dst),
                "{:?} is drawn over the list at {pr:?}",
                q.dst
            );
            if let Some(c) = q.clip {
                assert!(
                    within(&c),
                    "{:?}, cut to {c:?}, is drawn over the list",
                    q.dst
                );
            }
        }
    }
    // The Loot row's field lies under the list: over it, it neither lights nor shows its
    // tooltip, and a click there is the list's.
    let loot = control(&h, "file LOOT");
    let under = loot
        .intersect(&pr)
        .expect("the Loot row lies under the list");
    h.move_to(under.x + under.w / 2.0, under.y + under.h / 2.0);
    h.frame(&state);
    h.frame(&state);
    assert!(
        h.ui.windows.tip().is_none(),
        "a drawer's tooltip over the list: {:?}",
        h.ui.windows.tip()
    );
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    let popup = h.ui.windows.rynthai.state.popup;
    assert!(
        !matches!(
            popup,
            Some((
                pyreal_rynthai_panel::Popup::Pick(pyreal_rynthai_panel::FileKind::Loot),
                _
            ))
        ),
        "the click went to the Loot row under the list"
    );
}

#[test]
fn a_file_list_opens_on_its_search_with_the_files_in_order_and_cuts_them_as_you_type() {
    use pyreal_horizon::ui::input::vk;
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    nav_list_open(&mut h, &state);
    // The search box is the list's top line and has the keyboard.
    let search = control(&h, "pick search");
    let rows: Vec<Rect> = ["pick alpha run", "pick Mid route", "pick Zebra loop"]
        .iter()
        .map(|n| control(&h, n))
        .collect();
    assert!(search.bottom() <= rows[0].y, "{search:?} over {rows:?}");
    assert!(
        rows[0].y < rows[1].y && rows[1].y < rows[2].y,
        "not in alphabetical order: {rows:?}"
    );
    assert!(h.ui.text_focus, "the search box doesn't have the keyboard");
    // Typing cuts the list as it goes.
    h.input.chars = "RO".chars().collect();
    h.frame(&state);
    h.frame(&state);
    let names: Vec<&String> =
        h.ui.windows
            .rynthai
            .state
            .controls
            .iter()
            .map(|(n, _)| n)
            .collect();
    assert!(names.iter().any(|n| *n == "pick Mid route"), "{names:?}");
    assert!(
        !names
            .iter()
            .any(|n| *n == "pick alpha run" || *n == "pick Zebra loop"),
        "{names:?}"
    );
    assert!(h.ui.text_focus, "typing let go of the box");
    // Enter picks the first left: Mid route, the third in the list.
    h.input.keys.push(vk::ENTER);
    h.frame(&state);
    assert!(
        h.ui.windows.rynthai.state.popup.is_none(),
        "Enter left the list open"
    );
    let asked = format!("{:?}", h.ui.windows.automation.combat_requests());
    assert!(asked.contains("Route(2)"), "{asked}");
    // Escape closes it, and opening it again starts the search afresh.
    let nav = control(&h, "file NAV");
    click(&mut h, &state, nav);
    h.frame(&state);
    assert!(h.ui.windows.rynthai.state.pick_search.is_empty());
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    assert!(
        h.ui.windows.rynthai.state.popup.is_none(),
        "Escape left the list open"
    );
}

#[test]
fn every_drawers_labels_end_before_their_fields_in_both_schemes() {
    let state = in_world();
    for scheme in [ColourScheme::Horizon, ColourScheme::ThroneOfDestiny] {
        let (mut h, _art) = harness_and_art(scheme);
        running(&mut h);
        h.ui.windows.automation.view.recharge = Some(recharge_view());
        open(&mut h, &state);
        for tab in [
            "tab ranges",
            "tab files",
            "tab patrol",
            "tab remote",
            "tab recharge",
            "tab quick",
        ] {
            let r = control(&h, tab);
            click(&mut h, &state, r);
            for _ in 0..30 {
                h.frame(&state);
            }
            let controls = &h.ui.windows.rynthai.state.controls;
            let mut checked = 0;
            for (name, label) in controls {
                let Some(what) = name.strip_prefix("label ") else {
                    continue;
                };
                let field = control(&h, &format!("field {what}"));
                assert!(
                    label.right() <= field.x + 0.5,
                    "{scheme:?}, {tab}: the label {what} at {label:?} runs into its field at {field:?}"
                );
                checked += 1;
            }
            assert!(checked > 0, "{scheme:?}, {tab}: no labels drawn");
        }
    }
}

/// A right-click on the Hunt launcher: the hunt's settings from Where to Hunt, as Pyreal keeps them
/// (Hunting an area on, roaming the area).
fn hunt_window_open(h: &mut Harness, state: &GameState) {
    let v = &mut h.ui.windows.automation.view;
    v.combat.hunt.radius = 80;
    v.combat.hunt.range = 175;
    v.features.insert(
        BotFeature::CombatRoam,
        FeatureView {
            on: true,
            doing: Some("Roaming the area.".into()),
            notes: vec!["Hunting within 80 metres of 43.9N 54.9E.".into()],
            ..FeatureView::default()
        },
    );
    open(h, state);
    let r = control(h, "launcher Hunt");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.input.down[1] = true;
    h.input.pressed[1] = true;
    h.frame(state);
    h.input.down[1] = false;
    h.input.released[1] = true;
    h.frame(state);
}

/// RynthAi's Outdoor Hunt window opens from the Hunt launcher's right-click with every setting
/// it has; each asks the client, a number typed or slid.
#[test]
fn a_right_click_on_hunt_opens_the_outdoor_hunt_window_and_its_settings_ask_the_client() {
    use pyreal_horizon::ui::panels::automation::HuntAsk;
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    hunt_window_open(&mut h, &state);
    let texts = h.ui.windows.rynthai.state.texts.clone();
    for t in [
        "OUTDOOR HUNT",
        "Roaming the area for monsters.",
        "Hunt On Login",
        "Keep Hunting After Death",
        "Hunt Range",
        "Hunt Radius",
        "Roam when nothing is in range",
        "Go for",
        "NEAREST",
        "BIGGEST PACK",
        "MOST XP",
    ] {
        assert!(texts.iter().any(|x| x == t), "{t} is not drawn: {texts:?}");
    }
    let _ = h.ui.windows.automation.take_combat_requests();
    let _ = h.ui.windows.automation.take_requests();

    // The range typed: a click on its box, the number, Enter.
    let field = control(&h, "field Hunt Range");
    click(&mut h, &state, field);
    h.input.chars = "250".chars().collect();
    h.frame(&state);
    h.input.keys = vec![pyreal_ui_kit::input::vk::ENTER];
    h.frame(&state);
    h.frame(&state);
    let asked = h.ui.windows.automation.take_combat_requests();
    assert!(
        asked.contains(&CombatRequest::Hunt(HuntAsk::Range(250))),
        "{asked:?}"
    );
    assert_eq!(
        h.ui.windows.automation.view.combat.hunt.range, 250,
        "shown at once"
    );

    // Anywhere, then a radius slid.
    let r = control(&h, "preset Anywhere");
    click(&mut h, &state, r);
    let asked = h.ui.windows.automation.take_combat_requests();
    assert!(
        asked.contains(&CombatRequest::Hunt(HuntAsk::Radius(0))),
        "{asked:?}"
    );
    let r = control(&h, "setting Hunt Radius");
    click(&mut h, &state, Rect::new(r.x + r.w * 0.8, r.y, 2.0, r.h));
    let asked = h.ui.windows.automation.take_combat_requests();
    assert!(
        matches!(asked[..], [CombatRequest::Hunt(HuntAsk::Radius(m)), ..] if m > 300),
        "{asked:?}"
    );

    // Roaming off, and the biggest pack.
    let r = control(&h, "check Roam when nothing is in range");
    click(&mut h, &state, r);
    let r = control(&h, "go for Biggest pack");
    click(&mut h, &state, r);
    let asked = h.ui.windows.automation.take_combat_requests();
    assert!(
        asked.contains(&CombatRequest::Hunt(HuntAsk::Roam(false))),
        "{asked:?}"
    );
    assert!(
        asked.contains(&CombatRequest::Hunt(HuntAsk::Pick(1))),
        "{asked:?}"
    );

    // Keep Hunting After Death is Keep Hunting While I Am Away; Hunt On Login is Where to
    // Hunt's own, kept with it.
    let r = control(&h, "check Keep Hunting After Death");
    click(&mut h, &state, r);
    let r = control(&h, "check Hunt On Login");
    click(&mut h, &state, r);
    let asked = h.ui.windows.automation.take_requests();
    assert_eq!(
        asked,
        vec![AutomationRequest::Switch {
            feature: BotFeature::CombatUnattended,
            on: true
        }]
    );
    let asked = h.ui.windows.automation.take_combat_requests();
    assert_eq!(asked, [CombatRequest::Hunt(HuntAsk::OnLogin(true))]);
    assert!(
        h.ui.windows.automation.view.combat.hunt.on_login,
        "shown at once"
    );

    // Stop hunting.
    let r = control(&h, "hunt start");
    click(&mut h, &state, r);
    assert!(h
        .ui
        .windows
        .automation
        .take_requests()
        .contains(&AutomationRequest::Switch {
            feature: BotFeature::CombatRoam,
            on: false
        }));
}

/// Not a claim: an instrument. With `PYREAL_UI_SHOTS` set, draws the Outdoor Hunt window open over
/// the dashboard into `<PYREAL_UI_SHOTS>/rynthai-hunt-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_outdoor_hunt_window_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    for (scheme, name) in [
        (ColourScheme::Horizon, "horizon"),
        (ColourScheme::ThroneOfDestiny, "throne"),
    ] {
        let state = in_world();
        let (mut h, art) = harness_and_art(scheme);
        running(&mut h);
        hunt_window_open(&mut h, &state);
        h.move_to(0.0, 0.0);
        for _ in 0..5 {
            h.frame(&state);
        }
        crate::ui_shots::write(&dir.join(format!("rynthai-hunt-{name}.png")), &h, &art);
    }
}

/// A timing, not a check: the interface's frame at 2x while the pointer moves over the
/// dashboard's controls, each move drawing the dashboard again.
#[test]
#[ignore = "a timing: run in release under the machine lock"]
fn time_the_dashboard_while_the_pointer_moves_over_it() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    h.screen = (3024.0, 1964.0);
    h.ui.options.scale = Some(2.0);
    running(&mut h);
    open(&mut h, &state);
    let controls: Vec<Rect> =
        h.ui.windows
            .rynthai
            .state
            .controls
            .iter()
            .map(|(_, r)| *r)
            .collect();
    let n = 600;
    let mut ms = Vec::with_capacity(n);
    for f in 0..n {
        let r = controls[(f / 4) % controls.len()];
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        let t = std::time::Instant::now();
        h.frame(&state);
        ms.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    ms.sort_by(f64::total_cmp);
    #[allow(clippy::cast_precision_loss)]
    let mean = ms.iter().sum::<f64>() / n as f64;
    println!(
        "2x, pointer over the dashboard: mean {mean:.3} ms, p95 {:.3} ms, max {:.3} ms",
        ms[n * 95 / 100],
        ms[n - 1]
    );
}

#[test]
fn a_dungeon_explore_shows_in_the_route_list_by_its_name() {
    let mut state = in_world();
    state.cell = Some(0x01E3_0104);
    let mut h = harness(ColourScheme::Horizon);
    with_routes(&mut h);
    let hunt = &mut h.ui.windows.automation.view.combat.hunt;
    hunt.patrol = true;
    hunt.route_line = "Dungeon explore: 12 points, once.".to_owned();
    h.ui.windows
        .automation
        .view
        .features
        .entry(BotFeature::CombatRoute)
        .or_default()
        .on = true;
    drawer_open(&mut h, &state, "tab patrol");
    h.frame(&state);
    let row =
        h.ui.windows
            .rynthai
            .view
            .file(pyreal_rynthai_panel::FileKind::Nav)
            .cloned();
    assert_eq!(
        row.as_ref().and_then(|r| r.current()),
        Some("Dungeon explore")
    );
}

#[test]
fn starting_a_patrol_stops_the_route_and_the_route_list_can_be_set_to_none() {
    let mut state = in_world();
    state.cell = Some(0x01E3_0104);
    let mut h = harness(ColourScheme::Horizon);
    with_routes(&mut h);
    h.ui.windows.automation.view.combat.hunt.route = Some(1);
    h.ui.windows
        .automation
        .view
        .features
        .entry(BotFeature::CombatRoute)
        .or_default()
        .on = true;
    drawer_open(&mut h, &state, "tab patrol");
    let start = control(&h, "patrol start");
    click(&mut h, &state, start);
    h.frame(&state);
    // The client lays the patrol and turns on what walks it: the key asks for no switch on, and
    // keeps Hunting a route, which walks the patrol.
    let asked = format!("{:?}", h.ui.windows.automation.take_requests());
    assert!(!asked.contains("on: true"), "{asked}");
    assert!(!asked.contains("CombatRoute, on: false"), "{asked}");
    assert!(
        !asked.contains("CombatRoam, on: true"),
        "an area is not hunted: {asked}"
    );
    let row =
        h.ui.windows
            .rynthai
            .view
            .file(pyreal_rynthai_panel::FileKind::Nav)
            .cloned();
    assert_eq!(
        row.as_ref().and_then(|r| r.current()),
        Some("Dungeon patrol")
    );
    let first = row.and_then(|r| r.items.first().cloned());
    assert_eq!(first.as_deref(), Some("(none)"));
    assert_eq!(h.ui.windows.automation.view.combat.hunt.route, None);
    let sent = format!("{:?}", h.ui.windows.automation.combat_requests());
    assert!(
        sent.contains(&format!("Route({})", usize::MAX)),
        "no route asked: {sent}"
    );
    assert!(sent.contains("Patrol(true)"), "the patrol asked: {sent}");
    // The Patrol key off turns Hunting a route off, and the route list no longer shows the patrol.
    let start = control(&h, "patrol start");
    click(&mut h, &state, start);
    h.frame(&state);
    let asked = format!("{:?}", h.ui.windows.automation.take_requests());
    assert!(asked.contains("CombatRoute, on: false"), "{asked}");
    let sent = format!("{:?}", h.ui.windows.automation.combat_requests());
    assert!(sent.contains("Patrol(false)"), "{sent}");
}

/// Hunting a route shown on or off, as the client shows it once the patrol is laid.
fn route_walk(h: &mut Harness, on: bool) {
    h.ui.windows
        .automation
        .view
        .features
        .entry(BotFeature::CombatRoute)
        .or_default()
        .on = on;
}

#[test]
fn in_a_dungeon_the_hunt_key_starts_the_dungeon_patrol_and_a_second_press_stops_it() {
    let mut state = in_world();
    state.cell = Some(0x01E3_0104);
    state.in_dungeon = true;
    let mut h = harness(ColourScheme::Horizon);
    with_routes(&mut h);
    h.ui.windows.automation.view.combat.hunt.route = Some(1);
    open(&mut h, &state);
    let hunt = control(&h, "launcher Hunt");
    click(&mut h, &state, hunt);
    // The Patrol key's start, with the Hunt key's line asked of the client: no area is hunted,
    // and the route gives way to the patrol.
    let asked = format!("{:?}", h.ui.windows.automation.take_requests());
    assert!(!asked.contains("on: true"), "{asked}");
    let sent = format!("{:?}", h.ui.windows.automation.take_combat_requests());
    assert!(sent.contains("PatrolForHunt"), "the patrol asked: {sent}");
    assert!(
        sent.contains(&format!("Route({})", usize::MAX)),
        "no route asked: {sent}"
    );
    assert!(h.ui.windows.automation.view.combat.hunt.patrol);
    assert_eq!(h.ui.windows.automation.view.combat.hunt.route, None);
    // The client lays the patrol and turns on what walks it: both keys show it running.
    route_walk(&mut h, true);
    h.frame(&state);
    let v = &h.ui.windows.rynthai.view;
    assert!(v.hunt.on && v.patrol_start.on, "both keys on");
    assert_eq!(
        v.file(pyreal_rynthai_panel::FileKind::Nav)
            .and_then(|r| r.current()),
        Some("Dungeon patrol")
    );
    // A second press stops the patrol, as the Patrol key's does.
    click(&mut h, &state, hunt);
    let asked = format!("{:?}", h.ui.windows.automation.take_requests());
    assert!(asked.contains("CombatRoute, on: false"), "{asked}");
    assert!(!asked.contains("on: true"), "{asked}");
    let sent = format!("{:?}", h.ui.windows.automation.take_combat_requests());
    assert!(sent.contains("Patrol(false)"), "{sent}");
    h.frame(&state);
    let v = &h.ui.windows.rynthai.view;
    assert!(!v.hunt.on && !v.patrol_start.on, "both keys off");
}

#[test]
fn in_a_dungeon_the_hunt_key_stops_the_patrol_the_patrol_key_started() {
    let mut state = in_world();
    state.cell = Some(0x01E3_0104);
    state.in_dungeon = true;
    let mut h = harness(ColourScheme::Horizon);
    h.ui.windows.automation.view.combat.hunt.patrol = true;
    route_walk(&mut h, true);
    open(&mut h, &state);
    assert!(h.ui.windows.rynthai.view.hunt.on, "on with the Patrol key");
    let hunt = control(&h, "launcher Hunt");
    click(&mut h, &state, hunt);
    let asked = format!("{:?}", h.ui.windows.automation.take_requests());
    assert!(asked.contains("CombatRoute, on: false"), "{asked}");
    let sent = format!("{:?}", h.ui.windows.automation.take_combat_requests());
    assert!(sent.contains("Patrol(false)"), "{sent}");
    assert!(!h.ui.windows.automation.view.combat.hunt.patrol);
}

#[test]
fn outdoors_and_in_a_building_the_hunt_key_switches_hunting_an_area() {
    use pyreal_horizon::ui::panels::automation::HuntAsk;
    // Outdoors, and in a building's rooms on the land.
    for cell in [0xA9B4_0021, 0xA9B4_0105] {
        let mut state = in_world();
        state.cell = Some(cell);
        let mut h = harness(ColourScheme::Horizon);
        open(&mut h, &state);
        let hunt = control(&h, "launcher Hunt");
        click(&mut h, &state, hunt);
        assert_eq!(
            h.ui.windows.automation.take_requests(),
            [AutomationRequest::Switch {
                feature: BotFeature::CombatRoam,
                on: true
            }],
            "{cell:08X}"
        );
        assert_eq!(
            h.ui.windows.automation.take_combat_requests(),
            [CombatRequest::Hunt(HuntAsk::Patrol(false))],
            "{cell:08X}"
        );
        h.frame(&state);
        assert!(h.ui.windows.rynthai.view.hunt.on, "{cell:08X}");
        // A patrol that waits for its dungeon leaves the Hunt key to the hunt.
        h.ui.windows.automation.view.combat.hunt.patrol = true;
        route_walk(&mut h, true);
        h.frame(&state);
        let v = &h.ui.windows.rynthai.view;
        assert!(!v.hunt.on && v.patrol_start.on, "{cell:08X}");
    }
}

#[test]
fn in_a_dungeon_hunting_an_area_left_on_shows_on_the_hunt_key_and_goes_off_by_it() {
    let mut state = in_world();
    state.cell = Some(0x01E3_0104);
    state.in_dungeon = true;
    let mut h = harness(ColourScheme::Horizon);
    h.ui.windows
        .automation
        .view
        .features
        .entry(BotFeature::CombatRoam)
        .or_default()
        .on = true;
    open(&mut h, &state);
    let v = &h.ui.windows.rynthai.view;
    assert!(v.hunt.on && !v.patrol_start.on);
    let hunt = control(&h, "launcher Hunt");
    click(&mut h, &state, hunt);
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [AutomationRequest::Switch {
            feature: BotFeature::CombatRoam,
            on: false
        }]
    );
    assert!(h.ui.windows.automation.take_combat_requests().is_empty());
}

#[test]
fn the_outdoor_hunt_window_says_the_dungeon_patrol_hunts_while_it_runs_in_a_dungeon() {
    let mut state = in_world();
    state.cell = Some(0x01E3_0104);
    state.in_dungeon = true;
    let mut h = harness(ColourScheme::Horizon);
    hunt_window_open(&mut h, &state);
    // Hunting an area off, and the patrol the Hunt key started running.
    let v = &mut h.ui.windows.automation.view;
    v.features.entry(BotFeature::CombatRoam).or_default().on = false;
    v.combat.hunt.patrol = true;
    route_walk(&mut h, true);
    h.frame(&state);
    let texts = h.ui.windows.rynthai.state.texts.clone();
    for t in ["STOP HUNTING", "Dungeon Patrol is active in this dungeon."] {
        assert!(texts.iter().any(|x| x == t), "{t} is not drawn: {texts:?}");
    }
    assert!(
        !texts.iter().any(|x| x.contains("Hunting within")),
        "the hunt's note is left out: {texts:?}"
    );
    // Stop hunting stops the patrol.
    let r = control(&h, "hunt start");
    click(&mut h, &state, r);
    let asked = format!("{:?}", h.ui.windows.automation.take_requests());
    assert!(asked.contains("CombatRoute, on: false"), "{asked}");
}

/// The Loaded files drawer's loot row with two profiles, in the profile's mode.
fn with_loot(h: &mut Harness) {
    use pyreal_horizon::ui::panels::automation::LootView;
    let v = &mut h.ui.windows.automation.view;
    v.loot = Some(LootView {
        profiles: vec!["Standard".into(), "Rares".into()],
        profile: Some("Standard".into()),
        combine_bags: true,
    });
    v.knobs.insert("rynth.loot_mode", "profile".into());
}

#[test]
fn the_loot_mode_star_sets_the_looters_mode() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    with_loot(&mut h);
    drawer_open(&mut h, &state, "tab files");
    let star = control(&h, "loot mode");
    click(&mut h, &state, star);
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [AutomationRequest::Knob("rynth.loot_mode", "rares".into())]
    );
    // Shown at once: the next press goes back to the profile.
    click(&mut h, &state, star);
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [AutomationRequest::Knob("rynth.loot_mode", "profile".into())]
    );
}

#[test]
fn the_patrol_drawer_marks_and_unmarks_the_cell_stood_in_only_in_a_dungeon() {
    let mut state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    drawer_open(&mut h, &state, "tab patrol");
    for name in ["hazard mark", "hazard unmark"] {
        let r = control(&h, name);
        click(&mut h, &state, r);
    }
    assert!(
        h.ui.windows.automation.take_requests().is_empty(),
        "outdoors"
    );
    state.cell = Some(0x0186_0105);
    h.frame(&state);
    for (name, word) in [("hazard mark", "add"), ("hazard unmark", "del")] {
        let r = control(&h, name);
        click(&mut h, &state, r);
        assert_eq!(
            h.ui.windows.automation.take_requests(),
            [AutomationRequest::Word(vec!["hazard".into(), word.into()])],
            "{name}"
        );
    }
}

#[test]
fn pets_in_the_character_menu_opens_the_items_window_at_its_pets_section() {
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    open(&mut h, &state);
    char_menu(&mut h, &state);
    let r = control(&h, "menu Pets");
    click(&mut h, &state, r);
    assert!(h.ui.windows.is_open(WindowId::Items));
}

#[test]
fn the_mini_remotes_pet_row_shows_the_time_left_and_its_pet_key_switches_summoning() {
    use pyreal_horizon::ui::panels::automation::{PetOutView, PetRemoteView, PetsAsk};
    let state = in_world();
    let mut h = harness(ColourScheme::Horizon);
    h.ui.windows.automation.view.pet = Some(PetRemoteView {
        out: Some(PetOutView {
            name: "Fire Banshee".into(),
            left: Some(125),
            lifespan: Some(300),
            out_for: 175,
        }),
        line: Some(("Fire Banshee Essence".into(), "Out".into())),
        summon: true,
    });
    drawer_open(&mut h, &state, "tab remote");
    let texts = h.ui.windows.rynthai.state.texts.clone();
    assert!(texts.iter().any(|t| t == "Fire Banshee"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "2:05 left"), "{texts:?}");
    let r = control(&h, "remote pet");
    click(&mut h, &state, r);
    assert_eq!(
        h.ui.windows.automation.combat_requests(),
        [CombatRequest::Pets(PetsAsk::Summon(false))]
    );
    // Before its appraisal says, how long it has been out; with none out, the next essence.
    h.ui.windows.automation.view.pet = Some(PetRemoteView {
        out: Some(PetOutView {
            name: "Fire Banshee".into(),
            out_for: 65,
            ..PetOutView::default()
        }),
        ..PetRemoteView::default()
    });
    h.frame(&state);
    assert!(h
        .ui
        .windows
        .rynthai
        .state
        .texts
        .iter()
        .any(|t| t == "Out 1:05"));
    h.ui.windows.automation.view.pet = Some(PetRemoteView {
        line: Some(("Acid Wasp Essence".into(), "Empty".into())),
        ..PetRemoteView::default()
    });
    h.frame(&state);
    let texts = &h.ui.windows.rynthai.state.texts;
    assert!(texts.iter().any(|t| t == "Acid Wasp Essence"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Empty"), "{texts:?}");
}

/// The footer's line as drawn: each item and where it starts, none past the panel's end.
fn footer_line(h: &Harness) -> Vec<(String, f32)> {
    let rs = &h.ui.windows.rynthai.state;
    let fps = rs
        .text_spans
        .iter()
        .find(|(t, _)| t.ends_with(" FPS"))
        .map(|(_, r)| *r)
        .expect("the frame rate drawn");
    let end = control(h, "close").right();
    rs.text_spans
        .iter()
        .filter(|(_, r)| (r.y - fps.y).abs() < 0.5)
        .map(|(t, r)| {
            assert!(r.right() <= end + 0.5, "{t:?} runs past the panel");
            (t.clone(), r.x)
        })
        .collect()
}

/// The footer's items and where its labels and version stand, leaving out the figures.
fn footer_shape(h: &Harness) -> Vec<(String, f32)> {
    footer_line(h)
        .into_iter()
        .filter(|(t, _)| !t.starts_with(|c: char| c.is_ascii_digit()))
        .collect()
}

/// A frame drawn at `fps` frames a second, `seconds` after the client came up.
fn frame_at(h: &mut Harness, state: &GameState, fps: f32, seconds: f64, popped: bool) {
    h.ui.time = seconds;
    h.ui.windows.rynthai.state.fps = fps;
    let dt = 1.0 / f64::from(fps);
    if popped {
        super::popout::hosted_frame_of(h, state, dt);
    } else {
        h.ui.frame(&mut h.list, h.screen, dt, state, &mut h.input);
        h.input.next_frame();
    }
}

#[test]
fn the_footer_keeps_its_items_in_place_as_the_frame_rate_and_clocks_change() {
    let state = in_world();
    let cases = [
        ((1920.0, 1080.0), None, false),
        ((1920.0, 1080.0), None, true),
        ((4320.0, 2592.0), Some(1.5), false),
        ((4320.0, 2592.0), Some(2.0), false),
        ((1366.0, 768.0), Some(1.0), false),
    ];
    for (screen, step, popped) in cases {
        let mut h = harness(ColourScheme::Horizon);
        h.screen = screen;
        h.ui.options.scale = step;
        h.ui.popouts_offered = popped;
        open(&mut h, &state);
        if popped {
            h.ui.windows.pop_out(WindowId::RynthAi);
            for _ in 0..4 {
                super::popout::hosted_frame(&mut h, &state);
            }
        }
        for size in [100, 120, 150, 200] {
            h.ui.windows.rynthai.state.prefs.size = size;
            frame_at(&mut h, &state, 60.0, 5.0, popped);
            // A clock under a minute, past ten minutes, and past an hour.
            for start in [0.0, 13.0 * 60.0 + 40.0, 2.0 * 3600.0] {
                let at =
                    format!("{screen:?} at {step:?}, Size {size}%, popped out {popped}, {start} s");
                // Frame rates under 100, then over it: 95 keeps the room the one before left.
                for rates in [
                    [11.0, 52.0, 9.0, 60.0, 30.0, 95.0],
                    [144.0, 111.0, 95.0, 240.0, 100.0, 91.0],
                ] {
                    let mut first: Option<Vec<(String, f32)>> = None;
                    for (n, fps) in rates.into_iter().enumerate() {
                        #[allow(clippy::cast_precision_loss)]
                        frame_at(&mut h, &state, fps, start + n as f64, popped);
                        let shape = footer_shape(&h);
                        assert!(
                            shape.iter().any(|(t, _)| t.starts_with("BOT")),
                            "no clocks, {at}: {shape:?}"
                        );
                        match &first {
                            None => first = Some(shape),
                            Some(was) => {
                                assert_eq!(&shape, was, "the footer changed at {fps} FPS, {at}");
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Not a claim: an instrument. With `PYREAL_UI_SHOTS` set, draws the dashboard's footer at 11 and
/// 52 frames a second, 13 minutes and 2 hours in, at Sizes 100% and 150%, into
/// `<PYREAL_UI_SHOTS>/rynthai-footer-*.png`, cut to the footer.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_footer_at_two_frame_rates_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = in_world();
    let (mut h, art) = harness_and_art(ColourScheme::Horizon);
    open(&mut h, &state);
    for size in [100, 150] {
        h.ui.windows.rynthai.state.prefs.size = size;
        frame_at(&mut h, &state, 60.0, 5.0, false);
        for (start, when) in [(13.0 * 60.0 + 44.0, "13m"), (2.0 * 3600.0 + 7.0, "2h")] {
            for fps in [11.0, 52.0] {
                frame_at(&mut h, &state, fps, start, false);
                let (run, close) = (control(&h, "run"), control(&h, "close"));
                let items = footer_line(&h);
                let top =
                    h.ui.windows
                        .rynthai
                        .state
                        .text_spans
                        .iter()
                        .find(|(t, _)| *t == items[0].0)
                        .map_or(run.y, |(_, r)| r.y);
                let part = Rect::new(run.x - 10.0, top - 8.0, close.right() - run.x + 20.0, 36.0);
                crate::ui_shots::write_part(
                    &dir.join(format!("rynthai-footer-{size}-{when}-{fps}.png")),
                    &h,
                    &art,
                    Some(part),
                );
            }
        }
    }
}
