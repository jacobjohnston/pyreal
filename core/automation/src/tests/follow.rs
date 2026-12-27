//! Follow and Assist over the sample character, a party the test sets and the fake clock:
//! following keeps in range, catches up, waits for a leader out of reach or through a portal and
//! yields to the player; assist heals and buffs the leader with what the character can cast; the
//! gate is asked on switching on and before each action; the row says what it is doing.

use std::time::Duration;

use pyreal_plugin_api::{
    AutoDomain, BotFeature, BotRule, DomainRule, PolicyOrigin, PolicySource, WorldPolicy,
};

use crate::follow::sample::{hamar, FollowSample, CELL, LEADER};
use crate::follow::{distance, leader, FollowSettings, Mate, MateBuff, Party};
use crate::{ActionKind, Body, Command, InputKind, LineKind, Place, Stance};

fn settings() -> FollowSettings {
    FollowSettings {
        assist: true,
        buffs: vec!["Strength Other".into()],
        take_portals: false,
        ..FollowSettings::default()
    }
}

/// The sample with Hamar `metres` north, assist buffing Strength Other only.
fn run(metres: f32) -> FollowSample {
    let mut s = FollowSample::new(settings(), metres);
    s.party.mates[0].buffs = Some(vec![MateBuff {
        category: 1,
        difficulty: 300,
        left: Some(Duration::from_secs(1800)),
    }]);
    s
}

/// Every action sent: its kind, its domain and what the log calls it.
fn sent(s: &FollowSample) -> Vec<(ActionKind, Option<AutoDomain>, String)> {
    s.sample
        .world
        .sent
        .iter()
        .map(|(_, a)| (a.kind, a.domain, a.what.clone()))
        .collect()
}

fn moves(s: &FollowSample) -> usize {
    sent(s)
        .iter()
        .filter(|(k, _, _)| *k == ActionKind::Move)
        .count()
}

fn last_command(s: &FollowSample) -> Command {
    match &s.sample.world.sent.last().expect("an action").1.body {
        Body::Command(c) => c.clone(),
        Body::Line(l) => panic!("a chat line {l}"),
    }
}

fn doing(s: &FollowSample) -> String {
    s.status()
        .feature(BotFeature::Follow)
        .and_then(|f| f.report.doing.clone())
        .unwrap_or_default()
}

fn notes(s: &FollowSample) -> Vec<String> {
    s.status()
        .feature(BotFeature::Follow)
        .map(|f| f.report.notes.clone())
        .unwrap_or_default()
}

/// Hamar moves to `metres` north of the character.
fn hamar_at(s: &mut FollowSample, metres: f32) {
    if let Some(p) = s.party.mates[0].place.as_mut() {
        p.y = 96.0 + metres;
    }
}

fn policy(rules: &[(BotFeature, BotRule)], domains: &[(AutoDomain, DomainRule)]) -> WorldPolicy {
    let mut p = WorldPolicy::published(domains.iter().copied().collect());
    p.default = DomainRule::Allow;
    p.pk_automation = true;
    for (f, r) in rules {
        p.bots.rules.insert(f.key().to_owned(), *r);
    }
    p
}

fn set_policy(s: &mut FollowSample, p: WorldPolicy) {
    s.sample.world.policy = p;
    s.sample.world.origin = PolicyOrigin::new(PolicySource::Server, None, Some(1));
}

#[test]
fn following_catches_up_with_the_leader_and_keeps_within_range() {
    let mut s = run(20.0);
    s.after(0.1);
    assert_eq!(
        sent(&s),
        [(
            ActionKind::Move,
            Some(AutoDomain::Nav),
            "following Hamar".into()
        )]
    );
    assert_eq!(
        last_command(&s),
        Command::Follow {
            object: LEADER,
            range: 3.0
        },
        "its object, in view, followed within the range"
    );
    assert_eq!(
        s.sample.world.sent[0].1.timeout,
        Duration::from_secs(600),
        "a follow runs until it is stopped"
    );
    assert_eq!(doing(&s), "Following Hamar, 20 meters behind.");
    // Arrived: within range, nothing more is sent.
    s.sample.serve();
    hamar_at(&mut s, 3.0);
    for _ in 0..20 {
        s.after(0.5);
    }
    assert_eq!(moves(&s), 1);
    assert_eq!(doing(&s), "Next to Hamar.");
    // Within the range and its 2 metres of slack, it stays put.
    hamar_at(&mut s, 4.9);
    s.after(0.5);
    assert_eq!(moves(&s), 1, "4.9 metres is inside 3 and its slack");
    // The leader walks on: it follows again.
    hamar_at(&mut s, 12.0);
    s.after(0.5);
    assert_eq!(moves(&s), 2);
    assert_eq!(doing(&s), "Following Hamar, 12 meters behind.");
}

fn halts(s: &FollowSample) -> usize {
    s.sample
        .world
        .calls
        .iter()
        .filter(|c| **c == "halt")
        .count()
}

