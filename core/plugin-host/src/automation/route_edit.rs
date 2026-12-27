//! The Navigation window's route: one `.nav` route open for editing, as RynthAi's Nav panel
//! keeps one (RynthSuite `rc/2026.11.next`, RynthCore's `NavFace.cs`), with its recorder and the
//! breadcrumb trail.
//!
//! The route is kept as the value [`crate::navfile::parse`] reads a file into, point by point, so
//! every field of a point the window does not edit (a portal's exit and tie, an older portal's
//! object id, an NPC's class) is written back as it was read. Each point carries a number of its
//! own for the window's selection, which no edit renumbers.
//!
//! What is open is the route Hunting a route follows once it is saved under a name or opened
//! from the routes folder; edits to that route reach the hunt at once (see
//! [`super::Native::nav_ask`]), and an edit to a route with a file writes the file at once, as
//! RynthAi's `TryAutoSaveNav` does. Saving under a name another route already has is refused
//! unless the player chose to replace it, and the old copy is then kept in the `Deleted` folder.
//!
//! Undo goes edit by edit (RynthAi's Undo for its delete buttons): steps taken out go back where
//! they were, and a waypoint added or moved on the Dungeon Map goes back.

use std::path::Path;

use pyreal_plugin_api::Value;
use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};

use super::loot_edit::{decode, encode, Encoding};
use crate::places;

/// The least and most metres between two recorded points (RynthAi's Record Spacing, 1..50).
pub const SPACING: (f32, f32) = (1.0, 50.0);
/// The spacing a recording starts with, metres (RynthAi's 5).
pub const SPACING_DEFAULT: f32 = 5.0;
/// The least and most metres between two breadcrumbs (RynthAi's Breadcrumb Spacing, 0.5..50).
pub const CRUMB_SPACING: (f32, f32) = (0.5, 50.0);
/// Metres between two breadcrumbs unless set (RynthAi's 3).
pub const CRUMB_SPACING_DEFAULT: f32 = 3.0;
/// The fewest and most breadcrumbs kept (RynthAi's Breadcrumb Max Points, 20..2000).
pub const CRUMBS_MOST: (usize, usize) = (20, 2000);
/// The breadcrumbs kept unless set (RynthAi's 400); the oldest go first.
pub const CRUMBS_MOST_DEFAULT: usize = 400;
/// A move farther than this between two frames is a teleport, metres (RynthAi's 50).
pub const TELEPORT: f64 = 50.0;
/// A portal selected longer ago than this is not credited with a teleport while recording,
/// seconds (RynthAi's 20).
pub const PORTAL_CREDIT: f64 = 20.0;
/// The wait a recorded portal step is followed by unless set, milliseconds (RynthAi's 1.5 s).
pub const PORTAL_PAUSE_MS: u32 = 1500;
/// The longest wait after a recorded portal, milliseconds (RynthAi's 30 s).
pub const PORTAL_PAUSE_MOST: u32 = 30_000;
/// A recording writes its route's file every this many points (RynthAi's 10).
pub const RECORD_SAVE_EVERY: usize = 10;
/// After a jump step is added while recording, no point is taken for at least this long,
/// seconds: the character is in the air (RynthAi's 1.2 s).
pub const JUMP_HOLD_LEAST: f64 = 1.2;
/// Nor until the character's height has held still this long, seconds (RynthAi's 0.5 s)...
pub const JUMP_LAND_STILL: f64 = 0.5;
/// ...or this much time has gone by, seconds (RynthAi's 6 s).
pub const JUMP_HOLD_MOST: f64 = 6.0;
/// A height change between two frames under this is still, metres (RynthAi's 0.05).
pub const JUMP_STILL_M: f64 = 0.05;
/// The longest a wait step can be, milliseconds (the hunt waits at most ten minutes).
pub const PAUSE_MOST: u32 = 600_000;
/// Simplify's least and most tolerance, metres (RynthAi's 0.2 to 10).
pub const SIMPLIFY: (f32, f32) = (0.2, 10.0);
/// Snap to Path refuses a spot closer than this to a waypoint, metres (RynthAi's 0.5).
pub const SNAP_GAP: f64 = 0.5;

/// The name of the route to the waypoint.
pub const TO_WAYPOINT: &str = "To Waypoint";

/// RynthAi's recall spells, by id, in its order: what a recall step can cast.
pub const RECALLS: [u32; 33] = [
    48, 2645, 2647, 1635, 1636, 157, 158, 1637, 2648, 2649, 2650, 2931, 2023, 2041, 2358, 2813,
    2941, 2943, 3865, 3929, 3930, 4084, 4198, 4213, 4907, 4908, 4909, 5175, 5330, 5541, 6150, 6321,
    6322,
];

/// Where new steps go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum At {
    #[default]
    End,
    /// Before the point of this number.
    Before(u64),
    /// After the point of this number.
    After(u64),
}

/// An object chosen in the game, for a step that uses it.
#[derive(Debug, Clone, PartialEq)]
pub struct Picked {
    pub id: u32,
    pub name: String,
    /// Its class as routes store it (14 a portal, 25 a vendor, 37 an NPC).
    pub class: u32,
    pub at: Option<Position>,
}

/// The object classes a step names (as `crate::reads::class_of` numbers them).
pub const PORTAL_CLASS: u32 = 14;
pub const VENDOR_CLASS: u32 = 25;
pub const NPC_CLASS: u32 = 37;
pub const PLAYER_CLASS: u32 = 24;

/// A step to add.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Walk here.
    Point,
    /// A checkpoint: walked to like a point.
    Checkpoint,
    /// Use this portal (its name and class) standing here; it lets out at `exit`.
    Portal {
        name: String,
        class: u32,
        exit: Position,
    },
    Recall(u32),
    /// Use this carried item, at peace.
    Item(String),
    /// Wait this many milliseconds.
    Pause(u32),
    Chat(String),
    /// Jump here facing `heading` (degrees clockwise from north), charged `ms`, walking when
    /// `shift`.
    Jump {
        heading: f64,
        ms: u32,
        shift: bool,
    },
    /// Open this vendor's shop.
    Vendor {
        id: u32,
        name: String,
    },
    /// Use this person, standing at `npc`.
    Npc {
        name: String,
        class: u32,
        npc: Position,
    },
}

/// The kinds of step the window tells apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Point,
    Checkpoint,
    Portal,
    Recall,
    Item,
    Pause,
    Chat,
    Vendor,
    Npc,
    Jump,
    Other,
}

impl Kind {
    /// The kind of a point's value.
    #[must_use]
    pub fn of(p: &Value) -> Self {
        match p.get("kind").as_str().unwrap_or_default() {
            "point" => Self::Point,
            "checkpoint" => Self::Checkpoint,
            "portal" => Self::Portal,
            "recall" => Self::Recall,
            "use_item" => Self::Item,
            "pause" => Self::Pause,
            "chat" => Self::Chat,
            "vendor" => Self::Vendor,
            "use_npc" => Self::Npc,
            "jump" => Self::Jump,
            _ => Self::Other,
        }
    }

    /// Whether it is walked to and nothing more.
    #[must_use]
    pub const fn walked(self) -> bool {
        matches!(self, Self::Point | Self::Checkpoint)
    }
}

/// A place as a route point keeps it: map coordinates of its landblock (indoors too, as VTank
/// records them) and its height in metres.
#[must_use]
pub fn place_value(p: &Position) -> Value {
    let (gx, gy, z) = places::global(p);
    let round = |v: f64| (v * 1_000_000.0).round() / 1_000_000.0;
    Value::map()
        .with("ns", round(gy / places::UNIT - places::ORIGIN))
        .with("ew", round(gx / places::UNIT - places::ORIGIN))
        .with("z", round(z))
}

/// A point's place as a position, on its landblock's ground cell.
#[must_use]
pub fn position_of(v: &Value) -> Option<Position> {
    let ns = v.get("ns").as_f64()?;
    let ew = v.get("ew").as_f64()?;
    places::from_coords(ns, ew, v.get("z").as_f64().unwrap_or(0.0))
}

/// The map coordinates of a point's place, `(ns, ew)`.
#[must_use]
pub fn coords_of(p: &Value) -> Option<(f64, f64)> {
    let at = p.get("position");
    Some((at.get("ns").as_f64()?, at.get("ew").as_f64()?))
}

/// The value of `step` added where the character stands, `here`.
#[must_use]
pub fn step_value(step: &Step, here: &Position) -> Value {
    let p = Value::map().with("position", place_value(here));
    match step {
        Step::Point => p.with("kind", "point"),
        Step::Checkpoint => p.with("kind", "checkpoint"),
        Step::Portal { name, class, exit } => p
            .with("kind", "portal")
            .with("name", name.as_str())
            .with("class", i64::from(*class))
            .with("exit", place_value(exit)),
        Step::Recall(spell) => p.with("kind", "recall").with("spell", i64::from(*spell)),
        Step::Item(name) => p.with("kind", "use_item").with("name", name.as_str()),
        Step::Pause(ms) => p
            .with("kind", "pause")
            .with("ms", i64::from((*ms).min(PAUSE_MOST))),
        Step::Chat(text) => p
            .with("kind", "chat")
            .with("text", text.replace(['\r', '\n'], " ")),
        Step::Jump { heading, ms, shift } => p
            .with("kind", "jump")
            .with("heading", tenth_degrees(*heading))
            .with("shift", *shift)
            .with("ms", f64::from((*ms).min(1000))),
        Step::Vendor { id, name } => p
            .with("kind", "vendor")
            .with("id", i64::from(*id))
            .with("name", name.as_str()),
        Step::Npc { name, class, npc } => p
            .with("kind", "use_npc")
            .with("name", name.as_str())
            .with("class", i64::from(*class))
            .with("at", place_value(npc)),
    }
}

/// `point` with the dungeon cell of `at` kept beside its map coordinates, so the route reads it
/// as being in that dungeon. Route files keep no cell.
fn in_its_cell(point: Value, at: &Position) -> Value {
    if at.cell.0 & 0xFFFF < 0x0100 {
        return point;
    }
    let position = point.get("position").clone().with("cell", at.cell.0);
    point.with("position", position)
}

/// The first "Route N.nav" that `dir` has no file of (RynthAi's `SaveRoute` for a route never
/// saved).
fn unused_route_name(dir: &Path) -> String {
    (1..)
        .map(|n| format!("Route {n}.nav"))
        .find(|f| !pyreal_client_runtime::platform::files::exists(&dir.join(f)))
        .unwrap_or_else(|| "Route.nav".into())
}

/// A heading as a jump step keeps it: 0 to 360, to a tenth of a degree (RynthAi's
/// `Math.Round(NormalizeDegrees(heading), 1)`).
#[must_use]
pub fn tenth_degrees(heading: f64) -> f64 {
    let h = (heading.rem_euclid(360.0) * 10.0).round() / 10.0;
    if h >= 360.0 {
        0.0
    } else {
        h
    }
}

