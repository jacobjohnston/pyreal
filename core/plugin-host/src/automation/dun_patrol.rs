//! RynthAi's Dungeon Patrol run in the game, ported from the controller in `RynthAiCommands`
//! (`BuildDunPatrol`, `TickDunPatrolHazardReroute`, `TickPatrolFollow`, `PatrolReplacementName`)
//! and the portals and hazard sightings round it (`RynthAiPlugin.PatrolPortals` and the hazard
//! part of `WorldObjectCache`). The travel lays the patrol off the frame from what is gathered
//! here, and the answer goes in as the route Hunting a route walks, round and round from the point
//! the build chose. The patrol is laid again when a hazard is sighted, when its settings change and
//! stay put for a second, when a portal comes into view and when the walk is stuck for good, and it
//! follows the character into another dungeon. It stands down when another route takes its place
//! and waits while the run or the route walk is off. Places are metres in the landblock's space.

use crate::trace::cat_log;
use pyreal_plugin_api::LogCat;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pyreal_automation::{Place, Route, RouteKind, Waypoint};
use pyreal_navigation::dungeon::explore_run::{
    is_door_object, is_puzzle_gate_wcid, shut_door_why, DoorSighting,
};
use pyreal_navigation::dungeon::hazards::{DungeonHazardSurfaces, HazardSet, HazardStore};
use pyreal_navigation::dungeon::known_hazards::{
    HazardWorld, KnownHazard, LearnedHazards, FLOOR_REACH, HURT_REACH,
};
use pyreal_navigation::dungeon::options::{
    DungeonPatrolOptions, PatrolCoverage, PatrolSettingsWatch,
};
use pyreal_navigation::dungeon::patrol::PATROL_OFF_MESSAGE;
use pyreal_navigation::dungeon::stuck::may_close_stuck_opening;
use pyreal_navigation::dungeon::{
    nearest_approach, portal_keep_out_radius, DoorwayThing, DunBuildRefusal, DunPatrolBuild,
    LaidRoute, PatrolAsk, PatrolOutcome, PatrolPortal, StuckAsk,
};

use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_plugin_api::BotFeature;

use super::hunt::WhereToHunt;

/// What the patrol's route is called, as the route list shows it.
pub const ROUTE_NAME: &str = "Dungeon patrol";

/// Sent to another dungeon by a death this recently, the patrol does not follow unless Keep
/// Hunting After Death is on (`PatrolFollowDeathMs`).
pub const PATROL_FOLLOW_DEATH_MS: i64 = 120_000;

/// A running patrol looks for portals it doesn't know this often (`PatrolPortalCheckMs`).
pub const PATROL_PORTAL_CHECK_MS: i64 = 1000;

/// A running patrol looks at the doors in view this often: a lever's door shut, a shut one open
/// (`TickPatrolDoors`).
pub const PATROL_DOORS_LOOK_MS: i64 = 1000;

/// A lever's door the lap comes this near, metres, is one the lap goes through
/// (`LeverDoorOnTheLap`).
pub const PATROL_DOOR_NEAR: f64 = 2.0;

/// A remembered portal whose cell the character stands in, this close across the ground
/// (`PatrolPortalGoneMeters`) ...
pub const PATROL_PORTAL_GONE_METERS: f64 = 60.0;

/// ... that the client hasn't got for this long is gone (`PatrolPortalGoneMs`).
pub const PATROL_PORTAL_GONE_MS: i64 = 5000;

/// The least a route point's reach can be, metres (`FollowNavMinLowest`).
const FOLLOW_NAV_MIN_LOWEST: f64 = 0.5;

/// The corner rounding a reach allows (`CornerRoundFreeReachYd`, `CornerRoundPerReachYd`).
const CORNER_ROUND_FREE_REACH: f64 = 1.0;
const CORNER_ROUND_PER_REACH: f64 = 2.0;

/// A start the travel could not lay because the dungeon's map was not ready is asked again this
/// often, at most this many times, as RynthAi waits for its cell file before Patrol On Login.
const START_RETRY_MS: i64 = 1000;
const START_RETRIES: u32 = 20;

/// The line for a patrol asked for outdoors (`TryGetDunWorld`).
pub const NOT_IN_DUNGEON: &str =
    "Dungeon Patrol requires you to be inside a dungeon (cell >= 0x0100).";

/// What the patrol does when the character is in another dungeon than its own (`PatrolFollow`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatrolFollow {
    /// Nothing to do: the same dungeon, not a dungeon, in portal space, or tried here already.
    None,
    /// Lay the patrol again here.
    Follow,
    /// Sent here by a death: say so, and leave it to the Patrol key.
    AfterDeath,
    /// Came here with the run off: say so, and leave it to the Patrol key.
    CameWhileStopped,
}

/// The decision half of the follow (`DecidePatrolFollow`). The patrol follows the character
/// through a portal or a recall taken while it runs into another dungeon. It never follows into a
/// building on the landscape, never in portal space and only once per dungeon. A death that sent
/// the character there within [`PATROL_FOLLOW_DEATH_MS`] is said instead, unless Keep Hunting
/// After Death is on, and so is a dungeon reached with the run off. `ms_since_death` is `None`
/// with no death this session.
#[must_use]
#[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
pub fn decide_patrol_follow(
    patrol_lb: u16,
    player_cell: u32,
    is_dungeon_landblock: bool,
    portaling: bool,
    tried_lb: Option<u16>,
    ms_since_death: Option<i64>,
    arrived_while_running: bool,
    follow_after_death: bool,
) -> PatrolFollow {
    let lb = landblock_of(player_cell);
    if player_cell == 0 || lb == patrol_lb || player_cell & 0xFFFF < 0x0100 {
        return PatrolFollow::None;
    }
    if portaling || !is_dungeon_landblock || tried_lb == Some(lb) {
        return PatrolFollow::None;
    }
    if ms_since_death.is_some_and(|ms| (0..PATROL_FOLLOW_DEATH_MS).contains(&ms))
        && !follow_after_death
    {
        return PatrolFollow::AfterDeath;
    }
    if arrived_while_running {
        PatrolFollow::Follow
    } else {
        PatrolFollow::CameWhileStopped
    }
}

/// What took the patrol's place, for the line that says so (`PatrolReplacementName`). `nav_path`
/// is RynthAi's name for the route now walked: `<embedded:NAME>` for a meta's route, a file's
/// name for a route file, and empty for anything else.
#[must_use]
pub fn patrol_replacement_name(nav_path: &str) -> String {
    if let Some(rest) = nav_path.strip_prefix("<embedded:") {
        return format!("the meta's route '{}'", rest.trim_end_matches('>'));
    }
    if !nav_path.is_empty() {
        let file = nav_path.rsplit(['/', '\\']).next().unwrap_or(nav_path);
        let stem = std::path::Path::new(file)
            .file_stem()
            .map_or_else(|| file.to_owned(), |s| s.to_string_lossy().into_owned());
        return format!("nav route '{stem}'");
    }
    "another route".to_owned()
}

/// The Dungeon Patrol settings as the build takes them, in range (`PatrolOptionsFrom`). Explore is
/// its own walk ([`super::dun_explore`]), and a patrol asked for with it covers the whole dungeon.
#[must_use]
pub fn patrol_options_from(w: &WhereToHunt) -> DungeonPatrolOptions {
    use pyreal_automation::Coverage;
    let coverage = match w.coverage {
        Coverage::Loops => PatrolCoverage::LoopsOnly,
        Coverage::Everything => PatrolCoverage::Everything,
        Coverage::Sweep => PatrolCoverage::Sweep,
        Coverage::Patrol | Coverage::Explore => PatrolCoverage::WholeDungeon,
    };
    DungeonPatrolOptions {
        coverage,
        max_dead_end_cells: i32::try_from(w.dead_ends).unwrap_or(i32::MAX),
        look_in_room_meters: f64::from(w.look_in),
        avoid_hazard_floors: w.avoid_floors,
        traverse_traps: w.traverse_traps,
        wall_clearance: f64::from(w.wall_distance),
        sight_meters: f64::from(w.sight),
    }
    .clamped()
}

/// The keep-out radius round a portal for the route walk's reach and corner rounding
/// (`PatrolPortalRadius`): the reach a point is arrived within, and the corner its lookahead
/// cuts.
#[must_use]
pub fn patrol_portal_radius(w: &WhereToHunt) -> f64 {
    let reach = f64::from(w.arrive).max(FOLLOW_NAV_MIN_LOWEST);
    let lookahead = f64::from(w.steering.lookahead).max(0.0);
    let corner = (CORNER_ROUND_PER_REACH * (reach - CORNER_ROUND_FREE_REACH)).clamp(0.0, lookahead);
    portal_keep_out_radius(reach.max(corner))
}

