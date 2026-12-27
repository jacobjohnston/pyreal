//! The state of a running dungeon explore and the rules it decides with, ported from the pure parts
//! of RynthAi's `RynthAiPlugin.DunExplore.cs`. The run keeps the cells the character has stood in,
//! the rooms of the plan they are in, the openings closed for the walk because it got stuck there,
//! because a web stands in them or because a door it can't use is shut across them, and a lever
//! errand when one is going. Here are the rules the controller asks each tick, which door is shut,
//! what stands in a doorway, when the walk is over, done or gone back over, and what a lever did.
//! Sending game actions, reading the live game and the chat lines are the controller's. Positions
//! are metres in the landblock's own space, where RynthAi keeps world metres.

use std::collections::{BTreeMap, BTreeSet};
// ORDER-OK: lookup only.
use std::collections::HashSet;

use super::explore::{door_openings, doorway_at, reachable_cells, ExplorePlan};
use super::geometry::{Doorway, DungeonGeometry};
use super::graph::Graph;
use super::order::fixed;
use super::pathfinder::Hazards;
use super::portals::{without_openings, PatrolPortal};

/// The explore starts at the first of this many points in sight (`ExploreSightLookahead`).
pub const EXPLORE_SIGHT_LOOKAHEAD: usize = 4;
/// The walk over with rooms still not entered is laid again for them this many times, each
/// needing a new room entered since (`DunExploreMaxSweeps`).
pub const DUN_EXPLORE_MAX_SWEEPS: i32 = 2;
/// How often a running explore looks for a new portal, a shut door or the dungeon map
/// (`DunExploreCheckMs`).
pub const DUN_EXPLORE_CHECK_MS: i64 = 1000;
/// Openings closed because the character couldn't get through them, at most this many a run
/// (`DunExploreMaxStuckOpenings`).
pub const DUN_EXPLORE_MAX_STUCK_OPENINGS: usize = 6;
/// The `ItemUseable` bit of a thing used from where you stand (`UsableRemote`). A door without it
/// is opened by a lever.
pub const USABLE_REMOTE: i32 = 0x20;
/// The weenie bitfield's door bit (`BF_DOOR`).
pub const BF_DOOR: u32 = 0x1000;
/// A lever is used from this close, the server walking the character the last bit
/// (`LeverReachMeters`), and from no farther than this (`LeverUseFromMeters`). A plate is stepped
/// on from this close (`PlateReachMeters`).
pub const LEVER_REACH_METERS: f64 = 2.5;
pub const LEVER_USE_FROM_METERS: f64 = 6.0;
pub const PLATE_REACH_METERS: f64 = 0.9;
/// The door is watched this long after a lever (`LeverWatchMs`) or a plate (`PlateWatchMs`) before
/// it counts as not opened. A door shows open about 4.5 s after its lever and a second pull before
/// that shuts it again, so the lever is pulled again only after `LEVER_REUSE_MS`. An errand gives
/// up after `LEVER_ERRAND_MAX_MS`.
pub const LEVER_WATCH_MS: i64 = 12_000;
pub const PLATE_WATCH_MS: i64 = 4000;
pub const LEVER_REUSE_MS: i64 = 8000;
pub const LEVER_ERRAND_MAX_MS: i64 = 120_000;
/// At most this many walks to monsters left in the dungeon a run (`DunExploreMaxHunts`).
pub const DUN_EXPLORE_MAX_HUNTS: i32 = 12;
/// The monsters looked for at the end are this close, the dungeon being one landblock
/// (`DunExploreHuntYd`).
pub const DUN_EXPLORE_HUNT_METERS: f64 = 400.0;
/// A doorway's middle is this close to a thing, level, for it to stand in the doorway
/// (`BlockerInDoorwayMeters`).
pub const BLOCKER_IN_DOORWAY_METERS: f64 = 1.5;
/// DreamWeave's Thread puzzle gates, a wall to the walk (`PuzzleGateWcids`).
pub const PUZZLE_GATE_WCIDS: [u32; 6] = [
    1_006_850, 1_006_853, 1_006_854, 1_006_855, 1_006_856, 1_007_507,
];
/// Their levers, never pulled, since three wrong pulls in an hour ban the connection from Threads
/// (`PuzzleLeverWcid`).
pub const PUZZLE_LEVER_WCID: u32 = 1_006_851;

/// Where an explore is (`DunExploreState`), numbered as `radunexplore[]` gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DunExploreState {
    None = 0,
    Exploring = 1,
    Paused = 2,
    Done = 3,
    Stopped = 4,
    AtDoors = 5,
    Lever = 6,
}

/// A door the walk goes round (`ExploreDoor`).
#[derive(Debug, Clone, PartialEq)]
pub struct ExploreDoor {
    pub id: u32,
    pub name: String,
    pub cell: u32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// The openings it shuts, closed in the graph.
    pub edges: BTreeSet<u64>,
    /// Why it is shut: can't be used, locked, wouldn't open.
    pub why: String,
    /// The cells walkable to with this door open but not with it shut.
    pub cells_behind: BTreeSet<u32>,
    /// And the rooms they are in.
    pub rooms_behind: i32,
}

impl ExploreDoor {
    /// A door of `id` and `name` and nothing else known.
    #[must_use]
    pub fn named(id: u32, name: &str) -> Self {
        Self {
            id,
            name: name.to_owned(),
            cell: 0,
            x: 0.0,
            y: 0.0,
            z: 0.0,
            edges: BTreeSet::new(),
            why: String::new(),
            cells_behind: BTreeSet::new(),
            rooms_behind: 0,
        }
    }
}

