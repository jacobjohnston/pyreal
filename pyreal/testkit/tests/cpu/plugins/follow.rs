//! Follow and Assist and the control lease through the real client in the scripted world: clients
//! on one bus find each other through the host's local peers, a follower keeps up with the one
//! that leads (steering while it runs, at its pace, stopping behind it) and helps it, the
//! player's movement comes first, the world's rules hold; a Luau plugin takes an activity,
//! switches native features and reads them, and a `.met` meta's "set option" switches them by
//! VTank's names.

use pyreal_automation::LineKind;
use pyreal_dat::testing::ScratchDir;
use pyreal_plugin_api::{BotFeature, BotRule, WorldPolicy};
use pyreal_plugin_host::automation::Ask;
use pyreal_plugin_host::{LocalBus, Package};
use pyreal_primitives::num::math;
use pyreal_testkit::plugins::{PluginRun, ScriptedObject, START_EW, START_NS};

/// Metres to map units: a map unit is 240 metres.
const UNIT: f64 = 1.0 / 240.0;

/// One client on `bus` playing `name` with object `id`, leading when `lead`, its settings in
/// `dir`.
fn client(bus: &LocalBus, name: &str, id: u32, lead: bool, dir: &ScratchDir) -> PluginRun {
    let folder = dir.path().join(name);
    std::fs::create_dir_all(folder.join("automation")).expect("a folder");
    std::fs::write(
        folder.join("automation").join("follow.toml"),
        format!("lead = {lead}\nbuffs = []\n"),
    )
    .expect("the settings");
    let mut run = PluginRun::new()
        .with_player_id(id)
        .with_peers(Box::new(bus.endpoint()));
    run.host().set_automation_dir(Some(folder));
    run.scripted_world(name, Vec::new());
    run
}

/// Every client on for `secs`, a tenth of a second at a time, each follower seeing the leader's
/// character where the leader's client has it when `in_view`.
fn together(
    leader: &mut PluginRun,
    followers: &mut [&mut PluginRun],
    secs: f64,
    in_view: bool,
    id: u32,
) {
    let mut t = 0.0;
    while t < secs {
        leader.advance(0.1);
        let (ns, ew, _) = leader.player_place().expect("the leader's place");
        for f in followers.iter_mut() {
            if in_view {
                f.move_object(id, ns, ew);
            }
            f.advance(0.1);
        }
        t += 0.1;
    }
}

/// Metres between two clients' characters.
fn apart(a: &PluginRun, b: &PluginRun) -> f64 {
    let (an, ae, _) = a.player_place().expect("a place");
    let (bn, be, _) = b.player_place().expect("a place");
    ((an - bn).powi(2) + (ae - be).powi(2)).sqrt() / UNIT
}

fn row(run: &mut PluginRun) -> pyreal_automation::FeatureStatus {
    run.host()
        .automation()
        .expect("an engine")
        .status()
        .feature(BotFeature::Follow)
        .cloned()
        .expect("the row")
}

const LEADER: u32 = 0x5000_0A01;

/// A wand held, to cast with.
fn wand() -> ScriptedObject {
    ScriptedObject {
        id: 0x5000_0101,
        name: "Bone Wand".into(),
        obj_type: pyreal_rules::weenie::item_type::CASTER,
        container: Some(FOLLOWER),
        locations: Some(0x0100_0000),
        worn: true,
        value: 50,
        ..ScriptedObject::default()
    }
}
const FOLLOWER: u32 = 0x5000_0A02;

#[test]
fn a_follower_finds_the_client_that_leads_and_keeps_within_range_of_it() {
    let dir = ScratchDir::new("follow-two").expect("a scratch folder");
    let bus = LocalBus::new();
    let mut leader = client(&bus, "Leader", LEADER, true, &dir);
    let mut follower = client(&bus, "Follower", FOLLOWER, false, &dir);
    leader.place_player(START_NS + 25.0 * UNIT, START_EW);
    follower.place_player(START_NS, START_EW);
    follower
        .host()
        .ask_automation(Ask::Switch(BotFeature::Follow, true));
    together(&mut leader, &mut [&mut follower], 1.5, true, LEADER);
    let r = row(&mut follower);
    assert!(r.on);
    assert!(
        r.report
            .doing
            .as_deref()
            .is_some_and(|d| d.starts_with("Following Leader, 2") && d.ends_with(" meters behind.")),
        "{r:?}"
    );
    together(&mut leader, &mut [&mut follower], 10.0, true, LEADER);
    let d = apart(&leader, &follower);
    assert!(d <= 5.0, "caught up: {d} metres apart");
    assert_eq!(
        row(&mut follower).report.doing.as_deref(),
        Some("Next to Leader.")
    );
    // The leader walks off 30 metres east: the follower goes after it.
    leader.place_player(START_NS + 25.0 * UNIT, START_EW + 30.0 * UNIT);
    together(&mut leader, &mut [&mut follower], 15.0, true, LEADER);
    let d = apart(&leader, &follower);
    assert!(d <= 5.0, "kept up: {d} metres apart");
    // The leader's own row says it leads, and it never moved by itself.
    leader
        .host()
        .ask_automation(Ask::Switch(BotFeature::Follow, true));
    leader.advance(1.0);
    assert_eq!(row(&mut leader).report.doing.as_deref(), Some("Leading."));
}

