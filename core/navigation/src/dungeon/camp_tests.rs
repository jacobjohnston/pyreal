//! RynthAi's tests of Camp (`CampTests`), and Pyreal's own for the doors it waits behind and the
//! walk over a real dungeon.

use std::collections::BTreeSet;

use super::camp::{
    build_spots, centre, choose, find_stand_point, group, nearest_player, players_near, CampFloor,
    CampPoint, CampSpot, CampSpotData, CampSpotKind, MarkedSpot, SpawnPoint, StandMemo,
    STAND_CLEARANCE, STAND_KEEP_OUT,
};
use super::camp_run::{hold, CampInput, CampOrder, CampRun, CampState, HoldAction, MAX_WALK_TRIES};

const fn at(x: f64, y: f64, z: f64) -> CampPoint {
    CampPoint::new(x, y, z)
}

fn sp(x: f64, y: f64, z: f64, sightings: u32) -> SpawnPoint {
    SpawnPoint {
        at: at(x, y, z),
        cell: 0x0083_0101,
        sightings,
    }
}

fn ids(spots: &[CampSpot]) -> String {
    let ids: Vec<&str> = spots.iter().map(|s| s.id.as_str()).collect();
    ids.join(",")
}

// ── The data and its file ───────────────────────────────────────────────────────────────────

#[test]
fn a_sighting_near_a_spawn_point_is_counted_there_and_moves_it_to_the_mean() {
    let mut d = CampSpotData::default();
    d.add_sighting(at(10.0, 10.0, 0.0), 0x0083_0101);
    d.add_sighting(at(12.0, 10.0, 0.0), 0x0083_0101);
    assert_eq!(d.spawns.len(), 1);
    assert_eq!(d.spawns[0].sightings, 2);
    assert!((d.spawns[0].at.x - 11.0).abs() < 1e-9);
    d.add_sighting(at(20.0, 10.0, 0.0), 0x0083_0102);
    assert_eq!(d.spawns.len(), 2);
    let v = d.version();
    d.add_sighting(at(f64::NAN, 0.0, 0.0), 0);
    assert_eq!(d.version(), v, "a place that is none is not counted");
}

#[test]
fn past_the_most_spawn_points_the_least_seen_goes_and_never_the_new_one() {
    let mut d = CampSpotData::default();
    for i in 0..super::camp::MAX_SPAWN_POINTS {
        #[allow(clippy::cast_precision_loss)]
        d.spawns
            .push(sp(i as f64 * 10.0, 0.0, 0.0, if i == 7 { 1 } else { 5 }));
    }
    d.add_sighting(at(0.0, 500.0, 0.0), 1);
    assert_eq!(d.spawns.len(), super::camp::MAX_SPAWN_POINTS);
    assert!(d.spawns.iter().all(|s| (s.at.x - 70.0).abs() > 1.0));
    assert!((d.spawns.last().expect("the new one").at.y - 500.0).abs() < 1e-9);
}

#[test]
fn marking_twice_in_one_place_is_one_spot_and_forgetting_takes_it_away() {
    let mut d = CampSpotData::default();
    assert!(d.mark(at(5.0, 5.0, 0.0), 0x0083_0105, "door"));
    assert!(!d.mark(at(5.5, 5.0, 0.0), 0x0083_0105, ""));
    assert_eq!(d.marked.len(), 1);
    assert_eq!(d.marked[0].name, "door");
    assert!(d.forget_marked(0));
    assert!(d.marked.is_empty());
    assert!(!d.forget_marked(3));
    d.forget_learned(at(30.0, 30.0, 0.0));
    assert!(d.is_forgotten(at(33.0, 30.0, 0.0)));
    d.mark(at(31.0, 30.0, 0.0), 0, "");
    assert!(
        !d.is_forgotten(at(30.0, 30.0, 0.0)),
        "marking there offers it again"
    );
}

