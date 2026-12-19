//! How Hunting a route follows its points, as RynthAi's `NavigationEngine` does: the point a route
//! starts at, and starts at again when it is turned on; where it goes on after a fight or a loot
//! took the character away (its nearest point, and in a dungeon the route in sight first); the
//! stand after a teleport the route did not make itself; the points passed over because the
//! character already stands on them; and a route whose points all lie where it stands. Walk
//! lengths and straight walks come from the client's planner, asked in the background as the
//! outdoor hunt asks for its walks, and the route stands while it waits for them.

use std::sync::Arc;
use std::time::Duration;

use super::{
    off_leg, other_level, reached, Route, RouteKind, Sent, State, WalkSearch, Walked, WalksWanted,
    Waypoint,
};
use crate::action::{Action, ActionKind};
use crate::activity::Step;
use crate::command::Command;
use crate::world::{Observation, Place};
use pyreal_plugin_api::AutoDomain;

/// How long a follow route's follow runs before it is asked again (Follow and Assist's).
const FOLLOW_FOR: Duration = Duration::from_secs(600);
/// How long a follow route holds before it looks again for a character out of range.
const FOLLOW_LOOK: Duration = Duration::from_secs(1);

/// A pause that took the character this far or more, metres, has the route go on from its
/// nearest point (RynthAi's `ResumeMovedYards`).
const RESUME_MOVED: f32 = 10.0;
/// A pause that took it farther was a teleport, which the portal handling owns
/// (`ResumeTeleportYards`).
const RESUME_TELEPORT: f32 = 400.0;
/// A move farther than this from one tick to the next is a teleport, metres.
pub(super) const TELEPORT_JUMP: f32 = 50.0;
/// A position older than this says nothing of a jump: the route was not walking in between.
pub(super) const TELEPORT_TICK: Duration = Duration::from_secs(1);
/// How near a portal point the character went into portal space for the walk to have taken it
/// in, metres.
const WALKED_INTO: f32 = 10.0;
/// The start's pick indoors compares the walks to this many nearest points and the current one
/// (`WalkCandidates`).
const WALK_CANDIDATES: usize = 5;
/// How long the route stands for the walks or the sights it asked for before it goes on without
/// those not answered.
const LOOK_WAIT: Duration = Duration::from_secs(5);
/// The route in sight after a pause (`RejoinInSight`): legs into the point looked along back
/// along the route, and at most this much route behind it, metres. Only the legs next to the
/// point (RynthAi, Tusker Cave 0x5B46, 2026-12-14): 8 legs and 80 m back, 3 and 45 m on, was
/// often a few metres away in a straight line where a patrol goes in and out of a hub's side
/// rooms, so after each fight the character walked back onto an earlier leg and ran the loop of
/// side rooms again. RynthAi's 15 and 20 yards, in metres.
const IN_SIGHT_LEGS_BACK: usize = 2;
const IN_SIGHT_BACK: f32 = 13.7;
/// Legs out of the point looked along, passing over at most this much route before one starts.
const IN_SIGHT_LEGS_AHEAD: usize = 2;
const IN_SIGHT_AHEAD: f32 = 18.3;
/// A spot ahead costs this much of the route it passes over.
const IN_SIGHT_SKIP_COST: f32 = 0.5;
/// Spots along a leg this far apart, metres (and the one nearest the character).
const IN_SIGHT_STEP: f32 = 3.0;
/// Spots farther than this from the character are not tried, metres.
const IN_SIGHT_MOST: f32 = 60.0;
/// Straight walks tried at most, cheapest spot first.
const IN_SIGHT_TESTS: usize = 40;
/// A pause that moved the character less put nothing between it and the point, metres.
const IN_SIGHT_MOVED: f32 = 1.0;

/// A spot of the route to walk back to: on the leg from point `from` to point `rejoin`, `metres`
/// from the character, costing `cost`; `over` the points it passes over (one ahead), 0 for one on
/// a leg into the point (RynthAi's `InSightSpot`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct InSightSpot {
    pub spot: Place,
    pub from: usize,
    pub rejoin: usize,
    pub metres: f32,
    pub cost: f32,
    pub over: usize,
}

