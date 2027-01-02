//! Parts of the HUD kept always on top: drawn over the windows, and so first to the pointer
//! there, but under the lists, menus and boxes a player opens. What is drawn on top has the click.

use pyreal_client_contract::view::{DropTarget, SlotDecoration};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::chat;
use pyreal_horizon::ui::game::{ChatWindow, GameState, Item, Shortcut};
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::layout::{HudLayout, Placement};
use pyreal_horizon::ui::panels::options::OpenMenu;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::item_type;

use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);
const SWORD: ObjectId = ObjectId(0x8000_0042);
const SCROLL: ObjectId = ObjectId(0x8000_0501);

/// A character with a scroll in the pack and a sword on the shortcut bar's fourth slot.
fn state() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        player_id: Some(ME),
        pack: vec![Item {
            id: SCROLL,
            name: "Scroll of Heal Self".into(),
            stack: Some(1),
            wcid: 0x501,
            decoration: Some(SlotDecoration {
                obj_type: item_type::WRITABLE,
                ..SlotDecoration::default()
            }),
            ..Item::default()
        }],
        shortcuts: vec![Shortcut {
            index: 3,
            name: "Sword".into(),
            object: Some(SWORD),
            spell: None,
            ac_icon: None,
            cooldown: None,
            look: None,
        }],
        chat_windows: chat::WINDOWS
            .iter()
            .map(|id| ChatWindow {
                id: *id,
                filter: 0,
                title: None,
            })
            .collect(),
        ..GameState::default()
    }
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn settle(h: &mut Harness, s: &GameState) {
    for _ in 0..3 {
        h.frame(s);
    }
}

fn window(h: &Harness, id: WindowId) -> Rect {
    let rects = h.ui.windows.rects(1.0);
    let found = rects.into_iter().find(|(w, _)| *w == id);
    found.map(|(_, r)| r).expect("the window is open")
}

/// Window `id` opened with its top left corner at `at`.
fn open_at(h: &mut Harness, s: &GameState, id: WindowId, at: (f32, f32)) {
    h.ui.windows.open(id, -1.0);
    h.frame(s);
    let mut st = h.ui.windows.state(id);
    st.pos = Some(at);
    h.ui.windows.set_state(id, st);
    settle(h, s);
}

fn outline(h: &Harness, name: &str) -> Rect {
    let mut all = h.ui.hud.layout.outlines.iter();
    all.find(|(n, _)| n == name)
        .map(|(_, r)| *r)
        .expect("the element is drawn")
}

fn shortcut(h: &Harness, n: u32) -> Rect {
    let mut all = h.ui.hud.drop_slots.iter();
    all.find(|(_, i)| *i == n)
        .map(|(r, _)| *r)
        .expect("the shortcut slot is on screen")
}

fn top_window(h: &Harness) -> Option<WindowId> {
    h.ui.windows.rects(1.0).last().map(|(w, _)| *w)
}

/// A click at `at`, the pointer resting there first; what the frames asked for.
fn click(h: &mut Harness, s: &GameState, at: (f32, f32)) -> Vec<UiRequest> {
    h.move_to(at.0, at.1);
    let mut asked = h.frame(s).requests;
    asked.extend(h.frame(s).requests);
    h.press();
    asked.extend(h.frame(s).requests);
    h.release();
    asked.extend(h.frame(s).requests);
    asked.extend(h.frame(s).requests);
    asked
}

/// A drag with the left button from `from` to `to`; what it asked for.
fn drag(h: &mut Harness, s: &GameState, from: (f32, f32), to: (f32, f32)) -> Vec<UiRequest> {
    h.move_to(from.0, from.1);
    h.frame(s);
    h.press();
    h.frame(s);
    h.move_to(to.0, to.1);
    let mut asked = h.frame(s).requests;
    asked.extend(h.frame(s).requests);
    h.release();
    asked.extend(h.frame(s).requests);
    asked
}

fn uses_sword(asked: &[UiRequest]) -> bool {
    asked
        .iter()
        .any(|r| matches!(r, UiRequest::Use(id) | UiRequest::Select(id) if *id == SWORD))
}

/// The inventory over the shortcut bar's fourth slot, the bar kept on top or not.
fn inventory_over_bar(s: &GameState, on_top: bool) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.hud.layout.set_on_top("hotbars", on_top);
    settle(&mut h, s);
    let (x, y) = centre(shortcut(&h, 3));
    open_at(&mut h, s, WindowId::Inventory, (x - 60.0, y - 300.0));
    assert!(window(&h, WindowId::Inventory).contains(x, y));
    h
}

/// Whether what is drawn last at `at` is a part kept on top.
fn drawn_on_top(h: &Harness, (x, y): (f32, f32)) -> bool {
    let laid = h.ui.hud.layout.top.laid();
    h.list.quads[laid].iter().any(|q| {
        q.colour >> 24 >= 0x10 && q.dst.contains(x, y) && q.clip.is_none_or(|c| c.contains(x, y))
    })
}

/// Over a grid of the screen, a part kept on top has the pointer wherever it is drawn over
/// everything, and nowhere more than a few pixels from what it drew.
fn assert_drawing_and_pointer_agree(h: &mut Harness, s: &GameState, what: &str) {
    h.move_to(-500.0, -500.0);
    settle(h, s);
    let cover = h.ui.hud.layout.top.cover().to_vec();
    assert!(!cover.is_empty(), "{what}: nothing is on top");
    let has = |x: f32, y: f32| cover.iter().any(|r| r.contains(x, y));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    // LINT-OK: the test's screen.
    let (w, high) = (h.screen.0 as u16, h.screen.1 as u16);
    for y in (3..high).step_by(7).map(f32::from) {
        for x in (3..w).step_by(7).map(f32::from) {
            if drawn_on_top(h, (x, y)) {
                assert!(has(x, y), "{what}: drawn at ({x}, {y}) without the pointer");
            } else if has(x, y) {
                let near = [-14.0, -7.0, 0.0, 7.0, 14.0].iter().any(|dx| {
                    [-14.0, -7.0, 0.0, 7.0, 14.0]
                        .iter()
                        .any(|dy| drawn_on_top(h, (x + dx, y + dy)))
                });
                assert!(near, "{what}: the pointer at ({x}, {y}), far from the part");
            }
        }
    }
}

