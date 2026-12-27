//! Equipment sets, the Character window's Sets tab: New makes a set of what is held and worn,
//! Equip puts it on, and a set dragged to the shortcut bar is put on by a click
//! or its key, with RynthSuite on or off. Sets and their bar slots are kept per character.

use pyreal_client_contract::view::{EquipSet, EquipSetSlot};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Item, Shortcut};
use pyreal_horizon::ui::Outcome;
use pyreal_primitives::ObjectId;
use pyreal_rules::slots::loc;

use crate::Harness;

const SWORD: ObjectId = ObjectId(0x8000_0601);
const SHIELD: ObjectId = ObjectId(0x8000_0602);
const DAGGER: ObjectId = ObjectId(0x8000_0603);
/// The first shortcut bar slot's key action; slot `n` is this plus `n`.
const SLOT_KEY: u32 = 0x1000_0042;

fn item(id: ObjectId, name: &str, valid: u32, worn: u32) -> Item {
    Item {
        id,
        name: name.into(),
        equip_locations: valid,
        worn,
        ..Item::default()
    }
}

/// A character holding a Long Sword and a Kite Shield, with a Dagger in its pack.
fn armed() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ObjectId(0x5000_0001)),
        equipped: vec![
            item(SWORD, "Long Sword", loc::MELEE_WEAPON, loc::MELEE_WEAPON),
            item(SHIELD, "Kite Shield", loc::SHIELD, loc::SHIELD),
        ],
        pack: vec![item(DAGGER, "Dagger", loc::MELEE_WEAPON, 0)],
        ..GameState::default()
    }
}

fn control(h: &Harness, label: &str) -> Rect {
    let c = &h.ui.windows.equipment_sets.controls;
    c.iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| {
            let names: Vec<&String> = c.iter().map(|(l, _)| l).collect();
            panic!("no {label:?} in {names:?}")
        })
        .1
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// Click `r`; what the frames of the click asked for.
fn click_at(h: &mut Harness, state: &GameState, r: Rect) -> Vec<UiRequest> {
    let (x, y) = centre(r);
    h.move_to(x, y);
    let mut asked = h.frame(state).requests;
    h.press();
    asked.extend(h.frame(state).requests);
    h.release();
    asked.extend(h.frame(state).requests);
    asked.extend(h.frame(state).requests);
    asked
}

fn click(h: &mut Harness, state: &GameState, label: &str) -> Vec<UiRequest> {
    let r = control(h, label);
    click_at(h, state, r)
}

/// Drag from `from` to `to`; what each frame of it asked for, together.
fn drag(h: &mut Harness, state: &GameState, from: Rect, to: Rect) -> Outcome {
    let mut all = Outcome::default();
    let (x, y) = centre(from);
    h.move_to(x, y);
    all.requests.extend(h.frame(state).requests);
    h.press();
    all.requests.extend(h.frame(state).requests);
    let (tx, ty) = centre(to);
    h.move_to((x + tx) / 2.0, (y + ty) / 2.0);
    all.requests.extend(h.frame(state).requests);
    h.move_to(tx, ty);
    all.requests.extend(h.frame(state).requests);
    h.release();
    all.requests.extend(h.frame(state).requests);
    all.requests.extend(h.frame(state).requests);
    all
}

fn slot_rect(h: &Harness, slot: u32) -> Rect {
    h.ui.hud
        .drop_slots
        .iter()
        .find(|(_, s)| *s == slot)
        .map(|(r, _)| *r)
        .expect("the slot is on screen")
}

