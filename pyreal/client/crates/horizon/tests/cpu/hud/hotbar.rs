//! The first hotbar holds the shortcut bar: a click uses a shortcut, a drag moves it, and a drag
//! that lands nowhere leaves it removed.

use pyreal_client_contract::view::DropTarget;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Item, Shortcut};
use pyreal_primitives::ObjectId;

use crate::Harness;

const SWORD: ObjectId = ObjectId(0x8000_0042);

fn player_with_a_shortcut_in_slot(slot: u32) -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        shortcuts: vec![Shortcut {
            index: slot,
            name: "Sword".into(),
            object: Some(SWORD),
            spell: None,
            ac_icon: None,
            cooldown: None,
            look: None,
        }],
        ..GameState::default()
    }
}

/// The screen rectangle of shortcut slot `slot`, as the HUD last laid it out.
fn slot_rect(h: &Harness, slot: u32) -> Rect {
    h.ui.hud
        .drop_slots
        .iter()
        .find(|(_, s)| *s == slot)
        .map(|(r, _)| *r)
        .expect("the slot is on screen")
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// Whether a quad of `colour` was drawn inside `r` this frame.
fn drawn_in(h: &Harness, r: Rect, colour: u32) -> bool {
    h.list.quads.iter().any(|q| {
        q.colour == colour
            && q.dst.x >= r.x - 0.5
            && q.dst.y >= r.y - 0.5
            && q.dst.right() <= r.right() + 0.5
            && q.dst.bottom() <= r.bottom() + 0.5
    })
}

#[test]
fn a_shortcut_keeps_its_cooldown_sweep_until_the_game_ends_the_cooldown() {
    let mut state = player_with_a_shortcut_in_slot(2);
    // Its time run out by this clock, and the game still holding the cooldown.
    state.shortcuts[0].cooldown = Some((0.0, 30.0));
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.frame(&state);
    let slot = slot_rect(&h, 2);
    // With no art, the sweep is a dark wash over the slot.
    assert!(drawn_in(&h, slot, 0x9000_0000), "still cooling down");
    state.shortcuts[0].cooldown = None;
    h.frame(&state);
    assert!(!drawn_in(&h, slot, 0x9000_0000), "ended by the game");
}

#[test]
fn a_locked_shortcut_bar_selects_on_a_press_and_keeps_its_shortcut_where_it_is() {
    let state = player_with_a_shortcut_in_slot(2);
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions {
        bars_locked: true,
        ..Default::default()
    });
    h.frame(&state);
    h.frame(&state);
    let (x, y) = centre(slot_rect(&h, 2));
    let (tx, ty) = centre(slot_rect(&h, 5));
    h.move_to(x, y);
    h.press();
    let mut requests = h.frame(&state).requests;
    h.move_to(tx, ty);
    requests.extend(h.frame(&state).requests);
    h.frame(&state);
    h.release();
    requests.extend(h.frame(&state).requests);
    assert_eq!(requests, vec![UiRequest::Select(SWORD)]);
}

#[test]
fn a_shift_drag_moves_a_shortcut_along_a_locked_shortcut_bar() {
    let state = player_with_a_shortcut_in_slot(2);
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions {
        bars_locked: true,
        ..Default::default()
    });
    h.frame(&state);
    let (x, y) = centre(slot_rect(&h, 2));
    let (tx, ty) = centre(slot_rect(&h, 7));
    h.input.shift = true;
    h.move_to(x, y);
    h.press();
    assert!(h.frame(&state).requests.is_empty());
    h.move_to(x + 20.0, y);
    let picked = h.frame(&state);
    assert_eq!(picked.requests, vec![UiRequest::RemoveShortcut(SWORD)]);
    h.input.shift = false;
    h.move_to(tx, ty);
    h.frame(&state);
    h.release();
    assert_eq!(
        h.frame(&state).requests,
        vec![UiRequest::DragDrop {
            item: SWORD,
            target: DropTarget::ShortcutAlias { slot: 7, from: 2 },
        }]
    );
}

