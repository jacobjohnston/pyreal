//! The words and rules of the high-fidelity presentation's options: twenty-two check boxes, the
//! Depth Mapping menu ([`super::depth_mapping`]), the God Rays menu ([`super::god_rays`]), the
//! Cloud Detail menu ([`super::cloud_detail`]), the Water Detail menu ([`super::water_detail`]),
//! the Landscape Smoothing menu
//! ([`super::landscape_smoothing`]), the Ground Cover menu ([`super::draw_distance`]), the Grass
//! Height menu ([`super::grass_height`]), the Distant Landmarks menu
//! ([`super::distant_landmarks`]), the Light
//! Draw Distance menu ([`super::light_distance`]) and the Shadow Distance menu
//! ([`super::shadow_distance`]) on the Horizon interface's Graphics page, among its topics'
//! headings.
//!
//! The presentation always draws the better lighting. The
//! lamps also need a graphics device that traces rays. [`blocked`] says which of these holds for a
//! box, and the presentation follows the same rules, so a box the page leaves out or greys draws
//! nothing. (The bounced light darkens the creases itself, so the ambient occlusion stands aside in
//! the outdoor frames it is drawn into; indoors and underground, where it draws nothing, the
//! occlusion is drawn.) The water is drawn with reflections, and the art pack's ground always has
//! that water. The better lighting smooths the world's edges with temporal anti-aliasing, which a
//! box turns off; the art pack's ground lays scree and rock on steep slopes, which a box turns off;
//! the wind moves the pack's trees and plants, which a box stops; and two boxes choose how its
//! frames reach the display. The Depth Mapping menu gives the world's own pictures the relief the
//! pack has for them, and a box keeps the damp and slime it lays on a room's surfaces. God Rays
//! shows the sunlight in the air, Cloud Detail sets how finely the clouds are drawn, Water Detail
//! how much the water's surface rises and falls, and Landscape Smoothing how rounded the land is
//! drawn. The Ground
//! Cover menu chooses how far the pack's plants are drawn, or leaves them out, and Grass Height
//! how tall they grow. The flames' light
//! flickers, which a box holds steady, Light Draw Distance chooses how far the lamps light the
//! world, and Shadow Distance how far the sun's shadows reach. A box draws the sharper pictures
//! of `client_highres.dat` where it is installed, from the next start. Five boxes draw smoke,
//! waterfalls, fountains, flames, and the acid and lava as the pictures the dats give them.
//!
//! Two menus follow the switches: the Render Scale, the share of the frame's pixels the better
//! lighting draws the world at, or Dynamic, and the frame rate a Dynamic render scale holds
//! ([`super::dynamic_resolution`]). A picture drawn at fewer pixels is rebuilt at the frame's size
//! from the frames before it: by MetalFX on macOS, by the better lighting's own anti-aliasing
//! elsewhere.
//!
//! The effects start on. The quality presets set several of them at once, and the terrain's draw
//! distance, the portal style and Detailed Faces with them ([`PRESET_VALUES`]); the defaults of the boxes and the
//! menus are the Medium preset's from before Very Low came in, and stay so, because the profile
//! leaves a default out and a changed default would change a player's look. The Graphics tab's other options are the player's own
//! ([`LEFT_TO_THE_PLAYER`]).
//!
//! The options are registered with the value store ([`register`]), so the page reads and writes
//! them like any other option and the profile keeps them in its `[Fidelity]` section.

use super::names::fidelity;
use crate::PrefValue::{self, Int};

/// What a box needs before it draws anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Needs {
    /// Nothing: it draws on its own.
    Nothing,
    /// A graphics device that traces rays.
    Rays,
    /// Depth mapping on: the relief it is drawn with.
    Relief,
}

/// One box as the page shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FidelityOption {
    /// The preference name, `Fidelity.<Key>`.
    pub name: &'static str,
    /// The caption on the page.
    pub caption: &'static str,
    /// What the effect does, for the row's tooltip.
    pub note: &'static str,
    /// What it needs.
    pub needs: Needs,
    /// Whether the box is ticked while the preference is off: it names what stays on, and the
    /// preference what is turned off.
    pub inverted: bool,
    /// The preference's value until the player changes it.
    pub on_by_default: bool,
}

/// The eleven boxes.
pub const OPTIONS: [FidelityOption; 22 + cfg!(feature = "natural-edges") as usize] = [
    FidelityOption {
        name: fidelity::SHADOWS,
        caption: "Sun Shadows",
        note: "Cast soft sunlight shadows across terrain, buildings and trees.",
        needs: Needs::Nothing,
        inverted: false,
        on_by_default: true,
    },
    FidelityOption {
        name: fidelity::GLOBAL_ILLUMINATION,
        caption: "Global Illumination",
        note: "Reflect sunlight off nearby surfaces to soften and tint outdoor shadows.",
        needs: Needs::Nothing,
        inverted: false,
        on_by_default: true,
    },
    FidelityOption {
        name: fidelity::AMBIENT_OCCLUSION,
        caption: "Ambient Occlusion",
        note: "Darken corners, creases and the ground beneath objects.",
        needs: Needs::Nothing,
        inverted: false,
        on_by_default: true,
    },
    FidelityOption {
        name: fidelity::WEATHER,
        caption: "Weather Effects",
        note: "Show rain or snow during wet weather, along with lightning. Puddles and wet ground also \
               need Water Detail.",
        needs: Needs::Nothing,
        inverted: false,
        on_by_default: true,
    },
    FidelityOption {
        name: fidelity::NO_ANTI_ALIASING,
        caption: "Anti-Aliasing",
        note: "Blend recent frames to reduce jagged edges and shimmer. Required for MetalFX, DLSS, \
               FSR and Pyreal's temporal upscaler. When disabled, render scales below 100% use \
               spatial upscaling without frame blending.",
        needs: Needs::Nothing,
        inverted: true,
        on_by_default: false,
    },
    FidelityOption {
        name: fidelity::VSYNC,
        caption: "VSync",
        note: "Sync FPS to your display's refresh rate to prevent tearing. This caps FPS and adds \
               slight input lag.",
        needs: Needs::Nothing,
        inverted: false,
        on_by_default: true,
    },
    FidelityOption {
        name: fidelity::HDR,
        caption: "HDR Output",
        note: "Let lamps, portals and reflections exceed standard white brightness on HDR displays.",
        needs: Needs::Nothing,
        inverted: false,
        on_by_default: false,
    },
    FidelityOption {
        name: fidelity::NO_WIND,
        caption: "Foliage Wind",
        note: "Trees and plants sway in the wind.",
        needs: Needs::Nothing,
        inverted: true,
        on_by_default: false,
    },
    FidelityOption {
        name: fidelity::NO_FLAME_FLICKER,
        caption: "Flame Flicker",
        note: "Make the light from torches, braziers and candles flicker and their shadows move. \
               Disable this option to reduce flicker.",
        needs: Needs::Nothing,
        inverted: true,
        on_by_default: false,
    },
    FidelityOption {
        name: fidelity::NO_SILK_COBWEBS,
        caption: "Silk Cobwebs",
        note: "Show dungeon cobwebs as fine strands of drifting silk.",
        needs: Needs::Nothing,
        inverted: true,
        on_by_default: false,
    },
    FidelityOption {
        name: fidelity::NO_HIGH_RES_TEXTURES,
        caption: "High-Res Textures",
        note: "Use sharper textures from client_highres.dat if installed. Restart Pyreal to apply.",
        needs: Needs::Nothing,
        inverted: true,
        on_by_default: false,
    },
    FidelityOption {
        name: fidelity::NO_VOLUMETRIC_SMOKE,
        caption: "Volumetric Smoke",
        note: "Show smoke, steam, mist and creature vapor as clouds that drift with the wind. Off \
               restores the original effects.",
        needs: Needs::Nothing,
        inverted: true,
        on_by_default: false,
    },
    FidelityOption {
        name: fidelity::NO_FLOWING_WATERFALLS,
        caption: "Flowing Waterfalls",
        note: "Render waterfalls as sheets of falling water with foam and mist at the base. \
               Disable this option to restore the original waterfalls.",
        needs: Needs::Nothing,
        inverted: true,
        on_by_default: false,
    },
    FidelityOption {
        name: fidelity::NO_FLOWING_FOUNTAINS,
        caption: "Flowing Fountains",
        note: "Show streams of water in fountains. Off restores the original bubbles.",
        needs: Needs::Nothing,
        inverted: true,
        on_by_default: false,
    },
    FidelityOption {
        name: fidelity::NO_LIVING_FLAMES,
        caption: "Living Flames",
        note: "Animate flames on torches, braziers, candles and hearths. Off restores the original \
               fire effects.",
        needs: Needs::Nothing,
        inverted: true,
        on_by_default: false,
    },
    FidelityOption {
        name: fidelity::NO_LIGHT_BEAMS,
        caption: "Light Beams",
        note: "Let beacons and light beams illuminate nearby objects. The blue pillars at Candeth \
               Keep pulse. Off restores the original effects.",
        needs: Needs::Nothing,
        inverted: true,
        on_by_default: false,
    },
    FidelityOption {
        name: fidelity::NO_ENHANCED_SPELL_EFFECTS,
        caption: "Enhanced Spell Effects",
        note: "Add elemental effects to bolts and rings, show plates on armor spells and fade \
               effects as they expire. Off restores the original spell effects.",
        needs: Needs::Nothing,
        inverted: true,
        on_by_default: false,
    },
    FidelityOption {
        name: fidelity::NO_ENHANCED_LIGHTING,
        caption: "Enhanced Lighting",
        note: "Use realistic brightness for sunlight, skylight and lamps. Required for Shadows, \
               Shadow Distance, Global Illumination, Ambient Occlusion, Depth Mapping, God Rays, \
               Bloom, enhanced clouds, Water Detail, Flowing Fountains, Animated Magma & Acid, HDR \
               Output and Ray-Traced Reflections. Disable this option to restore the original lighting.",
        needs: Needs::Nothing,
        inverted: true,
        on_by_default: false,
    },
    FidelityOption {
        name: fidelity::NO_ENHANCED_ASSETS,
        caption: "Enhanced Assets",
        note: "Use models, textures and materials from Enhanced Environment and any added art \
               packs. Off restores the original AC assets.",
        needs: Needs::Nothing,
        inverted: true,
        on_by_default: false,
    },
    FidelityOption {
        name: fidelity::NO_WEAR_PATTERNS,
        caption: "Wear Patterns",
        note:
            "Add subtle damp patches, soot, grime and lichen to break up repeating textures in \
               buildings and dungeons.",
        needs: Needs::Nothing,
        inverted: true,
        on_by_default: false,
    },
    FidelityOption {
        name: fidelity::NO_RAY_TRACED_REFLECTIONS,
        caption: "Ray-Traced Reflections",
        note: "Reflect objects outside your view in mirrors and polished metal. Requires Global \
               Illumination. Off limits reflections to visible objects.",
        needs: Needs::Rays,
        inverted: true,
        on_by_default: false,
    },
    FidelityOption {
        name: fidelity::NO_ANIMATED_MAGMA,
        caption: "Animated Magma & Acid",
        note: "Animate lava and acid pools, add sparks to lava and make volcanic cracks glow and \
               pulse. Off restores the original effects.",
        needs: Needs::Nothing,
        inverted: true,
        on_by_default: false,
    },
    #[cfg(feature = "natural-edges")]
    FidelityOption {
        name: fidelity::NATURAL_EDGES,
        caption: "Natural Edges",
        note: "Round the outside corners of stone walls in dungeons and on buildings. Requires Depth \
               Mapping.",
        needs: Needs::Relief,
        inverted: false,
        on_by_default: false,
    },
];

