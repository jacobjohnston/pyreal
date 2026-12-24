//! One action in flight, its timeout, the rate limits and work spread over ticks.

use std::time::Duration;

use pyreal_plugin_api::BotFeature;

use super::{action, Rig, TestActivity};
use crate::{
    Action, ActionKind, ActivityState, After, Answer, Hold, LineKind, Priority, RateLimits,
    Settings, Step,
};

fn buff(r: &mut Rig) -> super::Shared {
    r.add(
        TestActivity::new("buff", Priority::Buffs, Some(BotFeature::SelfBuff)),
        Some("Strength Self runs out soon"),
        Some(action(ActionKind::Cast, "casting Strength Self")),
    )
}

#[test]
fn one_action_is_in_flight_until_the_server_answers() {
    let mut r = Rig::new();
    let b = buff(&mut r);
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    assert_eq!(r.world.sent.len(), 1);
    assert!(r.auto.in_flight());
    assert_eq!(r.state("buff"), ActivityState::WaitingForServer);
    // Well past its rate limit, still nothing more while it waits within RynthAi's 7 s for a cast.
    r.run(6.5, 0.5);
    assert_eq!(r.world.sent.len(), 1);
    assert_eq!(b.borrow().nexts, 1);
    r.world.answer_last(Ok(()));
    r.after(0.1);
    assert_eq!(b.borrow().answers, [Answer::Done]);
    assert_eq!(r.world.sent.len(), 2, "the next goes once the answer came");
}

#[test]
fn an_answer_to_another_action_is_not_this_ones() {
    let mut r = Rig::new();
    let b = buff(&mut r);
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    r.world.answer(crate::ActionId(999), Ok(()));
    r.after(0.1);
    assert!(r.auto.in_flight());
    assert!(b.borrow().answers.is_empty());
}

#[test]
fn an_action_with_no_answer_times_out_and_the_activity_hears_it() {
    let mut r = Rig::new();
    let b = buff(&mut r);
    b.borrow_mut().repeat = Some(
        action(ActionKind::Cast, "casting Strength Self").with_timeout(Duration::from_secs(4)),
    );
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    r.after(3.9);
    assert!(r.auto.in_flight());
    assert!(b.borrow().answers.is_empty());
    r.after(0.1);
    assert_eq!(b.borrow().answers, [Answer::TimedOut]);
    assert!(r.lines(LineKind::Decision).contains(
        &"buff: casting Strength Self had no answer from the game within 4 seconds.".to_owned()
    ));
}

#[test]
fn an_action_the_host_gave_up_on_says_how_long_it_waited() {
    let mut r = Rig::new();
    let b = buff(&mut r);
    let use_it = action(ActionKind::Use, "opening the Chest");
    b.borrow_mut().repeat = Some(use_it.with_timeout(Duration::from_secs(20)));
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    r.world.answer_last(Err("timeout"));
    r.after(10.0);
    let line = "buff: opening the Chest had no answer from the game within 10 seconds.";
    assert!(r.lines(LineKind::Decision).contains(&line.to_owned()));
}

#[test]
fn a_route_leg_the_navigation_still_walks_has_no_timeout() {
    // RynthAi's route walk has no timeout: it gets itself unstuck for as long as it takes.
    let mut r = Rig::new();
    let b = buff(&mut r);
    b.borrow_mut().repeat =
        Some(action(ActionKind::Move, "walking to point 2").with_timeout(Duration::from_secs(4)));
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    let id = r.world.sent.last().expect("the walk was sent").0;
    r.world.obs.working = Some(id);
    r.run(60.0, 0.5);
    assert!(r.auto.in_flight());
    assert!(b.borrow().answers.is_empty());
    r.world.obs.working = None;
    r.after(0.1);
    assert_eq!(b.borrow().answers, [Answer::TimedOut]);
}

#[test]
fn a_failure_s_code_and_the_host_s_short_reasons_are_said_in_words() {
    for (why, said) in [
        ("failed (0x0402)", "Your spell fizzled."),
        ("failed (0x0123)", "The game refused it."),
        ("busy", "The character was busy."),
        ("stuck", "The character got stuck."),
        ("refused by the client", "The game client did not send it."),
    ] {
        let mut r = Rig::new();
        buff(&mut r);
        r.on(BotFeature::SelfBuff).unwrap();
        r.tick();
        r.world.answer_last(Err(why));
        r.after(0.1);
        let line = format!("buff: casting Strength Self did not work. {said}");
        assert!(r.lines(LineKind::Decision).contains(&line), "{why}");
    }
}

#[test]
fn a_failed_answer_is_logged_and_the_activity_decides() {
    let mut r = Rig::new();
    let b = buff(&mut r);
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    b.borrow_mut().after = Some(After::Failed("no scarabs left".into()));
    b.borrow_mut().want = None;
    r.world.answer_last(Err("you lack the components"));
    r.after(0.1);
    assert_eq!(
        b.borrow().answers,
        [Answer::Failed("you lack the components".into())]
    );
    assert_eq!(
        r.state("buff"),
        ActivityState::Failed("no scarabs left".into())
    );
    let d = r.lines(LineKind::Decision);
    assert!(d.contains(
        &"buff: casting Strength Self did not work. You lack the components.".to_owned()
    ));
    assert!(d.contains(&"buff: No scarabs left.".to_owned()));
    assert_eq!(
        r.auto.status().activity("buff").unwrap().state.reason(),
        Some("no scarabs left")
    );
}