/// Where a lever errand is (`LeverErrand.Phase`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeverPhase {
    Walking,
    Waiting,
}

impl LeverPhase {
    /// The word `radunexploreinfo[]` and the status give it.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Walking => "walking",
            Self::Waiting => "waiting",
        }
    }
}

/// A walk to a lever or a plate, its use and the watch on the door (`LeverErrand`).
#[derive(Debug, Clone, PartialEq)]
pub struct LeverErrand {
    pub lever: u32,
    pub door: u32,
    pub lever_name: String,
    pub plate: bool,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub phase: LeverPhase,
    pub started_at: i64,
    pub phase_at: i64,
    pub uses: i32,
}

/// The shut doors by id, walked as the original's dictionary walks them, a door added after a
/// removal taking the place the last removal freed.
#[derive(Debug, Clone, Default)]
pub struct ExploreDoors {
    slots: Vec<Option<ExploreDoor>>,
    free: Vec<usize>,
}

impl ExploreDoors {
    #[must_use]
    pub fn get(&self, id: u32) -> Option<&ExploreDoor> {
        self.iter().find(|d| d.id == id)
    }

    #[must_use]
    pub fn contains(&self, id: u32) -> bool {
        self.get(id).is_some()
    }

    /// Sets the door of `d.id` to `d`, a new one taking the last freed place or going last.
    pub fn insert(&mut self, d: ExploreDoor) {
        if let Some(slot) = self.slots.iter_mut().flatten().find(|o| o.id == d.id) {
            *slot = d;
            return;
        }
        if let Some(s) = self.free.pop() {
            self.slots[s] = Some(d);
        } else {
            self.slots.push(Some(d));
        }
    }

    /// Takes the door of `id` out.
    pub fn remove(&mut self, id: u32) -> Option<ExploreDoor> {
        let at = self
            .slots
            .iter()
            .position(|s| s.as_ref().is_some_and(|d| d.id == id))?;
        self.free.push(at);
        self.slots[at].take()
    }

    pub fn iter(&self) -> impl Iterator<Item = &ExploreDoor> + '_ {
        self.slots.iter().flatten()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut ExploreDoor> + '_ {
        self.slots.iter_mut().flatten()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.iter().count()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// What a thing seen in the world is, as far as standing in a doorway goes
/// (`AcObjectClass` of the original).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExploreObjectClass {
    Monster,
    Player,
    Npc,
    Vendor,
    Door,
    Portal,
    Corpse,
    Lifestone,
    CombatPet,
    Other,
}

/// A door seen in the landblock, as the shut-door scan reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct DoorSighting {
    pub id: u32,
    /// Its name, Door when the client has none.
    pub name: String,
    pub cell: u32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// The level way through it, a unit vector.
    pub facing: Option<(f64, f64)>,
    /// It shows open.
    pub open: bool,
    /// A Thread puzzle gate.
    pub puzzle: bool,
    /// Its `ItemUseable`, -1 when not known.
    pub usable: i32,
}

/// What the shut-door scan makes of a door it sees.
#[derive(Debug, Clone, PartialEq)]
pub enum DoorSight {
    /// A shut door of the run is open now. It is taken off and its openings opened, and the door
    /// opener's word on it is to be forgotten.
    Opened(ExploreDoor),
    /// Nothing to do.
    Ignore,
    /// A new shut door, for this reason. Its opening is found with the map next.
    Candidate(String),
}

/// What a lever errand's walk comes to this tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LeverWalk {
    /// The errand is over its time.
    TimedOut,
    /// Still on the way, or paused with the macro.
    Walking,
    /// Arrived but the plate is this far off.
    PlateTooFar(f64),
    /// Arrived but the lever is this far off.
    LeverTooFar(f64),
    /// Standing on the plate: the door is watched now.
    OnPlate,
    /// The lever is to be used now, and then the door watched.
    Pull,
}

/// What the watch on the door comes to this tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeverWatch {
    TimedOut,
    Opened,
    /// Not open yet. With `pull_again` the lever is used once more.
    Watching {
        pull_again: bool,
    },
    NotOpened {
        pull_again: bool,
    },
}

/// The words after `lever` of `/ra dunnav-explore lever <id> [door <id>] [at <x> <y> <z>] [plate]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LeverArgs {
    pub lever: u32,
    pub door: u32,
    pub plate: bool,
    pub at: Option<(f64, f64, f64)>,
}

/// A lever command that can't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeverArgsError {
    /// No lever id: the usage is said.
    Usage,
    /// This word isn't part of a lever command.
    NotPart(String),
}

/// What `/ra dunnav-explore resume` finds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeCheck {
    /// No explore in this dungeon to resume.
    Nothing,
    /// The explore is going already.
    AlreadyExploring,
    /// The explore carries on.
    Resume,
}

/// A case-blind set of names (the original's `OrdinalIgnoreCase`).
#[derive(Debug, Clone, Default)]
pub struct BlockerNames(BTreeMap<String, String>);

impl BlockerNames {
    fn key(name: &str) -> String {
        name.to_uppercase()
    }