/// The route's end, as the window names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// Walked once (VTank's once, 4).
    Once,
    /// Starts over (circular, 1).
    Loop,
    /// Turns back at each end (linear, 2).
    BackAndForth,
    /// A follow route: no points, a player to follow (3).
    Follow,
}

impl End {
    #[must_use]
    pub fn of(route: &Value) -> Self {
        match route.get("kind").as_str() {
            Some("circular") => Self::Loop,
            Some("linear") => Self::BackAndForth,
            Some("follow") => Self::Follow,
            _ => Self::Once,
        }
    }

    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Once => "once",
            Self::Loop => "circular",
            Self::BackAndForth => "linear",
            Self::Follow => "follow",
        }
    }
}

/// A jump step added while recording: no point is taken until the character has landed
/// (RynthAi's `NavBreadcrumbTracker.HoldingForJump`).
#[derive(Debug, Clone, Copy, Default)]
struct JumpHold {
    /// When the hold began, seconds; `None` until the next frame.
    at: Option<f64>,
    /// Since when the height has held still.
    still_since: Option<f64>,
    last_z: Option<f64>,
}

/// A recording under way.
#[derive(Debug, Clone, Default)]
struct Recording {
    /// Where the last point was taken; `None` takes the next at once.
    last_point: Option<Position>,
    /// Where the character stood at the last frame.
    last_seen: Option<Position>,
    /// The last portal selected in the game, and when, for a teleport after it.
    portal: Option<(Picked, f64)>,
    /// In portal space since the last frame.
    in_space: bool,
    /// A jump step just added.
    jump: Option<JumpHold>,
    /// Points taken.
    taken: usize,
    /// Points taken since the file was last written.
    since_save: usize,
}

/// One breadcrumb: where the character was, and whether a teleport came just before it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crumb {
    pub at: Position,
    pub after_teleport: bool,
}

/// What Undo puts back, edit by edit as RynthAi's Nav panel does (its Undo for the delete
/// buttons and Clear): the steps an edit took out go back where they were in the route as it
/// is now, so later edits stay.
#[derive(Debug, Clone)]
enum Undo {
    /// Steps taken out: each with its place in the route then, its number and itself.
    Removed(Vec<(usize, u64, Value)>),
    /// A step added on a map.
    Added(u64),
    /// A step moved on a map, and the place it had.
    Moved(u64, Value),
}

/// The route open in the Navigation window.
#[derive(Debug, Clone)]
pub struct RouteEdit {
    /// The file in the routes folder it was opened from or saved as; `None` for a new route.
    pub file: Option<String>,
    /// It is the route to the waypoint, which Hunting a route follows with no file.
    pub to_waypoint: bool,
    route: Value,
    /// The text the file is in, kept when it is written.
    encoding: Encoding,
    /// The file was read only in part: a copy is kept before it is written over.
    part: bool,
    ids: Vec<u64>,
    next_id: u64,
    /// Changed since it was opened or saved.
    pub dirty: bool,
    undo: Option<Undo>,
    /// The last thing an edit said, for the window.
    pub said: Option<String>,
    recording: Option<Recording>,
    /// Metres between recorded points (RynthAi's Record Spacing).
    pub spacing: f32,
    /// A teleport while recording adds a step for the portal used before it (RynthAi's Record
    /// Portals).
    pub record_portals: bool,
    /// The wait after a recorded portal step, milliseconds; 0 adds none.
    pub portal_pause_ms: u32,
    /// The breadcrumb trail is kept and drawn (RynthAi's Track Breadcrumbs); off until turned on.
    pub crumbs_on: bool,
    /// Metres between two breadcrumbs.
    pub crumb_spacing: f32,
    /// The most breadcrumbs kept.
    pub crumbs_most: usize,
    crumbs: Vec<Crumb>,
    crumb_break: bool,
    crumb_last: Option<Position>,
    /// Lines for chat: what a recording did, as RynthAi says it there.
    pub told: Vec<String>,
    /// A recording asks for its route's file to be written: every few points and at its end.
    pub save_due: bool,
}

/// The recording and breadcrumb settings kept in the character's `[routes]`, as the settings
/// window reads and changes them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RouteRecording {
    /// A teleport while recording adds a step for the portal used before it.
    pub record_portals: bool,
    /// The wait after a recorded portal step, milliseconds.
    pub portal_pause_ms: u32,
    /// Metres between two breadcrumbs.
    pub crumb_spacing: f32,
    /// The most breadcrumbs kept.
    pub crumbs_most: u32,
}

impl Default for RouteEdit {
    fn default() -> Self {
        Self {
            file: None,
            to_waypoint: false,
            route: empty(End::Loop),
            encoding: Encoding::Utf8,
            part: false,
            ids: Vec::new(),
            next_id: 1,
            dirty: false,
            undo: None,
            said: None,
            recording: None,
            spacing: SPACING_DEFAULT,
            record_portals: true,
            portal_pause_ms: PORTAL_PAUSE_MS,
            crumbs_on: false,
            crumb_spacing: CRUMB_SPACING_DEFAULT,
            crumbs_most: CRUMBS_MOST_DEFAULT,
            crumbs: Vec::new(),
            crumb_break: true,
            crumb_last: None,
            told: Vec::new(),
            save_due: false,
        }
    }
}

fn empty(end: End) -> Value {
    Value::map()
        .with("kind", end.word())
        .with("points", Value::List(Vec::new()))
}

/// The name a route is shown by: its file's without `.nav`.
#[must_use]
pub fn shown_name(file: &str) -> &str {
    file.strip_suffix(".nav")
        .or_else(|| file.strip_suffix(".NAV"))
        .unwrap_or(file)
}

