//! The control lease: a plugin takes an activity or switches native features, one holder per
//! activity, every step through the policy gate, everything let go when the plugin goes.

use pyreal_plugin_api::{AutoDomain, BotFeature, BotRule, DomainRule};

use super::{action, Rig, TestActivity};
use crate::{ActionKind, InputKind, LineKind, Priority};

const TANK: &str = "network.dereth.tank";
const OTHER: &str = "example.other";

/// The engine with a native Follow and Assist that moves whenever it has the turn.
fn rig() -> Rig {
    let mut r = Rig::new();
    r.add(
        TestActivity::new("follow", Priority::Travel, Some(BotFeature::Follow)),
        Some("the leader is far"),
        Some(action(ActionKind::Move, "following")),
    );
    r.add(
        TestActivity::new("buff", Priority::Buffs, Some(BotFeature::SelfBuff)),
        Some("a buff runs out"),
        Some(action(ActionKind::Cast, "casting")),
    );
    r
}

#[test]
fn a_plugin_takes_an_activity_and_the_native_switch_waits_until_it_lets_go() {
    let mut r = rig();
    r.auto
        .take(&r.world, TANK, "Tank", BotFeature::Follow)
        .expect("taken");
    // Taking it twice is fine.
    r.auto
        .take(&r.world, TANK, "Tank", BotFeature::Follow)
        .expect("still held");
    assert_eq!(
        r.on(BotFeature::Follow),
        Err("Follow and Assist is run by Tank now.".into())
    );
    r.after(1.0);
    assert!(r.world.sent.is_empty(), "the native feature never ran");
    let lease = r.auto.lease(BotFeature::Follow).expect("held");
    assert!(lease.runs);
    assert_eq!(lease.plugin, TANK);
    assert!(r.auto.release(&mut r.world, TANK, BotFeature::Follow));
    assert!(r.auto.lease(BotFeature::Follow).is_none());
    r.on(BotFeature::Follow).expect("the player's again");
    r.after(1.0);
    assert_eq!(r.world.whats(), ["following"]);
    assert!(r
        .lines(LineKind::Note)
        .contains(&"Tank took Follow and Assist.".to_owned()));
    assert!(r
        .lines(LineKind::Note)
        .contains(&"Tank let go of Follow and Assist.".to_owned()));
}

#[test]
fn taking_an_activity_the_native_feature_runs_is_refused() {
    let mut r = rig();
    r.on(BotFeature::Follow).expect("on");
    assert_eq!(
        r.auto.take(&r.world, TANK, "Tank", BotFeature::Follow),
        Err("Follow and Assist is already on. The player switched it on.".into())
    );
    assert!(r.auto.lease(BotFeature::Follow).is_none());
}

#[test]
fn one_holder_per_activity() {
    let mut r = rig();
    r.auto
        .take(&r.world, TANK, "Tank", BotFeature::Follow)
        .expect("taken");
    assert_eq!(
        r.auto.take(&r.world, OTHER, "Other", BotFeature::Follow),
        Err("Follow and Assist is run by Tank now.".into())
    );
    assert_eq!(
        r.auto
            .switch_by(&mut r.world, OTHER, "Other", BotFeature::Follow, true),
        Err("Follow and Assist is run by Tank now.".into())
    );
    assert!(
        !r.auto.release(&mut r.world, OTHER, BotFeature::Follow),
        "only the holder lets go"
    );
    // A feature a plugin turned on can't be taken by another either.
    r.auto
        .switch_by(&mut r.world, OTHER, "Other", BotFeature::SelfBuff, true)
        .expect("on");
    assert_eq!(
        r.auto.take(&r.world, TANK, "Tank", BotFeature::SelfBuff),
        Err("Auto-Buff was turned on by Other.".into())
    );
}

