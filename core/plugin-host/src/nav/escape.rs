//! The engine's straight walk, and how it gets itself unstuck as RynthAi's navigation does
//! (`NavigationEngine.UpdateWatchdog`, `BeginRecovery`, `PickRoomiestEscape`, the escape portal
//! check, the detours of `NavRecovery` and the off-track check).
//!
//! The engine's walk goes straight only where the body walks the line (the frame's body test:
//! clear at its width from its knees to its head, with floor the whole way) and it passes no spot
//! where walks keep snagging. A hunt's walk also needs the line to keep [`PORTAL_KEEP_OUT`] from
//! every portal. A route's leg doesn't, as RynthAi's route walks straight past portals. Else a
//! route's leg goes round by a journey on foot that ends when it is stuck, and the walk then goes
//! on straight from wherever that journey stopped.
//!
//! Every [`WATCH_SECS`] the walk looks at how far the body went. Running, and less than
//! [`STUCK_METRES`], it is stuck, and each stuck in a row takes the next rung of the ladder. The
//! first jumps the way the body faces, or straight up where a portal or a known trap lies that way,
//! or a ledge for a walk that takes no drops.
//! The second plans a detour back to the route, a journey on foot that ends when it is stuck or
//! out of time. The third runs 75 degrees to the right of where the
//! body faces for [`BURST_SECS`], the fourth 75 degrees to the left, and the fifth backs out at 165
//! degrees. After that the ladder starts over at the jump, for as long as it takes. In a dungeon a
//! step whose own heading runs straight into something is turned to the side with the most room,
//! and no step runs at a portal. A spot that stopped [`SPOT_REPEAT`] walks within [`SPOT_NEAR`]
//! gets its detour at the first rung. Each point has [`DETOURS`] detours, and the escapes alone
//! after them. A route's leg never gives up and never passes its point over. Any other walk fails
//! `stuck` where the ladder would start over.

use crate::trace::cat_log;
use pyreal_client_runtime::frame_hook::{HookFrame, NavKey, NavRequest, Places};
use pyreal_client_runtime::travel::{TravelAllow, TravelPlan, TravelRequest, TravelTarget};
use pyreal_plugin_api::LogCat;
use pyreal_primitives::Position;

use super::route_leg::RouteLeg;
use super::{Goal, Nav, Running};
use crate::overlay::Anchor;
use crate::places;

/// How often the walk looks at how far the body went, seconds (RynthAi's `WatchdogMs`).
pub const WATCH_SECS: f64 = pyreal_client_runtime::travel::WATCH_SECS;
/// The least a running body must go between two looks, metres (`StuckYd`).
pub const STUCK_METRES: f64 = 2.0;
/// Seconds the first rung's jump is charged: half the power bar (`StuckJumpMs`).
pub const JUMP_HOLD: f64 = 0.5;
/// How far ahead a jump may land, metres: no portal or known trap may lie that near its way.
const JUMP_LENGTH: f64 = 14.0;
/// Seconds after the leap before the walk goes on (`RecoveryMs`).
pub const JUMP_SETTLE: f64 = 1.2;
/// Seconds a step aside or a back-out runs (`RecoveryBurstMs`).
pub const BURST_SECS: f64 = 1.5;
/// Degrees off the body's heading of the steps aside and the back-out (`SideStepDeg`,
/// `BackOutDeg`).
pub const SIDE_STEP: f64 = 75.0;
pub const BACK_OUT: f64 = 165.0;
/// At this many stucks in a row the ladder starts over (`StuckRestartAfter`).
pub const RESTART_AFTER: u32 = 5;
/// How far a step can carry the body, metres: its run time at a run, rounded well up
/// (`EscapeBurstMeters`).
pub const BURST_LENGTH: f64 = 7.0;
/// How near a portal's middle a walk not going through it may come, metres: its touch (1.9 m)
/// and room to spare (`DungeonPathfinder.PortalKeepOutDefault`).
pub const PORTAL_KEEP_OUT: f64 = 3.5;
/// How far above or below the character a portal still counts, metres (`PortalLevelBand`).
const PORTAL_LEVEL: f64 = 3.0;
/// Portals farther than this are left out of a step's check, metres (`EscapePortalRangeMeters`).
const PORTAL_RANGE: f64 = 25.0;
/// The headings a step tries after its own when that one runs at a portal, in order
/// (`EscapeFallbackDeg`).
const FALLBACKS: [f64; 12] = [
    SIDE_STEP, -SIDE_STEP, BACK_OUT, -BACK_OUT, 120.0, -120.0, 40.0, -40.0, 100.0, -100.0, 20.0,
    -20.0,
];
/// The headings a step may be turned to for room on the dungeon map (`EscapeRoomDeg`).
const ROOM_HEADINGS: [f64; 4] = [SIDE_STEP, -SIDE_STEP, BACK_OUT, -BACK_OUT];
/// A step with less room than this ahead runs head-on into something, metres
/// (`EscapeRoomTight`), and another heading is taken when it has this much more
/// (`EscapeRoomBetter`).
pub const ROOM_TIGHT: f64 = 0.5;
pub const ROOM_BETTER: f64 = 0.5;
/// How far ahead the room for a step is looked at, metres, and in steps of how much
/// (`EscapeLookMeters`).
const ROOM_LOOK: f64 = 2.0;
const ROOM_STEP: f64 = 0.25;
/// Stucks within [`SPOT_NEAR`] metres of each other, at this many, have the detour at once
/// (`StuckSpotRepeat`, `StuckSpotYards`).
pub const SPOT_REPEAT: u32 = 3;
pub const SPOT_NEAR: f64 = 5.0;
/// Detours tried for one point before only the escapes are left (`NavMaxDetourAttempts`).
pub const DETOURS: u32 = 3;
/// A detour has this long, seconds, and this much more for each metre of its way
/// (`TryStartDetour`'s deadline).
const DETOUR_SECS: f64 = 15.0;
const DETOUR_SECS_PER_METRE: f64 = 0.6;
/// Taken this far from where a detour was stopped, metres, it is planned again from there
/// (`DetourReplanMovedYd`). A plan at least [`REPLAN_NEARER`] shorter than the best before is
/// progress, and [`MAX_STALLED`] re-plans that are not end it (`DetourMaxReplans`).
const REPLAN_MOVED: f64 = 5.0;
const REPLAN_NEARER: f64 = 5.0;
const MAX_STALLED: u32 = 3;
/// Farther than this from its point for [`OFF_TRACK_SECS`] after being nearer, a walk is off the
/// route and plans a detour back (`NavOffTrackYards`, its default, and `OffTrackGraceMs`).
pub const OFF_TRACK: f64 = 170.0;
const OFF_TRACK_SECS: f64 = 5.0;
/// A detour rejoins at the point after its own when that is nearer the body by this much, metres,
/// and no farther on along the route than [`REJOIN_AHEAD`] (`PickRejoinIndex`).
const REJOIN_BETTER: f64 = 0.5;
const REJOIN_AHEAD: f64 = 20.0;
/// How near the line a remembered snag must be to send the walk by the journey, metres.
const SNAG_NEAR: f64 = 2.0;
/// Seconds a spot where a walk stopped is remembered.
pub const SNAG_MEMORY: f64 = 600.0;
/// How many walks must have stopped at a spot before walks past it go by the journey.
const SNAG_REPEATS: u32 = 2;
/// A parked walk's journey that arrives farther than this past the walk's reach stopped short,
/// metres: as the route walker's `ENDED_SHORT`.
const ARRIVED_SHORT: f64 = 2.0;
/// How often a route's leg in a dungeon looks whether the straight walk on to its point is still
/// clear, seconds (RynthAi's 200 ms straight look while walking, 2026-12-15).
const STRAIGHT_LOOK_SECS: f64 = 0.2;
/// The dungeon patrol's own point this near when the ladder would begin is passed as blocked,
/// metres (`PatrolBlockedYd`, 4 yards).
pub const PATROL_BLOCKED: f64 = 3.66;

