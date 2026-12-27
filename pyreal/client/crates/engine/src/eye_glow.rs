//! An Empyrean's, an Umbraen's and a Penumbraen's eyes, which glow in the character's own eye
//! colour. Retail paints them one flat colour (each of their eye palettes holds one colour
//! throughout) and hangs a pale blue ball before each of an Empyrean's, the same whatever the
//! colour. With Detailed Faces the eye gives off the light itself ([`EyeLight`], [`glow_map`]), and
//! on the face round it (`face.wgsl`); the balls are left out ([`stands_for`]).

use pyreal_animation::data::SetupData;
use pyreal_animation::particles::ParticleEmitter;
use pyreal_animation::MotionDriver;
use pyreal_codecs::palette::ExpandedPalette;
use pyreal_dat::RetailDatStore;
use pyreal_primitives::DataId;

use crate::asset::material::srgb_to_linear;
use crate::asset::texture::{PaletteSwap, TexturePixels, TextureSource};

/// The default scripts that hang the balls before the eyes: the Empyrean woman's (0x02001A10),
/// man's (0x02001A16) and the unscaled man's (0x02001A17).
const SCRIPTS: [u32; 3] = [0x3300_1284, 0x3300_1285, 0x3300_1286];
/// The default scripts that raise the Shadow heritages' crown smoke: the Penumbraen woman's
/// (0x0200196D) and man's (0x0200196E), the Umbraen man's (0x0200196F) and woman's (0x02001970).
const SHADOW_SCRIPTS: [u32; 4] = [0x3300_1254, 0x3300_1255, 0x3300_1256, 0x3300_1257];
/// The balls' picture and the part they ride, the head.
const BALL: u32 = 0x0100_1101;
const HEAD: u32 = 16;

/// How a glowing eye's light runs from its middle to its lids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EyeLight {
    /// An Empyrean's: its own colour, turning white at the lids.
    Radiant,
    /// An Umbraen's or a Penumbraen's: an ember in its own colour, sinking toward the lids.
    Ember,
}

impl EyeLight {
    /// How the shaders name it (`eye_ember`, common.wgsl).
    #[must_use]
    pub fn word(self) -> f32 {
        match self {
            Self::Radiant => 1.0,
            Self::Ember => 2.0,
        }
    }

    /// Its glow drawn without the face's detail, as a glow map's strength: as bright as the
    /// detailed one (`EYE_SCREEN` over `GLOW_MAP_SCREEN`).
    #[must_use]
    pub fn far(self) -> f32 {
        match self {
            Self::Radiant => 0.3,
            Self::Ember => 0.06,
        }
    }
}

/// How the eyes of a body of `setup` glow by themselves, if they do: an Empyrean's, an Umbraen's or
/// a Penumbraen's, with Detailed Faces on.
#[must_use]
pub fn lit(setup: Option<&SetupData>) -> Option<EyeLight> {
    let script = setup?.default_script?.0;
    let light = if SCRIPTS.contains(&script) {
        EyeLight::Radiant
    } else if SHADOW_SCRIPTS.contains(&script) {
        EyeLight::Ember
    } else {
        return None;
    };
    crate::face_detail::enabled().then_some(light)
}

/// How the eyes part model `gfxobj` of a body of `setup` draws glow, if they do ([`lit`]).
#[must_use]
pub fn lights(
    store: &RetailDatStore,
    setup: Option<&SetupData>,
    gfxobj: DataId,
) -> Option<EyeLight> {
    lit(setup).filter(|_| crate::face_detail::is_player_head(store, gfxobj))
}

/// Whether `driver`'s emitter `e` is a ball its eyes' own glow stands for.
#[must_use]
pub fn stands_for(driver: &MotionDriver, e: &ParticleEmitter) -> bool {
    e.part_index == HEAD
        && crate::particles::sprite_of(&e.info).0 == BALL
        && lit(driver.part_array.setup.as_deref()) == Some(EyeLight::Radiant)
}

/// The colour, linear, that a face's eyes glow in under palette swap `swap` (picture `id`'s own
/// palette without one): the mean of its eye entries, the more colourful the more they count.
/// `None` for black.
#[must_use]
pub fn colour(store: &RetailDatStore, id: DataId, swap: Option<&PaletteSwap>) -> Option<[f32; 3]> {
    let src = TextureSource::new(store);
    let palette = match swap {
        Some(s) => src.compose(s)?,
        None => ExpandedPalette::from_dat(&src.palette_colours(src.own_palette(id)?)?)?,
    };
    let (mut sum, mut weight) = ([0.0f32; 3], 0.0f32);
    for i in crate::face_detail::EYE.0..crate::face_detail::EYE.1 {
        let [b, g, r, _] = palette.expand(i, false).to_le_bytes();
        let w = f32::from(r.max(g).max(b) - r.min(g).min(b)) / 255.0 + 0.01;
        for (s, c) in sum.iter_mut().zip([r, g, b]) {
            *s += w * srgb_to_linear(c);
        }
        weight += w;
    }
    let mean = sum.map(|s| s / weight);
    (mean.iter().any(|&c| c > 0.01)).then_some(mean)
}

/// Eye strip `id`'s glow as `light`: in red how brightly each place in the eye glows, and in green
/// how much of that is white. It shows no iris and no pupil, as retail's flat colour has none.
#[must_use]
pub fn glow_map(store: &RetailDatStore, id: DataId, light: EyeLight) -> Option<TexturePixels> {
    crate::face_detail::eye_glow_map(store, id, light)
}