/// What the route does with the walks or sights it waits for.
#[derive(Debug, Clone)]
pub(super) enum Look {
    /// A pick of the point to go on from indoors, by the walks to the candidates; with none,
    /// the straight pick `fallback`. Back from a pause, the route in sight is looked at after.
    Pick {
        why: String,
        fallback: Option<(usize, &'static str)>,
        in_sight: Option<f32>,
    },
    /// Back from a pause in a dungeon: whether point `idx` has a straight walk to it.
    Target { moved: f32, idx: usize },
    /// It has none: which of `spots` have one.
    Spots {
        moved: f32,
        idx: usize,
        spots: Vec<InSightSpot>,
    },
}

/// Walks or sights asked of the client, and what they are for.
#[derive(Debug, Clone)]
pub(super) struct RouteLook {
    pub search: WalkSearch,
    pub look: Look,
}

/// A walk back to the route in sight under way: to `spot`, then on from point `rejoin`; it was
/// heading for point `idx`, and a change of that ends it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct InSightWalk {
    pub spot: Place,
    pub rejoin: usize,
    pub idx: usize,
}

/// A plain walk point's place (RynthAi's `IsPlainWaypoint`): none for a step.
pub(super) const fn plain(p: &Waypoint) -> Option<Place> {
    match p {
        Waypoint::Walk(q) | Waypoint::Doorway(q) => Some(*q),
        _ => None,
    }
}

/// A point the route walks to (RynthAi's `IsWalkTarget`): a plain one, or a jump's edge.
const fn walk_target(p: &Waypoint) -> Option<Place> {
    match p {
        Waypoint::Walk(q) | Waypoint::Doorway(q) | Waypoint::Jump { at: Some(q), .. } => Some(*q),
        _ => None,
    }
}

/// The point a route starts at when it is chosen (RynthAi's `StartsAtFirstPoint` and
/// `FindNearestWaypoint`): its first when walked once or with `resume_nearest` off, so the steps
/// it opens with are taken; else its plain point nearest `here` across the ground.
#[must_use]
pub(crate) fn first_point(route: &Route, here: Option<&Place>, resume_nearest: bool) -> usize {
    if !resume_nearest || route.kind == RouteKind::Once {
        return 0;
    }
    nearest_point(route, here)
}

/// The plain point nearest `here` across the ground, the first of equals; 0 with none
/// (RynthAi's `FindNearestWaypoint`).
fn nearest_point(route: &Route, here: Option<&Place>) -> usize {
    let Some(here) = here else { return 0 };
    route
        .points
        .iter()
        .enumerate()
        .filter_map(|(i, p)| plain(p).map(|q| (i, q.across(here))))
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        .map_or(0, |(i, _)| i)
}

/// The points a pick looks at, from where (RynthAi's `RepickNearestWaypoint`): a route walked
/// once from the point it is on, stopping at its next step; any other the whole route. `None`
/// when the route is on a step, which is kept.
fn pick_from(route: &Route, cur: Option<usize>) -> Option<(usize, bool)> {
    let cur = cur.filter(|&c| c < route.points.len());
    if let Some(c) = cur {
        plain(&route.points[c])?;
    }
    let once = route.kind == RouteKind::Once && cur.is_some();
    Some((if once { cur.unwrap_or(0) } else { 0 }, once))
}

/// The plain points from `from` on, a route walked once stopping at its next step.
fn plain_from(route: &Route, from: usize, once: bool) -> Vec<(usize, Place)> {
    let mut out = Vec::new();
    for (i, p) in route.points.iter().enumerate().skip(from) {
        match plain(p) {
            Some(q) => out.push((i, q)),
            None if once => break,
            None => {}
        }
    }
    out
}

/// The point after `idx` in the way the route runs, when the nearest spot of the route is on the
/// leg out of `idx` (the character has walked past it) rather than on the leg into it (RynthAi's
/// `PassedToward`). The point after must be a plain one, and a linear route at its end has no leg
/// ahead the way it goes. With no plain point before `idx` the leg in is the point itself.
#[must_use]
pub(crate) fn passed_toward(
    route: &Route,
    idx: usize,
    backward: bool,
    here: &Place,
) -> Option<usize> {
    let n = route.points.len();
    let (next, prev) = match route.kind {
        RouteKind::Circular => (Some((idx + 1) % n), Some((idx + n - 1) % n)),
        RouteKind::Linear if backward => (idx.checked_sub(1), Some(idx + 1)),
        _ => (Some(idx + 1), idx.checked_sub(1)),
    };
    let next = next.filter(|&j| j < n && j != idx)?;
    let a = route.points.get(idx).and_then(Waypoint::place).copied()?;
    let b = plain(&route.points[next])?;
    let leg_out = off_leg(here, &a, &b);
    let leg_in = prev
        .filter(|&j| j < n && j != idx)
        .and_then(|j| plain(&route.points[j]))
        .map_or_else(|| here.across(&a), |p| off_leg(here, &p, &a));
    (leg_out < leg_in).then_some(next)
}

