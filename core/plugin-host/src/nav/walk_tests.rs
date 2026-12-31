//! A hunt's straight walk on a scripted body among scripted walls, at a fixed frame clock: the
//! body runs by the run lock, turns to a heading asked at a set rate, and slides along a wall it
//! meets at a slant, stopping dead at one it meets square; a jump does nothing for it.

use std::collections::BTreeSet;

use pyreal_client_model::cmd::CommandInterp;
use pyreal_client_model::World;
use pyreal_client_runtime::frame_hook::{HookFrame, NavKey, NavRequest, Places};
use pyreal_client_runtime::travel::{TravelEvent, TravelRequest, TravelStatus, TripStats};
use pyreal_primitives::{ObjectId, Position};

use super::{Nav, OpensDoors};
use crate::places;

const PLUGIN: &str = "native";

#[derive(Debug)]
struct NoView;
impl pyreal_client_contract::GameView for NoView {}

/// The middle of a landblock well inside the world, metres from its corner.
const BASE: f64 = 100.0 * places::BLOCK + 96.0;

/// The outdoor place `x` metres east and `y` metres north of [`BASE`], facing `heading`.
fn place(x: f64, y: f64, heading: f64) -> Position {
    let (gx, gy) = (BASE + x, BASE + y);
    let mut p = places::from_coords(
        gy / places::UNIT - places::ORIGIN,
        gx / places::UNIT - places::ORIGIN,
        0.0,
    )
    .expect("inside the world");
    #[allow(clippy::cast_possible_truncation)]
    pyreal_primitives::frame::set_heading(&mut p.frame, heading as f32);
    p
}

fn xy(p: &Position) -> (f64, f64) {
    let (gx, gy, _) = places::global(p);
    (gx - BASE, gy - BASE)
}

/// Whether the segments `a`–`b` and `c`–`d` cross.
fn crosses(a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64)) -> bool {
    let side = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| {
        (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)
    };
    let (d1, d2) = (side(c, d, a), side(c, d, b));
    let (d3, d4) = (side(a, b, c), side(a, b, d));
    d1 * d2 < 0.0 && d3 * d4 < 0.0
}

/// The scripted body among its walls.
struct Scene {
    me: Position,
    autorun: bool,
    held: BTreeSet<NavKey>,
    turning_to: Option<f64>,
    walls: Vec<((f64, f64), (f64, f64))>,
    /// Walls a leap carries the body over.
    low: Vec<((f64, f64), (f64, f64))>,
    /// Edges the floor falls away at.
    ledges: Vec<((f64, f64), (f64, f64))>,
    jumps: u32,
    /// Leaps made with forward held, and the seconds left of the one under way.
    leaps_ahead: u32,
    leaping: f64,
    /// Where the body was each frame.
    at: Vec<(f64, f64)>,
    /// Where the world's objects stand.
    objects: std::collections::BTreeMap<ObjectId, Position>,
    /// In a dungeon's cell, its map sealed.
    indoor: bool,
}

impl Places for Scene {
    fn player(&self) -> Option<Position> {
        Some(self.me)
    }

    fn object(&self, id: ObjectId) -> Option<Position> {
        self.objects.get(&id).copied()
    }

    fn autorun(&self) -> bool {
        self.autorun
    }

    fn walkable(&self, from: &Position, to: &Position) -> Option<bool> {
        let (a, b) = (xy(from), xy(to));
        let mut walls = self.walls.iter().chain(&self.low);
        Some(!walls.any(|&(c, d)| crosses(a, b, c, d)))
    }

    fn ledge(&self, from: &Position, to: &Position) -> Option<bool> {
        let (a, b) = (xy(from), xy(to));
        Some(self.ledges.iter().any(|&(c, d)| crosses(a, b, c, d)))
    }

    fn sealed(&self, _cell: pyreal_primitives::CellId) -> Option<bool> {
        self.indoor.then_some(true)
    }
}

impl Scene {
    fn new(walls: Vec<((f64, f64), (f64, f64))>) -> Self {
        Self {
            me: place(0.0, 0.0, 0.0),
            autorun: false,
            held: BTreeSet::new(),
            turning_to: None,
            walls,
            low: Vec::new(),
            ledges: Vec::new(),
            jumps: 0,
            leaps_ahead: 0,
            leaping: 0.0,
            at: Vec::new(),
            objects: std::collections::BTreeMap::new(),
            indoor: false,
        }
    }

    /// The body at `(x, y)` facing `heading`, in a dungeon's cell when the scene is indoors.
    fn put(&mut self, x: f64, y: f64, heading: f64) {
        self.me = place(x, y, heading);
        if self.indoor {
            self.me.cell = pyreal_primitives::CellId(self.me.cell.0 & 0xFFFF_0000 | 0x0100);
        }
    }

    fn carry(&mut self, dt: f64) {
        let mut h = places::heading(&self.me);
        if let Some(to) = self.turning_to {
            let turn = places::turn(h, to);
            let step = 360.0 * dt;
            if turn.abs() <= step {
                h = to;
                self.turning_to = None;
            } else {
                h += step.copysign(turn);
            }
        }
        let (x, y) = xy(&self.me);
        let (mut nx, mut ny) = (x, y);
        let leaping = self.leaping > 0.0;
        self.leaping -= dt;
        if self.autorun || leaping {
            let r = h.to_radians();
            nx += pyreal_primitives::num::math::sin(r) * 4.0 * dt;
            ny += pyreal_primitives::num::math::cos(r) * 4.0 * dt;
        }
        // It slides along a wall it runs into at a slant.
        let low = if leaping { &[][..] } else { &self.low };
        let blocked = |b: (f64, f64)| {
            let mut walls = self.walls.iter().chain(low);
            walls.any(|&(c, d)| crosses((x, y), b, c, d))
        };
        if blocked((nx, ny)) {
            (nx, ny) = if !blocked((nx, y)) {
                (nx, y)
            } else if !blocked((x, ny)) {
                (x, ny)
            } else {
                (x, y)
            };
        }
        self.put(nx, ny, h.rem_euclid(360.0));
        self.at.push((nx, ny));
    }

    fn apply(&mut self, nav: &[NavRequest]) {
        for r in nav {
            match *r {
                NavRequest::Face(h) => self.turning_to = Some(f64::from(h)),
                NavRequest::Heading(h) => {
                    let (x, y) = xy(&self.me);
                    self.put(x, y, f64::from(h));
                }
                NavRequest::Autorun(on) => self.autorun = on,
                NavRequest::Hold(key, down) => {
                    if down {
                        if key == NavKey::Jump {
                            self.jumps += 1;
                        }
                        self.held.insert(key);
                    } else {
                        if key == NavKey::Jump && self.held.contains(&NavKey::Forward) {
                            self.leaps_ahead += 1;
                            self.leaping = 0.8;
                        }
                        self.held.remove(&key);
                    }
                }
                NavRequest::CancelJump | NavRequest::Sit(_) => {}
            }
        }
    }
}

/// What a walk came to: how it settled (`None` while still running or gone on as a journey),
/// and how many journeys the travel was asked for.
struct Walked {
    result: Option<Result<(), String>>,
    journeys: u32,
    secs: f64,
}

/// How the scripted travel answers a detour's journey.
#[derive(Clone, Copy, PartialEq)]
enum Travel {
    /// It is left asking, and the walk stops at the first one.
    Ask,
    /// There is no way: the journey fails at once with no plan.
    NoWay,
    /// The journey arrives at once this many metres short of its goal, as the travel does at a
    /// goal it snaps to the nearest place to stand.
    Short(f32),
}

/// Walk the scene's body straight to `to`, within 1 m, keeping off `portals`, for at most
/// `secs` seconds at 30 frames a second, as a route's leg when `route`.
fn walk(
    scene: &mut Scene,
    nav: &mut Nav,
    to: (f64, f64),
    portals: Vec<Position>,
    secs: f64,
    travel: Travel,
    route: bool,
) -> Walked {
    walk_from(scene, nav, to, portals, secs, travel, route, false)
}

/// [`walk`], going round by a journey from the start when `round`, as a route's leg that can't
/// go straight does.
#[allow(clippy::too_many_arguments)]
fn walk_from(
    scene: &mut Scene,
    nav: &mut Nav,
    to: (f64, f64),
    portals: Vec<Position>,
    secs: f64,
    travel: Travel,
    route: bool,
    round: bool,
) -> Walked {
    walk_set(scene, nav, to, portals, secs, travel, route, round, |_| {})
}

