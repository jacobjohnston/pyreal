//! RynthVision's window and `/rv`: the switches it saves, and the markers added, renamed and
//! removed by either.

use std::path::PathBuf;
use std::sync::Arc;

use pyreal_client_contract::UiRequest;
use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::rynth_vision::light::Place;
use pyreal_horizon::rynth_vision::markers::Markers;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::InputFrame;
use pyreal_horizon::ui::panels::rynth_vision::{server_of, Here};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::scheme::ColourScheme;
use pyreal_horizon::ui::{HorizonUi, Outcome};
use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};

use super::common::{breaks_text_rules, click_rect, in_world, wheel_to_end};
use crate::Harness;

fn at(x: f32) -> Position {
    let place = Frame::new(Vec3::new(x, 40.0, 5.0), Quat::IDENTITY);
    Position::new(CellId(0xA9B4_0021), place)
}

/// A suite folder of the test's own.
fn suite(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pyreal-vision-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn file(suite: &std::path::Path) -> PathBuf {
    suite.join("RynthVision").join("rynthvision-markers.txt")
}

fn opened(scheme: ColourScheme, state: &GameState, dir: &std::path::Path) -> (Harness, Arc<Art>) {
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let art = Arc::new(Art::new(Arc::new(pieces)).with_scheme(scheme.scheme()));
    let options = HorizonOptions {
        colour_scheme: scheme,
        rynthsuite: true,
        ..HorizonOptions::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), options),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (1920.0, 1080.0),
    };
    h.ui.windows.vision.set_folder(dir);
    h.ui.windows.vision.here = Here {
        at: Some(at(30.0)),
        place: Place::Dungeon,
        ambient: Some((0x33_3333, 0x85_8585)),
        selected: None,
    };
    h.frame(state);
    h.ui.windows.open_by_name("rynth-vision");
    for _ in 0..3 {
        h.frame(state);
    }
    assert!(h.ui.windows.is_open(WindowId::RynthVision));
    (h, art)
}

fn tab(h: &mut Harness, state: &GameState, n: usize) {
    h.ui.windows.vision.tab = n;
    h.frame(state);
}

fn control(h: &Harness, name: &str) -> Rect {
    let all = &h.ui.windows.vision.controls;
    let found = all.iter().find(|(l, _)| l == name);
    found.unwrap_or_else(|| panic!("no {name:?} in {all:?}")).1
}