/// A file name for `name` typed by the player: `.nav` added, and no folder or character a file
/// name can't hold.
///
/// # Errors
/// Nothing is left of it.
pub fn file_name(name: &str) -> Result<String, String> {
    let cleaned: String = name
        .trim()
        .chars()
        .filter(|c: &char| {
            !matches!(*c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control()
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').trim();
    let stem = shown_name(cleaned).trim();
    if stem.is_empty() {
        return Err("Give the route a name.".into());
    }
    Ok(format!("{stem}.nav"))
}

impl RouteEdit {
    /// The route as a value, as a `.nav` file is written from.
    #[must_use]
    pub const fn value(&self) -> &Value {
        &self.route
    }

    /// Its points.
    #[must_use]
    pub fn points(&self) -> &[Value] {
        self.route.get("points").as_list().unwrap_or_default()
    }

    /// Each point's number, in order.
    #[must_use]
    pub fn ids(&self) -> &[u64] {
        &self.ids
    }

    #[must_use]
    pub fn end(&self) -> End {
        End::of(&self.route)
    }

    /// The place of the point numbered `id`.
    #[must_use]
    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.ids.iter().position(|i| *i == id)
    }

    /// The name shown for it.
    #[must_use]
    pub fn name(&self) -> String {
        match (&self.file, self.to_waypoint) {
            (Some(f), _) => shown_name(f).to_owned(),
            (None, true) => TO_WAYPOINT.to_owned(),
            (None, false) => "New route".to_owned(),
        }
    }

    /// Whether the last delete, clear, simplify or edit on the map can be undone.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        match &self.undo {
            Some(Undo::Removed(gone)) => !gone.is_empty(),
            Some(Undo::Added(id) | Undo::Moved(id, _)) => self.index_of(*id).is_some(),
            None => false,
        }
    }

    fn points_mut(&mut self) -> &mut Vec<Value> {
        if !matches!(self.route.get("points"), Value::List(_)) {
            self.route = std::mem::take(&mut self.route).with("points", Value::List(Vec::new()));
        }
        let Value::Map(m) = &mut self.route else {
            unreachable!("`with` makes a map")
        };
        match m.get_mut("points") {
            Some(Value::List(l)) => l,
            _ => unreachable!("the points list was just made"),
        }
    }

    fn fresh_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn number_all(&mut self) {
        let n = u64::try_from(self.points().len()).unwrap_or(0);
        let start = self.next_id;
        self.ids = (start..start + n).collect();
        self.next_id = start + n;
    }

    /// The points whose `keep` is false taken out, kept for Undo with their places (RynthAi's
    /// `RememberNavDelete`). How many went.
    fn take_out(&mut self, keep: &[bool]) -> usize {
        let gone: Vec<(usize, u64, Value)> = keep
            .iter()
            .enumerate()
            .filter(|(_, k)| !**k)
            .filter_map(|(i, _)| Some((i, *self.ids.get(i)?, self.points().get(i)?.clone())))
            .collect();
        if gone.is_empty() {
            return 0;
        }
        let n = gone.len();
        self.undo = Some(Undo::Removed(gone));
        let mut it = keep.iter();
        self.points_mut().retain(|_| *it.next().unwrap_or(&true));
        let mut it = keep.iter();
        self.ids.retain(|_| *it.next().unwrap_or(&true));
        n
    }

    fn changed(&mut self, said: impl Into<String>) {
        self.dirty = true;
        self.said = Some(said.into());
    }

    /// A new route, with nothing in it, walked once and not saved (RynthAi's `newRoute`).
    pub fn new_route(&mut self) {
        self.file = None;
        self.to_waypoint = false;
        self.route = empty(End::Once);
        self.ids.clear();
        self.dirty = false;
        self.undo = None;
        self.said = Some(
            "This new route is empty and not saved. Add steps, or press Record and walk it.".into(),
        );
    }

    /// A new route of plain points at `places`, walked as `end` and not saved, in place of the
    /// one open: the file that was open is not changed (RynthAi's `TrailToRoute`).
    pub fn new_route_of(&mut self, places: &[Position], end: End) {
        let places: Vec<(Position, bool)> = places.iter().map(|p| (*p, false)).collect();
        self.new_route_of_doorways(&places, end);
    }

    /// A new route of plain points at `places` (a dungeon's patrol lap), those marked doorways
    /// walked tight, walked as `end` and not saved, in place of the one open.
    pub fn new_route_of_doorways(&mut self, places: &[(Position, bool)], end: End) {
        self.record(false);
        self.file = None;
        self.to_waypoint = false;
        self.route = empty(end);
        *self.points_mut() = places
            .iter()
            .map(|(p, doorway)| {
                let v = step_value(&Step::Point, p);
                if *doorway {
                    v.with("doorway", true)
                } else {
                    v
                }
            })
            .collect();
        self.number_all();
        self.dirty = true;
        self.undo = None;
    }

    /// A new route of `steps`, each at its place, walked as `end` and not saved, in place of the
    /// one open: the file that was open is not changed. The route to the waypoint when
    /// `to_waypoint`, which has nothing to save until it is changed.
    pub fn new_route_of_steps(&mut self, steps: &[(Step, Position)], end: End, to_waypoint: bool) {
        self.record(false);
        self.file = None;
        self.to_waypoint = to_waypoint;
        self.route = empty(end);
        *self.points_mut() = steps
            .iter()
            .map(|(s, p)| in_its_cell(step_value(s, p), p))
            .collect();
        self.number_all();
        self.dirty = !to_waypoint;
        self.undo = None;
    }

    /// The route read from `text`, as the file `file`.
    ///
    /// # Errors
    /// The file is not a route.
    pub fn open_text(&mut self, file: &str, text: &str) -> Result<(), String> {
        let route = crate::navfile::parse(text).map_err(|e| format!("{file}: {e}"))?;
        self.file = Some(file.to_owned());
        self.to_waypoint = false;
        // What stopped the reading short is said, as RynthAi's LoadWarning is.
        self.said = route.get("warning").as_str().map(str::to_owned);
        self.part = self.said.is_some();
        self.route = route;
        self.encoding = Encoding::Utf8;
        self.number_all();
        self.dirty = false;
        self.undo = None;
        Ok(())
    }

    /// The route file `file` in `dir`, opened.
    ///
    /// # Errors
    /// It can't be read or is not a route.
    pub fn open_file(&mut self, dir: &Path, file: &str) -> Result<(), String> {
        let bytes = pyreal_client_runtime::platform::files::read(&dir.join(file))
            .map_err(|e| format!("{file} could not be read: {e}"))?;
        let (text, encoding) = decode(&bytes);
        self.open_text(file, &text)?;
        self.encoding = encoding;
        Ok(())
    }

    /// Writes `text` as `file` in `dir`; the file a route was read from in part is kept first, as
    /// `<file>.bak`.
    fn put(&mut self, dir: &Path, file: &str, text: &str) -> Result<(), String> {
        let path = dir.join(file);
        if self.part && self.file.as_deref() == Some(file) {
            if let Ok(old) = pyreal_client_runtime::platform::files::read(&path) {
                super::files::layout::write_file(&dir.join(format!("{file}.bak")), &old)?;
            }
        }
        super::files::layout::write_file(&path, &encode(text, self.encoding))?;
        self.part = false;
        Ok(())
    }

    /// The route's text, as it is saved.
    ///
    /// # Errors
    /// A point lacks a field its kind needs.
    pub fn text(&self) -> Result<String, String> {
        super::files::nav::write(&self.route)
    }

    /// Saved in `dir` as `file`; with `None`, the file it was opened from, or for a new route
    /// the first "Route N" no route has (RynthAi's `SaveRoute`).
    ///
    /// # Errors
    /// A new route with nothing in it, or the file could not be written.
    pub fn save(&mut self, dir: &Path, file: Option<&str>) -> Result<String, String> {
        let file = match (file, &self.file) {
            (Some(f), _) => file_name(f)?,
            (None, Some(f)) => f.clone(),
            (None, None) => {
                if self.points().is_empty() {
                    return Err("No waypoints to save.".into());
                }
                unused_route_name(dir)
            }
        };
        let text = self.text()?;
        self.put(dir, &file, &text)?;
        self.file = Some(file.clone());
        self.to_waypoint = false;
        self.dirty = false;
        let n = self.points().len();
        self.said = Some(format!(
            "Saved {n} {} to {file}.",
            if n == 1 { "waypoint" } else { "waypoints" }
        ));
        Ok(file)
    }

    /// The route written to its file after an edit, saying nothing (RynthAi's
    /// `TryAutoSaveNav`): a new route with no file is left until it is saved.
    ///
    /// # Errors
    /// The file could not be written.
    pub fn write_back(&mut self, dir: &Path) -> Result<(), String> {
        let Some(file) = self.file.clone() else {
            return Ok(());
        };
        let text = self.text()?;
        self.put(dir, &file, &text)?;
        self.dirty = false;
        Ok(())
    }

    /// The route's end.
    pub fn set_end(&mut self, end: End) {
        if end == End::Follow || self.end() == End::Follow || self.end() == end {
            return;
        }
        self.route = std::mem::take(&mut self.route).with("kind", end.word());
        self.changed(match end {
            End::Once => "Walked once: it stops at the last step.",
            End::Loop => "A loop: after the last step it starts over.",
            _ => "There and back: it turns back at each end.",
        });
    }

    fn slot(&self, at: At) -> usize {
        let n = self.points().len();
        match at {
            At::End => n,
            At::Before(id) => self.index_of(id).unwrap_or(n),
            At::After(id) => self.index_of(id).map_or(n, |i| i + 1),
        }
    }

    /// `step` added at `at`, where the character stands at `here`: its number.
    ///
    /// # Errors
    /// A follow route has no steps.
    pub fn add(&mut self, step: &Step, here: &Position, at: At) -> Result<u64, String> {
        if self.end() == End::Follow {
            return Err("A follow route has no steps to add to.".into());
        }
        let i = self.slot(at);
        let v = step_value(step, here);
        let words = step_words(&v).0;
        let id = self.fresh_id();
        self.points_mut().insert(i, v);
        self.ids.insert(i, id);
        self.changed(format!("Added step {}: {words}.", i + 1));
        if matches!(step, Step::Jump { .. }) {
            if let Some(r) = self.recording.as_mut() {
                r.jump = Some(JumpHold::default());
            }
        }
        Ok(id)
    }

    /// The points numbered `ids` taken out (RynthAi's `deletePoints`). Undo puts them back.
    pub fn remove(&mut self, ids: &[u64]) {
        let keep: Vec<bool> = self.ids.iter().map(|i| !ids.contains(i)).collect();
        let first = keep.iter().position(|k| !*k).map_or(0, |i| i + 1);
        let gone = self.take_out(&keep);
        if gone == 0 {
            return;
        }
        self.changed(if gone == 1 {
            format!("Deleted step {first}.")
        } else {
            format!("Deleted {gone} steps.")
        });
    }

    /// Each point numbered `ids` moved one place up (`delta` below 0) or down, in the order
    /// RynthAi's `NavRouteEditing.Move` takes them: a point keeps its place when the edge, or
    /// another point being moved, is next to it that way.
    pub fn move_by(&mut self, ids: &[u64], delta: i32) {
        let sel: Vec<bool> = self.ids.iter().map(|i| ids.contains(i)).collect();
        if !sel.contains(&true) || delta == 0 {
            return;
        }
        let mut sel = sel;
        let n = sel.len();
        if delta < 0 {
            for i in 1..n {
                if sel[i] && !sel[i - 1] {
                    self.swap(i - 1, i);
                    sel.swap(i - 1, i);
                }
            }
        } else {
            for i in (0..n.saturating_sub(1)).rev() {
                if sel[i] && !sel[i + 1] {
                    self.swap(i, i + 1);
                    sel.swap(i, i + 1);
                }
            }
        }
        let first = sel.iter().position(|s| *s).unwrap_or(0);
        self.changed(format!("Moved to step {}.", first + 1));
    }

    fn swap(&mut self, a: usize, b: usize) {
        self.points_mut().swap(a, b);
        self.ids.swap(a, b);
    }

    /// Each point numbered `ids` copied, the copy right after it (RynthAi's
    /// `NavRouteEditing.Duplicate`).
    pub fn duplicate(&mut self, ids: &[u64]) {
        let pts = self.points().to_vec();
        let old_ids = self.ids.clone();
        let mut points = Vec::with_capacity(pts.len());
        let mut new_ids = Vec::with_capacity(pts.len());
        let mut copies = 0usize;
        for (p, id) in pts.into_iter().zip(old_ids) {
            let copy = ids.contains(&id).then(|| p.clone());
            points.push(p);
            new_ids.push(id);
            if let Some(c) = copy {
                let fresh = self.fresh_id();
                points.push(c);
                new_ids.push(fresh);
                copies += 1;
            }
        }
        if copies == 0 {
            return;
        }
        *self.points_mut() = points;
        self.ids = new_ids;
        self.changed(if copies == 1 {
            "Duplicated 1 step.".to_owned()
        } else {
            format!("Duplicated {copies} steps.")
        });
    }

    fn with_point(&mut self, id: u64, f: impl FnOnce(Value) -> Value, said: String) -> bool {
        let Some(i) = self.index_of(id) else {
            return false;
        };
        let p = std::mem::take(&mut self.points_mut()[i]);
        self.points_mut()[i] = f(p);
        self.changed(said);
        true
    }

    /// The point numbered `id` moved to `here`.
    pub fn move_to(&mut self, id: u64, here: &Position) {
        let i = self.index_of(id).map_or(0, |i| i + 1);
        self.with_point(
            id,
            |p| p.with("position", place_value(here)),
            format!("Step {i} moved to where you stand."),
        );
    }

    /// A waypoint at `place`, a spot picked on a map, added at `at`: its number. Undo takes it
    /// out again.
    ///
    /// # Errors
    /// A follow route has no steps.
    pub fn add_on_map(&mut self, place: &Position, at: At) -> Result<u64, String> {
        let id = self.add(&Step::Point, place, at)?;
        self.undo = Some(Undo::Added(id));
        Ok(id)
    }

    /// The point numbered `id` moved to `place`, a spot picked on a map. Everything else the step
    /// holds is kept. Undo puts it back where it was.
    pub fn move_on_map(&mut self, id: u64, place: &Position) {
        let Some(i) = self.index_of(id) else {
            return;
        };
        let was = self.points()[i].get("position").clone();
        self.with_point(
            id,
            |p| p.with("position", place_value(place)),
            format!("Step {} moved.", i + 1),
        );
        self.undo = Some(Undo::Moved(id, was));
    }

    /// A chat step's line.
    pub fn set_chat(&mut self, id: u64, text: &str) {
        let text = text.replace(['\r', '\n'], " ");
        if text.trim().is_empty() {
            self.said = Some("A chat step needs a line to type.".into());
            return;
        }
        self.with_point(
            id,
            |p| p.with("text", text.trim()),
            "Changed the chat line.".into(),
        );
    }

    /// A wait step's length, milliseconds.
    pub fn set_pause(&mut self, id: u64, ms: u32) {
        let ms = ms.min(PAUSE_MOST);
        self.with_point(
            id,
            |p| p.with("ms", i64::from(ms)),
            format!("Waits {}.", seconds_words(ms)),
        );
    }

    /// A jump step's facing (degrees), charge (milliseconds, at most a second) and walk
    /// (RynthAi's `setJump`).
    pub fn set_jump(&mut self, id: u64, heading: f64, ms: u32, shift: bool) {
        let Some(i) = self.index_of(id) else {
            return;
        };
        if Kind::of(&self.points()[i]) != Kind::Jump {
            return;
        }
        let heading = tenth_degrees(heading);
        let ms = ms.min(1000);
        self.with_point(
            id,
            |p| {
                p.with("heading", heading)
                    .with("ms", f64::from(ms))
                    .with("shift", shift)
            },
            format!(
                "Step {}: {}.",
                i + 1,
                jump_words(heading, f64::from(ms), shift)
            ),
        );
    }

    /// A jump step facing `heading`, the way the character faces ("Mine"), its charge and walk
    /// kept.
    pub fn set_jump_facing(&mut self, id: u64, heading: f64) {
        let Some(p) = self.index_of(id).map(|i| self.points()[i].clone()) else {
            return;
        };
        let ms = p.get("ms").as_f64().unwrap_or(f64::from(JUMP_MS));
        let ms = u32::try_from(pyreal_primitives::num::to_i64_f64(
            ms.round().clamp(0.0, 1000.0),
        ))
        .unwrap_or(JUMP_MS);
        self.set_jump(id, heading, ms, p.get("shift").as_bool() == Some(true));
    }

    /// A recall step's spell.
    pub fn set_recall(&mut self, id: u64, spell: u32) {
        self.with_point(
            id,
            |p| p.with("spell", i64::from(spell)),
            "Changed the recall.".into(),
        );
    }

    /// The route the other way round.
    pub fn reverse(&mut self) {
        if self.points().len() < 2 {
            return;
        }
        self.points_mut().reverse();
        self.ids.reverse();
        self.changed("Reversed: the last step is now the first.");
    }

    /// RynthAi's Simplify (`NavRouteEditing.Simplify`): Douglas-Peucker over each run of
    /// consecutive waypoints, taking out those that lie within `metres` (0.2 to 10) of the line
    /// kept. Every other kind of step ends a run and stays, so do a run's two ends, and so does
    /// the step numbered `keep` (the one walked to next). Undo puts them back.
    pub fn simplify(&mut self, metres: f32, keep: Option<u64>) {
        let tol = f64::from(if metres.is_finite() {
            metres.clamp(SIMPLIFY.0, SIMPLIFY.1)
        } else {
            1.0
        });
        let pts: Vec<Value> = self.points().to_vec();
        let at: Vec<Option<(f64, f64)>> = pts
            .iter()
            .map(|p| (Kind::of(p) == Kind::Point).then(|| coords_of(p)).flatten())
            .collect();
        let mut drop = vec![false; pts.len()];
        let mut run: Option<usize> = None;
        for i in 0..=pts.len() {
            let point = at.get(i).copied().flatten().is_some();
            match (point, run) {
                (true, None) => run = Some(i),
                (false, Some(first)) => {
                    if i - 1 - first >= 2 {
                        douglas_peucker(&at, first, i - 1, tol, &mut drop);
                    }
                    run = None;
                }
                _ => {}
            }
        }
        if let Some(k) = keep.and_then(|id| self.index_of(id)) {
            drop[k] = false;
        }
        let keep: Vec<bool> = drop.iter().map(|d| !*d).collect();
        let gone = self.take_out(&keep);
        let tol_words = metres_words(tol);
        self.said = Some(format!(
            "Simplify at {tol_words} took out {gone} {}.",
            if gone == 1 { "point" } else { "points" }
        ));
        if gone > 0 {
            self.dirty = true;
        }
    }

    /// Every step taken out. Undo puts them back.
    pub fn clear(&mut self) {
        let keep = vec![false; self.points().len()];
        let gone = self.take_out(&keep);
        if gone > 0 {
            self.changed("Cleared every step.");
        }
    }

    /// The last edit put back (RynthAi's `UndoNavDelete`): steps taken out go back where they
    /// were, lowest first, so each lands in its place; a step added on a map goes again; a step
    /// moved on a map goes back.
    pub fn undo(&mut self) {
        if !self.can_undo() {
            self.said = Some("Nothing to undo.".into());
            return;
        }
        match self.undo.take() {
            Some(Undo::Removed(gone)) => {
                for (i, id, v) in &gone {
                    let at = (*i).min(self.points().len());
                    self.points_mut().insert(at, v.clone());
                    self.ids.insert(at, *id);
                }
                self.changed(if gone.len() == 1 {
                    format!("Step {} is back.", gone[0].0 + 1)
                } else {
                    format!("{} steps are back.", gone.len())
                });
            }
            Some(Undo::Added(id)) => {
                if let Some(i) = self.index_of(id) {
                    self.points_mut().remove(i);
                    self.ids.remove(i);
                    self.changed(format!("Took out step {} again.", i + 1));
                }
            }
            Some(Undo::Moved(id, was)) => {
                let i = self.index_of(id).map_or(0, |i| i + 1);
                self.with_point(
                    id,
                    |p| p.with("position", was),
                    format!("Step {i} is back where it was."),
                );
            }
            None => {}
        }
    }

    // ── Recording ──

    #[must_use]
    pub fn recording(&self) -> Option<usize> {
        self.recording.as_ref().map(|r| r.taken)
    }

    /// Start or stop recording: points at the end, every [`Self::spacing`] metres, and a portal
    /// step for a portal gone through. Stopping writes the route's file, as RynthAi's
    /// `StopRecordingSession` does.
    pub fn record(&mut self, on: bool) {
        if on == self.recording.is_some() {
            return;
        }
        if on && self.end() == End::Follow {
            self.said = Some("A follow route has no steps to record.".into());
            return;
        }
        if on {
            self.recording = Some(Recording::default());
            self.said =
                Some("Recording is on. Walk the route, and points are added for you.".into());
        } else if let Some(r) = self.recording.take() {
            let added = match r.taken {
                1 => "1 waypoint added".to_owned(),
                n => format!("{n} waypoints added"),
            };
            let line = if self.file.is_some() {
                self.save_due = true;
                format!("Recording stopped with {added}, and the route is saved.")
            } else {
                format!("Recording stopped with {added}. Save the route under a name to keep it.")
            };
            self.said = Some(line.clone());
            self.told.push(line);
        }
    }

    /// The spacing set, metres.
    pub fn set_spacing(&mut self, metres: f32) {
        if metres.is_finite() {
            self.spacing = metres.clamp(SPACING.0, SPACING.1);
        }
    }

    /// The breadcrumbs' spacing (metres) and how many are kept, as RynthAi clamps them.
    pub fn set_crumb_options(&mut self, metres: f32, most: usize) {
        self.crumb_spacing = if metres.is_finite() {
            metres.clamp(CRUMB_SPACING.0, CRUMB_SPACING.1)
        } else {
            CRUMB_SPACING_DEFAULT
        };
        self.crumbs_most = most.clamp(CRUMBS_MOST.0, CRUMBS_MOST.1);
        if self.crumbs.len() > self.crumbs_most {
            let over = self.crumbs.len() - self.crumbs_most;
            self.crumbs.drain(..over);
            if let Some(c) = self.crumbs.first_mut() {
                c.after_teleport = true;
            }
        }
    }

    /// The recording and breadcrumb settings as they are.
    #[must_use]
    pub fn recording_settings(&self) -> RouteRecording {
        RouteRecording {
            record_portals: self.record_portals,
            portal_pause_ms: self.portal_pause_ms,
            crumb_spacing: self.crumb_spacing,
            crumbs_most: u32::try_from(self.crumbs_most).unwrap_or(u32::MAX),
        }
    }

    /// The recording and breadcrumb settings `s` put in force.
    pub fn set_recording_settings(&mut self, s: RouteRecording) {
        self.set_portal_options(s.record_portals, s.portal_pause_ms);
        self.set_crumb_options(
            s.crumb_spacing,
            usize::try_from(s.crumbs_most).unwrap_or(usize::MAX),
        );
    }

    /// Whether a recording adds portal steps, and the wait after one (milliseconds, to 30 s).
    pub fn set_portal_options(&mut self, on: bool, pause_ms: u32) {
        self.record_portals = on;
        self.portal_pause_ms = pause_ms.min(PORTAL_PAUSE_MOST);
    }

    /// A point taken by the recording, at the end (RynthAi's `AddRecorded`): every
    /// [`RECORD_SAVE_EVERY`] the route's file is to be written.
    fn take_point(&mut self, step: &Step, at: &Position) {
        let v = step_value(step, at);
        let id = self.fresh_id();
        self.points_mut().push(v);
        self.ids.push(id);
        self.dirty = true;
        if let Some(r) = self.recording.as_mut() {
            r.taken += 1;
            r.since_save += 1;
            if r.since_save >= RECORD_SAVE_EVERY {
                r.since_save = 0;
                if self.file.is_some() {
                    self.save_due = true;
                }
            }
        }
    }

    /// One frame of the character: where it stands, at `now` seconds; whether it is in portal
    /// space; the object selected in the game when it is a portal. Records and lays breadcrumbs
    /// (RynthAi's `NavBreadcrumbTracker.Tick`).
    pub fn frame(
        &mut self,
        here: &Position,
        now: f64,
        in_portal_space: bool,
        selected_portal: Option<Picked>,
    ) {
        self.crumb(here, in_portal_space);
        let (record_portals, pause, spacing) = (
            self.record_portals,
            self.portal_pause_ms,
            f64::from(self.spacing),
        );
        let Some(r) = self.recording.as_mut() else {
            return;
        };
        if in_portal_space {
            r.in_space = true;
            return;
        }
        // The portal selected last, refreshed about once a second (TrackPortalSelection).
        if let Some(p) = selected_portal {
            if r.portal.as_ref().is_none_or(|(_, at)| now - at >= 1.0) {
                r.portal = Some((p, now));
            }
        }
        let from = r.last_seen;
        let jumped = from.is_some_and(|l| places::ground_distance(&l, here) > TELEPORT);
        let teleported = (r.in_space || jumped) && from.is_some();
        r.in_space = false;
        r.last_seen = Some(*here);
        if teleported {
            // A portal used just before the jump: a step to use it where the character stood,
            // with the portal's own place, then a wait where it let out. The point where it let
            // out is taken at once.
            let portal = r
                .portal
                .take()
                .filter(|(_, at)| record_portals && now - at <= PORTAL_CREDIT)
                .map(|(p, _)| p);
            r.last_point = None;
            let from = from.unwrap_or(*here);
            match portal {
                Some(p) => {
                    let line = format!("Recording added a portal step for {}.", p.name);
                    let exit = p.at.unwrap_or(from);
                    self.take_point(
                        &Step::Portal {
                            name: p.name,
                            class: p.class,
                            exit,
                        },
                        &from,
                    );
                    if pause > 0 {
                        self.take_point(&Step::Pause(pause), here);
                    }
                    self.said = Some(line.clone());
                    self.told.push(line);
                }
                None => self.told.push(
                    "Recording saw a teleport. Add a portal or recall step for it if the route needs one."
                        .into(),
                ),
            }
        }
        let Some(r) = self.recording.as_mut() else {
            return;
        };
        if let Some(j) = r.jump.as_mut() {
            if holding_for_jump(j, here, now) {
                return;
            }
            r.jump = None;
            // The landing spot is taken at once.
            r.last_point = None;
        }
        if r.last_point
            .is_some_and(|l| places::ground_distance(&l, here) < spacing)
        {
            return;
        }
        r.last_point = Some(*here);
        self.take_point(&Step::Point, here);
    }

    // ── Breadcrumbs ──

    /// The breadcrumbs, oldest first.
    #[must_use]
    pub fn crumbs(&self) -> &[Crumb] {
        &self.crumbs
    }

    /// Breadcrumbs kept or not. Off, the trail stays as it is and is not lengthened; turned on
    /// again it goes on as a new stretch.
    pub fn set_crumbs(&mut self, on: bool) {
        self.crumbs_on = on;
        self.crumb_break = true;
    }

    pub fn clear_crumbs(&mut self) {
        self.crumbs.clear();
        self.crumb_break = true;
        self.crumb_last = None;
    }

    /// RynthAi's `SampleCrumb`: a crumb every [`Self::crumb_spacing`] metres, a teleport starting
    /// a new stretch, at most [`Self::crumbs_most`] kept.
    fn crumb(&mut self, here: &Position, in_portal_space: bool) {
        if in_portal_space || !self.crumbs_on {
            self.crumb_break = true;
            return;
        }
        if let Some(l) = self.crumb_last {
            if places::ground_distance(&l, here) > TELEPORT {
                self.crumb_break = true;
            }
        }
        if !self.crumb_break {
            if let Some(last) = self.crumbs.last() {
                if places::ground_distance(&last.at, here) < f64::from(self.crumb_spacing) {
                    self.crumb_last = Some(*here);
                    return;
                }
            }
        }
        let start = self.crumb_break || self.crumbs.is_empty();
        self.crumbs.push(Crumb {
            at: *here,
            after_teleport: start,
        });
        self.crumb_break = false;
        self.crumb_last = Some(*here);
        if self.crumbs.len() > self.crumbs_most {
            let over = self.crumbs.len() - self.crumbs_most;
            self.crumbs.drain(..over);
            if let Some(c) = self.crumbs.first_mut() {
                c.after_teleport = true;
            }
        }
    }

    /// The trail since the last teleport as places every [`Self::spacing`] metres, its last
    /// place always kept; the other way round for `back` (RynthAi's `TrailToPoints`).
    #[must_use]
    pub fn trail_places(&self, back: bool) -> Vec<Position> {
        let from = self
            .crumbs
            .iter()
            .rposition(|c| c.after_teleport)
            .unwrap_or(0);
        let trail = &self.crumbs[from.min(self.crumbs.len())..];
        let mut out: Vec<Position> = Vec::new();
        for (k, c) in trail.iter().enumerate() {
            let last = k + 1 == trail.len();
            if !last
                && out
                    .last()
                    .is_some_and(|l| places::ground_distance(l, &c.at) < f64::from(self.spacing))
            {
                continue;
            }
            out.push(c.at);
        }
        if back {
            out.reverse();
        }
        out
    }

    /// RynthAi's Snap to Path (`NavRouteEditing.TrySnapInsert`): the spot where the character
    /// stands, `here`, put on the nearest leg between two waypoints, with the height between
    /// theirs, inserted before the leg's far end. Its number.
    ///
    /// # Errors
    /// No leg between two waypoints, or the spot lies on a waypoint already.
    pub fn fit(&mut self, here: &Position) -> Result<u64, String> {
        if self.end() == End::Follow {
            return Err("A follow route has no steps to add to.".into());
        }
        let (Some((hns, hew)), pts) = (places::coords(here), self.points().to_vec()) else {
            return Err("Your place has no map coordinates.".into());
        };
        let mut best: Option<(f64, usize, f64)> = None;
        for i in 0..pts.len().saturating_sub(1) {
            if Kind::of(&pts[i]) != Kind::Point || Kind::of(&pts[i + 1]) != Kind::Point {
                continue;
            }
            let (Some(a), Some(b)) = (coords_of(&pts[i]), coords_of(&pts[i + 1])) else {
                continue;
            };
            let t = along(a, b, (hns, hew));
            let spot = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            let d = map_metres(spot, (hns, hew));
            if best.is_none_or(|(bd, _, _)| d < bd) {
                best = Some((d, i, t));
            }
        }
        let Some((_, leg, t)) = best else {
            return Err("The route has no leg between two waypoints to snap onto.".into());
        };
        let (pa, pb) = (pts[leg].get("position"), pts[leg + 1].get("position"));
        let lerp = |k: &str| {
            let a = pa.get(k).as_f64().unwrap_or(0.0);
            a + (pb.get(k).as_f64().unwrap_or(0.0) - a) * t
        };
        let spot = (lerp("ns"), lerp("ew"));
        let a = (
            pa.get("ns").as_f64().unwrap_or(0.0),
            pa.get("ew").as_f64().unwrap_or(0.0),
        );
        let b = (
            pb.get("ns").as_f64().unwrap_or(0.0),
            pb.get("ew").as_f64().unwrap_or(0.0),
        );
        if map_metres(spot, a) < SNAP_GAP || map_metres(spot, b) < SNAP_GAP {
            return Err(format!(
                "The nearest spot on the path is on step {} already.",
                if t < 0.5 { leg + 1 } else { leg + 2 }
            ));
        }
        let v = Value::map()
            .with(
                "position",
                Value::map()
                    .with("ns", spot.0)
                    .with("ew", spot.1)
                    .with("z", lerp("z")),
            )
            .with("kind", "point");
        let id = self.fresh_id();
        self.points_mut().insert(leg + 1, v);
        self.ids.insert(leg + 1, id);
        self.changed(format!("Put a point on the path at step {}.", leg + 2));
        Ok(id)
    }
}

