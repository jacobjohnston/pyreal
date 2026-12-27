//! The player's corpse on both dungeon maps: a death in a dungeon is marked where the game lays the
//! corpse, and coming back in shows its stone on its level at once, in sight or not, after a portal
//! out and in and after logging in. Walking to it, over or under it on another level, keeps it.

use std::sync::Arc;

use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::corpse::{Lying, Place};
use pyreal_horizon::ui::dungeon::Floors;
use pyreal_horizon::ui::game::{Blip, BlipKind, ChatLine, GameState};
use pyreal_horizon::ui::panels::map::spot_in;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;

use super::common::in_world;
use crate::Harness;

/// Holtburg Dungeon's landblock, as a landcell's high half.
const BLOCK: u32 = 0x01F6_0000;
/// The player's corpse object.
const CORPSE: ObjectId = ObjectId(0x8000_0100);
const LOST: &str = "You've lost 70 Pyreals, and your Short Sword!";
/// Where the player comes in: the hall's middle, on the bottom level.
const HALL: (u16, (f32, f32, f32)) = (0x0100, (50.0, -100.0, -12.0));
/// The far end of the passage off the hall, 50 m east on the same level.
const PASSAGE: (u16, (f32, f32, f32)) = (0x0101, (100.0, -100.0, -12.0));
/// The room over the hall's north end, a level up.
const OVER: (u16, (f32, f32, f32)) = (0x0102, (52.0, -80.0, 0.0));

/// A hall and a passage on the bottom level, and a room over the hall's north end.
fn floors() -> Floors {
    Floors::of_rooms(
        0x01F6,
        &[
            (0x0100, (30.0, -120.0, 70.0, -80.0), -12.0),
            (0x0101, (70.0, -104.0, 110.0, -96.0), -12.0),
            (0x0102, (40.0, -92.0, 66.0, -68.0), 0.0),
        ],
    )
}

/// The player standing at `at` in room `room` of the dungeon, with `deaths` deaths.
fn below((room, (x, y, z)): (u16, (f32, f32, f32)), deaths: i32) -> GameState {
    let cell = BLOCK | u32::from(room);
    GameState {
        in_dungeon: true,
        cell: Some(cell),
        local: Some((x, y, z)),
        here: Some(spot_in(cell, x, y)),
        deaths: Some(deaths),
        radar_range: 75.0,
        ..in_world()
    }
}

/// Out on the land by Holtburg's life stone.
fn outside(deaths: i32) -> GameState {
    GameState {
        cell: Some(0xA9B4_0017),
        local: Some((100.0, 50.0, 60.0)),
        here: Some(spot_in(0xA9B4_0017, 100.0, 50.0)),
        deaths: Some(deaths),
        ..in_world()
    }
}

/// `state` with the corpse in sight where it lies, `(room, at)`: on the radar's list and as the
/// player's corpse in the world.
fn in_sight(mut state: GameState, (room, (x, y, z)): (u16, (f32, f32, f32))) -> GameState {
    let (px, py, pz) = state.local.expect("the player's place");
    state.targets.push(Blip {
        id: CORPSE,
        dx: x - px,
        dy: y - py,
        kind: BlipKind::Item,
        colour: 0,
        shape: 0,
        name: "Corpse of Tester".into(),
    });
    state.blip_bits.insert(CORPSE, 0x2000);
    state.heights.insert(CORPSE, z - pz);
    state.own_corpses.push(Lying {
        id: CORPSE,
        place: Place::at(BLOCK | u32::from(room), x, y, z),
    });
    state
}

/// The player, killed at `fell`, marked once the game says what it cost, then risen at the life
/// stone outside.
fn died(h: &mut Harness, fell: (u16, (f32, f32, f32))) {
    h.ui.windows.dungeon.floors = Some(Arc::new(floors()));
    h.frame(&below(fell, 1));
    h.frame(&below(fell, 2));
    let said = GameState {
        new_chat: vec![ChatLine {
            chat_type: 0,
            text: LOST.into(),
            window: 0,
        }],
        ..in_sight(below(fell, 2), fell)
    };
    h.frame(&said);
    let c = h.ui.windows.waypoints.corpse.newest().expect("marked");
    assert!(c.in_dungeon, "{c:?}");
    assert_eq!(c.cell, Some(BLOCK | u32::from(fell.0)));
    assert_eq!(c.z, Some(fell.1 .2));
    let risen = GameState {
        teleporting: true,
        ..outside(2)
    };
    h.frame(&risen);
    h.ui.time += 120.0;
    h.frame(&outside(2));
    // The world map leaves a dungeon's corpse out.
    h.ui.windows.open(WindowId::Map, h.ui.time);
    h.frame(&outside(2));
    h.frame(&outside(2));
    assert_eq!(h.ui.windows.map_view.corpse_marks, []);
    h.ui.windows.close(WindowId::Map);
}