/// Hamar at `(east, north)` metres from the character's start, the character `behind` metres
/// south of it.
fn both_at(s: &mut FollowSample, east: f32, north: f32, behind: f32) {
    if let Some(p) = s.party.mates[0].place.as_mut() {
        (p.x, p.y) = (96.0 + east, 96.0 + north);
    }
    s.sample.world.obs.position = Some(Place {
        cell: CELL,
        x: 96.0 + east,
        y: 96.0 + north - behind,
        z: 0.0,
    });
}

#[test]
fn a_leader_in_view_is_followed_by_one_follow_that_runs_while_it_moves_and_ends_once_it_stands() {
    let mut s = run(20.0);
    s.after(0.1);
    assert_eq!(moves(&s), 1);
    // The leader runs on, weaving from side to side, the follower some metres behind and at
    // times within the range and its slack: the one follow goes on, never stopped or sent again.
    for i in 0..40u8 {
        let t = f32::from(i);
        let east = if i % 8 < 4 { 6.0 } else { -6.0 };
        let behind = if i % 3 == 1 { 4.0 } else { 9.0 };
        both_at(&mut s, east, 20.0 + 2.0 * t, behind);
        s.after(0.5);
    }
    assert_eq!(moves(&s), 1, "one follow for the whole run");
    assert_eq!(halts(&s), 0, "never stopped while the leader moves");
    assert_eq!(doing(&s), "Following Hamar, 9 meters behind.");
    // The leader stands 4 metres ahead: the follow goes on a moment, then ends.
    both_at(&mut s, 0.0, 110.0, 4.0);
    s.after(0.5);
    s.after(1.0);
    assert_eq!(halts(&s), 0, "not yet: the leader may only be slowing");
    assert_eq!(doing(&s), "Next to Hamar.");
    s.after(1.0);
    assert_eq!(halts(&s), 1, "standing next to a leader that stands");
    assert_eq!(doing(&s), "Next to Hamar.");
    for _ in 0..10 {
        s.after(0.5);
    }
    assert_eq!(moves(&s), 1, "nothing more while it stands");
    // It moves off again: a new follow.
    hamar_at(&mut s, 125.0);
    s.after(0.5);
    assert_eq!(moves(&s), 2);
    assert!(matches!(last_command(&s), Command::Follow { .. }));
}

#[test]
fn a_follow_lets_go_of_a_leader_gone_out_of_view_for_its_place_and_follows_it_again_in_view() {
    let mut s = run(20.0);
    s.after(0.1);
    assert_eq!(moves(&s), 1);
    s.party.mates[0].in_view = false;
    hamar_at(&mut s, 30.0);
    s.after(0.5);
    assert_eq!(halts(&s), 1, "the follow is stopped");
    assert_eq!(moves(&s), 2);
    match last_command(&s) {
        Command::MoveTo { object, place, .. } => {
            assert_eq!(object, None);
            assert!((place.y - 126.0).abs() < 1e-3, "its place: {place:?}");
        }
        c => panic!("{c:?}"),
    }
    // Back in view: the move to its place gives way to a follow of the leader.
    s.party.mates[0].in_view = true;
    s.after(0.5);
    assert_eq!(halts(&s), 2);
    assert_eq!(moves(&s), 3);
    assert_eq!(
        last_command(&s),
        Command::Follow {
            object: LEADER,
            range: 3.0
        }
    );
}

#[test]
fn a_follow_that_gets_no_farther_is_led_around_by_a_planned_way() {
    let mut s = run(20.0);
    s.after(0.1);
    assert!(matches!(last_command(&s), Command::Follow { .. }));
    // The follower runs on for a while, then stands against a wall.
    both_at(&mut s, 0.0, 30.0, 12.0);
    s.after(1.0);
    for _ in 0..5 {
        s.after(1.0);
    }
    assert_eq!(moves(&s), 1, "not yet");
    s.after(1.0);
    assert_eq!((halts(&s), moves(&s)), (1, 2));
    let to = |s: &FollowSample| match last_command(s) {
        Command::Walk { to, .. } => to.y,
        c => panic!("{c:?}"),
    };
    assert!((to(&s) - 126.0).abs() < 1e-3);
    // The leader in view does not end it, nor does a few metres' walk of the leader's.
    both_at(&mut s, 0.0, 36.0, 18.0);
    s.after(1.0);
    assert_eq!(moves(&s), 2);
    // The leader goes on: the way around is planned to its new place.
    both_at(&mut s, 0.0, 50.0, 32.0);
    s.after(0.5);
    assert_eq!(moves(&s), 3);
    assert!((to(&s) - 146.0).abs() < 1e-3);
    // Well away from the wall, following takes over again.
    both_at(&mut s, 0.0, 65.0, 30.0);
    s.after(0.5);
    assert_eq!(moves(&s), 4);
    assert!(matches!(last_command(&s), Command::Follow { .. }));
}

