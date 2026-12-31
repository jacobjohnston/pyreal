//! Hunting a route, an area or a dungeon's rooms: where Auto-Combat goes between fights.
//!
//! Two activities share one state. **Hunting a route** (`combat_route`) follows a route's points
//! in turn: walks to each, waits out a pause, uses a portal; a circular route starts over, a
//! linear one turns back at each end, and one walked once starts at its first point and ends at
//! its last. **Hunting an area**
//! (`combat_roam`) roams outdoors, or in a building, to place after place within a radius of a
//! centre, Auto-Combat fighting only what is inside it, and in a dungeon patrols its rooms. The
//! client finds a dungeon's rooms in the background ([`HuntHandle::rooms_wanted`]), with no turn
//! taken, and they are kept for the run. A round of the rooms is laid out when it begins (see [`Coverage`]): every room, dead ends and
//! closets first so the walk doubles back least; a sweep that stops only where it sees the rest;
//! or an explore that enters each room once and then stops. A room walked through counts as
//! visited. At a round's end the patrol walks to the monsters still known in the dungeon, then
//! walks back to where it began and goes out again at once; a room seen within the revisit time
//! when a round begins is passed over that round. A join between two rooms that no walk gets
//! through is closed for the rest of the hunt, and the round laid out round it.
//!
//! Both come after fighting and looting: a walk stops for Auto-Combat, Auto-Loot or anything
//! before them that wants a turn, and the same point or room is walked to again after. A walk is
//! straight where the line is clear and by the walking route round walls otherwise, which opens
//! the doors on the way; a door that won't open is opened by a lever near it, else picked with a
//! lockpick when the character can, else the point or room is passed over. Test Mode walks the
//! same way while Auto-Combat says what it would fight and fights nothing.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{AutoDomain, BotFeature, LogCat};

use crate::action::{Action, ActionKind};
use crate::activity::{
    Activity, After, Answer, Priority, Report, Signal, Step, View, Want, GAVE_WAY, LET_GO,
    PLAYER_TOOK_OVER, TRAVELLING,
};
use crate::clock::Budget;
use crate::combat::{CombatHandle, FixtureKind};
use crate::command::{Command, Leg, Steering};
use crate::world::{Observation, Place};

pub(crate) mod following;

mod points;
pub mod target_pick;
pub mod use_passing;
mod wands;

pub use points::{
    classify_area, name_matches, recall_retry, AreaCheck, Landblock, AREA_CELL_REACH,
};

/// How long after picking a lock or trying a key the door is looked at again.
const DOOR_WAIT: Duration = Duration::from_secs(2);
/// The time a door used is given to swing open.
const DOOR_SWING: Duration = Duration::from_secs(1);

/// How long after a lever is pulled its door is watched before the lever is pulled again (a pull
/// before the door has swung shuts it again), and after the second pull before the door is
/// given up on: doors open about four and a half seconds after the pull.
const LEVER_WATCH: Duration = Duration::from_secs(8);
const LEVER_WATCH_AGAIN: Duration = Duration::from_secs(8);

/// How far from its door a lever may stand and still be tried for it, metres: some stand across
/// the dungeon from their door.
const LEVER_FAR: f32 = 80.0;

/// How long after stepping on a pressure plate its door is watched.
const PLATE_WATCH: Duration = Duration::from_secs(4);

/// How far off the straight way a shut door may stand and still be across it, metres.
const DOOR_ACROSS_WAY: f32 = 3.0;

/// How many carried keys are tried on a locked door.
const KEY_TRIES: usize = 4;

/// How near its jump point a route walks before it jumps, metres: a jump a few metres short of a
/// ledge or a stepping stone falls short.
const JUMP_REACH: f32 = 1.0;
/// How long after a death a move counts as the death's, not one that pauses Hunting an area.
const AFTER_DEATH: Duration = Duration::from_secs(60);
/// A room's middle may be inside its furniture, so it is reached from at least this far, metres.
const ROOM_REACH: f32 = 3.0;

/// What a portal point with no name is called.
pub const UNNAMED_PORTAL: &str = "the portal";

/// The skill picking a lock takes.
pub const LOCKPICK_SKILL: u32 = 23;

/// How a route goes on at its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteKind {
    /// It starts over.
    Circular,
    /// It turns back.
    Linear,
    /// It ends.
    Once,
    /// It follows a character (a follow-type route file): its one point is a
    /// [`Waypoint::Follow`].
    Follow,
}

impl RouteKind {
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Circular => "circular",
            Self::Linear => "back and forth",
            Self::Once => "walked once",
            Self::Follow => "following",
        }
    }
}

/// One point of a route.
#[derive(Debug, Clone, PartialEq)]
pub enum Waypoint {
    /// Walk to it.
    Walk(Place),
    /// Walk to it, a point RynthAi's dungeon patrol centres in front of or beyond a narrow
    /// opening: reached within a metre at most and its corner never cut, so the character goes
    /// through straight. Laid in memory only, never read from or written to a route file.
    Doorway(Place),
    /// Wait there.
    Pause(Duration),
    /// Use the portal of this name standing there, and go through. `spot` is where the portal
    /// itself stands, as the route file kept it, to tell same-named portals apart.
    Portal {
        at: Place,
        name: String,
        spot: Option<Place>,
    },
    /// Cast this recall spell, and wait to land; where the route file put the point, when it
    /// did.
    Recall { spell: u32, at: Option<Place> },
    /// Use this item from the pack at peace (a gem, a recall item), and wait to land. Read from no
    /// route file: Navigate makes it.
    UseItem { name: String, at: Option<Place> },
    /// Say this line in chat.
    Chat(String),
    /// Walk to `at`, face `heading` (degrees clockwise from north) and jump, charged `hold`
    /// seconds, walking when `walk`. One with no place jumps where the character stands.
    Jump {
        at: Option<Place>,
        heading: f32,
        hold: f32,
        walk: bool,
    },
    /// Walk to this vendor and open its shop, for Auto-Sell.
    Vendor {
        at: Place,
        id: Option<u32>,
        name: String,
    },
    /// Walk to this person and use them.
    Npc { at: Place, name: String },
    /// A point Hunting a route passes over, named.
    Other { at: Option<Place>, what: String },
    /// A character to follow, by its name and the object id it was saved with.
    Follow { name: String, id: u32 },
}

impl Waypoint {
    /// Where it is, for the points that have a place.
    #[must_use]
    pub const fn place(&self) -> Option<&Place> {
        match self {
            Self::Walk(p)
            | Self::Doorway(p)
            | Self::Portal { at: p, .. }
            | Self::Vendor { at: p, .. }
            | Self::Npc { at: p, .. } => Some(p),
            Self::Jump { at, .. }
            | Self::Other { at, .. }
            | Self::Recall { at, .. }
            | Self::UseItem { at, .. } => at.as_ref(),
            Self::Pause(_) | Self::Chat(_) | Self::Follow { .. } => None,
        }
    }
}

/// A route, as a player's route file gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    /// Its name, the file's without the extension.
    pub name: String,
    pub kind: RouteKind,
    pub points: Vec<Waypoint>,
}

/// How a dungeon patrol covers the rooms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Coverage {
    /// Every room each round but the small dead ends ([`HuntSettings::dead_ends`]), dead ends
    /// first, round after round (RynthAi's Whole dungeon).
    #[default]
    Patrol,
    /// Only the loops and the ways between them, no dead end however long (RynthAi's Loops
    /// only); round after round.
    Loops,
    /// Every room, every dead end included (RynthAi's Everything); round after round.
    Everything,
    /// [`Self::Patrol`]'s rooms, walked only close enough that each is seen: every one is a stop
    /// or joins one whose middle is within [`HuntSettings::sight`] of its own; round after round.
    Sweep,
    /// Every room once, dead ends first, then the monsters still known; then the patrol stops.
    Explore,
}

impl Coverage {
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Patrol => "patrol",
            Self::Loops => "loops",
            Self::Everything => "everything",
            Self::Sweep => "sweep",
            Self::Explore => "explore",
        }
    }

    /// The coverage a word names.
    #[must_use]
    pub fn from_word(w: &str) -> Option<Self> {
        [
            Self::Patrol,
            Self::Loops,
            Self::Everything,
            Self::Sweep,
            Self::Explore,
        ]
        .into_iter()
        .find(|c| c.word() == w)
    }
}

/// How near a room's middle the character must be for the room it stands in to count, metres:
/// a room reaches about 12 m from its first patch.
const NEAR_ROOM: f32 = 25.0;

/// How a hunt outdoors chooses the monster it walks to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HuntPick {
    /// The one the walk there is shortest to.
    #[default]
    Nearest,
    /// The one with the most others near it.
    Pack,
    /// The one with the most health, as an appraisal told it: the most experience for its kill.
    Experience,
}

impl HuntPick {
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Nearest => "nearest",
            Self::Pack => "pack",
            Self::Experience => "experience",
        }
    }

    /// The pick a word names.
    #[must_use]
    pub fn from_word(w: &str) -> Option<Self> {
        [Self::Nearest, Self::Pack, Self::Experience]
            .into_iter()
            .find(|p| p.word() == w)
    }
}

/// How far off a monster an outdoor hunt walks to, metres (RynthAi's `ArrivedYd`): Auto-Combat
/// takes it on the way there once it is in range and in sight.
const HUNT_CLOSE: f32 = 2.0;
/// A walk that ends within this of a monster gets to it, metres (RynthAi's `ReachYd`).
const HUNT_REACH: f32 = 3.0;

/// How near `m` a sweep's walk to it ends, when `seen` is as near as one in sight is walked to.
fn walked_to(m: &crate::combat::Monster, seen: f32) -> f32 {
    if m.seen() {
        seen
    } else {
        HUNT_CLOSE
    }
}
/// A monster this near a portal, metres across, is no pick of the hunt's, as a walk to it ends in
/// the portal (RynthAi's `HuntPortalKeepAwayM`). Auto-Combat still fights it once in range.
pub const HUNT_PORTAL_KEEP: f32 = 8.0;

/// How far an outdoor hunt looks for monsters, metres (RynthAi's `DefaultRangeYd`).
const HUNT_RANGE: f32 = 192.0;

/// A monster more than this above or below where a walk to it ends is on another floor, metres
/// (RynthAi's `ReachRiseYd`).
const HUNT_RISE: f32 = 3.0;

/// This near a monster on another floor, metres, for this long in all, no walk gets up or down to
/// it: it is left alone, and so is every monster in its building's cell for [`CELL_SKIP`]
/// (RynthAi's `UnderItYd`, `UnderItSec` and `SkipCellSec`).
const UNDER_NEAR: f32 = 4.0;
const UNDER_FOR: Duration = Duration::from_secs(3);
const CELL_SKIP: Duration = Duration::from_secs(600);

/// With no walk to any of this many monsters from within [`BAD_SPOT_NEAR`] of one spot, the hunt
/// steps back [`STEP_BACK`] metres the way it came and looks again, at most [`STEP_BACKS`] times
/// until a walk is found (RynthAi's `BadSpotLeftOuts`, `SpotYd`, `StepBackYd` and `StepBackMax`).
const BAD_SPOT_LEFT: usize = 3;
const BAD_SPOT_NEAR: f32 = 2.0;
const STEP_BACK: f32 = 4.0;
const STEP_BACKS: u32 = 2;

/// How long a monster no walk reached, or that Auto-Combat did not take once walked to, is left.
const HUNT_SKIP: Duration = Duration::from_secs(120);

/// How long after the walk to a monster ends Auto-Combat has to take it.
const HUNT_TAKE: Duration = Duration::from_secs(2);

/// How near one another monsters count as one pack, metres (RynthAi's `PackYd`).
const PACK: f32 = 20.0;

/// A pack's worth is divided by one and its walk over this many metres: a pack this far off
/// counts half, so a near pack wins unless a farther one is clearly bigger (RynthAi's
/// `PackFarYd`).
const PACK_FAR: f32 = 60.0;

/// How many of the monsters its pick ranks first an outdoor hunt has the walks to planned
/// (RynthAi's `PickCandidates`).
const HUNT_WALKS: usize = 6;

/// How long an outdoor hunt waits for those walks before it judges the ones unanswered by the
/// straight line.
const HUNT_PLAN_WAIT: Duration = Duration::from_secs(5);

/// How old the walks of a search may be and still be picked by (a fight can come between), and
/// how far from where they were asked the character may be.
const HUNT_WALKS_OLD: Duration = Duration::from_secs(15);
const HUNT_WALKS_MOVED: f32 = 10.0;

/// The longest walk worth taking, in Hunt Ranges: farther round, the way there leads out of
/// range of what it set out for (RynthAi's `MaxWalkFactor`).
const HUNT_WALK_MOST: f32 = 2.0;

/// A walk longer than this many times the straight way to the monster and this many metres more
/// goes too far round (RynthAi's `DetourFactor` and `DetourSlackYd`).
const HUNT_ROUND_MOST: f32 = 3.0;
const HUNT_ROUND_SLACK: f32 = 60.0;

/// The monster walked to is kept out to this many Hunt Ranges, while the walk round an obstacle
/// takes the character farther from it (RynthAi's `KeepFactor`).
const HUNT_KEEP: f32 = 2.0;

/// The monster walked to is kept unless another is clearly better: by the nearest, a walk
/// shorter than this share of the walk to it and shorter by [`HUNT_BEATEN_BY`] metres; by a
/// pack, a worth this share of the other's or less.
const HUNT_BEATEN: f32 = 0.7;
const HUNT_BEATEN_BY: f32 = 10.0;

/// At most one pick, with its walks planned, a second (RynthAi's `PickEverySec`).
const HUNT_PICK_EVERY: Duration = Duration::from_secs(1);

/// The walk to a monster is sent again to where it stands when it has moved this far from where
/// the walk goes, and the walk is this old (RynthAi's `ReplanMovedYd` and `ReplanMinSec`).
const HUNT_REPLAN_MOVED: f32 = 4.0;
const HUNT_REPLAN_SOONEST: Duration = Duration::from_secs(1);

/// A spot a hunt's walk got stuck at, remembered this long: no pick or roaming place whose way
/// passes within [`SNAG_NEAR`] of it is walked to (RynthAi's `SnagSec` and `SnagYd`). The spot is
/// [`SNAG_AHEAD`] on from where the character stood, toward where it went.
const SNAG_KEEP: Duration = Duration::from_secs(600);
const SNAG_NEAR: f32 = 3.0;
const SNAG_AHEAD: f32 = 2.0;

/// The roamed area is cut into squares of at most this side, metres, and at most about
/// [`ROAM_SQUARES`] of them (RynthAi's `RoamCellMinYd` and `RoamMaxSquares`); a square the
/// character was in this lately is not roamed to while another is due (`RoamRevisitSec`).
const ROAM_SQUARE_MOST: f32 = 40.0;
const ROAM_SQUARES: f32 = 400.0;
const ROAM_REVISIT: Duration = Duration::from_secs(300);

/// The experience that comes within this of a kill of the character's own is that kill's.
const XP_AFTER_KILL: Duration = Duration::from_secs(3);

/// The walks an outdoor hunt asks the client to plan before it picks a monster: from where the
/// character stands to each of the few its pick ranks first.
#[derive(Debug, Clone, PartialEq)]
pub struct WalksWanted {
    /// Numbers the search: an answer to an earlier one is dropped.
    pub search: u64,
    pub from: Place,
    /// Each monster and where it stands.
    pub to: Vec<(u32, Place)>,
    /// Only whether each is a straight walk on the dungeon's map is asked (RynthAi's
    /// `StraightWalkInSight`): a way of the straight distance, no way, or unknown where the map
    /// can't say. Hunting a route asks so for the route in sight.
    pub straight: bool,
}

/// What the client found of the walk to one monster.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Walked {
    /// A walk this many metres long, ending at `end`.
    Way { length: f32, end: Place },
    /// No walk gets there.
    NoWay,
    /// The client could not say.
    Unknown,
}

/// The walks an outdoor hunt has asked for and not yet picked by.
#[derive(Debug, Clone)]
struct WalkSearch {
    wanted: WalksWanted,
    since: Duration,
    found: Vec<(u32, Walked)>,
}

impl WalkSearch {
    fn answered(&self) -> bool {
        self.found.len() >= self.wanted.to.len()
    }
}

/// A monster as an outdoor hunt weighs it: its rule's priority and the highest in its pack (its
/// own by the nearest), what its pick counts (its pack's size or experience, more is better; 1 by
/// the nearest) and the metres to it.
#[derive(Debug, Clone, Copy)]
struct Weighed {
    id: u32,
    own_priority: i32,
    priority: i32,
    worth: f32,
    metres: f32,
}

/// The spot an outdoor hunt found no walks from, and the monsters it found none to.
#[derive(Debug, Clone, Default)]
struct BadSpot {
    at: Place,
    left: BTreeSet<u32>,
}

impl Weighed {
    /// What a pick by a pack goes by: the worth, halved at [`PACK_FAR`].
    fn score(&self) -> f32 {
        self.worth / (1.0 + self.metres / PACK_FAR)
    }

    /// The better first.
    fn order(&self, other: &Self, pick: HuntPick) -> std::cmp::Ordering {
        match pick {
            HuntPick::Nearest => self.metres.total_cmp(&other.metres),
            HuntPick::Pack | HuntPick::Experience => other
                .score()
                .total_cmp(&self.score())
                .then(self.metres.total_cmp(&other.metres)),
        }
    }

    /// The better first, the priority ahead of the rest.
    fn order_by_priority(&self, other: &Self, pick: HuntPick) -> std::cmp::Ordering {
        other
            .priority
            .cmp(&self.priority)
            .then_with(|| self.order(other, pick))
    }

    /// Whether this one is clearly better than `held`, the one walked to. A higher priority alone
    /// lets go of no walk, as in RynthAi.
    fn beats(&self, held: &Self, pick: HuntPick) -> bool {
        if self.priority != held.priority {
            return false;
        }
        match pick {
            HuntPick::Nearest => {
                self.metres < held.metres * HUNT_BEATEN
                    && held.metres - self.metres > HUNT_BEATEN_BY
            }
            HuntPick::Pack | HuntPick::Experience => held.score() < self.score() * HUNT_BEATEN,
        }
    }
}

/// A fence round the hunt a script sets (RynthAi's `/ra hunt fence`): picks and roaming stay
/// inside `radius` of its middle, walks and fights inside `walk`. Global metres, as
/// [`Place::global`] gives them. Not kept: a script sets it for the place it is in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fence {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub walk: f32,
}

impl Fence {
    /// How far past its edge a walk may go when the fence names no walk radius, metres
    /// (RynthAi's `HuntFenceWalkDefaultM`).
    pub const WALK_PAST: f32 = 15.0;
    /// Outside it, a monster no more than this farther from its middle than the character is
    /// fought, as far as a walk may go (`FenceFightOutM`).
    const FIGHT_OUT: f32 = 5.0;
    /// The character this far past where a walk may go: the fence was for another place, and is
    /// lifted (`FenceForgetM`).
    const FORGET: f32 = 300.0;

    /// Whether `p` is inside it.
    #[must_use]
    pub fn holds(&self, p: &Place) -> bool {
        let (x, y, _) = p.global();
        (x - self.x).powi(2) + (y - self.y).powi(2) <= self.radius * self.radius
    }

    /// How far `p` is from its middle.
    fn out(&self, p: &Place) -> f32 {
        p.across(&self.middle(p.z))
    }

    /// How far from its middle a character standing at `here` fights a monster.
    fn fights_to(&self, here: Option<&Place>) -> f32 {
        here.map_or(self.radius, |h| {
            (self.out(h) + Self::FIGHT_OUT)
                .min(self.walk)
                .max(self.radius)
        })
    }

    /// Its middle as a place, at height `z`.
    #[must_use]
    pub fn middle(&self, z: f32) -> Place {
        let mut p = Place {
            cell: 0x0000_0001,
            x: 0.0,
            y: 0.0,
            z,
        }
        .offset(self.x, self.y);
        p.z = z;
        p
    }

    /// How it is said: "a fence of 120 metres round 25.3N 49.1E".
    #[must_use]
    pub fn words(&self) -> String {
        format!(
            "a fence of {} meters {}",
            self.radius.round(),
            crate::away::where_words(Some(&self.middle(0.0)))
        )
    }
}

/// How much farther than its reach from where it went a walk may end and still count as there,
/// metres: the travel arrives as near as a body can stand to a goal in water or a rock, and
/// such a walk is not sent again.
const ENDED_SHORT: f32 = 2.0;
/// A character the server puts down within this many meters of where it stood...
const TRAIL_NEAR: f32 = 20.0;
/// ...this lately was put back after a lag, not teleported.
const TRAIL_FOR: Duration = Duration::from_secs(120);
/// A jump within [`LAG_SETTLES`] of the server's silence this long is its word on where the
/// character is, not a teleport.
const LAGGED: Duration = Duration::from_secs(2);
const LAG_SETTLES: Duration = Duration::from_secs(5);
/// The rest before a walk to a route's point is made again from the place the last two failed at:
/// this long, twice as long each time, and no longer than [`KEPT_LONGEST`].
const KEPT_REST: Duration = Duration::from_millis(250);
const KEPT_LONGEST: Duration = Duration::from_secs(5);
/// Failed walks from one place after which the log says the route goes on trying.
const KEPT_SAID: u32 = 5;
/// Moved further than this, the character is at another place, metres.
const KEPT_NEAR: f32 = 3.0;

/// The places it stood are noted this far apart.
const TRAIL_STEP: f32 = 5.0;

/// Indoors, a point more than this above or below the character is on another level, metres
/// (RynthAi's `LevelReachM`).
pub const OTHER_LEVEL: f32 = 2.5;

/// How near a dungeon patrol's own walk point the stuck ladder passes it rather than climbing,
/// metres: RynthAi's 4 yards (`PatrolBlockedYd`). The host passes it; the hunt takes it as reached.
pub const PATROL_BLOCKED: f32 = 3.66;

/// Whether the point `p` is on another level than `here` (RynthAi's `OtherLevel`, Tusker Cave
/// 0x5B46 on Mattekar, 2026-12-14): arrival judged across the ground counted a point on the floor
/// 10 m overhead as reached by standing under it. Indoors only, and only for a point whose height
/// was recorded (0 is a route file's "not recorded").
#[must_use]
#[allow(clippy::float_cmp)] // exactly 0 is the file's "not recorded"
pub fn other_level(here: &Place, p: &Place) -> bool {
    p.z != 0.0 && here.indoors() && (here.z - p.z).abs() > OTHER_LEVEL
}

/// How long a roaming place a walk stopped short of is left out, and how near it another is
/// left out with it, metres (RynthAi leaves out its 40-yard square for ten minutes).
const ROAM_SKIP: Duration = Duration::from_secs(600);
const ROAM_SKIP_NEAR: f32 = 15.0;

/// How long after a failed search a dungeon's rooms are looked for again.
const ROOMS_AGAIN: Duration = Duration::from_secs(60);

/// How many rooms one walk of a patrol goes through without stopping.
const THROUGH_ROOMS: usize = 6;

/// How far a sweep's stop sees into a joined room unless set, metres between the rooms' middles.
pub const SWEEP_SIGHT: f32 = 20.0;

/// How near a monster left in the dungeon the end of a round walks, metres.
const SWEEP_NEAR: f32 = 8.0;