/// The menus among the effects' rows, each with what it needs. A menu's own module registers it
/// and gives its choices; a row here gives it the boxes' rules.
pub const MENUS: &[(&str, Needs)] = &[
    (fidelity::RENDER_SCALE, Needs::Nothing),
    (fidelity::DYNAMIC_RESOLUTION, Needs::Nothing),
    (fidelity::DEPTH_MAPPING, Needs::Nothing),
    (fidelity::GOD_RAYS, Needs::Nothing),
    (fidelity::BLOOM, Needs::Nothing),
    (fidelity::CLOUD_DETAIL, Needs::Nothing),
    (fidelity::WATER_DETAIL, Needs::Nothing),
    (fidelity::LANDSCAPE_SMOOTHING, Needs::Nothing),
    (fidelity::LIGHT_DRAW_DISTANCE, Needs::Nothing),
    (fidelity::SHADOW_DISTANCE, Needs::Nothing),
    (fidelity::GROUND_COVER_DRAW_DISTANCE, Needs::Nothing),
    (fidelity::GRASS_HEIGHT, Needs::Nothing),
    (fidelity::DISTANT_LANDMARKS, Needs::Nothing),
    (fidelity::UPSCALER, Needs::Nothing),
    (fidelity::FOG_DENSITY, Needs::Nothing),
    (fidelity::OBJECT_DETAIL, Needs::Nothing),
];

/// The render scale until the player changes it: Dynamic, as the Medium preset has it.
pub const SCALE_DEFAULT: u32 = super::render_scale::DYNAMIC;

/// The render scale menu's caption.
pub const SCALE_CAPTION: &str = "Render Scale";

/// What the render scale does, for the row's tooltip.
#[cfg(target_os = "macos")]
pub const SCALE_NOTE: &str =
    "MetalFX scales a lower resolution image to full screen. Lower settings soften the image and \
     can improve FPS unless the CPU is the bottleneck. Dynamic lowers resolution only when the GPU \
     misses the target FPS.";

/// What the render scale does, for the row's tooltip.
#[cfg(not(target_os = "macos"))]
pub const SCALE_NOTE: &str =
    "Reconstruct a full resolution image from recent lower resolution frames. Lower settings \
     soften the image and can improve FPS unless the CPU is the bottleneck. Dynamic lowers \
     resolution only when the GPU misses the target FPS.";

/// The render scale value of a Dynamic render scale.
#[allow(clippy::cast_possible_wrap)] // a small constant
const DYNAMIC: i32 = super::render_scale::DYNAMIC as i32;

/// The heading over the quality presets, after the screen's on the Graphics tab.
pub const QUALITY_HEADING: &str = "Quality";

/// The caption of the quality presets.
pub const PRESET_CAPTION: &str = "Quality Preset";

/// What the presets do, for the row's tooltip.
pub const PRESET_NOTE: &str = "Common presets for different graphics card capabilities.";

/// The quality presets' names, least first.
pub const PRESET_NAMES: [&str; 6] = ["Old School", "Very Low", "Low", "Medium", "High", "Ultra"];

/// The name for settings that match no preset.
pub const CUSTOM_PRESET: &str = "Custom";

/// The terrain draw distance until the player changes it: Very High, as the Medium preset has it.
pub const TERRAIN_DEFAULT: i32 = 15;

const ON: PrefValue = PrefValue::Bool(true);
const OFF: PrefValue = PrefValue::Bool(false);

/// What the quality presets set: each row a preference and its value in each preset, in
/// [`PRESET_NAMES`] order. A box that names what stays on is off to keep it. God Rays stays at
/// Medium at most: the look it gives is the game's own. Landscape Smoothing is High wherever it is on.
pub const PRESET_VALUES: &[(&str, [PrefValue; PRESET_NAMES.len()])] = &[
    (fidelity::SHADOWS, [OFF, OFF, OFF, ON, ON, ON]),
    (
        super::names::LANDSCAPE_DRAW_DISTANCE,
        [
            Int(3),
            Int(3),
            Int(11),
            Int(TERRAIN_DEFAULT),
            Int(48),
            Int(127),
        ],
    ),
    (fidelity::GLOBAL_ILLUMINATION, [OFF, OFF, ON, ON, ON, ON]),
    (fidelity::AMBIENT_OCCLUSION, [OFF, OFF, ON, ON, ON, ON]),
    (fidelity::NO_ANTI_ALIASING, [ON, ON, ON, OFF, OFF, OFF]),
    (
        fidelity::DEPTH_MAPPING,
        [
            Int(super::depth_mapping::OFF),
            Int(super::depth_mapping::OFF),
            Int(super::depth_mapping::LOW),
            Int(super::depth_mapping::MEDIUM),
            Int(super::depth_mapping::MEDIUM),
            Int(super::depth_mapping::MEDIUM),
        ],
    ),
    (
        fidelity::GOD_RAYS,
        [
            Int(super::god_rays::OFF),
            Int(super::god_rays::OFF),
            Int(super::god_rays::MEDIUM),
            Int(super::god_rays::MEDIUM),
            Int(super::god_rays::MEDIUM),
            Int(super::god_rays::MEDIUM),
        ],
    ),
    (
        fidelity::WATER_DETAIL,
        [
            Int(super::water_detail::OFF),
            Int(super::water_detail::OFF),
            Int(super::water_detail::HIGH),
            Int(super::water_detail::HIGH),
            Int(super::water_detail::HIGH),
            Int(super::water_detail::HIGH),
        ],
    ),
    (fidelity::NO_WIND, [ON, ON, ON, OFF, OFF, OFF]),
    (fidelity::NO_SILK_COBWEBS, [ON, ON, OFF, OFF, OFF, OFF]),
    (fidelity::NO_WEAR_PATTERNS, [ON, ON, OFF, OFF, OFF, OFF]),
    (fidelity::NO_HIGH_RES_TEXTURES, [ON, ON, OFF, OFF, OFF, OFF]),
    (
        super::names::EFFECTS_METHOD,
        [
            Int(super::effects_method::ORIGINAL),
            Int(super::effects_method::ORIGINAL),
            Int(super::effects_method::ENHANCED),
            Int(super::effects_method::ENHANCED),
            Int(super::effects_method::ENHANCED),
            Int(super::effects_method::VOLUMETRIC),
        ],
    ),
    (
        fidelity::NO_FLOWING_WATERFALLS,
        [ON, ON, OFF, OFF, OFF, OFF],
    ),
    (fidelity::NO_FLOWING_FOUNTAINS, [ON, ON, OFF, OFF, OFF, OFF]),
    (fidelity::NO_ANIMATED_MAGMA, [ON, ON, OFF, OFF, OFF, OFF]),
    (fidelity::NO_LIGHT_BEAMS, [ON, ON, OFF, OFF, OFF, OFF]),
    (
        fidelity::NO_ENHANCED_SPELL_EFFECTS,
        [ON, ON, OFF, OFF, OFF, OFF],
    ),
    (
        fidelity::NO_ENHANCED_LIGHTING,
        [ON, OFF, OFF, OFF, OFF, OFF],
    ),
    (fidelity::NO_ENHANCED_ASSETS, [ON, OFF, OFF, OFF, OFF, OFF]),
    (
        fidelity::LANDSCAPE_SMOOTHING,
        [
            Int(super::landscape_smoothing::OFF),
            Int(super::landscape_smoothing::OFF),
            Int(super::landscape_smoothing::HIGH),
            Int(super::landscape_smoothing::HIGH),
            Int(super::landscape_smoothing::HIGH),
            Int(super::landscape_smoothing::HIGH),
        ],
    ),
    (
        super::names::PORTAL_STYLE,
        [
            Int(super::portal_style::ORIGINAL),
            Int(super::portal_style::ORIGINAL),
            Int(super::portal_style::ENHANCED),
            Int(super::portal_style::ENHANCED),
            Int(super::portal_style::ENHANCED),
            Int(super::portal_style::ENHANCED),
        ],
    ),
    (super::names::DETAILED_FACES, [OFF, OFF, OFF, ON, ON, ON]),
    (
        fidelity::GROUND_COVER_DRAW_DISTANCE,
        [
            Int(super::draw_distance::OFF),
            Int(super::draw_distance::OFF),
            Int(50),
            Int(100),
            Int(300),
            Int(500),
        ],
    ),
    (
        fidelity::LIGHT_DRAW_DISTANCE,
        [Int(50), Int(50), Int(150), Int(300), Int(500), Int(500)],
    ),
    (
        fidelity::SHADOW_DISTANCE,
        [Int(120), Int(120), Int(120), Int(200), Int(320), Int(500)],
    ),
    (
        fidelity::OBJECT_DETAIL,
        [Int(50), Int(50), Int(75), Int(150), Int(200), Int(300)],
    ),
    (
        fidelity::RENDER_SCALE,
        [
            Int(100),
            Int(50),
            Int(DYNAMIC),
            Int(DYNAMIC),
            Int(DYNAMIC),
            Int(100),
        ],
    ),
    (
        fidelity::DYNAMIC_RESOLUTION,
        [Int(60), Int(60), Int(60), Int(60), Int(60), Int(60)],
    ),
];

