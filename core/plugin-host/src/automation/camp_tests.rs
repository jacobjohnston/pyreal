//! Camp in the client: its words, the walk to a spot and the hold there, what ends it and what it
//! waits for (`RynthAiPlugin.Camp.cs`). The choice and the spots are tested where they are.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

use pyreal_navigation::dungeon::camp::{build_spots, NoWalk};
use pyreal_navigation::dungeon::options::DungeonPatrolOptions;
use pyreal_navigation::dungeon::pathfinder::PatrolPoint;
use pyreal_navigation::dungeon::{
    DoorwayThing, DunBuildRefusal, LaidRoute, PatrolPortal, RouteShape,
};

use super::super::dun_patrol::PatrolWorld;
use super::super::{Ask, Native};
use super::*;

const LB: u32 = 0x5756;
const OUTDOORS: u32 = 0xC4B6_0002;
const DOOR: u32 = 0x7000_0001;

/// What the client knows, as a test sets it.
#[derive(Debug, Default)]
struct Scripted {
    doors: RefCell<Vec<DoorSighting>>,
}

impl PatrolWorld for Scripted {
    fn portals(&self) -> Vec<PatrolPortal> {
        Vec::new()
    }
    fn things(&self, _landblock: u16) -> Vec<DoorwayThing> {
        Vec::new()
    }
    fn textures(&self) -> Vec<u32> {
        Vec::new()
    }
    fn doors(&self) -> Vec<DoorSighting> {
        self.doors.borrow().clone()
    }
}

struct NoStore;

impl HazardStore for NoStore {
    fn load(&self, _block: u16) -> Vec<u32> {
        Vec::new()
    }
    fn append(&self, _block: u16, _cell: u32) {}
    fn remove_cell(&self, _block: u16, _cell: u32) {}
}

/// A folder of its own, removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "pyreal-camp-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("a folder");
        Self(p)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A place in the hall: `x` metres along it, a cell each 10 m.
fn hall(x: f32) -> Place {
    // LINT-OK: a small whole number of a test's hall.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let n = (x / 10.0).round() as u32;
    Place {
        cell: (LB << 16) | (0x0100 + n),
        x,
        y: -20.0,
        z: 0.0,
    }
}

const OUT: Place = Place {
    cell: OUTDOORS,
    x: 100.0,
    y: 100.0,
    z: 0.0,
};

fn at(x: f32) -> CampPoint {
    point_of(&hall(x))
}

/// The client round Camp, as `patrol_do` and the engine answer it.
struct Rig {
    world: Rc<Scripted>,
    camp: Camp,
    patrol: DunPatrol,
    now: i64,
    here: Place,
    x: CampFacts,
    running: bool,
    route_on: bool,
    keep: bool,
    portaling: bool,
    route: Option<Arc<Route>>,
    deaths: u32,
    given_up: Vec<(usize, String)>,
    asked: u64,
    ask: Option<CampAsk>,
    /// Whether the travel has the dungeon's map, sees the spot, and finds a walk.
    map: bool,
    clear: bool,
    walk: Result<(), NoWalk>,
    walks: usize,
    said: Vec<String>,
    dos: Vec<Do>,
}

impl Rig {
    fn new(x: f32) -> Self {
        Self {
            world: Rc::new(Scripted::default()),
            camp: Camp::default(),
            patrol: DunPatrol::default(),
            now: 1_000,
            here: hall(x),
            x: CampFacts {
                arrive: 1.5,
                combat: true,
                ..CampFacts::default()
            },
            running: true,
            route_on: false,
            keep: false,
            portaling: false,
            route: None,
            deaths: 0,
            given_up: Vec::new(),
            asked: 0,
            ask: None,
            map: true,
            clear: true,
            walk: Ok(()),
            walks: 0,
            said: Vec::new(),
            dos: Vec::new(),
        }
    }

    fn host(&mut self, dos: Vec<Do>) {
        for d in &dos {
            match d {
                Do::Ask(ask) => {
                    self.asked += 1;
                    self.camp.asked_as(self.asked);
                    match ask.route.clone() {
                        Some(RouteAsk::Camp(c)) => self.ask = Some(*c),
                        other => panic!("not Camp's: {other:?}"),
                    }
                }
                Do::Install { route, .. } => {
                    self.route = Some(Arc::clone(route));
                    self.x.finished = false;
                }
                Do::TurnOn => {
                    self.running = true;
                    self.route_on = true;
                    self.x.combat = true;
                    self.x.paused = false;
                }
                Do::Clear(r) => {
                    if self.route.as_ref().is_some_and(|x| Arc::ptr_eq(x, r)) {
                        self.route = None;
                        self.route_on = false;
                    }
                }
                Do::Say(line) => self.said.push(line.clone()),
                _ => {}
            }
        }
        self.dos.extend(dos);
    }

