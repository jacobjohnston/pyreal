//! The item keys (Item Actions on the Key Bindings page): which item a key acts on, that it asks
//! for what its menu row asks for, and what it says when there is no such row to choose.

use pyreal_client_contract::actions::pyreal as own;
use pyreal_client_contract::panels::salvage::SalvageAction;
use pyreal_client_contract::view::{DropTarget, SellSafety, ShopView, SlotDecoration};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::ui::game::{GameState, Item, Skill, Target};
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::panels::marks::{self, Mark};
use pyreal_horizon::ui::panels::pad_items::UST;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;
use pyreal_primitives::ObjectId;
use pyreal_rules::slots::loc;
use pyreal_rules::weenie::item_type;

use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);
const VENDOR: ObjectId = ObjectId(0x7000_0301);
const CHEST: ObjectId = ObjectId(0x7000_0302);
const SWORD: ObjectId = ObjectId(0x8000_0201);
const HELM: ObjectId = ObjectId(0x8000_0202);
const RING: ObjectId = ObjectId(0x8000_0203);
const TOOL: ObjectId = ObjectId(0x8000_0204);
const SACK: ObjectId = ObjectId(0x8000_0205);
const GEM: ObjectId = ObjectId(0x8000_0206);

const GIVE: u32 = 0x1000_0040;
const DROP: u32 = 0x1000_0041;

fn item(id: ObjectId, name: &str, obj_type: u32) -> Item {
    Item {
        id,
        name: name.into(),
        stack: Some(1),
        wcid: id.0 & 0xFFFF,
        decoration: Some(SlotDecoration {
            obj_type,
            items_capacity: if obj_type == item_type::CONTAINER {
                24
            } else {
                0
            },
            ..SlotDecoration::default()
        }),
        safety: SellSafety {
            appraised: true,
            value: Some(100),
            ..SellSafety::default()
        },
        ..Item::default()
    }
}

/// A character with an Ust and Salvaging trained.
fn carrying() -> GameState {
    let mut helm = item(HELM, "Bronze Helm", item_type::ARMOR);
    helm.equip_locations = loc::HEAD_WEAR;
    let mut tool = item(TOOL, "Ust", item_type::TINKERING_TOOL);
    tool.wcid = UST;
    GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ME),
        pack: vec![
            item(SWORD, "Ivory Long Sword", item_type::MELEE_WEAPON),
            helm,
            item(RING, "Gold Ring", item_type::JEWELRY),
            tool,
        ],
        side_packs: vec![(
            item(SACK, "Sack", item_type::CONTAINER),
            vec![item(GEM, "Black Opal", item_type::GEM)],
        )],
        skills: vec![Skill {
            name: "Salvaging".into(),
            training: 2,
            ..Skill::default()
        }],
        ..GameState::default()
    }
}

fn at_a_shop() -> GameState {
    GameState {
        shop: Some(ShopView {
            open: true,
            sell_mode: true,
            vendor: Some(VENDOR),
            ..ShopView::default()
        }),
        ..carrying()
    }
}

fn selecting(state: &GameState, id: ObjectId, name: &str) -> GameState {
    GameState {
        target: Some(Target {
            id,
            name: name.into(),
            ..Target::default()
        }),
        ..state.clone()
    }
}

fn open(state: &GameState) -> Harness {
    let mut h = Harness::new(Default::default());
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(state);
    h.frame(state);
    h
}

/// The main pack's grid slot `index`.
fn slot(h: &Harness, index: u32) -> (f32, f32) {
    let r =
        h.ui.drops
            .iter()
            .rev()
            .find(|(_, t)| {
                matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { index: i, container, .. }))
                    if *i == index && *container == ME)
            })
            .map(|(r, _)| *r)
            .expect("the slot is on screen");
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// The pointer put on slot `index`.
fn point(h: &mut Harness, state: &GameState, index: u32) {
    let (x, y) = slot(h, index);
    h.move_to(x, y);
    h.frame(state);
}

fn key(h: &mut Harness, state: &GameState, action: u32) -> Outcome {
    h.ui.windows.item_key_said = None;
    h.input.actions.push(action);
    h.frame(state)
}

fn said(h: &Harness) -> &str {
    h.ui.windows.item_key_said.as_deref().unwrap_or_default()
}

const fn sells(item: ObjectId) -> UiRequest {
    UiRequest::VendorAddToSell { item }
}

const fn salvages(item: ObjectId) -> UiRequest {
    UiRequest::SalvageList(SalvageAction::Add(item))
}

