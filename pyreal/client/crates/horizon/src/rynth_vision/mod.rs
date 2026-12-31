//! RynthSuite's RynthVision: the radar's rings on the ground, the dungeon light ([`light`]),
//! markers in the world ([`markers`]) and the experience and luminance gained rising over the
//! character's head. Its slope and water overlays are [`crate::land_view`]'s. What is shown is the
//! player's to choose; how it is drawn is Pyreal's own, as its other marks on the ground are. This
//! holds the settings, saved for the PC; its window and `/rv` are `ui::panels::rynth_vision`'s.

pub mod light;
pub mod markers;
pub mod words;

use pyreal_client_contract::overlay::{NavGlyph, NavMark, RangeRings};
use pyreal_primitives::Position;

use crate::land_view::Strength;
use crate::nav_marks::POINT_RADIUS;
use crate::options::{parse_in, parse_switch};
use crate::ui::colours::nav as colour;
use light::{Light, Scope, Tone};
use markers::Marker;

/// The settings file's keys.
pub const RING_KEY: &str = "rynth-vision-ring";
pub const LIGHT_KEY: &str = "rynth-vision-light";
pub const LIGHT_STRENGTH_KEY: &str = "rynth-vision-light-strength";
pub const LIGHT_COLOUR_KEY: &str = "rynth-vision-light-colour";
pub const LIGHT_SCOPE_KEY: &str = "rynth-vision-light-scope";
pub const MARKERS_KEY: &str = "rynth-vision-markers";
pub const MARKER_RANGE_KEY: &str = "rynth-vision-marker-range";
pub const XP_KEY: &str = "rynth-vision-xp-gains";
pub const LUMINANCE_KEY: &str = "rynth-vision-luminance-gains";
pub const RADIANCE_KEY: &str = "rynth-vision-radiance-gains";

/// The switches and sizes, saved for the PC.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// The radar's rings on the land.
    pub ring: bool,
    pub light: Light,
    pub markers: bool,
    pub marker_range: f32,
    /// The gains that rise over the character's head.
    pub xp: bool,
    pub luminance: bool,
    pub radiance: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            ring: false,
            light: Light::default(),
            markers: true,
            marker_range: markers::DEFAULT_RANGE,
            xp: true,
            luminance: true,
            radiance: true,
        }
    }
}

impl Settings {
    /// Take the settings file's line `key` = `value` when it is one of these; whether it was.
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        let number = |to: &mut f32, range: (f32, f32)| {
            if let Some(v) = parse_in(value, range) {
                *to = v;
            }
        };
        match key {
            RING_KEY => self.ring = parse_switch(value),
            LIGHT_KEY => self.light.on = parse_switch(value),
            LIGHT_STRENGTH_KEY => {
                if let Some(v) = parse_in(value, (0.0, 100.0)) {
                    // LINT-OK: held to 0..=100 above.
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    {
                        self.light.strength = v.round() as u32;
                    }
                }
            }
            LIGHT_COLOUR_KEY => {
                if let Some(t) = Tone::parse(value.trim()) {
                    self.light.tone = t;
                }
            }
            LIGHT_SCOPE_KEY => {
                if let Some(s) = Scope::parse(value.trim()) {
                    self.light.scope = s;
                }
            }
            MARKERS_KEY => self.markers = parse_switch(value),
            MARKER_RANGE_KEY => number(&mut self.marker_range, markers::RANGE),
            XP_KEY => self.xp = parse_switch(value),
            LUMINANCE_KEY => self.luminance = parse_switch(value),
            RADIANCE_KEY => self.radiance = parse_switch(value),
            _ => return false,
        }
        true
    }

    /// The settings file's lines for them.
    #[must_use]
    pub fn to_text(&self) -> String {
        [
            (RING_KEY, self.ring.to_string()),
            (LIGHT_KEY, self.light.on.to_string()),
            (LIGHT_STRENGTH_KEY, self.light.strength.to_string()),
            (LIGHT_COLOUR_KEY, self.light.tone.word().to_owned()),
            (LIGHT_SCOPE_KEY, self.light.scope.word().to_owned()),
            (MARKERS_KEY, self.markers.to_string()),
            (MARKER_RANGE_KEY, self.marker_range.to_string()),
            (XP_KEY, self.xp.to_string()),
            (LUMINANCE_KEY, self.luminance.to_string()),
            (RADIANCE_KEY, self.radiance.to_string()),
        ]
        .iter()
        .map(|(key, value)| format!("{key}={value}\n"))
        .collect()
    }
}