#[test]
fn a_bar_is_drawn_over_a_window_only_while_it_is_kept_on_top() {
    let s = state();
    let mut h = inventory_over_bar(&s, false);
    let at = centre(shortcut(&h, 3));
    assert!(h.ui.hud.layout.top.laid().is_empty());
    assert!(h.ui.hud.layout.top.cover().is_empty());
    let count = h.list.quads.len();
    h.ui.hud.layout.set_on_top("hotbars", true);
    settle(&mut h, &s);
    assert!(drawn_on_top(&h, at));
    assert_eq!(h.list.quads.len(), count, "drawn once, in another place");
    // Nothing but the parts on top is drawn after them.
    assert_eq!(h.ui.hud.layout.top.laid().end, count);
    assert_drawing_and_pointer_agree(&mut h, &s, "the bar");
}

#[test]
fn a_click_on_a_bar_kept_on_top_uses_it_and_leaves_the_window_under_it_where_it_is() {
    let s = state();
    for on_top in [false, true] {
        let mut h = inventory_over_bar(&s, on_top);
        // Another window on top of the inventory, elsewhere.
        open_at(&mut h, &s, WindowId::Character, (40.0, 40.0));
        let at = centre(shortcut(&h, 3));
        let asked = click(&mut h, &s, at);
        assert_eq!(uses_sword(&asked), on_top, "{asked:?}");
        let raised = top_window(&h) == Some(WindowId::Inventory);
        assert_eq!(raised, !on_top, "whose the press was");
        let tip = h.ui.hud.shown_tip().map(|(t, _)| t.to_owned());
        assert_eq!(tip.is_some_and(|t| t.contains("Sword")), on_top);
    }
}

#[test]
fn a_right_click_on_a_part_that_only_shows_reaches_neither_the_window_nor_the_world() {
    let s = state();
    let mut h = Harness::with_built_in_art();
    h.ui.hud.layout.set_on_top("parameter", true);
    settle(&mut h, &s);
    let vitals = outline(&h, "parameter");
    let at = (vitals.x + 60.0, vitals.y + vitals.h / 2.0);
    h.move_to(at.0, at.1);
    open_at(&mut h, &s, WindowId::Inventory, (vitals.x, 0.0));
    open_at(&mut h, &s, WindowId::Character, (40.0, 400.0));
    assert!(h.ui.pointer_over_ui, "the world is not under the pointer");
    h.input.down[1] = true;
    h.input.pressed[1] = true;
    h.frame(&s);
    h.input.down[1] = false;
    h.input.released[1] = true;
    settle(&mut h, &s);
    assert_eq!(top_window(&h), Some(WindowId::Character), "raised none");
}

#[test]
fn an_item_dropped_on_a_bar_kept_on_top_goes_on_the_bar_and_not_in_the_window() {
    let s = state();
    for on_top in [false, true] {
        let mut h = inventory_over_bar(&s, on_top);
        let from = h
            .ui
            .drops
            .iter()
            .find(|(_, t)| {
                matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { index: 0, container, .. }))
                    if *container == ME)
            })
            .map(|(r, _)| centre(*r))
            .expect("the scroll's slot");
        let to = centre(shortcut(&h, 5));
        assert!(window(&h, WindowId::Inventory).contains(to.0, to.1));
        let asked = drag(&mut h, &s, from, to);
        let on_bar = asked.iter().any(|r| {
            matches!(
                r,
                UiRequest::DragDrop {
                    item: SCROLL,
                    target: DropTarget::ShortcutSlot(5)
                }
            )
        });
        assert_eq!(on_bar, on_top, "{asked:?}");
    }
}

#[test]
fn an_item_dropped_on_a_part_that_takes_none_goes_nowhere() {
    let s = state();
    let mut h = Harness::with_built_in_art();
    settle(&mut h, &s);
    let vitals = outline(&h, "parameter");
    open_at(&mut h, &s, WindowId::Inventory, (vitals.x, 0.0));
    let slots: Vec<Rect> =
        h.ui.drops
            .iter()
            .filter(|(_, t)| matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { .. }))))
            .map(|(r, _)| *r)
            .collect();
    // The vitals over the pack's last slot.
    let to = centre(slots[slots.len() - 1]);
    let bar = (vitals.x + 60.0, vitals.y + vitals.h / 2.0);
    h.ui.hud.layout.placements.insert(
        "parameter".into(),
        Placement {
            dx: to.0 - bar.0,
            dy: to.1 - bar.1,
            scale: 1.0,
        },
    );
    settle(&mut h, &s);
    let moves = |asked: &[UiRequest]| {
        let mut all = asked.iter();
        all.any(|r| matches!(r, UiRequest::DragDrop { .. }))
    };
    let from = centre(slots[0]);
    assert!(moves(&drag(&mut h, &s, from, to)), "under the window");
    h.ui.hud.layout.set_on_top("parameter", true);
    settle(&mut h, &s);
    if h.ui
        .hud
        .layout
        .top
        .cover()
        .iter()
        .any(|r| r.contains(from.0, from.1))
    {
        panic!("the vitals cover the item too");
    }
    let asked = drag(&mut h, &s, from, to);
    assert!(!moves(&asked), "{asked:?}");
}

