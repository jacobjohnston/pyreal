//! The item menu a right-click opens: what opens and closes it, and the keys and marks its rows
//! show.

use pyreal_client_contract::actions::pyreal::{LOOT_ALL, MARK_KEEP};
use pyreal_client_contract::view::{DropTarget, SlotDecoration};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Item, KeyBindingsView, KeyRow};
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::panels::pad_items::{self, ItemAct, Situation};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::item_type;

use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);
const SWORD: ObjectId = ObjectId(0x8000_0301);
const HELM: ObjectId = ObjectId(0x8000_0302);

fn item(id: ObjectId, name: &str, obj_type: u32) -> Item {
    Item {
        id,
        name: name.into(),
        stack: Some(1),
        wcid: id.0 & 0xFFFF,
        decoration: Some(SlotDecoration {
            obj_type,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    }
}

fn carrying() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ME),
        pack: vec![
            item(SWORD, "Ivory Long Sword", item_type::MELEE_WEAPON),
            item(HELM, "Bronze Helm", item_type::ARMOR),
        ],
        ..GameState::default()
    }
}

fn slot(h: &Harness, index: u32) -> Rect {
    h.ui.drops
        .iter()
        .rev()
        .find(|(_, t)| {
            matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { index: i, container, .. }))
                if *i == index && *container == ME)
        })
        .map(|(r, _)| *r)
        .expect("the slot is on screen")
}

fn open(state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(state);
    h.frame(state);
    h
}

fn right_click(h: &mut Harness, state: &GameState, r: Rect) -> Vec<UiRequest> {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.input.down[1] = true;
    h.input.pressed[1] = true;
    let mut requests = h.frame(state).requests;
    h.input.down[1] = false;
    h.input.released[1] = true;
    requests.extend(h.frame(state).requests);
    h.frame(state);
    requests
}

fn escape(h: &mut Harness, state: &GameState) {
    h.input.keys.push(vk::ESCAPE);
    h.frame(state);
    h.frame(state);
}

#[test]
fn a_right_click_on_an_item_opens_its_menu_and_examines_nothing() {
    let state = carrying();
    let mut h = open(&state);
    let r = slot(&h, 1);
    let requests = right_click(&mut h, &state, r);
    assert!(
        !requests.iter().any(|q| matches!(q, UiRequest::Examine(_))),
        "{requests:?}"
    );
    let menu = h.ui.windows.item_menu.as_ref().expect("the menu is open");
    assert_eq!(menu.item.id, HELM);
    assert_eq!(menu.window, Some(WindowId::Inventory));
}

#[test]
fn escape_closes_the_item_menu_before_the_inventory_and_the_menu_closes_with_it() {
    let state = carrying();
    let mut h = open(&state);
    let r = slot(&h, 0);
    right_click(&mut h, &state, r);
    assert!(h.ui.windows.item_menu.is_some());
    escape(&mut h, &state);
    assert!(
        h.ui.windows.item_menu.is_none(),
        "the first Escape closes the menu"
    );
    assert!(
        h.ui.windows.is_open(WindowId::Inventory),
        "and leaves the inventory"
    );
    escape(&mut h, &state);
    assert!(
        !h.ui.windows.is_open(WindowId::Inventory),
        "the second closes it"
    );
    // Opened again, the menu goes when its window does.
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(&state);
    h.frame(&state);
    let r = slot(&h, 0);
    right_click(&mut h, &state, r);
    assert!(h.ui.windows.item_menu.is_some());
    h.ui.windows.toggle(WindowId::Inventory, h.ui.time);
    h.frame(&state);
    assert!(h.ui.windows.item_menu.is_none());
}

