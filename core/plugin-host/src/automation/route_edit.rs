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
//! [`super::Native::nav_ask`]) and the file when it is saved.

use std::path::Path;

use pyreal_plugin_api::Value;
use pyreal_primitives::Position;

use crate::places;

/// The least and most metres between two recorded points (RynthAi's Record Spacing, 1..50).
pub const SPACING: (f32, f32) = (1.0, 50.0);
/// The spacing a recording starts with, metres (RynthAi's 5).
pub const SPACING_DEFAULT: f32 = 5.0;
/// Metres between two breadcrumbs.
pub const CRUMB_EVERY: f64 = 3.0;
/// The most breadcrumbs kept; the oldest go first.
pub const CRUMBS_MOST: usize = 3000;
/// A move farther than this between two frames is a teleport, metres (RynthAi's 50).
pub const TELEPORT: f64 = 50.0;
/// How near the character a portal stands to be credited with a teleport, metres.
pub const PORTAL_NEAR: f64 = 12.0;
/// The wait a recorded portal step is followed by, milliseconds (RynthAi's 1.5 s).
pub const PORTAL_PAUSE_MS: i64 = 1500;
/// After a jump step is added while recording, no point is taken for this long, seconds: the
/// character is in the air.
pub const JUMP_HOLD: f64 = 1.5;
/// The longest a wait step can be, milliseconds (the hunt waits at most ten minutes).
pub const PAUSE_MOST: u32 = 600_000;
/// The tolerances Tidy Up offers, metres (RynthAi's 0.5 to 5).
pub const TIDY: [f32; 5] = [0.5, 1.0, 2.0, 3.0, 5.0];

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
        Step::Pause(ms) => p
            .with("kind", "pause")
            .with("ms", i64::from((*ms).min(PAUSE_MOST))),
        Step::Chat(text) => p
            .with("kind", "chat")
            .with("text", text.replace(['\r', '\n'], " ")),
        Step::Jump { heading, ms, shift } => p
            .with("kind", "jump")
            .with("heading", heading.rem_euclid(360.0).round())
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

/// A recording under way.
#[derive(Debug, Clone, Default)]
struct Recording {
    /// Where the last point was taken.
    last_point: Option<Position>,
    /// Where the character stood at the last frame.
    last_seen: Option<Position>,
    /// The portal standing near the character at the last frame before a teleport.
    portal: Option<Picked>,
    /// In portal space since the last frame.
    in_space: bool,
    /// No point is taken before then (a jump in the air).
    hold_until: f64,
    /// Points taken.
    taken: usize,
}

/// One breadcrumb: where the character was, and whether a teleport came just before it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crumb {
    pub at: Position,
    pub after_teleport: bool,
}

/// What an edit to undo left.
#[derive(Debug, Clone)]
struct Before {
    route: Value,
    ids: Vec<u64>,
    what: String,
}

/// The route open in the Navigation window.
#[derive(Debug, Clone)]
pub struct RouteEdit {
    /// The file in the routes folder it was opened from or saved as; `None` for a new route.
    pub file: Option<String>,
    route: Value,
    ids: Vec<u64>,
    next_id: u64,
    /// Changed since it was opened or saved.
    pub dirty: bool,
    undo: Option<Before>,
    /// The last thing an edit said, for the window.
    pub said: Option<String>,
    recording: Option<Recording>,
    /// Metres between recorded points.
    pub spacing: f32,
    /// The breadcrumb trail is kept.
    pub crumbs_on: bool,
    crumbs: Vec<Crumb>,
    crumb_break: bool,
    crumb_last: Option<Position>,
}