#[test]
fn a_spell_dropped_on_a_moved_bar_lands_where_the_slot_is_shown_on_top_or_not() {
    let s = GameState {
        spell_tabs: vec![vec![7, 8, 9]],
        combat_mode: pyreal_client_contract::combat_mode::MAGIC,
        ..state()
    };
    let slot = |h: &Harness, index: usize| {
        h.ui.drops
            .iter()
            .rev()
            .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index }))
            .map(|(r, _)| centre(*r))
            .expect("the spell slot is on screen")
    };
    for on_top in [false, true] {
        let mut h = Harness::with_built_in_art();
        settle(&mut h, &s);
        let before = slot(&h, 0);
        h.ui.hud.layout.placements.insert(
            "hotbars".into(),
            Placement {
                dx: 40.0,
                dy: -200.0,
                scale: 1.0,
            },
        );
        h.ui.hud.layout.set_on_top("hotbars", on_top);
        if on_top {
            open_at(
                &mut h,
                &s,
                WindowId::Inventory,
                (before.0 - 60.0, before.1 - 400.0),
            );
        }
        settle(&mut h, &s);
        let from = slot(&h, 0);
        assert_eq!(from, (before.0 + 40.0, before.1 - 200.0));
        let to = slot(&h, 1);
        drag(&mut h, &s, from, to);
        assert_eq!(h.ui.hud.spell_slots.order(0), [8, 7, 9]);
    }
}

#[test]
fn a_window_under_the_bar_is_moved_by_the_rest_of_its_title_bar_and_closed_by_escape() {
    let s = state();
    let mut h = Harness::with_built_in_art();
    h.ui.hud.layout.set_on_top("hotbars", true);
    h.ui.hud.layout.placements.insert(
        "hotbars".into(),
        Placement {
            dx: 0.0,
            dy: -500.0,
            scale: 1.0,
        },
    );
    settle(&mut h, &s);
    let bar = shortcut(&h, 3);
    // The title bar runs under the bar's fourth slot and on, left of the bar's first.
    let first = shortcut(&h, 0);
    let start = (first.x - 120.0, bar.y + 6.0);
    open_at(&mut h, &s, WindowId::Inventory, start);
    let start = window(&h, WindowId::Inventory);
    let title = start.y + 12.0;
    let free = first.x - 60.0;
    drag(
        &mut h,
        &s,
        (bar.x + 20.0, title),
        (bar.x + 20.0, title - 200.0),
    );
    assert_eq!(window(&h, WindowId::Inventory), start, "the bar's press");
    drag(&mut h, &s, (free, title), (free, title - 200.0));
    assert_eq!(window(&h, WindowId::Inventory).y, start.y - 200.0);
    // A drag goes on while the pointer passes over the bar.
    let at = window(&h, WindowId::Inventory);
    let title = at.y + 12.0;
    drag(&mut h, &s, (free, title), (free + 100.0, first.y + 20.0));
    assert_ne!(window(&h, WindowId::Inventory), at);
    h.input.keys.push(pyreal_horizon::ui::input::vk::ESCAPE);
    h.frame(&s);
    assert!(!h.ui.windows.is_open(WindowId::Inventory));
}

#[test]
fn a_window_wholly_under_a_part_is_reached_while_hud_layout_is_open() {
    let s = state();
    let mut h = inventory_over_bar(&s, true);
    h.ui.hud.layout.save().expect("no file to write");
    let at = centre(shortcut(&h, 3));
    h.move_to(at.0, at.1);
    settle(&mut h, &s);
    assert!(h
        .ui
        .hud
        .layout
        .top
        .cover()
        .iter()
        .any(|r| r.contains(at.0, at.1)));
    h.ui.windows.open(WindowId::Layout, -1.0);
    settle(&mut h, &s);
    assert!(h.ui.hud.layout.top.cover().is_empty());
    assert!(h.ui.hud.layout.top.laid().is_empty());
    open_at(&mut h, &s, WindowId::Character, (40.0, 40.0));
    click(&mut h, &s, at);
    assert_eq!(
        top_window(&h),
        Some(WindowId::Inventory),
        "the window's press"
    );
    h.ui.windows.close(WindowId::Layout);
    settle(&mut h, &s);
    assert!(drawn_on_top(&h, at), "on top again once it is closed");
}

/// Settings with a list hanging past its foot over the middle of the shortcut bar.
fn list_over_bar(s: &GameState) -> (Harness, Rect) {
    let mut h = Harness::with_built_in_art();
    h.ui.hud.layout.set_on_top("hotbars", true);
    settle(&mut h, s);
    let slot = shortcut(&h, 3);
    open_at(&mut h, s, WindowId::Options, (slot.x - 200.0, 0.0));
    let anchor = Rect::new(slot.x - 40.0, 898.0, 220.0, 24.0);
    h.ui.windows.options_page.menu = Some(OpenMenu {
        key: "Test".into(),
        anchor,
        names: (0..6).map(|i| format!("Choice {i}")).collect(),
        tips: Vec::new(),
        at: 0,
        top: 0,
    });
    settle(&mut h, s);
    (h, slot)
}

#[test]
fn a_window_s_open_list_stands_over_the_bar_and_takes_the_click() {
    let s = state();
    let (mut h, slot) = list_over_bar(&s);
    let at = centre(slot);
    let list = h.input.popups_last[0].rect;
    assert!(list.contains(at.0, at.1), "the list is over the slot");
    assert!(!drawn_on_top(&h, at), "the bar is cut away under the list");
    assert!(
        drawn_on_top(&h, centre(shortcut(&h, 10))),
        "and nowhere else"
    );
    assert_drawing_and_pointer_agree(&mut h, &s, "a list over the bar");
    let asked = click(&mut h, &s, at);
    assert!(!uses_sword(&asked), "{asked:?}");
    assert!(h.ui.windows.options_page.menu.is_none(), "the list's press");
}