#[test]
fn a_refused_feature_or_domain_cannot_be_taken_or_switched_on() {
    let mut r = rig();
    r.world
        .set_policy(&[(BotFeature::Follow, BotRule::Deny)], &[]);
    assert_eq!(
        r.auto.take(&r.world, TANK, "Tank", BotFeature::Follow),
        Err("This server does not allow Follow and Assist.".into())
    );
    r.world
        .set_policy(&[], &[(AutoDomain::Support, DomainRule::Deny)]);
    assert_eq!(
        r.auto.take(&r.world, TANK, "Tank", BotFeature::Follow),
        Err("This server does not allow automated spells on other characters.".into())
    );
    assert_eq!(
        r.auto
            .switch_by(&mut r.world, TANK, "Tank", BotFeature::Follow, true),
        Err("This server does not allow automated spells on other characters.".into())
    );
    assert!(!r.auto.is_on(BotFeature::Follow));
    assert!(r
        .lines(LineKind::Refusal)
        .contains(&"Tank could not take Follow and Assist. This server does not allow automated spells on other characters.".to_owned()));
}

#[test]
fn a_held_activity_ends_when_the_policy_refuses_it_and_the_plugin_is_told() {
    let mut r = rig();
    r.auto
        .take(&r.world, TANK, "Tank", BotFeature::Follow)
        .expect("taken");
    r.after(1.0);
    assert!(r.auto.take_lease_news().is_empty());
    r.world
        .set_policy(&[], &[(AutoDomain::Nav, DomainRule::Deny)]);
    r.after(1.0);
    assert!(r.auto.lease(BotFeature::Follow).is_none());
    let news = r.auto.take_lease_news();
    assert_eq!(news.len(), 1);
    assert_eq!(news[0].plugin, TANK);
    assert_eq!(news[0].feature, BotFeature::Follow);
    assert_eq!(
        news[0].why,
        "This server does not allow automated movement."
    );
    assert_eq!(
        r.world.told,
        ["This server does not allow automated movement. Tank has stopped Follow and Assist."]
    );
}

#[test]
fn a_plugins_actions_pass_the_gate_of_the_activity_it_holds() {
    let mut r = rig();
    r.auto
        .take(&r.world, TANK, "Tank", BotFeature::Follow)
        .expect("taken");
    assert_eq!(r.auto.lease_gate(&r.world, TANK, AutoDomain::Nav), None);
    // At the keyboard only, the player away: its movement and its spells on others are refused,
    // its loot is not this activity's.
    r.world
        .set_policy(&[(BotFeature::Follow, BotRule::Attended)], &[]);
    r.auto.note_input(InputKind::Other);
    r.after(1.0);
    assert_eq!(r.auto.lease_gate(&r.world, TANK, AutoDomain::Nav), None);
    r.after(601.0);
    let away =
        Some("This server allows Follow and Assist only while you are at the keyboard.".to_owned());
    assert_eq!(r.auto.lease_gate(&r.world, TANK, AutoDomain::Nav), away);
    assert_eq!(r.auto.lease_gate(&r.world, TANK, AutoDomain::Support), away);
    assert_eq!(r.auto.lease_gate(&r.world, TANK, AutoDomain::Loot), None);
    assert_eq!(
        r.auto.lease_gate(&r.world, OTHER, AutoDomain::Nav),
        None,
        "a plugin holding nothing is gated by its domains alone"
    );
    let st = r.auto.status();
    assert!(st.feature(BotFeature::Follow).expect("row").away);
    // Taking it while away is refused too.
    assert!(r.auto.release(&mut r.world, TANK, BotFeature::Follow));
    assert_eq!(
        r.auto.take(&r.world, TANK, "Tank", BotFeature::Follow),
        Err(away.clone().unwrap_or_default())
    );
    r.auto.note_input(InputKind::Other);
    r.auto
        .take(&r.world, TANK, "Tank", BotFeature::Follow)
        .expect("back at the keyboard");
}

