//! Travel: carrying a journey out for the player's character.
//!
//! A journey is planned over walking, the portals this world's store knows and the character's
//! own recalls ([`pyreal_navigation::plan_journey`]), and each leg is carried out as a player
//! would: walking with the turn and forward keys (a long outdoor leg a window at a time, round the
//! obstacles and the creatures standing near the route, opening doors on the way), using a
//! portal once standing at it, recalling by item, by spell (taking up a caster and going into
//! the magic stance first) or by command, and handing a person's token back to them (the Training
//! Academy's way out, which the player is asked about first: it is for good). What each use shows
//! is learned and kept per world and account: where a portal sent the character, that it refused, where each
//! recall landed. A leg that fails is learned from and the journey planned again.
//!
//! One journey runs at a time. It is asked for with a
//! [`TravelRequest`](crate::travel::TravelRequest) and answers with
//! [`TravelEvent`](crate::travel::TravelEvent)s; its state for display is a
//! [`TripView`](crate::travel::TripView). The player's own movement ends it.
//!
//! The store is one text file per world and account (an account's first begins from the world's
//! shared file of earlier clients), in the folder the travel was given, beside an optional hints
//! file read at each start and never written. A world whose server publishes no portal table has
//! the portal list of its kind of server as hints ([`pyreal_navigation::portal_list()`]), and on
//! every world that list says what each published or learned portal asks and is.
//! Each save reads the file again and takes in what another client of the same account wrote to
//! it since. A file that is there but does not read (a later client's, or damaged) is never
//! written: the session keeps what it learns in memory.
//!
//! Planning is never done in the frame: journeys and routes are asked of [`crate::planning`] and
//! taken up when they are answered, some frames later; the character stands while it waits.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use pyreal_dat::RetailDatStore;
use pyreal_navigation::{
    global, global_distance, CharacterState, DoorState, EdgeSource, FollowConfig, Follower,
    HandBack, Journey, LandNavSource, Leg, NavConfig, NavPath, NavWorld, NoPath, Obstacle,
    ObstacleKind, PortalSighting, PortalStore, Recall, StaticPlacement, Steer, Teleport,
    TeleportOutcome, TeleportWatch, WaypointAction,
};
use pyreal_physics::SetupGeometry;
use pyreal_primitives::num::math::hypotf;
use pyreal_primitives::num::to_i32;
use pyreal_primitives::{CellId, DataId, Frame, LandblockId, ObjectId, Position, Quat, Vec3};
use pyreal_world_data::land_source::DatLandSource;

use crate::planning::{Answer, Goal, Job, NoWay, Planning};

mod copies;
mod recalls;
pub use recalls::{
    recall_set_off, SpellPlace, SpellPlaces, TieTarget, LIFESTONE_RECALL, NO_RECALL, TIES,
    WALKED_INTO,
};

/// A setup resolver over the dat store, memoised.
pub type Setups = Box<dyn Fn(DataId) -> Option<Arc<SetupGeometry>>>;

/// The outdoor placements of a landblock, memoised.
pub type Placements = Box<dyn Fn(LandblockId) -> Vec<StaticPlacement>>;

/// The planner over the client's own land source.
pub type Planner = NavWorld<LandNavSource<Arc<DatLandSource>, Setups, Placements>>;

/// The bit a journey's id has when the interface asked for it, rather than a plugin.
pub const NATIVE_TRIP: u64 = 1 << 63;

/// Which kinds of leg a journey may use besides walking.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TravelAllow {
    /// Portals.
    pub portals: bool,
    /// Recall spells the character casts.
    pub spells: bool,
    /// Recall items the character carries.
    pub items: bool,
    /// The recalls every character has by command.
    pub commands: bool,
    /// Drops off ledges, where nothing else leads there. They go one way: off, a goal only a drop
    /// leads to is not reached.
    pub drops: bool,
    /// How much of the character's health now (0 to 1) the journey's drops off ledges may cost
    /// together; 0 takes only drops it lands from unhurt.
    pub fall_share: f32,
    /// The walk is watched as RynthAi's navigation watches its own (`UpdateWatchdog`): every
    /// [`WATCH_SECS`], with the forward key held, a body that moved less than [`WATCH_METRES`]
    /// since the last look is stuck, and that ends the journey `stuck` for the one who asked to
    /// get it unstuck. Its own jump, steps aside and re-plans at a stop are left out, and its
    /// re-plans round a stop have no limit.
    pub ends_when_stuck: bool,
    /// The server's known traps are crossed where no way round is shorter by their cost; off,
    /// never, and a goal past them is not reached ([`pyreal_navigation::NavConfig::traps_block`]).
    pub cross_traps: bool,
    /// The creatures the walk turned away from are planned round while they stay, near or far, and
    /// a way one stopped the body on is left until it moves. Off for RynthSuite's own walks.
    pub remembers_creatures: bool,
}

impl Default for TravelAllow {
    fn default() -> Self {
        Self {
            portals: true,
            spells: true,
            items: true,
            commands: true,
            drops: true,
            fall_share: 0.0,
            ends_when_stuck: false,
            cross_traps: true,
            remembers_creatures: true,
        }
    }
}

impl TravelAllow {
    /// The highest drop off a ledge it lets `c` take, metres: `0.0` for none.
    fn highest_drop(&self, c: &CharacterState) -> f32 {
        if self.drops {
            c.highest_drop(self.fall_share)
        } else {
            0.0
        }
    }
}

/// How often a journey that ends when stuck looks at how far the body went, seconds, and the
/// least it must have gone with the forward key held, metres (RynthAi's `WatchdogMs` and
/// `StuckYd`, whose yards are the world's metres).
pub const WATCH_SECS: f64 = 5.0;
pub const WATCH_METRES: f32 = 2.0;

/// Where a journey goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TravelTarget {
    /// A place.
    Place(Position),
    /// An object, where it is when the journey is planned.
    Object(ObjectId),
    /// A cell: an interior cell's middle, or a land cell's middle on the ground.
    Cell(CellId),
}

/// What is asked of the travel.
#[derive(Debug, Clone, PartialEq)]
pub enum TravelRequest {
    /// Go there: a journey already running ends `replaced`.
    Go {
        id: u64,
        target: TravelTarget,
        allow: TravelAllow,
    },
    /// Go to each place in turn, without stopping between them: the walk on from each is
    /// planned while the walk to it is under way. It arrives at the last; a journey already
    /// running ends `replaced`.
    Through {
        id: u64,
        places: Vec<Position>,
        allow: TravelAllow,
    },
    /// The journey there, planned but not carried out.
    Plan {
        id: u64,
        target: TravelTarget,
        allow: TravelAllow,
    },
    /// Use each recall whose destination is not yet known, to learn it.
    LearnRecalls { id: u64 },
    /// The walking route there, round what stands in the way and through doors, planned but not
    /// walked: from `from` (the character when `None`), ending within `near` metres of the target
    /// when given (an object's at least its use range).
    Route {
        id: u64,
        target: TravelTarget,
        from: Option<Position>,
        near: Option<f32>,
    },
    /// What ground `at` is on, and the stretch of it a walk joins.
    Where { id: u64, at: Position },
    /// The cells of the dungeon or building `at` is in, and the ways between them.
    Cells { id: u64, at: Position },
    /// The rooms of the dungeon the character stands in, a patrol starting where it stands.
    Rooms { id: u64 },
    /// RynthAi's dungeon patrol laid from where `ask` says the character stands, built off the
    /// frame over the dungeon's map.
    DungeonPatrol {
        id: u64,
        ask: Box<pyreal_navigation::dungeon::PatrolAsk>,
    },
    /// End journey `id` with `reason`.
    Cancel { id: u64, reason: String },
    /// Whoever asked for journey `id` may unlock a door: its walk stands at one the server says is
    /// locked ([`TripView::locked_door`]) until the door opens or [`TravelRequest::DoorShut`].
    Unlocks { id: u64 },
    /// The portal standing at `at` is left out of every plan for `secs` wall seconds.
    LeavePortalOut { at: Position, secs: f64 },
    /// `recall`, by an item (`item`) or by its command or spell, is left out of every plan for
    /// `secs` wall seconds.
    LeaveRecallOut {
        recall: Recall,
        item: bool,
        secs: f64,
    },
    /// `door`, stood at by journey `id`, would not unlock: it is planned round.
    DoorShut { id: u64, door: ObjectId },
    /// The floor where the character stands hurt it (lava, acid): walks keep out of the cells
    /// floored like it, for the rest of the session.
    Hazard { at: Position },
    /// What a walk on dungeon `block`'s floor map keeps out of: the cells a known hazard covers
    /// and the smaller spots, each a circle `(x, y, z, radius)`, and the openings the dungeon
    /// patrol keeps shut (its stuck openings and shut doors'), replacing the last.
    FloorHazards {
        block: u16,
        cells: BTreeSet<u32>,
        circles: Vec<(f64, f64, f64, f64)>,
        openings: BTreeSet<u64>,
    },
}

/// One leg of a journey, as shown and told.
#[derive(Debug, Clone, PartialEq)]
pub enum TravelLeg {
    /// Walk to `to`; `path` the route's corners once it is planned (empty before).
    Walk { to: Position, path: Vec<Position> },
    /// Open this door on the way.
    Door { object: ObjectId, at: Position },
    /// Use this portal.
    Portal {
        name: String,
        wcid: Option<u32>,
        from: Position,
        to: Option<Position>,
        source: EdgeSource,
        /// Where to stand to use it, out of its touch with a clear walk on to it: found for the
        /// interface's plans only, where there is such a spot.
        stand: Option<Position>,
        /// It is a person, or a thing used like one, that sends the character on when talked to.
        sender: bool,
    },
    /// Recall.
    Recall {
        name: String,
        recall: Recall,
        item: Option<ObjectId>,
        to: Position,
    },
    /// Hand the token back to the person `name` standing at `at` (taking it from them first),
    /// and be sent on to `to`.
    HandBack {
        name: String,
        token: String,
        at: Position,
        to: Position,
    },
    /// Step off the ledge at `from` and come down at `to`, `height` metres below.
    Drop {
        from: Position,
        to: Position,
        height: f32,
    },
}

impl TravelLeg {
    /// The leg's kind, as a word.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Walk { .. } => "walk",
            Self::Door { .. } => "door",
            Self::Portal { .. } => "portal",
            Self::Recall { .. } => "recall",
            Self::HandBack { .. } => "hand_back",
            Self::Drop { .. } => "drop",
        }
    }

    /// Where the leg ends, when it is known.
    #[must_use]
    pub fn end(&self) -> Option<Position> {
        match self {
            Self::Walk { to, .. } => Some(*to),
            Self::Door { at, .. } => Some(*at),
            Self::Portal { to, .. } => *to,
            Self::Recall { to, .. } | Self::HandBack { to, .. } | Self::Drop { to, .. } => {
                Some(*to)
            }
        }
    }

    fn of(leg: &Leg) -> Self {
        match leg {
            Leg::Walk { to } => Self::Walk {
                to: *to,
                path: Vec::new(),
            },
            Leg::Portal { edge } => Self::Portal {
                name: edge.name.clone(),
                wcid: edge.wcid,
                from: edge.from,
                to: edge.to,
                source: edge.source,
                stand: None,
                sender: edge.is_sender(),
            },
            Leg::Teleport { teleport } => Self::Recall {
                name: teleport.name.clone(),
                recall: teleport.recall,
                item: teleport.item,
                to: teleport.to,
            },
            Leg::HandBack { hand_back } => Self::HandBack {
                name: hand_back.name.clone(),
                token: hand_back.token.clone(),
                at: hand_back.at,
                to: hand_back.to,
            },
            Leg::Drop { drop } => Self::Drop {
                from: drop.stand,
                to: drop.land,
                height: drop.height,
            },
        }
    }
}

/// A planned journey, as shown and told.
#[derive(Debug, Clone, PartialEq)]
pub struct TravelPlan {
    /// The legs in order; the first walk's doors as legs of their own when its route is planned.
    pub legs: Vec<TravelLeg>,
    /// Seconds it is expected to take.
    pub seconds: f32,
    /// Where it ends: the goal at a place to stand, beside a portal it lies on. Told to the
    /// interface's plans only.
    pub to: Option<Position>,
}

/// What ground a place is on, and the stretch of it a walk joins.
#[derive(Debug, Clone, PartialEq)]
pub struct TravelWhere {
    /// The place asked about.
    pub at: Position,
    /// What ground it is: outdoors, a building's inside or a dungeon; `None` for an inside the
    /// client cannot tell.
    pub kind: Option<GroundKind>,
    /// The stretch of ground a walk from it reaches, by a name of the client's own: two places of
    /// the same name are joined by walking. `None` where it cannot tell.
    pub area: Option<String>,
}

/// What ground a place is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroundKind {
    Outdoors,
    Building,
    Dungeon,
}

impl GroundKind {
    /// Its name, as a plugin reads it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Outdoors => "outdoors",
            Self::Building => "building",
            Self::Dungeon => "dungeon",
        }
    }
}

impl TravelWhere {
    /// What `at` is, from the realm the client's planner reads it in.
    #[must_use]
    pub fn of(at: Position, realm: Option<pyreal_navigation::Realm>) -> Self {
        use pyreal_navigation::Realm;
        let outdoors = at.cell.0 & 0xFFFF < 0x0100;
        let kind = match (outdoors, realm) {
            (true, _) => Some(GroundKind::Outdoors),
            (false, Some(r)) if r.is_outdoors() => Some(GroundKind::Building),
            (false, Some(_)) => Some(GroundKind::Dungeon),
            (false, None) => None,
        };
        let area = realm.map(|r| match r {
            Realm::Outdoors => String::from("outdoors"),
            Realm::Land(area) => format!("land:{area}"),
            Realm::Dungeon(block) => format!("dungeon:{block:04X}"),
            Realm::Part(cell) => format!("part:{:08X}", cell.0),
            Realm::Set { part, set } => format!("part:{:08X}:{set}", part.0),
        });
        Self { at, kind, area }
    }
}

/// A walking route, planned but not walked: the client's own planner's answer.
#[derive(Debug, Clone, PartialEq)]
pub struct TravelRoute {
    /// The corners: the first where the character stands, the last the place to stand nearest the
    /// target.
    pub points: Vec<Position>,
    /// The closed doors on the way: each door and the corner (an index into `points`) it is
    /// opened from before the next leg walks through it.
    pub doors: Vec<(ObjectId, usize)>,
    /// Metres along the corners.
    pub length: f32,
    /// Whether the route reaches the target: false when the target lies beyond what one plan
    /// covers, the route then ending on the way there.
    pub complete: bool,
}

/// What a use taught.
#[derive(Debug, Clone, PartialEq)]
pub enum Learned {
    /// A portal sent the character here.
    Portal { name: String, to: Position },
    /// A portal refused the character.
    Refusal { name: String, reason: String },
    /// A recall sent the character here.
    Recall { recall: Recall, to: Position },
}

/// What a journey came to.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TripStats {
    /// Journeys planned (the first, and one for each replan after a failed leg).
    pub journeys: u32,
    pub portal_uses: u32,
    pub refusals: u32,
    pub recalls: u32,
    /// Metres walked.
    pub walked: f32,
    /// Seconds by the game clock and the wall clock.
    pub game_seconds: f64,
    pub wall_seconds: f64,
    pub stuck: u32,
    pub replans: u32,
    /// Replans round obstacles that appeared, and round creatures.
    pub obstacle_replans: u32,
    pub creature_replans: u32,
    pub doors: u32,
}

/// What happened to a journey.
#[derive(Debug, Clone, PartialEq)]
pub enum TravelEvent {
    /// A journey was planned (`reason` why, when it replaces one that failed).
    Planned {
        id: u64,
        plan: TravelPlan,
        reason: Option<String>,
    },
    /// The answer to [`TravelRequest::Plan`]: the plan, or why there is none.
    Answer {
        id: u64,
        plan: Result<TravelPlan, String>,
    },
    /// The answer to [`TravelRequest::Route`]: the route, or why there is none (`no_position`,
    /// `no_world`, `no_target`, `no_route`, `too_far`).
    Route {
        id: u64,
        route: Result<TravelRoute, String>,
    },
    /// The answer to [`TravelRequest::Where`].
    Where { id: u64, place: TravelWhere },
    /// The answer to [`TravelRequest::Cells`]; `None` where the cells cannot be read.
    Cells {
        id: u64,
        cells: Option<pyreal_navigation::cells::Rooms>,
    },
    /// Leg `index` began.
    Leg {
        id: u64,
        index: usize,
        leg: TravelLeg,
    },
    /// A use taught something.
    Learned { id: u64, what: Learned },
    /// The journey arrived, `distance` metres from the goal.
    Arrived {
        id: u64,
        distance: f32,
        stats: TripStats,
    },
    /// The journey ended without arriving.
    Failed {
        id: u64,
        reason: String,
        stats: TripStats,
        /// The creature that stood in the way, by id and name, when a creature stopped it.
        creature: Option<(ObjectId, String)>,
    },
    /// The answer to [`TravelRequest::Rooms`]: the rooms, or why there are none (`no_position`,
    /// `no_world`, `outdoors`, `no_place`).
    Rooms {
        id: u64,
        rooms: Result<Arc<pyreal_navigation::RoomGraph>, String>,
    },
    /// The answer to [`TravelRequest::DungeonPatrol`]: the patrol or why there is none, with the
    /// lines its build wrote to the log. Refused as not ready (`no_world`) without a world.
    DungeonPatrol {
        id: u64,
        outcome: Arc<pyreal_navigation::dungeon::PatrolOutcome>,
    },
}

/// The journey in progress, for display.
#[derive(Debug, Clone, PartialEq)]
pub struct TripView {
    pub id: u64,
    /// Its legs.
    pub legs: Vec<TravelLeg>,
    /// The leg being carried out, an index into `legs`.
    pub leg: usize,
    /// Where the leg being carried out goes: the walk's end, the portal, a recall's landing.
    pub target: Option<Position>,
    /// The way still to go: the rest of the walk being followed, then each later leg's end.
    pub route: Vec<Position>,
    /// The way still to walk, as one line: from the corner of the walk being followed that the
    /// character has passed last, through the rest of it and each walk after it, to where the
    /// route next leaves the ground (a portal, a recall, a hand-back, a drop) or ends. Walking on
    /// along it drops its corners from the front; a new plan replaces it.
    pub way: Vec<Position>,
    /// The goal.
    pub goal: Position,
    /// The locked door the walk stands at for whoever may unlock it ([`TravelRequest::Unlocks`]).
    pub locked_door: Option<ObjectId>,
}

/// What the travel tells a frame: this frame's events and the journey in progress.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TravelStatus {
    pub events: Vec<TravelEvent>,
    pub trip: Option<TripView>,
}

/// What the travel asks the frame to do.
#[derive(Debug, Clone, PartialEq)]
pub enum TravelCommand {
    /// Hold or release the forward key.
    Forward(bool),
    /// Hold or release the walk key: forward walks rather than runs while it is held.
    Walk(bool),
    /// Jump, the least a jump can: the key pressed and let go at once.
    Jump,
    /// Hold the turn-left key (`Some(false)`), the turn-right key (`Some(true)`), or neither.
    Turn(Option<bool>),
    /// Face this heading at once, degrees clockwise from north: this frame's part of a bend
    /// steered through, or the last of a turn.
    Face(f32),
    /// Use this object: a door, a portal, a recall item.
    Use(ObjectId),
    /// Take up this item (a caster).
    Wield(ObjectId),
    /// Go into or out of the combat stance the wielded item gives.
    ToggleCombat,
    /// Cast this spell.
    Cast(u32),
    /// Send this chat line, as typed.
    Chat(String),
    /// Give this item, one of the character's, to this person.
    Give { item: ObjectId, target: ObjectId },
    /// Ask the player this, yes or no; the answer comes back as [`TravelInput::answer`].
    Ask(String),
}

/// An object in the world a route has to respect, with its name for the log.
#[derive(Debug, Clone)]
pub struct WorldObstacle {
    pub obstacle: Obstacle,
    pub name: String,
}

/// A portal the character can see, with its object id.
#[derive(Debug, Clone)]
pub struct PortalSeen {
    pub id: ObjectId,
    pub sighting: PortalSighting,
    /// Its appraisal, where the client has one, says Portal Recall does not return to it.
    pub no_recall: bool,
    /// It is a person, or a thing used like one, that sends the character on when talked to: the
    /// sighting is the listed one's class and place.
    pub sender: bool,
}

/// A person in sight who sends the character on when it hands back the token they give it (the
/// Training Academy's exit person), with the question the player is asked before a journey hands
/// it back. Where they send the character is the travel's to know: where a portal of their
/// dungeon that leads out of it sends.
#[derive(Debug, Clone, PartialEq)]
pub struct HandBackSeen {
    pub object: ObjectId,
    pub name: String,
    pub at: Position,
    /// The name of the token they give and take back.
    pub token: String,
    pub question: String,
}

/// The character's stance and caster, for casting.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stance {
    /// In the magic stance now.
    pub magic: bool,
    /// In a combat stance now, the magic one included.
    pub combat: bool,
    /// A caster is wielded.
    pub caster_wielded: bool,
    /// A caster carried in the pack, to take up.
    pub caster_carried: Option<ObjectId>,
    /// Busy with something else (a use, a cast): a cast waits.
    pub busy: bool,
}

/// What the frame tells the travel.
pub struct TravelInput<'a> {
    /// The game clock the body is stepped by.
    pub now: f64,
    /// The wall clock.
    pub wall: f64,
    /// The player's position, when there is a body.
    pub at: Option<Position>,
    /// Whether no teleport is in progress.
    pub idle: bool,
    /// The land source, when the world is built.
    pub land: Option<&'a Arc<DatLandSource>>,
    /// The dat store.
    pub store: &'a Arc<RetailDatStore>,
    /// The character's recalls and state.
    pub character: CharacterState,
    /// Its stance and caster.
    pub stance: Stance,
    /// The portals in sight.
    pub portals: Vec<PortalSeen>,
    /// The world's identity, once known.
    pub world: Option<String>,
    /// Whether the player moved the character themselves this frame.
    pub player_input: bool,
    /// What the server does about a use that was not the journey's own.
    pub approach: Approach,
    /// Whether a spell the character cast fizzled since the last step.
    pub fizzled: bool,
    /// Whether the server refused a portal since the last step because the last teleport was too
    /// recent ([`TELEPORTED_TOO_RECENTLY`]).
    pub too_recent: bool,
    /// Where an object is.
    pub object: &'a dyn Fn(ObjectId) -> Option<Position>,
    /// What a walk to use an object needs to know of it.
    pub use_of: &'a dyn Fn(ObjectId) -> Option<ObjectUse>,
    /// The people in sight who send the character on for a token handed back.
    pub hand_backs: Vec<HandBackSeen>,
    /// An item of this name the character holds, if any.
    pub holds: &'a dyn Fn(&str) -> Option<ObjectId>,
    /// The player's answer to the travel's question, since the last step.
    pub answer: Option<bool>,
    /// Whether the character is dead: its body's forward motion is `Dead`.
    pub dead: bool,
}

/// The server's walk to something a request other than the journey's own asked to use, pick up or
/// give to: a key the journey pressed or let go of on the way would cancel it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Approach {
    /// None.
    #[default]
    None,
    /// Just asked for: the walk may be on its way here.
    Asked,
    /// Under way.
    Walking,
    /// Not walking, with the use still unanswered.
    Unanswered,
}

/// What a walk to use an object needs to know of it: its use radius, when its description gives
/// one, and its body (its setup and scale), whose cylinder the use is measured from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObjectUse {
    pub use_radius: Option<f32>,
    pub setup: Option<u32>,
    pub scale: f32,
}

impl std::fmt::Debug for TravelInput<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TravelInput")
            .field("at", &self.at)
            .field("idle", &self.idle)
            .field("world", &self.world)
            .finish_non_exhaustive()
    }
}

/// Where the store's files are: `<dir>/<prefix><world>.tsv` and `<dir>/<prefix>hints.tsv`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoreFiles {
    pub dir: Option<PathBuf>,
    pub prefix: String,
}

/// How long a used door is waited for to stand open, seconds; and how many uses it gets before
/// the walk goes round it for now. A door is judged locked only on the server's answer. With no
/// way round, a door with no such answer gets this many uses once more, and that is the most a
/// journey gives it.
const DOOR_WAIT: f64 = 4.0;
const DOOR_TRIES: u32 = 4;
/// The same after talking to the person who opens it, seconds: they speak first, and a gate opened
/// so shuts again by itself some seconds later.
const DOOR_PERSON_WAIT: f64 = 10.0;
/// How long a door the server answered as locked is remembered from one journey to the next, wall
/// seconds, when it is not seen open or unlocked before.
const DOOR_REMEMBERED: f64 = 300.0;
/// How long the walk stands at a locked door for whoever may unlock it, wall seconds: four keys
/// and three lockpicks, each answered.
const DOOR_UNLOCK_WAIT: f64 = 60.0;

/// How long a use's answer is waited for once the server's walk to it is over, seconds.
const APPROACH_ANSWER: f64 = 1.0;
/// The server's walk to something that has left the body within [`SERVER_WALK_STANDS`] metres of
/// one spot this long is over, seconds: the server gives its walk up after 15 without a word that
/// ends it here (a lever behind the gate it opens).
const SERVER_WALK_OVER: f64 = 15.0;
const SERVER_WALK_STANDS: f32 = 0.5;

/// How near a portal stands to a place no walk reaches for it to be that portal, metres: the walk
/// aims at the nearest place to stand, which may be a few metres off the portal.
const UNWALKABLE_NEAR: f32 = 8.0;

/// What a journey fails with when the only portals that lead on stand where no walk reaches.
const UNWALKABLE: &str = "no walk reaches";

/// How near a portal of the journey's own the walk to it may come, metres: the leg's portal may
/// stand a few metres off where the store has it.
const PORTAL_KEPT_NEAR: f32 = 6.0;

/// How near a portal's middle a walk's end is for the walk to go to that portal, metres: within
/// its touch. A walk that only ends near a portal, or starts by one, keeps off it; one that starts
/// in its ring walks out of it first.
const PORTAL_TOUCH: f32 = 3.0;

/// The most portals one trip learns no walk reaches before it gives up.
const MAX_UNWALKABLE: usize = 4;

/// What a journey fails with when its walk has no route and a door on the way would not open.
const DOOR_SHUT: &str = "door_shut";
/// What a journey fails with when creatures stand on every way its walk found.
const BLOCKED: &str = "blocked";

/// What the walk does at a closed door its route passes through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AtDoor {
    /// It stands open: on through it.
    Through,
    /// Use it, or use it again.
    Use,
    /// Wait for the use to take.
    Wait,
    /// The server answered a use as locked: round it.
    Locked,
    /// Used [`DOOR_TRIES`] times and still shut, with no word that it is locked (busy, or
    /// something standing in it): round it for now.
    Blocked,
}

/// At a door: `open` when it stands open; `locked` when the server answered a use of it as
/// locked; `used` when it was last used (wall seconds) and how many times, each given `wait`
/// seconds; `wall` now.
fn at_door(open: bool, locked: bool, used: Option<(f64, u32)>, wait: f64, wall: f64) -> AtDoor {
    if open {
        return AtDoor::Through;
    }
    if locked {
        return AtDoor::Locked;
    }
    match used {
        None => AtDoor::Use,
        Some((since, _)) if wall - since <= wait => AtDoor::Wait,
        Some((_, tries)) if tries < DOOR_TRIES => AtDoor::Use,
        Some(_) => AtDoor::Blocked,
    }
}

/// The step of the leg being carried out.
#[derive(Debug, Clone)]
enum Step {
    /// Waiting for the journey to be planned (job `job`); `reason` why it is planned, when it
    /// replaces one that failed.
    Planning { job: u64, reason: Option<String> },
    /// Walking toward `target`; `last` when the walk ends there rather than at a window's edge.
    Walk { target: Position, last: bool },
    /// Walking to the portal of the current leg.
    Approach { portal: Position },
    /// Getting ready to recall: taking up a caster and going into the magic stance to cast it, or
    /// going to peace to use `item`.
    Ready {
        recall: Recall,
        item: Option<ObjectId>,
        since: f64,
        wielded: bool,
        toggled: bool,
    },
    /// Waiting for a teleport to land.
    Wait { what: Awaited, watch: TeleportWatch },
    /// Waiting for the player's answer to whether the journey may hand a token back (and so
    /// leave for good).
    Ask,
    /// At a hand-back: walking to the person, then taking the token and giving it back.
    HandBack {
        hand_back: HandBack,
        tries: HandBackTries,
    },
    /// At a ledge: walking at it since `since` (wall seconds), hopping off it (`hops` so far),
    /// then, once `off`, falling until the body stops coming down (`still` steps at `last_z`).
    Drop {
        drop: pyreal_navigation::DropLink,
        since: f64,
        hops: u32,
        off: bool,
        last_z: f32,
        still: u32,
    },
}

/// How a hand-back stands: when the person was last used for the token and how often, when the
/// token came, and when it was last given back and how often.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct HandBackTries {
    used: Option<(f64, u32)>,
    held_since: Option<f64>,
    gave: Option<(f64, u32)>,
}

/// What a hand-back does at its person this step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HandBackMove {
    /// Nothing yet: the token is still to come, or the person still talking.
    Wait,
    /// Use the person, for the token (the `n`th use).
    Use(u32),
    /// Give the token back (the `n`th give).
    Give(ObjectId, u32),
    /// Given back and gone from the pack: the person took it.
    Taken,
    /// No token came in this many uses.
    NoToken(u32),
    /// The person did not take it back in this many gives.
    NotTaken(u32),
}

impl HandBackTries {
    /// Whether anything has been done at the person yet.
    const fn begun(&self) -> bool {
        self.used.is_some() || self.gave.is_some()
    }

    /// The move to make now (wall seconds `now`), the character holding `token` (or no token),
    /// the tries kept for the next step.
    fn next(&mut self, token: Option<ObjectId>, now: f64) -> HandBackMove {
        if let Some(token) = token {
            let since = *self.held_since.get_or_insert(now);
            let due = self.gave.is_none_or(|(at, _)| now - at >= GIVE_WAIT);
            if now - since < TOKEN_SETTLE || !due {
                return HandBackMove::Wait;
            }
            let n = self.gave.map_or(1, |(_, n)| n + 1);
            if n > GIVES {
                return HandBackMove::NotTaken(GIVES);
            }
            self.gave = Some((now, n));
            return HandBackMove::Give(token, n);
        }
        if self.gave.is_some() {
            return HandBackMove::Taken;
        }
        match self.used {
            Some((since, _)) if now - since < TOKEN_WAIT => HandBackMove::Wait,
            Some((_, n)) if n >= TOKEN_USES => HandBackMove::NoToken(n),
            _ => {
                let n = self.used.map_or(1, |(_, n)| n + 1);
                self.used = Some((now, n));
                HandBackMove::Use(n)
            }
        }
    }
}

/// What a teleport being waited for came from.
#[derive(Debug, Clone)]
enum Awaited {
    Portal(PortalSighting),
    Recall(Recall, Way),
    /// A known portal the character walked into on the way, before reaching the leg that uses
    /// it.
    WalkedInto(PortalSighting),
    /// Something else took the character away (the server, or a portal the store does not
    /// know).
    Elsewhere,
    /// The person a token was handed back to, sending the character on.
    HandBack(String),
}

/// A recall, and whether by a gem that sends at once: a hub's gem and its command fail apart.
type Way = (Recall, bool);

/// The way `recall` goes, by `item` when that is given.
const fn way(recall: Recall, item: Option<ObjectId>) -> Way {
    (
        recall,
        item.is_some() && !matches!(recall, Recall::Spell(_)),
    )
}

/// What a trip is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Purpose {
    /// Going to the goal.
    Go,
    /// Learning the recalls not yet known.
    LearnRecalls,
}

/// A walking route as planned: the route and whether it goes the whole way, or why there is none.
type Walked = Result<(NavPath, bool), NoPath>;

/// A journey in progress.
#[derive(Debug)]
struct Trip {
    id: u64,
    purpose: Purpose,
    target: TravelTarget,
    goal: Option<Position>,
    /// How near the goal the last walk ends where no walk gets to it: an object's use range;
    /// `None` to go to the goal itself.
    reach: Option<f32>,
    allow: TravelAllow,
    journey: Option<Journey>,
    /// The legs as shown, the first walk's doors among them.
    view: Vec<TravelLeg>,
    leg: usize,
    step: Option<Step>,
    follower: Option<Follower>,
    /// The door being opened: when it was last used (wall seconds) and how many times.
    door: Option<(ObjectId, f64, u32)>,
    /// Doors planned round on this trip: those the server said are locked, and those that did not
    /// open after [`DOOR_TRIES`] uses (something in the way, or slow), which are tried again once
    /// when no other way remains.
    locked: BTreeSet<u32>,
    /// Doors whose use the server answered as locked (`OpenFailDueToLock`).
    lock_answers: BTreeSet<u32>,
    /// Doors that have had their second go: if they stay shut, the journey has no way through them.
    tried_again: BTreeSet<u32>,
    /// Its owner may unlock a door, the locked door the walk stands at for it, since when (wall
    /// seconds), and those that would not unlock.
    unlocks: bool,
    at_locked: Option<(ObjectId, f64)>,
    unlock_failed: BTreeSet<u32>,
    /// Whether the journey was planned again because only a drop led on from a walk: once the
    /// walk's places are built, its floors no walk joins are told apart.
    drop_replanned: bool,
    /// How the trip stands with the server's delay between two portals.
    cooldown: Cooldown,
    /// Recalls that did not land on this trip: not offered again.
    disabled: BTreeSet<Way>,
    /// Where portals stand that no walk reaches from the land the trip walked on (a portal on a
    /// plateau only other portals lead to, say): planned round on this trip.
    unwalkable: Vec<Position>,
    /// Something solid appeared near the route since it was planned.
    route_dirty: Option<String>,
    /// The creatures the walk turned away from, where each was last seen: they are planned round
    /// from any distance, so that the way one stands on doesn't look free again once the body
    /// has gone far enough for another.
    turned_from: BTreeMap<u32, WorldObstacle>,
    /// The creatures that stopped the body, and where each stood, the last one's id last: while
    /// one stands there no walk goes through it.
    stopped_by: Vec<(ObjectId, String, Vec3)>,
    stats: TripStats,
    started: f64,
    started_wall: f64,
    last: Option<Position>,
    /// The stance to go back to after a cast landed.
    leave_stance: bool,
    /// Casts of the recall being waited for.
    casts: u32,
    /// The player said yes to handing a token back on this trip.
    confirmed: bool,
    /// The route the walk waits for: the job, and where it was asked toward.
    walking: Option<(u64, Position)>,
    /// The places a stopped walk took out were put back for this walk: no route even so.
    unblocked: bool,
    /// The route on from the end of the one being followed, which ends at a window's edge,
    /// asked for before the body gets there: the job, and its answer once it has come.
    ahead: Option<(u64, Option<Walked>)>,
    /// The places to go on to, in turn, once at the goal ([`TravelRequest::Through`]).
    then: std::collections::VecDeque<Position>,
    /// Where the walk stopped getting closer on this trip, and how many times at each.
    snags: Vec<(Position, u32)>,
    /// A side-step or a back-out under way: until when (game seconds).
    escape: Option<f64>,
    /// A journey that ends when stuck: where the body was at the last look, and when the next
    /// look is due (game seconds).
    watch: Option<(Position, f64)>,
}

/// How a trip stands with the server's delay between two portals ([`Travel::portal_from`]).
#[derive(Debug, Clone, Copy, Default)]
struct Cooldown {
    /// The body stands at a portal until it may be used.
    held: bool,
    /// The portal being waited for was refused for the delay, and is used again after it.
    retry: bool,
    /// How many times it was refused so.
    refused: u32,
}