/// The landblock of a cell id.
fn landblock_of(cell: u32) -> u16 {
    u16::try_from(cell >> 16).unwrap_or(0)
}

/// The route Hunting a route walks for a built patrol: every point a walk, the points lined up on
/// doorways walked tight, each in the cell the build put it in (the start cell where it gave
/// none).
#[must_use]
pub fn route_of_build(b: &DunPatrolBuild, cells: &[u32]) -> Route {
    #[allow(clippy::cast_possible_truncation)]
    let points = b
        .route
        .points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let cell = cells
                .get(i)
                .copied()
                .filter(|&c| c != 0)
                .unwrap_or(b.start_cell);
            let at = Place {
                cell,
                x: p.x as f32,
                y: p.y as f32,
                z: p.z as f32,
            };
            if p.doorway {
                Waypoint::Doorway(at)
            } else {
                Waypoint::Walk(at)
            }
        })
        .collect();
    Route {
        name: ROUTE_NAME.to_owned(),
        kind: RouteKind::Circular,
        points,
    }
}

/// What the client knows that the patrol and the explore read only when they need to.
pub trait PatrolWorld {
    /// Every portal the client knows, each in the cell it stands in and in that cell's
    /// landblock's space (`PatrolPortalsIn`'s live part, before the landblock is picked).
    fn portals(&self) -> Vec<PatrolPortal>;
    /// The things in `landblock` that could stand in a doorway (`CanBlockDoorway`).
    fn things(&self, landblock: u16) -> Vec<DoorwayThing>;
    /// The floor pictures that mark lava and acid (`HazardTextures.txt`).
    fn textures(&self) -> Vec<u32>;
    /// Every door and Thread puzzle gate in the world, for the explore's shut-door scan.
    fn doors(&self) -> Vec<DoorSighting> {
        Vec::new()
    }
    /// Every named thing in the world, for the explore's scan of things in doorways.
    fn seen(&self) -> Vec<super::dun_explore::SeenThing> {
        Vec::new()
    }
    /// One object the client knows, for the lever errand.
    fn object(&self, _id: u32) -> Option<super::dun_explore::SeenThing> {
        None
    }
    /// Which server list of harmful spots the world plays. A world of unknown era takes the end
    /// of retail's.
    fn hazard_world(&self) -> HazardWorld {
        HazardWorld::Eor
    }
}

/// This frame's facts, for the patrol.
pub struct Facts<'a> {
    /// The frame clock, milliseconds.
    pub now_ms: i64,
    /// The character.
    pub here: Option<Place>,
    /// In portal space, or held by the recall after a death.
    pub portaling: bool,
    /// The run is on: allowed, and neither paused nor stopped (`IsMacroRunning`).
    pub running: bool,
    /// Hunting a route is on (`EnableNavigation`).
    pub route_on: bool,
    /// The Patrol key shows on (Where to Hunt's `patrol`).
    pub flag: bool,
    /// The route Hunting a route walks now.
    pub hunt_route: Option<Arc<Route>>,
    /// RynthAi's name for that route, for [`patrol_replacement_name`].
    pub nav_path: String,
    pub options: DungeonPatrolOptions,
    pub portal_radius: f64,
    /// Deaths since login.
    pub deaths: u32,
    /// Keep Hunting After Death is on.
    pub keep_after_death: bool,
    /// Auto-Unlock Doors is on.
    pub unlock_doors: bool,
    /// The route points the walk passed over as not reached since the last frame, with why.
    pub given_up: Vec<(usize, String)>,
    pub world: &'a dyn PatrolWorld,
}

impl std::fmt::Debug for Facts<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Facts")
            .field("now_ms", &self.now_ms)
            .field("here", &self.here)
            .field("running", &self.running)
            .field("route_on", &self.route_on)
            .finish_non_exhaustive()
    }
}

/// What the patrol asks of the host.
#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    /// Ask the travel for this build, and say under which id with [`DunPatrol::asked_as`].
    Ask(Box<PatrolAsk>),
    /// Walk this route from point `start` (`CurrentRoute`, `ActiveNavIndex`).
    Install {
        route: Arc<Route>,
        start: usize,
    },
    /// Turn on Auto-Combat and Hunting a route, and resume a pause (`SetMacroRunning`).
    TurnOn,
    /// Show the Patrol key on or off.
    Flag(bool),
    /// Hunting a route on or off, the route kept (`EnableNavigation`).
    Route(bool),
    /// Hunting a route off and this route taken off, while it is still the one walked
    /// (`ClearExploreRoute`).
    Clear(Arc<Route>),
    /// Use this object, a lever (`Host.UseFor`).
    Use(u32),
    /// Pause automation.
    Pause,
    Switch(BotFeature, bool),
    /// The patrol, the dungeon hunt, the explore and Follow stand down for Camp.
    StandDown,
    /// A line in chat.
    Say(String),
    /// A line in the log.
    Log(String),
}

/// Why a build was asked for, which says what its answer does and what is said of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    /// The Patrol key or Patrol On Login (`isRebuild: false`).
    Start,
    /// A hazard sighted since the last build.
    Hazard,
    /// The settings changed and stayed put.
    Settings,
    /// A portal came into view.
    Portal,
    /// A door shut to the patrol (locked, or a lever's) or one of those seen open again.
    Door,
    /// The walk got stuck for good, and the opening or spot it was stuck at is closed.
    Stuck,
    /// The character went into dungeon `to` from the patrol's dungeon `was`, and a death this
    /// recently sent it there.
    Followed {
        was: u16,
        to: u16,
        after_death: bool,
    },
}

/// A build the travel has not answered yet.
#[derive(Debug, Clone, Copy)]
struct Pending {
    id: u64,
    why: Why,
    /// The hazard version the ask was laid with.
    hazard_version: u32,
}

/// The dungeon patrol's state (RynthAi's `_dunPatrol` fields).
#[derive(Debug, Default)]
pub struct DunPatrol {
    /// The patrol is the mode (`_dunPatrolActive`).
    active: bool,
    /// The patrol's own route: the mode while it is the route walked (`_dunPatrolRoute`).
    route: Option<Arc<Route>>,
    /// The route as the build laid it, for the stuck opening.
    laid: Option<LaidRoute>,
    /// The dungeon the patrol was laid in (`_dunPatrolLandblock`).
    landblock: u16,
    /// The dungeon the patrol last tried to follow the character into (`_dunPatrolFollowTriedLb`).
    follow_tried: Option<u16>,
    /// The landblock at the last frame the patrol ran, and whether it changed while it ran
    /// (`_dunPatrolPrevRunningLb`, `_dunPatrolArrivedRunning`).
    prev_running: Option<u16>,
    arrived_running: bool,
    /// The hazard version the patrol accounts for (`_dunPatrolHazardVersion`).
    hazard_version: u32,
    settings: PatrolSettingsWatch,
    /// The portals the patrol was laid round, and when to look for new ones.
    portal_ids: BTreeSet<u32>,
    portal_check_at: i64,
    /// The portals seen in dungeon `seen_lb`, and since when each has been missing.
    seen_portals: BTreeMap<u32, PatrolPortal>,
    missing_since: BTreeMap<u32, i64>,
    seen_lb: Option<u16>,
    /// The openings and spots the walk got stuck at for good in `stuck_lb`, closed for its laps.
    stuck_edges: BTreeSet<u64>,
    stuck_spots: Vec<PatrolPortal>,
    stuck_openings: usize,
    stuck_lb: Option<u16>,
    /// The shut doors the lap keeps out of in `stuck_lb`, by id (`_dunPatrolShutDoors`): one the
    /// door opener gave up on (locked, no key) or one only a lever opens. Each is back on the
    /// lap once seen open (RynthAi's `RynthAiPlugin.PatrolDoors`, 2026-12-15: the patrol ran at
    /// a locked door every lap until it counted as stuck for good).
    shut_doors: BTreeMap<u32, DoorSighting>,
    /// The doors the opener gave up on since the patrol last looked, and what is said of each.
    door_refused: Vec<(u32, String)>,
    /// The route walk's doors given up on that were noted already.
    hunt_shut_seen: BTreeSet<u32>,
    /// When to look at the doors in view next.
    doors_look_at: i64,
    /// The openings the last build closed for the shut doors, for the ways back on the floor
    /// map.
    shut_openings: BTreeSet<u64>,
    /// The hazard cells sighted, kept and seeded (`WorldObjectCache`'s hazard cells).
    pub hazards: HazardSet,
    /// The spots this world taught the player, and the file they were read from.
    pub learned: LearnedHazards,
    learned_from: Option<std::path::PathBuf>,
    /// The lava and acid floor pictures and the floors read for them, for the hazard words
    /// (`DungeonHazardSurfaces`). The list is read again from `HazardTextures.txt` before each
    /// word, and the floors are kept for one landblock.
    pub surfaces: DungeonHazardSurfaces,
    pending: Option<Pending>,
    start_wanted: bool,
    /// A start the map was not ready for, asked again then, and how many times it was.
    retry_at: Option<i64>,
    retries: u32,
    /// When the character last died, and the deaths seen.
    last_death: Option<i64>,
    deaths_seen: Option<u32>,
    /// The server's owners asked for no dungeon patrol here (`ServerPolicy.PatrolOff`).
    pub patrol_off: bool,
}