#[test]
fn a_plugin_switches_native_features_and_the_player_still_wins() {
    let mut r = rig();
    r.auto
        .switch_by(&mut r.world, TANK, "Tank", BotFeature::SelfBuff, true)
        .expect("on");
    assert!(r.auto.is_on(BotFeature::SelfBuff));
    r.after(1.0);
    assert_eq!(r.world.whats(), ["casting"], "the native feature runs");
    let lease = r.auto.lease(BotFeature::SelfBuff).cloned().expect("driven");
    assert!(!lease.runs);
    // A plugin's switch is not the player's input.
    let st = r.auto.status();
    assert_eq!(
        st.feature(BotFeature::SelfBuff)
            .and_then(|f| f.lease.clone()),
        Some(lease)
    );
    r.auto
        .switch_by(&mut r.world, TANK, "Tank", BotFeature::SelfBuff, false)
        .expect("off");
    assert!(!r.auto.is_on(BotFeature::SelfBuff));
    assert!(r.auto.lease(BotFeature::SelfBuff).is_none());
    // The player turns off one a plugin turned on: off, and the plugin is told.
    r.auto
        .switch_by(&mut r.world, TANK, "Tank", BotFeature::SelfBuff, true)
        .expect("on");
    r.auto
        .set_feature(&mut r.world, BotFeature::SelfBuff, false)
        .expect("off");
    assert!(!r.auto.is_on(BotFeature::SelfBuff));
    let news = r.auto.take_lease_news();
    assert_eq!(news.len(), 1);
    assert_eq!(news[0].why, "You turned it off.");
    // The player turns on one a plugin drives: it is theirs, and the plugin's going leaves it on.
    r.auto
        .switch_by(&mut r.world, TANK, "Tank", BotFeature::SelfBuff, true)
        .expect("on");
    r.on(BotFeature::SelfBuff).expect("already on");
    // Already on, the player's switch takes it over all the same.
    assert!(r.auto.lease(BotFeature::SelfBuff).is_none());
    r.auto.release_plugin(&mut r.world, TANK);
    assert!(r.auto.is_on(BotFeature::SelfBuff));
}

#[test]
fn an_attended_feature_is_switched_on_by_a_plugin_only_while_the_player_is_at_the_keyboard() {
    let mut r = rig();
    r.world
        .set_policy(&[(BotFeature::SelfBuff, BotRule::Attended)], &[]);
    r.after(1.0);
    assert_eq!(
        r.auto
            .switch_by(&mut r.world, TANK, "Tank", BotFeature::SelfBuff, true),
        Err("This server allows Auto-Buff only while you are at the keyboard.".into())
    );
    r.auto.note_input(InputKind::Other);
    r.auto
        .switch_by(&mut r.world, TANK, "Tank", BotFeature::SelfBuff, true)
        .expect("the player is here");
}

#[test]
fn a_plugin_that_stops_or_unloads_lets_go_of_everything_it_held() {
    let mut r = rig();
    r.auto
        .take(&r.world, TANK, "Tank", BotFeature::Follow)
        .expect("taken");
    r.auto
        .switch_by(&mut r.world, TANK, "Tank", BotFeature::SelfBuff, true)
        .expect("on");
    r.auto
        .take(&r.world, OTHER, "Other", BotFeature::Loot)
        .expect("taken");
    r.auto.release_plugin(&mut r.world, TANK);
    assert!(r.auto.lease(BotFeature::Follow).is_none());
    assert!(r.auto.lease(BotFeature::SelfBuff).is_none());
    assert!(
        !r.auto.is_on(BotFeature::SelfBuff),
        "what it turned on goes off"
    );
    assert!(r.auto.lease(BotFeature::Loot).is_some(), "another's stays");
    assert!(r
        .lines(LineKind::Note)
        .contains(&"Tank turned Auto-Buff off.".to_owned()));
}

#[test]
fn stop_all_ends_the_activities_plugins_run_too() {
    let mut r = rig();
    r.auto
        .take(&r.world, TANK, "Tank", BotFeature::Follow)
        .expect("taken");
    r.auto.stop_all(&mut r.world);
    assert!(r.auto.lease(BotFeature::Follow).is_none());
    let news = r.auto.take_lease_news();
    assert_eq!(news.len(), 1);
    assert_eq!(news[0].why, "Stopped by you.");
}

#[test]
fn the_published_state_reads_back_the_holder_and_what_it_says() {
    let mut r = rig();
    assert_eq!(
        r.auto
            .publish(TANK, BotFeature::Follow, Some("Following Hamar.".into())),
        Err("This plugin does not run Follow and Assist.".into())
    );
    r.auto
        .take(&r.world, TANK, "Tank", BotFeature::Follow)
        .expect("taken");
    r.auto
        .publish(TANK, BotFeature::Follow, Some("Following Hamar.".into()))
        .expect("its own");
    let st = r.auto.status();
    let row = st.feature(BotFeature::Follow).expect("row");
    let lease = row.lease.as_ref().expect("held");
    assert_eq!(lease.name, "Tank");
    assert_eq!(lease.doing.as_deref(), Some("Following Hamar."));
    assert!(!row.on);
}

