//! Hunting in a dungeon, ported from RynthAi's `DungeonHunt.cs` (2026-11-28, with the rounds of
//! 2026-12-11): the outdoor hunt's way (walk to the next monster) inside a dungeon, with looking
//! for them in place of the patrol's walk through every room.
//!
//! What the client is told rests on the server's rule (ACE's `ObjectMaint`): in a dungeon cell a
//! player is sent the objects in that cell and in the cells on its visible-cell list (the cell
//! file's list, [`Node::visible`]), a new one only within [`CLAMP_M`] (flat), and the client drops
//! an object that has been out of those cells for [`CULL_SEC`]. So a cell on the list of a cell
//! the character stood in, near enough, holds no monster unless the client knows one there: it is
//! seen, without walking into it. Pure: the host passes the map, the walking distances from the
//! character's cell (shut doors, portals' openings and lava/acid left out), the monsters combat
//! would fight and the clock, and lays the walk a [`Decision`] asks for.
//!
//! The next goal, in order:
//!   1. a monster the client knows, reachable on foot: the highest priority, then the shortest
//!      walk;
//!   2. where a monster was last seen, when the client has dropped it (out of sight 25 s) and it
//!      wasn't killed: kept until the character has been there (or right by,
//!      [`DungeonHunt::gone_near_m`]). Chosen before a monster the client knows only when its walk
//!      is more than [`DungeonHunt::switch_shorter_yd`] shorter. A monster walked to that the
//!      client drops stays the goal (its last spot), and on the way to a last-seen spot another
//!      monster takes over only as it would from a monster: the walk doesn't turn round each time
//!      the client's list comes and goes;
//!   3. the look-out: the cell from which the most cells not seen yet would be seen, a near one
//!      first (the count over 1 + walk / [`DungeonHunt::look_far_yd`]); entering it isn't needed,
//!      so most rooms are only looked into;
//!   4. nothing of that left: the cells seen longest ago are looked at again
//!      ([`DungeonHunt::max_relooks`] times);
//!   5. then what only a jump down reaches ([`DungeonHunt::beyond`]): one way, so last. Pyreal's
//!      host has no jumps and never asks for it;
//!   6. done: it waits, and starts again when a monster shows.
//!
//! The rounds: every cell a monster was found in is a [`Haunt`], with when its last monster went
//! and how long the next one took to show. With [`DungeonHunt::rounds`] on, once monsters have
//! been found 3, 4 and 6 give way to the rounds: the goal is the haunt (or the look-out) worth
//! the most monsters per second of getting there, the wait for it to be back counted
//! ([`DungeonHunt::best_haunt`]); a haunt found empty when it was due is due later, one found
//! full again sooner is due sooner. Cells where no monster was ever found are not gone back to,
//! except for a look every [`DungeonHunt::cold_relook_sec`] when the next haunt is more than
//! [`DungeonHunt::spare_for_look_sec`] from being back. Turning back the way it came costs
//! [`DungeonHunt::reverse_yd`] of walk, so of two goals worth the same the one straight on is
//! taken.
//!
//! RynthAi works in world metres and calls them yards; here places are metres in the landblock's
//! own space, which differ from the world's by the landblock's corner only, and the names keep
//! RynthAi's. The clock is seconds.

use std::collections::{BTreeMap, BTreeSet};

use super::graph::{Graph, Node};
use super::order::fixed;

/// ACE's `InitialClamp_Dist`: a new object is sent only this close (metres, flat).
pub const CLAMP_M: f64 = 112.5;
/// A cell counts as seen when its middle is this close: under the clamp, for the cell's own size.
pub const SEEN_REACH_M: f64 = 90.0;
/// ACE's `DestructionTime`: the client drops an object this long out of sight.
pub const CULL_SEC: f64 = 25.0;

/// What a goal is (`GoalKind`), numbered as RynthAi numbers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GoalKind {
    #[default]
    None = 0,
    Monster = 1,
    LastSeen = 2,
    Look = 3,
    Jump = 4,
    Haunt = 5,
}

impl GoalKind {
    /// The kind as `radunhunt[]` names it (RynthAi's name in lower case).
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Monster => "monster",
            Self::LastSeen => "lastseen",
            Self::Look => "look",
            Self::Jump => "jump",
            Self::Haunt => "haunt",
        }
    }
}

/// Where to go: the monster (`id`), the spot, its cell, and why (`Goal`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Goal {
    pub kind: GoalKind,
    pub id: u32,
    pub cell: u32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub name: String,
    /// The cells it would show (a look-out), or the most monsters it held (a haunt).
    pub gain: i32,
    /// The walk there, metres.
    pub walk_yd: f64,
    pub why: String,
}

impl Goal {
    /// No goal (`Goal.Nothing`).
    #[must_use]
    pub fn nothing() -> Self {
        Self::default()
    }

    fn at(kind: GoalKind, id: u32, cell: u32, (x, y, z): (f64, f64, f64), name: &str) -> Self {
        Self {
            kind,
            id,
            cell,
            x,
            y,
            z,
            name: name.to_owned(),
            ..Self::default()
        }
    }
}

/// What to do (`Act`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// Keep walking (or waiting) as now.
    Keep,
    /// Walk to the decision's goal.
    Walk,
    /// Nothing to go to: wait.
    Idle,
}

/// What to do: keep walking, walk to the goal (laid again when `replan` on the same goal), or
/// wait (`Decision`).
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    pub act: Act,
    pub goal: Goal,
    pub replan: bool,
}

impl Decision {
    fn new(act: Act, goal: Goal) -> Self {
        Self {
            act,
            goal,
            replan: false,
        }
    }
}

/// A monster combat would fight (`OutdoorHunt.Candidate`): its place in its landblock's space.
#[derive(Debug, Clone, PartialEq)]
pub struct HuntMonster {
    pub id: u32,
    pub name: String,
    pub cell: u32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Its rule's priority, the higher first.
    pub priority: i32,
}

#[derive(Debug, Clone)]
struct Sighting {
    id: u32,
    name: String,
    cell: u32,
    x: f64,
    y: f64,
    z: f64,
    at: f64,
    live: bool,
    in_view_since: Option<f64>,
    haunt: u32,
    priority: i32,
}