/// The straight pick of the point to go on from at `here` (RynthAi's `RepickNearestWaypoint`
/// outdoors): the nearest plain point across the ground, or the one after it when the character
/// has already walked past it. `None` when the route keeps the point it is on (a step).
#[must_use]
pub(crate) fn pick_nearest(
    route: &Route,
    cur: Option<usize>,
    backward: bool,
    here: &Place,
) -> Option<(usize, &'static str)> {
    let (from, once) = pick_from(route, cur)?;
    let (best, _) = plain_from(route, from, once)
        .into_iter()
        .map(|(i, p)| (i, p.across(here)))
        .fold(None, |held: Option<(usize, f32)>, (i, d)| match held {
            Some((_, hd)) if hd <= d => held,
            _ => Some((i, d)),
        })?;
    Some(match passed_toward(route, best, backward, here) {
        Some(ahead) => (ahead, "the next after the nearest"),
        None => (best, "the nearest"),
    })
}

/// The points whose walks the pick indoors compares (RynthAi's `NearestOnFoot`): the
/// [`WALK_CANDIDATES`] plain ones nearest `here`, and the one the route is on.
fn walk_candidates(route: &Route, cur: Option<usize>, here: &Place) -> Vec<(usize, Place)> {
    let Some((from, once)) = pick_from(route, cur) else {
        return Vec::new();
    };
    let mut near: Vec<(usize, Place, f32)> = plain_from(route, from, once)
        .into_iter()
        .map(|(i, p)| (i, p, p.across(here)))
        .collect();
    near.sort_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)));
    let mut out: Vec<(usize, Place)> = near
        .iter()
        .take(WALK_CANDIDATES)
        .map(|&(i, p, _)| (i, p))
        .collect();
    if let Some(c) = cur.filter(|&c| c >= from) {
        if let Some(p) = route.points.get(c).and_then(plain) {
            if !out.iter().any(|(i, _)| *i == c) {
                out.push((c, p));
            }
        }
    }
    out
}

/// The spots the route in sight tries, cheapest first (RynthAi's `InSightSpots`): on each leg
/// into `idx` back along the route (the spot nearest `here` and one each [`IN_SIGHT_STEP`], the
/// point itself left out, its walk being the one that failed), costing their distance and the
/// route from them on to the point; and on the legs out of it, costing their distance and
/// [`IN_SIGHT_SKIP_COST`] of the route they pass over. Never past a step, never round a whole
/// loop, never on past a jump.
#[must_use]
pub(crate) fn in_sight_spots(
    route: &Route,
    idx: usize,
    backward: bool,
    here: &Place,
) -> Vec<InSightSpot> {
    let mut list = Vec::new();
    let n = route.points.len();
    let prev_of = |i: usize| match route.kind {
        RouteKind::Circular => Some((i + n - 1) % n),
        RouteKind::Linear if backward => Some(i + 1).filter(|&j| j < n),
        _ => i.checked_sub(1),
    };
    let next_of = |i: usize| match route.kind {
        RouteKind::Circular => Some((i + 1) % n),
        RouteKind::Linear if backward => i.checked_sub(1),
        _ => Some(i + 1).filter(|&j| j < n),
    };
    let mut r = idx;
    let mut along = 0.0;
    for _ in 0..IN_SIGHT_LEGS_BACK {
        if along > IN_SIGHT_BACK {
            break;
        }
        let Some(prev) = prev_of(r).filter(|&p| p != idx) else {
            break;
        };
        let (Some(a), Some(b)) = (
            walk_target(&route.points[prev]),
            walk_target(&route.points[r]),
        ) else {
            break;
        };
        add_leg_spots(&mut list, (a, b), (prev, r), along, 0, r == idx, here);
        along += a.across(&b);
        // A jump: its leg is the landing, not walked back past.
        if plain(&route.points[prev]).is_none() {
            break;
        }
        r = prev;
    }
    let mut cur = idx;
    let mut passed = 0.0;
    for k in 0..IN_SIGHT_LEGS_AHEAD {
        if passed > IN_SIGHT_AHEAD {
            break;
        }
        if matches!(route.points[cur], Waypoint::Jump { .. }) {
            break;
        }
        let Some(next) = next_of(cur).filter(|&j| j != idx) else {
            break;
        };
        let (Some(a), Some(b)) = (
            walk_target(&route.points[cur]),
            walk_target(&route.points[next]),
        ) else {
            break;
        };
        add_leg_spots(&mut list, (a, b), (cur, next), passed, k + 1, false, here);
        passed += a.across(&b);
        cur = next;
    }
    list.sort_by(|x, y| x.cost.total_cmp(&y.cost));
    list
}