#[test]
fn escape_with_a_menu_open_and_no_window_closes_the_menu_and_keeps_the_selection() {
    let state = GameState {
        target: Some(pyreal_horizon::ui::game::Target {
            id: SWORD,
            name: "Ivory Long Sword".into(),
            ..Default::default()
        }),
        ..carrying()
    };
    let mut h = open(&state);
    let r = slot(&h, 0);
    right_click(&mut h, &state, r);
    h.ui.windows.toggle(WindowId::Inventory, h.ui.time);
    h.frame(&state);
    h.ui.windows
        .open_world_menu(state.target.as_ref().unwrap(), None);
    h.frame(&state);
    h.input.keys.push(vk::ESCAPE);
    let out = h.frame(&state);
    assert!(h.ui.windows.item_menu.is_none());
    assert!(
        !out.requests.contains(&UiRequest::Select(ObjectId(0))),
        "the selection stays"
    );
}

/// The textured quads (letters) of the item menu's rows that stand in the menu's right `w`.
fn right_letters(h: &Harness, w: f32) -> usize {
    let menu = h.ui.windows.pad_box.expect("the menu is drawn");
    h.list
        .quads
        .iter()
        .filter(|q| {
            q.tex.is_some() && menu.contains(q.dst.x, q.dst.y) && q.dst.x > menu.right() - w
        })
        .count()
}

#[test]
fn the_item_menu_shows_each_rows_key_at_its_right_and_the_marks_before_their_names() {
    let state = carrying();
    let mut h = open(&state);
    let r = slot(&h, 1);
    right_click(&mut h, &state, r);
    let bare = right_letters(&h, 40.0);
    // The Keep row's check stands at the menu's left.
    let menu = h.ui.windows.pad_box.unwrap();
    assert!(h.list.quads.iter().any(|q| q.tex.is_none()
        && q.colour == 0xFF50_D860
        && menu.contains(q.dst.x, q.dst.y)
        && q.dst.x < menu.x + 30.0));
    let keyed = GameState {
        key_bindings: Some(KeyBindingsView {
            rows: vec![
                KeyRow {
                    map: 0,
                    action: 0x1000_002B,
                    group: 3,
                    caption: "Examine".into(),
                    keys: vec!["G".into()],
                    changed: false,
                },
                KeyRow {
                    map: 0,
                    action: MARK_KEEP.0,
                    group: 3,
                    caption: "Mark as Keep".into(),
                    keys: vec!["Ctrl+K".into()],
                    changed: false,
                },
            ],
            capture: None,
            refused: None,
        }),
        ..state.clone()
    };
    h.frame(&keyed);
    assert!(right_letters(&h, 40.0) > bare, "the keys at the right");
}

#[test]
fn the_loot_all_key_reaches_the_interface() {
    assert!(pyreal_horizon::ui::takes_action(LOOT_ALL.0));
}

#[test]
fn a_plain_click_anywhere_else_closes_the_menu_even_on_another_item() {
    let state = carrying();
    for what in [
        "another item",
        "the grid",
        "the world",
        "the window's title",
    ] {
        let mut h = open(&state);
        let r = slot(&h, 0);
        right_click(&mut h, &state, r);
        assert!(h.ui.windows.item_menu.is_some());
        let one = slot(&h, 1);
        // The grid left of the menu, which hangs from the pointer on the first slot.
        let (x, y) = match what {
            "another item" => (one.x + 10.0, one.y + 10.0),
            "the grid" => (r.x + 4.0, one.y + 160.0),
            "the world" => (200.0, 300.0),
            _ => (one.x + 60.0, one.y - 60.0),
        };
        h.move_to(x, y);
        h.frame(&state);
        h.press();
        h.frame(&state);
        h.release();
        h.frame(&state);
        assert!(h.ui.windows.item_menu.is_none(), "a click on {what}");
    }
}

/// The open item menu's rows, top to bottom.
fn menu_rows(h: &Harness) -> Vec<Rect> {
    let menu = h.ui.windows.pad_box.expect("the menu is drawn");
    let mut rows: Vec<Rect> = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.h - 26.0).abs() < 0.5 && menu.contains(r.x + 1.0, r.y + 1.0))
        .collect();
    rows.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap());
    rows
}