#[test]
fn an_item_menu_stands_over_the_bar_and_takes_the_click() {
    let s = state();
    let mut h = inventory_over_bar(&s, true);
    let slot =
        h.ui.drops
            .iter()
            .find(|(_, t)| {
                matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { index: 0, container, .. }))
                if *container == ME)
            })
            .map(|(r, _)| centre(*r))
            .expect("the scroll's slot");
    h.move_to(slot.0, slot.1);
    h.frame(&s);
    h.input.pressed[1] = true;
    h.frame(&s);
    settle(&mut h, &s);
    let menu = h.ui.windows.pad_box.expect("the item's menu");
    let to = centre(menu);
    let bar = centre(shortcut(&h, 3));
    h.ui.hud.layout.placements.insert(
        "hotbars".into(),
        Placement {
            dx: to.0 - bar.0,
            dy: to.1 - bar.1,
            scale: 1.0,
        },
    );
    settle(&mut h, &s);
    assert!(shortcut(&h, 3).contains(to.0, to.1));
    let asked = click(&mut h, &s, to);
    assert!(!uses_sword(&asked), "{asked:?}");
}

#[test]
fn of_two_parts_on_top_the_one_drawn_last_has_the_click() {
    let s = state();
    for (over, uses) in [("exp", false), ("parameter", true)] {
        let mut h = inventory_over_bar(&s, true);
        // The experience bar is drawn after the hotbars, the vitals before them.
        let part = outline(&h, over);
        // The experience gauge runs along the foot of its element.
        let part = Rect::new(part.x, part.bottom() - 8.0, part.w, 8.0);
        let at = centre(shortcut(&h, 3));
        h.ui.hud.layout.placements.insert(
            over.into(),
            Placement {
                dx: at.0 - centre(part).0,
                dy: at.1 - centre(part).1,
                scale: 1.0,
            },
        );
        h.ui.hud.layout.set_on_top(over, true);
        settle(&mut h, &s);
        assert_drawing_and_pointer_agree(&mut h, &s, over);
        assert_eq!(uses_sword(&click(&mut h, &s, at)), uses, "{over}");
    }
}

#[test]
fn a_part_on_top_has_the_click_from_the_rest_of_the_hud_too() {
    let s = state();
    let mut h = Harness::with_built_in_art();
    settle(&mut h, &s);
    let (part, at) = (outline(&h, "parameter"), centre(shortcut(&h, 3)));
    h.ui.hud.layout.placements.insert(
        "parameter".into(),
        Placement {
            dx: at.0 - centre(part).0,
            dy: at.1 - centre(part).1,
            scale: 1.0,
        },
    );
    settle(&mut h, &s);
    assert!(uses_sword(&click(&mut h, &s, at)), "as it is unpinned");
    h.ui.hud.layout.set_on_top("parameter", true);
    settle(&mut h, &s);
    assert!(
        !uses_sword(&click(&mut h, &s, at)),
        "the vitals are over it"
    );
}

#[test]
fn every_part_kept_on_top_agrees_with_the_pointer_over_a_window() {
    let s = GameState {
        combat_mode: pyreal_client_contract::combat_mode::MAGIC,
        spell_tabs: vec![vec![7, 8, 9], vec![20]],
        ..state()
    };
    let mut h = Harness::with_built_in_art();
    settle(&mut h, &s);
    let parts: Vec<String> =
        h.ui.hud
            .layout
            .outlines
            .iter()
            .map(|(n, _)| n.clone())
            .collect();
    for name in &parts {
        h.ui.hud.layout.set_on_top(name, true);
    }
    for (id, at) in [
        (WindowId::Inventory, (700.0, 500.0)),
        (WindowId::Character, (0.0, 500.0)),
        (WindowId::Options, (1000.0, 0.0)),
    ] {
        open_at(&mut h, &s, id, at);
    }
    assert_drawing_and_pointer_agree(&mut h, &s, "every part");
}

#[test]
fn the_log_kept_on_top_has_the_pointer_from_the_window_under_it() {
    let s = GameState {
        skills: (0..40)
            .map(|i| pyreal_horizon::ui::game::Skill {
                name: format!("Skill {i}"),
                value: 100,
                training: 2,
                id: 6 + i,
                cost: 100,
                cost_10: 1000,
                ..Default::default()
            })
            .collect(),
        unassigned_xp: 10_000_000,
        ..state()
    };
    let mut h = Harness::with_built_in_art();
    settle(&mut h, &s);
    let log = outline(&h, "chat");
    open_at(&mut h, &s, WindowId::Character, (log.x, log.y - 300.0));
    let under = window(&h, WindowId::Character);
    let at = centre(log);
    assert!(under.contains(at.0, at.1));
    for on_top in [false, true] {
        h.ui.hud.layout.set_on_top("chat", on_top);
        h.move_to(at.0, at.1);
        settle(&mut h, &s);
        assert_eq!(h.ui.hud.layout.top.owner(), on_top.then_some("chat"));
        assert!(h.ui.pointer_over_ui);
    }
}

#[test]
fn the_controller_s_focus_passes_over_what_a_part_on_top_covers() {
    let s = state();
    let mut h = inventory_over_bar(&s, false);
    let slot =
        h.ui.drops
            .iter()
            .find(|(_, t)| {
                matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { index: 0, container, .. }))
                if *container == ME)
            })
            .map(|(r, _)| centre(*r))
            .expect("the scroll's slot");
    let bar = centre(shortcut(&h, 3));
    h.ui.hud.layout.placements.insert(
        "hotbars".into(),
        Placement {
            dx: slot.0 - bar.0,
            dy: slot.1 - bar.1,
            scale: 1.0,
        },
    );
    let at = window(&h, WindowId::Inventory);
    for on_top in [false, true] {
        h.ui.hud.layout.set_on_top("hotbars", on_top);
        h.move_to(-500.0, -500.0);
        settle(&mut h, &s);
        let snap = h.input.nav.last.clone();
        let layer = snap.layers.iter().position(|l| l.rect == at);
        let layer = 1 + layer.expect("the inventory's layer");
        let mut own = snap.targets.iter().filter(|t| t.layer == layer);
        let rests = own.any(|t| t.rect.contains(slot.0, slot.1));
        assert_eq!(rests, !on_top, "on the scroll's slot");
    }
    // The pad's CANCEL still closes the window.
    h.input.pad.close = Some(at);
    h.frame(&s);
    assert!(!h.ui.windows.is_open(WindowId::Inventory));
}

