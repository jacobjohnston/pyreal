//! Fingers on a touch screen: which one moves the player, which turns the camera, which presses a
//! button on the screen and which is the interface's pointer, each finger on its own.
//!
//! In the world the left of the screen is a thumbstick, wherever the thumb lands, and the right of
//! it turns the camera; two fingers there zoom it. A tap on either side is a click, two a
//! double-click, and a finger held still a right-click. Two fingers tapped together take the next
//! target, and three start or stop RynthSuite's macro. Over a window or the HUD a finger is the
//! mouse: a tap clicks, a drag drags, held still it right-clicks. Up or down over a list that
//! scrolls it moves the list with it, which runs on a little when it is flicked, and two fingers
//! apart or together over anything else turn the wheel (a map's zoom, an element's size).
//!
//! What lies under a finger is known a frame after the pointer is put there, so a finger first
//! only moves the pointer ([`Role::Probe`]) and is told what it is on the next frame. The clicks it
//! makes go out a frame apart, a press then its release, as the interface reads them.

use pyreal_primitives::num::math;
use std::collections::VecDeque;

use pyreal_client_contract::actions::movement::{JUMP, TOGGLE_RUN_WALK};
use pyreal_client_runtime::actions::{Action, ActionId};
use pyreal_client_runtime::present::Presentation as _;
use pyreal_client_runtime::shell::Shell;
use pyreal_input::host::{HostEvent, TouchPhase};
use pyreal_input::keys::MouseButton;

use super::{Cx, HorizonFrontEnd};
use crate::draw::Rect;
use crate::ui::touch::Act;

/// How far a finger wanders and is still tapping, as a share of the screen's height.
const SLOP: f32 = 0.015;
/// How far the thumbstick reaches, and how much of it is its middle, where nothing moves.
pub const REACH: f32 = 0.085;
const DEAD: f32 = 0.18;
/// The share of the screen's width, from the left, that is the thumbstick's.
pub const STICK_SIDE: f32 = 0.45;
/// A finger held still this long right-clicks.
const HOLD: f64 = 0.45;
/// How long the pointer stays where a finger left it, and with it what it says of what is there.
const LINGER: f64 = 1.5;
/// Where it goes then: over nothing.
const AWAY: Point = (-10_000.0, -10_000.0);
/// A second tap this soon and this near the last is a double-click there.
const AGAIN: f64 = 0.4;
const NEAR: f32 = 0.05;
/// Fingers put down this close together are one gesture, and tapped if they are up this soon.
const TOGETHER: f64 = 0.2;
const QUICK: f64 = 0.4;
/// How far the camera turns for a drag across the height of the screen, radians.
const LOOK: f32 = 3.6;
/// How fast a thumb held right across turns the player and the camera behind them, degrees a
/// second, and how near straight ahead, in degrees, is straight ahead.
const TURN: f32 = 165.0;
const STRAIGHT: f32 = 14.0;
/// A thumb further round than this from straight ahead, in degrees, backs the player up.
const BACK: f32 = 125.0;
/// In a combat stance a thumb further round than this, and not yet backing up, slides the player
/// that way, once it is this far out.
const SLIDE: f32 = 60.0;
const SLIDE_OUT: f32 = 0.45;
/// The lock over a thumb held ahead, let go on to run on: how near straight ahead a thumb shows it,
/// in degrees, how far up it is from the stick's middle, and from where a thumb is on it, in the
/// stick's reaches.
const LOCK_AHEAD: f32 = 28.0;
const LOCK_AT: f32 = 2.3;
const LOCK_FROM: f32 = 1.85;
/// How far round the waiting stick a thumb held still is resting, not asking what is there, in the
/// stick's own reaches.
const RESTS: f32 = 2.5;
/// How long a hop goes ahead before it can leave the ground, however quick the tap, and how long it
/// goes on ahead after.
const HOP_FIRST: f64 = 0.06;
const HOP_AFTER: f64 = 0.15;
/// The share of the screen's height two fingers part by for a notch of the wheel.
const NOTCH: f32 = 0.03;

/// How wide a list's bar is to a finger, and how far one moves for a step of a list that goes by
/// lines, as shares of the screen's height.
const BAR: f32 = 0.02;
const LINES: f32 = 0.06;
/// How quickly a flicked list slows, a second.
const SLOWS: f32 = 3.5;

type Point = (f32, f32);

fn apart(a: Point, b: Point) -> f32 {
    math::hypotf(a.0 - b.0, a.1 - b.1)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Role {
    /// Down, and not yet told what is under it; whether the pointer has been put there.
    Probe(bool),
    /// On the world, and still: a tap, a hold, or the start of a drag.
    World,
    Stick,
    Look,
    /// On the interface, and still.
    Ui,
    /// Moving a list, by its place in [`Seen::lists`]'s area.
    Scroll(Rect, bool),
    /// On the interface with another, turning the wheel.
    Pair,
    /// The left button is down with it.
    Drag,
    Button(Act),
    /// On a wheel, or held long enough that one may open under it.
    Ring,
    /// Its work is done, or it has none.
    Spent,
}

#[derive(Debug, Clone, Copy)]
struct Finger {
    id: u64,
    down: Point,
    at: Point,
    /// Where it was a frame ago.
    was: Point,
    since: f64,
    role: Role,
    up: bool,
    /// How fast it moves a list, in pixels a second.
    speed: f32,
}

/// What a frame's fingers are read against.
#[derive(Debug, Clone, Copy)]
pub struct Seen<'a> {
    pub now: f64,
    pub screen: Point,
    /// In the world, where there is a thumbstick and a camera.
    pub game: bool,
    /// The pointer is over the interface, as last drawn.
    pub over_ui: bool,
    pub buttons: &'a [(Act, Rect)],
    /// A wheel is open: every finger put down is its.
    pub wheel: bool,
    /// The lists that can scroll, as last drawn, those on top last: each one's area, and whether it
    /// goes by whole lines of the wheel (the log).
    pub lists: &'a [(Rect, bool)],
    /// The thumbstick's middle and reach where it waits for a thumb: two taps there turn the player
    /// round.
    pub knob: (Point, f32),
}

