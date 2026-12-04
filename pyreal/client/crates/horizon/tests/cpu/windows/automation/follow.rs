//! Follow and Assist's row, fed by the sample engine's own status: who it follows and what it is
//! doing, waiting for a leader out of reach, what it can't do, the server's rules, and the plugin
//! that runs it.

use pyreal_automation::follow::sample::FollowSample;
use pyreal_automation::{FollowSettings, MateBuff};
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::automation::{FeatureView, RunState, Tab};
use pyreal_plugin_api::{BotFeature, BotRule};

use pyreal_client_contract::UiRequest;
use pyreal_horizon::ui::panels::automation::HELD_TIP;

use super::{breaks_text_rules, chip, click, hover, in_world, opened, ruled, texts};
use crate::Harness;

const DESCRIPTION: &str = "Follows a leader and helps with heals and buffs.";

/// The row and the run as the shell hands them over, with `holder` for the plugin's line.
fn showing(s: &FollowSample, state: &GameState, holder: Option<&str>) -> Harness {
    let status = s.status();
    let f = status.feature(BotFeature::Follow).expect("the row");
    let mut h = opened(state, Tab::PlayAssistance);
    let v = &mut h.ui.windows.automation.view;
    v.features.insert(
        BotFeature::Follow,
        FeatureView {
            on: f.on,
            doing: f.report.doing.clone(),
            warning: f.report.warning,
            detail: f.report.settings.clone(),
            problem: f.report.problem.clone(),
            supplies: f.report.supplies.clone(),
            notes: f.report.notes.clone(),
            holder: holder.map(str::to_owned),
            held: holder.is_some(),
            toggles: Vec::new(),
            kept_for: f.kept_for.clone(),
            resting: f.resting.clone(),
        },
    );
    v.run = if f.on {
        RunState::Running
    } else {
        RunState::Off
    };
    h.frame(state);
    h.frame(state);
    h
}

/// Hamar 20 metres off with Strength Other on him, so it only follows.
fn sample() -> FollowSample {
    let mut s = FollowSample::new(
        FollowSettings {
            buffs: vec!["Strength Other".into()],
            ..FollowSettings::default()
        },
        20.0,
    );
    s.party.mates[0].buffs = Some(vec![MateBuff {
        category: 1,
        difficulty: 300,
        left: Some(std::time::Duration::from_secs(1800)),
    }]);
    s
}

/// The lines under row `name`'s name this frame.
fn row(h: &Harness, name: &str) -> Vec<String> {
    h.ui.windows
        .automation
        .row_lines
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, l)| l.clone())
        .unwrap_or_default()
}

fn has(t: &[String], want: &str) {
    assert!(t.iter().any(|l| l == want), "{want} in {t:#?}");
}

fn all_follow_the_rules(t: &[String]) {
    for l in t {
        assert!(breaks_text_rules(l).is_none(), "{l}");
    }
}

#[test]
fn the_follow_row_says_who_it_follows_and_what_it_is_doing() {
    let mut s = sample();
    s.after(0.0);
    let t = texts(&showing(&s, &in_world(), None));
    has(
        &t,
        "Follows the fellowship's leader, or your character that leads, within 3 metres. Heals under 60 percent and buffs.",
    );
    has(&t, "Following Hamar, 20 metres behind.");
    // A world that publishes no rules: the row reads Unknown and still runs.
    let mut h = showing(&s, &in_world(), None);
    assert_eq!(chip(&mut h, &in_world(), BotFeature::Follow), "Unknown");
    assert!(
        !t.iter().any(|l| l == DESCRIPTION),
        "the settings take its place"
    );
    all_follow_the_rules(&t);
    // Caught up, and Hamar hurt: it heals him.
    s.sample.serve();
    s.party.mates[0].place.as_mut().expect("a place").y = 98.0;
    s.party.mates[0].vitals.as_mut().expect("vitals").health = (100, 400);
    s.after(1.0);
    let t = texts(&showing(&s, &in_world(), None));
    has(&t, "Casting Heal Other VII on Hamar.");
    all_follow_the_rules(&t);
    // Healed: next to him.
    s.sample.serve();
    s.party.mates[0].vitals.as_mut().expect("vitals").health = (400, 400);
    s.after(1.0);
    s.after(1.0);
    let t = texts(&showing(&s, &in_world(), None));
    has(&t, "Next to Hamar.");
}