    /// The travel answers what it was asked.
    fn travel(&mut self) {
        let Some(ask) = self.ask.take() else { return };
        let a = match ask {
            CampAsk::Spots { data, mut stands } => CampAnswer::Spots {
                spots: build_spots(&data, None, &mut stands),
                stands,
                map: self.map,
            },
            CampAsk::Look(_) => CampAnswer::Look(self.clear),
            CampAsk::Walk { to, .. } => {
                self.walks += 1;
                CampAnswer::Walk(self.walk.clone().map(|()| {
                    let (x, y, z) = to.local(LB << 16);
                    let from = f64::from(self.here.x);
                    let point = |x| PatrolPoint {
                        x,
                        y,
                        z,
                        doorway: false,
                        id: 0,
                    };
                    HuntWalk {
                        route: LaidRoute {
                            shape: RouteShape::Once,
                            points: vec![point(f64::midpoint(from, x)), point(x)],
                        },
                        cells: vec![self.here.cell, hall(20.0).cell],
                        metres: (x - from).abs(),
                    }
                }))
            }
        };
        let outcome = PatrolOutcome {
            result: Err((DunBuildRefusal::Other, String::new())),
            log: Vec::new(),
            cells: Vec::new(),
            stuck: None,
            explore: None,
            route: Some(Box::new(RouteAnswer::Camp(Box::new(a)))),
        };
        assert!(self.camp.owns(self.asked));
        let dos = self.camp.answered(self.asked, &outcome);
        self.host(dos);
    }

    fn tick(&mut self) {
        self.now += TICK_MS;
        let world = Rc::clone(&self.world);
        let f = Facts {
            now_ms: self.now,
            here: Some(self.here),
            portaling: self.portaling,
            running: self.running,
            route_on: self.route_on,
            flag: false,
            hunt_route: self.route.clone(),
            nav_path: String::new(),
            options: DungeonPatrolOptions::DEFAULT,
            portal_radius: 3.0,
            deaths: self.deaths,
            keep_after_death: self.keep,
            unlock_doors: false,
            given_up: std::mem::take(&mut self.given_up),
            world: &*world,
        };
        let dos = self.camp.tick(&f, &self.x, &mut self.patrol, &NoStore);
        self.host(dos);
        self.travel();
    }

    /// `seconds` of looks.
    fn run(&mut self, seconds: i64) {
        for _ in 0..seconds * 1000 / TICK_MS {
            self.tick();
        }
    }

    fn word(&mut self, w: &str) {
        self.dos.clear();
        self.said.clear();
        let words: Vec<String> = w.split_whitespace().map(str::to_owned).collect();
        self.camp.word(CampWord::read(&words).expect("reads"));
        self.run(1);
    }

    /// Camp started with one spot marked `x` metres along the hall, the character `from` there.
    fn camping(x: f32, from: f32) -> Self {
        let mut r = Self::new(x);
        r.word("mark");
        r.here = hall(from);
        r.word("start");
        r
    }

    fn arrive(&mut self, x: f32) {
        self.here = hall(x);
        self.run(1);
    }

    fn points(&self) -> Option<usize> {
        self.route.as_ref().map(|r| r.points.len())
    }

    fn holds(&self, x: f32) -> bool {
        self.camp.run.state() == CampState::Holding
            && self.route.as_ref().is_some_and(|r| {
                r.kind == RouteKind::Linear && r.points == [Waypoint::Walk(hall(x))]
            })
    }

    fn says(&self, part: &str) -> bool {
        self.said.iter().any(|l| l.contains(part))
    }
}

#[test]
fn it_walks_to_the_spot_once_and_holds_it() {
    let mut r = Rig::camping(20.0, 80.0);
    assert!(r.says("Camp started. 1 spot known"), "{:?}", r.said);
    assert!(r.dos.contains(&Do::StandDown) && r.dos.contains(&Do::TurnOn));
    assert_eq!(r.camp.run.state(), CampState::Walking);
    assert_eq!((r.points(), r.walks), (Some(2), 1), "the walk laid");
    assert!(r.camp.walks(r.route.as_ref()));
    assert_eq!(r.camp.held(), None, "no leash on the way there");
    r.arrive(21.0);
    assert!(r.holds(20.0), "{:?}", r.route);
    assert_eq!(r.camp.held(), Some(hall(20.0)));
    let held = r.route.clone();
    r.run(30);
    assert!(
        matches!((&held, &r.route), (Some(a), Some(b)) if Arc::ptr_eq(a, b)),
        "the same route held"
    );
    assert_eq!(r.walks, 1);
    let v = r.camp.view();
    assert!(v.active && v.holding && v.rows[0].chosen, "{v:?}");
    assert_eq!(v.status, "Holding M1.");
}

