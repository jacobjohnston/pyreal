//! The Journal's Exploration tab: the markers found are read from the world's answer to
//! `/myquests` and from what a marker says when it is used, are kept per world and character, and
//! are never claimed without either; and only an End of Retail world has the tab.

use std::sync::Arc;

use pyreal_client_contract::UiRequest;
use pyreal_client_model::journal::JournalStore;
use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::ui::exploration::{file_name, MARKERS};
use pyreal_horizon::ui::game::{ChatLine, GameState};
use pyreal_horizon::ui::paint::Painter;
use pyreal_horizon::ui::panels::exploration_tab::{
    level_words, note, reward_line, rows, Shown, Sort,
};
use pyreal_horizon::ui::panels::map::{places_file, read_places};
use pyreal_horizon::ui::panels::{JournalTab, WindowId};
use pyreal_horizon::ui::travel::{Destination, NAVIGATE, NAVIGATION, NAVIGATION_SAYS};
use pyreal_plugin_api::BotFeature;
use pyreal_primitives::{EraId, ObjectId};

use crate::Harness;

const FOUND: &str = "You have discovered an Exploration Marker!";
const ALREADY: &str = "You discovered this marker already.";

/// The markers by name, as the tests speak of them.
pub fn marker(name: &str) -> usize {
    MARKERS
        .iter()
        .position(|m| m.name == name)
        .unwrap_or_else(|| panic!("no marker called {name}"))
}

/// A character in Holtburg on an End of Retail world that has not told its quests.
pub fn world() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ObjectId(0x5000_0001)),
        here: Some((42.1, 33.6)),
        coords: Some((42.1, 33.6)),
        ..GameState::default()
    }
}

/// `state` once its world answered `/myquests` with a stamp each of `stamps`, as servers write it.
pub fn told(mut state: GameState, stamps: &[(&str, u32, i32)]) -> GameState {
    let mut store = JournalStore::default();
    store.tick(100.0, 1_000_000);
    assert!(store.read_my_quests(
        "colosseum - 41 solves (999000)\"Colosseum\" -1 86400",
        100.0
    ));
    for (name, solves, most) in stamps {
        let line =
            format!("{name} - {solves} solves (999000)\"Exploration Markers found.\" {most} 0");
        assert!(store.read_my_quests(&line, 100.0), "{line}");
    }
    state.journal = store.view().clone();
    state
}

/// The character standing `off` metres east of marker `i`.
fn at_marker(mut state: GameState, i: usize, off: f32) -> GameState {
    let (x, y, z) = MARKERS[i].at;
    state.cell = Some(MARKERS[i].cell);
    state.local = Some((x + off, y, z));
    state.in_dungeon = MARKERS[i].way_in.is_some();
    state
}

fn says(mut state: GameState, lines: &[(u8, &str)]) -> GameState {
    state.new_chat = lines
        .iter()
        .map(|(ty, text)| ChatLine {
            chat_type: *ty,
            text: (*text).to_owned(),
            window: 0,
        })
        .collect();
    state
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pyreal-markers-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder of the test's own");
    dir
}

fn session(dir: Option<&std::path::Path>, state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.hud.settings_dir = dir.map(std::path::Path::to_path_buf);
    h.frame(state);
    h
}

fn found(h: &Harness) -> Vec<&'static str> {
    (0..MARKERS.len())
        .filter(|i| h.ui.windows.exploration.is_found(*i))
        .map(|i| MARKERS[i].name)
        .collect()
}

/// The tab on show, two frames in.
fn on_tab(h: &mut Harness, state: &GameState) {
    h.ui.windows.open(WindowId::Journal, 0.0);
    h.ui.windows.show_journal_tab(JournalTab::Exploration);
    h.frame(state);
    h.frame(state);
}

fn part(h: &Harness, name: &str) -> Option<Rect> {
    h.ui.windows
        .exploration_parts()
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
}

fn click(h: &mut Harness, state: &GameState, r: Rect) -> Vec<UiRequest> {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let mut out = h.frame(state).requests;
    h.press();
    out.extend(h.frame(state).requests);
    h.release();
    out.extend(h.frame(state).requests);
    out
}

