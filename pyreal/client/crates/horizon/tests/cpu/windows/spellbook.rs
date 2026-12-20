//! The Spellbook window and the spell bar: what a click, a drag or a switch there asks the game
//! for, and when the spell bar is up.

use pyreal_client_contract::combat_mode::{MAGIC, MELEE, NONCOMBAT};
use pyreal_client_contract::view::SpellExamineView;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Spell};
use pyreal_horizon::ui::kit::{Drop, BODY_TOP};
use pyreal_horizon::ui::panels::{component_columns, spell_level_row, spell_list_rect, WindowId};

use crate::Harness;

const FLAME_BOLT: u32 = 7;

fn caster(combat_mode: u32) -> GameState {
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        combat_mode,
        spells: vec![Spell {
            charge: None,
            id: FLAME_BOLT,
            name: "Flame Bolt I".into(),
            school: 1,
            level: 1,
            ac_icon: 0,
            icon_power: 0,
            bitfield: 0,
        }],
        spell_tabs: vec![vec![8, 9]],
        spell_detail: Some((
            FLAME_BOLT,
            SpellExamineView {
                name: "Flame Bolt I".into(),
                school: 1,
                ..SpellExamineView::default()
            },
        )),
        ..GameState::default()
    };
    state.world_services.spell_filters = pyreal_client_contract::spellbook::DEFAULT_SPELL_FILTERS;
    state
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// The Spellbook window's body, as it was last laid out (the interface at scale 1).
fn body(h: &Harness) -> Rect {
    let (x, y) =
        h.ui.windows
            .state(WindowId::Actions)
            .pos
            .expect("the window was drawn");
    let ((w, wh), _) = WindowId::Actions.geometry();
    Rect::new(x + 12.0, y + BODY_TOP, w - 24.0, wh - BODY_TOP - 10.0)
}

/// The spell list's area, under the tabs, the search box and the row of level filters.
fn list(h: &Harness) -> Rect {
    spell_list_rect(body(h), 1.0, true)
}

/// The spell list's area in `state`'s world: up under the search box where it has no filters.
fn list_in(h: &Harness, state: &GameState) -> Rect {
    spell_list_rect(body(h), 1.0, state.world_services.era_ui.spell_filter_panel)
}

/// The spellbook open on the War tab with its spell chosen.
fn open_on_flame_bolt(state: &GameState) -> Harness {
    let mut h = Harness::new(Default::default());
    h.frame(state);
    h.ui.windows.open(WindowId::Actions, 0.0);
    for _ in 0..12 {
        h.frame(state);
    }
    let l = list_in(&h, state);
    h.move_to(l.x + 60.0, l.y + 20.0);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
    h
}

fn click(h: &mut Harness, state: &GameState, at: (f32, f32)) -> Vec<UiRequest> {
    h.move_to(at.0, at.1);
    h.press();
    let mut requests = h.frame(state).requests;
    h.release();
    requests.extend(h.frame(state).requests);
    requests
}

#[test]
fn the_spell_bar_is_up_only_while_the_character_fights_with_magic_or_carries_a_spell() {
    let spell_slots = |state: &GameState| {
        let mut h = Harness::new(Default::default());
        h.frame(state);
        h.ui.drops
            .iter()
            .filter(|(_, d)| matches!(d, Some(Drop::SpellSlot { .. })))
            .count()
    };
    assert_eq!(spell_slots(&caster(MELEE)), 0);
    assert_eq!(spell_slots(&caster(MAGIC)), 12);
}

/// All's box, at the left end of the row of level filters.
fn all_box(h: &Harness) -> (f32, f32) {
    let row = spell_level_row(body(h), 1.0);
    (row.x + 10.0, row.y + row.h / 2.0)
}

/// What the switch nearest the right end of the level filters' row asks for: the first click,
/// stepping in from the end, that asks for anything.
fn last_level(h: &mut Harness, state: &GameState) -> Vec<UiRequest> {
    let row = spell_level_row(body(h), 1.0);
    let y = row.y + row.h / 2.0;
    (0..80)
        .map(|i| click(h, state, (row.right() - 2.0 - i as f32 * 2.0, y)))
        .find(|r| !r.is_empty())
        .unwrap_or_default()
}

