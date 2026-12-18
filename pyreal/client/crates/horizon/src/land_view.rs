//! RynthSuite's views of the land a character can't cross, drawn on the ground through
//! [`pyreal_client_contract::overlay::LandShade`]: RynthAi's Show Terrain Passability (steep
//! ground in red and water that stops a body in blue, as RynthVision's slope and water overlays
//! colour them, with the trap zones and lava and acid floors navigation keeps out of in purple) and RynthNav's Navmesh View (walkable ground in green, the rest in red). What is
//! shown and in what colour is RynthSuite's; the kinds come from the original land.

use pyreal_client_contract::overlay::{LandShade, LAND_FLOORS, LAND_TRAPS};

/// The settings file's keys.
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
/// How far Show Terrain Passability reaches with the navmesh off, metres, and its triangles:
/// the farthest the ground's grid reaches.
pub const TERRAIN_RADIUS: f32 = 150.0;
pub const TERRAIN_DETAIL: usize = 7000;
/// How strongly Subtle draws Show Terrain Passability, as a share of Visible.
pub const SUBTLE: f32 = 0.2;
/// Subtle's rim: how opaque (70% of Visible's), and metres between its dots.
pub const SUBTLE_OUTLINE: f32 = OUTLINE * 0.7;
pub const SUBTLE_DOTS: f32 = 0.8;

/// How strongly Show Terrain Passability is drawn. The settings file kept it as on or off before
/// Subtle: on reads as Visible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Terrain {
    #[default]
    Off,
    Subtle,
    Visible,
}

impl Terrain {
    /// In the settings window's order.
    pub const ALL: [Self; 3] = [Self::Off, Self::Subtle, Self::Visible];

