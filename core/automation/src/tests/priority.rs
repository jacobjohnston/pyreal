//! One decision a tick, in the fixed priority order.

use pyreal_plugin_api::BotFeature;

use super::{action, Rig, TestActivity};
use crate::{ActionKind, ActivityState, IdleActivity, LineKind, Priority};

#[test]
fn each_priority_class_beats_every_lower_one_whichever_was_added_first() {
    for (hi_i, hi) in Priority::ALL.iter().enumerate() {
        for lo in &Priority::ALL[hi_i + 1..] {
            for high_first in [true, false] {
                let mut r = Rig::new();
                let mk = |r: &mut Rig, p: Priority, id: &str| {
                    r.add(
                        TestActivity::new(id, p, Some(BotFeature::SelfBuff)),
                        Some("wants it"),
                        Some(action(ActionKind::Use, id)),
                    )
                };
                if high_first {
                    mk(&mut r, *hi, "high");
                    mk(&mut r, *lo, "low");
                } else {
                    mk(&mut r, *lo, "low");
                    mk(&mut r, *hi, "high");
                }
                r.on(BotFeature::SelfBuff).unwrap();
                r.tick();
                assert_eq!(r.auto.current(), Some("high"), "{hi:?} over {lo:?}");
                assert_eq!(r.world.whats(), ["high"], "{hi:?} over {lo:?}");
                assert_eq!(r.state("high"), ActivityState::WaitingForServer);
                assert_eq!(r.state("low"), ActivityState::Wanting);
            }
        }
    }
}

#[test]
fn the_fixed_order_is_safety_vitals_buffs_combat_loot_travel_errands_idle() {
    let names: Vec<&str> = Priority::ALL.iter().map(|p| p.name()).collect();
    assert_eq!(
        names,
        ["safety", "vitals", "buffs", "combat", "loot", "travel", "errands", "idle"]
    );
    assert!(Priority::ALL.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn activities_of_one_priority_go_in_the_order_they_were_added() {
    let mut r = Rig::new();
    for id in ["first", "second"] {
        r.add(
            TestActivity::new(id, Priority::Loot, Some(BotFeature::Loot)),
            Some("a corpse"),
            Some(action(ActionKind::Use, id)),
        );
    }
    r.on(BotFeature::Loot).unwrap();
    r.tick();
    assert_eq!(r.auto.current(), Some("first"));
}

#[test]
fn the_idle_activity_has_the_turn_only_when_nothing_else_wants_it() {
    let mut r = Rig::new();
    r.auto.add(Box::new(IdleActivity));
    let buff = r.add(
        TestActivity::new("buff", Priority::Buffs, Some(BotFeature::SelfBuff)),
        None,
        Some(action(ActionKind::Cast, "casting Strength Self")),
    );
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    assert_eq!(r.auto.current(), Some("idle"));
    assert_eq!(r.state("idle"), ActivityState::Running);
    assert!(r.world.sent.is_empty(), "idle never acts");
    buff.borrow_mut().want = Some("Strength Self runs out soon".into());
    r.after(0.1);
    assert_eq!(r.auto.current(), Some("buff"));
    assert_eq!(r.state("idle"), ActivityState::Wanting);
    assert_eq!(r.world.whats(), ["casting Strength Self"]);
}

#[test]
fn a_higher_activity_that_starts_wanting_takes_the_turn_after_the_action_in_flight() {
    let mut r = Rig::new();
    r.add(
        TestActivity::new("loot", Priority::Loot, Some(BotFeature::Loot)),
        Some("a corpse"),
        Some(action(ActionKind::PickUp, "picking up a gem")),
    );
    let heal = r.add(
        TestActivity::new("heal", Priority::Vitals, Some(BotFeature::Vitals)),
        None,
        Some(action(ActionKind::Use, "using a healing kit")),
    );
    r.on(BotFeature::Loot).unwrap();
    r.on(BotFeature::Vitals).unwrap();
    r.tick();
    assert_eq!(r.world.whats(), ["picking up a gem"]);
    heal.borrow_mut().want = Some("health is low".into());
    r.after(0.1);
    assert_eq!(r.world.sent.len(), 1, "the pick up is still in flight");
    r.world.answer_last(Ok(()));
    r.after(0.1);
    assert_eq!(r.auto.current(), Some("heal"));
    assert_eq!(r.world.whats(), ["picking up a gem", "using a healing kit"]);
    assert_eq!(r.state("loot"), ActivityState::Wanting);
}

#[test]
fn one_decision_a_tick_and_one_line_when_the_choice_changes() {
    let mut r = Rig::new();
    let a = r.add(
        TestActivity::new("buff", Priority::Buffs, Some(BotFeature::SelfBuff)),
        Some("Strength Self runs out soon"),
        None,
    );
    r.on(BotFeature::SelfBuff).unwrap();
    for _ in 0..5 {
        r.after(0.05);
    }
    assert_eq!(a.borrow().nexts, 5, "asked once a tick");
    let chose: Vec<String> = r
        .lines(LineKind::Decision)
        .into_iter()
        .filter(|l| l.starts_with("Chose"))
        .collect();
    assert_eq!(chose, ["Chose buff: Strength Self runs out soon"]);
}

#[test]
fn an_activity_that_stops_wanting_goes_idle_and_one_that_finishes_is_done() {
    let mut r = Rig::new();
    let a = r.add(
        TestActivity::new("buff", Priority::Buffs, Some(BotFeature::SelfBuff)),
        Some("Strength Self runs out soon"),
        Some(action(ActionKind::Cast, "casting Strength Self")),
    );
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    a.borrow_mut().after = Some(crate::After::Done("every buff is up".into()));
    a.borrow_mut().want = None;
    r.world.answer_last(Ok(()));
    r.after(0.1);
    assert_eq!(r.state("buff"), ActivityState::Done);
    assert!(r
        .lines(LineKind::Decision)
        .contains(&"buff finished: Every buff is up.".to_owned()));
    r.after(1.1);
    assert_eq!(
        r.state("buff"),
        ActivityState::Done,
        "done stays until it wants again"
    );
    a.borrow_mut().want = Some("again".into());
    a.borrow_mut().after = None;
    r.after(0.1);
    assert_eq!(r.state("buff"), ActivityState::WaitingForServer);
    r.world.answer_last(Ok(()));
    a.borrow_mut().want = None;
    r.after(0.1);
    assert_eq!(r.state("buff"), ActivityState::Idle);
}