/// The spots on the leg `a` to `b` (points `from` to `rejoin`): the one nearest `here` and one
/// each [`IN_SIGHT_STEP`] (RynthAi's `AddLegSpots`). Behind (`over` 0), `route_metres` is the
/// route from `b` on to the point; ahead, the route passed over before `a`.
fn add_leg_spots(
    list: &mut Vec<InSightSpot>,
    (a, b): (Place, Place),
    (from, rejoin): (usize, usize),
    route_metres: f32,
    over: usize,
    skip_end: bool,
    here: &Place,
) {
    let ahead = over > 0;
    let (ax, ay, az) = a.global();
    let (bx, by, bz) = b.global();
    let (hx, hy, _) = here.global();
    let (vx, vy) = (bx - ax, by - ay);
    let leg = (vx * vx + vy * vy).sqrt();
    let mut ts = Vec::new();
    if leg < 0.1 {
        ts.push(1.0);
    } else {
        ts.push((((hx - ax) * vx + (hy - ay) * vy) / (leg * leg)).clamp(0.0, 1.0));
        let mut d = 0.0;
        while d < leg {
            ts.push(d / leg);
            d += IN_SIGHT_STEP;
        }
        ts.push(1.0);
    }
    for t in ts {
        // The point itself, and an ahead leg's start, which is the leg before's end.
        if (skip_end && t > 1.0 - 1e-6) || (ahead && t < 1e-6) {
            continue;
        }
        let mut spot = a.offset(vx * t, vy * t);
        spot.z = az + (bz - az) * t;
        let metres = spot.across(here);
        if metres > IN_SIGHT_MOST {
            continue;
        }
        let cost = if ahead {
            metres + IN_SIGHT_SKIP_COST * (route_metres + t * leg)
        } else {
            metres + (1.0 - t) * leg + route_metres
        };
        list.push(InSightSpot {
            spot,
            from,
            rejoin,
            metres,
            cost,
            over,
        });
    }
}

/// A looping route whose points are all plain and all nearer `here` than `arrive`: there is
/// nowhere to go on to (RynthAi's `IsCampRoute`).
fn is_camp_route(route: &Route, here: &Place, arrive: f32) -> bool {
    matches!(route.kind, RouteKind::Circular | RouteKind::Linear)
        && route
            .points
            .iter()
            .all(|p| plain(p).is_some_and(|q| q.across(here) < arrive))
}

/// What the client found of a walk: its length, when it has one.
const fn length_of(w: Walked) -> Option<f32> {
    match w {
        Walked::Way { length, .. } => Some(length),
        Walked::NoWay | Walked::Unknown => None,
    }
}

impl State {
    /// Ask the client for the walks, or only the straight walks, to `to`, for `look`.
    fn look_for(
        &mut self,
        here: Place,
        to: Vec<(u32, Place)>,
        straight: bool,
        look: Look,
        now: Duration,
    ) {
        self.walk_searches += 1;
        self.route_look = Some(RouteLook {
            search: WalkSearch {
                wanted: WalksWanted {
                    search: self.walk_searches,
                    from: here,
                    to,
                    straight,
                },
                since: now,
                found: Vec::new(),
            },
            look,
        });
    }

    /// The route is turned on afresh, as RynthAi's macro start: a route not begun begins, and with
    /// Resume Nearest on the point to go on from is picked again (`ResumeFromNearestWaypoint`).
    pub(super) fn route_afresh(&mut self, here: Option<Place>, now: Duration) {
        self.gave_way_at = None;
        self.in_sight = None;
        self.route_look = None;
        let Some(route) = self.route.clone() else {
            return;
        };
        if self.finished || route.points.is_empty() {
            return;
        }
        if route.kind == RouteKind::Follow {
            self.next = Some(0);
            self.follow_wait = None;
            return;
        }
        if self.next.is_none() {
            self.begin_route(&route, here.as_ref());
        }
        // A start chosen for it (a dungeon patrol's, Go Here Next) is kept.
        if std::mem::take(&mut self.keep_start) {
            return;
        }
        if self.settings.resume_nearest {
            self.repick(here, "The macro started".to_owned(), None, now);
        }
    }