impl Default for RouteEdit {
    fn default() -> Self {
        Self {
            file: None,
            route: empty(End::Loop),
            ids: Vec::new(),
            next_id: 1,
            dirty: false,
            undo: None,
            said: None,
            recording: None,
            spacing: SPACING_DEFAULT,
            crumbs_on: true,
            crumbs: Vec::new(),
            crumb_break: true,
            crumb_last: None,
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
        self.file
            .as_deref()
            .map_or_else(|| "New route".to_owned(), |f| shown_name(f).to_owned())
    }

    /// Whether the last delete, clear or tidy can be undone.
    #[must_use]
    pub const fn can_undo(&self) -> bool {
        self.undo.is_some()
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

    fn keep_for_undo(&mut self, what: &str) {
        self.undo = Some(Before {
            route: self.route.clone(),
            ids: self.ids.clone(),
            what: what.to_owned(),
        });
    }

    fn changed(&mut self, said: impl Into<String>) {
        self.dirty = true;
        self.said = Some(said.into());
    }

    /// A new route, with nothing in it.
    pub fn new_route(&mut self) {
        self.file = None;
        self.route = empty(End::Loop);
        self.ids.clear();
        self.dirty = false;
        self.undo = None;
        self.said = Some("A new route. Add steps, or press Record and walk it.".into());
    }

    /// The route read from `text`, as the file `file`.
    ///
    /// # Errors
    /// The file is not a route.
    pub fn open_text(&mut self, file: &str, text: &str) -> Result<(), String> {
        let route = crate::navfile::parse(text).map_err(|e| format!("{file}: {e}"))?;
        self.file = Some(file.to_owned());
        self.route = route;
        self.number_all();
        self.dirty = false;
        self.undo = None;
        self.said = None;
        Ok(())
    }

    /// The route file `file` in `dir`, opened.
    ///
    /// # Errors
    /// It can't be read or is not a route.
    pub fn open_file(&mut self, dir: &Path, file: &str) -> Result<(), String> {
        let bytes = pyreal_client_runtime::platform::files::read(&dir.join(file))
            .map_err(|e| format!("{file} could not be read: {e}"))?;
        self.open_text(file, &String::from_utf8_lossy(&bytes))
    }

    /// The route's text, as it is saved.
    ///
    /// # Errors
    /// A point lacks a field its kind needs.
    pub fn text(&self) -> Result<String, String> {
        super::files::nav::write(&self.route)
    }

    /// Saved in `dir` as `file` (the file it was opened from when `None`).
    ///
    /// # Errors
    /// A new route with no name, or the file could not be written.
    pub fn save(&mut self, dir: &Path, file: Option<&str>) -> Result<String, String> {
        let file = match file {
            Some(f) => file_name(f)?,
            None => self
                .file
                .clone()
                .ok_or("Save the new route under a name first.")?,
        };
        let text = self.text()?;
        super::files::layout::write_file(&dir.join(&file), text.as_bytes())?;
        self.file = Some(file.clone());
        self.dirty = false;
        self.said = Some(format!("Saved {}.", shown_name(&file)));
        Ok(file)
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
                r.hold_until = f64::INFINITY;
            }
        }
        Ok(id)
    }

    /// The points numbered `ids` taken out.
    pub fn remove(&mut self, ids: &[u64]) {
        let keep: Vec<bool> = self.ids.iter().map(|i| !ids.contains(i)).collect();
        let gone = keep.iter().filter(|k| !**k).count();
        if gone == 0 {
            return;
        }
        self.keep_for_undo(if gone == 1 {
            "Deleted a step"
        } else {
            "Deleted steps"
        });
        let mut it = keep.iter();
        self.points_mut().retain(|_| *it.next().unwrap_or(&true));
        let mut it = keep.iter();
        self.ids.retain(|_| *it.next().unwrap_or(&true));
        self.changed(if gone == 1 {
            "Deleted a step.".to_owned()
        } else {
            format!("Deleted {gone} steps.")
        });
    }

    /// The points numbered `ids` moved `delta` places up (negative) or down, together.
    pub fn move_by(&mut self, ids: &[u64], delta: i32) {
        let n = self.ids.len();
        let mut chosen: Vec<usize> = ids.iter().filter_map(|id| self.index_of(*id)).collect();
        chosen.sort_unstable();
        chosen.dedup();
        if chosen.is_empty() || delta == 0 {
            return;
        }
        let steps = delta.unsigned_abs() as usize;
        for _ in 0..steps {
            if delta < 0 {
                if chosen[0] == 0 {
                    break;
                }
                for k in &mut chosen {
                    self.swap(*k, *k - 1);
                    *k -= 1;
                }
            } else {
                if chosen[chosen.len() - 1] + 1 >= n {
                    break;
                }
                for k in chosen.iter_mut().rev() {
                    self.swap(*k, *k + 1);
                    *k += 1;
                }
            }
        }
        self.changed(format!("Moved to step {}.", chosen[0] + 1));
    }

