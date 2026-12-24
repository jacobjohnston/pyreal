//! The watchdog: the ladder when there is no progress, the hard stops and the clean ending.

use std::time::Duration;

use pyreal_plugin_api::{AutoDomain, BotFeature, BotRule, DomainRule};

use super::{action, Rig, TestActivity};
use crate::{
    ActionKind, Clock, Escalation, HardStop, Hold, InputKind, LineKind, Log, Phase, Place,
    Priority, Settings, Signal,
};

fn stalling(r: &mut Rig, f: BotFeature, signals: &[Signal]) -> super::Shared {
    let a = r.add(
        TestActivity::new("hunt", Priority::Combat, Some(f))
            .signals(signals)
            .stall(30),
        Some("a drudge is near"),
        None,
    );
    r.on(f).unwrap();
    a
}

fn moved_to(cell: u32) -> Option<Place> {
    Some(Place {
        cell,
        ..Place::default()
    })
}

#[test]
fn the_ladder_goes_retry_unstick_last_good_place_recall_then_stop() {
    let mut r = Rig::new();
    let a = stalling(&mut r, BotFeature::Combat, &[Signal::Moved]);
    r.tick();
    r.world.obs.position = moved_to(7);
    r.after(1.0);
    assert_eq!(r.auto.watchdog().last_good_place(), moved_to(7));
    r.run(29.5, 0.5);
    assert_eq!(
        r.auto.watchdog().ladder(),
        None,
        "30 seconds have not passed"
    );
    let mut seen = Vec::new();
    for _ in 0..400 {
        r.after(0.5);
        let step = r.auto.watchdog().ladder();
        if step.is_some() && seen.last() != Some(&step) {
            seen.push(step);
        }
        if matches!(r.auto.phase(), Phase::Stopped(_)) {
            break;
        }
    }
    assert_eq!(
        seen,
        [
            Some(Escalation::Retry),
            Some(Escalation::Unstick),
            Some(Escalation::LastGoodPlace),
            Some(Escalation::Recall),
        ]
    );
    assert_eq!(a.borrow().resets, 2, "the retry, then the stop");
    let calls: Vec<&str> = r
        .world
        .calls
        .iter()
        .map(String::as_str)
        .filter(|c| *c != "halt")
        .collect();
    assert_eq!(calls, ["unstick", "go_to 7", "recall", "peace"]);
    let said = "Automation stopped because hunt made no progress after every way of getting it going again.";
    assert_eq!(r.auto.phase(), Phase::Stopped(said.into()));
    let d = r.lines(LineKind::Decision);
    for doing in [
        "trying again",
        "backing up, turning and jumping to get unstuck",
        "going back to the last place it made progress",
        "recalling",
    ] {
        assert!(
            d.contains(&format!(
                "hunt made no progress for 30 seconds, so automation is {doing}."
            )),
            "{doing}: {d:?}"
        );
    }
    // 30 seconds a step: retry at 31, unstick 61, last good place 91, recall 121, stop 151.
    assert!(r.clock.now() >= Duration::from_secs(151) && r.clock.now() < Duration::from_secs(152));
}

#[test]
fn a_world_that_cannot_recall_has_the_step_passed_over() {
    let mut r = Rig::new();
    r.world.can_recall = false;
    stalling(&mut r, BotFeature::Combat, &[Signal::Moved]);
    r.tick();
    r.world.obs.position = moved_to(7);
    r.after(1.0);
    for _ in 0..400 {
        r.after(0.5);
        if matches!(r.auto.phase(), Phase::Stopped(_)) {
            break;
        }
    }
    assert!(!r.world.calls.iter().any(|c| c == "recall"));
    let d = r.lines(LineKind::Decision);
    assert!(!d.iter().any(|l| l.contains("recalling")), "{d:?}");
    assert!(!r.lines(LineKind::Note).iter().any(|l| l.contains("recall")));
}

#[test]
fn progress_resets_the_ladder() {
    let mut r = Rig::new();
    stalling(&mut r, BotFeature::SelfBuff, &[Signal::BuffLanded]);
    r.run(32.0, 0.5);
    assert_eq!(r.auto.watchdog().ladder(), Some(Escalation::Retry));
    r.world.obs.signals.push(Signal::BuffLanded);
    r.after(1.0);
    assert_eq!(r.auto.watchdog().ladder(), None);
    r.run(31.0, 0.5);
    assert_eq!(
        r.auto.watchdog().ladder(),
        Some(Escalation::Retry),
        "from the start again"
    );
}