#[test]
fn a_follow_stops_for_a_heal_on_the_leader_and_follows_again_at_once() {
    let mut s = run(20.0);
    s.after(0.1);
    assert_eq!(moves(&s), 1);
    // Hurt and within casting reach: the follow gives way to the heal.
    hamar_at(&mut s, 10.0);
    s.party.mates[0].vitals.as_mut().expect("vitals").health = (160, 400);
    s.after(0.1);
    assert_eq!(halts(&s), 1);
    assert_eq!(
        sent(&s).last().map(|(k, _, _)| *k),
        Some(ActionKind::Cast),
        "{:?}",
        sent(&s)
    );
    s.party.mates[0].vitals.as_mut().expect("vitals").health = (400, 400);
    s.sample.serve();
    s.after(0.1);
    assert_eq!(moves(&s), 2, "following goes on without a wait");
    assert!(matches!(last_command(&s), Command::Follow { .. }));
}

#[test]
fn a_paused_follow_is_stopped_and_follows_again_once_resumed() {
    let mut s = run(20.0);
    s.after(0.1);
    assert_eq!(moves(&s), 1);
    s.sample.engine.pause(&mut s.sample.world);
    assert_eq!(halts(&s), 1);
    for _ in 0..10 {
        s.after(0.5);
    }
    assert_eq!(moves(&s), 1, "nothing while paused");
    s.sample.engine.resume();
    s.after(0.1);
    assert_eq!(moves(&s), 2, "the halted follow is not waited on");
}

#[test]
fn a_leader_out_of_view_is_followed_to_where_its_client_says_it_is() {
    let mut s = run(40.0);
    s.party.mates[0].in_view = false;
    s.after(0.1);
    match last_command(&s) {
        Command::MoveTo { object, place, .. } => {
            assert_eq!(object, None, "no object to follow out of view");
            assert!((place.y - 136.0).abs() < 1e-3, "its place: {place:?}");
        }
        c => panic!("{c:?}"),
    }
}

#[test]
fn following_waits_for_a_leader_out_of_reach_and_goes_on_when_it_is_back() {
    let mut s = run(150.0);
    s.party.mates[0].in_view = false;
    s.after(0.1);
    assert_eq!(moves(&s), 0);
    assert_eq!(
        doing(&s),
        "Hamar is 150 meters away, out of reach. Following waits for Hamar to come back."
    );
    hamar_at(&mut s, 60.0);
    s.after(1.0);
    assert_eq!(moves(&s), 1, "back within the reach of 100 metres");
}

/// RynthAi's follow has no distance limit while the leader is in view.
#[test]
fn a_leader_in_view_is_followed_however_far_off_it_is() {
    let mut s = run(150.0);
    s.after(0.1);
    assert!(matches!(last_command(&s), Command::Follow { .. }));
    assert_eq!(doing(&s), "Following Hamar, 150 meters behind.");
}

/// One out of view with no word of its place is walked to where it was last seen, once, and then
/// waited for; back in view it is followed again.
#[test]
fn a_leader_lost_from_view_is_walked_to_where_it_was_last_seen_and_waited_for_there() {
    let mut s = FollowSample::new(
        FollowSettings {
            leader: Some("Hamar".into()),
            ..settings()
        },
        40.0,
    );
    s.after(0.1);
    // Neither a fellow nor in view any more: no longer among those about.
    let hamar = s.party.mates.clone();
    s.party.mates.clear();
    s.after(0.1);
    s.after(0.1);
    match last_command(&s) {
        Command::Walk { to, .. } => assert!((to.y - 136.0).abs() < 1e-3, "{to:?}"),
        c => panic!("{c:?}"),
    }
    assert_eq!(doing(&s), "Moving to the last known location of Hamar.");
    let n = moves(&s);
    s.sample.serve();
    s.after(5.0);
    s.after(5.0);
    assert_eq!(moves(&s), n, "there once");
    assert_eq!(doing(&s), "Waiting to hear where Hamar is.");
    s.party.mates = hamar;
    s.after(0.1);
    assert!(matches!(last_command(&s), Command::Follow { .. }));
}

#[test]
fn a_leader_that_goes_through_a_portal_is_waited_for_until_it_is_back_in_reach() {
    let mut s = run(2.0);
    s.after(0.5);
    assert_eq!(moves(&s), 0);
    // A landblock away in half a second: a portal or a recall.
    if let Some(p) = s.party.mates[0].place.as_mut() {
        p.cell = 0x2B11_0031;
    }
    s.party.mates[0].in_view = false;
    s.after(0.5);
    assert_eq!(moves(&s), 0, "no walking after a portal");
    assert_eq!(
        doing(&s),
        "Hamar entered a portal or recalled. Follow will resume when Hamar is within range."
    );
    for _ in 0..10 {
        s.after(1.0);
    }
    assert_eq!(moves(&s), 0);
    // Back through the portal, near again: following goes on.
    let buffs = s.party.mates[0].buffs.clone();
    s.party.mates[0] = Mate {
        buffs,
        ..hamar(96.0, 110.0, 400)
    };
    s.after(1.0);
    assert_eq!(moves(&s), 1);
}