/// `/rv` with `line` after it: what it says and what it saves.
fn say(h: &mut Harness, state: &GameState, line: &str) -> (Vec<String>, Vec<(String, String)>) {
    h.ui.windows.vision.commands.push(line.to_owned());
    let out: Outcome = h.frame(state);
    let said = out
        .requests
        .into_iter()
        .filter_map(|r| match r {
            UiRequest::DisplayChatText { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    for (k, v) in &out.settings {
        assert!(
            h.ui.options.vision.set(k, v) || h.ui.options.land_view.set(k, v),
            "{k} is a setting"
        );
    }
    (said, out.settings)
}

fn names(h: &Harness, state: &GameState) -> Vec<String> {
    let markers = &h.ui.windows.vision.markers;
    markers
        .of(&server_of(state))
        .map(|m| m.name.clone())
        .collect()
}

#[test]
fn rv_turns_the_overlays_and_the_light_on_and_saves_them() {
    let state = in_world();
    let dir = suite("words");
    let (mut h, _) = opened(ColourScheme::Horizon, &state, &dir);
    let set = |k: &str, v: &str| vec![(k.to_owned(), v.to_owned())];
    let (said, saved) = say(&mut h, &state, "radar");
    assert_eq!(said, ["Radar rings on."]);
    assert_eq!(saved, set("rynth-vision-ring", "true"));
    let (said, saved) = say(&mut h, &state, "radar");
    assert_eq!(said, ["Radar rings off."]);
    assert_eq!(saved, set("rynth-vision-ring", "false"));
    let (_, saved) = say(&mut h, &state, "slopes");
    assert_eq!(saved, set("rynth-vision-slopes", "true"));
    assert!(h.ui.options.land_view.shade().is_some());
    // A strength turns the light on too.
    let (said, _) = say(&mut h, &state, "light 60");
    assert_eq!(said, ["Dungeon light on: strength 60%, dungeons, white."]);
    let (said, saved) = say(&mut h, &state, "light torch");
    assert_eq!(said, ["Dungeon light on: strength 60%, dungeons, torch."]);
    assert_eq!(saved, set("rynth-vision-light-colour", "torch"));
    let (said, _) = say(&mut h, &state, "light status");
    assert_eq!(said[1], "Lighting in a dungeon: ambient light 20% to 52%.");
    let (_, saved) = say(&mut h, &state, "gains off");
    assert_eq!(saved.len(), 3);
    assert!(!h.ui.options.vision.xp && !h.ui.options.vision.luminance);
    let (_, saved) = say(&mut h, &state, "gains lum");
    assert_eq!(saved, set("rynth-vision-luminance-gains", "true"));
}

#[test]
fn rv_does_nothing_while_rynthsuite_is_off() {
    let state = in_world();
    let dir = suite("off");
    let (mut h, _) = opened(ColourScheme::Horizon, &state, &dir);
    h.ui.options.rynthsuite = false;
    h.frame(&state);
    let (said, saved) = say(&mut h, &state, "radar");
    assert!(said.is_empty() && saved.is_empty(), "{said:?} {saved:?}");
}

#[test]
fn rv_mark_adds_names_and_removes_markers_and_keeps_them_in_the_suites_folder() {
    let state = in_world();
    let dir = suite("marks");
    let (mut h, _) = opened(ColourScheme::Horizon, &state, &dir);
    assert_eq!(
        say(&mut h, &state, "mark Good Drop").0,
        ["Marked 'Good Drop'."]
    );
    assert_eq!(say(&mut h, &state, "mark here").0, ["Marked 'Marker 1'."]);
    assert_eq!(
        say(&mut h, &state, "mark target").0,
        ["Select something in the world first."]
    );
    assert_eq!(
        say(&mut h, &state, "mark rename drop = Better Drop").0,
        ["'Good Drop' is now 'Better Drop'."]
    );
    assert_eq!(names(&h, &state), ["Better Drop", "Marker 1"]);
    let kept = std::fs::read_to_string(file(&dir)).expect("saved");
    assert!(kept.contains("Better Drop"), "{kept}");
    assert_eq!(
        say(&mut h, &state, "mark remove marker").0,
        ["Removed the marker 'Marker 1'."]
    );
    assert_eq!(
        say(&mut h, &state, "mark remove nothing").0,
        ["No marker called 'nothing' on this server."]
    );
    // Another client's marker in the file is kept when this one saves.
    let mut theirs = Markers::parse(&std::fs::read_to_string(file(&dir)).expect("saved"));
    let now = std::time::SystemTime::now();
    let server = server_of(&state);
    theirs.add(&server, "Theirs", &at(60.0), now);
    std::fs::write(file(&dir), theirs.to_text()).expect("written");
    say(&mut h, &state, "mark Mine");
    assert_eq!(names(&h, &state), ["Better Drop", "Mine", "Theirs"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_window_saves_its_switches_and_opens_its_page_of_settings() {
    let state = in_world();
    let dir = suite("window");
    let (mut h, _) = opened(ColourScheme::Horizon, &state, &dir);
    let clicked = |h: &mut Harness, name: &str| {
        let r = control(h, name);
        // The box at the row's left end.
        h.move_to(r.x + 6.0, r.y + r.h / 2.0);
        h.frame(&state);
        h.press();
        let mut settings = h.frame(&state).settings;
        h.release();
        settings.extend(h.frame(&state).settings);
        settings
    };
    for (n, name, key) in [
        (0, "Impassable Water", "rynth-vision-water"),
        (0, "Radar Rings", "rynth-vision-ring"),
        (1, "Dungeon Light", "rynth-vision-light"),
    ] {
        tab(&mut h, &state, n);
        assert_eq!(clicked(&mut h, name), [(key.to_owned(), "true".to_owned())]);
    }
    tab(&mut h, &state, 3);
    assert_eq!(
        clicked(&mut h, "Experience"),
        [("rynth-vision-xp-gains".to_owned(), "false".to_owned())]
    );
    tab(&mut h, &state, 1);
    let key = control(&h, "Settings");
    click_rect(&mut h, &state, key);
    assert!(h.ui.windows.is_open(WindowId::RynthSettings));
}

#[test]
fn a_marker_is_put_down_picked_and_removed_in_the_window() {
    let state = in_world();
    let dir = suite("list");
    let (mut h, _) = opened(ColourScheme::Horizon, &state, &dir);
    tab(&mut h, &state, 2);
    let key = control(&h, "Mark Here");
    click_rect(&mut h, &state, key);
    assert_eq!(names(&h, &state), ["Marker 1"]);
    h.frame(&state);
    let row = control(&h, "marker 0");
    click_rect(&mut h, &state, row);
    h.frame(&state);
    let _ = control(&h, "Rename");
    let gone = control(&h, "remove 0");
    click_rect(&mut h, &state, gone);
    assert!(names(&h, &state).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_windows_words_follow_the_text_rules() {
    let state = in_world();
    let dir = suite("text");
    let (mut h, _) = opened(ColourScheme::Horizon, &state, &dir);
    for n in 0..4 {
        tab(&mut h, &state, n);
        let texts = &h.ui.windows.vision.texts;
        // A value is the setting's own, percent and all.
        for t in texts
            .iter()
            .filter(|t| !t.contains(|c: char| c.is_ascii_digit()))
        {
            if let Some(why) = breaks_text_rules(t) {
                panic!("{t:?} breaks the text rules: {why}");
            }
        }
    }
}

/// An instrument: the window's tabs in Pyreal's two schemes, into
/// `<PYREAL_UI_SHOTS>/rynth-vision-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_rynth_vision_for_a_person_to_look_at() {
    let Some(shots) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let shots = PathBuf::from(shots);
    std::fs::create_dir_all(&shots).expect("the pictures' folder");
    let state = in_world();
    for (scheme, name) in [
        (ColourScheme::Horizon, "horizon"),
        (ColourScheme::ThroneOfDestiny, "throne"),
    ] {
        let dir = suite(name);
        let (mut h, art) = opened(scheme, &state, &dir);
        for line in [
            "slopes",
            "light 40",
            "mark Holtburg Lifestone",
            "mark A Drop With a Name Much Too Long",
        ] {
            say(&mut h, &state, line);
        }
        h.ui.windows.vision.here.at = Some(at(75.0));
        for n in 0..4 {
            tab(&mut h, &state, n);
            h.frame(&state);
            crate::ui_shots::write(
                &shots.join(format!("rynth-vision-{name}-{n}.png")),
                &h,
                &art,
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_marker_list_longer_than_the_window_starts_at_its_first_row_and_scrolls_to_its_last() {
    let state = in_world();
    let dir = suite("scroll");
    let (mut h, _) = opened(ColourScheme::Horizon, &state, &dir);
    for n in 0..40 {
        say(&mut h, &state, &format!("mark Spot {n}"));
    }
    tab(&mut h, &state, 2);
    h.frame(&state);
    let bar = control(&h, "scroll");
    assert!(control(&h, "remove 0").y >= bar.y);
    wheel_to_end(&mut h, &state, bar);
    let last = control(&h, "remove 39");
    assert!(last.y > bar.y && last.bottom() <= bar.bottom());
    let _ = std::fs::remove_dir_all(&dir);
}
