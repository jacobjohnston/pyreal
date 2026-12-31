//! RynthAi's dungeon routes made on demand (`DungeonRouteMaker`), with the walk to an object or a
//! cell `/ra dunnav-to` lays (`HandleDunNavToCommand`'s half that reads the map). A route goes from
//! where the character stands to the exit portal, a portal by name, a spot, a room or the far end
//! on foot. It is laid with the patrol's own paths: the shortest walk over the cell graph with no
//! drop and no lava or acid cell, lined up on the doorways and kept off the walls, the character's
//! spot first. Portals it is not going to are kept out of, and a route to a portal stops at the
//! edge of its circle and ends with a step that uses it. The travel lays these off the frame as it
//! lays the patrol ([`RouteAsk`] in a [`PatrolAsk`]). `where` and `info` describe the dungeon and a
//! saved route. Places are metres in the landblock's own space, where RynthAi works in world
//! metres. RynthAi's yards are world metres and are metres here.

use std::collections::{BTreeMap, BTreeSet};

use super::floor_patrol::floor_way;
use super::geometry::DungeonGeometry;
use super::graph::{build_graph, is_drop_edge, nearest_cell, Graph};
use super::map::DungeonMap;
use super::order::{fixed, net_cmp, net_sort_by, NetHeap};
use super::pathfinder::{
    build_nav_route, cell_at, cell_at_xyz, find_path, get_main_route_nodes, nav_units, single,
    Hazards, LaidRoute, PatrolLog, PatrolPoint,
};
use super::patrol::{
    try_build_dun_patrol, try_get_dun_world, DunBuildRefusal, DunRouteWorld, PatrolAsk,
    PatrolOutcome,
};
use super::portals::{
    inside_portal, keep_out_of_portals, leg_distance, PatrolPortal, PortalAvoidance,
};
use super::rooms::{build_path_points, build_rooms, room_middle};
use super::RouteShape;
use crate::NavSource;

/// A position target this far from every cell origin is not in the dungeon (`PositionReachYd`).
pub const POSITION_REACH_METERS: f64 = 30.0;
/// The exit is the portal nearest where the character came in, when it is this close to it
/// (`ArrivalReachMeters`).
pub const ARRIVAL_REACH_METERS: f64 = 40.0;
/// The object class a portal step names (`PortalObjectClass`, Decal's `ObjectClass.Portal`).
pub const PORTAL_OBJECT_CLASS: u32 = 14;
/// The longest portal name a target takes (`MaxPortalName`).
pub const MAX_PORTAL_NAME: usize = 120;
/// The farthest a spot's coordinates go, landblock-local metres (`MaxCoordinate`).
pub const MAX_COORDINATE: f64 = 100_000.0;
/// A point closer than this to the one before, level, and within half a metre of its height, is
/// dropped (`MinSpacingYd`).
const MIN_SPACING_METERS: f64 = 0.3;
/// A route point is in a cell when its nearest cell origin on its level is this close, level and
/// in height (`InCellReachYd`, `InCellRise`).
const IN_CELL_REACH_METERS: f64 = 20.0;
const IN_CELL_RISE: f64 = 8.0;
/// A route point is in the character's dungeon when one of its cells is this close, level
/// (`NavRecoveryPlanner.AreaCellReachYd`).
const AREA_CELL_REACH_METERS: f64 = 60.0;
/// The side of a landblock, metres.
const BLOCK: f64 = 192.0;

// ── Targets ─────────────────────────────────────────────────────────────────────────────────

/// What a dungeon route goes to (`DunTargetKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DunTargetKind {
    Exit,
    Portal,
    Position,
    Room,
    Far,
}

impl DunTargetKind {
    /// The kind's word (`DunTarget.KindName`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Exit => "exit",
            Self::Portal => "portal",
            Self::Position => "position",
            Self::Room => "room",
            Self::Far => "far",
        }
    }
}

/// A route's target (`DunTarget`): the exit, a portal by name, a spot in landblock-local metres,
/// a room by number, or the far end on foot.
#[derive(Debug, Clone, PartialEq)]
pub enum DunTarget {
    Exit,
    Portal(String),
    Position(f64, f64, f64),
    Room(usize),
    Far,
}

impl DunTarget {
    #[must_use]
    pub const fn kind(&self) -> DunTargetKind {
        match self {
            Self::Exit => DunTargetKind::Exit,
            Self::Portal(_) => DunTargetKind::Portal,
            Self::Position(..) => DunTargetKind::Position,
            Self::Room(_) => DunTargetKind::Room,
            Self::Far => DunTargetKind::Far,
        }
    }

    /// The target as the command takes it, "portal Surface Portal" or "110.5 -3.2 -24"
    /// (`DunTarget.Words`).
    #[must_use]
    pub fn words(&self) -> String {
        match self {
            Self::Portal(name) => format!("portal {name}"),
            Self::Position(x, y, z) => {
                format!("{} {} {}", hashes(*x, 2), hashes(*y, 2), hashes(*z, 2))
            }
            Self::Room(n) => format!("room {n}"),
            other => other.kind().name().to_owned(),
        }
    }

    /// The words after "to" in `/ra dunroute` (`DunTarget.TryParseWords`): exit, far,
    /// `portal <name>`, `<x> <y> <z>` (landblock-local metres, brackets and commas round them are
    /// fine) or `room <n>`.
    ///
    /// # Errors
    /// Why the words are no target.
    pub fn parse_words(words: &[String]) -> Result<Self, String> {
        let Some(first) = words.first().map(|w| w.to_lowercase()) else {
            return Err("no target after \"to\"".into());
        };
        if words.len() == 1 && first == "exit" {
            return Ok(Self::Exit);
        }
        if words.len() == 1 && first == "far" {
            return Ok(Self::Far);
        }
        if first == "portal" {
            let name = words[1..]
                .join(" ")
                .trim()
                .trim_matches(['"', '\''])
                .trim()
                .to_owned();
            if name.is_empty() {
                return Err(
                    "\"portal\" needs the portal's name (/ra dunroute where lists them)".into(),
                );
            }
            if name.chars().count() > MAX_PORTAL_NAME {
                return Err(format!(
                    "a portal name is at most {MAX_PORTAL_NAME} characters"
                ));
            }
            return Ok(Self::Portal(name));
        }
        if first == "room" {
            return match words.get(1).map(|w| w.parse::<i64>()) {
                Some(Ok(n)) if words.len() == 2 && n >= 0 => {
                    Ok(Self::Room(usize::try_from(n).unwrap_or(usize::MAX)))
                }
                _ => Err(
                    "\"room\" needs a room number, 0 or more (/ra dunroute where shows yours)"
                        .into(),
                ),
            };
        }
        // Coordinates: three numbers, as "110.5 -3.2 -24" or "[110.5, -3.2, -24]".
        let mut nums = Vec::new();
        for w in words {
            for piece in w.split(',').filter(|p| !p.is_empty()) {
                let s = piece.trim_matches(['[', ']', '(', ')', ' ']);
                if s.is_empty() {
                    continue;
                }
                match s.trim().parse::<f64>() {
                    Ok(v) if v.is_finite() => nums.push(v),
                    _ => {
                        return Err(format!(
                        "'{}' isn't a target: exit, far, portal <name>, <x> <y> <z> or room <n>",
                        words.join(" ")
                    ))
                    }
                }
            }
        }
        if nums.len() != 3 {
            return Err(format!(
                "a spot is three numbers, x y z (landblock-local meters); got {}",
                nums.len()
            ));
        }
        if nums.iter().any(|v| v.abs() > MAX_COORDINATE) {
            return Err(format!(
                "x, y and z are landblock-local meters (within {})",
                fixed(MAX_COORDINATE, 0)
            ));
        }
        Ok(Self::Position(nums[0], nums[1], nums[2]))
    }
}

