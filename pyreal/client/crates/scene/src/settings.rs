//! The player's graphics options as the engine's switches.
//!
//! The quality presets (Low, Medium, High, Ultra) set the `[Fidelity]` boxes, so they reach the
//! engine through the boxes. What each box does now:
//!
//! | Option | The engine |
//! |---|---|
//! | Sun Shadows | the sun's cascades and contact shadows |
//! | Global Illumination | the bounce light's probes |
//! | Ray-Traced Reflections | the mirrors' traced rays (with the probes) |
//! | Ambient Occlusion | GTAO |
//! | Anti-Aliasing (off) | the temporal resolve and the upscalers' history |
//! | Upscaler | the upscaler asked for first: MetalFX (Automatic), the engine's own (Pyreal), DLSS or FSR ([`pyreal_engine::temporal::Upscaler`]) |
//! | Depth Mapping | a pack material's relief on a retail picture: Low its bend, Medium and High parallax and self-shadows, deeper and farther ([`pyreal_engine::renderer::RELIEF_LEVELS`]) |
//! | Foliage Wind (off) | particles of the ground cover stand still: cover drawn without sway |
//! | Ground Cover | the cover's reach, a share of the pack's (Off: none) |
//! | Render Scale | the share of the output's pixels the world is drawn at, or Dynamic |
//! | Dynamic Resolution | the frame rate a Dynamic render scale holds (its GPU budget) |
//! | VSync | how frames reach the window |
//! | Weather Effects | rain and snow on the rainy days, lightning, and with Water Detail wet ground and puddles ([`pyreal_engine::weather`]) |
//! | Water Detail | how finely the water's surface is drawn; Off, retail's water pictures and no wet ground or puddles ([`pyreal_engine::renderer::Renderer::wet_ground`]) |
//! | God Rays | the air's froxels: volumetric fog and the sun's shafts, at the level asked ([`pyreal_engine::air`]) |
//! | Bloom | the glow round what is past white, at the level asked ([`pyreal_engine::post::BLOOM_SHARES`]) |
//! | Effects Method | how smoke, steam, fire, liquid and clouds are drawn ([`pyreal_engine::effects::Method`]): Original turns the vapour, the flames and the clouds off as the three settings it replaced did, Enhanced and Volumetric turn them on and say which looks are drawn ([`crate::settings::Settings::with_effects`]) |
//! | Flame Flicker (off) | the lamps' light held steady |
//! | Silk Cobwebs (off) | the cobwebs drawn as the dats' cards, not silk ([`pyreal_engine::webs`]) |
//! | Wear Patterns (off) | dungeons and buildings drawn clean, without the worn stains ([`pyreal_engine::wear_patterns`]) |
//! | Flowing Waterfalls (off) | waterfalls drawn as their emitters' cards ([`pyreal_engine::falls`]) |
//! | Flowing Fountains (off) | fountains' jets drawn as their bubbles ([`pyreal_engine::fountains`]) |
//! | Animated Magma & Acid (off) | the acid's and lava's pools drawn as their pictures, and the lava's extras left out ([`pyreal_engine::lava`]) |
//! | Light Beams (off) | beacons, rods of light and Candeth Keep's pillars drawn as their pictures ([`pyreal_engine::beams`], [`pyreal_engine::beacons`], [`pyreal_engine::pillar_glow`]) |
//! | Enhanced Spell Effects (off) | spells drawn as their pictures, without dressing, rings, armour suits or fading |
//! | Enhanced Lighting (off) | the client's own light ([`pyreal_engine::renderer::Calibration::Retail`]): none of the effects drawn inside the better lighting |
//! | Enhanced Assets (off) | no art pack drawn, nor the loader's polish ([`crate::gpu`]) |
//! | Light Draw Distance | how far from the eye lamps light the world, a share of 250 m |
//! | Shadow Distance | how far along the view the sun's cascades reach, metres, fading over the last quarter |
//! | Fog Density | the haze over the land and the air's blue of distance: a share of the world fog's own (Off: none) |
//! | Object Detail | the degrade distances (coarser levels, the trees' cards, shadow casters) and the cover's levels, a share of the dats' and the pack's |
//! | HDR Output | the window's extended-range output where the display has it |
//! | High-Res Textures (off) | the original level of every picture; on, a two-level picture's `client_highres.dat` level where the file is installed, from the next dat set ([`pyreal_engine::asset::texture::set_high_res_textures`]) |
//! | Landscape Smoothing | the ground drawn at the drawn offset, the scenery, bodies and camera on it ([`pyreal_engine::drawn`]); the land is loaded again |
//! | Ground Coloring | end of retail's ground pictures tinted toward the 1999 ground's colours (Classic) or as they are, the cover's colour after them ([`pyreal_engine::ground_tint`]); the land is loaded again |
//!
//! `Render.LandscapeDrawDistance` is how far the far terrain reaches, to
//! [`MOST_FAR`](crate::settings::MOST_FAR) blocks (the far trees and the haze follow it:
//! [`pyreal_engine::world::far_tree_rings`],
//! [`pyreal_engine::atmosphere::fog_end_for`]). The lamps, the physical sky, the water, the slope
//! materials and the damp are always drawn, as the engine starts. The Standard look's texture
//! detail, filtering and multi-pass alpha are gone.

