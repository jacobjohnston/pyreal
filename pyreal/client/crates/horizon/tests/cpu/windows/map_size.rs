//! The Map window sized by its edges and corners: how small and large it goes, what stays put,
//! the picture never stretched and its coordinates right at every shape, and the size kept.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::dungeon::Floors;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::map::{
    map_pixel, LEAST_ZOOM, MAP_SIZE, MARKERS, OVERVIEW_KEY, SET_WAYPOINT, WHOLE,
};
use pyreal_horizon::ui::panels::{places, sizes, WindowId};
use pyreal_horizon::ui::HorizonUi;

use super::common::in_world;
use crate::Harness;

/// A screen that offers both scales and has room for every shape at them.
const SCREEN: (f32, f32) = (2880.0, 1620.0);

/// The smallest the Map goes.
fn least() -> (f32, f32) {
    sizes::least(WindowId::Map).expect("the Map is sized")
}

/// The window's own size, its smallest, wide and short, and narrow and tall.
fn shapes() -> [Option<(f32, f32)>; 4] {
    let (w, h) = least();
    [None, Some((w, h)), Some((1000.0, h)), Some((w, 1000.0))]
}

fn state() -> GameState {
    GameState {
        coords: Some((42.2, 33.8)),
        ..in_world()
    }
}

/// The Map open at `scale` and `size`.
fn opened(state: &GameState, scale: f32, size: Option<(f32, f32)>) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.screen = SCREEN;
    h.ui = HorizonUi::new(
        std::sync::Arc::clone(&h.ui.art),
        HorizonOptions {
            scale: Some(scale),
            rynthsuite: true,
            ..HorizonOptions::default()
        },
    );
    h.frame(state);
    h.ui.windows.sizes.give(WindowId::Map, size);
    h.ui.windows.open(WindowId::Map, -1.0);
    for _ in 0..3 {
        h.frame(state);
    }
    h
}

/// The open Map drawn at `size`.
fn sized(h: &mut Harness, state: &GameState, size: Option<(f32, f32)>) {
    h.ui.windows.sizes.give(WindowId::Map, size);
    h.frame(state);
    h.frame(state);
}

fn window(h: &Harness) -> Rect {
    let k = h.ui.layout_scale(h.screen);
    h.ui.windows
        .rects(k)
        .into_iter()
        .find(|(id, _)| *id == WindowId::Map)
        .map(|(_, r)| r)
        .expect("the Map")
}

fn drag(h: &mut Harness, state: &GameState, from: (f32, f32), to: (f32, f32)) {
    h.move_to(from.0, from.1);
    h.frame(state);
    h.press();
    h.frame(state);
    h.move_to(to.0, to.1);
    h.frame(state);
    h.release();
    h.frame(state);
}

fn near(a: f32, b: f32, by: f32) -> bool {
    (a - b).abs() <= by
}

#[test]
fn the_corner_takes_the_window_down_to_its_smallest_and_up_to_the_screen() {
    let state = state();
    for scale in [1.0, 1.5] {
        let mut h = opened(&state, scale, None);
        let own = window(&h);
        let ((w, tall), _) = WindowId::Map.geometry();
        assert_eq!((own.w, own.h), (w * scale, tall * scale), "its own size");
        let corner = |r: Rect| (r.right() - 3.0, r.bottom() - 3.0);
        drag(&mut h, &state, corner(own), (own.x, own.y));
        let small = window(&h);
        assert!(near(small.w, own.w * 0.6, 0.5) && near(small.h, own.h * 0.6, 0.5));
        assert_eq!((small.x, small.y), (own.x, own.y), "its top left stays");
        drag(&mut h, &state, corner(small), (4000.0, 4000.0));
        let large = window(&h);
        assert_eq!((large.x, large.y), (own.x, own.y));
        assert!(near(large.right(), SCREEN.0, 0.5) && near(large.bottom(), SCREEN.1, 0.5));
    }
}