/// One room of a dungeon, as a patrol visits it.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomSpot {
    /// Where to stand in it.
    pub centre: Place,
    /// The interior cells its floor lies in, in id order.
    pub cells: Vec<u32>,
    /// The rooms a body walks into from it.
    pub neighbours: Vec<u32>,
    /// How big it is across, metres: the side of a square of its floor's area.
    pub span: f32,
}

/// A dungeon's rooms, as the client found them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rooms {
    /// The dungeon's landblock.
    pub dungeon: u16,
    pub rooms: Vec<RoomSpot>,
    /// The room the patrol started in.
    pub start: u32,
}

impl Rooms {
    /// The room `p` stands in, when its middle is near: of those holding its cell, the one with
    /// the nearest middle. In a cell no room lists, the one whose middle `p` is at.
    #[must_use]
    pub fn room_near(&self, p: &Place) -> Option<u32> {
        self.room_at(p)
            .filter(|&r| self.rooms[r as usize].centre.distance(p) < NEAR_ROOM)
            .or_else(|| {
                (0_u32..)
                    .zip(&self.rooms)
                    .filter(|(_, r)| reached(&r.centre, Some(p), ROOM_REACH))
                    .min_by(|(_, a), (_, b)| a.centre.distance(p).total_cmp(&b.centre.distance(p)))
                    .map(|(i, _)| i)
            })
    }

    /// The room `p` stands in: of those holding its cell, the one with the nearest middle.
    #[must_use]
    pub fn room_at(&self, p: &Place) -> Option<u32> {
        let mut best: Option<(f32, u32)> = None;
        for (i, r) in self.rooms.iter().enumerate() {
            if r.cells.binary_search(&p.cell).is_err() {
                continue;
            }
            let d = r.centre.distance(p);
            if best.is_none_or(|(b, _)| d < b) {
                best = Some((d, u32::try_from(i).unwrap_or(u32::MAX)));
            }
        }
        best.map(|(_, i)| i)
    }

    /// Steps through joined rooms from `from` to each room; `u32::MAX` for one none reach.
    #[must_use]
    pub fn hops(&self, from: u32) -> Vec<u32> {
        self.hops_open(from, &BTreeSet::new())
    }

    /// [`Self::hops`] with the joins in `closed` (each `(a, b)` with `a < b`) taken out.
    #[must_use]
    pub fn hops_open(&self, from: u32, closed: &BTreeSet<(u32, u32)>) -> Vec<u32> {
        let mut out = vec![u32::MAX; self.rooms.len()];
        let Some(first) = out.get_mut(from as usize) else {
            return out;
        };
        *first = 0;
        let mut queue = std::collections::VecDeque::from([from]);
        while let Some(i) = queue.pop_front() {
            let next = out[i as usize] + 1;
            for &j in &self.rooms[i as usize].neighbours {
                if closed.contains(&(i.min(j), i.max(j))) {
                    continue;
                }
                if out.get(j as usize) == Some(&u32::MAX) {
                    out[j as usize] = next;
                    queue.push_back(j);
                }
            }
        }
        out
    }

    /// The rooms a round visits from `from`, in order, `from` left out: a walk through the rooms
    /// reached over joins not `closed`, each room's rooms beyond it taken smallest branch first
    /// (dead ends and closets before the way on), nearer first among equals. A sweep keeps only
    /// its stops and orders them shorter way first.
    #[must_use]
    pub fn tour(&self, from: u32, closed: &BTreeSet<(u32, u32)>, coverage: Coverage) -> Vec<u32> {
        self.tour_but(from, closed, coverage, SWEEP_SIGHT, &BTreeSet::new())
    }

    /// [`Self::tour`] with a sweep's stops seeing `sight` metres, and the rooms in `skip` not
    /// visited (they may still be walked through).
    #[must_use]
    pub fn tour_but(
        &self,
        from: u32,
        closed: &BTreeSet<(u32, u32)>,
        coverage: Coverage,
        sight: f32,
        skip: &BTreeSet<u32>,
    ) -> Vec<u32> {
        let n = self.rooms.len();
        let hops = self.hops_open(from, closed);
        let open = |a: u32, b: u32| !closed.contains(&(a.min(b), a.max(b)));
        // The tree of first steps from `from`, and the size of each room's branch.
        let mut parent = vec![u32::MAX; n];
        let mut by_hops: Vec<u32> = (0..n)
            .filter(|&r| hops[r] != u32::MAX)
            .filter_map(|r| u32::try_from(r).ok())
            .collect();
        by_hops.sort_by_key(|&r| (hops[r as usize], r));
        for &r in &by_hops {
            if r == from {
                continue;
            }
            parent[r as usize] = self.rooms[r as usize]
                .neighbours
                .iter()
                .copied()
                .filter(|&q| open(q, r) && hops.get(q as usize) == Some(&(hops[r as usize] - 1)))
                .min()
                .unwrap_or(from);
        }
        let mut size = vec![1_u32; n];
        for &r in by_hops.iter().rev() {
            if r != from {
                let p = parent[r as usize] as usize;
                size[p] += size[r as usize];
            }
        }
        let mut order = Vec::new();
        let mut stack = vec![from];
        while let Some(r) = stack.pop() {
            if r != from {
                order.push(r);
            }
            let at = &self.rooms[r as usize].centre;
            let mut kids: Vec<u32> = (0..n)
                .filter_map(|k| u32::try_from(k).ok())
                .filter(|&k| parent[k as usize] == r)
                .collect();
            kids.sort_by(|&a, &b| {
                size[a as usize]
                    .cmp(&size[b as usize])
                    .then(
                        self.rooms[a as usize]
                            .centre
                            .distance(at)
                            .total_cmp(&self.rooms[b as usize].centre.distance(at)),
                    )
                    .then(a.cmp(&b))
            });
            // The first to walk is popped first.
            stack.extend(kids.into_iter().rev());
        }
        order.retain(|r| !skip.contains(r));
        if coverage != Coverage::Sweep {
            return order;
        }
        // Stops greedily by the rooms each sees, the round's order breaking ties.
        let sees = |r: u32| -> Vec<u32> {
            let room = &self.rooms[r as usize];
            std::iter::once(r)
                .chain(room.neighbours.iter().copied().filter(|&q| {
                    open(q, r)
                        && self
                            .rooms
                            .get(q as usize)
                            .is_some_and(|o| o.centre.distance(&room.centre) <= sight)
                }))
                .collect()
        };
        let mut unseen: BTreeSet<u32> = order.iter().copied().collect();
        for q in sees(from) {
            unseen.remove(&q);
        }
        let mut stops = Vec::new();
        while !unseen.is_empty() {
            let Some(best) = order.iter().copied().max_by_key(|&r| {
                let k = sees(r).into_iter().filter(|q| unseen.contains(q)).count();
                (k, std::cmp::Reverse(order.iter().position(|&o| o == r)))
            }) else {
                break;
            };
            let seen: Vec<u32> = sees(best);
            if !seen.iter().any(|q| unseen.contains(q)) {
                break;
            }
            for q in seen {
                unseen.remove(&q);
            }
            stops.push(best);
        }
        stops.sort_by_key(|&r| order.iter().position(|&o| o == r));
        two_opt(
            &mut stops,
            |a, b| {
                self.rooms[a as usize]
                    .centre
                    .distance(&self.rooms[b as usize].centre)
            },
            from,
        );
        stops
    }
}

impl Rooms {
    /// The rooms a patrol of `coverage` does not walk into: the dead ends. A room counts as one
    /// when it and everything beyond it, away from the loops (or, where a dungeon has none, away
    /// from its longest way), is `dead_ends` dungeon cells or fewer and holds no room `look_in`
    /// metres across or more. Loops only leaves out every dead end; Everything and an explore
    /// none.
    #[must_use]
    pub fn left_out(&self, coverage: Coverage, dead_ends: u32, look_in: f32) -> BTreeSet<u32> {
        let limit = match coverage {
            Coverage::Patrol | Coverage::Sweep => dead_ends as usize,
            Coverage::Loops => usize::MAX,
            Coverage::Everything | Coverage::Explore => 0,
        };
        let n = self.rooms.len();
        let mut out = BTreeSet::new();
        if limit == 0 {
            return out;
        }
        // The joins, taken both ways.
        let mut joins = vec![BTreeSet::new(); n];
        for (a, room) in self.rooms.iter().enumerate() {
            for &b in &room.neighbours {
                if (b as usize) < n && b as usize != a {
                    joins[a].insert(b as usize);
                    joins[b as usize].insert(a);
                }
            }
        }
        // The loops and the ways between them: what is left once every loose end is peeled off.
        let mut degree: Vec<usize> = joins.iter().map(BTreeSet::len).collect();
        let mut core = vec![true; n];
        let mut loose: Vec<usize> = (0..n).filter(|&r| degree[r] <= 1).collect();
        while let Some(r) = loose.pop() {
            if !std::mem::replace(&mut core[r], false) {
                continue;
            }
            for &q in &joins[r] {
                degree[q] = degree[q].saturating_sub(1);
                if core[q] && degree[q] <= 1 {
                    loose.push(q);
                }
            }
        }
        // The rooms reached from `from`, nearest first, with the one each was reached from.
        let reach = |from: &[usize]| {
            let mut parent: Vec<Option<usize>> = vec![None; n];
            let mut seen = vec![false; n];
            for &r in from {
                seen[r] = true;
            }
            let mut order = from.to_vec();
            let mut next = 0;
            while let Some(&r) = order.get(next) {
                next += 1;
                for &q in &joins[r] {
                    if !std::mem::replace(&mut seen[q], true) {
                        parent[q] = Some(r);
                        order.push(q);
                    }
                }
            }
            (order, parent)
        };
        let mut heart: Vec<usize> = (0..n).filter(|&r| core[r]).collect();
        if heart.is_empty() {
            // No loop: the longest way through is walked end to end.
            let start = (self.start as usize).min(n.saturating_sub(1));
            let Some(&one) = reach(&[start]).0.last() else {
                return out;
            };
            let (order, parent) = reach(&[one]);
            let mut at = order.last().copied();
            while let Some(r) = at {
                heart.push(r);
                core[r] = true;
                at = parent[r];
            }
        }
        let (order, parent) = reach(&heart);
        let mut cells: Vec<BTreeSet<u32>> = self
            .rooms
            .iter()
            .map(|r| r.cells.iter().copied().collect())
            .collect();
        let mut big: Vec<bool> = self.rooms.iter().map(|r| r.span >= look_in).collect();
        // Farthest first, so each room has all that lies beyond it.
        for &r in order.iter().rev() {
            let Some(p) = parent[r].filter(|_| !core[r]) else {
                continue;
            };
            let count = cells[r]
                .iter()
                .filter(|c| !self.rooms[p].cells.contains(c))
                .count();
            if count <= limit && (coverage == Coverage::Loops || !big[r]) {
                out.extend(u32::try_from(r).ok());
            }
            let beyond = std::mem::take(&mut cells[r]);
            cells[p].extend(beyond);
            big[p] |= big[r];
        }
        out
    }
}

/// Shorten the closed walk from `home` through `stops` and back by reversing stretches of it
/// while that shortens it.
fn two_opt(stops: &mut [u32], d: impl Fn(u32, u32) -> f32, home: u32) {
    let n = stops.len();
    if n < 3 {
        return;
    }
    let at = |s: &[u32], i: usize| if i == 0 || i > n { home } else { s[i - 1] };
    for _ in 0..8 {
        let mut better = false;
        for i in 1..n {
            for j in i + 1..=n {
                let before = d(at(stops, i - 1), at(stops, i)) + d(at(stops, j), at(stops, j + 1));
                let after = d(at(stops, i - 1), at(stops, j)) + d(at(stops, i), at(stops, j + 1));
                if after + 0.01 < before {
                    stops[i - 1..j].reverse();
                    better = true;
                }
            }
        }
        if !better {
            break;
        }
    }
}

/// Where Hunting an area hunts outdoors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    /// The middle; where the character stands when it goes on, when none is set.
    pub centre: Option<Place>,
    /// How far across from the middle, metres; none (0) for anywhere, as RynthAi's Hunt Radius.
    pub radius: f32,
}

impl Area {
    /// The area has no edge: the hunt goes anywhere its range reaches.
    #[must_use]
    pub fn anywhere(&self) -> bool {
        self.radius < 1.0
    }

    /// How the area is said: "within 60 metres of" or "anywhere from".
    #[must_use]
    pub fn words(&self) -> String {
        if self.anywhere() {
            "anywhere from".to_owned()
        } else {
            format!("within {} meters of", self.radius.round())
        }
    }
}

impl Default for Area {
    fn default() -> Self {
        Self {
            centre: None,
            radius: 60.0,
        }
    }
}

/// How the hunt goes.
#[derive(Debug, Clone, PartialEq)]
pub struct HuntSettings {
    /// A point or a room counts as reached within this far, metres.
    pub arrive: f32,
    /// Failed walks to one point or room before it is passed over.
    pub tries: u32,
    /// How long it stands at a roaming place, for what is near to show itself.
    pub linger: Duration,
    /// A room seen this recently when a round begins is passed over that round, unless every
    /// room was.
    pub revisit: Duration,
    /// The least distance between two roaming places, metres.
    pub roam_step: f32,
    /// How near a door a lever or a portal near a point is looked for, metres.
    pub reach: f32,
    /// Tries at picking a door's lock.
    pub picks: u32,
    /// How a dungeon patrol covers the rooms.
    pub coverage: Coverage,
    /// Dead ends of this many dungeon cells or fewer are not walked into (RynthAi's Skip Dead
    /// Ends Up To); 0 for none.
    pub dead_ends: u32,
    /// A room this big across, metres, is never left out as a dead end (RynthAi's Walk Into
    /// Rooms From).
    pub look_in: f32,
    /// How far a sweep sees from a stop, metres (RynthAi's Sight Distance).
    pub sight: f32,
    /// The RynthAi dungeon patrol keeps out of the lava and acid floors that `HazardTextures.txt`
    /// lists (RynthAi's Avoid Lava/Acid Floors). Pools sighted and cells marked by hand are kept
    /// out of either way.
    pub avoid_floors: bool,
    /// How far the RynthAi dungeon patrol's points keep from walls where there is room, metres
    /// (RynthAi's Distance From Walls).
    pub wall_distance: f32,
    /// A locked door is tried with the keys carried and a lockpick (RynthAi's Auto-Unlock
    /// Doors).
    pub unlock: bool,
    /// How a hunt outdoors chooses the monster it walks to.
    pub pick: HuntPick,
    /// How far a hunt outdoors goes for its next monster, metres (RynthAi's Hunt Range).
    pub range: f32,
    /// With no monster in range, a hunt outdoors roams the area; off, it waits where it is.
    pub roam: bool,
    /// How a route's points are walked.
    pub steering: Steering,
    /// How long a route stands after a portal or a recall before it goes on.
    pub post_portal: Duration,
    /// Taken well away from a route by a fight or a loot, it goes on from the nearest point
    /// (RynthAi's Go To Closest Waypoint); off, it walks back to the point it was going to.
    pub resume_nearest: bool,
    /// A route goes ahead of fighting and looting (RynthAi's Boost Nav Priority).
    pub boost_nav: bool,
    /// The Patrol key's way of hunting an area (RynthAi's Dungeon Patrol). A dungeon's rooms are
    /// walked lap after lap with no revisit wait, and nothing is walked outside a dungeon.
    pub patrol: bool,
    /// The objects a route uses once as it passes them, by whole name (RynthAi's Use When
    /// Passing); none for off ([`use_passing`]).
    pub use_names: Vec<String>,
    /// How near a listed object must be to be used, yards (RynthAi's Use Reach).
    pub use_reach: f32,
}

impl Default for HuntSettings {
    fn default() -> Self {
        Self {
            arrive: 1.5,
            steering: Steering::default(),
            post_portal: Duration::from_secs(4),
            resume_nearest: true,
            boost_nav: false,
            patrol: false,
            tries: 2,
            linger: Duration::from_secs(3),
            revisit: Duration::from_secs(600),
            roam_step: 15.0,
            reach: 12.0,
            picks: 3,
            coverage: Coverage::Patrol,
            dead_ends: 10,
            look_in: 10.0,
            sight: SWEEP_SIGHT,
            avoid_floors: true,
            // 2.5 m since the floor map (2026-12-14); it was 1.0 m.
            wall_distance: 2.5,
            unlock: true,
            pick: HuntPick::Nearest,
            range: HUNT_RANGE,
            roam: true,
            use_names: Vec::new(),
            use_reach: use_passing::REACH_YARDS,
        }
    }
}

/// Where the hunt goes on from after a death: the last route point reached, the area's middle,
/// or the last room visited.
pub type Resume = Rc<RefCell<Option<Place>>>;

/// A walk that failed at a door: what is being tried to open it.
#[derive(Debug, Clone, PartialEq)]
struct DoorWork {
    door: u32,
    name: String,
    /// The lever by it, whether it is a pressure plate, and how many times it was pulled.
    lever: Option<u32>,
    plate: bool,
    pulls: u32,
    /// The keys tried on it.
    keys: Vec<u32>,
    picks: u32,
    /// A key or lockpick may have opened its lock: the door is used next.
    unlocked: bool,
}

/// What was sent last, for its answer.
#[derive(Debug, Clone, PartialEq)]
enum Sent {
    Walk,
    /// A walk of a route's leg to this point, which the steering may count reached from a
    /// little beyond or beside it.
    Leg(Place),
    Portal,
    /// A few steps back from a portal that took the character nowhere.
    StepBack,
    Lever,
    Plate,
    Key,
    Pick,
    /// The door itself, its lock opened.
    Door,
    Recall,
    /// A point's item used from the pack.
    Item,
    Point,
    /// A caster taken up or the magic stance asked for, for a recall point.
    Ready,
    /// A walk back to the route in sight after a pause.
    InSight,
    /// A follow route's follow of its character.
    Follow,
    /// A person or a vendor used, for their point.
    Visit,
    /// The walk on through the last point before an area change.
    Grace,
    /// A listed object used as the route passes it.
    Passing,
    /// The stop after a teleport.
    Settle,
}

/// A dungeon patrol's progress.
#[derive(Debug, Clone, Default)]
struct Patrol {
    rooms: Option<Arc<Rooms>>,
    /// When each room was last visited.
    visits: Vec<Option<Duration>>,
    /// Rooms given up on and not walked into since: `visits` counts them, a round's end doesn't.
    unreached: BTreeSet<u32>,
    /// The room being walked to, and the room last reached.
    target: Option<u32>,
    at: Option<u32>,
    /// The room the patrol started from, and when the round began.
    home: Option<u32>,
    round_from: Duration,
    /// When the round began; `round_from` is earlier by the revisit time.
    began: Duration,
    /// The room the round began in, whether the character has stood in another since, and the
    /// rounds in a row it has not.
    round_at: u32,
    moved: bool,
    still: u32,
    /// A round that led nowhere, every room seen, is over: the next one starts then.
    rest_until: Option<Duration>,
    rounds: u32,
    /// Walking back to `home` at the end of a round.
    homeward: bool,
    /// The round's rooms in the order they are walked to.
    order: Vec<u32>,
    /// Joins between rooms no walk got through, each `(a, b)` with `a < b`.
    closed: BTreeSet<(u32, u32)>,
    /// Walking to the monsters left at a round's end: the one walked to, and those already.
    sweeping: Option<u32>,
    swept: BTreeSet<u32>,
    /// An explore has been round every room.
    explored: bool,
    /// The rooms given up on this round.
    given_up: Vec<u32>,
    /// The rooms only a door given up on leads to, this round.
    cut_off: BTreeSet<u32>,
    /// The join of the last door given up on, and the room of it the character was taken to be in.
    door_side: Option<((u32, u32), u32)>,
    /// A door was opened: the round is laid out again from where the character stands.
    relay: bool,
    /// The rooms this round does not walk into ([`Rooms::left_out`]).
    left_out: BTreeSet<u32>,
    /// The portals seen in this dungeon, which its walks go round.
    portals: Vec<Place>,
}

impl Patrol {
    /// Whether room `r` was visited since the round began.
    fn seen_this_round(&self, r: u32) -> bool {
        let visit = self.visits.get(r as usize).copied().flatten();
        visit.is_some_and(|v| v >= self.round_from)
    }
}

