//! DreamWeave's map pins: asked for once, listed with their directions in its window, drawn on
//! the map and the radar, and set, hidden and cleared from both.

use pyreal_client_contract::UiRequest;
use pyreal_client_model::server_feed::FeedMessage;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Target};
use pyreal_horizon::ui::panels::dreamweave::native::pins_page::{
    CLEAR_ALL, DIRECTIONS, PIN_HERE, PIN_TARGET, STOP,
};
use pyreal_horizon::ui::panels::dreamweave::native::{PINS_VIEW, QUESTS_PAGE};
use pyreal_horizon::ui::panels::dreamweave::pins::{Ask, NAME_BYTES, UPDATE};
use pyreal_horizon::ui::panels::dreamweave::quests::{nav_numbered, NAV_ROUTE};
use pyreal_horizon::ui::panels::map::map_pixel;
use pyreal_horizon::ui::panels::map_pins::{CLEAR_PIN, HIDE_PIN, SET_PIN};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;

use crate::Harness;

/// The landblock of the pins, and where in the game's coordinates its middle is.
const CELL: u32 = 0xA9B4_0022;
const HERE: (f64, f64) = (42.45, 33.65);

/// A character on DreamWeave that has been sent `pins`: each its slot, flags and name.
fn with_pins(pins: &[(u8, u8, &str)]) -> GameState {
    let mut state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        world: Some("DreamWeave".into()),
        server_id: Some("dreamweave".into()),
        player_id: Some(ObjectId(0x5000_0001)),
        here: Some(HERE),
        radar_range: 75.0,
        ..GameState::default()
    };
    let mut body = vec![1, 0, 0, 0, 0, 0];
    body.extend(u16::try_from(pins.len()).unwrap().to_le_bytes());
    body.extend([0; 4]);
    for (slot, flags, name) in pins {
        let mut e = vec![*slot, *flags];
        e.extend(CELL.to_le_bytes());
        for v in [84.0f32 + 10.0 * f32::from(*slot), 96.0, 20.0] {
            e.extend(v.to_le_bytes());
        }
        e.extend([0; 2]);
        for s in [*name, if flags & 4 == 0 { "" } else { "Mite Maze" }] {
            e.extend(u16::try_from(s.len()).unwrap().to_le_bytes());
            e.extend(s.as_bytes());
        }
        body.extend(u16::try_from(e.len()).unwrap().to_le_bytes());
        body.extend(e);
    }
    push(&mut state, UPDATE, body);
    state
}

fn push(state: &mut GameState, opcode: u32, body: Vec<u8>) {
    let seq = state.dreamweave_feed.len() as u64 + 1;
    state.dreamweave_feed.push(FeedMessage {
        seq,
        opcode,
        body: body.into(),
    });
}

/// The pin messages `requests` hold: its subscription, its changes and its ways.
fn asked(requests: Vec<UiRequest>) -> Vec<Vec<u8>> {
    requests
        .into_iter()
        .filter_map(|r| match r {
            UiRequest::DreamWeaveMessage(b) => Some(b),
            _ => None,
        })
        .filter(|b| matches!(b[0], 9 | 0x0B) || (b[0] == 0x14 && b[9] != 0))
        .collect()
}

fn click(h: &mut Harness, state: &GameState, r: Rect) -> Vec<Vec<u8>> {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let mut out = h.frame(state).requests;
    h.press();
    out.extend(h.frame(state).requests);
    h.release();
    out.extend(h.frame(state).requests);
    asked(out)
}

/// The window open on the pins.
fn listed(state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.frame(state);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    h.ui.windows.dreamweave.page = QUESTS_PAGE;
    h.ui.windows.dreamweave.quest_view = PINS_VIEW;
    h.frame(state);
    h.frame(state);
    h
}

fn button(h: &Harness, slot: u8, label: &str) -> Rect {
    let all = &h.ui.windows.dreamweave.pins.buttons;
    all.iter()
        .find(|(s, l, _)| (*s, *l) == (slot, label))
        .map_or_else(|| panic!("no {label} on {slot} in {all:?}"), |b| b.2)
}