#[test]
fn a_click_on_a_shortcut_selects_the_item_and_a_double_click_uses_it() {
    let state = player_with_a_shortcut_in_slot(2);
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    let (x, y) = centre(slot_rect(&h, 2));
    h.move_to(x, y);
    h.press();
    let down = h.frame(&state);
    assert!(
        down.requests.is_empty(),
        "nothing is asked on the press: {:?}",
        down.requests
    );
    h.release();
    let up = h.frame(&state);
    assert_eq!(up.requests, vec![UiRequest::Select(SWORD)]);
    // The second press of a double-click uses it.
    h.press();
    h.input.double = true;
    let used = h.frame(&state);
    assert_eq!(used.requests, vec![UiRequest::Use(SWORD)]);
    h.release();
    assert!(
        h.frame(&state).requests.is_empty(),
        "the release asks nothing more"
    );
}

#[test]
fn dragging_a_shortcut_to_another_slot_removes_it_then_places_it_there() {
    let state = player_with_a_shortcut_in_slot(2);
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    let (x, y) = centre(slot_rect(&h, 2));
    let (tx, ty) = centre(slot_rect(&h, 7));
    h.move_to(x, y);
    h.press();
    h.frame(&state);
    h.move_to(x + 20.0, y);
    let picked = h.frame(&state);
    assert_eq!(picked.requests, vec![UiRequest::RemoveShortcut(SWORD)]);
    h.move_to(tx, ty);
    h.frame(&state);
    h.release();
    let dropped = h.frame(&state);
    assert_eq!(
        dropped.requests,
        vec![UiRequest::DragDrop {
            item: SWORD,
            target: DropTarget::ShortcutAlias { slot: 7, from: 2 },
        }]
    );
}

/// The interface with `rows` shortcut bar rows, once they reach the HUD.
fn with_action_rows(rows: usize, state: &GameState) -> Harness {
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions {
        action_rows: rows,
        ..Default::default()
    });
    h.frame(state);
    h.frame(state);
    h
}

#[test]
fn the_shortcut_bar_s_later_rows_stand_over_the_first_and_hold_the_next_slots() {
    let state = player_with_a_shortcut_in_slot(2);
    let one = with_action_rows(1, &state);
    let first = slot_rect(&one, 2);
    for rows in 1..=3u32 {
        let h = with_action_rows(rows as usize, &state);
        assert_eq!(h.ui.hud.drop_slots.len(), rows as usize * 12);
        assert_eq!(slot_rect(&h, 2), first, "the first row stays where it was");
        for slot in 12..rows * 12 {
            let (r, below) = (slot_rect(&h, slot), slot_rect(&h, slot - 12));
            assert_eq!(r.x, below.x, "slot {slot}");
            assert!(r.bottom() <= below.y, "slot {slot}: {r:?} over {below:?}");
        }
    }
}

#[test]
fn a_shortcut_in_a_later_row_is_used_moved_and_taken_off_as_the_first_row_s_are() {
    let state = player_with_a_shortcut_in_slot(30);
    let mut h = with_action_rows(3, &state);
    let from = centre(slot_rect(&h, 30));
    h.move_to(from.0, from.1);
    h.press();
    h.frame(&state);
    h.release();
    assert_eq!(h.frame(&state).requests, vec![UiRequest::Select(SWORD)]);
    h.press();
    h.input.double = true;
    assert_eq!(h.frame(&state).requests, vec![UiRequest::Use(SWORD)]);
    h.release();
    h.frame(&state);
    // Dragged to the second row, and then off the bar.
    let to = centre(slot_rect(&h, 13));
    for (to, want) in [
        (
            to,
            vec![UiRequest::DragDrop {
                item: SWORD,
                target: DropTarget::ShortcutAlias { slot: 13, from: 30 },
            }],
        ),
        ((900.0, 400.0), vec![]),
    ] {
        h.move_to(from.0, from.1);
        h.press();
        h.frame(&state);
        h.move_to(from.0 + 20.0, from.1);
        let picked = h.frame(&state);
        assert_eq!(picked.requests, vec![UiRequest::RemoveShortcut(SWORD)]);
        h.move_to(to.0, to.1);
        h.frame(&state);
        h.release();
        assert_eq!(h.frame(&state).requests, want);
    }
}

#[test]
fn a_later_row_s_key_uses_its_shortcut_only_while_the_row_is_shown() {
    use pyreal_client_contract::actions::pyreal::USE_SHORTCUT_19;
    // The game's own action for the thirteenth slot, and this client's for the thirty-first.
    for (slot, action, rows) in [(12, 0x1000_0132, 2), (30, USE_SHORTCUT_19.0 + 12, 3)] {
        let state = player_with_a_shortcut_in_slot(slot);
        for shown in 1..=3 {
            let mut h = with_action_rows(shown, &state);
            h.input.actions.push(action);
            let used = h.frame(&state).requests;
            let want = if shown >= rows {
                vec![UiRequest::Use(SWORD)]
            } else {
                vec![]
            };
            assert_eq!(used, want, "slot {slot} with {shown} rows");
        }
    }
}