#[test]
fn the_spots_file_reads_back_and_a_bad_line_costs_only_itself() {
    let mut d = CampSpotData::default();
    d.mark(at(1.25, 2.5, -6.0), 0x0083_0105, "by the\tpillar");
    d.add_sighting(at(40.0, 41.0, -6.0), 0x0083_0110);
    d.add_sighting(at(40.0, 41.0, -6.0), 0x0083_0110);
    d.forget_learned(at(70.0, 70.0, 0.0));
    let mut text = d.write("Some World", 0x0083);
    text.push_str("spawn\tbanana\t1\t2\t00830101\t3\nnonsense line\n");
    let back = CampSpotData::read(&text);
    assert_eq!(back.marked, d.marked);
    assert_eq!(back.marked[0].name, "by the pillar");
    assert_eq!(back.spawns, d.spawns);
    assert_eq!(back.forgotten, d.forgotten);
    // As RynthAi writes it, with Windows line ends.
    assert!(text.contains("marked\t1.25\t2.50\t-6.00\t00830105\tby the pillar\n"));
    let theirs =
        CampSpotData::read("marked\t1\t2\t3\t0x00830105\tx\r\nspawn\t4\t5\t6\t00830101\r\n");
    assert_eq!(theirs.marked[0].cell, 0x0083_0105);
    assert_eq!(theirs.marked[0].name, "x");
    assert_eq!(theirs.spawns[0].sightings, 1);
}

#[test]
fn a_place_goes_to_world_metres_and_back() {
    let p = CampPoint::from_local(0x0183_0105, 10.0, 20.0, -6.0);
    assert_eq!(p, at(202.0, 131.0 * 192.0 + 20.0, -6.0));
    assert_eq!(p.local(0x0183_0000), (10.0, 20.0, -6.0));
}

// ── The planner ─────────────────────────────────────────────────────────────────────────────

#[test]
fn spawn_points_group_by_room_and_floors_stay_apart() {
    let groups = group(&[
        sp(0.0, 0.0, 0.0, 1),
        sp(8.0, 0.0, 0.0, 1),
        sp(16.0, 0.0, 0.0, 1),
        sp(60.0, 0.0, 0.0, 1),
        sp(62.0, 3.0, 0.0, 1),
        sp(0.0, 0.0, 20.0, 1),
    ]);
    let sizes: Vec<usize> = groups.iter().map(Vec::len).collect();
    assert_eq!(sizes, [3, 2, 1]);
    let c = centre(&[sp(0.0, 0.0, 0.0, 3), sp(4.0, 0.0, 0.0, 1)]);
    assert!((c.x - 1.0).abs() < 1e-9, "weighted by sightings");
}

#[test]
fn a_group_seen_three_times_is_a_spot_and_the_marked_ones_come_first() {
    let mut d = CampSpotData::default();
    d.spawns.extend([
        sp(0.0, 0.0, 0.0, 2),
        sp(5.0, 0.0, 0.0, 2),
        sp(100.0, 0.0, 0.0, 5),
        sp(104.0, 2.0, 0.0, 5),
        sp(200.0, 0.0, 0.0, 2),
    ]);
    d.marked.push(MarkedSpot {
        at: at(300.0, 0.0, 0.0),
        cell: 0x0083_0120,
        name: String::new(),
    });
    let spots = build_spots(&d, None, &mut StandMemo::new());
    assert_eq!(ids(&spots), "M1,L1,L2");
    assert_eq!((spots[1].sightings, spots[1].spawn_points), (10, 2));
    assert_eq!(
        spots[1].label(),
        "L1 learned (10 sightings, 2 spawn points)"
    );
    assert_eq!(spots[0].label(), "M1 marked");
    assert_eq!(spots[0].stand, at(300.0, 0.0, 0.0));
    assert!(spots[1].note.contains("no dungeon map"));
}

