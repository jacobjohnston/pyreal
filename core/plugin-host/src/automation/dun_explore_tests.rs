//! The dungeon explore's decisions over a scripted world and scripted answers from the travel:
//! the start in a dungeon and the refusal outdoors, the rooms entered, a shut door laid round, a
//! lever errand, the end, and a resume. Ported in part from RynthAi's `DunExploreTests`
//! (`PluginRun`, `PluginEnds`, `PluginShutDoor`, `PluginLeverErrands`), whose dungeon is the
//! travel's here.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use pyreal_navigation::dungeon::hazards::HazardStore;
use pyreal_navigation::dungeon::options::DungeonPatrolOptions;
use pyreal_navigation::dungeon::{
    DunPatrolBuild, DungeonRooms, ExploreAnswer, ExplorePlan, PatrolAsk, PatrolPortal, RouteShape,
    WalkTo,
};

use super::super::dun_patrol::PatrolWorld;
use super::*;

const LB: u32 = 0x5756;
const OUTDOOR_CELL: u32 = 0xC4B6_0002;
const DOOR: u32 = 0x7000_0001;
const LEVER: u32 = 0x7000_0002;
const DOOR_EDGE: u64 = 0x0101_0102;

const fn cell(n: u32) -> u32 {
    (LB << 16) | (0x0100 + n)
}

/// What the client knows, as a test sets it.
#[derive(Debug, Default)]
struct Scripted {
    doors: RefCell<Vec<DoorSighting>>,
    seen: RefCell<Vec<SeenThing>>,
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
    fn seen(&self) -> Vec<SeenThing> {
        self.seen.borrow().clone()
    }
    fn object(&self, id: u32) -> Option<SeenThing> {
        self.seen.borrow().iter().find(|t| t.id == id).cloned()
    }
}

/// A store that keeps nothing.
#[derive(Debug, Default)]
struct NoStore;

impl HazardStore for NoStore {
    fn load(&self, _block: u16) -> Vec<u32> {
        Vec::new()
    }
    fn append(&self, _block: u16, _cell: u32) {}
    fn remove_cell(&self, _block: u16, _cell: u32) {}
}

/// The character in `c`, in the middle of it.
fn at(c: u32) -> Place {
    Place {
        cell: c,
        x: 10.0 * f32::from(u16::try_from(c & 0xFF).unwrap_or(0)),
        y: -20.0,
        z: 0.0,
    }
}

/// The world as the explore reads it, the character in `c`, the run and the route walk on.
struct Rig {
    world: Rc<Scripted>,
    explore: DunExplore,
    patrol: DunPatrol,
    now: i64,
    here: u32,
    running: bool,
    flag: bool,
    route: Option<Arc<Route>>,
    finished: bool,
    asked: u64,
    last_ask: Option<PatrolAsk>,
    given_up: Vec<(usize, String)>,
}

impl Rig {
    fn new() -> Self {
        Self {
            world: Rc::new(Scripted::default()),
            explore: DunExplore::default(),
            patrol: DunPatrol::default(),
            now: 1_000,
            here: cell(0),
            running: false,
            flag: false,
            route: None,
            finished: false,
            asked: 0,
            last_ask: None,
            given_up: Vec::new(),
        }
    }

