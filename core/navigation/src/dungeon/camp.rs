//! RynthAi's Camp: the spots of one dungeon, ported from its `CampSpotData` and `CampPlanner`.
//! Some dungeons hold players to one spot, where the monsters come back in the same places. A spot
//! is one the player marked, or a group of the places monsters were first seen in again and again.
//! Here are the spots and the file they are kept in, the point the character stands at, the choice
//! of a free one, and the travel's half ([`camp_outcome`]), which reads the dungeon map.
//! [`super::camp_run`] is what Camp does from one look to the next.
//!
//! Spots are kept in world metres (landblock X times 192 plus the landblock's own x), as RynthAi's
//! files are, so a file of either is read by the other.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use super::explore_travel::DoorCandidate;
use super::geometry::DungeonGeometry;
use super::hunt_travel::{hunt_outcome, HuntAsk, HuntWalk};
use super::map::DungeonMap;
use super::pathfinder::{straight_walk_clear, PatrolPoint};
use super::patrol::{DunBuildRefusal, PatrolAsk, PatrolOutcome};
use super::route_maker::RouteAnswer;

/// The width of a landblock, metres.
const BLOCK: f64 = 192.0;

/// A point in a dungeon, world metres (`CampPoint`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CampPoint {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl CampPoint {
    #[must_use]
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// From a cell and the place in its landblock's own space.
    #[must_use]
    pub fn from_local(cell: u32, x: f64, y: f64, z: f64) -> Self {
        let (bx, by) = block_origin(cell);
        Self::new(bx + x, by + y, z)
    }

    /// The place in the own space of `cell`'s landblock.
    #[must_use]
    pub fn local(self, cell: u32) -> (f64, f64, f64) {
        let (bx, by) = block_origin(cell);
        (self.x - bx, self.y - by, self.z)
    }

    #[must_use]
    pub fn distance(self, o: Self) -> f64 {
        let dz = self.z - o.z;
        (self.flat_distance(o).powi(2) + dz * dz).sqrt()
    }

    #[must_use]
    pub fn flat_distance(self, o: Self) -> f64 {
        ((self.x - o.x).powi(2) + (self.y - o.y).powi(2)).sqrt()
    }
}

/// The corner of `cell`'s landblock, world metres.
fn block_origin(cell: u32) -> (f64, f64) {
    (
        f64::from((cell >> 24) & 0xFF) * BLOCK,
        f64::from((cell >> 16) & 0xFF) * BLOCK,
    )
}

/// Where monsters were first seen, and how often (`CampSpawnPoint`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpawnPoint {
    pub at: CampPoint,
    pub cell: u32,
    pub sightings: u32,
}

/// A spot the player marked (`CampMarkedSpot`).
#[derive(Debug, Clone, PartialEq)]
pub struct MarkedSpot {
    pub at: CampPoint,
    pub cell: u32,
    pub name: String,
}

/// A sighting this close to a known spawn point is that spawn point, metres.
pub const SPAWN_MERGE: f64 = 3.0;
/// A spawn point's count stops here.
pub const MAX_SIGHTINGS: u32 = 999;
/// Spawn points kept for a dungeon; past this the least seen go first.
pub const MAX_SPAWN_POINTS: usize = 400;
/// A marked spot this close to another is the same spot, metres.
pub const MARK_MERGE: f64 = 2.0;
/// A learned group whose middle is this close to a forgotten one is not offered, metres.
pub const FORGET: f64 = 8.0;

/// What is known of one dungeon's camp spots (`CampSpotData`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CampSpotData {
    pub marked: Vec<MarkedSpot>,
    pub spawns: Vec<SpawnPoint>,
    pub forgotten: Vec<CampPoint>,
    version: u32,
}

/// `s` on one line, for a file whose fields tabs part.
fn clean(s: &str) -> String {
    s.replace(['\t', '\r', '\n'], " ").trim().to_owned()
}

impl CampSpotData {
    /// Changes with every change.
    #[must_use]
    pub const fn version(&self) -> u32 {
        self.version
    }

    fn changed(&mut self) {
        self.version = self.version.wrapping_add(1);
    }