/// [`walk_from`], with `set` done to the walk just started.
#[allow(clippy::too_many_arguments)]
fn walk_set(
    scene: &mut Scene,
    nav: &mut Nav,
    to: (f64, f64),
    portals: Vec<Position>,
    secs: f64,
    travel: Travel,
    route: bool,
    round: bool,
    set: impl FnOnce(&mut Nav),
) -> Walked {
    let (view, world, table) = (NoView, World::new(), CommandInterp::new());
    let dt = 1.0 / 30.0;
    let mut now = 0.0;
    assert!(nav
        .start_walk(PLUGIN, 1, place(to.0, to.1, 0.0), 1.0, portals, now)
        .is_none());
    if route {
        nav.steer_as_route(
            pyreal_automation::Steering::default(),
            None,
            false,
            false,
            false,
        );
    }
    set(nav);
    if round {
        assert!(nav.go_round().is_empty());
    }
    let mut journeys = 0;
    let mut news = TravelStatus::default();
    while now < secs {
        now += dt;
        scene.carry(dt);
        let status = std::mem::take(&mut news);
        let mut frame = HookFrame::new(&view, &world, &table, now, now, &[], &[])
            .with_places(&*scene)
            .with_travel(&status, None);
        let (settled, _) = nav.travel_news(&frame);
        if let Some(s) = settled.into_iter().next() {
            return Walked {
                result: Some(s.result.map(|_| ())),
                journeys,
                secs: now,
            };
        }
        let ended = nav.step(&mut frame);
        nav.flush_travel(&mut frame);
        let out = frame.into_output();
        scene.apply(&out.nav);
        for r in &out.travel {
            if let TravelRequest::Go { id, .. } = r {
                journeys += 1;
                news.events.push(match travel {
                    Travel::Short(distance) => TravelEvent::Arrived {
                        id: *id,
                        distance,
                        stats: TripStats::default(),
                    },
                    Travel::Ask | Travel::NoWay => TravelEvent::Failed {
                        id: *id,
                        reason: "no_route".into(),
                        stats: TripStats::default(),
                        creature: None,
                    },
                });
            }
        }
        if let Some(s) = ended {
            return Walked {
                result: Some(s.result.map(|_| ())),
                journeys,
                secs: now,
            };
        }
        // A walk not ended is still worked on, through its detours too, so the engine gives a
        // route's leg no timeout meanwhile.
        assert!(
            nav.works_on(PLUGIN, 1),
            "the walk was dropped at {now:.1} s"
        );
        if travel == Travel::Ask && journeys > 0 {
            break;
        }
    }
    Walked {
        result: None,
        journeys,
        secs: now,
    }
}

/// A short wall across the way: the walk looks every five seconds. The first look sees the run up
/// to the wall, the second the first stuck, and it jumps (which does nothing for this body). At
/// the third it plans a detour, as RynthAi's ladder does.
#[test]
fn a_straight_walk_stuck_at_a_wall_jumps_then_plans_a_detour() {
    let mut scene = Scene::new(vec![((-1.5, 5.0), (1.5, 5.0))]);
    let mut nav = Nav::default();
    let w = walk(
        &mut scene,
        &mut nav,
        (0.0, 20.0),
        Vec::new(),
        60.0,
        Travel::Ask,
        false,
    );
    assert_eq!(w.result, None);
    assert_eq!(w.journeys, 1, "a detour is asked for");
    assert_eq!(scene.jumps, 1, "one jump first");
    assert!((14.9..15.2).contains(&w.secs), "{:.1} s", w.secs);
}

/// Something low across the way: the first jump goes ahead and over it, forward is let go once it
/// has leapt, and the walk goes on with no detour.
#[test]
fn a_walk_stuck_at_something_low_leaps_ahead_over_it() {
    let mut scene = Scene::new(Vec::new());
    scene.low = vec![((-40.0, 5.0), (40.0, 5.0))];
    let mut nav = Nav::default();
    let w = walk(
        &mut scene,
        &mut nav,
        (0.0, 20.0),
        Vec::new(),
        60.0,
        Travel::NoWay,
        false,
    );
    assert_eq!(w.result, Some(Ok(())), "it arrives");
    assert_eq!((scene.jumps, scene.leaps_ahead, w.journeys), (1, 1, 0));
    assert!(!scene.held.contains(&NavKey::Forward), "forward is let go");
}

/// With a portal or a known trap where the jump ahead would carry it, the jump goes straight up.
#[test]
fn a_stuck_walk_leaps_ahead_at_no_portal_and_no_trap() {
    for trap in [false, true] {
        let mut scene = Scene::new(vec![((-40.0, 5.0), (40.0, 5.0))]);
        let mut nav = Nav::default();
        let there = place(0.0, 9.0, 0.0);
        let mut portals = Vec::new();
        if trap {
            nav.walk_by = vec![(there, 1.5)];
        } else {
            portals.push(there);
        }
        walk(
            &mut scene,
            &mut nav,
            (0.0, 20.0),
            portals,
            60.0,
            Travel::Ask,
            true,
        );
        assert_eq!((scene.jumps, scene.leaps_ahead), (1, 0), "trap: {trap}");
    }
}

/// With a ledge where the jump ahead would carry it, a walk that takes no drops jumps straight up.
/// Any other walk leaps ahead.
#[test]
fn a_stuck_walk_that_takes_no_drops_leaps_off_no_ledge() {
    for no_drops in [true, false] {
        let mut scene = Scene::new(vec![((-40.0, 5.0), (40.0, 5.0))]);
        scene.ledges = vec![((-40.0, 9.0), (40.0, 9.0))];
        walk_set(
            &mut scene,
            &mut Nav::default(),
            (0.0, 20.0),
            Vec::new(),
            60.0,
            Travel::Ask,
            false,
            false,
            |nav| {
                if no_drops {
                    nav.keep_off_drops();
                }
            },
        );
        let ahead = u32::from(!no_drops);
        assert_eq!((scene.jumps, scene.leaps_ahead), (1, ahead), "{no_drops}");
    }
}

/// With no way round, the detour gives way at once to the step 75 degrees right, and from there
/// the walk runs past the wall's end to the target.
#[test]
fn with_no_detour_the_walk_steps_aside_and_arrives() {
    let mut scene = Scene::new(vec![((-1.5, 5.0), (1.5, 5.0))]);
    let mut nav = Nav::default();
    let w = walk(
        &mut scene,
        &mut nav,
        (0.0, 20.0),
        Vec::new(),
        60.0,
        Travel::NoWay,
        false,
    );
    assert_eq!(w.result, Some(Ok(())), "it arrives");
    assert_eq!(w.journeys, 1);
    assert_eq!(scene.jumps, 1, "one jump first");
    let east = scene.at.iter().map(|p| p.0).fold(f64::MIN, f64::max);
    assert!(
        east > 1.5,
        "it stepped right, past the wall's end: {east:.1}"
    );
    assert!(w.secs < 25.0, "{:.1} s", w.secs);
}

/// A portal to the right of the way: the step aside goes left instead, and keeps the body out of
/// the portal's keep-out.
#[test]
fn a_straight_walks_side_step_keeps_off_a_portal() {
    let mut scene = Scene::new(vec![((-1.5, 5.0), (1.5, 5.0))]);
    let mut nav = Nav::default();
    let portal = place(4.0, 4.0, 0.0);
    let w = walk(
        &mut scene,
        &mut nav,
        (0.0, 20.0),
        vec![portal],
        60.0,
        Travel::NoWay,
        false,
    );
    assert_eq!(w.result, Some(Ok(())), "it arrives");
    let west = scene.at.iter().map(|p| p.0).fold(f64::MAX, f64::min);
    assert!(west < -1.5, "it stepped left: {west:.1}");
    let nearest = scene
        .at
        .iter()
        .map(|&(x, y)| ((x - 4.0).powi(2) + (y - 4.0).powi(2)).sqrt())
        .fold(f64::MAX, f64::min);
    assert!(
        nearest >= super::PORTAL_KEEP_OUT - 0.1,
        "{nearest:.2} m from the portal"
    );
}

