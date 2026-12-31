//! Navigate on the Navigation card under the radar, its key and `@travel`: each asks the
//! planner the way to the waypoint, shown only while RynthSuite is on and greyed where the world
//! turns it off; and End Navigation.

use std::sync::Arc;

use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::travel::{NAVIGATE, NAVIGATE_SAYS, NAVIGATION, NAVIGATION_SAYS, REFUSED};
use pyreal_horizon::ui::waypoint::Waypoint;
use pyreal_plugin_api::{BotFeature, FeatureRule, WorldPolicy};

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

/// A world that turns `feature` off.
fn denying(feature: &str) -> Arc<WorldPolicy> {
    let mut policy = WorldPolicy::published(Default::default());
    policy.features_default = FeatureRule::Allow;
    policy.features.insert(feature.into(), FeatureRule::Deny);
    Arc::new(policy)
}

/// The interface with a waypoint at Shoushi's place set.
fn with_card(state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.options.experience_tracker = true;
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
        .navigate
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
    h.ui.windows.navigate.texts.iter().any(|t| t == line)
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

/// A place in a room upstairs is asked for in its cell and at its height; a spot no list has, on
/// the land there.
#[test]
fn a_place_is_asked_for_where_it_stands_and_not_on_the_ground_below_it() {
    let asked = |places: Option<Arc<str>>| {
        let state = GameState {
            map_places: places,
            ..standing()
        };
        let mut h = with_card(&state);
        let go = control(&h, NAVIGATE).expect("Navigate");
        click(&mut h, &state, middle(go))
            .into_iter()
            .find_map(|q| match q {
                UiRequest::TravelPlan { target, .. } => Some(target),
                _ => None,
            })
            .expect("a plan is asked")
    };
    let upstairs = asked(Some(Arc::from(
        "dereth-places-store\t2\nworld\tW\n\
         mark\tvendor\tThe Cellar\t0xABB20100 12.000 108.500 -3.000\t-\n\
         mark\tvendor\tShoushi\t0xABB20101 12.000 108.000 7.500\t-\n",
    )));
    assert_eq!(upstairs.cell.0, 0xABB2_0101, "the one of its name");
    assert!((upstairs.frame.origin.z - 7.5).abs() < 1e-3);
    let bare = asked(None);
    assert!(bare.cell.0 & 0xFFFF < 0x0100, "{bare:?}");
    assert!(bare.frame.origin.z.abs() < 1e-6);
}

#[test]
fn the_card_shows_only_while_a_waypoint_is_set_with_its_name_distance_and_buttons() {
    let state = standing();
    let mut h = Harness::with_built_in_art();
    h.ui.options.experience_tracker = true;
    h.frame(&state);
    h.frame(&state);
    assert!(outline(&h, "waypoint").is_none(), "no waypoint, no card");
    assert!(control(&h, "Clear Waypoint").is_none());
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
        h.ui.windows.navigate.texts
    );
    let buttons: Vec<Rect> = ["Navigate", "Clear Waypoint"]
        .iter()
        .map(|b| control(&h, b).unwrap_or_else(|| panic!("{b}")))
        .collect();
    // Navigate, and Clear Waypoint under it, both centred; no Walk There.
    assert!(control(&h, "Walk There").is_none());
    assert!(
        buttons[1].y >= buttons[0].bottom(),
        "Clear Waypoint under it"
    );
    let middle_of = |a: f32, b: f32| (a + b) / 2.0;
    let card_middle = middle_of(card.x, card.right());
    for b in &buttons {
        assert!((middle_of(b.x, b.right()) - card_middle).abs() < 1.0);
    }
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
        "Navigation"
    );
    let clear = middle(buttons[1]);
    click(&mut h, &state, clear);
    h.frame(&state);
    assert!(outline(&h, "waypoint").is_none());
    assert_eq!(outline(&h, "xp-tracker"), Some(tracker_alone));
}

/// A world that turns `travel` off greys the card's Navigate: a click asks nothing and its tooltip
/// says why.
#[test]
fn the_card_greys_navigate_where_the_world_turns_it_off() {
    let mut state = standing();
    state.world_policy = denying("travel");
    let mut h = with_card(&state);
    let r = control(&h, "Navigate").expect("Navigate, greyed");
    let asked = click(&mut h, &state, middle(r));
    assert!(travel_plans(&asked).is_empty(), "{asked:?}");
    assert!(h.ui.windows.navigate.pending.is_none());
    h.frame(&state);
    assert!(said(&h, REFUSED));
    assert_eq!(REFUSED, "Feature disabled by the server.");
}

