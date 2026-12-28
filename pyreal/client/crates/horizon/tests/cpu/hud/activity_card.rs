//! DreamWeave's Activity card and World Event notice on the HUD: where they show, what the town's
//! link and the options do, and an instrument that draws the card for a person to look at.

use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{ChatLine, GameState};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;
use pyreal_plugin_api::{FeatureRule, WorldPolicy};

use crate::Harness;

/// 10:00 AM US Pacific on 2026-12-24, and that day's World Event at 5:30 PM.
const MORNING: u64 = 1_798_135_200;
const DAILY: u64 = 1_798_162_200;

const WARNING: &str =
    "[World Event] A low rumble can be felt coming from Shoushi (33.4S, 72.6E). Roughly a minute out.";
const OPENED: &str =
    "The Thread Gem opens a way into Daiklos Dungeon. It will bring you back 3 more time(s) while the dungeon stands.";

fn on_dreamweave() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        server_id: Some("dreamweave".into()),
        wall: MORNING,
        ..GameState::default()
    }
}

/// A frame in which the server sends `lines`; what the frame asked for.
fn hear(h: &mut Harness, state: &mut GameState, lines: &[&str]) -> Outcome {
    state.new_chat = lines
        .iter()
        .map(|text| ChatLine {
            chat_type: 0,
            text: (*text).to_owned(),
            window: 0,
        })
        .collect();
    let out = h.frame(state);
    state.new_chat.clear();
    out
}

/// The interface on DreamWeave, its settings taken.
fn started(state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.frame(state);
    h.frame(state);
    h
}

fn texts(h: &Harness) -> Vec<&str> {
    h.ui.hud
        .activity_drawn
        .texts
        .iter()
        .map(|(t, _)| t.as_str())
        .collect()
}

fn outline(h: &Harness, name: &str) -> Option<Rect> {
    h.ui.hud
        .layout
        .outlines
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
}

#[test]
fn the_card_shows_a_thread_under_the_radar_with_the_trackers_under_it() {
    let mut state = on_dreamweave();
    let mut h = started(&state);
    h.ui.options.experience_tracker = true;
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.hud.activity_drawn.ground, None, "nothing to show");
    let tracker_alone = outline(&h, "xp-tracker").expect("the experience tracker");
    hear(&mut h, &mut state, &[OPENED]);
    state.in_thread = Some(true);
    hear(
        &mut h,
        &mut state,
        &["Monsters killed 12/35. Boss still remaining."],
    );
    h.frame(&state);
    let ground = h.ui.hud.activity_drawn.ground.expect("the card");
    let (x, y) = pyreal_horizon::ui::panels::tracker::panel_origin(1.0, h.screen);
    assert_eq!((ground.x, ground.y, ground.w), (x, y, 250.0));
    assert_eq!(
        texts(&h),
        [
            "Thread",
            "Daiklos Dungeon",
            "Monsters: 12 of 35",
            "Boss: Alive",
            "Entries left: 3",
            "Closes in: 3 h",
        ]
    );
    assert_eq!(outline(&h, "activity"), Some(ground));
    // The tracker stands under the card.
    let tracker = outline(&h, "xp-tracker").expect("the experience tracker");
    assert_eq!(tracker.y, ground.bottom() + 8.0);
    assert_eq!((tracker.x, tracker.h), (tracker_alone.x, tracker_alone.h));
    // A row's tooltip says what it counts.
    h.move_to(ground.x + 40.0, ground.y + 34.0 + 20.0 + 11.0);
    h.frame(&state);
    h.frame(&state);
    let (title, lines) = h.ui.hud.shown_tip().expect("the row's tooltip");
    assert_eq!(title, "Monsters");
    assert!(
        lines[0].starts_with("Monsters killed, of the number"),
        "{lines:?}"
    );
}

