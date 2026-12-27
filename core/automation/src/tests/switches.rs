//! Pause, timed pause, resume, stop, panic and the player taking the controls.

use std::time::Duration;

use pyreal_plugin_api::BotFeature;

use super::{action, Rig, TestActivity};
use crate::{ActionKind, ActivityState, Clock, Held, Hold, InputKind, LineKind, Phase, Priority};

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
        assert!(!find(&|t| t.contains("was turned on")), "{kind:?}");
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
        ActionKind::Recall,
        ActionKind::Mode,
    ] {
        let (mut r, _) = rig_with(kind);
        r.tick();
        r.world.answer_last(Ok(()));
        r.clock.advance(Duration::from_secs(20));
        r.auto.note_input(InputKind::Movement);
        let before = r.world.sent.len();
        r.after(0.1);
        assert_eq!(r.auto.hold(), Some(Hold::PlayerHasControls), "{kind:?}");
        assert_eq!(
            r.auto.status().line,
            "Manual movement detected. Automated movement will resume after a short delay."
        );
        assert_eq!(r.auto.status().held, Some(Held::Controls));
        r.after(2.8);
        assert_eq!(r.world.sent.len(), before, "{kind:?} waits");
        assert_eq!(r.auto.status().held, Some(Held::Controls), "the whole wait");
        r.after(0.2);
        assert_eq!(
            r.world.sent.len(),
            before + 1,
            "{kind:?} goes on after 3 seconds"
        );
        assert_eq!(r.auto.status().held, None);
        // The bar says it; the log names what started the hold, once.
        let said: Vec<_> = r
            .lines(LineKind::Note)
            .into_iter()
            .filter(|l| l.contains("the controls"))
            .collect();
        assert_eq!(said.len(), 1, "{kind:?}: {said:?}");
        assert!(said[0].starts_with("You took the controls: "), "{said:?}");
    }
}

/// `kind` in Auto-Combat's own domain, as its stances, casts and attacks are.
fn fight(kind: ActionKind, what: &str) -> crate::Action<String> {
    crate::Action {
        domain: Some(pyreal_plugin_api::AutoDomain::Combat),
        ..action(kind, what)
    }
}

#[test]
fn auto_combat_fights_on_while_the_player_moves() {
    for a in [
        fight(ActionKind::Mode, "into the combat stance"),
        fight(ActionKind::Use, "taking up the wand").yielding(),
        fight(ActionKind::Move, "turning to face a drudge"),
        fight(ActionKind::Cast, "casting at a drudge"),
        fight(ActionKind::Attack, "attacking a drudge"),
    ] {
        let what = a.what.clone();
        let mut r = Rig::new();
        r.add(
            TestActivity::new("a", Priority::Combat, Some(BotFeature::Combat)),
            Some("a drudge is near"),
            Some(a),
        );
        r.on(BotFeature::Combat).unwrap();
        // The player runs the whole time.
        r.auto.note_input(InputKind::Movement);
        r.tick();
        assert_eq!(r.world.sent.len(), 1, "{what}: at once");
        r.auto.note_input(InputKind::Movement);
        r.after(0.5);
        assert_eq!(r.world.count("halt"), 0, "{what}: not stopped");
        r.world.answer_last(Ok(()));
        for _ in 0..3 {
            r.auto.note_input(InputKind::Movement);
            r.after(1.0);
        }
        assert!(r.world.sent.len() > 1, "{what}: and again");
        assert!(r.auto.player_has_controls(), "{what}: walks still wait");
    }
}

#[test]
fn auto_heal_and_auto_buff_go_on_while_the_player_moves() {
    for (feature, priority) in [
        (BotFeature::Vitals, Priority::Vitals),
        (BotFeature::SelfBuff, Priority::Buffs),
    ] {
        for a in [
            action(ActionKind::Use, "holding a wand").yielding(),
            action(ActionKind::Mode, "switching to magic mode"),
            action(ActionKind::Cast, "casting a spell"),
        ] {
            let what = format!("{feature:?} {}", a.what);
            let mut r = Rig::new();
            r.add(
                TestActivity::new("a", priority, Some(feature)),
                Some("due"),
                Some(a),
            );
            r.on(feature).unwrap();
            // The player runs the whole time.
            r.auto.note_input(InputKind::Movement);
            r.tick();
            assert_eq!(r.world.sent.len(), 1, "{what}: at once");
            r.auto.note_input(InputKind::Movement);
            r.after(0.5);
            assert_eq!(r.world.count("halt"), 0, "{what}: not stopped");
            r.world.answer_last(Ok(()));
            for _ in 0..3 {
                r.auto.note_input(InputKind::Movement);
                r.after(1.0);
            }
            assert!(r.world.sent.len() > 1, "{what}: and again");
            // A cast by hand still holds it.
            r.world.answer_last(Ok(()));
            r.auto.note_hand_cast();
            let before = r.world.sent.len();
            r.after(1.0);
            assert_eq!(r.world.sent.len(), before, "{what}: a cast by hand");
        }
    }
}