#[test]
fn the_row_says_how_far_a_leader_out_of_reach_is_now() {
    let mut s = run(150.0);
    s.party.mates.clear();
    s.after(0.1);
    assert!(doing(&s).starts_with("Waiting for a fellowship leader"));
    s.party.mates = vec![hamar(96.0, 96.0 + 150.0, 400)];
    s.party.mates[0].in_view = false;
    for metres in [150.0, 140.0] {
        hamar_at(&mut s, metres);
        s.after(1.0);
        assert_eq!(
            doing(&s),
            format!("Hamar is {metres:.0} meters away, out of reach. Following waits for Hamar to come back.")
        );
    }
}

#[test]
fn a_dead_leader_gets_no_spells_and_is_buffed_again_once_back() {
    let mut s = run(2.0);
    s.party.mates[0].buffs = None;
    s.after(0.1);
    s.sample.serve();
    let casts = |s: &FollowSample| {
        sent(s)
            .iter()
            .filter(|(k, _, _)| *k == ActionKind::Cast)
            .count()
    };
    s.after(1.0);
    assert_eq!(casts(&s), 1, "buffed");
    s.party.mates[0].vitals.as_mut().expect("vitals").health = (0, 400);
    for _ in 0..10 {
        s.after(1.0);
        s.sample.serve();
    }
    assert_eq!(casts(&s), 1, "nothing lands on the dead");
    s.party.mates[0].vitals.as_mut().expect("vitals").health = (400, 400);
    s.after(1.0);
    assert_eq!(casts(&s), 2, "its death took the buff");
}

#[test]
fn a_leader_whose_client_goes_quiet_or_leaves_is_waited_for() {
    let mut s = run(20.0);
    s.party.mates[0].in_view = false;
    s.party.mates[0].quiet_for = Some(Duration::from_secs(15));
    s.after(0.1);
    assert_eq!(moves(&s), 0);
    assert_eq!(doing(&s), "Waiting to hear where Hamar is.");
    s.party.mates.clear();
    s.after(1.0);
    assert_eq!(
        doing(&s),
        "Waiting for a fellowship leader or one of your characters designated as leader on another local client."
    );
    let mut named = FollowSample::new(
        FollowSettings {
            leader: Some("Corwin".into()),
            ..settings()
        },
        10.0,
    );
    named.after(0.1);
    assert_eq!(
        doing(&named),
        "Searching for Corwin. No match was found among nearby players, fellowship members or your characters on other local clients."
    );
    assert_eq!(moves(&named), 0);
}

#[test]
fn the_players_own_movement_holds_following_and_an_interrupted_move_waits() {
    let mut s = run(20.0);
    s.sample.engine.note_input(InputKind::Movement);
    for _ in 0..5 {
        s.after(0.5);
    }
    assert_eq!(moves(&s), 0, "2.5 seconds after the player moved");
    s.after(1.0);
    assert_eq!(moves(&s), 1, "3 seconds after: following starts");
    // The player moves the character during the move: the host ends it `interrupted`.
    let id = s.sample.world.sent[0].0;
    s.sample.engine.note_input(InputKind::Movement);
    s.sample
        .world
        .obs
        .answers
        .push((id, Err("interrupted".into())));
    for _ in 0..5 {
        s.after(0.5);
    }
    assert_eq!(moves(&s), 1, "the player's movement comes first");
    s.after(1.5);
    assert_eq!(moves(&s), 2, "and following goes on once they let go");
}

#[test]
fn a_follow_the_server_cut_short_goes_on_within_a_second() {
    let mut s = run(20.0);
    s.after(0.5);
    assert_eq!(moves(&s), 1);
    // Combat going to peace ends the move: the player touched nothing.
    let cut = |s: &mut FollowSample| {
        let id = s.sample.world.sent.last().expect("a move").0;
        s.sample
            .world
            .obs
            .answers
            .push((id, Err("interrupted".into())));
    };
    cut(&mut s);
    for _ in 0..4 {
        s.after(0.25);
    }
    assert_eq!(moves(&s), 2, "no wait for a player who has not moved");
    // Cut again at once, it waits longer.
    cut(&mut s);
    for _ in 0..8 {
        s.after(0.25);
    }
    assert_eq!(moves(&s), 2);
    s.after(1.5);
    assert_eq!(moves(&s), 3);
}

