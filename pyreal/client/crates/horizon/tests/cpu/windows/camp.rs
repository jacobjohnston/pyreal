//! RynthSuite's Camp: its key on the dashboard, and its window with this dungeon's spots and its
//! distances.

use std::sync::Arc;

use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::InputFrame;
use pyreal_horizon::ui::panels::automation::{AutomationRequest, CampSpotView, CampView};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::scheme::ColourScheme;
use pyreal_horizon::ui::HorizonUi;
use pyreal_ui_kit::input::vk;

use super::common::{breaks_text_rules, click_rect, in_world};
use crate::Harness;

const LONG: &str = "M2 The ledge over the long hall by the second lever and the locked door";

fn in_dungeon() -> GameState {
    let mut state = in_world();
    state.cell = Some(0x5756_0104);
    state.in_dungeon = true;
    state
}

fn spot(id: &str, label: &str, distance: u32) -> CampSpotView {
    CampSpotView {
        id: id.into(),
        label: label.into(),
        marked: id.starts_with('M'),
        distance,
        note: if id.starts_with('M') {
            "where it was marked".into()
        } else {
            "the center (clear floor)".into()
        },
        ..CampSpotView::default()
    }
}

/// Camp holding a marked spot, with others taken and shut off.
fn camping() -> CampView {
    let mut spots = vec![
        spot("M1", "M1 By the well", 1),
        spot("M2", LONG, 34),
        spot("L1", "L1 learned (14 sightings, 3 spawn points)", 22),
        spot("L2", "L2 learned (6 sightings, 1 spawn point)", 71),
    ];
    spots[0].chosen = true;
    spots[1].unreachable = true;
    spots[2].players = 2;
    CampView {
        on: true,
        holding: true,
        in_dungeon: true,
        landblock: 0x5756,
        status: "Holding M1.".into(),
        detail: String::new(),
        spots,
        spawn_points: 9,
        sightings: 41,
        map: true,
        path: "/Users/player/Pyreal/Thistledown/CampSpots/5756.txt".into(),
    }
}

fn harness(scheme: ColourScheme, state: &GameState, camp: Option<CampView>) -> (Harness, Arc<Art>) {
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
    h.frame(state);
    let view = &mut h.ui.windows.automation.view;
    for (key, value) in [
        ("hunt.camp_empty", "20"),
        ("hunt.camp_fight", "25"),
        ("hunt.camp_loot", "6"),
        ("hunt.camp_fellows", "yes"),
    ] {
        view.knobs.insert(key, value.to_owned());
    }
    view.camp = camp;
    (h, art)
}

fn opened(scheme: ColourScheme, state: &GameState, camp: Option<CampView>) -> (Harness, Arc<Art>) {
    let (mut h, art) = harness(scheme, state, camp);
    h.ui.windows.open_by_name("camp");
    settle(&mut h, state);
    assert!(h.ui.windows.is_open(WindowId::Camp));
    let _ = h.ui.windows.automation.take_requests();
    (h, art)
}

fn settle(h: &mut Harness, state: &GameState) {
    for _ in 0..3 {
        h.frame(state);
    }
}

fn find(h: &Harness, name: &str) -> Rect {
    let all = &h.ui.windows.camp.controls;
    all.iter()
        .find(|(l, _)| l == name)
        .map(|(_, r)| *r)
        .unwrap_or_else(|| panic!("no {name:?} in {all:?}"))
}

fn press(h: &mut Harness, state: &GameState, name: &str) -> Vec<AutomationRequest> {
    let r = find(h, name);
    click_rect(h, state, r);
    h.ui.windows.automation.take_requests()
}

fn says(h: &Harness) -> String {
    h.ui.windows.camp.texts.join(" ")
}

fn words(w: &[&str]) -> Vec<AutomationRequest> {
    vec![AutomationRequest::Word(
        w.iter().map(|w| (*w).to_owned()).collect(),
    )]
}

fn tip_at(h: &mut Harness, state: &GameState, r: Rect) -> (String, Vec<String>) {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    for _ in 0..40 {
        h.frame(state);
    }
    let shown = h.ui.windows.tip();
    shown
        .map(|(t, lines)| (t.clone(), lines.clone()))
        .expect("a tooltip")
}

fn launcher(h: &Harness, name: &str) -> Rect {
    let all = &h.ui.windows.rynthai.state.controls;
    all.iter()
        .find(|(l, _)| l == &format!("launcher {name}"))
        .map(|(_, r)| *r)
        .expect("the launcher")
}