/// Navigate on the card, its key and `@travel` each ask the way to the waypoint (`@travel` with a
/// place, to that place); nothing opens a window of Navigate's own.
#[test]
fn navigate_asks_the_way_from_the_card_its_key_and_the_travel_command() {
    let state = standing();
    let mut h = with_card(&state);
    let to_shoushi = |asked: &[UiRequest]| {
        let plans = travel_plans(asked);
        assert_eq!(plans.len(), 1, "{asked:?}");
        assert!((plans[0].0 - 40.9).abs() < 1e-6 && (plans[0].1 - 34.9).abs() < 1e-6);
    };
    let r = control(&h, "Navigate").expect("the card's Navigate");
    to_shoushi(&click(&mut h, &state, middle(r)));
    let pending = h.ui.windows.navigate.pending.clone().expect("waiting");
    assert_eq!(pending.to.name, "Shoushi");
    // Navigate asks the way itself: there is no Travel window.
    assert!(
        WindowId::ALL
            .iter()
            .all(|w| !format!("{w:?}").contains("Travel")),
        "no Travel window"
    );
    assert_eq!(WindowId::from_name("travel"), None);

    h.ui.windows.navigate.pending = None;
    h.input
        .actions
        .push(pyreal_client_contract::actions::pyreal::NAVIGATE.0);
    to_shoushi(&h.frame(&state).requests);

    h.ui.windows.navigate.pending = None;
    assert_eq!(h.ui.windows.travel_command(""), "");
    to_shoushi(&h.frame(&state).requests);
    assert_eq!(h.ui.windows.travel_command("42.1N 33.6E"), "");
    let plans = travel_plans(&h.frame(&state).requests);
    assert!((plans[0].0 - 42.1).abs() < 1e-6 && (plans[0].1 - 33.6).abs() < 1e-6);
    // A name that finds nothing says so in the Navigation window.
    assert_eq!(h.ui.windows.travel_command("Nowhere At All"), "");
    assert!(travel_plans(&h.frame(&state).requests).is_empty());
    assert_eq!(
        h.ui.windows.navigation.note.as_deref(),
        Some("No place called Nowhere At All was found.")
    );
    // With no waypoint, the key asks nothing and the command says what it wants.
    h.ui.windows.waypoints.clear();
    h.ui.windows.navigate.pending = None;
    h.input
        .actions
        .push(pyreal_client_contract::actions::pyreal::NAVIGATE.0);
    assert!(travel_plans(&h.frame(&state).requests).is_empty());
    assert_eq!(
        h.ui.windows.travel_command(" "),
        "Name a place to go to, as @travel Holtburg, or set a waypoint first."
    );
}

/// With RynthSuite off Navigate is nowhere: not on the card, its key asks nothing, `@travel` is
/// a command the client doesn't know and its Key Bindings row is hidden.
#[test]
fn navigate_is_hidden_while_rynthsuite_is_off() {
    let state = standing();
    let mut h = with_card(&state);
    h.ui.options.rynthsuite = false;
    h.frame(&state);
    h.frame(&state);
    assert!(control(&h, "Navigate").is_none());
    assert!(control(&h, "Clear Waypoint").is_some());
    h.input
        .actions
        .push(pyreal_client_contract::actions::pyreal::NAVIGATE.0);
    assert!(travel_plans(&h.frame(&state).requests).is_empty());
    assert_eq!(
        h.ui.windows.travel_command("Shoushi"),
        pyreal_client_model::cmd::help::UNKNOWN_COMMAND
    );
    let row = pyreal_input::presentation::ROWS
        .iter()
        .find(|r| r.action_name == "ToggleTravel")
        .expect("a Key Bindings row");
    assert_eq!(row.label, "Navigate");
    let action = pyreal_client_contract::actions::pyreal::NAVIGATE.0;
    let mut keys = pyreal_horizon::ui::game::KeyBindingsView::default();
    keys.rows.push(pyreal_horizon::ui::game::KeyRow {
        map: 0,
        action,
        group: 0,
        caption: "Navigate".into(),
        keys: Vec::new(),
        changed: false,
    });
    pyreal_horizon::ui::hud::offer_rynthsuite_keys(&mut keys, true);
    assert_eq!(keys.rows.len(), 1, "kept while RynthSuite is on");
    pyreal_horizon::ui::hud::offer_rynthsuite_keys(&mut keys, false);
    assert!(keys.rows.is_empty(), "hidden while it is off");
}

