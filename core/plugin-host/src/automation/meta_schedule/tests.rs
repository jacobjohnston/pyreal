//! The Meta Manager against RynthAi's, for the `/myquests` lines, the quest flags, the schedule's
//! timing and choices, each `mm_*` command, `/ra metamgr` and what a character keeps.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use super::*;
use crate::automation::Native;

/// A time to start from, Unix milliseconds.
const T: i64 = 1_765_000_000_000;
const SEC: i64 = 1000;
const MIN: i64 = 60_000;

/// A `/myquests` line for `name`, last solved `ago_s` seconds before `T`.
fn quest_line(name: &str, solves: i32, ago_s: i64, max: i32, delta_s: i64) -> String {
    format!(
        "{name} - {solves} solves ({})\"{name} timer\" {max} {delta_s}",
        T / 1000 - ago_s
    )
}

fn going(meta: &str) -> Inputs<'_> {
    Inputs {
        in_world: true,
        macro_running: true,
        current_meta: meta,
        blocker: None,
        can_poll: true,
        held: None,
    }
}

fn rule(trigger: Trigger, quest: &str, minutes: f64, meta: &str) -> RuleSettings {
    RuleSettings {
        trigger,
        quest: quest.into(),
        minutes,
        meta: meta.into(),
        ..RuleSettings::default()
    }
}

/// A manager switched on with `rules`, no gap between switches.
fn on_with(rules: &[RuleSettings]) -> Scheduler {
    let mut s = Scheduler::default();
    s.load(ScheduleConfig {
        enabled: true,
        min_gap_seconds: 0,
        rules: rules.iter().cloned().map(Rule::of).collect(),
        ..ScheduleConfig::default()
    });
    s
}

fn loads(a: &Action) -> Option<(usize, &str)> {
    match a {
        Action::LoadMeta { rule, meta, .. } => Some((*rule, meta.as_str())),
        _ => None,
    }
}

// ── /myquests lines ────────────────────────────────────────────────────────────────────────

#[test]
fn a_quest_line_reads_its_name_solves_times_and_message() {
    let Some(MyQuestsLine::Quest(e)) = parse_my_quests(
        "stipendtimer_monthly - 2 solves (1759276800)\"Monthly stipend\" -1 2592000",
    ) else {
        panic!("a quest line");
    };
    assert_eq!(e.name, "stipendtimer_monthly");
    assert_eq!(e.solves, 2);
    assert_eq!(e.last_solved_unix, 1_759_276_800);
    assert_eq!(e.message, "Monthly stipend");
    assert_eq!((e.max_solves, e.min_delta_seconds), (-1, 2_592_000));
    assert_eq!(e.ready_at_ms(), Some((1_759_276_800 + 2_592_000) * 1000));
    assert!(!e.at_solve_limit());
}

#[test]
fn a_space_before_the_message_and_a_quote_inside_it_are_read() {
    let Some(MyQuestsLine::Quest(e)) =
        parse_my_quests("  blankaug - 1 solves (1609459200) \"The \"Blank\" Aug\" 1 0 ")
    else {
        panic!("a quest line");
    };
    assert_eq!(e.name, "blankaug");
    assert_eq!(e.message, "The \"Blank\" Aug");
    assert!(e.at_solve_limit(), "one solve of one");
    assert_eq!(e.ready_at_ms(), None);
    assert!(!e.is_ready(i64::MAX));
}

#[test]
fn the_empty_disabled_and_rate_limited_answers_are_told_apart_from_other_lines() {
    assert_eq!(
        parse_my_quests("Quest list is empty."),
        Some(MyQuestsLine::Empty)
    );
    assert_eq!(
        parse_my_quests("The command \"myquests\" is not currently enabled on this server."),
        Some(MyQuestsLine::Disabled)
    );
    assert_eq!(
        parse_my_quests("This command may only be run once every 60 seconds."),
        Some(MyQuestsLine::RateLimited)
    );
    for other in [
        "",
        "You say, \"hi\"",
        "Mira tells you, \"blightlord - 1 solves (1)\"\" -1 5\"",
        "blightlord - one solves (1)\"\" -1 5",
        "blightlord - 1 solves (1)\"\" -1",
    ] {
        assert_eq!(parse_my_quests(other), None, "{other}");
    }
}

#[test]
fn a_quest_is_ready_once_its_last_solve_and_delta_have_passed() {
    let Some(MyQuestsLine::Quest(e)) = parse_my_quests(&quest_line("hive", 3, 100, -1, 3600))
    else {
        panic!("a quest line");
    };
    let at = T - 100 * SEC + 3600 * SEC;
    assert_eq!(e.ready_at_ms(), Some(at));
    assert!(!e.is_ready(at - 1));
    assert!(e.is_ready(at));
}

// ── The quest flags ────────────────────────────────────────────────────────────────────────

#[test]
fn the_quest_flags_read_only_while_a_refresh_is_open_and_end_a_second_after_the_last_line() {
    let mut q = QuestTracker::default();
    assert!(!q.on_chat_line(&quest_line("hive", 1, 10, -1, 60), T));
    assert_eq!(q.count(), 0, "no refresh is open");

    assert!(q.refresh(true, true, T));
    assert!(!q.refresh(true, true, T), "one refresh at a time");
    assert!(
        q.on_chat_line(&quest_line("Hive", 1, 10, -1, 60), T + 100),
        "quiet"
    );
    assert!(!q.on_chat_line("You say, \"hi\"", T + 150));
    q.tick(T + 1000);
    assert!(q.is_refreshing(), "less than a second after the last line");
    q.tick(T + 1100);
    assert!(!q.is_refreshing());
    assert_eq!(q.last_status, "1 flags");
    assert_eq!(q.last_refresh_ms, Some(T + 1100));
    assert!(q.has_flag("HIVE"));
    let f = q.flag("hive").expect("kept by its name in lower case");
    assert_eq!(f.description, "Hive timer");
    assert_eq!(f.completed_on_ms, Some(T - 10 * SEC));
    assert_eq!(f.repeat_ms, 60 * SEC);
    assert!(!f.is_ready(T));
    assert_eq!(f.time_until_ready_ms(T), 50 * SEC);
    assert!(f.is_ready(T + 50 * SEC));

    // A refresh the manager's poll opened is not quiet.
    q.expect_reply(T + 2000);
    assert!(!q.on_chat_line("Quest list is empty.", T + 2100));
    assert_eq!(q.last_status, "quest list is empty");
    assert_eq!(q.refresh_generation, 2);
}

#[test]
fn a_once_only_flag_is_never_ready_and_an_unanswered_refresh_gives_up_after_fifteen_seconds() {
    let mut q = QuestTracker::default();
    q.expect_reply(T);
    q.on_chat_line(&quest_line("blankaug", 1, 10_000, 1, 0), T);
    q.on_chat_line(&quest_line("stipend", 1, 10_000, -1, 60), T);
    assert!(!q.flag("blankaug").unwrap().is_ready(T));
    assert!(q.flag("stipend").unwrap().is_ready(T));

    let mut q = QuestTracker::default();
    q.refresh(false, true, T);
    q.tick(T + 14_999);
    assert!(q.is_refreshing());
    q.tick(T + 15_000);
    assert_eq!(q.last_status, "no reply from server");
    assert!(!q.refresh(false, false, T), "nothing can be sent");

    q.refresh(false, true, T);
    q.on_chat_line(
        "The command \"myquests\" is not currently enabled on this server.",
        T,
    );
    assert!(q.disabled && !q.is_refreshing());
}

// ── Polls and answers ──────────────────────────────────────────────────────────────────────