impl DunPatrol {
    /// Whether the patrol is the mode (`_dunPatrolActive`).
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active
    }

    /// Whether a start is wanted or a build is under way.
    #[must_use]
    pub const fn is_starting(&self) -> bool {
        self.start_wanted
            || self.retry_at.is_some()
            || matches!(
                self.pending,
                Some(Pending {
                    why: Why::Start,
                    ..
                })
            )
    }

    /// The dungeon the patrol runs in.
    #[must_use]
    pub const fn landblock(&self) -> Option<u16> {
        if self.active {
            Some(self.landblock)
        } else {
            None
        }
    }

    /// The patrol's own route.
    #[must_use]
    pub fn route(&self) -> Option<&Arc<Route>> {
        self.route.as_ref()
    }

    /// The Patrol key was pressed, or Patrol On Login is due (`HandleDungeonNavPatrol`): the
    /// patrol is laid afresh from where the character stands at the next frame.
    pub fn want_start(&mut self) {
        self.start_wanted = true;
        self.retries = 0;
        self.retry_at = None;
    }

    /// The Patrol key was turned off before the travel answered its start: the start is dropped
    /// and its answer not installed (RynthAi lays it at once, so there is nothing to drop).
    pub fn cancel_start(&mut self) {
        self.start_wanted = false;
        self.retry_at = None;
        self.retries = 0;
        if self.pending.is_some_and(|p| p.why == Why::Start) {
            self.pending = None;
        }
    }

    /// The travel took the ask just made under `id`.
    pub fn asked_as(&mut self, id: u64) {
        if let Some(p) = &mut self.pending {
            p.id = id;
        }
    }

    /// The patrol stands down: no patrol route, nothing to rebuild.
    pub(super) fn stand_down(&mut self) {
        self.active = false;
        self.route = None;
        self.laid = None;
    }

    /// One frame (`TickDunPatrolHazardReroute`, after `TickLoginAutoStart`).
    pub fn tick(&mut self, f: &Facts<'_>, store: &dyn HazardStore) -> Vec<Do> {
        let mut out = Vec::new();
        if let Some(seen) = self.deaths_seen {
            if f.deaths > seen {
                self.last_death = Some(f.now_ms);
            }
        }
        self.deaths_seen = Some(f.deaths);
        // Where the patrol is off one running is stood down, and a start is refused
        // (`StopPatrolForServer`).
        if self.patrol_off && (self.active || self.is_starting()) {
            self.cancel_start();
            self.pending = None;
            if let Some(r) = self.route.take().filter(|_| self.active) {
                out.push(Do::Clear(r));
            }
            self.stand_down();
            out.push(Do::Say(PATROL_OFF_MESSAGE.to_owned()));
            if f.flag {
                out.push(Do::Flag(false));
            }
            return out;
        }
        // RynthAi lays a patrol at once, and here the travel lays it off the frame: nothing more
        // is decided until it answers.
        if self.pending.is_some() {
            return out;
        }
        let retry = self.retry_at.is_some_and(|t| f.now_ms >= t);
        if std::mem::take(&mut self.start_wanted) || retry {
            self.retry_at = None;
            self.ask(Why::Start, None, f, store, &mut out);
            return out;
        }
        if !self.active {
            return out;
        }
        // Another route was put in the patrol's place (a route file, a meta's route): stand
        // down, and say so when it has points.
        let ours = matches!((&self.route, &f.hunt_route), (Some(a), Some(b)) if Arc::ptr_eq(a, b));
        if !ours {
            let what = patrol_replacement_name(&f.nav_path);
            out.push(Do::Log(format!(
                "DunNav-Patrol: ended - {what} is the route now."
            )));
            if f.hunt_route.as_ref().is_some_and(|r| !r.points.is_empty()) {
                out.push(Do::Say(format!(
                    "Dungeon Patrol ended: {what} is the route now. Press Patrol to patrol again."
                )));
            }
            self.stand_down();
            if f.flag {
                out.push(Do::Flag(false));
            }
            return out;
        }
        // The run or the route walk off: the patrol waits, still the route, and goes on when
        // they are on again.
        if !f.running || !f.route_on {
            self.prev_running = None;
            self.arrived_running = false;
            return out;
        }
        if !f.flag {
            out.push(Do::Flag(true));
        }
        if self.tick_follow(f, store, &mut out) {
            return out;
        }
        // Stuck for good where the map says the way is open: the opening or the spot is closed
        // and the patrol laid round it.
        if let (Some((idx, why)), Some(here)) = (f.given_up.last(), f.here) {
            if may_close_stuck_opening(true, self.stuck_openings, here.cell, self.landblock) {
                if self.stuck_lb != Some(self.landblock) {
                    self.forget_stuck(self.landblock);
                }
                if let Some(laid) = &self.laid {
                    let stuck = StuckAsk {
                        route: laid.clone(),
                        active_idx: *idx,
                        cell: here.cell,
                        at: (f64::from(here.x), f64::from(here.y), f64::from(here.z)),
                        count: self.stuck_openings,
                        things: f.world.things(self.landblock),
                        note: if why.is_empty() {
                            String::new()
                        } else {
                            format!(" ({why})")
                        },
                    };
                    self.ask(Why::Stuck, Some(stuck), f, store, &mut out);
                    return out;
                }
            }
        }
        if self.tick_doors(f, store, &mut out) {
            return out;
        }
        let settings_changed = self.settings.should_rebuild(&f.options, f.now_ms);
        let hazards_changed = self.hazards.hazard_version() != self.hazard_version;
        let portal_appeared = self.portal_appeared(f, &mut out);
        if !hazards_changed && !settings_changed && !portal_appeared {
            return out;
        }
        // Only in the dungeon the patrol was laid for: elsewhere the follow decides.
        if f.here
            .is_none_or(|h| landblock_of(h.cell) != self.landblock)
        {
            self.hazard_version = self.hazards.hazard_version();
            self.settings.mark_built(f.options);
            return out;
        }
        let why = if settings_changed {
            Why::Settings
        } else if portal_appeared && !hazards_changed {
            Why::Portal
        } else {
            Why::Hazard
        };
        // A rebuild the travel refuses keeps the old route, and isn't asked again each frame.
        if settings_changed {
            self.settings.mark_built(f.options);
        }
        self.ask(why, None, f, store, &mut out);
        out
    }

    /// The character is in another dungeon while the patrol runs (`TickPatrolFollow`). True when
    /// it acted, since the other checks are for the old dungeon.
    fn tick_follow(&mut self, f: &Facts<'_>, store: &dyn HazardStore, out: &mut Vec<Do>) -> bool {
        let Some(here) = f.here else {
            return false;
        };
        let lb = landblock_of(here.cell);
        if self.prev_running.is_some_and(|p| p != lb) {
            self.arrived_running = true;
        }
        self.prev_running = Some(lb);
        if lb == self.landblock {
            self.arrived_running = false;
            return false;
        }
        if here.cell & 0xFFFF < 0x0100 {
            return false;
        }
        let since_death = self.last_death.map(|t| f.now_ms - t);
        // A building's cells on the landscape are told from a dungeon's by the travel, which
        // refuses the follow there.
        let what = decide_patrol_follow(
            self.landblock,
            here.cell,
            true,
            f.portaling,
            self.follow_tried,
            since_death,
            self.arrived_running,
            f.keep_after_death,
        );
        if what == PatrolFollow::None {
            return false;
        }
        let was = self.landblock;
        self.follow_tried = Some(lb);
        self.arrived_running = false;
        if what != PatrolFollow::Follow {
            let how = if what == PatrolFollow::AfterDeath {
                "after a death"
            } else {
                "with automation off on the way"
            };
            out.push(Do::Log(format!(
                "DunNav-Patrol: in dungeon 0x{lb:04X} {how}; the patrol was for 0x{was:04X} - not following."
            )));
            out.push(Do::Say(format!(
                "Dungeon Patrol: you are in dungeon 0x{lb:04X} ({how}); the patrol was for dungeon 0x{was:04X}. Press Patrol to patrol here."
            )));
            return true;
        }
        out.push(Do::Log(format!(
            "DunNav-Patrol: the character went from dungeon 0x{was:04X} into 0x{lb:04X} - building the patrol here."
        )));
        let after_death = since_death.is_some_and(|ms| (0..PATROL_FOLLOW_DEATH_MS).contains(&ms));
        self.ask(
            Why::Followed {
                was,
                to: lb,
                after_death,
            },
            None,
            f,
            store,
            out,
        );
        true
    }

    /// Forget the openings and spots closed in another landblock.
    fn forget_stuck(&mut self, lb: u16) {
        self.stuck_edges.clear();
        self.stuck_spots.clear();
        self.stuck_openings = 0;
        self.shut_doors.clear();
        self.shut_openings.clear();
        self.stuck_lb = Some(lb);
    }

    /// Ask the travel for the patrol from where the character stands (`TryBuildDunPatrol` with
    /// `TryGetDunWorld`'s reads). Outdoors it is refused here, as RynthAi refuses it.
    fn ask(
        &mut self,
        why: Why,
        stuck: Option<StuckAsk>,
        f: &Facts<'_>,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        let Some(here) = f.here else {
            let line = "DunNav-Patrol: your character is not in the world.";
            self.refused(why, DunBuildRefusal::NotReady, line, f, out);
            return;
        };
        if here.cell & 0xFFFF < 0x0100 {
            self.refused(why, DunBuildRefusal::NotInDungeon, NOT_IN_DUNGEON, f, out);
            return;
        }
        let lb = landblock_of(here.cell);
        if self.stuck_lb != Some(lb) {
            self.forget_stuck(lb);
        }
        let mut ask = self.base_ask(here, f, store, out);
        ask.stuck_edges.clone_from(&self.stuck_edges);
        ask.stuck_spots.clone_from(&self.stuck_spots);
        ask.shut_doors = self.shut_doors.values().cloned().collect();
        ask.stuck = stuck;
        ask.follow = matches!(why, Why::Followed { .. });
        self.pending = Some(Pending {
            id: 0,
            why,
            hazard_version: self.hazards.hazard_version(),
        });
        out.push(Do::Ask(Box::new(ask)));
    }

    /// What the patrol's ask and the explore's share, read where the character stands at `here`
    /// (`TryGetDunWorld`'s reads): the settings, the hazard cells with the kept ones seeded first
    /// (`SeedHazardsFromStore`), the floor pictures and the portals in its dungeon.
    pub(super) fn base_ask(
        &mut self,
        here: Place,
        f: &Facts<'_>,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) -> PatrolAsk {
        let lb = landblock_of(here.cell);
        self.hazards.seed_hazards_from_store(lb, store);
        let mut ask = PatrolAsk::new(
            here.cell,
            f64::from(here.x),
            f64::from(here.y),
            f64::from(here.z),
        );
        ask.options = f.options;
        ask.patrol_off = self.patrol_off;
        ask.live_hazards = self.hazards.get_hazard_cells();
        ask.sheet_cells = self.hazards.sheet_cells();
        // The world's server list: the sheets as floors, the smaller spots as circles.
        let world = f.world.hazard_world();
        let learned = self.learned.rows();
        ask.sheet_cells
            .extend(pyreal_navigation::dungeon::known_hazards::floor_cells(
                world, learned, lb,
            ));
        if f.options.avoid_hazard_floors {
            ask.hazard_spots = pyreal_navigation::dungeon::known_hazards::spots(world, learned, lb);
        }
        ask.stored_hazards = store.load(lb).into_iter().collect();
        ask.hazard_textures = f.world.textures();
        ask.portals = self.portals_in(lb, f, out);
        ask
    }

    /// The portals known in dungeon `lb`, for the explore's look for a new one.
    pub(super) fn portals_seen(
        &mut self,
        lb: u16,
        f: &Facts<'_>,
        out: &mut Vec<Do>,
    ) -> Vec<PatrolPortal> {
        self.portals_in(lb, f, out)
    }

    /// The travel answered build `id` (`BuildDunPatrol`'s second half).
    pub fn answered(&mut self, id: u64, outcome: &PatrolOutcome, f: &Facts<'_>) -> Vec<Do> {
        let mut out = Vec::new();
        let Some(p) = self.pending.filter(|p| p.id == id) else {
            return out;
        };
        self.pending = None;
        if p.why != Why::Start {
            // Another route took the patrol's place meanwhile: the next frame stands down.
            let ours =
                matches!((&self.route, &f.hunt_route), (Some(a), Some(b)) if Arc::ptr_eq(a, b));
            if !self.active || !ours {
                return out;
            }
        }
        if p.why == Why::Stuck {
            // Nothing found to close: the walk goes on as it is.
            let Some(s) = &outcome.stuck else {
                return out;
            };
            if self.stuck_lb != Some(self.landblock) {
                self.forget_stuck(self.landblock);
            }
            match &s.spot {
                Some(spot) => self.stuck_spots.push(spot.clone()),
                None => self.stuck_edges.extend(s.keys.iter().copied()),
            }
            self.stuck_openings += 1;
            out.push(Do::Say(if s.spot.is_some() {
                format!(
                    "DunNav-Patrol: couldn't get past something at {} (not on the dungeon map). Patrolling round that spot.",
                    s.note
                )
            } else {
                format!(
                    "DunNav-Patrol: couldn't get past something between {} (not on the dungeon map). Patrolling round it.",
                    s.note
                )
            }));
        }
        match &outcome.result {
            Err((refusal, line)) => {
                // A rebuild refused is not asked again until a newer hazard.
                self.hazard_version = p.hazard_version;
                self.refused(p.why, *refusal, line, f, &mut out);
            }
            Ok(b) => self.install(p, b, &outcome.cells, f, &mut out),
        }
        out
    }

    /// No patrol: why, said for a start and for a follow.
    fn refused(
        &mut self,
        why: Why,
        refusal: DunBuildRefusal,
        line: &str,
        f: &Facts<'_>,
        out: &mut Vec<Do>,
    ) {
        match refusal {
            // A follow into a building's cells does nothing there.
            DunBuildRefusal::Building => return,
            // Left the dungeon, or no walkable patrol from here: nothing to rebuild.
            DunBuildRefusal::NotInDungeon | DunBuildRefusal::EmptyRoute => self.active = false,
            // The map not ready at a start: asked again shortly, said only once it gives up.
            DunBuildRefusal::NotReady if why == Why::Start && self.retries < START_RETRIES => {
                self.retries += 1;
                self.retry_at = Some(f.now_ms + START_RETRY_MS);
                return;
            }
            _ => {}
        }
        match why {
            Why::Start => {
                let line = if refusal == DunBuildRefusal::NotReady && line == "no_world" {
                    "DunNav-Patrol: the dungeon map isn't loaded yet. Press Patrol to try again."
                } else {
                    line
                };
                if !line.is_empty() {
                    out.push(Do::Say(line.to_owned()));
                }
                if f.flag && !self.active {
                    out.push(Do::Flag(false));
                }
            }
            Why::Followed { to, .. } if !self.active || self.landblock != to => {
                out.push(Do::Say(format!(
                    "Dungeon Patrol: couldn't lay a patrol in dungeon 0x{to:04X} from here. Press Patrol to try again."
                )));
            }
            _ => {}
        }
    }

    /// A patrol built: walked from the point it chose, and the lines said.
    fn install(
        &mut self,
        p: Pending,
        b: &DunPatrolBuild,
        cells: &[u32],
        f: &Facts<'_>,
        out: &mut Vec<Do>,
    ) {
        if p.why == Why::Start {
            out.push(Do::TurnOn);
        }
        let route = Arc::new(route_of_build(b, cells));
        let start = b.start_idx.min(route.points.len().saturating_sub(1));
        out.push(Do::Install {
            route: Arc::clone(&route),
            start,
        });
        // The lava and acid floor cells go in with the rest (`SeedSurfaceHazards`). A hazard
        // sighted while the travel laid the patrol is still to be gone round.
        let before = self.hazards.hazard_version();
        self.hazards
            .seed_surface_hazards(b.surface_hazards.iter().copied());
        self.hazard_version = if before == p.hazard_version {
            self.hazards.hazard_version()
        } else {
            p.hazard_version
        };
        self.active = true;
        self.route = Some(route);
        self.laid = Some(b.route.clone());
        self.landblock = b.landblock;
        self.shut_openings.clone_from(&b.shut_openings);
        self.follow_tried = None;
        self.retries = 0;
        self.settings.mark_built(b.options);
        self.mark_portals(&b.portals, f.now_ms);
        if p.why == Why::Start && !f.flag {
            out.push(Do::Flag(true));
        }

        let n = b.route.points.len();
        let hazard_count = b.hazards.as_ref().map_or(0, BTreeSet::len);
        let hazard_note = if hazard_count > 0 {
            format!(", {hazard_count} hazard cell(s) avoided")
        } else {
            String::new()
        };
        let portal_note = if b.portals.is_empty() {
            String::new()
        } else {
            format!(", kept out of {} portal(s)", b.portals.len())
        };
        match p.why {
            Why::Followed {
                to, after_death, ..
            } => {
                if after_death {
                    out.push(Do::Say(format!(
                        "Dungeon Patrol: in dungeon 0x{to:04X} after the death; patrolling here (Keep Hunting After Death)."
                    )));
                }
                out.push(Do::Say(format!(
                    "DunNav-Patrol: followed you into dungeon 0x{:04X}. {n} waypoints, patrolling here{hazard_note}{portal_note}. Turn Patrol off or load a route to end it.",
                    b.landblock
                )));
                if self.landblock != to {
                    out.push(Do::Say(format!(
                        "Dungeon Patrol: couldn't lay a patrol in dungeon 0x{to:04X} from here. Press Patrol to try again."
                    )));
                }
            }
            Why::Settings => out.push(Do::Say(format!(
                "DunNav-Patrol: patrol settings changed. Rebuilt from here, {n} waypoints ({}).",
                b.options.describe()
            ))),
            Why::Portal => out.push(Do::Say(format!(
                "DunNav-Patrol: a portal came into view. Rerouted to keep out of it ({} portal(s) kept out of).",
                b.portals.len()
            ))),
            Why::Stuck => out.push(Do::Log(format!(
                "DunNav-Patrol: laid again round {} opening(s) it couldn't get through, {n} waypoints",
                self.stuck_openings
            ))),
            Why::Door => out.push(Do::Log(format!(
                "DunNav-Patrol: laid again round {} shut door(s), {} opening(s) closed, {n} waypoints",
                self.shut_doors.len(),
                b.shut_openings.len()
            ))),
            Why::Hazard => out.push(Do::Say(format!(
                "DunNav-Patrol: new hazard sighted. Rerouted around it ({hazard_count} hazard cell(s) avoided)."
            ))),
            Why::Start => {
                let skip_note = if b.start_idx > 0 {
                    format!(", skipped {} blocked waypoint(s)", b.start_idx)
                } else {
                    String::new()
                };
                let doorways = b.route.points.iter().filter(|q| q.doorway).count();
                let layout = if !b.mapped {
                    " (the dungeon map isn't loaded yet, so the points are in the middle of each cell)".to_owned()
                } else if doorways > 0 {
                    format!(", {doorways} of them lined up on doorways")
                } else {
                    String::new()
                };
                out.push(Do::Say(format!(
                    "DunNav-Patrol: {} cells, {n} waypoints{layout}. Circular patrol started{skip_note}{hazard_note}{portal_note}",
                    b.cells
                )));
            }
        }
    }

    // ── Doors (`RynthAiPlugin.PatrolDoors`) ──────────────────────────────────────────────────

    /// The door opener gave up on door `id` (`NotePatrolDoorRefused`): `why` is said of it ("is
    /// locked"). Taken up at the patrol's next look while it runs.
    pub fn note_door_refused(&mut self, id: u32, why: &str) {
        if !self.active || self.shut_doors.contains_key(&id) {
            return;
        }
        self.door_refused.push((id, why.to_owned()));
    }

    /// The doors the route walk gave up on, after its keys and lockpicks: each new one is a door
    /// refused.
    pub fn note_doors_given_up(&mut self, given_up: &BTreeSet<u32>) {
        let new: Vec<u32> = given_up.difference(&self.hunt_shut_seen).copied().collect();
        for id in new {
            self.note_door_refused(id, "won't open");
        }
        self.hunt_shut_seen.clone_from(given_up);
    }

    /// What the ways back on dungeon `block`'s floor map keep out of besides its hazards: the
    /// openings the walk couldn't get through and the shut doors' (`PatrolShutOpenings`). Empty
    /// unless the patrol runs there.
    #[must_use]
    pub fn shut_openings(&self, block: u16) -> BTreeSet<u64> {
        if !self.active || self.landblock != block || self.stuck_lb != Some(block) {
            return BTreeSet::new();
        }
        self.stuck_edges
            .union(&self.shut_openings)
            .copied()
            .collect()
    }

    /// The lap as laid stays out of `p`'s circle (`PatrolKeepsClearOf`).
    fn keeps_clear_of(&self, p: &PatrolPortal) -> bool {
        self.laid
            .as_ref()
            .is_some_and(|l| l.points.len() > 1 && nearest_approach(&l.points, true, p) >= p.radius)
    }

    /// The doors shut to the patrol (`TickPatrolDoors`): a door the opener gave up on closes its
    /// openings and the lap is laid again at once; once a second, a shut door only a lever opens
    /// closes its openings, the lap laid again if it goes through one; a shut door of those seen
    /// open has its openings back. True when the lap is being laid again.
    fn tick_doors(&mut self, f: &Facts<'_>, store: &dyn HazardStore, out: &mut Vec<Do>) -> bool {
        let lb = self.landblock;
        if f.here.is_none_or(|h| landblock_of(h.cell) != lb) {
            self.door_refused.clear();
            return false;
        }
        if self.stuck_lb != Some(lb) {
            self.forget_stuck(lb);
        }
        let here = |d: &DoorSighting| landblock_of(d.cell) == lb && d.cell & 0xFFFF >= 0x0100;
        let refused = std::mem::take(&mut self.door_refused);
        if !refused.is_empty() {
            let doors = f.world.doors();
            let mut shut = false;
            for (id, why) in refused {
                if self.shut_doors.contains_key(&id) {
                    continue;
                }
                let Some(d) = doors.iter().find(|d| d.id == id && here(d) && !d.open) else {
                    continue;
                };
                out.push(Do::Say(format!(
                    "DunNav-Patrol: {} {why}. Patrolling round it.",
                    d.name
                )));
                self.shut_doors.insert(id, d.clone());
                shut = true;
            }
            if shut {
                self.ask(Why::Door, None, f, store, out);
                return true;
            }
        }
        if f.now_ms < self.doors_look_at {
            return false;
        }
        self.doors_look_at = f.now_ms + PATROL_DOORS_LOOK_MS;
        let doors = f.world.doors();
        // A door that can't be used at all (a lever opens it) is closed for the lap as soon as it
        // is seen, by the explore's and the hunt's test; the lap is laid again only when it comes
        // by the door.
        let mut on_lap = false;
        let levers: Vec<&DoorSighting> = doors
            .iter()
            .filter(|d| {
                here(d)
                    && !d.open
                    && !self.shut_doors.contains_key(&d.id)
                    && shut_door_why(d.puzzle, d.usable, None).is_some()
            })
            .collect();
        for d in levers {
            self.shut_doors.insert(d.id, d.clone());
            let circle = PatrolPortal {
                id: d.id,
                name: d.name.clone(),
                cell: d.cell,
                x: d.x,
                y: d.y,
                z: d.z,
                radius: PATROL_DOOR_NEAR,
                trap: false,
            };
            on_lap |= !self.keeps_clear_of(&circle);
        }
        if on_lap {
            out.push(Do::Say(
                "DunNav-Patrol: a door ahead opens only from elsewhere (a lever). Patrolling round it."
                    .to_owned(),
            ));
            self.ask(Why::Door, None, f, store, out);
            return true;
        }
        let open: Vec<u32> = self
            .shut_doors
            .keys()
            .copied()
            .filter(|id| doors.iter().any(|d| d.id == *id && d.open))
            .collect();
        if open.is_empty() {
            return false;
        }
        for id in open {
            if let Some(d) = self.shut_doors.remove(&id) {
                out.push(Do::Log(format!(
                    "DunNav-Patrol: {} 0x{id:08X} is open now. Its way is back on the lap.",
                    d.name
                )));
            }
        }
        self.ask(Why::Door, None, f, store, out);
        true
    }

    // ── Portals (`RynthAiPlugin.PatrolPortals`) ──────────────────────────────────────────────

    /// Every portal the client knows in dungeon `lb`, and those seen there before that are out
    /// of sight now, by id (`PatrolPortalsIn`). One the client hasn't had for
    /// [`PATROL_PORTAL_GONE_MS`] while the character stands in its cell near it is gone.
    fn portals_in(&mut self, lb: u16, f: &Facts<'_>, out: &mut Vec<Do>) -> Vec<PatrolPortal> {
        if self.seen_lb != Some(lb) {
            self.seen_portals.clear();
            self.missing_since.clear();
            self.seen_lb = Some(lb);
        }
        let mut list = Vec::new();
        let mut live = BTreeSet::new();
        for p in f.world.portals() {
            if landblock_of(p.cell) != lb || p.cell & 0xFFFF < 0x0100 {
                continue;
            }
            live.insert(p.id);
            self.seen_portals.insert(p.id, p.clone());
            list.push(PatrolPortal {
                radius: f.portal_radius,
                ..p
            });
        }
        for id in &live {
            self.missing_since.remove(id);
        }
        if self.seen_portals.len() > live.len() {
            let mut gone = Vec::new();
            for (id, s) in &self.seen_portals {
                if live.contains(id) {
                    continue;
                }
                if portal_should_be_known(lb, s, f.here.as_ref()) {
                    let since = *self.missing_since.entry(*id).or_insert(f.now_ms);
                    if f.now_ms - since >= PATROL_PORTAL_GONE_MS {
                        gone.push(*id);
                        continue;
                    }
                } else {
                    self.missing_since.remove(id);
                }
                list.push(PatrolPortal {
                    radius: f.portal_radius,
                    ..s.clone()
                });
            }
            for id in gone {
                self.missing_since.remove(&id);
                if let Some(s) = self.seen_portals.remove(&id) {
                    out.push(Do::Log(format!(
                        "Dungeon portals: 0x{id:08X} '{}' at ({:.1},{:.1},{:.1}) isn't there any more (its cell is in sight): forgotten",
                        s.name, s.x, s.y, s.z
                    )));
                }
            }
        }
        list.sort_by_key(|p| p.id);
        list
    }

    /// The running patrol's dungeon has a portal it wasn't laid round, looked for every
    /// [`PATROL_PORTAL_CHECK_MS`] (`PatrolPortalAppeared`).
    fn portal_appeared(&mut self, f: &Facts<'_>, out: &mut Vec<Do>) -> bool {
        if f.now_ms < self.portal_check_at {
            return false;
        }
        self.portal_check_at = f.now_ms + PATROL_PORTAL_CHECK_MS;
        for p in self.portals_in(self.landblock, f, out) {
            if self.portal_ids.contains(&p.id) {
                continue;
            }
            // The lap as it is keeps clear of it: no new one, which may go round the other way
            // from here (RynthAi's `PatrolPortalAppeared`, Tusker Cave, 2026-12-15).
            if self.keeps_clear_of(&p) {
                self.portal_ids.insert(p.id);
                out.push(Do::Log(format!(
                    "DunNav-Patrol: portal 0x{:08X} '{}' came into view; the lap keeps clear of it already",
                    p.id, p.name
                )));
                continue;
            }
            out.push(Do::Log(format!(
                "DunNav-Patrol: portal 0x{:08X} '{}' came into view at ({:.1},{:.1},{:.1}) cell {:08X}: rebuilding round it",
                p.id, p.name, p.x, p.y, p.z, p.cell
            )));
            return true;
        }
        false
    }

    /// The portals a patrol was laid round, so only a new one lays it again
    /// (`MarkPatrolPortals`).
    fn mark_portals(&mut self, portals: &[PatrolPortal], now_ms: i64) {
        self.portal_ids = portals.iter().map(|p| p.id).collect();
        self.portal_check_at = now_ms + PATROL_PORTAL_CHECK_MS;
    }
}

