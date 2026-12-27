//! The waypoint: a place the player follows. A double click on the map sets it, as do `@way` in
//! chat, a place clicked in a chat line and a Journal page's Set Waypoint. While one is set the
//! radar's rim carries an arrow the way to it, the ground round the character a ring with an arrow
//! on it (as the Waypoints setting chooses) and how far it is beside the radar's arrow, and a Clear
//! Waypoint button stands under the radar. It clears itself once the player stands within
//! [`ARRIVED_METRES`] of it.
//!
//! Outdoors a pillar of light, the waypoint's beacon, stands at the waypoint itself, also while a
//! route or a journey is walked, whose own steps the arrows point to.
//!
//! The way is worked out from the game's coordinates, in a building's rooms too. A dungeon's
//! coordinates are not where it lies, so in a dungeon neither the radar's arrow nor the ring is
//! shown. Each
//! character keeps its own waypoint for each world, in a small file in the settings folder.
//! Exploration Mode has none: nothing sets, keeps or shows one there.

use std::path::{Path, PathBuf};

use pyreal_client_model::cmd::waypoint::{place_text, WaypointCommand};

use crate::art::Image;

/// A route's step and its count in a title that ends `(2/5)`, and the title before it.
fn route_step(title: &str) -> Option<(&str, u32, u32)> {
    let (stem, tail) = title.trim().rsplit_once(" (")?;
    let (step, of) = tail.strip_suffix(')')?.split_once('/')?;
    Some((stem, step.trim().parse().ok()?, of.trim().parse().ok()?))
}

/// The page with the next step of a route, with a place, after arriving at the step called
/// `arrived`: an Advocate's route pages are titled `To Fort Tethana (1/2)` and so on.
#[must_use]
pub fn next_route_page<'a>(
    pages: &'a [pyreal_client_contract::journal::JournalPage],
    arrived: &str,
) -> Option<&'a pyreal_client_contract::journal::JournalPage> {
    let (stem, step, of) = route_step(arrived)?;
    (step < of).then_some(())?;
    pages.iter().find(|p| {
        p.location_set
            && route_step(&p.title).is_some_and(|(s, n, o)| s == stem && n == step + 1 && o == of)
    })
}
/// A unit of the game's coordinates, in metres: ten landcells of 24.
pub const METRES_PER_UNIT: f64 = 240.0;

/// The game's coordinates' zero, in their units from the world's south-west corner.
const MAP_ZERO: f64 = 101.95;

/// How near the waypoint, in metres, the player has arrived and it clears. A place typed to a
/// tenth is only good to about 12 metres.
pub const ARRIVED_METRES: f64 = 10.0;

/// The ring's radius round the character, metres.
pub const RING_RADIUS: f32 = 1.6;

/// The arrow's colours: a warm gold in a dark edge, which reads on every ground.
pub const FILL: [u8; 3] = [255, 184, 40];
pub const EDGE: [u8; 3] = [20, 14, 6];

/// What the arrow's picture is kept under.
pub const ARROW_KEY: &str = "waypoint.arrow";

/// What the glow under the radar's chevron is kept under.
pub const GLOW_KEY: &str = "waypoint.glow";

/// The arrow's picture's side, in its pixels.
const ARROW_SIDE: u32 = 64;

/// Where the navigation arrows are drawn besides the Navigation card: Navigation on Radar and
/// Navigation on Character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WaypointStyle {
    Radar,
    OnCharacter,
    #[default]
    Both,
    Neither,
}

impl WaypointStyle {
    /// Every style.
    pub const ALL: [Self; 4] = [Self::Radar, Self::OnCharacter, Self::Both, Self::Neither];

    /// The style with the radar's arrow and the ring round the character as given.
    #[must_use]
    pub const fn of(radar: bool, character: bool) -> Self {
        match (radar, character) {
            (true, true) => Self::Both,
            (true, false) => Self::Radar,
            (false, true) => Self::OnCharacter,
            (false, false) => Self::Neither,
        }
    }

    /// Its word in the settings file.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Radar => "radar",
            Self::OnCharacter => "character",
            Self::Both => "both",
            Self::Neither => "none",
        }
    }

    /// The style a settings file's word names.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.word() == word.trim())
    }

    /// Whether the radar carries the arrow.
    #[must_use]
    pub const fn on_radar(self) -> bool {
        matches!(self, Self::Radar | Self::Both)
    }

    /// Whether the ground round the character carries the ring.
    #[must_use]
    pub const fn on_character(self) -> bool {
        matches!(self, Self::OnCharacter | Self::Both)
    }
}

