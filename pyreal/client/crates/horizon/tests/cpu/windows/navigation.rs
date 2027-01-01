//! The Navigation window, RynthAi's Navigation tab in RynthSuite's flat look: it opens by name,
//! follows the dashboard's Size, has the approved controls and no others, lists the route open
//! with the step walked to next, asks for every edit in the route editor's terms through its keys
//! and its Start, Route, Add Step and right-click menus, takes typed numbers and names, greys what
//! can't be done now with a reason, and follows the text rules. An instrument draws it into PNG
//! files for a person to look at.

use std::sync::Arc;

use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::{vk, InputFrame};
use pyreal_horizon::ui::panels::automation::{AutomationRequest, CombatRequest, FeatureView};
use pyreal_horizon::ui::panels::navigation::{
    map_metres, MapSpot, NavAt, NavEnd, NavKind, NavNewStep, NavPicked, NavPointView, NavRequest,
    NavView,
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
                warn: Some(
                    "Pyreal processes the /vt command locally when the route reaches this step."
                        .into(),
                ),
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
        recalls: vec![
            (48, "Lifestone Recall".into()),
            (2645, "Portal Recall".into()),
        ],
        ..NavView::default()
    }
}

fn harness_and_art() -> (Harness, Arc<Art>) {
    harness_in(ColourScheme::Horizon)
}

fn harness_in(scheme: ColourScheme) -> (Harness, Arc<Art>) {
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

/// Opens the menu `key` and clicks its line `item`.
fn pick(h: &mut Harness, state: &GameState, key: &str, item: &str) {
    click(h, state, key);
    click(h, state, &format!("item {item}"));
}

/// The route switched on or off since the last call; Start's own ask turns it on.
fn switched(h: &mut Harness) -> Vec<bool> {
    h.ui.windows
        .automation
        .take_requests()
        .into_iter()
        .filter_map(|r| match r {
            AutomationRequest::Switch {
                feature: BotFeature::CombatRoute,
                on,
            } => Some(on),
            AutomationRequest::NavStart => Some(true),
            _ => None,
        })
        .collect()
}

/// The route running.
fn running(h: &mut Harness, state: &GameState) {
    h.ui.windows.automation.view.features.insert(
        BotFeature::CombatRoute,
        FeatureView {
            on: true,
            ..Default::default()
        },
    );
    h.frame(state);
    h.frame(state);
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
fn it_follows_the_dashboards_size() {
    let (mut h, state) = opened(route());
    let size = |h: &Harness| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Navigation)
            .map(|(_, r)| (r.w, r.h))
            .expect("open")
    };
    let (w, ht) = size(&h);
    let key = control(&h, "save");
    h.ui.windows.rynthai.state.prefs.size = 150;
    h.frame(&state);
    h.frame(&state);
    let (w2, h2) = size(&h);
    assert!(
        (w2 - w * 1.5).abs() < 1.0 && (h2 - ht * 1.5).abs() < 1.0,
        "{w}x{ht} to {w2}x{h2}"
    );
    let key2 = control(&h, "save");
    assert!((key2.w - key.w * 1.5).abs() < 1.0, "{key:?} to {key2:?}");
}

#[test]
fn the_window_has_the_approved_controls_and_no_others() {
    let (mut h, state) = opened(route());
    let names = |h: &Harness| -> Vec<String> {
        let mut n: Vec<String> =
            h.ui.windows
                .navigation
                .controls
                .iter()
                .map(|(n, _)| n.clone())
                .filter(|n| !["close", "pop out"].contains(&n.as_str()))
                .collect();
        n.sort();
        n.dedup();
        n
    };
    let mut want: Vec<String> = [
        "start",
        "start menu",
        "routes",
        "save",
        "route",
        "end Once",
        "end Loop",
        "end There and back",
        "undo",
        "map",
        "zoom in",
        "zoom out",
        "world",
        "here",
        "add waypoint",
        "add step",
        "record",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .chain((1..=5).map(|n| format!("step {n}")))
    .collect();
    want.sort();
    assert_eq!(names(&h), want);
    // A jump selected: its row's keys, its fields and the step bar's keys.
    click(&mut h, &state, "step 5");
    let mut more: Vec<String> = [
        "row up",
        "row down",
        "row delete",
        "jump facing",
        "jump power",
        "jump walk",
        "jump mine",
        "jump try",
        "go here next",
        "move up",
        "move down",
        "duplicate",
        "delete selected",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    more.extend(want);
    more.sort();
    assert_eq!(names(&h), more);
    // Gone, or moved to the RynthAi Settings window.
    for gone in [
        "nearest",
        "restart",
        "new",
        "save as",
        "rename",
        "delete",
        "reverse",
        "tidy",
        "clear",
        "breadcrumbs",
        "clear trail",
        "trail to route",
        "trail back",
        "dungeon route",
        "reach",
        "spacing",
        "route in the world",
        "insert After selected",
        "add checkpoint",
        "new wait",
        "new chat",
        "new recall",
    ] {
        assert!(find(&h, gone).is_none(), "{gone}");
    }
}

#[test]
fn the_route_open_is_listed_with_the_step_walked_to_next() {
    let (mut h, state) = opened(route());
    assert!(
        shows(&h, "5 steps, a loop."),
        "{:?}",
        h.ui.windows.navigation.texts
    );
    assert!(shows(&h, "Stopped"));
    assert!(shows(&h, "Mayoi loop"));
    for n in 1..=5 {
        assert!(find(&h, &format!("step {n}")).is_some(), "step {n}");
    }
    // The chat step the hunt passes over says so.
    assert!(shows(&h, "/vt nav load x (!)"));
    // Running, it says which step it walks to, in figures, and where that is.
    running(&mut h, &state);
    assert!(shows(&h, "Running"));
    assert!(shows(&h, "STEP 2 / 5"));
    assert!(shows(&h, "Walking to 42.14N, 33.62E"));
}

#[test]
fn start_runs_the_route_and_is_greyed_with_a_reason_until_it_is_saved() {
    let (mut h, state) = opened(route());
    click(&mut h, &state, "start");
    assert_eq!(switched(&mut h), [true]);
    let unsaved = NavView {
        file: None,
        name: "New route".into(),
        hunts: false,
        dirty: true,
        ..route()
    };
    let (mut h, state) = opened(unsaved);
    click(&mut h, &state, "start");
    assert!(switched(&mut h).is_empty());
    // Saving, renaming and deleting need a file; Save as names one.
    click(&mut h, &state, "save");
    pick(&mut h, &state, "route", "Rename\u{2026}");
    click(&mut h, &state, "item Delete route file\u{2026}");
    assert!(asked(&mut h).is_empty());
    assert!(find(&h, "route name").is_none());
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    pick(&mut h, &state, "route", "Save as\u{2026}");
    type_into(&mut h, &state, "route name", "Mayoi hill");
    assert_eq!(asked(&mut h), vec![NavRequest::SaveAs("Mayoi hill".into())]);
}

#[test]
fn new_steps_go_after_the_step_selected_or_at_the_end() {
    let (mut h, state) = opened(route());
    assert!(shows(&h, "New steps go at the end."));
    click(&mut h, &state, "add waypoint");
    assert_eq!(
        asked(&mut h),
        vec![NavRequest::Add(NavNewStep::Point, NavAt::End)]
    );
    click(&mut h, &state, "step 2");
    assert_eq!(h.ui.windows.navigation.selected, vec![12]);
    assert!(shows(&h, "New steps go after step 2."));
    click(&mut h, &state, "add waypoint");
    pick(&mut h, &state, "add step", "Jump here");
    pick(&mut h, &state, "add step", "Checkpoint here");
    assert_eq!(
        asked(&mut h),
        vec![
            NavRequest::Add(NavNewStep::Point, NavAt::After(12)),
            NavRequest::Add(NavNewStep::Jump, NavAt::After(12)),
            NavRequest::Add(NavNewStep::Checkpoint, NavAt::After(12)),
        ]
    );
    // Clicked again, the step is let go and new steps go at the end.
    click(&mut h, &state, "step 2");
    assert!(h.ui.windows.navigation.selected.is_empty());
    // A wait, a chat line and a recall are added with a default, set after in the step bar.
    pick(&mut h, &state, "add step", "Wait");
    pick(&mut h, &state, "add step", "Chat line");
    pick(&mut h, &state, "add step", "Recall");
    assert_eq!(
        asked(&mut h),
        vec![
            NavRequest::Add(NavNewStep::Pause(3000), NavAt::End),
            NavRequest::Add(NavNewStep::Chat(String::new()), NavAt::End),
            NavRequest::Add(NavNewStep::Recall(48), NavAt::End),
        ]
    );
    // The step added comes selected, for its value to be set.
    let mut view = route();
    view.points.push(NavPointView {
        ms: 3000,
        detail: "3 seconds".into(),
        ..point(40, NavKind::Pause, "Wait", 42.14, 33.62)
    });
    h.ui.windows.navigation.set_view(view);
    h.frame(&state);
    assert_eq!(h.ui.windows.navigation.selected, vec![40]);
    assert!(shows(&h, "Step 6 \u{b7} Wait"));
    type_into(&mut h, &state, "wait seconds", "10");
    assert_eq!(asked(&mut h), vec![NavRequest::Pause(40, 10_000)]);
}

#[test]
fn a_portal_vendor_or_npc_step_needs_that_selected_in_the_game() {
    let (mut h, state) = opened(route());
    pick(&mut h, &state, "add step", "Use the selected portal");
    click(&mut h, &state, "item Visit the selected vendor");
    click(&mut h, &state, "item Waypoint at my target");
    assert!(asked(&mut h).is_empty());
    let with_portal = NavView {
        picked: Some(NavPicked {
            name: "Portal to Yaraq".into(),
            portal: true,
            placed: true,
            player: false,
            ..NavPicked::default()
        }),
        ..route()
    };
    let (mut h, state) = opened(with_portal);
    pick(&mut h, &state, "add step", "Use the selected portal");
    pick(&mut h, &state, "add step", "Visit the selected vendor");
    click(&mut h, &state, "item Waypoint at my target");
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
    // The selected row's own keys.
    click(&mut h, &state, "step 3");
    click(&mut h, &state, "row up");
    click(&mut h, &state, "row down");
    click(&mut h, &state, "row delete");
    assert_eq!(
        asked(&mut h),
        vec![
            NavRequest::Move(vec![13], -1),
            NavRequest::Move(vec![13], 1),
            NavRequest::Remove(vec![13]),
        ]
    );
    assert!(h.ui.windows.navigation.selected.is_empty());
    // The first step goes no higher.
    click(&mut h, &state, "step 1");
    click(&mut h, &state, "row up");
    assert!(asked(&mut h).is_empty());
    // The wait selected: its seconds typed.
    click(&mut h, &state, "step 3");
    type_into(&mut h, &state, "wait seconds", "7.5");
    assert_eq!(asked(&mut h), vec![NavRequest::Pause(13, 7500)]);
    // The chat line typed.
    click(&mut h, &state, "step 4");
    type_into(&mut h, &state, "chat line", "/say hi");
    assert_eq!(asked(&mut h), vec![NavRequest::Chat(14, "/say hi".into())]);
    // The jump: its facing and power typed, its walk ticked.
    click(&mut h, &state, "step 5");
    assert!(shows(&h, "Step 5 \u{b7} Jump"));
    type_into(&mut h, &state, "jump facing", "180");
    type_into(&mut h, &state, "jump power", "250");
    click(&mut h, &state, "jump walk");
    click(&mut h, &state, "jump mine");
    click(&mut h, &state, "jump try");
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
            NavRequest::JumpMine(15),
            NavRequest::TryJump(15),
        ]
    );
    // Two steps chosen with Ctrl, moved, copied and deleted together from the step bar.
    click(&mut h, &state, "step 1");
    h.input.ctrl = true;
    click(&mut h, &state, "step 2");
    h.input.ctrl = false;
    assert_eq!(h.ui.windows.navigation.selected, vec![11, 12]);
    assert!(shows(&h, "2 steps selected"));
    click(&mut h, &state, "move down");
    click(&mut h, &state, "duplicate");
    click(&mut h, &state, "delete selected");
    assert_eq!(
        asked(&mut h),
        vec![
            NavRequest::Move(vec![11, 12], 1),
            NavRequest::Duplicate(vec![11, 12]),
            NavRequest::Remove(vec![11, 12]),
        ]
    );
    assert!(h.ui.windows.navigation.selected.is_empty());
}