/// What the quality presets set in 0.6.1, the last release before Effects Method, row for row as
/// [`PRESET_VALUES`] was then: a profile from that release that holds one of these is carried
/// over to today's preset ([`super::effects_method::carry_over`]).
pub const PRESET_VALUES_0_6_1: &[(&str, [PrefValue; PRESET_NAMES.len()])] = &[
    (fidelity::SHADOWS, [OFF, OFF, OFF, ON, ON, ON]),
    (
        super::names::LANDSCAPE_DRAW_DISTANCE,
        [
            Int(3),
            Int(3),
            Int(11),
            Int(TERRAIN_DEFAULT),
            Int(48),
            Int(127),
        ],
    ),
    (fidelity::GLOBAL_ILLUMINATION, [OFF, OFF, ON, ON, ON, ON]),
    (fidelity::AMBIENT_OCCLUSION, [OFF, OFF, ON, ON, ON, ON]),
    (fidelity::NO_ANTI_ALIASING, [ON, ON, ON, OFF, OFF, OFF]),
    (
        fidelity::DEPTH_MAPPING,
        [
            Int(super::depth_mapping::OFF),
            Int(super::depth_mapping::OFF),
            Int(super::depth_mapping::LOW),
            Int(super::depth_mapping::MEDIUM),
            Int(super::depth_mapping::MEDIUM),
            Int(super::depth_mapping::MEDIUM),
        ],
    ),
    (
        fidelity::GOD_RAYS,
        [
            Int(super::god_rays::OFF),
            Int(super::god_rays::OFF),
            Int(super::god_rays::LOW),
            Int(super::god_rays::LOW),
            Int(super::god_rays::LOW),
            Int(super::god_rays::LOW),
        ],
    ),
    (
        fidelity::CLOUD_DETAIL,
        [
            Int(super::cloud_detail::OFF),
            Int(super::cloud_detail::OFF),
            Int(super::cloud_detail::MEDIUM),
            Int(super::cloud_detail::HIGH),
            Int(super::cloud_detail::HIGH),
            Int(super::cloud_detail::HIGH),
        ],
    ),
    (
        fidelity::WATER_DETAIL,
        [
            Int(super::water_detail::OFF),
            Int(super::water_detail::OFF),
            Int(super::water_detail::HIGH),
            Int(super::water_detail::HIGH),
            Int(super::water_detail::HIGH),
            Int(super::water_detail::HIGH),
        ],
    ),
    (fidelity::NO_WIND, [ON, ON, ON, OFF, OFF, OFF]),
    (fidelity::NO_SILK_COBWEBS, [ON, ON, OFF, OFF, OFF, OFF]),
    (fidelity::NO_WEAR_PATTERNS, [ON, ON, OFF, OFF, OFF, OFF]),
    (fidelity::NO_HIGH_RES_TEXTURES, [ON, ON, OFF, OFF, OFF, OFF]),
    (fidelity::NO_VOLUMETRIC_SMOKE, [ON, ON, OFF, OFF, OFF, OFF]),
    (
        fidelity::NO_FLOWING_WATERFALLS,
        [ON, ON, OFF, OFF, OFF, OFF],
    ),
    (fidelity::NO_FLOWING_FOUNTAINS, [ON, ON, OFF, OFF, OFF, OFF]),
    (fidelity::NO_ANIMATED_MAGMA, [ON, ON, OFF, OFF, OFF, OFF]),
    (fidelity::NO_LIVING_FLAMES, [ON, ON, OFF, OFF, OFF, OFF]),
    (fidelity::NO_LIGHT_BEAMS, [ON, ON, OFF, OFF, OFF, OFF]),
    (
        fidelity::NO_ENHANCED_SPELL_EFFECTS,
        [ON, ON, OFF, OFF, OFF, OFF],
    ),
    (
        fidelity::NO_ENHANCED_LIGHTING,
        [ON, OFF, OFF, OFF, OFF, OFF],
    ),
    (fidelity::NO_ENHANCED_ASSETS, [ON, OFF, OFF, OFF, OFF, OFF]),
    (
        fidelity::LANDSCAPE_SMOOTHING,
        [
            Int(super::landscape_smoothing::OFF),
            Int(super::landscape_smoothing::OFF),
            Int(super::landscape_smoothing::HIGH),
            Int(super::landscape_smoothing::HIGH),
            Int(super::landscape_smoothing::HIGH),
            Int(super::landscape_smoothing::HIGH),
        ],
    ),
    (
        super::names::PORTAL_STYLE,
        [
            Int(super::portal_style::ORIGINAL),
            Int(super::portal_style::ORIGINAL),
            Int(super::portal_style::ORIGINAL),
            Int(super::portal_style::ENHANCED),
            Int(super::portal_style::ENHANCED),
            Int(super::portal_style::ENHANCED),
        ],
    ),
    (super::names::DETAILED_FACES, [OFF, OFF, OFF, ON, ON, ON]),
    (
        fidelity::GROUND_COVER_DRAW_DISTANCE,
        [
            Int(super::draw_distance::OFF),
            Int(super::draw_distance::OFF),
            Int(50),
            Int(100),
            Int(300),
            Int(500),
        ],
    ),
    (
        fidelity::LIGHT_DRAW_DISTANCE,
        [Int(50), Int(50), Int(150), Int(300), Int(500), Int(500)],
    ),
    (
        fidelity::SHADOW_DISTANCE,
        [Int(120), Int(120), Int(120), Int(200), Int(320), Int(500)],
    ),
    (
        fidelity::OBJECT_DETAIL,
        [Int(50), Int(50), Int(75), Int(150), Int(200), Int(300)],
    ),
    (
        fidelity::RENDER_SCALE,
        [
            Int(100),
            Int(50),
            Int(DYNAMIC),
            Int(DYNAMIC),
            Int(DYNAMIC),
            Int(100),
        ],
    ),
    (
        fidelity::DYNAMIC_RESOLUTION,
        [Int(60), Int(60), Int(60), Int(60), Int(60), Int(60)],
    ),
];

/// The Graphics tab's options no preset sets: looks, comfort and the display's own settings.
pub const LEFT_TO_THE_PLAYER: &[&str] = &[
    fidelity::BLOOM,
    fidelity::WEATHER,
    fidelity::VSYNC,
    super::names::DISPLAY_SLOW_DOWN_IN_BACKGROUND,
    fidelity::HDR,
    #[cfg(feature = "natural-edges")]
    fidelity::NATURAL_EDGES,
    fidelity::NO_FLAME_FLICKER,
    fidelity::NO_RAY_TRACED_REFLECTIONS,
    fidelity::FOG_DENSITY,
    fidelity::GRASS_HEIGHT,
    fidelity::DISTANT_LANDMARKS,
    fidelity::UPSCALER,
    super::names::GROUND_COLORING,
    super::names::SCREEN_BRIGHTNESS,
    super::names::FIELD_OF_VIEW,
    super::names::WIDE_SCREEN_VIEW,
    super::names::DISPLAY_FULL_SCREEN,
    super::names::DISPLAY_KEEP_POINTER_ON_SCREEN,
];

/// The boxes and the menu Effects Method stands in for ([`super::effects_method`]): on no page and
/// in no preset, and registered still so a profile from before it reads.
pub const RETIRED: &[&str] = &[
    fidelity::NO_VOLUMETRIC_SMOKE,
    fidelity::NO_LIVING_FLAMES,
    fidelity::CLOUD_DETAIL,
];

/// One quality preset, by its place in [`PRESET_NAMES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preset(pub usize);