#[test]
fn the_leader_is_the_one_named_else_the_fellowship_leader_else_the_local_one_that_leads() {
    let mate = |name: &str, local: bool, leads: bool, fl: bool| Mate {
        name: name.into(),
        local,
        leads,
        fellowship_leader: fl,
        fellow: fl,
        ..Mate::default()
    };
    let party = Party {
        mates: vec![
            mate("Zed", true, true, false),
            mate("Bren", true, true, false),
            mate("Ilsa", false, false, true),
            mate("Corwin", true, false, false),
        ],
    };
    let named = |n: &str| FollowSettings {
        leader: Some(n.into()),
        ..FollowSettings::default()
    };
    let who = |s: &FollowSettings, p: &Party| leader(p, s).map(|m| m.name.clone());
    assert_eq!(who(&named(" corwin "), &party).as_deref(), Some("Corwin"));
    assert_eq!(
        who(&FollowSettings::default(), &party).as_deref(),
        Some("Ilsa"),
        "the fellowship's leader first"
    );
    let mut no_fellowship = party.clone();
    no_fellowship.mates.retain(|m| !m.fellowship_leader);
    assert_eq!(
        who(&FollowSettings::default(), &no_fellowship).as_deref(),
        Some("Bren"),
        "else the first by name of the player's characters that lead"
    );
    no_fellowship.mates.retain(|m| !m.leads);
    assert_eq!(who(&FollowSettings::default(), &no_fellowship), None);
}

#[test]
fn four_of_the_players_characters_follow_the_one_that_leads() {
    // Three followers, each with the others in its party: each finds the leader and follows it.
    let names = ["Alba", "Bren", "Corwin", "Dagny"];
    for me in &names[1..] {
        let mut s = run(25.0);
        s.party.mates = names
            .iter()
            .filter(|n| *n != me)
            .enumerate()
            .map(|(i, n)| {
                let mut m = hamar(
                    96.0 + 2.0 * f32::from(u8::try_from(i).unwrap_or(0)),
                    121.0,
                    400,
                );
                m.name = (*n).to_owned();
                m.id = Some(LEADER + u32::try_from(i).unwrap_or(0));
                m.leads = *n == "Alba";
                m.buffs = Some(vec![MateBuff {
                    category: 1,
                    difficulty: 300,
                    left: Some(Duration::from_secs(1800)),
                }]);
                m
            })
            .collect();
        s.after(0.1);
        assert_eq!(
            sent(&s),
            [(
                ActionKind::Move,
                Some(AutoDomain::Nav),
                "following Alba".into()
            )],
            "{me} follows Alba"
        );
    }
}

#[test]
fn assist_heals_the_hurt_leader_first_with_the_best_heal_it_casts() {
    let mut s = run(10.0);
    s.party.mates[0].vitals.as_mut().expect("vitals").health = (160, 400);
    s.after(0.1);
    // Health at 40 percent, under 60: Heal Other VII (difficulty 300, skill 400) on Hamar, before
    // following.
    assert_eq!(
        sent(&s),
        [(
            ActionKind::Cast,
            Some(AutoDomain::Support),
            "casting Heal Other VII on Hamar".into()
        )]
    );
    assert_eq!(
        last_command(&s),
        Command::Cast {
            spell: 87,
            target: Some(LEADER)
        }
    );
    assert_eq!(doing(&s), "Casting Heal Other VII on Hamar.");
    // Healed: following goes on.
    s.party.mates[0].vitals.as_mut().expect("vitals").health = (400, 400);
    s.sample.serve();
    s.after(0.5);
    assert_eq!(moves(&s), 1);
}

#[test]
fn assist_heals_with_the_level_the_skill_and_components_allow_and_says_why_not() {
    let mut s = run(2.0);
    s.party.mates[0].vitals.as_mut().expect("vitals").health = (100, 400);
    // Life Magic at 200: Heal Other IV (difficulty 150) is the best it casts reliably.
    s.sample
        .character
        .skills
        .get_mut(&0x21)
        .expect("life")
        .current = 200;
    s.after(0.1);
    assert_eq!(
        last_command(&s),
        Command::Cast {
            spell: 84,
            target: Some(LEADER)
        }
    );
    s.sample.serve();
    // Out of Silver Scarabs (level IV's): down to III.
    s.sample.character.components.insert(4, 0);
    s.after(1.0);
    assert_eq!(
        last_command(&s),
        Command::Cast {
            spell: 83,
            target: Some(LEADER)
        }
    );
    s.sample.serve();
    // Out of every reliable level's scarab: Auto-Heal's rule then takes the unreliable spell it
    // has components for with the best chance, Heal Other V.
    for comp in 1..=3 {
        s.sample.character.components.insert(comp, 0);
    }
    s.after(1.0);
    assert_eq!(
        last_command(&s),
        Command::Cast {
            spell: 85,
            target: Some(LEADER)
        }
    );
    s.sample.serve();
    // None left at all: nothing is cast, and the best one's shortage is said.
    for comp in 5..=7 {
        s.sample.character.components.insert(comp, 0);
    }
    let before = s.sample.world.sent.len();
    s.after(1.0);
    assert_eq!(s.sample.world.sent.len(), before, "nothing it can cast");
    assert!(
        notes(&s)
            .contains(&"Heal Other IV is skipped because no Silver Scarab is left.".to_owned()),
        "{:?}",
        notes(&s)
    );
    // Untrained: said so.
    s.sample
        .character
        .skills
        .get_mut(&0x21)
        .expect("life")
        .trained = false;
    s.after(1.0);
    assert!(notes(&s).contains(
        &"Life Magic spells need the Life Magic skill, which this character hasn't trained."
            .to_owned()
    ));
}

