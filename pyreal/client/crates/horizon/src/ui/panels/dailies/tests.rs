use std::collections::BTreeMap;

use pyreal_client_contract::journal::QuestTimerView;

use super::*;
use crate::ui::panels::dreamweave::quests::{CatalogEntry, Status};

/// 2026-12-24 20:00 US Eastern, in Unix seconds.
const WALL: u64 = 1_798_160_400;
const CLOCK: f64 = 10_000.0;

/// A quest with a 20 hour timer that runs out `left` seconds from now.
fn timer(name: &str, left: f64) -> QuestTimerView {
    QuestTimerView {
        name: name.into(),
        title: name.into(),
        solves: 1,
        max_solves: -1,
        min_delta: 72_000,
        ready_at: Some(CLOCK + left),
    }
}

/// A quest that counts `solves` of `max`.
fn counter(name: &str, solves: u32, max: i32) -> QuestTimerView {
    QuestTimerView {
        name: name.into(),
        title: name.into(),
        solves,
        max_solves: max,
        min_delta: 0,
        ready_at: Some(f64::NEG_INFINITY),
    }
}

/// A character of `level` on DreamWeave whose quests were read: `quests`.
fn world(level: u32, quests: Vec<QuestTimerView>) -> GameState {
    let mut state = GameState {
        in_world: true,
        level,
        clock: CLOCK,
        wall: WALL,
        server_id: Some("dreamweave".into()),
        ..GameState::default()
    };
    state.journal.quests = quests;
    state.journal.quests_known = true;
    state.journal.quests_read = Some(WALL - 120);
    state
}

/// The rows by the journal's quests alone.
fn rows_of(state: &GameState) -> Vec<Row> {
    rows(&Read {
        state,
        asked: &[],
        stamps: &BTreeMap::new(),
        tracker: &Quests::default(),
    })
}

fn row<'a>(rows: &'a [Row], name: &str) -> &'a Row {
    rows.iter()
        .find(|r| r.activity.name == name)
        .unwrap_or_else(|| panic!("no row {name}"))
}

#[test]
fn the_list_holds_every_activity_with_its_group_and_its_way_there() {
    let all = &*ACTIVITIES;
    assert_eq!(
        all.len(),
        LIST.lines().filter(|l| !l.starts_with('#')).count()
    );
    assert_eq!(all.len(), 86);
    let mut groups: Vec<&str> = all.iter().map(|a| a.group).collect();
    groups.dedup();
    assert_eq!(
        groups,
        [
            "Unbidden Doors",
            "Drift Network Doors",
            "The Iron Sill",
            "Drift Lugians",
            "Drift Tuskers",
            "Drift Tiers",
            "Hunter Camps",
            "The Ladder",
            "Threads",
            "PvP Dailies",
            "Allegiance",
        ],
        "each group's rows stand together"
    );
    let mut names: Vec<&str> = all.iter().map(|a| a.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), all.len(), "no name twice");
    for a in all {
        assert!(!a.name.is_empty() && !a.group.is_empty());
        // A name that is sure has a quest to read, and a quest is written as /myquests writes it.
        assert_eq!(a.quests.is_empty(), a.known == Known::None, "{}", a.name);
        for q in a
            .quests
            .iter()
            .chain((!a.counter.is_empty()).then_some(&a.counter))
        {
            assert_eq!(*q, q.to_lowercase(), "{}", a.name);
            assert!(!q.contains(' '), "{}", a.name);
        }
        if let Way::Recall(command) = a.way {
            assert!(!recall_place(command).is_empty(), "{}", a.name);
        }
    }
    let holtburg = all.iter().find(|a| a.name == "Unbidden Door, Holtburg");
    let holtburg = holtburg.expect("the Holtburg door");
    assert_eq!(holtburg.way, Way::At(41.9, 33.5));
    assert_eq!((holtburg.level, holtburg.min_level), ("10-15", 10));
    assert_eq!(holtburg.repeat, Repeat::After(72_000));
    let yaraq = all.iter().find(|a| a.name == "Unbidden Door, Yaraq");
    assert_eq!(yaraq.expect("the Yaraq door").way, Way::At(-21.4, -1.9));
    let busy = all.iter().find(|a| a.name == "Busy Door").expect("it");
    assert_eq!(busy.way, Way::Recall("/dn"));
    assert_eq!(busy.who, "Gatewright Tomiya Sen");
    let keeson = all.iter().find(|a| a.name == "Captain Keeson").expect("it");
    assert_eq!(
        keeson.way,
        Way::None,
        "a row with no known place still lists"
    );
    assert_eq!(coordinates("83.8N, 4.3W"), Some((83.8, -4.3)));
    assert_eq!(coordinates("Drift Network"), None);
}

