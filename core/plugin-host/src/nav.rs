//! Navigation: a plugin's movement of the player's character.
//!
//! A plugin never holds a key. It asks for a movement and the host steers the character the way a
//! player at the keyboard would: it turns the character in place toward the target with the
//! client's turn-to-heading movement, then sets the run lock (autorun) and lets it go on arrival,
//! stopping to turn again when the target drifts off to the side, unless it will pass within range
//! of it as it runs. The server sees ordinary
//! movement. A path of the plugin's own points (`nav.move_along`) is run with the forward key
//! instead, steered as a journey's walk is (the same follower), and waypoint routes
//! (`dereth.nav`) are walked so; the way round what stands in between is the client's own
//! planner's, asked for as a journey or a path (below). A follow (`nav.follow`) runs by the run
//! lock and steers by that follower too, turning with the turn keys as it runs and walking to
//! keep pace near its range (see [`crate::chase`]).
//!
//! One movement runs at a time across all plugins. Each is a promise:
//!
//! | action | completes | fails |
//! |---|---|---|
//! | `nav.move_to(target, range)` | within `range` metres of the target (on the ground) | `stuck` (no progress for 6 s), `timeout`, `target_gone`, `no_position`, `interrupted`, `stopped`, `replaced` |
//! | `nav.move_along(points, range)` | having come within `range` of each point in turn, opening a shut door on the way | `stuck` (no nearer for 6 s), `door_shut: …`, `no_position`, `interrupted`, `stopped`, `replaced` |
//! | `nav.follow(object, range)` | never; it keeps within `range` until stopped | `lost` (the object gone for 3 s), `interrupted`, `stopped`, `replaced` |
//! | `nav.face(heading)` | facing within 5° of the heading | `timeout` (3 s), `interrupted`, `stopped`, `replaced` |
//! | `nav.jump{ ms, heading, walk, direction }` | a frame after the leap | `timeout` (3 s to face), `hidden`, `interrupted`, `stopped`, `replaced` |
//! | `nav.motion(kind, ms, { walk })` | once the control has been held `ms` | `hidden`, `interrupted`, `stopped`, `replaced` |
//!
//! A turn the plugin asks for while it holds a control with no time (`nav.face` beside a held
//! `nav.motion`) is made beside it: the control stays held and its motion pending.
//!
//! After a teleport the server hides the character until the client's portal screen ends, and
//! nothing moves it on its legs until then: a jump, or a motion with a time, asked for meanwhile
//! presses its controls once the character is shown again, and fails `hidden` if it isn't within
//! [`HIDDEN_SECS`].
//!
//! A jump and a held motion press the game's own movement controls, as the client's own steering:
//! a jump faces its heading first, then presses the jump, and while it charges holds the walk key
//! and the direction it leaps in (a jump charged standing still goes the way the controls held
//! during its charge say), and lets go of the jump after `ms` (the power bar is full at a second).
//! Whatever the host holds is let go when the movement ends, however it ends; a jump still
//! charging then is put down without a leap.
//!
//! **The player and the server come first.** A movement fails `interrupted` the frame the player
//! moves the character themselves (a movement key, the run lock, a jump), and the frame the server
//! starts moving it (the approach to something used or attacked); after the player's own
//! movement, a movement no gesture asked for is refused for [`PLAYER_YIELD_SECS`]. While the
//! server has control, until it has answered what it walks to, a movement started since waits,
//! pressing nothing and asking no turn. While the player's own trip from the
//! interface's Travel is under way, a movement running fails `travelling` and every movement is
//! refused `travelling`, gesture or not, until it ends.
//!
//! **The run lock is let go only by whoever set it.** The host remembers whether it set the run
//! lock, and for which plugin: a movement's end, `nav.stop()`, and the plugin's unloading or
//! suspension let go of the run lock that plugin set, and nothing else. When the player works the
//! movement keys the run lock is theirs again, and the host never touches it until a plugin sets it
//! anew.
//!
//! **Journeys** (`nav.path_to`) are the client's own: the host asks the client's travel for one,
//! and the travel plans it over walking, the portals this world's store knows and the
//! character's recalls, and carries it out. A journey is a movement like the others: one runs at a
//! time across all plugins, starting one replaces any movement, starting any movement replaces it,
//! and the player's own movement ends it (`interrupted`). Its progress reaches the plugin that
//! asked as `nav.journey_planned`, `nav.journey_leg` and `nav.journey_learned` events, and the
//! host draws it (an arrow to the next leg's end, the way on the map and radar) unless the plugin
//! hides it. `nav.plan` answers the journey without moving.
//!
//! **Paths** (`nav.path`) are the travel's too: the walking route to a target, its corners and the
//! doors on it, answered without moving, as `nav.plan` is. Whether a straight line between two
//! places is clear (`nav.sight`) is the frame's own answer, swept through the body's world.

use crate::trace::cat_log;
use pyreal_automation::command::Steering;
use pyreal_client_runtime::frame_hook::{HookFrame, NavKey, NavRequest};
use pyreal_client_runtime::travel::{
    Learned, TravelAllow, TravelEvent, TravelLeg, TravelPlan, TravelRequest, TravelRoute,
    TravelTarget, NATIVE_TRIP,
};
use pyreal_navigation::{FollowConfig, Follower, NavPath, Steer, Waypoint};
use pyreal_plugin_api::LogCat;
use pyreal_plugin_api::Value;
use pyreal_primitives::{ObjectId, Position};

use crate::actions::Settled;
use crate::chase::{self, Chase, Drive};
use crate::overlay::Anchor;
use crate::places;

mod escape;
mod route_leg;
mod slide;
pub use escape::{
    by_trap, crosses_trap, in_trap, near_portal, nearest_named, on_foot, portals, runs_on_to,
    short_by, short_of_trap, stop_short_of_trap, traps, walks_up_to_trap, PORTAL_KEEP_OUT,
    TRAP_SWAY,
};
use route_leg::RouteLeg;

/// How far off the target's bearing, in degrees, a move to may be and still run; beyond it, it
/// stops and turns in place.
pub const TURN_TOLERANCE: f64 = 15.0;
/// Seconds without coming half a metre closer before a move fails as `stuck`.
pub const STUCK_SECS: f64 = 6.0;
/// Seconds a followed object may be out of sight before the follow fails as `lost`.
pub const LOST_SECS: f64 = 3.0;
/// The slowest pace a move is allowed, in metres a second, before it fails as `timeout`.
pub const SLOWEST_PACE: f64 = 2.0;
/// How long a face may take (RynthAi's `Jumper.FaceTimeout`).
pub const FACE_SECS: f64 = 5.0;
/// How near the heading a face must come, degrees, and how often its turn is asked again,
/// seconds (`FaceToleranceDeg`, `FaceRetry`).
pub const FACE_WITHIN: f64 = 1.0;
const FACE_RETRY: f64 = 0.1;
/// How far the body moves in a frame and still stands still, metres (both axes together), and how
/// long it stands still before the walk key held by a trap is let go of, seconds.
const STILL_STEP: f64 = 0.01;
const STILL_FOR: f64 = 0.5;

/// A turn within this many degrees, made while running, is set at once (the dead band of the
/// game's own move-to); a wider one is turned with a turn key held.
const STEER_BAND: f64 = 20.0;
/// How long a route's jump waits after its turn before it charges, seconds, and how long after
/// its leap the route waits on top of the charge (`Jumper`'s 150 ms and 2000 ms).
const JUMP_TURN_SETTLE: f64 = 0.15;
const JUMP_LANDING: f64 = 2.0;
/// How far off its heading a jump that turns first may leap, degrees.
const JUMP_FACE_WITHIN: f64 = 5.0;
/// How long a movement waits for a character the server hides to be shown: longer than any
/// portal screen that ends.
pub const HIDDEN_SECS: f64 = 30.0;
/// A move running at its target goes on running without turning when it passes the target by
/// no more than this share of its range: it arrives without the stop.
pub const PASS_WITHIN: f64 = 0.95;
/// How long a turn is given to finish before it is asked for again.
pub const TURN_RETRY_SECS: f64 = 2.0;
/// Seconds after the player moves the character themselves during which a movement no gesture
/// asked for is refused.
pub use pyreal_plugin_api::pace::PLAYER_YIELD_SECS;
/// The longest a jump is charged: the power bar is full at a second.
pub const JUMP_MAX_SECS: f64 = 1.0;
/// The longest a motion is held in one movement.
pub const MOTION_MAX_SECS: f64 = 10.0;
/// The most plans and walking routes (`nav.plan`, `nav.path`) one plugin may wait on at once.
pub const MAX_WAITING_PLANS: usize = 16;
/// How near a shut door across its way a move along comes before it uses the door, metres, and
/// how far to either side of the way the door may stand.
pub const DOOR_NEAR: f64 = 1.5;
pub const DOOR_ACROSS: f64 = 1.0;
/// Seconds a used door is waited for before it is used again, and how many uses it is given, as
/// a journey's walk gives a door.
pub const DOOR_WAIT: f64 = 4.0;
pub const DOOR_TRIES: u32 = 4;
/// A walk that opens doors as it goes takes one for on its way this far to either side of it,
/// and no higher or lower than this, metres (RynthAi's figures).
const PATH_DOOR_ACROSS: f64 = 1.5;
const PATH_DOOR_RISE: f64 = 4.0;
/// Seconds a journey stands within its range of its end with a shut door between, time enough for
/// the door to answer a use, before it ends there.
const SHUT_OUT_SECS: f64 = 3.0;
/// How far it may shift, metres, and still be standing there: past this it is on its way round.
const SHUT_OUT_SPOT: f64 = 1.5;
/// RynthAi's door timing (`DoorInteractionController`), seconds: how long the server has to
/// answer a use, the swing after its answer, how long a use waits on the client's busy count,
/// how long after portal space before a door is used, and the stand after the last use fails.
const DOOR_ANSWER: f64 = 6.0;
const DOOR_SETTLE: f64 = 1.2;
const DOOR_BUSY_WAIT: f64 = 2.5;
const DOOR_POST_PORTAL: f64 = 1.5;
const DOOR_COOLDOWN: f64 = 5.0;
/// A door that opened is left alone this long, seconds, and one the server says is locked this
/// long (`DoorOpenedSkipMs`, `DoorLockedSkipMs`).
const DOOR_OPENED_SKIP: f64 = 60.0;
const DOOR_LOCKED_SKIP: f64 = 30.0;
/// Uses of a door that stays shut before the cooldown (`DoorMaxAttempts`).
const DOOR_ATTEMPTS: u32 = 3;
/// The keys tried on a locked door, one of each name, and the lockpicks after them
/// (`DoorMaxKeyTries`, `DoorMaxPicks`).
const DOOR_KEYS: usize = 4;
const DOOR_PICKS: u32 = 3;
/// A follow opens only a door shut right in front of the character, this near along its way
/// (RynthAi's `FollowDoorYd`), and shut this many seconds with the character at it
/// (`FollowDoorWaitMs`): the leader opens the doors, and a use on top of theirs shuts the door
/// again.
pub const FOLLOW_DOOR: f64 = 2.5;
pub const FOLLOW_DOOR_WAIT: f64 = 1.0;
/// The server's answer to a use: too busy (`DoorTooBusyErr`).
const DOOR_TOO_BUSY: u32 = 0x1D;

/// Where a walk's door stands (`DoorState`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum DoorState {
    /// A use is wanted, since then: it goes once the client is not busy.
    Pending { since: f64 },
    /// The use went then, with no answer yet.
    Opening { sent: f64 },
    /// The server answered then, with this error, and the door has a moment to swing.
    Settling { sent: f64, at: f64, err: u32 },
    /// A key (or a lockpick) went on the door then, with no answer yet.
    Unlocking { sent: f64, key: bool },
    /// Given up for now, since then.
    Cooldown { since: f64 },
}

/// Who asks for a locked door a route's journey stands at.
const JOURNEY: &str = "a route's way round";

/// The door a walk is opening.
#[derive(Debug, Clone, Copy)]
struct DoorWork {
    door: ObjectId,
    state: DoorState,
    attempts: u32,
    /// Who asked for the door, when not the walk's own look for one ([`Nav::ask_door`]): the
    /// opener's lines name it (RynthAi's `RequestDoorOpen(door, by)`).
    asked: Option<&'static str>,
    /// A walk running has stood for the asked door.
    stood: bool,
    /// Auto-Unlock Doors goes for this door, the key or lockpick to use on it next (`true` for a
    /// key), and the lockpicks used.
    unlocks: bool,
    tool: Option<(ObjectId, bool)>,
    picks: u32,
}

impl DoorWork {
    /// What the opener's lines say of who asked for the door.
    fn by(&self) -> String {
        self.asked
            .map_or_else(String::new, |who| format!(" (asked for by {who})"))
    }
}
/// The most points one move along takes.
pub const PATH_POINTS: usize = 4096;
/// How many frames what a movement ran with stays held once it has arrived, for the plugin's
/// next movement to take up: one to hear of the arrival, and one more to answer it.
pub const CHAIN_FRAMES: u32 = 2;
/// And at most this long, in seconds, however few frames that is: at a low frame rate the
/// plugin has the one frame it hears of the arrival in.
pub const CHAIN_SECS: f64 = 0.1;
/// A route's leg with another to walk after it holds the run longer: the engine hears of the
/// arrival, moves its route on and asks for the next walk.
pub const ROUTE_CHAIN_FRAMES: u32 = 6;
pub const ROUTE_CHAIN_SECS: f64 = 0.3;
/// How long, in seconds, a change of the run lock asked of the client stands for the lock
/// before the client shows it: it takes the change a frame or more later.
pub const LOCK_ASKED_SECS: f64 = 0.5;

/// A movement.
#[derive(Debug, Clone, PartialEq)]
pub enum Goal {
    /// Rest until the owner lets go or another movement takes over.
    Sit,
    MoveTo {
        target: Anchor,
        range: f64,
    },
    /// Run through the plugin's own points in turn, coming within `range` of each.
    MoveAlong {
        points: Vec<Position>,
        range: f64,
    },
    /// Follow `object` within `range`; through the portal it takes when `portals`
    /// ([`chase::portals::Lead`]).
    Follow {
        object: ObjectId,
        range: f64,
        portals: bool,
    },
    /// Face `heading`: turned to as the client turns, or set on the body at once (`at_once`).
    Face {
        heading: f64,
        at_once: bool,
    },
    /// Face `heading` (when given), charge the jump for `hold` seconds holding the walk key and
    /// `direction` (when given), then leap.
    Jump {
        heading: Option<f64>,
        hold: f64,
        walk: bool,
        direction: Option<NavKey>,
        /// A route's jump, as RynthAi's `Jumper` makes one: the heading set at once with a moment
        /// to settle, and the jump done only [`JUMP_LANDING`] and its charge after the leap.
        settle: bool,
    },
    /// Hold one movement control, and a strafe `also` beside a forward or backward one (a
    /// diagonal), for `secs` seconds, or until the plugin lets it go when `None`; with the walk
    /// key when `walk`.
    Motion {
        key: NavKey,
        also: Option<NavKey>,
        secs: Option<f64>,
        walk: bool,
    },
}