/// `v` as .NET's `0.##` writes it: at most `d` decimals, the trailing zeros dropped.
#[must_use]
pub fn hashes(v: f64, d: usize) -> String {
    let s = fixed(v, d);
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    };
    if s == "-0" {
        "0".to_owned()
    } else {
        s
    }
}

// ── What the travel is asked and answers ───────────────────────────────────────────────────

/// What the route maker reads beyond the map (`FillDunWorldExtras`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RouteExtras {
    /// Each portal's appraised destination text, by id, where the client has it.
    pub destinations: BTreeMap<u32, String>,
    /// Where the character came into this dungeon, its cell and place, when it was seen.
    pub arrival: Option<(u32, f64, f64, f64)>,
    /// The share of the floor explored, when known.
    pub explored: Option<f64>,
}

/// One point of a saved route, for `info`: its kind and its place in metres from the world's
/// corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InfoPoint {
    pub kind: StepKind,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// The kinds of point a route file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepKind {
    Point,
    Checkpoint,
    Portal,
    Recall,
    Pause,
    Chat,
    Jump,
    Npc,
    Vendor,
    Other,
}

impl StepKind {
    /// Walked to and nothing more (`IsPlainWaypoint`).
    #[must_use]
    pub const fn walked(self) -> bool {
        matches!(self, Self::Point | Self::Checkpoint)
    }

    /// The word `info` counts it under, `None` for a plain point.
    #[must_use]
    pub const fn word(self) -> Option<&'static str> {
        match self {
            Self::Portal => Some("portal"),
            Self::Recall => Some("recall"),
            Self::Pause => Some("pause"),
            Self::Chat => Some("chat"),
            Self::Jump => Some("jump"),
            Self::Npc => Some("npc"),
            Self::Vendor => Some("vendor"),
            Self::Checkpoint => Some("checkpoint"),
            Self::Point | Self::Other => None,
        }
    }
}

/// A route maker's request, carried in a [`PatrolAsk`].
#[derive(Debug, Clone, PartialEq)]
pub enum RouteAsk {
    /// `/ra dunroute <name> to <target>`: the route laid, for the caller to save.
    To {
        target: DunTarget,
        extras: RouteExtras,
    },
    /// `/ra dunroute where`.
    Where { extras: RouteExtras },
    /// `/ra dunroute info <name>`: the saved route's points, whether it is circular, and the
    /// character's cell in the ask.
    Info {
        points: Vec<InfoPoint>,
        circular: bool,
    },
    /// `/ra dunpatrol-save`: the patrol, and what its lap leaves out.
    PatrolSave,
    /// `/ra dunnav-to`: the walk to `dest` in `goal_cell`, or to the cell's own spot with
    /// `by_cell`. The hazard cells are the ask's live ones.
    NavTo {
        goal_cell: u32,
        dest: (f64, f64, f64),
        by_cell: bool,
    },
    /// The dungeon hunt's map work ([`super::hunt_travel`]): the doors and things placed, the
    /// walking distances, and the walk to a goal.
    Hunt(super::hunt_travel::HuntAsk),
    /// Camp's spots, sight and walks ([`super::camp`]).
    Camp(Box<super::camp::CampAsk>),
}

/// What the route maker answers, in a [`PatrolOutcome`]. With it the outcome's `result` holds
/// no patrol, except for [`RouteAnswer::PatrolSave`].
#[derive(Debug, Clone, PartialEq)]
pub enum RouteAnswer {
    Route(Result<DunRouteBuild, String>),
    Where(DunWhere),
    Info(DunRouteInfo),
    /// The dungeon's cells, those walkable from the start, and those the lap covers.
    PatrolSave {
        cells: usize,
        reachable: usize,
        covered: usize,
    },
    NavTo(NavToAnswer),
    /// The dungeon hunt's answer.
    Hunt(Box<super::hunt_travel::HuntAnswer>),
    /// Camp's spots, sight or walk.
    Camp(Box<super::camp::CampAnswer>),
}

/// What the walk of `/ra dunnav-to` came to.
#[derive(Debug, Clone, PartialEq)]
pub enum NavToAnswer {
    /// The cell asked for is not on the map.
    NotOnMap,
    /// The character is in the cell asked for already.
    Already,
    /// No walk from `start` to `goal`.
    NoWalk { start: u32, goal: u32 },
    /// A walk with no points.
    NoPoints,
    /// The walk, each point's cell, and how many cells it goes through.
    Laid {
        route: LaidRoute,
        cells: Vec<u32>,
        start: u32,
        goal: u32,
        path_cells: usize,
    },
}

// ── Routes ──────────────────────────────────────────────────────────────────────────────────

/// A portal step at a route's end: where it is used from, the portal's name and where it stands.
#[derive(Debug, Clone, PartialEq)]
pub struct PortalStep {
    pub at: (f64, f64, f64),
    pub name: String,
    pub class: u32,
    pub portal: (f64, f64, f64),
}

/// A route laid to a target, before it is saved (`DunRouteBuild`).
#[derive(Debug, Clone, PartialEq)]
pub struct DunRouteBuild {
    /// The walk, the character's spot first.
    pub points: Vec<PatrolPoint>,
    /// The portal step after the walk, for a route to a portal.
    pub portal_step: Option<PortalStep>,
    pub kind: DunTargetKind,
    /// "the exit portal 'Surface Portal' (named like an exit)", for chat.
    pub target_text: String,
    pub why: String,
    pub portal: Option<PatrolPortal>,
    pub room: Option<usize>,
    pub start_cell: u32,
    pub goal_cell: u32,
    /// Where it ends: the spot, the room's middle, the portal.
    pub goal: (f64, f64, f64),
    pub path_cells: usize,
    pub doorways: i32,
    pub meters: f64,
    pub left_out: Vec<String>,
    pub notes: Vec<String>,
}

/// The world a route is laid in: the patrol's, and what is known beside the map.
#[derive(Debug)]
pub struct RouteWorld<'a> {
    pub w: DunRouteWorld<'a>,
    pub extras: RouteExtras,
}

impl RouteWorld<'_> {
    /// The hazard cells in this landblock (`HazardsHere`).
    #[must_use]
    pub fn hazards_here(&self) -> usize {
        hazards_here(self.w.hazards.as_ref(), self.w.landblock)
    }

    fn dist_to(&self, p: &PatrolPortal) -> f64 {
        dist3(p.x, p.y, p.z, self.w.x, self.w.y, self.w.z)
    }

    fn destination(&self, p: &PatrolPortal) -> Option<String> {
        self.extras
            .destinations
            .get(&p.id)
            .map(|d| d.trim().to_owned())
            .filter(|d| !d.is_empty())
    }
}

/// The hazard cells of `hazards` in `landblock`.
#[must_use]
pub fn hazards_here(hazards: Option<&BTreeSet<u32>>, landblock: u16) -> usize {
    hazards.map_or(0, |h| {
        h.iter()
            .filter(|&&c| c >> 16 == u32::from(landblock))
            .count()
    })
}

/// A portal's name says it leads out: one of its words is exit, surface, leave, outside, out or
/// return (`ExitWords`).
#[must_use]
pub fn exit_words(name: &str) -> bool {
    const WORDS: [&str; 6] = ["exit", "surface", "leave", "outside", "out", "return"];
    name.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|w| WORDS.iter().any(|x| w.eq_ignore_ascii_case(x)))
}

