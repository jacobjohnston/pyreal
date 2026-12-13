//! The policy gate: refusing, allowing and switching to At the keyboard mid-run.

use pyreal_plugin_api::{AutoDomain, BotFeature, BotRule, DomainRule};

use super::{action, Rig, TestActivity};
use crate::{
    ActionKind, ActivityState, Answer, GateKind, Held, InputKind, LineKind, Phase, Priority,
};

fn combat(r: &mut Rig) -> super::Shared {
    r.add(
        TestActivity::new("combat", Priority::Combat, Some(BotFeature::Combat)),
        Some("a drudge is near"),
        Some(action(ActionKind::Attack, "attacking the drudge")),
    )
}

fn buff(r: &mut Rig) -> super::Shared {
    r.add(
        TestActivity::new("buff", Priority::Buffs, Some(BotFeature::SelfBuff)),
        Some("Strength Self runs out soon"),
        Some(action(ActionKind::Cast, "casting Strength Self")),
    )
}

#[test]
fn a_feature_the_server_refuses_cannot_be_turned_on_and_stays_refused() {
    let mut r = Rig::new();
    combat(&mut r);
    r.world
        .set_policy(&[(BotFeature::Combat, BotRule::Deny)], &[]);
    let e = r.on(BotFeature::Combat).unwrap_err();
    assert_eq!(e, "This server does not allow Auto-Combat.");
    assert!(!r.auto.is_on(BotFeature::Combat));
    assert_eq!(r.state("combat"), ActivityState::Refused(e.clone()));
    r.run(3.0, 0.1);
    assert!(r.world.sent.is_empty());
    assert_eq!(r.state("combat"), ActivityState::Refused(e));
    assert_eq!(
        r.lines(LineKind::Refusal),
        ["Auto-Combat was not turned on. This server does not allow Auto-Combat."]
    );
    assert_eq!(r.auto.phase(), Phase::Off);
}

#[test]
fn a_feature_needing_a_denied_domain_is_refused_with_the_domains_sentence() {
    let mut r = Rig::new();
    combat(&mut r);
    r.world
        .set_policy(&[], &[(AutoDomain::Combat, DomainRule::Deny)]);
    assert_eq!(
        r.on(BotFeature::Combat).unwrap_err(),
        "This server does not allow automated fighting."
    );
}

#[test]
fn a_feature_refused_mid_run_stops_at_once_and_says_so() {
    let mut r = Rig::new();
    // Fighting outside Auto-Combat's chain, which would stop with Auto-Buff.
    r.add(
        TestActivity::new("combat", Priority::Combat, Some(BotFeature::Follow)),
        Some("a drudge is near"),
        Some(action(ActionKind::Attack, "attacking the drudge")),
    );
    buff(&mut r);
    r.on(BotFeature::Follow).unwrap();
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    r.world.answer_last(Ok(()));
    r.after(1.0);
    assert_eq!(r.auto.current(), Some("buff"));
    // Auto-Buff is in flight; the server now refuses it.
    r.world
        .set_policy(&[(BotFeature::SelfBuff, BotRule::Deny)], &[]);
    let halts = r.world.count("halt");
    r.after(0.1);
    let said = "This server no longer allows Auto-Buff. It has stopped.";
    assert_eq!(r.world.told, [said]);
    assert!(r.lines(LineKind::Refusal).contains(&said.to_owned()));
    assert!(!r.auto.is_on(BotFeature::SelfBuff));
    assert!(matches!(r.state("buff"), ActivityState::Refused(_)));
    assert_eq!(r.world.count("halt"), halts + 1, "its casting stopped");
    // Its action is forgotten and combat takes the turn at once.
    assert_eq!(r.auto.current(), Some("combat"));
    assert_eq!(r.world.sent.last().unwrap().1.what, "attacking the drudge");
    r.after(1.0);
    assert_eq!(r.auto.phase(), Phase::Running);
}

#[test]
fn a_refused_feature_returns_to_idle_when_the_policy_allows_it_again_but_stays_off() {
    let mut r = Rig::new();
    buff(&mut r);
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    r.world
        .set_policy(&[(BotFeature::SelfBuff, BotRule::Deny)], &[]);
    r.after(0.1);
    assert!(matches!(r.state("buff"), ActivityState::Refused(_)));
    let sent = r.world.sent.len();
    r.world.set_policy(&[], &[]);
    r.after(0.1);
    assert_eq!(r.state("buff"), ActivityState::Idle);
    assert!(
        !r.auto.is_on(BotFeature::SelfBuff),
        "the player turns it on again"
    );
    r.run(2.0, 0.1);
    assert_eq!(r.world.sent.len(), sent);
    r.on(BotFeature::SelfBuff).unwrap();
    r.after(0.1);
    assert_eq!(r.world.sent.len(), sent + 1);
}

