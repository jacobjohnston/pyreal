//! Settings' Reset Layout: it asks first, saying all it will do, and then docks the popped-out
//! windows, closes all windows, gives them their default places and sizes, and resets the HUD.

use std::sync::Arc;

use pyreal_client_contract::UiRequest;
use pyreal_horizon::chat_tabs::place_key;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::layout::{HudLayout, Placement};
use pyreal_horizon::ui::panels::options::{tab, RESET_LAYOUT_CAPTION};
use pyreal_horizon::ui::panels::{places, WindowId};
use pyreal_horizon::ui::HorizonUi;
use pyreal_plugin_ui::Input;

use super::popout::{hosted_frame, popped};
use crate::Harness;

/// A character with a full pack, no vendor by.
fn carrying() -> GameState {
    GameState {
        shop: None,
        ..super::sizes::carrying()
    }
}

/// Settings open on its Interface page at `scale`, where windows pop out or do not.
pub(crate) fn interface_page(popouts: bool, scale: f32) -> (Harness, GameState) {
    let state = carrying();
    let options = HorizonOptions {
        rynthsuite: true,
        allow_popouts: true,
        scale: Some(scale),
        ..HorizonOptions::default()
    };
    let h = opened(options, popouts, None, &state);
    (h, state)
}

fn opened(
    options: HorizonOptions,
    popouts: bool,
    dir: Option<&std::path::Path>,
    state: &GameState,
) -> Harness {
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(super::sized_pages::art()), options),
        list: Default::default(),
        input: Default::default(),
        screen: (1920.0, 1080.0),
    };
    h.ui.popouts_offered = popouts;
    h.ui.hud.settings_dir = dir.map(Into::into);
    h.frame(state);
    for id in WindowId::ALL {
        h.ui.windows.close(id);
    }
    h.ui.windows.options_page.tab = tab::INTERFACE;
    h.ui.windows.open(WindowId::Options, -1.0);
    h.frame(state);
    h.frame(state);
    h
}

/// Where Reset Layout stands.
pub(crate) fn button(h: &Harness) -> Rect {
    let page = &h.ui.windows.options_page;
    page.control(RESET_LAYOUT_CAPTION).expect("Reset Layout")
}

/// Press Reset Layout, with what each frame asks for.
fn press_reset(h: &mut Harness, state: &GameState) {
    let r = button(h);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    hosted_frame(h, state);
    h.press();
    hosted_frame(h, state);
    h.release();
    hosted_frame(h, state);
}

fn answer(h: &mut Harness, state: &GameState, key: usize) -> Vec<(String, String)> {
    h.input.keys.push(key);
    let mut settings = hosted_frame(h, state).settings;
    for _ in 0..4 {
        settings.extend(hosted_frame(h, state).settings);
    }
    settings
}

type Sizes = Vec<Option<(i32, i32)>>;

/// What the layout is: the windows popped out, the sizes kept of three windows and of a RynthSuite
/// one, and the HUD's placements.
fn layout(h: &Harness) -> (usize, Sizes, usize, usize) {
    let w = &h.ui.windows;
    let sizes = [WindowId::Journal, WindowId::Map, WindowId::Inventory];
    let mut sizes: Vec<_> = sizes.iter().map(|id| w.sizes.kept(*id)).collect();
    sizes.push(w.rynthai.state.prefs.sort);
    let hud = &h.ui.hud.layout;
    let popped = w.popped_list().len();
    (popped, sizes, hud.placements.len(), hud.on_top.len())
}

