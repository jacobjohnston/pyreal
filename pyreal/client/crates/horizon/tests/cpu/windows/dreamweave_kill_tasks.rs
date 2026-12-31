//! DreamWeave's kill tasks, a random quest's offer and the parts of a step, from the messages the
//! server sends to what the window and the Activity card show and ask for.

use pyreal_client_contract::UiRequest;
use pyreal_client_model::server_feed::FeedMessage;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::dreamweave::native::kill_tasks_page::{
    DIRECTIONS, HIDE, SHOW, SHOW_ON_CARD, STOP,
};
use pyreal_horizon::ui::panels::dreamweave::native::{KILL_TASKS_VIEW, PINS_VIEW, QUESTS_PAGE};
use pyreal_horizon::ui::panels::dreamweave::quests::{
    nav_guide, nav_numbered, op, part_page, request, NAV_ROUTE, UPDATE,
};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;

use crate::Harness;

const NOW: u32 = 1_798_135_200;

fn on() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        server_id: Some("dreamweave".into()),
        player_id: Some(ObjectId(0x5000_0001)),
        wall: u64::from(NOW),
        level: 126,
        ..GameState::default()
    }
}

fn text(b: &mut Vec<u8>, s: &str) {
    b.extend(u16::try_from(s.len()).unwrap().to_le_bytes());
    b.extend(s.as_bytes());
}

fn block(b: &mut Vec<u8>, inner: &[u8]) {
    b.extend(u16::try_from(inner.len()).unwrap().to_le_bytes());
    b.extend(inner);
}

fn head(version: u8, kind: u8, count: usize) -> Vec<u8> {
    let mut b = vec![version, 0, 0, 0, kind, 0];
    b.extend(u16::try_from(count).unwrap().to_le_bytes());
    b.extend(NOW.to_le_bytes());
    b
}

/// A task: its id and title, state, flags, NPC, words, when it opens again, and its counts.
type Task<'a> = (
    &'a str,
    u8,
    u8,
    &'a str,
    &'a str,
    u32,
    &'a [(u16, u16, &'a str)],
);

/// A list of `tasks`, or a change of them.
fn tasks(whole: bool, tasks: &[Task<'_>]) -> Vec<u8> {
    let mut b = head(10, 8, tasks.len());
    b.extend([0, u8::from(whole)]);
    for (id, state, flags, npc, words, wait, counters) in tasks {
        let mut e = vec![*state, *flags];
        for t in [NOW - 60, 0, if *wait == 0 { 0 } else { NOW + wait }] {
            e.extend(t.to_le_bytes());
        }
        e.extend([u8::try_from(counters.len()).unwrap(), 0]);
        for s in [id, id, npc, words] {
            text(&mut e, s);
        }
        for (have, need, label) in *counters {
            e.extend(have.to_le_bytes());
            e.extend(need.to_le_bytes());
            text(&mut e, label);
        }
        block(&mut b, &e);
    }
    b
}

const SAMPLE: [Task<'static>; 8] = [
    (
        "Olthoi Ripper Hunt",
        2,
        2,
        "Behdo Yii",
        "",
        0,
        &[(34, 50, "Olthoi Ripper")],
    ),
    (
        "Gromnie Cull",
        2,
        3,
        "Hunter Ravenna",
        "",
        0,
        &[(12, 50, "Red Gromnie"), (3, 50, "Blue Gromnie")],
    ),
    (
        "Tusker Guard Cull",
        2,
        0,
        "",
        "Give the trophies to the collector in the Marketplace.",
        0,
        &[(4, 25, "Tusker Guard")],
    ),
    (
        "Drudge Lurker Hunt",
        3,
        2,
        "Ellic the Huntsman",
        "",
        0,
        &[(20, 20, "Drudge Lurker")],
    ),
    (
        "Banished Creature Kill Task With a Long Name",
        1,
        2,
        "Ulgrim the Unpleasant",
        "",
        0,
        &[(0, 10, "Banished Creature")],
    ),
    ("Mosswart Hunt", 4, 2, "Behdo Yii", "", 71_995, &[]),
    ("Grave Rat Hunt", 5, 0, "Behdo Yii", "", 7_300, &[]),
    ("Mite Hunt", 6, 2, "Behdo Yii", "", 0, &[]),
];

fn push(state: &mut GameState, opcode: u32, body: Vec<u8>) {
    let seq = state.dreamweave_feed.len() as u64 + 1;
    state.dreamweave_feed.push(FeedMessage {
        seq,
        opcode,
        body: body.into(),
    });
}

/// A route body for `to`, answering ask `number`: its legs, or why there is none.
fn route(to: u8, number: u8, legs: &[&str], why: u8) -> Vec<u8> {
    let kind = u8::from(legs.is_empty());
    let mut b = vec![1, 0, 0, 0, kind, to];
    b.extend(u16::try_from(legs.len()).unwrap().to_le_bytes());
    b.extend([0, 0, 0, 0, 0, why, number, 0]);
    for leg in legs {
        let mut e = vec![0; 40];
        text(&mut e, leg);
        block(&mut b, &e);
    }
    b
}

fn asked(requests: Vec<UiRequest>) -> Vec<Vec<u8>> {
    let sent = requests.into_iter().filter_map(|r| match r {
        UiRequest::DreamWeaveMessage(b) => Some(b),
        _ => None,
    });
    sent.collect()
}

fn click(h: &mut Harness, state: &GameState, r: Rect) -> Vec<Vec<u8>> {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.press();
    let mut out = h.frame(state).requests;
    h.release();
    out.extend(h.frame(state).requests);
    asked(out)
}

/// The window open on `view` of the Quests page.
fn open(state: &GameState, view: usize) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.frame(state);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    let dw = &mut h.ui.windows.dreamweave;
    (dw.page, dw.quest_view) = (QUESTS_PAGE, view);
    h.frame(state);
    h.frame(state);
    h
}