    /// Adds `name`, false when it is in already in any case.
    pub fn insert(&mut self, name: &str) -> bool {
        let k = Self::key(name);
        if self.0.contains_key(&k) {
            return false;
        }
        self.0.insert(k, name.to_owned());
        true
    }

    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.0.contains_key(&Self::key(name))
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// One explore and all it keeps (`DunExploreRun`). The route installed for it is the controller's.
#[derive(Debug, Clone)]
pub struct DunExploreRun {
    pub state: DunExploreState,
    pub landblock: u32,
    pub plan: ExplorePlan,
    /// The cells the character has stood in on this explore, what a walk laid again leaves out.
    pub visited_cells: BTreeSet<u32>,
    /// The rooms of the plan those cells are in.
    pub entered_rooms: BTreeSet<usize>,
    pub portal_ids: BTreeSet<u32>,
    /// Openings it couldn't get through, closed for the walk, and what was said of each.
    pub stuck_edges: BTreeSet<u64>,
    /// Spots in a room it got stuck at for good away from any doorway, walked round as a portal's
    /// circle.
    pub stuck_spots: Vec<PatrolPortal>,
    pub stuck_notes: Vec<String>,
    /// Shut doors the walk goes round, and their openings closed in the graph.
    pub doors: ExploreDoors,
    pub door_edges: BTreeSet<u64>,
    /// Doors in no opening, left alone.
    pub doors_nowhere: BTreeSet<u32>,
    /// Things standing in a doorway that the map doesn't have, by id, and the doorways' cell pairs
    /// closed for the walk.
    pub blockers: BTreeMap<u32, String>,
    pub blocked_edges: BTreeSet<u64>,
    /// Things in no doorway, left alone.
    pub blockers_nowhere: BTreeSet<u32>,
    /// Names of things it got stuck on in a doorway this run. Each other one of that name in a
    /// doorway is walked round too.
    pub blocker_names: BlockerNames,
    /// Monsters still in the dungeon when the walk was over, walked to one at a time, each once.
    pub hunt_tried: BTreeSet<i32>,
    pub hunt_walks: i32,
    /// Behind a door that just opened, walked first until the character is through.
    pub prefer_cells: BTreeSet<u32>,
    pub errand: Option<LeverErrand>,
    /// The last lever's result: opened, notopened or unreachable, the door and the lever.
    pub last_lever: String,
    pub last_cell: u32,
    pub hazard_version: i32,
    pub sweeps: i32,
    pub entered_at_sweep: i32,
    pub started_at: i64,
    pub ended_at: i64,
    pub next_check_at: i64,
    pub end_note: String,
    /// The shut doors and rooms behind them last said when it came to wait at them.
    pub at_doors_said: String,
}

impl DunExploreRun {
    /// A run begun at `started_at`, exploring.
    #[must_use]
    pub fn new(started_at: i64) -> Self {
        Self {
            state: DunExploreState::Exploring,
            landblock: 0,
            plan: ExplorePlan::default(),
            visited_cells: BTreeSet::new(),
            entered_rooms: BTreeSet::new(),
            portal_ids: BTreeSet::new(),
            stuck_edges: BTreeSet::new(),
            stuck_spots: Vec::new(),
            stuck_notes: Vec::new(),
            doors: ExploreDoors::default(),
            door_edges: BTreeSet::new(),
            doors_nowhere: BTreeSet::new(),
            blockers: BTreeMap::new(),
            blocked_edges: BTreeSet::new(),
            blockers_nowhere: BTreeSet::new(),
            blocker_names: BlockerNames::default(),
            hunt_tried: BTreeSet::new(),
            hunt_walks: 0,
            prefer_cells: BTreeSet::new(),
            errand: None,
            last_lever: String::new(),
            last_cell: 0,
            hazard_version: 0,
            sweeps: 0,
            entered_at_sweep: -1,
            started_at,
            ended_at: 0,
            next_check_at: 0,
            end_note: String::new(),
            at_doors_said: String::new(),
        }
    }

    /// The rooms it means to walk through, and those entered that were cut off since (`Rooms`).
    #[must_use]
    pub fn rooms(&self) -> i32 {
        let off = self
            .entered_rooms
            .iter()
            .filter(|r| !self.plan.plan_rooms.contains(r))
            .count();
        count(self.plan.plan_rooms.len() + off)
    }

    /// The rooms entered (`Entered`).
    #[must_use]
    pub fn entered(&self) -> i32 {
        count(self.entered_rooms.len())
    }

    /// The rooms behind all the shut doors (`RoomsBehindDoors`).
    #[must_use]
    pub fn rooms_behind_doors(&self) -> i32 {
        self.doors.iter().map(|d| d.rooms_behind).sum()
    }

    /// Exploring, paused, waiting at the doors or at a lever (`Active`).
    #[must_use]
    pub const fn active(&self) -> bool {
        matches!(
            self.state,
            DunExploreState::Exploring
                | DunExploreState::Paused
                | DunExploreState::AtDoors
                | DunExploreState::Lever
        )
    }

    /// A cell stood in: its room counts as entered, and past a door that opened the walk stops
    /// preferring it (`Enter`).
    pub fn enter(&mut self, cell: u32) {
        if self.prefer_cells.contains(&cell) {
            self.prefer_cells.clear();
        }
        if !self.visited_cells.insert(cell) {
            return;
        }
        if let Some(r) = self.plan.room_of(cell) {
            self.entered_rooms.insert(r);
        }
    }

    /// After a new plan, the rooms entered in its numbering (`Recount`).
    pub fn recount(&mut self) {
        self.entered_rooms = self
            .visited_cells
            .iter()
            .filter_map(|&c| self.plan.room_of(c))
            .collect();
    }

