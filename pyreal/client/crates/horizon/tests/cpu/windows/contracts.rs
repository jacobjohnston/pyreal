//! The Journal's Contracts tab: the chosen contract's places outdoors are links, and a click on
//! one sets the waypoint there under the contact's or the contract's name.

use pyreal_client_contract::view::ContractEntry;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::kit::BODY_TOP;
use pyreal_horizon::ui::panels::WindowId;

use crate::Harness;

/// A contract with its contact outdoors and its quest area, and one whose contact is indoors.
fn holding_contracts() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        contracts: vec![
            ContractEntry {
                contract_id: 5,
                name: "Reign of Terror".into(),
                status: "In Progress".into(),
                contact: "Holtburg Sentry".into(),
                contact_location: Some("42.2N, 33.6E".into()),
                contact_at: Some((42.2, 33.6)),
                area_location: Some("41.4S, 35.0W".into()),
                area_at: Some((-41.4, -35.0)),
                ..ContractEntry::default()
            },
            ContractEntry {
                contract_id: 6,
                name: "Hunting Aun Ralirea".into(),
                status: "In Progress".into(),
                contact: "Ralirea Scout".into(),
                contact_location: Some("Indoors".into()),
                ..ContractEntry::default()
            },
        ],
        ..GameState::default()
    }
}

fn opened(state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.frame(state);
    h.ui.windows.open(WindowId::Journal, 0.0);
    for _ in 0..12 {
        h.frame(state);
    }
    h
}

fn body(h: &Harness) -> Rect {
    let w =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Journal)
            .map(|(_, r)| r)
            .expect("the Journal is open");
    Rect::new(
        w.x + 12.0,
        w.y + BODY_TOP,
        w.w - 24.0,
        w.h - BODY_TOP - 10.0,
    )
}

fn click(h: &mut Harness, state: &GameState, (x, y): (f32, f32)) {
    h.move_to(x, y);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
    h.frame(state);
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// Choose the contract on list row `row`, under the tabs.
fn choose(h: &mut Harness, state: &GameState, row: usize) {
    let b = body(h);
    #[allow(clippy::cast_precision_loss)]
    let y = b.y + 34.0 + 42.0 * row as f32 + 20.0;
    click(h, state, (b.x + 40.0, y));
}

#[test]
fn a_click_on_the_contact_s_place_sets_the_waypoint_there_under_the_contact_s_name() {
    let state = holding_contracts();
    let mut h = opened(&state);
    choose(&mut h, &state, 0);
    let places = h.ui.windows.contract_places.clone();
    assert_eq!(
        places.iter().map(|(_, at)| *at).collect::<Vec<_>>(),
        vec![(42.2, 33.6), (-41.4, -35.0)],
        "the contact's place, then the quest area"
    );
    assert!(h.ui.windows.waypoints.active.is_none());
    click(&mut h, &state, centre(places[0].0));
    let w = h.ui.windows.waypoints.active.clone().expect("a waypoint");
    assert_eq!(
        (w.ns, w.ew, w.name.as_deref()),
        (42.2, 33.6, Some("Holtburg Sentry"))
    );
}

#[test]
fn a_click_on_the_quest_area_sets_the_waypoint_there_under_the_contract_s_name() {
    let state = holding_contracts();
    let mut h = opened(&state);
    choose(&mut h, &state, 0);
    let area = h.ui.windows.contract_places[1].0;
    click(&mut h, &state, centre(area));
    let w = h.ui.windows.waypoints.active.clone().expect("a waypoint");
    assert_eq!(
        (w.ns, w.ew, w.name.as_deref()),
        (-41.4, -35.0, Some("Reign of Terror"))
    );
}

#[test]
fn a_contact_indoors_is_no_link_and_sets_no_waypoint() {
    let state = holding_contracts();
    let mut h = opened(&state);
    choose(&mut h, &state, 1);
    assert!(h.ui.windows.contract_places.is_empty());
    // Where its place is written: the third row of facts beside the labels.
    let b = body(&h);
    let pane_x = b.x + b.w * 0.42 + 12.0;
    for y in (0..120).step_by(6) {
        #[allow(clippy::cast_precision_loss)]
        click(&mut h, &state, (pane_x + 150.0, b.y + 50.0 + y as f32));
    }
    assert!(h.ui.windows.waypoints.active.is_none());
}

#[test]
fn in_exploration_mode_the_places_are_no_links() {
    let state = GameState {
        explore: Some(pyreal_client_runtime::explore::ExploreView::default()),
        ..holding_contracts()
    };
    let mut h = opened(&state);
    assert!(h.ui.windows.waypoints.exploring());
    assert!(h.ui.windows.is_open(WindowId::Journal));
    choose(&mut h, &state, 0);
    assert!(h.ui.windows.contract_places.is_empty());
    assert!(h.ui.windows.waypoints.active.is_none());
}