    fn swap(&mut self, a: usize, b: usize) {
        self.points_mut().swap(a, b);
        self.ids.swap(a, b);
    }

    /// The points numbered `ids` copied, each copy after the last of them.
    pub fn duplicate(&mut self, ids: &[u64]) {
        let mut chosen: Vec<usize> = ids.iter().filter_map(|id| self.index_of(*id)).collect();
        chosen.sort_unstable();
        chosen.dedup();
        let Some(&last) = chosen.last() else { return };
        let copies: Vec<Value> = chosen.iter().map(|i| self.points()[*i].clone()).collect();
        for (k, v) in copies.into_iter().enumerate() {
            let id = self.fresh_id();
            self.points_mut().insert(last + 1 + k, v);
            self.ids.insert(last + 1 + k, id);
        }
        self.changed(format!("Copied after step {}.", last + 1));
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

    /// A jump step's facing (degrees), charge (milliseconds, at most a second) and walk.
    pub fn set_jump(&mut self, id: u64, heading: f64, ms: u32, shift: bool) {
        let heading = heading.rem_euclid(360.0).round();
        self.with_point(
            id,
            |p| {
                p.with("heading", heading)
                    .with("ms", f64::from(ms.min(1000)))
                    .with("shift", shift)
            },
            "Changed the jump.".into(),
        );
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

    /// Plain points that lie within `metres` of the line between their neighbours taken out, as
    /// RynthAi's Tidy Up does; steps of every other kind, and the points either side of one,
    /// stay.
    pub fn tidy(&mut self, metres: f32) {
        let pts: Vec<Value> = self.points().to_vec();
        let n = pts.len();
        if n < 3 {
            return;
        }
        let at: Vec<Option<(f64, f64)>> = pts
            .iter()
            .map(|p| {
                Kind::of(p)
                    .walked()
                    .then(|| position_of(p.get("position")))
                    .flatten()
                    .map(|q| {
                        let (x, y, _) = places::global(&q);
                        (x, y)
                    })
            })
            .collect();
        let mut keep = vec![true; n];
        let mut prev = 0;
        for i in 1..n - 1 {
            let (Some(a), Some(b), Some(c)) = (at[prev], at[i], at[i + 1]) else {
                prev = i;
                continue;
            };
            if Kind::of(&pts[i]) == Kind::Point && off_line(a, c, b) <= f64::from(metres) {
                keep[i] = false;
            } else {
                prev = i;
            }
        }
        let gone = keep.iter().filter(|k| !**k).count();
        if gone == 0 {
            self.said = Some("Nothing to tidy: every point turns a corner.".into());
            return;
        }
        self.keep_for_undo("Tidied");
        let mut it = keep.iter();
        self.points_mut().retain(|_| *it.next().unwrap_or(&true));
        let mut it = keep.iter();
        self.ids.retain(|_| *it.next().unwrap_or(&true));
        self.changed(format!(
            "Tidied: took out {gone} points on a straight line."
        ));
    }

    /// Every step taken out.
    pub fn clear(&mut self) {
        if self.points().is_empty() {
            return;
        }
        self.keep_for_undo("Cleared");
        self.points_mut().clear();
        self.ids.clear();
        self.changed("Cleared every step.");
    }

    /// The last delete, clear, tidy or trail put back.
    pub fn undo(&mut self) {
        if let Some(b) = self.undo.take() {
            self.route = b.route;
            self.ids = b.ids;
            self.changed(format!("{} undone.", b.what));
        }
    }

    /// The points replaced by plain points at `places` (a trail or a dungeon's rooms), undoable.
    pub fn replace_with(&mut self, places: &[Position], end: End, what: &str) {
        self.keep_for_undo(what);
        let pts: Vec<Value> = places.iter().map(|p| step_value(&Step::Point, p)).collect();
        *self.points_mut() = pts;
        self.number_all();
        if self.end() != End::Follow {
            self.route = std::mem::take(&mut self.route).with("kind", end.word());
        }
        self.changed(format!("{what}: {} points.", places.len()));
    }

    // ── Recording ──

    #[must_use]
    pub fn recording(&self) -> Option<usize> {
        self.recording.as_ref().map(|r| r.taken)
    }

    /// Start or stop recording: points at the end, every [`Self::spacing`] metres, and a portal
    /// step for a portal gone through.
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
            self.said = Some("Recording: walk the route.".into());
        } else if let Some(r) = self.recording.take() {
            self.said = Some(match r.taken {
                1 => "Recorded 1 step.".to_owned(),
                n => format!("Recorded {n} steps."),
            });
        }
    }