    /// A door shut across the walk (`Shut`).
    pub fn shut(&mut self, d: ExploreDoor) {
        self.door_edges.extend(d.edges.iter().copied());
        self.doors.insert(d);
    }

    /// A shut door no longer shut, its openings opened unless another door shuts them (`Unshut`).
    /// False when it wasn't one.
    pub fn unshut(&mut self, id: u32) -> bool {
        if self.doors.remove(id).is_none() {
            return false;
        }
        self.door_edges = self
            .doors
            .iter()
            .flat_map(|d| d.edges.iter().copied())
            .collect();
        true
    }

    /// The character's cell when the walk is laid, counted as visited when it is a dungeon cell
    /// and, laying it again, still in the explore's landblock (`BuildDunExplore`).
    pub fn note_start_cell(&mut self, here: u32, is_rebuild: bool) {
        if (here & 0xFFFF) >= 0x0100 && (!is_rebuild || (here >> 16) == self.landblock) {
            self.visited_cells.insert(here);
        }
    }

    /// A walk was laid: its plan and what it was laid with taken, the rooms entered counted again
    /// and the next look set (`BuildDunExplore`). `here` is the character's cell, 0 when not
    /// known.
    pub fn take_plan(
        &mut self,
        plan: ExplorePlan,
        landblock: u32,
        hazard_version: i32,
        portal_ids: impl IntoIterator<Item = u32>,
        now: i64,
        here: u32,
    ) {
        self.plan = plan;
        self.landblock = landblock;
        self.hazard_version = hazard_version;
        self.portal_ids = portal_ids.into_iter().collect();
        self.next_check_at = now + DUN_EXPLORE_CHECK_MS;
        self.recount();
        if here != 0 {
            self.last_cell = here;
        }
    }

    /// The walk laid has no points: every room it can walk to is entered. True when that is done
    /// and said so, a first walk with no rooms behind any shut door; otherwise the walk is over
    /// (`BuildDunExplore`).
    #[must_use]
    pub fn nothing_left_is_done(&self, is_rebuild: bool, resume: bool) -> bool {
        !is_rebuild && !resume && self.doors.iter().all(|d| d.rooms_behind == 0)
    }

    /// A walk was installed for the explore (`BuildDunExplore`).
    pub fn installed(&mut self) {
        self.errand = None;
        self.state = DunExploreState::Exploring;
    }

    /// The shut doors with rooms behind them, the most rooms first (`FinishWalk`).
    #[must_use]
    pub fn blocking_doors(&self) -> Vec<&ExploreDoor> {
        let mut b: Vec<&ExploreDoor> = self.doors.iter().filter(|d| d.rooms_behind > 0).collect();
        b.sort_by_key(|x| std::cmp::Reverse(x.rooms_behind));
        b
    }

    /// The walk is over with rooms behind shut doors: it waits at them, navigation off
    /// (`FinishWalk`). True when the doors are new to say, once per set of doors.
    pub fn wait_at_doors(&mut self) -> bool {
        let said = self
            .blocking_doors()
            .iter()
            .map(|d| format!("{:08X}:{}", d.id, d.rooms_behind))
            .collect::<Vec<_>>()
            .join(",");
        self.state = DunExploreState::AtDoors;
        self.errand = None;
        if said == self.at_doors_said {
            return false;
        }
        self.at_doors_said = said;
        true
    }

    /// Ends the explore done or stopped (`EndDunExplore`). False when it had ended so already.
    pub fn end(&mut self, state: DunExploreState, note: &str, now: i64) -> bool {
        if !self.active() && self.state == state {
            return false;
        }
        self.state = state;
        self.ended_at = now;
        self.end_note = note.to_owned();
        self.errand = None;
        true
    }

    /// The character stands in `cell` this tick (`TickDunExplore`). False when that is out of the
    /// explore's dungeon, which ends it. A new cell is entered.
    pub fn tick_cell(&mut self, cell: u32) -> bool {
        if (cell >> 16) != self.landblock || (cell & 0xFFFF) < 0x0100 {
            return false;
        }
        if cell != self.last_cell {
            self.last_cell = cell;
            self.enter(cell);
        }
        true
    }

    /// The walk is over, its route empty or walked to its end (`TickDunExplore`).
    #[must_use]
    pub const fn walk_over(route_points: usize, active_index: usize) -> bool {
        route_points == 0 || active_index >= route_points
    }

    /// With the walk over and rooms not entered, it goes back for them, at most twice and each
    /// time with a new room entered since (`TickDunExplore`). The rooms left when it does.
    pub fn sweep_again(&mut self) -> Option<i32> {
        let left = self.rooms() - self.entered();
        if left > 0
            && self.sweeps < DUN_EXPLORE_MAX_SWEEPS
            && self.entered() > self.entered_at_sweep
        {
            self.sweeps += 1;
            self.entered_at_sweep = self.entered();
            return Some(left);
        }
        None
    }

    /// Exploring with the macro and navigation on, paused otherwise (`TickDunExplore`). True when
    /// running.
    pub fn set_running(&mut self, macro_running: bool, navigation: bool) -> bool {
        let running = macro_running && navigation;
        self.state = if running {
            DunExploreState::Exploring
        } else {
            DunExploreState::Paused
        };
        running
    }