#[test]
fn an_attended_feature_waits_when_the_player_is_away_and_resumes_on_input() {
    let mut r = Rig::new();
    let c = combat(&mut r);
    // Auto-Combat's chain kept to the keyboard, so all it keeps on waits too.
    r.world.set_policy(
        &[
            (BotFeature::Combat, BotRule::Attended),
            (BotFeature::Vitals, BotRule::Attended),
            (BotFeature::SelfBuff, BotRule::Attended),
        ],
        &[],
    );
    r.world.policy.bots.attended_minutes = 10;
    r.on(BotFeature::Combat).unwrap();
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    assert_eq!(r.world.sent.len(), 1);
    r.world.answer_last(Ok(()));
    // Nine and a half minutes without input: still attended.
    r.after(570.0);
    assert!(!r.auto.status().feature(BotFeature::Combat).unwrap().away);
    c.borrow_mut().repeat = Some(action(ActionKind::Attack, "attacking again"));
    r.world.answer_last(Ok(()));
    // Past ten minutes.
    r.after(31.0);
    let st = r.auto.status();
    assert!(st.feature(BotFeature::Combat).unwrap().away);
    assert_eq!(st.held, Some(Held::Away));
    assert_eq!(
        st.line,
        "Paused until you are back at the keyboard. This server allows Auto-Buff, Auto-Heal and Auto-Combat only while you are at the keyboard."
    );
    assert!(r.lines(LineKind::Stop).contains(
        &"Auto-Combat waits until you are back at the keyboard. This server allows it only while you are at the keyboard, and you have been away for 10 minutes.".to_owned()
    ));
    r.world.outstanding.clear();
    let sent = r.world.sent.len();
    r.run(5.0, 0.5);
    assert_eq!(r.world.sent.len(), sent, "nothing while away");
    r.auto.note_input(InputKind::Other);
    r.after(0.1);
    assert!(!r.auto.status().feature(BotFeature::Combat).unwrap().away);
    assert_eq!(r.auto.status().held, None);
    assert!(r.lines(LineKind::Note).contains(
        &"Auto-Buff, Auto-Heal and Auto-Combat resumed because you are back at the keyboard."
            .to_owned()
    ));
    assert_eq!(r.world.sent.len(), sent + 1);
}

#[test]
fn an_attended_feature_waits_alone_while_allowed_ones_go_on() {
    let mut r = Rig::new();
    combat(&mut r);
    let b = buff(&mut r);
    b.borrow_mut().want = None;
    r.world
        .set_policy(&[(BotFeature::Combat, BotRule::Attended)], &[]);
    r.world.policy.bots.attended_minutes = 1;
    r.on(BotFeature::Combat).unwrap();
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    r.world.answer_last(Ok(()));
    r.after(61.0);
    assert!(r.auto.status().feature(BotFeature::Combat).unwrap().away);
    b.borrow_mut().want = Some("Strength Self runs out soon".into());
    r.after(1.0);
    assert_eq!(r.auto.current(), Some("buff"));
    assert_eq!(r.world.sent.last().unwrap().1.what, "casting Strength Self");
    assert_eq!(r.state("combat"), ActivityState::Idle);
}

#[test]
fn a_policy_that_makes_a_feature_attended_mid_run_holds_it_once_the_player_is_away() {
    let mut r = Rig::new();
    combat(&mut r);
    r.on(BotFeature::Combat).unwrap();
    r.tick();
    assert_eq!(
        r.auto.status().feature(BotFeature::Combat).unwrap().gate,
        GateKind::Allowed
    );
    r.world.answer_last(Ok(()));
    // Twenty minutes in, the policy changes to attended with 10 minutes: the player is away.
    r.run(1200.0, 5.0);
    r.world.outstanding.clear();
    r.world
        .set_policy(&[(BotFeature::Combat, BotRule::Attended)], &[]);
    r.after(0.1);
    let f = r
        .auto
        .status()
        .feature(BotFeature::Combat)
        .cloned()
        .unwrap();
    assert_eq!(f.gate, GateKind::AtTheKeyboard);
    assert_eq!(
        f.sentence.as_deref(),
        Some("This server allows Auto-Combat only while you are at the keyboard.")
    );
    assert!(f.away);
    assert!(f.on, "it waits, still on");
}

