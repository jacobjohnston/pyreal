//! The Dungeon Map window, RynthAi's dungeon map and route editor: it shows the route on the level
//! shown and those beside it, steps through the levels, turns with the player, adds, moves and
//! deletes waypoints with Edit Route on, asks before anything unsaved is dropped or another route
//! written over, and follows the text rules. The Map's Dungeon tab draws the same route from the
//! same layer. An instrument draws it into a PNG file for a person to look at.

use std::sync::Arc;

use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::dungeon::Floors;
use pyreal_horizon::ui::game::{Blip, BlipKind, GameState};
use pyreal_horizon::ui::input::{vk, InputFrame};
use pyreal_horizon::ui::panels::automation::CombatRequest;
use pyreal_horizon::ui::panels::dungeon_window::Settings;
use pyreal_horizon::ui::panels::navigation::{
    MapSpot, NavAt, NavKind, NavPointView, NavRequest, NavView,
};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::scheme::ColourScheme;
use pyreal_horizon::ui::HorizonUi;
use pyreal_primitives::ObjectId;

use super::common::{breaks_text_rules, click_rect, in_world};
use crate::Harness;

/// Holtburg Dungeon's landblock.
const BLOCK: u16 = 0x01F6;
/// Where the player stands, in landblock metres.
const YOU: (f32, f32, f32) = (50.0, -100.0, -12.0);

/// A hall and a passage on the bottom level, a room over the hall's north end, and a room on a
/// third level off to the north east.
fn floors() -> Floors {
    Floors::of_rooms(
        BLOCK,
        &[
            (0x0100, (30.0, -120.0, 70.0, -80.0), -12.0),
            (0x0101, (70.0, -104.0, 110.0, -96.0), -12.0),
            (0x0102, (40.0, -92.0, 66.0, -68.0), 0.0),
            (0x0103, (74.0, -70.0, 104.0, -50.0), 12.0),
        ],
    )
}

fn spot(x: f32, y: f32, z: f32) -> MapSpot {
    MapSpot::of(
        192.0 + f64::from(x),
        246.0 * 192.0 + f64::from(y),
        f64::from(z),
    )
}

fn step(id: u64, kind: NavKind, label: &str, (x, y, z): (f32, f32, f32)) -> NavPointView {
    NavPointView {
        id,
        kind,
        label: label.into(),
        detail: "97.80N, 99.60W".into(),
        spot: Some(spot(x, y, z)),
        ..NavPointView::default()
    }
}

/// A saved loop: two waypoints on the bottom level and a wait on the level above.
fn route() -> NavView {
    NavView {
        in_world: true,
        file: Some("Holtburg.nav".into()),
        name: "Holtburg".into(),
        routes: vec!["Holtburg.nav".into(), "Mite Maze.nav".into()],
        points: vec![
            step(11, NavKind::Point, "Waypoint", (40.0, -110.0, -12.0)),
            step(12, NavKind::Point, "Waypoint", (62.0, -100.0, -12.0)),
            step(13, NavKind::Pause, "Wait", (50.0, -80.0, 0.0)),
        ],
        ..NavView::default()
    }
}

fn in_the_dungeon() -> GameState {
    GameState {
        in_dungeon: true,
        cell: Some(u32::from(BLOCK) << 16 | 0x0100),
        local: Some(YOU),
        ..in_world()
    }
}

fn harness_and_art() -> (Harness, Arc<Art>) {
    let scheme = ColourScheme::Horizon;
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let art = Arc::new(Art::new(Arc::new(pieces)).with_scheme(scheme.scheme()));
    let options = HorizonOptions {
        colour_scheme: scheme,
        rynthsuite: true,
        awareness: pyreal_horizon::ui::awareness::Settings {
            spoilers: true,
            ..Default::default()
        },
        ..HorizonOptions::default()
    };
    let h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), options),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (1920.0, 1080.0),
    };
    (h, art)
}

/// The window open in the dungeon over `view`.
fn opened_with(state: &GameState, view: NavView) -> (Harness, Arc<Art>) {
    let (mut h, art) = harness_and_art();
    h.ui.windows.dungeon.floors = Some(Arc::new(floors()));
    h.frame(state);
    h.ui.windows.navigation.set_view(view);
    h.ui.windows.open_by_name("dungeon-map");
    for _ in 0..3 {
        h.frame(state);
    }
    let _ = h.ui.windows.automation.take_combat_requests();
    (h, art)
}

fn opened(view: NavView) -> (Harness, GameState) {
    let state = in_the_dungeon();
    let (h, _) = opened_with(&state, view);
    (h, state)
}

