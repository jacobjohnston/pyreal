//! What the patrol and the explore close when the character got stuck for good where the map
//! says the way is open (`TryFindStuckOpening` and `StuckSpot` in `RynthAiPlugin.DunExplore`).
//! The map is the cells' walls and openings only, so a thing spawned in an opening is not on it
//! and every detour planned on the map goes back through it. Once the navigation engine has used
//! up its detours, the opening the character was heading through is closed and the walk laid
//! round it. Stuck in a room away from that opening, the spot just ahead of it is walked round
//! instead, like a portal's circle. Places are metres in the landblock's own space.

use std::collections::BTreeSet;
// ORDER-OK: lookup only, the closed openings are asked, never walked.
use std::collections::HashSet;

use super::blocked::opening_pairs;
use super::graph::nearest_cell;
use super::map::DungeonMap;
use super::order::fixed;
use super::pathfinder::{cell_at, find_path, single, LaidRoute};
use super::portals::{without_openings, PatrolPortal};
use super::RouteShape;

/// Openings closed because the character couldn't get through them, at most this many a run
/// (`DunExploreMaxStuckOpenings`). The patrol counts its own the same way.
pub const DUN_EXPLORE_MAX_STUCK_OPENINGS: usize = 6;
/// Stuck for good farther than this from the doorway on its way, the thing in the way is where it
/// stands (`StuckAtDoorwayMeters`).
pub const STUCK_AT_DOORWAY_METERS: f64 = 3.0;
/// The spot walked round then is this far ahead of the character towards its waypoint
/// (`StuckSpotAhead`).
pub const STUCK_SPOT_AHEAD: f64 = 1.5;
/// The radius of the spot walked round (`StuckSpotRadius`).
pub const STUCK_SPOT_RADIUS: f64 = 1.0;
/// How far along the route the next waypoint in another cell is looked for
/// (`StuckLookAheadPoints`).
pub const STUCK_LOOK_AHEAD_POINTS: usize = 8;
/// A thing this close to a doorway's middle, level, stands in the doorway
/// (`BlockerInDoorwayMeters`).
pub const BLOCKER_IN_DOORWAY_METERS: f64 = 1.5;

/// What the client knows of a thing in the dungeon that could stand in a doorway, for the stuck
/// line. The caller gives the landscape objects in this landblock that are no creature, person,
/// door, portal, corpse, lifestone or pet (`CanBlockDoorway`).
#[derive(Debug, Clone, PartialEq)]
pub struct DoorwayThing {
    pub id: u32,
    pub name: String,
    /// Its object class as RynthAi names it, `Misc` and the like.
    pub class: String,
    /// Where it stands, metres in the landblock's space.
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// What a stuck character closes (`TryFindStuckOpening`'s outputs).
#[derive(Debug, Clone, PartialEq)]
pub struct StuckOpening {
    /// The opening's cell pairs not closed yet, every pair through the same gap.
    pub keys: BTreeSet<u64>,
    /// "cells A and B" for an opening, "a spot in cell C" for a spot.
    pub note: String,
    /// The names of the things standing in that doorway.
    pub in_doorway: Vec<String>,
    /// The spot ahead of the character to walk round, instead of an opening.
    pub spot: Option<PatrolPortal>,
}

/// Whether a running patrol stuck for good in `cell` closes what it is stuck in: the navigation
/// engine has used up every detour for the waypoint (`StuckForGood`), fewer than the most
/// openings are closed, and the character is in a dungeon cell of the patrol's landblock
/// (`TickDunPatrolHazardReroute`).
#[must_use]
pub fn may_close_stuck_opening(
    stuck_for_good: bool,
    openings_closed: usize,
    cell: u32,
    landblock: u16,
) -> bool {
    stuck_for_good
        && openings_closed < DUN_EXPLORE_MAX_STUCK_OPENINGS
        && cell >> 16 == u32::from(landblock)
        && cell & 0xFFFF >= 0x0100
}

/// The opening the character at `(x, y, z)` in `cell` was heading through when it got stuck for
/// good, the patrol or the explore (`TryFindStuckOpening`). That is the first step from its cell
/// towards the next point of `route` in another cell, looked for within eight points of
/// `active_idx`, through no opening of `closed`. Stuck in a room more than 3 m from that doorway,
/// or with the next points all in its cell, it is the spot just ahead of it. `None` when there is
/// nothing to close. `stuck_count` is the openings closed before, `things` what the client knows
/// that could stand in a doorway, and `stuck_note` the navigation engine's note of the stuck
/// (`LastStuckNote`). The lines go in `log`.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn try_find_stuck_opening(
    route: &LaidRoute,
    map: Option<&DungeonMap>,
    closed: &BTreeSet<u64>,
    stuck_count: usize,
    active_idx: usize,
    cell: u32,
    at: (f64, f64, f64),
    label: &str,
    things: &[DoorwayThing],
    stuck_note: &str,
    log: &mut Vec<String>,
) -> Option<StuckOpening> {
    if route.points.is_empty() {
        return None;
    }
    let map = map?;
    let graph = &map.graph;
    if graph.is_empty() {
        return None;
    }
    let geo = Some(&map.geometry);
    let (x, y, z) = at;
    let from = if graph.contains_key(&cell) {
        cell
    } else {
        nearest_cell(graph, x, y, Some(single(z))).filter(|&c| c != 0)?
    };

    // A circular route, the patrol, goes on past its end, and a once route, the explore, stops.
    let n = route.points.len();
    let at_idx = active_idx.min(n - 1);
    let circular = route.shape == RouteShape::Circular;
    let mut toward = 0;
    for k in 0..STUCK_LOOK_AHEAD_POINTS {
        if (circular && k >= n) || (!circular && at_idx + k >= n) {
            break;
        }
        let c = cell_at(graph, geo, &route.points[(at_idx + k) % n]);
        if c != 0 && c != from {
            toward = c;
            break;
        }
    }
    if toward == 0 {
        if let Some(found) = stuck_spot(
            route,
            at_idx,
            from,
            at,
            label,
            "with the next points in its cell too",
            stuck_note,
            log,
        ) {
            return Some(found);
        }
        log.push(format!(
            "{label}: stuck in cell {from:08X} with the next {STUCK_LOOK_AHEAD_POINTS} points in it too: nothing to close{stuck_note}"
        ));
        return None;
    }
    let path = if closed.is_empty() {
        find_path(from, toward, graph, None)
    } else {
        // ORDER-OK: lookup only.
        let set: HashSet<u64> = closed.iter().copied().collect();
        let open = without_openings(graph, &set, from);
        find_path(from, toward, &open, None)
    };
    if path.len() < 2 {
        return None;
    }
    let (a, b) = (path[0], path[1]);
    // Stuck in a room away from the doorway on its way, the thing in the way is where it stands.
    // A hall of 0x01F5 closed three openings one after another this way, stuck as before.
    if let Some(on_way) = map.geometry.try_get_doorway(a, b) {
        let door_dist = ((on_way.x - x).powi(2) + (on_way.y - y).powi(2)).sqrt();
        if door_dist > STUCK_AT_DOORWAY_METERS {
            let where_ = format!("{} m from the doorway on its way", fixed(door_dist, 0));
            if let Some(found) =
                stuck_spot(route, at_idx, from, at, label, &where_, stuck_note, log)
            {
                return Some(found);
            }
        }
    }
    // Every cell pair through that opening, or the walk laid again goes through the same gap.
    let keys: BTreeSet<u64> = opening_pairs(graph, geo, a, b)
        .into_iter()
        .filter(|k| !closed.contains(k))
        .collect();
    if keys.is_empty() {
        return None;
    }
    let note = format!("cells {a:08X} and {b:08X}");
    let twins = if keys.len() > 1 {
        format!(
            " and {} more cell pair(s) through the same opening",
            keys.len() - 1
        )
    } else {
        String::new()
    };
    let mut in_doorway = Vec::new();
    let seen = map
        .geometry
        .try_get_doorway(a, b)
        .map_or_else(String::new, |dw| {
            things_in_doorway(things, dw.x, dw.y, dw.z, &mut in_doorway)
        });
    log.push(format!(
        "{label}: stuck for good at ({},{},{}) heading for waypoint {at_idx} (cell {toward:08X}): closing the opening between {note}{twins} ({} closed){seen}{stuck_note}",
        fixed(x, 1),
        fixed(y, 1),
        fixed(z, 1),
        stuck_count + 1
    ));
    Some(StuckOpening {
        keys,
        note,
        in_doorway,
        spot: None,
    })
}