#[test]
fn moved_off_the_spot_it_goes_back_and_far_off_by_a_walk_laid_anew() {
    let mut r = Rig::camping(20.0, 21.0);
    assert!(r.holds(20.0));
    assert_eq!(r.walks, 0, "near and in sight, the held route walks there");
    r.arrive(26.0);
    assert_eq!(r.walks, 0, "a little off, the held route walks back");
    assert!(r.holds(20.0));
    // A fight there first.
    r.x.busy = true;
    r.arrive(60.0);
    assert_eq!(r.walks, 0);
    r.x.busy = false;
    r.run(1);
    assert_eq!(r.walks, 1);
    assert!(
        r.camp.held().is_some(),
        "still kept near it on the way back"
    );
    r.arrive(20.0);
    assert!(r.holds(20.0));
    // Out of sight round a corner, by a walk too.
    r.clear = false;
    r.arrive(27.0);
    assert_eq!(r.walks, 2);
}

#[test]
fn the_players_own_movement_holds_it_and_it_goes_back_from_where_that_ends() {
    let mut r = Rig::camping(20.0, 21.0);
    r.x.by_hand = true;
    r.arrive(60.0);
    assert_eq!(r.walks, 0, "the player has the character");
    r.x.by_hand = false;
    r.run(1);
    assert_eq!(r.walks, 1);
    // On the way, the walk is laid again from where the character was let go.
    r.x.by_hand = true;
    r.arrive(90.0);
    assert_eq!(r.walks, 1);
    r.x.by_hand = false;
    r.run(1);
    assert_eq!(r.walks, 2);
}

#[test]
fn paused_it_waits_and_goes_on_and_its_own_switches_off_end_it() {
    let mut r = Rig::camping(20.0, 80.0);
    r.running = false;
    r.run(10);
    assert!(r.camp.is_active() && r.walks == 1);
    r.running = true;
    r.arrive(20.0);
    assert!(r.holds(20.0));
    let dos = r.camp.route_off();
    r.host(dos);
    assert!(!r.camp.is_active() && r.route.is_none());
    assert!(r.says("Camp ended: Hunting a route was turned off."));
}

#[test]
fn another_route_loaded_ends_it_and_is_kept() {
    let mut r = Rig::camping(20.0, 21.0);
    let other = Arc::new(Route {
        name: "Loop".to_owned(),
        kind: RouteKind::Circular,
        points: vec![Waypoint::Walk(hall(0.0))],
    });
    r.route = Some(Arc::clone(&other));
    r.dos.clear();
    r.run(1);
    assert!(!r.camp.is_active());
    assert!(r.says("Camp ended: another route is the route now."));
    assert!(r.route.is_some_and(|x| Arc::ptr_eq(&x, &other)));
    assert!(!r.dos.iter().any(|d| matches!(d, Do::Clear(_))));
}

#[test]
fn stopped_by_hand_it_puts_back_the_run_it_started() {
    // Running already: only Camp stops.
    let mut r = Rig::camping(20.0, 21.0);
    r.word("stop");
    assert_eq!(r.said, ["Camp stopped."]);
    assert!(r.route.is_none());
    r.word("stop");
    assert_eq!(r.said, ["Camp is off."]);
    // Paused, or with Auto-Combat off, it was so before.
    let mut r = Rig::new(20.0);
    r.running = false;
    r.x.paused = true;
    r.word("");
    assert!(r.camp.is_active());
    r.word("");
    assert!(r.dos.contains(&Do::Pause), "{:?}", r.dos);
    let mut r = Rig::new(20.0);
    r.running = false;
    r.x.combat = false;
    r.word("");
    r.word("");
    assert!(r.dos.contains(&Do::Switch(BotFeature::Combat, false)));
    assert!(!r.camp.is_on());
}