/// The light standing at the waypoint outdoors: the Waypoint Beacon setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BeaconStyle {
    Off,
    #[default]
    Spiral,
    Pillar,
}

impl BeaconStyle {
    /// Every style, as the settings list them.
    pub const ALL: [Self; 3] = [Self::Off, Self::Spiral, Self::Pillar];

    /// Its name in the settings.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Spiral => "Spiral",
            Self::Pillar => "Pillar",
        }
    }

    /// Its word in the settings file.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Spiral => "spiral",
            Self::Pillar => "pillar",
        }
    }

    /// The style a settings file's word names.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.word() == word.trim())
    }
}

/// Where the navigation arrows point, the Navigation card's compass, the radar's arrow and the ring
/// round the character alike: the step of a route automation walks, else the waypoint. Its way from where the character stands, radians clockwise from north, and how
/// far, metres.
#[must_use]
pub fn target(
    route: Option<&crate::nav_marks::NavCard>,
    state: &crate::ui::game::GameState,
    waypoint: Option<&Waypoint>,
) -> Option<(f32, f64)> {
    if let Some((bearing, metres)) = route.and_then(|c| c.bearing.zip(c.metres)) {
        return Some((bearing, f64::from(metres)));
    }
    let here = state.here?;
    waypoint.map(|w| w.way_from(here))
}

/// A place to follow: north and east in the game's coordinates (south and west negative), and
/// its name when it has one.
#[derive(Debug, Clone, PartialEq)]
pub struct Waypoint {
    pub ns: f64,
    pub ew: f64,
    pub name: Option<String>,
}

impl Waypoint {
    /// Its name, or its place when it has none.
    #[must_use]
    pub fn label(&self) -> String {
        self.name
            .clone()
            .unwrap_or_else(|| place_text(self.ns, self.ew))
    }

    /// The way to it from `here` (`ns`, `ew`), in radians clockwise from north, and how far, in
    /// metres.
    #[must_use]
    pub fn way_from(&self, here: (f64, f64)) -> (f32, f64) {
        let north = (self.ns - here.0) * METRES_PER_UNIT;
        let east = (self.ew - here.1) * METRES_PER_UNIT;
        #[allow(clippy::cast_possible_truncation)] // LINT-OK: an angle.
        let bearing = pyreal_primitives::num::math::atan2(east, north) as f32;
        (bearing, pyreal_primitives::num::math::hypot(north, east))
    }
}

impl Waypoint {
    /// Its beacon in `style`: its landblock and the metres into it. `None` off the map or with the
    /// beacon off.
    #[must_use]
    pub fn beacon(
        &self,
        style: BeaconStyle,
    ) -> Option<pyreal_client_contract::overlay::WaypointBeacon> {
        if style == BeaconStyle::Off {
            return None;
        }
        // A landblock and the metres into it, as `cmd::waypoint::place_at` reads them back.
        let split = |v: f64| {
            let metres = (v + MAP_ZERO) * METRES_PER_UNIT;
            let block = (metres / 192.0).floor();
            if !(0.0..255.0).contains(&block) {
                return None;
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            // LINT-OK: 0 to 254, and metres into a block.
            Some((block as u32, (metres - block * 192.0) as f32))
        };
        let ((bx, x), (by, y)) = (split(self.ew)?, split(self.ns)?);
        Some(pyreal_client_contract::overlay::WaypointBeacon {
            cell: bx << 24 | by << 16,
            x,
            y,
            spiral: style == BeaconStyle::Spiral,
        })
    }
}

/// Whether the player stands outdoors, in no dungeon or building.
#[must_use]
pub fn outdoors(state: &crate::ui::game::GameState) -> bool {
    !state.in_dungeon && state.cell.is_none_or(|c| c & 0xFFFF < 0x100)
}

/// How distances are told: metres and kilometres, or feet and miles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Units {
    #[default]
    Metric,
    Imperial,
}

impl Units {
    pub const ALL: [Self; 2] = [Self::Metric, Self::Imperial];

    /// Its name in Settings.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Metric => "Metric",
            Self::Imperial => "Imperial",
        }
    }

    /// Its word in the settings file.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Metric => "metric",
            Self::Imperial => "imperial",
        }
    }

    /// The units a settings file's word names.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|u| u.word() == word.trim())
    }
}

/// The settings file's key for the units.
pub const UNITS_KEY: &str = "distance-units";