#[derive(Debug, Default)]
struct State {
    settings: HuntSettings,
    /// A patrol has said it waits outside a dungeon.
    said_outside: bool,
    /// A portal came into sight, so a walk under way is planned again.
    new_portal: bool,
    route: Option<Arc<Route>>,
    area: Area,
    combat: Option<CombatHandle>,
    resume: Resume,
    /// The route as it was given, while it is walked the other way round.
    own_way: Option<Arc<Route>>,
    // A route's progress.
    next: Option<usize>,
    backward: bool,
    finished: bool,
    laps: u32,
    /// A pause or a linger runs until then.
    until: Option<Duration>,
    /// What the route's portal, recall, person, vendor and area hold have got to.
    pts: points::Points,
    /// Where a walk to a route point gave way to a fight or a loot.
    gave_way_at: Option<Place>,
    /// The steering brought it to the jump point it is on: it leaps from where it stands.
    at_jump: bool,
    // An area's progress.
    centre: Option<Place>,
    roam: Option<Place>,
    /// With roaming off, it stands and waits for a monster, which is no want of progress.
    waits: bool,
    seed: u64,
    patrol: Patrol,
    /// Landblocks whose interior cells are a building's, not a dungeon's: the travel found no
    /// dungeon rooms there.
    buildings: BTreeSet<u16>,
    /// The rooms found of each dungeon this run, by landblock.
    known_rooms: BTreeMap<u16, Arc<Rooms>>,
    /// The dungeon whose rooms the client looks for in the background, and since when.
    rooms_wanted: Option<(u16, Duration)>,
    /// Dungeons whose rooms were not found: the line that said why, and when to look again.
    rooms_trouble: BTreeMap<u16, (String, Duration)>,
    /// Searches the client said failed since the last tick, and why.
    rooms_failed: Vec<(u16, String)>,
    /// Routine lines for the window's Log.
    details: Vec<String>,
    /// Escape Hazards' hold on the spots lava or acid hurt the character, which walks go round.
    hazards: Option<crate::hazard::HazardHandle>,
    /// The monster an outdoor hunt walks to, and when the walk there ended.
    hunting: Option<(u32, Option<Duration>)>,
    /// Monsters left alone until then: no walk reached them, or Auto-Combat did not take them.
    hunt_skips: Vec<(u32, Duration)>,
    /// Buildings' cells whose monsters are left alone until then: a walk ended a floor away.
    hunt_cell_skips: Vec<(u32, Duration)>,
    /// How long in all the character has been a floor away from the monster walked to, and when
    /// that was last looked at.
    under: (Duration, Option<Duration>),
    /// The walk to the monster ended where it went.
    hunt_arrived: bool,
    /// Where no walk leaves from, and the steps back taken since a walk was last found.
    bad_spot: Option<BadSpot>,
    step_backs: u32,
    /// Roaming places a walk stopped short of, left out until then.
    roam_skips: Vec<(Place, Duration)>,
    /// The squares of the area the character was in, and when last.
    roam_seen: BTreeMap<(i32, i32), Duration>,
    /// The walks an outdoor hunt waits for, how many searches it has asked, and when it last
    /// asked one.
    walks: Option<WalkSearch>,
    walk_searches: u64,
    last_search: Option<Duration>,
    /// The walk to a monster under way: where it goes, and when it was sent.
    hunt_walk: Option<(Place, Duration)>,
    /// The first room of the walk under way through several.
    through: Option<u32>,
    /// The monster walked to moved: the walk goes to where it stands now, with no new search.
    retarget: bool,
    /// Spots a hunt's walk got stuck at, and until when they are kept.
    snags: Vec<(Place, Duration)>,
    /// A script's fence round the hunt.
    fence: Option<Fence>,
    /// Experience learned per kill of each monster by name: the experience, and the kills.
    xp_learned: BTreeMap<String, (u64, u32)>,
    /// Kills of the character's own whose experience has not come yet, and the experience seen
    /// at the last tick.
    xp_kills: Vec<(String, Duration)>,
    xp_seen: Option<u64>,
    /// Hunting an area was on at the last tick, and has been seen on at this one: off in
    /// between, it starts afresh where the character stands, as RynthAi's hunt does.
    area_was_on: bool,
    area_on_now: bool,
    /// Where the character stood at Hunting an area's last tick and when, whether it has been in
    /// portal space since, whether the player's trip was under way, and when it last died: for a
    /// move the hunt didn't make.
    area_seen: Option<(Place, Duration)>,
    /// Where the character stood lately, a few meters apart, oldest first.
    area_trail: VecDeque<(Place, Duration)>,
    /// When the server was last silent for [`LAGGED`] or longer.
    area_lagged: Option<Duration>,
    area_in_space: bool,
    area_travelling: bool,
    area_deaths: Option<u32>,
    area_died_at: Option<Duration>,
    /// Hunting an area paused, after a move it didn't make left the character outside the area.
    area_paused: bool,
    // Both.
    /// Where the walk in flight goes and how near: one that ends farther off stopped short.
    walk_goal: Option<(Place, f32)>,
    sent: Option<Sent>,
    /// The portal a route's point used, by the point and the portal's id: RynthAi's
    /// `ActivePortalObjId`, which its markers draw a ring and a line to.
    portal_used: Option<(usize, u32)>,
    fails: u32,
    /// The route's walk point the last walks failed at.
    kept_at: Option<KeptAt>,
    /// Why the last walk failed, for the point passed over after it.
    last_fail: Option<String>,
    /// The route points passed over as not reached since the client last asked, each with why
    /// its last walk failed.
    given_up: Vec<(usize, String)>,
    /// The route keeps the point it was walking to after a fight, wherever the fight took the
    /// character (RynthAi's dungeon patrol, whose nearest point can be near the end of its lap).
    keep_point: bool,
    /// Where the character stands this tick, for the points passed over in reach.
    here: Option<Place>,
    /// Hunting a route was on at the last tick, and has been seen on at this one: off in
    /// between, it was turned on afresh (RynthAi's macro start).
    route_was_on: bool,
    route_on_now: bool,
    /// Walks or sights the route waits for, and what for.
    route_look: Option<following::RouteLook>,
    /// The chat point whose line was sent: a line that pauses or stops automation is not sent
    /// again once it goes on.
    line_sent: Option<usize>,
    /// Which caster in the pack a recall point holds.
    wands: wands::WandChoice,
    /// The route changed with a walk to one of its points under way, and where that walk goes when
    /// it is a leg's: it stops, unless the new route's next point is there too.
    left_walk: Option<Option<Place>>,
    /// A walk back to the route in sight under way.
    in_sight: Option<following::InSightWalk>,
    /// Where the character stood at the route's last tick, and when, for a teleport's jump.
    seen_at: Option<(Place, Duration)>,
    /// The character was seen in portal space by the route, and where it stood going in.
    portal_seen: bool,
    space_from: Option<Place>,
    /// Standing after a teleport until then.
    settle_until: Option<Duration>,
    /// The next leg is the first after a teleport.
    post_teleport: bool,
    /// The route's only spot was said.
    camp_said: bool,
    /// The point to walk to next was chosen (Go Here Next, Restart, a dungeon patrol's start):
    /// the route turned on keeps it, as RynthAi's patrol start does, rather than picking again.
    keep_start: bool,
    /// The route was asked to go on from its point nearest the character (RynthAi's Nearest).
    nearest_asked: bool,
    /// A follow route's character was out of range: it is looked for again from then.
    follow_wait: Option<Duration>,
    door: Option<DoorWork>,
    /// A lever pulled or a lock picked: the door is looked at again then.
    door_wait: Option<Duration>,
    /// Doors that would not open this run.
    shut: BTreeSet<u32>,
    /// Every lever seen this run, where it stands and its name: a door's lever can stand far
    /// from it, out of sight of the door.
    levers_seen: std::collections::BTreeMap<u32, (Place, String)>,
    /// The levers pulled for each door that stayed shut.
    levers_tried: std::collections::BTreeMap<u32, Vec<u32>>,
    /// The last walk failed at a door given up on, and where that door stands.
    at_shut_door: bool,
    shut_door_at: Option<Place>,
    route_live: bool,
    area_live: bool,
    doing: Option<String>,
    warning: bool,
    /// Who is speaking: the area's activity, else the route's.
    area_speaks: bool,
    notes: Vec<(bool, String)>,
    shown: Vec<(bool, String)>,
    /// Use When Passing's use under way and the objects used lately.
    passing: use_passing::UsePassing,
    /// When the objects about are next looked through for one to use.
    passing_look_at: Duration,
    /// The objects said to be behind a wall, each once.
    passing_walled: BTreeSet<u32>,
}

type Shared = Rc<RefCell<State>>;

/// The two hunting activities on one shared state, with Escape Hazards ([`crate::hazard`]), and
/// a handle the client keeps to set the route and the area. `combat` is Auto-Combat's, whose bounds and Test Mode the hunt sets.
#[must_use]
pub fn hunting<C: From<Command> + 'static>(
    settings: HuntSettings,
    combat: Option<CombatHandle>,
) -> (Vec<Box<dyn Activity<C>>>, HuntHandle) {
    let (escape, hazards) = crate::hazard::escape_hazards();
    let s: Shared = Rc::new(RefCell::new(State {
        settings,
        combat,
        hazards: Some(hazards),
        seed: 0x9E37_79B9_7F4A_7C15,
        ..State::default()
    }));
    (
        vec![
            Box::new(RouteHunt { s: Rc::clone(&s) }),
            Box::new(AreaHunt { s: Rc::clone(&s) }),
            Box::new(escape),
        ],
        HuntHandle { s },
    )
}

/// The client's hold on the hunt.
#[derive(Debug, Clone)]
pub struct HuntHandle {
    s: Shared,
}

/// How far the hunt has got, for the window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progress {
    /// The route point walked to next (from 1), and how many there are.
    pub point: Option<(usize, usize)>,
    /// Rooms visited this round, and how many there are.
    pub rooms: Option<(usize, usize)>,
    /// Rounds of the rooms or laps of the route finished.
    pub rounds: u32,
}

impl HuntHandle {
    #[must_use]
    pub fn settings(&self) -> HuntSettings {
        self.s.borrow().settings.clone()
    }

    pub fn set_settings(&self, settings: HuntSettings) {
        self.s.borrow_mut().settings = settings;
    }

    /// Whether Escape Hazards walks out of lava and acid.
    pub fn set_escape_hazards(&self, on: bool) {
        if let Some(h) = &self.s.borrow().hazards {
            h.set_on(on);
        }
    }

    /// The route Hunting a route follows; a new one starts at its first point when walked once,
    /// else at its point to walk to nearest the character.
    pub fn set_route(&self, route: Option<Arc<Route>>) {
        let mut s = self.s.borrow_mut();
        // The same route given again keeps the way round it is walked.
        if s.route != route && (route.is_none() || s.own_way != route) {
            s.leave_walk();
            s.line_sent = None;
            s.route = route;
            s.own_way = None;
            s.next = None;
            s.given_up.clear();
            s.last_fail = None;
            s.backward = false;
            s.finished = false;
            s.fails = 0;
            s.door = None;
            s.sent = None;
            s.until = None;
            s.pts.clear();
            s.gave_way_at = None;
            s.at_jump = false;
            s.route_look = None;
            s.in_sight = None;
            s.camp_said = false;
        }
    }

    /// A route laid for the hunt (a patrol, a walk): set as [`Self::set_route`] sets it, and kept
    /// as this very route when it has the points already walked, so its maker knows it for its
    /// own (RynthAi installs by reference).
    pub fn install_route(&self, route: Arc<Route>) {
        let mut s = self.s.borrow_mut();
        if s.route.as_ref().is_some_and(|r| **r == *route) {
            s.route = Some(route);
            s.own_way = None;
            return;
        }
        s.own_way = None;
        drop(s);
        self.set_route(Some(route));
    }

    /// A route loaded by a chat point's line or `/vt nav load`: a new route, starting where a
    /// new one starts, even when it is the route already followed (RynthAi takes a loaded route
    /// as another route, whatever it holds).
    pub fn load_route(&self, route: Arc<Route>) {
        let mut s = self.s.borrow_mut();
        (s.route, s.own_way) = (None, None);
        drop(s);
        self.set_route(Some(route));
    }

    /// Whether the route is walked the other way round.
    #[must_use]
    pub fn reversed(&self) -> bool {
        self.s.borrow().own_way.is_some()
    }

    /// The route walked the other way round, or its own way, going on from the point walked to
    /// next; one walked to its end goes back from there. Whether there is a route to turn.
    pub fn reverse(&self, on: bool) -> bool {
        let mut s = self.s.borrow_mut();
        let Some(route) = s.route.clone().filter(|r| !r.points.is_empty()) else {
            return false;
        };
        if on == s.own_way.is_some() {
            return true;
        }
        let last = route.points.len() - 1;
        let next = if s.finished {
            Some(0)
        } else {
            s.next.map(|i| last - i.min(last))
        };
        if on {
            let mut other = (*route).clone();
            other.points.reverse();
            s.route = Some(Arc::new(other));
            s.own_way = Some(route);
        } else {
            s.route = s.own_way.take();
        }
        let begun = next.is_some();
        s.next = next;
        s.leave_walk();
        s.line_sent = None;
        s.keep_start = begun;
        s.at_jump = false;
        s.backward = false;
        s.finished = false;
        s.fails = 0;
        s.door = None;
        s.until = None;
        s.pts.clear();
        s.gave_way_at = None;
        s.walk_goal = None;
        s.route_look = None;
        s.in_sight = None;
        true
    }

    /// The route walked again from the first point of the way round it is walked.
    pub fn restart(&self) {
        let last = {
            let s = self.s.borrow();
            let len = s.route.as_ref().map_or(0, |r| r.points.len());
            s.own_way.as_ref().map_or(0, |_| len.saturating_sub(1))
        };
        self.set_next(Some(last));
    }

    /// The landblocks the route's area check wants read from the game's data: those of its
    /// points and of where the character stands, not read yet.
    #[must_use]
    pub fn blocks_wanted(&self) -> Vec<u16> {
        let mut s = self.s.borrow_mut();
        s.pts.blocks_asked = true;
        s.pts.blocks_wanted(s.route.as_deref())
    }

    /// What the game's data says of landblock `block`, for the area check; `None` when it can't
    /// be read.
    pub fn learn_block(&self, block: u16, land: Option<Landblock>) {
        self.s.borrow_mut().pts.learn_block(block, land);
    }

    /// The route waits in a dungeon it has no point in: the Patrol key is the way on
    /// (RynthAi's `NavAreaHoldOffersPatrol`).
    #[must_use]
    pub fn area_hold_offers_patrol(&self) -> bool {
        self.s.borrow().pts.area_hold_offers_patrol()
    }

    #[must_use]
    pub fn route(&self) -> Option<Arc<Route>> {
        self.s.borrow().route.clone()
    }

    /// The route point Hunting a route walks to next: `Some(i)` that point (RynthAi's Go Here
    /// Next and Restart), kept when the route is turned on; `None` its walk point nearest the
    /// character (RynthAi's Nearest). A walk under way to another point is let go, as is a pause
    /// or a wait to come out of a portal at the old point. Points count in the route's own order.
    pub fn set_next(&self, next: Option<usize>) {
        let mut s = self.s.borrow_mut();
        let len = s.route.as_ref().map_or(0, |r| r.points.len());
        let turned = s.own_way.is_some();
        s.next = next
            .filter(|i| *i < len)
            .map(|i| if turned { len - 1 - i } else { i });
        s.line_sent = None;
        if s.next.is_some() {
            s.leave_walk();
        }
        s.keep_start = s.next.is_some();
        s.nearest_asked = s.next.is_none();
        s.at_jump = false;
        s.backward = false;
        s.finished = false;
        s.fails = 0;
        s.door = None;
        s.until = None;
        s.pts.clear();
        s.gave_way_at = None;
        s.walk_goal = None;
        s.route_look = None;
        s.in_sight = None;
    }

    /// The route point walked to next, from 0 in the route's own order, once the route has begun.
    #[must_use]
    pub fn next_point(&self) -> Option<usize> {
        let s = self.s.borrow();
        let len = s.route.as_ref().map_or(0, |r| r.points.len());
        match s.own_way {
            Some(_) => s.next.map(|i| len.saturating_sub(1 + i)),
            None => s.next,
        }
    }

    /// [`Self::next_point`] in the order the route is walked, the other way round when turned.
    #[must_use]
    pub fn next_walked(&self) -> Option<usize> {
        self.s.borrow().next
    }

    /// The portal the route's point walked to now was used through, by id, until the route
    /// goes on from it (RynthAi's `ActivePortalObjId`).
    #[must_use]
    pub fn portal_used(&self) -> Option<u32> {
        let s = self.s.borrow();
        s.portal_used
            .filter(|(i, _)| s.next == Some(*i) && s.route.is_some())
            .map(|(_, id)| id)
    }

    /// Whether the portal point walked to now was used and its teleport is waited for.
    #[must_use]
    pub fn waits_for_portal(&self) -> bool {
        let s = self.s.borrow();
        s.pts.waits_for_portal() && s.route.is_some()
    }

    /// What Hunting a route says it is doing while it walks, and whether that is a warning, as
    /// its report gives it: the Nav HUD's status line (RynthAi's `NavStatusLine`).
    #[must_use]
    pub fn doing(&self) -> Option<(String, bool)> {
        let s = self.s.borrow();
        s.route_live
            .then(|| s.doing.clone())
            .flatten()
            .map(|d| (d, s.warning))
    }

    /// Whether a route walked once came to its end, or was stopped short of it for good.
    #[must_use]
    pub fn route_finished(&self) -> bool {
        self.s.borrow().finished
    }

    /// The doors the route walk gave up on this run, that would not open.
    #[must_use]
    pub fn doors_given_up(&self) -> BTreeSet<u32> {
        self.s.borrow().shut.clone()
    }

    /// Whether the route keeps the point it was walking to after a fight (RynthAi's
    /// `KeepWaypointAfterPause`, on while its dungeon patrol runs).
    pub fn set_keep_point(&self, on: bool) {
        self.s.borrow_mut().keep_point = on;
    }

    /// The route points passed over as not reached since the last call, each with why its last
    /// walk failed: a walk stuck for good on its way there.
    pub fn take_given_up(&self) -> Vec<(usize, String)> {
        std::mem::take(&mut self.s.borrow_mut().given_up)
    }

    /// Where Hunting an area hunts outdoors.
    pub fn set_area(&self, area: Area) {
        let mut s = self.s.borrow_mut();
        if s.area != area {
            // A new radius keeps the middle the hunt took (RynthAi's start stays where it was).
            if s.area.centre != area.centre {
                s.centre = area.centre;
            }
            s.area = area;
            s.roam = None;
            s.walks = None;
            s.roam_seen.clear();
        }
    }

    /// The fence a script sets round the hunt, or none (RynthAi's `/ra hunt fence`).
    pub fn set_fence(&self, fence: Option<Fence>) {
        let mut s = self.s.borrow_mut();
        if s.fence != fence {
            s.fence = fence;
            s.roam = None;
            s.walks = None;
            s.roam_seen.clear();
            let line = fence.map_or_else(
                || "The fence round the hunt is lifted.".to_owned(),
                |f| format!("The hunt keeps inside {}.", f.words()),
            );
            s.note(line);
        }
    }

    #[must_use]
    pub fn fence(&self) -> Option<Fence> {
        self.s.borrow().fence
    }

    /// The walks the outdoor hunt waits for before it picks a monster. The client plans them in
    /// the background, takes no turn for it, and answers each with [`Self::walk_found`].
    #[must_use]
    pub fn walks_wanted(&self) -> Option<WalksWanted> {
        let s = self.s.borrow();
        s.walks
            .as_ref()
            .filter(|w| !w.answered())
            .or_else(|| {
                s.route_look
                    .as_ref()
                    .map(|l| &l.search)
                    .filter(|w| !w.answered())
            })
            .map(|w| w.wanted.clone())
    }

    /// The walk to `monster` the client found for `search`.
    pub fn walk_found(&self, search: u64, monster: u32, walk: Walked) {
        let mut s = self.s.borrow_mut();
        let s = &mut *s;
        let searches = [
            s.walks.as_mut(),
            s.route_look.as_mut().map(|l| &mut l.search),
        ];
        for w in searches
            .into_iter()
            .flatten()
            .filter(|w| w.wanted.search == search)
        {
            if w.wanted.to.iter().any(|(id, _)| *id == monster)
                && !w.found.iter().any(|(id, _)| *id == monster)
            {
                w.found.push((monster, walk));
            }
        }
    }

    /// The experience a kill of the monster named `name` gives, as the hunt learned it from the
    /// character's own kills (or was told it).
    #[must_use]
    pub fn learned_xp(&self, name: &str) -> Option<u64> {
        let s = self.s.borrow();
        s.xp_learned
            .get(&name.to_lowercase())
            .filter(|(_, kills)| *kills > 0)
            .map(|(xp, kills)| xp / u64::from(*kills))
    }

    /// Experience per kill known from elsewhere (the Journal's monsters), for the "Most XP"
    /// pick: kept where the hunt has learned none of its own.
    pub fn teach_xp(&self, name: &str, per_kill: u64) {
        if per_kill == 0 {
            return;
        }
        self.s
            .borrow_mut()
            .xp_learned
            .entry(name.to_lowercase())
            .or_insert((per_kill, 1));
    }

    #[must_use]
    pub fn area(&self) -> Area {
        let s = self.s.borrow();
        Area {
            centre: s.centre.or(s.area.centre),
            radius: s.area.radius,
        }
    }

    /// While Hunting an area is on, where it started and how far from there it may roam,
    /// metres. `None` while it is off, patrols a dungeon, has no middle yet or goes anywhere.
    #[must_use]
    pub fn hunt_area(&self) -> Option<(Place, f32)> {
        let s = self.s.borrow();
        if !s.area_on_now || s.settings.patrol || s.area.anywhere() {
            return None;
        }
        s.centre.map(|c| (c, s.area.radius))
    }

    /// The dungeon whose rooms the patrol waits for. The client looks for them in the background,
    /// takes no turn for it, and puts them in [`Observation::rooms`] or says why not with
    /// [`Self::rooms_not_found`].
    #[must_use]
    pub fn rooms_wanted(&self) -> Option<u16> {
        self.s.borrow().rooms_wanted.map(|(d, _)| d)
    }

    /// The client found no rooms in `dungeon`, and why (`outdoors` for a building's cells).
    pub fn rooms_not_found(&self, dungeon: u16, why: &str) {
        let mut s = self.s.borrow_mut();
        if s.rooms_wanted.is_some_and(|(d, _)| d == dungeon) {
            s.rooms_wanted = None;
        }
        s.rooms_failed.push((dungeon, why.to_owned()));
    }

    /// Where the hunt goes on from after a death.
    #[must_use]
    pub fn resume(&self) -> Resume {
        Rc::clone(&self.s.borrow().resume)
    }

    /// The middles of the rooms a dungeon patrol walks to next, at most `most`: the room it is
    /// walking to, then the round's rooms after it not yet visited, in the order it walks them;
    /// walking home at a round's end, the room it started from. None while no patrol walks.
    #[must_use]
    pub fn patrol_ahead(&self, most: usize) -> Vec<Place> {
        let s = self.s.borrow();
        let p = &s.patrol;
        let (Some(rooms), Some(target)) = (p.rooms.as_ref(), p.target) else {
            return Vec::new();
        };
        let centre = |r: u32| rooms.rooms.get(r as usize).map(|x| x.centre);
        if p.homeward {
            return centre(target).into_iter().collect();
        }
        let due = |r: u32| {
            p.visits
                .get(r as usize)
                .copied()
                .flatten()
                .is_none_or(|v| v < p.round_from)
        };
        std::iter::once(target)
            .chain(
                p.order
                    .iter()
                    .skip_while(|&&r| r != target)
                    .skip(1)
                    .copied()
                    .filter(|&r| due(r)),
            )
            .filter_map(centre)
            .take(most)
            .collect()
    }

    #[must_use]
    pub fn progress(&self) -> Progress {
        let s = self.s.borrow();
        let point = s
            .route
            .as_ref()
            .and_then(|r| s.next.map(|n| (n + 1, r.points.len())));
        let rooms = s.patrol.rooms.as_ref().map(|r| {
            let seen = s
                .patrol
                .visits
                .iter()
                .zip(0..)
                .filter(|(v, r)| {
                    v.is_some_and(|t| t >= s.patrol.round_from) && !s.patrol.unreached.contains(r)
                })
                .count();
            (seen, r.rooms.len())
        });
        Progress {
            point,
            rooms,
            rounds: s.laps + s.patrol.rounds,
        }
    }
}

/// Following a route's points.
#[derive(Debug)]
pub struct RouteHunt {
    s: Shared,
}

/// Roaming an area outdoors, or patrolling a dungeon's rooms.
#[derive(Debug)]
pub struct AreaHunt {
    s: Shared,
}

fn walk<C: From<Command>>(to: Place, within: f32, metres: f32, what: &str) -> Step<C> {
    // A slow walk round walls takes about twice the straight distance at two metres a second.
    let secs = (metres.max(10.0) + 20.0).min(300.0);
    Step::Act(
        Action::command(
            ActionKind::Move,
            Some(AutoDomain::Nav),
            C::from(Command::Walk {
                to,
                within,
                drops: true,
            }),
            what,
        )
        .with_timeout(Duration::from_secs_f32(secs)),
    )
}

/// How far a dungeon's walks keep from a portal, metres: more than the 3 within which the client
/// takes a walk's end as the portal itself, and no longer keeps off it.
const PORTAL_KEEP: f32 = 3.25;

impl State {
    /// The walk to `to`. The client plans it round a portal in the way.
    fn walk_to<C: From<Command>>(
        &mut self,
        to: Place,
        within: f32,
        metres: f32,
        what: &str,
    ) -> Step<C> {
        self.walk_goal = Some((to, within));
        walk(to, within, metres, what)
    }

    /// The walk of a route's leg to `to`: steered as RynthAi walks a route, and run on from to
    /// `next` when there is one, its corner rounded when it is a plain point. Round a portal, it
    /// is walked as [`Self::walk_to`] walks to any place.
    #[allow(clippy::too_many_arguments)]
    fn walk_leg<C: From<Command>>(
        &mut self,
        here: Option<Place>,
        to: Place,
        next: Option<(Place, bool)>,
        within: f32,
        tight: bool,
        metres: f32,
        what: &str,
    ) -> Step<C> {
        if here.is_some_and(|h| self.by_portal(&h, &to)) {
            self.sent = Some(Sent::Walk);
            return self.walk_to(to, within, metres, what);
        }
        self.sent = Some(Sent::Leg(to));
        self.walk_goal = Some((to, within));
        let secs = (metres.max(10.0) + 20.0).min(300.0);
        Step::Act(
            Action::command(
                ActionKind::Move,
                Some(AutoDomain::Nav),
                C::from(Command::Leg(Box::new(Leg {
                    to,
                    next: next.map(|(p, _)| p),
                    round: next.is_some_and(|(_, round)| round),
                    within,
                    tight,
                    turn_first: std::mem::take(&mut self.post_teleport),
                    steering: self.settings.steering,
                }))),
                what,
            )
            .with_timeout(Duration::from_secs_f32(secs)),
        )
    }