    /// The route begins at its start point, said.
    pub(super) fn begin_route(&mut self, route: &Route, here: Option<&Place>) -> usize {
        let i = if std::mem::take(&mut self.nearest_asked) {
            nearest_point(route, here)
        } else {
            first_point(route, here, self.settings.resume_nearest)
        };
        self.next = Some(i);
        self.note(format!(
            "Following {} from point {} of {}.",
            route.name,
            i + 1,
            route.points.len()
        ));
        i
    }

    /// Pick again the point to go on from at `here` (RynthAi's `RepickNearestWaypoint`): the
    /// nearest plain one, or the next after it when already walked past it. Indoors the walks to
    /// the few nearest are asked for and the shortest walk wins (`PickNearestByWalk`).
    /// `in_sight`, back from a pause, looks for the route in sight after.
    fn repick(&mut self, here: Option<Place>, why: String, in_sight: Option<f32>, now: Duration) {
        let Some(route) = self.route.clone() else {
            return;
        };
        let Some(here) = here else { return };
        if self.finished {
            return;
        }
        let straight = pick_nearest(&route, self.next, self.backward, &here);
        if straight.is_none() {
            if let Some(moved) = in_sight {
                self.rejoin_in_sight(here, moved, now);
            }
            return;
        }
        if here.indoors() {
            let to: Vec<(u32, Place)> = walk_candidates(&route, self.next, &here)
                .into_iter()
                .filter_map(|(i, p)| Some((u32::try_from(i).ok()?, p)))
                .collect();
            if !to.is_empty() {
                let look = Look::Pick {
                    why,
                    fallback: straight,
                    in_sight,
                };
                self.look_for(here, to, false, look, now);
                return;
            }
        }
        self.repicked(&route, &here, &why, straight);
        if let Some(moved) = in_sight {
            self.rejoin_in_sight(here, moved, now);
        }
    }

    /// The pick made: on from `pick`, said, when it is not the point the route is on.
    fn repicked(&mut self, route: &Route, here: &Place, why: &str, pick: Option<(usize, &str)>) {
        let Some((best, how)) = pick else { return };
        if Some(best) == self.next {
            return;
        }
        let metres = route.points[best]
            .place()
            .map_or(0.0, |p| p.across(here).round());
        self.note(format!(
            "{why}, so {} goes on from point {} of {}, {how} ({metres} metres off).",
            route.name,
            best + 1,
            route.points.len()
        ));
        self.next = Some(best);
        self.fails = 0;
        self.door = None;
        self.at_jump = false;
    }

    /// Back from a pause that began at `from` (RynthAi's `ResumeAfterPause`): taken
    /// [`RESUME_MOVED`] or more, and not farther than a teleport, the nearest point is picked again
    /// with Resume Nearest on (unless the route keeps its point); then, moved at all, the route
    /// in sight is looked for.
    pub(super) fn after_pause(&mut self, from: Place, here: Option<Place>, now: Duration) {
        let broke = self.in_sight.take().is_some();
        let Some(h) = here else { return };
        let moved = h.across(&from);
        if moved > RESUME_TELEPORT {
            return;
        }
        // A walk back to the route in sight that this pause broke into is looked at again from
        // here, however little it moved.
        let in_sight = (moved >= IN_SIGHT_MOVED || broke).then_some(moved);
        if self.settings.resume_nearest && moved >= RESUME_MOVED && !self.keep_point {
            let why = format!("Taken {} metres away by a fight or a loot", moved.round());
            self.repick(here, why, in_sight, now);
        } else if let Some(moved) = in_sight {
            self.rejoin_in_sight(h, moved, now);
        }
    }

    /// In a dungeon, back from a pause: whether the point it heads for has a straight walk to it
    /// is asked, and with none the route in sight is looked for (RynthAi's `RejoinInSight`).
    fn rejoin_in_sight(&mut self, here: Place, moved: f32, now: Duration) {
        let Some(route) = self.route.clone() else {
            return;
        };
        let Some(idx) = self.next.filter(|&i| i < route.points.len()) else {
            return;
        };
        let Some(target) = walk_target(&route.points[idx]) else {
            return;
        };
        if !self.in_dungeon(&here) {
            return;
        }
        self.look_for(
            here,
            vec![(0, target)],
            true,
            Look::Target { moved, idx },
            now,
        );
    }

