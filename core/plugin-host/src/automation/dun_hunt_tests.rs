//! The dungeon hunt's decisions over a scripted world and scripted answers from the travel: the
//! start and the walk to a monster, the wait with nothing left, the rounds, the Dungeon Patrol
//! that follows the monsters (asked for again, out of the dungeon and into the next), the end
//! when another route takes over, the next walk at once after a fight and a shut door. Ported in
//! part from RynthAi's `DunHuntTests` (`PluginStartWalk`, `PluginRounds`, `PluginMonsterPatrol`,
//! `PluginMonsterPatrolFollows`, `PluginMonsterPatrolPolicy`, `PluginEnds`,
//! `PluginNextWalkAtOnce`, `PluginShutDoor`), whose dungeon map is the travel's here.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use pyreal_navigation::dungeon::explore_run::DoorSighting;
use pyreal_navigation::dungeon::hazards::HazardStore;
use pyreal_navigation::dungeon::options::DungeonPatrolOptions;
use pyreal_navigation::dungeon::{
    Graph, HuntWalk, Node, PatrolAsk, PatrolPoint, PatrolPortal, RouteShape,
};

use super::super::dun_patrol::PatrolWorld;
use super::*;

const LB: u32 = 0x5756;
const LB2: u32 = 0x5757;
const OUTDOOR_CELL: u32 = 0xC4B6_0002;
const MOB: u32 = 0x80E0_F001;
const DOOR: u32 = 0x7000_0001;
const DOOR_EDGE: u64 = 0x0101_0102;

const fn cell_in(lb: u32, n: u32) -> u32 {
    (lb << 16) | (0x0100 + n)
}

const fn cell(n: u32) -> u32 {
    cell_in(LB, n)
}

/// What the client knows, as a test sets it.
#[derive(Debug, Default)]
struct Scripted {
    doors: RefCell<Vec<DoorSighting>>,
}

impl PatrolWorld for Scripted {
    fn portals(&self) -> Vec<PatrolPortal> {
        Vec::new()
    }
    fn things(&self, _landblock: u16) -> Vec<pyreal_navigation::dungeon::DoorwayThing> {
        Vec::new()
    }
    fn textures(&self) -> Vec<u32> {
        Vec::new()
    }
    fn doors(&self) -> Vec<DoorSighting> {
        self.doors.borrow().clone()
    }
}

#[derive(Debug, Default)]
struct NoStore;

impl HazardStore for NoStore {
    fn load(&self, _block: u16) -> Vec<u32> {
        Vec::new()
    }
    fn append(&self, _block: u16, _cell: u32) {}
    fn remove_cell(&self, _block: u16, _cell: u32) {}
}

/// The middle of cell `c`: a row of 10 m cells along x.
fn mid(c: u32) -> Place {
    Place {
        cell: c,
        x: 10.0 * f32::from(u16::try_from(c & 0xFF).unwrap_or(0)),
        y: -20.0,
        z: 0.0,
    }
}

/// A row of `n` cells of `lb`, each seeing the next ones (`all`: each sees every other).
fn row(lb: u32, n: u32, all: bool) -> Graph {
    (0..n)
        .map(|i| {
            let c = cell_in(lb, i);
            let mut neighbors = Vec::new();
            if i > 0 {
                neighbors.push(cell_in(lb, i - 1));
            }
            if i + 1 < n {
                neighbors.push(cell_in(lb, i + 1));
            }
            let visible = if all {
                (0..n).filter(|&j| j != i).map(|j| cell_in(lb, j)).collect()
            } else {
                neighbors.clone()
            };
            (
                c,
                Node {
                    cell: c,
                    x: f64::from(10 * i),
                    y: -20.0,
                    z: 0.0,
                    neighbors,
                    visible: Some(visible),
                    on_floor: false,
                },
            )
        })
        .collect()
}

/// The travel's walking distances from cell `from` over a row: 10 m a cell.
fn walks(graph: &Graph, from: u32, with_graph: bool) -> PatrolOutcome {
    let base = from & 0xFF;
    let walk: BTreeMap<u32, f64> = graph
        .keys()
        .map(|&c| (c, 10.0 * f64::from((c & 0xFF).abs_diff(base))))
        .collect();
    let first_hop = graph
        .keys()
        .filter(|&&c| c != from)
        .map(|&c| {
            let next = if c & 0xFF > base { from + 1 } else { from - 1 };
            (c, next)
        })
        .collect();
    let answer = HuntAnswer {
        graph: with_graph.then(|| graph.clone()),
        start_cell: from,
        walk,
        first_hop,
        ..HuntAnswer::default()
    };
    answered(answer)
}

fn answered(answer: HuntAnswer) -> PatrolOutcome {
    PatrolOutcome {
        result: Err((DunBuildRefusal::Other, String::new())),
        log: Vec::new(),
        cells: Vec::new(),
        stuck: None,
        explore: None,
        route: Some(Box::new(RouteAnswer::Hunt(Box::new(answer)))),
    }
}

/// The walk laid from `from` to `to` along the row.
fn laid(from: u32, to: u32) -> PatrolOutcome {
    let (a, b) = (from & 0xFF, to & 0xFF);
    let steps: Vec<u32> = if b >= a {
        (a + 1..=b).collect()
    } else {
        (b..a).rev().collect()
    };
    let lb = to >> 16;
    let points: Vec<PatrolPoint> = steps
        .iter()
        .map(|&n| PatrolPoint {
            x: f64::from(10 * n),
            y: -20.0,
            z: 0.0,
            doorway: false,
            id: n,
        })
        .collect();
    let cells = steps.iter().map(|&n| cell_in(lb, n)).collect();
    answered(HuntAnswer {
        lay: Some(Ok(HuntWalk {
            route: LaidRoute {
                shape: RouteShape::Once,
                points,
            },
            cells,
            metres: 10.0 * f64::from(a.abs_diff(b)),
        })),
        ..HuntAnswer::default()
    })
}

fn drudge(c: u32) -> HuntMonster {
    let at = mid(c);
    HuntMonster {
        id: MOB,
        name: "Drudge".to_owned(),
        cell: c,
        x: f64::from(at.x),
        y: f64::from(at.y),
        z: 0.0,
        priority: 1,
    }
}

/// The world as the hunt reads it.
struct Rig {
    world: Rc<Scripted>,
    hunt: DunHunt,
    patrol: DunPatrol,
    now: i64,
    here: u32,
    running: bool,
    flag: bool,
    route: Option<Arc<Route>>,
    finished: bool,
    busy: bool,
    deaths: u32,
    unlock: bool,
    monsters: Vec<HuntMonster>,
    asked: u64,
    last_ask: Option<PatrolAsk>,
    said: Vec<String>,
}