/// The world's own list of what stands on its land has the markers of [`MARKERS`] that are
/// outdoors where the table puts them, and no others.
#[test]
fn the_table_has_the_markers_where_the_worlds_data_puts_them() {
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let read = |era| read_places(pieces.get(places_file(era)).expect("built in"));
    let stands: Vec<(f64, f64)> = read(EraId::Eor)
        .iter()
        .filter(|p| p.name == "Exploration Marker")
        .map(|p| (p.ns, p.ew))
        .collect();
    assert!(stands.len() >= 90, "{}", stands.len());
    let near = |a: (f64, f64), b: (f64, f64)| {
        pyreal_primitives::num::math::hypot(a.0 - b.0, a.1 - b.1) < 0.02
    };
    for at in &stands {
        let here = MARKERS.iter().filter(|m| near(m.place(), *at)).count();
        assert_eq!(here, 1, "one marker of the table at {at:?}");
    }
    let without: Vec<&str> = MARKERS
        .iter()
        .filter(|m| m.way_in.is_none() && !stands.iter().any(|at| near(m.place(), *at)))
        .map(|m| m.name)
        .collect();
    assert!(without.is_empty(), "{without:?}");
    for era in [EraId::Launch, EraId::Infiltration] {
        assert!(!read(era).iter().any(|p| p.name == "Exploration Marker"));
    }
    // Six titles, five markers each.
    for t in [
        "Mountain Climber",
        "Party-Goer",
        "Crater Crasher",
        "Spelunker",
        "Sky Diver",
        "Daredevil",
    ] {
        assert_eq!(
            MARKERS.iter().filter(|m| m.theme == Some(t)).count(),
            5,
            "{t}"
        );
    }
}

#[test]
fn only_an_end_of_retail_world_has_the_tab() {
    for (era, wire_1999, has) in [
        (EraId::Eor, false, true),
        (EraId::Infiltration, false, false),
        (EraId::Launch, false, false),
        (EraId::Launch, true, false),
    ] {
        let state = GameState {
            era_id: era,
            wire_1999,
            ..world()
        };
        let mut h = session(None, &state);
        on_tab(&mut h, &state);
        let shown = h.ui.windows.journal_page() == JournalTab::Exploration;
        assert_eq!(shown, has, "{era:?}");
    }
}

#[test]
fn the_worlds_stamps_mark_each_groups_markers_by_their_bits() {
    let state = told(
        world(),
        &[
            ("explorationmarkersfoundingroupa", 0b10_0000_0001, 1023),
            ("explorationmarkersfoundingroupj", 0b1000, 1023),
            ("explorationmarkersfound", 3, 100),
            ("foundseanthespeedy", 1, 1),
        ],
    );
    let h = session(None, &state);
    assert_eq!(
        found(&h),
        ["Holtburg", "Withered Atoll", "Aerbax's Platform"]
    );
    let e = &h.ui.windows.exploration;
    assert_eq!((e.found_count(), e.total, e.unknown()), (3, 3, 0));
    assert_eq!(note(e, &state), None);
    assert_eq!(
        reward_line(e),
        "Find 7 more markers to reach 10 and earn the next reward from Sean the Speedy."
    );
}

#[test]
fn nothing_is_found_before_the_world_says_so_and_the_tab_says_what_may_be_missing() {
    let state = world();
    let h = session(None, &state);
    let e = &h.ui.windows.exploration;
    assert!(found(&h).is_empty());
    assert!(note(e, &state).is_some_and(|n| n.contains("Earlier discoveries may be missing")));
    let mut refused = world();
    refused.journal = Arc::new(pyreal_client_contract::journal::JournalView {
        quests_refused: true,
        ..Default::default()
    })
    .as_ref()
    .clone();
    assert!(note(e, &refused).is_some_and(|n| n.contains("does not report past discoveries")));
    // A world that answered, for a character who never met Sean.
    let new = told(world(), &[]);
    let h = session(None, &new);
    let e = &h.ui.windows.exploration;
    assert!(note(e, &new).is_some_and(|n| n.starts_with("Speak to Sean the Speedy")));
}