#[test]
fn a_send_the_client_refuses_reaches_the_activity() {
    let mut r = Rig::new();
    let b = buff(&mut r);
    r.world.refuse_send = Some("player_moving".into());
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    assert!(!r.auto.in_flight());
    assert_eq!(
        b.borrow().answers,
        [Answer::Refused("player_moving".into())]
    );
    assert_eq!(
        r.lines(LineKind::Refusal),
        ["buff: casting Strength Self was not sent: player_moving"]
    );
}

/// Each kind, sent back to back with instant answers for two windows: never more than its limit
/// in any window, and the next one as soon as the window is over.
#[test]
fn each_kind_of_action_keeps_to_its_rate_limit() {
    let limits = [
        (ActionKind::Move, 4, 1.0),
        (ActionKind::Cast, 1, 0.4),
        (ActionKind::Attack, 2, 1.0),
        (ActionKind::Use, 2, 1.0),
        (ActionKind::PickUp, 4, 1.0),
        (ActionKind::Give, 1, 1.0),
        (ActionKind::Trade, 1, 2.0),
        (ActionKind::Vendor, 2, 1.0),
        (ActionKind::Chat, 3, 3.0),
        (ActionKind::Mode, 1, 0.8),
        (ActionKind::Recall, 1, 10.0),
    ];
    assert_eq!(limits.len(), ActionKind::ALL.len());
    for (kind, most, window) in limits {
        let mut r = Rig::new();
        let a = if kind == ActionKind::Chat {
            Action::say("Buffs here", "saying buffs are here")
        } else {
            action(kind, kind.name())
        };
        r.add(
            TestActivity::new("a", Priority::Errands, Some(BotFeature::Macros)),
            Some("go"),
            Some(a),
        );
        r.on(BotFeature::Macros).unwrap();
        let mut times = Vec::new();
        let mut held = false;
        for tick in 0.. {
            let t = f64::from(tick) * 0.05;
            if t > window * 2.0 + 0.04 {
                break;
            }
            if tick > 0 {
                r.after(0.05);
            } else {
                r.tick();
            }
            if r.world.sent.len() > times.len() {
                times.push(t);
                r.world.answer_last(Ok(()));
            }
            held |= r.auto.hold() == Some(Hold::RateLimited(kind));
        }
        assert!(held, "{kind:?} was held by its limit");
        for (i, t) in times.iter().enumerate() {
            let in_window = times[i..]
                .iter()
                .filter(|u| **u - t < window - 1e-9)
                .count();
            assert!(
                in_window <= most,
                "{kind:?}: {in_window} in a window from {t}: {times:?}"
            );
        }
        assert!(times.len() > most, "{kind:?}: {times:?}");
        assert!(times[most] <= window + 0.051, "{kind:?}: {times:?}");
    }
}

#[test]
fn chat_limits_are_never_looser_than_the_plugin_chat_limit() {
    let mut rates = RateLimits::default().with(ActionKind::Chat, 10, Duration::from_millis(100));
    let mut sent = 0;
    for i in 0..30 {
        let now = Duration::from_millis(i * 100);
        if rates.ready(ActionKind::Chat, now) {
            rates.note(ActionKind::Chat, now);
            sent += 1;
        }
    }
    // Three seconds: three lines.
    assert_eq!(sent, 3);
}

#[test]
fn a_chat_line_too_long_or_on_two_lines_is_refused() {
    for line in ["x".repeat(401), "two\nlines".to_owned(), String::new()] {
        let mut r = Rig::new();
        let a = r.add(
            TestActivity::new("chat", Priority::Errands, Some(BotFeature::Macros)),
            Some("say it"),
            Some(Action::say(line.clone(), "saying it")),
        );
        r.on(BotFeature::Macros).unwrap();
        r.tick();
        assert!(r.world.sent.is_empty(), "{line:?}");
        assert_eq!(
            a.borrow().answers,
            [Answer::Refused(
                "a chat line is one line of at most 400 characters".into()
            )]
        );
    }
}

#[test]
fn work_spread_over_ticks_keeps_to_its_budget() {
    let settings = Settings {
        tick_units: 8,
        ..Settings::default()
    };
    let mut r = Rig::with(settings, crate::Log::in_memory());
    let a = r.add(
        TestActivity::new("judge", Priority::Loot, Some(BotFeature::Loot)),
        Some("a corpse with 30 items"),
        None,
    );
    a.borrow_mut().job = Some(30);
    r.on(BotFeature::Loot).unwrap();
    for _ in 0..3 {
        r.after(0.05);
        assert_eq!(r.state("judge"), ActivityState::Running);
    }
    r.after(0.05);
    assert_eq!(a.borrow().spent_per_tick, [8, 8, 8, 6]);
    assert_eq!(r.state("judge"), ActivityState::Done);
}

#[test]
fn a_step_done_or_failed_without_an_action_ends_the_turn() {
    let mut r = Rig::new();
    let a = r.add(
        TestActivity::new("a", Priority::Errands, Some(BotFeature::Macros)),
        Some("go"),
        None,
    );
    a.borrow_mut()
        .steps
        .push_back(Step::Failed("nothing to use".into()));
    r.on(BotFeature::Macros).unwrap();
    r.tick();
    assert_eq!(r.state("a"), ActivityState::Failed("nothing to use".into()));
    assert_eq!(r.auto.current(), None);
}