impl Rig {
    fn new() -> Self {
        Self {
            world: Rc::new(Scripted::default()),
            hunt: DunHunt::default(),
            patrol: DunPatrol::default(),
            now: 1_000,
            here: cell(0),
            running: false,
            flag: false,
            route: None,
            finished: false,
            busy: false,
            deaths: 0,
            unlock: false,
            monsters: Vec::new(),
            asked: 0,
            last_ask: None,
            said: Vec::new(),
        }
    }

    fn facts<'a>(&self, world: &'a Scripted) -> Facts<'a> {
        Facts {
            now_ms: self.now,
            here: Some(if self.here == OUTDOOR_CELL {
                Place {
                    cell: OUTDOOR_CELL,
                    x: 100.0,
                    y: 100.0,
                    z: 0.0,
                }
            } else {
                mid(self.here)
            }),
            portaling: false,
            running: self.running,
            route_on: self.running,
            flag: self.flag,
            hunt_route: self.route.clone(),
            nav_path: String::new(),
            options: DungeonPatrolOptions::DEFAULT,
            portal_radius: 3.0,
            deaths: self.deaths,
            keep_after_death: false,
            unlock_doors: self.unlock,
            given_up: Vec::new(),
            world,
        }
    }

    fn hunt_facts(&self) -> HuntFacts {
        HuntFacts {
            monsters: self.monsters.clone(),
            known: BTreeSet::new(),
            busy: self.busy,
            finished: self.finished,
            given_up_doors: BTreeSet::new(),
            follows_monsters: true,
            area_hunt: false,
        }
    }

    /// What the host does with what the hunt asked for, as `patrol_do` does it.
    fn host(&mut self, dos: &[Do]) {
        for d in dos {
            match d {
                Do::Ask(ask) => {
                    self.asked += 1;
                    self.hunt.asked_as(self.asked);
                    self.last_ask = Some((**ask).clone());
                }
                Do::Install { route, .. } => {
                    self.route = Some(Arc::clone(route));
                    self.finished = false;
                }
                Do::TurnOn | Do::Route(true) => self.running = true,
                Do::Clear(r) => {
                    if self.route.as_ref().is_some_and(|x| Arc::ptr_eq(x, r)) {
                        self.route = None;
                    }
                }
                Do::Flag(on) => self.flag = *on,
                Do::Say(line) => self.said.push(line.clone()),
                _ => {}
            }
        }
    }

    fn tick(&mut self) -> Vec<Do> {
        let x = self.hunt_facts();
        let world = Rc::clone(&self.world);
        let f = self.facts(&world);
        let dos = self.hunt.tick(&f, &x, &mut self.patrol, &NoStore);
        self.host(&dos);
        dos
    }

    fn answer(&mut self, outcome: &PatrolOutcome) -> Vec<Do> {
        let x = self.hunt_facts();
        let world = Rc::clone(&self.world);
        let f = self.facts(&world);
        let dos = self
            .hunt
            .answered(self.asked, outcome, &f, &x, &mut self.patrol, &NoStore);
        self.host(&dos);
        dos
    }

    fn word(&mut self, w: &str) -> Vec<Do> {
        let words: Vec<String> = w.split_whitespace().map(str::to_owned).collect();
        let dos = self.hunt.word(&words);
        self.host(&dos);
        dos
    }

    fn hunt_ask(&self) -> HuntAsk {
        match self.last_ask.as_ref().and_then(|a| a.route.clone()) {
            Some(RouteAsk::Hunt(h)) => h,
            other => panic!("no hunt ask: {other:?}"),
        }
    }

    /// The hunt started by `w` (or the Patrol key with `w` empty) over `graph`: the start's ask
    /// answered.
    fn start(&mut self, w: Option<&str>, graph: &Graph) -> Vec<Do> {
        match w {
            Some(w) => {
                self.word(w);
            }
            None => self.hunt.want_patrol(),
        }
        let before = self.asked;
        self.tick();
        assert_eq!(self.asked, before + 1, "the travel asked: {:?}", self.said);
        assert!(self.hunt_ask().want_graph, "the map wanted with the start");
        self.answer(&walks(graph, self.here, true))
    }

    fn info(&self) -> serde_json::Value {
        serde_json::from_str(&self.hunt.info_json()).expect("json")
    }
}

fn says(dos: &[Do], part: &str) -> bool {
    dos.iter()
        .any(|d| matches!(d, Do::Say(l) if l.contains(part)))
}

fn asks(dos: &[Do]) -> usize {
    dos.iter().filter(|d| matches!(d, Do::Ask(_))).count()
}

#[test]
fn the_hunt_walks_to_the_monster_says_so_and_stops() {
    let mut r = Rig::new();
    let graph = row(LB, 5, false);
    r.monsters = vec![drudge(cell(3))];
    let dos = r.start(Some(""), &graph);
    assert!(
        says(&dos, "Dungeon hunt on: to the nearest monster on foot"),
        "{dos:?}"
    );
    assert!(says(&dos, "kept out of 0 portal(s)"), "{dos:?}");
    assert!(r.running, "the macro and the route walk on");
    assert!(
        dos.iter()
            .any(|d| matches!(d, Do::Install { route, .. } if route.points.is_empty())),
        "the route walk held with an empty route"
    );
    // The decision at once: a walk to the monster asked for.
    assert_eq!(asks(&dos), 1, "{dos:?}");
    assert_eq!(r.hunt_ask().lay, Some((30.0, -20.0, 0.0)), "to the monster");
    let dos = r.answer(&laid(cell(0), cell(3)));
    let route = r.route.clone().expect("a walk installed");
    assert_eq!(route.name, ROUTE_NAME);
    assert_eq!(route.kind, RouteKind::Once);
    assert_eq!(route.points.len(), 3, "{dos:?}");
    assert!(
        r.hunt.walks(Some(&route)),
        "the door opener sees it as the hunt's walk"
    );
    let info = r.info();
    assert_eq!(info["state"], 1, "{info}");
    assert_eq!(info["goal"], "monster");
    assert_eq!(info["target"], format!("{MOB:08X}"));
    assert_eq!(info["walks"], 1);
    assert!(info["seen"].as_u64().unwrap_or(0) >= 2, "{info}");
    let status = r.word("status");
    assert!(says(&status, "going to 'Drudge'"), "{status:?}");

    let dos = r.word("stop");
    assert!(says(&dos, "Dungeon hunt off (you stopped it)"), "{dos:?}");
    assert!(r.route.is_none(), "its route taken off");
    assert_eq!(r.info()["state"], 4);
    assert!(says(&r.word("stop"), "nothing to stop"));
}