#[test]
fn signals_that_are_not_the_activitys_are_not_its_progress() {
    let mut r = Rig::new();
    stalling(&mut r, BotFeature::SelfBuff, &[Signal::BuffLanded]);
    for _ in 0..64 {
        r.world.obs.position = moved_to(r.world.obs.position.unwrap().cell + 1);
        r.world.obs.experience += 10;
        r.after(0.5);
    }
    assert_eq!(r.auto.watchdog().ladder(), Some(Escalation::Retry));
}

#[test]
fn steps_that_cannot_be_taken_are_passed_over() {
    let mut r = Rig::new();
    // No progress ever, so no last good place; movement is denied, so no recall.
    r.world
        .set_policy(&[], &[(AutoDomain::Nav, DomainRule::Deny)]);
    stalling(&mut r, BotFeature::SelfBuff, &[Signal::BuffLanded]);
    let mut seen = Vec::new();
    for _ in 0..400 {
        r.after(0.5);
        let step = r.auto.watchdog().ladder();
        if step.is_some() && seen.last() != Some(&step) {
            seen.push(step);
        }
        if matches!(r.auto.phase(), Phase::Stopped(_)) {
            break;
        }
    }
    assert_eq!(seen, [Some(Escalation::Retry), Some(Escalation::Unstick)]);
    assert!(matches!(r.auto.phase(), Phase::Stopped(_)));
    assert_eq!(r.world.count("recall"), 0);
    assert!(r.world.calls.iter().all(|c| !c.starts_with("go_to")));
}

#[test]
fn a_retry_forgets_the_action_in_flight() {
    let mut r = Rig::new();
    let a = stalling(&mut r, BotFeature::Combat, &[Signal::TargetHealth]);
    a.borrow_mut().repeat = Some(
        action(ActionKind::Move, "walking to the drudge").with_timeout(Duration::from_secs(600)),
    );
    r.tick();
    assert_eq!(r.world.sent.len(), 1);
    r.run(31.0, 0.5);
    assert_eq!(r.auto.watchdog().ladder(), Some(Escalation::Retry));
    r.after(0.5);
    assert_eq!(r.world.sent.len(), 2, "sent again after the retry");
}

/// Walks refused the moment they are sent run into the limit on moves again and again, which is no
/// progress.
#[test]
fn refused_actions_held_at_their_limit_are_no_progress() {
    let mut r = Rig::new();
    let a = stalling(&mut r, BotFeature::Combat, &[Signal::Moved]);
    a.borrow_mut().repeat = Some(action(ActionKind::Move, "walking to room 2"));
    let mut held = false;
    // Until past the ladder's four steps of 30 seconds.
    for _ in 0..200 * 15 {
        r.after(1.0 / 15.0);
        held |= r.auto.hold() == Some(Hold::RateLimited(ActionKind::Move));
        if let Some(id) = r.world.sent.last().map(|(id, _)| *id) {
            r.world.answer(id, Err("no_path"));
        }
    }
    assert!(held, "the limit on moves was met");
    assert!(
        matches!(r.auto.phase(), Phase::Stopped(_)),
        "{:?}, ladder {:?}",
        r.auto.phase(),
        r.auto.watchdog().ladder()
    );
}

#[test]
fn an_activity_with_no_progress_signals_is_never_escalated() {
    let mut r = Rig::new();
    stalling(&mut r, BotFeature::SelfBuff, &[]);
    r.run(600.0, 1.0);
    assert_eq!(r.auto.watchdog().ladder(), None);
    assert_eq!(r.auto.phase(), Phase::Running);
}

#[test]
fn no_escalation_while_paused_or_while_the_player_has_the_controls() {
    let mut r = Rig::new();
    let a = stalling(&mut r, BotFeature::Combat, &[Signal::TargetHealth]);
    r.auto.pause(&mut r.world);
    r.run(120.0, 1.0);
    assert_eq!(r.auto.watchdog().ladder(), None);
    r.auto.resume();
    a.borrow_mut().repeat = Some(action(ActionKind::Move, "walking"));
    for _ in 0..120 {
        r.auto.note_input(InputKind::Movement);
        r.after(1.0);
    }
    assert_eq!(r.auto.watchdog().ladder(), None);
}