/// A cell monsters have been found in (`Haunt`). `live`: the ones there now (or remembered out
/// of sight); `empty_since`: when the last of them went. How long the next takes to show is
/// bracketed: `lo_sec` the longest it was seen still empty, `hi_sec` the shortest it was found
/// full again.
#[derive(Debug, Clone, PartialEq)]
pub struct Haunt {
    pub cell: u32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub name: String,
    pub live: i32,
    pub max_live: i32,
    pub found: i32,
    pub empty_since: Option<f64>,
    pub checked_at: f64,
    pub lo_sec: f64,
    pub hi_sec: f64,
    pub ids: BTreeSet<u32>,
}

/// The dungeon hunt (`DungeonHunt`). Its settings are RynthAi's, in metres and seconds.
#[derive(Debug, Clone)]
pub struct DungeonHunt {
    /// A look-out's count of new cells is divided by (1 + its walk / this): twice as far counts a
    /// third.
    pub look_far_yd: f64,
    /// The walk to a monster is laid again when it has moved this far from where the walk ends.
    pub replan_moved_yd: f64,
    /// And at least this often while walking to one (it may have turned a corner).
    pub replan_max_sec: f64,
    /// At the walk's end: within this (flat) of the goal.
    pub arrived_yd: f64,
    /// At a monster this long with no fight (something between, combat won't take it): it is
    /// left.
    pub no_fight_sec: f64,
    /// A monster or a cell that couldn't be walked to (or fought) is left this long.
    pub skip_sec: f64,
    /// A last-seen spot is forgotten after this long.
    pub remember_sec: f64,
    /// Its cell in view from close by this long and the monster not back: it isn't there any more.
    pub forget_in_view_sec: f64,
    /// A monster gone from the client is taken to be gone for good (not just out of sight) only
    /// when its cell is in view from this close (flat, on the character's level). Farther off
    /// the client's list comes and goes as the character moves: those are gone to.
    pub gone_near_m: f64,
    /// "On the character's level": within this of its height.
    pub gone_near_z: f64,
    /// A monster combat left (dead, ignored) that the client drops within this is dead,
    /// wherever it was.
    pub left_sec: f64,
    /// With nothing left, cells seen this long ago count as not seen (a monster may have walked
    /// in since).
    pub relook_after_sec: f64,
    pub max_relooks: i32,
    /// A better monster replaces the one walked to only when its walk is this much shorter.
    pub switch_shorter_yd: f64,

    /// The rounds on. Off (as [`Self::start`] leaves it unless asked): the hunt waits when
    /// everything has been looked at.
    pub rounds: bool,
    /// A haunt whose monsters have never been seen to come back is taken to be back after this
    /// long.
    pub default_respawn_sec: f64,
    pub min_respawn_sec: f64,
    pub max_respawn_sec: f64,
    /// A haunt seen still empty this long after its last monster went is forgotten.
    pub forget_haunt_sec: f64,
    /// The character's run, for the time a walk takes (metres a second).
    pub run_yd_per_sec: f64,
    /// Added to every goal's time: what stopping, turning and starting costs.
    pub goal_fixed_sec: f64,
    /// A goal whose walk starts back the way the character came counts as this much farther.
    pub reverse_yd: f64,
    /// With the next haunt this far from being back on arrival, cells seen long ago are looked
    /// at meanwhile ...
    pub spare_for_look_sec: f64,
    /// ... the cells seen this long ago or more.
    pub cold_relook_sec: f64,

    active: bool,
    landblock: u32,
    current: Goal,
    relooks: i32,
    done: bool,
    note: String,

    seen_at: BTreeMap<u32, f64>,
    in_view: BTreeSet<u32>,
    me: (f64, f64, f64),
    left: BTreeMap<u32, f64>,
    sightings: BTreeMap<u32, Sighting>,
    skip: BTreeMap<u32, f64>,
    skip_cell: BTreeMap<u32, f64>,
    haunts: BTreeMap<u32, Haunt>,
    last_cell: u32,
    came_from: u32,
    first_hop: Option<BTreeMap<u32, u32>>,
    walked_at: f64,
    walked_to: (f64, f64, f64),
    arrived_at: Option<f64>,
    notes: Vec<String>,
}

impl Default for DungeonHunt {
    fn default() -> Self {
        Self {
            look_far_yd: 40.0,
            replan_moved_yd: 4.0,
            replan_max_sec: 8.0,
            arrived_yd: 2.5,
            no_fight_sec: 4.0,
            skip_sec: 90.0,
            remember_sec: 600.0,
            forget_in_view_sec: 3.0,
            gone_near_m: 25.0,
            gone_near_z: 4.0,
            left_sec: 30.0,
            relook_after_sec: 180.0,
            max_relooks: 2,
            switch_shorter_yd: 20.0,
            rounds: false,
            default_respawn_sec: 300.0,
            min_respawn_sec: 20.0,
            max_respawn_sec: 3600.0,
            forget_haunt_sec: 3600.0,
            run_yd_per_sec: 4.0,
            goal_fixed_sec: 5.0,
            reverse_yd: 25.0,
            spare_for_look_sec: 45.0,
            cold_relook_sec: 900.0,
            active: false,
            landblock: 0,
            current: Goal::nothing(),
            relooks: 0,
            done: false,
            note: String::new(),
            seen_at: BTreeMap::new(),
            in_view: BTreeSet::new(),
            me: (0.0, 0.0, f64::NAN),
            left: BTreeMap::new(),
            sightings: BTreeMap::new(),
            skip: BTreeMap::new(),
            skip_cell: BTreeMap::new(),
            haunts: BTreeMap::new(),
            last_cell: 0,
            came_from: 0,
            first_hop: None,
            walked_at: 0.0,
            walked_to: (0.0, 0.0, 0.0),
            arrived_at: None,
            notes: Vec::new(),
        }
    }
}

/// The cells a cell sees: its visible-cell list, or (a map without the list) the cells next door
/// (`SeenFrom`).
#[must_use]
pub fn seen_from(n: &Node) -> &[u32] {
    n.visible.as_deref().unwrap_or(&n.neighbors)
}

/// A cell's middle as the hunt takes it: its origin (`Middle`).
const fn middle(n: &Node) -> (f64, f64) {
    (n.x, n.y)
}

fn flat(ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    ((ax - bx) * (ax - bx) + (ay - by) * (ay - by)).sqrt()
}

/// A number as C#'s `0` format writes it.
fn whole(v: f64) -> String {
    fixed(v, 0)
}