#[test]
fn delete_and_ctrl_z_act_on_the_step_list_only_while_it_has_the_focus() {
    const Z: usize = 0x5A;
    let mut view = route();
    view.can_undo = true;
    let (mut h, state) = opened(view);
    // Pressed in the list: Delete removes the selected steps, Ctrl+Z undoes.
    click(&mut h, &state, "step 2");
    h.input.keys.push(vk::DELETE);
    h.frame(&state);
    assert_eq!(asked(&mut h), vec![NavRequest::Remove(vec![12])]);
    assert!(h.ui.windows.navigation.selected.is_empty());
    h.input.ctrl = true;
    h.input.keys.push(Z);
    h.frame(&state);
    h.input.ctrl = false;
    assert_eq!(asked(&mut h), vec![NavRequest::Undo]);
    // A box with the keyboard keeps Delete for itself.
    click(&mut h, &state, "step 3");
    click(&mut h, &state, "wait seconds");
    assert!(h.ui.windows.navigation.typing());
    h.input.keys.push(vk::DELETE);
    h.frame(&state);
    h.frame(&state);
    assert!(asked(&mut h).is_empty());
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    h.frame(&state);
    // A press outside the list takes them away from it.
    click(&mut h, &state, "step 1");
    click_rect(&mut h, &state, Rect::new(2.0, 2.0, 4.0, 4.0));
    h.input.keys.push(vk::DELETE);
    h.frame(&state);
    h.input.ctrl = true;
    h.input.keys.push(Z);
    h.frame(&state);
    h.input.ctrl = false;
    assert!(asked(&mut h).is_empty());
}

/// Whether `key` going down is forwarded on to the game by the runtime over `h`'s interface.
fn forwarded(h: &mut Harness, key: usize) -> bool {
    use pyreal_input::host::HostEvent;
    use pyreal_input::keys::Key;
    let mut front = pyreal_horizon::runtime::HorizonFrontEnd::new(
        Arc::new(Art::empty()),
        HorizonOptions::default(),
        None,
    );
    std::mem::swap(&mut front.ui, &mut h.ui);
    let down = HostEvent::KeyboardInput {
        key: Key::new(key, 0),
        pressed: true,
        text: None,
    };
    let forward = front.host_event(&down, 0).forward;
    std::mem::swap(&mut front.ui, &mut h.ui);
    forward
}

#[test]
fn the_step_list_with_the_keyboard_keeps_its_own_keys_and_the_rest_reach_the_game() {
    const W: usize = 0x57;
    let (mut h, state) = opened(route());
    assert!(forwarded(&mut h, vk::DELETE) && forwarded(&mut h, W));
    click(&mut h, &state, "step 2");
    assert!(h.ui.windows.navigation.has_keys());
    assert!(
        !forwarded(&mut h, vk::DELETE),
        "Delete is the list's, not the spell bar's"
    );
    assert!(!forwarded(&mut h, vk::BACK));
    assert!(forwarded(&mut h, W), "W still walks");
    assert!(forwarded(&mut h, vk::ENTER), "Enter still opens the chat");
    assert!(!h.ui.hud.other_text_focus, "the HUD's keys still answer");
    // A press outside the list gives Delete back to the game.
    click_rect(&mut h, &state, Rect::new(2.0, 2.0, 4.0, 4.0));
    assert!(forwarded(&mut h, vk::DELETE));
}

#[test]
fn a_popped_out_step_list_with_the_keyboard_takes_delete_typed_there() {
    use super::popout::{hosted_frame, pane, pane_events, pane_press, popped};
    use pyreal_client_contract::window::PopoutEvent;
    let id = WindowId::Navigation;
    let (mut h, state) = opened(route());
    h.ui.popouts_offered = true;
    h.ui.options.allow_popouts = true;
    h.frame(&state);
    popped(&mut h, &state, id);
    pane_events(&mut h, &state, id, &[PopoutEvent::Focused]);
    assert!(
        h.ui.panes.takes_key(vk::DELETE, false).is_none(),
        "the game's until the list is pressed"
    );
    let step = control(&h, "step 2");
    pane_press(&mut h, &state, id, step);
    assert!(pane(&mut h, id).step_list);
    assert!(h.ui.panes.takes_key(0x57, false).is_none(), "W walks");
    let to = h.ui.panes.takes_key(vk::DELETE, false).expect("the list's");
    to.input.keys.push(vk::DELETE);
    hosted_frame(&mut h, &state);
    assert_eq!(asked(&mut h), vec![NavRequest::Remove(vec![12])]);
}

/// Start asks for RynthSuite's run with the route open followed, also for a saved route the hunt
/// doesn't follow yet; Stop turns Hunting a route off alone.
#[test]
fn start_asks_for_the_route_open_and_the_run_and_stop_turns_the_route_off() {
    let (mut h, state) = opened(NavView {
        hunts: false,
        ..route()
    });
    click(&mut h, &state, "start");
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [AutomationRequest::NavStart]
    );
    running(&mut h, &state);
    click(&mut h, &state, "stop");
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [AutomationRequest::Switch {
            feature: BotFeature::CombatRoute,
            on: false
        }]
    );
}

/// Follow is on Start's menu, with a route that can't be started too, and Stop ends it.
#[test]
fn follow_is_chosen_from_starts_menu_and_stop_ends_it() {
    let bren = |player: bool| NavView {
        file: None,
        hunts: false,
        points: Vec::new(),
        picked: Some(NavPicked {
            name: "Bren".into(),
            portal: false,
            vendor: false,
            person: !player,
            placed: true,
            player,
        }),
        ..route()
    };
    let (mut h, state) = opened(bren(true));
    pick(&mut h, &state, "start menu", "Follow the fellowship leader");
    assert_eq!(asked(&mut h), vec![NavRequest::Follow(None)]);
    pick(&mut h, &state, "start menu", "Follow Bren");
    assert_eq!(asked(&mut h), vec![NavRequest::Follow(Some("Bren".into()))]);
    assert!(switched(&mut h).is_empty(), "no route is started");
    // Following, the key stops it, and leaves a route that isn't on alone.
    let (mut h, state) = opened(NavView {
        following: Some("Following Bren, 12 meters behind.".into()),
        ..bren(true)
    });
    click(&mut h, &state, "stop");
    assert_eq!(asked(&mut h), vec![NavRequest::FollowOff]);
    assert!(switched(&mut h).is_empty());
    // A townsperson is not followed from here.
    let (mut h, state) = opened(bren(false));
    pick(&mut h, &state, "start menu", "Follow the selected player");
    assert!(asked(&mut h).is_empty());
}

#[test]
fn the_hunt_is_started_or_sent_to_a_step_from_start_the_list_and_its_menu() {
    let (mut h, state) = opened(route());
    // Start's menu starts the route from where it says.
    pick(&mut h, &state, "start menu", "Start from step 1");
    assert_eq!(asked(&mut h), vec![NavRequest::Restart]);
    assert_eq!(switched(&mut h), [true]);
    pick(&mut h, &state, "start menu", "Start from the nearest step");
    assert_eq!(asked(&mut h), vec![NavRequest::Nearest]);
    assert_eq!(switched(&mut h), [true]);
    // The selected step needs one selected.
    pick(&mut h, &state, "start menu", "Start from the selected step");
    assert!(asked(&mut h).is_empty() && switched(&mut h).is_empty());
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    click(&mut h, &state, "step 4");
    pick(&mut h, &state, "start menu", "Start from the selected step");
    assert_eq!(asked(&mut h), vec![NavRequest::GoTo(14)]);
    assert_eq!(switched(&mut h), [true]);
    // Running, the menu goes to a step and the key stops it.
    running(&mut h, &state);
    pick(&mut h, &state, "stop menu", "Go to step 1");
    click(&mut h, &state, "go here next");
    assert_eq!(
        asked(&mut h),
        vec![NavRequest::Restart, NavRequest::GoTo(14)]
    );
    assert!(switched(&mut h).is_empty());
    click(&mut h, &state, "stop");
    assert_eq!(switched(&mut h), [false]);
    // The right-click menu.
    let r = control(&h, "step 5");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(&state);
    h.input.pressed[1] = true;
    h.frame(&state);
    h.frame(&state);
    click(&mut h, &state, "item Go here next");
    assert_eq!(asked(&mut h), vec![NavRequest::GoTo(15)]);
    // A saved route the hunt does not follow can't be steered from here, and Start follows it.
    let (mut h, state) = opened(NavView {
        hunts: false,
        ..route()
    });
    click(&mut h, &state, "step 4");
    click(&mut h, &state, "go here next");
    assert!(asked(&mut h).is_empty());
    pick(&mut h, &state, "start menu", "Start from the nearest step");
    assert_eq!(asked(&mut h), vec![NavRequest::Nearest]);
    assert_eq!(switched(&mut h), [true]);
    // Unsaved, Start and the menu's starts are greyed with the reason.
    let (mut h, state) = opened(NavView {
        file: None,
        hunts: false,
        dirty: true,
        ..route()
    });
    pick(&mut h, &state, "start menu", "Start from the nearest step");
    assert!(asked(&mut h).is_empty() && switched(&mut h).is_empty());
}