/// What a straight walk's ladder is doing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Move {
    /// A jump charging since then, and when it leapt.
    Jump { since: f64, leapt: Option<f64> },
    /// A step aside or a back-out running until then.
    Burst { until: f64 },
}

/// A straight walk's own part of getting unstuck.
#[derive(Debug, Clone, Default)]
pub(super) struct Escape {
    /// The rung under way.
    doing: Option<Move>,
    /// The portals near when the walk began.
    portals: Vec<Position>,
    /// A route's leg, which never gives up.
    route: bool,
    /// The leg's steering as it set out, taken up afresh after a step: the way it came at its
    /// point is lost.
    fresh: Option<RouteLeg>,
    /// The walk has been within [`OFF_TRACK`] of its point, and has been beyond it since then.
    off_armed: bool,
    off_since: Option<f64>,
    /// A rung to take at once, with no detour in it: a detour ended stuck, or found no way, and
    /// the watchdog's window is the ladder's.
    due: bool,
    /// The dungeon patrol's own route: a plain point it is stuck near is passed as blocked.
    patrol: bool,
    /// The walk goes round by a journey once the door being opened is done with.
    round: bool,
}

impl Escape {
    /// Whether a rung is under way.
    pub(super) const fn busy(&self) -> bool {
        self.doing.is_some()
    }

    /// Whether the walk is a route's leg, which never gives up.
    pub(super) const fn route(&self) -> bool {
        self.route
    }
}

/// A detour back to the route (`NavigationEngine.Detour`).
#[derive(Debug, Clone)]
struct Detour {
    number: u32,
    reason: String,
    /// Where it rejoins the route, and whether that passes the point over.
    rejoin: Position,
    skipped: bool,
    started: f64,
    deadline: f64,
    /// The journey walking it, while one does.
    travel: Option<u64>,
    /// The journey's plan came.
    planned: bool,
    /// The journey is a plan again after a stop.
    replanning: bool,
    best: f64,
    replans: u32,
    stalled: u32,
    /// Stopped (a fight, a loot) then, there.
    paused: Option<(f64, Option<Position>)>,
}

/// What getting unstuck knows across walks: the point walked to, the watchdog's last look, the
/// stucks in a row, the detours tried, and the spot that keeps snagging.
#[derive(Debug, Default)]
pub(super) struct Recovery {
    target: Option<Position>,
    /// Where the body was at the watchdog's last look, and when.
    watch: Option<(Position, f64)>,
    watch_next: f64,
    /// What the last look saw: metres moved, over how long.
    moved: Option<(f64, f64)>,
    stuck: u32,
    detours: u32,
    said_gave_up: bool,
    number: u32,
    spot: Option<(Position, u32)>,
    detour: Option<Detour>,
    /// Every detour for the point used up and still stuck there: where, for the dungeon patrol.
    for_good: Option<String>,
    /// Lines for the chat.
    said: Vec<String>,
    /// Where the body was last seen, and the frame clock then.
    seen: Option<Position>,
    pub(super) clock: f64,
    /// When the straight walk to the point is next looked at, and whether a detour for this point
    /// was already started for it not being clear.
    look_at: f64,
    looked_round: bool,
}

/// What a frame of a straight walk's getting unstuck says to do.
pub(super) enum Recovered {
    /// Steer to the point as ever.
    Steer,
    /// A rung has the controls this frame.
    Busy,
    /// The walk went on as a journey.
    Journey,
    /// The walk gives up.
    Failed(String),
    /// The dungeon patrol's point is passed as blocked: the walk has arrived.
    Passed,
}

/// A spot where a straight walk stopped getting closer.
#[derive(Debug, Clone)]
pub(super) struct SnagSpot {
    at: Position,
    hits: u32,
    last: f64,
}

/// The walk a hunt's straight walk becomes when it cannot go straight: on foot, round what
/// stands in the way.
#[must_use]
pub const fn on_foot() -> TravelAllow {
    TravelAllow {
        portals: false,
        spells: false,
        items: false,
        commands: false,
        drops: true,
        fall_share: 0.0,
        ends_when_stuck: false,
        cross_traps: true,
        remembers_creatures: false,
    }
}

/// A detour's journey, and a route's leg that goes round from the start: on foot, ending when
/// it is stuck so the walk's ladder takes over.
#[must_use]
pub const fn detour() -> TravelAllow {
    TravelAllow {
        ends_when_stuck: true,
        ..on_foot()
    }
}