impl Goal {
    /// Whether it holds a moving control (not a turn) with no time, until the plugin lets
    /// it go: a turn the plugin asks for meanwhile is made beside it.
    const fn holds_on(&self) -> bool {
        matches!(
            self,
            Self::Motion {
                secs: None,
                key: NavKey::Forward | NavKey::Backward | NavKey::StrafeLeft | NavKey::StrafeRight,
                ..
            }
        )
    }

    #[must_use]
    pub const fn action(&self) -> &'static str {
        match self {
            Self::MoveTo { .. } => "nav.move_to",
            Self::MoveAlong { .. } => "nav.move_along",
            Self::Follow { .. } => "nav.follow",
            Self::Face { .. } => "nav.face",
            Self::Jump { .. } => "nav.jump",
            Self::Motion { .. } => "nav.motion",
            Self::Sit => "nav.sit",
        }
    }

    /// Whether it runs the character by the run lock.
    const fn uses_run_lock(&self) -> bool {
        matches!(self, Self::MoveTo { .. } | Self::Follow { .. })
    }
}

/// What a movement that arrived ran with, held a moment for the plugin's next.
#[derive(Debug, Clone)]
struct Chain {
    plugin: String,
    frames: u32,
    until: f64,
    /// The steering of a move along that arrived: the next goes on from it.
    follower: Option<Follower>,
}

/// Which shut doors a walk opens as it goes (RynthAi's Open Doors While Navigating).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpensDoors {
    /// How near a door must be, metres.
    pub range: f64,
    /// Only a door across the way to the point and on to the next; else any within range.
    pub on_path: bool,
}

#[derive(Debug, Clone)]
struct Running {
    plugin: String,
    id: i64,
    goal: Goal,
    started: f64,
    /// The closest the character has come, and when.
    best: Option<(f64, f64)>,
    /// How far the target was when the move began.
    from: Option<f64>,
    /// When the followed object was last seen.
    seen: f64,
    /// The last heading turned to, and when.
    turned: Option<(f64, f64)>,
    /// When the host pressed the movement's controls (a jump's charge, a held motion).
    pressed: Option<f64>,
    /// Since when it has waited for the character, which the server hides, to be shown.
    hidden_since: Option<f64>,
    /// When a jump leapt.
    leapt: Option<f64>,
    /// A move along's steering, once it has set out.
    follower: Option<Follower>,
    /// The steering of the plugin's move along before this one, which it goes on from.
    before: Option<Follower>,
    /// The shut door a move along is opening: the door, when it was last used, and how many
    /// times.
    door: Option<(ObjectId, f64, u32)>,
    /// A follow's reckoning of its object and its steering.
    chase: Option<Chase>,
    /// A follow's look out for the portal its object takes, and whether it uses that portal: the
    /// server's walk into it and the teleport don't end the follow.
    lead: Option<chase::portals::Lead>,
    portal_use: bool,
    /// A hunt's straight walk: how it gets itself unstuck.
    walk: Option<escape::Escape>,
    /// A route's leg: its steering.
    leg: Option<RouteLeg>,
    /// A walk that opens doors as it goes.
    opens: Option<OpensDoors>,
    /// A short walk to beside a trap, walked on the forward key rather than run.
    walked_up: bool,
    /// A journey it goes on by takes no drop off a ledge.
    no_drops: bool,
}

/// Where the town `name` stands on the game's map, metres across the world: a portal named for it
/// ("Portal to Holtburg") comes out near it.
fn town(
    map: Option<&[pyreal_client_contract::panels::map::MapPlace]>,
    name: &str,
) -> Option<(f64, f64)> {
    use pyreal_client_contract::panels::map::MapPlaceKind;
    let p = map?
        .iter()
        .find(|p| p.kind == MapPlaceKind::Town && p.name.eq_ignore_ascii_case(name))?;
    let at = places::from_map(p.ns, p.ew, 0.0)?;
    let (x, y, _) = places::global(&at);
    Some((x, y))
}

/// The appraised property a door's lock is picked against (its resistance, as an appraisal
/// tells it).
const RESIST_LOCKPICK: u32 = 173;

/// What the client knows of `door`: its id, its name, and its lock's resistance to picking once
/// it has been appraised.
fn door_value(world: &pyreal_client_model::World, door: ObjectId) -> Value {
    let name = world.weenie(door).map(|w| w.pwd.name.clone());
    let resist = world.appraisal.get(door).and_then(|p| {
        p.tables
            .ints
            .as_ref()?
            .entries
            .iter()
            .find(|(k, _)| *k == RESIST_LOCKPICK)
            .map(|(_, v)| i64::from(*v))
    });
    Value::map()
        .with("object", door.0)
        .with("name", name)
        .with("resist", resist)
}

/// A journey asked of the client's travel.
#[derive(Debug, Clone)]
struct Journey {
    plugin: String,
    /// The plugin's promise.
    id: i64,
    /// The travel's own id for it.
    travel: u64,
    /// Whether the host draws it.
    show: bool,
    /// Where it may end sooner, and within how many metres ([`Nav::journey_ends_within`]).
    near: Option<(Position, f64)>,
    /// Since when and where it has stood that near with a shut door between.
    shut_out: Option<(f64, Position)>,
}

/// Where the engine's own walk goes ([`Nav::own_walk`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OwnWalk {
    Straight(Position),
    /// The travel's id for its journey.
    Journey(u64),
}

/// Whether a shut door stands on the straight way from `here` to `to`.
fn shut_door_between(frame: &HookFrame<'_>, here: &Position, to: &Position) -> bool {
    let (ax, ay, az) = places::global(here);
    let (bx, by, _) = places::global(to);
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = (dx * dx + dy * dy).max(1e-6);
    frame.world.tables.weenies.iter().any(|(id, w)| {
        crate::reads::class_of(w).1 == "Door"
            && crate::reads::open(frame, id) != Some(true)
            && frame.places.object(id).is_some_and(|at| {
                let (x, y, z) = places::global(&at);
                let t = ((x - ax) * dx + (y - ay) * dy) / len2;
                let across = ((x - ax - t * dx).powi(2) + (y - ay - t * dy).powi(2)).sqrt();
                (0.0..=1.0).contains(&t)
                    && across <= PATH_DOOR_ACROSS
                    && (z - az).abs() <= PATH_DOOR_RISE
            })
    })
}

/// A dungeon patrol the travel built: the patrol or why there is none, with the lines its build
/// wrote to the log (`TryBuildDunPatrol`).
pub type PatrolAnswer = std::sync::Arc<pyreal_navigation::dungeon::PatrolOutcome>;

/// The movement in progress, if any.
#[derive(Debug, Default)]
pub struct Nav {
    running: Option<Running>,
    /// The journey in progress, if any.
    journey: Option<Journey>,
    /// Plans asked for and not yet answered: travel id to the plugin and its promise.
    plans: std::collections::BTreeMap<u64, (String, i64)>,
    /// Walking routes asked for (`nav.path`) and not yet answered, the same way.
    routes: std::collections::BTreeMap<u64, (String, i64)>,
    /// Places asked about (`nav.where`) and not yet answered, the same way.
    wheres: std::collections::BTreeMap<u64, (String, i64)>,
    /// Cells asked for (`nav.rooms`) and not yet answered, the same way.
    cells: std::collections::BTreeMap<u64, (String, i64)>,
    /// Movements that ended beside the one a call or a step answers, to be settled with it.
    ended: Vec<Settled>,
    /// Dungeon rooms asked for by the engine: travel id to the asker's id (the dungeon).
    rooms: std::collections::BTreeMap<u64, i64>,
    /// Walking routes asked for by the engine and not yet answered: travel id to the asker's.
    walks: std::collections::BTreeMap<u64, u64>,
    /// Those the travel answered, for the engine to take.
    walks_news: Vec<(u64, Result<TravelRoute, String>)>,
    /// Rooms the travel answered, for the engine to take.
    rooms_news: Vec<(
        i64,
        Result<std::sync::Arc<pyreal_navigation::RoomGraph>, String>,
    )>,
    /// Dungeon patrols asked for and not yet answered, by travel id.
    patrols: std::collections::BTreeSet<u64>,
    /// Patrols the travel answered, for the engine to take.
    patrols_news: Vec<(u64, PatrolAnswer)>,
    next_travel: u64,
    /// Requests for the travel, sent at the next step.
    travel_out: Vec<TravelRequest>,
    /// The plugin the run lock is on for, when the host set it: only this is let go.
    run_owner: Option<String>,
    /// The run lock last asked of the client, and when, until the client shows it.
    lock_asked: Option<(bool, f64)>,
    /// The run lock the host wants and the client does not show yet.
    lock_wanted: Option<bool>,
    /// The run lock a plugin asked for directly (`nav.autorun`), applied at the next step.
    asked_run: Option<(String, bool)>,
    /// A let-go of the run lock the host set, due at the next step.
    release: bool,
    /// When the player last moved the character themselves.
    player_moved: Option<f64>,
    /// The player's own trip from the interface was under way at the last step.
    trip_under_way: bool,
    /// Since when the server has had control of the character's movement: the movement running
    /// waits, its clock stopped.
    server_parked: Option<f64>,
    /// The movement controls the host holds for the movement running.
    held: Vec<NavKey>,
    /// The host sat the character down, and stands it up again when the sit ends.
    seated: bool,
    /// The doors the server has answered a use of as locked, until one is seen open: a move along
    /// meeting one does not use it again.
    locked_doors: std::collections::BTreeSet<ObjectId>,
    /// The character the doors and snags remembered are of: another may hold the key.
    doors_of: Option<ObjectId>,
    /// The doors a walk could not open as it went by, until when it leaves each alone.
    left_doors: std::collections::BTreeMap<ObjectId, f64>,
    /// The door a walk is opening, as RynthAi's `DoorInteractionController` opens one.
    door_work: Option<DoorWork>,
    /// Auto-Unlock Doors is on, and the names of the keys tried on the door being opened.
    pub unlock_doors: bool,
    door_keys: Vec<String>,
    /// The shut door in front of a follow, and since when.
    follow_door: Option<(ObjectId, f64)>,
    /// The doors the opener gave up on because the server said they are locked, since the
    /// dungeon patrol last asked ([`Nav::take_door_refusals`]).
    door_refusals: Vec<ObjectId>,
    /// A fight had the turn at the last frame ([`Nav::door_turn`]).
    door_fought: bool,
    /// When the character was last in portal space: no door is used for a moment after.
    last_portal: f64,
    /// A movement just arrived, what it ran with still held.
    chain: Option<Chain>,
    /// What an arrival held was let go of for another action of the plugin's, which waits a
    /// frame for the character to stand.
    standing_first: bool,
    /// A journey was ended for the movement starting: the travel lets go of the keys later in
    /// this frame, so the movement presses none, and asks no turn, before the next.
    travel_letting_go: bool,
    /// Progress to tell the plugins at the next step: plugin, event, data.
    progress: Vec<(String, &'static str, Value)>,
    /// Controls to let go of at the next step: the movement holding them ended between frames.
    unheld: Vec<NavKey>,
    /// A plugin's held control (a motion with no time) kept on beside its turn: the motion
    /// running again once the turn ends.
    beside: Option<Running>,
    /// When the client's turn-to-heading was last asked for, while one may still be under way.
    turn_asked: Option<f64>,
    /// The door each failed move along could not get through, by plugin and promise: what its
    /// `action.failed` carries.
    shut_doors: std::collections::BTreeMap<(String, i64), Value>,
    /// Where straight walks stopped getting closer.
    snags: Vec<escape::SnagSpot>,
    /// The engine's walks getting unstuck, across walks.
    recovery: escape::Recovery,
    /// A straight walk gone on as a journey on foot: the journey's travel id, and the walk to
    /// take up again when it ends without arriving.
    parked: Option<(u64, Box<Running>)>,
    /// The native automation's journeys never cross a known trap (RynthSuite's Traverse Known
    /// Traps off).
    pub keep_off_traps: bool,
    /// The known traps where the character is, each with its reach: the native automation walks
    /// by them ([`escape::WALK_BY_TRAP`]).
    pub walk_by: Vec<(Position, f64)>,
    /// Whether the walk key is held for a trap near by.
    walking_by_trap: bool,
    /// Where the character stood last frame, and since when it has stood still: the walk key
    /// held by a trap is let go of once the body is at rest.
    walk_place: Option<(f64, f64)>,
    walk_still_since: Option<f64>,
    /// How far the character runs on after the run is let go (RynthAi's slide).
    slide: slide::Slide,
    /// The creatures that stopped journeys, by plugin and promise, until their failures are told.
    blockers: std::collections::BTreeMap<(String, i64), Value>,
}

/// Whether the server hides the player's character.
fn hidden(world: &pyreal_client_model::World) -> bool {
    world
        .player
        .and_then(|id| world.physics(id))
        .is_some_and(|p| p.state & pyreal_protocol::objects::physics_state::HIDDEN_PS != 0)
}

impl Running {
    /// Goes on after `waited` seconds parked: the wait counts toward no time-out, and the turn is
    /// asked again.
    fn resume(&mut self, waited: f64) {
        self.started += waited;
        self.seen += waited;
        if let Some(best) = self.best.as_mut() {
            best.1 += waited;
        }
        self.turned = None;
    }
}

fn settled(r: &Running, result: Result<Value, String>) -> Settled {
    Settled {
        plugin: r.plugin.clone(),
        id: r.id,
        action: r.goal.action(),
        result,
    }
}

impl Nav {
    /// Start `goal` for `plugin` as action `id`: a movement already running fails `replaced`.
    pub fn start(&mut self, plugin: &str, id: i64, goal: Goal, now: f64) -> Option<Settled> {
        if let Some(s) = self.end_journey("replaced") {
            self.travel_letting_go = true;
            return self.start(plugin, id, goal, now).or(Some(s));
        }
        let old = self.running.take();
        // A turn the plugin asks for while it holds a control is made beside it, the control
        // held on; anything else ends the held control too.
        let turning = matches!(goal, Goal::Face { .. });
        let (old, keep) = match old {
            Some(r) if turning && r.plugin == plugin && r.goal.holds_on() => {
                self.beside = Some(r);
                (None, true)
            }
            Some(r) if turning && r.plugin == plugin && self.beside.is_some() => (Some(r), true),
            old => {
                self.end_beside("replaced");
                (old, false)
            }
        };
        let chain = self.chain.take();
        let along = matches!(goal, Goal::MoveAlong { .. });
        // The plugin's move along before this one, under way or just arrived.
        let before = along
            .then(|| match (&old, &chain) {
                (Some(r), _) if r.plugin == plugin => {
                    r.follower.clone().or_else(|| r.before.clone())
                }
                (None, Some(c)) if c.plugin == plugin => c.follower.clone(),
                _ => None,
            })
            .flatten();
        // Whom the run lock is held for by a movement: only the same plugin's next that runs by
        // it takes it over, and any other has it let go.
        let locked = match (&old, &chain) {
            (Some(r), _) if r.goal.uses_run_lock() => Some(&r.plugin),
            (None, Some(c)) => Some(&c.plugin),
            _ => None,
        };
        if let Some(p) = locked {
            if p != plugin || !goal.uses_run_lock() {
                self.let_go(p);
            }
        }
        // A goal that does not run lets go of the run lock the one it replaces set.
        if old.is_some() && !goal.uses_run_lock() {
            if let Some(owner) = self.run_owner.clone() {
                self.let_go(&owner);
            }
        }
        if along {
            // It runs with the forward key: a run lock the host set is let go, as for a journey.
            if let Some(owner) = self.run_owner.clone() {
                self.let_go(&owner);
            }
        }
        if before.is_none() && !keep {
            self.drop_held();
        }
        self.running = Some(Running {
            plugin: plugin.to_owned(),
            id,
            goal,
            started: now,
            best: None,
            from: None,
            seen: now,
            turned: None,
            pressed: None,
            hidden_since: None,
            leapt: None,
            follower: None,
            before,
            door: None,
            chase: None,
            lead: None,
            portal_use: false,
            walk: None,
            leg: None,
            opens: None,
            walked_up: false,
            no_drops: false,
        });
        old.map(|r| settled(&r, Err("replaced".into())))
    }