#[test]
fn the_routes_end_and_the_route_menu_are_asked_for() {
    let (mut h, state) = opened(route());
    click(&mut h, &state, "end Once");
    click(&mut h, &state, "end Loop");
    pick(&mut h, &state, "route", "Reverse");
    pick(&mut h, &state, "route", "Simplify\u{2026}");
    click(&mut h, &state, "item Within 2 meters of the line");
    pick(&mut h, &state, "route", "Clear all steps\u{2026}");
    assert!(shows(
        &h,
        "Clear every step of Mayoi loop? Undo puts them back."
    ));
    click(&mut h, &state, "clear yes");
    pick(&mut h, &state, "route", "New Route from Reversed Trail");
    pick(&mut h, &state, "route", "Clear my trail");
    pick(&mut h, &state, "route", "New route");
    click(&mut h, &state, "record");
    assert_eq!(
        asked(&mut h),
        vec![
            NavRequest::End(NavEnd::Once),
            NavRequest::Reverse,
            NavRequest::Tidy(20),
            NavRequest::Clear,
            NavRequest::TrailToRoute { back: true },
            NavRequest::ClearCrumbs,
            NavRequest::New,
            NavRequest::Record(true),
        ],
        "the loop it already is asks nothing"
    );
    // Undo and the dungeon's route wait for something to undo and a dungeon.
    click(&mut h, &state, "undo");
    pick(&mut h, &state, "route", "New from the dungeon patrol");
    assert!(asked(&mut h).is_empty());
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    // A route chosen from the list is opened.
    pick(&mut h, &state, "routes", "Yaraq");
    assert_eq!(asked(&mut h), vec![NavRequest::Open("Yaraq.nav".into())]);
}

#[test]
fn save_as_over_another_route_and_delete_ask_before_they_write() {
    let (mut h, state) = opened(route());
    pick(&mut h, &state, "route", "Save as\u{2026}");
    type_into(&mut h, &state, "route name", "Yaraq");
    assert!(asked(&mut h).is_empty());
    assert!(shows(&h, "Replace the route Yaraq? Its old copy is kept."));
    click(&mut h, &state, "replace no");
    assert!(asked(&mut h).is_empty());
    pick(&mut h, &state, "route", "Save as\u{2026}");
    type_into(&mut h, &state, "route name", "Yaraq");
    click(&mut h, &state, "replace yes");
    assert_eq!(
        asked(&mut h),
        vec![NavRequest::SaveOver("Yaraq.nav".into())]
    );
    pick(&mut h, &state, "route", "Delete route file\u{2026}");
    click(&mut h, &state, "delete no");
    assert!(asked(&mut h).is_empty());
    pick(&mut h, &state, "route", "Delete route file\u{2026}");
    click(&mut h, &state, "delete yes");
    assert_eq!(
        asked(&mut h),
        vec![NavRequest::Delete("Mayoi loop.nav".into())]
    );
    pick(&mut h, &state, "route", "Rename\u{2026}");
    type_into(&mut h, &state, "route name", "Mayoi ridge");
    assert_eq!(
        asked(&mut h),
        vec![NavRequest::Rename("Mayoi ridge".into())]
    );
}

#[test]
fn every_line_the_window_shows_follows_the_text_rules() {
    let (mut h, state) = opened(route());
    let mut all = Vec::new();
    for menu in ["start menu", "route", "add step"] {
        click(&mut h, &state, menu);
        all.extend(h.ui.windows.navigation.texts.clone());
        h.input.keys.push(vk::ESCAPE);
        h.frame(&state);
    }
    for step in 3..=5 {
        click(&mut h, &state, &format!("step {step}"));
        all.extend(h.ui.windows.navigation.texts.clone());
    }
    let (h2, _) = opened(NavView {
        file: None,
        hunts: false,
        recording: Some(4),
        said: Some("Recorded the portal Portal to Yaraq.".into()),
        ..route()
    });
    all.extend(h2.ui.windows.navigation.texts.clone());
    assert!(all.len() > 60, "{} lines", all.len());
    for t in &all {
        assert!(
            breaks_text_rules(t).is_none(),
            "{t:?}: {:?}",
            breaks_text_rules(t)
        );
    }
}

/// Where the map drew map coordinates `at` last frame.
fn on_map(h: &Harness, at: (f32, f32)) -> (f32, f32) {
    h.ui.windows
        .navigation
        .map_view
        .expect("the map is drawn")
        .on(map_metres(at))
}

/// The steps the map drew last frame, by number.
fn map_steps(h: &Harness) -> Vec<u64> {
    let mut ids: Vec<u64> =
        h.ui.windows
            .navigation
            .map_steps
            .iter()
            .map(|s| s.0)
            .collect();
    ids.sort_unstable();
    ids
}

/// The metres across the map's legend says it shows.
fn across(h: &Harness) -> f32 {
    h.ui.windows
        .navigation
        .texts
        .iter()
        .find_map(|t| {
            t.split_once(" meters across.")
                .and_then(|(n, _)| n.parse().ok())
        })
        .expect("the map's legend")
}

/// How many small quads of `colour` stand about `reach` pixels from `at`, as a ring's do.
fn ring_about(h: &Harness, colour: u32, at: (f32, f32), reach: (f32, f32)) -> usize {
    h.list
        .quads
        .iter()
        .filter(|q| q.colour == colour && q.tex.is_none() && q.dst.w <= 4.0)
        .filter(|q| {
            let d = ((q.dst.x + q.dst.w / 2.0 - at.0).powi(2)
                + (q.dst.y + q.dst.h / 2.0 - at.1).powi(2))
            .sqrt();
            d >= reach.0 && d <= reach.1
        })
        .count()
}

/// The route of [`route`] spread `by` times as wide about its middle.
fn spread(mut view: NavView, by: f32) -> NavView {
    let middle = (42.15, 33.53);
    let far = |(ns, ew): (f32, f32)| {
        (
            middle.0 + (ns - middle.0) * by,
            middle.1 + (ew - middle.1) * by,
        )
    };
    for p in &mut view.points {
        p.at = p.at.map(far);
    }
    for c in &mut view.crumbs {
        (c.0, c.1) = far((c.0, c.1));
    }
    view
}

#[test]
fn outdoors_the_map_fits_the_route_but_shows_no_less_than_four_of_the_radar_s_reaches() {
    // A small loop shows four of the radar's reaches each way.
    let (h, _) = opened(route());
    assert!(shows(&h, "600 meters across."));
    assert!(shows(&h, "The next step is ringed in yellow."));
    assert_eq!(map_steps(&h), vec![11, 12, 13, 14, 15]);
    let map = control(&h, "map");
    for (_, (x, y)) in &h.ui.windows.navigation.map_steps {
        assert!(map.contains(*x, *y));
    }
    // The world's own radar reach widens it.
    let state = GameState {
        radar_range: 100.0,
        ..in_world()
    };
    let (h, _) = opened_with(&state, route());
    assert!((across(&h) - 800.0).abs() < 1.0, "{}", across(&h));
    // A wider route is fitted, every step on the map.
    let (h, _) = opened(spread(route(), 40.0));
    assert!(across(&h) > 700.0, "{}", across(&h));
    let map = control(&h, "map");
    assert_eq!(map_steps(&h), vec![11, 12, 13, 14, 15]);
    for (_, (x, y)) in &h.ui.windows.navigation.map_steps {
        assert!(map.contains(*x, *y), "a step off the map");
    }
}

/// Navigate's way from Arwic to the waypoint south of Far Claw Villas: a walk to the portal, the
/// portal, whose landing is north of the waypoint, and the waypoint.
fn far_claw() -> NavView {
    let spot = |(ns, ew): (f32, f32)| {
        MapSpot::of(
            f64::from((ew + 101.95) * 240.0),
            f64::from((ns + 101.95) * 240.0),
            50.0,
        )
    };
    NavView {
        in_world: true,
        name: "To Waypoint".into(),
        to_waypoint: true,
        end: NavEnd::Once,
        points: vec![
            point(1, NavKind::Point, "Waypoint", 32.87, 59.40),
            NavPointView {
                exit: Some(spot((54.42, 59.52))),
                ..point(
                    2,
                    NavKind::Portal,
                    "Portal: Far Claw Villas Portal",
                    32.87,
                    59.43,
                )
            },
            point(3, NavKind::Point, "Waypoint", 51.80, 59.80),
        ],
        here: Some((32.90, 59.20)),
        ..NavView::default()
    }
}

#[test]
fn a_portal_step_is_drawn_as_a_purple_jump_to_its_ringed_landing_and_a_walk_on_from_there() {
    const PURPLE: u32 = 0xFFE6_73FF;
    let (h, _) = opened(far_claw());
    let (portal, landing, goal) = (
        on_map(&h, (32.87, 59.43)),
        on_map(&h, (54.42, 59.52)),
        on_map(&h, (51.80, 59.80)),
    );
    let map = control(&h, "map");
    assert!(
        map.contains(landing.0, landing.1),
        "the landing is fitted on the map"
    );
    assert!(
        ring_about(&h, PURPLE, landing, (2.0, 6.0)) > 10,
        "the landing is ringed"
    );
    // The jump is purple and bows out to the side of the straight way up from the portal.
    let length = (landing.1 - portal.1).abs();
    let bowed = h
        .list
        .quads
        .iter()
        .filter(|q| q.colour == PURPLE && q.tex.is_none())
        .filter(|q| {
            let (x, y) = (q.dst.x + q.dst.w / 2.0, q.dst.y + q.dst.h / 2.0);
            y < portal.1 - length * 0.3
                && y > landing.1 + length * 0.3
                && x > portal.0 + length * 0.05
        })
        .count();
    assert!(bowed > 10, "{bowed} purple dots out to the side");
    // The walk on from the landing reaches the waypoint, south of it.
    let half = ((landing.0 + goal.0) / 2.0, (landing.1 + goal.1) / 2.0);
    let walked = h
        .list
        .quads
        .iter()
        .filter(|q| q.tex.is_none() && q.colour >> 24 > 0 && q.colour & 0x00FF_FFFF == 0x00FF_A733)
        .filter(|q| {
            let (x, y) = (q.dst.x + q.dst.w / 2.0, q.dst.y + q.dst.h / 2.0);
            (x - half.0).abs() < 3.0 && (y - half.1).abs() < 3.0
        })
        .count();
    assert!(walked > 0, "no walk from the landing to the waypoint");
}