#[test]
fn a_shortcut_dragged_off_the_bar_stays_removed() {
    let state = player_with_a_shortcut_in_slot(0);
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    let (x, y) = centre(slot_rect(&h, 0));
    h.move_to(x, y);
    h.press();
    h.frame(&state);
    h.move_to(900.0, 400.0);
    let picked = h.frame(&state);
    assert_eq!(picked.requests, vec![UiRequest::RemoveShortcut(SWORD)]);
    h.release();
    let dropped = h.frame(&state);
    assert!(dropped.requests.is_empty(), "{:?}", dropped.requests);
}

#[test]
fn a_shortcut_key_uses_the_item_in_its_slot_and_its_control_form_selects_it() {
    let state = player_with_a_shortcut_in_slot(2);
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    // The third slot's key, then the same slot's secondary key.
    h.input.actions.push(0x1000_0044);
    let used = h.frame(&state);
    assert_eq!(used.requests, vec![UiRequest::Use(SWORD)]);
    h.input.actions.push(0x1000_0050);
    let selected = h.frame(&state);
    assert_eq!(selected.requests, vec![UiRequest::Select(SWORD)]);
    // An empty slot's key asks for nothing.
    h.input.actions.push(0x1000_0042);
    assert!(h.frame(&state).requests.is_empty());
}

#[test]
fn the_log_out_key_asks_first_and_logs_out_only_on_yes() {
    let state = player_with_a_shortcut_in_slot(0);
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.input.actions.push(0x1000_0026);
    let asked = h.frame(&state);
    assert!(!asked.log_off, "the key only asks");
    // Enter answers the question's first button, Yes.
    h.input.keys.push(0x0D);
    let answered = h.frame(&state);
    assert!(answered.log_off);
}

/// The game's spell list after `requests`, applied in order to `list`.
pub fn applied(list: &[u32], requests: &[UiRequest]) -> Vec<u32> {
    let mut got = list.to_vec();
    for r in requests {
        match r {
            UiRequest::RemoveSpellFavorite { spell_id, .. } => got.retain(|s| s != spell_id),
            UiRequest::AddSpellFavorite {
                spell_id, index, ..
            } => {
                let at = usize::try_from(*index).unwrap_or(0).min(got.len());
                got.insert(at, *spell_id);
            }
            _ => {}
        }
    }
    got
}

/// The screen rectangle of spell bar slot `i` of the first tab, as the HUD last laid it out.
fn spell_slot(h: &Harness, i: usize) -> Rect {
    use pyreal_horizon::ui::kit::Drop;
    h.ui.drops
        .iter()
        .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index: i }))
        .map(|(r, _)| *r)
        .expect("the spell slot is on screen")
}

/// A drag of the spell in slot `from` to slot `to`, and what the drop asked for.
fn drag_spell(h: &mut Harness, state: &GameState, from: usize, to: usize) -> Vec<UiRequest> {
    let (fx, fy) = centre(spell_slot(h, from));
    h.move_to(fx, fy);
    h.press();
    h.frame(state);
    let (tx, ty) = centre(spell_slot(h, to));
    h.move_to(tx, ty);
    let moved = h.frame(state);
    assert!(
        moved.requests.is_empty(),
        "nothing leaves the tab while it is carried"
    );
    h.release();
    h.frame(state).requests
}

#[test]
fn a_spell_dragged_along_the_spell_bar_lands_in_the_slot_it_is_dropped_on_and_leaves_a_gap() {
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        spell_tabs: vec![vec![7, 8, 9]],
        combat_mode: pyreal_client_contract::combat_mode::MAGIC,
        ..GameState::default()
    };
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    let dropped = drag_spell(&mut h, &state, 0, 5);
    let slots = &h.ui.hud.spell_slots;
    assert_eq!((slots.get(0, 0), slots.get(0, 5)), (None, Some(7)));
    assert_eq!(
        dropped,
        vec![
            UiRequest::RemoveSpellFavorite {
                spell_id: 7,
                tab: 0
            },
            UiRequest::AddSpellFavorite {
                spell_id: 7,
                index: 2,
                tab: 0
            },
        ]
    );
}