/// Every line Navigate shows on the card and its tooltips, and the lines it says in the
/// Navigation window, follow the text rules.
#[test]
fn every_line_navigate_shows_follows_the_text_rules() {
    use crate::windows as panels;
    use panels::common::breaks_text_rules;
    let mut all: Vec<String> = Vec::new();
    for (refused, going) in [(false, false), (true, false), (false, true)] {
        let mut state = standing();
        if refused {
            state.world_policy = denying("travel");
        }
        let mut h = if going {
            on_the_way(&state)
        } else {
            with_card(&state)
        };
        all.extend(h.ui.windows.navigate.texts.iter().cloned());
        if let Some(r) = control(&h, if going { NAVIGATION } else { NAVIGATE }) {
            h.move_to(middle(r).0, middle(r).1);
            h.frame(&state);
            h.frame(&state);
            all.extend(h.ui.windows.navigate.texts.iter().cloned());
        }
    }
    all.extend([
        "To Shoushi: 3 steps from where you stand. Start walks it.".to_owned(),
        "Timed out finding a route to Shoushi.".to_owned(),
        "Name a place to go to, as @travel Holtburg, or set a waypoint first.".to_owned(),
        "Step 1 uses Lifestone Recall where the plan used an item. Your character must know the spell."
            .to_owned(),
        "The route ends at Academy Guide. Return the token manually, then select Navigate again."
            .to_owned(),
        "Hunting a route has no route to walk. Save this one, then Start walks it.".to_owned(),
        pyreal_horizon::ui::panels::rynthai::NO_ROUTE_CHOSEN.to_owned(),
    ]);
    all.sort();
    all.dedup();
    for says in [REFUSED, NAVIGATE_SAYS, NAVIGATION_SAYS] {
        assert!(all.iter().any(|t| t == says), "{says}: {all:#?}");
    }
    let broken: Vec<(&str, &String)> = all
        .iter()
        .filter_map(|t| breaks_text_rules(t).map(|why| (why, t)))
        .collect();
    assert!(broken.is_empty(), "{broken:#?}");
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
    let clear = control(&h, "Clear Waypoint").expect("Clear");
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

#[test]
fn a_route_walked_fills_the_navigation_card_above_the_waypoint() {
    let state = standing();
    let mut h = Harness::with_built_in_art();
    let route = pyreal_horizon::nav_marks::NavCard {
        route: "Holtburg Loop".into(),
        step: "Waypoint 2 of 10".into(),
        place: Some("42.4N 33.6E. 18 m away.".into()),
        next: Some("Next is waypoint 3.".into()),
        left: Some("158 m left in the loop.".into()),
        bearing: Some(0.5),
        metres: Some(18.0),
    };
    h.ui.hud.nav_card = Some(route.clone());
    h.frame(&state);
    let alone = outline(&h, "waypoint").expect("the card for the route alone");
    assert!(
        pyreal_horizon::ui::hud::waypoint_card::card_rect(h.ui.layout_scale(h.screen), h.screen).y
            == alone.y
    );
    assert!(
        control(&h, "Navigate").is_none(),
        "no waypoint, no Navigate"
    );
    let end_alone = control(&h, "End Navigation").expect("End Navigation under the route");
    h.ui.windows.waypoints.set(Waypoint {
        ns: 40.9,
        ew: 34.9,
        name: Some("Holtburg road".into()),
    });
    h.ui.hud.nav_card = Some(route);
    h.frame(&state);
    let both = outline(&h, "waypoint").expect("the card for both");
    assert!(both.h > alone.h, "{both:?} taller than {alone:?}");
    let end = control(&h, "End Navigation").expect("End Navigation at the foot");
    assert!(
        end.y > end_alone.y,
        "the waypoint between the route and End Navigation"
    );
    assert!(both.contains(end.x, end.bottom() - 1.0));
}

/// On a touch screen, whose own buttons show a dungeon patrol or a walked route and stop it, the
/// card leaves it out. One being recorded still shows.
#[cfg(feature = "tablet")]
#[test]
fn a_touch_screen_has_no_card_for_what_automation_walks() {
    let state = standing();
    let mut h = Harness::with_built_in_art();
    h.ui.hud.nav_card = Some(pyreal_horizon::nav_marks::NavCard {
        route: "Singularity Bore South".into(),
        step: "Waypoint 54 of 570".into(),
        place: None,
        next: None,
        left: None,
        bearing: Some(0.5),
        metres: Some(8.0),
    });
    for (touch, patrol, route, shown) in [
        (false, true, true, true),
        (true, true, false, false),
        (true, false, true, false),
        (true, false, false, true),
    ] {
        h.ui.touch.on = touch;
        let a = &mut h.ui.windows.automation.view;
        a.combat.hunt.patrol = patrol;
        a.features.entry(BotFeature::CombatRoute).or_default().on = route;
        h.frame(&state);
        h.frame(&state);
        assert_eq!(
            control(&h, "End Navigation").is_some(),
            shown,
            "touched {touch}, patrol {patrol}, route {route}"
        );
    }
}

/// With a route walked and no waypoint, End Navigation stands at the card's foot and ends the
/// route and the dungeon patrol, with Hunting a route turned off.
#[test]
fn end_navigation_stops_the_route_automation_walks() {
    use pyreal_horizon::ui::panels::automation::AutomationRequest;
    let state = standing();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    let view = &mut h.ui.windows.automation.view;
    view.features.entry(BotFeature::CombatRoute).or_default().on = true;
    view.combat.hunt.route = Some(0);
    view.combat.hunt.patrol = true;
    h.ui.hud.nav_card = Some(pyreal_horizon::nav_marks::NavCard {
        route: "Holtburg Loop".into(),
        step: "Waypoint 2 of 10".into(),
        place: None,
        next: None,
        left: None,
        bearing: Some(0.5),
        metres: Some(18.0),
    });
    h.frame(&state);
    assert!(
        control(&h, "Navigate").is_none(),
        "no waypoint, no Navigate"
    );
    let end = control(&h, "End Navigation").expect("End Navigation under the route");
    let card = outline(&h, "waypoint").expect("the card");
    assert!(card.contains(end.x, end.bottom() - 1.0));
    click(&mut h, &state, middle(end));
    let asked = h.ui.windows.automation.take_requests();
    assert_eq!(asked, [AutomationRequest::EndNavigation]);
    // Shown at once: Hunting a route off, no route and no patrol.
    let view = &h.ui.windows.automation.view;
    assert!(!view.features[&BotFeature::CombatRoute].on);
    assert!(view.combat.hunt.route.is_none() && !view.combat.hunt.patrol);
}

/// The card's foot says Clear Waypoint while only the waypoint is followed, and clears it alone;
/// it says End Navigation while automation walks a route, and stops that and keeps the waypoint.
#[test]
fn the_foot_says_clear_waypoint_until_a_route_is_walked() {
    use pyreal_horizon::ui::panels::automation::AutomationRequest;
    let state = standing();
    let mut h = with_card(&state);
    assert!(control(&h, "End Navigation").is_none());
    let clear = control(&h, "Clear Waypoint").expect("Clear Waypoint");
    let _ = h.ui.windows.automation.take_requests();
    click(&mut h, &state, middle(clear));
    assert_eq!(h.ui.windows.waypoints.active, None);
    assert!(
        h.ui.windows.automation.take_requests().is_empty(),
        "nothing stopped"
    );

    let mut h = with_card(&state);
    h.ui.windows
        .automation
        .view
        .features
        .entry(BotFeature::CombatRoute)
        .or_default()
        .on = true;
    h.frame(&state);
    assert!(control(&h, "Clear Waypoint").is_none());
    // To Waypoint is walked with no route chosen in the list.
    h.ui.windows.automation.view.combat.hunt.has_route = true;
    let end = control(&h, "End Navigation").expect("End Navigation while a route is walked");
    click(&mut h, &state, middle(end));
    assert!(h.ui.windows.waypoints.active.is_some(), "the waypoint kept");
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [AutomationRequest::EndNavigation],
        "To Waypoint dropped with Hunting a route"
    );
    assert!(!h.ui.windows.automation.view.combat.hunt.has_route);
    h.frame(&state);
    assert!(control(&h, "End Navigation").is_none());
    assert!(
        control(&h, "Clear Waypoint").is_some(),
        "back to Clear Waypoint"
    );
}