#[test]
fn a_step_on_the_map_is_named_on_hover_and_selected_by_a_click_the_next_one_ringed() {
    use pyreal_horizon::draw::WHITE;
    use pyreal_horizon::ui::dungeon_view::NEXT;
    let view = spread(route(), 40.0);
    let next = view.points[1].at.expect("step 2's place");
    let other = view.points[4].at.expect("step 5's place");
    let (mut h, state) = opened(view);
    let at = on_map(&h, next);
    // The step walked to next is ringed in its colour, the largest mark on the map.
    assert!(ring_about(&h, NEXT, at, (6.0, 16.0)) > 20);
    assert_eq!(ring_about(&h, NEXT, on_map(&h, other), (6.0, 16.0)), 0);
    h.move_to(at.0, at.1);
    h.frame(&state);
    let tip = h.ui.windows.tip().cloned().expect("the step named");
    assert_eq!(tip.0, "Step 2, Waypoint");
    assert!(tip.1.iter().any(|l| l == "Walking here next."));
    // A click selects it, as in the list, and rings it in white.
    let to = on_map(&h, other);
    assert_eq!(ring_about(&h, WHITE, to, (10.0, 16.0)), 0);
    click_rect(&mut h, &state, Rect::new(to.0 - 1.0, to.1 - 1.0, 2.0, 2.0));
    assert_eq!(h.ui.windows.navigation.selected, vec![15]);
    h.move_to(0.0, 0.0);
    h.frame(&state);
    assert!(ring_about(&h, WHITE, to, (10.0, 16.0)) > 20);
    // Clicked again, it is let go.
    click_rect(&mut h, &state, Rect::new(to.0 - 1.0, to.1 - 1.0, 2.0, 2.0));
    assert!(h.ui.windows.navigation.selected.is_empty());
}

#[test]
fn the_trail_shows_on_the_map_while_breadcrumbs_are_on() {
    let mut view = spread(route(), 40.0);
    // Away from the route's legs.
    view.crumbs = (0..8)
        .map(|i| (41.40 + i as f32 * 0.02, 32.70, false))
        .collect();
    let crumb = |h: &Harness| {
        let at = on_map(h, (41.46, 32.70));
        h.list.quads.iter().any(|q| {
            q.tex.is_none()
                && q.dst.w <= 4.0
                && (q.dst.x + q.dst.w / 2.0 - at.0).abs() <= 1.5
                && (q.dst.y + q.dst.h / 2.0 - at.1).abs() <= 1.5
        })
    };
    let (h, _) = opened(view.clone());
    assert!(crumb(&h));
    view.crumbs_on = false;
    let (h, _) = opened(view);
    assert!(!crumb(&h));
}

#[test]
fn the_hunt_area_is_drawn_outdoors_and_the_map_fits_it() {
    use pyreal_horizon::ui::panels::navigation::{MapSpot, NavHuntArea};
    let mut view = route();
    view.hunt_area = Some(NavHuntArea {
        at: (42.12, 33.58),
        spot: MapSpot::default(),
        radius_metres: 500.0,
    });
    let (h, _) = opened(view);
    assert!(across(&h) >= 1000.0, "{}", across(&h));
    assert!(h
        .ui
        .windows
        .navigation
        .texts
        .iter()
        .any(|t| t.ends_with("The shaded circle is the hunt area.")));
}

#[test]
fn the_map_zooms_with_its_keys_and_the_wheel_and_a_drag_moves_it_while_zoomed() {
    let view = spread(route(), 10.0);
    let step = view.points[0].at.expect("step 1's place");
    let (mut h, state) = opened(view);
    let fit = across(&h);
    // Each key zooms a notch about the map's middle; back at the start, it fits again.
    click(&mut h, &state, "zoom in");
    h.frame(&state);
    assert!(
        (across(&h) - fit / 1.25).abs() < 1.0,
        "{} from {fit}",
        across(&h)
    );
    click(&mut h, &state, "zoom out");
    click(&mut h, &state, "zoom out");
    h.frame(&state);
    assert!(
        (across(&h) - fit * 1.25).abs() < 1.0,
        "{} from {fit}",
        across(&h)
    );
    click(&mut h, &state, "zoom in");
    h.frame(&state);
    assert!((across(&h) - fit).abs() < 0.5);
    // At the fit a drag doesn't move it.
    let at = on_map(&h, step);
    let map = control(&h, "map");
    let middle = (map.x + map.w / 2.0, map.y + map.h / 2.0);
    let drag = |h: &mut Harness, by: f32| {
        h.move_to(middle.0, middle.1);
        h.press();
        h.frame(&state);
        h.move_to(middle.0 + by, middle.1);
        h.frame(&state);
        h.release();
        h.frame(&state);
    };
    drag(&mut h, 20.0);
    let now = on_map(&h, step);
    assert!((now.0 - at.0).abs() < 0.5 && (now.1 - at.1).abs() < 0.5);
    // The wheel zooms about the pointer: the step under it stays put.
    h.move_to(at.0, at.1);
    h.input.wheel = 1.0;
    h.frame(&state);
    h.frame(&state);
    assert!(across(&h) < fit);
    let now = on_map(&h, step);
    assert!(
        (now.0 - at.0).abs() < 0.5 && (now.1 - at.1).abs() < 0.5,
        "{now:?} {at:?}"
    );
    // A trackpad's parts of a notch add up to one.
    let zoomed = h.ui.windows.navigation.map_zoom.notches;
    for (turned, notches) in [(0.5, 0), (0.5, 1), (-0.5, 1), (-0.5, 0)] {
        h.input.wheel = turned;
        h.frame(&state);
        let now = h.ui.windows.navigation.map_zoom.notches;
        assert_eq!(now - zoomed, notches);
    }
    h.frame(&state);
    // Zoomed, a drag moves the map with the pointer.
    drag(&mut h, 20.0);
    let moved = on_map(&h, step);
    assert!(
        (moved.0 - at.0 - 20.0).abs() < 0.5 && (moved.1 - at.1).abs() < 0.5,
        "{moved:?}"
    );
    // The keys say when they can go no further.
    for _ in 0..12 {
        click(&mut h, &state, "zoom in");
    }
    h.frame(&state);
    assert_eq!(h.ui.windows.navigation.map_zoom.notches, 9);
    // Closed and opened again, it fits the route.
    h.ui.windows.navigation.closed();
    h.frame(&state);
    assert!((across(&h) - fit).abs() < 0.5);
}

#[test]
fn outdoors_the_map_zooms_out_to_the_whole_world_map_and_stays_on_it() {
    /// Metres along a side of the world map's landscape.
    const WORLD: f32 = 255.0 * 192.0;
    let on_world = |h: &Harness| {
        let map = control(h, "map").inset(1.0);
        let view = h.ui.windows.navigation.map_view.expect("the map is drawn");
        for corner in [(map.x, map.y), (map.right(), map.bottom())] {
            let (e, n) = view.under(corner);
            assert!(
                (-1.0..=WORLD + 1.0).contains(&e) && (-1.0..=WORLD + 1.0).contains(&n),
                "{corner:?} shows {e}, {n}"
            );
        }
    };
    // Zoom Out stops at the world map whole, on a map as square as it is.
    let (mut h, state) = opened(route());
    let map = control(&h, "map");
    assert!((map.w - map.h).abs() < 0.5, "{map:?}");
    for _ in 0..40 {
        click(&mut h, &state, "zoom out");
    }
    h.frame(&state);
    let zoom = h.ui.windows.navigation.map_zoom;
    assert_eq!(zoom.notches, zoom.least);
    assert!((across(&h) - WORLD).abs() < 1.0, "{}", across(&h));
    on_world(&h);
    // The wheel stops there too.
    let map = control(&h, "map");
    h.move_to(map.x + 10.0, map.y + 10.0);
    h.input.wheel = -1.0;
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.windows.navigation.map_zoom.notches, zoom.least);
    on_world(&h);
    // A route at the world's south-west corner: the map holds to the edges, and a drag past them
    // comes straight back.
    let mut corner = route();
    for p in &mut corner.points {
        p.at = p.at.map(|(ns, ew)| (ns - 143.9, ew - 135.4));
    }
    corner.crumbs.clear();
    corner.here = None;
    let (mut h, state) = opened(corner);
    on_world(&h);
    click(&mut h, &state, "zoom out");
    h.frame(&state);
    let map = control(&h, "map");
    let middle = (map.x + map.w / 2.0, map.y + map.h / 2.0);
    h.move_to(middle.0, middle.1);
    h.press();
    h.frame(&state);
    h.move_to(middle.0 + 80.0, middle.1 - 80.0);
    h.frame(&state);
    h.release();
    h.frame(&state);
    on_world(&h);
}

/// Holtburg Dungeon's landblock, for the map in a dungeon.
const DUNGEON: u16 = 0x01F6;

/// A hall and a passage on the bottom level, a room over the hall's north end, and a room on a
/// third level off to the north east.
fn floors() -> pyreal_horizon::ui::dungeon::Floors {
    pyreal_horizon::ui::dungeon::Floors::of_rooms(
        DUNGEON,
        &[
            (0x0100, (30.0, -120.0, 70.0, -80.0), -12.0),
            (0x0101, (70.0, -104.0, 110.0, -96.0), -12.0),
            (0x0102, (40.0, -92.0, 66.0, -68.0), 0.0),
            (0x0103, (74.0, -70.0, 104.0, -50.0), 12.0),
        ],
    )
}

/// A step at `(x, y, z)` landblock metres in the dungeon.
fn dungeon_step(id: u64, kind: NavKind, label: &str, (x, y, z): (f32, f32, f32)) -> NavPointView {
    use pyreal_horizon::ui::panels::navigation::MapSpot;
    NavPointView {
        id,
        kind,
        label: label.into(),
        detail: "97.80N, 99.60W".into(),
        spot: Some(MapSpot::of(
            192.0 + f64::from(x),
            246.0 * 192.0 + f64::from(y),
            f64::from(z),
        )),
        ..NavPointView::default()
    }
}

