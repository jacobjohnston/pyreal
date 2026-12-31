//! Hunting a route, an area or a dungeon's rooms in the client: its settings, the routes in
//! RynthSuite's `Nav` folder, the rooms the travel finds, and the route recorder.
//!
//! The character's `[hunt]` table holds what the Auto-Combat tab's Where to Hunt section sets: the
//! route's file name in `Nav/`, the area's middle and radius, how long a dungeon's room waits
//! to be visited again, how a dungeon's rooms are covered (`coverage`: `patrol`, `sweep` or
//! `explore`), which monster a hunt outdoors walks to (`pick`: `nearest`, `pack` or
//! `experience`), how far it goes for one (`range`, metres), whether it roams with none in
//! range (`roam`), whether it starts at login (`on_login`, RynthAi's Hunt On Login), and whether
//! the Patrol key started it (`patrol`). A `radius` of 0 is RynthAi's Hunt Radius "anywhere".
//! The RynthAi dungeon patrol's own two are there too, whether it keeps out of the lava and acid
//! floors (`avoid_floors`) and how far its points keep from walls (`wall_distance`, metres).

use crate::trace::cat_log;
use pyreal_plugin_api::LogCat;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use pyreal_automation::hunt::use_passing;
use pyreal_automation::{
    Area, Coverage, HuntPick, HuntSettings, Place, RoomSpot, Rooms, Route, RouteKind, Steering,
    Waypoint,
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
pub const HUNT_RANGE: u32 = 192;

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
    /// How a route's points are walked (RynthAi's Steering).
    pub steering: Steering,
    /// How long a route stands after a portal or a recall, seconds.
    pub post_portal: f32,
    /// Back from a fight or a loot, a route goes on from its nearest point (RynthAi's Go To
    /// Closest Waypoint).
    pub closest_waypoint: bool,
    /// A route goes ahead of fighting and looting (RynthAi's Boost Nav Priority).
    pub boost_nav: bool,
    /// Hunting an area, with Auto-Combat, is turned on at login (RynthAi's Hunt On Login).
    pub on_login: bool,
    /// The dungeon patrol starts at login (RynthAi's Patrol On Login). One or the other with
    /// Hunt On Login: turning one on turns the other off.
    pub patrol_on_login: bool,
    /// Hunting an area was started by the Patrol key, and patrols until it is turned off.
    pub patrol: bool,
    /// A walk opens the shut doors it comes near (RynthAi's Open Doors While Navigating); off,
    /// a door is opened only once the walk is stopped at it.
    pub open_doors: bool,
    /// How near a door is opened from, yards (RynthAi's Door Detection Range).
    pub door_range: f32,
    /// Only a door on the walk's way (RynthAi's Only Doors On My Path).
    pub doors_on_path: bool,
    /// A locked door is tried with keys and a lockpick (RynthAi's Auto-Unlock Doors).
    pub unlock_doors: bool,
    /// Stuck 3 s at a closed door in a fight or on a walk, the door is opened, Open Doors on or
    /// not (RynthAi's Attack Through Doors, the owner 2026-12-11).
    pub attack_through_doors: bool,
    /// Dead ends of this many dungeon cells or fewer are not patrolled.
    pub dead_ends: u32,
    /// A room this many metres across is never left out as a dead end (RynthAi's window calls
    /// them yards, and so does Pyreal's).
    pub look_in: f32,
    /// How far a sweep sees from a stop, metres.
    pub sight: f32,
    /// The RynthAi patrol keeps out of the lava and acid floors `HazardTextures.txt` lists
    /// (RynthAi's Avoid Lava/Acid Floors).
    pub avoid_floors: bool,
    /// Walks cross a known trap where there is no other way on; off, never, and the patrol ends
    /// before one that closes the way. Pyreal's own.
    pub traverse_traps: bool,
    /// How far the RynthAi patrol's points keep from walls, metres (RynthAi's Distance From
    /// Walls, whose yards are the game's metres).
    pub wall_distance: f32,
    /// The Patrol key in a dungeon follows the monsters (RynthAi's Patrol Follows Monsters): the
    /// dungeon hunt making its rounds, to the monsters and back to where they were found as they
    /// come due. Off, the fixed lap through every room.
    pub follows_monsters: bool,
    /// A follow (Follow and Assist, a follow route) takes the portal its leader takes, as
    /// RynthAi's follow does. Pyreal's own switch, on as there; off, it waits for the leader to come back.
    pub follow_portals: bool,
    /// The objects a route uses once as it passes them, whole names separated by commas;
    /// empty for off (RynthAi's Use When Passing).
    pub use_names: String,
    /// How near such an object must be, yards (RynthAi's Use Reach).
    pub use_reach: f32,
    pub camp: CampSettings,
}

