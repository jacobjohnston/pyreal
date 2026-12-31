//! The map window: its picture zooms and pans for everyone, and what it says of a place follows.

use std::sync::{Arc, OnceLock};

use pyreal_client_contract::UiRequest;
use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::InputFrame;
use pyreal_horizon::ui::panels::map::{
    map_pixel, places_file, read_places, tile_key, PlaceKind, TownStyle, ADD_TO_JOURNAL,
    CREATE_ROUTE, FORGET_CORPSE, HERE, LEAST_ZOOM, MAP_SIZE, MARKERS, NAVIGATE, NAVIGATION,
    OVERVIEW_KEY, RESET_ZOOM, ROUTE_NEEDS_RYNTHSUITE, SET_WAYPOINT, SHARE_LOCATION, TELEPORT_HERE,
    WHOLE, ZOOM_IN, ZOOM_OUT,
};
use pyreal_horizon::ui::panels::map_teleport::{outdoor_line, NO_GROUND, OPEN_SEA};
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
pub(crate) fn drawn() -> Built {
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
fn a_player_s_wheel_zooms_about_the_pointer_and_the_zoom_control_steps_and_slides() {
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

    // The zoom control: its track dragged right zooms all the way in, its minus and plus step
    // out and in, and dragged left it shows the whole map again.
    let zoom = h.ui.windows.map_view.zoom;
    let control = bar_control(&h, "Zoom");
    let y = control.y + control.h / 2.0;
    let drag = |h: &mut Harness, x: f32| {
        h.move_to(control.x + control.w * 0.5, y);
        h.frame(&state);
        h.press();
        h.frame(&state);
        h.move_to(x, y);
        h.frame(&state);
        h.release();
        h.frame(&state);
    };
    drag(&mut h, control.right() + 40.0);
    let most = h.ui.windows.map_view.zoom;
    assert!(most > zoom, "{most} {zoom}");
    let (minus, plus) = (
        (control.x + control.h / 2.0, y),
        (control.right() - control.h / 2.0, y),
    );
    click(&mut h, &state, minus);
    let stepped = h.ui.windows.map_view.zoom;
    assert!((most / stepped - 1.5).abs() < 0.01, "{most} {stepped}");
    click(&mut h, &state, plus);
    assert!((h.ui.windows.map_view.zoom - most).abs() < 0.01);
    click(&mut h, &state, plus);
    assert!(
        (h.ui.windows.map_view.zoom - most).abs() < 0.01,
        "no further in"
    );
    drag(&mut h, control.x - 40.0);
    let shown = h.ui.windows.map_view.shown();
    let across = shown.w.min(shown.h);
    assert!(
        (across - WHOLE).abs() < 1.0,
        "all the way out, the sea round the whole map: {across}"
    );
    // Each zoom button names what it does.
    for (name, at) in [(ZOOM_OUT, minus), (ZOOM_IN, plus)] {
        h.move_to(at.0, at.1);
        h.frame(&state);
        let (title, _) = h.ui.windows.tip().cloned().expect("its tooltip");
        assert_eq!(title, name);
    }
    // The magnifier's button shows the whole map at once, and names what it does.
    wheel(&mut h, &state, middle(area), 6.0);
    assert!(h.ui.windows.map_view.zoom > 2.0);
    let lens = bar_control(&h, RESET_ZOOM);
    h.move_to(middle(lens).0, middle(lens).1);
    h.frame(&state);
    let (title, lines) = h.ui.windows.tip().cloned().expect("its tooltip");
    assert_eq!(title, RESET_ZOOM);
    assert!(lines[0].contains("whole map"), "{lines:?}");
    click(&mut h, &state, middle(lens));
    let first = (1.0, (MAP_SIZE / 2.0, MAP_SIZE / 2.0));
    let view = |h: &Harness| (h.ui.windows.map_view.zoom, h.ui.windows.map_view.centre);
    assert_eq!(view(&h), first, "the whole map");
    // A right click anywhere on the zoom control does the same, from closer and from further out.
    for (notches, x) in [(6.0, 0.5), (-6.0, 0.5), (6.0, 0.03), (6.0, 0.97)] {
        wheel(&mut h, &state, (area.x + 40.0, area.y + 90.0), notches);
        assert_ne!(view(&h), first);
        h.move_to(control.x + control.w * x, y);
        h.frame(&state);
        h.input.pressed[1] = true;
        h.frame(&state);
        h.input.released[1] = true;
        h.frame(&state);
        assert_eq!(view(&h), first, "{notches} at {x}");
        assert!(h.ui.windows.map_view.menu.is_none());
    }
    h.move_to(control.x + control.w * 0.5, y);
    h.frame(&state);
    let (_, lines) = h.ui.windows.tip().cloned().expect("its tooltip");
    assert_eq!(lines, ["Right-click to reset the zoom."]);
}

/// The control named `name` over the map this frame.
fn bar_control(h: &Harness, name: &str) -> Rect {
    h.ui.windows
        .map_view
        .bar
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, r)| *r)
        .unwrap_or_else(|| panic!("no {name}"))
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
    h.ui.windows.map_view.zoom = LEAST_ZOOM;
    h.frame(&state);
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

