//! The corpse markers: where the player's corpses lie. A death waits for the game to say what it
//! cost, and one that kept every item (the game says so, or a PK Lite death to another player)
//! marks nothing. The place is the game's: the corpse that comes into the world just after the
//! death, else the last outside death the game keeps, else where the player stood. The map and
//! the radar's rim show each, and Set Waypoint to Corpse leads back to the newest. A marker stays
//! until its corpse is opened or a right click on its stone. One whose corpse vanishes close by,
//! or isn't there while the player stands by the place, is noted as gone and stays too.
//!
//! RynthSuite's Go To My Corpse goes by the newest death's alone ([`CorpseMarker::record`]), which
//! ends once that corpse is emptied, gone or forgotten.
//!
//! A corpse in a dungeon is shown on the radar and the dungeon maps only in that dungeon, on its
//! level: a dungeon's coordinates are not where it lies, so it has no place on the world map and no
//! waypoint. Each character keeps its own
//! markers for each world, with the last outside death it knew, in a small file in the settings
//! folder: a different one at login is a death this client did not see, and is marked.

use std::path::{Path, PathBuf};

use pyreal_primitives::ObjectId;

use crate::art::Image;
use crate::ui::death_recap::Recap;
use crate::ui::game::{BlipKind, GameState};
use crate::ui::waypoint::{edge_distance, Waypoint};

/// How near the place, in metres, the player stands for the corpse to be looked for there.
pub const NEAR_METRES: f64 = 20.0;

/// How far from the player, in metres, a corpse of theirs still counts as the one marked.
pub const SEEN_METRES: f32 = 60.0;

/// How long, in seconds, no corpse is seen by the place before it is gone.
pub const MISSING_SECONDS: f64 = 5.0;

/// How long after a death, in seconds, the corpse is not looked for: the game lays it a moment
/// after the death, as the player leaves.
pub const GRACE_SECONDS: f64 = 20.0;

/// How far a dungeon's corpse is shown on the radar, in metres, when its landblock is not known.
pub const DUNGEON_METRES: f64 = 300.0;

/// How far above or below the player, in metres, a corpse in a dungeon lies on another level,
/// where it is not looked for.
pub const LEVEL_METRES: f32 = 4.0;

/// How long after a death, in seconds, the place is marked though the game has not said what the
/// death cost.
pub const SETTLE_SECONDS: f64 = 20.0;

/// How long after a death, in seconds, a corpse of the player's coming into the world is its own.
pub const CAPTURE_SECONDS: f64 = 30.0;

/// How near the player, in metres, the marked corpse vanishes for it to have decayed.
pub const DECAY_METRES: f64 = 10.0;

/// How soon after the death, in seconds, and how near, in metres, the corpse vanishing means it
/// was empty: the game rots an empty corpse in fifteen seconds.
pub const EMPTY_SECONDS: f64 = 25.0;
pub const EMPTY_METRES: f64 = 100.0;

/// How far from the place, in metres, a corpse of the player's is taken as the one marked.
pub const SNAP_METRES: f64 = 20.0;

/// How far, in metres, the marked corpse's id moves before it is another object's.
pub const MOVED_METRES: f64 = 2.0;

/// How long before the death count rises, in seconds, the last outside death may change for it.
pub const EARLY_SECONDS: f64 = 5.0;

/// The position quality the game keeps the last outside death in.
pub const LAST_OUTSIDE_DEATH: u32 = 14;

/// The last line of the marker's tooltip, on the map and the radar.
pub const FORGET_TIP: &str = "Right-click to forget it.";

/// What the marker's picture is kept under.
pub const MARK_KEY: &str = "corpse.mark";

/// The marker's colours: a pale stone in the waypoint arrow's dark edge, and its cross.
pub const STONE: [u8; 3] = [226, 220, 204];
pub const CROSS: [u8; 3] = [96, 88, 78];

/// The marker's picture's side, in its pixels.
const MARK_SIDE: u32 = 64;

/// A place in the world: north and east in the game's coordinates, its landcell and its height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub ns: f64,
    pub ew: f64,
    pub cell: u32,
    pub z: f32,
}

impl Place {
    /// The place `x`, `y` metres into the landblock of `cell`, `z` high.
    #[must_use]
    pub fn at(cell: u32, x: f32, y: f32, z: f32) -> Self {
        let (ns, ew) = crate::ui::panels::map::spot_in(cell, x, y);
        Self { ns, ew, cell, z }
    }

    /// Whether it is out on the land.
    #[must_use]
    pub const fn outdoors(&self) -> bool {
        self.cell & 0xFFFF < 0x100
    }
}

/// An object in the world named as the player's corpse.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lying {
    pub id: ObjectId,
    pub place: Place,
}

/// Where the player's corpse lies: north and east in the game's coordinates, whether in a
/// dungeon, and its landcell and height when known.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corpse {
    pub ns: f64,
    pub ew: f64,
    pub in_dungeon: bool,
    pub cell: Option<u32>,
    pub z: Option<f32>,
}

impl Corpse {
    /// A corpse out on the land at `p`.
    #[must_use]
    pub const fn outside(p: Place) -> Self {
        Self {
            ns: p.ns,
            ew: p.ew,
            in_dungeon: false,
            cell: Some(p.cell),
            z: Some(p.z),
        }
    }

    /// This corpse, found lying at `p`: indoors on another landblock is a dungeon.
    #[must_use]
    pub fn lying_at(self, p: Place) -> Self {
        let other_block = self.cell.is_some_and(|c| c >> 16 != p.cell >> 16);
        Self {
            ns: p.ns,
            ew: p.ew,
            in_dungeon: !p.outdoors() && (other_block || self.in_dungeon),
            cell: Some(p.cell),
            z: Some(p.z),
        }
    }

    /// Its landblock and where it lies in it, in metres east and north, when its landcell is
    /// known.
    #[must_use]
    pub fn local(&self) -> Option<(u16, (f32, f32))> {
        let cell = self.cell?;
        let block = u16::try_from(cell >> 16).ok()?;
        Some((
            block,
            crate::ui::panels::map::local_in(cell, self.ns, self.ew),
        ))
    }

    /// Whether it lies in a dungeon on another level than a player standing `z` high.
    #[must_use]
    pub fn level_apart(&self, z: Option<f32>) -> bool {
        self.in_dungeon && matches!((self.z, z), (Some(a), Some(b)) if (a - b).abs() > LEVEL_METRES)
    }

    /// How far it lies from `at`, `(ns, ew)`, in metres.
    #[must_use]
    pub fn metres_from(&self, at: (f64, f64)) -> f64 {
        place(self).way_from(at).1
    }

