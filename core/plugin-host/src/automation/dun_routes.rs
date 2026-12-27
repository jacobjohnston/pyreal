//! RynthAi's dungeon routes made on demand, ported from `RynthAiPlugin.DunRoutes` and the file half
//! of `DungeonRouteMaker`. `/ra dunroute <name> to <target>` saves a route from where the character
//! stands to the exit, a portal, a spot, a room or the far end. `/ra dunpatrol-save <name>` saves
//! the lap the Dungeon Patrol walks from here as a loop. `/ra dunroute info <name>` describes a
//! saved route and `/ra dunroute where` the dungeon round the character. The travel lays each off
//! the frame ([`pyreal_navigation::dungeon::route_maker`]), and the answer is saved in the routes
//! folder with its doorway points in [`super::dun_sidecar`]. Nothing is loaded or started: the
//! route is a file, run with `/ra nav load`. The Navigation window's Dungeon route button asks for
//! the same lap and puts it in the window. Where the character came into its dungeon is watched
//! here, since the exit is usually by it.

use crate::trace::cat_log;
use pyreal_plugin_api::LogCat;
use std::collections::VecDeque;
use std::path::Path;

use pyreal_automation::Place;
use pyreal_navigation::dungeon::hazards::HazardStore;
use pyreal_navigation::dungeon::options::DungeonPatrolOptions;
use pyreal_navigation::dungeon::options::PatrolCoverage;
use pyreal_navigation::dungeon::order::fixed;
use pyreal_navigation::dungeon::route_maker::DunWhere;
use pyreal_navigation::dungeon::{
    DunBuildRefusal, DunRouteBuild, DunTarget, InfoPoint, PatrolAsk, PatrolOutcome, PatrolPoint,
    RouteAnswer, RouteAsk, RouteExtras, StepKind,
};
use pyreal_plugin_api::Value;
use pyreal_primitives::{CellId, Frame, ObjectId, Position, Quat, Vec3};

use super::dun_patrol::Facts;
use super::route_edit::{step_value, Step};

/// What `/ra dunroute` alone says (`DunRouteUsage`).
pub const DUN_ROUTE_USAGE: &str = "/ra dunroute <name> to exit|far|portal <portal name>|<x> <y> <z>|room <n> [overwrite], /ra dunroute info <name>, or /ra dunroute where.";
/// The targets, under it.
pub const DUN_ROUTE_TARGETS: &str = "  targets: exit (the exit portal), far (the farthest spot on foot), portal <name>, <x> <y> <z> (landblock-local meters), room <n>.";
/// What `/ra dunpatrol-save` alone says (`DunPatrolSaveUsage`).
pub const DUN_PATROL_SAVE_USAGE: &str = "/ra dunpatrol-save <name> [overwrite] saves the patrol /ra dunnav-patrol would walk from here as a looped route.";

/// The longest route name (`NewProfileFiles.MaxNameLength`).
pub const MAX_NAME_LENGTH: usize = 120;

/// The names Windows keeps for itself (`NewProfileFiles.ReservedNames`).
const RESERVED: [&str; 26] = [
    "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM0", "COM1", "COM2", "COM3", "COM4",
    "COM5", "COM6", "COM7", "COM8", "COM9", "LPT0", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6",
    "LPT7", "LPT8", "LPT9",
];

/// A route's name as typed, its quotes and `.nav` taken off (`NewProfileFiles.Tidy`).
#[must_use]
pub fn tidy_name(raw: &str) -> String {
    let mut s = raw.trim().to_owned();
    let b = s.as_bytes();
    if b.len() >= 2 && (b[0] == b'"' || b[0] == b'\'') && b[b.len() - 1] == b[0] {
        s = s[1..s.len() - 1].trim().to_owned();
    }
    let mut s = s.trim_matches('"').trim().to_owned();
    if s.len() > 4 && s.to_ascii_lowercase().ends_with(".nav") {
        s = s[..s.len() - 4].trim_end().to_owned();
    }
    s
}

/// Why `name` (tidied) can't be a file name in the routes folder, `None` when it can
/// (`NewProfileFiles.Validate`).
#[must_use]
pub fn name_problem(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        return Some("no name given".into());
    }
    if name.contains(['/', '\\']) {
        return Some("no folders, just a name".into());
    }
    if name.contains("..") {
        return Some("\"..\" isn't allowed in a name".into());
    }
    if name
        .chars()
        .any(|c| c.is_control() || matches!(c, '"' | '<' | '>' | '|' | ':' | '*' | '?'))
    {
        return Some("a file name can't contain \\ / : * ? \" < > |".into());
    }
    if name.ends_with(['.', ' ']) {
        return Some("a file name can't end with a dot or a space".into());
    }
    if name.chars().count() > MAX_NAME_LENGTH {
        return Some(format!("longer than {MAX_NAME_LENGTH} characters"));
    }
    let stem = stem_of(name);
    reserved_on_windows(name).then(|| format!("\"{stem}\" is a name Windows reserves"))
}

fn stem_of(name: &str) -> &str {
    name.split('.').next().unwrap_or_default().trim_end()
}