#[test]
fn the_pins_are_asked_for_once_in_the_world() {
    let state = with_pins(&[]);
    let mut h = Harness::with_built_in_art();
    let sent: Vec<_> = (0..4)
        .flat_map(|_| asked(h.frame(&state).requests))
        .collect();
    assert_eq!(sent, [[9, 0, 0x57, 0x44, 1, 0, 0, 0]]);
}

#[test]
fn the_list_sets_hides_renames_and_clears_pins() {
    let mut state = with_pins(&[(1, 0, "Home"), (2, 1, "The Lost Ring"), (3, 2, "Mine")]);
    state.target = Some(Target {
        id: ObjectId(7),
        name: "Ulgrim".into(),
        ..Target::default()
    });
    let mut h = listed(&state);
    let press = |h: &mut Harness, slot, label: &str| {
        let at = button(h, slot, label);
        click(h, &state, at)
    };
    let one = |a: Ask| vec![a.message()];
    assert_eq!(
        press(&mut h, 0, PIN_HERE),
        one(Ask::Here(4, "42.5N 33.6E".into()))
    );
    let target = Ask::Target(4, ObjectId(7), "Ulgrim".into());
    assert_eq!(press(&mut h, 0, PIN_TARGET), one(target));
    assert_eq!(press(&mut h, 1, "Hide"), one(Ask::Hide(1)));
    assert_eq!(press(&mut h, 3, "Show"), one(Ask::Show(3)));
    assert_eq!(press(&mut h, 3, "Clear"), one(Ask::Clear(3)));
    // The quest's pin is the server's.
    let buttons = &h.ui.windows.dreamweave.pins.buttons;
    let quest: Vec<&str> = buttons.iter().filter(|b| b.0 == 2).map(|b| b.1).collect();
    assert_eq!(quest, [DIRECTIONS, "Hide"]);
    assert!(press(&mut h, 1, "Rename").is_empty());
    let name = &mut h.ui.windows.dreamweave.pins.renaming;
    name.as_mut().expect("being named").1 = "x".repeat(NAME_BYTES + 5);
    assert_eq!(
        press(&mut h, 1, "Save"),
        one(Ask::Rename(1, "x".repeat(NAME_BYTES)))
    );
    // Clear All asks first.
    assert!(press(&mut h, 0, CLEAR_ALL).is_empty());
    assert!(h.ui.windows.dreamweave.pins.clearing);
}