/// The goal in a few words (`Describe`).
#[must_use]
pub fn describe(g: &Goal) -> String {
    match g.kind {
        GoalKind::Monster => format!("'{}' 0x{:08X} in {:08X}", g.name, g.id, g.cell),
        GoalKind::LastSeen => format!(
            "where '{}' 0x{:08X} was last seen, {:08X}",
            g.name, g.id, g.cell
        ),
        GoalKind::Look => format!("a look from {:08X}", g.cell),
        GoalKind::Haunt => format!("where '{}' is found, {:08X}", g.name, g.cell),
        GoalKind::Jump if g.id != 0 => format!(
            "'{}' 0x{:08X} in {:08X} by a jump down",
            g.name, g.id, g.cell
        ),
        GoalKind::Jump => format!("{:08X} by a jump down", g.cell),
        GoalKind::None => "nothing".to_owned(),
    }
}

impl DungeonHunt {
    /// A hunt with RynthAi's settings, not started.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Hunting (`Active`).
    #[must_use]
    pub const fn active(&self) -> bool {
        self.active
    }

    /// The dungeon hunted, its landblock (`Landblock`).
    #[must_use]
    pub const fn landblock(&self) -> u32 {
        self.landblock
    }

    /// The goal walked to (`Current`).
    #[must_use]
    pub const fn current(&self) -> &Goal {
        &self.current
    }

    /// The times the cells were looked at again (`Relooks`).
    #[must_use]
    pub const fn relooks(&self) -> i32 {
        self.relooks
    }

    /// Nothing left to go to: it waits (`Done`).
    #[must_use]
    pub const fn done(&self) -> bool {
        self.done
    }

    /// The last note (`Note`).
    #[must_use]
    pub fn note(&self) -> &str {
        &self.note
    }

    /// The notes since they were last taken (`PendingNotes`, `ClearNotes`).
    pub fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    fn say(&mut self, note: String) {
        self.note.clone_from(&note);
        self.notes.push(note);
    }

    /// The cells seen (`SeenCount`).
    #[must_use]
    pub fn seen_count(&self) -> usize {
        self.seen_at.len()
    }

    /// The monsters remembered where they were last seen (`RememberedCount`).
    #[must_use]
    pub fn remembered_count(&self) -> usize {
        self.sightings.values().filter(|s| !s.live).count()
    }

    /// The monsters it keeps by id, listed or remembered: those [`Self::observe`] may ask the
    /// client about.
    #[must_use]
    pub fn watched(&self) -> Vec<u32> {
        self.sightings.keys().copied().collect()
    }

    /// The places monsters were found (`HauntCount`).
    #[must_use]
    pub fn haunt_count(&self) -> usize {
        self.haunts.len()
    }

    /// The places monsters were found, by cell (`Haunts`).
    #[must_use]
    pub const fn haunts(&self) -> &BTreeMap<u32, Haunt> {
        &self.haunts
    }

    /// The place monsters were found in `cell` (`HauntAt`).
    #[must_use]
    pub fn haunt_at(&self, cell: u32) -> Option<&Haunt> {
        self.haunts.get(&cell)
    }

    /// The cells in view at the last look (`InView`).
    #[must_use]
    pub const fn in_view(&self) -> &BTreeSet<u32> {
        &self.in_view
    }

    /// Whether `cell` has been seen (`IsSeen`).
    #[must_use]
    pub fn is_seen(&self, cell: u32) -> bool {
        self.seen_at.contains_key(&cell)
    }

    /// The hunt starts afresh in `landblock` (`Start`).
    pub fn start(&mut self, landblock: u32, rounds: bool) {
        self.active = true;
        self.rounds = rounds;
        self.landblock = landblock;
        self.current = Goal::nothing();
        self.relooks = 0;
        self.done = false;
        self.note.clear();
        self.seen_at.clear();
        self.in_view.clear();
        self.left.clear();
        self.me.2 = f64::NAN;
        self.sightings.clear();
        self.skip.clear();
        self.skip_cell.clear();
        self.haunts.clear();
        self.last_cell = 0;
        self.came_from = 0;
        self.first_hop = None;
        self.arrived_at = None;
        self.notes.clear();
    }

    /// The hunt ends (`Stop`).
    pub fn stop(&mut self) {
        self.active = false;
        self.current = Goal::nothing();
    }

    /// A fight, loot or buffs have the character (the hunt isn't asked): the time at a monster
    /// with no fight starts again (`Busy`).
    pub fn busy(&mut self) {
        self.arrived_at = None;
    }

    /// Monster `id` is left for `sec`, [`Self::skip_sec`] when `None` (`Skip`).
    pub fn skip(&mut self, id: u32, now: f64, sec: Option<f64>) {
        self.skip.insert(id, now + sec.unwrap_or(self.skip_sec));
    }

    /// `cell` is left for `sec`, [`Self::skip_sec`] when `None` (`SkipCell`).
    pub fn skip_cell(&mut self, cell: u32, now: f64, sec: Option<f64>) {
        self.skip_cell
            .insert(cell, now + sec.unwrap_or(self.skip_sec));
    }

    /// The current goal couldn't be walked to (no route, stuck for good): left, and the next one
    /// chosen next tick (`GoalFailed`).
    pub fn goal_failed(&mut self, now: f64, why: &str) {
        let g = self.current.clone();
        match g.kind {
            GoalKind::None => return,
            GoalKind::Monster => self.skip(g.id, now, None),
            GoalKind::LastSeen => self.forget(g.id, now),
            _ => self.skip_cell(g.cell, now, None),
        }
        self.say(format!("{} left: {why}", describe(&g)));
        self.current = Goal::nothing();
    }

    fn skipped(&mut self, id: u32, now: f64) -> bool {
        let Some(&until) = self.skip.get(&id) else {
            return false;
        };
        if now < until {
            return true;
        }
        self.skip.remove(&id);
        false
    }

    fn cell_skipped(&mut self, cell: u32, now: f64) -> bool {
        let Some(&until) = self.skip_cell.get(&cell) else {
            return false;
        };
        if now < until {
            return true;
        }
        self.skip_cell.remove(&cell);
        false
    }

    // ── What the character sees ─────────────────────────────────────────────────────────────

    /// The character stands in `me_cell` at `(x, y, z)`: that cell and those it sees, near
    /// enough, are seen now ([`Self::in_view`]) and marked seen (`See`). `z` NaN when not known.
    pub fn see(&mut self, now: f64, graph: &Graph, me_cell: u32, x: f64, y: f64, z: f64) {
        self.me = (x, y, z);
        self.in_view.clear();
        let Some(me) = graph.get(&me_cell) else {
            return;
        };
        if me_cell != self.last_cell {
            self.came_from = self.last_cell;
            self.last_cell = me_cell;
        }
        self.in_view.insert(me_cell);
        for &c in seen_from(me) {
            let Some(n) = graph.get(&c) else {
                continue;
            };
            let (cx, cy) = middle(n);
            if flat(cx, cy, x, y) <= SEEN_REACH_M {
                self.in_view.insert(c);
            }
        }
        for &c in &self.in_view {
            self.seen_at.insert(c, now);
        }
    }