#[test]
fn a_leader_out_of_view_is_walked_to_where_its_client_says_it_is() {
    let dir = ScratchDir::new("follow-out-of-view").expect("a scratch folder");
    let bus = LocalBus::new();
    let mut leader = client(&bus, "Leader", LEADER, true, &dir);
    let mut follower = client(&bus, "Follower", FOLLOWER, false, &dir);
    leader.place_player(START_NS + 40.0 * UNIT, START_EW);
    follower.place_player(START_NS, START_EW);
    follower
        .host()
        .ask_automation(Ask::Switch(BotFeature::Follow, true));
    together(&mut leader, &mut [&mut follower], 15.0, false, LEADER);
    let d = apart(&leader, &follower);
    assert!(d <= 5.0, "walked to its place: {d} metres apart");
}

#[test]
fn four_clients_three_follow_the_one_that_leads() {
    let dir = ScratchDir::new("follow-four").expect("a scratch folder");
    let bus = LocalBus::new();
    let mut leader = client(&bus, "Alba", LEADER, true, &dir);
    let mut b = client(&bus, "Bren", 0x5000_0B01, false, &dir);
    let mut c = client(&bus, "Corwin", 0x5000_0B02, false, &dir);
    let mut d = client(&bus, "Dagny", 0x5000_0B03, false, &dir);
    leader.place_player(START_NS + 20.0 * UNIT, START_EW);
    for (i, f) in [&mut b, &mut c, &mut d].into_iter().enumerate() {
        f.place_player(
            START_NS,
            START_EW + 4.0 * UNIT * f64::from(u8::try_from(i).unwrap_or(0)),
        );
        f.host()
            .ask_automation(Ask::Switch(BotFeature::Follow, true));
    }
    together(
        &mut leader,
        &mut [&mut b, &mut c, &mut d],
        15.0,
        true,
        LEADER,
    );
    for f in [&b, &c, &d] {
        let m = apart(&leader, f);
        assert!(m <= 6.0, "every follower caught up: {m} metres");
    }
    // Each follower lists the other three, the leader among them.
    let n = b.host().automation().expect("engine");
    let party = n.world_party().expect("a party");
    let mut names: Vec<&str> = party.mates.iter().map(|m| m.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["Alba", "Corwin", "Dagny"]);
    assert!(party.mates.iter().all(|m| m.local));
}

#[test]
fn a_world_that_caps_local_clients_at_one_is_heard_from_one_only() {
    let dir = ScratchDir::new("follow-capped").expect("a scratch folder");
    let bus = LocalBus::new();
    let mut a = client(&bus, "Alba", LEADER, true, &dir);
    let mut b = client(&bus, "Bren", 0x5000_0B01, true, &dir);
    let mut f = client(&bus, "Corwin", FOLLOWER, false, &dir);
    let mut p = WorldPolicy::unpublished();
    p.peers_local = Some(1);
    f.host().set_world_policy(p);
    f.host()
        .ask_automation(Ask::Switch(BotFeature::Follow, true));
    for _ in 0..30 {
        a.advance(0.1);
        b.advance(0.1);
        f.advance(0.1);
    }
    let n = f.host().automation().expect("engine");
    assert_eq!(n.world_party().expect("a party").mates.len(), 1);
}

#[test]
fn the_players_own_movement_holds_following_a_few_seconds() {
    let dir = ScratchDir::new("follow-yield").expect("a scratch folder");
    let bus = LocalBus::new();
    let mut leader = client(&bus, "Leader", LEADER, true, &dir);
    let mut follower = client(&bus, "Follower", FOLLOWER, false, &dir);
    leader.place_player(START_NS + 30.0 * UNIT, START_EW);
    follower.place_player(START_NS, START_EW);
    follower
        .host()
        .ask_automation(Ask::Switch(BotFeature::Follow, true));
    together(&mut leader, &mut [&mut follower], 0.5, true, LEADER);
    follower.player_moves();
    let before = follower.player_place().expect("a place");
    // The player let go at once: for RynthAi's 3 seconds the follower stays where the player
    // left it.
    together(&mut leader, &mut [&mut follower], 2.5, true, LEADER);
    let held = follower.player_place().expect("a place");
    assert!(
        (held.0 - before.0).abs() < 1.0 * UNIT,
        "held: {before:?} -> {held:?}"
    );
    together(&mut leader, &mut [&mut follower], 12.0, true, LEADER);
    assert!(apart(&leader, &follower) <= 5.0, "and goes on after");
}

#[test]
fn the_players_own_trip_from_travel_comes_before_following() {
    let dir = ScratchDir::new("follow-trip").expect("a scratch folder");
    let bus = LocalBus::new();
    let mut leader = client(&bus, "Leader", LEADER, true, &dir);
    let mut follower = client(&bus, "Follower", FOLLOWER, false, &dir);
    leader.place_player(START_NS + 30.0 * UNIT, START_EW);
    follower.place_player(START_NS, START_EW);
    follower.player_travels(START_NS - 0.2, START_EW);
    follower
        .host()
        .ask_automation(Ask::Switch(BotFeature::Follow, true));
    together(&mut leader, &mut [&mut follower], 3.0, true, LEADER);
    assert!(follower.player_trip_under_way(), "the trip goes on");
    let lines: Vec<String> = follower
        .host()
        .automation()
        .expect("engine")
        .engine
        .log()
        .lines()
        .map(|l| l.text.clone())
        .collect();
    // The trip holds all of automation, so Follow waits rather than trying and failing.
    assert!(
        lines.contains(
            &"Automation waits while your trip from Travel is under way, until 5 seconds after it ends."
                .to_owned()
        ),
        "{lines:#?}"
    );
    assert!(
        !lines.iter().any(|l| l.contains("did not work")),
        "{lines:#?}"
    );
    follower.player_stops_trip();
    // Five seconds of the hold after the trip, then the walk up.
    together(&mut leader, &mut [&mut follower], 20.0, true, LEADER);
    assert!(apart(&leader, &follower) <= 5.0, "and follows once it ends");
}

