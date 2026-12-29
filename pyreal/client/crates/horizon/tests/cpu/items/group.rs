//! Several items picked at once: Ctrl and Shift clicks, the bar that moves, gives or drops the
//! group as one item run, the question before a give, and a world that turns it off.

use pyreal_client_contract::view::{
    DropTarget, ItemRunKind, ItemRunProgress, ItemStep, SellSafety, SlotDecoration,
};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Item, Relation, Target};
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::panels::marks::{self, Mark};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::item_type;

use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);
const CRIER: ObjectId = ObjectId(0x5000_0099);
const SWORD: ObjectId = ObjectId(0x8000_0201);
const HELM: ObjectId = ObjectId(0x8000_0202);
const BOOTS: ObjectId = ObjectId(0x8000_0203);
const RING: ObjectId = ObjectId(0x8000_0204);
const SACK: ObjectId = ObjectId(0x8000_0205);
const GEM: ObjectId = ObjectId(0x8000_0206);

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

fn carrying() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ME),
        pack: vec![
            item(SWORD, "Long Sword", item_type::MELEE_WEAPON),
            item(HELM, "Steel Helm", item_type::ARMOR),
            item(BOOTS, "Leather Boots", item_type::ARMOR),
            item(RING, "Gold Ring", item_type::JEWELRY),
        ],
        pack_capacity: Some(102),
        side_packs: vec![(
            item(SACK, "Sack", item_type::CONTAINER),
            vec![item(GEM, "Ruby", item_type::GEM)],
        )],
        ..GameState::default()
    }
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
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
    centre(r)
}

/// The Sack's tile in the pack column.
fn sack_tile(h: &Harness) -> (f32, f32) {
    let r =
        h.ui.drops
            .iter()
            .rev()
            .find(|(_, t)| matches!(t, Some(Drop::Target(DropTarget::Container(c))) if *c == SACK))
            .map(|(r, _)| *r)
            .expect("the sack is on screen");
    centre(r)
}

fn open(state: &GameState) -> Harness {
    let mut h = Harness::new(Default::default());
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(state);
    h.frame(state);
    h
}

/// A click at `at` with Ctrl and Shift as given.
fn click(
    h: &mut Harness,
    state: &GameState,
    at: (f32, f32),
    ctrl: bool,
    shift: bool,
) -> Vec<UiRequest> {
    h.move_to(at.0, at.1);
    h.input.ctrl = ctrl;
    h.input.shift = shift;
    h.press();
    let mut asked = h.frame(state).requests;
    h.release();
    asked.extend(h.frame(state).requests);
    h.input.ctrl = false;
    h.input.shift = false;
    asked.extend(h.frame(state).requests);
    asked
}

/// The bar's buttons, left to right: 28 high, on the lowest row of such buttons.
fn bar(h: &Harness) -> Vec<Rect> {
    let inside =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Inventory)
            .map(|(_, r)| r)
            .expect("the inventory");
    let mut stops: Vec<Rect> = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.h - 28.0).abs() < 0.5 && inside.contains(r.x, r.y))
        .collect();
    let low = stops.iter().map(|r| r.y).fold(f32::MIN, f32::max);
    stops.retain(|r| (r.y - low).abs() < 0.5);
    stops.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap());
    stops
}

#[test]
fn ctrl_clicks_pick_a_group_without_touching_the_selection_and_a_plain_click_narrows_it() {
    let state = carrying();
    let mut h = open(&state);
    let asked = {
        let at = slot(&h, 1);
        click(&mut h, &state, at, true, false)
    };
    assert!(
        !asked.iter().any(|r| matches!(r, UiRequest::Select(_))),
        "a Ctrl click picks, not selects: {asked:?}"
    );
    {
        let at = slot(&h, 2);
        click(&mut h, &state, at, true, false)
    };
    assert_eq!(h.ui.windows.picked, [HELM, BOOTS]);
    // Ctrl on a picked one takes it out, and back in.
    {
        let at = slot(&h, 2);
        click(&mut h, &state, at, true, false)
    };
    assert_eq!(h.ui.windows.picked, [HELM]);
    {
        let at = slot(&h, 2);
        click(&mut h, &state, at, true, false)
    };
    // A plain click on one of the group selects it and narrows the group to it.
    let asked = {
        let at = slot(&h, 1);
        click(&mut h, &state, at, false, false)
    };
    assert!(asked.contains(&UiRequest::Select(HELM)), "{asked:?}");
    assert!(h.ui.windows.picked.is_empty());
}