#[test]
fn a_spell_dropped_on_another_changes_places_with_it() {
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        spell_tabs: vec![vec![7, 8, 9]],
        combat_mode: pyreal_client_contract::combat_mode::MAGIC,
        ..GameState::default()
    };
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    let dropped = drag_spell(&mut h, &state, 0, 2);
    assert_eq!(h.ui.hud.spell_slots.order(0), vec![9, 8, 7]);
    assert_eq!(applied(&[7, 8, 9], &dropped), vec![9, 8, 7]);
}

#[test]
fn a_click_on_a_radar_blip_selects_it() {
    use pyreal_horizon::ui::game::{Blip, BlipKind};
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        blips: vec![Blip {
            id: ObjectId(0x8000_0077),
            dx: 0.0,
            dy: 20.0,
            kind: BlipKind::Npc,
            colour: 0,
            shape: 4,
            name: "Alcott".into(),
        }],
        ..GameState::default()
    };
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    // The radar sits at the top right: a 196-pixel disc 26 from the right edge and 44 from the
    // top, its blips out to 82 pixels for 75 metres.
    let centre = (1920.0 - 26.0 - 98.0, 44.0 + 98.0);
    h.move_to(centre.0, centre.1 - 20.0 / 75.0 * 82.0);
    h.press();
    let out = h.frame(&state);
    assert!(
        out.requests
            .contains(&UiRequest::Select(ObjectId(0x8000_0077))),
        "{:?}",
        out.requests
    );
}

#[test]
fn a_spell_tab_longer_than_the_bar_is_paged_and_the_slot_keys_cast_from_the_page_shown() {
    use pyreal_horizon::ui::kit::Drop;
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        spell_tabs: vec![(100..120).collect()],
        combat_mode: pyreal_client_contract::combat_mode::MAGIC,
        ..GameState::default()
    };
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    let slot = |h: &Harness, i: usize| {
        h.ui.drops
            .iter()
            .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index: i }))
            .map(|(r, _)| *r)
    };
    assert!(
        slot(&h, 11).is_some() && slot(&h, 12).is_none(),
        "the first page"
    );
    // The next-page arrow stands just past the plate round the bar, at its foot.
    let last = slot(&h, 11).unwrap();
    h.move_to(last.right() + 20.0, last.bottom() - 9.0);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    assert!(
        slot(&h, 12).is_some() && slot(&h, 11).is_none(),
        "the second page"
    );
    // The first slot's key casts the page's first spell, the tab's thirteenth.
    h.ui.magic_notices
        .push(pyreal_client_contract::view::MagicNotice::CastQuickslotSpell { slot: 0 });
    let cast = h.frame(&state);
    assert_eq!(cast.requests, vec![UiRequest::CastSpell { spell_id: 112 }]);
}

#[test]
fn a_full_page_of_spells_offers_an_empty_next_page_to_drop_a_new_spell_onto() {
    use pyreal_horizon::ui::kit::Drop;
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        spell_tabs: vec![(100..112).collect()],
        combat_mode: pyreal_client_contract::combat_mode::MAGIC,
        ..GameState::default()
    };
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    let slot = |h: &Harness, i: usize| {
        h.ui.drops
            .iter()
            .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index: i }))
            .map(|(r, _)| *r)
    };
    let last = slot(&h, 11).expect("the first page");
    h.move_to(last.right() + 20.0, last.bottom() - 9.0);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    assert!(
        slot(&h, 12).is_some(),
        "the empty second page takes a drop in its first slot"
    );
}

/// One bar of favorites: the tab keys stay on it, and it casts from no bank it does not show.
#[test]
fn a_world_with_one_bar_of_favorites_stays_on_it_and_casts_only_from_it() {
    use pyreal_client_contract::view::MagicNotice as M;
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        spell_tabs: vec![vec![7]],
        ..GameState::default()
    };
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    for notice in [M::NextSpellTab, M::PrevSpellTab, M::LastSpellTab] {
        h.ui.magic_notices.push(notice);
        h.frame(&state);
        assert_eq!(h.ui.hud.spell_tab(), 0, "{notice:?}");
    }
    h.ui.magic_notices.push(M::CastCurrentSpell);
    assert_eq!(
        h.frame(&state).requests,
        vec![UiRequest::CastSpell { spell_id: 7 }]
    );
}