#[test]
fn in_a_dungeon_the_map_draws_the_player_s_level_under_the_route_the_others_fainter() {
    use pyreal_horizon::ui::panels::navigation::{MapSpot, NavHuntArea};
    let state = GameState {
        in_dungeon: true,
        cell: Some(u32::from(DUNGEON) << 16 | 0x0100),
        local: Some((50.0, -100.0, -12.0)),
        ..in_world()
    };
    let view = NavView {
        in_world: true,
        name: "Holtburg".into(),
        points: vec![
            dungeon_step(11, NavKind::Point, "Waypoint", (40.0, -110.0, -12.0)),
            dungeon_step(12, NavKind::Point, "Waypoint", (62.0, -100.0, -12.0)),
            dungeon_step(13, NavKind::Pause, "Wait", (52.0, -88.0, 0.0)),
        ],
        // An area hunted from outdoors is not the dungeon's.
        hunt_area: Some(NavHuntArea {
            at: (42.12, 33.58),
            spot: MapSpot::default(),
            radius_metres: 50.0,
        }),
        ..NavView::default()
    };
    let (mut h, _) = harness_and_art();
    h.ui.windows.dungeon.floors = Some(Arc::new(floors()));
    h.frame(&state);
    let pictures = h.ui.windows.dungeon.pictures();
    h.ui.windows.navigation.set_view(view);
    h.ui.windows.open_by_name("navigation");
    for _ in 0..3 {
        h.frame(&state);
    }
    // The dungeon's picture is drawn, fitted to the steps on the player's level.
    assert!(h.ui.windows.dungeon.pictures() > pictures);
    assert!(across(&h) >= 40.0 && across(&h) < 80.0, "{}", across(&h));
    assert!(!h
        .ui
        .windows
        .navigation
        .texts
        .iter()
        .any(|t| t.contains("hunt area")));
    // The wait on the level above is drawn too, fainter.
    assert_eq!(map_steps(&h), vec![11, 12, 13]);
    let view = h.ui.windows.navigation.map_view.expect("the map is drawn");
    let at = view.on((40.0, -110.0));
    let drawn =
        h.ui.windows
            .navigation
            .map_steps
            .iter()
            .find(|s| s.0 == 11)
            .map(|s| s.1)
            .expect("step 1");
    assert!((drawn.0 - at.0).abs() < 0.5 && (drawn.1 - at.1).abs() < 0.5);
    // Nothing of the wait is drawn whole (the keys over the map's top aside).
    let wait = view.on((52.0, -88.0));
    let keys: Vec<Rect> = ["world", "dungeon", "here"]
        .iter()
        .filter_map(|n| find(&h, n))
        .collect();
    let near = |q: &&pyreal_horizon::draw::Quad| {
        q.tex.is_none()
            && q.dst.w < 30.0
            && !keys
                .iter()
                .any(|k| k.contains(q.dst.x + q.dst.w / 2.0, q.dst.y + q.dst.h / 2.0))
            && (q.dst.x + q.dst.w / 2.0 - wait.0).abs() < 6.0
            && (q.dst.y + q.dst.h / 2.0 - wait.1).abs() < 6.0
    };
    assert!(h.list.quads.iter().filter(near).count() > 0);
    assert!(h
        .list
        .quads
        .iter()
        .filter(near)
        .all(|q| q.colour >> 24 < 0xC0));
    h.move_to(at.0, at.1);
    h.frame(&state);
    let tip = h.ui.windows.tip().cloned().expect("the step named");
    assert_eq!(tip.0, "Step 1, Waypoint");
    assert!(tip.1.iter().any(|l| l.starts_with("Level ")));
    click_rect(&mut h, &state, Rect::new(at.0 - 1.0, at.1 - 1.0, 2.0, 2.0));
    assert_eq!(h.ui.windows.navigation.selected, vec![11]);
    // It zooms as the map outdoors does.
    let fit = across(&h);
    click(&mut h, &state, "zoom in");
    h.frame(&state);
    assert!(
        (across(&h) - fit / 1.25).abs() < 0.5,
        "{} from {fit}",
        across(&h)
    );
}

/// Holtburg Dungeon's bottom level, the player in its hall, and a route of the hall's steps.
fn in_the_hall() -> (GameState, NavView) {
    let state = GameState {
        in_dungeon: true,
        cell: Some(u32::from(DUNGEON) << 16 | 0x0100),
        local: Some((50.0, -100.0, -12.0)),
        ..in_world()
    };
    let view = NavView {
        in_world: true,
        name: "Holtburg".into(),
        points: vec![
            dungeon_step(11, NavKind::Point, "Waypoint", (40.0, -110.0, -12.0)),
            dungeon_step(12, NavKind::Point, "Waypoint", (62.0, -100.0, -12.0)),
            dungeon_step(13, NavKind::Pause, "Wait", (52.0, -88.0, 0.0)),
        ],
        ..NavView::default()
    };
    (state, view)
}

/// How many dungeon pictures are drawn once the radar's, painted off the frame, is.
fn settled(h: &mut Harness, state: &GameState) -> u64 {
    let start = std::time::Instant::now();
    // Its painting, then the picture of it, and both again once the player's room is explored.
    while (h.ui.windows.dungeon.pictures() < 2 || h.ui.windows.dungeon.at_work())
        && start.elapsed().as_secs() < 60
    {
        h.frame(state);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.frame(state);
    h.ui.windows.dungeon.pictures()
}

/// The window open over `view` in Holtburg Dungeon.
fn opened_in_the_dungeon(state: &GameState, view: NavView) -> Harness {
    let (mut h, _) = harness_and_art();
    h.ui.windows.dungeon.floors = Some(Arc::new(floors()));
    h.frame(state);
    h.ui.windows.navigation.set_view(view);
    h.ui.windows.open_by_name("navigation");
    for _ in 0..3 {
        h.frame(state);
    }
    h
}

#[test]
fn in_a_dungeon_the_map_steps_through_the_levels_with_its_up_and_down_keys() {
    let (state, view) = in_the_hall();
    let mut h = opened_in_the_dungeon(&state, view);
    assert!(shows(&h, "Level 3 of 3 is shown."));
    assert!(!h
        .ui
        .windows
        .navigation
        .texts
        .iter()
        .any(|t| t.starts_with("You are on")));
    // The bottom level has no level under it.
    click(&mut h, &state, "level down");
    assert_eq!(h.ui.windows.navigation.map_zoom.level, None);
    click(&mut h, &state, "level up");
    h.frame(&state);
    assert_eq!(h.ui.windows.navigation.map_zoom.level, Some(1));
    assert!(shows(&h, "Level 2 of 3 is shown."));
    assert!(shows(&h, "You are on level 3."));
    // The wait on the level shown is the only step drawn whole now.
    let view = h.ui.windows.navigation.map_view.expect("the map is drawn");
    let wait = view.on((52.0, -88.0));
    let whole = h.list.quads.iter().any(|q| {
        q.tex.is_none()
            && q.colour >> 24 >= 0xC0
            && (q.dst.x + q.dst.w / 2.0 - wait.0).abs() < 6.0
            && (q.dst.y + q.dst.h / 2.0 - wait.1).abs() < 6.0
    });
    assert!(whole, "the wait drawn whole on its level");
    click(&mut h, &state, "level up");
    click(&mut h, &state, "level up");
    h.frame(&state);
    assert_eq!(
        h.ui.windows.navigation.map_zoom.level,
        Some(2),
        "the top stops it"
    );
    assert!(shows(&h, "Level 1 of 3 is shown."));
    for _ in 0..2 {
        click(&mut h, &state, "level down");
    }
    h.frame(&state);
    assert!(shows(&h, "Level 3 of 3 is shown."));
    // Outdoors there are no levels to step through.
    let (h, _) = opened(route());
    assert!(find(&h, "level up").is_none() && find(&h, "level down").is_none());
}

#[test]
fn when_the_route_ends_the_map_comes_back_to_the_player() {
    // Outdoors, zoomed and moved over a wide route: back about the player at the radar's width.
    let (mut h, state) = opened(spread(route(), 40.0));
    click(&mut h, &state, "zoom in");
    click(&mut h, &state, "zoom in");
    let ended = |view: NavView| NavView {
        points: Vec::new(),
        next: None,
        hunts: false,
        ..view
    };
    let mut crumbed = ended(route());
    crumbed.crumbs = (0..8)
        .map(|i| (41.40 + i as f32 * 0.05, 32.70, false))
        .collect();
    crumbed.crumbs_on = true;
    h.ui.windows.navigation.set_view(crumbed);
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.windows.navigation.map_zoom.notches, 0);
    let view = h.ui.windows.navigation.map_view.expect("the map is drawn");
    let here = map_metres((42.11, 33.61));
    assert!(
        (view.centre.0 - here.0).abs() < 1.0 && (view.centre.1 - here.1).abs() < 1.0,
        "{:?} not about {here:?}",
        view.centre
    );
    assert!((across(&h) - 600.0).abs() < 1.0, "{}", across(&h));
    assert!(!shows(&h, "The next step is ringed in yellow."));

    // In a dungeon, on another level and zoomed: back to the player's level, about them.
    let (state, view) = in_the_hall();
    let mut h = opened_in_the_dungeon(&state, view.clone());
    click(&mut h, &state, "zoom in");
    click(&mut h, &state, "level up");
    h.ui.windows.navigation.set_view(ended(view));
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.windows.navigation.map_zoom.level, None);
    assert!(shows(&h, "Level 3 of 3 is shown."));
    let view = h.ui.windows.navigation.map_view.expect("the map is drawn");
    assert!(
        (view.centre.0 - 50.0).abs() < 0.5 && (view.centre.1 + 100.0).abs() < 0.5,
        "{:?}",
        view.centre
    );
    assert!(across(&h) <= 80.5, "{}", across(&h));
}

#[test]
fn world_dungeon_and_here_choose_the_map_and_dungeon_shows_only_in_a_dungeon() {
    use pyreal_horizon::ui::panels::navigation::MapPick;
    // Outdoors: World and Here, no Dungeon. Here brings a zoomed map back about the player.
    let (mut h, state) = opened(spread(route(), 40.0));
    assert!(find(&h, "world").is_some() && find(&h, "here").is_some());
    assert!(find(&h, "dungeon").is_none(), "no Dungeon outdoors");
    click(&mut h, &state, "zoom in");
    click(&mut h, &state, "zoom in");
    click(&mut h, &state, "here");
    h.frame(&state);
    let zoom = h.ui.windows.navigation.map_zoom;
    assert!(zoom.follow && zoom.notches == 0, "{zoom:?}");
    let view = h.ui.windows.navigation.map_view.expect("the map is drawn");
    let here = map_metres((42.11, 33.61));
    assert!(
        (view.centre.0 - here.0).abs() < 1.0 && (view.centre.1 - here.1).abs() < 1.0,
        "{:?} not about {here:?}",
        view.centre
    );

    // In a dungeon with a route outdoors: the world first, the dungeon on Dungeon.
    let (state, _) = in_the_hall();
    let mut h = opened_in_the_dungeon(&state, route());
    assert!(find(&h, "dungeon").is_some());
    assert_eq!(map_steps(&h), vec![11, 12, 13, 14, 15]);
    click(&mut h, &state, "dungeon");
    h.frame(&state);
    assert_eq!(
        h.ui.windows.navigation.map_zoom.pick,
        Some(MapPick::Dungeon)
    );
    assert!(shows(&h, "Level 3 of 3 is shown."));
    assert!(
        map_steps(&h).is_empty(),
        "the route outdoors isn't in the dungeon"
    );
    click(&mut h, &state, "world");
    h.frame(&state);
    assert_eq!(map_steps(&h), vec![11, 12, 13, 14, 15]);
    // Here: the dungeon the player is in, their level, about them.
    click(&mut h, &state, "world");
    click(&mut h, &state, "here");
    h.frame(&state);
    assert!(shows(&h, "Level 3 of 3 is shown."));
    let view = h.ui.windows.navigation.map_view.expect("the map is drawn");
    assert!(
        (view.centre.0 - 50.0).abs() < 0.5 && (view.centre.1 + 100.0).abs() < 0.5,
        "{:?}",
        view.centre
    );

    // With no route, World from a dungeon shows the whole world map.
    let empty = NavView {
        in_world: true,
        ..NavView::default()
    };
    let mut h = opened_in_the_dungeon(&state, empty);
    click(&mut h, &state, "world");
    h.frame(&state);
    assert!(across(&h) > 40_000.0, "{}", across(&h));

    // Out of the dungeon, the Dungeon key goes and the choice with it.
    click(&mut h, &state, "dungeon");
    let outside = GameState {
        in_dungeon: false,
        ..in_world()
    };
    h.frame(&outside);
    h.frame(&outside);
    assert!(find(&h, "dungeon").is_none());
    assert_eq!(h.ui.windows.navigation.map_zoom.pick, None);
}