#[test]
fn a_leader_whose_vitals_are_not_known_is_not_healed_and_the_row_says_so() {
    let mut s = run(2.0);
    s.party.mates[0].vitals = None;
    s.after(0.1);
    assert!(sent(&s).iter().all(|(k, _, _)| *k != ActionKind::Cast));
    assert!(notes(&s).contains(
        &"Healing requires access to the vital statistics of Hamar. The character must be in your fellowship or active on another local client.".to_owned()
    ));
}

#[test]
fn assist_casts_only_a_buff_whose_formula_it_has_every_component_for() {
    let mut s = run(2.0);
    s.party.mates[0].buffs = Some(Vec::new());
    // Strength Other VII takes two Red Tapers, and one is carried: VI goes on instead.
    let mut book = (*s.sample.character.book).clone();
    book.formulas.insert(77, vec![7, 63, 63]);
    s.sample.character.book = std::sync::Arc::new(book);
    s.sample.character.components.insert(63, 1);
    s.after(0.1);
    assert_eq!(
        sent(&s),
        [(
            ActionKind::Cast,
            Some(AutoDomain::Support),
            "casting Strength Other VI on Hamar".into()
        )]
    );
}

#[test]
fn assist_buffs_the_leader_by_its_own_clients_word_and_again_before_the_buff_ends() {
    let mut s = run(2.0);
    s.party.mates[0].buffs = Some(Vec::new());
    s.after(0.1);
    assert_eq!(
        sent(&s),
        [(
            ActionKind::Cast,
            Some(AutoDomain::Support),
            "casting Strength Other VII on Hamar".into()
        )]
    );
    assert!(s
        .sample
        .engine
        .log()
        .lines()
        .any(|l| l.text == "Chose Follow and Assist: Hamar has no Strength Other."));
    s.sample.serve();
    // Its client says it landed, with 30 minutes to run: nothing for 25 of them.
    s.party.mates[0].buffs = Some(vec![MateBuff {
        category: 1,
        difficulty: 300,
        left: Some(Duration::from_secs(1800)),
    }]);
    s.after(1.0);
    let casts = |s: &FollowSample| {
        sent(s)
            .iter()
            .filter(|(k, _, _)| *k == ActionKind::Cast)
            .count()
    };
    assert_eq!(casts(&s), 1);
    // Five minutes left: cast again.
    s.party.mates[0].buffs = Some(vec![MateBuff {
        category: 1,
        difficulty: 300,
        left: Some(Duration::from_secs(299)),
    }]);
    s.after(1.0);
    assert_eq!(casts(&s), 2);
    // A weaker one on it counts as none.
    s.sample.serve();
    s.party.mates[0].buffs = Some(vec![MateBuff {
        category: 1,
        difficulty: 100,
        left: Some(Duration::from_secs(1800)),
    }]);
    s.after(1.0);
    assert_eq!(casts(&s), 3);
}

#[test]
fn a_fellow_on_another_machine_is_buffed_again_by_this_clients_record_of_its_casts() {
    let mut s = run(2.0);
    let fellow = &mut s.party.mates[0];
    fellow.buffs = None;
    fellow.local = false;
    fellow.leads = false;
    fellow.fellow = true;
    fellow.fellowship_leader = true;
    s.after(0.1);
    s.sample.serve();
    let casts = |s: &FollowSample| {
        sent(s)
            .iter()
            .filter(|(k, _, _)| *k == ActionKind::Cast)
            .count()
    };
    s.after(0.5);
    assert_eq!(casts(&s), 1);
    // The sample's buffs last 30 minutes: cast again 5 minutes before the end.
    s.after(24.0 * 60.0);
    assert_eq!(casts(&s), 1);
    s.after(61.0);
    assert_eq!(casts(&s), 2, "25 minutes after the cast");
}