    /// The straight walk just started is a route's leg: it is steered as RynthAi steers one,
    /// running on toward `next` after it when there is one (its corner rounded when `round`),
    /// and turning in place first when `turn_first` (the first leg after a teleport).
    pub fn steer_as_route(
        &mut self,
        steering: Steering,
        next: Option<Position>,
        round: bool,
        tight: bool,
        turn_first: bool,
    ) {
        if let Some(r) = self.running.as_mut() {
            let leg = RouteLeg::new(steering, next, round, tight);
            r.leg = Some(if turn_first { leg.turning_first() } else { leg });
            Self::walk_is_route(r);
        }
    }

    /// The straight walk just started is one of automation's own: it turns and runs as a route's
    /// leg does, so RynthAi's steering settings hold for it too.
    pub fn steer_as_walk(&mut self, steering: Steering) {
        if let Some(r) = self.running.as_mut() {
            r.leg = Some(RouteLeg::walk(steering));
        }
    }

    /// The straight walk just started never goes down a ledge, where it goes on by a journey.
    pub fn keep_off_drops(&mut self) {
        if let Some(r) = self.running.as_mut() {
            r.no_drops = true;
        }
    }

    /// The straight walk just started is a short one to beside a trap: it goes on the forward key
    /// (walked, by [`escape::WALK_BY_TRAP`]) and not under the run lock. A run let go of a moment
    /// after it began plays its run cycle out at full speed, metres past where it stopped.
    pub fn walk_up(&mut self) {
        if let Some(r) = self.running.as_mut() {
            r.walked_up = true;
        }
    }

    /// The walk just started opens doors as it goes.
    pub fn open_doors_on_walk(&mut self, doors: OpensDoors) {
        if let Some(r) = self.running.as_mut() {
            r.opens = Some(doors);
        }
    }

    /// The controls held for the movement that just ended between frames are let go at the next
    /// step.
    fn drop_held(&mut self) {
        self.unheld.append(&mut self.held);
    }

    /// Press `key` for the movement running.
    fn press(&mut self, frame: &mut HookFrame<'_>, key: NavKey) {
        frame.nav(NavRequest::Hold(key, true));
        self.held.push(key);
    }

    /// Let go of every control in `keys`: a jump still charging is put down without a leap.
    fn let_go_of(frame: &mut HookFrame<'_>, keys: &mut Vec<NavKey>) {
        for key in keys.drain(..) {
            if key == NavKey::Jump {
                frame.nav(NavRequest::CancelJump);
            } else {
                frame.nav(NavRequest::Hold(key, false));
            }
        }
    }

    /// Let go of what a movement that just arrived ran with.
    fn drop_chain(&mut self) {
        if let Some(c) = self.chain.take() {
            self.let_go(&c.plugin);
            self.drop_held();
        }
    }

    /// `plugin` asks for something other than a movement: what its movement that just arrived
    /// ran with is let go of, and the action waits for that ([`Self::take_standing_first`]).
    pub fn act_instead(&mut self, plugin: &str) {
        if self.chain.as_ref().is_some_and(|c| c.plugin == plugin) {
            self.drop_chain();
            self.standing_first = true;
        }
    }

    /// Whether this frame's action waits for the character to stand, having just been let go of.
    pub fn take_standing_first(&mut self) -> bool {
        std::mem::take(&mut self.standing_first)
    }

    /// Press `key` or let go of it, as `down` says, where it is not so already.
    fn set_held(&mut self, frame: &mut HookFrame<'_>, key: NavKey, down: bool) {
        if self.held.contains(&key) == down {
            return;
        }
        if down {
            self.press(frame, key);
        } else {
            frame.nav(NavRequest::Hold(key, false));
            self.held.retain(|k| *k != key);
        }
    }

    /// Hold the turn key of `turn` (right when true), or neither.
    fn set_turn(&mut self, frame: &mut HookFrame<'_>, turn: Option<bool>) {
        // The one let go first: the game takes the key pressed last.
        if turn != Some(true) {
            self.set_held(frame, NavKey::TurnRight, false);
        }
        if turn != Some(false) {
            self.set_held(frame, NavKey::TurnLeft, false);
        }
        if let Some(right) = turn {
            let key = if right {
                NavKey::TurnRight
            } else {
                NavKey::TurnLeft
            };
            self.set_held(frame, key, true);
        }
    }

    /// The travel's next id.
    fn travel_id(&mut self) -> u64 {
        self.next_travel += 1;
        self.next_travel
    }

    /// End the journey in progress with `reason`, asking the travel to stop it: its promise's
    /// settlement.
    fn end_journey(&mut self, reason: &str) -> Option<Settled> {
        let j = self.journey.take()?;
        self.journey_stopped(j.travel);
        self.travel_out.push(TravelRequest::Cancel {
            id: j.travel,
            reason: reason.to_owned(),
        });
        Some(Settled {
            plugin: j.plugin,
            id: j.id,
            action: "nav.path_to",
            result: Err(reason.to_owned()),
        })
    }

    /// Start a journey for `plugin` as action `id`: any movement or journey running fails
    /// `replaced`.
    pub fn start_journey(
        &mut self,
        plugin: &str,
        id: i64,
        target: TravelTarget,
        allow: TravelAllow,
        show: bool,
    ) -> Vec<Settled> {
        let mut out: Vec<Settled> = self.end_journey("replaced").into_iter().collect();
        self.drop_chain();
        if let Some(r) = self.running.take() {
            if let Some(owner) = self.run_owner.clone() {
                self.let_go(&owner);
            }
            self.drop_held();
            out.push(settled(&r, Err("replaced".into())));
        }
        let travel = self.travel_id();
        let allow = TravelAllow {
            cross_traps: allow.cross_traps
                && !(self.keep_off_traps && plugin == crate::automation::NATIVE),
            remembers_creatures: allow.remembers_creatures
                && !crate::actions::of_rynthsuite(plugin),
            ..allow
        };
        self.travel_out.push(TravelRequest::Go {
            id: travel,
            target,
            allow,
        });
        self.journey = Some(Journey {
            plugin: plugin.to_owned(),
            id,
            travel,
            show,
            near: None,
            shut_out: None,
        });
        out
    }

    /// The journey just started ends within `range` of `to` once the body can walk straight there,
    /// as a straight walk does: a monster's own body may hold the spot itself.
    pub fn journey_ends_within(&mut self, to: Position, range: f64) {
        if let Some(j) = self.journey.as_mut() {
            j.near = Some((to, range));
        }
    }

    /// The journey near enough to where it goes ([`Self::journey_ends_within`]), stopped as done.
    fn journey_near(&mut self, frame: &HookFrame<'_>) -> Option<Settled> {
        let (to, range) = self.journey.as_ref()?.near?;
        let here = frame.places.player()?;
        let distance = places::distance(&here, &to);
        let now = frame.local_time;
        let straight = distance <= range && self.goes_straight(frame, &here, &to, now);
        if !straight {
            let shut = distance <= range && shut_door_between(frame, &here, &to);
            let j = self.journey.as_mut()?;
            j.shut_out = shut.then(|| {
                j.shut_out
                    .filter(|(_, at)| places::distance(&here, at) <= SHUT_OUT_SPOT)
                    .unwrap_or((now, here))
            });
            // As near as it gets on this side of the door.
            if j.shut_out.is_some_and(|(t, _)| now - t >= SHUT_OUT_SECS) {
                return self.end_journey("door_shut");
            }
            return None;
        }
        let mut done = self.end_journey("near enough")?;
        done.result = Ok(Value::map().with("distance", (distance * 10.0).round() / 10.0));
        Some(done)
    }

    /// Start a walk through `places` in turn for `plugin` as action `id`, without stopping
    /// between them ([`TravelRequest::Through`]): any movement or journey running fails
    /// `replaced`.
    pub fn start_through(
        &mut self,
        plugin: &str,
        id: i64,
        places: Vec<Position>,
        allow: TravelAllow,
    ) -> Vec<Settled> {
        let mut out = self.start_journey(plugin, id, TravelTarget::Place(places[0]), allow, false);
        // The journey just asked for is the walk through: its request is replaced.
        if let Some(TravelRequest::Go {
            id: travel, allow, ..
        }) = self.travel_out.pop()
        {
            self.travel_out.push(TravelRequest::Through {
                id: travel,
                places,
                allow,
            });
        } else {
            out.clear();
        }
        out
    }

    /// The portal standing at `at` took the character nowhere: left out of plans for `secs`.
    pub fn leave_portal_out(&mut self, at: Position, secs: f64) {
        self.travel_out
            .push(TravelRequest::LeavePortalOut { at, secs });
    }

    /// Leave `recall`, by an item (`item`) or otherwise, out of every plan for `secs` seconds.
    pub fn leave_recall_out(&mut self, recall: pyreal_navigation::Recall, item: bool, secs: f64) {
        self.travel_out
            .push(TravelRequest::LeaveRecallOut { recall, item, secs });
    }

    /// The floor at `at` hurt the character: the travel keeps walks out of floors like it.
    pub fn tell_hazard(&mut self, at: Position) {
        self.travel_out.push(TravelRequest::Hazard { at });
    }

    /// How many plans and walking routes `plugin` is waiting on.
    #[must_use]
    pub fn waiting_plans(&self, plugin: &str) -> usize {
        self.plans
            .values()
            .chain(self.routes.values())
            .filter(|(p, _)| p == plugin)
            .count()
    }

    /// Ask the travel for the journey to `target` without moving, for `plugin`'s action `id`.
    pub fn plan(&mut self, plugin: &str, id: i64, target: TravelTarget, allow: TravelAllow) {
        let travel = self.travel_id();
        self.travel_out.push(TravelRequest::Plan {
            id: travel,
            target,
            allow,
        });
        self.plans.insert(travel, (plugin.to_owned(), id));
    }

    /// Ask the travel for the walking route to `target`, for `plugin`'s action `id`: from `from`
    /// (the character when `None`), ending within `near` metres of it when given.
    pub fn route(
        &mut self,
        plugin: &str,
        id: i64,
        target: TravelTarget,
        from: Option<pyreal_primitives::Position>,
        near: Option<f32>,
    ) {
        let travel = self.travel_id();
        self.travel_out.push(TravelRequest::Route {
            id: travel,
            target,
            from,
            near,
        });
        self.routes.insert(travel, (plugin.to_owned(), id));
    }

    /// Ask the travel what ground `at` is on, for `plugin`'s action `id`.
    pub fn where_place(&mut self, plugin: &str, id: i64, at: pyreal_primitives::Position) {
        let travel = self.travel_id();
        self.travel_out
            .push(TravelRequest::Where { id: travel, at });
        self.wheres.insert(travel, (plugin.to_owned(), id));
    }

    /// Ask the travel for the cells of the dungeon or building `at` is in, for `plugin`'s action
    /// `id` (`nav.rooms`).
    pub fn rooms_of(&mut self, plugin: &str, id: i64, at: pyreal_primitives::Position) {
        let travel = self.travel_id();
        self.travel_out
            .push(TravelRequest::Cells { id: travel, at });
        self.cells.insert(travel, (plugin.to_owned(), id));
    }

    /// Whether `plugin` waits on cells it asked for.
    #[must_use]
    pub fn rooms_waiting(&self, plugin: &str) -> bool {
        self.cells.values().any(|(p, _)| p == plugin)
    }

    /// The held control kept beside a turn ends with `why`, settled with the next step's.
    fn end_beside(&mut self, why: &str) {
        if let Some(b) = self.beside.take() {
            self.ended.push(settled(&b, Err(why.to_owned())));
        }
    }

    /// `plugin` lets go of the control `key` its held motion holds until let go (`nav.release`):
    /// the motion completes, answering how long it was held, and its controls are let go at the
    /// next step. Anything else of `plugin`'s, or another's, stays.
    pub fn release(&mut self, plugin: &str, key: NavKey, now: f64) -> Option<Settled> {
        let holds = |r: &Running| {
            r.plugin == plugin
                && matches!(r.goal, Goal::Motion { key: k, also, secs: None, .. }
                    if k == key || also == Some(key))
        };
        if self.beside.as_ref().is_some_and(holds) {
            // The turn beside it goes on; only the motion's controls (and its walk key) are let
            // go.
            let b = self.beside.take()?;
            if let Goal::Motion {
                key, also, walk, ..
            } = b.goal
            {
                self.let_go_key(key);
                if let Some(also) = also {
                    self.let_go_key(also);
                }
                if walk {
                    self.let_go_key(NavKey::Walk);
                }
            }
            let held = b.pressed.map_or(0.0, |at| (now - at) * 1000.0);
            return Some(settled(&b, Ok(Value::map().with("held", held.round()))));
        }
        let r = self.running.take_if(|r| holds(r))?;
        self.drop_held();
        let held = r.pressed.map_or(0.0, |at| (now - at) * 1000.0);
        Some(settled(&r, Ok(Value::map().with("held", held.round()))))
    }

    /// Let go of `key` alone, at the next step, where it is held.
    fn let_go_key(&mut self, key: NavKey) {
        if let Some(i) = self.held.iter().position(|k| *k == key) {
            self.held.remove(i);
            self.unheld.push(key);
        }
    }

