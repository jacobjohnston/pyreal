//! The Navigation window, RynthAi's Navigation tab: it opens by name, lists the route open with
//! the step walked to next, asks for every edit in the route editor's terms, takes typed numbers
//! and names, greys what can't be done now with a reason, and follows the text rules. An
//! instrument draws it into a PNG file for a person to look at.

use std::sync::Arc;

use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::{vk, InputFrame};
use pyreal_horizon::ui::panels::automation::{AutomationRequest, CombatRequest, ReachAsk};
use pyreal_horizon::ui::panels::navigation::{
    NavAt, NavEnd, NavKind, NavNewStep, NavPicked, NavPointView, NavRequest, NavView,
};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::scheme::ColourScheme;
use pyreal_horizon::ui::HorizonUi;
use pyreal_plugin_api::BotFeature;

use super::common::{breaks_text_rules, click_rect, in_world};
use crate::Harness;

fn point(id: u64, kind: NavKind, label: &str, ns: f32, ew: f32) -> NavPointView {
    NavPointView {
        id,
        kind,
        label: label.into(),
        detail: format!("{ns:.2}N, {ew:.2}E"),
        at: Some((ns, ew)),
        ..NavPointView::default()
    }
}

/// A saved loop of five steps that Hunting a route follows, walking to step 2.
fn route() -> NavView {
    NavView {
        in_world: true,
        file: Some("Mayoi loop.nav".into()),
        name: "Mayoi loop".into(),
        routes: vec!["Mayoi loop.nav".into(), "Yaraq.nav".into()],
        end: NavEnd::Loop,
        points: vec![
            point(11, NavKind::Point, "Waypoint", 42.10, 33.60),
            point(12, NavKind::Point, "Waypoint", 42.14, 33.62),
            NavPointView {
                ms: 3000,
                detail: "3 seconds".into(),
                ..point(13, NavKind::Pause, "Wait", 42.14, 33.62)
            },
            NavPointView {
                text: "/vt nav load x".into(),
                detail: "/vt nav load x".into(),
                warn: Some("/vt is another bot's command: Hunting a route does not send it, and passes this step over.".into()),
                ..point(14, NavKind::Chat, "Chat", 42.14, 33.62)
            },
            NavPointView {
                heading: 90,
                power: 30,
                detail: "facing 90 degrees, 30 percent power".into(),
                ..point(15, NavKind::Jump, "Jump", 42.16, 33.58)
            },
        ],
        next: Some(1),
        hunts: true,
        here: Some((42.11, 33.61)),
        crumbs: vec![
            (42.09, 33.59, true),
            (42.10, 33.60, false),
            (42.11, 33.61, false),
        ],
        spacing_tenths: 50,
        reach_tenths: 20,
        recalls: vec![(48, "Lifestone Recall".into()), (2645, "Portal Recall".into())],
        ..NavView::default()
    }
}

fn harness_and_art() -> (Harness, Arc<Art>) {
    let scheme = ColourScheme::Horizon;
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let art = Arc::new(Art::new(Arc::new(pieces)).with_scheme(scheme.scheme()));
    let options = HorizonOptions {
        colour_scheme: scheme,
        rynthsuite: true,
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

/// The window open over `view`.
fn opened_with(state: &GameState, view: NavView) -> (Harness, Arc<Art>) {
    let (mut h, art) = harness_and_art();
    h.frame(state);
    h.ui.windows.navigation.set_view(view);
    h.ui.windows.open_by_name("navigation");
    for _ in 0..3 {
        h.frame(state);
    }
    let _ = h.ui.windows.automation.take_combat_requests();
    let _ = h.ui.windows.automation.take_requests();
    (h, art)
}

fn opened(view: NavView) -> (Harness, GameState) {
    let state = in_world();
    let (h, _) = opened_with(&state, view);
    (h, state)
}

fn find(h: &Harness, name: &str) -> Option<Rect> {
    h.ui.windows
        .navigation
        .controls
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
}

fn control(h: &Harness, name: &str) -> Rect {
    find(h, name).unwrap_or_else(|| {
        let all: Vec<&String> =
            h.ui.windows
                .navigation
                .controls
                .iter()
                .map(|(n, _)| n)
                .collect();
        panic!("no control {name:?} in {all:?}")
    })
}

fn click(h: &mut Harness, state: &GameState, name: &str) {
    let r = control(h, name);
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
    h.ui.windows.navigation.texts.iter().any(|t| t == text)
}

/// Clicks the box `name`, types `words` and presses Enter.
fn type_into(h: &mut Harness, state: &GameState, name: &str, words: &str) {
    click(h, state, name);
    h.input.chars = words.chars().collect();
    h.frame(state);
    h.input.keys.push(vk::ENTER);
    h.frame(state);
    h.frame(state);
}

#[test]
fn it_opens_by_name_and_says_so_without_a_character() {
    assert_eq!(
        WindowId::from_name("navigation"),
        Some(WindowId::Navigation)
    );
    assert_eq!(WindowId::from_name("routes"), Some(WindowId::Navigation));
    assert!(WindowId::ALL.contains(&WindowId::Navigation));
    // The client has no character's route to give it yet.
    let state = in_world();
    let (mut h, _) = harness_and_art();
    h.frame(&state);
    h.ui.windows.open_by_name("navigation");
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Navigation));
    assert!(shows(&h, "No character in the world."));
    assert!(find(&h, "start").is_none());
}