/// A wall too long to step round. A route's leg never gives up: the ladder starts over and over,
/// the three detours are used up and said once, the dungeon patrol is told it is stuck for good,
/// and the spot it stuck at sends later walks past it by the journey. Any other walk gives up,
/// `stuck` where the ladder would start over or `timeout` when the steps keep it moving.
#[test]
fn a_routes_leg_at_a_wall_too_long_never_gives_up_and_a_plain_walk_does() {
    let wall = || Scene::new(vec![((-40.0, 5.0), (40.0, 5.0))]);
    let mut scene = wall();
    let mut nav = Nav::default();
    let w = walk(
        &mut scene,
        &mut nav,
        (0.0, 20.0),
        Vec::new(),
        240.0,
        Travel::NoWay,
        true,
    );
    assert_eq!(w.result, None, "a route's leg never fails");
    assert_eq!(
        w.journeys,
        super::escape::DETOURS,
        "three detours, then only the escapes"
    );
    assert!(
        scene.jumps >= 2,
        "the ladder started over: {} jumps",
        scene.jumps
    );
    let said = nav.take_said();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].starts_with("Navigation couldn't find a way back"),
        "{}",
        said[0]
    );
    assert!(nav.take_stuck_for_good().is_some());
    let (from, to) = (place(-3.0, 0.0, 0.0), place(3.0, 10.0, 0.0));
    assert!(
        nav.snagged(&from, &to, w.secs),
        "a walk past where it stuck more than once is snagged"
    );
    assert!(!nav.snagged(&from, &to, w.secs + super::escape::SNAG_MEMORY + 1.0));
    let away = (place(60.0, 0.0, 0.0), place(60.0, 10.0, 0.0));
    assert!(!nav.snagged(&away.0, &away.1, w.secs));

    let mut scene = wall();
    let mut nav = Nav::default();
    let w = walk(
        &mut scene,
        &mut nav,
        (0.0, 20.0),
        Vec::new(),
        240.0,
        Travel::NoWay,
        false,
    );
    assert!(
        matches!(w.result.as_ref(), Some(Err(why)) if why == "stuck" || why == "timeout"),
        "{:?} after {:.0} s",
        w.result,
        w.secs
    );
}

/// A route's leg to a point no body can stand at, past a wall too long, whose journeys arrive
/// 3.8 m short where the travel snapped the goal. That is a stuck, not the point reached: the leg
/// never ends done there, its detours are used up and the dungeon patrol is told it is stuck for
/// good, both when the leg goes round from the start and when only its detours do.
#[test]
fn a_routes_leg_whose_journeys_stop_short_is_stuck_for_good() {
    for round in [false, true] {
        let mut scene = Scene::new(vec![((-40.0, 5.0), (40.0, 5.0))]);
        let mut nav = Nav::default();
        let w = walk_from(
            &mut scene,
            &mut nav,
            (0.0, 20.0),
            Vec::new(),
            240.0,
            Travel::Short(3.8),
            true,
            round,
        );
        assert_eq!(w.result, None, "round {round}: ended at {:.1} s", w.secs);
        assert_eq!(
            w.journeys,
            super::escape::DETOURS + u32::from(round),
            "round {round}: the detours used up"
        );
        assert!(nav.take_stuck_for_good().is_some(), "round {round}");
    }
    // Arriving within reach is arriving: the leg is done.
    let mut scene = Scene::new(vec![((-40.0, 5.0), (40.0, 5.0))]);
    let mut nav = Nav::default();
    let w = walk_from(
        &mut scene,
        &mut nav,
        (0.0, 20.0),
        Vec::new(),
        240.0,
        Travel::Short(0.5),
        true,
        true,
    );
    assert_eq!(w.result, Some(Ok(())));
}

/// A walk passing within the keep-out of a portal, or starting inside it, does not go straight.
#[test]
fn a_walk_near_a_portal_is_not_straight() {
    let portal = [place(0.0, 10.0, 0.0)];
    let near = |a: (f64, f64), b: (f64, f64)| {
        super::near_portal(&portal, &place(a.0, a.1, 0.0), &place(b.0, b.1, 0.0))
    };
    assert!(near((0.0, 0.0), (0.0, 20.0)), "through it");
    assert!(
        near((3.0, 0.0), (3.0, 20.0)),
        "beside it, within the keep-out"
    );
    assert!(near((1.0, 11.0), (1.0, 30.0)), "starting inside it");
    assert!(!near((5.0, 0.0), (5.0, 20.0)), "clear of it");
    assert!(!near((0.0, 0.0), (0.0, 5.0)), "stopping short of it");
}

/// What a run of a route's legs came to.
struct Ran {
    /// Whether each leg arrived.
    arrived: usize,
    /// How many times the run was let go before the last arrival.
    stops: usize,
    /// How near the body came to each point.
    nearest: Vec<f64>,
}

/// Walk `points` as a route's legs at `fps` frames a second, each leg asked for two frames after
/// the one before arrives, as the engine asks.
fn legs(scene: &mut Scene, points: &[(f64, f64)], range: f64, fps: f64, tight_last: bool) -> Ran {
    let (view, world, table) = (NoView, World::new(), CommandInterp::new());
    let mut nav = Nav::default();
    let dt = 1.0 / fps;
    let (mut now, mut leg, mut waiting) = (0.0, 0, Some(0));
    let (mut arrived, mut stops, mut ran) = (0, 0, false);
    while now < 60.0 && arrived < points.len() {
        now += dt;
        scene.carry(dt);
        if waiting == Some(0) {
            waiting = None;
            let at = |i: usize| place(points[i].0, points[i].1, 0.0);
            let next = (leg + 1 < points.len()).then(|| at(leg + 1));
            let id = i64::try_from(leg).expect("few") + 1;
            assert!(nav
                .start_walk(PLUGIN, id, at(leg), range, Vec::new(), now)
                .is_none());
            let tight = tight_last && leg + 1 == points.len();
            nav.steer_as_route(
                pyreal_automation::Steering::default(),
                next,
                true,
                tight,
                false,
            );
        } else if let Some(frames) = waiting.as_mut() {
            *frames -= 1;
        }
        let mut frame =
            HookFrame::new(&view, &world, &table, now, now, &[], &[]).with_places(&*scene);
        let ended = nav.step(&mut frame);
        let out = frame.into_output();
        scene.apply(&out.nav);
        if ran && !scene.autorun {
            stops += 1;
        }
        ran = scene.autorun;
        if let Some(s) = ended {
            assert!(s.result.is_ok(), "{:?}", s.result);
            arrived += 1;
            leg += 1;
            waiting = (leg < points.len()).then_some(2);
        }
    }
    let nearest = points
        .iter()
        .map(|q| {
            scene
                .at
                .iter()
                .map(|p| ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt())
                .fold(f64::MAX, f64::min)
        })
        .collect();
    Ran {
        arrived,
        stops,
        nearest,
    }
}

#[test]
fn a_routes_legs_are_run_one_into_the_next_without_stopping_at_any_frame_rate() {
    let points = [
        (0.0, 10.0),
        (2.0, 20.0),
        (5.0, 30.0),
        (5.0, 40.0),
        (3.0, 50.0),
    ];
    for fps in [30.0, 144.0] {
        let mut scene = Scene::new(Vec::new());
        let ran = legs(&mut scene, &points, 1.5, fps, false);
        assert_eq!(ran.arrived, points.len(), "{fps} fps");
        // Only the last, with nothing to run on to, stops the run.
        assert!(ran.stops <= 1, "{fps} fps: stopped {} times", ran.stops);
        for (i, d) in ran.nearest.iter().enumerate() {
            assert!(*d <= 1.6, "{fps} fps: point {i} missed by {d:.2} m");
        }
        assert!(!scene.autorun, "{fps} fps: it stops at the end");
    }
}

#[test]
fn a_leg_to_a_point_behind_stands_and_turns_first_and_one_a_little_off_turns_as_it_runs() {
    let mut behind = Scene::new(Vec::new());
    let ran = legs(&mut behind, &[(0.0, -10.0)], 1.5, 30.0, false);
    assert_eq!(ran.arrived, 1);
    let drifted = behind.at.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    assert!(drifted < 0.05, "it ran {drifted:.2} m the wrong way");

    // About fourteen degrees off, under the twenty it stands at.
    let mut aside = Scene::new(Vec::new());
    let ran = legs(&mut aside, &[(5.0, 20.0)], 1.5, 30.0, false);
    assert_eq!(ran.arrived, 1);
    let first = aside.at[2];
    assert!(first.1 > 0.1, "it set off at once: {first:?}");
}

#[test]
fn a_saved_routes_corner_is_turned_at_the_reach_with_no_look_at_the_way_on() {
    // RynthAi gates a corner only on its own planner's walks, never on a saved route: with a
    // wall along the leg after the corner the turn still comes at the point's reach.
    let wall = ((0.4, 9.6), (9.0, 9.6));
    let points = [(0.0, 10.0), (10.0, 10.0)];
    let mut scene = Scene::new(vec![wall]);
    let ran = legs(&mut scene, &points, 1.5, 30.0, false);
    assert!(ran.arrived >= 1);
    assert!(
        ran.nearest[0] > 1.0 && ran.nearest[0] <= 1.6,
        "turned {:.2} m short of the corner",
        ran.nearest[0]
    );
}