/// RynthAi's Camp, which holds one spot in a dungeon ([`super::camp`]). Camp itself is off at every
/// login; these are its settings, in metres (RynthAi's window calls them yards).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CampSettings {
    /// Another player this near a spot takes it (Empty Radius).
    pub empty: f32,
    /// Holding, a fight is begun only this near the spot; 0 for Monster Range alone (Fight Radius).
    pub fight: f32,
    /// Holding, corpses and what lies on the ground are looted only this near the spot (Loot Reach).
    pub loot: f32,
    /// Fellows count as other players for a spot; off, they share it.
    pub fellows: bool,
}

/// The Camp settings' bounds, metres.
pub const CAMP_EMPTY: (f32, f32) = (3.0, 60.0);
pub const CAMP_FIGHT: (f32, f32) = (0.0, 60.0);
pub const CAMP_LOOT: (f32, f32) = (1.0, 30.0);

impl Default for CampSettings {
    fn default() -> Self {
        Self {
            empty: 20.0,
            fight: 25.0,
            loot: 6.0,
            fellows: true,
        }
    }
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
            steering: Steering::default(),
            post_portal: HuntSettings::default().post_portal.as_secs_f32(),
            closest_waypoint: true,
            boost_nav: false,
            on_login: false,
            patrol_on_login: false,
            patrol: false,
            open_doors: false,
            door_range: 5.0,
            doors_on_path: false,
            unlock_doors: false,
            attack_through_doors: true,
            dead_ends: HuntSettings::default().dead_ends,
            look_in: HuntSettings::default().look_in,
            sight: HuntSettings::default().sight,
            avoid_floors: HuntSettings::default().avoid_floors,
            traverse_traps: false,
            wall_distance: HuntSettings::default().wall_distance,
            follows_monsters: true,
            follow_portals: true,
            use_names: String::new(),
            use_reach: HuntSettings::default().use_reach,
            camp: CampSettings::default(),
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
            steering: self.steering,
            post_portal: Duration::from_secs_f32(
                self.post_portal.clamp(POST_PORTAL.0, POST_PORTAL.1),
            ),
            resume_nearest: self.closest_waypoint,
            boost_nav: self.boost_nav,
            range: f32::from(u16::try_from(self.range.clamp(RANGE.0, RANGE.1)).unwrap_or(192)),
            roam: self.roam,
            unlock: self.unlock_doors,
            patrol: self.patrol,
            dead_ends: self.dead_ends.min(DEAD_ENDS_MOST),
            look_in: self.look_in.clamp(LOOK_IN.0, LOOK_IN.1),
            sight: self.sight.clamp(SIGHT.0, SIGHT.1),
            avoid_floors: self.avoid_floors,
            wall_distance: self.wall_distance.clamp(WALL_DISTANCE.0, WALL_DISTANCE.1),
            use_names: use_passing::parse_names(&self.use_names),
            use_reach: use_passing::clamp_reach(self.use_reach),
            ..HuntSettings::default()
        }
    }
}

impl WhereToHunt {
    /// Which doors a walk opens as it goes, if any.
    #[must_use]
    pub fn opens_doors(&self) -> Option<crate::nav::OpensDoors> {
        /// RynthAi's door range is in yards, and taken as it stands for the doors on the path only.
        const YARD: f64 = 0.9144;
        let unit = if self.doors_on_path { 1.0 } else { YARD };
        self.open_doors.then(|| crate::nav::OpensDoors {
            range: f64::from(self.door_range.clamp(DOOR_RANGE.0, DOOR_RANGE.1)) * unit,
            on_path: self.doors_on_path,
        })
    }
}

/// The bounds of the door and dungeon patrol settings (RynthAi's own).
pub const DOOR_RANGE: (f32, f32) = (0.1, 70.0);
pub const DEAD_ENDS_MOST: u32 = 30;
pub const LOOK_IN: (f32, f32) = (3.0, 40.0);
pub const SIGHT: (f32, f32) = (5.0, 60.0);
/// Up to 4 m since the floor map (2026-12-14); it was 2 m.
pub const WALL_DISTANCE: (f32, f32) = (0.5, 4.0);

/// The bounds of the wait after a portal, seconds.
pub const POST_PORTAL: (f32, f32) = (0.0, 30.0);

/// Each steering setting: its name in `hunt.toml`, its bounds (RynthAi's own) and where it is.
fn steering_fields(s: &mut Steering) -> [(&'static str, (f32, f32), &mut f32); 6] {
    [
        ("stop_turn", (1.0, 90.0), &mut s.stop_turn),
        ("resume_turn", (1.0, 45.0), &mut s.resume_turn),
        ("dead_zone", (0.5, 20.0), &mut s.dead_zone),
        ("sweep", (0.5, 10.0), &mut s.sweep),
        ("lookahead", (0.0, 30.0), &mut s.lookahead),
        ("turn_rate", (30.0, 720.0), &mut s.turn_rate),
    ]
}

/// A finite number of `doc`, written whole or not.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn number(doc: &toml::Table, key: &str) -> Option<f32> {
    doc.get(key)
        .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
        .filter(|v| v.is_finite())
        .map(|v| v as f32)
}