#[test]
fn the_watchdog_checks_once_a_second() {
    let mut r = Rig::new();
    stalling(&mut r, BotFeature::SelfBuff, &[]);
    r.tick();
    r.after(0.1);
    r.world.obs.connected = false;
    for _ in 0..8 {
        r.after(0.1);
        assert_eq!(r.auto.phase(), Phase::Running, "{:?}", r.clock.now());
    }
    r.after(0.1);
    assert_eq!(
        r.auto.phase(),
        Phase::Stopped("Automation stopped because you were disconnected.".into())
    );
}

/// Each hard stop: the run ends with its reason, peace mode, a line for the player and the
/// crash record.
#[test]
fn each_hard_stop_ends_the_run_with_its_reason_and_peace_mode() {
    type Setup = fn(&mut Rig);
    let cases: [(&str, Setup, f64, &str); 8] = [
        (
            "deaths",
            |r| {
                for _ in 0..3 {
                    r.run(600.0, 5.0);
                    r.world.obs.deaths += 1;
                }
            },
            2.0,
            "Automation stopped because you died 3 times within an hour (Stop Macro After Deaths).",
        ),
        (
            "player's session limit",
            |r| r.run(7190.0, 10.0),
            12.0,
            "Automation stopped because it reached your limit of 2 hours (Stop Macro After Hours).",
        ),
        (
            "away",
            |r| r.run(1790.0, 10.0),
            72.0,
            "Automation stopped because you were away from the keyboard for 30 minutes.",
        ),
        (
            "pack full",
            |r| r.world.obs.pack_full = true,
            2.0,
            "Automation stopped because your pack is full and Auto-Sell is off or not allowed here.",
        ),
        (
            "components",
            |r| r.world.obs.components_out = true,
            2.0,
            "Automation stopped because you ran out of spell components.",
        ),
        (
            "lag",
            |r| r.world.obs.lagging_for = Duration::from_secs(60),
            2.0,
            "Automation stopped because the game lagged for a minute.",
        ),
        (
            "disconnect",
            |r| r.world.obs.connected = false,
            2.0,
            "Automation stopped because you were disconnected.",
        ),
        (
            "server's session limit",
            |r| {
                r.world.policy.bots.max_session_hours = 1;
                r.run(3590.0, 10.0);
            },
            12.0,
            "Automation stopped because this server allows it for at most 1 hour at a time.",
        ),
    ];
    for (name, setup, then, said) in cases {
        let settings = Settings {
            limits: crate::Limits {
                session: Some(Duration::from_secs(7200)),
                pack_full_stops: true,
                deaths: 3,
                components_stop: true,
                ..crate::Limits::default()
            },
            ..Settings::default()
        };
        let mut r = Rig::with(settings, Log::in_memory());
        if name == "away" {
            r.world
                .set_policy(&[(BotFeature::Loot, BotRule::Attended)], &[]);
            r.world.policy.bots.attended_minutes = 1;
        }
        r.add(
            TestActivity::new("loot", Priority::Loot, Some(BotFeature::Loot)),
            Some("a corpse"),
            None,
        );
        r.on(BotFeature::Loot).unwrap();
        // Auto-Heal came with it: off, so the run is Auto-Loot's alone.
        r.auto
            .set_feature(&mut r.world, BotFeature::Vitals, false)
            .unwrap();
        r.tick();
        setup(&mut r);
        assert_eq!(r.auto.phase(), Phase::Running, "{name}: not yet");
        r.run(then, 1.0);
        assert_eq!(r.auto.phase(), Phase::Stopped(said.into()), "{name}");
        assert_eq!(r.world.count("peace"), 1, "{name}");
        assert!(r.world.count("halt") >= 1, "{name}");
        assert_eq!(
            r.world.told.last().map(String::as_str),
            Some(said),
            "{name}"
        );
        assert_eq!(
            r.auto
                .log()
                .crash_record()
                .stop
                .as_ref()
                .map(|l| l.text.as_str()),
            Some(said),
            "{name}"
        );
        assert!(!r.auto.is_on(BotFeature::Loot));
    }
}

#[test]
fn hard_stop_sentences_name_their_limit() {
    assert_eq!(
        HardStop::Deaths {
            count: 5,
            within: Duration::from_secs(1800)
        }
        .sentence(),
        "Automation stopped because you died 5 times within 30 minutes (Stop Macro After Deaths)."
    );
    assert_eq!(
        HardStop::Lag(Duration::from_secs(45)).sentence(),
        "Automation stopped because the game lagged for 45 seconds."
    );
    for s in [
        HardStop::PackFull,
        HardStop::ComponentsOut,
        HardStop::Disconnected,
        HardStop::ServerSessionLimit(3),
        HardStop::Away(Duration::from_secs(3600)),
    ] {
        let t = s.sentence();
        assert!(t.ends_with('.') && !t.contains('\u{2014}'), "{t}");
    }
}

