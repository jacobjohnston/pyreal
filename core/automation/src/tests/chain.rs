//! Switches that stand on their own, the macro's pause over all of them, and the meta's switch:
//! what stays on, rests and the strictest gate.

use pyreal_plugin_api::{BotFeature, BotRule};

use super::{action, Rig, TestActivity};
use crate::{ActionKind, GateKind, LineKind, Phase, Priority};

const C: BotFeature = BotFeature::Combat;
const H: BotFeature = BotFeature::Vitals;
const B: BotFeature = BotFeature::SelfBuff;
const L: BotFeature = BotFeature::Loot;

fn rig() -> Rig {
    let mut r = Rig::new();
    for (id, p, f) in [
        ("combat", Priority::Combat, C),
        ("heal", Priority::Vitals, H),
        ("buff", Priority::Buffs, B),
        ("loot", Priority::Loot, L),
    ] {
        r.add(
            TestActivity::new(id, p, Some(f)),
            Some("something to do"),
            Some(action(ActionKind::Use, &format!("{id} acting"))),
        );
    }
    r
}

fn feature(r: &Rig, f: BotFeature) -> crate::FeatureStatus {
    r.auto.status().feature(f).cloned().expect("listed")
}

#[test]
fn combat_turns_on_heal_without_locking_it_and_leaves_buffing_alone() {
    let mut r = rig();
    r.on(C).unwrap();
    assert!(r.auto.is_on(H));
    assert!(!r.auto.is_on(B));
    assert!(r
        .lines(LineKind::Note)
        .contains(&"Auto-Combat was turned on, with Auto-Heal.".to_owned()));
    r.auto.set_feature(&mut r.world, H, false).unwrap();
    assert!(r.auto.is_on(C) && !r.auto.is_on(H));
}

#[test]
fn with_every_key_off_auto_heal_keeps_the_bot_running_and_healing() {
    for f in [C, B, L, BotFeature::CombatRoute] {
        let mut r = rig();
        r.add(
            TestActivity::new("route", Priority::Travel, Some(BotFeature::CombatRoute)),
            None,
            None,
        );
        r.on(f).unwrap();
        assert!(r.auto.is_on(H), "{f:?} brings Auto-Heal");
        r.auto.set_feature(&mut r.world, f, false).unwrap();
        assert!(r.auto.any_on(), "{f:?}");
        assert_eq!(r.auto.phase(), Phase::Running, "{f:?}");
        r.run(1.0, 0.1);
        assert!(
            r.world.sent.iter().any(|(_, a)| a.what == "heal acting"),
            "{f:?}: it heals"
        );
    }
}

#[test]
fn turning_combat_off_leaves_the_rest_running() {
    let mut r = rig();
    let route = BotFeature::CombatRoute;
    r.add(
        TestActivity::new("route", Priority::Travel, Some(route)),
        None,
        None,
    );
    let area = BotFeature::CombatRoam;
    r.add(
        TestActivity::new("roam", Priority::Travel, Some(area)),
        None,
        None,
    );
    r.on(area).unwrap();
    assert!(!r.auto.is_on(C), "hunting doesn't turn fighting on");
    r.on(C).unwrap();
    r.auto.set_feature(&mut r.world, C, false).unwrap();
    assert!(r.auto.is_on(area), "and fighting off leaves it hunting");
    r.auto.set_feature(&mut r.world, area, false).unwrap();
    r.on(route).unwrap();
    assert!(!r.auto.is_on(C), "a route doesn't turn fighting on");
    assert!(r.auto.is_on(H));
    r.on(C).unwrap();
    r.on(B).unwrap();
    r.auto.set_feature(&mut r.world, C, false).unwrap();
    assert!(r.auto.is_on(H) && r.auto.is_on(B) && r.auto.is_on(route));
    assert!(r
        .lines(LineKind::Note)
        .contains(&"Auto-Combat was turned off.".to_owned()));
    assert_ne!(r.auto.phase(), Phase::Off);
}