/// The place `metres` short of `to` on the straight line there from `here`, at `here` within them.
#[must_use]
pub fn short_by(here: &Position, to: &Position, metres: f32) -> Position {
    let way = pyreal_physics::math::pos_localtoglobal(here, to, pyreal_primitives::Vec3::ZERO);
    let a = here.frame.origin;
    let (dx, dy) = (way.x - a.x, way.y - a.y);
    let far = pyreal_primitives::num::math::hypotf(dx, dy);
    let k = if far > metres {
        (far - metres) / far
    } else {
        0.0
    };
    let mut out = *here;
    out.frame.origin.x += dx * k;
    out.frame.origin.y += dy * k;
    out.frame.origin.z += (way.z - a.z) * k;
    out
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

/// How far from the character a follow looks for portals, metres.
const FOLLOW_PORTALS: f64 = 60.0;

/// The portals within [`FOLLOW_PORTALS`] of `me`, for a follow to keep wide of.
#[must_use]
pub fn portals_by(frame: &HookFrame<'_>, me: &Position) -> Vec<crate::chase::portals::Portal> {
    frame
        .world
        .tables
        .weenies
        .iter()
        .filter(|(_, w)| crate::reads::class_of(w).0 == 14)
        .filter_map(|(id, w)| {
            let at = frame.places.object(id)?;
            (places::ground_distance(me, &at) <= FOLLOW_PORTALS).then(|| {
                crate::chase::portals::Portal {
                    id,
                    at: places::global(&at),
                    name: w.pwd.name.clone(),
                }
            })
        })
        .collect()
}

/// The object in the world named `name` or with `name` in its name (any case), within `within`
/// metres of the character, as RynthAi's portal, person and vendor points look
/// (`FirePortalNpcUse`): of several, the one named exactly, then the one nearest `spot` where the
/// step kept its object's, then the nearest (`NavTargetPick`). The character itself is never one.
#[must_use]
pub fn nearest_named(
    frame: &HookFrame<'_>,
    name: &str,
    within: f64,
    spot: Option<&pyreal_automation::Place>,
) -> Option<pyreal_primitives::ObjectId> {
    use pyreal_automation::hunt::target_pick::{self, Candidate};
    let me = frame.places.player()?;
    let player = frame.world.player;
    let mut found: Vec<Candidate> = frame
        .world
        .tables
        .physics
        .iter()
        .filter(|(id, _)| Some(*id) != player)
        .filter_map(|(id, _)| {
            let exact = target_pick::name_match(&frame.world.weenie(id)?.pwd.name, name)?;
            let at = frame.places.object(id)?;
            let d = places::distance(&me, &at);
            let place = crate::automation::inventory::place_of(&at);
            (d <= within).then(|| Candidate::new(id.0, exact, d, Some(&place), spot))
        })
        .collect();
    // The same pick each time where two tie.
    found.sort_by_key(|c| c.id);
    target_pick::pick(&found).map(|k| pyreal_primitives::ObjectId(found[k].id))
}

/// The least distance on the ground from `p` to the segment `a`–`b`, metres.
fn off_segment(p: &Position, a: &Position, b: &Position) -> f64 {
    let (px, py, _) = places::global(p);
    let (ax, ay, _) = places::global(a);
    let (bx, by, _) = places::global(b);
    segment_distance((ax, ay), (bx, by), (px, py))
}

/// The least distance from `p` to the segment `a`–`b` (`SegmentDistance`).
fn segment_distance(a: (f64, f64), b: (f64, f64), p: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 < 1e-12 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    ((a.0 + dx * t - p.0).powi(2) + (a.1 + dy * t - p.1).powi(2)).sqrt()
}

/// The harmful spots of the landblock the character stands in that walks keep off: those
/// `world`'s server places (a trap's pressure plate, a gas vent), which it never shows, and those
/// `learned`, each with its reach and room for the body.
#[must_use]
pub fn traps(
    frame: &HookFrame<'_>,
    world: pyreal_navigation::dungeon::known_hazards::HazardWorld,
    learned: &[pyreal_navigation::dungeon::known_hazards::KnownHazard],
) -> Vec<(Position, f64)> {
    let Some(me) = frame.places.player() else {
        return Vec::new();
    };
    let block = u16::try_from(me.cell.0 >> 16).unwrap_or(0);
    pyreal_navigation::dungeon::known_hazards::spots(world, learned, block)
        .into_iter()
        .map(|s| {
            #[allow(clippy::cast_possible_truncation)]
            let at = pyreal_primitives::Vec3::new(s.x as f32, s.y as f32, s.z as f32);
            let place = Position::new(
                pyreal_primitives::CellId(s.cell),
                pyreal_primitives::Frame::new(at, pyreal_primitives::Quat::IDENTITY),
            );
            (place, s.radius)
        })
        .collect()
}

/// How much further than its reach a straight walk keeps off a trap, metres: the body sways off
/// the line by about this.
pub const TRAP_SWAY: f64 = 0.3;

/// Whether the walk `a`–`b` passes within the reach of one of `traps` on its level, or within
/// [`TRAP_SWAY`] of it.
#[must_use]
pub fn crosses_trap(traps: &[(Position, f64)], a: &Position, b: &Position) -> bool {
    traps.iter().any(|(p, reach)| {
        (places::global(p).2 - places::global(a).2).abs() < PORTAL_LEVEL
            && off_segment(p, a, b) < *reach + TRAP_SWAY
    })
}

/// How much further than a trap's reach and sway a thing lies that is not walked to or used with
/// traps never crossed, metres: the server walks the body this near to use it.
pub const USE_BY_TRAP: f64 = 1.0;

/// Whether `at` lies within the reach of one of `traps` on its level, with its sway and
/// [`USE_BY_TRAP`].
#[must_use]
pub fn by_trap(traps: &[(Position, f64)], at: &Position) -> bool {
    let (x, y, z) = places::global(at);
    traps.iter().any(|(p, reach)| {
        let (px, py, pz) = places::global(p);
        (pz - z).abs() < PORTAL_LEVEL
            && pyreal_primitives::num::math::hypot(px - x, py - y) < reach + TRAP_SWAY + USE_BY_TRAP
    })
}

/// How much further than a trap's reach the native automation walks where it would run, metres.
pub const WALK_BY_TRAP: f64 = 4.0;

/// How far a walk that ends beside a trap goes on the forward key, metres: further, it runs.
pub const WALK_UP_TO_TRAP: f64 = 6.0;

/// Whether a straight walk from `here` to `target` is walked rather than run: a short one that
/// ends within [`WALK_BY_TRAP`] of a trap's reach.
#[must_use]
pub fn walks_up_to_trap(traps: &[(Position, f64)], here: &Position, target: &Position) -> bool {
    places::ground_distance(here, target) < WALK_UP_TO_TRAP && near_trap(traps, target)
}

/// Whether `at` lies within [`WALK_BY_TRAP`] of the reach of one of `traps` on its level.
#[must_use]
pub fn near_trap(traps: &[(Position, f64)], at: &Position) -> bool {
    let (x, y, z) = places::global(at);
    traps.iter().any(|(p, reach)| {
        let (px, py, pz) = places::global(p);
        (pz - z).abs() < PORTAL_LEVEL
            && pyreal_primitives::num::math::hypot(px - x, py - y) < reach + WALK_BY_TRAP
    })
}

/// How far outside a trap's reach and sway a walk aimed into them stops, metres: the body runs on
/// a little past where it is sent.
pub const SHORT_OF_TRAP: f64 = 0.5;

/// Where a walk from `here` to `target` stops when `target` lies within a trap's reach or
/// [`TRAP_SWAY`] on its level: just outside it, on the side toward `here`, so the walk does not
/// end on the plate (a patrol laid over a plate it has no way round puts its points there).
/// `None` when no trap is that near `target`, or `here` stands within it already.
#[must_use]
pub fn short_of_trap(
    traps: &[(Position, f64)],
    here: &Position,
    target: &Position,
) -> Option<Position> {
    short_of_trap_by(traps, here, target, 0.0)
}

/// How much further out than [`SHORT_OF_TRAP`] a walk that stops at its end keeps from a trap,
/// metres: the body runs on about a metre past where it stops, and a walk to a point just outside
/// a trap's reach ended inside it.
pub const STOP_BY_TRAP: f64 = 0.5;

/// [`short_of_trap`] for a walk that stops at `target`: it stops short when `target` lies within
/// [`SHORT_OF_TRAP`] and [`STOP_BY_TRAP`] of the trap's reach and sway too, and that far out.
#[must_use]
pub fn stop_short_of_trap(
    traps: &[(Position, f64)],
    here: &Position,
    target: &Position,
) -> Option<Position> {
    short_of_trap_by(traps, here, target, SHORT_OF_TRAP + STOP_BY_TRAP)
}

/// [`short_of_trap`], for a `target` up to `extra` past a trap's reach and sway, stopping at
/// [`SHORT_OF_TRAP`] or `extra` past them, whichever is further.
fn short_of_trap_by(
    traps: &[(Position, f64)],
    here: &Position,
    target: &Position,
    extra: f64,
) -> Option<Position> {
    let (tx, ty, tz) = places::global(target);
    let (hx, hy, _) = places::global(here);
    let (p, reach) = traps.iter().find(|(p, reach)| {
        let (px, py, pz) = places::global(p);
        (pz - tz).abs() < PORTAL_LEVEL
            && pyreal_primitives::num::math::hypot(tx - px, ty - py) < reach + TRAP_SWAY + extra
    })?;
    let (px, py, _) = places::global(p);
    let keep = reach + TRAP_SWAY;
    let from = pyreal_primitives::num::math::hypot(hx - px, hy - py);
    if from < keep {
        return None;
    }
    let scale = (keep + SHORT_OF_TRAP.max(extra)) / from;
    let mut out = *target;
    #[allow(clippy::cast_possible_truncation)]
    {
        out.frame.origin.x += ((px + (hx - px) * scale) - tx) as f32;
        out.frame.origin.y += ((py + (hy - py) * scale) - ty) as f32;
    }
    Some(out)
}

/// Whether `at` stands within the reach and [`TRAP_SWAY`] of one of `traps` on its level.
#[must_use]
pub fn in_trap(traps: &[(Position, f64)], at: &Position) -> bool {
    let (x, y, z) = places::global(at);
    traps.iter().any(|(p, reach)| {
        let (px, py, pz) = places::global(p);
        (pz - z).abs() < PORTAL_LEVEL
            && pyreal_primitives::num::math::hypot(px - x, py - y) < reach + TRAP_SWAY
    })
}

/// Where a route's leg to `to` runs on to without stopping, from its point `next`: nowhere when
/// its point was stopped short of a trap (`shortened`) or the way on crosses one, since the run
/// carries the body straight on, onto the plate.
#[must_use]
pub fn runs_on_to(
    traps: &[(Position, f64)],
    shortened: bool,
    to: &Position,
    next: Position,
) -> Option<Position> {
    (!shortened && !crosses_trap(traps, to, &next)).then_some(next)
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
pub(super) fn ahead(from: &Position, heading: f64, metres: f64) -> Position {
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

/// `deg` in 0 to 360 (`Wrap360`).
fn wrap(deg: f64) -> f64 {
    deg.rem_euclid(360.0)
}

/// The rung's offset when it has [`ROOM_TIGHT`] ahead (or the map does not say), else the side
/// step or back-out offset with the most room, when that has [`ROOM_BETTER`] more
/// (`PickRoomiestEscape`). `room_at` answers the room along a heading, metres, `None` where the
/// map does not say. The offset it turned to, with a line saying so. `None` when it kept the
/// rung's own.
pub(super) fn roomiest(
    facing: f64,
    offset: f64,
    room_at: impl Fn(f64) -> Option<f64>,
) -> Option<(f64, String)> {
    let own = room_at(wrap(facing + offset))?;
    if own >= ROOM_TIGHT {
        return None;
    }
    let mut pick: Option<(f64, f64)> = None;
    for off in ROOM_HEADINGS {
        if (off - offset).abs() < 0.01 {
            continue;
        }
        if let Some(r) = room_at(wrap(facing + off)) {
            if pick.is_none_or(|(_, best)| r > best) {
                pick = Some((off, r));
            }
        }
    }
    let (off, room) = pick?;
    (room > own + ROOM_BETTER).then(|| {
        (
            off,
            format!(
                "the step turned {off:+.0} degrees instead of {offset:+.0} for room on the dungeon map ({room:.1} m clear that way, {own:.1} m its own way)"
            ),
        )
    })
}

/// Keeps a step at heading `facing + offset` from `here` away from every portal in `portals`
/// (`EscapeOffsetClear`). `Ok` with the offset to take, and a line when it is another than
/// `offset`. `Err` with the portal in the way when every heading runs at one. A step is clear
/// when, over its [`BURST_LENGTH`], it never comes nearer a portal on its level than
/// [`PORTAL_KEEP_OUT`], or (the body already that near) than it is now.
pub(super) fn portal_clear(
    here: (f64, f64, f64),
    facing: f64,
    offset: f64,
    portals: &[(f64, f64, f64)],
) -> Result<(f64, Option<String>), String> {
    let (px, py, pz) = here;
    let mut worst: Option<String> = None;
    for off in
        std::iter::once(offset).chain(FALLBACKS.into_iter().filter(|f| (f - offset).abs() > 0.01))
    {
        let h = (facing + off).to_radians();
        let end = (
            px + pyreal_primitives::num::math::sin(h) * BURST_LENGTH,
            py + pyreal_primitives::num::math::cos(h) * BURST_LENGTH,
        );
        let blocked = portals.iter().find(|&&(x, y, z)| {
            let now = ((x - px).powi(2) + (y - py).powi(2)).sqrt();
            let keep = PORTAL_KEEP_OUT.min(now) - 0.05;
            (z - pz).abs() <= PORTAL_LEVEL && segment_distance((px, py), end, (x, y)) < keep
        });
        match blocked {
            Some(&(x, y, _)) => {
                worst.get_or_insert_with(|| {
                    let now = ((x - px).powi(2) + (y - py).powi(2)).sqrt();
                    format!("the portal {now:.1} m away")
                });
            }
            None => {
                let note = ((off - offset).abs() > 0.01).then(|| {
                    format!(
                        "the step turned {off:+.0} degrees instead of {offset:+.0}, as that way runs at {}",
                        worst.as_deref().unwrap_or("a portal")
                    )
                });
                return Ok((off, note));
            }
        }
    }
    Err(worst.unwrap_or_else(|| "a portal".to_owned()))
}

/// The length of a planned journey's walking, metres.
fn plan_length(plan: &TravelPlan) -> f64 {
    plan.legs
        .iter()
        .filter_map(|leg| match leg {
            pyreal_client_runtime::travel::TravelLeg::Walk { to, path } => Some((to, path)),
            _ => None,
        })
        .map(|(to, path)| {
            path.iter()
                .chain(std::iter::once(to))
                .collect::<Vec<_>>()
                .windows(2)
                .map(|w| places::ground_distance(w[0], w[1]))
                .sum::<f64>()
        })
        .sum()
}

/// The two places are one point of a route.
fn same_point(a: &Position, b: &Position) -> bool {
    a.cell == b.cell && places::distance(a, b) < 0.01
}

/// The room for a step along `heading` from `me`, metres, up to [`ROOM_LOOK`]: how far the body
/// walks before it runs into something (`EscapeRoom`). `None` where the frame cannot tell.
fn room(places_: &dyn Places, me: &Position, heading: f64) -> Option<f64> {
    let steps = pyreal_primitives::num::to_i32_f64(ROOM_LOOK / ROOM_STEP);
    let mut clear = 0.0;
    for k in 1..=steps {
        let d = f64::from(k) * ROOM_STEP;
        match places_.walkable(me, &ahead(me, heading, d)) {
            None if k == 1 => return None,
            Some(true) => clear = d,
            _ => return Some(clear),
        }
    }
    Some(clear)
}

impl Recovery {
    /// A walk to `target` begins: a new point has a fresh set of detours, and a detour for
    /// another is called off. The stucks in a row and the stuck spot carry on, as RynthAi's do
    /// when it reaches a waypoint (`Advance`).
    fn aim_at(&mut self, target: &Position) -> bool {
        if self.target.is_some_and(|t| same_point(&t, target)) {
            return false;
        }
        if let Some(d) = self.detour.take() {
            cat_log!(
                info,
                "nav",
                LogCat::Navigation,
                "recovery #{} called off: the walk's point changed",
                d.number
            );
        }
        self.target = Some(*target);
        self.detours = 0;
        self.said_gave_up = false;
        self.for_good = None;
        self.looked_round = false;
        true
    }

    /// A stuck at `here`: the latest stuck spot's count (`NoteStuckSpot`).
    fn note_spot(&mut self, here: &Position) {
        match self.spot.as_mut() {
            Some((at, hits)) if places::distance(at, here) <= SPOT_NEAR => *hits += 1,
            _ => self.spot = Some((*here, 1)),
        }
    }

    fn spot_hits(&self) -> u32 {
        self.spot.map_or(0, |(_, n)| n)
    }

    /// Every detour for the point tried, and no way back found: said once (`NotifyGaveUp`).
    fn gave_up(&mut self) {
        if std::mem::replace(&mut self.said_gave_up, true) {
            return;
        }
        let line = format!(
            "Navigation couldn't find a way back to its point after {} tries, so it goes on with the jump and the steps aside.",
            self.detours
        );
        cat_log!(info, "nav", LogCat::Navigation, "{line}");
        self.said.push(line);
    }

    /// The one line a detour ends with (`EndDetour`).
    fn end_detour(&mut self, result: &str, ok: bool, now: f64) {
        let Some(d) = self.detour.take() else {
            return;
        };
        let pass = if d.skipped {
            ", rejoining at the point after"
        } else {
            ""
        };
        cat_log!(
            info,
            "nav",
            LogCat::Navigation,
            "recovery #{} {} after {:.1} s: why {}{pass}; {} re-plans; result {result}",
            d.number,
            if ok { "OK" } else { "FAILED" },
            now - d.started,
            d.reason,
            d.replans,
        );
    }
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
        self.walks_line(frame, here, to, now) && !near_portal(&portals(frame), here, to)
    }

    /// Whether a route's leg from `here` to `to` goes straight. It is [`Self::goes_straight`]
    /// with no look at the portals. RynthAi steers a route's leg straight at its point whatever
    /// portals stand by and keeps off them only when it gets unstuck. A point beside a portal, as
    /// the Town Network's routes have, is then walked to and reached. Gone round, the journey
    /// can't end inside the portal's ring, the walk counts as stuck, and its steps can carry the
    /// body through the portal.
    #[must_use]
    pub fn leg_goes_straight(
        &self,
        frame: &HookFrame<'_>,
        here: &Position,
        to: &Position,
        now: f64,
    ) -> bool {
        self.walks_line(frame, here, to, now)
    }

    /// Whether the body walks the line from `here` to `to` and it passes no spot where walks keep
    /// snagging.
    fn walks_line(&self, frame: &HookFrame<'_>, here: &Position, to: &Position, now: f64) -> bool {
        let walks = frame.places.walkable(here, to).or_else(|| {
            let eye = |p: &Position| places::raised(p, places::SIGHT_HEIGHT);
            frame.places.sight(&eye(here), &eye(to))
        });
        walks == Some(true) && !self.snagged(here, to, now)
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
        if self.recovery.aim_at(&target) {
            // The straight look waits for the slide past the point before to end (RynthAi's
            // `_straightLookAt`): from inside it the walk on looks blocked.
            self.recovery.look_at = now + self.slide.look_after();
        }
        if let Some(r) = self.running.as_mut() {
            r.walk = Some(Escape {
                portals,
                ..Escape::default()
            });
        }
        replaced
    }

    /// The walk just started is a route's leg (see [`Nav::steer_as_route`]): it never gives up,
    /// and its steering is taken up afresh after a step.
    pub(super) fn walk_is_route(r: &mut Running) {
        let fresh = r.leg.clone();
        if let Some(e) = r.walk.as_mut() {
            e.route = true;
            e.fresh = fresh;
        }
    }

    /// What a walk on dungeon `block`'s floor map keeps out of besides the floors known to hurt:
    /// the cells a known hazard covers and the smaller spots, each `(x, y, z, radius)`. The ways
    /// back and the detours planned on it go round them as the patrol's own do.
    pub fn floor_hazards(
        &mut self,
        block: u16,
        cells: std::collections::BTreeSet<u32>,
        circles: Vec<(f64, f64, f64, f64)>,
        openings: std::collections::BTreeSet<u64>,
    ) {
        self.travel_out.push(TravelRequest::FloorHazards {
            block,
            cells,
            circles,
            openings,
        });
    }

    /// The route's leg just started is the dungeon patrol's own: a plain point it is stuck within
    /// [`PATROL_BLOCKED`] of is passed as blocked rather than climbed for with the ladder
    /// (RynthAi's `PatrolBlockedYd`, 2026-12-15). The player's own routes keep every point.
    pub fn pass_blocked_points(&mut self) {
        if let Some(e) = self.running.as_mut().and_then(|r| r.walk.as_mut()) {
            e.patrol = true;
        }
    }

    /// The route's leg just started goes round by a journey on foot from the start, which ends
    /// when it is stuck; the walk then goes on straight from there with its ladder. What a
    /// journey running is replaced with comes back.
    pub fn go_round(&mut self) -> Vec<crate::actions::Settled> {
        let Some(r) = self.running.take() else {
            return Vec::new();
        };
        let Goal::MoveTo {
            target: Anchor::Place(to),
            ..
        } = r.goal
        else {
            self.running = Some(r);
            return Vec::new();
        };
        if self
            .recovery
            .detour
            .as_ref()
            .is_some_and(|d| d.paused.is_some())
        {
            // A detour stopped for a fight goes on: the walk takes it up at its first frame.
            self.running = Some(r);
            return Vec::new();
        }
        if self.door_work.is_some_and(|w| w.stood) && r.opens.is_some() {
            // The door the walk before stood at holds this one too, as RynthAi's holds its
            // navigation whatever the route.
            let mut r = r;
            if let Some(e) = r.walk.as_mut() {
                e.round = true;
            }
            self.running = Some(r);
            return Vec::new();
        }
        self.park(r, to)
    }

    /// Put the walk `r` aside and go on by a journey on foot to `to`, ending when stuck: the
    /// walk is taken up again when the journey ends without arriving.
    fn park(&mut self, r: Running, to: Position) -> Vec<crate::actions::Settled> {
        let (plugin, id) = (r.plugin.clone(), r.id);
        // The walk's run is let go: the journey runs by its own keys, and stops to turn.
        if let Some(owner) = self.run_owner.clone() {
            self.let_go(&owner);
        }
        self.drop_held();
        let allow = TravelAllow {
            drops: !r.no_drops,
            ..detour()
        };
        let out = self.start_journey(&plugin, id, TravelTarget::Place(to), allow, false);
        if let Some(j) = self.journey.as_ref() {
            if r.leg.is_some() && self.unlock_doors {
                self.travel_out
                    .push(TravelRequest::Unlocks { id: j.travel });
            }
            self.parked = Some((j.travel, Box::new(r)));
        }
        out
    }

    /// The parked walk taken up again at `now`, as it set out but for the ladder's own state.
    fn take_up(&mut self, mut r: Running, now: f64, due: bool) {
        r.started = now;
        r.best = None;
        r.from = None;
        r.turned = None;
        r.door = None;
        if let Some(e) = r.walk.as_mut() {
            e.doing = None;
            e.off_since = None;
            e.due = due;
            if e.fresh.is_some() {
                r.leg.clone_from(&e.fresh);
            }
        }
        self.running = Some(r);
    }

    /// Every detour for the point used up, and stuck there again, since the last call: where.
    /// RynthAi's dungeon patrol and explore take it as a way they can't get through
    /// (`DetoursUsedUpAndStuck`).
    pub fn take_stuck_for_good(&mut self) -> Option<String> {
        self.recovery.for_good.take()
    }

    /// Stuck for good at `why`, for the tests of what hears of it.
    #[cfg(test)]
    pub(crate) fn stick_for_good(&mut self, why: &str) {
        self.recovery.for_good = Some(why.to_owned());
    }

    /// The lines for the chat since the last call.
    pub fn take_said(&mut self) -> Vec<String> {
        std::mem::take(&mut self.recovery.said)
    }

    /// Where the walk is and what it is doing, for the stuck lines (`StuckWhere`).
    fn stuck_where(&self, r: &Running, me: &Position, at: &Position) -> String {
        let (x, y, z) = (me.frame.origin.x, me.frame.origin.y, me.frame.origin.z);
        let moved = self
            .recovery
            .moved
            .map_or_else(|| "?".to_owned(), |(m, s)| format!("{m:.2}m/{s:.1}s"));
        format!(
            "cell={:08X} at=({x:.2},{y:.2},{z:.2}) heading={:.0} to=({:.2},{:.2},{:.2}) {:.1}m moved={moved} walk={}",
            me.cell.0,
            places::heading(me),
            at.frame.origin.x,
            at.frame.origin.y,
            at.frame.origin.z,
            places::ground_distance(me, at),
            if r.walk.as_ref().is_some_and(|e| e.route) {
                "route"
            } else {
                "walk"
            }
        )
    }

    /// One frame of a straight walk's getting unstuck, toward `at` from `me`
    /// (`UpdateWatchdog`, the recovery wait and `CheckOffTrack`).
    pub(super) fn recover(
        &mut self,
        r: &mut Running,
        frame: &mut HookFrame<'_>,
        me: &Position,
        at: &Position,
        now: f64,
    ) -> Recovered {
        let plugin = r.plugin.clone();
        self.recovery.seen = Some(*me);
        // The door that held it is done with: the walk goes round by its journey now.
        if r.walk
            .as_mut()
            .is_some_and(|e| std::mem::take(&mut e.round))
        {
            self.run(frame, &plugin, false);
            Self::let_go_of(frame, &mut self.held);
            for s in self.park(r.clone(), *at) {
                cat_log!(
                    warn,
                    "nav",
                    LogCat::Navigation,
                    "a way round replaced {s:?}"
                );
            }
            return Recovered::Journey;
        }
        // A detour stopped for a fight goes on, planned again when the fight took the body away.
        if let Some(d) = self.recovery.detour.as_mut() {
            if let Some((since, there)) = d.paused.take() {
                d.deadline += now - since;
                let moved = there.map_or(0.0, |p| places::ground_distance(&p, me));
                d.replanning = moved > REPLAN_MOVED;
                d.planned = false;
                cat_log!(
                    info,
                    "nav",
                    LogCat::Navigation,
                    "recovery #{} goes on after a stop{}",
                    d.number,
                    if d.replanning {
                        format!(", planned again from {moved:.0} m away")
                    } else {
                        String::new()
                    }
                );
                let rejoin = d.rejoin;
                self.run(frame, &plugin, false);
                Self::let_go_of(frame, &mut self.held);
                for s in self.park(r.clone(), rejoin) {
                    cat_log!(warn, "nav", LogCat::Navigation, "a detour replaced {s:?}");
                }
                if let (Some(d), Some(j)) = (self.recovery.detour.as_mut(), self.journey.as_ref()) {
                    d.travel = Some(j.travel);
                }
                return Recovered::Journey;
            }
        }
        // The watchdog: every few seconds, how far the body went while it ran.
        let due = r.walk.as_mut().is_some_and(|e| std::mem::take(&mut e.due));
        let mut stuck = false;
        if due {
            // The rung a detour left due takes this window: the next look is a full one on.
            self.recovery.watch = Some((*me, now));
            self.recovery.watch_next = now + WATCH_SECS;
        } else if now >= self.recovery.watch_next {
            let running =
                self.run_owner.as_deref() == Some(plugin.as_str()) && frame.places.autorun();
            let rec = &mut self.recovery;
            if let Some((was, t)) = rec.watch {
                if now - t <= 2.0 * WATCH_SECS && running {
                    let moved = places::ground_distance(&was, me);
                    rec.moved = Some((moved, now - t));
                    if moved < STUCK_METRES {
                        rec.stuck += 1;
                        stuck = true;
                    } else {
                        rec.stuck = 0;
                    }
                }
            }
            rec.watch = Some((*me, now));
            rec.watch_next = now + WATCH_SECS;
        }
        if stuck || due {
            return self.rung(r, frame, me, at, now, !due);
        }
        // The rung under way.
        match r.walk.as_ref().and_then(|e| e.doing) {
            Some(Move::Jump { since, leapt }) => {
                match leapt {
                    None if now - since >= JUMP_HOLD => {
                        frame.nav(NavRequest::Hold(NavKey::Jump, false));
                        self.held.retain(|k| *k != NavKey::Jump);
                        if let Some(e) = r.walk.as_mut() {
                            e.doing = Some(Move::Jump {
                                since,
                                leapt: Some(now),
                            });
                        }
                    }
                    Some(l) if now > l && self.held.contains(&NavKey::Forward) => {
                        self.set_held(frame, NavKey::Forward, false);
                    }
                    Some(l) if now - l >= JUMP_SETTLE => {
                        if let Some(e) = r.walk.as_mut() {
                            e.doing = None;
                        }
                    }
                    _ => {}
                }
                return Recovered::Busy;
            }
            Some(Move::Burst { until }) => {
                if now >= until {
                    // The step was running: it stops before the walk steers again.
                    self.run(frame, &plugin, false);
                    if let Some(e) = r.walk.as_mut() {
                        e.doing = None;
                        if e.fresh.is_some() {
                            r.leg.clone_from(&e.fresh);
                        }
                    }
                }
                return Recovered::Busy;
            }
            None => {}
        }
        // Off the route: far from its point, after being nearer, for a while.
        let off = places::ground_distance(me, at);
        let mut off_track = false;
        if let Some(e) = r.walk.as_mut() {
            if off <= OFF_TRACK {
                e.off_armed = true;
                e.off_since = None;
            } else if e.off_armed {
                let since = *e.off_since.get_or_insert(now);
                if now - since >= OFF_TRACK_SECS {
                    e.off_armed = false;
                    e.off_since = None;
                    off_track = true;
                }
            }
        }
        if off_track {
            let why = format!("off track, {off:.0} m from its point for {OFF_TRACK_SECS:.0} s");
            if self.start_detour(r, frame, me, at, why, true, now) {
                return Recovered::Journey;
            }
        }
        if self.straight_blocked(r, frame, me, at, now) {
            let why = "the straight walk to the point isn't clear".to_owned();
            if self.start_detour(r, frame, me, at, why, false, now) {
                return Recovered::Journey;
            }
        }
        Recovered::Steer
    }

    /// Whether a route's leg in a dungeon, looked at every [`STRAIGHT_LOOK_SECS`], finds its
    /// straight walk on to the point not clear, and is to go round at once rather than wait to be
    /// stuck (RynthAi, Crystalline on Mattekar, 2026-12-15: it ran into the wall beside a corner
    /// for the watchdog's 3 s and more). Once a point, and never the last detour, which is left to
    /// the ladder; a walk the frame can't tell about goes on.
    fn straight_blocked(
        &mut self,
        r: &Running,
        frame: &HookFrame<'_>,
        me: &Position,
        at: &Position,
        now: f64,
    ) -> bool {
        let rec = &mut self.recovery;
        if !r.walk.as_ref().is_some_and(|e| e.route)
            || now < rec.look_at
            || rec.looked_round
            || rec.detour.is_some()
            || rec.detours + 1 >= DETOURS
            || places::outdoors(me.cell)
            || frame.places.sealed(me.cell) != Some(true)
        {
            return false;
        }
        rec.look_at = now + STRAIGHT_LOOK_SECS;
        if frame.places.walkable(me, at) != Some(false) {
            return false;
        }
        rec.looked_round = true;
        true
    }

    /// The next rung of the ladder (`BeginRecovery`); `detour` when this rung may plan one.
    fn rung(
        &mut self,
        r: &mut Running,
        frame: &mut HookFrame<'_>,
        me: &Position,
        at: &Position,
        now: f64,
        detour: bool,
    ) -> Recovered {
        let plugin = r.plugin.clone();
        let route = r.walk.as_ref().is_some_and(|e| e.route);
        let where_ = self.stuck_where(r, me, at);
        // Stopped, before anything moves the character.
        self.run(frame, &plugin, false);
        self.set_turn(frame, None);
        if self.held.contains(&NavKey::Jump) {
            frame.nav(NavRequest::CancelJump);
            self.held.retain(|k| *k != NavKey::Jump);
        }
        self.set_held(frame, NavKey::Forward, false);
        if let Some(e) = r.walk.as_mut() {
            e.doing = None;
        }
        // The dungeon patrol's own plain point, a few metres off: passed as blocked.
        let d = places::ground_distance(me, at);
        if route
            && r.walk.as_ref().is_some_and(|e| e.patrol)
            && !r.leg.as_ref().is_some_and(RouteLeg::tight)
            && d <= PATROL_BLOCKED
        {
            cat_log!(
                info,
                "nav",
                LogCat::Navigation,
                "patrol waypoint is blocked {d:.1} m away, so it is passed | {where_}"
            );
            self.recovery.stuck = 0;
            return Recovered::Passed;
        }
        if self.recovery.stuck >= RESTART_AFTER {
            if !route {
                cat_log!(
                    info,
                    "nav",
                    LogCat::Navigation,
                    "stuck x{} after the whole ladder, so the walk fails | {where_}",
                    self.recovery.stuck
                );
                self.recovery.stuck = 0;
                return Recovered::Failed("stuck".into());
            }
            // Nothing shook it loose. A point is never passed over: the ladder starts over.
            cat_log!(
                info,
                "nav",
                LogCat::Navigation,
                "stuck x{} and still stuck, so the escapes start over | {where_}",
                self.recovery.stuck
            );
            self.recovery.stuck = 1;
        }
        let count = self.recovery.stuck.max(1);
        self.recovery.note_spot(me);
        self.note_snag(me, now);
        // A detour once the jump has failed, or at once where this spot keeps snagging.
        let hits = self.recovery.spot_hits();
        if detour && (count == 2 || (hits >= SPOT_REPEAT && count == 1)) {
            let why = if count == 1 {
                format!("stuck, this spot has snagged walks {hits} times")
            } else {
                "stuck, the jump didn't free it".to_owned()
            };
            if self.start_detour(r, frame, me, at, why, true, now) {
                cat_log!(
                    info,
                    "nav",
                    LogCat::Navigation,
                    "stuck x{count}: detour | {where_}"
                );
                return Recovered::Journey;
            }
        }
        if self.recovery.detour.is_none() && self.recovery.detours >= DETOURS && count >= 2 {
            self.recovery.for_good = Some(where_.clone());
        }
        if count <= 1 {
            let far = ahead(me, places::heading(me), JUMP_LENGTH);
            let clear = !crosses_trap(&self.walk_by, me, &far)
                && !r
                    .walk
                    .as_ref()
                    .is_some_and(|e| near_portal(&e.portals, me, &far))
                && !(r.no_drops && frame.places.ledge(me, &far) == Some(true));
            cat_log!(
                info,
                "nav",
                LogCat::Navigation,
                "stuck x{count}: jump {} | {where_}",
                if clear { "ahead" } else { "straight up" }
            );
            self.jump(r, frame, now, clear);
            return Recovered::Busy;
        }
        let facing = places::heading(me);
        let mut offset = match count {
            2 => SIDE_STEP,
            3 => -SIDE_STEP,
            _ => BACK_OUT,
        };
        // In a dungeon, a step straight into a wall or something placed is turned to where the
        // map has room.
        let pl = frame.places;
        if !places::outdoors(me.cell) && pl.sealed(me.cell) == Some(true) {
            if let Some((o, line)) = roomiest(facing, offset, |h| room(pl, me, h)) {
                cat_log!(
                    info,
                    "nav",
                    LogCat::Navigation,
                    "stuck x{count}: {line} | {where_}"
                );
                offset = o;
            }
        }
        // A step must not run the body into a portal, which fires at a touch.
        let (px, py, pz) = places::global(me);
        let near: Vec<(f64, f64, f64)> = r
            .walk
            .as_ref()
            .map(|e| e.portals.iter().map(places::global).collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .filter(|&(x, y, _)| ((x - px).powi(2) + (y - py).powi(2)).sqrt() <= PORTAL_RANGE)
            .collect();
        match portal_clear((px, py, pz), facing, offset, &near) {
            Err(portal) => {
                cat_log!(
                    info,
                    "nav",
                    LogCat::Navigation,
                    "stuck x{count}: every step runs at {portal}, so it jumps instead | {where_}"
                );
                self.jump(r, frame, now, false);
            }
            Ok((o, line)) => {
                if let Some(line) = line {
                    cat_log!(
                        info,
                        "nav",
                        LogCat::Navigation,
                        "stuck x{count}: {line} | {where_}"
                    );
                }
                cat_log!(
                    info,
                    "nav",
                    LogCat::Navigation,
                    "stuck x{count}: step {o:+.0} degrees for {BURST_SECS:.1} s | {where_}"
                );
                #[allow(clippy::cast_possible_truncation)]
                frame.nav(NavRequest::Heading(wrap(facing + o) as f32));
                self.run(frame, &plugin, true);
                if let Some(e) = r.walk.as_mut() {
                    e.doing = Some(Move::Burst {
                        until: now + BURST_SECS,
                    });
                }
            }
        }
        Recovered::Busy
    }

    /// Charges the jump, `ahead` or straight up. Forward pressed after the jump is only the way it
    /// leaps: the body stands while it charges.
    fn jump(&mut self, r: &mut Running, frame: &mut HookFrame<'_>, now: f64, ahead: bool) {
        self.press(frame, NavKey::Jump);
        if ahead {
            self.press(frame, NavKey::Forward);
        }
        if let Some(e) = r.walk.as_mut() {
            e.doing = Some(Move::Jump {
                since: now,
                leapt: None,
            });
        }
    }

    /// A detour back to the route for the walk `r` (`TryStartDetour`): `true` when one is
    /// under way, the walk parked until it ends. It may rejoin at the point after when
    /// `skip_ahead`.
    #[allow(clippy::too_many_arguments)]
    fn start_detour(
        &mut self,
        r: &Running,
        frame: &mut HookFrame<'_>,
        me: &Position,
        at: &Position,
        reason: String,
        skip_ahead: bool,
        now: f64,
    ) -> bool {
        if self.recovery.detours >= DETOURS {
            self.recovery.gave_up();
            return false;
        }
        self.recovery.detours += 1;
        self.recovery.number += 1;
        // The rejoin: the point, or the one after it when that is nearer and close along the
        // route. A point reached closely (a doorway, a jump) is never passed over.
        let next = r
            .leg
            .as_ref()
            .filter(|l| skip_ahead && l.runs_on())
            .and_then(RouteLeg::next)
            .filter(|n| places::ground_distance(at, n) <= REJOIN_AHEAD)
            .filter(|n| {
                places::ground_distance(me, n) < places::ground_distance(me, at) - REJOIN_BETTER
            });
        let (rejoin, skipped) = next.map_or((*at, false), |n| (n, true));
        let length = places::ground_distance(me, &rejoin);
        cat_log!(
            info,
            "nav",
            LogCat::Navigation,
            "recovery #{} started ({reason}){}; attempt {}/{DETOURS}",
            self.recovery.number,
            if skipped {
                ", rejoining at the point after"
            } else {
                ""
            },
            self.recovery.detours,
        );
        self.recovery.detour = Some(Detour {
            number: self.recovery.number,
            reason,
            rejoin,
            skipped,
            started: now,
            deadline: now + DETOUR_SECS + length * DETOUR_SECS_PER_METRE,
            travel: None,
            planned: false,
            replanning: false,
            best: f64::MAX,
            replans: 0,
            stalled: 0,
            paused: None,
        });
        let plugin = r.plugin.clone();
        self.run(frame, &plugin, false);
        Self::let_go_of(frame, &mut self.held);
        for s in self.park(r.clone(), rejoin) {
            cat_log!(warn, "nav", LogCat::Navigation, "a detour replaced {s:?}");
        }
        if let (Some(d), Some(j)) = (self.recovery.detour.as_mut(), self.journey.as_ref()) {
            d.travel = Some(j.travel);
        }
        true
    }

    /// A frame while a parked walk's journey runs: the body seen, and a detour past its
    /// deadline ended for the walk to go on (`TickDetour`'s deadline).
    pub(super) fn watch_parked(&mut self, frame: &HookFrame<'_>, now: f64) {
        self.recovery.clock = now;
        let Some(travel) = self.parked.as_ref().map(|(t, _)| *t) else {
            return;
        };
        if self.journey.as_ref().is_none_or(|j| j.travel != travel) {
            self.parked = None;
            return;
        }
        if let Some(me) = frame.places.player() {
            self.recovery.seen = Some(me);
        }
        let late = self
            .recovery
            .detour
            .as_ref()
            .is_some_and(|d| d.travel == Some(travel) && now > d.deadline);
        if late {
            self.cancel_parked(travel, "timed out", now);
        }
    }

    /// The time a detour stands at a locked door being unlocked is not its walk's.
    pub(super) fn keep_detour(&mut self, now: f64) {
        if let Some(d) = self.recovery.detour.as_mut() {
            d.deadline = d.deadline.max(now + DETOUR_SECS);
        }
    }

    /// End the parked walk's journey `travel` here, for `why`: the walk goes on.
    fn cancel_parked(&mut self, travel: u64, why: &str, now: f64) {
        self.journey = None;
        self.travel_out.push(TravelRequest::Cancel {
            id: travel,
            reason: why.to_owned(),
        });
        self.travel_letting_go = true;
        self.journey_ended(travel, why, now);
    }

    /// The journey `travel` planned its way: a detour's length, its deadline, and whether a plan
    /// again after a stop brought it any nearer (`ReplanDetour`).
    pub(super) fn journey_planned(&mut self, travel: u64, plan: &TravelPlan, now: f64) {
        let Some(d) = self
            .recovery
            .detour
            .as_mut()
            .filter(|d| d.travel == Some(travel) && !d.planned)
        else {
            return;
        };
        d.planned = true;
        let length = plan_length(plan);
        if !d.replanning {
            if d.best == f64::MAX {
                d.deadline = d.started + DETOUR_SECS + length * DETOUR_SECS_PER_METRE;
                d.best = length;
                cat_log!(
                    info,
                    "nav",
                    LogCat::Navigation,
                    "recovery #{} walks {length:.0} m",
                    d.number
                );
            }
            return;
        }
        let nearer = length <= d.best - REPLAN_NEARER;
        if !nearer && d.stalled >= MAX_STALLED {
            let why = format!(
                "out of re-plans ({} brought it no nearer than {:.0} m)",
                d.stalled, d.best
            );
            self.cancel_parked(travel, &why, now);
            return;
        }
        if nearer {
            d.best = length;
        } else {
            d.stalled += 1;
        }
        d.replans += 1;
        cat_log!(
            info,
            "nav",
            LogCat::Navigation,
            "recovery #{} planned again after a stop: {length:.0} m{}",
            d.number,
            if nearer {
                String::new()
            } else {
                format!(" (no nearer, {}/{MAX_STALLED})", d.stalled)
            }
        );
    }

    /// The journey `travel` arrived `distance` metres from its goal: a detour back on the route.
    /// A parked walk's journey that stopped more than [`ARRIVED_SHORT`] past the walk's reach, and
    /// past its sweep, was snapped short of a point no body can stand at: the walk goes on
    /// straight, a stuck there.
    /// `true` when the walk went on, and the journey's promise is the walk's.
    pub(super) fn journey_arrived(&mut self, travel: u64, distance: f64, now: f64) -> bool {
        let Some((_, walk)) = self.parked.take_if(|(t, _)| *t == travel) else {
            return false;
        };
        let detour = self
            .recovery
            .detour
            .as_ref()
            .is_some_and(|d| d.travel == Some(travel));
        let range = match walk.goal {
            Goal::MoveTo { range, .. } => range,
            _ => f64::INFINITY,
        };
        let sweep = walk.leg.as_ref().map_or(range, |l| l.sweep(range));
        if distance <= sweep.max(range + ARRIVED_SHORT) {
            if detour {
                self.recovery.end_detour("rejoined the route", true, now);
            }
            return false;
        }
        let line = format!("arrived {distance:.1} m from the point");
        cat_log!(
            info,
            "nav",
            LogCat::Navigation,
            "{line}, so the walk counts it a stuck"
        );
        if detour {
            self.recovery.end_detour(&line, false, now);
        }
        self.recovery.stuck += 1;
        self.take_up(*walk, now, true);
        true
    }

    /// The journey `travel` ended without arriving for `why`: a parked walk goes on straight,
    /// and a stuck there is the ladder's next rung at once. `true` when the walk went on, and
    /// the journey's promise is the walk's.
    pub(super) fn journey_ended(&mut self, travel: u64, why: &str, now: f64) -> bool {
        if matches!(why, "interrupted" | "dead" | "replaced" | "stopped") {
            // The player, a death or another movement: the walk ends with its journey.
            self.journey_stopped(travel);
            return false;
        }
        let Some((_, walk)) = self.parked.take_if(|(t, _)| *t == travel) else {
            return false;
        };
        let stuck = why == "stuck";
        let mut due = false;
        let state = self
            .recovery
            .detour
            .as_ref()
            .filter(|d| d.travel == Some(travel))
            .map(|d| (d.planned, d.replanning));
        match state {
            Some((false, true)) => {
                // `ReplanDetour` found nothing: the walk steers from here.
                let line = format!("planned again after a stop and found nothing ({why})");
                self.recovery.end_detour(&line, false, now);
            }
            Some((false, false)) => {
                // No way was found: the escapes take this window.
                let line = format!("no plan ({why}), using the escapes");
                self.recovery.end_detour(&line, false, now);
                if self.recovery.detours >= DETOURS {
                    self.recovery.gave_up();
                }
                due = true;
            }
            Some(_) => {
                let line = if stuck {
                    "stuck on the detour".to_owned()
                } else {
                    why.to_owned()
                };
                self.recovery.end_detour(&line, false, now);
                if stuck {
                    self.recovery.stuck += 1;
                    due = true;
                }
            }
            None if stuck => {
                // A leg that went round from the start: the ladder, from where it stands.
                self.recovery.stuck += 1;
                due = true;
            }
            None => {}
        }
        self.take_up(*walk, now, due);
        true
    }

    /// The journey `travel` was stopped or replaced from outside (a fight, the player): a detour
    /// it walked waits to go on where the walk is taken up again (`MarkDetourPaused`).
    pub(super) fn journey_stopped(&mut self, travel: u64) {
        if self.parked.take_if(|(t, _)| *t == travel).is_none() {
            return;
        }
        let (seen, now) = (self.recovery.seen, self.recovery.clock);
        if let Some(d) = self
            .recovery
            .detour
            .as_mut()
            .filter(|d| d.travel == Some(travel))
        {
            d.travel = None;
            d.paused = Some((now, seen));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.5
    }

    /// RynthAi's `PickRoomiestEscape` cases: a rung with room keeps its heading; one head-on into
    /// a wall turns to the heading with the most room when that is enough more.
    #[test]
    fn a_step_with_no_room_turns_to_the_side_with_the_most() {
        // Room enough its own way: kept.
        assert!(roomiest(0.0, SIDE_STEP, |_| Some(1.0)).is_none());
        // The map does not say: kept.
        assert!(roomiest(0.0, SIDE_STEP, |_| None).is_none());
        // Head-on into a wall to the right, open behind: turned to the back-out.
        let room = |h: f64| {
            Some(if near(h, 75.0) {
                0.2
            } else if near(h, 285.0) {
                0.6
            } else if near(h, 165.0) {
                2.0
            } else {
                1.0
            })
        };
        let (o, line) = roomiest(0.0, SIDE_STEP, room).expect("turned");
        assert!((o - BACK_OUT).abs() < 1e-9, "{o}");
        assert!(line.contains("+165"), "{line}");
        // Every way as tight: kept.
        assert!(roomiest(0.0, SIDE_STEP, |_| Some(0.3)).is_none());
        // Only a little more room elsewhere: kept.
        assert!(roomiest(0.0, SIDE_STEP, |h| Some(if near(h, 75.0) {
            0.2
        } else {
            0.6
        }))
        .is_none());
    }

    /// RynthAi's `EscapeOffsetClear` cases (`PatrolPortalTests`): a step toward a portal turns to
    /// the first heading that keeps off it, and one with every way blocked has none.
    #[test]
    fn a_step_keeps_off_the_portals_near() {
        let here = (0.0, 0.0, 0.0);
        assert_eq!(
            portal_clear(here, 0.0, SIDE_STEP, &[]),
            Ok((SIDE_STEP, None))
        );
        // A portal 4 m east, the step at +75 from north runs by it: the next heading, -75.
        let portal = [(4.0, 1.0, 0.0)];
        let (o, line) = portal_clear(here, 0.0, SIDE_STEP, &portal).expect("clear");
        assert!((o + SIDE_STEP).abs() < 1e-9, "{o}");
        assert!(line.is_some_and(|l| l.contains("portal")));
        // A portal on another floor does not count.
        let below = [(4.0, 1.0, -6.0)];
        assert_eq!(
            portal_clear(here, 0.0, SIDE_STEP, &below),
            Ok((SIDE_STEP, None))
        );
        // Standing in a ring of portals: none is clear.
        let ring: Vec<_> = (0..12)
            .map(|k| {
                let a = (f64::from(k) * 30.0).to_radians();
                (
                    3.0 * pyreal_primitives::num::math::sin(a),
                    3.0 * pyreal_primitives::num::math::cos(a),
                    0.0,
                )
            })
            .collect();
        assert!(portal_clear(here, 0.0, SIDE_STEP, &ring).is_err());
        // Already inside the keep-out: a step that comes no nearer is clear.
        let close = [(0.0, -2.0, 0.0)];
        assert_eq!(
            portal_clear(here, 0.0, SIDE_STEP, &close),
            Ok((SIDE_STEP, None))
        );
    }
}