#[test]
fn the_camp_key_stands_between_items_and_patrol_and_starts_and_stops_it() {
    let state = in_dungeon();
    let (mut h, _) = harness(ColourScheme::Horizon, &state, Some(CampView::default()));
    h.ui.windows.open_by_name("rynthai");
    settle(&mut h, &state);
    let _ = h.ui.windows.automation.take_requests();
    let camp = launcher(&h, "Camp");
    let (items, patrol) = (launcher(&h, "Items"), launcher(&h, "Patrol"));
    assert!(items.x < camp.x && camp.x < patrol.x);
    click_rect(&mut h, &state, camp);
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        words(&["camp", "on"])
    );
    settle(&mut h, &state);
    assert!(h.ui.windows.rynthai.view.camp.on, "lit at once");
    click_rect(&mut h, &state, camp);
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        words(&["camp", "off"])
    );
    // Its window on a right-click, and closed by another.
    for open in [true, false] {
        h.move_to(camp.x + camp.w / 2.0, camp.y + camp.h / 2.0);
        h.frame(&state);
        h.input.down[1] = true;
        h.input.pressed[1] = true;
        h.frame(&state);
        h.input.down[1] = false;
        h.input.pressed[1] = false;
        h.input.released[1] = true;
        h.frame(&state);
        h.input.released[1] = false;
        assert_eq!(h.ui.windows.is_open(WindowId::Camp), open);
    }
}

#[test]
fn outside_a_dungeon_the_key_starts_nothing_and_still_stops_one_waiting() {
    let state = in_world();
    let (mut h, _) = harness(ColourScheme::Horizon, &state, Some(CampView::default()));
    h.ui.windows.open_by_name("rynthai");
    settle(&mut h, &state);
    let _ = h.ui.windows.automation.take_requests();
    let camp = launcher(&h, "Camp");
    click_rect(&mut h, &state, camp);
    assert!(h.ui.windows.automation.take_requests().is_empty());
    let waiting = CampView {
        on: true,
        ..CampView::default()
    };
    h.ui.windows.automation.view.camp = Some(waiting);
    settle(&mut h, &state);
    click_rect(&mut h, &state, camp);
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        words(&["camp", "off"])
    );
}

#[test]
fn the_window_lists_the_spots_and_says_the_camp_words() {
    let state = in_dungeon();
    let (mut h, _) = opened(ColourScheme::Horizon, &state, Some(camping()));
    let said = says(&h);
    for part in [
        "Holding M1.",
        "M1 By the well",
        "Taken by 2 players",
        "No way there",
        "71 m",
        "Learning: 9 spawn points, 41 sightings.",
    ] {
        assert!(said.contains(part), "{part:?} in {said}");
    }
    assert_eq!(press(&mut h, &state, "camp"), words(&["camp", "off"]));
    assert_eq!(press(&mut h, &state, "camp"), words(&["camp", "on"]));
    assert_eq!(press(&mut h, &state, "mark"), words(&["camp", "mark"]));
    assert_eq!(
        press(&mut h, &state, "forget L1"),
        words(&["camp", "forget", "L1"])
    );
    // A name that doesn't fit is cut, and whole in its tooltip.
    assert!(!says(&h).contains(LONG));
    let r = find(&h, "spot M2");
    let (title, lines) = tip_at(&mut h, &state, r);
    assert_eq!(title, LONG);
    assert!(lines.iter().any(|l| l.contains("can't walk there")));
}

#[test]
fn a_distance_is_typed_or_slid_and_kept_in_its_bounds() {
    let state = in_dungeon();
    let (mut h, _) = opened(ColourScheme::Horizon, &state, Some(camping()));
    let knob = |key, v: &str| vec![AutomationRequest::Knob(key, v.to_owned())];
    let typed = |h: &mut Harness, name: &str, text: &str, end: usize| {
        assert!(press(h, &state, name).is_empty());
        assert!(h.ui.windows.keeps_escape(WindowId::Camp));
        h.input.chars = text.chars().collect();
        h.frame(&state);
        h.input.chars.clear();
        h.input.keys = vec![end];
        h.frame(&state);
        h.input.keys.clear();
        h.frame(&state);
        h.ui.windows.automation.take_requests()
    };
    assert_eq!(
        typed(&mut h, "Empty Radius box", "35", vk::ENTER),
        knob("hunt.camp_empty", "35")
    );
    assert_eq!(
        typed(&mut h, "Loot Reach box", "900", vk::ENTER),
        knob("hunt.camp_loot", "30")
    );
    assert!(typed(&mut h, "Empty Radius box", "44", vk::ESCAPE).is_empty());
    assert!(h.ui.windows.is_open(WindowId::Camp));
    assert_eq!(
        typed(&mut h, "Fight Radius box", "0", vk::ENTER),
        knob("hunt.camp_fight", "0")
    );
    let knobs = &mut h.ui.windows.automation.view.knobs;
    knobs.insert("hunt.camp_fight", "0".to_owned());
    h.frame(&state);
    assert!(says(&h).contains("Monster Range"));
    let r = find(&h, "Fight Radius");
    click_rect(&mut h, &state, Rect::new(r.right() - 2.0, r.y, 1.0, r.h));
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        knob("hunt.camp_fight", "60")
    );
    assert_eq!(
        press(&mut h, &state, "fellows"),
        knob("hunt.camp_fellows", "no")
    );
}