#[test]
fn a_doorway_point_with_a_point_after_it_is_run_through_without_stopping() {
    // RynthAi stops at no point it walks to with another after it, a tight one included.
    let mut scene = Scene::new(Vec::new());
    let (view, world, table) = (NoView, World::new(), CommandInterp::new());
    let mut nav = Nav::default();
    let dt = 1.0 / 30.0;
    assert!(nav
        .start_walk(PLUGIN, 1, place(0.0, 8.0, 0.0), 1.5, Vec::new(), 0.0)
        .is_none());
    nav.steer_as_route(
        pyreal_automation::Steering::default(),
        Some(place(0.0, 20.0, 0.0)),
        true,
        true,
        false,
    );
    let mut now = 0.0;
    loop {
        now += dt;
        assert!(now < 20.0, "the doorway point was never reached");
        scene.carry(dt);
        let mut frame =
            HookFrame::new(&view, &world, &table, now, now, &[], &[]).with_places(&scene);
        let ended = nav.step(&mut frame);
        let out = frame.into_output();
        scene.apply(&out.nav);
        if ended.is_some() {
            break;
        }
    }
    assert!(scene.autorun, "it ran on past the doorway point");
}

#[test]
fn the_first_leg_after_a_teleport_turns_in_place_from_a_small_angle() {
    // About fourteen degrees off: a leg runs at once, the first after a teleport turns first.
    for (turn_first, sets_off) in [(false, true), (true, false)] {
        let mut scene = Scene::new(Vec::new());
        let (view, world, table) = (NoView, World::new(), CommandInterp::new());
        let mut nav = Nav::default();
        let dt = 1.0 / 30.0;
        assert!(nav
            .start_walk(PLUGIN, 1, place(5.0, 20.0, 0.0), 1.5, Vec::new(), 0.0)
            .is_none());
        nav.steer_as_route(
            pyreal_automation::Steering::default(),
            None,
            false,
            false,
            turn_first,
        );
        // The first frame: the turn is still to be made.
        scene.carry(dt);
        let mut frame = HookFrame::new(&view, &world, &table, dt, dt, &[], &[]).with_places(&scene);
        let _ = nav.step(&mut frame);
        let out = frame.into_output();
        scene.apply(&out.nav);
        assert_eq!(scene.autorun, sets_off, "turn first {turn_first}");
    }
}

#[test]
fn a_leg_to_a_jump_comes_within_a_metre_and_stands_on_it() {
    let mut scene = Scene::new(Vec::new());
    let ran = legs(&mut scene, &[(0.0, 8.0)], 1.5, 30.0, true);
    assert_eq!(ran.arrived, 1);
    let (x, y) = xy(&scene.me);
    let off = (x.powi(2) + (y - 8.0).powi(2)).sqrt();
    assert!(off <= 1.0 && !scene.autorun, "{off:.2} m off");
}

/// A walk 20 m north that opens doors, past a shut door that never opens, standing at `door`,
/// with the server saying it is locked after each use when `locked`: how often it was used, and
/// whether the walk arrived.
fn walk_by_a_door(door: (f64, f64), doors: OpensDoors, locked: bool) -> (usize, bool) {
    let (view, table) = (NoView, CommandInterp::new());
    let id = ObjectId(0x7200_0001);
    let mut world = World::new();
    let mut it = pyreal_client_model::Weenie::new(id);
    it.pwd.name = "Door".into();
    it.pwd.bitfield = 0x1000;
    it.valid = true;
    world.tables.weenies.insert(id, it);
    let mut scene = Scene::new(Vec::new());
    scene.objects.insert(id, place(door.0, door.1, 0.0));
    let mut nav = Nav::default();
    assert!(nav
        .start_walk(PLUGIN, 1, place(0.0, 20.0, 0.0), 1.0, Vec::new(), 0.0)
        .is_none());
    nav.open_doors_on_walk(doors);
    let dt = 1.0 / 30.0;
    let (mut now, mut uses, mut used, mut stepping) = (0.0, 0, false, 0);
    let said = [id];
    while now < 60.0 {
        now += dt;
        scene.carry(dt);
        let mut frame =
            HookFrame::new(&view, &world, &table, now, now, &[], &[]).with_places(&scene);
        // The server steps the character to the door before it answers.
        frame.server_moving = used;
        if used {
            stepping += 1;
        }
        if stepping == 3 {
            (used, stepping) = (false, 0);
            if locked {
                frame.locked = &said;
            }
        }
        let ended = nav.step(&mut frame);
        let out = frame.into_output();
        scene.apply(&out.nav);
        let n = out
            .requests
            .iter()
            .filter(|r| matches!(r, pyreal_client_contract::UiRequest::Use(o) if *o == id))
            .count();
        uses += n;
        used |= n > 0;
        if let Some(s) = ended {
            return (uses, s.result.is_ok());
        }
    }
    (uses, false)
}

/// RynthAi's door controller: a door that stays shut with no answer from the server is used
/// three times, six seconds apart, then the walk stands five seconds and tries it again, as long
/// as it stands in range. One the server says is locked is left alone for thirty seconds, and
/// the walk goes on.
#[test]
fn a_walk_that_opens_doors_uses_one_in_range_and_leaves_a_locked_one() {
    let any = OpensDoors {
        range: 4.5,
        on_path: false,
    };
    assert_eq!(walk_by_a_door((3.0, 10.0), any, false), (8, false));
    assert_eq!(walk_by_a_door((3.0, 10.0), any, true), (1, true));
    // Beside the way and further off than a step: not one for a walk that opens only its own.
    let own = OpensDoors {
        on_path: true,
        ..any
    };
    assert_eq!(walk_by_a_door((3.0, 10.0), own, true), (0, true));
    assert_eq!(walk_by_a_door((0.5, 10.0), own, true), (1, true));
    // Out of range of the whole way.
    assert_eq!(walk_by_a_door((8.0, 10.0), any, false), (0, true));
}

/// A move along north uses the shut door on its own floor, not one under it a little nearer on the
/// map.
#[test]
fn a_move_along_uses_the_door_on_its_own_floor() {
    let (view, table) = (NoView, CommandInterp::new());
    let (below, here) = (ObjectId(0x7200_0001), ObjectId(0x7200_0002));
    let mut world = World::new();
    let mut scene = Scene::new(Vec::new());
    for (id, ahead, height) in [(below, 0.8, -6.0), (here, 1.0, 0.0)] {
        let mut it = pyreal_client_model::Weenie::new(id);
        it.pwd.name = "Door".into();
        it.pwd.bitfield = 0x1000;
        it.valid = true;
        world.tables.weenies.insert(id, it);
        let mut at = place(0.0, ahead, 0.0);
        at.frame.origin.z += height;
        scene.objects.insert(id, at);
    }
    let mut nav = Nav::default();
    let goal = super::Goal::MoveAlong {
        points: vec![place(0.0, 20.0, 0.0)],
        range: 1.0,
    };
    assert!(nav.start("another", 1, goal, 0.0).is_none());
    let mut frame = HookFrame::new(&view, &world, &table, 0.1, 0.1, &[], &[]).with_places(&scene);
    nav.step(&mut frame);
    let used: Vec<ObjectId> = frame
        .into_output()
        .requests
        .iter()
        .filter_map(|r| match r {
            pyreal_client_contract::UiRequest::Use(o) => Some(*o),
            _ => None,
        })
        .collect();
    assert_eq!(used, [here]);
}

/// A door locked for one character is tried by the next, who may hold its key.
#[test]
fn a_door_locked_for_one_character_is_used_by_the_next() {
    let (view, table) = (NoView, CommandInterp::new());
    let door = ObjectId(0x7200_0001);
    let mut world = World::new();
    let mut scene = Scene::new(Vec::new());
    let mut it = pyreal_client_model::Weenie::new(door);
    it.pwd.name = "Door".into();
    it.pwd.bitfield = 0x1000;
    it.valid = true;
    world.tables.weenies.insert(door, it);
    scene.objects.insert(door, place(0.0, 1.0, 0.0));
    let mut nav = Nav::default();
    let said = [door];
    for (n, now, who, used) in [(1, 0.1, 1, 0), (2, 0.2, 1, 0), (3, 0.3, 2, 1)] {
        world.player = Some(ObjectId(0x5000_0000 + who));
        let goal = super::Goal::MoveAlong {
            points: vec![place(0.0, 20.0, 0.0)],
            range: 1.0,
        };
        nav.start("another", n, goal, 0.0);
        let mut frame =
            HookFrame::new(&view, &world, &table, now, now, &[], &[]).with_places(&scene);
        if n == 1 {
            frame.locked = &said;
        }
        nav.step(&mut frame);
        let uses = frame
            .into_output()
            .requests
            .iter()
            .filter(|r| matches!(r, pyreal_client_contract::UiRequest::Use(o) if *o == door))
            .count();
        assert_eq!(uses, used, "walk {n}");
    }
}