/// A tenth of a second of a run behind a leader on a course.
struct Tick {
    t: f64,
    /// Metres from the follower to the leader.
    gap: f64,
    /// The leader moved during it.
    moving: bool,
    /// Metres north of the start: the follower's, and the leader's; and the follower's east.
    me_north: f64,
    leader_north: f64,
    me_east: f64,
    /// What the follower's body was asked to do during it.
    lines: Vec<String>,
}

/// Metres north and east of the start, as map coordinates.
fn at(north: f64, east: f64) -> (f64, f64) {
    (START_NS + north * UNIT, START_EW + east * UNIT)
}

/// The follower switched on `behind` metres south of the leader, `aside` metres west of it; the
/// leader stands `wait` seconds then runs `legs` (each a heading clockwise from north and metres)
/// at `pace` metres a second and stands at the end; `secs` in all, the follower seeing the
/// leader's character where the leader's client has it.
fn course(
    behind: f64,
    aside: f64,
    legs: &[(f64, f64)],
    pace: f64,
    wait: f64,
    secs: f64,
) -> (PluginRun, Vec<Tick>) {
    let dir = ScratchDir::new("follow-course").expect("a scratch folder");
    let bus = LocalBus::new();
    let mut leader = client(&bus, "Leader", LEADER, true, &dir);
    let mut follower = client(&bus, "Follower", FOLLOWER, false, &dir);
    let mut points = vec![(behind, aside)];
    for &(heading, metres) in legs {
        let (n, e) = points[points.len() - 1];
        let r = heading.to_radians();
        points.push((n + math::cos(r) * metres, e + math::sin(r) * metres));
    }
    let length: f64 = legs.iter().map(|l| l.1).sum();
    let place_at = |s: f64| {
        let mut left = s.clamp(0.0, length);
        for (w, &(_, metres)) in points.windows(2).zip(legs) {
            if left <= metres {
                let f = left / metres;
                return (
                    w[0].0 + (w[1].0 - w[0].0) * f,
                    w[0].1 + (w[1].1 - w[0].1) * f,
                );
            }
            left -= metres;
        }
        points[points.len() - 1]
    };
    let (ns, ew) = at(behind, aside);
    leader.place_player(ns, ew);
    follower.place_player(START_NS, START_EW);
    follower
        .host()
        .ask_automation(Ask::Switch(BotFeature::Follow, true));
    let mut ticks = Vec::new();
    let mut said = follower.moves().len();
    let mut was = place_at(0.0);
    // The follower's own clock: a run's steps of a tenth of a second hold a whole number of
    // frames, so it may run behind the steps asked of it.
    let t0 = follower.since_entry();
    loop {
        let t = follower.since_entry() - t0 + 0.1;
        if t > secs {
            break;
        }
        let now = place_at((t - wait).max(0.0) * pace);
        let (ns, ew) = at(now.0, now.1);
        leader.place_player(ns, ew);
        leader.advance(0.1);
        follower.move_object(LEADER, ns, ew);
        follower.advance(0.1 + 1e-9);
        let lines = follower.moves()[said..].to_vec();
        said += lines.len();
        let me = follower.player_place().expect("a place");
        ticks.push(Tick {
            t,
            gap: apart(&leader, &follower),
            moving: now != was,
            me_north: (me.0 - START_NS) / UNIT,
            leader_north: now.0,
            me_east: (me.1 - START_EW) / UNIT,
            lines,
        });
        was = now;
    }
    (follower, ticks)
}

/// When the leader set off and when it stopped.
fn ran(ticks: &[Tick]) -> (f64, f64) {
    let first = ticks.iter().find(|k| k.moving).map_or(0.0, |k| k.t);
    let last = ticks.iter().rev().find(|k| k.moving).map_or(0.0, |k| k.t);
    (first, last)
}

/// The times the follower's body was asked `line` between `from` and `to` seconds.
fn asked(ticks: &[Tick], line: &str, from: f64, to: f64) -> Vec<f64> {
    ticks
        .iter()
        .filter(|k| k.t >= from && k.t <= to && k.lines.iter().any(|l| l.starts_with(line)))
        .map(|k| k.t)
        .collect()
}

/// The least and the most gap between `from` and `to` seconds.
fn gaps(ticks: &[Tick], from: f64, to: f64) -> (f64, f64) {
    ticks
        .iter()
        .filter(|k| k.t >= from && k.t <= to)
        .fold((f64::MAX, f64::MIN), |(lo, hi), k| {
            (lo.min(k.gap), hi.max(k.gap))
        })
}