#[test]
fn a_cast_goes_into_the_magic_stance_first_and_needs_a_caster() {
    let mut s = run(2.0);
    s.party.mates[0].buffs = Some(Vec::new());
    s.sample.character.stance = Stance::Peace;
    s.after(0.1);
    assert_eq!(last_command(&s), Command::Fight(true));
    s.sample.character.stance = Stance::Magic;
    s.sample.serve();
    s.after(0.5);
    assert_eq!(
        last_command(&s),
        Command::Cast {
            spell: 77,
            target: Some(LEADER)
        }
    );
    let mut bare = run(2.0);
    bare.party.mates[0].buffs = Some(Vec::new());
    bare.sample.character.stance = Stance::Peace;
    bare.sample.character.caster = None;
    bare.after(0.1);
    assert!(sent(&bare).is_empty());
    assert!(notes(&bare).contains(
        &"Follow and Assist needs a wand, staff or orb held to cast on the leader.".to_owned()
    ));
    // The wand is back from the corpse: cast at once.
    bare.sample.character.caster = run(2.0).sample.character.caster;
    bare.after(1.0);
    assert!(!sent(&bare).is_empty(), "no cast with the wand back");
}

#[test]
fn a_spell_that_keeps_failing_is_left_a_while_and_said() {
    let mut s = run(2.0);
    s.party.mates[0].buffs = Some(Vec::new());
    for _ in 0..5 {
        s.after(1.0);
        let id = s.sample.world.sent.last().expect("a cast").0;
        s.sample.world.obs.answers.push((id, Err("fizzled".into())));
    }
    s.after(1.0);
    s.after(1.0);
    // Strength Other VII is left 2 minutes; VI is cast in its place.
    assert_eq!(
        last_command(&s),
        Command::Cast {
            spell: 76,
            target: Some(LEADER)
        }
    );
    assert!(notes(&s).contains(
        &"Strength Other VII failed 5 consecutive times. Retrying in 2 minutes.".to_owned()
    ));
}

#[test]
fn a_spell_left_a_while_gives_way_to_the_next_one_it_has_every_component_for() {
    let mut s = run(2.0);
    s.party.mates[0].buffs = Some(Vec::new());
    // Strength Other VI takes two Red Tapers, and one is carried.
    let mut book = (*s.sample.character.book).clone();
    book.formulas.insert(76, vec![6, 63, 63]);
    s.sample.character.book = std::sync::Arc::new(book);
    s.sample.character.components.insert(63, 1);
    for _ in 0..5 {
        s.after(1.0);
        let id = s.sample.world.sent.last().expect("a cast").0;
        s.sample.world.obs.answers.push((id, Err("fizzled".into())));
    }
    s.after(1.0);
    s.after(1.0);
    // VII is left a while and VI lacks a taper: V goes on.
    assert_eq!(
        last_command(&s),
        Command::Cast {
            spell: 75,
            target: Some(LEADER)
        }
    );
}

#[test]
fn the_gate_is_asked_on_switching_on_and_before_each_action() {
    // Denied: it does not turn on.
    let mut s = run(20.0);
    let off = |s: &mut FollowSample| {
        let _ = s
            .sample
            .engine
            .set_feature(&mut s.sample.world, BotFeature::Follow, false);
    };
    off(&mut s);
    set_policy(&mut s, policy(&[(BotFeature::Follow, BotRule::Deny)], &[]));
    let r = s
        .sample
        .engine
        .set_feature(&mut s.sample.world, BotFeature::Follow, true);
    assert_eq!(r, Err("This server blocks Follow and Assist.".into()));
    s.after(1.0);
    assert!(sent(&s).is_empty());
    // A domain it acts in denied: the same.
    set_policy(&mut s, policy(&[], &[(AutoDomain::Nav, DomainRule::Deny)]));
    let r = s
        .sample
        .engine
        .set_feature(&mut s.sample.world, BotFeature::Follow, true);
    assert_eq!(r, Err("This server blocks automated movement.".into()));
    // Allowed: it follows, and is stopped the moment the support domain is denied.
    set_policy(&mut s, policy(&[], &[]));
    s.sample
        .engine
        .set_feature(&mut s.sample.world, BotFeature::Follow, true)
        .expect("allowed");
    s.after(0.5);
    assert_eq!(moves(&s), 1);
    s.sample.serve();
    set_policy(
        &mut s,
        policy(&[], &[(AutoDomain::Support, DomainRule::Deny)]),
    );
    hamar_at(&mut s, 40.0);
    s.after(0.5);
    assert_eq!(moves(&s), 1);
    let row = s.status();
    let row = row.feature(BotFeature::Follow).expect("row");
    assert!(!row.on);
    assert!(s.sample.engine.log().lines().any(|l| l.kind == LineKind::Refusal
        && l.text == "This server blocks automated spells on other characters. Follow and Assist has stopped."));
}