#[test]
fn in_a_dungeon_a_route_outdoors_is_drawn_on_the_world() {
    let state = GameState {
        in_dungeon: true,
        cell: Some(u32::from(DUNGEON) << 16 | 0x0100),
        local: Some((50.0, -100.0, -12.0)),
        ..in_world()
    };
    let (mut h, _) = harness_and_art();
    h.ui.windows.dungeon.floors = Some(Arc::new(floors()));
    h.frame(&state);
    let pictures = settled(&mut h, &state);
    h.ui.windows.navigation.set_view(route());
    h.ui.windows.open_by_name("navigation");
    for _ in 0..3 {
        h.frame(&state);
    }
    assert_eq!(h.ui.windows.dungeon.pictures(), pictures);
    assert_eq!(map_steps(&h), vec![11, 12, 13, 14, 15]);
    assert!((across(&h) - 600.0).abs() < 1.0);
}

/// [`dungeon_step`] with the map coordinates a route keeps for it: its landblock's out at sea.
fn kept(mut step: NavPointView) -> NavPointView {
    let spot = step.spot.expect("a dungeon step's place");
    #[allow(clippy::cast_precision_loss)]
    let units = |cm: i32| cm as f32 / 100.0 / 240.0 - 101.95;
    step.at = Some((units(spot.north), units(spot.east)));
    step
}

#[test]
fn outdoors_a_route_s_steps_in_a_dungeon_are_left_off_the_world_and_the_way_down_ringed() {
    let mut view = route();
    view.end = NavEnd::Once;
    view.points = vec![
        point(11, NavKind::Point, "Waypoint", 42.00, 33.40),
        point(
            12,
            NavKind::Portal,
            "Portal: Holtburg Dungeon",
            42.30,
            33.70,
        ),
        kept(dungeon_step(
            13,
            NavKind::Point,
            "Waypoint",
            (40.0, -110.0, -12.0),
        )),
        kept(dungeon_step(
            14,
            NavKind::Portal,
            "Portal: Surface",
            (90.0, -100.0, -12.0),
        )),
        point(15, NavKind::Point, "Waypoint", 42.10, 33.80),
    ];
    let (mut h, state) = opened(view.clone());
    // Until the dungeon's rooms are read its steps are where the route keeps them, out at sea.
    assert_eq!(map_steps(&h), vec![11, 12, 13, 14, 15]);
    assert!(across(&h) > 20_000.0);
    h.ui.windows.navigation.underground.set(
        DUNGEON,
        vec![
            [30.0, -120.0, -12.0, 70.0, -80.0, -6.0],
            [70.0, -104.0, -12.0, 110.0, -96.0, -6.0],
        ],
    );
    h.frame(&state);
    assert_eq!(map_steps(&h), vec![11, 12, 15]);
    assert!((across(&h) - 600.0).abs() < 1.0);
    assert!(shows(&h, "Steps 3 and 4 are underground."));
    assert!(shows(&h, "The orange ring is the way down."));
    let down = on_map(&h, view.points[1].at.expect("the portal's place"));
    assert!(ring_about(&h, 0xFFE0_8830, down, (8.0, 12.0)) > 20);
    assert_eq!(
        ring_about(&h, 0xFFE0_8830, on_map(&h, (42.00, 33.40)), (8.0, 12.0)),
        0
    );
    h.move_to(down.0, down.1);
    h.frame(&state);
    let tip = h.ui.windows.tip().cloned().expect("the portal named");
    assert_eq!(tip.0, "Step 2, Portal: Holtburg Dungeon");
    assert!(tip
        .1
        .iter()
        .any(|l| l == "It leads underground to steps 3 and 4."));
    // A step on the ground over a room is not in it.
    view.points.push(kept(dungeon_step(
        16,
        NavKind::Point,
        "Waypoint",
        (40.0, -110.0, 4.0),
    )));
    h.ui.windows.navigation.set_view(view);
    h.frame(&state);
    assert_eq!(map_steps(&h), vec![11, 12, 15, 16]);
}

/// A route through a hub: a walk to its portal, two steps in it, the last a portal out to the
/// far southwest, and a waypoint by where that portal lets you out; hunted to that waypoint.
fn through_a_hub() -> NavView {
    let spot = |(ns, ew): (f32, f32)| {
        MapSpot::of(
            f64::from((ew + 101.95) * 240.0),
            f64::from((ns + 101.95) * 240.0),
            50.0,
        )
    };
    let mut view = route();
    view.end = NavEnd::Once;
    view.points = vec![
        point(11, NavKind::Point, "Waypoint", 42.26, 33.32),
        point(12, NavKind::Portal, "Portal: Town Network", 42.28, 33.31),
        kept(dungeon_step(
            13,
            NavKind::Point,
            "Waypoint",
            (40.0, -110.0, -12.0),
        )),
        NavPointView {
            exit: Some(spot((-17.30, -61.00))),
            ..kept(dungeon_step(
                14,
                NavKind::Portal,
                "Portal: Fort Tethana",
                (90.0, -100.0, -12.0),
            ))
        },
        point(15, NavKind::Point, "Waypoint", -17.00, -61.20),
    ];
    view.hunts = true;
    view.next = Some(4);
    view.here = Some((-17.20, -61.10));
    view
}

#[test]
fn a_way_through_a_dungeon_is_drawn_up_to_the_way_down_and_on_from_where_it_comes_back_up() {
    const PURPLE: u32 = 0xFFE6_73FF;
    let mut view = through_a_hub();
    let (mut h, state) = opened(view.clone());
    h.ui.windows.navigation.underground.set(
        DUNGEON,
        vec![
            [30.0, -120.0, -12.0, 70.0, -80.0, -6.0],
            [70.0, -104.0, -12.0, 110.0, -96.0, -6.0],
        ],
    );
    h.frame(&state);
    // Fitted to what is left: where the hub's portal lets you out, the waypoint and the player.
    assert_eq!(map_steps(&h), vec![15]);
    assert!(across(&h) < 1_500.0, "{} metres across", across(&h));
    let (landing, goal) = (on_map(&h, (-17.30, -61.00)), on_map(&h, (-17.00, -61.20)));
    assert!(
        ring_about(&h, PURPLE, landing, (2.0, 6.0)) > 10,
        "where the route comes back up is ringed"
    );
    assert!(shows(&h, "Step 4 comes up at a purple ring."));
    // The walk on from there to the waypoint is the one walked now; no jump comes in to it.
    let half = ((landing.0 + goal.0) / 2.0, (landing.1 + goal.1) / 2.0);
    let near = |q: &pyreal_horizon::draw::Quad, at: (f32, f32), d: f32| {
        let (x, y) = (q.dst.x + q.dst.w / 2.0, q.dst.y + q.dst.h / 2.0);
        (x - at.0).abs() < d && (y - at.1).abs() < d
    };
    assert!(h
        .list
        .quads
        .iter()
        .any(|q| q.tex.is_none() && q.colour & 0x00FF_FFFF == 0x00FF_A733 && near(q, half, 3.0)));
    let purple_arcs = h
        .list
        .quads
        .iter()
        .filter(|q| q.tex.is_none() && q.colour & 0x00FF_FFFF == PURPLE & 0x00FF_FFFF)
        .filter(|q| !near(q, landing, 8.0))
        .count();
    assert_eq!(purple_arcs, 0, "a jump drawn across the land");
    // Before the portal into the hub, the whole way is fitted, still with no jump across it.
    view.next = Some(1);
    view.here = Some((42.20, 33.30));
    h.ui.windows.navigation.set_view(view);
    h.frame(&state);
    assert_eq!(map_steps(&h), vec![11, 12, 15]);
    let (down, landing) = (on_map(&h, (42.28, 33.31)), on_map(&h, (-17.30, -61.00)));
    let between = h
        .list
        .quads
        .iter()
        .filter(|q| q.tex.is_none() && q.colour & 0x00FF_FFFF == PURPLE & 0x00FF_FFFF)
        .filter(|q| !near(q, landing, 8.0) && !near(q, down, 12.0))
        .count();
    assert_eq!(between, 0, "a jump drawn from the way down");
    assert!(ring_about(&h, PURPLE, landing, (2.0, 6.0)) > 10);
}