/// The presets, least first.
pub const PRESETS: [Preset; PRESET_NAMES.len()] = [
    Preset(0),
    Preset(1),
    Preset(2),
    Preset(3),
    Preset(4),
    Preset(5),
];

impl Preset {
    /// The preset's name.
    #[must_use]
    pub fn name(self) -> &'static str {
        PRESET_NAMES[self.0]
    }

    /// What the preset sets, as preferences.
    #[must_use]
    pub fn values(self) -> Vec<(&'static str, PrefValue)> {
        PRESET_VALUES
            .iter()
            .map(|(name, values)| (*name, values[self.0].clone()))
            .collect()
    }

    /// Whether `read` holds every value the preset sets.
    #[must_use]
    pub fn in_use(self, read: impl Fn(&str) -> Option<PrefValue>) -> bool {
        PRESET_VALUES
            .iter()
            .all(|(name, values)| read(name).as_ref() == Some(&values[self.0]))
    }

    /// Whether `read` holds every value the preset set in 0.6.1 ([`PRESET_VALUES_0_6_1`]).
    #[must_use]
    pub fn in_use_0_6_1(self, read: impl Fn(&str) -> Option<PrefValue>) -> bool {
        PRESET_VALUES_0_6_1
            .iter()
            .all(|(name, values)| read(name).as_ref() == Some(&values[self.0]))
    }
}

/// The first preset `read` matches; `None` for settings of the player's own.
#[must_use]
pub fn preset_in_use(read: impl Fn(&str) -> Option<PrefValue>) -> Option<Preset> {
    PRESETS.into_iter().find(|p| p.in_use(&read))
}

/// The boxes and menus drawn inside the enhanced lighting, which draw nothing while Enhanced
/// Lighting is off.
pub const NEED_ENHANCED_LIGHTING: &[&str] = &[
    fidelity::SHADOWS,
    fidelity::SHADOW_DISTANCE,
    fidelity::GLOBAL_ILLUMINATION,
    fidelity::NO_RAY_TRACED_REFLECTIONS,
    fidelity::AMBIENT_OCCLUSION,
    fidelity::HDR,
    fidelity::DEPTH_MAPPING,
    #[cfg(feature = "natural-edges")]
    fidelity::NATURAL_EDGES,
    fidelity::GOD_RAYS,
    fidelity::BLOOM,
    fidelity::CLOUD_DETAIL,
    fidelity::WATER_DETAIL,
    fidelity::NO_FLOWING_FOUNTAINS,
    fidelity::NO_ANIMATED_MAGMA,
];

/// Why a ticked box draws nothing, as the page says it under the row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocked {
    /// The graphics device does not trace rays.
    NeedsRays,
    /// Depth mapping is off.
    NeedsDepthMapping,
    /// Enhanced Lighting is off.
    NeedsEnhancedLighting,
}

impl Blocked {
    /// The reason line.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::NeedsRays => "Ray tracing unavailable with this GPU, driver or graphics backend",
            Self::NeedsDepthMapping => "Needs Depth Mapping",
            Self::NeedsEnhancedLighting => "Requires Enhanced Lighting",
        }
    }

    /// Whether the reason is told in the row's tooltip, in red, rather than on a line under it.
    #[must_use]
    pub const fn in_tooltip(self) -> bool {
        matches!(self, Self::NeedsEnhancedLighting)
    }

    /// Whether the page leaves the row off altogether: another box's choice makes it mean
    /// nothing. A device without ray tracing stays, greyed, with its reason: no box changes that.
    #[must_use]
    pub const fn hides_the_row(self) -> bool {
        !matches!(self, Self::NeedsRays | Self::NeedsEnhancedLighting)
    }
}

/// The box named `name`.
#[must_use]
pub fn find(name: &str) -> Option<&'static FidelityOption> {
    OPTIONS.iter().find(|o| o.name.eq_ignore_ascii_case(name))
}

/// Whether `name` is one of the effects' menus.
#[must_use]
pub fn is_a_menu(name: &str) -> bool {
    MENUS.iter().any(|(m, _)| m.eq_ignore_ascii_case(name))
}

/// What the box or menu `name` needs.
#[must_use]
pub fn needs(name: &str) -> Option<Needs> {
    MENUS
        .iter()
        .find(|(m, _)| m.eq_ignore_ascii_case(name))
        .map(|(_, needs)| *needs)
        .or_else(|| find(name).map(|o| o.needs))
}

/// Why the box or menu `name` draws nothing however it is set, with `ticked` saying which boxes
/// are ticked (and which menus are off their first choice) and `rays` whether the graphics device
/// traces rays (`None` while that is not known yet, which blocks nothing). `None` when it draws
/// when ticked.
#[must_use]
pub fn blocked(name: &str, ticked: impl Fn(&str) -> bool, rays: Option<bool>) -> Option<Blocked> {
    if NEED_ENHANCED_LIGHTING
        .iter()
        .any(|n| n.eq_ignore_ascii_case(name))
        && ticked(fidelity::NO_ENHANCED_LIGHTING)
    {
        return Some(Blocked::NeedsEnhancedLighting);
    }
    match needs(name)? {
        Needs::Rays if rays == Some(false) => Some(Blocked::NeedsRays),
        Needs::Relief if !ticked(fidelity::DEPTH_MAPPING) => Some(Blocked::NeedsDepthMapping),
        _ => None,
    }
}

/// What the menu `name` holds until the player changes it.
fn menu_default(name: &str) -> Option<PrefValue> {
    if name.eq_ignore_ascii_case(fidelity::RENDER_SCALE) {
        i32::try_from(SCALE_DEFAULT).ok().map(Int)
    } else if super::dynamic_resolution::is_dynamic_resolution(name) {
        Some(Int(super::dynamic_resolution::DEFAULT))
    } else {
        None
    }
}

/// Register every box with the value store, each at its default, and the Render Scale, Dynamic
/// Resolution, Depth Mapping, God Rays, Bloom, Cloud Detail, draw distance, Light Draw Distance and
/// Shadow Distance menus at their own.
/// The store's load then reads the `[Fidelity]` section of the profile into them, and the page
/// reads and writes them.
pub fn register() -> usize {
    let boxes: usize = OPTIONS
        .iter()
        .map(|o| {
            usize::from(super::store::register_preference(
                o.name,
                PrefValue::Bool(o.on_by_default),
                super::store::DataType::Bool,
            ))
        })
        .sum();
    let depth = super::store::register_preference(
        fidelity::DEPTH_MAPPING,
        PrefValue::Int(super::depth_mapping::DEFAULT),
        super::store::DataType::UInt,
    );
    let rays = super::store::register_preference(
        fidelity::GOD_RAYS,
        PrefValue::Int(super::god_rays::DEFAULT),
        super::store::DataType::UInt,
    );
    let bloom = super::store::register_preference(
        fidelity::BLOOM,
        PrefValue::Int(super::bloom::DEFAULT),
        super::store::DataType::UInt,
    );
    let clouds = super::store::register_preference(
        fidelity::CLOUD_DETAIL,
        PrefValue::Int(super::cloud_detail::DEFAULT),
        super::store::DataType::UInt,
    );
    let water = super::store::register_preference(
        fidelity::WATER_DETAIL,
        PrefValue::Int(super::water_detail::DEFAULT),
        super::store::DataType::UInt,
    );
    let smoothing = super::store::register_preference(
        fidelity::LANDSCAPE_SMOOTHING,
        PrefValue::Int(super::landscape_smoothing::DEFAULT),
        super::store::DataType::UInt,
    );
    let distances = [fidelity::GROUND_COVER_DRAW_DISTANCE]
        .into_iter()
        .filter(|name| {
            super::store::register_preference(
                name,
                PrefValue::Int(super::draw_distance::default_of(name)),
                super::store::DataType::UInt,
            )
        })
        .count();
    let lights = super::store::register_preference(
        fidelity::LIGHT_DRAW_DISTANCE,
        PrefValue::Int(super::light_distance::DEFAULT),
        super::store::DataType::UInt,
    );
    let shadows = super::store::register_preference(
        fidelity::SHADOW_DISTANCE,
        PrefValue::Int(super::shadow_distance::DEFAULT),
        super::store::DataType::UInt,
    );
    let fog = super::store::register_preference(
        fidelity::FOG_DENSITY,
        PrefValue::Int(super::fog_density::DEFAULT),
        super::store::DataType::UInt,
    );
    let detail = super::store::register_preference(
        fidelity::OBJECT_DETAIL,
        PrefValue::Int(super::object_detail::DEFAULT),
        super::store::DataType::UInt,
    );
    let grass = super::store::register_preference(
        fidelity::GRASS_HEIGHT,
        PrefValue::Int(super::grass_height::DEFAULT),
        super::store::DataType::UInt,
    );
    let landmarks = super::store::register_preference(
        fidelity::DISTANT_LANDMARKS,
        PrefValue::Int(super::distant_landmarks::DEFAULT),
        super::store::DataType::UInt,
    );
    let upscaler = super::store::register_preference(
        fidelity::UPSCALER,
        PrefValue::Int(super::upscaler::DEFAULT),
        super::store::DataType::UInt,
    );
    let menus = [fidelity::RENDER_SCALE, fidelity::DYNAMIC_RESOLUTION]
        .into_iter()
        .filter_map(|name| Some((name, menu_default(name)?)))
        .filter(|(name, value)| {
            super::store::register_preference(name, value.clone(), super::store::DataType::UInt)
        })
        .count();
    boxes
        + usize::from(depth)
        + usize::from(rays)
        + usize::from(bloom)
        + usize::from(clouds)
        + usize::from(water)
        + usize::from(smoothing)
        + distances
        + usize::from(lights)
        + usize::from(shadows)
        + usize::from(fog)
        + usize::from(detail)
        + usize::from(grass)
        + usize::from(landmarks)
        + usize::from(upscaler)
        + menus
}