#[test]
fn only_auto_combat_fights_on_while_the_player_moves() {
    let mut r = Rig::new();
    r.add(
        TestActivity::new("a", Priority::Errands, Some(BotFeature::Macros)),
        Some("go"),
        Some(fight(ActionKind::Cast, "casting at a drudge")),
    );
    r.on(BotFeature::Macros).unwrap();
    r.auto.note_input(InputKind::Movement);
    r.tick();
    assert!(r.world.sent.is_empty());
    assert_eq!(r.auto.hold(), Some(Hold::PlayerHasControls));
}

#[test]
fn a_fights_walk_waiting_for_the_player_does_not_keep_an_attack_waiting() {
    let mut r = Rig::new();
    let a = r.add(
        TestActivity::new("a", Priority::Combat, Some(BotFeature::Combat)).heals_first(),
        Some("a drudge is near"),
        Some(action(ActionKind::Move, "stepping up to a drudge")),
    );
    r.on(BotFeature::Combat).unwrap();
    r.auto.note_input(InputKind::Movement);
    r.tick();
    assert!(r.world.sent.is_empty(), "the walk waits");
    a.borrow_mut().repeat = Some(fight(ActionKind::Attack, "attacking a mosswart"));
    for _ in 0..3 {
        r.auto.note_input(InputKind::Movement);
        r.after(0.5);
    }
    assert_eq!(r.world.whats(), ["attacking a mosswart"]);
    // A walk still wanted is held with one line, however often it is chosen again.
    a.borrow_mut().repeat = Some(action(ActionKind::Move, "stepping up to a drudge"));
    r.world.answer_last(Ok(()));
    for _ in 0..10 {
        r.auto.note_input(InputKind::Movement);
        r.after(0.5);
    }
    assert_eq!(r.world.sent.len(), 1);
    let held = r
        .auto
        .log()
        .lines()
        .filter(|l| l.text.contains("during manual movement"))
        .count();
    assert_eq!(held, 2, "once for each walk");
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
fn a_player_who_attacks_or_casts_without_moving_takes_no_controls() {
    // Movement only, while `PLAYER_ACTIONS_TAKE_CONTROLS` is off (the default).
    for kind in [ActionKind::Cast, ActionKind::Attack, ActionKind::Mode] {
        let (mut r, _) = rig_with(kind);
        r.tick();
        r.world.answer_last(Ok(()));
        // An attack, a cast or a click on the world every two seconds, standing still.
        for i in 0..15 {
            let input = if i % 2 == 0 {
                InputKind::Action
            } else {
                InputKind::WorldClick
            };
            r.auto.note_input(input);
            r.after(2.0);
            assert_eq!(r.auto.status().held, None, "{kind:?}");
            r.world.answer_last(Ok(()));
        }
        assert!(r.world.sent.len() > 1, "{kind:?} went on");
        assert_eq!(r.world.count("halt"), 0, "{kind:?}");
    }
}

#[test]
fn stance_changes_and_wields_wait_while_the_player_has_the_controls() {
    let wield = action(ActionKind::Use, "taking up the wand").yielding();
    let open = action(ActionKind::Use, "opening the corpse");
    for (a, waits) in [
        (action(ActionKind::Mode, "going into magic mode"), true),
        (wield, true),
        (open, false),
    ] {
        let mut r = Rig::new();
        let what = a.what.clone();
        r.add(
            TestActivity::new("a", Priority::Errands, Some(BotFeature::Macros)),
            Some("go"),
            Some(a),
        );
        r.on(BotFeature::Macros).unwrap();
        r.auto.note_input(InputKind::Movement);
        r.tick();
        assert_eq!(r.world.sent.is_empty(), waits, "{what}");
        if waits {
            r.after(2.8);
            assert!(r.world.sent.is_empty(), "{what}");
            r.after(0.3);
            assert_eq!(r.world.sent.len(), 1, "{what}");
        }
    }
}

#[test]
fn an_action_under_way_gives_way_when_the_player_moves_and_goes_again_after_the_hold() {
    for kind in [ActionKind::Cast, ActionKind::Mode, ActionKind::Move] {
        let (mut r, _) = rig_with(kind);
        r.tick();
        assert_eq!(r.world.sent.len(), 1, "{kind:?}");
        r.after(0.5);
        assert_eq!(r.world.count("halt"), 0);
        r.auto.note_input(InputKind::Movement);
        r.after(0.1);
        assert_eq!(r.world.count("halt"), 1, "{kind:?} is stopped");
        assert!(r
            .auto
            .log()
            .lines()
            .any(|l| l.routine && l.text == "a gave way to you."));
        // Its late answer changes nothing, and nothing goes again while the player holds on.
        r.world.answer_last(Ok(()));
        r.after(2.8);
        assert_eq!(r.world.sent.len(), 1, "{kind:?} waits");
        r.after(0.2);
        assert_eq!(r.world.sent.len(), 2, "{kind:?} goes again");
    }
    // Input that leaves the controls with automation (a key that moves nothing) leaves it alone.
    let (mut r, _) = rig_with(ActionKind::Cast);
    r.tick();
    r.auto.note_input(InputKind::Other);
    r.after(0.1);
    assert_eq!(r.world.count("halt"), 0);
}

#[test]
fn moving_the_camera_never_makes_automation_wait() {
    for kind in [
        ActionKind::Move,
        ActionKind::Cast,
        ActionKind::Attack,
        ActionKind::Recall,
        ActionKind::Mode,
    ] {
        let (mut r, _) = rig_with(kind);
        r.tick();
        r.world.answer_last(Ok(()));
        r.clock.advance(Duration::from_secs(20));
        r.auto.note_input(InputKind::Camera);
        let before = r.world.sent.len();
        r.after(0.1);
        assert_eq!(r.auto.hold(), None, "{kind:?}");
        assert_eq!(r.auto.status().held, None, "{kind:?}");
        assert_eq!(r.auto.status().controls_since, None, "{kind:?}");
        assert_eq!(r.world.sent.len(), before + 1, "{kind:?} goes on");
    }
}

#[test]
fn the_status_says_when_the_player_last_acted_so_the_hold_shows_it_starting_again() {
    let (mut r, _) = rig_with(ActionKind::Cast);
    r.tick();
    r.world.answer_last(Ok(()));
    assert_eq!(r.auto.status().controls_since, None);
    r.after(1.0);
    r.auto.note_input(InputKind::Movement);
    let first = r.clock.now();
    r.after(2.0);
    assert_eq!(r.auto.status().controls_since, Some(first));
    r.auto.note_input(InputKind::Movement);
    let again = r.clock.now();
    r.after(2.0);
    assert_eq!(r.auto.status().controls_since, Some(again));
    r.after(10.0);
    assert_eq!(r.auto.status().controls_since, None);
    // Paused, there is no hold to show.
    r.auto.note_input(InputKind::Movement);
    r.auto.pause(&mut r.world);
    assert_eq!(r.auto.status().controls_since, None);
}

#[test]
fn the_engine_says_the_player_has_the_controls_until_the_hold_ends() {
    let mut r = Rig::new();
    r.on(BotFeature::Macros).unwrap();
    assert!(!r.auto.player_has_controls());
    r.auto.note_input(InputKind::Camera);
    r.tick();
    assert!(!r.auto.player_has_controls(), "the camera takes nothing");
    r.auto.note_input(InputKind::Movement);
    r.tick();
    assert!(r.auto.player_has_controls(), "with no action waiting on it");
    r.after(crate::player_yield().as_secs_f64() + 0.1);
    assert!(!r.auto.player_has_controls(), "the hold is over");
}

#[test]
fn the_status_says_how_much_of_the_hold_is_left_and_nothing_waits_once_it_ends() {
    let mut r = Rig::new();
    r.add(
        TestActivity::new("a", Priority::Errands, Some(BotFeature::Macros)),
        Some("go"),
        Some(action(ActionKind::Cast, "casting")),
    );
    r.on(BotFeature::Macros).unwrap();
    assert_eq!(r.auto.status().hold_left, None);
    r.auto.note_input(InputKind::Movement);
    r.tick();
    assert_eq!(r.auto.hold(), Some(Hold::PlayerHasControls));
    r.after(1.0);
    let left = r.auto.status().hold_left.expect("a hold");
    assert!((left.as_secs_f64() - 2.0).abs() < 0.2, "{left:?}");
    r.after(2.0);
    let s = r.auto.status();
    assert_eq!((s.held, s.hold_left), (None, None), "the hold is over");
    assert_eq!(r.world.sent.len(), 1, "the cast went");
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
fn typing_clicks_and_other_input_keep_the_player_attended_without_taking_the_controls() {
    for input in [
        InputKind::Other,
        InputKind::Command,
        InputKind::Action,
        InputKind::WorldClick,
    ] {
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

#[test]
fn automation_waits_while_the_client_recalls_after_a_death_and_goes_on_after() {
    let (mut r, _) = rig_with(ActionKind::Use);
    r.world.obs.recalling = true;
    r.tick();
    r.run(10.0, 0.5);
    assert!(r.world.sent.is_empty(), "nothing starts while it recalls");
    assert_eq!(
        r.auto.status().line,
        "Waiting while the character recalls after its death."
    );
    r.world.obs.recalling = false;
    r.run(4.0, 0.5);
    assert!(r.world.sent.is_empty(), "a few seconds after it lands");
    r.run(2.0, 0.5);
    assert_eq!(r.world.sent.len(), 1);
}

const OFF: &str = "Stopped because RynthSuite was turned off.";

#[test]
fn turning_rynthsuite_off_stops_every_feature_and_halts_the_walk_in_flight() {
    let (mut r, a) = rig_with(ActionKind::Move);
    r.add(
        TestActivity::new("buff", Priority::Buffs, Some(BotFeature::SelfBuff)),
        None,
        None,
    );
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    assert!(r.auto.in_flight());
    r.auto.set_allowed(&mut r.world, false);
    assert!(!r.auto.is_on(BotFeature::Combat) && !r.auto.is_on(BotFeature::SelfBuff));
    assert!(!r.auto.in_flight());
    assert_eq!(r.world.count("halt"), 1);
    assert_eq!(r.world.count("peace"), 0);
    assert_eq!(r.auto.phase(), Phase::Stopped(OFF.into()));
    assert!(r.lines(LineKind::Stop).contains(&OFF.to_owned()));
    assert!(a.borrow().resets >= 1);
    r.world.answer_last(Ok(()));
    r.run(2.0, 0.5);
    assert_eq!(r.world.sent.len(), 1, "nothing more went out");
}

#[test]
fn with_rynthsuite_off_no_switch_starts_and_turning_it_on_leaves_it_stopped() {
    let (mut r, _) = rig_with(ActionKind::Attack);
    r.auto.set_allowed(&mut r.world, false);
    let sent = r.world.sent.len();
    assert_eq!(
        r.on(BotFeature::Combat),
        Err(crate::AUTOMATIONS_OFF.to_owned())
    );
    r.auto.resume();
    r.run(2.0, 0.5);
    assert!(!r.auto.any_on());
    assert_eq!(r.world.sent.len(), sent);
    r.auto.set_allowed(&mut r.world, true);
    r.run(2.0, 0.5);
    assert!(!r.auto.any_on(), "turning it on starts nothing");
    assert_eq!(r.world.sent.len(), sent);
    r.on(BotFeature::Combat).expect("a switch works again");
}

// MacroStopWho.DescribeMacroStop: a stop or pause says who asked, and with health under a heal
// line that no heal goes meanwhile, flagged when it was not the player's own hands.
#[test]
fn a_stop_says_who_asked_and_the_heal_line_health_is_under() {
    let rig = |hp: u32| {
        let mut r = Rig::new();
        r.auto.add(Box::new(crate::AutoHeal::new(
            crate::HealSettings::default(),
        )));
        r.add(
            TestActivity::new("a", Priority::Combat, Some(BotFeature::Combat)),
            Some("a drudge is near"),
            None,
        );
        r.on(BotFeature::Combat).unwrap();
        let mut c = crate::sample::caster(crate::sample::catalogue(1800), 400);
        c.health = (hp, 300);
        r.world.obs.character = Some(std::sync::Arc::new(c));
        r.tick();
        r
    };
    let mut r = rig(150);
    r.auto.stop_all_by(&mut r.world, "the meta", false);
    assert_eq!(
        r.auto.phase(),
        Phase::Stopped(
            "Stopped by the meta. Health is 50%, under Top Off HP 95%, and no heal goes while automation is stopped. It was not you who stopped it, and a heal was due."
                .into()
        )
    );
    let mut r = rig(150);
    r.auto.stop_all(&mut r.world);
    assert_eq!(
        r.auto.phase(),
        Phase::Stopped(
            "Stopped by you. Health is 50%, under Top Off HP 95%, and no heal goes while automation is stopped."
                .into()
        )
    );
    let mut r = rig(300);
    r.auto.pause_by(&mut r.world, "a typed stop command", false);
    assert!(r
        .lines(LineKind::Stop)
        .contains(&"Paused by a typed stop command.".to_owned()));
}

// Recall When Low On Components: the client's own stop ends the run as Stop All does, saying why,
// with no peace mode and no watchdog stop behind it.
#[test]
fn a_stop_because_ends_the_run_saying_why() {
    let mut r = Rig::new();
    r.add(
        TestActivity::new("a", Priority::Combat, Some(BotFeature::Combat)),
        Some("a drudge is near"),
        None,
    );
    r.on(BotFeature::Combat).unwrap();
    r.tick();
    let why = "Low components (tapers 9). Macro stopped, recalling to the lifestone.";
    r.auto.stop_because(&mut r.world, why);
    assert_eq!(r.auto.phase(), Phase::Stopped(why.into()));
    assert!(!r.auto.is_on(BotFeature::Combat));
    assert!(r.auto.hard_stop().is_none());
    assert!(!r.world.calls.iter().any(|c| c == "peace"));
    assert!(r.lines(LineKind::Stop).contains(&why.to_owned()));
    // It stays off: a resume does not start it again.
    r.auto.resume();
    r.tick();
    assert_eq!(r.auto.phase(), Phase::Stopped(why.into()));
}

#[test]
fn an_action_waiting_for_the_player_gives_its_turn_to_a_fight() {
    let mut r = Rig::new();
    let heal = r.add(
        TestActivity::new("heal", Priority::Vitals, Some(BotFeature::Follow)).heals_first(),
        Some("health is low"),
        Some(action(ActionKind::Cast, "casting Heal Other")),
    );
    let fight_ = r.add(
        TestActivity::new("fight", Priority::Combat, Some(BotFeature::Combat)).heals_first(),
        None,
        Some(fight(ActionKind::Attack, "attacking a mosswart")),
    );
    r.on(BotFeature::Combat).unwrap();
    r.on(BotFeature::Follow).unwrap();
    r.auto.note_input(InputKind::Movement);
    r.after(0.1);
    assert!(r.world.whats().is_empty(), "the heal waits");
    // With a monster to fight, the heal still waits and the fight goes on.
    fight_.borrow_mut().want = Some("a mosswart is near".into());
    r.after(0.1);
    r.after(0.1);
    assert_eq!(r.world.whats(), ["attacking a mosswart"]);
    assert_eq!(heal.borrow().answers.len(), 1, "it gave way once");
    r.world.answer_last(Ok(()));
    r.after(0.1);
    // The hold over, the heal is first again.
    r.after(3.0);
    r.world.answer_last(Ok(()));
    r.after(0.1);
    r.after(0.1);
    assert!(
        r.world.whats().contains(&"casting Heal Other".to_owned()),
        "{:?}",
        r.world.whats()
    );
}

#[test]
fn nothing_starts_until_3_seconds_after_the_players_last_cast_by_hand() {
    for kind in [
        ActionKind::Attack,
        ActionKind::Cast,
        ActionKind::Mode,
        ActionKind::Move,
        ActionKind::Use,
        ActionKind::PickUp,
    ] {
        let mut r = Rig::new();
        r.add(
            TestActivity::new("a", Priority::Combat, Some(BotFeature::Combat)).heals_first(),
            Some("a drudge is near"),
            Some(fight(kind, "going on")),
        );
        r.on(BotFeature::Combat).unwrap();
        // Three casts two seconds apart: one wait, to 3 seconds after the last.
        for _ in 0..3 {
            r.auto.note_hand_cast();
            r.tick();
            r.after(1.9);
            assert!(r.world.sent.is_empty(), "{kind:?}");
            assert_eq!(r.auto.hold(), Some(Hold::HandCast), "{kind:?}");
            assert!(!r.auto.player_has_controls(), "{kind:?}: a wait of its own");
        }
        assert_eq!(
            r.auto.status().line,
            "Manual casting detected. Automation resumes 3 seconds after your last cast."
        );
        r.after(1.2);
        r.after(0.1);
        assert_eq!(r.world.sent.len(), 1, "{kind:?}");
        let said = r
            .auto
            .log()
            .lines()
            .filter(|l| l.text.starts_with("Manual casting detected"))
            .count();
        assert_eq!(said, 1, "{kind:?}");
    }
}

#[test]
fn a_cast_by_hand_stops_a_walk_in_flight_and_leaves_an_attack_to_its_answer() {
    for (kind, halts) in [(ActionKind::Move, 1), (ActionKind::Attack, 0)] {
        let (mut r, _) = rig_with(kind);
        r.tick();
        assert_eq!(r.world.sent.len(), 1);
        r.auto.note_hand_cast();
        r.after(0.1);
        assert_eq!(r.world.count("halt"), halts, "{kind:?}");
    }
}