#[test]
#[ignore = "reads the End of Retail data: PYREAL_TEST_DAT_DIR"]
fn a_step_in_a_room_of_glenden_wood_dungeon_is_underground_and_the_town_s_steps_are_not() {
    use pyreal_horizon::ui::panels::navigation::underground::{rooms, Underground};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    // Glenden Wood Dungeon's landblock; a step on the floor in the middle of each of its rooms.
    let block = 0x01E3_u16;
    let found = rooms(&store, block);
    assert!(found.len() > 100, "{} rooms", found.len());
    let corner = (
        f32::from(block >> 8) * 192.0,
        f32::from(block & 0xFF) * 192.0,
    );
    let steps: Vec<((f32, f32), f32)> = found
        .iter()
        .step_by(37)
        .map(|r| {
            let (e, n) = (
                corner.0 + (r[0] + r[3]) / 2.0,
                corner.1 + (r[1] + r[4]) / 2.0,
            );
            ((n / 240.0 - 101.95, e / 240.0 - 101.95), r[2] + 0.5)
        })
        .collect();
    let town = [((29.94, 26.36), 60.0), ((32.02, 22.92), 60.0)];
    let mut u = Underground::default();
    let all: Vec<(f32, f32)> = steps.iter().chain(&town).map(|(at, _)| *at).collect();
    let start = std::time::Instant::now();
    while !all.iter().all(|at| u.read(*at)) && start.elapsed().as_secs() < 60 {
        u.follow(Some(Arc::clone(&store)), &all);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    for (at, z) in &steps {
        assert!(u.holds(*at, *z), "{at:?} at {z}");
    }
    for (at, z) in &town {
        assert!(!u.holds(*at, *z), "{at:?}");
    }
}

#[test]
#[ignore = "reads the End of Retail data: PYREAL_TEST_DAT_DIR"]
fn the_world_s_picture_is_drawn_under_the_route_and_kept_while_the_map_is_closed() {
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::panels::map::{map_pixel, tile_key, OVERVIEW_KEY};
    let (mut h, art) = harness_and_art();
    art.set_ac_store(Arc::new(pyreal_dat::testing::open_store_or_fail()));
    let state = GameState {
        cell: Some(0xA9B4_0017),
        local: Some((84.0, 7.0, 94.0)),
        ..in_world()
    };
    h.frame(&state);
    h.ui.windows.navigation.set_view(route());
    h.ui.windows.open_by_name("navigation");
    let start = std::time::Instant::now();
    while art.lookup(OVERVIEW_KEY).is_none() && start.elapsed().as_secs() < 90 {
        h.frame(&state);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    for _ in 0..12 {
        h.frame(&state);
    }
    assert!(!h.ui.windows.is_open(WindowId::Map));
    // The tile under Holtburg is drawn, and the map under the route draws from it.
    #[allow(clippy::cast_possible_truncation)]
    let tile = |times: u8| {
        let (x, y) = map_pixel(42.12, 33.56);
        let side = 512.0 / f32::from(times);
        tile_key((times.into(), (x / side) as i32, (y / side) as i32))
    };
    let sprite = [1, 3]
        .into_iter()
        .find_map(|times| art.lookup(&tile(times)).flatten())
        .expect("Holtburg's tile drawn");
    let map = control(&h, "map");
    assert!(h
        .list
        .quads
        .iter()
        .any(|q| q.tex == Some(sprite.tex) && map.contains(q.dst.x + 1.0, q.dst.y + 1.0)));
}

/// An instrument, not a check: draws the window into `<PYREAL_UI_SHOTS>/navigation-*.png` in
/// Pyreal's two schemes and in Custom colours, running with a step selected, and with its Start,
/// Route and Add Step menus open. With `PYREAL_MAP_DATS` naming the data files' folder it also
/// draws the route over Holtburg (`-outdoors`), with a hunt area (`-hunt`), ten times as wide
/// (`-outdoors-wide`) and a route in Holtburg Dungeon (`-dungeon`); and zoomed in and out
/// (`-outdoors-zoom-in`, `-outdoors-zoom-out`, `-outdoors-zoom-most-out`, `-dungeon-zoom-in`);
/// Navigate's way through Glenden Wood Dungeon (`-glenden`, `-glenden-before`); and its way
/// through Far Claw Villas Portal (`-far-claw`, `-far-claw-landed`); a way through a hub (`-hub`,
/// `-hub-landed`). It also draws the level above
/// in the dungeon (`-dungeon-level-up`) and each map once its route has ended (`-outdoors-ended`,
/// `-dungeon-ended`), and World and then Here chosen there (`-dungeon-world`, `-dungeon-here`).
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
    view.can_undo = true;
    view.picked = Some(NavPicked {
        name: "Portal to Yaraq".into(),
        portal: true,
        placed: true,
        ..NavPicked::default()
    });
    view.said = Some("Added step 7: Waypoint.".into());
    for (scheme, name) in [
        (ColourScheme::Horizon, "horizon"),
        (ColourScheme::ThroneOfDestiny, "throne"),
        (ColourScheme::Horizon, "custom"),
    ] {
        let (mut h, art) = harness_in(scheme);
        if name == "custom" {
            use pyreal_horizon::rynth_colours::{COLOUR_KEYS, THEME_KEY};
            h.ui.options.rynth_colours.set(THEME_KEY, "custom");
            for (key, colour) in COLOUR_KEYS.iter().zip([
                "#5BD6C8", "#F0E070", "#141C24", "#0E141A", "#222E3A", "#3A4A5A", "#E6EEF4",
                "#8A9AA8",
            ]) {
                h.ui.options.rynth_colours.set(key, colour);
            }
        }
        h.frame(&state);
        h.ui.windows.navigation.set_view(view.clone());
        h.ui.windows.open_by_name("navigation");
        for _ in 0..3 {
            h.frame(&state);
        }
        running(&mut h, &state);
        click(&mut h, &state, "step 5");
        let shot = |h: &mut Harness, file: &str| {
            h.move_to(0.0, 0.0);
            h.frame(&state);
            h.frame(&state);
            crate::ui_shots::write(&dir.join(format!("navigation-{name}{file}.png")), h, &art);
        };
        shot(&mut h, "");
        for (menu, file) in [
            ("stop menu", "-start"),
            ("route", "-route"),
            ("add step", "-add"),
        ] {
            click(&mut h, &state, menu);
            h.move_to(0.0, 0.0);
            h.frame(&state);
            crate::ui_shots::write(&dir.join(format!("navigation-{name}{file}.png")), &h, &art);
            h.input.keys.push(vk::ESCAPE);
            h.frame(&state);
        }
    }
    if let Some(dats) = std::env::var_os("PYREAL_MAP_DATS") {
        drawn_over_the_data(&dir, &std::path::PathBuf::from(dats), &view);
    }
}

/// The window over the world's own data, for the instrument: the route over Holtburg, with a hunt
/// area, and a route about the player in Holtburg Dungeon.
#[allow(clippy::cast_possible_truncation, clippy::too_many_lines)]
fn drawn_over_the_data(dir: &std::path::Path, dats: &std::path::Path, view: &NavView) {
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::panels::map::{spot_in, OVERVIEW_KEY};
    use pyreal_horizon::ui::panels::navigation::{MapSpot, NavHuntArea};
    let store = if dats.join("portal.dat").exists() {
        pyreal_dat::RetailDatStore::open_classic_dir(dats)
    } else {
        pyreal_dat::RetailDatStore::open_dir(dats)
    }
    .expect("the data files open");
    let (mut h, art) = harness_and_art();
    art.set_ac_store(Arc::new(store));
    let mut state = GameState {
        cell: Some(0xA9B4_0017),
        local: Some((84.0, 7.0, 94.0)),
        coords: Some((42.11, 33.61)),
        heading: 300.0,
        ..in_world()
    };
    let wait = |h: &mut Harness, state: &GameState, ready: &dyn Fn(&Harness) -> bool| {
        let start = std::time::Instant::now();
        while !ready(h) && start.elapsed().as_secs() < 90 {
            h.frame(state);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // The tiles come one a frame.
        for _ in 0..60 {
            h.frame(state);
        }
    };
    h.frame(&state);
    h.ui.windows.navigation.set_view(view.clone());
    h.ui.windows.open_by_name("navigation");
    wait(&mut h, &state, &|_| art.lookup(OVERVIEW_KEY).is_some());
    running(&mut h, &state);
    click(&mut h, &state, "step 5");
    let shot = |h: &mut Harness, state: &GameState, file: &str| {
        h.move_to(0.0, 0.0);
        h.frame(state);
        h.frame(state);
        crate::ui_shots::write(&dir.join(format!("navigation-{file}.png")), h, &art);
    };
    shot(&mut h, &state, "outdoors");
    let zoom = |h: &mut Harness, key: &str, times: usize| {
        for _ in 0..times {
            click(h, &state, key);
        }
    };
    zoom(&mut h, "zoom in", 4);
    shot(&mut h, &state, "outdoors-zoom-in");
    zoom(&mut h, "zoom out", 8);
    shot(&mut h, &state, "outdoors-zoom-out");
    zoom(&mut h, "zoom out", 40);
    shot(&mut h, &state, "outdoors-zoom-most-out");
    h.ui.windows.navigation.map_zoom = Default::default();
    let mut hunting = view.clone();
    hunting.hunt_area = Some(NavHuntArea {
        at: (42.13, 33.53),
        spot: MapSpot::default(),
        radius_metres: 90.0,
    });
    h.ui.windows.navigation.set_view(hunting);
    shot(&mut h, &state, "hunt");
    // The same loop ten times as wide, round Holtburg.
    let mut wide = view.clone();
    let middle = (42.15, 33.53);
    for p in &mut wide.points {
        p.at = p.at.map(|(ns, ew)| {
            (
                middle.0 + (ns - middle.0) * 10.0,
                middle.1 + (ew - middle.1) * 10.0,
            )
        });
    }
    for c in &mut wide.crumbs {
        (c.0, c.1) = (
            middle.0 + (c.0 - middle.0) * 10.0,
            middle.1 + (c.1 - middle.1) * 10.0,
        );
    }
    h.ui.windows.navigation.set_view(wide.clone());
    shot(&mut h, &state, "outdoors-wide");
    // Zoomed in, then the route ended: back about the player.
    for _ in 0..3 {
        click(&mut h, &state, "zoom in");
    }
    h.ui.windows.navigation.set_view(NavView {
        points: Vec::new(),
        next: None,
        ..wide
    });
    shot(&mut h, &state, "outdoors-ended");

    // Navigate's way from Glenden Wood through Glenden Wood Dungeon and North Glenden Prison,
    // their steps underground (`-glenden`); and as drawn before steps underground were told
    // (`-glenden-before`).
    let step = |id: u64, kind: NavKind, label: &str, ns: f32, ew: f32, up: f64| NavPointView {
        spot: Some(MapSpot::of(
            f64::from((ew + 101.95) * 240.0),
            f64::from((ns + 101.95) * 240.0),
            up,
        )),
        ..point(id, kind, label, ns, ew)
    };
    let mut glenden = NavView {
        in_world: true,
        name: "To Waypoint".into(),
        end: NavEnd::Once,
        points: vec![
            NavPointView {
                spell: 3865,
                detail: "spell 3865".into(),
                ..NavPointView {
                    id: 21,
                    kind: NavKind::Recall,
                    label: "Recall".into(),
                    ..NavPointView::default()
                }
            },
            step(22, NavKind::Point, "Waypoint", 29.94, 26.36, 60.0),
            step(
                23,
                NavKind::Portal,
                "Portal: Glenden Wood Dungeon",
                29.94,
                26.36,
                60.0,
            ),
            step(24, NavKind::Point, "Waypoint", 79.50, -100.81, 0.0),
            step(
                25,
                NavKind::Portal,
                "Portal: North Glenden Prison",
                79.50,
                -100.81,
                0.0,
            ),
            step(26, NavKind::Point, "Waypoint", 80.42, -100.94, 6.0),
            step(27, NavKind::Portal, "Portal: Surface", 80.42, -100.94, 6.0),
            step(28, NavKind::Point, "Waypoint", 32.02, 22.92, 60.0),
        ],
        here: Some((29.90, 26.30)),
        ..NavView::default()
    };
    let at_glenden = GameState {
        cell: Some(0xA0A4_0017),
        local: Some((70.0, 150.0, 60.0)),
        coords: Some((29.90, 26.30)),
        ..state.clone()
    };
    let before = NavView {
        points: glenden
            .points
            .iter()
            .map(|p| NavPointView {
                spot: p.spot.map(|s| MapSpot { up: 50_000, ..s }),
                ..p.clone()
            })
            .collect(),
        ..glenden.clone()
    };
    h.ui.windows.navigation.set_view(before);
    wait(&mut h, &at_glenden, &|_| true);
    shot(&mut h, &at_glenden, "glenden-before");
    glenden.next = None;
    h.ui.windows.navigation.set_view(glenden.clone());
    let steps: Vec<(f32, f32)> = glenden.points.iter().filter_map(|p| p.at).collect();
    wait(&mut h, &at_glenden, &|h| {
        steps
            .iter()
            .all(|at| h.ui.windows.navigation.underground.read(*at))
    });
    shot(&mut h, &at_glenden, "glenden");

    // Navigate's way through Far Claw Villas Portal: before Start (`-far-claw`), and through the
    // portal walking south from its landing to the waypoint (`-far-claw-landed`).
    let mut far = far_claw();
    let at_arwic = GameState {
        cell: Some(0xC9A8_002D),
        local: Some((134.0, 100.0, 50.0)),
        coords: Some((32.90, 59.20)),
        heading: 90.0,
        ..state.clone()
    };
    h.ui.windows.navigation.map_zoom = Default::default();
    h.ui.windows.navigation.set_view(far.clone());
    wait(&mut h, &at_arwic, &|_| true);
    shot(&mut h, &at_arwic, "far-claw");
    far.hunts = true;
    far.running = true;
    far.next = Some(2);
    far.here = Some((53.70, 59.52));
    let landed = GameState {
        cell: Some(0xC9C2_0030),
        local: Some((160.0, 108.0, 22.0)),
        coords: Some((53.70, 59.52)),
        heading: 180.0,
        ..state.clone()
    };
    h.ui.windows.navigation.set_view(far);
    wait(&mut h, &landed, &|_| true);
    shot(&mut h, &landed, "far-claw-landed");

    // A way through a hub: walking to its portal (`-hub`), and out of the hub's portal to
    // Fort Tethana walking to the waypoint (`-hub-landed`).
    let mut hub = through_a_hub();
    hub.running = true;
    hub.next = Some(1);
    hub.here = Some((42.20, 33.30));
    let by_the_hub = GameState {
        cell: Some(0xA9B4_0002),
        local: Some((12.0, 36.0, 50.0)),
        coords: Some((42.20, 33.30)),
        heading: 0.0,
        ..state.clone()
    };
    h.ui.windows.navigation.map_zoom = Default::default();
    h.ui.windows.navigation.underground.set(
        DUNGEON,
        vec![
            [30.0, -120.0, -12.0, 70.0, -80.0, -6.0],
            [70.0, -104.0, -12.0, 110.0, -96.0, -6.0],
        ],
    );
    h.ui.windows.navigation.set_view(hub.clone());
    wait(&mut h, &by_the_hub, &|_| true);
    shot(&mut h, &by_the_hub, "hub");
    hub.next = Some(4);
    hub.here = Some((-17.20, -61.10));
    let by_tethana = GameState {
        cell: Some(0x3369_0008),
        local: Some((12.0, 180.0, 50.0)),
        coords: Some((-17.20, -61.10)),
        heading: 30.0,
        ..state.clone()
    };
    h.ui.windows.navigation.set_view(hub);
    wait(&mut h, &by_tethana, &|_| true);
    shot(&mut h, &by_tethana, "hub-landed");

    // Holtburg Dungeon, the player in its first room and a loop of the rooms about them on
    // their level.
    const BLOCK: u16 = 0x01F6;
    state.in_dungeon = true;
    state.cell = Some(u32::from(BLOCK) << 16 | 0x0100);
    state.local = Some((50.0, -100.0, -12.0));
    state.coords = None;
    wait(&mut h, &state, &|h| h.ui.windows.dungeon.floors.is_some());
    let floors =
        h.ui.windows
            .dungeon
            .floors
            .clone()
            .expect("Holtburg Dungeon's floors");
    let you = floors.spot_in(0x0100).expect("the first room's floor");
    state.local = Some(you);
    let level = floors.level_of(0x0100, you.2);
    let mut rooms: Vec<(f32, f32, f32)> = (0x0101..0x0200u16)
        .filter_map(|c| floors.spot_in(c))
        .filter(|r| floors.level_at((r.0, r.1), r.2) == level)
        .collect();
    let far = |r: &(f32, f32, f32)| (r.0 - you.0).powi(2) + (r.1 - you.1).powi(2);
    rooms.sort_by(|a, b| far(a).total_cmp(&far(b)));
    rooms.truncate(14);
    let turn = |r: &(f32, f32, f32)| pyreal_primitives::num::math::atan2f(r.1 - you.1, r.0 - you.0);
    rooms.sort_by(|a, b| turn(a).total_cmp(&turn(b)));
    let ground: Vec<(f32, f32, f32)> = rooms.into_iter().step_by(2).collect();
    let spot = |(x, y, z): (f32, f32, f32)| {
        MapSpot::of(
            f64::from(BLOCK >> 8) * 192.0 + f64::from(x),
            f64::from(BLOCK & 0xFF) * 192.0 + f64::from(y),
            f64::from(z),
        )
    };
    let mut dungeon = view.clone();
    dungeon.name = "Holtburg Dungeon".into();
    dungeon.file = Some("Holtburg Dungeon.nav".into());
    dungeon.in_dungeon = true;
    dungeon.points = ground
        .iter()
        .zip(40..)
        .map(|(&at, i)| {
            let (ns, ew) = spot_in(state.cell.unwrap_or(0), at.0, at.1);
            NavPointView {
                spot: Some(spot(at)),
                ..point(i, NavKind::Point, "Waypoint", ns as f32, ew as f32)
            }
        })
        .collect();
    // One step on the level above, drawn fainter.
    let above = (0x0101..0x0200u16)
        .filter_map(|c| floors.spot_in(c))
        .find(|r| floors.level_at((r.0, r.1), r.2) == level + 1);
    if let Some(above) = above {
        let (ns, ew) = spot_in(state.cell.unwrap_or(0), above.0, above.1);
        dungeon.points.push(NavPointView {
            spot: Some(spot(above)),
            ..point(50, NavKind::Pause, "Wait", ns as f32, ew as f32)
        });
    }
    let crumbs: Vec<(f32, f32, bool)> = dungeon.points[..dungeon.points.len().min(4)]
        .windows(2)
        .flat_map(|w| {
            let (a, b) = (w[0].at.unwrap_or_default(), w[1].at.unwrap_or_default());
            (0..12).map(move |i| {
                let f = i as f32 / 12.0;
                (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f, false)
            })
        })
        .collect();
    dungeon.crumbs = crumbs;
    let here = spot_in(state.cell.unwrap_or(0), you.0, you.1);
    dungeon.here = Some((here.0 as f32, here.1 as f32));
    dungeon.next = Some(2);
    h.ui.windows.navigation.set_view(dungeon);
    h.frame(&state);
    click(&mut h, &state, "step 5");
    shot(&mut h, &state, "dungeon");
    for _ in 0..3 {
        click(&mut h, &state, "zoom in");
    }
    shot(&mut h, &state, "dungeon-zoom-in");
    // The level above, then the route ended: back on the player's level, about them.
    click(&mut h, &state, "level up");
    shot(&mut h, &state, "dungeon-level-up");
    let mut ended = h.ui.windows.navigation.view.clone();
    ended.points.clear();
    ended.next = None;
    h.ui.windows.navigation.set_view(ended);
    shot(&mut h, &state, "dungeon-ended");
    // World chosen from the dungeon, then Here back to it.
    click(&mut h, &state, "world");
    shot(&mut h, &state, "dungeon-world");
    click(&mut h, &state, "here");
    shot(&mut h, &state, "dungeon-here");
}

/// The route list starts with To Waypoint, over the route files: greyed with no waypoint, and with
/// one it plans the way there from where the character stands.
#[test]
fn the_route_list_starts_with_to_waypoint() {
    let (mut h, state) = opened(route());
    click(&mut h, &state, "routes");
    let to = control(&h, "item To Waypoint");
    assert!(to.y < control(&h, "item Mayoi loop").y, "first");
    click_rect(&mut h, &state, to);
    h.frame(&state);
    assert!(h.ui.windows.navigate.pending.is_none(), "no waypoint");
    if find(&h, "item To Waypoint").is_some() {
        h.input.keys.push(vk::ESCAPE);
        h.frame(&state);
    }
    h.ui.windows
        .waypoints
        .set(pyreal_horizon::ui::waypoint::Waypoint {
            ns: 42.2,
            ew: 33.7,
            name: Some("The well".into()),
        });
    h.frame(&state);
    pick(&mut h, &state, "routes", "To Waypoint");
    h.frame(&state);
    let pending =
        h.ui.windows
            .navigate
            .pending
            .clone()
            .expect("the way asked for");
    assert_eq!(pending.to.name, "The well");
    // The route open is To Waypoint: the list marks it.
    h.ui.windows.navigation.set_view(NavView {
        file: None,
        name: pyreal_horizon::ui::panels::navigation::TO_WAYPOINT.into(),
        to_waypoint: true,
        ..route()
    });
    h.frame(&state);
    assert!(shows(&h, "To Waypoint"));
    // Walked, it is planned afresh all the same.
    let w = &mut h.ui.windows;
    w.navigate.pending = None;
    w.navigate.journey = w.waypoints.active.as_ref().map(Into::into);
    w.automation
        .view
        .features
        .entry(BotFeature::CombatRoute)
        .or_default()
        .on = true;
    w.automation.view.combat.hunt.to_waypoint = true;
    pick(&mut h, &state, "routes", "To Waypoint");
    h.frame(&state);
    assert!(h.ui.windows.navigate.pending.is_some());
}
