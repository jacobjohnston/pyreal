//! The map window: its picture zooms and pans for everyone, and what it says of a place follows.

use std::sync::{Arc, OnceLock};

use pyreal_client_contract::UiRequest;
use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::InputFrame;
use pyreal_horizon::ui::panels::map::{map_pixel, tile_key, PlaceKind, TownStyle, OVERVIEW_KEY};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::HorizonUi;
use pyreal_scene::world_map::{Built, MapGrid, Pixels, WorldMap};

use crate::Harness;

fn player() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        ..GameState::default()
    }
}

fn administrator() -> GameState {
    GameState {
        is_admin: true,
        ..player()
    }
}

/// The map window open over the art behind it, and where its picture is.
fn opened(art: &Arc<Art>, state: &GameState) -> (Harness, Rect) {
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(art), HorizonOptions::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (1920.0, 1080.0),
    };
    h.frame(state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(state);
    let area = h.ui.windows.map_picture.expect("the map's picture");
    (h, area)
}

fn built_in() -> Arc<Art> {
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    Arc::new(Art::new(Arc::new(pieces)))
}

/// A world of one island about Holtburg, drawn once for every test.
fn drawn() -> Built {
    static DRAWN: OnceLock<(Arc<WorldMap>, Pixels)> = OnceLock::new();
    let (map, overview) = DRAWN.get_or_init(|| {
        let mut heights = [0.0; 256];
        for (i, h) in heights.iter_mut().enumerate() {
            *h = f32::from(u8::try_from(i).unwrap_or(0)) * 2.0;
        }
        let names = ["WaterDeepSea", "Grassland", "Snow"].map(str::to_owned);
        let mut grid = MapGrid::new(names.to_vec(), heights);
        for x in 1300..1400 {
            for y in 1400..1500 {
                let height = u8::try_from((x + y) % 50).unwrap_or(0);
                grid.set((x, y), if x < 1350 { 1 } else { 2 }, height, y == 1450);
            }
        }
        let map = grid.prepare();
        let overview = map.overview();
        (Arc::new(map), overview)
    });
    Built {
        map: Arc::clone(map),
        overview: Some(overview.clone()),
    }
}