    /// The way to it from `here` in landcell `cell`, as [`Waypoint::way_from`] gives it, while it
    /// can be shown: outside a dungeon for a corpse outside one, and in its dungeon's landblock
    /// (near it, when either landblock is not known) for one in a dungeon.
    #[must_use]
    pub fn way(&self, here: (f64, f64), in_dungeon: bool, cell: Option<u32>) -> Option<(f32, f64)> {
        if self.in_dungeon != in_dungeon {
            return None;
        }
        let (bearing, metres) = place(self).way_from(here);
        let shown = !in_dungeon
            || match (self.cell, cell) {
                (Some(a), Some(b)) => a >> 16 == b >> 16,
                _ => metres <= DUNGEON_METRES,
            };
        shown.then_some((bearing, metres))
    }

    /// The waypoint to it, the corpse of the character called `name`; none for one in a dungeon.
    #[must_use]
    pub fn waypoint(&self, name: &str) -> Option<Waypoint> {
        (!self.in_dungeon).then(|| Waypoint {
            name: Some(corpse_name(name)),
            ..place(self)
        })
    }

    /// Whether `waypoint` leads to it already.
    #[must_use]
    pub fn is_followed(&self, waypoint: Option<&Waypoint>) -> bool {
        !self.in_dungeon
            && waypoint.is_some_and(|w| {
                w.way_from((self.ns, self.ew)).1 <= crate::ui::waypoint::ARRIVED_METRES
            })
    }
}

/// What changed this frame, for a line in chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CorpseNews {
    /// The player died: the place is marked.
    Marked,
    /// The corpse was opened: its marker is cleared.
    Opened,
    /// The corpse is not there any more.
    Gone,
}

impl CorpseNews {
    /// The line said in chat, if any.
    #[must_use]
    pub const fn line(self) -> Option<&'static str> {
        match self {
            Self::Marked => Some("The place you died is marked on your map and radar."),
            Self::Opened => None,
            Self::Gone => {
                Some("Your corpse is no longer here. Right-click its marker to forget it.")
            }
        }
    }
}

/// What the marker looks at in a frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Seen {
    /// The character's death count, once the game has sent it.
    pub deaths: Option<i32>,
    /// Where the player stands, `(ns, ew)`, the landcell and the height.
    pub here: Option<(f64, f64)>,
    pub cell: Option<u32>,
    pub z: Option<f32>,
    pub in_dungeon: bool,
    pub teleporting: bool,
    /// How far off, in metres, the nearest object named as the player's corpse stands.
    pub corpse_metres: Option<f32>,
    /// The player's own corpse that is open, and how many items are in it.
    pub opened: Option<(ObjectId, usize)>,
    /// The player's corpses in the world.
    pub lying: Vec<Lying>,
    /// The last outside death the game keeps for the character.
    pub last_outside: Option<Place>,
    /// What the last death cost, once known: `Some(true)` when it took no item.
    pub kept: Option<bool>,
}

impl Seen {
    /// What `state` shows of the player's death and corpse, with `recap`, a death within
    /// [`LOSS_SECONDS`](crate::ui::death_recap::LOSS_SECONDS), saying what it cost.
    #[must_use]
    pub fn of(state: &GameState, recap: Option<&Recap>) -> Self {
        let name = corpse_name(&state.name);
        let corpse_metres = state
            .targets
            .iter()
            .filter(|b| b.name == name)
            .map(|b| pyreal_primitives::num::math::hypotf(b.dx, b.dy))
            .reduce(f32::min);
        // A PK Lite character killed by another player loses nothing.
        let pk_lite_death = state.pk_lite
            && recap.and_then(Recap::killer).is_some_and(|k| {
                state
                    .targets
                    .iter()
                    .any(|b| b.kind == BlipKind::Player && b.name == k)
            });
        let kept = if pk_lite_death {
            Some(true)
        } else {
            recap
                .and_then(|r| r.loss.as_ref())
                .and_then(|l| match (l.kept, l.items.is_empty()) {
                    (true, _) => Some(true),
                    (false, false) => Some(false),
                    (false, true) => None,
                })
        };
        Self {
            deaths: state.deaths,
            here: state.here,
            cell: state.cell,
            z: state.local.map(|l| l.2),
            in_dungeon: state.in_dungeon,
            teleporting: state.teleporting,
            corpse_metres,
            opened: state
                .loot
                .as_ref()
                .filter(|(_, n, _)| *n == name)
                .map(|(id, _, items)| (*id, items.len())),
            lying: state.own_corpses.clone(),
            last_outside: state.last_outside_death,
            kept,
        }
    }
}

/// The name the game gives the corpse of the character called `name`.
#[must_use]
pub fn corpse_name(name: &str) -> String {
    format!("Corpse of {name}")
}

/// A death waiting for the game to say what it cost.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pending {
    at: f64,
    corpse: Corpse,
    /// Its corpse object, once it came.
    id: Option<ObjectId>,
}

/// One corpse of the player's and its marker.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// Its number, which no other marker of the character has at the time.
    pub id: u64,
    pub corpse: Corpse,
    /// It was seen to be gone.
    pub gone: bool,
    /// It was opened, so it is no longer shown.
    pub opened: bool,
    /// When the death came, this session.
    pub died_at: Option<f64>,
    /// Its object, once seen, and an id seen again elsewhere: another corpse.
    tracked: Option<ObjectId>,
    disowned: Option<ObjectId>,
    /// Since when the player has stood by the place with no corpse seen.
    missing_since: Option<f64>,
}

impl Mark {
    const fn new(id: u64, corpse: Corpse) -> Self {
        Self {
            id,
            corpse,
            gone: false,
            opened: false,
            died_at: None,
            tracked: None,
            disowned: None,
            missing_since: None,
        }
    }

    /// Its object: its exact place while seen, and whether it went, by vanishing close by or soon
    /// after the death. Its id seen at another place is another object's. Whether its place or its
    /// being there changed, and whether it went.
    fn follow_object(&mut self, seen: &Seen, last: &[Lying], now: f64) -> (bool, bool) {
        let Some(id) = self.tracked else {
            return (false, false);
        };
        let c = self.corpse;
        if let Some(l) = seen.lying.iter().find(|l| l.id == id) {
            let moved = c.metres_from(at(&l.place));
            if moved > SNAP_METRES || (moved > MOVED_METRES && last.iter().any(|o| o.id == id)) {
                self.tracked = None;
                self.disowned = Some(id);
                return (false, false);
            }
            if moved > 0.1 {
                self.corpse = c.lying_at(l.place);
            }
            return (std::mem::take(&mut self.gone) || moved > 0.1, false);
        }
        if self.gone || !vanished(id, seen, last) {
            return (false, false);
        }
        let Some(metres) = seen.here.map(|h| c.metres_from(h)) else {
            return (false, false);
        };
        let soon = self.died_at.is_some_and(|t| now - t <= EMPTY_SECONDS);
        // A dungeon's level out of sight above or below drops what is on it.
        let by = metres <= DECAY_METRES && !c.level_apart(seen.z);
        (false, by || (soon && metres <= EMPTY_METRES))
    }

