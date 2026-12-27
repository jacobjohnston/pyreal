//! RynthAi's tests of the dungeon hunt (`DunHuntTests`, the cases that need neither the plugin,
//! the jumps, the stairs nor the dats), on the route maker's made-up dungeon: a 3 by 3 hall, a
//! corridor north to a nook with the Surface Portal, east to a side room with the Portal to the
//! Depths, and west to a room, with visible-cell lists: each piece sees the pieces next to it and
//! the hall sees all of itself. Places are metres in the landblock's space; the clock is seconds.
//! With them, the travel's half ([`super::super::hunt_travel`]) on the same dungeon.

use std::collections::{BTreeMap, BTreeSet};

use pyreal_primitives::Vec3;

use super::super::explore_run::DoorSighting;
use super::super::explore_travel::DoorCandidate;
use super::super::geometry::{edge_key, DungeonGeometry};
use super::super::graph::{Graph, Node};
use super::super::hunt_travel::{HuntAnswer, HuntAsk};
use super::super::map::DungeonMap;
use super::super::pathfinder::find_path;
use super::super::patrol::PatrolAsk;
use super::super::portals::{without_openings, PatrolPortal};
use super::super::route_maker::{walk_distances, walk_distances_from, RouteAnswer};
use super::*;

const LB: u32 = 0x7E7E;
const MOB_A: u32 = 0x80E0_F001;
const MOB_B: u32 = 0x80E0_F002;
const MOB_C: u32 = 0x80E0_F003;
const T0: f64 = 1_000_000.0;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    #[allow(clippy::cast_possible_truncation)]
    Vec3::new(x as f32, y as f32, z as f32)
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64, z: f64) -> Vec<Vec3> {
    vec![v(x0, y0, z), v(x1, y0, z), v(x1, y1, z), v(x0, y1, z)]
}