#[test]
fn a_level_switch_hides_that_level_through_the_game_s_filter_and_shows_it_again() {
    use pyreal_client_contract::spellbook::{level_mask, DEFAULT_SPELL_FILTERS};
    let mut state = caster(MAGIC);
    let mut h = open_on_flame_bolt(&state);
    let off = DEFAULT_SPELL_FILTERS & !level_mask(8);
    assert_eq!(
        last_level(&mut h, &state),
        [UiRequest::SetSpellbookFilter { mask: off }],
        "level VIII, the last switch"
    );
    state.world_services.spell_filters = off;
    assert_eq!(
        last_level(&mut h, &state),
        [UiRequest::SetSpellbookFilter {
            mask: DEFAULT_SPELL_FILTERS
        }]
    );
}

#[test]
fn all_clears_every_level_when_ticked_and_ticks_them_after_one_is_cleared() {
    use pyreal_client_contract::spellbook::{level_mask, DEFAULT_SPELL_FILTERS};
    let levels = (1..=8).fold(0, |m, l| m | level_mask(l));
    let mut state = caster(MAGIC);
    let mut h = open_on_flame_bolt(&state);
    let all = all_box(&h);
    let none = DEFAULT_SPELL_FILTERS & !levels;
    assert!(
        click(&mut h, &state, all).contains(&UiRequest::SetSpellbookFilter { mask: none }),
        "every level ticked: All clears them, the schools kept"
    );
    state.world_services.spell_filters = none;
    assert!(
        click(&mut h, &state, all).contains(&UiRequest::SetSpellbookFilter {
            mask: DEFAULT_SPELL_FILTERS
        }),
        "none ticked: All ticks every level"
    );
    state.world_services.spell_filters = DEFAULT_SPELL_FILTERS & !level_mask(8);
    assert!(
        click(&mut h, &state, all).contains(&UiRequest::SetSpellbookFilter {
            mask: DEFAULT_SPELL_FILTERS
        }),
        "level VIII cleared unticks All, so All ticks every level"
    );
}

#[test]
fn add_to_bar_puts_the_chosen_spell_at_the_end_of_the_current_spell_bar() {
    let state = caster(MAGIC);
    let mut h = open_on_flame_bolt(&state);
    let l = list(&h);
    let b = body(&h);
    let pane = Rect::new(l.right() + 12.0, l.y, b.right() - l.right() - 12.0, l.h);
    // The details keep ten from the pane's sides and eight from its foot, with no art.
    let x = pane.x + 10.0;
    let bw = (pane.w - 20.0 - 8.0) / 2.0;
    let add = Rect::new(x, pane.bottom() - 36.0, bw, 28.0);
    assert!(
        click(&mut h, &state, centre(add)).contains(&UiRequest::AddSpellFavorite {
            spell_id: FLAME_BOLT,
            index: 2,
            tab: 0
        })
    );
}

/// Whether Add to Bar, with the spellbook opened and its first row clicked, asks for Flame Bolt.
fn flame_bolt_listed_and_added(state: &GameState) -> bool {
    let mut h = open_on_flame_bolt(state);
    let l = list_in(&h, state);
    let b = body(&h);
    let pane = Rect::new(l.right() + 12.0, l.y, b.right() - l.right() - 12.0, l.h);
    let x = pane.x + 10.0;
    let bw = (pane.w - 20.0 - 8.0) / 2.0;
    let add = Rect::new(x, pane.bottom() - 36.0, bw, 28.0);
    click(&mut h, state, centre(add)).contains(&UiRequest::AddSpellFavorite {
        spell_id: FLAME_BOLT,
        index: 2,
        tab: 0,
    })
}

#[test]
fn a_school_switched_off_in_the_saved_filter_still_lists_that_school_s_spells_on_its_tab() {
    use pyreal_client_contract::spellbook::{school_mask, DEFAULT_SPELL_FILTERS};
    let mut state = caster(MAGIC);
    state.world_services.spell_filters = DEFAULT_SPELL_FILTERS & !school_mask(1);
    assert!(flame_bolt_listed_and_added(&state));
}

