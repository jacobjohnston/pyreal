//! The status snapshot: one line, the paused flag and each feature's state.

use std::time::Duration;

use pyreal_plugin_api::{BotFeature, BotRule};

use super::{action, Rig, TestActivity};
use crate::{ActionKind, ActivityState, GateKind, IdleActivity, Phase, Priority};

#[test]
fn the_status_line_says_what_it_does_or_why_it_paused_or_stopped() {
    let mut r = Rig::new();
    r.auto.add(Box::new(IdleActivity));
    let b = r.add(
        TestActivity::new("Auto-Buff", Priority::Buffs, Some(BotFeature::SelfBuff)),
        None,
        Some(action(ActionKind::Cast, "casting Strength Self")),
    );
    let line = |r: &Rig| r.auto.status().line;
    assert_eq!(line(&r), "Automation is off.");
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    assert_eq!(line(&r), "Idle: Nothing else to do.");
    b.borrow_mut().want = Some("Strength Self runs out soon.".into());
    r.after(0.1);
    assert_eq!(
        line(&r),
        "Auto-Buff: casting Strength Self, waiting for the server."
    );
    r.world.answer_last(Ok(()));
    r.after(0.1);
    assert_eq!(
        line(&r),
        "Auto-Buff: waiting a moment before the next cast."
    );
    r.after(1.0);
    r.auto.pause_for(&mut r.world, Duration::from_secs(300));
    assert_eq!(line(&r), "Paused. It resumes by itself in 5 minutes.");
    r.auto.pause(&mut r.world);
    assert_eq!(line(&r), "Paused.");
    r.auto.resume();
    r.auto.stop_all(&mut r.world);
    assert_eq!(line(&r), "Stopped by you.");
    assert_eq!(
        r.auto.status().phase,
        Phase::Stopped("Stopped by you.".into())
    );
}

#[test]
fn each_feature_shows_whether_it_is_on_its_gate_and_its_state() {
    let mut r = Rig::new();
    r.world.set_policy(
        &[
            (BotFeature::Combat, BotRule::Attended),
            (BotFeature::VendorTrip, BotRule::Deny),
        ],
        &[],
    );
    r.add(
        TestActivity::new("buff", Priority::Buffs, Some(BotFeature::SelfBuff)),
        Some("go"),
        Some(action(ActionKind::Cast, "casting")),
    );
    r.add(
        TestActivity::new("sell", Priority::Errands, Some(BotFeature::VendorTrip)),
        Some("a buyer"),
        None,
    );
    r.add(
        TestActivity::new("combat", Priority::Combat, Some(BotFeature::Combat)),
        None,
        None,
    );
    r.on(BotFeature::SelfBuff).unwrap();
    let _ = r.on(BotFeature::VendorTrip);
    r.on(BotFeature::Combat).unwrap();
    r.tick();
    let st = r.auto.status();
    let buff = st.feature(BotFeature::SelfBuff).unwrap();
    assert!(buff.on);
    assert_eq!(buff.gate, GateKind::Allowed);
    assert_eq!(buff.state, ActivityState::WaitingForServer);
    let shop = st.feature(BotFeature::VendorTrip).unwrap();
    assert!(!shop.on);
    assert_eq!(shop.gate, GateKind::NotAllowed);
    assert_eq!(
        shop.state,
        ActivityState::Refused("This server does not allow Auto-Sell.".into())
    );
    let combat = st.feature(BotFeature::Combat).unwrap();
    assert!(combat.on && !combat.away);
    assert_eq!(combat.gate, GateKind::AtTheKeyboard);
    assert_eq!(combat.state, ActivityState::Idle);
    let loot = st.feature(BotFeature::Loot).unwrap();
    assert!(!loot.on);
    assert_eq!(loot.state, ActivityState::Idle);
    assert_eq!(st.activities.len(), 3);
    assert_eq!(st.activity("sell").unwrap().priority, Priority::Errands);
    assert!(!st.paused);
    assert_eq!(st.phase, Phase::Running);
}

#[test]
fn activity_state_names_are_the_plans() {
    let names: Vec<&str> = [
        ActivityState::Idle,
        ActivityState::Wanting,
        ActivityState::Running,
        ActivityState::WaitingForServer,
        ActivityState::Done,
        ActivityState::Refused("x".into()),
        ActivityState::Failed("y".into()),
    ]
    .iter()
    .map(ActivityState::name)
    .collect();
    assert_eq!(
        names,
        [
            "Idle",
            "Wanting",
            "Running",
            "Waiting for the server",
            "Done",
            "Refused",
            "Failed"
        ]
    );
}

/// The turn names the activity the controller chose, as RynthAi's arbiter writes `BotAction`: the
/// higher rank while both want it, the other once that lets go, and none when nothing wants it.
#[test]
fn the_turn_names_the_chosen_activity_and_none_when_nothing_wants_it() {
    let mut r = Rig::new();
    let heal = r.add(
        TestActivity::new("auto-heal", Priority::Vitals, Some(BotFeature::Vitals)),
        None,
        None,
    );
    let fight = r.add(
        TestActivity::new("auto-combat", Priority::Combat, Some(BotFeature::Combat)),
        None,
        None,
    );
    r.on(BotFeature::Vitals).unwrap();
    r.on(BotFeature::Combat).unwrap();
    let turn = |r: &Rig| r.auto.status().turn;
    r.tick();
    assert_eq!(turn(&r), None);
    fight.borrow_mut().want = Some("A drudge is close.".into());
    heal.borrow_mut().want = Some("Health is under its line.".into());
    r.after(0.1);
    assert_eq!(turn(&r).as_deref(), Some("auto-heal"));
    heal.borrow_mut().want = None;
    r.after(0.1);
    assert_eq!(turn(&r).as_deref(), Some("auto-combat"));
    fight.borrow_mut().want = None;
    r.after(0.1);
    assert_eq!(turn(&r), None);
}