#[test]
fn buffing_goes_off_while_combat_runs_and_stays_off() {
    let mut r = rig();
    r.on(B).unwrap();
    r.on(C).unwrap();
    r.auto.set_feature(&mut r.world, B, false).unwrap();
    r.run(1.0, 0.1);
    assert!(r.auto.is_on(C) && !r.auto.is_on(B));
    r.auto.set_feature(&mut r.world, C, false).unwrap();
    r.on(C).unwrap();
    assert!(
        !r.auto.is_on(B),
        "turning fighting on again doesn't bring it"
    );
}

#[test]
fn a_stopped_macro_does_nothing_keeps_its_switches_and_carries_on() {
    let mut r = rig();
    r.on(C).unwrap();
    r.on(L).unwrap();
    r.auto.pause(&mut r.world);
    let sent = r.world.sent.len();
    r.run(1.0, 0.1);
    assert_eq!(r.world.sent.len(), sent, "nothing acts while stopped");
    assert!(r.auto.is_on(C) && r.auto.is_on(H) && r.auto.is_on(L));
    // Changes made while stopped are kept for the start, even through none at all.
    for f in [C, H, L] {
        r.auto.set_feature(&mut r.world, f, false).unwrap();
    }
    assert_eq!(r.auto.phase(), Phase::Paused { until: None });
    r.on(B).unwrap();
    // Auto-Heal came with it; off again, so the buff has the turn.
    r.auto.set_feature(&mut r.world, H, false).unwrap();
    r.run(1.0, 0.1);
    assert_eq!(r.world.sent.len(), sent, "a switch doesn't start it");
    r.auto.resume();
    r.run(1.0, 0.1);
    assert!(r.world.sent.iter().any(|(_, a)| a.what == "buff acting"));
    assert!(!r.auto.is_on(C) && !r.auto.is_on(L));
}

#[test]
fn the_macro_can_be_stopped_with_nothing_on() {
    let mut r = rig();
    r.auto.pause(&mut r.world);
    assert_eq!(r.auto.phase(), Phase::Paused { until: None });
    r.on(C).unwrap();
    assert_eq!(r.auto.phase(), Phase::Paused { until: None });
}

#[test]
fn combat_is_refused_where_heal_is_not_allowed() {
    let mut r = rig();
    r.world.set_policy(&[(H, BotRule::Deny)], &[]);
    let e = r.on(C).unwrap_err();
    assert_eq!(
        e,
        "Auto-Combat needs Auto-Heal, which this server doesn't allow."
    );
    assert!(!r.auto.is_on(C) && !r.auto.is_on(B));
    assert_eq!(r.auto.phase(), Phase::Off);
    let e = r.auto.set_meta(&mut r.world, "Hunt", true).unwrap_err();
    assert_eq!(
        e,
        "The meta needs Auto-Combat, which needs Auto-Heal. This server doesn't allow Auto-Heal."
    );
    assert!(r.auto.meta().is_none());
}

#[test]
fn heal_refused_mid_run_stops_combat_and_the_meta_with_it() {
    let mut r = rig();
    r.auto.set_meta(&mut r.world, "Hunt", true).unwrap();
    r.on(C).unwrap();
    r.tick();
    r.world.set_policy(&[(H, BotRule::Deny)], &[]);
    r.tick();
    assert!(!r.auto.is_on(C) && !r.auto.is_on(H) && !r.auto.is_on(B));
    assert!(r.auto.meta().is_none());
    assert!(r
        .lines(LineKind::Refusal)
        .iter()
        .any(|l| l == "Auto-Combat needs Auto-Heal, which this server doesn't allow. Auto-Combat has stopped."));
}

#[test]
fn a_meta_switched_by_a_timer_does_not_count_as_input() {
    let day = std::time::Duration::from_secs(86_400);
    let mut r = rig();
    r.auto
        .set_meta_by_timer(&mut r.world, "Hunt", true)
        .unwrap();
    assert!(r.auto.meta().is_some());
    r.auto
        .set_meta_by_timer(&mut r.world, "Hunt", false)
        .unwrap();
    assert!(!r.auto.input_within(day), "the timer's switch is not input");
    r.auto.set_meta(&mut r.world, "Hunt", true).unwrap();
    assert!(r.auto.input_within(day), "the player's switch is");
}