/// An appraised destination that is a spot on the landscape, "12.3N, 45.6E"
/// (`LandscapeCoords`).
#[must_use]
pub fn landscape_coords(text: &str) -> bool {
    let s: Vec<char> = text.chars().collect();
    let word = |c: char| c.is_alphanumeric() || c == '_';
    // A number with an optional fraction from `i`: where it ends.
    let number = |mut i: usize| -> Option<usize> {
        let start = i;
        while i < s.len() && s[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return None;
        }
        if i + 1 < s.len() && s[i] == '.' && s[i + 1].is_ascii_digit() {
            i += 1;
            while i < s.len() && s[i].is_ascii_digit() {
                i += 1;
            }
        }
        Some(i)
    };
    let spaces = |mut i: usize| {
        while i < s.len() && s[i].is_whitespace() {
            i += 1;
        }
        i
    };
    let one_of = |i: usize, set: &[char]| i < s.len() && set.contains(&s[i].to_ascii_uppercase());
    (0..s.len()).any(|start| {
        let Some(i) = number(start) else {
            return false;
        };
        let i = spaces(i);
        if !one_of(i, &['N', 'S']) {
            return false;
        }
        let mut i = spaces(i + 1);
        if i < s.len() && s[i] == ',' {
            i += 1;
        }
        let i = spaces(i);
        let Some(i) = number(i) else {
            return false;
        };
        let i = spaces(i);
        one_of(i, &['E', 'W']) && (i + 1 >= s.len() || !word(s[i + 1]))
    })
}

/// Why each known portal would be the exit, best first (`ExitCandidates`): rank 0 its
/// destination is a spot on the landscape, 1 named like an exit, 2 the nearest to where the
/// character came in (within [`ARRIVAL_REACH_METERS`]), 3 the only portal known. A wrecked
/// portal ("Destroyed ...") never is. Ties go to the nearest to the character.
#[must_use]
pub fn exit_candidates(w: &RouteWorld<'_>) -> Vec<(PatrolPortal, i32, String)> {
    let usable: Vec<&PatrolPortal> =
        w.w.portals
            .iter()
            .filter(|p| !p.name.to_lowercase().starts_with("destroyed"))
            .collect();
    let mut by_arrival: Option<usize> = None;
    if let Some((_, ax, ay, az)) = w.extras.arrival {
        let mut best = ARRIVAL_REACH_METERS;
        for (i, p) in usable.iter().enumerate() {
            let d = dist3(p.x, p.y, p.z, ax, ay, az);
            if d <= best {
                best = d;
                by_arrival = Some(i);
            }
        }
    }
    let mut list = Vec::new();
    for (i, p) in usable.iter().enumerate() {
        let dest = w.destination(p);
        if let Some(d) = dest.filter(|d| landscape_coords(d)) {
            list.push((
                (*p).clone(),
                0,
                format!("its destination is on the landscape ({d})"),
            ));
        } else if exit_words(&p.name) {
            list.push(((*p).clone(), 1, "named like an exit".to_owned()));
        } else if by_arrival == Some(i) {
            list.push((
                (*p).clone(),
                2,
                "the portal nearest where you came in".to_owned(),
            ));
        } else if usable.len() == 1 {
            list.push(((*p).clone(), 3, "the only portal known here".to_owned()));
        }
    }
    // List.Sort is .NET's unstable sort: sorted by index as it sorts.
    let mut order: Vec<usize> = (0..list.len()).collect();
    net_sort_by(&mut order, &|&a: &usize, &b: &usize| {
        let (pa, ra, _) = &list[a];
        let (pb, rb, _) = &list[b];
        if ra == rb {
            net_cmp(w.dist_to(pa), w.dist_to(pb))
        } else {
            ra.cmp(rb)
        }
    });
    order.into_iter().map(|i| list[i].clone()).collect()
}