/// Whether the store's save leaves `name` out of the profile: a box or a menu still at its default
/// that the profile does not name, so a profile that never changed one has no `[Fidelity]`
/// section.
#[must_use]
pub fn left_out_of_save(
    name: &str,
    value: &PrefValue,
    ini: &crate::persist::preferences::UserPreferences,
) -> bool {
    let unchanged = match find(name) {
        Some(o) => *value == PrefValue::Bool(o.on_by_default),
        None if menu_default(name).is_some() => menu_default(name).as_ref() == Some(value),
        None if super::god_rays::is_god_rays(name) => {
            *value == PrefValue::Int(super::god_rays::DEFAULT)
        }
        None if super::bloom::is_bloom(name) => *value == PrefValue::Int(super::bloom::DEFAULT),
        None if super::cloud_detail::is_cloud_detail(name) => {
            *value == PrefValue::Int(super::cloud_detail::DEFAULT)
        }
        None if super::water_detail::is_water_detail(name) => {
            *value == PrefValue::Int(super::water_detail::DEFAULT)
        }
        None if super::landscape_smoothing::is_landscape_smoothing(name) => {
            *value == PrefValue::Int(super::landscape_smoothing::DEFAULT)
        }
        None if super::light_distance::is_light_distance(name) => {
            *value == PrefValue::Int(super::light_distance::DEFAULT)
        }
        None if super::shadow_distance::is_shadow_distance(name) => {
            *value == PrefValue::Int(super::shadow_distance::DEFAULT)
        }
        None if super::fog_density::is_fog_density(name) => {
            *value == PrefValue::Int(super::fog_density::DEFAULT)
        }
        None if super::object_detail::is_object_detail(name) => {
            *value == PrefValue::Int(super::object_detail::DEFAULT)
        }
        None if super::grass_height::is_grass_height(name) => {
            *value == PrefValue::Int(super::grass_height::DEFAULT)
        }
        None if super::distant_landmarks::is_distant_landmarks(name) => {
            *value == PrefValue::Int(super::distant_landmarks::DEFAULT)
        }
        None if super::upscaler::is_upscaler(name) => {
            *value == PrefValue::Int(super::upscaler::DEFAULT)
        }
        None if super::draw_distance::is_a_distance(name) => {
            *value == PrefValue::Int(super::draw_distance::default_of(name))
        }
        None => is_a_menu(name) && *value == PrefValue::Int(super::depth_mapping::DEFAULT),
    };
    unchanged
        && !ini
            .entries
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case(name))
}

/// Where the effects stand on the device the client is drawing with, for the options page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Availability {
    /// The client was built with the effects.
    pub built: bool,
    /// The device was asked at start-up for what they draw with.
    pub widened: bool,
    /// The device has what they draw with.
    pub supported: bool,
    /// Whether the effects trace rays here, which the lamps need; `None` where that is not known.
    pub rays: Option<bool>,
    /// They drew the last frame.
    pub active: bool,
    /// Why they stopped, when they failed on this device and were taken off; they stay off until
    /// a box changes.
    pub failed: Option<String>,
}

/// The longest a failure's reason is shown on the status line, in characters; the log has it
/// whole.
const REASON_SHOWN: usize = 48;

impl Availability {
    /// Whether the boxes can be ticked here: the client has the effects. Elsewhere the page shows
    /// them greyed.
    #[must_use]
    pub fn offered(&self) -> bool {
        self.built
    }

