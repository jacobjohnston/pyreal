//! The party list's smaller sizes: when they show, whom each number names, what a capsule is drawn
//! in, and choosing an AI Player's mode.

use pyreal_client_contract::view::{AiFellowView, FellowEntry, FellowshipView};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::colours;
use pyreal_horizon::ui::game::{Blip, BlipKind, GameState, Vital};
use pyreal_horizon::ui::hud::party::{member_at, standing, PartySize, Standing};
use pyreal_horizon::ui::hud::{fellow_in_reach, party_member};
use pyreal_primitives::ObjectId;

use crate::Harness;

const FULL: Vital = Vital {
    current: 100,
    max: 100,
};

const fn id(i: u32) -> ObjectId {
    ObjectId(0x5000_0001 + i)
}

/// A fellowship of `count` led by the player, who is `own` in the server's order, all on the
/// radar; member 2 of the server's order an AI Player.
fn party(count: u32, own: u32) -> GameState {
    let name = |i: u32| format!("Member {i}");
    GameState {
        in_world: true,
        name: name(own),
        player_id: Some(id(own)),
        health: FULL,
        stamina: FULL,
        mana: FULL,
        fellowship: (0..count)
            .map(|i| (name(i), FULL, FULL, FULL, i == own))
            .collect(),
        fellowship_view: Some(FellowshipView {
            leader: id(own),
            members: (0..count)
                .map(|i| FellowEntry {
                    id: id(i),
                    name: name(i),
                    ..FellowEntry::default()
                })
                .collect(),
            ..FellowshipView::default()
        }),
        ai_fellows: vec![AiFellowView {
            id: id(2),
            name: name(2),
            mode: "heal".into(),
            in_fellowship: true,
        }],
        blips: (0..count)
            .filter(|i| *i != own)
            .map(|i| Blip {
                id: id(i),
                dx: 4.0,
                dy: 4.0,
                colour: 0,
                shape: 0,
                name: name(i),
                kind: BlipKind::Fellow,
            })
            .collect(),
        ..GameState::default()
    }
}

/// The middle of member `i` of a list drawn `size`, at 1920x1080.
fn middle(size: PartySize, i: usize) -> (f32, f32) {
    let r = member_at(size, i);
    (22.0 + r.x + r.w * 0.6, 86.0 + r.y + r.h / 2.0)
}

fn click(h: &mut Harness, state: &GameState, at: (f32, f32)) -> Vec<UiRequest> {
    h.move_to(at.0, at.1);
    h.press();
    let mut asked = h.frame(state).requests;
    h.release();
    asked.extend(h.frame(state).requests);
    asked
}

#[test]
fn automatic_keeps_five_in_full_and_shrinks_above_five_and_above_ten() {
    let auto = PartySize::Automatic;
    assert_eq!([1, 5].map(|n| auto.of(n)), [PartySize::Full; 2]);
    assert_eq!([6, 10].map(|n| auto.of(n)), [PartySize::Small; 2]);
    assert_eq!([11, 20].map(|n| auto.of(n)), [PartySize::Smallest; 2]);
    for size in [PartySize::Full, PartySize::Small, PartySize::Smallest] {
        assert_eq!([2, 20].map(|n| size.of(n)), [size; 2], "{}", size.name());
    }
    for size in PartySize::ALL {
        assert_eq!(PartySize::from_word(size.word()), Some(size));
    }
}

/// The player is first in the list wherever the server puts them, and F1 to F9 count as it does.
#[test]
fn a_member_s_number_and_function_key_name_the_same_member() {
    for own in [0, 1, 4] {
        let state = party(9, own);
        let mut names = vec![state.name.clone()];
        names.extend(
            state
                .fellowship
                .iter()
                .map(|f| f.0.clone())
                .filter(|n| *n != state.name),
        );
        for (row, name) in names.iter().enumerate() {
            let shown = party_member(&state, row, name);
            assert!(shown.is_some());
            assert_eq!(
                fellow_in_reach(&state, row),
                shown,
                "row {} of {own}",
                row + 1
            );
        }
    }
}

#[test]
fn a_click_on_a_capsule_selects_its_member_in_both_sizes_and_columns() {
    for (count, member) in [(8, 7), (14, 3), (14, 12)] {
        let state = party(count, 0);
        let size = PartySize::Automatic.of(count as usize);
        let mut h = Harness::with_built_in_art();
        h.frame(&state);
        let asked = click(&mut h, &state, middle(size, member));
        #[allow(clippy::cast_possible_truncation)]
        let wanted = UiRequest::Select(id(member as u32));
        assert!(asked.contains(&wanted), "{count}, {member}: {asked:?}");
    }
}