#[test]
fn automation_follow_steers_after_a_leader_off_to_the_side_and_round_corners_without_stopping_to_turn(
) {
    for aside in [8.0, -8.0] {
        // The leader 12 metres ahead and 8 to one side weaves 45 degrees each way, then turns a
        // right-angled corner and another.
        let legs = [
            (0.0, 10.0),
            (45.0, 12.0),
            (-45.0, 12.0),
            (0.0, 10.0),
            (90.0, 15.0),
            (0.0, 15.0),
        ];
        let (_, ticks) = course(12.0, aside, &legs, 3.0, 8.0, 36.0);
        let (set_off, stopped) = ran(&ticks);
        // Once it has started after the leader.
        let from = asked(&ticks, "autorun on", set_off, stopped)
            .first()
            .copied()
            .expect("it follows the leader that sets off");
        // The weave, 44 metres: no stop at all.
        let corner = set_off + 44.0 / 3.0;
        assert!(
            asked(&ticks, "autorun off", from, corner).is_empty(),
            "{aside} m aside: it never stops while the leader weaves"
        );
        // At the corners, inside the range, the leader crossing in front may have the run let go
        // of for a moment; it is taken up again at once and the follower never stands.
        for off in asked(&ticks, "autorun off", corner, stopped) {
            assert!(
                !asked(&ticks, "autorun on", off, off + 0.2).is_empty(),
                "{aside} m aside: it stood at {off:.1} s while the leader ran"
            );
        }
        assert!(
            asked(&ticks, "face", from, stopped).is_empty(),
            "{aside} m aside: it never stands to turn"
        );
        // The ways it ran, clockwise from north: through the weave and the corner, as it ran.
        let ways: Vec<f64> = ticks
            .windows(2)
            .filter(|w| w[1].t >= from && w[1].t <= stopped)
            .filter_map(|w| {
                let (n, e) = (w[1].me_north - w[0].me_north, w[1].me_east - w[0].me_east);
                (math::hypot(n, e) > 0.2).then(|| math::atan2(e, n).to_degrees())
            })
            .collect();
        let (left, right) = ways
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, r), w| (l.min(*w), r.max(*w)));
        assert!(
            left <= -20.0 && right >= 45.0,
            "{aside} m aside: it steers after the leader while running: {left:.0}..{right:.0}"
        );
        let (_, worst) = gaps(&ticks, from + 3.0, stopped);
        assert!(
            worst <= 9.0,
            "{aside} m aside: it keeps up, worst gap {worst:.1} m"
        );
    }
}

#[test]
fn automation_follow_keeps_pace_near_its_range_behind_a_running_leader() {
    // The leader runs north at three quarters of the follower's running pace.
    let (follower, ticks) = course(8.0, 0.0, &[(0.0, 120.0)], 3.0, 8.0, 46.0);
    let (set_off, stopped) = ran(&ticks);
    let from = asked(&ticks, "autorun on", set_off, stopped)
        .first()
        .copied()
        .expect("it follows");
    assert!(
        asked(&ticks, "autorun off", from, stopped).is_empty(),
        "it never stops while the leader runs"
    );
    let (least, most) = gaps(&ticks, from + 8.0, stopped);
    assert!(
        least >= 2.0 && most <= 5.5,
        "it holds the range of 3 metres: {least:.1}..{most:.1} m"
    );
    assert!(
        !asked(&ticks, "hold walk", from, stopped).is_empty(),
        "it eases off to a walk near the range"
    );
    drop(follower);
}

#[test]
fn automation_follow_stops_behind_a_leader_that_stops_and_stays_there() {
    let (mut follower, ticks) = course(8.0, 0.0, &[(0.0, 30.0)], 3.0, 2.0, 25.0);
    let (_, stopped) = ran(&ticks);
    let last_off = asked(&ticks, "autorun off", stopped, 25.0);
    let off = last_off.first().copied().expect("it stops");
    assert!(
        off - stopped <= 1.5,
        "it stops soon after the leader: {:.1} s",
        off - stopped
    );
    for k in ticks.iter().filter(|k| k.t >= stopped) {
        assert!(
            k.me_north < k.leader_north - 1.0,
            "at {:.1} s it is behind the leader, never past it: {:.1} m north, the leader {:.1}",
            k.t,
            k.me_north,
            k.leader_north
        );
    }
    let (least, most) = gaps(&ticks, stopped + 3.0, 25.0);
    assert!(
        least >= 1.0 && most <= 5.0,
        "it stands within reach of the range: {least:.1}..{most:.1} m"
    );
    assert!(
        asked(&ticks, "autorun on", off, 25.0).is_empty(),
        "it stays standing"
    );
    assert_eq!(
        row(&mut follower).report.doing.as_deref(),
        Some("Next to Leader.")
    );
}

#[test]
fn a_world_that_refuses_follow_and_assist_leaves_it_off_and_says_why() {
    let dir = ScratchDir::new("follow-refused").expect("a scratch folder");
    let bus = LocalBus::new();
    let mut leader = client(&bus, "Leader", LEADER, true, &dir);
    let mut follower = client(&bus, "Follower", FOLLOWER, false, &dir);
    let mut p = WorldPolicy::unpublished();
    p.published = true;
    p.bots
        .rules
        .insert(BotFeature::Follow.key().to_owned(), BotRule::Deny);
    follower.host().set_world_policy(p);
    leader.place_player(START_NS + 30.0 * UNIT, START_EW);
    follower.place_player(START_NS, START_EW);
    follower
        .host()
        .ask_automation(Ask::Switch(BotFeature::Follow, true));
    together(&mut leader, &mut [&mut follower], 5.0, true, LEADER);
    assert!(!row(&mut follower).on);
    assert!(follower
        .printed()
        .iter()
        .any(|l| l.contains("This server blocks Follow and Assist.")));
    assert!(apart(&leader, &follower) > 25.0, "it never moved");
}