    /// A monster first seen at `at`: counted at the spawn point there, or a new one.
    pub fn add_sighting(&mut self, at: CampPoint, cell: u32) {
        if ![at.x, at.y, at.z].iter().all(|v| v.is_finite()) {
            return;
        }
        let near = self
            .spawns
            .iter()
            .enumerate()
            .map(|(i, s)| (i, s.at.distance(at)))
            .filter(|(_, d)| *d <= SPAWN_MERGE)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _)) = near {
            // A running mean, its weight capped so an old point can still drift.
            let s = &mut self.spawns[i];
            let n = f64::from(s.sightings.min(20));
            let mean = |old: f64, new: f64| (old * n + new) / (n + 1.0);
            s.at = CampPoint::new(mean(s.at.x, at.x), mean(s.at.y, at.y), mean(s.at.z, at.z));
            s.sightings = (s.sightings + 1).min(MAX_SIGHTINGS);
            self.changed();
            return;
        }
        self.spawns.push(SpawnPoint {
            at,
            cell,
            sightings: 1,
        });
        if self.spawns.len() > MAX_SPAWN_POINTS {
            // Never the one just added.
            let last = self.spawns.len() - 1;
            if let Some((i, _)) = self.spawns[..last]
                .iter()
                .enumerate()
                .min_by_key(|(_, s)| s.sightings)
            {
                self.spawns.remove(i);
            }
        }
        self.changed();
    }

    /// The player marked `at`. False when a marked spot is there already.
    pub fn mark(&mut self, at: CampPoint, cell: u32, name: &str) -> bool {
        if self.marked.iter().any(|m| m.at.distance(at) <= MARK_MERGE) {
            return false;
        }
        self.marked.push(MarkedSpot {
            at,
            cell,
            name: clean(name),
        });
        self.forgotten.retain(|f| f.distance(at) > FORGET);
        self.changed();
        true
    }

    /// Forgets the marked spot at `index`.
    pub fn forget_marked(&mut self, index: usize) -> bool {
        if index >= self.marked.len() {
            return false;
        }
        self.marked.remove(index);
        self.changed();
        true
    }

    /// Forgets the learned spot whose middle is `centre`, so it is not offered again.
    pub fn forget_learned(&mut self, centre: CampPoint) {
        if self.forgotten.iter().any(|f| f.distance(centre) <= 0.5) {
            return;
        }
        self.forgotten.push(centre);
        self.changed();
    }

    #[must_use]
    pub fn is_forgotten(&self, centre: CampPoint) -> bool {
        self.forgotten.iter().any(|f| f.distance(centre) <= FORGET)
    }

    /// How often monsters were first seen here in all.
    #[must_use]
    pub fn sightings(&self) -> u32 {
        self.spawns.iter().map(|s| s.sightings).sum()
    }

    /// The file's text (`ToLines`).
    #[must_use]
    pub fn write(&self, world: &str, block: u16) -> String {
        let mut out = format!(
            "# RynthAi camp spots: server '{}', dungeon landblock 0x{block:04X}.\n\
             # Tab separated, world metres (x east, y north, z up), cell in hex:\n\
             #   marked <x> <y> <z> <cell> [name]  |  spawn <x> <y> <z> <cell> <sightings>  |  \
             forget <x> <y> <z>\n",
            clean(world)
        );
        let at = |p: CampPoint| format!("{:.2}\t{:.2}\t{:.2}", p.x, p.y, p.z);
        for m in &self.marked {
            let _ = writeln!(out, "marked\t{}\t{:08X}\t{}", at(m.at), m.cell, m.name);
        }
        for s in &self.spawns {
            let _ = writeln!(out, "spawn\t{}\t{:08X}\t{}", at(s.at), s.cell, s.sightings);
        }
        for f in &self.forgotten {
            let _ = writeln!(out, "forget\t{}", at(*f));
        }
        out
    }

    /// The spots of a file's text (`Parse`): a line it can't read costs that line only.
    #[must_use]
    pub fn read(text: &str) -> Self {
        let mut d = Self::default();
        let num = |s: &str| s.trim().parse::<f64>().ok().filter(|v| v.is_finite());
        let hex = |s: Option<&&str>| {
            let s = s.map(|s| s.trim()).unwrap_or_default();
            let s = s
                .strip_prefix("0x")
                .or_else(|| s.strip_prefix("0X"))
                .unwrap_or(s);
            u32::from_str_radix(s, 16).unwrap_or(0)
        };
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let p: Vec<&str> = line.split('\t').collect();
            let [kind, x, y, z, ..] = p.as_slice() else {
                continue;
            };
            let (Some(x), Some(y), Some(z)) = (num(x), num(y), num(z)) else {
                continue;
            };
            let at = CampPoint::new(x, y, z);
            match kind.trim().to_ascii_lowercase().as_str() {
                "marked" => d.marked.push(MarkedSpot {
                    at,
                    cell: hex(p.get(4)),
                    name: p.get(5).map(|n| clean(n)).unwrap_or_default(),
                }),
                "spawn" => d.spawns.push(SpawnPoint {
                    at,
                    cell: hex(p.get(4)),
                    sightings: p
                        .get(5)
                        .and_then(|n| n.trim().parse::<u32>().ok())
                        .unwrap_or(1)
                        .clamp(1, MAX_SIGHTINGS),
                }),
                "forget" => d.forgotten.push(at),
                _ => {}
            }
        }
        d
    }
}

