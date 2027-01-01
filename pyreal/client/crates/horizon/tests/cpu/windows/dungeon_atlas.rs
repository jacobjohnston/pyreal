//! RynthSuite's Dungeon Atlas: it opens from the dashboard, finds a dungeon by name or landblock,
//! shows it whole and marked with Spoilers off, keeps to the player's own dungeon until another is
//! picked, and marks nothing from the lists on a server that fills dungeons its own way.

use std::sync::Arc;

use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::dungeon_atlas::Settings;
use pyreal_horizon::ui::panels::WindowId;

use super::common::{breaks_text_rules, click_rect, in_world};
use crate::Harness;

/// Mite Maze's landblock.
const MITE_MAZE: u16 = 0x01F8;

fn opened(state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.frame(state);
    h.ui.windows.open_by_name("dungeon-atlas");
    settle(&mut h, state);
    h
}

fn settle(h: &mut Harness, state: &GameState) {
    for _ in 0..3 {
        h.frame(state);
    }
}

fn click(h: &mut Harness, state: &GameState, name: &str) {
    let all = &h.ui.windows.dungeon_atlas.controls;
    let r = all
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
        .unwrap_or_else(|| panic!("no {name:?} in {all:?}"));
    click_rect(h, state, r);
}

fn shows(h: &Harness, text: &str) -> bool {
    h.ui.windows.dungeon_atlas.texts.iter().any(|t| t == text)
}

fn in_mite_maze() -> GameState {
    GameState {
        in_dungeon: true,
        cell: Some(u32::from(MITE_MAZE) << 16 | 0x0100),
        local: Some((50.0, -100.0, 0.0)),
        ..in_world()
    }
}

#[test]
fn a_right_click_on_the_dashboard_s_map_key_opens_and_closes_it() {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open_by_name("rynthai");
    for _ in 0..30 {
        h.frame(&state);
    }
    let map =
        h.ui.windows
            .rynthai
            .state
            .controls
            .iter()
            .find(|(n, _)| n == "launcher Map")
            .map(|(_, r)| *r)
            .expect("the Map launcher");
    for open in [true, false] {
        h.move_to(map.x + map.w / 2.0, map.y + map.h / 2.0);
        h.frame(&state);
        h.input.down[1] = true;
        h.input.pressed[1] = true;
        h.frame(&state);
        h.input.down[1] = false;
        h.input.pressed[1] = false;
        h.input.released[1] = true;
        h.frame(&state);
        h.input.released[1] = false;
        assert_eq!(h.ui.windows.is_open(WindowId::DungeonAtlas), open);
    }
}

#[test]
fn outside_a_dungeon_one_is_found_by_its_landblock_and_picked() {
    let state = in_world();
    let mut h = opened(&state);
    assert!(shows(&h, "You are not in a dungeon. Pick one from Maps."));
    h.ui.windows.dungeon_atlas.look_for("01f8");
    settle(&mut h, &state);
    assert!(shows(&h, "1 dungeon"));
    click(&mut h, &state, "dungeon 01F8");
    assert_eq!(h.ui.windows.dungeon_atlas.picked, Some(MITE_MAZE));
    settle(&mut h, &state);
    assert!(shows(&h, "Mite Maze"));
    click(&mut h, &state, "this");
    assert_eq!(h.ui.windows.dungeon_atlas.picked, None);
}

#[test]
fn it_keeps_to_the_player_s_dungeon_until_another_is_picked() {
    let state = in_mite_maze();
    let mut h = opened(&state);
    let block = |h: &Harness| h.ui.windows.dungeon_atlas.lookup.block();
    assert_eq!(block(&h), Some(MITE_MAZE));
    h.ui.windows.dungeon_atlas.look_for("01f6");
    settle(&mut h, &state);
    click(&mut h, &state, "dungeon 01F6");
    settle(&mut h, &state);
    assert_eq!(block(&h), Some(0x01F6));
}