/// How far along the leg from `a` to `b` the point nearest `p` lies, 0 to 1 (map coordinates).
fn along(a: (f64, f64), b: (f64, f64), p: (f64, f64)) -> f64 {
    let (vn, ve) = (b.0 - a.0, b.1 - a.1);
    let len2 = vn * vn + ve * ve;
    if len2 < 1e-12 {
        0.0
    } else {
        (((p.0 - a.0) * vn + (p.1 - a.1) * ve) / len2).clamp(0.0, 1.0)
    }
}

/// Metres between two map coordinates across the ground (RynthAi's `DistanceYards`).
fn map_metres(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt() * places::UNIT
}

/// RynthAi's `DouglasPeucker` over `at[first..=last]`, a stack in place of recursion so a long
/// recorded run can't run out of it.
fn douglas_peucker(
    at: &[Option<(f64, f64)>],
    first: usize,
    last: usize,
    tol: f64,
    drop: &mut [bool],
) {
    let mut stack = vec![(first, last)];
    while let Some((a, b)) = stack.pop() {
        if b - a < 2 {
            continue;
        }
        let (Some(pa), Some(pb)) = (at[a], at[b]) else {
            continue;
        };
        let mut far = (-1.0, a);
        for (i, p) in at.iter().enumerate().take(b).skip(a + 1) {
            let Some(p) = *p else { continue };
            let t = along(pa, pb, p);
            let d = map_metres(p, (pa.0 + (pb.0 - pa.0) * t, pa.1 + (pb.1 - pa.1) * t));
            if d > far.0 {
                far = (d, i);
            }
        }
        if far.0 > tol {
            stack.push((a, far.1));
            stack.push((far.1, b));
        } else {
            for d in drop.iter_mut().take(b).skip(a + 1) {
                *d = true;
            }
        }
    }
}