#[test]
fn the_card_is_dreamweave_s_and_goes_with_its_switches() {
    let lines = [OPENED, "Monsters killed 12/35. Boss still remaining."];
    let drawn = |state: &mut GameState, set: &dyn Fn(&mut Harness)| {
        let mut h = started(state);
        set(&mut h);
        h.frame(state);
        hear(&mut h, state, &lines);
        h.frame(state);
        h.ui.hud.activity_drawn.ground.is_some()
    };
    assert!(drawn(&mut on_dreamweave(), &|_| {}));
    // Another server's lines of the same words are not read.
    let mut elsewhere = GameState {
        server_id: None,
        ..on_dreamweave()
    };
    assert!(!drawn(&mut elsewhere, &|_| {}));
    assert!(!drawn(&mut on_dreamweave(), &|h| {
        h.ui.options.server_interfaces = false;
    }));
    assert!(!drawn(&mut on_dreamweave(), &|h| {
        h.ui.options.awareness.activity_card = false;
    }));
    // A world that turns the trackers off has no card.
    let mut policy = WorldPolicy::published(std::collections::BTreeMap::new());
    policy.features.insert("tracker".into(), FeatureRule::Deny);
    let mut denied = GameState {
        world_policy: std::sync::Arc::new(policy),
        ..on_dreamweave()
    };
    assert!(!drawn(&mut denied, &|_| {}));
    // In the HUD Layout editor the card has a box to move it by with nothing to show.
    let state = on_dreamweave();
    let mut h = started(&state);
    assert_eq!(outline(&h, "activity"), None);
    h.ui.windows.open(WindowId::Layout, 0.0);
    h.frame(&state);
    h.frame(&state);
    assert!(outline(&h, "activity").is_some());
    assert_eq!(
        pyreal_horizon::ui::layout::element_title("activity"),
        "Activity"
    );
}

#[test]
fn a_world_event_warning_gives_a_notice_a_chime_and_a_town_that_sets_the_waypoint() {
    let mut state = on_dreamweave();
    let mut h = started(&state);
    let out = hear(&mut h, &mut state, &[WARNING]);
    assert!(out.requests.contains(&UiRequest::ChatAlert));
    let notices: Vec<&str> =
        h.ui.windows
            .tracker
            .notices()
            .iter()
            .map(|(t, _)| t.as_str())
            .collect();
    assert_eq!(
        notices,
        ["A World Event starts near Shoushi in about a minute."]
    );
    h.frame(&state);
    let seen = texts(&h);
    assert_eq!(seen[..2], ["World Event", "Shoushi, 33.4S 72.6E"]);
    assert!(seen.contains(&"Navigate"), "{seen:?}");
    assert_eq!(seen[3], "Starts in: 1:00");
    // The town is a link: its tooltip, and a click sets the waypoint by the event's name.
    let link = h.ui.hud.activity_drawn.link.expect("the town's link");
    h.move_to(link.x + link.w / 2.0, link.y + link.h / 2.0);
    h.frame(&state);
    h.frame(&state);
    let (title, lines) = h.ui.hud.shown_tip().expect("the link's tooltip");
    assert_eq!(
        (title, lines),
        (
            "Set Waypoint",
            &["Click to set the waypoint at Shoushi, 33.4S 72.6E.".to_owned()][..]
        )
    );
    assert_eq!(h.ui.windows.waypoints.active, None);
    h.press();
    let out = h.frame(&state);
    h.release();
    h.frame(&state);
    let w = h.ui.windows.waypoints.active.clone().expect("a waypoint");
    assert_eq!(
        (w.name.as_deref(), w.ns, w.ew),
        (Some("World Event at Shoushi"), -33.4, 72.6)
    );
    let said = out.requests.iter().any(|r| {
        matches!(r, UiRequest::DisplayChatText { text, .. }
            if text == "Waypoint set to World Event at Shoushi at 33.4S 72.6E.")
    });
    assert!(said, "{:?}", out.requests);
    // A right click on the section puts the event away.
    let ground = h.ui.hud.activity_drawn.ground.expect("the card");
    h.move_to(ground.x + 200.0, ground.y + 12.0);
    h.input.down[1] = true;
    h.input.pressed[1] = true;
    h.frame(&state);
    h.input.down[1] = false;
    h.frame(&state);
    assert_eq!(h.ui.hud.activity_drawn.ground, None);
}