#[test]
fn a_marked_spot_covers_its_rooms_learned_one_and_a_forgotten_one_is_not_offered() {
    let mut d = CampSpotData::default();
    d.spawns.extend([
        sp(0.0, 0.0, 0.0, 3),
        sp(5.0, 0.0, 0.0, 3),
        sp(100.0, 0.0, 0.0, 3),
    ]);
    d.mark(at(3.0, 1.0, 0.0), 0, "");
    let spots = build_spots(&d, None, &mut StandMemo::new());
    assert_eq!(ids(&spots), "M1,L1");
    d.forget_learned(spots[1].centre);
    assert_eq!(ids(&build_spots(&d, None, &mut StandMemo::new())), "M1");
}

/// A 20 by 20 m room with a wall along x = 10 up to y = 12, the wall's own line no floor with
/// `wall_line`.
struct Room {
    wall_line: bool,
}

impl CampFloor for Room {
    fn on_walkable_floor(&self, p: CampPoint) -> bool {
        let room = p.x > 0.0 && p.x < 20.0 && p.y > 0.0 && p.y < 20.0 && p.z.abs() < 1.0;
        room && !(self.wall_line && (p.x - 10.0).abs() < 0.3 && p.y <= 12.0)
    }

    fn clearance(&self, p: CampPoint, most: f64) -> f64 {
        let walls = p.x.min(20.0 - p.x).min(p.y.min(20.0 - p.y));
        let wall = if p.y <= 12.0 {
            (p.x - 10.0).abs()
        } else {
            p.flat_distance(at(10.0, 12.0, 0.0))
        };
        walls.min(wall).max(0.0).min(most)
    }

    fn sight_clear(&self, a: CampPoint, b: CampPoint) -> bool {
        if (a.x - 10.0) * (b.x - 10.0) >= 0.0 {
            return true;
        }
        let t = (10.0 - a.x) / (b.x - a.x);
        a.y + t * (b.y - a.y) > 12.0
    }
}

#[test]
fn the_stand_point_is_clear_floor_near_the_middle_and_in_sight_of_it() {
    let floor = Room { wall_line: false };
    let g = [
        sp(5.0, 5.0, 0.0, 1),
        sp(6.0, 5.0, 0.0, 1),
        sp(5.0, 6.0, 0.0, 1),
    ];
    let c = centre(&g);
    let (p, note) = find_stand_point(c, &g, Some(&floor));
    assert!(g
        .iter()
        .all(|s| p.flat_distance(s.at) >= STAND_KEEP_OUT - 1e-9));
    assert!(floor.on_walkable_floor(p));
    assert!(floor.clearance(p, 2.0) >= STAND_CLEARANCE);
    assert!(floor.sight_clear(p, c));
    assert!(p.flat_distance(c) <= STAND_KEEP_OUT + 1.5, "{note}");

    // The middle against the wall: only its own side sees it.
    let g = [sp(9.0, 4.0, 0.0, 1), sp(9.0, 3.0, 0.0, 1)];
    assert!(find_stand_point(centre(&g), &g, Some(&floor)).0.x < 10.0);

    // The middle in the wall: looked for from the nearest spawn point.
    let walled = Room { wall_line: true };
    let g = [sp(8.0, 2.0, 0.0, 1), sp(12.0, 2.0, 0.0, 1)];
    let (p, note) = find_stand_point(centre(&g), &g, Some(&walled));
    assert!(walled.on_walkable_floor(p) && !note.contains("no clear floor"));

    let (p, note) = find_stand_point(c, &g, None);
    assert!(p == c && note.contains("no dungeon map"));
}

#[test]
fn a_stand_point_found_on_the_map_is_kept_and_one_without_a_map_is_looked_for_again() {
    let mut d = CampSpotData::default();
    d.spawns.push(sp(5.0, 5.0, 0.0, 3));
    let mut stands = StandMemo::new();
    let without = build_spots(&d, None, &mut stands);
    assert!(stands.is_empty());
    let floor = Room { wall_line: false };
    let with = build_spots(&d, Some(&floor), &mut stands);
    assert_ne!(with[0].stand, without[0].stand);
    assert_eq!(stands.len(), 1);
    assert_eq!(build_spots(&d, None, &mut stands), with);
}