/// The chat lines among `sent`.
fn lines_said(sent: &[UiRequest]) -> Vec<&str> {
    sent.iter()
        .filter_map(|r| match r {
            UiRequest::ChatLineOnBehalf { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// The map zoomed onto Holtburg with its Teleport button pressed, and where Holtburg is on it.
fn armed_over_holtburg(art: &Arc<Art>, state: &GameState) -> (Harness, (f32, f32)) {
    let (mut h, area) = opened(art, state);
    wheel(&mut h, state, middle(area), 6.0);
    let b = h.ui.windows.admin.map_button.expect("the button");
    click(&mut h, state, middle(b));
    let holtburg = map_pixel(42.2, 33.8);
    h.ui.windows.map_view.centre = holtburg;
    let at = h.ui.windows.map_view.on_screen(area, holtburg);
    (h, at)
}

#[test]
fn a_teleport_press_without_the_ground_s_data_sends_nothing_and_says_why() {
    let (state, art) = (administrator(), Arc::new(Art::empty()));
    let (mut h, at) = armed_over_holtburg(&art, &state);
    assert!(lines_said(&click(&mut h, &state, at)).is_empty());
    assert!(h.ui.windows.admin.map_armed, "still armed");
    h.frame(&state);
    let tip =
        h.ui.windows
            .tip()
            .expect("the place is named by the pointer");
    assert_eq!(tip.1.last().map(String::as_str), Some(NO_GROUND), "{tip:?}");
}

/// On the data, a press of the armed Teleport button on the map sends the server's `@teleloc`
/// for the ground there, as Teleport Here does, once.
#[test]
#[ignore = "reads the End of Retail data: PYREAL_TEST_DAT_DIR"]
fn a_teleport_from_a_zoomed_map_goes_to_the_ground_under_the_pointer() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let art = built_in();
    {
        use pyreal_horizon::art::AcArt as _;
        art.set_ac_store(Arc::clone(&store));
    }
    let state = administrator();
    let (mut h, at) = armed_over_holtburg(&art, &state);
    let sent = click(&mut h, &state, at);
    let lines = lines_said(&sent);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("@teleloc 0xA9B"),
        "by Holtburg: {lines:?}"
    );
    assert!(lines[0].ends_with(']'), "{lines:?}");
    assert!(!h.ui.windows.admin.map_armed, "one press, one teleport");
    assert!(lines_said(&click(&mut h, &state, at)).is_empty());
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
        .rfind(|q| q.tex.is_none() && q.dst == area)
        .expect("the plain ground");
    assert_eq!(sea.colour, 0xFF42_6185, "the sea's colour");
    assert!(art.lookup(OVERVIEW_KEY).is_none(), "no data, no picture");

    h.ui.windows.map_view.show(drawn());
    h.frame(&state);
    assert_eq!(drawn_from(&h, &art, OVERVIEW_KEY), 1, "the whole");
    let picture = art
        .lookup(OVERVIEW_KEY)
        .flatten()
        .and_then(|s| art.image(s.tex))
        .expect("its pixels");
    assert_eq!((picture.width, picture.height), (2178, 2178));
}

#[test]
fn tiles_are_drawn_for_a_close_view_one_a_frame_and_let_go_when_the_map_closes() {
    let (state, art) = (player(), Arc::new(Art::empty()));
    let (mut h, _) = opened(&art, &state);
    h.ui.windows.map_view.show(drawn());
    h.frame(&state);
    assert!(art.lookup(OVERVIEW_KEY).is_some(), "the whole, at the fit");
    let kept = |art: &Art| {
        let all = |times: u32| {
            let side = 12 * i32::try_from(times).expect("1 or 3");
            (0..side).flat_map(move |c| (0..side).map(move |r| tile_key((times, c, r))))
        };
        all(1)
            .chain(all(3))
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
        drawn_from(&h, &art, &tile_key((1, 7, 3))),
        1,
        "the tile under Holtburg"
    );

    // Closer still the tiles are of the picture made three times as large.
    h.ui.windows.map_view.zoom = 30.0;
    for _ in 0..5 {
        h.frame(&state);
    }
    assert_eq!(
        drawn_from(&h, &art, &tile_key((3, 23, 10))),
        1,
        "the finer tile under Holtburg"
    );
    h.ui.windows.map_view.zoom = 12.0;
    h.frame(&state);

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
        drawn_from(&h, &art, &tile_key((1, 7, 3))),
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

/// The world's own places, when its server publishes them, are drawn in place of those built in.
#[test]
fn a_world_s_own_places_are_drawn_in_place_of_those_built_in() {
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
}

/// The player's arrow this frame, when there is one.
fn arrow_quad(h: &Harness) -> Option<pyreal_horizon::draw::Quad> {
    let mark = h.ui.windows.map_view.you_mark?;
    h.list.quads.iter().rfind(|q| q.dst == mark).copied()
}

/// A player, an administrator and Exploration Mode all have the radar's arrow tinted green,
/// pointing straight down with its tip on the place whichever way they face.
#[test]
fn everyone_s_arrow_is_the_radar_s_in_green_pointing_straight_down_at_the_place() {
    let art = built_in();
    let mut state = player();
    state.coords = Some((42.2, 33.8));
    state.heading = 90.0;
    let (mut h, area) = opened(&art, &state);
    for state in [state.clone(), administrator_at(&state), exploring()] {
        h.ui.windows.open(WindowId::Map, 0.0);
        h.frame(&state);
        h.frame(&state);
        let q = arrow_quad(&h).expect("the arrow");
        assert!(
            (q.turn - std::f32::consts::PI).abs() < 1e-6,
            "turned half round, not with the heading: {}",
            q.turn
        );
        let (ns, ew) = state.coords.expect("a place");
        let place =
            h.ui.windows
                .map_view
                .on_screen(area, map_pixel(f64::from(ns), f64::from(ew)));
        let picture = art.image(q.tex.expect("a picture")).expect("its pixels");
        let (w, ht) = (picture.width, picture.height);
        // Turned half round, its tip is at the picture's top: first its white edge, then green.
        let at = |y: u32| picture.pixel(w / 2, y);
        let white = |[b, g, r, a]: [u8; 4]| a > 64 && b > 200 && g > 200 && r > 200;
        let edge = (0..ht)
            .find(|&y| white(at(y)))
            .expect("a white edge over the tip");
        let green = |[b, g, r, a]: [u8; 4]| a > 128 && g > r.saturating_add(40) && g > b;
        let tip = (0..ht).find(|&y| green(at(y))).expect("the green arrow");
        assert!(tip > edge, "the edge is outside the arrow");
        // The green tip stands on the place.
        #[allow(clippy::cast_precision_loss)]
        let k = q.dst.h / ht as f32;
        #[allow(clippy::cast_precision_loss)]
        let on = (q.dst.x + q.dst.w / 2.0, q.dst.bottom() - tip as f32 * k);
        assert!(
            (on.0 - place.0).abs() < 0.1 && (on.1 - place.1).abs() < 2.5 * k,
            "{on:?} {place:?}"
        );
        assert!(q.dst.h > q.dst.w, "the radar's arrow, taller than wide");
    }
}

fn administrator_at(state: &GameState) -> GameState {
    GameState {
        is_admin: true,
        ..state.clone()
    }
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
    h.ui.windows.map_view.pin = Some(((42.1, 33.6), None));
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

/// Under the picture the controls, and nothing else, stand inside the window and clear of each
/// other: the map has no date, time or coordinates of its own. This holds for a player and for an administrator with Places and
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
            let mut want = vec![RESET_ZOOM, HERE, "Zoom", MARKERS];
            if admin {
                want.push("Teleport");
            }
            assert_eq!(names, want, "at {scale} (admin {admin})");
            let picture = h.ui.windows.map_picture.expect("the map's picture");
            assert!(
                bar.iter().all(|(_, r)| r.y >= picture.bottom()),
                "nothing over the picture: {bar:?}"
            );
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

/// A right click at `at`; the menu's rows after it.
fn right_click(h: &mut Harness, state: &GameState, at: (f32, f32)) -> Vec<&'static str> {
    h.move_to(at.0, at.1);
    h.frame(state);
    h.input.pressed[1] = true;
    h.frame(state);
    h.frame(state);
    menu_names(h)
}

fn menu_names(h: &Harness) -> Vec<&'static str> {
    h.ui.windows
        .map_view
        .menu_rows
        .iter()
        .map(|(n, ..)| *n)
        .collect()
}

/// The menu's row `label`: where it is and why it is greyed.
fn menu_row(h: &Harness, label: &str) -> (Rect, Option<&'static str>) {
    h.ui.windows
        .map_view
        .menu_rows
        .iter()
        .find(|(n, ..)| *n == label)
        .map(|(_, r, why)| (*r, *why))
        .unwrap_or_else(|| panic!("no {label} in {:?}", menu_names(h)))
}

/// The menu's `label` chosen; what the frames asked for.
fn choose(h: &mut Harness, state: &GameState, label: &str) -> pyreal_horizon::ui::Outcome {
    let (r, _) = menu_row(h, label);
    h.move_to(middle(r).0, middle(r).1);
    h.frame(state);
    h.press();
    let mut out = h.frame(state);
    h.release();
    let after = h.frame(state);
    out.requests.extend(after.requests);
    out
}

/// A single click on the map offers nothing. A right click on the ground opens the map's menu,
/// Set Waypoint and Create Route, for a player and for an administrator (with Teleport Here), and
/// Set Waypoint sets the waypoint there; an administrator's teleport, once armed, opens no menu.
#[test]
fn a_right_click_on_the_ground_offers_set_waypoint_and_create_route_and_sets_the_waypoint() {
    for state in [player(), administrator()] {
        let mut h = Harness::with_built_in_art();
        h.frame(&state);
        h.ui.windows.open(WindowId::Map, 0.0);
        h.frame(&state);
        let r = h.ui.windows.map_picture.expect("the map's picture");
        let at = (r.x + r.w * 0.3, r.y + r.h * 0.6);
        single_click(&mut h, &state, at);
        assert!(
            h.ui.windows.map_view.offer.is_none(),
            "a click offers nothing"
        );
        assert!(h.ui.windows.map_view.menu.is_none());
        let rows = right_click(&mut h, &state, at);
        if state.is_admin {
            assert_eq!(rows, [SET_WAYPOINT, CREATE_ROUTE, TELEPORT_HERE]);
        } else {
            assert_eq!(rows, [SET_WAYPOINT, CREATE_ROUTE]);
        }
        let menu = h.ui.windows.map_view.menu.clone().expect("the menu");
        assert_eq!((menu.name, menu.item), (None, None), "the ground");
        let back =
            h.ui.windows
                .map_view
                .on_screen(r, map_pixel(menu.place.0, menu.place.1));
        assert!((back.0 - at.0).abs() < 2.0 && (back.1 - at.1).abs() < 2.0);
        let (row, _) = menu_row(&h, SET_WAYPOINT);
        assert!(
            row.y > at.1 && (row.x - at.0).abs() < 4.0,
            "under the pointer"
        );
        assert!(h.ui.windows.waypoints.active.is_none(), "only offered");
        choose(&mut h, &state, SET_WAYPOINT);
        let w = h.ui.windows.waypoints.active.clone().expect("a waypoint");
        assert_eq!((w.ns, w.ew), menu.place);
        assert!(h.ui.windows.map_view.menu.is_none(), "a choice closes it");
        if state.is_admin {
            let teleport = h.ui.windows.admin.map_button.expect("Teleport");
            click(&mut h, &state, middle(teleport));
            assert!(h.ui.windows.admin.map_armed);
            assert!(
                right_click(&mut h, &state, at).is_empty(),
                "the teleport's press"
            );
        }
    }
}

/// A drag pans and offers nothing, and a press elsewhere in the window or Escape closes the menu
/// without acting on what is under the press.
#[test]
fn a_drag_offers_nothing_and_a_press_elsewhere_closes_the_menu() {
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
        h.ui.windows.map_view.offer.is_none() && h.ui.windows.map_view.menu.is_none(),
        "a drag offers nothing"
    );
    let at = (r.x + r.w * 0.3, r.y + r.h * 0.6);
    assert!(!right_click(&mut h, &state, at).is_empty());
    // A press on the zoom control's plus closes the menu and does nothing else.
    let zoom = h.ui.windows.map_view.zoom;
    let control = bar_control(&h, "Zoom");
    click(
        &mut h,
        &state,
        (
            control.right() - control.h / 2.0,
            control.y + control.h / 2.0,
        ),
    );
    assert!(h.ui.windows.map_view.menu.is_none());
    assert_eq!(
        h.ui.windows.map_view.zoom, zoom,
        "the press closed the menu alone"
    );
    assert!(!right_click(&mut h, &state, at).is_empty());
    h.input.keys.push(pyreal_horizon::ui::input::vk::ESCAPE);
    h.frame(&state);
    assert!(h.ui.windows.map_view.menu.is_none(), "Escape closes it");
    assert!(
        h.ui.windows.is_open(WindowId::Map),
        "and leaves the map open"
    );
}

/// The player's own coordinates under the map are a link too, but its arrow offers no Create
/// Waypoint: a waypoint where the player stands would be arrived at at once.
#[test]
fn a_link_to_where_the_player_stands_opens_an_arrow_with_no_create_waypoint() {
    let state = GameState {
        coords: Some((40.4, 34.5)),
        here: Some((40.4, 34.5)),
        ..player()
    };
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    h.ui.windows.map_view.pin = Some(((40.4, 34.5), None));
    h.frame(&state);
    assert!(h.ui.windows.map_view.pin_mark.is_some(), "the arrow");
    assert!(h.ui.windows.map_view.offer.is_none());
    assert!(h.ui.windows.map_view.offer_button.is_none());
}

#[test]
fn the_corpse_stands_on_the_map_a_click_on_it_sets_the_waypoint_and_its_menu_forgets_it() {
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
            .corpse_marks
            .last()
            .expect("the corpse's stone")
            .1;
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
    // Its menu forgets it.
    h.frame(&risen);
    let mark =
        h.ui.windows
            .map_view
            .corpse_marks
            .last()
            .expect("still marked")
            .1;
    let rows = right_click(&mut h, &risen, middle(mark));
    assert!(rows.contains(&FORGET_CORPSE), "{rows:?}");
    let menu = h.ui.windows.map_view.menu.clone().expect("the menu");
    assert_eq!(menu.name.as_deref(), Some("Corpse of Tester"));
    choose(&mut h, &risen, FORGET_CORPSE);
    assert_eq!(h.ui.windows.waypoints.corpse.newest(), None);
    assert!(h.ui.windows.map_view.corpse_marks.is_empty());
}

/// The map's menu has no walk, and its choices ask for none.
#[test]
fn the_map_s_menu_offers_no_walk() {
    let state = player();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let r = h.ui.windows.map_picture.expect("the map's picture");
    let at = (r.x + r.w * 0.3, r.y + r.h * 0.6);
    let rows = right_click(&mut h, &state, at);
    assert!(!rows.iter().any(|n| n.contains("Walk")), "{rows:?}");
    let out = choose(&mut h, &state, SET_WAYPOINT);
    assert!(
        !out.requests
            .iter()
            .any(|q| matches!(q, UiRequest::TravelGo { .. })),
        "no walk from the map"
    );
}

/// With RynthSuite off, the Map's menu has no Navigate.
#[test]
fn the_map_has_no_navigate_while_rynthsuite_is_off() {
    let state = player();
    let mut h = Harness::with_built_in_art();
    h.ui.options.rynthsuite = false;
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.ui.windows
        .waypoints
        .set(pyreal_horizon::ui::waypoint::Waypoint {
            ns: 42.1,
            ew: 33.6,
            name: None,
        });
    h.frame(&state);
    let mark = waypoint_mark(&mut h, &state);
    let rows = right_click(&mut h, &state, middle(mark));
    assert_eq!(rows, [SHARE_LOCATION, ADD_TO_JOURNAL, CREATE_ROUTE]);
}

/// On the way to a place, its menu's first row is Navigation, which says what it does and opens
/// the Navigation window on the journey, asking nothing even with the route there changed.
#[test]
fn the_map_shows_the_journey_to_the_place_it_leads_to() {
    use pyreal_horizon::ui::travel::NAVIGATION_SAYS;
    let state = player();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    let well = pyreal_horizon::ui::waypoint::Waypoint {
        ns: 42.1,
        ew: 33.6,
        name: Some("The well".into()),
    };
    h.ui.windows.navigate.journey = Some((&well).into());
    h.ui.windows.waypoints.set(well);
    let view = &mut h.ui.windows.automation.view;
    view.features
        .entry(pyreal_plugin_api::BotFeature::CombatRoute)
        .or_default()
        .on = true;
    view.combat.hunt.to_waypoint = true;
    h.ui.windows.navigation.view.dirty = true;
    h.frame(&state);
    let mark = waypoint_mark(&mut h, &state);
    let rows = right_click(&mut h, &state, middle(mark));
    assert_eq!(
        rows,
        [NAVIGATION, SHARE_LOCATION, ADD_TO_JOURNAL, CREATE_ROUTE]
    );
    let row = h.ui.windows.map_view.menu_rows[0].1;
    h.move_to(middle(row).0, middle(row).1);
    h.frame(&state);
    let says = (NAVIGATION.to_owned(), vec![NAVIGATION_SAYS.to_owned()]);
    assert_eq!(h.ui.windows.tip(), Some(&says));
    nav_asks(&mut h);
    let out = choose(&mut h, &state, NAVIGATION);
    assert!(!out
        .requests
        .iter()
        .any(|q| matches!(q, UiRequest::TravelPlan { .. })));
    assert!(h.ui.windows.map_view.route_ask.is_none(), "nothing dropped");
    assert!(nav_asks(&mut h).is_empty());
    assert!(h.ui.windows.is_open(WindowId::Navigation));
}

/// The waypoint's marker, the map zoomed in on it.
fn waypoint_mark(h: &mut Harness, state: &GameState) -> Rect {
    let w = h.ui.windows.waypoints.active.clone().expect("a waypoint");
    h.ui.windows.map_view.zoom = 8.0;
    h.ui.windows.map_view.centre = map_pixel(w.ns, w.ew);
    h.frame(state);
    h.frame(state);
    h.ui.windows.map_view.waypoint_mark.expect("its marker")
}

/// The Navigation window's route asks, taken.
fn nav_asks(h: &mut Harness) -> Vec<pyreal_horizon::ui::panels::navigation::NavRequest> {
    use pyreal_horizon::ui::panels::automation::CombatRequest;
    h.ui.windows
        .automation
        .take_combat_requests()
        .into_iter()
        .filter_map(|q| match q {
            CombatRequest::Nav(n) => Some(n),
            _ => None,
        })
        .collect()
}

/// Navigate on an item's menu asks the way there, and once the planner answers the Navigation
/// window opens on To Waypoint, the plan with the place last. With the route open there changed,
/// it asks first, as Create Route does.
#[test]
fn navigate_asks_the_way_to_the_place_picked_and_opens_it_as_a_route() {
    use pyreal_client_runtime::travel::TravelLeg;
    use pyreal_horizon::ui::panels::navigation::{NavPlanned, NavRequest};
    let mut state = player();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.ui.windows
        .waypoints
        .set(pyreal_horizon::ui::waypoint::Waypoint {
            ns: 42.1,
            ew: 33.6,
            name: Some("The well".into()),
        });
    h.frame(&state);
    let mark = waypoint_mark(&mut h, &state);
    let rows = right_click(&mut h, &state, middle(mark));
    assert_eq!(
        rows,
        [NAVIGATE, SHARE_LOCATION, ADD_TO_JOURNAL, CREATE_ROUTE]
    );
    nav_asks(&mut h);
    let out = choose(&mut h, &state, NAVIGATE);
    let target = out
        .requests
        .into_iter()
        .find_map(|q| match q {
            UiRequest::TravelPlan { target, .. } => Some(target),
            _ => None,
        })
        .expect("the way asked for");
    let (ns, ew) = pyreal_horizon::ui::panels::map::spot(&target);
    assert!((ns - 42.1).abs() < 1e-6 && (ew - 33.6).abs() < 1e-6);
    assert!(
        !h.ui.windows.is_open(WindowId::Navigation),
        "not until it answers"
    );
    assert!(h.ui.windows.navigate.pending.is_some());

    state.travel.answers += 1;
    state.travel.plan = Some(Ok(vec![TravelLeg::Walk {
        to: target,
        path: Vec::new(),
    }]));
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Navigation));
    let asks = nav_asks(&mut h);
    let [NavRequest::NewRoute {
        steps,
        said,
        to_waypoint: true,
    }] = asks.as_slice()
    else {
        panic!("{asks:?}");
    };
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].0, NavPlanned::Point);
    assert_eq!(
        said,
        "To The well: 1 step from where you stand. Start walks it."
    );

    // A route with unsaved changes is asked about first; Drop Them asks the way.
    h.ui.windows.navigation.view.dirty = true;
    h.ui.windows.close(WindowId::Navigation);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let mark = waypoint_mark(&mut h, &state);
    right_click(&mut h, &state, middle(mark));
    let out = choose(&mut h, &state, NAVIGATE);
    assert!(!out
        .requests
        .iter()
        .any(|q| matches!(q, UiRequest::TravelPlan { .. })));
    let yes =
        h.ui.windows
            .map_view
            .route_ask_buttons
            .first()
            .map(|(_, r)| *r)
            .expect("Drop Them");
    let asked = click(&mut h, &state, middle(yes));
    assert!(asked
        .iter()
        .any(|q| matches!(q, UiRequest::TravelPlan { .. })));

    // No way there opens the window with why, and the route open there is kept.
    state.travel.answers += 1;
    state.travel.plan = Some(Err("No known route to this destination.".into()));
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Navigation));
    assert!(nav_asks(&mut h).is_empty());
    assert_eq!(
        h.ui.windows.navigation.note.as_deref(),
        Some("No route to The well. No known route to this destination.")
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

/// Holtburg's icon on a map zoomed in about it.
fn holtburg(h: &mut Harness, state: &GameState) -> Rect {
    h.ui.windows.map_view.zoom = 12.0;
    h.ui.windows.map_view.centre = map_pixel(42.2, 33.8);
    h.frame(state);
    let art = Arc::clone(&h.ui.art);
    let town = art
        .lookup(TownStyle::Aluvian.key())
        .flatten()
        .expect("the town icon")
        .tex;
    h.list
        .quads
        .iter()
        .find(|q| q.tex == Some(town))
        .expect("Holtburg's icon")
        .dst
}

/// A right click on a place opens its menu, Travel, Share Location and Add to Journal,
/// then the map's own. Share puts the place on the chat line and Add to Journal writes it
/// on a new page, each named for the place.
#[test]
fn a_place_s_menu_shares_it_and_adds_it_to_the_journal_by_its_name() {
    use pyreal_client_contract::journal::JournalAction;
    let state = player();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let icon = holtburg(&mut h, &state);
    let rows = right_click(&mut h, &state, middle(icon));
    assert_eq!(
        rows,
        [
            NAVIGATE,
            SHARE_LOCATION,
            ADD_TO_JOURNAL,
            SET_WAYPOINT,
            CREATE_ROUTE
        ]
    );
    assert!(
        h.ui.windows.tip().is_none(),
        "the place under the pointer is not named over its menu"
    );
    let menu = h.ui.windows.map_view.menu.clone().expect("the menu");
    assert_eq!(menu.name.as_deref(), Some("Holtburg"));
    assert_eq!(
        menu.item,
        Some(pyreal_horizon::ui::panels::map::MapItem::Place)
    );
    let out = choose(&mut h, &state, SHARE_LOCATION);
    let shared = out
        .requests
        .iter()
        .find_map(|q| match q {
            UiRequest::ChatEntry { text, .. } => Some(text.clone()),
            _ => None,
        })
        .expect("the chat line");
    assert!(shared.starts_with("Holtburg at "), "{shared}");
    assert!(h.ui.windows.map_view.menu.is_none());
    right_click(&mut h, &state, middle(icon));
    let out = choose(&mut h, &state, ADD_TO_JOURNAL);
    let page = out.requests.iter().find_map(|q| match q {
        UiRequest::Journal(JournalAction::NewPageAt { title, ns, ew }) => {
            Some((title.clone(), *ns, *ew))
        }
        _ => None,
    });
    let (title, ns, ew) = page.expect("a new page");
    assert_eq!(title, "Holtburg");
    assert_eq!((ns, ew), menu.place);
    assert!(h.ui.windows.is_open(WindowId::Journal));
}

/// A journal page's menu acts on its place and has no Add to Journal, which it already
/// is. Its tooltip names the menu.
#[test]
fn a_journal_page_s_menu_has_no_add_to_journal() {
    use pyreal_client_contract::journal::{JournalPage, JournalView};
    let page = JournalPage {
        title: "Drudge camp".into(),
        page_number: 1,
        ns: 42.0,
        ew: 33.0,
        location_set: true,
        ..JournalPage::default()
    };
    let state = GameState {
        journal: JournalView {
            pages: vec![page],
            loaded: true,
            ..JournalView::default()
        },
        ..player()
    };
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.ui.windows.map_view.zoom = 8.0;
    h.ui.windows.map_view.centre = map_pixel(42.0, 33.0);
    h.frame(&state);
    let area = h.ui.windows.map_picture.expect("the picture");
    let at = h.ui.windows.map_view.on_screen(area, map_pixel(42.0, 33.0));
    h.move_to(at.0, at.1);
    h.frame(&state);
    let (_, lines) = h.ui.windows.tip().cloned().expect("the page's tooltip");
    assert!(lines.iter().any(|l| l.contains("Right-click")), "{lines:?}");
    let rows = right_click(&mut h, &state, at);
    assert_eq!(rows, [NAVIGATE, SHARE_LOCATION, SET_WAYPOINT, CREATE_ROUTE]);
    let menu = h.ui.windows.map_view.menu.clone().expect("the menu");
    assert_eq!(menu.name.as_deref(), Some("Drudge camp"));
    assert_eq!(menu.place, (42.0, 33.0));
}

/// Create Route opens RynthSuite's Navigation window on a new route whose first step is the
/// place clicked. With RynthSuite off it is greyed, says why and does nothing.
#[test]
fn create_route_opens_navigation_on_a_new_route_starting_there_or_says_why_it_cannot() {
    use pyreal_horizon::ui::panels::automation::CombatRequest;
    use pyreal_horizon::ui::panels::navigation::{NavAt, NavRequest};
    let state = player();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let r = h.ui.windows.map_picture.expect("the map's picture");
    let at = (r.x + r.w * 0.3, r.y + r.h * 0.6);
    right_click(&mut h, &state, at);
    let place = h.ui.windows.map_view.menu.clone().expect("the menu").place;
    assert_eq!(menu_row(&h, CREATE_ROUTE).1, None, "RynthSuite is on");
    h.ui.windows.automation.take_combat_requests();
    choose(&mut h, &state, CREATE_ROUTE);
    assert!(h.ui.windows.is_open(WindowId::Navigation));
    let asks: Vec<NavRequest> =
        h.ui.windows
            .automation
            .take_combat_requests()
            .into_iter()
            .filter_map(|q| match q {
                CombatRequest::Nav(n) => Some(n),
                _ => None,
            })
            .collect();
    let [NavRequest::New, NavRequest::AddOnMap(spot, NavAt::End)] = asks.as_slice() else {
        panic!("{asks:?}");
    };
    let (east, north, _) = spot.metres();
    let back = (north / 240.0 - 101.95, east / 240.0 - 101.95);
    assert!(
        (back.0 - place.0).abs() < 1e-3 && (back.1 - place.1).abs() < 1e-3,
        "{back:?} {place:?}"
    );

    h.ui.windows.close(WindowId::Navigation);
    h.ui.options.rynthsuite = false;
    h.frame(&state);
    right_click(&mut h, &state, at);
    let (row, why) = menu_row(&h, CREATE_ROUTE);
    assert_eq!(why, Some(ROUTE_NEEDS_RYNTHSUITE));
    h.move_to(middle(row).0, middle(row).1);
    h.frame(&state);
    let tip = h.ui.windows.tip().cloned().expect("the reason");
    assert_eq!(
        tip,
        (
            CREATE_ROUTE.to_owned(),
            vec![ROUTE_NEEDS_RYNTHSUITE.to_owned()]
        )
    );
    choose(&mut h, &state, CREATE_ROUTE);
    assert!(!h.ui.windows.is_open(WindowId::Navigation));
    assert!(h.ui.windows.automation.take_combat_requests().is_empty());
    assert!(
        h.ui.windows.map_view.menu.is_some(),
        "a greyed row leaves it open"
    );
}

/// Markers opens the Options window on its Interface tab.
#[test]
fn markers_opens_the_interface_options() {
    let state = player();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let markers =
        h.ui.windows
            .map_view
            .bar
            .iter()
            .find(|(n, _)| *n == MARKERS)
            .map(|(_, r)| *r)
            .expect("Markers");
    click(&mut h, &state, middle(markers));
    assert!(h.ui.windows.is_open(WindowId::Options));
    assert_eq!(
        h.ui.windows.options_page.tab,
        pyreal_horizon::ui::panels::options::tab::INTERFACE
    );
}

/// Create Route's first step stands on the ground where it was picked, so the hunt can reach it.
#[test]
#[ignore = "reads the End of Retail data: PYREAL_TEST_DAT_DIR"]
fn create_route_s_first_step_stands_on_the_ground_there() {
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::panels::automation::CombatRequest;
    use pyreal_horizon::ui::panels::navigation::NavRequest;
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let art = built_in();
    art.set_ac_store(Arc::clone(&store));
    let state = player();
    let mut h = Harness {
        ui: HorizonUi::new(
            Arc::clone(&art),
            HorizonOptions {
                rynthsuite: true,
                ..HorizonOptions::default()
            },
        ),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (1920.0, 1080.0),
    };
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.ui.windows.map_view.zoom = 12.0;
    h.ui.windows.map_view.centre = map_pixel(42.0, 33.5);
    h.frame(&state);
    let area = h.ui.windows.map_picture.expect("the picture");
    let at = h.ui.windows.map_view.on_screen(area, map_pixel(42.0, 33.5));
    right_click(&mut h, &state, at);
    choose(&mut h, &state, CREATE_ROUTE);
    let spot =
        h.ui.windows
            .automation
            .take_combat_requests()
            .into_iter()
            .find_map(|q| match q {
                CombatRequest::Nav(NavRequest::AddOnMap(spot, _)) => Some(spot),
                _ => None,
            })
            .expect("the first step");
    let (east, north, up) = spot.metres();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let land = pyreal_world_data::land_source::DatLandSource::new(Arc::clone(&store), &region)
        .expect("the land");
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let block = pyreal_primitives::LandblockId::new((east / 192.0) as u8, (north / 192.0) as u8);
    #[allow(clippy::cast_possible_truncation)]
    let ground = land
        .ground_height(block, (east % 192.0) as f32, (north % 192.0) as f32)
        .expect("the ground there");
    assert!(up > 1.0, "Holtburg's ground stands above the sea: {up}");
    assert!((up - f64::from(ground)).abs() < 0.02, "{up} {ground}");
}

/// With unsaved changes to the route open in the Navigation window, Create Route asks first:
/// Cancel keeps the route, and Drop Them makes the new one.
#[test]
fn create_route_asks_before_it_drops_a_route_with_unsaved_changes() {
    use pyreal_horizon::ui::panels::automation::CombatRequest;
    use pyreal_horizon::ui::panels::map::{CANCEL, DROP_THEM};
    use pyreal_horizon::ui::panels::navigation::NavRequest;
    let state = player();
    let mut h = Harness::with_built_in_art();
    h.ui.windows.navigation.view.dirty = true;
    h.ui.windows.navigation.view.name = "Drudge loop".into();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let r = h.ui.windows.map_picture.expect("the map's picture");
    let at = (r.x + r.w * 0.3, r.y + r.h * 0.6);
    let asked = |h: &mut Harness| -> Vec<NavRequest> {
        h.ui.windows
            .automation
            .take_combat_requests()
            .into_iter()
            .filter_map(|q| match q {
                CombatRequest::Nav(n) => Some(n),
                _ => None,
            })
            .collect()
    };
    let button = |h: &Harness, label: &str| {
        h.ui.windows
            .map_view
            .route_ask_buttons
            .iter()
            .find(|(n, _)| *n == label)
            .map(|(_, r)| *r)
            .unwrap_or_else(|| panic!("no {label}"))
    };
    asked(&mut h);
    right_click(&mut h, &state, at);
    choose(&mut h, &state, CREATE_ROUTE);
    assert!(h.ui.windows.map_view.route_ask.is_some(), "it asks");
    assert!(asked(&mut h).is_empty(), "and drops nothing yet");
    assert!(!h.ui.windows.is_open(WindowId::Navigation));
    let cancel = middle(button(&h, CANCEL));
    click(&mut h, &state, cancel);
    assert!(h.ui.windows.map_view.route_ask.is_none());
    assert!(asked(&mut h).is_empty(), "Cancel keeps the route");
    assert!(h.ui.windows.is_open(WindowId::Map));

    right_click(&mut h, &state, at);
    choose(&mut h, &state, CREATE_ROUTE);
    h.input.keys.push(pyreal_horizon::ui::input::vk::ESCAPE);
    h.frame(&state);
    assert!(h.ui.windows.map_view.route_ask.is_none(), "Escape cancels");
    assert!(
        h.ui.windows.is_open(WindowId::Map),
        "and leaves the map open"
    );

    right_click(&mut h, &state, at);
    choose(&mut h, &state, CREATE_ROUTE);
    let yes = middle(button(&h, DROP_THEM));
    click(&mut h, &state, yes);
    assert!(matches!(
        asked(&mut h).as_slice(),
        [NavRequest::New, NavRequest::AddOnMap(..)]
    ));
    assert!(h.ui.windows.is_open(WindowId::Navigation));
}

/// The map fills the window across over a panel of controls, and a press on a control over the
/// map, a right press too, neither pans it nor opens its menu.
#[test]
fn the_map_fills_the_window_and_its_controls_keep_their_presses() {
    let state = GameState {
        coords: Some((42.1, 33.6)),
        ..player()
    };
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let area = h.ui.windows.map_picture.expect("the map's picture");
    let window =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Map)
            .map(|(_, r)| r)
            .expect("the window");
    assert!(area.w > window.w * 0.9, "{area:?} in {window:?}");
    for name in [MARKERS, "Zoom", HERE] {
        let r = bar_control(&h, name);
        assert!(
            r.y >= area.bottom() && r.bottom() <= window.bottom(),
            "{name} in the panel under the map"
        );
    }
    let here = bar_control(&h, HERE);
    wheel(&mut h, &state, middle(area), 3.0);
    // A press on Here brings the map to the player, and dragging on from it pans nothing.
    click(&mut h, &state, middle(here));
    h.frame(&state);
    let centre = h.ui.windows.map_view.centre;
    let from = (here.x + 4.0, here.y + 4.0);
    h.move_to(from.0, from.1);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.move_to(from.0 - 60.0, from.1 + 40.0);
    h.frame(&state);
    h.release();
    h.frame(&state);
    assert_eq!(
        h.ui.windows.map_view.centre, centre,
        "a drag from a control pans nothing"
    );
    assert!(right_click(&mut h, &state, middle(here)).is_empty());
    assert!(
        h.ui.windows.map_view.menu.is_none(),
        "no menu from a control"
    );
}