    /// A leg's walk reached its point: on to the next, when it was a walk point. A jump point's
    /// leap is still to be made from where it stands.
    fn reached_leg(&mut self, to: Place) {
        if self.leg_to_walk_point(to) {
            self.set_resume(to);
            let _ = self.advance();
        } else {
            self.at_jump = true;
        }
    }

    /// Whether the leg to `to` is the walk to the route's next walk point, not to a jump.
    fn leg_to_walk_point(&self, to: Place) -> bool {
        self.route
            .as_ref()
            .zip(self.next)
            .is_some_and(|(r, i)| {
                matches!(r.points.get(i), Some(Waypoint::Walk(p) | Waypoint::Doorway(p)) if *p == to)
            })
    }

    /// Whether the route's next point to walk to after this one is too far to walk on to from
    /// `here` (`NextWalkTargetBeyond`).
    fn next_walk_far(&self, here: Option<Place>) -> bool {
        let (Some(route), Some(i)) = (self.route.as_ref(), self.next) else {
            return false;
        };
        self.next_walk_beyond(route, i, here, Self::off_track())
            .is_some()
    }

    /// The route ends here, saying why.
    fn stop_route(&mut self, why: String) {
        self.finished = true;
        self.fails = 0;
        self.note(why);
    }

    /// The point the route walks to after the one it is on, run on to without stopping, as
    /// RynthAi never stops between points it walks to: a walk point, a jump's edge, a vendor or a
    /// person to talk to. With it, whether its corner may be rounded: only toward a plain walk
    /// point, and not where a linear route turns back (RynthAi's `PeekNext`).
    fn point_after(&self) -> Option<(Place, bool)> {
        let route = self.route.as_ref()?;
        let (n, i) = (route.points.len(), self.next?);
        let (j, ahead) = match route.kind {
            RouteKind::Circular => ((i + 1) % n.max(1), true),
            RouteKind::Linear if self.backward => match i.checked_sub(1) {
                Some(j) => (j, true),
                None => (i + 1, false),
            },
            RouteKind::Linear if i + 1 >= n => (i.checked_sub(1)?, false),
            _ => (i + 1, true),
        };
        if j == i {
            return None;
        }
        match route.points.get(j)? {
            Waypoint::Walk(p) | Waypoint::Doorway(p) => Some((*p, ahead)),
            Waypoint::Jump { at: Some(p), .. }
            | Waypoint::Vendor { at: p, .. }
            | Waypoint::Npc { at: p, .. } => Some((*p, false)),
            _ => None,
        }
    }

    /// A walk to the route's point `i` of `n` failed: after the second from the same place, the
    /// next waits a little, longer each time.
    fn kept_trying(&mut self, i: usize, n: usize, here: Option<Place>, now: Duration) {
        let same = self.kept_at.take().filter(|k| {
            k.point == i
                && match (k.from, here) {
                    (Some(a), Some(b)) => a.distance(&b) <= KEPT_NEAR,
                    _ => false,
                }
        });
        let (tries, from) = same.map_or((1, here), |k| (k.tries + 1, k.from));
        let rest = match tries {
            1 => Duration::ZERO,
            n => (KEPT_REST * 2_u32.pow((n - 2).min(8))).min(KEPT_LONGEST),
        };
        self.kept_at = Some(KeptAt {
            point: i,
            from,
            tries,
            until: now + rest,
        });
        if tries == KEPT_SAID {
            self.note(format!(
                "No path to point {} of {n} from the current location. Retrying.",
                i + 1
            ));
        }
    }

    /// The walk just answered done ended farther across the ground from where it went than its
    /// reach and [`ENDED_SHORT`]: the travel stopped as near as it could. Sending it again only
    /// arrives where it stands, at once, again and again.
    fn ended_short(&mut self, w: &Observation) -> bool {
        match (self.walk_goal.take(), w.position) {
            (Some((to, within)), Some(h)) => h.across(&to) > within + ENDED_SHORT,
            _ => false,
        }
    }

    /// A teleport Hunting an area didn't make, or the player's trip from Travel, that leaves the
    /// character outside the area pauses it rather than walking back. A death's is the hunt's own
    /// way back. It goes on once the character is inside the area again.
    fn watch_area_move(&mut self, w: &Observation, now: Duration) {
        let dead = w.character.as_ref().is_some_and(|c| c.dead());
        if dead || self.area_deaths.is_some_and(|d| w.deaths > d) {
            self.area_died_at = Some(now);
        }
        self.area_deaths = Some(w.deaths);
        if w.portal_space || w.recalling {
            self.area_in_space = true;
            self.area_seen = None;
            return;
        }
        let here = w.position;
        let jumped = match (self.area_seen, here) {
            (Some((was, at)), Some(h)) => {
                now.saturating_sub(at) <= following::TELEPORT_TICK
                    && h.across(&was) > following::TELEPORT_JUMP
            }
            _ => false,
        };
        self.area_seen = here.map(|h| (h, now));
        if w.lagging_for >= LAGGED {
            self.area_lagged = Some(now);
        }
        // After a lag the server puts the character where it ran on to, or back on its way.
        let lagged = self
            .area_lagged
            .is_some_and(|t| now.saturating_sub(t) < LAG_SETTLES);
        let put_back = here.is_some_and(|h| self.stood_near(&h, now)) || lagged;
        let trip_over = std::mem::replace(&mut self.area_travelling, w.travelling) && !w.travelling;
        if w.travelling {
            // The trip is judged where it ends.
            return;
        }
        let moved = std::mem::take(&mut self.area_in_space) || (jumped && !put_back);
        let (Some(h), Some(c)) = (here, self.centre) else {
            return;
        };
        let outside = !self.in_dungeon(&h) && h.across(&c) > self.roam_radius();
        if self.area_paused {
            if !outside && !self.in_dungeon(&h) {
                self.area_paused = false;
                self.note("Back in the hunting area. Resuming.");
            }
            return;
        }
        // A landing soon after a death, its recall included, is the death's.
        let death = self
            .area_died_at
            .is_some_and(|t| now.saturating_sub(t) < AFTER_DEATH);
        if !(moved || trip_over) || !outside || death {
            return;
        }
        self.area_paused = true;
        self.roam = None;
        self.walks = None;
        self.hunting = None;
        self.hunt_walk = None;
        self.until = None;
        let how = if trip_over {
            "Your trip from Travel"
        } else {
            "A teleport it didn't make"
        };
        let line = format!(
            "{how} moved you {} m from the center. Return to the hunting area or toggle the feature off and on to resume.",
            h.across(&c).round()
        );
        self.note(line);
        self.say(
            "Paused after the character was moved out of the area.",
            true,
        );
    }

    /// Whether the character stood about `h` within [`TRAIL_FOR`], which is noted as it goes.
    fn stood_near(&mut self, h: &Place, now: Duration) -> bool {
        self.area_trail
            .retain(|(_, t)| now.saturating_sub(*t) <= TRAIL_FOR);
        let near = self
            .area_trail
            .iter()
            .any(|(p, _)| p.across(h) <= TRAIL_NEAR);
        match self.area_trail.back_mut() {
            Some((p, t)) if p.across(h) < TRAIL_STEP => *t = now,
            _ => self.area_trail.push_back((*h, now)),
        }
        near
    }

    /// Whether a roaming place near `p` was stopped short of lately.
    fn roam_skipped(&self, p: &Place, now: Duration) -> bool {
        self.roam_skips
            .iter()
            .any(|(q, until)| now < *until && q.across(p) < ROAM_SKIP_NEAR)
    }

    /// Hunting an area goes on afresh: round where the character stands when no middle is set,
    /// with nothing walked to and nothing left out, as RynthAi's hunt starts.
    fn area_afresh(&mut self) {
        self.centre = self.area.centre;
        self.roam = None;
        self.hunting = None;
        self.hunt_skips.clear();
        self.roam_skips.clear();
        self.roam_seen.clear();
        self.snags.clear();
        self.walks = None;
        self.last_search = None;
        self.hunt_walk = None;
        self.retarget = false;
        self.walk_goal = None;
        self.until = None;
        self.fails = 0;
        self.said_outside = false;
        self.area_paused = false;
        // A patrol started again is laid out from where the character stands.
        if self.settings.patrol {
            self.patrol = Patrol::default();
        }
    }

    /// Whether the way from `here` to `to` passes a portal seen in the dungeon an area hunt is
    /// in, which would carry the character out of it. A floor that hurt is not walked round, as
    /// RynthAi's route walks on past it and leaves the getting out to the escape.
    fn by_portal(&self, here: &Place, to: &Place) -> bool {
        self.area_on_now && passes_by(here, to, &self.patrol.portals, PORTAL_KEEP)
    }

    /// The priority Auto-Combat's rules give `m`, as RynthAi's hunt takes its monsters from
    /// combat's own list; `None` for one it would not fight.
    fn hunt_priority(&self, m: &crate::combat::Monster) -> Option<i32> {
        self.combat.as_ref().map_or(Some(0), |c| c.hunt_priority(m))
    }

    /// Leave monster `id` alone for [`HUNT_SKIP`], saying why.
    fn leave_monster(&mut self, id: u32, name: &str, why: &str, now: Duration) {
        self.note(format!("Leaving the {name} alone for two minutes: {why}."));
        self.hunt_skips.push((id, now + HUNT_SKIP));
        if self.hunting.is_some_and(|(h, _)| h == id) {
            self.hunting = None;
        }
    }

    /// The monster `id` walked to, at `at`, is on another floor than the character: it is left
    /// alone, and every monster in its building's cell for longer (RynthAi's floor apart).
    fn leave_floor(&mut self, id: u32, name: &str, at: &Place, now: Duration) {
        self.leave_monster(id, name, "it is on another floor", now);
        if at.indoors() {
            self.hunt_cell_skips.push((at.cell, now + CELL_SKIP));
            self.details
                .push("Monsters in that room will be skipped for 10 minutes.".to_owned());
        }
    }

    /// Whether the character at `here` has been a floor away from the monster walked to, at `at`,
    /// for [`UNDER_FOR`] in all.
    fn too_long_under(&mut self, here: &Place, at: &Place, now: Duration) -> bool {
        if here.across(at) > UNDER_NEAR || (at.z - here.z).abs() <= HUNT_RISE {
            self.under.1 = None;
            return false;
        }
        if let Some(last) = self.under.1.replace(now) {
            self.under.0 += now.saturating_sub(last).min(Duration::from_secs(1));
        }
        self.under.0 >= UNDER_FOR
    }

    /// No walk was found from `here` to the monster `id`.
    fn no_walk_from(&mut self, here: &Place, id: u32) {
        let spot = self
            .bad_spot
            .take()
            .filter(|b| b.at.across(here) <= BAD_SPOT_NEAR);
        let mut spot = spot.unwrap_or_else(|| BadSpot {
            at: *here,
            left: BTreeSet::new(),
        });
        spot.left.insert(id);
        self.bad_spot = Some(spot);
    }

    /// Off a spot no walk to [`BAD_SPOT_LEFT`] monsters was found from: the place to step back
    /// to, the way the character came, with those monsters looked at again from there.
    fn step_off(&mut self, here: &Place) -> Option<Place> {
        let spot = self.bad_spot.as_ref()?;
        if spot.left.len() < BAD_SPOT_LEFT
            || spot.at.across(here) > BAD_SPOT_NEAR
            || self.step_backs >= STEP_BACKS
            || here.indoors()
        {
            return None;
        }
        let back = self
            .area_trail
            .iter()
            .rev()
            .map(|(p, _)| *p)
            .find(|p| p.across(here) >= STEP_BACK)
            .filter(|p| p.across(here) <= TRAIL_NEAR && !p.indoors())?;
        let left = self.bad_spot.take().map(|b| b.left).unwrap_or_default();
        self.hunt_skips.retain(|(id, _)| !left.contains(id));
        self.step_backs += 1;
        self.walks = None;
        self.last_search = None;
        self.note("No path forward. Retracing the previous steps.");
        Some(back)
    }

    /// A walk of the hunt from `here` toward `to` got stuck: the spot a little on from where it
    /// stopped is kept for [`SNAG_KEEP`] (one already kept near it is kept longer).
    fn snagged(&mut self, here: &Place, to: &Place, now: Duration) {
        let d = here.across(to);
        let spot = if d > 0.1 {
            let (hx, hy, _) = here.global();
            let (tx, ty, _) = to.global();
            let k = SNAG_AHEAD.min(d) / d;
            here.offset((tx - hx) * k, (ty - hy) * k)
        } else {
            *here
        };
        self.snags.retain(|(_, until)| now < *until);
        if let Some(s) = self
            .snags
            .iter_mut()
            .find(|(p, _)| p.across(&spot) <= SNAG_NEAR)
        {
            s.1 = now + SNAG_KEEP;
        } else {
            self.snags.push((spot, now + SNAG_KEEP));
            self.details.push(format!(
                "Got stuck {}: no walk goes by there for {}.",
                crate::away::where_words(Some(&spot)),
                spoken(SNAG_KEEP)
            ));
        }
    }

    /// Whether the way from `here` to `to` passes within [`SNAG_NEAR`] of a spot a walk got
    /// stuck at, not counting one by where it starts: standing at a snag, every way would start
    /// by it.
    fn passes_snag(&self, here: &Place, to: &Place, now: Duration) -> bool {
        let (hx, hy, _) = here.global();
        let (tx, ty, _) = to.global();
        let (dx, dy) = (tx - hx, ty - hy);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        self.snags
            .iter()
            .filter(|(_, until)| now < *until)
            .any(|(s, _)| {
                let (sx, sy, _) = s.global();
                let t = (((sx - hx) * dx + (sy - hy) * dy) / len2).clamp(0.0, 1.0);
                let (qx, qy) = (hx + dx * t, hy + dy * t);
                let off = ((qx - sx).powi(2) + (qy - sy).powi(2)).sqrt();
                let along = ((qx - hx).powi(2) + (qy - hy).powi(2)).sqrt();
                off <= SNAG_NEAR && along > 1.0
            })
    }

    /// The side of the squares the roamed area is cut into, metres.
    fn roam_side(&self) -> f32 {
        let r = self.roam_radius();
        (r / 2.5)
            .min(ROAM_SQUARE_MOST)
            .max(self.settings.roam_step.min(ROAM_SQUARE_MOST))
            .max(2.0 * r / ROAM_SQUARES.sqrt())
            .max(1.0)
    }

    /// The square of the roamed area `p` lies in, counted from the middle.
    fn roam_square(&self, p: &Place) -> Option<(i32, i32)> {
        let c = self.centre?;
        let side = self.roam_side();
        let (px, py, _) = p.global();
        let (cx, cy, _) = c.global();
        // LINT-OK: a square's count across an area of at most a few thousand metres.
        #[allow(clippy::cast_possible_truncation)]
        let at = |v: f32| (v / side).floor().clamp(-10_000.0, 10_000.0) as i32;
        Some((at(px - cx), at(py - cy)))
    }

    /// Experience per kill of the monster named `name`, learned or told.
    fn xp_of(&self, name: &str) -> Option<f32> {
        self.xp_learned
            .get(&name.to_lowercase())
            .filter(|(xp, kills)| *kills > 0 && *xp > 0)
            .map(|(xp, kills)| {
                #[allow(clippy::cast_precision_loss)]
                // LINT-OK: experience compared, not counted.
                let per = (*xp / u64::from(*kills)) as f32;
                per
            })
    }

    /// The character's own kills and the experience that came: each kill's experience, learned
    /// by its monster's name.
    fn learn_xp(&mut self, w: &Observation, now: Duration) {
        for e in &w.combat {
            if let pyreal_plugin_api::CombatEvent::Kill {
                name, own: true, ..
            } = e
            {
                self.xp_kills.push((name.to_lowercase(), now));
            }
        }
        self.xp_kills
            .retain(|(_, at)| now.saturating_sub(*at) <= XP_AFTER_KILL);
        let before = self.xp_seen.replace(w.experience);
        let Some(gained) = before
            .and_then(|b| w.experience.checked_sub(b))
            .filter(|g| *g > 0)
        else {
            return;
        };
        if self.xp_kills.is_empty() {
            return;
        }
        let (name, _) = self.xp_kills.remove(0);
        let e = self.xp_learned.entry(name).or_insert((0, 0));
        e.0 += gained;
        e.1 += 1;
    }

    /// The route or its next point changed: the walk under way to a point is no longer its own.
    fn leave_walk(&mut self) {
        match self.sent {
            Some(Sent::Leg(to)) => self.left_walk = Some(Some(to)),
            Some(Sent::Walk) => self.left_walk = Some(None),
            _ => return,
        }
        self.sent = None;
    }

    /// Whether the walk left by [`Self::leave_walk`] stops: not when the point now next is where
    /// it goes, as a patrol laid again on the way often has it.
    fn walk_left(&mut self) -> bool {
        let Some(to) = self.left_walk.take() else {
            return false;
        };
        let next = self
            .next
            .and_then(|i| self.route.as_ref()?.points.get(i)?.place().copied());
        if let (Some(to), true) = (to, next == to) {
            self.sent = Some(Sent::Leg(to));
            return false;
        }
        true
    }

    /// A shut door opened: the rooms given up on this round, and the joins closed, are tried
    /// again, so the rooms behind the door are walked to this round.
    fn door_opened(&mut self) {
        let given_up = std::mem::take(&mut self.patrol.given_up);
        self.patrol.cut_off.clear();
        if given_up.is_empty() && self.patrol.closed.is_empty() {
            return;
        }
        for r in given_up {
            self.patrol.unreached.remove(&r);
            if let Some(v) = self.patrol.visits.get_mut(r as usize) {
                *v = None;
            }
        }
        self.patrol.closed.clear();
        self.patrol.homeward = false;
        self.patrol.target = None;
        self.patrol.relay = true;
    }

    /// Whether `p` is in a dungeon, not outdoors or in a building.
    fn in_dungeon(&self, p: &Place) -> bool {
        p.indoors() && u16::try_from(p.cell >> 16).is_ok_and(|b| !self.buildings.contains(&b))
    }

    /// Remember the portals seen in `dungeon`, so the patrol goes round them. Whether one was
    /// seen for the first time.
    fn see_portals(&mut self, w: &Observation, dungeon: u16) -> bool {
        let Some(f) = w.field.as_ref() else {
            return false;
        };
        let known = self.patrol.portals.len();
        for x in f
            .fixtures
            .iter()
            .filter(|x| x.kind == FixtureKind::Portal && x.place.cell >> 16 == u32::from(dungeon))
        {
            if !self
                .patrol
                .portals
                .iter()
                .any(|p| p.distance(&x.place) < 1.0)
            {
                self.patrol.portals.push(x.place);
            }
        }
        self.patrol.portals.len() > known
    }

    /// The rooms and failures the client found since the last tick, kept by dungeon; and, in a
    /// dungeon whose rooms are not known, the search asked for, once.
    fn see_rooms(&mut self, w: &Observation, now: Duration) {
        if let Some(r) = w.rooms.as_ref() {
            if !self
                .known_rooms
                .get(&r.dungeon)
                .is_some_and(|k| Arc::ptr_eq(k, r))
            {
                self.known_rooms.insert(r.dungeon, Arc::clone(r));
                self.rooms_trouble.remove(&r.dungeon);
                if let Some((_, since)) = self.rooms_wanted.filter(|(d, _)| *d == r.dungeon) {
                    self.rooms_wanted = None;
                    self.details.push(format!(
                        "Found this dungeon's {} rooms in {:.1} seconds.",
                        r.rooms.len(),
                        now.saturating_sub(since).as_secs_f64()
                    ));
                }
            }
        }
        for (block, why) in std::mem::take(&mut self.rooms_failed) {
            if why == "outdoors" {
                // Interior cells with no dungeon round them: a building, roamed as the land is.
                self.buildings.insert(block);
                self.note(
                    "This is a building, not a dungeon, so the hunt roams it as the land round it.",
                );
                continue;
            }
            let line = format!("The rooms of this dungeon were not found ({why}).");
            let again = now + ROOMS_AGAIN;
            // Said once; a search that fails the same way again only waits again.
            if self
                .rooms_trouble
                .get(&block)
                .is_none_or(|(l, _)| *l != line)
            {
                self.note(line.clone());
                self.details.push(format!(
                    "The rooms of this dungeon are looked for again in {}.",
                    spoken(ROOMS_AGAIN)
                ));
            }
            self.rooms_trouble.insert(block, (line, again));
        }
        let Some(here) = w.position.filter(|h| self.in_dungeon(h)) else {
            self.rooms_wanted = None;
            return;
        };
        let Ok(block) = u16::try_from(here.cell >> 16) else {
            return;
        };
        if self.known_rooms.contains_key(&block) {
            return;
        }
        if let Some((line, again)) = self.rooms_trouble.get(&block) {
            if now < *again {
                let line = line.clone();
                self.say(line, true);
                return;
            }
        }
        if self.rooms_wanted.is_none_or(|(d, _)| d != block) {
            self.rooms_wanted = Some((block, now));
            self.details
                .push("Looking for this dungeon's rooms.".into());
        }
        self.say("Finding this dungeon's rooms.", false);
    }

    /// In a dungeon whose rooms are not found yet: the patrol takes no turn meanwhile.
    fn rooms_pending(&self, here: &Place) -> bool {
        self.in_dungeon(here)
            && u16::try_from(here.cell >> 16).is_ok_and(|b| !self.known_rooms.contains_key(&b))
    }

    fn say(&mut self, doing: impl Into<String>, warning: bool) {
        self.doing = Some(doing.into());
        self.warning = warning;
    }

    fn note(&mut self, line: impl Into<String>) {
        let line = (self.area_speaks, line.into());
        if !self.notes.contains(&line) {
            self.notes.push(line);
            if self.notes.len() > 20 {
                self.notes.remove(0);
            }
        }
    }

    /// The last few notes of the area's activity, or the route's.
    fn last_notes(&self, area: bool) -> Vec<String> {
        let mine: Vec<String> = self
            .notes
            .iter()
            .filter(|(a, _)| *a == area)
            .map(|(_, n)| n.clone())
            .collect();
        mine[mine.len().saturating_sub(4)..].to_vec()
    }

    /// A walk failed for `why`: a door to open, or one more failure toward passing it over.
    /// Answers whether the point or room is to be passed over.
    fn walk_failed(&mut self, why: &str, w: &Observation) -> bool {
        if why == GAVE_WAY || why == PLAYER_TOOK_OVER || why == LET_GO || why == TRAVELLING {
            return false;
        }
        self.see_levers(w);
        self.last_fail = Some(why.to_owned());
        if why.contains("door") && self.door.is_none() {
            if let Some(d) = self.shut_door(w) {
                self.door = Some(d);
                return false;
            }
            // At a door already given up on: no second try, the way through it is closed.
            let given_up = w.field.as_ref().and_then(|f| {
                f.fixtures
                    .iter()
                    .filter(|x| {
                        x.kind == FixtureKind::Door { open: false }
                            && x.distance <= self.settings.reach
                            && self.shut.contains(&x.id)
                    })
                    .min_by(|a, b| a.distance.total_cmp(&b.distance))
                    .map(|x| x.place)
            });
            if let Some(at) = given_up {
                self.at_shut_door = true;
                self.shut_door_at = Some(at);
                self.fails = self.settings.tries;
                return true;
            }
        }
        self.fails += 1;
        self.fails >= self.settings.tries
    }

