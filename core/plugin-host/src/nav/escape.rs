//! A hunt's straight walk, and how it gets itself unstuck.
//!
//! The engine's walk goes straight only where the body walks the line (the frame's body test:
//! clear at its width from its knees to its head, with floor the whole way), the line keeps
//! [`PORTAL_KEEP_OUT`] from every portal, and it passes no spot where walks keep snagging; else it
//! goes as a journey on foot, which plans round walls, portals and what stands in the way.
//!
//! A straight walk that stops getting closer for [`ESCAPE_AFTER`] climbs a ladder, one rung each
//! time: a jump, a side-step of 75° to the right, one to the left, a back-out of 165°, each step
//! turned to a heading with room for the body and keeping off portals; then it goes on as a
//! journey from where it stands, a detour the travel plans round the spot. Each spot a walk
//! stopped at is remembered for [`SNAG_MEMORY`], and a walk past one that stopped walks twice goes
//! as a journey from the start.

use pyreal_client_runtime::frame_hook::{HookFrame, NavKey, NavRequest, Places};
use pyreal_client_runtime::travel::{TravelAllow, TravelTarget};
use pyreal_primitives::Position;

use super::{Goal, Nav, Running};
use crate::overlay::Anchor;
use crate::places;

/// Seconds a hunt's straight walk may come no nearer before it climbs the next rung.
pub const ESCAPE_AFTER: f64 = 3.0;
/// Seconds a rung's jump is charged.
pub const JUMP_HOLD: f64 = 0.5;
/// Seconds after the leap before the walk is judged again.
const JUMP_SETTLE: f64 = 1.0;
/// Seconds a side-step or a back-out runs, its turn included.
pub const BURST_SECS: f64 = 2.5;
/// How far a side-step or a back-out aims, metres.
pub const BURST_LENGTH: f64 = 4.0;
/// How much room ahead a step's heading must have for the body, metres.
const ROOM: f64 = 2.0;
/// The ladder's side-steps and back-out, degrees off the heading to the target.
pub const RUNGS: [f64; 3] = [75.0, -75.0, 165.0];
/// The headings tried when a rung's own has no room or runs at a portal, in order.
const FALLBACKS: [f64; 12] = [
    75.0, -75.0, 165.0, -165.0, 120.0, -120.0, 40.0, -40.0, 100.0, -100.0, 20.0, -20.0,
];
/// How near a portal's middle a walk not going through it may come, metres: its touch (1.9 m)
/// and room to spare.
pub const PORTAL_KEEP_OUT: f64 = 3.5;
/// How far above or below the character a portal still counts, metres.
const PORTAL_LEVEL: f64 = 3.0;
/// How near the line a remembered snag must be to send the walk by the journey, metres.
const SNAG_NEAR: f64 = 2.0;
/// Seconds a spot where a walk stopped is remembered.
pub const SNAG_MEMORY: f64 = 600.0;
/// How many walks must have stopped at a spot before walks past it go by the journey.
const SNAG_REPEATS: u32 = 2;

/// What a straight walk's ladder is doing.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Move {
    /// A jump charging, and whether it has leapt.
    Jump { leapt: bool },
    /// A side-step or a back-out toward this place.
    Burst { toward: Position },
}

/// A hunt's straight walk: its ladder and the portals it keeps off.
#[derive(Debug, Clone, Default)]
pub(super) struct Escape {
    /// The rungs climbed.
    rung: usize,
    /// The rung under way, and when it began.
    doing: Option<(Move, f64)>,
    /// The portals near when the walk began.
    portals: Vec<Position>,
}

impl Escape {
    /// Whether a rung is under way.
    pub(super) const fn busy(&self) -> bool {
        self.doing.is_some()
    }
}

/// A spot where a straight walk stopped getting closer.
#[derive(Debug, Clone)]
pub(super) struct SnagSpot {
    at: Position,
    hits: u32,
    last: f64,
}

/// The walk a hunt's straight walk becomes when its ladder is used up: on foot, round what
/// stands in the way.
#[must_use]
pub const fn on_foot() -> TravelAllow {
    TravelAllow {
        portals: false,
        spells: false,
        items: false,
        commands: false,
        fall_share: 0.0,
    }
}

/// The portals in the world, where they stand.
#[must_use]
pub fn portals(frame: &HookFrame<'_>) -> Vec<Position> {
    frame
        .world
        .tables
        .physics
        .iter()
        .filter(|(id, _)| {
            frame
                .world
                .weenie(*id)
                .is_some_and(|w| crate::reads::class_of(w).0 == 14)
        })
        .filter_map(|(id, _)| frame.places.object(id))
        .collect()
}

