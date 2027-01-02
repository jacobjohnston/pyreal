//! Panels popped out into windows of their own: docked until the player pops one out with the pip
//! on its title bar, where the window host offers such windows; drawn on its own window with a
//! Dock pip there instead, with its own pointer, keys and drags; its ways back and its closing; and
//! what is kept of it.

use pyreal_client_contract::view::DropTarget;
use pyreal_client_contract::window::PopoutEvent;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Item};
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::kit::{Drop, TITLE_BAR};
use pyreal_horizon::ui::panels::popout::{self, saved, Host, Pane};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;
use pyreal_primitives::ObjectId;

use crate::Harness;

const ADDRESS: &str = "127.0.0.1:9000";
const ME: ObjectId = ObjectId(0x5000_0001);
const SWORD: ObjectId = ObjectId(0x8000_0301);
const HELM: ObjectId = ObjectId(0x8000_0302);

/// Where the game window's client area is on the desktop, and the first popped-out window's.
const GAME_AT: (i32, i32) = (100, 100);
const PANE_AT: (i32, i32) = (4000, 100);

fn carried(id: ObjectId, name: &str) -> Item {
    Item {
        id,
        name: name.into(),
        stack: Some(1),
        ..Item::default()
    }
}

pub(crate) fn in_world() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Aldric".into(),
        address: ADDRESS.into(),
        world: Some("Leafcull".into()),
        player_id: Some(ME),
        pack: vec![
            carried(SWORD, "Ivory Long Sword"),
            carried(HELM, "Bronze Helm"),
        ],
        ..GameState::default()
    }
}

/// The Settings window open in the world, on a host that offers popped-out windows or does not.
pub(crate) fn settings_open(offered: bool) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.popouts_offered = offered;
    let state = in_world();
    h.frame(&state);
    h.ui.windows.open(WindowId::Options, h.ui.time - 1.0);
    h.frame(&state);
    h.frame(&state);
    h
}

/// A frame with each popped-out panel's window as the interface asked for it, side by side to the
/// right of the game's.
pub(crate) fn hosted_frame(h: &mut Harness, state: &GameState) -> Outcome {
    hosted_frame_of(h, state, 1.0 / 60.0)
}

/// [`hosted_frame`], the windows on a screen between `edges`.
fn hosted_frame_on(h: &mut Harness, state: &GameState, edges: Option<(i32, i32)>) -> Outcome {
    hosted(h, state, 1.0 / 60.0, edges)
}

/// [`hosted_frame`], `dt` seconds long.
pub(crate) fn hosted_frame_of(h: &mut Harness, state: &GameState, dt: f64) -> Outcome {
    hosted(h, state, dt, None)
}

fn hosted(h: &mut Harness, state: &GameState, dt: f64, screen: Option<(i32, i32)>) -> Outcome {
    h.ui.panes.game_origin = Some(GAME_AT);
    let mut left = PANE_AT.0;
    for pane in h.ui.panes.by_id.values_mut() {
        pane.host = Some(Host {
            size: pane.size,
            pixels_per_unit: 1.0,
            origin: Some((left, PANE_AT.1)),
            screen,
            in_front: true,
        });
        left += 2000;
    }
    let out = h.ui.frame(&mut h.list, h.screen, dt, state, &mut h.input);
    h.input.next_frame();
    out
}

/// Panel `id` popped out and its window drawn.
pub(crate) fn popped(h: &mut Harness, state: &GameState, id: WindowId) {
    h.ui.windows.open(id, h.ui.time - 1.0);
    h.ui.windows.pop_out(id);
    // One drawn for the first time there takes its own size a frame later.
    for _ in 0..4 {
        hosted_frame(h, state);
    }
}

pub(crate) fn pane(h: &mut Harness, id: WindowId) -> &mut Pane {
    h.ui.panes.by_id.get_mut(&id).expect("popped out")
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

fn moved(x: f32, y: f32) -> PopoutEvent {
    PopoutEvent::PointerMoved {
        x: f64::from(x),
        y: f64::from(y),
    }
}

const fn left(pressed: bool) -> PopoutEvent {
    PopoutEvent::Button { button: 0, pressed }
}

pub(crate) fn pane_events(
    h: &mut Harness,
    state: &GameState,
    id: WindowId,
    events: &[PopoutEvent],
) {
    for event in events {
        assert!(!pane(h, id).event(*event, 1000));
        hosted_frame(h, state);
    }
}

pub(crate) fn pane_press(h: &mut Harness, state: &GameState, id: WindowId, r: Rect) {
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    pane_events(h, state, id, &[moved(x, y), left(true), left(false)]);
}

fn placed(h: &Harness, id: WindowId) -> Option<Rect> {
    let k = h.ui.layout_scale(h.screen);
    h.ui.windows
        .rects(k)
        .into_iter()
        .find(|(w, _)| *w == id)
        .map(|(_, r)| r)
}

fn control(h: &Harness, name: &str) -> Rect {
    h.ui.windows
        .options_page
        .control(name)
        .unwrap_or_else(|| panic!("no {name:?}"))
}

/// A folder of the test's own, empty, under the system's temporary folder.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pyreal-popout-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder of the test's own");
    dir
}

/// A session of `state`'s character with its files under `dir`, a few frames in.
fn session(dir: &std::path::Path, offered: bool, state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.popouts_offered = offered;
    h.ui.hud.settings_dir = Some(dir.to_owned());
    for _ in 0..4 {
        hosted_frame(&mut h, state);
    }
    h
}

fn kept_file(dir: &std::path::Path) -> std::path::PathBuf {
    dir.join(saved::file_name(ADDRESS, "Aldric"))
}

#[test]
fn every_window_but_the_layout_pops_out_under_a_name_of_its_own() {
    let mut names = std::collections::BTreeSet::new();
    for id in WindowId::ALL {
        let name = popout::kept_name(id);
        let stays = id == WindowId::Layout;
        assert_eq!(name.is_none(), stays, "{id:?}");
        if let Some(name) = name {
            assert!(names.insert(name), "{name} twice");
            let n = popout::host_id(id).expect("a window of the host's");
            assert_eq!(popout::panel_of(n), Some(id));
        }
    }
    assert_eq!(popout::kept_name(WindowId::Plugin(3)), None);
    assert_eq!(popout::host_id(WindowId::Layout), None);
    assert_eq!(popout::panel_of(u32::MAX), None);
}

