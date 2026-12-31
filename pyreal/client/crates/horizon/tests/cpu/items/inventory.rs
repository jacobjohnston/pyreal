//! The inventory's tiles do what the game's item lists do: a drag lands on a slot, a pack or the
//! character, and a double-click uses the item.

use pyreal_client_contract::view::DropTarget;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::pad::{PadDriver, PadSettings};
use pyreal_horizon::ui::game::{GameState, Item};
use pyreal_horizon::ui::input::PadHints;
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_input::pad::{PadButton, PadState};
use pyreal_primitives::ObjectId;
use pyreal_rules::slots::loc;

use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);
const POTION: ObjectId = ObjectId(0x8000_0010);
const HELM: ObjectId = ObjectId(0x8000_0011);
const SACK: ObjectId = ObjectId(0x8000_0012);

fn item(id: ObjectId, name: &str) -> Item {
    Item {
        id,
        name: name.into(),
        ac_icon: None,
        underlay: None,
        overlay: None,
        stack: Some(1),
        worn: 0,
        equip_locations: 0,
        useability: 0,
        ammo_type: 0,
        attuned: false,
        wcid: 0,
        container: false,
        decoration: None,
        cooldown: None,
        safety: Default::default(),
    }
}

fn carrying() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        player_id: Some(ME),
        pack: vec![item(POTION, "Potion"), item(HELM, "Helm")],
        side_packs: vec![(item(SACK, "Sack"), Vec::new())],
        ..GameState::default()
    }
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// The rectangle of the last drop zone asking for `target`.
fn zone(h: &Harness, target: impl Fn(&DropTarget) -> bool) -> Rect {
    h.ui.drops
        .iter()
        .rev()
        .find(|(_, t)| matches!(t, Some(Drop::Target(d)) if target(d)))
        .map(|(r, _)| *r)
        .expect("the zone is on screen")
}

fn slot(index: u32) -> impl Fn(&DropTarget) -> bool {
    move |t| matches!(t, DropTarget::ItemListSlot { index: i, container, .. } if *i == index && *container == ME)
}

fn drag(h: &mut Harness, state: &GameState, from: (f32, f32), to: (f32, f32)) -> Vec<UiRequest> {
    h.move_to(from.0, from.1);
    h.press();
    h.frame(state);
    h.move_to(to.0, to.1);
    h.frame(state);
    h.release();
    h.frame(state).requests
}

fn open(windows: &[WindowId]) -> (Harness, GameState) {
    let state = carrying();
    let mut h = Harness::new(Default::default());
    for w in windows {
        h.ui.windows.open(*w, -1.0);
    }
    h.frame(&state);
    h.frame(&state);
    (h, state)
}

#[test]
fn a_drag_onto_another_slot_places_the_item_there() {
    let (mut h, state) = open(&[WindowId::Inventory]);
    let from = centre(zone(&h, slot(0)));
    let to = centre(zone(&h, slot(1)));
    let requests = drag(&mut h, &state, from, to);
    assert!(
        requests.iter().any(|r| matches!(
            r,
            UiRequest::DragDrop { item, target: DropTarget::ItemListSlot { index: 1, under: Some(u), .. } }
                if *item == POTION && *u == HELM
        )),
        "{requests:?}"
    );
}

#[test]
fn a_drag_onto_a_side_packs_tab_puts_the_item_in_that_pack() {
    let (mut h, state) = open(&[WindowId::Inventory]);
    let from = centre(zone(&h, slot(0)));
    let to = centre(zone(&h, |t| *t == DropTarget::Container(SACK)));
    let requests = drag(&mut h, &state, from, to);
    assert!(
        requests.contains(&UiRequest::DragDrop {
            item: POTION,
            target: DropTarget::Container(SACK)
        }),
        "{requests:?}"
    );
}

#[test]
fn what_is_dropped_is_selected() {
    let (mut h, state) = open(&[WindowId::Inventory]);
    let from = centre(zone(&h, slot(0)));
    let to = centre(zone(&h, |t| *t == DropTarget::Container(SACK)));
    let requests = drag(&mut h, &state, from, to);
    assert!(
        requests.contains(&UiRequest::Select(POTION)),
        "{requests:?}"
    );
    // Let go over the world too.
    let (mut h, state) = open(&[WindowId::Inventory]);
    let from = centre(zone(&h, slot(0)));
    let requests = drag(&mut h, &state, from, (300.0, 500.0));
    assert!(
        requests.contains(&UiRequest::DragDrop {
            item: POTION,
            target: DropTarget::World
        }) && requests.contains(&UiRequest::Select(POTION)),
        "{requests:?}"
    );
}

