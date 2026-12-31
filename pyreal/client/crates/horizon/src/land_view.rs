//! RynthSuite's views of the land a character can't cross, drawn on the ground through
//! [`pyreal_client_contract::overlay::LandShade`]: RynthVision's Unclimbable Slopes and Impassable
//! Water, with Pyreal's own overlay of the trap zones and lava and acid floors navigation keeps
//! out of, and RynthNav's Navmesh View (walkable ground in green, the rest in red). What is
//! shown and in what colour is RynthSuite's; the kinds come from the original land.

use pyreal_client_contract::overlay::{LandShade, LAND_FLOORS, LAND_TRAPS};

/// The settings file's keys.
pub const SLOPES_KEY: &str = "rynth-vision-slopes";
pub const WATER_KEY: &str = "rynth-vision-water";
pub const TRAPS_KEY: &str = "rynth-vision-traps";
pub const LOOK_KEY: &str = "rynth-vision-overlay-look";
/// One switch for the three overlays and their look, before each had its own: read, not written.
pub const TERRAIN_KEY: &str = "rynth-terrain-passability";
pub const MESH_KEY: &str = "rynth-navmesh";
pub const FLOOR_KEY: &str = "rynth-navmesh-floor";
pub const WALLS_KEY: &str = "rynth-navmesh-walls";
pub const RADIUS_KEY: &str = "rynth-navmesh-radius";
pub const DETAIL_KEY: &str = "rynth-navmesh-detail";

/// RynthNav's Mesh Radius range and default, metres, and its Mesh Detail's, triangles.
pub const RADIUS_RANGE: (f32, f32) = (10.0, 150.0);
pub const DEFAULT_RADIUS: f32 = 40.0;
pub const DETAIL_RANGE: (f32, f32) = (200.0, 7000.0);
pub const DEFAULT_DETAIL: u32 = 3000;

/// RynthVision's colours (`VisionSettings.SlopeColorArgb`, `WaterColorArgb`) at half their
/// opacity, as the developer asked, `0xAARRGGBB`.
pub const STEEP: u32 = 0x30FF_2020;
pub const WATER: u32 = 0x3000_60FF;
/// The trap zones' purple at the same opacity: bluer than the steep ground's red and redder than
/// the water's blue, and lighter than either, so it reads on dark dungeon floors.
pub const TRAP: u32 = 0x30B0_40FF;
/// RynthNav's (`NavMeshView.DefaultFloorColor`, `DefaultWallColor`), likewise halved.
pub const MESH_FLOOR: u32 = 0x1D30_E060;
pub const MESH_WALL: u32 = 0x3CFF_3A2A;
/// How opaque the rim of ground that can't be crossed is drawn.
pub const OUTLINE: f32 = 0.375;
/// How far the overlays reach with the navmesh off, metres, and their triangles: the farthest the
/// ground's grid reaches.
pub const TERRAIN_RADIUS: f32 = 150.0;
pub const TERRAIN_DETAIL: usize = 7000;
/// How strongly Subtle draws the overlays, as a share of Visible.
pub const SUBTLE: f32 = 0.2;
/// Subtle's rim: how opaque (70% of Visible's), and metres between its dots.
pub const SUBTLE_OUTLINE: f32 = OUTLINE * 0.7;
pub const SUBTLE_DOTS: f32 = 0.8;

/// How strongly the overlays are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Strength {
    Subtle,
    #[default]
    Visible,
}

impl Strength {
    /// In the settings window's order.
    pub const ALL: [Self; 2] = [Self::Subtle, Self::Visible];

    /// The settings file's word.
    #[must_use]
    pub fn parse(value: &str) -> Self {
        if value.trim().eq_ignore_ascii_case("subtle") {
            Self::Subtle
        } else {
            Self::Visible
        }
    }

    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Subtle => "subtle",
            Self::Visible => "visible",
        }
    }

    /// Its place in the settings window's list.
    #[must_use]
    pub const fn pick(self) -> usize {
        self as usize
    }

    /// The level at `pick` in the settings window's list; Visible past its end.
    #[must_use]
    pub fn from_pick(pick: usize) -> Self {
        Self::ALL.get(pick).copied().unwrap_or_default()
    }

    /// Its colours' opacity as a share of Visible's.
    #[must_use]
    pub const fn share(self) -> f32 {
        match self {
            Self::Subtle => SUBTLE,
            Self::Visible => 1.0,
        }
    }

    /// Its rim's opacity and the metres between its dots (0 solid).
    #[must_use]
    pub const fn rim(self) -> (f32, f32) {
        match self {
            Self::Subtle => (SUBTLE_OUTLINE, SUBTLE_DOTS),
            Self::Visible => (OUTLINE, 0.0),
        }
    }
}

/// `colour` (`0xAARRGGBB`) with its alpha scaled by `strength`.
fn faded(colour: u32, strength: f32) -> u32 {
    // LINT-OK: an alpha byte scaled by 0 to 1 stays a byte.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let a = (f32::from((colour >> 24) as u8) * strength.clamp(0.0, 1.0)).round() as u32;
    (a << 24) | (colour & 0x00FF_FFFF)
}

