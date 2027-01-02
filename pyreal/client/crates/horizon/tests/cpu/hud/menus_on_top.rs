//! A menu or list a HUD element opens is drawn over every window and has the pointer there, and
//! what asks for an answer is over the menu.

use pyreal_client_contract::view::DropTarget;
use pyreal_horizon::draw::{Quad, Rect};
use pyreal_horizon::ui::game::{GameState, Item};
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::layout::Placement;
use pyreal_horizon::ui::panels::options::{tab, OpenMenu};
use pyreal_horizon::ui::panels::tracker::panel_origin;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;
use pyreal_primitives::ObjectId;

use crate::windows as panels;
use crate::Harness;
use panels::popout::{hosted_frame, popped};

/// The places of Character and System among the menu bar's seven buttons.
const CHARACTER: u8 = 0;
const SYSTEM: u8 = 6;

const SCROLL: ObjectId = ObjectId(0x8000_0501);

fn world() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ObjectId(0x5000_0001)),
        ..GameState::default()
    }
}

fn started(s: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.popouts_offered = true;
    settle(&mut h, s);
    h
}

fn settle(h: &mut Harness, s: &GameState) {
    for _ in 0..3 {
        hosted_frame(h, s);
    }
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn outline(h: &Harness, name: &str) -> Rect {
    let mut all = h.ui.hud.layout.outlines.iter();
    all.find(|(n, _)| n == name)
        .map(|(_, r)| *r)
        .expect("the element is drawn")
}

fn press(h: &mut Harness, s: &GameState, button: usize, at: (f32, f32)) -> Outcome {
    h.move_to(at.0, at.1);
    hosted_frame(h, s);
    h.input.down[button] = true;
    h.input.pressed[button] = true;
    let out = hosted_frame(h, s);
    h.input.down[button] = false;
    h.input.released[button] = true;
    hosted_frame(h, s);
    hosted_frame(h, s);
    out
}

fn is_open(h: &Harness) -> bool {
    !h.ui.hud.shown_menu().is_empty()
}

/// The menu of the bar's button `n`, opened with a click.
fn open_bar_menu(h: &mut Harness, s: &GameState, n: u8) -> Rect {
    let bar = outline(h, "menu");
    let k = bar.h / 48.0;
    let x = bar.x + (6.0 + 17.0 + 36.0 * f32::from(n)) * k;
    press(h, s, 0, (x, bar.y + bar.h / 2.0));
    assert!(is_open(h), "button {n}'s menu is open");
    last_popup(h)
}

fn last_popup(h: &Harness) -> Rect {
    h.input.popups_last.last().expect("a menu is open").rect
}

/// Window `id` opened with its top left corner at `at`.
fn open_at(h: &mut Harness, s: &GameState, id: WindowId, at: (f32, f32)) -> Rect {
    h.ui.windows.open(id, h.ui.time - 1.0);
    hosted_frame(h, s);
    let mut st = h.ui.windows.state(id);
    st.pos = Some(at);
    h.ui.windows.set_state(id, st);
    settle(h, s);
    let rects = h.ui.windows.rects(1.0);
    rects.into_iter().find(|(w, _)| *w == id).expect("open").1
}

fn top_window(h: &Harness) -> Option<WindowId> {
    h.ui.windows.rects(1.0).last().map(|(w, _)| *w)
}

/// What is drawn last at each of a grid of points of `r`, well inside its edges.
fn on_top_in(h: &Harness, r: Rect) -> Vec<Option<Quad>> {
    (1..12u8)
        .flat_map(|j| (1..12u8).map(move |i| (f32::from(i) / 12.0, f32::from(j) / 12.0)))
        .map(|(i, j)| {
            let (x, y) = (r.x + r.w * i, r.y + r.h * j);
            let shows = |q: &&Quad| {
                q.colour >> 24 >= 0x10
                    && q.dst.contains(x, y)
                    && q.clip.is_none_or(|c| c.contains(x, y))
            };
            h.list.quads.iter().rev().find(shows).copied()
        })
        .collect()
}

/// A way to open one of the HUD's menus: where it opened.
type Opens = fn(&mut Harness, &GameState) -> Rect;

fn rynth_bar_menu(h: &mut Harness, s: &GameState) -> Rect {
    use pyreal_horizon::ui::panels::rynth_bar::ELEMENT;
    h.ui.windows.show_rynth_bar(true);
    settle(h, s);
    let grip = h.ui.windows.rynth_bar.grip.expect("the grip");
    let grip = h.ui.hud.layout.map_rect(ELEMENT, grip, 1.0);
    press(h, s, 1, centre(grip));
    last_popup(h)
}

fn popped_list(h: &mut Harness, s: &GameState) -> Rect {
    popped(h, s, WindowId::Journal);
    let icon = h.ui.hud.popped_out_shown().icon.expect("the icon");
    press(h, s, 0, centre(icon));
    last_popup(h)
}

fn tracker_menu(h: &mut Harness, s: &GameState) -> Rect {
    h.ui.options.experience_tracker = true;
    settle(h, s);
    let (x, y) = panel_origin(1.0, h.screen);
    press(h, s, 1, (x + 60.0, y + 50.0));
    last_popup(h)
}

fn chat_menu(h: &mut Harness, s: &GameState) -> Rect {
    settle(h, s);
    let at = h.ui.hud.log.control("Chat Destination").expect("its chip");
    press(h, s, 0, centre(at));
    h.ui.hud.log.menu_rect().expect("the menu")
}

fn chat_suggestions(h: &mut Harness, s: &GameState) -> Rect {
    h.input.keys.push(vk::ENTER);
    h.input
        .actions
        .push(pyreal_client_contract::actions::chat_entry::BEGIN_CHAT_MODE.0);
    hosted_frame(h, s);
    h.input.chars = "/a".chars().collect();
    settle(h, s);
    h.ui.hud.log.suggested_rect().expect("the suggestions")
}

#[test]
fn each_menu_of_the_hud_is_drawn_over_a_window_and_has_the_pointer_there() {
    let s = world();
    let menus: [(&str, Opens); 7] = [
        ("Character", |h, s| open_bar_menu(h, s, CHARACTER)),
        ("System", |h, s| open_bar_menu(h, s, SYSTEM)),
        ("the RynthCore bar", rynth_bar_menu),
        ("Popped-Out Windows", popped_list),
        ("the Experience Tracker", tracker_menu),
        ("chat", chat_menu),
        ("Command Suggestions", chat_suggestions),
    ];
    let mut wrong = Vec::new();
    for (name, open) in menus {
        let mut h = started(&s);
        let menu = open(&mut h, &s);
        h.move_to(-500.0, -500.0);
        settle(&mut h, &s);
        let alone = on_top_in(&h, menu);
        let window = open_at(
            &mut h,
            &s,
            WindowId::Inventory,
            (menu.x - 30.0, menu.y - 60.0),
        );
        assert!(
            window.intersect(&menu).is_some_and(|i| i.h > 40.0),
            "{name}: {window:?} over {menu:?}"
        );
        if on_top_in(&h, menu) != alone {
            wrong.push(format!("{name} is drawn under the window"));
        }
        // Another window on top elsewhere: a press that reached the one under the menu raises it.
        open_at(&mut h, &s, WindowId::Examine, (900.0, 300.0));
        assert_eq!(top_window(&h), Some(WindowId::Examine));
        press(&mut h, &s, 0, (menu.x + menu.w / 2.0, menu.y + 2.0));
        if top_window(&h) != Some(WindowId::Examine) {
            wrong.push(format!("{name} leaves the press to the window"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The System menu open with the inventory under the whole of it, left of the bar's buttons.
fn system_over_inventory(s: &GameState) -> (Harness, Rect) {
    let mut h = started(s);
    let menu = open_bar_menu(&mut h, s, SYSTEM);
    let window = open_at(
        &mut h,
        s,
        WindowId::Inventory,
        (menu.x - 300.0, menu.y - 100.0),
    );
    assert!(window.intersect(&menu).is_some_and(|i| i.h > 60.0));
    (h, menu)
}

/// Where the row `name` of the open System menu of a player who is no admin is.
fn system_row(menu: Rect, name: &str) -> (f32, f32) {
    let rows = [
        "Settings",
        "HUD Layout",
        "Report a Bug",
        "Log Out",
        "Exit Game",
    ];
    let n = rows.iter().position(|r| *r == name).expect("a row");
    #[allow(clippy::cast_precision_loss)] // LINT-OK: five rows.
    let y = menu.y + 12.0 + 26.0 * (n as f32 + 0.5);
    (menu.x + 60.0, y)
}

#[test]
fn a_row_over_a_window_shows_its_tooltip_and_opens_what_it_names() {
    let s = world();
    let (mut h, menu) = system_over_inventory(&s);
    let row = system_row(menu, "Settings");
    h.move_to(row.0, row.1);
    settle(&mut h, &s);
    assert_eq!(h.ui.hud.shown_tip().map(|(t, _)| t), Some("Settings"));
    press(&mut h, &s, 0, row);
    assert!(h.ui.windows.is_open(WindowId::Options));
    assert!(!is_open(&h), "the menu closes");
}

#[test]
fn the_wheel_over_a_menu_does_not_scroll_the_window_under_it() {
    let s = world();
    let mut h = started(&s);
    let menu = open_bar_menu(&mut h, &s, SYSTEM);
    h.ui.windows.options_page.tab = tab::INTERFACE;
    open_at(
        &mut h,
        &s,
        WindowId::Options,
        (menu.x - 400.0, menu.y - 300.0),
    );
    let scrolled = |h: &mut Harness, at: (f32, f32)| {
        h.move_to(at.0, at.1);
        settle(h, &s);
        let was = h.ui.windows.options_page.scroll;
        h.input.wheel = -3.0;
        hosted_frame(h, &s);
        h.ui.windows.options_page.scroll != was
    };
    assert!(scrolled(&mut h, (menu.x - 100.0, menu.y + 40.0)), "beside");
    assert!(!scrolled(&mut h, system_row(menu, "HUD Layout")), "over it");
}

#[test]
fn a_press_on_the_window_or_escape_closes_the_menu_alone() {
    let s = world();
    let (mut h, menu) = system_over_inventory(&s);
    press(&mut h, &s, 0, (menu.x - 40.0, menu.y + 20.0));
    assert!(!is_open(&h), "a press on the window under it");
    assert!(h.ui.windows.is_open(WindowId::Inventory));

    let (mut h, _) = system_over_inventory(&s);
    h.input.keys.push(vk::ESCAPE);
    hosted_frame(&mut h, &s);
    hosted_frame(&mut h, &s);
    assert!(!is_open(&h), "Escape");
    assert!(h.ui.windows.is_open(WindowId::Inventory), "the next Escape");

    // With nothing else open, Escape closes the menu and does not ask to log out.
    h.ui.windows.close(WindowId::Inventory);
    open_bar_menu(&mut h, &s, SYSTEM);
    h.input.keys.push(vk::ESCAPE);
    hosted_frame(&mut h, &s);
    hosted_frame(&mut h, &s);
    assert!(!is_open(&h) && !h.ui.hud.log_out_asked());
}

#[test]
fn a_menu_is_over_a_list_open_in_a_window() {
    let s = world();
    let mut h = started(&s);
    let menu = open_bar_menu(&mut h, &s, SYSTEM);
    h.move_to(-500.0, -500.0);
    settle(&mut h, &s);
    let alone = on_top_in(&h, menu);
    open_at(&mut h, &s, WindowId::Options, (menu.x - 400.0, 0.0));
    h.ui.windows.options_page.menu = Some(OpenMenu {
        key: "Test".into(),
        anchor: Rect::new(menu.x - 40.0, menu.y - 20.0, 220.0, 24.0),
        names: (0..6).map(|i| format!("Choice {i}")).collect(),
        tips: Vec::new(),
        at: 0,
        top: 0,
    });
    settle(&mut h, &s);
    assert_eq!(on_top_in(&h, menu), alone);
}

#[test]
fn a_question_is_over_an_open_menu() {
    let s = world();
    let mut h = started(&s);
    // The bar where the question comes up.
    h.ui.hud.layout.placements.insert(
        "menu".into(),
        Placement {
            dx: -750.0,
            dy: -350.0,
            scale: 1.0,
        },
    );
    settle(&mut h, &s);
    let menu = open_bar_menu(&mut h, &s, SYSTEM);
    h.move_to(-500.0, -500.0);
    settle(&mut h, &s);
    let before = on_top_in(&h, menu);
    let asked = GameState {
        prompts: vec![pyreal_horizon::ui::game::Prompt {
            id: 1,
            text: "Do you accept?".into(),
            question: true,
            modal: true,
            waiting: 0,
            offer: None,
        }],
        ..world()
    };
    settle(&mut h, &asked);
    assert_ne!(on_top_in(&h, menu), before, "the question is over the menu");
}

#[test]
fn the_bar_stays_put_as_its_menu_opens_wherever_the_layout_has_it() {
    let s = world();
    for (dx, dy, scale) in [
        (0.0, 0.0, 1.0),
        (-900.0, -1000.0, 1.0),
        (-400.0, -300.0, 1.5),
    ] {
        let mut h = started(&s);
        let placed = Placement { dx, dy, scale };
        h.ui.hud.layout.placements.insert("menu".into(), placed);
        settle(&mut h, &s);
        let bar = outline(&h, "menu");
        let menu = open_bar_menu(&mut h, &s, CHARACTER);
        assert_eq!(outline(&h, "menu"), bar, "{placed:?}");
        assert!(menu.intersect(&bar).is_none(), "{menu:?} by {bar:?}");
        assert!(menu.y >= 0.0 && menu.bottom() <= h.screen.1, "{menu:?}");
        assert!(menu.x >= 0.0 && menu.right() <= h.screen.0, "{menu:?}");
        assert!((menu.h - (24.0 + 3.0 * 26.0) * scale).abs() < 1.0);
    }
}

/// [`world`] with a scroll in the pack, and the inventory with the scroll's slot left of the open
/// System menu: the menu, and the middle of the slot.
fn scroll_by_menu() -> (GameState, Harness, Rect, (f32, f32)) {
    let s = GameState {
        pack: vec![Item {
            id: SCROLL,
            name: "Scroll of Heal Self".into(),
            stack: Some(1),
            ..Item::default()
        }],
        ..world()
    };
    let mut h = started(&s);
    // The bar off the screen's edge, so the window has room beside the menu.
    let (dx, dy, scale) = (-400.0, -400.0, 1.0);
    let placed = Placement { dx, dy, scale };
    h.ui.hud.layout.placements.insert("menu".into(), placed);
    settle(&mut h, &s);
    let menu = open_bar_menu(&mut h, &s, SYSTEM);
    open_at(&mut h, &s, WindowId::Inventory, (menu.x - 300.0, 100.0));
    let slot = |h: &Harness| {
        let first = |t: &Option<Drop>| {
            matches!(
                t,
                Some(Drop::Target(DropTarget::ItemListSlot { index: 0, .. }))
            )
        };
        let mut all = h.ui.drops.iter();
        centre(all.find(|(_, t)| first(t)).expect("the scroll's slot").0)
    };
    let at = slot(&h);
    let w = h.ui.windows.state(WindowId::Inventory).pos.expect("placed");
    let to = (menu.x - 30.0 - at.0 + w.0, menu.y + 40.0 - at.1 + w.1);
    open_at(&mut h, &s, WindowId::Inventory, to);
    let at = slot(&h);
    (s, h, menu, at)
}

#[test]
fn an_item_s_menu_is_over_an_open_menu_of_the_bar() {
    let (s, mut h, menu, slot) = scroll_by_menu();
    press(&mut h, &s, 1, slot);
    let item = h.ui.windows.pad_box.expect("the item's menu");
    let both = item
        .intersect(&menu)
        .unwrap_or_else(|| panic!("{item:?} over {menu:?} from {slot:?}"));
    assert!(is_open(&h));
    let at = (both.x + both.w / 2.0, both.y + both.h / 2.0);
    let cover = h.ui.hud.layout.top.cover();
    assert!(!cover.iter().any(|r| r.contains(at.0, at.1)), "{at:?}");
    let shown = on_top_in(&h, both);
    h.ui.hud.layout.top.laid().for_each(|i| {
        let q = h.list.quads[i];
        assert!(!shown.contains(&Some(q)), "the bar's menu shows over it");
    });
}