// ── The spots ───────────────────────────────────────────────────────────────────────────────

/// Spawn points this close, each to the next, are one group, metres.
pub const GROUP: f64 = 12.0;
/// A group seen this often is a spot.
pub const MIN_SIGHTINGS: u32 = 3;
/// The stand point keeps this far from the spawn points of its group, metres.
pub const STAND_KEEP_OUT: f64 = 2.5;
/// How far from the middle the stand point is looked for, metres.
pub const STAND_SEARCH: f64 = 12.0;
/// The stand point keeps this far from walls and floor edges, metres.
pub const STAND_CLEARANCE: f64 = 0.8;
/// The height of the sight line, metres.
pub const EYE: f64 = 1.2;
/// A player counts for a spot only about its height, metres: another floor is another room.
pub const PLAYER_Z_BAND: f64 = 6.0;
/// How many stand points are remembered before they are all forgotten.
const STANDS_KEPT: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampSpotKind {
    Marked,
    Learned,
}

/// A spot's stand point to the decimetre, which stays the same while the spot does.
pub type SpotKey = (i64, i64, i64);

fn tenths(v: f64) -> i64 {
    pyreal_primitives::num::to_i64_f64((v * 10.0).round())
}

/// One spot Camp can hold (`CampSpot`).
#[derive(Debug, Clone, PartialEq)]
pub struct CampSpot {
    /// Its name in the list: M or L, for a marked or a learned spot, and its number.
    pub id: String,
    pub kind: CampSpotKind,
    /// The mark, or the learned group's middle.
    pub centre: CampPoint,
    /// Where the character stands.
    pub stand: CampPoint,
    /// The cell it is in, 0 when not known.
    pub cell: u32,
    pub sightings: u32,
    pub spawn_points: usize,
    /// A marked spot's place in [`CampSpotData::marked`].
    pub marked: Option<usize>,
    pub name: String,
    /// How the stand point was found, for the window.
    pub note: String,
}

impl CampSpot {
    #[must_use]
    pub fn key(&self) -> SpotKey {
        (
            tenths(self.stand.x),
            tenths(self.stand.y),
            tenths(self.stand.z),
        )
    }

    #[must_use]
    pub fn label(&self) -> String {
        match self.kind {
            CampSpotKind::Marked if self.name.is_empty() => format!("{} marked", self.id),
            CampSpotKind::Marked => format!("{} {}", self.id, self.name),
            CampSpotKind::Learned => format!(
                "{} learned ({} sightings, {} spawn point{})",
                self.id,
                self.sightings,
                self.spawn_points,
                if self.spawn_points == 1 { "" } else { "s" }
            ),
        }
    }
}

/// The dungeon's floor and walls as Camp asks about them (`ICampFloor`), world metres.
pub trait CampFloor {
    fn on_walkable_floor(&self, p: CampPoint) -> bool;
    /// Metres to the nearest wall or floor edge, up to `most`; 0 off the floor.
    fn clearance(&self, p: CampPoint, most: f64) -> f64;
    /// No wall between the two points, eye height being the caller's.
    fn sight_clear(&self, a: CampPoint, b: CampPoint) -> bool;
}

/// The stand points found before, by group: its middle to the half metre and its size.
pub type StandMemo = BTreeMap<(i64, i64, i64, usize), (CampPoint, String)>;