#[test]
fn deaths_before_the_run_or_spread_out_do_not_stop_it() {
    let mut r = Rig::new();
    r.world.obs.deaths = 5;
    stalling(&mut r, BotFeature::Loot, &[]);
    r.run(5.0, 1.0);
    assert_eq!(r.auto.phase(), Phase::Running);
    for _ in 0..4 {
        r.run(2000.0, 40.0);
        r.world.obs.deaths += 1;
    }
    r.run(5.0, 1.0);
    assert_eq!(r.auto.phase(), Phase::Running, "2 deaths an hour at most");
}

#[test]
fn stop_macro_on_death_stops_at_the_first_death() {
    let mut r = Rig::new();
    r.auto.set_limits(crate::Limits {
        on_death: true,
        ..crate::Limits::default()
    });
    stalling(&mut r, BotFeature::Loot, &[]);
    r.run(2.0, 1.0);
    r.world.obs.deaths += 1;
    r.run(2.0, 1.0);
    assert_eq!(
        r.auto.phase(),
        Phase::Stopped("Automation stopped because you died (Stop Macro On Death).".into())
    );
}

#[test]
fn deaths_counted_while_paused_still_stop_the_run() {
    let mut r = Rig::new();
    r.auto.set_limits(crate::Limits {
        deaths: 3,
        ..crate::Limits::default()
    });
    stalling(&mut r, BotFeature::Loot, &[]);
    r.tick();
    r.auto.pause(&mut r.world);
    r.world.obs.deaths = 3;
    r.run(2.0, 1.0);
    assert!(matches!(r.auto.phase(), Phase::Stopped(_)));
}

#[test]
fn a_full_pack_with_auto_sell_off_stops_looting_with_one_line_and_the_run_goes_on() {
    let said = "Your pack is full and Auto-Sell can't make room, so Auto-Loot stops looting until there is room. The rest of automation goes on.";
    let mut r = Rig::new();
    stalling(&mut r, BotFeature::Loot, &[]);
    r.world.obs.pack_full = true;
    r.run(30.0, 1.0);
    assert_eq!(r.auto.phase(), Phase::Running);
    let notes = r.lines(LineKind::Note);
    assert_eq!(notes.iter().filter(|l| *l == said).count(), 1, "{notes:?}");
    assert_eq!(r.world.told, [said]);
    // Room again, then full again: said again.
    r.world.obs.pack_full = false;
    r.run(2.0, 1.0);
    r.world.obs.pack_full = true;
    r.run(2.0, 1.0);
    assert_eq!(r.world.told.len(), 2);
    assert_eq!(r.auto.phase(), Phase::Running);
}

#[test]
fn running_out_of_components_stops_the_run_unless_that_stop_is_off() {
    for stops in [true, false] {
        let mut r = Rig::new();
        r.auto.set_limits(crate::Limits {
            components_stop: stops,
            ..crate::Limits::default()
        });
        stalling(&mut r, BotFeature::Loot, &[]);
        r.world.obs.components_out = true;
        r.run(3.0, 1.0);
        assert_eq!(r.auto.phase() == Phase::Running, !stops, "{stops}");
    }
}

#[test]
fn a_full_pack_with_auto_sell_on_does_not_stop_the_run() {
    let mut r = Rig::new();
    r.auto.set_limits(crate::Limits {
        pack_full_stops: true,
        ..crate::Limits::default()
    });
    stalling(&mut r, BotFeature::Loot, &[]);
    r.on(BotFeature::VendorTrip).unwrap();
    r.world.obs.pack_full = true;
    r.run(5.0, 1.0);
    assert_eq!(r.auto.phase(), Phase::Running);
    assert!(r.world.told.is_empty());
    // Auto-Sell refused by the server: with the stop set, the full pack stops it.
    r.world
        .set_policy(&[(BotFeature::VendorTrip, BotRule::Deny)], &[]);
    r.run(3.0, 1.0);
    assert_eq!(
        r.auto.phase(),
        Phase::Stopped(
            "Automation stopped because your pack is full and Auto-Sell is off or not allowed here.".into()
        )
    );
}