fn find(h: &Harness, name: &str) -> Option<Rect> {
    h.ui.windows
        .dungeon_window
        .controls
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
}

fn click(h: &mut Harness, state: &GameState, name: &str) {
    let r = find(h, name).unwrap_or_else(|| {
        panic!(
            "no control {name:?} in {:?}",
            h.ui.windows.dungeon_window.controls
        )
    });
    click_rect(h, state, r);
}

/// The route edits asked for since the last call.
fn asked(h: &mut Harness) -> Vec<NavRequest> {
    h.ui.windows
        .automation
        .take_combat_requests()
        .into_iter()
        .filter_map(|r| match r {
            CombatRequest::Nav(n) => Some(n),
            _ => None,
        })
        .collect()
}

fn shows(h: &Harness, text: &str) -> bool {
    h.ui.windows.dungeon_window.texts.iter().any(|t| t == text)
}

/// Where the map drew the spot `(x, y)` last frame.
fn on_map(h: &Harness, x: f32, y: f32) -> (f32, f32) {
    h.ui.windows
        .dungeon_window
        .view
        .expect("the map is drawn")
        .on((x, y))
}

fn click_at(h: &mut Harness, state: &GameState, (x, y): (f32, f32)) {
    click_rect(h, state, Rect::new(x - 1.0, y - 1.0, 2.0, 2.0));
}

fn drawn(h: &Harness) -> Vec<u64> {
    let mut ids: Vec<u64> =
        h.ui.windows
            .dungeon_window
            .drawn
            .iter()
            .map(|d| d.0)
            .collect();
    ids.sort_unstable();
    ids
}

/// The spot an add or a move asked for, in landblock metres.
fn local(s: MapSpot) -> (f32, f32, f32) {
    let (east, north, up) = s.metres();
    #[allow(clippy::cast_possible_truncation)]
    (
        (east - 192.0) as f32,
        (north - 246.0 * 192.0) as f32,
        up as f32,
    )
}

