//! DreamWeave's own switch for automation: asked once in the world while RynthSuite is enabled,
//! obeyed like a policy the server published, and undone when the server allows it again.

use super::*;
use pyreal_client_contract::UiRequest;
use pyreal_client_model::server_feed::rynth;
use pyreal_plugin_api::{BotFeature, GateContext, PolicyOrigin, PolicySource, WorldPolicy};

const ME: u32 = 0x5000_0001;

/// The character in the world, on DreamWeave or another server.
fn enter(h: &mut Harness, dreamweave: bool) {
    h.world = World::new();
    h.world.server_feed.dreamweave = dreamweave;
    h.world.player = Some(ObjectId(ME));
    h.view.player = Some(ME);
    h.view.name = Some("Mira".into());
    h.view.health = (50, 100);
    h.frame();
}

/// How many times the last frame asked the server.
fn asks(h: &Harness) -> usize {
    h.requests
        .iter()
        .filter(|(r, _)| matches!(r, UiRequest::DreamWeaveMessage(m) if *m == rynth::subscribe()))
        .count()
}

#[test]
fn the_switch_is_asked_once_each_time_in_the_world_and_only_on_dreamweave_with_rynthsuite_on() {
    let mut h = Harness::new(Vec::new());
    enter(&mut h, false);
    assert_eq!(asks(&h), 0, "another server");
    // RynthSuite turned off asks nothing, and turned on in the world asks then.
    let mut h = Harness::new(Vec::new());
    h.host.set_automations_allowed(false);
    enter(&mut h, true);
    assert_eq!(asks(&h), 0);
    h.host.set_automations_allowed(true);
    h.frame();
    assert_eq!(asks(&h), 1);
    h.frame();
    assert_eq!(asks(&h), 0, "once");
    // Not in portal space, and again after the character leaves and comes back.
    let mut h = Harness::new(Vec::new());
    h.session.portal_space = true;
    enter(&mut h, true);
    assert_eq!(asks(&h), 0);
    h.session.portal_space = false;
    h.frame();
    assert_eq!(asks(&h), 1);
    h.world = World::new();
    h.world.server_feed.dreamweave = true;
    h.view.player = None;
    h.frame();
    assert_eq!(asks(&h), 0);
    enter(&mut h, true);
    assert_eq!(asks(&h), 1);
}

#[test]
fn automation_is_held_while_the_server_says_it_is_not_allowed() {
    let ctx = GateContext::default();
    let mut h = Harness::new(Vec::new());
    let listed = PolicyOrigin::new(PolicySource::WorldList, None, Some(1));
    h.host
        .set_world_policy_from(WorldPolicy::unpublished(), listed.clone());
    enter(&mut h, true);
    // No answer means allowed.
    assert!(!h.host.server_switch_off());
    assert!(h.host.gate(BotFeature::Combat, None, &ctx).is_allowed());
    assert!(h.world.server_feed.rynth.receive(&[1, 0, 0, 0, 0, 0, 0, 0]));
    h.frame();
    assert!(h.host.server_switch_off());
    let gate = h.host.gate(BotFeature::Combat, None, &ctx);
    assert!(gate.is_refused());
    assert_eq!(h.host.policy_origin().source, PolicySource::Server);
    assert_eq!(
        h.host.policy().notes.as_deref(),
        Some("DreamWeave has automation switched off.")
    );
    // A policy that comes meanwhile waits behind the switch.
    let mut denying = WorldPolicy::unpublished();
    denying.published = true;
    denying.bots.default = pyreal_plugin_api::BotRule::Deny;
    h.host
        .set_world_policy_from(denying.clone(), listed.clone());
    assert_eq!(h.host.policy_origin().source, PolicySource::Server);
    // The next character of the session starts held: the server's word is the session's.
    enter(&mut h, true);
    assert!(h.host.server_switch_off(), "nothing said yet, still held");
    // Allowed again: what the sources gave is back in force.
    assert!(h.world.server_feed.rynth.receive(&[1, 0, 0, 0, 1, 0, 0, 0]));
    h.frame();
    assert!(!h.host.server_switch_off());
    assert_eq!(h.host.policy_origin(), &listed);
    assert_eq!(h.host.policy(), &denying);
}

#[test]
fn another_server_s_word_is_not_obeyed_and_a_new_session_forgets_the_switch() {
    let ctx = GateContext::default();
    let mut h = Harness::new(Vec::new());
    enter(&mut h, false);
    assert!(h.world.server_feed.rynth.receive(&[1, 0, 0, 0, 0, 0, 0, 0]));
    h.frame();
    assert!(!h.host.server_switch_off());
    assert!(h.host.gate(BotFeature::Combat, None, &ctx).is_allowed());
    enter(&mut h, true);
    assert!(h.world.server_feed.rynth.receive(&[1, 0, 0, 0, 0, 0, 0, 0]));
    h.frame();
    assert!(h.host.server_switch_off());
    h.host.forget_world_policy();
    assert!(!h.host.server_switch_off());
    assert_eq!(h.host.policy_origin(), &PolicyOrigin::unpublished());
    assert!(h.host.gate(BotFeature::Combat, None, &ctx).is_allowed());
    // The new session's world has said nothing yet.
    enter(&mut h, true);
    assert!(!h.host.server_switch_off());
}