#[test]
fn a_quest_rule_polls_myquests_and_hides_only_the_answer_to_its_own_poll() {
    let mut s = on_with(&[rule(Trigger::QuestReady, "hive", 0.0, "Hive.af")]);
    assert_eq!(s.tick(T, &going("")), Action::SendPoll);
    assert!(s.poll_in_flight());
    assert!(s.on_chat_line(&quest_line("hive", 1, 10, -1, 3600), T + 200));
    assert!(!s.on_chat_line("You say, \"hi\"", T + 250));
    assert_eq!(s.tick(T + 1000, &going("")), Action::None);
    assert!(s.poll_in_flight(), "the answer may still be coming");
    assert_eq!(s.tick(T + 1700, &going("")), Action::None);
    assert!(!s.poll_in_flight());
    assert!(s.have_quest_list());
    assert_eq!(s.quest_state("HIVE", T + 1700).0, QuestState::Waiting);
    // A line after the answer ended is someone else's.
    assert!(!s.on_chat_line(&quest_line("hive", 1, 10, -1, 3600), T + 3000));
}

#[test]
fn a_quest_missing_from_a_whole_answer_was_never_done_and_its_rule_fires() {
    let mut s = on_with(&[rule(Trigger::QuestReady, "Blightlord", 0.0, "Lair.af")]);
    assert_eq!(s.quest_state("blightlord", T).0, QuestState::Unknown);
    assert_eq!(s.tick(T, &going("Hunt.af")), Action::SendPoll);
    s.on_chat_line(&quest_line("hive", 1, 10, -1, 3600), T + 100);
    let a = s.tick(T + 1600, &going("Hunt.af"));
    assert_eq!(loads(&a), Some((0, "Lair.af")));
    let Action::LoadMeta { reason, why, .. } = a else {
        unreachable!()
    };
    assert_eq!(reason, "quest Blightlord ready");
    assert_eq!(why, reason);
    assert_eq!(s.last_switch_text(), "Lair.af (quest Blightlord ready)");

    // An empty answer is a whole one too.
    let mut s = on_with(&[rule(Trigger::QuestReady, "x", 0.0, "X.af")]);
    assert_eq!(s.tick(T, &going("")), Action::SendPoll);
    assert!(s.on_chat_line("Quest list is empty.", T + 100));
    assert_eq!(loads(&s.tick(T + 200, &going(""))), Some((0, "X.af")));
}

#[test]
fn the_own_echo_of_a_poll_is_passed_over_and_someone_elses_question_shows_its_answer() {
    let mut s = on_with(&[rule(Trigger::QuestReady, "hive", 0.0, "Hive.af")]);
    assert_eq!(s.tick(T, &going("")), Action::SendPoll);
    // The poll comes back as a line sent and is still the manager's.
    s.note_typed_query(T + 50);
    assert!(s.on_chat_line(&quest_line("a", 1, 10, -1, 60), T + 100));
    // The player asks too, so the rest shows.
    s.note_typed_query(T + 200);
    assert!(!s.on_chat_line(&quest_line("b", 1, 10, -1, 60), T + 300));
    s.tick(T + 2000, &going(""));
    assert_eq!(s.quest_count(), 2);
    // Someone else's whole answer counts as a poll.
    assert_eq!(s.last_poll_ms(), Some(T + 2000));

    // An echo later than five seconds is someone asking.
    let mut s = on_with(&[rule(Trigger::QuestReady, "hive", 0.0, "Hive.af")]);
    s.tick(T, &going(""));
    s.tick(T + 5001, &going(""));
    s.note_typed_query(T + 5001);
    assert!(!s.on_chat_line(&quest_line("a", 1, 10, -1, 60), T + 5100));
}

#[test]
fn someone_elses_answer_at_login_spares_the_first_poll() {
    let mut s = on_with(&[rule(Trigger::QuestReady, "hive", 0.0, "Hive.af")]);
    s.note_shown_query(T);
    assert!(!s.on_chat_line(&quest_line("hive", 1, 10, -1, 3600), T + 100));
    assert_eq!(s.tick(T + 1700, &going("")), Action::None);
    assert!(s.have_quest_list());
    assert_eq!(s.tick(T + 1700 + 5 * MIN - 1, &going("")), Action::None);
    assert_eq!(s.tick(T + 1700 + 5 * MIN, &going("")), Action::SendPoll);
}

#[test]
fn polls_follow_the_minutes_set_and_stop_where_the_server_refuses_them() {
    let mut s = on_with(&[rule(Trigger::QuestReady, "hive", 0.0, "Hive.af")]);
    s.set_poll_minutes(0);
    assert_eq!(s.config().poll_minutes, 1, "at least a minute");
    s.set_poll_minutes(3);
    assert_eq!(s.tick(T, &going("")), Action::SendPoll);
    // With no answer the poll gives up after fifteen seconds, and the next keeps its interval.
    assert_eq!(s.tick(T + 14_999, &going("")), Action::None);
    assert!(s.poll_in_flight());
    s.tick(T + 15_000, &going(""));
    assert!(!s.poll_in_flight());
    assert_eq!(s.tick(T + 3 * MIN - 1, &going("")), Action::None);
    assert_eq!(s.tick(T + 3 * MIN, &going("")), Action::SendPoll);
    // Poll now sends at the next tick.
    s.on_chat_line(
        "This command may only be run once every 60 seconds.",
        T + 3 * MIN + 1,
    );
    s.request_poll();
    assert_eq!(s.tick(T + 3 * MIN + 2, &going("")), Action::SendPoll);
    // Not out of the world, nor with no line to send.
    let mut idle = on_with(&[rule(Trigger::QuestReady, "hive", 0.0, "Hive.af")]);
    let away = Inputs {
        in_world: false,
        ..going("")
    };
    assert_eq!(idle.tick(T, &away), Action::None);
    let mute = Inputs {
        can_poll: false,
        ..going("")
    };
    assert_eq!(idle.tick(T, &mute), Action::None);

    s.on_chat_line(
        "The command \"myquests\" is not currently enabled on this server.",
        T + 3 * MIN + 3,
    );
    assert!(s.server_disabled());
    s.request_poll();
    assert_eq!(s.tick(T + 10 * MIN, &going("")), Action::None);
    assert_eq!(
        s.rule_state(0, T + 10 * MIN),
        "/myquests is off on this server"
    );
    // Switched off and on, it tries again.
    s.set_enabled(false);
    s.set_enabled(true);
    assert!(!s.server_disabled());
    assert_eq!(s.tick(T + 10 * MIN, &going("")), Action::SendPoll);
}

// ── Choosing and timing ────────────────────────────────────────────────────────────────────

#[test]
fn the_first_due_rule_from_the_top_wins_and_a_fired_quest_rule_holds_first_place() {
    let mut s = on_with(&[
        rule(Trigger::QuestReady, "hive", 0.0, "Hive.af"),
        rule(Trigger::EveryMinutes, "", 0.0, "Farm.af"),
    ]);
    assert_eq!(s.tick(T, &going("Farm.af")), Action::SendPoll);
    s.on_chat_line(&quest_line("hive", 1, 7200, -1, 3600), T + 100);
    assert_eq!(
        loads(&s.tick(T + 2000, &going("Farm.af"))),
        Some((0, "Hive.af"))
    );
    // The quest is still ready, so the rule holds first place and nothing below it fires.
    assert_eq!(s.tick(T + 3000, &going("Hive.af")), Action::None);
    assert_eq!(
        s.rule_state(0, T + 3000),
        "fired, holding while the quest is ready"
    );
    assert_eq!(s.find_winner(T + 3000, "Hive.af"), None);
    // The next answer shows it solved again, so the hold ends and the rule below fires.
    s.request_poll();
    assert_eq!(s.tick(T + 4000, &going("Hive.af")), Action::SendPoll);
    s.on_chat_line(&quest_line("hive", 2, 0, -1, 3600), T + 4100);
    assert_eq!(
        loads(&s.tick(T + 6000, &going("Hive.af"))),
        Some((1, "Farm.af"))
    );
    assert_eq!(s.config().rules[0].fire_count, 1);
}