#[test]
fn a_spell_dragged_from_the_first_spell_bar_row_to_an_empty_third_row_stays_there() {
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        spell_tabs: vec![vec![100, 101, 102, 103, 104]],
        combat_mode: pyreal_client_contract::combat_mode::MAGIC,
        ..GameState::default()
    };
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions {
        spell_rows: 4,
        ..Default::default()
    });
    // The rows chosen reach the HUD after the first frame.
    h.frame(&state);
    h.frame(&state);
    // From the first row's first slot to the third row's fourth, the tab's 28th slot.
    let dropped = drag_spell(&mut h, &state, 0, 27);
    let slots = &h.ui.hud.spell_slots;
    assert_eq!((slots.get(0, 0), slots.get(0, 27)), (None, Some(100)));
    assert_eq!(
        applied(&[100, 101, 102, 103, 104], &dropped),
        vec![101, 102, 103, 104, 100]
    );
    // The game's list closed up as asked, the spell keeps its slot.
    let state = GameState {
        spell_tabs: vec![vec![101, 102, 103, 104, 100]],
        ..state
    };
    h.frame(&state);
    assert_eq!(h.ui.hud.spell_slots.get(0, 27), Some(100));
}

#[test]
fn entering_the_world_as_another_character_leaves_the_last_ones_spell_bar_file_alone() {
    let dir = std::env::temp_dir().join(format!("pyreal-horizon-spellbar-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let alpha = GameState {
        in_world: true,
        name: "Alpha".into(),
        spell_tabs: vec![vec![1, 2, 3]],
        ..GameState::default()
    };
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions::default());
    h.ui.hud.settings_dir = Some(dir.clone());
    h.frame(&alpha);
    h.ui.hud.spell_slots.place(0, 3, 5);
    h.frame(&alpha);
    let file = dir.join(pyreal_horizon::ui::hud::spell_slots::file_name("", "Alpha"));
    let kept = std::fs::read_to_string(&file).expect("Alpha's slots are kept");
    h.frame(&GameState::default());
    let beta = GameState {
        in_world: true,
        name: "Beta".into(),
        spell_tabs: vec![vec![9]],
        ..GameState::default()
    };
    h.frame(&beta);
    h.frame(&beta);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        kept,
        "Alpha's file was rewritten"
    );
    assert_eq!(h.ui.hud.spell_slots.get(0, 0), Some(9));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Whether a ground the world is blurred under spans slots `a` to `b`, through their middles.
fn frosted(h: &Harness, a: Rect, b: Rect) -> bool {
    let y = a.y + a.h / 2.0;
    h.list.backdrops.iter().any(|(r, s)| {
        *s > 0.0
            && r.x <= a.x + a.w / 2.0
            && r.right() >= b.x + b.w / 2.0
            && r.y <= y
            && r.bottom() >= y
    })
}

#[test]
fn the_shortcut_bar_blurs_the_world_behind_its_slots() {
    let state = player_with_a_shortcut_in_slot(2);
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    assert!(frosted(&h, slot_rect(&h, 0), slot_rect(&h, 11)));
}

#[test]
fn the_shortcut_bar_s_blur_reaches_the_frames_round_its_slots() {
    let state = player_with_a_shortcut_in_slot(2);
    // With the art, whose frames are soft on the inside of their rims.
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    let (a, b) = (slot_rect(&h, 0), slot_rect(&h, 11));
    assert!(h.list.backdrops.iter().any(|(r, _)| {
        r.x <= a.x && r.y <= a.y && r.right() >= b.right() && r.bottom() >= b.bottom()
    }));
}

#[test]
fn each_spell_bar_row_blurs_the_world_behind_it_as_one_ground() {
    let mut state = player_with_a_shortcut_in_slot(2);
    state.combat_mode = pyreal_client_contract::combat_mode::MAGIC;
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions {
        spell_rows: 3,
        ..Default::default()
    });
    // The rows chosen reach the HUD after the first frame.
    h.frame(&state);
    h.frame(&state);
    let (a, b) = (slot_rect(&h, 0), slot_rect(&h, 11));
    let row = h
        .list
        .backdrops
        .iter()
        .find(|(r, _)| r.x <= a.x + a.w / 2.0 && r.right() >= b.x + b.w / 2.0)
        .map(|(r, _)| *r)
        .expect("the shortcut bar's ground");
    let rows = h
        .list
        .backdrops
        .iter()
        .filter(|(r, _)| (r.x - row.x).abs() < 0.5 && (r.w - row.w).abs() < 0.5)
        .count();
    assert_eq!(rows, 4, "the shortcut bar and three spell rows");
}