/// The interface on the way to Shoushi, its waypoint, as the engine tells it from Start on.
fn on_the_way(state: &GameState) -> Harness {
    let mut h = with_card(state);
    let w = h.ui.windows.waypoints.active.clone().expect("a waypoint");
    h.ui.windows.navigate.journey = Some((&w).into());
    walks(&mut h, true, true);
    h.frame(state);
    h
}

/// Hunting a route `on`, and To Waypoint walked by it.
fn walks(h: &mut Harness, on: bool, to_waypoint: bool) {
    let view = &mut h.ui.windows.automation.view;
    view.features.entry(BotFeature::CombatRoute).or_default().on = on;
    view.combat.hunt.has_route = to_waypoint;
    view.combat.hunt.to_waypoint = to_waypoint;
}

/// On the way to the waypoint, the card, the key and `@travel` open the Navigation window and
/// leave the journey as it is.
#[test]
fn on_the_way_navigate_is_navigation_and_shows_the_journey() {
    let state = standing();
    let mut h = on_the_way(&state);
    assert!(control(&h, "Navigate").is_none());
    let r = control(&h, "Navigation").expect("Navigation in its place");
    let card = outline(&h, "waypoint").expect("the card");
    assert!(card.contains(r.x, r.y) && card.contains(r.right() - 1.0, r.bottom() - 1.0));
    let _ = h.ui.windows.automation.take_requests();
    let _ = h.ui.windows.automation.take_combat_requests();

    let shown = |h: &mut Harness, asked: &[UiRequest], from: &str| {
        assert!(travel_plans(asked).is_empty(), "{from}: {asked:?}");
        let w = &mut h.ui.windows;
        assert!(w.navigate.pending.is_none(), "{from}: nothing planned");
        assert!(w.automation.take_requests().is_empty(), "{from}");
        assert!(w.automation.take_combat_requests().is_empty(), "{from}");
        assert!(w.is_open(WindowId::Navigation), "{from}: the window");
        w.close(WindowId::Navigation);
    };
    let asked = click(&mut h, &state, middle(r));
    shown(&mut h, &asked, "the card");
    h.input
        .actions
        .push(pyreal_client_contract::actions::pyreal::NAVIGATE.0);
    let asked = h.frame(&state).requests;
    shown(&mut h, &asked, "the key");
    for typed in ["", "40.9N 34.9E"] {
        assert_eq!(h.ui.windows.travel_command(typed), "");
        let asked = h.frame(&state).requests;
        shown(&mut h, &asked, typed);
    }
}

