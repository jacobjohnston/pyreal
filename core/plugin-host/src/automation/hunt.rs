//! Hunting a route, an area or a dungeon's rooms in the client: its settings, the routes in the
//! automation folder, the rooms the travel finds, and the route recorder.
//!
//! The character's `[hunt]` table holds what the Auto-Combat tab's Where to Hunt section sets: the
//! route's file name in `routes/`, the area's middle and radius, how long a dungeon's room waits
//! to be visited again, how a dungeon's rooms are covered (`coverage`: `patrol`, `sweep` or
//! `explore`), and which monster a hunt outdoors walks to (`pick`: `nearest`, `pack` or
//! `experience`).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use pyreal_automation::{
    Area, Coverage, HuntPick, HuntSettings, Place, RoomSpot, Rooms, Route, RouteKind, Waypoint,
};
use pyreal_plugin_api::Value;

/// The settings' file name, whose table the character's settings keep them in.
pub const FILE: &str = "hunt.toml";

/// The radii an area can be, metres.
pub const RADII: [u32; 6] = [30, 45, 60, 80, 100, 150];

/// The waits before a room is visited again, minutes.
pub const REVISITS: [u32; 6] = [2, 5, 10, 15, 20, 30];

/// How far the character walks before the recorder takes a point, metres.
pub const RECORD_EVERY: f32 = 8.0;

/// Where to Hunt's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct WhereToHunt {
    /// The route's file name in `routes/`.
    pub route: Option<String>,
    /// The area's middle; where the character stands when Hunting an area goes on, with none.
    pub centre: Option<Place>,
    pub radius: u32,
    pub revisit_minutes: u32,
    pub coverage: Coverage,
    pub pick: HuntPick,
}

impl Default for WhereToHunt {
    fn default() -> Self {
        Self {
            route: None,
            centre: None,
            radius: 60,
            revisit_minutes: 10,
            coverage: Coverage::Patrol,
            pick: HuntPick::Nearest,
        }
    }
}

impl WhereToHunt {
    /// The area as the engine takes it.
    #[must_use]
    pub fn area(&self) -> Area {
        Area {
            centre: self.centre,
            radius: f32::from(u16::try_from(self.radius).unwrap_or(500)),
        }
    }