#[test]
fn with_nothing_left_it_waits_and_says_so_once() {
    let mut r = Rig::new();
    let graph = row(LB, 3, true);
    let dos = r.start(Some("start"), &graph);
    assert!(
        says(&dos, "nothing left it can find here (3 cell(s) seen)"),
        "{dos:?}"
    );
    assert_eq!(r.info()["state"], 3);
    // Decided again: no line again.
    r.now += 1_000;
    let dos = r.tick();
    assert_eq!(asks(&dos), 1, "the next decision asked for: {dos:?}");
    let dos = r.answer(&walks(&graph, r.here, false));
    assert!(!says(&dos, "nothing left"), "said once: {dos:?}");
    assert!(!r.hunt_ask().want_graph, "the map isn't wanted twice");
    // A monster coming into view starts it again.
    r.now += 1_000;
    r.monsters = vec![drudge(cell(2))];
    r.tick();
    r.answer(&walks(&graph, r.here, false));
    assert_eq!(r.hunt_ask().lay, Some((20.0, -20.0, 0.0)), "to the monster");
    assert!(!r.hunt_ask().want_graph);
    r.answer(&laid(cell(0), cell(2)));
    assert_eq!(r.info()["state"], 1, "hunting again");
}

#[test]
fn the_rounds_go_back_to_where_the_monster_was_found_and_never_wait() {
    let mut r = Rig::new();
    let graph = row(LB, 3, true);
    r.monsters = vec![drudge(cell(2))];
    let dos = r.start(Some("rounds"), &graph);
    assert!(says(&dos, "it never waits"), "{dos:?}");
    assert_eq!(r.info()["rounds"], true);
    r.answer(&laid(cell(0), cell(2)));
    // It dies in view; it waits at the spot for it to be back.
    r.here = cell(2);
    r.monsters.clear();
    r.now += 10_000;
    r.tick();
    r.answer(&walks(&graph, r.here, false));
    let info = r.info();
    assert_eq!(info["haunts"], 1, "{info}");
    assert_eq!(info["state"], 1, "hunting, not waiting: {info}");
    assert!(
        !r.said.iter().any(|l| l.contains("nothing left")),
        "{:?}",
        r.said
    );
    assert!(says(&r.word("status"), "making its rounds of 1 spot(s)"));

    // A plain hunt switched to rounds.
    r.word("stop");
    r.start(Some(""), &graph);
    assert_eq!(r.info()["rounds"], false);
    assert!(says(&r.word("rounds"), "making its rounds from now on"));
    assert_eq!(r.info()["rounds"], true);
    assert!(says(&r.word("rounds"), "already making its rounds"));
}

#[test]
fn the_patrol_key_with_patrol_follows_monsters_starts_the_rounds_as_the_patrol() {
    let mut r = Rig::new();
    let graph = row(LB, 3, true);
    r.monsters = vec![drudge(cell(2))];
    let dos = r.start(None, &graph);
    assert!(
        says(
            &dos,
            "Dungeon Patrol on in dungeon 0x5756, following the monsters"
        ),
        "{dos:?}"
    );
    assert!(says(&dos, "Patrol Follows Monsters off"), "{dos:?}");
    assert!(r.hunt.is_patrol() && r.flag, "the patrol, its key shown on");
    assert!(!r.patrol.is_active(), "no fixed lap");
    assert_eq!(r.info()["rounds"], true);
    r.answer(&laid(cell(0), cell(2)));
    // It dies in view: the spot is learnt.
    r.here = cell(2);
    r.monsters.clear();
    r.now += 5_000;
    r.tick();
    r.answer(&walks(&graph, r.here, false));
    assert_eq!(r.info()["haunts"], 1);
    if r.hunt_ask().lay.is_some() {
        r.answer(&laid(cell(2), cell(1)));
    }

    // Asked again (a script lays the patrol again when navigation reads off): kept.
    r.running = false;
    r.hunt.want_patrol();
    let before = r.asked;
    let dos = r.tick();
    assert_eq!(r.asked, before, "nothing laid again: {dos:?}");
    assert!(says(&dos, "already on its rounds here"), "{dos:?}");
    assert_eq!(r.info()["haunts"], 1, "what it learnt is kept");
    assert!(r.running, "the macro and the route walk on again");

    // Another route over it (the fixed lap with the setting off): it ends.
    r.route = Some(Arc::new(Route {
        name: "Dungeon patrol".to_owned(),
        kind: RouteKind::Circular,
        points: vec![pyreal_automation::Waypoint::Walk(mid(cell(1)))],
    }));
    r.now += 1_000;
    let dos = r.tick();
    assert!(
        says(&dos, "Dungeon Patrol off (another route is the route now)"),
        "{dos:?}"
    );
    assert_eq!(r.info()["state"], 4);
    assert!(r.route.is_some(), "that route stays");
}

#[test]
fn the_patrol_key_off_before_the_rounds_are_laid_drops_them() {
    // Pyreal 0.5.3's rule for the lap (`the_patrol_key_off_before_the_start_is_laid_drops_it`),
    // for the rounds the key starts with Patrol Follows Monsters on.
    let mut r = Rig::new();
    let graph = row(LB, 3, true);
    r.monsters = vec![drudge(cell(2))];

    // Off before the next frame: nothing asked.
    r.hunt.want_patrol();
    r.hunt.cancel_patrol_start();
    let before = r.asked;
    r.tick();
    assert_eq!(r.asked, before, "nothing asked: {:?}", r.said);

    // Off while the start is being laid: its answer starts nothing.
    r.hunt.want_patrol();
    r.tick();
    assert_eq!(r.asked, before + 1, "the start asked");
    r.hunt.cancel_patrol_start();
    let dos = r.answer(&walks(&graph, r.here, true));
    assert!(!r.hunt.is_active() && !r.hunt.is_busy(), "{dos:?}");
    assert!(
        r.route.is_none() && !r.running,
        "no walk installed: {dos:?}"
    );
}