fn spot(id: &str, x: f64, y: f64) -> CampSpot {
    CampSpot {
        id: id.to_owned(),
        kind: if id.starts_with('M') {
            CampSpotKind::Marked
        } else {
            CampSpotKind::Learned
        },
        centre: at(x, y, 0.0),
        stand: at(x, y, 0.0),
        cell: 0,
        sightings: 0,
        spawn_points: 0,
        marked: None,
        name: String::new(),
        note: String::new(),
    }
}

#[test]
fn a_player_near_a_spot_about_its_height_takes_it() {
    let here = at(0.0, 0.0, 0.0);
    let players = [at(15.0, 0.0, 0.0), at(5.0, 0.0, 30.0), at(25.0, 0.0, 0.0)];
    assert_eq!(players_near(here, &players, 20.0), 1);
    assert_eq!(players_near(here, &players, 10.0), 0);
    assert_eq!(nearest_player(here, &players, 30.0), Some(15.0));
    assert_eq!(nearest_player(here, &players, 10.0), None);
}

#[test]
fn the_nearest_free_spot_is_chosen_and_marked_ones_first() {
    let me = at(0.0, 0.0, 0.0);
    let spots = [
        spot("L1", 10.0, 0.0),
        spot("L2", 50.0, 0.0),
        spot("M1", 80.0, 0.0),
    ];
    let pick = |players: &[CampPoint], skip: &BTreeSet<_>| {
        let (s, taken) = choose(&spots, me, players, 20.0, skip);
        (s.map(|s| s.id.clone()), taken)
    };
    let none = BTreeSet::new();
    assert_eq!(pick(&[], &none), (Some("M1".into()), 0));
    let at_marked = [at(82.0, 0.0, 0.0)];
    assert_eq!(pick(&at_marked, &none), (Some("L1".into()), 1));
    let skip = BTreeSet::from([spots[0].key()]);
    assert_eq!(pick(&at_marked, &skip), (Some("L2".into()), 1));
    let all = [at(10.0, 0.0, 0.0), at(50.0, 0.0, 0.0), at(80.0, 0.0, 0.0)];
    assert_eq!(pick(&all, &none), (None, 3));
}

#[test]
fn holding_walks_back_when_near_and_in_sight_and_lays_a_walk_otherwise() {
    assert_eq!(hold(1.0, true, false, 3.0, 10.0), HoldAction::None);
    assert_eq!(hold(6.0, true, false, 3.0, 10.0), HoldAction::WalkBack);
    assert_eq!(hold(6.0, false, false, 3.0, 10.0), HoldAction::Repath);
    assert_eq!(hold(15.0, true, false, 3.0, 10.0), HoldAction::Repath);
    assert_eq!(hold(15.0, false, true, 3.0, 10.0), HoldAction::None);
}

// ── The run ─────────────────────────────────────────────────────────────────────────────────

const fn look<'a>(
    now_ms: i64,
    x: f64,
    spots: &'a [CampSpot],
    players: &'a [CampPoint],
) -> CampInput<'a> {
    CampInput {
        now_ms,
        me: at(x, 0.0, 0.0),
        spots,
        players,
        empty: 20.0,
        busy: false,
        in_sight: true,
        walk_stopped: false,
        arrive: 0.0,
    }
}

#[test]
fn with_no_spots_it_stands_still_and_says_how_to_get_some() {
    let mut c = CampRun::default();
    assert_eq!(c.tick(&look(0, 0.0, &[], &[])), CampOrder::None);
    c.start();
    assert_eq!(c.tick(&look(0, 0.0, &[], &[])), CampOrder::StandStill);
    assert_eq!(c.state(), CampState::Waiting);
    assert!(c.detail().contains("Mark This Spot"));
    assert_eq!(c.tick(&look(1000, 0.0, &[], &[])), CampOrder::None);
}

