//! The spell bars' drags: a spell dropped on another, a drag held over a tab, a drop on a tab,
//! and Lock Bars.

use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::kit::Drop;

use crate::Harness;

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// A caster in the magic stance with two spell tabs.
fn caster() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        spell_tabs: vec![vec![7, 8, 9], vec![20, 21]],
        combat_mode: pyreal_client_contract::combat_mode::MAGIC,
        ..GameState::default()
    }
}

/// The screen rectangle of slot `index` of tab `tab`, shown, as the HUD last laid it out.
fn slot(h: &Harness, tab: usize, index: usize) -> Rect {
    // The slots are laid out after the tabs, which a carried spell can drop on too.
    h.ui.drops
        .iter()
        .rev()
        .find(|(_, d)| *d == Some(Drop::SpellSlot { tab, index }))
        .map(|(r, _)| *r)
        .expect("the spell slot is on screen")
}

/// The screen rectangle of tab `tab`'s own tab, not shown, while a spell is carried.
fn tab_rect(h: &Harness, tab: usize) -> Rect {
    h.ui.drops
        .iter()
        .find(|(_, d)| matches!(d, Some(Drop::SpellSlot { tab: t, .. }) if *t == tab))
        .map(|(r, _)| *r)
        .expect("the tab takes a carried spell")
}

/// Pick up the spell in slot `index` of the tab shown, and carry it a little way.
fn pick_up(h: &mut Harness, state: &GameState, tab: usize, index: usize) {
    let (x, y) = centre(slot(h, tab, index));
    h.move_to(x, y);
    h.press();
    h.frame(state);
    h.move_to(x + 20.0, y - 20.0);
    // It becomes a drag at the end of the frame it moves in, and the tabs take it from the next.
    h.frame(state);
    h.frame(state);
}

/// The game's list for tab `tab` after `requests`, applied in order to `list`.
fn applied_to(tab: usize, list: &[u32], requests: &[UiRequest]) -> Vec<u32> {
    let own: Vec<UiRequest> = requests
        .iter()
        .filter(|r| {
            matches!(r, UiRequest::RemoveSpellFavorite { tab: t, .. }
                | UiRequest::AddSpellFavorite { tab: t, .. } if *t == tab)
        })
        .cloned()
        .collect();
    crate::hud::hotbar::applied(list, &own)
}

#[test]
fn a_spell_dragged_onto_another_bar_replaces_the_spell_there_which_takes_its_old_slot() {
    let state = caster();
    let mut h = Harness::new(HorizonOptions::default());
    h.frame(&state);
    pick_up(&mut h, &state, 0, 0);
    // Held over the second tab, the bar turns to it once the drag has rested there.
    let (x, y) = centre(tab_rect(&h, 1));
    h.move_to(x, y);
    // Frames come at 60 a second, and the wait is under one.
    for _ in 0..10 {
        h.frame(&state);
    }
    assert_eq!(h.ui.hud.spell_tab(), 0, "a sixth of a second is too soon");
    for _ in 0..60 {
        h.frame(&state);
    }
    assert_eq!(h.ui.hud.spell_tab(), 1);
    let (x, y) = centre(slot(&h, 1, 1));
    h.move_to(x, y);
    h.frame(&state);
    h.release();
    let dropped = h.frame(&state).requests;
    let slots = &h.ui.hud.spell_slots;
    assert_eq!(slots.order(1), [20, 7]);
    assert_eq!(slots.get(0, 0), Some(21));
    assert_eq!(applied_to(1, &[20, 21], &dropped), [20, 7]);
    assert_eq!(applied_to(0, &[7, 8, 9], &dropped), [21, 8, 9]);
}

#[test]
fn a_drag_passing_over_a_tab_leaves_the_bar_where_it_was() {
    let state = caster();
    let mut h = Harness::new(HorizonOptions::default());
    h.frame(&state);
    pick_up(&mut h, &state, 0, 0);
    let (x, y) = centre(tab_rect(&h, 1));
    h.move_to(x, y);
    for _ in 0..10 {
        h.frame(&state);
    }
    h.move_to(x, y + 200.0);
    for _ in 0..40 {
        h.frame(&state);
    }
    assert_eq!(h.ui.hud.spell_tab(), 0);
}