/// The nearest object named `name` (any case) within `within` metres of the character.
#[must_use]
pub fn nearest_named(
    frame: &HookFrame<'_>,
    name: &str,
    within: f64,
) -> Option<pyreal_primitives::ObjectId> {
    let me = frame.places.player()?;
    frame
        .world
        .tables
        .physics
        .iter()
        .filter(|(id, _)| {
            frame
                .world
                .weenie(*id)
                .is_some_and(|w| w.pwd.name.eq_ignore_ascii_case(name))
        })
        .filter_map(|(id, _)| {
            let d = places::distance(&me, &frame.places.object(id)?);
            (d <= within).then_some((d, id))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, id)| id)
}

/// The least distance on the ground from `p` to the segment `a`–`b`, metres.
fn off_segment(p: &Position, a: &Position, b: &Position) -> f64 {
    let (px, py, _) = places::global(p);
    let (ax, ay, _) = places::global(a);
    let (bx, by, _) = places::global(b);
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ((ax + dx * t - px).powi(2) + (ay + dy * t - py).powi(2)).sqrt()
}

/// Whether the walk `a`–`b` comes within `PORTAL_KEEP_OUT` of a portal on its level.
#[must_use]
pub fn near_portal(portals: &[Position], a: &Position, b: &Position) -> bool {
    portals.iter().any(|p| {
        (places::global(p).2 - places::global(a).2).abs() < PORTAL_LEVEL
            && off_segment(p, a, b) < PORTAL_KEEP_OUT
    })
}

/// The place `metres` from `from` on `heading` (degrees clockwise from north), at its height.
fn ahead(from: &Position, heading: f64, metres: f64) -> Position {
    let r = heading.to_radians();
    let (dx, dy) = (
        pyreal_primitives::num::math::sin(r) * metres,
        pyreal_primitives::num::math::cos(r) * metres,
    );
    let mut p = *from;
    #[allow(clippy::cast_possible_truncation)]
    {
        p.frame.origin.x += dx as f32;
        p.frame.origin.y += dy as f32;
    }
    p
}

/// The place a rung `offset` degrees off the heading to `at` steps toward: that heading when the
/// body has room that way (to that side, or behind) and it comes no nearer a portal than the
/// keep-out (or than the body is now), else the first of the others that does; `None` when none
/// does.
fn step_toward(
    places_: &dyn Places,
    portals: &[Position],
    me: &Position,
    at: &Position,
    offset: f64,
) -> Option<Position> {
    let to_target = places::bearing(me, at);
    std::iter::once(offset)
        .chain(FALLBACKS.into_iter().filter(|o| (o - offset).abs() > 1e-9))
        .find_map(|o| {
            let h = (to_target + o).rem_euclid(360.0);
            let end = ahead(me, h, BURST_LENGTH);
            // A step at a slant to what stops the walk slides along it: the room that counts is
            // to the side, or behind.
            let side = (to_target + o.signum() * o.abs().max(90.0)).rem_euclid(360.0);
            let room = places_.walkable(me, &ahead(me, side, ROOM)) != Some(false);
            let clear = portals.iter().all(|p| {
                let keep = PORTAL_KEEP_OUT.min(places::ground_distance(me, p)) - 0.05;
                (places::global(p).2 - places::global(me).2).abs() >= PORTAL_LEVEL
                    || off_segment(p, me, &end) >= keep
            });
            (room && clear).then_some(end)
        })
}

impl Nav {
    /// Whether the engine's walk from `here` to `to` goes straight (see the module
    /// documentation), or as a journey.
    #[must_use]
    pub fn goes_straight(
        &self,
        frame: &HookFrame<'_>,
        here: &Position,
        to: &Position,
        now: f64,
    ) -> bool {
        let walks = frame.places.walkable(here, to).or_else(|| {
            let eye = |p: &Position| places::raised(p, places::SIGHT_HEIGHT);
            frame.places.sight(&eye(here), &eye(to))
        });
        walks == Some(true)
            && !near_portal(&portals(frame), here, to)
            && !self.snagged(here, to, now)
    }

    /// Whether a spot where walks keep stopping lies near the line `a`–`b`.
    #[must_use]
    pub fn snagged(&self, a: &Position, b: &Position, now: f64) -> bool {
        self.snags.iter().any(|s| {
            s.hits >= SNAG_REPEATS
                && now - s.last <= SNAG_MEMORY
                && off_segment(&s.at, a, b) < SNAG_NEAR
                && (places::global(&s.at).2 - places::global(a).2).abs() < PORTAL_LEVEL
        })
    }