#[test]
fn each_panel_draws_on_a_window_of_its_own_with_dock_on_its_title_bar() {
    let state = in_world();
    let mut drawn = 0;
    for id in WindowId::ALL {
        if popout::kept_name(id).is_none() {
            continue;
        }
        let mut h = Harness::with_built_in_art();
        h.ui.popouts_offered = true;
        h.frame(&state);
        popped(&mut h, &state, id);
        // One the game has nothing to show in closes itself, docked or not.
        if !h.ui.windows.is_open(id) {
            assert!(!h.ui.panes.by_id.contains_key(&id), "{id:?}");
            continue;
        }
        assert!(placed(&h, id).is_none(), "{id:?} is not the game window's");
        // The dashboard's is a chip on its header.
        let dock = if id == WindowId::RynthAi {
            dash_control(&h, "dock")
        } else {
            h.ui.windows.popout_buttons[&id]
        };
        let (bar, _) = title_bar(&mut h, id);
        assert!(
            dock.bottom() <= bar + 0.5,
            "{id:?}: Dock {dock:?} under the title bar {bar}"
        );
        let p = pane(&mut h, id);
        let (w, ht) = p.size;
        assert!(!p.list.quads.is_empty(), "{id:?}");
        assert!(p.title.ends_with("Pyreal"), "{}", p.title);
        #[allow(clippy::cast_precision_loss)]
        let all = Rect::new(0.0, 0.0, w as f32, ht as f32);
        assert!(
            all.contains(dock.x, dock.y) && all.contains(dock.right() - 1.0, dock.bottom() - 1.0),
            "{id:?}: Dock {dock:?} in {all:?}"
        );
        drawn += 1;
    }
    assert!(drawn >= 15, "only {drawn} panels stayed open to be drawn");
}