thread_local! {
    static UNITS: std::cell::Cell<Units> = const { std::cell::Cell::new(Units::Metric) };
}

/// Tell distances on this thread in `units` from now: the interface's setting, each frame.
pub fn use_units(units: Units) {
    UNITS.with(|u| u.set(units));
}

/// The units distances are told in on this thread.
#[must_use]
pub fn units() -> Units {
    UNITS.with(std::cell::Cell::get)
}

/// `metres` as a distance is read in the interface's units ([`use_units`]).
#[must_use]
pub fn distance_text(metres: f64) -> String {
    distance_in(metres, units())
}

/// `metres` as a distance is read in `units`: metres to a kilometre, then kilometres to a tenth; or
/// feet to a thousand, then miles to a tenth.
#[must_use]
pub fn distance_in(metres: f64, units: Units) -> String {
    match units {
        Units::Metric if metres < 1000.0 => format!("{metres:.0} m"),
        Units::Metric => format!("{:.1} km", metres / 1000.0),
        Units::Imperial => {
            let feet = metres / 0.3048;
            if feet < 1000.0 {
                format!("{feet:.0} ft")
            } else {
                format!("{:.1} mi", metres / 1609.344)
            }
        }
    }
}

/// The compass point nearest `bearing` (radians clockwise from north): "north", "north-east".
#[must_use]
pub fn compass_word(bearing: f32) -> &'static str {
    const WORDS: [&str; 8] = [
        "north",
        "north-east",
        "east",
        "south-east",
        "south",
        "south-west",
        "west",
        "north-west",
    ];
    let eighth = (bearing / std::f32::consts::FRAC_PI_4).round();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: 0 to 7.
    let at = (eighth.rem_euclid(8.0) as usize) % 8;
    WORDS[at]
}

/// What `@way` answers in Exploration Mode.
pub const NONE_EXPLORING: &str = "Exploration Mode has no waypoints.";

/// The waypoint followed, and the file it is kept in.
#[derive(Debug, Default)]
pub struct Waypoints {
    /// The waypoint followed, if any.
    pub active: Option<Waypoint>,
    /// Where the player's corpses lie, kept beside the waypoint.
    pub corpse: crate::ui::corpse::CorpseMarker,
    /// Who it was read for, and its file.
    kept_for: Option<String>,
    path: Option<PathBuf>,
    /// Exploration Mode is up, where no waypoint is set or shown.
    exploring: bool,
    /// The player has been further than [`ARRIVED_METRES`] from the waypoint since it was set
    /// or read, so one set where the player stands waits for them to leave and come back.
    left: bool,
}

impl Waypoints {
    /// The waypoint kept for `who`, a character in a world, read from its file in `dir` once,
    /// when `who` changes. Nothing is read for nobody.
    pub fn load_for(&mut self, dir: Option<&Path>, who: &str) {
        if who.is_empty() || self.kept_for.as_deref() == Some(who) {
            return;
        }
        self.exploring = false;
        self.left = false;
        self.path = dir.map(|d| d.join(file_name(who)));
        self.active = self
            .path
            .as_ref()
            .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok())
            .and_then(|t| parse(&t));
        self.corpse.load_for(dir, who);
        self.kept_for = Some(who.to_owned());
    }

    /// Exploration Mode: no waypoint or corpse is followed, kept or set. The world's stay in
    /// their files and are read again once the player is back in it.
    pub fn explore(&mut self) {
        if !self.exploring {
            *self = Self {
                exploring: true,
                ..Self::default()
            };
        }
    }

    /// Whether Exploration Mode is up, where no waypoint can be set.
    #[must_use]
    pub const fn exploring(&self) -> bool {
        self.exploring
    }

    /// Follow `waypoint` from now on, and keep it. Nothing is set in Exploration Mode.
    pub fn set(&mut self, waypoint: Waypoint) {
        if self.exploring {
            return;
        }
        self.active = Some(waypoint);
        self.left = false;
        self.save();
    }

    /// Follow no waypoint, and keep none.
    pub fn clear(&mut self) {
        self.active = None;
        self.save();
    }

    /// Carry out a typed `@way`, answering with the line to print.
    pub fn command(&mut self, command: WaypointCommand) -> String {
        match command {
            WaypointCommand::Show => match &self.active {
                Some(w) => match &w.name {
                    Some(name) => format!(
                        "The current waypoint is {name} at {}.",
                        place_text(w.ns, w.ew)
                    ),
                    None => format!("The current waypoint is at {}.", place_text(w.ns, w.ew)),
                },
                None => "No waypoint set.".to_owned(),
            },
            WaypointCommand::Set { .. } if self.exploring => NONE_EXPLORING.to_owned(),
            WaypointCommand::Set { ns, ew, name } => {
                let w = Waypoint { ns, ew, name };
                let answer = format!("Waypoint set to {}.", set_text(&w));
                self.set(w);
                answer
            }
            // Navigate's, answered by `Windows::travel_command`.
            WaypointCommand::Travel(_) => String::new(),
            WaypointCommand::Clear => {
                let was = self.active.is_some();
                self.clear();
                if was {
                    "Waypoint cleared.".to_owned()
                } else {
                    "No waypoint set.".to_owned()
                }
            }
        }
    }

    /// Whether the player at `here` has arrived at the waypoint, which clears it then. A
    /// waypoint the player has not yet left is not arrived at.
    pub fn arrive(&mut self, here: (f64, f64)) -> Option<Waypoint> {
        let near = self
            .active
            .as_ref()
            .is_some_and(|w| w.way_from(here).1 <= ARRIVED_METRES);
        if !near {
            self.left = true;
            return None;
        }
        if !self.left {
            return None;
        }
        let w = self.active.take();
        self.save();
        w
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let done = match &self.active {
            Some(w) => std::fs::write(path, to_text(w)),
            None if path.exists() => std::fs::remove_file(path),
            None => Ok(()),
        };
        if let Err(e) = done {
            tracing::warn!("the waypoint was not kept: {e}");
        }
    }
}

