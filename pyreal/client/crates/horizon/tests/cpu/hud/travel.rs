//! Travel outside Automation: the waypoint card under the radar, the Travel window from each of
//! its doors, the trip on the radar and on the map with no bar of its own, and a walk-only trip's
//! switches. Travel and Walk There are turned on for each test; players still have them held back.

use std::sync::Arc;

use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::automation::{AutomationRequest, FeatureView, RunState};
use pyreal_horizon::ui::panels::map::position_at;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::travel::{Step, StepKind, Trip, REFUSED};
use pyreal_horizon::ui::waypoint::Waypoint;
use pyreal_plugin_api::{AutoDomain, BotFeature, DomainRule, FeatureRule, WorldPolicy};

use crate::Harness;

fn standing() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        here: Some((40.4, 34.5)),
        coords: Some((40.4, 34.5)),
        ..GameState::default()
    }
}

/// A world that lets the client walk the character and turns `feature` off.
fn denying(feature: &str) -> Arc<WorldPolicy> {
    let mut policy = WorldPolicy::published([(AutoDomain::Nav, DomainRule::Allow)].into());
    policy.features_default = FeatureRule::Allow;
    policy.features.insert(feature.into(), FeatureRule::Deny);
    Arc::new(policy)
}

/// The interface with Travel and Walk There turned on, a waypoint at Shoushi's place set.
fn with_card(state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.options.experience_tracker = true;
    h.ui.windows.travel.enabled = true;
    h.ui.hud.walk_to.enabled = true;
    h.frame(state);
    h.ui.windows.waypoints.set(Waypoint {
        ns: 40.9,
        ew: 34.9,
        name: Some("Shoushi".into()),
    });
    h.frame(state);
    h
}

fn control(h: &Harness, name: &str) -> Option<Rect> {
    h.ui.windows
        .travel
        .controls
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
}

fn outline(h: &Harness, name: &str) -> Option<Rect> {
    h.ui.hud
        .layout
        .outlines
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
}

fn said(h: &Harness, line: &str) -> bool {
    h.ui.windows.travel.texts.iter().any(|t| t == line)
}

