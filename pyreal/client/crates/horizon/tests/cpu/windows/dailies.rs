//! The Dailies view of the DreamWeave window's Quests page: offered there and not in the Journal,
//! its timers read quietly when it comes on show and at most once a minute, the answer shown by
//! activity, and each row's way to its place.

use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::{ChatLine, GameState};
use pyreal_horizon::ui::panels::dreamweave::native::{
    DAILIES_VIEW, MULE_PAGE, QUESTS_PAGE, QUEST_VIEWS,
};
use pyreal_horizon::ui::panels::{JournalTab, WindowId};
use pyreal_horizon::ui::Outcome;

use crate::Harness;

/// 2026-12-24 20:00 US Eastern, in Unix seconds.
const WALL: u64 = 1_798_160_400;

fn on(server: Option<&str>) -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        level: 120,
        clock: 5_000.0,
        wall: WALL,
        server_id: server.map(Into::into),
        ..GameState::default()
    }
}

/// The DreamWeave window's page and the Quests page's view brought up.
fn show(h: &mut Harness, page: usize, view: usize) {
    let dw = &mut h.ui.windows.dreamweave;
    (dw.page, dw.quest_view) = (page, view);
}

/// The DreamWeave window opened on its Quests page's Dailies view; every frame's outcome.
fn open_on_dailies(h: &mut Harness, state: &GameState) -> Vec<Outcome> {
    let mut outs = vec![h.frame(state)];
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    show(h, QUESTS_PAGE, DAILIES_VIEW);
    outs.extend((0..3).map(|_| h.frame(state)));
    outs
}

/// How many times `/myquests` was sent in `outs`.
fn asked(outs: &[Outcome]) -> usize {
    outs.iter()
        .flat_map(|o| &o.requests)
        .filter(|r| matches!(r, UiRequest::ChatLine { text, .. } if text == "/myquests"))
        .count()
}

/// Where the view drew the part called `name`.
fn part(h: &Harness, name: &str) -> Option<Rect> {
    let parts = h.ui.windows.dailies_parts();
    parts.iter().find(|(n, _)| n == name).map(|(_, r)| *r)
}

/// A click in the middle of `r`; the outcomes of its frames and the two after.
fn click(h: &mut Harness, state: &GameState, r: Rect) -> Vec<Outcome> {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.press();
    let mut outs = vec![h.frame(state)];
    h.release();
    outs.extend((0..3).map(|_| h.frame(state)));
    outs
}

/// A `/myquests` line for a 20 hour timer with `left` seconds to run.
fn timer_line(name: &str, left: u64) -> String {
    format!("{name} - 2 solves ({})\"\" -1 72000", WALL - 72_000 + left)
}

/// The world's answer to the open ask: `lines`, and the frames for it to settle.
fn answer(h: &mut Harness, state: &mut GameState, lines: &[String]) {
    state.new_chat = lines
        .iter()
        .map(|text| ChatLine {
            chat_type: 0,
            text: text.clone(),
            window: 0,
        })
        .collect();
    h.frame(state);
    state.new_chat.clear();
    for _ in 0..80 {
        h.frame(state);
    }
}

#[test]
fn the_quests_page_offers_the_dailies_view_between_find_quests_and_quest_stamps() {
    assert_eq!(QUEST_VIEWS[DAILIES_VIEW - 1], "Find Quests");
    assert_eq!(QUEST_VIEWS[DAILIES_VIEW], "Dailies");
    assert_eq!(QUEST_VIEWS[DAILIES_VIEW + 1], "Quest Stamps");
    let state = on(Some("dreamweave"));
    let mut h = Harness::with_built_in_art();
    open_on_dailies(&mut h, &state);
    let all = part(&h, "All").expect("the view");
    // Its name in the row of views is pressed from the Tracked view.
    show(&mut h, QUESTS_PAGE, 0);
    h.frame(&state);
    assert!(h.ui.windows.dailies_parts().is_empty(), "not on show");
    let window =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::DreamWeave)
            .map(|(_, r)| r)
            .expect("the window");
    let row = all.y - 20.0;
    let mut x = window.x + 8.0;
    while h.ui.windows.dreamweave.quest_view != DAILIES_VIEW && x < window.right() {
        click(&mut h, &state, Rect::new(x, row, 0.0, 0.0));
        x += 12.0;
    }
    assert_eq!(h.ui.windows.dreamweave.quest_view, DAILIES_VIEW);
    h.frame(&state);
    assert!(part(&h, "All").is_some() && part(&h, "Unbidden Doors").is_some());
}

