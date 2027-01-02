//! The search box over the DreamWeave window's quest lists: what it finds, what the page says of
//! it, and what becomes of the text and the chosen quest.

use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::nav::Kind as NavKind;
use pyreal_horizon::ui::panels::dreamweave::kill_tasks::{Counter, Task, TaskState};
use pyreal_horizon::ui::panels::dreamweave::native::{
    DAILIES_VIEW, KILL_TASKS_VIEW, QUESTS_PAGE, QUEST_VIEWS,
};
use pyreal_horizon::ui::panels::dreamweave::quests::{
    CatalogEntry, Kind, Log, LogEntry, Quests, Status,
};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;

use crate::Harness;

const LOG: usize = 1;
const FIND: usize = 2;
const ALL: usize = 4;

fn on(name: &str) -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: name.into(),
        level: 275,
        wall: 1_798_160_400,
        server_id: Some("dreamweave".into()),
        ..GameState::default()
    }
}

fn entry(title: &str, level: u16, giver: &str, reward: &str) -> CatalogEntry {
    CatalogEntry {
        title: title.into(),
        id: title.to_lowercase(),
        levels: (level, level + 20, 0),
        giver: giver.into(),
        rewards: vec![reward.into()],
        ..CatalogEntry::default()
    }
}

/// Five quests, the last of them locked, two of them in the log, and two kill tasks.
fn fill(q: &mut Quests) {
    q.subscribed = true;
    q.version = 11;
    q.catalog.held = Some([1; 8]);
    q.catalog.entries = vec![
        entry("Gromnie Cull", 40, "Hunter Ravenna", "Gromnie Tooth"),
        entry("Lost Pages of Ilservian", 120, "Archivist Ulla", "Old Book"),
        entry("The Warden's Sigil", 200, "Oren", "Knotted Cord"),
        entry("Frozen Fury", 250, "Hrolf the Cold", "Warden Cloak"),
        entry("Shrine of the Deep", 275, "Warden Ise", "Deep Pearl"),
    ];
    let status = Status {
        eligible: true,
        group: 1,
        kind: Kind::Once,
        ..Status::default()
    };
    q.catalog.status = vec![Some(status); 5];
    q.catalog.status[4] = Some(Status {
        locked: true,
        ..status
    });
    let logged = |title: &str| LogEntry {
        title: title.into(),
        id: title.to_lowercase(),
        started: true,
        ..LogEntry::default()
    };
    q.log = Some(Log {
        page: 0,
        pages: 1,
        entries: vec![logged("Gromnie Cull"), logged("Frozen Fury")],
    });
    let task = |title: &str, npc: &str, kill: &str| Task {
        id: title.into(),
        title: title.into(),
        state: TaskState::Ready,
        npc: npc.into(),
        counters: vec![Counter {
            have: 20,
            need: 20,
            label: kill.into(),
        }],
        ..Task::default()
    };
    q.kill_tasks.heard = true;
    q.kill_tasks.rows = vec![
        task("Swamp Hunt", "Behdo Yii", "Drudge Lurker"),
        task("Ripper Hunt", "Ulgrim", "Olthoi Ripper"),
    ];
}

/// The window open on `view` of the Quests page, its first reads let go.
fn open(state: &GameState, view: usize) -> Harness {
    let mut h = Harness::with_built_in_art();
    show(&mut h, state, view);
    h
}

fn show(h: &mut Harness, state: &GameState, view: usize) {
    h.frame(state);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    let dw = &mut h.ui.windows.dreamweave;
    fill(&mut dw.quests);
    (dw.page, dw.quest_view) = (QUESTS_PAGE, view);
    for _ in 0..30 {
        h.frame(state);
    }
}

fn click(h: &mut Harness, state: &GameState, (x, y): (f32, f32)) {
    h.move_to(x, y);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
}

/// `text` typed in the search box, a character a frame; what the frames asked for.
fn type_in(h: &mut Harness, state: &GameState, text: &str) -> Vec<Outcome> {
    let r = h.ui.windows.dreamweave.quest_search_at;
    // Past the text there is, short of the Clear button: the caret goes to the end.
    click(h, state, (r.right() - r.h * 1.5, r.y + r.h / 2.0));
    assert!(h.ui.windows.has_text_focus(), "the box has the keyboard");
    let each = text.chars().map(|c| {
        h.input.chars = vec![c];
        h.frame(state)
    });
    let mut outs: Vec<Outcome> = each.collect();
    outs.push(h.frame(state));
    outs
}