/// RynthAi's `HoldingForJump`: true while a jump just added holds the recording. The hold lasts
/// at least [`JUMP_HOLD_LEAST`], then until the height has held still for [`JUMP_LAND_STILL`],
/// and never past [`JUMP_HOLD_MOST`].
fn holding_for_jump(j: &mut JumpHold, here: &Position, now: f64) -> bool {
    let at = *j.at.get_or_insert(now);
    let z = places::global(here).2;
    let still = j.last_z.is_some_and(|l| (z - l).abs() < JUMP_STILL_M);
    j.last_z = Some(z);
    if !still {
        j.still_since = None;
    } else if j.still_since.is_none() {
        j.still_since = Some(now);
    }
    let since = now - at;
    let landed =
        since >= JUMP_HOLD_LEAST && j.still_since.is_some_and(|s| now - s >= JUMP_LAND_STILL);
    !landed && since < JUMP_HOLD_MOST
}

/// A distance in metres in words: "2 meters", "0.5 meters", "1 meter".
fn metres_words(m: f64) -> String {
    if (m - 1.0).abs() < 1e-9 {
        "1 meter".to_owned()
    } else if (m - m.round()).abs() < 1e-9 {
        format!("{m:.0} meters")
    } else {
        format!("{m:.1} meters")
    }
}

/// A jump in words: "jumps facing 90 degrees at 30 percent power, walking".
fn jump_words(heading: f64, ms: f64, shift: bool) -> String {
    format!(
        "jumps facing {heading:.0} degrees at {:.0} percent power{}",
        (ms / 10.0).clamp(0.0, 100.0),
        if shift { ", walking" } else { "" }
    )
}

/// A spot picked on a map: metres east and north of the world's south-west corner, and its
/// height; and the dungeon cell it is in, when that is known.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub east: f64,
    pub north: f64,
    pub up: f64,
    pub cell: Option<u32>,
}

impl Spot {
    /// The spot as a route can hold it: in its dungeon cell when it has one, else on the land.
    pub(super) fn place(self) -> Result<Position, String> {
        if let Some(cell) = self.cell.filter(|c| c & 0xFFFF >= 0x0100) {
            let (bx, by) = (f64::from(cell >> 24), f64::from((cell >> 16) & 0xFF));
            #[allow(clippy::cast_possible_truncation)]
            let local = |m: f64| m as f32;
            return Ok(Position::new(
                CellId(cell),
                Frame::new(
                    Vec3::new(
                        local(self.east - bx * places::BLOCK),
                        local(self.north - by * places::BLOCK),
                        local(self.up),
                    ),
                    Quat::IDENTITY,
                ),
            ));
        }
        places::from_coords(
            self.north / places::UNIT - places::ORIGIN,
            self.east / places::UNIT - places::ORIGIN,
            self.up,
        )
        .ok_or_else(|| "That spot is off the world's edge, so a route can't hold it.".to_owned())
    }
}

/// What the Navigation window asks of the route open in it.
#[derive(Debug, Clone, PartialEq)]
pub enum NavAsk {
    /// Follow (`HandleNavPanelCommand`): the fellowship's leader or one by name, or off.
    Follow(super::following::FollowAsk),
    /// A new, empty route.
    New,
    /// The route file of this name, opened and followed by Hunting a route.
    Open(String),
    /// Saved to its file.
    Save,
    /// Saved under this name, and followed. Refused when another route has the name.
    SaveAs(String),
    /// Saved under this name over the route that has it, whose old copy is kept in Deleted.
    SaveOver(String),
    /// Its file renamed.
    Rename(String),
    /// The route file of this name deleted.
    Delete(String),
    End(End),
    /// A step added where the character stands, at `At`.
    Add(NewStep, At),
    Remove(Vec<u64>),
    /// Moved this many places down (up when negative).
    Move(Vec<u64>, i32),
    Duplicate(Vec<u64>),
    /// The step moved to where the character stands.
    MoveToMe(u64),
    /// A waypoint at a spot picked on the Dungeon Map, at `At`.
    AddOnMap(Spot, At),
    /// The step moved to a spot picked on the Dungeon Map.
    MoveOnMap(u64, Spot),
    Chat(u64, String),
    /// A wait's length, milliseconds.
    Pause(u64, u32),
    /// A jump's facing (degrees), charge (milliseconds) and walk.
    Jump(u64, f64, u32, bool),
    /// A jump step facing the way the character faces (RynthAi's Mine).
    JumpMine(u64),
    /// The jump step tried where the character stands, as the route would jump it.
    TryJump(u64),
    Recall(u64, u32),
    Reverse,
    /// RynthAi's Simplify: waypoints within this many metres of the line kept taken out.
    Tidy(f32),
    Clear,
    Undo,
    Record(bool),
    /// Metres between recorded points.
    Spacing(f32),
    /// Hunting a route walks to this step next.
    GoTo(u64),
    /// Hunting a route goes on from the step nearest the character.
    Nearest,
    /// Hunting a route starts over at the first step.
    Restart,
    Crumbs(bool),
    ClearCrumbs,
    /// The route made from the breadcrumb trail; the other way round to walk back.
    TrailToRoute {
        back: bool,
    },
    /// The route made from the lap the Dungeon Patrol walks from where the character stands.
    DungeonRoute,
    /// A new route of these steps, each at its spot, walked once and not saved (Navigate's plan),
    /// with the window's line. The route to the waypoint when `to_waypoint`: Hunting a route
    /// follows it with no file, in place of Where to Hunt's route.
    NewRoute {
        steps: Vec<(PlannedStep, Spot)>,
        said: String,
        to_waypoint: bool,
    },
}