/// Here brings a map panned away back to the player and close about them, leaves a closer zoom as
/// it is, says what it does, and does nothing while the player has no place on the land.
#[test]
fn here_brings_the_map_to_the_player() {
    let state = GameState {
        coords: Some((42.1, 33.6)),
        ..player()
    };
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let here = bar_control(&h, HERE);
    let at = map_pixel(42.1, 33.6);
    for (zoom, want) in [(1.0, 2.5), (9.0, 9.0)] {
        h.ui.windows.map_view.zoom = zoom;
        h.ui.windows.map_view.centre = map_pixel(-60.0, -60.0);
        h.frame(&state);
        click(&mut h, &state, middle(here));
        h.frame(&state);
        let view = &h.ui.windows.map_view;
        assert_eq!(view.zoom, want);
        assert!((view.centre.0 - at.0).abs() < 1.0 && (view.centre.1 - at.1).abs() < 1.0);
    }
    let (title, lines) = h.ui.windows.tip().cloned().expect("its tooltip");
    assert_eq!((title.as_str(), lines.len()), (HERE, 1));
    let nowhere = player();
    h.ui.windows.map_view.centre = map_pixel(-60.0, -60.0);
    h.frame(&nowhere);
    let was = h.ui.windows.map_view.centre;
    click(&mut h, &nowhere, middle(here));
    assert_eq!(h.ui.windows.map_view.centre, was);
}