fn button(h: &Harness, id: &str, label: &str) -> Rect {
    let all = &h.ui.windows.dreamweave.kill_buttons;
    all.iter()
        .find(|(t, l, _)| (t.as_str(), *l) == (id, label))
        .map_or_else(|| panic!("no {label} on {id} in {all:?}"), |b| b.2)
}

#[test]
fn the_kill_tasks_have_a_view_once_the_server_sends_them() {
    let mut state = on();
    let mut h = open(&state, KILL_TASKS_VIEW);
    assert_eq!(
        h.ui.windows.dreamweave.quest_view, PINS_VIEW,
        "no such view"
    );
    push(&mut state, UPDATE, tasks(true, &SAMPLE));
    h.frame(&state);
    h.ui.windows.dreamweave.quest_view = KILL_TASKS_VIEW;
    h.frame(&state);
    assert_eq!(h.ui.windows.dreamweave.quest_view, KILL_TASKS_VIEW);
    // Only a task the server knows a way for has the button.
    button(&h, "Olthoi Ripper Hunt", DIRECTIONS);
    let buttons = &h.ui.windows.dreamweave.kill_buttons;
    let of = buttons.iter().filter(|(id, ..)| id == "Tusker Guard Cull");
    assert_eq!(of.map(|(_, l, _)| *l).collect::<Vec<_>>(), [HIDE]);
}

#[test]
fn directions_ask_for_the_way_to_a_task_s_npc_and_stop_without_a_word() {
    let mut state = on();
    push(&mut state, UPDATE, tasks(true, &SAMPLE));
    let mut h = open(&state, KILL_TASKS_VIEW);
    let id = "Olthoi Ripper Hunt";
    let b = button(&h, id, DIRECTIONS);
    assert_eq!(click(&mut h, &state, b), [nav_guide(id, 1)]);
    push(
        &mut state,
        NAV_ROUTE,
        route(6, 1, &["Walk to 42.1N, 33.6E"], 0),
    );
    h.frame(&state);
    h.frame(&state);
    let links = &h.ui.windows.dreamweave.links;
    assert!(links.iter().any(|(l, _)| l == "42.1N, 33.6E"), "{links:?}");
    let b = button(&h, id, STOP);
    assert!(click(&mut h, &state, b).is_empty());
    assert_eq!(h.ui.windows.dreamweave.quests.kill_tasks.way, None);
}

#[test]
fn a_kill_task_asked_for_turns_the_quest_views_to_its_row() {
    let mut state = on();
    push(&mut state, UPDATE, tasks(true, &SAMPLE));
    let mut h = open(&state, 0);
    push(
        &mut state,
        UPDATE,
        tasks(false, &[("Shadow Hunt", 1, 8, "Ulgrim", "", 0, &[])]),
    );
    h.frame(&state);
    h.frame(&state);
    let dw = &h.ui.windows.dreamweave;
    assert_eq!(dw.quest_view, KILL_TASKS_VIEW);
    let (lit, until) = dw.kill_lit.clone().expect("lit");
    assert!(lit == "Shadow Hunt" && until > h.ui.time);
}