    /// A shut door across the straight way from `here` to `to`, within reach, that opens by its
    /// lever, whose lever is pulled before the walk rather than after it fails at the door: one
    /// the server says is used only by its lever, else (where it hasn't said) one with a lever by
    /// it. Only the lever nearest the door is taken.
    fn lever_door_ahead(&self, w: &Observation, here: &Place, to: &Place) -> Option<DoorWork> {
        let f = w.field.as_ref()?;
        let (hx, hy, _) = here.global();
        let (tx, ty, _) = to.global();
        let (dx, dy) = (tx - hx, ty - hy);
        let len2 = dx * dx + dy * dy;
        if len2 < 1.0 {
            return None;
        }
        let door = f
            .fixtures
            .iter()
            .filter(|x| {
                x.kind == FixtureKind::Door { open: false }
                    && x.lever_only != Some(false)
                    && x.distance <= self.settings.reach
                    && !self.shut.contains(&x.id)
            })
            .find(|x| {
                let (px, py, _) = x.place.global();
                let t = ((px - hx) * dx + (py - hy) * dy) / len2;
                let off = ((hx + dx * t - px).powi(2) + (hy + dy * t - py).powi(2)).sqrt();
                (0.0..1.0).contains(&t) && off <= DOOR_ACROSS_WAY
            })?;
        let lever = f
            .fixtures
            .iter()
            .filter(|x| x.kind == FixtureKind::Lever)
            .filter(|x| x.place.distance(&door.place) <= self.settings.reach)
            .min_by(|a, b| {
                a.place
                    .distance(&door.place)
                    .total_cmp(&b.place.distance(&door.place))
            })?;
        Some(DoorWork {
            door: door.id,
            name: door.name.clone(),
            lever: Some(lever.id),
            plate: lever.name.to_lowercase().contains("plate"),
            pulls: 0,
            keys: Vec::new(),
            picks: 0,
            unlocked: false,
        })
    }

    /// Before a walk from `here` to `to`: the lever of a door across the way, pulled first.
    fn open_ahead<C: From<Command>>(
        &mut self,
        w: &Observation,
        here: Option<Place>,
        to: &Place,
    ) -> Option<Step<C>> {
        if self.door.is_some() {
            return None;
        }
        let d = self.lever_door_ahead(w, &here?, to)?;
        self.note(format!(
            "The {} ahead opens by its lever: pulling it before walking on.",
            d.name
        ));
        self.door = Some(d);
        self.open_door(w)
    }

    /// The nearest shut door near the character not yet given up on.
    fn shut_door(&self, w: &Observation) -> Option<DoorWork> {
        let f = w.field.as_ref()?;
        let door = f.fixtures.iter().find(|x| {
            x.kind == FixtureKind::Door { open: false }
                && x.distance <= self.settings.reach
                && !self.shut.contains(&x.id)
        })?;
        let lever = (door.lever_only != Some(false))
            .then(|| self.next_lever(door.id, &door.place))
            .flatten();
        Some(DoorWork {
            door: door.id,
            name: door.name.clone(),
            lever: lever.map(|(id, _)| id),
            plate: lever.is_some_and(|(_, plate)| plate),
            pulls: 0,
            keys: Vec::new(),
            picks: 0,
            unlocked: false,
        })
    }

    /// The levers in the field, kept with every one seen before.
    fn see_levers(&mut self, w: &Observation) {
        if let Some(f) = w.field.as_ref() {
            for x in f.fixtures.iter().filter(|x| x.kind == FixtureKind::Lever) {
                self.levers_seen.insert(x.id, (x.place, x.name.clone()));
            }
        }
    }

    /// The lever to try next for the door at `at`: of the levers seen on its level in its
    /// landblock and not yet tried for it, the nearest it, up to [`LEVER_FAR`] off; and whether
    /// it is a pressure plate.
    fn next_lever(&self, door: u32, at: &Place) -> Option<(u32, bool)> {
        let tried = self.levers_tried.get(&door);
        self.levers_seen
            .iter()
            .filter(|(id, _)| tried.is_none_or(|t| !t.contains(id)))
            .filter(|(_, (p, _))| {
                p.cell >> 16 == at.cell >> 16
                    && (p.z - at.z).abs() < 6.0
                    && p.distance(at) <= LEVER_FAR
            })
            .min_by(|a, b| a.1 .0.distance(at).total_cmp(&b.1 .0.distance(at)))
            .map(|(id, (_, name))| (*id, name.to_lowercase().contains("plate")))
    }

    /// The next step at a shut door: its lever (pulled again once if the door stays shut), else
    /// the keys carried, then a lockpick; `None` once nothing more can be tried, the door given
    /// up on.
    fn open_door<C: From<Command>>(&mut self, w: &Observation) -> Option<Step<C>> {
        let mut d = self.door.clone()?;
        self.see_levers(w);
        let seen = w
            .field
            .as_ref()
            .and_then(|f| f.fixtures.iter().find(|x| x.id == d.door).cloned());
        let Some(door) = seen else {
            // Out of sight of the door (at a lever far from it): the walk on finds out whether it
            // opened, and comes back to the next lever if not.
            self.door = None;
            return None;
        };
        if door.kind == (FixtureKind::Door { open: true }) {
            self.door = None;
            self.note(format!("The {} is open.", d.name));
            self.door_opened();
            return None;
        }
        // The lever pulled did not open it: the next one seen, nearest the door first. Only a
        // lever by the door is pulled twice.
        let by_door = |id: u32| {
            self.levers_seen
                .get(&id)
                .is_some_and(|(p, _)| p.distance(&door.place) <= self.settings.reach)
        };
        if let Some(l) = d.lever {
            let done = d.pulls >= if d.plate || !by_door(l) { 1 } else { 2 };
            if done {
                self.levers_tried.entry(d.door).or_default().push(l);
                let next = (door.lever_only != Some(false))
                    .then(|| self.next_lever(d.door, &door.place))
                    .flatten();
                d.lever = next.map(|(id, _)| id);
                d.plate = next.is_some_and(|(_, plate)| plate);
                d.pulls = 0;
                self.door = Some(d.clone());
            }
        }
        if let Some(lever) = d.lever.filter(|_| d.pulls < if d.plate { 1 } else { 2 }) {
            if let Some(dw) = self.door.as_mut() {
                dw.pulls += 1;
            }
            let (sent, what) = if d.plate {
                (
                    Sent::Plate,
                    format!("stepping on the plate by the {}", d.name),
                )
            } else if !by_door(lever) {
                (
                    Sent::Lever,
                    format!("pulling a lever farther off for the {}", d.name),
                )
            } else if d.pulls == 0 {
                (Sent::Lever, format!("pulling the lever by the {}", d.name))
            } else {
                (
                    Sent::Lever,
                    format!("pulling the lever by the {} again", d.name),
                )
            };
            let words = format!("{}{}.", what[..1].to_uppercase(), &what[1..]);
            self.sent = Some(sent);
            self.say(words.clone(), false);
            // A plate is stepped on: walked onto.
            if d.plate {
                let at = w
                    .field
                    .as_ref()
                    .and_then(|f| f.fixtures.iter().find(|x| x.id == lever))
                    .map(|x| x.place)?;
                return Some(walk(at, 0.5, 5.0, &what));
            }
            return Some(Step::Act(Action::command(
                ActionKind::Use,
                Some(AutoDomain::Nav),
                C::from(Command::Use(lever)),
                what,
            )));
        }
        // An opened lock leaves the door shut: it is used.
        if d.unlocked {
            self.sent = Some(Sent::Door);
            self.say(format!("Opening the {}.", d.name), false);
            return Some(Step::Act(Action::command(
                ActionKind::Use,
                Some(AutoDomain::Nav),
                C::from(Command::Use(d.door)),
                format!("opening the {}", d.name),
            )));
        }
        let unlock = self.settings.unlock;
        if let Some(key) = keys(w)
            .into_iter()
            .filter(|_| unlock)
            .find(|k| !d.keys.contains(k))
            .filter(|_| d.keys.len() < KEY_TRIES)
        {
            if let Some(dw) = self.door.as_mut() {
                dw.keys.push(key);
            }
            self.sent = Some(Sent::Key);
            self.say(format!("Trying a key on the {}.", d.name), false);
            return Some(Step::Act(Action::command(
                ActionKind::Use,
                Some(AutoDomain::Nav),
                C::from(Command::UseOn {
                    item: key,
                    target: d.door,
                }),
                format!("trying a key on the {}", d.name),
            )));
        }
        let pick = lockpick(w).filter(|_| unlock);
        if d.picks < self.settings.picks {
            if let Some(pick) = pick {
                if let Some(dw) = self.door.as_mut() {
                    dw.picks += 1;
                }
                self.sent = Some(Sent::Pick);
                self.say(format!("Picking the lock of the {}.", d.name), false);
                return Some(Step::Act(Action::command(
                    ActionKind::Use,
                    Some(AutoDomain::Nav),
                    C::from(Command::UseOn {
                        item: pick,
                        target: d.door,
                    }),
                    format!("picking the lock of the {}", d.name),
                )));
            }
        }
        let pulled = self.levers_tried.get(&d.door).map_or(0, Vec::len);
        let why = if !unlock {
            "it stayed shut and Auto-Unlock Doors is off"
        } else if pick.is_some() {
            "its lock did not give"
        } else if pulled > 0 {
            "none of the nearby levers worked and you have no lockpick"
        } else if !d.keys.is_empty() {
            "no matching key or lockpick"
        } else {
            "no nearby lever or lockpick"
        };
        self.note(format!("The {} would not open: {why}.", d.name));
        self.shut.insert(d.door);
        self.at_shut_door = true;
        self.shut_door_at = Some(door.place);
        self.door = None;
        self.fails = self.settings.tries;
        None
    }

    /// A door step was answered: when the door is looked at again.
    fn door_answered(&mut self, sent: &Sent, answer: &Answer, now: Duration) {
        let done = matches!(answer, Answer::Done);
        let wait = match sent {
            // What a key or lockpick did shows at the next use of the door. A key that does not
            // fit is answered at once: the next is tried at once.
            Sent::Key | Sent::Pick => {
                let open = answer.code() == Some(crate::activity::ALREADY_UNLOCKED);
                if let Some(dw) = self.door.as_mut() {
                    dw.unlocked = done || open;
                }
                if done || open || *sent == Sent::Key {
                    Duration::ZERO
                } else {
                    DOOR_WAIT
                }
            }
            Sent::Door => {
                // One that gave way to a heal or a fight is used again after it.
                if let Some(dw) = self.door.as_mut() {
                    dw.unlocked = answer.gave_way();
                }
                if done {
                    DOOR_SWING
                } else {
                    Duration::ZERO
                }
            }
            _ => self.door_watch(sent),
        };
        self.door_wait = Some(now + wait);
    }

    /// How long after a door step was answered the door is looked at again.
    fn door_watch(&self, sent: &Sent) -> Duration {
        match sent {
            Sent::Plate => PLATE_WATCH,
            Sent::Lever if self.door.as_ref().is_some_and(|d| d.pulls >= 2) => LEVER_WATCH_AGAIN,
            Sent::Lever => LEVER_WATCH,
            _ => DOOR_WAIT,
        }
    }

    /// Before a recall point's cast: a caster taken up, then the magic stance, as a player
    /// casts; `None` once in it. With no caster to take up the route waits at the point, saying
    /// why once, until the recall's time runs out (RynthAi's `EnsureMagicReady`, tried every
    /// tick).
    fn ready_to_cast<C: From<Command>>(
        &mut self,
        w: &Observation,
        i: usize,
        now: Duration,
    ) -> Option<Step<C>> {
        let Some(c) = w.character.as_ref() else {
            return Some(Step::Working);
        };
        if c.stance == crate::character::Stance::Magic {
            return None;
        }
        if !c.items_ready {
            return Some(Step::Working);
        }
        let step = |what: &str, cmd: Command, kind: ActionKind| {
            Step::Act(Action::command(
                kind,
                Some(AutoDomain::Nav),
                C::from(cmd),
                what,
            ))
        };
        let next = if c.caster.is_some() {
            self.wands.reset();
            step(
                "switching to magic mode to recall",
                Command::Fight(true),
                ActionKind::Mode,
            )
        } else if let Some(caster) = self.wands.pick(&c.pack_casters, now) {
            self.wands.ask(caster);
            step(
                "holding a caster to recall",
                Command::Wield(caster),
                ActionKind::Use,
            )
        } else {
            self.cannot_cast_yet(
                i,
                if c.pack_casters.is_empty() {
                    "you need a wand, staff or orb to cast it"
                } else {
                    "you can't hold any wand, staff or orb you carry"
                },
            );
            return Some(Step::Working);
        };
        self.sent = Some(Sent::Ready);
        Some(next)
    }

    /// Go on to the route's next point, passing over the plain points after it already within
    /// reach (RynthAi's `Advance`); `false` at the end of a route walked once.
    fn advance(&mut self) -> bool {
        self.fails = 0;
        self.line_sent = None;
        self.door = None;
        self.at_jump = false;
        self.wands.reset();
        let Some(route) = self.route.clone() else {
            return false;
        };
        let i = self.next.unwrap_or(0);
        if !self.step_on(&route) {
            return false;
        }
        self.skip_in_reach(&route, i);
        true
    }

    /// One step along the route in the way it runs (RynthAi's `AdvanceOneIndex`); `false` at the
    /// end of a route walked once.
    fn step_on(&mut self, route: &Route) -> bool {
        let n = route.points.len();
        let i = self.next.unwrap_or(0);
        let next = match route.kind {
            RouteKind::Circular if i + 1 >= n => {
                self.laps += 1;
                self.note(format!("Finished a lap of {}.", route.name));
                0
            }
            RouteKind::Once if i + 1 >= n => {
                self.finished = true;
                self.note(format!("Came to the end of {}.", route.name));
                return false;
            }
            RouteKind::Linear if n < 2 => 0,
            RouteKind::Linear if !self.backward && i + 1 >= n => {
                self.backward = true;
                self.laps += 1;
                i - 1
            }
            RouteKind::Linear if self.backward && i == 0 => {
                self.backward = false;
                1
            }
            RouteKind::Linear if self.backward => i - 1,
            _ => i + 1,
        };
        self.next = Some(next);
        true
    }

    /// A pseudo-random number from 0 to 1, the same series each run.
    fn roll(&mut self) -> f32 {
        self.seed = self
            .seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let top = u16::try_from(self.seed >> 48).unwrap_or(0);
        f32::from(top) / 65_535.0
    }

    /// The next roaming place: inside four fifths of the radius, at least a step from `here`,
    /// and not near one a walk stopped short of lately. Its height is the character's: the
    /// ground's there is not known, and it is reached across the ground.
    fn roam_to(&mut self, centre: Place, here: &Place, now: Duration) -> Place {
        if let Some(p) = self.roam_square_to(centre, here, now) {
            return p;
        }
        // Inside a script's fence: round its middle.
        let (centre, r) = match self.fence {
            Some(f) => (f.middle(here.z), f.radius * 0.8),
            None => (centre, self.roam_radius() * 0.8),
        };
        let mut best = None;
        for _ in 0..48 {
            // A point of the square round the middle, kept only inside the circle.
            let (east, north) = (self.roll() * 2.0 - 1.0, self.roll() * 2.0 - 1.0);
            if east * east + north * north > 1.0 {
                continue;
            }
            let mut p = centre.offset(east * r, north * r);
            p.z = here.z;
            if self.roam_skipped(&p, now) {
                continue;
            }
            best = Some(p);
            if p.across(here) >= self.settings.roam_step.min(r) {
                break;
            }
        }
        best.unwrap_or(Place {
            z: here.z,
            ..centre
        })
    }

    /// The middle of the nearest square of the area, inside four fifths of the radius (and the
    /// fence), the character was not in within [`ROAM_REVISIT`]; with none such, the one it was
    /// in longest ago. As RynthAi's roam (`RoamSquaresToSee`), it covers the area rather than
    /// walking the same ground again. Squares a walk stopped short of, or whose way passes a spot
    /// a walk got stuck at, are passed over. `None` when no square's middle lies inside.
    fn roam_square_to(&self, centre: Place, here: &Place, now: Duration) -> Option<Place> {
        let r = self.roam_radius() * 0.8;
        let side = self.roam_side();
        // LINT-OK: at most a few dozen squares across.
        #[allow(clippy::cast_possible_truncation)]
        let n = (r / side).ceil().min(64.0) as i32;
        let mine = self.roam_square(here);
        // (due, seen at, metres, place): due first, then nearest; else the oldest.
        let mut best: Option<(bool, Duration, f32, Place)> = None;
        for i in -n..n {
            for j in -n..n {
                #[allow(clippy::cast_precision_loss)]
                // LINT-OK: small square counts.
                let (east, north) = ((i as f32 + 0.5) * side, (j as f32 + 0.5) * side);
                let mut p = centre.offset(east, north);
                p.z = here.z;
                if p.across(&centre) > r
                    || Some((i, j)) == mine
                    || p.across(here) <= self.settings.arrive + ENDED_SHORT
                    || self.roam_skipped(&p, now)
                    || self.fence.is_some_and(|f| !f.holds(&p))
                    || self.passes_snag(here, &p, now)
                {
                    continue;
                }
                let seen = self.roam_seen.get(&(i, j)).copied();
                let due = seen.is_none_or(|t| now.saturating_sub(t) >= ROAM_REVISIT);
                let at = seen.unwrap_or(Duration::ZERO);
                let d = p.across(here);
                let better = match best {
                    None => true,
                    Some((bd, bt, bm, _)) => match (due, bd) {
                        (true, false) => true,
                        (false, true) => false,
                        (true, true) => d < bm,
                        (false, false) => at < bt || (at == bt && d < bm),
                    },
                };
                if better {
                    best = Some((due, at, d, p));
                }
            }
        }
        best.map(|(_, _, _, p)| p)
    }

    /// How far from the middle roaming goes: the radius, or the hunt's range round the middle
    /// when the area is anywhere (as RynthAi's).
    fn roam_radius(&self) -> f32 {
        if self.area.anywhere() {
            self.settings.range
        } else {
            self.area.radius
        }
    }

    fn set_resume(&self, p: Place) {
        *self.resume.borrow_mut() = Some(p);
    }
}

/// A lockpick the character carries, when it can pick locks.
fn lockpick(w: &Observation) -> Option<u32> {
    let c = w.character.as_ref()?;
    if !c.skill(LOCKPICK_SKILL).trained {
        return None;
    }
    let inv = w.inventory.as_ref()?;
    inv.carried()
        .filter(|t| t.name.contains("Lockpick"))
        .map(|t| t.id)
        .next()
}

/// How far across the ground `here` is from the leg `a` to `b`, metres.
fn off_leg(here: &Place, a: &Place, b: &Place) -> f32 {
    let length = a.across(b);
    if length < 0.01 {
        return here.across(a);
    }
    let (from, to) = (here.across(a), here.across(b));
    // Where along the leg the foot of the perpendicular falls, from the triangle's sides.
    let along = (from * from - to * to + length * length) / (2.0 * length);
    if along <= 0.0 {
        from
    } else if along >= length {
        to
    } else {
        (from * from - along * along).max(0.0).sqrt()
    }
}

/// The keys the character carries, by name.
fn keys(w: &Observation) -> Vec<u32> {
    let Some(inv) = w.inventory.as_ref() else {
        return Vec::new();
    };
    inv.carried()
        .filter(|t| is_key(&t.name))
        .map(|t| t.id)
        .collect()
}

/// Whether something so named is a key a door may take.
#[must_use]
pub fn is_key(name: &str) -> bool {
    let n = name.to_lowercase();
    (n.ends_with(" key") || n == "key" || n.contains(" key ")) && !n.contains("keyring")
}

/// The join between two rooms a door at `door` stands in: of the joined rooms on its level, the
/// pair whose middles' line passes nearest it.
fn door_join(rooms: &Rooms, door: &Place) -> Option<(u32, u32)> {
    let (dx, dy, dz) = door.global();
    let mut best: Option<(f32, (u32, u32))> = None;
    for (a, room) in rooms.rooms.iter().enumerate() {
        let a = u32::try_from(a).ok()?;
        for &b in room.neighbours.iter().filter(|&&b| b > a) {
            let Some(other) = rooms.rooms.get(b as usize) else {
                continue;
            };
            let (ax, ay, az) = room.centre.global();
            let (bx, by, bz) = other.centre.global();
            if (az - dz).abs() > 4.0 && (bz - dz).abs() > 4.0 {
                continue;
            }
            let (ux, uy) = (bx - ax, by - ay);
            let len2 = (ux * ux + uy * uy).max(1e-6);
            let t = (((dx - ax) * ux + (dy - ay) * uy) / len2).clamp(0.0, 1.0);
            let off = ((ax + ux * t - dx).powi(2) + (ay + uy * t - dy).powi(2)).sqrt();
            if best.is_none_or(|(d, _)| off < d) {
                best = Some((off, (a, b)));
            }
        }
    }
    best.filter(|(d, _)| *d < 15.0).map(|(_, j)| j)
}

/// Walks to one route point that failed from one place.
#[derive(Debug, Clone, Copy)]
struct KeptAt {
    point: usize,
    from: Option<Place>,
    tries: u32,
    /// The next is made from then on.
    until: Duration,
}

/// Which room of `join` a character at `here` stands on the side of, at the shut door between
/// them. The doorway belongs to one of the two, so its cell alone puts the character in that one
/// from either side.
fn door_side(rooms: &Rooms, join: (u32, u32), door: &Place, here: &Place) -> Option<u32> {
    let (ax, ay, _) = rooms.rooms.get(join.0 as usize)?.centre.global();
    let (bx, by, _) = rooms.rooms.get(join.1 as usize)?.centre.global();
    let ((dx, dy, _), (hx, hy, _)) = (door.global(), here.global());
    let past = (hx - dx) * (bx - ax) + (hy - dy) * (by - ay);
    Some(if past > 0.0 { join.1 } else { join.0 })
}

/// Whether `p` is within the room kept round a portal in `portals`.
fn at_portal(portals: &[Place], p: &Place) -> bool {
    portals
        .iter()
        .any(|x| (x.global().2 - p.global().2).abs() < 3.0 && x.across(p) <= PORTAL_KEEP)
}

/// Whether the way from `here` to `to` passes within `room` metres of one of `spots` that `to`
/// is not at.
fn passes_by(here: &Place, to: &Place, spots: &[Place], room: f32) -> bool {
    let (hx, hy, hz) = here.global();
    let (tx, ty, _) = to.global();
    let (dx, dy) = (tx - hx, ty - hy);
    let len2 = (dx * dx + dy * dy).max(1e-6);
    spots.iter().any(|s| {
        let (sx, sy, sz) = s.global();
        let t = (((sx - hx) * dx + (sy - hy) * dy) / len2).clamp(0.0, 1.0);
        let off = ((hx + dx * t - sx).powi(2) + (hy + dy * t - sy).powi(2)).sqrt();
        (sz - hz).abs() < 3.0 && s.across(to) > room && off < room
    })
}