#[test]
fn an_edge_moves_alone_and_the_side_across_from_it_stays() {
    let state = state();
    let mut h = opened(&state, 1.0, None);
    let own = window(&h);
    let y = own.y + own.h / 2.0;
    drag(&mut h, &state, (own.x + 2.0, y), (own.x + 102.0, y + 40.0));
    let r = window(&h);
    assert!(near(r.right(), own.right(), 0.5) && near(r.w, own.w - 100.0, 0.5));
    assert_eq!((r.y, r.h), (own.y, own.h));
    let x = r.x + r.w / 2.0;
    drag(
        &mut h,
        &state,
        (x, r.bottom() - 2.0),
        (x + 50.0, r.bottom() - 62.0),
    );
    let low = window(&h);
    assert!(near(low.h, r.h - 60.0, 0.5));
    assert_eq!((low.x, low.y, low.w), (r.x, r.y, r.w));
    // The title bar moves the window, and a press inside it sizes nothing.
    drag(&mut h, &state, (x, low.y + 12.0), (x - 30.0, low.y + 12.0));
    drag(
        &mut h,
        &state,
        (x, low.y + 200.0),
        (x + 60.0, low.y + 260.0),
    );
    let moved = window(&h);
    assert_eq!((moved.w, moved.h), (low.w, low.h));
    assert!(near(moved.x, low.x - 30.0, 0.5));
}

/// The World tab's controls, for a player and for an administrator with their Teleport.
#[test]
fn the_panel_keeps_its_height_and_its_controls_stand_clear_of_each_other() {
    panel_and_controls(1.0);
}

#[test]
fn the_panel_keeps_its_height_and_its_controls_stand_clear_of_each_other_at_150() {
    panel_and_controls(1.5);
}

fn panel_and_controls(scale: f32) {
    for admin in [false, true] {
        let state = GameState {
            is_admin: admin,
            ..state()
        };
        let mut panel = None;
        let mut h = opened(&state, scale, None);
        for size in shapes() {
            sized(&mut h, &state, size);
            let (r, area) = (window(&h), h.ui.windows.map_picture.expect("the picture"));
            let was = *panel.get_or_insert(r.bottom() - area.bottom());
            assert!(
                near(r.bottom() - area.bottom(), was, 1.0),
                "{size:?} {scale}"
            );
            let bar = &h.ui.windows.map_view.bar;
            assert_eq!(
                bar.len(),
                if admin { 5 } else { 4 },
                "{size:?} {scale}: {bar:?}"
            );
            clear_of_each_other(bar, r, &format!("{size:?} at {scale}, admin {admin}"));
            // The corners the window is held by take no control's presses.
            let side = 20.0 * scale;
            for x in [r.x, r.right() - side] {
                let corner = Rect::new(x, r.bottom() - side, side, side);
                assert!(bar.iter().all(|(_, c)| c.intersect(&corner).is_none()));
            }
        }
    }
}