/// The radar's rings, at `metres` out, on the land round `here`, as strong as the overlays' rims are
/// drawn at `look`; none indoors, or where the radar has none.
#[must_use]
pub fn rings(here: &Position, s: &Settings, look: Strength, metres: &[f32]) -> Option<RangeRings> {
    let at = |i: usize| metres.get(i).copied().unwrap_or(0.0);
    (s.ring && here.cell.is_outdoor() && !metres.is_empty()).then(|| RangeRings {
        metres: [at(0), at(1)],
        strength: look.rim().0 / Strength::Visible.rim().0,
    })
}

/// The markers' marks on the ground, for the navigation marks to lay: a route's point's ring.
#[must_use]
pub fn marker_rings(near: &[(Marker, f32)]) -> Vec<NavMark> {
    near.iter()
        .map(|(m, _)| NavMark {
            at: m.position(),
            radius: POINT_RADIUS,
            colour: colour::MARKER,
            glyph: NavGlyph::Point,
            heading: 0.0,
            next: false,
            joined: false,
            draped: false,
            along: 0.0,
            ring_weight: 1.0,
            trail_weight: 1.0,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_primitives::{CellId, Frame, Quat, Vec3};

    fn here(cell: u32) -> Position {
        Position::new(
            CellId(cell),
            Frame::new(Vec3::new(100.0, 100.0, 5.0), Quat::IDENTITY),
        )
    }

    #[test]
    fn the_settings_file_keeps_them() {
        let mut s = Settings::default();
        for (k, v) in [
            (RING_KEY, "true"),
            (LIGHT_KEY, "true"),
            (LIGHT_STRENGTH_KEY, "75"),
            (LIGHT_COLOUR_KEY, "torch"),
            (LIGHT_SCOPE_KEY, "everywhere"),
            (MARKER_RANGE_KEY, "80"),
            (LUMINANCE_KEY, "false"),
        ] {
            assert!(s.set(k, v), "{k}");
        }
        assert!(!s.set("nav-markers", "true"));
        assert_eq!((s.light.strength, s.light.scope), (75, Scope::Everywhere));
        let mut back = Settings::default();
        for line in s.to_text().lines() {
            let (k, v) = line.split_once('=').expect("a line");
            assert!(back.set(k, v), "{k}");
        }
        assert_eq!(back, s);
    }

    #[test]
    fn the_radars_rings_are_laid_where_it_has_them_and_only_outdoors() {
        let on = Settings {
            ring: true,
            ..Settings::default()
        };
        let laid = |cell, s: &Settings, look, metres: &[f32]| {
            rings(&here(cell), s, look, metres).map(|r| (r.metres, r.strength))
        };
        let (out, full) = (0xA9B4_0021, Strength::Visible);
        let two = [10.0, 20.0];
        assert_eq!(laid(out, &Settings::default(), full, &two), None);
        assert_eq!(laid(0x01A3_0121, &on, full, &two), None);
        assert_eq!(laid(out, &on, full, &[]), None, "the radar's are off");
        assert_eq!(laid(out, &on, full, &two), Some((two, 1.0)));
        let faint = laid(out, &on, Strength::Subtle, &two).expect("laid").1;
        assert!((faint - 0.7).abs() < 0.001, "{faint}");
    }

    #[test]
    fn a_marker_is_laid_as_a_routes_point_in_pyreals_colour_whatever_the_files() {
        let mut m = markers::Markers::default();
        let now = std::time::SystemTime::UNIX_EPOCH;
        m.add("A", "Here", &here(0xA9B4_0021), now).expect("room");
        let text = m.to_text().replace("FFD000", "FF4040");
        let red = markers::Markers::parse(&text);
        let near = red.near("A", &here(0xA9B4_0021), 10.0);
        let marks = marker_rings(&near);
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].colour, colour::MARKER);
        assert!((marks[0].radius - POINT_RADIUS).abs() < f32::EPSILON);
        assert_eq!(red.to_text(), text, "the file keeps its own");
    }
}