/// What a frame's fingers did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Did {
    pub events: Vec<HostEvent>,
    /// The thumbstick, right and ahead; `None` with no thumb on it.
    pub stick: Option<Point>,
    /// The thumbstick's middle and where the thumb is, to draw.
    pub thumb: Option<(Point, Point)>,
    /// Where the lock is, for a thumb held ahead, and whether the thumb is on it.
    pub lock: Option<(Point, bool)>,
    /// The waiting thumbstick was tapped.
    pub knob: bool,
    /// The camera's turn this frame, radians right and up.
    pub look: Point,
    pub zoom: f32,
    /// A list to move, by its area, and how far down through it, in pixels.
    pub scroll: Option<(Rect, f32)>,
    /// The finger on a wheel, and whether it was lifted.
    pub ring: Option<(Point, bool)>,
    pub pressed: Vec<Act>,
    /// What a gesture asked for: done at once, with nothing held.
    pub asked: Vec<Act>,
    pub released: Vec<Act>,
}

/// The fingers down, and what they have still to say.
#[derive(Debug, Default)]
pub struct Fingers {
    down: Vec<Finger>,
    /// The fingers whose number went to another before they were seen up.
    gone: u64,
    /// Pointer events to come, a frame's worth each.
    later: VecDeque<Vec<HostEvent>>,
    last_tap: Option<(f64, Point)>,
    /// When the waiting thumbstick was tapped last.
    knob_tap: Option<f64>,
    /// How far apart two fingers were a frame ago, or how high, and what of a notch is left over.
    pair: Option<f32>,
    notch: f32,
    /// A list flicked and still running: its area, and how fast, in pixels a second.
    run: Option<(Rect, f32)>,
    last_step: f64,
    /// When the pointer goes from where the last finger left it.
    leave: Option<f64>,
    /// The most fingers on the world at once in the gesture under way, when it began, and whether
    /// it is still a tap.
    tapped: (usize, f64, bool),
}

fn to(p: Point) -> HostEvent {
    HostEvent::CursorMoved {
        x: f64::from(p.0),
        y: f64::from(p.1),
    }
}

/// Whether a thumb has the player backing up.
fn backs(stick: Point) -> bool {
    math::atan2f(stick.0, stick.1).to_degrees().abs() > BACK
}

/// Whether a thumb is ahead enough to be on its way to the lock.
fn toward_lock(from: Point, at: Point) -> bool {
    let push = math::atan2f(at.0 - from.0, from.1 - at.1).to_degrees();
    push.abs() < LOCK_AHEAD
}

/// Whether a thumb slides a fighting player, and to the right: a step to the side while backing up,
/// as the game's players dodge.
fn slides(stick: Point) -> Option<bool> {
    let out = math::hypotf(stick.0, stick.1) >= SLIDE_OUT;
    (out && aside(stick)).then_some(stick.0 > 0.0)
}

/// Whether a thumb is to the side: neither ahead nor backing up.
fn aside(stick: Point) -> bool {
    let push = math::atan2f(stick.0, stick.1).to_degrees().abs();
    push > SLIDE && push <= BACK
}

/// What the thumbstick asks: the stick to give the camera's own steering, and how far the camera
/// turns this frame, in degrees. Ahead is always the way the camera looks now. A thumb to the side
/// turns the player that way for as long as it is held, the camera staying behind them, gently or
/// quickly by how far across it is, the player leaning into the turn. Back ([`backs`]) is the
/// game's own backing up, and not steered here.
fn steer(stick: Point, dt: f32) -> (Point, f32) {
    let push = math::atan2f(stick.0, stick.1).to_degrees();
    let len = math::hypotf(stick.0, stick.1);
    let off = push.abs();
    if off < STRAIGHT {
        return ((0.0, len), 0.0);
    }
    let across = ((off - STRAIGHT) / (90.0 - STRAIGHT)).min(1.0) * len.min(1.0);
    let lean = off.min(90.0) * 0.35;
    let lean = lean.to_radians();
    let (x, y) = (math::sinf(lean), math::cosf(lean));
    let side = push.signum();
    (
        (x * len * side, y * len),
        side * TURN * math::powf(across, 1.3) * dt,
    )
}

fn button(button: MouseButton, pressed: bool) -> HostEvent {
    HostEvent::MouseInput { button, pressed }
}

impl Fingers {
    /// One of the window's reports of a finger.
    pub fn note(&mut self, id: u64, phase: TouchPhase, at: Point, now: f64) {
        match phase {
            TouchPhase::Started => {
                // The number of a finger just lifted, given to a new one before a frame saw it go:
                // the old one is up, under a number of its own, and what it holds is let go.
                for f in self.down.iter_mut().filter(|f| f.id == id) {
                    self.gone += 1;
                    f.id = u64::MAX - self.gone;
                    f.up = true;
                }
                self.down.push(Finger {
                    id,
                    down: at,
                    at,
                    was: at,
                    since: now,
                    role: Role::Probe(false),
                    up: false,
                    speed: 0.0,
                });
            }
            TouchPhase::Moved => {
                if let Some(f) = self.down.iter_mut().find(|f| f.id == id && !f.up) {
                    f.at = at;
                }
            }
            TouchPhase::Ended => {
                if let Some(f) = self.down.iter_mut().find(|f| f.id == id) {
                    f.at = at;
                    f.up = true;
                }
            }
            TouchPhase::Cancelled => {
                if let Some(f) = self.down.iter_mut().find(|f| f.id == id) {
                    f.up = true;
                    if !matches!(f.role, Role::Drag | Role::Button(_)) {
                        f.role = Role::Spent;
                    }
                }
            }
        }
    }

    fn click(&mut self, which: MouseButton, at: Point) {
        self.later.push_back(vec![to(at), button(which, true)]);
        self.later.push_back(vec![button(which, false)]);
    }

    /// A tap at `at`: a click, at the last one's very place where it is a second there.
    fn tap(&mut self, at: Point, now: f64, near: f32) {
        let again = self
            .last_tap
            .take()
            .filter(|(t, p)| now - t <= AGAIN && apart(*p, at) <= near);
        let at = again.map_or(at, |(_, p)| p);
        if again.is_none() {
            self.last_tap = Some((now, at));
        }
        self.click(MouseButton::Left, at);
    }