#[test]
fn the_follow_row_says_it_waits_for_a_leader_out_of_reach_or_through_a_portal() {
    let mut s = sample();
    s.party.mates[0].place.as_mut().expect("a place").y = 96.0 + 150.0;
    s.after(0.0);
    let t = texts(&showing(&s, &in_world(), None));
    has(
        &t,
        "Hamar is 150 metres away, out of reach. Following waits for Hamar to come back.",
    );
    let mut s = sample();
    s.party.mates[0].place.as_mut().expect("a place").y = 98.0;
    s.after(0.0);
    s.party.mates[0].place.as_mut().expect("a place").cell = 0x2B11_0031;
    s.after(0.5);
    let t = texts(&showing(&s, &in_world(), None));
    has(
        &t,
        "Hamar went through a portal or recalled. Following waits for Hamar to come back in reach.",
    );
    s.party.mates.clear();
    s.after(1.0);
    let t = texts(&showing(&s, &in_world(), None));
    has(
        &t,
        "Looking for a leader. There is no fellowship leader and none of your other characters leads.",
    );
    all_follow_the_rules(&t);
}

#[test]
fn the_follow_row_lists_what_it_cannot_do_and_why() {
    let mut s = sample();
    s.party.mates[0].place.as_mut().expect("a place").y = 98.0;
    s.party.mates[0].vitals = None;
    s.party.mates[0].buffs = Some(Vec::new());
    s.sample.character.stance = pyreal_automation::Stance::Peace;
    s.sample.character.caster = None;
    s.after(0.0);
    let t = texts(&showing(&s, &in_world(), None));
    for want in [
        "Hamar's vitals are not known, so it is not healed. Heals need it in your fellowship or on one of your own clients.",
        "Follow and Assist needs a wand, staff or orb held to cast on the leader.",
    ] {
        has(&t, want);
        assert!(breaks_text_rules(want).is_none(), "{want}");
    }
}

#[test]
fn the_follow_row_at_the_keyboard_says_when_it_pauses_and_not_allowed_shows_none_of_its_lines() {
    let mut s = sample();
    s.after(0.0);
    let following = "Following Hamar, 20 metres behind.";
    let t = texts(&showing(
        &s,
        &ruled(&[(BotFeature::Follow, BotRule::Attended)]),
        None,
    ));
    has(&t, following);
    assert!(t
        .iter()
        .any(|l| l.contains("only while you are at the keyboard")));
    let attended = ruled(&[(BotFeature::Follow, BotRule::Attended)]);
    let mut h = showing(&s, &attended, None);
    assert_eq!(
        chip(&mut h, &attended, BotFeature::Follow),
        "At the keyboard"
    );
    let t = texts(&showing(
        &s,
        &ruled(&[(BotFeature::Follow, BotRule::Deny)]),
        None,
    ));
    assert!(!t.iter().any(|l| l == following));
    has(&t, DESCRIPTION);
    has(&t, "This server does not allow Follow and Assist.");
    // Off: its description and nothing running.
    let _ = s
        .sample
        .engine
        .set_feature(&mut s.sample.world, BotFeature::Follow, false);
    s.after(1.0);
    let h = showing(&s, &in_world(), None);
    has(&texts(&h), DESCRIPTION);
    assert!(h.ui.windows.automation.view.run == RunState::Off);
}

#[test]
fn the_follow_row_names_the_plugin_that_runs_it() {
    let mut s = sample();
    let _ = s
        .sample
        .engine
        .set_feature(&mut s.sample.world, BotFeature::Follow, false);
    s.after(1.0);
    let line = "The Follow plugin is running this. Following Leader.";
    let state = in_world();
    let mut h = showing(&s, &state, Some(line));
    let t = texts(&h);
    has(&t, line);
    // The plugin's line is the row's status in place of the description.
    assert_eq!(
        row(&h, "Follow and Assist"),
        [line],
        "{:?}",
        h.ui.windows.automation.row_lines
    );
    all_follow_the_rules(&t);
    // Its switch is held: the tip names the plugin and says when the switch comes back, and a click
    // asks nothing of the engine and says the same in chat.
    hover(&mut h, &state, "switch Follow and Assist");
    let t = texts(&h);
    has(&t, HELD_TIP);
    assert!(!t.iter().any(|l| l == "Click to turn it on."), "{t:#?}");
    all_follow_the_rules(&t);
    let asked = click(&mut h, &state, "switch Follow and Assist");
    assert!(
        h.ui.windows.automation.take_requests().is_empty(),
        "nothing asked"
    );
    let said: Vec<String> = asked
        .iter()
        .filter_map(|r| match r {
            UiRequest::DisplayChatText { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(said, [format!("{line} {HELD_TIP}")]);
    let t = texts(&showing(
        &s,
        &ruled(&[(BotFeature::Follow, BotRule::Deny)]),
        Some(line),
    ));
    assert!(
        !t.iter().any(|l| l == line),
        "a refused row names no plugin"
    );
}