fn middle(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn wheel(h: &mut Harness, state: &GameState, at: (f32, f32), notches: f32) {
    h.move_to(at.0, at.1);
    h.input.wheel = notches;
    h.frame(state);
}

fn click(h: &mut Harness, state: &GameState, at: (f32, f32)) -> Vec<UiRequest> {
    h.move_to(at.0, at.1);
    h.frame(state);
    h.press();
    let mut out = h.frame(state).requests;
    h.release();
    out.extend(h.frame(state).requests);
    out
}

#[test]
fn a_player_s_wheel_zooms_about_the_pointer_and_the_buttons_step_and_reset() {
    let (state, art) = (player(), Arc::new(Art::empty()));
    let (mut h, area) = opened(&art, &state);
    let at = (area.x + area.w * 0.7, area.y + area.h * 0.3);
    let before = h.ui.windows.map_view.on_picture(area, at);
    wheel(&mut h, &state, at, 4.0);
    let view = &h.ui.windows.map_view;
    assert!(view.zoom > 2.0, "{}", view.zoom);
    let after = view.on_picture(area, at);
    assert!(
        (before.0 - after.0).abs() < 1.0 && (before.1 - after.1).abs() < 1.0,
        "{before:?} {after:?}"
    );
    assert_eq!(
        h.input.wheel, 0.0,
        "the wheel is the map's, not the world's"
    );

    let zoom = h.ui.windows.map_view.zoom;
    let [out, closer, reset] = h.ui.windows.map_view.buttons.expect("the buttons");
    click(&mut h, &state, middle(closer));
    assert!(h.ui.windows.map_view.zoom > zoom);
    click(&mut h, &state, middle(out));
    assert!((h.ui.windows.map_view.zoom - zoom).abs() < 0.01);
    click(&mut h, &state, middle(reset));
    assert_eq!(h.ui.windows.map_view.zoom, 1.0);
}

#[test]
fn a_drag_pans_a_zoomed_map_and_the_whole_picture_stays_put() {
    let (state, art) = (player(), Arc::new(Art::empty()));
    let (mut h, area) = opened(&art, &state);
    let at = middle(area);
    let drag = |h: &mut Harness| {
        h.move_to(at.0, at.1);
        h.frame(&state);
        h.press();
        h.frame(&state);
        h.move_to(at.0 - 40.0, at.1 - 20.0);
        h.frame(&state);
        h.release();
        h.frame(&state);
    };
    let whole = h.ui.windows.map_view.centre;
    drag(&mut h);
    assert_eq!(h.ui.windows.map_view.centre, whole, "nowhere to pan to");

    wheel(&mut h, &state, at, 6.0);
    let was = h.ui.windows.map_view.centre;
    drag(&mut h);
    let view = &h.ui.windows.map_view;
    let k = view.shown().w / area.w;
    assert!((view.centre.0 - (was.0 + 40.0 * k)).abs() < 0.5);
    assert!((view.centre.1 - (was.1 + 20.0 * k)).abs() < 0.5);
}

#[test]
fn a_teleport_from_a_zoomed_map_goes_to_the_place_under_the_pointer() {
    let (state, art) = (administrator(), Arc::new(Art::empty()));
    let (mut h, area) = opened(&art, &state);
    wheel(&mut h, &state, middle(area), 6.0);
    let b = h.ui.windows.admin.map_button.expect("the button");
    click(&mut h, &state, middle(b));
    let holtburg = map_pixel(42.2, 33.8);
    h.ui.windows.map_view.centre = holtburg;
    let at = h.ui.windows.map_view.on_screen(area, holtburg);
    let sent = click(&mut h, &state, at);
    let lines: Vec<_> = sent
        .iter()
        .filter_map(|r| match r {
            UiRequest::ChatLineOnBehalf { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(lines, ["@tele 42.2n,33.8e"]);
}

/// The quads drawn from picture `key` this frame.
fn drawn_from(h: &Harness, art: &Art, key: &str) -> usize {
    let Some(Some(sprite)) = art.lookup(key) else {
        return 0;
    };
    h.list
        .quads
        .iter()
        .filter(|q| q.tex == Some(sprite.tex))
        .count()
}

#[test]
fn the_map_is_the_sea_until_its_picture_is_drawn_and_then_the_whole() {
    let (state, art) = (player(), Arc::new(Art::empty()));
    let (mut h, area) = opened(&art, &state);
    let sea = h
        .list
        .quads
        .iter()
        .find(|q| q.tex.is_none() && q.dst == area)
        .expect("the plain ground");
    assert_eq!(sea.colour, 0xFF70_859F, "the sea's colour");
    assert!(art.lookup(OVERVIEW_KEY).is_none(), "no data, no picture");

    h.ui.windows.map_view.show(drawn());
    h.frame(&state);
    assert_eq!(drawn_from(&h, &art, OVERVIEW_KEY), 1, "the whole");
    let picture = art
        .lookup(OVERVIEW_KEY)
        .flatten()
        .and_then(|s| art.image(s.tex))
        .expect("its pixels");
    assert_eq!((picture.width, picture.height), (2048, 2048));
}

#[test]
fn tiles_are_drawn_for_a_close_view_one_a_frame_and_let_go_when_the_map_closes() {
    let (state, art) = (player(), Arc::new(Art::empty()));
    let (mut h, _) = opened(&art, &state);
    h.ui.windows.map_view.show(drawn());
    h.frame(&state);
    assert!(art.lookup(OVERVIEW_KEY).is_some(), "the whole, at the fit");
    let kept = |art: &Art| {
        (0..6)
            .flat_map(|c| (0..6).map(move |r| tile_key(c, r)))
            .filter(|t| art.lookup(t).is_some())
            .count()
    };
    assert_eq!(kept(&art), 0, "no tile yet");

    let holtburg = map_pixel(42.2, 33.8);
    h.ui.windows.map_view.zoom = 12.0;
    h.ui.windows.map_view.centre = holtburg;
    h.frame(&state);
    assert_eq!(kept(&art), 1, "one a frame");
    for _ in 0..4 {
        h.frame(&state);
    }
    assert_eq!(
        drawn_from(&h, &art, &tile_key(3, 1)),
        1,
        "the tile under Holtburg"
    );

    h.ui.windows.close(WindowId::Map);
    h.frame(&state);
    assert_eq!(kept(&art), 0);
    assert!(h.ui.windows.map_view.is_ready(), "the world kept");
    let whole = art.lookup(OVERVIEW_KEY).flatten().map(|s| s.tex);
    assert!(whole.is_some(), "and the whole");

    // Opened again, it draws from what it kept and builds nothing.
    h.ui.windows.open(WindowId::Map, 1.0);
    for _ in 0..5 {
        h.frame(&state);
    }
    assert!(!h.ui.windows.map_view.is_building(), "nothing built again");
    assert_eq!(art.lookup(OVERVIEW_KEY).flatten().map(|s| s.tex), whole);
    assert_eq!(
        drawn_from(&h, &art, &tile_key(3, 1)),
        1,
        "a tile drawn again"
    );
}

/// Art over data of `store`, for the map to build from.
fn over_data(store: pyreal_dat::RetailDatStore) -> Arc<Art> {
    use pyreal_horizon::art::AcArt as _;
    let art = Arc::new(Art::empty());
    art.set_ac_store(Arc::new(store));
    art
}

fn no_land() -> pyreal_dat::RetailDatStore {
    pyreal_dat::RetailDatStore::empty().expect("an empty store")
}

/// The map's world is built in the background from the log-on with the map closed, once for its
/// data and again only for other data.
#[test]
fn the_map_s_world_is_built_ahead_from_the_log_on_and_once_for_its_data() {
    use pyreal_horizon::art::AcArt as _;
    let art = over_data(no_land());
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), HorizonOptions::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (1920.0, 1080.0),
    };
    let lobby = GameState {
        connected: true,
        ..GameState::default()
    };
    h.frame(&lobby);
    assert!(
        !h.ui.windows.map_view.is_building(),
        "not before the log-on"
    );

    let state = player();
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Map));
    assert!(h.ui.windows.map_view.is_building(), "begun in the world");
    let start = std::time::Instant::now();
    while h.ui.windows.map_view.is_building() {
        assert!(start.elapsed().as_secs() < 10, "the build ends");
        std::thread::sleep(std::time::Duration::from_millis(1));
        h.frame(&state);
    }
    for _ in 0..3 {
        h.frame(&state);
    }
    assert!(
        !h.ui.windows.map_view.is_building(),
        "data with no land is not built again each frame"
    );

    art.set_ac_store(Arc::new(no_land()));
    h.frame(&state);
    assert!(
        h.ui.windows.map_view.is_building(),
        "other data, built again"
    );
}

/// A player's zoomed map shows the major towns and the houses; an administrator's also marks the
/// portals.
#[test]
fn a_player_sees_the_towns_and_houses_and_an_administrator_every_place() {
    let art = built_in();
    let mut state = player();
    let (mut h, _) = opened(&art, &state);
    h.ui.windows.map_view.zoom = 12.0;
    h.ui.windows.map_view.centre = map_pixel(42.2, 33.8);
    h.frame(&state);
    let town = art
        .lookup(TownStyle::Aluvian.key())
        .flatten()
        .expect("the town icon")
        .tex;
    let icons = |h: &Harness| h.list.quads.iter().filter(|q| q.tex == Some(town)).count();
    let marks = |h: &Harness, kind: PlaceKind| {
        h.list
            .quads
            .iter()
            .filter(|q| q.tex.is_none() && q.colour & 0x00FF_FFFF == kind.colour() & 0x00FF_FFFF)
            .count()
    };
    assert_eq!(icons(&h), 1, "Holtburg's");
    assert!(
        marks(&h, PlaceKind::Cottage) > 0,
        "the cottages about Holtburg"
    );
    assert_eq!(marks(&h, PlaceKind::Portal), 0);

    state.is_admin = true;
    h.frame(&state);
    assert_eq!(icons(&h), 1);
    assert!(marks(&h, PlaceKind::Portal) > 0, "its portals");
}