    /// The spacing set, metres.
    pub fn set_spacing(&mut self, metres: f32) {
        if metres.is_finite() {
            self.spacing = metres.clamp(SPACING.0, SPACING.1);
        }
    }

    fn take_point(&mut self, step: &Step, at: &Position) {
        let v = step_value(step, at);
        let id = self.fresh_id();
        self.points_mut().push(v);
        self.ids.push(id);
        self.dirty = true;
        if let Some(r) = self.recording.as_mut() {
            r.taken += 1;
        }
    }

    /// One frame of the character: where it stands, at `now` seconds; whether it is in portal
    /// space; the portal standing within [`PORTAL_NEAR`] of it, if any. Records and lays
    /// breadcrumbs.
    pub fn frame(
        &mut self,
        here: &Position,
        now: f64,
        in_portal_space: bool,
        portal: Option<Picked>,
    ) {
        self.crumb(here, in_portal_space);
        let spacing = f64::from(self.spacing);
        let Some(r) = self.recording.as_mut() else {
            return;
        };
        if in_portal_space {
            r.in_space = true;
            return;
        }
        let jumped = r
            .last_seen
            .is_some_and(|l| places::distance(&l, here) > TELEPORT);
        if r.in_space || jumped {
            // Through a portal: a step to use the portal that stood by the place left, a wait,
            // and a point where it let out. A recall or a teleport with no portal near leaves
            // just the point.
            r.in_space = false;
            let (portal, from) = (r.portal.take(), r.last_seen);
            r.last_point = Some(*here);
            r.last_seen = Some(*here);
            if let (Some(p), Some(from)) = (portal, from) {
                let said = format!("Recorded the portal {}.", p.name);
                self.take_point(
                    &Step::Portal {
                        name: p.name,
                        class: p.class,
                        exit: *here,
                    },
                    &from,
                );
                self.take_point(
                    &Step::Pause(u32::try_from(PORTAL_PAUSE_MS).unwrap_or(1500)),
                    &from,
                );
                self.said = Some(said);
            }
            self.take_point(&Step::Point, here);
            return;
        }
        if r.hold_until.is_infinite() {
            r.hold_until = now + JUMP_HOLD;
        }
        let far = r
            .last_point
            .is_none_or(|l| places::distance(&l, here) >= spacing);
        let take = far && now >= r.hold_until;
        r.last_seen = Some(*here);
        r.portal = portal;
        if take {
            r.last_point = Some(*here);
            self.take_point(&Step::Point, here);
        }
    }

    // ── Breadcrumbs ──

    /// The breadcrumbs, oldest first.
    #[must_use]
    pub fn crumbs(&self) -> &[Crumb] {
        &self.crumbs
    }

    /// Breadcrumbs kept or not; off, the trail is cleared.
    pub fn set_crumbs(&mut self, on: bool) {
        self.crumbs_on = on;
        if !on {
            self.clear_crumbs();
        }
    }

    pub fn clear_crumbs(&mut self) {
        self.crumbs.clear();
        self.crumb_break = true;
        self.crumb_last = None;
    }

    fn crumb(&mut self, here: &Position, in_portal_space: bool) {
        if !self.crumbs_on {
            return;
        }
        if in_portal_space {
            self.crumb_break = true;
            return;
        }
        match self.crumb_last {
            Some(l) if places::distance(&l, here) > TELEPORT => self.crumb_break = true,
            Some(l) if places::distance(&l, here) < CRUMB_EVERY => return,
            _ => {}
        }
        self.crumbs.push(Crumb {
            at: *here,
            after_teleport: std::mem::take(&mut self.crumb_break),
        });
        self.crumb_last = Some(*here);
        if self.crumbs.len() > CRUMBS_MOST {
            let over = self.crumbs.len() - CRUMBS_MOST;
            self.crumbs.drain(..over);
            if let Some(c) = self.crumbs.first_mut() {
                c.after_teleport = true;
            }
        }
    }