#[test]
fn a_running_timer_waits_and_one_run_out_or_never_started_is_ready() {
    let state = world(
        120,
        vec![
            timer("holtburgunbiddendoor", 11_520.0),
            QuestTimerView {
                ready_at: Some(f64::NEG_INFINITY),
                ..timer("YaraqUnbiddenDoor", 0.0)
            },
        ],
    );
    let rows = rows_of(&state);
    assert_eq!(
        row(&rows, "Unbidden Door, Holtburg").standing,
        Standing::Wait(11_520.0)
    );
    assert_eq!(
        row(&rows, "Unbidden Door, Yaraq").standing,
        Standing::Ready,
        "whatever the name's case"
    );
    assert_eq!(
        row(&rows, "Busy Door").standing,
        Standing::Ready,
        "never done"
    );
    // An activity with no quest tells nothing.
    assert_eq!(row(&rows, "Guided Threads").standing, Standing::Unknown);
    assert_eq!(
        row(&rows, "Allegiance Gauntlet").standing,
        Standing::Unknown
    );
    // Before the quests are read nothing is called ready.
    let mut unread = world(120, Vec::new());
    unread.journal.quests_known = false;
    unread.journal.quests_read = None;
    assert_eq!(
        row(&rows_of(&unread), "Busy Door").standing,
        Standing::Unknown
    );
}

#[test]
fn an_activity_waits_on_the_longest_of_its_timers() {
    let state = world(
        20,
        vec![
            timer("sanamardrifttrophy", 600.0),
            timer("sanamarunbiddendoor", 900.0),
            timer("shoushidrifttrophy", 300.0),
        ],
    );
    let rows = rows_of(&state);
    assert_eq!(
        row(&rows, "Unbidden Door, Sanamar").standing,
        Standing::Wait(900.0)
    );
    assert_eq!(
        row(&rows, "Unbidden Door, Shoushi").standing,
        Standing::Wait(300.0)
    );
}

#[test]
fn the_quests_of_a_quiet_answer_count_where_the_journal_lacks_them() {
    let state = world(60, vec![timer("busydoorcomplete", 100.0)]);
    let asked = [
        timer("busydoorcomplete", 5_000.0),
        timer("helddoorcomplete", 700.0),
    ];
    let rows = rows(&Read {
        state: &state,
        asked: &asked,
        stamps: &BTreeMap::new(),
        tracker: &Quests::default(),
    });
    assert_eq!(row(&rows, "Busy Door").standing, Standing::Wait(100.0));
    assert_eq!(row(&rows, "Held Door").standing, Standing::Wait(700.0));
}

/// An activity whose quest is known by its start alone, and guessed.
fn guessed() -> &'static Activity {
    let line = "Doors\tA Door\t10\t72000\tadoor*\t\tADoor\tguess\tWho\tWhere\t/dn\t";
    Box::leak(Box::new(super::activity(line).expect("a whole row")))
}

#[test]
fn a_guessed_name_known_by_its_start_tells_only_when_a_timer_matches() {
    let standing = |quests| {
        let state = world(300, quests);
        let (stamps, tracker) = (BTreeMap::new(), Quests::default());
        let read = Read {
            state: &state,
            asked: &[],
            stamps: &stamps,
            tracker: &tracker,
        };
        super::standing(guessed(), &read, &super::held(&read))
    };
    assert_eq!(
        standing(vec![timer("adoorcomplete", 4_000.0)]),
        Standing::Wait(4_000.0)
    );
    assert_eq!(standing(Vec::new()), Standing::Unknown);
}