    /// One frame of the fingers.
    #[allow(clippy::cast_possible_truncation, clippy::too_many_lines)] // a frame's time
    pub fn step(&mut self, seen: Seen<'_>) -> Did {
        let mut did = Did::default();
        let h = seen.screen.1.max(1.0);
        let slop = SLOP * h;
        let dt = (seen.now - self.last_step).clamp(0.001, 0.1) as f32;
        self.last_step = seen.now;
        // The window's pointer is one finger's at a time: another that would move it waits.
        let pointer_busy = self.down.iter().any(|f| matches!(f.role, Role::Drag));
        let mut probing = !self.later.is_empty();
        let mut down = std::mem::take(&mut self.down);
        let mut put = None;
        // The fingers on the world with no work yet: two and more of them make a gesture.
        let still = down
            .iter()
            .filter(|f| matches!(f.role, Role::World | Role::Probe(_)))
            .count();
        let (most, since, tap) = match self.tapped {
            (0, ..) => (0, seen.now, true),
            t => t,
        };
        self.tapped = if still == 0 && down.iter().all(|f| f.role != Role::Spent || f.up) {
            (0, seen.now, true)
        } else {
            (most.max(still), since, tap && !seen.over_ui && seen.game)
        };
        let together = self.tapped.0 >= 2;
        let starts: Vec<(u64, f64)> = down
            .iter()
            .filter(|f| !f.up && matches!(f.role, Role::World))
            .map(|f| (f.id, f.since))
            .collect();
        // Two fingers put down together over the interface, and no list there to move.
        let on_ui = down
            .iter()
            .filter(|f| !f.up && matches!(f.role, Role::Ui | Role::Pair))
            .count();
        for f in &mut down {
            match f.role {
                Role::Probe(false) if seen.wheel => {
                    f.role = Role::Ring;
                    continue;
                }
                Role::Probe(false) => {
                    if pointer_busy {
                        f.role = Role::Spent;
                    } else if !probing {
                        probing = true;
                        f.role = Role::Probe(true);
                        put = Some(f.down);
                    }
                    continue;
                }
                Role::Probe(true) => {
                    probing = true;
                    let on = seen
                        .buttons
                        .iter()
                        .find(|(_, r)| r.contains(f.down.0, f.down.1));
                    f.role = match on {
                        _ if seen.over_ui || !seen.game => Role::Ui,
                        Some((act, _)) => {
                            did.pressed.push(*act);
                            Role::Button(*act)
                        }
                        None => Role::World,
                    };
                }
                _ => {}
            }
            let moved = apart(f.down, f.at) > slop;
            let held = seen.now - f.since >= HOLD;
            match f.role {
                Role::World if moved => {
                    self.tapped.2 = false;
                    // A finger moving with another put down with it is a pinch, on either side.
                    let pinch = starts
                        .iter()
                        .any(|(id, t)| *id != f.id && (t - f.since).abs() <= TOGETHER);
                    f.role = if f.down.0 < seen.screen.0 * STICK_SIDE && !pinch {
                        Role::Stick
                    } else {
                        Role::Look
                    };
                }
                // On the waiting thumbstick: its own, twice to turn round, and never the world's.
                Role::World
                    if f.up && !moved && !together && apart(f.down, seen.knob.0) <= seen.knob.1 =>
                {
                    did.knob = true;
                    if self.knob_tap.take().is_some_and(|t| seen.now - t <= AGAIN) {
                        did.asked.push(Act::TurnRound);
                    } else {
                        self.knob_tap = Some(seen.now);
                    }
                    f.role = Role::Spent;
                }
                Role::World if together && (f.up || held) => {
                    self.tapped.2 &= !held;
                    f.role = Role::Spent;
                }
                // Held, and no wheel came of it: it steers or looks after all.
                Role::Ring if moved && !seen.wheel && !f.up => {
                    f.role = if f.down.0 < seen.screen.0 * STICK_SIDE {
                        Role::Stick
                    } else {
                        Role::Look
                    };
                }
                Role::World | Role::Ui if f.up && !moved => {
                    self.tap(f.down, seen.now, NEAR * h);
                    f.role = Role::Spent;
                }
                Role::World | Role::Ui if held && !moved => {
                    // A thumb resting by the stick is about to steer, whatever stands behind it.
                    let rests =
                        f.role == Role::World && apart(f.down, seen.knob.0) <= seen.knob.1 * RESTS;
                    if !rests {
                        self.click(MouseButton::Right, f.down);
                    }
                    f.role = if f.role == Role::World {
                        Role::Ring
                    } else {
                        Role::Spent
                    };
                }
                Role::Ui if moved => {
                    let (dx, dy) = (f.at.0 - f.down.0, f.at.1 - f.down.1);
                    // Not on a list's bar, which is dragged.
                    let list = seen.lists.iter().rev().find(|(r, _)| {
                        r.contains(f.down.0, f.down.1) && f.down.0 < r.right() - BAR * h
                    });
                    if let Some((area, lines)) = list.filter(|_| dy.abs() >= dx.abs()) {
                        f.role = Role::Scroll(*area, *lines);
                        self.notch = 0.0;
                        continue;
                    }
                    if on_ui >= 2 {
                        f.role = Role::Pair;
                        continue;
                    }
                    self.later
                        .push_back(vec![to(f.down), button(MouseButton::Left, true)]);
                    f.role = Role::Drag;
                }
                _ => {}
            }
        }
        // The last finger of a tapped gesture up: what it asks for.
        if together
            && self.tapped.2
            && seen.now - self.tapped.1 <= QUICK
            // Whatever the thumb on the stick does.
            && down
                .iter()
                .filter(|f| f.role != Role::Stick)
                .all(|f| f.up && f.role == Role::Spent)
        {
            did.asked.push(if self.tapped.0 == 2 {
                Act::NextTarget
            } else {
                Act::Run
            });
            self.tapped.2 = false;
        }
        // Two fingers: on the interface they scroll it, on the world's right they zoom.
        let two = |a: fn(&Finger) -> bool| {
            let mut of = down.iter().filter(|f| !f.up && a(f));
            Some((of.next()?, of.next()?)).map(|(a, b)| (a.id, b.id, a.at, b.at))
        };
        let pairs = two(|f| matches!(f.role, Role::Ui | Role::Pair));
        let zooms = two(|f| matches!(f.role, Role::Look));
        let spread = zooms.or(pairs).map(|(_, _, a, b)| apart(a, b));
        let scrolling = down.iter().any(|f| matches!(f.role, Role::Scroll(..)));
        if let (Some(now), Some(was)) = (spread, self.pair) {
            self.notch += (now - was) / (NOTCH * h);
            if zooms.is_some() {
                did.zoom = std::mem::take(&mut self.notch);
            } else if self.notch.abs() >= 1.0 {
                let whole = self.notch.trunc();
                self.notch -= whole;
                did.events.push(HostEvent::MouseWheel { notches: whole });
            }
        } else if !scrolling {
            self.notch = 0.0;
        }
        self.pair = spread;
        // A finger down stops a list that is running.
        if down.iter().any(|f| !f.up) {
            self.run = None;
        }
        if let Some((area, speed)) = &mut self.run {
            did.scroll = Some((*area, *speed * dt));
            *speed *= math::expf(-SLOWS * dt);
            if speed.abs() < 0.03 * h {
                self.run = None;
            }
        }
        for f in &mut down {
            match f.role {
                Role::Stick => {
                    let reach = REACH * h;
                    // A thumb past the stick's edge pulls the stick along.
                    let far = apart(f.down, f.at);
                    let ahead = toward_lock(f.down, f.at);
                    // Nor past the top of the screen.
                    let up = (LOCK_AT * reach).min(f.down.1 - 0.05 * h);
                    let on = up * LOCK_FROM / LOCK_AT;
                    let locks = ahead && up > reach * 1.3;
                    if locks && f.up && far >= on {
                        did.asked.push(Act::AutoRun);
                    } else if locks && !f.up && far > reach * 0.7 {
                        did.lock = Some(((f.down.0, f.down.1 - up), far >= on));
                    }
                    // On its way to the lock the stick stays, to leave it there to reach.
                    if far > reach * 1.3 && !(locks && far < up + reach) {
                        let pull = 1.0 - reach * 1.3 / far;
                        f.down.0 += (f.at.0 - f.down.0) * pull;
                        f.down.1 += (f.at.1 - f.down.1) * pull;
                    }
                    if !f.up {
                        let (x, y) = ((f.at.0 - f.down.0) / reach, (f.down.1 - f.at.1) / reach);
                        let len = math::hypotf(x, y);
                        did.thumb = Some((f.down, f.at));
                        did.stick = (len >= DEAD).then(|| {
                            let k = 1.0 / len.max(1.0);
                            (x * k, y * k)
                        });
                    }
                }
                Role::Look if zooms.is_none() => {
                    did.look.0 += (f.at.0 - f.was.0) / h * LOOK;
                    did.look.1 -= (f.at.1 - f.was.1) / h * LOOK;
                }
                Role::Scroll(area, false) => {
                    let by = f.was.1 - f.at.1;
                    did.scroll = Some((area, by));
                    f.speed += (by / dt - f.speed) * 0.35;
                    if f.up && f.speed.abs() > 0.15 * h {
                        self.run = Some((area, f.speed));
                    }
                }
                Role::Scroll(_, true) => {
                    self.notch += (f.at.1 - f.was.1) / (LINES * h);
                    if self.notch.abs() >= 1.0 {
                        let whole = self.notch.trunc();
                        self.notch -= whole;
                        did.events.push(HostEvent::MouseWheel { notches: whole });
                    }
                }
                Role::Drag => {
                    if f.at != f.was || f.up {
                        self.later.push_back(vec![to(f.at)]);
                    }
                    if f.up {
                        self.later.push_back(vec![button(MouseButton::Left, false)]);
                    }
                }
                Role::Ring => did.ring = Some((f.at, f.up)),
                Role::Button(act) if f.up => did.released.push(act),
                _ => {}
            }
            f.was = f.at;
        }
        down.retain(|f| !f.up || matches!(f.role, Role::Probe(_)));
        self.down = down;
        if !self.down.is_empty() || !self.later.is_empty() || put.is_some() {
            self.leave = Some(seen.now + LINGER);
        } else if self.leave.is_some_and(|t| seen.now >= t) {
            self.leave = None;
            did.events.push(to(AWAY));
        }
        if let Some(events) = self.later.pop_front() {
            did.events.extend(events);
            // A drag's moves waiting behind it are one move.
            while self.later.len() > 1
                && matches!(self.later[0][..], [HostEvent::CursorMoved { .. }])
                && matches!(self.later[1][..], [HostEvent::CursorMoved { .. }])
            {
                self.later.pop_front();
            }
        } else if let Some(at) = put {
            did.events.push(to(at));
            put = None;
        }
        // The pointer was still another finger's: this one is looked at next frame.
        if put.is_some() {
            for f in &mut self.down {
                if f.role == Role::Probe(true) {
                    f.role = Role::Probe(false);
                }
            }
        }
        did
    }

