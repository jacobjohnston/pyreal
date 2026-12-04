//! What a switch keeps on, and the meta's switch: the chain Meta, Auto-Combat, Auto-Heal and
//! Auto-Buff, locks, putting back, rests and the strictest gate.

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
fn combat_turns_on_heal_and_buff_in_one_line_and_locks_them() {
    let mut r = rig();
    r.on(C).unwrap();
    assert!(r.auto.is_on(H) && r.auto.is_on(B));
    assert!(r
        .lines(LineKind::Note)
        .contains(&"Auto-Combat was turned on, with Auto-Heal and Auto-Buff.".to_owned()));
    assert_eq!(feature(&r, H).kept_for.as_deref(), Some("Auto-Combat"));
    assert_eq!(feature(&r, B).kept_for.as_deref(), Some("Auto-Combat"));
    assert_eq!(feature(&r, C).kept_for, None);
    let e = r.auto.set_feature(&mut r.world, H, false).unwrap_err();
    assert_eq!(e, "Auto-Combat keeps this on. Turn Auto-Combat off first.");
    assert!(r.auto.is_on(H));
}

#[test]
fn turning_combat_off_puts_back_only_what_it_turned_on() {
    let mut r = rig();
    r.on(H).unwrap();
    r.on(C).unwrap();
    assert!(r
        .lines(LineKind::Note)
        .contains(&"Auto-Combat was turned on, with Auto-Buff.".to_owned()));
    r.auto.set_feature(&mut r.world, C, false).unwrap();
    assert!(r.auto.is_on(H), "the player's own Auto-Heal stays on");
    assert!(!r.auto.is_on(B));
    assert_eq!(feature(&r, H).kept_for, None);
    assert!(r
        .lines(LineKind::Note)
        .contains(&"Auto-Combat was turned off, with Auto-Buff.".to_owned()));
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
fn the_meta_keeps_the_chain_on_and_turning_it_off_restores_what_was() {
    let mut r = rig();
    r.on(B).unwrap();
    r.auto
        .set_meta(&mut r.world, "Colier Mines Hunt", true)
        .unwrap();
    assert!(r.lines(LineKind::Note).contains(
        &"The meta Colier Mines Hunt was turned on, with Auto-Combat and Auto-Heal.".to_owned()
    ));
    assert_eq!(feature(&r, C).kept_for.as_deref(), Some("the meta"));
    assert_eq!(feature(&r, H).kept_for.as_deref(), Some("Auto-Combat"));
    assert_eq!(
        r.auto.set_feature(&mut r.world, C, false).unwrap_err(),
        "The meta keeps this on. Turn the meta off first."
    );
    assert_eq!(
        r.auto.status().meta.map(|m| m.name).as_deref(),
        Some("Colier Mines Hunt")
    );
    r.auto
        .set_meta(&mut r.world, "Colier Mines Hunt", false)
        .unwrap();
    assert!(r.auto.is_on(B), "the player's Auto-Buff stays on");
    assert!(!r.auto.is_on(C) && !r.auto.is_on(H));
    assert!(r.lines(LineKind::Note).contains(
        &"The meta Colier Mines Hunt was turned off, with Auto-Combat and Auto-Heal.".to_owned()
    ));
}

#[test]
fn a_metas_option_lines_rest_features_and_heal_never_rests() {
    let mut r = rig();
    r.auto.set_meta(&mut r.world, "Hunt", true).unwrap();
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
    assert!(st.by_meta && st.kept_for.is_none());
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
fn the_meta_chooses_the_route_and_hunting_an_area_waits() {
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
    assert!(!r.auto.is_on(BotFeature::CombatRoam));
    assert_eq!(
        r.on(BotFeature::CombatRoam).unwrap_err(),
        "The meta chooses where to hunt."
    );
    r.auto
        .meta_route(&mut r.world, Some("Colier Loop"))
        .unwrap();
    assert!(r.auto.is_on(BotFeature::CombatRoute));
    assert_eq!(
        feature(&r, BotFeature::CombatRoute).kept_for.as_deref(),
        Some("the meta")
    );
    // EnableNav off rests the meta's route.
    r.auto
        .meta_option(&mut r.world, BotFeature::Follow, false)
        .unwrap();
    assert!(feature(&r, BotFeature::CombatRoute).resting.is_some());
    r.auto.set_meta(&mut r.world, "Hunt", false).unwrap();
    assert!(!r.auto.is_on(BotFeature::CombatRoute));
}

#[test]
fn the_metas_chain_shows_its_strictest_gate() {
    let mut r = rig();
    r.world.set_policy(&[(B, BotRule::Attended)], &[]);
    r.tick();
    assert_eq!(r.auto.status().meta_gate, GateKind::AtTheKeyboard);
    assert_eq!(r.auto.chain_gate(H), GateKind::Allowed);
}