#[test]
fn assist_heals_the_leader_its_client_says_is_hurt_then_buffs_it() {
    let dir = ScratchDir::new("follow-heal").expect("a scratch folder");
    let bus = LocalBus::new();
    let mut leader = client(&bus, "Leader", LEADER, true, &dir);
    let folder = dir.path().join("Healer");
    std::fs::create_dir_all(folder.join("automation")).expect("a folder");
    std::fs::write(
        folder.join("automation").join("follow.toml"),
        "assist = true\nbuffs = [\"Strength Other\"]\n",
    )
    .expect("settings");
    let mut healer = PluginRun::new()
        .with_player_id(FOLLOWER)
        .with_peers(Box::new(bus.endpoint()))
        .with_buffs_for_others(&[(0x0F01, "Heal Other II", 2)])
        .with_heal_spells(&[(
            0x0F01,
            3,
            "Restores 30-60 points of the target's Health.",
            50,
        )]);
    healer.casts_land(true);
    healer.host().set_automation_dir(Some(folder));
    // The leader's character, as the healer's client sees it.
    let other = ScriptedObject {
        id: LEADER,
        name: "Leader".into(),
        obj_type: pyreal_rules::weenie::item_type::CREATURE,
        place: Some((START_NS + 2.0 * UNIT, START_EW)),
        ..ScriptedObject::default()
    };
    healer.scripted_world("Healer", vec![wand(), other]);
    healer.set_skill("Life Magic", 400);
    healer.set_skill("Creature Enchantment", 400);
    healer.set_vitals((300, 300), (300, 300), (300, 300));
    leader.place_player(START_NS + 2.0 * UNIT, START_EW);
    healer.place_player(START_NS, START_EW);
    leader.set_vitals((100, 400), (300, 300), (200, 200));
    healer
        .host()
        .ask_automation(Ask::Switch(BotFeature::Follow, true));
    together(&mut leader, &mut [&mut healer], 3.0, true, LEADER);
    let log = |run: &mut PluginRun| -> Vec<String> {
        run.host()
            .automation()
            .expect("engine")
            .engine
            .log()
            .lines()
            .map(|l| l.text.clone())
            .collect()
    };
    let lines = log(&mut healer);
    assert!(
        lines.contains(&"Chose Follow and Assist: Leader's health is at 25 percent.".to_owned()),
        "{lines:#?}"
    );
    assert!(lines.contains(&"Follow and Assist: casting Heal Other II on Leader.".to_owned()));
    // The scripted world's spell rows for others have no target type, so the client casts them
    // at no one: the heal reached the server all the same.
    assert!(healer.sent().iter().any(|s| s == "cast 3841"));
    // Healed: Strength Other on the leader, whose client says it has none.
    leader.set_vitals((400, 400), (300, 300), (200, 200));
    together(&mut leader, &mut [&mut healer], 4.0, true, LEADER);
    let lines = log(&mut healer);
    assert!(
        lines.contains(&"Chose Follow and Assist: Leader has no Strength Other.".to_owned()),
        "{lines:#?}"
    );
    assert!(lines.contains(&"Follow and Assist: casting Strength Other I on Leader.".to_owned()));
    assert!(
        healer.sent().iter().any(|s| s == "cast 2"),
        "Strength Other I reached the server: {:?}",
        healer.sent()
    );
}

// The control lease from a Luau plugin
// ---------------------------------------------------------------------------------------------

const LEASER: &str = "test.leaser";