fn offer(flags: u8) -> Vec<u8> {
    let mut e = vec![flags, 80, 0, 100, 0];
    text(&mut e, "cull");
    text(&mut e, "Gromnie Cull");
    e.extend([60, 0, 120, 0, 3, 1, 0, 2]);
    text(&mut e, "12,000,000 experience");
    text(&mut e, "1 quest stamp");
    let mut b = head(10, 9, 1);
    block(&mut b, &e);
    b
}

#[test]
fn an_offered_quest_waits_for_the_player() {
    let mut state = on();
    push(&mut state, UPDATE, offer(0));
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.frame(&state);
    let [accept, again, close] = h.ui.windows.dreamweave.offer_buttons[..] else {
        panic!("three buttons");
    };
    let random = request(op::RANDOM, 0, "", None);
    assert!(click(&mut h, &state, again).contains(&random));
    assert!(h.ui.windows.dreamweave.quests.offer.is_some());
    click(&mut h, &state, close);
    assert!(h.ui.windows.dreamweave.offer_buttons.is_empty());
    push(&mut state, UPDATE, offer(0));
    h.frame(&state);
    h.frame(&state);
    let track = request(op::TRACK, 0, "cull", None);
    assert!(click(&mut h, &state, accept).contains(&track));
    assert!(h.ui.windows.dreamweave.quests.offer.is_none());
}

/// The Three Keys, on the part `current` of its second step.
fn three_keys(current: u8) -> Vec<u8> {
    let mut b = head(10, 0, 3);
    let mut q = vec![1, 1, 1, 0, 0, 0, 0, 0];
    for s in ["three_keys", "The Three Keys", "", ""] {
        text(&mut q, s);
    }
    q.extend([80, 0, 0, 0, 1, 1, 0, 0]);
    block(&mut b, &q);
    let step = |state: u8, words: &str| {
        let mut e = vec![state, 0];
        text(&mut e, words);
        e
    };
    block(&mut b, &step(2, "Speak with the locksmith in Holtburg"));
    block(&mut b, &step(1, "Find the three keys"));
    block(&mut b, &step(0, "Return to the locksmith"));
    block(&mut b, &[]);
    let mut subs = vec![1, current, 4, 1];
    text(&mut subs, "");
    text(&mut subs, "Keys");
    for (j, words) in [
        "Find the red key",
        "Find the blue key",
        "Find the black key",
    ]
    .iter()
    .enumerate()
    {
        block(&mut subs, &step(u8::from(j == usize::from(current)), words));
    }
    block(&mut subs, &step(2, "Find the green key"));
    // The black key has no place the server can show.
    subs.extend([0b1011, 0, 0, 0]);
    block(&mut b, &subs);
    b
}

fn part(h: &Harness, j: usize) -> Rect {
    let all = &h.ui.windows.dreamweave.part_buttons;
    all.iter().find(|(p, _)| *p == j).expect("a button").1
}

#[test]
fn a_part_is_chosen_first_and_its_way_shown_once_the_server_says_so() {
    let mut state = on();
    push(&mut state, UPDATE, three_keys(0));
    let mut h = open(&state, 0);
    let drawn: Vec<usize> =
        h.ui.windows
            .dreamweave
            .part_buttons
            .iter()
            .map(|b| b.0)
            .collect();
    assert_eq!(drawn, [0, 1], "one with no place and one done have none");
    let b = part(&h, 1);
    let choose = request(op::CHOOSE_PART, part_page(1, 1), "three_keys", None);
    assert_eq!(click(&mut h, &state, b), [choose]);
    assert!(h.ui.windows.dreamweave.part_lit(1));
    assert!(!h.ui.windows.dreamweave.quests.showing_way);
    push(&mut state, UPDATE, three_keys(1));
    let sent = asked(h.frame(&state).requests);
    assert_eq!(sent, [nav_numbered(1, 0, 1)]);
    // The current part's way needs no choice, and its button stops it.
    let b = part(&h, 1);
    assert_eq!(click(&mut h, &state, b), [nav_numbered(2, 0, 0)]);
    assert!(!h.ui.windows.dreamweave.part_lit(1));
    // Without an answer the choice is given up.
    let b = part(&h, 0);
    click(&mut h, &state, b);
    h.ui.time += 6.0;
    h.frame(&state);
    assert!(h.ui.windows.dreamweave.part_wanted.is_none());
}

fn card(h: &Harness) -> Vec<&str> {
    let drawn = &h.ui.hud.activity_drawn.texts;
    drawn.iter().map(|(t, _)| t.as_str()).collect()
}