#[test]
fn a_drift_tier_waits_on_its_trophy_and_the_catalog_fills_in() {
    let state = world(300, vec![timer("driftcuratorshardpickup", 4_000.0)]);
    let mut tracker = Quests::default();
    for id in ["DriftedSummoning", "DriftTuskerBoss", "DriftTuskerFire"] {
        tracker.catalog.entries.push(CatalogEntry {
            id: id.into(),
            ..CatalogEntry::default()
        });
    }
    let server_now = u32::try_from(WALL).expect("before 2106");
    tracker.catalog.status = vec![
        Some(Status {
            cooldown: true,
            available_at: server_now + 3_600,
            ..Status::default()
        }),
        Some(Status::default()),
        None,
    ];
    let rows = rows(&Read {
        state: &state,
        asked: &[],
        stamps: &BTreeMap::new(),
        tracker: &tracker,
    });
    assert_eq!(
        row(&rows, "Curator of Torment").standing,
        Standing::Wait(4_000.0)
    );
    // With no timer read the catalog's cooldown tells.
    assert_eq!(
        row(&rows, "Drift Summoning").standing,
        Standing::Wait(3_600.0)
    );
    assert_eq!(
        row(&rows, "Tusker Den, Stormfist the Black").standing,
        Standing::Ready,
        "the catalog holds no cooldown for it"
    );
    assert_eq!(
        row(&rows, "Tusker Den, fire Tuskers").standing,
        Standing::Ready,
        "never done"
    );
}

#[test]
fn a_tally_shows_how_far_its_count_stands() {
    let state = world(
        200,
        vec![
            counter("ironsilllightkills", 412, 1_000),
            counter("miscounteddoortally", 30, 25),
            counter("huntcount_southauntask", 1, -1),
            timer("huntcount_southaunwait", -50.0),
            counter("huntcount_southaunaunrunner", 12, 50),
            counter("pvpdailybulwarkcount", 0, 5),
        ],
    );
    let rows = rows_of(&state);
    let sill = row(&rows, "Iron Sill, bottom floor");
    assert_eq!(
        (sill.progress, sill.standing),
        (Some((412, 1_000)), Standing::Ready)
    );
    assert_eq!(row(&rows, "Iron Sill, top floor").progress, None);
    assert_eq!(row(&rows, "Miscounted Door").progress, Some((25, 25)));
    let hunt = row(&rows, "Southern Hamlet, Aun hunt");
    assert_eq!(
        (hunt.progress, hunt.standing),
        (Some((12, 50)), Standing::Ready),
        "the hunter's species, with its timer run out"
    );
    assert_eq!(row(&rows, "Bulwark").progress, Some((0, 5)));
}

#[test]
fn surveys_count_within_the_server_s_day_and_start_over_at_midnight_us_eastern() {
    let state = world(200, vec![counter(SURVEY_COUNT, 3, -1)]);
    let of = |stamps: &BTreeMap<String, i64>| {
        let rows = rows(&Read {
            state: &state,
            asked: &[],
            stamps,
            tracker: &Quests::default(),
        });
        let r = row(&rows, "Thread surveys");
        (r.progress, r.standing)
    };
    let wall = i64::try_from(WALL).expect("a time");
    // 20:00 US Eastern: four hours of the day left.
    let day = Standing::Day(4.0 * 3_600.0);
    assert_eq!(
        of(&BTreeMap::new()),
        (None, day),
        "no answer with its times"
    );
    // The day's first survey was filed at 19:00, an hour ago.
    let today = BTreeMap::from([(SURVEY_DAY.to_owned(), wall - 3_600)]);
    assert_eq!(of(&today), (Some((3, 10)), day));
    // One filed at 23:00 the evening before is of the day before.
    let before = BTreeMap::from([(SURVEY_DAY.to_owned(), wall - 21 * 3_600)]);
    assert_eq!(of(&before), (Some((0, 10)), day));
    let never = BTreeMap::from([("busydoorcomplete".to_owned(), wall)]);
    assert_eq!(of(&never), (Some((0, 10)), day));
    // The Blessing waits 20 hours from its last call, which no timer tells.
    let rows = rows_of(&state);
    let blessing = row(&rows, "Allegiance Blessing");
    assert_eq!(blessing.standing, Standing::Unknown);
    assert_eq!(blessing.activity.repeat, Repeat::After(72_000));
}