/// Back in through the portal: the frames of the way in, then `window` open over `state`.
fn enter(h: &mut Harness, state: &GameState, window: WindowId) {
    for teleporting in [true, false, false] {
        h.frame(&GameState {
            teleporting,
            ..state.clone()
        });
    }
    h.ui.windows.close(WindowId::Map);
    h.ui.windows.close(WindowId::DungeonMap);
    h.ui.windows.open(window, h.ui.time);
    for _ in 0..3 {
        h.frame(state);
    }
}

/// The corpse's stone on `window`'s map last frame.
fn stone(h: &Harness, window: WindowId) -> Option<Rect> {
    if window == WindowId::Map {
        h.ui.windows.dungeon.corpse_stones.last().copied()
    } else {
        h.ui.windows.dungeon_window.corpse_stones.last().copied()
    }
}

/// The tooltip with the pointer on the stone.
fn stone_tip(h: &mut Harness, state: &GameState, window: WindowId) -> (String, Vec<String>) {
    let r = stone(h, window).expect("the corpse's stone");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.ui.windows.tip().cloned().expect("the stone's tooltip")
}

/// How opaque the stone was drawn last frame, of 255.
fn stone_alpha(h: &Harness, window: WindowId) -> u32 {
    let r = stone(h, window).expect("the corpse's stone");
    h.list
        .quads
        .iter()
        .find(|q| q.dst == r)
        .map_or(0, |q| q.colour >> 24)
}

/// Where the Dungeon Map drew `(x, y)` last frame.
fn on_map(h: &Harness, (x, y): (f32, f32)) -> (f32, f32) {
    h.ui.windows
        .dungeon_window
        .view
        .expect("the map is drawn")
        .on((x, y))
}

/// The stone's foot stands on `spot` in the Dungeon Map.
fn stands_on(h: &Harness, spot: (f32, f32)) {
    let r = stone(h, WindowId::DungeonMap).expect("the corpse's stone");
    let at = on_map(h, spot);
    let foot = (
        r.x + r.w / 2.0,
        r.y + r.h * pyreal_horizon::ui::corpse::MARK_FOOT,
    );
    assert!(
        (foot.0 - at.0).abs() < 0.5 && (foot.1 - at.1).abs() < 0.5,
        "foot {foot:?}, place {at:?}"
    );
}

/// For an administrator too, whose right click elsewhere offers Teleport Here.
#[test]
fn coming_back_into_the_dungeon_shows_a_corpse_out_of_sight_on_both_maps_at_once() {
    for (window, admin) in [
        (WindowId::Map, false),
        (WindowId::DungeonMap, false),
        (WindowId::Map, true),
        (WindowId::DungeonMap, true),
    ] {
        let mut h = Harness::with_built_in_art();
        died(&mut h, PASSAGE);
        let back = GameState {
            is_admin: admin,
            ..below(HALL, 2)
        };
        enter(&mut h, &back, window);
        let (title, lines) = stone_tip(&mut h, &back, window);
        assert_eq!(title, "Your corpse");
        assert_eq!(lines, ["50 m away.", "Right-click to forget it."]);
        assert_eq!(stone_alpha(&h, window), 255, "on the player's level");
        // Off the map east of the hall, it stands at the map's east edge.
        if window == WindowId::DungeonMap {
            let r = stone(&h, window).expect("the corpse's stone");
            let edge = on_map(&h, (100.0, -100.0));
            assert!(
                r.x + r.w < edge.0 && r.y < edge.1 && edge.1 < r.y + r.h,
                "{r:?}"
            );
        }
        // Walking to it, the corpse comes into sight: one stone, on its place.
        let mut near = below((0x0101, (80.0, -100.0, -12.0)), 2);
        h.frame(&near);
        near = in_sight(near, PASSAGE);
        near.is_admin = admin;
        for _ in 0..3 {
            h.frame(&near);
        }
        let (title, lines) = stone_tip(&mut h, &near, window);
        assert_eq!(title, "Your corpse");
        assert_eq!(lines[0], "20 m away.");
        if window == WindowId::DungeonMap {
            stands_on(&h, (100.0, -100.0));
        }
        assert!(h.ui.windows.waypoints.corpse.newest().is_some());
        // A right click on the stone forgets it, as on the radar.
        h.input.pressed[1] = true;
        h.frame(&near);
        assert_eq!(h.ui.windows.waypoints.corpse.newest(), None);
        h.frame(&near);
        assert_eq!(stone(&h, window), None);
        assert!(
            h.ui.windows.dungeon.menu.is_none(),
            "no menu over the stone"
        );
    }
}