/// The known portals by name, nearest first, with how far each is (`PortalNames`).
fn portal_names(w: &RouteWorld<'_>) -> String {
    let mut all: Vec<&PatrolPortal> = w.w.portals.iter().collect();
    all.sort_by(|a, b| net_cmp(w.dist_to(a), w.dist_to(b)));
    all.iter()
        .map(|p| format!("'{}' ({} m)", p.name, fixed(w.dist_to(p), 0)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The exit and why (`PickExit`).
fn pick_exit(w: &RouteWorld<'_>) -> Result<(PatrolPortal, String), String> {
    if let Some((p, _, why)) = exit_candidates(w).into_iter().next() {
        return Ok((p, why));
    }
    Err(if w.w.portals.is_empty() {
        "no portal is known in this dungeon yet. The client only knows the objects it has been sent: walk on until the exit portal shows (the radar draws portals), then try again".to_owned()
    } else {
        format!(
            "can't tell which portal is the exit: none is named like one, and the client didn't see where you came in. Portals known: {}. Ask for one: to portal <name>",
            portal_names(w)
        )
    })
}

/// The portal of `name`, exact (any case) else the names holding it, the nearest of several
/// (`PickPortal`).
fn pick_portal(w: &RouteWorld<'_>, name: &str) -> Result<(PatrolPortal, String), String> {
    let low = name.to_lowercase();
    let exact: Vec<&PatrolPortal> =
        w.w.portals
            .iter()
            .filter(|p| p.name.to_lowercase() == low)
            .collect();
    let list: Vec<&PatrolPortal> = if exact.is_empty() {
        w.w.portals
            .iter()
            .filter(|p| p.name.to_lowercase().contains(&low))
            .collect()
    } else {
        exact.clone()
    };
    if list.is_empty() {
        return Err(if w.w.portals.is_empty() {
            format!("no portal named '{name}' is known: the client knows no portal in this dungeon yet (it only knows the objects it has been sent)")
        } else {
            format!(
                "no portal named '{name}' is known here. Portals known: {}",
                portal_names(w)
            )
        });
    }
    // OrderBy keeps the first of equals.
    let mut pick = list[0];
    for p in &list[1..] {
        if w.dist_to(p) < w.dist_to(pick) {
            pick = p;
        }
    }
    let why = if list.len() > 1 {
        format!("{} portals match '{name}': the nearest", list.len())
    } else if exact.is_empty() {
        format!("its name has '{name}' in it")
    } else {
        String::new()
    };
    Ok((pick.clone(), why))
}

/// The cell a portal stands in (`CellOfPortal`).
fn cell_of_portal(graph: &Graph, geo: Option<&DungeonGeometry>, p: &PatrolPortal) -> u32 {
    if p.cell != 0 && graph.contains_key(&p.cell) {
        p.cell
    } else {
        cell_at_xyz(graph, geo, p.x, p.y, p.z)
    }
}

/// The walking distance from `start` to every cell it reaches (`WalkDistances`): Dijkstra over
/// the walkable openings, no drop and no hazard cell, origin to origin with the climbs counted.
#[must_use]
pub fn walk_distances(graph: &Graph, start: u32, hazards: Hazards<'_>) -> BTreeMap<u32, f64> {
    walk_distances_from(graph, start, hazards, None)
}

/// [`walk_distances`], with each cell's first hop when `first_hop` is given: the cell next to
/// `start` the walk to it starts through (`WalkDistances`' `firstHop`, for the dungeon hunt).
#[must_use]
pub fn walk_distances_from(
    graph: &Graph,
    start: u32,
    hazards: Hazards<'_>,
    mut first_hop: Option<&mut BTreeMap<u32, u32>>,
) -> BTreeMap<u32, f64> {
    let mut dist = BTreeMap::from([(start, 0.0)]);
    let mut pq = NetHeap::new();
    pq.enqueue(start, 0.0);
    while let Some((c, d)) = pq.dequeue() {
        let Some(n) = graph.get(&c) else {
            continue;
        };
        if d > dist.get(&c).copied().unwrap_or(f64::MAX) {
            continue;
        }
        for &nb in &n.neighbors {
            let Some(o) = graph.get(&nb) else {
                continue;
            };
            if is_drop_edge(n, o) || hazards.is_some_and(|h| h.contains(&nb)) {
                continue;
            }
            let (n_ns, n_ew) = nav_units(n);
            let (o_ns, o_ew) = nav_units(o);
            let level = (sq((o_ns - n_ns) * 240.0) + sq((o_ew - n_ew) * 240.0)).sqrt();
            let nd = d + level + f64::from((o.z - n.z).abs());
            if dist.get(&nb).is_some_and(|&old| old <= nd) {
                continue;
            }
            dist.insert(nb, nd);
            if let Some(hops) = first_hop.as_deref_mut() {
                let hop = if c == start {
                    nb
                } else {
                    hops.get(&c).copied().unwrap_or(nb)
                };
                hops.insert(nb, hop);
            }
            pq.enqueue(nb, nd);
        }
    }
    dist
}

/// The cell farthest from `start` on foot and how far, the lowest id of equals, or `None` when
/// the start leads nowhere (`FarthestCell`).
#[must_use]
pub fn farthest_cell(graph: &Graph, start: u32, hazards: Hazards<'_>) -> Option<(u32, f64)> {
    if !graph.contains_key(&start) {
        return None;
    }
    let mut best: Option<(u32, f64)> = None;
    for (&c, &d) in &walk_distances(graph, start, hazards) {
        if c == start {
            continue;
        }
        if best.is_none_or(|(b, bd)| d > bd || (d == bd && c < b)) {
            best = Some((c, d));
        }
    }
    best
}

/// The cells walkable from `start` (`ReachableCount`).
#[must_use]
pub fn reachable_count(graph: &Graph, start: u32, hazards: Hazards<'_>) -> usize {
    if graph.contains_key(&start) {
        walk_distances(graph, start, hazards).len()
    } else {
        0
    }
}

/// Adds `p` unless it is on top of the last point, which then keeps the doorway mark of either
/// (`Append`).
fn append(pts: &mut Vec<PatrolPoint>, p: PatrolPoint) {
    if let Some(last) = pts.last_mut() {
        if level(last, &p) < MIN_SPACING_METERS && (last.z - p.z).abs() < 0.5 {
            last.doorway |= p.doorway;
            return;
        }
    }
    pts.push(p);
}

/// The route from the character to `t`, once to its end, the character's spot first
/// (`TryBuildRoute`).
///
/// # Errors
/// There is no such target, or no walkable way to it.
#[allow(clippy::too_many_lines)]
pub fn try_build_route(w: &RouteWorld<'_>, t: &DunTarget) -> Result<DunRouteBuild, String> {
    let (graph, geo) = (w.w.graph, w.w.geo);
    let hazards = w.w.hazards.as_ref();
    if graph.is_empty() {
        return Err("this dungeon has no cells on the map".into());
    }
    if !graph.contains_key(&w.w.start_cell) {
        return Err("can't place you on the dungeon map".into());
    }
    let mut log = PatrolLog::new();
    let mut b = DunRouteBuild {
        points: Vec::new(),
        portal_step: None,
        kind: t.kind(),
        target_text: String::new(),
        why: String::new(),
        portal: None,
        room: None,
        start_cell: w.w.start_cell,
        goal_cell: 0,
        goal: (0.0, 0.0, 0.0),
        path_cells: 0,
        doorways: 0,
        meters: 0.0,
        left_out: Vec::new(),
        notes: Vec::new(),
    };
    let goal = match t {
        DunTarget::Exit | DunTarget::Portal(_) => {
            let (portal, why) = match t {
                DunTarget::Portal(name) => pick_portal(w, name)?,
                _ => pick_exit(w)?,
            };
            let goal = cell_of_portal(graph, geo, &portal);
            b.goal = (portal.x, portal.y, portal.z);
            let what = if *t == DunTarget::Exit {
                "the exit portal"
            } else {
                "portal"
            };
            b.target_text = format!(
                "{what} '{}'{}",
                portal.name,
                if why.is_empty() {
                    String::new()
                } else {
                    format!(" ({why})")
                }
            );
            b.why = why;
            b.portal = Some(portal);
            goal
        }
        DunTarget::Position(x, y, z) => {
            let goal = cell_at_xyz(graph, geo, *x, *y, *z);
            let Some(gn) = graph.get(&goal).filter(|_| goal != 0) else {
                return Err("can't place that spot on the dungeon map".into());
            };
            let off = ((gn.x - x).powi(2) + (gn.y - y).powi(2)).sqrt();
            let on_floor = geo.is_some_and(|g| g.on_cell_floor(goal, *x, *y, *z));
            if !on_floor && off > POSITION_REACH_METERS {
                return Err(format!(
                    "({}, {}, {}) isn't inside this dungeon: its nearest cell is {} m away",
                    hashes(*x, 2),
                    hashes(*y, 2),
                    hashes(*z, 2),
                    fixed(off, 0)
                ));
            }
            if geo.is_some_and(|g| g.floor_cell_count() > 0 && !g.on_walkable_floor(*x, *y, *z)) {
                b.notes.push("that spot isn't on a floor the dungeon map knows (in a wall, or another height): the route still ends on it".into());
            }
            b.goal = (*x, *y, *z);
            b.target_text = format!(
                "({}, {}, {}) in cell {goal:08X}",
                hashes(*x, 2),
                hashes(*y, 2),
                hashes(*z, 2)
            );
            goal
        }
        DunTarget::Room(n) => {
            let Some(geo) = geo else {
                return Err("rooms are numbered from the dungeon map, which isn't loaded yet: try again in a moment".into());
            };
            let rooms = build_rooms(graph, geo, None, true);
            let Some(cells) = rooms.cells.get(*n) else {
                return Err(format!(
                    "invalid room {n}. Choose 0 to {}. Use /ra dunroute where to check your room",
                    rooms.cells.len().saturating_sub(1)
                ));
            };
            let Some((mid, goal)) = room_middle(graph, geo, cells, w.w.wall, &mut log)
                .filter(|(_, c)| graph.contains_key(c))
            else {
                return Err(format!("room {n} has no point to go to"));
            };
            b.goal = (mid.x, mid.y, mid.z);
            b.room = Some(*n);
            b.target_text = format!(
                "room {n} ({} cell{}), its middle",
                cells.len(),
                if cells.len() == 1 { "" } else { "s" }
            );
            goal
        }
        DunTarget::Far => {
            let Some((far, walk)) = farthest_cell(graph, w.w.start_cell, hazards) else {
                return Err(
                    "there is nowhere to walk to from here (no walkable way out of this cell)"
                        .into(),
                );
            };
            let node = &graph[&far];
            let mid = geo.and_then(|g| room_middle(graph, g, &[far], w.w.wall, &mut log));
            b.goal = mid.map_or((node.x, node.y, f64::from(node.z)), |(m, _)| {
                (m.x, m.y, m.z)
            });
            b.target_text = format!(
                "the farthest spot on foot, cell {far:08X} (about {} m away walking)",
                fixed(walk, 0)
            );
            far
        }
    };
    b.goal_cell = goal;
    if !graph.contains_key(&goal) {
        return Err("the target isn't on the dungeon map".into());
    }
    // The portals it isn't going to are kept out of, as the patrol keeps out of them: a portal
    // fires at a touch.
    let others: Vec<PatrolPortal> =
        w.w.portals
            .iter()
            .filter(|p| b.portal.as_ref().is_none_or(|q| q.id != p.id))
            .cloned()
            .collect();

    // Over the floor map when it has a way there ([`super::floor_patrol`]); over the cells, below,
    // when not.
    let floor_way = floor_way(
        graph,
        w.w.start_cell,
        hazards,
        geo,
        w.w.wall,
        &others,
        (w.w.x, w.w.y, w.w.z),
        b.goal,
        w.w.traverse_traps,
        &mut log,
    );

    // The cell path: no drop and no hazard cell, though the goal may be one.
    let path = if goal == w.w.start_cell {
        vec![goal]
    } else {
        find_path(w.w.start_cell, goal, graph, hazards)
    };
    if path.is_empty() && floor_way.is_none() {
        let via_hazard = hazards.is_some_and(|h| !h.is_empty())
            && !find_path(w.w.start_cell, goal, graph, None).is_empty();
        return Err(format!(
            "{} can't be walked to from here: {}",
            b.target_text,
            if via_hazard {
                "the only ways go through lava/acid cells, which routes keep out of"
            } else {
                "it is only reached by a drop (a jump down the macro cannot walk), or is not joined to where you stand"
            }
        ));
    }
    b.path_cells = path.len();

    // The points every dungeon path is laid with (`BuildPathPoints`, `BuildNavRoute`).
    let (gx, gy, gz) = b.goal;
    let mut pts = vec![log.point(w.w.x, w.w.y, w.w.z, false)];
    match (floor_way.as_ref(), geo.filter(|g| g.doorway_count() > 0)) {
        (Some(way), _) => {
            for &p in way {
                append(&mut pts, p);
            }
            let end = log.point(gx, gy, gz, false);
            append(&mut pts, end);
            b.doorways =
                i32::try_from(way.iter().filter(|p| p.doorway).count()).unwrap_or(i32::MAX);
        }
        (None, Some(g)) => {
            let (laid, doorways) = build_path_points(
                &path,
                graph,
                Some(g),
                hazards,
                (w.w.x, w.w.y, w.w.z),
                (gx, gy, gz),
                true,
                &mut log,
            );
            for p in laid {
                append(&mut pts, p);
            }
            b.doorways = doorways;
            let end = log.point(gx, gy, gz, false);
            append(&mut pts, end);
        }
        (None, None) => {
            let mut cell_route =
                build_nav_route(&path, graph, gx, gy, None, None, None, 0.0, 0.0, &mut log);
            // The cell walk leaves the end's height out.
            if let Some(last) = cell_route.points.last_mut() {
                last.z = gz;
            }
            for p in cell_route.points {
                append(&mut pts, p);
            }
            if geo.is_none() {
                b.notes.push("the dungeon map isn't loaded yet, so the points are in the middle of each cell. Make it again in a moment to line them up on doorways".into());
            }
        }
    }
    if pts.len() == 1 {
        pts.push(log.point(gx, gy, gz, false));
    }

    // A portal target: the route stops at its edge, and a portal step uses it.
    if let Some(portal) = &b.portal {
        let centre = log.point(portal.x, portal.y, portal.z, false);
        append(&mut pts, centre);
        let approach = stop_at_portal(&mut pts, portal, &mut log);
        b.portal_step = Some(PortalStep {
            at: (approach.x, approach.y, approach.z),
            name: portal.name.clone(),
            class: PORTAL_OBJECT_CLASS,
            portal: (portal.x, portal.y, portal.z),
        });
    }

    if !others.is_empty() && floor_way.is_none() {
        let mut reports: Vec<PortalAvoidance> =
            others.iter().cloned().map(PortalAvoidance::new).collect();
        let unresolved = keep_out_of_portals(
            &mut pts,
            false,
            graph,
            geo,
            &others,
            Some(&mut reports),
            w.w.wall,
            &mut log,
        );
        for r in &reports {
            if r.moved + r.dropped + r.bent > 0 {
                b.left_out.push(format!(
                    "kept out of portal '{}' ({} leg(s) bent round it, {} point(s) moved)",
                    r.portal.name,
                    r.bent,
                    r.moved + r.dropped
                ));
            }
        }
        let mut said = BTreeSet::new();
        for (k, _) in unresolved {
            if said.insert(k) {
                b.notes.push(format!(
                    "a leg passes portal '{}' closer than {} m: no path around was found, and touching it takes you through",
                    others[k].name,
                    hashes(others[k].radius, 1)
                ));
            }
        }
    }
    b.points = pts;
    b.meters = route_meters(&b.points, false);
    let hz = w.hazards_here();
    if hz > 0 {
        b.left_out.push(format!(
            "{hz} lava/acid cell{} kept out of",
            if hz == 1 { "" } else { "s" }
        ));
    }
    add_known_notes(w, &mut b.notes);
    Ok(b)
}

/// Cuts `pts` (the character first, the portal's centre last) where it first comes to the
/// portal's circle on its level, and answers the spot: the route ends there and the portal step
/// uses the portal from it (`StopAtPortal`).
pub fn stop_at_portal(
    pts: &mut Vec<PatrolPoint>,
    p: &PatrolPortal,
    log: &mut PatrolLog,
) -> PatrolPoint {
    if inside_portal(p, pts[0].x, pts[0].y, pts[0].z) {
        pts.truncate(1);
        return pts[0];
    }
    for i in 0..pts.len().saturating_sub(1) {
        let (a, b) = (pts[i], pts[i + 1]);
        if leg_distance(p, &a, &b).0 >= p.radius - 0.01 {
            continue;
        }
        let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
        let n = pyreal_primitives::num::to_i32_f64((len / 0.1).ceil()).max(1);
        let mut last = None;
        for k in 1..=n {
            let s = f64::from(k) / f64::from(n);
            let (x, y, z) = (
                a.x + (b.x - a.x) * s,
                a.y + (b.y - a.y) * s,
                a.z + (b.z - a.z) * s,
            );
            if inside_portal(p, x, y, z) {
                break;
            }
            last = Some((x, y, z));
        }
        pts.truncate(i + 1);
        if let Some((x, y, z)) = last {
            let q = log.point(x, y, z, false);
            append(pts, q);
        }
        return pts[pts.len() - 1];
    }
    // Never in the circle (another level): the route ends where it got to.
    if pts.len() > 1 {
        pts.pop();
    }
    pts[pts.len() - 1]
}

/// The notes every answer carries about what isn't known yet (`AddKnownNotes`).
pub fn add_known_notes(w: &RouteWorld<'_>, notes: &mut Vec<String>) {
    let n = w.w.portals.len();
    notes.push(if n == 0 {
        "no portal is known here yet (the client only knows the ones it has been sent)".to_owned()
    } else {
        format!(
            "{n} portal{} known here (the client only knows the ones it has been sent)",
            if n == 1 { "" } else { "s" }
        )
    });
    if let Some(e) = w.extras.explored.filter(|e| *e < 0.995) {
        notes.push(format!(
            "{}% of this dungeon's floor explored: lava/acid not sighted yet isn't kept out of",
            fixed(e * 100.0, 0)
        ));
    }
}

/// The walked length of a route's points (`RouteYards`), the closing leg of a circular route
/// with more than two points counted.
#[must_use]
pub fn route_meters(pts: &[PatrolPoint], circular: bool) -> f64 {
    let leg =
        |a: &PatrolPoint, b: &PatrolPoint| (sq(a.x - b.x) + sq(a.y - b.y) + sq(a.z - b.z)).sqrt();
    let mut total: f64 = pts.windows(2).map(|w| leg(&w[0], &w[1])).sum();
    if circular && pts.len() > 2 {
        total += leg(&pts[pts.len() - 1], &pts[0]);
    }
    total
}

// ── Info ────────────────────────────────────────────────────────────────────────────────────

/// A saved route described (`DunRouteInfo`).
#[derive(Debug, Clone, PartialEq)]
pub struct DunRouteInfo {
    pub points: usize,
    pub waypoints: usize,
    /// The steps by kind, in RynthAi's order of their names.
    pub steps: BTreeMap<&'static str, usize>,
    pub meters: f64,
    pub landblock: Option<u16>,
    /// The landblocks its points fall in, most points first.
    pub landblocks: Vec<u16>,
    pub dungeon: Option<bool>,
    pub cells: Option<usize>,
    pub start_cell: u32,
    pub end_cell: u32,
    /// "yes", "partly", "no", or "unknown" when the character isn't in a dungeon.
    pub for_this_dungeon: &'static str,
    pub points_here: usize,
    pub notes: Vec<String>,
}

/// The landblock a place in metres from the world's corner falls in, `None` off the map
/// (`LandblockOf`).
#[must_use]
pub fn landblock_of(x: f64, y: f64) -> Option<u16> {
    let side = 256.0 * BLOCK;
    if x < 0.0 || y < 0.0 || x >= side || y >= side {
        return None;
    }
    let (bx, by) = (
        pyreal_primitives::num::to_i32_f64((x / BLOCK).floor()),
        pyreal_primitives::num::to_i32_f64((y / BLOCK).floor()),
    );
    u16::try_from((bx << 8) | by).ok()
}

/// The corner of landblock `lb`, metres from the world's corner.
fn origin(lb: u16) -> (f64, f64) {
    (f64::from(lb >> 8) * BLOCK, f64::from(lb & 0xFF) * BLOCK)
}

/// The cell of `graph` (landblock `lb`'s) a route point is in, by its origin's distance and
/// height. A height of 0 is one an old route did not record (`InCellOf`).
fn in_cell_of(graph: &Graph, lb: u16, p: &InfoPoint) -> Option<u32> {
    let (ox, oy) = origin(lb);
    let (x, y) = (p.x - ox, p.y - oy);
    let cell = nearest_cell(graph, x, y, (p.z != 0.0).then(|| single(p.z)))?;
    let n = graph.get(&cell)?;
    if ((n.x - x).powi(2) + (n.y - y).powi(2)).sqrt() > IN_CELL_REACH_METERS {
        return None;
    }
    (p.z == 0.0 || (f64::from(n.z) - p.z).abs() <= IN_CELL_RISE).then_some(cell)
}

/// Whether a cell origin of `graph` (landblock `lb`'s) is within `reach` of a point, level
/// (`NearCell`).
fn near_cell(graph: &Graph, lb: u16, p: &InfoPoint, reach: f64) -> bool {
    let (ox, oy) = origin(lb);
    graph
        .values()
        .any(|n| ((n.x - (p.x - ox)).powi(2) + (n.y - (p.y - oy)).powi(2)).sqrt() <= reach)
}

/// A saved route described (`DescribeRoute`): its points and steps, walked length, the
/// landblocks its points fall in, the cells under them, and whether it was made for the dungeon
/// the character stands in (`player_cell`, in none when 0 or outdoors), judged as the route
/// walk's area hold judges each point (`ClassifyArea`). `graph_of` gives a landblock's cells and
/// `is_dungeon` whether it is a dungeon, `None` where it can't tell.
pub fn describe_route(
    points: &[InfoPoint],
    circular: bool,
    player_cell: u32,
    mut graph_of: impl FnMut(u16) -> Option<Graph>,
    mut is_dungeon: impl FnMut(u16) -> Option<bool>,
) -> DunRouteInfo {
    let mut info = DunRouteInfo {
        points: points.len(),
        waypoints: 0,
        steps: [
            "portal",
            "recall",
            "pause",
            "chat",
            "jump",
            "npc",
            "vendor",
            "checkpoint",
        ]
        .into_iter()
        .map(|k| (k, 0))
        .collect(),
        meters: 0.0,
        landblock: None,
        landblocks: Vec::new(),
        dungeon: None,
        cells: None,
        start_cell: 0,
        end_cell: 0,
        for_this_dungeon: "unknown",
        points_here: 0,
        notes: Vec::new(),
    };
    for p in points {
        if p.kind.walked() {
            info.waypoints += 1;
        }
        if let Some(k) = p.kind.word() {
            *info.steps.entry(k).or_default() += 1;
        }
    }
    // The walked length: legs between plain waypoints, a step breaking the walk.
    let leg = |a: &InfoPoint, b: &InfoPoint| (sq(a.x - b.x) + sq(a.y - b.y) + sq(a.z - b.z)).sqrt();
    info.meters = points
        .windows(2)
        .filter(|w| w[0].kind.walked() && w[1].kind.walked())
        .map(|w| leg(&w[0], &w[1]))
        .sum();
    if circular
        && points.len() > 2
        && points[0].kind.walked()
        && points[points.len() - 1].kind.walked()
    {
        info.meters += leg(&points[points.len() - 1], &points[0]);
    }

    let walk: Vec<&InfoPoint> = points.iter().filter(|p| p.kind.walked()).collect();
    let mut by_lb: BTreeMap<u16, usize> = BTreeMap::new();
    for p in &walk {
        if let Some(lb) = landblock_of(p.x, p.y) {
            *by_lb.entry(lb).or_default() += 1;
        }
    }
    let mut lbs: Vec<(u16, usize)> = by_lb.into_iter().collect();
    lbs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    info.landblocks = lbs.into_iter().map(|(lb, _)| lb).collect();

    // The character's dungeon, as the route walk's area hold sees it: the same landblock, or
    // within reach of its cells.
    let p_lb = u16::try_from(player_cell >> 16).unwrap_or(0);
    let in_cell = player_cell != 0 && player_cell & 0xFFFF >= 0x0100;
    let player_in_dungeon = in_cell && is_dungeon(p_lb) == Some(true);
    let player_graph = if player_in_dungeon {
        graph_of(p_lb)
    } else {
        None
    };
    if let Some(pg) = player_graph.as_ref().filter(|_| player_in_dungeon) {
        for p in &walk {
            let here = landblock_of(p.x, p.y)
                .is_some_and(|lb| lb == p_lb || near_cell(pg, p_lb, p, AREA_CELL_REACH_METERS));
            if here {
                info.points_here += 1;
            }
        }
        info.for_this_dungeon = if walk.is_empty() {
            "unknown"
        } else if info.points_here == walk.len() {
            "yes"
        } else if info.points_here == 0 {
            "no"
        } else {
            "partly"
        };
    } else if in_cell && player_graph.is_none() && is_dungeon(p_lb) == Some(true) {
        info.notes.push(
            "the dungeon data isn't loaded yet: whether it is this dungeon's can't be told".into(),
        );
    } else {
        info.notes
            .push("you aren't in a dungeon: \"forThisDungeon\" is unknown".into());
    }

    // The route's landblock: the character's dungeon when its points are there. Else the dungeon
    // whose cells most of its points are near, of the landblocks they fall in and the ones round
    // them (a dungeon's cells can lie outside its own square: the Tiny Hive 0x0289's are in
    // 0x0288's), else where most of them are (a landscape route).
    let mut route_lb = None;
    let mut g: Option<Graph> = None;
    if player_graph.is_some() && info.points_here > 0 && info.points_here * 2 >= walk.len() {
        route_lb = Some(p_lb);
        g = player_graph.clone();
    } else {
        let mut candidates = BTreeSet::new();
        for &lb in &info.landblocks {
            let (x, y) = (i32::from(lb >> 8), i32::from(lb & 0xFF));
            for dx in -1..=1 {
                for dy in -1..=1 {
                    let (cx, cy) = (x + dx, y + dy);
                    if (0..256).contains(&cx) && (0..256).contains(&cy) {
                        if let Ok(c) = u16::try_from((cx << 8) | cy) {
                            candidates.insert(c);
                        }
                    }
                }
            }
        }
        // Most points in one of its cells, height counted (dungeons side by side overlap in
        // plan at other depths), and at least half of them.
        let mut best_near = 0;
        for c in candidates {
            if is_dungeon(c) != Some(true) {
                continue;
            }
            let cg = if c == p_lb && player_graph.is_some() {
                player_graph.clone()
            } else {
                graph_of(c)
            };
            let Some(cg) = cg.filter(|cg| !cg.is_empty()) else {
                continue;
            };
            let near = walk
                .iter()
                .filter(|p| in_cell_of(&cg, c, p).is_some())
                .count();
            if near > best_near && near * 2 >= walk.len() {
                best_near = near;
                route_lb = Some(c);
                g = Some(cg);
            }
        }
        if route_lb.is_none() {
            route_lb = info.landblocks.first().copied();
        }
    }
    info.landblock = route_lb;
    if let Some(rl) = route_lb {
        info.dungeon = if g.is_some() {
            Some(true)
        } else {
            is_dungeon(rl)
        };
        if let Some(g) = g.as_ref().filter(|g| !g.is_empty()) {
            let mut cells = BTreeSet::new();
            let (mut first, mut last) = (0, 0);
            for p in &walk {
                let Some(c) = in_cell_of(g, rl, p) else {
                    continue;
                };
                cells.insert(c);
                if first == 0 {
                    first = c;
                }
                last = c;
            }
            info.cells = Some(cells.len());
            info.start_cell = first;
            info.end_cell = last;
        }
        if info.dungeon == Some(false) {
            info.notes.push(format!(
                "landblock {rl:04X} isn't a dungeon: a landscape (or town) route"
            ));
        }
        if matches!(info.for_this_dungeon, "no" | "partly") && rl != p_lb {
            info.notes.push(format!(
                "it was made in landblock {rl:04X}; you are in {p_lb:04X}"
            ));
        }
    }
    info
}

/// Whether landblock `lb` is a dungeon (`NavRecoveryPlanner.ComputeIsDungeon`): it has interior
/// cells and no building, its land is flat at height 0, and it is not in the far north-west
/// corner where the test misses.
pub fn is_dungeon_landblock<S: NavSource + ?Sized>(src: &S, lb: u16) -> bool {
    let (x, y) = (lb >> 8, lb & 0xFF);
    if x < 0x08 && y > 0xF8 {
        return false;
    }
    if src.dungeon_cells(lb).is_empty() {
        return false;
    }
    let base = u32::from(lb) << 16;
    if (1..=64).any(|c| src.building(pyreal_primitives::CellId(base | c)).is_some()) {
        return false;
    }
    let Some(land) = src.landblock(pyreal_primitives::LandblockId(lb)) else {
        return false;
    };
    land.height.iter().all(|&h| h == 0)
}

// ── Where ───────────────────────────────────────────────────────────────────────────────────

/// One portal the client knows, as `where` lists it (`DunWherePortal`).
#[derive(Debug, Clone, PartialEq)]
pub struct DunWherePortal {
    pub portal: PatrolPortal,
    pub meters: f64,
    /// How far on foot along the cell path, `None` with no walkable way.
    pub walk_meters: Option<f64>,
    /// Why it would be the exit.
    pub exit: Option<String>,
    pub destination: Option<String>,
}

/// Where the character is in its dungeon (`RunDunWhere`'s reads).
#[derive(Debug, Clone, PartialEq)]
pub struct DunWhere {
    pub cells: usize,
    pub reachable: usize,
    pub map: bool,
    pub rooms: Option<usize>,
    pub room: Option<usize>,
    pub explored: Option<f64>,
    pub hazards: usize,
    pub arrival: Option<(u32, f64, f64, f64)>,
    pub portals: Vec<DunWherePortal>,
}

/// Every known portal with its distance, straight and on foot along the cell path, why it would
/// be the exit and its appraised destination, nearest first (`PortalsWhere`).
#[must_use]
pub fn portals_where(w: &RouteWorld<'_>) -> Vec<DunWherePortal> {
    let exits: BTreeMap<u32, String> = exit_candidates(w)
        .into_iter()
        .map(|(p, _, why)| (p.id, why))
        .collect();
    let (graph, start) = (w.w.graph, w.w.start_cell);
    let mut list: Vec<DunWherePortal> = Vec::new();
    for p in &w.w.portals {
        let mut e = DunWherePortal {
            portal: p.clone(),
            meters: w.dist_to(p),
            walk_meters: None,
            exit: exits.get(&p.id).cloned(),
            destination: w.destination(p),
        };
        let cell = cell_of_portal(graph, w.w.geo, p);
        if graph.contains_key(&start) && graph.contains_key(&cell) {
            let path = if cell == start {
                vec![cell]
            } else {
                find_path(start, cell, graph, w.w.hazards.as_ref())
            };
            if !path.is_empty() {
                let (mut len, mut px, mut py, mut pz) = (0.0, w.w.x, w.w.y, w.w.z);
                for c in &path[1..] {
                    let n = &graph[c];
                    let (nx, ny, nz) = (n.x, n.y, f64::from(n.z));
                    len += dist3(px, py, pz, nx, ny, nz);
                    (px, py, pz) = (nx, ny, nz);
                }
                e.walk_meters = Some(len + dist3(px, py, pz, p.x, p.y, p.z));
            }
        }
        list.push(e);
    }
    let mut order: Vec<usize> = (0..list.len()).collect();
    net_sort_by(&mut order, &|&a: &usize, &b: &usize| {
        net_cmp(list[a].meters, list[b].meters)
    });
    order.into_iter().map(|i| list[i].clone()).collect()
}

/// The dungeon round the character, for `where`.
#[must_use]
pub fn dun_where(w: &RouteWorld<'_>) -> DunWhere {
    let reachable = reachable_count(w.w.graph, w.w.start_cell, w.w.hazards.as_ref());
    let rooms = w.w.geo.map(|g| build_rooms(w.w.graph, g, None, true));
    DunWhere {
        cells: w.w.graph.len(),
        reachable,
        map: w.w.geo.is_some(),
        rooms: rooms.as_ref().map(|r| r.cells.len()),
        room: rooms
            .as_ref()
            .and_then(|r| r.room_of.get(&w.w.start_cell).copied()),
        explored: w.extras.explored,
        hazards: w.hazards_here(),
        arrival: w.extras.arrival,
        portals: portals_where(w),
    }
}

// ── The travel's half ───────────────────────────────────────────────────────────────────────

/// An outcome with nothing but the route maker's answer.
fn answered(answer: RouteAnswer, log: Vec<String>) -> PatrolOutcome {
    PatrolOutcome {
        result: Err((DunBuildRefusal::Other, String::new())),
        log,
        cells: Vec::new(),
        stuck: None,
        explore: None,
        route: Some(Box::new(answer)),
    }
}

/// A route maker's ask answered by the travel, `map` the dungeon's map and `surface_hazards` its
/// lava and acid floor cells (`RunDunRouteRequest`). The world is read as the patrol reads it,
/// and a refusal of it comes back as the patrol's would, with no answer.
#[must_use]
pub fn route_outcome(
    ask: &PatrolAsk,
    route: &RouteAsk,
    map: Option<&DungeonMap>,
    surface_hazards: Option<&BTreeSet<u32>>,
) -> PatrolOutcome {
    let mut log = Vec::new();
    let world = |who: &str, log: &mut Vec<String>| {
        try_get_dun_world(ask, map, surface_hazards, who, "DunRoute", log)
    };
    match route {
        RouteAsk::To { target, extras } => match world("dunroute", &mut log) {
            Ok(w) => {
                let rw = RouteWorld {
                    w,
                    extras: extras.clone(),
                };
                answered(RouteAnswer::Route(try_build_route(&rw, target)), log)
            }
            Err(e) => PatrolOutcome {
                log,
                ..PatrolOutcome::refused(e.0, &e.1)
            },
        },
        RouteAsk::Where { extras } => match world("dunroute where", &mut log) {
            Ok(w) => {
                let rw = RouteWorld {
                    w,
                    extras: extras.clone(),
                };
                answered(RouteAnswer::Where(dun_where(&rw)), log)
            }
            Err(e) => PatrolOutcome {
                log,
                ..PatrolOutcome::refused(e.0, &e.1)
            },
        },
        RouteAsk::PatrolSave => {
            let mut plain = ask.clone();
            plain.route = None;
            let mut out = try_build_dun_patrol(&plain, map, surface_hazards);
            if let (Ok(b), Some(m)) = (&out.result, map) {
                let hz = b.hazards.as_ref();
                let reachable = reachable_count(&m.graph, b.start_cell, hz);
                let rooms = (m.geometry.doorway_count() > 0)
                    .then(|| build_rooms(&m.graph, &m.geometry, hz, true));
                let covered = get_main_route_nodes(
                    &m.graph,
                    b.start_cell,
                    hz,
                    Some(&b.options),
                    rooms.as_ref(),
                    &mut PatrolLog::new(),
                )
                .len();
                out.route = Some(Box::new(RouteAnswer::PatrolSave {
                    cells: m.graph.len(),
                    reachable,
                    covered,
                }));
            }
            out
        }
        RouteAsk::NavTo {
            goal_cell,
            dest,
            by_cell,
        } => answered(
            RouteAnswer::NavTo(nav_to(ask, map, *goal_cell, *dest, *by_cell)),
            log,
        ),
        RouteAsk::Hunt(h) => super::hunt_travel::hunt_outcome(ask, h, map, surface_hazards),
        RouteAsk::Camp(c) => super::camp::camp_outcome(ask, c, map, surface_hazards),
        // The travel answers info with the cells of any landblock: [`info_outcome`].
        RouteAsk::Info { points, circular } => answered(
            RouteAnswer::Info(describe_route(
                points,
                *circular,
                ask.player_cell,
                |lb| {
                    map.filter(|_| lb == ask.landblock())
                        .map(|m| m.graph.clone())
                },
                |lb| (lb == ask.landblock() && ask.player_cell & 0xFFFF >= 0x0100).then_some(true),
            )),
            log,
        ),
    }
}

/// `info` answered with the cells of every landblock `src` has (`RunDunInfo`): a landblock is a
/// dungeon by [`is_dungeon_landblock`], and the character's own is one while it stands in one of
/// its cells.
#[must_use]
pub fn info_outcome<S: NavSource + ?Sized>(
    ask: &PatrolAsk,
    points: &[InfoPoint],
    circular: bool,
    src: &S,
) -> PatrolOutcome {
    let p_lb = ask.landblock();
    let in_cell = ask.player_cell & 0xFFFF >= 0x0100;
    let mut dungeons: BTreeMap<u16, bool> = BTreeMap::new();
    let info = describe_route(
        points,
        circular,
        ask.player_cell,
        |lb| Some(build_graph(lb, &src.dungeon_cells(lb))),
        |lb| {
            if lb == p_lb && in_cell {
                return Some(true);
            }
            Some(
                *dungeons
                    .entry(lb)
                    .or_insert_with(|| is_dungeon_landblock(src, lb)),
            )
        },
    );
    answered(RouteAnswer::Info(info), Vec::new())
}

/// The walk of `/ra dunnav-to` from where the ask stands to `dest` in `goal_cell`
/// (`HandleDunNavToCommand`): the map's cells, its ledges closed, from the character's cell to
/// the goal's own, so another floor works too.
fn nav_to(
    ask: &PatrolAsk,
    map: Option<&DungeonMap>,
    goal_cell: u32,
    dest: (f64, f64, f64),
    by_cell: bool,
) -> NavToAnswer {
    let Some(m) = map else {
        return NavToAnswer::NotOnMap;
    };
    let (graph, geo) = (&m.graph, Some(&m.geometry));
    let mut dest = dest;
    if by_cell {
        let Some(n) = graph.get(&goal_cell) else {
            return NavToAnswer::NotOnMap;
        };
        dest = (n.x, n.y, f64::from(n.z));
    }
    let start = if graph.contains_key(&ask.player_cell) {
        ask.player_cell
    } else {
        nearest_cell(graph, ask.x, ask.y, Some(single(ask.z))).unwrap_or(0)
    };
    let goal = if graph.contains_key(&goal_cell) {
        goal_cell
    } else {
        nearest_cell(graph, dest.0, dest.1, Some(single(dest.2))).unwrap_or(0)
    };
    let hazards = Some(&ask.live_hazards);
    let path = if start != 0 && goal != 0 {
        find_path(start, goal, graph, hazards)
    } else {
        Vec::new()
    };
    if by_cell && goal == start && path.len() <= 1 {
        return NavToAnswer::Already;
    }
    if path.is_empty() {
        return NavToAnswer::NoWalk { start, goal };
    }
    let mut log = PatrolLog::new();
    let route = build_nav_route(
        &path,
        graph,
        dest.0,
        dest.1,
        geo,
        hazards,
        Some((ask.x, ask.y)),
        ask.z,
        dest.2,
        &mut log,
    );
    if route.points.is_empty() {
        return NavToAnswer::NoPoints;
    }
    let cells = route
        .points
        .iter()
        .map(|p| cell_at(graph, geo, p))
        .collect();
    NavToAnswer::Laid {
        route,
        cells,
        start,
        goal,
        path_cells: path.len(),
    }
}

/// The route laid for a target, as a [`LaidRoute`] walked once (the portal step left out).
#[must_use]
pub fn laid_route(b: &DunRouteBuild) -> LaidRoute {
    LaidRoute {
        shape: RouteShape::Once,
        points: b.points.clone(),
    }
}

fn level(a: &PatrolPoint, b: &PatrolPoint) -> f64 {
    (sq(a.x - b.x) + sq(a.y - b.y)).sqrt()
}

fn dist3(ax: f64, ay: f64, az: f64, bx: f64, by: f64, bz: f64) -> f64 {
    (sq(ax - bx) + sq(ay - by) + sq(az - bz)).sqrt()
}

const fn sq(v: f64) -> f64 {
    v * v
}

#[cfg(test)]
#[path = "route_maker_tests.rs"]
mod tests;