/// Whether `p` counts as reached from `here`: nearer than `within` across the ground (RynthAi's
/// arrival is `dist < reach`), and on its level.
fn reached(p: &Place, here: Option<&Place>, within: f32) -> bool {
    here.is_some_and(|h| h.across(p) < within && (h.z - p.z).abs() <= 3.0)
}

fn spoken(d: Duration) -> String {
    match d.as_secs() / 60 {
        0 => "under a minute".to_owned(),
        1 => "a minute".to_owned(),
        n => format!("{n} minutes"),
    }
}

impl<C: From<Command>> Activity<C> for RouteHunt {
    fn log_cat(&self) -> LogCat {
        LogCat::Navigation
    }

    fn id(&self) -> &str {
        "hunt-route"
    }

    fn name(&self) -> &str {
        "Hunting a route"
    }

    /// Ahead of combat and looting while Boost Nav Priority is on; buffs and heals still run.
    fn priority(&self) -> Priority {
        if self.s.borrow().settings.boost_nav {
            Priority::Buffs
        } else {
            Priority::Travel
        }
    }

    fn class(&self) -> Priority {
        Priority::Travel
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::CombatRoute)
    }

    /// Follow leads the character while it has someone to follow, as RynthAi's does.
    fn yields_to(&self) -> Option<BotFeature> {
        Some(BotFeature::Follow)
    }

    /// None: a route's walk gets itself unstuck as RynthAi's navigation does, and the watchdog
    /// leaves it alone.
    fn signals(&self) -> &[Signal] {
        &[]
    }

    fn gives_way(&self) -> bool {
        true
    }

    /// A walk stops for a listed object come within reach (Use When Passing), and that object's
    /// use stops when it leaves the world.
    fn lets_go(&mut self, view: &View<'_>) -> bool {
        let mut s = self.s.borrow_mut();
        match s.sent {
            Some(Sent::Walk | Sent::Leg(_)) => s.passing_look(view.world, view.now),
            Some(Sent::Passing) => s.passing_left(view.world),
            None => s.walk_left(),
            _ => false,
        }
    }

    fn set_live(&mut self, live: bool) {
        let mut s = self.s.borrow_mut();
        s.route_live = live;
        // Called each tick before `observe`, which comes only while Hunting a route is on.
        s.route_was_on = std::mem::take(&mut s.route_on_now);
    }

    fn observe(&mut self, view: &View<'_>) {
        let mut s = self.s.borrow_mut();
        s.see_levers(view.world);
        // Off at the last tick and on at this one: turned on afresh, as RynthAi's macro start.
        if !std::mem::replace(&mut s.route_on_now, true) && !s.route_was_on {
            s.route_afresh(view.world.position, view.now);
        }
        // A start chosen while the route was on is no start of a turn-on to come.
        s.keep_start = false;
        s.watch_teleport(view.world, view.now);
        s.see_points(view.world, view.now);
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let mut s = self.s.borrow_mut();
        s.area_speaks = false;
        let Some(route) = s.route.clone() else {
            s.say(
                "No route is chosen. Open one in the Navigation window.",
                true,
            );
            return None;
        };
        if s.finished || route.points.is_empty() {
            return None;
        }
        if let Some(Waypoint::Follow { name, .. }) = route.points.first() {
            return Some(Want::because(format!("Following {name}.")));
        }
        let i = match s.next {
            Some(i) => i,
            None => s.begin_route(&route, view.world.position.as_ref()),
        };
        Some(Want::because(format!(
            "Point {} of {} on {}.",
            i + 1,
            route.points.len(),
            route.name
        )))
    }

    fn next(&mut self, view: &View<'_>, _budget: &mut Budget<'_>) -> Step<C> {
        let now = view.now;
        let w = view.world;
        let mut s = self.s.borrow_mut();
        s.area_speaks = false;
        if s.door.is_some() {
            if s.door_wait.is_some_and(|t| now < t) {
                return Step::Working;
            }
            s.door_wait = None;
            if let Some(step) = s.open_door(w) {
                return step;
            }
        }
        let Some(route) = s.route.clone() else {
            return Step::Done("no route".into());
        };
        if route.kind == RouteKind::Follow {
            return s.follow(&route, w, now);
        }
        // A listed object being used as the route passes it, or one come within reach.
        if let Some(step) = s.passing_use(w, now) {
            return step;
        }
        if s.passing_look(w, now) {
            if let Some(step) = s.passing_use(w, now) {
                return step;
            }
        }
        // A teleport's stand, the way back after a pause, and the walks waited for.
        if let Some(step) = s.route_turn(w, now) {
            return step;
        }
        let i = s.next.unwrap_or(0);
        let n = route.points.len();
        let Some(point) = route.points.get(i).cloned() else {
            // Off the route's end (RynthAi's `HandleRouteEnd`): a loop starts over, a linear
            // route turns back at the end it fell off, one walked once is finished.
            match route.kind {
                RouteKind::Linear if n > 0 => {
                    s.next = Some(n - 1);
                    s.backward = true;
                }
                RouteKind::Once => {
                    s.finished = true;
                    return Step::Done("came to the route's end".into());
                }
                _ => s.next = Some(0),
            }
            return Step::Working;
        };
        // RynthAi never passes a point it walks to over: the walk gets itself unstuck for as long
        // as it takes, and a dungeon patrol hears when its detours are used up.
        if matches!(
            point,
            Waypoint::Walk(_)
                | Waypoint::Doorway(_)
                | Waypoint::Jump { .. }
                | Waypoint::Vendor { .. }
                | Waypoint::Npc { .. }
        ) {
            if std::mem::take(&mut s.fails) > 0 {
                s.kept_trying(i, n, w.position, now);
            }
            if s.kept_at
                .as_ref()
                .is_some_and(|k| k.point == i && now < k.until)
            {
                return Step::Working;
            }
        }
        if s.fails >= s.settings.tries {
            // A portal or recall that did not take leaves the points after it somewhere else.
            let teleport = matches!(
                point,
                Waypoint::Portal { .. } | Waypoint::Recall { .. } | Waypoint::UseItem { .. }
            );
            if teleport && s.next_walk_far(w.position) {
                s.stop_route(format!(
                    "Point {} of {} did not take you anywhere and the route goes on far from here, so it stopped.",
                    i + 1,
                    n
                ));
                return Step::Done("the route stopped at a portal or recall".into());
            }
            s.note(format!(
                "Point {} of {} could not be reached, so the route goes on without it.",
                i + 1,
                n
            ));
            if matches!(point, Waypoint::Walk(_) | Waypoint::Doorway(_)) {
                let why = s.last_fail.take().unwrap_or_default();
                // Only the last few wait for a client that asks.
                if s.given_up.len() >= 8 {
                    s.given_up.remove(0);
                }
                s.given_up.push((i, why));
            }
            if !s.advance() {
                return Step::Done("came to the route's end".into());
            }
            return Step::Working;
        }
        if let Some(until) = s.until {
            if now < until {
                return Step::Working;
            }
            s.until = None;
            if !s.advance() {
                return Step::Done("came to the route's end".into());
            }
            return Step::Working;
        }
        let here = w.position;
        let tight = matches!(point, Waypoint::Doorway(_));
        if !matches!(
            point,
            Waypoint::Portal { .. } | Waypoint::Recall { .. } | Waypoint::UseItem { .. }
        ) {
            s.on_other_point(&route, i);
        }
        let vendor_point = matches!(point, Waypoint::Vendor { .. });
        match point {
            Waypoint::Walk(p) | Waypoint::Doorway(p) => {
                // A doorway point is reached within a metre at most (RynthAi's `Tight`).
                let arrive = if tight {
                    s.settings.arrive.min(1.0)
                } else {
                    s.settings.arrive
                };
                if let Some(step) = s.area_hold(&route, i, &p, w, now) {
                    return step;
                }
                let camp = s.settings.arrive;
                if let Some(step) = s.camp_hold(&route, here, &p, camp) {
                    return step;
                }
                if reached(&p, here.as_ref(), arrive) {
                    s.set_resume(p);
                    if !s.advance() {
                        return Step::Done("came to the route's end".into());
                    }
                    return Step::Working;
                }
                if let Some(step) = s.open_ahead(w, here, &p) {
                    return step;
                }
                let metres = here.map_or(30.0, |h| h.distance(&p));
                s.say(
                    format!("Walking to point {} of {n} on {}.", i + 1, route.name),
                    false,
                );
                let (within, after) = (arrive, s.point_after());
                s.walk_leg(
                    here,
                    p,
                    after,
                    within,
                    tight,
                    metres,
                    &format!("walking to point {} of {n}", i + 1),
                )
            }
            Waypoint::Pause(d) => {
                // The deadline runs on through a fight at the point (RynthAi's `HandlePause`).
                s.until = Some(now + d);
                s.say(
                    format!("Waiting {} seconds at point {}.", d.as_secs(), i + 1),
                    false,
                );
                Step::Working
            }
            // No walk first: the use walks the character over (RynthAi's dispatch).
            Waypoint::Portal { .. } | Waypoint::Recall { .. } | Waypoint::UseItem { .. } => {
                s.portal_or_recall(&route, i, w, now)
            }
            Waypoint::Chat(line) => {
                // Every line as if typed (RynthAi's `ChatSubmit`): a bot's command is carried out,
                // another extension's or the game's runs, and anything else is said.
                if line.trim().is_empty() || s.line_sent == Some(i) {
                    return s.advanced();
                }
                s.line_sent = Some(i);
                s.sent = Some(Sent::Point);
                s.say(format!("Doing point {}'s line.", i + 1), false);
                Step::Act(Action::command(
                    ActionKind::Use,
                    Some(AutoDomain::Nav),
                    C::from(Command::BotLine(line.clone())),
                    format!("doing point {}'s line", i + 1),
                ))
            }
            Waypoint::Jump {
                at,
                heading,
                hold,
                walk: walking,
            } => {
                let within = s.settings.arrive.min(JUMP_REACH);
                let there = s.at_jump;
                if let Some(p) = at.filter(|p| !there && !reached(p, here.as_ref(), within)) {
                    if let Some(step) = s.area_hold(&route, i, &p, w, now) {
                        return step;
                    }
                    if let Some(step) = s.open_ahead(w, here, &p) {
                        return step;
                    }
                    let metres = here.map_or(30.0, |h| h.distance(&p));
                    s.say(format!("Walking to the jump at point {}.", i + 1), false);
                    return s.walk_leg(
                        here,
                        p,
                        None,
                        within,
                        true,
                        metres,
                        &format!("walking to the jump at point {}", i + 1),
                    );
                }
                s.sent = Some(Sent::Point);
                s.say(format!("Jumping at point {}.", i + 1), false);
                Step::Act(Action::command(
                    ActionKind::Move,
                    Some(AutoDomain::Nav),
                    C::from(Command::Jump {
                        heading: Some(heading),
                        hold,
                        walk: walking,
                    }),
                    format!("jumping at point {}", i + 1),
                ))
            }
            Waypoint::Vendor { at, name, .. } | Waypoint::Npc { at, name } => {
                if s.visiting(&route, i) {
                    // A person's step keeps where they stand, to tell same-named people apart.
                    let spot = matches!(&route.points[i], Waypoint::Npc { .. }).then_some(at);
                    return s.visit(i, &name, spot, w, now);
                }
                if let Some(step) = s.area_hold(&route, i, &at, w, now) {
                    return step;
                }
                // On the land its height isn't looked at: a step saved with another's is reached.
                let within = s.settings.arrive + 2.0;
                let on_land =
                    here.is_some_and(|h| !h.indoors() && !at.indoors() && h.across(&at) < within);
                if !on_land && !reached(&at, here.as_ref(), within) {
                    let metres = here.map_or(30.0, |h| h.distance(&at));
                    s.sent = Some(Sent::Walk);
                    s.walk_goal = None;
                    s.say(format!("Walking to {name}."), false);
                    return walk(at, s.settings.arrive, metres, &format!("walking to {name}"));
                }
                if s.begin_visit(&route, i, vendor_point, &name, now) {
                    return Step::Working;
                }
                s.advanced()
            }
            // A character to follow is the whole of a follow route: in any other it is passed over.
            Waypoint::Follow { name, .. } => {
                s.note(format!(
                    "Point {} follows {name}, which only a follow route does, so it was passed over.",
                    i + 1
                ));
                if !s.advance() {
                    return Step::Done("came to the route's end".into());
                }
                Step::Working
            }
            Waypoint::Other { what, .. } => {
                s.note(format!(
                    "Point {} is a {what} point, which Hunting a route passes over.",
                    i + 1
                ));
                if !s.advance() {
                    return Step::Done("came to the route's end".into());
                }
                Step::Working
            }
        }
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let mut s = self.s.borrow_mut();
        s.area_speaks = false;
        let sent = s.sent.take();
        s.here = view.world.position;
        match (sent, answer) {
            (Some(Sent::Passing), a) => {
                s.passing_answered(a);
                After::More
            }
            // A walk stopped for a listed object to use: no try toward passing the point over.
            (Some(Sent::Walk | Sent::Leg(_)), Answer::Failed(why))
                if why == LET_GO && s.passing.using().is_some() =>
            {
                After::More
            }
            (_, Answer::Refused(why)) => {
                s.line_sent = None;
                s.say(format!("Held: {why}"), true);
                After::Failed(why.clone())
            }
            // The walk of a route since changed.
            (None, _) if s.left_walk.take().is_some() => After::More,
            (None, Answer::Failed(why)) if why == LET_GO => After::More,
            // The walk back to the route in sight: given way to a fight, looked at again after;
            // ended anywhere else, the route goes on as before.
            (Some(Sent::InSight), Answer::Failed(why)) if why == GAVE_WAY => {
                s.gave_way_at = s.gave_way_at.or(view.world.position);
                After::More
            }
            (Some(Sent::InSight), Answer::Done) => After::More,
            (Some(Sent::Follow), Answer::Failed(why)) => {
                s.follow_lost(why, view.now);
                After::More
            }
            (Some(Sent::Follow), _) => After::More,
            (Some(Sent::InSight), _) => {
                s.in_sight_failed();
                After::More
            }
            // Stopped short of the point: a try toward passing it over, not the same walk again.
            (Some(Sent::Walk), Answer::Done) => {
                if s.ended_short(view.world) {
                    s.walk_failed("ended short", view.world);
                }
                After::More
            }
            // The steering says when a leg's point is reached. A walk round to it may still stop
            // as near as it could get.
            // A jump is made only from its own point.
            (Some(Sent::Leg(to)), Answer::Done) => {
                // A point on another level is not reached from under or over it (`OtherLevel`).
                let other = view.world.position.is_some_and(|h| other_level(&h, &to));
                let there = if s.leg_to_walk_point(to) {
                    let mut near = s.settings.arrive * s.settings.steering.sweep.max(1.0);
                    // The patrol's own walk point the host passed as blocked (`PatrolBlockedYd`).
                    if s.keep_point {
                        near = near.max(PATROL_BLOCKED);
                    }
                    !other
                        && view.world.position.is_some_and(|h| {
                            h.across(&to) <= near.max(s.settings.arrive + ENDED_SHORT)
                        })
                } else {
                    let within = s.walk_goal.map_or(JUMP_REACH, |(_, within)| within);
                    reached(&to, view.world.position.as_ref(), within)
                };
                // A detour back to the route rejoined it at the point after (RynthAi's
                // `PickRejoinIndex`): this one is passed, and the next leg is there at once.
                let rejoined = s.leg_to_walk_point(to)
                    && s.point_after().is_some_and(|(n, _)| {
                        let near = s.settings.arrive.max(1.0) + ENDED_SHORT;
                        view.world
                            .position
                            .is_some_and(|h| h.across(&n) <= near && !other_level(&h, &n))
                    });
                if there || rejoined {
                    s.walk_goal = None;
                    s.reached_leg(to);
                } else if other {
                    // Ended under or over its point: not the same walk again as if it got there.
                    s.walk_goal = None;
                    s.walk_failed("ended on another level", view.world);
                } else if s.ended_short(view.world) {
                    s.walk_failed("ended short", view.world);
                }
                After::More
            }
            (Some(Sent::Walk | Sent::Leg(_)), Answer::Failed(why)) if why == GAVE_WAY => {
                s.gave_way_at = s.gave_way_at.or(view.world.position);
                After::More
            }
            (Some(Sent::Walk | Sent::Leg(_)), Answer::Failed(why)) => {
                s.walk_failed(why, view.world);
                After::More
            }
            (Some(Sent::Walk | Sent::Leg(_)), Answer::TimedOut) => {
                s.walk_failed("timeout", view.world);
                After::More
            }
            // A point's step done: on to the next point.
            (Some(Sent::Point), Answer::Done) => {
                s.until = Some(view.now);
                After::More
            }
            // A portal's use, a recall's cast and a person's or vendor's use are tried again by
            // their point, never counted as failed tries.
            (Some(sent @ (Sent::Portal | Sent::StepBack | Sent::Recall | Sent::Item)), a) => {
                s.teleport_answered(&sent, a, view.now);
                After::More
            }
            (Some(Sent::Visit), a) => {
                s.visit_answered(a, view.now);
                After::More
            }
            (Some(Sent::Ready), a) => {
                s.wands.answered(a, view.now);
                After::More
            }
            (Some(Sent::Grace | Sent::Settle), _) => After::More,
            (Some(sent @ (Sent::Lever | Sent::Plate | Sent::Key | Sent::Pick | Sent::Door)), a) => {
                s.door_answered(&sent, a, view.now);
                After::More
            }
            (_, Answer::Failed(_) | Answer::TimedOut) => {
                s.fails += 1;
                After::More
            }
            _ => After::More,
        }
    }

    /// The route gave way or was stopped. A pause's deadline runs on, as RynthAi's `Stop` keeps
    /// it; a recall cast or a portal used is remembered for the way back, and a person or vendor
    /// visit and a teleport already seen are kept.
    fn reset(&mut self) {
        let mut s = self.s.borrow_mut();
        s.sent = None;
        s.pts.stopped();
        s.seen_at = None;
    }

    fn take_notes(&mut self) -> Vec<String> {
        take_notes(&self.s, false)
    }

    fn report(&self) -> Report {
        let s = self.s.borrow();
        let settings = s
            .route
            .as_ref()
            .map(|r| format!("{}: {} points, {}.", r.name, r.points.len(), r.kind.word()));
        Report {
            settings,
            doing: s.route_live.then(|| s.doing.clone()).flatten(),
            warning: s.warning,
            notes: s.last_notes(false),
            ..Report::default()
        }
    }
}

fn take_notes(s: &Shared, area: bool) -> Vec<String> {
    let mut s = s.borrow_mut();
    let fresh: Vec<(bool, String)> = s
        .notes
        .iter()
        .filter(|n| n.0 == area && !s.shown.contains(n))
        .cloned()
        .collect();
    s.shown.extend(fresh.iter().cloned());
    if s.shown.len() > 200 {
        s.shown.drain(..100);
    }
    fresh.into_iter().map(|(_, n)| n).collect()
}

impl AreaHunt {
    /// The round's next room: the first in its order not visited since the round began.
    fn next_room(p: &Patrol) -> Option<u32> {
        p.order.iter().copied().find(|&r| {
            p.visits
                .get(r as usize)
                .copied()
                .flatten()
                .is_none_or(|t| t < p.round_from)
        })
    }

    /// Begin a round from room `at`: lay its rooms out, and pass over those seen within the
    /// revisit time, unless every room was.
    fn begin_round(s: &mut State, rooms: &Rooms, at: u32, now: Duration) {
        // Each round tries every way again: a door may have opened, or another way round it.
        s.patrol.closed.clear();
        s.patrol.cut_off.clear();
        s.patrol.given_up.clear();
        s.patrol.left_out = rooms.left_out(
            s.settings.coverage,
            s.settings.dead_ends,
            s.settings.look_in,
        );
        Self::lay_out(s, rooms, at);
        // The rooms seen within the revisit time are passed over, unless every room this round
        // can reach was.
        let revisit = if s.settings.patrol {
            Duration::ZERO
        } else {
            s.settings.revisit
        };
        let recent = |r: &u32| {
            s.patrol
                .visits
                .get(*r as usize)
                .copied()
                .flatten()
                .is_some_and(|t| now.saturating_sub(t) < revisit)
        };
        let every = s.patrol.order.iter().all(recent);
        s.patrol.round_from = if every || s.patrol.rounds == 0 {
            now
        } else {
            now.saturating_sub(revisit)
        };
        s.patrol.began = now;
        s.patrol.swept.clear();
        s.patrol.sweeping = None;
        s.patrol.homeward = false;
        s.patrol.round_at = at;
        s.patrol.moved = false;
    }

    /// Lay the round's rooms out from room `at`, round the ways closed.
    fn lay_out(s: &mut State, rooms: &Rooms, at: u32) {
        s.patrol.order = rooms.tour_but(
            at,
            &s.patrol.closed,
            s.settings.coverage,
            s.settings.sight,
            &s.patrol.left_out,
        );
    }

    /// The rooms given up on, this round or in the revisit time before it, which count as
    /// visited so as not to be tried again.
    fn given_up(p: &Patrol) -> usize {
        let counted = |r: &&u32| {
            let at = p.visits.get(**r as usize).copied().flatten();
            !p.left_out.contains(r) && at.is_some_and(|t| t >= p.round_from)
        };
        p.unreached.iter().filter(counted).count()
    }

    /// The rooms of this round not visited since it began.
    fn unvisited(p: &Patrol) -> usize {
        p.visits
            .iter()
            .zip(0_u32..)
            .filter(|(v, r)| !p.left_out.contains(r) && v.is_none_or(|t| t < p.round_from))
            .count()
    }

    /// The join the door given up on stands in is closed for the rest of the round, and the rooms
    /// it alone leads to are cut off. The room the character stands on the side of; `to` is the
    /// room the walk went to.
    fn close_door(
        s: &mut State,
        rooms: &Rooms,
        at: u32,
        to: Option<u32>,
        here: Option<Place>,
    ) -> Option<u32> {
        let door = s.shut_door_at.take()?;
        let join = door_join(rooms, &door)?;
        let fresh = s.patrol.closed.insert(join);
        if fresh {
            s.note(format!(
                "A door that won't open stands between rooms {} and {}, so the patrol goes round it this round.",
                join.0 + 1,
                join.1 + 1
            ));
        }
        let side = here
            .filter(|_| at == join.0 || at == join.1)
            .and_then(|h| door_side(rooms, join, &door, &h))
            .unwrap_or(at);
        // It stopped a walk to a room taken to be on this side: the character is on the other.
        let cut = to.is_some_and(|t| s.patrol.cut_off.contains(&t));
        let side = match (fresh, s.patrol.door_side) {
            (false, Some((j, was))) if j == join && cut => was,
            (false, Some((j, was))) if j == join => join.0 + join.1 - was,
            _ => side,
        };
        if side == join.0 || side == join.1 {
            s.patrol.door_side = Some((join, side));
        }
        let hops = rooms.hops_open(side, &s.patrol.closed);
        s.patrol.cut_off = hops
            .iter()
            .zip(0_u32..)
            .filter(|(h, _)| **h == u32::MAX)
            .map(|(_, r)| r)
            .collect();
        Some(side)
    }