fn hundredths(v: f32) -> f64 {
    (f64::from(v) * 100.0).round() / 100.0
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
    if let Some(on) = doc.get("patrol_on_login").and_then(toml::Value::as_bool) {
        w.patrol_on_login = on;
    }
    if let Some(on) = doc.get("patrol").and_then(toml::Value::as_bool) {
        w.patrol = on;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    if let Some(m) = doc
        .get("arrive")
        .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
        .filter(|m| m.is_finite())
    {
        w.arrive = (m as f32).clamp(NAV_REACH.0, NAV_REACH.1);
    }
    for (key, (low, high), field) in steering_fields(&mut w.steering) {
        if let Some(v) = number(&doc, key) {
            *field = v.clamp(low, high);
        }
    }
    if let Some(v) = number(&doc, "post_portal") {
        w.post_portal = v.clamp(POST_PORTAL.0, POST_PORTAL.1);
    }
    if let Some(on) = doc.get("closest_waypoint").and_then(toml::Value::as_bool) {
        w.closest_waypoint = on;
    }
    if let Some(on) = doc.get("boost_nav").and_then(toml::Value::as_bool) {
        w.boost_nav = on;
    }
    for (key, field) in [
        ("open_doors", &mut w.open_doors),
        ("doors_on_path", &mut w.doors_on_path),
        ("unlock_doors", &mut w.unlock_doors),
        ("attack_through_doors", &mut w.attack_through_doors),
        ("avoid_floors", &mut w.avoid_floors),
        ("traverse_traps", &mut w.traverse_traps),
        ("follows_monsters", &mut w.follows_monsters),
        ("follow_portals", &mut w.follow_portals),
        ("camp_fellows", &mut w.camp.fellows),
    ] {
        if let Some(on) = doc.get(key).and_then(toml::Value::as_bool) {
            *field = on;
        }
    }
    for (key, (low, high), field) in [
        ("door_range", DOOR_RANGE, &mut w.door_range),
        ("look_in", LOOK_IN, &mut w.look_in),
        ("sight", SIGHT, &mut w.sight),
        ("wall_distance", WALL_DISTANCE, &mut w.wall_distance),
        (
            "use_reach",
            use_passing::REACH_YARDS_BOUNDS,
            &mut w.use_reach,
        ),
        ("camp_empty", CAMP_EMPTY, &mut w.camp.empty),
        ("camp_fight", CAMP_FIGHT, &mut w.camp.fight),
        ("camp_loot", CAMP_LOOT, &mut w.camp.loot),
    ] {
        if let Some(v) = number(&doc, key) {
            *field = v.clamp(low, high);
        }
    }
    if let Some(names) = doc.get("use_names").and_then(toml::Value::as_str) {
        w.use_names = names.trim().to_owned();
    }
    if let Some(n) = doc.get("dead_ends").and_then(toml::Value::as_integer) {
        let n = n.clamp(0, i64::from(DEAD_ENDS_MOST));
        w.dead_ends = u32::try_from(n).unwrap_or(10);
    }
    let mut why = None;
    if let Some(c) = doc.get("coverage").and_then(toml::Value::as_str) {
        match Coverage::from_word(c) {
            Some(c) => w.coverage = c,
            None => {
                why = Some(format!(
                    "{FILE}: coverage is patrol, loops, everything, sweep or explore."
                ))
            }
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
            _ => why = Some(format!("{FILE}: the center needs a cell, x, y and z.")),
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
    if w.patrol_on_login {
        doc.insert("patrol_on_login".into(), true.into());
    }
    if w.patrol {
        doc.insert("patrol".into(), true.into());
    }
    if (w.arrive - WhereToHunt::default().arrive).abs() > f32::EPSILON {
        let metres = (f64::from(w.arrive) * 100.0).round() / 100.0;
        doc.insert("arrive".into(), metres.into());
    }
    let (mut set, mut usual) = (w.steering, Steering::default());
    for ((key, _, v), (_, _, was)) in steering_fields(&mut set)
        .into_iter()
        .zip(steering_fields(&mut usual))
    {
        if (*v - *was).abs() > f32::EPSILON {
            doc.insert(key.into(), hundredths(*v).into());
        }
    }
    if (w.post_portal - WhereToHunt::default().post_portal).abs() > f32::EPSILON {
        doc.insert("post_portal".into(), hundredths(w.post_portal).into());
    }
    if !w.closest_waypoint {
        doc.insert("closest_waypoint".into(), false.into());
    }
    if w.boost_nav {
        doc.insert("boost_nav".into(), true.into());
    }
    let usual = WhereToHunt::default();
    for (key, on, was) in [
        ("open_doors", w.open_doors, usual.open_doors),
        ("doors_on_path", w.doors_on_path, usual.doors_on_path),
        ("unlock_doors", w.unlock_doors, usual.unlock_doors),
        (
            "attack_through_doors",
            w.attack_through_doors,
            usual.attack_through_doors,
        ),
        ("avoid_floors", w.avoid_floors, usual.avoid_floors),
        ("traverse_traps", w.traverse_traps, usual.traverse_traps),
        (
            "follows_monsters",
            w.follows_monsters,
            usual.follows_monsters,
        ),
        ("follow_portals", w.follow_portals, usual.follow_portals),
        ("camp_fellows", w.camp.fellows, usual.camp.fellows),
    ] {
        if on != was {
            doc.insert(key.into(), on.into());
        }
    }
    for (key, v, was) in [
        ("door_range", w.door_range, usual.door_range),
        ("look_in", w.look_in, usual.look_in),
        ("sight", w.sight, usual.sight),
        ("wall_distance", w.wall_distance, usual.wall_distance),
        ("use_reach", w.use_reach, usual.use_reach),
        ("camp_empty", w.camp.empty, usual.camp.empty),
        ("camp_fight", w.camp.fight, usual.camp.fight),
        ("camp_loot", w.camp.loot, usual.camp.loot),
    ] {
        if (v - was).abs() > f32::EPSILON {
            doc.insert(key.into(), hundredths(v).into());
        }
    }
    if !w.use_names.trim().is_empty() {
        doc.insert("use_names".into(), w.use_names.trim().into());
    }
    if w.dead_ends != usual.dead_ends {
        doc.insert("dead_ends".into(), i64::from(w.dead_ends).into());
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

/// A place a route file names, as the engine takes it: in the dungeon cell a planned route keeps
/// beside the map coordinates, when it has one.
fn place_of(v: &Value) -> Option<Place> {
    let p = crate::places::from_value(v).ok()?;
    let place = super::inventory::place_of(&p);
    let cell = v
        .get("cell")
        .as_i64()
        .and_then(|c| u32::try_from(c).ok())
        .filter(|c| c & 0xFFFF >= 0x0100);
    Some(cell.map_or(place, |cell| {
        let (x, y, z) = place.global();
        let block = |b: u32| f32::from(u8::try_from(b & 0xFF).unwrap_or(0)) * 192.0;
        Place {
            cell,
            x: x - block(cell >> 24),
            y: y - block(cell >> 16),
            z,
        }
    }))
}

/// Where a step's object stands, as its route file kept it: none for a step written without one,
/// all zeros (`NavTargetPick.HasSpot`).
fn spot_of(v: &Value) -> Option<Place> {
    let (ns, ew) = (v.get("ns").as_f64(), v.get("ew").as_f64());
    if let (Some(ns), Some(ew)) = (ns, ew) {
        if !pyreal_automation::hunt::target_pick::has_spot(ns, ew) {
            return None;
        }
    }
    place_of(v)
}

/// A route value, as [`crate::navfile::parse`] reads one, as the engine's route named `name`.
///
/// # Errors
/// A follow route that names no one, or another with no points.
pub fn route_of(v: &Value, name: &str) -> Result<Route, String> {
    let kind = match v.get("kind").as_str() {
        Some("circular") => RouteKind::Circular,
        Some("linear") => RouteKind::Linear,
        Some("once") => RouteKind::Once,
        // RynthAi's follow-type route file: one character, followed (its `FollowTarget`).
        Some("follow") => {
            let target = v
                .get("target")
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_owned();
            if target.is_empty() {
                return Err(format!("{name} names no one to follow."));
            }
            let id = v
                .get("target_id")
                .as_i64()
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(0);
            return Ok(Route {
                name: name.to_owned(),
                kind: RouteKind::Follow,
                points: vec![Waypoint::Follow { name: target, id }],
            });
        }
        _ => return Err(format!("{name} is not a route.")),
    };
    let mut points = Vec::new();
    for p in v.get("points").as_list().unwrap_or_default() {
        let at = place_of(p.get("position"));
        let point = match (p.get("kind").as_str().unwrap_or_default(), at) {
            // A doorway the route maker lined up is walked tight (`NavPoint.Doorway`).
            ("point" | "checkpoint", Some(at)) if p.get("doorway").as_bool() == Some(true) => {
                Waypoint::Doorway(at)
            }
            ("point" | "checkpoint", Some(at)) => Waypoint::Walk(at),
            ("pause", _) => Waypoint::Pause(Duration::from_millis(
                u64::try_from(p.get("ms").as_i64().unwrap_or(0).clamp(0, 600_000)).unwrap_or(0),
            )),
            ("portal", Some(at)) => Waypoint::Portal {
                at,
                name: p.get("name").as_str().map_or_else(
                    || pyreal_automation::UNNAMED_PORTAL.to_owned(),
                    str::to_owned,
                ),
                spot: spot_of(p.get("exit")),
            },
            ("recall", _) => match p.get("spell").as_i64().and_then(|n| u32::try_from(n).ok()) {
                Some(spell) => Waypoint::Recall { spell, at },
                None => Waypoint::Other {
                    at,
                    what: "recall".into(),
                },
            },
            ("use_item", _) => Waypoint::UseItem {
                name: p.get("name").as_str().unwrap_or_default().to_owned(),
                at,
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
    // One with nothing to walk to is a route: metas hold ones that only talk to someone, use a
    // portal or cast a recall.
    if points.is_empty() {
        return Err(format!("{name} contains no points."));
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
    if !super::files::stays_inside(name) {
        return Err(format!(
            "No route named {name} was found in the routes folder."
        ));
    }
    let bytes = pyreal_client_runtime::platform::files::read(&dir.join(name))
        .map_err(|e| format!("{name} could not be read: {e}"))?;
    let (text, _) = super::loot_edit::decode(&bytes);
    let v = crate::navfile::parse(&text).map_err(|e| format!("{name}: {e}"))?;
    let shown = name.trim_end_matches(".nav");
    let mut route = route_of(&v, shown)?;
    // The doorway points of a route the route maker saved (`TickDunDoorways`).
    if let Some(line) = super::dun_sidecar::restore(dir, name, &bytes, &mut route) {
        cat_log!(info, "automation", LogCat::Navigation, "{line}");
    }
    Ok(Arc::new(route))
}

/// The route files in `dir`, by name: the top of the folder, then its subfolders' as
/// `Folder/Name.nav` (see [`super::files::navs::list`]).
#[must_use]
pub fn route_names(dir: &Path) -> Vec<String> {
    super::files::navs::list(dir)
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
                span: r.area.sqrt(),
            })
            .collect(),
        start: g.start,
    }
}

/// The hunt's options a script sets by name, with `automation.set_option` (lower case):
/// RynthAi's fence round the hunt (not kept), and Where to Hunt's outdoor settings and Hunt On
/// Login (kept, as the Auto-Combat tab sets them).
pub const OPTIONS: [&str; 7] = [
    "huntfence",
    "outdoorhuntradius",
    "outdoorhuntrange",
    "outdoorhuntroam",
    "outdoorhuntpick",
    "huntonlogin",
    "patrolonlogin",
];

/// What is said when the Hunt key starts the Dungeon Patrol in a dungeon, where RynthAi's hunt
/// names the patrol (`StartBlock.InDungeon`).
pub const HUNT_KEY_PATROLS: &str = "Hunt started Dungeon Patrol because you are in a dungeon.";
/// What is said when Hunt On Login starts it there.
pub const HUNT_ON_LOGIN_PATROLS: &str =
    "Hunt On Login started Dungeon Patrol because you logged in inside a dungeon.";
/// What is said when a hunt started outdoors ends in a dungeon (`StopHunt("went into a
/// dungeon")`).
pub const HUNT_WENT_INTO_DUNGEON: &str =
    "Outdoor Hunt stopped when you entered a dungeon. Select Hunt or Patrol to start Dungeon Patrol.";

/// What starts at login (RynthAi's `LoginAutoStart`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginStart {
    Nothing,
    Patrol,
    Hunt,
}

/// What starts at login: the one that is on, or with both on (a file edited by hand) the patrol
/// in a dungeon and the hunt outdoors (RynthAi's `LoginAutoStart.Choose`).
#[must_use]
pub const fn login_start(patrol_on_login: bool, hunt_on_login: bool, indoors: bool) -> LoginStart {
    match (patrol_on_login, hunt_on_login) {
        (true, true) if indoors => LoginStart::Patrol,
        (true, true) | (false, true) => LoginStart::Hunt,
        (true, false) => LoginStart::Patrol,
        (false, false) => LoginStart::Nothing,
    }
}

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
    const HOW: &str = "A fence is <x> <y> <radius> [walk], in global meters, or here <radius> \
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
        return Err(format!("A fence's radius is 1 to {RADIUS_MOST} meters."));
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
        .ok_or_else(|| format!("It is a number of meters, {lo} to {hi}."))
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
                    format!("Hunt Radius is {} meters.", w.radius)
                }
            }
            "outdoorhuntrange" => {
                w.range = metres_of(value, RANGE.0, RANGE.1)?;
                format!("Hunt Range is {} meters.", w.range)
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
                w.patrol_on_login &= !w.on_login;
                format!(
                    "Hunt On Login is {}.",
                    if w.on_login { "on" } else { "off" }
                )
            }
            "patrolonlogin" => {
                w.patrol_on_login = on_of(value)?;
                w.on_login &= !w.patrol_on_login;
                format!(
                    "Patrol On Login is {}.",
                    if w.patrol_on_login { "on" } else { "off" }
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

/// Where a walk to `to` goes. A place read from a route file's map coordinates names a land cell,
/// and a dungeon's floor reaches outside its own landblock's square, so that land cell is often a
/// neighbour's. With the character in a dungeon (`sealed`), or on the same landblock, the place is
/// taken to be indoors where the character is: in their landblock's space, planned from their cell.
#[must_use]
pub fn walk_target(
    here: Option<&pyreal_primitives::Position>,
    to: &Place,
    sealed: bool,
) -> pyreal_primitives::Position {
    let mut target = super::inventory::position_of(to);
    if let Some(h) = here {
        let same_block = h.cell.0 >> 16 == target.cell.0 >> 16;
        let land = crate::places::outdoors(target.cell);
        if (same_block || sealed) && !crate::places::outdoors(h.cell) && land {
            let off = pyreal_primitives::position::block_offset(h.cell, target.cell);
            target.frame.origin.x += off.x;
            target.frame.origin.y += off.y;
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
    fn login_starts_the_one_that_is_on_and_with_both_the_one_that_fits_the_place() {
        use super::{
            login_start,
            LoginStart::{Hunt, Nothing, Patrol},
        };
        for indoors in [false, true] {
            assert_eq!(login_start(false, false, indoors), Nothing);
            assert_eq!(login_start(true, false, indoors), Patrol);
            assert_eq!(login_start(false, true, indoors), Hunt);
        }
        assert_eq!(login_start(true, true, true), Patrol);
        assert_eq!(login_start(true, true, false), Hunt);
        assert!(is_option("PatrolOnLogin") && is_option("HuntOnLogin"));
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
            steering: pyreal_automation::Steering {
                stop_turn: 35.0,
                resume_turn: 8.0,
                dead_zone: 2.5,
                sweep: 3.0,
                lookahead: 6.0,
                turn_rate: 720.0,
            },
            post_portal: 1.25,
            closest_waypoint: false,
            boost_nav: true,
            on_login: true,
            patrol_on_login: true,
            patrol: true,
            open_doors: true,
            door_range: 12.5,
            doors_on_path: true,
            unlock_doors: true,
            attack_through_doors: false,
            dead_ends: 3,
            look_in: 25.0,
            sight: 45.0,
            avoid_floors: false,
            traverse_traps: true,
            wall_distance: 1.75,
            follows_monsters: false,
            follow_portals: false,
            use_names: "Crystal, Lever".into(),
            use_reach: 7.5,
            camp: super::CampSettings {
                empty: 12.0,
                fight: 0.0,
                loot: 9.5,
                fellows: false,
            },
        };
        let (back, why) = where_to_hunt(&where_to_hunt_toml(&w));
        assert_eq!(why, None);
        assert_eq!(back, w);
        // Use When Passing: off with no names, the reach kept to 1 to 20 yards.
        assert_eq!(
            where_to_hunt("").0.settings().use_names,
            Vec::<String>::new()
        );
        let s = where_to_hunt("use_names = \" Crystal ,, Lever \"\nuse_reach = 50").0;
        assert_eq!(s.settings().use_names, ["Crystal", "Lever"]);
        assert!((s.use_reach - 20.0).abs() < f32::EPSILON);
        // Camp starts as RynthAi's does and is kept to its window's bounds.
        let c = where_to_hunt("").0.camp;
        assert_eq!(
            (c.empty, c.fight, c.loot, c.fellows),
            (20.0, 25.0, 6.0, true)
        );
        let c = where_to_hunt("camp_empty = 1\ncamp_fight = 90\ncamp_loot = 0")
            .0
            .camp;
        assert_eq!((c.empty, c.fight, c.loot), (3.0, 60.0, 1.0));
        assert!(
            where_to_hunt("").0.follows_monsters,
            "Patrol Follows Monsters starts on"
        );
        assert!(
            where_to_hunt("").0.attack_through_doors,
            "Attack Through Doors starts on"
        );
        assert!(
            !where_to_hunt("radius = 60\n").0.unlock_doors
                && where_to_hunt("unlock_doors = true\n").0.unlock_doors,
            "Auto-Unlock Doors starts off, and one saved on stays on"
        );
        assert!(!where_to_hunt("").0.on_login, "Hunt On Login starts off");
        assert!(
            where_to_hunt("").0.follow_portals,
            "Follow Through Portals starts on, as RynthAi's follow"
        );
        assert!(
            !where_to_hunt("").0.patrol_on_login,
            "Patrol On Login starts off"
        );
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
        assert!((arrive("") - 1.5).abs() < f32::EPSILON, "RynthAi's");
        let steered = where_to_hunt(
            "stop_turn = 500
turn_rate = 1
post_portal = 99
",
        )
        .0;
        assert_eq!(
            (steered.steering.stop_turn, steered.steering.turn_rate),
            (90.0, 30.0)
        );
        assert!((steered.post_portal - 30.0).abs() < f32::EPSILON);
        assert!((arrive("arrive = 90\n") - 20.0).abs() < f32::EPSILON);
        assert!((arrive("arrive = 0\n") - 0.5).abs() < f32::EPSILON);
        let (_, why) = where_to_hunt("centre = { cell = 5 }\n");
        assert_eq!(
            why.as_deref(),
            Some("hunt.toml: the center needs a cell, x, y and z.")
        );
        let (w, why) = where_to_hunt("coverage = \"explore\"\n");
        assert_eq!(
            (w.coverage, why),
            (pyreal_automation::Coverage::Explore, None)
        );
        let (w, _) = where_to_hunt("coverage = \"everything\"\n");
        assert_eq!(w.coverage, pyreal_automation::Coverage::Everything);
        let (_, why) = where_to_hunt("coverage = \"all\"\n");
        assert_eq!(
            why.as_deref(),
            Some("hunt.toml: coverage is patrol, loops, everything, sweep or explore.")
        );
        let (w, why) = where_to_hunt("not toml");
        assert!(why.is_some());
        assert_eq!(w, WhereToHunt::default());
        assert_eq!(w.settings().revisit, Duration::from_secs(600));
        assert!((w.area().radius - 60.0).abs() < f32::EPSILON);
    }

    #[test]
    fn the_patrols_floors_and_walls_read_and_write_and_keep_rynthais_bounds() {
        // RynthAi's defaults, and nothing written for them.
        let usual = WhereToHunt::default();
        assert!(usual.avoid_floors);
        // 2.5 m since the floor map (2026-12-14); it was 1.0 m.
        assert!((usual.wall_distance - 2.5).abs() < f32::EPSILON);
        let text = where_to_hunt_toml(&usual);
        assert!(
            !text.contains("avoid_floors") && !text.contains("wall_distance"),
            "{text}"
        );
        // Changed, they are written and read back.
        let w = WhereToHunt {
            avoid_floors: false,
            wall_distance: 0.75,
            ..WhereToHunt::default()
        };
        let text = where_to_hunt_toml(&w);
        assert!(text.contains("avoid_floors = false"), "{text}");
        assert!(text.contains("wall_distance = 0.75"), "{text}");
        let (back, why) = where_to_hunt(&text);
        assert_eq!(why, None);
        assert_eq!(back, w);
        assert!(!back.settings().avoid_floors);
        assert!((back.settings().wall_distance - 0.75).abs() < f32::EPSILON);
        // Out of RynthAi's 0.5 to 4 metres (2 before the floor map, 2026-12-14), it is brought
        // into them.
        let walls = |text: &str| where_to_hunt(text).0.wall_distance;
        for (text, held) in [
            ("wall_distance = 9", 4.0),
            ("wall_distance = 0.1", 0.5),
            ("wall_distance = 1", 1.0),
            ("", 2.5),
        ] {
            assert!((walls(text) - held).abs() < f32::EPSILON, "{text}");
        }
        // The old default, 1.0 m, was never written, so a file that kept it comes in at the new
        // one; 1.0 m chosen since is written, and stays (RynthAi's `DunPatrolWallOneMetre`).
        let one = WhereToHunt {
            wall_distance: 1.0,
            ..WhereToHunt::default()
        };
        let text = where_to_hunt_toml(&one);
        assert!(text.contains("wall_distance = 1"), "{text}");
        assert!((walls(&text) - 1.0).abs() < f32::EPSILON, "{text}");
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
                Waypoint::Doorway(_) => "doorway".to_owned(),
                Waypoint::Pause(d) => format!("pause {}", d.as_millis()),
                Waypoint::Portal { name, .. } => format!("portal {name}"),
                Waypoint::Recall { spell, .. } => format!("recall {spell}"),
                Waypoint::UseItem { name, .. } => format!("item {name}"),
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
                Waypoint::Follow { name, .. } => format!("follow {name}"),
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
        // A follow route follows the character it names, as RynthAi's does; one with no point
        // to walk is no route.
        let f = crate::navfile::parse(
            "uTank2 NAV 1.2
3
Leader
1342177281
",
        )
        .expect("reads");
        let follow = route_of(&f, "Leader").expect("a follow route");
        assert_eq!(follow.kind, RouteKind::Follow);
        assert_eq!(
            follow.points,
            [Waypoint::Follow {
                name: "Leader".into(),
                id: 1_342_177_281
            }]
        );
        let p = crate::navfile::parse("uTank2 NAV 1.2\n4\n1\n3\n1\n2\n0\n0\n900\n").expect("reads");
        let waits = route_of(&p, "Waits").expect("a route");
        assert_eq!(waits.points, [Waypoint::Pause(Duration::from_millis(900))]);
        // The Training Academy metas' own: talk to someone, then say a line.
        let talk = "uTank2 NAV 1.2\n4\n2\n7\n1\n2\n0\n0\nJonathan\n37\nTrue\n1\n2\n0\n\
                    4\n1\n2\n0\n0\n/say hi\n";
        let talk = route_of(&crate::navfile::parse(talk).expect("reads"), "Talk").expect("a route");
        assert!(matches!(talk.points[0], Waypoint::Npc { .. }), "{talk:?}");
        let none = crate::navfile::parse("uTank2 NAV 1.2\n1\n0\n").expect("reads");
        assert_eq!(
            route_of(&none, "None"),
            Err("None contains no points.".into())
        );
    }

    /// A portal step keeps where its portal stands, the file's object place, to tell same-named
    /// portals apart (`NavTargetPick`); one written with none, or at 0, 0, has none.
    #[test]
    fn a_portal_point_keeps_its_portals_spot() {
        let all = "uTank2 NAV 1.2\n1\n3\n0\n1\n2\n0.01\n0\n1\n1\n2\n0\n0\n77\n6\n1\n2\n0\n0\nA Portal\n14\nFalse\n3\n4\n0.02\n";
        let r = route_of(&crate::navfile::parse(all).expect("reads"), "Spots").expect("a route");
        assert!(matches!(r.points[1], Waypoint::Portal { spot: None, .. }));
        let Waypoint::Portal { spot: Some(s), .. } = &r.points[2] else {
            panic!("a portal with a spot: {:?}", r.points[2]);
        };
        let at = super::super::inventory::position_of(s);
        let (ns, ew) = crate::places::coords(&at).expect("outdoors");
        assert!(
            (ns - 4.0).abs() < 1e-3 && (ew - 3.0).abs() < 1e-3,
            "{ns} {ew}"
        );
        let zero =
            "uTank2 NAV 1.2\n1\n2\n0\n1\n2\n0.01\n0\n6\n1\n2\n0\n0\nA Portal\n14\nFalse\n0\n0\n0\n";
        let r = route_of(&crate::navfile::parse(zero).expect("reads"), "Zero").expect("a route");
        assert!(matches!(r.points[1], Waypoint::Portal { spot: None, .. }));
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
        let to = walk_target(Some(&dungeon), &point, false);
        assert_eq!(to.cell, dungeon.cell);
        assert!((to.frame.origin.x - 50.0).abs() < f32::EPSILON);
        // Outdoors, or in another landblock, it stays as it is.
        let outside = crate::places::from_coords(42.0, 33.0, 0.0).expect("on the map");
        assert_eq!(
            walk_target(Some(&outside), &point, false).cell,
            CellId(0x01E3_0001)
        );
        let elsewhere = Position::new(CellId(0x01EE_0105), Frame::default());
        assert_eq!(
            walk_target(Some(&elsewhere), &point, false).cell,
            CellId(0x01E3_0001)
        );
    }

    #[test]
    fn a_dungeon_point_past_its_landblocks_square_is_walked_to_in_the_dungeon() {
        // Matron Hive East is landblock 6146 and its floor is south of that block's square, so a
        // point's map coordinates name a land cell of 6145.
        let dungeon = Position::new(
            CellId(0x6146_018C),
            Frame::new(Vec3::new(140.0, -172.0, 0.0), Quat::IDENTITY),
        );
        let point = Place {
            cell: 0x6145_0029,
            x: 121.2,
            y: 21.1,
            z: -6.0,
        };
        let to = walk_target(Some(&dungeon), &point, true);
        assert_eq!(to.cell, dungeon.cell);
        assert!((to.frame.origin.x - 121.2).abs() < 1e-3);
        assert!((to.frame.origin.y + 170.9).abs() < 1e-3);
        assert!((to.frame.origin.z + 6.0).abs() < 1e-3);
        // In a building a land cell next door is the land next door.
        assert_eq!(
            walk_target(Some(&dungeon), &point, false).cell,
            CellId(0x6145_0029)
        );
    }
}