/// Whether Windows takes `name`, whatever its extension, for a device rather than a file.
#[must_use]
pub fn reserved_on_windows(name: &str) -> bool {
    RESERVED
        .iter()
        .any(|r| r.eq_ignore_ascii_case(stem_of(name)))
}

/// A route name, tidied and checked (`DunRouteRequest.TryName`).
///
/// # Errors
/// Why it can't be one.
pub fn route_name(raw: &str) -> Result<String, String> {
    let name = tidy_name(raw);
    match name_problem(&name) {
        Some(why) => Err(format!("'{name}' can't be a route name: {why}")),
        None => Ok(name),
    }
}

/// One of the route maker's requests (`DunRouteRequest`), and the window's lap.
#[derive(Debug, Clone, PartialEq)]
pub enum RouteCmd {
    To {
        name: String,
        target: DunTarget,
        overwrite: bool,
    },
    PatrolSave {
        name: String,
        overwrite: bool,
    },
    Info {
        name: String,
    },
    Where,
    /// The Navigation window's Dungeon route: the patrol's lap, into the window.
    Lap,
}

impl RouteCmd {
    /// The label its lines start with.
    const fn label(&self) -> &'static str {
        match self {
            Self::PatrolSave { .. } => "DunPatrol-Save",
            _ => "DunRoute",
        }
    }
}

/// The words after `/ra dunroute`: `<name> to <target> [overwrite]` (`TryParseDunRouteWords`). A
/// name may hold "to" itself, so each "to" is tried from the left and the first split whose name
/// and target both work is taken.
///
/// # Errors
/// The first reason a split failed.
pub fn parse_route_words(raw: &[String]) -> Result<RouteCmd, String> {
    let mut words = raw.to_vec();
    let overwrite = words
        .last()
        .is_some_and(|w| w.eq_ignore_ascii_case("overwrite"));
    if overwrite {
        words.pop();
    }
    let mut first_error = None;
    for i in 1..words.len() {
        if !words[i].eq_ignore_ascii_case("to") {
            continue;
        }
        let name = match route_name(&words[..i].join(" ")) {
            Ok(n) => n,
            Err(e) => {
                first_error.get_or_insert(e);
                continue;
            }
        };
        match DunTarget::parse_words(&words[i + 1..]) {
            Ok(target) => {
                return Ok(RouteCmd::To {
                    name,
                    target,
                    overwrite,
                })
            }
            Err(e) => {
                first_error.get_or_insert(e);
            }
        }
    }
    Err(first_error.unwrap_or_else(|| {
        if words.is_empty() {
            "no name given".into()
        } else {
            "no \"to\": name the route, then where it goes".into()
        }
    }))
}

/// What `/ra dunroute info` says of a name with no file.
fn no_route(name: &str) -> String {
    format!("no route named '{name}' was found. Use /ra nav list to view available routes")
}

/// `/ra dunroute` with what follows it (`HandleDunRouteCommand`).
///
/// # Errors
/// What to tell the player instead.
pub fn read_dun_route(args: &[String]) -> Result<RouteCmd, String> {
    if args.is_empty() {
        return Err(format!("{DUN_ROUTE_USAGE}\n{DUN_ROUTE_TARGETS}"));
    }
    let sub = args[0].to_lowercase();
    if sub == "where" && args.len() == 1 {
        return Ok(RouteCmd::Where);
    }
    if sub == "info" && !args.get(1).is_some_and(|w| w.eq_ignore_ascii_case("to")) {
        if args.len() < 2 {
            return Err("/ra dunroute info <name> describes a route in the routes folder.".into());
        }
        return route_name(&args[1..].join(" "))
            .map(|name| RouteCmd::Info { name })
            .map_err(|e| format!("DunRoute: {e}."));
    }
    parse_route_words(args).map_err(|e| format!("DunRoute: {e}. {DUN_ROUTE_USAGE}"))
}

/// `/ra dunpatrol-save` with what follows it (`HandleDunPatrolSaveCommand`).
///
/// # Errors
/// What to tell the player instead.
pub fn read_dun_patrol_save(args: &[String]) -> Result<RouteCmd, String> {
    let mut words = args.to_vec();
    let overwrite = words
        .last()
        .is_some_and(|w| w.eq_ignore_ascii_case("overwrite"));
    if overwrite {
        words.pop();
    }
    if words.is_empty() {
        return Err(DUN_PATROL_SAVE_USAGE.into());
    }
    route_name(&words.join(" "))
        .map(|name| RouteCmd::PatrolSave { name, overwrite })
        .map_err(|e| format!("DunPatrol-Save: {e}. {DUN_PATROL_SAVE_USAGE}"))
}

/// What `/ra dunroute` says of a name already in the folder (`AlreadyThere`).
#[must_use]
pub fn already_there(name: &str) -> String {
    format!("{name}.nav is already in the routes folder: add overwrite to replace it")
}

