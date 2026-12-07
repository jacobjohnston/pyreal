//! Hunting a route, an area or a dungeon's rooms in the client: its settings, the routes in
//! RynthSuite's `Nav` folder, the rooms the travel finds, and the route recorder.
//!
//! The character's `[hunt]` table holds what the Auto-Combat tab's Where to Hunt section sets: the
//! route's file name in `Nav/`, the area's middle and radius, how long a dungeon's room waits
//! to be visited again, how a dungeon's rooms are covered (`coverage`: `patrol`, `sweep` or
//! `explore`), which monster a hunt outdoors walks to (`pick`: `nearest`, `pack` or
//! `experience`), how far it goes for one (`range`, metres), whether it roams with none in
//! range (`roam`), and whether it starts at login (`on_login`, RynthAi's Hunt On Login). A
//! `radius` of 0 is RynthAi's Hunt Radius "anywhere".

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use pyreal_automation::{
    Area, Coverage, HuntPick, HuntSettings, Place, RoomSpot, Rooms, Route, RouteKind, Waypoint,
};
use pyreal_plugin_api::Value;

/// The settings' file name, whose table the character's settings keep them in.
pub const FILE: &str = "hunt.toml";

/// The radii the Auto-Combat tab's stepper offers, metres (any other to [`RADIUS_MOST`] is
/// typed); 0 is anywhere.
pub const RADII: [u32; 12] = [0, 30, 45, 60, 80, 100, 150, 200, 300, 500, 1000, 2000];

/// The most an area's radius can be, metres; 0 is anywhere (RynthAi's Hunt Radius).
pub const RADIUS_MOST: u32 = 2000;

/// The least and most the Hunt Range can be, metres (RynthAi's slider).
pub const RANGE: (u32, u32) = (10, 2000);

/// The waits before a room is visited again, minutes.
pub const REVISITS: [u32; 6] = [2, 5, 10, 15, 20, 30];

/// The least and most a nav reach can be, metres.
pub const NAV_REACH: (f32, f32) = (0.5, 20.0);

/// How long a dungeon's room waits to be visited again.
pub const REVISIT: Duration = Duration::from_secs(10 * 60);

/// The Hunt Range a hunt starts with, metres.
pub const HUNT_RANGE: u32 = 175;

/// Where to Hunt's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct WhereToHunt {
    /// The route's file name in the server's `Nav/` folder.
    pub route: Option<String>,
    /// The area's middle; where the character stands when Hunting an area goes on, with none.
    pub centre: Option<Place>,
    /// How far from the middle it may roam, metres; 0 for anywhere.
    pub radius: u32,
    /// How far it goes for its next monster, metres.
    pub range: u32,
    /// With no monster in range it roams the area; off, it waits where it is.
    pub roam: bool,
    pub coverage: Coverage,
    pub pick: HuntPick,
    /// How near a route's point or a room's middle is reached, metres.
    pub arrive: f32,
    /// Hunting an area, with Auto-Combat, is turned on at login (RynthAi's Hunt On Login).
    pub on_login: bool,
}

impl Default for WhereToHunt {
    fn default() -> Self {
        Self {
            route: None,
            centre: None,
            radius: 60,
            range: HUNT_RANGE,
            roam: true,
            coverage: Coverage::Patrol,
            pick: HuntPick::Nearest,
            arrive: HuntSettings::default().arrive,
            on_login: false,
        }
    }
}

impl WhereToHunt {
    /// The area as the engine takes it.
    #[must_use]
    pub fn area(&self) -> Area {
        Area {
            centre: self.centre,
            radius: f32::from(u16::try_from(self.radius.min(RADIUS_MOST)).unwrap_or(0)),
        }
    }

    /// The hunt's settings; a room waits [`REVISIT`] to be visited again.
    #[must_use]
    pub fn settings(&self) -> HuntSettings {
        HuntSettings {
            revisit: REVISIT,
            coverage: self.coverage,
            pick: self.pick,
            arrive: self.arrive,
            range: f32::from(u16::try_from(self.range.clamp(RANGE.0, RANGE.1)).unwrap_or(175)),
            roam: self.roam,
            ..HuntSettings::default()
        }
    }
}