    /// The trail since the last teleport, as places every [`Self::spacing`] metres; the other way
    /// round for `back` (RynthAi's backtrack).
    #[must_use]
    pub fn trail_places(&self, back: bool) -> Vec<Position> {
        let from = self
            .crumbs
            .iter()
            .rposition(|c| c.after_teleport)
            .unwrap_or(0);
        let mut out: Vec<Position> = Vec::new();
        for c in &self.crumbs[from..] {
            if out
                .last()
                .is_none_or(|l| places::distance(l, &c.at) >= f64::from(self.spacing))
            {
                out.push(c.at);
            }
        }
        if let (Some(last), Some(end)) = (out.last(), self.crumbs.last()) {
            if places::distance(last, &end.at) >= 1.0 {
                out.push(end.at);
            }
        }
        if back {
            out.reverse();
        }
        out
    }
}

impl RouteEdit {
    /// A waypoint where the character stands, `here`, fitted between the two neighbouring walk
    /// points it is nearest the line between (RynthAi's "waypoint fitted into the route"); at
    /// the end when there are fewer than two. Its number.
    ///
    /// # Errors
    /// A follow route has no steps.
    pub fn fit(&mut self, here: &Position) -> Result<u64, String> {
        let pts = self.points();
        let flat = |p: &Value| {
            position_of(p.get("position")).map(|q| {
                let (x, y, _) = places::global(&q);
                (x, y)
            })
        };
        let (hx, hy, _) = places::global(here);
        let mut best: Option<(f64, usize)> = None;
        for i in 0..pts.len().saturating_sub(1) {
            if !Kind::of(&pts[i]).walked() || !Kind::of(&pts[i + 1]).walked() {
                continue;
            }
            if let (Some(a), Some(b)) = (flat(&pts[i]), flat(&pts[i + 1])) {
                let d = off_line(a, b, (hx, hy));
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, i));
                }
            }
        }
        let at = best.map_or(At::End, |(_, i)| At::After(self.ids[i]));
        self.add(&Step::Point, here, at)
    }
}