/// At the window's own size, with the map as it opens, all the sea round it in view or its corners
/// at any zoom, no town's or landmark's name runs past the map's edges in any era. A landmark's
/// name too long for the room east of it stands left of it.
#[test]
fn no_town_s_or_landmark_s_name_is_cut_at_the_edge_of_the_whole_map() {
    use pyreal_horizon::art::Family;
    use pyreal_horizon::ui::paint::{Painter, TextStyle};
    let art = built_in();
    let (mut h, area) = opened(&art, &player());
    let town = TextStyle::new(Family::Heading, 13.0, 0xFFFF_FFFF);
    let small = TextStyle::new(Family::Body, 11.0, 0xFFFF_FFFF);
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let (mut cut, mut turned) = (Vec::new(), 0);
    let far = 2.0 * WHOLE;
    for (zoom, corner) in [
        (LEAST_ZOOM, (0.0, 0.0)),
        (1.0, (MAP_SIZE / 2.0, MAP_SIZE / 2.0)),
        (1.0, (far, far)),
        (1.0, (-far, -far)),
        (2.0, (far, far)),
        (2.0, (-far, -far)),
        (5.0, (far, far)),
        (5.0, (far, -far)),
    ] {
        h.ui.windows.map_view.zoom = zoom;
        h.ui.windows.map_view.centre = corner;
        h.frame(&player());
        let view = &h.ui.windows.map_view;
        let shown = view.shown();
        // The map's own edges, where the view stands at them.
        let east = shown.right() > MAP_SIZE - 0.5;
        let west = shown.x < 0.5;
        let mut list = DrawList::default();
        let p = Painter {
            list: &mut list,
            art: &art,
            scale: 1.0,
            screen: h.screen,
            fade: 1.0,
        };
        for era in pyreal_primitives::EraId::ALL {
            for place in read_places(pieces.get(places_file(era)).expect("built in")) {
                let at = view.on_screen(area, map_pixel(place.ns, place.ew));
                if !area.contains(at.0, at.1) {
                    continue;
                }
                let (left, w) = match place.kind {
                    PlaceKind::Town => {
                        let w = p.measure(&town, &place.name);
                        (view.town_name_x(area, at.0, w), w)
                    }
                    PlaceKind::Landmark => {
                        let w = p.measure(&small, &place.name);
                        let x = view.name_x(area, at.0, (5.0, w));
                        turned += u32::from(x < at.0);
                        (x, w)
                    }
                    _ => continue,
                };
                if (west && left < area.x) || (east && left + w > area.right()) {
                    cut.push((zoom, era, place.name));
                }
            }
        }
    }
    assert!(cut.is_empty(), "{cut:?}");
    assert!(turned > 0, "the longest names stand left of their marks");
}

