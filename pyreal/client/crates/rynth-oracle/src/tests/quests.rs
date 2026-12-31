use super::{held, strings, NOW};
use crate::catalog::{detail_of, server_pack, validate, Catalog, Pack};
use crate::flags::{parse, parse_again_in, FlagStore, Line};
use crate::timer::{flag_state, is_kill_task, TimerState, Watcher};

#[test]
fn quest_lines_are_read_and_quoted_ones_are_not() {
    let q = parse("stipendtimer_0812 - 3 solves (1719432000)\"Stipend\" -1 72000").unwrap();
    assert_eq!(
        (q.key.as_str(), q.solves, q.max_solves),
        ("stipendtimer_0812", 3, -1)
    );
    assert_eq!((q.completed, q.repeat), (Some(1_719_432_000), 72_000));
    assert_eq!(q.description, "Stipend");
    let t = parse("12:01:44 BlankQuestFlag - 1 solves (0)\"\" 5 0").unwrap();
    assert_eq!(
        (t.key.as_str(), t.max_solves, t.completed),
        ("blankquestflag", 5, None)
    );
    assert_eq!(parse("Bob says, \"somequest - 1 solves (0)\""), None);
    assert!(parse("capped - 5 solves (0)\"\" 5 0").unwrap().at_limit());
}

#[test]
fn a_reply_completes_once_it_goes_quiet() {
    let mut s = FlagStore::default();
    let now = 100_000;
    assert_eq!(
        s.on_chat_line("alpha - 2 solves (1719432000)\"A\" -1 72000", now),
        Line::Quest
    );
    assert_eq!(
        s.on_chat_line("beta - 1 solves (1719432000)\"B\" 1 0", now + 100),
        Line::Quest
    );
    s.tick(now + 200, NOW);
    assert!(s.flags().is_empty() && s.loading());
    s.tick(now + 2000, NOW);
    assert!(s.flags().len() == 2 && !s.loading() && s.last_read == Some(NOW));
    assert_eq!(
        s.on_chat_line("Quest list is empty.", now + 3000),
        Line::Empty
    );
    s.tick(now + 3001, NOW);
    assert!(s.flags().is_empty());
    let off = "The command \"myquests\" is not currently enabled on this server.";
    assert_eq!(s.on_chat_line(off, now + 4000), Line::Disabled);
    assert!(s.server_disabled);
    assert_eq!(s.on_chat_line("You say, \"hello\"", now), Line::None);
}

#[test]
fn requests_keep_their_gap_and_the_servers_minute() {
    let mut s = FlagStore::default();
    assert!(s.request(50_000) && s.awaiting);
    assert!(!s.request(51_000));
    s.asked_elsewhere();
    assert!(!s.awaiting);
    let t = 100_000;
    assert!(s.request(t));
    let slow = "[MyQuests] This command may only be run once every 60 seconds.";
    assert_eq!(s.on_chat_line(slow, t + 200), Line::Throttled);
    assert!(s.throttle_left(t + 1000) > 50 && !s.request(t + 10_000));
    assert!(s.throttle_left(t + 61_000) == 0 && s.request(t + 61_000));
}

#[test]
fn a_reply_cut_short_is_merged() {
    let lines = |n: u32, solves: u32| -> Vec<String> {
        (0..n)
            .map(|i| format!("flag{i:03} - {solves} solves (1719432000)\"x\" -1 0"))
            .collect()
    };
    let mut s = held(&lines(100, 1));
    for l in lines(100, 2).iter().skip(90) {
        s.on_chat_line(l, 20_000);
    }
    s.tick(22_000, NOW);
    assert_eq!(s.flags().len(), 100);
    assert_eq!(
        (
            s.get("flag095").unwrap().solves,
            s.get("flag001").unwrap().solves
        ),
        (2, 1)
    );
    for l in lines(95, 3) {
        s.on_chat_line(&l, 40_000);
    }
    s.tick(42_000, NOW);
    assert!(s.flags().len() == 95 && s.get("flag099").is_none());
}

#[test]
fn old_or_refused_flags_are_read_again() {
    let mut s = held(&[format!(
        "daily - 5 solves ({})\"Daily\" -1 72000",
        NOW - 30 * 3600
    )]);
    assert!(s.get("daily").unwrap().ready(NOW));
    assert!(!s.needs_reread(NOW + 300, true) && !s.needs_reread(NOW + 18_000, false));
    assert!(s.needs_reread(NOW + 660, true));
    let again = "9:45:47 You may complete this quest again in 2h 50m 42s.";
    assert_eq!(s.on_chat_line(again, 300_000), Line::TooRecent);
    assert!(s.needs_reread(NOW, false));
    assert_eq!(
        s.on_chat_line("9:45:47 You have solved this quest too recently!", 300_000),
        Line::TooRecent
    );
    let mut quoted = FlagStore::default();
    for l in [
        "Someone tells you, \"You may complete this quest again in 1h 0m 0s.\"",
        "Someone tells you, \"You have solved this quest too recently!\"",
    ] {
        assert_eq!(quoted.on_chat_line(l, 1), Line::None);
    }
    assert!(!quoted.reread_wanted);
    let wait = |t: &str| parse_again_in(&format!("You may complete this quest again in {t}."));
    assert_eq!(wait("1d 3h 0m 5s"), Some(97_205));
    assert_eq!(wait("a while"), None);
}