/// An item carried over the world keeps the world's pick under the pointer, so what a drop would
/// reach is lit; over a window it does not, and nothing is carried once it is let go.
#[test]
fn an_item_carried_over_the_world_keeps_the_world_hover() {
    let (mut h, state) = open(&[WindowId::Inventory]);
    let from = centre(zone(&h, slot(0)));
    let over_pack = centre(zone(&h, slot(1)));
    h.move_to(from.0, from.1);
    h.press();
    h.frame(&state);
    h.move_to(over_pack.0, over_pack.1);
    h.frame(&state);
    assert!(
        h.ui.pointer_over_ui && !h.ui.drag_over_world,
        "over the inventory the interface has the pointer"
    );
    h.move_to(300.0, 500.0);
    h.frame(&state);
    assert!(
        h.ui.drag_over_world,
        "over the world the item in hand lets the world's pick follow the pointer"
    );
    h.release();
    let requests = h.frame(&state).requests;
    assert!(
        requests.contains(&UiRequest::DragDrop {
            item: POTION,
            target: DropTarget::World
        }),
        "{requests:?}"
    );
    assert!(!h.ui.drag_over_world, "nothing is carried after the drop");
}

#[test]
fn a_drag_onto_the_character_wears_the_item() {
    let (mut h, state) = open(&[WindowId::Character, WindowId::Inventory]);
    let from = centre(zone(&h, slot(1)));
    let to = centre(zone(&h, |t| matches!(t, DropTarget::EquipCanvas)));
    let requests = drag(&mut h, &state, from, to);
    assert!(
        requests.iter().any(|r| matches!(r, UiRequest::DragDrop { item, target: DropTarget::EquipCanvas } if *item == HELM)),
        "{requests:?}"
    );
}

#[test]
fn a_double_click_on_a_tile_uses_the_item() {
    let (mut h, state) = open(&[WindowId::Inventory]);
    let (x, y) = centre(zone(&h, slot(0)));
    h.move_to(x, y);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    h.press();
    h.input.double = true;
    let out = h.frame(&state);
    assert!(
        out.requests.contains(&UiRequest::Use(POTION)),
        "{:?}",
        out.requests
    );
}

/// The pad's A held (`down`) or not this frame with the focus `at`, as gamepad mode drives the
/// interface with it, and then the interface's frame: what it asked for.
fn pad_a(
    h: &mut Harness,
    state: &GameState,
    pad: &mut (PadDriver, bool),
    down: bool,
    at: (f32, f32),
) -> Vec<UiRequest> {
    let mut buttons = PadState::default();
    buttons.set(PadButton::South, down);
    let step = pad
        .0
        .step(Some(buttons), &PadSettings::default(), 1.0 / 60.0);
    h.move_to(at.0, at.1);
    pyreal_horizon::pad::confirm(&step, &mut pad.1, &mut h.input, &mut h.ui.drag);
    if h.ui.drag.is_none() {
        pad.1 = false;
    }
    h.input.pad.carrying = pad.1;
    h.frame(state).requests
}