/// The game's coordinates run across the map as lines, at whole steps.
#[test]
fn coordinate_lines_run_across_the_map() {
    let state = player();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.ui.windows.map_view.zoom = 6.0;
    h.ui.windows.map_view.centre = map_pixel(42.0, 33.0);
    h.frame(&state);
    h.frame(&state);
    let area = h.ui.windows.map_picture.expect("the map's picture");
    let x35 =
        h.ui.windows
            .map_view
            .on_screen(area, map_pixel(0.0, 35.0))
            .0;
    let y40 =
        h.ui.windows
            .map_view
            .on_screen(area, map_pixel(40.0, 0.0))
            .1;
    let line = |q: &&pyreal_horizon::draw::Quad| q.tex.is_none() && q.colour >> 24 == 0x38;
    assert!(
        h.list
            .quads
            .iter()
            .filter(line)
            .any(|q| (q.dst.x - x35.round()).abs() < 1.0 && q.dst.h >= area.h - 1.0),
        "35E down the map"
    );
    assert!(
        h.list
            .quads
            .iter()
            .filter(line)
            .any(|q| (q.dst.y - y40.round()).abs() < 1.0 && q.dst.w >= area.w - 1.0),
        "40N across it"
    );
}

/// An administrator's Teleport is a portal with no word on it, named by its tooltip, which says
/// how to use it and, once pressed, how to stop.
#[test]
fn an_administrator_s_teleport_is_a_portal_named_by_its_tooltip() {
    let state = administrator();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let button = h.ui.windows.admin.map_button.expect("Teleport");
    assert!((button.w - button.h).abs() < 0.5, "a square: {button:?}");
    assert_eq!(bar_control(&h, "Teleport"), button);
    h.move_to(middle(button).0, middle(button).1);
    h.frame(&state);
    let (title, lines) = h.ui.windows.tip().cloned().expect("its tooltip");
    assert_eq!(title, "Teleport");
    assert!(lines[0].contains("click the map"), "{lines:?}");
    click(&mut h, &state, middle(button));
    assert!(h.ui.windows.admin.map_armed);
    h.frame(&state);
    let (title, _) = h.ui.windows.tip().cloned().expect("its tooltip");
    assert_eq!(title, "Cancel Teleport");
}