fn middle(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// A press and a release at `at`, and every request of the frames.
fn click(h: &mut Harness, state: &GameState, at: (f32, f32)) -> Vec<UiRequest> {
    h.move_to(at.0, at.1);
    let mut out = h.frame(state).requests;
    h.press();
    out.extend(h.frame(state).requests);
    h.release();
    out.extend(h.frame(state).requests);
    out
}

fn travel_go(requests: &[UiRequest]) -> usize {
    requests
        .iter()
        .filter(|q| matches!(q, UiRequest::TravelGo { .. }))
        .count()
}

fn travel_plans(requests: &[UiRequest]) -> Vec<(f64, f64)> {
    requests
        .iter()
        .filter_map(|q| match q {
            UiRequest::TravelPlan { target, .. } => {
                Some(pyreal_horizon::ui::panels::map::spot(target))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn the_card_shows_only_while_a_waypoint_is_set_with_its_name_distance_and_buttons() {
    let state = standing();
    let mut h = Harness::with_built_in_art();
    h.ui.windows.travel.enabled = true;
    h.ui.hud.walk_to.enabled = true;
    h.ui.options.experience_tracker = true;
    h.frame(&state);
    h.frame(&state);
    assert!(outline(&h, "waypoint").is_none(), "no waypoint, no card");
    assert!(control(&h, "Clear").is_none());
    let tracker_alone = outline(&h, "xp-tracker").expect("the experience tracker");
    h.ui.windows.waypoints.set(Waypoint {
        ns: 40.9,
        ew: 34.9,
        name: Some("Shoushi".into()),
    });
    h.frame(&state);
    let card = outline(&h, "waypoint").expect("the card");
    let radar = outline(&h, "minimap").expect("the radar");
    assert!(
        card.y >= radar.bottom(),
        "{card:?} under the radar {radar:?}"
    );
    assert!(card.right() <= h.screen.0 && card.x < radar.right());
    assert!(said(&h, "Shoushi"));
    // 120 m north and 96 m east.
    assert!(
        said(&h, "40.9N 34.9E. 154 m away."),
        "{:?}",
        h.ui.windows.travel.texts
    );
    let buttons: Vec<Rect> = ["Travel", "Walk There", "Clear"]
        .iter()
        .map(|b| control(&h, b).unwrap_or_else(|| panic!("{b}")))
        .collect();
    assert!(
        buttons.windows(2).all(|w| w[0].right() < w[1].x),
        "left to right"
    );
    // Inside the card's own ground, not only what it drew.
    let ground =
        pyreal_horizon::ui::hud::waypoint_card::card_rect(h.ui.layout_scale(h.screen), h.screen);
    assert_eq!(card, ground, "the card draws nothing outside its ground");
    assert!(buttons
        .iter()
        .all(|b| ground.contains(b.x, b.y) && ground.contains(b.right() - 1.0, b.bottom() - 1.0)));
    // The trackers under the radar stand under the card, and come back when it goes.
    let tracker = outline(&h, "xp-tracker").expect("the experience tracker");
    assert!(tracker.y >= card.bottom(), "{tracker:?} under {card:?}");
    assert_eq!(
        pyreal_horizon::ui::layout::element_title("waypoint"),
        "Waypoint Card"
    );
    let clear = middle(buttons[2]);
    click(&mut h, &state, clear);
    h.frame(&state);
    assert!(outline(&h, "waypoint").is_none());
    assert_eq!(outline(&h, "xp-tracker"), Some(tracker_alone));
}

/// A world that turns `travel` off greys the card's Travel, and one that turns `walk_to` off its
/// Walk There: a click on it does nothing, its tooltip says why, and the other button still
/// works. A world that does not let the client walk the character greys both.
#[test]
fn the_card_greys_the_button_of_the_feature_the_world_turns_off() {
    for (feature, greyed) in [
        ("travel", &["Travel"][..]),
        ("walk_to", &["Walk There"][..]),
        ("", &["Travel", "Walk There"][..]),
    ] {
        let mut state = standing();
        state.world_policy = if feature.is_empty() {
            let mut p = WorldPolicy::published([(AutoDomain::Nav, DomainRule::Deny)].into());
            p.features_default = FeatureRule::Allow;
            Arc::new(p)
        } else {
            denying(feature)
        };
        let mut h = with_card(&state);
        for label in ["Travel", "Walk There"] {
            let r = control(&h, label).unwrap_or_else(|| panic!("{label} on {feature:?}"));
            let asked = click(&mut h, &state, middle(r));
            let opened = h.ui.windows.is_open(WindowId::Travel);
            if greyed.contains(&label) {
                assert_eq!(travel_go(&asked), 0, "{label} walks on {feature:?}");
                assert!(!opened, "{label} opens Travel on {feature:?}");
                h.frame(&state);
                assert!(said(&h, REFUSED), "{label}'s tooltip on {feature:?}");
            } else if label == "Travel" {
                assert!(opened, "Travel opens the window on {feature:?}");
                h.ui.windows.close(WindowId::Travel);
            } else {
                assert_eq!(travel_go(&asked), 1, "Walk There walks on {feature:?}");
            }
        }
        assert_eq!(REFUSED, "This server does not allow this feature.");
    }
}

/// The card is moved in HUD Layout like any element: its buttons answer where it was put, and the
/// trackers under the radar go back to their own place.
#[test]
fn the_card_moved_in_hud_layout_answers_where_it_was_put() {
    let state = standing();
    let mut h = with_card(&state);
    let before = outline(&h, "waypoint").expect("the card");
    let under = outline(&h, "xp-tracker").expect("the tracker");
    assert!(under.y >= before.bottom());
    h.ui.hud.layout.placements.insert(
        "waypoint".into(),
        pyreal_horizon::ui::layout::Placement {
            dx: -600.0,
            dy: 300.0,
            scale: 1.0,
        },
    );
    h.frame(&state);
    h.frame(&state);
    let after = outline(&h, "waypoint").expect("the card");
    assert_eq!((after.x - before.x, after.y - before.y), (-600.0, 300.0));
    let tracker = outline(&h, "xp-tracker").expect("the tracker");
    assert!(tracker.y < under.y, "the tracker goes back up: {tracker:?}");
    // Clear, where it now stands: its place in the element's own frame, moved with it.
    let clear = control(&h, "Clear").expect("Clear");
    let at = (
        clear.x + clear.w / 2.0 - 600.0,
        clear.y + clear.h / 2.0 + 300.0,
    );
    click(&mut h, &state, at);
    assert_eq!(
        h.ui.windows.waypoints.active, None,
        "cleared where it was put"
    );
}

/// The Travel window opens from the Map's button, the card's Travel (on the waypoint, its way
/// asked for at once), its key and `/travel` (on the first place found), and is placed by the
/// window manager, not glued to the Map.
#[test]
fn the_travel_window_opens_from_the_map_the_card_its_key_and_the_travel_command() {
    let state = standing();
    let mut h = with_card(&state);
    let default = {
        let ((w, ht), (x, y)) = WindowId::Travel.geometry();
        Rect::new(x, y, w, ht)
    };
    let placed = |h: &Harness| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Travel)
            .map(|(_, r)| r)
    };
    // The Map's Travel button.
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let button =
        h.ui.windows
            .map_view
            .bar
            .iter()
            .find(|(n, _)| *n == "Travel")
            .map(|(_, r)| *r)
            .expect("the Map's Travel");
    click(&mut h, &state, middle(button));
    assert!(h.ui.windows.is_open(WindowId::Travel), "from the Map");
    assert_eq!(
        placed(&h),
        Some(default),
        "where the window manager puts it"
    );
    h.ui.windows.close(WindowId::Travel);
    h.ui.windows.close(WindowId::Map);
    h.frame(&state);
    // The card's Travel: on the waypoint, its way asked for.
    let r = control(&h, "Travel").expect("the card's Travel");
    let mut asked = click(&mut h, &state, middle(r));
    asked.extend(h.frame(&state).requests);
    assert!(h.ui.windows.is_open(WindowId::Travel), "from the card");
    assert_eq!(
        h.ui.windows.travel.chosen.as_ref().map(|d| d.name.as_str()),
        Some("Shoushi")
    );
    let plans = travel_plans(&asked);
    assert_eq!(plans.len(), 1, "the way asked for once: {asked:?}");
    assert!((plans[0].0 - 40.9).abs() < 1e-6 && (plans[0].1 - 34.9).abs() < 1e-6);
    h.ui.windows.close(WindowId::Travel);
    h.frame(&state);
    // Its key, which also shuts it.
    let key = pyreal_client_contract::actions::pyreal::TOGGLE_TRAVEL.0;
    h.input.actions.push(key);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Travel), "from its key");
    h.input.actions.push(key);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Travel), "and shut by it");
    assert_eq!(
        pyreal_horizon::ui::hud::window_key_action(WindowId::Travel),
        Some(key)
    );
    // `/travel` with a place: the window looks for it and asks the way to the first found.
    assert_eq!(h.ui.windows.travel_command("42.1N 33.6E", h.ui.time), "");
    let asked = h.frame(&state).requests;
    assert!(h.ui.windows.is_open(WindowId::Travel), "from /travel");
    let plans = travel_plans(&asked);
    assert_eq!(plans.len(), 1, "{asked:?}");
    assert!((plans[0].0 - 42.1).abs() < 1e-6 && (plans[0].1 - 33.6).abs() < 1e-6);
    h.ui.windows.close(WindowId::Travel);
    // `/travel` alone opens it.
    assert_eq!(h.ui.windows.travel_command("", h.ui.time), "");
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Travel));
}