#[test]
fn a_switch_waits_for_the_run_the_gap_and_a_blocker_at_most_the_wait_set() {
    let mut s = on_with(&[rule(Trigger::EveryMinutes, "", 1.0, "Farm.af")]);
    s.set_min_gap_seconds(30);
    let stopped = Inputs {
        macro_running: false,
        ..going("")
    };
    s.tick(T, &stopped);
    assert_eq!(s.tick(T + MIN, &stopped), Action::None);
    assert_eq!(s.rule_state(0, T + MIN), "waiting: macro stopped");
    s.set_allow_while_stopped(true);
    assert_eq!(loads(&s.tick(T + MIN + 1, &stopped)), Some((0, "Farm.af")));
    s.set_allow_while_stopped(false);

    // Due again a minute later while fighting, it waits up to sixty seconds, then switches anyway.
    let fighting = Inputs {
        blocker: Some("combat"),
        ..going("")
    };
    let due = T + 2 * MIN + 1;
    assert_eq!(s.tick(due, &fighting), Action::None);
    assert_eq!(s.wait_reason(), "combat");
    assert_eq!(s.rule_state(0, due), "waiting: combat");
    assert_eq!(s.tick(due + 59_999, &fighting), Action::None);
    let a = s.tick(due + 60_000, &fighting);
    let Action::LoadMeta {
        reason, waited_for, ..
    } = a
    else {
        panic!("switches after the wait");
    };
    assert_eq!(reason, "every 1 min; waited 60 s for combat");
    assert_eq!(waited_for.as_deref(), Some("combat"));

    // Two switches are at least the gap apart.
    let mut s = on_with(&[
        rule(Trigger::EveryMinutes, "", 0.0, "A.af"),
        rule(Trigger::Countdown, "", 0.5, "B.af"),
    ]);
    s.set_min_gap_seconds(30);
    s.set_rule_enabled(0, false);
    s.start_countdown(1, None, T);
    assert_eq!(loads(&s.tick(T + 30 * SEC, &going(""))), Some((1, "B.af")));
    s.set_rule_enabled(0, true);
    assert_eq!(s.tick(T + 31 * SEC, &going("")), Action::None);
    assert_eq!(s.wait_reason(), "minimum gap");
    assert_eq!(loads(&s.tick(T + 60 * SEC, &going(""))), Some((0, "A.af")));
}

#[test]
fn the_wait_for_a_blocker_starts_when_the_gap_ends() {
    let mut s = on_with(&[rule(Trigger::EveryMinutes, "", 0.0, "A.af")]);
    s.set_min_gap_seconds(30);
    s.set_max_wait_seconds(10);
    assert!(loads(&s.tick(T, &going(""))).is_some());
    let busy = Inputs {
        blocker: Some("looting"),
        ..going("")
    };
    assert_eq!(s.tick(T + 1000, &busy), Action::None);
    assert_eq!(s.wait_reason(), "minimum gap");
    assert_eq!(s.tick(T + 39_999, &busy), Action::None);
    assert_eq!(s.wait_reason(), "looting");
    assert!(loads(&s.tick(T + 40_000, &busy)).is_some());
}

#[test]
fn an_after_minutes_rule_counts_from_the_meta_loaded_and_an_every_rule_from_the_switch_on() {
    let mut s = on_with(&[rule(Trigger::AfterMinutesOnMeta, "", 10.0, "Sell.af")]);
    assert_eq!(s.tick(T, &going("Hunt.af")), Action::None);
    assert_eq!(s.tick(T + 5 * MIN, &going("Hunt.af")), Action::None);
    // With another meta loaded the minutes start again.
    assert_eq!(s.tick(T + 6 * MIN, &going("Other.af")), Action::None);
    assert_eq!(s.tick(T + 15 * MIN, &going("Other.af")), Action::None);
    let a = s.tick(T + 16 * MIN, &going("Other.af"));
    let Action::LoadMeta { reason, .. } = a else {
        panic!("ten minutes on the meta");
    };
    assert_eq!(reason, "10 min on Other.af");
    // Loading counts as a new load, even of the same meta.
    assert_eq!(s.tick(T + 25 * MIN, &going("Other.af")), Action::None);
    assert!(loads(&s.tick(T + 26 * MIN, &going("Other.af"))).is_some());

    let mut s = on_with(&[rule(Trigger::EveryMinutes, "", 2.5, "Farm.af")]);
    s.tick(T, &going(""));
    assert_eq!(s.tick(T + 150 * SEC - 1, &going("")), Action::None);
    assert!(loads(&s.tick(T + 150 * SEC, &going(""))).is_some());
    assert_eq!(s.tick(T + 299 * SEC, &going("")), Action::None);
    // Switched off and on, the timer starts again.
    s.set_enabled(false);
    s.set_enabled(true);
    s.tick(T + 299 * SEC, &going(""));
    assert_eq!(s.tick(T + 300 * SEC, &going("")), Action::None);
    assert!(loads(&s.tick(T + 449 * SEC, &going(""))).is_some());
}

#[test]
fn a_countdown_fires_when_it_runs_out_and_a_repeating_one_starts_again() {
    let mut s = on_with(&[rule(Trigger::Countdown, "", 2.0, "Farm.af")]);
    assert_eq!(s.rule_state(0, T), "not started");
    assert_eq!(s.due_at(&s.config().rules[0], T), Due::Unknown);
    assert!(s.start_countdown(0, None, T));
    assert_eq!(s.due_at(&s.config().rules[0], T), Due::At(T + 2 * MIN));
    assert_eq!(s.tick(T + 2 * MIN - 1, &going("")), Action::None);
    let a = s.tick(T + 2 * MIN, &going(""));
    let Action::LoadMeta { reason, .. } = a else {
        panic!("the countdown ran out");
    };
    assert_eq!(reason, "2 min countdown done");
    assert_eq!(
        s.config().rules[0].s.countdown_ends_unix_ms,
        T + 4 * MIN,
        "it runs again"
    );
    // Another time for one run, then stopped.
    assert!(s.start_countdown(0, Some(0.5), T + 3 * MIN));
    assert_eq!(
        s.config().rules[0].s.countdown_ends_unix_ms,
        T + 3 * MIN + 30 * SEC
    );
    assert!(s.stop_countdown(0));
    assert!(!s.stop_countdown(0), "none runs");

    let mut once = on_with(&[RuleSettings {
        repeat: false,
        ..rule(Trigger::Countdown, "", 1.0, "Farm.af")
    }]);
    once.start_countdown(0, None, T);
    assert!(loads(&once.tick(T + MIN, &going(""))).is_some());
    assert_eq!(once.config().rules[0].s.countdown_ends_unix_ms, 0);
    assert!(!once.start_countdown(5, None, T));
    let mut quest = on_with(&[rule(Trigger::QuestReady, "x", 1.0, "X.af")]);
    assert!(!quest.start_countdown(0, None, T), "not a countdown");
}

#[test]
fn a_one_shot_rule_fires_once_until_it_is_re_armed() {
    let mut s = on_with(&[RuleSettings {
        repeat: false,
        ..rule(Trigger::EveryMinutes, "", 0.0, "Farm.af")
    }]);
    assert!(loads(&s.tick(T, &going(""))).is_some());
    assert!(s.config().rules[0].s.fired);
    assert!(s.consume_dirty(), "a fired one-shot is kept");
    assert_eq!(s.tick(T + MIN, &going("")), Action::None);
    assert_eq!(s.rule_state(0, T + MIN), "fired (one-shot)");
    assert!(s.reset_rule(0));
    assert!(loads(&s.tick(T + 2 * MIN, &going(""))).is_some());

    let mut q = on_with(&[RuleSettings {
        repeat: false,
        fired: true,
        ..rule(Trigger::QuestReady, "x", 0.0, "X.af")
    }]);
    assert!(!q.has_quest_rules(), "a fired one-shot polls for nothing");
    assert_eq!(q.tick(T, &going("")), Action::None);
}