    /// The walks or sights asked for are in, or waited for long enough: what they were for done.
    fn resolve_look(&mut self, here: Option<Place>, now: Duration) {
        let Some(RouteLook { search, look }) = self.route_look.take() else {
            return;
        };
        let found = |id: u32| search.found.iter().find(|(i, _)| *i == id).map(|(_, w)| *w);
        let Some(route) = self.route.clone() else {
            return;
        };
        match look {
            Look::Pick {
                why,
                fallback,
                in_sight,
            } => {
                let mut best: Option<(usize, f32)> = None;
                for (id, _) in &search.wanted.to {
                    let i = usize::try_from(*id)
                        .ok()
                        .filter(|&i| i < route.points.len());
                    if let (Some(i), Some(len)) = (i, found(*id).and_then(length_of)) {
                        if best.is_none_or(|(_, b)| len < b) {
                            best = Some((i, len));
                        }
                    }
                }
                let at = here.unwrap_or(search.wanted.from);
                match best {
                    Some((i, len)) => {
                        let how = format!("the nearest on foot, a {} metre walk", len.round());
                        self.repicked(&route, &at, &why, Some((i, &how)));
                    }
                    None => self.repicked(&route, &at, &why, fallback),
                }
                if let Some(moved) = in_sight {
                    self.rejoin_in_sight(at, moved, now);
                }
            }
            Look::Target { moved, idx } => {
                // A clear walk, or the map can't say: on to the point as before.
                if found(0) != Some(Walked::NoWay) || self.next != Some(idx) {
                    return;
                }
                let Some(at) = here else { return };
                let spots = in_sight_spots(&route, idx, self.backward, &at);
                let to = spots
                    .iter()
                    .take(IN_SIGHT_TESTS)
                    .enumerate()
                    .filter_map(|(k, s)| Some((u32::try_from(k).ok()?, s.spot)))
                    .collect::<Vec<_>>();
                if to.is_empty() {
                    self.no_spot_in_sight(&route, idx);
                    return;
                }
                self.look_for(at, to, true, Look::Spots { moved, idx, spots }, now);
            }
            Look::Spots { moved, idx, spots } => {
                if self.next != Some(idx) {
                    return;
                }
                let pick = spots
                    .iter()
                    .take(IN_SIGHT_TESTS)
                    .enumerate()
                    .find(|(k, _)| {
                        u32::try_from(*k).is_ok_and(|k| found(k).and_then(length_of).is_some())
                    });
                let Some((_, f)) = pick else {
                    self.no_spot_in_sight(&route, idx);
                    return;
                };
                self.walk_in_sight(&route, idx, *f, moved);
            }
        }
    }

    /// No spot of the route near point `idx` is in sight: the walk there goes by the map's way.
    fn no_spot_in_sight(&mut self, route: &Route, idx: usize) {
        self.details.push(format!(
            "Back from a pause, point {} of {} has no straight walk to it and no spot of the route near it is in sight: the walk there goes round.",
            idx + 1,
            route.name
        ));
    }

    /// The cheapest spot in sight `f`: on the route there already, on from its leg's end; else
    /// walked to first.
    fn walk_in_sight(&mut self, route: &Route, idx: usize, f: InSightSpot, moved: f32) {
        let over = match f.over {
            0 => String::new(),
            1 => format!(", passing over point {}", idx + 1),
            n => format!(
                ", passing over points {} to {} ({n} points)",
                idx + 1,
                f.from + 1
            ),
        };
        if f.metres < self.settings.arrive {
            if f.rejoin != idx {
                self.note(format!(
                    "Back from a pause, point {} has no straight walk to it, but the route is here: on from point {}{over}.",
                    idx + 1,
                    f.rejoin + 1
                ));
                self.next = Some(f.rejoin);
            }
            return;
        }
        self.note(format!(
            "Back from a pause that moved {} metres, point {} has no straight walk to it: walking {} metres to the route in sight first, then on from point {} of {}{over}.",
            moved.round(),
            idx + 1,
            f.metres.round(),
            f.rejoin + 1,
            route.name
        ));
        self.in_sight = Some(InSightWalk {
            spot: f.spot,
            rejoin: f.rejoin,
            idx,
        });
    }