/// A player's map starts with the era map's points of interest, and gains each place they come
/// across, a notable one told in chat once.
#[test]
fn a_player_s_map_starts_with_the_era_map_s_points_and_gains_the_places_they_come_across() {
    let art = built_in();
    let mut state = player();
    state.address = "127.0.0.1:9000".into();
    let (mut h, _) = opened(&art, &state);
    h.frame(&state);
    assert!(
        kind_marks(&h, PlaceKind::Landmark) > 60,
        "the end of retail map's points of interest, from the start"
    );
    h.ui.windows.map_view.zoom = 12.0;
    h.ui.windows.map_view.centre = map_pixel(42.2, 33.8);
    h.frame(&state);
    assert_eq!(
        kind_marks(&h, PlaceKind::Lifestone),
        0,
        "not come across yet"
    );
    assert_eq!(kind_marks(&h, PlaceKind::Portal), 0);

    // At Holtburg's life stone.
    state.here = Some((42.1, 33.6));
    let told = |out: pyreal_horizon::ui::Outcome| -> Vec<String> {
        out.requests
            .into_iter()
            .filter_map(|r| match r {
                UiRequest::DisplayChatText { text, .. } => Some(text),
                _ => None,
            })
            .collect()
    };
    let lines = told(h.frame(&state));
    assert_eq!(
        lines,
        [
            "Added a Life Stone to your map.",
            "Added a Bind Stone to your map."
        ],
        "the vendors near join quietly"
    );
    assert!(told(h.frame(&state)).is_empty(), "told once");
    assert_eq!(
        kind_marks(&h, PlaceKind::Lifestone),
        1,
        "Holtburg's life stone"
    );
    assert!(kind_marks(&h, PlaceKind::Vendor) > 0, "its vendors");
    assert_eq!(
        kind_marks(&h, PlaceKind::Portal),
        0,
        "the portals are further off"
    );

    // An administrator sees every place, and is told of none.
    let mut admin = administrator();
    admin.here = Some((42.62, 33.36));
    let lines = told(h.frame(&admin));
    assert!(lines.is_empty(), "{lines:?}");
    assert!(kind_marks(&h, PlaceKind::Portal) > 0);
}