/// The lines under an answer (`Under`).
#[must_use]
pub fn under(left_out: &[String], notes: &[String]) -> Vec<String> {
    let mut lines = Vec::new();
    if !left_out.is_empty() {
        lines.push(format!("left out: {}", left_out.join("; ")));
    }
    if !notes.is_empty() {
        lines.push(format!("note: {}", notes.join("; ")));
    }
    lines
}

/// A request sent to the travel, and what its answer needs.
#[derive(Debug, Clone)]
struct Sent {
    id: u64,
    cmd: RouteCmd,
    here: Place,
}

/// The route maker's state: the requests waiting, the one the travel works on, and where the
/// character came into its dungeon (`_dunLastLandblock`, `_dunArrival`).
#[derive(Debug, Default)]
pub struct DunRoutes {
    wanted: VecDeque<RouteCmd>,
    sent: Option<Sent>,
    last_lb: u16,
    /// The dungeon, and the cell and landblock-local place the character landed in.
    arrival: Option<(u16, u32, f64, f64, f64)>,
}

impl DunRoutes {
    /// A request, run once the travel is free.
    pub fn want(&mut self, cmd: RouteCmd) {
        self.wanted.push_back(cmd);
    }

    /// Whether the travel's answer `id` is the route maker's.
    #[must_use]
    pub fn owns(&self, id: u64) -> bool {
        self.sent.as_ref().is_some_and(|s| s.id == id)
    }

    /// Whether the window's lap is waited for.
    #[must_use]
    pub fn lap_waited(&self) -> bool {
        self.wanted.contains(&RouteCmd::Lap)
            || self.sent.as_ref().is_some_and(|s| s.cmd == RouteCmd::Lap)
    }

    /// The window's lap given up (the character left the dungeon).
    pub fn forget_lap(&mut self) {
        self.wanted.retain(|c| *c != RouteCmd::Lap);
        if self.sent.as_ref().is_some_and(|s| s.cmd == RouteCmd::Lap) {
            self.sent = None;
        }
    }

    /// Where the character lands in a new landblock out of portal space is where it came in;
    /// where it is first seen (a login) is not (`TickDunArrival`). The line for the log, if any.
    pub fn see_arrival(&mut self, here: Option<Place>, portaling: bool) -> Option<String> {
        let here = here.filter(|_| !portaling)?;
        let lb = u16::try_from(here.cell >> 16).unwrap_or(0);
        if lb == 0 || lb == self.last_lb {
            return None;
        }
        let first = self.last_lb == 0;
        self.last_lb = lb;
        self.arrival = None;
        if first || here.cell & 0xFFFF < 0x0100 {
            return None;
        }
        let (x, y, z) = (f64::from(here.x), f64::from(here.y), f64::from(here.z));
        self.arrival = Some((lb, here.cell, x, y, z));
        Some(format!(
            "DunRoute: came into dungeon {lb:04X} at cell {:08X} ({}, {}, {})",
            here.cell,
            fixed(x, 1),
            fixed(y, 1),
            fixed(z, 1)
        ))
    }

    /// Where the character came into dungeon `lb`, if it was seen.
    #[must_use]
    pub fn arrival_in(&self, lb: u16) -> Option<(u32, f64, f64, f64)> {
        self.arrival
            .filter(|a| a.0 == lb)
            .map(|(_, c, x, y, z)| (c, x, y, z))
    }
}

/// A place of the landblock of `cell`, in its space, as a position.
#[must_use]
pub fn position_at(cell: u32, x: f64, y: f64, z: f64) -> Position {
    #[allow(clippy::cast_possible_truncation)]
    Position::new(
        CellId(cell),
        Frame::new(Vec3::new(x as f32, y as f32, z as f32), Quat::IDENTITY),
    )
}

/// The route file's value of walked points `pts` of the landblock of `cell`, a doorway marked
/// (`NavPoint.Doorway`, which the file can't hold and the sidecar keeps).
fn walk_values(pts: &[PatrolPoint], cell: u32) -> Vec<Value> {
    pts.iter()
        .map(|p| {
            let v = step_value(&Step::Point, &position_at(cell, p.x, p.y, p.z));
            if p.doorway {
                v.with("doorway", true)
            } else {
                v
            }
        })
        .collect()
}

/// A route to a target as the route file's value: once, the walk then the portal step.
#[must_use]
pub fn route_value(b: &DunRouteBuild) -> Value {
    let mut points = walk_values(&b.points, b.start_cell);
    if let Some(s) = &b.portal_step {
        let (ax, ay, az) = s.at;
        let (px, py, pz) = s.portal;
        points.push(
            step_value(
                &Step::Portal {
                    name: s.name.clone(),
                    class: s.class,
                    exit: position_at(b.start_cell, px, py, pz),
                },
                &position_at(b.start_cell, ax, ay, az),
            )
            .with("tie", true),
        );
    }
    Value::map()
        .with("kind", "once")
        .with("points", Value::List(points))
}

/// A lap as the route file's value: circular.
#[must_use]
pub fn lap_value(lap: &[PatrolPoint], cell: u32) -> Value {
    Value::map()
        .with("kind", "circular")
        .with("points", Value::List(walk_values(lap, cell)))
}