    /// The monsters combat would fight now (`Observe`). One gone from the list: `known` true
    /// (the client still has it, or combat took it for dead) = not one to fight any more,
    /// forgotten. Else the client dropped it: gone for good when its cell is in view from close by
    /// (it died there, by something else's doing) or combat had just left it; otherwise out of
    /// sight, and its spot is kept until the character has been there.
    pub fn observe(&mut self, now: f64, monsters: &[HuntMonster], known: impl Fn(u32) -> bool) {
        let mut live = BTreeSet::new();
        let mut grown = BTreeSet::new();
        for c in monsters {
            if c.cell >> 16 != self.landblock {
                continue;
            }
            live.insert(c.id);
            if !self.sightings.contains_key(&c.id) {
                let haunt = self.found(now, c);
                grown.insert(haunt);
                self.sightings.insert(
                    c.id,
                    Sighting {
                        id: c.id,
                        name: String::new(),
                        cell: 0,
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                        at: now,
                        live: true,
                        in_view_since: None,
                        haunt,
                        priority: 0,
                    },
                );
            }
            if let Some(s) = self.sightings.get_mut(&c.id) {
                s.name.clone_from(&c.name);
                s.cell = c.cell;
                (s.x, s.y, s.z) = (c.x, c.y, c.z);
                s.at = now;
                s.live = true;
                s.in_view_since = None;
                s.priority = c.priority;
            }
        }
        let left_sec = self.left_sec;
        self.left.retain(|_, at| now - *at <= left_sec);
        let ids: Vec<u32> = self.sightings.keys().copied().collect();
        for id in ids {
            if live.contains(&id) {
                continue;
            }
            let Some(s) = self.sightings.get(&id).cloned() else {
                continue;
            };
            if s.live {
                // Just gone. Still with the client, or combat's kill: it isn't one to fight.
                if let Some(x) = self.sightings.get_mut(&id) {
                    x.live = false;
                }
                if known(id) {
                    self.left.insert(id, now);
                    self.forget(id, now);
                    continue;
                }
                // Dropped by the client. Right here in view, or one combat had just left: it died
                // or went. Else out of sight: kept.
                if self.left.contains_key(&id) || self.near_in_view(&s) {
                    self.forget(id, now);
                    continue;
                }
                if let Some(x) = self.sightings.get_mut(&id) {
                    x.at = now;
                }
                continue;
            }
            if now - s.at > self.remember_sec {
                self.forget(id, now);
                continue;
            }
            if self.near_in_view(&s) {
                let since = s.in_view_since.unwrap_or(now);
                if let Some(x) = self.sightings.get_mut(&id) {
                    x.in_view_since = Some(since);
                }
                if now - since >= self.forget_in_view_sec {
                    self.forget(id, now);
                }
            } else if let Some(x) = self.sightings.get_mut(&id) {
                x.in_view_since = None;
            }
        }
        // The most held at once, counted once this sighting's departures are gone: one that
        // took the place of one gone isn't a pair.
        for cell in grown {
            if let Some(h) = self.haunts.get_mut(&cell) {
                h.max_live = h.max_live.max(h.live);
            }
        }
    }

    /// The sighting's cell is in view and the character close by on its level: a monster there
    /// would be known (`NearInView`).
    fn near_in_view(&self, s: &Sighting) -> bool {
        let (mx, my, mz) = self.me;
        self.in_view.contains(&s.cell)
            && flat(mx, my, s.x, s.y) <= self.gone_near_m
            && (mz.is_nan() || (mz - s.z).abs() <= self.gone_near_z)
    }

    // ── Where monsters are found (the rounds) ───────────────────────────────────────────────

    /// A monster the hunt hadn't got: its cell is a haunt (made here, or one more found in it)
    /// (`Found`). A new one (another id: a monster back by the same id was only left out for a
    /// while) in a haunt that stood empty is how long that haunt takes at most.
    fn found(&mut self, now: f64, c: &HuntMonster) -> u32 {
        let min_respawn = self.min_respawn_sec;
        let h = self.haunts.entry(c.cell).or_insert_with(|| Haunt {
            cell: c.cell,
            x: c.x,
            y: c.y,
            z: c.z,
            name: String::new(),
            live: 0,
            max_live: 1,
            found: 0,
            empty_since: None,
            checked_at: 0.0,
            lo_sec: 0.0,
            hi_sec: 0.0,
            ids: BTreeSet::new(),
        });
        h.name.clone_from(&c.name);
        if h.ids.insert(c.id) {
            h.found += 1;
            if let (0, Some(since)) = (h.live, h.empty_since) {
                let gap = (now - since).max(min_respawn);
                // Back sooner than it was once seen empty: that wait was something else's doing.
                if gap < h.lo_sec {
                    h.lo_sec = 0.0;
                }
                h.hi_sec = if h.hi_sec <= 0.0 {
                    gap
                } else {
                    h.hi_sec.min(gap)
                };
            }
        }
        h.live += 1;
        h.empty_since = None;
        h.cell
    }

    /// A sighting dropped (it died, or isn't where it was last seen): its haunt has one fewer, and
    /// stands empty from now when that was the last (`Forget`).
    fn forget(&mut self, id: u32, now: f64) {
        let Some(s) = self.sightings.remove(&id) else {
            return;
        };
        let Some(h) = self.haunts.get_mut(&s.haunt) else {
            return;
        };
        if h.live > 0 {
            h.live -= 1;
        }
        if h.live == 0 {
            h.empty_since = Some(now);
            h.checked_at = now;
        }
    }

    /// How long the haunt's next monster is taken to need from when the last went (`RespawnSec`).
    #[must_use]
    pub fn respawn_sec(&self, h: &Haunt) -> f64 {
        let est = if h.hi_sec > 0.0 && h.lo_sec < h.hi_sec {
            if h.lo_sec > 0.0 {
                (h.lo_sec + h.hi_sec) / 2.0
            } else {
                h.hi_sec * 0.8
            }
        } else if h.lo_sec > 0.0 {
            h.lo_sec * 1.25
        } else {
            self.default_respawn_sec
        };
        est.clamp(self.min_respawn_sec, self.max_respawn_sec)
    }