    /// The status line under the heading: whether the effects are drawn, or what stops them,
    /// with `ticked` saying whether any box is ticked. `None` when there is nothing to say.
    #[must_use]
    pub fn status(&self, ticked: bool) -> Option<String> {
        if !self.built || !ticked {
            return None;
        }
        if let Some(why) = &self.failed {
            let mut why: String = why.chars().take(REASON_SHOWN).collect();
            if why.len() < self.failed.as_ref().map_or(0, String::len) {
                why.push_str("...");
            }
            return Some(format!(
                "Stopped after an error ({why}). Uncheck and recheck a box to retry."
            ));
        }
        if self.active {
            return Some("Active".to_owned());
        }
        if !self.widened {
            return Some("Restart to apply".to_owned());
        }
        if !self.supported {
            return Some("This graphics backend can't run these effects".to_owned());
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_box_has_its_name_and_the_names_list_holds_every_box() {
        for o in &OPTIONS {
            assert!(fidelity::NAMES.contains(&o.name), "{}", o.name);
            assert_eq!(find(&o.name.to_ascii_lowercase()), Some(o));
            assert_eq!(needs(o.name), Some(o.needs));
        }
        for (name, _) in MENUS {
            assert!(fidelity::NAMES.contains(name), "{name}");
            assert!(find(name).is_none(), "{name} is a menu and a box");
        }
    }

    #[test]
    fn the_effects_start_on_and_a_box_at_its_default_stays_out_of_a_profile() {
        let ini = crate::persist::preferences::UserPreferences::parse("").unwrap();
        for o in &OPTIONS {
            #[cfg(feature = "natural-edges")]
            if o.name == fidelity::NATURAL_EDGES {
                assert!(!o.on_by_default);
                continue;
            }
            let draws = !matches!(
                o.name,
                fidelity::NO_ANTI_ALIASING
                    | fidelity::NO_WIND
                    | fidelity::HDR
                    | fidelity::NO_FLAME_FLICKER
                    | fidelity::NO_RAY_TRACED_REFLECTIONS
                    | fidelity::NO_SILK_COBWEBS
                    | fidelity::NO_WEAR_PATTERNS
                    | fidelity::NO_VOLUMETRIC_SMOKE
                    | fidelity::NO_FLOWING_WATERFALLS
                    | fidelity::NO_FLOWING_FOUNTAINS
                    | fidelity::NO_ANIMATED_MAGMA
                    | fidelity::NO_LIVING_FLAMES
                    | fidelity::NO_LIGHT_BEAMS
                    | fidelity::NO_ENHANCED_SPELL_EFFECTS
                    | fidelity::NO_ENHANCED_LIGHTING
                    | fidelity::NO_ENHANCED_ASSETS
                    | fidelity::NO_HIGH_RES_TEXTURES
            );
            assert_eq!(o.on_by_default, draws, "{}", o.name);
            assert!(
                left_out_of_save(o.name, &PrefValue::Bool(draws), &ini),
                "{}",
                o.name
            );
            assert!(
                !left_out_of_save(o.name, &PrefValue::Bool(!draws), &ini),
                "{}",
                o.name
            );
        }
    }

    #[test]
    fn the_presets_go_from_a_bare_very_low_to_a_full_ultra() {
        for (name, _) in PRESET_VALUES {
            assert!(
                fidelity::NAMES.contains(name)
                    || *name == super::super::names::LANDSCAPE_DRAW_DISTANCE
                    || *name == super::super::names::PORTAL_STYLE
                    || *name == super::super::names::EFFECTS_METHOD
                    || *name == super::super::names::DETAILED_FACES,
                "{name}"
            );
        }
        let names: Vec<&str> = PRESETS.iter().map(|p| p.name()).collect();
        assert_eq!(names, PRESET_NAMES);
        // Old School draws the original game: no enhanced lighting, assets or effects.
        let old_school = PRESETS[0].values();
        for (name, value) in [
            (fidelity::NO_ENHANCED_LIGHTING, PrefValue::Bool(true)),
            (fidelity::NO_ENHANCED_ASSETS, PrefValue::Bool(true)),
            (fidelity::NO_ENHANCED_SPELL_EFFECTS, PrefValue::Bool(true)),
            (
                super::super::names::EFFECTS_METHOD,
                Int(super::super::effects_method::ORIGINAL),
            ),
            (fidelity::RENDER_SCALE, Int(100)),
        ] {
            assert!(
                old_school.contains(&(name, value.clone())),
                "{name} {value:?}"
            );
        }
        assert!(PRESETS[1..].iter().all(|p| p
            .values()
            .contains(&(fidelity::NO_ENHANCED_ASSETS, PrefValue::Bool(false)))));
        // Very Low turns off everything a setting can, below the menus' named steps.
        let very_low = PRESETS[1].values();
        for (name, value) in [
            (fidelity::SHADOWS, PrefValue::Bool(false)),
            (fidelity::GLOBAL_ILLUMINATION, PrefValue::Bool(false)),
            (fidelity::NO_WIND, PrefValue::Bool(true)),
            (
                super::super::names::EFFECTS_METHOD,
                Int(super::super::effects_method::ORIGINAL),
            ),
            (fidelity::OBJECT_DETAIL, Int(50)),
            (fidelity::RENDER_SCALE, Int(50)),
            (fidelity::LIGHT_DRAW_DISTANCE, Int(50)),
            (super::super::names::LANDSCAPE_DRAW_DISTANCE, Int(3)),
            (fidelity::NO_HIGH_RES_TEXTURES, PrefValue::Bool(true)),
        ] {
            assert!(
                very_low.contains(&(name, value.clone())),
                "{name} {value:?}"
            );
        }
        // Low keeps the costly effects off and the cheap ones on.
        let low = PRESETS[2].values();
        for (name, value) in [
            (fidelity::SHADOWS, PrefValue::Bool(false)),
            (fidelity::NO_ANTI_ALIASING, PrefValue::Bool(true)),
            (fidelity::NO_WIND, PrefValue::Bool(true)),
            (
                fidelity::LANDSCAPE_SMOOTHING,
                Int(super::super::landscape_smoothing::HIGH),
            ),
            (super::super::names::DETAILED_FACES, PrefValue::Bool(false)),
            (fidelity::GLOBAL_ILLUMINATION, PrefValue::Bool(true)),
            (fidelity::AMBIENT_OCCLUSION, PrefValue::Bool(true)),
            (fidelity::NO_HIGH_RES_TEXTURES, PrefValue::Bool(false)),
            (
                fidelity::DEPTH_MAPPING,
                Int(super::super::depth_mapping::LOW),
            ),
            (fidelity::GROUND_COVER_DRAW_DISTANCE, Int(50)),
            (fidelity::OBJECT_DETAIL, Int(75)),
            (fidelity::RENDER_SCALE, Int(DYNAMIC)),
        ] {
            assert!(low.contains(&(name, value.clone())), "{name} {value:?}");
        }
        // No preset lights the air past Medium: that is the look.
        for p in PRESETS {
            for (name, v) in p.values() {
                if name == fidelity::GOD_RAYS {
                    assert!(
                        matches!(v, Int(i) if i <= super::super::god_rays::MEDIUM),
                        "{}",
                        p.name()
                    );
                }
            }
        }
        let ultra = PRESETS[5].values();
        assert!(ultra.iter().all(|(name, v)| match find(name) {
            Some(o) => *v == PrefValue::Bool(!o.inverted),
            None if *name == fidelity::GOD_RAYS => *v == Int(super::super::god_rays::MEDIUM),
            None if *name == fidelity::CLOUD_DETAIL => *v == Int(super::super::cloud_detail::HIGH),
            None if *name == fidelity::WATER_DETAIL => *v == Int(super::super::water_detail::HIGH),
            None if *name == fidelity::RENDER_SCALE => *v == Int(100),
            None if *name == fidelity::DYNAMIC_RESOLUTION => *v == Int(60),
            None if *name == fidelity::LIGHT_DRAW_DISTANCE => *v == Int(500),
            None if *name == fidelity::SHADOW_DISTANCE => *v == Int(500),
            None if *name == fidelity::OBJECT_DETAIL => *v == Int(300),
            None if *name == super::super::names::LANDSCAPE_DRAW_DISTANCE => *v == Int(127),
            None if *name == super::super::names::PORTAL_STYLE => {
                *v == Int(super::super::portal_style::ENHANCED)
            }
            None if *name == super::super::names::EFFECTS_METHOD => {
                *v == Int(super::super::effects_method::VOLUMETRIC)
            }
            None if *name == super::super::names::DETAILED_FACES => *v == PrefValue::Bool(true),
            None if *name == fidelity::LANDSCAPE_SMOOTHING => {
                *v == Int(super::super::landscape_smoothing::HIGH)
            }
            None if super::super::draw_distance::is_a_distance(name) => *v == Int(500),
            None => *v == Int(super::super::depth_mapping::MEDIUM),
        }));
        // The defaults are Medium's from before Very Low: no preset now, so the page shows Custom.
        let defaults = |name: &str| match find(name) {
            Some(o) => Some(PrefValue::Bool(o.on_by_default)),
            None if name == super::super::names::LANDSCAPE_DRAW_DISTANCE => {
                Some(Int(TERRAIN_DEFAULT))
            }
            None if name == super::super::names::PORTAL_STYLE => {
                Some(Int(super::super::portal_style::DEFAULT))
            }
            None if name == super::super::names::EFFECTS_METHOD => {
                Some(Int(super::super::effects_method::DEFAULT))
            }
            None if name == super::super::names::DETAILED_FACES => Some(PrefValue::Bool(true)),
            None if name == fidelity::LANDSCAPE_SMOOTHING => {
                Some(Int(super::super::landscape_smoothing::DEFAULT))
            }
            None if menu_default(name).is_some() => menu_default(name),
            None if name == fidelity::GOD_RAYS => Some(Int(super::super::god_rays::DEFAULT)),
            None if name == fidelity::CLOUD_DETAIL => {
                Some(Int(super::super::cloud_detail::DEFAULT))
            }
            None if name == fidelity::WATER_DETAIL => {
                Some(Int(super::super::water_detail::DEFAULT))
            }
            None if name == fidelity::LIGHT_DRAW_DISTANCE => {
                Some(Int(super::super::light_distance::DEFAULT))
            }
            None if name == fidelity::SHADOW_DISTANCE => {
                Some(Int(super::super::shadow_distance::DEFAULT))
            }
            None if name == fidelity::OBJECT_DETAIL => {
                Some(Int(super::super::object_detail::DEFAULT))
            }
            None if name == fidelity::GRASS_HEIGHT => {
                Some(Int(super::super::grass_height::DEFAULT))
            }
            None if name == fidelity::DISTANT_LANDMARKS => {
                Some(Int(super::super::distant_landmarks::DEFAULT))
            }
            None if name == fidelity::UPSCALER => Some(Int(super::super::upscaler::DEFAULT)),
            None if super::super::draw_distance::is_a_distance(name) => {
                Some(Int(super::super::draw_distance::default_of(name)))
            }
            None => is_a_menu(name).then_some(Int(super::super::depth_mapping::DEFAULT)),
        };
        assert_eq!(preset_in_use(defaults), None);
        // Each preset is in use once set, and a value of the player's own is none.
        for p in PRESETS {
            let set = p.values();
            let read = |name: &str| set.iter().find(|(n, _)| *n == name).map(|(_, v)| v.clone());
            assert!(p.in_use(read), "{}", p.name());
        }
        let own = |name: &str| {
            if name == fidelity::SHADOWS {
                Some(PrefValue::Bool(false))
            } else {
                defaults(name)
            }
        };
        assert_eq!(preset_in_use(own), None);
    }

    /// A profile one of the four presets before Very Low set keeps every value: Low, Medium and
    /// High now read as Custom, and Ultra, unchanged, as Ultra.
    #[test]
    fn a_profile_set_by_an_earlier_preset_keeps_its_values() {
        let (t, f) = (PrefValue::Bool(true), PrefValue::Bool(false));
        let n = |v: [i32; 4]| v.map(Int);
        let earlier: Vec<(&str, [PrefValue; 4])> = vec![
            (
                fidelity::SHADOWS,
                [f.clone(), t.clone(), t.clone(), t.clone()],
            ),
            (
                super::super::names::LANDSCAPE_DRAW_DISTANCE,
                n([11, 15, 48, 127]),
            ),
            (
                fidelity::GLOBAL_ILLUMINATION,
                [f.clone(), t.clone(), t.clone(), t.clone()],
            ),
            (
                fidelity::AMBIENT_OCCLUSION,
                [f.clone(), t.clone(), t.clone(), t.clone()],
            ),
            (
                fidelity::WEATHER,
                [f.clone(), t.clone(), t.clone(), t.clone()],
            ),
            (
                fidelity::NO_ANTI_ALIASING,
                [t.clone(), f.clone(), f.clone(), f.clone()],
            ),
            (fidelity::DEPTH_MAPPING, n([0, 2, 2, 2])),
            // Their Low was the default, left out of the profile, so it reads as today's Medium.
            (fidelity::GOD_RAYS, n([0, 2, 2, 2])),
            (fidelity::WATER_DETAIL, n([0, 1, 2, 2])),
            (
                fidelity::NO_WIND,
                [t.clone(), f.clone(), f.clone(), f.clone()],
            ),
            (
                fidelity::NO_SILK_COBWEBS,
                [t.clone(), f.clone(), f.clone(), f.clone()],
            ),
            (
                fidelity::NO_HIGH_RES_TEXTURES,
                [t.clone(), f.clone(), f.clone(), f.clone()],
            ),
            // Before Very Low, no preset set the enhanced effects: they stayed on. The method is
            // what such a profile is carried over to.
            (super::super::names::EFFECTS_METHOD, n([1, 1, 1, 2])),
            (
                fidelity::NO_FLOWING_WATERFALLS,
                [f.clone(), f.clone(), f.clone(), f.clone()],
            ),
            (
                fidelity::NO_FLOWING_FOUNTAINS,
                [f.clone(), f.clone(), f.clone(), f.clone()],
            ),
            (
                fidelity::NO_ANIMATED_MAGMA,
                [f.clone(), f.clone(), f.clone(), f.clone()],
            ),
            (
                fidelity::NO_LIGHT_BEAMS,
                [f.clone(), f.clone(), f.clone(), f.clone()],
            ),
            (
                fidelity::NO_ENHANCED_SPELL_EFFECTS,
                [f.clone(), f.clone(), f.clone(), f.clone()],
            ),
            (
                fidelity::NO_ENHANCED_LIGHTING,
                [f.clone(), f.clone(), f.clone(), f.clone()],
            ),
            (
                fidelity::NO_ENHANCED_ASSETS,
                [f.clone(), f.clone(), f.clone(), f.clone()],
            ),
            (
                fidelity::NO_WEAR_PATTERNS,
                [f.clone(), f.clone(), f.clone(), f.clone()],
            ),
            // Their Medium was the default, left out of the profile, so it reads as today's High.
            (fidelity::LANDSCAPE_SMOOTHING, n([0, 3, 3, 3])),
            (super::super::names::PORTAL_STYLE, n([0, 1, 1, 1])),
            (
                super::super::names::DETAILED_FACES,
                [f.clone(), t.clone(), t.clone(), t.clone()],
            ),
            (fidelity::GROUND_COVER_DRAW_DISTANCE, n([1, 100, 300, 500])),
            (fidelity::LIGHT_DRAW_DISTANCE, n([100, 150, 300, 500])),
            (fidelity::SHADOW_DISTANCE, n([120, 200, 320, 500])),
            (fidelity::OBJECT_DETAIL, n([75, 150, 200, 300])),
            (fidelity::RENDER_SCALE, n([DYNAMIC, DYNAMIC, DYNAMIC, 100])),
            (fidelity::DYNAMIC_RESOLUTION, n([60, 60, 60, 60])),
        ];
        // The weather too, which no preset sets now.
        assert_eq!(earlier.len(), PRESET_VALUES.len() + 1);
        for (i, shown) in [None, None, None, Some(PRESETS[5])].into_iter().enumerate() {
            let read = |name: &str| {
                earlier
                    .iter()
                    .find(|(n, _)| *n == name)
                    .map(|(_, v)| v[i].clone())
            };
            assert_eq!(preset_in_use(read), shown, "the earlier preset {i}");
        }
    }

    /// Weather Effects, Force Daylight and House Restriction Effects carry no tier: each starts as
    /// it does (weather and the house sparks on, daylight off) whatever preset is chosen, no preset
    /// sets one, and a preset still reads as in use whichever way they are.
    #[test]
    fn no_preset_sets_or_counts_the_three_world_display_boxes() {
        use super::super::sheet;
        use crate::view::PlayerOption as P;
        let day = sheet::row_of_option(P::PersistentAtDay).expect("Force Daylight");
        let house =
            sheet::row_of_option(P::DisableHouseRestrictionEffects).expect("House Restriction");
        // The two character options are no preference a preset could name.
        assert_eq!((day.preference(), house.preference()), (None, None));
        assert!(LEFT_TO_THE_PLAYER.contains(&fidelity::WEATHER));
        assert_eq!(find(fidelity::WEATHER).map(|o| o.on_by_default), Some(true));
        for p in PRESETS {
            let set = p.values();
            assert!(
                set.iter().all(|(n, _)| *n != fidelity::WEATHER),
                "{} sets the weather",
                p.name()
            );
            for weather in [true, false] {
                let read = |name: &str| {
                    if name == fidelity::WEATHER {
                        Some(PrefValue::Bool(weather))
                    } else {
                        set.iter().find(|(n, _)| *n == name).map(|(_, v)| v.clone())
                    }
                };
                assert_eq!(
                    preset_in_use(read),
                    Some(p),
                    "{} weather {weather}",
                    p.name()
                );
            }
            // Choosing it on a fresh profile leaves the weather on.
            super::super::store::init();
            for (name, value) in set {
                super::super::store::set_value(name, value);
            }
            assert_eq!(
                super::super::store::inq_value(fidelity::WEATHER),
                Some(PrefValue::Bool(true)),
                "{}",
                p.name()
            );
        }
        // A suggested preset for any card leaves them alone too.
        let card = super::super::auto_quality::Adapter {
            name: "Some Card".into(),
            vendor: 0,
            kind: super::super::auto_quality::Kind::Integrated,
        };
        for p in PRESETS {
            assert!(super::super::auto_quality::values_choosing(p, &card)
                .iter()
                .all(|(n, _)| *n != fidelity::WEATHER));
        }
    }

    /// Landscape Smoothing starts at High, every preset that rounds the land sets High, Very Low
    /// leaves it off, and a profile that names Medium keeps Medium.
    #[test]
    fn landscape_smoothing_starts_at_high_and_the_presets_that_round_set_high() {
        use super::super::landscape_smoothing as ls;
        use crate::persist::preferences::UserPreferences;
        assert_eq!(ls::DEFAULT, ls::HIGH);
        assert_eq!(ls::DEFAULT_STRENGTH, 3);
        let set: Vec<PrefValue> = PRESETS
            .iter()
            .map(|p| {
                p.values()
                    .into_iter()
                    .find(|(n, _)| *n == fidelity::LANDSCAPE_SMOOTHING)
                    .expect("every preset sets it")
                    .1
            })
            .collect();
        let (off, high) = (PrefValue::Int(ls::OFF), PrefValue::Int(ls::HIGH));
        assert_eq!(
            set,
            [
                off.clone(),
                off,
                high.clone(),
                high.clone(),
                high.clone(),
                high.clone()
            ]
        );
        let empty = UserPreferences::parse("").expect("an empty profile");
        assert!(left_out_of_save(
            fidelity::LANDSCAPE_SMOOTHING,
            &high,
            &empty
        ));
        super::super::store::init();
        let named = UserPreferences::parse("[Fidelity]\r\nLandscapeSmoothing=Medium\r\n")
            .expect("the ini parses");
        assert_eq!(super::super::store::load(&named), (1, 0));
        assert_eq!(
            super::super::store::inq_value(fidelity::LANDSCAPE_SMOOTHING),
            Some(PrefValue::Int(ls::MEDIUM))
        );
        assert!(!left_out_of_save(
            fidelity::LANDSCAPE_SMOOTHING,
            &PrefValue::Int(ls::MEDIUM),
            &named
        ));
        super::super::store::clear();
    }

    /// The Depth Mapping menu starts at Medium, as the Medium preset has it, and the save leaves it
    /// out until it is changed.
    #[test]
    fn the_depth_mapping_menu_starts_at_medium_and_is_left_out_of_the_profile_until_chosen() {
        use crate::persist::preferences::UserPreferences;
        let empty = UserPreferences::parse("").expect("an empty profile");
        let medium = PrefValue::Int(super::super::depth_mapping::MEDIUM);
        assert_eq!(
            super::super::depth_mapping::DEFAULT,
            super::super::depth_mapping::MEDIUM
        );
        assert!(left_out_of_save(fidelity::DEPTH_MAPPING, &medium, &empty));
        assert!(!left_out_of_save(
            fidelity::DEPTH_MAPPING,
            &PrefValue::Int(super::super::depth_mapping::OFF),
            &empty
        ));
        assert!(!left_out_of_save(
            fidelity::DEPTH_MAPPING,
            &PrefValue::Int(super::super::depth_mapping::MOST),
            &empty
        ));
        let named = UserPreferences::parse("[Fidelity]\r\nDepthMapping=Medium\r\n").expect("reads");
        assert!(!left_out_of_save(fidelity::DEPTH_MAPPING, &medium, &named));
    }

    /// Every option on the Graphics tab's headings is set by every preset or left to the
    /// player, never both, and each preset value is one of its menu's choices.
    #[test]
    fn every_display_option_is_in_the_presets_or_left_to_the_player() {
        use super::super::sheet::{self, PageId};
        super::super::store::init();
        let shown: Vec<&str> = sheet::page(PageId::Client)
            .headings
            .iter()
            .filter(|h| sheet::topic(h.title) == sheet::Topic::Graphics)
            .flat_map(|h| h.rows.iter())
            .filter_map(sheet::Row::preference)
            .collect();
        let preset = |name: &str| PRESET_VALUES.iter().any(|(n, _)| *n == name);
        for name in &shown {
            assert!(
                preset(name) != LEFT_TO_THE_PLAYER.contains(name),
                "{name} must be in exactly one of PRESET_VALUES and LEFT_TO_THE_PLAYER"
            );
        }
        for name in PRESET_VALUES
            .iter()
            .map(|(n, _)| *n)
            .chain(LEFT_TO_THE_PLAYER.iter().copied())
        {
            assert!(shown.contains(&name), "{name} is on no graphics heading");
        }
        for (name, values) in PRESET_VALUES {
            let Some(choices) = super::super::store::choice_rows(name) else {
                assert!(
                    values.iter().all(|v| matches!(v, PrefValue::Bool(_))),
                    "{name}"
                );
                continue;
            };
            for v in values {
                assert!(
                    choices.iter().any(|c| PrefValue::Int(c.value) == *v),
                    "{name} has no choice {v:?}"
                );
            }
        }
    }

    /// The God Rays menu starts at Medium, as the presets from Low up have it, and the save leaves
    /// it out until it is changed.
    #[test]
    fn the_god_rays_menu_starts_at_medium_and_is_left_out_of_the_profile_until_chosen() {
        use super::super::god_rays::{DEFAULT, LOW, MEDIUM, OFF};
        use crate::persist::preferences::UserPreferences;
        let empty = UserPreferences::parse("").expect("an empty profile");
        assert_eq!(DEFAULT, MEDIUM);
        let medium = PrefValue::Int(MEDIUM);
        assert!(left_out_of_save(fidelity::GOD_RAYS, &medium, &empty));
        for other in [OFF, LOW] {
            assert!(!left_out_of_save(
                fidelity::GOD_RAYS,
                &PrefValue::Int(other),
                &empty
            ));
        }
        let named = UserPreferences::parse("[Fidelity]\r\nGodRays=Medium\r\n").expect("reads");
        assert!(!left_out_of_save(fidelity::GOD_RAYS, &medium, &named));
    }

    /// Bloom starts at Medium, which the save leaves out until it is changed, and no quality preset
    /// sets it.
    #[test]
    fn the_bloom_menu_starts_at_medium_and_no_preset_sets_it() {
        use super::super::bloom::{DEFAULT, OFF};
        use crate::persist::preferences::UserPreferences;
        let empty = UserPreferences::parse("").expect("an empty profile");
        let left_out = |v| left_out_of_save(fidelity::BLOOM, &PrefValue::Int(v), &empty);
        assert!(left_out(DEFAULT) && !left_out(OFF));
        assert!(PRESET_VALUES.iter().all(|(n, _)| *n != fidelity::BLOOM));
    }

    /// The ground cover's draw distance starts as the Medium preset has it, and the save leaves it
    /// out until it is changed.
    #[test]
    fn the_ground_cover_starts_at_medium_and_is_left_out_of_the_profile_until_chosen() {
        use super::super::draw_distance::{default_of, OFF};
        use crate::persist::preferences::UserPreferences;
        let empty = UserPreferences::parse("").expect("an empty profile");
        let name = fidelity::GROUND_COVER_DRAW_DISTANCE;
        let medium = PrefValue::Int(default_of(name));
        assert!(left_out_of_save(name, &medium, &empty), "{name}");
        assert!(!left_out_of_save(name, &PrefValue::Int(300), &empty));
        assert!(!left_out_of_save(name, &PrefValue::Int(OFF), &empty));
        assert_eq!(default_of(name), 100);
        let named =
            UserPreferences::parse("[Fidelity]\r\nGroundCoverDrawDistance=1x\r\n").expect("reads");
        assert!(!left_out_of_save(name, &PrefValue::Int(100), &named));
    }

    /// The Light Draw Distance starts at 1.5x, as the Medium preset had it, and the save leaves it
    /// out until it is changed.
    #[test]
    fn the_light_draw_distance_starts_at_the_medium_presets_and_is_left_out_until_chosen() {
        use crate::persist::preferences::UserPreferences;
        let empty = UserPreferences::parse("").expect("an empty profile");
        let whole = PrefValue::Int(super::super::light_distance::DEFAULT);
        assert_eq!(whole, PrefValue::Int(150));
        let name = fidelity::LIGHT_DRAW_DISTANCE;
        assert!(left_out_of_save(name, &whole, &empty));
        assert!(!left_out_of_save(name, &PrefValue::Int(300), &empty));
        let named =
            UserPreferences::parse("[Fidelity]\r\nLightDrawDistance=1x\r\n").expect("reads");
        assert!(!left_out_of_save(name, &whole, &named));
    }

    #[test]
    fn the_render_scale_needs_the_better_lighting_and_stays_out_of_a_profile_until_changed() {
        let with = |on: &'static [&'static str]| move |n: &str| on.contains(&n);
        for name in [fidelity::RENDER_SCALE, fidelity::DYNAMIC_RESOLUTION] {
            assert_eq!(blocked(name, with(&[]), None), None);
            assert!(find(name).is_none(), "{name} is no box");
        }
        let ini = crate::persist::preferences::UserPreferences::parse("").unwrap();
        assert_eq!(SCALE_DEFAULT, super::super::render_scale::DYNAMIC);
        assert!(left_out_of_save(
            fidelity::RENDER_SCALE,
            &Int(DYNAMIC),
            &ini
        ));
        assert!(!left_out_of_save(fidelity::RENDER_SCALE, &Int(100), &ini));
        assert!(left_out_of_save(
            fidelity::DYNAMIC_RESOLUTION,
            &Int(super::super::dynamic_resolution::DEFAULT),
            &ini
        ));
        assert!(!left_out_of_save(
            fidelity::DYNAMIC_RESOLUTION,
            &Int(90),
            &ini
        ));
        let named = crate::persist::preferences::UserPreferences::parse(
            "[Fidelity]\r\nRenderScale=Dynamic\r\n",
        )
        .unwrap();
        assert!(!left_out_of_save(
            fidelity::RENDER_SCALE,
            &Int(DYNAMIC),
            &named
        ));
    }

    /// The Cloud Detail menu is registered at Medium, and the save leaves it out until it is
    /// changed.
    #[test]
    fn the_cloud_detail_menu_is_medium_and_left_out_of_the_profile_until_chosen() {
        use super::super::cloud_detail::{DEFAULT, HIGH, MEDIUM};
        use crate::persist::preferences::UserPreferences;
        let empty = UserPreferences::parse("").expect("an empty profile");
        assert_eq!(DEFAULT, MEDIUM);
        let medium = PrefValue::Int(MEDIUM);
        assert!(left_out_of_save(fidelity::CLOUD_DETAIL, &medium, &empty));
        assert!(!left_out_of_save(
            fidelity::CLOUD_DETAIL,
            &PrefValue::Int(HIGH),
            &empty
        ));
        let named = UserPreferences::parse("[Fidelity]\r\nCloudDetail=Medium\r\n").expect("reads");
        assert!(!left_out_of_save(fidelity::CLOUD_DETAIL, &medium, &named));
    }

    #[test]
    fn every_box_draws_with_nothing_else_ticked() {
        use fidelity::{
            AMBIENT_OCCLUSION, CLOUD_DETAIL, DEPTH_MAPPING, GLOBAL_ILLUMINATION, GOD_RAYS, NO_WIND,
            SHADOWS, WEATHER,
        };
        let with = |on: &'static [&'static str]| move |n: &str| on.contains(&n);
        for name in [
            SHADOWS,
            GLOBAL_ILLUMINATION,
            AMBIENT_OCCLUSION,
            WEATHER,
            NO_WIND,
            DEPTH_MAPPING,
            GOD_RAYS,
            CLOUD_DETAIL,
        ] {
            assert_eq!(blocked(name, with(&[]), Some(false)), None, "{name}");
        }
        // The retired boxes are no boxes: an older profile's are read as nothing.
        for name in [
            "Fidelity.Lighting",
            "Fidelity.Debug",
            "Fidelity.Lamps",
            "Fidelity.Sky",
            "Fidelity.Water",
            "Fidelity.NoDamp",
        ] {
            assert!(
                find(name).is_none() && fidelity::RETIRED.contains(&name),
                "{name}"
            );
        }
    }