    /// A walk to `target` from room `at` was given up: the join from `at` on the way there is
    /// closed for the rest of the round, so the rooms only it leads to are passed over too, and
    /// the round is laid out again round it.
    fn close_way(s: &mut State, rooms: &Rooms, at: u32, target: u32, here: Option<Place>) {
        // At a door that won't open: the join the door stands in, kept closed round after round.
        if std::mem::take(&mut s.at_shut_door) {
            if let Some(side) = Self::close_door(s, rooms, at, Some(target), here) {
                Self::lay_out(s, rooms, side);
                return;
            }
        }
        let to_target = rooms.hops_open(target, &s.patrol.closed);
        let next = rooms.rooms.get(at as usize).and_then(|r| {
            r.neighbours
                .iter()
                .copied()
                .filter(|&q| !s.patrol.closed.contains(&(q.min(at), q.max(at))))
                .filter(|&q| to_target.get(q as usize).is_some_and(|&h| h != u32::MAX))
                .min_by_key(|&q| (to_target[q as usize], q))
        });
        if let Some(q) = next {
            s.patrol.closed.insert((q.min(at), q.max(at)));
            s.note(format!(
                "The way from room {} to room {} is blocked, so the patrol goes round it.",
                at + 1,
                q + 1
            ));
        }
        Self::lay_out(s, rooms, at);
    }

    /// At a round's end, a walk to the nearest monster still known in the dungeon and not yet
    /// walked to, for Auto-Combat to fight; `None` once there is none. Those in rooms behind a
    /// door given up on are left out.
    fn sweep<C: From<Command>>(s: &mut State, view: &View<'_>) -> Option<Step<C>> {
        let w = view.world;
        let here = w.position?;
        let f = w.field.as_ref()?;
        if let Some(id) = s.patrol.sweeping.take() {
            let left = f
                .monster(id)
                .and_then(|m| Some((m.place?, walked_to(m, SWEEP_NEAR))));
            if s.fails > 0 || left.is_none_or(|(p, near)| p.distance(&here) <= near) {
                s.patrol.swept.insert(id);
                s.fails = 0;
            } else {
                s.patrol.sweeping = Some(id);
            }
        }
        let dungeon = here.cell >> 16;
        let m = match s.patrol.sweeping.and_then(|id| f.monster(id)) {
            Some(m) => m,
            None => f
                .monsters
                .iter()
                .filter(|m| !s.patrol.swept.contains(&m.id) && m.health != Some(0.0))
                .filter(|m| {
                    m.place.is_some_and(|p| {
                        p.cell >> 16 == dungeon && p.distance(&here) > walked_to(m, SWEEP_NEAR)
                    })
                })
                .filter(|m| {
                    let room = m.place.and_then(|p| s.patrol.rooms.as_ref()?.room_at(&p));
                    room.is_none_or(|r| !s.patrol.cut_off.contains(&r))
                })
                .min_by(|a, b| a.distance.total_cmp(&b.distance))?,
        };
        let place = m.place?;
        s.patrol.sweeping = Some(m.id);
        s.sent = Some(Sent::Walk);
        let line = format!("Walking to the {} left in the dungeon.", m.name);
        s.note(line.clone());
        s.say(line, false);
        let within = walked_to(m, SWEEP_NEAR);
        Some(s.walk_to(
            place,
            within,
            here.distance(&place),
            &format!("walking to the {} left in the dungeon", m.name),
        ))
    }

    fn patrol<C: From<Command>>(s: &mut State, view: &View<'_>) -> Step<C> {
        let now = view.now;
        let w = view.world;
        let here = w.position;
        let dungeon = here.map_or(0, |h| u16::try_from(h.cell >> 16).unwrap_or(0));
        s.see_rooms(w, now);
        if s.patrol.rooms.as_ref().is_none_or(|r| r.dungeon != dungeon) {
            match s.known_rooms.get(&dungeon).cloned() {
                Some(r) => {
                    let home = here.and_then(|h| r.room_at(&h)).unwrap_or(r.start);
                    s.note(format!(
                        "This dungeon has {} rooms to patrol.",
                        r.rooms.len()
                    ));
                    s.patrol = Patrol {
                        visits: vec![None; r.rooms.len()],
                        rooms: Some(Arc::clone(&r)),
                        home: Some(home),
                        at: Some(home),
                        ..Patrol::default()
                    };
                    if let Some(v) = s.patrol.visits.get_mut(home as usize) {
                        *v = Some(now);
                    }
                    Self::begin_round(s, &r, home, now);
                }
                // The client looks for them in the background (see_rooms).
                None => return Step::Working,
            }
        }
        let Some(rooms) = s.patrol.rooms.clone() else {
            return Step::Working;
        };
        s.see_portals(w, dungeon);
        s.new_portal = false;
        if let Some(until) = s.until {
            if now < until {
                return Step::Working;
            }
            s.until = None;
        }
        let home = s.patrol.home.unwrap_or(rooms.start);
        // The room the character stands in counts as visited, walked through or not.
        let standing = here.and_then(|h| rooms.room_near(&h));
        if let Some(r) = standing {
            if let Some(v) = s.patrol.visits.get_mut(r as usize) {
                *v = Some(now);
            }
            s.patrol.unreached.remove(&r);
            s.patrol.at = Some(r);
            s.patrol.moved |= r != s.patrol.round_at;
        }
        let at = standing.or(s.patrol.at).unwrap_or(home);
        // A door given up on stands open now (opened by someone, or by its lever at last).
        let opened: Vec<u32> = w.field.as_ref().map_or_else(Vec::new, |f| {
            f.fixtures
                .iter()
                .filter(|x| x.kind == FixtureKind::Door { open: true } && s.shut.contains(&x.id))
                .map(|x| x.id)
                .collect()
        });
        for d in opened {
            s.shut.remove(&d);
            s.note(
                "A door that would not open stands open now, so the rooms behind it are walked to.",
            );
            s.door_opened();
        }
        if std::mem::take(&mut s.patrol.relay) {
            Self::lay_out(s, &rooms, at);
        }
        // A room given up on is passed over this round, with what only its way leads to.
        if s.fails >= s.settings.tries {
            // A walk through several rooms that got to the first fails on the way to a later
            // one: that one is given up on.
            let reached_first = s.patrol.target.is_some_and(|t| {
                s.patrol
                    .visits
                    .get(t as usize)
                    .copied()
                    .flatten()
                    .is_some_and(|v| v >= s.patrol.round_from)
            });
            if reached_first {
                s.patrol.target = Self::next_room(&s.patrol);
            }
            if let Some(t) = s.patrol.target.take() {
                s.note(format!(
                    "Room {} could not be reached, so the patrol goes on without it.",
                    t + 1
                ));
                if let Some(v) = s.patrol.visits.get_mut(t as usize) {
                    *v = Some(now);
                }
                s.patrol.unreached.insert(t);
                s.patrol.given_up.push(t);
                Self::close_way(s, &rooms, at, t, here);
            } else if let Some(id) = s.patrol.sweeping.take() {
                // The walk to a monster left ended at a door given up on: it is not made again.
                s.patrol.swept.insert(id);
                if std::mem::take(&mut s.at_shut_door) {
                    let to = w.field.as_ref().and_then(|f| f.monster(id)?.place);
                    let to = to.and_then(|p| rooms.room_at(&p));
                    Self::close_door(s, &rooms, at, to, here);
                }
                s.shut_door_at = None;
            }
            s.fails = 0;
            s.door = None;
        }
        let target = match s.patrol.target.filter(|&t| {
            s.patrol.homeward
                || s.patrol
                    .visits
                    .get(t as usize)
                    .copied()
                    .flatten()
                    .is_none_or(|v| v < s.patrol.round_from)
        }) {
            Some(t) => t,
            None => match Self::next_room(&s.patrol).filter(|_| !s.patrol.homeward) {
                Some(t) => {
                    s.patrol.target = Some(t);
                    t
                }
                None => {
                    s.patrol.target = None;
                    if let Some(step) = Self::sweep(s, view) {
                        return step;
                    }
                    let explore = s.settings.coverage == Coverage::Explore;
                    if !explore && !s.patrol.homeward && at != home {
                        s.patrol.homeward = true;
                        s.patrol.target = Some(home);
                        home
                    } else {
                        return Self::round_done(s, &rooms, at, now);
                    }
                }
            },
        };
        let Some(room) = rooms.rooms.get(target as usize) else {
            s.patrol.target = None;
            return Step::Working;
        };
        // A room whose middle is at a portal is not walked to.
        if at_portal(&s.patrol.portals, &room.centre) {
            if let Some(v) = s.patrol.visits.get_mut(target as usize) {
                *v = Some(now);
            }
            s.patrol.target = None;
            if s.patrol.homeward {
                return Self::round_done(s, &rooms, at, now);
            }
            return Step::Working;
        }
        let room_reach = s.settings.arrive.max(ROOM_REACH);
        if reached(&room.centre, here.as_ref(), room_reach) || (at == target && s.fails > 0) {
            if let Some(v) = s.patrol.visits.get_mut(target as usize) {
                *v = Some(now);
            }
            s.patrol.unreached.remove(&target);
            s.set_resume(room.centre);
            s.patrol.target = None;
            s.patrol.at = Some(target);
            s.fails = 0;
            if s.patrol.homeward {
                return Self::round_done(s, &rooms, target, now);
            }
            return Step::Working;
        }
        if let Some(step) = s.open_ahead(w, here, &room.centre) {
            return step;
        }
        let metres = here.map_or(30.0, |h| h.distance(&room.centre));
        s.sent = Some(Sent::Walk);
        let words = if s.patrol.homeward {
            "Walking back to where the patrol began.".to_owned()
        } else {
            format!("Walking to room {} of {}.", target + 1, rooms.rooms.len())
        };
        s.say(words, false);
        let within = room_reach;
        // The rooms after it in the round's order, walked through on the same walk.
        let due = |r: u32| {
            s.patrol
                .visits
                .get(r as usize)
                .copied()
                .flatten()
                .is_none_or(|v| v < s.patrol.round_from)
        };
        let rest: Vec<Place> = if s.patrol.homeward {
            Vec::new()
        } else {
            s.patrol
                .order
                .iter()
                .skip_while(|&&r| r != target)
                .skip(1)
                .copied()
                .filter(|&r| due(r))
                .take(THROUGH_ROOMS - 1)
                .filter_map(|r| rooms.rooms.get(r as usize).map(|x| x.centre))
                .take_while(|c| !at_portal(&s.patrol.portals, c))
                .collect()
        };
        let detour = here.is_some_and(|h| {
            let mut from = h;
            std::iter::once(room.centre)
                .chain(rest.iter().copied())
                .any(|to| {
                    let passes = s.by_portal(&from, &to);
                    from = to;
                    passes
                })
        });
        if rest.is_empty() || detour {
            return s.walk_to(
                room.centre,
                within,
                metres,
                &format!("walking to room {}", target + 1),
            );
        }
        // A walk through several ends at the last, which the round judges.
        s.walk_goal = None;
        s.through = Some(target);
        let points: Vec<Place> = std::iter::once(room.centre).chain(rest).collect();
        let length = points.windows(2).map(|w| w[0].distance(&w[1])).sum::<f32>() + metres;
        let secs = (length * 1.5 + 30.0).min(600.0);
        Step::Act(
            Action::command(
                ActionKind::Move,
                Some(AutoDomain::Nav),
                C::from(Command::WalkThrough(points.clone())),
                format!(
                    "walking through rooms {}",
                    points
                        .iter()
                        .filter_map(|p| rooms.room_near(p).map(|r| (r + 1).to_string()))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )
            .with_timeout(Duration::from_secs_f32(secs)),
        )
    }

    /// A round ended at room `at`: said, and the next laid out at once; an explore stops.
    fn round_done<C: From<Command>>(
        s: &mut State,
        rooms: &Rooms,
        at: u32,
        now: Duration,
    ) -> Step<C> {
        let took = now.saturating_sub(s.patrol.began);
        let n = rooms.rooms.len();
        // A sweep is judged by its stops; the others by every room.
        let (missed, of) = if s.settings.coverage == Coverage::Sweep {
            let p = &s.patrol;
            let due = |&r: &u32| {
                p.visits
                    .get(r as usize)
                    .copied()
                    .flatten()
                    .is_none_or(|t| t < p.round_from)
            };
            (p.order.iter().filter(|r| due(r)).count(), p.order.len() + 1)
        } else {
            let walked = n.saturating_sub(s.patrol.left_out.len());
            let given_up = Self::given_up(&s.patrol);
            (Self::unvisited(&s.patrol) + given_up, walked)
        };
        s.patrol.homeward = false;
        s.patrol.still = if s.patrol.moved || missed == 0 {
            0
        } else {
            s.patrol.still + 1
        };
        let stayed = !s.patrol.moved;
        if of > 1 && (missed + 1 >= of || s.patrol.still > 1) {
            // Nothing was reached: the watchdog sees no progress. Rooms given up on in earlier
            // rounds count as visited, so the count alone doesn't tell.
            s.note("No room could be reached this round, so the patrol tries again.");
            Self::begin_round(s, rooms, at, now);
            s.until = Some(now + Duration::from_secs(10));
            return Step::Working;
        }
        s.patrol.rounds += 1;
        let line = match (s.settings.coverage, missed) {
            (Coverage::Explore, 0) => format!("Explored all {n} rooms in {}.", spoken(took)),
            (Coverage::Explore, m) => format!(
                "Explored {} of {n} rooms in {}. {m} could not be reached.",
                n - m,
                spoken(took)
            ),
            (Coverage::Sweep, _) => format!(
                "Swept the {n} rooms in {} from {} stops.",
                spoken(took),
                s.patrol.order.len()
            ),
            (_, 0) => {
                format!("Visited all {of} rooms and came back in {}.", spoken(took))
            }
            (_, m) => format!(
                "Visited {} of {of} rooms and came back in {}. {m} could not be reached.",
                of.saturating_sub(m),
                spoken(took)
            ),
        };
        s.note(line);
        if s.settings.coverage == Coverage::Explore {
            s.patrol.explored = true;
            s.say("Explored the dungeon.", false);
            return Step::Done("exploring the dungeon".into());
        }
        Self::begin_round(s, rooms, at, now);
        if stayed {
            // A dungeon of one room, or one with nothing else to walk to.
            let then = Some(now + Duration::from_secs(10));
            if missed == 0 {
                s.patrol.rest_until = then;
            } else {
                s.until = then;
            }
        }
        Step::Done("a round of the rooms".into())
    }

    /// The walk to the best monster in the area, to [`HUNT_CLOSE`] of it, by the hunt's pick;
    /// `None` when there is none to walk to, and the hunt roams. One no walk reaches, or that
    /// Auto-Combat does not take within [`HUNT_TAKE`] of the walk's end, is left alone for
    /// [`HUNT_SKIP`]. Off a spot no walk leaves, it steps back first.
    fn hunt<C: From<Command>>(
        s: &mut State,
        view: &View<'_>,
        centre: Place,
        here: &Place,
    ) -> Option<Step<C>> {
        let now = view.now;
        let f = view.world.field.as_ref()?;
        s.hunt_skips.retain(|(_, until)| now < *until);
        s.hunt_cell_skips.retain(|(_, until)| now < *until);
        s.snags.retain(|(_, until)| now < *until);
        // The walk to the one chosen: failed, or ended and not taken.
        if let Some((id, ended)) = s.hunting {
            let m = f.monster(id).filter(|m| m.health != Some(0.0));
            let gone = m.is_none();
            let near = m.is_some_and(|m| {
                m.place
                    .is_some_and(|p| p.distance(here) <= HUNT_CLOSE + 1.0)
            });
            // The walk ended where it went, a floor under or over the monster.
            let arrived = std::mem::take(&mut s.hunt_arrived);
            let apart = m.and_then(|m| {
                let p = m.place.filter(|p| (p.z - here.z).abs() > HUNT_RISE)?;
                ((arrived || s.fails > 0) && p.across(here) <= UNDER_NEAR)
                    .then(|| (m.name.clone(), p))
            });
            if s.fails > 0
                || apart.is_some()
                || (near && ended.is_some_and(|t| now.saturating_sub(t) > HUNT_TAKE))
            {
                if let Some((name, at)) = apart {
                    s.leave_floor(id, &name, &at, now);
                } else if let Some(m) = m {
                    let why = if s.fails > 0 {
                        s.no_walk_from(here, id);
                        "no walk reached it"
                    } else {
                        "it was not fought"
                    };
                    let name = m.name.clone();
                    s.leave_monster(id, &name, why, now);
                } else {
                    s.hunt_skips.push((id, now + HUNT_SKIP));
                }
                s.hunting = None;
                s.retarget = false;
                s.fails = 0;
            } else if gone {
                s.hunting = None;
                s.retarget = false;
            } else if near {
                if ended.is_none() {
                    s.hunting = Some((id, Some(now)));
                }
                s.walks = None;
                s.retarget = false;
                return Some(Step::Working);
            }
        }
        let held = s.hunting.map(|(id, _)| id);
        if let Some(back) = s.step_off(here) {
            return Some(Self::walk_back(s, here, back));
        }
        let candidates = Self::candidates(s, f, centre, here, now);
        if candidates.is_empty() {
            s.walks = None;
            s.retarget = false;
            return None;
        }
        // The monster walked to moved on: the walk goes on to where it stands now.
        if std::mem::take(&mut s.retarget) {
            if let Some(m) = held.and_then(|id| candidates.iter().find(|m| m.id == id)) {
                let (id, name, place) = (m.id, m.name.clone(), m.place?);
                return Some(Self::walk_to_monster(s, here, id, &name, place, now));
            }
        }
        let Some(search) = Self::current_walks(s, &candidates, here, now) else {
            // At most one pick a second.
            if !Self::ask_walks(s, &candidates, here, now) {
                return Some(Step::Working);
            }
            s.say("Working out the walks to the monsters.", false);
            return Some(Step::Working);
        };
        if !search.answered() && now.saturating_sub(search.since) < HUNT_PLAN_WAIT {
            s.walks = Some(search);
            s.say("Working out the walks to the monsters.", false);
            return Some(Step::Working);
        }
        // All of them left alone: the next few are asked, a second on.
        let best = Self::judge(s, &search, &candidates, now);
        if let Some(back) = s.step_off(here) {
            return Some(Self::walk_back(s, here, back));
        }
        let m = candidates.iter().find(|m| Some(m.id) == best)?;
        let (id, name, place) = (m.id, m.name.clone(), m.place?);
        Some(Self::walk_to_monster(s, here, id, &name, place, now))
    }

    /// The step back to `to` off a spot no walk leaves.
    fn walk_back<C: From<Command>>(s: &mut State, here: &Place, to: Place) -> Step<C> {
        s.hunting = None;
        s.roam = None;
        s.fails = 0;
        s.sent = Some(Sent::Walk);
        s.hunt_walk = None;
        s.say("Retracing the previous steps.", false);
        s.walk_to(to, 1.0, here.distance(&to), "stepping back")
    }

    /// The monsters the hunt may walk to: in the area and the fence, within the range (the one
    /// walked to within [`HUNT_KEEP`] times it), not in a building's room left alone, not past a
    /// spot a walk got stuck at, not within [`HUNT_PORTAL_KEEP`] of a portal unless the player
    /// selected it, and those Auto-Combat would fight.
    fn candidates<'a>(
        s: &State,
        f: &'a crate::combat::Field,
        centre: Place,
        here: &Place,
        now: Duration,
    ) -> Vec<&'a crate::combat::Monster> {
        let (radius, anywhere, range) = (s.area.radius, s.area.anywhere(), s.settings.range);
        let held = s.hunting.map(|(id, _)| id);
        let skips = &s.hunt_skips;
        f.monsters
            .iter()
            .filter(|m| m.health != Some(0.0) && !skips.iter().any(|(id, _)| *id == m.id))
            .filter(|m| {
                // The one walked to is kept while the walk round takes the character farther.
                let reach = if held == Some(m.id) {
                    HUNT_KEEP * range
                } else {
                    range
                };
                m.place.is_some_and(|p| {
                    (anywhere || p.across(&centre) <= radius)
                        && s.fence.is_none_or(|fc| fc.holds(&p))
                        && p.distance(here) <= reach
                        && !s
                            .hunt_cell_skips
                            .iter()
                            .any(|(c, until)| *c == p.cell && now < *until)
                        && !s.passes_snag(here, &p, now)
                })
            })
            .filter(|m| {
                f.selected == Some(m.id)
                    || m.place
                        .is_none_or(|p| !f.portals.iter().any(|x| x.across(&p) <= HUNT_PORTAL_KEEP))
            })
            .filter(|m| s.hunt_priority(m).is_some())
            .collect()
    }

    /// The walks asked, taken out, unless asked long ago, or from elsewhere, or for monsters
    /// since gone: those are asked again.
    fn current_walks(
        s: &mut State,
        candidates: &[&crate::combat::Monster],
        here: &Place,
        now: Duration,
    ) -> Option<WalkSearch> {
        s.walks.take().filter(|w| {
            now.saturating_sub(w.since) <= HUNT_WALKS_OLD
                && w.wanted.from.across(here) <= HUNT_WALKS_MOVED
                && w.wanted
                    .to
                    .iter()
                    .any(|(id, _)| candidates.iter().any(|m| m.id == *id))
        })
    }

    /// The walks to the [`HUNT_WALKS`] nearest, or by a pack those of the highest priority the
    /// pick ranks first by the straight line, and to the one walked to, asked of the client; at
    /// most one search each [`HUNT_PICK_EVERY`]. Answers
    /// whether they were asked.
    fn ask_walks(
        s: &mut State,
        candidates: &[&crate::combat::Monster],
        here: &Place,
        now: Duration,
    ) -> bool {
        if s.last_search
            .is_some_and(|t| now.saturating_sub(t) < HUNT_PICK_EVERY)
        {
            return false;
        }
        let pick = s.settings.pick;
        let mut ranked = Self::weigh(s, candidates, pick);
        ranked.sort_by(|a, b| match pick {
            HuntPick::Nearest => a.order(b, pick),
            HuntPick::Pack | HuntPick::Experience => a.order_by_priority(b, pick),
        });
        let mut asked: Vec<u32> = ranked.iter().take(HUNT_WALKS).map(|w| w.id).collect();
        // The one walked to is weighed against them.
        if let Some(id) = s.hunting.map(|(id, _)| id).filter(|id| !asked.contains(id)) {
            if candidates.iter().any(|m| m.id == id) {
                asked.push(id);
            }
        }
        s.walk_searches += 1;
        s.last_search = Some(now);
        s.walks = Some(WalkSearch {
            wanted: WalksWanted {
                search: s.walk_searches,
                from: *here,
                straight: false,
                to: asked
                    .iter()
                    .filter_map(|&id| {
                        let m = candidates.iter().find(|m| m.id == id)?;
                        Some((id, m.place?))
                    })
                    .collect(),
            },
            since: now,
            found: Vec::new(),
        });
        true
    }

    /// The monster to walk to by `search`'s walks: those whose walk ends away from them, is far
    /// longer than the range, or (when walks to others were found) that no walk reaches, left
    /// alone; of the rest the best by the pick, by the walks' lengths, but the one already
    /// walked to kept unless another is clearly better. `None` when all were left alone.
    fn judge(
        s: &mut State,
        search: &WalkSearch,
        candidates: &[&crate::combat::Monster],
        now: Duration,
    ) -> Option<u32> {
        let pick = s.settings.pick;
        let held = s.hunting.map(|(id, _)| id);
        let weighed = Self::weigh(s, candidates, pick);
        // Whether a walk was found to any of them: with none, "no way" says as much of the spot
        // the character stands on as of the monsters.
        let found_a_way = search
            .found
            .iter()
            .any(|(_, w)| matches!(w, Walked::Way { .. }));
        if found_a_way {
            s.bad_spot = None;
            s.step_backs = 0;
        }
        let from = search.wanted.from;
        let most = HUNT_WALK_MOST * s.settings.range;
        let mut picked: Vec<Weighed> = Vec::new();
        let mut left = Vec::new();
        for (id, asked_at) in &search.wanted.to {
            let Some(i) = candidates.iter().position(|m| m.id == *id) else {
                continue;
            };
            let name = candidates[i].name.clone();
            let walked = search
                .found
                .iter()
                .find(|(f, _)| f == id)
                .map_or(Walked::Unknown, |(_, w)| *w);
            let mut w = weighed[i];
            match walked {
                Walked::Way { length, end } => {
                    if end.across(asked_at) > HUNT_REACH || (end.z - asked_at.z).abs() > HUNT_RISE {
                        left.push((*id, name, "no walk gets up to it".to_owned()));
                        continue;
                    }
                    if length > most
                        || length > HUNT_ROUND_MOST * from.distance(asked_at) + HUNT_ROUND_SLACK
                    {
                        let why = format!(
                            "the walking distance to the monster is {} m",
                            length.round()
                        );
                        left.push((*id, name, why));
                        continue;
                    }
                    w.metres = length;
                }
                Walked::NoWay if found_a_way => {
                    left.push((*id, name, "no walk reaches it".to_owned()));
                    continue;
                }
                Walked::NoWay | Walked::Unknown => {
                    if walked == Walked::NoWay {
                        s.no_walk_from(&from, *id);
                    }
                    // With no walk to go by, one out of sight on another floor is passed over.
                    let m = candidates[i];
                    if !m.seen() && (asked_at.z - from.z).abs() > HUNT_RISE {
                        continue;
                    }
                }
            }
            picked.push(w);
        }
        for (id, name, why) in left {
            s.leave_monster(id, &name, &why, now);
        }
        let mut best = picked
            .iter()
            .copied()
            .min_by(|a, b| a.order_by_priority(b, pick))?;
        // Of the best pack, the member of the highest priority, then the shortest walk.
        if pick != HuntPick::Nearest {
            let place = |id: u32| candidates.iter().find(|m| m.id == id).and_then(|m| m.place);
            if let Some(at) = place(best.id) {
                let of_it = |w: &&Weighed| place(w.id).is_some_and(|p| p.distance(&at) <= PACK);
                let first = picked.iter().filter(of_it).min_by(|a, b| {
                    b.own_priority
                        .cmp(&a.own_priority)
                        .then(a.metres.total_cmp(&b.metres))
                });
                best = first.copied().unwrap_or(best);
            }
        }
        if let Some(kept) = held.and_then(|id| picked.iter().find(|w| w.id == id)) {
            if !best.beats(kept, pick) {
                best = *kept;
            }
        }
        Some(best.id)
    }

    /// While the area is roamed, the monsters in range are looked for each [`HUNT_PICK_EVERY`]
    /// in the background (RynthAi's pick each second): answers whether one can be walked to, and
    /// the roam is to be let go for it. Its search is kept for the pick that follows.
    fn roam_finds_one(s: &mut State, view: &View<'_>) -> bool {
        let now = view.now;
        let (Some(centre), Some(here), Some(f), true) = (
            s.centre,
            view.world.position,
            view.world.field.as_ref(),
            s.roam.is_some(),
        ) else {
            return false;
        };
        if s.in_dungeon(&here) {
            return false;
        }
        s.hunt_skips.retain(|(_, until)| now < *until);
        let candidates = Self::candidates(s, f, centre, &here, now);
        if candidates.is_empty() {
            return false;
        }
        let Some(search) = Self::current_walks(s, &candidates, &here, now) else {
            Self::ask_walks(s, &candidates, &here, now);
            return false;
        };
        if !search.answered() && now.saturating_sub(search.since) < HUNT_PLAN_WAIT {
            s.walks = Some(search);
            return false;
        }
        // Only a walk found ends the roam: with none, the way on says more than a guess.
        let way = |id: u32| {
            let mut found = search.found.iter();
            found.any(|(f, w)| *f == id && matches!(w, Walked::Way { .. }))
        };
        if !search.wanted.to.iter().any(|(id, _)| way(*id)) {
            return false;
        }
        let found = Self::judge(s, &search, &candidates, now).is_some_and(way);
        if found {
            s.walks = Some(search);
        }
        found
    }

    /// While a walk to a monster goes on, the pick is made again each [`HUNT_PICK_EVERY`] in the
    /// background (RynthAi's pick each second): answers whether another monster is clearly
    /// better, and the walk is to be let go for it. Its search is kept for the pick that follows.
    fn picks_another(s: &mut State, view: &View<'_>) -> bool {
        let now = view.now;
        let (Some(held), Some(centre), Some(here), Some(f)) = (
            s.hunting
                .filter(|(_, ended)| ended.is_none())
                .map(|(id, _)| id),
            s.centre,
            view.world.position,
            view.world.field.as_ref(),
        ) else {
            return false;
        };
        if s.in_dungeon(&here) {
            return false;
        }
        s.hunt_skips.retain(|(_, until)| now < *until);
        let candidates = Self::candidates(s, f, centre, &here, now);
        if !candidates.iter().any(|m| m.id == held) {
            return false;
        }
        let Some(search) = Self::current_walks(s, &candidates, &here, now) else {
            Self::ask_walks(s, &candidates, &here, now);
            return false;
        };
        if !search.answered() && now.saturating_sub(search.since) < HUNT_PLAN_WAIT {
            s.walks = Some(search);
            return false;
        }
        match Self::judge(s, &search, &candidates, now) {
            Some(best) if best != held => {
                s.walks = Some(search);
                true
            }
            // The one walked to was left alone: the walk to it stops.
            _ => s.hunting.is_none(),
        }
    }

    /// Each of `candidates` weighed by `pick` in the straight line: the walk round a wall about
    /// half as long again; its pack's size, or its pack's experience per kill (as learned, else
    /// the average learned of those here, else its health from an appraisal, else one: by the
    /// pack's size).
    fn weigh(s: &State, candidates: &[&crate::combat::Monster], pick: HuntPick) -> Vec<Weighed> {
        let known: Vec<Option<f32>> = candidates.iter().map(|m| s.xp_of(&m.name)).collect();
        let sum: f32 = known.iter().flatten().sum();
        let count = known.iter().flatten().count();
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: a count of monsters.
        let average = (count > 0).then(|| sum / count as f32);
        let value: Vec<f32> = candidates
            .iter()
            .zip(&known)
            .map(|(m, x)| match (x, average) {
                (Some(x), _) => *x,
                (None, Some(a)) => a,
                #[allow(clippy::cast_precision_loss)]
                // LINT-OK: health compared, not counted.
                (None, None) => m.max_health.map_or(1.0, |h| h as f32),
            })
            .collect();
        candidates
            .iter()
            .map(|m| {
                let own_priority = s.hunt_priority(m).unwrap_or(0);
                let priority = match pick {
                    HuntPick::Nearest => own_priority,
                    HuntPick::Pack | HuntPick::Experience => {
                        let p = m.place.unwrap_or_default();
                        candidates
                            .iter()
                            .filter(|o| o.place.is_some_and(|q| q.distance(&p) <= PACK))
                            .filter_map(|o| s.hunt_priority(o))
                            .max()
                            .unwrap_or(own_priority)
                    }
                };
                let worth = match pick {
                    HuntPick::Nearest => 1.0,
                    HuntPick::Pack | HuntPick::Experience => {
                        let p = m.place.unwrap_or_default();
                        candidates
                            .iter()
                            .zip(&value)
                            .filter(|(o, _)| o.place.is_some_and(|q| q.distance(&p) <= PACK))
                            .map(|(_, v)| if pick == HuntPick::Pack { 1.0 } else { *v })
                            .sum()
                    }
                };
                Weighed {
                    id: m.id,
                    own_priority,
                    priority,
                    worth,
                    metres: m.distance * if m.seen() { 1.0 } else { 1.5 },
                }
            })
            .collect()
    }

    /// The walk to monster `id`, named `name`, standing at `place`.
    fn walk_to_monster<C: From<Command>>(
        s: &mut State,
        here: &Place,
        id: u32,
        name: &str,
        place: Place,
        now: Duration,
    ) -> Step<C> {
        if s.hunting.map(|(h, _)| h) != Some(id) {
            s.hunting = Some((id, None));
            s.under = (Duration::ZERO, None);
            s.fails = 0;
        }
        s.roam = None;
        s.sent = Some(Sent::Walk);
        s.hunt_walk = Some((place, now));
        s.say(format!("Walking to the {name}."), false);
        s.walk_to(
            place,
            HUNT_CLOSE,
            here.distance(&place),
            &format!("walking to the {name}"),
        )
    }

    fn roam<C: From<Command>>(s: &mut State, view: &View<'_>) -> Step<C> {
        let now = view.now;
        let here = view.world.position;
        s.waits = false;
        let Some(centre) = s.centre else {
            return Step::Working;
        };
        let Some(h) = here else {
            return Step::Working;
        };
        if let Some(step) = Self::hunt(s, view, centre, &h) {
            s.until = None;
            return step;
        }
        if let Some(until) = s.until {
            if now < until {
                return Step::Working;
            }
            s.until = None;
        }
        // Roaming off: it waits where it is for a monster to come in range.
        if !s.settings.roam {
            s.roam = None;
            s.waits = true;
            s.say("Waiting for a monster in range.", false);
            return Step::Working;
        }
        if s.fails >= s.settings.tries {
            s.note("A roaming place could not be reached, so another was chosen.");
            s.roam = None;
            s.fails = 0;
            s.door = None;
        }
        // Outside the area (a fight ran on past its edge), the way back is to the middle.
        let to = match s.roam {
            Some(p) => p,
            None => {
                // Outside a script's fence, the way back is to its middle.
                let fenced = s.fence.filter(|f| !f.holds(&h)).map(|f| f.middle(h.z));
                let p = if let Some(m) = fenced.filter(|m| !s.roam_skipped(m, now)) {
                    m
                } else if h.across(&centre) > s.roam_radius() && !s.roam_skipped(&centre, now) {
                    centre
                } else {
                    s.roam_to(centre, &h, now)
                };
                s.roam = Some(p);
                p
            }
        };
        // Across the ground: a roaming place's height is a guess (see `roam_to`).
        if h.across(&to) <= s.settings.arrive + ENDED_SHORT {
            s.roam = None;
            s.fails = 0;
            s.until = Some(now + s.settings.linger);
            return Step::Working;
        }
        s.sent = Some(Sent::Walk);
        s.hunt_walk = None;
        s.say("Roaming the area.", false);
        let within = s.settings.arrive;
        s.walk_to(to, within, h.distance(&to), "roaming the area")
    }
}