#[test]
fn the_patrol_follows_into_the_next_dungeon_and_the_plain_hunt_does_not() {
    let mut r = Rig::new();
    let graph = row(LB, 3, true);
    r.start(None, &graph);
    assert!(r.hunt.is_patrol());
    // Out of the dungeon, the macro on: it ends.
    r.here = OUTDOOR_CELL;
    r.now += 1_000;
    let dos = r.tick();
    assert!(
        says(&dos, "Dungeon Patrol off (you left the dungeon)"),
        "{dos:?}"
    );
    assert!(!r.hunt.is_active());
    // On the landscape: nothing.
    r.now += 1_000;
    let dos = r.tick();
    assert!(dos.is_empty(), "{dos:?}");
    // In a dungeon again: patrolling there.
    r.here = cell_in(LB2, 0);
    r.now += 1_000;
    let before = r.asked;
    let dos = r.tick();
    assert!(says(&dos, "followed you into dungeon 0x5757"), "{dos:?}");
    assert_eq!(r.asked, before + 1);
    assert!(
        r.last_ask.as_ref().is_some_and(|a| a.follow),
        "a follow: the travel refuses a building's cells"
    );
    let dos = r.answer(&walks(&row(LB2, 3, true), r.here, true));
    assert!(says(&dos, "Dungeon Patrol on in dungeon 0x5757"), "{dos:?}");
    assert!(r.hunt.is_patrol() && r.running);

    // The macro off on the way: said how to patrol, not started, said once.
    r.here = OUTDOOR_CELL;
    r.now += 1_000;
    r.tick();
    r.running = false;
    r.tick();
    r.running = true;
    r.here = cell(0);
    let before = r.asked;
    let dos = r.tick();
    assert!(says(&dos, "with the macro off on the way"), "{dos:?}");
    assert!(says(&dos, "Press Patrol to patrol here"), "{dos:?}");
    assert_eq!(r.asked, before, "not started");
    assert!(r.tick().is_empty(), "said once");

    // After a death: said, not followed.
    r.here = cell(0);
    r.start(None, &graph);
    r.here = OUTDOOR_CELL;
    r.now += 1_000;
    r.tick();
    r.deaths += 1;
    r.tick();
    r.here = cell_in(LB2, 0);
    r.now += 1_000;
    let dos = r.tick();
    assert!(says(&dos, "(after a death)"), "{dos:?}");

    // The plain hunt ends out of the dungeon and stays ended.
    r.here = cell(0);
    r.start(Some(""), &graph);
    r.here = OUTDOOR_CELL;
    r.now += 1_000;
    r.tick();
    r.here = cell_in(LB2, 0);
    let before = r.asked;
    let dos = r.tick();
    assert!(dos.is_empty() && r.asked == before, "{dos:?}");
    assert_eq!(r.info()["state"], 4);
}

#[test]
fn where_the_patrol_is_off_the_rounds_are_refused_and_the_plain_hunt_runs() {
    let mut r = Rig::new();
    let graph = row(LB, 3, true);
    r.start(None, &graph);
    // The patrol is off here now: stood down on the tick.
    r.hunt.patrol_off = true;
    r.now += 1_000;
    let dos = r.tick();
    assert!(says(&dos, "turned off in Threads"), "{dos:?}");
    assert_eq!(r.info()["state"], 4);
    // Refused: the patrol and the rounds. The plain hunt runs.
    r.hunt.want_patrol();
    r.flag = true;
    let dos = r.tick();
    assert!(says(&dos, "turned off in Threads") && r.info()["state"] == 4);
    assert!(!r.flag, "the Patrol key off again");
    let dos = r.word("rounds");
    assert!(says(&dos, "turned off in Threads") && r.info()["state"] == 4);
    r.start(Some(""), &graph);
    assert_eq!(r.info()["state"], 3, "{}", r.info());
    // Its rounds switched on from before: on without them.
    r.hunt.hunt_mut().rounds = true;
    r.now += 1_000;
    let dos = r.tick();
    assert!(says(&dos, "turned off in Threads"), "{dos:?}");
    assert!(r.hunt.is_active() && r.info()["rounds"] == false);
}

#[test]
fn another_route_or_leaving_the_dungeon_ends_it() {
    let mut r = Rig::new();
    let graph = row(LB, 3, false);
    r.monsters = vec![drudge(cell(2))];
    r.start(Some(""), &graph);
    r.answer(&laid(cell(0), cell(2)));
    r.route = Some(Arc::new(Route {
        name: "Mine".to_owned(),
        kind: RouteKind::Circular,
        points: vec![pyreal_automation::Waypoint::Walk(mid(cell(1)))],
    }));
    let dos = r.tick();
    assert!(
        says(&dos, "Dungeon hunt off") && says(&dos, "is the route now"),
        "{dos:?}"
    );

    r.start(Some(""), &graph);
    r.answer(&laid(cell(0), cell(2)));
    r.here = OUTDOOR_CELL;
    r.now += 1_000;
    let dos = r.tick();
    assert!(
        says(&dos, "Dungeon hunt off (you left the dungeon)"),
        "{dos:?}"
    );

    // Outdoors it doesn't start.
    let dos = r.word("");
    assert!(dos.is_empty());
    let dos = r.tick();
    assert!(says(&dos, "requires you to be inside a dungeon"), "{dos:?}");
    assert_eq!(asks(&dos), 0);
}

#[test]
fn free_again_after_a_fight_the_next_walk_is_decided_at_once() {
    let mut r = Rig::new();
    let graph = row(LB, 5, false);
    r.monsters = vec![drudge(cell(3))];
    r.start(Some(""), &graph);
    r.answer(&laid(cell(0), cell(3)));
    // A fight: the hunt waits.
    r.busy = true;
    r.now += 100;
    let before = r.asked;
    r.tick();
    assert_eq!(r.asked, before, "nothing decided in a fight");
    // Free again, well within the half second: decided now.
    r.busy = false;
    r.now += 100;
    r.tick();
    assert_eq!(r.asked, before + 1, "decided at once");
    // And then not again within the half second.
    r.answer(&walks(&graph, r.here, false));
    r.now += 100;
    let n = r.asked;
    r.tick();
    assert_eq!(r.asked, n);
}

#[test]
fn a_walk_come_to_its_end_holds_the_route_walk_and_decides_again() {
    let mut r = Rig::new();
    let graph = row(LB, 5, false);
    r.monsters = vec![drudge(cell(3))];
    r.start(Some(""), &graph);
    r.answer(&laid(cell(0), cell(3)));
    r.here = cell(3);
    r.finished = true;
    r.now += 50;
    let before = r.asked;
    let dos = r.tick();
    assert!(
        dos.iter()
            .any(|d| matches!(d, Do::Install { route, .. } if route.points.is_empty())),
        "{dos:?}"
    );
    assert_eq!(r.asked, before + 1, "the next decided at once");
    // The monster moved on: a walk after it. One that couldn't be laid: that goal left, the
    // next decided at once.
    r.monsters = vec![drudge(cell(4))];
    r.answer(&walks(&graph, r.here, false));
    assert_eq!(
        r.hunt_ask().lay,
        Some((40.0, -20.0, 0.0)),
        "after the monster"
    );
    let n = r.asked;
    r.answer(&answered(HuntAnswer {
        lay: Some(Err("no way".to_owned())),
        ..HuntAnswer::default()
    }));
    r.now += 10;
    r.tick();
    assert_eq!(r.asked, n + 1, "the next decided at once");
}