/// Whether the client would have portal `s` if it were there (`PortalShouldBeKnown`): the
/// character stands in its dungeon within [`PATROL_PORTAL_GONE_METERS`] across the ground, in its
/// cell. RynthAi also counts the cells the character's cell sees, from the cell file's lists of
/// visible cells, which the host has no copy of, so a portal out of sight from another cell is
/// kept until the character leaves the dungeon.
fn portal_should_be_known(lb: u16, s: &PatrolPortal, here: Option<&Place>) -> bool {
    let Some(h) = here else {
        return false;
    };
    if s.cell == 0 || landblock_of(h.cell) != lb || h.cell & 0xFFFF < 0x0100 {
        return false;
    }
    let (dx, dy) = (s.x - f64::from(h.x), s.y - f64::from(h.y));
    if dx * dx + dy * dy > PATROL_PORTAL_GONE_METERS * PATROL_PORTAL_GONE_METERS {
        return false;
    }
    h.cell == s.cell
}

/// A hazard store that keeps nothing, for a session with no settings folder.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoStore;

impl HazardStore for NoStore {
    fn load(&self, _block: u16) -> Vec<u32> {
        Vec::new()
    }
    fn append(&self, _block: u16, _cell: u32) {}
    fn remove_cell(&self, _block: u16, _cell: u32) {}
}