/// A layout file in a fresh folder of its own.
fn layout_file(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pyreal-horizon-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder of its own");
    dir.join("horizon-hud-Tester.txt")
}

fn button(h: &mut Harness, s: &GameState, label: &str) -> Outcome {
    let at = h.layout_button(label);
    h.move_to(at.0, at.1);
    h.press();
    let out = h.frame(s);
    h.release();
    settle(h, s);
    out
}

/// A click on the mark of element `name` in HUD Layout.
fn mark(h: &mut Harness, s: &GameState, name: &str) {
    let mut all = h.ui.hud.layout.marks.iter();
    let at = all
        .find(|(n, _)| n == name)
        .map(|(_, r)| centre(*r))
        .expect("the element's mark");
    click(h, s, at);
}

#[test]
fn a_mark_on_each_element_keeps_it_on_top_once_saved() {
    let s = state();
    let file = layout_file("on-top");
    std::fs::write(&file, "version 2\nminimap -40.0 30.0 1.00\n").expect("a file from before");
    let mut h = Harness::with_built_in_art();
    h.frame(&s);
    h.ui.hud.layout = HudLayout::load(file.clone());
    assert!(h.ui.hud.layout.on_top.is_empty(), "none from before");
    settle(&mut h, &s);
    assert!(h.ui.hud.layout.marks.is_empty(), "only in HUD Layout");
    h.ui.windows.open(WindowId::Layout, -1.0);
    settle(&mut h, &s);
    // Every element has one, on its own box.
    let boxes = h.ui.hud.layout.outlines.clone();
    assert_eq!(h.ui.hud.layout.marks.len(), boxes.len());
    for ((name, r), (of, t)) in boxes.iter().zip(&h.ui.hud.layout.marks) {
        assert_eq!(name, of);
        let (x, y) = centre(*r);
        assert!(!t.contains(x, y), "{name}: its middle takes hold of it");
        // On its box, or just outside a small one.
        assert!(t.right() <= r.right() + 3.0 && t.x >= r.x - 3.0, "{name}");
        assert!(
            t.y >= r.y - 15.0 && t.bottom() <= r.bottom() + 15.0,
            "{name}"
        );
    }
    mark(&mut h, &s, "minimap");
    assert!(h.ui.hud.layout.on_top.contains("minimap"));
    assert_eq!(h.ui.hud.layout.on_top.len(), 1, "that one alone");
    assert_eq!(h.ui.hud.layout.selected, None, "it is not taken hold of");
    assert!(h.ui.hud.layout_unsaved(), "Save lights up");
    let (tip, lines) = h.ui.hud.shown_tip().expect("its tooltip");
    assert_eq!((tip, lines.len()), ("Always on Top", 2));
    button(&mut h, &s, "Save");
    let kept = std::fs::read_to_string(&file).expect("the layout is kept");
    assert_eq!(kept, "version 2\nminimap -40.0 30.0 1.00\non-top minimap\n");
    assert!(HudLayout::load(file.clone()).on_top.contains("minimap"));
    // Off again, and Discard puts back what was kept.
    mark(&mut h, &s, "minimap");
    assert!(h.ui.hud.layout.on_top.is_empty());
    button(&mut h, &s, "Discard");
    assert!(
        h.ui.hud.layout.on_top("minimap"),
        "on top once it is closed"
    );
    // Default lets every element go.
    h.ui.windows.open(WindowId::Layout, -1.0);
    settle(&mut h, &s);
    button(&mut h, &s, "Default");
    button(&mut h, &s, "Save");
    let kept = std::fs::read_to_string(&file).expect("the layout is kept");
    assert_eq!(kept, "version 2\n");
    let _ = std::fs::remove_dir_all(file.parent().expect("its folder"));
}

#[test]
fn a_layout_carried_over_from_before_worlds_keeps_what_is_on_top() {
    let earlier = layout_file("on-top-carried");
    std::fs::write(&earlier, "version 2\non-top hotbars\n").expect("the earlier file");
    let file = earlier.with_file_name("horizon-hud-world-Tester.txt");
    let layout = HudLayout::load_carrying(file.clone(), &earlier);
    assert!(layout.on_top.contains("hotbars"));
    assert!(!layout.unsaved());
    assert!(!layout.moved("hotbars"), "it stands where it did");
    let kept = std::fs::read_to_string(&file).expect("kept for this world");
    assert_eq!(kept, "version 2\non-top hotbars\n");
    let _ = std::fs::remove_dir_all(earlier.parent().expect("its folder"));
}

#[test]
fn a_question_box_stands_over_the_bar_and_takes_the_click() {
    use pyreal_client_runtime::dialogs::HostQuestion;
    let mut s = state();
    let mut h = inventory_over_bar(&s, true);
    s.host_question = Some(HostQuestion {
        id: 7,
        title: "A file for a plugin".into(),
        asker: "Test 1.0.0 (test.picker)".into(),
        text: "Test 1.0.0 asks for a file".into(),
        picks: Vec::new(),
        needs_pick: false,
        yes: "Give it".into(),
        no: Some("Refuse".into()),
    });
    settle(&mut h, &s);
    let to = centre(h.ui.host_buttons[0]);
    let bar = centre(shortcut(&h, 3));
    h.ui.hud.layout.placements.insert(
        "hotbars".into(),
        Placement {
            dx: to.0 - bar.0,
            dy: to.1 - bar.1,
            scale: 1.0,
        },
    );
    settle(&mut h, &s);
    assert!(shortcut(&h, 3).contains(to.0, to.1));
    h.move_to(to.0, to.1);
    h.frame(&s);
    h.press();
    let out = h.frame(&s);
    assert_eq!(out.host_reply.map(|r| r.yes), Some(true));
    assert!(!uses_sword(&out.requests), "{:?}", out.requests);
}