#[test]
fn the_activity_card_shows_the_tasks_in_progress_until_they_are_put_away() {
    let mut state = on();
    push(&mut state, UPDATE, tasks(true, &SAMPLE));
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.frame(&state);
    let all = [
        "Kill Tasks",
        "Gromnie Cull: 12 / 50",
        "Olthoi Ripper Hunt: 34 / 50",
        "Tusker Guard Cull: 4 / 25",
        "Ready to turn in: 1",
    ];
    assert_eq!(card(&h), all);
    let mut off = Harness::with_built_in_art();
    off.ui.options.awareness.activity_card = false;
    off.frame(&state);
    off.frame(&state);
    assert!(card(&off).is_empty(), "the card is off");
    let title = h.ui.hud.activity_drawn.texts[0].1;
    h.move_to(title.x + 4.0, title.y + 4.0);
    h.input.pressed[1] = true;
    h.frame(&state);
    h.input.pressed[1] = false;
    h.frame(&state);
    assert!(card(&h).is_empty(), "put away");
    push(
        &mut state,
        UPDATE,
        tasks(false, &[("Shadow Hunt", 2, 0, "", "", 0, &[(1, 5, "")])]),
    );
    h.frame(&state);
    h.frame(&state);
    assert_eq!(card(&h).len(), 6, "another is taken");
}

#[test]
fn kill_tasks_put_away_come_back_to_the_card_from_their_view() {
    let mut state = on();
    push(&mut state, UPDATE, tasks(true, &SAMPLE));
    let mut h = open(&state, KILL_TASKS_VIEW);
    let offered = |h: &Harness| {
        let all = &h.ui.windows.dreamweave.kill_buttons;
        all.iter().any(|(_, l, _)| *l == SHOW_ON_CARD)
    };
    assert_eq!(card(&h).len(), 5);
    assert!(!offered(&h), "nothing is put away");
    let title = h.ui.hud.activity_drawn.texts[0].1;
    h.move_to(title.x + 4.0, title.y + 4.0);
    h.input.pressed[1] = true;
    h.frame(&state);
    h.input.pressed[1] = false;
    h.frame(&state);
    assert!(card(&h).is_empty() && offered(&h), "put away");
    h.ui.options.awareness.activity_card = false;
    h.frame(&state);
    h.frame(&state);
    assert!(!offered(&h), "the card is off");
    h.ui.options.awareness.activity_card = true;
    h.frame(&state);
    h.frame(&state);
    let b = button(&h, "", SHOW_ON_CARD);
    assert!(click(&mut h, &state, b).is_empty(), "nothing is asked");
    h.frame(&state);
    assert_eq!(card(&h).len(), 5, "back on the card");
    assert!(!offered(&h));
}

/// A right click on the card's line that begins with `line`.
fn right_click(h: &mut Harness, state: &GameState, line: &str) {
    let drawn = &h.ui.hud.activity_drawn.texts;
    let found = drawn.iter().find(|(t, _)| t.starts_with(line));
    let r = found.unwrap_or_else(|| panic!("no {line}")).1;
    h.move_to(r.x + 4.0, r.y + 4.0);
    h.input.pressed[1] = true;
    h.frame(state);
    h.input.pressed[1] = false;
    h.frame(state);
}

#[test]
fn a_right_click_on_a_task_s_line_hides_that_task_and_its_row_shows_it_again() {
    let mut state = on();
    push(&mut state, UPDATE, tasks(true, &SAMPLE));
    let mut h = open(&state, KILL_TASKS_VIEW);
    right_click(&mut h, &state, "Gromnie Cull");
    let left = [
        "Kill Tasks",
        "Olthoi Ripper Hunt: 34 / 50",
        "Tusker Guard Cull: 4 / 25",
        "Ready to turn in: 1",
    ];
    assert_eq!(card(&h), left);
    assert!(!h.ui.windows.dreamweave.quests.kill_tasks.put_away);
    let b = button(&h, "Gromnie Cull", SHOW);
    assert!(click(&mut h, &state, b).is_empty(), "nothing is asked");
    assert_eq!(card(&h).len(), 5);
    let b = button(&h, "Drudge Lurker Hunt", HIDE);
    click(&mut h, &state, b);
    assert_eq!(card(&h).len(), 4, "one ready to turn in is not counted");
    let all = &h.ui.windows.dreamweave.kill_buttons;
    assert!(all.iter().all(|(id, l, _)| id != "Mite Hunt" || *l != HIDE));
    right_click(&mut h, &state, "Kill Tasks");
    assert!(card(&h).is_empty(), "its title puts them all away");
}