/// While Travel is held back nothing opens the window: not its key, and `/travel` answers as for
/// a command the client does not know.
#[test]
fn while_travel_is_held_back_its_key_and_command_do_nothing() {
    let state = standing();
    let mut h = Harness::with_built_in_art();
    h.ui.windows.travel.enabled = false;
    h.frame(&state);
    h.input
        .actions
        .push(pyreal_client_contract::actions::pyreal::TOGGLE_TRAVEL.0);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Travel));
    assert_eq!(
        h.ui.windows.travel_command("Shoushi", h.ui.time),
        "Unknown command"
    );
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Travel));
}

/// A world that turns Travel off greys the Map's Travel with the reason, and the window says it.
#[test]
fn a_world_that_turns_travel_off_greys_the_maps_travel_and_the_window_says_so() {
    let mut state = standing();
    state.world_policy = denying("travel");
    let mut h = with_card(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let button =
        h.ui.windows
            .map_view
            .bar
            .iter()
            .find(|(n, _)| *n == "Travel")
            .map(|(_, r)| *r)
            .expect("the Map's Travel, greyed");
    click(&mut h, &state, middle(button));
    assert!(!h.ui.windows.is_open(WindowId::Travel), "greyed");
    h.frame(&state);
    assert!(said(&h, REFUSED));
    h.ui.windows.open(WindowId::Travel, 0.0);
    h.frame(&state);
    assert!(said(&h, REFUSED), "{:?}", h.ui.windows.travel.texts);
    assert!(control(&h, "Go").is_none(), "no Go");
}

/// A trip under way, three steps, on the second.
fn on_a_trip(state: &mut GameState) {
    state.travel.going = true;
    state.travel.steps = [StepKind::Walk, StepKind::Portal, StepKind::Walk]
        .into_iter()
        .map(|kind| Step {
            kind,
            text: "A step.".into(),
            detail: None,
        })
        .collect();
    state.travel.step = 1;
    state.travel.seconds = 300.0;
}

fn trip_to(h: &mut Harness, to: &str) {
    h.ui.windows.travel.trip = Some(Trip {
        to: to.into(),
        asked_at: h.ui.time,
        finished_before: 0,
        seen_going: false,
        held: Vec::new(),
    });
}

/// A trip under way has no bar of its own on the screen, and automation's controls stay in the
/// chat: the HUD has no automation element, and the trip's Stop is in the Travel window.
#[test]
fn a_trip_puts_no_bar_on_the_screen() {
    let mut state = standing();
    on_a_trip(&mut state);
    let mut h = with_card(&state);
    trip_to(&mut h, "Shoushi");
    h.ui.windows.automation.view.run = RunState::Running;
    h.frame(&state);
    h.frame(&state);
    assert!(outline(&h, "automation").is_none());
    assert!(!h
        .ui
        .windows
        .travel
        .controls
        .iter()
        .any(|(n, _)| n.starts_with("trip ")));
}

#[test]
fn the_trip_line_names_each_kind_of_step_and_the_time_left() {
    use pyreal_horizon::ui::travel::{trip_line, TravelState};
    let mut t = TravelState::default();
    assert_eq!(trip_line("Shoushi", &t, 0.0), "Travelling to Shoushi");
    t.steps = [StepKind::Walk, StepKind::Recall, StepKind::Door]
        .into_iter()
        .map(|kind| Step {
            kind,
            text: String::new(),
            detail: None,
        })
        .collect();
    t.seconds = 200.0;
    assert_eq!(
        trip_line("Shoushi", &t, 20.0),
        "Travelling to Shoushi: walk 1 of 3, about 3 minutes left"
    );
    t.step = 1;
    assert_eq!(
        trip_line("Shoushi", &t, 150.0),
        "Travelling to Shoushi: recall 2 of 3, about a minute left"
    );
    t.step = 2;
    assert_eq!(
        trip_line("Shoushi", &t, 250.0),
        "Travelling to Shoushi: step 3 of 3"
    );
}

/// The way still to go on the radar: a line from the middle the way the route goes, cut at the
/// rim when it runs past it; and on the map, a gold line. Nothing once the trip is over or in a
/// dungeon. The ring round the character points where the trip walks next.
#[test]
fn a_trip_shows_the_way_still_to_go_on_the_radar_and_the_map() {
    let mut state = standing();
    on_a_trip(&mut state);
    // 24 m north, then 48 m north and 24 m east.
    state.travel.route = vec![(40.5, 34.5), (40.6, 34.6)];
    let mut h = with_card(&state);
    h.ui.options.waypoint_style = pyreal_horizon::ui::waypoint::WaypointStyle::Both;
    h.frame(&state);
    let k = h.ui.layout_scale(h.screen);
    let d = 196.0 * k;
    let centre = (h.screen.0 - d - 26.0 * k + d / 2.0, 44.0 * k + d / 2.0);
    let radius = d / 2.0 - 16.0 * k;
    let drawn = h.ui.hud.trip_on_radar.clone();
    assert_eq!(drawn.len(), 2, "{drawn:?}");
    let [(x0, y0), (x1, y1)] = drawn[0];
    assert!(
        (x0 - centre.0).abs() < 0.5 && (y0 - centre.1).abs() < 0.5,
        "from the middle"
    );
    assert!((x1 - centre.0).abs() < 0.5 && y1 < centre.1, "north is up");
    // 24 m of 75 m to the rim.
    assert!(((centre.1 - y1) / radius - 24.0 / 75.0).abs() < 0.02);
    assert!(drawn[1][1].0 > drawn[1][0].0, "then east too");
    // The ring points north, where the trip walks next, not east to the waypoint.
    h.ui.windows.waypoints.set(Waypoint {
        ns: 40.4,
        ew: 35.4,
        name: None,
    });
    h.frame(&state);
    let ring = h.ui.waypoint_ring.expect("the ring");
    assert!(ring.bearing.abs() < 0.05, "{}", ring.bearing);
    // A far end: cut at the rim.
    state.travel.route = vec![(45.0, 34.5)];
    h.frame(&state);
    let [_, (x, y)] = h.ui.hud.trip_on_radar[0];
    let r = ((x - centre.0).powi(2) + (y - centre.1).powi(2)).sqrt();
    assert!((r - radius).abs() < 0.5, "cut at the rim: {r} of {radius}");
    // On the map.
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let area = h.ui.windows.map_picture.expect("the map's picture");
    let gold = |h: &Harness| {
        h.list
            .quads
            .iter()
            .filter(|q| {
                q.tex.is_none() && q.colour == 0xFFF3_D36C && area.contains(q.dst.x, q.dst.y)
            })
            .count()
    };
    assert!(gold(&h) > 0, "the way on the map");
    // In a dungeon, nothing on the radar; over, nothing anywhere.
    let below = GameState {
        in_dungeon: true,
        ..state.clone()
    };
    h.frame(&below);
    assert!(h.ui.hud.trip_on_radar.is_empty());
    state.travel.going = false;
    state.travel.route.clear();
    h.frame(&state);
    assert!(h.ui.hud.trip_on_radar.is_empty());
    assert_eq!(gold(&h), 0);
}

/// The features a walk-only trip turns off.
const HELD: [BotFeature; 3] = [BotFeature::Combat, BotFeature::Loot, BotFeature::SelfBuff];

fn switches(h: &mut Harness) -> Vec<(BotFeature, bool)> {
    h.ui.windows
        .automation
        .take_requests()
        .into_iter()
        .filter_map(|r| match r {
            AutomationRequest::Switch { feature, on } => Some((feature, on)),
            _ => None,
        })
        .collect()
}

/// The runtime's word on the trip: under way, or ended with `ended` (`None`: arrived).
fn told(state: &mut GameState, going: bool, ended: Option<&str>) {
    use pyreal_client_runtime::travel::{
        TravelEvent, TravelStatus, TripStats, TripView, NATIVE_TRIP,
    };
    let id = NATIVE_TRIP | 1;
    let at = position_at(40.9, 34.9).expect("on the map");
    let events = match (going, ended) {
        (true, _) => Vec::new(),
        (false, None) => vec![TravelEvent::Arrived {
            id,
            distance: 1.0,
            stats: TripStats::default(),
        }],
        (false, Some(why)) => vec![TravelEvent::Failed {
            id,
            reason: why.into(),
            stats: TripStats::default(),
        }],
    };
    let trip = going.then(|| TripView {
        id,
        legs: Vec::new(),
        leg: 0,
        target: Some(at),
        route: vec![at],
        goal: at,
    });
    state.travel.follow(&TravelStatus { events, trip });
}

/// A walk-only trip (Walk There here) turns fighting, looting and buffing off while it runs and
/// back on once it ends: arrived, stopped with Stop, or stopped by the player moving. A feature
/// it did not turn off is left alone, and one the player had off stays off.
#[test]
fn a_walk_only_trip_turns_fighting_looting_and_buffing_off_and_back_on_however_it_ends() {
    for ended in [None, Some("stopped"), Some("interrupted")] {
        let mut state = standing();
        let mut h = with_card(&state);
        for f in [
            BotFeature::Combat,
            BotFeature::Loot,
            BotFeature::SelfBuff,
            BotFeature::Follow,
        ] {
            h.ui.windows.automation.view.features.insert(
                f,
                FeatureView {
                    on: true,
                    doing: None,
                    ..FeatureView::default()
                },
            );
        }
        assert!(h.ui.windows.travel.walk_only, "on by default");
        let walk = control(&h, "Walk There").expect("Walk There");
        let asked = click(&mut h, &state, middle(walk));
        assert_eq!(travel_go(&asked), 1);
        assert_eq!(
            switches(&mut h),
            HELD.iter().map(|f| (*f, false)).collect::<Vec<_>>(),
            "turned off once each"
        );
        for f in HELD {
            assert!(!h.ui.windows.automation.view.features[&f].on);
        }
        assert!(h.ui.windows.automation.view.features[&BotFeature::Follow].on);
        // Under way: nothing more.
        told(&mut state, true, None);
        for _ in 0..10 {
            h.frame(&state);
        }
        assert!(switches(&mut h).is_empty());
        told(&mut state, false, ended);
        h.frame(&state);
        h.frame(&state);
        let back = switches(&mut h);
        assert_eq!(
            back,
            HELD.iter().map(|f| (*f, true)).collect::<Vec<_>>(),
            "back on after {ended:?}"
        );
        for f in HELD {
            assert!(h.ui.windows.automation.view.features[&f].on);
        }
        assert!(h.ui.windows.travel.trip.is_none());
    }
}

/// Walk only off leaves the switches alone; a trip that never starts, or that finds no way, puts
/// back what it turned off; a trip that replaces one keeps what that one held, and puts it back
/// once.
#[test]
fn a_trip_puts_back_only_what_it_turned_off_once() {
    let on = |h: &mut Harness, fs: &[BotFeature]| {
        for f in fs {
            h.ui.windows.automation.view.features.insert(
                *f,
                FeatureView {
                    on: true,
                    doing: None,
                    ..FeatureView::default()
                },
            );
        }
    };
    // Walk only off.
    let mut state = standing();
    let mut h = with_card(&state);
    on(&mut h, &HELD);
    h.ui.windows.travel.walk_only = false;
    let walk = control(&h, "Walk There").expect("Walk There");
    click(&mut h, &state, middle(walk));
    assert!(switches(&mut h).is_empty());
    // No way there: back at once.
    h.ui.windows.travel.walk_only = true;
    on(&mut h, &[BotFeature::Loot]);
    h.ui.windows
        .automation
        .view
        .features
        .remove(&BotFeature::Combat);
    h.ui.windows
        .automation
        .view
        .features
        .remove(&BotFeature::SelfBuff);
    click(&mut h, &state, middle(walk));
    assert_eq!(
        switches(&mut h),
        [(BotFeature::Loot, false)],
        "only what was on"
    );
    told(&mut state, false, Some("no_route"));
    h.frame(&state);
    assert_eq!(switches(&mut h), [(BotFeature::Loot, true)]);
    // Never starting: back after the wait.
    click(&mut h, &state, middle(walk));
    assert_eq!(switches(&mut h), [(BotFeature::Loot, false)]);
    h.frame(&state);
    assert!(switches(&mut h).is_empty(), "not yet");
    if let Some(t) = h.ui.windows.travel.trip.as_mut() {
        t.asked_at -= pyreal_horizon::ui::travel::START_WAIT + 1.0;
    }
    h.frame(&state);
    assert_eq!(switches(&mut h), [(BotFeature::Loot, true)]);
    // Replaced by another: held across, put back once.
    click(&mut h, &state, middle(walk));
    told(&mut state, true, None);
    h.frame(&state);
    click(&mut h, &state, middle(walk));
    assert_eq!(
        switches(&mut h),
        [(BotFeature::Loot, false)],
        "turned off once"
    );
    told(&mut state, true, None);
    h.frame(&state);
    told(&mut state, false, None);
    h.frame(&state);
    assert_eq!(switches(&mut h), [(BotFeature::Loot, true)], "back on once");
}

/// Every line Travel shows (the card, its tooltips, the window allowed and refused, the trip's
/// ends and the strip) and its key's name follow the text rules.
#[test]
fn every_line_travel_shows_follows_the_text_rules() {
    use crate::windows as panels;
    use panels::automation::breaks_text_rules;
    let mut all: Vec<String> = Vec::new();
    let hover_all = |h: &mut Harness, state: &GameState, all: &mut Vec<String>| {
        all.extend(h.ui.windows.travel.texts.iter().cloned());
        let names: Vec<String> =
            h.ui.windows
                .travel
                .controls
                .iter()
                .map(|(n, _)| n.clone())
                .collect();
        for n in names {
            if let Some(r) = control(h, &n) {
                h.move_to(middle(r).0, middle(r).1);
                h.frame(state);
                h.frame(state);
                all.extend(h.ui.windows.travel.texts.iter().cloned());
            }
        }
    };
    for (feature, dungeon) in [
        ("", false),
        ("travel", false),
        ("walk_to", false),
        ("", true),
    ] {
        let mut state = standing();
        state.in_dungeon = dungeon;
        if !feature.is_empty() {
            state.world_policy = denying(feature);
        }
        let mut h = with_card(&state);
        hover_all(&mut h, &state, &mut all);
        h.ui.windows.open_travel(
            Some(pyreal_horizon::ui::travel::Destination {
                name: "Shoushi".into(),
                ns: 33.6,
                ew: 73.1,
            }),
            0.0,
        );
        h.frame(&state);
        all.extend(h.ui.windows.travel.texts.iter().cloned());
    }
    // The window with a plan, and each way a trip ends.
    let mut state = standing();
    on_a_trip(&mut state);
    let mut h = with_card(&state);
    trip_to(&mut h, "Shoushi");
    h.ui.windows.open_travel(None, 0.0);
    h.ui.windows.travel.chosen = Some(pyreal_horizon::ui::travel::Destination {
        name: "Shoushi".into(),
        ns: 33.6,
        ew: 73.1,
    });
    for why in [
        "no_path",
        "no_route",
        "interrupted",
        "stopped",
        "dead",
        "stuck",
        "door_shut",
        "declined",
        "no_position",
        "odd_reason",
    ] {
        use pyreal_client_runtime::travel::{TravelEvent, TravelStatus, TripStats};
        let mut s = state.clone();
        s.travel.follow(&TravelStatus {
            events: vec![TravelEvent::Failed {
                id: pyreal_client_runtime::travel::NATIVE_TRIP | 1,
                reason: why.into(),
                stats: TripStats::default(),
            }],
            trip: None,
        });
        s.travel.going = true;
        h.frame(&s);
        hover_all(&mut h, &s, &mut all);
    }
    all.sort();
    all.dedup();
    assert!(all.len() > 20, "{all:#?}");
    for must in [
        REFUSED,
        "You can walk to a waypoint only from outdoors.",
        "Walk only: no fighting, looting or buffing on the way",
    ] {
        assert!(all.iter().any(|t| t == must), "{must} not seen in {all:#?}");
    }
    let broken: Vec<(&str, &String)> = all
        .iter()
        .filter_map(|t| breaks_text_rules(t).map(|why| (why, t)))
        .collect();
    assert!(broken.is_empty(), "{broken:#?}");
    let row = pyreal_input::presentation::ROWS
        .iter()
        .find(|r| r.action_name == "ToggleTravel")
        .expect("a Key Bindings row");
    assert_eq!(row.label, "Travel");
    assert!(
        !row.shown(),
        "kept off the Key Bindings page while Travel is held back"
    );
}