use pyreal_client_runtime::render_prefs::{
    FidelityFeature as F, FidelityPreferences, RenderPreferences,
};
use pyreal_engine::Engine;

use crate::bridge::Reach;

/// The farthest the far terrain reaches, blocks: the Horizon draw distance's, about 24 km, the
/// most a 2048-texel field holds.
pub const MOST_FAR: i32 = 127;

/// The engine's switches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub shadows: bool,
    pub bounce: bool,
    pub ambient_occlusion: bool,
    pub anti_aliasing: bool,
    /// The upscaler asked for first.
    pub upscaler: pyreal_engine::temporal::Upscaler,
    /// Depth mapping's level, 0 (Off) to 3 (High).
    pub relief: u8,
    /// Natural Edges: stone's outside corners drawn round.
    #[cfg(feature = "natural-edges")]
    pub natural_edges: bool,
    /// The cover's share of the pack's reach; zero for none.
    pub cover: f32,
    /// The world's share of the output's pixels; `None` for dynamic.
    pub render_scale: Option<f32>,
    /// The frame rate a dynamic scale holds.
    pub frame_rate: u32,
    pub vsync: bool,
    pub reach: Reach,
    pub weather: bool,
    /// The God Rays level, 0 (off) to 3.
    pub god_rays: u32,
    /// The Bloom level, 0 (off) to 3.
    pub bloom: u32,
    /// The cloud deck's detail, 0 (the retail deck) to 3.
    pub cloud_detail: u32,
    /// Effects Method: how smoke, steam, fire, liquid and clouds are drawn.
    pub effects: pyreal_engine::effects::Method,
    pub flicker: bool,
    /// Ray-Traced Reflections: mirrors show what stands off screen.
    pub mirror_rays: bool,
    /// Silk Cobwebs: the cobweb cards drawn as silk.
    pub webs: bool,
    /// Wear Patterns: dungeons and buildings stained with faint wear.
    pub wear_patterns: bool,
    /// Smoke, steam, mist and liquid drawn as such, not as retail's pictures: off on Original.
    pub smoke: bool,
    /// Flowing Waterfalls: waterfalls drawn as sheets of water.
    pub falls: bool,
    /// Flowing Fountains: fountains' jets drawn as streams.
    pub fountains: bool,
    /// Animated Magma & Acid: the acid and lava drawn live.
    pub magma: bool,
    /// Fires drawn as flames, not as retail's pictures: off on Original.
    pub flames: bool,
    /// Light Beams: beacons and rods of light drawn as beams, Candeth Keep's pillars glowing and pulsing.
    pub beams: bool,
    /// Enhanced Spell Effects: spells dressed, rings, armour suits and fading.
    pub spells: bool,
    /// Enhanced Lighting: the physical light, which the better lighting's effects are drawn in.
    pub lighting: bool,
    /// Enhanced Assets: the art packs drawn.
    pub assets: bool,
    /// Foliage Wind: trees and cover sway.
    pub wind: bool,
    /// How far lamps light the world, a share of [`pyreal_engine::lamps::LAMP_DISTANCE`].
    pub light_reach: f32,
    /// How far along the view the sun's shadows reach, metres.
    pub shadow_distance: f32,
    /// The haze's thickness, 1 the world fog's own; 0 none.
    pub fog: f32,
    /// How far out objects keep their detail, 1 the dats' and the pack's distances.
    pub detail: f32,
    /// How tall the grass grows, 1 the pack's own height.
    pub grass_height: f32,
    /// Water Detail's stored level: 0 Low, 1 Medium, 2 High, 3 Off (retail's water pictures).
    pub water_detail: u32,
    pub hdr: bool,
    /// High-Res Textures: the high-res level of a two-level picture where the file is installed.
    pub high_res: bool,
    /// Landscape Smoothing's strength: 0 retail's triangles, 1 Low, 2 Medium, 3 High.
    pub smoothing: u8,
}