#[test]
fn it_walks_to_the_free_spot_and_holds_it_when_a_player_comes_later() {
    let mut c = CampRun::default();
    let spots = [spot("L1", 40.0, 0.0)];
    c.start();
    assert_eq!(c.tick(&look(0, 0.0, &spots, &[])), CampOrder::WalkTo);
    assert_eq!(c.state(), CampState::Walking);
    assert_eq!(c.status(), "Walking to L1, 40 m.");
    assert!(c.held().is_none());
    assert_eq!(c.tick(&look(500, 20.0, &spots, &[])), CampOrder::None);
    assert_eq!(c.tick(&look(1000, 39.0, &spots, &[])), CampOrder::Hold);
    assert_eq!(c.state(), CampState::Holding);
    assert!(c.held().is_some());
    let p = [at(44.0, 0.0, 0.0)];
    assert_eq!(c.tick(&look(2000, 40.0, &spots, &p)), CampOrder::None);
    assert_eq!(c.state(), CampState::Holding);
    assert!(c.detail().contains("was here first"));
    assert_eq!(c.tick(&look(2500, 46.0, &spots, &p)), CampOrder::None);
    assert!(c.status().contains("stepping back"));

    // A wide arrive distance: 5 m off counts as there.
    let mut c = CampRun::default();
    c.start();
    let wide = CampInput {
        arrive: 7.0,
        ..look(0, 35.0, &spots, &[])
    };
    assert_eq!(c.tick(&wide), CampOrder::Hold);
}

#[test]
fn a_player_who_takes_the_spot_on_the_way_sends_it_to_another() {
    let mut c = CampRun::default();
    let spots = [spot("L1", 40.0, 0.0), spot("L2", -60.0, 0.0)];
    c.start();
    c.tick(&look(0, 0.0, &spots, &[]));
    assert_eq!(c.target().map(|t| t.id.as_str()), Some("L1"));
    let p = [at(38.0, 0.0, 0.0)];
    assert_eq!(c.tick(&look(2500, 10.0, &spots, &p)), CampOrder::None);
    assert_eq!(c.state(), CampState::Waiting);
    assert!(c.detail().contains("took L1"));
    assert_eq!(c.tick(&look(2600, 10.0, &spots, &p)), CampOrder::WalkTo);
    assert_eq!(c.target().map(|t| t.id.as_str()), Some("L2"));
}

#[test]
fn with_the_spots_taken_it_waits_and_looks_again_after_five_seconds() {
    let mut c = CampRun::default();
    let spots = [spot("L1", 40.0, 0.0), spot("L2", -40.0, 0.0)];
    let p = [at(40.0, 2.0, 0.0), at(-40.0, 2.0, 0.0)];
    c.start();
    assert_eq!(c.tick(&look(0, 0.0, &spots, &p)), CampOrder::StandStill);
    assert!(c.detail().contains("taken") && c.detail().contains("2 of 2"));
    assert_eq!(c.tick(&look(4000, 0.0, &spots, &[])), CampOrder::None);
    assert_eq!(c.tick(&look(5000, 0.0, &spots, &[])), CampOrder::WalkTo);
}

#[test]
fn moved_far_off_the_spot_it_goes_back_whoever_stands_there() {
    let mut c = CampRun::default();
    let spots = [spot("M1", 0.0, 0.0)];
    c.start();
    assert_eq!(c.tick(&look(0, 1.0, &spots, &[])), CampOrder::Hold);
    let busy = CampInput {
        busy: true,
        ..look(500, 15.0, &spots, &[])
    };
    assert_eq!(c.tick(&busy), CampOrder::None);
    assert_eq!(c.tick(&look(1000, 15.0, &spots, &[])), CampOrder::WalkTo);
    assert!(c.returning() && c.status().contains("Back to M1"));
    assert!(c.held().is_some(), "the way back is held too");
    let p = [at(3.0, 0.0, 0.0)];
    assert_eq!(c.tick(&look(4000, 8.0, &spots, &p)), CampOrder::None);
    assert_eq!(c.state(), CampState::Walking);
    assert_eq!(c.tick(&look(4500, 1.0, &spots, &p)), CampOrder::Hold);
    let hidden = CampInput {
        in_sight: false,
        ..look(5000, 6.0, &spots, &[])
    };
    assert_eq!(c.tick(&hidden), CampOrder::WalkTo);
}