    fn facts<'a>(&self, world: &'a Scripted) -> Facts<'a> {
        Facts {
            now_ms: self.now,
            here: Some(at(self.here)),
            portaling: false,
            running: self.running,
            route_on: self.running,
            flag: self.flag,
            hunt_route: self.route.clone(),
            nav_path: String::new(),
            options: DungeonPatrolOptions::DEFAULT,
            portal_radius: 3.0,
            deaths: 0,
            keep_after_death: false,
            unlock_doors: false,
            given_up: self.given_up.clone(),
            world,
        }
    }

    /// What the host does with what the explore asked for, as `patrol_do` does it.
    fn host(&mut self, dos: &[Do]) {
        for d in dos {
            match d {
                Do::Ask(ask) => {
                    self.asked += 1;
                    self.explore.asked_as(self.asked);
                    self.last_ask = Some((**ask).clone());
                }
                Do::Install { route, .. } => {
                    self.route = Some(Arc::clone(route));
                    self.finished = false;
                }
                Do::TurnOn | Do::Route(true) => self.running = true,
                Do::Route(false) => {}
                Do::Clear(r) => {
                    if self.route.as_ref().is_some_and(|x| Arc::ptr_eq(x, r)) {
                        self.route = None;
                    }
                }
                Do::Flag(on) => self.flag = *on,
                _ => {}
            }
        }
    }

    fn tick(&mut self) -> Vec<Do> {
        let x = ExploreFacts {
            finished: self.finished,
            ..ExploreFacts::default()
        };
        let world = Rc::clone(&self.world);
        let f = self.facts(&world);
        let dos = self.explore.tick(&f, &x, &mut self.patrol, &NoStore);
        self.host(&dos);
        dos
    }

    fn answer(&mut self, outcome: &PatrolOutcome) -> Vec<Do> {
        let x = ExploreFacts::default();
        let world = Rc::clone(&self.world);
        let f = self.facts(&world);
        let dos = self
            .explore
            .answered(self.asked, outcome, &f, &x, &mut self.patrol, &NoStore);
        self.host(&dos);
        dos
    }

    fn word(&mut self, w: &str) -> Vec<Do> {
        let words: Vec<String> = w.split_whitespace().map(str::to_owned).collect();
        let dos = self.explore.word(&words);
        self.host(&dos);
        dos
    }

    /// `/ra dunnav-explore`, laid over `rooms` rooms of one cell each.
    fn start(&mut self, rooms: u32) -> Vec<Do> {
        self.word("");
        let dos = self.tick();
        assert_eq!(asks(&dos), 1, "the walk asked of the travel: {dos:?}");
        self.answer(&laid(
            rooms,
            &(1..rooms).collect::<Vec<_>>(),
            ExploreAnswer::default(),
        ))
    }
}