impl<C: From<Command>> Activity<C> for AreaHunt {
    fn log_cat(&self) -> LogCat {
        LogCat::Navigation
    }

    fn id(&self) -> &str {
        "hunt-area"
    }

    fn name(&self) -> &str {
        "Hunting an area"
    }

    fn priority(&self) -> Priority {
        Priority::Travel
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::CombatRoam)
    }

    /// Follow leads the character while it has someone to follow, as RynthAi's does.
    fn yields_to(&self) -> Option<BotFeature> {
        Some(BotFeature::Follow)
    }

    fn signals(&self) -> &[Signal] {
        if self.s.borrow().waits {
            return &[];
        }
        &[Signal::Moved, Signal::TargetHealth, Signal::Experience]
    }

    fn gives_way(&self) -> bool {
        true
    }

    fn set_live(&mut self, live: bool) {
        let mut s = self.s.borrow_mut();
        s.area_speaks = true;
        s.area_live = live;
        // Called each tick before `observe`, which comes only while Hunting an area is on.
        s.area_was_on = std::mem::take(&mut s.area_on_now);
        if !live {
            s.walks = None;
            s.retarget = false;
            if let Some(c) = &s.combat {
                c.set_bounds(None);
            }
        }
    }

    fn observe(&mut self, view: &View<'_>) {
        let mut s = self.s.borrow_mut();
        s.area_speaks = true;
        s.see_levers(view.world);
        // Off at the last tick and on at this one: turned on, afresh.
        if !std::mem::replace(&mut s.area_on_now, true) && !s.area_was_on {
            s.area_afresh();
        }
        // Each kill's experience is learned, for the "Most XP" pick.
        s.learn_xp(view.world, view.now);
        if !s.area_live {
            return;
        }
        s.see_rooms(view.world, view.now);
        let here = view.world.position;
        let dungeon = here.and_then(|h| u16::try_from(h.cell >> 16).ok());
        if let Some(d) =
            dungeon.filter(|d| s.patrol.rooms.as_ref().is_some_and(|r| r.dungeon == *d))
        {
            s.new_portal |= s.see_portals(view.world, d);
        }
        let outdoors = here.is_some_and(|h| !s.in_dungeon(&h));
        // The square of the roamed area the character stands in is seen.
        if let Some(sq) = here.filter(|_| outdoors).and_then(|h| s.roam_square(&h)) {
            s.roam_seen.insert(sq, view.now);
        }
        // A room walked through, or fought in, counts as visited.
        if let (Some(h), Some(rooms)) = (here.filter(|_| !outdoors), s.patrol.rooms.clone()) {
            if u32::from(rooms.dungeon) == h.cell >> 16 {
                if let Some(r) = rooms.room_near(&h) {
                    if let Some(v) = s.patrol.visits.get_mut(r as usize) {
                        *v = Some(view.now);
                    }
                    s.patrol.unreached.remove(&r);
                }
            }
        }
        // Not from portal space or a recall: where the character stood before it, not where it
        // lands (the hunt of 09:41 was turned on at login, in portal space).
        let placed = !view.world.portal_space && !view.world.recalling;
        if s.settings.patrol {
            if outdoors && placed && !std::mem::replace(&mut s.said_outside, true) {
                s.note("Enter a dungeon to resume patrol.");
            } else if !outdoors {
                s.said_outside = false;
            }
        } else if outdoors && s.centre.is_none() && (placed || s.area.centre.is_some()) {
            s.centre = s.area.centre.or(here);
            if let Some(c) = s.centre {
                s.set_resume(c);
                let line = format!(
                    "Hunting {} {}.",
                    s.area.words(),
                    crate::away::where_words(Some(&c)).trim_start_matches("around ")
                );
                s.note(line);
            }
        }
        // A script's fence left behind for another place, as RynthAi's `FenceHere`.
        if let (Some(f), Some(h)) = (s.fence, here.filter(|_| placed)) {
            if !outdoors || f.out(&h) > f.walk.max(f.radius) + Fence::FORGET {
                s.fence = None;
                s.roam = None;
                s.walks = None;
                s.roam_seen.clear();
                s.note("The hunting boundary was removed because it applied to a different area.");
            }
        }
        s.watch_area_move(view.world, view.now);
        // The area leashes the hunt's own walks and picks, not Auto-Combat: as RynthAi's Hunt
        // Radius, a monster in combat's range is fought wherever it stands (on 2026-12-05 ones
        // 2 metres off were passed over as outside the area until they struck). A script's fence
        // leashes the fights too, as RynthAi's.
        if let Some(c) = &s.combat {
            let z = here.map_or(0.0, |h| h.z);
            c.set_bounds(s.fence.map(|f| (f.middle(z), f.fights_to(here.as_ref()))));
        }
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let s = self.s.borrow();
        let here = view.world.position?;
        // Struck lately: the fight has the turn, and the walk waits.
        if view.world.threat.struck() || s.area_paused {
            return None;
        }
        if !s.in_dungeon(&here) {
            return (!s.settings.patrol).then(|| Want::because("Roaming the area."));
        }
        if s.rooms_pending(&here) {
            // The rooms are looked for in the background; the turn is left to the rest meanwhile.
            return None;
        }
        let dungeon = here.cell >> 16;
        if s.patrol.explored
            && s.patrol
                .rooms
                .as_ref()
                .is_some_and(|r| u32::from(r.dungeon) == dungeon)
        {
            // An explore walks each room once.
            return None;
        }
        if s.patrol.rest_until.is_some_and(|t| view.now < t) {
            return None;
        }
        Some(Want::because(match s.settings.coverage {
            Coverage::Explore => "Exploring the dungeon's rooms.",
            Coverage::Sweep => "Sweeping the dungeon's rooms.",
            Coverage::Patrol | Coverage::Loops | Coverage::Everything => {
                "Patrolling the dungeon's rooms."
            }
        }))
    }

    fn next(&mut self, view: &View<'_>, _budget: &mut Budget<'_>) -> Step<C> {
        let mut s = self.s.borrow_mut();
        s.area_speaks = true;
        if s.door.is_some() {
            if s.door_wait.is_some_and(|t| view.now < t) {
                return Step::Working;
            }
            s.door_wait = None;
            if let Some(step) = s.open_door(view.world) {
                return step;
            }
        }
        let indoors = view.world.position.is_some_and(|h| s.in_dungeon(&h));
        if indoors {
            Self::patrol(&mut s, view)
        } else {
            Self::roam(&mut s, view)
        }
    }

    fn lets_go(&mut self, view: &View<'_>) -> bool {
        let mut s = self.s.borrow_mut();
        if s.sent != Some(Sent::Walk) {
            return false;
        }
        if view.world.threat.struck() || s.area_paused || std::mem::take(&mut s.new_portal) {
            return true;
        }
        // The monster walked to moved on from where the walk goes, a second or more into it: the
        // walk is let go and sent again to where it stands (RynthAi's replan).
        let Some((to, since)) = s.hunt_walk else {
            return Self::roam_finds_one(&mut s, view);
        };
        let walked = s.hunting.and_then(|(id, _)| {
            let m = view.world.field.as_ref()?.monster(id)?;
            Some((id, m.name.clone(), m.place?))
        });
        // Too long a floor under or over it.
        if let (Some((id, name, at)), Some(h)) = (&walked, view.world.position) {
            if s.too_long_under(&h, at, view.now) {
                s.leave_floor(*id, name, at, view.now);
                return true;
            }
        }
        let moved = walked.is_some_and(|(_, _, p)| p.across(&to) > HUNT_REPLAN_MOVED);
        if moved && view.now.saturating_sub(since) >= HUNT_REPLAN_SOONEST {
            s.retarget = true;
            return true;
        }
        Self::picks_another(&mut s, view)
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let mut s = self.s.borrow_mut();
        s.area_speaks = true;
        let sent = s.sent.take();
        let hunt_walk = s.hunt_walk.take();
        let through = s.through.take();
        // A walk to a monster that got stuck outdoors: the spot is kept, and no walk goes by it.
        let stuck = match answer {
            Answer::TimedOut => true,
            Answer::Failed(why) => {
                why != LET_GO
                    && why != GAVE_WAY
                    && why != PLAYER_TOOK_OVER
                    && why != TRAVELLING
                    && !why.contains("door")
            }
            _ => false,
        };
        if let (true, Some((to, _)), Some(h), true) = (
            sent == Some(Sent::Walk),
            hunt_walk,
            view.world.position,
            stuck,
        ) {
            if !s.in_dungeon(&h) {
                s.snagged(&h, &to, view.now);
            }
        }
        match (sent, answer) {
            (_, Answer::Refused(why)) => {
                s.say(format!("Held: {why}"), true);
                After::Failed(why.clone())
            }
            // Let go to be sent on to where the monster walked to now stands.
            (Some(Sent::Walk), Answer::Failed(why)) if why == LET_GO && s.retarget => {
                s.walk_goal = None;
                After::More
            }
            (Some(Sent::Walk), Answer::Done) => {
                s.hunt_arrived = hunt_walk.is_some();
                let goal = s.walk_goal;
                if s.ended_short(view.world) {
                    let indoors = view.world.position.is_some_and(|h| s.in_dungeon(&h));
                    match goal.map(|(to, _)| to) {
                        // A roaming place: left out a while, and another chosen at once.
                        Some(to) if !indoors && s.roam == Some(to) => {
                            s.roam = None;
                            s.fails = 0;
                            s.roam_skips.retain(|(_, until)| view.now < *until);
                            s.roam_skips.push((to, view.now + ROAM_SKIP));
                            s.note("A roaming place could not be got to, so another is chosen.");
                        }
                        // The monster walked to: left alone (see `hunt`).
                        _ if !indoors && s.hunting.is_some() => s.fails += 1,
                        _ => {
                            s.walk_failed("ended short", view.world);
                        }
                    }
                } else if through.is_some_and(|r| !s.patrol.seen_this_round(r)) {
                    // Gone the whole way without coming to the room it was for.
                    s.walk_failed("ended short", view.world);
                }
                After::More
            }
            (Some(Sent::Walk), Answer::Failed(why)) if why == LET_GO => {
                s.walk_goal = None;
                s.gave_way_at = s.gave_way_at.or(view.world.position);
                After::More
            }
            (Some(Sent::Walk), Answer::Failed(why)) => {
                s.walk_goal = None;
                s.walk_failed(why, view.world);
                After::More
            }
            (Some(Sent::Walk), Answer::TimedOut) => {
                s.walk_goal = None;
                s.walk_failed("timeout", view.world);
                After::More
            }
            (Some(sent @ (Sent::Lever | Sent::Plate | Sent::Key | Sent::Pick | Sent::Door)), a) => {
                s.door_answered(&sent, a, view.now);
                After::More
            }
            _ => After::More,
        }
    }

    fn reset(&mut self) {
        let mut s = self.s.borrow_mut();
        s.sent = None;
        s.walk_goal = None;
    }

    fn take_notes(&mut self) -> Vec<String> {
        take_notes(&self.s, true)
    }

    fn take_details(&mut self) -> Vec<String> {
        std::mem::take(&mut self.s.borrow_mut().details)
    }

    fn report(&self) -> Report {
        let s = self.s.borrow();
        let settings = Some(
            match (s.patrol.rooms.as_ref(), s.centre.or(s.area.centre)) {
                (Some(r), _) if s.settings.patrol && s.settings.coverage != Coverage::Explore => {
                    format!("Patrolling this dungeon's {} rooms, lap after lap.", r.rooms.len())
                }
                (None, _) if s.settings.patrol => "Patrolling the dungeon you are in.".to_owned(),
                (Some(r), _) => match s.settings.coverage {
                    Coverage::Explore => format!("Exploring this dungeon's {} rooms once.", r.rooms.len()),
                    Coverage::Sweep => format!(
                        "Sweeping this dungeon's {} rooms, passing over a room seen in the last {}.",
                        r.rooms.len(),
                        spoken(s.settings.revisit)
                    ),
                    Coverage::Patrol | Coverage::Loops | Coverage::Everything => format!(
                        "Patrolling this dungeon's {} rooms, passing over a room seen in the last {}.",
                        r.rooms.len(),
                        spoken(s.settings.revisit)
                    ),
                },
                (None, Some(c)) => {
                    let mut line = format!("{} {}.", s.area.words(), crate::away::where_words(Some(&c)));
                    line[..1].make_ascii_uppercase();
                    line
                }
                (None, None) => {
                    let mut line =
                        format!("{} where you stand, or a dungeon's rooms.", s.area.words());
                    line[..1].make_ascii_uppercase();
                    line
                }
            },
        );
        Report {
            settings,
            doing: s.area_live.then(|| s.doing.clone()).flatten(),
            warning: s.warning,
            notes: s.last_notes(true),
            ..Report::default()
        }
    }
}