#[test]
fn a_meta_switches_nothing_by_itself_and_locks_nothing() {
    let mut r = rig();
    r.on(B).unwrap();
    // Auto-Heal came with Auto-Buff: off, to see the meta doesn't turn it on.
    r.auto.set_feature(&mut r.world, H, false).unwrap();
    r.auto
        .set_meta(&mut r.world, "Colier Mines Hunt", true)
        .unwrap();
    assert!(r
        .lines(LineKind::Note)
        .contains(&"The meta Colier Mines Hunt was turned on.".to_owned()));
    assert!(!r.auto.is_on(C) && !r.auto.is_on(H));
    r.auto.meta_option(&mut r.world, C, true).unwrap();
    assert!(r.auto.is_on(C));
    r.auto.set_feature(&mut r.world, C, false).unwrap();
    assert!(!r.auto.is_on(C), "the player's switch wins");
    r.auto.meta_option(&mut r.world, C, true).unwrap();
    r.auto
        .set_meta(&mut r.world, "Colier Mines Hunt", false)
        .unwrap();
    assert!(r.auto.is_on(B), "the player's Auto-Buff stays on");
    assert!(!r.auto.is_on(C), "what its line turned on goes off");
    assert!(r
        .lines(LineKind::Note)
        .contains(&"The meta Colier Mines Hunt was turned off, with Auto-Combat.".to_owned()));
}

#[test]
fn a_metas_option_lines_rest_features_and_heal_never_rests() {
    let mut r = rig();
    r.auto.set_meta(&mut r.world, "Hunt", true).unwrap();
    r.on(C).unwrap();
    r.auto.meta_state("Sell");
    r.auto.meta_option(&mut r.world, C, false).unwrap();
    assert!(r.auto.is_on(C), "a rest keeps the switch on");
    assert_eq!(
        feature(&r, C).resting.as_deref(),
        Some("Resting: the meta's state Sell turned fighting off.")
    );
    assert_eq!(
        r.auto.meta_option(&mut r.world, H, false).unwrap_err(),
        "Auto-Heal never rests while Auto-Combat is on."
    );
    assert_eq!(feature(&r, H).resting, None);
    // A resting feature takes no turn.
    r.run(1.0, 0.1);
    assert!(r.world.sent.iter().all(|(_, a)| a.what != "combat acting"));
    r.auto.meta_state("Hunt");
    r.auto.meta_option(&mut r.world, C, true).unwrap();
    assert_eq!(feature(&r, C).resting, None);
    assert!(r
        .lines(LineKind::Note)
        .contains(&"Auto-Combat works again for the meta's state Hunt.".to_owned()));
}

#[test]
fn a_free_feature_the_meta_switches_on_goes_off_with_the_meta() {
    let mut r = rig();
    r.auto.set_meta(&mut r.world, "Hunt", true).unwrap();
    r.auto.meta_option(&mut r.world, L, true).unwrap();
    assert!(r.auto.is_on(L));
    let st = feature(&r, L);
    assert!(st.by_meta);
    r.auto.meta_option(&mut r.world, L, false).unwrap();
    assert!(feature(&r, L).resting.is_some());
    r.auto.set_meta(&mut r.world, "Hunt", false).unwrap();
    assert!(!r.auto.is_on(L));
    assert_eq!(feature(&r, L).resting, None);
}

#[test]
fn stop_all_turns_the_meta_off_with_the_rest() {
    let mut r = rig();
    r.auto.set_meta(&mut r.world, "Hunt", true).unwrap();
    r.on(C).unwrap();
    r.auto.meta_option(&mut r.world, C, false).unwrap();
    r.auto.stop_all(&mut r.world);
    assert!(r.auto.meta().is_none());
    assert!(!r.auto.any_on());
    assert_eq!(feature(&r, C).resting, None);
    assert!(r
        .lines(LineKind::Note)
        .contains(&"The meta Hunt was turned off with the rest.".to_owned()));
}