fn press_key(h: &mut Harness, state: &GameState, key: usize) {
    h.input.keys.push(key);
    h.frame(state);
    h.frame(state);
}

fn says(h: &Harness) -> String {
    h.ui.windows.dreamweave.quest_says.join(" ")
}

/// Click the top row of the quest list showing.
fn choose_top(h: &mut Harness, state: &GameState) {
    let r = h.ui.windows.dreamweave.quest_search_at;
    let k = h.ui.layout_scale(h.screen);
    click(h, state, (r.x + 60.0 * k, r.bottom() + 30.0 * k));
}

#[test]
fn find_quests_lists_the_matches_of_its_choice_and_says_where_more_are() {
    let state = on("Tester");
    let mut h = open(&state, FIND);
    assert_eq!(says(&h), "4 quests. Choose one to see it.");
    type_in(&mut h, &state, "warden");
    assert_eq!(
        says(&h),
        "2 quests match your search. Choose one to see it. \
         1 more quest in the All list matches. Choose All to see it."
    );
    // In the chosen order, by level: the one it names, then the one it is a reward of.
    choose_top(&mut h, &state);
    assert_eq!(h.ui.windows.dreamweave.find_chosen, Some(2));
    h.ui.windows.dreamweave.find_descending = true;
    choose_top(&mut h, &state);
    assert_eq!(h.ui.windows.dreamweave.find_chosen, Some(3));
    h.ui.windows.dreamweave.find_chosen = None;
    type_in(&mut h, &state, " ise");
    assert_eq!(
        says(&h),
        "No quests in the Can Do Now list match your search. \
         1 quest in the All list matches. Choose All to see it."
    );
    h.ui.windows.dreamweave.find_filter = ALL;
    h.frame(&state);
    assert_eq!(
        says(&h),
        "1 quest matches your search. Choose it to see it."
    );
}

#[test]
fn the_chosen_quest_stays_while_it_matches_and_escape_empties_the_box_alone() {
    let state = on("Tester");
    let mut h = open(&state, FIND);
    h.ui.windows.dreamweave.find_chosen = Some(3);
    type_in(&mut h, &state, "froz");
    assert_eq!(says(&h), "", "its details are shown");
    type_in(&mut h, &state, "x");
    assert!(says(&h).starts_with("No quests match your search."));
    press_key(&mut h, &state, vk::ESCAPE);
    assert!(h.ui.windows.is_open(WindowId::DreamWeave));
    assert!(!h.ui.windows.has_text_focus());
    assert_eq!(h.ui.windows.dreamweave.quest_searches[FIND], "");
    assert_eq!(h.ui.windows.dreamweave.find_chosen, Some(3));
    assert_eq!(says(&h), "", "and back again");
    // Its Clear button does the same.
    type_in(&mut h, &state, "lost");
    let r = h.ui.windows.dreamweave.quest_search_at;
    click(&mut h, &state, (r.right() - r.h / 2.0, r.y + r.h / 2.0));
    assert_eq!(h.ui.windows.dreamweave.quest_searches[FIND], "");
}

#[test]
fn typing_in_a_quest_search_asks_the_server_for_nothing() {
    for view in [LOG, FIND, DAILIES_VIEW, KILL_TASKS_VIEW] {
        let state = on("Tester");
        let (mut typed, mut idle) = (open(&state, view), open(&state, view));
        let outs = type_in(&mut typed, &state, "warden ise");
        // The same frames with nothing typed: what the page reads on its own clock.
        let r = idle.ui.windows.dreamweave.quest_search_at;
        click(&mut idle, &state, (r.x + 20.0, r.y + r.h / 2.0));
        let plain: Vec<Outcome> = (0..outs.len()).map(|_| idle.frame(&state)).collect();
        for (a, b) in outs.iter().zip(&plain) {
            assert_eq!(a.requests, b.requests, "{}", QUEST_VIEWS[view]);
            assert_eq!(a.chat, b.chat, "{}", QUEST_VIEWS[view]);
        }
    }
}