/// How a set waypoint is named in a line: its name and place, or its place.
#[must_use]
pub fn set_text(w: &Waypoint) -> String {
    match &w.name {
        Some(name) => format!("{name} at {}", place_text(w.ns, w.ew)),
        None => place_text(w.ns, w.ew),
    }
}

/// The waypoint or a place as Share Location puts it on the chat line: plain text any client reads, its
/// place written as the game writes one so it is a link in this one.
#[must_use]
pub fn share_text(w: &Waypoint) -> String {
    let place = place_text(w.ns, w.ew).replacen(' ', ", ", 1);
    match &w.name {
        Some(name) => format!("{name} at {place}"),
        None => place,
    }
}

/// The file, in the settings folder, the waypoint kept for `who` is in.
#[must_use]
pub fn file_name(who: &str) -> String {
    let safe: String = who
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("horizon-waypoint-{safe}.txt")
}

/// A waypoint's file: `ns=`, `ew=` and `name=` lines.
#[must_use]
pub fn to_text(w: &Waypoint) -> String {
    let mut text = format!("ns={}\new={}\n", w.ns, w.ew);
    if let Some(name) = &w.name {
        text.push_str(&format!("name={}\n", name.replace('\n', " ")));
    }
    text
}

/// The waypoint a file holds; `None` for one that names no place.
#[must_use]
pub fn parse(text: &str) -> Option<Waypoint> {
    let (mut ns, mut ew, mut name) = (None, None, None);
    for line in text.lines() {
        match line.split_once('=') {
            Some(("ns", v)) => ns = v.trim().parse::<f64>().ok().filter(|v| v.is_finite()),
            Some(("ew", v)) => ew = v.trim().parse::<f64>().ok().filter(|v| v.is_finite()),
            Some(("name", v)) if !v.trim().is_empty() => name = Some(v.trim().to_owned()),
            _ => {}
        }
    }
    Some(Waypoint {
        ns: ns?,
        ew: ew?,
        name,
    })
}

/// The arrow's picture: a gold arrowhead in a dark edge, pointing straight up, its tip at the
/// middle of the top edge.
#[must_use]
pub fn arrow_image() -> Image {
    const SHAPE: [(f32, f32); 4] = [(32.0, 3.0), (58.0, 60.0), (32.0, 46.0), (6.0, 60.0)];
    let side = ARROW_SIDE as usize;
    let mut bgra = vec![0; side * side * 4];
    for (i, px) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: within the picture's few pixels.
        let d = edge_distance(&SHAPE, (i % side) as f32 + 0.5, (i / side) as f32 + 0.5);
        let fill = ((-d - 3.5) + 0.5).clamp(0.0, 1.0);
        let cover = (0.5 - d).clamp(0.0, 1.0);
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
            mix(EDGE[2], FILL[2]),
            mix(EDGE[1], FILL[1]),
            mix(EDGE[0], FILL[0]),
            (cover * 255.0) as u8,
        ]);
    }
    Image {
        width: ARROW_SIDE,
        height: ARROW_SIDE,
        bgra,
    }
}