/// The main menu's list for System, opened, and where it is.
fn system_list(h: &mut Harness, s: &GameState) -> Rect {
    let y = h.screen.1 - 38.0;
    let mut x = 1500.0;
    loop {
        assert!(x < h.screen.0, "no System button on the bar");
        h.move_to(x, y);
        h.frame(s);
        h.frame(s);
        let tip = h.ui.hud.shown_tip();
        if tip.is_some_and(|(t, _)| t.starts_with("System")) {
            break;
        }
        x += 4.0;
    }
    click(h, s, (x + 8.0, y));
    let key = pyreal_horizon::ui::surface::menu(pyreal_horizon::ui::on_top::BAR_MENU).key;
    let mut all = h.input.popups_last.iter();
    all.find(|p| p.by.key == key)
        .map(|p| p.rect)
        .expect("System's list is open")
}

#[test]
fn the_main_menu_s_list_stands_over_the_bar_whether_or_not_the_menu_is_on_top() {
    // The bar's last slot, as the list is at the screen's right.
    let mut s = state();
    s.shortcuts[0].index = 11;
    for menu_too in [false, true] {
        let mut h = Harness::with_built_in_art();
        h.ui.hud.layout.set_on_top("hotbars", true);
        h.ui.hud.layout.set_on_top("menu", menu_too);
        settle(&mut h, &s);
        let list = system_list(&mut h, &s);
        let row = (list.x + list.w / 2.0, list.y + 25.0);
        let bar = centre(shortcut(&h, 11));
        h.ui.hud.layout.placements.insert(
            "hotbars".into(),
            Placement {
                dx: row.0 - bar.0,
                dy: row.1 - bar.1,
                scale: 1.0,
            },
        );
        settle(&mut h, &s);
        assert!(shortcut(&h, 11).contains(row.0, row.1));
        assert_drawing_and_pointer_agree(&mut h, &s, "the menu's list");
        let asked = click(&mut h, &s, row);
        assert!(!uses_sword(&asked), "{asked:?}");
    }
}

#[test]
fn a_locked_bar_kept_on_top_still_selects_and_keeps_its_shortcut() {
    let s = state();
    let mut h = Harness::with_built_in_art();
    h.ui.options.bars_locked = true;
    h.ui.hud.layout.set_on_top("hotbars", true);
    settle(&mut h, &s);
    let (from, to) = (centre(shortcut(&h, 3)), centre(shortcut(&h, 6)));
    open_at(
        &mut h,
        &s,
        WindowId::Inventory,
        (from.0 - 60.0, from.1 - 300.0),
    );
    assert!(window(&h, WindowId::Inventory).contains(to.0, to.1));
    h.move_to(from.0, from.1);
    h.frame(&s);
    h.press();
    let mut asked = h.frame(&s).requests;
    h.move_to(to.0, to.1);
    asked.extend(h.frame(&s).requests);
    h.release();
    asked.extend(h.frame(&s).requests);
    assert_eq!(asked, vec![UiRequest::Select(SWORD)]);
}

#[test]
fn each_window_of_the_log_is_kept_on_top_by_a_mark_of_its_own() {
    let s = state();
    let mut h = Harness::with_built_in_art();
    let tab = h.ui.hud.log.tabs.tabs[1].id;
    h.ui.hud.log.tabs.move_to(tab, None);
    settle(&mut h, &s);
    let popped = h.ui.hud.log.popped_rects()[0];
    let at = (popped.x + popped.w / 2.0, popped.y + popped.h / 2.0);
    open_at(&mut h, &s, WindowId::Inventory, (popped.x, popped.y - 20.0));
    open_at(&mut h, &s, WindowId::Character, (1300.0, 20.0));
    assert!(window(&h, WindowId::Inventory).contains(at.0, at.1));
    let name = pyreal_horizon::ui::layout::log_window(h.ui.hud.log.windows()[1]);
    h.ui.hud.layout.save().expect("no file to write");
    // The docked window's leaves this one under the inventory.
    h.ui.hud.layout.set_on_top("chat", true);
    settle(&mut h, &s);
    assert!(!drawn_on_top(&h, at));
    h.ui.hud.layout.set_on_top("chat", false);
    for (on_top, raised) in [(true, WindowId::Character), (false, WindowId::Inventory)] {
        h.ui.windows.close(WindowId::Inventory);
        h.ui.windows.close(WindowId::Character);
        h.ui.windows.open(WindowId::Layout, -1.0);
        settle(&mut h, &s);
        mark(&mut h, &s, &name);
        assert_eq!(h.ui.hud.log.popped_rects()[0], popped, "it is not moved");
        assert_eq!(h.ui.hud.layout.on_top.contains(&name), on_top);
        button(&mut h, &s, "Save");
        h.ui.windows.close(WindowId::Layout);
        h.ui.windows.open(WindowId::Inventory, -1.0);
        settle(&mut h, &s);
        h.ui.windows.open(WindowId::Character, -1.0);
        h.move_to(at.0, at.1);
        settle(&mut h, &s);
        assert_eq!(drawn_on_top(&h, at), on_top);
        click(&mut h, &s, at);
        assert_eq!(top_window(&h), Some(raised), "on top: {on_top}");
    }
}

#[test]
fn a_plugin_s_hud_kept_on_top_answers_over_a_window() {
    let s = state();
    let mut h = Harness::with_built_in_art();
    h.ui.windows.plugins.frame = super::layout::plugin_hud("my hud");
    settle(&mut h, &s);
    let name = pyreal_horizon::ui::layout::plugin_hud("test.looter", "my hud");
    let at = centre(outline(&h, &name));
    open_at(
        &mut h,
        &s,
        WindowId::Inventory,
        (at.0 - 200.0, at.1 - 200.0),
    );
    for on_top in [false, true] {
        h.ui.hud.layout.set_on_top(&name, on_top);
        settle(&mut h, &s);
        click(&mut h, &s, at);
        let clicks = h.ui.windows.plugins.take_inputs();
        assert_eq!(!clicks.is_empty(), on_top, "{clicks:?}");
    }
}