#[test]
fn an_only_on_rule_fires_only_while_that_meta_is_loaded() {
    assert!(meta_matches("", ""));
    assert!(meta_matches("Hunt", "HUNT.af"));
    assert!(meta_matches("hunt.met", "C:/Metas/Hunt.af"));
    assert!(!meta_matches("Hunt", ""));
    assert!(!meta_matches("Hunt", "Hunter.af"));
    let mut s = on_with(&[RuleSettings {
        only_on_meta: "Hunt.af".into(),
        ..rule(Trigger::EveryMinutes, "", 0.0, "Sell.af")
    }]);
    assert_eq!(s.tick(T, &going("Other.af")), Action::None);
    assert!(loads(&s.tick(T + 1, &going("hunt.met"))).is_some());
}

#[test]
fn a_rule_with_no_meta_or_a_failed_load_is_passed_over_until_it_is_re_armed() {
    let mut s = on_with(&[
        rule(Trigger::EveryMinutes, "", 0.0, ""),
        rule(Trigger::EveryMinutes, "", 0.0, "Gone.af"),
    ]);
    assert_eq!(s.rule_state(0, T), "no meta picked");
    assert_eq!(loads(&s.tick(T, &going(""))), Some((1, "Gone.af")));
    s.report_load_failed(1, "not found in the Meta folder");
    assert_eq!(s.rule_state(1, T), "error: not found in the Meta folder");
    assert_eq!(
        s.last_switch_text(),
        "failed: Gone.af (not found in the Meta folder)"
    );
    assert_eq!(s.tick(T + MIN, &going("")), Action::None);
    s.reset_rule(1);
    assert!(loads(&s.tick(T + MIN + 1, &going(""))).is_some());
}

#[test]
fn nothing_fires_while_the_manager_is_off() {
    let mut s = on_with(&[rule(Trigger::EveryMinutes, "", 0.0, "A.af")]);
    s.set_enabled(false);
    assert_eq!(s.tick(T, &going("")), Action::None);
    assert_eq!(s.view(T, "").first_match, None);
}

#[test]
fn the_view_holds_what_rynthais_schedule_snapshot_holds() {
    let mut s = on_with(&[
        rule(Trigger::QuestReady, "hive", 0.0, "Hive.af"),
        rule(Trigger::QuestReady, "never", 0.0, "Never.af"),
        rule(Trigger::QuestReady, "fresh", 0.0, "Fresh.af"),
        rule(Trigger::Countdown, "", 4.0, "Farm.af"),
    ]);
    let v = s.view(T, "");
    assert!(v.enabled && v.polling && !v.have_quest_list);
    assert_eq!(
        (v.poll_minutes, v.max_wait_seconds, v.min_gap_seconds),
        (5, 60, 0)
    );
    assert_eq!(v.rules[0].due, Due::Unknown);
    assert_eq!(v.rules[0].state, "no /myquests yet");
    assert_eq!(v.rules[3].state, "not started");
    assert_eq!(v.first_match, None);

    s.tick(T, &going(""));
    s.set_rule_enabled(2, false);
    s.on_chat_line(&quest_line("hive", 1, 10, -1, 3600), T + 10);
    s.on_chat_line(&quest_line("never", 1, 10, 1, 3600), T + 10);
    s.start_countdown(3, None, T);
    let v = s.view(T + 20, "");
    assert_eq!(v.quest_count, 2);
    assert_eq!(v.last_poll_ms, Some(T));
    assert_eq!(v.rules[0].due, Due::At(T - 10 * SEC + 3600 * SEC));
    assert_eq!(v.rules[0].state, "");
    assert_eq!(v.rules[1].due, Due::Never);
    assert_eq!(v.rules[1].state, "never (solve limit reached)");
    assert_eq!(v.rules[2].state, "off");
    assert_eq!(v.rules[3].due, Due::At(T + 4 * MIN));
    assert_eq!(v.rules[3].settings.minutes, 4.0);

    s.set_rule_enabled(2, true);
    s.tick(T + 2000, &going(""));
    let v = s.view(T + 2000, "");
    assert!(v.have_quest_list);
    // A quest never done is ready since always, at a fixed time.
    assert_eq!(v.rules[2].due, Due::At(1));
    assert_eq!(v.first_match, None, "the fresh quest's rule just fired");
    assert_eq!(v.last_switch, "Fresh.af (quest fresh ready)");
    assert_eq!(v.last_switch_ms, Some(T + 2000));
    assert_eq!(v.rules[2].fire_count, 1);
    assert_eq!(v.rules[2].last_fired_ms, Some(T + 2000));
}

#[test]
fn the_status_says_each_rule_and_its_time_in_plain_sentences() {
    let mut s = on_with(&[
        rule(Trigger::EveryMinutes, "", 90.0, "Farm.af"),
        RuleSettings {
            only_on_meta: "Hunt.af".into(),
            repeat: false,
            ..rule(Trigger::Countdown, "", 2.0, "Sell.af")
        },
    ]);
    s.tick(T, &going(""));
    let lines = s.status_lines(T + 30 * MIN + 5 * SEC, "");
    assert_eq!(
        lines,
        [
            "The Meta Manager is on with 2 rules.",
            "It has no quest rules, so it does not poll /myquests.",
            "A switch waits up to 60 s for a safe moment, at least 0 s after the last one.",
            "Rule 1 loads Farm.af when every 90 min, each time. Now in 59m 55s.",
            "Rule 2 loads Sell.af when countdown 2 min while Hunt.af is loaded, once. Now not started.",
        ]
    );
    assert_eq!(ago(59 * SEC), "59s");
    assert_eq!(ago(3 * 3600 * SEC + 20 * MIN), "3h 20m");
    assert_eq!(ago(2 * 86_400 * SEC + 4 * 3600 * SEC), "2d 4h");
    assert_eq!(num(2.5), "2.5");
    assert_eq!(num(30.0), "30");
    assert_eq!(num(0.125), "0.13");
}

#[test]
fn the_settings_are_brought_within_rynthais_ranges() {
    let mut s = Scheduler::default();
    s.load(ScheduleConfig {
        poll_minutes: 5000,
        max_wait_seconds: -1,
        min_gap_seconds: 99_999,
        rules: vec![Rule::of(RuleSettings {
            quest: "  hive ".into(),
            meta: " A.af ".into(),
            minutes: f64::NAN,
            ..RuleSettings::default()
        })],
        ..ScheduleConfig::default()
    });
    let c = s.config();
    assert_eq!(
        (c.poll_minutes, c.max_wait_seconds, c.min_gap_seconds),
        (1440, 0, 3600)
    );
    assert_eq!(c.rules[0].s.quest, "hive");
    assert_eq!(c.rules[0].s.meta, "A.af");
    assert_eq!(c.rules[0].s.minutes, 0.0);
    assert!(!s.consume_dirty(), "reading is no change");
    s.add_rule(&RuleSettings {
        minutes: 1e9,
        fired: true,
        ..RuleSettings::default()
    });
    assert_eq!(s.config().rules[1].s.minutes, 100_000.0);
    assert!(!s.config().rules[1].s.fired, "a new rule is armed");
}

// ── The mm_* commands ──────────────────────────────────────────────────────────────────────