    /// Movements that ended beside the ones answered, to settle now.
    pub fn take_ended(&mut self) -> Vec<Settled> {
        std::mem::take(&mut self.ended)
    }

    /// Ask the travel for the walking route to `target` for the engine, under `id`, without
    /// moving; the answer comes back through [`Nav::take_walks`].
    pub fn ask_walk(&mut self, id: u64, target: Position) {
        let travel = self.travel_id();
        self.travel_out.push(TravelRequest::Route {
            id: travel,
            target: TravelTarget::Place(target),
            from: None,
            near: None,
        });
        self.walks.insert(travel, id);
    }

    /// The engine's walking routes the travel answered since the last call.
    pub fn take_walks(&mut self) -> Vec<(u64, Result<TravelRoute, String>)> {
        std::mem::take(&mut self.walks_news)
    }

    /// Ask the travel for the rooms of the dungeon the character stands in, under `id`; the
    /// answer comes back through [`Nav::take_rooms`]. Nothing a movement does stops the search.
    pub fn ask_rooms(&mut self, id: i64) {
        let travel = self.travel_id();
        self.travel_out.push(TravelRequest::Rooms { id: travel });
        self.rooms.insert(travel, id);
    }

    /// Ask the travel for RynthAi's dungeon patrol laid from where `ask` says the character
    /// stands; the answer comes back through [`Nav::take_patrols`] under the id answered here.
    /// It is built off the frame, and nothing a movement does stops it.
    pub fn ask_patrol(&mut self, ask: pyreal_navigation::dungeon::PatrolAsk) -> u64 {
        let travel = self.travel_id();
        self.travel_out.push(TravelRequest::DungeonPatrol {
            id: travel,
            ask: Box::new(ask),
        });
        self.patrols.insert(travel);
        travel
    }

    /// The dungeon patrols the travel answered since the last call, by the id
    /// [`Nav::ask_patrol`] answered.
    pub fn take_patrols(&mut self) -> Vec<(u64, PatrolAnswer)> {
        std::mem::take(&mut self.patrols_news)
    }

    /// The rooms the travel answered since the last call, by the id they were asked under.
    pub fn take_rooms(
        &mut self,
    ) -> Vec<(
        i64,
        Result<std::sync::Arc<pyreal_navigation::RoomGraph>, String>,
    )> {
        std::mem::take(&mut self.rooms_news)
    }

    /// Where the engine's own walk goes, for the way it takes to be drawn: straight to a place, or
    /// by a journey of the travel's; none while it stands or follows someone.
    #[must_use]
    pub fn own_walk(&self) -> Option<OwnWalk> {
        let native = crate::automation::NATIVE;
        if let Some(j) = self.journey.as_ref().filter(|j| j.plugin == native) {
            return Some(OwnWalk::Journey(j.travel));
        }
        match self.running.as_ref().filter(|r| r.plugin == native)?.goal {
            Goal::MoveTo {
                target: Anchor::Place(to),
                ..
            } => Some(OwnWalk::Straight(to)),
            _ => None,
        }
    }

    /// Whether `plugin`'s journey is drawn, and its travel id.
    #[must_use]
    pub fn shown_journey(&self) -> Option<(&str, u64)> {
        self.journey
            .as_ref()
            .filter(|j| j.show)
            .map(|j| (j.plugin.as_str(), j.travel))
    }

    /// Show or hide `plugin`'s journey; false when it has none.
    pub fn show_journey(&mut self, plugin: &str, show: bool) -> bool {
        match self.journey.as_mut().filter(|j| j.plugin == plugin) {
            Some(j) => {
                j.show = show;
                true
            }
            None => false,
        }
    }

    /// Hand the travel what was asked of it this frame.
    pub fn flush_travel(&mut self, frame: &mut HookFrame<'_>) {
        for r in std::mem::take(&mut self.travel_out) {
            frame.travel(r);
        }
    }