#[test]
fn a_shut_door_is_placed_and_said() {
    let mut r = Rig::new();
    r.world.doors.borrow_mut().push(DoorSighting {
        id: DOOR,
        name: "Iron Door".to_owned(),
        cell: cell(1),
        x: 15.0,
        y: -20.0,
        z: 0.0,
        facing: None,
        open: false,
        puzzle: false,
        usable: 1,
    });
    r.word("");
    r.tick();
    let h = r.hunt_ask();
    assert_eq!(h.door_candidates.len(), 1, "the door sent to be placed");
    let mut answer = HuntAnswer {
        graph: Some(row(LB, 3, true)),
        start_cell: cell(0),
        doors_placed: vec![(DOOR, BTreeSet::from([DOOR_EDGE]))],
        ..HuntAnswer::default()
    };
    answer.walk.insert(cell(0), 0.0);
    let dos = r.answer(&answered(answer));
    assert!(says(&dos, "round 1 shut door(s)"), "{dos:?}");
    assert!(says(&dos, "1 shut door(s) it can't open"), "{dos:?}");
    assert_eq!(r.info()["shutdoors"], 1);
    // Its opening is closed for the walks from then on.
    r.now += 2_000;
    r.tick();
    assert!(r.hunt_ask().closed.contains(&DOOR_EDGE));
    assert!(r.hunt_ask().door_candidates.is_empty(), "not placed twice");
}

#[test]
fn the_patrol_key_patrol_on_login_and_dunnav_patrol_choose_by_the_setting() {
    use super::super::hunt::WhereToHunt;
    let native = || {
        let clock: Arc<dyn pyreal_automation::Clock> = Arc::new(pyreal_automation::FakeClock::new(
            pyreal_automation::WallTime {
                unix_ms: 1_796_040_000_000,
                utc_offset_secs: 0,
            },
        ));
        super::super::Native::with(clock, pyreal_automation::Log::in_memory(), "Alba", None)
    };
    // On (the default): the hunt's rounds.
    let mut n = native();
    assert!(n.where_to_hunt.follows_monsters, "on by default");
    n.set_where_to_hunt(WhereToHunt {
        patrol: true,
        ..n.where_to_hunt.clone()
    });
    assert!(
        n.dun_hunt.is_busy(),
        "the patrol following the monsters asked for"
    );
    assert!(!n.dun_patrol.is_starting(), "no fixed lap");
    // Off: the fixed lap, as before.
    let mut n = native();
    n.set_where_to_hunt(WhereToHunt {
        follows_monsters: false,
        ..n.where_to_hunt.clone()
    });
    n.set_where_to_hunt(WhereToHunt {
        patrol: true,
        ..n.where_to_hunt.clone()
    });
    assert!(n.dun_patrol.is_starting(), "the fixed lap");
    assert!(!n.dun_hunt.is_busy());
    // Explore chosen: the explore, whatever the setting.
    let mut n = native();
    n.set_where_to_hunt(WhereToHunt {
        coverage: pyreal_automation::Coverage::Explore,
        ..n.where_to_hunt.clone()
    });
    n.want_patrol();
    assert!(n.dun_explore.is_active() && !n.dun_hunt.is_busy());
    // The command reads.
    let w = |s: &str| s.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(
        crate::botwords::read("ra", &w("dunhunt rounds")),
        Ok(crate::botwords::Word::DunHunt(w("rounds")))
    );
}

/// An engine for a character of no folder, on a clock of its own.
fn bare_native() -> super::super::Native {
    let clock: Arc<dyn pyreal_automation::Clock> = Arc::new(pyreal_automation::FakeClock::new(
        pyreal_automation::WallTime {
            unix_ms: 1_796_040_000_000,
            utc_offset_secs: 0,
        },
    ));
    super::super::Native::with(clock, pyreal_automation::Log::in_memory(), "Alba", None)
}

/// A place in `cell`.
const fn place_in(cell: u32) -> Place {
    Place {
        cell,
        x: 10.0,
        y: 10.0,
        z: 0.0,
    }
}

#[test]
fn the_hunt_key_in_a_dungeon_starts_what_the_patrol_key_starts_and_says_so() {
    use super::super::hunt::{WhereToHunt, HUNT_KEY_PATROLS};
    // Patrol Follows Monsters on (the default): the hunt's rounds.
    let mut n = bare_native();
    n.world.obs.position = Some(place_in(cell(0)));
    n.hunt_patrol();
    assert!(n.where_to_hunt.patrol, "the Patrol key shows on");
    assert!(n.dun_hunt.is_busy(), "the patrol asked for");
    assert_eq!(n.world.told, [HUNT_KEY_PATROLS]);
    assert!(n.asks.is_empty(), "no area hunted: {:?}", n.asks);
    // Off: the fixed lap, as the Patrol key lays it.
    let mut n = bare_native();
    n.set_where_to_hunt(WhereToHunt {
        follows_monsters: false,
        ..n.where_to_hunt.clone()
    });
    n.hunt_patrol();
    assert!(n.dun_patrol.is_starting() && !n.dun_hunt.is_busy());
    assert_eq!(n.world.told, [HUNT_KEY_PATROLS]);
}

#[test]
fn hunt_on_login_in_a_dungeon_starts_the_dungeon_patrol_and_outdoors_the_hunt() {
    use super::super::hunt::{WhereToHunt, HUNT_ON_LOGIN_PATROLS};
    use super::super::Ask;
    use pyreal_plugin_api::BotFeature;
    let at_login = |cell: u32| {
        let mut n = bare_native();
        n.set_where_to_hunt(WhereToHunt {
            on_login: true,
            ..n.where_to_hunt.clone()
        });
        n.login_start = true;
        // Nothing starts until the character's place is known.
        n.login_start_step();
        assert!(n.login_start && n.asks.is_empty() && !n.dun_hunt.is_busy());
        n.world.obs.position = Some(place_in(cell));
        n.login_start_step();
        assert!(!n.login_start, "once");
        n
    };
    let n = at_login(cell(0));
    assert!(n.dun_hunt.is_busy(), "the patrol asked for");
    assert_eq!(n.world.told, [HUNT_ON_LOGIN_PATROLS]);
    assert!(n.asks.is_empty(), "no area hunted: {:?}", n.asks);
    let n = at_login(OUTDOOR_CELL);
    assert!(!n.dun_hunt.is_busy() && !n.dun_patrol.is_starting());
    assert!(n.world.told.is_empty(), "{:?}", n.world.told);
    assert_eq!(
        n.asks,
        [
            Ask::Switch(BotFeature::Combat, true),
            Ask::Switch(BotFeature::CombatRoam, true)
        ]
    );
}