    /// Time for the once-a-second look for portals, doors, webs and the map, the next one set
    /// when it is (`TickDunExplore`).
    pub fn check_due(&mut self, now: i64) -> bool {
        if now < self.next_check_at {
            return false;
        }
        self.next_check_at = now + DUN_EXPLORE_CHECK_MS;
        true
    }

    /// The rooms behind the doors that opened are walked first (`TickDunExplore`).
    pub fn prefer_behind(&mut self, opened: &[ExploreDoor]) {
        self.prefer_cells.clear();
        for d in opened {
            self.prefer_cells.extend(d.cells_behind.iter().copied());
        }
    }

    /// Another stuck opening may still be closed this run (`TickDunExplore`).
    #[must_use]
    pub fn may_close_stuck(&self) -> bool {
        self.stuck_notes.len() < DUN_EXPLORE_MAX_STUCK_OPENINGS
    }

    /// The openings closed so far that a stuck opening isn't looked for among: those it got stuck
    /// in and those things stand in (`CloseStuckOpening`).
    #[must_use]
    pub fn stuck_closed(&self) -> BTreeSet<u64> {
        self.stuck_edges
            .union(&self.blocked_edges)
            .copied()
            .collect()
    }

    /// Stuck for good at a spot in a room, walked round from now on (`CloseStuckOpening`).
    pub fn note_stuck_spot(&mut self, spot: PatrolPortal, note: &str) {
        self.stuck_spots.push(spot);
        self.stuck_notes.push(note.to_owned());
    }

    /// Stuck for good in an opening, closed for the walk from now on (`CloseStuckOpening`). The
    /// names of what stood in it are learned, and those new to the run come back for the log.
    pub fn note_stuck_opening(
        &mut self,
        keys: impl IntoIterator<Item = u64>,
        note: &str,
        in_doorway: &[String],
    ) -> Vec<String> {
        self.stuck_edges.extend(keys);
        self.stuck_notes.push(note.to_owned());
        in_doorway
            .iter()
            .filter(|n| self.blocker_names.insert(n))
            .cloned()
            .collect()
    }

    // ── Shut doors ──────────────────────────────────────────────────────────────────────────

    /// A door seen by the shut-door scan (`ScanShutDoorsInto`). One of the run's that shows open
    /// is taken off. A new one shut to the character comes back as a candidate with its reason,
    /// `refused` being the door opener's word on it. Its cell must be a dungeon cell of
    /// `landblock`.
    pub fn door_sighted(
        &mut self,
        s: &DoorSighting,
        landblock: u32,
        refused: Option<&str>,
    ) -> DoorSight {
        if s.cell == 0 || (s.cell >> 16) != landblock || (s.cell & 0xFFFF) < 0x0100 {
            return DoorSight::Ignore;
        }
        if let Some(known) = self.doors.get(s.id).cloned() {
            if s.open {
                self.unshut(s.id);
                return DoorSight::Opened(known);
            }
            return DoorSight::Ignore;
        }
        if s.open || self.doors_nowhere.contains(&s.id) {
            return DoorSight::Ignore;
        }
        shut_door_why(s.puzzle, s.usable, refused).map_or(DoorSight::Ignore, DoorSight::Candidate)
    }

    /// A candidate door placed in the opening it stands in and shut, or noted as in none and left
    /// alone (`ScanShutDoorsInto`). True when it was shut.
    pub fn shut_door_at(
        &mut self,
        s: &DoorSighting,
        why: &str,
        graph: &Graph,
        geo: Option<&DungeonGeometry>,
    ) -> bool {
        let mut door = ExploreDoor::named(s.id, &s.name);
        door.cell = s.cell;
        door.x = s.x;
        door.y = s.y;
        door.z = s.z;
        door.why = why.to_owned();
        door.edges = door_openings(graph, geo, s.cell, (s.x, s.y, s.z), s.facing)
            .into_iter()
            .collect();
        if door.edges.is_empty() {
            self.doors_nowhere.insert(s.id);
            return false;
        }
        self.shut(door);
        true
    }

    /// For each shut door, the cells and rooms behind it: walkable to with it open, not with it
    /// shut (`MeasureDoorsBehind`). A cell in no room of the plan counts as a room of its own.
    pub fn measure_doors_behind(&mut self, graph: &Graph, start_cell: u32, hazards: Hazards<'_>) {
        if self.doors.is_empty() {
            return;
        }
        // ORDER-OK: closed edges are looked up only.
        let all: HashSet<u64> = self.door_edges.iter().copied().collect();
        let now = reachable_cells(
            &without_openings(graph, &all, start_cell),
            start_cell,
            hazards,
        );
        let ids: Vec<u32> = self.doors.iter().map(|d| d.id).collect();
        for id in ids {
            // ORDER-OK: closed edges are looked up only.
            let others: HashSet<u64> = self
                .doors
                .iter()
                .filter(|o| o.id != id)
                .flat_map(|o| o.edges.iter().copied())
                .collect();
            let with = reachable_cells(
                &without_openings(graph, &others, start_cell),
                start_cell,
                hazards,
            );
            let behind: BTreeSet<u32> = with.iter().filter(|c| !now.contains(c)).collect();
            let rooms: BTreeSet<i64> = behind
                .iter()
                .map(|&c| {
                    self.plan.room_of(c).map_or_else(
                        || -i64::from(c & 0x7FFF) - 1,
                        |r| i64::try_from(r).unwrap_or(i64::MAX),
                    )
                })
                .collect();
            if let Some(d) = self.doors.iter_mut().find(|d| d.id == id) {
                d.cells_behind = behind;
                d.rooms_behind = count(rooms.len());
            }
        }
    }