#[test]
fn the_quest_log_is_searched_by_all_the_catalog_tells_and_points_to_find_quests() {
    let state = on("Tester");
    let mut h = open(&state, LOG);
    assert_eq!(says(&h), "Choose a quest to see it.");
    type_in(&mut h, &state, "hrolf");
    assert!(says(&h).starts_with("1 quest matches your search."));
    choose_top(&mut h, &state);
    assert_eq!(h.ui.windows.dreamweave.log_chosen, Some(1), "its own place");
    type_in(&mut h, &state, " ulla");
    assert_eq!(
        says(&h),
        "No quests in your quest log match your search. You can search all quests in Find Quests."
    );
    // Before the catalog has come, names alone.
    h.ui.windows.dreamweave.quest_searches[LOG] = "frozen".into();
    h.ui.windows.dreamweave.quests.catalog.entries.clear();
    h.ui.windows.dreamweave.log_chosen = None;
    h.frame(&state);
    assert!(
        says(&h).contains("search by quest name only"),
        "{}",
        says(&h)
    );
}

#[test]
fn kill_tasks_are_found_by_what_to_kill_and_one_just_asked_for_empties_the_search() {
    let state = on("Tester");
    let mut h = open(&state, KILL_TASKS_VIEW);
    type_in(&mut h, &state, "olthoi");
    assert_eq!(says(&h), "");
    type_in(&mut h, &state, "x");
    assert!(says(&h).starts_with("No kill tasks match your search."));
    h.ui.windows.dreamweave.quests.kill_tasks.asked = Some("Swamp Hunt".into());
    h.ui.windows.dreamweave.quest_view = KILL_TASKS_VIEW;
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.windows.dreamweave.quest_searches[KILL_TASKS_VIEW], "");
    assert!(h.ui.windows.dreamweave.kill_lit.is_some());
}

#[test]
fn the_dailies_are_found_by_name_group_place_and_contact() {
    let state = on("Tester");
    let mut h = open(&state, DAILIES_VIEW);
    let has = |h: &Harness, what: &str| {
        let parts = h.ui.windows.dailies_parts();
        parts.iter().any(|(n, _)| n.starts_with(what))
    };
    type_in(&mut h, &state, "coleward");
    assert!(has(&h, "Unbidden Door, Holtburg"));
    assert!(has(&h, "Contact: Edda Coleward"), "what matched is told");
    assert!(!has(&h, "Unbidden Door, Yaraq"));
    press_key(&mut h, &state, vk::ESCAPE);
    type_in(&mut h, &state, "yaraq door");
    assert!(has(&h, "Unbidden Door, Yaraq") && !has(&h, "Contact:"));
    type_in(&mut h, &state, " zz");
    assert!(has(&h, "No activities match your search."));
}

#[test]
fn each_quest_page_keeps_its_own_text_until_another_character_comes() {
    let state = on("Tester");
    let mut h = open(&state, FIND);
    type_in(&mut h, &state, "warden");
    h.ui.windows.dreamweave.quest_view = LOG;
    h.frame(&state);
    h.frame(&state);
    assert!(!h.ui.windows.has_text_focus(), "the keyboard is let go");
    assert_eq!(h.ui.windows.dreamweave.quest_searches[LOG], "");
    h.ui.windows.close(WindowId::DreamWeave);
    h.frame(&state);
    h.ui.windows.open(WindowId::DreamWeave, h.ui.time);
    h.frame(&state);
    assert_eq!(h.ui.windows.dreamweave.quest_searches[FIND], "warden");
    h.frame(&on("Another"));
    assert_eq!(h.ui.windows.dreamweave.quest_searches[FIND], "");
}

#[test]
fn the_pad_reaches_the_search_box_and_the_pages_without_a_long_list_have_none() {
    let state = on("Tester");
    let mut h = open(&state, FIND);
    let boxes = |h: &Harness| {
        let k = h.ui.layout_scale(h.screen);
        let rects = h.ui.windows.rects(k);
        let of = rects.iter().find(|(w, _)| *w == WindowId::DreamWeave);
        let window = of.expect("the window is open").1;
        // The chat's own box is a target too, outside the window.
        let all = h.input.nav.last.targets.iter();
        all.filter(|t| t.kind == NavKind::Text && window.contains(t.rect.x, t.rect.y))
            .count()
    };
    for (view, name) in QUEST_VIEWS.iter().enumerate() {
        h.ui.windows.dreamweave.quest_view = view;
        h.frame(&state);
        h.frame(&state);
        let expected = [LOG, FIND, DAILIES_VIEW, KILL_TASKS_VIEW].contains(&view);
        assert_eq!(boxes(&h), usize::from(expected), "{name}");
    }
}

