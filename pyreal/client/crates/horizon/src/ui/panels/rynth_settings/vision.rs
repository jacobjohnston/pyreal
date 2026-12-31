//! RynthVision's rows: its ground overlays, light, markers and gains, kept for the PC.

use super::Val;
use crate::land_view::{self, Strength};
use crate::rynth_vision::{
    self as vision,
    light::{Scope, Tone},
};
use crate::ui::panels::options::OptionsState;

/// Which of RynthVision's settings a row sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisionField {
    Ring,
    Slopes,
    Water,
    Traps,
    Look,
    Light,
    LightStrength,
    LightColour,
    LightScope,
    Markers,
    MarkerRange,
    Xp,
    Luminance,
    Radiance,
}

/// What a row's value goes under in the settings file, and how it is written.
type Line = (&'static str, String);

impl VisionField {
    pub(super) const fn says(self) -> &'static str {
        match self {
            Self::Ring => "RynthVision: the radar's rings on the ground round the character",
            Self::Slopes => "RynthVision: ground too steep to climb, colored",
            Self::Water => "RynthVision: water that stops a character, colored",
            Self::Traps => "Pyreal's own: traps and hazard floors, colored",
            Self::Look => "how strongly the overlays are drawn",
            Self::Light => "RynthVision: the dungeon light",
            Self::LightStrength => "RynthVision: the light's strength",
            Self::LightColour => "RynthVision: the light's color",
            Self::LightScope => "RynthVision: where the light works",
            Self::Markers => "RynthVision: markers drawn in the world",
            Self::MarkerRange => "RynthVision: how far off markers are seen",
            Self::Xp => "RynthVision: experience gained, over the character",
            Self::Luminance => "RynthVision: luminance gained, over the character",
            Self::Radiance => "RynthVision: Radiance gained, over the character",
        }
    }

    pub(super) fn read(self, o: &OptionsState) -> Val {
        let (l, v) = (&o.land_view, &o.vision);
        let metres = |m: f32| Val::Num(f64::from(m));
        match self {
            Self::Ring => Val::Bool(v.ring),
            Self::Slopes => Val::Bool(l.slopes),
            Self::Water => Val::Bool(l.water),
            Self::Traps => Val::Bool(l.traps),
            Self::Look => Val::Pick(l.look.pick()),
            Self::Light => Val::Bool(v.light.on),
            Self::LightStrength => Val::Num(f64::from(v.light.strength)),
            Self::LightColour => Val::Pick(v.light.tone as usize),
            Self::LightScope => Val::Pick(v.light.scope as usize),
            Self::Markers => Val::Bool(v.markers),
            Self::MarkerRange => metres(v.marker_range),
            Self::Xp => Val::Bool(v.xp),
            Self::Luminance => Val::Bool(v.luminance),
            Self::Radiance => Val::Bool(v.radiance),
        }
    }

    /// Shows `val` in `o` at once, and the settings file's line for it.
    pub(super) fn write(self, o: &mut OptionsState, val: &Val) -> Line {
        let line = self.line(val);
        if !o.vision.set(line.0, &line.1) {
            o.land_view.set(line.0, &line.1);
        }
        line
    }

    fn line(self, val: &Val) -> Line {
        let n = super::bind::number(val);
        let pick = super::bind::whole(n) as usize;
        let on = (n > 0.5).to_string();
        let number = super::draw::shown(n, false);
        match self {
            Self::Ring => (vision::RING_KEY, on),
            Self::Slopes => (land_view::SLOPES_KEY, on),
            Self::Water => (land_view::WATER_KEY, on),
            Self::Traps => (land_view::TRAPS_KEY, on),
            Self::Look => (
                land_view::LOOK_KEY,
                Strength::from_pick(pick).word().to_owned(),
            ),
            Self::Light => (vision::LIGHT_KEY, on),
            Self::LightStrength => (vision::LIGHT_STRENGTH_KEY, number),
            Self::LightColour => (
                vision::LIGHT_COLOUR_KEY,
                Tone::ALL
                    .get(pick)
                    .copied()
                    .unwrap_or_default()
                    .word()
                    .to_owned(),
            ),
            Self::LightScope => (
                vision::LIGHT_SCOPE_KEY,
                Scope::ALL
                    .get(pick)
                    .copied()
                    .unwrap_or_default()
                    .word()
                    .to_owned(),
            ),
            Self::Markers => (vision::MARKERS_KEY, on),
            Self::MarkerRange => (vision::MARKER_RANGE_KEY, number),
            Self::Xp => (vision::XP_KEY, on),
            Self::Luminance => (vision::LUMINANCE_KEY, on),
            Self::Radiance => (vision::RADIANCE_KEY, on),
        }
    }
}