#[test]
fn a_server_that_fills_dungeons_its_own_way_has_the_list_s_marks_in_the_atlas_alone() {
    let mut state = in_mite_maze();
    let mut h = opened(&state);
    let marks = |h: &Harness| {
        (
            h.ui.windows.dungeon.places.len(),
            h.ui.windows.dungeon_atlas.lookup.map.places.len(),
        )
    };
    let (map, atlas) = marks(&h);
    assert!(map > 10 && atlas > 10, "{map} {atlas}");
    state.server_id = Some("dreamweave".into());
    settle(&mut h, &state);
    assert_eq!(marks(&h), (0, atlas), "the Atlas alone keeps them");
}

#[test]
fn its_settings_are_its_own_and_read_back() {
    let s = Settings {
        all_levels: true,
        legend: true,
    };
    assert_eq!(Settings::parse(&s.to_text()), s);
    assert_eq!(
        Settings::parse("rubbish\nlegend=maybe\n"),
        Settings::default()
    );
    let state = in_mite_maze();
    let mut h = opened(&state);
    h.ui.windows.dungeon_atlas.settings = s;
    settle(&mut h, &state);
    let map = &h.ui.windows.dungeon_window.settings.shows;
    assert!(!map.legend && !map.all_levels);
}

#[test]
fn every_line_it_shows_follows_the_text_rules() {
    for state in [
        in_world(),
        in_mite_maze(),
        GameState {
            server_id: Some("dreamweave".into()),
            ..in_mite_maze()
        },
    ] {
        let h = opened(&state);
        for t in &h.ui.windows.dungeon_atlas.texts {
            assert!(breaks_text_rules(t).is_none(), "{t:?}");
        }
    }
}

#[test]
#[ignore = "reads the End of Retail data: PYREAL_TEST_DAT_DIR"]
fn a_dungeon_looked_up_is_read_whole_and_marked_with_spoilers_off() {
    use pyreal_horizon::art::{AcArt as _, Art};
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    art.set_ac_store(Arc::new(pyreal_dat::testing::open_store_or_fail()));
    let options = pyreal_horizon::options::HorizonOptions {
        rynthsuite: true,
        ..Default::default()
    };
    assert!(!options.awareness.spoilers);
    let mut h = Harness {
        ui: pyreal_horizon::ui::HorizonUi::new(art, options),
        ..Harness::with_built_in_art()
    };
    let state = in_world();
    h.frame(&state);
    h.ui.windows.open_by_name("dungeon-atlas");
    h.ui.windows.dungeon_atlas.picked = Some(MITE_MAZE);
    let start = std::time::Instant::now();
    while h.ui.windows.dungeon_atlas.lookup.map.floors.is_none() && start.elapsed().as_secs() < 60 {
        h.frame(&state);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    settle(&mut h, &state);
    let lookup = &h.ui.windows.dungeon_atlas.lookup;
    assert_eq!(
        lookup.map.floors.as_ref().map(|f| f.levels.len()),
        Some(2),
        "Mite Maze's levels"
    );
    assert!(lookup.map.spoilers && lookup.map.places.len() > 10);
    assert!(shows(&h, "Level 1 of 2") || shows(&h, "Level 2 of 2"));
    // Every control shows where the player is in the dungeon on DreamWeave.
    let inside = GameState {
        server_id: Some("dreamweave".into()),
        ..in_mite_maze()
    };
    h.ui.windows.dungeon_atlas.picked = None;
    settle(&mut h, &inside);
    // The list reaches the bottom beside the controls, which are under the map alone.
    let all = &h.ui.windows.dungeon_atlas.controls;
    let at = |name: &str| all.iter().find(|(n, _)| n == name).expect(name).1;
    let (list, map) = (at("dungeons"), at("map"));
    for name in ["up", "down", "all levels", "zoom in", "fit", "follow"] {
        let r = at(name);
        assert!(r.x >= map.x && r.right() <= map.right(), "{name}");
        assert!(r.y >= map.bottom(), "{name}");
        assert!((r.bottom() - list.bottom()).abs() < 1.0, "{name}");
    }
}