/// A step of a route made whole at once (Navigate's plan).
#[derive(Debug, Clone, PartialEq)]
pub enum PlannedStep {
    Point,
    /// Use the portal of this name, or talk to the person of it who sends the character on
    /// (`sender`); it lets out at `exit`.
    Portal {
        name: String,
        exit: Spot,
        sender: bool,
    },
    /// Cast this recall spell; it lands at `lands`, when the plan knows.
    Recall {
        spell: u32,
        lands: Option<Spot>,
    },
    /// Use this carried item, which sends the character by `recall`; it lands at `lands`.
    Item {
        name: String,
        recall: pyreal_navigation::Recall,
        lands: Spot,
    },
    Chat(String),
    /// A wait of this many milliseconds for a command recall, at the spot it lands on.
    Pause(u32),
}

/// A step the window adds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewStep {
    Point,
    Checkpoint,
    /// The portal selected in the game.
    Portal,
    Recall(u32),
    /// A wait of this many milliseconds.
    Pause(u32),
    Chat(String),
    /// A jump facing where the character faces, at 30 percent.
    Jump,
    /// A jump facing `heading` (where the character faces when `None`), charged `ms`
    /// milliseconds, walking with `shift` (RynthAi's `/ra nav addjump`).
    JumpAs {
        /// Tenths of a degree.
        heading: Option<u32>,
        ms: u32,
        shift: bool,
    },
    /// The vendor selected in the game.
    Vendor,
    /// The person selected in the game.
    Npc,
    /// A waypoint where the selected object stands.
    AtTarget,
    /// A waypoint where the character stands, fitted between the steps nearest it.
    Fitted,
}

/// A jump's charge when it is added, milliseconds (RynthAi's 30 percent).
pub const JUMP_MS: u32 = 300;

impl super::Native {
    /// Where the character stands, as a position.
    #[must_use]
    pub fn nav_here(&self) -> Option<Position> {
        self.world
            .obs
            .position
            .as_ref()
            .map(super::inventory::position_of)
    }

    /// The routes folder.
    fn nav_dir(&self) -> Result<std::path::PathBuf, String> {
        self.files
            .as_ref()
            .map(super::files::layout::Files::routes_dir)
            .ok_or_else(|| {
                "The RynthSuite folder is missing. Route operations are unavailable.".to_owned()
            })
    }

    /// Whether the route open is the one Hunting a route follows.
    #[must_use]
    pub fn nav_is_hunts(&self) -> bool {
        match (&self.route_edit.file, &self.where_to_hunt.route) {
            (Some(f), Some(r)) => f.eq_ignore_ascii_case(r) && self.engine.meta().is_none(),
            (None, None) => self.route_edit.to_waypoint && self.engine.meta().is_none(),
            _ => false,
        }
    }

    /// Whether Hunting a route walks the route to the waypoint: from Start until it comes to its
    /// end, gives up or is stopped. A pause, or a wait at a portal, is part of the walk.
    #[must_use]
    pub fn nav_walks_to_waypoint(&self) -> bool {
        self.route_edit.to_waypoint
            && self.nav_is_hunts()
            && self
                .engine
                .is_on(pyreal_plugin_api::BotFeature::CombatRoute)
            && !self.hunt.route_finished()
    }

    /// Hunting a route set to no route: the route it holds with no file behind it is dropped too
    /// (To Waypoint, a dungeon patrol's, a walk's), and To Waypoint's window route with it unless
    /// it was changed. The patrol stands down, so its Patrol key goes off.
    pub fn drop_route(&mut self) {
        if self.where_to_hunt.route.is_some() {
            return;
        }
        if self.route_edit.to_waypoint {
            if self.route_edit.dirty {
                self.route_edit.to_waypoint = false;
            } else {
                self.route_edit.new_route();
            }
            self.route_edit.said = Some("Navigation ended.".into());
        }
        let Some(route) = self.hunt.route() else {
            return;
        };
        if self
            .dun_patrol
            .route()
            .is_some_and(|r| std::sync::Arc::ptr_eq(r, &route))
        {
            self.dun_patrol.stand_down();
            self.set_patrol_flag(false);
        }
        self.hunt.set_route(None);
    }

    /// The object selected in the game, as the window last saw it.
    #[must_use]
    pub const fn nav_picked(&self) -> Option<&Picked> {
        self.nav_picked.as_ref()
    }

    /// Whether the rooms of the dungeon the character stands in are known, and so a route can be
    /// made from them at once.
    #[must_use]
    pub fn nav_rooms_known(&self) -> bool {
        self.nav_dungeon()
            .is_some_and(|d| self.rooms_found.contains_key(&d))
    }

    /// Whether the character stands indoors, where a route can be made of the rooms.
    #[must_use]
    pub fn nav_in_dungeon(&self) -> bool {
        self.nav_dungeon().is_some()
    }

    /// Whether a route from the dungeon's patrol is waited for.
    #[must_use]
    pub fn nav_rooms_waited(&self) -> bool {
        self.dun_routes.lap_waited()
    }

    /// The dungeon the character stands in, by landblock.
    fn nav_dungeon(&self) -> Option<u16> {
        self.world
            .obs
            .position
            .filter(pyreal_automation::Place::indoors)
            .and_then(|p| u16::try_from(p.cell >> 16).ok())
    }

    /// What the Navigation window asked, carried out; why not, in the window's line.
    pub fn nav_ask(&mut self, ask: NavAsk) {
        let _ = self.nav_try(ask);
    }

    /// [`Self::nav_ask`], with what the window's line says after it: the error when it was not
    /// done. An edit to a route with a file writes the file, as RynthAi's `TryAutoSaveNav` does.
    ///
    /// # Errors
    /// Why it was not done.
    pub fn nav_try(&mut self, ask: NavAsk) -> Result<String, String> {
        // The step walked to next, by its number, to keep it through the edit; Navigate's new
        // plan starts at its own first step.
        let next = if self.nav_is_hunts() && !matches!(ask, NavAsk::NewRoute { .. }) {
            self.hunt
                .next_point()
                .and_then(|i| self.route_edit.ids().get(i).copied().map(|id| (i, id)))
        } else {
            None
        };
        let before = self.route_edit.value().clone();
        let file = self.route_edit.file.clone();
        let was_dirty = self.route_edit.dirty;
        self.route_edit.said = None;
        let done = self.nav_carry(ask);
        if let Err(why) = &done {
            self.route_edit.said = Some(why.clone());
        }
        let edited = self.route_edit.value() != &before;
        if !edited && file.is_some() && self.route_edit.file == file {
            // An edit that changed nothing leaves nothing to save.
            self.route_edit.dirty &= was_dirty;
        }
        if (edited && self.route_edit.file == file && self.route_edit.dirty)
            || self.route_edit.save_due
        {
            self.nav_write_back();
        }
        if edited {
            // Another route opened starts where Hunting a route chooses.
            let next = next.filter(|_| self.route_edit.file == file);
            let keep = next.map(|(i, id)| {
                self.route_edit
                    .index_of(id)
                    .unwrap_or_else(|| i.min(self.route_edit.points().len().saturating_sub(1)))
            });
            self.nav_to_hunt(keep);
        }
        done.map(|()| self.route_edit.said.clone().unwrap_or_default())
    }

    /// The route open written to its file, when it has one; why not, in the window's line.
    fn nav_write_back(&mut self) {
        self.route_edit.save_due = false;
        let done = self
            .nav_dir()
            .and_then(|dir| self.route_edit.write_back(&dir));
        if let Err(why) = done {
            self.route_edit.said = Some(format!("The route could not be saved: {why}"));
        }
    }

    /// A recording under way stopped and written to its route's file, before another route takes
    /// the place of the one open.
    fn nav_end_recording(&mut self) -> Result<(), String> {
        self.route_edit.record(false);
        if std::mem::take(&mut self.route_edit.save_due) {
            let dir = self.nav_dir()?;
            self.route_edit
                .write_back(&dir)
                .map_err(|why| format!("The route could not be saved: {why}"))?;
        }
        Ok(())
    }