    /// Every finger let go at once: the window lost the focus, or the world went.
    pub fn let_go(&mut self) {
        for f in &mut self.down {
            f.up = true;
            if !matches!(f.role, Role::Drag | Role::Button(_)) {
                f.role = Role::Spent;
            }
        }
    }
}

/// A short jump ahead at a walk, under way: walk and jump held from its first frame, and forward
/// from the next. The jump is begun from a standstill, so the game keeps the player there until it
/// is let go.
#[derive(Debug, Clone, Copy)]
struct Hop {
    since: f64,
    /// The walk key is held for it: the player runs without.
    walks: bool,
    /// Its button is still down.
    held: bool,
    /// When the jump was let go.
    leapt: Option<f64>,
}

impl Hop {
    /// Whether the jump is let go now, and whether the hop is over.
    fn step(&mut self, now: f64) -> (bool, bool) {
        let leaps = !self.held && self.leapt.is_none() && now - self.since >= HOP_FIRST;
        if leaps {
            self.leapt = Some(now);
        }
        (leaps, self.leapt.is_some_and(|t| now - t >= HOP_AFTER))
    }
}

/// The touch screen's part of the front end.
#[derive(Debug, Default)]
pub struct TouchMode {
    fingers: Fingers,
    last_time: Option<f64>,
    /// The game's actions held by a button on the screen.
    held: Vec<(Act, u32)>,
    hop: Option<Hop>,
    steered: bool,
    in_game: bool,
}