#[test]
fn a_timer_is_announced_once_when_it_comes_up() {
    let mut s = held(&[
        format!("hourly - 1 solves ({NOW})\"Hourly\" -1 3600"),
        format!("daily - 1 solves ({})\"Daily\" -1 3600", NOW - 100_000),
        format!("never - 1 solves ({NOW})\"Once\" 1 0"),
    ]);
    let catalog = Catalog::default();
    let tracked = strings(&["hourly", "daily", "never", "unknown"]);
    let mut w = Watcher::default();
    let mut check =
        |s: &FlagStore, mins: i64| w.check(s, &catalog, Some(&tracked), NOW + mins * 60);
    assert!(check(&s, 10).is_empty() && check(&s, 59).is_empty());
    let up = check(&s, 61);
    assert!(up.len() == 1 && up[0].flag == "hourly");
    assert!(check(&s, 62).is_empty());
    s.on_chat_line(
        &format!("hourly - 2 solves ({})\"Hourly\" -1 3600", NOW + 4000),
        9000,
    );
    s.tick(12_000, NOW + 4000);
    assert!(check(&s, 80).is_empty());
    assert_eq!(check(&s, 140).len(), 1);

    let mut all = Watcher::default();
    let s = held(&[format!("hourly - 1 solves ({NOW})\"Hourly\" -1 3600")]);
    all.check(&s, &catalog, None, NOW + 600);
    assert_eq!(all.check(&s, &catalog, None, NOW + 3660).len(), 1);
    assert!(all
        .check(&FlagStore::default(), &catalog, None, NOW)
        .is_empty());
}

#[test]
fn kill_tasks_count_wait_and_finish() {
    let kill = |solves: i32, ago: i64| {
        parse(&format!(
            "killtaskdrudges - {solves} solves ({})\"\" 50 72000",
            NOW - ago
        ))
        .unwrap()
    };
    let f = kill(12, 3600);
    assert!(is_kill_task(&f));
    assert_eq!(
        flag_state(&f, true, NOW),
        (TimerState::InProgress, "38 left".into())
    );
    assert_eq!(
        flag_state(&kill(50, 3600), true, NOW),
        (TimerState::Waiting, "19h 0m".into())
    );
    assert_eq!(
        flag_state(&kill(50, 172_800), true, NOW),
        (TimerState::Done, "done".into())
    );
    let timed =
        |ago: i64| parse(&format!("stipend - 3 solves ({})\"\" -1 3600", NOW - ago)).unwrap();
    assert_eq!(
        flag_state(&timed(1800), true, NOW),
        (TimerState::Waiting, "30m 0s".into())
    );
    assert_eq!(
        flag_state(&timed(7200), true, NOW),
        (TimerState::Ready, "ready".into())
    );
    assert_eq!(
        flag_state(&timed(7200), false, NOW),
        (TimerState::Done, "completed".into())
    );
}

#[test]
fn quests_of_one_name_say_which_they_are() {
    assert_eq!(
        detail_of("Pickup timer for Gladiator Diemos Token. In Yanshi."),
        "Gladiator Diemos Token"
    );
    assert_eq!(
        detail_of("Timer for how often a player can collect a society stipend. See Master Mhoire."),
        "How often a player can collect a society stipend"
    );
    let mut c = Catalog::default();
    c.load(None, None);
    let q = c.get("PickedUpMarkerBoss10x").unwrap();
    assert_eq!(q.label(), "Colosseum Bosses: Gladiator Diemos Token");
    assert_eq!(q.short_label(), "Gladiator Diemos Token");
    assert_eq!(q.display_name(), "Colosseum Bosses");
}

#[test]
fn a_pack_fills_the_master_list_and_hides_what_the_server_lacks() {
    let mut c = Catalog::default();
    c.load(None, None);
    assert_eq!(
        (c.retail_count, c.server_count, c.hidden_count),
        (3565, 0, 0)
    );
    for (id, own, hidden) in [
        ("aelrynth", 712, 38),
        ("conquest", 546, 0),
        ("levistras", 464, 0),
    ] {
        c.load(None, server_pack(id).as_ref());
        assert_eq!((c.server_count, c.hidden_count), (own, hidden), "{id}");
        assert_eq!(c.retail_count, 3565 - hidden);
    }
    let csv = "QuestFlag,Quest,Info,Repeatable,MinDelta,MaxSolves,Source,NotOnServer\n\
               30MinAttributes,Another Name,,true,1800,,Set by a sage,\n\
               ownquest,Own Quest,Its info,,3600,2,,\n\
               pickedupmarkerboss10x,,,,,,,true\n";
    let pack = Pack {
        tag: "Test".into(),
        csv: csv.into(),
        from: "from a file".into(),
    };
    c.load(None, Some(&pack));
    assert_eq!(
        (c.retail_count, c.server_count, c.hidden_count),
        (3564, 1, 1)
    );
    let base = c.get("30minattributes").unwrap();
    assert_eq!(base.name, "Attribute and Skill Redistribution");
    assert_eq!(
        (base.min_delta, base.source.as_str()),
        (Some(1800), "Set by a sage")
    );
    let own = c.get("ownquest").unwrap();
    assert_eq!(own.server, "Test");
    assert_eq!(
        own.details(),
        "Its info (repeats after 1h 0m; at most 2 times)"
    );
    assert!(c.get("pickedupmarkerboss10x").is_none());

    let flags = held(&[
        "zzzz_custom_flag - 1 solves (1719432000)\"Custom\" -1 0".into(),
        "30minattributes - 4 solves (1719432000)\"x\" -1 1800".into(),
    ]);
    c.sync_discoveries(&flags);
    let new = c.get("zzzz_custom_flag").unwrap();
    assert!(new.is_new && new.label() == "(new) Custom");
    let known = c.get("30minattributes").unwrap();
    assert!(!known.is_new && known.is_complete(&flags) && known.is_repeatable(&flags));
    c.sync_discoveries(&FlagStore::default());
    assert!(c.get("zzzz_custom_flag").is_none());
    assert!(validate("x\nx\nx").is_err());
}
