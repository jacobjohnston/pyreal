//! RynthAi's dungeon patrol and explore, ported from its `DungeonPathfinder` and the files round
//! it. A dungeon is read as RynthAi reads it: a graph of interior cells joined through their
//! portals ([`graph`]), the doorways, floors and walls of its drawn and collision polygons
//! ([`geometry`]), and the lava and acid floors it is told of ([`hazards`]). The patrol is a
//! circular route over the cells and the explore a walk through the rooms not yet entered, both
//! laid as route points for the ordinary route walk. Distances are metres in the landblock's own
//! space, x east, y north and z up, where RynthAi works in map coordinates and world units.

pub mod blocked;
pub mod camp;
pub mod camp_run;
#[cfg(test)]
mod camp_tests;
pub mod explore;
pub mod explore_run;
#[cfg(test)]
mod explore_tests;
pub mod explore_travel;
pub mod floor_map;
pub mod floor_patrol;
pub mod floor_way;
pub mod geometry;
pub mod graph;
pub mod hazards;
pub mod holes;
pub mod hunt;
pub mod hunt_travel;
pub mod known_hazards;
pub mod ledges;
pub mod map;
pub mod options;
pub mod order;
pub mod pathfinder;
pub mod patrol;
#[cfg(test)]
mod patrol_tests;
pub mod portals;
pub mod rooms;
pub mod route_maker;
pub mod straighten;
pub mod stuck;
pub mod sweep;

pub use blocked::{find_blocked_doorways, opening_pairs, BlockedDoorway};
pub use camp::{CampAnswer, CampAsk, CampPoint, CampSpot, CampSpotData, CampSpotKind};
pub use camp_run::{CampInput, CampOrder, CampRun, CampState};
pub use explore::{
    build_explore_route, door_openings, doorway_at, opening_key, reachable_cells,
    stacked_step_openings, ExplorePlan,
};
pub use explore_run::{DunExploreRun, DunExploreState, ExploreDoor, LeverErrand};
pub use explore_travel::{
    explore_outcome, walk_to_spot, BlockerCandidate, BlockerDoorway, DoorCandidate, ExploreAnswer,
    WalkTo,
};
pub use floor_map::{Avoid, CellFloor, FloorInput, FloorMap};
pub use floor_patrol::route_z;
pub use floor_way::{walk_on_floor, way_on_floor, FloorStep, FloorWay};
pub use geometry::{
    Doorway, DungeonGeometry, Opening, PlacedClass, PlacedInfo, PlacedObjectOptions, WallNear,
};
pub use graph::{build_graph, is_drop_edge, nearest_cell, Graph, Node};
pub use hunt::{DungeonHunt, HuntMonster};
pub use hunt_travel::{hunt_outcome, HuntAnswer, HuntAsk, HuntWalk};
pub use ledges::{close_ledges, find_ledges, DungeonLedge};
pub use map::{dungeon_map, DungeonMap, StaticMesh};
pub use pathfinder::{
    build_nav_route, build_patrol_route, find_dead_end_pockets, find_path, get_main_route_nodes,
    trim_dead_end_pockets, LaidRoute, PatrolLog, PatrolPoint, PatrolPointInfo,
};
pub use patrol::{
    try_build_dun_patrol, DunBuildRefusal, DunPatrolBuild, ExploreAsk, PatrolAsk, PatrolOutcome,
    StuckAsk,
};
pub use portals::{
    nearest_approach, portal_keep_out_radius, portal_lead_in, portal_walk_out, PatrolPortal,
    PortalAvoidance,
};
pub use rooms::{build_path_points, build_rooms, describe_patrol, DungeonRooms};
pub use route_maker::{
    DunRouteBuild, DunRouteInfo, DunTarget, DunTargetKind, DunWhere, InfoPoint, NavToAnswer,
    RouteAnswer, RouteAsk, RouteExtras, StepKind,
};
pub use straighten::straighten_walk;
pub use stuck::{try_find_stuck_opening, DoorwayThing, StuckOpening};

/// One point of a route the dungeon patrol or explore lays, in the landblock's space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NavPoint {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// A point centred in front of or beyond a narrow opening, so the character goes through
    /// straight: reached within a metre at most, and its corner never cut.
    pub doorway: bool,
}

impl NavPoint {
    /// A plain point.
    #[must_use]
    pub const fn at(x: f64, y: f64, z: f64) -> Self {
        Self {
            x,
            y,
            z,
            doorway: false,
        }
    }
}

/// How a laid route is walked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteShape {
    /// Round and round: the patrol.
    Circular,
    /// Once to its end: the explore.
    Once,
}

/// A route the dungeon patrol or explore lays.
#[derive(Debug, Clone, PartialEq)]
pub struct NavRoute {
    pub shape: RouteShape,
    pub points: Vec<NavPoint>,
}

impl NavRoute {
    /// An empty route of `shape`.
    #[must_use]
    pub const fn new(shape: RouteShape) -> Self {
        Self {
            shape,
            points: Vec::new(),
        }
    }
}