fn choose(h: &mut Harness, state: &GameState, row: Rect) -> Vec<UiRequest> {
    h.move_to(row.x + 10.0, row.y + row.h / 2.0);
    h.frame(state);
    h.press();
    let mut requests = h.frame(state).requests;
    h.release();
    requests.extend(h.frame(state).requests);
    requests
}

fn selecting(state: &GameState, id: ObjectId) -> GameState {
    GameState {
        target: Some(pyreal_horizon::ui::game::Target {
            id,
            ..Default::default()
        }),
        ..state.clone()
    }
}

#[test]
fn the_menu_acts_on_the_item_it_was_opened_on_whatever_is_selected() {
    let state = selecting(&carrying(), SWORD);
    let mut h = open(&state);
    let r = slot(&h, 1);
    right_click(&mut h, &state, r);
    assert_eq!(
        h.ui.windows.item_menu.as_ref().map(|m| m.item.id),
        Some(HELM)
    );
    // Its last row is Mark as Junk, for the helm, though the sword is selected.
    let junk = *menu_rows(&h).last().expect("rows");
    choose(&mut h, &state, junk);
    let helm = state.pack.iter().find(|i| i.id == HELM).unwrap();
    let sword = state.pack.iter().find(|i| i.id == SWORD).unwrap();
    assert_eq!(
        h.ui.windows.marks.get(helm),
        Some(pyreal_horizon::ui::panels::marks::Mark::Junk)
    );
    assert_eq!(h.ui.windows.marks.get(sword), None);
}

#[test]
fn a_new_selection_closes_the_item_menu() {
    let state = carrying();
    let mut h = open(&state);
    let r = slot(&h, 1);
    right_click(&mut h, &state, r);
    assert!(h.ui.windows.item_menu.is_some());
    // Something else is selected, by a key or in the world.
    let other = selecting(&state, SWORD);
    h.frame(&other);
    assert!(h.ui.windows.item_menu.is_none());
}

#[test]
fn pick_up_in_the_world_menu_takes_its_own_thing_not_a_later_selection() {
    let thing = ObjectId(0x8000_0400);
    let mut state = selecting(&carrying(), thing);
    state.target_pickable = true;
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows
        .open_world_menu(state.target.as_ref().unwrap(), Some((600.0, 400.0)));
    h.frame(&state);
    let pick_up = *menu_rows(&h).first().expect("Pick Up");
    let requests = choose(&mut h, &state, pick_up);
    assert!(
        requests.contains(&UiRequest::DragDrop {
            item: thing,
            target: DropTarget::BackpackButton,
        }),
        "{requests:?}"
    );
}

/// The item menu's Split row, chosen with the mouse on a stack in the main pack while `selected`
/// is the selection, opens the split box on that stack; the box's Split button then splits the
/// chosen amount off that stack. What the requests of that press were, and the gems' id.
fn split_from_the_menu(selected: Option<ObjectId>) -> (Vec<UiRequest>, ObjectId) {
    let mut state = carrying();
    let gems = ObjectId(0x8000_0303);
    state.pack.push(Item {
        stack: Some(10),
        ..item(gems, "Gem", item_type::GEM)
    });
    let notes = ObjectId(0x8000_0304);
    state.pack.push(Item {
        stack: Some(3),
        ..item(notes, "Trade Note (250)", item_type::MISC)
    });
    state.target = selected.map(|id| pyreal_horizon::ui::game::Target {
        id,
        name: "It".into(),
        ..Default::default()
    });
    let mut h = open(&state);
    let r = slot(&h, 2);
    right_click(&mut h, &state, r);
    let menu = h.ui.windows.item_menu.clone().expect("the menu is open");
    assert_eq!(menu.item.id, gems);
    let index = pad_items::acts(&state, &menu.item, Situation::default())
        .iter()
        .position(|(act, enabled)| *act == ItemAct::Split && *enabled)
        .expect("the menu of a stack has a Split row");
    let row = menu_rows(&h)[index];
    choose(&mut h, &state, row);
    h.frame(&state);
    let (held, amount) = h.ui.windows.split_box.clone().expect("the split box opens");
    assert_eq!((held.id, amount), (gems, 5));
    assert!(h.ui.windows.item_menu.is_none(), "the menu closed");
    assert!(h.ui.windows.part_of_stack().is_none(), "no splitter opens");
    // The box's Split button, at the box's foot, left of the middle.
    let b = h.ui.windows.pad_box.expect("the box is drawn");
    let requests = {
        h.move_to(b.x + b.w / 2.0 - 65.0, b.bottom() - 25.0);
        h.frame(&state);
        h.press();
        let mut requests = h.frame(&state).requests;
        h.release();
        requests.extend(h.frame(&state).requests);
        requests
    };
    assert!(h.ui.windows.split_box.is_none(), "the box closed");
    (requests, gems)
}