#[test]
fn each_mm_op_reads_as_rynthais_apply_schedule_command_reads_it() {
    let r = RuleSettings::default();
    let op = |o: &str, i: i64, v: &str| ScheduleCmd::from_op(o, i, v, Some(r.clone()));
    assert_eq!(
        op("mm_enabled", 0, "True"),
        Some(ScheduleCmd::Enabled(true))
    );
    assert_eq!(
        op("mm_enabled", 0, "yes"),
        Some(ScheduleCmd::Enabled(false))
    );
    assert_eq!(
        op("mm_poll_minutes", 0, "7"),
        Some(ScheduleCmd::PollMinutes(7))
    );
    assert_eq!(op("mm_poll_minutes", 0, "0"), None);
    assert_eq!(op("mm_poll_minutes", 0, "x"), None);
    assert_eq!(op("mm_max_wait", 0, "90"), Some(ScheduleCmd::MaxWait(90)));
    assert_eq!(op("mm_max_wait", 0, ""), Some(ScheduleCmd::MaxWait(0)));
    assert_eq!(op("mm_min_gap", 0, "15"), Some(ScheduleCmd::MinGap(15)));
    assert_eq!(
        op("mm_allow_stopped", 0, "true"),
        Some(ScheduleCmd::AllowStopped(true))
    );
    assert_eq!(op("mm_add", -1, ""), Some(ScheduleCmd::Add(r.clone())));
    assert_eq!(ScheduleCmd::from_op("mm_add", -1, "", None), None);
    assert_eq!(
        op("mm_update", 2, ""),
        Some(ScheduleCmd::Update(2, r.clone()))
    );
    assert_eq!(op("mm_delete", 1, ""), Some(ScheduleCmd::Delete(1)));
    assert_eq!(op("mm_delete", -1, ""), None);
    assert_eq!(op("mm_move", 3, "-1"), Some(ScheduleCmd::Move(3, -1)));
    assert_eq!(
        op("mm_rule_enabled", 0, "false"),
        Some(ScheduleCmd::RuleEnabled(0, false))
    );
    assert_eq!(
        op("mm_countdown_start", 0, ""),
        Some(ScheduleCmd::CountdownStart(0, None))
    );
    assert_eq!(
        op("mm_countdown_start", 0, "45"),
        Some(ScheduleCmd::CountdownStart(0, Some(45.0)))
    );
    assert_eq!(
        op("mm_countdown_start", 0, "-3"),
        Some(ScheduleCmd::CountdownStart(0, None))
    );
    assert_eq!(
        op("mm_countdown_stop", 4, ""),
        Some(ScheduleCmd::CountdownStop(4))
    );
    assert_eq!(op("mm_reset", -1, ""), Some(ScheduleCmd::Reset(None)));
    assert_eq!(op("mm_reset", 2, ""), Some(ScheduleCmd::Reset(Some(2))));
    assert_eq!(op("mm_poll_now", 0, ""), Some(ScheduleCmd::PollNow));
    assert_eq!(op("set_enabled", 0, "true"), None);
}