/// While the server has control (it walks the character to something the player used), a walk
/// presses nothing and asks no turn, and goes on afterwards as if the wait had not been.
#[test]
fn a_walk_waits_while_the_server_has_control_and_goes_on_after() {
    let mut scene = Scene::new(Vec::new());
    scene.me = place(0.0, 0.0, 90.0);
    let mut nav = Nav::default();
    let (view, world, table) = (NoView, World::new(), CommandInterp::new());
    let dt = 1.0 / 30.0;
    let mut now = 0.0;
    assert!(nav
        .start_walk(PLUGIN, 1, place(0.0, 20.0, 0.0), 1.0, Vec::new(), now)
        .is_none());
    let status = TravelStatus::default();
    let mut ended = None;
    while now < 60.0 && ended.is_none() {
        now += dt;
        scene.carry(dt);
        let server = now < 20.0;
        let mut frame = HookFrame::new(&view, &world, &table, now, now, &[], &[])
            .with_places(&scene)
            .with_travel(&status, None)
            .with_server_control(server);
        ended = nav.step(&mut frame);
        let out = frame.into_output();
        if server {
            assert!(
                out.nav
                    .iter()
                    .all(|r| matches!(r, NavRequest::Hold(_, false) | NavRequest::Autorun(false))),
                "at {now:.1} s: {:?}",
                out.nav
            );
            assert!(ended.is_none() && nav.works_on(PLUGIN, 1));
            assert!(xy(&scene.me).1.abs() < 0.01, "the body stood");
        }
        scene.apply(&out.nav);
    }
    let ended = ended.expect("it ends");
    assert_eq!(ended.result.map(|_| ()), Ok(()), "it arrives");
    assert!(now < 35.0, "{now:.1} s");
}

/// A walk whose line passes within a trap's reach crosses it; one that passes farther off, or
/// on another floor, does not.
#[test]
fn a_walk_crosses_a_trap_only_within_its_reach_and_sway_and_on_its_floor() {
    use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};
    let at = |x: f32, y: f32, z: f32| {
        Position::new(
            CellId(0x5B48_0369),
            Frame::new(Vec3::new(x, y, z), Quat::IDENTITY),
        )
    };
    let traps = vec![(at(10.0, 0.0, 0.0), 1.87)];
    let (a, b) = (at(0.0, 0.0, 0.0), at(20.0, 0.0, 0.0));
    assert!(crate::nav::crosses_trap(&traps, &a, &b), "straight over it");
    let (g, h) = (at(0.0, 2.0, 0.0), at(20.0, 2.0, 0.0));
    assert!(
        crate::nav::crosses_trap(&traps, &g, &h),
        "2 m to its side: the body sways that far"
    );
    let (c, d) = (at(0.0, 2.5, 0.0), at(20.0, 2.5, 0.0));
    assert!(
        !crate::nav::crosses_trap(&traps, &c, &d),
        "2.5 m to its side"
    );
    let (e, f) = (at(0.0, 0.0, 6.0), at(20.0, 0.0, 6.0));
    assert!(
        !crate::nav::crosses_trap(&traps, &e, &f),
        "a floor above it"
    );
}

/// A walk aimed at a point within a trap's reach or sway stops outside them, on the side it comes
/// from; one aimed elsewhere, or from on the plate, is left alone.
#[test]
fn a_walk_aimed_onto_a_trap_stops_short_of_it_on_its_own_side() {
    use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};
    let at = |x: f32, y: f32| {
        Position::new(
            CellId(0x5B48_0388),
            Frame::new(Vec3::new(x, y, 0.0), Quat::IDENTITY),
        )
    };
    // The corridor's plate, and the patrol's point for its room 2.1 m short of it.
    let traps = vec![(at(340.05, -70.59), 1.87)];
    let here = at(340.0, -55.0);
    let short = crate::nav::short_of_trap(&traps, &here, &at(340.0, -68.5)).expect("moved");
    let off = f64::from((short.frame.origin.y - -70.59).abs());
    let keep = 1.87 + crate::nav::TRAP_SWAY;
    assert!(
        off >= keep && short.frame.origin.y > -70.59,
        "stopped {off:.2} m short, on the way in"
    );
    assert!(crate::nav::short_of_trap(&traps, &here, &at(340.0, -60.0)).is_none());
    assert!(crate::nav::short_of_trap(&traps, &at(340.0, -69.5), &at(340.0, -68.5)).is_none());
}

/// A walk that stops at its point stops further off a trap, for a point just outside its reach
/// and sway too, which the body ran on past into the plate in the simulator.
#[test]
fn a_walk_that_stops_by_a_trap_stops_further_off_it() {
    use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};
    let at = |x: f32, y: f32| {
        Position::new(
            CellId(0x5D45_0229),
            Frame::new(Vec3::new(x, y, 0.0), Quat::IDENTITY),
        )
    };
    let traps = vec![(at(50.0, -40.0), 1.87)];
    let here = at(50.0, -30.0);
    // 2.4 m from the plate's middle: outside its reach and sway.
    let to = at(50.0, -37.6);
    assert!(crate::nav::short_of_trap(&traps, &here, &to).is_none());
    let short = crate::nav::stop_short_of_trap(&traps, &here, &to).expect("moved");
    let off = f64::from(short.frame.origin.y - -40.0);
    let keep =
        1.87 + crate::nav::TRAP_SWAY + super::escape::SHORT_OF_TRAP + super::escape::STOP_BY_TRAP;
    assert!((off - keep).abs() < 0.01, "stopped {off:.2} m off");
    assert!(crate::nav::stop_short_of_trap(&traps, &here, &at(50.0, -36.0)).is_none());
}

/// A route's leg runs on to its next point only when its own point was not stopped short of a
/// trap and the way on crosses none.
#[test]
fn a_leg_stopped_short_of_a_trap_does_not_run_on() {
    use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};
    let at = |x: f32, y: f32| {
        Position::new(
            CellId(0x5D45_0229),
            Frame::new(Vec3::new(x, y, 0.0), Quat::IDENTITY),
        )
    };
    let traps = vec![(at(50.0, -40.0), 1.87)];
    let to = at(50.0, -43.0);
    assert!(crate::nav::runs_on_to(&traps, false, &to, at(55.0, -43.0)).is_some());
    assert!(crate::nav::runs_on_to(&traps, true, &to, at(55.0, -43.0)).is_none());
    assert!(
        crate::nav::runs_on_to(&traps, false, &to, at(50.0, -35.0)).is_none(),
        "over the plate"
    );
}