#[test]
fn a_key_acts_on_the_selection_wherever_the_pointer_rests() {
    let state = selecting(&at_a_shop(), HELM, "Bronze Helm");
    let mut h = open(&state);
    point(&mut h, &state, 0);
    let out = key(&mut h, &state, own::ITEM_SELL.0);
    assert!(out.requests.contains(&sells(HELM)), "{:?}", out.requests);
    assert!(!out.requests.contains(&sells(SWORD)));
    assert_eq!(said(&h), "");
    // Nothing selected, the item pointed at is left alone.
    let state = at_a_shop();
    let out = key(&mut h, &state, own::ITEM_SELL.0);
    assert!(!out.requests.contains(&sells(SWORD)), "{:?}", out.requests);
    assert_eq!(said(&h), "Select an item first.");
}

#[test]
fn a_keep_item_sold_or_salvaged_by_key_asks_first() {
    for action in [own::ITEM_SELL.0, own::ITEM_SALVAGE.0] {
        let state = at_a_shop();
        let mut h = open(&state);
        h.ui.windows.open(WindowId::Salvage, -1.0);
        let sword = state.pack[0].clone();
        h.ui.windows.marks.set(&sword, Some(Mark::Keep));
        h.frame(&state);
        let state = selecting(&state, SWORD, "Ivory Long Sword");
        h.move_to(0.0, 0.0);
        h.frame(&state);
        let ask = if action == own::ITEM_SELL.0 {
            sells(SWORD)
        } else {
            salvages(SWORD)
        };
        let mut early = key(&mut h, &state, action).requests;
        early.extend(h.frame(&state).requests);
        assert!(!early.contains(&ask), "{early:?}");
        assert_eq!(h.ui.windows.keep_asked.len(), 1);
        // The question up, another key does nothing.
        key(&mut h, &state, action);
        assert_eq!(h.ui.windows.keep_asked.len(), 1);
        h.input.keys.push(vk::ENTER);
        assert!(h.frame(&state).requests.contains(&ask));
    }
}

#[test]
fn a_key_with_no_row_to_choose_says_why() {
    let state = carrying();
    let mut h = open(&state);
    key(&mut h, &state, own::ITEM_SELL.0);
    assert_eq!(said(&h), "Select an item first.");
    let far = selecting(&state, VENDOR, "Aun Tanua");
    key(&mut h, &far, own::ITEM_SELL.0);
    assert_eq!(said(&h), "Aun Tanua is not in your packs.");

    let state = selecting(&state, SWORD, "Ivory Long Sword");
    for (action, why) in [
        (own::ITEM_SELL.0, "Open a shop to sell to first."),
        (own::ITEM_TAKE_OR_PUT.0, "Open a chest or corpse first."),
        (
            own::ITEM_EQUIP.0,
            "Ivory Long Sword cannot be worn or wielded.",
        ),
    ] {
        let out = key(&mut h, &state, action);
        assert_eq!(said(&h), why);
        assert!(out.requests.is_empty(), "{:?}", out.requests);
    }
    let mut untrained = state.clone();
    untrained.skills.clear();
    key(&mut h, &untrained, own::ITEM_SALVAGE.0);
    assert_eq!(said(&h), "You have not trained Salvaging.");
    let mut bare = state.clone();
    bare.pack.pop();
    key(&mut h, &bare, own::ITEM_SALVAGE.0);
    assert_eq!(said(&h), "You need an Ust to salvage.");
}

#[test]
fn salvage_uses_the_ust_once_and_puts_in_what_was_asked_for_while_it_opens() {
    let state = carrying();
    let mut h = open(&state);
    let mut uses = 0;
    for (id, name) in [(SWORD, "Ivory Long Sword"), (HELM, "Bronze Helm")] {
        let state = selecting(&state, id, name);
        let out = key(&mut h, &state, own::ITEM_SALVAGE.0);
        uses += out
            .requests
            .iter()
            .filter(|r| **r == UiRequest::Use(TOOL))
            .count();
    }
    assert_eq!(uses, 1, "used again, the Ust would shut the window");
    h.ui.windows.open(WindowId::Salvage, -1.0);
    let out = h.frame(&state);
    assert!(out.requests.contains(&salvages(SWORD)));
    assert!(out.requests.contains(&salvages(HELM)));
}