/// The indexes of the doorway points of a route value (`DoorwayPoints`).
#[must_use]
pub fn doorways_of(route: &Value) -> Vec<usize> {
    route
        .get("points")
        .as_list()
        .unwrap_or_default()
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            matches!(p.get("kind").as_str(), Some("point" | "checkpoint"))
                && p.get("doorway").as_bool() == Some(true)
        })
        .map(|(i, _)| i)
        .collect()
}

/// Writes `route` to `dir`/`name`.nav, an existing file only with `overwrite`, then records its
/// doorway points in the sidecar (`TrySave`). It answers whether it replaced a file. A sidecar
/// problem goes to `notes`, as the route is saved either way.
///
/// # Errors
/// The file is there and may not be replaced, or could not be written.
pub fn save_route(
    dir: &Path,
    name: &str,
    route: &Value,
    overwrite: bool,
    landblock: u16,
    notes: &mut Vec<String>,
) -> Result<bool, String> {
    let name = route_name(name)?;
    let file = format!("{name}.nav");
    let path = dir.join(&file);
    let overwrote = pyreal_client_runtime::platform::files::exists(&path);
    if overwrote && !overwrite {
        return Err(already_there(&name));
    }
    let text = super::files::nav::write(route)?;
    super::files::layout::write_file(&path, text.as_bytes())
        .map_err(|why| format!("{name}.nav was not saved: {why}"))?;
    let points = route.get("points").as_list().map_or(0, <[Value]>::len);
    match super::dun_sidecar::record(dir, &file, text.as_bytes(), landblock, points, doorways_of(route)) {
        Ok(None) => {}
        Ok(Some(p)) => notes.push(p),
        Err(p) => notes.push(format!(
            "its doorway points couldn't be recorded ({p}): from the file it runs with the ordinary point reach"
        )),
    }
    Ok(overwrote)
}

/// A route file's points for `info`, in metres from the world's corner, whether it is circular,
/// and the note for a follow route.
#[must_use]
pub fn info_points(route: &Value) -> (Vec<InfoPoint>, bool, Option<String>) {
    use crate::places::{ORIGIN, UNIT};
    let kind = route.get("kind").as_str().unwrap_or_default();
    let note = (kind == "follow").then(|| {
        format!(
            "a Follow route: it follows '{}' and has no points",
            route.get("target").as_str().unwrap_or_default()
        )
    });
    let points = route
        .get("points")
        .as_list()
        .unwrap_or_default()
        .iter()
        .map(|p| {
            let at = p.get("position");
            InfoPoint {
                kind: match p.get("kind").as_str().unwrap_or_default() {
                    "point" => StepKind::Point,
                    "checkpoint" => StepKind::Checkpoint,
                    "portal" => StepKind::Portal,
                    "recall" => StepKind::Recall,
                    "pause" => StepKind::Pause,
                    "chat" => StepKind::Chat,
                    "jump" => StepKind::Jump,
                    "use_npc" => StepKind::Npc,
                    "vendor" => StepKind::Vendor,
                    _ => StepKind::Other,
                },
                x: (at.get("ew").as_f64().unwrap_or(0.0) + ORIGIN) * UNIT,
                y: (at.get("ns").as_f64().unwrap_or(0.0) + ORIGIN) * UNIT,
                z: at.get("z").as_f64().unwrap_or(0.0),
            }
        })
        .collect();
    (points, kind == "circular", note)
}

/// The kind of a route file's value, as `info` names it (`TypeName`).
fn type_name(route: &Value) -> String {
    route.get("kind").as_str().unwrap_or("unknown").to_owned()
}

/// The lines of a saved route described (`RunDunInfo`).
#[must_use]
pub fn info_lines(
    name: &str,
    kind: &str,
    info: &pyreal_navigation::dungeon::DunRouteInfo,
) -> Vec<String> {
    let place = match info.landblock {
        Some(rl) => format!(
            "landblock {rl:04X}{}",
            match info.dungeon {
                Some(true) => " (a dungeon)",
                Some(false) => " (not a dungeon)",
                None => "",
            }
        ),
        None => "no points".to_owned(),
    };
    let mine = match info.for_this_dungeon {
        "yes" => "made for this dungeon: yes".to_owned(),
        "partly" => format!(
            "made for this dungeon: partly ({} of {} points are in it)",
            info.points_here, info.waypoints
        ),
        "no" => "made for this dungeon: no".to_owned(),
        _ => "made for this dungeon: can't tell (you aren't in one)".to_owned(),
    };
    let cells = info.cells.map_or(String::new(), |c| {
        format!(
            ", {c} cells{}",
            if info.start_cell == 0 {
                String::new()
            } else {
                format!(" ({:08X} to {:08X})", info.start_cell, info.end_cell)
            }
        )
    });
    let mut lines = vec![format!(
        "DunRoute: {name}.nav: {kind}, {} points ({} walked), {} m, {place}{cells}; {mine}",
        info.points,
        info.waypoints,
        fixed(info.meters, 0)
    )];
    let steps: Vec<String> = INFO_ORDER
        .iter()
        .filter_map(|k| {
            info.steps
                .get(k)
                .filter(|n| **n > 0)
                .map(|n| format!("{k} {n}"))
        })
        .collect();
    if !steps.is_empty() {
        lines.push(format!("  steps: {}", steps.join(", ")));
    }
    if info.landblocks.len() > 1 {
        let lbs: Vec<String> = info.landblocks.iter().map(|l| format!("{l:04X}")).collect();
        lines.push(format!(
            "  its points fall in landblocks {}",
            lbs.join(", ")
        ));
    }
    if !info.notes.is_empty() {
        lines.push(format!("  note: {}", info.notes.join("; ")));
    }
    lines
}