    /// The hunt's settings, the revisit time from here.
    #[must_use]
    pub fn settings(&self) -> HuntSettings {
        HuntSettings {
            revisit: Duration::from_secs(u64::from(self.revisit_minutes.max(1)) * 60),
            coverage: self.coverage,
            pick: self.pick,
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
        w.radius = u32::try_from(r.clamp(10, 500)).unwrap_or(60);
    }
    if let Some(m) = doc.get("revisit_minutes").and_then(toml::Value::as_integer) {
        w.revisit_minutes = u32::try_from(m.clamp(1, 240)).unwrap_or(10);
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
    doc.insert(
        "revisit_minutes".into(),
        i64::from(w.revisit_minutes).into(),
    );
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
            ("jump", _) => Waypoint::Jump {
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

/// The route recorder: a point each time the character has walked far enough, and a point where
/// it went through a portal.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Recorder {
    pub points: Vec<pyreal_primitives::Position>,
}

impl Recorder {
    /// Take the character's place: a point when it is far enough from the last, or in another
    /// landblock.
    pub fn take(&mut self, at: pyreal_primitives::Position) {
        let far = self.points.last().is_none_or(|last| {
            last.cell.0 >> 16 != at.cell.0 >> 16
                || crate::places::distance(last, &at) >= f64::from(RECORD_EVERY)
        });
        if far {
            self.points.push(at);
        }
    }

    /// The recorded route as a value `.nav` is written from: circular when it ends near its
    /// start, else walked once.
    #[must_use]
    pub fn route(&self) -> Value {
        let ends_near = match (self.points.first(), self.points.last()) {
            (Some(a), Some(b)) if self.points.len() > 2 => {
                crate::places::distance(a, b) <= f64::from(RECORD_EVERY) * 2.0
            }
            _ => false,
        };
        let points = self
            .points
            .iter()
            .map(|p| {
                // Indoors too, the landblock's map coordinates, as VTank records them.
                let (gx, gy, z) = crate::places::global(p);
                let (ns, ew) = (
                    gy / crate::places::UNIT - crate::places::ORIGIN,
                    gx / crate::places::UNIT - crate::places::ORIGIN,
                );
                Value::map().with("kind", "point").with(
                    "position",
                    Value::map().with("ns", ns).with("ew", ew).with("z", z),
                )
            })
            .collect();
        Value::map()
            .with("kind", if ends_near { "circular" } else { "once" })
            .with("points", Value::List(points))
    }
}

/// A name for a recorded route not yet in `dir`: "Recorded 1.nav", "Recorded 2.nav".
#[must_use]
pub fn recorded_name(dir: &Path) -> String {
    let taken = route_names(dir);
    (1..)
        .map(|n| format!("Recorded {n}.nav"))
        .find(|n| !taken.iter().any(|t| t.eq_ignore_ascii_case(n)))
        .unwrap_or_else(|| "Recorded.nav".to_owned())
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
        load_route, recorded_name, route_names, route_of, walk_target, where_to_hunt,
        where_to_hunt_toml, Recorder, WhereToHunt,
    };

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
            revisit_minutes: 15,
            coverage: pyreal_automation::Coverage::Sweep,
            pick: pyreal_automation::HuntPick::Pack,
        };
        let (back, why) = where_to_hunt(&where_to_hunt_toml(&w));
        assert_eq!(why, None);
        assert_eq!(back, w);
        let (w, why) = where_to_hunt("radius = 9000\nrevisit_minutes = 0\n");
        assert_eq!(why, None);
        assert_eq!((w.radius, w.revisit_minutes), (500, 1));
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
        let all = "uTank2 NAV 1.2\n1\n9\n0\n1\n2\n0.01\n0\n8\n1\n2\n0\n0\n1\n1\n2\n0\n0\n77\n6\n1\n2\n0\n0\nA Portal\n14\nFalse\n3\n4\n0.02\n2\n1\n2\n0\n0\n1635\n3\n1\n2\n0\n0\n900\n4\n1\n2\n0\n0\n/say hi\n5\n1\n2\n0\n0\n55\nA Vendor\n7\n1\n2\n0\n0\nAn NPC\n37\nFalse\n5\n6\n0\n9\n1\n2\n0\n0\n90\nTrue\n400\n";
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
    fn a_recording_takes_a_point_every_eight_metres_and_is_circular_when_it_comes_back() {
        let at = |ns: f64, ew: f64| crate::places::from_coords(ns, ew, 0.0).expect("on the map");
        let mut r = Recorder::default();
        // A step of 0.01 is 2.4 metres: every fourth is a point.
        for i in 0..=20 {
            r.take(at(42.0, 33.0 + f64::from(i) * 0.01));
        }
        assert_eq!(r.points.len(), 6);
        let once = r.route();
        assert_eq!(once.get("kind").as_str(), Some("once"));
        for i in (0..20).rev() {
            r.take(at(42.0, 33.0 + f64::from(i) * 0.01));
        }
        let back = r.route();
        assert_eq!(back.get("kind").as_str(), Some("circular"));
        // It writes as a route file and reads back as the route recorded.
        let text = super::super::files::nav::write(&back).expect("writes");
        let read =
            route_of(&crate::navfile::parse(&text).expect("reads"), "Recorded 1").expect("a route");
        assert_eq!(read.points.len(), r.points.len());
        for (p, q) in read.points.iter().zip(&r.points) {
            let Waypoint::Walk(p) = p else {
                panic!("a walk")
            };
            let p = super::super::inventory::position_of(p);
            assert!(crate::places::distance(&p, q) < 0.05);
        }
        // Names count up past those taken.
        let dir = std::env::temp_dir().join(format!("pyreal-hunt-recorded-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        assert_eq!(recorded_name(&dir), "Recorded 1.nav");
        std::fs::write(dir.join("recorded 1.NAV"), text).expect("written");
        assert_eq!(recorded_name(&dir), "Recorded 2.nav");
        let _ = std::fs::remove_dir_all(&dir);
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