    #[test]
    fn enhanced_lighting_off_greys_what_is_drawn_inside_it_with_its_reason_in_the_tooltip() {
        let lit = |_: &str| false;
        let unlit = |name: &str| name == fidelity::NO_ENHANCED_LIGHTING;
        for name in NEED_ENHANCED_LIGHTING {
            let why = blocked(name, unlit, Some(true));
            assert_eq!(why, Some(Blocked::NeedsEnhancedLighting), "{name}");
            let why = why.expect("blocked");
            assert!(why.in_tooltip() && !why.hides_the_row(), "{name}");
            assert_eq!(why.reason(), "Requires Enhanced Lighting");
        }
        assert_eq!(blocked(fidelity::SHADOWS, lit, Some(true)), None);
        assert_eq!(blocked(fidelity::NO_SILK_COBWEBS, unlit, Some(true)), None);
        assert_eq!(blocked(fidelity::FOG_DENSITY, unlit, Some(true)), None);
    }

    #[test]
    fn the_boxes_that_turn_something_off_are_inverted() {
        let inverted: Vec<&str> = OPTIONS
            .iter()
            .filter(|o| o.inverted)
            .map(|o| o.caption)
            .collect();
        assert_eq!(
            inverted,
            [
                "Anti-Aliasing",
                "Foliage Wind",
                "Flame Flicker",
                "Silk Cobwebs",
                "High-Res Textures",
                "Volumetric Smoke",
                "Flowing Waterfalls",
                "Flowing Fountains",
                "Living Flames",
                "Light Beams",
                "Enhanced Spell Effects",
                "Enhanced Lighting",
                "Enhanced Assets",
                "Wear Patterns",
                "Ray-Traced Reflections",
                "Animated Magma & Acid"
            ]
        );
    }