#[test]
fn a_spell_dropped_on_a_tab_goes_to_its_first_empty_slot() {
    let state = caster();
    let mut h = Harness::new(HorizonOptions::default());
    h.frame(&state);
    pick_up(&mut h, &state, 0, 1);
    let (x, y) = centre(tab_rect(&h, 1));
    h.move_to(x, y);
    h.frame(&state);
    h.release();
    let dropped = h.frame(&state).requests;
    assert_eq!(h.ui.hud.spell_slots.order(1), [20, 21, 8]);
    assert_eq!(h.ui.hud.spell_slots.order(0), [7, 9]);
    assert_eq!(applied_to(1, &[20, 21], &dropped), [20, 21, 8]);
    assert_eq!(applied_to(0, &[7, 8, 9], &dropped), [7, 9]);
}

#[test]
fn a_locked_spell_bar_casts_on_a_press_and_nothing_is_dragged_off_it() {
    let state = caster();
    let mut h = Harness::new(HorizonOptions {
        bars_locked: true,
        ..HorizonOptions::default()
    });
    h.frame(&state);
    h.frame(&state);
    let (first, third) = (slot(&h, 0, 0), slot(&h, 0, 2));
    let (x, y) = centre(first);
    h.move_to(x, y);
    h.press();
    let pressed = h.frame(&state).requests;
    assert_eq!(pressed, [UiRequest::CastSpell { spell_id: 7 }]);
    let (tx, ty) = centre(third);
    h.move_to(tx, ty);
    h.frame(&state);
    h.move_to(tx, ty - 300.0);
    h.frame(&state);
    h.release();
    let released = h.frame(&state).requests;
    assert!(
        !released.iter().any(|r| matches!(
            r,
            UiRequest::RemoveSpellFavorite { .. } | UiRequest::AddSpellFavorite { .. }
        )),
        "{released:?}"
    );
    assert_eq!(h.ui.hud.spell_slots.order(0), [7, 8, 9]);
}

#[test]
fn a_shift_drag_moves_a_spell_along_a_locked_bar_without_casting_it() {
    let state = caster();
    let mut h = Harness::new(HorizonOptions {
        bars_locked: true,
        ..HorizonOptions::default()
    });
    h.frame(&state);
    h.input.shift = true;
    let (x, y) = centre(slot(&h, 0, 0));
    h.move_to(x, y);
    h.press();
    let pressed = h.frame(&state).requests;
    assert!(pressed.is_empty(), "{pressed:?}");
    h.move_to(x + 20.0, y - 20.0);
    h.frame(&state);
    h.input.shift = false;
    let (tx, ty) = centre(slot(&h, 0, 2));
    h.move_to(tx, ty);
    h.frame(&state);
    h.release();
    let dropped = h.frame(&state).requests;
    assert_eq!(h.ui.hud.spell_slots.order(0), [9, 8, 7]);
    assert_eq!(applied_to(0, &[7, 8, 9], &dropped), [9, 8, 7]);
}

#[test]
fn a_locked_bar_still_turns_to_a_held_tab_and_takes_a_spell_dropped_on_it() {
    let state = caster();
    let mut h = Harness::new(HorizonOptions {
        bars_locked: true,
        ..HorizonOptions::default()
    });
    h.frame(&state);
    h.input.shift = true;
    pick_up(&mut h, &state, 0, 1);
    h.input.shift = false;
    let (x, y) = centre(tab_rect(&h, 1));
    h.move_to(x, y);
    for _ in 0..60 {
        h.frame(&state);
    }
    assert_eq!(h.ui.hud.spell_tab(), 1);
    h.release();
    h.frame(&state);
    assert_eq!(h.ui.hud.spell_slots.order(1), [20, 21, 8]);
}