#[test]
fn a_hard_stop_logs_out_after_the_set_time_unless_the_player_comes_back() {
    for player_back in [false, true] {
        let settings = Settings {
            limits: crate::Limits {
                log_out_after: Some(Duration::from_secs(600)),
                components_stop: true,
                ..crate::Limits::default()
            },
            ..Settings::default()
        };
        let mut r = Rig::with(settings, Log::in_memory());
        stalling(&mut r, BotFeature::Loot, &[]);
        r.tick();
        r.world.obs.components_out = true;
        r.run(2.0, 1.0);
        assert!(matches!(r.auto.phase(), Phase::Stopped(_)));
        r.world.obs.components_out = false;
        r.run(500.0, 10.0);
        assert!(
            r.auto.status().log_out_at.is_some(),
            "the pending log-out is in the status, which keeps the computer awake"
        );
        if player_back {
            r.auto.note_input(InputKind::Other);
            assert_eq!(r.auto.status().log_out_at, None);
        }
        r.run(110.0, 10.0);
        assert_eq!(
            r.world.count("log_out"),
            usize::from(!player_back),
            "{player_back}"
        );
        assert_eq!(r.auto.status().log_out_at, None, "nothing left pending");
    }
}

#[test]
fn a_stop_the_player_asks_for_never_logs_out() {
    let settings = Settings {
        limits: crate::Limits {
            log_out_after: Some(Duration::from_secs(60)),
            ..crate::Limits::default()
        },
        ..Settings::default()
    };
    let mut r = Rig::with(settings, Log::in_memory());
    stalling(&mut r, BotFeature::Loot, &[]);
    r.tick();
    r.auto.stop_all(&mut r.world);
    r.run(120.0, 10.0);
    assert_eq!(r.world.count("log_out"), 0);
    assert_eq!(r.world.count("peace"), 0);
}

#[test]
fn the_paused_line_names_the_stop_in_a_plain_sentence() {
    let hour = Duration::from_secs(3600);
    assert_eq!(
        HardStop::Deaths {
            count: 3,
            within: hour
        }
        .paused_line(),
        "Automation is paused because it stopped after 3 deaths in an hour (Stop Macro After Deaths)."
    );
    assert_eq!(
        HardStop::Deaths {
            count: 1,
            within: hour
        }
        .paused_line(),
        "Automation is paused because it stopped after a death in an hour (Stop Macro After Deaths)."
    );
    assert_eq!(
        HardStop::Disconnected.paused_line(),
        "Automation is paused because it stopped when you were disconnected."
    );
    for s in [
        HardStop::Died,
        HardStop::SessionLimit(hour),
        HardStop::ServerSessionLimit(1),
        HardStop::ServerSessionLimit(4),
        HardStop::Away(hour),
        HardStop::PackFull,
        HardStop::ComponentsOut,
        HardStop::Lag(Duration::from_secs(60)),
        HardStop::NoProgress {
            activity: "Auto-Loot".into(),
        },
    ] {
        let t = s.paused_line();
        assert!(
            t.starts_with("Automation is paused because it stopped ") && t.ends_with('.'),
            "{t}"
        );
        assert!(!t.contains('\u{2014}'), "{t}");
    }
}

// RynthAi's Safety settings are all off by default: deaths and running out of components stop
// nothing until the player turns their stop on.
#[test]
fn the_safety_stops_are_off_until_turned_on() {
    let l = crate::Limits::default();
    assert!(!l.on_death);
    assert_eq!((l.deaths, l.session), (0, None));
    assert!(!l.components_stop);
    assert!(!l.pack_full_stops);
    let mut r = Rig::new();
    stalling(&mut r, BotFeature::Loot, &[]);
    r.tick();
    r.world.obs.deaths = 5;
    r.world.obs.components_out = true;
    r.run(5.0, 1.0);
    assert_eq!(r.auto.phase(), Phase::Running);
}

