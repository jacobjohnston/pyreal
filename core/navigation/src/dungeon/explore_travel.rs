//! The explore's part of the travel, ported from the parts of RynthAi's `RynthAiPlugin.DunExplore.cs`
//! that read the dungeon map (`ScanShutDoorsInto`, `ScanBlockersInto`, `MeasureDoorsBehind`,
//! `CloseStuckOpening`) and from `DungeonRouteMaker.TryBuildRoute` for a walk to a spot, which the
//! lever errand and the walk to a monster left use. The map is the travel's, so the controller
//! sends what it saw and this answers in one go: where each shut door and each thing in a doorway
//! stands on the map, the opening it was stuck in, the walk laid over the rooms not entered, and
//! the rooms behind each shut door. Places are metres in the landblock's own space.

use std::collections::BTreeSet;

use super::explore::{door_openings, doorway_at};
use super::explore_run::{DoorSighting, DunExploreRun, ExploreDoor, BLOCKER_IN_DOORWAY_METERS};
use super::graph::Graph;
use super::map::DungeonMap;
use super::order::fixed;
use super::pathfinder::{build_nav_route, cell_at_xyz, find_path, LaidRoute, PatrolLog};
use super::patrol::{
    build_dun_patrol, route_cells, try_get_dun_world, DunBuildRefusal, PatrolAsk, PatrolOutcome,
};
use super::stuck::try_find_stuck_opening;
use super::RouteShape;

/// A spot farther than this from its nearest cell, and on no cell's floor, isn't in the dungeon
/// (`PositionReachYd`, metres here as the original's are).
pub const POSITION_REACH_METERS: f64 = 30.0;

/// A door the scan saw shut, with why, to be placed in the opening it stands in.
#[derive(Debug, Clone, PartialEq)]
pub struct DoorCandidate {
    pub sighting: DoorSighting,
    pub why: String,
}

/// A thing the scan saw that may stand in a doorway the walk goes through.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockerCandidate {
    pub id: u32,
    pub name: String,
    /// Its object class as RynthAi names it, for the log.
    pub class: String,
    pub cell: u32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// The doorway a thing stands in: its cell pairs and the two cells it joins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockerDoorway {
    pub edges: BTreeSet<u64>,
    pub cell_a: u32,
    pub cell_b: u32,
}

/// A walk to a spot (`DunRouteBuild` of a position target).
#[derive(Debug, Clone, PartialEq)]
pub struct WalkTo {
    /// The character's place first and the spot last, walked once.
    pub route: LaidRoute,
    /// The cell each point stands in.
    pub cells: Vec<u32>,
    /// How far it is along the route, metres (`Yards`).
    pub metres: f64,
}

/// What the travel answers an explore with besides the walk.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExploreAnswer {
    /// The map was there to place the doors and things on. Without it nothing was placed, and
    /// the candidates are looked at again later.
    pub map_read: bool,
    /// Each candidate door's openings by id, empty for a door in none.
    pub doors_placed: Vec<(u32, BTreeSet<u64>)>,
    /// Each candidate thing's doorway by id, `None` for a thing in none.
    pub blockers_placed: Vec<(u32, Option<BlockerDoorway>)>,
    /// Every shut door, the new ones too, with the cells and rooms behind it measured on the
    /// walk's plan (`MeasureDoorsBehind`).
    pub doors: Vec<ExploreDoor>,
    /// The walk to the ask's spot, or why there is none.
    pub walk: Option<Result<WalkTo, String>>,
}