/// The spawn points in groups (`Group`): a point within [`GROUP`] of any of a group joins it.
#[must_use]
pub fn group(spawns: &[SpawnPoint]) -> Vec<Vec<SpawnPoint>> {
    let mut left: Vec<SpawnPoint> = spawns.to_vec();
    let mut groups = Vec::new();
    while !left.is_empty() {
        let mut g = vec![left.remove(0)];
        let mut i = 0;
        while i < g.len() {
            let from = g[i].at;
            left.retain(|s| {
                let joins =
                    s.at.distance(from) <= GROUP && (s.at.z - from.z).abs() <= PLAYER_Z_BAND;
                if joins {
                    g.push(*s);
                }
                !joins
            });
            i += 1;
        }
        groups.push(g);
    }
    groups
}

/// A group's middle, weighted by sightings (`Centre`).
#[must_use]
pub fn centre(group: &[SpawnPoint]) -> CampPoint {
    let (mut w, mut c) = (0.0, CampPoint::default());
    for s in group {
        let k = f64::from(s.sightings.max(1));
        w += k;
        c.x += s.at.x * k;
        c.y += s.at.y * k;
        c.z += s.at.z * k;
    }
    if w > 0.0 {
        CampPoint::new(c.x / w, c.y / w, c.z / w)
    } else {
        CampPoint::default()
    }
}

/// The spots (`BuildSpots`): the marked ones, then the learned ones, the most seen first.
#[must_use]
pub fn build_spots(
    data: &CampSpotData,
    floor: Option<&dyn CampFloor>,
    stands: &mut StandMemo,
) -> Vec<CampSpot> {
    let mut spots: Vec<CampSpot> = data
        .marked
        .iter()
        .enumerate()
        .map(|(i, m)| CampSpot {
            id: format!("M{}", i + 1),
            kind: CampSpotKind::Marked,
            centre: m.at,
            stand: m.at,
            cell: m.cell,
            sightings: 0,
            spawn_points: 0,
            marked: Some(i),
            name: m.name.clone(),
            note: "where it was marked".to_owned(),
        })
        .collect();
    let mut learned = Vec::new();
    for g in group(&data.spawns) {
        let seen: u32 = g.iter().map(|s| s.sightings).sum();
        let middle = centre(&g);
        // A marked spot in the group's room covers it.
        let covered = data.marked.iter().any(|m| {
            m.at.flat_distance(middle) <= GROUP * 0.5 && (m.at.z - middle.z).abs() <= PLAYER_Z_BAND
        });
        if seen < MIN_SIGHTINGS || data.is_forgotten(middle) || covered {
            continue;
        }
        let half = |v: f64| pyreal_primitives::num::to_i64_f64((v * 2.0).round());
        let key = (half(middle.x), half(middle.y), half(middle.z), g.len());
        let (stand, note) = if let Some(known) = stands.get(&key) {
            known.clone()
        } else {
            let found = find_stand_point(middle, &g, floor);
            // Without a map it is looked for again once there is one.
            if floor.is_some() {
                if stands.len() > STANDS_KEPT {
                    stands.clear();
                }
                stands.insert(key, found.clone());
            }
            found
        };
        let cell = g
            .iter()
            .filter(|s| s.cell != 0)
            .min_by(|a, b| a.at.distance(stand).total_cmp(&b.at.distance(stand)))
            .map_or(0, |s| s.cell);
        learned.push(CampSpot {
            id: String::new(),
            kind: CampSpotKind::Learned,
            centre: middle,
            stand,
            cell,
            sightings: seen,
            spawn_points: g.len(),
            marked: None,
            name: String::new(),
            note,
        });
    }
    learned.sort_by_key(|s| std::cmp::Reverse(s.sightings));
    for (i, s) in learned.iter_mut().enumerate() {
        s.id = format!("L{}", i + 1);
    }
    spots.append(&mut learned);
    spots
}