    /// The settings file's word, or an older file's on or off.
    #[must_use]
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "subtle" => Self::Subtle,
            "visible" => Self::Visible,
            v if crate::options::parse_switch(v) => Self::Visible,
            _ => Self::Off,
        }
    }

    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Subtle => "subtle",
            Self::Visible => "visible",
        }
    }

    /// Its place in the settings window's list.
    #[must_use]
    pub fn pick(self) -> usize {
        self as usize
    }

    /// The level at `pick` in the settings window's list; Visible past its end.
    #[must_use]
    pub fn from_pick(pick: usize) -> Self {
        Self::ALL.get(pick).copied().unwrap_or(Self::Visible)
    }

    /// Its colours' opacity as a share of Visible's.
    #[must_use]
    pub fn strength(self) -> f32 {
        match self {
            Self::Off => 0.0,
            Self::Subtle => SUBTLE,
            Self::Visible => 1.0,
        }
    }

    /// Its rim's opacity and the metres between its dots (0 solid).
    #[must_use]
    pub fn rim(self) -> (f32, f32) {
        match self {
            Self::Off => (0.0, 0.0),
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
    /// RynthAi's Show Terrain Passability.
    pub terrain: Terrain,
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
            terrain: Terrain::Off,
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
            TERRAIN_KEY => self.terrain = Terrain::parse(value),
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
            "{TERRAIN_KEY}={}\n{MESH_KEY}={}\n{FLOOR_KEY}={}\n{WALLS_KEY}={}\n{RADIUS_KEY}={}\n\
             {DETAIL_KEY}={}\n",
            self.terrain.word(),
            self.mesh,
            self.floor,
            self.walls,
            self.radius,
            self.detail
        )
    }

    /// What to colour on the ground; `None` while neither view is on, or the navmesh is on with
    /// nothing in it to draw.
    #[must_use]
    pub fn shade(&self) -> Option<LandShade> {
        let mesh_walls = self.mesh && self.walls;
        let floor = if self.mesh && self.floor {
            MESH_FLOOR
        } else {
            0
        };
        let strength = self.terrain.strength();
        let (steep, water, trap, (outline, dots)) = if self.terrain != Terrain::Off {
            (
                faded(STEEP, strength),
                faded(WATER, strength),
                faded(TRAP, strength),
                self.terrain.rim(),
            )
        } else if mesh_walls {
            (MESH_WALL, MESH_WALL, 0, (OUTLINE, 0.0))
        } else {
            (0, 0, 0, (OUTLINE, 0.0))
        };
        if floor == 0 && steep == 0 {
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
    fn terrain_passability_is_red_and_blue_with_a_rim() {
        let s = Settings {
            terrain: Terrain::Visible,
            ..Settings::default()
        };
        let shade = s.shade().expect("on");
        assert_eq!((shade.steep, shade.water, shade.floor), (STEEP, WATER, 0));
        assert_eq!(shade.trap, TRAP);
        assert!(
            shade.outline > (STEEP >> 24) as f32 / 255.0,
            "the rim is more opaque"
        );
        assert_eq!(shade.radius, TERRAIN_RADIUS);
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
        let both = Settings {
            terrain: Terrain::Visible,
            ..s
        }
        .shade()
        .expect("on");
        assert_eq!(
            (both.floor, both.steep, both.water),
            (MESH_FLOOR, STEEP, WATER)
        );
    }

    #[test]
    fn the_settings_file_keeps_them() {
        let mut s = Settings::default();
        for (k, v) in [
            (TERRAIN_KEY, "subtle"),
            (MESH_KEY, "true"),
            (FLOOR_KEY, "false"),
            (RADIUS_KEY, "500"),
            (DETAIL_KEY, "1500"),
        ] {
            assert!(s.set(k, v));
        }
        assert!(!s.set("nav-markers", "true"));
        assert_eq!(s.radius, RADIUS_RANGE.1);
        assert_eq!(s.terrain, Terrain::Subtle);
        let mut back = Settings::default();
        for line in s.to_text().lines() {
            let (k, v) = line.split_once('=').expect("a line");
            assert!(back.set(k, v));
        }
        assert_eq!(back, s);
    }

    #[test]
    fn an_older_on_or_off_reads_as_visible_or_off() {
        for (word, level) in [
            ("true", Terrain::Visible),
            ("1", Terrain::Visible),
            ("on", Terrain::Visible),
            ("false", Terrain::Off),
            ("0", Terrain::Off),
            ("off", Terrain::Off),
            ("subtle", Terrain::Subtle),
            ("Visible", Terrain::Visible),
            ("nonsense", Terrain::Off),
        ] {
            let mut s = Settings::default();
            assert!(s.set(TERRAIN_KEY, word));
            assert_eq!(s.terrain, level, "{word}");
        }
        for level in Terrain::ALL {
            let s = Settings {
                terrain: level,
                ..Settings::default()
            };
            let mut back = Settings::default();
            let line = s.to_text();
            let (k, v) = line
                .lines()
                .next()
                .and_then(|l| l.split_once('='))
                .expect("a line");
            assert!(back.set(k, v));
            assert_eq!(back.terrain, level);
            assert_eq!(Terrain::from_pick(level.pick()), level);
        }
    }

    #[test]
    fn subtle_draws_the_same_colours_at_a_fifth_of_visible_with_a_dotted_rim() {
        let at = |terrain| {
            Settings {
                terrain,
                ..Settings::default()
            }
            .shade()
        };
        assert!(at(Terrain::Off).is_none());
        let visible = at(Terrain::Visible).expect("on");
        let subtle = at(Terrain::Subtle).expect("on");
        assert_eq!((visible.steep, visible.water), (STEEP, WATER));
        assert_eq!((visible.outline, visible.dots), (OUTLINE, 0.0));
        let alpha = |c: u32| f32::from((c >> 24) as u8);
        for (s, v) in [(subtle.steep, STEEP), (subtle.water, WATER)] {
            assert_eq!(s & 0x00FF_FFFF, v & 0x00FF_FFFF, "the same colour");
            assert!((alpha(s) - alpha(v) * SUBTLE).abs() <= 0.5, "{s:08X}");
            assert!(alpha(s) > 0.0, "still drawn");
        }
        assert_eq!((subtle.outline, subtle.dots), (SUBTLE_OUTLINE, SUBTLE_DOTS));
        assert!(
            (subtle.outline - OUTLINE * 0.7).abs() < 1e-6,
            "70% of Visible's rim"
        );
        assert_eq!((subtle.radius, subtle.most), (visible.radius, visible.most));
        // The navmesh's walls keep their own strength with the terrain off.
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
    fn trap_zones_are_purple_at_each_levels_strength_and_absent_when_off() {
        let at = |terrain| {
            Settings {
                terrain,
                ..Settings::default()
            }
            .shade()
        };
        assert!(at(Terrain::Off).is_none(), "off draws nothing");
        let visible = at(Terrain::Visible).expect("on");
        let subtle = at(Terrain::Subtle).expect("on");
        let alpha = |c: u32| f32::from((c >> 24) as u8);
        assert_eq!(visible.trap, TRAP);
        assert_eq!(alpha(TRAP), alpha(STEEP), "the steep ground's opacity");
        assert_eq!(
            subtle.trap & 0x00FF_FFFF,
            TRAP & 0x00FF_FFFF,
            "the same purple"
        );
        assert!((alpha(subtle.trap) - alpha(TRAP) * SUBTLE).abs() <= 0.5);
        assert!(alpha(subtle.trap) > 0.0, "still drawn");
        // The rim is the terrain's own at each level: solid at Visible, dotted at Subtle.
        assert_eq!((visible.outline, visible.dots), (OUTLINE, 0.0));
        assert_eq!((subtle.outline, subtle.dots), (SUBTLE_OUTLINE, SUBTLE_DOTS));
        // The purple stands apart from the red and the blue.
        let rgb = |c: u32| [(c >> 16) & 0xFF, (c >> 8) & 0xFF, c & 0xFF].map(|v| v as i32);
        for other in [STEEP, WATER] {
            let (a, b) = (rgb(TRAP), rgb(other));
            let d: i32 = (0..3).map(|i| (a[i] - b[i]).abs()).sum();
            assert!(d >= 200, "{other:08X}: {d}");
        }
    }
}