/// The explore's ask answered (the explore's share of `TryBuildDunPatrol`). The doors and things
/// seen are placed on the map first and their openings closed, then a walk stuck for good closes
/// what it was stuck at, then the walk is laid and the rooms behind each shut door measured. An
/// ask with a spot is answered with the walk to it instead.
#[must_use]
pub fn explore_outcome(
    ask: &PatrolAsk,
    map: Option<&DungeonMap>,
    surface_hazards: Option<&BTreeSet<u32>>,
) -> PatrolOutcome {
    let mut log = Vec::new();
    let mut answer = ExploreAnswer::default();
    if let Some(at) = ask.explore.as_ref().and_then(|e| e.target) {
        return walk_outcome(ask, map, surface_hazards, at);
    }
    let mut ask = ask.clone();
    let Some(e) = ask.explore.as_mut() else {
        return PatrolOutcome::refused(DunBuildRefusal::Other, "");
    };

    // The doors shut to the character and the things in doorways, placed on the map
    // (`ScanShutDoorsInto`, `ScanBlockersInto`).
    if let Some(m) = map {
        answer.map_read = true;
        for c in std::mem::take(&mut e.door_candidates) {
            let s = &c.sighting;
            let edges: BTreeSet<u64> = door_openings(
                &m.graph,
                Some(&m.geometry),
                s.cell,
                (s.x, s.y, s.z),
                s.facing,
            )
            .into_iter()
            .collect();
            if !edges.is_empty() {
                let mut door = ExploreDoor::named(s.id, &s.name);
                door.cell = s.cell;
                door.x = s.x;
                door.y = s.y;
                door.z = s.z;
                door.why.clone_from(&c.why);
                door.edges.clone_from(&edges);
                e.door_edges.extend(edges.iter().copied());
                e.doors.push(door);
            }
            answer.doors_placed.push((s.id, edges));
        }
        for b in std::mem::take(&mut e.blocker_candidates) {
            let (edges, dw) = doorway_at(
                &m.graph,
                &m.geometry,
                b.x,
                b.y,
                b.z,
                BLOCKER_IN_DOORWAY_METERS,
            );
            let placed = dw.filter(|_| !edges.is_empty()).map(|d| BlockerDoorway {
                edges: edges.iter().copied().collect(),
                cell_a: d.cell_a,
                cell_b: d.cell_b,
            });
            if let Some(p) = &placed {
                e.blocked_edges.extend(p.edges.iter().copied());
            }
            answer.blockers_placed.push((b.id, placed));
        }
    }

    // Stuck for good where the map says the way is open: closed with the things in doorways'
    // openings left out of the look (`CloseStuckOpening`).
    let mut stuck = None;
    if let Some(s) = ask.stuck.take() {
        let mut closed = ask.stuck_edges.clone();
        if let Some(e) = &ask.explore {
            closed.extend(e.blocked_edges.iter().copied());
        }
        let found = try_find_stuck_opening(
            &s.route,
            map,
            &closed,
            s.count,
            s.active_idx,
            s.cell,
            s.at,
            "DunNav-Explore",
            &s.things,
            &s.note,
            &mut log,
        );
        let Some(found) = found else {
            return PatrolOutcome {
                result: Err((DunBuildRefusal::Other, String::new())),
                log,
                cells: Vec::new(),
                stuck: None,
                explore: Some(answer),
                route: None,
            };
        };
        match &found.spot {
            Some(spot) => ask.stuck_spots.push(spot.clone()),
            None => ask.stuck_edges.extend(found.keys.iter().copied()),
        }
        stuck = Some(found);
    }

    let result = build_dun_patrol(&ask, map, surface_hazards, &mut log);
    let cells = route_cells(&result, map);
    // The rooms behind each shut door, on the plan just laid and the map's own graph.
    if let (Ok(b), Some(m), Some(e)) = (&result, map, ask.explore.as_ref()) {
        if !e.doors.is_empty() {
            let mut run = DunExploreRun::new(0);
            run.plan = b.plan.clone().unwrap_or_default();
            for d in &e.doors {
                run.shut(d.clone());
            }
            run.measure_doors_behind(&m.graph, b.start_cell, b.hazards.as_ref());
            answer.doors = run.doors.iter().cloned().collect();
        }
    }
    PatrolOutcome {
        result,
        log,
        cells,
        stuck,
        explore: Some(answer),
        route: None,
    }
}

/// The ask's walk to `at`, the shut doors' openings and the others the ask closes kept shut.
fn walk_outcome(
    ask: &PatrolAsk,
    map: Option<&DungeonMap>,
    surface_hazards: Option<&BTreeSet<u32>>,
    at: (f64, f64, f64),
) -> PatrolOutcome {
    let mut log = Vec::new();
    let w = match try_get_dun_world(
        ask,
        map,
        surface_hazards,
        "dunnav-explore",
        "DunNav-Explore",
        &mut log,
    ) {
        Ok(w) => w,
        Err(e) => {
            let mut o = PatrolOutcome::refused(e.0, &e.1);
            o.log = log;
            return o;
        }
    };
    let mut closed: BTreeSet<u64> = ask.stuck_edges.clone();
    if let Some(e) = &ask.explore {
        closed.extend(e.door_edges.iter().copied());
        closed.extend(e.blocked_edges.iter().copied());
    }
    let graph = if closed.is_empty() {
        w.graph.clone()
    } else {
        // ORDER-OK: lookup only.
        let set: std::collections::HashSet<u64> = closed.into_iter().collect();
        super::portals::without_openings(w.graph, &set, w.start_cell).into_owned()
    };
    let walk = walk_to_spot(
        &graph,
        w.geo,
        w.hazards.as_ref(),
        w.start_cell,
        (w.x, w.y, w.z),
        at,
    );
    PatrolOutcome {
        result: Err((DunBuildRefusal::Other, String::new())),
        log,
        cells: Vec::new(),
        stuck: None,
        explore: Some(ExploreAnswer {
            walk: Some(walk),
            ..ExploreAnswer::default()
        }),
        route: None,
    }
}