/// On the way there the waypoint's beacon stands at the journey's end, the arrows pointing to its
/// next step.
#[test]
fn on_the_way_the_beacon_stands_at_the_journey_s_end() {
    let state = standing();
    let mut h = on_the_way(&state);
    let pillar = pyreal_horizon::ui::waypoint::BeaconStyle::Pillar;
    h.ui.options.waypoint_beacon = pillar;
    h.ui.hud.nav_card = Some(pyreal_horizon::nav_marks::NavCard {
        route: "To Waypoint".into(),
        step: "Waypoint 1 of 4".into(),
        place: None,
        next: None,
        left: None,
        bearing: Some(3.0),
        metres: Some(60.0),
    });
    h.frame(&state);
    let end = h.ui.windows.waypoints.active.clone().expect("a waypoint");
    assert_eq!(h.ui.waypoint_beacon, end.beacon(pillar));
    assert!(h.ui.waypoint_beacon.is_some());
    assert!((h.ui.waypoint_ring.expect("the ring").bearing - 3.0).abs() < 1e-6);
}

/// Navigation is Navigate again once the journey ends, gives up or is stopped, and it is Navigate
/// for a route chosen from the files and for a plan not started.
#[test]
fn navigation_is_navigate_again_when_the_journey_is_over() {
    let state = standing();
    for (on, to_waypoint, when) in [
        (true, false, "at its end, with Hunting a route left on"),
        (false, false, "stopped"),
        (false, true, "planned and not started"),
    ] {
        let mut h = on_the_way(&state);
        walks(&mut h, on, to_waypoint);
        h.frame(&state);
        assert!(control(&h, "Navigation").is_none(), "{when}");
        let r = control(&h, "Navigate").unwrap_or_else(|| panic!("{when}"));
        let asked = click(&mut h, &state, middle(r));
        assert_eq!(travel_plans(&asked).len(), 1, "{when}");
    }
    // End Navigation puts it back at once.
    let mut h = on_the_way(&state);
    let end = control(&h, "End Navigation").expect("End Navigation");
    click(&mut h, &state, middle(end));
    h.frame(&state);
    assert!(control(&h, "Navigate").is_some());
}