/// `hunt.toml` read; what was wrong with it, if anything.
#[must_use]
pub fn where_to_hunt(text: &str) -> (WhereToHunt, Option<String>) {
    let mut w = WhereToHunt::default();
    let doc: toml::Table = match text.parse() {
        Ok(d) => d,
        Err(e) => return (w, Some(format!("{FILE} could not be read: {e}"))),
    };
    w.route = doc
        .get("route")
        .and_then(toml::Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if let Some(r) = doc.get("radius").and_then(toml::Value::as_integer) {
        w.radius = u32::try_from(r.clamp(0, i64::from(RADIUS_MOST))).unwrap_or(60);
    }
    if let Some(r) = doc.get("range").and_then(toml::Value::as_integer) {
        let (lo, hi) = (i64::from(RANGE.0), i64::from(RANGE.1));
        w.range = u32::try_from(r.clamp(lo, hi)).unwrap_or(HUNT_RANGE);
    }
    if let Some(r) = doc.get("roam").and_then(toml::Value::as_bool) {
        w.roam = r;
    }
    if let Some(on) = doc.get("on_login").and_then(toml::Value::as_bool) {
        w.on_login = on;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    if let Some(m) = doc
        .get("arrive")
        .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
        .filter(|m| m.is_finite())
    {
        w.arrive = (m as f32).clamp(NAV_REACH.0, NAV_REACH.1);
    }
    let mut why = None;
    if let Some(c) = doc.get("coverage").and_then(toml::Value::as_str) {
        match Coverage::from_word(c) {
            Some(c) => w.coverage = c,
            None => why = Some(format!("{FILE}: coverage is patrol, sweep or explore.")),
        }
    }
    if let Some(p) = doc.get("pick").and_then(toml::Value::as_str) {
        match HuntPick::from_word(p) {
            Some(p) => w.pick = p,
            None => why = Some(format!("{FILE}: pick is nearest, pack or experience.")),
        }
    }
    if let Some(c) = doc.get("centre").and_then(toml::Value::as_table) {
        // A metre's place in a landblock fits a float.
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let f = |k: &str| {
            c.get(k).and_then(|v| {
                v.as_float()
                    .or_else(|| v.as_integer().map(|i| i as f64))
                    .map(|x| x as f32)
            })
        };
        let cell = c
            .get("cell")
            .and_then(toml::Value::as_integer)
            .and_then(|v| u32::try_from(v).ok());
        match (cell, f("x"), f("y"), f("z")) {
            (Some(cell), Some(x), Some(y), Some(z)) => {
                w.centre = Some(Place { cell, x, y, z });
            }
            _ => why = Some(format!("{FILE}: the centre needs a cell, x, y and z.")),
        }
    }
    (w, why)
}

/// `hunt.toml` as written.
#[must_use]
pub fn where_to_hunt_toml(w: &WhereToHunt) -> String {
    let mut doc = toml::Table::new();
    if let Some(r) = &w.route {
        doc.insert("route".into(), r.as_str().into());
    }
    doc.insert("radius".into(), i64::from(w.radius).into());
    if w.range != HUNT_RANGE {
        doc.insert("range".into(), i64::from(w.range).into());
    }
    if !w.roam {
        doc.insert("roam".into(), false.into());
    }
    if w.on_login {
        doc.insert("on_login".into(), true.into());
    }
    if (w.arrive - WhereToHunt::default().arrive).abs() > f32::EPSILON {
        let metres = (f64::from(w.arrive) * 100.0).round() / 100.0;
        doc.insert("arrive".into(), metres.into());
    }
    if w.coverage != Coverage::Patrol {
        doc.insert("coverage".into(), w.coverage.word().into());
    }
    if w.pick != HuntPick::Nearest {
        doc.insert("pick".into(), w.pick.word().into());
    }
    if let Some(c) = w.centre {
        let mut t = toml::Table::new();
        t.insert("cell".into(), i64::from(c.cell).into());
        t.insert("x".into(), f64::from(c.x).into());
        t.insert("y".into(), f64::from(c.y).into());
        t.insert("z".into(), f64::from(c.z).into());
        doc.insert("centre".into(), t.into());
    }
    doc.to_string()
}

/// A place a route file names, as the engine takes it.
fn place_of(v: &Value) -> Option<Place> {
    let p = crate::places::from_value(v).ok()?;
    Some(super::inventory::place_of(&p))
}

/// A route value, as [`crate::navfile::parse`] reads one, as the engine's route named `name`.
///
/// # Errors
/// A follow route, which has no points to walk, or one with no point at all.
pub fn route_of(v: &Value, name: &str) -> Result<Route, String> {
    let kind = match v.get("kind").as_str() {
        Some("circular") => RouteKind::Circular,
        Some("linear") => RouteKind::Linear,
        Some("once") => RouteKind::Once,
        Some("follow") => {
            return Err(format!(
                "{name} follows a player and has no points to walk."
            ))
        }
        _ => return Err(format!("{name} is not a route.")),
    };
    let mut points = Vec::new();
    for p in v.get("points").as_list().unwrap_or_default() {
        let at = place_of(p.get("position"));
        let point = match (p.get("kind").as_str().unwrap_or_default(), at) {
            ("point" | "checkpoint", Some(at)) => Waypoint::Walk(at),
            ("pause", _) => Waypoint::Pause(Duration::from_millis(
                u64::try_from(p.get("ms").as_i64().unwrap_or(0).clamp(0, 600_000)).unwrap_or(0),
            )),
            ("portal", Some(at)) => Waypoint::Portal {
                at,
                name: p
                    .get("name")
                    .as_str()
                    .map_or_else(|| "the portal".to_owned(), str::to_owned),
            },
            ("recall", _) => match p.get("spell").as_i64().and_then(|n| u32::try_from(n).ok()) {
                Some(spell) => Waypoint::Recall { spell },
                None => Waypoint::Other {
                    at,
                    what: "recall".into(),
                },
            },
            ("chat", _) => Waypoint::Chat(p.get("text").as_str().unwrap_or_default().to_owned()),
            #[allow(clippy::cast_possible_truncation)]
            ("jump", at) => Waypoint::Jump {
                at,
                heading: p.get("heading").as_f64().unwrap_or(0.0) as f32,
                hold: (p.get("ms").as_f64().unwrap_or(0.0) / 1000.0).clamp(0.0, 1.0) as f32,
                walk: p.get("shift").as_bool().unwrap_or(false),
            },
            ("vendor", Some(at)) => Waypoint::Vendor {
                at,
                id: p.get("id").as_i64().and_then(|n| u32::try_from(n).ok()),
                name: p.get("name").as_str().unwrap_or("the vendor").to_owned(),
            },
            ("use_npc", _) => match place_of(p.get("at")).or(at) {
                Some(at) => Waypoint::Npc {
                    at,
                    name: p.get("name").as_str().unwrap_or_default().to_owned(),
                },
                None => Waypoint::Other {
                    at,
                    what: "talk to someone".into(),
                },
            },
            (kind, at) => Waypoint::Other {
                at,
                what: kind.replace('_', " "),
            },
        };
        points.push(point);
    }
    if !points.iter().any(|p| matches!(p, Waypoint::Walk(_))) {
        return Err(format!("{name} has no point to walk to."));
    }
    Ok(Route {
        name: name.to_owned(),
        kind,
        points,
    })
}

/// The route file `name` in `dir`, read.
///
/// # Errors
/// The file can't be read, or isn't a route to walk.
pub fn load_route(dir: &Path, name: &str) -> Result<Arc<Route>, String> {
    let text = pyreal_client_runtime::platform::files::read_to_string(&dir.join(name))
        .map_err(|e| format!("{name} could not be read: {e}"))?;
    let v = crate::navfile::parse(&text).map_err(|e| format!("{name}: {e}"))?;
    let shown = name.trim_end_matches(".nav");
    route_of(&v, shown).map(Arc::new)
}

/// The route files in `dir`, by name.
#[must_use]
pub fn route_names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .map(|r| {
            r.filter_map(Result::ok)
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| {
                    Path::new(n)
                        .extension()
                        .is_some_and(|x| x.eq_ignore_ascii_case("nav"))
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|n| n.to_lowercase());
    out
}

/// The travel's rooms of `dungeon` as the engine takes them.
#[must_use]
pub fn rooms_of(g: &pyreal_navigation::RoomGraph, dungeon: u16) -> Rooms {
    Rooms {
        dungeon,
        rooms: g
            .rooms
            .iter()
            .map(|r| RoomSpot {
                centre: super::inventory::place_of(&r.centre),
                cells: r.cells.iter().map(|c| c.0).collect(),
                neighbours: r.neighbours.clone(),
            })
            .collect(),
        start: g.start,
    }
}

/// The hunt's options a script sets by name, with `automation.set_option` (lower case):
/// RynthAi's fence round the hunt (not kept), and Where to Hunt's outdoor settings and Hunt On
/// Login (kept, as the Auto-Combat tab sets them).
pub const OPTIONS: [&str; 6] = [
    "huntfence",
    "outdoorhuntradius",
    "outdoorhuntrange",
    "outdoorhuntroam",
    "outdoorhuntpick",
    "huntonlogin",
];

/// Whether `name` is one of the hunt's [`OPTIONS`].
#[must_use]
pub fn is_option(name: &str) -> bool {
    let name = name.trim().to_ascii_lowercase();
    OPTIONS.contains(&name.as_str())
}

/// A fence as a script writes it (RynthAi's `/ra hunt fence`): `<x> <y> <radius> [walk]` in
/// global metres, or `here <radius> [walk]` round where the character stands; `off` (or nothing)
/// lifts it. `Ok(None)` lifts it.
///
/// # Errors
/// The sentence for the script or the player: what a fence is written as.
pub fn fence_of(
    words: &str,
    here: Option<&Place>,
) -> Result<Option<pyreal_automation::hunt::Fence>, String> {
    const HOW: &str = "A fence is <x> <y> <radius> [walk], in global metres, or here <radius> \
                       [walk], or off.";
    let words: Vec<&str> = words.split_whitespace().collect();
    match words.first().map(|w| w.to_ascii_lowercase()) {
        None => return Ok(None),
        Some(w) if w == "off" || w == "none" => return Ok(None),
        _ => {}
    }
    let n = |w: &str| {
        w.parse::<f32>()
            .ok()
            .filter(|x| x.is_finite())
            .ok_or_else(|| HOW.to_owned())
    };
    let (x, y, rest) = if words[0].eq_ignore_ascii_case("here") {
        let (x, y, _) = here
            .ok_or("The fence goes round where the character stands, once in the world.")?
            .global();
        (x, y, &words[1..])
    } else if words.len() >= 3 {
        (n(words[0])?, n(words[1])?, &words[2..])
    } else {
        return Err(HOW.into());
    };
    if rest.is_empty() || rest.len() > 2 {
        return Err(HOW.into());
    }
    #[allow(clippy::cast_precision_loss)]
    // LINT-OK: the most an area's radius is, a few thousand metres.
    let most = RADIUS_MOST as f32;
    let radius = n(rest[0])?;
    if radius < 1.0 || radius > most {
        return Err(format!("A fence's radius is 1 to {RADIUS_MOST} metres."));
    }
    let walk = match rest.get(1) {
        Some(w) => n(w)?.max(radius),
        None => radius + pyreal_automation::hunt::Fence::WALK_PAST,
    };
    Ok(Some(pyreal_automation::hunt::Fence { x, y, radius, walk }))
}

/// Whether a script's option value means on.
fn on_of(value: &str) -> Result<bool, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "on" | "yes" => Ok(true),
        "false" | "off" | "no" => Ok(false),
        n => n
            .parse::<f64>()
            .map(|x| x != 0.0)
            .map_err(|_| "It is set to true or false.".to_owned()),
    }
}

/// A whole number of metres from a script's option value, within `lo..=hi`.
fn metres_of(value: &str, lo: u32, hi: u32) -> Result<u32, String> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .map(|x| {
            let x = x.round().clamp(f64::from(lo), f64::from(hi));
            u32::try_from(pyreal_primitives::num::to_i64_f64(x)).unwrap_or(lo)
        })
        .ok_or_else(|| format!("It is a number of metres, {lo} to {hi}."))
}