/// A journal page with a place is an orange quill on the map, and none is drawn once Journal
/// Locations is unticked under Marker Visibility.
#[test]
fn journal_entries_are_orange_quills_that_marker_visibility_hides() {
    use pyreal_client_contract::journal::{JournalPage, JournalView};
    use pyreal_horizon::ui::awareness::JOURNAL_ENTRIES;
    use pyreal_horizon::ui::panels::map::JOURNAL_COLOUR;
    let page = JournalPage {
        title: "Drudge camp".into(),
        page_number: 1,
        ns: 42.0,
        ew: 33.0,
        location_set: true,
        ..JournalPage::default()
    };
    let state = GameState {
        journal: JournalView {
            pages: vec![page],
            loaded: true,
            ..JournalView::default()
        },
        ..player()
    };
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.ui.windows.map_view.zoom = 8.0;
    h.ui.windows.map_view.centre = map_pixel(42.0, 33.0);
    h.frame(&state);
    let area = h.ui.windows.map_picture.expect("the picture");
    let at = h.ui.windows.map_view.on_screen(area, map_pixel(42.0, 33.0));
    let orange = |h: &Harness| {
        h.list
            .quads
            .iter()
            .filter(|q| q.colour == JOURNAL_COLOUR && q.dst.contains(at.0, at.1))
            .count()
    };
    assert!(orange(&h) > 0, "an orange quill on the page's place");
    assert!(h.ui.options.awareness.set(JOURNAL_ENTRIES.1, "false"));
    h.frame(&state);
    assert_eq!(orange(&h), 0, "none with Journal Entries unticked");
    h.move_to(at.0, at.1);
    h.frame(&state);
    assert!(
        h.ui.windows.tip().is_none_or(|(t, _)| t != "Drudge camp"),
        "nor named"
    );
}