    /// Global teleport watch, each tick the route is on (RynthAi's teleport detection outside the
    /// route's own portal and recall points): out of portal space, or a move of more than
    /// [`TELEPORT_JUMP`] since the last tick, stands the route for the post-portal delay, and the
    /// first leg after turns in place first. RynthAi watches only while it navigates; watched
    /// every tick, a fight's chase never moves that far between two.
    pub(super) fn watch_teleport(&mut self, w: &Observation, now: Duration) {
        if self.pts.owns_teleport() || matches!(self.sent, Some(Sent::Portal | Sent::Recall)) {
            // The route's own portal or recall: its handling owns the teleport.
            self.seen_at = None;
            self.portal_seen = false;
            self.space_from = None;
            return;
        }
        if w.portal_space {
            if !self.portal_seen {
                self.space_from = self.seen_at.map(|(at, _)| at);
            }
            self.portal_seen = true;
            self.seen_at = None;
            return;
        }
        let before = self.seen_at.map(|(at, _)| at);
        let jumped = match (self.seen_at, w.position) {
            (Some((was, at)), Some(h)) => {
                now.saturating_sub(at) <= TELEPORT_TICK && h.across(&was) > TELEPORT_JUMP
            }
            _ => false,
        };
        if let Some(h) = w.position {
            self.seen_at = Some((h, now));
        }
        let exited = std::mem::take(&mut self.portal_seen);
        if exited || jumped {
            let from = if exited {
                self.space_from.take()
            } else {
                before
            };
            self.walked_into_portal(from);
            self.settle_until = Some(now + self.settings.post_portal);
            self.gave_way_at = None;
            self.details.push(format!(
                "A teleport ({}): the route stands {} seconds.",
                if exited {
                    "out of portal space"
                } else {
                    "a jump"
                },
                self.settings.post_portal.as_secs_f32()
            ));
        }
    }

    /// A teleport from `from` beside the portal point walked to, or the one next after the point
    /// walked to: the walk took the character into the portal before the point used it, so the
    /// route goes on after that point once it has stood.
    fn walked_into_portal(&mut self, from: Option<Place>) {
        let (Some(from), Some(route), Some(i)) = (from, self.route.clone(), self.next) else {
            return;
        };
        let n = route.points.len();
        let after = match route.kind {
            RouteKind::Linear if self.backward => i.checked_sub(1),
            RouteKind::Circular => Some((i + 1) % n),
            _ => Some(i + 1).filter(|k| *k < n),
        };
        let Some(k) = [Some(i), after].into_iter().flatten().find(|k| {
            matches!(&route.points[*k], Waypoint::Portal { at, .. } if at.across(&from) <= WALKED_INTO)
        }) else {
            return;
        };
        self.next = Some(k);
        self.pts.walked_through(Arc::clone(&route), k);
        self.details.push(format!(
            "The walk went into the portal of point {}, so the route goes on after it.",
            k + 1
        ));
    }

    /// The stand after a teleport: answers the step while it stands, and the tick it ends.
    fn teleport_stand<C: From<Command>>(
        &mut self,
        w: &Observation,
        now: Duration,
    ) -> Option<Step<C>> {
        if w.portal_space {
            return Some(Step::Working);
        }
        let until = self.settle_until?;
        if now <= until {
            self.say("Standing a moment after a teleport.", false);
            return Some(Step::Working);
        }
        self.settle_until = None;
        self.post_teleport = true;
        Some(Step::Working)
    }

    /// The route's own turn before its point is walked to: the stand after a teleport, the pick
    /// after a pause, the walks waited for, and a walk back to the route in sight. Answers the
    /// step when one of them has it.
    pub(super) fn route_turn<C: From<Command>>(
        &mut self,
        w: &Observation,
        now: Duration,
    ) -> Option<Step<C>> {
        self.here = w.position;
        if !self.pts.owns_teleport() {
            if let Some(step) = self.teleport_stand(w, now) {
                return Some(step);
            }
        }
        if let Some(from) = self.gave_way_at.take() {
            self.at_jump = false;
            self.after_pause(from, w.position, now);
        }
        if let Some(look) = &self.route_look {
            let done = look.search.answered() || now.saturating_sub(look.search.since) > LOOK_WAIT;
            if !done {
                self.say("Looking for the way back to the route.", false);
                return Some(Step::Working);
            }
            self.resolve_look(w.position, now);
            if self.route_look.is_some() {
                return Some(Step::Working);
            }
        }
        let walk = self.in_sight?;
        if self.next != Some(walk.idx) {
            self.in_sight = None;
            return None;
        }
        if reached(&walk.spot, w.position.as_ref(), self.settings.arrive) {
            self.in_sight = None;
            self.next = Some(walk.rejoin);
            self.fails = 0;
            return Some(Step::Working);
        }
        let metres = w.position.map_or(30.0, |h| h.distance(&walk.spot));
        let n = self.route.as_ref().map_or(0, |r| r.points.len());
        self.say(
            format!(
                "Walking back to the route in sight, then on from point {} of {n}.",
                walk.rejoin + 1
            ),
            false,
        );
        let step = self.walk_round(
            w.position,
            walk.spot,
            self.settings.arrive,
            metres,
            "walking back to the route in sight",
        );
        self.sent = Some(Sent::InSight);
        Some(step)
    }