fn clear_of_each_other(bar: &[(&'static str, Rect)], window: Rect, what: &str) {
    for (i, (a, ra)) in bar.iter().enumerate() {
        assert!(
            ra.x >= window.x && ra.right() <= window.right() && ra.bottom() <= window.bottom(),
            "{a} {ra:?} outside {window:?}: {what}"
        );
        for (b, rb) in &bar[i + 1..] {
            assert!(
                ra.intersect(rb).is_none(),
                "{a} {ra:?} on {b} {rb:?}: {what}"
            );
        }
    }
}

#[test]
fn the_dungeon_tab_s_controls_fit_and_those_over_the_map_keep_their_presses() {
    let state = GameState {
        in_dungeon: true,
        cell: Some(0x01F6_0100),
        local: Some((50.0, -100.0, -12.0)),
        ..state()
    };
    let rooms = [
        (0x0100, (30.0, -120.0, 70.0, -80.0), -12.0),
        (0x0102, (40.0, -92.0, 66.0, -68.0), 0.0),
    ];
    for scale in [1.0, 1.5] {
        let mut h = opened(&state, scale, None);
        h.ui.windows.dungeon.floors = Some(std::sync::Arc::new(Floors::of_rooms(0x01F6, &rooms)));
        for size in shapes() {
            h.ui.windows.dungeon.sight = Default::default();
            sized(&mut h, &state, size);
            let what = format!("{size:?} at {scale}");
            let controls = h.ui.windows.dungeon.controls.clone();
            let r = window(&h);
            clear_of_each_other(&controls, r, &what);
            for name in [
                "level",
                "here",
                "all levels",
                "zoom",
                "Spoilers",
                "Route",
                "markers",
            ] {
                assert!(controls.iter().any(|(n, _)| *n == name), "{name}: {what}");
            }
            // The minus and plus of the zoom, wherever it stands, zoom, and a drag from it pans
            // nothing.
            let zoom = controls
                .iter()
                .find(|(n, _)| *n == "zoom")
                .expect("the zoom")
                .1;
            let plus = (zoom.right() - 6.0, zoom.y + zoom.h / 2.0);
            drag(&mut h, &state, plus, plus);
            assert!(h.ui.windows.dungeon.sight.zoom > 1.0, "{what}");
            drag(&mut h, &state, plus, (plus.0 + 30.0, plus.1 - 40.0));
            assert_eq!(h.ui.windows.dungeon.sight.centre, None, "{what}");
        }
    }
}

#[test]
fn the_picture_is_never_stretched_and_the_whole_of_it_shows_at_every_shape() {
    let state = state();
    for scale in [1.0, 1.5] {
        let mut h = opened(&state, scale, None);
        h.ui.windows.map_view.show(super::map::drawn());
        for size in shapes() {
            sized(&mut h, &state, size);
            // At first the picture fills the view's shorter side.
            h.ui.windows.map_view.zoom = 1.0;
            h.frame(&state);
            let shown = h.ui.windows.map_view.shown();
            assert!(near(shown.w.min(shown.h), MAP_SIZE, 0.5), "{size:?}");
            h.ui.windows.map_view.zoom = LEAST_ZOOM;
            h.frame(&state);
            let area = h.ui.windows.map_picture.expect("the picture");
            let whole = h.ui.art.lookup(OVERVIEW_KEY).flatten().expect("drawn");
            let quads = &h.list.quads;
            let at = quads
                .iter()
                .position(|q| q.tex == Some(whole.tex))
                .expect("shown");
            let picture = quads[at].dst;
            let fit = area.w.min(area.h);
            // The sea stands past each side of the picture, which has the sea by the coasts.
            let side = fit * MAP_SIZE / WHOLE * 2178.0 / 2048.0;
            assert!(side < fit * 0.95);
            assert!(
                near(picture.w, side, 0.5) && near(picture.h, side, 0.5),
                "{size:?}"
            );
            assert!(near(picture.x + side / 2.0, area.x + area.w / 2.0, 0.5));
            assert!(near(picture.y + side / 2.0, area.y + area.h / 2.0, 0.5));
            // The sea is under all of the map, the picture over it.
            let sea = quads[..at]
                .iter()
                .any(|q| q.dst == area && q.colour == 0xFF42_6185);
            assert!(sea, "{size:?}");
            // Its grid is over both, each line from one side of the map to the other.
            let lines = |across: bool| {
                quads[at..]
                    .iter()
                    .filter(|q| q.tex.is_none() && q.colour & 0x00FF_FFFF == 0x0018_1C22)
                    .filter(|q| {
                        if across {
                            q.dst.w == area.w
                        } else {
                            q.dst.h == area.h
                        }
                    })
                    .map(|q| if across { q.dst.y } else { q.dst.x })
                    .collect::<Vec<f32>>()
            };
            for (at, from, to) in [
                (lines(true), area.y, area.bottom()),
                (lines(false), area.x, area.right()),
            ] {
                let step = 150.0 * side / MAP_SIZE + 1.0;
                assert!(at.first().is_some_and(|l| *l <= from + step), "{size:?}");
                assert!(at.last().is_some_and(|l| *l >= to - step - 1.0), "{size:?}");
            }
        }
    }
}

#[test]
fn a_place_and_the_point_it_is_drawn_at_are_each_other_s_at_every_shape_and_zoom() {
    let state = state();
    let mut h = opened(&state, 1.0, None);
    for size in shapes() {
        sized(&mut h, &state, size);
        for zoom in [1.0, 2.0, 9.0] {
            let view = &mut h.ui.windows.map_view;
            view.zoom = zoom;
            view.centre = map_pixel(42.2, 33.8);
            h.frame(&state);
            let area = h.ui.windows.map_picture.expect("the picture");
            let view = &h.ui.windows.map_view;
            let at = view.on_screen(area, map_pixel(42.2, 33.8));
            assert!(area.contains(at.0, at.1), "{size:?} {zoom}");
            let back = view.on_picture(area, at);
            let want = map_pixel(42.2, 33.8);
            assert!(near(back.0, want.0, 0.5) && near(back.1, want.1, 0.5));
            // Ten units north are as far on the screen as ten east.
            let north = view.on_screen(area, map_pixel(52.2, 33.8));
            let east = view.on_screen(area, map_pixel(42.2, 43.8));
            assert!(near(at.1 - north.1, east.0 - at.0, 0.05), "{size:?} {zoom}");
            // The player's arrow stands on the place.
            let you = view.you_mark.expect("the arrow");
            assert!(near(you.x + you.w / 2.0, at.0, 0.5), "{size:?} {zoom}");
            // The place under the pointer is the one a right click acts on, or a pin's close by.
            h.move_to(at.0, at.1 - 30.0);
            h.frame(&state);
            h.input.pressed[1] = true;
            h.frame(&state);
            let menu = h.ui.windows.map_view.menu.take();
            let menu = menu.unwrap_or_else(|| panic!("no menu: {size:?} {zoom} {at:?} {area:?}"));
            let (x, y) = map_pixel(menu.place.0, menu.place.1);
            let drawn = h.ui.windows.map_view.on_screen(area, (x, y));
            assert!(
                near(drawn.0, at.0, 8.0) && near(drawn.1, at.1 - 30.0, 8.0),
                "{size:?} {zoom}: {drawn:?} for {at:?}"
            );
        }
    }
}

/// The ocean past the world's edges has no coordinates: a right click offers nothing there, and
/// one on the world beside it does.
#[test]
fn the_ocean_beside_the_world_is_no_place() {
    let state = state();
    let mut h = opened(&state, 1.0, shapes()[2]);
    let area = h.ui.windows.map_picture.expect("the picture");
    let mut offered = |x: f32| {
        h.move_to(x, area.y + area.h / 2.0);
        h.frame(&state);
        h.input.pressed[1] = true;
        h.frame(&state);
        h.input.released[1] = true;
        h.frame(&state);
        let rows = &h.ui.windows.map_view.menu_rows;
        let offered = rows.iter().any(|(name, _, _)| *name == SET_WAYPOINT);
        h.ui.windows.map_view.menu = None;
        offered
    };
    let world = (area.w - area.h) / 2.0;
    assert!(!offered(area.x + world - 6.0));
    assert!(offered(area.x + world + 12.0));
    assert!(!offered(area.right() - world + 6.0));
    let west = h.ui.windows.map_view.on_picture(area, (area.x, area.y)).0;
    assert!(west < 0.0 && west > -2.0 * MAP_SIZE);
}

/// While the window is held its pictures are stretched on the device, so no size it passes
/// through is made; let go, it is made once at the size it stands at.
#[test]
fn no_picture_is_made_at_the_sizes_a_drag_passes_through() {
    let state = state();
    let mut h = opened(&state, 1.0, None);
    h.ui.windows.map_view.show(super::map::drawn());
    h.frame(&state);
    let whole = h.ui.art.lookup(OVERVIEW_KEY).flatten().expect("drawn").tex;
    let stretched = |h: &Harness| {
        let mut quads = h.list.quads.iter();
        quads
            .find(|q| q.tex == Some(whole))
            .expect("shown")
            .stretched
    };
    assert!(!stretched(&h));
    let r = window(&h);
    h.move_to(r.right() - 3.0, r.bottom() - 3.0);
    h.press();
    h.frame(&state);
    for step in 1..5_u8 {
        h.move_to(r.right() - 3.0 - f32::from(step), r.bottom() - 3.0);
        h.frame(&state);
        assert!(stretched(&h));
    }
    h.release();
    h.frame(&state);
    h.frame(&state);
    assert!(!stretched(&h));
}

/// A session of the character with its files under `dir`.
fn session(dir: &std::path::Path, state: &GameState, screen: (f32, f32)) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.screen = screen;
    h.ui.options.scale = Some(1.0);
    h.ui.hud.settings_dir = Some(dir.to_owned());
    for _ in 0..4 {
        h.frame(state);
    }
    h.ui.windows.open(WindowId::Map, -1.0);
    h.frame(state);
    h
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pyreal-map-size-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder of the test's own");
    dir
}

#[test]
fn the_size_is_kept_and_one_too_large_for_the_screen_is_brought_in() {
    let dir = scratch("kept");
    let state = state();
    let mut h = session(&dir, &state, (1920.0, 1080.0));
    h.ui.windows
        .sizes
        .give(WindowId::Map, Some((1800.0, 1000.0)));
    h.frame(&state);
    h.ui.windows.keep_places_now();
    let file = dir.join(places::file_name(&state.address, &state.name));
    let text = std::fs::read_to_string(&file).expect("kept");
    assert!(text.contains("size\tmap\t1800\t1000\n"), "{text}");

    let mut h = session(&dir, &state, (1920.0, 1080.0));
    assert_eq!((window(&h).w, window(&h).h), (1800.0, 1000.0));
    // On a smaller screen it is brought in, and it comes back with the larger one.
    h.screen = (1440.0, 1080.0);
    h.frame(&state);
    h.frame(&state);
    let r = window(&h);
    assert_eq!((r.x, r.w, r.h), (0.0, 1440.0, 1000.0));
    assert!(r.y >= 0.0 && r.bottom() <= 1080.0);
    h.screen = (1920.0, 1080.0);
    h.frame(&state);
    assert_eq!((window(&h).w, window(&h).h), (1800.0, 1000.0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hud_layout_s_default_gives_the_map_its_own_size_which_discard_undoes_and_save_keeps() {
    let dir = scratch("default");
    let state = state();
    let mut h = session(&dir, &state, (1920.0, 1080.0));
    let ((own_w, own_h), _) = WindowId::Map.geometry();
    for (button, after) in [("Discard", (700.0, 500.0)), ("Save", (own_w, own_h))] {
        h.ui.windows.sizes.give(WindowId::Map, Some((700.0, 500.0)));
        // Clear of the HUD Layout window.
        let mut map = h.ui.windows.state(WindowId::Map);
        map.pos = Some((0.0, 100.0));
        h.ui.windows.set_state(WindowId::Map, map);
        h.ui.windows.open(WindowId::Layout, -1.0);
        h.frame(&state);
        h.frame(&state);
        let at = h.layout_button("Default");
        drag(&mut h, &state, at, at);
        assert_eq!((window(&h).w, window(&h).h), (own_w, own_h));
        h.ui.windows.keep_places_now();
        let file = dir.join(places::file_name(&state.address, &state.name));
        let text = std::fs::read_to_string(&file).expect("kept");
        assert!(
            text.contains("size\tmap\t700\t500\n"),
            "kept until Save: {text}"
        );
        let at = h.layout_button(button);
        drag(&mut h, &state, at, at);
        h.ui.windows.close(WindowId::Layout);
        h.frame(&state);
        h.frame(&state);
        assert_eq!((window(&h).w, window(&h).h), after, "{button}");
    }
    h.ui.windows.keep_places_now();
    let file = dir.join(places::file_name(&state.address, &state.name));
    let text = std::fs::read_to_string(&file).expect("kept");
    assert!(!text.contains("size\t"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Five spawn regions on the smallest map: the list names them all, over the picture and clear of
/// the controls under it.
#[test]
fn the_list_of_spawn_regions_stands_clear_of_the_controls_on_a_small_map() {
    let state = state();
    let mut h = opened(&state, 1.0, Some(least()));
    h.ui.windows.monsters_allowed = true;
    for i in 0..5 {
        let picks = &mut h.ui.windows.monsters.picks;
        let _ = picks.add(&format!("Drudge {i}"), false);
    }
    h.frame(&state);
    let bar = h.ui.windows.map_view.bar.clone();
    let clears = bar.iter().filter(|(n, _)| *n == "Clear").count();
    assert_eq!(clears, 5, "{bar:?}");
    assert!(bar.iter().any(|(n, _)| *n == "Clear All"));
    assert!(bar.iter().any(|(n, _)| *n == MARKERS));
    clear_of_each_other(&bar, window(&h), "five regions");
}