/// The Character tab's Share Discovered Places box shares a character's places found with the
/// world's other characters; explore mode has no world to share with and shows no box.
#[test]
fn the_character_tab_s_box_shares_the_places_found() {
    use pyreal_horizon::ui::panels::options::tab;
    let dir = std::env::temp_dir().join(format!("pyreal-share-found-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a settings folder");
    let mut state = player();
    state.address = "127.0.0.1:9000".into();
    let mut h = Harness {
        ui: HorizonUi::new(built_in(), HorizonOptions::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (1920.0, 1080.0),
    };
    h.ui.hud.settings_dir = Some(dir.clone());
    h.frame(&state);
    h.ui.windows.open(WindowId::Options, 0.0);
    h.ui.windows.options_page.tab = tab::CHARACTER;
    h.frame(&state);
    let r = h.ui.windows.share_found_box.expect("the box");
    assert!(!h.ui.windows.discovery.share());
    click(&mut h, &state, middle(r));
    assert!(h.ui.windows.discovery.share(), "ticked");
    let kept = dir.join(pyreal_horizon::ui::discovery::file_name(
        "127.0.0.1:9000|Tester",
    ));
    let kept = std::fs::read_to_string(kept).unwrap_or_default();
    assert!(
        kept.starts_with("share=1"),
        "kept with the character: {kept:?}"
    );
    click(&mut h, &state, middle(r));
    assert!(!h.ui.windows.discovery.share(), "and off again");

    let explore = exploring();
    h.frame(&explore);
    h.ui.windows.open(WindowId::Options, 0.0);
    h.ui.windows.options_page.tab = tab::CHARACTER;
    h.frame(&explore);
    assert!(h.ui.windows.share_found_box.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Marks of `kind`'s colour drawn this frame.
fn kind_marks(h: &Harness, kind: PlaceKind) -> usize {
    h.list
        .quads
        .iter()
        .filter(|q| q.tex.is_none() && q.colour & 0x00FF_FFFF == kind.colour() & 0x00FF_FFFF)
        .count()
}

/// A Launch world's map shows no houses about Holtburg, which came later, and an end-of-retail
/// world's does.
#[test]
fn a_launch_world_s_map_has_no_houses_and_an_end_of_retail_world_s_does() {
    let art = built_in();
    let mut state = player();
    state.era_id = pyreal_primitives::EraId::Launch;
    let (mut h, _) = opened(&art, &state);
    h.ui.windows.map_view.zoom = 12.0;
    h.ui.windows.map_view.centre = map_pixel(42.2, 33.8);
    h.frame(&state);
    assert_eq!(kind_marks(&h, PlaceKind::Cottage), 0, "no houses in 1999");
    state.era_id = pyreal_primitives::EraId::Eor;
    h.frame(&state);
    assert!(
        kind_marks(&h, PlaceKind::Cottage) > 0,
        "the end of retail's"
    );
}

/// The world's own places, when its server publishes them, are drawn in place of those built in,
/// and an administrator's Places list turns a kind off.
#[test]
fn a_world_s_own_places_are_drawn_and_the_places_list_turns_a_kind_off() {
    let art = built_in();
    let mut state = administrator();
    // Version 2 of a world's places: a vendor marked at 42.2N 33.8E.
    state.map_places = Some(Arc::from(
        "dereth-places-store\t2\nworld\tW\nmark\tvendor\tJonathan\t0xA9B4002A 132.000 36.000 0.000\t-\n",
    ));
    let (mut h, _) = opened(&art, &state);
    h.ui.windows.map_view.zoom = 12.0;
    h.ui.windows.map_view.centre = map_pixel(42.2, 33.8);
    h.frame(&state);
    assert_eq!(kind_marks(&h, PlaceKind::Vendor), 1, "the world's vendor");
    assert_eq!(kind_marks(&h, PlaceKind::Cottage), 0, "none built in");

    // The Places button, beside Fit, opens the list; a kind turned off there is not drawn.
    let fit = h.ui.windows.map_view.buttons.expect("the buttons")[2];
    let k = fit.h / 26.0;
    let places = (fit.right() + 4.0 * k + 32.0 * k, fit.y + fit.h / 2.0);
    click(&mut h, &state, places);
    assert!(h.ui.windows.map_view.kinds_open, "the list is open");
    assert_eq!(
        kind_marks(&h, PlaceKind::Vendor),
        2,
        "the mark and the list's swatch"
    );
    h.ui.windows.map_view.hidden.push(PlaceKind::Vendor);
    h.ui.windows.map_view.kinds_open = false;
    h.frame(&state);
    assert_eq!(kind_marks(&h, PlaceKind::Vendor), 0, "turned off");
}

/// The arrow's quad this frame, when there is one: the only picture of its picture's size.
fn arrow_quad(h: &Harness) -> Option<pyreal_horizon::draw::Quad> {
    h.list
        .quads
        .iter()
        .rfind(|q| q.tex.is_some() && q.src.w == 64.0)
        .copied()
}

#[test]
fn an_administrator_s_arrow_points_straight_down_at_the_place_and_no_one_else_has_it() {
    let art = Arc::new(Art::empty());
    let mut state = administrator();
    state.coords = Some((42.2, 33.8));
    state.heading = 90.0;
    let (mut h, area) = opened(&art, &state);
    let q = arrow_quad(&h).expect("the arrow");
    assert_eq!(q.turn, 0.0, "it does not turn with the heading");
    let picture = art.image(q.tex.expect("a picture")).expect("its pixels");
    assert!(picture.pixel(32, 60)[3] > 0, "the tip is at the foot");
    assert_eq!(picture.pixel(32, 1)[3], 0, "and nothing is at the head");
    let tip = (q.dst.x + q.dst.w / 2.0, q.dst.y + q.dst.h * 62.0 / 64.0);
    let place = h.ui.windows.map_view.on_screen(area, map_pixel(42.2, 33.8));
    assert!(
        (tip.0 - place.0).abs() < 0.1 && (tip.1 - place.1).abs() < 0.1,
        "{tip:?} {place:?}"
    );

    state.is_admin = false;
    h.frame(&state);
    assert!(arrow_quad(&h).is_none(), "a player keeps the game's mark");
}

/// Explore mode over Holtburg, with no world and no server.
fn exploring() -> GameState {
    let view = pyreal_client_runtime::explore::ExploreView {
        map_at: Some((42.1, 33.6)),
        ..Default::default()
    };
    GameState {
        coords: view.map_at,
        explore: Some(view),
        ..GameState::default()
    }
}

/// The explore corner's buttons, Map then Settings, at the interface's scale of 1.
fn corner_buttons(h: &Harness) -> [(f32, f32); 2] {
    let (sw, sh) = h.screen;
    let y = sh - 14.0 - 7.0 - 17.0;
    let right = sw - 14.0 - 6.0 - 17.0;
    [(right - 36.0, y), (right, y)]
}

fn explore_click(
    h: &mut Harness,
    state: &GameState,
    at: (f32, f32),
) -> Vec<pyreal_client_runtime::explore::Ask> {
    h.move_to(at.0, at.1);
    h.frame(state);
    h.press();
    let mut out = h.frame(state).explore;
    h.release();
    out.extend(h.frame(state).explore);
    out
}

#[test]
fn explore_s_corner_opens_the_map_and_settings_and_a_click_on_the_map_goes_there() {
    use pyreal_client_runtime::explore::Ask;
    let state = exploring();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    let [map, settings] = corner_buttons(&h);
    explore_click(&mut h, &state, settings);
    assert!(h.ui.windows.is_open(WindowId::Options), "Settings opens");
    explore_click(&mut h, &state, settings);
    assert!(!h.ui.windows.is_open(WindowId::Options), "and closes");
    explore_click(&mut h, &state, map);
    assert!(h.ui.windows.is_open(WindowId::Map), "the map opens");
    h.frame(&state);
    let r = h.ui.windows.map_picture.expect("the map's picture");
    // A pan sends nothing.
    h.move_to(r.x + r.w * 0.4, r.y + r.h * 0.4);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.move_to(r.x + r.w * 0.5, r.y + r.h * 0.5);
    h.frame(&state);
    h.release();
    assert!(h.frame(&state).explore.is_empty(), "a drag pans");
    // A still click goes where it was made, at once.
    let at = (r.x + r.w * 0.3, r.y + r.h * 0.6);
    let asks = explore_click(&mut h, &state, at);
    let [Ask::Go(ns, ew)] = asks.as_slice() else {
        panic!("one go: {asks:?}");
    };
    let shown = h.ui.windows.map_view.shown();
    let pixel = map_pixel(*ns, *ew);
    let back = h.ui.windows.map_view.on_screen(r, pixel);
    assert!(
        (back.0 - at.0).abs() < 2.0 && (back.1 - at.1).abs() < 2.0,
        "{back:?} {at:?} in {shown:?}"
    );
    // A player's map in the world goes nowhere.
    let (mut h, middle) = {
        let state = player();
        let mut h = Harness::with_built_in_art();
        h.frame(&state);
        h.ui.windows.open(WindowId::Map, 0.0);
        h.frame(&state);
        let r = h.ui.windows.map_picture.expect("the map's picture");
        (h, (r.x + r.w / 2.0, r.y + r.h / 2.0))
    };
    assert!(explore_click(&mut h, &player(), middle).is_empty());
}

/// Copy Report stands beside the way out at the foot of explore's panel, and asks for what
/// `@report` copies.
#[test]
fn explore_s_copy_report_button_stands_beside_the_way_out_and_asks_for_the_report() {
    use pyreal_client_runtime::explore::Ask;
    let state = exploring();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    // The panel's foot at the interface's scale of 1: its two halves, 328 wide less a gap of 8.
    let y = h.screen.1 - 24.0 - 48.0 + 16.0;
    let copy = explore_click(&mut h, &state, (24.0 + 16.0 + 80.0, y));
    assert_eq!(copy, [Ask::CopyReport]);
    let back = explore_click(&mut h, &state, (24.0 + 16.0 + 168.0 + 80.0, y));
    assert_eq!(back, [Ask::Leave]);
}

/// A double click at `at`, the second press a fifth of a second after the first.
fn double_click(
    h: &mut Harness,
    state: &GameState,
    at: (f32, f32),
) -> Vec<pyreal_client_runtime::explore::Ask> {
    h.move_to(at.0, at.1);
    let mut asks = h.frame(state).explore;
    for t in [1000, 1200] {
        h.input.note_left_press(t);
        h.press();
        asks.extend(h.frame(state).explore);
        h.release();
        asks.extend(h.frame(state).explore);
    }
    asks
}

#[test]
fn a_double_click_on_the_map_sets_the_waypoint_there_and_goes_nowhere() {
    let state = player();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let r = h.ui.windows.map_picture.expect("the map's picture");
    let at = (r.x + r.w * 0.3, r.y + r.h * 0.6);
    assert!(h.ui.windows.waypoints.active.is_none());
    let mut asks = double_click(&mut h, &state, at);
    for _ in 0..40 {
        asks.extend(h.frame(&state).explore);
    }
    assert!(asks.is_empty(), "a double click goes nowhere: {asks:?}");
    let w = h.ui.windows.waypoints.active.clone().expect("a waypoint");
    let back = h.ui.windows.map_view.on_screen(r, map_pixel(w.ns, w.ew));
    assert!(
        (back.0 - at.0).abs() < 2.0 && (back.1 - at.1).abs() < 2.0,
        "{back:?} {at:?}"
    );
    assert_eq!(w.name, None, "no place under the pointer");
}

/// Exploration Mode has no waypoints: the world's is neither on the map nor on the ground there,
/// a double click, a link's arrow and the Journal set none, and the world's is back once the
/// player is.
#[test]
fn exploration_mode_sets_and_shows_no_waypoint_and_the_world_s_comes_back_after() {
    use pyreal_client_runtime::explore::Ask;
    use pyreal_horizon::ui::waypoint::{Waypoint, WaypointStyle, NONE_EXPLORING};
    let dir = std::env::temp_dir().join(format!("pyreal-explore-waypoint-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a settings folder");
    let world = GameState {
        here: Some((40.4, 34.5)),
        address: "127.0.0.1:9000".into(),
        ..player()
    };
    let mut h = Harness::with_built_in_art();
    h.ui.hud.settings_dir = Some(dir.clone());
    h.ui.options.waypoint_style = WaypointStyle::Both;
    h.frame(&world);
    let well = Waypoint {
        ns: 42.3,
        ew: 33.3,
        name: Some("The well".into()),
    };
    h.ui.windows.waypoints.set(well.clone());
    h.frame(&world);
    assert!(h.ui.waypoint_ring.is_some(), "the world's ring");

    let state = exploring();
    h.frame(&state);
    assert_eq!(
        h.ui.windows.waypoints.active, None,
        "the world's is not shown"
    );
    assert!(h.ui.waypoint_ring.is_none(), "nor laid on the ground");
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let names: Vec<&str> = h.ui.windows.map_view.bar.iter().map(|(n, _)| *n).collect();
    assert!(
        !names.iter().any(|n| n.contains("Waypoint")),
        "no waypoint buttons: {names:?}"
    );
    // A double click is two clicks that go, and sets nothing.
    let r = h.ui.windows.map_picture.expect("the map's picture");
    let mut asks = double_click(&mut h, &state, (r.x + r.w * 0.3, r.y + r.h * 0.6));
    for _ in 0..40 {
        asks.extend(h.frame(&state).explore);
    }
    assert!(
        !asks.is_empty() && asks.iter().all(|a| matches!(a, Ask::Go(..))),
        "{asks:?}"
    );
    assert_eq!(
        h.ui.windows.waypoints.active, None,
        "no waypoint from a double click"
    );
    // A link's arrow, clicked, offers no Create Waypoint.
    let coords =
        h.ui.windows
            .map_view
            .bar
            .iter()
            .find(|(n, _)| *n == "Coordinates");
    let link = coords.expect("the camera's coordinates").1;
    click(&mut h, &state, middle(link));
    h.frame(&state);
    let arrow = h.ui.windows.map_view.pin_mark.expect("the link's arrow");
    click(&mut h, &state, middle(arrow));
    h.frame(&state);
    assert!(h.ui.windows.map_view.offer.is_none());
    assert!(h.ui.windows.map_view.offer_button.is_none());
    // Nothing else sets one either: the Journal's Set Waypoint, a chat link or @way.
    h.ui.windows.waypoints.set(well.clone());
    let typed =
        h.ui.windows
            .waypoints
            .command(pyreal_client_model::cmd::waypoint::WaypointCommand::Set {
                ns: 42.3,
                ew: 33.3,
                name: None,
            });
    assert_eq!(typed, NONE_EXPLORING);
    h.frame(&state);
    assert_eq!(h.ui.windows.waypoints.active, None);
    assert!(h.ui.waypoint_ring.is_none());

    h.frame(&world);
    assert_eq!(
        h.ui.windows.waypoints.active,
        Some(well),
        "the world's is followed again"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Under the picture every control, the player's coordinates and the game's date and time stand
/// inside the window and clear of each other, for a player and for an administrator with Places and
/// Teleport, at the window's own size and at a larger interface scale.
#[test]
fn the_controls_under_the_map_never_overlap_for_a_player_or_an_administrator() {
    let art = built_in();
    for scale in [1.0, 1.5] {
        for admin in [false, true] {
            let mut state = if admin { administrator() } else { player() };
            state.coords = Some((42.3, -33.3));
            state.game_time = Some(("Thistledown 30, 10 P.Y.".into(), "Dawnsong-and-Half".into()));
            let mut h = Harness {
                ui: HorizonUi::new(
                    Arc::clone(&art),
                    HorizonOptions {
                        scale: Some(scale),
                        ..Default::default()
                    },
                ),
                list: DrawList::default(),
                input: InputFrame::default(),
                screen: (1920.0, 1080.0),
            };
            h.frame(&state);
            h.ui.windows.open(WindowId::Map, 0.0);
            h.ui.windows
                .waypoints
                .set(pyreal_horizon::ui::waypoint::Waypoint {
                    ns: 42.3,
                    ew: -33.3,
                    name: Some("The well".into()),
                });
            h.frame(&state);
            h.frame(&state);
            let window =
                h.ui.windows
                    .rects(scale)
                    .into_iter()
                    .find(|(id, _)| *id == WindowId::Map)
                    .map(|(_, r)| r)
                    .expect("the map window");
            let bar = h.ui.windows.map_view.bar.clone();
            let names: Vec<&str> = bar.iter().map(|(n, _)| *n).collect();
            let mut want = vec![
                "Zoom Out",
                "Zoom In",
                "Reset",
                "Coordinates",
                "Journal pages",
                "Add Waypoint to Journal",
                "Date",
                "Time",
            ];
            if admin {
                want.extend(["Places", "Teleport"]);
            }
            for w in &want {
                assert!(
                    names.contains(w),
                    "{w} at {scale} (admin {admin}): {names:?}"
                );
            }
            for (i, (a, ra)) in bar.iter().enumerate() {
                assert!(
                    ra.x >= window.x
                        && ra.right() <= window.right()
                        && ra.bottom() <= window.bottom(),
                    "{a} {ra:?} outside {window:?} at {scale} (admin {admin})"
                );
                for (b, rb) in &bar[i + 1..] {
                    assert!(
                        ra.intersect(rb).is_none(),
                        "{a} {ra:?} overlaps {b} {rb:?} at {scale} (admin {admin})"
                    );
                }
            }
        }
    }
}

/// A press on the picture let go where it began, without the pause before a double click.
fn single_click(h: &mut Harness, state: &GameState, at: (f32, f32)) {
    h.move_to(at.0, at.1);
    h.frame(state);
    h.input.note_left_press(10_000);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
}

/// A single click on the map offers Create Waypoint beside the place clicked, for a player and for
/// an administrator, and choosing it sets the waypoint there; an administrator's teleport, once
/// armed, offers nothing.
#[test]
fn a_single_click_on_the_map_offers_create_waypoint_there_for_a_player_or_an_administrator() {
    for state in [player(), administrator()] {
        let mut h = Harness::with_built_in_art();
        h.frame(&state);
        h.ui.windows.open(WindowId::Map, 0.0);
        h.frame(&state);
        let r = h.ui.windows.map_picture.expect("the map's picture");
        let at = (r.x + r.w * 0.3, r.y + r.h * 0.6);
        single_click(&mut h, &state, at);
        let (place, name) = h.ui.windows.map_view.offer.clone().expect("an offer");
        assert_eq!(name, None, "no place under the pointer");
        let back =
            h.ui.windows
                .map_view
                .on_screen(r, map_pixel(place.0, place.1));
        assert!((back.0 - at.0).abs() < 2.0 && (back.1 - at.1).abs() < 2.0);
        assert!(h.ui.windows.waypoints.active.is_none(), "only offered");
        let button = h.ui.windows.map_view.offer_button.expect("Create Waypoint");
        assert!(r.contains(button.x, button.y) && r.contains(button.right(), button.bottom()));
        assert!(
            !button.contains(at.0, at.1),
            "beside the place, clear of a second click"
        );
        click(&mut h, &state, middle(button));
        let w = h.ui.windows.waypoints.active.clone().expect("a waypoint");
        assert_eq!((w.ns, w.ew), place);
        assert!(h.ui.windows.map_view.offer.is_none());
        if state.is_admin {
            let teleport = h.ui.windows.admin.map_button.expect("Teleport");
            click(&mut h, &state, middle(teleport));
            assert!(h.ui.windows.admin.map_armed);
            single_click(&mut h, &state, at);
            assert!(
                h.ui.windows.map_view.offer.is_none(),
                "the teleport's click"
            );
        }
    }
}

/// A drag pans and offers nothing, and a press elsewhere in the window lets an offer go.
#[test]
fn a_drag_offers_nothing_and_a_press_elsewhere_lets_create_waypoint_go() {
    let state = player();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let r = h.ui.windows.map_picture.expect("the map's picture");
    wheel(&mut h, &state, middle(r), 4.0);
    let from = middle(r);
    let was = h.ui.windows.map_view.centre;
    h.move_to(from.0, from.1);
    h.press();
    h.frame(&state);
    h.move_to(from.0 + 40.0, from.1 + 20.0);
    h.frame(&state);
    h.release();
    h.frame(&state);
    assert_ne!(h.ui.windows.map_view.centre, was, "the drag pans");
    assert!(
        h.ui.windows.map_view.offer.is_none(),
        "a drag offers nothing"
    );
    single_click(&mut h, &state, (r.x + r.w * 0.3, r.y + r.h * 0.6));
    assert!(h.ui.windows.map_view.offer.is_some());
    let fit =
        h.ui.windows
            .map_view
            .bar
            .iter()
            .find(|(n, _)| *n == "Journal pages");
    let toggle = fit.expect("the journal's checkbox").1;
    click(&mut h, &state, middle(toggle));
    assert!(h.ui.windows.map_view.offer.is_none());
}

/// The player's own coordinates under the map are a link too, but its arrow offers no Create
/// Waypoint: a waypoint where the player stands would be arrived at at once.
#[test]
fn the_player_s_own_coordinates_open_an_arrow_with_no_create_waypoint() {
    let state = GameState {
        coords: Some((40.4, 34.5)),
        here: Some((40.4, 34.5)),
        ..player()
    };
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let coords =
        h.ui.windows
            .map_view
            .bar
            .iter()
            .find(|(n, _)| *n == "Coordinates");
    let link = coords.expect("the player's coordinates").1;
    click(&mut h, &state, middle(link));
    h.frame(&state);
    assert!(h.ui.windows.map_view.pin.is_some(), "the arrow");
    assert!(h.ui.windows.map_view.offer.is_none());
    assert!(h.ui.windows.map_view.offer_button.is_none());
}

#[test]
fn the_corpse_stands_on_the_map_a_click_on_it_sets_the_waypoint_and_a_right_click_forgets_it() {
    let dead = |deaths| GameState {
        here: Some((40.4, 34.5)),
        deaths: Some(deaths),
        address: "127.0.0.1:9000".into(),
        ..player()
    };
    let mut h = Harness::with_built_in_art();
    h.frame(&dead(0));
    h.frame(&dead(1));
    // Marked once the game says the death cost something.
    h.frame(&GameState {
        new_chat: vec![pyreal_horizon::ui::game::ChatLine {
            chat_type: 0,
            text: "You've lost your Short Sword!".into(),
            window: 0,
        }],
        ..dead(1)
    });
    h.ui.windows.open(WindowId::Map, 0.0);
    let risen = GameState {
        here: Some((40.4, 34.0)),
        ..dead(1)
    };
    h.frame(&risen);
    h.ui.windows.map_view.zoom = 12.0;
    h.ui.windows.map_view.centre = map_pixel(40.4, 34.5);
    h.frame(&risen);
    let mark =
        h.ui.windows
            .map_view
            .corpse_mark
            .expect("the corpse's stone");
    // Its foot stands on the place.
    let area = h.ui.windows.map_picture.expect("the picture");
    let (_, y) = h.ui.windows.map_view.on_screen(area, map_pixel(40.4, 34.5));
    assert!(
        (mark.bottom() - y).abs() < mark.h * 0.1,
        "{mark:?} over {y}"
    );
    let asked = click(&mut h, &risen, middle(mark));
    assert!(asked.is_empty(), "{asked:?}");
    let w = h.ui.windows.waypoints.active.clone().expect("the waypoint");
    assert_eq!(w.label(), "Corpse of Tester");
    assert!(
        h.ui.windows.map_view.offer.is_none(),
        "no Create Waypoint as well"
    );
    // A right click on it forgets it.
    h.frame(&risen);
    let mark = h.ui.windows.map_view.corpse_mark.expect("still marked");
    h.move_to(middle(mark).0, middle(mark).1);
    h.frame(&risen);
    h.input.pressed[1] = true;
    h.frame(&risen);
    h.frame(&risen);
    assert_eq!(h.ui.windows.waypoints.corpse.active, None);
    assert!(h.ui.windows.map_view.corpse_mark.is_none());
}

/// A click on the map offers Create Waypoint alone: walking there is the waypoint's own Walk to
/// Waypoint, under the radar. A press just under the offer asks for no walk and sets nothing.
#[test]
fn a_click_on_the_map_offers_create_waypoint_and_no_walk() {
    let state = player();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let r = h.ui.windows.map_picture.expect("the map's picture");
    single_click(&mut h, &state, (r.x + r.w * 0.3, r.y + r.h * 0.6));
    assert!(h.ui.windows.map_view.offer.is_some(), "an offer");
    let button = h.ui.windows.map_view.offer_button.expect("Create Waypoint");
    let under = (
        button.x + button.w / 2.0,
        button.bottom() + 4.0 + button.h / 2.0,
    );
    h.move_to(under.0, under.1);
    h.frame(&state);
    h.press();
    let mut out = h.frame(&state);
    h.release();
    out.requests.extend(h.frame(&state).requests);
    assert!(
        !out.requests
            .iter()
            .any(|q| matches!(q, UiRequest::TravelGo { .. })),
        "no walk from the map"
    );
    assert!(h.ui.windows.waypoints.active.is_none());
}

/// With Travel held back, the Map has no Travel button and nothing opens the Travel window.
#[test]
fn the_map_has_no_travel_button_while_travel_is_held_back() {
    let state = player();
    let mut h = Harness::with_built_in_art();
    assert_eq!(
        h.ui.windows.travel.enabled,
        pyreal_horizon::ui::travel::TRAVEL_ENABLED
    );
    h.ui.windows.travel.enabled = false;
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Map));
    assert!(!h
        .ui
        .windows
        .map_view
        .bar
        .iter()
        .any(|(n, _)| *n == "Travel"));
    h.ui.windows.open(WindowId::Travel, 0.0);
    h.ui.windows.open_by_name("travel");
    h.frame(&state);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Travel));
}

/// The Travel button opens the Travel window, where picking a place asks for the way there.
#[test]
fn the_travel_window_asks_the_way_to_the_place_picked() {
    use pyreal_client_contract::UiRequest;
    let state = player();
    let mut h = Harness::with_built_in_art();
    h.ui.windows.travel.enabled = true;
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let travel =
        h.ui.windows
            .map_view
            .bar
            .iter()
            .find(|(n, _)| *n == "Travel")
            .map(|(_, r)| *r)
            .expect("the Travel button");
    click(&mut h, &state, middle(travel));
    assert!(h.ui.windows.is_open(WindowId::Travel));
    h.ui.windows.travel.typing = "42.1N 33.6E".into();
    h.frame(&state);
    let window =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Travel)
            .map(|(_, r)| r)
            .expect("the window");
    let mut asked = None;
    let mut y = window.y + 60.0;
    while asked.is_none() && y < window.y + 160.0 {
        h.move_to(window.x + 60.0, y);
        h.frame(&state);
        h.press();
        let mut out = h.frame(&state);
        h.release();
        out.requests.extend(h.frame(&state).requests);
        asked = out.requests.into_iter().find_map(|q| match q {
            UiRequest::TravelPlan { target, .. } => Some(target),
            _ => None,
        });
        y += 4.0;
    }
    let target = asked.expect("the way asked for");
    let (ns, ew) = pyreal_horizon::ui::panels::map::spot(&target);
    assert!((ns - 42.1).abs() < 1e-6 && (ew - 33.6).abs() < 1e-6);
    assert_eq!(
        h.ui.windows.travel.chosen.as_ref().map(|d| d.name.as_str()),
        Some("42.1N 33.6E")
    );
}

/// Whether a flat quad of the spawn regions' faint fill covers `at`.
fn region_fill_at(h: &Harness, at: (f32, f32)) -> bool {
    h.list
        .quads
        .iter()
        .any(|q| q.tex.is_none() && q.colour >> 24 == 0x4C && q.dst.contains(at.0, at.1))
}

/// Press the Spawns tab's button `label` on the page of `name`, with the Journal open on it and
/// the map closed; whether the press opened the map.
fn journal_press(h: &mut Harness, state: &GameState, name: &str, label: &str) -> bool {
    use pyreal_horizon::ui::panels::JournalTab;
    h.ui.windows.close(WindowId::Map);
    h.ui.windows.open(WindowId::Journal, 0.0);
    h.ui.windows.show_journal_tab(JournalTab::Spawns);
    h.ui.windows.choose_monster(name);
    h.frame(state);
    let r =
        h.ui.windows
            .monster_buttons()
            .iter()
            .find(|(l, _)| *l == label)
            .map(|(_, r)| *r)
            .unwrap_or_else(|| panic!("no {label} on {name}'s page"));
    click(h, state, middle(r));
    let opened = h.ui.windows.is_open(WindowId::Map);
    h.ui.windows.close(WindowId::Journal);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(state);
    opened
}

/// The map's buttons named `label` this frame.
fn map_buttons(h: &Harness, label: &str) -> Vec<Rect> {
    h.ui.windows
        .map_view
        .bar
        .iter()
        .filter(|(n, _)| *n == label)
        .map(|(_, r)| *r)
        .collect()
}

#[test]
fn a_monster_seen_goes_on_the_map_from_the_journal_and_its_row_on_the_map_clears_it() {
    use pyreal_horizon::ui::game::{Blip, BlipKind};
    use pyreal_horizon::ui::panels::monsters_tab::{HIDE_REGIONS, SHOW_REGIONS};
    let art = Arc::new(Art::empty());
    let prowler = Blip {
        id: pyreal_primitives::ObjectId(7),
        // 48 metres ahead of a player facing east.
        dx: 0.0,
        dy: 48.0,
        kind: BlipKind::Creature,
        colour: 0,
        shape: 0,
        name: "Drudge Prowler".into(),
    };
    let state = GameState {
        coords: Some((42.2, 33.8)),
        heading: 90.0,
        blips: vec![prowler.clone()],
        targets: vec![prowler],
        wall: 1_000,
        ..player()
    };
    let (mut h, area) = opened(&art, &state);
    let regions = &h.ui.windows.monsters.by_name["drudge prowler"].regions;
    assert_eq!(regions.len(), 1);
    let (ns, ew) = regions[0].centre();
    assert!(
        (ns - 42.2).abs() < 0.01 && (ew - 34.0).abs() < 0.01,
        "{ns} {ew}"
    );
    let view = &mut h.ui.windows.map_view;
    view.centre = map_pixel(42.2, 33.9);
    view.zoom = 8.0;
    h.frame(&state);
    let on =
        h.ui.windows
            .map_view
            .on_screen(area, map_pixel(f64::from(ns), f64::from(ew)));
    assert!(!region_fill_at(&h, on), "none until picked in the Journal");
    assert!(
        map_buttons(&h, "Clear").is_empty(),
        "no list while none is picked"
    );
    assert!(
        journal_press(&mut h, &state, "Drudge Prowler", SHOW_REGIONS),
        "adding opens the map"
    );
    assert!(h.ui.windows.monsters.picks.shown("Drudge Prowler", false));
    let shown = h.ui.windows.map_view.shown();
    let at = map_pixel(f64::from(ns), f64::from(ew));
    assert!(shown.contains(at.0, at.1), "on the region seen most");
    let on = h.ui.windows.map_view.on_screen(area, at);
    assert!(
        region_fill_at(&h, on),
        "the region is drawn where the monster stood"
    );
    let colour = h.ui.windows.monsters.picks.list[0].argb();
    assert!(
        h.list
            .quads
            .iter()
            .any(|q| q.tex.is_none() && q.colour == colour),
        "its row's colour is on the map's list"
    );
    let clear = map_buttons(&h, "Clear");
    assert_eq!(clear.len(), 1);
    assert!(
        map_buttons(&h, "Clear All").is_empty(),
        "Clear All only for two or more"
    );
    let offered = h.ui.windows.map_view.offer.clone();
    click(&mut h, &state, middle(clear[0]));
    assert!(h.ui.windows.monsters.picks.list.is_empty());
    assert_eq!(
        h.ui.windows.map_view.offer, offered,
        "the press stays on the list"
    );
    h.frame(&state);
    assert!(!region_fill_at(&h, on), "cleared from the map");
    // Shown again, the page's button takes it off as well.
    journal_press(&mut h, &state, "Drudge Prowler", SHOW_REGIONS);
    assert!(
        !journal_press(&mut h, &state, "Drudge Prowler", HIDE_REGIONS),
        "taking it off leaves the map closed"
    );
    assert!(h.ui.windows.monsters.picks.list.is_empty());
}

#[test]
fn the_map_shows_five_a_sixth_is_refused_and_clear_all_empties_its_list() {
    use pyreal_horizon::ui::monsters::Monster;
    use pyreal_horizon::ui::panels::monsters_tab::SHOW_REGIONS;
    use pyreal_horizon::ui::spawns;
    let art = Arc::new(Art::empty());
    let state = GameState {
        coords: Some((42.2, 33.8)),
        wall: 1_000,
        ..player()
    };
    let (mut h, _) = opened(&art, &state);
    let names = [
        "Drudge Skulker",
        "Drudge Prowler",
        "Mosswart",
        "Banderling",
        "Mite",
        "Reedshark",
    ];
    for (i, name) in names.iter().enumerate() {
        let mut regions = Vec::new();
        #[allow(clippy::cast_precision_loss)]
        spawns::record(&mut regions, (42.0 + i as f32 * 0.1, 33.8), 900, true, None);
        h.ui.windows.monsters.by_name.insert(
            name.to_lowercase(),
            Monster {
                name: (*name).into(),
                seen: 1,
                regions,
                ..Monster::default()
            },
        );
    }
    for name in &names[..5] {
        assert!(journal_press(&mut h, &state, name, SHOW_REGIONS));
    }
    assert_eq!(h.ui.windows.monsters.picks.list.len(), 5);
    assert!(!h.ui.windows.monster_pick_refused());
    assert!(
        !journal_press(&mut h, &state, names[5], SHOW_REGIONS),
        "a refused pick leaves the map closed"
    );
    let picks = &h.ui.windows.monsters.picks;
    assert_eq!(picks.list.len(), 5, "a sixth is refused");
    assert!(!picks.shown(names[5], false));
    assert!(picks.shown(names[0], false), "none is replaced");
    assert!(
        h.ui.windows.monster_pick_refused(),
        "and the player is told"
    );
    assert_eq!(map_buttons(&h, "Clear").len(), 5);
    let all = map_buttons(&h, "Clear All");
    assert_eq!(all.len(), 1);
    click(&mut h, &state, middle(all[0]));
    assert!(h.ui.windows.monsters.picks.list.is_empty());
    h.frame(&state);
    assert!(
        map_buttons(&h, "Clear").is_empty(),
        "the list goes with them"
    );
    h.ui.windows.close(WindowId::Map);
    h.ui.windows.open(WindowId::Journal, 0.0);
    h.frame(&state);
    assert!(
        !h.ui.windows.monster_pick_refused(),
        "the refusal goes once the map has room"
    );
}