    // ── Things in doorways ──────────────────────────────────────────────────────────────────

    /// A thing seen in the world may stand in a doorway the walk goes through
    /// (`ScanBlockersInto`): not looked at yet, a named thing that can be left standing, named like
    /// a web or of a name it got stuck on this run.
    #[must_use]
    pub fn blocker_candidate(&self, id: u32, name: &str, class: ExploreObjectClass) -> bool {
        if self.blockers.contains_key(&id) || self.blockers_nowhere.contains(&id) {
            return false;
        }
        !name.is_empty()
            && can_block_doorway(class)
            && (named_like_web(name) || self.blocker_names.contains(name))
    }

    /// A candidate thing at `(x, y, z)` in `cell` of `landblock`: standing in a doorway, which is
    /// closed for the walk with every cell pair of it, or in none and left alone
    /// (`ScanBlockersInto`). The doorway when it stands in one.
    #[allow(clippy::too_many_arguments)]
    pub fn note_blocker(
        &mut self,
        graph: &Graph,
        geo: &DungeonGeometry,
        id: u32,
        name: &str,
        x: f64,
        y: f64,
        z: f64,
    ) -> Option<Doorway> {
        let (edges, dw) = doorway_at(graph, geo, x, y, z, BLOCKER_IN_DOORWAY_METERS);
        let Some(dw) = dw.filter(|_| !edges.is_empty()) else {
            self.blockers_nowhere.insert(id);
            return None;
        };
        self.blockers.insert(id, name.to_owned());
        self.blocked_edges.extend(edges);
        Some(dw)
    }

    // ── Monsters left ───────────────────────────────────────────────────────────────────────

    /// The walk over, another walk to a monster left in the dungeon may be made
    /// (`WalkToLeftoverMonster`).
    #[must_use]
    pub fn may_hunt(&self, macro_running: bool) -> bool {
        self.hunt_walks < DUN_EXPLORE_MAX_HUNTS
            && self.state == DunExploreState::Exploring
            && macro_running
    }

    /// A monster combat would fight is still in this dungeon and not walked to yet
    /// (`WalkToLeftoverMonster`).
    #[must_use]
    pub fn is_leftover(&self, id: i32, cell: u32) -> bool {
        (cell >> 16) == self.landblock
            && (cell & 0xFFFF) >= 0x0100
            && !self.hunt_tried.contains(&id)
    }

    // ── Levers ──────────────────────────────────────────────────────────────────────────────

    /// A lever errand begins (`StartLeverErrand`): walking, the run at the lever.
    pub fn begin_lever_errand(
        &mut self,
        args: &LeverArgs,
        name: &str,
        at: (f64, f64, f64),
        now: i64,
    ) {
        self.errand = Some(LeverErrand {
            lever: args.lever,
            door: args.door,
            lever_name: name.to_owned(),
            plate: args.plate,
            x: at.0,
            y: at.1,
            z: at.2,
            phase: LeverPhase::Walking,
            started_at: now,
            phase_at: now,
            uses: 0,
        });
        self.state = DunExploreState::Lever;
    }

    /// A lever that didn't do it: the result kept and the errand over (`LeverResult`). True when
    /// the walk is to be laid again for what is left, the run exploring again.
    pub fn lever_result(&mut self, result: &str) -> bool {
        self.last_lever = result.to_owned();
        self.errand = None;
        if matches!(
            self.state,
            DunExploreState::Lever | DunExploreState::AtDoors
        ) {
            self.state = DunExploreState::Exploring;
            return true;
        }
        false
    }

    /// The door the errand watches, open now: the one named, or with none named any shut door
    /// (`TickLeverErrand`). A named door not among the shut ones is a bare door.
    pub fn opened_door(&self, is_open: impl Fn(u32) -> bool) -> Option<ExploreDoor> {
        let e = self.errand.as_ref()?;
        if e.door != 0 {
            if !is_open(e.door) {
                return None;
            }
            return Some(
                self.doors
                    .get(e.door)
                    .cloned()
                    .unwrap_or_else(|| ExploreDoor::named(e.door, "door")),
            );
        }
        self.doors.iter().find(|d| is_open(d.id)).cloned()
    }