fn said(dos: &[Do]) -> Vec<String> {
    dos.iter()
        .filter_map(|d| match d {
            Do::Say(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

fn logged(dos: &[Do]) -> Vec<String> {
    dos.iter()
        .filter_map(|d| match d {
            Do::Log(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

fn asks(dos: &[Do]) -> usize {
    dos.iter().filter(|d| matches!(d, Do::Ask(_))).count()
}

/// A plan over `rooms` rooms of one cell each, every one to be walked through.
fn plan(rooms: u32) -> ExplorePlan {
    let cells: Vec<Vec<u32>> = (0..rooms).map(|n| vec![cell(n)]).collect();
    ExplorePlan {
        rooms: DungeonRooms {
            room_of: (0..rooms)
                .map(|n| (cell(n), usize::try_from(n).unwrap_or(0)))
                .collect(),
            cells,
        },
        plan_rooms: (0..usize::try_from(rooms).unwrap_or(0)).collect(),
        order: (1..usize::try_from(rooms).unwrap_or(0)).collect(),
        by_room: true,
        ..ExplorePlan::default()
    }
}

fn point(n: u32) -> PatrolPoint {
    let p = at(cell(n));
    PatrolPoint {
        x: f64::from(p.x),
        y: f64::from(p.y),
        z: 0.0,
        doorway: false,
        id: n,
    }
}

/// The travel's answer: a walk through the rooms `walk` of a plan of `rooms`, the start in room
/// 0, with `answer` besides.
fn laid(rooms: u32, walk: &[u32], answer: ExploreAnswer) -> PatrolOutcome {
    let points: Vec<PatrolPoint> = walk.iter().map(|&n| point(n)).collect();
    let cells = walk.iter().map(|&n| cell(n)).collect();
    let mut p = plan(rooms);
    p.scan_waits = walk.first().copied().into_iter().collect();
    PatrolOutcome {
        result: Ok(DunPatrolBuild {
            landblock: u16::try_from(LB).unwrap_or(0),
            player_cell: cell(0),
            start_cell: cell(0),
            options: DungeonPatrolOptions::DEFAULT,
            route: LaidRoute {
                shape: RouteShape::Once,
                points: points.clone(),
            },
            lap: points,
            start_idx: 0,
            evacuated: false,
            walk_out: None,
            portal_report: None,
            portals: Vec::new(),
            hazards: Some(BTreeSet::new()),
            surface_hazards: BTreeSet::new(),
            cells: rooms as usize,
            mapped: true,
            plan: Some(p),
            shut_openings: BTreeSet::new(),
        }),
        log: Vec::new(),
        cells,
        stuck: None,
        explore: Some(ExploreAnswer {
            map_read: true,
            ..answer
        }),
        route: None,
    }
}

fn status(r: &Rig) -> (i32, i32, i32) {
    r.explore.status()
}

#[test]
fn starts_in_a_dungeon_as_a_walk_walked_once() {
    let mut r = Rig::new();
    let dos = r.start(4);
    let lines = said(&dos);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("DunNav-Explore: 3 room(s) to walk through, ")
            && lines[0].contains(". Exploring; it stops at the end."),
        "{}",
        lines[0]
    );
    assert!(dos.contains(&Do::TurnOn), "the macro on");
    assert!(dos.contains(&Do::Flag(true)), "the Patrol key shows on");
    let route = r.explore.route().cloned().expect("a route");
    assert_eq!(route.kind, RouteKind::Once);
    assert_eq!(route.name, ROUTE_NAME);
    // A wait after the room middle it scans from.
    assert!(matches!(route.points[1], Waypoint::Pause(_)), "{route:?}");
    assert_eq!(status(&r), (1, 4, 1), "exploring, the start room entered");
    assert!(r.explore.is_active());

    let again = r.word("");
    assert_eq!(
        said(&again),
        vec!["DunNav-Explore: already exploring, 1 of 4 rooms. /ra dunnav-explore stop ends it."]
    );
}

#[test]
fn refuses_outdoors() {
    let mut r = Rig::new();
    r.here = OUTDOOR_CELL;
    r.word("start");
    let dos = r.tick();
    assert_eq!(asks(&dos), 0);
    assert_eq!(said(&dos), vec![NOT_IN_DUNGEON.to_owned()]);
    assert!(!r.explore.is_active());
    assert_eq!(status(&r), (0, 0, 0));
}

#[test]
fn a_refused_start_keeps_no_run() {
    let mut r = Rig::new();
    r.word("");
    r.tick();
    let dos = r.answer(&PatrolOutcome::refused(DunBuildRefusal::NotReady, "no map"));
    assert_eq!(said(&dos), vec!["no map".to_owned()]);
    assert!(r.explore.run().is_none());
    assert!(!r.explore.is_active());
}

#[test]
fn counts_the_rooms_entered() {
    let mut r = Rig::new();
    r.start(4);
    r.here = cell(1);
    r.tick();
    r.here = cell(2);
    r.tick();
    r.tick();
    assert_eq!(status(&r).2, 3, "rooms 1 and 2 entered besides the start");
    let line = r.explore.status_line();
    assert!(
        line.starts_with("DunNav-Explore: exploring dungeon 0x5756, 3 of 4 rooms, "),
        "{line}"
    );
}

#[test]
fn a_shut_door_closes_its_opening_and_the_walk_is_laid_round_it() {
    let mut r = Rig::new();
    r.start(4);
    // A door that can't be used from where you stand, in sight.
    r.world.doors.borrow_mut().push(DoorSighting {
        id: DOOR,
        name: "Iron Door".into(),
        cell: cell(1),
        x: 10.0,
        y: -20.0,
        z: 0.0,
        facing: None,
        open: false,
        puzzle: false,
        usable: 1,
    });
    r.now += 2_000;
    let dos = r.tick();
    assert_eq!(asks(&dos), 1, "the travel asked to place it: {dos:?}");
    let ask = r.last_ask.clone().expect("an ask");
    let e = ask.explore.expect("an explore's ask");
    assert_eq!(e.door_candidates.len(), 1);
    assert_eq!(e.door_candidates[0].why, "can't be used");

    let mut door = ExploreDoor::named(DOOR, "Iron Door");
    door.edges = BTreeSet::from([DOOR_EDGE]);
    door.rooms_behind = 1;
    door.cells_behind = BTreeSet::from([cell(3)]);
    let first = r.route.clone();
    let dos = r.answer(&laid(
        4,
        &[1, 2],
        ExploreAnswer {
            doors_placed: vec![(DOOR, BTreeSet::from([DOOR_EDGE]))],
            doors: vec![door],
            ..ExploreAnswer::default()
        },
    ));
    assert!(dos.contains(&Do::Route(true)), "{dos:?}");
    assert!(
        logged(&dos).iter().any(
            |l| l.contains("shut door 0x70000001 'Iron Door' (can't be used)")
                && l.contains("1 opening(s) closed for the walk")
        ),
        "{:?}",
        logged(&dos)
    );
    assert!(
        logged(&dos)
            .iter()
            .any(|l| l.starts_with("DunNav-Explore: relaid (shut door) in 0x5756")),
        "{:?}",
        logged(&dos)
    );
    let run = r.explore.run().expect("a run");
    assert!(run.door_edges.contains(&DOOR_EDGE));
    assert_eq!(run.rooms_behind_doors(), 1);
    assert!(!r
        .route
        .as_ref()
        .zip(first.as_ref())
        .is_some_and(|(a, b)| Arc::ptr_eq(a, b)));

    // The next ask keeps it shut.
    r.world.doors.borrow_mut().clear();
    r.word("lever 70000002 door 70000001 at 10 -20 0");
    r.tick();
    let ask = r.last_ask.clone().expect("an ask");
    assert!(ask
        .explore
        .expect("explore")
        .door_edges
        .contains(&DOOR_EDGE));
}

#[test]
fn a_locked_door_the_opener_gives_up_on_is_told_to_the_explore() {
    let mut r = Rig::new();
    r.start(4);
    let clock: Arc<dyn pyreal_automation::Clock> = Arc::new(pyreal_automation::FakeClock::new(
        pyreal_automation::WallTime {
            unix_ms: 1_796_040_000_000,
            utc_offset_secs: 0,
        },
    ));
    let mut n =
        super::super::Native::with(clock, pyreal_automation::Log::in_memory(), "Alba", None);
    n.dun_explore = r.explore;
    n.doors_refused(&[pyreal_primitives::ObjectId(DOOR)]);
    assert_eq!(
        n.dun_explore.refused.get(&DOOR).map(String::as_str),
        Some("is locked")
    );
}

/// The explore's walk with every detour used up and stuck there again is told to the explore,
/// which closes the way; the player's own route hears nothing of it.
#[test]
fn a_walk_stuck_for_good_is_told_to_the_explore() {
    let mut r = Rig::new();
    r.start(4);
    let clock: Arc<dyn pyreal_automation::Clock> = Arc::new(pyreal_automation::FakeClock::new(
        pyreal_automation::WallTime {
            unix_ms: 1_796_040_000_000,
            utc_offset_secs: 0,
        },
    ));
    let mut n =
        super::super::Native::with(clock, pyreal_automation::Log::in_memory(), "Alba", None);
    let mut nav = crate::nav::Nav::default();
    n.install_walk(r.explore.route().cloned().expect("a route"), 2);
    nav.stick_for_good("cell 1");
    assert_eq!(n.ways_stuck(&mut nav), [], "no explore on");
    n.dun_explore = std::mem::take(&mut r.explore);
    nav.stick_for_good("cell 1");
    let given_up = n.ways_stuck(&mut nav);
    assert_eq!(given_up, [(2, "cell 1".to_owned())]);
    assert_eq!(n.ways_stuck(&mut nav), [], "once");
    r.explore = std::mem::take(&mut n.dun_explore);
    r.given_up = given_up;
    r.tick();
    let ask = r.last_ask.clone().expect("the rest laid again");
    assert!(ask.stuck.is_some(), "round where it stuck");
}

#[test]
fn a_lever_errand_walks_pulls_and_goes_through_the_door() {
    let mut r = Rig::new();
    r.start(4);
    let mut door = ExploreDoor::named(DOOR, "Iron Door");
    door.edges = BTreeSet::from([DOOR_EDGE]);
    door.rooms_behind = 1;
    r.explore.run.as_mut().expect("a run").shut(door);
    r.world.doors.borrow_mut().push(DoorSighting {
        id: DOOR,
        name: "Iron Door".into(),
        cell: cell(1),
        x: 10.0,
        y: -20.0,
        z: 0.0,
        facing: None,
        open: false,
        puzzle: false,
        usable: 1,
    });

    let lever_at = at(cell(2));
    r.word(&format!(
        "lever {LEVER:x} door {DOOR:x} at {} {} 0",
        lever_at.x, lever_at.y
    ));
    let dos = r.tick();
    assert_eq!(asks(&dos), 1);
    let target = r
        .last_ask
        .as_ref()
        .and_then(|a| a.explore.as_ref())
        .and_then(|e| e.target);
    assert_eq!(
        target,
        Some((f64::from(lever_at.x), f64::from(lever_at.y), 0.0))
    );
    let walk = WalkTo {
        route: LaidRoute {
            shape: RouteShape::Once,
            points: vec![point(0), point(2)],
        },
        cells: vec![cell(0), cell(2)],
        metres: 20.0,
    };
    let dos = r.answer(&PatrolOutcome {
        explore: Some(ExploreAnswer {
            walk: Some(Ok(walk)),
            ..ExploreAnswer::default()
        }),
        ..PatrolOutcome::refused(DunBuildRefusal::Other, "")
    });
    assert_eq!(
        said(&dos),
        vec!["DunNav-Explore: going to pull Lever 0x70000002 for Iron Door 0x70000001 (1 room(s) behind it), 20 m."]
    );
    assert_eq!(status(&r).0, DunExploreState::Lever as i32);

    // There: navigation off and the lever pulled.
    r.here = cell(2);
    r.finished = true;
    let dos = r.tick();
    assert!(dos.contains(&Do::Route(false)), "{dos:?}");
    assert!(dos.contains(&Do::Use(LEVER)), "{dos:?}");

    // The door opens: through it first.
    r.world.doors.borrow_mut()[0].open = true;
    r.now += 500;
    let dos = r.tick();
    assert_eq!(
        said(&dos),
        vec!["DunNav-Explore: Lever 0x70000002 opened Iron Door 0x70000001. Going through it first (1 room(s) behind it)."]
    );
    assert_eq!(asks(&dos), 1, "the rest laid again");
    let run = r.explore.run().expect("a run");
    assert!(run.doors.is_empty() && run.door_edges.is_empty());
    assert_eq!(run.last_lever, format!("opened {DOOR:08X} {LEVER:08X}"));
}

#[test]
fn a_lever_not_in_view_without_a_place_is_said() {
    let mut r = Rig::new();
    r.start(4);
    r.word("lever 70000002");
    let dos = r.tick();
    assert_eq!(asks(&dos), 0);
    assert_eq!(
        said(&dos),
        vec!["DunNav-Explore: lever 0x70000002 isn't in view and no position was given (at <x> <y> <z>)."]
    );
    assert_eq!(
        r.explore.run().expect("a run").last_lever,
        "notfound 70000002 00000000"
    );
}

#[test]
fn done_when_nothing_is_left() {
    // Laid with every room entered: done at once.
    let mut r = Rig::new();
    r.word("");
    r.tick();
    let dos = r.answer(&laid(1, &[], ExploreAnswer::default()));
    assert_eq!(
        said(&dos),
        vec!["DunNav-Explore: nothing to walk to: 1 room(s) here, and you are in it."]
    );
    assert_eq!(status(&r).0, DunExploreState::Done as i32);

    // Walked to the end with every room entered: done, the walk taken off.
    let mut r = Rig::new();
    r.start(2);
    r.here = cell(1);
    r.tick();
    r.finished = true;
    let dos = r.tick();
    let lines = said(&dos);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("DunNav-Explore: done, 2 of 2 rooms in ")
            && lines[0]
                .ends_with("Navigation is off. The macro is still on and fights and loots as set."),
        "{}",
        lines[0]
    );
    assert!(dos.iter().any(|d| matches!(d, Do::Clear(_))));
    assert!(dos.contains(&Do::Flag(false)));
    assert!(r.route.is_none());
    assert!(r
        .explore
        .status_line()
        .starts_with("DunNav-Explore: done in dungeon 0x5756, 2 of 2 rooms in "));
}

#[test]
fn rooms_passed_by_are_gone_back_for_once() {
    let mut r = Rig::new();
    r.start(4);
    r.here = cell(1);
    r.tick();
    r.finished = true;
    let dos = r.tick();
    assert_eq!(
        said(&dos),
        vec!["DunNav-Explore: 2 room(s) passed by without going in. Going back for them."]
    );
    assert_eq!(asks(&dos), 1);
}

#[test]
fn waits_at_shut_doors_with_rooms_behind_them() {
    let mut r = Rig::new();
    r.word("");
    r.tick();
    let mut door = ExploreDoor::named(DOOR, "Iron Door");
    door.edges = BTreeSet::from([DOOR_EDGE]);
    door.rooms_behind = 2;
    let dos = r.answer(&laid(
        1,
        &[],
        ExploreAnswer {
            doors: vec![door.clone()],
            ..ExploreAnswer::default()
        },
    ));
    // Not placed by this answer: the run has no such door, so it is done.
    assert_eq!(status(&r).0, DunExploreState::Done as i32, "{dos:?}");

    let mut r = Rig::new();
    r.start(2);
    r.explore.run.as_mut().expect("a run").shut(door);
    r.here = cell(1);
    r.tick();
    r.finished = true;
    let dos = r.tick();
    let lines = said(&dos);
    assert_eq!(
        lines,
        vec!["DunNav-Explore: every room it can walk to is done (2 of 2); 2 room(s) are behind 1 shut door(s): Iron Door 0x70000001 (2). /ra dunnav-explore lever <id> pulls a lever; /ra dunnav-explore done ends it."]
    );
    assert_eq!(status(&r).0, DunExploreState::AtDoors as i32);
    let dos = r.word("done");
    assert!(said(&dos)[0].starts_with("DunNav-Explore: done, 2 of 2 rooms in "));
}

#[test]
fn stops_and_resumes() {
    let mut r = Rig::new();
    let dos = r.word("stop");
    assert_eq!(
        said(&dos),
        vec!["DunNav-Explore: nothing to stop (no explore running)."]
    );
    let dos = r.word("sideways");
    assert_eq!(said(&dos), vec![USAGE.to_owned()]);
    let dos = r.word("resume");
    assert!(dos.is_empty());
    let dos = r.tick();
    assert_eq!(
        said(&dos),
        vec!["DunNav-Explore: nothing to resume in this dungeon; /ra dunnav-explore starts one."]
    );

    r.start(4);
    r.here = cell(1);
    r.tick();
    let dos = r.word("stop");
    assert_eq!(
        said(&dos),
        vec!["DunNav-Explore stopped (you stopped it): 2 of 4 rooms entered. Navigation is off. The macro is still on."]
    );
    assert!(r.route.is_none(), "the walk taken off");
    assert_eq!(status(&r).0, DunExploreState::Stopped as i32);

    r.word("resume");
    let dos = r.tick();
    assert_eq!(asks(&dos), 1);
    assert!(r.explore.is_active());
    let dos = r.answer(&laid(4, &[2, 3], ExploreAnswer::default()));
    let lines = said(&dos);
    assert!(
        lines.len() == 1 && lines[0].contains(". Exploring again;"),
        "{lines:?}"
    );
    assert_eq!(status(&r), (1, 4, 2), "the rooms entered kept");
}

#[test]
fn a_start_still_being_laid_is_dropped_when_everything_is_stopped() {
    for asked in [false, true] {
        let mut r = Rig::new();
        r.word("");
        if asked {
            assert_eq!(asks(&r.tick()), 1);
        }
        r.explore.cancel_start();
        assert_eq!(asks(&r.tick()), 0, "asked {asked}");
        r.answer(&laid(4, &[1, 2, 3], ExploreAnswer::default()));
        assert!(!r.running && r.route.is_none(), "asked {asked}");
        assert!(!r.explore.is_active(), "asked {asked}");
    }
}

#[test]
fn another_route_or_leaving_the_dungeon_ends_it() {
    let mut r = Rig::new();
    r.start(4);
    r.route = Some(Arc::new(Route {
        name: "hunt".into(),
        kind: RouteKind::Circular,
        points: vec![Waypoint::Walk(at(cell(1)))],
    }));
    let dos = r.tick();
    let lines = said(&dos);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("is the route now)"), "{}", lines[0]);
    assert!(
        !dos.iter().any(|d| matches!(d, Do::Clear(_))),
        "that route stays"
    );

    let mut r = Rig::new();
    r.start(4);
    r.here = OUTDOOR_CELL;
    let dos = r.tick();
    assert!(said(&dos)[0].starts_with("DunNav-Explore stopped (you left the dungeon): "));
    assert!(r.route.is_none());
}

#[test]
fn a_new_hazard_lays_the_rest_again() {
    let mut r = Rig::new();
    r.start(4);
    r.patrol.hazards.add_hazard_cell(cell(2), &NoStore);
    let dos = r.tick();
    assert_eq!(asks(&dos), 1);
    let dos = r.answer(&laid(4, &[1, 3], ExploreAnswer::default()));
    assert_eq!(
        said(&dos),
        vec!["DunNav-Explore: new hazard sighted. Rerouted around it (1 of 4 rooms entered)."]
    );
}

#[test]
fn route_of_walk_waits_after_the_scan_points() {
    let points = vec![point(1), point(2)];
    let (route, route_of, laid_of) = route_of_walk(&points, &[cell(1), 0], cell(0), &[1]);
    assert_eq!(route.points.len(), 3);
    assert!(matches!(route.points[0], Waypoint::Walk(p) if p.cell == cell(1)));
    assert!(matches!(route.points[1], Waypoint::Pause(d) if d.as_millis() == 2000));
    assert!(matches!(route.points[2], Waypoint::Walk(p) if p.cell == cell(0)));
    assert_eq!(route_of, vec![0, 2]);
    assert_eq!(laid_of, vec![0, 0, 1]);
}

#[test]
fn things_named_like_webs_are_candidates_in_this_dungeon() {
    let run = DunExploreRun::new(0);
    let web = |id: u32, c: u32| SeenThing {
        id,
        name: "Spider Web".into(),
        wcid: 1,
        class: ExploreObjectClass::Other,
        class_name: "Misc".into(),
        cell: c,
        x: 1.0,
        y: 2.0,
        z: 0.0,
    };
    let seen = vec![web(1, cell(1)), web(2, OUTDOOR_CELL), web(3, 0)];
    let got = scan_blockers(&run, LB, &seen);
    assert_eq!(got.iter().map(|b| b.id).collect::<Vec<_>>(), vec![1]);
    assert_eq!(class_of("Monster"), ExploreObjectClass::Monster);
}

/// In a Thread on DreamWeave an explore under way ends with the line, and none starts.
#[test]
fn where_the_patrol_is_off_an_explore_ends_and_none_starts() {
    let mut r = Rig::new();
    r.start(4);
    r.explore.patrol_off = true;
    let dos = r.tick();
    let lines = said(&dos);
    assert!(
        lines[0].contains("does not allow Dungeon Patrol here"),
        "{lines:?}"
    );
    assert_eq!(lines[1], PATROL_OFF_MESSAGE);
    assert!(!r.explore.is_active() && r.route.is_none() && !r.flag);
    assert!(r.tick().is_empty(), "once");
    r.explore.want_key();
    r.flag = true;
    let dos = r.tick();
    assert_eq!(said(&dos), vec![PATROL_OFF_MESSAGE.to_owned()]);
    assert!(asks(&dos) == 0 && !r.explore.is_active() && !r.flag);
}