/// A world's portals that stand in a dungeon are left off the World tab, even where the dungeon
/// lies under land, as the data's rooms say: the portal hub under 0x1568 has no marks, the portal
/// on the land above it has. Without the data the land above keeps both.
#[test]
#[ignore = "reads the End of Retail data: PYREAL_TEST_DAT_DIR"]
fn a_world_s_portals_in_a_dungeon_are_left_off_the_world_map() {
    use pyreal_horizon::art::AcArt as _;
    let mut state = administrator();
    state.map_places = Some(Arc::from(
        "dereth-places-store\t1\nworld\tW\n\
         place\tportal\tpublished\t1\tIsle of Tears Portal\t0x15680104 148.667 -0.658 -63.995\t0\t0\t-\t0xC09B0015 64.200 119.300 2.000\n\
         place\tportal\tpublished\t2\tUp Top\t0x15680021 100.000 10.000 0.000\t0\t0\t-\t0xA9B40021 84.000 7.500 94.000\n",
    ));
    let portals = |art: &Arc<Art>| {
        let (mut h, _) = opened(art, &state);
        h.ui.windows.map_view.zoom = 12.0;
        h.ui.windows.map_view.centre = map_pixel(-18.75, -84.5);
        h.frame(&state);
        kind_marks(&h, PlaceKind::Portal)
    };
    assert_eq!(portals(&built_in()), 2, "the land above keeps both");
    let art = built_in();
    art.set_ac_store(Arc::new(pyreal_dat::testing::open_store_or_fail()));
    assert_eq!(portals(&art), 1, "the hub's portal is underground");
}

/// Announce Discovered Places off: a place come across joins the map with no chat line.
#[test]
fn announce_discovered_places_off_adds_the_place_without_a_chat_line() {
    let art = built_in();
    let mut state = player();
    state.address = "127.0.0.1:9000".into();
    let (mut h, _) = opened(&art, &state);
    h.ui.options.announce_places = false;
    h.frame(&state);
    h.ui.windows.map_view.zoom = 12.0;
    h.ui.windows.map_view.centre = map_pixel(42.2, 33.8);
    h.frame(&state);
    assert_eq!(kind_marks(&h, PlaceKind::Lifestone), 0);
    state.here = Some((42.1, 33.6));
    let mut told = Vec::new();
    for _ in 0..3 {
        told.extend(
            h.frame(&state)
                .requests
                .into_iter()
                .filter_map(|r| match r {
                    UiRequest::DisplayChatText { text, .. } => Some(text),
                    _ => None,
                }),
        );
    }
    assert!(told.is_empty(), "{told:?}");
    assert_eq!(
        kind_marks(&h, PlaceKind::Lifestone),
        1,
        "on the map all the same"
    );
}