#[test]
fn a_pin_s_directions_are_listed_until_it_is_reached() {
    let mut state = with_pins(&[(1, 0, "Home")]);
    let mut h = listed(&state);
    let at = button(&h, 1, DIRECTIONS);
    // The ask is numbered, so its answer is told from an older one's.
    assert_eq!(click(&mut h, &state, at), [nav_numbered(1, 1, 1)]);
    let bare = h.list.quads.len();
    // One leg: its kind, flags, cell, place, 22 bytes more and its words.
    let mut leg = vec![0; 40];
    leg.extend([9, 0]);
    leg.extend(b"Walk home");
    let mut body = vec![1, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    body.extend(u16::try_from(leg.len()).unwrap().to_le_bytes());
    body.extend(leg);
    push(&mut state, NAV_ROUTE, body);
    h.frame(&state);
    assert_ne!(h.list.quads.len(), bare, "the leg in place of the wait");
    button(&h, 1, STOP);
    push(
        &mut state,
        NAV_ROUTE,
        vec![1, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0],
    );
    h.frame(&state);
    h.frame(&state);
    button(&h, 1, DIRECTIONS);
}

#[test]
fn the_map_shows_pins_and_its_menu_sets_hides_and_clears_them() {
    let state = with_pins(&[(1, 0, "Home"), (2, 2, "Mine"), (4, 4, "Den")]);
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.ui.windows.map_view.zoom = 8.0;
    h.ui.windows.map_view.centre = map_pixel(HERE.0, HERE.1);
    h.frame(&state);
    h.frame(&state);
    // The one hidden and the one in a dungeon are not on it.
    let marks = h.ui.windows.map_view.pin_marks.clone();
    assert_eq!(marks.iter().map(|m| m.0).collect::<Vec<_>>(), [1]);
    let choose = |h: &mut Harness, at: (f32, f32), label: &str| {
        h.move_to(at.0, at.1);
        h.frame(&state);
        h.input.pressed[1] = true;
        h.frame(&state);
        h.frame(&state);
        let rows = h.ui.windows.map_view.menu_rows.clone();
        let row = rows.iter().find(|r| r.0 == label);
        let row = row.unwrap_or_else(|| panic!("no {label} in {rows:?}")).1;
        click(h, &state, row)
    };
    let r = marks[0].1;
    let pin = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    assert_eq!(choose(&mut h, pin, HIDE_PIN), [Ask::Hide(1).message()]);
    assert_eq!(choose(&mut h, pin, CLEAR_PIN), [Ask::Clear(1).message()]);
    // On the ground, the first slot free.
    let area = h.ui.windows.map_picture.expect("the map's picture");
    let sent = choose(
        &mut h,
        (area.x + area.w * 0.3, area.y + area.h * 0.7),
        SET_PIN,
    );
    assert_eq!(sent[0][4 + 4..4 + 6], [3, 3], "set on the map, slot 3");
}

#[test]
fn the_radar_shows_pins_outdoors() {
    let mut state = with_pins(&[(1, 0, "Home"), (2, 2, "Mine")]);
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.frame(&state);
    let shown: Vec<u8> = h.ui.hud.pin_marks.iter().map(|m| m.0).collect();
    assert_eq!(shown, [1]);
    // A pin in reach stands at the blips' own scale: 58 m east of here.
    state.here = Some((HERE.0, HERE.1 - 0.25));
    h.frame(&state);
    let k = h.ui.layout_scale(h.screen);
    let d = 196.0 * k;
    let (centre, radius) = (h.screen.0 - 26.0 * k - d / 2.0, d / 2.0 - 16.0 * k);
    let at = h.ui.hud.pin_marks[0].1;
    let east = (at.x + at.w / 2.0 - centre) / radius * 75.0;
    assert!((east - 58.0).abs() < 1.0, "{east} m");
    state.in_dungeon = true;
    h.frame(&state);
    assert!(h.ui.hud.pin_marks.is_empty());
}

/// Not a claim: the pin list with one pin's directions, and the map with its pins, into
/// `<PYREAL_UI_SHOTS>/dreamweave-pins-<what>.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_pins_for_a_person_to_look_at() {
    use pyreal_horizon::ui::panels::dreamweave::quests::{Leg, Route};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let mut h = Harness::with_built_in_art();
    let art = h.ui.art.clone();
    let state = with_pins(&[
        (1, 0, "Home"),
        (2, 1, "The Lost Ring"),
        (3, 2, "Mine"),
        (5, 4, "Mite Queen"),
    ]);
    h.frame(&state);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    let dw = &mut h.ui.windows.dreamweave;
    (dw.page, dw.quest_view) = (QUESTS_PAGE, PINS_VIEW);
    dw.pins.way = Some(1);
    dw.pins.route = Some(Route::Legs {
        current: 0,
        legs: ["Take the portal to Holtburg", "Walk to 42.5N, 33.6E"]
            .map(|l| Leg {
                kind: 0,
                cell: 0,
                pos: [0.0; 3],
                label: l.into(),
            })
            .into(),
    });
    for _ in 0..30 {
        h.frame(&state);
    }
    crate::ui_shots::write(&dir.join("dreamweave-pins-list.png"), &h, &art);
    h.ui.windows.close(WindowId::DreamWeave);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.ui.windows.map_view.zoom = 8.0;
    h.ui.windows.map_view.centre = map_pixel(HERE.0, HERE.1);
    for _ in 0..30 {
        h.frame(&state);
    }
    let r = h.ui.windows.map_view.pin_marks[0].1;
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(&state);
    h.input.pressed[1] = true;
    for _ in 0..3 {
        h.frame(&state);
    }
    crate::ui_shots::write(&dir.join("dreamweave-pins-map.png"), &h, &art);
}