    /// When the haunt's next monster is expected; `None` when one is there, or none has been yet
    /// (`DueAt`).
    #[must_use]
    pub fn due_at(&self, h: &Haunt) -> Option<f64> {
        if h.live > 0 {
            return None;
        }
        h.empty_since.map(|since| since + self.respawn_sec(h))
    }

    /// Haunts in view that were due and are still empty: due later. One empty for
    /// [`Self::forget_haunt_sec`] is forgotten (`SeeEmptyHaunts`).
    fn see_empty_haunts(&mut self, now: f64) {
        let mut gone = Vec::new();
        let cells: Vec<u32> = self.haunts.keys().copied().collect();
        for c in cells {
            let Some(h) = self.haunts.get(&c) else {
                continue;
            };
            let Some(since) = h.empty_since.filter(|_| h.live == 0) else {
                continue;
            };
            if !self.in_view.contains(&h.cell) || now < since + self.respawn_sec(h) {
                continue;
            }
            let forget = self.forget_haunt_sec;
            if let Some(h) = self.haunts.get_mut(&c) {
                h.lo_sec = h.lo_sec.max(now - since);
                h.checked_at = now;
                if h.lo_sec >= forget {
                    gone.push(c);
                }
            }
        }
        for c in gone {
            let name = self
                .haunts
                .get(&c)
                .map(|h| h.name.clone())
                .unwrap_or_default();
            self.say(format!(
                "'{name}' in {c:08X} hasn't been back in {} min: its spot is left alone",
                whole(self.forget_haunt_sec / 60.0)
            ));
            self.haunts.remove(&c);
        }
    }

    /// The walk to a cell, with [`Self::reverse_yd`] more when it starts back the way the
    /// character came (`WalkEff`).
    fn walk_eff(&self, cell: u32, w: f64) -> f64 {
        let back = self.came_from != 0
            && self
                .first_hop
                .as_ref()
                .and_then(|h| h.get(&cell))
                .is_some_and(|&hop| hop == self.came_from);
        if back {
            w + self.reverse_yd
        } else {
            w
        }
    }

    /// The haunt worth the most monsters per second of getting there: the most it has held at
    /// once, over the walk (at [`Self::run_yd_per_sec`]), the wait there until it is due and
    /// [`Self::goal_fixed_sec`] (`BestHaunt`). With it the wait and the monsters a second.
    /// Nothing when there is none to go to.
    pub fn best_haunt(
        &mut self,
        now: f64,
        walk: &BTreeMap<u32, f64>,
        me_cell: u32,
    ) -> (Goal, f64, f64) {
        let (mut wait_sec, mut rate) = (0.0, 0.0);
        let mut best = Goal::nothing();
        if !self.rounds {
            return (best, wait_sec, rate);
        }
        let cells: Vec<u32> = self.haunts.keys().copied().collect();
        for c in cells {
            let Some(due) = self.haunts.get(&c).and_then(|h| self.due_at(h)) else {
                continue;
            };
            if self.cell_skipped(c, now) {
                continue;
            }
            let w = if c == me_cell {
                0.0
            } else {
                match walk.get(&c) {
                    Some(&d) => d,
                    None => continue,
                }
            };
            let Some(h) = self.haunts.get(&c) else {
                continue;
            };
            let travel = self.walk_eff(c, w) / self.run_yd_per_sec;
            let wait = ((due - now) - travel).max(0.0);
            let r = f64::from(h.max_live) / (travel + wait + self.goal_fixed_sec);
            #[allow(clippy::float_cmp)]
            // LINT-OK: RynthAi's tie on the same rate.
            let tie = r == rate;
            if r > rate || (tie && w < best.walk_yd) {
                rate = r;
                wait_sec = wait;
                best = Goal {
                    gain: h.max_live,
                    walk_yd: w,
                    why: if wait > 0.0 {
                        format!(
                            "back in about {} s, {} yd on foot",
                            whole(wait + travel),
                            whole(w)
                        )
                    } else {
                        format!("due back, {} yd on foot", whole(w))
                    },
                    ..Goal::at(GoalKind::Haunt, 0, h.cell, (h.x, h.y, h.z), &h.name)
                };
            }
        }
        (best, wait_sec, rate)
    }

    /// What a look-out is worth, monsters a second: the cells it would show at the monsters found
    /// per cell seen so far (`LookRate`).
    fn look_rate(&self, look: &Goal) -> f64 {
        let found: i32 = self.haunts.values().map(|h| h.found).sum();
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: a count of cells.
        let seen = self.seen_at.len().max(1) as f64;
        let per_cell = (f64::from(found) / seen).clamp(0.02, 1.0);
        f64::from(look.gain) * per_cell
            / (self.walk_eff(look.cell, look.walk_yd) / self.run_yd_per_sec + self.goal_fixed_sec)
    }

    /// The new cells `cell` would show: not seen yet, near enough to its middle (`Gain`).
    #[must_use]
    pub fn gain(&self, graph: &Graph, cell: u32) -> i32 {
        let Some(n) = graph.get(&cell) else {
            return 0;
        };
        let mut gain = i32::from(!self.seen_at.contains_key(&cell));
        let (x, y) = middle(n);
        for v in seen_from(n) {
            if self.seen_at.contains_key(v) {
                continue;
            }
            let Some(o) = graph.get(v) else {
                continue;
            };
            let (vx, vy) = middle(o);
            if flat(vx, vy, x, y) <= SEEN_REACH_M {
                gain += 1;
            }
        }
        gain
    }

    // ── Choosing ────────────────────────────────────────────────────────────────────────────