    /// Whether the player has stood by the place for [`MISSING_SECONDS`] with no corpse there.
    fn missing(&mut self, seen: &Seen, now: f64) -> bool {
        let Some(here) = seen.here.filter(|_| !self.gone && !seen.teleporting) else {
            return false;
        };
        let Some((_, metres)) = self.corpse.way(here, seen.in_dungeon, seen.cell) else {
            return false;
        };
        let settled = self.died_at.is_none_or(|t| now - t >= GRACE_SECONDS);
        let missing = seen.corpse_metres.is_none_or(|m| m > SEEN_METRES);
        let apart = self.corpse.level_apart(seen.z);
        if !(settled && missing && metres <= NEAR_METRES && !apart) {
            self.missing_since = None;
            return false;
        }
        now - *self.missing_since.get_or_insert(now) >= MISSING_SECONDS
    }
}

/// The player's marked corpses, and the file they are kept in.
#[derive(Debug, Default)]
pub struct CorpseMarker {
    /// The marked corpses, the oldest first, with the opened one [`Self::record`] still goes by.
    marks: Vec<Mark>,
    /// The number of the last marker made.
    numbered: u64,
    /// The newest death's marker, until its corpse is emptied, gone or forgotten.
    record: Option<u64>,
    /// The last death, until the game says what it cost.
    pending: Option<Pending>,
    /// The death count last seen, after the first.
    deaths: Option<i32>,
    /// The player's corpses in the world last frame.
    lying: Vec<Lying>,
    /// Corpses no marker is for: opened, or of a death that cost nothing.
    spent: Vec<ObjectId>,
    /// The last outside death as seen this session, and when it changed.
    outside: Option<Place>,
    outside_changed: Option<f64>,
    /// The last outside death as the file keeps it.
    recorded: Option<Place>,
    /// The open corpse held something: emptying it recovers it.
    held: bool,
    path: Option<PathBuf>,
}