    /// The errand's lever opened `door`: it is taken off, the rooms behind it walked first and the
    /// walk laid again (`TickLeverErrand`).
    pub fn lever_opened(&mut self, door: &ExploreDoor) {
        let lever = self.errand.as_ref().map_or(0, |e| e.lever);
        let behind = door.cells_behind.clone();
        self.unshut(door.id);
        self.last_lever = format!("opened {:08X} {lever:08X}", door.id);
        self.errand = None;
        self.prefer_cells = behind;
        self.state = DunExploreState::Exploring;
    }
}

fn count(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// `radunexplore[]`, `radunexplorerooms[]` and `radunexplorevisited[]` (`DunExploreStatus`).
#[must_use]
pub fn dun_explore_status(run: Option<&DunExploreRun>) -> (i32, i32, i32) {
    run.map_or((0, 0, 0), |r| (r.state as i32, r.rooms(), r.entered()))
}

/// What `/ra dunnav-explore resume` finds in `landblock` (`ResumeDunExplore`).
#[must_use]
pub fn resume_check(run: Option<&DunExploreRun>, landblock: u32) -> ResumeCheck {
    match run {
        Some(r) if r.landblock == landblock && landblock != 0 => match r.state {
            DunExploreState::Exploring | DunExploreState::Paused | DunExploreState::Lever => {
                ResumeCheck::AlreadyExploring
            }
            _ => ResumeCheck::Resume,
        },
        _ => ResumeCheck::Nothing,
    }
}

impl DunExploreRun {
    /// The explore carries on: the errand dropped, the end and the sweeps forgotten
    /// (`ResumeDunExplore`). The doors and webs are scanned again next.
    pub fn prepare_resume(&mut self) {
        self.errand = None;
        self.ended_at = 0;
        self.sweeps = 0;
        self.entered_at_sweep = -1;
    }
}

/// Why a door is shut to the character, `None` when it isn't (`ScanShutDoorsInto`): a puzzle gate,
/// one not usable from where you stand, or one the door opener gave up on.
#[must_use]
pub fn shut_door_why(puzzle: bool, usable: i32, refused: Option<&str>) -> Option<String> {
    if puzzle {
        Some("a Thread puzzle gate".to_owned())
    } else if usable >= 0 && (usable & USABLE_REMOTE) == 0 {
        Some("can't be used".to_owned())
    } else {
        refused.map(str::to_owned)
    }
}

/// Why a door is shut that didn't open when it was tried, and may yet.
pub const WOULD_NOT_OPEN: &str = "wouldn't open";

/// A door as the door opener tells one (`IsDoorObject`): a static object whose weenie bitfield
/// says door, or by its name when the bitfields can't be read. `bitfield` is `None` for one that
/// couldn't be read.
#[must_use]
pub fn is_door_object(
    id: u32,
    can_read_bitfields: bool,
    bitfield: Option<u32>,
    name: &str,
) -> bool {
    if id >= 0x8000_0000 {
        return false;
    }
    if can_read_bitfields {
        return bitfield.is_some_and(|bf| bf & BF_DOOR != 0);
    }
    let n = name.to_lowercase();
    n.contains("door") || n.contains("gate") || n.contains("hatch") || n.contains("portcullis")
}

/// A Thread puzzle gate by its weenie (`IsPuzzleGate`).
#[must_use]
pub fn is_puzzle_gate_wcid(wcid: u32) -> bool {
    PUZZLE_GATE_WCIDS.contains(&wcid)
}

/// A name like a web's (`NamedLikeWeb`).
#[must_use]
pub fn named_like_web(name: &str) -> bool {
    name.to_lowercase().contains("web")
}

/// Not a thing left standing in a doorway: a creature, a person, a door, a portal, a corpse, a
/// lifestone or a pet (`CanBlockDoorway`).
#[must_use]
pub const fn can_block_doorway(class: ExploreObjectClass) -> bool {
    matches!(class, ExploreObjectClass::Other)
}

/// A hex id with or without `0x`, never 0 (`TryParseId`).
#[must_use]
pub fn try_parse_id(s: &str) -> Option<u32> {
    let s = s.trim();
    let s = match s.get(..2) {
        Some(p) if p.eq_ignore_ascii_case("0x") => &s[2..],
        _ => s,
    };
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(s, 16).ok().filter(|&id| id != 0)
}

/// A number as the command reads one.
fn parse_number(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() || t.contains(',') {
        return None;
    }
    t.parse::<f64>().ok()
}

/// The words after `lever` (`StartLeverErrand`).
pub fn parse_lever_args(args: &[&str]) -> Result<LeverArgs, LeverArgsError> {
    let lever = args
        .first()
        .and_then(|a| try_parse_id(a))
        .ok_or(LeverArgsError::Usage)?;
    let mut out = LeverArgs {
        lever,
        door: 0,
        plate: false,
        at: None,
    };
    let mut i = 1;
    while i < args.len() {
        let a = args[i].to_lowercase();
        let door = (a == "door")
            .then(|| args.get(i + 1).and_then(|s| try_parse_id(s)))
            .flatten();
        let at = (a == "at" && i + 3 < args.len())
            .then(|| {
                Some((
                    parse_number(args[i + 1])?,
                    parse_number(args[i + 2])?,
                    parse_number(args[i + 3])?,
                ))
            })
            .flatten();
        if let Some(d) = door {
            out.door = d;
            i += 1;
        } else if a == "plate" {
            out.plate = true;
        } else if let Some(p) = at {
            out.at = Some(p);
            i += 3;
        } else {
            return Err(LeverArgsError::NotPart(args[i].to_owned()));
        }
        i += 1;
    }
    Ok(out)
}

/// Where the lever is (`StartLeverErrand`): the client's own position for it when in the
/// explore's landblock, else the one given. `client` is its cell and position when known.
#[must_use]
pub fn lever_position(
    client: Option<(u32, f64, f64, f64)>,
    landblock: u32,
    given: Option<(f64, f64, f64)>,
) -> Option<(f64, f64, f64)> {
    match client {
        Some((cell, x, y, z)) if cell != 0 && (cell >> 16) == landblock => Some((x, y, z)),
        _ => given,
    }
}

/// The lever's name: the client's, else Pressure Plate or Lever (`StartLeverErrand`).
#[must_use]
pub fn lever_name(known: Option<&str>, plate: bool) -> String {
    match known {
        Some(n) if !n.is_empty() => n.to_owned(),
        _ if plate => "Pressure Plate".to_owned(),
        _ => "Lever".to_owned(),
    }
}

/// The errand's walk this tick (`TickLeverErrand`), the character `dist` metres level and `dz`
/// in height from the lever. `route_over` is its walk at its end. Arriving moves the errand on to
/// the watch, and a lever pulled counts a use. The navigation is to be stopped on arrival.
pub fn lever_walk(
    e: &mut LeverErrand,
    now: i64,
    dist: f64,
    dz: f64,
    macro_running: bool,
    route_over: bool,
) -> LeverWalk {
    if now - e.started_at > LEVER_ERRAND_MAX_MS {
        return LeverWalk::TimedOut;
    }
    if !macro_running {
        return LeverWalk::Walking;
    }
    let reach = if e.plate {
        PLATE_REACH_METERS
    } else {
        LEVER_REACH_METERS
    };
    if (dist > reach || dz > 2.5) && !route_over {
        return LeverWalk::Walking;
    }
    let step = if e.plate {
        if dist > 1.5 || dz > 2.5 {
            return LeverWalk::PlateTooFar(dist);
        }
        LeverWalk::OnPlate
    } else {
        if dist > LEVER_USE_FROM_METERS || dz > 3.0 {
            return LeverWalk::LeverTooFar(dist);
        }
        e.uses += 1;
        LeverWalk::Pull
    };
    e.phase = LeverPhase::Waiting;
    e.phase_at = now;
    step
}

/// The watch on the door this tick (`TickLeverErrand`). A lever not yet used twice is used again
/// once it has had time to work, and after the watch the door counts as not opened.
pub fn lever_watch(e: &mut LeverErrand, now: i64, door_open: bool) -> LeverWatch {
    if now - e.started_at > LEVER_ERRAND_MAX_MS {
        return LeverWatch::TimedOut;
    }
    if door_open {
        return LeverWatch::Opened;
    }
    let pull_again = !e.plate && e.uses < 2 && now - e.phase_at > LEVER_REUSE_MS;
    if pull_again {
        e.uses += 1;
    }
    let watch = if e.plate {
        PLATE_WATCH_MS
    } else {
        LEVER_WATCH_MS
    };
    if now - e.phase_at > watch {
        LeverWatch::NotOpened { pull_again }
    } else {
        LeverWatch::Watching { pull_again }
    }
}

/// Why the walk is laid again this tick, by the original's precedence, `None` for no reason
/// (`TickDunExplore`).
#[must_use]
pub const fn rebuild_why(
    hazards: bool,
    portal: bool,
    map: bool,
    doors: bool,
    blocked: bool,
) -> Option<&'static str> {
    if hazards {
        Some("new hazard")
    } else if doors {
        Some("shut door")
    } else if blocked {
        Some("something in a doorway")
    } else if portal {
        Some("portal came into view")
    } else if map {
        Some("dungeon map loaded")
    } else {
        None
    }
}

/// How long the explore took, `ended_at` 0 while it runs (`Took`).
#[must_use]
pub fn took(started_at: i64, ended_at: i64, now: i64) -> String {
    let end = if ended_at != 0 { ended_at } else { now };
    let ms = (end - started_at).max(0);
    let secs = (ms / 1000) % 60;
    let mins = ms / 60_000;
    if mins >= 1 {
        format!("{mins} min {secs} s")
    } else {
        format!("{secs} s")
    }
}

/// A number as `0.###` writes it.
fn short(v: f64) -> String {
    let t = fixed(v, 3);
    if t.contains('.') {
        t.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        t
    }
}

/// A JSON string (`JsonText`).
fn json_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
            out.push(c);
        } else if (c as u32) < 0x20 {
            out += &format!("\\u{:04X}", c as u32);
        } else {
            out.push(c);
        }
    }
    out.push('"');
    out
}