#[test]
fn turning_player_killer_stops_features_a_server_refuses_to_player_killers() {
    let mut r = Rig::new();
    buff(&mut r);
    r.world.set_policy(&[], &[]);
    r.world.policy.pk_automation = false;
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    assert_eq!(r.world.sent.len(), 1);
    r.world.obs.player_killer = true;
    r.after(0.1);
    assert!(!r.auto.is_on(BotFeature::SelfBuff));
    assert_eq!(
        r.world.told,
        [
            "This server does not allow automation while your character is a player killer. Auto-Buff has stopped.",
            "This server does not allow automation while your character is a player killer. Auto-Heal has stopped."
        ]
    );
    r.world.obs.player_killer = false;
    r.after(0.1);
    assert_eq!(r.state("buff"), ActivityState::Idle);
}

#[test]
fn a_player_killer_cannot_turn_on_a_feature_the_server_refuses_to_player_killers() {
    let mut r = Rig::new();
    buff(&mut r);
    r.world.set_policy(&[], &[]);
    r.world.policy.pk_automation = false;
    r.world.obs.player_killer = true;
    r.tick();
    assert_eq!(
        r.on(BotFeature::SelfBuff).unwrap_err(),
        "This server does not allow automation while your character is a player killer."
    );
    assert!(r.world.told.is_empty(), "the window says it, not the chat");
}

#[test]
fn an_action_in_a_denied_domain_is_refused_and_the_activity_hears_why() {
    let mut r = Rig::new();
    let b = buff(&mut r);
    // Auto-Buff's domains are allowed, the chat line it tries is not.
    r.world
        .set_policy(&[], &[(AutoDomain::Social, DomainRule::Deny)]);
    b.borrow_mut().repeat = Some(crate::Action::say("Buffing now", "saying it is buffing"));
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    assert!(r.world.sent.is_empty());
    assert_eq!(
        b.borrow().answers,
        [Answer::Refused(
            "This server does not allow automated chat.".into()
        )]
    );
    assert_eq!(
        r.lines(LineKind::Refusal),
        ["buff: saying it is buffing was refused. This server does not allow automated chat."]
    );
}

#[test]
fn the_servers_session_limit_ends_the_run_cleanly() {
    let mut r = Rig::new();
    buff(&mut r);
    r.world.set_policy(&[], &[]);
    r.world.policy.bots.max_session_hours = 2;
    r.on(BotFeature::SelfBuff).unwrap();
    r.tick();
    r.world.answer_last(Ok(()));
    r.run(7190.0, 10.0);
    assert!(r.auto.is_on(BotFeature::SelfBuff));
    r.after(10.0);
    let said = "Automation stopped because this server allows it for at most 2 hours at a time.";
    assert_eq!(r.auto.phase(), Phase::Stopped(said.into()));
    assert!(r.world.told.contains(&said.to_owned()));
    assert_eq!(r.world.count("peace"), 1);
    // Turning it on again starts a new run.
    assert!(r.on(BotFeature::SelfBuff).is_ok());
}

#[test]
fn every_feature_reads_the_gate_in_the_status() {
    let mut r = Rig::new();
    r.world.set_policy(
        &[
            (BotFeature::Combat, BotRule::Attended),
            (BotFeature::VendorTrip, BotRule::Deny),
        ],
        &[],
    );
    r.tick();
    let st = r.auto.status();
    assert_eq!(st.features.len(), BotFeature::ALL.len());
    for f in &st.features {
        let want = match f.feature {
            BotFeature::Combat | BotFeature::CombatRoute | BotFeature::CombatRoam => {
                GateKind::AtTheKeyboard
            }
            // Hunting while away runs with nobody at the keyboard: Auto-Combat kept to it, with
            // no rule of its own, refuses it.
            BotFeature::CombatUnattended | BotFeature::VendorTrip => GateKind::NotAllowed,
            _ => GateKind::Allowed,
        };
        assert_eq!(f.gate, want, "{:?}", f.feature);
        assert_eq!(
            f.sentence.is_some(),
            want != GateKind::Allowed,
            "{:?}",
            f.feature
        );
    }
}