// ── The patrol in the client ────────────────────────────────────────────────────────────────

/// How often the objects are looked through for lava and acid pools, seconds.
const HAZARD_LOOK_EVERY: f64 = 1.0;

/// The object classes that never stand in a doorway as a thing the map lacks (`CanBlockDoorway`).
const NOT_IN_DOORWAYS: [&str; 8] = [
    "Monster",
    "Npc",
    "Player",
    "Vendor",
    "Door",
    "Portal",
    "Corpse",
    "Lifestone",
];

/// What the frame knows, read for the patrol when it asks.
struct FrameWorld<'a, 'f> {
    frame: &'a HookFrame<'f>,
    textures: Option<std::path::PathBuf>,
}

impl FrameWorld<'_, '_> {
    /// Every object in the world with its place, its weenie and its class's name.
    fn placed(
        &self,
    ) -> impl Iterator<
        Item = (
            u32,
            &pyreal_client_model::Weenie,
            pyreal_primitives::Position,
            &'static str,
        ),
    > + '_ {
        let frame = self.frame;
        frame
            .world
            .tables
            .weenies
            .iter()
            .filter_map(move |(id, w)| {
                let at = frame.places.object(id)?;
                Some((id.0, w, at, crate::reads::class_of(w).1))
            })
    }
}