impl super::Native {
    /// The hunt's option `name` (one of [`OPTIONS`]) set to `value` by a script or a command
    /// word: what is now so, or why not.
    ///
    /// # Errors
    /// The sentence for the script: the option is unknown or its value isn't one it takes.
    pub fn hunt_option(&mut self, name: &str, value: &str) -> Result<String, String> {
        let mut w = self.where_to_hunt.clone();
        let said = match name.trim().to_ascii_lowercase().as_str() {
            "huntfence" => {
                let fence = fence_of(value, self.world.obs.position.as_ref())?;
                self.hunt.set_fence(fence);
                return Ok(fence.map_or_else(
                    || "The fence round the hunt is lifted.".to_owned(),
                    |f| format!("The hunt keeps inside {}.", f.words()),
                ));
            }
            "outdoorhuntradius" => {
                w.radius = metres_of(value, 0, RADIUS_MOST)?;
                if w.radius == 0 {
                    "Hunt Radius is anywhere.".to_owned()
                } else {
                    format!("Hunt Radius is {} metres.", w.radius)
                }
            }
            "outdoorhuntrange" => {
                w.range = metres_of(value, RANGE.0, RANGE.1)?;
                format!("Hunt Range is {} metres.", w.range)
            }
            "outdoorhuntroam" => {
                w.roam = on_of(value)?;
                format!("Roaming is {}.", if w.roam { "on" } else { "off" })
            }
            "outdoorhuntpick" => {
                w.pick = HuntPick::from_word(value.trim())
                    .ok_or_else(|| "The pick is nearest, pack or experience.".to_owned())?;
                format!("The hunt picks by {}.", w.pick.word())
            }
            "huntonlogin" => {
                w.on_login = on_of(value)?;
                format!(
                    "Hunt On Login is {}.",
                    if w.on_login { "on" } else { "off" }
                )
            }
            _ => {
                return Err(format!(
                    "{name} is not an option this client's automation has."
                ))
            }
        };
        self.set_where_to_hunt(w);
        Ok(said)
    }
}