#[test]
fn with_the_pad_an_item_picked_up_where_another_was_put_down_from_is_carried_not_used() {
    let (mut h, state) = open(&[WindowId::Inventory]);
    h.input.pad.mode = Some(PadHints::Cursor);
    let first = centre(zone(&h, slot(0)));
    let second = centre(zone(&h, slot(1)));
    let mut pad = (PadDriver::default(), false);
    // The potion lifted from the first place, carried to the second and put down: it is moved
    // and selected.
    pad_a(&mut h, &state, &mut pad, true, first);
    pad_a(&mut h, &state, &mut pad, false, first);
    assert!(pad.1, "carried");
    pad_a(&mut h, &state, &mut pad, false, second);
    let put = pad_a(&mut h, &state, &mut pad, true, second);
    assert!(
        put.iter()
            .any(|r| matches!(r, UiRequest::DragDrop { item, .. } if *item == POTION))
            && put.contains(&UiRequest::Select(POTION)),
        "{put:?}"
    );
    pad_a(&mut h, &state, &mut pad, false, second);
    // The game has moved it: the helm is first now, and A there lifts the helm.
    let moved = GameState {
        pack: vec![item(HELM, "Helm"), item(POTION, "Potion")],
        ..carrying()
    };
    h.frame(&moved);
    let press = pad_a(&mut h, &moved, &mut pad, true, first);
    assert!(
        !press
            .iter()
            .any(|r| matches!(r, UiRequest::Use(_) | UiRequest::ExecuteTargetItem(_))),
        "a second press where the first was is no double-click: {press:?}"
    );
    pad_a(&mut h, &moved, &mut pad, false, first);
    assert!(
        pad.1
            && h.ui
                .drag
                .as_ref()
                .is_some_and(|d| d.item == HELM && d.active),
        "the helm is carried"
    );
}

#[test]
fn an_item_dropped_on_the_salvage_window_is_offered_to_it() {
    let (mut h, mut state) = open(&[WindowId::Inventory]);
    state.salvage = Some((ObjectId(0x8000_0099), Vec::new()));
    h.frame(&state);
    h.frame(&state);
    let from = centre(zone(&h, slot(0)));
    let to =
        h.ui.drops
            .iter()
            .rev()
            .find(|(_, d)| *d == Some(Drop::Salvage))
            .map(|(r, _)| centre(*r))
            .expect("the salvage window takes drops");
    h.move_to(from.0, from.1);
    h.press();
    h.frame(&state);
    h.move_to(to.0, to.1);
    h.frame(&state);
    h.release();
    let out = h.frame(&state);
    assert!(
        out.requests.contains(&UiRequest::SalvageList(
            pyreal_client_contract::panels::salvage::SalvageAction::Add(POTION)
        )),
        "{:?}",
        out.requests
    );
}

#[test]
fn a_drag_onto_the_shortcut_bar_makes_a_shortcut_in_that_slot() {
    let (mut h, state) = open(&[WindowId::Inventory]);
    let from = centre(zone(&h, slot(0)));
    let to =
        h.ui.hud
            .drop_slots
            .iter()
            .find(|(_, s)| *s == 3)
            .map(|(r, _)| centre(*r))
            .expect("shortcut slot 3 is on screen");
    let requests = drag(&mut h, &state, from, to);
    assert!(
        requests.contains(&UiRequest::DragDrop {
            item: POTION,
            target: DropTarget::ShortcutSlot(3)
        }),
        "{requests:?}"
    );
}

#[test]
fn a_drag_onto_a_locked_shortcut_bar_still_makes_a_shortcut() {
    let (mut h, state) = open(&[WindowId::Inventory]);
    h.ui.options.bars_locked = true;
    h.frame(&state);
    let from = centre(zone(&h, slot(0)));
    let to =
        h.ui.hud
            .drop_slots
            .iter()
            .find(|(_, s)| *s == 3)
            .map(|(r, _)| centre(*r))
            .expect("shortcut slot 3 is on screen");
    let requests = drag(&mut h, &state, from, to);
    assert!(
        requests.contains(&UiRequest::DragDrop {
            item: POTION,
            target: DropTarget::ShortcutSlot(3)
        }),
        "{requests:?}"
    );
}

#[test]
fn a_click_on_a_tile_selects_its_item() {
    let (mut h, state) = open(&[WindowId::Inventory]);
    let (x, y) = centre(zone(&h, slot(1)));
    h.move_to(x, y);
    h.press();
    let pressed = h.frame(&state).requests;
    assert!(
        !pressed.contains(&UiRequest::Select(HELM)),
        "the press alone selects nothing: it may be the start of a drag"
    );
    h.release();
    let released = h.frame(&state).requests;
    assert!(released.contains(&UiRequest::Select(HELM)), "{released:?}");
}