impl PatrolWorld for FrameWorld<'_, '_> {
    fn portals(&self) -> Vec<PatrolPortal> {
        self.placed()
            .filter(|(_, _, _, class)| *class == "Portal")
            .map(|(id, w, at, _)| {
                let mut p = PatrolPortal::new(
                    id,
                    &w.pwd.name,
                    f64::from(at.frame.origin.x),
                    f64::from(at.frame.origin.y),
                    f64::from(at.frame.origin.z),
                );
                p.cell = at.cell.0;
                p
            })
            .collect()
    }

    fn things(&self, landblock: u16) -> Vec<DoorwayThing> {
        self.placed()
            .filter(|(_, _, at, class)| {
                landblock_of(at.cell.0) == landblock
                    && at.cell.0 & 0xFFFF >= 0x0100
                    && !NOT_IN_DOORWAYS.contains(class)
            })
            .map(|(id, w, at, class)| DoorwayThing {
                id,
                name: w.pwd.name.clone(),
                class: class.to_owned(),
                x: f64::from(at.frame.origin.x),
                y: f64::from(at.frame.origin.y),
                z: f64::from(at.frame.origin.z),
            })
            .collect()
    }

    fn textures(&self) -> Vec<u32> {
        self.textures
            .as_deref()
            .map(super::files::hazards::read_hazard_textures)
            .unwrap_or_default()
    }

    fn hazard_world(&self) -> HazardWorld {
        hazard_world_of(self.frame)
    }

    fn doors(&self) -> Vec<DoorSighting> {
        self.placed()
            .filter_map(|(id, w, at, _)| {
                let puzzle = is_puzzle_gate_wcid(w.pwd.wcid);
                if !puzzle && !is_door_object(id, true, Some(w.pwd.bitfield), &w.pwd.name) {
                    return None;
                }
                Some(DoorSighting {
                    id,
                    name: if w.pwd.name.is_empty() {
                        "Door".to_owned()
                    } else {
                        w.pwd.name.clone()
                    },
                    cell: at.cell.0,
                    x: f64::from(at.frame.origin.x),
                    y: f64::from(at.frame.origin.y),
                    z: f64::from(at.frame.origin.z),
                    facing: way_through(&at.frame),
                    open: self
                        .frame
                        .world
                        .physics(pyreal_primitives::ObjectId(id))
                        .is_some_and(|p| p.state & DOOR_OPEN != 0),
                    puzzle,
                    usable: w
                        .pwd
                        .useability
                        .map_or(-1, |u| i32::try_from(u).unwrap_or(-1)),
                })
            })
            .collect()
    }

    fn seen(&self) -> Vec<super::dun_explore::SeenThing> {
        self.placed()
            .map(|(id, w, at, class)| super::dun_explore::SeenThing::new(id, w, Some(&at), class))
            .collect()
    }