/// The order `info` lists the steps in, RynthAi's.
const INFO_ORDER: [&str; 8] = [
    "portal",
    "recall",
    "pause",
    "chat",
    "jump",
    "npc",
    "vendor",
    "checkpoint",
];

/// The lines of `where` (`RunDunWhere`), the character at `here`.
#[must_use]
pub fn where_lines(here: &Place, w: &DunWhere) -> Vec<String> {
    let lb = here.cell >> 16;
    let mut detail = format!(
        "DunRoute: in dungeon {lb:04X}, cell {:08X} at ({}, {}, {}) (landblock-local); {} cells, {} walkable from here",
        here.cell,
        fixed(f64::from(here.x), 1),
        fixed(f64::from(here.y), 1),
        fixed(f64::from(here.z), 1),
        w.cells,
        w.reachable
    );
    match w.rooms {
        Some(n) => detail.push_str(&format!(
            "; {n} rooms, you're in room {}",
            w.room.map_or_else(|| "-1".to_owned(), |r| r.to_string())
        )),
        None => detail.push_str("; the dungeon map isn't loaded yet (no rooms)"),
    }
    if let Some(e) = w.explored {
        detail.push_str(&format!("; {}% explored", fixed(e * 100.0, 0)));
    }
    if w.hazards > 0 {
        detail.push_str(&format!("; {} lava/acid cell(s) known", w.hazards));
    }
    let mut lines = vec![detail];
    if w.portals.is_empty() {
        lines.push(
            "  portals: none known here yet (the client only knows the ones it has been sent)"
                .into(),
        );
    }
    for p in w.portals.iter().take(10) {
        lines.push(format!(
            "  portal '{}': {} m{}{}{}",
            p.portal.name,
            fixed(p.meters, 0),
            p.walk_meters.map_or_else(
                || " (no walkable way)".to_owned(),
                |m| format!(" ({} m on foot)", fixed(m, 0))
            ),
            p.exit
                .as_ref()
                .map_or(String::new(), |e| format!("; exit: {e}")),
            p.destination
                .as_ref()
                .map_or(String::new(), |d| format!("; goes to {d}")),
        ));
    }
    if w.portals.len() > 10 {
        lines.push(format!("  ... and {} more", w.portals.len() - 10));
    }
    lines.push(match w.arrival {
        Some((cell, x, y, z)) => format!(
            "  you came in at cell {cell:08X} ({}, {}, {})",
            fixed(x, 1),
            fixed(y, 1),
            fixed(z, 1)
        ),
        None => {
            "  Pyreal didn't see you come in (it was started after): the exit is picked by its name"
                .into()
        }
    });
    lines
}

/// What the patrol's lap leaves out, and why (`RunDunPatrolSave`'s lines).
#[must_use]
pub fn lap_left_out(
    b: &pyreal_navigation::dungeon::DunPatrolBuild,
    cells: usize,
    reachable: usize,
    covered: usize,
) -> Vec<String> {
    let mut left = Vec::new();
    if reachable < cells {
        left.push(format!(
            "{} of {cells} cells can't be walked to from here (behind drops or lava/acid, or not joined)",
            cells - reachable
        ));
    }
    if covered < reachable {
        left.push(format!(
            "{} reachable cells left out by the coverage ({}{}; Settings > Dungeon Patrol)",
            reachable - covered,
            DungeonPatrolOptions::coverage_name(b.options.coverage),
            if b.options.coverage == PatrolCoverage::Everything {
                String::new()
            } else {
                format!(
                    ", dead ends of up to {} cells",
                    b.options.max_dead_end_cells
                )
            }
        ));
    }
    let hz = pyreal_navigation::dungeon::route_maker::hazards_here(b.hazards.as_ref(), b.landblock);
    if hz > 0 {
        left.push(format!(
            "{hz} lava/acid cell{} kept out of",
            if hz == 1 { "" } else { "s" }
        ));
    }
    for a in b.portal_report.iter().flatten() {
        if a.closed.len() + a.cut_cells.len() > 0 {
            left.push(format!(
                "beyond portal '{}': {} opening(s) closed{} (a portal fires at a touch)",
                a.portal.name,
                a.closed.len(),
                if a.cut_cells.is_empty() {
                    String::new()
                } else {
                    format!(", {} cell(s) cut off", a.cut_cells.len())
                }
            ));
        }
    }
    let in_lap: std::collections::BTreeSet<u32> = b.lap.iter().map(|p| p.id).collect();
    let lead = b
        .route
        .points
        .iter()
        .filter(|p| !in_lap.contains(&p.id))
        .count();
    if lead > 0 || b.evacuated || b.walk_out.is_some() {
        left.push(format!(
            "the walk from where you stand onto the lap ({} point(s): {}) isn't saved: only needed from here",
            lead.max(1),
            if b.evacuated {
                "out of lava/acid"
            } else if b.walk_out.is_some() {
                "out of a portal's reach"
            } else {
                "round a portal"
            }
        ));
    }
    left
}