#[test]
fn an_event_some_clicks_from_its_town_keeps_its_place_and_way() {
    let far = |words: &str| {
        let mut state = on_dreamweave();
        let mut h = started(&state);
        let line = format!(
            "[World Event] The stones underfoot are humming near a spot 18 clicks from {words}. Roughly a minute out."
        );
        hear(&mut h, &mut state, &[&line]);
        h.frame(&state);
        (h, state)
    };
    let (mut h, state) = far("Shoushi (33.4S, 72.6E)");
    assert_eq!(texts(&h)[..2], ["World Event", "Shoushi, 33.4S 72.6E"]);
    let link = h.ui.hud.activity_drawn.link.expect("the place's link");
    h.move_to(link.x + link.w / 2.0, link.y + link.h / 2.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    let w = h.ui.windows.waypoints.active.clone().expect("a waypoint");
    assert_eq!(w.name.as_deref(), Some("World Event near Shoushi"));
    // With no coordinates the card says how far, and has no link and no Navigate.
    let (h, _) = far("Shoushi");
    let seen = texts(&h);
    assert_eq!(seen[..2], ["World Event", "18 clicks from Shoushi"]);
    assert!(!seen.contains(&"Navigate"), "{seen:?}");
    assert_eq!(h.ui.hud.activity_drawn.link, None);
}

#[test]
fn the_notice_and_the_chime_follow_their_own_options() {
    let told = |set: &dyn Fn(&mut Harness)| {
        let mut state = on_dreamweave();
        let mut h = started(&state);
        set(&mut h);
        h.frame(&state);
        let out = hear(&mut h, &mut state, &[WARNING]);
        h.frame(&state);
        (
            out.requests.contains(&UiRequest::ChatAlert),
            !h.ui.windows.tracker.notices().is_empty(),
            h.ui.hud.activity_drawn.ground.is_some(),
        )
    };
    assert_eq!(told(&|_| {}), (true, true, true));
    assert_eq!(
        told(&|h| h.ui.options.awareness.event_sound = false),
        (false, true, true)
    );
    // Without notices the card still follows the event.
    assert_eq!(
        told(&|h| h.ui.options.awareness.event_notices = false),
        (false, false, true)
    );
    // Without the card the notice's part of it shows until the event starts.
    assert_eq!(
        told(&|h| h.ui.options.awareness.activity_card = false),
        (true, true, true)
    );
    assert_eq!(
        told(&|h| h.ui.options.server_interfaces = false),
        (false, false, false)
    );
}

fn control(h: &Harness, label: &str) -> Rect {
    h.ui.windows
        .options_page
        .control(label)
        .unwrap_or_else(|| panic!("no control {label:?}"))
}

/// Scroll the options page's list from its top until `label` is wholly in it.
fn scroll_to(h: &mut Harness, state: &GameState, label: &str) {
    let page = h.ui.windows.options_page.tab;
    h.ui.windows.options_page.scroll[page] = 0.0;
    h.frame(state);
    for _ in 0..200 {
        let list = control(h, "list");
        if let Some(r) = h.ui.windows.options_page.control(label) {
            if r.y >= list.y && r.bottom() <= list.bottom() {
                return;
            }
        }
        h.ui.windows.options_page.scroll[page] += 20.0;
        h.frame(state);
    }
    panic!("{label:?} never came into view");
}

fn click_at(h: &mut Harness, state: &GameState, x: f32, y: f32) -> Outcome {
    h.move_to(x, y);
    h.press();
    let mut out = h.frame(state);
    h.release();
    out.settings.extend(h.frame(state).settings);
    out
}

/// The interface with Settings open on its Interface tab.
fn interface_options(state: &GameState) -> Harness {
    let mut h = Harness::new(Default::default());
    h.frame(state);
    h.ui.windows.open(WindowId::Options, -1.0);
    h.frame(state);
    let tab = control(&h, "Interface");
    click_at(&mut h, state, tab.x + tab.w / 2.0, tab.y + tab.h / 2.0);
    h
}

#[test]
fn the_card_s_three_options_stand_under_dreamweave_s_switch_with_their_tooltips() {
    let state = on_dreamweave();
    let mut h = interface_options(&state);
    for (caption, key, tip) in [
        (
            "Show Activity Card",
            "activity-card",
            "Shows a card under the radar with where your Thread or a World Event stands",
        ),
        (
            "Show World Event Notices",
            "world-event-notices",
            "Shows a notice when a World Event is announced",
        ),
        (
            "Play a Sound for World Events",
            "world-event-sound",
            "Plays the chat alert chime when a World Event is announced.",
        ),
    ] {
        scroll_to(&mut h, &state, caption);
        let r = control(&h, caption);
        let list = control(&h, "list");
        h.move_to(list.x + 46.0, r.y + r.h / 2.0);
        h.frame(&state);
        let (title, lines) = h.ui.windows.tip().expect("the row's tooltip");
        assert_eq!(title, caption);
        assert!(lines[0].starts_with(tip), "{lines:?}");
        let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
        assert_eq!(out.settings, [(key.to_owned(), "false".to_owned())]);
    }
    // With the switch off, and on another server, the rows are gone.
    h.ui.options.server_interfaces = false;
    h.frame(&state);
    h.frame(&state);
    assert!(h
        .ui
        .windows
        .options_page
        .control("Show Activity Card")
        .is_none());
    // The settings file keeps each, and a file without them has them on.
    use pyreal_horizon::options::HorizonOptions;
    let read = HorizonOptions::parse(
        "activity-card=false\nworld-event-notices=false\nworld-event-sound=false\n",
    );
    let a = read.awareness;
    assert!(!a.activity_card && !a.event_notices && !a.event_sound);
    let a = HorizonOptions::parse(&read.to_text()).awareness;
    assert!(!a.activity_card && !a.event_notices && !a.event_sound);
    let a = HorizonOptions::default().awareness;
    assert!(a.activity_card && a.event_notices && a.event_sound);
}

#[test]
fn find_a_feature_has_the_card_and_the_notices_on_dreamweave() {
    use pyreal_horizon::ui::panels::find_feature::catalog::{search, CATALOG};
    for (words, id) in [
        ("activity card", "py.dreamweave-activity-card"),
        ("thread", "py.dreamweave-activity-card"),
        ("world event", "py.dreamweave-event-notices"),
    ] {
        let hits = search(&CATALOG, words);
        let entry = hits
            .iter()
            .map(|(e, _)| e)
            .find(|e| e.id == id)
            .unwrap_or_else(|| panic!("{words} finds {id}"));
        assert!(entry.on(Some("dreamweave"), true));
        assert!(!entry.on(Some("dreamweave"), false), "under the switch");
        assert!(!entry.on(None, true));
    }
}

/// Draws the card in each of its states with the interface's own art, into `PYREAL_UI_SHOTS`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_activity_card_for_a_person_to_look_at() {
    use pyreal_horizon::ui::waypoint::Waypoint;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    pyreal_client_contract::options::store::init();
    let art = std::sync::Arc::new(pyreal_horizon::art::Art::new(std::sync::Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let sample = || {
        let mut state = GameState::preview();
        state.in_world = true;
        state.connected = true;
        state.server_id = Some("dreamweave".into());
        state.wall = MORNING;
        state.new_chat.clear();
        state.here = Some((-33.4, 72.6));
        state.in_dungeon = false;
        state
    };
    let new = |state: &GameState| {
        let mut h = Harness {
            ui: pyreal_horizon::ui::HorizonUi::new(
                std::sync::Arc::clone(&art),
                pyreal_horizon::options::HorizonOptions {
                    rynthsuite: true,
                    ..Default::default()
                },
            ),
            list: pyreal_horizon::draw::DrawList::default(),
            input: pyreal_horizon::ui::input::InputFrame::default(),
            screen: (1920.0, 1080.0),
        };
        h.frame(state);
        h.frame(state);
        h
    };
    let part = Some(Rect::new(1560.0, 0.0, 360.0, 760.0));
    let shot = |h: &mut Harness, state: &GameState, name: &str| {
        for _ in 0..3 {
            h.frame(state);
        }
        crate::ui_shots::write_part(&dir.join(format!("{name}.png")), h, &art, part);
    };

    // A Thread in mid run, a Gambler's Cache wave in it, then cleared.
    let mut state = sample();
    state.in_dungeon = true;
    let mut h = new(&state);
    hear(
        &mut h,
        &mut state,
        &["dyndungeonsurveycount - 3 solves (1798131600)\"Dynamic Dungeons: filed surveys inside the current window (server-incremented).\" -1 0"],
    );
    hear(
        &mut h,
        &mut state,
        &["The Thread Gem opens a way into Daiklos Dungeon. It will bring you back 2 more time(s) while the dungeon stands."],
    );
    state.in_thread = Some(true);
    h.ui.time += 4_800.0;
    hear(
        &mut h,
        &mut state,
        &["Monsters killed 12/35. Boss still remaining."],
    );
    shot(&mut h, &state, "activity-thread");
    hear(
        &mut h,
        &mut state,
        &["Tester deepens the Gambler's Cache. Wave 2 of 4 pours through the portals! Clear it within 75 seconds!"],
    );
    h.ui.time += 27.0;
    shot(&mut h, &state, "activity-thread-wave");
    h.ui.time += 53.0;
    hear(
        &mut h,
        &mut state,
        &["Wave 2 of 4 cleared. The prize may grow. Use the cache to deepen again or take your winnings."],
    );
    hear(
        &mut h,
        &mut state,
        &[
            "Daiklos Dungeon is cleared. Your gem will bring you back if you fall; it crumbles when you leave by recall or the exit portal.",
            "Your survey is filed. The ledger counts 4 under your name today.",
            "Your Thread Cache has formed nearby.",
        ],
    );
    shot(&mut h, &state, "activity-thread-cleared");

    // An unfinished Thread left empty: the reckoned time, then the server's.
    let mut state = sample();
    state.fellowship.clear();
    state.in_dungeon = true;
    let mut h = new(&state);
    hear(
        &mut h,
        &mut state,
        &["The Thread Gem opens a way into Blighted Rank Moarsman Tunnels. It will bring you back 4 more time(s) while the dungeon stands."],
    );
    state.in_thread = Some(true);
    hear(
        &mut h,
        &mut state,
        &["Monsters killed 7/69. Boss still remaining."],
    );
    state.own_deaths = vec![None];
    h.frame(&state);
    state.own_deaths.clear();
    state.in_thread = Some(false);
    state.in_dungeon = false;
    h.frame(&state);
    h.ui.time += 110.0;
    shot(&mut h, &state, "activity-thread-left");
    h.ui.time += 190.0;
    hear(
        &mut h,
        &mut state,
        &["Your Thread in Blighted Rank Moarsman Tunnels collapses in 5 minutes. Use your Thread Gem to step back in before then."],
    );
    h.ui.time += 60.0;
    shot(&mut h, &state, "activity-thread-collapsing");

    // The daily World Event's countdown.
    let mut state = sample();
    state.wall = DAILY - 24 * 60;
    let mut h = new(&state);
    shot(&mut h, &state, "activity-daily");

    // A World Event from its warning to the claim, the character at it.
    let mut state = sample();
    state.here = Some((-30.0, 70.0));
    let mut h = new(&state);
    hear(&mut h, &mut state, &[WARNING]);
    // The notice at the top of the screen, then the card once it has faded.
    h.ui.time += 2.0;
    let whole = Some(Rect::new(480.0, 0.0, 1440.0, 760.0));
    for _ in 0..3 {
        h.frame(&state);
    }
    crate::ui_shots::write_part(&dir.join("activity-event-notice.png"), &h, &art, whole);
    h.ui.time += 15.0;
    shot(&mut h, &state, "activity-event-warning");
    // The town's link pointed at, then clicked: the Navigation card over the Activity card.
    let link = h.ui.hud.activity_drawn.link.expect("the town's link");
    h.move_to(link.x + 30.0, link.y + link.h / 2.0);
    shot(&mut h, &state, "activity-event-link");
    h.press();
    h.frame(&state);
    h.release();
    h.move_to(900.0, 500.0);
    shot(&mut h, &state, "activity-event-waypoint");
    h.ui.windows.waypoints.clear();
    state.here = Some((-33.4, 72.6));
    h.ui.time += 75.0;
    hear(
        &mut h,
        &mut state,
        &["[World Event] Slay the Champion at Shoushi (33.4S, 72.6E) - the Bonehides and the Ghosts pour in!"],
    );
    h.ui.time += 300.0;
    hear(
        &mut h,
        &mut state,
        &[
            "[World Event] Marrow the Tall has arrived at Shoushi (33.4S, 72.6E)!",
            "[World Event] Slay the Champion at Shoushi (33.4S, 72.6E): Marrow the Tall still stands. Wave 13. 9m57s remain.",
        ],
    );
    h.ui.time += 8.0;
    hear(
        &mut h,
        &mut state,
        &["[World Event] Marrow the Tall is at 50% health!"],
    );
    shot(&mut h, &state, "activity-event-running");
    state.own_deaths = vec![None];
    h.frame(&state);
    state.own_deaths.clear();
    state.here = Some((-30.0, 70.0));
    h.ui.time += 30.0;
    shot(&mut h, &state, "activity-event-death");
    state.here = Some((-33.4, 72.6));
    h.ui.time += 20.0;
    hear(
        &mut h,
        &mut state,
        &["[World Event] Marrow the Tall has been slain at Shoushi (33.4S, 72.6E)! Brisa struck the final blow. Most kills: Brisa (56). 27 defenders took part."],
    );
    h.ui.time += 48.0;
    shot(&mut h, &state, "activity-event-claim");
    hear(
        &mut h,
        &mut state,
        &["You were present for 100% of the event. Your Event Crate carries a 2x reward."],
    );
    shot(&mut h, &state, "activity-event-paid");

    // The Battle heard from inside a Thread, with a waypoint and the experience tracker.
    let mut state = sample();
    state.in_dungeon = true;
    let mut h = new(&state);
    h.ui.options.experience_tracker = true;
    h.ui.windows.waypoints.set(Waypoint {
        ns: 45.0,
        ew: 40.0,
        name: Some("Drift Network".into()),
    });
    hear(&mut h, &mut state, &[OPENED]);
    state.in_thread = Some(true);
    h.ui.time += 900.0;
    hear(
        &mut h,
        &mut state,
        &[
            "Monsters killed 21/35. Boss still remaining.",
            "[World Event] The Battle at Yaraq (21.6S, 1.8W): The warbands clash. The warlords step through in 3:59. Wave 5. 9m58s remain.",
        ],
    );
    h.ui.time += 31.0;
    for _ in 0..3 {
        h.frame(&state);
    }
    let tall = Some(Rect::new(1560.0, 0.0, 360.0, 1000.0));
    crate::ui_shots::write_part(&dir.join("activity-event-and-thread.png"), &h, &art, tall);

    // The options, their section scrolled into the page.
    let state = sample();
    let mut h = new(&state);
    h.ui.windows.open(WindowId::Options, -1.0);
    h.frame(&state);
    let tab = control(&h, "Interface");
    click_at(&mut h, &state, tab.x + tab.w / 2.0, tab.y + tab.h / 2.0);
    scroll_to(&mut h, &state, "Play a Sound for World Events");
    let r = control(&h, "Play a Sound for World Events");
    let list = control(&h, "list");
    h.move_to(list.x + 46.0, r.y + r.h / 2.0);
    for _ in 0..30 {
        h.frame(&state);
    }
    crate::ui_shots::write(&dir.join("activity-options.png"), &h, &art);
}
