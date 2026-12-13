//! The automation status (`Py_AutomationStatus`) from the client: a world that agreed to it hears
//! which features run and whether the player is at the keyboard, on change and at most once every
//! 10 seconds; an ACE world, an Empyrean from before the message and a recorded retail session never
//! do, and keep the session.

use pyreal_client_contract::UiRequest;
use pyreal_client_model::Request;
use pyreal_client_net::client_session::SessionEvent;
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::Ask;
use pyreal_protocol::extensions::{ADVOCATE_OFFERS, AI_FELLOWS, AUTOMATION_STATUS};
use pyreal_testkit::plugins::PluginRun;
use pyreal_testkit::{Given, HeadlessClient, Player};

fn run_on(agreed: Option<&[&str]>) -> PluginRun {
    let mut run = PluginRun::new();
    run.scripted_world("Alba", Vec::new());
    if let Some(names) = agreed {
        run.server_says(&[SessionEvent::Extensions(
            names.iter().map(|n| (*n).to_owned()).collect(),
        )]);
    }
    run
}

fn switch(run: &mut PluginRun, f: BotFeature, on: bool) {
    run.host().ask_automation(Ask::Switch(f, on));
}

/// The statuses sent, each with the second it was first seen at.
fn watch(run: &mut PluginRun, secs: u32, at: &mut f64, seen: &mut Vec<(f64, Vec<String>)>) {
    for _ in 0..(secs * 10) {
        run.advance(0.1);
        *at += 0.1;
        let all = run.automation_statuses();
        for (_, f) in all.into_iter().skip(seen.len()) {
            seen.push((*at, f));
        }
    }
}

#[test]
fn a_world_that_agreed_hears_each_change_and_never_twice_in_ten_seconds() {
    let mut run = run_on(Some(&[AI_FELLOWS, AUTOMATION_STATUS]));
    let (mut at, mut seen) = (0.0, Vec::new());
    watch(&mut run, 2, &mut at, &mut seen);
    assert!(seen.is_empty(), "nothing runs, so nothing is said");
    switch(&mut run, BotFeature::SelfBuff, true);
    watch(&mut run, 1, &mut at, &mut seen);
    assert_eq!(
        run.automation_statuses(),
        // Auto-Heal comes with Auto-Buff.
        [(true, vec!["self_buff".to_owned(), "vitals".to_owned()])]
    );
    // Switches flicked inside a few seconds: only how they end up is told, once 10 s are up.
    for (f, on) in [
        (BotFeature::Loot, true),
        (BotFeature::Loot, false),
        (BotFeature::Vitals, true),
    ] {
        switch(&mut run, f, on);
        watch(&mut run, 1, &mut at, &mut seen);
    }
    watch(&mut run, 15, &mut at, &mut seen);
    switch(&mut run, BotFeature::SelfBuff, false);
    switch(&mut run, BotFeature::Vitals, false);
    watch(&mut run, 15, &mut at, &mut seen);
    let told: Vec<&Vec<String>> = seen.iter().map(|(_, f)| f).collect();
    assert_eq!(
        told,
        // Auto-Heal was already on with Auto-Buff, so turning it on again changes nothing to tell.
        [
            &vec!["self_buff".to_owned(), "vitals".to_owned()],
            &Vec::<String>::new(),
        ]
    );
    for w in seen.windows(2) {
        assert!(w[1].0 - w[0].0 >= 9.95, "two inside 10 s: {seen:?}");
    }
}

#[test]
fn an_ace_world_that_never_answered_the_handshake_never_hears_it() {
    let mut run = run_on(None);
    switch(&mut run, BotFeature::SelfBuff, true);
    run.advance(15.0);
    switch(&mut run, BotFeature::SelfBuff, false);
    run.advance(15.0);
    assert!(run.automation_statuses().is_empty());
    assert!(run
        .host()
        .automation()
        .expect("the engine runs all the same")
        .engine
        .log()
        .lines()
        .any(|l| l.text == "Auto-Buff was turned on, with Auto-Heal."));
}

#[test]
fn an_empyrean_that_answered_without_it_never_hears_it() {
    let mut run = run_on(Some(&[AI_FELLOWS, ADVOCATE_OFFERS]));
    switch(&mut run, BotFeature::Loot, true);
    run.advance(15.0);
    assert!(run.automation_statuses().is_empty());
}

#[test]
fn a_settings_reload_does_not_tell_the_world_again() {
    let mut run = run_on(Some(&[AUTOMATION_STATUS]));
    switch(&mut run, BotFeature::SelfBuff, true);
    run.advance(12.0);
    assert_eq!(run.automation_statuses().len(), 1);
    run.host().reload_automation();
    run.advance(15.0);
    assert_eq!(
        run.automation_statuses().len(),
        1,
        "the same features came back on: {:?}",
        run.automation_statuses()
    );
}

#[test]
fn a_recorded_retail_session_sends_none_and_stays_in_the_world() {
    let mut c = HeadlessClient::model();
    c.given(Given::EnteredWorld {
        session: "first-login-walk-jump",
        character: Some("+Aldis"),
    });
    let before = c.outbound().len();
    c.when(Player::ui(UiRequest::AutomationStatus {
        at_keyboard: true,
        features: vec!["self_buff".to_owned()],
    }));
    c.tick(30);
    assert!(
        !c.outbound()[before..]
            .iter()
            .any(|r| matches!(r, Request::AutomationStatus(_))),
        "a world that never agreed is never told"
    );
    assert!(c.snapshot().player.is_some(), "still in the world");
    // The same client once a world has agreed: the request goes out.
    c.interaction_mut()
        .set_extensions(vec![AUTOMATION_STATUS.to_owned()]);
    c.when(Player::ui(UiRequest::AutomationStatus {
        at_keyboard: true,
        features: vec!["self_buff".to_owned()],
    }));
    assert!(c
        .outbound()
        .iter()
        .any(|r| matches!(r, Request::AutomationStatus(m) if m.features == ["self_buff"])));
}