#[test]
fn coming_back_in_with_the_corpse_in_sight_shows_its_stone_alone_where_it_lies() {
    let mut h = Harness::with_built_in_art();
    died(&mut h, (0x0101, (78.0, -100.0, -12.0)));
    // The game laid it a step from where the player fell, and sends it as they come in.
    let lies = (0x0101, (79.5, -99.0, -12.0));
    let back = in_sight(below(HALL, 2), lies);
    enter(&mut h, &back, WindowId::DungeonMap);
    stands_on(&h, (79.5, -99.0));
    let (title, lines) = stone_tip(&mut h, &back, WindowId::DungeonMap);
    assert_eq!(title, "Your corpse");
    assert_eq!(lines[0], "30 m away.");
    // Its object is not drawn again as a creature's corpse: the pointer by it names the stone.
    let at = on_map(&h, (79.5, -99.0));
    h.move_to(at.0 + 4.0, at.1 + 4.0);
    h.frame(&back);
    assert_eq!(
        h.ui.windows.tip().map(|t| t.0.as_str()),
        Some("Your corpse")
    );
    // The Map's Dungeon tab shows it too.
    enter(&mut h, &back, WindowId::Map);
    assert!(stone(&h, WindowId::Map).is_some());
}

#[test]
fn a_corpse_a_level_up_is_dimmed_named_and_kept_while_the_player_walks_under_it() {
    for window in [WindowId::Map, WindowId::DungeonMap] {
        let mut h = Harness::with_built_in_art();
        died(&mut h, OVER);
        let back = below(HALL, 2);
        enter(&mut h, &back, window);
        let (title, lines) = stone_tip(&mut h, &back, window);
        assert_eq!(title, "Your corpse");
        assert_eq!(
            lines,
            ["20 m away.", "One level up.", "Right-click to forget it."]
        );
        let alpha = stone_alpha(&h, window);
        assert!((120..=160).contains(&alpha), "drawn at {alpha} of 255");
        // Under it, 4 m off and a level down, it is out of sight but not gone.
        let under = below((0x0100, (52.0, -84.0, -12.0)), 2);
        for _ in 0..3 {
            h.frame(&under);
            h.ui.time += 5.0;
        }
        h.frame(&under);
        assert!(h.ui.windows.waypoints.corpse.newest().is_some(), "kept");
        assert!(stone(&h, window).is_some());
    }
}

#[test]
fn logging_in_inside_the_dungeon_shows_the_corpse_from_the_first_frames() {
    let dir = std::env::temp_dir().join(format!("pyreal-dungeon-corpse-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = Harness::with_built_in_art();
    h.ui.hud.settings_dir = Some(dir.clone());
    died(&mut h, OVER);
    let marked = h.ui.windows.waypoints.corpse.newest();
    for window in [WindowId::Map, WindowId::DungeonMap] {
        let mut h = Harness::with_built_in_art();
        h.ui.hud.settings_dir = Some(dir.clone());
        h.ui.windows.dungeon.floors = Some(Arc::new(floors()));
        let login = below(HALL, 2);
        h.ui.windows.open(window, 0.0);
        h.frame(&login);
        h.frame(&login);
        assert_eq!(h.ui.windows.waypoints.corpse.newest(), marked);
        let (_, lines) = stone_tip(&mut h, &login, window);
        assert_eq!(lines[1], "One level up.");
    }
    std::fs::remove_dir_all(&dir).ok();
}