impl Settings {
    /// The switches the preferences ask for.
    #[must_use]
    pub fn from_preferences(prefs: &RenderPreferences) -> Self {
        let f = &prefs.fidelity;
        let on = |x: F| f.effective(x) != 0;
        let scale = f.effective(F::RenderScale);
        let render_scale = if scale == pyreal_client_contract::options::render_scale::DYNAMIC {
            None
        } else if scale == 0 {
            Some(1.0)
        } else {
            #[allow(clippy::cast_precision_loss)]
            Some((scale as f32 / 100.0).clamp(0.5, 1.0))
        };
        let cover = match f.effective(F::GroundCoverDrawDistance) {
            0 => 1.0,
            v if i32::try_from(v).ok()
                == Some(pyreal_client_contract::options::draw_distance::OFF) =>
            {
                0.0
            }
            #[allow(clippy::cast_precision_loss)]
            v => v as f32 / 100.0,
        };
        let frame_rate = match f.effective(F::DynamicResolution) {
            0 => 60,
            v => v.clamp(30, 240),
        };
        let landmarks = match f.effective(F::DistantLandmarks) {
            0 => pyreal_engine::landmarks::Rule::Off,
            1 => pyreal_engine::landmarks::Rule::Landmarks,
            _ => pyreal_engine::landmarks::Rule::Buildings,
        };
        let distance = i32::try_from(prefs.landscape_draw_distance).unwrap_or(0);
        // On a tablet the land near is a block less each way, and the far end and the fog come in with it.
        let radius = if cfg!(target_os = "android") { 3 } else { 4 };
        let far = if distance <= 0 {
            12
        } else {
            distance.clamp(radius, MOST_FAR)
        };
        // Cloud Detail stores Low as 0 and Off past High.
        let cloud_detail = match f.effective(F::CloudDetail) {
            0 => 1,
            1 => 2,
            2 => 3,
            _ => 0,
        };
        let light_reach = match f.effective(F::LightDrawDistance) {
            0 => 1.5,
            #[allow(clippy::cast_precision_loss)]
            v => (v as f32 / 100.0).clamp(0.5, 5.0),
        };
        #[allow(clippy::cast_precision_loss)] // metres, under a thousand
        let shadow_distance = match f.effective(F::ShadowDistance) {
            0 => pyreal_client_contract::options::shadow_distance::DEFAULT as f32,
            v => v as f32,
        };
        let fog = pyreal_client_contract::options::fog_density::density(f.effective(F::FogDensity));
        let detail =
            pyreal_client_contract::options::object_detail::scale(f.effective(F::ObjectDetail));
        let grass_height =
            pyreal_client_contract::options::grass_height::scale(f.effective(F::GrassHeight));
        Self {
            fog,
            detail,
            grass_height,
            water_detail: f.effective(F::WaterDetail).min(3),
            weather: on(F::Weather),
            god_rays: f.effective(F::GodRays).min(3),
            bloom: f.effective(F::Bloom).min(3),
            cloud_detail,
            effects: pyreal_engine::effects::Method::Enhanced,
            flicker: !on(F::NoFlameFlicker),
            mirror_rays: !on(F::NoRayTracedReflections),
            wind: !on(F::NoWind),
            webs: !on(F::NoSilkCobwebs),
            wear_patterns: !on(F::NoWearPatterns),
            smoke: !on(F::NoVolumetricSmoke),
            falls: !on(F::NoFlowingWaterfalls),
            fountains: !on(F::NoFlowingFountains),
            magma: !on(F::NoAnimatedMagma),
            flames: !on(F::NoLivingFlames),
            beams: !on(F::NoLightBeams),
            spells: !on(F::NoEnhancedSpellEffects),
            lighting: !on(F::NoEnhancedLighting),
            assets: !on(F::NoEnhancedAssets),
            light_reach,
            shadow_distance,
            hdr: on(F::Hdr),
            high_res: !on(F::NoHighResTextures),
            smoothing: pyreal_client_contract::options::landscape_smoothing::strength(
                f.effective(F::LandscapeSmoothing),
            ),
            shadows: on(F::Shadows),
            // Never on Android: the lighting is built without them (`pyreal_engine::tablet`), and an
            // Adreno 750 loses the device in their own passes.
            bounce: on(F::GlobalIllumination) && !cfg!(target_os = "android"),
            ambient_occlusion: on(F::AmbientOcclusion) && !cfg!(target_os = "android"),
            anti_aliasing: !on(F::NoAntiAliasing),
            upscaler: upscaler(f.effective(F::Upscaler)),
            relief: u8::try_from(f.effective(F::DepthMapping).min(3)).unwrap_or(0),
            #[cfg(feature = "natural-edges")]
            natural_edges: on(F::NaturalEdges),
            cover,
            render_scale,
            frame_rate,
            vsync: on(F::VSync),
            reach: Reach {
                radius,
                far,
                landmarks,
            },
        }
    }