/// A folder of its own, removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "pyreal-meta-schedule-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("a folder");
        Self(p)
    }

    fn login(&self) -> Native {
        Native::open(Some(&self.0), "Thistledown", "Mira")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const HUNT: &str = "STATE: {Default}\n\tIF:\tAlways\n\t\tDO:\tSetState {Hunt}\nSTATE: {Hunt}\n\tIF:\tAlways\n\t\tDO:\tSetOpt {EnableCombat} {True}\n";

#[test]
fn each_command_changes_the_schedule_as_its_op_does() {
    let dir = Scratch::new();
    let mut n = dir.login();
    let every = rule(Trigger::EveryMinutes, "", 10.0, "A.af");
    let count = rule(Trigger::Countdown, "", 3.0, "B.af");
    n.meta_schedule_cmd(ScheduleCmd::Add(every.clone()))
        .unwrap();
    n.meta_schedule_cmd(ScheduleCmd::Add(count.clone()))
        .unwrap();
    n.meta_schedule_cmd(ScheduleCmd::Enabled(true)).unwrap();
    n.meta_schedule_cmd(ScheduleCmd::PollMinutes(0)).unwrap();
    n.meta_schedule_cmd(ScheduleCmd::MaxWait(5000)).unwrap();
    n.meta_schedule_cmd(ScheduleCmd::MinGap(-4)).unwrap();
    n.meta_schedule_cmd(ScheduleCmd::AllowStopped(true))
        .unwrap();
    let v = n.meta_schedule_view();
    assert!(v.enabled && v.allow_while_stopped);
    assert_eq!(
        (v.poll_minutes, v.max_wait_seconds, v.min_gap_seconds),
        (5, 3600, 0)
    );

    n.meta_schedule_cmd(ScheduleCmd::Move(0, 1)).unwrap();
    let metas = |n: &Native| {
        n.meta_schedule_view()
            .rules
            .iter()
            .map(|r| r.settings.meta.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(metas(&n), ["B.af", "A.af"]);
    n.meta_schedule_cmd(ScheduleCmd::Move(0, -1)).unwrap();
    assert_eq!(metas(&n), ["B.af", "A.af"], "nothing above the first");

    n.meta_schedule_cmd(ScheduleCmd::CountdownStart(0, Some(1.0)))
        .unwrap();
    let Due::At(at) = n.meta_schedule_view().rules[0].due else {
        panic!("the countdown runs");
    };
    // An edit keeps a running countdown running.
    n.meta_schedule_cmd(ScheduleCmd::Update(
        0,
        rule(Trigger::Countdown, "", 9.0, "C.af"),
    ))
    .unwrap();
    let v = n.meta_schedule_view();
    assert_eq!(v.rules[0].due, Due::At(at));
    assert_eq!(v.rules[0].settings.meta, "C.af");
    n.meta_schedule_cmd(ScheduleCmd::CountdownStop(0)).unwrap();
    assert_eq!(n.meta_schedule_view().rules[0].due, Due::Unknown);

    n.meta_schedule_cmd(ScheduleCmd::RuleEnabled(1, false))
        .unwrap();
    assert_eq!(n.meta_schedule_view().rules[1].state, "off");
    n.meta_schedule_cmd(ScheduleCmd::Reset(Some(1))).unwrap();
    n.meta_schedule_cmd(ScheduleCmd::Reset(None)).unwrap();
    n.meta_schedule_cmd(ScheduleCmd::PollNow).unwrap();
    n.meta_schedule_cmd(ScheduleCmd::Delete(0)).unwrap();
    assert_eq!(metas(&n), ["A.af"]);
    assert_eq!(
        n.meta_schedule_cmd(ScheduleCmd::Delete(3)),
        Err("There is no rule 4.".to_owned())
    );
}

#[test]
fn the_rules_are_kept_in_the_characters_table_and_read_back_at_the_next_login() {
    let dir = Scratch::new();
    let mut n = dir.login();
    n.meta_schedule_cmd(ScheduleCmd::Add(RuleSettings {
        only_on_meta: "Hunt.af".into(),
        repeat: false,
        ..rule(Trigger::QuestReady, "Blightlord", 0.0, "Lair.af")
    }))
    .unwrap();
    n.meta_schedule_cmd(ScheduleCmd::Add(rule(Trigger::Countdown, "", 45.0, "Farm")))
        .unwrap();
    n.meta_schedule_cmd(ScheduleCmd::CountdownStart(1, None))
        .unwrap();
    n.meta_schedule_cmd(ScheduleCmd::Enabled(true)).unwrap();
    n.meta_schedule_cmd(ScheduleCmd::PollMinutes(9)).unwrap();
    let before = n.meta_schedule_view();
    let path = n.files().expect("a settings folder").character_path();
    drop(n);

    let text = std::fs::read_to_string(&path).expect("the character's file");
    assert!(text.contains("[meta_schedule]"), "{text}");
    assert!(text.contains("trigger = \"countdown\""), "{text}");

    let back = dir.login().meta_schedule_view();
    assert!(back.enabled);
    assert_eq!(back.poll_minutes, 9);
    let settings = |v: &ScheduleView| {
        v.rules
            .iter()
            .map(|r| r.settings.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(settings(&back), settings(&before));
    assert_eq!(
        back.rules[1].due, before.rules[1].due,
        "a countdown outlasts a log out"
    );
}

#[test]
fn the_table_reads_rynthais_trigger_numbers_and_passes_over_what_it_cannot_read() {
    let t: toml::Table = toml::from_str(
        "enabled = true\nmax_wait_seconds = 15\n\
         [[rules]]\ntrigger = 2\nminutes = 20\nmeta = \"Farm.af\"\n\
         [[rules]]\ntrigger = \"something\"\nquest = \"hive\"\n",
    )
    .unwrap();
    let c = config_of(&t);
    assert!(c.enabled);
    assert_eq!(
        (c.poll_minutes, c.max_wait_seconds, c.min_gap_seconds),
        (5, 15, 30)
    );
    assert_eq!(c.rules[0].s.trigger, Trigger::EveryMinutes);
    assert_eq!(c.rules[0].s.minutes, 20.0);
    assert!(c.rules[0].s.repeat && c.rules[0].s.enabled);
    assert_eq!(c.rules[1].s.trigger, Trigger::QuestReady);
    assert_eq!(c.rules[1].s.minutes, 30.0);
    assert_eq!(config_of(&table_of(&c)), c);
}

#[test]
fn a_meta_is_found_by_its_file_or_by_its_name_with_af_first() {
    let dir = Scratch::new();
    std::fs::write(dir.0.join("Farm.af"), HUNT).unwrap();
    std::fs::write(dir.0.join("Farm.met"), HUNT).unwrap();
    std::fs::write(dir.0.join("Old.met"), HUNT).unwrap();
    let d = Some(dir.0.as_path());
    assert_eq!(find_meta_file(d, "Farm"), Ok("Farm.af".into()));
    assert_eq!(find_meta_file(d, "Farm.met"), Ok("Farm.met".into()));
    assert_eq!(find_meta_file(d, "Old"), Ok("Old.met".into()));
    assert_eq!(find_meta_file(d, "Old.af"), Ok("Old.met".into()));
    assert_eq!(
        find_meta_file(d, "C:/elsewhere/Farm.af"),
        Ok("Farm.af".into())
    );
    assert_eq!(find_meta_file(d, " "), Err("no meta named".into()));
    assert_eq!(
        find_meta_file(d, "Gone"),
        Err("not found in the Meta folder".into())
    );
}

#[test]
fn a_due_rule_chooses_its_meta_from_the_folder_and_turns_it_on() {
    let dir = Scratch::new();
    let mut n = dir.login();
    let metas = n.files().unwrap().metas_dir();
    std::fs::create_dir_all(&metas).unwrap();
    std::fs::write(metas.join("Hunt.af"), HUNT).unwrap();
    n.meta_schedule_cmd(ScheduleCmd::Add(rule(
        Trigger::EveryMinutes,
        "",
        0.0,
        "Hunt",
    )))
    .unwrap();
    n.meta_schedule_cmd(ScheduleCmd::AllowStopped(true))
        .unwrap();
    n.meta_schedule_cmd(ScheduleCmd::Enabled(true)).unwrap();
    let ran = n.meta_schedule_run(T, &[], true, false);
    assert_eq!(ran, Ran::default());
    assert_eq!(n.metas.chosen.as_deref(), Some("Hunt.af"));
    assert!(n.metas.want_on, "it turns on once the runner has it");
    assert_eq!(
        n.world.told.last().map(String::as_str),
        Some("The Meta Manager is loading Hunt (every 0 min).")
    );

    // In portal space it waits, then switches anyway once the wait is up.
    n.meta_schedule_cmd(ScheduleCmd::MinGap(0)).unwrap();
    n.meta_schedule_cmd(ScheduleCmd::MaxWait(5)).unwrap();
    n.world.told.clear();
    n.meta_schedule_run(T + SEC, &[], true, true);
    assert_eq!(n.meta_schedule.sched.wait_reason(), "a portal");
    n.meta_schedule_run(T + 6 * SEC, &[], true, true);
    assert_eq!(
        n.world.told.last().map(String::as_str),
        Some("The Meta Manager waited 5 s for a portal and is loading Hunt (every 0 min).")
    );
}

#[test]
fn a_meta_that_is_not_there_pauses_its_rule_and_says_so() {
    let dir = Scratch::new();
    let mut n = dir.login();
    n.meta_schedule_cmd(ScheduleCmd::Add(rule(
        Trigger::EveryMinutes,
        "",
        0.0,
        "Gone.af",
    )))
    .unwrap();
    n.meta_schedule_cmd(ScheduleCmd::AllowStopped(true))
        .unwrap();
    n.meta_schedule_cmd(ScheduleCmd::Enabled(true)).unwrap();
    n.meta_schedule_run(T, &[], true, false);
    assert_eq!(n.metas.chosen, None);
    assert_eq!(
        n.world.told.last().map(String::as_str),
        Some("The Meta Manager can't load Gone.af for rule 1 (not found in the Meta folder). The rule is paused until you edit or reset it.")
    );
    assert_eq!(
        n.meta_schedule_view().rules[0].state,
        "error: not found in the Meta folder"
    );
}

#[test]
fn the_host_sends_its_poll_and_hides_the_answer_but_not_its_own_echo_or_the_players() {
    let dir = Scratch::new();
    let mut n = dir.login();
    n.meta_schedule_cmd(ScheduleCmd::Add(rule(
        Trigger::QuestReady,
        "hive",
        0.0,
        "Hive.af",
    )))
    .unwrap();
    n.meta_schedule_cmd(ScheduleCmd::Enabled(true)).unwrap();
    let ran = n.meta_schedule_run(T, &[], true, false);
    assert_eq!(ran.send, ["/myquests"]);
    assert!(
        n.quest_tracker().is_refreshing(),
        "the quest flags read it too"
    );
    // The poll comes back as a line sent.
    n.meta_schedule_note_sent("/myquests");
    let line = quest_line("hive", 1, 10, -1, 3600);
    let ran = n.meta_schedule_run(T + 100, &[line.as_str(), "You say, \"hi\""], true, false);
    assert_eq!(ran.hide, [0]);
    // The player asks with a word after it.
    n.meta_schedule_note_sent("  /MyQuests now");
    let ran = n.meta_schedule_run(T + 200, &[line.as_str()], true, false);
    assert!(ran.hide.is_empty());
    n.meta_schedule_note_sent("/myquestsx");
    n.meta_schedule_run(T + 2000, &[], true, false);
    assert!(n.quest_tracker().has_flag("hive"));
    assert!(n.meta_schedule_view().have_quest_list);
}

#[test]
fn a_quest_refresh_sends_myquests_and_its_answer_shows() {
    let dir = Scratch::new();
    let mut n = dir.login();
    n.quest_refresh(true);
    let ran = n.meta_schedule_run(T, &[], true, false);
    assert_eq!(ran.send, ["/myquests"]);
    let line = quest_line("hive", 1, 10, -1, 3600);
    let ran = n.meta_schedule_run(T + 100, &[line.as_str()], true, false);
    assert!(
        ran.hide.is_empty(),
        "the quiet refresh hides nothing, as in RynthAi"
    );
    n.meta_schedule_run(T + 2000, &[], true, false);
    assert_eq!(n.quest_tracker().last_status, "1 flags");
    let v = n.meta_schedule_view();
    assert!(v.have_quest_list && v.quest_count == 1);
}

#[test]
fn ra_metamgr_switches_polls_and_runs_the_countdowns() {
    let dir = Scratch::new();
    let mut n = dir.login();
    let w = |s: &str| s.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
    n.meta_schedule_cmd(ScheduleCmd::Add(rule(
        Trigger::Countdown,
        "",
        30.0,
        "Farm.af",
    )))
    .unwrap();
    assert_eq!(
        n.meta_manager_word(&w("on")),
        Ok("The Meta Manager is on with 1 rule.".into())
    );
    assert_eq!(
        n.meta_manager_word(&w("poll 0")),
        Ok("The Meta Manager polls /myquests every 1 min.".into())
    );
    assert_eq!(
        n.meta_manager_word(&w("poll soon")),
        Err("/ra metamgr poll takes a number of minutes.".into())
    );
    assert_eq!(
        n.meta_manager_word(&w("poll")),
        Ok("The Meta Manager has no quest rules, so there is nothing to poll for.".into())
    );
    assert_eq!(
        n.meta_manager_word(&w("start 1 45")),
        Ok("Rule 1's countdown started for 45 min.".into())
    );
    assert_eq!(
        n.meta_manager_word(&w("stop 1")),
        Ok("Rule 1's countdown stopped.".into())
    );
    assert_eq!(
        n.meta_manager_word(&w("stop 1")),
        Ok("Rule 1 has no countdown running.".into())
    );
    assert_eq!(
        n.meta_manager_word(&w("start 2")),
        Err("The Meta Manager has no rule 2. It has 1 rule.".into())
    );
    assert!(n.meta_manager_word(&w("start")).is_err());
    assert_eq!(
        n.meta_manager_word(&w("reset all")),
        Ok("The Meta Manager re-armed every rule.".into())
    );
    assert_eq!(
        n.meta_manager_word(&w("reset 1")),
        Ok("Rule 1 is re-armed.".into())
    );
    assert_eq!(n.meta_manager_word(&[]), Ok(String::new()));
    assert!(n
        .world
        .told
        .iter()
        .any(|l| l == "The Meta Manager is on with 1 rule."));
    assert!(n.meta_manager_word(&w("dance")).is_err());
    assert_eq!(
        n.meta_manager_word(&w("off")),
        Ok("The Meta Manager is off.".into())
    );
    assert!(word_only_reads(&[]) && word_only_reads(&w("Status")));
    assert!(!word_only_reads(&w("on")));
}

#[test]
fn ra_metamgr_reads_as_a_bot_word_that_anyone_may_ask_for_its_status() {
    use crate::automation::metawords::{asker, Asker};
    use crate::botwords::{read, Word};
    let w = |s: &str| s.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(
        read("ra", &w("metamgr start 2 45")),
        Ok(Word::MetaMgr(w("start 2 45")))
    );
    assert_eq!(asker(&read("ra", &w("metamgr")).unwrap()), Asker::Anyone);
    assert_eq!(
        asker(&read("ra", &w("metamgr status")).unwrap()),
        Asker::Anyone
    );
    assert_eq!(asker(&read("ra", &w("metamgr on")).unwrap()), Asker::Runner);
}

// ── Held while RynthSuite is off, paused or stopped ───────────────────────────────────────

/// Each state the manager is held in, with its words: Enable RynthSuite off, a pause, Stop All
/// and the panic key.
fn each_hold(mut check: impl FnMut(&mut Native, &str)) {
    use pyreal_plugin_api::BotFeature;
    type Hold = fn(&mut Native);
    let holds: [(&str, Hold); 4] = [
        ("RynthSuite off", |n| n.set_allowed(false)),
        ("macro paused", |n| n.engine.pause(&mut n.world)),
        ("macro stopped", |n| {
            n.engine
                .set_feature(&mut n.world, BotFeature::Vitals, true)
                .unwrap();
            n.engine.stop_all(&mut n.world);
        }),
        ("macro stopped", |n| n.engine.panic(&mut n.world)),
    ];
    for (words, hold) in holds {
        let dir = Scratch::new();
        let mut n = dir.login();
        let metas = n.files().unwrap().metas_dir();
        std::fs::create_dir_all(&metas).unwrap();
        std::fs::write(metas.join("Hunt.af"), HUNT).unwrap();
        hold(&mut n);
        assert_eq!(n.meta_schedule_hold(), Some(words));
        check(&mut n, words);
    }
}

#[test]
fn a_held_manager_sends_no_poll_and_fires_no_rule_whatever_the_player_allows() {
    let held = Inputs {
        held: Some("macro paused"),
        ..going("")
    };
    let mut s = on_with(&[rule(Trigger::QuestReady, "hive", 0.0, "Hive.af")]);
    assert_eq!(s.tick(T, &held), Action::None);
    assert_eq!(s.tick(T + SEC, &going("")), Action::SendPoll);
    let mut s = on_with(&[rule(Trigger::EveryMinutes, "", 1.0, "Farm.af")]);
    s.set_allow_while_stopped(true);
    s.tick(T, &held);
    assert_eq!(s.tick(T + MIN, &held), Action::None);
    assert_eq!(s.rule_state(0, T + MIN), "waiting: macro paused");
    assert_eq!(
        loads(&s.tick(T + MIN + 1, &going(""))),
        Some((0, "Farm.af"))
    );
}

#[test]
fn the_manager_sends_and_hides_nothing_while_rynthsuite_is_off_paused_or_stopped() {
    each_hold(|n, words| {
        n.meta_schedule_cmd(ScheduleCmd::Add(rule(
            Trigger::QuestReady,
            "hive",
            0.0,
            "Hive.af",
        )))
        .unwrap();
        n.meta_schedule_cmd(ScheduleCmd::Enabled(true)).unwrap();
        n.quest_refresh(true);
        let ran = n.meta_schedule_run(T, &[], true, false);
        assert_eq!(ran, Ran::default(), "{words}");
        n.meta_schedule_cmd(ScheduleCmd::PollNow).unwrap();
        let line = quest_line("hive", 1, 10, -1, 3600);
        let ran = n.meta_schedule_run(T + 10 * MIN, &[line.as_str()], true, false);
        assert_eq!(ran, Ran::default(), "{words}");
        assert!(!n.quest_tracker().is_refreshing(), "{words}");
    });
}

#[test]
fn the_answer_to_a_poll_sent_before_the_run_was_paused_shows() {
    let dir = Scratch::new();
    let mut n = dir.login();
    n.meta_schedule_cmd(ScheduleCmd::Add(rule(
        Trigger::QuestReady,
        "hive",
        0.0,
        "Hive.af",
    )))
    .unwrap();
    n.meta_schedule_cmd(ScheduleCmd::Enabled(true)).unwrap();
    assert_eq!(n.meta_schedule_run(T, &[], true, false).send, ["/myquests"]);
    n.engine.pause(&mut n.world);
    let line = quest_line("hive", 1, 10, -1, 3600);
    let ran = n.meta_schedule_run(T + 100, &[line.as_str()], true, false);
    assert!(ran.hide.is_empty());
    // The quests are read all the same.
    n.meta_schedule_run(T + 2000, &[], true, false);
    assert!(n.meta_schedule_view().have_quest_list);
}

#[test]
fn a_due_rule_starts_no_meta_while_rynthsuite_is_off_paused_or_stopped() {
    use pyreal_plugin_api::BotFeature;
    each_hold(|n, words| {
        n.meta_schedule_cmd(ScheduleCmd::Add(rule(
            Trigger::EveryMinutes,
            "",
            0.0,
            "Hunt",
        )))
        .unwrap();
        // Also while the macro is stopped covers a run not started yet, and none of these.
        n.meta_schedule_cmd(ScheduleCmd::AllowStopped(true))
            .unwrap();
        n.meta_schedule_cmd(ScheduleCmd::Enabled(true)).unwrap();
        n.meta_schedule_run(T, &[], true, false);
        n.meta_schedule_run(T + 10 * MIN, &[], true, false);
        assert_eq!(n.metas.chosen, None, "{words}");
        assert!(!n.metas.want_on, "{words}");
        assert_eq!(n.meta_schedule.sched.wait_reason(), words);
        assert_eq!(
            n.meta_schedule_view().rules[0].state,
            format!("waiting: {words}")
        );
        // The player starts automation again, and the rule fires.
        n.set_allowed(true);
        n.engine.resume();
        n.engine
            .set_feature(&mut n.world, BotFeature::Vitals, true)
            .unwrap();
        assert_eq!(n.meta_schedule_hold(), None, "{words}");
        n.meta_schedule_run(T + 11 * MIN, &[], true, false);
        assert_eq!(n.metas.chosen.as_deref(), Some("Hunt.af"), "{words}");
    });
}

#[test]
fn the_manager_s_switch_does_not_count_as_the_player_s_input() {
    use pyreal_plugin_api::Value;
    let day = std::time::Duration::from_secs(86_400);
    let dir = Scratch::new();
    let mut n = dir.login();
    let metas = n.files().unwrap().metas_dir();
    std::fs::create_dir_all(&metas).unwrap();
    std::fs::write(metas.join("Hunt.af"), HUNT).unwrap();
    std::fs::write(metas.join("Farm.af"), HUNT).unwrap();
    n.meta_schedule_cmd(ScheduleCmd::Add(rule(
        Trigger::EveryMinutes,
        "",
        0.0,
        "Hunt",
    )))
    .unwrap();
    n.meta_schedule_cmd(ScheduleCmd::AllowStopped(true))
        .unwrap();
    n.meta_schedule_cmd(ScheduleCmd::MinGap(0)).unwrap();
    n.meta_schedule_cmd(ScheduleCmd::Enabled(true)).unwrap();
    n.meta_schedule_run(T, &[], true, false);
    assert!(n.metas.want_on && n.metas.want_by_timer);
    // The runner has the meta, and the manager's switch turns it on.
    n.metas_publish(Value::map().with("loaded", "Hunt.af"));
    assert_eq!(n.engine.meta().map(|m| m.name.as_str()), Some("Hunt"));
    assert!(!n.metas.want_by_timer);
    // Its next switch turns that meta off and chooses again.
    n.meta_schedule_run(T + MIN, &[], true, false);
    assert!(n.engine.meta().is_none());
    assert!(
        !n.engine.input_within(day),
        "a timed rule is not the player at the keyboard"
    );
    // The player's own switch is input.
    n.meta_ask(MetaAsk::Switch(false)).unwrap();
    assert!(n.engine.input_within(day));
}

#[test]
fn a_switch_the_manager_asked_for_is_dropped_when_the_run_stops_before_the_runner_has_the_meta() {
    use pyreal_plugin_api::Value;
    let dir = Scratch::new();
    let mut n = dir.login();
    let metas = n.files().unwrap().metas_dir();
    std::fs::create_dir_all(&metas).unwrap();
    std::fs::write(metas.join("Hunt.af"), HUNT).unwrap();
    n.meta_schedule_cmd(ScheduleCmd::Add(rule(
        Trigger::EveryMinutes,
        "",
        0.0,
        "Hunt",
    )))
    .unwrap();
    n.meta_schedule_cmd(ScheduleCmd::AllowStopped(true))
        .unwrap();
    n.meta_schedule_cmd(ScheduleCmd::Enabled(true)).unwrap();
    n.meta_schedule_run(T, &[], true, false);
    assert!(n.metas.want_on);
    n.engine.panic(&mut n.world);
    n.metas_publish(Value::map().with("loaded", "Hunt.af"));
    assert!(n.engine.meta().is_none());
    assert!(!n.metas.want_on);
    // The player's own switch still turns on what was chosen.
    n.meta_ask(MetaAsk::Switch(true)).unwrap();
    assert!(n.engine.meta().is_some());
}

#[test]
fn what_did_not_read_in_a_meta_is_said_once_when_the_runner_has_it() {
    use pyreal_plugin_api::Value;
    let dir = Scratch::new();
    let mut n = dir.login();
    let metas = n.files().unwrap().metas_dir();
    std::fs::create_dir_all(&metas).unwrap();
    std::fs::write(
        metas.join("Odd.af"),
        "STATE: {Default}\n\tIF:\tAlways\n\t\tDO:\tNone\n\tIF:\tBogus 1\n\t\tDO:\tMystery {x}\n",
    )
    .unwrap();
    n.meta_ask(MetaAsk::Choose("Odd.af".into())).unwrap();
    assert!(n.world.told.is_empty(), "{:?}", n.world.told);
    n.metas_publish(Value::map().with("loaded", "Odd.af"));
    assert_eq!(
        n.world.told,
        ["Odd.af did not read cleanly. Rule 2 of state Default has the unknown condition word 'Bogus', which never matches. Rule 2 of state Default has the unknown action word 'Mystery', which does nothing."]
    );
    // Not again at the runner's next word, and not for a meta that read cleanly.
    n.metas_publish(Value::map().with("loaded", "Odd.af"));
    assert_eq!(n.world.told.len(), 1);
    std::fs::write(metas.join("Hunt.af"), HUNT).unwrap();
    n.meta_ask(MetaAsk::Choose("Hunt.af".into())).unwrap();
    n.metas_publish(Value::map().with("loaded", "Hunt.af"));
    assert_eq!(n.world.told.len(), 1);
    // The Meta window's Load says it in its own line, once.
    n.meta_cmd(crate::automation::meta_cmds::MetaCmd::LoadFile(
        "Odd.af".into(),
    ))
    .unwrap();
    n.metas_publish(Value::map().with("loaded", "Odd.af"));
    assert_eq!(n.world.told.len(), 2);
    assert_eq!(
        n.world.told[1],
        "Loaded 2 rules from Odd.af. It had 2 warnings. Rule 2 of state Default has the unknown condition word 'Bogus', which never matches."
    );
}

/// The clock set back an hour: the poll under way still ends, the next goes out on time, and the
/// rules count on from where they were.
#[test]
fn a_clock_set_back_does_not_hold_up_the_polls_or_the_rules() {
    let mut s = on_with(&[
        rule(Trigger::QuestReady, "hive", 0.0, "hive.af"),
        rule(Trigger::EveryMinutes, "", 10.0, "farm.af"),
    ]);
    assert_eq!(s.tick(T, &going("a.af")), Action::SendPoll);
    s.on_chat_line(&quest_line("hive", 1, 60, -1, 86_400), T + SEC);
    let _ = s.tick(T + SEC, &going("a.af"));
    let back = T - 60 * MIN;
    let _ = s.tick(back, &going("a.af"));
    let _ = s.tick(back + 2 * SEC, &going("a.af"));
    assert!(!s.poll_in_flight(), "the answer is whole");
    assert_eq!(
        s.tick(back + 5 * MIN, &going("a.af")),
        Action::SendPoll,
        "the next poll"
    );
    let _ = s.tick(back + 6 * MIN, &going("a.af"));
    let a = s.tick(back + 10 * MIN, &going("a.af"));
    let a = if a == Action::SendPoll {
        s.tick(back + 10 * MIN + SEC, &going("a.af"))
    } else {
        a
    };
    assert_eq!(loads(&a), Some((1, "farm.af")));

    let mut q = QuestTracker::default();
    assert!(q.refresh(false, true, T));
    q.tick(T - 60 * MIN);
    q.tick(T - 60 * MIN + 15 * SEC);
    assert!(!q.is_refreshing());
}