/// The sets asked to be put on.
fn equips(asked: &[UiRequest]) -> Vec<EquipSet> {
    asked
        .iter()
        .filter_map(|r| match r {
            UiRequest::EquipSet(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

fn sword_and_board() -> EquipSet {
    EquipSet {
        name: "Sword and Board".into(),
        slots: vec![
            EquipSetSlot {
                location: loc::MELEE_WEAPON,
                item: Some(SWORD),
                name: "Long Sword".into(),
            },
            EquipSetSlot {
                location: loc::SHIELD,
                item: Some(SHIELD),
                name: "Kite Shield".into(),
            },
        ],
    }
}

/// The Sets tab open, with a set saved from what `state` holds and named "Sword and Board".
fn saved(mut h: Harness, state: &GameState) -> Harness {
    h.frame(state);
    h.ui.windows.show_sets(0.0);
    h.frame(state);
    h.frame(state);
    click(&mut h, state, "New");
    assert_eq!(h.ui.windows.equipment_sets.sets.len(), 1);
    assert!(
        h.ui.windows.equipment_sets.editing.is_some(),
        "a new set opens to be named"
    );
    // The name box holds "Set 1": cleared and typed over.
    click(&mut h, state, "name");
    for _ in 0..8 {
        h.input.keys.push(pyreal_horizon::ui::input::vk::BACK);
        h.frame(state);
    }
    h.input.chars = "Sword and Board".chars().collect();
    h.frame(state);
    click(&mut h, state, "Done");
    assert_eq!(h.ui.windows.equipment_sets.editing, None);
    h
}

#[test]
fn saving_what_is_worn_makes_a_set_and_equip_asks_for_it() {
    let state = armed();
    let mut h = saved(Harness::with_built_in_art(), &state);
    let asked = click(&mut h, &state, "Equip Sword and Board");
    assert_eq!(equips(&asked), [sword_and_board()]);
    // Out of the world, Equip asks for nothing.
    let away = GameState {
        connected: false,
        ..state.clone()
    };
    h.frame(&away);
    assert!(equips(&click(&mut h, &away, "Equip Sword and Board")).is_empty());
}

#[test]
fn an_edited_set_takes_a_dagger_for_the_off_hand_and_can_empty_a_slot() {
    let state = armed();
    let mut h = saved(Harness::with_built_in_art(), &state);
    click(&mut h, &state, "Edit Sword and Board");
    // The shield's row taken off, then the ammunition slot emptied.
    click(&mut h, &state, "Off Hand Take Off");
    click(&mut h, &state, "Ammunition Take Off");
    click(&mut h, &state, "Done");
    let set = &h.ui.windows.equipment_sets.sets[0];
    let asks = set.request();
    let at: Vec<(Option<ObjectId>, u32)> =
        asks.slots.iter().map(|s| (s.item, s.location)).collect();
    assert_eq!(
        at,
        [
            (Some(SWORD), loc::MELEE_WEAPON),
            (None, loc::SHIELD),
            (None, loc::MISSILE_AMMO)
        ]
    );
    // The weapon's row unchecked is left alone; checked again, it wears the sword.
    click(&mut h, &state, "Edit Sword and Board");
    click(&mut h, &state, "Weapon include");
    let set = &h.ui.windows.equipment_sets.sets[0];
    assert!(set.request().slots.iter().all(|s| s.item != Some(SWORD)));
    click(&mut h, &state, "Weapon include");
    click(&mut h, &state, "Done");
    let set = &h.ui.windows.equipment_sets.sets[0];
    assert!(set.request().slots.iter().any(|s| s.item == Some(SWORD)));
    // The dagger put in the off hand by the set's own rule.
    let mut set = set.clone();
    assert!(set.put_held(
        pyreal_horizon::ui::panels::equipment_sets::Held::OffHand,
        &state.pack[0]
    ));
    assert_eq!(
        set.held(pyreal_horizon::ui::panels::equipment_sets::Held::OffHand)
            .map(|s| (s.item, s.location)),
        Some((Some(DAGGER), loc::SHIELD))
    );
}

#[test]
fn a_set_on_the_bar_is_put_on_by_click_and_key_with_rynthsuite_off() {
    let state = armed();
    let h = Harness::new(pyreal_horizon::options::HorizonOptions {
        rynthsuite: false,
        ..Default::default()
    });
    let mut h = saved(h, &state);
    let from = control(&h, "tile Sword and Board");
    let to = slot_rect(&h, 3);
    let out = drag(&mut h, &state, from, to);
    assert!(equips(&out.requests).is_empty(), "a drag puts nothing on");
    assert!(h.ui.windows.bar_set(3).is_some());
    assert_eq!(
        h.ui.windows.bar_button_slots(),
        1 << 3,
        "the runtime leaves the slot be"
    );
    // A click on the slot puts the set on; so does its key, once.
    let slot = slot_rect(&h, 3);
    let asked = click_at(&mut h, &state, slot);
    assert_eq!(equips(&asked), [sword_and_board()]);
    h.input.actions.push(SLOT_KEY + 3);
    let mut asked = h.frame(&state).requests;
    asked.extend(h.frame(&state).requests);
    assert_eq!(equips(&asked), [sword_and_board()]);
    // An item the server puts in the slot wins it; the set stays in the tab.
    let mut taken = state.clone();
    taken.shortcuts = vec![Shortcut {
        index: 3,
        name: "Dagger".into(),
        object: Some(DAGGER),
        spell: None,
        ac_icon: None,
        cooldown: None,
        look: None,
    }];
    h.frame(&taken);
    assert!(h.ui.windows.bar_set(3).is_none());
    assert_eq!(h.ui.windows.equipment_sets.sets.len(), 1);
}

#[test]
fn a_set_on_the_bar_keeps_its_own_tooltip_and_shows_no_item_details() {
    let state = armed();
    let mut h = saved(Harness::new(Default::default()), &state);
    let from = control(&h, "tile Sword and Board");
    let to = slot_rect(&h, 3);
    drag(&mut h, &state, from, to);
    h.ui.windows
        .close(pyreal_horizon::ui::panels::WindowId::Character);
    let (x, y) = centre(slot_rect(&h, 3));
    h.move_to(x, y);
    for _ in 0..40 {
        h.frame(&state);
    }
    assert!(h.ui.windows.item_details().is_empty());
    let (title, lines) = h.ui.hud.shown_tip().expect("the set's tooltip");
    assert_eq!(title, "Sword and Board");
    assert_eq!(lines.first().map(String::as_str), Some("Equipment Set"));
    assert!(lines.iter().any(|l| l.contains("Long Sword")), "{lines:?}");
}

#[test]
fn a_set_in_the_second_row_is_put_on_by_a_click_and_its_key() {
    let state = armed();
    let mut h = saved(Harness::new(Default::default()), &state);
    h.ui.options.action_rows = 2;
    h.frame(&state);
    h.frame(&state);
    let from = control(&h, "tile Sword and Board");
    let slot = slot_rect(&h, 14);
    drag(&mut h, &state, from, slot);
    assert!(h.ui.windows.bar_set(14).is_some());
    let asked = click_at(&mut h, &state, slot);
    assert_eq!(equips(&asked), [sword_and_board()]);
    // The game's own action for the fifteenth slot.
    h.input.actions.push(0x1000_0134);
    let mut asked = h.frame(&state).requests;
    asked.extend(h.frame(&state).requests);
    assert_eq!(equips(&asked), [sword_and_board()]);
}

/// Equipment Sets off: the Sets tab is left out, a set on the bar is neither drawn nor put on by
/// a click or its key, and the runtime may use its slot; the sets are kept and come back on.
#[test]
fn equipment_sets_off_leaves_out_the_sets_tab_and_the_sets_on_the_bar() {
    let state = armed();
    let mut h = saved(Harness::with_built_in_art(), &state);
    let from = control(&h, "tile Sword and Board");
    let to = slot_rect(&h, 3);
    drag(&mut h, &state, from, to);
    assert!(h.ui.windows.bar_set(3).is_some(), "on by default");
    assert_ne!(h.ui.windows.bar_button_slots() & 1 << 3, 0);
    h.ui.options.equipment_sets = false;
    h.frame(&state);
    assert!(h.ui.windows.bar_set(3).is_none());
    assert_eq!(
        h.ui.windows.bar_button_slots() & 1 << 3,
        0,
        "the slot is free"
    );
    // The Sets tab is not drawn, even when asked for.
    h.ui.windows.show_sets(0.0);
    h.ui.windows.equipment_sets.controls.clear();
    h.frame(&state);
    h.frame(&state);
    assert!(h.ui.windows.equipment_sets.controls.is_empty());
    // A click on the slot and its key put nothing on; the slot shows no set's name.
    let slot = slot_rect(&h, 3);
    let mut asked = click_at(&mut h, &state, slot);
    h.input.actions.push(SLOT_KEY + 3);
    asked.extend(h.frame(&state).requests);
    asked.extend(h.frame(&state).requests);
    assert!(equips(&asked).is_empty(), "{asked:?}");
    h.move_to(slot.x + slot.w / 2.0, slot.y + slot.h / 2.0);
    for _ in 0..40 {
        h.frame(&state);
    }
    assert!(
        h.ui.hud
            .shown_tip()
            .is_none_or(|(t, _)| t != "Sword and Board"),
        "no set tooltip"
    );
    // On again, the set and its slot are back.
    assert_eq!(h.ui.windows.equipment_sets.sets.len(), 1);
    h.ui.options.equipment_sets = true;
    h.frame(&state);
    assert!(h.ui.windows.bar_set(3).is_some());
    h.input.actions.push(SLOT_KEY + 3);
    let mut asked = h.frame(&state).requests;
    asked.extend(h.frame(&state).requests);
    assert_eq!(equips(&asked), [sword_and_board()]);
}

#[test]
fn sets_and_their_bar_slots_are_kept_per_character() {
    let dir = std::env::temp_dir().join(format!("pyreal-equipment-sets-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a settings folder");
    let state = armed();
    let mut h = Harness::with_built_in_art();
    h.ui.hud.settings_dir = Some(dir.clone());
    let mut h = saved(h, &state);
    let from = control(&h, "tile Sword and Board");
    let to = slot_rect(&h, 5);
    drag(&mut h, &state, from, to);
    assert!(h.ui.windows.bar_set(5).is_some());
    // The same character comes back to its set, on its slot.
    let mut again = Harness::with_built_in_art();
    again.ui.hud.settings_dir = Some(dir.clone());
    again.frame(&state);
    again.frame(&state);
    let set = again
        .ui
        .windows
        .bar_set(5)
        .expect("the set is on its slot again");
    assert_eq!(set.request(), sword_and_board());
    // Another character on the same world has none.
    let other = GameState {
        name: "Someone Else".into(),
        ..armed()
    };
    let mut theirs = Harness::with_built_in_art();
    theirs.ui.hud.settings_dir = Some(dir.clone());
    theirs.frame(&other);
    assert!(theirs.ui.windows.equipment_sets.sets.is_empty());
    assert!(theirs.ui.windows.bar_set(5).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The tooltip's title over `label`'s control, and whether the pad's focus can land on it.
fn tip_and_focus(h: &mut Harness, state: &GameState, label: &str) -> (Option<String>, bool) {
    let r = control(h, label);
    let (x, y) = centre(r);
    h.move_to(x, y);
    h.frame(state);
    h.frame(state);
    let title = h.ui.windows.tip().map(|(t, _)| t.clone());
    let focus = h.input.nav.last.targets.iter().any(|t| {
        let (cx, cy) = centre(t.rect);
        r.contains(cx, cy)
    });
    h.move_to(0.0, 0.0);
    h.frame(state);
    (title, focus)
}

/// The Sets tab's buttons show tooltips naming them, and the pad's focus can land on them, in the
/// list and in the editor.
#[test]
fn the_sets_tab_s_buttons_have_tooltips_and_take_the_pad_s_focus() {
    let state = armed();
    let mut h = saved(Harness::with_built_in_art(), &state);
    for (label, title) in [
        ("Equip Sword and Board", "Equip"),
        ("Edit Sword and Board", "Edit"),
        ("Delete Sword and Board", "Delete"),
        ("New", "New Set"),
    ] {
        let (tip, focus) = tip_and_focus(&mut h, &state, label);
        assert_eq!(tip.as_deref(), Some(title), "{label}'s tooltip");
        assert!(focus, "the pad's focus reaches {label}");
    }
    click(&mut h, &state, "Edit Sword and Board");
    for (label, title) in [
        ("Weapon Wear", "Wear"),
        ("Off Hand include", "Include This Slot"),
        ("Ammunition Take Off", "Take Off"),
        ("Armor, Clothing and Jewelry", "Armor, Clothing and Jewelry"),
    ] {
        let (tip, focus) = tip_and_focus(&mut h, &state, label);
        assert_eq!(tip.as_deref(), Some(title), "{label}'s tooltip");
        assert!(focus, "the pad's focus reaches {label}");
    }
}

/// A set's red Delete asks first: Keep leaves the set, and Delete takes it away with the other
/// sets left as they were.
#[test]
fn a_set_s_row_deletes_it_after_asking() {
    use pyreal_horizon::ui::input::vk;
    let state = armed();
    let mut h = saved(Harness::with_built_in_art(), &state);
    click(&mut h, &state, "New");
    click(&mut h, &state, "Done");
    let names = |h: &Harness| -> Vec<String> {
        h.ui.windows
            .equipment_sets
            .sets
            .iter()
            .map(|s| s.name.clone())
            .collect()
    };
    assert_eq!(names(&h), ["Sword and Board", "Set 1"]);
    // Escape answers Keep.
    click(&mut h, &state, "Delete Sword and Board");
    assert!(h.ui.windows.questions_open(), "Delete asks first");
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    h.frame(&state);
    assert!(!h.ui.windows.questions_open());
    assert_eq!(names(&h), ["Sword and Board", "Set 1"]);
    // Enter answers Delete.
    click(&mut h, &state, "Delete Sword and Board");
    h.input.keys.push(vk::ENTER);
    h.frame(&state);
    h.frame(&state);
    assert_eq!(names(&h), ["Set 1"]);
}