#[test]
fn each_action_is_gated_in_its_own_domain_as_it_goes() {
    // The feature is allowed as a whole while the policy changes between ticks only in the
    // action's own domain: the move is refused at the action gate, not sent.
    let mut s = run(20.0);
    s.after(0.0);
    let n = moves(&s);
    assert_eq!(n, 1);
    s.sample.serve();
    // Attended, with the player away: the feature waits and nothing is sent.
    set_policy(
        &mut s,
        policy(&[(BotFeature::Follow, BotRule::Attended)], &[]),
    );
    s.sample.engine.note_input(InputKind::Other);
    hamar_at(&mut s, 30.0);
    s.after(1.0);
    assert_eq!(moves(&s), 2, "at the keyboard, it follows");
    s.sample.serve();
    hamar_at(&mut s, 60.0);
    s.after(601.0);
    assert_eq!(moves(&s), 2, "10 minutes with no input: it waits");
    let row = s.status();
    let row = row.feature(BotFeature::Follow).expect("row");
    assert!(row.away);
    assert_eq!(
        row.sentence.as_deref(),
        Some("This server requires attended play for Follow and Assist.")
    );
    s.sample.engine.note_input(InputKind::Other);
    s.after(0.5);
    assert_eq!(moves(&s), 3, "any input and it goes on");
}

#[test]
fn the_leading_client_follows_no_one_and_its_row_says_it_leads() {
    let mut s = FollowSample::new(
        FollowSettings {
            lead: true,
            ..settings()
        },
        20.0,
    );
    s.after(1.0);
    assert!(sent(&s).is_empty());
    let st = s.status();
    let row = st.feature(BotFeature::Follow).expect("row");
    assert_eq!(row.report.doing.as_deref(), Some("Leading."));
    assert_eq!(
        row.report.settings.as_deref(),
        Some("Leads. Your other characters with Follow and Assist follow this one.")
    );
}

#[test]
fn the_row_says_its_settings_and_what_it_is_doing() {
    let s = FollowSample::new(FollowSettings::default(), 20.0);
    let st = s.status();
    let row = st.feature(BotFeature::Follow).expect("row");
    assert_eq!(
        row.report.settings.as_deref(),
        Some("Follows the fellowship's leader, or your character that leads, within 3 meters."),
        "assist starts off"
    );
    let assists = FollowSample::new(settings(), 20.0);
    assert_eq!(
        assists
            .status()
            .feature(BotFeature::Follow)
            .and_then(|r| r.report.settings.clone())
            .as_deref(),
        Some("Follows the fellowship's leader, or your character that leads, within 3 meters. Heals under 60 percent and buffs.")
    );
    let named = FollowSample::new(
        FollowSettings {
            leader: Some("Hamar".into()),
            assist: false,
            ..FollowSettings::default()
        },
        20.0,
    );
    assert_eq!(
        named
            .status()
            .feature(BotFeature::Follow)
            .and_then(|r| r.report.settings.clone())
            .as_deref(),
        Some("Follows Hamar within 3 meters.")
    );
}

#[test]
fn distances_run_across_landblocks() {
    let a = Place {
        cell: 0xA9B4_0031,
        x: 190.0,
        y: 10.0,
        z: 0.0,
    };
    let b = Place {
        cell: 0xAAB4_0001,
        x: 2.0,
        y: 10.0,
        z: 0.0,
    };
    assert!((distance(&a, &b) - 4.0).abs() < 1e-3);
}

#[test]
fn a_leaders_buff_from_an_item_at_the_level_cast_or_higher_is_not_cast_again() {
    for (difficulty, cast) in [(300, false), (350, false), (250, true)] {
        let mut s = run(2.0);
        // Its own client says Strength is on from a worn item, for good.
        s.party.mates[0].buffs = Some(vec![MateBuff {
            category: 1,
            difficulty,
            left: None,
        }]);
        s.after(1.0);
        s.after(1.0);
        let casts = sent(&s)
            .iter()
            .filter(|(k, _, _)| *k == ActionKind::Cast)
            .count();
        assert_eq!(
            casts > 0,
            cast,
            "an item's spell of difficulty {difficulty}"
        );
    }
}

/// With Follow Through Portals on, the host's follow goes after a leader that went out of view
/// through the portal it took: it is held on, and the row says so, for
/// [`crate::follow::PORTAL_HOLD`]; then it is let go as before. `portals` turns it on and off.
#[test]
fn a_follow_that_takes_portals_is_held_on_while_the_leader_is_out_of_view_for_a_while() {
    let mut s = run(20.0);
    s.sample
        .engine
        .set_option(BotFeature::Follow, "portals", "yes")
        .expect("portals is a setting");
    assert!(s
        .sample
        .engine
        .set_option(BotFeature::Follow, "portals", "maybe")
        .is_err());
    s.after(0.1);
    assert_eq!(moves(&s), 1);
    s.party.mates[0].in_view = false;
    hamar_at(&mut s, 6000.0);
    s.after(0.5);
    assert_eq!(
        halts(&s),
        0,
        "the host's follow goes after it through its portal"
    );
    assert_eq!(doing(&s), "Following Hamar to their last known location.");
    s.after(crate::follow::PORTAL_HOLD.as_secs_f64());
    assert_eq!(halts(&s), 1, "then let go");
}