/// `n` made-up quests of Find Quests, all open to the character.
fn many(q: &mut Quests, n: usize) {
    let names = [
        "Lugian Excavations",
        "Viridian Zefir",
        "The Drifted",
        "Snow Tusker",
    ];
    let status = q.catalog.status[0];
    q.catalog.held = Some([2; 8]);
    q.catalog.entries = (0..n)
        .map(|i| {
            let title = format!("{}: Made Up Quest {i}", names[i % names.len()]);
            let level = u16::try_from(i % 300).expect("a level");
            let mut e = entry(&title, level, "Hunter Ravenna", "1,000,000 experience");
            e.rewards
                .extend(["Gromnie Tooth".into(), "1 quest stamp".into()]);
            e.categories = 0x0030_00ff;
            e
        })
        .collect();
    q.catalog.status = vec![status; n];
}

/// An instrument: the time a frame of Find Quests takes with 1,000 quests, with nothing typed and
/// with a character typed every frame.
#[test]
#[ignore = "an instrument: prints times"]
fn time_typing_with_a_thousand_quests() {
    let state = on("Tester");
    let mut h = open(&state, FIND);
    many(&mut h.ui.windows.dreamweave.quests, 1_000);
    let mut time = |typed: Option<&[char]>| {
        let mut all: Vec<f64> = (0..300)
            .map(|i| {
                if let Some(c) = typed {
                    let text = &mut h.ui.windows.dreamweave.quest_searches[FIND];
                    if i % 12 == 0 {
                        text.clear();
                    }
                    text.push(c[i % 12]);
                }
                let from = std::time::Instant::now();
                h.frame(&state);
                from.elapsed().as_secs_f64() * 1_000.0
            })
            .collect();
        all.sort_by(f64::total_cmp);
        (all[150], all[285])
    };
    println!("nothing typed: {:?} ms (median, 95%)", time(None));
    let same: Vec<char> = "gromnie toot".chars().collect();
    println!("a character a frame: {:?} ms", time(Some(&same)));
}

/// An instrument: the quest lists with their search boxes, into
/// `<PYREAL_UI_SHOTS>/quest-search-*.png`, at 1920x1080 and at 1024x768.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_quest_searches_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = on("Tester");
    for (size, screen) in [("large", (1920.0, 1080.0)), ("small", (1024.0, 768.0))] {
        for (name, view, text, chosen) in [
            ("find-empty", FIND, "", None),
            ("find", FIND, "warden", None),
            ("find-chosen", FIND, "warden", Some(3)),
            ("find-elsewhere", FIND, "warden ise", None),
            ("find-none", FIND, "zzz", None),
            ("log", LOG, "ravenna", None),
            ("log-none", LOG, "zzz", None),
            ("kill", KILL_TASKS_VIEW, "olthoi", None),
            ("kill-none", KILL_TASKS_VIEW, "zzz", None),
            ("dailies", DAILIES_VIEW, "olthoi", None),
            ("dailies-contact", DAILIES_VIEW, "coleward", None),
            ("dailies-none", DAILIES_VIEW, "zzz", None),
        ] {
            let mut h = Harness::with_built_in_art();
            h.screen = screen;
            show(&mut h, &state, view);
            let dw = &mut h.ui.windows.dreamweave;
            dw.quest_searches[view] = text.into();
            dw.find_chosen = chosen;
            for _ in 0..30 {
                h.ui.windows.dreamweave.wanted.clear();
                h.frame(&state);
            }
            let r = h.ui.windows.dreamweave.quest_search_at;
            if name == "find-empty" {
                h.move_to(r.x + 40.0, r.y + r.h / 2.0);
                for _ in 0..60 {
                    h.frame(&state);
                }
            }
            let k = h.ui.layout_scale(h.screen);
            let all = h.ui.windows.rects(k).into_iter();
            let part = all
                .filter(|(w, _)| *w == WindowId::DreamWeave)
                .map(|(_, r)| r)
                .next();
            let art = h.ui.art.clone();
            let path = dir.join(format!("quest-search-{name}-{size}.png"));
            crate::ui_shots::write_part(&path, &h, &art, part);
        }
    }
}