/// The walk key held by a trap is let go of once the body has stood still a moment, not with the
/// movement's own keys: let go together, the run cycle carried the body metres on (the
/// simulator, onto the plate). Inside a trap's reach it is not held, and the player's own
/// movement takes it at once.
#[test]
fn the_walk_key_by_a_trap_is_let_go_of_once_the_body_stands_still() {
    let (view, table) = (NoView, CommandInterp::new());
    let world = World::new();
    let mut scene = Scene::new(Vec::new());
    let mut nav = Nav {
        walk_by: vec![(place(5.0, 0.0, 0.0), 1.87)],
        ..Nav::default()
    };
    assert!(nav
        .start_walk(
            crate::automation::NATIVE,
            1,
            place(20.0, 0.0, 0.0),
            1.0,
            Vec::new(),
            0.0
        )
        .is_none());
    let walk = |nav: &mut Nav, scene: &Scene, now: f64, player: bool| {
        let mut frame =
            HookFrame::new(&view, &world, &table, now, now, &[], &[]).with_places(scene);
        frame.player_input = player;
        nav.pace_by_traps(&mut frame);
        frame.into_output().nav.iter().find_map(|r| match r {
            NavRequest::Hold(NavKey::Walk, down) => Some(*down),
            _ => None,
        })
    };
    assert_eq!(
        walk(&mut nav, &scene, 0.0, false),
        Some(true),
        "walked by the trap"
    );
    // The movement ends with the body still going.
    nav.running = None;
    let mut now = 0.0;
    for i in 0..10 {
        now += 1.0 / 30.0;
        scene.put(0.0, 0.2 * f64::from(i), 0.0);
        assert_eq!(
            walk(&mut nav, &scene, now, false),
            None,
            "held while it moves"
        );
    }
    let mut let_go = None;
    for _ in 0..30 {
        now += 1.0 / 30.0;
        if walk(&mut nav, &scene, now, false) == Some(false) {
            let_go = Some(now);
            break;
        }
    }
    let at = let_go.expect("let go of");
    assert!(
        at - 1.0 / 3.0 >= super::STILL_FOR - 0.05,
        "after standing still {at:.2}"
    );
    // Inside the trap's reach, and with the player moving, it is not held.
    assert!(nav
        .start_walk(
            crate::automation::NATIVE,
            2,
            place(20.0, 0.0, 0.0),
            1.0,
            Vec::new(),
            now
        )
        .is_none());
    scene.put(4.0, 0.0, 0.0);
    assert_eq!(
        walk(&mut nav, &scene, now + 0.1, false),
        None,
        "inside its reach"
    );
    scene.put(2.0, 0.0, 0.0);
    assert_eq!(walk(&mut nav, &scene, now + 0.2, false), Some(true));
    assert_eq!(
        walk(&mut nav, &scene, now + 0.3, true),
        Some(false),
        "the player's"
    );
}

/// A short walk to beside a trap goes on the forward key, not under the run lock: a run let go
/// of a moment after it began played its run cycle out, 2.7 m on onto the plate (the simulator,
/// the Tusker Holding's entrance). A longer walk, or one far from a trap, runs.
#[test]
fn a_short_walk_to_beside_a_trap_is_walked_not_run() {
    let traps = vec![(place(0.0, 6.0, 0.0), 1.87)];
    assert!(crate::nav::walks_up_to_trap(
        &traps,
        &place(0.0, 0.0, 0.0),
        &place(0.0, 3.0, 0.0)
    ));
    assert!(!crate::nav::walks_up_to_trap(
        &traps,
        &place(0.0, -10.0, 0.0),
        &place(0.0, 3.0, 0.0)
    ));
    assert!(!crate::nav::walks_up_to_trap(
        &traps,
        &place(20.0, 0.0, 0.0),
        &place(23.0, 0.0, 0.0)
    ));
    let controls = |walk_up: bool| {
        let (view, world, table) = (NoView, World::new(), CommandInterp::new());
        let scene = Scene::new(Vec::new());
        let mut nav = Nav::default();
        assert!(nav
            .start_walk(PLUGIN, 1, place(0.0, 3.0, 0.0), 0.5, Vec::new(), 0.0)
            .is_none());
        nav.steer_as_walk(pyreal_automation::Steering::default());
        if walk_up {
            nav.walk_up();
        }
        let mut asked = Vec::new();
        for i in 1..10 {
            let now = f64::from(i) / 30.0;
            let mut frame =
                HookFrame::new(&view, &world, &table, now, now, &[], &[]).with_places(&scene);
            let _ = nav.step(&mut frame);
            asked.extend(frame.into_output().nav);
        }
        (
            asked.contains(&NavRequest::Hold(NavKey::Forward, true)),
            asked.contains(&NavRequest::Autorun(true)),
        )
    };
    assert_eq!(controls(true), (true, false), "walked on the forward key");
    assert_eq!(controls(false), (false, true), "run under the run lock");
}

/// A thing lying within a trap's reach, sway and a use's reach on its floor is by the trap.
#[test]
fn a_thing_within_a_traps_reach_sway_and_a_use_is_by_it() {
    use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};
    let at = |x: f32, y: f32, z: f32| {
        Position::new(
            CellId(0x5D45_0143),
            Frame::new(Vec3::new(x, y, z), Quat::IDENTITY),
        )
    };
    let traps = vec![(at(68.87, -77.31, -24.0), 1.87)];
    assert!(
        crate::nav::by_trap(&traps, &at(68.87, -80.0, -24.0)),
        "2.7 m off"
    );
    assert!(
        !crate::nav::by_trap(&traps, &at(68.87, -81.0, -24.0)),
        "3.7 m off"
    );
    assert!(
        !crate::nav::by_trap(&traps, &at(68.87, -77.31, -18.0)),
        "a floor above"
    );
}

/// With traps never crossed, the native automation's journeys and walks through ask the travel
/// to keep off them; another plugin's journey is as it asked.
#[test]
fn the_native_automations_journeys_keep_off_traps_when_told() {
    use pyreal_client_runtime::travel::TravelTarget;
    use pyreal_primitives::{CellId, Frame, Quat, Vec3};
    let to = Position::new(
        CellId(0x5D45_0144),
        Frame::new(Vec3::new(70.0, -82.0, -24.0), Quat::IDENTITY),
    );
    let crossing = |nav: &mut Nav| match nav.travel_out.last() {
        Some(TravelRequest::Go { allow, .. } | TravelRequest::Through { allow, .. }) => {
            allow.cross_traps
        }
        other => panic!("{other:?}"),
    };
    let native = crate::automation::NATIVE;
    let mut nav = Nav::default();
    nav.start_journey(
        native,
        1,
        TravelTarget::Place(to),
        crate::nav::on_foot(),
        false,
    );
    assert!(
        crossing(&mut nav),
        "crossed where there is no other way, by default"
    );
    nav.keep_off_traps = true;
    nav.start_journey(
        native,
        2,
        TravelTarget::Place(to),
        crate::nav::escape::detour(),
        false,
    );
    assert!(!crossing(&mut nav), "a detour keeps off them");
    nav.start_through(native, 3, vec![to, to], crate::nav::on_foot());
    assert!(!crossing(&mut nav), "so does a walk through rooms");
    nav.start_journey(
        "another",
        4,
        TravelTarget::Place(to),
        crate::nav::on_foot(),
        false,
    );
    assert!(crossing(&mut nav), "another plugin's journey is its own");
}

/// Private issue 8: a walk gone round as a journey went for the very spot a monster stood on, and
/// circled it. It ends within its range, though not through a wall.
#[test]
fn a_journey_ends_within_its_range_once_the_way_there_is_clear() {
    use pyreal_client_runtime::travel::TravelTarget;
    let (view, world, table) = (NoView, World::new(), CommandInterp::new());
    let news = TravelStatus::default();
    let to = place(0.0, 5.0, 0.0);
    for (range, walls, from, ends) in [
        (Some(2.0), vec![], 3.5, true),
        (Some(2.0), vec![], 2.5, false),
        (Some(2.0), vec![((-1.0, 4.0), (1.0, 4.0))], 3.5, false),
        (None, vec![], 3.5, false),
    ] {
        let mut scene = Scene::new(walls);
        scene.put(0.0, from, 0.0);
        let mut nav = Nav::default();
        nav.start_journey(
            PLUGIN,
            1,
            TravelTarget::Place(to),
            crate::nav::on_foot(),
            false,
        );
        if let Some(r) = range {
            nav.journey_ends_within(to, r);
        }
        let frame = HookFrame::new(&view, &world, &table, 0.0, 0.0, &[], &[])
            .with_places(&scene)
            .with_travel(&news, None);
        let (settled, _) = nav.travel_news(&frame);
        assert_eq!(settled.iter().any(|s| s.result.is_ok()), ends, "{from}");
        assert_eq!(nav.works_on(PLUGIN, 1), !ends, "{from}");
        let cancelled = matches!(nav.travel_out.last(), Some(TravelRequest::Cancel { .. }));
        assert_eq!(cancelled, ends, "{from}");
    }
}