#[test]
fn a_shift_click_picks_the_run_from_the_last_click_in_grid_order() {
    let mut state = carrying();
    let mut h = open(&state);
    // The selected item starts the group, as the first click of a pick does.
    {
        let at = slot(&h, 0);
        click(&mut h, &state, at, false, false)
    };
    state.target = Some(Target {
        id: SWORD,
        name: "Long Sword".into(),
        ..Target::default()
    });
    {
        let at = slot(&h, 2);
        click(&mut h, &state, at, false, true)
    };
    assert_eq!(h.ui.windows.picked, [SWORD, HELM, BOOTS]);
    // Backwards from the same anchor, with Ctrl added to what is there.
    {
        let at = slot(&h, 3);
        click(&mut h, &state, at, true, false)
    };
    assert_eq!(h.ui.windows.picked, [SWORD, HELM, BOOTS, RING]);
}

#[test]
fn move_to_pack_sends_one_item_run_and_a_drag_onto_a_pack_moves_the_group() {
    let state = carrying();
    let mut h = open(&state);
    {
        let at = slot(&h, 1);
        click(&mut h, &state, at, true, false)
    };
    {
        let at = slot(&h, 2);
        click(&mut h, &state, at, true, false)
    };
    // The drag of one of them onto the Sack moves both.
    let from = slot(&h, 1);
    h.move_to(from.0, from.1);
    h.press();
    h.frame(&state);
    let to = sack_tile(&h);
    h.move_to(to.0, to.1);
    h.frame(&state);
    h.release();
    let asked = h.frame(&state).requests;
    let run = UiRequest::ItemRun {
        kind: ItemRunKind::Move,
        steps: vec![
            ItemStep::Move {
                item: HELM,
                container: SACK,
            },
            ItemStep::Move {
                item: BOOTS,
                container: SACK,
            },
        ],
    };
    assert!(asked.contains(&run), "{asked:?}");
    assert!(
        !asked
            .iter()
            .any(|r| matches!(r, UiRequest::DragDrop { .. })),
        "no single move goes as well: {asked:?}"
    );
    assert!(h.ui.windows.picked.is_empty());
}

#[test]
fn give_asks_first_leaves_out_keep_items_and_sends_the_rest_on_yes() {
    let mut state = carrying();
    let mut h = open(&state);
    let sword = marks::carried(&state)
        .find(|i| i.id == SWORD)
        .cloned()
        .unwrap();
    h.ui.windows.marks.set(&sword, Some(Mark::Keep));
    for i in [0, 1, 2] {
        {
            let at = slot(&h, i);
            click(&mut h, &state, at, true, false)
        };
    }
    state.target = Some(Target {
        id: CRIER,
        name: "Town Crier".into(),
        relation: Relation::Npc,
        ..Target::default()
    });
    h.frame(&state);
    let give = centre(bar(&h)[1]);
    click(&mut h, &state, give, false, false);
    let asked =
        h.ui.windows
            .group_asked
            .clone()
            .expect("the question is up");
    assert_eq!(
        asked.text,
        "Give 2 items to Town Crier: Steel Helm and Leather Boots. Left out: Long Sword (marked Keep). You cannot take back what you give."
    );
    assert_eq!(asked.yes, "Give 2");
    // Enter says yes.
    h.input.keys.push(vk::ENTER);
    let out = h.frame(&state);
    let run = UiRequest::ItemRun {
        kind: ItemRunKind::Give,
        steps: vec![
            ItemStep::Give {
                item: HELM,
                target: CRIER,
            },
            ItemStep::Give {
                item: BOOTS,
                target: CRIER,
            },
        ],
    };
    assert!(out.requests.contains(&run), "{:?}", out.requests);
}

#[test]
fn giving_a_group_leaves_out_an_equipment_sets_pieces() {
    use pyreal_horizon::ui::panels::equipment_sets::{Choice, EquipmentSet, SetSlot};
    let mut state = carrying();
    let mut h = open(&state);
    h.ui.windows.equipment_sets.sets = vec![EquipmentSet {
        id: 1,
        name: "Tank".into(),
        slots: vec![SetSlot {
            location: pyreal_rules::slots::loc::MELEE_WEAPON,
            choice: Choice::Wear,
            item: Some(SWORD),
            name: "Long Sword".into(),
        }],
    }];
    for i in [0, 1, 2] {
        let at = slot(&h, i);
        click(&mut h, &state, at, true, false);
    }
    state.target = Some(Target {
        id: CRIER,
        name: "Town Crier".into(),
        relation: Relation::Npc,
        ..Target::default()
    });
    h.frame(&state);
    let give = centre(bar(&h)[1]);
    click(&mut h, &state, give, false, false);
    let asked = h.ui.windows.group_asked.clone().expect("a question");
    assert_eq!(asked.yes, "Give 2");
    assert!(
        asked
            .text
            .contains(" Left out: Long Sword (in an equipment set)."),
        "{}",
        asked.text
    );
}

