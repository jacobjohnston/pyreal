//! A hunt's straight walk on a scripted body among scripted walls, at a fixed frame clock: the
//! body runs by the run lock, turns to a heading asked at a set rate, and slides along a wall it
//! meets at a slant, stopping dead at one it meets square; a jump does nothing for it.

use std::collections::BTreeSet;

use pyreal_client_model::cmd::CommandInterp;
use pyreal_client_model::World;
use pyreal_client_runtime::frame_hook::{HookFrame, NavKey, NavRequest, Places};
use pyreal_client_runtime::travel::TravelRequest;
use pyreal_primitives::{ObjectId, Position};

use super::Nav;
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
    jumps: u32,
    /// Where the body was each frame.
    at: Vec<(f64, f64)>,
}

impl Places for Scene {
    fn player(&self) -> Option<Position> {
        Some(self.me)
    }

    fn object(&self, _id: ObjectId) -> Option<Position> {
        None
    }

    fn autorun(&self) -> bool {
        self.autorun
    }

    fn walkable(&self, from: &Position, to: &Position) -> Option<bool> {
        let (a, b) = (xy(from), xy(to));
        Some(!self.walls.iter().any(|&(c, d)| crosses(a, b, c, d)))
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
            jumps: 0,
            at: Vec::new(),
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
        if self.autorun {
            let r = h.to_radians();
            nx += pyreal_primitives::num::math::sin(r) * 4.0 * dt;
            ny += pyreal_primitives::num::math::cos(r) * 4.0 * dt;
        }
        // It slides along a wall it runs into at a slant.
        let blocked = |b: (f64, f64)| self.walls.iter().any(|&(c, d)| crosses((x, y), b, c, d));
        if blocked((nx, ny)) {
            (nx, ny) = if !blocked((nx, y)) {
                (nx, y)
            } else if !blocked((x, ny)) {
                (x, ny)
            } else {
                (x, y)
            };
        }
        self.me = place(nx, ny, h.rem_euclid(360.0));
        self.at.push((nx, ny));
    }

    fn apply(&mut self, nav: &[NavRequest]) {
        for r in nav {
            match *r {
                NavRequest::Face(h) => self.turning_to = Some(f64::from(h)),
                NavRequest::Heading(h) => {
                    let (x, y) = xy(&self.me);
                    self.me = place(x, y, f64::from(h));
                }
                NavRequest::Autorun(on) => self.autorun = on,
                NavRequest::Hold(key, down) => {
                    if down {
                        if key == NavKey::Jump {
                            self.jumps += 1;
                        }
                        self.held.insert(key);
                    } else {
                        self.held.remove(&key);
                    }
                }
                NavRequest::CancelJump => {}
            }
        }
    }
}

/// What a walk came to: how it settled (`None` while still running or gone on as a journey),
/// and the journey the travel was asked for, if any.
struct Walked {
    result: Option<Result<(), String>>,
    journey: bool,
    secs: f64,
}

/// Walk the scene's body straight to `to`, within 1 m, keeping off `portals`, for at most
/// `secs` seconds at 30 frames a second.
fn walk(
    scene: &mut Scene,
    nav: &mut Nav,
    to: (f64, f64),
    portals: Vec<Position>,
    secs: f64,
) -> Walked {
    let (view, world, table) = (NoView, World::new(), CommandInterp::new());
    let dt = 1.0 / 30.0;
    let mut now = 0.0;
    assert!(nav
        .start_walk(PLUGIN, 1, place(to.0, to.1, 0.0), 1.0, portals, now)
        .is_none());
    let mut journey = false;
    while now < secs {
        now += dt;
        scene.carry(dt);
        let mut frame =
            HookFrame::new(&view, &world, &table, now, now, &[], &[]).with_places(&*scene);
        let ended = nav.step(&mut frame);
        nav.flush_travel(&mut frame);
        let out = frame.into_output();
        scene.apply(&out.nav);
        journey |= out
            .travel
            .iter()
            .any(|r| matches!(r, TravelRequest::Go { .. }));
        if let Some(s) = ended {
            return Walked {
                result: Some(s.result.map(|_| ())),
                journey,
                secs: now,
            };
        }
        if journey {
            break;
        }
    }
    Walked {
        result: None,
        journey,
        secs: now,
    }
}

/// A short wall across the way: the walk jumps, which does nothing, then steps aside to the
/// right, and from there runs past the wall's end to the target.
#[test]
fn a_straight_walk_stuck_at_a_wall_jumps_then_steps_aside_and_arrives() {
    let mut scene = Scene::new(vec![((-1.5, 5.0), (1.5, 5.0))]);
    let mut nav = Nav::default();
    let w = walk(&mut scene, &mut nav, (0.0, 20.0), Vec::new(), 60.0);
    assert_eq!(w.result, Some(Ok(())), "it arrives");
    assert!(!w.journey);
    assert_eq!(scene.jumps, 1, "one jump first");
    let east = scene.at.iter().map(|p| p.0).fold(f64::MIN, f64::max);
    assert!(
        east > 1.5,
        "it stepped right, past the wall's end: {east:.1}"
    );
    assert!(w.secs < 25.0, "{:.1} s", w.secs);
}

/// A portal to the right of the way: the side-step goes left instead, and keeps the body out of
/// the portal's keep-out.
#[test]
fn a_straight_walks_side_step_keeps_off_a_portal() {
    let mut scene = Scene::new(vec![((-1.5, 5.0), (1.5, 5.0))]);
    let mut nav = Nav::default();
    let portal = place(4.0, 4.0, 0.0);
    let w = walk(&mut scene, &mut nav, (0.0, 20.0), vec![portal], 60.0);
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

/// A wall too long to step round: after the jump, both side-steps and the back-out, the walk goes
/// on as a journey on foot, and the spot it stuck at sends later walks past it by the journey.
#[test]
fn a_straight_walk_whose_ladder_is_used_up_goes_on_as_a_journey_and_the_spot_is_remembered() {
    let mut scene = Scene::new(vec![((-40.0, 5.0), (40.0, 5.0))]);
    let mut nav = Nav::default();
    let w = walk(&mut scene, &mut nav, (0.0, 20.0), Vec::new(), 90.0);
    assert_eq!(w.result, None, "no failure reaches the engine");
    assert!(w.journey, "a journey is asked for");
    assert_eq!(scene.jumps, 1);
    let (from, to) = (place(-3.0, 0.0, 0.0), place(3.0, 10.0, 0.0));
    assert!(
        nav.snagged(&from, &to, w.secs),
        "a walk past where it stuck more than once is snagged"
    );
    assert!(!nav.snagged(&from, &to, w.secs + super::escape::SNAG_MEMORY + 1.0));
    let away = (place(20.0, 0.0, 0.0), place(20.0, 10.0, 0.0));
    assert!(!nav.snagged(&away.0, &away.1, w.secs));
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