#[test]
fn the_metas_route_takes_the_place_of_hunting_an_area() {
    let mut r = rig();
    r.add(
        TestActivity::new("route", Priority::Travel, Some(BotFeature::CombatRoute)),
        None,
        None,
    );
    r.add(
        TestActivity::new("roam", Priority::Travel, Some(BotFeature::CombatRoam)),
        None,
        None,
    );
    r.on(BotFeature::CombatRoam).unwrap();
    r.auto.set_meta(&mut r.world, "Hunt", true).unwrap();
    assert!(r.auto.is_on(BotFeature::CombatRoam));
    r.auto
        .meta_route(&mut r.world, Some("Colier Loop"))
        .unwrap();
    assert!(r.auto.is_on(BotFeature::CombatRoute));
    assert!(!r.auto.is_on(BotFeature::CombatRoam));
    // EnableNav off rests the meta's route.
    r.auto
        .meta_option(&mut r.world, BotFeature::CombatRoute, false)
        .unwrap();
    assert!(feature(&r, BotFeature::CombatRoute).resting.is_some());
    r.auto.set_meta(&mut r.world, "Hunt", false).unwrap();
    assert!(!r.auto.is_on(BotFeature::CombatRoute));
}

/// `EnableNav` is RynthAi's one navigation switch: it rests and wakes whatever moves the
/// character, and before a route is chosen it turns Hunting a route on and never Follow.
#[test]
fn enable_nav_rests_and_wakes_what_moves_the_character_and_starts_no_follow() {
    let (route, follow) = (BotFeature::CombatRoute, BotFeature::Follow);
    let mut r = rig();
    for (name, f) in [("route", route), ("follow", follow)] {
        r.add(
            TestActivity::new(name, Priority::Travel, Some(f)),
            None,
            None,
        );
    }
    r.auto.set_meta(&mut r.world, "Hunt", true).unwrap();
    r.auto.meta_option(&mut r.world, route, true).unwrap();
    assert!(r.auto.is_on(route) && !r.auto.is_on(follow));
    r.on(follow).unwrap();
    r.auto.meta_option(&mut r.world, route, false).unwrap();
    assert!(feature(&r, route).resting.is_some() && feature(&r, follow).resting.is_some());
    r.auto.meta_option(&mut r.world, route, true).unwrap();
    assert!(feature(&r, route).resting.is_none() && feature(&r, follow).resting.is_none());
    // With Follow alone on, navigation is on: no route is turned on beside it.
    r.auto.set_feature(&mut r.world, route, false).unwrap();
    r.auto.meta_option(&mut r.world, route, true).unwrap();
    assert!(!r.auto.is_on(route) && r.auto.is_on(follow));
}

#[test]
fn the_metas_chain_shows_its_strictest_gate() {
    let mut r = rig();
    r.world.set_policy(&[(H, BotRule::Attended)], &[]);
    r.tick();
    assert_eq!(r.auto.status().meta_gate, GateKind::AtTheKeyboard);
    assert_eq!(r.auto.chain_gate(B), GateKind::Allowed);
}

#[test]
fn a_metas_option_leaves_a_feature_a_plugin_holds_to_it() {
    let mut r = rig();
    r.auto
        .take(&r.world, "network.dereth.looter", "Looter", L)
        .expect("taken");
    r.auto.set_meta(&mut r.world, "Hunt", true).unwrap();
    assert_eq!(
        r.auto.meta_option(&mut r.world, L, true).unwrap_err(),
        "Auto-Loot is run by Looter now."
    );
    assert!(!r.auto.is_on(L), "the plugin goes on looting alone");
    assert!(r.lines(LineKind::Refusal).contains(
        &"the meta asked to turn Auto-Loot on. Auto-Loot is run by Looter now.".to_owned()
    ));
    // One a plugin turned on stays on: the meta's line can't rest it.
    r.auto
        .switch_by(&mut r.world, "network.dereth.buffer", "Buffer", B, true)
        .expect("on");
    r.auto.meta_option(&mut r.world, B, true).unwrap();
    assert_eq!(
        r.auto.meta_option(&mut r.world, B, false).unwrap_err(),
        "Auto-Buff was turned on by Buffer."
    );
    assert!(r.auto.is_on(B));
}