#[test]
fn a_world_whose_spellbook_has_no_filter_lists_spells_of_a_level_switched_off() {
    use pyreal_client_contract::spellbook::{level_mask, DEFAULT_SPELL_FILTERS};
    let mut state = caster(MAGIC);
    state.world_services.spell_filters = DEFAULT_SPELL_FILTERS & !level_mask(1);
    assert!(!flame_bolt_listed_and_added(&state));
    state.world_services.era_ui.spell_filter_panel = false;
    assert!(flame_bolt_listed_and_added(&state));
}

/// The spell-bar requests among `requests`.
fn favourites(requests: Vec<UiRequest>) -> Vec<UiRequest> {
    requests
        .into_iter()
        .filter(|r| {
            matches!(
                r,
                UiRequest::AddSpellFavorite { .. } | UiRequest::RemoveSpellFavorite { .. }
            )
        })
        .collect()
}

#[test]
fn add_to_bar_moves_a_spell_the_tab_already_holds_to_its_end_instead_of_adding_it_twice() {
    let mut state = caster(MAGIC);
    state.spell_tabs = vec![vec![FLAME_BOLT, 8, 9]];
    let mut h = open_on_flame_bolt(&state);
    let l = list(&h);
    let b = body(&h);
    let pane = Rect::new(l.right() + 12.0, l.y, b.right() - l.right() - 12.0, l.h);
    let x = pane.x + 10.0;
    let bw = (pane.w - 20.0 - 8.0) / 2.0;
    let add = Rect::new(x, pane.bottom() - 36.0, bw, 28.0);
    assert_eq!(
        favourites(click(&mut h, &state, centre(add))),
        vec![
            UiRequest::RemoveSpellFavorite {
                spell_id: FLAME_BOLT,
                tab: 0
            },
            UiRequest::AddSpellFavorite {
                spell_id: FLAME_BOLT,
                index: 2,
                tab: 0
            },
        ]
    );
}

#[test]
fn a_spell_dragged_from_the_spellbook_onto_a_tab_that_holds_it_moves_it_to_that_slot() {
    let mut state = caster(MAGIC);
    state.spell_tabs = vec![vec![8, 9, FLAME_BOLT]];
    let mut h = open_on_flame_bolt(&state);
    let target =
        h.ui.drops
            .iter()
            .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index: 0 }))
            .map(|(r, _)| *r)
            .expect("the spell bar's first slot");
    let l = list(&h);
    h.move_to(l.x + 60.0, l.y + 20.0);
    h.press();
    h.frame(&state);
    let (tx, ty) = centre(target);
    h.move_to(tx, ty);
    h.frame(&state);
    h.release();
    let dropped = h.frame(&state);
    // It changes places with the spell in that slot, and the game's list follows the slots.
    assert_eq!(h.ui.hud.spell_slots.order(0), vec![FLAME_BOLT, 9, 8]);
    assert_eq!(
        crate::hud::hotbar::applied(&[8, 9, FLAME_BOLT], &favourites(dropped.requests)),
        vec![FLAME_BOLT, 9, 8]
    );
}

#[test]
fn a_spell_dragged_from_the_spellbook_onto_a_filled_slot_replaces_the_spell_there() {
    let mut state = caster(MAGIC);
    state.spell_tabs = vec![vec![8, 9]];
    let mut h = open_on_flame_bolt(&state);
    let target =
        h.ui.drops
            .iter()
            .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index: 0 }))
            .map(|(r, _)| *r)
            .expect("the spell bar's first slot");
    let l = list(&h);
    h.move_to(l.x + 60.0, l.y + 20.0);
    h.press();
    h.frame(&state);
    let (tx, ty) = centre(target);
    h.move_to(tx, ty);
    h.frame(&state);
    h.release();
    let dropped = h.frame(&state);
    // The spell it lands on leaves the bar; the rest stay where they were.
    assert_eq!(h.ui.hud.spell_slots.order(0), vec![FLAME_BOLT, 9]);
    assert_eq!(h.ui.hud.spell_slots.get(0, 1), Some(9));
    assert_eq!(
        crate::hud::hotbar::applied(&[8, 9], &favourites(dropped.requests)),
        vec![FLAME_BOLT, 9]
    );
}