/// The developer's steps: at Arwic, the map on them and zoomed in, a drag down to the map's foot
/// just right of the zoom control, then over the controls, out of the window and back. The map
/// moves by the pointer's travel all the way, at every zoom and scale, and stays put while the
/// pointer is nowhere; the zoom control and a double click still work after.
#[test]
fn a_drag_over_the_controls_and_out_of_the_window_moves_the_map_by_the_pointer_s_travel() {
    const ARWIC: (f64, f64) = (33.5, 56.8);
    let state = GameState {
        coords: Some((33.5, 56.8)),
        ..player()
    };
    for scale in [1.0_f32, 1.25, 2.0] {
        for zoom in [2.0_f32, f32::MAX] {
            let mut h = Harness::with_built_in_art();
            h.screen = (1920.0 * scale, 1080.0 * scale);
            h.ui.options.scale = Some(scale);
            h.frame(&state);
            h.ui.windows.open(WindowId::Map, 0.0);
            h.frame(&state);
            let area = h.ui.windows.map_picture.expect("the map's picture");
            h.ui.windows.map_view.zoom = zoom;
            h.ui.windows.map_view.centre = map_pixel(ARWIC.0, ARWIC.1);
            h.frame(&state);
            let zoom = h.ui.windows.map_view.zoom;
            let slider = bar_control(&h, "Zoom");
            let here = bar_control(&h, HERE);
            let markers = bar_control(&h, MARKERS);
            let x = slider.right() + 6.0 * scale;
            // Down to the map's foot and into the panel, along it into the zoom control, over Here
            // and Markers, out of the window, hidden, and back onto the map.
            let stops = [
                (x, area.y + area.h * 0.4),
                (x, area.bottom() - 1.0),
                (x, middle(slider).1),
                middle(slider),
                (slider.x + 4.0, middle(slider).1),
                middle(here),
                middle(markers),
                (x, h.screen.1 + 300.0),
                (-1.0e6, -1.0e6),
                (x, area.bottom() - 40.0 * scale),
                (x + 30.0 * scale, area.y + area.h * 0.5),
            ];
            let label = format!("scale {scale}, zoom {zoom}");
            h.move_to(stops[0].0, stops[0].1);
            h.frame(&state);
            h.press();
            h.frame(&state);
            let mut last = stops[0];
            for pair in stops.windows(2) {
                let (from, to) = (pair[0], pair[1]);
                let hidden = to.0 < -1.0e5;
                let n = if hidden || from.0 < -1.0e5 {
                    1
                } else {
                    let far = (to.0 - from.0).abs().max((to.1 - from.1).abs());
                    pyreal_primitives::num::to_i32((far / (10.0 * scale)).ceil()).max(1)
                };
                for i in 1..=n {
                    #[allow(clippy::cast_precision_loss)] // LINT-OK: a few dozen steps.
                    let t = i as f32 / n as f32;
                    let at = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
                    let view = &h.ui.windows.map_view;
                    let (was, k) = (view.centre, view.shown().w / area.w);
                    h.move_to(at.0, at.1);
                    h.frame(&state);
                    let view = &h.ui.windows.map_view;
                    assert_eq!(view.zoom, zoom, "{label}: the drag never zooms");
                    let moved = (view.centre.0 - was.0, view.centre.1 - was.1);
                    if hidden {
                        assert_eq!(moved, (0.0, 0.0), "{label}: no pointer, no pan");
                        continue;
                    }
                    let want = ((last.0 - at.0) * k, (last.1 - at.1) * k);
                    last = at;
                    // Exactly the pointer's travel, or less where the picture's edge holds it.
                    let shown = view.shown();
                    for (got, want, span) in
                        [(moved.0, want.0, shown.w), (moved.1, want.1, shown.h)]
                    {
                        let free = span < WHOLE
                            && view.centre.0 > shown.w / 2.0 + 0.5
                            && view.centre.0 < MAP_SIZE - shown.w / 2.0 - 0.5
                            && view.centre.1 > shown.h / 2.0 + 0.5
                            && view.centre.1 < MAP_SIZE - shown.h / 2.0 - 0.5;
                        if free {
                            assert!(
                                (got - want).abs() < 0.01 * k.max(1.0),
                                "{label}: moved {got} for {want} at {at:?}"
                            );
                        } else {
                            assert!(
                                got.abs() <= want.abs() + 0.01 * k.max(1.0) && got * want >= 0.0,
                                "{label}: moved {got} for {want} at {at:?} by the edge"
                            );
                        }
                    }
                }
            }
            h.release();
            let centre = h.ui.windows.map_view.centre;
            h.frame(&state);
            assert_eq!(h.ui.windows.map_view.centre, centre, "{label}: let go");
            h.move_to(area.x + 50.0 * scale, area.y + 50.0 * scale);
            h.frame(&state);
            assert_eq!(
                h.ui.windows.map_view.centre, centre,
                "{label}: the pan ended"
            );

            // The zoom control still slides on its own, and a double click still sets a waypoint.
            let slider = bar_control(&h, "Zoom");
            h.move_to(slider.x + slider.w * 0.4, middle(slider).1);
            h.frame(&state);
            h.press();
            h.frame(&state);
            h.release();
            h.frame(&state);
            assert_ne!(
                h.ui.windows.map_view.zoom, zoom,
                "{label}: the slider zooms"
            );
            let at = middle(area);
            double_click(&mut h, &state, at);
            assert!(
                h.ui.windows.waypoints.active.is_some(),
                "{label}: a double click sets the waypoint after a drag"
            );
        }
    }
}

fn said(requests: &[UiRequest]) -> Vec<&str> {
    requests
        .iter()
        .filter_map(|r| match r {
            UiRequest::ChatLineOnBehalf { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// Teleport Here is on an administrator's menu alone, on the ground and on a place; without the
/// ground's height it is greyed, says why and sends nothing.
#[test]
fn teleport_here_is_only_an_administrator_s_and_greyed_without_the_ground() {
    for state in [player(), administrator()] {
        let mut h = Harness::with_built_in_art();
        h.frame(&state);
        h.ui.windows.open(WindowId::Map, 0.0);
        h.ui.windows.map_view.zoom = 12.0;
        h.ui.windows.map_view.centre = map_pixel(42.1, 33.6);
        h.frame(&state);
        let area = h.ui.windows.map_picture.expect("the picture");
        let at = h.ui.windows.map_view.on_screen(area, map_pixel(42.0, 33.5));
        let rows = right_click(&mut h, &state, at);
        assert_eq!(
            rows.contains(&TELEPORT_HERE),
            state.is_admin,
            "{rows:?} for an administrator: {}",
            state.is_admin
        );
        if state.is_admin {
            assert_eq!(menu_row(&h, TELEPORT_HERE).1, Some(NO_GROUND));
            let out = choose(&mut h, &state, TELEPORT_HERE);
            assert!(said(&out.requests).is_empty(), "greyed");
        }
    }
}

/// On the data, Teleport Here sends the server's `@teleloc` for the landcell clicked, at the
/// ground's height there and half a metre over it; open sea greys it.
#[test]
#[ignore = "reads the End of Retail data: PYREAL_TEST_DAT_DIR"]
fn teleport_here_sends_teleloc_on_the_ground_there() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let art = built_in();
    {
        use pyreal_horizon::art::AcArt as _;
        art.set_ac_store(Arc::clone(&store));
    }
    // A known spot by Holtburg: landblock 0xA9B3, landcell 0x18, 60 m east and 180 m north.
    let line = outdoor_line(&art, (42.0, 33.5)).expect("the ground by Holtburg");
    assert_eq!(line, "@teleloc 0xA9B30018 [60.000 180.000 93.500]");
    assert_eq!(outdoor_line(&art, (-95.0, 95.0)), Err(OPEN_SEA));

    for state in [player(), administrator()] {
        let (mut h, _) = opened(&art, &state);
        h.ui.windows.map_view.zoom = 12.0;
        h.ui.windows.map_view.centre = map_pixel(42.1, 33.6);
        h.frame(&state);
        let area = h.ui.windows.map_picture.expect("the picture");
        let at = h.ui.windows.map_view.on_screen(area, map_pixel(42.0, 33.5));
        let rows = right_click(&mut h, &state, at);
        if !state.is_admin {
            assert!(!rows.contains(&TELEPORT_HERE), "{rows:?}");
            continue;
        }
        let place = h.ui.windows.map_view.menu.clone().expect("the menu").place;
        assert_eq!(menu_row(&h, TELEPORT_HERE).1, None);
        let out = choose(&mut h, &state, TELEPORT_HERE);
        let sent = outdoor_line(&art, place).expect("the line");
        assert_eq!(said(&out.requests), [sent.as_str()]);
        // A place under the pointer gives its own spot, by Holtburg either way.
        assert!(sent.starts_with("@teleloc 0xA9B"), "{sent}");
    }
}