/// The glow's picture: the arrow's gold, soft from its middle out to nothing at its edge.
#[must_use]
pub fn glow_image() -> Image {
    let side = ARROW_SIDE as usize;
    let mut bgra = vec![0; side * side * 4];
    #[allow(clippy::cast_precision_loss)] // LINT-OK: within the picture's few pixels.
    let half = side as f32 / 2.0;
    for (i, px) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: within the picture's few pixels.
        let (x, y) = (
            (i % side) as f32 + 0.5 - half,
            (i / side) as f32 + 0.5 - half,
        );
        let r = ((x * x + y * y).sqrt() / half).min(1.0);
        let a = (1.0 - r) * (1.0 - r);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: a coverage in 0..1 scaled to a byte.
        px.copy_from_slice(&[FILL[2], FILL[1], FILL[0], (a * 255.0) as u8]);
    }
    Image {
        width: ARROW_SIDE,
        height: ARROW_SIDE,
        bgra,
    }
}

/// The arrow's tip in its picture, as a share of its side from the top.
pub const ARROW_TIP: f32 = 3.0 / 64.0;

/// How far `(x, y)` stands from the edge of the polygon `shape`, negative inside.
pub(crate) fn edge_distance(shape: &[(f32, f32)], x: f32, y: f32) -> f32 {
    let mut nearest = f32::MAX;
    let mut inside = false;
    for (i, &(ax, ay)) in shape.iter().enumerate() {
        let (bx, by) = shape[(i + 1) % shape.len()];
        let (dx, dy) = (bx - ax, by - ay);
        let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        let (ox, oy) = (x - ax - t * dx, y - ay - t * dy);
        nearest = nearest.min(ox * ox + oy * oy);
        if (ay > y) != (by > y) && x < ax + (y - ay) / dy * dx {
            inside = !inside;
        }
    }
    let d = nearest.sqrt();
    if inside {
        -d
    } else {
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_radar_glow_is_gold_at_its_middle_and_clear_at_its_edges() {
        let g = glow_image();
        let side = g.width as usize;
        let alpha = |x: usize, y: usize| g.bgra[(y * side + x) * 4 + 3];
        let middle = (side / 2) * side + side / 2;
        assert_eq!(
            &g.bgra[middle * 4..middle * 4 + 3],
            &[FILL[2], FILL[1], FILL[0]]
        );
        assert!(alpha(side / 2, side / 2) > 220);
        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(side / 2, 0), 0);
    }

    #[test]
    fn a_waypoint_s_way_is_clockwise_from_north_and_its_distance_in_metres() {
        let w = Waypoint {
            ns: 42.0,
            ew: 34.0,
            name: None,
        };
        let (north, d) = w.way_from((41.0, 34.0));
        assert!(north.abs() < 1e-6 && (d - 240.0).abs() < 1e-9);
        let (east, _) = w.way_from((42.0, 33.0));
        assert!((east - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        let (south_west, _) = w.way_from((43.0, 35.0));
        assert!((south_west + 3.0 * std::f32::consts::FRAC_PI_4).abs() < 1e-6);
        assert_eq!(distance_text(437.4), "437 m");
        assert_eq!(distance_text(1260.0), "1.3 km");
        assert_eq!(distance_in(18.0, Units::Imperial), "59 ft");
        assert_eq!(distance_in(2414.0, Units::Imperial), "1.5 mi");
        use_units(Units::Imperial);
        assert_eq!(distance_text(9.144), "30 ft");
        use_units(Units::Metric);
        assert_eq!(compass_word(south_west), "south-west");
        assert_eq!(compass_word(3.1), "south");
        assert_eq!(compass_word(-0.2), "north");
    }

    #[test]
    fn a_waypoint_s_beacon_stands_where_its_coordinates_read() {
        let (ns, ew) = pyreal_client_model::cmd::waypoint::place_at(0xA9B4_0031, 84.0, 7.5);
        let at = |ns, ew| Waypoint { ns, ew, name: None }.beacon(BeaconStyle::Pillar);
        let b = at(ns, ew).expect("on the map");
        assert_eq!(b.cell, 0xA9B4_0000);
        assert!(
            (b.x - 84.0).abs() < 0.01 && (b.y - 7.5).abs() < 0.01,
            "{b:?}"
        );
        assert!(!b.spiral);
        let here = Waypoint { ns, ew, name: None };
        assert!(here.beacon(BeaconStyle::Spiral).expect("on the map").spiral);
        assert_eq!(here.beacon(BeaconStyle::Off), None);
        assert_eq!(at(-102.0, 0.0), None);
        assert_eq!(at(0.0, 102.1), None);
    }

    #[test]
    fn a_waypoint_is_kept_per_character_and_cleared_on_arrival() {
        let dir = std::env::temp_dir().join(format!("pyreal-waypoint-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut w = Waypoints::default();
        w.load_for(Some(&dir), "127.0.0.1:9000|Ardent");
        assert_eq!(w.active, None);
        let answer = w.command(WaypointCommand::Set {
            ns: 41.6,
            ew: 33.9,
            name: Some("The well".into()),
        });
        assert_eq!(answer, "Waypoint set to The well at 41.6N 33.9E.");
        // Another character keeps its own, and coming back reads the first's from its file.
        let mut other = Waypoints::default();
        other.load_for(Some(&dir), "127.0.0.1:9000|Bram");
        assert_eq!(other.active, None);
        let mut again = Waypoints::default();
        again.load_for(Some(&dir), "127.0.0.1:9000|Ardent");
        assert_eq!(again.active, w.active);
        // Ten metres off it has not arrived; within them it has, and the file goes.
        assert!(again
            .arrive((41.6 - 11.0 / METRES_PER_UNIT, 33.9))
            .is_none());
        let arrived = again.arrive((41.6 - 9.0 / METRES_PER_UNIT, 33.9));
        assert_eq!(arrived.map(|a| a.label()), Some("The well".to_owned()));
        assert!(!dir.join(file_name("127.0.0.1:9000|Ardent")).exists());
        assert_eq!(again.command(WaypointCommand::Show), "No waypoint set.");
        assert_eq!(parse("ns=1\nname=x\n"), None, "no east");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_waypoint_set_where_the_player_stands_waits_for_them_to_leave_and_come_back() {
        let mut w = Waypoints::default();
        let here = (41.6, 33.9);
        w.command(WaypointCommand::Set {
            ns: here.0,
            ew: here.1,
            name: None,
        });
        for _ in 0..3 {
            assert!(w.arrive(here).is_none());
        }
        assert!(w.active.is_some());
        assert!(w
            .arrive((here.0 - 11.0 / METRES_PER_UNIT, here.1))
            .is_none());
        assert!(w.arrive((here.0 - 9.0 / METRES_PER_UNIT, here.1)).is_some());
        assert_eq!(w.active, None);
        // A new one waits again, though the last was left.
        w.set(Waypoint {
            ns: here.0,
            ew: here.1,
            name: None,
        });
        assert!(w.arrive(here).is_none());
    }

    #[test]
    fn the_waypoints_setting_reads_its_words_and_says_where_each_arrow_is() {
        for s in WaypointStyle::ALL {
            assert_eq!(WaypointStyle::from_word(s.word()), Some(s));
        }
        assert_eq!(WaypointStyle::default(), WaypointStyle::Both);
        assert!(WaypointStyle::Radar.on_radar() && !WaypointStyle::Radar.on_character());
        assert!(!WaypointStyle::OnCharacter.on_radar());
        assert!(WaypointStyle::Both.on_radar() && WaypointStyle::Both.on_character());
    }

    #[test]
    fn arriving_at_a_route_s_step_finds_the_next_step_s_page() {
        use pyreal_client_contract::journal::JournalPage;
        let step = |title: &str, placed: bool| JournalPage {
            title: title.into(),
            location_set: placed,
            ns: 42.3,
            ew: -33.3,
            ..JournalPage::default()
        };
        let pages = [
            step("To Fort Tethana (1/3)", true),
            step("To Fort Tethana (2/3)", true),
            step("To Fort Tethana (3/3)", false),
            step("To Yaraq (2/3)", true),
        ];
        let next = |arrived| next_route_page(&pages, arrived).map(|p| p.title.as_str());
        assert_eq!(next("To Fort Tethana (1/3)"), Some("To Fort Tethana (2/3)"));
        assert_eq!(
            next("To Fort Tethana (2/3)"),
            None,
            "the last step has no place"
        );
        assert_eq!(next("To Fort Tethana (3/3)"), None);
        assert_eq!(next("The well"), None);
    }
}