#[test]
fn a_walk_that_keeps_ending_short_puts_the_spot_out_of_reach() {
    let mut c = CampRun::default();
    let spots = [spot("L1", 50.0, 0.0), spot("L2", -50.0, 0.0)];
    c.start();
    c.tick(&look(0, 0.0, &spots, &[]));
    let stopped = |now, x| CampInput {
        walk_stopped: true,
        ..look(now, x, &spots, &[])
    };
    for i in 1..=MAX_WALK_TRIES {
        assert_eq!(
            c.tick(&stopped(i64::from(i) * 100, 5.0)),
            CampOrder::WalkTo,
            "{i}"
        );
    }
    assert_eq!(c.tick(&stopped(400, 5.0)), CampOrder::None);
    assert_eq!(c.state(), CampState::Waiting);
    assert!(c.unreachable().contains(&spots[0].key()));
    assert_eq!(c.tick(&look(500, 5.0, &spots, &[])), CampOrder::WalkTo);
    assert_eq!(c.target().map(|t| t.id.as_str()), Some("L2"));
    // It ends 7 m short with the spot in sight: the hold route does the rest.
    assert_eq!(c.tick(&stopped(600, -43.0)), CampOrder::Hold);
}

#[test]
fn a_spot_behind_a_locked_door_waits_for_the_door_to_open() {
    let mut c = CampRun::default();
    let spots = [spot("L1", 50.0, 0.0)];
    c.start();
    c.tick(&look(0, 0.0, &spots, &[]));
    c.mark_unreachable("the Door is locked", true);
    assert_eq!(c.tick(&look(100, 0.0, &spots, &[])), CampOrder::StandStill);
    assert!(c.detail().contains("A locked door"), "{}", c.detail());
    assert_eq!(c.tick(&look(5200, 0.0, &spots, &[])), CampOrder::StandStill);
    c.door_opened();
    assert_eq!(c.tick(&look(5300, 0.0, &spots, &[])), CampOrder::WalkTo);
    // A spot out of reach for another reason stays out.
    c.mark_unreachable("no walk", false);
    c.door_opened();
    assert_eq!(c.tick(&look(5400, 0.0, &spots, &[])), CampOrder::StandStill);
}

#[test]
fn a_held_spot_forgotten_makes_it_choose_again() {
    let mut c = CampRun::default();
    let both = [spot("M1", 0.0, 0.0), spot("L1", 30.0, 0.0)];
    c.start();
    c.tick(&look(0, 0.0, &both, &[]));
    assert_eq!(c.state(), CampState::Holding);
    assert_eq!(c.tick(&look(500, 0.0, &both[1..], &[])), CampOrder::None);
    assert_eq!(c.state(), CampState::Waiting);
    assert!(c.detail().contains("gone"));
    assert_eq!(c.tick(&look(600, 0.0, &both[1..], &[])), CampOrder::WalkTo);
    c.stop("stopped");
    assert!(!c.active());
    assert_eq!(c.status(), "Off: stopped.");
}

#[test]
fn sight_is_asked_for_only_where_it_decides_something() {
    let mut c = CampRun::default();
    let spots = [spot("L1", 40.0, 0.0)];
    let me = |x| at(x, 0.0, 0.0);
    c.start();
    c.tick(&look(0, 0.0, &spots, &[]));
    assert!(!c.wants_sight(me(33.0), false, false, 0.0), "still walking");
    assert!(c.wants_sight(me(33.0), false, true, 0.0));
    assert!(
        !c.wants_sight(me(20.0), false, true, 0.0),
        "too far to hold"
    );
    c.tick(&look(500, 40.0, &spots, &[]));
    assert!(!c.wants_sight(me(39.0), false, false, 0.0), "on the spot");
    assert!(c.wants_sight(me(34.0), false, false, 0.0));
    assert!(!c.wants_sight(me(34.0), true, false, 0.0), "fighting");
}