#[test]
fn a_hunt_is_noted_as_begun_outdoors_and_as_gone_through_a_portal_only_while_it_is_on() {
    use super::super::Ask;
    use pyreal_plugin_api::BotFeature;
    let mut n = bare_native();
    n.world.obs.position = Some(place_in(OUTDOOR_CELL));
    n.hunt_in_dungeon_step();
    assert_eq!(n.hunt_outdoors, None, "off: nothing noted");
    n.carry_ask(Ask::Switch(BotFeature::CombatRoam, true));
    assert!(n.engine.is_on(BotFeature::CombatRoam));
    n.hunt_in_dungeon_step();
    assert_eq!(n.hunt_outdoors, Some(true));
    // A building walked into: no portal, so the hunt goes on there.
    n.world.obs.position = Some(place_in(0xC4B6_0105));
    n.hunt_in_dungeon_step();
    assert!(!n.hunt_ported && n.asks.is_empty());
    // Through a portal into a dungeon: it ends only once the hunt takes the turn there.
    n.world.obs.portal_space = true;
    n.hunt_in_dungeon_step();
    n.world.obs.portal_space = false;
    n.world.obs.position = Some(place_in(cell(0)));
    n.hunt_in_dungeon_step();
    assert!(n.hunt_ported, "noted");
    assert_eq!(n.engine.current(), None);
    assert!(n.asks.is_empty() && n.world.told.is_empty());
    // Seen outdoors again, the passage is forgotten.
    n.world.obs.position = Some(place_in(OUTDOOR_CELL));
    n.hunt_in_dungeon_step();
    assert!(!n.hunt_ported);
    // Switched off, and on again in a dungeon: begun there, it is never ended.
    n.carry_ask(Ask::Switch(BotFeature::CombatRoam, false));
    n.hunt_in_dungeon_step();
    assert_eq!(n.hunt_outdoors, None);
    n.world.obs.position = Some(place_in(cell(0)));
    n.carry_ask(Ask::Switch(BotFeature::CombatRoam, true));
    n.hunt_in_dungeon_step();
    assert_eq!(n.hunt_outdoors, Some(false));
}

fn turns_on(dos: &[Do]) -> bool {
    dos.iter()
        .any(|d| matches!(d, Do::TurnOn | Do::Route(true)))
}

/// A patrol on its rounds in `graph`, a walk to a monster being laid.
fn on_its_rounds(graph: &Graph) -> Rig {
    let mut r = Rig::new();
    r.monsters = vec![drudge(cell(2))];
    r.start(None, graph);
    assert!(r.hunt.is_patrol() && r.flag && r.hunt_ask().lay.is_some());
    r
}

#[test]
fn a_stop_ends_the_rounds_for_good_and_a_late_answer_turns_nothing_on() {
    let graph = row(LB, 3, true);
    // Stopped while a walk is being laid: ended, the key off, the answer dropped.
    let mut r = on_its_rounds(&graph);
    let dos = r.hunt.halt("everything was stopped");
    r.host(&dos);
    r.running = false;
    assert!(
        says(&dos, "Dungeon Patrol off (everything was stopped)"),
        "{dos:?}"
    );
    assert!(!r.hunt.is_active() && !r.hunt.is_busy() && !r.flag);
    assert!(r.route.is_none(), "its route taken off");
    let dos = r.answer(&laid(cell(0), cell(2)));
    assert!(dos.is_empty() && !r.running, "{dos:?}");
    r.now += 1_000;
    assert!(r.tick().is_empty() && !r.running);

    // Stopped while the start is being laid: its answer starts nothing.
    let mut r = Rig::new();
    r.hunt.want_patrol();
    r.tick();
    assert!(r.hunt.is_starting(), "rig: the start asked");
    let dos = r.hunt.halt("everything was stopped");
    r.host(&dos);
    let dos = r.answer(&walks(&graph, r.here, true));
    assert!(dos.is_empty() && !r.hunt.is_busy() && !r.running, "{dos:?}");

    // The key pressed afterwards starts the rounds as a fresh press does.
    let dos = r.start(None, &graph);
    assert!(says(&dos, "Dungeon Patrol on in dungeon 0x5756"), "{dos:?}");
    assert!(r.hunt.is_patrol() && r.flag && r.running);
}

#[test]
fn with_the_run_off_a_finished_walk_or_a_laid_one_turns_nothing_on() {
    let graph = row(LB, 5, true);
    // A walk laid while the run is off (a pause): installed, Hunting a route left as it is.
    let mut r = on_its_rounds(&graph);
    r.running = false;
    let dos = r.answer(&laid(cell(0), cell(2)));
    assert!(
        dos.iter().any(|d| matches!(d, Do::Install { .. })) && !turns_on(&dos),
        "{dos:?}"
    );
    assert!(!r.running);
    // That walk come to its end with the run still off: held, and nothing turned on.
    r.finished = true;
    r.now += 50;
    let dos = r.tick();
    assert!(
        dos.iter()
            .any(|d| matches!(d, Do::Install { route, .. } if route.points.is_empty())),
        "{dos:?}"
    );
    assert!(!turns_on(&dos) && !r.running, "{dos:?}");
    assert_eq!(r.info()["state"], 2, "paused");
}

#[test]
fn the_hunt_never_turns_the_route_walk_off_between_its_walks() {
    let graph = row(LB, 5, true);
    let mut r = on_its_rounds(&graph);
    let mut all = r.answer(&laid(cell(0), cell(2)));
    // The walk ends, the next is decided and laid.
    r.here = cell(2);
    r.finished = true;
    r.monsters = vec![drudge(cell(4))];
    r.now += 1_000;
    all.extend(r.tick());
    all.extend(r.answer(&walks(&graph, r.here, false)));
    all.extend(r.answer(&laid(cell(2), cell(4))));
    assert!(r.hunt.is_patrol() && r.flag);
    assert!(
        !all.iter()
            .any(|d| matches!(d, Do::Route(false) | Do::Clear(_) | Do::Flag(false))),
        "{all:?}"
    );
}

#[test]
fn the_rounds_going_on_again_show_the_patrol_key_again() {
    let graph = row(LB, 3, true);
    let mut r = on_its_rounds(&graph);
    r.answer(&laid(cell(0), cell(2)));
    // Hunting a route went off under it (a meta's switch): the host shows the key off.
    r.running = false;
    r.flag = false;
    r.now += 1_000;
    let dos = r.tick();
    assert!(dos.is_empty() && r.hunt.is_patrol(), "it waits: {dos:?}");
    r.running = true;
    r.now += 1_000;
    r.tick();
    assert!(r.flag, "on again, its key shows on");
}