impl CorpseMarker {
    /// The markers kept for `who`, read from their file in `dir`; the death count is learnt anew.
    pub fn load_for(&mut self, dir: Option<&Path>, who: &str) {
        *self = Self {
            path: dir.map(|d| d.join(file_name(who))),
            ..Self::default()
        };
        let text = self
            .path
            .as_ref()
            .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok());
        if let Some(t) = text {
            (self.marks, self.record) = parse_marks(&t);
            self.numbered = self.marks.iter().map(|m| m.id).max().unwrap_or(0);
            self.recorded = parse_outside(&t);
        }
    }

    /// The corpses marked, the oldest first.
    pub fn shown(&self) -> impl DoubleEndedIterator<Item = &Mark> {
        self.marks.iter().filter(|m| !m.opened)
    }

    /// The corpse marked last.
    #[must_use]
    pub fn newest(&self) -> Option<Corpse> {
        self.shown().next_back().map(|m| m.corpse)
    }

    /// The marker numbered `id`, while it is shown.
    #[must_use]
    pub fn get(&self, id: u64) -> Option<&Mark> {
        self.shown().find(|m| m.id == id)
    }

    /// The newest marked corpse on the land that isn't known to be gone, which Set Waypoint to
    /// Corpse leads to.
    #[must_use]
    pub fn newest_outside(&self) -> Option<Corpse> {
        self.shown()
            .rev()
            .find(|m| !m.gone && !m.corpse.in_dungeon)
            .map(|m| m.corpse)
    }

    /// The newest death's corpse until it is emptied, gone or forgotten, whichever others are
    /// marked: the one RynthSuite's Go To My Corpse goes to.
    #[must_use]
    pub fn record(&self) -> Option<Corpse> {
        self.recorded_mark().map(|m| m.corpse)
    }

    /// The marker [`Self::record`] goes by, shown or not.
    #[must_use]
    pub fn recorded_mark(&self) -> Option<&Mark> {
        self.marks.iter().find(|m| Some(m.id) == self.record)
    }

    /// Follow a frame at `now` seconds: a death marks the place once the game says it cost
    /// something, and an opened corpse's marker is cleared. What changed, each with its marker's
    /// number.
    pub fn follow(&mut self, seen: &Seen, now: f64) -> Vec<(CorpseNews, u64)> {
        let last = std::mem::replace(&mut self.lying, seen.lying.clone());
        let mut news = Vec::new();
        if let Some(n) = seen.deaths {
            let died = self.deaths.is_some_and(|m| n > m);
            self.deaths = Some(n);
            if let (true, Some((ns, ew))) = (died, seen.here) {
                let corpse = Corpse {
                    ns,
                    ew,
                    in_dungeon: seen.in_dungeon,
                    cell: seen.cell,
                    z: seen.z,
                };
                let before = self.pending.replace(Pending {
                    at: now,
                    corpse,
                    id: None,
                });
                // What the game says from here on is the new death's, so the one before is marked.
                if let Some(p) = before {
                    news.push((CorpseNews::Marked, self.mark_pending(p)));
                }
            }
        }
        news.extend(self.learn_outside(seen, now));
        news.extend(self.follow_pending(seen, &last, now));
        self.take_up(seen);
        self.follow_opened(seen, &mut news);
        self.follow_marks(seen, &last, now, &mut news);
        news
    }

    /// The last outside death the game keeps: a change is a death's place, and at login one the
    /// file does not know is a death this client did not see.
    fn learn_outside(&mut self, seen: &Seen, now: f64) -> Option<(CorpseNews, u64)> {
        let p = seen.last_outside?;
        match self.outside {
            Some(o) if same_place(o, p) => None,
            Some(_) => {
                self.outside = Some(p);
                self.outside_changed = Some(now);
                None
            }
            None => {
                self.outside = Some(p);
                if self.pending.is_none() && self.recorded.is_some_and(|r| !same_place(r, p)) {
                    return Some((CorpseNews::Marked, self.mark(Corpse::outside(p), now)));
                }
                if self.recorded.is_none() {
                    self.save();
                }
                None
            }
        }
    }

    /// The death waiting for what it cost: its corpse's place as the game gives it, then marked
    /// once something was lost, or let go if nothing was or its corpse rotted at once.
    fn follow_pending(
        &mut self,
        seen: &Seen,
        last: &[Lying],
        now: f64,
    ) -> Option<(CorpseNews, u64)> {
        let mut p = self.pending?;
        let outside = self.outside.filter(|_| {
            self.outside_changed
                .is_some_and(|t| t >= p.at - EARLY_SECONDS)
        });
        if let (Some(o), None) = (outside, p.id) {
            p.corpse = Corpse::outside(o);
        }
        if p.id.is_none() && now - p.at <= CAPTURE_SECONDS {
            let come = seen.lying.iter().find(|l| {
                is_new(l, last)
                    && outside
                        .is_none_or(|o| Corpse::outside(o).metres_from(at(&l.place)) <= SNAP_METRES)
            });
            if let Some(l) = come {
                p.id = Some(l.id);
                p.corpse = p.corpse.lying_at(l.place);
                // An id the game uses again is this corpse's now.
                self.spent.retain(|id| *id != l.id);
                for m in self.marks.iter_mut().filter(|m| m.tracked == Some(l.id)) {
                    m.tracked = None;
                }
            }
        }
        let rotted = p.id.is_some_and(|id| vanished(id, seen, last))
            && seen
                .here
                .is_some_and(|h| p.corpse.metres_from(h) <= EMPTY_METRES);
        if seen.kept == Some(true) || rotted {
            self.pending = None;
            self.spent.extend(p.id);
            self.save();
            return None;
        }
        if seen.kept.is_none() && now - p.at < SETTLE_SECONDS {
            self.pending = Some(p);
            return None;
        }
        self.pending = None;
        Some((CorpseNews::Marked, self.mark_pending(p)))
    }

    fn mark_pending(&mut self, p: Pending) -> u64 {
        let id = self.mark(p.corpse, p.at);
        if let Some(m) = self.marks.last_mut() {
            m.tracked = p.id;
        }
        id
    }

    /// The marked corpses' objects and places, and the ones seen to be gone.
    fn follow_marks(
        &mut self,
        seen: &Seen,
        last: &[Lying],
        now: f64,
        news: &mut Vec<(CorpseNews, u64)>,
    ) {
        let mut changed = false;
        for m in &mut self.marks {
            let (moved, went) = m.follow_object(seen, last, now);
            changed |= moved;
            if went || m.missing(seen, now) {
                m.gone = true;
                m.missing_since = None;
                changed = true;
                if self.record == Some(m.id) {
                    self.record = None;
                }
                if !m.opened {
                    news.push((CorpseNews::Gone, m.id));
                }
            }
        }
        if changed {
            self.save();
        }
    }

    /// Give each marker without an object the nearest corpse by its place that no other is for.
    fn take_up(&mut self, seen: &Seen) {
        let mut pairs: Vec<(f64, usize, ObjectId)> = Vec::new();
        for l in &seen.lying {
            if self.pending.is_some_and(|p| p.id == Some(l.id))
                || self.marks.iter().any(|m| m.tracked == Some(l.id))
            {
                continue;
            }
            let spent = self.spent.contains(&l.id);
            for (i, m) in self.marks.iter().enumerate() {
                let metres = m.corpse.metres_from(at(&l.place));
                if m.tracked.is_none()
                    && m.disowned != Some(l.id)
                    && (m.opened || !spent)
                    && metres <= SNAP_METRES
                {
                    pairs.push((metres, i, l.id));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, i, id) in pairs {
            if self.marks[i].tracked.is_none() && self.marks.iter().all(|m| m.tracked != Some(id)) {
                self.marks[i].tracked = Some(id);
            }
        }
    }

    /// The player's own corpse open: its marker is cleared, and [`Self::record`] goes on by it
    /// until it held something and now holds nothing.
    fn follow_opened(&mut self, seen: &Seen, news: &mut Vec<(CorpseNews, u64)>) {
        let Some((id, items)) = seen.opened else {
            self.held = false;
            return;
        };
        if !self.spent.contains(&id) {
            let opened = self.marked_as(id, seen);
            self.spent.push(id);
            if let Some(m) = opened.map(|i| &mut self.marks[i]) {
                m.tracked = Some(id);
                if !m.opened {
                    m.opened = true;
                    news.push((CorpseNews::Opened, m.id));
                    self.save();
                }
            }
        }
        let recorded = self
            .marks
            .iter()
            .any(|m| Some(m.id) == self.record && m.tracked == Some(id));
        if recorded && items == 0 && self.held {
            self.record = None;
            self.save();
        }
        self.held = recorded && (self.held || items > 0);
    }

    /// Which marker is the corpse `id`'s: the one that has it, else the nearest by it, or by the
    /// player while its place is not known.
    fn marked_as(&self, id: ObjectId, seen: &Seen) -> Option<usize> {
        if let Some(i) = self.marks.iter().position(|m| m.tracked == Some(id)) {
            return Some(i);
        }
        let lies = seen.lying.iter().find(|l| l.id == id);
        let here = seen.here.filter(|_| !seen.teleporting);
        self.marks
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                m.tracked
                    .is_none_or(|t| !seen.lying.iter().any(|l| l.id == t))
            })
            .filter_map(|(i, m)| {
                let metres = match lies {
                    Some(l) => {
                        let metres = m.corpse.metres_from(at(&l.place));
                        (metres <= SNAP_METRES).then_some(metres)
                    }
                    None => m
                        .corpse
                        .way(here?, seen.in_dungeon, seen.cell)
                        .map(|w| w.1)
                        .filter(|metres| *metres <= NEAR_METRES * 1.5),
                };
                Some((i, metres?))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// Out of the world: the death count, the corpses about and a death not yet marked are let
    /// go, and the last outside death is learnt anew on the way back in.
    pub fn out_of_world(&mut self) {
        self.deaths = None;
        self.pending = None;
        for m in &mut self.marks {
            m.tracked = None;
            m.disowned = None;
            m.missing_since = None;
        }
        self.lying.clear();
        self.outside = None;
        self.outside_changed = None;
    }

    /// Mark `corpse`, a death at `now`: its marker's number.
    pub fn mark(&mut self, corpse: Corpse, now: f64) -> u64 {
        self.numbered += 1;
        self.marks.push(Mark {
            died_at: Some(now),
            ..Mark::new(self.numbered, corpse)
        });
        self.record = Some(self.numbered);
        self.held = false;
        self.save();
        self.numbered
    }

    /// Remove the marker numbered `id`.
    pub fn forget(&mut self, id: u64) {
        if let Some(i) = self.marks.iter().position(|m| m.id == id) {
            let m = self.marks.remove(i);
            // Its corpse is not another marker's.
            self.spent.extend(m.tracked);
            if self.record == Some(id) {
                self.record = None;
            }
            self.save();
        }
    }

    fn save(&mut self) {
        // An opened corpse is kept only while the record goes by it.
        let record = self.record;
        self.marks.retain(|m| !m.opened || Some(m.id) == record);
        // A death not yet settled leaves the file's last outside death as it was.
        if self.pending.is_none() && self.outside.is_some() {
            self.recorded = self.outside;
        }
        let Some(path) = &self.path else {
            return;
        };
        let mut text: String = self.marks.iter().map(|m| mark_text(m, record)).collect();
        if let Some(o) = &self.recorded {
            text.push_str(&outside_text(o));
        }
        use pyreal_client_runtime::platform::files;
        let done = if !text.is_empty() {
            files::write(path, text)
        } else if files::exists(path) {
            files::remove_file(path)
        } else {
            Ok(())
        };
        if let Err(e) = done {
            tracing::warn!("the corpse markers were not kept: {e}");
        }
    }
}

/// Whether `l` came into the world this frame: an id not about last frame, or about elsewhere.
fn is_new(l: &Lying, last: &[Lying]) -> bool {
    last.iter()
        .find(|o| o.id == l.id)
        .is_none_or(|o| Corpse::outside(o.place).metres_from(at(&l.place)) > MOVED_METRES)
}

/// Whether the object `id`, about last frame, left the world this frame, outside a teleport.
fn vanished(id: ObjectId, seen: &Seen, last: &[Lying]) -> bool {
    !seen.teleporting && last.iter().any(|l| l.id == id) && !seen.lying.iter().any(|l| l.id == id)
}

/// Whether two of the game's last outside deaths are one.
fn same_place(a: Place, b: Place) -> bool {
    a.cell == b.cell && Corpse::outside(a).metres_from(at(&b)) < 0.5
}

/// `p` as `(ns, ew)`.
const fn at(p: &Place) -> (f64, f64) {
    (p.ns, p.ew)
}

/// The corpse as a place with no name.
const fn place(c: &Corpse) -> Waypoint {
    Waypoint {
        ns: c.ns,
        ew: c.ew,
        name: None,
    }
}

/// The file, in the settings folder, the markers kept for `who` are in.
#[must_use]
pub fn file_name(who: &str) -> String {
    let safe: String = who
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("horizon-corpse-{safe}.txt")
}

/// A corpse's lines in the file: `ns=`, `ew=`, `dungeon=` and, when known, `cell=` and `z=`.
#[must_use]
pub fn to_text(c: &Corpse) -> String {
    let mut text = format!(
        "ns={}\new={}\ndungeon={}\n",
        c.ns,
        c.ew,
        u8::from(c.in_dungeon)
    );
    if let Some(cell) = c.cell {
        text.push_str(&format!("cell={cell:08X}\n"));
    }
    if let Some(z) = c.z {
        text.push_str(&format!("z={z}\n"));
    }
    text
}

/// A marker's lines in the file: its corpse's, `id=`, and `gone=1`, `opened=1` and `record=0`
/// where they hold. 0.5.7 reads the last marker of a file.
fn mark_text(m: &Mark, record: Option<u64>) -> String {
    let mut text = to_text(&m.corpse);
    text.push_str(&format!("id={}\n", m.id));
    for (on, line) in [
        (m.gone, "gone=1\n"),
        (m.opened, "opened=1\n"),
        (Some(m.id) != record, "record=0\n"),
    ] {
        if on {
            text.push_str(line);
        }
    }
    text
}

/// The markers a file holds, each beginning at its `ns=`, and the number of the one the record
/// goes by. A file of 0.5.7 holds one marker, without a number.
fn parse_marks(text: &str) -> (Vec<Mark>, Option<u64>) {
    let mut blocks: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.starts_with("ns=") {
            blocks.push(String::new());
        }
        if let Some(b) = blocks.last_mut() {
            b.push_str(line);
            b.push('\n');
        }
    }
    let mut marks: Vec<Mark> = Vec::new();
    let mut record = None;
    for b in blocks {
        let Some(corpse) = parse(&b) else {
            continue;
        };
        let has = |line: &str| b.lines().any(|l| l == line);
        let above = marks.iter().map(|m| m.id).max().unwrap_or(0);
        let id = b
            .lines()
            .find_map(|l| l.strip_prefix("id=")?.parse::<u64>().ok())
            .filter(|id| *id > above)
            .unwrap_or(above + 1);
        if !has("record=0") {
            record = Some(id);
        }
        marks.push(Mark {
            gone: has("gone=1"),
            opened: has("opened=1"),
            ..Mark::new(id, corpse)
        });
    }
    (marks, record)
}

/// The last outside death's line in the file: `outside=` its landcell, north and east.
#[must_use]
pub fn outside_text(p: &Place) -> String {
    format!("outside={:08X} {} {}\n", p.cell, p.ns, p.ew)
}

/// The corpse a file holds; `None` for one that names no place.
#[must_use]
pub fn parse(text: &str) -> Option<Corpse> {
    let (mut ns, mut ew, mut in_dungeon, mut cell, mut z) = (None, None, false, None, None);
    for line in text.lines() {
        match line.split_once('=') {
            Some(("ns", v)) => ns = finite(v),
            Some(("ew", v)) => ew = finite(v),
            Some(("dungeon", v)) => in_dungeon = v.trim() == "1",
            Some(("cell", v)) => cell = u32::from_str_radix(v.trim(), 16).ok(),
            Some(("z", v)) => z = v.trim().parse::<f32>().ok().filter(|z| z.is_finite()),
            _ => {}
        }
    }
    Some(Corpse {
        ns: ns?,
        ew: ew?,
        in_dungeon,
        cell,
        z,
    })
}

/// The last outside death a file holds.
#[must_use]
pub fn parse_outside(text: &str) -> Option<Place> {
    let v = text.lines().find_map(|l| l.strip_prefix("outside="))?;
    let mut parts = v.split_whitespace();
    Some(Place {
        cell: u32::from_str_radix(parts.next()?, 16).ok()?,
        ns: finite(parts.next()?)?,
        ew: finite(parts.next()?)?,
        z: 0.0,
    })
}

fn finite(v: &str) -> Option<f64> {
    v.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// The marker's picture: a pale headstone with a cross on it, in a dark edge, its foot at the
/// middle of the bottom edge.
#[must_use]
pub fn mark_image() -> Image {
    // A round top over straight sides, as points about the stone's edge.
    let mut shape: Vec<(f32, f32)> = vec![(48.0, 61.0), (16.0, 61.0)];
    for i in 0..=12 {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a dozen steps.
        let a = std::f32::consts::PI * (1.0 - i as f32 / 12.0);
        shape.push((
            32.0 + 16.0 * pyreal_primitives::num::math::cosf(a),
            22.0 - 16.0 * pyreal_primitives::num::math::sinf(a),
        ));
    }
    let side = MARK_SIDE as usize;
    let mut bgra = vec![0; side * side * 4];
    for (i, px) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: within the picture's few pixels.
        let (x, y) = ((i % side) as f32 + 0.5, (i / side) as f32 + 0.5);
        let d = edge_distance(&shape, x, y);
        let in_cross = ((29.0..35.0).contains(&x) && (18.0..48.0).contains(&y))
            || ((22.0..42.0).contains(&x) && (25.0..31.0).contains(&y));
        let face = if in_cross { CROSS } else { STONE };
        let fill = ((-d - 3.5) + 0.5).clamp(0.0, 1.0);
        let cover = (0.5 - d).clamp(0.0, 1.0);
        let edge = crate::ui::waypoint::EDGE;
        let mix = |e: u8, f: u8| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            // LINT-OK: a colour channel between two in range.
            {
                (f32::from(e) * (1.0 - fill) + f32::from(f) * fill) as u8
            }
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: a coverage in 0..1 scaled to a byte.
        px.copy_from_slice(&[
            mix(edge[2], face[2]),
            mix(edge[1], face[1]),
            mix(edge[0], face[0]),
            (cover * 255.0) as u8,
        ]);
    }
    Image {
        width: MARK_SIDE,
        height: MARK_SIDE,
        bgra,
    }
}

/// The stone's foot in its picture, as a share of its side from the top.
pub const MARK_FOOT: f32 = 61.0 / 64.0;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::waypoint::METRES_PER_UNIT;

    fn units(metres: f64) -> f64 {
        metres / METRES_PER_UNIT
    }

    /// The one thing that changed in a frame, if any.
    fn news(m: &mut CorpseMarker, seen: &Seen, now: f64) -> Option<CorpseNews> {
        let all = m.follow(seen, now);
        assert!(all.len() <= 1, "{all:?}");
        all.first().map(|(n, _)| *n)
    }

    fn forget_newest(m: &mut CorpseMarker) {
        let id = m.shown().next_back().expect("one marked").id;
        m.forget(id);
    }

    fn seen(deaths: i32, here: (f64, f64)) -> Seen {
        Seen {
            deaths: Some(deaths),
            here: Some(here),
            ..Seen::default()
        }
    }

    /// The death cost something.
    fn lost(s: Seen) -> Seen {
        Seen {
            kept: Some(false),
            ..s
        }
    }

    /// A landcell on the land about `(ns, ew)`, and the place there.
    fn outside(ns: f64, ew: f64) -> Place {
        let (bx, x) = split(ew);
        let (by, y) = split(ns);
        let p = Place::at((bx << 24) | (by << 16) | 0x0001, x, y, 0.0);
        assert!((p.ns - ns).abs() < 1e-3 && (p.ew - ew).abs() < 1e-3);
        p
    }

    fn split(coord: f64) -> (u32, f32) {
        let m = (coord + 101.95) * 240.0;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let block = (m / 192.0) as u32;
        #[allow(clippy::cast_possible_truncation)]
        let x = (m - f64::from(block) * 192.0) as f32;
        (block, x)
    }

    fn lying(id: u32, place: Place) -> Lying {
        Lying {
            id: ObjectId(id),
            place,
        }
    }

    /// The marker, with a death at `at` marked and its corpse object `0x8000_0001` lying there.
    fn marked(at: (f64, f64)) -> CorpseMarker {
        let mut m = CorpseMarker::default();
        news(&mut m, &seen(1, at), 0.0);
        let corpse = vec![lying(0x8000_0001, outside(at.0, at.1))];
        let s = Seen {
            lying: corpse,
            ..lost(seen(2, at))
        };
        assert_eq!(news(&mut m, &s, 1.0), Some(CorpseNews::Marked));
        assert_eq!(m.marks[0].tracked, Some(ObjectId(0x8000_0001)));
        m
    }

    #[test]
    fn a_death_is_marked_once_it_cost_something_and_the_first_count_seen_is_no_death() {
        let mut m = CorpseMarker::default();
        assert_eq!(
            news(&mut m, &seen(4, (42.0, 33.0)), 0.0),
            None,
            "logging in"
        );
        assert_eq!(
            news(&mut m, &seen(5, (42.1, 33.2)), 1.0),
            None,
            "not said yet"
        );
        assert_eq!(m.newest(), None);
        assert_eq!(
            news(&mut m, &lost(seen(5, (42.1, 33.2))), 3.0),
            Some(CorpseNews::Marked)
        );
        assert_eq!(
            m.newest(),
            Some(Corpse {
                ns: 42.1,
                ew: 33.2,
                in_dungeon: false,
                cell: None,
                z: None,
            })
        );
        let w = m.newest().and_then(|c| c.waypoint("Ardent")).unwrap();
        assert_eq!(w.label(), "Corpse of Ardent");
        assert!(m.newest().unwrap().is_followed(Some(&w)));
        // Unsaid, the place is marked after a while all the same.
        forget_newest(&mut m);
        news(&mut m, &seen(6, (10.0, 10.0)), 10.0);
        assert_eq!(news(&mut m, &seen(6, (10.0, 10.0)), 29.0), None);
        assert_eq!(
            news(&mut m, &seen(6, (10.0, 10.0)), 30.0),
            Some(CorpseNews::Marked)
        );
    }

    #[test]
    fn a_death_mid_recall_is_marked_where_the_game_lays_the_corpse() {
        // Mid-recall: the count rises with the player at the lifestone, far from the corpse.
        let stone = (12.0, 30.0);
        let fell = outside(42.25, 33.5);
        let mut m = CorpseMarker::default();
        let mut s = Seen {
            last_outside: Some(outside(1.0, 1.0)),
            ..seen(1, stone)
        };
        news(&mut m, &s, 0.0);
        s.deaths = Some(2);
        news(&mut m, &s, 1.0);
        // The game's last outside death, then the corpse itself, come just after.
        s.last_outside = Some(fell);
        news(&mut m, &s, 2.0);
        assert_eq!(m.newest(), None);
        s.lying = vec![lying(0x8000_0002, fell)];
        assert_eq!(
            news(&mut m, &lost(s.clone()), 3.0),
            Some(CorpseNews::Marked)
        );
        let c = m.newest().unwrap();
        assert!(
            (c.ns - 42.25).abs() < 1e-3 && (c.ew - 33.5).abs() < 1e-3,
            "{c:?}"
        );
        assert!(!c.in_dungeon);
        assert_eq!(m.marks[0].tracked, Some(ObjectId(0x8000_0002)));

        // In a dungeon there is no outside death: the corpse object gives the place.
        let deep = Place {
            ns: 1.0,
            ew: 90.0,
            cell: 0x0160_0123,
            z: -6.0,
        };
        let mut m = CorpseMarker::default();
        let here = Seen {
            cell: Some(0x0170_0110),
            in_dungeon: true,
            ..seen(1, (1.5, 91.0))
        };
        news(&mut m, &here, 0.0);
        news(
            &mut m,
            &Seen {
                deaths: Some(2),
                ..here.clone()
            },
            1.0,
        );
        let come = Seen {
            deaths: Some(2),
            lying: vec![lying(0x8000_0003, deep)],
            kept: Some(false),
            ..here
        };
        assert_eq!(news(&mut m, &come, 2.0), Some(CorpseNews::Marked));
        assert_eq!(
            m.newest(),
            Some(Corpse {
                ns: 1.0,
                ew: 90.0,
                in_dungeon: true,
                cell: Some(0x0160_0123),
                z: Some(-6.0),
            })
        );
    }

    #[test]
    fn a_death_that_kept_every_item_marks_nothing_and_leaves_the_old_corpse_marked() {
        let at = (42.0, 33.0);
        let mut m = marked(at);
        let old = m.newest();
        news(&mut m, &seen(3, (10.0, 10.0)), 50.0);
        let kept = Seen {
            kept: Some(true),
            ..seen(3, (10.0, 10.0))
        };
        assert_eq!(news(&mut m, &kept, 52.0), None);
        assert_eq!(news(&mut m, &seen(3, (10.0, 10.0)), 100.0), None, "settled");
        assert_eq!(m.newest(), old);
    }

    #[test]
    fn an_empty_corpse_rotting_at_once_marks_nothing() {
        let at = (42.0, 33.0);
        let stone = (at.0 + units(40.0), at.1);
        let mut m = CorpseMarker::default();
        news(&mut m, &seen(1, at), 0.0);
        news(&mut m, &seen(2, at), 1.0);
        let corpse = Seen {
            lying: vec![lying(0x8000_0004, outside(at.0, at.1))],
            ..seen(2, stone)
        };
        news(&mut m, &corpse, 4.0);
        news(&mut m, &corpse, 10.0);
        // Gone fifteen seconds on, in sight of the lifestone.
        assert_eq!(news(&mut m, &seen(2, stone), 19.0), None);
        assert_eq!(news(&mut m, &seen(2, stone), 40.0), None);
        assert_eq!(m.newest(), None);
    }

    #[test]
    fn a_corpse_vanishing_close_by_decayed_and_one_vanishing_far_off_left_sight() {
        let at = (42.0, 33.0);
        let spot = outside(at.0, at.1);
        let there = |here: (f64, f64)| Seen {
            lying: vec![lying(0x8000_0001, spot)],
            ..seen(2, here)
        };
        // Walked off 150 m: it is out of sight, not gone.
        let mut m = marked(at);
        let far = (at.0 + units(150.0), at.1);
        news(&mut m, &there(far), 600.0);
        assert_eq!(news(&mut m, &seen(2, far), 601.0), None);
        assert!(m.newest().is_some());
        // Back by it, it vanishes before the player's eyes.
        let by = (at.0 + units(6.0), at.1);
        news(&mut m, &there(by), 700.0);
        assert_eq!(news(&mut m, &seen(2, by), 701.0), Some(CorpseNews::Gone));
        assert!(m.marks[0].gone && m.newest().is_some(), "its marker stays");
        assert_eq!(m.record(), None);

        // Its id come back at another place is another object: that one's going is nothing.
        let mut m = marked(at);
        news(&mut m, &there(by), 600.0);
        let elsewhere = Seen {
            lying: vec![lying(0x8000_0001, outside(at.0 + units(5.0), at.1))],
            ..seen(2, by)
        };
        news(&mut m, &elsewhere, 601.0);
        assert_eq!(m.marks[0].tracked, None);
        news(&mut m, &elsewhere, 602.0);
        assert_eq!(m.marks[0].tracked, None, "not taken up again");
        let kept = Seen {
            corpse_metres: Some(1.0),
            ..seen(2, by)
        };
        assert_eq!(news(&mut m, &kept, 603.0), None);
        assert!(m.newest().is_some());
    }

    #[test]
    fn a_marker_clears_when_its_corpse_is_opened_or_by_hand_and_stays_when_it_is_gone() {
        let at = (42.0, 33.0);
        let mut m = CorpseMarker::default();
        news(&mut m, &seen(1, at), 0.0);
        news(&mut m, &lost(seen(2, at)), 1.0);
        assert!(m.newest().is_some());
        // Standing by it while it is laid, then away from it after the grace: kept.
        assert_eq!(news(&mut m, &seen(2, at), 2.0), None);
        assert_eq!(news(&mut m, &seen(2, (40.0, 33.0)), 100.0), None);
        // Opened as it arrives empty, then filled, then emptied. The marker clears at once, and
        // the record RynthSuite goes by once it is emptied.
        let open = |n| Seen {
            opened: Some((ObjectId(0x8000_0009), n)),
            corpse_metres: Some(1.0),
            ..seen(2, at)
        };
        assert_eq!(news(&mut m, &open(0), 101.0), Some(CorpseNews::Opened));
        assert_eq!(m.newest(), None);
        assert!(m.record().is_some(), "its items not come yet");
        assert_eq!(news(&mut m, &open(3), 102.0), None);
        assert!(m.record().is_some());
        assert_eq!(news(&mut m, &open(0), 103.0), None);
        assert_eq!(m.record(), None);
        assert!(m.marks.is_empty());

        // Back by the place with no corpse there for five seconds: it is gone, said once.
        news(&mut m, &lost(seen(3, at)), 200.0);
        let by = (at.0 + units(8.0), at.1);
        assert_eq!(news(&mut m, &seen(3, by), 300.0), None);
        assert_eq!(news(&mut m, &seen(3, by), 304.0), None);
        assert!(m.record().is_some());
        assert_eq!(news(&mut m, &seen(3, by), 305.0), Some(CorpseNews::Gone));
        for t in [306.0, 320.0, 9000.0] {
            assert_eq!(news(&mut m, &seen(3, by), t), None);
        }
        assert!(m.newest().is_some(), "its marker stays");
        assert_eq!(m.record(), None);
        assert_eq!(m.newest_outside(), None);
        forget_newest(&mut m);
        assert_eq!(m.newest(), None);
        // While the corpse is there, it is not gone.
        news(&mut m, &lost(seen(4, at)), 9400.0);
        let there = Seen {
            corpse_metres: Some(3.0),
            ..seen(4, by)
        };
        for t in [9500.0, 9510.0, 9520.0] {
            assert_eq!(news(&mut m, &there, t), None);
        }
        assert!(m.record().is_some());
    }

    #[test]
    fn each_corpse_has_its_marker_and_opening_one_clears_only_its_own() {
        // The second fell 5 m from the first.
        let (a, b) = ((42.0, 33.0), (42.0 + units(5.0), 33.0));
        let (first, second) = (
            lying(0x8000_0001, outside(a.0, a.1)),
            lying(0x8000_0002, outside(b.0, b.1)),
        );
        let mut m = marked(a);
        let both = Seen {
            lying: vec![first, second],
            ..lost(seen(3, b))
        };
        assert_eq!(news(&mut m, &both, 100.0), Some(CorpseNews::Marked));
        assert_eq!(m.shown().count(), 2);
        assert_eq!(m.record(), m.newest());
        let ids: Vec<_> = m.marks.iter().map(|m| m.tracked).collect();
        assert_eq!(ids, [Some(first.id), Some(second.id)]);
        // The first opened, items left in it, shut, and opened again.
        let open = |id| Seen {
            opened: id,
            lying: vec![first, second],
            ..seen(3, a)
        };
        let one = Some((first.id, 4));
        assert_eq!(news(&mut m, &open(one), 200.0), Some(CorpseNews::Opened));
        for (t, id) in [(201.0, one), (202.0, None), (203.0, one), (204.0, None)] {
            assert_eq!(news(&mut m, &open(id), t), None);
        }
        assert_eq!(m.shown().count(), 1);
        let left = m.newest().unwrap();
        assert!((left.ns - b.0).abs() < 1e-3, "{left:?}");
        assert_eq!(
            m.record(),
            Some(left),
            "RynthSuite still goes by the newest"
        );
        // The newest forgotten by hand, the record does not fall back on an older one.
        let mut m = marked(a);
        m.follow(&both, 100.0);
        forget_newest(&mut m);
        assert_eq!(m.shown().count(), 1);
        assert_eq!(m.record(), None);
    }

    #[test]
    fn a_death_soon_after_another_marks_both() {
        let (a, b) = ((42.0, 33.0), (45.0, 30.0));
        let mut m = CorpseMarker::default();
        m.follow(&seen(1, a), 0.0);
        m.follow(&seen(2, a), 1.0);
        assert_eq!(m.newest(), None, "not said yet");
        assert_eq!(m.follow(&seen(3, b), 12.0), [(CorpseNews::Marked, 1)]);
        assert_eq!(
            news(&mut m, &lost(seen(3, b)), 14.0),
            Some(CorpseNews::Marked)
        );
        let places: Vec<_> = m.shown().map(|m| m.corpse.ns).collect();
        assert_eq!(places, [a.0, b.0]);
    }

    #[test]
    fn the_file_keeps_each_marker_and_reads_a_file_of_0_5_7() {
        let old = "ns=42\new=33\ndungeon=0\ncell=A9B40017\nz=1.5\noutside=A9B40017 42 33\n";
        let (marks, record) = parse_marks(old);
        assert_eq!((marks.len(), marks[0].id, record), (1, 1, Some(1)));
        assert_eq!(Some(marks[0].corpse), parse(old));

        let corpse = |ns| Corpse {
            ns,
            ..marks[0].corpse
        };
        let all = [
            Mark {
                gone: true,
                ..Mark::new(2, corpse(1.0))
            },
            Mark::new(5, corpse(2.0)),
            Mark {
                opened: true,
                ..Mark::new(6, corpse(3.0))
            },
        ];
        let text: String = all.iter().map(|m| mark_text(m, Some(6))).collect();
        assert_eq!(parse_marks(&text), (all.to_vec(), Some(6)));
        assert_eq!(parse(&text), Some(corpse(3.0)), "as 0.5.7 reads it");
        // With no record, none is taken for it.
        let text = mark_text(&all[1], None);
        assert_eq!(parse_marks(&text), (vec![all[1].clone()], None));
    }

    #[test]
    fn a_dungeon_s_corpse_is_shown_only_in_its_landblock_and_has_no_waypoint() {
        let mut m = CorpseMarker::default();
        let down = |deaths, here, cell| Seen {
            in_dungeon: true,
            cell: Some(cell),
            kept: Some(false),
            ..seen(deaths, here)
        };
        news(&mut m, &down(1, (1.0, 90.0), 0x0160_0110), 0.0);
        news(&mut m, &down(2, (1.0, 90.0), 0x0160_0110), 1.0);
        assert!(m.newest().is_some_and(|c| c.in_dungeon));
        assert_eq!(m.newest().and_then(|c| c.waypoint("Ardent")), None);
        assert!(m
            .newest()
            .unwrap()
            .way((1.0 + units(250.0), 90.0), true, Some(0x0160_0150))
            .is_some());
        assert!(
            m.newest()
                .unwrap()
                .way((1.0, 90.0), false, Some(0x0160_0001))
                .is_none(),
            "outdoors"
        );
        assert!(
            m.newest()
                .unwrap()
                .way((1.0 + units(50.0), 90.0), true, Some(0x0161_0100))
                .is_none(),
            "the next landblock is another dungeon"
        );
        assert!(m
            .newest()
            .unwrap()
            .way((1.0 + units(50.0), 90.0), true, None)
            .is_some());
        assert!(m
            .newest()
            .unwrap()
            .way((1.0 + units(500.0), 90.0), true, None)
            .is_none());
    }

    #[test]
    fn a_dungeon_s_corpse_keeps_its_height_and_its_place_in_its_landblock() {
        let p = Place::at(0x01F6_0102, 52.0, -80.0, 0.5);
        let c = Corpse {
            in_dungeon: true,
            ..Corpse::outside(p)
        };
        assert_eq!(parse(&to_text(&c)), Some(c));
        let (block, (x, y)) = c.local().unwrap();
        assert_eq!(block, 0x01F6);
        assert!(
            (x - 52.0).abs() < 1e-3 && (y + 80.0).abs() < 1e-3,
            "{x} {y}"
        );
        // A level above or below is apart; one with no height known is not.
        assert!(c.level_apart(Some(-12.0)) && !c.level_apart(Some(2.0)));
        assert!(!c.level_apart(None) && !Corpse { z: None, ..c }.level_apart(Some(-12.0)));
    }

    #[test]
    fn a_marker_is_kept_per_character_and_a_death_not_seen_is_marked_at_login() {
        let dir = std::env::temp_dir().join(format!("pyreal-corpse-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let who = "127.0.0.1:9000|Ardent";
        let first = outside(12.3, -45.6);
        let mut m = CorpseMarker::default();
        m.load_for(Some(&dir), who);
        let s = Seen {
            last_outside: Some(first),
            ..lost(seen(7, (12.3, -45.6)))
        };
        news(&mut m, &s, 0.0);
        news(
            &mut m,
            &Seen {
                deaths: Some(8),
                ..s.clone()
            },
            1.0,
        );
        let mut other = CorpseMarker::default();
        other.load_for(Some(&dir), "127.0.0.1:9000|Bram");
        assert_eq!(other.newest(), None);
        let mut again = CorpseMarker::default();
        again.load_for(Some(&dir), who);
        assert_eq!(again.newest(), m.newest());
        // The count is learnt anew after loading: no death is read into it.
        assert_eq!(news(&mut again, &s, 2.0), None);
        // Recovered, it stays forgotten at the next login: the outside death is the same.
        forget_newest(&mut again);
        let mut back = CorpseMarker::default();
        back.load_for(Some(&dir), who);
        assert_eq!(news(&mut back, &s, 0.0), None);
        assert_eq!(back.newest(), None);
        // A death elsewhere since, as another client saw it, is marked at login.
        let since = outside(-20.0, 60.0);
        let mut back = CorpseMarker::default();
        back.load_for(Some(&dir), who);
        let login = Seen {
            last_outside: Some(since),
            ..seen(9, (0.0, 0.0))
        };
        assert_eq!(news(&mut back, &login, 0.0), Some(CorpseNews::Marked));
        assert_eq!(back.newest(), Some(Corpse::outside(since)));
        forget_newest(&mut back);
        back.out_of_world();
        let mut gone = CorpseMarker::default();
        gone.load_for(Some(&dir), who);
        assert_eq!(
            news(&mut gone, &login, 0.0),
            None,
            "recorded once forgotten"
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