/// The notes every answer carries of what isn't known yet (`AddKnownNotes`).
fn known_notes(portals: usize, notes: &mut Vec<String>) {
    notes.push(if portals == 0 {
        "no portal is known here yet (the client only knows the ones it has been sent)".to_owned()
    } else {
        format!(
            "{portals} portal{} known here (the client only knows the ones it has been sent)",
            if portals == 1 { "" } else { "s" }
        )
    });
}

/// The walked length of a lap, the closing leg counted (`RouteYards`).
fn lap_meters(lap: &[PatrolPoint]) -> f64 {
    pyreal_navigation::dungeon::route_maker::route_meters(lap, true)
}

/// A refusal of the travel's, without the tags the shared build lines start with
/// (`DunRouteOutcome.Bare`).
#[must_use]
pub fn bare(s: &str) -> String {
    let mut s = s.trim();
    for tag in ["[RynthAi] ", "DunNav-Patrol: ", "DunRoute: "] {
        s = s.strip_prefix(tag).unwrap_or(s);
    }
    s.to_owned()
}

impl super::Native {
    /// `/ra dunroute` and `/ra dunpatrol-save`: the request queued, or why not.
    ///
    /// # Errors
    /// What to tell the player instead.
    pub fn dun_route_word(&mut self, patrol_save: bool, args: &[String]) -> Result<String, String> {
        let cmd = if patrol_save {
            read_dun_patrol_save(args)?
        } else {
            read_dun_route(args)?
        };
        self.dun_routes.want(cmd);
        Ok(String::new())
    }

    /// Say `lines` in chat and the log.
    fn dun_say(&mut self, lines: Vec<String>) {
        for line in lines {
            cat_log!(info, "automation", LogCat::Navigation, "{line}");
            self.world.told.push(line);
        }
    }

    /// The route maker's frame: where the character came in, then the next request sent.
    pub(super) fn dun_routes_step(
        &mut self,
        frame: &pyreal_client_runtime::frame_hook::HookFrame<'_>,
        f: &Facts<'_>,
        store: &dyn HazardStore,
        nav: &mut crate::nav::Nav,
    ) -> Vec<super::dun_patrol::Do> {
        let mut out = Vec::new();
        if let Some(line) = self.dun_routes.see_arrival(f.here, f.portaling) {
            cat_log!(info, "automation", LogCat::Navigation, "{line}");
        }
        if self.dun_routes.lap_waited() && !f.here.is_some_and(|h| h.indoors()) {
            self.dun_routes.forget_lap();
            self.nav_lap_said("Left the dungeon before its patrol was laid.");
        }
        if self.dun_routes.sent.is_some() {
            return out;
        }
        let Some(cmd) = self.dun_routes.wanted.pop_front() else {
            return out;
        };
        let label = cmd.label();
        let fail = |why: String| vec![format!("{label}: {why}")];
        let dir = self
            .files
            .as_ref()
            .map(super::files::layout::Files::routes_dir);
        // Info reads a file and needs no dungeon.
        if let RouteCmd::Info { name } = &cmd {
            let Some(dir) = dir else {
                self.dun_say(fail(
                    "cannot load routes without a RynthSuite folder".into(),
                ));
                return out;
            };
            let file = format!("{name}.nav");
            let text = match pyreal_client_runtime::platform::files::read(&dir.join(&file)) {
                Ok(b) => super::loot_edit::decode(&b).0,
                Err(_) => {
                    self.dun_say(fail(no_route(name)));
                    return out;
                }
            };
            let route = match crate::navfile::parse(&text) {
                Ok(v) => v,
                Err(e) => {
                    self.dun_say(fail(format!("{file}: {e}")));
                    return out;
                }
            };
            let (points, circular, _) = info_points(&route);
            let here = f.here.unwrap_or(Place {
                cell: 0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
            });
            let mut ask = PatrolAsk::new(
                here.cell,
                f64::from(here.x),
                f64::from(here.y),
                f64::from(here.z),
            );
            ask.route = Some(RouteAsk::Info { points, circular });
            let id = nav.ask_patrol(ask);
            self.dun_routes.sent = Some(Sent { id, cmd, here });
            return out;
        }
        if f.portaling {
            if cmd == RouteCmd::Lap {
                self.dun_routes.wanted.push_front(cmd);
            } else {
                self.dun_say(fail(
                    "you're in portal space (try again in a moment)".into(),
                ));
            }
            return out;
        }
        let Some(here) = f.here else {
            self.dun_say(fail(
                "Cannot get player position (try again in a moment)".into(),
            ));
            return out;
        };
        if here.cell & 0xFFFF < 0x0100 {
            let line = match &cmd {
                RouteCmd::Where => format!(
                    "DunRoute: not in a dungeon: landblock {:04X}, cell {:08X} at ({}, {}, {})",
                    here.cell >> 16,
                    here.cell,
                    fixed(f64::from(here.x), 1),
                    fixed(f64::from(here.y), 1),
                    fixed(f64::from(here.z), 1)
                ),
                _ => format!("{label}: {}", bare(super::dun_patrol::NOT_IN_DUNGEON)),
            };
            if cmd == RouteCmd::Lap {
                self.nav_lap_said("Go into a dungeon to make a route of its patrol.");
            } else {
                self.dun_say(vec![line]);
            }
            return out;
        }
        if let RouteCmd::To {
            name,
            overwrite: false,
            ..
        }
        | RouteCmd::PatrolSave {
            name,
            overwrite: false,
        } = &cmd
        {
            let Some(dir) = &dir else {
                self.dun_say(fail(
                    "cannot save routes without a RynthSuite folder".into(),
                ));
                return out;
            };
            if pyreal_client_runtime::platform::files::exists(&dir.join(format!("{name}.nav"))) {
                self.dun_say(fail(already_there(name)));
                return out;
            }
        }
        let mut ask = self.dun_patrol.base_ask(here, f, store, &mut out);
        let lb = u16::try_from(here.cell >> 16).unwrap_or(0);
        let extras = RouteExtras {
            destinations: ask
                .portals
                .iter()
                .filter_map(|p| {
                    crate::reads::string(frame.world, ObjectId(p.id), 38).map(|d| (p.id, d))
                })
                .collect(),
            arrival: self.dun_routes.arrival_in(lb),
            explored: None,
        };
        ask.route = Some(match &cmd {
            RouteCmd::To { target, .. } => RouteAsk::To {
                target: target.clone(),
                extras,
            },
            RouteCmd::Where => RouteAsk::Where { extras },
            _ => RouteAsk::PatrolSave,
        });
        let id = nav.ask_patrol(ask);
        self.dun_routes.sent = Some(Sent { id, cmd, here });
        out
    }