#[test]
fn a_patrol_waiting_for_the_next_dungeon_keeps_its_key_on_until_it_is_turned_off_or_stopped() {
    let graph = row(LB, 3, true);
    // The walk being laid answered, then out onto the landscape.
    let leave = |r: &mut Rig| {
        if r.hunt.pending.is_some() {
            r.answer(&laid(cell(0), cell(2)));
        }
        r.here = OUTDOOR_CELL;
        r.now += 1_000;
        r.tick()
    };
    let enter = |r: &mut Rig| {
        r.here = cell_in(LB2, 0);
        r.now += 1_000;
        let before = r.asked;
        let dos = r.tick();
        (dos, r.asked - before)
    };
    // Out of the dungeon: the key stays on over an empty route, and chat says it waits.
    let mut r = on_its_rounds(&graph);
    let dos = leave(&mut r);
    assert!(
        says(&dos, "It starts again in the next dungeon you enter"),
        "{dos:?}"
    );
    assert!(
        !dos.iter()
            .any(|d| matches!(d, Do::Flag(false) | Do::Clear(_))),
        "{dos:?}"
    );
    assert!(r.hunt.follows() && r.flag && !r.hunt.is_active());
    assert!(r.route.as_ref().is_some_and(|x| x.points.is_empty()));
    // The key turned off: the wait is over, and the next dungeon starts nothing.
    let dos = r.hunt.end("the Patrol key was turned off", true, true);
    r.host(&dos);
    assert!(!r.hunt.follows() && !r.flag && r.route.is_none(), "{dos:?}");
    assert_eq!(enter(&mut r).1, 0);

    // Stop All, the panic key or RynthSuite off: the same.
    r.here = cell(0);
    r.start(None, &graph);
    leave(&mut r);
    assert!(r.hunt.follows() && r.flag);
    let dos = r.hunt.halt("everything was stopped");
    r.host(&dos);
    assert!(!r.hunt.follows() && !r.flag && r.route.is_none(), "{dos:?}");
    assert_eq!(enter(&mut r).1, 0);

    // The key shown off by anything else (Hunting a route switched off): the wait is over.
    r.here = cell(0);
    r.start(None, &graph);
    leave(&mut r);
    r.flag = false;
    r.now += 1_000;
    r.tick();
    assert!(!r.hunt.follows());
    assert_eq!(enter(&mut r).1, 0);

    // A follow that says "Press Patrol" leaves the key off for that press.
    r.here = cell(0);
    r.start(None, &graph);
    leave(&mut r);
    r.deaths += 1;
    r.tick();
    let (dos, asked) = enter(&mut r);
    assert!(says(&dos, "(after a death)") && asked == 0, "{dos:?}");
    assert!(!r.flag && !r.hunt.follows() && r.route.is_none());
}

#[test]
fn a_waiting_patrol_passes_through_a_buildings_cells_and_follows_into_the_dungeon_after() {
    let graph = row(LB, 3, true);
    let mut r = on_its_rounds(&graph);
    r.answer(&laid(cell(0), cell(2)));
    r.here = OUTDOOR_CELL;
    r.now += 1_000;
    r.tick();
    // A shop's inside cells: the travel calls it a building. Tried once, and the wait goes on.
    r.here = cell_in(LB2, 0);
    r.now += 1_000;
    let before = r.asked;
    r.tick();
    assert_eq!(r.asked, before + 1, "the follow asked");
    let dos = r.answer(&PatrolOutcome::refused(
        DunBuildRefusal::Building,
        "a building",
    ));
    assert!(dos.is_empty(), "{dos:?}");
    assert!(r.hunt.follows() && r.flag, "still waiting, the key on");
    r.now += 1_000;
    assert!(
        r.tick().is_empty() && r.asked == before + 1,
        "not asked again there"
    );
    // The dungeon after it.
    const LB3: u32 = 0x5758;
    r.here = cell_in(LB3, 0);
    r.now += 1_000;
    let dos = r.tick();
    assert!(says(&dos, "followed you into dungeon 0x5758"), "{dos:?}");
    let dos = r.answer(&walks(&row(LB3, 3, true), r.here, true));
    assert!(says(&dos, "Dungeon Patrol on in dungeon 0x5758"), "{dos:?}");
    assert!(r.hunt.is_patrol() && r.flag && !r.hunt.follows());
}

#[test]
fn a_door_the_opener_gives_up_on_is_closed_for_the_rounds() {
    let graph = row(LB, 3, true);
    let mut r = on_its_rounds(&graph);
    r.answer(&laid(cell(0), cell(2)));
    // A door anyone can use: nothing to the hunt until the opener says it is locked.
    r.world.doors.borrow_mut().push(DoorSighting {
        id: DOOR,
        name: "Iron Door".to_owned(),
        cell: cell(1),
        x: 15.0,
        y: -20.0,
        z: 0.0,
        facing: None,
        open: false,
        puzzle: false,
        usable: 0x20,
    });
    r.now += 2_000;
    r.tick();
    assert!(r.hunt_ask().door_candidates.is_empty(), "not shut to it");
    r.answer(&walks(&graph, r.here, false));
    if r.hunt.pending.is_some() {
        r.answer(&laid(cell(0), cell(2)));
    }
    r.hunt.note_door_refused(DOOR, "is locked");
    r.now += 50;
    r.tick();
    let h = r.hunt_ask();
    assert_eq!(h.door_candidates.len(), 1, "sent to be placed at once");
    assert_eq!(h.door_candidates[0].why, "is locked");
    let mut answer = HuntAnswer {
        start_cell: cell(0),
        doors_placed: vec![(DOOR, BTreeSet::from([DOOR_EDGE]))],
        ..HuntAnswer::default()
    };
    answer.walk.insert(cell(0), 0.0);
    r.answer(&answered(answer));
    assert_eq!(r.info()["shutdoors"], 1);
    // Every walk asked for from then on keeps out of its opening.
    r.now += 2_000;
    r.tick();
    assert!(r.hunt_ask().closed.contains(&DOOR_EDGE));
    // As the only way out too, unless Auto-Unlock Doors tries its lock or it only wouldn't open.
    let left = |r: &mut Rig| {
        r.hunt.pending = None;
        r.now += 2_000;
        r.tick();
        r.hunt_ask().doors
    };
    let edge = BTreeSet::from([DOOR_EDGE]);
    assert_eq!(left(&mut r), Some(edge.clone()));
    r.unlock = true;
    assert_eq!(left(&mut r), None);
    r.unlock = false;
    r.hunt.refused.insert(DOOR, WOULD_NOT_OPEN.to_owned());
    assert_eq!(left(&mut r), Some(BTreeSet::new()));
    r.hunt.refused.insert(DOOR, "is locked".to_owned());
    assert_eq!(left(&mut r), Some(edge));
}

fn native() -> super::super::Native {
    let clock: Arc<dyn pyreal_automation::Clock> = Arc::new(pyreal_automation::FakeClock::new(
        pyreal_automation::WallTime {
            unix_ms: 1_796_040_000_000,
            utc_offset_secs: 0,
        },
    ));
    super::super::Native::with(clock, pyreal_automation::Log::in_memory(), "Alba", None)
}