/// The menu's split names its own stack and amount, at the end of the main pack, and sends no
/// plain drag and no splitter change, whatever is selected: nothing, the stack itself, or another
/// stack (as with trade notes selected and gems split).
#[test]
fn the_item_menu_s_split_splits_its_own_stack_whatever_is_selected() {
    for selected in [
        None,
        Some(ObjectId(0x8000_0303)),
        Some(ObjectId(0x8000_0304)),
        Some(SWORD),
    ] {
        let (requests, gems) = split_from_the_menu(selected);
        let split = requests.iter().find_map(|q| match q {
            UiRequest::SplitStack {
                item,
                split,
                target,
            } => Some((*item, *split, *target)),
            _ => None,
        });
        assert!(
            matches!(
                split,
                Some((item, 5, DropTarget::ItemListSlot { container, index: 4, .. }))
                    if item == gems && container == ME
            ),
            "{selected:?}: {requests:?}"
        );
        assert!(
            !requests.iter().any(|q| matches!(
                q,
                UiRequest::DragDrop { .. } | UiRequest::StackSliderChanged { .. }
            )),
            "{selected:?}: {requests:?}"
        );
    }
}

/// A key shown on a row of the open menu chooses that row, on the menu's own stack while another
/// is selected: the split key opens the split box on it, and the drop key drops it.
#[test]
fn a_menu_row_s_key_acts_on_the_menu_s_own_item() {
    const SPLIT_KEY: u32 = 0x1000_002D;
    const DROP_KEY: u32 = 0x1000_0041;
    let gems = ObjectId(0x8000_0303);
    let notes = ObjectId(0x8000_0304);
    let mut state = carrying();
    state.pack.push(Item {
        stack: Some(10),
        ..item(gems, "Gem", item_type::GEM)
    });
    state.pack.push(Item {
        stack: Some(3),
        ..item(notes, "Trade Note (250)", item_type::MISC)
    });
    let state = GameState {
        target: Some(pyreal_horizon::ui::game::Target {
            id: notes,
            name: "Trade Note (250)".into(),
            ..Default::default()
        }),
        ..state
    };
    let press = |key: u32| {
        let mut h = open(&state);
        let r = slot(&h, 2);
        right_click(&mut h, &state, r);
        assert_eq!(
            h.ui.windows.item_menu.as_ref().map(|m| m.item.id),
            Some(gems)
        );
        assert!(
            h.ui.windows.menu_keys.contains(&key),
            "the row's key is the menu's"
        );
        h.ui.windows.menu_key_pressed = Some(key);
        let requests = h.frame(&state).requests;
        assert!(h.ui.windows.item_menu.is_none(), "the menu closed");
        (h, requests)
    };
    let (mut h, _) = press(SPLIT_KEY);
    h.frame(&state);
    let (held, _) = h.ui.windows.split_box.clone().expect("the split box opens");
    assert_eq!(held.id, gems);
    let (_, requests) = press(DROP_KEY);
    assert!(
        requests.contains(&UiRequest::PutInWorld(gems)),
        "{requests:?}"
    );
    assert!(
        !requests.contains(&UiRequest::PutInWorld(notes)),
        "{requests:?}"
    );
}