/// A plugin's HUD with a canvas that takes the pointer over a list too long to show whole.
fn hud_with_a_list() -> pyreal_horizon::ui::plugins::PluginFrame {
    use pyreal_plugin_api::{UiNode, Value};
    let node = |kind: &str| Value::map().with("kind", kind);
    let rows: Vec<Value> = (0..60)
        .map(|i| Value::from(vec![Value::from(format!("Row {i}"))]))
        .collect();
    let canvas = node("canvas")
        .with("id", "cv")
        .with("width", 120_i64)
        .with("height", 60_i64)
        .with("pointer", true);
    let list = node("list").with("id", "rows").with("rows", rows);
    let tree = UiNode::window_from_value(
        &node("hud")
            .with("id", "my hud")
            .with("anchor", "center")
            .with("children", vec![canvas, list]),
    )
    .expect("a valid HUD");
    let mut frame = super::layout::plugin_hud("my hud");
    frame.views[0].tree = std::sync::Arc::new(tree);
    frame
}

/// The plugin's HUD drawn, on top or not, with the inventory's edge beside or under it.
fn listed(s: &GameState, on_top: bool) -> (Harness, Rect) {
    let mut h = Harness::with_built_in_art();
    h.ui.windows.plugins.frame = hud_with_a_list();
    let name = pyreal_horizon::ui::layout::plugin_hud("test.looter", "my hud");
    h.ui.hud.layout.set_on_top(&name, on_top);
    settle(&mut h, s);
    let r = outline(&h, &name);
    let x = if on_top { r.x - 100.0 } else { r.right() + 4.0 };
    open_at(&mut h, s, WindowId::Inventory, (x, r.y - 40.0));
    h.ui.windows.plugins.take_inputs();
    (h, r)
}

#[test]
fn a_drag_begun_on_a_canvas_of_a_plugin_s_hud_is_followed_off_it_on_top_or_not() {
    let s = state();
    for on_top in [true, false] {
        let (mut h, r) = listed(&s, on_top);
        let from = (r.x + 30.0, r.y + 30.0);
        h.move_to(from.0, from.1);
        settle(&mut h, &s);
        h.press();
        h.frame(&s);
        h.ui.windows.plugins.take_inputs();
        // Onto the inventory, on over the open world and back.
        let window = (r.right() + 60.0, from.1 + 5.0);
        let world = (r.x - 200.0, r.y - 100.0);
        let mut last = from;
        for to in [window, world, from] {
            h.move_to(to.0, to.1);
            h.frame(&s);
            let moved: Vec<(f64, f64)> =
                h.ui.windows
                    .plugins
                    .take_inputs()
                    .into_iter()
                    .filter_map(|i| match i {
                        pyreal_plugin_ui::Input::Canvas { dx, dy, .. } => Some((dx, dy)),
                        _ => None,
                    })
                    .collect();
            let by = (f64::from(to.0 - last.0), f64::from(to.1 - last.1));
            assert_eq!(moved.len(), 1, "on top: {on_top}, {moved:?}");
            let (dx, dy) = moved[0];
            assert!(
                (dx - by.0).abs() < 0.5 && (dy - by.1).abs() < 0.5,
                "on top: {on_top}, moved {moved:?} for {by:?}"
            );
            last = to;
        }
        h.release();
        h.frame(&s);
        h.move_to(from.0 + 20.0, from.1);
        h.frame(&s);
        assert!(h.ui.windows.plugins.take_inputs().is_empty(), "let go");
    }
}

#[test]
fn a_list_of_a_plugin_s_hud_keeps_its_place_as_its_scrollbar_is_dragged_off_it() {
    let s = state();
    // The list's rows, as their quads stand.
    let rows = |h: &Harness, r: Rect| -> Vec<(i32, i32)> {
        #[allow(clippy::cast_possible_truncation)]
        // LINT-OK: places on the test's screen.
        let at = |q: &pyreal_horizon::draw::Quad| (q.dst.x as i32, (q.dst.y * 4.0) as i32);
        let area = Rect::new(r.x, r.y + 80.0, r.w - 40.0, r.h - 90.0);
        let mut out: Vec<_> = h
            .list
            .quads
            .iter()
            .filter(|q| q.tex.is_some() && q.dst.h < 16.0)
            .filter(|q| {
                area.contains(q.dst.x, q.dst.y) && area.contains(q.dst.right(), q.dst.bottom())
            })
            .map(at)
            .collect();
        out.sort_unstable();
        out
    };
    for on_top in [true, false] {
        let (mut h, r) = listed(&s, on_top);
        let top = rows(&h, r);
        // The bar is found by a press that moves the list.
        let y = r.y + 60.0 + (r.h - 60.0) * 0.6;
        let mut x = r.right() - 2.0;
        let held = loop {
            assert!(x > r.right() - 40.0, "no scrollbar in {r:?}");
            h.move_to(x, y);
            h.frame(&s);
            h.press();
            h.frame(&s);
            h.frame(&s);
            let now = rows(&h, r);
            if now != top {
                break now;
            }
            h.release();
            h.frame(&s);
            x -= 2.0;
        };
        for to in [r.right() + 60.0, r.x - 200.0] {
            h.move_to(to, y);
            h.frame(&s);
            h.frame(&s);
            assert_eq!(rows(&h, r), held, "on top: {on_top}, off to {to}");
        }
    }
}

/// The spell bar up with three spells.
fn casting() -> GameState {
    GameState {
        spell_tabs: vec![vec![7, 8, 9]],
        combat_mode: pyreal_client_contract::combat_mode::MAGIC,
        ..state()
    }
}