    /// The travel answered the route maker's request `id`: saved, said, or put in the window.
    pub(super) fn dun_routes_answered(&mut self, id: u64, outcome: &PatrolOutcome) {
        let Some(sent) = self.dun_routes.sent.take().filter(|s| s.id == id) else {
            return;
        };
        for line in &outcome.log {
            cat_log!(info, "automation", LogCat::Navigation, "{line}");
        }
        let label = sent.cmd.label();
        let refusal = || match &outcome.result {
            Err((why, line)) => format!(
                "{label}: {}{}",
                bare(line),
                if *why == DunBuildRefusal::NotReady {
                    " (try again in a moment)"
                } else {
                    ""
                }
            ),
            Ok(_) => format!("{label}: no answer"),
        };
        let dir = self
            .files
            .as_ref()
            .map(super::files::layout::Files::routes_dir);
        let lines = match (&sent.cmd, outcome.route.as_deref()) {
            (RouteCmd::Info { name }, Some(RouteAnswer::Info(info))) => {
                let kind = dir
                    .as_ref()
                    .and_then(|d| {
                        pyreal_client_runtime::platform::files::read(&d.join(format!("{name}.nav")))
                            .ok()
                    })
                    .and_then(|b| crate::navfile::parse(&super::loot_edit::decode(&b).0).ok());
                let mut info = info.clone();
                if let Some(note) = kind.as_ref().and_then(|v| info_points(v).2) {
                    info.notes.insert(0, note);
                }
                info_lines(
                    name,
                    &kind
                        .as_ref()
                        .map_or_else(|| "unknown".to_owned(), type_name),
                    &info,
                )
            }
            (RouteCmd::Where, Some(RouteAnswer::Where(w))) => where_lines(&sent.here, w),
            (
                RouteCmd::To {
                    name,
                    target,
                    overwrite,
                },
                Some(RouteAnswer::Route(r)),
            ) => match (r, &dir) {
                (Err(why), _) => vec![format!("DunRoute: {why}")],
                (Ok(_), None) => {
                    vec!["DunRoute cannot save routes. RynthSuite folder missing.".to_owned()]
                }
                (Ok(b), Some(dir)) => {
                    let value = route_value(b);
                    let mut notes = b.notes.clone();
                    let lb = u16::try_from(b.start_cell >> 16).unwrap_or(0);
                    match save_route(dir, name, &value, *overwrite, lb, &mut notes) {
                        Err(why) => vec![format!("DunRoute: {why}")],
                        Ok(overwrote) => {
                            let n = value.get("points").as_list().map_or(0, <[Value]>::len);
                            cat_log!(info, "automation", LogCat::Navigation, "DunRoute: {name}.nav: {n} points, {} m, cells {:08X} -> {:08X} ({} on the path), {} = {}",
                                fixed(b.meters, 0), b.start_cell, b.goal_cell, b.path_cells, target.words(), b.target_text);
                            let mut lines = vec![format!(
                                "DunRoute: {} {name}.nav: {n} points, {} m from cell {:08X} to {}. Run it: /ra nav load {name}",
                                if overwrote { "replaced" } else { "saved" },
                                fixed(b.meters, 0),
                                sent.here.cell,
                                b.target_text
                            )];
                            lines.extend(
                                under(&b.left_out, &notes)
                                    .into_iter()
                                    .map(|l| format!("  {l}")),
                            );
                            lines
                        }
                    }
                }
            },
            (
                RouteCmd::PatrolSave { name, overwrite },
                Some(RouteAnswer::PatrolSave {
                    cells,
                    reachable,
                    covered,
                }),
            ) => match (&outcome.result, &dir) {
                (Ok(b), _) if b.lap.is_empty() => {
                    vec!["DunPatrol-Save: no walkable patrol from here".to_owned()]
                }
                (Ok(_), None) => {
                    vec!["DunPatrol-Save cannot save routes. RynthSuite folder missing.".to_owned()]
                }
                (Ok(b), Some(dir)) => {
                    let value = lap_value(&b.lap, b.start_cell);
                    let mut notes = Vec::new();
                    match save_route(dir, name, &value, *overwrite, b.landblock, &mut notes) {
                        Err(why) => vec![format!("DunPatrol-Save: {why}")],
                        Ok(overwrote) => {
                            let left = lap_left_out(b, *cells, *reachable, *covered);
                            if !b.mapped {
                                notes.push("the dungeon map isn't loaded yet, so the patrol's points are in the middle of each cell. Save it again in a moment to line them up on doorways".into());
                            }
                            known_notes(b.portals.len(), &mut notes);
                            let m = fixed(lap_meters(&b.lap), 0);
                            cat_log!(info, "automation", LogCat::Navigation, "DunPatrol-Save: {name}.nav: {} points, {m} m a lap, from {:08X}; {}",
                                b.lap.len(), b.start_cell, b.options.describe());
                            let mut lines = vec![format!(
                                "DunPatrol-Save: {} {name}.nav: the looped patrol dunnav-patrol walks from here, {} points, {m} m a lap ({}). Run it: /ra nav load {name}",
                                if overwrote { "replaced" } else { "saved" },
                                b.lap.len(),
                                b.options.describe()
                            )];
                            lines
                                .extend(under(&left, &notes).into_iter().map(|l| format!("  {l}")));
                            lines
                        }
                    }
                }
                (Err(_), _) => vec![refusal()],
            },
            (RouteCmd::Lap, _) => {
                match &outcome.result {
                    Ok(b) if !b.lap.is_empty() => self.nav_lap_laid(&b.lap, b.start_cell),
                    Ok(_) => self.nav_lap_said("There is no walkable patrol from here."),
                    Err((_, line)) => {
                        let why = bare(line);
                        self.nav_lap_said(&why);
                    }
                }
                Vec::new()
            }
            _ => vec![refusal()],
        };
        self.dun_say(lines);
    }