/// How many times a journey is planned again before it gives up.
const MAX_REPLANS: u32 = 8;
/// How near an earlier stop on a trip a walk's stop counts as the same spot, metres.
const SNAG_NEAR: f32 = 5.0;
/// Game seconds a side-step or a back-out runs.
const BURST_SECS: f64 = 1.5;
/// How far a side-step or a back-out is judged against the portals, metres.
const BURST_LENGTH: f32 = 4.0;
/// The side-steps and the back-out of a walk stopped at one spot, after its jump: degrees off
/// the heading to where it was going.
const BURSTS: [f32; 3] = [75.0, -75.0, 165.0];
/// The headings tried when a step's own runs at a portal, in order.
const BURST_FALLBACKS: [f32; 12] = [
    75.0, -75.0, 165.0, -165.0, 120.0, -120.0, 40.0, -40.0, 100.0, -100.0, 20.0, -20.0,
];
/// How near a portal's middle a side-step or a back-out may come, metres.
const PORTAL_KEEP_OUT: f32 = 3.5;
/// A creature farther than this from the body is not planned round: it will have moved.
const CREATURE_REACH: f32 = 20.0;
/// How near a creature stands to the body, across, when it is taken to have stopped it.
const STOPPED_REACH: f32 = 3.0;
/// How far a creature that stopped the body moves before the way it stood on is tried again.
const STOPPED_MOVED: f32 = 1.0;
/// A creature moving faster than this (metres per second of game time) is not planned round.
const CREATURE_SLOW: f32 = 1.5;
/// How near the way ahead a new obstacle has to come, metres, for the walk to be planned again
/// round it: a body's width and a little more.
const IN_THE_WAY: f32 = 1.0;
/// How near the way ahead a creature stands to be in it.
const IN_THE_WAY_CREATURE: f32 = 2.0;
/// Wall seconds a portal has to land before it counts as refused.
pub const PORTAL_WAIT: f64 = 15.0;
/// Wall seconds a person has to send the character on once talked to: the longest speech before
/// it is 25.5.
pub const SENDER_WAIT: f64 = 30.0;
/// How far from its listed place a person who sends the character on may stand, metres.
pub const SENDER_STANDS: f32 = 8.0;
/// How far from where a person is known to send a landing may be and still be theirs, metres.
const SENDER_LANDING: f32 = 50.0;
/// How near a person's known exit is a landing there, metres: some send only a few steps away.
const SENDER_EXIT: f32 = 2.0;
/// Wall seconds a recall has to land: its animation plays out before the trip, a lifestone
/// recall's for longer than a portal's whole trip takes.
pub const RECALL_WAIT: f64 = 40.0;
/// Wall seconds to take up a caster and go into the magic stance.
const READY_WAIT: f64 = 12.0;
/// Wall seconds in the magic stance before casting: the stance's own motion plays out first.
const STANCE_SETTLE: f64 = 1.5;
/// A portal is used from this close.
const PORTAL_REACH: f32 = 3.0;
/// An object whose own place a body cannot walk to (a shopkeeper behind a counter, someone in a
/// booth with a window to the street), and whose use radius is not known, is walked to within this
/// of it: inside the distance most objects are used from.
pub const OBJECT_REACH: f32 = 3.0;
/// How far inside an object's use range a walk to it ends, meters: a body stops within a third of
/// a meter of where it was walked to, and the server's last word of where it stood may lag.
pub const USE_MARGIN: f32 = 0.5;

/// How far from an object's middle a walk to use it ends: within its use radius, which a use
/// measures between the two bodies' cylinders (`object_radius` and `body_radius` across), less
/// [`USE_MARGIN`], and at least that margin; [`OBJECT_REACH`] when its use radius is not known.
#[must_use]
pub fn use_reach(use_radius: Option<f32>, object_radius: f32, body_radius: f32) -> f32 {
    use_radius.map_or(OBJECT_REACH, |u| {
        (u.max(0.0) + object_radius.max(0.0) + body_radius.max(0.0) - USE_MARGIN).max(USE_MARGIN)
    })
}
/// The spell that sends a character to where the last portal it used sent it.
pub const PORTAL_RECALL: u32 = 2645;
/// The server's word that a cast fizzled (`Communication_WeenieError` code).
pub const FIZZLED: u32 = 0x0402;
/// The server's word that a portal was used too soon after the last teleport.
pub const TELEPORTED_TOO_RECENTLY: u32 = 0x04A7;
/// Wall seconds after a portal's landing, or after a refusal as too soon, that the next one is
/// used: the server counts 3.5 from the end of portal space, has to hear of the landing first,
/// and says such a refusal at most once in 3.5.
const PORTAL_COOLDOWN: f64 = 3.75;
/// Refusals of one portal as too soon after a teleport before the journey ends.
const TOO_SOON_MOST: u32 = 4;
/// The server's answers to a portal's use that are that portal's own refusal (`WeenieError`
/// codes): player killer status, expansion, quest, advocate, players, level too low or too high.
pub const PORTAL_REFUSALS: [u32; 9] = [
    0x045C, 0x045D, 0x0466, 0x0474, 0x04A8, 0x04AA, 0x04AB, 0x04AC, 0x04F3,
];
/// Wall seconds a portal used outside a journey has to take the character into portal space: a
/// route's use may be from afar, walked to first (the route's own wait for it).
pub const OUTSIDE_USE_WAIT: f64 = 60.0;

/// A portal used outside a journey (a plugin's route), watched for where it sends the character.
#[derive(Debug, Clone)]
struct OutsideUse {
    seen: PortalSeen,
    /// The character who used it, whose Portal Recall it sets.
    character: String,
    /// When it was used, wall seconds.
    since: f64,
    /// Portal space was entered since.
    in_space: bool,
}
/// How near the person of a hand-back the character stands before it uses them or gives back
/// the token, metres: the server walks it the last of the way.
const HAND_BACK_REACH: f32 = 4.0;
/// Wall seconds the person has to give the token after a use, before they are used again; and
/// the most uses.
const TOKEN_WAIT: f64 = 8.0;
const TOKEN_USES: u32 = 3;
/// Wall seconds the token is held before it is given back: the person is still talking as it
/// arrives, and takes nothing until they have done.
const TOKEN_SETTLE: f64 = 2.5;
/// Wall seconds a token given back has to leave the pack before it is given again; and the most
/// gives.
const GIVE_WAIT: f64 = 5.0;
const GIVES: u32 = 4;
/// Casts of one recall that may fizzle before it is given up.
const MAX_CASTS: u32 = 4;

/// Seconds since 1970 by the wall clock, for when knowledge was confirmed.
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The identity of `account`'s store on `world`: each account learns its own portals.
#[must_use]
pub fn account_world(world: &str, account: &str) -> String {
    if account.is_empty() {
        world.to_owned()
    } else {
        format!("{world}#{}", account.to_lowercase())
    }
}

/// A world identity as a file name.
#[must_use]
pub fn file_name(world: &str) -> String {
    world
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// The landblock of a cell.
fn block_of(cell: CellId) -> LandblockId {
    LandblockId(u16::try_from(cell.0 >> 16).unwrap_or(0))
}

/// Make the landblocks round `a` and `b` resident, so their buildings and cells are there to plan
/// over; a long way apart, only those round `a`.
pub fn preload(land: &DatLandSource, a: CellId, b: CellId) {
    for block in blocks_round(a, b) {
        land.load_block_cells_for_planning(block, block == block_of(a) || block == block_of(b));
    }
}

/// The landblocks round `a` and `b`, a landblock's margin round both; a long way apart, only
/// those round `a`.
#[must_use]
pub fn blocks_round(a: CellId, b: CellId) -> Vec<LandblockId> {
    let xy = |c: CellId| {
        let b = block_of(c).0;
        (i32::from(b >> 8), i32::from(b & 0xFF))
    };
    let ((ax, ay), (mut bx, mut by)) = (xy(a), xy(b));
    if (ax - bx).abs() > 6 || (ay - by).abs() > 6 {
        (bx, by) = (ax, ay);
    }
    let mut out = Vec::new();
    for x in ax.min(bx) - 1..=ax.max(bx) + 1 {
        for y in ay.min(by) - 1..=ay.max(by) + 1 {
            if let (Ok(x), Ok(y)) = (u16::try_from(x), u16::try_from(y)) {
                if x <= 0xFE && y <= 0xFE {
                    out.push(LandblockId((x << 8) | y));
                }
            }
        }
    }
    out
}

/// A cell's middle: an interior cell's frame origin, or a land cell's centre on the ground.
#[must_use]
pub fn middle(land: &DatLandSource, cell: CellId) -> Option<Position> {
    if cell.0 & 0xFFFF >= 0x0100 {
        let g = pyreal_physics::LandSource::env_cell(land, cell)?;
        return Some(Position::new(
            cell,
            Frame::new(g.frame.origin, Quat::IDENTITY),
        ));
    }
    let (cx, cy) = pyreal_physics::landdefs::cell_index_to_xy(u16::try_from(cell.0 & 0xFFFF).ok()?);
    let o = pyreal_physics::landdefs::land_cell_origin(
        i32::try_from(cx).ok()?,
        i32::try_from(cy).ok()?,
    );
    let z = land.ground_height(block_of(cell), o.x, o.y)?;
    Some(Position::new(
        cell,
        Frame::new(Vec3::new(o.x, o.y, z), Quat::IDENTITY),
    ))
}

/// A planner over `land`, its setups and outdoor placements read from `store` as needed.
///
/// # Errors
/// The region's data does not read.
pub fn planner(land: &Arc<DatLandSource>, store: &Arc<RetailDatStore>) -> Result<Planner, String> {
    let memo: Mutex<HashMap<u32, Option<Arc<SetupGeometry>>>> = Mutex::new(HashMap::new());
    let setup_store = Arc::clone(store);
    let setups: Setups = Box::new(move |id| {
        let Ok(mut m) = memo.lock() else { return None };
        m.entry(id.0)
            .or_insert_with(|| {
                pyreal_world_data::env_cells::static_geometry(
                    &setup_store,
                    id,
                    &mut pyreal_world_data::setup::SetupPartStats::default(),
                )
                .map(Arc::new)
            })
            .clone()
    });
    let region = pyreal_world_data::landblock::load_region(store).map_err(|e| e.to_string())?;
    let place_store = Arc::clone(store);
    let placed: Mutex<HashMap<u16, Vec<StaticPlacement>>> = Mutex::new(HashMap::new());
    let placements: Placements = Box::new(move |b: LandblockId| {
        let Ok(mut m) = placed.lock() else {
            return Vec::new();
        };
        m.entry(b.0)
            .or_insert_with(|| {
                crate::world_build::land_placements(&place_store, &region, b.0)
                    .into_iter()
                    .map(|s| StaticPlacement {
                        id: s.id,
                        frame: s.frame,
                        scale: s.scale,
                    })
                    .collect()
            })
            .clone()
    });
    Ok(NavWorld::new(
        LandNavSource {
            land: Arc::clone(land),
            setups,
            land_statics: placements,
        },
        NavConfig::default(),
    ))
}

/// The store file at `path`, as `parse` reads it: `None` when there is none, or it is empty, which
/// holds nothing to lose.
///
/// A write cut short by a crash could leave the file empty, or with its last line cut off: a last
/// line with no line break after it that does not read, even part way through a character, is
/// dropped and the whole lines before it are read.
///
/// # Errors
/// Why a file that is there does not read: as text, or as a store, anywhere but a cut-short last
/// line.
fn read_store_file<T, E: std::fmt::Display>(
    path: &Path,
    parse: impl Fn(&str) -> Result<T, E>,
) -> Result<Option<T>, String> {
    let bytes = match crate::platform::files::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        // A character cut off at the very end, which only a cut-short last line has.
        Err(e) if e.utf8_error().error_len().is_none() => {
            let whole = e.utf8_error().valid_up_to();
            String::from_utf8_lossy(&e.as_bytes()[..whole]).into_owned()
        }
        Err(e) => return Err(e.to_string()),
    };
    if text.trim().is_empty() {
        return Ok(None);
    }
    parse(&text)
        .or_else(|e| {
            let whole_lines = text
                .rfind('\n')
                .filter(|_| !text.ends_with('\n'))
                .map(|end| &text[..=end]);
            match whole_lines.map(&parse) {
                Some(Ok(store)) => {
                    tracing::warn!(
                        target: "travel",
                        "{}: its last line was cut short; read without it",
                        path.display()
                    );
                    Ok(store)
                }
                _ => Err(e),
            }
        })
        .map(Some)
        .map_err(|e| e.to_string())
}

/// The travel: one journey at a time, and this world's portal and recall knowledge.
pub struct Travel {
    files: StoreFiles,
    portals: PortalStore,
    /// The store files found there but not read, each said once: never written over.
    stores_left: BTreeSet<PathBuf>,
    /// Each body's cylinder radius, by setup and scale: `None` for one whose setup does not read.
    radii: HashMap<(u32, u32), Option<f32>>,
    /// What the server publishes, kept to merge into each world's store as it loads.
    published: Vec<pyreal_navigation::PortalEdge>,
    /// The hints file's edges, as read with the world's store.
    file_hints: Vec<pyreal_navigation::PortalEdge>,
    /// The world's kind of server, whose portal list says what each portal asks and is, and goes
    /// in as hints while the server publishes none ([`pyreal_navigation::portal_list`]); `None`
    /// for none.
    server: Option<pyreal_navigation::PortalWorld>,
    /// The spells the server's places say send to a fixed place.
    published_sendings: Vec<pyreal_navigation::Sending>,
    /// The server's published places, as it published them, for plugins that read them.
    published_places: Option<pyreal_navigation::PlaceStore>,
    /// The recalls the player sets off, and the ties and lifestones that set their landings.
    recall_watch: recalls::RecallWatch,
    /// Where the character's spells lead, as last told.
    told_places: recalls::ToldPlaces,
    planning: Option<Planning>,
    /// The planning's next job number.
    jobs: u64,
    /// Walking routes asked for (`TravelRequest::Route`): the job, and the request it answers.
    routes_asked: BTreeMap<u64, u64>,
    /// Places asked about (`TravelRequest::Where`): the job, and the request and place it answers.
    wheres_asked: BTreeMap<u64, (u64, Position)>,
    /// Cells asked for (`TravelRequest::Cells`): the job, and the request it answers.
    cells_asked: BTreeMap<u64, u64>,
    /// Rooms asked for (`TravelRequest::Rooms`): the job, and the request it answers.
    rooms_asked: BTreeMap<u64, u64>,
    /// Dungeon patrols asked for (`TravelRequest::DungeonPatrol`), the same way.
    patrols_asked: BTreeMap<u64, u64>,
    /// Plans asked for (`TravelRequest::Plan`): the job, and the request it answers.
    plans_asked: BTreeMap<u64, u64>,
    /// The objects last handed to the planning: id, kind and where, to tell when they change.
    obstacles_sent: Vec<(u32, ObstacleKind, u32, [i32; 3])>,
    /// The cells a house's barrier keeps the character out of, in order.
    fences: Vec<CellId>,
    /// The fences last handed to the planning; `None` before any were.
    fences_sent: Option<Vec<CellId>>,
    /// Whether the planning was last told traps are walls; `None` before it was told.
    traps_sent: Option<bool>,
    /// The cells the server's list floors with lava or acid where the character is, and those
    /// last handed to the planning.
    pools: Vec<u32>,
    pools_sent: Option<Vec<u32>>,
    /// Where floors hurt the character this session, and how many the planning has been told.
    hazards: Vec<Position>,
    /// The hazards a walk on a dungeon's floor map keeps out of, and whether the planning has
    /// them.
    floor_hazards: Option<crate::planning::FloorHazards>,
    floor_hazards_sent: bool,
    hazards_sent: usize,
    /// The dungeon whose region was last built ahead of need.
    prepared: Option<u32>,
    character: CharacterState,
    stance: Stance,
    sighted: Vec<PortalSeen>,
    /// The people in sight who send the character on for a token handed back.
    hand_backs: Vec<HandBackSeen>,
    /// The player's answer to the travel's question, this step.
    answer: Option<bool>,
    /// The token of the hand-back under way, when the character holds it.
    token: Option<ObjectId>,
    requests: Vec<TravelRequest>,
    trip: Option<Trip>,
    /// A portal used outside a journey, until it sends the character or the wait runs out.
    outside_use: Option<OutsideUse>,
    /// Wall seconds from which the server takes the next portal's use, a journey's or not.
    portal_from: f64,
    /// Portals left out of every plan ([`TravelRequest::LeavePortalOut`]), each until when (wall
    /// seconds).
    left_out: Vec<(Position, f64)>,
    /// Recalls left out of every plan ([`TravelRequest::LeaveRecallOut`]), each with whether by an
    /// item and until when.
    recalls_out: Vec<(Way, f64)>,
    /// Which copy of the world the character is in.
    copies: copies::CopyWatch,
    /// The doors the server answered as locked, and when (wall seconds): another journey does not
    /// use them again to hear it, until they are seen open or unlocked, or for [`DOOR_REMEMBERED`].
    locked_doors: BTreeMap<u32, f64>,
    /// The doors in sight that open by talking to someone in sight, and who.
    door_openers: BTreeMap<u32, ObjectId>,
    events: Vec<TravelEvent>,
    /// Plan round creatures standing or ambling near the route.
    pub creatures: bool,
    /// Whether each frame waits for the plans asked for to be answered: for a client stepped
    /// faster than the clock (a test's driver), whose journeys would otherwise outrun their
    /// plans. Off, as a player's client runs, a plan arrives some frames later and the frame
    /// never waits for it.
    pub wait_for_plans: bool,
    forward: bool,
    turning: Option<bool>,
    /// Whether the walk key is held: a drop is stepped off at a walk.
    walk_held: bool,
    /// The thing the journey itself last used or gave to.
    pub used: Option<ObjectId>,
    /// When the server's walk to something else was last seen under way (wall seconds).
    gave_way: Option<f64>,
    /// Where the server's walk to something else last had the body moving, and the seconds it has
    /// stood there since.
    server_walk: Option<(Position, f64)>,
    /// When the character was first seen in the magic stance, while getting ready to cast.
    magic_since: Option<f64>,
    obstacles: Vec<WorldObstacle>,
    /// Every creature seen this frame, for the log.
    creatures_seen: Vec<(String, Vec3)>,
    /// Where each creature was, and when, to tell standing from running.
    creature_track: HashMap<u32, (Vec3, f64, f32)>,
    now: f64,
    wall: f64,
    wall_before: f64,
}

impl std::fmt::Debug for Travel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Travel")
            .field("files", &self.files)
            .field("world", &self.portals.world)
            .field("trip", &self.trip.as_ref().map(|t| t.id))
            .finish_non_exhaustive()
    }
}

impl Travel {
    /// A travel keeping its store in `files`.
    #[must_use]
    pub fn new(files: StoreFiles) -> Self {
        Self {
            files,
            portals: PortalStore::default(),
            stores_left: BTreeSet::new(),
            radii: HashMap::new(),
            published: Vec::new(),
            file_hints: Vec::new(),
            server: None,
            published_sendings: Vec::new(),
            published_places: None,
            recall_watch: recalls::RecallWatch::default(),
            told_places: recalls::ToldPlaces::default(),
            planning: None,
            jobs: 0,
            routes_asked: BTreeMap::new(),
            wheres_asked: BTreeMap::new(),
            cells_asked: BTreeMap::new(),
            rooms_asked: BTreeMap::new(),
            patrols_asked: BTreeMap::new(),
            plans_asked: BTreeMap::new(),
            obstacles_sent: Vec::new(),
            fences: Vec::new(),
            fences_sent: None,
            traps_sent: None,
            pools: Vec::new(),
            pools_sent: None,
            hazards: Vec::new(),
            floor_hazards: None,
            floor_hazards_sent: false,
            hazards_sent: 0,
            prepared: None,
            character: CharacterState::default(),
            stance: Stance::default(),
            sighted: Vec::new(),
            hand_backs: Vec::new(),
            answer: None,
            token: None,
            requests: Vec::new(),
            trip: None,
            outside_use: None,
            portal_from: 0.0,
            left_out: Vec::new(),
            recalls_out: Vec::new(),
            copies: copies::CopyWatch::default(),
            locked_doors: BTreeMap::new(),
            door_openers: BTreeMap::new(),
            events: Vec::new(),
            creatures: true,
            wait_for_plans: false,
            forward: false,
            turning: None,
            walk_held: false,
            used: None,
            gave_way: None,
            server_walk: None,
            magic_since: None,
            obstacles: Vec::new(),
            creatures_seen: Vec::new(),
            creature_track: HashMap::new(),
            now: 0.0,
            wall: 0.0,
            wall_before: 0.0,
        }
    }

    /// This world's portal and recall knowledge.
    #[must_use]
    pub const fn store(&self) -> &PortalStore {
        &self.portals
    }

    /// The session ended: its journey, requests and sightings go; the world's knowledge stays.
    pub fn end_session(&mut self) {
        self.requests.clear();
        self.trip = None;
        self.outside_use = None;
        self.recall_watch = recalls::RecallWatch::default();
        self.recalls_out.clear();
        self.copies = copies::CopyWatch::default();
        self.told_places = recalls::ToldPlaces::default();
        self.portal_from = 0.0;
        self.locked_doors.clear();
        self.door_openers.clear();
        self.sighted.clear();
        self.hand_backs.clear();
        self.answer = None;
        self.token = None;
        self.forward = false;
        self.turning = None;
        self.magic_since = None;
        self.obstacles.clear();
        self.creatures_seen.clear();
        self.creature_track.clear();
    }

    /// Ask for something; it is taken up at the next step.
    pub fn request(&mut self, r: TravelRequest) {
        self.requests.push(r);
    }

    /// The requests not yet taken up, for the tests.
    #[cfg(test)]
    pub(crate) fn asked(&self) -> &[TravelRequest] {
        &self.requests
    }

    /// Whether a journey is under way.
    #[must_use]
    pub const fn busy(&self) -> bool {
        self.trip.is_some()
    }

    /// Whether the travel has anything to do this frame: a journey under way, a request to take
    /// up, or a plan still to be answered. With nothing, the frame need gather nothing for it.
    #[must_use]
    pub fn wanted(&self) -> bool {
        self.trip.is_some()
            || !self.requests.is_empty()
            || self.planning.as_ref().is_some_and(Planning::waiting)
    }

    /// A frame with nothing else to do, the body at `at`: once the travel has planned at all,
    /// the region of a dungeon the body enters is built, ahead of any need for it.
    pub fn idle(&mut self, at: Option<&Position>) {
        let (Some(p), Some(planning)) = (at, self.planning.as_mut()) else {
            return;
        };
        if p.cell.0 & 0xFFFF < 0x0100 {
            return;
        }
        let dungeon = p.cell.0 >> 16;
        if self.prepared != Some(dungeon) {
            self.prepared = Some(dungeon);
            planning.ask(Job::Prepare(*p));
        }
        // Where the planning shares the frame's thread, this is its slice; a search for rooms
        // or a patrol answered meanwhile is kept.
        let answers = planning.answers();
        for a in answers {
            match a {
                Answer::Rooms { id, rooms, ms } => self.rooms_answered(id, rooms, ms),
                Answer::DungeonPatrol { id, outcome, ms } => {
                    self.patrol_answered(id, outcome, ms);
                }
                _ => {}
            }
        }
    }

    /// The planning's next job number.
    fn job(&mut self) -> u64 {
        self.jobs += 1;
        self.jobs
    }

    /// Keep `world`'s portal and recall knowledge loaded (read when the world changes), for a
    /// frame with nothing else to do.
    pub fn note_world(&mut self, world: &str) {
        self.load_store(world);
    }

    /// A portal used outside a journey (a plugin's use, such as a route's portal point) by
    /// `character` at `wall`: where it sends the character is learned as a journey's use is. A
    /// journey learns its own.
    pub fn portal_used(&mut self, seen: PortalSeen, character: &str, wall: f64) {
        if self.trip.is_some() {
            return;
        }
        // The route uses a portal again until its use goes out: the first use's wait stands.
        if self
            .outside_use
            .as_ref()
            .is_some_and(|u| u.seen.id == seen.id && !u.in_space)
        {
            return;
        }
        tracing::info!(
            target: "travel",
            "watching portal {:?} {:08X}, used outside a journey",
            seen.sighting.name,
            seen.id.0
        );
        self.outside_use = Some(OutsideUse {
            seen,
            character: character.to_owned(),
            since: wall,
            in_space: false,
        });
    }

    /// The server refused a use with a portal's own refusal (`reason`, one of
    /// [`PORTAL_REFUSALS`]): the portal used outside a journey, while it has not sent the
    /// character, is learned refused.
    pub fn portal_refused(&mut self, reason: &str) {
        let Some(u) = self.outside_use.take_if(|u| !u.in_space) else {
            return;
        };
        tracing::warn!(
            target: "travel",
            "portal {:?} refused the character ({reason}); retired",
            u.seen.sighting.name
        );
        self.portals
            .learn_refusal(&u.seen.sighting, reason, unix_now());
        self.save_store();
    }

    /// A frame of watching the portal used outside a journey, the body at `at` and out of portal
    /// space when `idle`: out of portal space again, where it stands is learned as where the
    /// portal sends, and saved. With no portal space in [`OUTSIDE_USE_WAIT`] nothing is learned:
    /// the use may never have reached the portal.
    pub fn watch_outside_use(&mut self, at: Option<&Position>, idle: bool, wall: f64) {
        let Some(u) = self.outside_use.as_mut() else {
            return;
        };
        if !idle {
            u.in_space = true;
            return;
        }
        if !u.in_space {
            let wait = if u.seen.sender {
                SENDER_WAIT
            } else {
                OUTSIDE_USE_WAIT
            };
            if wall - u.since > wait {
                tracing::info!(
                    target: "travel",
                    "portal {:?} sent the character nowhere in {wait:.0} s; nothing learned",
                    u.seen.sighting.name
                );
                self.outside_use = None;
            }
            return;
        }
        let Some(p) = at.copied() else {
            return;
        };
        self.portal_from = wall + PORTAL_COOLDOWN;
        let Some(u) = self.outside_use.take() else {
            return;
        };
        if global_distance(&p, &u.seen.sighting.position) <= TeleportWatch::MOVED {
            return;
        }
        // Someone who only talked, and a portal or a recall used since: not their doing.
        if u.seen.sender && !self.sends_near(&u.seen.sighting, &p) {
            return;
        }
        tracing::info!(
            target: "travel",
            "portal {:?} sent the character to {:08X} {:?}; learned",
            u.seen.sighting.name,
            p.cell.0,
            p.frame.origin
        );
        let t = unix_now();
        self.portals.learn_use(&u.seen.sighting, &p, t);
        self.landed_by(copies::By::Portal(u.seen.sighting.clone()));
        // Portal Recall sends a character to where the last portal it used sent it.
        self.learn_last_portal(&u.character, &u.seen.sighting, u.seen.no_recall, &p);
        self.save_store();
    }

    /// Whether the person `s` is known to send a character near `at`.
    fn sends_near(&self, s: &PortalSighting, at: &Position) -> bool {
        self.portals
            .portals()
            .iter()
            .filter(|e| e.same_portal(s.wcid, &s.position))
            .filter_map(|e| e.to)
            .any(|to| global_distance(&to, at) < SENDER_LANDING)
    }

    /// Whether the person `s`, talked to from `before`, has set the character down at `at`, their
    /// known exit.
    fn at_exit_of(&self, s: &PortalSighting, before: &Position, at: &Position) -> bool {
        self.portals
            .portals()
            .iter()
            .filter(|e| e.is_sender() && e.same_portal(s.wcid, &s.position))
            .filter_map(|e| e.to)
            .any(|to| {
                global_distance(&to, at) < SENDER_EXIT && global_distance(&to, before) > SENDER_EXIT
            })
    }

    /// The events since the last take.
    pub fn take_events(&mut self) -> Vec<TravelEvent> {
        std::mem::take(&mut self.events)
    }

    /// The journey in progress, for display.
    #[must_use]
    pub fn view(&self) -> Option<TripView> {
        let t = self.trip.as_ref()?;
        let goal = t.goal?;
        let mut route = Vec::new();
        if let Some(f) = t.follower.as_ref() {
            let next = f.next_waypoint();
            route.extend(f.path().waypoints.iter().skip(next).map(|w| w.position));
        }
        if let Some(Step::Approach { portal }) = &t.step {
            if route.is_empty() {
                route.push(*portal);
            }
        }
        // Where the leg being carried out goes: a walk's end, the portal, a recall's landing.
        let target = t
            .journey
            .as_ref()
            .and_then(|j| j.legs.get(t.leg))
            .map(|l| match l {
                Leg::Walk { to } => *to,
                Leg::Portal { edge } => edge.from,
                Leg::Teleport { teleport } => teleport.to,
                Leg::HandBack { hand_back } => hand_back.at,
                Leg::Drop { drop } => drop.stand,
            });
        // The way still to walk, for display only: from the corner passed last, on through each
        // walk, to where the route next leaves the ground; along the walk followed, in short steps.
        let mut way = t.follower.as_ref().map_or_else(Vec::new, |f| {
            let behind = f.next_waypoint().saturating_sub(1);
            in_short_steps(f.path().waypoints.iter().skip(behind).map(|w| w.position))
        });
        if let Some(Step::Approach { portal }) = &t.step {
            if way.is_empty() {
                way.push(*portal);
            }
        }
        if let Some(j) = t.journey.as_ref() {
            for l in j.legs.iter().skip(t.leg) {
                match l {
                    Leg::Walk { to } => way.push(*to),
                    Leg::Portal { edge } => {
                        way.push(edge.from);
                        break;
                    }
                    _ => break,
                }
            }
        }
        let mut shown = t.leg;
        if let Some(j) = t.journey.as_ref() {
            route.extend(j.legs.iter().skip(t.leg).filter_map(|l| match l {
                Leg::Walk { to } => Some(*to),
                Leg::Portal { edge } => edge.to,
                Leg::Teleport { teleport } => Some(teleport.to),
                Leg::HandBack { hand_back } => Some(hand_back.to),
                Leg::Drop { drop } => Some(drop.land),
            }));
            // The shown legs split the first walk at its doors: past it, the index moves on by as
            // many legs as that split added.
            if t.leg > 0 {
                shown += t.view.len().saturating_sub(j.legs.len());
            }
        }
        Some(TripView {
            id: t.id,
            legs: t.view.clone(),
            leg: shown,
            target,
            route,
            way,
            goal,
            locked_door: t.at_locked.map(|(d, _)| d),
        })
    }

    /// The planning, started over `land` the first time it is needed: false when the world's
    /// data does not read.
    fn planning(&mut self, land: &Arc<DatLandSource>, store: &Arc<RetailDatStore>) -> bool {
        if self.planning.is_none() {
            match Planning::new(land, store) {
                Ok(p) => {
                    self.planning = Some(p);
                    // The objects already known (the doors, the creatures near): the first plan
                    // goes round them as any later one does.
                    self.obstacles_sent.clear();
                    self.send_obstacles();
                    self.fences_sent = None;
                    self.send_fences();
                    self.traps_sent = None;
                    self.pools_sent = None;
                    self.send_pools();
                    self.hazards_sent = 0;
                    self.floor_hazards_sent = false;
                    self.send_hazards();
                }
                Err(e) => {
                    tracing::warn!(target: "travel", "no planner: {e}");
                    return false;
                }
            }
        }
        true
    }

    /// Whether the walk keeps off `o`: anything but a portal, and every portal but one the
    /// journey takes (within [`PORTAL_KEPT_NEAR`] of where its leg has it) or one a walk of the
    /// journey ends at (within [`PORTAL_TOUCH`]). One the body stands by is kept off too: the walk
    /// starts by walking out of its ring.
    fn kept_off(&self, o: &WorldObstacle) -> bool {
        if o.obstacle.kind != ObstacleKind::Portal {
            return true;
        }
        let q = global(&o.obstacle.position);
        let within = |p: &Position, r: f32| {
            let g = global(p);
            hypotf(g.x - q.x, g.y - q.y) < r && (g.z - q.z).abs() < 3.0
        };
        let near = |p: &Position| within(p, PORTAL_KEPT_NEAR);
        let Some(t) = self.trip.as_ref() else {
            return true;
        };
        let approach = match &t.step {
            Some(Step::Approach { portal }) => Some(*portal),
            _ => None,
        };
        let taken = t
            .journey
            .iter()
            .flat_map(|j| &j.legs)
            .filter_map(|l| match l {
                Leg::Portal { edge } => Some(edge.from),
                _ => None,
            });
        let ends_at = t
            .walking
            .map(|(_, to)| to)
            .into_iter()
            .chain(t.goal)
            .any(|p| within(&p, PORTAL_TOUCH));
        !ends_at && !approach.into_iter().chain(taken).any(|p| near(&p))
    }

    /// Hand the planning the objects in the world, when they have changed since it was last
    /// handed them.
    fn send_obstacles(&mut self) {
        let kept: Vec<Obstacle> = self
            .obstacles
            .iter()
            .filter(|o| self.kept_off(o))
            .map(|o| {
                let mut o = o.obstacle.clone();
                let stops = |t: &Trip| t.stopped_by.iter().any(|(id, ..)| *id == o.id);
                if o.kind == ObstacleKind::Creature && self.trip.as_ref().is_some_and(stops) {
                    o.kind = ObstacleKind::Solid;
                }
                o
            })
            .collect();
        let Some(planning) = self.planning.as_mut() else {
            return;
        };
        let now: Vec<(u32, ObstacleKind, u32, [i32; 3])> = kept
            .iter()
            .map(|o| {
                let v = o.position.frame.origin;
                (
                    o.id.0,
                    o.kind,
                    o.position.cell.0,
                    [to_i32(v.x * 4.0), to_i32(v.y * 4.0), to_i32(v.z * 4.0)],
                )
            })
            .collect();
        if now == self.obstacles_sent {
            return;
        }
        self.obstacles_sent = now;
        planning.ask(Job::Obstacles(kept));
    }

    fn store_path(&self, name: &str) -> Option<PathBuf> {
        Some(
            self.files
                .dir
                .as_ref()?
                .join(format!("{}{name}.tsv", self.files.prefix)),
        )
    }

    /// Read `world`'s store and the hints, when the world changed.
    fn load_store(&mut self, world: &str) {
        if self.portals.world == world {
            return;
        }
        self.portals = PortalStore::new(world);
        if let Some(path) = self.store_path(&file_name(world)) {
            match read_store_file(&path, PortalStore::from_text) {
                Ok(Some(s)) => {
                    self.portals = s;
                    self.portals.world = world.to_owned();
                }
                Ok(None) => self.begin_from_shared(world),
                Err(e) => self.leave_store(&path, &e),
            }
        }
        self.file_hints.clear();
        if let Some(path) = self.store_path("hints") {
            if let Ok(text) = crate::platform::files::read_to_string(&path) {
                match PortalStore::from_text(&text) {
                    Ok(h) => self.file_hints = h.portals().to_vec(),
                    Err(e) => tracing::warn!(target: "travel", "hints: {e}"),
                }
            }
        }
        self.portals.merge(self.published.iter().cloned());
        self.reseat_hints();
        let learned = self
            .portals
            .portals()
            .iter()
            .filter(|e| e.source == EdgeSource::Learned)
            .count();
        tracing::info!(
            target: "travel",
            "portal store for {world:?}: {} portal edges ({learned} learned), {} recalls",
            self.portals.portals().len(),
            self.portals.recalls().len()
        );
    }

    /// An account's store with no file yet begins from the world's shared one of earlier clients:
    /// its recalls and the portals learned there, less those retired, as a refusal may have been
    /// another account's.
    fn begin_from_shared(&mut self, world: &str) {
        let Some((shared, _)) = world.rsplit_once('#') else {
            return;
        };
        let Some(path) = self.store_path(&file_name(shared)) else {
            return;
        };
        if let Ok(Some(s)) = read_store_file(&path, PortalStore::from_text) {
            let mut kept = s.without(EdgeSource::Hint).without(EdgeSource::Published);
            kept.world = world.to_owned();
            kept.retain(|e| e.retired.is_none());
            self.portals = kept;
        }
    }

    /// Take in the portal table the server publishes (the store's text form, its edges of
    /// source `published`): merged now, and into each world's store as it loads.
    ///
    /// # Errors
    /// The text is not a store.
    pub fn set_published(&mut self, text: &str) -> Result<usize, String> {
        let table = PortalStore::from_text(text).map_err(|e| e.to_string())?;
        self.published = table
            .portals()
            .iter()
            .filter(|e| e.source == EdgeSource::Published)
            .cloned()
            .collect();
        self.portals.merge(self.published.iter().cloned());
        self.reseat_hints();
        tracing::info!(
            target: "travel",
            "the server publishes {} portals",
            self.published.len()
        );
        Ok(self.published.len())
    }

    /// Forget the server's published portal table: the next world's server publishes its own.
    pub fn forget_published(&mut self) {
        self.published.clear();
        self.portals = self.portals.without(EdgeSource::Published);
        self.reseat_hints();
    }

    /// The world's kind of server (`None`: none known). Its portal list says what each portal
    /// asks and is, and is the hints while the server publishes no table.
    pub fn note_server(&mut self, server: Option<pyreal_navigation::PortalWorld>) {
        if self.server != server {
            self.server = server;
            self.reseat_hints();
        }
    }

    /// The store's hints made the hints file's, the server's portal list while it publishes none,
    /// and the people who send a character on; then what each edge does not say filled in from
    /// that list.
    fn reseat_hints(&mut self) {
        let list = self.server.map_or(&[][..], pyreal_navigation::portal_list);
        self.portals = self.portals.without(EdgeSource::Hint);
        self.portals.merge(self.file_hints.iter().cloned());
        if self.published.is_empty() {
            self.portals.merge(list.iter().cloned());
        }
        // No server's table tells of all of them.
        self.portals.merge(self.senders().iter().cloned());
        self.portals.fill_known(list);
    }