    #[test]
    fn a_refused_box_is_told_what_is_still_needed() {
        let started_without = Availability {
            built: true,
            widened: false,
            supported: true,
            rays: Some(true),
            active: false,
            failed: None,
        };
        assert_eq!(
            started_without.status(true).as_deref(),
            Some("Restart to apply")
        );
        assert_eq!(started_without.status(false), None);
        let short = Availability {
            widened: true,
            supported: false,
            ..started_without.clone()
        };
        assert_eq!(
            short.status(true).as_deref(),
            Some("This graphics backend can't run these effects")
        );
    }

    #[test]
    fn the_status_line_says_what_stops_the_effects_and_nothing_with_no_box_ticked() {
        let ready = Availability {
            built: true,
            widened: true,
            supported: true,
            rays: Some(true),
            active: false,
            failed: None,
        };
        assert!(ready.offered());
        for ticked in [false, true] {
            assert_eq!(ready.status(ticked), None, "ticked={ticked}");
        }
        let active = Availability {
            active: true,
            ..ready.clone()
        };
        assert_eq!(active.status(true).as_deref(), Some("Active"));
        assert_eq!(active.status(false), None);
        let failed = Availability {
            failed: Some("the lighting pass's shader did not build".to_owned()),
            ..ready
        };
        assert_eq!(
            failed.status(true).as_deref(),
            Some(
                "Stopped after an error (the lighting pass's shader did not build). Uncheck and recheck a box to retry."
            )
        );
        let long = Availability {
            failed: Some("x".repeat(200)),
            ..failed.clone()
        };
        assert!(
            long.status(true).unwrap().len() < 120,
            "a long reason is cut short"
        );
        assert_eq!(
            failed.status(false),
            None,
            "nothing ticked, nothing stopped"
        );
        assert_eq!(Availability::default().status(true), None, "not built");
        assert!(!Availability::default().offered());
    }
}
