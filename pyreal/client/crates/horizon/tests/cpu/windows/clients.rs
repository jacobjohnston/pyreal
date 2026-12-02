//! The Clients window in the world: opened from the Automation window's Log tab and by its name,
//! waiting before the host's first list, then every client with its buttons, the switch for every
//! client, Client Monitor and Log Out All.

use pyreal_horizon::clients::{ClientsRequest, ClientsView};
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::automation::Tab;
use pyreal_horizon::ui::panels::{clients_window, WindowId};

use pyreal_client_contract::actions::pyreal::TOGGLE_AUTOMATION;

use crate::screens::play_several::four;
use crate::windows as panels;
use crate::Harness;
use panels::automation::breaks_text_rules;

fn in_world() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Aldric".into(),
        world: Some("Leafcull".into()),
        ..GameState::default()
    }
}

fn press_at(h: &mut Harness, state: &GameState, r: Rect) {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
    h.frame(state);
}

fn automation_control(h: &Harness, label: &str) -> Rect {
    h.ui.windows
        .automation
        .controls
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label:?}"))
        .1
}

fn control(h: &Harness, name: &str) -> Rect {
    h.ui.windows
        .clients_drawn
        .controls
        .iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("no {name:?}"))
        .1
}

/// The Clients window opened from the Log tab's Clients button.
fn opened(state: &GameState, clients: Option<ClientsView>) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.windows.clients = clients;
    h.frame(state);
    h.input.actions.push(TOGGLE_AUTOMATION.0);
    h.frame(state);
    h.frame(state);
    let tab = automation_control(&h, &format!("tab {}", Tab::Log.name()));
    press_at(&mut h, state, tab);
    let button = automation_control(&h, "Clients");
    press_at(&mut h, state, button);
    assert!(h.ui.windows.is_open(WindowId::Clients));
    // Out of the Automation window's way.
    h.ui.windows.close(WindowId::Automation);
    h.frame(state);
    h
}

#[test]
fn the_clients_window_opens_from_the_log_tab_and_by_its_name_and_waits_for_its_list() {
    assert_eq!(WindowId::from_name("clients"), Some(WindowId::Clients));
    assert!(WindowId::ALL.contains(&WindowId::Clients));
    let h = opened(&in_world(), None);
    assert!(h
        .ui
        .windows
        .clients_drawn
        .texts
        .iter()
        .any(|t| t == clients_window::WAITING));
}

#[test]
fn each_button_in_the_world_asks_for_its_own_client() {
    let state = in_world();
    let mut h = opened(&state, Some(four()));
    let t = h.ui.windows.clients_drawn.texts.clone();
    for want in [
        pyreal_horizon::ui::clients::INTRO,
        "Aldric (this window)",
        "Mira",
        "Buff Others. Low-Power",
        "The server refused this sign-in: too many characters from this address.",
        pyreal_horizon::ui::clients::SWITCH,
    ] {
        assert!(t.iter().any(|l| l == want), "{want:?} not in {t:?}");
    }
    for (name, want) in [
        ("Show 102", ClientsRequest::Show(102)),
        ("Low-Power 103", ClientsRequest::LowPower(103)),
        ("Log Out 103", ClientsRequest::LogOut(103)),
        ("Retry 104", ClientsRequest::Retry(104)),
        ("Log Out All", ClientsRequest::LogOutAll),
        ("switch", ClientsRequest::BackgroundLowPower(true)),
    ] {
        let at = control(&h, name);
        press_at(&mut h, &state, at);
        assert_eq!(
            std::mem::take(&mut h.ui.windows.clients_requests),
            [want],
            "{name}"
        );
    }
    let monitor = control(&h, "Client Monitor");
    press_at(&mut h, &state, monitor);
    assert!(h.ui.windows.is_open(WindowId::ClientMonitor));
    assert!(h.ui.windows.clients_requests.is_empty());
}

#[test]
fn with_the_switch_on_it_is_ticked_and_turns_it_off() {
    let state = in_world();
    let mut view = four();
    view.background_low_power = true;
    let mut h = opened(&state, Some(view));
    let at = control(&h, "switch");
    press_at(&mut h, &state, at);
    assert_eq!(
        std::mem::take(&mut h.ui.windows.clients_requests),
        [ClientsRequest::BackgroundLowPower(false)]
    );
}

#[test]
fn every_line_of_the_clients_window_follows_the_text_rules() {
    let h = opened(&in_world(), Some(four()));
    let mut all = h.ui.windows.clients_drawn.texts.clone();
    all.push(pyreal_horizon::ui::panels::automation::CLIENTS_TIP.to_owned());
    all.push(clients_window::WAITING.to_owned());
    // A figure reads as a figure ("31%", "1.4 GB"), as the mockup shows it; names, notes and
    // buttons name no unit.
    let figure = |l: &str| l.ends_with('%') || l.ends_with(" MB") || l.ends_with(" GB");
    for line in all.iter().filter(|l| !figure(l)) {
        assert!(breaks_text_rules(line).is_none(), "{line:?}");
    }
}