#[test]
fn turning_rynthsuite_off_ends_what_a_plugin_runs_and_refuses_it_after() {
    let mut r = rig();
    r.auto
        .take(&r.world, TANK, "Tank", BotFeature::Follow)
        .expect("taken");
    r.auto.set_allowed(&mut r.world, false);
    assert!(r.auto.lease(BotFeature::Follow).is_none());
    let news = r.auto.take_lease_news();
    assert_eq!(news[0].why, "Stopped because RynthSuite was turned off.");
    assert_eq!(
        r.auto.take(&r.world, TANK, "Tank", BotFeature::Follow),
        Err(crate::AUTOMATIONS_OFF.to_owned())
    );
    assert!(r
        .auto
        .switch_by(&mut r.world, TANK, "Tank", BotFeature::SelfBuff, true)
        .is_err());
}

#[test]
fn a_plugins_automated_action_waits_in_a_domain_a_native_feature_works_in() {
    let mut r = rig();
    assert_eq!(r.auto.plugin_wait(OTHER, AutoDomain::Nav, true), None);
    r.on(BotFeature::Follow).expect("on");
    assert_eq!(
        r.auto.plugin_wait(OTHER, AutoDomain::Nav, true),
        Some("automation_running")
    );
    // Only where it does its own work: Follow and Assist leaves a plugin's buffs alone.
    assert_eq!(r.auto.plugin_wait(OTHER, AutoDomain::Buff, true), None);
    // A feature the plugin turned on itself is its own.
    r.auto
        .switch_by(&mut r.world, TANK, "Tank", BotFeature::SelfBuff, true)
        .expect("on");
    assert_eq!(r.auto.plugin_wait(TANK, AutoDomain::Buff, true), None);
    assert_eq!(
        r.auto.plugin_wait(OTHER, AutoDomain::Buff, true),
        Some("automation_running")
    );
}

#[test]
fn pause_and_the_players_hold_reach_a_plugin_that_holds_an_activity() {
    let mut r = rig();
    r.auto
        .take(&r.world, TANK, "Tank", BotFeature::Follow)
        .expect("taken");
    assert_eq!(r.auto.plugin_wait(TANK, AutoDomain::Nav, true), None);
    r.auto.pause(&mut r.world);
    assert_eq!(r.auto.take_lease_stops(), [TANK]);
    assert_eq!(
        r.auto.plugin_wait(TANK, AutoDomain::Support, false),
        Some("automation_paused")
    );
    // A plugin holding nothing in the domain isn't held.
    assert_eq!(r.auto.plugin_wait(OTHER, AutoDomain::Nav, true), None);
    assert_eq!(r.auto.plugin_wait(TANK, AutoDomain::Loot, false), None);
    r.auto.resume();
    assert_eq!(r.auto.plugin_wait(TANK, AutoDomain::Nav, true), None);
    // The player takes the controls: what yields to them waits, the rest goes.
    r.auto.note_input(InputKind::Movement);
    assert_eq!(
        r.auto.plugin_wait(TANK, AutoDomain::Nav, true),
        Some("player_moving")
    );
    assert_eq!(r.auto.plugin_wait(TANK, AutoDomain::Support, false), None);
    r.after(5.0);
    assert_eq!(r.auto.plugin_wait(TANK, AutoDomain::Nav, true), None);
}

#[test]
fn stop_all_stops_the_actions_of_a_plugin_that_holds_an_activity() {
    let mut r = rig();
    r.auto
        .take(&r.world, TANK, "Tank", BotFeature::Follow)
        .expect("taken");
    r.auto
        .switch_by(&mut r.world, OTHER, "Other", BotFeature::SelfBuff, true)
        .expect("on");
    r.auto.stop_all(&mut r.world);
    let mut stops = r.auto.take_lease_stops();
    stops.sort();
    assert_eq!(stops, [OTHER, TANK]);
    assert!(r.auto.take_lease_stops().is_empty());
}
