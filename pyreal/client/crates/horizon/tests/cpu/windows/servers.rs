//! The custom servers' window: offered, opened by its key and listed in Settings only on its own
//! server, with an Overview and a Server page from what the server's module says of it.

use pyreal_client_contract::actions::pyreal::TOGGLE_DREAMWEAVE;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::servers::{self, Page};
use pyreal_horizon::ui::panels::WindowId;

use crate::Harness;

fn on(server: Option<&str>) -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "server.example:9000".into(),
        server_id: server.map(Into::into),
        ..GameState::default()
    }
}

fn press_key(h: &mut Harness, state: &GameState) {
    h.input.actions.push(TOGGLE_DREAMWEAVE.0);
    h.frame(state);
}

/// In the world on `server` with its window open.
fn open_on(server: &str) -> (Harness, GameState) {
    let state = on(Some(server));
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Server, 0.0);
    h.frame(&state);
    (h, state)
}

#[test]
fn each_server_s_window_has_an_overview_and_a_server_page_and_asks_nothing_twice() {
    for about in servers::all() {
        let state = on(Some(about.id));
        let mut h = Harness::with_built_in_art();
        h.frame(&state);
        assert!(h.ui.windows.offers(WindowId::Server), "{}", about.id);
        assert!(!h.ui.windows.offers(WindowId::DreamWeave));
        press_key(&mut h, &state);
        assert!(h.ui.windows.is_open(WindowId::Server), "{}", about.id);
        assert!(!h.ui.windows.is_open(WindowId::DreamWeave));
        for page in [Page::Overview, Page::Server] {
            h.ui.windows.server_window.page = page;
            let mut said = Vec::new();
            for _ in 0..200 {
                let out = h.frame(&state);
                assert!(out.chat.is_empty(), "nothing in the player's name");
                said.extend(out.requests.into_iter().filter_map(|r| match r {
                    UiRequest::ChatLine { text, .. } => Some(text),
                    _ => None,
                }));
            }
            // The Overview may read what its cards show, each once.
            let reads = about.asks.iter().flat_map(|a| a.commands);
            let mut reads: Vec<&str> = reads.copied().collect();
            for line in said {
                assert_eq!(page, Page::Overview, "{line}");
                let at = reads.iter().position(|r| *r == line);
                reads.remove(at.unwrap_or_else(|| panic!("asked {line} again")));
            }
            let tabs = &h.ui.windows.server_window.tabs_drawn;
            assert_eq!(tabs.first(), Some(&"Overview"));
            assert_eq!(tabs.last(), Some(&"Server"));
        }
        let window = &h.ui.windows.server_window;
        assert_eq!(window.name(), Some(about.name));
        assert_eq!(window.commands.is_empty(), about.commands.is_empty());
        press_key(&mut h, &state);
        assert!(!h.ui.windows.is_open(WindowId::Server), "shut by its key");
    }
}

#[test]
fn the_window_is_offered_on_no_other_server_and_shuts_when_its_own_is_left() {
    for server in [None, Some("dreamweave"), Some("levistras")] {
        let state = on(server);
        let mut h = Harness::with_built_in_art();
        h.frame(&state);
        h.frame(&state);
        assert!(!h.ui.windows.offers(WindowId::Server), "{server:?}");
        press_key(&mut h, &state);
        assert!(!h.ui.windows.is_open(WindowId::Server), "{server:?}");
        let menu = h.ui.hud.shown_menu();
        assert!(!menu.iter().any(|(l, _)| l == "Server"), "{server:?}");
    }
    let (mut h, _) = open_on("conquest");
    assert!(h.ui.windows.is_open(WindowId::Server));
    h.frame(&on(None));
    h.frame(&on(None));
    assert!(!h.ui.windows.is_open(WindowId::Server));
    assert!(h.ui.windows.server_window.commands.is_empty());
}

#[test]
fn a_server_s_show_switch_shuts_its_own_window_and_no_other() {
    let state = on(Some("conquest"));
    let options = HorizonOptions::parse("server-window-conquest=false\n");
    assert!(options
        .to_text()
        .contains("server-window-conquest=false\nserver-window-hollowtide=true\n"));
    let mut h = Harness::with_built_in_art();
    h.ui.options = options;
    h.frame(&state);
    h.frame(&state);
    assert!(!h.ui.windows.offers(WindowId::Server));
    assert!(!h.ui.windows.server_shown(&state));
    let other = on(Some("hollowtide"));
    h.frame(&other);
    h.frame(&other);
    assert!(h.ui.windows.offers(WindowId::Server));
}

#[test]
fn the_key_page_names_the_server_s_key_after_the_server() {
    use pyreal_horizon::ui::game::{KeyBindingsView, KeyRow};
    let named = |server| {
        let mut keys = KeyBindingsView {
            rows: vec![KeyRow {
                map: 0,
                action: TOGGLE_DREAMWEAVE.0,
                group: 0,
                caption: "DreamWeave".into(),
                keys: vec![],
                changed: false,
            }],
            ..KeyBindingsView::default()
        };
        pyreal_horizon::ui::hud::name_server_key(&mut keys, server);
        keys.rows[0].caption.clone()
    };
    assert_eq!(named(None), "DreamWeave");
    assert_eq!(named(Some("Hollowtide")), "Hollowtide");
}

/// The chat line suggests the commands of the server the session is on.
#[test]
fn the_chat_line_suggests_the_server_s_own_commands() {
    let (mut h, state) = open_on("hollowtide");
    h.frame(&state);
    let listed = |h: &Harness, name: &str| {
        let list = &h.ui.hud.log.server_commands;
        list.iter().any(|c| c.name == name)
    };
    assert!(listed(&h, "worldboss") && !listed(&h, "town-owners"));
    let elsewhere = on(Some("jawntide"));
    h.frame(&elsewhere);
    h.frame(&elsewhere);
    assert!(listed(&h, "town-owners") && !listed(&h, "worldboss"));
}