/// A split puts what it takes off at the end of the stack's own pack: a side pack's for a stack
/// there, and the backpack button's for one worn.
#[test]
fn a_split_lands_at_the_end_of_the_stack_s_own_pack() {
    let bag = ObjectId(0x8000_0400);
    let arrows = ObjectId(0x8000_0401);
    let worn = ObjectId(0x8000_0402);
    let mut state = carrying();
    state.side_packs = vec![(
        item(bag, "Bag", item_type::CONTAINER),
        vec![
            item(ObjectId(0x8000_0403), "Apple", item_type::FOOD),
            Item {
                stack: Some(40),
                ..item(arrows, "Arrow", item_type::MISSILE_WEAPON)
            },
        ],
    )];
    state.equipped = vec![Item {
        stack: Some(20),
        ..item(worn, "Arrow", item_type::MISSILE_WEAPON)
    }];
    let in_bag = state.side_packs[0].1[1].clone();
    assert!(matches!(
        pad_items::split_place(&state, &in_bag),
        DropTarget::ItemListSlot { container, index: 2, .. } if container == bag
    ));
    assert_eq!(
        pad_items::split_place(&state, &state.equipped[0]),
        DropTarget::BackpackButton
    );
}

/// The selection's bar at the top of the screen, at the default layout on the harness's screen.
fn target_bar(h: &Harness) -> Rect {
    let x = h.screen.0 / 2.0 - 220.0 + 60.0;
    Rect::new(x - 52.0, 50.0, 440.0 + 52.0, 42.0)
}

fn on_the_ground(name: &str, pack: bool, stuck: bool) -> (ObjectId, GameState) {
    let thing = ObjectId(0x8000_0410);
    let mut state = carrying();
    state.target = Some(pyreal_horizon::ui::game::Target {
        id: thing,
        name: name.into(),
        relation: pyreal_horizon::ui::game::Relation::Object,
        ..Default::default()
    });
    state.target_container = pack;
    state.target_stuck = stuck;
    state.target_pickable = !pack && !stuck;
    (thing, state)
}

#[test]
fn a_right_click_on_the_selection_s_bar_opens_open_and_pick_up_for_a_sack_on_the_ground() {
    let (sack, state) = on_the_ground("Sack", true, false);
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    let bar = target_bar(&h);
    h.move_to(bar.x + bar.w / 2.0, bar.y + bar.h / 2.0);
    h.frame(&state);
    assert!(
        h.ui.pointer_over_ui,
        "a press on the bar is not the world's, which would examine what is behind it"
    );
    let requests = right_click(&mut h, &state, bar);
    assert!(
        !requests.iter().any(|q| matches!(q, UiRequest::Examine(_))),
        "{requests:?}"
    );
    let menu = h.ui.windows.item_menu.as_ref().expect("the menu is open");
    assert!(menu.world);
    assert_eq!(menu.item.id, sack);
    let rows = menu_rows(&h);
    assert_eq!(rows.len(), 3, "Open, Pick Up and Examine");
    let requests = choose(&mut h, &state, rows[1]);
    assert!(
        requests.contains(&UiRequest::DragDrop {
            item: sack,
            target: DropTarget::BackpackButton,
        }),
        "{requests:?}"
    );
}

#[test]
fn a_chest_s_bar_offers_open_and_a_thing_s_offers_pick_up() {
    for (name, pack, stuck, rows, first) in [
        ("Storage", true, true, 2, "Open"),
        ("Gem", false, false, 2, "Pick Up"),
    ] {
        let (thing, state) = on_the_ground(name, pack, stuck);
        let mut h = Harness::with_built_in_art();
        h.frame(&state);
        let bar = target_bar(&h);
        right_click(&mut h, &state, bar);
        assert_eq!(menu_rows(&h).len(), rows, "{name}: its act and Examine");
        let row = menu_rows(&h)[0];
        let requests = choose(&mut h, &state, row);
        let opened = requests.contains(&UiRequest::Use(thing));
        let picked = requests.contains(&UiRequest::DragDrop {
            item: thing,
            target: DropTarget::BackpackButton,
        });
        assert_eq!(
            (opened, picked),
            (first == "Open", first == "Pick Up"),
            "{name}: {requests:?}"
        );
    }
}