    /// The switches with Effects Method `index` (0 Original, 1 Enhanced, 2 Volumetric) in place
    /// of the settings it replaced: Original turns the vapour, the flames and the clouds off,
    /// and the others turn them on, the clouds at their finest.
    #[must_use]
    pub fn with_effects(mut self, index: i32) -> Self {
        let method = pyreal_engine::effects::Method::from_index(index)
            .unwrap_or(pyreal_engine::effects::Method::Enhanced);
        self.effects = method;
        self.smoke = method.enhanced();
        self.flames = method.enhanced();
        self.cloud_detail = if method.enhanced() { 3 } else { 0 };
        self
    }

    /// Sets the engine's switches.
    pub fn apply(&self, engine: &mut Engine) {
        engine.set_effects(self.effects);
        let r = &mut engine.renderer;
        r.shadows = self.shadows;
        r.shadow_distance = self.shadow_distance;
        r.bounce = self.bounce;
        r.mirror_rays = self.mirror_rays;
        r.ambient_occlusion = self.ambient_occlusion;
        r.weather.on = self.weather;
        r.air.level = self.god_rays;
        r.bloom = pyreal_engine::post::bloom_strength(self.bloom);
        r.atmosphere.cloud_detail = self.cloud_detail;
        r.atmosphere.fog_density = self.fog;
        r.lod_bias = self.detail;
        r.flicker = self.flicker;
        r.foliage_wind = if self.wind { 1.0 } else { 0.0 };
        r.webs.on = self.webs;
        r.fountains_on = self.fountains;
        r.magma_on = self.magma;
        engine.particles.smoke = self.smoke;
        engine.particles.falls = self.falls;
        engine.flames.on = self.flames;
        engine.particles.beams = self.beams;
        engine.particles.beacons = self.beams;
        engine.particles.spells = self.spells;
        engine.particles.hoops = self.spells;
        engine.particles.fade_out = self.spells;
        engine.particles.armour = self.spells;
        r.calibration = if self.lighting {
            pyreal_engine::renderer::Calibration::Physical
        } else {
            pyreal_engine::renderer::Calibration::Retail
        };
        r.lamp_reach = pyreal_engine::lamps::LAMP_DISTANCE * self.light_reach;
        r.anti_aliasing = self.anti_aliasing;
        r.upscaler = self.upscaler;
        r.surfaces.relief = self.relief;
        #[cfg(feature = "natural-edges")]
        {
            r.surfaces.corners = if self.natural_edges {
                pyreal_engine::renderer::CORNER_RADIUS
            } else {
                0
            };
        }
        r.cover_on = self.cover > 0.0;
        r.cover_reach = self.cover.max(0.05);
        r.cover_height = self.grass_height;
        let water_off = self.water_detail
            == u32::try_from(pyreal_client_contract::options::water_detail::OFF).unwrap_or(3);
        r.water_on = !water_off;
        r.water.finest = pyreal_engine::water::finest_level(self.water_detail.min(2));
        match self.render_scale {
            Some(s) => {
                r.render_scale = s;
                r.dynamic = None;
            }
            None => {
                r.render_scale = 1.0;
                let budget = 900.0 / f64::from(self.frame_rate);
                let same = r
                    .dynamic
                    .is_some_and(|d| (d.budget_ms - budget).abs() < 1e-6);
                if !same {
                    r.dynamic = Some(pyreal_engine::temporal::DynamicResolution::new(budget));
                }
            }
        }
        pyreal_engine::wear_patterns::set(engine, self.wear_patterns);
    }
}

/// The upscaler the Upscaler menu's stored value asks for first: Automatic is MetalFX, which
/// gives way to the engine's own off a Mac.
#[must_use]
pub fn upscaler(stored: u32) -> pyreal_engine::temporal::Upscaler {
    use pyreal_client_contract::options::upscaler as o;
    use pyreal_engine::temporal::Upscaler;
    match i32::try_from(stored).unwrap_or(o::AUTOMATIC) {
        o::PYREAL => Upscaler::Temporal,
        o::DLSS => Upscaler::Dlss,
        o::FSR => Upscaler::Fsr,
        _ => Upscaler::MetalFx,
    }
}