/// A monster right behind a locked door: the walk there stands as near as it gets, and ends with
/// the door's word rather than pressing on until its time is out.
#[test]
fn a_journey_within_its_range_of_a_spot_behind_a_shut_door_ends_there_after_a_moment() {
    use pyreal_client_runtime::travel::TravelTarget;
    let (view, table) = (NoView, CommandInterp::new());
    let news = TravelStatus::default();
    let to = place(0.0, 5.0, 0.0);
    let id = ObjectId(0x7200_0001);
    // The door between, one walked away from along the wall, one beside the way, the wall alone.
    for (door, walks, ends) in [
        (Some((0.6, 4.0)), false, true),
        (Some((0.6, 4.0)), true, false),
        (Some((3.0, 4.0)), false, false),
        (None, false, false),
    ] {
        let mut world = World::new();
        let mut scene = Scene::new(vec![((-1.0, 4.0), (1.0, 4.0))]);
        scene.put(0.0, 3.5, 0.0);
        if let Some((x, y)) = door {
            let mut it = pyreal_client_model::Weenie::new(id);
            it.pwd.name = "Door".into();
            it.pwd.bitfield = 0x1000;
            it.valid = true;
            world.tables.weenies.insert(id, it);
            scene.objects.insert(id, place(x, y, 0.0));
        }
        let mut nav = Nav::default();
        let on_foot = crate::nav::on_foot();
        nav.start_journey(PLUGIN, 1, TravelTarget::Place(to), on_foot, false);
        nav.journey_ends_within(to, if walks { 40.0 } else { 2.0 });
        let mut ended = None;
        for tick in 0..100 {
            let now = f64::from(tick) * 0.1;
            if walks {
                scene.put(0.0, 3.5 - now * 2.0, 0.0);
            }
            let frame = HookFrame::new(&view, &world, &table, now, now, &[], &[])
                .with_places(&scene)
                .with_travel(&news, None);
            let (settled, _) = nav.travel_news(&frame);
            if let Some(s) = settled.first() {
                ended = Some((now, s.result.clone()));
                break;
            }
        }
        match ended {
            Some((at, why)) => {
                assert!(ends && (2.5..=3.5).contains(&at), "{door:?} at {at}");
                assert_eq!(why.err().as_deref(), Some("door_shut"));
            }
            None => assert!(!ends, "{door:?}"),
        }
    }
}

/// In a dungeon, a route's leg whose straight walk on to its point is no longer clear goes round
/// at the first look, a fifth of a second in, rather than running into the wall until the
/// watchdog's second look finds it stuck (RynthAi, Crystalline on Mattekar, 2026-12-15). Once a
/// point: its detours stay three in all, the last left to the ladder. Outdoors it waits as ever.
#[test]
fn a_routes_leg_in_a_dungeon_goes_round_at_once_when_its_straight_walk_is_not_clear() {
    let wall = |indoor: bool| {
        let mut s = Scene::new(vec![((-40.0, 5.0), (40.0, 5.0))]);
        s.indoor = indoor;
        s.put(0.0, 0.0, 0.0);
        s
    };
    let mut scene = wall(true);
    let mut nav = Nav::default();
    let w = walk(
        &mut scene,
        &mut nav,
        (0.0, 20.0),
        Vec::new(),
        4.0,
        Travel::Ask,
        true,
    );
    assert_eq!(w.journeys, 1, "a detour at once");
    assert!(w.secs < 0.5, "{:.2} s", w.secs);

    let mut scene = wall(false);
    let mut nav = Nav::default();
    let w = walk(
        &mut scene,
        &mut nav,
        (0.0, 20.0),
        Vec::new(),
        4.0,
        Travel::Ask,
        true,
    );
    assert_eq!(w.journeys, 0, "outdoors, the ladder's own time");

    let mut scene = wall(true);
    let mut nav = Nav::default();
    let w = walk(
        &mut scene,
        &mut nav,
        (0.0, 20.0),
        Vec::new(),
        240.0,
        Travel::NoWay,
        true,
    );
    assert_eq!(w.result, None);
    assert_eq!(
        w.journeys,
        super::escape::DETOURS,
        "no more detours than ever"
    );
}

/// The dungeon patrol's own route, stuck 2.6 m short of a plain point behind a wall: the point is
/// passed as blocked at the first stuck (RynthAi's `PatrolBlockedYd`). The player's own route
/// keeps it and climbs the ladder; a point farther off is kept by the patrol too.
#[test]
fn the_patrols_own_plain_point_a_few_metres_past_a_wall_is_passed_as_blocked() {
    let run = |to: (f64, f64), patrol: bool| {
        let mut scene = Scene::new(vec![((-40.0, 5.0), (40.0, 5.0))]);
        let mut nav = Nav::default();
        walk_set(
            &mut scene,
            &mut nav,
            to,
            Vec::new(),
            60.0,
            Travel::NoWay,
            true,
            false,
            |n| {
                if patrol {
                    n.pass_blocked_points();
                }
            },
        )
    };
    let w = run((0.0, 7.5), true);
    assert_eq!(w.result, Some(Ok(())), "passed");
    assert_eq!(w.journeys, 0, "with no detour");
    assert!(w.secs < 11.0, "at the first stuck: {:.1} s", w.secs);
    assert_eq!(
        run((0.0, 7.5), false).result,
        None,
        "the player's route keeps it"
    );
    assert_eq!(run((0.0, 12.0), true).result, None, "too far to pass");
}

/// The native automation walks where it would run while a plate is within four metres of its
/// reach on its floor.
#[test]
fn a_plate_near_by_is_walked_past() {
    use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};
    let at = |x: f32, y: f32, z: f32| {
        Position::new(
            CellId(0x5D45_0229),
            Frame::new(Vec3::new(x, y, z), Quat::IDENTITY),
        )
    };
    let traps = vec![(at(50.0, -40.0, 0.0), 1.87)];
    assert!(
        super::escape::near_trap(&traps, &at(45.0, -40.0, 0.0)),
        "5 m off"
    );
    assert!(
        !super::escape::near_trap(&traps, &at(43.5, -40.0, 0.0)),
        "6.5 m off"
    );
    assert!(
        !super::escape::near_trap(&traps, &at(48.0, -40.0, 6.0)),
        "the floor above"
    );
}

/// A leg gone round by a journey lets go of the run the walk held: the journey stops to turn,
/// which a run left on carried in a wide arc at full speed (the simulator, onto a plate).
#[test]
fn a_leg_gone_round_by_a_journey_lets_go_of_the_walks_run() {
    let mut nav = Nav::default();
    assert!(nav
        .start_walk(PLUGIN, 1, place(10.0, 0.0, 0.0), 1.0, Vec::new(), 0.0)
        .is_none());
    nav.run_owner = Some(PLUGIN.to_owned());
    nav.held.push(NavKey::Forward);
    assert!(nav.go_round().is_empty());
    assert!(nav.parked.is_some(), "the walk is put aside");
    assert!(
        nav.run_owner.is_none() && nav.release,
        "the run lock is let go"
    );
    assert!(
        nav.held.is_empty() && nav.unheld.contains(&NavKey::Forward),
        "and the forward key"
    );
}

/// The pack of a character with three keys, two of one name, and a lockpick it is trained to use.
#[derive(Debug)]
struct Keyring([ObjectId; 5]);
impl pyreal_client_contract::GameView for Keyring {
    fn container_contents(&self, _id: ObjectId) -> &[ObjectId] {
        &self.0
    }
    fn skill_advancement(&self, id: u32) -> Option<pyreal_client_contract::SkillAdvancement> {
        (id == pyreal_automation::hunt::LOCKPICK_SKILL).then(|| {
            pyreal_client_contract::SkillAdvancement {
                sac: 2,
                ..Default::default()
            }
        })
    }
}