// RynthAiPlugin.Safety.cs, StopMacroOnNoComponents. Three refusals for missing components within
// a minute stop the run. Three spread over more than a minute do not.
#[test]
fn three_refusals_for_missing_components_within_a_minute_stop_the_run() {
    let refuse = |r: &mut Rig, gap: f64| {
        r.after(gap);
        r.world.answer_last(Err("failed (0x0400)"));
        r.tick();
    };
    for (gaps, stops) in [([1.0, 1.0, 1.0], true), ([1.0, 40.0, 40.0], false)] {
        let mut r = Rig::new();
        r.auto.set_limits(crate::Limits {
            components_stop: true,
            ..crate::Limits::default()
        });
        r.add(
            TestActivity::new("buff", Priority::Buffs, Some(BotFeature::SelfBuff)),
            Some("a buff is due"),
            Some(action(ActionKind::Cast, "casting Strength Self")),
        );
        r.on(BotFeature::SelfBuff).unwrap();
        r.tick();
        for g in gaps {
            refuse(&mut r, g);
        }
        r.run(3.0, 1.0);
        let said = "Automation stopped because you ran out of spell components.";
        if stops {
            assert_eq!(r.auto.phase(), Phase::Stopped(said.into()), "{gaps:?}");
        } else {
            assert_eq!(r.auto.phase(), Phase::Running, "{gaps:?}");
        }
    }
}

/// The refusals that stopped a run are cleared at the stop, as RynthAi clears them.
#[test]
fn a_run_started_after_the_components_stop_counts_its_refusals_anew() {
    let mut r = Rig::new();
    r.auto.set_limits(crate::Limits {
        components_stop: true,
        ..crate::Limits::default()
    });
    r.add(
        TestActivity::new("buff", Priority::Buffs, Some(BotFeature::SelfBuff)),
        Some("a buff is due"),
        Some(action(ActionKind::Cast, "casting Strength Self")),
    );
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    for _ in 0..3 {
        r.after(1.0);
        r.world.answer_last(Err("failed (0x0400)"));
        r.tick();
    }
    r.run(3.0, 1.0);
    assert!(matches!(r.auto.phase(), Phase::Stopped(_)));
    r.on(BotFeature::SelfBuff).unwrap();
    r.run(5.0, 1.0);
    assert_eq!(r.auto.phase(), Phase::Running);
}

/// A run automation ends itself is told once, with the meta's switches; the player's stop isn't.
#[test]
fn a_run_automation_ends_itself_is_told_once() {
    let mut r = Rig::new();
    stalling(&mut r, BotFeature::Loot, &[]);
    r.tick();
    r.auto.stop_all(&mut r.world);
    assert_eq!(r.auto.take_ended_itself(), None);
    r.on(BotFeature::Loot).unwrap();
    r.world.obs.connected = false;
    r.run(2.0, 1.0);
    let end = r.auto.take_ended_itself().expect("the disconnect");
    assert_eq!(end.paused_line, HardStop::Disconnected.paused_line());
    assert_eq!(r.auto.take_ended_itself(), None);
}

/// An engine with other settings takes the run over: its hours and deaths go on, and a run
/// started after that one ended counts from its own start.
#[test]
fn a_run_taken_over_keeps_its_hours_and_its_deaths() {
    let limits = crate::Limits {
        session: Some(Duration::from_secs(7200)),
        deaths: 3,
        ..crate::Limits::default()
    };
    let took_over = |deaths: u32| {
        let mut r = Rig::new();
        r.auto.set_limits(limits.clone());
        stalling(&mut r, BotFeature::Loot, &[]);
        r.run(3500.0, 10.0);
        r.world.obs.deaths = deaths;
        r.run(1.0, 1.0);
        let clock: std::sync::Arc<dyn crate::Clock> = r.clock.clone();
        let settings = Settings {
            limits: limits.clone(),
            ..Settings::default()
        };
        let auto = crate::Automation::new(clock, settings, Log::in_memory());
        let old = std::mem::replace(&mut r.auto, auto);
        r.auto.go_on_run(&old);
        r
    };
    let mut r = took_over(2);
    stalling(&mut r, BotFeature::Loot, &[]);
    r.run(30.0, 1.0);
    assert_eq!(r.auto.phase(), Phase::Running);
    r.world.obs.deaths = 3;
    r.run(2.0, 1.0);
    assert!(matches!(r.auto.phase(), Phase::Stopped(_)), "the deaths");

    let mut r = took_over(0);
    stalling(&mut r, BotFeature::Loot, &[]);
    r.run(3600.0, 10.0);
    assert_eq!(r.auto.phase(), Phase::Running);
    r.run(200.0, 10.0);
    assert!(matches!(r.auto.phase(), Phase::Stopped(_)), "the hours");

    let mut r = took_over(0);
    r.tick();
    stalling(&mut r, BotFeature::Loot, &[]);
    r.run(3900.0, 10.0);
    assert_eq!(r.auto.phase(), Phase::Running, "a run of its own");
}