/// The spot just ahead of the character at `at` in `cell`, 1.5 m towards the point `at_idx` it
/// heads for and 1 m round, to walk round as a portal's circle is (`StuckSpot`). `None` with
/// that point on top of it.
#[allow(clippy::too_many_arguments)]
fn stuck_spot(
    route: &LaidRoute,
    at_idx: usize,
    cell: u32,
    at: (f64, f64, f64),
    label: &str,
    where_: &str,
    stuck_note: &str,
    log: &mut Vec<String>,
) -> Option<StuckOpening> {
    let (x, y, z) = at;
    let p = route.points[at_idx];
    let (tx, ty) = (p.x - x, p.y - y);
    let tl = (tx * tx + ty * ty).sqrt();
    if tl < 0.5 {
        return None;
    }
    let ahead = STUCK_SPOT_AHEAD.min(tl);
    let mut spot = PatrolPortal::new(
        0,
        "a spot it got stuck at",
        x + tx / tl * ahead,
        y + ty / tl * ahead,
        z,
    );
    spot.cell = cell;
    spot.radius = STUCK_SPOT_RADIUS;
    log.push(format!(
        "{label}: stuck for good at ({},{},{}) heading for waypoint {at_idx}, {where_}: walking round the spot ({},{}) {} m round it{stuck_note}",
        fixed(x, 1),
        fixed(y, 1),
        fixed(z, 1),
        fixed(spot.x, 1),
        fixed(spot.y, 1),
        fixed(STUCK_SPOT_RADIUS, 1)
    ));
    Some(StuckOpening {
        keys: BTreeSet::new(),
        note: format!("a spot in cell {cell:08X}"),
        in_doorway: Vec::new(),
        spot: Some(spot),
    })
}

/// For the stuck line, the things standing in the doorway whose middle is at `(dx, dy, dz)`,
/// within 3 m of it each way (`ThingsInDoorway`). The names of those within 1.5 m of its middle
/// go in `names`.
fn things_in_doorway(
    things: &[DoorwayThing],
    dx: f64,
    dy: f64,
    dz: f64,
    names: &mut Vec<String>,
) -> String {
    let mut parts = Vec::new();
    for t in things {
        let h = ((t.x - dx).powi(2) + (t.y - dy).powi(2)).sqrt();
        if h > 3.0 || (t.z - dz).abs() > 3.0 {
            continue;
        }
        parts.push(format!(
            "0x{:08X} '{}' ({}) {} m from its middle",
            t.id,
            t.name,
            t.class,
            fixed(h, 1)
        ));
        if h <= BLOCKER_IN_DOORWAY_METERS && !t.name.is_empty() && !names.contains(&t.name) {
            names.push(t.name.clone());
        }
    }
    if parts.is_empty() {
        "; nothing the client knows stands in it".to_owned()
    } else {
        let shown: Vec<String> = parts.into_iter().take(6).collect();
        format!("; in it: {}", shown.join(", "))
    }
}