fn near(a: (f32, f32, f32), b: (f32, f32, f32)) -> bool {
    (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5 && (a.2 - b.2).abs() < 0.05
}

#[test]
fn it_opens_by_name_and_shows_the_route_on_the_level_shown_and_those_beside_it() {
    assert_eq!(
        WindowId::from_name("dungeon-map"),
        Some(WindowId::DungeonMap)
    );
    assert!(WindowId::ALL.contains(&WindowId::DungeonMap));
    let (mut h, state) = opened(route());
    assert!(h.ui.windows.is_open(WindowId::DungeonMap));
    assert!(shows(&h, "Holtburg"));
    assert!(shows(&h, "The route has 3 steps."));
    // The player's level and the one over it, so all three steps.
    assert_eq!(drawn(&h), [11, 12, 13]);
    assert!(shows(&h, "Level 3 of 3"), "level 1 is the top");
    let at = h.ui.windows.dungeon_window.drawn[0].1;
    let want = on_map(&h, 40.0, -110.0);
    assert!((at.0 - want.0).abs() < 1.0 && (at.1 - want.1).abs() < 1.0);
    // Two up, the player's level is too far below to show its steps, until All Levels.
    click(&mut h, &state, "up");
    click(&mut h, &state, "up");
    assert!(shows(&h, "Level 1 of 3"));
    assert_eq!(drawn(&h), [13]);
    click(&mut h, &state, "all levels");
    assert_eq!(drawn(&h), [11, 12, 13]);
    click(&mut h, &state, "all levels");
    click(&mut h, &state, "here");
    assert!(shows(&h, "Level 3 of 3"));
    assert_eq!(drawn(&h), [11, 12, 13]);
    click(&mut h, &state, "show route");
    assert!(drawn(&h).is_empty());
    assert!(asked(&mut h).is_empty(), "looking changes nothing");
}

#[test]
fn outdoors_it_says_the_map_is_for_dungeons() {
    let mut state = in_the_dungeon();
    state.in_dungeon = false;
    state.cell = Some(0xA9B4_0003);
    let (h, _) = opened_with(&state, route());
    assert!(shows(
        &h,
        "You are outdoors. The map shows while you are in a dungeon."
    ));
    assert!(find(&h, "map").is_none());
    assert!(find(&h, "edit").is_none());
    assert!(find(&h, "save as").is_some());
}

#[test]
fn a_click_adds_nothing_until_edit_route_is_on() {
    let (mut h, state) = opened(route());
    let at = on_map(&h, 56.0, -90.0);
    click_at(&mut h, &state, at);
    assert!(asked(&mut h).is_empty());
}

#[test]
fn edit_route_adds_after_the_step_selected_on_the_floor_clicked() {
    let (mut h, state) = opened(route());
    click(&mut h, &state, "edit");
    assert!(h.ui.windows.dungeon_window.editing);
    assert!(
        !h.ui.windows.dungeon_window.follows(),
        "the map holds still"
    );
    let at = on_map(&h, 56.0, -90.0);
    click_at(&mut h, &state, at);
    let asks = asked(&mut h);
    let [NavRequest::AddOnMap(s, NavAt::End)] = asks.as_slice() else {
        panic!("{asks:?}");
    };
    assert!(near(local(*s), (56.0, -90.0, -12.0)), "{:?}", local(*s));

    // The step just added is selected, and the next goes after it.
    let mut view = route();
    view.points
        .push(step(14, NavKind::Point, "Waypoint", (56.0, -90.0, -12.0)));
    h.ui.windows.navigation.set_view(view);
    h.frame(&state);
    assert_eq!(h.ui.windows.dungeon_window.selected, Some(14));
    let at = on_map(&h, 45.0, -90.0);
    click_at(&mut h, &state, at);
    assert!(matches!(
        asked(&mut h).as_slice(),
        [NavRequest::AddOnMap(_, NavAt::After(14))]
    ));

    // Off every floor nothing is added.
    let at = on_map(&h, 90.0, -75.0);
    click_at(&mut h, &state, at);
    assert!(asked(&mut h).is_empty());
    assert!(shows(&h, "Click on a floor to add a step."));

    // Escape lets the selection go and the window stays.
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    assert_eq!(h.ui.windows.dungeon_window.selected, None);
    assert!(h.ui.windows.is_open(WindowId::DungeonMap));
    click(&mut h, &state, "edit");
    assert!(!h.ui.windows.dungeon_window.editing);
    assert!(h.ui.windows.dungeon_window.follows(), "following again");
}

#[test]
fn edit_route_selects_drags_and_deletes_a_step() {
    let (mut h, state) = opened(route());
    click(&mut h, &state, "edit");
    let first = on_map(&h, 40.0, -110.0);
    click_at(&mut h, &state, first);
    assert_eq!(h.ui.windows.dungeon_window.selected, Some(11));
    assert!(asked(&mut h).is_empty());

    // Dragged to another place on the floor.
    let to = on_map(&h, 36.0, -86.0);
    h.move_to(first.0, first.1);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.move_to(to.0, to.1);
    h.frame(&state);
    h.release();
    h.frame(&state);
    let asks = asked(&mut h);
    let [NavRequest::MoveOnMap(11, s)] = asks.as_slice() else {
        panic!("{asks:?}");
    };
    assert!(near(local(*s), (36.0, -86.0, -12.0)), "{:?}", local(*s));

    // Let go off the floor, it stays put.
    let off = on_map(&h, 90.0, -75.0);
    h.move_to(first.0, first.1);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.move_to(off.0, off.1);
    h.frame(&state);
    h.release();
    h.frame(&state);
    assert!(asked(&mut h).is_empty());

    // A right click on a step offers the rest.
    h.move_to(first.0, first.1);
    h.frame(&state);
    h.input.pressed[1] = true;
    h.frame(&state);
    h.frame(&state);
    click(&mut h, &state, "menu Go Here Next");
    assert_eq!(asked(&mut h), vec![NavRequest::GoTo(11)]);
    h.move_to(first.0, first.1);
    h.frame(&state);
    h.input.pressed[1] = true;
    h.frame(&state);
    h.frame(&state);
    click(&mut h, &state, "menu Delete");
    assert_eq!(asked(&mut h), vec![NavRequest::Remove(vec![11])]);
}

#[test]
fn dragging_the_map_pans_it_and_ends_following() {
    let (mut h, state) = opened(route());
    let scale = h.ui.windows.dungeon_window.view.expect("the map").scale;
    let from = on_map(&h, 50.0, -90.0);
    h.move_to(from.0, from.1);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.move_to(from.0 + 50.0, from.1);
    h.frame(&state);
    h.release();
    h.frame(&state);
    let w = &h.ui.windows.dungeon_window;
    assert!(!w.follows());
    let centre = w.sight.centre.expect("held where dragged");
    assert!(
        (centre.0 - (YOU.0 - 50.0 / scale)).abs() < 0.1,
        "{centre:?}"
    );
    assert!(asked(&mut h).is_empty());
    // Follow takes it back to the player.
    click(&mut h, &state, "follow");
    assert!(h.ui.windows.dungeon_window.follows());
}

#[test]
fn nothing_unsaved_is_dropped_and_no_other_route_written_over_without_a_yes() {
    let (mut h, state) = opened(NavView {
        dirty: true,
        ..route()
    });
    assert!(shows(&h, "Holtburg (unsaved)"));
    click(&mut h, &state, "route");
    click(&mut h, &state, "item Mite Maze");
    assert!(asked(&mut h).is_empty());
    assert!(shows(&h, "Drop the unsaved changes to Holtburg?"));
    click(&mut h, &state, "confirm no");
    assert!(asked(&mut h).is_empty());
    click(&mut h, &state, "new");
    click(&mut h, &state, "confirm yes");
    assert_eq!(asked(&mut h), vec![NavRequest::New]);

    // Save As to the name of another route asks first.
    click(&mut h, &state, "save as");
    h.input.chars = "mite maze".chars().collect();
    h.frame(&state);
    click(&mut h, &state, "name ok");
    assert!(asked(&mut h).is_empty());
    assert!(shows(&h, "Replace the route Mite Maze?"));
    click(&mut h, &state, "confirm yes");
    assert_eq!(
        asked(&mut h),
        vec![NavRequest::SaveOver("Mite Maze.nav".into())]
    );

    // A name no route has is saved at once.
    click(&mut h, &state, "save as");
    h.input.chars = "Lower hall".chars().collect();
    h.frame(&state);
    click(&mut h, &state, "name ok");
    assert_eq!(asked(&mut h), vec![NavRequest::SaveAs("Lower hall".into())]);
    click(&mut h, &state, "save");
    click(&mut h, &state, "undo");
    assert_eq!(asked(&mut h), vec![NavRequest::Save]);
}

#[test]
fn every_line_the_window_shows_follows_the_text_rules() {
    let mut state = in_the_dungeon();
    state.targets = vec![Blip {
        id: ObjectId(7),
        dx: 0.0,
        dy: 8.0,
        kind: BlipKind::Creature,
        colour: 0,
        shape: 0,
        name: "Drudge Skulker".into(),
    }];
    let (mut h, _) = opened_with(&state, route());
    click(&mut h, &state, "edit");
    let first = on_map(&h, 40.0, -110.0);
    h.move_to(first.0, first.1);
    h.frame(&state);
    let (title, lines) = h.ui.windows.tip().cloned().expect("the step's tooltip");
    assert_eq!(title, "Step 1, Waypoint");
    let mut all = h.ui.windows.dungeon_window.texts.clone();
    all.push(title);
    all.extend(lines);
    for t in &all {
        assert!(
            breaks_text_rules(t).is_none(),
            "{t:?}: {:?}",
            breaks_text_rules(t)
        );
    }
}

#[test]
fn the_legend_shows_while_its_key_is_pointed_at_and_stays_once_clicked() {
    let (mut h, state) = opened(route());
    assert_eq!(find(&h, "legend box"), None);
    let key = find(&h, "legend").expect("the legend's key");
    h.move_to(key.x + key.w / 2.0, key.y + key.h / 2.0);
    h.frame(&state);
    h.frame(&state);
    let map = find(&h, "map").expect("the map");
    let legend = find(&h, "legend box").expect("the legend");
    assert!(legend.x >= map.x && legend.bottom() <= map.bottom());
    click(&mut h, &state, "legend");
    h.move_to(5.0, 5.0);
    h.frame(&state);
    h.frame(&state);
    assert!(find(&h, "legend box").is_some(), "kept open");
    click(&mut h, &state, "legend");
    h.move_to(5.0, 5.0);
    h.frame(&state);
    h.frame(&state);
    assert_eq!(find(&h, "legend box"), None);
}

#[test]
fn the_switches_are_kept_and_read_back() {
    let mut s = Settings {
        toolbar: false,
        ..Settings::default()
    };
    s.shows.rotate = true;
    s.shows.all_levels = true;
    s.shows.legend = true;
    s.shows.route = false;
    assert_eq!(Settings::parse(&s.to_text()), s);
    // An older file's marker sizes and switches are passed over.
    let old = "doors=false\ncreatures=true\nrotate=true\nyou=2\nradar-show-monsters=true,1,11\n";
    let read = Settings::parse(old);
    assert!(read.shows.rotate);
    assert_eq!(
        Settings::parse("rubbish\nroute=maybe\n"),
        Settings::default()
    );
}

#[test]
fn rotate_turns_the_map_to_the_player_except_while_edit_route_holds_it() {
    let mut state = in_the_dungeon();
    state.heading = 90.0;
    let (mut h, _) = opened_with(&state, route());
    let heading = |h: &Harness| h.ui.windows.dungeon_window.view.expect("the map").heading;
    assert!(heading(&h).abs() < 1e-6, "north up at first");
    click(&mut h, &state, "rotate");
    assert!(h.ui.windows.dungeon_window.settings.shows.rotate);
    assert!((heading(&h) - 90.0).abs() < 1e-6);
    // Facing east, a step east of the player is straight above them on the map.
    let you = on_map(&h, YOU.0, YOU.1);
    let east = on_map(&h, YOU.0 + 10.0, YOU.1);
    assert!(
        (east.0 - you.0).abs() < 0.5 && east.1 < you.1,
        "{you:?} {east:?}"
    );
    click(&mut h, &state, "edit");
    assert!(heading(&h).abs() < 1e-6, "north up while editing");
    click(&mut h, &state, "edit");
    assert!((heading(&h) - 90.0).abs() < 1e-6, "turned again after");
}

#[test]
fn the_zoom_slider_and_markers_key_work_and_the_window_follows_the_dashboard_s_size() {
    use pyreal_horizon::ui::panels::options::tab;
    let (mut h, state) = opened(route());
    let scale = |h: &Harness| h.ui.windows.dungeon_window.view.expect("the map").scale;
    let fit = scale(&h);
    let slider = find(&h, "zoom").expect("the zoom slider");
    click_rect(
        &mut h,
        &state,
        Rect::new(slider.right() - 3.0, slider.y, 2.0, slider.h),
    );
    assert!(scale(&h) > fit * 6.0, "{} against {fit}", scale(&h));
    click(&mut h, &state, "here");
    assert!((scale(&h) - fit).abs() < 1e-3);
    click(&mut h, &state, "markers");
    assert!(h.ui.windows.is_open(WindowId::Options));
    assert_eq!(h.ui.windows.options_page.tab, tab::INTERFACE);
    assert!(pyreal_horizon::ui::panels::rynthai::follows_size(
        WindowId::DungeonMap
    ));
    // The markers panel and the level buttons are gone.
    for gone in ["level 1", "near levels", "markers reset", "reset"] {
        assert!(find(&h, gone).is_none(), "{gone}");
    }
}

#[test]
fn the_map_s_dungeon_tab_draws_the_same_route_and_switches_it_off_on_its_own() {
    let state = in_the_dungeon();
    let (mut h, _) = opened_with(&state, route());
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    h.frame(&state);
    let steps = |h: &Harness| {
        let mut ids: Vec<u64> = h.ui.windows.dungeon.steps.iter().map(|s| s.0).collect();
        ids.sort_unstable();
        ids
    };
    assert_eq!(steps(&h), drawn(&h), "both maps draw the same steps");
    assert_eq!(steps(&h), [11, 12, 13]);
    let route =
        h.ui.windows
            .dungeon
            .controls
            .iter()
            .find(|c| c.0 == "Route")
            .map(|c| c.1)
            .expect("the Map's Route switch");
    click_rect(&mut h, &state, route);
    assert!(steps(&h).is_empty());
    assert_eq!(
        drawn(&h),
        [11, 12, 13],
        "the Dungeon Map's own switch is its own"
    );
    assert!(asked(&mut h).is_empty());
}

/// The Map's World and Dungeon tabs zoom with one control: the same round knob, as many points
/// across at every scale, and the Dungeon tab's minus and plus step a wheel notch.
#[test]
fn the_map_s_world_and_dungeon_tabs_draw_the_same_round_zoom_knob() {
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let knob = |h: &Harness, within: Rect| {
        let piece = art
            .piece("control.knob", h.ui.layout_scale(h.screen))
            .expect("the knob's art");
        let found: Vec<Rect> = h
            .list
            .quads
            .iter()
            .filter(|q| q.tex == Some(piece.tex) && q.src == piece.src)
            .map(|q| q.dst)
            .filter(|d| within.contains(d.x + d.w / 2.0, d.y + d.h / 2.0))
            .collect();
        assert_eq!(found.len(), 1, "one knob in {within:?}: {found:?}");
        found[0]
    };
    for scale in [1.0, 1.75] {
        let mut h = Harness {
            ui: HorizonUi::new(
                Arc::clone(&art),
                HorizonOptions {
                    scale: Some(scale),
                    ..HorizonOptions::default()
                },
            ),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (1920.0, 1080.0),
        };
        h.ui.windows.dungeon.floors = Some(Arc::new(floors()));
        let mut state = in_the_dungeon();
        h.frame(&state);
        h.ui.windows.open(WindowId::Map, 0.0);
        h.frame(&state);
        h.frame(&state);
        let control = |h: &Harness| {
            h.ui.windows
                .dungeon
                .controls
                .iter()
                .find(|c| c.0 == "zoom")
                .map(|c| c.1)
                .expect("the Dungeon tab's zoom")
        };
        let zoom = control(&h);
        let dungeon = knob(&h, zoom);
        // Plus and minus step a notch of the wheel.
        let (minus, plus) = pyreal_horizon::ui::kit::step_box_rects(zoom);
        click_rect(&mut h, &state, plus);
        assert!((h.ui.windows.dungeon.sight.zoom - 1.25).abs() < 1e-4);
        click_rect(&mut h, &state, minus);
        assert!((h.ui.windows.dungeon.sight.zoom - 1.0).abs() < 1e-4);
        state.in_dungeon = false;
        state.cell = Some(0xA9B4_0003);
        h.frame(&state);
        h.frame(&state);
        let world_zoom =
            h.ui.windows
                .map_view
                .bar
                .iter()
                .find(|c| c.0 == "Zoom")
                .map(|c| c.1)
                .expect("the World tab's zoom");
        let world = knob(&h, world_zoom);
        let k = h.ui.layout_scale(h.screen);
        for d in [dungeon, world] {
            assert!((d.w - d.h).abs() < f32::EPSILON, "round: {d:?}");
            assert!(
                (d.w - (16.0 * k).round()).abs() < f32::EPSILON,
                "{scale}: {d:?}"
            );
        }
        assert!(
            zoom.w < world_zoom.w,
            "the shorter track keeps the knob's size"
        );
    }
}

/// An instrument, not a check: draws the window into `<PYREAL_UI_SHOTS>/dungeon-map*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_dungeon_map_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let mut state = in_the_dungeon();
    state.heading = 40.0;
    state.targets = vec![
        Blip {
            id: ObjectId(7),
            dx: -3.0,
            dy: 9.0,
            kind: BlipKind::Creature,
            colour: 0,
            shape: 0,
            name: "Drudge Skulker".into(),
        },
        Blip {
            id: ObjectId(8),
            dx: 12.0,
            dy: 6.0,
            kind: BlipKind::Portal,
            colour: 0,
            shape: 0,
            name: "Surface Portal".into(),
        },
    ];
    let mut view = route();
    view.dirty = true;
    view.hunts = true;
    view.next = Some(1);
    view.points.extend([
        step(14, NavKind::Checkpoint, "Checkpoint", (66.0, -112.0, -12.0)),
        step(15, NavKind::Recall, "Recall", (90.0, -100.0, -12.0)),
        step(16, NavKind::Portal, "Portal", (34.0, -84.0, -12.0)),
    ]);
    view.said = Some("Added step 6: Waypoint.".into());
    let (mut h, art) = opened_with(&state, view);
    h.move_to(0.0, 0.0);
    h.frame(&state);
    crate::ui_shots::write(&dir.join("dungeon-map.png"), &h, &art);
    click(&mut h, &state, "rotate");
    h.move_to(0.0, 0.0);
    h.frame(&state);
    crate::ui_shots::write(&dir.join("dungeon-map-turned.png"), &h, &art);
    click(&mut h, &state, "rotate");
    click(&mut h, &state, "all levels");
    click(&mut h, &state, "edit");
    h.move_to(0.0, 0.0);
    h.frame(&state);
    crate::ui_shots::write(&dir.join("dungeon-map-all.png"), &h, &art);
}

