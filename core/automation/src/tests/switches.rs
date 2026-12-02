//! Pause, timed pause, resume, stop, panic and the player taking the controls.

use std::time::Duration;

use pyreal_plugin_api::BotFeature;

use super::{action, Rig, TestActivity};
use crate::{ActionKind, ActivityState, Held, Hold, InputKind, LineKind, Phase, Priority};

fn rig_with(kind: ActionKind) -> (Rig, super::Shared) {
    let mut r = Rig::new();
    let a = r.add(
        TestActivity::new("a", Priority::Combat, Some(BotFeature::Combat)),
        Some("a drudge is near"),
        Some(action(kind, &format!("doing a {}", kind.name()))),
    );
    r.on(BotFeature::Combat).unwrap();
    (r, a)
}

#[test]
fn routine_detail_is_kept_off_the_chat_tab_and_what_a_player_cares_about_stays() {
    for (kind, routine) in [
        (ActionKind::Cast, false),
        (ActionKind::Use, false),
        (ActionKind::Recall, false),
        (ActionKind::Attack, true),
        (ActionKind::Move, true),
        (ActionKind::Mode, true),
        (ActionKind::PickUp, true),
        (ActionKind::Vendor, true),
    ] {
        let (mut r, _) = rig_with(kind);
        r.tick();
        let log: Vec<_> = r.auto.log().lines().cloned().collect();
        let find = |p: &dyn Fn(&str) -> bool| {
            log.iter()
                .find(|l| p(&l.text))
                .unwrap_or_else(|| panic!("{kind:?}: {log:#?}"))
                .routine
        };
        assert!(!find(&|t| t.ends_with("was turned on.")), "{kind:?}");
        assert!(find(&|t| t.starts_with("Chose ")), "{kind:?}");
        assert_eq!(find(&|t| t.contains(": doing a ")), routine, "{kind:?}");
        // A failure is as routine as what failed.
        r.world.answer_last(Err("busy"));
        r.after(0.1);
        let failed = r
            .auto
            .log()
            .lines()
            .find(|l| l.text.ends_with("did not work. The character was busy."))
            .map(|l| l.routine);
        assert_eq!(failed, Some(routine), "{kind:?}");
    }
}

#[test]
fn pause_stops_new_actions_and_resume_goes_on() {
    let (mut r, _) = rig_with(ActionKind::Use);
    r.tick();
    r.world.answer_last(Ok(()));
    r.auto.pause(&mut r.world);
    assert_eq!(r.world.count("halt"), 1);
    r.run(5.0, 0.5);
    assert_eq!(r.world.sent.len(), 1);
    assert_eq!(r.auto.phase(), Phase::Paused { until: None });
    let st = r.auto.status();
    assert!(st.paused);
    assert_eq!(st.line, "Paused.");
    r.auto.resume();
    r.after(0.1);
    assert_eq!(r.world.sent.len(), 2);
    assert_eq!(r.auto.phase(), Phase::Running);
    assert!(r
        .lines(LineKind::Stop)
        .contains(&"Paused by you.".to_owned()));
    assert!(r
        .lines(LineKind::Note)
        .contains(&"Resumed by you.".to_owned()));
}

#[test]
fn a_timed_pause_resumes_by_itself() {
    let (mut r, _) = rig_with(ActionKind::Use);
    r.tick();
    r.world.answer_last(Ok(()));
    r.auto.pause_for(&mut r.world, Duration::from_secs(120));
    r.after(60.0);
    assert_eq!(
        r.auto.status().line,
        "Paused. It resumes by itself in a minute."
    );
    r.after(59.9);
    assert_eq!(r.world.sent.len(), 1);
    r.after(0.1);
    assert_eq!(r.auto.phase(), Phase::Running);
    assert_eq!(r.world.sent.len(), 2);
    assert!(r
        .lines(LineKind::Note)
        .contains(&"The timed pause ended, so automation resumed.".to_owned()));
    assert!(r
        .lines(LineKind::Stop)
        .contains(&"Paused by you for 2 minutes.".to_owned()));
}

#[test]
fn resume_ends_a_timed_pause_early() {
    let (mut r, _) = rig_with(ActionKind::Use);
    r.tick();
    r.world.answer_last(Ok(()));
    r.auto.pause_for(&mut r.world, Duration::from_secs(600));
    r.after(1.0);
    r.auto.resume();
    r.after(0.1);
    assert_eq!(r.world.sent.len(), 2);
}