#[test]
fn a_marker_used_is_found_where_the_character_stands() {
    let lines = [
        (0, FOUND),
        (0, "You have found a total of 1 of the Exploration Markers."),
    ];
    let i = marker("Tenkarrdun");
    let mut h = session(None, &world());
    h.frame(&says(at_marker(world(), i, 3.0), &lines));
    assert_eq!(found(&h), ["Tenkarrdun"]);
    assert_eq!(h.ui.windows.exploration.total, 1);
    // One used before is found too; two on one landblock are told apart by their height.
    let i = marker("Aerbax's Platform");
    h.frame(&says(at_marker(world(), i, 2.0), &[(0, ALREADY)]));
    assert_eq!(found(&h), ["Tenkarrdun", "Aerbax's Platform"]);
    // Egg Orchard's marker stands in each of its three dungeons.
    let i = marker("Egg Orchard");
    let mut east = at_marker(world(), i, 1.0);
    east.cell = Some(0x0064_010C);
    h.frame(&says(east, &[(0, FOUND)]));
    assert!(h.ui.windows.exploration.is_found(i));
}

#[test]
fn words_that_only_look_like_a_markers_find_nothing() {
    let i = marker("Holtburg");
    let mut h = session(None, &world());
    let said = format!("Trickster says, \"{FOUND}\"");
    h.frame(&says(
        at_marker(world(), i, 1.0),
        &[
            (2, FOUND),
            (0, &said),
            (
                0,
                "You examine the marker, but are unsure what to do with it.",
            ),
            (
                0,
                "You have found a total of 4 out of 5 Exploration Markers.",
            ),
        ],
    ));
    assert!(found(&h).is_empty());
    assert!(h.ui.windows.exploration.unlisted.is_empty());
    assert_eq!(h.ui.windows.exploration.total, 0);
}

#[test]
fn a_marker_the_table_does_not_have_is_listed_by_its_place_once() {
    let mut state = world();
    state.cell = Some(0xA9B4_0019);
    state.local = Some((84.0, 7.0, 94.0));
    let mut h = session(None, &state);
    let used = says(state.clone(), &[(0, FOUND)]);
    h.frame(&used);
    h.frame(&says(state, &[(0, ALREADY)]));
    let e = &h.ui.windows.exploration;
    assert!(found(&h).is_empty(), "no marker of the table is claimed");
    assert_eq!(e.unlisted.len(), 1);
    let rows = rows(e, Shown::Found, Sort::Nearest, None);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].found && rows[0].at.is_some());
}