#[test]
fn a_run_shows_its_progress_and_stop_stops_it() {
    let mut state = carrying();
    state.item_run = Some(ItemRunProgress {
        kind: ItemRunKind::Drop,
        done: 1,
        total: 4,
    });
    let mut h = open(&state);
    let stop = *bar(&h).last().expect("the Stop button");
    let asked = click(&mut h, &state, centre(stop), false, false);
    assert!(asked.contains(&UiRequest::StopItemRun), "{asked:?}");
}

#[test]
fn a_world_that_turns_it_off_leaves_ctrl_clicks_selecting_one_item() {
    let mut state = carrying();
    let mut policy = pyreal_plugin_api::WorldPolicy::unpublished();
    policy
        .features
        .insert("multi_select".into(), pyreal_plugin_api::FeatureRule::Deny);
    state.world_policy = std::sync::Arc::new(policy);
    let mut h = open(&state);
    {
        let at = slot(&h, 1);
        click(&mut h, &state, at, true, false)
    };
    let asked = {
        let at = slot(&h, 2);
        click(&mut h, &state, at, true, false)
    };
    assert!(asked.contains(&UiRequest::Select(BOOTS)), "{asked:?}");
    assert!(h.ui.windows.picked.is_empty());
}

/// The main pack's grid tile `index`.
fn tile(h: &Harness, index: u32) -> Rect {
    let (x, y) = slot(h, index);
    let r =
        h.ui.drops
            .iter()
            .rev()
            .find(|(r, t)| r.contains(x, y) && matches!(t, Some(Drop::Target(_))))
            .map(|(r, _)| *r)
            .expect("the slot is on screen");
    Rect::new(r.x, r.y, r.w, r.w)
}

/// The brightest of the selection glow's light inside `r` this frame, `0` where it is unlit.
fn glow_in(h: &Harness, r: Rect) -> u32 {
    use pyreal_horizon::ui::kit::SELECT_GLOW;
    h.list
        .quads
        .iter()
        .filter(|q| {
            q.colour & 0x00FF_FFFF == SELECT_GLOW & 0x00FF_FFFF
                && q.dst.x >= r.x - 0.5
                && q.dst.y >= r.y - 0.5
                && q.dst.right() <= r.right() + 0.5
                && q.dst.bottom() <= r.bottom() + 0.5
        })
        .map(|q| q.colour >> 24)
        .max()
        .unwrap_or(0)
}

#[test]
fn the_selection_and_a_group_s_picked_items_glow_and_the_rest_do_not() {
    let mut state = carrying();
    state.target = Some(Target {
        id: SWORD,
        name: "Long Sword".into(),
        ..Target::default()
    });
    let mut h = open(&state);
    h.ui.windows.picked = vec![HELM, BOOTS];
    h.frame(&state);
    let (sword, helm, boots, ring) = (
        glow_in(&h, tile(&h, 0)),
        glow_in(&h, tile(&h, 1)),
        glow_in(&h, tile(&h, 2)),
        glow_in(&h, tile(&h, 3)),
    );
    assert!(sword > 0, "the selection glows");
    assert!(helm > 0 && boots > 0, "the group glows: {helm} {boots}");
    assert_eq!(ring, 0, "an unpicked, unselected item does not");
    assert!(sword > helm, "the selection a little more: {sword} {helm}");
    // A lone pick is no group, and nothing glows once the selection goes.
    h.ui.windows.picked = vec![HELM];
    state.target = None;
    h.frame(&state);
    for i in 0..4 {
        assert_eq!(glow_in(&h, tile(&h, i)), 0, "slot {i}");
    }
}

#[test]
fn a_drag_of_a_picked_item_carries_the_group_s_count_and_a_lone_drag_none() {
    use pyreal_horizon::ui::GROUP_BADGE;
    let state = carrying();
    let badge = |h: &Harness| h.list.quads.iter().any(|q| q.colour == GROUP_BADGE);
    for (picked, counted) in [(vec![HELM, BOOTS, RING], true), (Vec::new(), false)] {
        let mut h = open(&state);
        h.ui.windows.picked = picked;
        let from = slot(&h, 1);
        h.move_to(from.0, from.1);
        h.press();
        h.frame(&state);
        h.move_to(from.0 + 200.0, from.1 + 40.0);
        h.frame(&state);
        assert_eq!(badge(&h), counted);
        h.release();
        h.frame(&state);
        h.frame(&state);
        assert!(!badge(&h), "the badge goes with the drag");
    }
}