#[test]
fn a_locked_door_on_the_only_way_is_waited_for() {
    let mut r = Rig::new(20.0);
    r.word("mark");
    let door = |open| DoorSighting {
        id: DOOR,
        name: "Door".to_owned(),
        cell: hall(50.0).cell,
        x: 50.0,
        y: -20.0,
        z: 0.0,
        facing: Some((1.0, 0.0)),
        open,
        puzzle: false,
        usable: 48,
    };
    r.world.doors.replace(vec![door(false)]);
    r.here = hall(80.0);
    r.word("start");
    assert_eq!(r.walks, 1);
    // The opener gave up on it: the walk goes round it, and there is no other way.
    r.walk = Err(NoWalk {
        why: "no walk".to_owned(),
        behind_door: true,
    });
    r.camp.note_door_refused(DOOR, "is locked");
    r.run(2);
    assert_eq!(r.walks, 2);
    assert_eq!(r.camp.run.state(), CampState::Waiting);
    assert_eq!(r.points(), Some(0), "it stands where it is");
    r.run(20);
    assert_eq!(r.walks, 2, "and waits there");
    assert!(
        r.camp.view().detail.contains("Waiting for it to open."),
        "{:?}",
        r.camp.view()
    );
    r.walk = Ok(());
    r.world.doors.replace(vec![door(true)]);
    r.run(2);
    assert_eq!(r.walks, 3);
    assert_eq!(r.camp.run.state(), CampState::Walking);
}

#[test]
fn a_taken_spot_is_left_and_the_walk_given_up_on_is_laid_again() {
    let mut r = Rig::new(20.0);
    r.x.settings.empty = 10.0;
    r.word("mark");
    r.x.players = vec![at(24.0)];
    r.here = hall(80.0);
    r.word("start");
    assert_eq!(r.camp.run.state(), CampState::Waiting);
    assert!(r.camp.view().detail.contains("taken by other players"));
    assert_eq!(r.camp.view().rows[0].players, 1);
    r.x.players.clear();
    r.run(6);
    assert_eq!(r.walks, 1);
    r.given_up = vec![(1, "stuck".to_owned())];
    r.run(1);
    assert_eq!(r.walks, 2);
}

#[test]
fn a_death_ends_it_and_with_keep_hunting_it_starts_again_back_in_the_dungeon() {
    let mut r = Rig::camping(20.0, 21.0);
    r.deaths = 1;
    r.here = OUT;
    r.run(1);
    assert!(!r.camp.is_active() && !r.camp.waits());
    assert!(r.says("Camp ended: you left the dungeon."), "{:?}", r.said);

    let s = Scratch::new();
    let mut r = Rig::new(20.0);
    r.x.folder = Some(s.0.clone());
    r.word("mark");
    r.word("start");
    r.keep = true;
    r.deaths = 1;
    r.here = OUT;
    r.run(1);
    assert!(!r.camp.is_active() && r.camp.waits(), "{:?}", r.said);
    // The way to the corpse and the armor put on again go first.
    r.x.busy = true;
    r.here = hall(80.0);
    r.run(3);
    assert!(!r.camp.is_active());
    r.x.busy = false;
    r.run(2);
    assert!(r.camp.is_active(), "{:?}", r.said);
    assert_eq!(r.walks, 1);

    // Stopped by hand meanwhile, it stays off.
    let mut r = Rig::camping(20.0, 21.0);
    r.keep = true;
    r.deaths = 1;
    r.here = OUT;
    r.run(1);
    r.word("stop");
    r.here = hall(80.0);
    r.run(3);
    assert!(!r.camp.is_active());
}

#[test]
fn it_starts_only_in_a_dungeon_and_once_its_map_is_there() {
    let mut r = Rig::new(20.0);
    r.here = OUT;
    r.word("start");
    assert!(!r.camp.is_on());
    assert!(r.says("Camp works inside a dungeon."));
    let mut r = Rig::new(20.0);
    r.map = false;
    r.word("start");
    assert!(r.camp.is_on() && !r.camp.is_active());
    r.map = true;
    r.run(2);
    assert!(r.camp.is_active());
    let mut r = Rig::new(20.0);
    r.map = false;
    r.word("start");
    r.run(25);
    assert!(!r.camp.is_on());
    assert!(r.says("the dungeon's map is not loaded yet"));
}