    fn object(&self, id: u32) -> Option<super::dun_explore::SeenThing> {
        let oid = pyreal_primitives::ObjectId(id);
        let w = self.frame.world.tables.weenies.get(oid)?;
        let at = self.frame.places.object(oid);
        Some(super::dun_explore::SeenThing::new(
            id,
            w,
            at.as_ref(),
            crate::reads::class_of(w).1,
        ))
    }
}

/// The physics state of a door standing open (`IsDoorOpen`).
const DOOR_OPEN: u32 = 0x0000_0004;

/// The level way through a door placed at `frame`, a unit vector: its model's y axis.
pub(super) fn way_through(frame: &pyreal_primitives::Frame) -> Option<(f64, f64)> {
    use pyreal_primitives::frame::{l2g, localtoglobalvec};
    let y = pyreal_primitives::Vec3::new(0.0, 1.0, 0.0);
    let v = localtoglobalvec(l2g(frame.rotation), y);
    let (x, y) = (f64::from(v.x), f64::from(v.y));
    let len = (x * x + y * y).sqrt();
    (len > 0.9).then(|| (x / len, y / len))
}

impl super::Native {
    /// Where the hazard cells are kept, none without a settings folder.
    pub(super) fn hazard_store(&self) -> Box<dyn HazardStore> {
        match &self.files {
            Some(f) => Box::new(super::files::hazards::DungeonHazardStore::of(f)),
            None => Box::new(NoStore),
        }
    }

    /// Hunt On Login once the character's place is known (`TickLoginAutoStart`): in a dungeon
    /// the Dungeon Patrol, outdoors Auto-Combat and Hunting an area, as RynthAi picks between
    /// Patrol On Login and Hunt On Login when both are on. Hunt On Login alone in a dungeon
    /// starts the patrol too and says so, where RynthAi's hunt names the patrol and stays off.
    pub(super) fn login_start_step(&mut self) {
        if !self.login_start {
            return;
        }
        let Some(here) = self.world.obs.position else {
            return;
        };
        self.login_start = false;
        let indoors = here.indoors();
        let start = super::hunt::login_start(
            self.where_to_hunt.patrol_on_login,
            self.where_to_hunt.on_login,
            indoors,
        );
        if start == super::hunt::LoginStart::Nothing {
            return;
        }
        self.end_login_pause();
        if start == super::hunt::LoginStart::Patrol {
            self.want_patrol();
            return;
        }
        if indoors {
            self.tell(super::hunt::HUNT_ON_LOGIN_PATROLS.to_owned());
            self.want_patrol();
            return;
        }
        for f in [BotFeature::Combat, BotFeature::CombatRoam] {
            if !self
                .asks
                .iter()
                .any(|a| matches!(a, super::Ask::Switch(g, true) if *g == f))
            {
                self.asks.push(super::Ask::Switch(f, true));
            }
        }
    }