#[test]
fn a_spell_dragged_from_the_spellbook_onto_a_locked_bar_still_lands_there() {
    let mut state = caster(MAGIC);
    state.spell_tabs = vec![vec![8, 9]];
    let mut h = open_on_flame_bolt(&state);
    h.ui.options.bars_locked = true;
    h.frame(&state);
    let target =
        h.ui.drops
            .iter()
            .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index: 0 }))
            .map(|(r, _)| *r)
            .expect("the spell bar's first slot");
    let l = list(&h);
    h.move_to(l.x + 60.0, l.y + 20.0);
    h.press();
    h.frame(&state);
    let (tx, ty) = centre(target);
    h.move_to(tx, ty);
    h.frame(&state);
    h.release();
    let dropped = h.frame(&state);
    assert_eq!(h.ui.hud.spell_slots.get(0, 0), Some(FLAME_BOLT));
    assert_eq!(
        crate::hud::hotbar::applied(&[8, 9], &favourites(dropped.requests)),
        vec![FLAME_BOLT, 9]
    );
}

#[test]
fn add_to_bar_on_locked_bars_still_adds_the_spell() {
    let mut state = caster(MAGIC);
    state.spell_tabs = vec![vec![8, 9]];
    let mut h = open_on_flame_bolt(&state);
    h.ui.options.bars_locked = true;
    h.frame(&state);
    let l = list(&h);
    let b = body(&h);
    let pane = Rect::new(l.right() + 12.0, l.y, b.right() - l.right() - 12.0, l.h);
    let x = pane.x + 10.0;
    let bw = (pane.w - 20.0 - 8.0) / 2.0;
    let add = Rect::new(x, pane.bottom() - 36.0, bw, 28.0);
    assert!(
        click(&mut h, &state, centre(add)).contains(&UiRequest::AddSpellFavorite {
            spell_id: FLAME_BOLT,
            index: 2,
            tab: 0
        })
    );
}

#[test]
fn forget_asks_first_and_a_yes_removes_the_spell() {
    let state = caster(MAGIC);
    let mut h = open_on_flame_bolt(&state);
    let l = list(&h);
    let b = body(&h);
    let pane = Rect::new(l.right() + 12.0, l.y, b.right() - l.right() - 12.0, l.h);
    // The details keep ten from the pane's sides and eight from its foot, with no art.
    let x = pane.x + 10.0;
    let bw = (pane.w - 20.0 - 8.0) / 2.0;
    let forget = Rect::new(x + bw + 8.0, pane.bottom() - 36.0, bw, 28.0);
    let asked = click(&mut h, &state, centre(forget));
    assert!(
        !asked
            .iter()
            .any(|r| matches!(r, UiRequest::RemoveSpell { .. })),
        "nothing is forgotten before the answer: {asked:?}"
    );
    h.input.keys = vec![pyreal_horizon::ui::input::vk::ENTER];
    let answered = h.frame(&state);
    assert!(answered.requests.contains(&UiRequest::RemoveSpell {
        spell_id: FLAME_BOLT
    }));
}

#[test]
fn a_spell_dragged_from_the_spellbook_onto_the_spell_bar_lands_in_that_slot() {
    let state = caster(MAGIC);
    let mut h = open_on_flame_bolt(&state);
    let target =
        h.ui.drops
            .iter()
            .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index: 1 }))
            .map(|(r, _)| *r)
            .expect("the spell bar's second slot");
    let l = list(&h);
    h.move_to(l.x + 60.0, l.y + 20.0);
    h.press();
    h.frame(&state);
    let (tx, ty) = centre(target);
    h.move_to(tx, ty);
    h.frame(&state);
    h.release();
    let dropped = h.frame(&state);
    assert!(dropped.requests.contains(&UiRequest::AddSpellFavorite {
        spell_id: FLAME_BOLT,
        index: 1,
        tab: 0
    }));
}