#[test]
fn the_hotbars_moved_in_hud_layout_blur_the_world_where_they_were_moved_to() {
    let state = player_with_a_shortcut_in_slot(2);
    let dir = std::env::temp_dir().join(format!(
        "pyreal-horizon-hotbar-frost-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the folder");
    let file = dir.join("horizon-hud-Tester.txt");
    std::fs::write(&file, "hotbars 0.0 -300.0 1.00\n").expect("the layout");
    // Drawn with the art, so the element has quads for the layout to move.
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    let before = slot_rect(&h, 0);
    h.ui.hud.layout = pyreal_horizon::ui::layout::HudLayout::load(file);
    h.frame(&state);
    let (a, b) = (slot_rect(&h, 0), slot_rect(&h, 11));
    assert!(a.y < before.y - 100.0, "the slots moved up");
    assert!(frosted(&h, a, b));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_slot_s_dark_recess_reaches_the_frame_round_it() {
    let state = player_with_a_shortcut_in_slot(2);
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    let r = slot_rect(&h, 5);
    // The frame's opening, a unit past the icon's left, right and top.
    let icon = pyreal_horizon::ui::kit::icon_rect(r);
    let want = Rect::new(icon.x - 1.0, icon.y - 1.0, icon.w + 2.0, icon.h + 1.0);
    assert!(
        h.list
            .quads
            .iter()
            .any(|q| q.colour == 0x9608_0A0C && q.dst == want),
        "the recess over {want:?}"
    );
}

/// An item tile's uses gauge: its blue fill and its grey track.
const GAUGE_FILL: u32 = 0xFF7C_D8F8;
const GAUGE_TRACK: u32 = 0xFF30_3030;

/// A shortcut in slot 2 for `look`, drawn with the client's own fonts, and the slot.
fn drawn(look: Item) -> (Harness, Rect) {
    let mut state = player_with_a_shortcut_in_slot(2);
    state.shortcuts[0].look = Some(look);
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.frame(&state);
    let r = slot_rect(&h, 2);
    (h, r)
}

/// How many quads lie wholly inside `part`.
fn quads_in(h: &Harness, part: Rect) -> usize {
    h.list
        .quads
        .iter()
        .filter(|q| {
            q.dst.x >= part.x - 0.5
                && q.dst.y >= part.y - 0.5
                && q.dst.right() <= part.right() + 0.5
                && q.dst.bottom() <= part.bottom() + 0.5
        })
        .count()
}

/// The quads in the slot's top left line, in the line under it, and at its foot on the right.
fn corners(look: Item) -> (usize, usize, usize) {
    let (h, r) = drawn(look);
    (
        quads_in(&h, Rect::new(r.x, r.y, 26.0, 18.0)),
        quads_in(&h, Rect::new(r.x, r.y + 15.0, 20.0, 15.0)),
        quads_in(
            &h,
            Rect::new(r.right() - 26.0, r.bottom() - 16.0, 26.0, 16.0),
        ),
    )
}

fn kit(structure: u32) -> Item {
    Item {
        id: SWORD,
        name: "Healing Kit".into(),
        stack: Some(1),
        decoration: Some(pyreal_client_contract::view::SlotDecoration {
            structure,
            max_structure: 25,
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn single() -> Item {
    Item {
        decoration: None,
        ..kit(0)
    }
}

#[test]
fn a_kit_on_the_shortcut_bar_shows_no_number_and_keeps_its_key_at_the_top_left() {
    // The game shows a thing's uses as a bar only.
    assert_eq!(corners(kit(24)), corners(single()));
}

#[test]
fn a_kit_s_gauge_shows_on_the_shortcut_bar_once_a_use_is_spent() {
    let gauge = |look: Item, colour: u32| {
        let (h, r) = drawn(look);
        h.list
            .quads
            .iter()
            .any(|q| q.colour == colour && q.dst.y > r.y && q.dst.bottom() <= r.bottom())
    };
    assert!(!gauge(kit(25), GAUGE_TRACK), "a full kit has none");
    assert!(gauge(kit(24), GAUGE_FILL), "a used one has its gauge");
    assert!(gauge(kit(0), GAUGE_TRACK), "a used-up one keeps the track");
    assert!(
        !gauge(single(), GAUGE_TRACK),
        "a thing with no uses has none"
    );
}

#[test]
fn a_stack_on_the_shortcut_bar_shows_its_size_at_the_foot_and_a_single_thing_no_count() {
    let (_, _, foot) = corners(single());
    let stack = Item {
        stack: Some(12),
        ..single()
    };
    let (top, under, stack_foot) = corners(stack);
    assert!(stack_foot > foot, "a stack of 12 shows its size");
    assert!(top > 0 && under == 0, "its key stays at the top left");
}

#[test]
fn a_kit_s_gauge_stands_upright_at_the_icon_s_right_edge_and_follows_the_uses() {
    let fill = |uses: u32| {
        let (h, r) = drawn(kit(uses));
        let q = h
            .list
            .quads
            .iter()
            .find(|q| q.colour == GAUGE_FILL)
            .expect("a gauge");
        (q.dst, r)
    };
    let (twenty, r) = fill(20);
    assert!(twenty.h > 3.0 * twenty.w, "upright: {twenty:?}");
    assert!(
        twenty.x > r.x + r.w * 0.6,
        "at the right edge: {twenty:?} in {r:?}"
    );
    // Shorter from the top as a use takes it from 20 to 19, its foot where it was.
    let (nineteen, _) = fill(19);
    assert!(nineteen.h < twenty.h);
    assert!((nineteen.bottom() - twenty.bottom()).abs() < 0.01);
}

/// A caster in the magic stance with `tabs` bars of favorites, the first holding twelve spells,
/// and a sword on the shortcut bar.
fn caster_with_tabs(tabs: usize) -> GameState {
    let mut state = player_with_a_shortcut_in_slot(0);
    state.combat_mode = pyreal_client_contract::combat_mode::MAGIC;
    state.spell_tabs = std::iter::once((100..112).collect())
        .chain(std::iter::repeat_n(vec![200, 201], tabs - 1))
        .collect();
    state
}

#[test]
fn the_spell_bar_s_tabs_share_its_width_and_a_click_on_one_turns_the_bar_to_it() {
    use pyreal_horizon::ui::kit::Drop;
    let state = caster_with_tabs(8);
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    // With no art a slot is its own frame: the plate stands six past it, and the tabs, sixteen
    // tall on the plate's top edge, run from one end of it to the other.
    let (first, last) = (spell_slot(&h, 0), spell_slot(&h, 11));
    let (left, right) = (first.x - 6.0, last.right() + 6.0);
    let y = first.y - 6.0 - 8.0;
    let third = left + (right - left) * 2.5 / 8.0;
    for (x, tab) in [(right - 2.0, 7), (left + 2.0, 0), (third, 2)] {
        h.move_to(x, y);
        h.press();
        h.frame(&state);
        h.release();
        h.frame(&state);
        assert_eq!(h.ui.hud.spell_tab(), tab, "at {x}");
    }
    assert!(h
        .ui
        .drops
        .iter()
        .any(|(_, d)| *d == Some(Drop::SpellSlot { tab: 2, index: 0 })));
}

#[test]
fn the_spell_bar_s_plate_stands_evenly_round_its_frames_and_clear_of_the_shortcut_bar() {
    let state = caster_with_tabs(8);
    let mut h = Harness::with_built_in_art();
    h.ui = pyreal_horizon::ui::HorizonUi::new(
        h.ui.art.clone(),
        pyreal_horizon::options::HorizonOptions {
            spell_rows: 3,
            ..Default::default()
        },
    );
    // The rows chosen reach the HUD after the first frame.
    h.frame(&state);
    h.frame(&state);
    let quads = |colour: u32| -> Vec<Rect> {
        h.list
            .quads
            .iter()
            .filter(|q| q.colour == colour)
            .map(|q| q.dst)
            .collect()
    };
    // The spell bar's cooled frames, and the plate's ground.
    let frames = quads(0xFF90_B0FF);
    assert_eq!(frames.len(), 36, "three rows of twelve");
    let left = frames.iter().map(|r| r.x).fold(f32::MAX, f32::min);
    let top = frames.iter().map(|r| r.y).fold(f32::MAX, f32::min);
    let right = frames.iter().map(Rect::right).fold(f32::MIN, f32::max);
    let bottom = frames.iter().map(Rect::bottom).fold(f32::MIN, f32::max);
    let plate = quads(0xC014_2448)
        .into_iter()
        .max_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)))
        .expect("the plate");
    for (side, gap) in [
        ("left", left - plate.x),
        ("top", top - plate.y),
        ("right", plate.right() - right),
        ("bottom", plate.bottom() - bottom),
    ] {
        assert!((gap - 6.0).abs() < 0.01, "{side}: {gap}");
    }
    // The shortcut bar's frames keep their gold, and stand clear below the plate.
    let shortcut = slot_rect(&h, 0);
    let gold = quads(0xFFFF_FFFF)
        .into_iter()
        .filter(|r| r.y < shortcut.y && r.bottom() > shortcut.y && r.w > 40.0 && r.w < 50.0)
        .map(|r| r.y)
        .fold(f32::MAX, f32::min);
    assert!(gold < f32::MAX, "the shortcut bar's frames");
    assert!(
        plate.bottom() + 3.0 <= gold,
        "{} over {gold}",
        plate.bottom()
    );
    // Its recesses keep their dark, the spell bar's are deep blue.
    assert!(drawn_in(&h, shortcut, 0x9608_0A0C));
    assert!(drawn_in(&h, spell_slot(&h, 0), 0xF014_2040));
}

#[test]
fn a_world_with_one_bar_of_favorites_shows_no_tabs_over_the_spell_bar() {
    let tabs = |state: &GameState| {
        let mut h = Harness::new(Default::default());
        h.frame(state);
        let first = spell_slot(&h, 0);
        // A tab's side stands where the first one's would, under its round corner.
        h.list.quads.iter().any(|q| {
            q.dst.y < first.y - 6.0
                && q.dst.bottom() > first.y - 7.0
                && q.dst.x >= first.x - 6.01
                && q.dst.right() <= first.x + 80.0
                && (q.dst.w - 1.0).abs() < 0.01
                && (q.dst.h - 9.0).abs() < 0.01
        })
    };
    assert!(tabs(&caster_with_tabs(8)));
    assert!(!tabs(&caster_with_tabs(1)));
}

#[test]
fn the_spell_bar_s_whole_edge_dims_and_comes_back() {
    let state = caster_with_tabs(8);
    // The plate's edge lines, thicker than any tab's: the outer one is the strongest.
    let edge = |h: &Harness| -> Vec<u32> {
        let a: Vec<u32> = h
            .list
            .quads
            .iter()
            .filter(|q| {
                q.colour & 0x00FF_FFFF == 0x0070_A8F0
                    && q.dst.w.max(q.dst.h) > 40.0
                    && q.dst.w.min(q.dst.h) > 1.2
            })
            .map(|q| q.colour >> 24)
            .collect();
        let most = a.iter().copied().max().unwrap_or(0);
        a.into_iter().filter(|x| *x == most).collect()
    };
    let mut h = Harness::new(Default::default());
    let mut seen = Vec::new();
    for _ in 0..240 {
        h.frame(&state);
        let a = edge(&h);
        assert_eq!(a.len(), 4, "the four sides dim as one: {a:?}");
        // The top and foot of the seven tabs not shown, a pixel thick, dim as the plate does.
        let tabs: Vec<u32> = h
            .list
            .quads
            .iter()
            .filter(|q| q.colour & 0x00FF_FFFF == 0x0070_A8F0)
            .filter(|q| (q.dst.h - 1.0).abs() < 0.01 && q.dst.w > 40.0 && q.dst.w < 100.0)
            .map(|q| q.colour >> 24)
            .collect();
        assert_eq!(tabs, vec![a[0]; 14]);
        // So do their round corners, seven pixels square.
        let corners: Vec<u32> = h
            .list
            .quads
            .iter()
            .filter(|q| q.colour & 0x00FF_FFFF == 0x0070_A8F0)
            .filter(|q| (q.dst.w - 7.0).abs() < 0.01 && (q.dst.h - 7.0).abs() < 0.01)
            .map(|q| q.colour >> 24)
            .collect();
        assert_eq!(corners, vec![a[0]; 14]);
        seen.push(a[0]);
    }
    let (low, high) = (seen.iter().min().unwrap(), seen.iter().max().unwrap());
    assert!(*high <= 0xE0, "never brighter than the edge itself: {high}");
    assert!(*low <= 0x74, "it dims to about half: {low}");
}