/// An instrument, not a check: the rotate key on the Dungeon Map and on the Map's Dungeon tab, north
/// up and turned, in every colour scheme and the player's Custom colours, at 100, 150 and 200%,
/// into `<PYREAL_UI_SHOTS>/rotate-<map|rynth>-<scheme>-<scale>-<north|turned>.png`, and each
/// window's Up key beside it into `up-<map|rynth>-<scheme>-<scale>.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_rotate_keys_for_a_person_to_look_at() {
    use pyreal_rynthai_panel::theme::Custom;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = in_the_dungeon();
    let custom = Custom::from_all([
        0xFF5B_D6C8,
        0xFFF0_E070,
        0xFF14_1C24,
        0xFF0E_141A,
        0xFF22_2E3A,
        0xFF3A_4A5A,
        0xFFE6_EEF4,
        0xFF8A_9AA8,
    ]);
    let looks = ColourScheme::ALL
        .into_iter()
        .map(|s| (s, None, s.word()))
        .chain([(ColourScheme::Horizon, Some(custom), "custom")]);
    for (scheme, colours, word) in looks {
        for scale in [1.0f32, 1.5, 2.0] {
            let art = Arc::new(
                Art::new(Arc::new(pyreal_horizon::pieces::Pieces::built_in()))
                    .with_scheme(scheme.scheme()),
            );
            let options = HorizonOptions {
                colour_scheme: scheme,
                rynthsuite: true,
                scale: Some(scale),
                rynth_colours: pyreal_horizon::rynth_colours::Settings {
                    custom: colours.is_some(),
                    colours,
                },
                ..HorizonOptions::default()
            };
            let mut h = Harness {
                ui: HorizonUi::new(Arc::clone(&art), options),
                list: DrawList::default(),
                input: InputFrame::default(),
                screen: (1920.0 * scale, 1080.0 * scale),
            };
            h.ui.windows.dungeon.floors = Some(Arc::new(floors()));
            h.frame(&state);
            h.ui.windows.navigation.set_view(route());
            let pct = (scale * 100.0).round();
            for (map, on) in [
                ("rynth", false),
                ("rynth", true),
                ("map", false),
                ("map", true),
            ] {
                if map == "rynth" {
                    h.ui.windows.close(WindowId::Map);
                    h.ui.windows.open_by_name("dungeon-map");
                    h.ui.windows.dungeon_window.settings.shows.rotate = on;
                } else {
                    h.ui.windows.close(WindowId::DungeonMap);
                    h.ui.windows.open(WindowId::Map, 0.0);
                    h.ui.windows.dungeon.shows.rotate = on;
                }
                h.move_to(0.0, 0.0);
                for _ in 0..4 {
                    h.frame(&state);
                }
                let control = |h: &Harness, name: &str| {
                    if map == "rynth" {
                        find(h, name)
                    } else {
                        h.ui.windows
                            .dungeon
                            .controls
                            .iter()
                            .find(|c| c.0 == name)
                            .map(|c| c.1)
                    }
                    .expect("the key")
                };
                let pad = 8.0 * scale;
                let around =
                    |r: Rect| Rect::new(r.x - pad, r.y - pad, r.w + 2.0 * pad, r.h + 2.0 * pad);
                let turn = if on { "turned" } else { "north" };
                crate::ui_shots::write_part(
                    &dir.join(format!("rotate-{map}-{word}-{pct}-{turn}.png")),
                    &h,
                    &art,
                    Some(around(control(&h, "rotate"))),
                );
                if !on {
                    crate::ui_shots::write_part(
                        &dir.join(format!("up-{map}-{word}-{pct}.png")),
                        &h,
                        &art,
                        Some(around(control(&h, "up"))),
                    );
                }
            }
        }
    }
}

