//! RynthSuite's views of the land a character can't cross, drawn on the ground through
//! [`pyreal_client_contract::overlay::LandShade`]: RynthAi's Show Terrain Passability (steep
//! ground in red and water that stops a body in blue, as RynthVision's slope and water overlays
//! colour them) and RynthNav's Navmesh View (walkable ground in green, the rest in red). What is
//! shown and in what colour is RynthSuite's; the kinds come from the original land.

use pyreal_client_contract::overlay::LandShade;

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
/// RynthNav's (`NavMeshView.DefaultFloorColor`, `DefaultWallColor`), likewise halved.
pub const MESH_FLOOR: u32 = 0x1D30_E060;
pub const MESH_WALL: u32 = 0x3CFF_3A2A;
/// How opaque the rim of ground that can't be crossed is drawn.
pub const OUTLINE: f32 = 0.375;
/// How far Show Terrain Passability reaches with the navmesh off, metres, and its triangles:
/// the farthest the ground's grid reaches.
pub const TERRAIN_RADIUS: f32 = 150.0;
pub const TERRAIN_DETAIL: usize = 7000;

/// The switches and sizes, all off until RynthSuite turns them on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// RynthAi's Show Terrain Passability.
    pub terrain: bool,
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
            terrain: false,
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
            TERRAIN_KEY => self.terrain = crate::options::parse_switch(value),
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
            self.terrain, self.mesh, self.floor, self.walls, self.radius, self.detail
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
        let (steep, water) = if self.terrain {
            (STEEP, WATER)
        } else if mesh_walls {
            (MESH_WALL, MESH_WALL)
        } else {
            (0, 0)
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
            outline: OUTLINE,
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
            terrain: true,
            ..Settings::default()
        };
        let shade = s.shade().expect("on");
        assert_eq!((shade.steep, shade.water, shade.floor), (STEEP, WATER, 0));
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
        assert_eq!((shade.radius, shade.most), (60.0, 1200));
        let both = Settings { terrain: true, ..s }.shade().expect("on");
        assert_eq!(
            (both.floor, both.steep, both.water),
            (MESH_FLOOR, STEEP, WATER)
        );
    }

    #[test]
    fn the_settings_file_keeps_them() {
        let mut s = Settings::default();
        for (k, v) in [
            (TERRAIN_KEY, "true"),
            (MESH_KEY, "true"),
            (FLOOR_KEY, "false"),
            (RADIUS_KEY, "500"),
            (DETAIL_KEY, "1500"),
        ] {
            assert!(s.set(k, v));
        }
        assert!(!s.set("nav-markers", "true"));
        assert_eq!(s.radius, RADIUS_RANGE.1);
        let mut back = Settings::default();
        for line in s.to_text().lines() {
            let (k, v) = line.split_once('=').expect("a line");
            assert!(back.set(k, v));
        }
        assert_eq!(back, s);
    }
}