/// What the Navigation window asks of the route open in it.
#[derive(Debug, Clone, PartialEq)]
pub enum NavAsk {
    /// A new, empty route.
    New,
    /// The route file of this name, opened and followed by Hunting a route.
    Open(String),
    /// Saved to its file.
    Save,
    /// Saved under this name, and followed.
    SaveAs(String),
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
    Chat(u64, String),
    /// A wait's length, milliseconds.
    Pause(u64, u32),
    /// A jump's facing (degrees), charge (milliseconds) and walk.
    Jump(u64, f64, u32, bool),
    Recall(u64, u32),
    Reverse,
    /// Points on a straight line within this many metres taken out.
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
    /// The route made from the rooms of the dungeon the character is in.
    DungeonRoute,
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
            .ok_or_else(|| "There is no RynthSuite folder to keep routes in.".to_owned())
    }

    /// Whether the route open is the one Hunting a route follows.
    #[must_use]
    pub fn nav_is_hunts(&self) -> bool {
        match (&self.route_edit.file, &self.where_to_hunt.route) {
            (Some(f), Some(r)) => f.eq_ignore_ascii_case(r) && self.engine.meta().is_none(),
            _ => false,
        }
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

    /// Whether a route from the dungeon's rooms is waited for.
    #[must_use]
    pub const fn nav_rooms_waited(&self) -> bool {
        self.nav_dungeon_route.is_some()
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
        // The step walked to next, by its number, to keep it through the edit.
        let next = if self.nav_is_hunts() {
            self.hunt
                .next_point()
                .and_then(|i| self.route_edit.ids().get(i).copied().map(|id| (i, id)))
        } else {
            None
        };
        let before = self.route_edit.value().clone();
        let file = self.route_edit.file.clone();
        if let Err(why) = self.nav_carry(ask) {
            self.route_edit.said = Some(why);
        }
        if self.route_edit.value() != &before {
            // Another route opened starts where Hunting a route chooses.
            let next = next.filter(|_| self.route_edit.file == file);
            let keep = next.map(|(i, id)| {
                self.route_edit
                    .index_of(id)
                    .unwrap_or_else(|| i.min(self.route_edit.points().len().saturating_sub(1)))
            });
            self.nav_to_hunt(keep);
        }
    }

    fn nav_carry(&mut self, ask: NavAsk) -> Result<(), String> {
        const STAND: &str = "Your character is not in the world.";
        match ask {
            NavAsk::New => {
                self.route_edit.record(false);
                self.route_edit.new_route();
            }
            NavAsk::Open(file) => {
                let dir = self.nav_dir()?;
                self.route_edit.record(false);
                self.route_edit.open_file(&dir, &file)?;
                self.route_edit.said = Some(format!("Opened {}.", shown_name(&file)));
                self.nav_follow(&file);
            }
            NavAsk::Save => {
                let dir = self.nav_dir()?;
                let file = self.route_edit.save(&dir, None)?;
                self.nav_follow(&file);
            }
            NavAsk::SaveAs(name) => {
                let dir = self.nav_dir()?;
                let file = self.route_edit.save(&dir, Some(&name))?;
                self.nav_follow(&file);
            }
            NavAsk::Rename(name) => {
                let dir = self.nav_dir()?;
                let old = self
                    .route_edit
                    .file
                    .clone()
                    .ok_or("A new route has no file to rename: save it under a name.")?;
                let new = file_name(&name)?;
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
            NavAsk::Chat(id, text) => self.route_edit.set_chat(id, &text),
            NavAsk::Pause(id, ms) => self.route_edit.set_pause(id, ms),
            NavAsk::Jump(id, heading, ms, shift) => {
                self.route_edit.set_jump(id, heading, ms, shift)
            }
            NavAsk::Recall(id, spell) => self.route_edit.set_recall(id, spell),
            NavAsk::Reverse => self.route_edit.reverse(),
            NavAsk::Tidy(m) => self.route_edit.tidy(m),
            NavAsk::Clear => self.route_edit.clear(),
            NavAsk::Undo => self.route_edit.undo(),
            NavAsk::Record(on) => self.route_edit.record(on),
            NavAsk::Spacing(m) => self.route_edit.set_spacing(m),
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
                self.hunt.set_next(Some(0));
                self.route_edit.said = Some("Starts over at step 1.".into());
            }
            NavAsk::Crumbs(on) => self.route_edit.set_crumbs(on),
            NavAsk::ClearCrumbs => self.route_edit.clear_crumbs(),
            NavAsk::TrailToRoute { back } => {
                let places = self.route_edit.trail_places(back);
                if places.len() < 2 {
                    return Err("Walk a little first: the trail has fewer than two places.".into());
                }
                let end = if back {
                    End::Once
                } else {
                    self.route_edit.end()
                };
                let what = if back {
                    "Made the way back from your trail"
                } else {
                    "Made the route from your trail"
                };
                self.route_edit.replace_with(&places, end, what);
            }
            NavAsk::DungeonRoute => {
                let d = self
                    .nav_dungeon()
                    .ok_or("Go into a dungeon to make a route of its rooms.")?;
                if self.rooms_found.contains_key(&d) {
                    self.nav_dungeon_route = None;
                    self.nav_rooms_route(d)?;
                } else {
                    self.nav_dungeon_route = Some(d);
                    self.route_edit.said = Some("Finding this dungeon's rooms…".into());
                }
            }
        }
        Ok(())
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
            NewStep::Chat(text) => {
                if text.trim().is_empty() {
                    return Err("Type the chat line first.".into());
                }
                Step::Chat(text.trim().to_owned())
            }
            NewStep::Jump => Step::Jump {
                heading: f64::from(self.world.obs.heading.unwrap_or(0.0)),
                ms: JUMP_MS,
                shift: false,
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
    fn nav_follow(&mut self, file: &str) {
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
    fn nav_to_hunt(&mut self, next: Option<usize>) {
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

    /// The rooms of dungeon `d` could not be found: a route waited for from them is given up.
    pub(super) fn nav_rooms_not_found(&mut self, d: u16, why: &str) {
        if self.nav_dungeon_route == Some(d) {
            self.nav_dungeon_route = None;
            self.route_edit.said = Some(format!("This dungeon's rooms could not be found: {why}."));
        }
    }

    /// The route of the rooms of dungeon `d`, made: round them all from the room nearest the
    /// character, and back.
    fn nav_rooms_route(&mut self, d: u16) -> Result<(), String> {
        let rooms = self
            .rooms_found
            .get(&d)
            .cloned()
            .ok_or("This dungeon's rooms are not known.")?;
        let here = self
            .world
            .obs
            .position
            .ok_or("Your character is not in the world.")?;
        let from = rooms
            .room_near(&here)
            .ok_or("No room of this dungeon is near you.")?;
        let mut order = vec![from];
        order.extend(rooms.tour(
            from,
            &std::collections::BTreeSet::new(),
            pyreal_automation::Coverage::Patrol,
        ));
        let places: Vec<Position> = order
            .iter()
            .filter_map(|r| rooms.rooms.get(*r as usize))
            .map(|r| super::inventory::position_of(&r.centre))
            .collect();
        if places.len() < 2 {
            return Err("This dungeon has only one room: there is no route to make.".into());
        }
        self.route_edit.replace_with(
            &places,
            End::Loop,
            "Made the route from this dungeon's rooms",
        );
        Ok(())
    }

    /// One frame for the Navigation window: the object selected, the recording, the breadcrumbs,
    /// and a dungeon's route once its rooms are found.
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
        if let Some(d) = self.nav_dungeon_route {
            if self.nav_dungeon() != Some(d) {
                self.nav_dungeon_route = None;
                self.route_edit.said = Some("Left the dungeon before its rooms were found.".into());
            } else if self.rooms_found.contains_key(&d) {
                self.nav_dungeon_route = None;
                let before = self.route_edit.value().clone();
                if let Err(why) = self.nav_rooms_route(d) {
                    self.route_edit.said = Some(why);
                }
                if self.route_edit.value() != &before {
                    self.nav_to_hunt(None);
                }
            }
        }
        let recording = self.route_edit.recording().is_some();
        if !recording && !self.route_edit.crumbs_on {
            return;
        }
        let Some(here) = frame.places.player() else {
            return;
        };
        let portal = if recording {
            nearest_portal(frame, &here, self.nav_picked.as_ref())
        } else {
            None
        };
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

/// The portal a recording credits a teleport to: the one selected when it stands near, else the
/// nearest within [`PORTAL_NEAR`] of `here`.
fn nearest_portal(
    frame: &pyreal_client_runtime::frame_hook::HookFrame<'_>,
    here: &Position,
    selected: Option<&Picked>,
) -> Option<Picked> {
    let near = |p: &Position| places::distance(p, here) <= PORTAL_NEAR;
    if let Some(s) = selected.filter(|s| s.class == PORTAL_CLASS && s.at.as_ref().is_some_and(near))
    {
        return Some(s.clone());
    }
    frame
        .world
        .tables
        .weenies
        .iter()
        .filter(|(_, w)| crate::reads::class_of(w).0 == PORTAL_CLASS)
        .filter_map(|(id, w)| {
            let at = frame.places.object(id)?;
            let d = places::distance(&at, here);
            (d <= PORTAL_NEAR).then(|| {
                (
                    d,
                    Picked {
                        id: id.0,
                        name: w.pwd.name.clone(),
                        class: PORTAL_CLASS,
                        at: Some(at),
                    },
                )
            })
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, p)| p)
}

/// How far `p` lies off the line from `a` to `b`, metres, across the ground.
fn off_line(a: (f64, f64), b: (f64, f64), p: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-9 {
        return ((p.0 - a.0).powi(2) + (p.1 - a.1).powi(2)).sqrt();
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
    let (cx, cy) = (a.0 + t * dx, a.1 + t * dy);
    ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt()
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
        Kind::Chat => ("Chat".into(), name("text", "")),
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
