//! The Map window in a dungeon: a World tab and a Dungeon tab, opened on the dungeon, unless the
//! world turns the dungeon map off; and the dungeon's floors read from each era's data.

use std::sync::Arc;

use pyreal_horizon::ui::dungeon::read_floors;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::WindowId;

use crate::Harness;

/// Holtburg Dungeon's landblock, and its first room.
const HOLTBURG_DUNGEON: u16 = 0x01F6;

fn in_the_dungeon() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        address: "test:1".into(),
        in_dungeon: true,
        cell: Some(u32::from(HOLTBURG_DUNGEON) << 16 | 0x0100),
        local: Some((50.0, -100.0, -12.0)),
        ..GameState::default()
    }
}

#[test]
fn the_map_opens_on_the_dungeon_tab_in_a_dungeon_and_on_the_world_outside() {
    let mut h = Harness::new(Default::default());
    let mut state = in_the_dungeon();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    h.frame(&state);
    assert!(h.ui.windows.dungeon.showing);
    // The world's picture is not drawn under the dungeon's.
    assert_eq!(h.ui.windows.map_picture, None);
    state.in_dungeon = false;
    state.cell = Some(0xA9B4_0003);
    h.frame(&state);
    h.frame(&state);
    assert!(!h.ui.windows.dungeon.showing);
    assert!(h.ui.windows.map_picture.is_some());
}

#[test]
fn a_world_that_turns_the_dungeon_map_off_keeps_the_world_tab_alone() {
    use pyreal_plugin_api::{FeatureRule, WorldPolicy};
    let mut h = Harness::new(Default::default());
    let mut state = in_the_dungeon();
    let mut policy = WorldPolicy::published(std::collections::BTreeMap::new());
    policy
        .features
        .insert("dungeon_map".into(), FeatureRule::Deny);
    state.world_policy = std::sync::Arc::new(policy);
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    h.frame(&state);
    assert!(!h.ui.windows.dungeon.showing);
    assert!(h.ui.windows.map_picture.is_some());
}

/// Holtburg Dungeon's floors in one era's data: several levels, each with floor.
fn holtburg_dungeon_reads(store: &pyreal_dat::RetailDatStore, era: &str) {
    let floors = read_floors(store, HOLTBURG_DUNGEON, 0x0100)
        .unwrap_or_else(|| panic!("Holtburg Dungeon's rooms read in the {era} data"));
    assert!(
        floors.levels.len() >= 2,
        "{era}: {} levels",
        floors.levels.len()
    );
    let (w, s, e, n) = floors.bounds;
    assert!(e - w > 20.0 && n - s > 20.0, "{era}: {:?}", floors.bounds);
    let (_, (pw, ph)) = floors.scale();
    assert!(pw <= 1700 && ph <= 1700, "{era}: {pw}x{ph}");
    // Its stairs lead up from one level and down from the next.
    assert!(
        linked_stairs(&floors).is_some(),
        "{era}: {} stairs",
        floors.stairs.len()
    );
}

/// A level and stairs that lead up from it and down from the level over it.
fn linked_stairs(
    floors: &pyreal_horizon::ui::dungeon::Floors,
) -> Option<(usize, pyreal_horizon::ui::dungeon::Stair)> {
    (0..floors.levels.len().saturating_sub(1)).find_map(|l| {
        floors
            .stairs_from(l)
            .into_iter()
            .find(|(s, up)| *up && floors.stairs_from(l + 1).contains(&(*s, false)))
            .map(|(s, _)| (l, s))
    })
}

#[test]
#[ignore = "reads the End of Retail, February 2005 and 1999 data: PYREAL_TEST_DAT_DIR and the others"]
fn holtburg_dungeon_s_floors_read_in_every_era_s_data() {
    use pyreal_dat::testing as dats;
    holtburg_dungeon_reads(&dats::open_store_or_fail(), "End of Retail");
    holtburg_dungeon_reads(&dats::open_classic_store_or_fail(), "February 2005");
    holtburg_dungeon_reads(&dats::open_launch_store_or_fail(), "1999");
}

/// The bridges of a dungeon are floor on the level they are walked onto from, and someone on one is
/// on that level rather than the pit's under it.
#[test]
#[ignore = "reads the End of Retail data: PYREAL_TEST_DAT_DIR"]
fn a_bridge_over_a_pit_is_floor_of_the_level_it_joins() {
    let store = pyreal_dat::testing::open_store_or_fail();
    // Saadia's Retreat.
    let floors = read_floors(&store, 0x013F, 0x0100).expect("its rooms");
    let bridges = floors.bridges();
    assert!(!bridges.is_empty());
    for (cell, (low, high), level) in bridges {
        let on = f32::midpoint(*low, *high);
        assert_eq!(floors.level_of(*cell, on), *level, "{cell:04X}");
    }
    assert!(
        bridges
            .iter()
            .any(|(cell, (low, _), level)| floors.level_of(*cell, low - 6.0) != *level),
        "a pit under one"
    );
}