/// The clear floor nearest `centre` that sees it, off the group's spawn points and the walls, and
/// how it was found (`FindStandPoint`). A middle off the floor is looked for from the spawn point
/// nearest it. Without a map, or with nowhere clear, it is the middle.
#[must_use]
pub fn find_stand_point(
    centre: CampPoint,
    group: &[SpawnPoint],
    floor: Option<&dyn CampFloor>,
) -> (CampPoint, String) {
    const STEP: f64 = 0.5;
    let Some(floor) = floor else {
        return (centre, "no dungeon map yet: the center".to_owned());
    };
    let look = if floor.on_walkable_floor(centre) {
        centre
    } else {
        group
            .iter()
            .map(|s| s.at)
            .min_by(|a, b| a.distance(centre).total_cmp(&b.distance(centre)))
            .unwrap_or(centre)
    };
    let eye = |p: CampPoint| CampPoint::new(p.x, p.y, p.z + EYE);
    let on_a_spawn = |p: CampPoint| {
        group.iter().any(|s| {
            p.flat_distance(s.at) < STAND_KEEP_OUT && (p.z - s.at.z).abs() <= PLAYER_Z_BAND
        })
    };
    let mut r = 0.0;
    while r <= STAND_SEARCH + 1e-9 {
        let round = 2.0 * std::f64::consts::PI;
        let dirs = if r < 1e-9 {
            1
        } else {
            pyreal_primitives::num::to_i32_f64((round * r / STEP).ceil()).max(8)
        };
        for k in 0..dirs {
            let (sin, cos) =
                pyreal_primitives::num::math::sin_cos(f64::from(k) * round / f64::from(dirs));
            let p = CampPoint::new(centre.x + r * cos, centre.y + r * sin, centre.z);
            if on_a_spawn(p)
                || !floor.on_walkable_floor(p)
                || floor.clearance(p, STAND_CLEARANCE + 0.5) < STAND_CLEARANCE
                || !floor.sight_clear(eye(p), eye(look))
            {
                continue;
            }
            let note = if r < 1e-9 {
                "the center (clear floor)".to_owned()
            } else {
                format!("clear floor {r} m from the center, in sight of it")
            };
            return (p, note);
        }
        r += STEP;
    }
    (
        centre,
        "no clear floor in sight of the center: the center".to_owned(),
    )
}

// ── The other players, and the choice ───────────────────────────────────────────────────────

/// How far each of `players` about the height of `at` stands from it, level.
fn at_height(at: CampPoint, players: &[CampPoint]) -> impl Iterator<Item = f64> + '_ {
    players
        .iter()
        .filter(move |p| (p.z - at.z).abs() <= PLAYER_Z_BAND)
        .map(move |p| p.flat_distance(at))
}

/// The other players within `radius` of `at`, about its height (`PlayersNear`).
#[must_use]
pub fn players_near(at: CampPoint, players: &[CampPoint], radius: f64) -> usize {
    at_height(at, players).filter(|d| *d <= radius).count()
}

/// How far the nearest other player within `radius` of `at` is (`NearestPlayer`).
#[must_use]
pub fn nearest_player(at: CampPoint, players: &[CampPoint], radius: f64) -> Option<f64> {
    at_height(at, players)
        .filter(|d| *d <= radius)
        .min_by(f64::total_cmp)
}

/// The spot to go to and how many are taken (`Choose`): the nearest with no player within
/// `empty`, marked spots first, those of `skip` left out.
#[must_use]
pub fn choose<'a>(
    spots: &'a [CampSpot],
    me: CampPoint,
    players: &[CampPoint],
    empty: f64,
    skip: &BTreeSet<SpotKey>,
) -> (Option<&'a CampSpot>, usize) {
    let (free, taken): (Vec<&CampSpot>, Vec<&CampSpot>) = spots
        .iter()
        .filter(|s| !skip.contains(&s.key()))
        .partition(|s| players_near(s.stand, players, empty) == 0);
    let pick = free.into_iter().min_by(|a, b| {
        (a.kind == CampSpotKind::Learned)
            .cmp(&(b.kind == CampSpotKind::Learned))
            .then(a.stand.distance(me).total_cmp(&b.stand.distance(me)))
    });
    (pick, taken.len())
}

// ── The travel's half ───────────────────────────────────────────────────────────────────────

/// What Camp asks of the travel, carried in a [`super::RouteAsk::Camp`].
#[derive(Debug, Clone, PartialEq)]
pub enum CampAsk {
    /// The spots built, their stand points looked for on the map.
    Spots {
        data: Box<CampSpotData>,
        stands: StandMemo,
    },
    /// Whether this point is in sight with a clear walk straight to it.
    Look(CampPoint),
    /// The walk to this point, round the doors shut to the character.
    Walk {
        to: CampPoint,
        doors: Vec<DoorCandidate>,
        /// Auto-Unlock Doors is off, so a locked door stays shut.
        locked: bool,
    },
}