    /// A spot where a straight walk stopped getting closer.
    fn note_snag(&mut self, at: &Position, now: f64) {
        self.snags.retain(|s| now - s.last <= SNAG_MEMORY);
        match self
            .snags
            .iter_mut()
            .find(|s| places::distance(&s.at, at) < SNAG_NEAR)
        {
            Some(s) => {
                s.hits += 1;
                s.last = now;
            }
            None => self.snags.push(SnagSpot {
                at: *at,
                hits: 1,
                last: now,
            }),
        }
    }

    /// Start the engine's straight walk to `target`, within `range`, keeping off `portals` as it
    /// gets itself unstuck: a movement already running fails `replaced`.
    pub fn start_walk(
        &mut self,
        plugin: &str,
        id: i64,
        target: Position,
        range: f64,
        portals: Vec<Position>,
        now: f64,
    ) -> Option<crate::actions::Settled> {
        let goal = Goal::MoveTo {
            target: Anchor::Place(target),
            range,
        };
        let replaced = self.start(plugin, id, goal, now);
        if let Some(r) = self.running.as_mut() {
            r.walk = Some(Escape {
                portals,
                ..Escape::default()
            });
        }
        replaced
    }

    /// One frame of a straight walk's ladder, toward `at` from `me`: `true` when the ladder is
    /// used up and the walk has gone on as a journey.
    pub(super) fn escape(
        &mut self,
        r: &mut Running,
        frame: &mut HookFrame<'_>,
        me: &Position,
        at: &Position,
        range: f64,
        now: f64,
    ) -> bool {
        let Some(e) = r.walk.as_ref() else {
            return false;
        };
        let d = places::ground_distance(me, at);
        let plugin = r.plugin.clone();
        match e.doing.clone() {
            Some((Move::Jump { leapt }, since)) => {
                self.steer(r, frame, me, at, range, now);
                if !leapt && now - since >= JUMP_HOLD {
                    frame.nav(NavRequest::Hold(NavKey::Jump, false));
                    self.held.retain(|k| *k != NavKey::Jump);
                    if let Some(e) = r.walk.as_mut() {
                        e.doing = Some((Move::Jump { leapt: true }, since));
                    }
                }
                if now - since >= JUMP_HOLD + JUMP_SETTLE {
                    if let Some(e) = r.walk.as_mut() {
                        e.doing = None;
                    }
                    r.best = Some((d, now));
                }
            }
            Some((Move::Burst { toward }, since)) => {
                if places::ground_distance(me, &toward) < 0.7 || now - since > BURST_SECS {
                    if let Some(e) = r.walk.as_mut() {
                        e.doing = None;
                    }
                    r.best = Some((d, now));
                } else {
                    self.steer(r, frame, me, &toward, 0.5, now);
                }
            }
            None => {
                self.note_snag(me, now);
                let rung = e.rung;
                let step = rung
                    .checked_sub(1)
                    .and_then(|i| RUNGS.get(i))
                    .map(|&o| step_toward(frame.places, &e.portals, me, at, o));
                if let Some(e) = r.walk.as_mut() {
                    e.rung += 1;
                }
                if rung > RUNGS.len() {
                    tracing::info!(
                        target: "nav",
                        "a straight walk stuck at {:08X} {:?} after its ladder: on as a journey",
                        me.cell.0,
                        me.frame.origin
                    );
                    self.run(frame, &plugin, false);
                    Self::let_go_of(frame, &mut self.held);
                    for s in self.start_journey(
                        &plugin,
                        r.id,
                        TravelTarget::Place(*at),
                        on_foot(),
                        false,
                    ) {
                        tracing::warn!(target: "nav", "a detour replaced {s:?}");
                    }
                    return true;
                }
                let doing = match step {
                    Some(Some(toward)) => {
                        tracing::info!(
                            target: "nav",
                            "a straight walk stuck at {:08X} {:?}: stepping {:.0}°",
                            me.cell.0,
                            me.frame.origin,
                            places::bearing(me, &toward)
                        );
                        Move::Burst { toward }
                    }
                    _ => {
                        tracing::info!(
                            target: "nav",
                            "a straight walk stuck at {:08X} {:?}: jumping",
                            me.cell.0,
                            me.frame.origin
                        );
                        self.press(frame, NavKey::Jump);
                        Move::Jump { leapt: false }
                    }
                };
                if let Some(e) = r.walk.as_mut() {
                    e.doing = Some((doing, now));
                }
            }
        }
        false
    }
}