#[test]
fn spots_are_marked_learnt_forgotten_and_kept_for_the_dungeon() {
    let s = Scratch::new();
    let mut r = Rig::new(20.0);
    r.x.folder = Some(s.0.clone());
    r.x.world = "Thistledown".to_owned();
    r.word("mark By the door");
    assert_eq!(
        r.said,
        ["Camp spot M1, By the door marked where you stand."]
    );
    r.word("mark");
    assert!(r.says("already"));
    // Monsters appearing by 80 m, each counted once.
    r.camp.window = true;
    for id in 1..=3 {
        r.x.monsters.push((id, hall(80.0).cell, at(80.0)));
        r.run(2);
    }
    r.run(4);
    let v = r.camp.view();
    assert_eq!((v.spawn_points, v.sightings), (1, 3));
    assert_eq!(v.rows.len(), 2, "{v:?}");
    assert_eq!(v.rows[1].id, "L1");
    r.word("status");
    assert!(r.says("2 camp spots in this dungeon."), "{:?}", r.said);
    let path = s.0.join("CampSpots").join("5756.txt");
    r.run(12);
    let text = std::fs::read_to_string(&path).expect("kept");
    assert!(text.contains("By the door") && text.contains("spawn\t"));
    r.word("forget L1");
    assert!(r.says("Camp spot L1 forgotten. It will not be offered again."));
    r.word("forget x9");
    assert!(r.says("The spots here are M1."), "{:?}", r.said);
    drop(r);

    let mut r = Rig::new(21.0);
    r.x.folder = Some(s.0.clone());
    r.x.world = "Thistledown".to_owned();
    r.word("forget");
    assert!(r.says("Camp spot M1 forgotten."), "{:?}", r.said);
    assert!(r.camp.view().rows.is_empty());
}

#[test]
fn off_and_never_used_it_asks_and_learns_nothing() {
    let mut r = Rig::new(20.0);
    r.x.monsters = vec![(1, hall(80.0).cell, at(80.0))];
    r.run(5);
    assert!(r.dos.is_empty() && r.camp.data.is_none());
}

fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_owned).collect()
}

fn ra(n: &mut Native, line: &str) -> Result<String, String> {
    n.answer_word("ra", crate::botwords::read("ra", &words(line))?, false)
}

#[test]
fn the_words_read_and_set_the_empty_radius_and_ask_for_the_window() {
    let mut n = Native::open(None, "Thistledown", "Mira");
    assert_eq!(
        ra(&mut n, "camp radius").as_deref(),
        Ok("Camp's Empty Radius is 20 meters.")
    );
    assert!(ra(&mut n, "camp radius 1").is_ok());
    assert_eq!(n.where_to_hunt.camp.empty, 3.0);
    assert!(ra(&mut n, "camp radius far").is_err());
    assert!(ra(&mut n, "camp dance").is_err());
    assert!(!n.take_camp_window());
    assert!(ra(&mut n, "camp panel").is_ok());
    assert!(n.take_camp_window() && !n.take_camp_window());
    assert!(!n.camp.is_on(), "off at login");
    assert!(ra(&mut n, "camp").is_ok());
    assert!(n.camp.is_on());
    for reads in ["status", "radius", "panel"] {
        assert!(only_reads(&words(reads)), "{reads}");
    }
    for acts in ["", "on", "off", "mark", "forget L1", "radius 9"] {
        assert!(!only_reads(&words(acts)), "{acts}");
    }
    assert!(starts(&[]) && starts(&words("on")) && !starts(&words("off")));
}

#[test]
fn stop_all_and_follow_end_it_and_starting_it_ends_the_patrol() {
    let mut n = Native::open(None, "Thistledown", "Mira");
    let camping = |n: &mut Native| {
        n.camp.run.start();
        n.camp.begun = true;
        let mut dos = Vec::new();
        n.camp.stand(&mut dos);
        let Some(Do::Install { route, start }) = dos.pop() else {
            panic!("a route");
        };
        n.install_walk(route, start);
    };
    camping(&mut n);
    n.carry_ask(Ask::StopAll);
    assert!(!n.camp.is_on() && n.hunt.route().is_none());
    assert!(n
        .world
        .told
        .iter()
        .any(|l| l == "Camp ended: everything was stopped."));
    camping(&mut n);
    n.end_rounds();
    assert!(!n.camp.is_on());
    camping(&mut n);
    n.carry_ask(Ask::Switch(BotFeature::CombatRoute, false));
    assert!(!n.camp.is_on());

    let mut w = n.where_to_hunt.clone();
    w.patrol = true;
    n.set_where_to_hunt(w);
    n.rounds_give_way_to_camp();
    assert!(!n.where_to_hunt.patrol && !n.dun_patrol.is_starting() && !n.dun_hunt.is_busy());
}

#[test]
fn the_spot_held_leashes_fights_and_loot_and_fight_radius_off_leaves_monster_range() {
    let mut n = Native::open(None, "Thistledown", "Mira");
    let mut r = Rig::camping(20.0, 21.0);
    n.camp = std::mem::take(&mut r.camp);
    n.leash();
    assert_eq!(n.looting.leash, Some((hall(20.0), 6.0)));
    assert_eq!(n.combat.leash(), Some((hall(20.0), 25.0)));
    n.where_to_hunt.camp.fight = 0.0;
    n.leash();
    assert_eq!(n.combat.leash(), None);
    n.end_camp("you left");
    assert_eq!(n.looting.leash, None);
}