#[test]
fn the_route_open_is_listed_with_the_step_walked_to_next() {
    let (h, _) = opened(route());
    assert!(shows(&h, "2 NEXT"), "{:?}", h.ui.windows.navigation.texts);
    assert!(shows(&h, "Mayoi loop: 5 steps, a loop."));
    assert!(shows(&h, "Stopped."));
    for n in 1..=5 {
        assert!(find(&h, &format!("step {n}")).is_some(), "step {n}");
    }
    // The chat step the hunt passes over says so.
    assert!(shows(&h, "/vt nav load x (!)"));
}

#[test]
fn start_runs_the_route_and_is_greyed_with_a_reason_until_it_is_saved() {
    let (mut h, state) = opened(route());
    click(&mut h, &state, "start");
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        vec![AutomationRequest::Switch {
            feature: BotFeature::CombatRoute,
            on: true
        }]
    );
    let unsaved = NavView {
        file: None,
        name: "New route".into(),
        hunts: false,
        dirty: true,
        ..route()
    };
    let (mut h, state) = opened(unsaved);
    click(&mut h, &state, "start");
    assert!(h.ui.windows.automation.take_requests().is_empty());
    // Saving, renaming and deleting need a file; Save as names one.
    click(&mut h, &state, "save");
    click(&mut h, &state, "delete");
    assert!(asked(&mut h).is_empty());
    click(&mut h, &state, "save as");
    type_into(&mut h, &state, "route name", "Mayoi loop");
    assert_eq!(asked(&mut h), vec![NavRequest::SaveAs("Mayoi loop".into())]);
}

#[test]
fn new_steps_go_after_the_step_selected_or_before_it_or_at_the_end() {
    let (mut h, state) = opened(route());
    click(&mut h, &state, "add waypoint");
    assert_eq!(
        asked(&mut h),
        vec![NavRequest::Add(NavNewStep::Point, NavAt::End)]
    );
    click(&mut h, &state, "step 2");
    assert_eq!(h.ui.windows.navigation.selected, vec![12]);
    click(&mut h, &state, "add waypoint");
    click(&mut h, &state, "insert Before selected");
    click(&mut h, &state, "add jump");
    click(&mut h, &state, "insert At the end");
    click(&mut h, &state, "add checkpoint");
    assert_eq!(
        asked(&mut h),
        vec![
            NavRequest::Add(NavNewStep::Point, NavAt::After(12)),
            NavRequest::Add(NavNewStep::Jump, NavAt::Before(12)),
            NavRequest::Add(NavNewStep::Checkpoint, NavAt::End),
        ]
    );
    // A wait of the seconds typed, and a chat line typed.
    type_into(&mut h, &state, "new wait", "10");
    click(&mut h, &state, "add wait");
    click(&mut h, &state, "add chat");
    assert_eq!(
        asked(&mut h),
        vec![NavRequest::Add(NavNewStep::Pause(10_000), NavAt::End)],
        "no chat step without a line"
    );
    type_into(&mut h, &state, "new chat", "/say hello");
    click(&mut h, &state, "add chat");
    assert_eq!(
        asked(&mut h),
        vec![NavRequest::Add(
            NavNewStep::Chat("/say hello".into()),
            NavAt::End
        )]
    );
}