#[test]
fn a_character_below_an_activity_s_level_cannot_do_it_now() {
    let rows = rows_of(&world(45, Vec::new()));
    let (rusting, held) = (row(&rows, "Rusting Door"), row(&rows, "Held Door"));
    assert!(!rusting.low && rusting.ready_now());
    assert!(held.low && !held.ready_now());
    assert_eq!(held.standing, Standing::Ready);
    assert_eq!(standing_words(held).0, "Level 60");
    assert_eq!(standing_words(rusting).0, "Ready");
    assert!(row_tip(held).contains(&"Your character is below level 60.".to_owned()));
    // A level not known yet dims nothing.
    assert!(!row(&rows_of(&world(0, Vec::new())), "Held Door").low);
}

#[test]
fn a_row_s_tooltip_names_its_contact_its_repeat_and_what_to_mind() {
    let rows = rows_of(&world(300, Vec::new()));
    assert_eq!(
        row_tip(row(&rows, "Iron Sill, top floor")),
        [
            "Contact: Coriel the Anchor-Clerk",
            "Ready again 20 hours after you finish it.",
            "Speak to Coriel first. Kills count once the tally is open.",
        ]
    );
    assert_eq!(
        repeat_words(Repeat::After(1_209_600)).as_deref(),
        Some("Ready again 14 days after you finish it.")
    );
    assert_eq!(
        repeat_words(Repeat::After(86_400)).as_deref(),
        Some("Ready again 1 day after you finish it.")
    );
    assert_eq!(
        repeat_words(Repeat::Day).as_deref(),
        Some("Starts over at midnight US Eastern.")
    );
    assert_eq!(repeat_words(Repeat::None), None);
    assert_eq!(standing_words(row(&rows, "Guided Threads")).0, "No timer");
    let unknown = Row {
        activity: guessed(),
        standing: Standing::Unknown,
        progress: None,
        low: false,
    };
    assert_eq!(standing_words(&unknown).0, "Not known");
    let guide = row_tip(row(&rows, "Guided Threads"));
    assert_eq!(
        guide.last().map(String::as_str),
        Some("The server keeps no timer Pyreal can read for this.")
    );
    let dravann = row_tip(row(&rows, "Dravann"));
    assert_eq!(
        dravann[1],
        "You can loot its trophy again 20 hours after the last one. You can turn in a trophy at any time."
    );
    assert!(row_tip(row(&rows, "Drift Summoning"))
        .contains(&"Ready again 20 hours after you finish it.".to_owned()));
    assert_eq!(
        row_tip(&unknown).last().map(String::as_str),
        Some("Pyreal has not read a timer for this yet.")
    );
}

#[test]
fn the_clock_cells_tell_each_reset_and_the_player_s_own_time() {
    // 20:00 US Eastern is 17:00 US Pacific; the player's clock is US Central.
    let [day, marks, event] = clock_cells(WALL, -6 * 3_600);
    assert_eq!((day.0, day.1.as_str()), ("Daily Reset", "in 4h"));
    assert_eq!(day.2[1], "That is 11:00 PM on your clock.");
    assert_eq!((marks.0, marks.1.as_str()), ("Double Marks", "in 1h"));
    assert_eq!(marks.2[1], "The next hour starts at 8:00 PM on your clock.");
    assert_eq!((event.0, event.1.as_str()), ("World Event", "in 30m"));
    assert_eq!(event.2[1], "That is 7:30 PM on your clock.");
    // Half an hour into the evening's hour.
    let [_, marks, _] = clock_cells(WALL + 90 * 60, 0);
    assert_eq!(marks.1, "on for 30m");
    assert_eq!(marks.2.len(), 1);
}