/// The switches and sizes, all off until RynthSuite turns them on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// RynthVision's Unclimbable Slopes and Impassable Water, and Pyreal's traps and hazard floors.
    pub slopes: bool,
    pub water: bool,
    pub traps: bool,
    pub look: Strength,
    /// RynthNav's Show Navmesh, Green Floor and Red Walls.
    pub mesh: bool,
    pub floor: bool,
    pub walls: bool,
    /// Metres.
    pub radius: f32,
    /// Triangles.
    pub detail: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            slopes: false,
            water: false,
            traps: false,
            look: Strength::Visible,
            mesh: false,
            floor: true,
            walls: true,
            radius: DEFAULT_RADIUS,
            detail: DEFAULT_DETAIL,
        }
    }
}

impl Settings {
    /// Take the settings file's line `key` = `value` when it is one of these; whether it was.
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        match key {
            SLOPES_KEY => self.slopes = crate::options::parse_switch(value),
            WATER_KEY => self.water = crate::options::parse_switch(value),
            TRAPS_KEY => self.traps = crate::options::parse_switch(value),
            LOOK_KEY => self.look = Strength::parse(value),
            TERRAIN_KEY => {
                let word = value.trim().to_ascii_lowercase();
                let on = matches!(word.as_str(), "subtle" | "visible")
                    || crate::options::parse_switch(&word);
                (self.slopes, self.water, self.traps) = (on, on, on);
                self.look = Strength::parse(&word);
            }
            MESH_KEY => self.mesh = crate::options::parse_switch(value),
            FLOOR_KEY => self.floor = crate::options::parse_switch(value),
            WALLS_KEY => self.walls = crate::options::parse_switch(value),
            RADIUS_KEY => {
                if let Some(m) = crate::options::parse_in(value, RADIUS_RANGE) {
                    self.radius = m.round();
                }
            }
            DETAIL_KEY => {
                if let Some(n) = crate::options::parse_in(value, DETAIL_RANGE) {
                    // LINT-OK: held to 200..=7000 above.
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    {
                        self.detail = n.round() as u32;
                    }
                }
            }
            _ => return false,
        }
        true
    }

    /// The settings file's lines for them.
    #[must_use]
    pub fn to_text(&self) -> String {
        format!(
            "{SLOPES_KEY}={}\n{WATER_KEY}={}\n{TRAPS_KEY}={}\n{LOOK_KEY}={}\n{MESH_KEY}={}\n\
             {FLOOR_KEY}={}\n{WALLS_KEY}={}\n{RADIUS_KEY}={}\n{DETAIL_KEY}={}\n",
            self.slopes,
            self.water,
            self.traps,
            self.look.word(),
            self.mesh,
            self.floor,
            self.walls,
            self.radius,
            self.detail
        )
    }

    /// What to colour on the ground; `None` while nothing is on, or the navmesh is on with
    /// nothing in it to draw.
    #[must_use]
    pub fn shade(&self) -> Option<LandShade> {
        let mesh = |on: bool, colour: u32| if self.mesh && on { colour } else { 0 };
        let floor = mesh(self.floor, MESH_FLOOR);
        let share = self.look.share();
        // An overlay's own colour, or the navmesh's wall where the overlay is off.
        let kind = |on: bool, colour: u32| {
            if on {
                faded(colour, share)
            } else {
                mesh(self.walls, MESH_WALL)
            }
        };
        let steep = kind(self.slopes, STEEP);
        let water = kind(self.water, WATER);
        let trap = if self.traps { faded(TRAP, share) } else { 0 };
        let (outline, dots) = if self.slopes || self.water || self.traps {
            self.look.rim()
        } else {
            (OUTLINE, 0.0)
        };
        if [floor, steep, water, trap].iter().all(|c| c >> 24 == 0) {
            return None;
        }
        let (radius, most) = if self.mesh {
            (self.radius, self.detail as usize)
        } else {
            (TERRAIN_RADIUS, TERRAIN_DETAIL)
        };
        Some(LandShade {
            radius,
            most,
            floor,
            wade: 0,
            steep,
            water,
            outline,
            dots,
            trap,
            traps: [None; LAND_TRAPS],
            floors: [None; LAND_FLOORS],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(look: Strength) -> Settings {
        Settings {
            slopes: true,
            water: true,
            traps: true,
            look,
            ..Settings::default()
        }
    }

    fn alpha(c: u32) -> f32 {
        f32::from((c >> 24) as u8)
    }

    #[test]
    fn nothing_is_drawn_until_a_view_is_turned_on() {
        let s = Settings::default();
        assert!(s.shade().is_none());
        let mesh_bare = Settings {
            mesh: true,
            floor: false,
            walls: false,
            ..s
        };
        assert!(mesh_bare.shade().is_none());
    }

    #[test]
    fn each_overlay_is_drawn_alone_in_its_own_colour() {
        let off = Settings::default();
        let kinds = |s: Settings| {
            let l = s.shade().expect("on");
            assert_eq!((l.floor, l.radius), (0, TERRAIN_RADIUS));
            (l.steep, l.water, l.trap)
        };
        assert_eq!(
            kinds(Settings {
                slopes: true,
                ..off
            }),
            (STEEP, 0, 0)
        );
        assert_eq!(kinds(Settings { water: true, ..off }), (0, WATER, 0));
        assert_eq!(kinds(Settings { traps: true, ..off }), (0, 0, TRAP));
        assert_eq!(kinds(all(Strength::Visible)), (STEEP, WATER, TRAP));
    }

    #[test]
    fn the_navmesh_draws_green_floor_and_red_walls_within_its_radius() {
        let s = Settings {
            mesh: true,
            radius: 60.0,
            detail: 1200,
            ..Settings::default()
        };
        let shade = s.shade().expect("on");
        assert_eq!(
            (shade.floor, shade.steep, shade.water),
            (MESH_FLOOR, MESH_WALL, MESH_WALL)
        );
        assert_eq!(shade.trap, 0, "the navmesh alone draws no traps");
        assert_eq!((shade.radius, shade.most), (60.0, 1200));
        let both = Settings { slopes: true, ..s }.shade().expect("on");
        assert_eq!(
            (both.floor, both.steep, both.water),
            (MESH_FLOOR, STEEP, MESH_WALL),
            "an overlay takes its own ground over the navmesh's"
        );
    }

    #[test]
    fn the_settings_file_keeps_them() {
        let mut s = Settings::default();
        for (k, v) in [
            (SLOPES_KEY, "true"),
            (LOOK_KEY, "subtle"),
            (MESH_KEY, "true"),
            (FLOOR_KEY, "false"),
            (RADIUS_KEY, "500"),
            (DETAIL_KEY, "1500"),
        ] {
            assert!(s.set(k, v));
        }
        assert!(!s.set("nav-markers", "true"));
        assert_eq!((s.radius, s.look), (RADIUS_RANGE.1, Strength::Subtle));
        let mut back = Settings::default();
        for line in s.to_text().lines() {
            let (k, v) = line.split_once('=').expect("a line");
            assert!(back.set(k, v));
        }
        assert_eq!(back, s);
    }

    #[test]
    fn an_older_files_one_switch_turns_all_three_on_at_its_strength() {
        for (word, on, look) in [
            ("true", true, Strength::Visible),
            ("1", true, Strength::Visible),
            ("on", true, Strength::Visible),
            ("Visible", true, Strength::Visible),
            ("subtle", true, Strength::Subtle),
            ("false", false, Strength::Visible),
            ("off", false, Strength::Visible),
            ("nonsense", false, Strength::Visible),
        ] {
            let mut s = Settings::default();
            assert!(s.set(TERRAIN_KEY, word));
            assert_eq!((s.slopes, s.water, s.traps), (on, on, on), "{word}");
            assert_eq!(s.look, look, "{word}");
        }
        assert!(!Settings::default().to_text().contains(TERRAIN_KEY));
    }

    #[test]
    fn subtle_draws_the_same_colours_at_a_fifth_of_visible_with_a_dotted_rim() {
        let visible = all(Strength::Visible).shade().expect("on");
        let subtle = all(Strength::Subtle).shade().expect("on");
        assert_eq!((visible.outline, visible.dots), (OUTLINE, 0.0));
        for (s, v) in [
            (subtle.steep, STEEP),
            (subtle.water, WATER),
            (subtle.trap, TRAP),
        ] {
            assert_eq!(s & 0x00FF_FFFF, v & 0x00FF_FFFF, "the same colour");
            assert!((alpha(s) - alpha(v) * SUBTLE).abs() <= 0.5, "{s:08X}");
            assert!(alpha(s) > 0.0, "still drawn");
        }
        assert_eq!((subtle.outline, subtle.dots), (SUBTLE_OUTLINE, SUBTLE_DOTS));
        assert_eq!((subtle.radius, subtle.most), (visible.radius, visible.most));
        // The navmesh's walls keep their own strength with the overlays off.
        let mesh = Settings {
            mesh: true,
            ..Settings::default()
        }
        .shade()
        .expect("on");
        assert_eq!(
            (mesh.steep, mesh.outline, mesh.dots),
            (MESH_WALL, OUTLINE, 0.0)
        );
    }

    #[test]
    fn the_traps_purple_stands_apart_from_the_red_and_the_blue() {
        assert_eq!(alpha(TRAP), alpha(STEEP), "the steep ground's opacity");
        let rgb = |c: u32| [(c >> 16) & 0xFF, (c >> 8) & 0xFF, c & 0xFF].map(|v| v as i32);
        for other in [STEEP, WATER] {
            let (a, b) = (rgb(TRAP), rgb(other));
            let d: i32 = (0..3).map(|i| (a[i] - b[i]).abs()).sum();
            assert!(d >= 200, "{other:08X}: {d}");
        }
    }
}