/// Another place is navigated to as before while a journey runs, and reads Navigation while the
/// way there is planned, as the walk goes on to it with no press of Start.
#[test]
fn another_place_starts_its_own_journey() {
    let state = standing();
    let mut h = on_the_way(&state);
    h.ui.windows.waypoints.set(Waypoint {
        ns: 41.9,
        ew: 34.9,
        name: Some("Shoushi".into()),
    });
    h.frame(&state);
    let r = control(&h, "Navigate").expect("Navigate for another place of the name");
    let plans = travel_plans(&click(&mut h, &state, middle(r)));
    assert!((plans[0].0 - 41.9).abs() < 1e-6, "{plans:?}");
    h.frame(&state);
    assert!(control(&h, "Navigation").is_some());
}

/// A world that turns Navigate off still lets a journey under way be looked at.
#[test]
fn a_journey_under_way_is_shown_where_the_world_turns_navigate_off() {
    let mut state = standing();
    state.world_policy = denying("travel");
    let mut h = on_the_way(&state);
    let r = control(&h, "Navigation").expect("Navigation");
    click(&mut h, &state, middle(r));
    assert!(h.ui.windows.is_open(WindowId::Navigation));
}

/// A trip stopped with no other way says what stopped it as well as that none was found.
#[test]
fn a_trip_with_no_other_way_says_what_stopped_it() {
    let mut state = standing();
    let mut h = on_the_way(&state);
    let view = &mut h.ui.windows.automation.view;
    view.combat.hunt.trip_again = (
        1,
        "Aun Firanauri the Gate Keeper did not send your character on.".into(),
    );
    walks(&mut h, false, false);
    assert_eq!(travel_plans(&h.frame(&state).requests).len(), 1);
    let name =
        h.ui.windows
            .navigate
            .pending
            .as_ref()
            .map(|p| p.to.name.clone());
    state.travel.answers += 1;
    state.travel.plan = Some(Err("No known route leads into that area.".into()));
    h.frame(&state);
    let note = h.ui.windows.navigation.note.clone().unwrap_or_default();
    let name = name.expect("planned again");
    assert_eq!(
        note,
        format!("Aun Firanauri the Gate Keeper did not send your character on. No route to {name}. No known route leads into that area.")
    );
}

/// RynthNav's `ReplanTrip`: a trip stopped by a portal that refused the character is planned again
/// from where it stands and walked with no press of Start, four times at most, then it says why it
/// stopped. A plan the player asks for begins the count again.
#[test]
fn a_trip_a_portal_stopped_is_planned_again_four_times() {
    let state = standing();
    let mut h = on_the_way(&state);
    let mut stops = 0;
    let mut stop = |h: &mut Harness| {
        stops += 1;
        let view = &mut h.ui.windows.automation.view;
        view.combat.hunt.trip_again = (stops, "Arwic Portal denied entry.".into());
        walks(h, false, false);
        travel_plans(&h.frame(&state).requests).len()
    };
    for n in 1..=4 {
        assert_eq!(stop(&mut h), 1, "time {n}");
        let p = h.ui.windows.navigate.pending.take().expect("planned again");
        assert!(p.start, "and walked");
        assert!(travel_plans(&h.frame(&state).requests).is_empty(), "once");
    }
    assert_eq!(stop(&mut h), 0, "no fifth time");
    let note = h.ui.windows.navigation.note.clone().unwrap_or_default();
    assert_eq!(
        note,
        "Navigation stopped. Arwic Portal denied entry. The route has already been recalculated 4 times."
    );
    h.ui.windows.travel_command("");
    assert_eq!(travel_plans(&h.frame(&state).requests).len(), 1);
    h.ui.windows.navigate.pending = None;
    assert_eq!(stop(&mut h), 1, "a new trip");
}