/// The boxes in effect as a report writes them, `Name=value` a comma between, and Effects
/// Method `method` (0 Original, 1 Enhanced, 2 Volumetric) after them, always named so a line from
/// before it can be told apart. The three settings it replaced are left out: they draw nothing.
#[must_use]
pub fn effects_text(f: &FidelityPreferences, method: i32) -> String {
    let retired = pyreal_client_contract::options::fidelity::RETIRED;
    F::ALL
        .into_iter()
        .filter(|x| f.effective(*x) != 0 && !retired.contains(&x.name()))
        .map(|x| {
            let name = x.name();
            let name = name.strip_prefix("Fidelity.").unwrap_or(name);
            format!("{name}={}", f.effective(x))
        })
        .chain([format!("EffectsMethod={method}")])
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_client_contract::PrefValue;

    /// A report names Effects Method whatever it is, and none of the three settings it replaced.
    #[test]
    fn a_report_names_effects_method_and_not_what_it_replaced() {
        let mut prefs = RenderPreferences::default();
        for name in pyreal_client_contract::options::fidelity::RETIRED {
            let v = if name.ends_with("CloudDetail") {
                PrefValue::Int(3)
            } else {
                PrefValue::Bool(true)
            };
            assert!(prefs.set_named(name, &v), "{name}");
        }
        for method in 0..3 {
            let text = effects_text(&prefs.fidelity, method);
            assert!(text.ends_with(&format!("EffectsMethod={method}")), "{text}");
            for gone in ["NoVolumetricSmoke", "NoLivingFlames", "CloudDetail"] {
                assert!(!text.contains(gone), "{text}");
            }
        }
    }

    /// Every option the graphics page sets reaches the engine's switches through the live
    /// preference road (a page's write is `RenderPreferences::set_named`, polled each frame): each
    /// changes [`Settings`] from its default, but those that draw nothing here.
    #[test]
    fn every_graphics_option_changes_the_engines_switches() {
        let base = RenderPreferences::default();
        let before = Settings::from_preferences(&base);
        let mut inert = Vec::new();
        for f in F::ALL {
            let other = match f {
                F::FogDensity => 100,
                F::GrassHeight => 170,
                F::LightDrawDistance
                | F::GroundCoverDrawDistance
                | F::ObjectDetail
                | F::ShadowDistance => 300,
                F::DynamicResolution => 120,
                F::RenderScale => 60,
                _ if base.fidelity.effective(f) == 0 => f.max().clamp(1, 2),
                _ => 0,
            };
            let mut p = base;
            let value = PrefValue::Int(i32::try_from(other).unwrap_or(0));
            assert!(p.set_named(f.name(), &value), "{} is taken live", f.name());
            if Settings::from_preferences(&p) == before {
                inert.push(f.name());
            }
        }
        assert!(inert.is_empty(), "options that reach nothing: {inert:?}");
    }

    /// High-Res Textures starts on, and its box off draws a picture's original level.
    #[test]
    fn high_res_textures_start_on_and_the_box_turns_them_off() {
        let mut p = RenderPreferences::default();
        assert!(Settings::from_preferences(&p).high_res);
        assert!(p.set_named(F::NoHighResTextures.name(), &PrefValue::Bool(true)));
        assert!(!Settings::from_preferences(&p).high_res);
    }

    /// Each landscape draw distance the menu offers is the far terrain's reach, Horizon's the
    /// farthest.
    #[test]
    fn the_landscape_draw_distances_reach_the_far_terrain_up_to_the_horizon() {
        let choices = pyreal_client_contract::options::store::enum_choices(
            pyreal_client_contract::options::names::LANDSCAPE_DRAW_DISTANCE,
        )
        .expect("the menu");
        let mut p = RenderPreferences::default();
        let reach = |p: &RenderPreferences| Settings::from_preferences(p).reach.far;
        for &v in choices.values {
            p.landscape_draw_distance = u32::try_from(v).unwrap_or(0);
            assert_eq!(reach(&p), v.max(4), "{v}");
        }
        assert_eq!(choices.resolve("Horizon"), MOST_FAR);
        p.landscape_draw_distance = 400;
        assert_eq!(reach(&p), MOST_FAR);
    }
}