/// A route's leg past the locked door at (3, 10), which `opener` unlocks: what was used in turn, a
/// use of the door itself as the door, and whether the leg arrived. The door is answered through
/// a journey standing at it when `journey`.
fn leg_by_a_locked_door(opener: u32, on: bool, journey: bool) -> (Vec<u32>, bool) {
    use pyreal_client_contract::UiRequest;
    use pyreal_client_runtime::frame_hook::Outcome;
    let door = ObjectId(0x7200_0001);
    let me = ObjectId(0x5000_0001);
    let ids = [11, 12, 13, 14, 15].map(ObjectId);
    let names = [
        "Old Key",
        "Old Key",
        "Sturdy Iron Key",
        "Crystal Keyring",
        "Reliable Lockpick",
    ];
    let view = Keyring(ids);
    let table = CommandInterp::new();
    let mut world = World::new();
    world.player = Some(me);
    for (id, name) in ids.into_iter().zip(names) {
        let mut it = pyreal_client_model::Weenie::new(id);
        it.pwd.name = name.into();
        world.tables.weenies.insert(id, it);
    }
    let mut it = pyreal_client_model::Weenie::new(door);
    it.pwd.name = "Door".into();
    it.pwd.bitfield = 0x1000;
    it.valid = true;
    world.tables.weenies.insert(door, it);
    let mut scene = Scene::new(Vec::new());
    scene.objects.insert(door, place(3.0, 10.0, 0.0));
    let mut nav = Nav {
        unlock_doors: on,
        ..Nav::default()
    };
    assert!(nav
        .start_walk(PLUGIN, 1, place(0.0, 20.0, 0.0), 1.0, Vec::new(), 0.0)
        .is_none());
    nav.steer_as_route(crate::nav::Steering::default(), None, false, false, false);
    let mut status = TravelStatus::default();
    if journey {
        assert!(nav.go_round().is_empty());
        status.trip = Some(pyreal_client_runtime::travel::TripView {
            id: nav.journey.as_ref().expect("a journey").travel,
            legs: Vec::new(),
            leg: 0,
            target: None,
            route: Vec::new(),
            way: Vec::new(),
            goal: place(0.0, 20.0, 0.0),
            locked_door: Some(door),
        });
    } else {
        nav.open_doors_on_walk(OpensDoors {
            range: 4.5,
            on_path: false,
        });
    }
    let (mut used, mut unlocked) = (Vec::new(), false);
    let (mut said, mut outcomes) = (Vec::new(), Vec::new());
    let mut now = 0.0;
    while now < 90.0 {
        now += 1.0 / 30.0;
        scene.carry(1.0 / 30.0);
        let mut frame = HookFrame::new(&view, &world, &table, now, now, &[], &[])
            .with_places(&scene)
            .with_travel(&status, None)
            .with_outcomes(&outcomes);
        frame.locked = &said;
        let ended = nav.step(&mut frame);
        nav.flush_travel(&mut frame);
        let out = frame.into_output();
        scene.apply(&out.nav);
        said.clear();
        outcomes.clear();
        for r in &out.requests {
            match r {
                UiRequest::Use(o) if *o == door => {
                    used.push(door.0);
                    if unlocked {
                        return (used, true);
                    }
                    said.push(door);
                    outcomes.push(Outcome::UseDone { failure: 0 });
                }
                UiRequest::UseOn { item, target, .. } if *target == door => {
                    used.push(item.0);
                    unlocked = item.0 == opener;
                    let fits = unlocked || item.0 == 15;
                    outcomes.push(Outcome::UseDone {
                        failure: if fits { 0 } else { 0x4B2 },
                    });
                }
                _ => {}
            }
        }
        let shut =
            |r: &TravelRequest| matches!(r, TravelRequest::DoorShut { door: d, .. } if *d == door);
        if out.travel.iter().any(shut) {
            return (used, false);
        }
        if ended.is_some() {
            return (used, false);
        }
    }
    panic!("still at it: {used:?}");
}

/// A route's leg using the shut door at (3, 10), and a second leg started in its place after the
/// use, one that goes round by a journey. `between` is done to the navigation as it starts, and the
/// server says the door is locked a second in. How often the door was used after that, and how
/// long after the first use the journey was asked for.
fn leg_changed_at_a_door(between: impl Fn(&mut Nav)) -> (usize, Option<f64>) {
    let (view, table) = (NoView, CommandInterp::new());
    let id = ObjectId(0x7200_0001);
    let mut world = World::new();
    let mut it = pyreal_client_model::Weenie::new(id);
    it.pwd.name = "Door".into();
    it.pwd.bitfield = 0x1000;
    it.valid = true;
    world.tables.weenies.insert(id, it);
    let mut scene = Scene::new(Vec::new());
    scene.objects.insert(id, place(3.0, 10.0, 0.0));
    let doors = OpensDoors {
        range: 4.5,
        on_path: false,
    };
    let mut nav = Nav::default();
    let leg = |nav: &mut Nav, n: i64, y: f64, now: f64| {
        let _ = nav.start_walk(PLUGIN, n, place(0.0, y, 0.0), 1.0, Vec::new(), now);
        nav.steer_as_route(crate::nav::Steering::default(), None, false, false, false);
        nav.open_doors_on_walk(doors);
    };
    leg(&mut nav, 1, 20.0, 0.0);
    let (mut now, mut uses, mut changed) = (0.0, 0, None);
    let dt = 1.0 / 30.0;
    let said = [id];
    while now < 60.0 {
        now += dt;
        scene.carry(dt);
        let mut frame =
            HookFrame::new(&view, &world, &table, now, now, &[], &[]).with_places(&scene);
        if changed.is_some_and(|t| now >= t + 1.0 && now < t + 1.0 + dt) {
            frame.locked = &said;
        }
        nav.step(&mut frame);
        nav.flush_travel(&mut frame);
        let out = frame.into_output();
        scene.apply(&out.nav);
        if out
            .travel
            .iter()
            .any(|r| matches!(r, TravelRequest::Go { .. }))
        {
            return (uses, changed.map(|t| now - t));
        }
        let used = out
            .requests
            .iter()
            .any(|r| matches!(r, pyreal_client_contract::UiRequest::Use(o) if *o == id));
        if used && changed.is_none() {
            changed = Some(now);
            between(&mut nav);
            leg(&mut nav, 2, -20.0, now);
            assert!(nav.go_round().is_empty());
        } else if used {
            uses += 1;
        }
    }
    (uses, None)
}

/// RynthAi's door holds its navigation whatever the route: a leg started in place of the one
/// that used a door stands at it too, until the server's answer and the cooldown after it, and
/// then goes round. The door was used again from wherever the second leg had walked.
#[test]
fn a_leg_started_while_a_door_is_being_opened_waits_for_it_and_then_goes_round() {
    let (uses, round) = leg_changed_at_a_door(|_| {});
    assert_eq!(uses, 0, "not used again");
    let round = round.expect("it goes round");
    assert!((5.9..6.3).contains(&round), "{round:.2} s");
}

/// RynthAi's `ResetDoorState`: a fight that takes the turn, or the run stopping, lets go of the
/// door, and the leg after it is not held by it. A door asked for stays its asker's.
#[test]
fn a_fight_or_a_stop_lets_go_of_the_door_being_opened() {
    for (fighting, running) in [(true, true), (false, false)] {
        let (uses, round) = leg_changed_at_a_door(|nav| nav.door_turn(fighting, running));
        assert_eq!(uses, 0);
        assert!(round.is_some_and(|t| t < 0.1), "at once: {round:?}");
    }
    let door = ObjectId(0x7200_0001);
    let mut nav = Nav::default();
    nav.door_turn(true, true);
    assert!(nav.ask_door(door, "a fight", 0.0));
    nav.door_turn(true, true);
    nav.door_turn(false, true);
    nav.door_turn(true, true);
    assert_eq!(nav.door_busy(), Some((door, false)));
}

/// RynthAi's `OnDoorLocked`: with Auto-Unlock Doors on, a door the server says is locked gets each
/// key carried, one of a name, then three lockpicks, on a route's straight walk and on its way
/// round alike. With it off the door is left alone.
#[test]
fn a_routes_locked_door_is_tried_with_the_keys_then_the_lockpicks() {
    const DOOR: u32 = 0x7200_0001;
    assert_eq!(
        leg_by_a_locked_door(13, true, false),
        (vec![DOOR, 11, 13, DOOR], true)
    );
    assert_eq!(
        leg_by_a_locked_door(0, true, false),
        (vec![DOOR, 11, 13, 15, DOOR, 15, DOOR, 15, DOOR], false)
    );
    assert_eq!(leg_by_a_locked_door(13, false, false), (vec![DOOR], false));
    // The journey used the door already.
    assert_eq!(
        leg_by_a_locked_door(13, true, true),
        (vec![11, 13, DOOR], true)
    );
    assert_eq!(
        leg_by_a_locked_door(0, true, true),
        (vec![11, 13, 15, DOOR, 15, DOOR, 15, DOOR], false)
    );
    assert_eq!(leg_by_a_locked_door(13, false, true), (vec![], false));
}

/// The engine's own walk is told as it goes, straight or by a journey, and a plugin's never is.
#[test]
fn the_engines_own_walk_is_told_for_its_way_to_be_drawn() {
    use crate::automation::NATIVE;
    use crate::nav::OwnWalk;
    let to = place(0.0, 20.0, 0.0);
    let mut nav = Nav::default();
    assert_eq!(nav.own_walk(), None);
    assert!(nav
        .start_walk(PLUGIN, 1, to, 1.0, Vec::new(), 0.0)
        .is_none());
    assert_eq!(nav.own_walk(), None, "a plugin's walk");
    let _ = nav.start_walk(NATIVE, 2, to, 1.0, Vec::new(), 0.0);
    nav.steer_as_route(crate::nav::Steering::default(), None, false, false, false);
    assert_eq!(nav.own_walk(), Some(OwnWalk::Straight(to)));
    assert!(nav.go_round().is_empty());
    let travel = nav.journey.as_ref().expect("a journey").travel;
    assert_eq!(nav.own_walk(), Some(OwnWalk::Journey(travel)));
}