/// The Dungeon tab in Holtburg Dungeon with the End of Retail data behind it, the player at
/// `spot` (a room and where in it) and one drudge with them `dz` higher where there is one, the
/// selection or not: the tooltip over the player and how opaque the drudge's body is drawn.
fn a_drudge_with_the_player(
    store: &Arc<pyreal_dat::RetailDatStore>,
    (room, (x, y, z)): (u16, (f32, f32, f32)),
    dz: Option<f32>,
    selected: bool,
) -> (Option<(String, Vec<String>)>, u32) {
    use pyreal_horizon::art::{AcArt as _, Art};
    use pyreal_horizon::ui::awareness::{mark_colour, Mark};
    use pyreal_horizon::ui::game::{Blip, BlipKind, Target};
    use pyreal_primitives::ObjectId;
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    art.set_ac_store(Arc::clone(store));
    let mut h = Harness {
        ui: pyreal_horizon::ui::HorizonUi::new(
            art,
            pyreal_horizon::options::HorizonOptions {
                awareness: pyreal_horizon::ui::awareness::Settings {
                    spoilers: true,
                    ..Default::default()
                },
                ..Default::default()
            },
        ),
        list: pyreal_horizon::draw::DrawList::default(),
        input: pyreal_horizon::ui::input::InputFrame::default(),
        screen: (1920.0, 1080.0),
    };
    let drudge = ObjectId(7);
    let mut state = in_the_dungeon();
    state.cell = Some(u32::from(HOLTBURG_DUNGEON) << 16 | u32::from(room));
    state.local = Some((x, y, z));
    state.heading = 40.0;
    state.targets = dz.map_or_else(Vec::new, |_| {
        vec![Blip {
            id: drudge,
            dx: 0.0,
            dy: 0.0,
            kind: BlipKind::Creature,
            colour: 0,
            shape: 0,
            name: "Drudge Skulker".into(),
        }]
    });
    state.blip_bits.insert(drudge, 0x10);
    state.heights.insert(drudge, dz.unwrap_or(0.0));
    if selected {
        state.target = Some(Target {
            id: drudge,
            ..Target::default()
        });
    }
    let start = std::time::Instant::now();
    while h.ui.windows.dungeon.floors.is_none() && start.elapsed().as_secs() < 60 {
        h.frame(&state);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    h.frame(&state);
    // The player's arrow, turned to the heading, is where the drudge is drawn.
    let map =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Map)
            .map(|(_, r)| r)
            .expect("the Map is open");
    let arrow = h
        .list
        .quads
        .iter()
        .find(|q| (q.turn - 40f32.to_radians()).abs() < 1e-3 && map.contains(q.dst.x, q.dst.y))
        .map(|q| (q.dst.x + q.dst.w / 2.0, q.dst.y + q.dst.h / 2.0))
        .expect("the player's arrow on the Dungeon tab");
    let body = mark_colour(Mark::Monster, 0) & 0x00FF_FFFF;
    let alpha = h
        .list
        .quads
        .iter()
        .filter(|q| q.colour & 0x00FF_FFFF == body && map.contains(q.dst.x, q.dst.y))
        .map(|q| q.colour >> 24)
        .max()
        .unwrap_or(0);
    h.move_to(arrow.0, arrow.1);
    h.frame(&state);
    let tip = h.ui.windows.tip().cloned();
    // A click on the map leaves it following the player.
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    assert!(h.ui.windows.dungeon.sight.centre.is_none());
    (tip, alpha)
}

#[test]
#[ignore = "reads the End of Retail data: PYREAL_TEST_DAT_DIR"]
fn a_drudge_on_another_level_of_holtburg_dungeon_is_dimmed_and_named_as_up_or_down() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let floors = read_floors(&store, HOLTBURG_DUNGEON, 0x0100).expect("the dungeon's rooms");
    // A room with floor over it on the next level up, and one with floor under it.
    let stacked = |step: isize| {
        (0..floors.levels.len()).find_map(|l| {
            let other = l.checked_add_signed(step)?;
            let h = *floors.levels.get(other)?;
            floors.rooms_on(l).into_iter().find_map(|room| {
                let (x, y, z) = floors.spot_in(room)?;
                (floors.level_at((x, y), h + 0.3) == other)
                    .then_some(((room, (x, y, z + 0.3)), h - z))
            })
        })
    };
    let (up_spot, up) = stacked(1).expect("a room under another");
    let (down_spot, down) = stacked(-1).expect("a room over another");
    let tip = |t: Option<(String, Vec<String>)>| t.expect("the drudge's tooltip");
    let (on, whole) = a_drudge_with_the_player(&store, up_spot, Some(0.0), false);
    assert_eq!(tip(on), ("Drudge Skulker".to_owned(), vec![]));
    assert_eq!(whole, 255);
    let (above, dim) = a_drudge_with_the_player(&store, up_spot, Some(up), false);
    assert_eq!(tip(above).1, ["One level up."]);
    assert!((120..=160).contains(&dim), "drawn at {dim} of 255");
    let (below, dim) = a_drudge_with_the_player(&store, down_spot, Some(down), false);
    assert_eq!(tip(below).1, ["One level down."]);
    assert!((120..=160).contains(&dim), "drawn at {dim} of 255");
    // The selection on another level is drawn whole, and still named as up.
    let (chosen, whole) = a_drudge_with_the_player(&store, up_spot, Some(up), true);
    assert_eq!(tip(chosen).1, ["One level up."]);
    assert_eq!(whole, 255);
}