#[test]
fn the_grid_shows_whole_rows_above_the_foot_and_scrolls_to_the_rest() {
    let mut state = carrying();
    state.pack_capacity = Some(102);
    state.pack = (0..102)
        .map(|n| item(ObjectId(0x8000_1000 + n), "Gem"))
        .collect();
    let mut h = Harness::new(Default::default());
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(&state);
    h.frame(&state);
    let slots: Vec<Rect> =
        h.ui.drops
            .iter()
            .filter(|(_, t)| matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { .. }))))
            .map(|(r, _)| *r)
            .collect();
    let lowest = slots.iter().map(|r| r.bottom()).fold(0.0, f32::max);
    let highest = slots.iter().map(|r| r.y).fold(f32::MAX, f32::min);
    let rows_shown = slots.len() / 8;
    assert!(
        rows_shown < 13,
        "a pack of 102 is more than one screen of rows"
    );
    assert_eq!(slots.len() % 8, 0, "only whole rows are shown");
    // The wheel over the grid brings the last row up, and it is drawn whole too.
    h.move_to(centre(slots[0]).0, centre(slots[0]).1);
    for _ in 0..20 {
        h.input.wheel = -1.0;
        h.frame(&state);
    }
    let scrolled: Vec<Rect> = h
        .ui
        .drops
        .iter()
        .filter(|(_, t)| matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { index, .. })) if *index >= 96))
        .map(|(r, _)| *r)
        .collect();
    assert!(!scrolled.is_empty(), "the last row is reached");
    for r in &scrolled {
        assert!(r.y >= highest - 0.5 && r.bottom() <= lowest + 0.5, "{r:?}");
    }
}

#[test]
fn the_burden_is_worded_as_a_percentage() {
    assert_eq!(pyreal_horizon::ui::panels::burden_percent(0.5), "50%");
    assert_eq!(pyreal_horizon::ui::panels::burden_percent(1.234), "123%");
}

#[test]
fn a_weapon_dropped_on_the_shield_slot_is_asked_for_there_for_the_other_hand() {
    let shield = loc::SHIELD;
    let (mut h, state) = wearing(&[("Sword", loc::MELEE_WEAPON)]);
    let requests = drag_onto(
        &mut h,
        &state,
        0,
        |t| matches!(t, DropTarget::EquipLocation { mask, .. } if *mask == shield),
    );
    assert!(
        requests.iter().any(|r| matches!(
            r,
            UiRequest::DragDrop { item, target: DropTarget::EquipLocation { mask, .. } }
                if *item == worn_item(0) && *mask == shield
        )),
        "{requests:?}"
    );
}

/// The id of the `i`th thing [`wearing`] carries.
fn worn_item(i: u32) -> ObjectId {
    ObjectId(0x8000_0100 + i)
}

/// The character and inventory windows open, carrying one thing for each of `things`, each
/// going in its places.
fn wearing(things: &[(&str, u32)]) -> (Harness, GameState) {
    let pack = things
        .iter()
        .zip(0..)
        .map(|((name, places), i)| Item {
            equip_locations: *places,
            ..item(worn_item(i), name)
        })
        .collect();
    let state = GameState { pack, ..carrying() };
    let mut h = Harness::new(Default::default());
    h.ui.windows.open(WindowId::Character, -1.0);
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(&state);
    h.frame(&state);
    (h, state)
}

/// Pick up the thing in pack slot `from`, and answer with the zone asking for `target` while it
/// is being dragged.
fn zone_while_dragging(
    h: &mut Harness,
    state: &GameState,
    from: u32,
    target: impl Fn(&DropTarget) -> bool,
) -> Rect {
    let (x, y) = centre(zone(h, slot(from)));
    h.move_to(x, y);
    h.press();
    h.frame(state);
    h.move_to(x + 30.0, y + 30.0);
    h.frame(state);
    zone(h, target)
}

/// Drag the thing in pack slot `from` onto the zone asking for `target`, found while it is being
/// dragged, and answer with what was asked for.
fn drag_onto(
    h: &mut Harness,
    state: &GameState,
    from: u32,
    target: impl Fn(&DropTarget) -> bool,
) -> Vec<UiRequest> {
    let to = centre(zone_while_dragging(h, state, from, target));
    h.move_to(to.0, to.1);
    h.frame(state);
    h.release();
    h.frame(state).requests
}

/// The equipment slot drop for `mask` on `side`.
fn at(mask: u32, side: u32) -> impl Fn(&DropTarget) -> bool {
    move |t| *t == DropTarget::EquipLocation { mask, side }
}