    /// A walk back to the route in sight that did not get there: the route goes on as before.
    pub(super) fn in_sight_failed(&mut self) {
        self.in_sight = None;
    }

    /// A route whose points all lie where the character stands is stood on (RynthAi's
    /// `HoldAtCampRoute`): advancing there would only run past its point and back. Answers the
    /// step while it holds.
    pub(super) fn camp_hold<C: From<Command>>(
        &mut self,
        route: &Route,
        here: Option<Place>,
        at: &Place,
        arrive: f32,
    ) -> Option<Step<C>> {
        let h = here?;
        if h.across(at) < arrive && is_camp_route(route, &h, arrive) {
            self.say(format!("Standing at {}'s only spot.", route.name), false);
            if !std::mem::replace(&mut self.camp_said, true) {
                self.note(format!(
                    "All of {}'s points are where you stand, so it holds here.",
                    route.name
                ));
            }
            return Some(Step::Working);
        }
        self.camp_said = false;
        None
    }

    /// After going on to the next point, the plain points the character already stands on are
    /// passed over in one go (RynthAi's dense-waypoint skip): never a step, never more than a lap.
    pub(super) fn skip_in_reach(&mut self, route: &Route, old: usize) {
        let Some(here) = self.here else { return };
        if self.next == Some(old) || self.finished {
            return;
        }
        let budget = route.points.len().saturating_sub(1).min(4096);
        let mut skipped = 0;
        while skipped < budget {
            let Some(i) = self.next else { break };
            let reach = match route.points.get(i) {
                Some(Waypoint::Walk(p)) => (p, self.settings.arrive),
                Some(Waypoint::Doorway(p)) => (p, self.settings.arrive.min(1.0)),
                _ => break,
            };
            // Right above or below on another floor: still to be walked to (`OtherLevel`).
            if reach.0.across(&here) >= reach.1 || other_level(&here, reach.0) {
                break;
            }
            if !self.step_on(route) || self.next == Some(i) {
                break;
            }
            skipped += 1;
            if self.finished {
                break;
            }
        }
        if skipped > 0 {
            self.details.push(format!(
                "Passed over {skipped} point(s) of {} already within reach: now on point {}.",
                route.name,
                self.next.map_or(0, |i| i + 1)
            ));
        }
    }

    /// One tick of a follow route (RynthAi's `FollowTarget` for a follow-type route file): its
    /// character by the id it was saved with, else found by name among the characters the client
    /// knows (an id from another session can differ), followed to within the arrive distance.
    /// A character out of range holds the route where it stands and is looked for again a second
    /// later.
    pub(super) fn follow<C: From<Command>>(
        &mut self,
        route: &Route,
        w: &Observation,
        now: Duration,
    ) -> Step<C> {
        let Some(Waypoint::Follow { name, id }) = route.points.first() else {
            return Step::Done("the follow route names no one".into());
        };
        if self.follow_wait.is_some_and(|t| now < t) {
            return Step::Working;
        }
        self.follow_wait = None;
        let by_name = w.party.as_deref().and_then(|p| {
            p.mates
                .iter()
                .find(|m| m.in_view && m.name.eq_ignore_ascii_case(name))
                .and_then(|m| m.id)
        });
        let Some(object) = by_name.or((*id != 0).then_some(*id)) else {
            self.follow_lost("lost", now);
            return Step::Working;
        };
        self.sent = Some(Sent::Follow);
        self.say(format!("Following {name}."), false);
        Step::Act(
            Action::command(
                ActionKind::Move,
                Some(AutoDomain::Nav),
                C::from(Command::Follow {
                    object,
                    range: self.settings.arrive,
                }),
                format!("following {name}"),
            )
            .with_timeout(FOLLOW_FOR),
        )
    }

    /// A follow route's follow ended without its character: held a second, then looked for again.
    pub(super) fn follow_lost(&mut self, why: &str, now: Duration) {
        let name = match self.route.as_deref().and_then(|r| r.points.first()) {
            Some(Waypoint::Follow { name, .. }) => name.clone(),
            _ => return,
        };
        if why == "lost" || why == "no_target" {
            self.say(format!("Following {name}: out of range."), false);
        } else {
            self.say(format!("Following {name}: {why}."), false);
        }
        self.follow_wait = Some(now + FOLLOW_LOOK);
    }
}