fn quad(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Vec3> {
    vec![
        v(x0, y0, 0.0),
        v(x1, y1, 0.0),
        v(x1, y1, 3.0),
        v(x0, y0, 3.0),
    ]
}

/// The route maker's sample (`DunRouteTests.Sample`), with the east corridor kept and the
/// visible-cell lists set (`SeeNeighbours`).
#[derive(Default)]
struct Sample {
    graph: Graph,
    portals: Vec<(u32, Vec<Vec3>)>,
    floors: Vec<(u32, Vec<Vec3>)>,
    walls: Vec<(u32, Vec<Vec3>)>,
    next: u32,
    hall: [[u32; 3]; 3],
    c1: u32,
    c2: u32,
    nook: u32,
    e1: u32,
    side: u32,
    w1: u32,
    west: u32,
}

impl Sample {
    fn cell(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, z: f64) -> u32 {
        let id = (LB << 16) | (0x0100 + self.next);
        self.next += 1;
        #[allow(clippy::cast_possible_truncation)]
        self.graph.insert(
            id,
            Node {
                cell: id,
                x: (x0 + x1) / 2.0,
                y: (y0 + y1) / 2.0,
                z: z as f32,
                neighbors: Vec::new(),
                visible: None,
                on_floor: false,
            },
        );
        self.floors.push((id, rect(x0, y0, x1, y1, z)));
        id
    }

    fn open(&mut self, a: u32, b: u32, q: Vec<Vec3>) {
        self.graph.get_mut(&a).unwrap().neighbors.push(b);
        self.graph.get_mut(&b).unwrap().neighbors.push(a);
        let mut rev = q.clone();
        rev.reverse();
        self.portals.push((a, q));
        self.portals.push((b, rev));
    }

    fn open_x(&mut self, a: u32, b: u32, x: f64, y0: f64, y1: f64) {
        self.open(a, b, quad(x, y0, x, y1));
    }

    fn open_y(&mut self, a: u32, b: u32, y: f64, x0: f64, x1: f64) {
        self.open(a, b, quad(x0, y, x1, y));
    }

    fn new() -> Self {
        let mut d = Self::default();
        let f = |i: usize| f64::from(u32::try_from(i).unwrap()) * 10.0;
        for i in 0..3 {
            for j in 0..3 {
                d.hall[i][j] = d.cell(f(i), f(j), f(i) + 10.0, f(j) + 10.0, 0.0);
            }
        }
        for i in 0..3 {
            for j in 0..3 {
                if i < 2 {
                    let (a, b) = (d.hall[i][j], d.hall[i + 1][j]);
                    d.open_x(a, b, f(i) + 10.0, f(j), f(j) + 10.0);
                }
                if j < 2 {
                    let (a, b) = (d.hall[i][j], d.hall[i][j + 1]);
                    d.open_y(a, b, f(j) + 10.0, f(i), f(i) + 10.0);
                }
            }
        }
        d.c1 = d.cell(12.35, 30.0, 17.65, 40.0, 0.0);
        d.c2 = d.cell(12.35, 40.0, 17.65, 50.0, 0.0);
        d.nook = d.cell(12.35, 50.0, 17.65, 54.0, 0.0);
        let (h12, c1, c2, nook) = (d.hall[1][2], d.c1, d.c2, d.nook);
        d.open_y(h12, c1, 30.0, 12.35, 17.65);
        d.open_y(c1, c2, 40.0, 12.35, 17.65);
        d.open_y(c2, nook, 50.0, 12.35, 17.65);
        d.e1 = d.cell(30.0, 2.35, 40.0, 7.65, 0.0);
        d.side = d.cell(40.0, -5.0, 50.0, 15.0, 0.0);
        let (h20, e1, side) = (d.hall[2][0], d.e1, d.side);
        d.open_x(h20, e1, 30.0, 2.35, 7.65);
        d.open_x(e1, side, 40.0, 2.35, 7.65);
        d.w1 = d.cell(-10.0, 22.35, 0.0, 27.65, 0.0);
        d.west = d.cell(-25.0, 15.0, -10.0, 35.0, 0.0);
        let (w1, west, h02) = (d.w1, d.west, d.hall[0][2]);
        d.open_x(w1, h02, 0.0, 22.35, 27.65);
        d.open_x(west, w1, -10.0, 22.35, 27.65);
        d.see_neighbours();
        d
    }

    /// Each piece sees its neighbours, the hall all of itself and what it opens on
    /// (`SeeNeighbours`).
    fn see_neighbours(&mut self) {
        let hall: BTreeSet<u32> = self.hall.iter().flatten().copied().collect();
        for (id, n) in &mut self.graph {
            let mut seen: BTreeSet<u32> = n.neighbors.iter().copied().collect();
            if hall.contains(id) {
                seen.extend(hall.iter().copied());
            }
            seen.remove(id);
            n.visible = Some(seen.into_iter().collect());
        }
    }

    fn start(&self) -> u32 {
        self.hall[1][1]
    }

    fn mid(&self, cell: u32) -> (f64, f64, f64) {
        let n = &self.graph[&cell];
        (n.x, n.y, f64::from(n.z))
    }

    fn map(&self) -> DungeonMap {
        DungeonMap {
            graph: self.graph.clone(),
            geometry: DungeonGeometry::build(&self.graph, &self.portals, &self.floors, &self.walls),
            placed_note: None,
            blocked_note: None,
            ledge_note: None,
        }
    }

    fn walk(&self, from: u32) -> BTreeMap<u32, f64> {
        walk_distances(&self.graph, from, None)
    }

    /// The hunt looks from the middle of `cell` (`SeeFrom`).
    fn see_from(&self, hunt: &mut DungeonHunt, now: f64, cell: u32) {
        let (x, y, _) = self.mid(cell);
        hunt.see(now, &self.graph, cell, x, y, f64::NAN);
    }
}

fn mob(id: u32, name: &str, cell: u32, x: f64, y: f64, priority: i32) -> HuntMonster {
    HuntMonster {
        id,
        name: name.to_owned(),
        cell,
        x,
        y,
        z: 0.0,
        priority,
    }
}

fn started(rounds: bool) -> DungeonHunt {
    let mut h = DungeonHunt::new();
    h.start(LB, rounds);
    h
}

const NONE: &[HuntMonster] = &[];

#[test]
fn the_visible_cells_are_kept_apart_from_the_walking_neighbours() {
    let d = Sample::new();
    let shut = std::collections::HashSet::from([edge_key(d.hall[0][2], d.w1)]);
    let copy = without_openings(&d.graph, &shut, d.start());
    let w1 = &copy[&d.w1];
    assert!(
        w1.visible
            .as_ref()
            .is_some_and(|v| v.contains(&d.hall[0][2])),
        "a copied node keeps its visible cells"
    );
    assert!(
        !w1.neighbors.contains(&d.hall[0][2]),
        "while the closed opening is gone from its neighbours"
    );
}

#[test]
fn with_nothing_known_it_looks_from_where_the_most_unseen_cells_show_then_waits() {
    let d = Sample::new();
    let mut hunt = started(false);
    let mut now = T0;
    let mut at = d.start();
    let mut walked_to = Vec::new();
    for _ in 0..40 {
        d.see_from(&mut hunt, now, at);
        hunt.observe(now, NONE, |_| false);
        let walk = d.walk(at);
        let (x, y, z) = d.mid(at);
        let dec = hunt.tick(now, &d.graph, &walk, at, (x, y, z), NONE, false, None);
        if dec.act == Act::Idle {
            break;
        }
        assert_eq!(dec.goal.kind, GoalKind::Look, "a look-out");
        walked_to.push(dec.goal.cell);
        at = dec.goal.cell;
        now += 5.0;
    }
    assert!(hunt.done(), "it ends waiting");
    let unseen: Vec<String> = d
        .graph
        .keys()
        .filter(|c| !hunt.is_seen(**c))
        .map(|c| format!("{c:08X}"))
        .collect();
    assert!(unseen.is_empty(), "every cell seen: unseen {unseen:?}");
    assert!(
        !walked_to.contains(&d.nook),
        "the nook (the Surface Portal's) is seen from the corridor, not walked into"
    );
    assert!(
        !(walked_to.contains(&d.west) && walked_to.contains(&d.w1)),
        "the west room is looked into from its corridor, not both walked"
    );
    assert!(
        walked_to.len() <= 6,
        "fewer walks than the 7 rooms: {}",
        walked_to.len()
    );
}

#[test]
fn the_shortest_walk_first_a_higher_priority_before_it_one_not_on_foot_left() {
    let d = Sample::new();
    let mut hunt = started(false);
    let now = T0;
    d.see_from(&mut hunt, now, d.start());
    let mobs = vec![
        mob(MOB_A, "West Mob", d.west, -18.0, 25.0, 1),
        mob(MOB_B, "Side Mob", d.side, 45.0, 0.0, 1),
    ];
    hunt.observe(now, &mobs, |_| true);
    let walk = d.walk(d.start());
    let me = d.mid(d.start());
    let dec = hunt.tick(now, &d.graph, &walk, d.start(), me, &mobs, false, None);
    assert_eq!(dec.act, Act::Walk, "walks");
    let nearer = if walk[&d.west] < walk[&d.side] {
        MOB_A
    } else {
        MOB_B
    };
    assert_eq!(dec.goal.id, nearer, "the shorter walk");

    let mut hunt2 = started(false);
    let pri = vec![
        mob(MOB_A, "West Mob", d.west, -18.0, 25.0, 1),
        mob(MOB_B, "Side Mob", d.side, 45.0, 0.0, 5),
    ];
    let dec = hunt2.tick(now, &d.graph, &walk, d.start(), me, &pri, false, None);
    assert_eq!(
        dec.goal.id, MOB_B,
        "a higher priority first, farther or not"
    );

    // The west room closed off (a shut door): its monster isn't walked to, and `beyond` has it.
    let shut = std::collections::HashSet::from([edge_key(d.hall[0][2], d.w1)]);
    let closed = without_openings(&d.graph, &shut, d.start()).into_owned();
    let walk3 = walk_distances(&closed, d.start(), None);
    let mut hunt3 = started(false);
    let only_west = vec![mob(MOB_A, "West Mob", d.west, -18.0, 25.0, 1)];
    let dec = hunt3.tick(
        now,
        &d.graph,
        &walk3,
        d.start(),
        me,
        &only_west,
        false,
        None,
    );
    assert_ne!(
        dec.goal.kind,
        GoalKind::Monster,
        "the monster behind it isn't a goal"
    );
    let beyond = hunt3.beyond(now, &d.graph, &walk3, me, &only_west, 8);
    assert!(
        beyond.first().is_some_and(|g| g.id == MOB_A),
        "it is listed for a jump down"
    );
}

#[test]
fn a_monster_dropped_out_of_sight_is_gone_to_where_it_was_last_seen() {
    let d = Sample::new();
    let mut hunt = started(false);
    let mut now = T0;
    // Seen in the west room from its corridor, then the character goes back to the hall's far
    // corner (out of view).
    let (wx, wy, _) = d.mid(d.w1);
    hunt.see(now, &d.graph, d.w1, wx, wy, f64::NAN);
    let mobs = vec![mob(MOB_A, "West Mob", d.west, -18.0, 25.0, 1)];
    hunt.observe(now, &mobs, |_| true);
    let corner = d.hall[2][0];
    let (hx, hy, _) = d.mid(corner);
    now += 30.0;
    hunt.see(now, &d.graph, corner, hx, hy, f64::NAN);
    hunt.observe(now, NONE, |_| false);
    assert_eq!(hunt.remembered_count(), 1, "remembered");
    let walk = d.walk(corner);
    let dec = hunt.tick(
        now,
        &d.graph,
        &walk,
        corner,
        d.mid(corner),
        NONE,
        false,
        None,
    );
    assert_eq!(
        dec.goal.kind,
        GoalKind::LastSeen,
        "goes to where it was last seen"
    );
    assert_eq!(dec.goal.cell, d.west, "in the west room");
    // There, and it isn't: forgotten after a moment in view.
    now += 20.0;
    let (rx, ry, _) = d.mid(d.west);
    hunt.see(now, &d.graph, d.west, rx, ry, f64::NAN);
    hunt.observe(now, NONE, |_| false);
    now += 4.0;
    hunt.see(now, &d.graph, d.west, rx, ry, f64::NAN);
    hunt.observe(now, NONE, |_| false);
    assert_eq!(
        hunt.remembered_count(),
        0,
        "its cell in view and it not back: forgotten"
    );

    // One that goes while its cell is in view died there: not remembered.
    let mut hunt2 = started(false);
    hunt2.see(now, &d.graph, d.w1, wx, wy, f64::NAN);
    hunt2.observe(now, &mobs, |_| true);
    hunt2.observe(now + 1.0, NONE, |_| false);
    assert_eq!(
        hunt2.remembered_count(),
        0,
        "gone in view: dead, not remembered"
    );
    // And one the client still knows (dead, or left out by combat): not remembered either.
    let mut hunt3 = started(false);
    hunt3.see(now, &d.graph, d.w1, wx, wy, f64::NAN);
    hunt3.observe(now, &mobs, |_| true);
    hunt3.see(now, &d.graph, corner, hx, hy, f64::NAN);
    hunt3.observe(now + 1.0, NONE, |_| true);
    assert_eq!(
        hunt3.remembered_count(),
        0,
        "still known to the client: not one to fight, not remembered"
    );
}

#[test]
fn dropped_in_view_but_not_close_by_a_monster_is_kept_until_the_character_is_by_its_spot() {
    let d = Sample::new();
    let now = T0;
    let mobs = vec![mob(MOB_A, "West Mob", d.west, -18.0, 25.0, 1)];
    // The corridor: 13 m from the monster, its room in view.
    let (wx, wy, _) = d.mid(d.w1);

    let mut hunt = DungeonHunt {
        gone_near_m: 10.0,
        ..DungeonHunt::new()
    };
    hunt.start(LB, false);
    hunt.see(now, &d.graph, d.w1, wx, wy, 0.0);
    hunt.observe(now, &mobs, |_| true);
    hunt.observe(now + 1.0, NONE, |_| false);
    assert_eq!(
        hunt.remembered_count(),
        1,
        "dropped with its cell in view from 13 m (close by = 10 m): kept"
    );
    hunt.see(now + 6.0, &d.graph, d.w1, wx, wy, 0.0);
    hunt.observe(now + 6.0, NONE, |_| false);
    assert_eq!(
        hunt.remembered_count(),
        1,
        "and still kept after a while in view from there"
    );
    // By its spot: gone for good after a moment.
    let (rx, ry, _) = d.mid(d.west);
    hunt.see(now + 10.0, &d.graph, d.west, rx, ry, 0.0);
    hunt.observe(now + 10.0, NONE, |_| false);
    assert_eq!(hunt.remembered_count(), 1, "by its spot: not at once");
    hunt.see(now + 14.0, &d.graph, d.west, rx, ry, 0.0);
    hunt.observe(now + 14.0, NONE, |_| false);
    assert_eq!(
        hunt.remembered_count(),
        0,
        "by its spot a few seconds and it not back: forgotten"
    );

    // The same 13 m, but from another level: not close by.
    let mut up = started(false);
    up.see(now, &d.graph, d.w1, wx, wy, 10.0);
    up.observe(now, &mobs, |_| true);
    up.observe(now + 1.0, NONE, |_| false);
    assert_eq!(up.remembered_count(), 1, "10 m over it: kept");

    // Combat left it, its body is listed once more, then the client drops it: dead, however
    // far. One that goes long after combat left it is out of sight again.
    let mut kill = DungeonHunt {
        gone_near_m: 10.0,
        ..DungeonHunt::new()
    };
    kill.start(LB, false);
    kill.see(now, &d.graph, d.w1, wx, wy, 0.0);
    kill.observe(now, &mobs, |_| true);
    kill.observe(now + 1.0, NONE, |_| true);
    assert_eq!(kill.remembered_count(), 0, "left by combat: not remembered");
    kill.observe(now + 5.0, &mobs, |_| true);
    kill.observe(now + 6.0, NONE, |_| false);
    assert_eq!(
        kill.remembered_count(),
        0,
        "listed again and gone 5 s after combat left it: dead, not remembered"
    );
    kill.observe(now + 60.0, &mobs, |_| true);
    kill.observe(now + 61.0, NONE, |_| false);
    assert_eq!(
        kill.remembered_count(),
        1,
        "gone a minute after: out of sight, kept"
    );
}

#[test]
fn the_monster_walked_to_dropped_by_the_client_stays_the_goal_and_listed_again_is_the_monster() {
    let d = Sample::new();
    let mut now = T0;
    let mut hunt = started(false);
    let a = vec![mob(MOB_A, "West Mob", d.west, -18.0, 25.0, 1)];
    let at = d.start();
    d.see_from(&mut hunt, now, at);
    hunt.observe(now, &a, |_| true);
    let walk = d.walk(at);
    let me = d.mid(at);
    let dec = hunt.tick(now, &d.graph, &walk, at, me, &a, false, None);
    assert!(
        dec.act == Act::Walk && dec.goal.kind == GoalKind::Monster && dec.goal.id == MOB_A,
        "walking to the monster"
    );

    // The client drops it (its room isn't in view from the hall): the same goal, its last spot,
    // no walk laid again.
    now += 2.0;
    d.see_from(&mut hunt, now, at);
    hunt.observe(now, NONE, |_| false);
    let dec = hunt.tick(now, &d.graph, &walk, at, me, NONE, false, None);
    assert_eq!(dec.act, Act::Keep, "the walk goes on");
    let cur = hunt.current();
    assert!(
        cur.kind == GoalKind::LastSeen && cur.id == MOB_A && cur.cell == d.west,
        "to where it was last seen ({:?})",
        cur.kind
    );
    let dec = hunt.tick(now + 1.0, &d.graph, &walk, at, me, NONE, false, None);
    assert!(
        dec.act == Act::Keep && hunt.current().kind == GoalKind::LastSeen,
        "and on"
    );

    // Listed again, a few metres from where it was: the monster again, the walk laid to where it
    // is now.
    now += 4.0;
    let moved = vec![mob(MOB_A, "West Mob", d.west, -22.0, 30.0, 1)];
    hunt.observe(now, &moved, |_| true);
    let dec = hunt.tick(now, &d.graph, &walk, at, me, &moved, false, None);
    assert!(dec.act == Act::Walk && dec.replan, "the walk laid again");
    assert!(
        dec.goal.kind == GoalKind::Monster
            && dec.goal.id == MOB_A
            && (dec.goal.x - -22.0).abs() < 0.01,
        "to the monster, where it is now"
    );

    // Dropped again after it moved on: laid again to its last one.
    now += 2.0;
    let on = vec![mob(MOB_A, "West Mob", d.west, -12.0, 20.0, 1)];
    hunt.observe(now, &on, |_| true);
    now += 0.2;
    hunt.observe(now, NONE, |_| false);
    let dec = hunt.tick(now, &d.graph, &walk, at, me, NONE, false, None);
    assert!(
        dec.act == Act::Walk
            && dec.replan
            && dec.goal.kind == GoalKind::LastSeen
            && (dec.goal.x - -12.0).abs() < 0.01,
        "its last spot isn't where the walk ends: laid again ({:?}, {:?})",
        dec.act,
        dec.goal.kind
    );

    // There and it isn't: forgotten, the next goal.
    let here = (-12.0, 20.0, 0.0);
    now += 10.0;
    hunt.see(now, &d.graph, d.west, here.0, here.1, 0.0);
    let walk2 = d.walk(d.west);
    let dec = hunt.tick(now, &d.graph, &walk2, d.west, here, NONE, false, None);
    assert!(
        hunt.remembered_count() == 0 && dec.goal.kind != GoalKind::LastSeen,
        "at its spot and it isn't there: forgotten ({:?})",
        dec.goal.kind
    );
}

#[test]
fn a_remembered_monster_and_a_listed_one_the_listed_first_unless_much_farther() {
    let d = Sample::new();
    let now = T0;
    let both = vec![
        mob(MOB_A, "West Mob", d.west, -18.0, 25.0, 1),
        mob(MOB_B, "Side Mob", d.side, 45.0, 5.0, 1),
    ];
    let side = vec![both[1].clone()];

    // West Mob remembered (dropped, its room out of view), Side Mob listed.
    let fresh = |from: u32| {
        let mut h = started(false);
        d.see_from(&mut h, now, from);
        h.observe(now, &both, |_| true);
        h.observe(now + 1.0, &side, |_| false);
        assert_eq!(h.remembered_count(), 1, "the west one remembered");
        h
    };

    // From the hall's middle the two walks are about the same: the listed one.
    let mid = d.start();
    let walk_mid = d.walk(mid);
    let mut hunt = fresh(mid);
    let dec = hunt.tick(
        now + 1.0,
        &d.graph,
        &walk_mid,
        mid,
        d.mid(mid),
        &side,
        false,
        None,
    );
    assert!(
        dec.goal.kind == GoalKind::Monster && dec.goal.id == MOB_B,
        "about as far (west {:.0}, side {:.0}): the listed one ({:?})",
        walk_mid[&d.west],
        walk_mid[&d.side],
        dec.goal.kind
    );

    // From the hall's west edge the remembered one is much the nearer: it first.
    let edge = d.hall[0][2];
    let walk_edge = d.walk(edge);
    assert!(walk_edge[&d.west] + hunt.switch_shorter_yd < walk_edge[&d.side]);
    let mut hunt = fresh(mid);
    let dec = hunt.tick(
        now + 1.0,
        &d.graph,
        &walk_edge,
        edge,
        d.mid(edge),
        &side,
        false,
        None,
    );
    assert!(
        dec.goal.kind == GoalKind::LastSeen && dec.goal.id == MOB_A,
        "much the nearer: the remembered one ({:?})",
        dec.goal.kind
    );
    // ... unless the listed one is the higher priority.
    let mut hunt = fresh(mid);
    let boss = vec![mob(MOB_B, "Side Mob", d.side, 45.0, 5.0, 5)];
    let dec = hunt.tick(
        now + 1.0,
        &d.graph,
        &walk_edge,
        edge,
        d.mid(edge),
        &boss,
        false,
        None,
    );
    assert!(
        dec.goal.kind == GoalKind::Monster && dec.goal.id == MOB_B,
        "a higher priority listed one first, farther or not"
    );

    // On the way to the remembered one, the other is listed: it takes over only when its walk is
    // shorter by more than `switch_shorter_yd`.
    let corner = d.hall[2][0];
    let walk_corner = d.walk(corner);
    assert!(walk_corner[&d.side] + hunt.switch_shorter_yd < walk_corner[&d.west]);
    for near in [false, true] {
        let mut h = started(false);
        let west = vec![both[0].clone()];
        d.see_from(&mut h, now, mid);
        h.observe(now, &west, |_| true);
        h.observe(now + 1.0, NONE, |_| false);
        let dec = h.tick(
            now + 1.0,
            &d.graph,
            &walk_mid,
            mid,
            d.mid(mid),
            NONE,
            false,
            None,
        );
        assert_eq!(
            dec.goal.kind,
            GoalKind::LastSeen,
            "on the way to where it was last seen"
        );
        let at = if near { corner } else { mid };
        d.see_from(&mut h, now + 3.0, at);
        h.observe(now + 3.0, &side, |_| false);
        let walk = if near { &walk_corner } else { &walk_mid };
        let dec = h.tick(now + 3.0, &d.graph, walk, at, d.mid(at), &side, false, None);
        if near {
            assert!(
                dec.act == Act::Walk && dec.goal.kind == GoalKind::Monster && dec.goal.id == MOB_B,
                "the listed one much the nearer: it takes over ({:?})",
                dec.goal.kind
            );
        } else {
            assert!(
                dec.act == Act::Keep && h.current().kind == GoalKind::LastSeen,
                "about as far: kept, no turning round ({:?})",
                h.current().kind
            );
        }
    }

    // Two monsters, each listed only while the other isn't: the goal doesn't flip.
    let mut flip = started(false);
    let only_west = vec![both[0].clone()];
    d.see_from(&mut flip, now, mid);
    flip.observe(now, &only_west, |_| true);
    let dec = flip.tick(
        now,
        &d.graph,
        &walk_mid,
        mid,
        d.mid(mid),
        &only_west,
        false,
        None,
    );
    assert!(
        dec.goal.kind == GoalKind::Monster && dec.goal.id == MOB_A,
        "walking to the west one"
    );
    let mut changes = 0;
    for i in 1..=8 {
        let list = if i % 2 == 1 { &side } else { &only_west };
        let t = now + f64::from(i);
        d.see_from(&mut flip, t, mid);
        flip.observe(t, list, |_| false);
        let _ = flip.tick(t, &d.graph, &walk_mid, mid, d.mid(mid), list, false, None);
        if flip.current().id != MOB_A {
            changes += 1;
        }
    }
    assert_eq!(
        changes, 0,
        "the list flipping between the two: still on its way to the first"
    );
}

#[test]
fn at_a_monster_with_no_fight_it_is_left_and_a_walk_that_fails_leaves_the_goal() {
    let d = Sample::new();
    let mut hunt = started(false);
    let now = T0;
    let mobs = vec![mob(MOB_A, "West Mob", d.west, -18.0, 25.0, 1)];
    let walk = d.walk(d.start());
    let me = d.mid(d.start());
    let dec = hunt.tick(now, &d.graph, &walk, d.start(), me, &mobs, false, None);
    assert_eq!(dec.goal.id, MOB_A, "to the monster");
    // At it, no fight: kept for `no_fight_sec`, then left.
    let at = (-18.0, 25.5, 0.0);
    let walk_w = d.walk(d.west);
    let dec = hunt.tick(now, &d.graph, &walk_w, d.west, at, &mobs, false, None);
    assert_eq!(dec.act, Act::Keep, "at it: kept");
    let later = now + hunt.no_fight_sec + 0.5;
    let dec = hunt.tick(later, &d.graph, &walk_w, d.west, at, &mobs, false, None);
    assert_ne!(
        dec.goal.kind,
        GoalKind::Monster,
        "no fight for a while: left"
    );
    let notes = hunt.take_notes();
    assert!(
        notes.iter().any(|n| n.contains("no fight")),
        "and says so: {notes:?}"
    );

    // A walk that can't be laid: the goal is left, the next one chosen.
    let mut hunt2 = started(false);
    let _ = hunt2.tick(now, &d.graph, &walk, d.start(), me, &mobs, false, None);
    hunt2.goal_failed(now, "no walk laid");
    let dec = hunt2.tick(now, &d.graph, &walk, d.start(), me, &mobs, false, None);
    assert!(
        dec.goal.kind != GoalKind::Monster || dec.goal.id != MOB_A,
        "the failed monster isn't chosen again at once"
    );
}

// ── The rounds ──────────────────────────────────────────────────────────────────────────────

/// The look-outs walked at once (5 s each) until the hunt asks for something else: that decision
/// (`LookAll`).
fn look_all(hunt: &mut DungeonHunt, d: &Sample, now: &mut f64, at: &mut u32) -> Decision {
    for _ in 0..40 {
        d.see_from(hunt, *now, *at);
        hunt.observe(*now, NONE, |_| false);
        let walk = d.walk(*at);
        let dec = hunt.tick(*now, &d.graph, &walk, *at, d.mid(*at), NONE, false, None);
        if dec.goal.kind != GoalKind::Look {
            return dec;
        }
        *at = dec.goal.cell;
        *now += 5.0;
    }
    panic!("the look-outs never ended");
}

#[test]
fn rounds_go_back_to_where_a_monster_was_found_and_wait_there() {
    let d = Sample::new();
    for rounds in [false, true] {
        let mut hunt = started(rounds);
        let mut now = T0;
        // From the west corridor: a monster in the west room. It dies in view.
        d.see_from(&mut hunt, now, d.w1);
        hunt.observe(
            now,
            &[mob(MOB_A, "West Mob", d.west, -18.0, 25.0, 1)],
            |_| true,
        );
        assert_eq!(hunt.haunt_count(), 1, "where a monster is found is kept");
        assert_eq!(hunt.haunt_at(d.west).unwrap().live, 1, "one there");
        now += 10.0;
        d.see_from(&mut hunt, now, d.w1);
        hunt.observe(now, NONE, |_| false);
        let h = hunt.haunt_at(d.west).unwrap();
        assert!(
            h.live == 0 && h.empty_since == Some(now),
            "it died in view: its spot stands empty from then"
        );
        let killed_at = now;

        let mut at = d.w1;
        let dec = look_all(&mut hunt, &d, &mut now, &mut at);
        assert!(
            d.graph.keys().all(|c| hunt.is_seen(*c)),
            "what wasn't seen yet comes first (the spot isn't due for minutes)"
        );
        if !rounds {
            assert_eq!(dec.act, Act::Idle, "no rounds: nothing left");
            assert!(hunt.done(), "it waits, as before");
            continue;
        }
        assert_eq!(dec.act, Act::Walk, "rounds: a walk");
        assert_eq!(
            dec.goal.kind,
            GoalKind::Haunt,
            "to where the monster was found"
        );
        assert_eq!(dec.goal.cell, d.west, "the west room");
        assert!(!hunt.done(), "not done");
        let notes = hunt.take_notes();
        assert!(
            !notes.iter().any(|n| n.contains("looking again")),
            "the cells without monsters aren't looked at again: {notes:?}"
        );

        // There before it is due: it waits at it.
        let spot = (-18.0, 25.0, 0.0);
        let walk_w = d.walk(d.west);
        now += 20.0;
        hunt.see(now, &d.graph, d.west, spot.0, spot.1, f64::NAN);
        hunt.observe(now, NONE, |_| false);
        let dec = hunt.tick(now, &d.graph, &walk_w, d.west, spot, NONE, false, None);
        assert_eq!(
            dec.act,
            Act::Keep,
            "there before it is due: kept (it waits at it)"
        );

        // Due, and the room in view is empty: due later. Nothing else to go to: it stays.
        let before = hunt.respawn_sec(hunt.haunt_at(d.west).unwrap());
        assert!(
            (before - hunt.default_respawn_sec).abs() < 1e-9,
            "never seen to come back: the default"
        );
        now = killed_at + before + 1.0;
        hunt.see(now, &d.graph, d.west, spot.0, spot.1, f64::NAN);
        hunt.observe(now, NONE, |_| false);
        let dec = hunt.tick(now, &d.graph, &walk_w, d.west, spot, NONE, false, None);
        let after = hunt.respawn_sec(hunt.haunt_at(d.west).unwrap());
        assert!(
            after > before,
            "due and empty: due later ({before} s -> {after} s)"
        );
        assert!(
            dec.act == Act::Keep && dec.goal.kind == GoalKind::Haunt,
            "still its goal, no walk laid again ({:?} {:?})",
            dec.act,
            dec.goal.kind
        );

        // A quarter of an hour on, due and empty again, the next time minutes off: the cells
        // seen that long ago are looked at meanwhile.
        now = killed_at + 1000.0;
        let _ = hunt.take_notes();
        hunt.see(now, &d.graph, d.west, spot.0, spot.1, f64::NAN);
        hunt.observe(now, NONE, |_| false);
        let dec = hunt.tick(now, &d.graph, &walk_w, d.west, spot, NONE, false, None);
        assert_eq!(
            dec.goal.kind,
            GoalKind::Look,
            "time to spare: a look at what was seen long ago"
        );
        let notes = hunt.take_notes();
        assert!(
            notes
                .iter()
                .any(|n| n.contains("looking again while nothing is due back")),
            "and says so: {notes:?}"
        );
    }
}

#[test]
fn rounds_learn_how_long_a_spot_takes_to_fill_again() {
    let d = Sample::new();
    let mut hunt = started(true);
    let mut now = T0;
    let west = |id: u32| vec![mob(id, "West Mob", d.west, -18.0, 25.0, 1)];
    d.see_from(&mut hunt, now, d.w1);
    hunt.observe(now, &west(MOB_A), |_| true);
    now += 10.0;
    d.see_from(&mut hunt, now, d.w1);
    hunt.observe(now, NONE, |_| false);
    let k1 = now;

    // Due (300 s) and seen empty from the corridor: it takes longer than that.
    now = k1 + 301.0;
    d.see_from(&mut hunt, now, d.w1);
    hunt.observe(now, NONE, |_| false);
    let walk = d.walk(d.w1);
    let _ = hunt.tick(now, &d.graph, &walk, d.w1, d.mid(d.w1), NONE, false, None);
    let h = hunt.haunt_at(d.west).unwrap();
    assert!(
        (h.lo_sec - 301.0).abs() < 0.01 && (hunt.respawn_sec(h) - 301.0 * 1.25).abs() < 0.01,
        "seen empty at 301 s: due a quarter later (lo {}, {} s)",
        h.lo_sec,
        hunt.respawn_sec(h)
    );

    // Another monster there 400 s after the kill: it takes 400 s at most; the guess is between.
    now = k1 + 400.0;
    d.see_from(&mut hunt, now, d.w1);
    hunt.observe(now, &west(MOB_B), |_| true);
    let h = hunt.haunt_at(d.west).unwrap();
    assert!(
        h.live == 1 && (h.hi_sec - 400.0).abs() < 0.01,
        "found full again 400 s after (hi {})",
        h.hi_sec
    );
    assert!(
        (hunt.respawn_sec(h) - 350.5).abs() < 0.01,
        "between seen empty (301) and found full (400): {}",
        hunt.respawn_sec(h)
    );
    assert!(hunt.due_at(h).is_none(), "one there: nothing due");

    // It dies; the next is there 120 s later, sooner than the spot was once seen empty: that
    // wait is dropped.
    now += 10.0;
    d.see_from(&mut hunt, now, d.w1);
    hunt.observe(now, NONE, |_| false);
    now += 120.0;
    d.see_from(&mut hunt, now, d.w1);
    hunt.observe(now, &west(MOB_C), |_| true);
    let h = hunt.haunt_at(d.west).unwrap();
    assert!(
        h.lo_sec == 0.0 && (h.hi_sec - 120.0).abs() < 0.01,
        "back after 120 s (lo {}, hi {})",
        h.lo_sec,
        h.hi_sec
    );
    assert!(
        (hunt.respawn_sec(h) - 96.0).abs() < 0.01,
        "gone back to a little sooner than that: {}",
        hunt.respawn_sec(h)
    );

    // The same monster left out by combat for a moment and back: no respawn.
    now += 5.0;
    hunt.observe(now, NONE, |_| true);
    assert_eq!(
        hunt.haunt_at(d.west).unwrap().live,
        0,
        "left out: not counted there"
    );
    now += 5.0;
    hunt.observe(now, &west(MOB_C), |_| true);
    let h = hunt.haunt_at(d.west).unwrap();
    assert!(
        h.live == 1 && (h.hi_sec - 120.0).abs() < 0.01 && h.found == 3,
        "the same one back: no respawn learnt (hi {}, found {})",
        h.hi_sec,
        h.found
    );
}

#[test]
fn rounds_dont_count_a_monster_and_the_one_in_its_place_as_a_pair() {
    let d = Sample::new();
    let mid = d.hall[1][1];
    let walk = d.walk(mid);
    assert!(walk[&d.nook] < walk[&d.side]);
    let side = |id| mob(id, "Side Mob", d.side, 45.0, 5.0, 1);
    let run = |second: &[HuntMonster]| {
        let mut hunt = started(true);
        // Explore the sample dungeon first so there are no new cells to scout.
        for &cell in d.graph.keys() {
            d.see_from(&mut hunt, T0, cell);
        }
        d.see_from(&mut hunt, T0, d.c2);
        let nook = mob(MOB_C, "Nook Mob", d.nook, 15.0, 52.0, 1);
        hunt.observe(T0, &[nook], |_| false);
        hunt.observe(T0 + 1.0, NONE, |id| id == MOB_C);

        d.see_from(&mut hunt, T0 + 2.0, d.e1);
        hunt.observe(T0 + 2.0, &[side(MOB_A)], |_| false);
        // If A is missing it is confirmed gone, not just out of sight.
        hunt.observe(T0 + 3.0, second, |id| id == MOB_A);
        let h = hunt.haunt_at(d.side).unwrap();
        let (live, peak) = (h.live, h.max_live);
        assert!(h.empty_since.is_none());
        assert!(h.hi_sec == 0.0, "no empty interval was observed");
        hunt.observe(T0 + 4.0, NONE, |_| true);

        // Both rooms are due. No first-hop penalty or pending monster targets.
        let now = T0 + 400.0;
        d.see_from(&mut hunt, now, mid);
        hunt.observe(now, NONE, |_| false);
        let goal = hunt
            .tick(now, &d.graph, &walk, mid, d.mid(mid), NONE, false, None)
            .goal;
        assert_eq!(goal.kind, GoalKind::Haunt);
        let room = match goal.cell {
            c if c == d.nook => "near nook",
            c if c == d.side => "far side room",
            c => panic!("unexpected destination {c:08X}"),
        };
        (live, peak, room, goal.gain)
    };

    // Repeated sighting, genuine pair, then a replacement in a single update.
    assert_eq!(run(&[side(MOB_A)]), (1, 1, "near nook", 1));
    assert_eq!(run(&[side(MOB_A), side(MOB_B)]), (2, 2, "far side room", 2));
    assert_eq!(run(&[side(MOB_B)]), (1, 1, "near nook", 1));
}

#[test]
fn rounds_of_two_spots_due_take_the_one_straight_on() {
    let d = Sample::new();
    let (mid, north) = (d.hall[1][1], d.hall[1][2]);
    for hops in [true, false] {
        let mut hunt = started(true);
        let mut now = T0;
        for &c in d.graph.keys() {
            d.see_from(&mut hunt, now, c);
        }
        // One found and killed in the nook (seen from its corridor), one in the side room.
        d.see_from(&mut hunt, now, d.c2);
        hunt.observe(
            now,
            &[mob(MOB_A, "Nook Mob", d.nook, 15.0, 52.0, 1)],
            |_| true,
        );
        hunt.observe(now + 1.0, NONE, |_| false);
        d.see_from(&mut hunt, now, d.e1);
        hunt.observe(
            now + 2.0,
            &[mob(MOB_B, "Side Mob", d.side, 45.0, 5.0, 1)],
            |_| true,
        );
        hunt.observe(now + 3.0, NONE, |_| false);
        assert_eq!(hunt.haunt_count(), 2, "two spots");

        // Both due. In the hall's middle, come down from its north cell (the nook's way).
        now += 400.0;
        d.see_from(&mut hunt, now, north);
        d.see_from(&mut hunt, now, mid);
        hunt.observe(now, NONE, |_| false);
        let mut hop = BTreeMap::new();
        let walk = walk_distances_from(&d.graph, mid, None, Some(&mut hop));
        assert!(walk[&d.nook] < walk[&d.side], "the nook is the nearer");
        assert!(
            hop[&d.nook] == north && hop[&d.side] != north,
            "and its walk starts back north; the side room's doesn't"
        );
        let dec = hunt.tick(
            now,
            &d.graph,
            &walk,
            mid,
            d.mid(mid),
            NONE,
            false,
            hops.then_some(&hop),
        );
        assert_eq!(dec.goal.kind, GoalKind::Haunt, "a spot due");
        if hops {
            assert_eq!(
                dec.goal.cell, d.side,
                "straight on: the side room, though the nook is a little nearer"
            );
        } else {
            assert_eq!(
                dec.goal.cell, d.nook,
                "the way it came not known: the nearer"
            );
        }
    }
}

#[test]
fn rounds_with_no_monster_found_keep_looking_as_the_rooms_get_old() {
    let d = Sample::new();
    let mut hunt = started(true);
    let mut now = T0;
    let mut at = d.start();
    for round in 0..5 {
        let dec = look_all(&mut hunt, &d, &mut now, &mut at);
        assert_eq!(
            dec.act,
            Act::Idle,
            "round {round}: everything looked at a moment ago, nothing to go to yet"
        );
        now += hunt.relook_after_sec + 20.0;
        d.see_from(&mut hunt, now, at);
        hunt.observe(now, NONE, |_| false);
        let walk = d.walk(at);
        let dec = hunt.tick(now, &d.graph, &walk, at, d.mid(at), NONE, false, None);
        assert_eq!(
            dec.goal.kind,
            GoalKind::Look,
            "round {round}: the rooms are old: looked at again"
        );
        assert!(!hunt.done(), "not done");
    }
    assert_eq!(
        hunt.relooks(),
        0,
        "none of them one of the plain hunt's two"
    );
}

#[test]
fn the_simulated_look_outs_see_every_reachable_cell() {
    // `SimulateLooks`: walked cell by cell along each walk, seeing from each cell on the way.
    let d = Sample::new();
    let mut hunt = started(false);
    let mut now = T0;
    let reach = d.walk(d.start());
    let mut at = d.start();
    let mut goal = Goal::nothing();
    let mut path: Vec<u32> = Vec::new();
    let mut step0 = 0;
    let mut walks = 0;
    for _ in 0..20_000 {
        let (x, y, z) = d.mid(at);
        hunt.see(now, &d.graph, at, x, y, f64::NAN);
        let walk = d.walk(at);
        let dec = hunt.tick(now, &d.graph, &walk, at, (x, y, z), NONE, false, None);
        if dec.act == Act::Idle {
            break;
        }
        if dec.act == Act::Walk {
            goal = dec.goal;
            walks += 1;
            path = find_path(at, goal.cell, &d.graph, None);
            step0 = 0;
        }
        if step0 + 1 >= path.len() {
            at = goal.cell;
            path.clear();
            continue;
        }
        step0 += 1;
        at = path[step0];
        now += 2.5;
    }
    let seen = reach.keys().filter(|c| hunt.is_seen(**c)).count();
    assert_eq!(seen, reach.len(), "every reachable cell seen");
    assert!(walks <= 6, "in fewer walks than rooms: {walks}");
}

#[test]
fn the_goals_are_described_as_rynthai_describes_them() {
    let g = |kind, id, name: &str| Goal {
        kind,
        id,
        cell: 0x7E7E_0105,
        name: name.to_owned(),
        ..Goal::nothing()
    };
    assert_eq!(
        describe(&g(GoalKind::Monster, MOB_A, "Drudge")),
        "'Drudge' 0x80E0F001 in 7E7E0105"
    );
    assert_eq!(
        describe(&g(GoalKind::LastSeen, MOB_A, "Drudge")),
        "where 'Drudge' 0x80E0F001 was last seen, 7E7E0105"
    );
    assert_eq!(describe(&g(GoalKind::Look, 0, "")), "a look from 7E7E0105");
    assert_eq!(
        describe(&g(GoalKind::Haunt, 0, "Drudge")),
        "where 'Drudge' is found, 7E7E0105"
    );
    assert_eq!(describe(&Goal::nothing()), "nothing");
    assert_eq!(GoalKind::LastSeen.word(), "lastseen");
}

// ── The travel's half ───────────────────────────────────────────────────────────────────────

fn hunt_ask(cell: u32, at: (f64, f64, f64), h: HuntAsk) -> PatrolAsk {
    let mut ask = PatrolAsk::new(cell, at.0, at.1, at.2);
    ask.route = Some(super::super::route_maker::RouteAsk::Hunt(h));
    ask
}

fn answer_of(o: &super::super::patrol::PatrolOutcome) -> &HuntAnswer {
    match o.route.as_deref() {
        Some(RouteAnswer::Hunt(a)) => a,
        other => panic!("no hunt answer: {other:?} ({:?})", o.result),
    }
}

#[test]
fn the_travel_answers_the_walking_distances_and_the_cells_once() {
    let d = Sample::new();
    let m = d.map();
    let ask = hunt_ask(
        d.start(),
        d.mid(d.start()),
        HuntAsk {
            want_graph: true,
            ..HuntAsk::default()
        },
    );
    let o = super::super::patrol::try_build_dun_patrol(&ask, Some(&m), None);
    let a = answer_of(&o);
    assert_eq!(a.start_cell, d.start());
    assert!(
        a.graph.as_ref().is_some_and(|g| g.len() == d.graph.len()),
        "the cells with their visible lists, asked for"
    );
    for c in d.graph.keys() {
        assert!(
            a.walk.contains_key(c),
            "{c:08X} can be walked to (on floor {})",
            a.on_floor
        );
    }
    assert!(a.walk[&d.west] > a.walk[&d.w1], "farther is farther");
    assert_eq!(
        a.first_hop.get(&d.nook),
        Some(&d.hall[1][2]),
        "the nook's walk starts north"
    );
    assert!(a.lay.is_none(), "no walk asked for");

    let again = hunt_ask(d.start(), d.mid(d.start()), HuntAsk::default());
    let o = super::super::patrol::try_build_dun_patrol(&again, Some(&m), None);
    assert!(
        answer_of(&o).graph.is_none(),
        "not asked for: not sent again"
    );
}

#[test]
fn the_travel_closes_a_shut_door_and_lays_the_walk_to_a_goal() {
    let d = Sample::new();
    let m = d.map();
    // A door shut to the character in the west corridor's opening onto the hall.
    let door = DoorCandidate {
        sighting: DoorSighting {
            id: 0x7E7E_9003,
            name: "Door".to_owned(),
            cell: d.w1,
            x: 0.0,
            y: 25.0,
            z: 0.0,
            facing: None,
            open: false,
            puzzle: false,
            usable: -1,
        },
        why: "a lever opens it".to_owned(),
    };
    let ask = hunt_ask(
        d.start(),
        d.mid(d.start()),
        HuntAsk {
            door_candidates: vec![door],
            lay: Some((45.0, 5.0, 0.0)),
            ..HuntAsk::default()
        },
    );
    let o = super::super::patrol::try_build_dun_patrol(&ask, Some(&m), None);
    let a = answer_of(&o);
    let placed = &a.doors_placed;
    assert_eq!(placed.len(), 1);
    assert!(!placed[0].1.is_empty(), "the door stands in an opening");
    assert!(
        !a.walk.contains_key(&d.west) && !a.walk.contains_key(&d.w1),
        "behind the shut door is not walked to"
    );
    let walk = match &a.lay {
        Some(Ok(w)) => w,
        other => panic!("no walk laid: {other:?}"),
    };
    let last = walk.route.points.last().unwrap();
    assert!(
        (last.x - 45.0).abs() < 0.01 && (last.y - 5.0).abs() < 0.01,
        "ends at the goal"
    );
    assert_eq!(walk.cells.len(), walk.route.points.len());
    assert_eq!(walk.cells.last(), Some(&d.side), "in the side room");
    assert!(
        walk.route
            .points
            .first()
            .is_some_and(|p| (p.x - 15.0).abs() > 0.01 || (p.y - 15.0).abs() > 0.01),
        "the character's own spot left out"
    );

    // A goal behind the door can't be walked to: why.
    let ask = hunt_ask(
        d.start(),
        d.mid(d.start()),
        HuntAsk {
            closed: placed[0].1.clone(),
            lay: Some((-18.0, 25.0, 0.0)),
            ..HuntAsk::default()
        },
    );
    let o = super::super::patrol::try_build_dun_patrol(&ask, Some(&m), None);
    assert!(
        matches!(&answer_of(&o).lay, Some(Err(_))),
        "behind the shut door: no walk"
    );
}

#[test]
fn a_shut_door_that_is_the_only_way_out_is_walked_at_only_where_its_lock_is_tried() {
    let d = Sample::new();
    let m = d.map();
    let shut = BTreeSet::from([edge_key(d.west, d.w1)]);
    let ask = |closed: &BTreeSet<u64>, doors: Option<&BTreeSet<u64>>| {
        let h = HuntAsk {
            closed: closed.clone(),
            doors: doors.cloned(),
            lay: Some((45.0, 5.0, 0.0)),
            ..HuntAsk::default()
        };
        let ask = hunt_ask(d.west, d.mid(d.west), h);
        super::super::patrol::try_build_dun_patrol(&ask, Some(&m), None)
    };
    let open = ask(&BTreeSet::new(), Some(&BTreeSet::new()));
    assert!(matches!(&answer_of(&open).lay, Some(Ok(_))), "no door shut");
    let tried = ask(&shut, None);
    assert!(
        matches!(&answer_of(&tried).lay, Some(Ok(_))),
        "Auto-Unlock Doors on: up to the door again"
    );
    let left = ask(&shut, Some(&shut));
    let a = answer_of(&left);
    assert!(
        a.walk.contains_key(&d.west) && !a.walk.contains_key(&d.w1),
        "only its own room is walked: {:?}",
        a.walk
    );
    assert!(matches!(&a.lay, Some(Err(_))), "no walk through the door");
}

#[test]
fn the_travel_keeps_the_walks_out_of_a_portal() {
    let d = Sample::new();
    let m = d.map();
    let mut ask = hunt_ask(
        d.start(),
        d.mid(d.start()),
        HuntAsk {
            lay: Some((47.0, 12.0, 0.0)),
            ..HuntAsk::default()
        },
    );
    let mut p = PatrolPortal::new(0x7E7E_9002, "Portal to the Depths", 45.0, 5.0, 0.0);
    p.cell = d.side;
    let r = p.radius;
    ask.portals = vec![p];
    let o = super::super::patrol::try_build_dun_patrol(&ask, Some(&m), None);
    let a = answer_of(&o);
    assert!(
        a.walk.contains_key(&d.side),
        "the side room is walked to, round the portal"
    );
    let walk = match &a.lay {
        Some(Ok(w)) => w,
        other => panic!("no walk laid: {other:?}"),
    };
    for q in &walk.route.points {
        let off = ((q.x - 45.0).powi(2) + (q.y - 5.0).powi(2)).sqrt();
        assert!(
            off >= r - 0.05,
            "a point {off:.2} m from the portal (keep-out {r})"
        );
    }
}

#[test]
fn the_travel_refuses_outdoors() {
    let d = Sample::new();
    let m = d.map();
    let ask = hunt_ask(LB << 16 | 0x0021, (100.0, 100.0, 0.0), HuntAsk::default());
    let o = super::super::patrol::try_build_dun_patrol(&ask, Some(&m), None);
    assert!(matches!(
        o.result,
        Err((super::super::patrol::DunBuildRefusal::NotInDungeon, _))
    ));
    assert!(o.route.is_none());
}