    /// The facts of this frame for the patrol.
    fn patrol_facts<'w>(
        &self,
        frame: &HookFrame<'_>,
        given_up: Vec<(usize, String)>,
        world: &'w dyn PatrolWorld,
    ) -> Facts<'w> {
        let hunt_route = self.hunt.route();
        let nav_path = match (&hunt_route, self.engine.meta().is_some()) {
            (Some(r), true) => format!("<embedded:{}>", r.name),
            (Some(_), false) => self.where_to_hunt.route.clone().unwrap_or_default(),
            (None, _) => String::new(),
        };
        Facts {
            now_ms: pyreal_primitives::num::to_i64_f64(frame.local_time * 1000.0),
            here: self.world.obs.position,
            portaling: self.world.obs.portal_space || self.death_recall.pending(),
            running: self.engine.is_allowed()
                && self.engine.phase() == pyreal_automation::Phase::Running,
            route_on: self.engine.is_on(BotFeature::CombatRoute),
            flag: self.where_to_hunt.patrol,
            hunt_route,
            nav_path,
            options: patrol_options_from(&self.where_to_hunt),
            portal_radius: patrol_portal_radius(&self.where_to_hunt),
            deaths: self.world.obs.deaths,
            keep_after_death: self.engine.is_on(BotFeature::CombatUnattended),
            unlock_doors: self.where_to_hunt.unlock_doors,
            given_up,
            world,
        }
    }

    /// The patrol's and the explore's frame: the pools sighted, the travel's answers, then the
    /// explore's tick (`TickDunExplore`) and the patrol's (`TickDunPatrolHazardReroute`), and
    /// what they asked for carried out.
    pub(super) fn dun_patrol_step(
        &mut self,
        frame: &HookFrame<'_>,
        nav: &mut crate::nav::Nav,
        actions: &mut crate::actions::ActionQueue,
    ) {
        let store = self.hazard_store();
        self.see_hazards(frame, store.as_ref());
        let world = FrameWorld {
            frame,
            textures: self.files.as_ref().map(|f| f.hazard_textures_path()),
        };
        for (id, outcome) in nav.take_patrols() {
            // The route maker's and dunnav-to's answers (`RunDunRouteRequest`).
            if self.dun_routes.owns(id) {
                self.dun_routes_answered(id, &outcome);
                continue;
            }
            if self.dun_nav_to.owns(id) {
                self.dun_nav_to_answered(id, &outcome);
                continue;
            }
            if self.camp.owns(id) {
                let dos = self.camp.answered(id, &outcome);
                self.patrol_do(dos, nav, frame, actions);
                continue;
            }
            let f = self.patrol_facts(frame, Vec::new(), &world);
            let dos = if self.dun_hunt.owns(id) {
                let x = self.hunt_facts(frame);
                self.dun_hunt
                    .answered(id, &outcome, &f, &x, &mut self.dun_patrol, store.as_ref())
            } else if self.dun_explore.owns(id) {
                let x = self.explore_facts();
                self.dun_explore.answered(
                    id,
                    &outcome,
                    &f,
                    &x,
                    &mut self.dun_patrol,
                    store.as_ref(),
                )
            } else {
                self.dun_patrol.answered(id, &outcome, &f)
            };
            self.patrol_do(dos, nav, frame, actions);
            // The dungeon hunt took over: an explore under way ends, its route left to the hunt.
            if self.dun_hunt.take_started() && self.dun_explore.is_active() {
                let mut dos = Vec::new();
                self.dun_explore.end(
                    pyreal_navigation::dungeon::DunExploreState::Stopped,
                    "the dungeon hunt took over",
                    false,
                    f.running,
                    &mut dos,
                );
                self.patrol_do(dos, nav, frame, actions);
            }
        }
        let given_up = self.ways_stuck(nav);
        let f = self.patrol_facts(frame, given_up.clone(), &world);
        let x = self.explore_facts();
        let dos = self
            .dun_explore
            .tick(&f, &x, &mut self.dun_patrol, store.as_ref());
        self.patrol_do(dos, nav, frame, actions);
        let f = self.patrol_facts(frame, given_up.clone(), &world);
        let x = self.hunt_facts(frame);
        let dos = self
            .dun_hunt
            .tick(&f, &x, &mut self.dun_patrol, store.as_ref());
        self.patrol_do(dos, nav, frame, actions);
        // The doors the opener gave up on: the patrol lays its lap round them, and the dungeon
        // hunt and the explore their walks.
        self.doors_refused(&nav.take_door_refusals());
        self.dun_patrol
            .note_doors_given_up(&self.hunt.doors_given_up());
        let f = self.patrol_facts(frame, given_up.clone(), &world);
        let dos = self.dun_patrol.tick(&f, store.as_ref());
        self.patrol_do(dos, nav, frame, actions);
        let f = self.patrol_facts(frame, Vec::new(), &world);
        let dos = self.dun_routes_step(frame, &f, store.as_ref(), nav);
        self.patrol_do(dos, nav, frame, actions);
        self.dun_nav_to_step(frame, &f, nav);
        let f = self.patrol_facts(frame, given_up, &world);
        let dos = self.camp_step(frame, &f);
        self.patrol_do(dos, nav, frame, actions);
        for line in self.dun_patrol.hazards.take_log() {
            cat_log!(info, "automation", LogCat::Navigation, "{line}");
        }
        // The patrol keeps the point it walks to after a fight (`KeepWaypointAfterPause`).
        self.hunt.set_keep_point(self.dun_patrol.is_active());
    }

    /// The route's points given up on since the last frame. Every detour for one used up and stuck
    /// there again: RynthAi's patrol and explore take it as a way they can't get through
    /// (`DetoursUsedUpAndStuck`), as the dungeon hunt does here.
    pub(super) fn ways_stuck(&mut self, nav: &mut crate::nav::Nav) -> Vec<(usize, String)> {
        let mut given_up = self.hunt.take_given_up();
        if let Some(why) = nav.take_stuck_for_good() {
            let ours = self.dun_patrol.is_active()
                || self.dun_hunt.is_active()
                || self.dun_explore.is_active()
                || self.camp.is_active();
            if let Some(i) = self.hunt.next_point().filter(|_| ours) {
                given_up.push((i, why));
            }
        }
        given_up
    }

    /// The doors the opener gave up on as locked, told to the lap, the dungeon hunt, the explore
    /// and Camp: each keeps them only while it runs.
    pub(super) fn doors_refused(&mut self, doors: &[pyreal_primitives::ObjectId]) {
        for door in doors {
            self.dun_patrol.note_door_refused(door.0, "is locked");
            self.dun_hunt.note_door_refused(door.0, "is locked");
            self.dun_explore.note_door_refused(door.0, "is locked");
            self.camp.note_door_refused(door.0, "is locked");
        }
    }

    /// A route laid for the hunt walked from point `start`. Hunting a route holds this very
    /// route, even when it has the points already walked, so the patrol, the explore and a walk
    /// know it for theirs.
    pub(super) fn install_walk(&mut self, route: Arc<Route>, start: usize) {
        self.route_trouble = None;
        self.hunt.install_route(route);
        self.hunt.set_next(Some(start));
    }

    /// What the patrol or the explore asked for, carried out.
    fn patrol_do(
        &mut self,
        dos: Vec<Do>,
        nav: &mut crate::nav::Nav,
        frame: &HookFrame<'_>,
        actions: &mut crate::actions::ActionQueue,
    ) {
        for d in dos {
            match d {
                Do::Ask(ask) => {
                    let explore = ask.explore.is_some();
                    let hunt = matches!(
                        ask.route,
                        Some(pyreal_navigation::dungeon::RouteAsk::Hunt(_))
                    );
                    let camp = matches!(
                        ask.route,
                        Some(pyreal_navigation::dungeon::RouteAsk::Camp(_))
                    );
                    let id = nav.ask_patrol(*ask);
                    if camp {
                        self.camp.asked_as(id);
                    } else if hunt {
                        self.dun_hunt.asked_as(id);
                    } else if explore {
                        self.dun_explore.asked_as(id);
                    } else {
                        self.dun_patrol.asked_as(id);
                    }
                }
                Do::Route(on) => {
                    if self.engine.is_on(BotFeature::CombatRoute) != on {
                        self.asks
                            .push(super::Ask::Switch(BotFeature::CombatRoute, on));
                    }
                }
                Do::Clear(route) => self.clear_explore_route(&route),
                Do::Use(id) => {
                    let sent = super::plan_of(pyreal_automation::Command::Use(id), frame).and_then(
                        |plan| {
                            actions
                                .push(super::NATIVE, plan, frame.local_time)
                                .map_err(|e| e.to_string())
                        },
                    );
                    if let Err(why) = sent {
                        cat_log!(
                            info,
                            "automation",
                            LogCat::Navigation,
                            "DunNav-Explore: the lever 0x{id:08X} could not be used: {why}"
                        );
                    }
                }
                Do::Pause => self.asks.push(super::Ask::Pause),
                Do::Switch(f, on) => self.asks.push(super::Ask::Switch(f, on)),
                Do::StandDown => self.rounds_give_way_to_camp(),
                Do::Install { route, start } => self.install_walk(route, start),
                Do::TurnOn => {
                    // Hunting an area and Hunting a route are not on together.
                    if self.engine.is_on(BotFeature::CombatRoam) {
                        self.asks
                            .push(super::Ask::Switch(BotFeature::CombatRoam, false));
                    }
                    for f in [BotFeature::Combat, BotFeature::CombatRoute] {
                        let off = super::Ask::Switch(f, false);
                        if !self.engine.is_on(f) || self.asks.contains(&off) {
                            self.asks.push(super::Ask::Switch(f, true));
                        }
                    }
                    if matches!(self.engine.phase(), pyreal_automation::Phase::Paused { .. }) {
                        self.asks.push(super::Ask::Resume);
                    }
                }
                Do::Flag(on) => self.set_patrol_flag(on),
                Do::Say(line) => {
                    cat_log!(info, "automation", LogCat::Navigation, "{line}");
                    self.world.told.push(line);
                }
                Do::Log(line) => cat_log!(info, "automation", LogCat::Navigation, "{line}"),
            }
        }
    }

    /// The objects looked through for lava and acid pools, once a second (`MaybeRegisterHazard`):
    /// one in the world, no creature and no gear, whose name is a pool's marks its cell, which is
    /// kept for later visits. A lava or acid sheet's cell is walked as a floor's.
    fn see_hazards(&mut self, frame: &HookFrame<'_>, store: &dyn HazardStore) {
        use pyreal_rules::weenie::item_type;
        self.read_learned();
        let world = hazard_world_of(frame);
        let mut learned = false;
        // A hot spot's own hurt line: the place the character stands is one to keep out of.
        if let Some(at) = frame.places.player() {
            for kind in frame
                .chat
                .iter()
                .filter_map(|l| pyreal_navigation::dungeon::known_hazards::hurt_kind(&l.body))
            {
                learned |= self.dun_patrol.learned.learn(
                    world,
                    spot_at(&at, HURT_REACH, kind, 0, &format!("hurt by {kind}")),
                );
            }
        }
        let now = frame.local_time;
        if self
            .hazards_seen_at
            .is_some_and(|t| now >= t && now - t < HAZARD_LOOK_EVERY)
        {
            self.write_learned(learned);
            return;
        }
        self.hazards_seen_at = Some(now);
        let gear = item_type::WEAPON_OR_CASTER
            | item_type::VESTEMENTS
            | item_type::JEWELRY
            | item_type::CREATURE;
        for (id, w) in frame.world.tables.weenies.iter() {
            let sheet = pyreal_navigation::dungeon::hazards::is_hazard_sheet_name(&w.pwd.name);
            if !(sheet || pyreal_navigation::dungeon::hazards::is_hazard_name(&w.pwd.name))
                || w.pwd.obj_type & gear != 0
            {
                continue;
            }
            let Some(at) = frame.places.object(id) else {
                continue;
            };
            if sheet {
                self.dun_patrol.hazards.note_sheet(at.cell.0);
                let kind = if w.pwd.name.to_ascii_lowercase().contains("acid") {
                    "acid"
                } else {
                    "fire"
                };
                learned |= self.dun_patrol.learned.learn(
                    world,
                    spot_at(&at, FLOOR_REACH, kind, w.pwd.wcid, &w.pwd.name),
                );
                continue;
            }
            self.dun_patrol.hazards.maybe_register_hazard(
                id.0,
                &w.pwd.name,
                Some(at.cell.0),
                store,
            );
        }
        self.write_learned(learned);
    }

    /// The learned spots of this world's folder, read again when the folder changes.
    fn read_learned(&mut self) {
        let path = self
            .files
            .as_ref()
            .map(|f| f.server_dir().join(LEARNED_HAZARDS));
        if path == self.dun_patrol.learned_from {
            return;
        }
        self.dun_patrol.learned = path
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|t| LearnedHazards::read(&t))
            .unwrap_or_default();
        self.dun_patrol.learned_from = path;
    }

    /// Keeps the learned spots, when one was learned.
    fn write_learned(&self, learned: bool) {
        if let (true, Some(path)) = (learned, &self.dun_patrol.learned_from) {
            let _ =
                super::files::layout::write_file(path, self.dun_patrol.learned.text().as_bytes());
        }
    }
}

/// The file in a server's folder the spots its world taught are kept in.
const LEARNED_HAZARDS: &str = "LearnedHazards.tsv";

/// Which server list of harmful spots the frame's world plays.
pub(crate) fn hazard_world_of(frame: &HookFrame<'_>) -> HazardWorld {
    frame
        .view
        .era()
        .map_or_else(Default::default, |e| HazardWorld::of(e.era, e.wire_1999))
}

/// A spot at `at` reaching `radius`.
fn spot_at(
    at: &pyreal_primitives::Position,
    radius: f64,
    kind: &str,
    wcid: u32,
    name: &str,
) -> KnownHazard {
    KnownHazard {
        cell: at.cell.0,
        x: f64::from(at.frame.origin.x),
        y: f64::from(at.frame.origin.y),
        z: f64::from(at.frame.origin.z),
        radius,
        kind: kind.to_owned(),
        wcid,
        name: name.to_owned(),
    }
}

#[cfg(test)]
#[path = "dun_patrol_tests.rs"]
mod tests;