fn said(requests: &[pyreal_client_contract::UiRequest]) -> Vec<String> {
    requests
        .iter()
        .filter_map(|r| match r {
            pyreal_client_contract::UiRequest::ChatLineOnBehalf { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn right_click_at(h: &mut Harness, state: &GameState, (x, y): (f32, f32)) {
    h.move_to(x, y);
    h.frame(state);
    h.input.pressed[1] = true;
    h.frame(state);
    h.frame(state);
}

/// An administrator's right click on the Dungeon Map offers Teleport Here, which sends the
/// server's `@teleloc` for the room there, half a metre over its floor; with Edit Route on it
/// follows a step's rows. A player is offered none, and off the floor the window says why.
#[test]
fn the_dungeon_map_offers_an_administrator_teleport_here_to_the_floor_clicked() {
    use pyreal_horizon::ui::panels::map_teleport::NO_FLOOR;
    let admin = GameState {
        is_admin: true,
        ..in_the_dungeon()
    };
    for state in [in_the_dungeon(), admin] {
        let (mut h, _) = opened_with(&state, route());
        // The hall's floor, the bottom level's room 0x0100.
        let hall = on_map(&h, 36.0, -86.0);
        right_click_at(&mut h, &state, hall);
        if !state.is_admin {
            assert!(find(&h, "menu Teleport Here").is_none());
            continue;
        }
        let r = find(&h, "menu Teleport Here").expect("Teleport Here");
        let sent = said(&click_rect(&mut h, &state, r));
        assert_eq!(sent, ["@teleloc 0x01F60100 [36.000 -86.000 -11.500]"]);
        assert!(asked(&mut h).is_empty(), "the route is untouched");

        // Off the floor there is no menu, and the window says why.
        let off = on_map(&h, 90.0, -75.0);
        right_click_at(&mut h, &state, off);
        assert!(find(&h, "menu Teleport Here").is_none());
        assert!(
            shows(&h, NO_FLOOR),
            "{:?}",
            h.ui.windows.dungeon_window.texts
        );

        // With Edit Route on, a step's menu ends with it.
        click(&mut h, &state, "edit");
        let first = on_map(&h, 40.0, -110.0);
        right_click_at(&mut h, &state, first);
        assert!(find(&h, "menu Delete").is_some());
        let r = find(&h, "menu Teleport Here").expect("Teleport Here after the step's rows");
        assert!(r.y > find(&h, "menu Clear Selection").expect("its rows").y);
        let sent = said(&click_rect(&mut h, &state, r));
        assert_eq!(sent, ["@teleloc 0x01F60100 [40.000 -110.000 -11.500]"]);
        assert!(asked(&mut h).is_empty());
    }
}

/// The Map's Dungeon tab: an administrator's right click opens a menu of Teleport Here alone,
/// which sends the line for the room under the pointer; a player's opens none.
#[test]
fn the_map_s_dungeon_tab_offers_an_administrator_teleport_here() {
    let admin = GameState {
        is_admin: true,
        ..in_the_dungeon()
    };
    for state in [in_the_dungeon(), admin] {
        let (mut h, _) = opened_with(&state, route());
        h.ui.windows.open(WindowId::Map, 0.0);
        h.frame(&state);
        h.frame(&state);
        assert!(h.ui.windows.dungeon.showing);
        // Step 12 stands on the hall's floor at (62, -100).
        let at =
            h.ui.windows
                .dungeon
                .steps
                .iter()
                .find(|s| s.0 == 12)
                .map(|s| s.1)
                .expect("step 12 drawn");
        right_click_at(&mut h, &state, at);
        let Some((row, why)) = h.ui.windows.dungeon.menu_row else {
            assert!(!state.is_admin, "an administrator's menu");
            continue;
        };
        assert!(state.is_admin, "a player has no menu");
        assert_eq!(why, None);
        let sent = said(&click_rect(&mut h, &state, row));
        assert_eq!(sent, ["@teleloc 0x01F60100 [62.000 -100.000 -11.500]"]);
        assert!(h.ui.windows.dungeon.menu.is_none(), "a choice closes it");
    }
}

/// A picture made at each size a map zooms to held the frame up for a quarter of a second.
#[test]
fn zooming_makes_no_picture_at_the_size_it_is_drawn() {
    let state = in_the_dungeon();
    let (mut h, _) = opened_with(&state, NavView::default());
    for rotate in [false, true] {
        h.ui.windows.dungeon_window.settings.shows.rotate = rotate;
        let frame = |h: &mut Harness, turned: f32| {
            h.input.wheel = turned;
            h.frame(&state);
        };
        let map = find(&h, "map").expect("the map");
        h.move_to(map.x + map.w / 2.0, map.y + map.h / 2.0);
        frame(&mut h, 0.0);
        while h.ui.windows.dungeon.at_work() {
            frame(&mut h, 0.0);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        frame(&mut h, 0.0);
        let zoom = h.ui.windows.dungeon_window.sight.zoom;
        // A trackpad's: a small turn, then frames without one.
        for i in 0..45 {
            frame(&mut h, if i % 3 == 0 { 0.2 } else { 0.0 });
            let over = |q: &&pyreal_horizon::draw::Quad| {
                let met = q.dst.intersect(&map);
                q.tex.is_some() && met.is_some_and(|m| m.w * m.h > map.w * map.h / 12.0)
            };
            let whole: Vec<_> = h.list.quads.iter().filter(over).collect();
            assert!(!whole.is_empty(), "the floors are drawn");
            assert!(whole.iter().all(|q| q.stretched), "turned: {rotate}");
            let cut = |c: pyreal_horizon::draw::Rect| c.w <= map.w + 1.0 && c.h <= map.h + 1.0;
            let turned = |q: &&&pyreal_horizon::draw::Quad| q.turn != 0.0;
            assert!(
                whole.iter().filter(turned).all(|q| q.clip.is_some_and(cut)),
                "no wider than the map"
            );
        }
        assert!(h.ui.windows.dungeon_window.sight.zoom > zoom);
    }
}