/// What the travel answers Camp with.
#[derive(Debug, Clone, PartialEq)]
pub enum CampAnswer {
    Spots {
        spots: Vec<CampSpot>,
        stands: StandMemo,
        /// The stand points were looked for on the dungeon's map.
        map: bool,
    },
    Look(bool),
    Walk(Result<HuntWalk, NoWalk>),
}

/// Why there is no walk to a spot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoWalk {
    pub why: String,
    /// There is one with the shut doors open.
    pub behind_door: bool,
}

/// The dungeon map as Camp's floor.
struct MapFloor<'a> {
    geo: &'a DungeonGeometry,
    cell: u32,
}

impl CampFloor for MapFloor<'_> {
    fn on_walkable_floor(&self, p: CampPoint) -> bool {
        let (x, y, z) = p.local(self.cell);
        self.geo.on_walkable_floor(x, y, z)
    }

    fn clearance(&self, p: CampPoint, most: f64) -> f64 {
        let (x, y, z) = p.local(self.cell);
        self.geo.clearance(x, y, z, most)
    }

    fn sight_clear(&self, a: CampPoint, b: CampPoint) -> bool {
        let (a, b) = (a.local(self.cell), b.local(self.cell));
        self.geo.sight_clear(a.0, a.1, a.2, b.0, b.1, b.2)
    }
}

/// Camp's ask answered from the dungeon's map. Without one a point is taken for in sight, as
/// RynthAi takes it.
#[must_use]
pub fn camp_outcome(
    ask: &PatrolAsk,
    camp: &CampAsk,
    map: Option<&DungeonMap>,
    surface_hazards: Option<&BTreeSet<u32>>,
) -> PatrolOutcome {
    let floor = map.map(|m| MapFloor {
        geo: &m.geometry,
        cell: ask.player_cell,
    });
    let mut log = Vec::new();
    let answer = match camp {
        CampAsk::Spots { data, stands } => {
            let mut stands = stands.clone();
            let spots = build_spots(
                data,
                floor.as_ref().map(|f| f as &dyn CampFloor),
                &mut stands,
            );
            CampAnswer::Spots {
                spots,
                stands,
                map: floor.is_some(),
            }
        }
        CampAsk::Look(to) => CampAnswer::Look(floor.is_none_or(|f| {
            let (x, y, z) = to.local(ask.player_cell);
            let point = |x, y, z| PatrolPoint {
                x,
                y,
                z,
                doorway: false,
                id: 0,
            };
            f.geo.sight_clear(ask.x, ask.y, ask.z + EYE, x, y, z + EYE)
                && straight_walk_clear(f.geo, &point(ask.x, ask.y, ask.z), &point(x, y, z))
        })),
        CampAsk::Walk { to, doors, locked } => {
            let mut walk = |doors: Vec<DoorCandidate>| {
                let h = HuntAsk {
                    doors: locked.then(BTreeSet::new),
                    door_candidates: doors,
                    lay: Some(to.local(ask.player_cell)),
                    ..HuntAsk::default()
                };
                let out = hunt_outcome(ask, &h, map, surface_hazards);
                log.extend(out.log);
                match out.route.map(|r| *r) {
                    Some(RouteAnswer::Hunt(h)) => {
                        h.lay.unwrap_or_else(|| Err("no walk laid".to_owned()))
                    }
                    _ => Err(match out.result {
                        Err((_, why)) if !why.is_empty() => why,
                        _ => "the dungeon map isn't loaded yet".to_owned(),
                    }),
                }
            };
            CampAnswer::Walk(walk(doors.clone()).map_err(|why| NoWalk {
                behind_door: !doors.is_empty() && walk(Vec::new()).is_ok(),
                why,
            }))
        }
    };
    PatrolOutcome {
        result: Err((DunBuildRefusal::Other, String::new())),
        log,
        cells: Vec::new(),
        stuck: None,
        explore: None,
        route: Some(Box::new(RouteAnswer::Camp(Box::new(answer)))),
    }
}