    /// The window's Dungeon route button: the patrol's lap asked for.
    pub(super) fn nav_lap_wanted(&mut self) {
        if !self.dun_routes.lap_waited() {
            self.dun_routes.want(RouteCmd::Lap);
        }
    }

    /// The patrol's lap from here put in the window as a loop, its doorways marked.
    fn nav_lap_laid(&mut self, lap: &[PatrolPoint], cell: u32) {
        let places: Vec<(Position, bool)> = lap
            .iter()
            .map(|p| (position_at(cell, p.x, p.y, p.z), p.doorway))
            .collect();
        // RynthAi's Nav panel makes a new route that is not saved, so the file that was open is
        // not changed.
        self.route_edit
            .new_route_of_doorways(&places, super::route_edit::End::Loop);
        self.route_edit.said = Some(format!(
            "Made a route of this dungeon's patrol: {} points (unsaved).",
            places.len()
        ));
        self.nav_lap_landblock = u16::try_from(cell >> 16).ok();
    }

    /// A line in the window about its lap.
    fn nav_lap_said(&mut self, line: &str) {
        self.route_edit.said = Some(line.to_owned());
    }

    /// The window's route saved as `file` in `dir`: when it holds the patrol's doorway points,
    /// they are recorded in the sidecar as the route maker's own.
    pub(super) fn nav_saved(&mut self, dir: &Path, file: &str) {
        let route = self.route_edit.value();
        let doorways = doorways_of(route);
        let Some(lb) = self.nav_lap_landblock.filter(|_| !doorways.is_empty()) else {
            return;
        };
        let Ok(bytes) = pyreal_client_runtime::platform::files::read(&dir.join(file)) else {
            return;
        };
        let points = route.get("points").as_list().map_or(0, <[Value]>::len);
        if let Err(why) = super::dun_sidecar::record(dir, file, &bytes, lb, points, doorways) {
            self.route_edit.said = Some(format!(
                "Saved, but its doorway points couldn't be recorded ({why})."
            ));
        }
    }
}

#[cfg(test)]
#[path = "dun_routes_tests.rs"]
mod tests;