#[test]
fn a_right_click_in_the_world_opens_the_menu_once_its_thing_is_the_selection() {
    let (sack, state) = on_the_ground("Sack", true, false);
    let mut h = Harness::with_built_in_art();
    // The game asks for it with the click; the selection follows a frame or so later.
    h.ui.windows.ask_world_menu(sack);
    let before = carrying();
    h.frame(&before);
    assert!(
        h.ui.windows.item_menu.is_none(),
        "not on what was selected before"
    );
    h.frame(&state);
    let menu = h.ui.windows.item_menu.as_ref().expect("the menu is open");
    assert!(menu.world);
    assert_eq!(menu.item.id, sack);
    assert_eq!(menu_rows(&h).len(), 3, "Open, Pick Up and Examine");
}

#[test]
fn a_right_click_opens_the_menu_by_the_pointer() {
    // On an item in the inventory.
    let state = carrying();
    let mut h = open(&state);
    let r = slot(&h, 1);
    right_click(&mut h, &state, r);
    let at = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let menu = h.ui.windows.pad_box.expect("the menu is drawn");
    assert!(
        (menu.x - at.0).abs() < 2.0 && (menu.y - at.1).abs() < 6.0,
        "{menu:?} hangs from the pointer at {at:?}"
    );
    // On the selection's bar.
    let (_, state) = on_the_ground("Sack", true, false);
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    let bar = target_bar(&h);
    right_click(&mut h, &state, bar);
    let at = (bar.x + bar.w / 2.0, bar.y + bar.h / 2.0);
    let menu = h.ui.windows.pad_box.expect("the menu is drawn");
    assert!(
        (menu.x - at.0).abs() < 2.0 && (menu.y - at.1).abs() < 6.0,
        "{menu:?} hangs from the pointer at {at:?}"
    );
}

/// Sell on the item menu takes the open splitter's amount of its own stack, as a drag to the
/// Sell list does; another stack, or the splitter at the whole of it, is listed whole.
#[test]
fn the_menu_s_sell_takes_the_open_splitter_s_amount_of_its_own_stack() {
    let gems = ObjectId(0x8000_0303);
    let notes = ObjectId(0x8000_0304);
    let sold = |typed: Option<char>, slot_at: u32| {
        let mut state = carrying();
        for (id, name, n) in [(gems, "Gem", 9), (notes, "Trade Note (250)", 3)] {
            state.pack.push(Item {
                stack: Some(n),
                ..item(id, name, item_type::GEM)
            });
        }
        state.shop = Some(pyreal_client_contract::view::ShopView {
            open: true,
            sell_mode: true,
            ..Default::default()
        });
        let state = selecting(&state, gems);
        let mut h = open(&state);
        h.input.actions.push(pyreal_horizon::ui::hud::ACTION_SPLIT);
        h.frame(&state);
        h.input.chars.extend(typed);
        h.frame(&state);
        let r = slot(&h, slot_at);
        right_click(&mut h, &state, r);
        let menu = h.ui.windows.item_menu.clone().expect("the menu is open");
        let at = Situation {
            shop: true,
            ..Situation::default()
        };
        let index = pad_items::acts(&state, &menu.item, at)
            .iter()
            .position(|(act, enabled)| *act == ItemAct::Sell && *enabled)
            .expect("a Sell row");
        let row = menu_rows(&h)[index];
        choose(&mut h, &state, row)
    };
    let part = UiRequest::VendorSplitToSell {
        item: gems,
        split: 4,
        max: 9,
    };
    let requests = sold(Some('4'), 2);
    assert!(requests.contains(&part), "{requests:?}");
    let requests = sold(None, 2);
    assert!(
        requests.contains(&UiRequest::VendorAddToSell { item: gems }),
        "{requests:?}"
    );
    let requests = sold(Some('4'), 3);
    assert!(
        requests.contains(&UiRequest::VendorAddToSell { item: notes }),
        "{requests:?}"
    );
}