#[test]
fn finds_are_kept_per_world_and_character_over_a_relog() {
    let dir = scratch("relog");
    let used = |s: &GameState, i| says(at_marker(s.clone(), i, 1.0), &[(0, FOUND)]);
    let (first, second) = (marker("Dryreach"), marker("Beach Fort"));
    let a = world();
    let mut h = session(Some(&dir), &a);
    h.frame(&used(&a, first));
    // Another character, then the first one's world by another address.
    let b = GameState {
        name: "Other".into(),
        player_id: Some(ObjectId(0x5000_0002)),
        ..world()
    };
    h.frame(&b);
    assert!(found(&h).is_empty());
    h.frame(&used(&b, second));
    assert_eq!(found(&h), ["Beach Fort"]);
    let elsewhere = GameState {
        address: "example.test:9000".into(),
        ..world()
    };
    h.frame(&elsewhere);
    assert!(found(&h).is_empty());
    // Pyreal started again.
    let h = session(Some(&dir), &a);
    assert_eq!(found(&h), ["Dryreach"]);
    let h = session(Some(&dir), &b);
    assert_eq!(found(&h), ["Beach Fort"]);
    // A new character of the same name starts with none.
    let again = GameState {
        player_id: Some(ObjectId(0x5000_0009)),
        ..world()
    };
    assert!(found(&session(Some(&dir), &again)).is_empty());
    assert!(dir.join(file_name(&a.address, &a.name)).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The places the world draws glowing: each marker found, one used in this session fresh, and none
/// but this character's, or out of the world.
#[test]
fn the_markers_this_character_has_found_are_awake() {
    let awake = |h: &Harness| -> Vec<(u32, bool)> {
        let places = h.ui.windows.exploration.awake();
        places.iter().map(|p| (p.cell, p.fresh)).collect()
    };
    let cell = |name: &str| MARKERS[marker(name)].cell;
    let (holtburg, dryreach) = (cell("Holtburg"), cell("Dryreach"));
    let mut h = session(None, &world());
    assert!(awake(&h).is_empty(), "none is known yet");
    // Found before, as the world's answer says; then one used now, and one found before unknown
    // to Pyreal used again.
    let state = told(world(), &[("explorationmarkersfoundingroupa", 1, 1023)]);
    h.frame(&state);
    assert_eq!(awake(&h), [(holtburg, false)]);
    let used = |name, line| says(at_marker(state.clone(), marker(name), 1.0), &[(0, line)]);
    h.frame(&used("Dryreach", FOUND));
    assert_eq!(awake(&h), [(holtburg, false), (dryreach, true)]);
    h.frame(&used("Egg Orchard", ALREADY));
    let orchards = [0x002B_010C, 0x0064_010C, 0x00C8_010C].map(|c| (c, true));
    assert_eq!(awake(&h)[2..], orchards);
    // One the table doesn't have is where the character stood.
    let mut off = state.clone();
    (off.cell, off.local) = (Some(0xA9B4_0019), Some((84.0, 7.0, 94.0)));
    h.frame(&says(off, &[(0, FOUND)]));
    assert_eq!(awake(&h).last(), Some(&(0xA9B4_0019, true)));
    let whole = awake(&h);
    // Out to the character list and in again; then in as another character.
    h.frame(&GameState {
        in_world: false,
        ..state.clone()
    });
    assert!(awake(&h).is_empty(), "nobody is in the world");
    h.frame(&state);
    assert_eq!(awake(&h), whole);
    let other = GameState {
        name: "Other".into(),
        player_id: Some(ObjectId(0x5000_0002)),
        ..world()
    };
    h.frame(&other);
    assert!(awake(&h).is_empty(), "another character found none");
}

#[test]
fn finds_kept_from_before_are_awake_and_not_fresh() {
    let dir = scratch("awake");
    let i = marker("Dryreach");
    let mut h = session(Some(&dir), &world());
    h.frame(&says(at_marker(world(), i, 1.0), &[(0, FOUND)]));
    let h = session(Some(&dir), &world());
    let awake: Vec<_> = h.ui.windows.exploration.awake().iter().collect();
    assert_eq!(awake.len(), 1);
    assert_eq!((awake[0].cell, awake[0].fresh), (MARKERS[i].cell, false));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_older_answer_keeps_a_find_made_since_and_a_new_one_is_the_worlds_word() {
    let group = "explorationmarkersfoundingroupa";
    let state = told(world(), &[(group, 1, 1023)]);
    let mut h = session(None, &state);
    let i = marker("Dryreach");
    h.frame(&says(at_marker(state.clone(), i, 1.0), &[(0, FOUND)]));
    // Out to the character list and in again with the same answer still held.
    h.frame(&GameState {
        in_world: false,
        ..state.clone()
    });
    h.frame(&state);
    assert_eq!(found(&h), ["Holtburg", "Dryreach"]);
    h.frame(&told(world(), &[(group, 0b11, 1023)]));
    assert_eq!(found(&h), ["Holtburg", "Olthoi North"]);
}

#[test]
fn a_reward_waits_until_sean_gives_it() {
    let state = told(
        world(),
        &[
            ("explorationmarkersfoundingroupa", 1023, 1023),
            ("explorationmarkersfound", 10, 100),
            ("foundseanthespeedy", 1, 1),
        ],
    );
    let mut h = session(None, &state);
    assert_eq!(
        reward_line(&h.ui.windows.exploration),
        "Claim a reward from Sean the Speedy in Holtburg."
    );
    let line = "Sean the Speedy tells you, \"Congratulations! You found your first 10 Exploration Markers! Let's see, I have your reward right here.\"";
    h.frame(&says(state, &[(3, line)]));
    assert_eq!(
        reward_line(&h.ui.windows.exploration),
        "Find 10 more markers to reach 20 and earn the next reward from Sean the Speedy."
    );
}

#[test]
fn a_find_the_world_counts_and_pyreal_cannot_place_is_said() {
    let state = told(
        world(),
        &[
            ("explorationmarkersfoundingroupa", 1, 1023),
            ("explorationmarkersfound", 3, 100),
        ],
    );
    let h = session(None, &state);
    assert_eq!(
        note(&h.ui.windows.exploration, &state).as_deref(),
        Some("The server reports 2 additional discoveries that Pyreal cannot match to markers.")
    );
}

#[test]
fn the_views_and_orders_list_what_they_say() {
    let state = told(world(), &[("explorationmarkersfoundingroupa", 1, 1023)]);
    let h = session(None, &state);
    let e = &h.ui.windows.exploration;
    let list = |shown, sort| rows(e, shown, sort, state.here);
    assert_eq!(list(Shown::All, Sort::Nearest).len(), 100);
    assert_eq!(list(Shown::NotFound, Sort::Nearest).len(), 99);
    assert_eq!(list(Shown::Found, Sort::Name)[0].name, "Holtburg");
    assert_eq!(list(Shown::All, Sort::Nearest)[0].name, "Holtburg");
    assert!(list(Shown::All, Sort::Nearest)
        .windows(2)
        .all(|w| w[0].metres <= w[1].metres));
    assert!(list(Shown::All, Sort::Name)
        .windows(2)
        .all(|w| w[0].name <= w[1].name));
    assert_eq!(
        list(Shown::All, Sort::Title)[0].theme,
        Some("Crater Crasher")
    );
    assert_eq!(list(Shown::All, Sort::Title)[99].theme, None);
    // The lowest level first, the nearest of the same level first, and the one with none last.
    let by_level = list(Shown::All, Sort::Level);
    assert!(by_level[..99].windows(2).all(|w| {
        w[0].level < w[1].level || (w[0].level == w[1].level && w[0].metres <= w[1].metres)
    }));
    assert_eq!(by_level[0].level, Some(8));
    assert_eq!(by_level[99].name, "Asheron's Castle");
}

/// Sort By opens a list of the four orders over the rows; a choice sorts by it and shuts the list,
/// and Escape or a press off it shuts it with the Journal still open and the order kept.
#[test]
fn sort_by_is_a_list_of_the_four_orders() {
    let state = world();
    let mut h = session(None, &state);
    on_tab(&mut h, &state);
    let listed = |h: &Harness| -> Vec<String> {
        let parts = h.ui.windows.exploration_parts().iter();
        let name = |n: &&(String, Rect)| MARKERS.iter().any(|m| m.name == n.0);
        parts.filter(name).map(|(n, _)| n.clone()).collect()
    };
    let expect = |h: &Harness, sort| -> Vec<&str> {
        let all = rows(&h.ui.windows.exploration, Shown::All, sort, state.here);
        all.iter().map(|r| r.name).collect()
    };
    // The `i`th order in the open list, whose rows are as tall as the box from 5 units under it.
    let k = h.ui.layout_scale(h.screen);
    let choice = |b: Rect, i: f32| {
        let row = b.h.max(24.0 * k);
        Rect::new(b.x, b.bottom() + 5.0 * k + i * row, b.w, row)
    };
    // It opens by level.
    let mut now = "Sorted by Level";
    for (i, (name, sort)) in [
        (0.0, ("Sorted by Nearest", Sort::Nearest)),
        (2.0, ("Sorted by Name", Sort::Name)),
        (3.0, ("Sorted by Title", Sort::Title)),
        (1.0, ("Sorted by Level", Sort::Level)),
    ] {
        let b = part(&h, now).expect("the box shows the order");
        click(&mut h, &state, b);
        assert!(h.ui.windows.keeps_escape(WindowId::Journal), "it is open");
        let asked = click(&mut h, &state, choice(b, i));
        assert_eq!(plans(&asked), 0, "nothing under the list is pressed");
        assert!(!h.ui.windows.keeps_escape(WindowId::Journal), "it is shut");
        assert!(part(&h, name).is_some(), "{name}");
        let (got, want) = (listed(&h), expect(&h, sort));
        assert!(got.len() > 5);
        assert_eq!(got, want[..got.len()], "{name}");
        now = name;
    }
    let b = part(&h, now).expect("the box");
    click(&mut h, &state, b);
    h.input.keys.push(pyreal_ui_kit::input::vk::ESCAPE);
    h.frame(&state);
    assert!(!h.ui.windows.keeps_escape(WindowId::Journal));
    assert!(h.ui.windows.is_open(WindowId::Journal));
    click(&mut h, &state, b);
    assert!(h.ui.windows.keeps_escape(WindowId::Journal));
    let row = part(&h, "Holtburg").expect("a row");
    let off = Rect::new(row.x, row.y, 40.0, row.h);
    click(&mut h, &state, off);
    assert!(!h.ui.windows.keeps_escape(WindowId::Journal));
    assert!(part(&h, now).is_some(), "the order is kept");
}

#[test]
fn not_found_navigate_and_show_on_map_act_on_their_row() {
    let state = told(world(), &[("explorationmarkersfoundingroupa", 1, 1023)]);
    let mut h = session(None, &state);
    on_tab(&mut h, &state);
    assert!(part(&h, "1 of 100 found").is_some());
    let r = part(&h, "Not Found").expect("the view's button");
    click(&mut h, &state, r);
    h.move_to(0.0, 0.0);
    h.frame(&state);
    assert!(
        part(&h, "Holtburg").is_none(),
        "the one found is not listed"
    );
    let listed = rows(
        &h.ui.windows.exploration,
        Shown::NotFound,
        Sort::Level,
        state.here,
    );
    let go = part(&h, "Navigate").expect("the first row's Navigate");
    let asked = click(&mut h, &state, go);
    let to = asked
        .iter()
        .find_map(|q| match q {
            UiRequest::TravelPlan { target, .. } => {
                Some(pyreal_horizon::ui::panels::map::spot(target))
            }
            _ => None,
        })
        .expect("a plan is asked");
    let (ns, ew) = listed[0].at.expect("on the map");
    assert!(
        (to.0 - ns).abs() < 0.01 && (to.1 - ew).abs() < 0.01,
        "{to:?}"
    );
    h.move_to(0.0, 0.0);
    h.frame(&state);
    let show = part(&h, "Show on Map").expect("the first row's Show on Map");
    click(&mut h, &state, show);
    assert!(h.ui.windows.is_open(WindowId::Map));
}

/// The journey to marker `i` under way, as the engine tells it from Start on, or ended.
pub fn journey(h: &mut Harness, i: usize, on: bool) {
    let (ns, ew) = MARKERS[i].place();
    let w = &mut h.ui.windows;
    w.navigate.journey = Some(Destination {
        name: MARKERS[i].name.to_owned(),
        ns,
        ew,
    });
    let view = &mut w.automation.view;
    view.features.entry(BotFeature::CombatRoute).or_default().on = on;
    view.combat.hunt.has_route = on;
    view.combat.hunt.to_waypoint = on;
}

/// What the row of the marker called `name` has for Navigate, and where.
fn go(h: &Harness, name: &str) -> (String, Rect) {
    let row = part(h, name).expect("the marker's row");
    h.ui.windows
        .exploration_parts()
        .iter()
        .find(|(n, r)| [NAVIGATE, NAVIGATION].contains(&n.as_str()) && row.contains(r.x, r.y))
        .cloned()
        .expect("the row's Navigate")
}

fn plans(asked: &[UiRequest]) -> usize {
    asked
        .iter()
        .filter(|q| matches!(q, UiRequest::TravelPlan { .. }))
        .count()
}

/// The row a journey leads to reads Navigation and shows the journey, asking for no plan; the other
/// rows read Navigate and plan a way; and it is Navigate again once the journey ends.
#[test]
fn only_the_row_a_journey_leads_to_reads_navigation() {
    let state = world();
    let mut h = session(None, &state);
    on_tab(&mut h, &state);
    let listed = rows(
        &h.ui.windows.exploration,
        Shown::All,
        Sort::Level,
        state.here,
    );
    let (to, beside) = (listed[0].name, listed[1].name);
    journey(&mut h, marker(to), true);
    h.frame(&state);
    let (label, on_the_way) = go(&h, to);
    assert_eq!(label, NAVIGATION);
    let (label, other) = go(&h, beside);
    assert_eq!(label, NAVIGATE);
    let labels = h.ui.windows.exploration_parts().iter();
    assert_eq!(labels.filter(|(n, _)| n == NAVIGATION).count(), 1);

    h.move_to(on_the_way.x + 10.0, on_the_way.y + 10.0);
    h.frame(&state);
    let says = (NAVIGATION.to_owned(), vec![NAVIGATION_SAYS.to_owned()]);
    assert_eq!(h.ui.windows.tip(), Some(&says));
    let asked = click(&mut h, &state, on_the_way);
    assert_eq!(plans(&asked), 0, "{asked:?}");
    assert!(h.ui.windows.is_open(WindowId::Navigation));
    h.ui.windows.close(WindowId::Navigation);
    h.frame(&state);
    let asked = click(&mut h, &state, other);
    assert_eq!(plans(&asked), 1, "{asked:?}");

    let mut h = session(None, &state);
    on_tab(&mut h, &state);
    journey(&mut h, marker(to), false);
    h.frame(&state);
    assert_eq!(go(&h, to).0, NAVIGATE);
}

/// Each marker has the level its surroundings' creatures ask for, a dungeon's by its own; a marker
/// with none near says so, and one the table does not have claims none.
#[test]
fn each_markers_row_has_a_level() {
    let state = world();
    let mut h = session(None, &state);
    let e = &h.ui.windows.exploration;
    let all = rows(e, Shown::All, Sort::Name, state.here);
    let words = |name: &str| {
        let row = all.iter().find(|r| r.name == name).expect("its row");
        level_words(row).expect("its level")
    };
    let says = |place: &str, n: u16| format!("Most creatures {place} are level {n} or lower.");
    assert_eq!(
        words("Holtburg"),
        ("8".to_owned(), says("near this marker", 8))
    );
    assert_eq!(
        words("The Pit"),
        ("100".to_owned(), says("in this dungeon", 100))
    );
    assert_eq!(
        words("Asheron's Castle"),
        (
            "-".to_owned(),
            "Few creatures live near this marker.".to_owned()
        )
    );
    assert_eq!(MARKERS.iter().filter(|m| m.level == 0).count(), 1);
    // No character is above level 275.
    assert!(MARKERS.iter().all(|m| m.level <= 275));
    let mut unlisted = all[0].clone();
    unlisted.level = None;
    assert_eq!(level_words(&unlisted), None);

    on_tab(&mut h, &state);
    let row = part(&h, "Holtburg").expect("the nearest marker's row");
    let level = part(&h, "Level 8").expect("its level");
    assert!(row.contains(level.x, level.y));
    h.move_to(level.x + 5.0, level.y + 5.0);
    h.frame(&state);
    let tip = ("Level".to_owned(), vec![says("near this marker", 8)]);
    assert_eq!(h.ui.windows.tip(), Some(&tip));
}

/// The two buttons of a row have no words of their own, so their tooltips name them.
#[test]
fn a_rows_buttons_are_named_by_their_tooltips() {
    let state = world();
    let mut h = session(None, &state);
    on_tab(&mut h, &state);
    for name in ["Show on Map", NAVIGATE] {
        let r = part(&h, name).expect("the first row's button");
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        h.frame(&state);
        let (title, says) = h.ui.windows.tip().expect("a tooltip");
        assert_eq!(title, name);
        assert_eq!(says.len(), 1);
    }
}

/// The Journal is as large as the Character window, and each of its seven tabs shows its whole
/// name, with timers waiting too.
#[test]
fn no_journal_tab_name_is_cut_at_any_scale() {
    use pyreal_horizon::ui::paint::TextStyle;
    assert_eq!(
        WindowId::Journal.geometry().0,
        WindowId::Character.geometry().0
    );
    let art = Art::new(Arc::new(pyreal_horizon::pieces::Pieces::built_in()));
    let state = world();
    for step in [1.0_f32, 1.5, 2.0] {
        let mut h = Harness::with_built_in_art();
        h.screen = (1920.0 * step, 1080.0 * step);
        h.ui.options.scale = Some(step);
        h.frame(&state);
        on_tab(&mut h, &state);
        let snap = h.input.nav.last.clone();
        let bar = snap.tabs_in(snap.layers.len()).expect("the tabs are noted");
        let mut list = DrawList::default();
        let p = Painter {
            list: &mut list,
            art: &art,
            scale: step,
            screen: h.screen,
            fade: 1.0,
        };
        let style = TextStyle::new(pyreal_horizon::art::Family::Body, 12.0, 0xFFFF_FFFF);
        let labels = [
            "Contracts",
            "Notebook",
            "Timers (888)",
            "Deaths",
            "Sense",
            "Spawns",
            "Exploration",
        ];
        // A tab takes its name, its mark's 20 units and 34 more, at least 70, and stands 4 over
        // the one before; the row cuts names only when it is too narrow for them all.
        let need: f32 = labels
            .iter()
            .map(|l| (p.measure(&style, l) + 54.0 * step).max(70.0 * step) - 4.0 * step)
            .sum::<f32>()
            + 4.0 * step;
        assert!(need <= bar.w, "the tabs need {need} of {} at {step}", bar.w);
    }
}

/// Nothing the tab draws at its top, its foot or in a row overlaps or leaves the window.
#[test]
fn nothing_on_the_tab_overlaps_at_any_scale() {
    let screens = [
        ((1440.0, 810.0), None),
        ((1920.0, 1080.0), Some(1.0)),
        ((2560.0, 1440.0), Some(1.5)),
        ((4320.0, 2700.0), Some(3.0)),
    ];
    let state = world();
    for (screen, scale) in screens {
        let mut h = Harness::with_built_in_art();
        h.ui = pyreal_horizon::ui::HorizonUi::new(
            Arc::new(Art::new(Arc::new(
                pyreal_horizon::pieces::Pieces::built_in(),
            ))),
            pyreal_horizon::options::HorizonOptions {
                scale,
                ..Default::default()
            },
        );
        h.screen = screen;
        h.frame(&state);
        journey(&mut h, marker("Holtburg"), true);
        on_tab(&mut h, &state);
        assert!(
            part(&h, NAVIGATION).is_some(),
            "the row travelled to is shown"
        );
        let k = h.ui.layout_scale(screen);
        let (_, window) =
            h.ui.windows
                .rects(k)
                .into_iter()
                .find(|(w, _)| *w == WindowId::Journal)
                .expect("the Journal is open");
        // A row's own rect holds its buttons, and the count's line the reward's words.
        let is_row = |n: &str| MARKERS.iter().any(|m| m.name == n) || n.ends_with(" found");
        let parts: Vec<_> =
            h.ui.windows
                .exploration_parts()
                .iter()
                .filter(|(n, _)| !is_row(n))
                .collect();
        assert!(parts.len() > 20);
        for (i, (a, ra)) in parts.iter().enumerate() {
            assert!(
                ra.x >= window.x && ra.right() <= window.right() && ra.bottom() <= window.bottom(),
                "{a} {ra:?} outside {window:?} at {screen:?}"
            );
            for (b, rb) in &parts[i + 1..] {
                let apart = ra.right() <= rb.x
                    || rb.right() <= ra.x
                    || ra.bottom() <= rb.y
                    || rb.bottom() <= ra.y;
                assert!(apart, "{a} {ra:?} over {b} {rb:?} at {screen:?}");
            }
        }
    }
}
