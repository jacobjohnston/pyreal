//! A figure in a preview turns as it is dragged: the paper doll in the Character window, the
//! selected character on character select and the mule in the DreamWeave window, as the
//! character being made does.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{CharacterEntry, GameState};
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::turn::DEGREES_PER_POINT;
use pyreal_horizon::ui::Drag;
use pyreal_primitives::ObjectId;

use crate::Harness;

fn in_world() -> GameState {
    let mut state = GameState::preview();
    state.in_world = true;
    state.connected = true;
    state.name = "Tester".into();
    state
}

/// Press at the middle of `r`, drag `across` points to the right over two frames, and let go.
fn drag(h: &mut Harness, state: &GameState, r: Rect, across: f32) {
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.move_to(x, y);
    h.frame(state);
    h.press();
    h.frame(state);
    h.move_to(x + across / 2.0, y);
    h.frame(state);
    h.move_to(x + across, y);
    h.frame(state);
    h.release();
    h.frame(state);
}

fn window(h: &Harness, id: WindowId) -> Rect {
    let k = h.ui.layout_scale(h.screen);
    let rects = h.ui.windows.rects(k);
    rects.into_iter().find(|(w, _)| *w == id).expect("open").1
}

#[test]
fn dragging_the_paper_doll_turns_it_and_a_click_or_an_item_in_hand_does_not() {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.ui.windows.open(WindowId::Character, -1.0);
    h.frame(&state);
    h.frame(&state);
    let k = h.ui.layout_scale(h.screen);
    let figure = h.ui.windows.doll.expect("the doll's place").0;
    let stood = window(&h, WindowId::Character);
    // A click turns nothing.
    drag(&mut h, &state, figure, 0.0);
    assert_eq!(h.ui.windows.doll_turn.turned, 0.0);
    // A drag to the right turns its front to the right, at the pace the character being made
    // turns at, and the window stays where it was.
    drag(&mut h, &state, figure, 60.0);
    let turned = h.ui.windows.doll_turn.turned;
    assert!(
        (turned + 60.0 * DEGREES_PER_POINT / k).abs() < 1e-3,
        "{turned}"
    );
    assert_eq!(window(&h, WindowId::Character), stood);
    // Held, it goes on turning with the pointer off the figure, and stops when let go.
    h.move_to(figure.x + 4.0, figure.y + figure.h / 2.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.move_to(figure.x - 300.0, figure.y - 200.0);
    h.frame(&state);
    let far = h.ui.windows.doll_turn.turned;
    assert!(
        (far - turned - 304.0 * DEGREES_PER_POINT / k).abs() < 1e-3,
        "{far}"
    );
    assert_eq!(window(&h, WindowId::Character), stood);
    h.release();
    h.frame(&state);
    h.move_to(figure.x + 90.0, figure.y + 20.0);
    h.frame(&state);
    assert_eq!(h.ui.windows.doll_turn.turned, far);
    // With an item in hand the press is the item's: nothing turns.
    h.ui.drag = Some(Drag {
        item: ObjectId(0x8000_0001),
        from_shortcut: None,
        icon: None,
        look: None,
        spell_look: None,
        origin: (0.0, 0.0),
        active: true,
        on_click: None,
        spell: None,
        from_spell_slot: None,
        component: false,
        stance: None,
        command: None,
        button: None,
    });
    h.move_to(figure.x + figure.w / 2.0, figure.y + figure.h / 2.0);
    h.press();
    h.frame(&state);
    h.move_to(figure.x + figure.w / 2.0 + 40.0, figure.y + figure.h / 2.0);
    h.frame(&state);
    assert_eq!(h.ui.windows.doll_turn.turned, far);
    h.release();
    h.frame(&state);
    h.ui.drag = None;
    // Shut and opened again, the doll faces front.
    h.ui.windows.close(WindowId::Character);
    for _ in 0..40 {
        h.frame(&state);
    }
    h.ui.windows.open(WindowId::Character, -1.0);
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.windows.doll_turn.turned, 0.0);
}

#[test]
fn dragging_the_selected_character_turns_it_and_another_character_faces_front() {
    let state = GameState {
        connected: true,
        connect_phase: pyreal_horizon::ui::game::ConnectPhase::Ready,
        host: "127.0.0.1:9000".into(),
        world: Some("Test".into()),
        characters: vec![
            CharacterEntry {
                id: ObjectId(0x5000_0001),
                name: "First".into(),
                delete_seconds: 0,
            },
            CharacterEntry {
                id: ObjectId(0x5000_0002),
                name: "Second".into(),
                delete_seconds: 0,
            },
        ],
        known_looks: vec![ObjectId(0x5000_0001), ObjectId(0x5000_0002)],
        ..GameState::default()
    };
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.frame(&state);
    let k = h.ui.layout_scale(h.screen);
    let figure = h.ui.pregame.doll.expect("the character's place").0;
    drag(&mut h, &state, figure, -40.0);
    let turned = h.ui.pregame.doll_turn.turned;
    assert!(
        (turned - 40.0 * DEGREES_PER_POINT / k).abs() < 1e-3,
        "{turned}"
    );
    // It stays turned while the same character stands there.
    for _ in 0..90 {
        h.frame(&state);
    }
    assert_eq!(h.ui.pregame.doll_turn.turned, turned);
    h.input.keys.push(vk::DOWN);
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.pregame.selected, 1);
    assert_eq!(h.ui.pregame.doll_turn.turned, 0.0);
}