#[test]
fn sell_and_salvage_take_the_whole_group_but_keep_items_and_set_pieces() {
    let state = at_a_shop();
    let mut h = open(&state);
    let ring = state.pack[2].clone();
    h.ui.windows.marks.set(&ring, Some(Mark::Keep));
    h.ui.windows.picked = vec![SWORD, HELM, RING];
    let out = key(&mut h, &state, own::ITEM_SELL.0);
    assert!(out.requests.contains(&sells(SWORD)));
    assert!(out.requests.contains(&sells(HELM)));
    assert!(!out.requests.contains(&sells(RING)));
    assert!(h.ui.windows.keep_asked.is_empty());
    assert_eq!(
        said(&h),
        "Left out, marked Keep or in an equipment set: Gold Ring."
    );
    assert!(h.ui.windows.picked.is_empty(), "the group is done with");
    // The other keys act on the selection alone.
    let state = selecting(&state, RING, "Gold Ring");
    h.ui.windows.picked = vec![SWORD, HELM];
    key(&mut h, &state, own::ITEM_COUNT.0);
    assert!(h.ui.windows.item_counts.has("Gold Ring"));
    assert!(!h.ui.windows.item_counts.has("Bronze Helm"));
    assert_eq!(h.ui.windows.picked, [SWORD, HELM]);
}

#[test]
fn the_other_keys_do_what_their_rows_do() {
    let state = selecting(&carrying(), HELM, "Bronze Helm");
    let mut h = open(&state);
    let wear = UiRequest::DragDrop {
        item: HELM,
        target: DropTarget::EquipLocation {
            mask: loc::HEAD_WEAR,
            side: 0,
        },
    };
    let out = key(&mut h, &state, own::ITEM_EQUIP.0);
    assert!(out.requests.contains(&wear), "{:?}", out.requests);
    key(&mut h, &state, own::ITEM_COUNT.0);
    assert!(h.ui.windows.item_counts.has("Bronze Helm"));
    key(&mut h, &state, own::ITEM_COUNT.0);
    assert!(!h.ui.windows.item_counts.has("Bronze Helm"));
    key(&mut h, &state, own::ITEM_SORT_INTO.0);
    assert!(h.ui.windows.menu_open(), "the list of packs");

    // With a chest open, one key puts in and takes out.
    let mut state = carrying();
    state.loot = Some((
        CHEST,
        "Chest".into(),
        vec![item(GEM, "Black Opal", item_type::GEM)],
    ));
    state.side_packs.clear();
    let put = UiRequest::DragDrop {
        item: SWORD,
        target: DropTarget::Container(CHEST),
    };
    let take = UiRequest::DragDrop {
        item: GEM,
        target: DropTarget::BackpackButton,
    };
    for (id, ask) in [(SWORD, put), (GEM, take)] {
        let state = selecting(&state, id, "It");
        let mut h = open(&state);
        let out = key(&mut h, &state, own::ITEM_TAKE_OR_PUT.0);
        assert!(out.requests.contains(&ask), "{:?}", out.requests);
    }
}

#[test]
fn drop_and_give_selected_ask_about_a_keep_item_and_go_on_yes() {
    for action in [DROP, GIVE] {
        assert!(pyreal_horizon::ui::takes_action(action));
        let state = selecting(&carrying(), SWORD, "Ivory Long Sword");
        let mut h = open(&state);
        let out = key(&mut h, &state, action);
        assert_eq!(out.actions, [action], "the game's own, with no mark");
        let sword = marks::carried(&state).next().unwrap().clone();
        h.ui.windows.marks.set(&sword, Some(Mark::Keep));
        for (answer, goes) in [(vk::ESCAPE, false), (vk::ENTER, true)] {
            let out = key(&mut h, &state, action);
            assert!(out.actions.is_empty());
            assert_eq!(h.ui.windows.keep_asked.len(), 1);
            h.input.keys.push(answer);
            let mut actions = h.frame(&state).actions;
            actions.extend(h.frame(&state).actions);
            assert_eq!(actions.contains(&action), goes);
        }
    }
}

#[test]
fn the_item_keys_reach_the_interface_and_choose_an_open_menu_s_row() {
    use pyreal_horizon::ui::panels::item_keys::is_item_key;
    for action in own::ITEM_SELL.0..=own::ITEM_PASTE.0 {
        assert!(is_item_key(action));
        assert!(pyreal_horizon::ui::takes_action(action));
    }
    assert!(!is_item_key(own::ITEM_SELL.0 - 1) && !is_item_key(own::ITEM_PASTE.0 + 1));
    // An open menu's own item is what a key acts on.
    let state = selecting(&at_a_shop(), HELM, "Bronze Helm");
    let mut h = open(&state);
    h.ui.windows.item_menu = Some(pyreal_horizon::ui::panels::pad_items::ItemMenu {
        item: state.pack[0].clone(),
        at: pyreal_horizon::draw::Rect::new(200.0, 200.0, 1.0, 1.0),
        world: false,
        window: Some(WindowId::Inventory),
    });
    h.frame(&state);
    assert!(h.ui.windows.menu_keys.contains(&own::ITEM_SELL.0));
    h.ui.windows.menu_key_pressed = Some(own::ITEM_SELL.0);
    let out = h.frame(&state);
    assert!(out.requests.contains(&sells(SWORD)), "{:?}", out.requests);
}