/// A capsule's bars are filled in the same three colors as the bars at the top of the screen.
#[test]
fn the_capsules_carry_the_standard_vitals_colours() {
    let state = party(12, 0);
    let mut h = Harness::with_built_in_art();
    for _ in 0..3 {
        h.frame(&state);
    }
    let r = member_at(PartySize::Smallest, 5);
    let inside = |q: &pyreal_horizon::draw::Quad| {
        let (x, y) = (q.dst.x - 22.0, q.dst.y - 86.0);
        x >= r.x && x < r.right() && y >= r.y && y < r.bottom()
    };
    for colour in colours::VITALS {
        assert!(
            h.list.quads.iter().any(|q| inside(q) && q.colour == colour),
            "{colour:08X}"
        );
    }
}

#[test]
fn a_member_s_standing_tells_the_dead_from_those_not_known_yet() {
    let mut state = party(8, 0);
    assert_eq!(standing(&state, 1, FULL), Standing::Here);
    let hurt = |current, max| Vital { current, max };
    assert_eq!(standing(&state, 1, hurt(0, 100)), Standing::Dead);
    assert_eq!(standing(&state, 1, hurt(0, 0)), Standing::Unknown);
    state.blips.clear();
    assert_eq!(standing(&state, 1, FULL), Standing::Away);
    assert_eq!(standing(&state, 0, FULL), Standing::Here, "the player");
}

/// The leader opens an AI Player's modes from the icon on its capsule and picks one; no row under
/// them is selected.
#[test]
fn the_leader_chooses_an_ai_player_s_mode_from_its_capsule() {
    let state = party(8, 0);
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    let r = member_at(PartySize::Small, 2);
    let y = 86.0 + r.y + r.h / 2.0;
    #[allow(clippy::cast_precision_loss)]
    let opened = (0..100).map(|i| 22.0 + r.x + i as f32 * 2.0).find(|x| {
        click(&mut h, &state, (*x, y));
        h.ui.hud.party_modes_open() == Some(id(2))
    });
    assert!(opened.is_some(), "no icon opened the modes");
    let asked = click(
        &mut h,
        &state,
        (22.0 + r.right() - 111.0, 86.0 + r.bottom() + 13.0),
    );
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(
        matches!(&asked[0], UiRequest::ChatLineOnBehalf { text, .. }
            if text == "@aifellow 0x50000003 aggressive"),
        "{asked:?}"
    );
    assert_eq!(h.ui.hud.party_modes_open(), None, "closed once chosen");
}

/// A click on another member selects them and closes the modes.
#[test]
fn a_click_on_another_capsule_closes_the_open_modes() {
    let state = party(8, 0);
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    let r = member_at(PartySize::Small, 2);
    #[allow(clippy::cast_precision_loss)]
    let opened = (0..100).any(|i| {
        let at = (22.0 + r.x + i as f32 * 2.0, 86.0 + r.y + r.h / 2.0);
        click(&mut h, &state, at);
        h.ui.hud.party_modes_open().is_some()
    });
    assert!(opened);
    let asked = click(&mut h, &state, middle(PartySize::Small, 6));
    assert!(asked.contains(&UiRequest::Select(id(6))), "{asked:?}");
    assert_eq!(h.ui.hud.party_modes_open(), None);
}

/// The size is kept in the settings file.
#[test]
fn the_party_list_size_is_kept() {
    let kept = HorizonOptions {
        party_size: PartySize::Small,
        ..HorizonOptions::default()
    };
    let read = HorizonOptions::parse(&kept.to_text());
    assert_eq!(read.party_size, PartySize::Small);
}

/// A capsule's tooltip names the key that selects its member, as the key layout has it.
#[test]
fn a_capsule_s_tooltip_names_its_function_key() {
    use pyreal_horizon::options::KeyLayout;
    let state = party(12, 0);
    let mut h = Harness::with_built_in_art();
    let mut last_line = |keys, member| {
        h.ui.options.key_layout = Some(keys);
        let (x, y) = middle(PartySize::Smallest, member);
        h.move_to(x, y);
        for _ in 0..3 {
            h.frame(&state);
        }
        let (title, lines) = h.ui.hud.shown_tip().expect("a tooltip");
        assert_eq!(title, format!("Member {member}"));
        lines.last().cloned().unwrap()
    };
    assert_eq!(last_line(KeyLayout::Modern, 2), "Press F3 to select");
    assert_eq!(last_line(KeyLayout::Classic, 2), "Press Shift+F3 to select");
    assert_eq!(last_line(KeyLayout::Modern, 10), "Mana 100 / 100");
}