    fn nav_carry(&mut self, ask: NavAsk) -> Result<(), String> {
        const STAND: &str = "Your character is not in the world.";
        match ask {
            NavAsk::Follow(who) => {
                self.nav_panel_follow(who);
            }
            NavAsk::New => {
                self.nav_end_recording()?;
                self.route_edit.new_route();
            }
            NavAsk::Open(file) => {
                let dir = self.nav_dir()?;
                self.nav_end_recording()?;
                self.route_edit.open_file(&dir, &file)?;
                self.route_edit.said = Some(format!("Opened {}.", shown_name(&file)));
                self.nav_follow(&file);
            }
            NavAsk::Save => {
                let dir = self.nav_dir()?;
                let file = self.route_edit.save(&dir, None)?;
                self.nav_saved(&dir, &file);
                self.nav_follow(&file);
            }
            NavAsk::SaveAs(name) => {
                let dir = self.nav_dir()?;
                if let Some(other) = self.nav_other_route(&dir, &file_name(&name)?) {
                    return Err(format!(
                        "There is already a route {}. Choose Replace to write over it.",
                        shown_name(&other)
                    ));
                }
                let file = self.route_edit.save(&dir, Some(&name))?;
                self.nav_saved(&dir, &file);
                self.nav_follow(&file);
            }
            NavAsk::SaveOver(name) => {
                use super::files::named;
                let dir = self.nav_dir()?;
                let other = self.nav_other_route(&dir, &file_name(&name)?);
                // The route that has the name is written under the name it has.
                let name = other.clone().unwrap_or(name);
                // Nothing is written over until a route that can be saved is open.
                self.route_edit.text()?;
                let kept = match other {
                    Some(f) => {
                        named::copy_to_deleted(&dir.join(f), &named::stamp(self.clock.wall()))?
                    }
                    None => None,
                };
                let file = self.route_edit.save(&dir, Some(&name))?;
                self.nav_saved(&dir, &file);
                if kept.is_some() {
                    self.route_edit.said = Some(format!(
                        "Saved {}. The route it replaced is kept in the Deleted folder.",
                        shown_name(&file)
                    ));
                }
                self.nav_follow(&file);
            }
            NavAsk::Rename(name) => {
                let dir = self.nav_dir()?;
                let old = self
                    .route_edit
                    .file
                    .clone()
                    .ok_or("A new route has no file to rename: save it under a name.")?;
                // A route in a subfolder stays in it (RynthAi's TryProfileVerb rename).
                let new = match old.rsplit_once('/') {
                    Some((folder, _)) => format!("{folder}/{}", file_name(&name)?),
                    None => file_name(&name)?,
                };
                if new.eq_ignore_ascii_case(&old) {
                    return Ok(());
                }
                if super::hunt::route_names(&dir)
                    .iter()
                    .any(|n| n.eq_ignore_ascii_case(&new))
                {
                    return Err(format!("There is already a route {}.", shown_name(&new)));
                }
                let bytes = pyreal_client_runtime::platform::files::read(&dir.join(&old))
                    .map_err(|e| format!("{old} could not be read: {e}"))?;
                super::files::layout::write_file(&dir.join(&new), &bytes)?;
                pyreal_client_runtime::platform::files::remove_file(&dir.join(&old))
                    .map_err(|e| format!("{old} could not be removed: {e}"))?;
                self.route_edit.file = Some(new.clone());
                self.route_edit.said = Some(format!(
                    "Renamed {} to {}.",
                    shown_name(&old),
                    shown_name(&new)
                ));
                if self
                    .where_to_hunt
                    .route
                    .as_deref()
                    .is_some_and(|r| r.eq_ignore_ascii_case(&old))
                {
                    self.nav_follow(&new);
                }
            }
            NavAsk::Delete(file) => {
                let dir = self.nav_dir()?;
                pyreal_client_runtime::platform::files::remove_file(&dir.join(&file))
                    .map_err(|e| format!("{file} could not be deleted: {e}"))?;
                let mut said = format!("Deleted {}.", shown_name(&file));
                if self
                    .route_edit
                    .file
                    .as_deref()
                    .is_some_and(|f| f.eq_ignore_ascii_case(&file))
                {
                    // What it held stays open, unsaved, so Save As can keep it again.
                    self.route_edit.file = None;
                    self.route_edit.dirty = true;
                    said.push_str(" Its steps stay open here, unsaved.");
                }
                if self
                    .where_to_hunt
                    .route
                    .as_deref()
                    .is_some_and(|r| r.eq_ignore_ascii_case(&file))
                {
                    let mut w = self.where_to_hunt.clone();
                    w.route = None;
                    self.set_where_to_hunt(w);
                }
                self.route_edit.said = Some(said);
            }
            NavAsk::End(end) => self.route_edit.set_end(end),
            NavAsk::Add(step, at) => {
                let here = self.nav_here().ok_or(STAND)?;
                let step = match step {
                    NewStep::Fitted => return self.route_edit.fit(&here).map(|_| ()),
                    NewStep::AtTarget => {
                        let p = self
                            .nav_picked
                            .as_ref()
                            .and_then(|p| p.at)
                            .ok_or("Select something in the game first.")?;
                        return self.route_edit.add(&Step::Point, &p, at).map(|_| ());
                    }
                    s => self.nav_step(s)?,
                };
                self.route_edit.add(&step, &here, at)?;
            }
            NavAsk::Remove(ids) => self.route_edit.remove(&ids),
            NavAsk::Move(ids, delta) => self.route_edit.move_by(&ids, delta),
            NavAsk::Duplicate(ids) => self.route_edit.duplicate(&ids),
            NavAsk::MoveToMe(id) => {
                let here = self.nav_here().ok_or(STAND)?;
                self.route_edit.move_to(id, &here);
            }
            NavAsk::AddOnMap(spot, at) => {
                self.route_edit.add_on_map(&spot.place()?, at)?;
            }
            NavAsk::MoveOnMap(id, spot) => self.route_edit.move_on_map(id, &spot.place()?),
            NavAsk::Chat(id, text) => self.route_edit.set_chat(id, &text),
            NavAsk::Pause(id, ms) => self.route_edit.set_pause(id, ms),
            NavAsk::Jump(id, heading, ms, shift) => {
                self.route_edit.set_jump(id, heading, ms, shift)
            }
            NavAsk::JumpMine(id) => {
                let h = self.world.obs.heading.ok_or("Your facing is not known.")?;
                self.route_edit.set_jump_facing(id, f64::from(h));
            }
            NavAsk::TryJump(id) => {
                let p = self
                    .route_edit
                    .index_of(id)
                    .map(|i| self.route_edit.points()[i].clone())
                    .filter(|p| Kind::of(p) == Kind::Jump)
                    .ok_or("That step is not a jump.")?;
                let heading = p.get("heading").as_f64().unwrap_or(0.0);
                let ms = p.get("ms").as_f64().unwrap_or(f64::from(JUMP_MS));
                let shift = p.get("shift").as_bool() == Some(true);
                // RynthAi's Try jump: faced and jumped where the character stands.
                #[allow(clippy::cast_possible_truncation)]
                let jump = pyreal_automation::Action::command(
                    pyreal_automation::ActionKind::Move,
                    None,
                    super::Command::Jump {
                        heading: Some(heading as f32),
                        hold: (ms / 1000.0).clamp(0.0, 1.0) as f32,
                        walk: shift,
                    },
                    "trying a route's jump",
                );
                pyreal_automation::World::send(&mut self.world, &jump)?;
                self.route_edit.said = Some(format!(
                    "Trying the jump: {}.",
                    jump_words(heading, ms, shift)
                ));
            }
            NavAsk::Recall(id, spell) => self.route_edit.set_recall(id, spell),
            NavAsk::Reverse => self.route_edit.reverse(),
            NavAsk::Tidy(m) => {
                // The step walked to next stays (RynthAi keeps the active waypoint).
                let keep = if self.nav_is_hunts() {
                    self.hunt
                        .next_point()
                        .and_then(|i| self.route_edit.ids().get(i).copied())
                } else {
                    None
                };
                self.route_edit.simplify(m, keep);
            }
            NavAsk::Clear => self.route_edit.clear(),
            NavAsk::Undo => self.route_edit.undo(),
            NavAsk::Record(on) => self.route_edit.record(on),
            NavAsk::Spacing(m) => {
                self.route_edit.set_spacing(m);
                self.nav_settings_keep()?;
            }
            NavAsk::GoTo(id) => {
                let i = self.route_edit.index_of(id).ok_or("That step is gone.")?;
                self.nav_hunts_or_why()?;
                self.hunt.set_next(Some(i));
                self.route_edit.said = Some(format!("Goes to step {} next.", i + 1));
            }
            NavAsk::Nearest => {
                self.nav_hunts_or_why()?;
                self.hunt.set_next(None);
                self.route_edit.said = Some("Goes on from the step nearest you.".into());
            }
            NavAsk::Restart => {
                self.nav_hunts_or_why()?;
                self.hunt.restart();
                self.route_edit.said = Some("Starts over at step 1.".into());
            }
            NavAsk::Crumbs(on) => {
                self.route_edit.set_crumbs(on);
                self.nav_settings_keep()?;
            }
            NavAsk::ClearCrumbs => self.route_edit.clear_crumbs(),
            NavAsk::TrailToRoute { back } => {
                // RynthAi's TrailToRoute: a new route, walked once and not saved, so the file
                // that was open is not changed.
                let places = self.route_edit.trail_places(back);
                if places.len() < 2 {
                    return Err(if self.route_edit.crumbs_on {
                        "The trail is too short to make a route. Walk a while first.".into()
                    } else {
                        "No trail recorded. Type /ra navtrail on to enable Breadcrumbs, then walk the route.".into()
                    });
                }
                self.nav_end_recording()?;
                self.route_edit.new_route_of(&places, End::Once);
                self.route_edit.said = Some(format!(
                    "{} route made: {} points (unsaved).",
                    if back { "Backtrack" } else { "Trail" },
                    places.len()
                ));
            }
            NavAsk::NewRoute {
                steps,
                said,
                to_waypoint,
            } => {
                if to_waypoint {
                    self.trip.planned(&steps);
                } else {
                    self.trip.forget();
                }
                let steps = steps
                    .into_iter()
                    .map(|(step, at)| {
                        let step = match step {
                            PlannedStep::Point => Step::Point,
                            PlannedStep::Portal { name, exit, sender } => Step::Portal {
                                name,
                                class: if sender { NPC_CLASS } else { PORTAL_CLASS },
                                exit: exit.place()?,
                            },
                            PlannedStep::Recall { spell, .. } => Step::Recall(spell),
                            PlannedStep::Item { name, .. } => Step::Item(name),
                            PlannedStep::Chat(text) => Step::Chat(text),
                            PlannedStep::Pause(ms) => Step::Pause(ms),
                        };
                        Ok((step, at.place()?))
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                if steps.is_empty() {
                    return Err("The route has no steps.".into());
                }
                self.nav_end_recording()?;
                if to_waypoint && self.where_to_hunt.route.is_some() {
                    let mut w = self.where_to_hunt.clone();
                    w.route = None;
                    self.set_where_to_hunt(w);
                }
                self.route_edit
                    .new_route_of_steps(&steps, End::Once, to_waypoint);
                self.route_edit.said = Some(said);
            }
            NavAsk::DungeonRoute => {
                self.nav_dungeon()
                    .ok_or("Go into a dungeon to make a route of its patrol.")?;
                // The patrol's route takes the place of the one open once it is laid.
                self.keep_recording();
                self.nav_lap_wanted();
                self.route_edit.said = Some("Laying this dungeon's patrol…".into());
            }
        }
        Ok(())
    }

    /// The route file in `dir` that has the name `file`, when it is not the one open.
    fn nav_other_route(&self, dir: &Path, file: &str) -> Option<String> {
        if self
            .route_edit
            .file
            .as_deref()
            .is_some_and(|f| f.eq_ignore_ascii_case(file))
        {
            return None;
        }
        super::hunt::route_names(dir)
            .into_iter()
            .find(|n| n.eq_ignore_ascii_case(file))
    }

    /// Why Go Here Next and the like can't steer the hunt, if they can't.
    fn nav_hunts_or_why(&self) -> Result<(), String> {
        if self.engine.meta().is_some() {
            return Err("The meta chooses the route now.".into());
        }
        if self.nav_is_hunts() {
            Ok(())
        } else {
            Err("Save the route first: Hunting a route follows a saved route.".into())
        }
    }

    /// The step `s` as it is added where the character stands, with the object selected.
    fn nav_step(&self, s: NewStep) -> Result<Step, String> {
        let picked = |class: u32, what: &str| -> Result<&Picked, String> {
            self.nav_picked
                .as_ref()
                .filter(|p| p.class == class)
                .ok_or_else(|| format!("Select the {what} in the game first."))
        };
        Ok(match s {
            NewStep::Point | NewStep::Fitted | NewStep::AtTarget => Step::Point,
            NewStep::Checkpoint => Step::Checkpoint,
            NewStep::Recall(spell) => Step::Recall(spell),
            NewStep::Pause(ms) => Step::Pause(ms),
            // An empty line is passed over until the step bar gives it one.
            NewStep::Chat(text) => Step::Chat(text.trim().to_owned()),
            NewStep::Jump => Step::Jump {
                heading: f64::from(self.world.obs.heading.unwrap_or(0.0)),
                ms: JUMP_MS,
                shift: false,
            },
            NewStep::JumpAs { heading, ms, shift } => Step::Jump {
                heading: match heading {
                    Some(h) => f64::from(h) / 10.0,
                    None => f64::from(self.world.obs.heading.ok_or("Your facing is not known.")?),
                },
                ms: ms.min(1000),
                shift,
            },
            NewStep::Portal => {
                let p = picked(PORTAL_CLASS, "portal")?;
                let exit =
                    p.at.or_else(|| self.nav_here())
                        .ok_or("The portal's place is not known.")?;
                Step::Portal {
                    name: p.name.clone(),
                    class: p.class,
                    exit,
                }
            }
            NewStep::Vendor => {
                let p = picked(VENDOR_CLASS, "vendor")?;
                Step::Vendor {
                    id: p.id,
                    name: p.name.clone(),
                }
            }
            NewStep::Npc => {
                let p = self
                    .nav_picked
                    .as_ref()
                    .filter(|p| p.class == NPC_CLASS || p.class == VENDOR_CLASS)
                    .ok_or("Select the person in the game first.")?;
                Step::Npc {
                    name: p.name.clone(),
                    class: p.class,
                    npc: p
                        .at
                        .or_else(|| self.nav_here())
                        .ok_or("Their place is not known.")?,
                }
            }
        })
    }

    /// The route `file` in the routes folder made the one Hunting a route follows.
    pub(super) fn nav_follow(&mut self, file: &str) {
        let same = self
            .where_to_hunt
            .route
            .as_deref()
            .is_some_and(|r| r.eq_ignore_ascii_case(file));
        if same {
            self.nav_to_hunt(None);
            return;
        }
        let mut w = self.where_to_hunt.clone();
        w.route = Some(file.to_owned());
        self.set_where_to_hunt(w);
    }

    /// The route open handed to Hunting a route, when it is the one it follows, going on at
    /// step `next` (from 0) when given.
    pub(super) fn nav_to_hunt(&mut self, next: Option<usize>) {
        if !self.nav_is_hunts() {
            return;
        }
        let name = self.route_edit.name();
        match super::hunt::route_of(self.route_edit.value(), &name) {
            Ok(r) => {
                self.route_trouble = None;
                self.hunt.set_route(Some(std::sync::Arc::new(r)));
                if next.is_some() {
                    self.hunt.set_next(next);
                }
            }
            Err(why) => {
                self.hunt.set_route(None);
                self.route_trouble = Some(why);
            }
        }
    }

    /// A recording under way written to its route's file as the character leaves (RynthAi's
    /// `NavBreadcrumbTracker.Shutdown`).
    pub(super) fn keep_recording(&mut self) {
        let r = &self.route_edit;
        if r.recording().is_some() && r.dirty && r.file.is_some() {
            self.nav_write_back();
        }
    }

    /// Where to Hunt's route changed: the window opens it, unless what is open there has
    /// changes not saved.
    pub(super) fn nav_route_chosen(&mut self) {
        let (Some(file), Ok(dir)) = (self.where_to_hunt.route.clone(), self.nav_dir()) else {
            return;
        };
        let open = self
            .route_edit
            .file
            .as_deref()
            .is_some_and(|f| f.eq_ignore_ascii_case(&file));
        if open || self.route_edit.dirty || self.route_edit.recording().is_some() {
            return;
        }
        if let Err(why) = self.route_edit.open_file(&dir, &file) {
            self.route_edit.said = Some(why);
        }
    }

    /// One frame for the Navigation window: the object selected, the recording and the
    /// breadcrumbs.
    pub(super) fn nav_frame(&mut self, frame: &pyreal_client_runtime::frame_hook::HookFrame<'_>) {
        self.nav_picked = frame.world.selected.and_then(|id| {
            let w = frame.world.weenie(id)?;
            Some(Picked {
                id: id.0,
                name: w.pwd.name.clone(),
                class: crate::reads::class_of(w).0,
                at: frame.places.object(id),
            })
        });
        if self.nav_recalls.is_empty() {
            if let Some(table) = frame.world.magic.spell_table.as_ref() {
                self.nav_recalls = RECALLS
                    .iter()
                    .filter_map(|id| {
                        let name = &table.spells.get(id)?.name;
                        (!name.trim().is_empty()).then(|| (*id, name.clone()))
                    })
                    .collect();
            }
        }
        let recording = self.route_edit.recording().is_some();
        if recording || self.route_edit.crumbs_on {
            if let Some(here) = frame.places.player() {
                // The portal selected in the game: a teleport within 20 seconds of it is
                // credited to it (RynthAi's TrackPortalSelection).
                let portal = self
                    .nav_picked
                    .clone()
                    .filter(|p| recording && p.class == PORTAL_CLASS);
                let count = self.route_edit.points().len();
                let space = self.world.obs.portal_space;
                self.route_edit
                    .frame(&here, frame.local_time, space, portal);
                if self.route_edit.points().len() != count {
                    let next = self.hunt.next_point();
                    self.nav_to_hunt(next);
                }
            }
        }
        if self.route_edit.save_due {
            self.nav_write_back();
        }
        self.world.told.append(&mut self.route_edit.told);
    }

    /// The recording and breadcrumb settings, from the character's settings.
    pub(super) fn nav_settings_read(&mut self) {
        let t = self.doc.section("routes");
        // Settings in metres and tenths, well inside an f32.
        #[allow(clippy::cast_possible_truncation)]
        let f = |k: &str| t.get(k).and_then(toml::Value::as_float).map(|v| v as f32);
        let n = |k: &str| t.get(k).and_then(toml::Value::as_integer);
        let r = &mut self.route_edit;
        if let Some(m) = f("record_spacing") {
            r.set_spacing(m);
        }
        r.set_portal_options(
            t.get("record_portals").and_then(toml::Value::as_bool) != Some(false),
            n("portal_pause_ms")
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(PORTAL_PAUSE_MS),
        );
        r.crumbs_on = t.get("breadcrumbs").and_then(toml::Value::as_bool) == Some(true);
        r.set_crumb_options(
            f("breadcrumb_spacing").unwrap_or(CRUMB_SPACING_DEFAULT),
            n("breadcrumbs_most")
                .and_then(|v| usize::try_from(v).ok())
                .unwrap_or(CRUMBS_MOST_DEFAULT),
        );
    }

    /// The recording and breadcrumb settings kept in the character's settings.
    ///
    /// # Errors
    /// The settings could not be written.
    pub(super) fn nav_settings_keep(&mut self) -> Result<(), String> {
        let r = &self.route_edit;
        let mut t = self.doc.section("routes");
        t.insert("record_spacing".into(), f64::from(r.spacing).into());
        t.insert("record_portals".into(), r.record_portals.into());
        t.insert(
            "portal_pause_ms".into(),
            i64::from(r.portal_pause_ms).into(),
        );
        t.insert("breadcrumbs".into(), r.crumbs_on.into());
        t.insert(
            "breadcrumb_spacing".into(),
            f64::from(r.crumb_spacing).into(),
        );
        t.insert(
            "breadcrumbs_most".into(),
            i64::try_from(r.crumbs_most).unwrap_or(i64::MAX).into(),
        );
        self.doc.set_section("routes", t);
        self.keep_settings("Route recording")
    }
}

/// A wait in words: "1.5 seconds", "1 second".
#[must_use]
pub fn seconds_words(ms: u32) -> String {
    let s = f64::from(ms) / 1000.0;
    if (s - 1.0).abs() < f64::EPSILON {
        "1 second".to_owned()
    } else if (s - s.round()).abs() < 1e-9 {
        format!("{s:.0} seconds")
    } else {
        format!("{s:.1} seconds")
    }
}

/// A step's kind, its label and its detail in words, as the window lists it.
#[must_use]
pub fn step_words(p: &Value) -> (String, String) {
    let name = |k: &str, or: &str| {
        p.get(k)
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map_or_else(|| or.to_owned(), str::to_owned)
    };
    let at = coords_of(p).map_or_else(String::new, |(ns, ew)| coords_words(ns, ew));
    match Kind::of(p) {
        Kind::Point => ("Waypoint".into(), at),
        Kind::Checkpoint => ("Checkpoint".into(), at),
        Kind::Portal => match p.get("name").as_str() {
            Some(n) => (format!("Portal: {n}"), at),
            None => (
                "Portal".into(),
                format!(
                    "object {:08X}, by its id",
                    p.get("id").as_i64().unwrap_or(0)
                ),
            ),
        },
        Kind::Recall => (
            "Recall".into(),
            format!("spell {}", p.get("spell").as_i64().unwrap_or(0)),
        ),
        Kind::Pause => (
            "Wait".into(),
            seconds_words(u32::try_from(p.get("ms").as_i64().unwrap_or(0).max(0)).unwrap_or(0)),
        ),
        Kind::Item => (format!("Use {}", name("name", "an item")), String::new()),
        Kind::Chat => {
            let line = name("text", "");
            let hub = pyreal_navigation::Recall::of_command(&line).and_then(|r| {
                let mut hubs = pyreal_navigation::hubs::COMMANDS.iter();
                hubs.find(|(h, _)| *h == r).map(|(_, name)| *name)
            });
            let label = hub.map_or_else(|| "Chat".into(), |h| format!("Recall to the {h}"));
            (label, line)
        }
        Kind::Vendor => (format!("Vendor: {}", name("name", "a vendor")), at),
        Kind::Npc => (format!("NPC: {}", name("name", "someone")), at),
        Kind::Jump => {
            let heading = p.get("heading").as_f64().unwrap_or(0.0);
            let ms = p.get("ms").as_f64().unwrap_or(0.0);
            let walk = if p.get("shift").as_bool() == Some(true) {
                ", walking"
            } else {
                ""
            };
            (
                "Jump".into(),
                format!(
                    "facing {heading:.0} degrees, {:.0} percent power{walk}",
                    (ms / 10.0).clamp(0.0, 100.0)
                ),
            )
        }
        Kind::Other => (name("kind", "Step"), at),
    }
}

/// Map coordinates in words: "42.10N, 33.60E".
#[must_use]
pub fn coords_words(ns: f64, ew: f64) -> String {
    let ns_s = if ns >= 0.0 { "N" } else { "S" };
    let ew_s = if ew >= 0.0 { "E" } else { "W" };
    format!("{:.2}{ns_s}, {:.2}{ew_s}", ns.abs(), ew.abs())
}

#[cfg(test)]
mod tests;