#[test]
fn the_dailies_view_is_drawn_on_dreamweave_alone_while_its_interface_is_shown() {
    let state = on(Some("dreamweave"));
    let mut h = Harness::with_built_in_art();
    open_on_dailies(&mut h, &state);
    assert!(part(&h, "All").is_some() && part(&h, "Unbidden Doors").is_some());
    for server in [None, Some("frostfell")] {
        let state = on(server);
        let mut h = Harness::with_built_in_art();
        let outs = open_on_dailies(&mut h, &state);
        assert!(h.ui.windows.dailies_parts().is_empty(), "{server:?}");
        assert_eq!(asked(&outs), 0, "{server:?}");
    }
    let mut h = Harness::new(HorizonOptions {
        server_interfaces: false,
        ..HorizonOptions::default()
    });
    let outs = open_on_dailies(&mut h, &state);
    assert!(h.ui.windows.dailies_parts().is_empty());
    assert_eq!(asked(&outs), 0);
}

#[test]
fn the_journal_has_no_dailies_tab_on_dreamweave() {
    // The Journal's tabs on DreamWeave are those of any other server, and none is the dailies'.
    let tabs = |server: Option<&str>| {
        let state = on(server);
        let mut h = Harness::with_built_in_art();
        h.frame(&state);
        h.ui.windows.open(WindowId::Journal, 0.0);
        h.frame(&state);
        (h.ui.windows.journal_tabs(), h)
    };
    let (elsewhere, _) = tabs(None);
    let (here, mut h) = tabs(Some("dreamweave"));
    assert_eq!(here, elsewhere);
    assert!(here.contains(&JournalTab::Timers));
    // Each of its tabs shown in turn draws nothing of the dailies and reads no timers for them.
    let state = on(Some("dreamweave"));
    for tab in here {
        h.ui.windows.show_journal_tab(tab);
        let outs: Vec<Outcome> = (0..90).map(|_| h.frame(&state)).collect();
        assert_eq!(h.ui.windows.journal_page(), tab);
        assert!(h.ui.windows.dailies_parts().is_empty(), "{tab:?}");
        assert_eq!(asked(&outs), 0, "{tab:?}");
    }
}

#[test]
fn the_timers_are_read_once_when_the_view_comes_on_show_and_not_again_within_the_minute() {
    let state = on(Some("dreamweave"));
    let mut h = Harness::new(HorizonOptions::default());
    // Another view of the Quests page asks nothing, with the Journal shut.
    let mut outs = vec![h.frame(&state)];
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    show(&mut h, QUESTS_PAGE, 0);
    outs.extend((0..3).map(|_| h.frame(&state)));
    assert_eq!(asked(&outs), 0);
    assert!(!h.ui.windows.is_open(WindowId::Journal));
    show(&mut h, QUESTS_PAGE, DAILIES_VIEW);
    let mut outs: Vec<Outcome> = (0..600).map(|_| h.frame(&state)).collect();
    assert_eq!(asked(&outs), 1, "once, and never on a timer");
    // To another view, to another page and back within the minute.
    show(&mut h, QUESTS_PAGE, 0);
    outs = (0..3).map(|_| h.frame(&state)).collect();
    show(&mut h, MULE_PAGE, DAILIES_VIEW);
    outs.extend((0..3).map(|_| h.frame(&state)));
    show(&mut h, QUESTS_PAGE, DAILIES_VIEW);
    outs.extend((0..3).map(|_| h.frame(&state)));
    assert_eq!(asked(&outs), 0);
    // Shut and opened again after the minute.
    h.ui.windows.toggle(WindowId::DreamWeave, 0.0);
    outs = (0..3_600).map(|_| h.frame(&state)).collect();
    assert_eq!(asked(&outs), 0, "nothing while it is shut");
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    outs = (0..3).map(|_| h.frame(&state)).collect();
    assert_eq!(asked(&outs), 1);
}