/// A client started again as `name` on the world at `address`, its settings in `dir`.
fn login(dir: &std::path::Path, address: &str, name: &str) -> (Harness, GameState) {
    let mut state = on();
    (state.address, state.name) = (address.into(), name.into());
    push(&mut state, UPDATE, tasks(true, &SAMPLE));
    let mut h = Harness::with_built_in_art();
    h.ui.hud.settings_dir = Some(dir.to_owned());
    h.frame(&state);
    h.frame(&state);
    (h, state)
}

#[test]
fn a_hidden_task_is_kept_for_its_character_on_its_world() {
    let dir = std::env::temp_dir().join(format!("pyreal-hidden-tasks-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    let (first, second) = ("one.example:9000", "two.example:9000");
    let shows = |h: &Harness| card(h).contains(&"Gromnie Cull: 12 / 50");
    let (mut h, mut state) = login(&dir, first, "Tester");
    right_click(&mut h, &state, "Gromnie Cull");
    assert!(!shows(&h));
    // Out to the character list and in again.
    state.in_world = false;
    h.frame(&state);
    state.in_world = true;
    push(&mut state, UPDATE, tasks(true, &SAMPLE));
    h.frame(&state);
    h.frame(&state);
    assert!(!shows(&h) && card(&h).len() == 4);
    let (h, _) = login(&dir, first, "Tester");
    assert!(!shows(&h) && card(&h).len() == 4, "started again");
    assert!(shows(&login(&dir, first, "Other").0));
    assert!(shows(&login(&dir, second, "Tester").0));
    let (mut h, _) = login(&dir, first, "Tester");
    let tasks = &mut h.ui.windows.dreamweave.quests.kill_tasks;
    tasks.set_hidden("Gromnie Cull", false);
    assert!(shows(&login(&dir, first, "Tester").0), "shown again");
    std::fs::remove_dir_all(&dir).ok();
}

/// An instrument: the kill tasks, the offer, a step's parts and the card, into
/// `<PYREAL_UI_SHOTS>/dreamweave-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_kill_tasks_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let mut state = on();
    push(&mut state, UPDATE, tasks(true, &SAMPLE));
    let mut h = open(&state, KILL_TASKS_VIEW);
    let art = h.ui.art.clone();
    let shot = |h: &mut Harness, state: &GameState, name: &str| {
        for _ in 0..30 {
            h.ui.windows.dreamweave.wanted.clear();
            h.frame(state);
        }
        crate::ui_shots::write(&dir.join(format!("dreamweave-{name}.png")), h, &art);
    };
    let b = button(&h, "Olthoi Ripper Hunt", DIRECTIONS);
    click(&mut h, &state, b);
    let legs = ["Take the portal to Holtburg", "Walk to 42.1N, 33.6E"];
    push(&mut state, NAV_ROUTE, route(6, 1, &legs, 0));
    h.move_to(b.x - 300.0, b.y - 40.0);
    shot(&mut h, &state, "kill-tasks");
    h.ui.windows.dreamweave.quests.kill_tasks.put_away = true;
    h.frame(&state);
    let b = button(&h, "", SHOW_ON_CARD);
    h.move_to(b.x + 5.0, b.y + 5.0);
    shot(&mut h, &state, "kill-tasks-put-away");
    h.ui.windows.dreamweave.quests.kill_tasks.put_away = false;
    h.frame(&state);
    h.frame(&state);
    let title = h.ui.hud.activity_drawn.texts[0].1;
    h.move_to(title.x + 4.0, title.y + 4.0);
    shot(&mut h, &state, "kill-tasks-card-tip");
    let row = h.ui.hud.activity_drawn.texts[1].1;
    h.move_to(row.x + 4.0, row.y + 4.0);
    shot(&mut h, &state, "kill-tasks-row-tip");
    right_click(&mut h, &state, "Gromnie Cull");
    let b = button(&h, "Gromnie Cull", SHOW);
    h.move_to(b.x + 5.0, b.y + 5.0);
    shot(&mut h, &state, "kill-tasks-hidden");
    h.move_to(5.0, 5.0);
    push(&mut state, UPDATE, three_keys(1));
    h.ui.windows.dreamweave.quest_view = 0;
    h.frame(&state);
    let b = part(&h, 1);
    click(&mut h, &state, b);
    push(&mut state, NAV_ROUTE, route(0, 2, &legs, 0));
    h.move_to(5.0, 5.0);
    shot(&mut h, &state, "parts");
    push(&mut state, UPDATE, offer(2));
    shot(&mut h, &state, "offer");
}