#[test]
#[ignore = "reads the End of Retail data: PYREAL_TEST_DAT_DIR"]
fn stairs_in_holtburg_dungeon_are_named_up_from_their_foot_and_down_from_their_top() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let floors = read_floors(&store, HOLTBURG_DUNGEON, 0x0100).expect("the dungeon's rooms");
    let (level, stair) = linked_stairs(&floors).expect("stairs between two levels");
    // The player stands on each level where the stairs are drawn, under the pointer.
    let on = |l: usize| {
        let room = floors.rooms_on(l)[0];
        let (x, y) = if l == level { stair.foot } else { stair.top };
        (room, (x, y, floors.levels[l] + 0.3))
    };
    let tip = |l| {
        a_drudge_with_the_player(&store, on(l), None, false)
            .0
            .map(|t| t.0)
    };
    assert_eq!(tip(level).as_deref(), Some("Stairs up"));
    assert_eq!(tip(level + 1).as_deref(), Some("Stairs down"));
}

#[test]
#[ignore = "reads the End of Retail data: PYREAL_TEST_DAT_DIR"]
fn a_portal_to_the_central_courtyard_of_the_starter_dungeon_shows_that_part_on_both_maps() {
    use pyreal_horizon::art::{AcArt as _, Art};
    const BLOCK: u16 = 0x8603;
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    // The entrance's part doesn't reach the courtyard by doorways: only a portal does.
    let entrance = read_floors(&store, BLOCK, 0x0100).expect("the entrance's rooms");
    let courtyard = read_floors(&store, BLOCK, 0x01F6).expect("the courtyard's rooms");
    assert!(!entrance.has(0x01F6) && courtyard.has(0x01E0));
    assert_ne!(entrance.part(), courtyard.part());
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    art.set_ac_store(Arc::clone(&store));
    let options = pyreal_horizon::options::HorizonOptions {
        rynthsuite: true,
        awareness: pyreal_horizon::ui::awareness::Settings {
            spoilers: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut h = Harness {
        ui: pyreal_horizon::ui::HorizonUi::new(art, options),
        list: pyreal_horizon::draw::DrawList::default(),
        input: pyreal_horizon::ui::input::InputFrame::default(),
        screen: (1920.0, 1080.0),
    };
    let mut state = in_the_dungeon();
    state.cell = Some(u32::from(BLOCK) << 16 | 0x0100);
    state.local = entrance.spot_in(0x0100).or(Some((150.0, -200.0, 0.0)));
    let read = |h: &mut Harness, state: &GameState, cell: u16| {
        let start = std::time::Instant::now();
        while !h
            .ui
            .windows
            .dungeon
            .floors
            .as_ref()
            .is_some_and(|f| f.has(cell))
            && start.elapsed().as_secs() < 60
        {
            h.frame(state);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    read(&mut h, &state, 0x0100);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.ui.windows.open_by_name("dungeon-map");
    h.frame(&state);
    h.frame(&state);
    // A level and a middle chosen on each map in the entrance's part.
    h.ui.windows.dungeon.sight.level = Some(1);
    h.ui.windows.dungeon.sight.centre = Some((150.0, -200.0));
    h.ui.windows.dungeon_window.sight.centre = Some((150.0, -200.0));
    h.frame(&state);
    let drawn = h.ui.windows.dungeon.pictures();

    // The developer's report line: loc 0x860301F6 [39.989140 -89.205536 0.005000].
    state.cell = Some(0x8603_01F6);
    state.local = Some((39.989_14, -89.205_536, 0.005));
    read(&mut h, &state, 0x01F6);
    h.frame(&state);
    let start = std::time::Instant::now();
    while h.ui.windows.dungeon.pictures() == drawn && start.elapsed().as_secs() < 60 {
        h.frame(&state);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let floors =
        h.ui.windows
            .dungeon
            .floors
            .clone()
            .expect("the courtyard's floors");
    assert_eq!(floors.part(), courtyard.part());
    let (w, s, e, n) = floors.bounds;
    assert!(
        (w..=e).contains(&40.0) && (s..=n).contains(&-89.2),
        "{:?}",
        floors.bounds
    );
    assert_eq!(h.ui.windows.dungeon.sight.level, None);
    assert_eq!(h.ui.windows.dungeon.sight.centre, None);
    assert_eq!(h.ui.windows.dungeon_window.sight.centre, None);
    assert!(
        h.ui.windows.dungeon.pictures() > drawn,
        "no picture of the courtyard drawn"
    );
    assert!(!h
        .ui
        .windows
        .dungeon_window
        .texts
        .iter()
        .any(|t| t.contains("Reading")));
}