#[test]
fn jewellery_and_what_is_held_go_in_the_slot_they_are_dropped_on_and_on_its_side() {
    use pyreal_horizon::ui::panels::slot_drop;
    let slot_of = |mask, side| Some(DropTarget::EquipLocation { mask, side });
    for (mask, side, places) in [
        (loc::FINGER_WEAR_LEFT, 1, loc::FINGER_WEAR),
        (loc::FINGER_WEAR_RIGHT, 2, loc::FINGER_WEAR),
        (loc::WRIST_WEAR_LEFT, 1, loc::WRIST_WEAR),
        (loc::WRIST_WEAR_RIGHT, 2, loc::WRIST_WEAR),
        (loc::NECK_WEAR, 0, loc::NECK_WEAR),
        (loc::TRINKET_ONE, 0, loc::TRINKET_ONE),
        (loc::SIGIL_TWO, 0, loc::SIGIL),
        (loc::WEAPON_READY_SLOT, 0, loc::MELEE_WEAPON),
        (
            loc::WEAPON_READY_SLOT,
            0,
            loc::MISSILE_WEAPON | loc::TWO_HANDED,
        ),
        (loc::MISSILE_AMMO, 0, loc::MISSILE_AMMO),
        (loc::SHIELD, 0, loc::SHIELD),
        (loc::SHIELD, 0, loc::MELEE_WEAPON),
    ] {
        assert_eq!(slot_drop(mask, places), slot_of(mask, side), "{mask:#010X}");
    }
    // What does not go there falls to the figure, and so do clothing and armour wherever dropped.
    for (mask, places) in [
        (loc::NECK_WEAR, loc::FINGER_WEAR),
        (loc::FINGER_WEAR_LEFT, loc::WRIST_WEAR),
        (loc::WRIST_WEAR_RIGHT, loc::NECK_WEAR),
        (loc::SHIELD, loc::FINGER_WEAR),
        (loc::WEAPON_READY_SLOT, loc::SHIELD),
        (loc::FINGER_WEAR_RIGHT, 0),
        (loc::HEAD_WEAR, loc::HEAD_WEAR),
        (loc::CHEST_ARMOR, loc::CHEST_ARMOR | loc::UPPER_ARM_ARMOR),
        (loc::CHEST_WEAR, loc::CHEST_WEAR),
    ] {
        assert_eq!(
            slot_drop(mask, places),
            None,
            "{mask:#010X} for {places:#010X}"
        );
    }
}

#[test]
fn a_ring_bracelet_necklace_and_trinket_dragged_onto_their_slots_go_on_there() {
    let things = [
        ("Ring", loc::FINGER_WEAR),
        ("Bracelet", loc::WRIST_WEAR),
        ("Necklace", loc::NECK_WEAR),
        ("Trinket", loc::TRINKET_ONE),
    ];
    for (i, mask, side) in [
        (0, loc::FINGER_WEAR_LEFT, 1),
        (0, loc::FINGER_WEAR_RIGHT, 2),
        (1, loc::WRIST_WEAR_LEFT, 1),
        (1, loc::WRIST_WEAR_RIGHT, 2),
        (2, loc::NECK_WEAR, 0),
        (3, loc::TRINKET_ONE, 0),
    ] {
        let (mut h, state) = wearing(&things);
        let requests = drag_onto(&mut h, &state, i, at(mask, side));
        assert!(
            requests.contains(&UiRequest::DragDrop {
                item: worn_item(i),
                target: DropTarget::EquipLocation { mask, side },
            }),
            "{mask:#010X}: {requests:?}"
        );
    }
}

#[test]
fn a_ring_dragged_onto_the_necklace_slot_falls_to_the_figure_which_refuses_it() {
    let things = [("Necklace", loc::NECK_WEAR), ("Ring", loc::FINGER_WEAR)];
    // Where the necklace's slot is, found by dragging the necklace there.
    let (mut h, state) = wearing(&things);
    let neck = centre(zone_while_dragging(
        &mut h,
        &state,
        0,
        at(loc::NECK_WEAR, 0),
    ));
    let (mut h, state) = wearing(&things);
    let from = centre(zone(&h, slot(1)));
    let requests = drag(&mut h, &state, from, neck);
    assert!(
        requests.contains(&UiRequest::DragDrop {
            item: worn_item(1),
            target: DropTarget::EquipCanvas,
        }),
        "{requests:?}"
    );
}