#[test]
fn every_window_starts_docked_and_nothing_is_kept_until_one_is_popped_out() {
    let dir = scratch("first-run");
    let state = in_world();
    let mut h = session(&dir, true, &state);
    for id in [WindowId::Inventory, WindowId::Map, WindowId::Options] {
        h.ui.windows.open(id, h.ui.time);
    }
    for _ in 0..90 {
        hosted_frame(&mut h, &state);
    }
    h.ui.windows.keep_popouts_now();
    assert!(h.ui.popped_out().is_empty() && h.ui.panes.by_id.is_empty());
    assert!(placed(&h, WindowId::Inventory).is_some());
    assert!(!kept_file(&dir).exists(), "nothing to keep");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_garbled_file_leaves_every_panel_docked() {
    let dir = scratch("garbled");
    std::fs::write(
        kept_file(&dir),
        b"\x00\x01\xff not a window\nwindow\tinventory\nwindow\tmap\tmaybe\topen\n",
    )
    .expect("written");
    let state = in_world();
    let mut h = session(&dir, true, &state);
    assert!(h.ui.popped_out().is_empty());
    assert!(h.ui.windows.popped.is_empty());
    h.ui.windows.open(WindowId::Inventory, h.ui.time);
    h.frame(&state);
    assert!(placed(&h, WindowId::Inventory).is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_is_popped_out_and_where_comes_back_with_the_character() {
    let dir = scratch("comes-back");
    let state = in_world();
    let mut h = session(&dir, true, &state);
    popped(&mut h, &state, WindowId::Inventory);
    popped(&mut h, &state, WindowId::Map);
    h.ui.windows
        .popout_places
        .insert(WindowId::Inventory, (-1500, 40));
    h.ui.windows.close(WindowId::Map);
    hosted_frame(&mut h, &state);
    h.ui.windows.keep_popouts_now();

    let mut h = session(&dir, true, &state);
    assert_eq!(h.ui.popped_out(), [WindowId::Inventory]);
    assert_eq!(
        h.ui.windows.popout_places.get(&WindowId::Inventory),
        Some(&(-1500, 40))
    );
    // Shut when it was left, it stays shut, and opens in its own window.
    assert!(!h.ui.windows.is_open(WindowId::Map));
    h.ui.windows.open(WindowId::Map, h.ui.time);
    hosted_frame(&mut h, &state);
    assert!(h.ui.popped_out().contains(&WindowId::Map));

    // Another character has every panel docked.
    let other = GameState {
        name: "Brea".into(),
        ..in_world()
    };
    hosted_frame(&mut h, &other);
    hosted_frame(&mut h, &other);
    assert!(h.ui.popped_out().is_empty() && h.ui.windows.popped.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_the_game_opens_is_not_opened_again_from_the_file() {
    let dir = scratch("game-opened");
    std::fs::write(
        kept_file(&dir),
        "window\tloot\tout\topen\nwindow\tshop\tout\topen\nwindow\tjournal\tout\topen\n",
    )
    .expect("written");
    let state = in_world();
    let h = session(&dir, true, &state);
    assert_eq!(h.ui.popped_out(), [WindowId::Journal]);
    assert!(!h.ui.windows.is_open(WindowId::Loot) && !h.ui.windows.is_open(WindowId::Vendor));
    assert!(
        h.ui.windows.popped.contains(&WindowId::Loot),
        "out when next opened"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_host_with_no_windows_to_give_docks_everything_and_leaves_the_file_as_it_found_it() {
    let dir = scratch("not-offered");
    let text = "window\tinventory\tout\topen\t10\t20\nwindow\tclients\tout\tshut\n";
    std::fs::write(kept_file(&dir), text).expect("written");
    let state = in_world();
    let mut h = session(&dir, false, &state);
    assert!(h.ui.popped_out().is_empty());
    assert!(!h.ui.windows.is_open(WindowId::Inventory), "nothing opened");
    h.ui.windows.open(WindowId::Inventory, h.ui.time - 1.0);
    h.ui.windows.pop_out(WindowId::Inventory);
    for _ in 0..90 {
        h.frame(&state);
    }
    h.ui.windows.keep_popouts_now();
    assert!(placed(&h, WindowId::Inventory).is_some(), "docked");
    assert!(h.ui.panes.by_id.is_empty());
    assert!(h.ui.windows.popout_buttons.is_empty(), "no pip");
    assert_eq!(
        std::fs::read_to_string(kept_file(&dir)).expect("there"),
        text
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_pip_takes_the_panel_from_the_game_s_window_and_its_escape() {
    let state = in_world();
    let docked = settings_open(false);
    let mut h = settings_open(true);
    let pip = h.ui.windows.popout_buttons[&WindowId::Options];
    let frame = placed(&h, WindowId::Options).expect("the window");
    assert_eq!(
        Some(frame),
        placed(&docked, WindowId::Options),
        "the pip takes no room"
    );
    assert!(
        frame.contains(pip.x, pip.y) && frame.contains(pip.right() - 1.0, pip.bottom() - 1.0),
        "on its title bar"
    );
    press_at(&mut h, &state, pip);
    assert_eq!(h.ui.popped_out(), [WindowId::Options]);
    assert!(h.ui.windows.is_open(WindowId::Options), "open still");
    assert!(placed(&h, WindowId::Options).is_none());
    assert!(!h.ui.windows.any_open(), "nothing over the game's window");
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Options), "Escape is not its");
}

#[test]
fn a_popped_out_panel_takes_its_own_pointer_and_dock_puts_it_back_where_it_stood() {
    let state = in_world();
    let id = WindowId::Options;
    let mut h = settings_open(true);
    let stood = placed(&h, id).expect("the window");
    popped(&mut h, &state, id);
    let chat = control(&h, "Chat");
    let dock = h.ui.windows.popout_buttons[&id];
    assert!(
        dock.bottom() <= chat.y,
        "Dock {dock:?} on the title bar, over {chat:?}"
    );
    // The same place on the game's window is not the panel's.
    press_at(&mut h, &state, chat);
    assert_eq!(h.ui.windows.options_page.tab, 0);
    h.move_to(0.0, 0.0);
    hosted_frame(&mut h, &state);
    pane_press(&mut h, &state, id, chat);
    assert_eq!(
        h.ui.windows.options_page.tab,
        pyreal_horizon::ui::panels::options::tab::CHAT
    );
    let dock = h.ui.windows.popout_buttons[&id];
    pane_press(&mut h, &state, id, dock);
    assert!(h.ui.popped_out().is_empty() && h.ui.panes.by_id.is_empty());
    h.frame(&state);
    let back = placed(&h, id).expect("back in the game's window");
    assert!((back.x - stood.x).abs() < 0.5 && (back.y - stood.y).abs() < 0.5);
}

#[test]
fn a_rynthsuite_window_popped_out_docks_from_a_chip_on_its_title_bar() {
    let state = in_world();
    let id = WindowId::RynthSettings;
    let mut h = Harness::with_built_in_art();
    h.ui.popouts_offered = true;
    h.frame(&state);
    popped(&mut h, &state, id);
    let dock = h.ui.windows.popout_buttons[&id];
    // A square chip, where its Pop Out chip stood.
    assert!((dock.w - dock.h).abs() < 0.5, "{dock:?}");
    let (bar, _) = title_bar(&mut h, id);
    assert!(
        dock.bottom() <= bar + 0.5,
        "Dock {dock:?} under the title bar {bar}"
    );
    pane_press(&mut h, &state, id, dock);
    assert!(h.ui.popped_out().is_empty(), "docked");
}

/// The height of popped-out panel `id`'s title bar and the width of its window, in its pixels.
fn title_bar(h: &mut Harness, id: WindowId) -> (f32, f32) {
    let bar = TITLE_BAR * h.ui.layout_scale(h.screen);
    #[allow(clippy::cast_precision_loss)]
    let wide = pane(h, id).size.0 as f32;
    (bar, wide)
}

#[test]
fn closing_a_popped_out_panel_closes_it_and_opened_again_it_is_out_where_it_was() {
    let state = in_world();
    let id = WindowId::Options;
    let n = popout::host_id(id).expect("poppable");
    let mut h = settings_open(true);
    popped(&mut h, &state, id);
    h.ui.windows.popout_places.insert(id, (2000, 300));
    for by_its_button in [false, true] {
        if by_its_button {
            let (bar, wide) = title_bar(&mut h, id);
            let close = (wide - bar / 2.0, bar / 2.0);
            pane_events(&mut h, &state, id, &[moved(close.0, close.1)]);
            assert!(!pane(&mut h, id).event(left(true), 1000));
            hosted_frame(&mut h, &state);
        } else {
            // The system's own way of closing it.
            h.ui.popout_heard(n, PopoutEvent::CloseRequested, 0);
        }
        hosted_frame(&mut h, &state);
        assert!(!h.ui.windows.is_open(id), "closed {by_its_button}");
        assert!(h.ui.popped_out().is_empty() && h.ui.panes.by_id.is_empty());
        assert!(placed(&h, id).is_none(), "not docked");

        h.ui.windows.toggle(id, h.ui.time);
        hosted_frame(&mut h, &state);
        hosted_frame(&mut h, &state);
        assert_eq!(h.ui.popped_out(), [id], "out again {by_its_button}");
        assert!(placed(&h, id).is_none());
        assert_eq!(h.ui.windows.popout_places.get(&id), Some(&(2000, 300)));
    }
    // At character select there are none.
    let lobby = GameState {
        in_world: false,
        ..in_world()
    };
    h.frame(&lobby);
    assert!(h.ui.popped_out().is_empty() && h.ui.panes.by_id.is_empty());
}

#[test]
fn a_window_the_system_will_not_make_puts_its_panel_back_in_the_game_s() {
    let state = in_world();
    let id = WindowId::Options;
    let mut h = settings_open(true);
    h.ui.windows.pop_out(id);
    h.frame(&state);
    h.ui.popout_heard(
        popout::host_id(id).expect("poppable"),
        PopoutEvent::Refused,
        0,
    );
    h.frame(&state);
    assert!(h.ui.popped_out().is_empty() && h.ui.panes.by_id.is_empty());
    assert!(placed(&h, id).is_some(), "docked, open");
}

#[test]
fn pulling_a_popped_out_window_by_its_title_bar_asks_for_it_to_be_moved() {
    let state = in_world();
    let id = WindowId::Options;
    let mut h = settings_open(true);
    popped(&mut h, &state, id);
    let (bar, wide) = title_bar(&mut h, id);
    let (x, y) = (wide / 2.0, bar / 2.0);
    pane_events(&mut h, &state, id, &[moved(x, y), left(true)]);
    assert!(!pane(&mut h, id).moving, "a press alone");
    pane_events(&mut h, &state, id, &[moved(x + 1.0, y)]);
    assert!(!pane(&mut h, id).moving, "hardly moved");
    pane_events(&mut h, &state, id, &[moved(x + 30.0, y + 10.0)]);
    assert!(pane(&mut h, id).moving, "pulled");
    hosted_frame(&mut h, &state);
    assert!(!pane(&mut h, id).moving, "asked once");
    pane_events(&mut h, &state, id, &[left(false)]);
    // Let go before the pull, or taken hold of under the bar, it stays.
    pane_events(
        &mut h,
        &state,
        id,
        &[moved(x, y), left(true), left(false), moved(x + 40.0, y)],
    );
    assert!(!pane(&mut h, id).moving, "a click");
    pane_events(
        &mut h,
        &state,
        id,
        &[moved(x, bar * 1.5), left(true), moved(x + 40.0, bar * 1.5)],
    );
    assert!(!pane(&mut h, id).moving, "under the bar");
    assert!(h.ui.windows.is_open(id) && h.ui.popped_out() == [id]);
}

#[test]
fn escape_in_a_popped_out_window_closes_its_panel_and_other_keys_stay_the_game_s() {
    let state = in_world();
    let id = WindowId::Options;
    let mut h = settings_open(true);
    popped(&mut h, &state, id);
    assert!(
        h.ui.panes.takes_key(vk::ESCAPE, false).is_none(),
        "not active"
    );
    pane_events(&mut h, &state, id, &[PopoutEvent::Focused]);
    assert!(h.ui.panes.takes_key(0x57, false).is_none(), "W walks");
    let to = h.ui.panes.takes_key(vk::ESCAPE, false).expect("its own");
    to.input.keys.push(vk::ESCAPE);
    hosted_frame(&mut h, &state);
    assert!(!h.ui.windows.is_open(id));
}

/// Escape typed in popped-out panel `id`'s window, which is the active one.
fn pane_escape(h: &mut Harness, state: &GameState, id: WindowId) {
    pane_events(h, state, id, &[PopoutEvent::Focused]);
    let to = h.ui.panes.takes_key(vk::ESCAPE, false).expect("its own");
    to.input.keys.push(vk::ESCAPE);
    hosted_frame(h, state);
}

#[test]
fn escape_in_a_popped_out_window_leaves_its_page_or_question_before_it_closes() {
    use pyreal_horizon::ui::panels::monster_rules::{Page, Who};
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.ui.popouts_offered = true;
    h.frame(&state);
    let id = WindowId::Monsters;
    popped(&mut h, &state, id);
    h.ui.windows.monster_rules.page = Page::Detail(Who::Anything);
    pane_escape(&mut h, &state, id);
    assert_eq!(h.ui.windows.monster_rules.page, Page::List);
    assert!(h.ui.windows.is_open(id), "the page went first");
    pane_escape(&mut h, &state, id);
    assert!(!h.ui.windows.is_open(id));
    // The Map's Create Route question closes before the Map.
    let id = WindowId::Map;
    popped(&mut h, &state, id);
    h.ui.windows.map_view.route_ask = Some(((40.0, 30.0), (200.0, 200.0)));
    hosted_frame(&mut h, &state);
    pane_escape(&mut h, &state, id);
    assert!(h.ui.windows.map_view.route_ask.is_none(), "Escape cancels");
    assert!(h.ui.windows.is_open(id), "and leaves the map open");
}

#[test]
fn a_popped_out_window_s_page_leaves_escape_in_the_game_s_window_to_the_window_on_top() {
    use pyreal_horizon::ui::panels::monster_rules::{Page, Who};
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.ui.popouts_offered = true;
    h.frame(&state);
    popped(&mut h, &state, WindowId::Monsters);
    h.ui.windows.monster_rules.page = Page::Detail(Who::Anything);
    h.ui.windows.open(WindowId::Character, h.ui.time - 1.0);
    hosted_frame(&mut h, &state);
    h.input.keys.push(vk::ESCAPE);
    hosted_frame(&mut h, &state);
    assert!(!h.ui.windows.is_open(WindowId::Character));
    assert_eq!(
        h.ui.windows.monster_rules.page,
        Page::Detail(Who::Anything),
        "the popped-out page stays"
    );
}

#[test]
fn a_text_box_in_a_popped_out_window_takes_what_is_typed_there_until_the_window_is_left() {
    let state = in_world();
    let id = WindowId::Inventory;
    let mut h = Harness::with_built_in_art();
    h.ui.popouts_offered = true;
    h.frame(&state);
    popped(&mut h, &state, id);
    pane_events(&mut h, &state, id, &[PopoutEvent::Focused]);
    let search = pane(&mut h, id)
        .input
        .nav
        .last
        .targets
        .iter()
        .find(|t| t.kind == pyreal_horizon::ui::nav::Kind::Text)
        .expect("the search box")
        .rect;
    pane_press(&mut h, &state, id, search);
    assert!(pane(&mut h, id).typing && h.ui.typing());
    assert!(!h.ui.text_focus, "not the game window's box");
    let to = h.ui.panes.takes_key(0x48, false).expect("typing there");
    to.input.chars.extend("helm".chars());
    hosted_frame(&mut h, &state);
    assert_eq!(h.ui.windows.pack_search, "helm");
    pane_events(&mut h, &state, id, &[PopoutEvent::Unfocused]);
    hosted_frame(&mut h, &state);
    assert!(!h.ui.typing() && !h.ui.windows.has_text_focus(), "let go");
}

#[test]
fn the_quest_search_in_a_popped_out_dreamweave_window_takes_what_is_typed_there() {
    use pyreal_horizon::ui::panels::dreamweave::native::QUESTS_PAGE;
    let state = GameState {
        server_id: Some("dreamweave".into()),
        ..in_world()
    };
    let id = WindowId::DreamWeave;
    let mut h = Harness::with_built_in_art();
    h.ui.popouts_offered = true;
    h.frame(&state);
    let dw = &mut h.ui.windows.dreamweave;
    (dw.page, dw.quest_view) = (QUESTS_PAGE, 2);
    (dw.quests.subscribed, dw.quests.version) = (true, 11);
    popped(&mut h, &state, id);
    pane_events(&mut h, &state, id, &[PopoutEvent::Focused]);
    let search = h.ui.windows.dreamweave.quest_search_at;
    pane_press(&mut h, &state, id, search);
    assert!(pane(&mut h, id).typing && !h.ui.text_focus);
    let to = h.ui.panes.takes_key(0x57, false).expect("W is typed there");
    to.input.chars.extend("warden".chars());
    hosted_frame(&mut h, &state);
    assert_eq!(h.ui.windows.dreamweave.quest_searches[2], "warden");
}

/// The slot `index` of the main pack as popped-out panel `id` last drew it.
fn pane_slot(h: &mut Harness, id: WindowId, index: u32) -> Rect {
    pane(h, id)
        .drops
        .iter()
        .rev()
        .find(|(_, t)| {
            matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { index: i, container, .. }))
                if *i == index && *container == ME)
        })
        .expect("the slot")
        .0
}

fn drops(out: &Outcome) -> Vec<(ObjectId, DropTarget)> {
    out.requests
        .iter()
        .filter_map(|r| match r {
            UiRequest::DragDrop { item, target } => Some((*item, *target)),
            _ => None,
        })
        .collect()
}

/// Where point `at` of the popped-out window `id` is in the game window's pixels.
#[allow(clippy::cast_precision_loss)]
fn seen_from_game(h: &mut Harness, id: WindowId, at: (f32, f32)) -> (f32, f32) {
    let origin = pane(h, id).host.and_then(|p| p.origin).expect("hosted");
    (
        at.0 + (origin.0 - GAME_AT.0) as f32,
        at.1 + (origin.1 - GAME_AT.1) as f32,
    )
}

#[test]
fn an_item_dragged_out_of_a_popped_out_pack_drops_where_it_is_let_go_in_the_game() {
    let state = in_world();
    let id = WindowId::Inventory;
    let mut h = Harness::with_built_in_art();
    h.ui.popouts_offered = true;
    h.frame(&state);
    popped(&mut h, &state, id);
    let from = pane_slot(&mut h, id, 0);
    // The middle of the game's window, in the popped-out window's pixels.
    let corner = seen_from_game(&mut h, id, (0.0, 0.0));
    let to = (960.0 - corner.0, 500.0 - corner.1);
    pane_events(
        &mut h,
        &state,
        id,
        &[
            moved(from.x + from.w / 2.0, from.y + from.h / 2.0),
            left(true),
            moved(to.0, to.1),
        ],
    );
    assert!(pane(&mut h, id).drag.as_ref().is_some_and(|d| d.active));
    pane(&mut h, id).event(left(false), 2000);
    let out = hosted_frame(&mut h, &state);
    assert_eq!(drops(&out), [(SWORD, DropTarget::World)]);
    assert!(h.ui.drag.is_none() && pane(&mut h, id).drag.is_none());
}

#[test]
fn an_alt_click_in_a_popped_out_pack_puts_the_item_on_the_game_s_chat_line() {
    use pyreal_client_contract::chat::entry::EntryAction;
    let state = in_world();
    let id = WindowId::Inventory;
    let mut h = Harness::with_built_in_art();
    h.ui.popouts_offered = true;
    // Nothing is asked about it, so its name alone goes in, at once.
    h.ui.options.assess_on_hover = false;
    h.ui.options.assess_looted = false;
    h.frame(&state);
    popped(&mut h, &state, id);
    let slot = pane_slot(&mut h, id, 0);
    let at = moved(slot.x + slot.w / 2.0, slot.y + slot.h / 2.0);
    h.input.alt = true;
    pane_events(&mut h, &state, id, &[at]);
    assert!(!pane(&mut h, id).event(left(true), 1000));
    let mut requests = hosted_frame(&mut h, &state).requests;
    assert!(!pane(&mut h, id).event(left(false), 1000));
    for _ in 0..4 {
        requests.extend(hosted_frame(&mut h, &state).requests);
    }
    let draft = requests.iter().rev().find_map(|r| match r {
        UiRequest::ChatEntry {
            text,
            action: EntryAction::Draft,
            ..
        } => Some(text.as_str()),
        _ => None,
    });
    assert_eq!(draft, Some("Ivory Long Sword"), "{requests:?}");
    assert!(!requests
        .iter()
        .any(|r| matches!(r, UiRequest::Select(_) | UiRequest::ChatLine { .. })));
}

#[test]
fn an_item_dragged_from_the_game_s_window_lands_in_a_popped_out_one() {
    let state = in_world();
    let id = WindowId::Inventory;
    let mut h = Harness::with_built_in_art();
    h.ui.popouts_offered = true;
    h.frame(&state);
    popped(&mut h, &state, id);
    let slot = pane_slot(&mut h, id, 1);
    // In hand in the game's window, let go over the slot in the popped-out one.
    let from = pane_slot(&mut h, id, 0);
    pane_events(
        &mut h,
        &state,
        id,
        &[
            moved(from.x + from.w / 2.0, from.y + from.h / 2.0),
            left(true),
            moved(from.x + from.w, from.y + from.h),
        ],
    );
    h.ui.drag = pane(&mut h, id).drag.take();
    pane(&mut h, id).input.down[0] = false;
    let at = seen_from_game(&mut h, id, (slot.x + slot.w / 2.0, slot.y + slot.h / 2.0));
    h.move_to(at.0, at.1);
    let out = hosted_frame(&mut h, &state);
    let landed = drops(&out);
    assert!(
        matches!(
            landed[..],
            [(SWORD, DropTarget::ItemListSlot { index: 1, container, .. })] if container == ME
        ),
        "{landed:?}"
    );
}

#[test]
fn a_held_button_keeps_the_pointer_and_leaving_the_window_lets_it_go() {
    let mut pane = Pane::default();
    pane.event(moved(5.0, 6.0), 0);
    pane.event(left(true), 0);
    pane.event(PopoutEvent::PointerLeft, 0);
    assert_eq!(pane.input.mouse, (5.0, 6.0), "a drag keeps it");
    pane.input.next_frame();
    pane.event(PopoutEvent::Unfocused, 0);
    assert!(!pane.input.down[0] && pane.input.released[0]);
    pane.event(PopoutEvent::PointerLeft, 0);
    assert!(pane.input.mouse.0 < 0.0, "over nothing");
    pane.event(PopoutEvent::Wheel { notches: -2.0 }, 0);
    assert!((pane.input.wheel + 2.0).abs() < 1e-6);
}

/// The popped-out windows' icon, as last drawn.
fn popped_icon(h: &Harness) -> Option<Rect> {
    h.ui.hud.popped_out_shown().icon
}

/// The list of popped-out windows opened from the icon at the top of the game's window.
fn open_popped_list(h: &mut Harness, state: &GameState) {
    let icon = popped_icon(h).expect("the icon shows");
    press_at(h, state, icon);
    assert!(h.ui.hud.popped_out_shown().open, "the list is open");
}

#[test]
fn the_popped_out_icon_shows_only_while_a_window_is_out() {
    let mut h = settings_open(true);
    let state = in_world();
    hosted_frame(&mut h, &state);
    assert_eq!(popped_icon(&h), None, "nothing is out");
    popped(&mut h, &state, WindowId::Options);
    let icon = popped_icon(&h).expect("the icon shows");
    assert!(icon.y < 40.0, "at the top of the screen: {icon:?}");
    h.ui.windows.dock(WindowId::Options);
    hosted_frame(&mut h, &state);
    assert_eq!(popped_icon(&h), None, "docked again");

    let mut h = settings_open(false);
    h.ui.windows.pop_out(WindowId::Options);
    hosted_frame(&mut h, &state);
    assert_eq!(popped_icon(&h), None, "a host that offers no windows");
}

#[test]
fn the_popped_out_list_names_each_window_and_brings_one_back() {
    let mut h = settings_open(true);
    let state = in_world();
    popped(&mut h, &state, WindowId::Options);
    popped(&mut h, &state, WindowId::Inventory);
    open_popped_list(&mut h, &state);
    let rows = h.ui.hud.popped_out_shown().rows.clone();
    let ids: Vec<WindowId> = rows.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, [WindowId::Inventory, WindowId::Options]);
    let (_, bring_back) = rows[0];
    press_at(&mut h, &state, bring_back);
    assert!(
        !h.ui.windows.is_popped(WindowId::Inventory),
        "back in the game"
    );
    assert!(h.ui.windows.is_open(WindowId::Inventory), "and still open");
    assert!(
        h.ui.windows.is_popped(WindowId::Options),
        "the other stays out"
    );
}

#[test]
fn bring_all_back_docks_every_popped_out_window_closed_ones_too() {
    let mut h = settings_open(true);
    let state = in_world();
    popped(&mut h, &state, WindowId::Options);
    h.ui.windows.close(WindowId::Options);
    popped(&mut h, &state, WindowId::Inventory);
    assert_eq!(
        h.ui.windows.popped_list(),
        [(WindowId::Inventory, true), (WindowId::Options, false)],
        "the closed one is listed as closed"
    );
    open_popped_list(&mut h, &state);
    assert_eq!(h.ui.hud.popped_out_shown().rows.len(), 2);
    let all = h.ui.hud.popped_out_shown().all.expect("Bring All Back");
    press_at(&mut h, &state, all);
    assert!(h.ui.windows.popped_list().is_empty());
    assert_eq!(popped_icon(&h), None, "nothing is out");
    assert!(h.ui.windows.is_open(WindowId::Inventory));
    assert!(
        !h.ui.windows.is_open(WindowId::Options),
        "a closed one stays closed"
    );
}

#[test]
fn a_click_elsewhere_closes_the_popped_out_list() {
    let mut h = settings_open(true);
    let state = in_world();
    popped(&mut h, &state, WindowId::Inventory);
    open_popped_list(&mut h, &state);
    press_at(&mut h, &state, Rect::new(600.0, 600.0, 4.0, 4.0));
    assert!(!h.ui.hud.popped_out_shown().open);
    assert!(
        h.ui.windows.is_popped(WindowId::Inventory),
        "nothing was brought back"
    );
}

#[test]
fn turning_off_window_pop_outs_brings_them_back_and_turning_it_on_puts_them_out_again() {
    let mut h = settings_open(true);
    let state = in_world();
    popped(&mut h, &state, WindowId::Options);
    assert!(h.ui.panes.by_id.contains_key(&WindowId::Options));
    h.ui.options.allow_popouts = false;
    hosted_frame(&mut h, &state);
    hosted_frame(&mut h, &state);
    assert!(
        !h.ui.windows.is_popped(WindowId::Options),
        "back in the game"
    );
    assert!(h.ui.panes.by_id.is_empty(), "its window is let go of");
    assert!(!h.ui.windows.can_pop_out(WindowId::Inventory), "no pip");
    assert_eq!(popped_icon(&h), None, "no icon");
    h.ui.options.allow_popouts = true;
    hosted_frame(&mut h, &state);
    hosted_frame(&mut h, &state);
    assert!(
        h.ui.windows.is_popped(WindowId::Options),
        "out where it was"
    );
}

/// A control of RynthAi's dashboard as it was last drawn, in its window's pixels.
fn dash_control(h: &Harness, name: &str) -> Rect {
    h.ui.windows
        .rynthai
        .state
        .controls
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
        .unwrap_or_else(|| panic!("no dashboard control {name:?}"))
}

/// RynthAi's dashboard open in the game's window, on a host that offers popped-out windows.
fn dashboard_open(h: &mut Harness, state: &GameState) {
    h.ui.popouts_offered = true;
    h.frame(state);
    h.ui.windows.open_by_name("rynthai");
    for _ in 0..30 {
        hosted_frame(h, state);
    }
}

/// The dashboard popped out and drawn on its window a few times.
fn dashboard_popped(h: &mut Harness, state: &GameState) {
    dashboard_open(h, state);
    h.ui.windows.pop_out(WindowId::RynthAi);
    for _ in 0..3 {
        hosted_frame(h, state);
    }
    assert_eq!(h.ui.popped_out(), [WindowId::RynthAi]);
}

/// The popped-out window's whole area, in its pixels.
fn pane_area(h: &mut Harness, id: WindowId) -> Rect {
    let (w, ht) = pane(h, id).size;
    #[allow(clippy::cast_precision_loss)]
    let all = Rect::new(0.0, 0.0, w as f32, ht as f32);
    all
}

fn inside(all: Rect, r: Rect) -> bool {
    r.x >= all.x - 0.5
        && r.y >= all.y - 0.5
        && r.right() <= all.right() + 0.5
        && r.bottom() <= all.bottom() + 0.5
}

#[test]
fn the_dashboard_pops_out_and_docks_from_its_header_or_its_menu() {
    let state = in_world();
    let id = WindowId::RynthAi;
    let mut h = Harness::with_built_in_art();
    dashboard_open(&mut h, &state);
    let chip = dash_control(&h, "pop out");
    press_at(&mut h, &state, chip);
    for _ in 0..3 {
        hosted_frame(&mut h, &state);
    }
    assert_eq!(h.ui.popped_out(), [id]);
    assert!(placed(&h, id).is_none(), "not the game window's");
    assert!(
        h.ui.windows
            .rynthai
            .state
            .controls
            .iter()
            .all(|(n, _)| n != "pop out"),
        "no Pop Out in its own window"
    );
    let all = pane_area(&mut h, id);
    let dock = dash_control(&h, "dock");
    assert!(inside(all, dock), "Dock {dock:?} in {all:?}");
    assert!(inside(all, dash_control(&h, "run")));
    assert!(!pane(&mut h, id).list.quads.is_empty());
    pane_press(&mut h, &state, id, dock);
    assert!(h.ui.popped_out().is_empty(), "docked");
    assert!(placed(&h, id).is_some() && h.ui.windows.is_open(id));

    // The options menu's Pop out, and out, its Dock.
    let options = dash_control(&h, "options");
    press_at(&mut h, &state, options);
    let row = dash_control(&h, "menu Pop Out");
    press_at(&mut h, &state, row);
    for _ in 0..3 {
        hosted_frame(&mut h, &state);
    }
    assert_eq!(h.ui.popped_out(), [id]);
    let options = dash_control(&h, "options");
    pane_press(&mut h, &state, id, options);
    let row = dash_control(&h, "menu Dock");
    pane_press(&mut h, &state, id, row);
    assert!(h.ui.popped_out().is_empty(), "docked from the menu");
}

#[test]
fn the_dashboard_s_pop_out_says_why_where_windows_do_not_pop_out() {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    dashboard_open(&mut h, &state);
    h.ui.popouts_offered = false;
    for _ in 0..3 {
        h.frame(&state);
    }
    assert!(
        h.ui.windows
            .rynthai
            .state
            .controls
            .iter()
            .all(|(n, _)| n != "pop out"),
        "no chip"
    );
    let pop = h.ui.windows.rynthai.view.pop_out.clone();
    assert!(!pop.on && pop.not.is_some(), "{pop:?}");
}

#[test]
fn the_popped_out_dashboard_keeps_its_keys_menus_number_boxes_and_escape() {
    use pyreal_horizon::ui::panels::automation::{
        AutomationRequest, CombatRequest, ReachAsk, ReachView,
    };
    use pyreal_plugin_api::BotFeature;
    let state = in_world();
    let id = WindowId::RynthAi;
    let mut h = Harness::with_built_in_art();
    h.ui.windows.automation.view.combat.hunt.has_route = true;
    h.ui.windows.automation.view.combat.reach = Some(ReachView {
        monster: 20,
        ring: 5,
        blast: 0,
        nav_tenths: 30,
    });
    dashboard_popped(&mut h, &state);
    pane_events(&mut h, &state, id, &[PopoutEvent::Focused]);

    // A key switches its feature.
    let _ = h.ui.windows.automation.take_requests();
    let key = dash_control(&h, "key Navigation");
    pane_press(&mut h, &state, id, key);
    let asked = h.ui.windows.automation.take_requests();
    assert!(
        asked.contains(&AutomationRequest::Switch {
            feature: BotFeature::CombatRoute,
            on: true
        }),
        "{asked:?}"
    );

    // The options and Char menus open whole in its window; Escape closes one before the
    // dashboard.
    for (opener, button, name) in [("options", 0, "options"), ("launcher Char", 1, "Char")] {
        let r = dash_control(&h, opener);
        let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let press = |pressed| PopoutEvent::Button { button, pressed };
        pane_events(
            &mut h,
            &state,
            id,
            &[moved(x, y), press(true), press(false)],
        );
        hosted_frame(&mut h, &state);
        hosted_frame(&mut h, &state);
        let menu = h.ui.windows.rynthai.state.popup_rect.expect(name);
        let all = pane_area(&mut h, id);
        assert!(inside(all, menu), "{name}: {menu:?} in {all:?}");
        pane_escape(&mut h, &state, id);
        assert!(h.ui.windows.rynthai.state.popup.is_none(), "{name} closed");
        assert!(h.ui.windows.is_open(id), "{name}: the dashboard stays");
    }

    // A number box takes what is typed there, Enter enters it and Escape leaves it.
    let tab = dash_control(&h, "tab ranges");
    pane_press(&mut h, &state, id, tab);
    for _ in 0..30 {
        hosted_frame(&mut h, &state);
    }
    let _ = h.ui.windows.automation.take_combat_requests();
    let field = dash_control(&h, "field Monster range");
    pane_press(&mut h, &state, id, field);
    assert!(
        pane(&mut h, id).typing && h.ui.typing(),
        "the box has the keyboard"
    );
    let to = h.ui.panes.takes_key(0x33, false).expect("typed there");
    to.input.chars.extend("35".chars());
    hosted_frame(&mut h, &state);
    let to = h.ui.panes.takes_key(vk::ENTER, false).expect("typed there");
    to.input.keys.push(vk::ENTER);
    hosted_frame(&mut h, &state);
    hosted_frame(&mut h, &state);
    let asked = h.ui.windows.automation.take_combat_requests();
    assert_eq!(asked, [CombatRequest::Reach(ReachAsk::Monster(35))]);
    let field = dash_control(&h, "field Monster range");
    pane_press(&mut h, &state, id, field);
    assert!(pane(&mut h, id).typing);
    pane_escape(&mut h, &state, id);
    hosted_frame(&mut h, &state);
    assert!(h.ui.windows.is_open(id), "the box let go first");
    assert!(!pane(&mut h, id).typing);
    pane_escape(&mut h, &state, id);
    assert!(!h.ui.windows.is_open(id), "then the dashboard closed");
}

#[test]
fn the_popped_out_dashboard_moves_by_its_header_and_stays_put_as_a_left_drawer_opens() {
    let state = in_world();
    let id = WindowId::RynthAi;
    let mut h = Harness::with_built_in_art();
    dashboard_popped(&mut h, &state);
    let run = dash_control(&h, "run");
    let width = pane(&mut h, id).size.0;
    // The Mini Remote opens on the left: the window grows and moves left as much, so the
    // dashboard stands where it stood on the desktop.
    let tab = dash_control(&h, "tab remote");
    let (x, y) = (tab.x + tab.w / 2.0, tab.y + tab.h / 2.0);
    let mut moved_by = 0;
    for event in [moved(x, y), left(true), left(false)] {
        assert!(!pane(&mut h, id).event(event, 1000));
        hosted_frame(&mut h, &state);
        moved_by += pane(&mut h, id).shift.0;
    }
    for _ in 0..30 {
        hosted_frame(&mut h, &state);
        moved_by += pane(&mut h, id).shift.0;
    }
    let after = dash_control(&h, "run");
    assert!(moved_by < -100, "moved {moved_by}");
    #[allow(clippy::cast_precision_loss)]
    let on_desktop = after.x + moved_by as f32;
    assert!(
        (on_desktop - run.x).abs() < 2.0,
        "{run:?} then {after:?}, moved {moved_by}"
    );
    assert!(pane(&mut h, id).size.0 > width + 100, "wider");
    assert!(
        inside(pane_area(&mut h, id), dash_control(&h, "reset xp")),
        "the Mini Remote in it"
    );

    // Its header takes hold of the window.
    let head = dash_control(&h, "header");
    let (x, y) = (head.x + head.w / 2.0, head.y + head.h / 2.0);
    pane_events(&mut h, &state, id, &[moved(x, y), left(true)]);
    assert!(!pane(&mut h, id).moving, "a press alone");
    pane_events(&mut h, &state, id, &[moved(x + 30.0, y + 10.0)]);
    assert!(pane(&mut h, id).moving, "pulled");
    pane_events(&mut h, &state, id, &[left(false)]);
}

/// By the left edge of its screen, the popped-out dashboard slides over for a left drawer, its
/// window staying on the screen, and back as the drawer goes in, though the window is a few frames
/// behind where it is sent.
#[test]
fn the_popped_out_dashboard_slides_over_for_a_drawer_by_the_screens_edge() {
    use std::collections::VecDeque;
    for behind in [0, 3] {
        let state = in_world();
        let id = WindowId::RynthAi;
        let mut h = Harness::with_built_in_art();
        dashboard_popped(&mut h, &state);
        // Its window 30 pixels in from the screen's edge.
        let mut window = 30;
        let mut sent = VecDeque::from(vec![0; behind]);
        let mut frames = |h: &mut Harness, window: &mut i32| {
            for _ in 0..60 {
                let edge = PANE_AT.0 - *window;
                hosted_frame_on(h, &state, Some((edge, edge + 1920)));
                sent.push_back(pane(h, id).shift.0);
                *window += sent.pop_front().unwrap_or(0);
                assert!(*window >= 0, "{behind}: off the screen, at {window}");
            }
        };
        #[allow(clippy::cast_precision_loss)]
        let at = |h: &Harness, window: i32| dash_control(h, "run").x + window as f32;
        frames(&mut h, &mut window);
        let (home, width) = (at(&h, window), pane(&mut h, id).size.0);
        h.ui.windows.rynthai.state.prefs.left = Some(pyreal_rynthai_panel::Drawer::Files);
        frames(&mut h, &mut window);
        assert_eq!(window, 0, "{behind}: at the edge");
        assert!(at(&h, window) > home + 100.0, "{behind}: it made room");
        assert!(pane(&mut h, id).size.0 > width + 100, "wider");
        let close = dash_control(&h, "close files");
        assert!(close.right() < dash_control(&h, "run").x, "{close:?}");
        assert!(inside(pane_area(&mut h, id), close));
        h.ui.windows.rynthai.state.prefs.left = None;
        frames(&mut h, &mut window);
        assert!((at(&h, window) - home).abs() < 2.0, "{behind}: back");
    }
}

#[test]
fn the_popped_out_dashboard_comes_back_out_with_the_character() {
    let dir = scratch("dashboard");
    let state = in_world();
    let mut h = session(&dir, true, &state);
    h.ui.windows.open_by_name("rynthai");
    hosted_frame(&mut h, &state);
    h.ui.windows.pop_out(WindowId::RynthAi);
    h.ui.windows
        .popout_places
        .insert(WindowId::RynthAi, (900, 120));
    for _ in 0..3 {
        hosted_frame(&mut h, &state);
    }
    h.ui.windows.keep_popouts_now();

    let h = session(&dir, true, &state);
    assert_eq!(h.ui.popped_out(), [WindowId::RynthAi]);
    assert_eq!(
        h.ui.windows.popout_places.get(&WindowId::RynthAi),
        Some(&(900, 120))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Popped-out panel `id`'s window as last drawn, into the PNG `path`.
fn write_pane(
    path: &std::path::Path,
    h: &mut Harness,
    art: &pyreal_horizon::art::Art,
    id: WindowId,
) {
    #[allow(clippy::cast_precision_loss)]
    let size = {
        let (w, ht) = pane(h, id).size;
        (w as f32, ht as f32)
    };
    let list = std::mem::take(&mut pane(h, id).list);
    let game = std::mem::replace(&mut h.list, list);
    let screen = std::mem::replace(&mut h.screen, size);
    crate::ui_shots::write(path, h, art);
    h.screen = screen;
    let list = std::mem::replace(&mut h.list, game);
    pane(h, id).list = list;
}

/// Not a claim: an instrument. With `PYREAL_UI_SHOTS` set, draws RynthAi's dashboard in the
/// game's window, then popped out with the Mini Remote open and with its options menu open, into
/// `<PYREAL_UI_SHOTS>/rynthai-popout-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_dashboard_docked_and_popped_out_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = in_world();
    let id = WindowId::RynthAi;
    let mut h = Harness::with_built_in_art();
    let art = std::sync::Arc::clone(&h.ui.art);
    dashboard_open(&mut h, &state);
    h.move_to(1900.0, 1000.0);
    hosted_frame(&mut h, &state);
    crate::ui_shots::write(&dir.join("rynthai-popout-docked.png"), &h, &art);
    let chip = dash_control(&h, "pop out");
    press_at(&mut h, &state, chip);
    for _ in 0..4 {
        hosted_frame(&mut h, &state);
    }
    write_pane(&dir.join("rynthai-popout-out.png"), &mut h, &art, id);
    crate::ui_shots::write(&dir.join("rynthai-popout-game.png"), &h, &art);
    let tab = dash_control(&h, "tab remote");
    pane_press(&mut h, &state, id, tab);
    pane_events(&mut h, &state, id, &[PopoutEvent::PointerLeft]);
    for _ in 0..30 {
        hosted_frame(&mut h, &state);
    }
    write_pane(&dir.join("rynthai-popout-remote.png"), &mut h, &art, id);
    let options = dash_control(&h, "options");
    pane_press(&mut h, &state, id, options);
    pane_events(&mut h, &state, id, &[PopoutEvent::PointerLeft]);
    for _ in 0..4 {
        hosted_frame(&mut h, &state);
    }
    write_pane(&dir.join("rynthai-popout-options.png"), &mut h, &art, id);
}

/// Not a claim: an instrument. With `PYREAL_UI_SHOTS` set, draws the Settings window docked and
/// popped out, and RynthSuite's Settings popped out, into `<PYREAL_UI_SHOTS>/popout-dock-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_popped_out_windows_with_dock_on_their_title_bars_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = in_world();
    let mut h = settings_open(true);
    let art = std::sync::Arc::clone(&h.ui.art);
    crate::ui_shots::write(&dir.join("popout-dock-settings-docked.png"), &h, &art);
    popped(&mut h, &state, WindowId::Options);
    write_pane(
        &dir.join("popout-dock-settings-out.png"),
        &mut h,
        &art,
        WindowId::Options,
    );
    let mut h = Harness::with_built_in_art();
    let art = std::sync::Arc::clone(&h.ui.art);
    h.ui.popouts_offered = true;
    h.frame(&state);
    popped(&mut h, &state, WindowId::RynthSettings);
    write_pane(
        &dir.join("popout-dock-rynth-settings-out.png"),
        &mut h,
        &art,
        WindowId::RynthSettings,
    );
}
