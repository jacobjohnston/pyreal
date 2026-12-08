//! The ammunition slot over the power bar's left end in the missile stance (over the stance button
//! with the pad), and its setting.

use pyreal_client_contract::combat_mode::{MELEE, MISSILE};
use pyreal_client_contract::view::DropTarget;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Item};
use pyreal_horizon::ui::hud::ammo::{self, Shown};
use pyreal_horizon::ui::input::PadHints;
use pyreal_horizon::ui::kit::Drop;
use pyreal_primitives::ObjectId;
use pyreal_rules::slots::loc;

use crate::Harness;

/// The ammo type of a bow's arrows.
const ARROW: u16 = 0x1;

fn wielded(n: u32, name: &str, worn: u32, ammo_type: u16, stack: u32) -> Item {
    Item {
        id: ObjectId(0x8000_0600 + n),
        name: name.into(),
        stack: Some(stack),
        worn,
        equip_locations: worn,
        ammo_type,
        ..Item::default()
    }
}

fn bow() -> Item {
    wielded(0, "Shortbow", loc::MISSILE_WEAPON, ARROW, 1)
}

fn arrows(left: u32) -> Item {
    wielded(1, "Arrow", loc::MISSILE_AMMO, ARROW, left)
}

fn fighting(mode: u32, equipped: Vec<Item>) -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        combat_mode: mode,
        equipped,
        ..GameState::default()
    }
}

/// The ammunition slot as drawn this frame: where it is, found by its drop target.
fn slot(h: &Harness) -> Option<Rect> {
    let target = Drop::Target(DropTarget::EquipLocation {
        mask: loc::MISSILE_AMMO,
        side: 0,
    });
    h.ui.drops
        .iter()
        .find(|(_, d)| d.as_ref() == Some(&target))
        .map(|(r, _)| *r)
}

/// The slot drawn for `state` and its tooltip, with the pointer resting on it.
fn drawn(h: &mut Harness, state: &GameState) -> Option<(Rect, String, Vec<String>)> {
    h.frame(state);
    let r = slot(h)?;
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    let (title, lines) = h.ui.hud.shown_tip().expect("its tooltip");
    Some((r, title.to_owned(), lines.to_vec()))
}

/// The quads at the foot of `r` on its right, where a count goes.
fn corner_quads(h: &Harness, r: Rect) -> usize {
    let corner = Rect::new(r.right() - 26.0, r.bottom() - 16.0, 26.0, 16.0);
    h.list
        .quads
        .iter()
        .filter(|q| {
            q.dst.x >= corner.x
                && q.dst.y >= corner.y
                && q.dst.right() <= corner.right() + 0.5
                && q.dst.bottom() <= corner.bottom() + 0.5
        })
        .count()
}

#[test]
fn a_bow_with_arrows_shows_the_arrows_and_how_many_are_left() {
    let state = fighting(MISSILE, vec![bow(), arrows(250)]);
    assert!(matches!(ammo::shown(&state), Some(Shown::Item(a)) if a.name == "Arrow"));
    let mut h = Harness::with_built_in_art();
    let (r, title, lines) = drawn(&mut h, &state).expect("the slot is up");
    assert_eq!(title, "Arrow");
    assert_eq!(lines, ["You have 250 left."]);
    // Over the power bar's left end, at the hotbars' left edge, its frame the stance's left.
    let stance = h.ui.hud.layout.outlines.iter().find(|(n, _)| n == "stance");
    assert!(
        stance.is_some_and(|(_, s)| s.y <= r.y && (0.0..=2.0).contains(&(r.x - s.x))),
        "at the stance element's left: {r:?} {stance:?}"
    );
    assert!(
        r.bottom() <= 1080.0 - 138.0 - 14.5 + 0.01,
        "over the bar: {r:?}"
    );
    // The count follows the stack the server reports: three figures, then one.
    let many = corner_quads(&h, r);
    let state = fighting(MISSILE, vec![bow(), arrows(9)]);
    h.frame(&state);
    h.frame(&state);
    assert!(many > corner_quads(&h, r), "250 then 9");
    assert!(corner_quads(&h, r) > 0, "the last few still counted");
}

#[test]
fn a_bow_with_no_arrows_says_so_in_an_empty_slot() {
    let state = fighting(MISSILE, vec![bow()]);
    assert_eq!(ammo::shown(&state), Some(Shown::Empty("arrows")));
    let mut h = Harness::with_built_in_art();
    let (_, title, lines) = drawn(&mut h, &state).expect("the empty slot is up");
    assert_eq!(title, "Ammunition");
    assert_eq!(lines, ["You have no arrows equipped."]);
}

#[test]
fn a_launcher_names_what_it_shoots() {
    assert_eq!(ammo::ammo_word(0x1), "arrows");
    assert_eq!(ammo::ammo_word(0x2), "bolts");
    assert_eq!(ammo::ammo_word(0x4), "darts");
    assert_eq!(ammo::ammo_word(0x10), "bolts", "a crystal crossbow");
    assert_eq!(ammo::ammo_word(0x100), "darts", "a chorizite atlatl");
}

#[test]
fn a_melee_weapon_or_peace_shows_no_ammunition() {
    let sword = wielded(2, "Long Sword", loc::MELEE_WEAPON, 0, 1);
    let mut h = Harness::with_built_in_art();
    for state in [
        fighting(MELEE, vec![sword, arrows(250)]),
        fighting(1, vec![bow(), arrows(250)]),
    ] {
        assert_eq!(ammo::shown(&state), None);
        h.frame(&state);
        assert_eq!(slot(&h), None);
    }
}

#[test]
fn a_thrown_weapon_shows_its_own_stack() {
    let axes = wielded(3, "Throwing Axe", loc::MISSILE_WEAPON, 0, 12);
    let state = fighting(MISSILE, vec![axes]);
    assert!(matches!(ammo::shown(&state), Some(Shown::Item(a)) if a.name == "Throwing Axe"));
    let mut h = Harness::with_built_in_art();
    let (_, title, lines) = drawn(&mut h, &state).expect("the slot is up");
    assert_eq!(title, "Throwing Axe");
    assert_eq!(lines, ["You have 12 left."]);
}

#[test]
fn with_the_setting_off_no_ammunition_is_shown() {
    let state = fighting(MISSILE, vec![bow(), arrows(250)]);
    let mut h = Harness::with_built_in_art();
    h.ui = pyreal_horizon::ui::HorizonUi::new(
        std::sync::Arc::new(pyreal_horizon::art::Art::new(std::sync::Arc::new(
            pyreal_horizon::pieces::Pieces::built_in(),
        ))),
        pyreal_horizon::options::HorizonOptions {
            combat_ammo: false,
            ..Default::default()
        },
    );
    for _ in 0..2 {
        h.frame(&state);
        assert_eq!(slot(&h), None);
    }
}

#[test]
fn the_gamepad_hud_shows_it_over_the_stance_button_too() {
    let state = fighting(MISSILE, vec![bow(), arrows(250)]);
    let mut h = Harness::with_built_in_art();
    h.input.pad.mode = Some(PadHints::Cursor);
    h.frame(&state);
    let r = slot(&h).expect("the slot is up with the pad");
    // Clear of the cross hotbars at the foot of the screen.
    assert!(r.bottom() < h.screen.1 - 162.0, "{r:?}");
}