/// A number as `0.##` writes it.
fn short(v: f64) -> String {
    let t = fixed(v, 2);
    if t.contains('.') {
        t.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        t
    }
}

/// The walk from the character at `from` in `start_cell` to the spot `to` on the map
/// (`DungeonRouteMaker.TryBuildRoute` with a position target): the cell path through no hazard
/// cell, the points the dungeon's paths are laid with along it, and the spot last. The original
/// also bends the walk round any portal it passes, which this one leaves to the route walk.
///
/// # Errors
/// Why there is no walk there, as the original says it.
pub fn walk_to_spot(
    graph: &Graph,
    geo: Option<&super::geometry::DungeonGeometry>,
    hazards: Option<&BTreeSet<u32>>,
    start_cell: u32,
    from: (f64, f64, f64),
    to: (f64, f64, f64),
) -> Result<WalkTo, String> {
    if graph.is_empty() {
        return Err("this dungeon has no cells on the map".to_owned());
    }
    if !graph.contains_key(&start_cell) {
        return Err("can't place you on the dungeon map".to_owned());
    }
    let (gx, gy, gz) = to;
    let goal = cell_at_xyz(graph, geo, gx, gy, gz);
    let Some(gn) = graph.get(&goal).filter(|_| goal != 0) else {
        return Err("can't place that spot on the dungeon map".to_owned());
    };
    let off = ((gn.x - gx).powi(2) + (gn.y - gy).powi(2)).sqrt();
    let on_floor = geo.is_some_and(|g| g.on_cell_floor(goal, gx, gy, gz));
    if !on_floor && off > POSITION_REACH_METERS {
        return Err(format!(
            "({}, {}, {}) isn't inside this dungeon: its nearest cell is {} m away",
            short(gx),
            short(gy),
            short(gz),
            fixed(off, 0)
        ));
    }
    let target = format!(
        "({}, {}, {}) in cell {goal:08X}",
        short(gx),
        short(gy),
        short(gz)
    );
    let path = if goal == start_cell {
        vec![goal]
    } else {
        find_path(start_cell, goal, graph, hazards)
    };
    if path.is_empty() {
        let via_hazard = hazards.is_some_and(|h| !h.is_empty())
            && !find_path(start_cell, goal, graph, None).is_empty();
        return Err(format!(
            "{target} can't be walked to from here: {}",
            if via_hazard {
                "the only ways go through lava/acid cells, which routes keep out of"
            } else {
                "it is only reached by a drop (a jump down the macro cannot walk), or is not joined to where you stand"
            }
        ));
    }
    let mut log = PatrolLog::new();
    let mut route = LaidRoute::new(RouteShape::Once);
    let first = log.point(from.0, from.1, from.2, false);
    route.points.push(first);
    let laid = build_nav_route(
        &path,
        graph,
        gx,
        gy,
        geo,
        hazards,
        Some((from.0, from.1)),
        from.2,
        gz,
        &mut log,
    );
    for p in laid.points {
        let last = route.points.last().copied();
        let same = last.is_some_and(|q| (q.x - p.x).abs() < 1e-6 && (q.y - p.y).abs() < 1e-6);
        if !same {
            route.points.push(p);
        }
    }
    if route.points.len() == 1 {
        let end = log.point(gx, gy, gz, false);
        route.points.push(end);
    }
    let metres = route
        .points
        .windows(2)
        .map(|w| ((w[1].x - w[0].x).powi(2) + (w[1].y - w[0].y).powi(2)).sqrt())
        .sum();
    let cells = route
        .points
        .iter()
        .map(|p| super::pathfinder::cell_at(graph, geo, p))
        .collect();
    Ok(WalkTo {
        route,
        cells,
        metres,
    })
}