#[test]
fn a_world_that_shows_the_answer_in_chat_is_asked_by_refresh_alone() {
    let mut state = on(Some("dreamweave"));
    let mut policy = pyreal_plugin_api::WorldPolicy::unpublished();
    policy.features.insert(
        "quiet_replies".to_owned(),
        pyreal_plugin_api::FeatureRule::Deny,
    );
    state.world_policy = std::sync::Arc::new(policy);
    let mut h = Harness::with_built_in_art();
    let outs = open_on_dailies(&mut h, &state);
    assert_eq!(asked(&outs), 0);
    let refresh = part(&h, "Refresh").expect("Refresh");
    assert_eq!(asked(&click(&mut h, &state, refresh)), 1);
}

#[test]
fn the_window_s_refresh_reads_the_timers_on_the_dailies_view_alone() {
    let mut state = on(Some("dreamweave"));
    let mut policy = pyreal_plugin_api::WorldPolicy::unpublished();
    policy.features.insert(
        "quiet_replies".to_owned(),
        pyreal_plugin_api::FeatureRule::Deny,
    );
    state.world_policy = std::sync::Arc::new(policy);
    let mut h = Harness::with_built_in_art();
    open_on_dailies(&mut h, &state);
    // The window's reads are let go, so its Refresh is not busy.
    for _ in 0..400 {
        h.ui.windows.dreamweave.wanted.clear();
        h.frame(&state);
    }
    let window =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::DreamWeave)
            .map(|(_, r)| r)
            .expect("the window");
    // Refresh, at the right of the window's header.
    let refresh = Rect::new(window.right() - 68.0, window.y + 54.0, 0.0, 0.0);
    show(&mut h, QUESTS_PAGE, 0);
    assert_eq!(asked(&click(&mut h, &state, refresh)), 0, "another view");
    show(&mut h, QUESTS_PAGE, DAILIES_VIEW);
    h.frame(&state);
    assert_eq!(asked(&click(&mut h, &state, refresh)), 1);
    for _ in 0..400 {
        h.ui.windows.dreamweave.wanted.clear();
        h.frame(&state);
    }
    assert_eq!(
        asked(&click(&mut h, &state, refresh)),
        0,
        "within the minute"
    );
}

#[test]
fn the_answer_fills_the_rows_and_ready_now_lists_what_can_be_done() {
    let mut state = on(Some("dreamweave"));
    let mut h = Harness::with_built_in_art();
    let outs = open_on_dailies(&mut h, &state);
    assert_eq!(asked(&outs), 1);
    assert!(
        part(&h, "Unbidden Door, Holtburg: Not known").is_some(),
        "nothing is called ready before the quests are read"
    );
    answer(
        &mut h,
        &mut state,
        &[
            timer_line("holtburgunbiddendoor", 11_520),
            timer_line("yaraqunbiddendoor", 0),
            "shoushiunbiddendoorkills - 9 solves (5)\"\" 15 0".to_owned(),
        ],
    );
    assert!(part(&h, "Unbidden Door, Holtburg: 3h 12m").is_some());
    assert!(part(&h, "Unbidden Door, Yaraq: Ready").is_some());
    assert!(part(&h, "Unbidden Door, Shoushi: Ready").is_some());
    assert!(part(&h, "Daily Reset in 4h").is_some());
    assert!(part(&h, "World Event in 30m").is_some());
    // 86 activities less the one waiting, the three with no timer, the two of the day and
    // those above level 120.
    let ready =
        h.ui.windows
            .dailies_parts()
            .iter()
            .find(|(n, _)| n.starts_with("Ready Now ("))
            .map(|(n, r)| (n.clone(), *r))
            .expect("the view");
    click(&mut h, &state, ready.1);
    h.frame(&state);
    assert!(part(&h, "Unbidden Door, Yaraq: Ready").is_some());
    assert!(part(&h, "Unbidden Door, Holtburg: 3h 12m").is_none());
    assert!(part(&h, "Hunter Camps").is_none(), "nothing of it is ready");
}