    /// The next walk (`Tick`). `walk`: metres on foot from the character's cell to each cell it
    /// can walk to (what isn't in it can't be). `me`: where the character stands. `fighting`:
    /// combat has a target. `first_hop`: for each cell walked to, the cell next to the
    /// character's the walk starts through.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub fn tick(
        &mut self,
        now: f64,
        graph: &Graph,
        walk: &BTreeMap<u32, f64>,
        me_cell: u32,
        me: (f64, f64, f64),
        monsters: &[HuntMonster],
        fighting: bool,
        first_hop: Option<&BTreeMap<u32, u32>>,
    ) -> Decision {
        if !self.active {
            return Decision::new(Act::Idle, Goal::nothing());
        }
        self.first_hop = first_hop.cloned();
        self.see_empty_haunts(now);
        let (best, best_pri) = self.best_monster(now, walk, me_cell, me, monsters);
        let mut cur = self.current.clone();

        // Walking to a monster: kept while it is one to fight and can be walked to; laid again
        // when it moved.
        if cur.kind == GoalKind::Monster {
            let still = monsters.iter().find(|m| m.id == cur.id);
            // The client dropped it (out of sight as the character moved) and it is remembered:
            // the same walk, to where it was last seen. No other goal is looked for.
            let gone = self
                .sightings
                .get(&cur.id)
                .filter(|s| !s.live)
                .map(|s| (s.cell, s.x, s.y, s.z));
            let gone = match (still, gone) {
                (None, Some(g)) if !self.skipped(cur.id, now) => {
                    Some(g).filter(|g| g.0 == me_cell || walk.contains_key(&g.0))
                }
                _ => None,
            };
            if let Some((cell, x, y, z)) = gone {
                cur = Goal {
                    kind: GoalKind::LastSeen,
                    cell,
                    x,
                    y,
                    z,
                    why: "the client dropped it on the way".to_owned(),
                    ..cur
                };
                self.current = cur.clone();
                self.say(format!(
                    "{}: dropped by the client on the way, going on to its spot",
                    describe(&cur)
                ));
                // The walk was laid to where it stood then: laid again when that isn't its last
                // spot.
                if flat(x, y, self.walked_to.0, self.walked_to.1) > 0.5
                    || (z - self.walked_to.2).abs() > 1.0
                {
                    return self.walk_to(now, cur, true);
                }
            } else if let Some(still) = still.filter(|s| walk.contains_key(&s.cell)).cloned() {
                if !self.skipped(cur.id, now) {
                    let better = best.kind == GoalKind::Monster
                        && best.id != cur.id
                        && best.walk_yd + self.switch_shorter_yd
                            < walk_yd(walk, me_cell, me, &still);
                    if !better {
                        if flat(me.0, me.1, still.x, still.y) <= self.arrived_yd
                            && (me.2 - still.z).abs() < 3.0
                        {
                            if fighting {
                                self.arrived_at = None;
                            } else if let Some(at) = self.arrived_at {
                                if now - at >= self.no_fight_sec {
                                    self.goal_failed(
                                        now,
                                        &format!(
                                            "at it {} s and no fight (something between)",
                                            whole(self.no_fight_sec)
                                        ),
                                    );
                                    return self.choose(now, graph, walk, me_cell, me, monsters);
                                }
                            } else {
                                self.arrived_at = Some(now);
                            }
                            return Decision::new(Act::Keep, cur);
                        }
                        self.arrived_at = None;
                        let moved = flat(still.x, still.y, self.walked_to.0, self.walked_to.1);
                        if moved >= self.replan_moved_yd
                            || now - self.walked_at >= self.replan_max_sec
                        {
                            let g = Goal {
                                cell: still.cell,
                                x: still.x,
                                y: still.y,
                                z: still.z,
                                walk_yd: walk_yd(walk, me_cell, me, &still),
                                ..cur
                            };
                            return self.walk_to(now, g, true);
                        }
                        return Decision::new(Act::Keep, cur);
                    }
                }
            }
            if cur.kind == GoalKind::Monster {
                return self.choose(now, graph, walk, me_cell, me, monsters);
            }
        }

        if cur.kind == GoalKind::LastSeen {
            let Some(s) = self.sightings.get(&cur.id).cloned() else {
                return self.choose(now, graph, walk, me_cell, me, monsters);
            };
            if self.skipped(cur.id, now) {
                return self.choose(now, graph, walk, me_cell, me, monsters);
            }
            if s.live {
                // Listed again: the same goal, a monster to walk to once more (laid to where it
                // is now).
                let Some(back) = monsters.iter().find(|m| m.id == cur.id) else {
                    return self.choose(now, graph, walk, me_cell, me, monsters);
                };
                let bw = walk_yd(walk, me_cell, me, back);
                if bw == f64::MAX {
                    return self.choose(now, graph, walk, me_cell, me, monsters);
                }
                let better = best.kind == GoalKind::Monster
                    && best.id != cur.id
                    && (best_pri > back.priority
                        || (best_pri == back.priority
                            && best.walk_yd + self.switch_shorter_yd < bw));
                if better {
                    return self.choose(now, graph, walk, me_cell, me, monsters);
                }
                self.say(format!(
                    "'{}' 0x{:08X} is listed again in {:08X}: on to it",
                    back.name, back.id, back.cell
                ));
                let g = Goal {
                    walk_yd: bw,
                    why: format!("{} yd on foot", whole(bw)),
                    ..Goal::at(
                        GoalKind::Monster,
                        back.id,
                        back.cell,
                        (back.x, back.y, back.z),
                        &back.name,
                    )
                };
                return self.walk_to(now, g, true);
            }
            if self.arrived(me, &cur) {
                // Here, and it isn't.
                self.forget(cur.id, now);
                self.say(format!("{}: not there any more", describe(&cur)));
                return self.choose(now, graph, walk, me_cell, me, monsters);
            }
            let cw = if s.cell == me_cell {
                flat(me.0, me.1, s.x, s.y)
            } else {
                match walk.get(&s.cell) {
                    Some(&w) => w,
                    None => return self.choose(now, graph, walk, me_cell, me, monsters),
                }
            };
            // As on the way to a monster: another one takes over only when it is the higher
            // priority, or its walk shorter by more than `switch_shorter_yd`.
            if best.kind == GoalKind::Monster
                && (best_pri > s.priority
                    || (best_pri == s.priority && best.walk_yd + self.switch_shorter_yd < cw))
            {
                return self.choose(now, graph, walk, me_cell, me, monsters);
            }
            return Decision::new(Act::Keep, cur);
        }

        // Going to look (or back to a haunt, or down a jump): a monster to fight comes first.
        if best.kind == GoalKind::Monster {
            return self.choose(now, graph, walk, me_cell, me, monsters);
        }

        match cur.kind {
            GoalKind::Look => {
                // What it was to show is seen (on the way there, mostly): the next one.
                let arrived = self.arrived(me, &cur);
                if self.gain(graph, cur.cell) == 0 || arrived || !walk.contains_key(&cur.cell) {
                    if arrived {
                        self.skip_cell(cur.cell, now, None);
                    }
                    return self.choose(now, graph, walk, me_cell, me, monsters);
                }
                Decision::new(Act::Keep, cur)
            }
            GoalKind::Haunt => {
                // Kept on the way there and while waiting at it; chosen again when a monster is
                // back in it, it can't be walked to, or it was due and is seen empty.
                #[allow(clippy::float_cmp)]
                // LINT-OK: checked at this very tick.
                let again = self
                    .haunts
                    .get(&cur.cell)
                    .is_none_or(|h| h.live > 0 || h.checked_at == now)
                    || (cur.cell != me_cell && !walk.contains_key(&cur.cell))
                    || self.cell_skipped(cur.cell, now);
                if again {
                    return self.choose(now, graph, walk, me_cell, me, monsters);
                }
                Decision::new(Act::Keep, cur)
            }
            GoalKind::Jump => {
                if self.arrived(me, &cur) {
                    self.choose(now, graph, walk, me_cell, me, monsters)
                } else {
                    Decision::new(Act::Keep, cur)
                }
            }
            _ => self.choose(now, graph, walk, me_cell, me, monsters),
        }
    }

    fn arrived(&self, me: (f64, f64, f64), g: &Goal) -> bool {
        flat(me.0, me.1, g.x, g.y) <= self.arrived_yd && (me.2 - g.z).abs() < 3.0
    }

    /// The monster to walk to: the highest priority, then the shortest walk (`BestMonster`),
    /// with its priority.
    fn best_monster(
        &mut self,
        now: f64,
        walk: &BTreeMap<u32, f64>,
        me_cell: u32,
        me: (f64, f64, f64),
        monsters: &[HuntMonster],
    ) -> (Goal, i32) {
        let mut best = Goal::nothing();
        let mut best_pri = i32::MIN;
        let mut best_walk = f64::MAX;
        for m in monsters {
            if m.cell >> 16 != self.landblock || m.cell & 0xFFFF < 0x0100 || self.skipped(m.id, now)
            {
                continue;
            }
            let w = walk_yd(walk, me_cell, me, m);
            if w == f64::MAX {
                continue;
            }
            if m.priority > best_pri || (m.priority == best_pri && w < best_walk) {
                best_pri = m.priority;
                best_walk = w;
                best = Goal {
                    walk_yd: w,
                    ..Goal::at(GoalKind::Monster, m.id, m.cell, (m.x, m.y, m.z), &m.name)
                };
            }
        }
        (best, best_pri)
    }

    /// Where a monster was last seen (dropped by the client out of sight): the highest priority,
    /// then the shortest walk (`BestRemembered`), with its priority.
    fn best_remembered(
        &mut self,
        now: f64,
        walk: &BTreeMap<u32, f64>,
        me_cell: u32,
        me: (f64, f64, f64),
    ) -> (Goal, i32) {
        let mut best = Goal::nothing();
        let mut best_pri = i32::MIN;
        let mut best_walk = f64::MAX;
        let gone: Vec<Sighting> = self
            .sightings
            .values()
            .filter(|s| !s.live)
            .cloned()
            .collect();
        for s in gone {
            if self.skipped(s.id, now) {
                continue;
            }
            let w = if s.cell == me_cell {
                flat(me.0, me.1, s.x, s.y)
            } else {
                match walk.get(&s.cell) {
                    Some(&d) => d,
                    None => continue,
                }
            };
            if s.priority > best_pri || (s.priority == best_pri && w < best_walk) {
                best_pri = s.priority;
                best_walk = w;
                best = Goal {
                    walk_yd: w,
                    why: format!(
                        "last seen {} s ago, {} yd on foot",
                        whole(now - s.at),
                        whole(w)
                    ),
                    ..Goal::at(GoalKind::LastSeen, s.id, s.cell, (s.x, s.y, s.z), &s.name)
                };
            }
        }
        (best, best_pri)
    }

    /// The next goal, from nothing (`Choose`; see the module's summary).
    fn choose(
        &mut self,
        now: f64,
        graph: &Graph,
        walk: &BTreeMap<u32, f64>,
        me_cell: u32,
        me: (f64, f64, f64),
        monsters: &[HuntMonster],
    ) -> Decision {
        self.arrived_at = None;
        // A monster the client knows, or where one was last seen: the remembered one first only
        // when it is the higher priority, or its walk shorter by more than `switch_shorter_yd`
        // (it may not be there any more).
        let (m, m_pri) = self.best_monster(now, walk, me_cell, me, monsters);
        let (r, r_pri) = self.best_remembered(now, walk, me_cell, me);
        let remembered = r.kind == GoalKind::LastSeen
            && (m.kind != GoalKind::Monster
                || r_pri > m_pri
                || (r_pri == m_pri && r.walk_yd + self.switch_shorter_yd < m.walk_yd));
        if remembered {
            return self.walk_to(now, r, false);
        }
        if m.kind == GoalKind::Monster {
            let why = format!("{} yd on foot", whole(m.walk_yd));
            return self.walk_to(now, Goal { why, ..m }, false);
        }

        let mut look = self.best_lookout(now, graph, walk, me_cell);
        let (round, wait_sec, round_rate) = self.best_haunt(now, walk, me_cell);
        if round.kind == GoalKind::Haunt {
            // The rounds. Time to spare before the next haunt is back: what hasn't been seen yet
            // first, then the cells seen longest ago. No time to spare: a look-out only when it
            // is worth more than the haunt.
            let spare = wait_sec > self.spare_for_look_sec;
            if look.kind != GoalKind::Look && spare && self.relook(now, self.cold_relook_sec, false)
            {
                look = self.best_lookout(now, graph, walk, me_cell);
            }
            if look.kind == GoalKind::Look && (spare || self.look_rate(&look) > round_rate) {
                return self.walk_to(now, look, false);
            }
            // Standing at it already (waiting for it): no walk laid.
            if self.current.kind == GoalKind::Haunt
                && self.current.cell == round.cell
                && self.arrived(me, &round)
            {
                self.done = false;
                return Decision::new(Act::Keep, self.current.clone());
            }
            return self.walk_to(now, round, false);
        }
        if look.kind == GoalKind::Look {
            return self.walk_to(now, look, false);
        }
        // Every cell it can walk to looked at: the ones seen longest ago again, a few times a
        // run. (The rounds with nothing due anywhere: as often as the cells get that old. It is
        // a patrol: it doesn't stop.)
        if (self.rounds || self.relooks < self.max_relooks)
            && self.relook(now, self.relook_after_sec, !self.rounds)
        {
            let look = self.best_lookout(now, graph, walk, me_cell);
            if look.kind == GoalKind::Look {
                return self.walk_to(now, look, false);
            }
        }

        self.current = Goal::nothing();
        if !self.done {
            let again = if self.relooks > 0 {
                format!(", looked again {} time(s)", self.relooks)
            } else {
                String::new()
            };
            self.say(format!(
                "nothing left to go to: {} cell(s) seen{again}",
                self.seen_at.len()
            ));
        }
        self.done = true;
        Decision::new(Act::Idle, Goal::nothing())
    }

    /// The look-out: the cell that would show the most cells not seen yet, a near one first
    /// (`BestLookout`).
    fn best_lookout(
        &mut self,
        now: f64,
        graph: &Graph,
        walk: &BTreeMap<u32, f64>,
        me_cell: u32,
    ) -> Goal {
        let mut best = Goal::nothing();
        let mut best_score = 0.0;
        for (&cell, &w) in walk {
            if cell == me_cell || self.cell_skipped(cell, now) {
                continue;
            }
            let Some(n) = graph.get(&cell) else {
                continue;
            };
            let gain = self.gain(graph, cell);
            if gain == 0 {
                continue;
            }
            let score = f64::from(gain) / (1.0 + self.walk_eff(cell, w) / self.look_far_yd);
            #[allow(clippy::float_cmp)]
            // LINT-OK: RynthAi's tie on the same score.
            let tie = score == best_score;
            if score > best_score || (tie && w < best.walk_yd) {
                best_score = score;
                let (x, y) = middle(n);
                best = Goal {
                    gain,
                    walk_yd: w,
                    why: format!(
                        "{gain} cell(s) not seen yet from there, {} yd on foot",
                        whole(w)
                    ),
                    ..Goal::at(GoalKind::Look, 0, cell, (x, y, f64::from(n.z)), "")
                };
            }
        }
        best
    }

    /// Cells seen `after_sec` ago or more count as not seen again (`Relook`). False: none were.
    /// `counted`: one of the [`Self::max_relooks`] (the rounds' looks with time to spare aren't).
    fn relook(&mut self, now: f64, after_sec: f64, counted: bool) -> bool {
        let old: Vec<u32> = self
            .seen_at
            .iter()
            .filter(|(_, &at)| now - at >= after_sec)
            .map(|(&c, _)| c)
            .collect();
        if old.is_empty() {
            return false;
        }
        for c in &old {
            self.seen_at.remove(c);
        }
        self.skip_cell.clear();
        if counted {
            self.relooks += 1;
        }
        let mins = whole(after_sec / 60.0);
        self.say(if counted {
            format!(
                "looking again: {} cell(s) seen {mins} min ago or more (time {} of {})",
                old.len(),
                self.relooks,
                self.max_relooks
            )
        } else {
            format!(
                "looking again while nothing is due back: {} cell(s) seen {mins} min ago or more",
                old.len()
            )
        });
        true
    }

    fn walk_to(&mut self, now: f64, g: Goal, replan: bool) -> Decision {
        let same =
            self.current.kind == g.kind && self.current.id == g.id && self.current.cell == g.cell;
        self.current = g.clone();
        self.done = false;
        self.walked_at = now;
        self.walked_to = (g.x, g.y, g.z);
        if !replan && !same {
            let why = if g.why.is_empty() {
                String::new()
            } else {
                format!(" ({})", g.why)
            };
            self.say(format!("Going to {}{why}", describe(&g)));
        }
        Decision {
            act: Act::Walk,
            goal: g,
            replan,
        }
    }

    /// What only a jump down reaches, for when nothing else is left (`Beyond`): the monsters (and
    /// last-seen spots) whose cells aren't on foot, nearest in a straight line first, then the
    /// cells that would show the most new ones, at most `max`. Pyreal's host has no jumps and
    /// doesn't ask; the list is kept as RynthAi's.
    #[must_use]
    pub fn beyond(
        &mut self,
        now: f64,
        graph: &Graph,
        walk: &BTreeMap<u32, f64>,
        me: (f64, f64, f64),
        monsters: &[HuntMonster],
        max: usize,
    ) -> Vec<Goal> {
        let mut list = Vec::new();
        let mut near: Vec<&HuntMonster> = monsters.iter().collect();
        near.sort_by(|a, b| flat(me.0, me.1, a.x, a.y).total_cmp(&flat(me.0, me.1, b.x, b.y)));
        for m in near {
            if m.cell >> 16 != self.landblock
                || walk.contains_key(&m.cell)
                || self.skipped(m.id, now)
                || !graph.contains_key(&m.cell)
            {
                continue;
            }
            list.push(Goal {
                why: "a monster only a jump down reaches".to_owned(),
                ..Goal::at(GoalKind::Jump, m.id, m.cell, (m.x, m.y, m.z), &m.name)
            });
        }
        for s in self.sightings.values() {
            if s.live || walk.contains_key(&s.cell) || !graph.contains_key(&s.cell) {
                continue;
            }
            list.push(Goal {
                why: "last seen where only a jump down reaches".to_owned(),
                ..Goal::at(GoalKind::Jump, s.id, s.cell, (s.x, s.y, s.z), &s.name)
            });
        }
        let mut looks = Vec::new();
        for (&cell, n) in graph {
            if walk.contains_key(&cell) || self.cell_skipped(cell, now) {
                continue;
            }
            let gain = self.gain(graph, cell);
            if gain == 0 {
                continue;
            }
            let (x, y) = middle(n);
            looks.push(Goal {
                gain,
                why: format!("{gain} cell(s) not seen yet, only a jump down away"),
                ..Goal::at(GoalKind::Jump, 0, cell, (x, y, f64::from(n.z)), "")
            });
        }
        looks.sort_by(|a, b| {
            b.gain
                .cmp(&a.gain)
                .then(flat(me.0, me.1, a.x, a.y).total_cmp(&flat(me.0, me.1, b.x, b.y)))
        });
        list.extend(looks);
        list.truncate(max);
        list
    }

    /// A jump down was laid to `g` (one of [`Self::beyond`]) (`JumpTo`).
    pub fn jump_to(&mut self, now: f64, g: Goal) -> Decision {
        self.walk_to(
            now,
            Goal {
                kind: GoalKind::Jump,
                ..g
            },
            false,
        )
    }
}

/// The walk to monster `c`: across the ground in the character's own cell, else the cell's walk;
/// `f64::MAX` when it can't be walked to (`WalkYd`).
fn walk_yd(walk: &BTreeMap<u32, f64>, me_cell: u32, me: (f64, f64, f64), c: &HuntMonster) -> f64 {
    if c.cell == me_cell {
        flat(me.0, me.1, c.x, c.y)
    } else {
        walk.get(&c.cell).copied().unwrap_or(f64::MAX)
    }
}

#[cfg(test)]
#[path = "hunt_tests.rs"]
mod tests;