    /// Turn what the travel told since the last frame into settlements, and events for the
    /// plugins, with the moves along's progress: `(plugin, event name, data)`.
    pub fn travel_news(
        &mut self,
        frame: &HookFrame<'_>,
    ) -> (Vec<Settled>, Vec<(String, &'static str, Value)>) {
        let mut settled_out = Vec::new();
        let mut events = std::mem::take(&mut self.progress);
        for e in &frame.travel.events {
            match e {
                TravelEvent::Answer { id, plan } => {
                    if let Some((plugin, action)) = self.plans.remove(id) {
                        settled_out.push(Settled {
                            plugin,
                            id: action,
                            action: "nav.plan",
                            result: plan.as_ref().map(plan_value).map_err(Clone::clone),
                        });
                    }
                }
                TravelEvent::Route { id, route } => {
                    if let Some(asked) = self.walks.remove(id) {
                        self.walks_news.push((asked, route.clone()));
                    } else if let Some((plugin, action)) = self.routes.remove(id) {
                        settled_out.push(Settled {
                            plugin,
                            id: action,
                            action: "nav.path",
                            result: route.as_ref().map(route_value).map_err(Clone::clone),
                        });
                    }
                }
                TravelEvent::Where { id, place } => {
                    if let Some((plugin, action)) = self.wheres.remove(id) {
                        settled_out.push(Settled {
                            plugin,
                            id: action,
                            action: "nav.where",
                            result: Ok(where_value(place)),
                        });
                    }
                }
                TravelEvent::Cells { id, cells } => {
                    if let Some((plugin, action)) = self.cells.remove(id) {
                        settled_out.push(Settled {
                            plugin,
                            id: action,
                            action: "nav.rooms",
                            result: cells.as_ref().map(rooms_value).ok_or_else(|| {
                                "no_target: the place's cells cannot be read".to_owned()
                            }),
                        });
                    }
                }
                TravelEvent::Rooms { id, rooms } => {
                    if let Some(action) = self.rooms.remove(id) {
                        self.rooms_news.push((action, rooms.clone()));
                    }
                }
                TravelEvent::DungeonPatrol { id, outcome } => {
                    if self.patrols.remove(id) {
                        self.patrols_news
                            .push((*id, std::sync::Arc::clone(outcome)));
                    }
                }
                TravelEvent::Planned { id, plan, reason } => {
                    self.journey_planned(*id, plan, frame.local_time);
                    if let Some(j) = self.journey.as_ref().filter(|j| j.travel == *id) {
                        let mut v = plan_value(plan).with("id", j.id);
                        if let Some(r) = reason {
                            v = v.with("reason", r.as_str());
                        }
                        events.push((j.plugin.clone(), "nav.journey_planned", v));
                    }
                }
                TravelEvent::Leg { id, index, leg } => {
                    if let Some(j) = self.journey.as_ref().filter(|j| j.travel == *id) {
                        let v = leg_value(leg)
                            .with("id", j.id)
                            .with("index", i64::try_from(*index).unwrap_or(0) + 1);
                        events.push((j.plugin.clone(), "nav.journey_leg", v));
                    }
                }
                TravelEvent::Learned { id, what } => {
                    if let Some(j) = self.journey.as_ref().filter(|j| j.travel == *id) {
                        let v = learned_value(what).with("id", j.id);
                        events.push((j.plugin.clone(), "nav.journey_learned", v));
                    }
                }
                TravelEvent::Arrived {
                    id,
                    distance,
                    stats,
                } => {
                    if let Some(j) = self.journey.take_if(|j| j.travel == *id) {
                        // A walk gone on as a journey that stopped short goes on straight.
                        if self.journey_arrived(*id, f64::from(*distance), frame.local_time) {
                            continue;
                        }
                        settled_out.push(Settled {
                            plugin: j.plugin,
                            id: j.id,
                            action: "nav.path_to",
                            result: Ok(Value::map()
                                .with("distance", (f64::from(*distance) * 10.0).round() / 10.0)
                                .with("portals", stats.portal_uses)
                                .with("recalls", stats.recalls)
                                .with("replans", stats.replans)
                                .with("walked", (f64::from(stats.walked) * 10.0).round() / 10.0)
                                .with("seconds", (stats.wall_seconds * 10.0).round() / 10.0)),
                        });
                    }
                }
                TravelEvent::Failed {
                    id,
                    reason,
                    creature,
                    ..
                } => {
                    if let Some(j) = self.journey.take_if(|j| j.travel == *id) {
                        // A walk gone on as a journey goes on straight, its promise kept.
                        if self.journey_ended(*id, reason, frame.local_time) {
                            continue;
                        }
                        if let Some((object, name)) = creature {
                            let value = Value::map()
                                .with("object", object.0)
                                .with("name", name.as_str());
                            self.blockers.insert((j.plugin.clone(), j.id), value);
                        }
                        settled_out.push(Settled {
                            plugin: j.plugin,
                            id: j.id,
                            action: "nav.path_to",
                            result: Err(reason.clone()),
                        });
                    }
                }
            }
        }
        settled_out.extend(self.journey_near(frame));
        (settled_out, events)
    }

    /// The door `plugin`'s failed move `id` could not get through, once: what its
    /// `action.failed` says of it.
    pub fn take_shut_door(&mut self, plugin: &str, id: i64) -> Option<Value> {
        self.shut_doors.remove(&(plugin.to_owned(), id))
    }

    /// The creature that stopped `plugin`'s failed journey `id`, once: what its `action.failed`
    /// says of it.
    pub fn take_blocker(&mut self, plugin: &str, id: i64) -> Option<Value> {
        self.blockers.remove(&(plugin.to_owned(), id))
    }

    /// `plugin` stops movement (`nav.stop()`): its running movement fails `stopped`, and the run
    /// lock it set, or asked for and not yet set, is let go. Another plugin's movement, and a run lock the player set, stay.
    pub fn stop(&mut self, plugin: &str) -> Option<Settled> {
        if self.journey.as_ref().is_some_and(|j| j.plugin == plugin) {
            return self.end_journey("stopped");
        }
        if self.asked_run.as_ref().is_some_and(|(p, _)| p == plugin) {
            self.asked_run = None;
        }
        if self.chain.as_ref().is_some_and(|c| c.plugin == plugin) {
            self.drop_chain();
        }
        self.let_go(plugin);
        let r = self.running.take_if(|r| r.plugin == plugin)?;
        self.end_beside("stopped");
        self.drop_held();
        Some(settled(&r, Err("stopped".into())))
    }

    /// Forget `plugin`'s movement (it is being unloaded or was suspended): it stops without a
    /// settlement, and the run lock it set is let go at the next step.
    pub fn forget(&mut self, plugin: &str) {
        if self.running.as_ref().is_some_and(|r| r.plugin == plugin) {
            self.running = None;
            self.beside = None;
            self.drop_held();
        }
        if self.journey.as_ref().is_some_and(|j| j.plugin == plugin) {
            let _ = self.end_journey("stopped");
        }
        self.plans.retain(|_, (p, _)| p != plugin);
        self.routes.retain(|_, (p, _)| p != plugin);
        if self.asked_run.as_ref().is_some_and(|(p, _)| p == plugin) {
            self.asked_run = None;
        }
        if self.chain.as_ref().is_some_and(|c| c.plugin == plugin) {
            self.drop_chain();
        }
        self.let_go(plugin);
    }

    fn let_go(&mut self, plugin: &str) {
        if self.run_owner.as_deref() == Some(plugin) {
            self.run_owner = None;
            self.release = true;
        }
    }

    /// `plugin` sets or lets go of the run lock itself (`nav.autorun`), at the next step. Letting
    /// go touches only the run lock `plugin` set, and never another plugin's request.
    pub fn ask_run(&mut self, plugin: &str, on: bool) {
        if on {
            // The run lock is the plugin's own from here, and no arrival's to let go of.
            if self.chain.take().is_some() {
                self.drop_held();
            }
            self.asked_run = Some((plugin.to_owned(), true));
        } else {
            if self.asked_run.as_ref().is_some_and(|(p, _)| p == plugin) {
                self.asked_run = None;
            }
            self.let_go(plugin);
        }
    }

    /// Which plugin is moving the character.
    #[must_use]
    pub fn owner(&self) -> Option<&str> {
        self.running
            .as_ref()
            .map(|r| r.plugin.as_str())
            .or_else(|| self.journey.as_ref().map(|j| j.plugin.as_str()))
    }

    /// Whether `plugin`'s movement `id` is the one running.
    #[must_use]
    pub fn is_running(&self, plugin: &str, id: i64) -> bool {
        self.running
            .iter()
            .chain(&self.beside)
            .any(|r| r.plugin == plugin && r.id == id)
    }

    /// Whether `plugin`'s movement `id` is still under way: walking, going round by a journey,
    /// or put aside for that journey.
    #[must_use]
    pub fn works_on(&self, plugin: &str, id: i64) -> bool {
        self.is_running(plugin, id)
            || self
                .journey
                .as_ref()
                .is_some_and(|j| j.plugin == plugin && j.id == id)
            || self
                .parked
                .as_ref()
                .is_some_and(|(_, r)| r.plugin == plugin && r.id == id)
    }

    /// The plugin the run lock is on for, when the host set it.
    #[must_use]
    pub fn run_owner(&self) -> Option<&str> {
        self.run_owner.as_deref()
    }

    /// Whether the player's own trip from the interface was under way at the last step: every
    /// plugin movement is refused (`travelling`) while it is.
    #[must_use]
    pub const fn trip_under_way(&self) -> bool {
        self.trip_under_way
    }

    /// Whether the player moved the character themselves within [`PLAYER_YIELD_SECS`] of `now`.
    #[must_use]
    pub fn player_recently_moved(&self, now: f64) -> bool {
        self.player_moved
            .is_some_and(|t| now - t < PLAYER_YIELD_SECS)
    }

    /// Set the run lock on for `plugin`, or let go of it when the host set it.
    fn run(&mut self, frame: &mut HookFrame<'_>, plugin: &str, on: bool) {
        if on {
            self.set_lock(frame, true);
            self.run_owner = Some(plugin.to_owned());
        } else if self.run_owner.as_deref() == Some(plugin) {
            self.set_lock(frame, false);
            self.run_owner = None;
        }
    }

    /// The change of the run lock asked of the client that it has yet to show.
    fn lock_asked(&mut self, frame: &HookFrame<'_>) -> Option<bool> {
        let shown = frame.places.autorun();
        match self.lock_asked {
            Some((asked, at)) if asked != shown && frame.local_time - at < LOCK_ASKED_SECS => {
                Some(asked)
            }
            _ => {
                self.lock_asked = None;
                None
            }
        }
    }

    /// Whether the run lock is on, or has been asked to be and the client has yet to show it.
    fn lock(&mut self, frame: &HookFrame<'_>) -> bool {
        self.lock_asked(frame)
            .unwrap_or_else(|| frame.places.autorun())
    }

    /// Have the run lock on or off.
    fn set_lock(&mut self, frame: &mut HookFrame<'_>, on: bool) {
        self.lock_wanted = Some(on);
        self.ask_lock(frame);
    }

    /// Ask the client for the run lock wanted when it is not already so, or asked to be. The
    /// client takes the state asked, the latest ask winning, so an ask made while another is on
    /// its way stands; one the client has not shown in time is asked again.
    fn ask_lock(&mut self, frame: &mut HookFrame<'_>) {
        let Some(on) = self.lock_wanted else {
            return;
        };
        if on != self.lock(frame) {
            frame.nav(NavRequest::Autorun(on));
            self.lock_asked = Some((on, frame.local_time));
        } else if on == frame.places.autorun() {
            self.lock_wanted = None;
        }
    }

    fn face(r: &mut Running, frame: &mut HookFrame<'_>, heading: f64, now: f64) {
        let due = r
            .turned
            .is_none_or(|(h, t)| places::turn(h, heading).abs() > 5.0 || now - t > TURN_RETRY_SECS);
        if due {
            #[allow(clippy::cast_possible_truncation)]
            frame.nav(NavRequest::Face(heading as f32));
            r.turned = Some((heading, now));
        }
    }

    /// The native automation's own movement walks where it would run while a known trap is near:
    /// the server hears of a turn only with the next report of where the body is, and at a run
    /// its own copy of the body is carried metres past a corner by then, onto the plate.
    fn pace_by_traps(&mut self, frame: &mut HookFrame<'_>) {
        let native = crate::automation::NATIVE;
        // Not under the run lock, which the server runs whatever is held.
        let moving = !(frame.player_input || frame.player_moving)
            && self.run_owner.is_none()
            && !frame.places.autorun()
            && (self.running.as_ref().is_some_and(|r| r.plugin == native)
                || self.journey.as_ref().is_some_and(|j| j.plugin == native)
                || self.parked.is_some());
        let here = frame.places.player();
        // Inside a trap's reach the body runs out of it: walked, it is still there when the plate
        // resets.
        let by_trap = here.as_ref().is_some_and(|me| {
            escape::near_trap(&self.walk_by, me) && !escape::in_trap(&self.walk_by, me)
        });
        let place = here.as_ref().map(|me| {
            let (x, y, _) = places::global(me);
            (x, y)
        });
        let moved = match (place, self.walk_place) {
            (Some((x, y)), Some((px, py))) => (x - px).abs() + (y - py).abs() > STILL_STEP,
            _ => true,
        };
        self.walk_place = place;
        if moved {
            self.walk_still_since = None;
        } else if self.walk_still_since.is_none() {
            self.walk_still_since = Some(frame.local_time);
        }
        // Let go of together with the movement's own keys, the walk key sets the body running for
        // a second as it stops (its run cycle plays out), metres on toward the trap: it is held
        // until the body has stood still a moment.
        let settling = self.walking_by_trap
            && by_trap
            && !(frame.player_input || frame.player_moving)
            && self.run_owner.is_none()
            && !frame.places.autorun()
            && self
                .walk_still_since
                .is_none_or(|since| frame.local_time - since < STILL_FOR);
        let near = (moving && by_trap) || settling;
        if near != self.walking_by_trap {
            frame.nav(NavRequest::Hold(NavKey::Walk, near));
            self.walking_by_trap = near;
        }
    }

    /// Steer toward the running goal; answers the movement if it ended this frame.
    pub fn step(&mut self, frame: &mut HookFrame<'_>) -> Option<Settled> {
        let now = frame.local_time;
        let letting_go = std::mem::take(&mut self.travel_letting_go);
        if self.doors_of != frame.world.player {
            self.doors_of = frame.world.player;
            self.locked_doors.clear();
            self.left_doors.clear();
            self.door_refusals.clear();
            self.snags.clear();
        }
        self.locked_doors.extend(frame.locked.iter().copied());
        // A key or the run lock let go of takes effect later in the frame, and the game's stop
        // ends a turn-to-heading: a turn is asked for the frame after.
        let mut stopping = letting_go || !self.unheld.is_empty();
        Self::let_go_of(frame, &mut self.unheld);
        self.pace_by_traps(frame);
        let sitting = matches!(&self.running, Some(r) if r.goal == Goal::Sit);
        let in_combat =
            sitting && frame.view.combat_mode() > pyreal_client_contract::combat_mode::NONCOMBAT;
        if self.seated
            && (!sitting
                || frame.player_input
                || frame.server_moving
                || frame.server_control
                || in_combat
                || frame.places.player().is_none())
        {
            self.seated = false;
            // The server's walk to something used stands the character up by itself, and a
            // command would cancel it.
            if !frame.server_control {
                frame.nav(NavRequest::Sit(false));
            }
            stopping = true;
        }
        self.trip_under_way = frame
            .travel
            .trip
            .as_ref()
            .is_some_and(|t| t.id & NATIVE_TRIP != 0);
        if frame.player_input || frame.player_moving {
            self.chain = None;
            // The player has the controls, pressing or holding them: the run lock is theirs, and
            // a movement ends with whatever it held let go.
            self.player_moved = Some(now);
            self.run_owner = None;
            self.lock_asked = None;
            self.lock_wanted = None;
            self.release = false;
            self.asked_run = None;
            Self::let_go_of(frame, &mut self.held);
            self.end_beside("interrupted");
            return self
                .running
                .take()
                .map(|r| settled(&r, Err("interrupted".into())));
        }
        if self.trip_under_way {
            // The player's own trip has the controls: a plugin's movement yields to it, and what
            // the host held for one is let go.
            self.chain = None;
            self.asked_run = None;
            if let Some(owner) = self.run_owner.clone() {
                self.run(frame, &owner, false);
            }
            Self::let_go_of(frame, &mut self.held);
            self.end_beside("travelling");
            return self
                .running
                .take()
                .map(|r| settled(&r, Err("travelling".into())));
        }
        self.ask_lock(frame);
        if let Some((plugin, on)) = self.asked_run.take() {
            self.run(frame, &plugin, on);
        }
        if std::mem::take(&mut self.release) && self.run_owner.is_none() && self.lock(frame) {
            self.set_lock(frame, false);
            stopping = true;
        }
        if let Some(mut c) = self.chain.take() {
            c.frames = c.frames.saturating_sub(1);
            if c.frames == 0 || now > c.until {
                self.run(frame, &c.plugin, false);
                Self::let_go_of(frame, &mut self.held);
            } else {
                self.chain = Some(c);
            }
        }
        self.unlock_for_journey(frame, now);
        // Using a door may have the server turn the character to it, or step it nearer: a move
        // along or a walk opening one carries on.
        let opening = self
            .door_work
            .is_some_and(|w| w.stood && !matches!(w.state, DoorState::Cooldown { .. }));
        let at_door = self
            .running
            .as_ref()
            .is_some_and(|r| r.door.is_some() || (opening && r.opens.is_some()));
        let at_portal = self.running.as_ref().is_some_and(|r| r.portal_use);
        if frame.server_moving && !at_door && !at_portal {
            self.chain = None;
            // The server is moving the character: nothing of the host's may fight it.
            let owner = self.run_owner.clone();
            if let Some(p) = owner {
                self.run(frame, &p, false);
            }
            Self::let_go_of(frame, &mut self.held);
            self.end_beside("interrupted");
            return self
                .running
                .take()
                .map(|r| settled(&r, Err("interrupted".into())));
        }
        if frame.server_control && !at_door {
            // The server walks the character to something used: nothing of the host's moves or
            // turns it until the server lets go.
            self.chain = None;
            if let Some(p) = self.run_owner.clone() {
                self.run(frame, &p, false);
            }
            Self::let_go_of(frame, &mut self.held);
            self.server_parked.get_or_insert(now);
            return None;
        }
        if let Some(since) = self.server_parked.take() {
            if let Some(r) = self.running.as_mut() {
                r.resume(now - since);
            }
        }
        self.watch_parked(frame, now);
        if let Some(me) = frame.places.player() {
            let (x, y, _) = places::global(&me);
            let running = frame.places.autorun() || self.held.contains(&NavKey::Forward);
            self.slide.note((x, y), running, now);
        }
        let mut r = self.running.take()?;
        let plugin = r.plugin.clone();
        // Through the leader's portal: the follow waits out portal space, and goes on from where
        // the character comes out.
        if r.portal_use && frame.session.portal_space {
            r.seen = now;
            self.running = Some(r);
            return None;
        }
        let Some(me) = frame.places.player() else {
            return if now - r.started > 1.0 {
                self.run(frame, &plugin, false);
                Self::let_go_of(frame, &mut self.held);
                self.end_beside("no_position");
                Some(settled(&r, Err("no_position".into())))
            } else {
                self.running = Some(r);
                None
            };
        };
        // A body the server hides, as it does from a teleport until the client's portal
        // screen ends, isn't moved by its legs: a control held for a time isn't pressed until it is
        // shown again, and a turn's time to face is counted from then.
        // It doesn't wait for ever: the server may hide a character for as long as it likes.
        // RynthSuite's own movements wait for the arrival themselves.
        if !crate::actions::of_rynthsuite(&r.plugin) && hidden(frame.world) {
            let long = now - *r.hidden_since.get_or_insert(now) > HIDDEN_SECS;
            match r.goal {
                Goal::Jump { .. } | Goal::Motion { secs: Some(_), .. } if r.pressed.is_none() => {
                    if long {
                        return Some(settled(&r, Err("hidden".into())));
                    }
                    r.started = now;
                    self.running = Some(r);
                    return None;
                }
                Goal::Face { .. } if !long => r.started = now,
                _ => {}
            }
        }
        let end = match r.goal {
            Goal::Sit if in_combat => Some(Err("in_combat".into())),
            Goal::Sit => {
                if !self.seated && !stopping && !frame.server_control {
                    frame.nav(NavRequest::Sit(true));
                    self.seated = true;
                }
                None
            }
            // The travel lets go of the keys later in this frame.
            Goal::MoveAlong { .. } if letting_go => None,
            Goal::MoveAlong { range, .. } => self.along(&mut r, frame, &me, range, now),
            Goal::Face { heading, at_once } => {
                let off = places::turn(places::heading(&me), heading);
                // Running by the run lock the plugin set, or by a control it holds, it turns as it
                // runs, as a follow does: the game's turn-to-heading would stop it, and the run
                // lock with it.
                let running = self.run_owner.as_deref() == Some(plugin.as_str())
                    || self.beside.as_ref().is_some_and(|b| b.plugin == plugin);
                let end = if at_once {
                    // Set on the body, standing or running. A turn-to-heading the client may still
                    // be making would carry the body on to its own heading: standing, one to where
                    // it now faces replaces it and ends at once.
                    #[allow(clippy::cast_possible_truncation)]
                    frame.nav(NavRequest::Heading(heading as f32));
                    if !running && self.turn_asked.is_some_and(|t| now - t <= FACE_SECS) {
                        #[allow(clippy::cast_possible_truncation)]
                        frame.nav(NavRequest::Face(heading as f32));
                    }
                    self.turn_asked = None;
                    Some(Ok(Value::map().with("heading", heading)))
                } else if running {
                    if off.abs() < 5.0 {
                        Some(Ok(Value::map().with("heading", heading)))
                    } else if now - r.started > FACE_SECS {
                        Some(Err("timeout".to_owned()))
                    } else {
                        if off.abs() <= STEER_BAND {
                            self.set_turn(frame, None);
                            #[allow(clippy::cast_possible_truncation)]
                            frame.nav(NavRequest::Heading(heading as f32));
                        } else {
                            self.set_turn(frame, Some(off > 0.0));
                        }
                        None
                    }
                } else if off.abs() <= FACE_WITHIN {
                    Some(Ok(Value::map().with("heading", heading)))
                } else if now - r.started > FACE_SECS {
                    Some(Err("timeout".to_owned()))
                } else {
                    if !stopping && r.turned.is_none_or(|(_, t)| now - t >= FACE_RETRY) {
                        // Asked again every tenth of a second until it is within a degree.
                        #[allow(clippy::cast_possible_truncation)]
                        frame.nav(NavRequest::Face(heading as f32));
                        r.turned = Some((heading, now));
                        self.turn_asked = Some(now);
                    }
                    None
                };
                if end.is_some() && running {
                    self.set_turn(frame, None);
                }
                end
            }
            Goal::MoveTo { target, range } => {
                let at: Option<Position> = match target {
                    Anchor::Object(o) => frame.places.object(o),
                    Anchor::Place(p) => Some(p),
                };
                match at {
                    None => {
                        self.run(frame, &plugin, false);
                        Some(Err("target_gone".to_owned()))
                    }
                    Some(at) => {
                        let d = places::ground_distance(&me, &at);
                        let best = r.best.get_or_insert((d, now));
                        if d < best.0 - 0.5 {
                            *best = (d, now);
                        }
                        let (_, best_at) = *best;
                        let first = *r.from.get_or_insert(d);
                        let escaping = r.walk.as_ref().is_some_and(escape::Escape::busy);
                        let run_on = self.slide.run_on(now);
                        let there = match r.leg.as_mut() {
                            Some(leg) => leg.arrived(&me, &at, range, run_on),
                            None => d <= range,
                        };
                        if there {
                            // A route's leg with nothing to run on to stops on its point.
                            if r.leg.as_ref().is_some_and(|l| !l.runs_on()) {
                                self.run(frame, &plugin, false);
                            }
                            self.arrived(&r, now);
                            Some(Ok(Value::map().with("distance", (d * 10.0).round() / 10.0)))
                        } else if !escaping && self.open_near(&mut r, frame, &me, &at, false, now) {
                            r.best = Some((d, now));
                            None
                        } else if r.walk.is_some() {
                            // RynthAi's watchdog and its ladder: a route's leg never gives up.
                            match self.recover(&mut r, frame, &me, &at, now) {
                                escape::Recovered::Journey => return None,
                                escape::Recovered::Busy => None,
                                escape::Recovered::Passed => {
                                    self.arrived(&r, now);
                                    Some(Ok(Value::map()
                                        .with("distance", (d * 10.0).round() / 10.0)
                                        .with("passed", true)))
                                }
                                escape::Recovered::Failed(why) => {
                                    self.run(frame, &plugin, false);
                                    Self::let_go_of(frame, &mut self.held);
                                    Some(Err(why))
                                }
                                escape::Recovered::Steer => {
                                    let route = r.walk.as_ref().is_some_and(escape::Escape::route);
                                    if !route && now - r.started > first / SLOWEST_PACE + 50.0 {
                                        self.run(frame, &plugin, false);
                                        Some(Err("timeout".to_owned()))
                                    } else {
                                        if !stopping {
                                            self.drive_walk(&mut r, frame, &me, &at, range, now);
                                        }
                                        None
                                    }
                                }
                            }
                        } else if now - best_at > STUCK_SECS {
                            self.run(frame, &plugin, false);
                            Some(Err("stuck".to_owned()))
                        } else if now - r.started > first / SLOWEST_PACE + 20.0 {
                            self.run(frame, &plugin, false);
                            Some(Err("timeout".to_owned()))
                        } else {
                            // The frame a key or the run lock is let go is left alone.
                            if !stopping {
                                self.drive_walk(&mut r, frame, &me, &at, range, now);
                            }
                            None
                        }
                    }
                }
            }
            Goal::Jump {
                heading,
                hold,
                walk,
                direction,
                settle,
            } => match (r.pressed, r.leapt) {
                (None, _) if settle && heading.is_some() && r.turned.is_none() => {
                    // The heading set at once, and a moment for it to show.
                    if let Some(h) = heading {
                        #[allow(clippy::cast_possible_truncation)]
                        frame.nav(NavRequest::Heading(h as f32));
                        r.turned = Some((h, now));
                    }
                    None
                }
                (None, _)
                    if settle && r.turned.is_some_and(|(_, t)| now - t < JUMP_TURN_SETTLE) =>
                {
                    None
                }
                (None, _) => match heading {
                    Some(h)
                        if !settle
                            && places::turn(places::heading(&me), h).abs() >= JUMP_FACE_WITHIN =>
                    {
                        if now - r.started > FACE_SECS {
                            Some(Err("timeout".to_owned()))
                        } else {
                            if !stopping {
                                Self::face(&mut r, frame, h, now);
                            }
                            None
                        }
                    }
                    _ => {
                        // The jump first, so a charge from a standstill takes the direction held
                        // after it as the way it leaps, without moving while it charges.
                        self.press(frame, NavKey::Jump);
                        if walk {
                            self.press(frame, NavKey::Walk);
                        }
                        if let Some(d) = direction {
                            self.press(frame, d);
                        }
                        r.pressed = Some(now);
                        None
                    }
                },
                (Some(at), None) => {
                    if now - at >= hold {
                        frame.nav(NavRequest::Hold(NavKey::Jump, false));
                        self.held.retain(|k| *k != NavKey::Jump);
                        r.leapt = Some(now);
                    }
                    None
                }
                (Some(at), Some(leapt)) => {
                    // A route's jump holds the walk until it has landed.
                    let landing = if settle { hold + JUMP_LANDING } else { 0.0 };
                    if now > leapt {
                        Self::let_go_of(frame, &mut self.held);
                    }
                    if now > leapt + landing {
                        Some(Ok(Value::map()
                            .with("held", ((leapt - at) * 1000.0).round())
                            .with("heading", places::heading(&me).round())))
                    } else {
                        None
                    }
                }
            },
            Goal::Motion {
                key,
                also,
                secs,
                walk,
            } => match r.pressed {
                None => {
                    if walk {
                        self.press(frame, NavKey::Walk);
                    }
                    self.press(frame, key);
                    if let Some(also) = also {
                        self.press(frame, also);
                    }
                    r.pressed = Some(now);
                    None
                }
                Some(at) if secs.is_some_and(|secs| now - at >= secs) => {
                    Self::let_go_of(frame, &mut self.held);
                    Some(Ok(Value::map().with("held", ((now - at) * 1000.0).round())))
                }
                Some(_) => None,
            },
            Goal::Follow {
                object,
                range,
                portals: false,
            } => match frame.places.object(object) {
                None if now - r.seen > LOST_SECS => {
                    self.run(frame, &plugin, false);
                    Self::let_go_of(frame, &mut self.held);
                    Some(Err("lost".to_owned()))
                }
                None => {
                    self.drive(frame, &plugin, Drive::default());
                    None
                }
                Some(at) => {
                    r.seen = now;
                    if !stopping {
                        let moving = frame.places.moving(object);
                        self.chase_after(&mut r, frame, &me, at, moving, range, None, now);
                    }
                    None
                }
            },
            Goal::Follow {
                object,
                range,
                portals: true,
            } => self.follow_through_portals(&mut r, frame, &me, object, range, stopping, now),
        };
        match end {
            Some(result) => {
                // The held control a turn was made beside runs on.
                if let Some(b) = self.beside.take() {
                    self.running = Some(b);
                }
                Some(settled(&r, result))
            }
            None => {
                self.running = Some(r);
                None
            }
        }
    }

    /// One frame of a follow's chase after `at` (`moving` as its object's movement says), within
    /// `range`, keeping wide of the portals about but `taken`, and braked short of one.
    #[allow(clippy::too_many_arguments)]
    fn chase_after(
        &mut self,
        r: &mut Running,
        frame: &mut HookFrame<'_>,
        me: &Position,
        at: Position,
        moving: Option<bool>,
        range: f64,
        taken: Option<ObjectId>,
        now: f64,
    ) {
        if self.door_before_follower(r, frame, me, now) {
            return;
        }
        let plugin = r.plugin.clone();
        let sight = frame.places;
        let mut keep = escape::portals_by(frame, me);
        keep.retain(|p| Some(p.id) != taken);
        let chase = r.chase.get_or_insert_with(Chase::default);
        chase.set_portals(keep);
        let mut drive = chase.step(me, at, moving, range, now, |a, b| {
            sight.sight(
                &places::raised(a, places::SIGHT_HEIGHT),
                &places::raised(b, places::SIGHT_HEIGHT),
            )
        });
        // A run that would carry the body into a portal stops short of it, and goes on once the
        // way is clear.
        let heading = drive.face.map_or(places::heading(me), f64::from);
        let ahead = chase::portals::brake_ahead(self.slide.speed(), self.slide.run_on(now));
        let into = drive
            .run
            .then(|| chase::portals::into(places::global(me), heading, ahead, chase.portals()))
            .flatten()
            .map(|p| p.id);
        if chase.brake(into.is_some()) {
            if let Some(p) = into {
                cat_log!(
                    info,
                    "nav",
                    LogCat::Navigation,
                    "follow: stopped before portal {:08X} because the leader did not use it",
                    p.0
                );
            }
        }
        if into.is_some() {
            drive.run = false;
            drive.walk = false;
        }
        self.drive(frame, &plugin, drive);
    }

    /// A follow that opens doors uses one shut right in front of the character
    /// ([`FOLLOW_DOOR`]) once it has stood shut [`FOLLOW_DOOR_WAIT`], one opened lately too; a door
    /// beside its way, or farther on, is left to the leader (RynthAi's
    /// `FindDoorShutBeforeFollower`). `true` while the door holds the follow.
    fn door_before_follower(
        &mut self,
        r: &mut Running,
        frame: &mut HookFrame<'_>,
        me: &Position,
        now: f64,
    ) -> bool {
        let Some(doors) = r.opens else {
            self.follow_door = None;
            return false;
        };
        let ahead = escape::ahead(me, places::heading(me), FOLLOW_DOOR);
        let doors = OpensDoors {
            range: doors.range.min(FOLLOW_DOOR),
            on_path: true,
        };
        if self.door_work.is_none() {
            let shut = self.door_to_open(r, frame, me, &ahead, doors, true, now);
            match (shut, self.follow_door) {
                (Some(d), Some((was, _))) if d == was => {}
                (Some(d), _) => self.follow_door = Some((d, now)),
                (None, _) => self.follow_door = None,
            }
            if self
                .follow_door
                .is_none_or(|(_, since)| now - since < FOLLOW_DOOR_WAIT)
            {
                return false;
            }
        }
        let r_opens = r.opens;
        r.opens = Some(doors);
        let held = self.open_near(r, frame, me, &ahead, true, now);
        r.opens = r_opens;
        if !held {
            self.follow_door = None;
        }
        held
    }

    /// One frame of a follow that takes the portal its object takes (RynthAi's follow): the
    /// chase while the object is in sight; when it vanishes or is seen far off, its portal is
    /// walked to and used ([`chase::portals::Lead`]). It ends `lost` only with nothing of the
    /// object to go on for [`LOST_SECS`], and no less than [`chase::portals::GONE_SECS`].
    #[allow(clippy::too_many_arguments)]
    fn follow_through_portals(
        &mut self,
        r: &mut Running,
        frame: &mut HookFrame<'_>,
        me: &Position,
        object: ObjectId,
        range: f64,
        stopping: bool,
        now: f64,
    ) -> Option<Result<Value, String>> {
        use chase::portals::Do;
        let plugin = r.plugin.clone();
        let leader = frame.places.object(object);
        let portals = escape::portals_by(frame, me);
        let map = frame.map_places;
        let lead = r.lead.get_or_insert_with(chase::portals::Lead::default);
        let doing = lead.step(
            now,
            places::global(me),
            leader,
            frame.places.walks_to(object),
            &portals,
            |name| town(map, name),
        );
        for line in lead.take_notes() {
            cat_log!(info, "nav", LogCat::Navigation, "follow: {line}");
        }
        let (busy, last) = (lead.busy(), lead.last());
        r.portal_use = matches!(doing, Do::Use { .. }) || (r.portal_use && busy);
        if lead.sees() || busy {
            r.seen = now;
        }
        let lost = LOST_SECS.max(chase::portals::GONE_SECS + 1.0);
        match doing {
            Do::Chase => {
                if let (Some(at), false) = (leader, stopping) {
                    let moving = frame.places.moving(object);
                    self.chase_after(r, frame, me, at, moving, range, None, now);
                }
            }
            Do::ToLast | Do::Wait if now - r.seen > lost => {
                self.run(frame, &plugin, false);
                Self::let_go_of(frame, &mut self.held);
                return Some(Err("lost".to_owned()));
            }
            // Right up to their last spot, where a portal near it comes into view.
            Do::ToLast => match last {
                Some(at) if !stopping => {
                    self.chase_after(r, frame, me, at, Some(false), 1.0, None, now);
                }
                _ => self.drive(frame, &plugin, Drive::default()),
            },
            Do::ToPortal(p) => match frame.places.object(p) {
                Some(at) if !stopping => {
                    let near = chase::portals::USE_NEAR * 0.6;
                    self.chase_after(r, frame, me, at, Some(false), near, Some(p), now);
                }
                _ => self.drive(frame, &plugin, Drive::default()),
            },
            Do::Use { portal, send } => {
                self.drive(frame, &plugin, Drive::default());
                if send {
                    frame.request(pyreal_client_contract::UiRequest::Use(portal));
                }
            }
            Do::Wait => self.drive(frame, &plugin, Drive::default()),
        }
        None
    }

    /// A straight walk's steering this frame: a route's leg as RynthAi steers one, else turning
    /// in place and running.
    fn drive_walk(
        &mut self,
        r: &mut Running,
        frame: &mut HookFrame<'_>,
        me: &Position,
        at: &Position,
        range: f64,
        now: f64,
    ) {
        if let Some(leg) = r.leg.as_mut() {
            let drive = leg.drive(me, at, range, now);
            let plugin = r.plugin.clone();
            if r.walked_up {
                self.set_held(frame, NavKey::Forward, drive.run);
            } else {
                self.run(frame, &plugin, drive.run);
            }
            // Running already, the run is asked for again now and then, as RynthAi's heartbeat
            // does.
            if drive.run_again && frame.places.autorun() && !r.walked_up {
                frame.nav(NavRequest::Autorun(true));
            }
            if let Some(heading) = drive.heading {
                frame.nav(NavRequest::Heading(heading));
            }
        } else {
            self.steer(r, frame, me, at, range, now);
        }
    }

    /// A follow's controls this frame: the run lock, the walk key, a turn key, and the heading.
    fn drive(&mut self, frame: &mut HookFrame<'_>, plugin: &str, drive: Drive) {
        self.set_held(frame, NavKey::Walk, drive.walk);
        self.set_turn(frame, drive.turn);
        self.run(frame, plugin, drive.run);
        if let Some(heading) = drive.face {
            frame.nav(NavRequest::Heading(heading));
        }
    }

    /// `r` arrived: what it ran with stays held a moment, for its plugin's next movement.
    fn arrived(&mut self, r: &Running, now: f64) {
        if self.run_owner.as_deref() == Some(r.plugin.as_str()) || !self.held.is_empty() {
            let (frames, secs) = if r.leg.as_ref().is_some_and(RouteLeg::runs_on) {
                (ROUTE_CHAIN_FRAMES, ROUTE_CHAIN_SECS)
            } else {
                (CHAIN_FRAMES, CHAIN_SECS)
            };
            self.chain = Some(Chain {
                plugin: r.plugin.clone(),
                frames,
                until: now + secs,
                follower: r.follower.clone(),
            });
        }
    }

    /// One frame of a move along: the journeys' follower over the plugin's own points, with the
    /// forward and turn keys, and each point reached told. Answers its end, if it ended.
    #[allow(clippy::cast_possible_truncation)]
    fn along(
        &mut self,
        r: &mut Running,
        frame: &mut HookFrame<'_>,
        me: &Position,
        range: f64,
        now: f64,
    ) -> Option<Result<Value, String>> {
        let Goal::MoveAlong { points, .. } = &r.goal else {
            return None;
        };
        let follower = r.follower.get_or_insert_with(|| {
            let path = NavPath {
                waypoints: std::iter::once(me)
                    .chain(points)
                    .map(|p| Waypoint {
                        position: *p,
                        action: None,
                    })
                    .collect(),
                legs: Vec::new(),
                goal_offset: 0.0,
                cuts: Vec::new(),
            };
            let config = FollowConfig::strict(range as f32, STUCK_SECS);
            match r.before.take() {
                Some(before) => before.then(path, config),
                None => Follower::new(path, config),
            }
        });
        let next = follower.next_waypoint();
        let toward = follower.path().waypoints.get(next).map(|w| w.position);
        if let Some(end) = self.door_on_the_way(r, frame, me, toward.as_ref(), now) {
            return end;
        }
        let follower = r.follower.as_mut()?;
        let steer = follower.update(me, places::heading(me) as f32, now);
        for index in next..follower.next_waypoint() {
            self.progress.push((
                r.plugin.clone(),
                "nav.point_reached",
                Value::map()
                    .with("id", r.id)
                    .with("index", i64::try_from(index).unwrap_or(0)),
            ));
        }
        match steer {
            Steer::Arrived => {
                let (count, last) = match &r.goal {
                    Goal::MoveAlong { points, .. } => (points.len(), points.last().copied()),
                    _ => (0, None),
                };
                let d = last.map_or(0.0, |p| places::ground_distance(me, &p));
                self.set_turn(frame, None);
                self.arrived(r, now);
                Some(Ok(Value::map()
                    .with("distance", (d * 10.0).round() / 10.0)
                    .with("points", i64::try_from(count).unwrap_or(0))))
            }
            Steer::Go {
                forward,
                turn,
                face,
                ..
            } => {
                self.set_held(frame, NavKey::Forward, forward);
                self.set_turn(frame, turn);
                if let Some(heading) = face {
                    frame.nav(NavRequest::Heading(heading));
                }
                None
            }
            // The plugin's points carry no doors, so a door is never asked for.
            Steer::Stuck { .. } | Steer::OpenDoor(_) => {
                Self::let_go_of(frame, &mut self.held);
                Some(Err("stuck".to_owned()))
            }
        }
    }

    /// A walk that opens doors as it goes, as RynthAi's `DoorInteractionController` does: with a
    /// shut door near, it stands, the door is used once the client is not busy, and `true` is
    /// answered while the door holds the walk. The server has [`DOOR_ANSWER`] to answer a use
    /// and the door [`DOOR_SETTLE`] to swing after it. After [`DOOR_ATTEMPTS`] uses, or the
    /// server saying it is locked, the walk stands [`DOOR_COOLDOWN`] and goes on. A door that
    /// opened is left alone for [`DOOR_OPENED_SKIP`], a locked one for [`DOOR_LOCKED_SKIP`]. On a
    /// route's walk the keys and lockpicks go on a locked one first ([`Self::unlock_doors`]). A door only a
    /// lever works, and another walk's keys and lockpicks, are left to the hunt. It never ends the
    /// walk.
    /// `following`: a follow's door, which takes one opened lately too ([`Self::door_to_open`]).
    #[allow(clippy::cast_possible_truncation)]
    fn open_near(
        &mut self,
        r: &mut Running,
        frame: &mut HookFrame<'_>,
        me: &Position,
        at: &Position,
        following: bool,
        now: f64,
    ) -> bool {
        // A door asked for ([`Self::ask_door`]) is opened whether the walk opens doors or not.
        let asked = self.door_work.is_some_and(|w| w.asked.is_some());
        if r.opens.is_none() && !asked {
            self.door_work = None;
            return false;
        }
        self.left_doors.retain(|_, until| now < *until);
        // Portal space: the server drops a use sent now. Whatever was under way is forgotten, and
        // nothing new starts until a moment after it.
        if frame.session.portal_space {
            self.last_portal = now;
            if let Some(w) = self.door_work.take() {
                cat_log!(
                    info,
                    "nav",
                    LogCat::Doors,
                    "door {:08X}: portal space, dropped{}",
                    w.door.0,
                    w.by()
                );
            }
            return false;
        }
        let Some(mut work) = self.door_work.take() else {
            let Some(doors) = r.opens else {
                return false;
            };
            if now - self.last_portal < DOOR_POST_PORTAL {
                return false;
            }
            let Some(door) = self.door_to_open(r, frame, me, at, doors, following, now) else {
                return false;
            };
            cat_log!(info, "nav", LogCat::Doors, "door {:08X}: targeted", door.0);
            self.run(frame, &r.plugin, false);
            self.set_held(frame, NavKey::Forward, false);
            self.set_turn(frame, None);
            self.door_work = Some(DoorWork {
                door,
                state: DoorState::Pending { since: now },
                attempts: 0,
                asked: None,
                stood: true,
                unlocks: r.leg.is_some(),
                tool: None,
                picks: 0,
            });
            self.door_keys.clear();
            return true;
        };
        // The walk stands for a door asked for, as for one it found itself.
        if !work.stood {
            work.stood = true;
            work.unlocks |= r.leg.is_some();
            self.run(frame, &r.plugin, false);
            self.set_held(frame, NavKey::Forward, false);
            self.set_turn(frame, None);
        }
        self.work_door(work, frame, now)
    }

    /// One frame of the door being opened: used once the client is not busy, waited for, used
    /// again or given up on for a while. `true` while it holds a walk; `false` once it is open or
    /// the cooldown is over, the work done.
    #[allow(clippy::cast_possible_truncation)]
    fn work_door(&mut self, mut work: DoorWork, frame: &mut HookFrame<'_>, now: f64) -> bool {
        let open = |id: ObjectId| crate::reads::open(frame, id) == Some(true);
        let door = work.door;
        let by = work.by();
        let opened = |nav: &mut Self, sent: f64| {
            cat_log!(
                info,
                "nav",
                LogCat::Doors,
                "door {:08X}: opened after {:.1} s{by}",
                door.0,
                now - sent
            );
            nav.locked_doors.remove(&door);
            nav.left_doors.insert(door, now + DOOR_OPENED_SKIP);
        };
        let said_locked = frame.locked.contains(&door);
        let answered = frame.outcomes.iter().find_map(|o| match o {
            pyreal_client_runtime::frame_hook::Outcome::UseDone { failure } => Some(*failure),
            _ => None,
        });
        // A use came back with the door still shut: used again, or given up on for now
        // (`DoorUseFailed`).
        let failed = |work: &mut DoorWork, why: &str| {
            work.attempts += 1;
            if work.attempts >= DOOR_ATTEMPTS {
                cat_log!(
                    info,
                    "nav",
                    LogCat::Doors,
                    "door {:08X}: still shut after {} uses ({why}), so it waits{by}",
                    door.0,
                    work.attempts
                );
                work.state = DoorState::Cooldown { since: now };
            } else {
                cat_log!(
                    info,
                    "nav",
                    LogCat::Doors,
                    "door {:08X}: {why}, used again (try {} of {DOOR_ATTEMPTS}){by}",
                    door.0,
                    work.attempts + 1
                );
                work.state = DoorState::Pending { since: now };
            }
        };
        // Given up on: the dungeon patrol lays its lap round it (RynthAi's
        // `NotePatrolDoorRefused`, 2026-12-15).
        let locked = |nav: &mut Self, work: &mut DoorWork| {
            // Auto-Unlock Doors: the next key, else a lockpick, before it is given up on
            // (`OnDoorLocked`).
            if let Some(tool) = nav.next_door_tool(frame, work) {
                cat_log!(
                    info,
                    "nav",
                    LogCat::Doors,
                    "door {:08X}: locked, {} {:08X} next{by}",
                    door.0,
                    if tool.1 { "key" } else { "lockpick" },
                    tool.0 .0
                );
                work.tool = Some(tool);
                work.state = DoorState::Pending { since: now };
                return;
            }
            cat_log!(
                info,
                "nav",
                LogCat::Doors,
                "door {:08X}: the server says it is locked{by}",
                door.0
            );
            nav.locked_doors.insert(door);
            nav.left_doors.insert(door, now + DOOR_LOCKED_SKIP);
            nav.door_refusals.push(door);
            work.state = DoorState::Cooldown { since: now };
        };
        match work.state {
            DoorState::Pending { since } => {
                if open(door) {
                    // A use of an open door shuts it: never used again.
                    opened(self, since);
                    return false;
                }
                let busy = frame.world.magic.busy_count;
                let ready = busy == 0 || now - since >= DOOR_BUSY_WAIT;
                if let Some((item, key)) = work.tool.filter(|_| ready) {
                    work.tool = None;
                    if !key {
                        work.picks += 1;
                    }
                    frame.request(pyreal_client_contract::UiRequest::UseOn {
                        item,
                        target: door,
                        equipped: false,
                    });
                    work.state = DoorState::Unlocking { sent: now, key };
                } else if ready {
                    if work.attempts == 0 && work.asked.is_some() {
                        cat_log!(info, "nav", LogCat::Doors, "door {:08X}: used{by}", door.0);
                    }
                    frame.request(pyreal_client_contract::UiRequest::Use(door));
                    work.state = DoorState::Opening { sent: now };
                }
            }
            DoorState::Opening { sent } => {
                if open(door) {
                    opened(self, sent);
                    return false;
                }
                if said_locked {
                    locked(self, &mut work);
                } else if let Some(err) = answered {
                    work.state = DoorState::Settling { sent, at: now, err };
                } else if now - sent >= DOOR_ANSWER {
                    failed(&mut work, "the server never answered the use");
                }
            }
            DoorState::Unlocking { sent, key } => {
                if open(door) {
                    opened(self, sent);
                    return false;
                }
                let late = now - sent >= DOOR_ANSWER;
                // A lock a key opened, or a lockpick was tried on, is found out by using the door;
                // a key that does not fit gives way to the next.
                let used = answered.is_some_and(|e| {
                    !key || e == 0 || e == pyreal_automation::activity::ALREADY_UNLOCKED
                });
                if used || (late && !key) {
                    work.state = DoorState::Pending { since: now };
                } else if answered.is_some() || late {
                    locked(self, &mut work);
                }
            }
            DoorState::Settling { sent, at, err } => {
                if open(door) {
                    opened(self, sent);
                    return false;
                }
                if said_locked {
                    locked(self, &mut work);
                } else if err == DOOR_TOO_BUSY {
                    failed(&mut work, "the server answered that it is too busy");
                } else if now - at >= DOOR_SETTLE {
                    failed(&mut work, "still shut after the server's answer");
                }
            }
            DoorState::Cooldown { since } => {
                if now - since >= DOOR_COOLDOWN {
                    cat_log!(
                        info,
                        "nav",
                        LogCat::Doors,
                        "door {:08X}: the wait is over{by}",
                        door.0
                    );
                    return false;
                }
            }
        }
        self.door_work = Some(work);
        true
    }

    /// The next thing to use on the locked door of `work`: a carried key of a name not tried on it
    /// yet, [`DOOR_KEYS`] at most, then a lockpick, [`DOOR_PICKS`] times. A key's is `true`.
    fn next_door_tool(
        &mut self,
        frame: &HookFrame<'_>,
        work: &DoorWork,
    ) -> Option<(ObjectId, bool)> {
        if !self.unlock_doors || !work.unlocks {
            return None;
        }
        let me = frame.world.player?;
        let packs = std::iter::once(me).chain(frame.view.contained_containers(me).iter().copied());
        let carried: Vec<(ObjectId, &str)> = packs
            .flat_map(|p| frame.view.container_contents(p).iter().copied())
            .filter_map(|id| Some((id, frame.world.weenie(id)?.pwd.name.as_str())))
            .collect();
        let key = carried
            .iter()
            .find(|(_, n)| {
                pyreal_automation::hunt::is_key(n) && !self.door_keys.iter().any(|k| k == n)
            })
            .filter(|_| self.door_keys.len() < DOOR_KEYS);
        if let Some((id, name)) = key {
            self.door_keys.push((*name).to_owned());
            return Some((*id, true));
        }
        let picks = work.picks < DOOR_PICKS
            && crate::actions::skill_class(frame, pyreal_automation::hunt::LOCKPICK_SKILL) >= 2;
        carried
            .iter()
            .find(|(_, n)| picks && n.contains("Lockpick"))
            .map(|(id, _)| (*id, false))
    }

    /// The locked door a route's journey stands at ([`TravelRequest::Unlocks`]) tried with the
    /// keys and lockpicks carried, one frame of it: the journey goes on through it, or is told it
    /// would not unlock and goes round.
    fn unlock_for_journey(&mut self, frame: &mut HookFrame<'_>, now: f64) {
        let at = frame
            .travel
            .trip
            .as_ref()
            .filter(|t| self.parked.as_ref().is_some_and(|(id, _)| *id == t.id))
            .and_then(|t| Some((t.id, t.locked_door?)));
        let Some((id, door)) = at else {
            // The journey went on, or ended: its door is let go of.
            self.door_work.take_if(|w| w.asked == Some(JOURNEY));
            return;
        };
        if self.door_work.is_none_or(|w| w.door != door) {
            let lever = frame.world.weenie(door).is_some_and(|w| {
                crate::automation::combat::lever_only(w.pwd.useability) == Some(true)
            });
            let mut work = DoorWork {
                door,
                state: DoorState::Pending { since: now },
                attempts: 0,
                asked: Some(JOURNEY),
                stood: true,
                unlocks: true,
                tool: None,
                picks: 0,
            };
            self.door_keys.clear();
            let left = self.left_doors.get(&door).is_some_and(|t| now < *t);
            work.tool = (!lever && !left)
                .then(|| self.next_door_tool(frame, &work))
                .flatten();
            if work.tool.is_none() {
                self.travel_out.push(TravelRequest::DoorShut { id, door });
                if !left {
                    self.left_doors.insert(door, now + DOOR_LOCKED_SKIP);
                    self.door_refusals.push(door);
                }
                return;
            }
            self.door_work = Some(work);
        }
        self.keep_detour(now);
        if let Some(work) = self.door_work.take() {
            self.work_door(work, frame, now);
        }
        if self
            .door_work
            .take_if(|w| matches!(w.state, DoorState::Cooldown { .. }))
            .is_some()
        {
            self.travel_out.push(TravelRequest::DoorShut { id, door });
        }
    }

    /// Ask the door opener for `door` on behalf of `who` (RynthAi's `RequestDoorOpen(door, by)`):
    /// opened whether the walk running opens doors or not, or with no walk at all (a fight's
    /// turn, by [`Self::work_asked_door`]). `false` while the opener is at a door already.
    pub fn ask_door(&mut self, door: ObjectId, who: &'static str, now: f64) -> bool {
        if self.door_work.is_some() {
            return false;
        }
        cat_log!(
            info,
            "nav",
            LogCat::Doors,
            "door {:08X}: asked for by {who}",
            door.0
        );
        self.door_work = Some(DoorWork {
            door,
            state: DoorState::Pending { since: now },
            attempts: 0,
            asked: Some(who),
            stood: false,
            unlocks: false,
            tool: None,
            picks: 0,
        });
        self.door_keys.clear();
        true
    }

    /// The door asked for with [`Self::ask_door`] let go of, used no more: its asker stood down.
    pub fn drop_asked_door(&mut self, door: ObjectId) {
        if let Some(w) = self
            .door_work
            .take_if(|w| w.door == door && w.asked.is_some())
        {
            cat_log!(
                info,
                "nav",
                LogCat::Doors,
                "door {:08X}: let go of{}",
                w.door.0,
                w.by()
            );
        }
    }

    /// Each frame's turn: a fight taking it, or the run stopping, lets go of the door a walk was
    /// opening, which the walk after it starts far from (RynthAi's `ResetDoorState` when combat
    /// takes the tick, and when the macro stops). A door asked for is its asker's to let go of.
    pub fn door_turn(&mut self, fighting: bool, running: bool) {
        let fought = std::mem::replace(&mut self.door_fought, fighting);
        if running && (fought || !fighting) {
            return;
        }
        if let Some(w) = self.door_work.take_if(|w| w.asked.is_none()) {
            cat_log!(
                info,
                "nav",
                LogCat::Doors,
                "door {:08X}: let go of, {}",
                w.door.0,
                if running {
                    "a fight took the turn"
                } else {
                    "the run stopped"
                }
            );
        }
    }

    /// The door asked for with [`Self::ask_door`], one frame of it, on a frame no walk of the
    /// engine's runs it (a fight's): until it is open or its cooldown is over.
    pub fn work_asked_door(&mut self, frame: &mut HookFrame<'_>) {
        if !self.door_work.is_some_and(|w| w.asked.is_some())
            || self
                .running
                .as_ref()
                .is_some_and(|r| matches!(r.goal, Goal::MoveTo { .. }))
        {
            return;
        }
        let now = frame.local_time;
        self.left_doors.retain(|_, until| now < *until);
        if frame.session.portal_space {
            self.last_portal = now;
            if let Some(w) = self.door_work.take() {
                cat_log!(
                    info,
                    "nav",
                    LogCat::Doors,
                    "door {:08X}: portal space, dropped{}",
                    w.door.0,
                    w.by()
                );
            }
            return;
        }
        if let Some(work) = self.door_work.take() {
            self.work_door(work, frame, now);
        }
    }

    /// The door the opener is at, and whether it has given it up for now (its cooldown).
    #[must_use]
    pub fn door_busy(&self) -> Option<(ObjectId, bool)> {
        self.door_work
            .map(|w| (w.door, matches!(w.state, DoorState::Cooldown { .. })))
    }

    /// Whether the opener leaves `door` alone at `now`: it opened a moment ago (a use would shut
    /// it) or the server said it is locked (`DoorOpenedSkipMs`, `DoorLockedSkipMs`). By the time,
    /// not by the list alone: the list is pruned only on the frames the opener runs.
    #[must_use]
    pub fn door_left_alone(&self, door: ObjectId, now: f64) -> bool {
        self.left_doors.get(&door).is_some_and(|until| now < *until)
    }

    /// The doors the opener gave up on as locked since the last call.
    pub fn take_door_refusals(&mut self) -> Vec<ObjectId> {
        std::mem::take(&mut self.door_refusals)
    }

    /// Whether `plugin`'s walk is running and holds forward (the run lock or the forward key):
    /// RynthAi's `NavigationEngine.HoldingForward`.
    #[must_use]
    pub fn holds_forward(&self, plugin: &str) -> bool {
        self.running.as_ref().is_some_and(|r| {
            r.plugin == plugin
                && matches!(r.goal, Goal::MoveTo { .. })
                && (self.run_owner.as_deref() == Some(plugin)
                    || self.held.contains(&NavKey::Forward))
        })
    }

    /// The closed door on the way of the walk running, within `range` of the character along
    /// its next legs (`FindClosedDoorOnPath`), as Only Doors On My Path finds one.
    #[must_use]
    pub fn shut_door_ahead(&self, frame: &HookFrame<'_>, range: f64) -> Option<ObjectId> {
        let r = self.running.as_ref()?;
        let Goal::MoveTo { target, .. } = r.goal else {
            return None;
        };
        let at = match target {
            Anchor::Object(o) => frame.places.object(o)?,
            Anchor::Place(p) => p,
        };
        let me = frame.places.player()?;
        let doors = OpensDoors {
            range,
            on_path: true,
        };
        self.door_to_open(r, frame, &me, &at, doors, false, frame.local_time)
    }

    /// The shut door a walk opens next: the nearest in range, on its way when it opens only those
    /// (`FindClosedDoorOnPath`, `FindNearestClosedDoor`). `following`, one opened lately is taken
    /// too, a locked one still not.
    #[allow(clippy::too_many_arguments)]
    fn door_to_open(
        &self,
        r: &Running,
        frame: &HookFrame<'_>,
        me: &Position,
        at: &Position,
        doors: OpensDoors,
        following: bool,
        now: f64,
    ) -> Option<ObjectId> {
        let open = |id: ObjectId| crate::reads::open(frame, id) == Some(true);
        let (ax, ay, az) = places::global(me);
        let mut way = vec![(ax, ay)];
        for p in std::iter::once(*at).chain(r.leg.as_ref().and_then(RouteLeg::next)) {
            let (x, y, _) = places::global(&p);
            way.push((x, y));
        }
        let on_way = |x: f64, y: f64| {
            way.windows(2).any(|leg| {
                let ((fx, fy), (tx, ty)) = (leg[0], leg[1]);
                let (dx, dy) = (tx - fx, ty - fy);
                let len2 = (dx * dx + dy * dy).max(1e-6);
                let t = (((x - fx) * dx + (y - fy) * dy) / len2).clamp(0.0, 1.0);
                ((x - fx - t * dx).powi(2) + (y - fy - t * dy).powi(2)).sqrt() <= PATH_DOOR_ACROSS
            })
        };
        frame
            .world
            .tables
            .weenies
            .iter()
            .filter(|(id, w)| {
                crate::reads::class_of(w).1 == "Door"
                    && crate::automation::combat::lever_only(w.pwd.useability) != Some(true)
                    && !open(*id)
                    && !(self.door_left_alone(*id, now)
                        && (!following || self.locked_doors.contains(id)))
            })
            .filter_map(|(id, _)| {
                let place = frame.places.object(id)?;
                let (x, y, z) = places::global(&place);
                let near = places::ground_distance(me, &place);
                (near <= doors.range
                    && (z - az).abs() <= PATH_DOOR_RISE
                    && (!doors.on_path || on_way(x, y)))
                .then_some((near, id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
    }

    /// A shut door across a move along's way, near: the character stands, and the door is used,
    /// and used again after a while, as a journey's walk uses one. Answers the move's end when the
    /// door will not open (locked, the server says, or still shut after its uses), and that the
    /// frame is the door's (`Some(None)`) while it is opened; `None` when there is no such door,
    /// or it stands open.
    #[allow(clippy::cast_possible_truncation)]
    fn door_on_the_way(
        &mut self,
        r: &mut Running,
        frame: &mut HookFrame<'_>,
        me: &Position,
        toward: Option<&Position>,
        now: f64,
    ) -> Option<Option<Result<Value, String>>> {
        let open = |id: ObjectId| crate::reads::open(frame, id) == Some(true);
        let door = match r.door {
            Some((d, ..)) => d,
            None => {
                let to = toward?;
                let (ax, ay, _) = places::global(me);
                let (bx, by, _) = places::global(to);
                let (dx, dy) = (bx - ax, by - ay);
                let len2 = (dx * dx + dy * dy).max(1e-6);
                frame
                    .world
                    .tables
                    .weenies
                    .iter()
                    .filter(|(id, w)| crate::reads::class_of(w).1 == "Door" && !open(*id))
                    .filter_map(|(id, _)| {
                        let at = frame.places.object(id)?;
                        let (x, y, _) = places::global(&at);
                        let t = ((x - ax) * dx + (y - ay) * dy) / len2;
                        let across = ((x - ax - t * dx).powi(2) + (y - ay - t * dy).powi(2)).sqrt();
                        // By height too: a dungeon's floors can have doors over one another.
                        let near = places::distance(me, &at);
                        (t > 0.0 && across <= DOOR_ACROSS && near <= DOOR_NEAR)
                            .then_some((near, id))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))?
                    .1
            }
        };
        if open(door) {
            // Open: on through it, from standing.
            self.locked_doors.remove(&door);
            r.door = None;
            if let Some(f) = r.follower.as_mut() {
                f.held_up(now);
            }
            return None;
        }
        self.set_held(frame, NavKey::Forward, false);
        self.set_turn(frame, None);
        if let Some(f) = r.follower.as_mut() {
            f.held_up(now);
        }
        let shut = |why: &'static str| {
            let d = door_value(frame.world, door).with("why", why);
            let name = d.get("name").as_str().unwrap_or("the door").to_owned();
            (d, name)
        };
        if self.locked_doors.contains(&door) {
            let (d, name) = shut("locked");
            self.shut_doors.insert((r.plugin.clone(), r.id), d);
            Self::let_go_of(frame, &mut self.held);
            return Some(Some(Err(format!(
                "door_shut: {name} is locked, the server says"
            ))));
        }
        match r.door {
            Some((_, since, tries)) if now - since <= DOOR_WAIT => {
                r.door = Some((door, since, tries));
            }
            Some((_, _, tries)) if tries >= DOOR_TRIES => {
                let (d, name) = shut("no_answer");
                self.shut_doors.insert((r.plugin.clone(), r.id), d);
                Self::let_go_of(frame, &mut self.held);
                return Some(Some(Err(format!(
                    "door_shut: {name} did not open after {DOOR_TRIES} uses"
                ))));
            }
            used => {
                frame.request(pyreal_client_contract::UiRequest::Use(door));
                r.door = Some((door, now, used.map_or(0, |(_, _, n)| n) + 1));
            }
        }
        Some(None)
    }

    /// Run toward `at` while it is ahead; when it is off to the side, stop and turn in place first.
    /// A turn is never asked for while running: the client's turn-to-heading ends forward motion
    /// when it finishes. Close by, it runs on past a target it will pass within `range` of.
    fn steer(
        &mut self,
        r: &mut Running,
        frame: &mut HookFrame<'_>,
        me: &Position,
        at: &Position,
        range: f64,
        now: f64,
    ) {
        let b = places::bearing(me, at);
        let off = places::turn(places::heading(me), b).abs();
        let plugin = r.plugin.clone();
        let running = self.run_owner.as_deref() == Some(plugin.as_str()) && self.lock(frame);
        // How near it passes, running on as it faces.
        let passes =
            places::ground_distance(me, at) * pyreal_primitives::num::math::sin(off.to_radians());
        if off > TURN_TOLERANCE && !(running && off < 90.0 && passes <= PASS_WITHIN * range) {
            self.run(frame, &plugin, false);
            // Running, it stops this frame and turns from the next: the stop would end the turn.
            if !running {
                Self::face(r, frame, b, now);
            }
        } else {
            self.run(frame, &plugin, true);
        }
    }
}

/// A journey's leg as plugins read it: `{ kind, to, ... }` by kind.
#[must_use]
pub fn leg_value(leg: &TravelLeg) -> Value {
    let v = Value::map().with("kind", leg.kind());
    let place = |p: &Position| places::to_value(p);
    match leg {
        TravelLeg::Walk { to, path } => v
            .with("to", place(to))
            .with("path", Value::List(path.iter().map(place).collect())),
        TravelLeg::Door { object, at } => v.with("object", object.0).with("to", place(at)),
        TravelLeg::Portal {
            name,
            wcid,
            from,
            to,
            source,
            stand: _,
            sender: _,
        } => {
            let mut v = v
                .with("name", name.as_str())
                .with("from", place(from))
                .with("source", source.word());
            if let Some(w) = wcid {
                v = v.with("class", *w);
            }
            if let Some(t) = to {
                v = v.with("to", place(t));
            }
            v
        }
        TravelLeg::Recall {
            name,
            recall,
            item,
            to,
        } => {
            let mut v = v
                .with("name", name.as_str())
                .with("recall", recall.word())
                .with("to", place(to));
            if let Some(i) = item {
                v = v.with("item", i.0);
            }
            v
        }
        TravelLeg::HandBack {
            name,
            token,
            at,
            to,
        } => v
            .with("name", name.as_str())
            .with("token", token.as_str())
            .with("from", place(at))
            .with("to", place(to)),
        TravelLeg::Drop { from, to, height } => v
            .with("from", place(from))
            .with("to", place(to))
            .with("height", f64::from(*height)),
    }
}

/// A planned journey as plugins read it: `{ legs, seconds }`.
#[must_use]
pub fn plan_value(plan: &TravelPlan) -> Value {
    Value::map()
        .with(
            "legs",
            Value::List(plan.legs.iter().map(leg_value).collect()),
        )
        .with("seconds", (f64::from(plan.seconds) * 10.0).round() / 10.0)
}

/// What `nav.where` answers: `{ kind, landblock, cell, area }`, the kind and the area where the
/// client can tell them.
#[must_use]
pub fn where_value(place: &pyreal_client_runtime::travel::TravelWhere) -> Value {
    let mut v = Value::map()
        .with("landblock", i64::from(place.at.cell.0 >> 16))
        .with("cell", i64::from(place.at.cell.0));
    if let Some(kind) = place.kind {
        v = v.with("kind", kind.name());
    }
    if let Some(area) = &place.area {
        v = v.with("area", area.as_str());
    }
    v
}

/// What `nav.rooms` answers: `{ kind, rooms, ways }`, each room `{ id, cells, middle, size }` and
/// each way `{ a, b, at, width, door, drop, one_way, blocked, outside }`.
#[must_use]
pub fn rooms_value(r: &pyreal_navigation::cells::Rooms) -> Value {
    let round = |x: f32, by: f64| (f64::from(x) * by).round() / by;
    let rooms = r
        .rooms
        .iter()
        .map(|room| {
            let mut v = Value::map()
                .with("id", i64::from(room.id))
                .with(
                    "cells",
                    Value::List(
                        room.cells
                            .iter()
                            .map(|c| Value::Int(i64::from(c.0)))
                            .collect(),
                    ),
                )
                .with("size", round(room.size, 10.0));
            if let Some(m) = &room.middle {
                v = v.with("middle", places::to_value(m));
            }
            v
        })
        .collect();
    let ways = r
        .ways
        .iter()
        .map(|w| {
            let mut v = Value::map()
                .with("a", i64::from(w.a))
                .with("at", places::to_value(&w.at))
                .with("width", round(w.width, 100.0))
                .with("one_way", w.one_way)
                .with("blocked", w.blocked);
            v = match w.b {
                Some(b) => v.with("b", i64::from(b)),
                None => v.with("outside", true),
            };
            if let Some(d) = w.door {
                v = v.with("door", i64::from(d.0));
            }
            if let Some(h) = w.drop {
                v = v.with("drop", round(h, 100.0));
            }
            v
        })
        .collect();
    Value::map()
        .with("kind", r.kind.name())
        .with("rooms", Value::List(rooms))
        .with("ways", Value::List(ways))
}

/// A walking route as plugins read it: `{ points, doors, length, complete }`, each door
/// `{ object, at }` with `at` the corner (counting from 1) it is opened from.
#[must_use]
pub fn route_value(route: &TravelRoute) -> Value {
    Value::map()
        .with(
            "points",
            Value::List(route.points.iter().map(places::to_value).collect()),
        )
        .with(
            "doors",
            Value::List(
                route
                    .doors
                    .iter()
                    .map(|(object, at)| {
                        Value::map()
                            .with("object", object.0)
                            .with("at", i64::try_from(*at).unwrap_or(0) + 1)
                    })
                    .collect(),
            ),
        )
        .with("length", (f64::from(route.length) * 10.0).round() / 10.0)
        .with("complete", route.complete)
}

/// What a use taught, as plugins read it.
fn learned_value(what: &Learned) -> Value {
    match what {
        Learned::Portal { name, to } => Value::map()
            .with("kind", "portal")
            .with("name", name.as_str())
            .with("to", places::to_value(to)),
        Learned::Refusal { name, reason } => Value::map()
            .with("kind", "refusal")
            .with("name", name.as_str())
            .with("reason", reason.as_str()),
        Learned::Recall { recall, to } => Value::map()
            .with("kind", "recall")
            .with("recall", recall.word())
            .with("to", places::to_value(to)),
    }
}

#[cfg(test)]
mod follow_tests;
#[cfg(test)]
mod patrol_tests;
#[cfg(test)]
mod walk_tests;