#[test]
fn a_portal_vendor_or_npc_step_needs_that_selected_in_the_game() {
    let (mut h, state) = opened(route());
    click(&mut h, &state, "add portal");
    click(&mut h, &state, "add vendor");
    click(&mut h, &state, "add at target");
    assert!(asked(&mut h).is_empty());
    let with_portal = NavView {
        picked: Some(NavPicked {
            name: "Portal to Yaraq".into(),
            portal: true,
            placed: true,
            ..NavPicked::default()
        }),
        ..route()
    };
    let (mut h, state) = opened(with_portal);
    click(&mut h, &state, "add portal");
    click(&mut h, &state, "add vendor");
    click(&mut h, &state, "add at target");
    assert_eq!(
        asked(&mut h),
        vec![
            NavRequest::Add(NavNewStep::Portal, NavAt::End),
            NavRequest::Add(NavNewStep::AtTarget, NavAt::End),
        ]
    );
}

#[test]
fn a_step_is_moved_copied_deleted_and_its_own_setting_typed() {
    let (mut h, state) = opened(route());
    click(&mut h, &state, "up 3");
    click(&mut h, &state, "down 1");
    click(&mut h, &state, "remove 4");
    assert_eq!(
        asked(&mut h),
        vec![
            NavRequest::Move(vec![13], -1),
            NavRequest::Move(vec![11], 1),
            NavRequest::Remove(vec![14]),
        ]
    );
    // The wait selected: its seconds typed.
    click(&mut h, &state, "step 3");
    type_into(&mut h, &state, "wait seconds", "7.5");
    assert_eq!(asked(&mut h), vec![NavRequest::Pause(13, 7500)]);
    // The jump: its facing and power typed, its walk pressed.
    click(&mut h, &state, "step 5");
    type_into(&mut h, &state, "jump facing", "180");
    type_into(&mut h, &state, "jump power", "250");
    click(&mut h, &state, "jump walk");
    assert_eq!(
        asked(&mut h),
        vec![
            NavRequest::Jump {
                id: 15,
                heading: 180,
                power: 30,
                shift: false
            },
            NavRequest::Jump {
                id: 15,
                heading: 90,
                power: 100,
                shift: false
            },
            NavRequest::Jump {
                id: 15,
                heading: 90,
                power: 30,
                shift: true
            },
        ]
    );
    // Two steps chosen with Ctrl, copied and deleted together.
    click(&mut h, &state, "step 1");
    h.input.ctrl = true;
    click(&mut h, &state, "step 2");
    h.input.ctrl = false;
    assert_eq!(h.ui.windows.navigation.selected, vec![11, 12]);
    click(&mut h, &state, "duplicate");
    click(&mut h, &state, "delete selected");
    assert_eq!(
        asked(&mut h),
        vec![
            NavRequest::Duplicate(vec![11, 12]),
            NavRequest::Remove(vec![11, 12]),
        ]
    );
    assert!(h.ui.windows.navigation.selected.is_empty());
}

#[test]
fn the_hunt_is_sent_to_a_step_from_the_list_and_its_menu() {
    let (mut h, state) = opened(route());
    click(&mut h, &state, "step 4");
    click(&mut h, &state, "go here next");
    click(&mut h, &state, "nearest");
    click(&mut h, &state, "restart");
    assert_eq!(
        asked(&mut h),
        vec![
            NavRequest::GoTo(14),
            NavRequest::Nearest,
            NavRequest::Restart
        ]
    );
    // The right-click menu.
    let r = control(&h, "step 5");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(&state);
    h.input.pressed[1] = true;
    h.frame(&state);
    h.frame(&state);
    click(&mut h, &state, "item Go here next");
    assert_eq!(asked(&mut h), vec![NavRequest::GoTo(15)]);
    // A route the hunt does not follow can't be steered from here.
    let (mut h, state) = opened(NavView {
        hunts: false,
        ..route()
    });
    click(&mut h, &state, "step 4");
    click(&mut h, &state, "go here next");
    click(&mut h, &state, "nearest");
    assert!(asked(&mut h).is_empty());
}