#[test]
fn a_row_above_the_character_s_level_says_so_in_red_in_its_tooltip() {
    let mut state = on(Some("dreamweave"));
    state.level = 1;
    let mut h = Harness::with_built_in_art();
    open_on_dailies(&mut h, &state);
    let parts = h.ui.windows.dailies_parts();
    let low = parts.iter().find(|(n, _)| n.contains(": Level "));
    let r = low.expect("a row above level 1").1;
    h.move_to(r.x + 40.0, r.y + r.h / 2.0);
    h.frame(&state);
    h.frame(&state);
    let (_, says) = h.ui.windows.tip().expect("the row's tooltip");
    let at = says
        .iter()
        .position(|l| l.starts_with("Your character is below level"));
    let colours = h.ui.windows.tip_line_colours();
    assert_eq!(colours[at.expect("the warning")], 0xFFE8_8A7A);
    assert_eq!(colours.iter().filter(|c| **c != 0).count(), 1);
}

#[test]
fn a_row_s_place_sets_the_waypoint_and_a_hub_row_s_button_recalls_there() {
    let state = on(Some("dreamweave"));
    let mut h = Harness::with_built_in_art();
    open_on_dailies(&mut h, &state);
    let place = part(&h, "Place: Unbidden Door, Holtburg").expect("the place");
    click(&mut h, &state, place);
    let way = h.ui.windows.waypoints.active.clone().expect("a waypoint");
    assert_eq!((way.ns, way.ew), (41.9, 33.5));
    assert_eq!(way.name.as_deref(), Some("Unbidden Door, Holtburg"));
    let go = part(&h, "Go: The Unanswered Rookery").expect("its button");
    let outs = click(&mut h, &state, go);
    let typed: Vec<&String> = outs.iter().flat_map(|o| &o.chat).collect();
    assert_eq!(typed, ["/dn"]);
}

#[test]
fn the_standing_in_the_catalog_s_quests_is_asked_when_the_view_comes_on_show_and_no_more_than_thrice(
) {
    use pyreal_horizon::ui::panels::dreamweave::quests::{CatalogEntry, Status, REQUEST};
    let state = GameState {
        player_id: Some(pyreal_primitives::ObjectId(0x5000_0001)),
        ..on(Some("dreamweave"))
    };
    let mut h = Harness::new(HorizonOptions::default());
    // In the world a while: the tracker is subscribed, and the server answers in version 5.
    for _ in 0..300 {
        h.frame(&state);
    }
    let tracker = &mut h.ui.windows.dreamweave.quests;
    assert!(tracker.subscribed);
    tracker.version = 5;
    tracker.catalog.held = Some([7; 8]);
    tracker.catalog.entries = vec![CatalogEntry::default()];
    tracker.catalog.status = vec![None];
    let requests = |outs: &[Outcome]| {
        outs.iter()
            .flat_map(|o| &o.requests)
            .filter(
                |r| matches!(r, UiRequest::DreamWeaveMessage(m) if m[..4] == REQUEST.to_le_bytes()),
            )
            .count()
    };
    let shut: Vec<Outcome> = (0..600).map(|_| h.frame(&state)).collect();
    assert_eq!(requests(&shut), 0, "nothing while the view is not on show");
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    show(&mut h, QUESTS_PAGE, DAILIES_VIEW);
    let first: Vec<Outcome> = (0..60).map(|_| h.frame(&state)).collect();
    assert_eq!(requests(&first), 1, "at once");
    // No standing came: twice more, seven seconds apart, and then no more.
    let later: Vec<Outcome> = (0..3_000).map(|_| h.frame(&state)).collect();
    assert_eq!(requests(&later), 2);
    // With a standing held, one ask each time the view comes on show.
    h.ui.windows.dreamweave.quests.catalog.status = vec![Some(Status::default())];
    show(&mut h, QUESTS_PAGE, 0);
    h.frame(&state);
    show(&mut h, QUESTS_PAGE, DAILIES_VIEW);
    let again: Vec<Outcome> = (0..3_000).map(|_| h.frame(&state)).collect();
    assert_eq!(requests(&again), 1);
}