/// A client whose Patrol key is on over the rounds of [`on_its_rounds`].
fn native_on_its_rounds() -> super::super::Native {
    let mut n = native();
    n.set_where_to_hunt(super::super::hunt::WhereToHunt {
        patrol: true,
        ..n.where_to_hunt.clone()
    });
    n.dun_hunt = on_its_rounds(&row(LB, 3, true)).hunt;
    assert!(n.dun_hunt.is_patrol() && n.where_to_hunt.patrol);
    n
}

#[test]
fn stop_all_the_panic_key_rynthsuite_off_and_hunting_a_route_off_end_the_rounds_and_free_the_key() {
    use super::super::hunt::WhereToHunt;
    use super::super::Ask;
    use pyreal_plugin_api::BotFeature;
    type Stop = fn(&mut super::super::Native);
    let stops: [(&str, Stop); 4] = [
        ("Stop All", |n| n.carry_ask(Ask::StopAll)),
        ("the panic key", |n| n.carry_ask(Ask::Panic)),
        ("RynthSuite off", |n| n.set_allowed(false)),
        ("Hunting a route off", |n| {
            n.carry_ask(Ask::Switch(BotFeature::CombatRoute, false));
        }),
    ];
    for (what, stop) in stops {
        let mut n = native_on_its_rounds();
        stop(&mut n);
        assert!(!n.dun_hunt.is_busy(), "{what}: the rounds ended");
        assert!(!n.where_to_hunt.patrol, "{what}: the key shows off");
        assert!(
            n.world
                .told
                .iter()
                .any(|l| l.contains("Dungeon Patrol off (")),
            "{what}: said: {:?}",
            n.world.told
        );
        assert!(n.asks.is_empty(), "{what}: nothing asked for after it");
        // The next press is a press: the rounds are asked for afresh.
        n.set_allowed(true);
        n.set_where_to_hunt(WhereToHunt {
            patrol: true,
            ..n.where_to_hunt.clone()
        });
        assert!(
            n.dun_hunt.is_starting(),
            "{what}: the key starts them again"
        );
    }
    // A start being laid when everything is stopped is dropped with it.
    let mut n = native();
    n.set_where_to_hunt(WhereToHunt {
        patrol: true,
        ..n.where_to_hunt.clone()
    });
    assert!(n.dun_hunt.is_starting());
    n.carry_ask(Ask::StopAll);
    assert!(!n.dun_hunt.is_busy() && !n.where_to_hunt.patrol);
}

#[test]
fn a_locked_door_the_opener_gives_up_on_is_told_to_the_rounds() {
    let mut n = native_on_its_rounds();
    n.doors_refused(&[pyreal_primitives::ObjectId(DOOR)]);
    assert_eq!(
        n.dun_hunt.refused.get(&DOOR).map(String::as_str),
        Some("is locked")
    );
    assert_eq!(n.dun_hunt.check_at, 0, "looked at on the next check");
    // With no hunt on there is nothing to tell.
    let mut n = native();
    n.doors_refused(&[pyreal_primitives::ObjectId(DOOR)]);
    assert!(n.dun_hunt.refused.is_empty());
}

#[test]
fn the_hunts_monsters_are_gathered_only_while_it_is_on_or_being_started() {
    #[derive(Debug)]
    struct NoView;
    impl pyreal_client_contract::GameView for NoView {}
    let (view, world, table) = (
        NoView,
        pyreal_client_model::World::new(),
        pyreal_client_model::cmd::CommandInterp::new(),
    );
    let frame = pyreal_client_runtime::frame_hook::HookFrame::new(
        &view,
        &world,
        &table,
        1.0,
        1.0,
        &[],
        &[],
    );
    let field = pyreal_automation::combat::Field {
        monsters: vec![pyreal_automation::combat::Monster {
            id: MOB,
            name: "Drudge".to_owned(),
            distance: 5.0,
            health: Some(1.0),
            max_health: None,
            place: Some(mid(cell(1))),
            wcid: None,
            species: None,
            in_sight: None,
            lob: None,
        }],
        ..Default::default()
    };
    let mut n = native();
    n.world.obs.field = Some(Arc::new(field));
    assert!(
        n.hunt_facts(&frame).monsters.is_empty(),
        "the hunt off: no monster looked at"
    );
    n.dun_hunt.want_patrol();
    assert_eq!(n.hunt_facts(&frame).monsters.len(), 1, "being started");
    n.dun_hunt = on_its_rounds(&row(LB, 3, true)).hunt;
    assert_eq!(n.hunt_facts(&frame).monsters.len(), 1, "on");
    // One that fell through its room's floor is no goal, one down its room's shaft is.
    for (under, len) in [(24.0, 1), (90.0, 0)] {
        let mut field = n.world.obs.field.as_deref().cloned().expect("set above");
        let at = mid(cell(1));
        field.monsters[0].place = Some(Place {
            z: at.z - under,
            ..at
        });
        n.world.obs.field = Some(Arc::new(field));
        assert_eq!(n.hunt_facts(&frame).monsters.len(), len, "{under}");
    }
}

#[test]
fn the_hunt_looks_400_metres_out_and_a_monster_past_that_is_only_out_of_sight() {
    use pyreal_client_runtime::frame_hook::{HookFrame, Places};
    use pyreal_primitives::{CellId, Frame, ObjectId, Position, Quat, Vec3};

    #[derive(Debug)]
    struct NoView;
    impl pyreal_client_contract::GameView for NoView {}
    /// The character at the start of a hall, the monster `0` metres along it.
    struct Along(f32);
    impl Along {
        fn at(x: f32) -> Position {
            let origin = Vec3::new(x, 0.0, 0.0);
            let rotation = Quat::IDENTITY;
            Position::new(CellId(cell(0)), Frame { origin, rotation })
        }
    }
    impl Places for Along {
        fn player(&self) -> Option<Position> {
            Some(Self::at(0.0))
        }
        fn object(&self, _id: ObjectId) -> Option<Position> {
            Some(Self::at(self.0))
        }
        fn autorun(&self) -> bool {
            false
        }
    }
    let (view, world, table) = (
        NoView,
        pyreal_client_model::World::new(),
        pyreal_client_model::cmd::CommandInterp::new(),
    );
    assert_eq!(native().field_look(), super::super::combat::LOOK_RANGE);
    let mut n = native_on_its_rounds();
    assert_eq!(f64::from(n.field_look()), RANGE_YD);
    n.fighting.set_reach(n.field_look(), 20.0);
    assert_eq!(n.dun_hunt.hunt().watched(), [MOB]);
    for (metres, known) in [(100.0, true), (390.0, true), (410.0, false)] {
        let at = Along(metres);
        let frame = HookFrame::new(&view, &world, &table, 1.0, 1.0, &[], &[]).with_places(&at);
        assert_eq!(n.hunt_facts(&frame).known.contains(&MOB), known, "{metres}");
    }
}