#[test]
fn a_long_list_scrolls_inside_the_window() {
    let state = in_dungeon();
    let mut v = camping();
    v.spots = (1..=30)
        .map(|n| spot(&format!("L{n}"), &format!("L{n} learned"), n))
        .collect();
    let (mut h, _) = opened(ColourScheme::Horizon, &state, Some(v));
    assert!(!says(&h).contains("L30 learned"));
    let bottom = find(&h, "Loot Reach box");
    let r = find(&h, "spot L2");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.input.wheel = -40.0;
    h.frame(&state);
    h.input.wheel = 0.0;
    settle(&mut h, &state);
    assert!(says(&h).contains("L30 learned"), "{}", says(&h));
    let now = find(&h, "Loot Reach box");
    assert!((now.y - bottom.y).abs() < 0.5, "the window itself stays");
}

#[test]
fn the_window_says_what_it_needs_without_spots_or_a_dungeon() {
    let state = in_dungeon();
    let none = CampView {
        spots: Vec::new(),
        ..camping()
    };
    let (h, _) = opened(ColourScheme::Horizon, &state, Some(none));
    assert!(says(&h).contains("Mark This Spot"), "{}", says(&h));
    let state = in_world();
    let (mut h, _) = opened(ColourScheme::Horizon, &state, Some(CampView::default()));
    assert!(says(&h).contains("Camp works inside a dungeon."));
    assert!(press(&mut h, &state, "camp").is_empty());
}

#[test]
fn the_windows_words_follow_the_text_rules() {
    let state = in_dungeon();
    let (mut h, _) = opened(ColourScheme::Horizon, &state, Some(camping()));
    let mut all = h.ui.windows.camp.texts.clone();
    for name in [
        "camp",
        "mark",
        "spot M1",
        "spot L1",
        "forget M1",
        "forget L1",
        "Empty Radius",
        "Fight Radius",
        "Loot Reach",
        "fellows",
    ] {
        let r = find(&h, name);
        let (title, lines) = tip_at(&mut h, &state, r);
        all.push(title);
        all.extend(lines);
    }
    for t in &all {
        if let Some(why) = breaks_text_rules(t) {
            panic!("{t:?} breaks the text rules: {why}");
        }
    }
}

/// An instrument: the window camping, long, without spots and outdoors, and the dashboard with
/// its key lit, into `<PYREAL_UI_SHOTS>/camp-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_camp_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let mut long = camping();
    long.holding = false;
    long.status = "Walking to L3, 41 m.".into();
    for n in 3..=16 {
        let label = format!("L{n} learned ({} sightings, 2 spawn points)", 40 - n);
        long.spots.push(spot(&format!("L{n}"), &label, 12 * n));
    }
    long.spots[0].chosen = false;
    long.spots[4].chosen = true;
    let none = CampView {
        in_dungeon: true,
        landblock: 0x5756,
        status: "Off.".into(),
        map: true,
        path: camping().path,
        ..CampView::default()
    };
    for (scheme, name) in [
        (ColourScheme::Horizon, "horizon"),
        (ColourScheme::ThroneOfDestiny, "throne"),
    ] {
        for (what, view, state) in [
            ("holding", camping(), in_dungeon()),
            ("long", long.clone(), in_dungeon()),
            ("no-spots", none.clone(), in_dungeon()),
            ("outdoors", CampView::default(), in_world()),
        ] {
            let (mut h, art) = harness(scheme, &state, Some(view));
            if what == "long" {
                let knobs = &mut h.ui.windows.automation.view.knobs;
                knobs.insert("hunt.camp_fight", "0".to_owned());
            }
            h.ui.windows.open_by_name("rynthai");
            h.ui.windows.open_by_name("camp");
            h.move_to(0.0, 0.0);
            settle(&mut h, &state);
            crate::ui_shots::write(&dir.join(format!("camp-{name}-{what}.png")), &h, &art);
        }
    }
}