/// Where a walk to `to` goes: a place read from a route file's map coordinates in the landblock
/// of the dungeon the character is in is in that dungeon, and planned from its cell.
#[must_use]
pub fn walk_target(
    here: Option<&pyreal_primitives::Position>,
    to: &Place,
) -> pyreal_primitives::Position {
    let mut target = super::inventory::position_of(to);
    if let Some(h) = here {
        let same_block = h.cell.0 >> 16 == target.cell.0 >> 16;
        if same_block && !crate::places::outdoors(h.cell) && crate::places::outdoors(target.cell) {
            target.cell = h.cell;
        }
    }
    target
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use pyreal_automation::{Place, RouteKind, Waypoint};
    use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};

    use super::{
        fence_of, is_option, load_route, route_names, route_of, walk_target, where_to_hunt,
        where_to_hunt_toml, WhereToHunt, REVISIT,
    };

    #[test]
    fn a_scripts_fence_reads_as_rynthais_and_off_lifts_it() {
        let f = fence_of("24000.5 33000 120", None)
            .expect("read")
            .expect("a fence");
        assert_eq!(
            (f.x, f.y, f.radius, f.walk),
            (24000.5, 33000.0, 120.0, 135.0)
        );
        let f = fence_of("24000 33000 120 200", None)
            .expect("read")
            .expect("a fence");
        assert!((f.walk - 200.0).abs() < f32::EPSILON);
        // Round where the character stands.
        let here = Place {
            cell: 0xA9B4_0021,
            x: 60.0,
            y: 12.0,
            z: 4.0,
        };
        let f = fence_of("here 80", Some(&here))
            .expect("read")
            .expect("a fence");
        assert_eq!((f.x, f.y), (here.global().0, here.global().1));
        assert!(fence_of("here 80", None).is_err());
        assert_eq!(fence_of("off", None), Ok(None));
        assert_eq!(fence_of("", None), Ok(None));
        assert!(fence_of("1 2", None).is_err());
        assert!(fence_of("1 2 0", None).is_err());
        assert!(fence_of("a b c", None).is_err());
        assert!(is_option("HuntFence") && is_option("OutdoorHuntRadius"));
        assert!(!is_option("EnableCombat"));
    }

    #[test]
    fn hunt_toml_reads_every_setting_writes_them_back_and_keeps_numbers_in_bounds() {
        let w = WhereToHunt {
            route: Some("Glenden Wood.nav".into()),
            centre: Some(Place {
                cell: 0xA9B4_0021,
                x: 60.5,
                y: 12.25,
                z: 4.0,
            }),
            radius: 80,
            range: 400,
            roam: false,
            coverage: pyreal_automation::Coverage::Sweep,
            pick: pyreal_automation::HuntPick::Pack,
            arrive: 5.5,
            on_login: true,
        };
        let (back, why) = where_to_hunt(&where_to_hunt_toml(&w));
        assert_eq!(why, None);
        assert_eq!(back, w);
        assert!(!where_to_hunt("").0.on_login, "Hunt On Login starts off");
        // An older file's revisit_minutes is passed over.
        let (w, why) = where_to_hunt("radius = 9000\nrevisit_minutes = 2\nrange = 3\n");
        assert_eq!(why, None);
        assert_eq!((w.radius, w.range), (2000, 10));
        assert_eq!(w.settings().revisit, REVISIT);
        // A radius of 0 is RynthAi's "anywhere"; the range and roaming come as they were set.
        let (w, _) = where_to_hunt("radius = 0\nrange = 600\nroam = false\n");
        assert!(w.area().anywhere());
        assert!((w.settings().range - 600.0).abs() < f32::EPSILON);
        assert!(!w.settings().roam);
        assert!(where_to_hunt("").0.settings().roam);
        let arrive = |text: &str| where_to_hunt(text).0.settings().arrive;
        assert!((arrive("") - 3.0).abs() < f32::EPSILON, "as set");
        assert!((arrive("arrive = 90\n") - 20.0).abs() < f32::EPSILON);
        assert!((arrive("arrive = 0\n") - 0.5).abs() < f32::EPSILON);
        let (_, why) = where_to_hunt("centre = { cell = 5 }\n");
        assert_eq!(
            why.as_deref(),
            Some("hunt.toml: the centre needs a cell, x, y and z.")
        );
        let (w, why) = where_to_hunt("coverage = \"explore\"\n");
        assert_eq!(
            (w.coverage, why),
            (pyreal_automation::Coverage::Explore, None)
        );
        let (_, why) = where_to_hunt("coverage = \"everything\"\n");
        assert_eq!(
            why.as_deref(),
            Some("hunt.toml: coverage is patrol, sweep or explore.")
        );
        let (w, why) = where_to_hunt("not toml");
        assert!(why.is_some());
        assert_eq!(w, WhereToHunt::default());
        assert_eq!(w.settings().revisit, Duration::from_secs(600));
        assert!((w.area().radius - 60.0).abs() < f32::EPSILON);
    }

    #[test]
    fn every_kind_of_waypoint_becomes_a_walk_a_pause_a_portal_or_a_point_passed_over() {
        let all = "uTank2 NAV 1.2\n1\n10\n0\n1\n2\n0.01\n0\n8\n1\n2\n0\n0\n1\n1\n2\n0\n0\n77\n6\n1\n2\n0\n0\nA Portal\n14\nFalse\n3\n4\n0.02\n2\n1\n2\n0\n0\n1635\n3\n1\n2\n0\n0\n900\n4\n1\n2\n0\n0\n/say hi\n5\n1\n2\n0\n0\n55\nA Vendor\n7\n1\n2\n0\n0\nAn NPC\n37\nFalse\n5\n6\n0\n9\n1\n2\n0\n0\n90\nTrue\n400\n";
        let v = crate::navfile::parse(all).expect("reads");
        let r = route_of(&v, "All").expect("a route");
        assert_eq!(r.kind, RouteKind::Circular);
        let kinds: Vec<String> = r
            .points
            .iter()
            .map(|p| match p {
                Waypoint::Walk(_) => "walk".to_owned(),
                Waypoint::Pause(d) => format!("pause {}", d.as_millis()),
                Waypoint::Portal { name, .. } => format!("portal {name}"),
                Waypoint::Recall { spell } => format!("recall {spell}"),
                Waypoint::Chat(line) => format!("chat {line}"),
                Waypoint::Jump {
                    heading,
                    hold,
                    walk,
                    ..
                } => {
                    format!("jump {heading:.0} {:.0} {walk}", hold * 1000.0)
                }
                Waypoint::Vendor { name, .. } => format!("vendor {name}"),
                Waypoint::Npc { name, .. } => format!("talk to {name}"),
                Waypoint::Other { what, .. } => what.clone(),
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "walk",
                "walk",
                "portal the portal",
                "portal A Portal",
                "recall 1635",
                "pause 900",
                "chat /say hi",
                "vendor A Vendor",
                "talk to An NPC",
                "jump 90 400 true",
            ][..kinds.len()]
        );
        // Each point stands where the file says: 2N 1E on the map.
        let Waypoint::Walk(p) = &r.points[0] else {
            panic!("a walk");
        };
        let at = super::super::inventory::position_of(p);
        let (ns, ew) = crate::places::coords(&at).expect("outdoors");
        assert!(
            (ns - 2.0).abs() < 1e-3 && (ew - 1.0).abs() < 1e-3,
            "{ns} {ew}"
        );
        // A follow route has no points to walk, and one with none to walk is no route.
        let f = crate::navfile::parse("uTank2 NAV 1.2\n3\nLeader\n1342177281\n").expect("reads");
        assert_eq!(
            route_of(&f, "Leader"),
            Err("Leader follows a player and has no points to walk.".into())
        );
        let p = crate::navfile::parse("uTank2 NAV 1.2\n4\n1\n3\n1\n2\n0\n0\n900\n").expect("reads");
        assert_eq!(
            route_of(&p, "Waits"),
            Err("Waits has no point to walk to.".into())
        );
    }

    #[test]
    fn a_jump_point_keeps_the_place_the_file_gives_it() {
        let text = "uTank2 NAV 1.2\n4\n2\n0\n1\n2\n0\n0\n9\n1.1\n2.2\n0.01\n0\n90\nTrue\n400\n";
        let r = route_of(&crate::navfile::parse(text).expect("reads"), "Ledge").expect("a route");
        let Waypoint::Jump { at: Some(p), .. } = &r.points[1] else {
            panic!("a jump with a place: {:?}", r.points[1]);
        };
        let at = super::super::inventory::position_of(p);
        let (ns, ew) = crate::places::coords(&at).expect("outdoors");
        assert!(
            (ns - 2.2).abs() < 1e-3 && (ew - 1.1).abs() < 1e-3,
            "{ns} {ew}"
        );
    }

    #[test]
    fn every_shared_route_reads_as_a_route_to_hunt_with_each_point_walked() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/routes");
        let names = route_names(&dir);
        assert!(names.len() >= 9, "{names:?}");
        let mut walked = 0;
        for name in &names {
            let text = String::from_utf8_lossy(&std::fs::read(dir.join(name)).expect("a route"))
                .into_owned();
            let v = crate::navfile::parse(&text).expect("reads");
            let points = v.get("points").as_list().map_or(0, <[_]>::len);
            match load_route(&dir, name) {
                Ok(r) => {
                    assert_eq!(r.points.len(), points, "{name}");
                    assert_eq!(r.name, name.trim_end_matches(".nav"));
                    walked += r
                        .points
                        .iter()
                        .filter(|p| matches!(p, Waypoint::Walk(_)))
                        .count();
                }
                Err(why) => assert!(v.get("kind").as_str() == Some("follow"), "{name}: {why}"),
            }
        }
        assert!(walked > 100, "{walked} points walked");
    }

    #[test]
    fn a_route_point_in_the_dungeons_landblock_is_walked_to_in_the_dungeon() {
        let dungeon = Position::new(
            CellId(0x01E3_0105),
            Frame::new(Vec3::new(30.0, -20.0, 0.0), Quat::IDENTITY),
        );
        // A point read from the file's map coordinates lands on a land cell of the landblock.
        let point = Place {
            cell: 0x01E3_0001,
            x: 50.0,
            y: -30.0,
            z: 0.0,
        };
        let to = walk_target(Some(&dungeon), &point);
        assert_eq!(to.cell, dungeon.cell);
        assert!((to.frame.origin.x - 50.0).abs() < f32::EPSILON);
        // Outdoors, or in another landblock, it stays as it is.
        let outside = crate::places::from_coords(42.0, 33.0, 0.0).expect("on the map");
        assert_eq!(
            walk_target(Some(&outside), &point).cell,
            CellId(0x01E3_0001)
        );
        let elsewhere = Position::new(CellId(0x01EE_0105), Frame::default());
        assert_eq!(
            walk_target(Some(&elsewhere), &point).cell,
            CellId(0x01E3_0001)
        );
    }
}