    /// The people of this kind of world who send a character on when talked to.
    fn senders(&self) -> &'static [pyreal_navigation::PortalEdge] {
        self.server.map_or(&[][..], pyreal_navigation::sender_list)
    }

    /// Those of [`Self::senders`] in the landblock `at` is in or one beside it.
    #[must_use]
    pub fn senders_near(&self, at: &Position) -> Vec<&'static pyreal_navigation::PortalEdge> {
        self.senders()
            .iter()
            .filter(|e| global_distance(&e.from, at) < 2.0 * 192.0)
            .collect()
    }

    /// Take in the places the server publishes (a place store's text): the spells they say send
    /// to a fixed place, of source `published`, are where a recall never used lands.
    ///
    /// # Errors
    /// The text is not a place store.
    pub fn set_published_places(&mut self, text: &str) -> Result<usize, String> {
        let table = pyreal_navigation::PlaceStore::from_text(text).map_err(|e| e.to_string())?;
        self.published_sendings = table
            .sendings()
            .iter()
            .filter(|x| x.source == EdgeSource::Published)
            .cloned()
            .collect();
        tracing::info!(
            target: "travel",
            "the server's places say where {} spells send",
            self.published_sendings.len()
        );
        self.published_places = Some(table);
        Ok(self.published_sendings.len())
    }

    /// The places the server published, while it has.
    #[must_use]
    pub fn published_places(&self) -> Option<&pyreal_navigation::PlaceStore> {
        self.published_places.as_ref()
    }

    /// Forget the server's published places: the next world's server publishes its own.
    pub fn forget_published_places(&mut self) {
        self.published_sendings.clear();
        self.published_places = None;
    }

    fn save_store(&mut self) {
        let Some(path) = self.store_path(&file_name(&self.portals.world)) else {
            return;
        };
        if self.portals.world.is_empty() {
            return;
        }
        // Another client on this world may have written the file since it was read: what it
        // learned is taken in, not written over. A write of the other's between this read and the
        // write below is still lost from the file, as no lock is taken on it; the other still
        // holds what it learned, and its next save writes it again.
        match read_store_file(&path, PortalStore::from_text) {
            Ok(Some(there)) => self.portals.take_in(&there),
            Ok(None) => {}
            Err(e) => return self.leave_store(&path, &e),
        }
        // Hints and the server's table stay out: the world's file holds what was learned.
        let text = self
            .portals
            .without(EdgeSource::Hint)
            .without(EdgeSource::Published)
            .to_text();
        if let Err(e) = crate::platform::files::write(&path, text) {
            tracing::warn!(target: "travel", "{}: {e}", path.display());
        }
    }

    /// Leave the store file at `path` as it is: it is there but does not read (`why`), a later
    /// client's or a damaged one, and writing would lose what it holds. What this session learns
    /// is kept in memory. Said once a file.
    fn leave_store(&mut self, path: &Path, why: &str) {
        if self.stores_left.insert(path.to_path_buf()) {
            tracing::warn!(
                target: "travel",
                "{}: {why}; left as it is, and what this session learns is kept in memory only",
                path.display()
            );
        }
    }

    /// The server answered a use of `door` as locked (the `OpenFailDueToLock` sound on it): the
    /// trip's walk plans round it.
    pub fn door_answered_locked(&mut self, door: ObjectId) {
        self.locked_doors.insert(door.0, self.wall);
        if let Some(t) = self.trip.as_mut() {
            t.lock_answers.insert(door.0);
        }
    }

    /// A key or a lockpick unlocked `door`: walks use it again.
    pub fn door_unlocked(&mut self, door: ObjectId) {
        self.locked_doors.remove(&door.0);
        if let Some(t) = self.trip.as_mut() {
            t.lock_answers.remove(&door.0);
            t.locked.remove(&door.0);
        }
    }

    /// The doors that open by talking to someone, each with the person. Replaces the last list.
    pub fn set_door_openers(&mut self, openers: BTreeMap<u32, ObjectId>) {
        self.door_openers = openers;
    }

    /// The objects the world holds now: doors with whether they stand open, other solid objects,
    /// and creatures. Replaces the last list. A creature is kept only while it stands or ambles
    /// within reach of the body at `at`.
    pub fn set_obstacles(&mut self, list: Vec<WorldObstacle>, at: Option<&Position>) {
        let now = self.now;
        let locked = self
            .trip
            .as_ref()
            .map(|t| t.locked.clone())
            .unwrap_or_default();
        let mut kept = Vec::with_capacity(list.len());
        self.creatures_seen.clear();
        let mut seen = BTreeMap::new();
        for mut o in list {
            if o.obstacle.kind == ObstacleKind::Door(DoorState::Open) {
                self.locked_doors.remove(&o.obstacle.id.0);
            }
            if locked.contains(&o.obstacle.id.0) {
                o.obstacle.kind = ObstacleKind::Door(DoorState::Locked);
            }
            if o.obstacle.kind == ObstacleKind::Creature {
                let g = global(&o.obstacle.position);
                self.creatures_seen.push((o.name.clone(), g));
                // Speed over the last half second or more of game time; unknown (fast) until the
                // creature has been seen that long.
                let (speed, entry) = match self.creature_track.get(&o.obstacle.id.0) {
                    Some(&(p, t, _)) if now - t >= 0.5 => {
                        #[allow(clippy::cast_possible_truncation)]
                        let dt = (now - t) as f32;
                        let v = hypotf(g.x - p.x, g.y - p.y) / dt;
                        (v, (g, now, v))
                    }
                    Some(&(p, t, v)) => (v, (p, t, v)),
                    None => (f32::MAX, (g, now, f32::MAX)),
                };
                seen.insert(o.obstacle.id.0, entry);
                let near = at.is_some_and(|a| {
                    let h = global(a);
                    hypotf(h.x - g.x, h.y - g.y) < CREATURE_REACH
                });
                // One the walk turned away from stays planned round, near or far, until it is seen
                // to run; one just come back into sight has no speed yet, and stands where it did.
                let turned = self.trip.as_mut().and_then(|t| {
                    let was = t.turned_from.get_mut(&o.obstacle.id.0)?;
                    let q = global(&was.obstacle.position);
                    let stays = speed <= CREATURE_SLOW
                        || (speed == f32::MAX
                            && hypotf(g.x - q.x, g.y - q.y) < IN_THE_WAY_CREATURE);
                    if stays {
                        was.clone_from(&o);
                    } else {
                        t.turned_from.remove(&o.obstacle.id.0);
                    }
                    Some(stays)
                });
                let keep = turned.unwrap_or(near && speed <= CREATURE_SLOW);
                if !self.creatures || !keep {
                    continue;
                }
            }
            kept.push(o);
        }
        self.keep_creatures_out_of_sight(&mut kept, at);
        self.creature_track = seen.into_iter().collect();
        // A new obstacle in the way of the route ahead, or a door that has closed on it, sends the
        // body round by a new route before it walks into it.
        let kept_off: Vec<bool> = kept.iter().map(|o| self.kept_off(o)).collect();
        if let Some(t) = self.trip.as_mut().filter(|t| t.route_dirty.is_none()) {
            if let Some(f) = t.follower.as_ref() {
                let next = f.next_waypoint().saturating_sub(1);
                let route: Vec<Vec3> = f
                    .path()
                    .legs
                    .iter()
                    .skip(next)
                    .flatten()
                    .map(global)
                    .collect();
                // The way the body walks on from the corner it passed last, corner to corner.
                let way: Vec<Position> = f
                    .path()
                    .waypoints
                    .iter()
                    .skip(next)
                    .map(|w| w.position)
                    .collect();
                for (o, off) in kept.iter().zip(&kept_off) {
                    let blocks = o.obstacle.kind != ObstacleKind::Door(DoorState::Open) && *off;
                    let known = self.obstacles.iter().any(|k| {
                        k.obstacle.id == o.obstacle.id && k.obstacle.kind == o.obstacle.kind
                    });
                    if !blocks || known {
                        continue;
                    }
                    // A creature by where it stands; anything else by its own shapes, wherever they
                    // reach.
                    let in_the_way = if o.obstacle.kind == ObstacleKind::Creature {
                        let q = global(&o.obstacle.position);
                        route.iter().any(|r| {
                            hypotf(r.x - q.x, r.y - q.y) < IN_THE_WAY_CREATURE
                                && (r.z - q.z).abs() < 3.0
                        })
                    } else {
                        o.obstacle.near_way(&way, IN_THE_WAY)
                    };
                    if in_the_way {
                        t.route_dirty = Some(format!("{} {:08X}", o.name, o.obstacle.id.0));
                        if t.allow.remembers_creatures && o.obstacle.kind == ObstacleKind::Creature
                        {
                            t.turned_from.insert(o.obstacle.id.0, o.clone());
                        }
                        break;
                    }
                }
            }
        }
        self.obstacles = kept;
        self.send_obstacles();
    }

    /// Add to `kept` the creatures the walk turned away from that are out of the client's sight,
    /// where they were last seen; one the body at `at` is near enough to see, and doesn't, is
    /// gone. A creature that stopped the body and has since moved or gone no longer closes its
    /// way.
    fn keep_creatures_out_of_sight(
        &mut self,
        kept: &mut Vec<WorldObstacle>,
        at: Option<&Position>,
    ) {
        let Some(t) = self.trip.as_mut() else { return };
        t.turned_from.retain(|id, o| {
            if kept.iter().any(|k| k.obstacle.id.0 == *id) {
                return true;
            }
            let far = at.is_none_or(|a| {
                let (h, q) = (global(a), global(&o.obstacle.position));
                hypotf(h.x - q.x, h.y - q.y) >= CREATURE_REACH
            });
            if far {
                kept.push(o.clone());
            }
            far
        });
        t.stopped_by.retain(|(id, _, p)| {
            kept.iter().any(|k| {
                let q = global(&k.obstacle.position);
                k.obstacle.id == *id && hypotf(p.x - q.x, p.y - q.y) < STOPPED_MOVED
            })
        });
    }

    /// Remember the creature that stopped the body at `p` on its way `toward` a place, if one
    /// stands there: the nearest within reach of it, on that side of it.
    fn stopped_by_a_creature(&mut self, p: &Position, toward: Option<&Position>) {
        let here = global(p);
        let way = toward.map(|w| {
            let g = global(w);
            (g.x - here.x, g.y - here.y)
        });
        let found = self
            .obstacles
            .iter()
            .filter(|o| o.obstacle.kind == ObstacleKind::Creature)
            .filter_map(|o| {
                let q = global(&o.obstacle.position);
                let (x, y) = (q.x - here.x, q.y - here.y);
                let d = hypotf(x, y);
                let ahead = way.is_none_or(|(wx, wy)| x * wx + y * wy > 0.0);
                (d < STOPPED_REACH && (q.z - here.z).abs() < 3.0 && ahead).then_some((d, o, q))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, o, q)| (o.clone(), q));
        let (Some((o, q)), Some(t)) = (found, self.trip.as_mut()) else {
            return;
        };
        t.stopped_by.retain(|(id, ..)| *id != o.obstacle.id);
        t.stopped_by.push((o.obstacle.id, o.name.clone(), q));
        t.turned_from.insert(o.obstacle.id.0, o);
    }

    /// The cells a house's barrier keeps the character out of now, replacing the last. A newly
    /// fenced cell the way ahead runs into sends the walk round it by a new route before the body
    /// is stopped at the barrier.
    pub fn set_fences(&mut self, mut cells: Vec<CellId>) {
        cells.sort_unstable_by_key(|c| c.0);
        cells.dedup();
        if cells == self.fences {
            return;
        }
        if let Some(t) = self.trip.as_mut().filter(|t| t.route_dirty.is_none()) {
            if let Some(f) = t.follower.as_ref() {
                let way: Vec<Position> = f
                    .path()
                    .waypoints
                    .iter()
                    .skip(f.next_waypoint().saturating_sub(1))
                    .map(|w| w.position)
                    .collect();
                let clear = NavConfig::default().agent.radius;
                if let Some(c) = cells.iter().find(|c| {
                    self.fences.binary_search_by_key(&c.0, |f| f.0).is_err()
                        && pyreal_navigation::fence_near_way(**c, &way, clear)
                }) {
                    t.route_dirty = Some(format!("a house's barrier {:08X}", c.0));
                }
            }
        }
        self.fences = cells;
        self.send_fences();
    }

    /// Hand the planning the fenced cells, when they have changed since it was last handed them.
    /// Hand the planning the places floors hurt the character, once each.
    fn send_hazards(&mut self) {
        let Some(planning) = self.planning.as_mut() else {
            return;
        };
        for at in self.hazards.iter().skip(self.hazards_sent) {
            planning.ask(Job::Hazard(*at));
        }
        self.hazards_sent = self.hazards.len();
        if !self.floor_hazards_sent {
            if let Some((block, cells, circles, openings)) = self.floor_hazards.clone() {
                planning.ask(Job::FloorHazards {
                    block,
                    cells,
                    circles,
                    openings,
                });
            }
            self.floor_hazards_sent = true;
        }
    }

    /// Tell the planner whether traps are walls, when that changes.
    fn send_traps(&mut self, block: bool) {
        if self.traps_sent == Some(block) {
            return;
        }
        let Some(planning) = self.planning.as_mut() else {
            return;
        };
        self.traps_sent = Some(block);
        planning.ask(Job::TrapsBlock(block));
    }

    /// The cells the server's list floors with lava or acid where the character is: walls for a
    /// trip that keeps off traps ([`TravelAllow::cross_traps`]).
    pub fn set_pools(&mut self, mut cells: Vec<u32>) {
        cells.sort_unstable();
        cells.dedup();
        self.pools = cells;
        self.send_pools();
    }

    fn send_pools(&mut self) {
        if self.pools_sent.as_ref() == Some(&self.pools) {
            return;
        }
        let Some(planning) = self.planning.as_mut() else {
            return;
        };
        self.pools_sent = Some(self.pools.clone());
        planning.ask(Job::Pools(self.pools.clone()));
    }

    fn send_fences(&mut self) {
        if self.fences_sent.as_ref() == Some(&self.fences) {
            return;
        }
        let Some(planning) = self.planning.as_mut() else {
            return;
        };
        self.fences_sent = Some(self.fences.clone());
        planning.ask(Job::Fences(self.fences.clone()));
    }

    /// The objects and creatures within `reach` across of `p`, nearest first, for the log.
    fn near(&self, p: &Position, reach: f32) -> Vec<String> {
        let here = global(p);
        let creatures = self.creatures_seen.iter().filter_map(|(name, q)| {
            let d = hypotf(q.x - here.x, q.y - here.y);
            (d <= reach).then(|| (d, format!("creature {name} at {d:.1} m")))
        });
        let mut v: Vec<(f32, String)> = self
            .obstacles
            .iter()
            .filter(|o| o.obstacle.kind != ObstacleKind::Creature)
            .filter_map(|o| {
                let q = global(&o.obstacle.position);
                let d = hypotf(q.x - here.x, q.y - here.y);
                (d <= reach).then(|| {
                    (
                        d,
                        format!(
                            "{} {:08X} {:?} at {d:.1} m",
                            o.name, o.obstacle.id.0, o.obstacle.kind
                        ),
                    )
                })
            })
            .chain(creatures)
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.into_iter().map(|(_, s)| s).collect()
    }

    fn release_keys(&mut self, out: &mut Vec<TravelCommand>) {
        if self.forward {
            out.push(TravelCommand::Forward(false));
            self.forward = false;
        }
        if self.walk_held {
            out.push(TravelCommand::Walk(false));
            self.walk_held = false;
        }
        if self.turning.is_some() {
            out.push(TravelCommand::Turn(None));
            self.turning = None;
        }
    }

    /// End the trip: arrived when `arrived`, otherwise failed with `reason`.
    fn end(&mut self, out: &mut Vec<TravelCommand>, at: Option<&Position>, failed: Option<&str>) {
        self.release_keys(out);
        let Some(mut t) = self.trip.take() else {
            return;
        };
        t.stats.game_seconds = self.now - t.started;
        t.stats.wall_seconds = self.wall - t.started_wall;
        if t.leave_stance && self.stance.magic {
            out.push(TravelCommand::ToggleCombat);
        }
        match failed {
            None => {
                let distance = match (at, t.goal) {
                    (Some(p), Some(g)) => {
                        let (a, b) = (global(p), global(&g));
                        hypotf(a.x - b.x, a.y - b.y)
                    }
                    _ => 0.0,
                };
                tracing::info!(
                    target: "travel",
                    "journey {} arrived: {distance:.2} m from the goal; {:?}",
                    t.id,
                    t.stats
                );
                self.events.push(TravelEvent::Arrived {
                    id: t.id,
                    distance,
                    stats: t.stats,
                });
            }
            Some(reason) => {
                // A walk that found no way, or got no nearer, with a creature standing where it
                // stopped the body: that is what is in the way.
                let creature = t.stopped_by.last().filter(|_| {
                    let reason = reason.split(':').next().unwrap_or(reason);
                    ["stuck", "no_route", "no_path", "too_many_replans"].contains(&reason)
                });
                let blocked = creature.map(|(_, name, _)| format!("{BLOCKED}: {name}"));
                let reason = blocked.as_deref().unwrap_or(reason);
                tracing::warn!(target: "travel", "journey {} failed: {reason}; {:?}", t.id, t.stats);
                self.events.push(TravelEvent::Failed {
                    id: t.id,
                    reason: reason.to_owned(),
                    stats: t.stats,
                    creature: creature.map(|(id, name, _)| (*id, name.clone())),
                });
            }
        }
    }

    /// Where a target is, as the frame knows it: the planning takes it to a place to stand.
    fn goal_of(target: TravelTarget, input: &TravelInput<'_>) -> Option<Goal> {
        match target {
            TravelTarget::Place(p) => Some(Goal::Place(p)),
            TravelTarget::Object(o) => (input.object)(o).map(Goal::Place),
            TravelTarget::Cell(c) => Some(Goal::Cell(c)),
        }
    }

    /// How near `target` a walk that cannot get to it ends: an object's use range, or `None` (to
    /// the goal itself).
    fn reach_of(&mut self, target: TravelTarget, input: &TravelInput<'_>) -> Option<f32> {
        match target {
            TravelTarget::Object(o) => {
                let used = (input.use_of)(o);
                let object_radius = used
                    .and_then(|u| Some((u.setup?, u.scale)))
                    .and_then(|(setup, scale)| self.radius_of(input.store, setup, scale))
                    .unwrap_or(0.0);
                let body_radius = pyreal_navigation::Agent::human().radius;
                Some(use_reach(
                    used.and_then(|u| u.use_radius),
                    object_radius,
                    body_radius,
                ))
            }
            TravelTarget::Place(_) | TravelTarget::Cell(_) => None,
        }
    }

    /// The cylinder radius of a body of `setup` at `scale`; `None` when its setup does not read.
    fn radius_of(&mut self, store: &RetailDatStore, setup: u32, scale: f32) -> Option<f32> {
        let key = (setup, scale.to_bits());
        if let Some(r) = self.radii.get(&key) {
            return *r;
        }
        let measured = pyreal_world_data::env_cells::static_geometry(
            store,
            DataId(setup),
            &mut pyreal_world_data::setup::SetupPartStats::default(),
        )
        .map(|g| g.radius * scale);
        self.radii.insert(key, measured);
        measured
    }

    /// The teleports the character can use now under `allow`, less those that failed on `trip`.
    fn teleports(&self, allow: TravelAllow, disabled: &BTreeSet<Way>) -> Vec<Teleport> {
        let mut c = self.character.clone();
        if !allow.spells {
            c.recall_spells.clear();
        }
        if !allow.items {
            c.recall_items.clear();
            c.recall_gems.clear();
        }
        if !allow.commands {
            c.recall_commands.clear();
        }
        if self.copies.in_thread() {
            c.recall_gems.clear();
            c.recall_commands
                .retain(|(r, _)| !matches!(r, Recall::Hub(_)));
        }
        c.teleports(&self.portals, &self.published_sendings)
            .into_iter()
            .filter(|t| {
                !disabled.contains(&way(t.recall, t.item))
                    && !self.recall_left_out((t.recall, t.item.is_some()))
            })
            .collect()
    }

    /// Ask the planning for the journey from `from` to `to` under `allow`, less the recalls in
    /// `disabled`; its job, or `None` with no planning. A journey whose last walk cannot get to
    /// `to` ends within `reach` of it, where that is given.
    fn ask_journey(
        &mut self,
        from: &Position,
        to: Goal,
        allow: TravelAllow,
        disabled: &BTreeSet<Way>,
        reach: Option<f32>,
        route: bool,
    ) -> Option<u64> {
        self.send_traps(!allow.cross_traps);
        let teleports = self.teleports(allow, disabled);
        let unwalkable = self.portals_unwalkable();
        let (portals, hand_backs) = if allow.portals {
            (
                self.portals
                    .routable_for(self.character.level, self.character.pk)
                    .into_iter()
                    .filter(|e| {
                        !unwalkable.iter().any(|u| {
                            pyreal_navigation::global_distance(u, &e.from) < UNWALKABLE_NEAR
                        })
                    })
                    .cloned()
                    .collect(),
                self.hand_backs(),
            )
        } else {
            (Vec::new(), Vec::new())
        };
        self.planning.as_ref()?;
        let route = route.then(|| {
            if allow.portals {
                self.portals_left_out(&portals)
            } else {
                Vec::new()
            }
        });
        let id = self.job();
        self.planning.as_mut()?.ask(Job::Journey {
            id,
            from: *from,
            to,
            portals,
            teleports,
            hand_backs,
            reach,
            // Only a drop the character lands from unhurt, or that costs it no more than its
            // share of health; none with its jump unknown.
            highest_drop: allow.highest_drop(&self.character),
            // Every drop together within that share.
            falls: self.character.fall_cost(allow.fall_share),
            pk: self.character.pk,
            copy: self.copies.copy(),
            route,
        });
        Some(id)
    }

    fn leave_portal_out(&mut self, at: Position, secs: f64) {
        self.left_out.retain(|(_, until)| *until > self.wall);
        self.left_out.push((at, self.wall + secs));
    }

    fn leave_recall_out(&mut self, way: Way, secs: f64) {
        self.recalls_out.retain(|(_, until)| *until > self.wall);
        self.recalls_out.push((way, self.wall + secs));
    }

    fn recall_left_out(&self, way: Way) -> bool {
        self.recalls_out
            .iter()
            .any(|(w, until)| *w == way && *until > self.wall)
    }

    /// Where the portals stand that no plan goes through now: those this trip could not walk to,
    /// and those left out for a while ([`TravelRequest::LeavePortalOut`]).
    fn portals_unwalkable(&self) -> Vec<Position> {
        let trip = self.trip.iter().flat_map(|t| t.unwalkable.iter().copied());
        let left_out = self.left_out.iter().filter(|(_, until)| *until > self.wall);
        trip.chain(left_out.map(|(at, _)| *at)).collect()
    }

    /// The portals known that a journey over `used` leaves out: the character may not use them, or
    /// nobody may.
    fn portals_left_out(
        &self,
        used: &[pyreal_navigation::PortalEdge],
    ) -> Vec<pyreal_navigation::PortalEdge> {
        let (level, pk) = (self.character.level, self.character.pk);
        self.portals
            .portals()
            .iter()
            .filter(|e| {
                let refused =
                    e.retired.is_some() || !e.admits(level) || !e.admits_status(pk) || e.shut();
                refused && e.to.is_some() && !used.iter().any(|u| u.same_portal(e.wcid, &e.from))
            })
            .cloned()
            .collect()
    }

    /// Why there is no journey, as `no_path` and what stands in the way: `out`, `in`, or
    /// `refused`, what the portal asks and its name.
    fn no_way_told(&self, why: Option<NoWay>) -> String {
        use pyreal_navigation::{PkStatus, Requirement};
        let e = match why {
            None => return "no_path".into(),
            Some(NoWay::Out) => return "no_path:out".into(),
            Some(NoWay::In) => return "no_path:in".into(),
            Some(NoWay::Refused(e)) => e,
        };
        let asks = match (e.levels, self.character.level) {
            ((Some(min), _), Some(l)) if l < min => format!("min {min}"),
            ((_, Some(max)), Some(l)) if l > max => format!("max {max}"),
            _ if !e.admits_status(self.character.pk) => match self.character.pk {
                Some(PkStatus::Pk) => "status pk".into(),
                Some(PkStatus::PkLite) => "status pklite".into(),
                _ => "status npk".into(),
            },
            _ if e.requires.contains(&Requirement::Closed) => "closed".into(),
            _ if e.shut() => "temporary".into(),
            _ if e.is_sender() => "not sent on".into(),
            _ => "turned away".into(),
        };
        format!("no_path:refused:{asks}:{}", e.name)
    }

    /// The hand-backs the people in sight offer: each sends the character where a portal of their
    /// own dungeon that leads out of it sends (the exit their dungeon has besides them), as the
    /// store knows it from the server or from a use. A person whose dungeon has no such portal
    /// known offers none.
    fn hand_backs(&self) -> Vec<HandBack> {
        let block = |p: &Position| p.cell.0 >> 16;
        self.hand_backs
            .iter()
            .filter_map(|h| {
                let to = self
                    .portals
                    .portals()
                    .iter()
                    .filter_map(|e| Some((e.from, e.to?)))
                    .find(|(from, to)| block(from) == block(&h.at) && block(to) != block(&h.at))
                    .map(|(_, to)| to)?;
                Some(HandBack {
                    name: h.name.clone(),
                    object: Some(h.object),
                    at: h.at,
                    token: h.token.clone(),
                    to,
                })
            })
            .collect()
    }

    /// The legs as shown: the first walk's route (`first`, when planned) in detail, its doors
    /// legs of their own.
    fn legs_of(j: &Journey, first: Option<&NavPath>) -> Vec<TravelLeg> {
        let mut out = Vec::new();
        for (i, l) in j.legs.iter().enumerate() {
            match l {
                Leg::Walk { to } if i == 0 => out.extend(walk_legs(*to, first)),
                other => out.push(TravelLeg::of(other)),
            }
        }
        out
    }

    /// [`Self::legs_of`], each portal with where to stand to use it (`stands`, by journey leg).
    fn legs_stood(
        j: &Journey,
        first: Option<&NavPath>,
        stands: &[Option<Position>],
    ) -> Vec<TravelLeg> {
        let mut out = Self::legs_of(j, first);
        // The first walk may be several legs of `out`; the rest are one for one.
        let more = out.len().saturating_sub(j.legs.len());
        for (i, at) in stands.iter().enumerate() {
            if let Some(TravelLeg::Portal { stand, .. }) = out.get_mut(i + more) {
                *stand = *at;
            }
        }
        out
    }

    /// Ask for the trip's journey from `from`; its first leg starts once it is planned.
    fn plan_trip(&mut self, from: &Position, out: &mut Vec<TravelCommand>, reason: Option<String>) {
        let Some(t) = self.trip.as_ref() else { return };
        let (goal, allow, disabled) = match t.goal {
            Some(g) => (Goal::Place(g), t.allow, t.disabled.clone()),
            None => return,
        };
        let reach = t.reach;
        self.ask_trip(from, goal, allow, &disabled, reach, reason, out);
    }

    /// Ask for the trip's journey from `from` to `goal`, and stand while it is planned.
    #[allow(clippy::too_many_arguments)]
    fn ask_trip(
        &mut self,
        from: &Position,
        goal: Goal,
        allow: TravelAllow,
        disabled: &BTreeSet<Way>,
        reach: Option<f32>,
        reason: Option<String>,
        out: &mut Vec<TravelCommand>,
    ) {
        let c = &self.character;
        tracing::info!(
            target: "travel",
            "recalls for {:?}: spells {:?}, items {:?}, by command {}; can cast {}, mana {:?}; \
             jump {:?} m/s, health {:?}, drops to {:.1} m; allowed {allow:?}; stance {:?}",
            c.name,
            c.recall_spells,
            c.recall_items,
            c.recall_commands.len(),
            c.can_cast,
            c.mana,
            c.jump_speed,
            c.health,
            allow.highest_drop(c),
            self.stance
        );
        let Some(job) = self.ask_journey(from, goal, allow, disabled, reach, false) else {
            self.end(out, Some(from), Some("no_path"));
            return;
        };
        self.release_keys(out);
        if let Some(t) = self.trip.as_mut() {
            t.follower = None;
            t.walking = None;
            t.ahead = None;
            t.step = Some(Step::Planning { job, reason });
        }
    }

    /// The trip's journey is planned: tell it and start its first leg from `here`.
    fn planned(
        &mut self,
        here: &Position,
        to: Option<Position>,
        planned: Option<(Journey, f64)>,
        first: Option<&NavPath>,
        reason: Option<String>,
        out: &mut Vec<TravelCommand>,
    ) {
        let Some(t) = self.trip.as_mut() else { return };
        t.step = None;
        let id = t.id;
        let Some(to) = to else {
            self.end(out, Some(here), Some("no_target"));
            return;
        };
        if t.goal.is_none() {
            t.goal = Some(to);
        }
        let Some((journey, ms)) = planned else {
            // Planned again without a portal no walk reaches: that is why there is no way.
            let why = reason
                .as_deref()
                .filter(|r| r.starts_with(UNWALKABLE))
                .unwrap_or("no_path")
                .to_owned();
            self.end(out, Some(here), Some(&why));
            return;
        };
        let view = Self::legs_of(&journey, first);
        tracing::info!(
            target: "travel",
            "journey {id}: {:.0} s expected, planned in {ms:.0} ms: {}",
            journey.seconds,
            describe(&journey)
        );
        self.events.push(TravelEvent::Planned {
            id,
            plan: TravelPlan {
                legs: view.clone(),
                seconds: journey.seconds,
                to: None,
            },
            reason,
        });
        let hand_back = journey.legs.iter().find_map(|l| match l {
            Leg::HandBack { hand_back } => Some(hand_back.clone()),
            _ => None,
        });
        let mut ask = None;
        if let Some(t) = self.trip.as_mut() {
            t.stats.journeys += 1;
            t.journey = Some(journey);
            t.view = view;
            t.leg = 0;
            // Handing a token back is for good: the player says yes first, once a trip.
            if let Some(h) = hand_back.filter(|_| !t.confirmed) {
                t.step = Some(Step::Ask);
                ask = Some(h);
            }
        }
        if let Some(h) = ask {
            self.release_keys(out);
            let question = self
                .hand_backs
                .iter()
                .find(|s| Some(s.object) == h.object || s.name == h.name)
                .map_or_else(
                    || {
                        format!(
                            "This journey hands the {} back to {}. Go on?",
                            h.token, h.name
                        )
                    },
                    |s| s.question.clone(),
                );
            tracing::info!(target: "travel", "asking the player: {question}");
            out.push(TravelCommand::Ask(question));
            return;
        }
        self.start_leg(here, out);
    }

    /// Start the trip's leg `leg` from `here`.
    /// At a goal with more places to go through: on to the next, walking, by the route asked for
    /// on the way here when it has come, without a stop. `false` with none left.
    fn go_on_through(&mut self, here: &Position, out: &mut Vec<TravelCommand>) -> bool {
        let Some(t) = self.trip.as_mut() else {
            return false;
        };
        let Some(next) = t.then.pop_front() else {
            return false;
        };
        tracing::info!(
            target: "travel",
            "through: on to {:08X} {:?}, {} more after",
            next.cell.0,
            next.frame.origin,
            t.then.len()
        );
        t.goal = Some(next);
        t.target = TravelTarget::Place(next);
        t.journey = Some(Journey {
            legs: vec![Leg::Walk { to: next }],
            seconds: 0.0,
        });
        t.leg = 0;
        let ahead = t.ahead.take();
        let id = t.id;
        self.events.push(TravelEvent::Leg {
            id,
            index: 0,
            leg: TravelLeg::Walk {
                to: next,
                path: Vec::new(),
            },
        });
        self.set_step(Step::Walk {
            target: next,
            last: true,
        });
        match ahead {
            Some((_, Some(Ok((path, last))))) => self.follow_route(path, last),
            Some((job, None)) => {
                // Still being planned: taken up when it comes.
                self.release_keys(out);
                if let Some(t) = self.trip.as_mut() {
                    t.walking = Some((job, next));
                }
            }
            _ => self.walk_toward(here, &next, out),
        }
        true
    }

    fn start_leg(&mut self, here: &Position, out: &mut Vec<TravelCommand>) {
        let Some(t) = self.trip.as_ref() else { return };
        let (id, index) = (t.id, t.leg);
        let Some(leg) = t.journey.as_ref().and_then(|j| j.legs.get(index)).cloned() else {
            if !self.go_on_through(here, out) {
                self.end(out, Some(here), None);
            }
            return;
        };
        self.events.push(TravelEvent::Leg {
            id,
            index,
            leg: TravelLeg::of(&leg),
        });
        match leg {
            // The walk to a hand-back's person is the hand-back's own: it ends within reach of
            // them, not where they stand.
            Leg::Walk { to }
                if self.trip.as_ref().is_some_and(|t| {
                    matches!(
                        t.journey.as_ref().and_then(|j| j.legs.get(index + 1)),
                        Some(Leg::HandBack { hand_back }) if hand_back.at == to
                    )
                }) =>
            {
                if let Some(t) = self.trip.as_mut() {
                    t.leg += 1;
                }
                self.start_leg(here, out);
            }
            Leg::Walk { to } => {
                self.set_step(Step::Walk {
                    target: to,
                    last: true,
                });
                self.walk_toward(here, &to, out);
            }
            Leg::Portal { edge } => {
                self.set_step(Step::Approach { portal: edge.from });
                self.walk_toward(here, &edge.from, out);
            }
            Leg::Teleport { teleport } => {
                self.release_keys(out);
                self.start_recall(here, teleport.recall, teleport.item, out);
            }
            Leg::Drop { drop } => {
                // Facing where it lands, walk at the ledge and hop off it with the least jump (the
                // edge holds a walking body back): at a walk, so it comes down near there rather
                // than carried on past it.
                self.release_keys(out);
                if let Some(t) = self.trip.as_mut() {
                    t.follower = None;
                }
                let (a, b) = (global(here), global(&drop.land));
                let heading = pyreal_primitives::num::math::atan2f(b.x - a.x, b.y - a.y)
                    .to_degrees()
                    .rem_euclid(360.0);
                tracing::info!(
                    target: "travel",
                    "stepping off the ledge at {:08X} {:?}, {:.1} m down to {:08X}",
                    drop.stand.cell.0,
                    drop.stand.frame.origin,
                    drop.height,
                    drop.land.cell.0
                );
                out.push(TravelCommand::Face(heading));
                out.push(TravelCommand::Walk(true));
                out.push(TravelCommand::Forward(true));
                self.walk_held = true;
                self.forward = true;
                self.set_step(Step::Drop {
                    drop,
                    since: self.wall,
                    hops: 0,
                    off: false,
                    last_z: a.z,
                    still: 0,
                });
            }
            Leg::HandBack { hand_back } => {
                let at = hand_back.at;
                self.set_step(Step::HandBack {
                    hand_back,
                    tries: HandBackTries::default(),
                });
                if global_distance(here, &at) <= HAND_BACK_REACH {
                    self.hand_back(here, out);
                } else {
                    self.walk_toward(here, &at, out);
                }
            }
        }
    }

    /// A step at a ledge: walking off it, then falling. Once the body has stopped coming down,
    /// near where the drop lands the journey goes on; landed elsewhere, it is planned again
    /// from there. A ledge it cannot step off, or a fall that does not end, ends the journey.
    fn drop_frame(&mut self, p: &Position, out: &mut Vec<TravelCommand>) {
        /// Seconds walking at the ledge before the first hop, between hops, the most hops, and
        /// seconds to come down after.
        const FIRST_HOP: f64 = 0.3;
        const NEXT_HOP: f64 = 1.5;
        const HOPS: u32 = 3;
        const FALL: f64 = 10.0;
        let Some(Step::Drop {
            drop,
            since,
            mut hops,
            mut off,
            mut last_z,
            mut still,
        }) = self.trip.as_ref().and_then(|t| t.step.clone())
        else {
            return;
        };
        let (here, stand, land) = (global(p), global(&drop.stand), global(&drop.land));
        let step_off = FIRST_HOP + f64::from(HOPS) * NEXT_HOP;
        if !off {
            if stand.z - here.z > 1.0 {
                // Off the ledge: its keys go, and the fall is the world's.
                self.release_keys(out);
                off = true;
            } else if hops < HOPS && self.wall - since >= FIRST_HOP + f64::from(hops) * NEXT_HOP {
                out.push(TravelCommand::Jump);
                hops += 1;
            } else if self.wall - since > step_off {
                self.end(
                    out,
                    Some(p),
                    Some(&format!(
                        "drop_blocked: the ledge at {:08X} did not let the body step off",
                        drop.stand.cell.0
                    )),
                );
                return;
            }
        } else {
            still = if (here.z - last_z).abs() < 0.02 {
                still + 1
            } else {
                0
            };
            if still >= 3 {
                let across = hypotf(here.x - land.x, here.y - land.y);
                tracing::info!(
                    target: "travel",
                    "came down at {:08X} {:?}, {across:.1} m across from where the drop lands",
                    p.cell.0,
                    p.frame.origin
                );
                if across <= 6.0 && (here.z - land.z).abs() <= 1.5 {
                    if let Some(t) = self.trip.as_mut() {
                        t.step = None;
                        t.leg += 1;
                    }
                    self.start_leg(p, out);
                } else {
                    if let Some(t) = self.trip.as_mut() {
                        t.step = None;
                        t.stats.replans += 1;
                    }
                    self.carry_on(p, out, Some(String::from("came down elsewhere")));
                }
                return;
            }
            if self.wall - since > step_off + FALL {
                self.end(
                    out,
                    Some(p),
                    Some("drop_failed: the body did not come down"),
                );
                return;
            }
        }
        last_z = here.z;
        if let Some(t) = self.trip.as_mut() {
            t.step = Some(Step::Drop {
                drop,
                since,
                hops,
                off,
                last_z,
                still,
            });
        }
    }

    /// At the person of a hand-back: take the token from them (using them, again a while later
    /// when it does not come), give it back once they have done talking (again a while later
    /// while it stays in the pack), and once it has left the pack wait to be sent on.
    fn hand_back(&mut self, here: &Position, out: &mut Vec<TravelCommand>) {
        let Some(Step::HandBack {
            hand_back,
            mut tries,
        }) = self.trip.as_ref().and_then(|t| t.step.clone())
        else {
            return;
        };
        self.release_keys(out);
        if let Some(t) = self.trip.as_mut() {
            t.follower = None;
        }
        let person = hand_back.object.or_else(|| {
            self.hand_backs
                .iter()
                .find(|s| s.name == hand_back.name)
                .map(|s| s.object)
        });
        let Some(person) = person else {
            self.end(out, Some(here), Some("no_person"));
            return;
        };
        let (name, token) = (hand_back.name.clone(), hand_back.token.clone());
        match tries.next(self.token, self.wall) {
            HandBackMove::Wait => {}
            HandBackMove::Use(n) => {
                tracing::info!(target: "travel", "using {name} for the {token} ({n})");
                out.push(TravelCommand::Use(person));
            }
            HandBackMove::Give(item, n) => {
                tracing::info!(
                    target: "travel",
                    "handing the {token} {:08X} back to {name} ({n})",
                    item.0
                );
                out.push(TravelCommand::Give {
                    item,
                    target: person,
                });
            }
            HandBackMove::Taken => {
                tracing::info!(target: "travel", "{name} took the {token} back");
                let wait = self.wait(Awaited::HandBack(name), here);
                self.set_step(wait);
                return;
            }
            HandBackMove::NoToken(n) => {
                tracing::warn!(target: "travel", "{name} gave no {token} in {n} uses");
                self.end(out, Some(here), Some("no_token"));
                return;
            }
            HandBackMove::NotTaken(n) => {
                tracing::warn!(target: "travel", "{name} did not take the {token} back in {n} gives");
                self.end(out, Some(here), Some("not_taken"));
                return;
            }
        }
        self.set_step(Step::HandBack { hand_back, tries });
    }

    fn set_step(&mut self, step: Step) {
        if let Some(t) = self.trip.as_mut() {
            t.step = Some(step);
        }
    }

    /// Recall by `recall`: an item is used once the character is at peace, a command typed, a
    /// spell cast once the character is in the magic stance.
    fn start_recall(
        &mut self,
        here: &Position,
        recall: Recall,
        item: Option<ObjectId>,
        out: &mut Vec<TravelCommand>,
    ) {
        tracing::info!(target: "travel", "recalling by {}", recall.word());
        if let (None, Some(line)) = (item, recall.command()) {
            out.push(TravelCommand::Chat(line.to_owned()));
            let wait = self.wait(Awaited::Recall(recall, way(recall, None)), here);
            self.set_step(wait);
            return;
        }
        self.set_step(Step::Ready {
            recall,
            item,
            since: self.wall,
            wielded: false,
            toggled: false,
        });
        self.ready(here, out);
    }

    /// Go to peace for a recall item, wait out its cooldown, then use it.
    fn ready_item(
        &mut self,
        here: &Position,
        (recall, item): (Recall, ObjectId),
        (since, toggled): (f64, bool),
        out: &mut Vec<TravelCommand>,
    ) {
        let gem = self.character.recall_gems.iter().find(|g| g.item == item);
        let wait = gem.map_or(0.0, |g| f64::from(g.wait));
        if !self.stance.combat && !self.stance.busy && wait <= 0.0 {
            out.push(TravelCommand::Use(item));
            let wait = self.wait(Awaited::Recall(recall, way(recall, Some(item))), here);
            self.set_step(wait);
            return;
        }
        if self.wall - since > READY_WAIT + f64::from(pyreal_navigation::GEM_WAIT_MOST) {
            let way = way(recall, Some(item));
            self.recall_failed(here, way, "could not be used", out);
            return;
        }
        let toggle = self.stance.combat && !toggled;
        if toggle {
            tracing::info!(target: "travel", "going to peace");
            out.push(TravelCommand::ToggleCombat);
        }
        self.set_step(Step::Ready {
            recall,
            item: Some(item),
            since,
            wielded: false,
            toggled: toggled || toggle,
        });
    }

    /// Get ready to cast: take up a caster, go into the magic stance, then cast.
    fn ready(&mut self, here: &Position, out: &mut Vec<TravelCommand>) {
        let Some(Step::Ready {
            recall,
            item,
            since,
            wielded,
            toggled,
        }) = self.trip.as_ref().and_then(|t| t.step.clone())
        else {
            return;
        };
        if let Some(item) = item {
            self.ready_item(here, (recall, item), (since, toggled), out);
            return;
        }
        let Recall::Spell(spell) = recall else {
            self.recall_failed(here, way(recall, None), "has no command", out);
            return;
        };
        // In the stance, settled into it, and not busy: as a player waits for the stance to come
        // up before casting.
        let settled = match (self.stance.magic, self.magic_since) {
            (true, Some(t)) => self.wall - t >= STANCE_SETTLE,
            (true, None) => {
                self.magic_since = Some(self.wall);
                false
            }
            (false, _) => {
                self.magic_since = None;
                false
            }
        };
        if settled && !self.stance.busy {
            tracing::info!(target: "travel", "casting {spell}");
            out.push(TravelCommand::Cast(spell));
            if let Some(t) = self.trip.as_mut() {
                t.leave_stance |= toggled;
                t.casts += 1;
            }
            let wait = self.wait(Awaited::Recall(recall, way(recall, None)), here);
            self.set_step(wait);
            return;
        }
        if self.wall - since > READY_WAIT {
            self.recall_failed(here, way(recall, None), "could not go into magic mode", out);
            return;
        }
        let (mut wielded, mut toggled) = (wielded, toggled);
        if !self.stance.caster_wielded {
            if let (false, Some(c)) = (wielded, self.stance.caster_carried) {
                tracing::info!(target: "travel", "taking up caster {:08X}", c.0);
                out.push(TravelCommand::Wield(c));
                wielded = true;
            }
        } else if !toggled {
            tracing::info!(target: "travel", "going into the magic stance");
            out.push(TravelCommand::ToggleCombat);
            toggled = true;
        }
        self.set_step(Step::Ready {
            recall,
            item: None,
            since,
            wielded,
            toggled,
        });
    }

    /// The name of the portal the trip's journey walks to `to` to use, when the walk to `to` is
    /// one that ends at a portal.
    fn portal_walked_to(&self, to: &Position) -> Option<String> {
        let t = self.trip.as_ref()?;
        let legs = &t.journey.as_ref()?.legs;
        legs.windows(2).find_map(|w| match (&w[0], &w[1]) {
            (Leg::Walk { to: walk }, Leg::Portal { edge })
                if pyreal_navigation::global_distance(walk, to) < UNWALKABLE_NEAR
                    && pyreal_navigation::global_distance(&edge.from, to) < UNWALKABLE_NEAR =>
            {
                Some(edge.name.clone())
            }
            _ => None,
        })
    }

    /// Ask for the route as far toward `to` as one window holds; the body stands until it comes,
    /// and then follows it.
    fn walk_toward(&mut self, here: &Position, to: &Position, out: &mut Vec<TravelCommand>) {
        // The walk to what a journey goes to ends within its reach: an object's use range.
        let reach = self
            .trip
            .as_ref()
            .filter(|t| t.goal == Some(*to))
            .and_then(|t| t.reach);
        let floor_walk = self.trip.as_ref().is_some_and(|t| {
            t.allow.ends_when_stuck && t.journey.as_ref().is_some_and(|j| j.legs.len() == 1)
        });
        let id = self.job();
        // The portals the walk keeps off, toward where it goes.
        self.send_obstacles();
        let Some(planning) = self.planning.as_mut() else {
            self.end(out, Some(here), Some("no_route"));
            return;
        };
        // A portal's own spot may be no place to stand: aim for the nearest one. A walk that ends
        // when stuck is the engine's way back to its route, or a detour: in a dungeon, on its
        // floor map first (RynthAi's `PlanOnFloor`).
        planning.ask(Job::Route {
            id,
            from: *here,
            to: Goal::Place(*to),
            reach,
            snap: reach.is_none().then_some(6.0),
            from_snap: None,
            floor: floor_walk,
        });
        self.release_keys(out);
        if let Some(t) = self.trip.as_mut() {
            t.follower = None;
            t.walking = Some((id, *to));
            t.ahead = None;
        }
    }

    /// The route the walk waited for: follow it, or with none, try again or give up.
    fn walked(
        &mut self,
        here: &Position,
        to: Position,
        route: Result<(NavPath, bool), NoPath>,
        ms: f64,
        out: &mut Vec<TravelCommand>,
    ) {
        match route {
            Ok((path, last)) => {
                tracing::info!(
                    target: "travel",
                    "route: {:.1} m, {} waypoints, {} cells, from {:08X} {:?}{}, planned in \
                     {ms:.0} ms",
                    path.length(),
                    path.waypoints.len(),
                    path.cells().len(),
                    here.cell.0,
                    here.frame.origin,
                    if last { "" } else { " (to the window's edge)" }
                );
                self.follow_route(path, last);
            }
            Err(e) => {
                tracing::warn!(target: "travel", "no route from {:?}: {e}", here.frame.origin);
                // Only a drop leads on: the walk's places are built now, and its floors no walk
                // joins are told apart, so the journey is planned again once, to find a portal
                // round or, with nothing else, the drop.
                if matches!(e, NoPath::OnlyByDrop { .. }) {
                    if let Some(t) = self.trip.as_mut().filter(|t| !t.drop_replanned) {
                        t.drop_replanned = true;
                        t.stats.replans += 1;
                        self.plan_trip(here, out, Some(format!("only a drop leads on: {e}")));
                        return;
                    }
                }
                // A walk to a portal that the land does not join to where the body is: the
                // journey took the land for one place. It is planned again without that portal.
                if e == NoPath::Unreachable {
                    if let Some(name) = self.portal_walked_to(&to) {
                        let Some(t) = self.trip.as_mut() else { return };
                        if t.unwalkable.len() < MAX_UNWALKABLE {
                            t.unwalkable.push(to);
                            t.stats.replans += 1;
                            tracing::info!(
                                target: "travel",
                                "no walk reaches the portal {name:?} from here: planning without it"
                            );
                            self.plan_trip(here, out, Some(format!("{UNWALKABLE} {name}")));
                            return;
                        }
                    }
                }
                let Some(t) = self.trip.as_mut() else { return };
                t.follower = None;
                t.stats.replans += 1;
                // Where only a drop leads on, the journey names it: a jump there is the player's
                // to make. A door on the way that would not open is named next, as what stands in
                // the way.
                let why = match e {
                    NoPath::OnlyByDrop { .. } => format!("only_by_drop: {e}"),
                    _ if !t.locked.is_empty() => String::from(DOOR_SHUT),
                    _ if t.reach.is_some() && matches!(t.target, TravelTarget::Object(_)) => {
                        format!(
                            "no_route: no walk comes within use range of it ({:.1} m)",
                            t.reach.unwrap_or(OBJECT_REACH)
                        )
                    }
                    _ => String::from("no_route"),
                };
                if t.stats.replans > MAX_REPLANS {
                    self.end(out, Some(here), Some(&why));
                    return;
                }
                // The places taken out where the body stopped may have been the only way: put
                // them back and plan once more.
                if !t.unblocked {
                    t.unblocked = true;
                    if let Some(planning) = self.planning.as_mut() {
                        planning.ask(Job::Unblock);
                    }
                    self.walk_toward(here, &to, out);
                    return;
                }
                // A door that did not open may only have been slow, or had something standing in
                // it: with no way round, try those doors once more. One the server said is locked,
                // and one that has had its second go, stays planned round.
                let again: BTreeSet<u32> = t
                    .locked
                    .iter()
                    .filter(|d| !t.lock_answers.contains(d) && !t.tried_again.contains(d))
                    .copied()
                    .collect();
                if again.is_empty() {
                    self.end(out, Some(here), Some(&why));
                    return;
                }
                tracing::info!(
                    target: "travel",
                    "trying the {} doors that did not open again",
                    again.len()
                );
                t.locked.retain(|d| !again.contains(d));
                t.tried_again.extend(&again);
                let mut list = std::mem::take(&mut self.obstacles);
                for o in &mut list {
                    if o.obstacle.kind == ObstacleKind::Door(DoorState::Locked)
                        && again.contains(&o.obstacle.id.0)
                    {
                        o.obstacle.kind = ObstacleKind::Door(DoorState::Closed);
                    }
                }
                self.set_obstacles(list, Some(here));
                if let Some(t) = self.trip.as_mut() {
                    t.route_dirty = None;
                }
                self.walk_toward(here, &to, out);
            }
        }
    }

    /// Follow `path`, the walk's route: to its target when `last`, else to a window's edge.
    fn follow_route(&mut self, path: NavPath, last: bool) {
        let Some(t) = self.trip.as_mut() else { return };
        t.unblocked = false;
        if let Some(Step::Walk { last: l, .. }) = t.step.as_mut() {
            *l = last;
        }
        // The leg being walked, shown with its route and doors.
        if let (Some(j), true) = (t.journey.as_ref(), t.leg == 0) {
            if let Some(Leg::Walk { to }) = j.legs.first() {
                let rest: Vec<TravelLeg> = t
                    .view
                    .iter()
                    .skip_while(|l| matches!(l, TravelLeg::Walk { .. } | TravelLeg::Door { .. }))
                    .cloned()
                    .collect();
                t.view = walk_legs(*to, Some(&path));
                t.view.extend(rest);
            }
        }
        t.follower = Some(Follower::new(path, FollowConfig::default()));
    }

    /// The portal in sight nearest `at`, within `reach`; the person there who sends the character
    /// on, when `sender`.
    fn portal_near(&self, at: &Position, reach: f32, sender: bool) -> Option<&PortalSeen> {
        self.sighted
            .iter()
            .filter(|s| s.sender == sender)
            .map(|s| (global_distance(&s.sighting.position, at), s))
            .filter(|(d, _)| *d < reach)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, s)| s)
    }

    /// The first recall the character has not learned the destination of.
    fn untried_recall(&self, disabled: &BTreeSet<Way>) -> Option<(Recall, Option<ObjectId>)> {
        let c = &self.character;
        let untried = |r: Recall, item: Option<ObjectId>| {
            self.portals.recall_destination(&c.name, r).is_none()
                && !disabled.contains(&way(r, item))
        };
        let items = c
            .recall_items
            .iter()
            .map(|(item, s, _)| (Recall::Spell(*s), Some(*item)));
        let gems = c.recall_gems.iter().map(|g| (g.recall, Some(g.item)));
        let spells = c
            .recall_spells
            .iter()
            .filter(|_| c.can_cast)
            .map(|(s, _, _)| (Recall::Spell(*s), None));
        let commands = c.recall_commands.iter().map(|(r, _)| (*r, None));
        items
            .chain(gems)
            .chain(spells)
            .chain(commands)
            .find(|(r, item)| untried(*r, *item))
    }

    /// The step that waits for what `what` started to land, from `before`.
    fn wait(&self, what: Awaited, before: &Position) -> Step {
        let wait = match &what {
            Awaited::Portal(s) if self.is_sender(s) => SENDER_WAIT,
            Awaited::Portal(_) | Awaited::WalkedInto(_) | Awaited::Elsewhere => PORTAL_WAIT,
            Awaited::Recall(..) | Awaited::HandBack(_) => RECALL_WAIT,
        };
        Step::Wait {
            what,
            watch: TeleportWatch {
                before: *before,
                since: self.wall,
                wait,
            },
        }
    }

    /// Whether `s` is a person who sends the character on.
    fn is_sender(&self, s: &PortalSighting) -> bool {
        self.portals
            .portals()
            .iter()
            .any(|e| e.is_sender() && e.same_portal(s.wcid, &s.position))
    }

    /// Learning recalls: use the next one not yet learned, or end.
    fn next_recall(&mut self, p: &Position, out: &mut Vec<TravelCommand>) {
        let disabled = self
            .trip
            .as_ref()
            .map(|t| t.disabled.clone())
            .unwrap_or_default();
        match self.untried_recall(&disabled) {
            Some((recall, item)) => {
                tracing::info!(target: "travel", "trying recall {} to learn it", recall.word());
                self.start_recall(p, recall, item, out);
            }
            None => self.end(out, Some(p), None),
        }
    }

    /// After a failed or finished teleport: carry on with the trip's purpose.
    fn carry_on(&mut self, p: &Position, out: &mut Vec<TravelCommand>, reason: Option<String>) {
        match self.trip.as_ref().map(|t| t.purpose) {
            Some(Purpose::LearnRecalls) => self.next_recall(p, out),
            Some(Purpose::Go) => self.plan_trip(p, out, reason),
            None => {}
        }
    }

    fn recall_failed(
        &mut self,
        p: &Position,
        way: Way,
        reason: &str,
        out: &mut Vec<TravelCommand>,
    ) {
        let recall = way.0;
        tracing::warn!(
            target: "travel",
            "recall {} did not land ({reason}); not offered again",
            recall.word()
        );
        let Some(t) = self.trip.as_mut() else { return };
        t.disabled.insert(way);
        t.stats.refusals += 1;
        t.stats.replans += 1;
        t.step = None;
        if t.stats.replans > MAX_REPLANS {
            self.end(out, Some(p), Some("too_many_replans"));
            return;
        }
        self.carry_on(p, out, Some(format!("recall {} {reason}", recall.word())));
    }

    /// A walking route asked for is answered.
    fn route_answered(
        &mut self,
        request: u64,
        to: Option<Position>,
        route: Result<(NavPath, bool), NoPath>,
    ) {
        let route = match (to, route) {
            (None, _) => Err(String::from("no_target")),
            (_, Err(NoPath::TooFar)) => Err(String::from("too_far")),
            (_, Err(e @ NoPath::OnlyByDrop { .. })) => Err(format!("only_by_drop: {e}")),
            (_, Err(_)) => Err(String::from("no_route")),
            (Some(_), Ok((path, complete))) => {
                let doors = path
                    .waypoints
                    .iter()
                    .enumerate()
                    .filter_map(|(i, w)| {
                        w.action.map(|WaypointAction::OpenDoor(object)| (object, i))
                    })
                    .collect();
                Ok(TravelRoute {
                    length: path.length(),
                    points: path.waypoints.iter().map(|w| w.position).collect(),
                    doors,
                    complete,
                })
            }
        };
        self.events.push(TravelEvent::Route { id: request, route });
    }

    /// The planning's answers this frame, taken up with the body at `here`.
    fn answers(&mut self, here: Option<&Position>, out: &mut Vec<TravelCommand>) {
        let Some(planning) = self.planning.as_mut() else {
            return;
        };
        let answers = if self.wait_for_plans {
            planning.answers_waited()
        } else {
            planning.answers()
        };
        for a in answers {
            match a {
                Answer::Where { id, realm } => {
                    if let Some((request, at)) = self.wheres_asked.remove(&id) {
                        self.events.push(TravelEvent::Where {
                            id: request,
                            place: TravelWhere::of(at, realm),
                        });
                    }
                }
                Answer::Cells { id, cells } => {
                    if let Some(request) = self.cells_asked.remove(&id) {
                        self.events.push(TravelEvent::Cells { id: request, cells });
                    }
                }
                Answer::Route { id, to, route, ms } => {
                    if let Some(request) = self.routes_asked.remove(&id) {
                        self.route_answered(request, to, route);
                        continue;
                    }
                    let Some(t) = self.trip.as_mut() else {
                        continue;
                    };
                    if let Some((ahead, None)) = t.ahead.as_mut() {
                        if *ahead == id {
                            t.ahead = Some((id, Some(route)));
                            continue;
                        }
                    }
                    let Some((walk, toward)) = t.walking else {
                        continue;
                    };
                    if walk != id {
                        continue;
                    }
                    t.walking = None;
                    if let Some(p) = here {
                        self.walked(p, toward, route, ms, out);
                    }
                }
                Answer::Journey {
                    id,
                    to,
                    journey,
                    first,
                    stands,
                    no_way,
                } => {
                    let first = first.and_then(Result::ok).map(|(p, _)| p);
                    if let Some(request) = self.plans_asked.remove(&id) {
                        let plan = match (to, journey) {
                            (None, _) => Err(String::from("no_target")),
                            (_, None) => Err(self.no_way_told(no_way)),
                            (Some(to), Some((j, _))) => Ok(TravelPlan {
                                legs: Self::legs_stood(&j, first.as_ref(), &stands),
                                seconds: j.seconds,
                                to: (request & NATIVE_TRIP != 0).then_some(to),
                            }),
                        };
                        self.events.push(TravelEvent::Answer { id: request, plan });
                        continue;
                    }
                    let Some(reason) = self.trip.as_ref().and_then(|t| match &t.step {
                        Some(Step::Planning { job, reason }) if *job == id => Some(reason.clone()),
                        _ => None,
                    }) else {
                        continue;
                    };
                    if let Some(p) = here {
                        self.planned(p, to, journey, first.as_ref(), reason, out);
                    }
                }
                Answer::Rooms { id, rooms, ms } => self.rooms_answered(id, rooms, ms),
                Answer::DungeonPatrol { id, outcome, ms } => self.patrol_answered(id, outcome, ms),
                Answer::Unblocked(n) => {
                    if n > 0 {
                        tracing::info!(target: "travel", "put back {n} places taken out");
                    }
                }
            }
        }
    }

    /// A search for a dungeon's rooms answered: the event for the request that asked.
    fn rooms_answered(
        &mut self,
        id: u64,
        rooms: Result<pyreal_navigation::RoomGraph, String>,
        ms: f64,
    ) {
        if let Some(request) = self.rooms_asked.remove(&id) {
            match &rooms {
                Ok(g) => tracing::info!(target: "travel", "{} rooms in {ms:.0} ms", g.len()),
                Err(e) => tracing::info!(target: "travel", "no rooms ({e}) after {ms:.0} ms"),
            }
            self.events.push(TravelEvent::Rooms {
                id: request,
                rooms: rooms.map(Arc::new),
            });
        }
    }

    /// A dungeon patrol answered: its build's lines logged as RynthAi logs them, and the event
    /// for the request that asked.
    fn patrol_answered(
        &mut self,
        id: u64,
        outcome: Box<pyreal_navigation::dungeon::PatrolOutcome>,
        ms: f64,
    ) {
        let Some(request) = self.patrols_asked.remove(&id) else {
            return;
        };
        for line in &outcome.log {
            tracing::info!(target: "travel", "{line}");
        }
        match &outcome.result {
            Ok(b) => tracing::info!(
                target: "travel",
                "DunNav-Patrol: {} waypoints from {} in {ms:.0} ms",
                b.route.points.len(),
                b.start_idx
            ),
            Err((why, line)) => {
                tracing::info!(target: "travel", "DunNav-Patrol: none ({why:?}: {line}) after {ms:.0} ms");
            }
        }
        self.events.push(TravelEvent::DungeonPatrol {
            id: request,
            outcome: Arc::from(outcome),
        });
    }

    /// Take up the requests waiting.
    fn take_requests(&mut self, input: &TravelInput<'_>, out: &mut Vec<TravelCommand>) {
        for r in std::mem::take(&mut self.requests) {
            match r {
                TravelRequest::Cancel { id, reason } => {
                    if self.trip.as_ref().is_some_and(|t| t.id == id) {
                        self.end(out, input.at.as_ref(), Some(&reason));
                    }
                }
                TravelRequest::Unlocks { id } => {
                    if let Some(t) = self.trip.as_mut().filter(|t| t.id == id) {
                        t.unlocks = true;
                    }
                }
                TravelRequest::DoorShut { id, door } => {
                    if let Some(t) = self.trip.as_mut().filter(|t| t.id == id) {
                        t.unlock_failed.insert(door.0);
                    }
                }
                TravelRequest::LeavePortalOut { at, secs } => self.leave_portal_out(at, secs),
                TravelRequest::LeaveRecallOut { recall, item, secs } => {
                    self.leave_recall_out((recall, item), secs);
                }
                TravelRequest::Hazard { at } => {
                    if at.cell.0 & 0xFFFF >= 0x0100 {
                        self.hazards.push(at);
                        self.send_hazards();
                    }
                }
                TravelRequest::FloorHazards {
                    block,
                    cells,
                    circles,
                    openings,
                } => {
                    let new = Some((block, cells, circles, openings));
                    if self.floor_hazards != new {
                        self.floor_hazards = new;
                        self.floor_hazards_sent = false;
                        self.send_hazards();
                    }
                }
                TravelRequest::Plan { id, target, allow } => {
                    // The interface makes its plans into routes.
                    let route = id & NATIVE_TRIP != 0;
                    let asked = (|| {
                        let from = input.at.ok_or("no_position")?;
                        let goal = Self::goal_of(target, input).ok_or("no_target")?;
                        let reach = self.reach_of(target, input);
                        self.ask_journey(&from, goal, allow, &BTreeSet::new(), reach, route)
                            .ok_or("no_world")
                    })();
                    match asked {
                        Ok(job) => {
                            self.plans_asked.insert(job, id);
                        }
                        Err(e) => self.events.push(TravelEvent::Answer {
                            id,
                            plan: Err(e.to_owned()),
                        }),
                    }
                }
                TravelRequest::Go { id, target, allow } => {
                    if self.trip.is_some() {
                        self.end(out, input.at.as_ref(), Some("replaced"));
                    }
                    self.trip = Some(Trip::new(
                        id,
                        Purpose::Go,
                        target,
                        allow,
                        self.now,
                        self.wall,
                    ));
                }
                TravelRequest::Through { id, places, allow } => {
                    if self.trip.is_some() {
                        self.end(out, input.at.as_ref(), Some("replaced"));
                    }
                    let mut then: std::collections::VecDeque<Position> = places.into();
                    let Some(first) = then.pop_front() else {
                        self.events.push(TravelEvent::Failed {
                            id,
                            reason: String::from("no_target"),
                            stats: TripStats::default(),
                            creature: None,
                        });
                        continue;
                    };
                    let mut trip = Trip::new(
                        id,
                        Purpose::Go,
                        TravelTarget::Place(first),
                        allow,
                        self.now,
                        self.wall,
                    );
                    trip.then = then;
                    self.trip = Some(trip);
                }
                TravelRequest::Route {
                    id,
                    target,
                    from,
                    near,
                } => {
                    let asked = (|| {
                        // A start the plugin gives is taken to a place to stand, as its goal is.
                        let from_snap = from.is_some().then_some(12.0);
                        let from = from.or(input.at).ok_or("no_position")?;
                        let goal = Self::goal_of(target, input).ok_or("no_target")?;
                        input.land.ok_or("no_world")?;
                        let reach = self.reach_of(target, input);
                        // Asked for, no nearer than an object's use range.
                        let reach = near.map_or(reach, |n| Some(reach.map_or(n, |r| n.max(r))));
                        let job = self.job();
                        self.planning.as_mut().ok_or("no_world")?.ask(Job::Route {
                            id: job,
                            from,
                            to: goal,
                            reach,
                            snap: Some(12.0),
                            from_snap,
                            floor: false,
                        });
                        Ok::<_, &str>(job)
                    })();
                    match asked {
                        Ok(job) => {
                            self.routes_asked.insert(job, id);
                        }
                        Err(e) => self.events.push(TravelEvent::Route {
                            id,
                            route: Err(e.to_owned()),
                        }),
                    }
                }
                TravelRequest::Rooms { id } => {
                    let asked = (|| {
                        let at = input.at.ok_or("no_position")?;
                        input.land.ok_or("no_world")?;
                        let job = self.job();
                        self.planning
                            .as_mut()
                            .ok_or("no_world")?
                            .ask(Job::Rooms { id: job, at });
                        Ok::<_, &str>(job)
                    })();
                    match asked {
                        Ok(job) => {
                            self.rooms_asked.insert(job, id);
                        }
                        Err(e) => self.events.push(TravelEvent::Rooms {
                            id,
                            rooms: Err(e.to_owned()),
                        }),
                    }
                }
                TravelRequest::DungeonPatrol { id, ask } => {
                    let job = self.job();
                    match (input.land, self.planning.as_mut()) {
                        (Some(_), Some(planning)) => {
                            planning.ask(Job::DungeonPatrol { id: job, ask });
                            self.patrols_asked.insert(job, id);
                        }
                        _ => self.events.push(TravelEvent::DungeonPatrol {
                            id,
                            outcome: Arc::new(pyreal_navigation::dungeon::PatrolOutcome::refused(
                                pyreal_navigation::dungeon::DunBuildRefusal::NotReady,
                                "no_world",
                            )),
                        }),
                    }
                }
                TravelRequest::Where { id, at } => {
                    let job = self.job();
                    match self.planning.as_mut() {
                        Some(planning) => {
                            planning.ask(Job::Where { id: job, at });
                            self.wheres_asked.insert(job, (id, at));
                        }
                        None => self.events.push(TravelEvent::Where {
                            id,
                            place: TravelWhere::of(at, None),
                        }),
                    }
                }
                TravelRequest::Cells { id, at } => {
                    let job = self.job();
                    match self.planning.as_mut() {
                        Some(planning) => {
                            planning.ask(Job::Cells { id: job, at });
                            self.cells_asked.insert(job, id);
                        }
                        None => self.events.push(TravelEvent::Cells { id, cells: None }),
                    }
                }
                TravelRequest::LearnRecalls { id } => {
                    if self.trip.is_some() {
                        self.end(out, input.at.as_ref(), Some("replaced"));
                    }
                    let mut t = Trip::new(
                        id,
                        Purpose::LearnRecalls,
                        TravelTarget::Cell(CellId(0)),
                        TravelAllow::default(),
                        self.now,
                        self.wall,
                    );
                    t.goal = input.at;
                    self.trip = Some(t);
                }
            }
        }
    }

    /// One frame: take up requests, then carry the journey on. Answers what the frame must do.
    pub fn use_time(&mut self, input: &TravelInput<'_>) -> Vec<TravelCommand> {
        self.wall_before = self.wall;
        self.wall = input.wall;
        self.now = input.now;
        if self.character.name != input.character.name {
            // Another character may hold the key.
            self.locked_doors.clear();
        }
        self.character = input.character.clone();
        self.stance = input.stance;
        self.copies.frame(input.idle);
        self.sighted.clone_from(&input.portals);
        self.hand_backs.clone_from(&input.hand_backs);
        self.answer = input.answer;
        if input.too_recent {
            self.portal_from = self.wall + PORTAL_COOLDOWN;
        }
        self.token = match self.trip.as_ref().and_then(|t| t.step.as_ref()) {
            Some(Step::HandBack { hand_back, .. }) => (input.holds)(&hand_back.token),
            _ => None,
        };
        if let Some(w) = input.world.as_deref() {
            self.load_store(w);
        }
        let mut out = Vec::new();
        if let Some(land) = input.land {
            if !self.planning(land, input.store) {
                return out;
            }
        }
        self.take_requests(input, &mut out);
        self.answers(input.at.as_ref(), &mut out);
        if input.player_input && self.trip.is_some() {
            // The player has the controls.
            self.end(&mut out, input.at.as_ref(), Some("interrupted"));
            return out;
        }
        if input.dead && self.trip.is_some() {
            // The character died: the journey ends there.
            self.end(&mut out, input.at.as_ref(), Some("dead"));
            return out;
        }
        let Some(p) = input.at else {
            return out;
        };
        let Some(t) = self.trip.as_mut() else {
            return out;
        };
        let mut jumped = None;
        if let Some(l) = t.last {
            let (a, b) = (global(&p), global(&l));
            let d = hypotf(a.x - b.x, a.y - b.y);
            // A teleport is no walk.
            if d < 30.0 {
                t.stats.walked += d;
            } else {
                jumped = Some(l);
            }
        }
        t.last = Some(p);
        // Taken away while walking: walking into the portal being approached uses it; anything
        // else is waited out and the journey planned again from where the character lands.
        let mut taken = None;
        if let (Some(before), Some(Step::Walk { .. } | Step::Approach { .. })) =
            (jumped, t.step.as_ref())
        {
            // Walking into the portal being approached uses it, and so does walking into any
            // portal the store knows on the way; anything else is waited out.
            let walked_into = |p: &pyreal_navigation::PortalEdge| {
                global_distance(&p.from, &before) < PORTAL_REACH + 3.0
            };
            let known = self
                .portals
                .portals()
                .iter()
                .filter(|e| walked_into(e))
                .min_by(|a, b| {
                    global_distance(&a.from, &before).total_cmp(&global_distance(&b.from, &before))
                })
                .map(|e| PortalSighting {
                    wcid: e.wcid,
                    name: e.name.clone(),
                    position: e.from,
                });
            taken = Some((
                match (&t.step, t.journey.as_ref().and_then(|j| j.legs.get(t.leg))) {
                    (Some(Step::Approach { .. }), Some(Leg::Portal { edge })) => {
                        Awaited::Portal(PortalSighting {
                            wcid: edge.wcid,
                            name: edge.name.clone(),
                            position: edge.from,
                        })
                    }
                    _ => known.map_or(Awaited::Elsewhere, Awaited::WalkedInto),
                },
                before,
            ));
            t.follower = None;
        }
        let (begun, purpose, target) =
            (t.journey.is_none() && t.step.is_none(), t.purpose, t.target);
        if let Some((what, before)) = taken {
            self.release_keys(&mut out);
            let wait = self.wait(what, &before);
            self.set_step(wait);
        }
        if begun {
            // Just begun: find the goal and plan, or start learning recalls.
            match purpose {
                Purpose::LearnRecalls => self.next_recall(&p, &mut out),
                Purpose::Go => match Self::goal_of(target, input) {
                    Some(goal) => {
                        let reach = self.reach_of(target, input);
                        let allow = self.trip.as_mut().map_or(TravelAllow::default(), |t| {
                            t.reach = reach;
                            t.allow
                        });
                        self.ask_trip(&p, goal, allow, &BTreeSet::new(), reach, None, &mut out);
                    }
                    None => self.end(&mut out, Some(&p), Some("no_target")),
                },
            }
            return out;
        }
        if input.fizzled {
            self.fizzled(&p, &mut out);
        }
        if input.too_recent {
            self.portal_too_recent(&p, &mut out);
        }
        if !self.gives_way(&p, input.approach, &mut out) {
            self.trip_frame(&p, input.idle, &mut out);
        }
        out
    }

    /// Whether the journey stands aside for the server's walk to something else: it lets go of its
    /// keys once the walk has the body, and plans its own again from where that ends.
    fn gives_way(
        &mut self,
        p: &Position,
        approach: Approach,
        out: &mut Vec<TravelCommand>,
    ) -> bool {
        let moves = matches!(
            self.trip.as_ref().and_then(|t| t.step.as_ref()),
            Some(
                Step::Walk { .. }
                    | Step::Approach { .. }
                    | Step::HandBack { .. }
                    | Step::Ready { .. }
            )
        );
        if !moves {
            self.server_walk = None;
            return false;
        }
        let over = approach == Approach::Walking && {
            // A frame that took long counts as one second: the body had no chance to walk in it.
            let frame = (self.wall - self.wall_before).clamp(0.0, 1.0);
            let (at, stood) = self
                .server_walk
                .filter(|(at, _)| global_distance(at, p) < SERVER_WALK_STANDS)
                .map_or((*p, 0.0), |(at, stood)| (at, stood + frame));
            self.server_walk = Some((at, stood));
            stood >= SERVER_WALK_OVER
        };
        if approach != Approach::Walking {
            self.server_walk = None;
        }
        match approach {
            // Not even a key let go of: the server would take it for the player walking off.
            Approach::Asked => true,
            Approach::Walking if !over => {
                self.release_keys(out);
                self.gave_way = Some(self.wall);
                if let Some(t) = self.trip.as_mut() {
                    t.escape = None;
                }
                true
            }
            Approach::Unanswered
                if self
                    .gave_way
                    .is_some_and(|at| self.wall - at < APPROACH_ANSWER) =>
            {
                true
            }
            Approach::Unanswered | Approach::None | Approach::Walking => {
                if self.gave_way.take().is_some() {
                    self.replan_leg(p, out);
                }
                false
            }
        }
    }

    /// One frame of carrying the journey out.
    fn trip_frame(&mut self, p: &Position, idle: bool, out: &mut Vec<TravelCommand>) {
        let Some(step) = self.trip.as_ref().and_then(|t| t.step.clone()) else {
            return;
        };
        match step {
            // Standing while the journey is planned.
            Step::Planning { .. } => return,
            Step::Ready { .. } => {
                self.ready(p, out);
                return;
            }
            Step::Ask => {
                match self.answer {
                    Some(true) => {
                        tracing::info!(target: "travel", "the player said yes");
                        if let Some(t) = self.trip.as_mut() {
                            t.confirmed = true;
                            t.step = None;
                        }
                        self.start_leg(p, out);
                    }
                    Some(false) => self.end(out, Some(p), Some("declined")),
                    None => {}
                }
                return;
            }
            Step::HandBack {
                ref hand_back,
                tries,
            } if tries.begun() || global_distance(p, &hand_back.at) <= HAND_BACK_REACH => {
                self.hand_back(p, out);
                return;
            }
            Step::Wait { what, watch } => {
                self.wait_frame(p, idle, &what, &watch, out);
                return;
            }
            Step::Drop { .. } => {
                self.drop_frame(p, out);
                return;
            }
            Step::Approach { portal } => {
                let held = self.trip.as_ref().is_some_and(|t| t.cooldown.held);
                let reach = if held {
                    PORTAL_REACH + 3.0
                } else {
                    PORTAL_REACH
                };
                if global_distance(p, &portal) < reach {
                    self.use_portal(p, &portal, out);
                    return;
                }
                if held {
                    // Moved off while it waited: back to the portal.
                    if let Some(t) = self.trip.as_mut() {
                        t.cooldown.held = false;
                    }
                    self.walk_toward(p, &portal, out);
                }
            }
            _ => {}
        }
        if let Some(until) = self.trip.as_ref().and_then(|t| t.escape) {
            // A side-step or a back-out runs out, then the walk is planned from where it ends.
            if self.now < until {
                return;
            }
            if let Some(t) = self.trip.as_mut() {
                t.escape = None;
            }
            self.replan_leg(p, out);
            return;
        }
        let dirty = self.trip.as_mut().and_then(|t| t.route_dirty.take());
        if let Some(why) = dirty {
            tracing::info!(target: "travel", "replanning round {why}");
            let creature = self.obstacles.iter().any(|o| {
                o.obstacle.kind == ObstacleKind::Creature
                    && why.ends_with(&format!("{:08X}", o.obstacle.id.0))
            });
            if let Some(t) = self.trip.as_mut() {
                if creature {
                    t.stats.creature_replans += 1;
                } else {
                    t.stats.obstacle_replans += 1;
                }
            }
            self.replan_leg(p, out);
        }
        self.follow(p, out);
    }

    fn wait_frame(
        &mut self,
        p: &Position,
        idle: bool,
        what: &Awaited,
        watch: &TeleportWatch,
        out: &mut Vec<TravelCommand>,
    ) {
        let since = watch.since;
        let retry = self.trip.as_ref().is_some_and(|t| t.cooldown.retry);
        let outcome = match watch.update(p, idle, self.wall) {
            // Refused for the delay alone, however late the server said so.
            TeleportOutcome::Refused if retry => TeleportOutcome::Waiting,
            TeleportOutcome::Landed(at) => TeleportOutcome::Landed(at),
            _ if idle
                && matches!(what, Awaited::Portal(s) if self.at_exit_of(s, &watch.before, p)) =>
            {
                TeleportOutcome::Landed(*p)
            }
            o => o,
        };
        // Every ten seconds of waiting, say what the wait sees.
        if ((self.wall - since) / 10.0).floor() > ((self.wall_before - since) / 10.0).floor() {
            tracing::info!(
                target: "travel",
                "waiting {:.0} s: idle {idle}, at {:08X}",
                self.wall - since,
                p.cell.0
            );
        }
        let id = self.trip.as_ref().map_or(0, |t| t.id);
        match outcome {
            TeleportOutcome::Waiting => {
                if let Awaited::Portal(s) = what {
                    if retry && idle && self.wall >= self.portal_from {
                        self.retry_portal(p, s, out);
                    }
                }
            }
            TeleportOutcome::Landed(p) => {
                // Set down somewhere new: a portal no walk reached from where the body was may be
                // a walk away from here.
                if let Some(t) = self.trip.as_mut() {
                    t.unwalkable.clear();
                    t.cooldown = Cooldown::default();
                }
                if matches!(
                    what,
                    Awaited::Portal(_) | Awaited::WalkedInto(_) | Awaited::Elsewhere
                ) {
                    self.portal_from = self.wall + PORTAL_COOLDOWN;
                }
                let t = unix_now();
                let name = self.character.name.clone();
                match what {
                    Awaited::Portal(s) => {
                        tracing::info!(
                            target: "travel",
                            "portal {:?} sent the character to {:08X} {:?}; learned",
                            s.name,
                            p.cell.0,
                            p.frame.origin
                        );
                        self.portals.learn_use(s, &p, t);
                        self.landed_by(copies::By::Portal(s.clone()));
                        // Portal Recall sends a character to where the last portal it used sent it.
                        self.learn_last_portal(&name, s, false, &p);
                        self.events.push(TravelEvent::Learned {
                            id,
                            what: Learned::Portal {
                                name: s.name.clone(),
                                to: p,
                            },
                        });
                        if let Some(trip) = self.trip.as_mut() {
                            trip.stats.portal_uses += 1;
                        }
                    }
                    Awaited::Recall(recall, _) => {
                        tracing::info!(
                            target: "travel",
                            "recall {} sent the character to {:08X} {:?}; learned",
                            recall.word(),
                            p.cell.0,
                            p.frame.origin
                        );
                        self.portals.learn_recall(&name, *recall, &p, t);
                        self.landed_by(copies::By::Recall(name.clone(), *recall));
                        self.events.push(TravelEvent::Learned {
                            id,
                            what: Learned::Recall {
                                recall: *recall,
                                to: p,
                            },
                        });
                        if let Some(trip) = self.trip.as_mut() {
                            trip.stats.recalls += 1;
                            if std::mem::take(&mut trip.leave_stance) && self.stance.magic {
                                out.push(TravelCommand::ToggleCombat);
                            }
                        }
                    }
                    Awaited::WalkedInto(s) => {
                        tracing::info!(
                            target: "travel",
                            "walked into portal {:?}, which sent the character to {:08X} {:?}; \
                             learned, planning again",
                            s.name,
                            p.cell.0,
                            p.frame.origin
                        );
                        self.portals.learn_use(s, &p, t);
                        self.landed_by(copies::By::Portal(s.clone()));
                        self.learn_last_portal(&name, s, false, &p);
                        self.save_store();
                        self.events.push(TravelEvent::Learned {
                            id,
                            what: Learned::Portal {
                                name: s.name.clone(),
                                to: p,
                            },
                        });
                        if let Some(trip) = self.trip.as_mut() {
                            trip.step = None;
                            trip.stats.portal_uses += 1;
                        }
                        self.carry_on(&p, out, Some(format!("walked into portal {}", s.name)));
                        return;
                    }
                    Awaited::HandBack(name) => {
                        tracing::info!(
                            target: "travel",
                            "{name} sent the character to {:08X} {:?}",
                            p.cell.0,
                            p.frame.origin
                        );
                    }
                    Awaited::Elsewhere => {
                        tracing::info!(
                            target: "travel",
                            "taken to {:08X} {:?}; planning again",
                            p.cell.0,
                            p.frame.origin
                        );
                        if let Some(trip) = self.trip.as_mut() {
                            trip.step = None;
                            trip.stats.replans += 1;
                        }
                        self.carry_on(&p, out, Some(String::from("taken elsewhere")));
                        return;
                    }
                }
                self.save_store();
                let purpose = match self.trip.as_mut() {
                    Some(trip) => {
                        trip.step = None;
                        trip.purpose
                    }
                    None => return,
                };
                if purpose == Purpose::LearnRecalls {
                    self.next_recall(&p, out);
                    return;
                }
                if let Some(trip) = self.trip.as_mut() {
                    trip.leg += 1;
                }
                self.start_leg(&p, out);
            }
            TeleportOutcome::Refused => {
                let reason = format!("no teleport within {:.0} s of the use", self.wall - since);
                match what {
                    Awaited::Portal(s) => {
                        tracing::warn!(
                            target: "travel",
                            "portal {:?} refused the character ({reason}); retired",
                            s.name
                        );
                        self.portals.learn_refusal(s, &reason, unix_now());
                        self.save_store();
                        self.events.push(TravelEvent::Learned {
                            id,
                            what: Learned::Refusal {
                                name: s.name.clone(),
                                reason: reason.clone(),
                            },
                        });
                        let Some(trip) = self.trip.as_mut() else {
                            return;
                        };
                        trip.stats.refusals += 1;
                        trip.stats.replans += 1;
                        trip.step = None;
                        trip.cooldown = Cooldown::default();
                        if trip.stats.replans > MAX_REPLANS {
                            self.end(out, Some(p), Some("too_many_replans"));
                            return;
                        }
                        self.carry_on(p, out, Some(format!("portal {} refused", s.name)));
                    }
                    Awaited::Recall(_, way) => self.recall_failed(p, *way, &reason, out),
                    Awaited::HandBack(name) => {
                        tracing::warn!(target: "travel", "{name} sent the character nowhere ({reason})");
                        self.end(out, Some(p), Some("not_sent_on"));
                    }
                    Awaited::WalkedInto(_) | Awaited::Elsewhere => {
                        if let Some(trip) = self.trip.as_mut() {
                            trip.step = None;
                        }
                        self.carry_on(p, out, Some(String::from("taken elsewhere")));
                    }
                }
            }
        }
    }

    /// A cast fizzled: while waiting on a recall spell, cast it again, or give it up after
    /// [`MAX_CASTS`].
    fn fizzled(&mut self, p: &Position, out: &mut Vec<TravelCommand>) {
        let Some(t) = self.trip.as_ref() else { return };
        let Some(Step::Wait {
            what: Awaited::Recall(recall @ Recall::Spell(_), _),
            ..
        }) = t.step.clone()
        else {
            return;
        };
        if t.casts >= MAX_CASTS {
            self.recall_failed(p, way(recall, None), "fizzled", out);
            return;
        }
        tracing::info!(target: "travel", "the cast fizzled; casting again");
        self.set_step(Step::Ready {
            recall,
            item: None,
            since: self.wall,
            wielded: true,
            toggled: false,
        });
    }

    /// The server refused the portal being waited for because the last teleport was too recent: it
    /// is used again when the delay is over. Refused so [`TOO_SOON_MOST`] times, the journey ends
    /// saying so, and nothing is kept against the portal.
    fn portal_too_recent(&mut self, p: &Position, out: &mut Vec<TravelCommand>) {
        self.portal_from = self.wall + PORTAL_COOLDOWN;
        let Some(t) = self.trip.as_mut() else {
            return;
        };
        let Some(Step::Wait {
            what: Awaited::Portal(s),
            ..
        }) = &t.step
        else {
            return;
        };
        // A portal both touched and used is refused twice.
        if t.cooldown.retry {
            return;
        }
        t.cooldown.refused += 1;
        if t.cooldown.refused >= TOO_SOON_MOST {
            tracing::warn!(target: "travel", "portal {:?} is still too soon after a teleport", s.name);
            self.end(out, Some(p), Some("teleported_too_recently"));
            return;
        }
        tracing::info!(
            target: "travel",
            "portal {:?} is too soon after a teleport; using it again in {PORTAL_COOLDOWN} s",
            s.name
        );
        t.cooldown.retry = true;
    }

    /// Use the portal `s` again, the delay after the last teleport over.
    fn retry_portal(&mut self, p: &Position, s: &PortalSighting, out: &mut Vec<TravelCommand>) {
        if let Some(t) = self.trip.as_mut() {
            t.cooldown.retry = false;
        }
        let Some(seen) = self
            .portal_near(&s.position, 2.0, self.is_sender(s))
            .cloned()
        else {
            if let Some(t) = self.trip.as_mut() {
                t.step = None;
            }
            self.carry_on(p, out, Some(format!("lost sight of portal {}", s.name)));
            return;
        };
        tracing::info!(target: "travel", "using portal {:?} again", s.name);
        out.push(TravelCommand::Use(seen.id));
        let wait = self.wait(Awaited::Portal(seen.sighting), p);
        self.set_step(wait);
    }

    /// The class of the portal the journey's current leg goes through: an object of that class
    /// is the portal whatever its kind, as one that sends by a spell when used is a creature.
    /// `None` for a listed person ([`Self::senders_near`]).
    #[must_use]
    pub fn portal_class_on_the_way(&self) -> Option<u32> {
        let t = self.trip.as_ref()?;
        match t.journey.as_ref()?.legs.get(t.leg)? {
            Leg::Portal { edge } if !edge.is_sender() => edge.wcid,
            _ => None,
        }
    }

    /// The person the journey's current leg talks to, to be sent on.
    fn sender_on_the_way(&self) -> Option<&pyreal_navigation::PortalEdge> {
        let t = self.trip.as_ref()?;
        match t.journey.as_ref()?.legs.get(t.leg)? {
            Leg::Portal { edge } if edge.is_sender() => Some(edge),
            _ => None,
        }
    }

    /// Use the portal standing at `portal`, or learn that none stands there.
    fn use_portal(&mut self, p: &Position, portal: &Position, out: &mut Vec<TravelCommand>) {
        self.release_keys(out);
        if let Some(t) = self.trip.as_mut() {
            t.follower = None;
            // Before the server takes it, and before a portal at the last one's exit may be in
            // sight at all.
            let wait = self.portal_from - self.wall;
            if wait > 0.0 {
                if !std::mem::replace(&mut t.cooldown.held, true) {
                    tracing::info!(
                        target: "travel",
                        "at the next portal {wait:.1} s before the server takes another"
                    );
                }
                return;
            }
            t.cooldown.held = false;
        }
        let sender = self.sender_on_the_way().cloned();
        let seen = self
            .portal_near(portal, SENDER_STANDS, sender.is_some())
            .cloned();
        let Some(seen) = seen else {
            let (sighting, why) = match sender {
                Some(e) => {
                    let why = format!("{} is not there", e.name);
                    (
                        PortalSighting {
                            wcid: e.wcid,
                            name: e.name,
                            position: e.from,
                        },
                        why,
                    )
                }
                None => (
                    PortalSighting {
                        wcid: None,
                        name: String::from("Portal"),
                        position: *portal,
                    },
                    String::from("no portal stands there"),
                ),
            };
            tracing::warn!(
                target: "travel",
                "{why}, at {:?}; retired",
                portal.frame.origin
            );
            self.portals.learn_refusal(&sighting, &why, unix_now());
            self.save_store();
            if let Some(t) = self.trip.as_mut() {
                t.stats.refusals += 1;
                t.step = None;
            }
            self.plan_trip(p, out, Some(why));
            return;
        };
        tracing::info!(
            target: "travel",
            "using portal {:?} {:08X}",
            seen.sighting.name,
            seen.id.0
        );
        out.push(TravelCommand::Use(seen.id));
        let wait = self.wait(Awaited::Portal(seen.sighting), p);
        self.set_step(wait);
    }

    /// Plan the current walking leg again from `p`.
    fn replan_leg(&mut self, p: &Position, out: &mut Vec<TravelCommand>) {
        match self.trip.as_ref().and_then(|t| t.step.clone()) {
            Some(Step::Walk { target, .. }) => self.walk_toward(p, &target, out),
            Some(Step::Approach { portal }) => self.walk_toward(p, &portal, out),
            Some(Step::HandBack { hand_back, .. }) => self.walk_toward(p, &hand_back.at, out),
            _ => {}
        }
    }

    /// Halfway along a route that ends at a window's edge, or at a goal a walk through several
    /// goes on from, ask for the route on from its end, so it is there when the body is.
    fn ask_ahead(&mut self) {
        let Some(t) = self.trip.as_ref() else { return };
        let (Some(Step::Walk { target, last }), Some(f), None) =
            (t.step.as_ref(), t.follower.as_ref(), t.ahead.as_ref())
        else {
            return;
        };
        // On from a window's edge to the same goal; or, at the journey's last walk, on to the
        // next place a walk through several goes to.
        let on = if *last {
            let final_leg = t.journey.as_ref().is_none_or(|j| t.leg + 1 >= j.legs.len());
            match t.then.front() {
                Some(next) if final_leg => *next,
                _ => return,
            }
        } else {
            *target
        };
        let w = &f.path().waypoints;
        if f.next_waypoint() * 2 < w.len() {
            return;
        }
        let Some(end) = w.last().map(|w| w.position) else {
            return;
        };
        let id = self.job();
        let Some(planning) = self.planning.as_mut() else {
            return;
        };
        planning.ask(Job::Route {
            id,
            from: end,
            to: Goal::Place(on),
            reach: None,
            snap: Some(6.0),
            from_snap: None,
            floor: false,
        });
        if let Some(t) = self.trip.as_mut() {
            t.ahead = Some((id, None));
        }
    }

    /// A journey that ends when stuck, looked at as RynthAi's `UpdateWatchdog` looks: every
    /// [`WATCH_SECS`], whether the body moved [`WATCH_METRES`] since the last look with the forward
    /// key held. `true` when it did not, and the journey has ended `stuck`.
    fn watchdog(&mut self, p: &Position, out: &mut Vec<TravelCommand>) -> bool {
        let (now, forward) = (self.now, self.forward);
        let Some(t) = self.trip.as_mut().filter(|t| t.allow.ends_when_stuck) else {
            return false;
        };
        match t.watch {
            Some((_, next)) if now < next => false,
            // Not followed for a while (a portal, a recall): a new look from here.
            Some((_, next)) if now - next > WATCH_SECS => {
                t.watch = Some((*p, now + WATCH_SECS));
                false
            }
            Some((at, _)) => {
                t.watch = Some((*p, now + WATCH_SECS));
                let (a, b) = (global(&at), global(p));
                let moved = hypotf(b.x - a.x, b.y - a.y);
                if forward && moved < WATCH_METRES {
                    tracing::info!(
                        target: "travel",
                        "stuck at {:08X} {:?}: moved {moved:.2} m in {WATCH_SECS:.0} s; the walk ends for its owner to get unstuck",
                        p.cell.0,
                        p.frame.origin
                    );
                    t.stats.stuck += 1;
                    self.end(out, Some(p), Some("stuck"));
                    return true;
                }
                false
            }
            None => {
                t.watch = Some((*p, now + WATCH_SECS));
                false
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn follow(&mut self, p: &Position, out: &mut Vec<TravelCommand>) {
        self.ask_ahead();
        if self.watchdog(p, out) {
            return;
        }
        let now = self.now;
        let wall = self.wall;
        let Some(t) = self.trip.as_mut() else { return };
        let Some(f) = t.follower.as_mut() else { return };
        let facing = pyreal_primitives::frame::get_heading(&p.frame);
        let steer = f.update(p, facing, now);
        if !matches!(steer, Steer::OpenDoor(d) if t.at_locked.is_some_and(|(at, _)| at == d)) {
            t.at_locked = None;
        }
        match steer {
            Steer::Arrived => {
                t.follower = None;
                match t.step.clone() {
                    Some(Step::Walk { target, last }) => {
                        if last {
                            t.leg += 1;
                            self.start_leg(p, out);
                        } else {
                            // At a window's edge: on by the route asked for on the way here.
                            match t.ahead.take() {
                                Some((_, Some(Ok((path, last))))) => self.follow_route(path, last),
                                Some((job, None)) => {
                                    self.release_keys(out);
                                    if let Some(t) = self.trip.as_mut() {
                                        t.walking = Some((job, target));
                                    }
                                }
                                _ => self.walk_toward(p, &target, out),
                            }
                        }
                    }
                    Some(Step::Approach { portal }) => {
                        if global_distance(p, &portal) < PORTAL_REACH + 3.0 {
                            self.use_portal(p, &portal, out);
                        } else {
                            self.walk_toward(p, &portal, out);
                        }
                    }
                    Some(Step::HandBack { hand_back, .. }) => {
                        if global_distance(p, &hand_back.at) < HAND_BACK_REACH + 3.0 {
                            self.hand_back(p, out);
                        } else {
                            self.walk_toward(p, &hand_back.at, out);
                        }
                    }
                    _ => {}
                }
            }
            Steer::Stuck { .. } if t.allow.ends_when_stuck => {
                // Its owner gets it unstuck when the watchdog says so: here it only plans again
                // from where it stands, as often as it takes.
                t.stats.replans += 1;
                self.replan_leg(p, out);
            }
            Steer::Stuck { waypoint } => {
                let toward = f.path().waypoints.get(waypoint).map(|w| w.position);
                t.stats.stuck += 1;
                // At a spot not stopped at before it jumps, then steps aside to the right and the
                // left and backs out, each away from the portals, then plans again from there.
                let here = global(p);
                let n = match t.snags.iter_mut().find(|(q, _)| {
                    let g = global(q);
                    hypotf(g.x - here.x, g.y - here.y) < SNAG_NEAR && (g.z - here.z).abs() < 3.0
                }) {
                    Some((_, n)) => {
                        *n += 1;
                        *n
                    }
                    None => {
                        t.snags.push((*p, 1));
                        1
                    }
                };
                let portals: Vec<Position> = self
                    .obstacles
                    .iter()
                    .filter(|o| o.obstacle.kind == ObstacleKind::Portal)
                    .map(|o| o.obstacle.position)
                    .collect();
                let burst = toward.and_then(|w| {
                    let o = *BURSTS.get(usize::try_from(n).ok()?.checked_sub(2)?)?;
                    Some(escape_heading(p, &w, o, &portals))
                });
                match (n, burst) {
                    (1, _) | (_, Some(None)) => {
                        tracing::info!(
                            target: "travel",
                            "stuck at {:08X} {:?}: jumping",
                            p.cell.0,
                            p.frame.origin
                        );
                        out.push(TravelCommand::Jump);
                        return;
                    }
                    (_, Some(Some(heading))) => {
                        tracing::info!(
                            target: "travel",
                            "stuck at {:08X} {:?}: stepping {heading:.0}°",
                            p.cell.0,
                            p.frame.origin
                        );
                        t.escape = Some(now + BURST_SECS);
                        if self.turning.is_some() {
                            out.push(TravelCommand::Turn(None));
                            self.turning = None;
                        }
                        out.push(TravelCommand::Face(heading));
                        if !self.forward {
                            out.push(TravelCommand::Forward(true));
                            self.forward = true;
                        }
                        return;
                    }
                    _ => {}
                }
                // Where the body stopped is no way through, whatever the floor says: the route is
                // planned again round it.
                if let (Some(planning), Some(toward)) = (self.planning.as_mut(), toward) {
                    planning.ask(Job::Block { at: *p, toward });
                }
                let give_up = t.stats.replans >= MAX_REPLANS;
                let remembers = t.allow.remembers_creatures;
                if !give_up {
                    t.stats.replans += 1;
                }
                tracing::warn!(
                    target: "travel",
                    "stuck at {:08X} {:?} facing {:.0} on the way to waypoint {waypoint}; \
                     near: {:?}",
                    p.cell.0,
                    p.frame.origin,
                    pyreal_primitives::frame::get_heading(&p.frame),
                    self.near(p, 4.0)
                );
                if remembers {
                    self.stopped_by_a_creature(p, toward.as_ref());
                }
                if give_up {
                    self.end(out, Some(p), Some("stuck"));
                    return;
                }
                self.replan_leg(p, out);
            }
            Steer::OpenDoor(door) => {
                let open = self.obstacles.iter().any(|o| {
                    o.obstacle.id == door && o.obstacle.kind == ObstacleKind::Door(DoorState::Open)
                });
                // One who opens it is talked to instead, whatever the door itself answered.
                let person = self.door_openers.get(&door.0).copied();
                let remembered = self
                    .locked_doors
                    .get(&door.0)
                    .is_some_and(|at| wall - at <= DOOR_REMEMBERED);
                let answered = person.is_none() && (remembered || t.lock_answers.contains(&door.0));
                let wait = if person.is_some() {
                    DOOR_PERSON_WAIT
                } else {
                    DOOR_WAIT
                };
                let used = t
                    .door
                    .filter(|(d, ..)| *d == door)
                    .map(|(_, since, tries)| (since, tries));
                // One its owner may unlock is stood at, and used by no one else meanwhile.
                let since = t.at_locked.map_or(wall, |(_, since)| since);
                if !open
                    && (answered || t.at_locked.is_some())
                    && t.unlocks
                    && !t.unlock_failed.contains(&door.0)
                    && wall - since < DOOR_UNLOCK_WAIT
                {
                    t.at_locked = Some((door, since));
                    if self.forward {
                        out.push(TravelCommand::Forward(false));
                        self.forward = false;
                    }
                    return;
                }
                t.at_locked = None;
                match at_door(open, answered, used, wait, wall) {
                    AtDoor::Through => {
                        tracing::info!(target: "travel", "door {:08X} is open", door.0);
                        f.door_opened();
                        t.door = None;
                    }
                    AtDoor::Wait => {}
                    AtDoor::Locked | AtDoor::Blocked => {
                        if answered {
                            t.lock_answers.insert(door.0);
                            tracing::warn!(
                                target: "travel",
                                "door {:08X} is locked, the server says; planning round it",
                                door.0
                            );
                        } else {
                            tracing::warn!(
                                target: "travel",
                                "door {:08X} did not open after {DOOR_TRIES} uses; planning round it for now",
                                door.0
                            );
                        }
                        t.door = None;
                        t.locked.insert(door.0);
                        t.route_dirty = None;
                        t.stats.replans += 1;
                        let list = std::mem::take(&mut self.obstacles);
                        self.set_obstacles(list, Some(p));
                        self.replan_leg(p, out);
                    }
                    AtDoor::Use => {
                        let tries = used.map_or(0, |(_, n)| n) + 1;
                        t.door = Some((door, wall, tries));
                        if tries == 1 {
                            tracing::info!(target: "travel", "opening door {:08X}", door.0);
                            t.stats.doors += 1;
                            let (id, index) = (t.id, t.leg);
                            let at = self
                                .obstacles
                                .iter()
                                .find(|o| o.obstacle.id == door)
                                .map_or(*p, |o| o.obstacle.position);
                            self.events.push(TravelEvent::Leg {
                                id,
                                index,
                                leg: TravelLeg::Door { object: door, at },
                            });
                        } else {
                            tracing::info!(
                                target: "travel",
                                "door {:08X} has not opened; using it again ({tries} of {DOOR_TRIES})",
                                door.0
                            );
                        }
                        if self.forward {
                            out.push(TravelCommand::Forward(false));
                            self.forward = false;
                        }
                        out.push(TravelCommand::Use(person.unwrap_or(door)));
                    }
                }
            }
            Steer::Go {
                forward: go,
                turn,
                face,
                ..
            } => {
                if turn != self.turning {
                    out.push(TravelCommand::Turn(turn));
                    self.turning = turn;
                }
                if let Some(heading) = face {
                    out.push(TravelCommand::Face(heading));
                }
                if go != self.forward {
                    out.push(TravelCommand::Forward(go));
                    self.forward = go;
                }
            }
        }
    }
}

impl Trip {
    fn new(
        id: u64,
        purpose: Purpose,
        target: TravelTarget,
        allow: TravelAllow,
        now: f64,
        wall: f64,
    ) -> Self {
        Self {
            id,
            purpose,
            target,
            goal: None,
            reach: None,
            allow,
            journey: None,
            view: Vec::new(),
            leg: 0,
            step: None,
            follower: None,
            door: None,
            locked: BTreeSet::new(),
            lock_answers: BTreeSet::new(),
            tried_again: BTreeSet::new(),
            unlocks: false,
            at_locked: None,
            unlock_failed: BTreeSet::new(),
            drop_replanned: false,
            cooldown: Cooldown::default(),
            disabled: BTreeSet::new(),
            unwalkable: Vec::new(),
            route_dirty: None,
            turned_from: BTreeMap::new(),
            stopped_by: Vec::new(),
            stats: TripStats::default(),
            started: now,
            started_wall: wall,
            last: None,
            leave_stance: false,
            casts: 0,
            confirmed: false,
            walking: None,
            unblocked: false,
            ahead: None,
            then: std::collections::VecDeque::new(),
            snags: Vec::new(),
            escape: None,
            watch: None,
        }
    }
}

/// The heading a walk stopped at `p` on its way to `toward` steps on, `offset` degrees off the
/// heading there: that one, else the first of the others, that keeps [`PORTAL_KEEP_OUT`] from
/// every portal on its level (or no nearer than the body is); `None` when none does.
fn escape_heading(
    p: &Position,
    toward: &Position,
    offset: f32,
    portals: &[Position],
) -> Option<f32> {
    let (here, to) = (global(p), global(toward));
    let base =
        pyreal_primitives::num::math::atan2(f64::from(to.x - here.x), f64::from(to.y - here.y))
            .to_degrees();
    std::iter::once(offset)
        .chain(
            BURST_FALLBACKS
                .into_iter()
                .filter(|o| (o - offset).abs() > 1e-3),
        )
        .find_map(|o| {
            #[allow(clippy::cast_possible_truncation)]
            let h = (base as f32 + o).rem_euclid(360.0);
            let r = f64::from(h).to_radians();
            #[allow(clippy::cast_possible_truncation)]
            let (dx, dy) = (
                pyreal_primitives::num::math::sin(r) as f32 * BURST_LENGTH,
                pyreal_primitives::num::math::cos(r) as f32 * BURST_LENGTH,
            );
            let clear = portals.iter().all(|q| {
                let g = global(q);
                let now = hypotf(g.x - here.x, g.y - here.y);
                let (vx, vy) = (g.x - here.x, g.y - here.y);
                let t = ((vx * dx + vy * dy) / (BURST_LENGTH * BURST_LENGTH)).clamp(0.0, 1.0);
                let off = hypotf(vx - dx * t, vy - dy * t);
                (g.z - here.z).abs() >= 3.0 || off >= PORTAL_KEEP_OUT.min(now) - 0.05
            });
            clear.then_some(h)
        })
}

/// A walk to `to` as shown: its route's corners, with each door on the way a leg of its own.
fn walk_legs(to: Position, path: Option<&NavPath>) -> Vec<TravelLeg> {
    let Some(path) = path else {
        return vec![TravelLeg::Walk {
            to,
            path: Vec::new(),
        }];
    };
    let mut out = Vec::new();
    let mut corners = Vec::new();
    for w in &path.waypoints {
        corners.push(w.position);
        if let Some(WaypointAction::OpenDoor(object)) = w.action {
            out.push(TravelLeg::Walk {
                to: w.position,
                path: std::mem::take(&mut corners),
            });
            out.push(TravelLeg::Door {
                object,
                at: w.position,
            });
            corners.push(w.position);
        }
    }
    out.push(TravelLeg::Walk { to, path: corners });
    out
}

/// A journey in a line, for the log.
fn describe(j: &Journey) -> String {
    j.legs
        .iter()
        .map(|l| match l {
            Leg::Walk { to } => format!("walk to {:08X}", to.cell.0),
            Leg::Portal { edge } => format!(
                "portal {:?} ({:?}) to {:?}",
                edge.name,
                edge.source,
                edge.to.map(|t| t.cell)
            ),
            Leg::Teleport { teleport } => format!(
                "recall {:?} ({}) to {:08X}",
                teleport.name,
                teleport.recall.word(),
                teleport.to.cell.0
            ),
            Leg::HandBack { hand_back } => format!(
                "hand the {:?} back to {:?} to {:08X}",
                hand_back.token, hand_back.name, hand_back.to.cell.0
            ),
            Leg::Drop { drop } => format!(
                "drop {:.1} m from {:08X} to {:08X}",
                drop.height, drop.stand.cell.0, drop.land.cell.0
            ),
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// The place the most steps from `start` across the region's walkable places.
#[must_use]
pub fn farthest_by_walking(region: &pyreal_navigation::Region, start: u32) -> u32 {
    let mut seen = std::collections::HashSet::from([start]);
    let mut frontier = vec![start];
    let mut last = start;
    while !frontier.is_empty() {
        let mut next = Vec::new();
        for i in frontier {
            last = i;
            for j in region.neighbours(i) {
                if seen.insert(j) {
                    next.push(j);
                }
            }
        }
        frontier = next;
    }
    last
}

/// The longest step a journey's shown way takes between two places along a planned walk,
/// metres: a long straight stretch of a route is shown as places this far apart at most, so what
/// draws the way never takes the stretch for a jump (a step past a portal or a recall).
pub const WAY_STEP: f32 = 10.0;

/// `points`, a walk's corners, with places put in along each stretch longer than [`WAY_STEP`]
/// so no step between two of them is longer.
fn in_short_steps(points: impl IntoIterator<Item = Position>) -> Vec<Position> {
    let mut out: Vec<Position> = Vec::new();
    for p in points {
        if let Some(a) = out.last().copied() {
            let (ga, gb) = (pyreal_navigation::global(&a), pyreal_navigation::global(&p));
            let step = hypotf(gb.x - ga.x, gb.y - ga.y);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            // LINT-OK: a count of steps along one stretch of a walk.
            let pieces = (step / WAY_STEP).ceil().max(1.0) as u32;
            for i in 1..pieces {
                #[allow(clippy::cast_precision_loss)]
                let f = i as f32 / pieces as f32;
                out.push(along(
                    &a,
                    Vec3::new((gb.x - ga.x) * f, (gb.y - ga.y) * f, (gb.z - ga.z) * f),
                ));
            }
        }
        out.push(p);
    }
    out
}

/// `p` moved by `d` metres (east, north, up): outdoors in whichever landblock and cell that
/// falls in, indoors in `p`'s own cell.
fn along(p: &Position, d: Vec3) -> Position {
    /// A landblock's side, metres.
    const BLOCK: f32 = 192.0;
    let mut q = *p;
    let (x, y) = (q.frame.origin.x + d.x, q.frame.origin.y + d.y);
    q.frame.origin = Vec3::new(x, y, q.frame.origin.z + d.z);
    if q.cell.0 & 0xFFFF >= 0x100 {
        return q;
    }
    let (bx, by) = ((q.cell.0 >> 24) as f32, ((q.cell.0 >> 16) & 0xFF) as f32);
    let (dx, dy) = ((x / BLOCK).floor(), (y / BLOCK).floor());
    let (nx, ny) = (bx + dx, by + dy);
    if !(0.0..=255.0).contains(&nx) || !(0.0..=255.0).contains(&ny) {
        return q;
    }
    let (lx, ly) = (x - dx * BLOCK, y - dy * BLOCK);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    // LINT-OK: landblock and cell numbers, checked in range above.
    {
        let index = ((lx / 24.0) as u32).min(7) * 8 + ((ly / 24.0) as u32).min(7) + 1;
        q.cell = CellId((nx as u32) << 24 | (ny as u32) << 16 | index);
    }
    q.frame.origin = Vec3::new(lx, ly, q.frame.origin.z);
    q
}

/// The one of `senders` called `name` listed nearest `at`, within [`SENDER_STANDS`].
#[must_use]
pub fn sender_at<'a>(
    senders: &[&'a pyreal_navigation::PortalEdge],
    name: &str,
    at: &Position,
) -> Option<&'a pyreal_navigation::PortalEdge> {
    senders
        .iter()
        .filter(|e| e.name.eq_ignore_ascii_case(name))
        .map(|e| (global_distance(&e.from, at), *e))
        .filter(|(d, _)| *d < SENDER_STANDS)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, e)| e)
}

#[cfg(test)]
#[path = "travel/senders_tests.rs"]
mod senders_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// A new folder of the test's own under the system's temporary folder.
    fn new_folder(kind: &str) -> PathBuf {
        for n in 0u32.. {
            let dir = std::env::temp_dir().join(format!(
                "pyreal-travel-store-{kind}-{}-{n}",
                std::process::id()
            ));
            match std::fs::create_dir(&dir) {
                Ok(()) => return dir,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("a scratch folder: {e}"),
            }
        }
        unreachable!("a free folder name")
    }

    const STORE_WORLD: &str = "Here@127.0.0.1:9000";

    fn travel_in(dir: &Path) -> Travel {
        let mut t = Travel::new(StoreFiles {
            dir: Some(dir.to_path_buf()),
            prefix: String::from("navigation-"),
        });
        t.load_store(STORE_WORLD);
        t
    }

    fn portals_file(dir: &Path) -> PathBuf {
        dir.join(format!("navigation-{}.tsv", file_name(STORE_WORLD)))
    }

    /// The character uses portal `n` in landblock `block`, and the store is saved.
    fn learn(t: &mut Travel, n: u32, block: u32) {
        let at = |x: f32| {
            Position::new(
                CellId(block << 16 | 0x0011),
                Frame::new(Vec3::new(x, 20.0, 0.0), Quat::IDENTITY),
            )
        };
        let portal = PortalSighting {
            wcid: Some(1000 + n),
            name: format!("Portal {n}"),
            position: at(40.0),
        };
        t.portals.learn_use(&portal, &at(150.0), 100);
        t.save_store();
    }

    fn portal_names(t: &Travel) -> Vec<String> {
        let mut names: Vec<String> = t.store().portals().iter().map(|e| e.name.clone()).collect();
        names.sort();
        names
    }

    /// A portal store of a later format, and damaged ones (a line that does not read before the
    /// last, and not text at all), are left byte for byte after the session learns portals and
    /// saves; the session still knows what it learned.
    #[test]
    fn a_store_file_that_does_not_read_is_left_byte_for_byte_and_the_session_keeps_what_it_learns()
    {
        let cases: [(&str, &[u8]); 3] = [
            (
                "later",
                b"dereth-navigation-store\t99\nworld\tHere\nsomething later\n",
            ),
            (
                "damaged",
                b"dereth-navigation-store\t1\nworld\tHere\nportal\tbroken\nportal\tlearned\t1001\tPortal",
            ),
            ("not-text", b"\xFF\xFE\x00not text\x00"),
        ];
        for (kind, portals) in cases {
            let dir = new_folder(kind);
            std::fs::write(portals_file(&dir), portals).expect("the portal store");
            let mut t = travel_in(&dir);
            learn(&mut t, 1, 0xA9B4);
            learn(&mut t, 2, 0xA9B5);
            assert_eq!(
                std::fs::read(portals_file(&dir)).expect("read"),
                portals,
                "{kind}: the portal store is as it was"
            );
            assert_eq!(portal_names(&t), ["Portal 1", "Portal 2"], "{kind}");
            std::fs::remove_dir_all(&dir).expect("cleared");
        }
    }

    /// A store whose last line was cut off part way, even inside a character, is read up to that
    /// line, and the next save writes it whole again with what was learned since.
    #[test]
    fn a_store_whose_last_line_was_cut_short_is_read_without_it() {
        let dir = new_folder("cut");
        let mut first = travel_in(&dir);
        learn(&mut first, 1, 0xA9B4);
        let whole = std::fs::read(portals_file(&dir)).expect("the store");
        let mut cut = whole.clone();
        cut.extend_from_slice("portal\tlearned\t1002\tPort\u{e9}".as_bytes());
        cut.pop();
        std::fs::write(portals_file(&dir), &cut).expect("cut short");
        let mut t = travel_in(&dir);
        assert_eq!(portal_names(&t), ["Portal 1"]);
        learn(&mut t, 3, 0xA9B6);
        let again = travel_in(&dir);
        assert_eq!(portal_names(&again), ["Portal 1", "Portal 3"]);
        std::fs::remove_dir_all(&dir).expect("cleared");
    }

    /// Two clients on the same world, each saving what it learns: neither writes over what the
    /// other saved, and a client started after both reads all of it.
    #[test]
    fn two_clients_on_one_world_keep_what_each_other_saved() {
        let dir = new_folder("two");
        let mut a = travel_in(&dir);
        let mut b = travel_in(&dir);
        learn(&mut a, 1, 0xA9B4);
        learn(&mut b, 2, 0xA9B5);
        learn(&mut a, 3, 0xA9B6);
        let later = travel_in(&dir);
        assert_eq!(portal_names(&later), ["Portal 1", "Portal 2", "Portal 3"]);
        std::fs::remove_dir_all(&dir).expect("cleared");
    }

    #[test]
    fn a_world_name_becomes_a_safe_file_name() {
        assert_eq!(
            file_name("Navigation proof@127.0.0.1:19340"),
            "Navigation_proof_127_0_0_1_19340"
        );
    }

    #[test]
    fn a_published_table_is_the_servers_knowledge_in_every_world_store_and_never_saved() {
        let mut t = Travel::new(StoreFiles::default());
        let text = "dereth-navigation-store\t1\nworld\tW\n\
            portal\tpublished\t2068\tDrudge Hideout\t0xA9B30002 5.4 29.5 94.0\t0x019E0114 10.0 -40.0 0.0\t0\t0\t0\t-\t-\t-\n\
            portal\thint\t1\tOther\t0xA9B30002 50.0 29.5 94.0\t0x019E0114 10.0 -40.0 0.0\t0\t0\t0\t-\t-\t-\n";
        assert_eq!(t.set_published(text), Ok(1), "only the published edges");
        t.load_store("A world");
        let store = t.store();
        assert_eq!(store.portals().len(), 1);
        assert_eq!(store.portals()[0].source, EdgeSource::Published);
        assert_eq!(store.routable(None).len(), 1);
        // What is saved for the world is what the character learned, nothing more.
        assert!(store
            .without(EdgeSource::Hint)
            .without(EdgeSource::Published)
            .portals()
            .is_empty());
        assert!(t.set_published("not a store").is_err());
    }

    #[test]
    fn a_forgotten_published_table_is_in_no_world_store_and_the_next_one_is() {
        let mut t = Travel::new(StoreFiles::default());
        let table = |name: &str| {
            format!(
                "dereth-navigation-store\t1\nworld\tW\n\
                portal\tpublished\t2068\t{name}\t0xA9B30002 5.4 29.5 94.0\t0x019E0114 10.0 -40.0 0.0\t0\t0\t0\t-\t-\t-\n"
            )
        };
        assert_eq!(t.set_published(&table("Drudge Hideout")), Ok(1));
        t.load_store("New Dereth@10.0.0.1:9000");
        assert_eq!(t.store().portals().len(), 1);
        t.forget_published();
        assert!(
            t.store().portals().is_empty(),
            "gone from the world it was in"
        );
        t.load_store("Retail@10.0.0.2:9000");
        assert!(t.store().portals().is_empty(), "and in no world after");
        assert_eq!(t.set_published(&table("Glenden Wood")), Ok(1));
        assert_eq!(t.store().portals()[0].name, "Glenden Wood");
        // Back to the same world: only the table taken since.
        t.forget_published();
        assert_eq!(t.set_published(&table("Holtburg")), Ok(1));
        let names: Vec<&str> = t
            .store()
            .portals()
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(names, ["Holtburg"]);
    }

    /// A world whose server publishes nothing has its server's portal list as hints, Far Claw
    /// Villas' among them; a published table puts them out, its portals told what they are by
    /// the list, and forgetting it brings them back.
    #[test]
    fn a_world_that_publishes_no_table_has_its_servers_portal_list_until_it_publishes_one() {
        use pyreal_navigation::{PortalWorld, Trait};
        let mut t = Travel::new(StoreFiles::default());
        t.load_store("DreamWeave@play.example.org:9000#player");
        assert!(t.store().portals().is_empty(), "no server yet");
        t.note_server(Some(PortalWorld::Eor));
        let hints = |t: &Travel| {
            t.store()
                .portals()
                .iter()
                .filter(|e| e.source == EdgeSource::Hint)
                .count()
        };
        // As many as the store holds of the list: a portal it lists twice at one spot is one.
        let mut once = PortalStore::new("");
        once.merge(
            pyreal_navigation::portal_list(PortalWorld::Eor)
                .iter()
                .cloned(),
        );
        let list = once.portals().len();
        once.merge(
            pyreal_navigation::sender_list(PortalWorld::Eor)
                .iter()
                .cloned(),
        );
        let era = once.portals().len();
        assert_eq!(hints(&t), era);
        assert!(t
            .store()
            .routable(Some(60))
            .iter()
            .any(|e| e.name == "Far Claw Villas Portal"));
        let table = "dereth-navigation-store\t1\nworld\tW\n\
            portal\tpublished\t2068\tDrudge Hideout\t0xA9B30002 5.4 29.5 94.0\t0x019E0114 10.0 -40.0 0.0\t0\t0\t0\t-\t-\t-\n";
        assert_eq!(t.set_published(table), Ok(1));
        let senders = pyreal_navigation::sender_list(PortalWorld::Eor).len();
        assert_eq!(hints(&t), senders, "the server's table and the people");
        let table = t.store().portals().iter();
        let mut table = table.filter(|e| e.source == EdgeSource::Published);
        assert_eq!(
            table.next().expect("the Drudge Hideout").traits,
            [Trait::LeadsAmongMonsters { low: 8, high: 15 }],
            "the Drudge Hideout leads among monsters, as the list says"
        );
        t.forget_published();
        assert_eq!(hints(&t), era);
        assert!(era > list, "the people the portal list leaves out");
        t.note_server(None);
        assert_eq!(hints(&t), 0);
    }

    /// Each account keeps the portals it learns; its first store begins from the world's shared
    /// file, less the portals refused there.
    #[test]
    fn each_account_learns_its_own_portals_begun_from_the_worlds_shared_file() {
        let dir = new_folder("accounts");
        let mut shared = travel_in(&dir);
        learn(&mut shared, 1, 0xA9B4);
        let refused = PortalSighting {
            wcid: Some(1002),
            name: String::from("Portal 2"),
            position: Position::new(
                CellId(0xA9B5_0011),
                Frame::new(Vec3::new(40.0, 20.0, 0.0), Quat::IDENTITY),
            ),
        };
        shared.portals.learn_use(&refused, &refused.position, 100);
        shared
            .portals
            .learn_refusal(&refused, "You must complete a quest.", 101);
        shared.save_store();
        let account = |name: &str| {
            let mut t = Travel::new(StoreFiles {
                dir: Some(dir.clone()),
                prefix: String::from("navigation-"),
            });
            t.load_store(&account_world(STORE_WORLD, name));
            t
        };
        let mut alpha = account("Alpha");
        assert_eq!(portal_names(&alpha), ["Portal 1"]);
        learn(&mut alpha, 3, 0xA9B6);
        assert!(dir
            .join(format!(
                "navigation-{}.tsv",
                file_name(&account_world(STORE_WORLD, "alpha"))
            ))
            .exists());
        assert_eq!(portal_names(&account("ALPHA")), ["Portal 1", "Portal 3"]);
        assert_eq!(portal_names(&account("Beta")), ["Portal 1"]);
        std::fs::remove_dir_all(&dir).expect("cleared");
    }

    /// A portal a plugin's route uses outside a journey is learned in the account's own file once
    /// the character comes out of portal space somewhere else, with the character's Portal Recall.
    /// A use that never reaches portal space learns nothing, and the portal's own refusal retires
    /// it.
    #[test]
    fn a_routes_portal_use_is_learned_in_the_accounts_file() {
        let dir = new_folder("route");
        let world = account_world(STORE_WORLD, "Alpha");
        let mut t = Travel::new(StoreFiles {
            dir: Some(dir.clone()),
            prefix: String::from("navigation-"),
        });
        t.note_world(&world);
        let at = |block: u32, x: f32| {
            Position::new(
                CellId(block << 16 | 0x0011),
                Frame::new(Vec3::new(x, 20.0, 0.0), Quat::IDENTITY),
            )
        };
        let seen = |n: u32| PortalSeen {
            id: ObjectId(0x7000_0000 + n),
            no_recall: false,
            sender: false,
            sighting: PortalSighting {
                wcid: Some(1000 + n),
                name: format!("Portal {n}"),
                position: at(0xA9B4, 20.0 * n as f32),
            },
        };
        let read = || {
            let file = dir.join(format!("navigation-{}.tsv", file_name(&world)));
            PortalStore::from_text(&std::fs::read_to_string(file).expect("the account's file"))
                .expect("reads")
        };
        // The route uses the portal from afar and again until its use goes out; the server walks
        // the character to it, then portal space, then the landing.
        t.portal_used(seen(1), "Tester", 10.0);
        t.watch_outside_use(Some(&at(0xA9B4, 0.0)), true, 10.0);
        t.portal_used(seen(1), "Tester", 11.5);
        t.watch_outside_use(Some(&at(0xA9B4, 19.0)), true, 13.0);
        t.watch_outside_use(Some(&at(0xA9B4, 20.0)), false, 14.0);
        t.watch_outside_use(Some(&at(0x0106, 8.0)), false, 17.0);
        let landed = at(0x0106, 8.0);
        t.watch_outside_use(Some(&landed), true, 18.0);
        let store = read();
        let edge = &store.portals()[0];
        assert_eq!(store.portals().len(), 1);
        assert_eq!(edge.source, EdgeSource::Learned);
        assert_eq!(edge.name, "Portal 1");
        assert_eq!(edge.wcid, Some(1001));
        assert_eq!(edge.to, Some(landed));
        assert_eq!(store.recalls()[0].character, "Tester");
        assert_eq!(store.recalls()[0].recall, Recall::Spell(PORTAL_RECALL));
        assert!(
            !portals_file(&dir).exists(),
            "the world's shared file is left"
        );
        // A use that never reaches portal space learns nothing, even when the body later moves.
        t.portal_used(seen(2), "Tester", 30.0);
        t.watch_outside_use(Some(&at(0xA9B4, 40.0)), true, 30.0 + OUTSIDE_USE_WAIT + 1.0);
        t.watch_outside_use(Some(&at(0xA9B4, 40.0)), false, 95.0);
        t.watch_outside_use(Some(&at(0x0107, 8.0)), true, 99.0);
        assert_eq!(read().portals().len(), 1);
        // The portal's own refusal retires it.
        t.portal_used(seen(3), "Tester", 100.0);
        t.portal_refused("You must complete a quest to interact with that portal.");
        let store = read();
        let refused = store
            .portals()
            .iter()
            .find(|e| e.name == "Portal 3")
            .expect("the refused portal");
        assert_eq!(
            refused.retired.as_deref(),
            Some("You must complete a quest to interact with that portal.")
        );
        std::fs::remove_dir_all(&dir).expect("cleared");
    }

    #[test]
    fn a_portal_left_out_is_in_no_plan_until_its_time_is_up() {
        let mut t = Travel::new(StoreFiles::default());
        let portal = Position::new(
            CellId(0xA9B4_0011),
            Frame::new(Vec3::new(20.0, 20.0, 0.0), Quat::IDENTITY),
        );
        t.wall = 100.0;
        t.leave_portal_out(portal, 1800.0);
        assert_eq!(t.portals_unwalkable(), [portal]);
        t.wall = 1899.0;
        assert_eq!(t.portals_unwalkable(), [portal]);
        t.wall = 1901.0;
        assert!(t.portals_unwalkable().is_empty());
    }

    #[test]
    fn a_refused_published_portal_stays_out_of_routes_in_the_next_session_kept_in_the_folder() {
        let dir =
            std::env::temp_dir().join(format!("pyreal-travel-refusal-kept-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let files = || StoreFiles {
            dir: Some(dir.clone()),
            prefix: String::from("navigation-"),
        };
        let table = "dereth-navigation-store\t1\nworld\tW\n\
            portal\tpublished\t28709\tDestroyed Portal\t0x00020225 100.0 -40.0 -0.2\t0x33D90015 59.1 100.3 52.0\t0\t0\t0\t-\t-\t-\n";
        let mut first = Travel::new(files());
        assert_eq!(first.set_published(table), Ok(1));
        first.load_store("Litmus@127.0.0.1:9800");
        assert_eq!(first.store().routable(None).len(), 1);
        let edge = first.store().portals()[0].clone();
        let sighting = PortalSighting {
            wcid: edge.wcid,
            name: edge.name.clone(),
            position: edge.from,
        };
        first
            .portals
            .learn_refusal(&sighting, "no teleport after the use", 1);
        first.save_store();
        // The next session, a new client over the same folder: the refusal is read back and the
        // server's table taken in again, and the portal stays out of routes.
        let mut next = Travel::new(files());
        assert_eq!(next.set_published(table), Ok(1));
        next.load_store("Litmus@127.0.0.1:9800");
        assert!(next.store().routable(None).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The server's places for the recall tests: one hint and one published sending of the
    /// Facility Hub's spell.
    const HUB_SENDINGS: &str = "dereth-places-store\t1\nworld\tDereth\n\
        sending\thint\t5175\tFacility Hub Recall\t0x8A020100 10 -10 6\n\
        sending\tpublished\t5175\tFacility Hub Recall\t0x8A020212 58.639 -89.923 6.005\n";

    fn hub_gem(t: &mut Travel) {
        t.character.name = String::from("Tester");
        t.character.recall_items = vec![(
            ObjectId(0x8000_0001),
            5175,
            String::from("Facility Hub Portal Gem"),
        )];
    }

    #[test]
    fn a_recall_gem_never_used_lands_where_the_servers_places_say_its_spell_sends() {
        let mut t = Travel::new(StoreFiles::default());
        hub_gem(&mut t);
        let gem = |t: &Travel| {
            t.teleports(TravelAllow::default(), &BTreeSet::new())
                .iter()
                .find(|p| p.recall == Recall::Spell(5175))
                .map(|p| (p.item, p.to.cell.0))
        };
        assert_eq!(gem(&t), None, "nothing says where it lands");
        // Only the server's own sendings are taken.
        assert_eq!(t.set_published_places(HUB_SENDINGS), Ok(1));
        assert_eq!(gem(&t), Some((Some(ObjectId(0x8000_0001)), 0x8A02_0212)));
        assert!(t.set_published_places("not a store").is_err());
        t.forget_published_places();
        assert_eq!(gem(&t), None, "the next world's server says its own");
        assert_eq!(t.set_published_places(HUB_SENDINGS), Ok(1));
        // Used, it lands where it was seen to.
        let landed = Position::new(
            CellId(0x8A02_0213),
            Frame::new(Vec3::new(60.0, -88.0, 6.0), Quat::IDENTITY),
        );
        t.portals
            .learn_recall("Tester", Recall::Spell(5175), &landed, 1);
        assert_eq!(gem(&t).map(|g| g.1), Some(0x8A02_0213));
    }

    #[test]
    fn a_journey_uses_a_recall_gem_never_used_when_the_servers_places_say_where_it_sends() {
        let mut t = Travel::new(StoreFiles::default());
        hub_gem(&mut t);
        let realm = |p: &Position| {
            pyreal_navigation::land_realm(p.cell).or_else(|| {
                u16::try_from(p.cell.0 >> 16)
                    .ok()
                    .map(pyreal_navigation::Realm::Dungeon)
            })
        };
        let holtburg = Position::new(
            CellId(0xA9B4_0021),
            Frame::new(Vec3::new(96.0, 96.0, 94.0), Quat::IDENTITY),
        );
        let hub = Position::new(
            CellId(0x8A02_0212),
            Frame::new(Vec3::new(70.0, -89.9, 6.0), Quat::IDENTITY),
        );
        let plan = |t: &Travel| {
            pyreal_navigation::plan_journey(
                &holtburg,
                &hub,
                &[],
                &t.teleports(TravelAllow::default(), &BTreeSet::new()),
                &realm,
                &pyreal_navigation::JourneyConfig::default(),
            )
        };
        assert!(plan(&t).is_none(), "no way into the Hub");
        assert_eq!(t.set_published_places(HUB_SENDINGS), Ok(1));
        let j = plan(&t).expect("a journey by the gem");
        assert!(
            matches!(
                &j.legs[0],
                Leg::Teleport { teleport } if teleport.item == Some(ObjectId(0x8000_0001))
            ),
            "{:?}",
            j.legs
        );
    }

    #[test]
    fn a_door_is_judged_locked_only_on_the_servers_answer_and_a_slow_one_is_used_again() {
        let at_door = |open, locked, used, wall| at_door(open, locked, used, DOOR_WAIT, wall);
        // Shut and not yet used: use it. Open: through.
        assert_eq!(at_door(false, false, None, 10.0), AtDoor::Use);
        assert_eq!(at_door(true, false, Some((10.0, 1)), 11.0), AtDoor::Through);
        // Used, and the wait not over: wait.
        assert_eq!(at_door(false, false, Some((10.0, 1)), 13.0), AtDoor::Wait);
        // The wait over and still shut, with no word from the server: used again, up to the
        // tries, then round it for now.
        assert_eq!(at_door(false, false, Some((10.0, 1)), 14.5), AtDoor::Use);
        assert_eq!(
            at_door(false, false, Some((10.0, DOOR_TRIES - 1)), 14.5),
            AtDoor::Use
        );
        assert_eq!(
            at_door(false, false, Some((10.0, DOOR_TRIES)), 14.5),
            AtDoor::Blocked
        );
        // The server said it is locked: round it at once, however few the tries.
        assert_eq!(at_door(false, true, Some((10.0, 1)), 10.5), AtDoor::Locked);
        assert_eq!(at_door(false, true, None, 10.0), AtDoor::Locked);
    }

    /// A walk at a door: the clock turned by hand, half a second a frame, and the routes answered
    /// by hand, as the planning would with the door planned round or not.
    /// A journey at the second of two portals, 2 s after the first set the character down, that
    /// waits the server's delay out.
    mod at_a_second_portal {
        use super::*;

        pub(super) const PORTAL: ObjectId = ObjectId(0x7A9B_4080);

        pub(super) fn at(x: f32) -> Position {
            Position::new(
                CellId(0x0106_0104),
                Frame::new(Vec3::new(x, 0.0, 0.0), Quat::IDENTITY),
            )
        }

        pub(super) fn sighting() -> PortalSighting {
            PortalSighting {
                wcid: Some(1234),
                name: String::from("Second Portal"),
                position: at(1.0),
            }
        }

        pub(super) fn waiting() -> Travel {
            let mut travel = Travel::new(StoreFiles::default());
            travel.planning = Some(Planning::held());
            travel.sighted.push(PortalSeen {
                id: PORTAL,
                no_recall: false,
                sender: false,
                sighting: sighting(),
            });
            let allow = TravelAllow::default();
            let target = TravelTarget::Place(at(90.0));
            travel.trip = Some(Trip::new(1, Purpose::Go, target, allow, 0.0, 0.0));
            // The first portal lands at 10 s, and the walk to the second takes 2 s.
            travel.wall = 10.0;
            let first = Awaited::WalkedInto(PortalSighting {
                name: String::from("First Portal"),
                position: at(-60.0),
                wcid: None,
            });
            let Step::Wait { watch, .. } = travel.wait(first.clone(), &at(-60.0)) else {
                unreachable!()
            };
            travel.wait_frame(&at(0.0), true, &first, &watch, &mut Vec::new());
            travel.wall = 12.0;
            travel.set_step(Step::Approach { portal: at(1.0) });
            travel
        }

        pub(super) fn uses(out: &[TravelCommand]) -> usize {
            out.iter()
                .filter(|c| matches!(c, TravelCommand::Use(id) if *id == PORTAL))
                .count()
        }

        /// Frames four times a second until `until`, the body at `p`: the portal's uses.
        pub(super) fn frames(travel: &mut Travel, p: &Position, until: f64) -> usize {
            let mut out = Vec::new();
            while travel.wall < until {
                travel.wall += 0.25;
                travel.trip_frame(p, true, &mut out);
            }
            uses(&out)
        }

        pub(super) fn refused(travel: &Travel) -> bool {
            travel.portals.portals().iter().any(|e| e.retired.is_some())
        }

        pub(super) fn failed(travel: &mut Travel) -> Option<String> {
            travel.take_events().into_iter().find_map(|e| match e {
                TravelEvent::Failed { reason, .. } => Some(reason),
                _ => None,
            })
        }
    }

    #[test]
    fn a_portal_at_the_last_ones_exit_is_used_once_the_servers_delay_is_over() {
        use at_a_second_portal::*;
        let mut travel = waiting();
        // Its object may come in only after the landing: it is not taken for gone meanwhile.
        let seen = std::mem::take(&mut travel.sighted);
        assert_eq!(frames(&mut travel, &at(0.0), 13.0), 0);
        travel.sighted = seen;
        assert_eq!(frames(&mut travel, &at(0.0), 13.5), 0, "not before");
        assert_eq!(frames(&mut travel, &at(0.0), 20.0), 1, "once after it");
        assert!(!refused(&travel), "nothing is kept against the portal");
        // It sends the character on, and is learned.
        travel.take_events();
        travel.trip_frame(&at(80.0), true, &mut Vec::new());
        let events = travel.take_events();
        assert!(
            events.iter().any(|e| matches!(
                e,
                TravelEvent::Learned { what: Learned::Portal { name, .. }, .. }
                    if name == "Second Portal"
            )),
            "{events:?}"
        );
    }

    #[test]
    fn a_portal_touched_too_soon_is_used_only_when_the_server_would_tell_a_refusal_again() {
        use at_a_second_portal::*;
        let mut travel = waiting();
        // Touched on the way: told now, a use refused within 3.5 s of it would be refused unsaid.
        travel.portal_too_recent(&at(0.0), &mut Vec::new());
        assert_eq!(frames(&mut travel, &at(0.0), 15.5), 0);
        assert_eq!(frames(&mut travel, &at(0.0), 16.0), 1);
    }

    #[test]
    fn a_portal_refused_as_too_soon_is_used_again_and_never_kept_as_refused() {
        use at_a_second_portal::*;
        let mut travel = waiting();
        assert_eq!(frames(&mut travel, &at(0.0), 13.75), 1);
        // Told so as late as the wait for a portal has almost run out: used again all the same.
        assert_eq!(frames(&mut travel, &at(0.0), 28.0), 0);
        travel.portal_too_recent(&at(0.0), &mut Vec::new());
        // Touched and used, the portal is refused twice.
        travel.portal_too_recent(&at(0.0), &mut Vec::new());
        assert_eq!(frames(&mut travel, &at(0.0), 31.5), 0);
        assert_eq!(frames(&mut travel, &at(0.0), 32.0), 1);
        assert!(!refused(&travel));
        // Refused so time after time, the journey ends saying so.
        for _ in 2..TOO_SOON_MOST {
            travel.portal_too_recent(&at(0.0), &mut Vec::new());
            let until = travel.wall + 4.0;
            assert_eq!(frames(&mut travel, &at(0.0), until), 1);
        }
        travel.portal_too_recent(&at(0.0), &mut Vec::new());
        assert!(travel.trip.is_none());
        assert_eq!(
            failed(&mut travel).as_deref(),
            Some("teleported_too_recently")
        );
        assert!(!refused(&travel));
    }

    mod at_a_door {
        use super::*;

        pub(super) const DOOR: ObjectId = ObjectId(0x7A9B_401A);

        pub(super) fn at(x: f32) -> Position {
            Position::new(
                CellId(0x0106_0104),
                Frame::new(Vec3::new(x, 0.0, 0.0), Quat::IDENTITY),
            )
        }

        fn waypoint(x: f32, door: Option<ObjectId>) -> pyreal_navigation::Waypoint {
            pyreal_navigation::Waypoint {
                position: at(x),
                action: door.map(WaypointAction::OpenDoor),
            }
        }

        /// A route from the body to the far end of the room, the door within reach of the start.
        pub(super) fn through_the_door() -> NavPath {
            NavPath {
                waypoints: vec![
                    waypoint(0.0, None),
                    waypoint(0.1, Some(DOOR)),
                    waypoint(9.0, None),
                ],
                legs: Vec::new(),
                goal_offset: 0.0,
                cuts: Vec::new(),
            }
        }

        /// A route to the far end of the room with no door on it.
        pub(super) fn round_the_door() -> NavPath {
            NavPath {
                waypoints: vec![waypoint(0.0, None), waypoint(9.0, None)],
                legs: Vec::new(),
                goal_offset: 0.0,
                cuts: Vec::new(),
            }
        }

        pub(super) struct Walk {
            pub travel: Travel,
            pub wall: f64,
            pub uses: u32,
        }

        impl Walk {
            /// A journey on foot, stopped at a closed door that its route goes through.
            pub fn new() -> Self {
                let mut travel = Travel::new(StoreFiles::default());
                travel.planning = Some(Planning::held());
                let mut trip = Trip::new(
                    1,
                    Purpose::Go,
                    TravelTarget::Place(at(9.0)),
                    TravelAllow::default(),
                    0.0,
                    0.0,
                );
                trip.step = Some(Step::Walk {
                    target: at(9.0),
                    last: true,
                });
                travel.trip = Some(trip);
                let mut walk = Self {
                    travel,
                    wall: 0.0,
                    uses: 0,
                };
                walk.door_is(DoorState::Closed);
                walk.travel.follow_route(through_the_door(), true);
                walk
            }

            /// The world's objects now: the door, standing as `state` says.
            pub fn door_is(&mut self, state: DoorState) {
                self.travel.set_obstacles(
                    vec![WorldObstacle {
                        obstacle: Obstacle {
                            id: DOOR,
                            position: at(0.1),
                            setup: Arc::new(SetupGeometry::default()),
                            scale: 1.0,
                            kind: ObstacleKind::Door(state),
                        },
                        name: String::from("Door"),
                    }],
                    Some(&at(0.0)),
                );
            }

            /// Whether the journey now plans round the door.
            pub fn planned_round(&self) -> bool {
                self.travel
                    .trip
                    .as_ref()
                    .is_some_and(|t| t.locked.contains(&DOOR.0))
            }

            /// One frame with the body at the start, `route` answering a route asked for.
            pub fn frame(&mut self, route: impl Fn(&Self) -> Walked) {
                self.wall += 0.5;
                self.travel.wall = self.wall;
                self.travel.now = self.wall;
                let mut out = Vec::new();
                self.travel.trip_frame(&at(0.0), true, &mut out);
                // Each route the frame asked for is answered at once, and an answer may ask again.
                while let Some((_, toward)) =
                    self.travel.trip.as_mut().and_then(|t| t.walking.take())
                {
                    let answer = route(self);
                    self.travel.walked(&at(0.0), toward, answer, 0.0, &mut out);
                }
                self.uses += u32::try_from(
                    out.iter()
                        .filter(|c| matches!(c, TravelCommand::Use(d) if *d == DOOR))
                        .count(),
                )
                .unwrap_or(0);
            }

            /// Frames until the journey ends, or a game hour of them: why it ended.
            pub fn until_it_ends(&mut self, route: impl Fn(&Self) -> Walked) -> Option<String> {
                for _ in 0..7200 {
                    self.frame(&route);
                    if self.travel.trip.is_none() {
                        break;
                    }
                }
                self.travel.take_events().into_iter().find_map(|e| match e {
                    TravelEvent::Failed { reason, .. } => Some(reason),
                    _ => None,
                })
            }
        }

        /// The planner's answer with no way round the door: through it unless planned round.
        pub(super) fn only_through_it(walk: &Walk) -> Walked {
            if walk.planned_round() {
                Err(NoPath::Unreachable)
            } else {
                Ok((through_the_door(), true))
            }
        }
    }

    /// A walk through `at(9)` and on to `at(18)`: halfway to the first the route on from it is
    /// asked for, and at it the walk goes on by that route with no wait for a plan, arriving at
    /// the second.
    #[test]
    fn a_walk_through_two_places_asks_the_way_on_before_the_first_and_does_not_stop_there() {
        use at_a_door::at;
        let straight = |a: f32, b: f32| NavPath {
            waypoints: vec![
                pyreal_navigation::Waypoint {
                    position: at(a),
                    action: None,
                },
                pyreal_navigation::Waypoint {
                    position: at(b),
                    action: None,
                },
            ],
            legs: Vec::new(),
            goal_offset: 0.0,
            cuts: Vec::new(),
        };
        let mut travel = Travel::new(StoreFiles::default());
        travel.planning = Some(Planning::held());
        let mut trip = Trip::new(
            1,
            Purpose::Go,
            TravelTarget::Place(at(9.0)),
            TravelAllow::default(),
            0.0,
            0.0,
        );
        trip.goal = Some(at(9.0));
        trip.journey = Some(Journey {
            legs: vec![Leg::Walk { to: at(9.0) }],
            seconds: 0.0,
        });
        trip.then = std::collections::VecDeque::from([at(18.0)]);
        trip.step = Some(Step::Walk {
            target: at(9.0),
            last: true,
        });
        travel.trip = Some(trip);
        travel.follow_route(straight(0.0, 9.0), true);
        let mut asked_at = None;
        let mut on_at = None;
        let mut x = 0.0_f32;
        for frame in 0..200 {
            x += 0.25;
            let mut here = at(x.min(30.0));
            pyreal_primitives::frame::set_heading(&mut here.frame, 90.0);
            travel.now = f64::from(frame) * 0.1;
            travel.wall = travel.now;
            let mut out = Vec::new();
            travel.trip_frame(&here, true, &mut out);
            if asked_at.is_none() {
                if let Some(Job::Route {
                    to: Goal::Place(p), ..
                }) = travel.planning.as_ref().and_then(Planning::last_asked)
                {
                    if *p == at(18.0) {
                        asked_at = Some(x);
                        // The planning answers it at once.
                        if let Some(t) = travel.trip.as_mut() {
                            if let Some((job, None)) = t.ahead {
                                t.ahead = Some((job, Some(Ok((straight(9.0, 18.0), true)))));
                            }
                        }
                    }
                }
            }
            if on_at.is_none() && travel.trip.as_ref().and_then(|t| t.goal) == Some(at(18.0)) {
                on_at = Some(x);
                let t = travel.trip.as_ref().expect("going on");
                assert!(t.walking.is_none(), "no wait for a plan at the first place");
                assert!(t.follower.is_some(), "walking on at once");
            }
            if travel.trip.is_none() {
                break;
            }
        }
        let asked = asked_at.expect("the way on was asked for");
        assert!(asked < 9.0, "asked at {asked} m, before the first place");
        assert!(on_at.is_some_and(|o| o < 10.0), "went on at {on_at:?}");
        assert!(travel.trip.is_none(), "arrived");
        assert!(travel
            .take_events()
            .iter()
            .any(|e| matches!(e, TravelEvent::Arrived { .. })));
    }

    /// A floor that hurt the character in a dungeon is handed to the planning once, and again to
    /// a planning started over; one outdoors is not.
    #[test]
    fn a_floor_that_hurt_is_handed_to_the_planning_once_and_again_after_a_restart() {
        use at_a_door::at;
        let mut travel = Travel::new(StoreFiles::default());
        travel.planning = Some(Planning::held());
        travel.hazards.push(at(4.0));
        travel.send_hazards();
        assert!(matches!(
            travel.planning.as_ref().and_then(Planning::last_asked),
            Some(Job::Hazard(p)) if *p == at(4.0)
        ));
        travel.planning = Some(Planning::held());
        travel.send_hazards();
        assert!(
            travel
                .planning
                .as_ref()
                .and_then(Planning::last_asked)
                .is_none(),
            "told once"
        );
        travel.hazards_sent = 0;
        travel.send_hazards();
        assert!(matches!(
            travel.planning.as_ref().and_then(Planning::last_asked),
            Some(Job::Hazard(_))
        ));
    }

    /// A walk east from `at(0)` to `at(9)` whose body never moves, among `portals`: per frame
    /// of a tenth of a second, the headings it stepped on (other than east, the way it goes),
    /// and when it took the spot out of the routes, for `secs` seconds.
    fn stopped_walk(portals: &[(f32, f32)], secs: f64) -> (Vec<f32>, Vec<f64>, u32) {
        use at_a_door::{at, round_the_door};
        let mut travel = Travel::new(StoreFiles::default());
        travel.planning = Some(Planning::held());
        let mut trip = Trip::new(
            1,
            Purpose::Go,
            TravelTarget::Place(at(9.0)),
            TravelAllow::default(),
            0.0,
            0.0,
        );
        trip.step = Some(Step::Walk {
            target: at(9.0),
            last: true,
        });
        travel.trip = Some(trip);
        let portals = portals
            .iter()
            .enumerate()
            .map(|(i, &(x, y))| WorldObstacle {
                obstacle: Obstacle {
                    id: ObjectId(0x7000_0000 + u32::try_from(i).unwrap_or(0)),
                    position: Position::new(
                        CellId(0x0106_0104),
                        Frame::new(Vec3::new(x, y, 0.0), Quat::IDENTITY),
                    ),
                    setup: Arc::new(SetupGeometry::default()),
                    scale: 1.0,
                    kind: ObstacleKind::Portal,
                },
                name: String::from("Portal"),
            })
            .collect();
        travel.set_obstacles(portals, Some(&at(0.0)));
        travel.follow_route(round_the_door(), true);
        // Facing east, the way it goes.
        let mut here = at(0.0);
        pyreal_primitives::frame::set_heading(&mut here.frame, 90.0);
        let (mut steps, mut blocks, mut jumps) = (Vec::new(), Vec::new(), 0);
        let mut now = 0.0;
        while now < secs && travel.trip.is_some() {
            now += 0.1;
            travel.now = now;
            travel.wall = now;
            let mut out = Vec::new();
            travel.trip_frame(&here, true, &mut out);
            if matches!(
                travel.planning.as_ref().and_then(Planning::last_asked),
                Some(Job::Block { .. })
            ) {
                blocks.push(now);
                travel.planning = Some(Planning::held());
            }
            while let Some((_, toward)) = travel.trip.as_mut().and_then(|t| t.walking.take()) {
                travel.walked(&here, toward, Ok((round_the_door(), true)), 0.0, &mut out);
            }
            for c in out {
                match c {
                    TravelCommand::Face(h) if (h - 90.0).abs() > 1.0 => steps.push(h),
                    TravelCommand::Jump => jumps += 1,
                    _ => {}
                }
            }
        }
        (steps, blocks, jumps)
    }

    /// A walk stopped at one spot jumps first, then steps aside to the right and to the left and
    /// backs out, each step's end planned again from; only after the ladder is the spot taken out
    /// of the routes.
    #[test]
    fn a_walk_stopped_at_one_spot_jumps_steps_aside_and_backs_out_before_planning_round_it() {
        let (steps, blocks, jumps) = stopped_walk(&[], 40.0);
        assert_eq!(jumps, 1, "one jump at the spot");
        let first: Vec<i32> = steps.iter().take(3).map(|h| to_i32(*h)).collect();
        assert_eq!(first, vec![165, 15, 255], "right, left, then back out");
        assert!(!blocks.is_empty(), "then the spot is planned round");
    }

    /// With a portal to the right of the way, the step to the right goes left instead.
    #[test]
    fn a_walks_step_aside_keeps_off_a_portal() {
        let (steps, ..) = stopped_walk(&[(3.0, -3.0)], 40.0);
        assert_eq!(steps.first().map(|h| to_i32(*h)), Some(15), "{steps:?}");
    }

    #[test]
    fn a_door_that_never_opens_and_never_answers_ends_the_journey_after_a_bounded_number_of_uses() {
        let mut walk = at_a_door::Walk::new();
        let why = walk.until_it_ends(at_a_door::only_through_it);
        assert_eq!(why.as_deref(), Some(DOOR_SHUT));
        assert_eq!(walk.uses, 2 * DOOR_TRIES, "its uses, then its second go");
        assert!(walk.wall < 60.0, "over in {} s", walk.wall);
    }

    #[test]
    fn a_door_the_server_answers_as_locked_is_used_once_and_ends_a_journey_with_no_way_round() {
        let mut walk = at_a_door::Walk::new();
        walk.frame(at_a_door::only_through_it);
        assert_eq!(walk.uses, 1);
        walk.travel.door_answered_locked(at_a_door::DOOR);
        let why = walk.until_it_ends(at_a_door::only_through_it);
        assert_eq!(why.as_deref(), Some(DOOR_SHUT));
        assert_eq!(walk.uses, 1, "a locked door is not tried again");
    }

    /// The keys and lockpicks go on a locked door before the way round it (RynthAi's
    /// `RequestDoorOpen`): the walk stands there, uses nothing, and goes on once it opens.
    #[test]
    fn a_locked_door_its_owner_may_unlock_is_stood_at_until_it_opens_or_is_given_up_on() {
        let stood_at = |walk: &at_a_door::Walk| walk.travel.trip.as_ref()?.at_locked;
        let mut walk = at_a_door::Walk::new();
        walk.travel.trip.as_mut().expect("a journey").unlocks = true;
        walk.frame(at_a_door::only_through_it);
        walk.travel.door_answered_locked(at_a_door::DOOR);
        for _ in 0..20 {
            walk.frame(at_a_door::only_through_it);
        }
        assert_eq!(stood_at(&walk).map(|(d, _)| d), Some(at_a_door::DOOR));
        assert_eq!(walk.uses, 1);
        // The key turned, and its owner uses the door.
        walk.travel.door_unlocked(at_a_door::DOOR);
        walk.frame(at_a_door::only_through_it);
        assert!(stood_at(&walk).is_some() && walk.uses == 1);
        walk.door_is(DoorState::Open);
        walk.frame(at_a_door::only_through_it);
        assert!(stood_at(&walk).is_none() && !walk.planned_round());
        // Nothing opens it: planned round.
        let mut walk = at_a_door::Walk::new();
        let t = walk.travel.trip.as_mut().expect("a journey");
        t.unlocks = true;
        t.unlock_failed.insert(at_a_door::DOOR.0);
        walk.travel.door_answered_locked(at_a_door::DOOR);
        let why = walk.until_it_ends(at_a_door::only_through_it);
        assert_eq!(why.as_deref(), Some(DOOR_SHUT));
    }

    /// Another journey to the same shut door, as [`at_a_door::Walk::new`] begins one.
    fn another_journey(walk: &mut at_a_door::Walk) {
        walk.travel.trip = None;
        walk.door_is(DoorState::Closed);
        walk.travel.trip = at_a_door::Walk::new().travel.trip;
    }

    #[test]
    fn a_door_answered_as_locked_is_remembered_by_the_next_journey_until_it_is_unlocked() {
        let mut walk = at_a_door::Walk::new();
        walk.frame(at_a_door::only_through_it);
        walk.travel.door_answered_locked(at_a_door::DOOR);
        walk.until_it_ends(at_a_door::only_through_it);
        another_journey(&mut walk);
        let why = walk.until_it_ends(at_a_door::only_through_it);
        assert_eq!(why.as_deref(), Some(DOOR_SHUT));
        assert_eq!(walk.uses, 1, "not used again to hear the same");
        // Unlocked, seen open or a while later, it is used again.
        walk.travel.door_unlocked(at_a_door::DOOR);
        another_journey(&mut walk);
        walk.frame(at_a_door::only_through_it);
        assert_eq!(walk.uses, 2, "unlocked");
        walk.travel.door_answered_locked(at_a_door::DOOR);
        walk.door_is(DoorState::Open);
        another_journey(&mut walk);
        walk.frame(at_a_door::only_through_it);
        assert_eq!(walk.uses, 3, "seen open since");
        walk.travel.door_answered_locked(at_a_door::DOOR);
        walk.wall += DOOR_REMEMBERED + 1.0;
        another_journey(&mut walk);
        walk.frame(at_a_door::only_through_it);
        assert_eq!(walk.uses, 4, "a while later");
    }

    /// The server walks the body to a lever it can't get to, and gives up without a word: the
    /// journey stands aside for the walk, and not for ever.
    #[test]
    fn a_server_walk_that_gets_nowhere_is_not_waited_for_for_ever() {
        let mut walk = at_a_door::Walk::new();
        let mut gives_way = |wall: f64, x: f32| {
            walk.travel.wall_before = std::mem::replace(&mut walk.travel.wall, wall);
            walk.travel
                .gives_way(&at_a_door::at(x), Approach::Walking, &mut Vec::new())
        };
        // It walks for as long as it takes.
        for s in 0..20_u8 {
            assert!(gives_way(f64::from(s), f32::from(s)), "{s}");
        }
        for s in 20..33_u8 {
            assert!(
                gives_way(f64::from(s), 19.0),
                "standing for 13 seconds: {s}"
            );
        }
        assert!(
            gives_way(90.0, 19.4),
            "one long frame is not a minute stood"
        );
        assert!(!gives_way(91.0, 19.0), "and for 15");
        assert!(!gives_way(91.1, 19.0));
    }

    /// Fort Tethana's gate: the walk talks to the sentry, waits for the gate and goes through.
    #[test]
    fn a_door_someone_opens_is_opened_by_talking_to_them() {
        const SENTRY: ObjectId = ObjectId(0x7A9B_4043);
        let mut walk = at_a_door::Walk::new();
        // The door itself was used before, and answered as locked.
        walk.travel.door_answered_locked(at_a_door::DOOR);
        walk.travel
            .set_door_openers(BTreeMap::from([(at_a_door::DOOR.0, SENTRY)]));
        let mut out = Vec::new();
        walk.travel.trip_frame(&at_a_door::at(0.0), true, &mut out);
        assert!(out.contains(&TravelCommand::Use(SENTRY)), "{out:?}");
        // They take a few seconds; nothing is used meanwhile.
        for _ in 0..12 {
            walk.frame(at_a_door::only_through_it);
        }
        assert_eq!(walk.uses, 0, "the door itself is never used");
        assert!(!walk.planned_round());
        walk.door_is(DoorState::Open);
        walk.frame(at_a_door::only_through_it);
        walk.frame(at_a_door::only_through_it);
        let t = walk.travel.trip.as_ref().expect("the journey goes on");
        assert!(t.door.is_none(), "through");
        assert_eq!(t.follower.as_ref().map(Follower::next_waypoint), Some(2));
    }

    #[test]
    fn a_locked_door_with_a_way_round_is_walked_round_and_the_journey_goes_on() {
        let mut walk = at_a_door::Walk::new();
        walk.frame(at_a_door::only_through_it);
        walk.travel.door_answered_locked(at_a_door::DOOR);
        walk.frame(|_| Ok((at_a_door::round_the_door(), true)));
        assert_eq!(walk.uses, 1);
        let t = walk.travel.trip.as_ref().expect("the journey goes on");
        let route = t.follower.as_ref().expect("it walks on").path();
        assert_eq!(route.waypoints.len(), 2, "the route with no door on it");
    }

    /// `x` metres along a floor.
    fn along_a_floor(x: f32) -> Position {
        Position::new(
            CellId(0x01AE_0361),
            Frame::new(Vec3::new(x, 0.0, 0.0), Quat::IDENTITY),
        )
    }

    /// A journey between two ways, a creature standing on each 21 m from where it starts, so
    /// that from the one's side the other is out of reach. The way east is the shorter. `gone`
    /// says when, in seconds, the eastern creature is gone. What the journey ended with, by when,
    /// and how often it turned away from a creature.
    fn between_two_creatures(gone: f64) -> (Option<TravelEvent>, f64, u32) {
        // Straight there, by the places a metre apart.
        let route = |from: f32, to: f32| NavPath {
            waypoints: [from, to]
                .map(|x| pyreal_navigation::Waypoint {
                    position: along_a_floor(x),
                    action: None,
                })
                .to_vec(),
            legs: vec![(0..=30_u8)
                .map(|n| along_a_floor(from + (to - from) * f32::from(n) / 30.0))
                .collect()],
            goal_offset: 0.0,
            cuts: Vec::new(),
        };
        const EAST: u32 = 1;
        const WEST: u32 = 2;
        let mut travel = Travel::new(StoreFiles::default());
        travel.planning = Some(Planning::held());
        let target = along_a_floor(30.0);
        let mut trip = Trip::new(
            1,
            Purpose::Go,
            TravelTarget::Place(target),
            TravelAllow::default(),
            0.0,
            0.0,
        );
        trip.step = Some(Step::Walk { target, last: true });
        travel.trip = Some(trip);
        let creature = |id: u32, x: f32| WorldObstacle {
            obstacle: Obstacle {
                id: ObjectId(id),
                position: along_a_floor(x),
                setup: Arc::new(SetupGeometry::default()),
                scale: 1.0,
                kind: ObstacleKind::Creature,
            },
            name: String::from(if id == EAST { "Eviscerator" } else { "Soldier" }),
        };
        travel.follow_route(route(0.0, 30.0), true);
        let (mut body, mut east) = (0.0_f32, true);
        let mut turns = 0;
        for tick in 1..=1200_u32 {
            let now = f64::from(tick) * 0.25;
            (travel.now, travel.wall) = (now, now);
            let mut there = vec![creature(WEST, -21.0)];
            if now < gone {
                there.push(creature(EAST, 21.0));
            }
            let standing: Vec<f32> = there
                .iter()
                .map(|o| if o.obstacle.id.0 == EAST { 21.0 } else { -21.0 })
                .collect();
            // The client knows of those within 20.5 m, so of one at a time.
            there.retain(|o| (o.obstacle.position.frame.origin.x - body).abs() < 20.5);
            travel.set_obstacles(there, Some(&along_a_floor(body)));
            let mut out = Vec::new();
            // Facing the way it goes.
            let mut here = along_a_floor(body);
            pyreal_primitives::frame::set_heading(&mut here.frame, if east { 90.0 } else { 270.0 });
            travel.trip_frame(&here, true, &mut out);
            while let Some((_, toward)) = travel.trip.as_mut().and_then(|t| t.walking.take()) {
                // The planner's answer: the cheaper way, 30 m dearer through a creature it was
                // told of, and none through one it was told is solid.
                let cost = |id: u32, length: f32| match travel
                    .obstacles_sent
                    .iter()
                    .find(|o| o.0 == id)
                    .map(|o| o.1)
                {
                    Some(ObstacleKind::Creature) => Some(length + 30.0),
                    Some(_) => None,
                    None => Some(length),
                };
                let (e, w) = (cost(EAST, 30.0 - body), cost(WEST, 35.0 + body));
                let way = match (e, w) {
                    (None, None) => Err(NoPath::Unreachable),
                    (Some(e), Some(w)) => Ok(e <= w),
                    (e, _) => Ok(e.is_some()),
                };
                let answer = way.map(|to_the_east| {
                    if to_the_east != east {
                        turns += 1;
                    }
                    east = to_the_east;
                    (route(body, if east { 30.0 } else { -30.0 }), true)
                });
                travel.walked(&along_a_floor(body), toward, answer, 0.0, &mut out);
            }
            if let Some(end) = travel
                .events
                .iter()
                .find(|e| matches!(e, TravelEvent::Arrived { .. } | TravelEvent::Failed { .. }))
            {
                return (Some(end.clone()), now, turns);
            }
            // The body runs on, and stops at a creature in its way.
            let next = body + if east { 1.0 } else { -1.0 };
            if !standing.iter().any(|c| (next - c).abs() < 1.5) {
                body = next;
            }
        }
        (None, f64::MAX, turns)
    }

    /// Behaviour: plugins.nav.a-journey-creatures-stop-says-which-and-does-not-go-back-and-forth
    /// A creature the walk turned away from is planned round where it is seen now, though it is
    /// farther than others are; once it is seen to run it is not.
    #[test]
    fn a_creature_turned_away_from_is_planned_round_where_it_is_seen_until_it_runs() {
        let creature = |x: f32| WorldObstacle {
            obstacle: Obstacle {
                id: ObjectId(1),
                position: along_a_floor(x),
                setup: Arc::new(SetupGeometry::default()),
                scale: 1.0,
                kind: ObstacleKind::Creature,
            },
            name: String::from("Soldier"),
        };
        let mut travel = Travel::new(StoreFiles::default());
        travel.planning = Some(Planning::held());
        let mut trip = Trip::new(
            1,
            Purpose::Go,
            TravelTarget::Place(along_a_floor(40.0)),
            TravelAllow::default(),
            0.0,
            0.0,
        );
        trip.turned_from.insert(1, creature(25.0));
        travel.trip = Some(trip);
        let mut seen = |now: f64, x: f32| {
            (travel.now, travel.wall) = (now, now);
            travel.set_obstacles(vec![creature(x)], Some(&along_a_floor(0.0)));
            travel
                .obstacles
                .iter()
                .map(|o| o.obstacle.position.frame.origin.x)
                .collect::<Vec<_>>()
        };
        assert_eq!(seen(1.0, 25.0), [25.0]);
        assert_eq!(seen(2.0, 25.5), [25.5], "a step in a second");
        assert!(seen(3.0, 31.0).is_empty(), "five metres in a second");
    }

    /// Behaviour: plugins.nav.a-journey-creatures-stop-says-which-and-does-not-go-back-and-forth
    /// With a creature on each of two ways, out of reach of each other's, the walk doesn't go
    /// back and forth between them: it tries each way once, finds neither lets it by, and fails
    /// `blocked` with the creature that stopped it last. When one of them has gone, its way is
    /// walked.
    #[test]
    fn a_journey_with_a_creature_on_each_way_tries_each_and_says_what_blocks_it() {
        let (end, at, turns) = between_two_creatures(f64::MAX);
        let Some(TravelEvent::Failed {
            reason, creature, ..
        }) = end
        else {
            panic!("the journey fails: {end:?}, {turns} turns");
        };
        assert_eq!(reason, "blocked: Eviscerator");
        assert_eq!(creature, Some((ObjectId(1), String::from("Eviscerator"))));
        assert!(turns <= 4 && at < 120.0, "{turns} turns in {at} s");

        // The eastern one goes while the body is at the other, out of sight of it.
        let (end, at, turns) = between_two_creatures(10.0);
        assert!(
            matches!(end, Some(TravelEvent::Arrived { .. })),
            "{end:?} at {at} s, {turns} turns"
        );
    }

    #[test]
    fn at_a_low_frame_rate_the_last_of_a_turn_is_faced_at_once_not_turned_with_a_key() {
        let mut travel = Travel::new(StoreFiles::default());
        travel.planning = Some(Planning::held());
        let mut trip = Trip::new(
            1,
            Purpose::Go,
            TravelTarget::Place(at_a_door::at(9.0)),
            TravelAllow::default(),
            0.0,
            0.0,
        );
        trip.step = Some(Step::Walk {
            target: at_a_door::at(9.0),
            last: true,
        });
        travel.trip = Some(trip);
        travel.follow_route(at_a_door::round_the_door(), true);
        // East along the room, facing ten degrees short of it, at five frames a second: a turn
        // key held one frame would turn the body 27 degrees.
        let facing = |degrees: f32| {
            let mut p = at_a_door::at(0.0);
            pyreal_primitives::frame::set_heading(&mut p.frame, degrees);
            p
        };
        let mut out = Vec::new();
        travel.follow(&facing(80.0), &mut out);
        out.clear();
        travel.now = 0.2;
        travel.follow(&facing(80.0), &mut out);
        assert!(
            out.iter()
                .any(|c| matches!(c, TravelCommand::Face(h) if (h - 90.0).abs() < 0.5)),
            "{out:?}"
        );
        assert!(
            !out.iter()
                .any(|c| matches!(c, TravelCommand::Turn(Some(_)))),
            "{out:?}"
        );
    }

    #[test]
    fn a_door_slow_to_open_opens_on_its_second_go_and_the_walk_goes_through_it() {
        let mut walk = at_a_door::Walk::new();
        while walk.uses <= DOOR_TRIES {
            walk.frame(at_a_door::only_through_it);
            assert!(walk.wall < 60.0, "its second go never began");
        }
        assert_eq!(walk.uses, DOOR_TRIES + 1, "the first use of its second go");
        walk.door_is(DoorState::Open);
        walk.frame(at_a_door::only_through_it);
        walk.frame(at_a_door::only_through_it);
        let t = walk.travel.trip.as_ref().expect("the journey goes on");
        assert!(t.door.is_none(), "the walk is through with the door");
        assert_eq!(t.follower.as_ref().map(Follower::next_waypoint), Some(2));
        assert_eq!(walk.uses, DOOR_TRIES + 1, "and uses it no more");
    }

    /// A walk to a portal that the land does not join to the body plans the journey again without
    /// that portal; with no other way, the journey ends saying which portal no walk reaches.
    #[test]
    fn a_portal_no_walk_reaches_is_planned_round_and_named_when_nothing_else_leads_on() {
        let land = |x: f32, z: f32| {
            Position::new(
                CellId(0x9795_003C),
                Frame::new(Vec3::new(x, 75.0, z), Quat::IDENTITY),
            )
        };
        let (here, stand, dungeon) = (
            land(180.0, 76.3),
            Position::new(
                CellId(0x9395_0023),
                Frame::new(Vec3::new(102.4, 65.5, 224.0), Quat::IDENTITY),
            ),
            Position::new(
                CellId(0x01D4_01B1),
                Frame::new(Vec3::new(61.8, -22.5, 30.0), Quat::IDENTITY),
            ),
        );
        let tower = pyreal_navigation::PortalEdge {
            source: EdgeSource::Published,
            wcid: Some(375),
            name: String::from("Bellig Tower"),
            from: stand,
            to: Some(dungeon),
            verified: 0,
            uses: 0,
            failures: 0,
            levels: (None, None),
            retired: None,
            requires: Vec::new(),
            traits: Vec::new(),
        };
        let mut travel = Travel::new(StoreFiles::default());
        travel.planning = Some(Planning::held());
        travel.portals.merge([tower.clone()]);
        let mut trip = Trip::new(
            1,
            Purpose::Go,
            TravelTarget::Place(dungeon),
            TravelAllow::default(),
            0.0,
            0.0,
        );
        trip.goal = Some(dungeon);
        trip.journey = Some(Journey {
            legs: vec![
                Leg::Walk { to: stand },
                Leg::Portal { edge: tower },
                Leg::Walk { to: dungeon },
            ],
            seconds: 60.0,
        });
        travel.trip = Some(trip);
        let mut out = Vec::new();
        travel.walked(&here, stand, Err(NoPath::Unreachable), 1.0, &mut out);
        let t = travel.trip.as_ref().expect("the journey goes on");
        assert_eq!(t.unwalkable, [stand], "learned");
        match travel.planning.as_ref().and_then(Planning::last_asked) {
            Some(Job::Journey { portals, .. }) => assert!(
                portals.iter().all(|e| e.name != "Bellig Tower"),
                "planned again without it: {portals:?}"
            ),
            other => panic!("planned again: {other:?}"),
        }
        // Nothing else leads there: the journey ends, naming the portal.
        travel.planned(
            &here,
            Some(dungeon),
            None,
            None,
            Some(format!("{UNWALKABLE} Bellig Tower")),
            &mut out,
        );
        assert!(travel.trip.is_none(), "over");
        let why = travel.take_events().into_iter().find_map(|e| match e {
            TravelEvent::Failed { reason, .. } => Some(reason),
            _ => None,
        });
        assert_eq!(why.as_deref(), Some("no walk reaches Bellig Tower"));
    }

    /// What a trip learned no walk reaches holds for the land the body walked on: set down
    /// somewhere new by a portal, it is forgotten.
    #[test]
    fn a_portal_no_walk_reached_is_tried_again_once_a_portal_sets_the_body_down_elsewhere() {
        let at = |cell: u32, x: f32, z: f32| {
            Position::new(
                CellId(cell),
                Frame::new(Vec3::new(x, 65.0, z), Quat::IDENTITY),
            )
        };
        let (here, plateau, goal) = (
            at(0x9395_001E, 70.0, 114.0),
            at(0x9395_0023, 98.4, 224.0),
            at(0x01D4_021B, 40.0, 114.0),
        );
        let mut travel = Travel::new(StoreFiles::default());
        travel.planning = Some(Planning::held());
        let mut trip = Trip::new(
            1,
            Purpose::Go,
            TravelTarget::Place(goal),
            TravelAllow::default(),
            0.0,
            0.0,
        );
        trip.goal = Some(goal);
        trip.unwalkable.push(at(0x9395_0023, 102.4, 224.0));
        trip.journey = Some(Journey {
            legs: vec![
                Leg::Portal {
                    edge: pyreal_navigation::PortalEdge {
                        source: EdgeSource::Published,
                        wcid: Some(28_000),
                        name: String::from("Bellig Top"),
                        from: here,
                        to: Some(plateau),
                        verified: 0,
                        uses: 0,
                        failures: 0,
                        levels: (None, None),
                        retired: None,
                        requires: Vec::new(),
                        traits: Vec::new(),
                    },
                },
                Leg::Walk { to: goal },
            ],
            seconds: 60.0,
        });
        travel.trip = Some(trip);
        let sighting = PortalSighting {
            wcid: Some(28_000),
            name: String::from("Bellig Top"),
            position: here,
        };
        let watch = TeleportWatch {
            before: here,
            since: 0.0,
            wait: PORTAL_WAIT,
        };
        travel.wall = 1.0;
        let mut out = Vec::new();
        travel.wait_frame(&plateau, true, &Awaited::Portal(sighting), &watch, &mut out);
        let t = travel.trip.as_ref().expect("the journey goes on");
        assert!(t.unwalkable.is_empty(), "{:?}", t.unwalkable);
    }

    #[test]
    fn on_a_portal_leg_the_travel_asks_for_the_portals_class_whatever_its_kind() {
        let at = |x: f32| {
            Position::new(
                CellId(0x316D_002A),
                Frame::new(Vec3::new(x, 44.6, 258.0), Quat::IDENTITY),
            )
        };
        let mut travel = Travel::new(StoreFiles::default());
        assert_eq!(travel.portal_class_on_the_way(), None, "no journey");
        let mut trip = Trip::new(
            1,
            Purpose::Go,
            TravelTarget::Place(at(170.9)),
            TravelAllow::default(),
            0.0,
            0.0,
        );
        // The Resonant Portal is a creature that sends by a spell when used.
        trip.journey = Some(Journey {
            legs: vec![
                Leg::Portal {
                    edge: pyreal_navigation::PortalEdge {
                        source: EdgeSource::Hint,
                        wcid: Some(40_104),
                        name: String::from("Resonant Portal"),
                        from: at(132.4),
                        to: Some(at(170.9)),
                        verified: 0,
                        uses: 0,
                        failures: 0,
                        levels: (Some(50), Some(999)),
                        retired: None,
                        requires: Vec::new(),
                        traits: Vec::new(),
                    },
                },
                Leg::Walk { to: at(175.0) },
            ],
            seconds: 30.0,
        });
        travel.trip = Some(trip);
        assert_eq!(travel.portal_class_on_the_way(), Some(40_104));
        if let Some(t) = travel.trip.as_mut() {
            t.leg = 1;
        }
        assert_eq!(travel.portal_class_on_the_way(), None, "walking on");
    }

    #[test]
    fn a_walk_with_no_route_and_no_door_shut_on_it_still_fails_as_no_route() {
        let mut walk = at_a_door::Walk::new();
        let t = walk.travel.trip.as_mut().expect("a journey");
        t.follower = None;
        t.walking = Some((1, at_a_door::at(9.0)));
        let why = walk.until_it_ends(|_| Err(NoPath::Unreachable));
        assert_eq!(why.as_deref(), Some("no_route"));
        assert_eq!(walk.uses, 0);
    }

    #[test]
    fn a_walk_with_a_door_on_the_way_shows_as_walk_door_walk() {
        let at = |x: f32| {
            Position::new(
                CellId(0x0106_0104),
                Frame::new(Vec3::new(x, 0.0, 0.0), Quat::IDENTITY),
            )
        };
        let w = |x: f32, door: Option<u32>| pyreal_navigation::Waypoint {
            position: at(x),
            action: door.map(|d| WaypointAction::OpenDoor(ObjectId(d))),
        };
        let path = NavPath {
            waypoints: vec![w(0.0, None), w(5.0, Some(0x7A9B_401A)), w(9.0, None)],
            legs: Vec::new(),
            goal_offset: 0.0,
            cuts: Vec::new(),
        };
        let legs = walk_legs(at(9.0), Some(&path));
        let kinds: Vec<&str> = legs.iter().map(TravelLeg::kind).collect();
        assert_eq!(kinds, ["walk", "door", "walk"]);
        assert_eq!(
            legs[1],
            TravelLeg::Door {
                object: ObjectId(0x7A9B_401A),
                at: at(5.0)
            }
        );
        let TravelLeg::Walk { path, .. } = &legs[2] else {
            panic!("a walk")
        };
        assert_eq!(path, &vec![at(5.0), at(9.0)]);
    }

    #[test]
    fn a_hand_back_uses_the_person_waits_for_the_token_then_gives_it_back_until_it_is_taken() {
        let token = ObjectId(0x8000_0232);
        let mut tries = HandBackTries::default();
        // No token: the person is used, then waited on, then used again.
        assert_eq!(tries.next(None, 1.0), HandBackMove::Use(1));
        assert_eq!(tries.next(None, 1.0 + TOKEN_WAIT - 0.1), HandBackMove::Wait);
        assert_eq!(tries.next(None, 1.0 + TOKEN_WAIT), HandBackMove::Use(2));
        // The token comes: held a moment first, while the person finishes talking.
        let came = 20.0;
        assert_eq!(tries.next(Some(token), came), HandBackMove::Wait);
        assert_eq!(
            tries.next(Some(token), came + TOKEN_SETTLE - 0.1),
            HandBackMove::Wait
        );
        assert_eq!(
            tries.next(Some(token), came + TOKEN_SETTLE),
            HandBackMove::Give(token, 1)
        );
        // Still in the pack: given again only after a while, and not without end.
        let first = came + TOKEN_SETTLE;
        assert_eq!(tries.next(Some(token), first + 1.0), HandBackMove::Wait);
        assert_eq!(
            tries.next(Some(token), first + GIVE_WAIT),
            HandBackMove::Give(token, 2)
        );
        // Gone from the pack after a give: taken.
        assert_eq!(
            tries.next(None, first + GIVE_WAIT + 1.0),
            HandBackMove::Taken
        );
        // Given every time and never taken: given up.
        let mut stubborn = HandBackTries::default();
        let mut now = 0.0;
        let mut gives = 0;
        loop {
            match stubborn.next(Some(token), now) {
                HandBackMove::Give(..) => gives += 1,
                HandBackMove::NotTaken(n) => {
                    assert_eq!((n, gives), (GIVES, GIVES));
                    break;
                }
                HandBackMove::Wait => {}
                other => panic!("{other:?}"),
            }
            now += 0.5;
        }
        // No token in all the uses: given up.
        let mut empty = HandBackTries::default();
        let mut now = 0.0;
        loop {
            match empty.next(None, now) {
                HandBackMove::NoToken(n) => {
                    assert_eq!(n, TOKEN_USES);
                    break;
                }
                HandBackMove::Use(_) | HandBackMove::Wait => {}
                other => panic!("{other:?}"),
            }
            now += 0.5;
        }
    }

    #[test]
    fn a_hand_back_sends_where_a_portal_out_of_the_persons_dungeon_sends() {
        let place = |cell: u32, x: f32, y: f32| {
            Position::new(
                CellId(cell),
                Frame::new(Vec3::new(x, y, 0.0), Quat::IDENTITY),
            )
        };
        let mut t = Travel::new(StoreFiles::default());
        let text = "dereth-navigation-store\t1\nworld\tW\n\
            portal\tpublished\t29338\tExit to Holtburg\t0x86020169 158.641 -149.516 -6.063\t0xA9B40019 84.0 7.1 94.0\t0\t0\t0\t-\t-\t-\n\
            portal\tpublished\t1\tWithin\t0x86020273 70.0 -40.0 0.0\t0x8602021E 50.0 -54.0 0.0\t0\t0\t0\t-\t-\t-\n\
            portal\tpublished\t2\tElsewhere\t0x7F030169 158.641 -149.516 -6.063\t0xDA55001D 84.8 99.0 20.0\t0\t0\t0\t-\t-\t-\n";
        assert_eq!(t.set_published(text), Ok(3));
        t.load_store("W");
        let jonathan = HandBackSeen {
            object: ObjectId(0x8000_0116),
            name: String::from("Jonathan"),
            at: place(0x8602_01B0, 22.1, -19.1),
            token: String::from("Academy Exit Token"),
            question: String::from("Leave?"),
        };
        t.hand_backs = vec![jonathan.clone()];
        let offered = t.hand_backs();
        assert_eq!(offered.len(), 1);
        // The exit of his own dungeon; not the portal that stays inside it, nor another's.
        assert_eq!(offered[0].to.cell, CellId(0xA9B4_0019));
        assert_eq!(offered[0].object, Some(jonathan.object));
        // A dungeon whose way out is not known offers no hand-back.
        t.hand_backs = vec![HandBackSeen {
            at: place(0x8C04_01B0, 22.1, -19.1),
            ..jonathan
        }];
        assert!(t.hand_backs().is_empty());
    }

    /// Frames of the travel answering a walking route over the retail data: a dungeon's region
    /// built for the first route there, a window of landblocks round two places a landblock
    /// apart, and a long winding walk over hills. Each frame is the travel's whole step, as the
    /// client runs it once a frame.
    mod frames {
        use super::*;

        pub(super) struct Scene {
            pub name: &'static str,
            pub from: Position,
            pub to: Position,
        }

        fn at(cell: u32, x: f32, y: f32, z: f32) -> Position {
            Position::new(CellId(cell), Frame::new(Vec3::new(x, y, z), Quat::IDENTITY))
        }

        /// A place on the ground of landblock `block`.
        fn ground(land: &DatLandSource, block: u16, x: f32, y: f32) -> Position {
            let z = land
                .ground_height(LandblockId(block), x, y)
                .expect("the landblock has terrain");
            let mut cell = CellId((u32::from(block) << 16) | 1);
            let mut o = Vec3::new(x, y, z);
            assert!(pyreal_physics::landdefs::adjust_to_outside(
                &mut cell, &mut o
            ));
            Position::new(cell, Frame::new(o, Quat::IDENTITY))
        }

        pub(super) fn scenes(land: &DatLandSource) -> Vec<Scene> {
            vec![
                Scene {
                    name: "the Academy's outer courtyard to the hive's floor",
                    from: at(0x8602_02C3, 119.0, -141.0, 0.0),
                    to: at(0x8602_0101, 148.5, -236.75, -11.1),
                },
                Scene {
                    name: "Holtburg to the landblock north of it",
                    from: ground(land, 0xA9B4, 20.0, 20.0),
                    to: ground(land, 0xA9B5, 150.0, 120.0),
                },
                Scene {
                    name: "across the hills",
                    from: ground(land, 0xB5BF, 20.0, 96.0),
                    to: ground(land, 0xB5BF, 170.0, 96.0),
                },
            ]
        }

        /// What answering one route cost the frames: how many frames it took, the longest of
        /// them and their sum, in milliseconds, and the answer.
        pub(super) struct Cost {
            pub frames: u32,
            pub worst_ms: f64,
            pub total_ms: f64,
            pub route: Option<Result<TravelRoute, String>>,
        }

        /// The route of `scene` asked for and answered, frame by frame; with `paced`, each frame
        /// waits a moment before the next, as a client's do, while the planning's own thread works.
        pub(super) fn answer(
            travel: &mut Travel,
            land: &Arc<DatLandSource>,
            store: &Arc<RetailDatStore>,
            scene: &Scene,
            id: u64,
            paced: bool,
        ) -> Cost {
            travel.request(TravelRequest::Route {
                id,
                target: TravelTarget::Place(scene.to),
                from: None,
                near: None,
            });
            let mut cost = Cost {
                frames: 0,
                worst_ms: 0.0,
                total_ms: 0.0,
                route: None,
            };
            let object = |_: ObjectId| None;
            let holds = |_: &str| None;
            let started = std::time::Instant::now();
            while cost.route.is_none() && started.elapsed().as_secs_f64() < 60.0 {
                let input = TravelInput {
                    now: f64::from(cost.frames) / 30.0,
                    wall: f64::from(cost.frames) / 30.0,
                    at: Some(scene.from),
                    idle: true,
                    land: Some(land),
                    store,
                    character: CharacterState::default(),
                    stance: Stance::default(),
                    portals: Vec::new(),
                    world: Some(String::from("frames")),
                    player_input: false,
                    approach: Approach::None,
                    fizzled: false,
                    too_recent: false,
                    object: &object,
                    use_of: &|_| None,
                    hand_backs: Vec::new(),
                    holds: &holds,
                    answer: None,
                    dead: false,
                };
                let t = std::time::Instant::now();
                let _ = travel.use_time(&input);
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                cost.frames += 1;
                cost.worst_ms = cost.worst_ms.max(ms);
                cost.total_ms += ms;
                for e in travel.take_events() {
                    if let TravelEvent::Route { id: got, route } = e {
                        if got == id {
                            cost.route = Some(route);
                        }
                    }
                }
                if paced {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            }
            cost
        }
    }

    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_route_through_a_window_of_landblocks_never_built_is_answered_without_holding_a_frame() {
        let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let scenes = |land: &DatLandSource| frames::scenes(land).remove(1);
        // On a thread of its own: the frames go on as the window is built and the route planned,
        // seconds of work that once held one frame.
        let land = Arc::new(DatLandSource::new(Arc::clone(&store), &region).expect("the land"));
        let mut travel = Travel::new(StoreFiles::default());
        let scene = scenes(&land);
        let threaded = frames::answer(&mut travel, &land, &store, &scene, 1, true);
        let route = threaded.route.expect("answered").expect("a route");
        assert!(route.length > 100.0, "{}", route.length);
        assert!(
            threaded.frames > 1,
            "answered in the frame that asked: {} frames",
            threaded.frames
        );
        // A step of each frame, where there is no thread: the same route, a landblock's cells or
        // a slice of the search at a time, spread over frames.
        let land = Arc::new(DatLandSource::new(Arc::clone(&store), &region).expect("the land"));
        let mut travel = Travel::new(StoreFiles::default());
        travel.planning = Some(
            Planning::in_frame(&land, &store)
                .expect("a planner")
                .one_step_a_frame(),
        );
        let sliced = frames::answer(&mut travel, &land, &store, &scenes(&land), 1, false);
        assert_eq!(sliced.route, Some(Ok(route)));
        assert!(sliced.frames > 50, "{} frames", sliced.frames);
    }

    /// An object's use range is measured between the two bodies, as a use is: a walk to it ends
    /// within its use radius and both radii, less a margin, at least the margin; 3 metres where
    /// its use radius is not known.
    #[test]
    fn a_walk_to_use_an_object_ends_inside_its_use_range_between_the_two_bodies() {
        assert!((use_reach(Some(5.0), 0.3, 0.48) - 5.28).abs() < 1e-5);
        assert!((use_reach(Some(0.0), 0.0, 0.0) - USE_MARGIN).abs() < 1e-6);
        assert!((use_reach(Some(-0.1), 0.2, 0.2) - USE_MARGIN).abs() < 1e-6);
        assert!((use_reach(None, 0.3, 0.48) - OBJECT_REACH).abs() < 1e-6);
    }

    /// The route to an object in Holtburg, from the street, as the frames answer it: `use_radius`
    /// is the object's own, and it stands at `at`.
    fn route_to_object(
        land: &Arc<DatLandSource>,
        store: &Arc<RetailDatStore>,
        from: Position,
        at: Position,
        use_radius: Option<f32>,
    ) -> Result<TravelRoute, String> {
        let him = ObjectId(0x7A9B_4001);
        let mut travel = Travel::new(StoreFiles::default());
        travel.request(TravelRequest::Route {
            id: 1,
            target: TravelTarget::Object(him),
            from: None,
            near: None,
        });
        let object = |id: ObjectId| (id == him).then_some(at);
        let use_of = |id: ObjectId| {
            (id == him).then_some(ObjectUse {
                use_radius,
                setup: None,
                scale: 1.0,
            })
        };
        let holds = |_: &str| None;
        let started = std::time::Instant::now();
        let mut frames = 0u32;
        while started.elapsed().as_secs_f64() < 60.0 {
            let input = TravelInput {
                now: f64::from(frames) / 30.0,
                wall: f64::from(frames) / 30.0,
                at: Some(from),
                idle: true,
                land: Some(land),
                store,
                character: CharacterState::default(),
                stance: Stance::default(),
                portals: Vec::new(),
                world: Some(String::from("use range")),
                player_input: false,
                approach: Approach::None,
                fizzled: false,
                too_recent: false,
                object: &object,
                use_of: &use_of,
                hand_backs: Vec::new(),
                holds: &holds,
                answer: None,
                dead: false,
            };
            let _ = travel.use_time(&input);
            frames += 1;
            for e in travel.take_events() {
                if let TravelEvent::Route { id: 1, route } = e {
                    return route;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        Err(String::from("never answered"))
    }

    /// Holtburg's elder shopkeeper keeps a booth no walk gets into, opening onto the street through
    /// a window. From the street, a route to him with his own 5 metres of use radius ends at his
    /// window, within his use range between the two bodies; one used from no further than 0.6
    /// metres finds none. Something standing in the open street, used from where its body
    /// touches the character's, is walked right up to, not stopped 3 metres short of.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_route_to_an_object_ends_within_its_use_range() {
        let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let land = Arc::new(DatLandSource::new(Arc::clone(&store), &region).expect("the land"));
        let ground = |x: f32, y: f32| {
            let z = land
                .ground_height(LandblockId(0xA9B4), x, y)
                .expect("terrain");
            let mut cell = CellId(0xA9B4_0001);
            let mut o = Vec3::new(x, y, z);
            assert!(pyreal_physics::landdefs::adjust_to_outside(
                &mut cell, &mut o
            ));
            Position::new(cell, Frame::new(o, Quat::IDENTITY))
        };
        let shopkeeper = Position::new(
            CellId(0xA9B4_0141),
            Frame::new(Vec3::new(139.234, 18.329, 94.005), Quat::IDENTITY),
        );
        let street = ground(139.2, 26.0);
        let end = |r: &TravelRoute| *r.points.last().expect("a corner");
        let far = |p: &Position, to: &Position| pyreal_navigation::global_distance(p, to);

        let route = route_to_object(&land, &store, street, shopkeeper, Some(5.0)).expect("a route");
        let reach = use_reach(Some(5.0), 0.0, pyreal_navigation::Agent::human().radius);
        assert!(far(&end(&route), &shopkeeper) <= reach + 0.5, "{route:?}");

        let tight = route_to_object(&land, &store, street, shopkeeper, Some(0.6));
        assert!(tight.is_err(), "{tight:?}");

        let open = ground(139.2, 40.0);
        let route = route_to_object(&land, &store, street, open, Some(0.0)).expect("a route");
        assert!(far(&end(&route), &open) <= 1.0, "{route:?}");
    }

    /// The rooms of Glenden Wood Dungeon asked from a cell's middle, the frames going on as the
    /// app's do (an idle frame when the travel wants nothing): the answer and the frames it took.
    fn glenden_wood_rooms(
        travel: &mut Travel,
        land: &Arc<DatLandSource>,
        store: &Arc<RetailDatStore>,
        then: impl Fn(&mut Travel, u32),
    ) -> (
        Option<Result<Arc<pyreal_navigation::RoomGraph>, String>>,
        u32,
    ) {
        land.load_block_cells(LandblockId(0x01E3));
        let at = middle(land, CellId(0x01E3_0100)).expect("the cell");
        travel.request(TravelRequest::Rooms { id: 7 });
        let object = |_: ObjectId| None;
        let holds = |_: &str| None;
        let started = std::time::Instant::now();
        let mut frames = 0;
        while started.elapsed().as_secs_f64() < 120.0 {
            let input = TravelInput {
                now: f64::from(frames) / 30.0,
                wall: f64::from(frames) / 30.0,
                at: Some(at),
                idle: true,
                land: Some(land),
                store,
                character: CharacterState::default(),
                stance: Stance::default(),
                portals: Vec::new(),
                world: Some(String::from("rooms")),
                player_input: false,
                approach: Approach::None,
                fizzled: false,
                too_recent: false,
                object: &object,
                use_of: &|_| None,
                hand_backs: Vec::new(),
                holds: &holds,
                answer: None,
                dead: false,
            };
            if travel.wanted() || travel.planning.is_none() {
                let _ = travel.use_time(&input);
            } else {
                travel.idle(Some(&at));
            }
            frames += 1;
            for e in travel.take_events() {
                if let TravelEvent::Rooms { id: 7, rooms } = e {
                    return (Some(rooms), frames);
                }
            }
            then(travel, frames);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        (None, frames)
    }

    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_dungeons_rooms_are_answered_while_other_plans_come_and_go() {
        let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let land = Arc::new(DatLandSource::new(Arc::clone(&store), &region).expect("the land"));
        let mut travel = Travel::new(StoreFiles::default());
        // A walk asked and stopped meanwhile, as a halt does, leaves the search to finish.
        let (rooms, frames) = glenden_wood_rooms(&mut travel, &land, &store, |t, f| {
            if f == 2 {
                let to = middle(&land, CellId(0x01E3_0120)).expect("the cell");
                t.request(TravelRequest::Route {
                    id: 8,
                    target: TravelTarget::Place(to),
                    from: None,
                    near: None,
                });
                t.request(TravelRequest::Cancel {
                    id: 8,
                    reason: String::from("stopped"),
                });
            }
        });
        let g = rooms.expect("answered").expect("found");
        assert!(g.len() > 100, "{} rooms in {frames} frames", g.len());
    }

    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_dungeons_rooms_are_answered_with_nothing_else_asked() {
        let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let land = Arc::new(DatLandSource::new(Arc::clone(&store), &region).expect("the land"));
        let mut travel = Travel::new(StoreFiles::default());
        // The search keeps the travel wanted, so no idle frame takes its answer and drops it.
        let (rooms, frames) = glenden_wood_rooms(&mut travel, &land, &store, |_, _| {});
        let g = rooms.expect("answered").expect("found");
        assert!(g.len() > 100, "{} rooms in {frames} frames", g.len());
    }

    /// RynthAi's patrol of Glenden Wood Dungeon asked from a cell's middle, built off the frame
    /// over the dungeon's map: answered once, its lines logged, and asked again from the same
    /// dungeon it is built over the map kept from the first.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_dungeon_patrol_is_answered_off_the_frame() {
        let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let land = Arc::new(DatLandSource::new(Arc::clone(&store), &region).expect("the land"));
        let mut travel = Travel::new(StoreFiles::default());
        land.load_block_cells(LandblockId(0x01E3));
        let at = middle(&land, CellId(0x01E3_0100)).expect("the cell");
        let o = at.frame.origin;
        let ask = pyreal_navigation::dungeon::PatrolAsk::new(
            at.cell.0,
            f64::from(o.x),
            f64::from(o.y),
            f64::from(o.z),
        );
        let object = |_: ObjectId| None;
        let holds = |_: &str| None;
        let mut answers = Vec::new();
        for id in [11, 12] {
            travel.request(TravelRequest::DungeonPatrol {
                id,
                ask: Box::new(ask.clone()),
            });
            let started = std::time::Instant::now();
            let mut frames = 0_u32;
            'frames: while started.elapsed().as_secs_f64() < 120.0 {
                let input = TravelInput {
                    now: f64::from(frames) / 30.0,
                    wall: f64::from(frames) / 30.0,
                    at: Some(at),
                    idle: true,
                    land: Some(&land),
                    store: &store,
                    character: CharacterState::default(),
                    stance: Stance::default(),
                    portals: Vec::new(),
                    world: Some(String::from("patrol")),
                    player_input: false,
                    approach: Approach::None,
                    fizzled: false,
                    too_recent: false,
                    object: &object,
                    use_of: &|_| None,
                    hand_backs: Vec::new(),
                    holds: &holds,
                    answer: None,
                    dead: false,
                };
                if travel.wanted() || travel.planning.is_none() {
                    let _ = travel.use_time(&input);
                } else {
                    travel.idle(Some(&at));
                }
                frames += 1;
                for e in travel.take_events() {
                    if let TravelEvent::DungeonPatrol { id: got, outcome } = e {
                        assert_eq!(got, id);
                        answers.push(outcome);
                        break 'frames;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        assert_eq!(answers.len(), 2, "both answered");
        for a in &answers {
            let b = a.result.as_ref().expect("a patrol");
            assert_eq!(b.landblock, 0x01E3);
            assert!(b.route.points.len() > 10, "{} points", b.route.points.len());
            assert!(b.start_idx < b.route.points.len());
            assert!(a
                .log
                .iter()
                .any(|l| l.starts_with("DunNav-Patrol wp build: player cell 01E30100")));
        }
        assert_eq!(
            answers[0].result, answers[1].result,
            "the same patrol again"
        );
    }

    #[test]
    #[ignore = "instrument: prints the frames a walking route costs, over the retail dats"]
    fn frames_a_walking_route_costs() {
        let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        println!("| planning | route | frames | worst frame ms | frames' sum ms | answered |");
        println!("|---|---|---|---|---|---|");
        for in_frame in [false, true] {
            let land = Arc::new(DatLandSource::new(Arc::clone(&store), &region).expect("the land"));
            let mut travel = Travel::new(StoreFiles::default());
            if in_frame {
                travel.planning = Some(Planning::in_frame(&land, &store).expect("a planner"));
            }
            for (i, scene) in frames::scenes(&land).iter().enumerate() {
                let c = frames::answer(&mut travel, &land, &store, scene, i as u64 + 1, !in_frame);
                println!(
                    "| {} | {} | {} | {:.1} | {:.1} | {} |",
                    if in_frame {
                        "a slice of each frame"
                    } else {
                        "a thread"
                    },
                    scene.name,
                    c.frames,
                    c.worst_ms,
                    c.total_ms,
                    match &c.route {
                        Some(Ok(r)) => format!("{:.0} m", r.length),
                        Some(Err(e)) => e.clone(),
                        None => String::from("not in a minute"),
                    }
                );
            }
        }
    }

    /// What planning the way of each leg of a route costs: a first plan in a new part of the land
    /// builds the ground round it, the next ones in it only search.
    #[test]
    #[ignore = "instrument: prints what planning a route's legs costs, over the retail dats"]
    fn planning_a_routes_legs_costs() {
        use pyreal_navigation::{Done, Task};
        use pyreal_primitives::num::math;
        let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let land = Arc::new(DatLandSource::new(Arc::clone(&store), &region).expect("the land"));
        let ground = |x: f32, y: f32| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let (bx, by) = ((x / 192.0) as u16, (y / 192.0) as u16);
            let block = LandblockId(bx << 8 | by);
            let (lx, ly) = (x - f32::from(bx) * 192.0, y - f32::from(by) * 192.0);
            let z = land.ground_height(block, lx, ly).unwrap_or(0.0);
            let mut cell = CellId(u32::from(block.0) << 16 | 1);
            let mut o = Vec3::new(lx, ly, z);
            pyreal_physics::landdefs::adjust_to_outside(&mut cell, &mut o);
            Position::new(cell, Frame::new(o, Quat::IDENTITY))
        };
        // Rings of points round Holtburg and round the hills north-east of it, and one far leg.
        let ring = |cx: f32, cy: f32, r: f32, n: u16| -> Vec<Position> {
            (0..=n)
                .map(|i| {
                    let a = f32::from(i) / f32::from(n) * std::f32::consts::TAU;
                    ground(cx + math::sinf(a) * r, cy + math::cosf(a) * r)
                })
                .collect()
        };
        let (hx, hy) = (0xA9 as f32 * 192.0 + 96.0, 0xB4 as f32 * 192.0 + 96.0);
        let (kx, ky) = (0xB5 as f32 * 192.0 + 96.0, 0xBF as f32 * 192.0 + 96.0);
        let line = |x: f32, y: f32, d: f32| vec![ground(x, y), ground(x + d, y)];
        let routes = [
            ("Holtburg, 40 points 24 m apart", ring(hx, hy, 150.0, 40)),
            ("Holtburg, 40 points 60 m apart", ring(hx, hy, 380.0, 40)),
            ("hills, 40 points 60 m apart", ring(kx, ky, 380.0, 40)),
            ("hills, 100 points 60 m apart", ring(kx, ky, 950.0, 100)),
            ("one leg of 1.1 km", line(hx, hy, 1100.0)),
            ("one leg of 3 km", line(hx, hy, 3000.0)),
            ("one leg of 8 km", line(kx, ky, 8000.0)),
        ];
        println!("| route | legs | found | first ms | median ms | worst ms | all ms | corners median/most | longer than straight |");
        println!("|---|---|---|---|---|---|---|---|---|");
        for (name, points) in routes {
            let mut nav = planner(&land, &store).expect("a planner");
            let (mut ms, mut corners, mut found) = (Vec::new(), Vec::new(), 0);
            let (mut walked, mut straight) = (0.0, 0.0);
            let began = std::time::Instant::now();
            for w in points.windows(2) {
                // Each route is given a few seconds: the whole takes about a minute.
                if began.elapsed().as_secs() >= 8 {
                    break;
                }
                let t = std::time::Instant::now();
                preload(&land, w[0].cell, w[1].cell);
                let done = nav.run(Task::route(w[0], w[1], Some(6.0)));
                ms.push(t.elapsed().as_secs_f64() * 1000.0);
                if let Done::Route(Ok((path, whole))) = done {
                    found += 1;
                    corners.push(path.waypoints.len());
                    if whole {
                        walked += path.length();
                        straight += global_distance(&w[0], &w[1]);
                    }
                }
            }
            let (first, all) = (ms[0], ms.iter().sum::<f64>());
            ms.sort_by(f64::total_cmp);
            corners.sort_unstable();
            println!(
                "| {name} | {} of {} | {found} | {first:.0} | {:.1} | {:.0} | {all:.0} | {}/{} | {:.2} |",
                ms.len(),
                points.len() - 1,
                ms[ms.len() / 2],
                ms[ms.len() - 1],
                corners.get(corners.len() / 2).copied().unwrap_or(0),
                corners.last().copied().unwrap_or(0),
                walked / straight.max(1.0),
            );
        }
    }

    /// A large object that comes in sight across the way ahead (a fence of posts 8 m long, its
    /// middle 3.5 m off the way, the way crossing it near its end) sends the walk round it by a new
    /// route before the body walks into it; the same fence standing 3 m clear of the way does not.
    #[test]
    fn a_large_object_whose_shapes_cross_the_way_ahead_sends_the_walk_round_it() {
        use at_a_door::at;
        // Nine posts a metre apart, 4 m either side of where it stands, across the way at x = 10.
        let fence = |id: u32, off: f32| {
            let posts = (0..9)
                .map(|i| pyreal_primitives::shape::CylSphere {
                    low_pt: Vec3::new(0.0, i as f32 - 4.0, 0.0),
                    radius: 0.3,
                    height: 2.0,
                })
                .collect();
            let setup = SetupGeometry {
                cyl_spheres: posts,
                ..SetupGeometry::default()
            };
            let mut p = at(10.0);
            p.frame.origin.y = off;
            WorldObstacle {
                obstacle: Obstacle {
                    id: ObjectId(id),
                    position: p,
                    setup: Arc::new(setup),
                    scale: 1.0,
                    kind: ObstacleKind::Solid,
                },
                name: String::from("Fence"),
            }
        };
        let walking = || {
            let mut travel = Travel::new(StoreFiles::default());
            travel.planning = Some(Planning::held());
            let mut trip = Trip::new(
                1,
                Purpose::Go,
                TravelTarget::Place(at(30.0)),
                TravelAllow::default(),
                0.0,
                0.0,
            );
            trip.step = Some(Step::Walk {
                target: at(30.0),
                last: true,
            });
            travel.trip = Some(trip);
            let straight = NavPath {
                waypoints: [0.0, 30.0]
                    .into_iter()
                    .map(|x| pyreal_navigation::Waypoint {
                        position: at(x),
                        action: None,
                    })
                    .collect(),
                legs: Vec::new(),
                goal_offset: 0.0,
                cuts: Vec::new(),
            };
            travel.follow_route(straight, true);
            travel
        };
        // Its middle 3.5 m off the way: two posts stand half a metre either side of it, though
        // where it stands is not within 3 m of anything the way passes through.
        let mut crossing = walking();
        crossing.set_obstacles(vec![fence(7, 3.5)], Some(&at(0.0)));
        assert_eq!(
            crossing
                .trip
                .as_ref()
                .and_then(|t| t.route_dirty.clone())
                .as_deref(),
            Some("Fence 00000007"),
            "planned again round it"
        );
        // Its nearest post 3 m off the way: left be.
        let mut clear = walking();
        clear.set_obstacles(vec![fence(8, 7.0)], Some(&at(0.0)));
        assert_eq!(
            clear.trip.as_ref().and_then(|t| t.route_dirty.clone()),
            None
        );
    }

    /// A house's barrier that comes to stand across the way ahead (the land cell of a villa shut
    /// to the character, its corner cut by the way) sends the walk round it by a new route before
    /// the body is stopped there, and the planning is handed the fenced cells; the same barrier
    /// 2 m clear of the way, or one already known, does not.
    #[test]
    fn a_house_barrier_across_the_way_ahead_sends_the_walk_round_it() {
        // Outdoors in landblock 0x9390, at (x, y) metres.
        let land = |x: f32, y: f32| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let index = (x / 24.0) as u32 * 8 + (y / 24.0) as u32 + 1;
            Position::new(
                CellId(0x9390_0000 | index),
                Frame::new(Vec3::new(x, y, 30.0), Quat::IDENTITY),
            )
        };
        // The villa's land cell: 96 to 120 m east, 24 to 48 m north.
        let villa = CellId(0x9390_0022);
        let walking = |x: f32| {
            let mut travel = Travel::new(StoreFiles::default());
            travel.planning = Some(Planning::held());
            let mut trip = Trip::new(
                1,
                Purpose::Go,
                TravelTarget::Place(land(x, 10.0)),
                TravelAllow::default(),
                0.0,
                0.0,
            );
            trip.step = Some(Step::Walk {
                target: land(x, 10.0),
                last: true,
            });
            travel.trip = Some(trip);
            let straight = NavPath {
                waypoints: [70.0, 10.0]
                    .into_iter()
                    .map(|y| pyreal_navigation::Waypoint {
                        position: land(x, y),
                        action: None,
                    })
                    .collect(),
                legs: Vec::new(),
                goal_offset: 0.0,
                cuts: Vec::new(),
            };
            travel.follow_route(straight, true);
            travel
        };
        let dirty = |t: &Travel| t.trip.as_ref().and_then(|t| t.route_dirty.clone());
        // South along x = 96.3: the body's width reaches into the villa's cell.
        let mut crossing = walking(96.3);
        crossing.set_fences(vec![villa]);
        assert_eq!(
            dirty(&crossing).as_deref(),
            Some("a house's barrier 93900022"),
            "planned again round it"
        );
        assert!(
            matches!(
                crossing.planning.as_ref().and_then(Planning::last_asked),
                Some(Job::Fences(f)) if f == &vec![villa]
            ),
            "the planning has the fenced cell"
        );
        // South along x = 94: 2 m clear of it.
        let mut clear = walking(94.0);
        clear.set_fences(vec![villa]);
        assert_eq!(dirty(&clear), None);
        // Known before the walk began, the route planned round it already: another fenced far off
        // changes nothing.
        let mut known = walking(96.3);
        known.fences = vec![villa];
        known.set_fences(vec![villa, CellId(0x9390_0001)]);
        assert_eq!(dirty(&known), None);
    }

    /// A walk keeps off every portal but the one it goes to: of four in sight, the one beside its
    /// way, the one the body stands by and the one 5 m past where it ends are handed to the
    /// planning as obstacles; the one it ends at is not.
    #[test]
    fn a_walk_keeps_off_every_portal_but_the_one_it_ends_at() {
        use at_a_door::at;
        let mut travel = Travel::new(StoreFiles::default());
        travel.planning = Some(Planning::held());
        let mut trip = Trip::new(
            1,
            Purpose::Go,
            TravelTarget::Place(at(30.0)),
            TravelAllow::default(),
            0.0,
            0.0,
        );
        trip.walking = Some((1, at(30.0)));
        travel.trip = Some(trip);
        let portal = |id: u32, x: f32| WorldObstacle {
            obstacle: Obstacle {
                id: ObjectId(id),
                position: at(x),
                setup: Arc::new(SetupGeometry::default()),
                scale: 1.0,
                kind: ObstacleKind::Portal,
            },
            name: String::from("Portal"),
        };
        let sent = |t: &Travel| match t.planning.as_ref().and_then(Planning::last_asked) {
            Some(Job::Obstacles(o)) => o.iter().map(|o| o.id.0).collect::<Vec<_>>(),
            other => panic!("the objects were not handed on: {other:?}"),
        };
        let four = || {
            vec![
                portal(1, 15.0),
                portal(2, 2.0),
                portal(3, 31.0),
                portal(4, 35.0),
            ]
        };
        travel.set_obstacles(four(), Some(&at(0.0)));
        assert_eq!(sent(&travel), vec![1, 2, 4], "all but the one it ends at");
        // Walked on past the first, it stands by it: still kept off.
        travel.set_obstacles(four(), Some(&at(14.0)));
        assert_eq!(sent(&travel), vec![1, 2, 4]);
    }

    /// The journey asked of the planning carries the character's player-killer status, and
    /// leaves out a portal that turns that status away.
    #[test]
    fn a_journey_leaves_out_the_portals_that_turn_the_characters_status_away() {
        use pyreal_navigation::{PkStatus, PortalEdge, Requirement};
        let at = |cell: u32, x: f32, y: f32| {
            Position::new(
                CellId(cell),
                Frame::new(Vec3::new(x, y, 0.005), Quat::IDENTITY),
            )
        };
        let (here, there) = (at(0xA9B4_0011, 10.0, 10.0), at(0xA9B6_0011, 10.0, 10.0));
        let arena = |name: &str, rule: Requirement, x: f32| PortalEdge {
            source: EdgeSource::Published,
            wcid: None,
            name: name.to_owned(),
            from: at(0xA9B4_0011, x, 20.0),
            to: Some(at(0xA9B6_0011, 20.0, 20.0)),
            verified: 0,
            uses: 0,
            failures: 0,
            levels: (None, None),
            retired: None,
            requires: vec![rule],
            traits: Vec::new(),
        };
        let asked = |pk: PkStatus| {
            let mut travel = Travel::new(StoreFiles::default());
            travel.planning = Some(Planning::held());
            travel.portals.merge([
                arena("Killers' Gate", Requirement::NoNpk, 20.0),
                arena("Peaceful Gate", Requirement::NoPk, 40.0),
            ]);
            travel.character = CharacterState {
                name: String::from("+Gatekeeper"),
                pk: Some(pk),
                ..CharacterState::default()
            };
            let mut trip = Trip::new(
                1,
                Purpose::Go,
                TravelTarget::Place(there),
                TravelAllow::default(),
                0.0,
                0.0,
            );
            trip.goal = Some(there);
            travel.trip = Some(trip);
            travel.plan_trip(&here, &mut Vec::new(), None);
            match travel.planning.as_ref().and_then(Planning::last_asked) {
                Some(Job::Journey {
                    portals,
                    pk: status,
                    ..
                }) => {
                    assert_eq!(*status, Some(pk), "the status goes with the journey");
                    portals.iter().map(|e| e.name.clone()).collect::<Vec<_>>()
                }
                j => panic!("no journey asked for: {j:?}"),
            }
        };
        assert_eq!(asked(PkStatus::Npk), ["Peaceful Gate"]);
        assert_eq!(asked(PkStatus::Pk), ["Killers' Gate"]);
    }

    /// The listed pools where the character is go to the planning, once while they stay the same.
    #[test]
    fn the_listed_pools_where_the_character_is_go_to_the_planning_once() {
        let mut travel = Travel::new(StoreFiles::default());
        travel.planning = Some(Planning::held());
        travel.set_pools(vec![0x6678_0115, 0x6678_0114]);
        assert!(matches!(
            travel.planning.as_ref().and_then(Planning::last_asked),
            Some(Job::Pools(c)) if c == &vec![0x6678_0114, 0x6678_0115]
        ));
        travel.planning = Some(Planning::held());
        travel.set_pools(vec![0x6678_0114, 0x6678_0115]);
        assert!(travel
            .planning
            .as_ref()
            .and_then(Planning::last_asked)
            .is_none());
    }

    /// A trip that keeps off traps tells the planning traps are walls before its journey is
    /// planned, and one that crosses them tells it they are costs again.
    #[test]
    fn a_trip_that_keeps_off_traps_makes_them_walls_for_its_journey() {
        let at = |cell: u32, x: f32, y: f32| {
            Position::new(
                CellId(cell),
                Frame::new(Vec3::new(x, y, -23.995), Quat::IDENTITY),
            )
        };
        let (north, south) = (at(0x5D45_013F, 70.0, -73.5), at(0x5D45_0144, 70.0, -82.0));
        let mut travel = Travel::new(StoreFiles::default());
        travel.planning = Some(Planning::held());
        let mut walls = |cross_traps: bool| {
            let allow = TravelAllow {
                cross_traps,
                ..TravelAllow::default()
            };
            let mut trip = Trip::new(1, Purpose::Go, TravelTarget::Place(south), allow, 0.0, 0.0);
            trip.goal = Some(south);
            travel.trip = Some(trip);
            travel.plan_trip(&north, &mut Vec::new(), None);
            assert!(matches!(
                travel.planning.as_ref().and_then(Planning::last_asked),
                Some(Job::Journey { .. })
            ));
            travel.traps_sent
        };
        assert_eq!(walls(false), Some(true));
        assert_eq!(walls(true), Some(false));
    }

    /// A held planning's journey for a character jumping at `jump` with `health`, on a trip that
    /// lets drops cost `share` of it: the highest drop and the falls' cost the travel asked for.
    fn falls_asked(
        jump: Option<f32>,
        health: Option<u32>,
        share: f32,
    ) -> (f32, Option<pyreal_navigation::FallCost>) {
        let at = |cell: u32, x: f32, y: f32| {
            Position::new(
                CellId(cell),
                Frame::new(Vec3::new(x, y, 0.005), Quat::IDENTITY),
            )
        };
        let (hall, shop) = (at(0x8602_0273, 70.0, -40.0), at(0x8602_032A, 70.7, -59.1));
        let mut travel = Travel::new(StoreFiles::default());
        travel.planning = Some(Planning::held());
        travel.character = CharacterState {
            name: String::from("+Climber"),
            level: Some(40),
            jump_speed: jump,
            health,
            ..CharacterState::default()
        };
        let allow = TravelAllow {
            fall_share: share,
            ..TravelAllow::default()
        };
        let mut trip = Trip::new(1, Purpose::Go, TravelTarget::Place(shop), allow, 0.0, 0.0);
        trip.goal = Some(shop);
        travel.trip = Some(trip);
        let mut out = Vec::new();
        travel.plan_trip(&hall, &mut out, None);
        match travel.planning.as_ref().and_then(Planning::last_asked) {
            Some(Job::Journey {
                highest_drop,
                falls,
                ..
            }) => (*highest_drop, *falls),
            j => panic!("no journey asked for: {j:?}"),
        }
    }

    /// The journey asked of the planning may take drops as high as the character's jump lands it
    /// unhurt from, unless the trip lets a drop cost a share of its health now: then as high as
    /// costs no more than that share. With its health not known, or its jump, as before.
    #[test]
    fn a_journey_asks_for_drops_that_cost_no_more_than_the_share_of_health_it_allows() {
        let asked =
            |jump: Option<f32>, health: Option<u32>, share: f32| falls_asked(jump, health, share).0;
        let unhurt = pyreal_navigation::survivable_drop(7.0);
        assert_eq!(asked(Some(7.0), Some(40), 0.0), unhurt);
        assert_eq!(asked(Some(7.0), None, 0.25), unhurt);
        assert_eq!(asked(None, Some(40), 0.25), 0.0);
        let quarter = asked(Some(7.0), Some(40), 0.25);
        assert_eq!(quarter, pyreal_navigation::affordable_drop(7.0, 10.0));
        assert!(quarter > unhurt + 1.0, "{quarter} against {unhurt}");
        assert!(pyreal_navigation::fall_damage(quarter - 0.05, 7.0) <= 10.0);
        assert!(pyreal_navigation::fall_damage(quarter + 0.05, 7.0) > 10.0);
    }

    /// A trip that takes no drops asks the planning for none, however far the character could fall.
    #[test]
    fn a_trip_that_takes_no_drops_asks_for_none() {
        let c = CharacterState {
            jump_speed: Some(15.0),
            health: Some(400),
            ..CharacterState::default()
        };
        let mut allow = TravelAllow {
            fall_share: 0.5,
            ..TravelAllow::default()
        };
        assert!(allow.highest_drop(&c) > 6.0);
        allow.drops = false;
        assert_eq!(allow.highest_drop(&c), 0.0);
    }

    /// The journey asked of the planning counts what its drops cost: the character's jump, and
    /// the trip's share of its health now as what they may cost together (none with no share or
    /// its health not known); with its jump not known, no drop is counted, as none is taken.
    #[test]
    fn a_journey_asks_that_its_drops_together_cost_no_more_than_the_share_of_health() {
        let asked =
            |jump: Option<f32>, health: Option<u32>, share: f32| falls_asked(jump, health, share).1;
        let budget = |f: Option<pyreal_navigation::FallCost>| f.map(|f| (f.jump_speed, f.budget));
        assert_eq!(budget(asked(Some(7.0), Some(40), 0.25)), Some((7.0, 10.0)));
        assert_eq!(budget(asked(Some(7.0), Some(40), 0.0)), Some((7.0, 0.0)));
        assert_eq!(budget(asked(Some(7.0), None, 0.25)), Some((7.0, 0.0)));
        assert_eq!(asked(None, Some(40), 0.25), None);
    }

    /// Colier Mine's hole: a ledge on the entrance's floor, 12 metres over the floor below.
    mod hole {
        use super::*;

        pub(super) fn at(cell: u32, x: f32, y: f32, z: f32) -> Position {
            Position::new(CellId(cell), Frame::new(Vec3::new(x, y, z), Quat::IDENTITY))
        }

        pub(super) fn drop() -> pyreal_navigation::DropLink {
            pyreal_navigation::DropLink {
                stand: at(0x01AE_0369, 139.0, -95.0, 0.0),
                land: at(0x01AE_024F, 139.0, -96.0, -12.0),
                height: 12.0,
            }
        }

        /// A journey from the ledge, down the hole and on to the floor below; at its drop.
        pub(super) fn at_the_ledge() -> Travel {
            let mut travel = Travel::new(StoreFiles::default());
            travel.planning = Some(Planning::held());
            let goal = at(0x01AE_01FE, 98.0, -28.3, -12.0);
            let mut trip = Trip::new(
                1,
                Purpose::Go,
                TravelTarget::Place(goal),
                TravelAllow::default(),
                0.0,
                0.0,
            );
            trip.goal = Some(goal);
            trip.journey = Some(Journey {
                legs: vec![
                    Leg::Walk { to: drop().stand },
                    Leg::Drop { drop: drop() },
                    Leg::Walk { to: goal },
                ],
                seconds: 20.0,
            });
            trip.leg = 1;
            travel.trip = Some(trip);
            let mut out = Vec::new();
            travel.start_leg(&drop().stand, &mut out);
            assert_eq!(
                out,
                [
                    TravelCommand::Face(180.0),
                    TravelCommand::Walk(true),
                    TravelCommand::Forward(true)
                ],
                "faces where it lands and walks at the ledge"
            );
            travel
        }

        pub(super) fn frame(travel: &mut Travel, wall: f64, p: &Position) -> Vec<TravelCommand> {
            travel.wall = wall;
            let mut out = Vec::new();
            travel.trip_frame(p, true, &mut out);
            out
        }
    }

    /// At a drop: faced where it lands and walking at the ledge, the body hops off it with the
    /// least jump; off the ledge its keys go; come to rest near where the drop lands, the journey
    /// walks on.
    #[test]
    fn a_drop_is_hopped_off_and_the_journey_walks_on_from_where_the_body_comes_down() {
        let mut travel = hole::at_the_ledge();
        let ledge = hole::drop().stand;
        assert_eq!(hole::frame(&mut travel, 0.1, &ledge), []);
        assert_eq!(
            hole::frame(&mut travel, 0.35, &ledge),
            [TravelCommand::Jump]
        );
        let falling = hole::at(0x01AE_024F, 139.0, -97.0, -4.0);
        assert_eq!(
            hole::frame(&mut travel, 0.8, &falling),
            [TravelCommand::Forward(false), TravelCommand::Walk(false)],
            "off the ledge, its keys go"
        );
        let down = hole::at(0x01AE_024F, 139.0, -101.6, -12.0);
        for k in 0..4 {
            let _ = hole::frame(&mut travel, 2.0 + f64::from(k) * 0.1, &down);
        }
        let t = travel.trip.as_ref().expect("the journey goes on");
        assert_eq!(t.leg, 2, "on to the walk below");
        assert!(
            matches!(t.step, Some(Step::Walk { .. })),
            "walking on: {:?}",
            t.step
        );
        // The guard leaves the body the least a jump rises, the client's own feather-touch jump.
        assert_eq!(
            pyreal_rules::movement::get_jump_height(0.0, 0, 0.0, 1.0),
            pyreal_navigation::LEAST_JUMP_RISE
        );
    }

    /// A ledge the body cannot leave, hop as it may, ends the journey saying so; one that sets
    /// it down far from where the drop lands has the journey planned again from there.
    #[test]
    fn a_ledge_that_holds_the_body_ends_the_journey_and_one_far_off_plans_again() {
        let mut travel = hole::at_the_ledge();
        let ledge = hole::drop().stand;
        let mut hops = 0;
        let mut wall = 0.0;
        while travel.trip.is_some() && wall < 10.0 {
            wall += 0.1;
            hops += hole::frame(&mut travel, wall, &ledge)
                .iter()
                .filter(|c| **c == TravelCommand::Jump)
                .count();
        }
        assert_eq!(hops, 3);
        assert!(
            travel.events.iter().any(|e| matches!(
                e,
                TravelEvent::Failed { reason, .. } if reason.starts_with("drop_blocked")
            )),
            "{:?}",
            travel.events
        );

        let mut travel = hole::at_the_ledge();
        let _ = hole::frame(&mut travel, 0.35, &ledge);
        let elsewhere = hole::at(0x01AE_024F, 150.0, -80.0, -12.0);
        for k in 0..5 {
            let _ = hole::frame(&mut travel, 1.0 + f64::from(k) * 0.1, &elsewhere);
        }
        let t = travel.trip.as_ref().expect("the journey goes on");
        assert!(
            matches!(&t.step, Some(Step::Planning { reason: Some(r), .. }) if r == "came down elsewhere"),
            "{:?}",
            t.step
        );
    }
}