#[test]
fn reset_layout_asks_and_then_puts_everything_back_and_keeps_it() {
    let dir = std::env::temp_dir().join(format!("pyreal-reset-layout-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder of the test's own");
    let state = carrying();
    let mut options = HorizonOptions {
        allow_popouts: true,
        scale: Some(1.0),
        spell_rows: 3,
        action_rows: 2,
        ..HorizonOptions::default()
    };
    let chat = options.chat.move_to(2, None).expect("a window");
    options.chat.place_mut(chat).at = Some((1300.0, 600.0));
    let mut h = opened(options, true, Some(&dir), &state);
    for _ in 0..3 {
        hosted_frame(&mut h, &state);
    }
    let file = dir.join("hud.txt");
    h.ui.hud.layout = HudLayout::load(file.clone());
    let moved = Placement {
        dx: -40.0,
        dy: 30.0,
        scale: 1.5,
    };
    h.ui.hud.layout.placements.insert("minimap".into(), moved);
    h.ui.hud.layout.set_on_top("minimap", true);
    h.ui.hud.layout.save().expect("kept");
    for (id, size) in [
        (WindowId::Journal, (900.0, 700.0)),
        (WindowId::Map, (900.0, 600.0)),
        (WindowId::Inventory, (600.0, 700.0)),
    ] {
        h.ui.windows.sizes.give(id, Some(size));
        h.ui.windows.open(id, -1.0);
        let mut moved = h.ui.windows.state(id);
        moved.pos = Some((333.0, 222.0));
        h.ui.windows.set_state(id, moved);
    }
    h.ui.windows.rynthai.state.prefs.at = Some((40, 50));
    h.ui.windows.rynthai.state.prefs.sort = Some((900, 700));
    popped(&mut h, &state, WindowId::Journal);
    popped(&mut h, &state, WindowId::Inventory);
    // Settings on top again, for the press.
    h.ui.windows.open(WindowId::Options, -1.0);
    hosted_frame(&mut h, &state);

    let windows = dir.join(places::file_name(&state.address, &state.name));
    h.ui.windows.keep_places_now();
    let kept = std::fs::read_to_string(&windows).expect("the windows' file");
    assert_eq!(kept.matches("size\t").count(), 3, "{kept}");

    // Nothing changes while it asks, or for Cancel.
    let before = layout(&h);
    assert_eq!((before.0, before.2, before.3), (2, 1, 1));
    press_reset(&mut h, &state);
    assert!(h.ui.windows.questions_open(), "it asks first");
    assert_eq!(layout(&h), before);
    assert_eq!(answer(&mut h, &state, vk::ESCAPE), Vec::new());
    assert!(!h.ui.windows.questions_open());
    assert_eq!(layout(&h), before);

    press_reset(&mut h, &state);
    let settings = answer(&mut h, &state, vk::ENTER);
    assert!(!h.ui.windows.questions_open());
    assert_eq!(layout(&h), (0, vec![None; 4], 0, 0));
    for (key, value) in [
        ("spell-rows".to_owned(), "1"),
        ("action-rows".to_owned(), "1"),
        (place_key(chat, "at"), ""),
        (place_key(chat, "size"), ""),
    ] {
        assert!(settings.contains(&(key.clone(), value.into())), "{key}");
    }
    // All windows are closed, and open in the game's window at their default place and size.
    assert!(!h.ui.windows.any_open());
    assert!(h.ui.windows.popout_places.is_empty());
    for id in [WindowId::Journal, WindowId::Inventory] {
        h.ui.windows.open(id, -1.0);
        h.frame(&state);
        let r = super::sized_pages::window(&h, id);
        let ((w, tall), (x, y)) = id.geometry();
        let off = [r.x - x, r.y - y, r.w - w, r.h - tall];
        assert!(off.iter().all(|d| d.abs() < 1.0), "{id:?} at {r:?}");
        h.ui.windows.close(id);
    }
    h.frame(&state);
    // Kept: there is nothing to save, discard or read back.
    assert!(!h.ui.hud.layout_unsaved() && !h.ui.windows.sizes.unsaved());
    let kept = std::fs::read_to_string(&file).expect("the HUD's file");
    assert_eq!(kept, "version 2\n");
    h.ui.windows.keep_places_now();
    let kept = std::fs::read_to_string(&windows).expect("the windows' file");
    assert!(!kept.contains("size\t") && !kept.contains("open"), "{kept}");
    assert!(!kept.contains("333"), "{kept}");
    assert_eq!(h.ui.windows.rynthai.state.prefs.at, None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reset_layout_docks_and_closes_a_popped_out_settings() {
    let (mut h, state) = interface_page(true, 1.0);
    popped(&mut h, &state, WindowId::Options);
    assert_eq!(h.ui.windows.popped_list().len(), 1);
    h.ui.windows.options_page.layout_reset_asked = true;
    hosted_frame(&mut h, &state);
    answer(&mut h, &state, vk::ENTER);
    assert!(h.ui.windows.popped_list().is_empty());
    assert!(!h.ui.windows.is_open(WindowId::Options));
    assert!(h.ui.windows.plugins.places_forgotten, "the plugins' too");
}

#[test]
fn reset_layout_saves_over_an_open_hud_layout() {
    let (mut h, state) = interface_page(false, 1.0);
    h.ui.windows.open(WindowId::Layout, -1.0);
    h.frame(&state);
    let moved = Placement {
        dx: 50.0,
        ..Placement::default()
    };
    h.ui.hud.layout.placements.insert("minimap".into(), moved);
    h.ui.windows.options_page.layout_reset_asked = true;
    h.frame(&state);
    answer(&mut h, &state, vk::ENTER);
    assert!(h.ui.hud.layout.placements.is_empty());
    h.ui.windows.close(WindowId::Layout);
    h.frame(&state);
    assert!(h.ui.hud.layout.placements.is_empty(), "closing keeps it");
}

#[test]
fn reset_layout_is_on_the_interface_page_alone_and_waits_for_a_character() {
    let (mut h, state) = interface_page(false, 1.0);
    let reset = button(&h);
    let defaults = h.ui.windows.options_page.control("Defaults");
    assert!(defaults.is_some_and(|d| d.right() < reset.x), "beside it");
    for tab in [tab::GRAPHICS, tab::SOUND] {
        h.ui.windows.options_page.tab = tab;
        h.frame(&state);
        let page = &h.ui.windows.options_page;
        assert!(page.control(RESET_LAYOUT_CAPTION).is_none());
    }
    h.ui.windows.options_page.tab = tab::INTERFACE;
    // Opened from the list of worlds, before a character is in one.
    let out = GameState::default();
    h.frame(&out);
    h.ui.windows.open(WindowId::Options, -1.0);
    h.frame(&out);
    press_reset(&mut h, &out);
    assert!(!h.ui.windows.questions_open());
}

/// A shop and a plugin's window are closed as by the player: the world hears that the shop was
/// left, and the plugin that its window was closed.
#[test]
fn reset_layout_closes_the_shop_and_a_plugin_s_window_as_the_player_does() {
    let (mut h, _) = interface_page(false, 1.0);
    let state = super::sizes::carrying();
    h.ui.windows.plugins.frame = super::plugins::plugin(true);
    h.frame(&state);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Vendor));
    let _ = h.ui.windows.plugins.take_inputs();
    h.ui.windows.options_page.layout_reset_asked = true;
    h.frame(&state);
    h.input.keys.push(vk::ENTER);
    let mut out = h.frame(&state);
    out.requests.extend(h.frame(&state).requests);
    assert!(!h.ui.windows.is_open(WindowId::Vendor));
    let left = |r: &UiRequest| matches!(r, UiRequest::VendorClose);
    assert!(out.requests.iter().any(left));
    let closed = |i: &Input| matches!(i, Input::Close { .. });
    assert!(h.ui.windows.plugins.take_inputs().iter().any(closed));
}