#[test]
fn a_spell_dragged_from_the_spellbook_in_peace_brings_up_the_spell_bar_and_lands_there() {
    let state = caster(NONCOMBAT);
    let mut h = open_on_flame_bolt(&state);
    let l = list(&h);
    h.move_to(l.x + 60.0, l.y + 20.0);
    h.press();
    h.frame(&state);
    h.move_to(l.x + 60.0, l.y + 80.0);
    h.frame(&state);
    h.frame(&state);
    let target =
        h.ui.drops
            .iter()
            .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index: 1 }))
            .map(|(r, _)| *r)
            .expect("the spell bar is up while the spell is carried");
    let (tx, ty) = centre(target);
    h.move_to(tx, ty);
    h.frame(&state);
    h.release();
    let dropped = h.frame(&state);
    assert!(dropped.requests.contains(&UiRequest::AddSpellFavorite {
        spell_id: FLAME_BOLT,
        index: 1,
        tab: 0
    }));
    // Dropped, the spell bar goes again with the stance.
    h.frame(&state);
    assert!(!h
        .ui
        .drops
        .iter()
        .any(|(_, d)| matches!(d, Some(Drop::SpellSlot { .. }))));
}

/// The chat lines among `requests`.
fn chat_text(requests: &[UiRequest]) -> Vec<String> {
    requests
        .iter()
        .filter_map(|r| match r {
            UiRequest::DisplayChatText { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn add_to_bar_out_of_the_magic_stance_says_in_chat_where_the_spell_went() {
    for (mode, said) in [
        (
            NONCOMBAT,
            vec![
                "Flame Bolt I is on spell bar 1. The spell bar shows in the magic stance."
                    .to_owned(),
            ],
        ),
        (MAGIC, Vec::new()),
    ] {
        let state = caster(mode);
        let mut h = open_on_flame_bolt(&state);
        let l = list(&h);
        let b = body(&h);
        let pane = Rect::new(l.right() + 12.0, l.y, b.right() - l.right() - 12.0, l.h);
        let x = pane.x + 10.0;
        let bw = (pane.w - 20.0 - 8.0) / 2.0;
        let add = Rect::new(x, pane.bottom() - 36.0, bw, 28.0);
        let requests = click(&mut h, &state, centre(add));
        assert!(requests.contains(&UiRequest::AddSpellFavorite {
            spell_id: FLAME_BOLT,
            index: 2,
            tab: 0
        }));
        assert_eq!(chat_text(&requests), said, "combat mode {mode}");
    }
}

#[test]
fn a_click_on_a_spell_in_the_spell_bar_casts_it_when_the_button_comes_up() {
    let state = caster(MAGIC);
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    let slot =
        h.ui.drops
            .iter()
            .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index: 0 }))
            .map(|(r, _)| *r)
            .expect("the spell bar's first slot");
    assert!(click(&mut h, &state, centre(slot)).contains(&UiRequest::CastSpell { spell_id: 8 }));
}

const LEAD_SCARAB: u32 = 691;

/// The spellbook open on its Components tab, one component listed, ten of it wanted.
fn open_on_components() -> (Harness, GameState) {
    use pyreal_client_contract::view::{ComponentCategory, ComponentRow};
    let mut state = caster(MAGIC);
    state.world_services.era_ui.void_magic = true;
    state.world_services.features.spell_research = false;
    state.components = vec![ComponentCategory {
        category: 0,
        rows: vec![ComponentRow {
            wcid: LEAD_SCARAB,
            name: "Lead Scarab".into(),
            icon: None,
            owned: 3,
            desired: 10,
            object: None,
            tier: 1,
        }],
    }];
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.ui.windows.open(WindowId::Actions, 0.0);
    for _ in 0..12 {
        h.frame(&state);
    }
    // The sixth tab (after the five schools), at the tabs' least width with no fonts.
    let b = body(&h);
    click(&mut h, &state, (b.x + 66.0 * 5.0 + 35.0, b.y + 13.0));
    (h, state)
}

/// The first component's wanted box and its up arrow, with no art (a scrollbar of 4 and its
/// gap of 6).
fn wanted(h: &Harness) -> (Rect, Rect) {
    let r = component_columns(body(h), 1.0, 10.0, 0, 0.0);
    (r.wanted, r.up)
}

fn sets(requests: &[UiRequest], level: i32) -> bool {
    requests.contains(&UiRequest::SetDesiredComponentLevel {
        wcid: LEAD_SCARAB,
        level,
    })
}

fn sets_any(requests: &[UiRequest]) -> bool {
    requests
        .iter()
        .any(|r| matches!(r, UiRequest::SetDesiredComponentLevel { .. }))
}

#[test]
fn a_wanted_count_typed_into_a_component_s_box_is_set_on_enter() {
    use pyreal_horizon::ui::input::vk;
    let (mut h, state) = open_on_components();
    let (field, _) = wanted(&h);
    assert!(!sets_any(&click(&mut h, &state, centre(field))));
    h.input.chars = "37".chars().collect();
    assert!(
        !sets_any(&h.frame(&state).requests),
        "nothing is set while typing"
    );
    h.input.keys = vec![vk::ENTER];
    assert!(sets(&h.frame(&state).requests, 37));
}

#[test]
fn a_typed_count_is_set_when_its_box_lets_go_and_dropped_on_escape() {
    use pyreal_horizon::ui::input::vk;
    let (mut h, state) = open_on_components();
    let (field, _) = wanted(&h);
    click(&mut h, &state, centre(field));
    h.input.chars = "5".chars().collect();
    h.frame(&state);
    h.input.keys = vec![vk::ESCAPE];
    assert!(!sets_any(&h.frame(&state).requests), "Escape drops it");
    click(&mut h, &state, centre(field));
    h.input.chars = "9999".chars().collect();
    h.frame(&state);
    let b = body(&h);
    let away = click(&mut h, &state, (b.x + 100.0, b.bottom() - 20.0));
    assert!(
        sets(&away, 5000),
        "held to the most the game allows: {away:?}"
    );
}

#[test]
fn a_component_s_up_arrow_wants_one_more() {
    let (mut h, state) = open_on_components();
    let (_, up) = wanted(&h);
    assert!(sets(&click(&mut h, &state, centre(up)), 11));
}

#[test]
fn a_count_being_typed_is_set_when_the_spellbook_turns_to_another_tab() {
    let (mut h, state) = open_on_components();
    let (field, _) = wanted(&h);
    click(&mut h, &state, centre(field));
    h.input.chars = "42".chars().collect();
    h.frame(&state);
    let b = body(&h);
    // The War tab.
    let turned = click(&mut h, &state, (b.x + 35.0, b.y + 13.0));
    assert!(sets(&turned, 42), "{turned:?}");
}

#[test]
fn a_spell_name_cut_short_in_the_spellbook_is_given_whole_under_the_pointer() {
    const LONG: &str = "Incantation of Flame Bolt Granted by the Great Lugian Shaman";
    let mut state = caster(MAGIC);
    state.spells[0].name = LONG.into();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Actions, 0.0);
    for _ in 0..12 {
        h.frame(&state);
    }
    let l = list(&h);
    h.move_to(l.x + 60.0, l.y + 20.0);
    h.frame(&state);
    assert_eq!(
        h.ui.windows.tip().map(|(title, _)| title.as_str()),
        Some(LONG)
    );
    // A name that fits is given no tooltip.
    state.spells[0].name = "Flame Bolt I".into();
    h.frame(&state);
    assert_eq!(h.ui.windows.tip(), None);
}

/// The next character in after character select brings its spellbook, which is not spells
/// learned: the Spellbook stays shut.
#[test]
fn the_next_character_s_spells_are_not_spells_learned() {
    let mut h = Harness::new(Default::default());
    let mut first = caster(MELEE);
    first.connected = true;
    h.frame(&first);
    h.frame(&GameState {
        connected: true,
        ..GameState::default()
    });
    h.frame(&GameState {
        connected: true,
        ..GameState::default()
    });
    let mut second = caster(MELEE);
    second.connected = true;
    second.name = "Other".into();
    second.spells[0].id = FLAME_BOLT + 1;
    h.frame(&second);
    assert!(!h.ui.windows.is_open(WindowId::Actions));
    // A spell learned in the world still opens it.
    second.spells.push(Spell {
        id: FLAME_BOLT + 2,
        ..second.spells[0].clone()
    });
    h.frame(&second);
    assert!(h.ui.windows.is_open(WindowId::Actions));
}