impl HorizonFrontEnd {
    /// The window's events with the fingers among them turned into what they do: the stick and the
    /// camera moved here, and the pointer's events in their place among the rest.
    pub fn touch_input<S: Shell>(
        &mut self,
        cx: &mut Cx<'_, S>,
        events: Vec<HostEvent>,
    ) -> Vec<HostEvent> {
        let any = events.iter().any(|e| matches!(e, HostEvent::Touch { .. }));
        if !any && !self.ui.touch.on {
            return events;
        }
        // A screen that has been touched has its controls from then on.
        self.ui.touch.on = true;
        let now = cx.now();
        let dt = self
            .touch_mode
            .last_time
            .map_or(1.0 / 60.0, |t| (now - t).clamp(0.001, 0.25));
        self.touch_mode.last_time = Some(now);
        let mut rest = Vec::with_capacity(events.len());
        for e in events {
            match e {
                #[allow(clippy::cast_possible_truncation)] // pixels
                HostEvent::Touch { id, phase, x, y } => {
                    // The keyboard put away with Back while its box still has the text comes back
                    // for a tap.
                    #[cfg(target_os = "android")]
                    if phase == TouchPhase::Ended && self.ui.text_focus && self.ui.pointer_over_ui {
                        if let Some(show) = pyreal_input::SOFT_KEYBOARD.get() {
                            show(true);
                        }
                    }
                    self.touch_mode
                        .fingers
                        .note(id, phase, (x as f32, y as f32), now);
                    self.player_input.pressed |= phase == TouchPhase::Started;
                }
                // Back, or Escape, puts an open wheel away and goes no further.
                HostEvent::KeyboardInput {
                    ref key,
                    pressed: true,
                    ..
                } if key.virtual_key == crate::ui::input::vk::ESCAPE
                    && self.ui.touch.wheels.is_open() =>
                {
                    self.ui.touch.wheels.close();
                }
                e => {
                    // Every key goes with the focus, so running on does too.
                    if matches!(e, HostEvent::Focused(false)) {
                        self.touch_mode.fingers.let_go();
                        self.ui.touch.auto = false;
                    }
                    rest.push(e);
                }
            }
        }
        let game = self.in_gameplay()
            && !self.ui.low_power.showing
            && !self.ui.windows.is_open(crate::ui::panels::WindowId::Layout);
        if self.touch_mode.in_game != game {
            self.touch_mode.in_game = game;
            self.touch_mode.fingers.let_go();
            // A wheel left open would take every finger, and it is drawn in the world alone.
            if !self.in_gameplay() {
                self.ui.touch.wheels.close();
            }
        }
        let (w, h) = cx.present().size();
        #[allow(clippy::cast_precision_loss)] // pixels
        let screen = (w as f32, h as f32);
        let lists: Vec<(Rect, bool)> = self
            .frame_input
            .nav
            .last
            .lists
            .iter()
            .filter(|l| l.up || l.down)
            .map(|l| (l.area, l.whole))
            .collect();
        let did = self.touch_mode.fingers.step(Seen {
            now,
            screen,
            game,
            over_ui: self.ui.pointer_over_ui,
            buttons: &self.ui.touch.rects,
            lists: &lists,
            wheel: self.ui.touch.wheels.is_open(),
            knob: self.ui.touch.knob(screen.1),
        });
        if std::mem::take(&mut self.ui.touch.turn_round) && game {
            cx.orbit_turn_round();
        }
        self.ui.touch.finger = did.ring.map(|(at, up)| crate::ui::wheel::Finger { at, up });
        self.frame_input.pad.scroll_list = did.scroll;
        self.frame_input.pad.fingers = true;
        // The camera takes its turn as a stick held for the frame.
        use pyreal_client_runtime::orbit::{STICK_TILT, STICK_TURN};
        #[allow(clippy::cast_possible_truncation)] // a frame's time
        let dt = dt as f32;
        let mut turn = did.look.0;
        // A fighter's thumb on its way out to the side is not steering: it is about to slide them,
        // and must not first turn them off their target.
        let fights = self.ui.touch.fights;
        let mut stick = did
            .stick
            .filter(|s| !(fights && aside(*s) && slides(*s).is_none()));
        // Running on holds the stick ahead with no thumb on it, so a thumb or the camera still
        // steers. A tap on the stick, a thumb pulled back or stepping aside in a fight ends it.
        self.ui.touch.lock = did.lock;
        let auto = &mut self.ui.touch.auto;
        *auto &= game
            && !cx.teleporting()
            && !did.knob
            && !stick.is_some_and(|s| backs(s) || (fights && slides(s).is_some()));
        if *auto && stick.is_none() {
            stick = Some((0.0, 1.0));
        }
        // A hop goes ahead with no thumb on the stick too.
        if let Some(hop) = &mut self.touch_mode.hop {
            let (leaps, over) = hop.step(now);
            if leaps {
                cx.inject_action(Action::end(JUMP));
            }
            if over {
                if hop.walks {
                    cx.inject_action(Action::end(TOGGLE_RUN_WALK));
                }
                self.touch_mode.hop = None;
            }
        }
        if self.touch_mode.hop.is_some() && game && stick.is_none() {
            stick = Some((0.0, 1.0));
        }
        // Backing up, and sliding aside in a fight, are the game's own steps, not steered.
        use pyreal_client_runtime::orbit::StepBack;
        let step = stick.and_then(|s| match slides(s).filter(|_| fights) {
            Some(true) => Some(StepBack::Right),
            Some(false) => Some(StepBack::Left),
            None => backs(s).then_some(StepBack::Straight),
        });
        cx.orbit_step_back(step);
        if step.is_some() {
            stick = None;
        } else if let Some(s) = stick {
            let (s, round) = steer(s, dt);
            stick = Some(s);
            turn += round.to_radians()
                * if self.ui.options.orbit.reverse_x {
                    -1.0
                } else {
                    1.0
                };
        }
        let look = (turn / (STICK_TURN * dt), did.look.1 / (STICK_TILT * dt));
        let steers = stick.is_some() || look != (0.0, 0.0);
        if steers || self.touch_mode.steered {
            cx.orbit_sticks(stick, look);
        }
        self.touch_mode.steered = steers;
        if did.zoom != 0.0 {
            cx.orbit_zoom(did.zoom);
        }
        self.ui.touch.taps.extend(did.asked);
        for act in did.pressed {
            // One at a time: a second press before the first is over is nothing.
            if act == Act::Hop && self.touch_mode.hop.is_none() {
                let walks = self.ui.touch.runs;
                if walks {
                    cx.inject_action(Action::begin(TOGGLE_RUN_WALK));
                }
                cx.inject_action(Action::begin(JUMP));
                self.touch_mode.hop = Some(Hop {
                    since: now,
                    walks,
                    held: true,
                    leapt: None,
                });
            }
            if let Some(id) = act.held() {
                cx.inject_action(Action::begin(ActionId(id)));
                self.touch_mode.held.push((act, id));
            } else {
                self.ui.touch.taps.push(act);
            }
            self.ui.touch.down.push(act);
        }
        for act in did.released {
            self.ui.touch.down.retain(|a| *a != act);
            if let Some(hop) = self.touch_mode.hop.as_mut().filter(|_| act == Act::Hop) {
                hop.held = false;
            }
            self.touch_mode.held.retain(|(a, id)| {
                if *a == act {
                    cx.inject_action(Action::end(ActionId(*id)));
                }
                *a != act
            });
        }
        self.ui.touch.thumb = did.thumb;
        rest.extend(did.events);
        rest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Point = (2560.0, 1600.0);

    struct Hand {
        f: Fingers,
        now: f64,
        over_ui: bool,
        buttons: Vec<(Act, Rect)>,
        lists: Vec<(Rect, bool)>,
        wheel: bool,
    }

    impl Hand {
        fn new() -> Self {
            Self {
                f: Fingers::default(),
                now: 1.0,
                over_ui: false,
                buttons: Vec::new(),
                lists: Vec::new(),
                wheel: false,
            }
        }
        fn note(&mut self, id: u64, phase: TouchPhase, at: Point) {
            self.f.note(id, phase, at, self.now);
        }
        fn frame(&mut self) -> Did {
            self.now += 1.0 / 60.0;
            self.f.step(Seen {
                now: self.now,
                screen: SCREEN,
                game: true,
                over_ui: self.over_ui,
                buttons: &self.buttons,
                lists: &self.lists,
                wheel: self.wheel,
                knob: ((380.0, 800.0), 100.0),
            })
        }
        fn events(&mut self, frames: usize) -> Vec<Vec<HostEvent>> {
            (0..frames)
                .map(|_| self.frame().events)
                .filter(|e| !e.is_empty())
                .collect()
        }
    }

    fn click(which: MouseButton, at: Point) -> Vec<Vec<HostEvent>> {
        vec![
            vec![to(at), button(which, true)],
            vec![button(which, false)],
        ]
    }

    #[test]
    fn a_tap_clicks_after_the_pointer_has_been_there_and_a_second_near_it_clicks_the_same_place() {
        let mut h = Hand::new();
        for at in [(1800.0, 700.0), (1812.0, 706.0)] {
            h.note(1, TouchPhase::Started, at);
            h.note(1, TouchPhase::Ended, at);
            let said = h.events(6);
            assert_eq!(said[0], vec![to(at)], "the pointer first");
            assert_eq!(said[1..], click(MouseButton::Left, (1800.0, 700.0)));
        }
    }

    #[test]
    fn a_thumb_steers_while_another_finger_turns_the_camera_and_neither_clicks() {
        let mut h = Hand::new();
        h.note(1, TouchPhase::Started, (400.0, 800.0));
        h.events(2);
        h.note(1, TouchPhase::Moved, (400.0, 600.0));
        h.frame();
        let (x, y) = h.frame().stick.expect("steering");
        assert!(x.abs() < 0.01 && y > 0.99, "ahead: {x} {y}");
        h.note(2, TouchPhase::Started, (2000.0, 800.0));
        h.frame();
        h.frame();
        h.note(2, TouchPhase::Moved, (2100.0, 800.0));
        let did = h.frame();
        assert!(did.look.0 > 0.0 && did.stick.is_some(), "{did:?}");
        h.note(1, TouchPhase::Ended, (400.0, 600.0));
        h.note(2, TouchPhase::Ended, (2100.0, 800.0));
        assert_eq!(h.frame().stick, None);
        assert_eq!(h.events(5), Vec::<Vec<HostEvent>>::new());
    }

    #[test]
    fn two_taps_on_the_waiting_stick_turn_the_player_round_and_touch_nothing_in_the_world() {
        let mut h = Hand::new();
        let mut asked = Vec::new();
        for _ in 0..2 {
            h.note(1, TouchPhase::Started, (400.0, 790.0));
            h.note(1, TouchPhase::Ended, (400.0, 790.0));
            for _ in 0..8 {
                let did = h.frame();
                asked.extend(did.asked);
                let pressed = |e: &HostEvent| matches!(e, HostEvent::MouseInput { .. });
                assert!(
                    !did.events.iter().any(pressed),
                    "no click: {:?}",
                    did.events
                );
            }
        }
        assert_eq!(asked, [Act::TurnRound]);
        // One alone, or two far apart in time, ask nothing.
        for _ in 0..2 {
            h.events(60);
            h.note(1, TouchPhase::Started, (400.0, 790.0));
            h.note(1, TouchPhase::Ended, (400.0, 790.0));
            for _ in 0..8 {
                assert_eq!(h.frame().asked, []);
            }
        }
    }

    #[test]
    fn a_thumb_let_go_on_the_lock_runs_on_and_one_let_go_short_of_it_does_not() {
        let reach = REACH * SCREEN.1;
        for (far, on) in [(1.0, false), (1.5, false), (2.3, true), (2.9, true)] {
            let mut h = Hand::new();
            h.note(1, TouchPhase::Started, (400.0, 900.0));
            h.events(2);
            h.note(1, TouchPhase::Moved, (400.0, 860.0));
            h.events(2);
            let at = (410.0, 900.0 - far * reach);
            h.note(1, TouchPhase::Moved, at);
            h.frame();
            let did = h.frame();
            assert_eq!(did.lock.map(|(_, on)| on), Some(on), "{far}");
            assert!(did.stick.is_some_and(|(x, y)| x.abs() < 0.1 && y > 0.9));
            h.note(1, TouchPhase::Ended, at);
            assert_eq!(
                h.frame().asked,
                if on { vec![Act::AutoRun] } else { vec![] }
            );
        }
        // Held to the side there is no lock.
        let mut h = Hand::new();
        h.note(1, TouchPhase::Started, (400.0, 900.0));
        h.events(2);
        h.note(1, TouchPhase::Moved, (700.0, 850.0));
        h.frame();
        assert_eq!(h.frame().lock, None);
    }

    #[test]
    fn a_fighters_thumb_to_the_side_slides_and_ahead_or_back_does_not() {
        assert_eq!(slides((1.0, 0.0)), Some(true));
        assert_eq!(slides((-1.0, 0.1)), Some(false));
        assert_eq!(slides((-0.8, -0.4)), Some(false));
        for s in [(0.0, 1.0), (0.6, 0.7), (-0.6, 0.7), (0.1, -1.0), (0.3, 0.0)] {
            assert_eq!(slides(s), None, "{s:?}");
        }
    }

    #[test]
    fn ahead_is_ahead_a_side_turns_that_way_while_held_and_back_backs_up() {
        let dt = 1.0 / 60.0;
        // Ahead, and a thumb a little off it, runs straight and never turns.
        for x in [0.0, 0.1, -0.2] {
            assert_eq!(steer((x, 0.98), dt).1, 0.0);
            assert_eq!(steer((x, 0.98), dt).0 .0, 0.0);
        }
        let turned = |s: Point| (0..60).map(|_| steer(s, dt).1).sum::<f32>();
        let (left, right) = (turned((-1.0, 0.0)), turned((1.0, 0.0)));
        assert!(
            (right - TURN).abs() < 1.0 && (left + TURN).abs() < 1.0,
            "{left} {right}"
        );
        let half = turned((0.7, 0.7));
        assert!(
            half > 20.0 && half < right * 0.6,
            "a diagonal turns gently: {half}"
        );
        assert!(steer((-1.0, 0.0), dt).0 .1 > 0.5, "still running ahead");
        assert!(backs((0.05, -1.0)) && backs((-0.5, -0.8)) && !backs((-1.0, -0.1)));
    }

    #[test]
    fn the_pointer_leaves_what_was_tapped_after_a_moment_and_once() {
        let mut h = Hand::new();
        h.over_ui = true;
        h.note(1, TouchPhase::Started, (300.0, 300.0));
        h.note(1, TouchPhase::Ended, (300.0, 300.0));
        let said = h.events(60).concat();
        assert!(!said.contains(&to(AWAY)), "still there a second later");
        let said = h.events(240).concat();
        assert_eq!(said, [to(AWAY)]);
    }

    #[test]
    fn a_finger_held_still_right_clicks_once() {
        let mut h = Hand::new();
        h.note(1, TouchPhase::Started, (1800.0, 700.0));
        assert_eq!(
            h.events(60)[1..],
            click(MouseButton::Right, (1800.0, 700.0))
        );
        h.note(1, TouchPhase::Ended, (1800.0, 700.0));
        assert!(h.events(5).is_empty());
    }

    #[test]
    fn a_drag_over_the_interface_is_the_left_buttons_and_always_lets_go() {
        let mut h = Hand::new();
        h.over_ui = true;
        h.note(1, TouchPhase::Started, (300.0, 300.0));
        h.frame();
        h.note(1, TouchPhase::Moved, (500.0, 300.0));
        let mut said = h.events(3).concat();
        h.note(1, TouchPhase::Cancelled, (500.0, 300.0));
        said.extend(h.events(4).concat());
        assert_eq!(
            said[..2],
            [to((300.0, 300.0)), button(MouseButton::Left, true)]
        );
        assert!(said.contains(&to((500.0, 300.0))));
        assert_eq!(said.last(), Some(&button(MouseButton::Left, false)));
    }

    #[test]
    fn a_finger_up_a_list_moves_it_as_far_and_a_flick_runs_on_and_stops() {
        let mut h = Hand::new();
        let area = Rect::new(100.0, 200.0, 900.0, 1000.0);
        h.over_ui = true;
        h.lists = vec![(area, false)];
        h.note(1, TouchPhase::Started, (400.0, 900.0));
        h.frame();
        h.frame();
        let mut moved = 0.0;
        let mut events = Vec::new();
        for i in 1..=10u8 {
            h.note(1, TouchPhase::Moved, (400.0, 900.0 - 30.0 * f32::from(i)));
            let did = h.frame();
            moved += did.scroll.map_or(0.0, |(a, by)| {
                assert_eq!(a, area);
                by
            });
            events.extend(did.events);
        }
        assert!((moved - 300.0).abs() < 1.0, "{moved}");
        h.note(1, TouchPhase::Ended, (400.0, 600.0));
        let run: f32 = (0..200).filter_map(|_| h.frame().scroll).map(|s| s.1).sum();
        assert!(run > 50.0 && h.frame().scroll.is_none(), "{run}");
        assert!(
            events.is_empty(),
            "nothing is clicked or dragged: {events:?}"
        );
        // Across it, or on its bar, it is a drag.
        for (from, to) in [
            ((400.0, 900.0), (600.0, 900.0)),
            ((990.0, 300.0), (990.0, 500.0)),
        ] {
            h.note(2, TouchPhase::Started, from);
            h.frame();
            h.frame();
            h.note(2, TouchPhase::Moved, to);
            let said = h.events(3).concat();
            assert!(said.contains(&button(MouseButton::Left, true)), "{said:?}");
            h.note(2, TouchPhase::Ended, to);
            h.events(4);
        }
    }

    #[test]
    fn a_held_finger_goes_on_to_a_wheel_and_with_one_open_a_tap_is_the_wheels_alone() {
        let mut h = Hand::new();
        h.note(1, TouchPhase::Started, (1500.0, 700.0));
        let rings = (0..60).filter_map(|_| h.frame().ring).count();
        assert!(rings > 5, "held: {rings}");
        h.wheel = true;
        h.note(1, TouchPhase::Moved, (1500.0, 400.0));
        assert_eq!(h.frame().ring, Some(((1500.0, 400.0), false)));
        h.note(1, TouchPhase::Ended, (1500.0, 400.0));
        assert_eq!(h.frame().ring, Some(((1500.0, 400.0), true)));
        h.events(6);
        h.note(2, TouchPhase::Started, (900.0, 700.0));
        h.note(2, TouchPhase::Ended, (900.0, 700.0));
        let mut up = 0;
        for _ in 0..8 {
            let did = h.frame();
            up += usize::from(did.ring.is_some_and(|r| r.1));
            let pressed = |e: &HostEvent| matches!(e, HostEvent::MouseInput { .. });
            assert!(!did.events.iter().any(pressed) && did.stick.is_none());
        }
        assert_eq!(up, 1);
    }

    #[test]
    fn a_thumb_rested_before_it_is_pushed_still_steers() {
        let mut h = Hand::new();
        h.note(1, TouchPhase::Started, (400.0, 800.0));
        for _ in 0..60 {
            h.frame();
        }
        h.note(1, TouchPhase::Moved, (400.0, 600.0));
        h.frame();
        assert!(h.frame().stick.is_some_and(|(_, y)| y > 0.9));
    }

    #[test]
    fn a_button_is_held_while_its_finger_is_down_whatever_the_others_do() {
        let mut h = Hand::new();
        h.buttons = vec![(Act::Jump, Rect::new(2300.0, 1200.0, 150.0, 150.0))];
        h.note(1, TouchPhase::Started, (2350.0, 1250.0));
        h.frame();
        assert_eq!(h.frame().pressed, [Act::Jump]);
        h.note(2, TouchPhase::Started, (400.0, 800.0));
        assert!((0..40).all(|_| h.frame().released.is_empty()));
        h.note(1, TouchPhase::Moved, (1000.0, 200.0));
        h.note(1, TouchPhase::Ended, (1000.0, 200.0));
        assert_eq!(h.frame().released, [Act::Jump]);
    }

    #[test]
    fn a_hop_leaps_once_however_quick_its_tap_and_ends_soon_after() {
        for held in [0, 90] {
            let mut hop = Hop {
                since: 0.0,
                walks: true,
                held: true,
                leapt: None,
            };
            let (mut leapt, mut over) = (Vec::new(), None);
            for frame in 1..200 {
                hop.held = frame <= held;
                let (leaps, done) = hop.step(f64::from(frame) / 60.0);
                leapt.extend(leaps.then_some(frame));
                if done {
                    over = Some(frame);
                    break;
                }
            }
            assert_eq!(leapt.len(), 1, "held {held}: {leapt:?}");
            assert!(leapt[0] > held.max(2), "ahead first: {leapt:?}");
            let over = over.expect("it ends");
            assert!((8..=11).contains(&(over - leapt[0])), "over at {over}");
        }
    }

    #[test]
    fn two_and_three_fingers_tapped_ask_once_and_click_nothing() {
        for (n, act) in [(2u8, Act::NextTarget), (3, Act::Run)] {
            let mut h = Hand::new();
            let at = |i: u8| (900.0 + 200.0 * f32::from(i), 700.0);
            for i in 0..n {
                h.note(u64::from(i), TouchPhase::Started, at(i));
            }
            let mut asked = Vec::new();
            for _ in 0..5 {
                asked.extend(h.frame().asked);
            }
            for i in 0..n {
                h.note(u64::from(i), TouchPhase::Ended, at(i));
            }
            for _ in 0..12 {
                let did = h.frame();
                asked.extend(did.asked);
                assert!(!did
                    .events
                    .iter()
                    .any(|e| matches!(e, HostEvent::MouseInput { .. })));
            }
            assert_eq!(asked, [act], "{n} fingers");
        }
    }

    #[test]
    fn a_finger_down_again_within_a_frame_lets_go_of_what_it_held() {
        let mut h = Hand::new();
        h.buttons = vec![(Act::Jump, Rect::new(2300.0, 1200.0, 150.0, 150.0))];
        h.note(1, TouchPhase::Started, (2350.0, 1250.0));
        h.frame();
        assert_eq!(h.frame().pressed, [Act::Jump]);
        // Android gives the new finger the number of the one just lifted.
        h.note(1, TouchPhase::Ended, (2350.0, 1250.0));
        h.note(1, TouchPhase::Started, (400.0, 800.0));
        assert_eq!(h.frame().released, [Act::Jump]);
        h.note(1, TouchPhase::Moved, (400.0, 600.0));
        h.frame();
        assert!(h.frame().stick.is_some(), "and the new one steers");
    }

    #[test]
    fn two_fingers_tapped_ask_while_a_thumb_steers() {
        let mut h = Hand::new();
        h.note(1, TouchPhase::Started, (400.0, 800.0));
        h.events(2);
        h.note(1, TouchPhase::Moved, (400.0, 600.0));
        h.frame();
        assert!(h.frame().stick.is_some());
        for id in [2_u8, 3] {
            h.note(
                u64::from(id),
                TouchPhase::Started,
                (1500.0 + 100.0 * f32::from(id), 700.0),
            );
        }
        h.events(3);
        for id in [2_u8, 3] {
            h.note(
                u64::from(id),
                TouchPhase::Ended,
                (1500.0 + 100.0 * f32::from(id), 700.0),
            );
        }
        let asked: Vec<Act> = (0..6).flat_map(|_| h.frame().asked).collect();
        assert_eq!(asked, [Act::NextTarget]);
    }

    #[test]
    fn a_pinch_across_the_middle_zooms_out_and_steers_nothing() {
        let mut h = Hand::new();
        h.note(1, TouchPhase::Started, (900.0, 800.0));
        h.note(2, TouchPhase::Started, (1700.0, 800.0));
        for _ in 0..4 {
            h.frame();
        }
        let mut zoom = 0.0;
        for i in 1..=6u8 {
            let by = 40.0 * f32::from(i);
            h.note(1, TouchPhase::Moved, (900.0 + by, 800.0));
            h.note(2, TouchPhase::Moved, (1700.0 - by, 800.0));
            let did = h.frame();
            assert_eq!(did.stick, None);
            zoom += did.zoom;
        }
        assert!(zoom < -3.0, "{zoom}");
    }

    #[test]
    fn two_fingers_on_the_right_zoom_and_do_not_turn() {
        let mut h = Hand::new();
        h.note(1, TouchPhase::Started, (1800.0, 800.0));
        h.frame();
        h.frame();
        h.note(2, TouchPhase::Started, (2200.0, 800.0));
        h.frame();
        h.frame();
        h.note(1, TouchPhase::Moved, (1750.0, 800.0));
        h.note(2, TouchPhase::Moved, (2250.0, 800.0));
        h.frame();
        h.note(1, TouchPhase::Moved, (1650.0, 800.0));
        h.note(2, TouchPhase::Moved, (2350.0, 800.0));
        let did = h.frame();
        assert!(did.zoom > 0.0 && did.look == (0.0, 0.0), "{did:?}");
    }
}