#[test]
fn stop_all_turns_every_feature_off_without_peace_mode() {
    let (mut r, a) = rig_with(ActionKind::Attack);
    r.add(
        TestActivity::new("buff", Priority::Buffs, Some(BotFeature::SelfBuff)),
        None,
        None,
    );
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    assert!(r.auto.in_flight());
    r.auto.stop_all(&mut r.world);
    assert!(!r.auto.is_on(BotFeature::Combat) && !r.auto.is_on(BotFeature::SelfBuff));
    assert!(!r.auto.in_flight());
    assert_eq!(r.world.count("halt"), 1);
    assert_eq!(r.world.count("peace"), 0);
    assert_eq!(r.auto.phase(), Phase::Stopped("Stopped by you.".into()));
    assert_eq!(r.state("a"), ActivityState::Idle);
    assert!(a.borrow().resets >= 1);
    // An answer that comes after the stop goes nowhere.
    r.world.answer_last(Ok(()));
    r.run(2.0, 0.5);
    assert_eq!(r.world.sent.len(), 1);
    assert!(a.borrow().answers.is_empty());
    assert!(
        r.world.told.is_empty(),
        "the player asked for it, so no chat line"
    );
}

#[test]
fn panic_stops_everything_and_asks_for_peace_mode() {
    let (mut r, _) = rig_with(ActionKind::Attack);
    r.tick();
    r.auto.pause(&mut r.world);
    r.auto.panic(&mut r.world);
    assert_eq!(r.world.count("peace"), 1);
    assert_eq!(r.world.calls.last().map(String::as_str), Some("peace"));
    assert!(!r.auto.is_on(BotFeature::Combat));
    assert_eq!(
        r.auto.phase(),
        Phase::Stopped("Stopped by the panic key. Peace mode was asked for.".into())
    );
    assert!(!r.auto.status().paused, "a panic ends a pause too");
    r.run(2.0, 0.5);
    assert_eq!(r.world.sent.len(), 1);
}

#[test]
fn the_players_movement_takes_the_controls_and_hands_them_back() {
    for kind in [
        ActionKind::Move,
        ActionKind::Cast,
        ActionKind::Attack,
        ActionKind::Recall,
    ] {
        for input in [
            InputKind::Movement,
            InputKind::WorldClick,
            InputKind::Command,
        ] {
            let (mut r, _) = rig_with(kind);
            r.tick();
            r.world.answer_last(Ok(()));
            r.clock.advance(Duration::from_secs(20));
            r.auto.note_input(input);
            let before = r.world.sent.len();
            r.after(0.1);
            assert_eq!(
                r.auto.hold(),
                Some(Hold::PlayerHasControls),
                "{kind:?} {input:?}"
            );
            assert_eq!(
                r.auto.status().line,
                "You have the controls. Automated movement and casting wait a few seconds."
            );
            assert_eq!(r.auto.status().held, Some(Held::Controls));
            r.after(9.8);
            assert_eq!(r.world.sent.len(), before, "{kind:?} {input:?} waits");
            assert_eq!(r.auto.status().held, Some(Held::Controls), "the whole wait");
            r.after(0.2);
            assert_eq!(
                r.world.sent.len(),
                before + 1,
                "{kind:?} {input:?} goes on after 10 seconds"
            );
            assert_eq!(r.auto.status().held, None);
            // The bar says it; the log stays quiet.
            assert!(!r
                .lines(LineKind::Note)
                .iter()
                .any(|l| l.contains("the controls")));
        }
    }
}

#[test]
fn the_player_keeps_the_controls_while_they_keep_moving() {
    let (mut r, _) = rig_with(ActionKind::Move);
    r.tick();
    r.world.answer_last(Ok(()));
    for _ in 0..20 {
        r.auto.note_input(InputKind::Movement);
        r.after(1.0);
    }
    assert_eq!(r.world.sent.len(), 1);
    r.after(10.0);
    assert_eq!(r.world.sent.len(), 2);
}

#[test]
fn actions_that_are_not_movement_or_casting_go_on_while_the_player_moves() {
    for kind in [
        ActionKind::Use,
        ActionKind::Chat,
        ActionKind::PickUp,
        ActionKind::Give,
    ] {
        let mut r = Rig::new();
        let a = if kind == ActionKind::Chat {
            crate::Action::say("hi", "saying hi")
        } else {
            action(kind, kind.name())
        };
        r.add(
            TestActivity::new("a", Priority::Errands, Some(BotFeature::Macros)),
            Some("go"),
            Some(a),
        );
        r.on(BotFeature::Macros).unwrap();
        r.auto.note_input(InputKind::Movement);
        r.tick();
        assert_eq!(r.world.sent.len(), 1, "{kind:?}");
    }
}

#[test]
fn camera_and_other_input_keep_the_player_attended_without_taking_the_controls() {
    for input in [InputKind::Camera, InputKind::Other] {
        let (mut r, _) = rig_with(ActionKind::Move);
        r.tick();
        r.world.answer_last(Ok(()));
        r.after(1.0);
        r.world.answer_last(Ok(()));
        r.auto.note_input(input);
        r.after(0.5);
        assert_eq!(r.world.sent.len(), 3, "{input:?}");
        assert_eq!(r.auto.hold(), None);
    }
}