#[test]
fn the_routes_end_the_tools_and_the_numbers_are_asked_for() {
    let (mut h, state) = opened(route());
    click(&mut h, &state, "end Run once");
    click(&mut h, &state, "end Loop");
    click(&mut h, &state, "reverse");
    click(&mut h, &state, "tidy");
    click(&mut h, &state, "item Within 2 metres of a straight line");
    click(&mut h, &state, "clear");
    click(&mut h, &state, "clear yes");
    click(&mut h, &state, "trail back");
    click(&mut h, &state, "record");
    type_into(&mut h, &state, "spacing", "8");
    assert_eq!(
        asked(&mut h),
        vec![
            NavRequest::End(NavEnd::Once),
            NavRequest::Reverse,
            NavRequest::Tidy(20),
            NavRequest::Clear,
            NavRequest::TrailToRoute { back: true },
            NavRequest::Record(true),
            NavRequest::Spacing(80),
        ],
        "the loop it already is asks nothing"
    );
    type_into(&mut h, &state, "reach", "3.5");
    assert!(h
        .ui
        .windows
        .automation
        .take_combat_requests()
        .contains(&CombatRequest::Reach(ReachAsk::Nav(35))));
    // Undo and the dungeon's route wait for something to undo and a dungeon.
    click(&mut h, &state, "undo");
    click(&mut h, &state, "dungeon route");
    assert!(asked(&mut h).is_empty());
    // A route chosen from the list is opened.
    click(&mut h, &state, "routes");
    click(&mut h, &state, "item Yaraq");
    assert_eq!(asked(&mut h), vec![NavRequest::Open("Yaraq.nav".into())]);
}

#[test]
fn every_line_the_window_shows_follows_the_text_rules() {
    let (mut h, state) = opened(route());
    click(&mut h, &state, "step 5");
    let mut all = h.ui.windows.navigation.texts.clone();
    let (h2, _) = opened(NavView {
        file: None,
        hunts: false,
        recording: Some(4),
        said: Some("Recorded the portal Portal to Yaraq.".into()),
        ..route()
    });
    all.extend(h2.ui.windows.navigation.texts.clone());
    for t in &all {
        assert!(
            breaks_text_rules(t).is_none(),
            "{t:?}: {:?}",
            breaks_text_rules(t)
        );
    }
}

/// An instrument, not a check: draws the window into `<PYREAL_UI_SHOTS>/navigation.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_navigation_window_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = in_world();
    let mut view = route();
    // A longer loop round a hill, with a portal, a recall and the trail walked.
    let mut points = view.points.clone();
    for (k, (ns, ew)) in [
        (42.18, 33.55),
        (42.21, 33.50),
        (42.19, 33.45),
        (42.15, 33.44),
        (42.11, 33.48),
    ]
    .into_iter()
    .enumerate()
    {
        points.push(point(20 + k as u64, NavKind::Point, "Waypoint", ns, ew));
    }
    points.push(NavPointView {
        detail: "42.11N, 33.53E".into(),
        ..point(30, NavKind::Portal, "Portal: Portal to Yaraq", 42.11, 33.53)
    });
    points.push(NavPointView {
        spell: 48,
        detail: "Lifestone Recall".into(),
        at: None,
        ..point(31, NavKind::Recall, "Recall", 0.0, 0.0)
    });
    view.points = points;
    view.crumbs = (0..60)
        .map(|i| {
            let f = i as f32 / 60.0;
            (42.10 + f * 0.08, 33.60 - f * 0.12, i == 0)
        })
        .collect();
    view.next = Some(5);
    view.picked = Some(NavPicked {
        name: "Portal to Yaraq".into(),
        portal: true,
        placed: true,
        ..NavPicked::default()
    });
    view.said = Some("Added step 7: Waypoint.".into());
    let (mut h, art) = opened_with(&state, view);
    h.ui.windows.automation.view.features.insert(
        BotFeature::CombatRoute,
        pyreal_horizon::ui::panels::automation::FeatureView {
            on: true,
            ..Default::default()
        },
    );
    click(&mut h, &state, "step 5");
    h.move_to(0.0, 0.0);
    h.frame(&state);
    h.frame(&state);
    crate::ui_shots::write(&dir.join("navigation.png"), &h, &art);
}