fn leaser() -> Package {
    let manifest = format!(
        "id = \"{LEASER}\"\nname = \"Leaser\"\nversion = \"1.0.0\"\napi = \"0.7\"\n\
         [permissions]\n\"auto.nav\" = \"moves\"\n\"auto.support\" = \"helps\"\n\
         \"auto.buff\" = \"buffs\"\n"
    );
    let main = r#"
local function said(r) return r.ok and "ok" or ("no: " .. tostring(r.why)) end
commands.add("lease", "test", function(args, words)
	local w = words[1]
	if w == "take" then
		print("take", said(automation.take("follow")))
	elseif w == "release" then
		print("release", automation.release("follow"))
	elseif w == "publish" then
		print("publish", said(automation.publish("follow", "Following Hamar.")))
	elseif w == "buff" then
		print("buff", said(automation.set("self_buff", words[2] == "on")))
	elseif w == "state" then
		local s = automation.state("follow")
		local h = s.holder
		print("state", s.on, s.gate, h and h.name or "none", h and tostring(h.runs) or "-", h and h.doing or "-")
	elseif w == "all" then
		print("all", #automation.state())
	elseif w == "move" then
		task.spawn(function()
			local ok, why = pawait(nav.move_to({ ns = 42.3, ew = 33.8 }, 2))
			print("move", tostring(ok), tostring(why))
		end)
	elseif w == "nopermission" then
		print("loot", pcall(automation.take, "loot"))
	elseif w == "later" then
		-- The same movement with no gesture behind it, once the command's has run out.
		task.after(31000, function()
			task.spawn(function()
				local ok, why = pawait(nav.move_to({ ns = 42.3, ew = 33.8 }, 2))
				print("later", tostring(ok), tostring(why))
			end)
		end)
	end
end)
on("automation.lease_lost", function(e)
	print("lost", e.activity, e.reason)
end)
"#;
    Package {
        origin: LEASER.into(),
        files: [
            ("plugin.toml".to_owned(), manifest.into_bytes()),
            ("main.lua".to_owned(), main.as_bytes().to_vec()),
        ]
        .into(),
    }
}

fn lease_run() -> PluginRun {
    let mut run = PluginRun::new();
    run.load(leaser());
    run.scripted_world("Alba", Vec::new());
    run.advance(0.5);
    run
}

fn said(run: &mut PluginRun, line: &str) -> Vec<String> {
    let before = run.console(LEASER).len();
    run.type_line(line);
    run.advance(0.2);
    run.console(LEASER)[before..].to_vec()
}

#[test]
fn a_luau_plugin_takes_follow_and_assist_and_the_window_names_it() {
    let mut run = lease_run();
    assert_eq!(said(&mut run, "/lease take"), ["take\tok"]);
    assert_eq!(said(&mut run, "/lease publish"), ["publish\tok"]);
    assert_eq!(
        said(&mut run, "/lease state"),
        ["state\tfalse\tallowed\tLeaser\ttrue\tFollowing Hamar."]
    );
    // The player's switch is refused while the plugin holds it.
    run.host()
        .ask_automation(Ask::Switch(BotFeature::Follow, true));
    run.advance(0.2);
    assert!(run
        .printed()
        .iter()
        .any(|l| l.contains("Follow and Assist is run by Leaser now.")));
    assert_eq!(said(&mut run, "/lease release"), ["release\ttrue"]);
    assert_eq!(
        said(&mut run, "/lease state"),
        ["state\tfalse\tallowed\tnone\t-\t-"]
    );
    assert_eq!(
        said(&mut run, "/lease all"),
        [format!("all\t{}", BotFeature::ALL.len())]
    );
}

#[test]
fn taking_an_activity_the_native_feature_runs_is_refused_to_a_plugin() {
    let mut run = lease_run();
    run.host()
        .ask_automation(Ask::Switch(BotFeature::Follow, true));
    run.advance(0.2);
    assert_eq!(
        said(&mut run, "/lease take"),
        ["take\tno: Follow and Assist is already on. The player switched it on."]
    );
}

#[test]
fn a_plugin_needs_the_permission_of_every_domain_an_activity_acts_in() {
    let mut run = lease_run();
    let out = said(&mut run, "/lease nopermission");
    assert_eq!(out.len(), 1);
    assert!(
        out[0].starts_with("loot\tfalse") && out[0].contains("auto.loot"),
        "{out:?}"
    );
}

#[test]
fn a_refused_domain_refuses_the_lease_and_a_held_one_ends_with_word_to_the_plugin() {
    let mut run = lease_run();
    let mut p = WorldPolicy::published(
        [(
            pyreal_plugin_api::AutoDomain::Support,
            pyreal_plugin_api::DomainRule::Deny,
        )]
        .into_iter()
        .collect(),
    );
    p.default = pyreal_plugin_api::DomainRule::Allow;
    p.pk_automation = true;
    run.host().set_world_policy(p);
    run.advance(0.2);
    assert_eq!(
        said(&mut run, "/lease take"),
        ["take\tno: This server blocks automated spells on other characters."]
    );
    run.host().set_world_policy(WorldPolicy::unpublished());
    run.advance(0.2);
    assert_eq!(said(&mut run, "/lease take"), ["take\tok"]);
    let mut p = WorldPolicy::unpublished();
    p.published = true;
    p.bots
        .rules
        .insert(BotFeature::Follow.key().to_owned(), BotRule::Deny);
    run.host().set_world_policy(p);
    run.advance(0.5);
    assert!(
        run.console(LEASER)
            .contains(&"lost\tfollow\tThis server blocks Follow and Assist.".to_owned()),
        "{:?}",
        run.console(LEASER)
    );
}

#[test]
fn a_plugin_switches_auto_buff_and_its_unloading_turns_it_off() {
    let mut run = lease_run();
    assert_eq!(said(&mut run, "/lease buff on"), ["buff\tok"]);
    let on = |run: &mut PluginRun| {
        run.host()
            .automation()
            .expect("engine")
            .engine
            .is_on(BotFeature::SelfBuff)
    };
    assert!(on(&mut run));
    assert_eq!(said(&mut run, "/lease take"), ["take\tok"]);
    run.unload(LEASER);
    run.advance(0.2);
    assert!(!on(&mut run), "what it turned on goes off with it");
    let n = run.host().automation().expect("engine");
    assert!(
        n.engine.lease(BotFeature::Follow).is_none(),
        "and what it ran is let go"
    );
    let notes: Vec<String> = n
        .engine
        .log()
        .lines()
        .filter(|l| l.kind == LineKind::Note)
        .map(|l| l.text.clone())
        .collect();
    assert!(
        notes.contains(&"Leaser turned Auto-Buff off.".to_owned()),
        "{notes:?}"
    );
    assert!(notes.contains(&"Leaser let go of Follow and Assist.".to_owned()));
}

#[test]
fn a_plugins_own_movement_is_gated_by_the_activity_it_holds() {
    let mut run = lease_run();
    assert_eq!(said(&mut run, "/lease take"), ["take\tok"]);
    let mut p = WorldPolicy::unpublished();
    p.published = true;
    p.bots
        .rules
        .insert(BotFeature::Follow.key().to_owned(), BotRule::Attended);
    p.bots.attended_minutes = 1;
    run.host().set_world_policy(p);
    run.advance(61.0);
    let n = run.host().automation().expect("engine");
    assert!(n.engine.lease(BotFeature::Follow).is_some());
    let st = n.status();
    assert!(st.feature(BotFeature::Follow).expect("row").away);
    // Its movement, in a domain Follow and Assist acts in, waits for the player.
    let before = run.console(LEASER).len();
    run.type_line("/lease move");
    run.advance(0.5);
    assert_eq!(
        run.console(LEASER)[before..].to_vec(),
        ["move\tfalse\tdenied_by_world"]
    );
    // Let go of, the same movement goes.
    assert_eq!(said(&mut run, "/lease release"), ["release\ttrue"]);
    let before = run.console(LEASER).len();
    run.type_line("/lease move");
    run.advance(0.5);
    assert!(
        run.console(LEASER)[before..].is_empty(),
        "under way: {:?}",
        run.console(LEASER)
    );
}

fn engine_on(run: &mut PluginRun, f: BotFeature) -> bool {
    run.host().automation().expect("engine").engine.is_on(f)
}

#[test]
fn a_plugins_automated_movement_waits_while_follow_and_assist_runs() {
    let mut run = lease_run();
    run.host()
        .ask_automation(Ask::Switch(BotFeature::Follow, true));
    run.advance(0.2);
    run.type_line("/lease later");
    run.advance(31.5);
    assert!(engine_on(&mut run, BotFeature::Follow));
    assert!(
        run.console(LEASER)
            .contains(&"later\tfalse\tautomation_running".to_owned()),
        "{:?}",
        run.console(LEASER)
    );
    // One the player asked for goes.
    let before = run.console(LEASER).len();
    run.type_line("/lease move");
    run.advance(0.5);
    assert!(
        run.console(LEASER)[before..].is_empty(),
        "under way: {:?}",
        run.console(LEASER)
    );
}

#[test]
fn pause_and_stop_all_reach_a_plugin_that_holds_an_activity() {
    let mut run = lease_run();
    assert_eq!(said(&mut run, "/lease take"), ["take\tok"]);
    run.type_line("/lease move");
    run.advance(0.3);
    run.host().ask_automation(Ask::Pause);
    run.advance(0.3);
    assert_eq!(
        run.console(LEASER).last().map(String::as_str),
        Some("move\tfalse\tstopped"),
        "its movement stopped with the pause"
    );
    run.type_line("/lease later");
    run.advance(31.5);
    assert_eq!(
        run.console(LEASER).last().map(String::as_str),
        Some("later\tfalse\tautomation_paused")
    );
    run.host().ask_automation(Ask::Resume);
    run.advance(0.2);
    let before = run.console(LEASER).len();
    run.type_line("/lease move");
    run.advance(0.3);
    assert!(run.console(LEASER)[before..].is_empty(), "under way again");
    run.host().ask_automation(Ask::StopAll);
    run.advance(0.3);
    let out = run.console(LEASER)[before..].to_vec();
    assert!(out.contains(&"move\tfalse\tstopped".to_owned()), "{out:?}");
    assert!(
        out.contains(&"lost\tfollow\tStopped by you.".to_owned()),
        "{out:?}"
    );
}

// A `.met` meta's "set option"
// ---------------------------------------------------------------------------------------------

#[test]
fn a_met_metas_set_option_switches_native_features_by_vtank_name() {
    let manifest = "id = \"test.meta\"\nname = \"Meta\"\nversion = \"1.0.0\"\napi = \"0.7\"\n\
                    [permissions]\n\"auto.buff\" = \"buffs\"\n";
    let main = r#"
local meta = require("dereth.meta")
local text = meta.write_met({ rules = {
	{ state = "Default", condition = { kind = "always" },
	  action = { kind = "multiple", data = {
		{ kind = "set_option", data = { o = "EnableBuffing", v = "True" } },
		{ kind = "set_state", data = "Done" } } } },
	{ state = "Done", condition = { kind = "always" },
	  action = { kind = "get_option", data = { o = "EnableBuffing", v = "buffing" } } },
} })
local m = meta.load_met(text, { engine = automation.engine() })
m:on_state(function(new) print("state", new, tostring(m.vars.buffing)) end)
on("session.login", function() m:start() end)
commands.add("metaoff", "test", function()
	print("read", automation.engine().option("EnableBuffing"))
	print("off", automation.engine().set_option("EnableBuffing", false))
	print("unknown", automation.set_option("EnableFlying", true).why)
end)
"#;
    let package = Package {
        origin: "test.meta".into(),
        files: [
            ("plugin.toml".to_owned(), manifest.as_bytes().to_vec()),
            ("main.lua".to_owned(), main.as_bytes().to_vec()),
        ]
        .into(),
    };
    let mut run = PluginRun::new();
    run.load(package);
    run.scripted_world("Alba", Vec::new());
    run.advance(3.0);
    let n = run.host().automation().expect("engine");
    assert!(
        n.engine.is_on(BotFeature::SelfBuff),
        "{:?}",
        run.console("test.meta")
    );
    let lease = n
        .engine
        .lease(BotFeature::SelfBuff)
        .cloned()
        .expect("driven");
    assert_eq!(lease.name, "Meta");
    assert!(!lease.runs);
    run.type_line("/metaoff");
    run.advance(0.2);
    let out = run.console("test.meta");
    assert!(out.contains(&"read\ttrue".to_owned()), "{out:?}");
    assert!(out.contains(&"off\ttrue\tnil".to_owned()), "{out:?}");
    assert!(out.contains(
        &"unknown\tEnableFlying is not an option this client's automation has.".to_owned()
    ));
    assert!(!run
        .host()
        .automation()
        .expect("engine")
        .engine
        .is_on(BotFeature::SelfBuff));
}

// ---------------------------------------------------------------------------------------------
// `/ra follow`, typed, and the navigation switch
// ---------------------------------------------------------------------------------------------

/// One in a fellowship-less world: a player, a monster and a corpse near the character.
fn one_near(dir: &ScratchDir) -> PluginRun {
    use pyreal_rules::weenie::{bitfield, item_type};
    let near = |id: u32, name: &str, flags: u32, north: f64| ScriptedObject {
        id,
        name: name.into(),
        obj_type: item_type::CREATURE,
        bitfield: flags,
        place: Some(at(north, 0.0)),
        ..ScriptedObject::default()
    };
    let mut run = PluginRun::new().with_player_id(FOLLOWER);
    run.host().set_automation_dir(Some(dir.path().join("Alba")));
    run.scripted_world(
        "Alba",
        vec![
            near(0x8000_0001, "Corpse of Hamar", bitfield::CORPSE, 5.0),
            near(LEADER, "Hamar the Bold", bitfield::PLAYER, 25.0),
        ],
    );
    run.place_player(START_NS, START_EW);
    run
}

fn told(run: &mut PluginRun, line: &str) -> Vec<String> {
    let before = run.printed().len();
    run.type_line(line);
    run.advance(0.3);
    run.printed().split_off(before)
}

fn north(run: &PluginRun) -> f64 {
    (run.player_place().expect("a place").0 - START_NS) / UNIT
}

#[test]
fn follow_typed_with_part_of_a_name_follows_that_player_and_keeps_it_for_the_next_login() {
    let dir = ScratchDir::new("follow-typed").expect("a scratch folder");
    let mut run = one_near(&dir);
    let has = |lines: &[String], t: &str| assert!(lines.iter().any(|l| l.contains(t)), "{lines:?}");
    has(
        &told(&mut run, "/ra follow Bren"),
        "No nearby player named Bren was found. Usage: /ra follow [on|off|status|<name>]",
    );
    assert!(!engine_on(&mut run, BotFeature::Follow));
    has(
        &told(&mut run, "/ub followp hamar"),
        "Follow enabled. Following Hamar the Bold.",
    );
    run.advance(10.0);
    assert!((20.0..25.0).contains(&north(&run)), "{}", north(&run));
    has(
        &told(&mut run, "/ra follow status"),
        "Follow is on. Next to Hamar the Bold.",
    );
    let leader = |dir: &ScratchDir| {
        let mut folders = vec![dir.path().to_path_buf()];
        while let Some(f) = folders.pop() {
            for e in std::fs::read_dir(f).expect("a folder").flatten() {
                if e.path().is_dir() {
                    folders.push(e.path());
                } else if e.path().extension().is_some_and(|x| x == "toml")
                    && std::fs::read_to_string(e.path())
                        .is_ok_and(|t| t.contains("leader = \"Hamar the Bold\""))
                {
                    return true;
                }
            }
        }
        false
    };
    assert!(leader(&dir), "the next login follows the same one");
    // Alone it turns off what is on, then on for the fellowship's leader.
    has(&told(&mut run, "/ra follow"), "Follow is now off.");
    assert!(!engine_on(&mut run, BotFeature::Follow));
    has(
        &told(&mut run, "/ub follow"),
        "Follow enabled. Following the fellowship leader. You are not in a fellowship.",
    );
    assert!(!leader(&dir));
    has(&told(&mut run, "/ra follow off"), "Follow is now off.");
    assert!(!engine_on(&mut run, BotFeature::Follow));
}

#[test]
fn enable_nav_typed_is_the_navigation_switch_and_turns_no_follow_on() {
    let dir = ScratchDir::new("follow-nav-switch").expect("a scratch folder");
    let mut run = one_near(&dir);
    told(&mut run, "/vt opt set EnableNav true");
    assert!(engine_on(&mut run, BotFeature::CombatRoute));
    assert!(!engine_on(&mut run, BotFeature::Follow));
    told(&mut run, "/ra follow Hamar the Bold");
    told(&mut run, "/vt opt set EnableNav false");
    assert!(!engine_on(&mut run, BotFeature::CombatRoute));
    assert!(!engine_on(&mut run, BotFeature::Follow));
    let lines = told(&mut run, "/vt opt get EnableNav");
    assert!(
        lines.iter().any(|l| l.contains("Navigation is off.")),
        "{lines:?}"
    );
    // On again, it goes on as it was, after the same one.
    told(&mut run, "/vt opt set EnableNav true");
    run.advance(10.0);
    assert!(engine_on(&mut run, BotFeature::Follow));
    assert!(north(&run) > 20.0, "{}", north(&run));
}

/// The player's own switch of another way to move takes Follow's place.
#[test]
fn hunting_an_area_switched_on_ends_follow() {
    let dir = ScratchDir::new("follow-one-way").expect("a scratch folder");
    let mut run = one_near(&dir);
    told(&mut run, "/ra follow Hamar the Bold");
    assert!(engine_on(&mut run, BotFeature::Follow));
    run.host()
        .ask_automation(Ask::Switch(BotFeature::CombatRoam, true));
    run.advance(0.3);
    assert!(!engine_on(&mut run, BotFeature::Follow));
    assert!(engine_on(&mut run, BotFeature::CombatRoam));
}
