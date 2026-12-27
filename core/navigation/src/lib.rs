//! Navigation: a walkable route from one position to another, in a dungeon or outdoors, through
//! the right corridors and streets and around the objects in them.
//!
//! **Depends on** `pyreal-primitives` and `pyreal-physics` (its shapes, its walkable slope and, for
//! checking a route, its world). **Used by** the client runtime (`pyreal-client-runtime`: its
//! `--nav-proof` run and the places a world's server publishes, [`PlaceStore`]) and the map.
//!
//! **Must never** read the data files, touch a device or keep a clock: cells, land, buildings and
//! setups arrive through [`NavSource`], and time arrives as an argument.
//!
//! # How a route is made
//!
//! 1. **Region.** A dungeon's cells reachable from the start through their portals are one
//!    region; outdoors, a window of landblocks round both ends (with every interior its buildings
//!    open onto) is one. A region is built the first time a route needs it and kept until
//!    [`NavWorld::forget_landblock`]. Floors are sampled into standing places a quarter metre
//!    apart, the terrain adding one per column; a place is clear when the body standing there,
//!    raised by the height it steps over, keeps its radius plus a margin from every wall,
//!    ceiling, building, tree and static object (a building's shell only from outdoors, as it
//!    stops only a body standing outside it), and terrain too steep to stand on or under water
//!    is left out. The clear places are merged into patches: rectangles of places on one floor,
//!    each a step from the next, that a body walks straight across. See [`Region`].
//! 2. **Search.** A* over the patches, from the place on a patch's edge where the way enters it
//!    to the place it leaves from, stepping out to a neighbouring column only where the floor
//!    rises or falls no more than a step, and never cutting a corner. The patches round a door, a
//!    creature or an object in the way, and round the route's ends, are searched place by place.
//! 3. **Pull.** The chain of places is straightened into legs a body can walk in a straight line,
//!    and each corner is tried for how far a body may cut across it.
//! 4. **Check.** [`NavWorld::plan_checked`] walks every leg with the body's own movement
//!    ([`PhysicsWalker`]); a leg that fails is walked again through its places, and where that
//!    fails too, the places there are taken out and the route planned again.
//!
//! 5. **Rooms.** A dungeon's patches are grown into rooms on about one floor, in walking order from
//!    a start, and joined where a place of one steps into another: the [`RoomGraph`] a patrol
//!    visits, built a slice at a time by [`RoomBuild`].
//!
//! The work can be done a slice at a time: a [`Task`] (a route, or the region round a place) is
//! worked on with [`NavWorld::advance`] for as many units of work as the caller spends, so it can
//! be spread over frames or run whole on a thread of the caller's.
//!
//! Doors, creatures and other objects the world places come and go through
//! [`NavWorld::set_obstacle`]. A closed door is a gate the route may pass at a cost, with a
//! [`WaypointAction::OpenDoor`] before it; a locked one, and any solid object, is not passed; a
//! creature is passed only where there is no way round. The cells a house's barrier keeps the
//! body out of are handed over with [`NavWorld::set_fenced_cells`]: a route keeps the body clear
//! of a fenced land cell's edges and ends in no fenced cell. The barriers are built into the
//! outdoor windows they reach, so a window whose barriers change is built again.
//!
//! A route stays in one region: a dungeon and the outdoors are [`NoPath::Disconnected`] from each
//! other, and two ends farther apart than one window are [`NoPath::TooFar`]. A journey
//! ([`plan_journey`]) goes between regions by portals and recalls, and plans each walk in its
//! region when the body gets there. Its portals come from a [`PortalStore`]; a world that
//! publishes none has the list of its kind of server ([`portal_list()`]).

#![doc(html_no_source)]

pub mod cells;
mod door_openers;
pub mod dungeon;
mod export;
mod follow;
mod gridhash;
pub mod hubs;
mod journey;
mod land_areas;
mod land_way;
mod mesh;
pub mod passability;
mod path;
mod places;
mod portal_lists;
mod portals;
mod region;
pub mod requirement;
mod rooms;
mod search;
mod solids;
mod source;
mod task;
pub mod traits;
mod vmath;
mod walk;
mod world;

pub use door_openers::door_opener;
pub use export::{path_json, region_json, svg};
pub use follow::{FollowConfig, Follower, Steer};
pub use journey::{
    affordable_drop, fall_damage, land_realm, plan_journey, plan_journey_or_drop,
    plan_journey_with, plan_journey_with_drops, survivable_drop, unmeasured, CharacterState,
    DropLink, FallCost, HandBack, Journey, JourneyConfig, Leg, Realm, RecallGem, Teleport,
    WalkLength, COMMAND_SECONDS, FALL_POINT_SECONDS, GEM_SECONDS, GEM_WAIT_MOST, HARMLESS_LANDING,
    LEAST_FALL_DAMAGE, LEAST_JUMP_RISE,
};
pub use land_areas::{LandAreaBuild, LandAreas, LEAST_AREA, LEAST_WIDE};
pub use path::{global, global_distance};
pub use path::{End, NavPath, NoPath, Waypoint, WaypointAction};
pub use places::{
    KnownPlace, MarkKind, PlaceKind, PlaceMark, PlaceStore, PortalUseWatch, Sending, PLACES_VERSION,
};
pub use portal_lists::{portal_list, sender_list, PortalWorld};
pub use portals::{
    portal_place, EdgeSource, PortalEdge, PortalSighting, PortalStore, Recall, RecallEdge,
    RecallPlace, RecallTie, StoreError, TeleportOutcome, TeleportWatch, STORE_VERSION,
};
pub use region::{BuildReport, Place, Region};
pub use requirement::{PkStatus, Requirement};
pub use rooms::{NoRooms, Room, RoomBuild, RoomGraph, ROOM_LEAST, ROOM_REACH, ROOM_RISE};
pub use source::{
    Agent, LandNavSource, LandStatics, NavConfig, NavSource, NoLandStatics, StaticPlacement,
};
pub use task::{Done, Task, Want};
pub use traits::Trait;
pub use walk::{stand, CheckReport, PhysicsWalker, SegmentCheck, WalkOutcome, WalkerConfig};
pub use world::{fence_near_way, DoorState, NavWorld, Obstacle, ObstacleKind};