fn drop_place(h: &Harness, of: impl Fn(&Drop) -> bool) -> Rect {
    let mut all = h.ui.drops.iter();
    all.find(|(_, d)| d.as_ref().is_some_and(&of))
        .map(|(r, _)| *r)
        .expect("the slot is on screen")
}

fn spell_slot(h: &Harness, index: usize) -> Rect {
    drop_place(h, |d| *d == Drop::SpellSlot { tab: 0, index })
}

/// Element `name` moved so that the point `at` of it stands over `to`.
fn put_over(h: &mut Harness, s: &GameState, name: &str, at: (f32, f32), to: (f32, f32)) {
    let (dx, dy) = (to.0 - at.0, to.1 - at.1);
    let placed = Placement { dx, dy, scale: 1.0 };
    h.ui.hud.layout.placements.insert(name.into(), placed);
    settle(h, s);
}

/// The vitals, on top, over `to`.
fn vitals_over(h: &mut Harness, s: &GameState, to: (f32, f32)) {
    h.ui.hud.layout.set_on_top("parameter", true);
    settle(h, s);
    let r = outline(h, "parameter");
    put_over(h, s, "parameter", (r.x + 60.0, r.y + r.h / 2.0), to);
    let cover = h.ui.hud.layout.top.cover();
    assert!(cover.iter().any(|r| r.contains(to.0, to.1)));
}

#[test]
fn a_spell_dropped_on_a_part_on_top_misses_the_spell_slot_under_it() {
    let s = casting();
    let mut h = Harness::with_built_in_art();
    settle(&mut h, &s);
    let (from, to) = (centre(spell_slot(&h, 0)), centre(spell_slot(&h, 5)));
    vitals_over(&mut h, &s, to);
    drag(&mut h, &s, from, to);
    assert_eq!(h.ui.hud.spell_slots.order(0), [8, 9], "it left the bar");
    assert_eq!(h.ui.hud.spell_slots.slot_of(0, 7), None);
}

#[test]
fn a_spell_dropped_on_a_popped_out_log_window_misses_the_spell_slot_under_it() {
    let s = casting();
    let mut h = Harness::with_built_in_art();
    let tab = h.ui.hud.log.tabs.tabs[1].id;
    h.ui.hud.log.tabs.move_to(tab, None);
    settle(&mut h, &s);
    // The bar's first slot under the log window's right edge, its third clear of it.
    let popped = h.ui.hud.log.popped_rects()[0];
    let edge = (popped.right() - 10.0, popped.y + popped.h / 2.0);
    let slot = centre(spell_slot(&h, 0));
    put_over(&mut h, &s, "hotbars", slot, edge);
    let (from, to) = (centre(spell_slot(&h, 2)), centre(spell_slot(&h, 0)));
    assert!(popped.contains(to.0, to.1) && !popped.contains(from.0, from.1));
    drag(&mut h, &s, from, to);
    assert_eq!(h.ui.hud.spell_slots.order(0), [7, 8]);
}

#[test]
fn a_spell_dropped_on_an_open_list_misses_the_spell_slot_under_it() {
    let s = casting();
    let mut h = Harness::with_built_in_art();
    settle(&mut h, &s);
    let (from, slot) = (centre(spell_slot(&h, 0)), spell_slot(&h, 5));
    let to = centre(slot);
    open_at(&mut h, &s, WindowId::Options, (slot.x - 200.0, 0.0));
    h.move_to(from.0, from.1);
    h.frame(&s);
    h.press();
    h.frame(&s);
    h.move_to(to.0, to.1);
    h.frame(&s);
    h.ui.windows.options_page.menu = Some(OpenMenu {
        key: "Test".into(),
        anchor: Rect::new(slot.x - 40.0, slot.y - 60.0, 220.0, 24.0),
        names: (0..6).map(|i| format!("Choice {i}")).collect(),
        tips: Vec::new(),
        at: 0,
        top: 0,
    });
    h.frame(&s);
    h.frame(&s);
    assert!(h
        .input
        .popups_last
        .iter()
        .any(|p| p.rect.contains(to.0, to.1)));
    h.release();
    h.frame(&s);
    assert_eq!(h.ui.hud.spell_slots.slot_of(0, 7), None);
}

#[test]
fn an_item_dropped_on_a_part_on_top_misses_the_ammunition_and_shortcut_slots_under_it() {
    use pyreal_rules::slots::loc;
    let mut s = state();
    s.combat_mode = pyreal_client_contract::combat_mode::MISSILE;
    s.equipped = vec![Item {
        id: ObjectId(0x8000_0600),
        name: "Shortbow".into(),
        worn: loc::MISSILE_WEAPON,
        equip_locations: loc::MISSILE_WEAPON,
        useability: 0,
        ammo_type: 1,
        ..Item::default()
    }];
    let ammo = |d: &Drop| matches!(d, Drop::Target(DropTarget::EquipLocation { mask, .. }) if *mask == loc::MISSILE_AMMO);
    for of_ammo in [false, true] {
        for covered in [false, true] {
            let mut h = Harness::with_built_in_art();
            settle(&mut h, &s);
            let to = centre(if of_ammo {
                drop_place(&h, ammo)
            } else {
                shortcut(&h, 6)
            });
            open_at(&mut h, &s, WindowId::Inventory, (40.0, 40.0));
            let from = centre(drop_place(&h, |d| {
                matches!(d, Drop::Target(DropTarget::ItemListSlot { index: 0, container, .. })
                    if *container == ME)
            }));
            if covered {
                vitals_over(&mut h, &s, to);
            }
            let asked = drag(&mut h, &s, from, to);
            let dropped = asked
                .iter()
                .any(|r| matches!(r, UiRequest::DragDrop { .. }));
            assert_eq!(dropped, !covered, "ammunition: {of_ammo}, {asked:?}");
        }
    }
}