/// The explore as JSON for `radunexploreinfo[]`, positions in the landblock's metres
/// (`DunExploreInfoJson`).
#[must_use]
pub fn dun_explore_info_json(run: Option<&DunExploreRun>) -> String {
    let Some(run) = run else {
        return "{}".to_owned();
    };
    let mut s = format!(
        "{{\"state\":{},\"rooms\":{},\"entered\":{},\"landblock\":\"{:04X}\",\"doors\":[",
        run.state as i32,
        run.rooms(),
        run.entered(),
        run.landblock
    );
    let mut doors: Vec<&ExploreDoor> = run.doors.iter().collect();
    doors.sort_by(|a, b| b.rooms_behind.cmp(&a.rooms_behind).then(a.id.cmp(&b.id)));
    for (i, d) in doors.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s += &format!(
            "{{\"id\":\"{:08X}\",\"name\":{},\"why\":{},\"rooms\":{},\"cell\":\"{:08X}\",\"x\":{},\"y\":{},\"z\":{}}}",
            d.id,
            json_text(&d.name),
            json_text(&d.why),
            d.rooms_behind,
            d.cell,
            short(d.x),
            short(d.y),
            short(d.z)
        );
    }
    s.push(']');
    if let Some(e) = &run.errand {
        s += &format!(
            ",\"errand\":{{\"lever\":\"{:08X}\",\"door\":\"{:08X}\",\"plate\":{},\"phase\":\"{}\"}}",
            e.lever,
            e.door,
            e.plate,
            e.phase.word()
        );
    }
    s += &format!(",\"last\":{}}}", json_text(&run.last_lever));
    s
}
