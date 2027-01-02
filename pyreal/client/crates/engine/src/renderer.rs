//! The passes and their pipelines: the ground's depth prepass and pyramid, the cull pass, the
//! G-buffer, deferred lighting, translucent surfaces drawn forward, and the tone map, run through
//! the [`FrameGraph`].

use glam::Mat4;

use crate::bulk::Sender;
use crate::camera::Camera;
use crate::gpu::Gpu;
use crate::graph::{FrameGraph, GraphDecl, PassDecl, PassKind, PassTiming};
use crate::materials::MaterialTable;
use crate::object_shaders::{Effects, ObjectShader};
use crate::scene::{PipelineKind, Scene, ARGS_SIZE};
use crate::sky::SkyLight;
use crate::EngineError;

pub const ALBEDO: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
pub const NORMAL: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;
pub const MATERIAL: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub const MOTION: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;
pub const IDS: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;
pub const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
pub const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// What the mirrors show, kept a frame (rgb, scene units; a: view depth).
const MIRROR_HISTORY: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The most mirror pixels traced a frame; past them the mirrors show the frame and the probes.
const MIRROR_PIXELS: u64 = 1 << 21;
/// The mirror trace's dispatch before its pixels are found: none across, one down and deep, none
/// found.
const MIRROR_ARGS_RESET: [u32; 4] = [0, 1, 1, 0];
/// The order-independent translucency's weighted sum and revealage.
pub const OIT_ACCUM: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
pub const OIT_REVEAL: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;
/// The light the translucent pass's draws added at their own brightness whatever the exposure
/// (pre-exposed luma), which the exposure leaves out: summed from additive draws, laid over by
/// blended ones by their coverage.
pub const ADDED: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;
const ADDED_OVER: wgpu::BlendState = wgpu::BlendState::ALPHA_BLENDING;
const ADDED_BLEND: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
};

/// Where the small cards' corners start in the particles' buffer, bytes in.
const CARDS_AT: u64 = crate::particles::PARTICLE_SIZE * crate::particles::MAX_PARTICLES as u64;

/// The lamps' light found in their own pass, each part of it.
const LAMPS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Whether the lamps' light is found in a pass of its own rather than within the lighting
/// ([`slow_at_lamps`]). `PYREAL_SPLIT_LAMPS` (0 or 1) says otherwise, to compare.
fn splits_lamps(gpu: &Gpu) -> bool {
    match std::env::var("PYREAL_SPLIT_LAMPS").as_deref() {
        Ok("0") => false,
        Ok("1") => true,
        _ => slow_at_lamps(&gpu.adapter.get_info()),
    }
}

/// Whether a GPU takes far longer over the walk round the lamps in a large shader than the same
/// walk in a small one: an Adreno 750 under Qualcomm's own Vulkan driver, a torchlit room's 94 ms
/// against 5.4 in halves. No other GPU is known to, and one is added here only once measured.
#[must_use]
pub fn slow_at_lamps(gpu: &wgpu::AdapterInfo) -> bool {
    gpu.backend == wgpu::Backend::Vulkan
        && gpu.vendor == 0x5143
        && gpu.driver.starts_with("Qualcomm")
        && gpu.name.split_whitespace().any(|word| word == "750")
}

/// A target drawn into and read, `width` by `height`.
fn plain_target(
    gpu: &Gpu,
    label: &str,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

/// A model's water this near the eye, metres, keeps the ripples stepping.
const POOLS_NEAR: f32 = 40.0;
const COMMON: &str = concat!(
    gated_shader!("common"),
    "\n",
    include_str!("shaders/land.wgsl"),
    "\n",
    include_str!("shaders/air_model.wgsl"),
    "\n",
    include_str!("shaders/air_sky.wgsl")
);
const SCENE: &str = gated_shader!("scene");
/// The outside corners' edges.
#[cfg(feature = "natural-edges")]
const CORNER_EDGES: &str = concat!(include_str!("shaders/corners.wgsl"), "\n");
#[cfg(not(feature = "natural-edges"))]
const CORNER_EDGES: &str = "";
const MATERIALS: &str = include_str!("shaders/materials.wgsl");
const FACE: &str = include_str!("shaders/face.wgsl");
const FULLSCREEN: &str = include_str!("shaders/fullscreen.wgsl");

/// The WGSL of each module, assembled from the shared files.
pub mod source {
    use super::{COMMON, CORNER_EDGES, FACE, FULLSCREEN, MATERIALS, SCENE};

    #[must_use]
    pub fn pick() -> String {
        include_str!("shaders/pick.wgsl").to_owned()
    }

    #[must_use]
    pub fn hiz_first() -> String {
        format!(
            "{}\n{}",
            include_str!("shaders/hiz.wgsl"),
            include_str!("shaders/hiz_first.wgsl")
        )
    }

    #[must_use]
    pub fn hiz_down() -> String {
        format!(
            "{}\n{}",
            include_str!("shaders/hiz.wgsl"),
            include_str!("shaders/hiz_down.wgsl")
        )
    }

    #[must_use]
    pub fn far() -> String {
        crate::far::source()
    }

    #[must_use]
    pub fn cull() -> String {
        include_str!("shaders/cull.wgsl").to_owned()
    }

    #[must_use]
    pub fn gbuffer() -> String {
        let src = format!(
            "enable wgpu_binding_array;\n{COMMON}\n{SCENE}\n{MATERIALS}\n{FACE}\n{CORNER_EDGES}{}\n{}\n{}",
            crate::object_shaders::gates(),
            include_str!("shaders/vista.wgsl"),
            gated_shader!("gbuffer")
        );
        #[cfg(target_os = "android")]
        let src = crate::tablet::gbuffer(src);
        src
    }

    /// `wgsl` ([`gbuffer`] or [`shadow_cast`]) where the device tests depth early: a rounded
    /// corner's arc is never nearer than its flat face.
    #[cfg(feature = "natural-edges")]
    #[must_use]
    pub fn corners_early(wgsl: &str) -> String {
        wgsl.replace(
            "@fragment\nfn fs_corner(",
            "@fragment @early_depth_test(less_equal)\nfn fs_corner(",
        )
        .replace(
            "@fragment\nfn fs_shadow_corner(",
            "@fragment @early_depth_test(greater_equal)\nfn fs_shadow_corner(",
        )
    }

    #[must_use]
    pub fn shadow_cast() -> String {
        format!("{}\n{}", gbuffer(), gated_shader!("shadow_cast"))
    }

    #[must_use]
    pub fn forward() -> String {
        format!(
            "{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
            gbuffer(),
            include_str!("shaders/sun_shadow.wgsl"),
            include_str!("shaders/lamp_types.wgsl"),
            gated_shader!("lamp_light"),
            include_str!("shaders/probe_types.wgsl"),
            include_str!("shaders/gi_light.wgsl"),
            include_str!("shaders/forward.wgsl"),
            include_str!("shaders/particles.wgsl"),
            include_str!("shaders/webs.wgsl"),
            include_str!("shaders/flames.wgsl"),
            include_str!("shaders/falls.wgsl"),
            include_str!("shaders/fountains.wgsl"),
            include_str!("shaders/body_fire.wgsl"),
            include_str!("shaders/blobs.wgsl"),
            include_str!("shaders/puffs.wgsl"),
            include_str!("shaders/smoke.wgsl"),
            include_str!("shaders/crown.wgsl"),
            include_str!("shaders/gates.wgsl"),
            include_str!("shaders/beacons.wgsl"),
            include_str!("shaders/beams.wgsl"),
            include_str!("shaders/bolts.wgsl"),
            include_str!("shaders/haze.wgsl")
        ) + "\n"
            + include_str!("shaders/fire_cards.wgsl")
            + "\n"
            + include_str!("shaders/flicker.wgsl")
            + "\n"
            + include_str!("shaders/vapour.wgsl")
            + "\n"
            + include_str!("shaders/smoke_cards.wgsl")
            + "\n"
            + include_str!("shaders/crown_cards.wgsl")
            + "\n"
            + include_str!("shaders/puff_cards.wgsl")
            + "\n"
            + include_str!("shaders/fogs.wgsl")
            + "\n"
            + include_str!("shaders/light_vapour.wgsl")
            + "\n"
            + include_str!("shaders/lobes.wgsl")
            + "\n"
            + include_str!("shaders/surge.wgsl")
    }

    /// [`forward`] where the device tests depth early: a liquid ball's surface is never nearer than
    /// its card, so its card's depth tells whether it can be seen.
    #[must_use]
    pub fn forward_early() -> String {
        forward().replace(
            "@fragment\nfn fs_blob(",
            "@fragment @early_depth_test(less_equal)\nfn fs_blob(",
        )
    }

    #[must_use]
    pub fn oit() -> String {
        format!(
            "{COMMON}\n{FULLSCREEN}\n{}",
            include_str!("shaders/oit.wgsl")
        )
    }

    /// `wgsl` with the parts between `//@lamps-apart` and `//@end` where the lamps have a pass of
    /// their own, else without them or with the lines after their `//@else`.
    fn lamps_apart(wgsl: &str, apart: bool) -> String {
        let mut keep = true;
        let mut out = String::with_capacity(wgsl.len());
        for line in wgsl.split_inclusive('\n') {
            match line.trim_end() {
                "//@lamps-apart" => keep = apart,
                "//@else" => keep = !apart,
                "//@end" => keep = true,
                _ if keep => out.push_str(line),
                _ => {}
            }
        }
        out
    }

    #[must_use]
    pub fn lighting() -> String {
        lamps_apart(&lighting_marked(), false)
    }

    /// The lighting with its parts for [`lamps_apart`] marked.
    fn lighting_marked() -> String {
        let src = format!(
            "enable wgpu_binding_array;\n{COMMON}\n{FULLSCREEN}\n{MATERIALS}\n{}\n{}\n{}\n{}\n{}\n{}",
            include_str!("shaders/heavens.wgsl"),
            concat!(
                include_str!("shaders/rain.wgsl"),
                "\n",
                include_str!("shaders/shelter.wgsl")
            ),
            gated_shader!("lighting"),
            include_str!("shaders/sun_shadow.wgsl"),
            include_str!("shaders/lamp_types.wgsl"),
            gated_shader!("lamp_light")
        ) + "\n"
            + include_str!("shaders/probe_types.wgsl")
            + "\n"
            + include_str!("shaders/gi_light.wgsl");
        #[cfg(target_os = "android")]
        let src = crate::tablet::lighting(src);
        src
    }

    /// The lighting on a dry day, made without the rain's work.
    #[must_use]
    pub fn lighting_dry() -> String {
        dry(&lighting())
    }

    fn dry(lighting: &str) -> String {
        lighting.replace("const RAINS: bool = true;", "const RAINS: bool = false;")
    }

    /// The lighting that reads the lamps' light from their own pass ([`lamps`]), where the ground
    /// can be wet or on a dry day.
    #[must_use]
    pub fn split(rains: bool) -> String {
        let lighting = lamps_apart(&lighting_marked(), true);
        if rains {
            lighting
        } else {
            dry(&lighting)
        }
    }

    /// The lamps' own pass (`fs_lamps`): the lighting ([`split`]) up to the lamps' light alone, for
    /// the pixels in rooms or for those outdoors.
    #[must_use]
    pub fn lamps(rains: bool, indoors: bool) -> String {
        let (of, indoor) = if indoors { (1, "true") } else { (2, "false") };
        split(rains)
            .replace(
                "const SPLIT_LAMPS: bool = true;",
                "const SPLIT_LAMPS: bool = false;",
            )
            .replace(
                "const LAMPS_ONLY: bool = false;",
                "const LAMPS_ONLY: bool = true;",
            )
            .replace(
                "const LAMPS_OF: u32 = 0u;",
                &format!("const LAMPS_OF: u32 = {of}u;"),
            )
            .replace(
                "    let indoor = (bits & G_INDOOR) != 0u;\n    let foliage",
                &format!("    let indoor = {indoor};\n    let foliage"),
            )
    }

    #[must_use]
    pub fn wet_ground() -> String {
        format!(
            "{COMMON}\n{}\n{}\n{}",
            include_str!("shaders/rain.wgsl"),
            include_str!("shaders/shelter.wgsl"),
            include_str!("shaders/wet_ground.wgsl")
        )
    }

    #[must_use]
    pub fn roofs() -> String {
        crate::weather::ROOFS_WGSL.to_owned()
    }

    #[must_use]
    pub fn clusters() -> String {
        clusters_of(false)
    }

    fn clusters_of(apart: bool) -> String {
        format!(
            "{COMMON}\n{}\n{}\n{}",
            include_str!("shaders/lamp_types.wgsl"),
            include_str!("shaders/flicker.wgsl"),
            lamps_apart(include_str!("shaders/clusters.wgsl"), apart)
        )
    }

    /// [`clusters`] that leave out the lamps whose rooms do not reach them. Where the lamps have a
    /// pass of their own; elsewhere it costs more than it saves (0.08 ms on an Intel Arc 140V).
    #[must_use]
    pub fn clusters_by_room() -> String {
        clusters_of(true)
    }

    #[must_use]
    pub fn lamp_rays() -> String {
        format!(
            "enable wgpu_ray_query;\n{COMMON}\n{CORNER_EDGES}{}\n{}",
            include_str!("shaders/lamp_types.wgsl"),
            gated_shader!("lamp_rays")
        )
    }

    #[must_use]
    pub fn clouds() -> String {
        format!(
            "enable wgpu_binding_array;\n{COMMON}\n{MATERIALS}\n{}\n{}",
            include_str!("shaders/clouds.wgsl"),
            include_str!("shaders/cloud_shape.wgsl")
        )
    }

    #[must_use]
    pub fn cloud_resolve() -> String {
        format!("{COMMON}\n{}", include_str!("shaders/cloud_resolve.wgsl"))
    }

    #[must_use]
    pub fn gtao() -> String {
        format!("{COMMON}\n{}", include_str!("shaders/gtao.wgsl"))
    }

    #[must_use]
    pub fn ao_filter() -> String {
        format!("{COMMON}\n{}", include_str!("shaders/ao_filter.wgsl"))
    }

    #[must_use]
    pub fn ao_blur() -> String {
        format!("{COMMON}\n{}", include_str!("shaders/ao_blur.wgsl"))
    }

    #[must_use]
    pub fn probes() -> String {
        format!(
            "enable wgpu_ray_query;\nenable wgpu_binding_array;\n{COMMON}\n{MATERIALS}\n{}\n{}\n{}",
            include_str!("shaders/lamp_types.wgsl"),
            include_str!("shaders/probe_types.wgsl"),
            include_str!("shaders/probes.wgsl")
        )
    }

    #[must_use]
    pub fn air_tables() -> String {
        format!(
            "{}\n{}",
            include_str!("shaders/air_model.wgsl"),
            include_str!("shaders/air_tables.wgsl")
        )
    }

    #[must_use]
    pub fn exposure() -> String {
        format!("{COMMON}\n{}", include_str!("shaders/exposure.wgsl"))
    }

    #[must_use]
    pub fn bloom() -> String {
        include_str!("shaders/bloom.wgsl").to_owned()
    }

    /// The air's froxels and their apply pass.
    #[must_use]
    pub fn air_froxels() -> String {
        format!("{COMMON}\n{}", crate::air::sources()[0])
    }

    #[must_use]
    pub fn air_apply() -> String {
        format!("{COMMON}\n{FULLSCREEN}\n{}", crate::air::sources()[1])
    }

    /// The light air's gathering compute and apply pass.
    #[must_use]
    pub fn air_light_gather() -> String {
        format!("{COMMON}\n{}", crate::air_light::sources()[0])
    }

    #[must_use]
    pub fn air_light_apply() -> String {
        format!("{COMMON}\n{}", crate::air_light::sources()[1])
    }

    /// A storm's bolts.
    #[must_use]
    pub fn sky_bolts() -> String {
        format!("{COMMON}\n{}", crate::sky_bolts::WGSL)
    }

    /// The rain and snow.
    #[must_use]
    pub fn precipitation() -> String {
        format!("{COMMON}\n{}", crate::weather::precip_wgsl())
    }

    #[must_use]
    pub fn water() -> String {
        format!(
            "enable wgpu_binding_array;\n{COMMON}\n{FULLSCREEN}\n{MATERIALS}\n{}\n{}\n{}\n{}\n{}\n{}",
            include_str!("shaders/heavens.wgsl"),
            include_str!("shaders/sun_shadow.wgsl"),
            include_str!("shaders/probe_types.wgsl"),
            include_str!("shaders/gi_light.wgsl"),
            include_str!("shaders/rain.wgsl"),
            include_str!("shaders/water.wgsl")
        )
    }

    /// The water's depth laid into the world's.
    #[must_use]
    pub fn water_merge() -> String {
        format!("{FULLSCREEN}\n{}", include_str!("shaders/water_merge.wgsl"))
    }

    #[must_use]
    pub fn cover() -> String {
        format!(
            "{COMMON}\n{}\n{}\n{}\n{}",
            include_str!("shaders/cover_types.wgsl"),
            include_str!("shaders/cover.wgsl"),
            include_str!("shaders/blades.wgsl"),
            include_str!("shaders/scatter.wgsl")
        )
    }

    #[must_use]
    pub fn cover_draw() -> String {
        format!(
            "{}\n{}\n{}\n{}",
            gbuffer(),
            include_str!("shaders/cover_types.wgsl"),
            gated_shader!("cover_draw"),
            gated_shader!("scatter_draw")
        )
    }

    #[must_use]
    pub fn water_sim() -> String {
        format!(
            "{COMMON}\n{}\n{}",
            crate::water::kernel_wgsl(),
            include_str!("shaders/water_sim.wgsl")
        )
    }

    #[must_use]
    pub fn tonemap() -> String {
        format!(
            "{COMMON}\n{FULLSCREEN}\n{}",
            include_str!("shaders/tonemap.wgsl")
        )
    }
}

/// The frame's passes, in order, with what each reads and writes.
#[must_use]
pub fn graph_decl() -> GraphDecl {
    GraphDecl {
        passes: vec![
            PassDecl::new("atmosphere", PassKind::Compute).writes(&["sky-tables"]),
            PassDecl::new("prepass", PassKind::Render)
                .reads(&["instances", "vertices", "far-terrain"])
                .writes(&["ground-depth"]),
            PassDecl::new("hiz", PassKind::Compute)
                .reads(&["ground-depth"])
                .writes(&["hiz"]),
            PassDecl::new("cull", PassKind::Compute)
                .reads(&["instances", "meshes", "hiz"])
                .writes(&["draw-args", "visible"]),
            PassDecl::new("cover", PassKind::Compute)
                .reads(&["land"])
                .writes(&["cover-draws"]),
            PassDecl::new("gbuffer", PassKind::Render)
                .reads(&[
                    "draw-args",
                    "cover-draws",
                    "visible",
                    "instances",
                    "vertices",
                    "materials",
                    "far-terrain",
                ])
                .writes(&[
                    "albedo", "normal", "surface", "motion", "ids", "objects", "depth",
                ]),
            PassDecl::new("shadow-cull", PassKind::Compute)
                .reads(&["instances", "meshes"])
                .writes(&["shadow-args", "shadow-visible"]),
            PassDecl::new("shadows", PassKind::Render)
                .reads(&[
                    "shadow-args",
                    "shadow-visible",
                    "instances",
                    "vertices",
                    "materials",
                ])
                .writes(&["shadow-atlas"]),
            PassDecl::new("shelter", PassKind::Render)
                .reads(&[
                    "shadow-args",
                    "shadow-visible",
                    "instances",
                    "vertices",
                    "materials",
                ])
                .writes(&["shelter"]),
            PassDecl::new("roofs", PassKind::Compute)
                .reads(&["shelter"])
                .writes(&["roofs"]),
            PassDecl::new("trails", PassKind::Render).writes(&["trails"]),
            PassDecl::new("clusters", PassKind::Compute)
                .reads(&["lamps"])
                .writes(&["clusters"]),
            PassDecl::new("lamp-shadows", PassKind::Compute)
                .reads(&["depth", "normal", "lamps", "rays"])
                .writes(&["lamp-shadows"]),
            PassDecl::new("wet ground", PassKind::Compute)
                .reads(&["depth", "normal", "surface", "shelter", "roofs", "land"])
                .writes(&["wet-ground"]),
            PassDecl::new("gtao", PassKind::Compute)
                .reads(&["depth"])
                .writes(&["ao-raw"]),
            PassDecl::new("ao gather", PassKind::Compute)
                .reads(&["ao-raw", "motion", "depth"])
                .writes(&["ao-gathered"]),
            PassDecl::new("ao blur", PassKind::Compute)
                .reads(&["ao-gathered"])
                .writes(&["ao"]),
            PassDecl::new("probes", PassKind::Compute)
                .reads(&["rays", "lamps", "materials", "vertices"])
                .writes(&["probes"]),
            PassDecl::new("mirror find", PassKind::Compute)
                .reads(&["depth", "surface", "ids", "materials"])
                .writes(&["mirror-pixels"]),
            PassDecl::new("mirror rays", PassKind::Compute)
                .reads(&[
                    "depth",
                    "normal",
                    "surface",
                    "ids",
                    "rays",
                    "lamps",
                    "materials",
                    "vertices",
                    "probes",
                    "mirror-pixels",
                ])
                .writes(&["mirror-rays"]),
            PassDecl::new("ripples", PassKind::Compute)
                .reads(&["land"])
                .writes(&["ripples"]),
            PassDecl::new("clouds", PassKind::Compute)
                .reads(&["depth", "sky-tables", "materials"])
                .writes(&["clouds"]),
            PassDecl::new("lamp light", PassKind::Render)
                .reads(&[
                    "albedo",
                    "normal",
                    "surface",
                    "depth",
                    "ids",
                    "materials",
                    "lamps",
                    "clusters",
                    "lamp-shadows",
                    "land",
                    "shelter",
                    "roofs",
                    "wet-ground",
                    "trails",
                ])
                .writes(&["lamp-light"]),
            PassDecl::new("lighting", PassKind::Render)
                .reads(&[
                    "lamp-light",
                    "albedo",
                    "normal",
                    "surface",
                    "depth",
                    "sky-tables",
                    "materials",
                    "shadow-atlas",
                    "lamps",
                    "clusters",
                    "lamp-shadows",
                    "ao",
                    "probes",
                    "land",
                    "clouds",
                    "shelter",
                    "roofs",
                    "wet-ground",
                    "trails",
                ])
                .writes(&["hdr", "reactive"]),
            PassDecl::new("mirrors", PassKind::Render)
                .reads(&[
                    "lamp-light",
                    "hdr",
                    "albedo",
                    "normal",
                    "surface",
                    "depth",
                    "ids",
                    "materials",
                    "lamps",
                    "clusters",
                    "lamp-shadows",
                    "mirror-rays",
                    "ao",
                    "probes",
                ])
                .writes(&["hdr", "mirror-history"]),
            PassDecl::new("water depth", PassKind::Render)
                .reads(&["depth", "surface", "ids", "land"])
                .writes(&["water-depth", "motion"]),
            PassDecl::new("water", PassKind::Render)
                .reads(&[
                    "water-depth",
                    "hdr",
                    "depth",
                    "surface",
                    "ripples",
                    "land",
                    "sky-tables",
                    "shadow-atlas",
                    "probes",
                    "materials",
                    "reactive",
                ])
                .writes(&["hdr", "reactive"]),
            PassDecl::new("water merge", PassKind::Render)
                .reads(&["water-depth"])
                .writes(&["depth"]),
            PassDecl::new("puddles", PassKind::Render)
                .reads(&["hdr", "depth", "land", "shelter", "sky-tables", "probes"])
                .writes(&["hdr"]),
            PassDecl::new("ice", PassKind::Render)
                .reads(&[
                    "draw-args",
                    "visible",
                    "hdr",
                    "depth",
                    "materials",
                    "sky-tables",
                    "shadow-atlas",
                    "probes",
                ])
                .writes(&["hdr", "depth"]),
            PassDecl::new("haze", PassKind::Render)
                .reads(&["depth", "hdr", "particles"])
                .writes(&["hdr"]),
            PassDecl::new("vapor light", PassKind::Render)
                .reads(&[
                    "materials",
                    "particles",
                    "shadow-atlas",
                    "lamps",
                    "clusters",
                    "probes",
                ])
                .writes(&["ball-light"]),
            PassDecl::new("vapor half", PassKind::Render)
                .reads(&[
                    "ball-light",
                    "depth",
                    "materials",
                    "sky-tables",
                    "particles",
                    "shadow-atlas",
                    "lamps",
                    "clusters",
                    "probes",
                ])
                .writes(&["vapour"]),
            PassDecl::new("translucent", PassKind::Render)
                .reads(&[
                    "draw-args",
                    "visible",
                    "depth",
                    "hdr",
                    "materials",
                    "sky-tables",
                    "particles",
                    "shadow-atlas",
                    "lamps",
                    "clusters",
                    "probes",
                    "reactive",
                    "vapour",
                ])
                .writes(&["hdr", "oit", "reactive", "added"]),
            PassDecl::new("translucent objects", PassKind::Render)
                .reads(&["draw-args", "visible", "depth", "materials", "objects"])
                .writes(&["objects"]),
            PassDecl::new("oit", PassKind::Render)
                .reads(&["oit", "hdr"])
                .writes(&["hdr"]),
            PassDecl::new("weather", PassKind::Render)
                .reads(&["depth", "hdr", "land", "shelter", "reactive"])
                .writes(&["hdr", "reactive"]),
            PassDecl::new("air", PassKind::Compute)
                .reads(&["shadow-atlas"])
                .writes(&["air"]),
            PassDecl::new("air apply", PassKind::Render)
                .reads(&["air", "depth", "hdr"])
                .writes(&["hdr"]),
            PassDecl::new("faded depth", PassKind::Render)
                .reads(&["draw-args", "visible", "depth", "materials"])
                .writes(&["faded-depth"]),
            PassDecl::new("faded", PassKind::Render)
                .reads(&[
                    "draw-args",
                    "visible",
                    "faded-depth",
                    "depth",
                    "hdr",
                    "materials",
                    "sky-tables",
                    "shadow-atlas",
                    "lamps",
                    "clusters",
                    "probes",
                    "reactive",
                    "motion",
                ])
                .writes(&["hdr", "reactive", "motion", "objects"]),
            PassDecl::new("exposure", PassKind::Compute)
                .reads(&["hdr", "added"])
                .writes(&["exposure"]),
            PassDecl::new("bloom", PassKind::Compute)
                .reads(&["hdr", "depth"])
                .writes(&["bloom"]),
            PassDecl::new("tonemap", PassKind::Render)
                .reads(&["hdr", "bloom", "exposure", "depth", "objects", "ids"])
                .writes(&["ldr"]),
            PassDecl::new("world marks", PassKind::Render)
                .reads(&["depth", "ui"])
                .writes(&["ui"]),
            PassDecl::new("resolve", PassKind::Render)
                .reads(&["ldr", "depth", "motion", "ids", "reactive"])
                .writes(&["picture"]),
            PassDecl::new("ui blur down", PassKind::Render)
                .reads(&["picture", "ui"])
                .writes(&["blur a"]),
            PassDecl::new("ui blur across", PassKind::Render)
                .reads(&["blur a"])
                .writes(&["blur b"]),
            PassDecl::new("ui blur up and down", PassKind::Render)
                .reads(&["blur b"])
                .writes(&["blur"]),
        ]
        .into_iter()
        // Each later round: the world, the earlier rounds and the UI before it, blurred again.
        .chain(
            crate::frost::ROUND_PASSES
                .iter()
                .flat_map(|[stack, across, down]| {
                    [
                        PassDecl::new(stack, PassKind::Render)
                            .reads(&["picture", "ui", "blur"])
                            .writes(&["blur a"]),
                        PassDecl::new(across, PassKind::Render)
                            .reads(&["blur a"])
                            .writes(&["blur b"]),
                        PassDecl::new(down, PassKind::Render)
                            .reads(&["blur b"])
                            .writes(&["blur"]),
                    ]
                }),
        )
        .chain([PassDecl::new("composite", PassKind::Render)
            .reads(&["picture", "ui", "blur"])
            .writes(&["output"])])
        .collect(),
        imported: vec![
            "instances",
            "meshes",
            "vertices",
            "materials",
            "far-terrain",
            "lamps",
            "rays",
            "land",
            "ui",
            "particles",
        ],
        // The mirrors' history is read by the next frame's lighting.
        exported: vec!["motion", "ids", "output", "mirror-history"],
    }
}

/// The curve the HDR image is tone mapped through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToneCurve {
    /// Khronos PBR Neutral: the low and middle range as they are, the highlights rolled off.
    #[default]
    Neutral,
    /// ACES, render-hifi's fit: filmic, with a toe that deepens the dark.
    Aces,
    /// AgX: filmic, keeping hue as highlights go to white.
    Agx,
}

impl ToneCurve {
    /// The frame uniform's word for it.
    #[must_use]
    pub fn word(self) -> f32 {
        match self {
            Self::Neutral => 0.0,
            Self::Aces => 1.0,
            Self::Agx => 2.0,
        }
    }
}

pub use crate::post::{Calibration, Exposure};

/// The light rooms closed to the sky take, lux per unit of the client's indoor light (its 0.2
/// ambient and the lamps' stand-in): a lamp-lit room's few hundred lux.
pub const ROOM_LUX: f32 = 400.0;

/// What one frame looks at: the camera, the light, and whether the portal walk reached the
/// outside (the sky is drawn only then).
#[derive(Debug, Clone, Copy)]
pub struct View<'a> {
    pub camera: &'a Camera,
    pub light: &'a SkyLight,
    pub outside: bool,
    /// The flat light rooms take (the sun never reaches them): see [`indoor_light`].
    pub indoor: glam::Vec3,
    /// The same in scene units, for the physical calibration: see [`indoor_physical`].
    pub indoor_physical: glam::Vec3,
    /// Whether the rooms are lit by their lamps, not the lamps' stand-in.
    pub lamps_lit: bool,
    /// Whether the eye is in a room sealed from the sky: the exposure is held to
    /// [`crate::post::ROOM_EXPOSURE`] there.
    pub sealed: bool,
    /// The far terrain, drawn after the instances when the outside is seen.
    pub far: Option<&'a crate::far::FarTerrain>,
    /// Each cell slot's screen rectangle this frame.
    pub rects: &'a [crate::cells::Rect],
    /// The moons and the cloud deck, when the region's sky objects are loaded.
    pub heavens: Option<&'a crate::heavens::HeavensNow>,
    /// The lamps that can reach the view, nearest first ([`crate::lamps::frame_lamps`]).
    pub lamps: &'a [crate::lamps::Lamp],
    /// Each of `lamps`' rooms, as (first, count) into `room_boxes`; none for everywhere.
    pub lamp_rooms: &'a [(u32, u32)],
    /// The rooms' boxes, least and greatest corners.
    pub room_boxes: &'a [(glam::Vec3, glam::Vec3)],
    /// The lamps that light the probes' rays ([`crate::lamps::probe_lamps`]).
    pub probe_lamps: &'a [crate::lamps::Lamp],
    /// The flames seen, nearest first ([`crate::flames::frame_flames`]).
    pub flames: &'a [crate::flames::Flame],
    /// The waterfalls' pieces seen, as `falls.wgsl` reads them ([`crate::falls::frame_falls`]).
    pub falls: &'a [u8],
    /// Each of `falls`' pieces' distance from the eye, far to near.
    pub fall_distances: &'a [f32],
    /// The most fall pieces a frame can hold ([`crate::falls::fall_room`]).
    pub fall_room: usize,
    /// The fountains' jets, as `fountains.wgsl` reads them ([`crate::fountains::frame_jets`]).
    pub jets: &'a [u8],
    /// Where the bodies near the eye stand (their feet): they stir the water.
    pub bodies: &'a [glam::Vec3],
    /// How far the waves lift the water over its level where each of `bodies` stands.
    pub body_water: &'a [f32],
    /// The placed models' waters, which the ripples take for water ([`crate::water::ModelWater`]).
    pub model_water: &'a [crate::water::ModelWater],
    /// The models' ground round the eye the cover grows on ([`crate::model_ground::grid`]), and
    /// how many times it has been laid (it changed when that did).
    pub model_ground: (u64, &'a [f32]),
    /// Where the shadows stand (their feet), nearest first: each pools darkness round it.
    pub umbrae: &'a [glam::Vec3],
    /// What the objects standing on the land clear of cover (x, y and radius).
    pub clearings: &'a [glam::Vec3],
    /// This frame's particles, sorted and batched ([`crate::particles::Particles::collect`]).
    pub particles: Option<&'a crate::particles::Particles>,
    /// The interface's picture, when it has triangles standing in the world to draw against the
    /// world's depth.
    pub overlay: Option<&'a crate::overlay::Overlay>,
    /// The room the eye stands in, when it does: no rain falls in it.
    pub eye_room: Option<&'a crate::cells::Volume>,
}

/// The constants of a pipeline that marches vapour of `kind` alone (`puffs.wgsl`'s `PUFF_ONLY`), or
/// of every kind.
fn puff_constants(kind: Option<u8>) -> Vec<(&'static str, f64)> {
    kind.map(|k| ("PUFF_ONLY", f64::from(k)))
        .into_iter()
        .collect()
}

/// The drawn pixels a level's mean triangle edge must cover before it gives way to the next: the
/// detail Object Detail asks for past the game's own distances, never finer than the picture can
/// show. Off: a mean edge misjudges foliage, whose coarser levels look fuller at low drawn sizes.
pub const LOD_PIXELS: f32 = 0.0;

/// What a distance is multiplied by before the degrade switches: this view's screen-size scale
/// against [`DEGRADE_FOV_Y`]'s, over `bias` (zero when `bias` keeps every near level).
#[must_use]
pub fn lod_scale(camera: &Camera, bias: f32) -> f32 {
    if bias > 0.0 {
        pyreal_primitives::num::math::tanf(camera.fov_y * 0.5)
            / pyreal_primitives::num::math::tanf(DEGRADE_FOV_Y.to_radians() * 0.5)
            / bias
    } else {
        0.0
    }
}

/// The Object Detail share a room's reach from outdoors is judged at, whatever the setting: the
/// menu's most, as the building's shell stays drawn ([`crate::cells::Cell::reach`]).
pub const ROOM_BIAS: f32 = 4.0;

/// What a distance is multiplied by before a room's reach from outdoors: [`lod_scale`] at
/// [`ROOM_BIAS`], zero when `bias` keeps every near level.
#[must_use]
pub fn room_scale(camera: &Camera, bias: f32) -> f32 {
    if bias > 0.0 {
        lod_scale(camera, ROOM_BIAS)
    } else {
        0.0
    }
}

/// The world ambient a room is lit by with no lamp near: the client's 0.2 white.
pub const INDOOR_AMBIENT: f32 = 0.2;
/// What stands in for the lamps' light burned into rooms when the lamps are not lit per pixel.
pub const LAMP_STAND_IN: f32 = 0.4;

/// The client's world ambient: the sky's for an eye outdoors or in a room open to the sky, and a
/// dim white for any other.
#[must_use]
pub fn world_ambient(light: &SkyLight, open_to_sky: bool) -> glam::Vec3 {
    if open_to_sky {
        light.ambient
    } else {
        glam::Vec3::splat(INDOOR_AMBIENT)
    }
}

/// The light rooms take: the client's world ambient ([`world_ambient`]), in a sealed room at least
/// the light's floor, and the lamps' stand-in there when the lamps are not lit per pixel
/// (`lamps_lit` false).
#[must_use]
pub fn indoor_light(light: &SkyLight, open_to_sky: bool, lamps_lit: bool) -> glam::Vec3 {
    let ambient = world_ambient(light, open_to_sky);
    if open_to_sky {
        ambient + light.sun_strength * 0.2
    } else {
        ambient.max(light.floor) + if lamps_lit { 0.0 } else { LAMP_STAND_IN }
    }
}

/// A sealed room's flat light as the physical look draws it (`flat`, over the client's own:
/// [`crate::ambience::ROOM_AMBIENT`]) with `floor` under it. The floor is on the client's scale,
/// so one at [`INDOOR_AMBIENT`] or under leaves the room as it is drawn, and it brightens evenly
/// from there to the room's whole light.
#[must_use]
pub fn floored_room(flat: f32, floor: glam::Vec3) -> glam::Vec3 {
    let share = (floor - INDOOR_AMBIENT) / (1.0 - INDOOR_AMBIENT);
    flat + (1.0 - flat) * share.clamp(glam::Vec3::ZERO, glam::Vec3::ONE)
}

/// [`indoor_light`] in scene units: a room open to the sky takes the sky's scale, any other
/// [`ROOM_LUX`].
#[must_use]
pub fn indoor_physical(light: &SkyLight, open_to_sky: bool, lamps_lit: bool) -> glam::Vec3 {
    let retail = indoor_light(light, open_to_sky, lamps_lit);
    let lin = glam::Vec3::new(linear(retail.x), linear(retail.y), linear(retail.z));
    if open_to_sky {
        lin * crate::sky::sky_lux(light.daylight) / crate::sky::SCENE_LUX
    } else {
        lin * ROOM_LUX / crate::sky::SCENE_LUX
    }
}

/// The light a room takes from no lamp, luma in scene units: what the eye's exposure is carried by
/// from a room open to the sky into a sealed one, and back.
#[must_use]
pub fn rooms_luma(
    light: &SkyLight,
    open_to_sky: bool,
    rooms: Option<(pyreal_assets::art_pack::RoomLight, f32)>,
) -> f32 {
    crate::ambience::luma(if open_to_sky {
        indoor_physical(light, true, true)
    } else {
        let l = floored_room(crate::ambience::room_words(rooms)[0][0], light.floor);
        glam::Vec3::new(linear(l.x), linear(l.y), linear(l.z)) * ROOM_LUX / crate::sky::SCENE_LUX
    })
}

fn linear(v: f32) -> f32 {
    pyreal_primitives::num::math::powf(v.clamp(0.0, 1.0), 2.2)
}

/// Scene units per unit of retail's linear light for a room's lamps: in a room open to the sky the
/// outdoors' own, a sunlit face's sun and sky over retail's sum of them, so a lamp-lit room keeps
/// retail's ratio to that face (never past the sky's scale); in any other [`ROOM_LUX`].
#[must_use]
pub fn room_lamp_scale(light: &SkyLight, open_to_sky: bool) -> f32 {
    if !open_to_sky {
        return ROOM_LUX / crate::sky::SCENE_LUX;
    }
    let luma = |c: glam::Vec3| c.dot(glam::Vec3::new(0.2126, 0.7152, 0.0722));
    let sky = crate::sky::sky_lux(light.daylight) / crate::sky::SCENE_LUX;
    let summed = (light.ambient + light.sun).min(glam::Vec3::ONE);
    let summed = luma(glam::Vec3::new(
        linear(summed.x),
        linear(summed.y),
        linear(summed.z),
    ));
    if summed <= 1e-6 {
        return sky;
    }
    (luma(light.sun_light + light.sky_light) / summed).min(sky)
}

/// How far past retail's white the lamps may light a face outdoors at noon: 1 is retail's clamp.
pub const DAY_GLOW: f32 = 1.25;

/// The most a face outdoors takes from the sun, the sky and its lamps together, scene units: by day
/// retail's white (a sunlit face's `sun_light` and `sky_light` over retail's clamped sum of them)
/// times [`DAY_GLOW`], loosened as the sun goes, so the night's lamps keep their light.
#[must_use]
pub fn lamp_ceiling(light: &SkyLight, sun_light: glam::Vec3, sky_light: glam::Vec3) -> f32 {
    let luma = |c: glam::Vec3| c.dot(glam::Vec3::new(0.2126, 0.7152, 0.0722));
    let summed = (light.ambient + light.sun).min(glam::Vec3::ONE);
    let summed = luma(glam::Vec3::new(
        linear(summed.x),
        linear(summed.y),
        linear(summed.z),
    ));
    let white = luma(sun_light + sky_light) / summed.max(1e-6);
    white * DAY_GLOW / crate::sky::sun_share(light.daylight).max(1e-6)
}

/// The sun's and the sky's light (`outdoors`) as the frame has them: no sun where no outdoors is
/// seen, and in a sealed place the room's own light for the sky's, so a surface that isn't marked
/// as a room's is lit as one all the same.
#[must_use]
pub fn outdoor_light(
    outdoors: (glam::Vec3, glam::Vec3),
    room: glam::Vec3,
    outside: bool,
    sealed: bool,
) -> (glam::Vec3, glam::Vec3) {
    let (sun, sky) = outdoors;
    match (outside, sealed) {
        (true, _) => (sun, sky),
        (false, false) => (glam::Vec3::ZERO, sky),
        (false, true) => (glam::Vec3::ZERO, room),
    }
}

/// The outdoor lamps' light `lamps` (luma, scene units) on a face that has `own` from the sun and
/// sky, eased under `ceiling` ([`lamp_ceiling`]) as retail clamps their sum (`lamps_held` in
/// common.wgsl): by day a lamp shows in the shade and hardly on a sunlit face.
#[must_use]
pub fn lamps_held(lamps: f32, own: f32, ceiling: f32) -> f32 {
    let room = (ceiling - own).max(1e-6);
    lamps * room / (lamps + room)
}

/// The range rings round the player: their middle, render space, their radii in metres (0: none) and
/// how strongly they are drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RangeRings {
    pub at: glam::Vec3,
    pub radii: [f32; 2],
    pub strength: f32,
}

/// The frame uniform's bytes.
pub const FRAME_SIZE: u64 = if cfg!(feature = "natural-edges") {
    9088
} else {
    9072
};
/// Where the waypoint's ring lies in the frame uniform: after the shadows' pools of darkness.
const WAYPOINT_AT: usize = 1216;
/// Where the navigation marks lie in the frame uniform: after the pictures' mip bias.
const NAV_AT: usize = 1456;
/// Where the land's passability lies in the frame uniform: last, after the navigation marks.
const LAND_AT: usize = NAV_AT + 16 + NAV_MARKS * 32 + NAV_MARKS / NAV_GROUP * 16;
/// The most shadows' pools of darkness a frame lays.
pub const UMBRAE: usize = 8;
/// A shadow's pool of darkness's radius, metres.
pub const UMBRA_RADIUS: f32 = 0.9;
/// The light clusters: a tile's side in target pixels, the tiles the buffers first hold (a
/// 4096x2304 target; a larger one grows them), and the depth slices out to the lamps' reach.
pub const CLUSTER_TILE: u32 = 64;
pub const CLUSTER_TILES: (u32, u32) = (64, 36);
pub const CLUSTER_SLICES: u32 = 24;

/// The cluster tiles across and down a `width` by `height` target: every pixel in one.
#[must_use]
pub fn cluster_tiles_for(width: u32, height: u32) -> (u32, u32) {
    (
        width.div_ceil(CLUSTER_TILE).max(1),
        height.div_ceil(CLUSTER_TILE).max(1),
    )
}

/// The cluster buffers' bytes for `tiles` tiles: how much of the lists is taken, then where each
/// cluster's lamps begin and their number; and what each lamp gives off this frame, then the
/// lists, each cluster taking what its lamps need of [`CLUSTER_SHARE`] a cluster.
#[must_use]
pub fn cluster_bytes(tiles: u32) -> (u64, u64) {
    let clusters = u64::from(tiles) * u64::from(CLUSTER_SLICES);
    let lists = (clusters * CLUSTER_SHARE).max(if tiles > 1 { CLUSTER_LEAST } else { 0 });
    let now = crate::lamps::MAX_FRAME_LAMPS as u64 * LAMP_NOW_SIZE;
    ((clusters * 2 + 1) * 4, now + lists * 4)
}
/// What the cluster build writes for each lamp, bytes (`LampNow` in the shaders).
const LAMP_NOW_SIZE: u64 = 48;
/// The lists' room, lamps a cluster of the whole view: a crowd fills a few slices with hundreds.
pub const CLUSTER_SHARE: u64 = 48;
/// The least room of the lists, lamps: a small window shows as great a crowd.
const CLUSTER_LEAST: u64 = 1 << 19;
/// Where the clusters' first slice ends, metres.
pub const CLUSTER_NEAR: f32 = 0.5;
/// How near the eye a lamp's light must reach for its shadows to be ray traced, metres.
pub const RAY_SHADOW_REACH: f32 = 20.0;
/// The bounce light's probes round the eye: across, along and up, and their spacing in metres.
pub const PROBE_DIMS: (u32, u32, u32) = (32, 32, 8);
pub const PROBE_SPACING: (f32, f32, f32) = (4.0, 4.0, 3.0);
/// The probes traced each frame once the grid has settled: one in this many.
pub const PROBE_SHARE: u32 = 4;
/// The probes round the eye traced every frame (`NEAR` in the shader).
const PROBE_NEAR: u32 = 12 * 12 * 4;
/// The least of a new trace a probe takes, once its first traces are averaged.
pub const PROBE_BLEND: f32 = 0.05;
/// The most the time of day moves in a frame as it runs (a hundredth of a day); past it the
/// time was set (`@tod`, `@day`) and the eye and the bounce light start again.
pub const TIME_CUT: f32 = 0.01;
/// The frames the eye takes the new light at once after the time is set, while the bounce
/// light's first traces settle.
pub const TIME_CUT_FRAMES: u32 = 12;
/// A probe's bytes (`Probe` in the shaders).
const PROBE_BYTES: u64 = 80;
/// Where the frame uniform's feature flags (`switches.w`) lie, bytes.
const FRAME_WORD_FLAGS: u64 = 316;

/// The frame uniform's feature flags (`switches.w`).
pub mod flags {
    pub const PHYSICAL: u32 = 1;
    pub const SHADOWS: u32 = 2;
    pub const LAMPS: u32 = 4;
    pub const AO: u32 = 8;
    pub const GI: u32 = 16;
    pub const ATMOSPHERE: u32 = 32;
    pub const LAMP_RAYS: u32 = 64;
    pub const WATER: u32 = 128;
    pub const COVER: u32 = 256;
    pub const RELIEF: u32 = 512;
    pub const HEIGHT_BLEND: u32 = 1024;
    pub const TRIPLANAR: u32 = 2048;
    pub const DETAIL: u32 = 4096;
    pub const MACRO: u32 = 8192;
    pub const WEBS: u32 = 16384;
    pub const DISTANT: u32 = 32768;
    pub const PARTICLES_ONCE: u32 = 65536;
    /// The marched vapour lit without the lamps ([`crate::diagnose`]).
    pub const VAPOUR_DARK: u32 = 131_072;
    /// The mirrors' rays were traced (`probes.wgsl` `mirror`).
    pub const MIRROR_RAYS: u32 = 262_144;
    /// Last frame's picture is in the scene copy (none after the targets are made anew).
    pub const LAST_FRAME: u32 = 524_288;
    /// Metal and mirrors mirror nothing round them ([`crate::diagnose`]'s `mirrors`).
    pub const NO_MIRRORS: u32 = 1_048_576;
    /// Retail's acid is drawn as ooze (`SurfaceKind::Ooze`) and its lava live
    /// (`SurfaceKind::Lava`): Animated Magma & Acid ([`crate::renderer::Renderer::magma_on`]).
    pub const OOZE: u32 = 2_097_152;
}

/// The surfaces' depth, each on its own so its cost and its look can be told
/// apart; drawn under the physical calibration only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Surfaces {
    /// Depth mapping's level, 0 (Off) to [`RELIEF_HIGH`]: a row of [`RELIEF_LEVELS`].
    pub relief: u8,
    /// How round stone's outside corners are, millimetres of radius (0: square).
    #[cfg(feature = "natural-edges")]
    pub corners: u16,
    /// Whether those corners' outlines are cut round too, or their light alone.
    #[cfg(feature = "natural-edges")]
    pub corner_outline: bool,
    /// Ground layers blended by their heights, where they have them.
    pub height_blend: bool,
    /// Steep ground's pictures projected along the slope.
    pub triplanar: bool,
    /// Fine bends on the ground close to the eye.
    pub detail: bool,
    /// Tint and a second, turned placement of the ground's pictures across large areas.
    pub macro_variation: bool,
    /// The distant ground's shape, colour, rough bends, grain and hill shadows, past about 50 m.
    pub distant: bool,
}

impl Surfaces {
    pub const ALL: Self = Self {
        relief: RELIEF_HIGH,
        #[cfg(feature = "natural-edges")]
        corners: 0,
        #[cfg(feature = "natural-edges")]
        corner_outline: true,
        height_blend: true,
        triplanar: true,
        detail: true,
        macro_variation: true,
        distant: true,
    };
    pub const NONE: Self = Self {
        relief: 0,
        #[cfg(feature = "natural-edges")]
        corners: 0,
        #[cfg(feature = "natural-edges")]
        corner_outline: false,
        height_blend: false,
        triplanar: false,
        detail: false,
        macro_variation: false,
        distant: false,
    };

    /// The frame's feature flags these turn on.
    #[must_use]
    pub fn flags(self) -> u32 {
        [
            (self.relief_level()[0] > 0.0, flags::RELIEF),
            (self.height_blend, flags::HEIGHT_BLEND),
            (self.triplanar, flags::TRIPLANAR),
            (self.detail, flags::DETAIL),
            (self.macro_variation, flags::MACRO),
            (self.distant, flags::DISTANT),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .fold(0, |f, (_, bit)| f | bit)
    }

    /// What [`Self::relief`] draws, a row of [`RELIEF_LEVELS`].
    #[must_use]
    pub fn relief_level(self) -> [f32; 4] {
        RELIEF_LEVELS[usize::from(self.relief).min(RELIEF_LEVELS.len() - 1)]
    }

    /// How round stone's outside corners are drawn, metres: square without depth mapping.
    #[cfg(feature = "natural-edges")]
    #[must_use]
    pub fn corner_radius(self) -> f32 {
        if self.relief_level()[0] > 0.0 {
            f32::from(self.corners) / 1000.0
        } else {
            0.0
        }
    }
}

impl Default for Surfaces {
    fn default() -> Self {
        Self::ALL
    }
}

/// Steep ground takes its pictures stood up along the slope from this up-facing (a triangle's
/// normal's height), and wholly by `TRIPLANAR_WHOLE` (`gbuffer.wgsl` keeps the same).
pub const TRIPLANAR_FROM: f32 = 0.8;
pub const TRIPLANAR_WHOLE: f32 = 0.6;
/// Depth mapping's levels (render-hifi's, ported), Off to High: how deep a material's height
/// reaches, metres (none: no parallax and no self-shadow); the share of its steps searched; how
/// strongly a pack material's normal bends a retail picture's surface; how far off it shows, metres.
pub const RELIEF_LEVELS: [[f32; 4]; 4] = [
    [0.0, 0.0, 0.0, 0.0],
    [0.0, 0.0, 0.7, 0.0],
    [0.06, 0.5, 0.85, 20.0],
    [0.12, 1.0, 1.0, 35.0],
];
/// Depth mapping's greatest level.
pub const RELIEF_HIGH: u8 = 3;
/// How round stone's outside corners are drawn, millimetres of radius.
#[cfg(feature = "natural-edges")]
pub const CORNER_RADIUS: u16 = 150;
/// What a polygon with corners to round needs of its shader.
#[cfg(feature = "natural-edges")]
const CORNERS: Effects = Effects::of(&[crate::object_shaders::Effect::Corner]);
/// Where the ground's close detail has faded out, metres from the eye.
pub const DETAIL_REACH: f32 = 18.0;
/// The lamps whose light a surface's relief shades: the nearest this many.
pub const KEY_LAMPS: usize = 4;
/// The cull parameters' bytes: six planes, the view-projection, the instance count, the
/// pyramid's description, the degrade scale and the eye.
pub const CULL_PARAMS_SIZE: u64 = 336;
/// How much farther each cascade's casters seem to the degrade than to the eye: the shadow of a
/// coarser level is as good, and the cascades hold far more of the world than the view.
pub const CASCADE_DEGRADE: [f32; 4] = [3.0, 6.0, 12.0, 24.0];

/// How much farther cascade `c`'s casters seem to the degrade at the degrade bias `bias`: past 1
/// the casters' distances grow as its square root, not with it, as the eye's do.
#[must_use]
pub fn caster_degrade(c: usize, bias: f32) -> f32 {
    CASCADE_DEGRADE[c.min(CASCADE_DEGRADE.len() - 1)] * bias.max(1.0).sqrt()
}
/// The stride of the cascades' cull parameters in their buffer.
const SHADOW_PARAMS_STRIDE: u64 = 512;

/// The vertical field of view the dats' degrade distances are kept at: the client's 90 degrees
/// across a 16:9 view. A narrower view keeps detail further out, as screen size asks.
pub const DEGRADE_FOV_Y: f32 = 58.7;

/// What is highlighted, by object number: the selected object (outlined, with its target ring
/// round its feet) and the hovered one (outlined).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Selection {
    pub selected: Option<u32>,
    pub hovered: Option<u32>,
    /// The target ring under the selected object: where its feet are and its radius, metres.
    pub ring: Option<(glam::Vec3, f32)>,
    /// The ring's and the selected outline's colour, packed `0xAABBGGRR`; zero for the default.
    pub colour: u32,
    /// The selected object is drawn as it is, with no outline, ring or lift.
    pub unmarked: bool,
}

/// The teleport aim's mark: a ring on the ground round where it lands and a pillar of light
/// rising from it, both kept a few pixels wide however far off it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TeleMark {
    /// Where it lands, render space.
    pub at: glam::Vec3,
}

/// The teleport mark's sizes for a camera `distance` metres off with vertical field of view
/// `fov_y` on a target `height` pixels tall: the ring's radius, the pillar's radius and its
/// height, metres.
#[must_use]
pub fn tele_mark_sizes(distance: f32, fov_y: f32, height: u32) -> (f32, f32, f32) {
    #[allow(clippy::cast_precision_loss)] // target sizes are a few thousand
    let per_px =
        distance * 2.0 * pyreal_primitives::num::math::tanf(fov_y * 0.5) / height.max(1) as f32;
    (
        (16.0 * per_px).max(1.2),
        (2.5 * per_px).max(0.12),
        (140.0 * per_px).max(6.0),
    )
}

/// The waypoint's ring: laid on the ground round its middle, with an arrow on its rim
/// pointing the way to the waypoint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaypointMark {
    /// Its middle (the player's feet), render space.
    pub at: glam::Vec3,
    /// Metres from its middle to its rim.
    pub radius: f32,
    /// The way the arrow points, east and north, of unit length.
    pub way: glam::Vec2,
    /// The object it rings, by number, which it is not laid over.
    pub around: Option<u32>,
}

/// The most navigation marks a frame lays: the frame uniform holds this many.
pub const NAV_MARKS: usize = 128;
/// How many marks in a row the tone map passes over at once where none of them comes near.
pub const NAV_GROUP: usize = 8;

/// How long a trail's dash and the gap after it are, metres (`tonemap.wgsl`'s `NAV_DASH`).
pub const NAV_DASH: f32 = 1.2;

/// The picture inside a navigation mark's ring, by what its route point does there
/// (`tonemap.wgsl`'s `NAV_GLYPH_` codes).
pub mod nav_glyph {
    /// A point walked to: a dot.
    pub const POINT: u32 = 0;
    /// A wait: two bars.
    pub const PAUSE: u32 = 1;
    /// A portal used: a diamond.
    pub const PORTAL: u32 = 2;
    /// A recall cast: a ring in the ring, round a dot.
    pub const RECALL: u32 = 3;
    /// A jump: a chevron the way it leaps.
    pub const JUMP: u32 = 4;
    /// Someone or something used (a vendor, a person): a square.
    pub const USE: u32 = 5;
    /// A line said in chat: three dots.
    pub const CHAT: u32 = 6;
}

/// One navigation mark: a ring laid on the ground at a route's point, as the selection's ring is,
/// in its own colour, with a picture inside for what the point does, and a dashed trail on the
/// ground to the mark before it when the two follow each other on the route.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct NavMarkDraw {
    /// Where it lies, render space.
    pub at: glam::Vec3,
    /// Metres from its middle to its rim; the frame grows it to stay a few pixels wide far off.
    pub radius: f32,
    /// Its colour, packed `0xAABBGGRR` as [`Selection::colour`] is.
    pub colour: u32,
    /// Its picture ([`nav_glyph`]).
    pub glyph: u32,
    /// A jump's way, radians clockwise from north.
    pub heading: f32,
    /// The point walked to next: its ring turns with stars, as the selection's does.
    pub next: bool,
    /// A trail runs on the ground from the mark before it in [`NavMarks::marks`] to it.
    pub joined: bool,
    /// That trail lies on the drawn land under it rather than along the line between its ends.
    pub draped: bool,
    /// How far along its line that trail starts, metres: its dashes run on from the trail before.
    pub along: f32,
    /// How thick its ring's lines and the trail to it are, as a share of the usual; 0 for the
    /// usual.
    pub ring_weight: f32,
    pub trail_weight: f32,
}

/// A line weight in the frame's sixteen bits: sixty-fourths of the usual.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn nav_weight(share: f32) -> u32 {
    (share.clamp(0.0, 16.0) * 64.0).round() as u32
}

/// Where in its dash a trail starting `along` metres along its line begins, in 256ths.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn nav_phase(along: f32) -> u32 {
    ((along / NAV_DASH).rem_euclid(1.0) * 256.0) as u32 & 0xFF
}

/// The navigation marks laid this frame: the first `count` of `marks`, in the route's order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NavMarks {
    pub marks: [NavMarkDraw; NAV_MARKS],
    pub count: usize,
}

impl Default for NavMarks {
    fn default() -> Self {
        Self {
            marks: [NavMarkDraw::default(); NAV_MARKS],
            count: 0,
        }
    }
}

impl NavMarks {
    /// The marks laid.
    #[must_use]
    pub fn laid(&self) -> &[NavMarkDraw] {
        &self.marks[..self.count.min(NAV_MARKS)]
    }

    /// Lay no marks.
    pub fn clear(&mut self) {
        self.count = 0;
    }

    /// Lay `mark` after the others; false, and nothing laid, once [`NAV_MARKS`] are.
    pub fn push(&mut self, mark: NavMarkDraw) -> bool {
        if self.count >= NAV_MARKS {
            return false;
        }
        self.marks[self.count] = mark;
        self.count += 1;
        true
    }

    /// The frame uniform's rows for them: the count, then each mark's middle and radius (grown to
    /// stay `NAV_MARK_PIXELS` wide for a camera at `eye` with vertical field of view `fov_y` on a
    /// target `height` pixels tall), then each one's colour, picture and flags, and a jump's way.
    #[must_use]
    pub fn frame_rows(
        &self,
        eye: glam::Vec3,
        fov_y: f32,
        height: u32,
    ) -> ([u32; 4], [[f32; 4]; NAV_MARKS], [[u32; 4]; NAV_MARKS]) {
        let mut places = [[0.0; 4]; NAV_MARKS];
        let mut styles = [[0; 4]; NAV_MARKS];
        let laid = self.laid();
        for (i, m) in laid.iter().enumerate() {
            let radius = nav_mark_radius(m.radius, m.at.distance(eye), fov_y, height);
            places[i] = m.at.extend(radius).to_array();
            styles[i] = [
                m.colour,
                (m.glyph & 0xFF)
                    | (u32::from(m.next) << 8)
                    | (u32::from(m.joined) << 9)
                    | (u32::from(m.draped) << 10)
                    | (nav_phase(m.along) << 16),
                m.heading.to_bits(),
                nav_weight(m.ring_weight) | nav_weight(m.trail_weight) << 16,
            ];
        }
        #[allow(clippy::cast_possible_truncation)] // at most NAV_MARKS
        ([laid.len() as u32, 0, 0, 0], places, styles)
    }

    /// The circle each [`NAV_GROUP`] of the marks lies in with the trails to them, from the
    /// `places` [`Self::frame_rows`] gives: its middle, z its radius and w its marks' largest.
    #[must_use]
    pub fn groups(&self, places: &[[f32; 4]; NAV_MARKS]) -> [[f32; 4]; NAV_MARKS / NAV_GROUP] {
        let mut groups = [[0.0; 4]; NAV_MARKS / NAV_GROUP];
        let laid = self.laid();
        for (g, marks) in laid.chunks(NAV_GROUP).enumerate() {
            let first = g * NAV_GROUP;
            // A trail into the group starts at the last mark of the one before.
            let from = first - usize::from(first > 0 && marks[0].joined);
            let of = &places[from..first + marks.len()];
            let at = |p: &[f32; 4]| glam::Vec2::new(p[0], p[1]);
            let (low, high) = of.iter().fold((at(&of[0]), at(&of[0])), |(l, h), p| {
                (l.min(at(p)), h.max(at(p)))
            });
            let middle = (low + high) * 0.5;
            let out = of
                .iter()
                .map(|p| at(p).distance(middle))
                .fold(0.0, f32::max);
            let widest = of.iter().map(|p| p[3]).fold(0.0, f32::max);
            groups[g] = [middle.x, middle.y, out, widest];
        }
        groups
    }
}

/// Land cells along a side of the land's passability grid.
pub const LAND_SIDE: usize = 16;

/// What a body makes of a triangle in [`LandShade::cells`]: none drawn, floor, wading water,
/// too steep, water that stops it.
pub mod land_kind {
    pub const NONE: u32 = 0;
    pub const FLOOR: u32 = 1;
    pub const WADE: u32 = 2;
    pub const STEEP: u32 = 3;
    pub const WATER: u32 = 4;
}

/// The land's passability laid on the drawn ground: a grid of land cells, each its two triangles'
/// kinds and walls, coloured in the tone map wherever the ground or water is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LandShade {
    /// Where the grid's south-west corner lies, render space; its cells run east, then north.
    pub origin: glam::Vec2,
    /// Each cell's word ([`land_cell`]), `LAND_SIDE * east + north`.
    pub cells: [u32; LAND_SIDE * LAND_SIDE],
    /// The colours of floor, wading water, steep ground and water that stops a body, packed
    /// `0xAABBGGRR` as [`Selection::colour`] is.
    pub colours: [u32; 4],
    /// How opaque the rim of ground a body can't cross is drawn in its own colour, 0 to 1; 0 for
    /// none.
    pub outline: f32,
    /// Metres between the rim's dots along each edge; 0 for a solid rim.
    pub dots: f32,
    /// The grid drawn at all.
    pub on: bool,
    /// The trap zones' colour, packed as the others; drawn over the grid, on any still surface.
    pub trap: u32,
    /// The trap zones: each one's middle, render space, and w its radius, metres.
    pub traps: [glam::Vec4; LAND_TRAPS],
    /// How many of `traps` are laid.
    pub trap_count: usize,
    /// The hazard floors coloured as trap zones: each the box round a cell's floor, its lowest
    /// south-west corner and its highest north-east one, render space.
    pub floors: [(glam::Vec3, glam::Vec3); LAND_FLOORS],
    /// How many of `floors` are laid.
    pub floor_count: usize,
}

/// The most trap zones a [`LandShade`] lays.
pub const LAND_TRAPS: usize = 64;
/// The most hazard floors a [`LandShade`] lays.
pub const LAND_FLOORS: usize = 32;

impl Default for LandShade {
    fn default() -> Self {
        Self {
            origin: glam::Vec2::ZERO,
            cells: [0; LAND_SIDE * LAND_SIDE],
            colours: [0; 4],
            outline: 0.0,
            dots: 0.0,
            on: false,
            trap: 0,
            traps: [glam::Vec4::ZERO; LAND_TRAPS],
            trap_count: 0,
            floors: [(glam::Vec3::ZERO, glam::Vec3::ZERO); LAND_FLOORS],
            floor_count: 0,
        }
    }
}

/// A land cell's word: bit 0 its diagonal runs south-west to north-east, then each triangle's
/// kind ([`land_kind`]) in three bits, then each one's walls, a bit an edge.
#[must_use]
pub fn land_cell(sw_to_ne: bool, kinds: [u32; 2], walls: [u8; 2]) -> u32 {
    u32::from(sw_to_ne)
        | (kinds[0] & 7) << 1
        | (kinds[1] & 7) << 4
        | u32::from(walls[0] & 7) << 7
        | u32::from(walls[1] & 7) << 10
}

impl LandShade {
    /// The frame uniform's rows for it: where the grid lies and its cell's side (0 while it is
    /// off), the colours, the rim's opacity and its dots, the trap zones' colour and how many
    /// circles (low half) and floors (high half) are laid, then the cells four to a row.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // a side of sixteen
    pub fn frame_rows(&self) -> ([f32; 4], [u32; 8], [[u32; 4]; LAND_SIDE * LAND_SIDE / 4]) {
        let size = if self.on { 24.0 } else { 0.0 };
        let c = self.colours;
        let mut rows = [[0; 4]; LAND_SIDE * LAND_SIDE / 4];
        for (i, w) in self.cells.iter().enumerate() {
            rows[i / 4][i % 4] = *w;
        }
        (
            [self.origin.x, self.origin.y, size, LAND_SIDE as f32],
            [
                c[0],
                c[1],
                c[2],
                c[3],
                self.outline.clamp(0.0, 1.0).to_bits(),
                self.dots.max(0.0).to_bits(),
                self.trap,
                // LINT-OK: at most LAND_TRAPS and LAND_FLOORS.
                #[allow(clippy::cast_possible_truncation)]
                {
                    self.trap_count.min(LAND_TRAPS) as u32
                        | (self.floor_count.min(LAND_FLOORS) as u32) << 16
                },
            ],
            rows,
        )
    }

    /// The frame uniform's rows of the trap zones: each one's middle and radius.
    #[must_use]
    pub fn trap_rows(&self) -> [[f32; 4]; LAND_TRAPS] {
        self.traps.map(|t| t.to_array())
    }

    /// The frame uniform's rows of the hazard floors: each one's low corner, then its high one.
    #[must_use]
    pub fn floor_rows(&self) -> [[f32; 4]; LAND_FLOORS * 2] {
        let mut rows = [[0.0; 4]; LAND_FLOORS * 2];
        for (i, (lo, hi)) in self.floors.iter().enumerate() {
            rows[i * 2] = lo.extend(0.0).to_array();
            rows[i * 2 + 1] = hi.extend(0.0).to_array();
        }
        rows
    }
}

/// The fewest pixels across a navigation mark's radius stays, however far off it lies.
pub const NAV_MARK_PIXELS: f32 = 9.0;

/// A navigation mark's radius `radius` for a camera `distance` metres off with vertical field of
/// view `fov_y` on a target `height` pixels tall: as asked near by, grown far off to stay
/// [`NAV_MARK_PIXELS`] wide. A mark of no radius has no ring (a trail's end) and stays so.
#[must_use]
pub fn nav_mark_radius(radius: f32, distance: f32, fov_y: f32, height: u32) -> f32 {
    #[allow(clippy::cast_precision_loss)] // target sizes are a few thousand
    let per_px =
        distance * 2.0 * pyreal_primitives::num::math::tanf(fov_y * 0.5) / height.max(1) as f32;
    if radius <= 0.0 {
        return 0.0;
    }
    radius.max(NAV_MARK_PIXELS * per_px)
}

/// What the cull pass kept in the last frame read back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CullStats {
    pub visible_instances: u32,
    pub visible_triangles: u32,
    /// Instances in the frustum and their cell's rectangle that the ground hid.
    pub occluded: u32,
    /// Instances drawn at a coarser degrade level than their near one.
    pub degraded: u32,
}

/// The render targets of one size.
#[derive(Debug)]
struct Targets {
    width: u32,
    height: u32,
    views: [wgpu::TextureView; 8],
    /// The lighting's G-buffer, each reading the other's mirror history ([`Self::mirror_history`]).
    lighting_groups: [wgpu::BindGroup; 2],
    /// Where the lamps have a pass of their own, their light, diffuse, specular and glow
    /// (`fs_lamps`), and that pass's group: the lighting's, with nothing in their places.
    lamps: Option<([wgpu::TextureView; 3], wgpu::BindGroup)>,
    /// What the mirrors showed, written by turns: one this frame, the other last frame's.
    mirror_history: [wgpu::TextureView; 2],
    tonemap_group: wgpu::BindGroup,
    /// The depth pyramid: its level-0 size, its levels, one bind group per level it is built in,
    /// and the cull pass's view of the whole.
    hiz_size: (u32, u32),
    hiz_levels: u32,
    hiz_groups: Vec<wgpu::BindGroup>,
    cull_hiz_group: wgpu::BindGroup,
    /// The lighting's lights: the sun's atlas, the lamps, their clusters and ray-traced shadows.
    light_group: wgpu::BindGroup,
    /// The lamps' ray-traced shadows, half size.
    lamp_shadow: wgpu::TextureView,
    /// What the mirrors' traced rays met (`mirror_rays`).
    mirror_rays: wgpu::TextureView,
    /// The ambient occlusion's search, half size.
    gtao_group: wgpu::BindGroup,
    wet_ground_group: wgpu::BindGroup,
    /// Its gathering over the frames and its blur, by which history is last frame's.
    ao_gather_groups: [wgpu::BindGroup; 2],
    ao_blur_groups: [wgpu::BindGroup; 2],
    /// The volumetric clouds' march into their picture, two thirds of the frame's size.
    clouds_group: wgpu::BindGroup,
    /// Their march laid into their history, and the result kept for the next frame.
    clouds_resolve_group: wgpu::BindGroup,
    /// The retired screen march's history group: made, never bound.
    #[allow(dead_code)]
    clouds_keep_group: wgpu::BindGroup,
    clouds_size: (u32, u32),
    /// The lit frame before the water, which the water reads, and the water's bind group.
    scene: wgpu::Texture,
    water_groups: [wgpu::BindGroup; 2],
    /// The same for the water's depth pass, which draws into the depth the others read.
    water_depth_groups: [wgpu::BindGroup; 2],
    /// The water's own depth, then the world's copied before the ice writes its own, and the
    /// ice's lights.
    depth_behind: wgpu::Texture,
    /// Its view, and the group the water merge reads it by.
    behind_view: wgpu::TextureView,
    water_merge_group: wgpu::BindGroup,
    ice_group: wgpu::BindGroup,
    /// The big vapour bodies marched at half size, each in a quarter ([`crate::puffs::half_size`]),
    /// and the lights' group they are marched with (its own picture left out).
    vapour_view: wgpu::TextureView,
    vapour_light_group: wgpu::BindGroup,
    /// The balls' light and the group it is found with ([`crate::vapour`]; a texel without it).
    ball_light_view: wgpu::TextureView,
    ball_light_group: wgpu::BindGroup,
    /// The order-independent translucency's sum and revealage, and the pass laying it over.
    oit_views: [wgpu::TextureView; 3],
    oit_group: wgpu::BindGroup,
    /// The tone-mapped picture, last frame's materials, and MetalFX's reactive mask (none).
    ldr: wgpu::Texture,
    prev_ids: wgpu::Texture,
    reactive: wgpu::Texture,
    reactive_view: wgpu::TextureView,
    /// The translucent pass's added light ([`ADDED`]).
    added_view: wgpu::TextureView,
    // Kept alive with their views.
    textures: Vec<wgpu::Texture>,
    /// Every texture made with them, and the vapour picture's share of it, bytes.
    bytes: u64,
    vapour_bytes: u64,
}

const T_ALBEDO: usize = 0;
const T_NORMAL: usize = 1;
const T_SURFACE: usize = 2;
const T_MOTION: usize = 3;
const T_IDS: usize = 4;
const T_DEPTH: usize = 5;
const T_HDR: usize = 6;
/// Each pixel's object plus one (0 none), `IDS`'s format.
const T_OBJECTS: usize = 7;

/// What a pick read under one pixel.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Picked {
    /// The object drawn there (its number), `None` for the ground, the sky or a draw with none.
    pub object: Option<u32>,
    /// How far from the eye the drawn surface there is, metres; `None` for the sky.
    pub distance: Option<f32>,
    /// Where the drawn surface there is, render space; `None` for the sky.
    pub point: Option<glam::Vec3>,
}

/// A pick's readback buffer, and the pixel's place and the frame's view to read its depth by.
#[derive(Debug)]
struct PickCopy {
    buffer: wgpu::Buffer,
    ndc: glam::Vec2,
    view: Option<(Mat4, glam::Vec3)>,
}

/// Everything the passes need besides the scene.
#[derive(Debug)]
pub struct Renderer {
    pub output_format: wgpu::TextureFormat,
    /// The game clock, seconds: twinkles, drifting clouds and flickering flames follow it.
    pub clock: f64,
    /// How the light is scaled: physical, or the client's own.
    pub calibration: Calibration,
    /// What the HDR image is multiplied by before the tone curve; the retail calibration fixes
    /// it at 1 unless it is given.
    pub exposure: Exposure,
    /// The ambience the eye stands in this frame ([`crate::ambience`]).
    pub ambience: Option<crate::ambience::Now>,
    /// How an ambience lights the rooms the eye is among, and how far ([`crate::ambience::Ambience::rooms`]).
    pub rooms: Option<(pyreal_assets::art_pack::RoomLight, f32)>,
    /// The ground's height under the eye, which an ambience's mist lies on.
    pub mist_floor: f32,
    /// The bloom's strength (none under the retail calibration).
    pub bloom: f32,
    /// The seconds between frames the eye adapts by; measured when `None`.
    pub frame_seconds: Option<f32>,
    /// Whether the clouds' first dome is laid over frames, as a window wants; a still's is whole.
    pub clouds_over_frames: bool,
    last_frame: Option<std::time::Instant>,
    /// The clock last frame, for the wind's motion.
    last_clock: Option<f64>,
    /// The time of day last frame, to see it set.
    last_time: Option<f32>,
    /// The frames left that the exposure snaps to its target, after the time was set.
    time_cut: u32,
    /// Whether the eye was sealed from the sky last frame, and the light its rooms took
    /// ([`rooms_luma`]).
    last_rooms: Option<(bool, f32)>,
    /// The exposure, bloom and tone map's resources.
    pub post: crate::post::Post,
    /// The sky's tables and the air's constants.
    pub atmosphere: crate::atmosphere::Atmosphere,
    /// Whether the sun casts shadows (the physical calibration only).
    pub shadows: bool,
    /// How far along the view the sun's shadows reach, metres.
    pub shadow_distance: f32,
    /// The cascades drawn last frame, when the sun's shadows were.
    pub cascades: Option<[crate::shadows::Cascade; crate::shadows::CASCADES]>,
    shadow_atlas: wgpu::Texture,
    shadow_turns: crate::shadows::Turns,
    /// Clears one cascade's quarter of the atlas.
    shadow_wipe_pipeline: wgpu::RenderPipeline,
    shadow_params: wgpu::Buffer,
    shadow_cull_groups: Vec<wgpu::BindGroup>,
    shadow_pipelines: [wgpu::RenderPipeline; 2 + cfg!(feature = "natural-edges") as usize],
    shadow_cmp: wgpu::Sampler,
    /// Where the weather's shelter map stands this frame, when it is drawn.
    pub shelter: Option<crate::weather::Shelter>,
    /// The map kept for the lying snow alone, and the frames since it was drawn: none to keep
    /// once render space moves.
    pub shelter_kept: Option<(crate::weather::Shelter, u32)>,
    shelter_pipeline: wgpu::RenderPipeline,
    light_layout: wgpu::BindGroupLayout,
    /// The world's ray-tracing structures, on a device with ray queries.
    pub rays: crate::rt::RayScene,
    /// Whether the nearest lamps' shadows are ray traced (where the device can).
    pub lamp_rays: bool,
    ray_pipeline: Option<(wgpu::ComputePipeline, wgpu::BindGroupLayout)>,
    ray_slots: wgpu::Buffer,
    /// Whether the ambient occlusion and the probes' bounce light are drawn (the physical
    /// calibration only; the probes where the device has ray queries).
    pub ambient_occlusion: bool,
    pub bounce: bool,
    /// Whether the mirrors trace rays for what the frame does not show (with the probes).
    pub mirror_rays: bool,
    wet_ground_pipeline: wgpu::ComputePipeline,
    wet_ground_layout: wgpu::BindGroupLayout,
    gtao_pipeline: wgpu::ComputePipeline,
    gtao_layout: wgpu::BindGroupLayout,
    ao_gather_pipeline: wgpu::ComputePipeline,
    ao_gather_layout: wgpu::BindGroupLayout,
    ao_blur_pipeline: wgpu::ComputePipeline,
    ao_blur_layout: wgpu::BindGroupLayout,
    /// The occlusion's frame index and whether it has history.
    ao_params: wgpu::Buffer,
    /// The occlusion's frames gathered since its history was last good.
    pub(crate) ao_frames: u32,
    /// Which mirror history the lighting writes this frame.
    mirror_turn: usize,
    /// Whether the scene copy holds last frame's picture: not since the targets were made anew.
    last_frame_ok: bool,
    /// The volumetric clouds' pass.
    clouds: crate::clouds::Clouds,
    /// Their dome, when diagnose.txt asks for it.
    cloud_dome: crate::cloud_dome::CloudDome,
    probe_buffer: wgpu::Buffer,
    probe_grid: wgpu::Buffer,
    /// The lamps the probes' rays are lit by ([`crate::lamps::probe_lamps`]).
    probe_lamps: wgpu::Buffer,
    probe_pipeline: Option<(wgpu::ComputePipeline, wgpu::BindGroupLayout)>,
    /// The mirrors' rays, the probes' group second and the G-buffer's fourth: the pixels to trace
    /// found, then traced.
    mirror_pipeline: Option<(
        wgpu::ComputePipeline,
        wgpu::ComputePipeline,
        wgpu::BindGroupLayout,
    )>,
    mirror_list: wgpu::Buffer,
    mirror_args: wgpu::Buffer,
    mirror_found: wgpu::Buffer,
    /// The probes' frames traced so far, and the grid's first cell.
    pub probe_frames: u32,
    /// Whether the lamps are lit per pixel.
    pub lamps: bool,
    /// The lamps lit last frame, in the order the clusters index them.
    pub lamps_lit: usize,
    pub lamps_drawn: Vec<crate::lamps::Lamp>,
    /// The clusters' tiles across and down last frame.
    pub cluster_tiles: (u32, u32),
    lamp_buffer: wgpu::Buffer,
    /// This frame's flames, and how many.
    flame_buffer: wgpu::Buffer,
    flames_drawn: u32,
    /// Where the bodies of fire drawn as cards start among them ([`crate::fire_cards::first`]).
    fire_cards_from: u32,
    /// This frame's waterfalls' pieces, and how many.
    fall_buffer: wgpu::Buffer,
    /// The pieces `fall_buffer` holds; it grows to the frame's room ([`Self::fit_falls`]).
    fall_room: usize,
    falls_drawn: u32,
    /// This frame's fountains' jets (with their header), and how many pieces.
    jet_buffer: wgpu::Buffer,
    jets_drawn: u32,
    cluster_counts: wgpu::Buffer,
    cluster_lamps: wgpu::Buffer,
    cluster_layout: wgpu::BindGroupLayout,
    /// The tiles the cluster buffers hold.
    cluster_capacity: u32,
    cluster_pipeline: wgpu::ComputePipeline,
    cluster_group: wgpu::BindGroup,
    pub tone: ToneCurve,
    /// The land field ([`crate::land`]): its texture and where it lies (first vertex, vertices
    /// across and along).
    land_texture: wgpu::Texture,
    pub land: [f32; 4],
    /// The land field's shore field ([`crate::shore`]) and which it is, so a field moved with
    /// render space keeps its texture.
    shore_texture: wgpu::Texture,
    shore_of: Option<std::sync::Arc<crate::shore::ShoreField>>,
    /// The far terrain's water records and parameters the frame's group holds (with no far
    /// terrain, a stand-in), and which far terrain they are (0: none).
    far_water: (wgpu::TextureView, wgpu::Buffer),
    no_far: (wgpu::TextureView, wgpu::Buffer),
    far_bound: u64,
    /// The ground's material, which the water reads its bed by.
    pub terrain_material: u32,
    /// The water's surface, looks and simulation, and its pass.
    pub water: crate::water::WaterGpu,
    /// The air's light: volumetric fog and the sun's shafts.
    pub air: crate::air::Air,
    /// Rain, snow, wet ground and lightning.
    pub weather: crate::weather::Weather,
    /// How overcast the day of the cloud deck drawn is, 0 to 1 ([`crate::turning::Turning::overcast`]).
    pub deck_overcast: f32,
    /// The prints in the snow.
    pub trails: crate::snow::Trails,
    /// How far from the eye lamps light the world, metres (the Light Draw Distance).
    pub lamp_reach: f32,
    /// The output's headroom over SDR white (EDR on the Mac; 1 for an SDR output).
    pub headroom: f32,
    /// Whether flames' light flickers (Flame Flicker).
    pub flicker: bool,
    /// How much the wind sways foliage and cover (Foliage Wind): 1, or 0 to hold them still.
    pub foliage_wind: f32,
    /// Cobwebs drawn as silk, and the bodies that stir them (Silk Cobwebs).
    pub webs: crate::webs::Stir,
    /// The slot of a picture of the whole view drawn in the sky's place, the land fogged and cut
    /// off before it as retail's was (the retail calibration only).
    pub backdrop: Option<u32>,
    /// Whether the water is drawn as water (the physical calibration only).
    pub water_on: bool,
    /// Whether fountains and basins are drawn as water while the water is ([`crate::fountains`]).
    pub fountains_on: bool,
    /// The acid and lava drawn live, with the lava's sparks, heat and flares (Animated Magma &
    /// Acid, [`crate::lava`]).
    pub magma_on: bool,
    /// How vapour, fire, liquid and clouds are drawn (Effects Method, [`crate::effects`]).
    pub effects: crate::effects::Method,
    /// The ground cover, when the pack has some, and whether it is drawn.
    pub cover: Option<crate::cover::Cover>,
    /// The land field last given, whose footprints a cover made later takes.
    land_footprints: Option<crate::land::LandField>,
    pub cover_on: bool,
    /// The cover's reach, a share of the pack's (Ground Cover); its levels' ends also follow
    /// [`Self::lod_bias`].
    pub cover_reach: f32,
    /// How tall the cover grows, 1 the pack's own height (Grass Height).
    pub cover_height: f32,
    /// The surfaces' depth (5h), each part on or off.
    pub surfaces: Surfaces,
    pub cover_pipelines: crate::cover::CoverPipelines,
    /// The cover's plants', one for each of [`ObjectShader::ALL`].
    cover_draw_pipelines: Vec<wgpu::RenderPipeline>,
    /// The grass under the cover, and the flowers and stones among it.
    blade_draw_pipeline: wgpu::RenderPipeline,
    flower_draw_pipeline: wgpu::RenderPipeline,
    stone_draw_pipeline: wgpu::RenderPipeline,
    /// The camera's motion where the G-buffer drew nothing (the sky), for MetalFX.
    sky_motion_pipeline: wgpu::RenderPipeline,
    /// Where render space's origin lies in the world, metres (the cover's grid is the world's).
    pub world_origin: glam::Vec2,
    water_layout: wgpu::BindGroupLayout,
    water_depth_pipeline: wgpu::RenderPipeline,
    water_pipeline: wgpu::RenderPipeline,
    water_merge_layout: wgpu::BindGroupLayout,
    water_merge_pipeline: wgpu::RenderPipeline,
    far_water_pipeline: wgpu::RenderPipeline,
    puddle_pipeline: wgpu::RenderPipeline,
    /// Whether the ground is cut away inside rooms (off only to see what the cut does).
    pub cut_ground: bool,
    graph: FrameGraph,
    /// The frame uniform's layout, group 0 of every pass that draws.
    pub frame_layout: wgpu::BindGroupLayout,
    frame_buffer: wgpu::Buffer,
    frame_group: wgpu::BindGroup,
    scene_group: wgpu::BindGroup,
    cull_pipeline: wgpu::ComputePipeline,
    cull_group: wgpu::BindGroup,
    cull_hiz_layout: wgpu::BindGroupLayout,
    depth_pipeline: wgpu::RenderPipeline,
    hiz_first_pipeline: wgpu::ComputePipeline,
    hiz_down_pipeline: wgpu::ComputePipeline,
    hiz_first_layout: wgpu::BindGroupLayout,
    hiz_down_layout: wgpu::BindGroupLayout,
    /// Whether the cull pass tests instances against the ground's depth pyramid.
    pub hiz: bool,
    /// Multiplies the distance each degrade level is kept to; zero keeps every mesh at its near
    /// level.
    pub lod_bias: f32,
    /// How many drawn pixels a level's mean triangle edge must cover, or it gives way to the next
    /// level, though never sooner than at a [`Self::lod_bias`] of one; zero for no such limit
    /// ([`LOD_PIXELS`]).
    pub lod_pixels: f32,
    /// Whether each cascade leaves out casters whose shadow cannot reach its slice of the view.
    pub caster_cull: bool,
    /// Whether each cascade leaves out the draws nothing can fill ([`Scene::casters`]): the same
    /// picture, with less for the CPU to record.
    pub skip_empty: bool,
    /// What [`Scene::casters`] found for the last frame that drew the cascades.
    pub caster_marks: Vec<u8>,
    /// Whether blended particles take better lighting's light at four points of their card and
    /// blend it, in place of working it out at every pixel (`particles.wgsl` `lit_once`).
    pub particles_lit_once: bool,
    /// How far from the eye a tree is its card, as the far rings past the loaded land draw it,
    /// metres (0: no far trees).
    pub card_edge: f32,
    /// Translucent draws sorted and drawn last frame.
    pub sorted_draws: usize,
    /// Whether last frame's view held a part of [`Selection::selected`].
    pub selected_drawn: bool,
    cull_params: wgpu::Buffer,
    stats: wgpu::Buffer,
    pipelines: Vec<(PipelineKind, wgpu::RenderPipeline)>,
    /// The opaque and the two-sided pipelines, one for each of [`ObjectShader::ALL`].
    object_pipelines: [Vec<wgpu::RenderPipeline>; 2],
    /// Draws every object by this one shader, to compare with what each is sorted to.
    pub only_object_shader: Option<ObjectShader>,
    /// The baked ground ([`crate::ground_bake`]), made by the engine once the pipeline is, and the
    /// pipeline that bakes it.
    #[cfg(target_os = "android")]
    pub ground_bake: Option<crate::ground_bake::GroundBake>,
    #[cfg(target_os = "android")]
    pub ground_bake_pipeline: Option<wgpu::RenderPipeline>,
    /// Object draws go out in runs ([`crate::bulk`]).
    pub bulk_draws: bool,
    /// Each pass finishes on the GPU before the next begins, for timing them ([`FrameGraph::begin`]):
    /// the same picture, more slowly.
    pub passes_apart: bool,
    /// Dynamic resolution keeps the scale it has, for timing frames that compare.
    pub scale_held: bool,
    /// Object draws of the last frame, with shadows and shelter, and the calls they went out in.
    pub object_draws: (usize, usize),
    lighting_layout: wgpu::BindGroupLayout,
    lighting_pipeline: wgpu::RenderPipeline,
    /// The lamps' light in a pass of its own before the lighting, where the device needs it apart
    /// ([`splits_lamps`]): outdoors wet, outdoors dry, and in rooms.
    lamps_pipelines: Option<[wgpu::RenderPipeline; 3]>,
    /// The lighting while nothing outdoors is wet ([`source::lighting_dry`]).
    lighting_dry_pipeline: wgpu::RenderPipeline,
    /// What the mirrors mirror, over the lit picture (`lighting.wgsl` `fs_mirrors`).
    mirrors_pipeline: wgpu::RenderPipeline,
    tonemap_layout: wgpu::BindGroupLayout,
    tonemap_pipeline: wgpu::RenderPipeline,
    targets: Option<Targets>,
    prev_view_proj: Option<Mat4>,
    /// Last frame's jitter, device coordinates, which its pictures were drawn shifted by.
    prev_jitter: glam::Vec2,
    /// The frames laid into the clouds' history since it was last started afresh.
    cloud_history: u32,
    /// The timed frames read back when the dynamic resolution last looked.
    timed_seen: u64,
    /// The temporal resolve, the upscalers and the composite ([`crate::temporal`]).
    pub temporal: crate::temporal::Temporal,
    /// Whether frames are jittered and resolved over time (the temporal anti-aliasing).
    pub anti_aliasing: bool,
    /// The upscaler tried first; the first that can run is used ([`crate::temporal::choose`]).
    pub upscaler: crate::temporal::Upscaler,
    /// The share of the output's size the world is drawn at, when not dynamic.
    pub render_scale: f32,
    /// A render scale chosen each frame to hold a frame budget, in place of `render_scale`.
    pub dynamic: Option<crate::temporal::DynamicResolution>,
    /// The UI's picture, laid over the output at its own size.
    pub ui: Option<crate::temporal::Ui>,
    /// The size the world was drawn at last frame, and the output's.
    pub internal: (u32, u32),
    pub output_size: (u32, u32),
    /// What is highlighted.
    pub selection: Selection,
    /// The waypoint's ring round the player, when a waypoint is followed.
    pub waypoint: Option<WaypointMark>,
    /// The waypoint's beacon, when a waypoint outdoors is followed.
    pub beacon: Option<crate::waypoint_beacon::WaypointBeacon>,
    /// The range rings laid on the land round the player.
    pub range: Option<RangeRings>,
    /// The teleport aim's mark, while an administrator aims one.
    pub tele: Option<TeleMark>,
    /// The navigation marks: rings on the ground at a route's points, while one is shown.
    pub nav: NavMarks,
    /// The land's passability on the ground, off unless asked for.
    pub land_shade: LandShade,
    /// The mud picture the bed is drawn with under water drawn as water: its slot and repeats a
    /// metre ([`crate::world::set_bed_picture`]).
    pub bed: Option<(u32, f32)>,
    /// The rock steep ground under retail's water picture is drawn with: its slot and repeats a
    /// metre (also
    /// [`crate::world::set_bed_picture`]'s).
    pub cliff_rock: Option<(u32, f32)>,
    /// Wear Patterns' stains laid faintly over dungeons' rooms, buildings' rooms, their outside
    /// walls and their roofs ([`crate::wear_patterns`]): each its picture's slot, how much it
    /// darkens at its darkest (0 to 1, as a layer's opacity over sRGB; 0 for none), the metres
    /// between its stamps and its flags (`WEATHER_*` in gbuffer.wgsl).
    pub weathering: [(u32, f32, f32, u32); 4],
    /// Wear Patterns' pictures' slots once uploaded, in [`Self::weathering`]'s order.
    pub wear_slots: Option<[u32; 4]>,
    /// Translucent surfaces and particles drawn order-independently (weighted, blended) rather
    /// than sorted.
    pub oit: bool,
    /// Objects numbered from here up are picked on their translucent surfaces too; below, a
    /// translucent surface leaves the pick to what is behind it. 0 for every object.
    pub pick_from: u32,
    /// Writes a translucent surface's object into the objects target.
    translucent_object_pipeline: wgpu::RenderPipeline,
    /// The particles drawn last frame and their draws.
    pub particles_drawn: usize,
    pub particle_draws: usize,
    particle_buffer: wgpu::Buffer,
    /// [`crate::particles::CARD_INDICES`].
    card_indices: wgpu::Buffer,
    /// Sorted particles' pipelines (blended, additive), and the order-independent ones'.
    particle_pipelines: [wgpu::RenderPipeline; 2],
    particle_oit_pipelines: [wgpu::RenderPipeline; 2],
    /// Cobwebs' silk, sorted and order-independent.
    web_pipelines: [wgpu::RenderPipeline; 2],
    /// Flames, sorted and order-independent.
    flame_pipelines: [wgpu::RenderPipeline; 2],
    /// Bodies of fire as cards ([`crate::fire_cards`]), sorted and order-independent.
    fire_card_pipelines: [wgpu::RenderPipeline; 2],
    /// Waterfalls ([`crate::falls`]), sorted and order-independent.
    fall_pipelines: [wgpu::RenderPipeline; 2],
    /// Lightning's channels in a creature's cloud ([`crate::bolts`]), added.
    bolt_pipelines: [wgpu::RenderPipeline; 2],
    /// A font of energy's bursts ([`crate::surge`]), added.
    surge_pipelines: [wgpu::RenderPipeline; 2],
    /// Liquid balls ([`crate::particles::Look::Blob`]).
    blob_pipeline: wgpu::RenderPipeline,
    haze_pipeline: wgpu::RenderPipeline,
    /// Vapour, a volume a body ([`crate::particles::Look::Puff`]), every kind in one shader: only
    /// in the ice stage under [`Self::oit`], which draws all the bodies at once.
    puff_pipeline: wgpu::RenderPipeline,
    /// Each vapour kind's own pipeline, by its number: among the sorted translucent, and at half
    /// size ([`crate::puffs::half_bodies`]; none for a kind never marched so, nor any where the soft
    /// vapour is summed).
    puff_sorted_alone: Vec<wgpu::RenderPipeline>,
    /// An acid cloud's cards, drawn in its marched pipeline's place ([`crate::acid_cards`]).
    acid_cards: wgpu::RenderPipeline,
    /// Dust and whirls as cards ([`crate::light_vapour`]), by kind: none without `diagnose.txt`'s
    /// `dustcards`. Dust's grains over its summed body: none where no vapour is summed, or under
    /// its `dustsummed`.
    puff_light: Vec<(u8, wgpu::RenderPipeline)>,
    dust_grains: Option<wgpu::RenderPipeline>,
    puff_half_alone: Vec<Option<wgpu::RenderPipeline>>,
    /// The fogs' ([`crate::fogs`]), by kind: none for a kind never drawn so.
    fog_pipelines: Vec<Option<wgpu::RenderPipeline>>,
    /// The summed vapour's ([`crate::vapour`]), none where it is all marched: the balls' light, the
    /// bodies summed small, and the small picture laid in.
    vapour_pipelines: Vec<wgpu::RenderPipeline>,
    /// Snow's light look ([`crate::lobes`]), none where the vapour is all marched.
    lobes_pipeline: Option<wgpu::RenderPipeline>,
    vapour_noise: wgpu::Texture,
    /// Steam as soft cards ([`crate::puff_cards`]), none where the soft vapour is all marched.
    puff_cards: Option<wgpu::RenderPipeline>,
    /// Glacier ice ([`PipelineKind::Ice`]).
    ice_pipeline: wgpu::RenderPipeline,
    /// Ice that leaves its depth unwritten ([`flags::SEE_THROUGH`](crate::asset::material::flags)),
    /// so the glows inside it show.
    see_through_pipeline: wgpu::RenderPipeline,
    /// A basin's water ([`PipelineKind::Pool`]) and a fountain's jets, drawn with the ice.
    pool_pipeline: wgpu::RenderPipeline,
    jet_pipeline: wgpu::RenderPipeline,
    /// Translucent objects' order-independent pipelines (blended, additive).
    oit_pipelines: [wgpu::RenderPipeline; 2],
    /// Faded objects' own surfaces ([`Scene::sorted_faded`]): their nearest layer's depth, then
    /// that layer seen through; each one-sided, then two-sided.
    faded_depth_pipelines: [wgpu::RenderPipeline; 2],
    faded_pipelines: [wgpu::RenderPipeline; 2],
    oit_layout: wgpu::BindGroupLayout,
    oit_pipeline: wgpu::RenderPipeline,
    /// A pick on its way back: the buffer its texels are copied into and whether it is mapped.
    pick_pending: Option<(PickCopy, std::sync::Arc<std::sync::atomic::AtomicBool>)>,
    /// The last frame's inverse (unjittered) view-projection and eye, to place a picked depth.
    pick_view: Option<(Mat4, glam::Vec3)>,
    /// Reads a pick's pixel of the objects and depth targets.
    pick_layout: wgpu::BindGroupLayout,
    pick_pipeline: wgpu::ComputePipeline,
}

fn storage(binding: u32, read_only: bool, vis: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vis,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn uniform(binding: u32, vis: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vis,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn texture(binding: u32, sample_type: wgpu::TextureSampleType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn filtered(binding: u32, vis: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vis,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn entire(binding: u32, b: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: b.as_entire_binding(),
    }
}

fn view(binding: u32, v: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(v),
    }
}

/// The pool vertex: position, octahedral normal, texture coordinate and two words.
const VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
    0 => Float32x3,
    1 => Snorm16x2,
    2 => Float32x2,
    3 => Uint32,
    4 => Uint32,
];

/// The land field's texture, `width` by `height` vertices of four words each.
fn land_texture(gpu: &Gpu, width: u32, height: u32, texels: &[u8]) -> wgpu::Texture {
    let t = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("land field"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Uint,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    gpu.queue.write_texture(
        t.as_image_copy(),
        texels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 16),
            rows_per_image: Some(height),
        },
        t.size(),
    );
    t
}

/// The shore field's texture, `width` by `height` texels of four half floats each.
fn shore_texture(gpu: &Gpu, width: u32, height: u32, texels: &[u8]) -> wgpu::Texture {
    let t = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shore field"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    gpu.queue.write_texture(
        t.as_image_copy(),
        texels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 8),
            rows_per_image: Some(height),
        },
        t.size(),
    );
    t
}

/// The frame's bind group: its uniform, the pre-exposure, the sky's tables, the land field and
/// its shore field, and the far terrain's water.
#[allow(clippy::too_many_arguments)]
fn frame_group(
    gpu: &Gpu,
    layout: &wgpu::BindGroupLayout,
    frame_buffer: &wgpu::Buffer,
    post: &crate::post::Post,
    atmosphere: &crate::atmosphere::Atmosphere,
    land: &wgpu::Texture,
    shore: &wgpu::Texture,
    far: (&wgpu::TextureView, &wgpu::Buffer),
) -> wgpu::BindGroup {
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("frame"),
        layout,
        entries: &[
            entire(0, frame_buffer),
            entire(1, &post.pre),
            view(2, &atmosphere.sky_view),
            view(3, &atmosphere.transmittance),
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(&atmosphere.sampler),
            },
            entire(5, &atmosphere.constants),
            view(6, &land.create_view(&Default::default())),
            view(7, far.0),
            entire(8, far.1),
            view(9, &shore.create_view(&Default::default())),
        ],
    })
}

fn f32s(out: &mut Vec<u8>, v: &[f32]) {
    for x in v {
        out.extend_from_slice(&x.to_le_bytes());
    }
}

/// Runs `$body` on `$jobs`' pool with its own copies of the named handles (each a reference count:
/// the device, layouts, modules), so the body reads as it would here and runs side by side with
/// the others ([`crate::jobs`]).
macro_rules! job {
    ($jobs:expr, [$($c:ident),* $(,)?], $body:expr) => {{
        $(let $c = $c.clone();)*
        $jobs.run(move || $body)
    }};
}

impl Renderer {
    /// The bytes of the pictures frames are drawn through ([`crate::memory::MemoryUse`]), and of
    /// the vapour picture apart.
    #[must_use]
    pub fn picture_bytes(&self) -> (u64, u64) {
        let (targets, vapour) = self
            .targets
            .as_ref()
            .map_or((0, 0), |t| (t.bytes - t.vapour_bytes, t.vapour_bytes));
        let lasting = [
            &self.shadow_atlas,
            &self.land_texture,
            &self.shore_texture,
            self.trails.texture(),
            self.weather.shelter_map().0,
            self.air.volume(),
        ]
        .into_iter()
        .map(crate::memory::texture_bytes)
        .sum::<u64>();
        (targets + lasting + self.temporal.picture_bytes(), vapour)
    }

    /// The particles' buffer's bytes.
    #[must_use]
    pub fn particle_bytes(&self) -> u64 {
        self.particle_buffer.size()
    }

    /// Whether the soft vapour is summed ([`crate::vapour`]), not marched.
    #[must_use]
    pub fn sums_vapour(&self) -> bool {
        !self.oit && !self.vapour_pipelines.is_empty()
    }

    /// What animated effects' reaches (particles, flames) are scaled by: Object Detail's share
    /// ([`Self::lod_bias`]), never under the game's own; every near level kept counts as the most.
    #[must_use]
    pub fn effect_detail(&self) -> f32 {
        if self.lod_bias > 0.0 {
            self.lod_bias.max(1.0)
        } else {
            4.0
        }
    }

    /// The pipelines and bind groups for `scene` and `materials`, drawing to `output_format`.
    ///
    /// # Errors
    /// The frame graph does not validate.
    pub fn new(
        gpu: &Gpu,
        scene: &Scene,
        materials: &MaterialTable,
        output_format: wgpu::TextureFormat,
    ) -> Result<Self, EngineError> {
        use wgpu::ShaderStages as S;
        let device = &gpu.device;
        // Every pipeline is made on the pool, side by side, and waited for where `Self` is put
        // together ([`crate::jobs`]): a cold driver compiles them on all the cores at once.
        let jobs = crate::jobs::Jobs::new();
        let graph = FrameGraph::new(gpu, graph_decl()).map_err(EngineError::Graph)?;

        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frame"),
            entries: &[
                uniform(0, S::VERTEX_FRAGMENT | S::COMPUTE),
                storage(1, true, S::VERTEX_FRAGMENT | S::COMPUTE),
                filtered(2, S::VERTEX_FRAGMENT | S::COMPUTE),
                filtered(3, S::VERTEX_FRAGMENT | S::COMPUTE),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: S::VERTEX_FRAGMENT | S::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                uniform(5, S::VERTEX_FRAGMENT | S::COMPUTE),
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: S::VERTEX_FRAGMENT | S::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: S::VERTEX_FRAGMENT | S::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                uniform(8, S::VERTEX_FRAGMENT | S::COMPUTE),
                wgpu::BindGroupLayoutEntry {
                    binding: 9,
                    visibility: S::VERTEX_FRAGMENT | S::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        // The parts with pipelines of their own, each made whole on the pool.
        let materials_layout = materials.layout.clone();
        let post = job!(
            jobs,
            [gpu, frame_layout],
            crate::post::Post::new(&gpu, &frame_layout)
        );
        let atmosphere = job!(jobs, [gpu], crate::atmosphere::Atmosphere::new(&gpu));
        let clouds = job!(jobs, [gpu, frame_layout, materials_layout], {
            let clouds = crate::clouds::Clouds::new(&gpu, &frame_layout, &materials_layout);
            let asked = crate::diagnose::get();
            let dome = crate::cloud_dome::CloudDome::new(
                &gpu,
                (asked.dome_size.into(), asked.dome_slices.into()),
                &frame_layout,
                &clouds.layout,
                &materials_layout,
            );
            (clouds, dome)
        });
        let full = scene.sizes.world_maps;
        let air = job!(jobs, [gpu, frame_layout], {
            crate::air::Air::new(&gpu, &frame_layout, COMMON, FULLSCREEN, HDR, full)
        });
        let weather = job!(jobs, [gpu, frame_layout], {
            crate::weather::Weather::new(&gpu, &frame_layout, COMMON, HDR, DEPTH, full)
        });
        let trails = job!(jobs, [gpu], crate::snow::Trails::new(&gpu, full));
        let water = job!(jobs, [gpu, frame_layout], {
            crate::water::WaterGpu::new(&gpu, &frame_layout, &crate::water::WaterTable::default())
        });
        let cover_pipelines = job!(jobs, [gpu, frame_layout], {
            crate::cover::CoverPipelines::new(&gpu, &frame_layout)
        });
        // Made here while the pool works: MetalFX's scaler is not Send.
        let temporal = crate::temporal::Temporal::new(gpu, output_format);
        let frame_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame"),
            size: FRAME_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let land_texture = land_texture(gpu, 1, 1, &[0u8; 16]);
        let shore_texture = shore_texture(gpu, 1, 1, &[0u8; 8]);
        let no_far = (
            land_texture.create_view(&Default::default()),
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("no far terrain"),
                size: 64,
                usage: wgpu::BufferUsages::UNIFORM,
                mapped_at_creation: false,
            }),
        );
        let scene_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene"),
            entries: &[
                storage(0, true, S::VERTEX_FRAGMENT),
                storage(1, true, S::VERTEX_FRAGMENT),
                storage(2, true, S::VERTEX_FRAGMENT),
                storage(3, true, S::VERTEX_FRAGMENT),
                storage(4, true, S::VERTEX_FRAGMENT),
                storage(5, true, S::VERTEX_FRAGMENT),
                #[cfg(feature = "natural-edges")]
                storage(6, true, S::FRAGMENT),
            ],
        });
        let card_indices = wgpu::util::DeviceExt::create_buffer_init(
            device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("card indices"),
                contents: &crate::particles::CARD_INDICES
                    .map(u16::to_le_bytes)
                    .concat(),
                usage: wgpu::BufferUsages::INDEX,
            },
        );
        let particle_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particles"),
            size: CARDS_AT + crate::particles::CARD_SIZE * crate::particles::MAX_CARDS as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let scene_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene"),
            layout: &scene_layout,
            entries: &[
                entire(0, &scene.instances.buffer),
                entire(1, &scene.visible),
                entire(2, &scene.terrain_cells.buffer),
                entire(3, &scene.cuts.buffer),
                entire(4, &scene.cut_lists.buffer),
                entire(5, &particle_buffer),
                #[cfg(feature = "natural-edges")]
                entire(6, &scene.vertices.buffer),
            ],
        });

        // The cull pass.
        let cull_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cull"),
            entries: &[
                uniform(0, S::COMPUTE),
                storage(1, true, S::COMPUTE),
                storage(2, true, S::COMPUTE),
                storage(3, true, S::COMPUTE),
                storage(4, true, S::COMPUTE),
                storage(5, false, S::COMPUTE),
                storage(6, false, S::COMPUTE),
                storage(7, false, S::COMPUTE),
                storage(8, true, S::COMPUTE),
            ],
        });
        let cull_params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cull params"),
            size: CULL_PARAMS_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let stats = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cull stats"),
            size: 16,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let cull_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cull"),
            layout: &cull_layout,
            entries: &[
                entire(0, &cull_params),
                entire(1, &scene.instances.buffer),
                entire(2, &scene.mesh_table),
                entire(3, &scene.mesh_buckets),
                entire(4, &scene.bucket_table),
                entire(5, &scene.args),
                entire(6, &scene.visible),
                entire(7, &stats),
                entire(8, &scene.cell_rects),
            ],
        });
        // The cascades' cull: the same pass, each cascade's parameters at its own offset, its
        // draws into the cascades' arguments and the visible list past the frame's.
        let shadow_params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("shadow cull params"),
            size: SHADOW_PARAMS_STRIDE * crate::scene::SHADOW_LISTS,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadow_cull_groups = (0..crate::scene::SHADOW_LISTS)
            .map(|c| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("shadow cull"),
                    layout: &cull_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &shadow_params,
                                offset: c * SHADOW_PARAMS_STRIDE,
                                size: wgpu::BufferSize::new(CULL_PARAMS_SIZE),
                            }),
                        },
                        entire(1, &scene.instances.buffer),
                        entire(2, &scene.mesh_table),
                        entire(3, &scene.mesh_buckets),
                        entire(4, &scene.bucket_table),
                        entire(5, &scene.shadow_args),
                        entire(6, &scene.visible),
                        entire(7, &stats),
                        entire(8, &scene.cell_rects),
                    ],
                })
            })
            .collect();
        let cull_hiz_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cull pyramid"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: S::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let storage_out = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: S::COMPUTE,
            ty: wgpu::BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format: wgpu::TextureFormat::R32Float,
                view_dimension: wgpu::TextureViewDimension::D2,
            },
            count: None,
        };
        let compute_texture = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: S::COMPUTE,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let hiz_first_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pyramid level 0"),
            entries: &[
                compute_texture(0, wgpu::TextureSampleType::Depth),
                storage_out(1),
            ],
        });
        let hiz_down_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pyramid level"),
            entries: &[
                compute_texture(0, wgpu::TextureSampleType::Float { filterable: false }),
                storage_out(1),
            ],
        });
        // A compute pipeline of one group's layout, made on the pool.
        let compute = |label: &'static str,
                       src: String,
                       entry: &'static str,
                       layouts: &[&wgpu::BindGroupLayout]| {
            let g = gpu.clone();
            let layouts: Vec<wgpu::BindGroupLayout> = layouts.iter().map(|&l| l.clone()).collect();
            jobs.run(move || {
                let module = g.shader(label, &src);
                let groups: Vec<Option<&wgpu::BindGroupLayout>> =
                    layouts.iter().map(Some).collect();
                let layout = g
                    .device
                    .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some(label),
                        bind_group_layouts: &groups,
                        immediate_size: 0,
                    });
                g.compute_pipeline(wgpu::ComputePipelineDescriptor {
                    label: Some(label),
                    layout: Some(&layout),
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    cache: None,
                })
            })
        };
        let hiz_first_pipeline = compute(
            "pyramid level 0",
            source::hiz_first(),
            "hiz_first",
            &[&hiz_first_layout],
        );
        let hiz_down_pipeline = compute(
            "pyramid level",
            source::hiz_down(),
            "hiz_down",
            &[&hiz_down_layout],
        );
        let cull_pipeline = compute(
            "cull",
            source::cull(),
            "cull",
            &[&cull_layout, &cull_hiz_layout],
        );
        let pick_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pick"),
            entries: &[
                compute_texture(0, wgpu::TextureSampleType::Uint),
                compute_texture(1, wgpu::TextureSampleType::Depth),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: S::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pick_pipeline = compute("pick", source::pick(), "pick", &[&pick_layout]);

        // The mesh pipelines.
        let mesh_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh"),
            bind_group_layouts: &[
                Some(&frame_layout),
                Some(&scene_layout),
                Some(&materials.layout),
            ],
            immediate_size: 0,
        });
        // The modules most pipelines share, read side by side before the pipelines are asked for.
        let module = |label: &'static str, src: String| {
            let g = gpu.clone();
            jobs.run(move || g.shader(label, &src))
        };
        let early = gpu.has(wgpu::Features::SHADER_EARLY_DEPTH_TEST);
        #[cfg(not(feature = "natural-edges"))]
        let cornered = |wgsl: String| wgsl;
        #[cfg(feature = "natural-edges")]
        let cornered = |wgsl: String| {
            if early {
                source::corners_early(&wgsl)
            } else {
                wgsl
            }
        };
        let gbuffer_module = module("gbuffer", cornered(source::gbuffer()));
        let forward = if early {
            source::forward_early()
        } else {
            source::forward()
        };
        // With the liquid's merged balls ([`crate::blobs_light`]) and the acid cloud's cards
        // ([`crate::acid_cards`]).
        let forward = crate::acid_cards::with(&crate::blobs_light::with(&forward, early));
        let forward_module = module("forward", forward);
        let shadow_module = module("shadow casters", cornered(source::shadow_cast()));
        let (gbuffer_module, forward_module, shadow_module) = (
            gbuffer_module.wait(),
            forward_module.wait(),
            shadow_module.wait(),
        );
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: crate::asset::mesh::VERTEX_SIZE,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &VERTEX_ATTRIBUTES,
        };
        // The pipeline that bakes the ground ([`crate::ground_bake`]),
        // the ground's own shader looking straight down.
        #[cfg(target_os = "android")]
        let ground_bake_pipeline = Some({
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("ground bake"),
                layout: Some(&mesh_layout),
                vertex: wgpu::VertexState {
                    module: &gbuffer_module,
                    entry_point: Some("vs_terrain_bake"),
                    compilation_options: Default::default(),
                    buffers: &[Some(vertex_layout.clone())],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &gbuffer_module,
                    entry_point: Some("fs_terrain_bake"),
                    compilation_options: Default::default(),
                    targets: &[
                        Some(crate::ground_bake::COLOUR.into()),
                        Some(crate::ground_bake::SURFACE.into()),
                    ],
                }),
                multiview_mask: None,
                cache: None,
            })
        });
        let gbuffer_targets = [
            Some(ALBEDO.into()),
            Some(NORMAL.into()),
            Some(MATERIAL.into()),
            Some(MOTION.into()),
            Some(IDS.into()),
            Some(IDS.into()),
        ];
        let blend_alpha = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        };
        let blend_add = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        };
        // A deferred kind's pipeline, an object's by `shader`.
        let mesh_pipeline = |kind: PipelineKind, shader: ObjectShader| {
            let object = shader.entry();
            let (module, fs, cull, blend) = match kind {
                PipelineKind::Opaque => (&gbuffer_module, object, Some(wgpu::Face::Back), None),
                PipelineKind::TwoSided => (&gbuffer_module, object, None, None),
                PipelineKind::Terrain => {
                    (&gbuffer_module, "fs_terrain", Some(wgpu::Face::Back), None)
                }
                PipelineKind::Translucent
                | PipelineKind::Additive
                | PipelineKind::Web
                | PipelineKind::Ice
                | PipelineKind::Pool => {
                    unreachable!("forward pipelines are made with the light's layout")
                }
            };
            let (g, mesh_layout, module, vertex_layout, gbuffer_targets) = (
                gpu.clone(),
                mesh_layout.clone(),
                module.clone(),
                vertex_layout.clone(),
                gbuffer_targets.clone(),
            );
            jobs.run(move || {
                let forward_target = [Some(wgpu::ColorTargetState {
                    format: HDR,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })];
                let targets: &[Option<wgpu::ColorTargetState>] = if kind.deferred() {
                    &gbuffer_targets
                } else {
                    &forward_target
                };
                g.render_pipeline(wgpu::RenderPipelineDescriptor {
                    label: Some("mesh"),
                    layout: Some(&mesh_layout),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs_main"),
                        compilation_options: Default::default(),
                        buffers: &[Some(vertex_layout)],
                    },
                    primitive: wgpu::PrimitiveState {
                        front_face: wgpu::FrontFace::Ccw,
                        cull_mode: cull,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: DEPTH,
                        depth_write_enabled: Some(kind.deferred()),
                        depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some(fs),
                        compilation_options: wgpu::PipelineCompilationOptions {
                            constants: &shader.constants(),
                            ..Default::default()
                        },
                        targets,
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            })
        };
        let mut pipelines: Vec<(PipelineKind, crate::jobs::Pending<wgpu::RenderPipeline>)> =
            PipelineKind::ALL
                .iter()
                .filter(|k| k.deferred() && !k.faded())
                .map(|&kind| (kind, mesh_pipeline(kind, ObjectShader::Whole)))
                .collect();
        let object_pipelines = [PipelineKind::Opaque, PipelineKind::TwoSided]
            .map(|kind| ObjectShader::ALL.map(|s| mesh_pipeline(kind, s)));

        // The sun's shadow casters: depth alone, both faces, cut-outs cut.
        let shadow_pipeline = |fs: Option<&'static str>| {
            job!(
                jobs,
                [gpu, mesh_layout, shadow_module, vertex_layout],
                gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                    label: Some("shadow casters"),
                    layout: Some(&mesh_layout),
                    vertex: wgpu::VertexState {
                        module: &shadow_module,
                        entry_point: Some(match fs {
                            #[cfg(feature = "natural-edges")]
                            Some("fs_shadow_corner") => "vs_shadow_corner",
                            _ => "vs_shadow",
                        }),
                        compilation_options: Default::default(),
                        buffers: &[Some(vertex_layout.clone())],
                    },
                    primitive: wgpu::PrimitiveState {
                        front_face: wgpu::FrontFace::Ccw,
                        cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: crate::shadows::FORMAT,
                        depth_write_enabled: Some(true),
                        depth_compare: Some(wgpu::CompareFunction::Less),
                        stencil: Default::default(),
                        bias: wgpu::DepthBiasState {
                            constant: 2,
                            slope_scale: 2.0,
                            clamp: 0.0,
                        },
                    }),
                    multisample: Default::default(),
                    fragment: fs.map(|entry| wgpu::FragmentState {
                        module: &shadow_module,
                        entry_point: Some(entry),
                        compilation_options: Default::default(),
                        targets: &[],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            )
        };
        let shadow_pipelines = [
            shadow_pipeline(Some("fs_shadow")),
            shadow_pipeline(None),
            #[cfg(feature = "natural-edges")]
            shadow_pipeline(Some("fs_shadow_corner")),
        ];
        let shadow_wipe_pipeline = job!(
            jobs,
            [gpu, mesh_layout, shadow_module],
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("shadow wipe"),
                layout: Some(&mesh_layout),
                vertex: wgpu::VertexState {
                    module: &shadow_module,
                    entry_point: Some("vs_wipe"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: crate::shadows::FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: None,
                multiview_mask: None,
                cache: None,
            })
        );
        // The weather's shelter map: depth alone, straight down, both faces.
        let shelter_pipeline = job!(
            jobs,
            [gpu, mesh_layout, shadow_module, vertex_layout],
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("shelter"),
                layout: Some(&mesh_layout),
                vertex: wgpu::VertexState {
                    module: &shadow_module,
                    entry_point: Some("vs_shelter"),
                    compilation_options: Default::default(),
                    buffers: &[Some(vertex_layout.clone())],
                },
                primitive: wgpu::PrimitiveState {
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: crate::weather::SHELTER_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: None,
                multiview_mask: None,
                cache: None,
            })
        );
        let shadow_atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow atlas"),
            size: wgpu::Extent3d {
                width: scene.sizes.shadow_atlas,
                height: scene.sizes.shadow_atlas,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::shadows::FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let shadow_cmp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow compare"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        // The lamps and their clusters.
        let lamp_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame lamps"),
            size: crate::lamps::LAMP_SIZE
                * (crate::lamps::MAX_FRAME_LAMPS + crate::lamps::MAX_ROOM_BOXES) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let flame_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame flames"),
            size: crate::flames::FLAME_SIZE * crate::flames::MAX_FRAME_FLAMES as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fall_room = if full { crate::falls::RUNTIME_FALLS } else { 1 };
        let fall_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame falls"),
            size: crate::falls::FALL_SIZE * fall_room as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let jet_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame jets"),
            size: crate::fountains::JET_HEAD
                + crate::fountains::JET_SIZE * crate::fountains::MAX_FRAME_JETS as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let cluster_capacity = if full {
            CLUSTER_TILES.0 * CLUSTER_TILES.1
        } else {
            1
        };
        let (cluster_counts, cluster_lamps) = cluster_buffers(device, cluster_capacity);
        let cluster_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("clusters"),
            entries: &[
                storage(0, true, S::COMPUTE),
                storage(1, false, S::COMPUTE),
                storage(2, false, S::COMPUTE),
            ],
        });
        let cluster_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("clusters"),
            layout: &cluster_layout,
            entries: &[
                entire(0, &lamp_buffer),
                entire(1, &cluster_counts),
                entire(2, &cluster_lamps),
            ],
        });
        let cluster_pipeline = compute(
            "clusters",
            if splits_lamps(gpu) {
                source::clusters_by_room()
            } else {
                source::clusters()
            },
            "build",
            &[&frame_layout, &cluster_layout],
        );
        // The ambient occlusion's search.
        let storage_tex = |binding, format| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: S::COMPUTE,
            ty: wgpu::BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format,
                view_dimension: wgpu::TextureViewDimension::D2,
            },
            count: None,
        };
        let unfiltered = wgpu::TextureSampleType::Float { filterable: false };
        let gtao_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gtao"),
            entries: &[
                compute_texture(0, wgpu::TextureSampleType::Depth),
                storage_tex(1, wgpu::TextureFormat::Rgba16Float),
                uniform(2, S::COMPUTE),
            ],
        });
        let ao_gather_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ao gather"),
            entries: &[
                compute_texture(0, unfiltered),
                compute_texture(1, unfiltered),
                compute_texture(2, unfiltered),
                compute_texture(3, wgpu::TextureSampleType::Depth),
                storage_tex(4, wgpu::TextureFormat::Rgba16Float),
                uniform(5, S::COMPUTE),
            ],
        });
        let ao_blur_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ao blur"),
            entries: &[
                compute_texture(0, unfiltered),
                storage_tex(1, wgpu::TextureFormat::Rgba8Unorm),
            ],
        });
        let ao_params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ao params"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ao_gather_pipeline = compute(
            "ao gather",
            source::ao_filter(),
            "gather",
            &[&frame_layout, &ao_gather_layout],
        );
        let ao_blur_pipeline = compute(
            "ao blur",
            source::ao_blur(),
            "blur",
            &[&frame_layout, &ao_blur_layout],
        );
        let wet_ground_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wet ground"),
            entries: &[
                compute_texture(0, wgpu::TextureSampleType::Depth),
                compute_texture(1, unfiltered),
                compute_texture(2, unfiltered),
                compute_texture(3, wgpu::TextureSampleType::Depth),
                compute_texture(4, unfiltered),
                storage_tex(5, wgpu::TextureFormat::Rgba8Unorm),
            ],
        });
        let wet_ground_pipeline = compute(
            "wet ground",
            source::wet_ground(),
            "wet_ground",
            &[&frame_layout, &wet_ground_layout],
        );
        let gtao_pipeline = compute(
            "gtao",
            source::gtao(),
            "gtao",
            &[&frame_layout, &gtao_layout],
        );
        // The probes and their update.
        let probe_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("probes"),
            size: u64::from(PROBE_DIMS.0 * PROBE_DIMS.1 * PROBE_DIMS.2) * PROBE_BYTES,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let probe_grid = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("probe grid"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let probe_lamps = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("probe lamps"),
            size: crate::lamps::PROBE_LAMPS as u64 * 64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let probe_pipeline = gpu.rays().then(|| {
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("probes"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: S::COMPUTE,
                        ty: wgpu::BindingType::AccelerationStructure {
                            vertex_return: false,
                        },
                        count: None,
                    },
                    storage(1, false, S::COMPUTE),
                    storage(2, true, S::COMPUTE),
                    storage(3, true, S::COMPUTE),
                    storage(4, true, S::COMPUTE),
                    storage(5, true, S::COMPUTE),
                    uniform(6, S::COMPUTE),
                    storage(7, true, S::COMPUTE),
                ],
            });
            let pipeline = compute(
                "probes",
                source::probes(),
                "update",
                &[&frame_layout, &layout, &materials.layout],
            );
            // The mirrors' rays: the G-buffer's depth, normals, surface and ids, what they met out.
            let tex = |binding, sample_type| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: S::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            };
            let mirror_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("mirror rays"),
                entries: &[
                    tex(0, wgpu::TextureSampleType::Depth),
                    tex(1, wgpu::TextureSampleType::Float { filterable: false }),
                    tex(2, wgpu::TextureSampleType::Float { filterable: false }),
                    tex(3, wgpu::TextureSampleType::Uint),
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: S::COMPUTE,
                        ty: wgpu::BindingType::StorageTexture {
                            access: wgpu::StorageTextureAccess::WriteOnly,
                            format: wgpu::TextureFormat::Rgba16Float,
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                    storage(5, false, S::COMPUTE),
                    storage(6, false, S::COMPUTE),
                ],
            });
            let layouts = [&frame_layout, &layout, &materials.layout, &mirror_layout];
            let find = compute("mirror find", source::probes(), "mirror_find", &layouts);
            let mirror = compute("mirror rays", source::probes(), "mirror", &layouts);
            (pipeline, layout, (find, mirror), mirror_layout)
        });
        // The particles' vertices take the sun's shadow, the lamps and the probes too
        // (`particles.wgsl` `lit_once`).
        let lit = |e: wgpu::BindGroupLayoutEntry| wgpu::BindGroupLayoutEntry {
            visibility: S::VERTEX_FRAGMENT,
            ..e
        };
        let light_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("light"),
            entries: &[
                lit(texture(0, wgpu::TextureSampleType::Depth)),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: S::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                storage(2, true, S::VERTEX_FRAGMENT),
                storage(3, true, S::VERTEX_FRAGMENT),
                storage(4, true, S::VERTEX_FRAGMENT),
                lit(texture(
                    5,
                    wgpu::TextureSampleType::Float { filterable: false },
                )),
                lit(texture(
                    6,
                    wgpu::TextureSampleType::Float { filterable: false },
                )),
                storage(7, true, S::VERTEX_FRAGMENT),
                uniform(8, S::VERTEX_FRAGMENT),
                lit(texture(9, wgpu::TextureSampleType::Depth)),
                texture(10, wgpu::TextureSampleType::Depth),
                uniform(11, S::VERTEX),
                storage(12, true, S::VERTEX_FRAGMENT),
                texture(13, wgpu::TextureSampleType::Float { filterable: true }),
                texture(14, wgpu::TextureSampleType::Float { filterable: true }),
                storage(15, true, S::VERTEX_FRAGMENT),
                storage(16, true, S::VERTEX_FRAGMENT),
                texture(17, wgpu::TextureSampleType::Float { filterable: true }),
                texture(18, wgpu::TextureSampleType::Float { filterable: true }),
                // The big vapour bodies marched at half size ([`crate::puffs::half_bodies`]).
                texture(19, wgpu::TextureSampleType::Float { filterable: true }),
                // The mirrors' traced rays.
                texture(20, wgpu::TextureSampleType::Float { filterable: false }),
                // The balls' light and the baked noise ([`crate::vapour`]).
                lit(texture(
                    21,
                    wgpu::TextureSampleType::Float { filterable: false },
                )),
                lit(texture(
                    22,
                    wgpu::TextureSampleType::Float { filterable: true },
                )),
                // The shelter map's highest and lowest round each metre ([`crate::weather`]).
                texture(23, wgpu::TextureSampleType::Float { filterable: false }),
            ],
        });
        // The translucent surfaces' and particles' pipelines: lit as the opaque world is, their
        // light's group fourth; sorted (one target) or order-independent (three).
        let forward_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("forward"),
            bind_group_layouts: &[
                Some(&frame_layout),
                Some(&scene_layout),
                Some(&materials.layout),
                Some(&light_layout),
            ],
            immediate_size: 0,
        });
        let oit_add = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let oit_reveal = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::OneMinusSrc,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::REPLACE,
        };
        let forward =
            |label: &'static str, vs: &'static str, fs: &'static str, additive: bool, oit: bool| {
                job!(
                    jobs,
                    [gpu, forward_layout, forward_module, vertex_layout],
                    {
                        let target = |format, blend, on: bool| {
                            Some(wgpu::ColorTargetState {
                                format,
                                blend: Some(blend),
                                write_mask: if on {
                                    wgpu::ColorWrites::ALL
                                } else {
                                    wgpu::ColorWrites::empty()
                                },
                            })
                        };
                        // The reactive mask keeps the most any draw changed a pixel by.
                        let most = wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Max,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Max,
                            },
                        };
                        // A particle's shader multiplies by its own alpha, whichever way it blends.
                        let (picture, added) = match (fs, additive) {
                            ("fs_particle", _) => (
                                wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
                                wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
                            ),
                            (_, true) => (blend_add, ADDED_BLEND),
                            (_, false) => (blend_alpha, ADDED_OVER),
                        };
                        let sorted = [
                            target(HDR, picture, true),
                            target(wgpu::TextureFormat::R8Unorm, most, true),
                            target(ADDED, added, true),
                        ];
                        // Under `oit` additive light goes to a target of its own, laid on top afterwards.
                        let three = [
                            target(HDR, blend_add, true),
                            target(OIT_ACCUM, oit_add, true),
                            target(OIT_REVEAL, oit_reveal, true),
                            target(ADDED, ADDED_BLEND, true),
                        ];
                        let targets: &[Option<wgpu::ColorTargetState>] =
                            if oit { &three } else { &sorted };
                        // A small card's corners stand in the particles' buffer.
                        let buffers = [Some(vertex_layout.clone())];
                        let buffers = &buffers[usize::from(vs == "vs_card")..];
                        gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                            label: Some(label),
                            layout: Some(&forward_layout),
                            vertex: wgpu::VertexState {
                                module: &forward_module,
                                entry_point: Some(vs),
                                compilation_options: Default::default(),
                                buffers,
                            },
                            primitive: wgpu::PrimitiveState {
                                front_face: wgpu::FrontFace::Ccw,
                                cull_mode: None,
                                ..Default::default()
                            },
                            depth_stencil: Some(wgpu::DepthStencilState {
                                format: DEPTH,
                                depth_write_enabled: Some(false),
                                depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                                stencil: Default::default(),
                                bias: Default::default(),
                            }),
                            multisample: Default::default(),
                            fragment: Some(wgpu::FragmentState {
                                module: &forward_module,
                                entry_point: Some(fs),
                                compilation_options: Default::default(),
                                targets,
                            }),
                            multiview_mask: None,
                            cache: None,
                        })
                    }
                )
            };
        pipelines.push((
            PipelineKind::Translucent,
            forward("translucent", "vs_main", "fs_translucent", false, false),
        ));
        pipelines.push((
            PipelineKind::Additive,
            forward("additive", "vs_main", "fs_translucent", true, false),
        ));
        let oit_pipelines = [
            forward(
                "translucent oit",
                "vs_main",
                "fs_translucent_oit",
                false,
                true,
            ),
            forward("additive oit", "vs_main", "fs_translucent_oit", true, true),
        ];
        let particle_pipelines = [
            forward("particles", "vs_particle", "fs_particle", false, false),
            forward("particle cards", "vs_card", "fs_particle", false, false),
        ];
        let particle_oit_pipelines = [
            forward(
                "particles oit",
                "vs_particle",
                "fs_particle_oit",
                false,
                true,
            ),
            forward(
                "particle cards oit",
                "vs_card",
                "fs_particle_oit",
                false,
                true,
            ),
        ];
        let web_pipelines = [
            forward("webs", "vs_web", "fs_web", false, false),
            forward("webs oit", "vs_web", "fs_web_oit", false, true),
        ];
        let flame_pipelines = [
            forward("flames", "vs_flame", "fs_flame", true, false),
            forward("flames oit", "vs_flame", "fs_flame_oit", true, true),
        ];
        let fire_card_pipelines = [
            forward("fire cards", "vs_fire_card", "fs_fire_card", true, false),
            forward(
                "fire cards oit",
                "vs_fire_card",
                "fs_fire_card_oit",
                true,
                true,
            ),
        ];
        let fall_pipelines = [
            forward("falls", "vs_fall", "fs_fall", false, false),
            forward("falls oit", "vs_fall", "fs_fall_oit", false, true),
        ];
        let bolt_pipelines = [
            forward("bolts", "vs_bolt", "fs_bolt", true, false),
            forward("bolts oit", "vs_bolt", "fs_bolt_oit", true, true),
        ];
        let surge_pipelines = [
            forward("surges", "vs_surge", "fs_surge", true, false),
            forward("surges oit", "vs_surge", "fs_surge_oit", true, true),
        ];
        // Faded objects: their depth, or (`seen`) the surface seen through.
        let faded = |label: &'static str, seen: bool, two_sided: bool| {
            job!(
                jobs,
                [gpu, forward_layout, forward_module, vertex_layout],
                {
                    let most = wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Max,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Max,
                        },
                    };
                    let target = |format, blend| {
                        Some(wgpu::ColorTargetState {
                            format,
                            blend: Some(blend),
                            write_mask: wgpu::ColorWrites::ALL,
                        })
                    };
                    let seen_targets = [
                        target(HDR, blend_alpha),
                        target(wgpu::TextureFormat::R8Unorm, most),
                        target(MOTION, blend_alpha),
                        Some(IDS.into()),
                    ];
                    let (fs, targets): (&str, &[Option<wgpu::ColorTargetState>]) = if seen {
                        ("fs_faded", &seen_targets)
                    } else {
                        ("fs_faded_depth", &[])
                    };
                    gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                        label: Some(label),
                        layout: Some(&forward_layout),
                        vertex: wgpu::VertexState {
                            module: &forward_module,
                            entry_point: Some("vs_main"),
                            compilation_options: Default::default(),
                            buffers: &[Some(vertex_layout.clone())],
                        },
                        primitive: wgpu::PrimitiveState {
                            front_face: wgpu::FrontFace::Ccw,
                            cull_mode: if two_sided {
                                None
                            } else {
                                Some(wgpu::Face::Back)
                            },
                            ..Default::default()
                        },
                        depth_stencil: Some(wgpu::DepthStencilState {
                            format: DEPTH,
                            depth_write_enabled: Some(!seen),
                            depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                            stencil: Default::default(),
                            bias: Default::default(),
                        }),
                        multisample: Default::default(),
                        fragment: Some(wgpu::FragmentState {
                            module: &forward_module,
                            entry_point: Some(fs),
                            compilation_options: Default::default(),
                            targets,
                        }),
                        multiview_mask: None,
                        cache: None,
                    })
                }
            )
        };
        let faded_depth_pipelines = [
            faded("faded depth", false, false),
            faded("faded depth two-sided", false, true),
        ];
        let faded_pipelines = [
            faded("faded", true, false),
            faded("faded two-sided", true, true),
        ];
        // Translucent surfaces' objects into the objects target, nearest last, for the pick.
        let translucent_object_pipeline = job!(
            jobs,
            [gpu, forward_layout, forward_module, vertex_layout],
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("translucent objects"),
                layout: Some(&forward_layout),
                vertex: wgpu::VertexState {
                    module: &forward_module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(vertex_layout.clone())],
                },
                primitive: wgpu::PrimitiveState {
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &forward_module,
                    entry_point: Some("fs_translucent_object"),
                    compilation_options: Default::default(),
                    targets: &[Some(IDS.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        );
        // Glacier ice: over the frame it reads behind it, writing its depth.
        let ice_pipeline = job!(
            jobs,
            [gpu, forward_layout, forward_module, vertex_layout],
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("ice"),
                layout: Some(&forward_layout),
                vertex: wgpu::VertexState {
                    module: &forward_module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(vertex_layout.clone())],
                },
                primitive: wgpu::PrimitiveState {
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: Some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &forward_module,
                    entry_point: Some("fs_ice"),
                    compilation_options: Default::default(),
                    targets: &[
                        Some(wgpu::ColorTargetState {
                            format: HDR,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        }),
                        // The reactive mask, which only the vapour marks.
                        Some(wgpu::ColorTargetState {
                            format: wgpu::TextureFormat::R8Unorm,
                            blend: None,
                            write_mask: wgpu::ColorWrites::empty(),
                        }),
                    ],
                }),
                multiview_mask: None,
                cache: None,
            })
        );
        // See-through ice: as the ice, its depth left unwritten.
        let see_through_pipeline = job!(
            jobs,
            [gpu, forward_layout, forward_module, vertex_layout],
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("see-through ice"),
                layout: Some(&forward_layout),
                vertex: wgpu::VertexState {
                    module: &forward_module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(vertex_layout.clone())],
                },
                primitive: wgpu::PrimitiveState {
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: Some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &forward_module,
                    entry_point: Some("fs_ice"),
                    compilation_options: Default::default(),
                    targets: &[
                        Some(wgpu::ColorTargetState {
                            format: HDR,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        }),
                        // The reactive mask, which only the vapour marks.
                        Some(wgpu::ColorTargetState {
                            format: wgpu::TextureFormat::R8Unorm,
                            blend: None,
                            write_mask: wgpu::ColorWrites::empty(),
                        }),
                    ],
                }),
                multiview_mask: None,
                cache: None,
            })
        );
        // A basin's water: over the frame it reads behind it, writing its depth.
        let pool_pipeline = job!(
            jobs,
            [gpu, forward_layout, forward_module, vertex_layout],
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("pool"),
                layout: Some(&forward_layout),
                vertex: wgpu::VertexState {
                    module: &forward_module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(vertex_layout.clone())],
                },
                primitive: wgpu::PrimitiveState {
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: Some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &forward_module,
                    entry_point: Some("fs_pool"),
                    compilation_options: Default::default(),
                    targets: &[
                        Some(wgpu::ColorTargetState {
                            format: HDR,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        }),
                        Some(wgpu::ColorTargetState {
                            format: wgpu::TextureFormat::R8Unorm,
                            blend: None,
                            write_mask: wgpu::ColorWrites::empty(),
                        }),
                    ],
                }),
                multiview_mask: None,
                cache: None,
            })
        );
        // A fountain's jets: strips of water laid over the frame and the basins, not written to
        // the depth; each marks the pixels it changes for the upscaler.
        let jet_pipeline = job!(
            jobs,
            [gpu, forward_layout, forward_module],
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("jets"),
                layout: Some(&forward_layout),
                vertex: wgpu::VertexState {
                    module: &forward_module,
                    entry_point: Some("vs_jet"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &forward_module,
                    entry_point: Some("fs_jet"),
                    compilation_options: Default::default(),
                    targets: &[
                        Some(wgpu::ColorTargetState {
                            format: HDR,
                            blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                            write_mask: wgpu::ColorWrites::ALL,
                        }),
                        Some(wgpu::ColorTargetState {
                            format: wgpu::TextureFormat::R8Unorm,
                            blend: Some(wgpu::BlendState {
                                color: wgpu::BlendComponent {
                                    src_factor: wgpu::BlendFactor::One,
                                    dst_factor: wgpu::BlendFactor::One,
                                    operation: wgpu::BlendOperation::Max,
                                },
                                alpha: wgpu::BlendComponent {
                                    src_factor: wgpu::BlendFactor::One,
                                    dst_factor: wgpu::BlendFactor::One,
                                    operation: wgpu::BlendOperation::Max,
                                },
                            }),
                            write_mask: wgpu::ColorWrites::ALL,
                        }),
                    ],
                }),
                multiview_mask: None,
                cache: None,
            })
        );
        // Liquid balls, drawn with the ice ([`crate::particles::Look::Blob`]).
        let blob_pipeline = job!(
            jobs,
            [gpu, forward_layout, forward_module],
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("blobs"),
                layout: Some(&forward_layout),
                vertex: wgpu::VertexState {
                    module: &forward_module,
                    entry_point: Some(crate::blobs_light::STAGES.0),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &forward_module,
                    entry_point: Some(crate::blobs_light::STAGES.1),
                    compilation_options: Default::default(),
                    targets: &[
                        Some(wgpu::ColorTargetState {
                            format: HDR,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        }),
                        // The reactive mask, which only the vapour marks.
                        Some(wgpu::ColorTargetState {
                            format: wgpu::TextureFormat::R8Unorm,
                            blend: None,
                            write_mask: wgpu::ColorWrites::empty(),
                        }),
                    ],
                }),
                multiview_mask: None,
                cache: None,
            })
        );
        // Heat haze, drawn with the ice over what is behind it ([`crate::particles::Look::Haze`]).
        let haze_pipeline = job!(
            jobs,
            [gpu, forward_layout, forward_module],
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("haze"),
                layout: Some(&forward_layout),
                vertex: wgpu::VertexState {
                    module: &forward_module,
                    entry_point: Some("vs_haze"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &forward_module,
                    entry_point: Some("fs_haze"),
                    compilation_options: Default::default(),
                    targets: &[
                        Some(wgpu::ColorTargetState {
                            format: HDR,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        }),
                        Some(wgpu::ColorTargetState {
                            format: wgpu::TextureFormat::R8Unorm,
                            blend: None,
                            write_mask: wgpu::ColorWrites::empty(),
                        }),
                    ],
                }),
                multiview_mask: None,
                cache: None,
            })
        );
        // Vapour, drawn with the ice over what is behind it ([`crate::particles::Look::Puff`]).
        // In the ice stage (under `oit`), and among the translucent with the added light's target
        // (`sorted`), which it leaves alone.
        let puff_with = |label: &'static str,
                         sorted: bool,
                         vertex: &'static str,
                         fragment: &'static str,
                         only: Option<u8>| {
            job!(
                jobs,
                [gpu, forward_layout, forward_module],
                gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&forward_layout),
                    vertex: wgpu::VertexState {
                        module: &forward_module,
                        entry_point: Some(vertex),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: DEPTH,
                        depth_write_enabled: Some(false),
                        depth_compare: Some(wgpu::CompareFunction::Always),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &forward_module,
                        entry_point: Some(fragment),
                        compilation_options: wgpu::PipelineCompilationOptions {
                            constants: &puff_constants(only),
                            ..Default::default()
                        },
                        targets: &[
                            Some(wgpu::ColorTargetState {
                                format: HDR,
                                blend: Some(wgpu::BlendState {
                                    color: wgpu::BlendComponent {
                                        src_factor: wgpu::BlendFactor::One,
                                        dst_factor: wgpu::BlendFactor::SrcAlpha,
                                        operation: wgpu::BlendOperation::Add,
                                    },
                                    alpha: wgpu::BlendComponent {
                                        src_factor: wgpu::BlendFactor::Zero,
                                        dst_factor: wgpu::BlendFactor::One,
                                        operation: wgpu::BlendOperation::Add,
                                    },
                                }),
                                write_mask: wgpu::ColorWrites::ALL,
                            }),
                            // How much it changes the pixel, for the upscaler: the most of any draw.
                            Some(wgpu::ColorTargetState {
                                format: wgpu::TextureFormat::R8Unorm,
                                blend: Some(wgpu::BlendState {
                                    color: wgpu::BlendComponent {
                                        src_factor: wgpu::BlendFactor::One,
                                        dst_factor: wgpu::BlendFactor::One,
                                        operation: wgpu::BlendOperation::Max,
                                    },
                                    alpha: wgpu::BlendComponent {
                                        src_factor: wgpu::BlendFactor::One,
                                        dst_factor: wgpu::BlendFactor::One,
                                        operation: wgpu::BlendOperation::Max,
                                    },
                                }),
                                write_mask: wgpu::ColorWrites::ALL,
                            }),
                            sorted.then_some(wgpu::ColorTargetState {
                                format: ADDED,
                                blend: Some(ADDED_BLEND),
                                write_mask: wgpu::ColorWrites::empty(),
                            }),
                        ][..1 + 1 + usize::from(sorted)],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            )
        };
        // An Adreno's driver fails to link the marched puffs (and loses the
        // device), so their pipelines are made from the acid cloud's cards, the march's own stand-in.
        #[cfg(target_os = "android")]
        let puff = |label, sorted, only| {
            let (vertex, fragment) = crate::acid_cards::STAGES;
            puff_with(label, sorted, vertex, fragment, only)
        };
        #[cfg(not(target_os = "android"))]
        let puff = |label, sorted, only| puff_with(label, sorted, "vs_puff", "fs_puff", only);
        let puff_pipeline = puff("puffs", false, None);
        // Each kind by its own: a shader holding one kind's code is lighter, and the one holding
        // them all hangs Radeon cards ([`crate::puffs::KIND_NAMES`]).
        let puff_sorted_alone: Vec<_> = crate::puffs::kinds()
            .map(|kind| puff("puffs sorted, one kind", true, Some(kind)))
            .collect();
        // An acid cloud as cards, in its marched pipeline's place ([`crate::acid_cards`]).
        let acid_cards = {
            let (vertex, fragment) = crate::acid_cards::STAGES;
            puff_with("acid cards", true, vertex, fragment, None)
        };
        let fog_pipelines: Vec<_> = crate::puffs::kinds()
            .map(|kind| {
                crate::fogs::light(kind)
                    .then(|| puff_with("fogs, one kind", true, "vs_fog", "fs_fog", Some(kind)))
            })
            .collect();
        let puff_light: Vec<_> = crate::light_vapour::KINDS
            .into_iter()
            .filter(|_| crate::diagnose::get().dust_cards)
            .map(|kind| {
                let p = puff_with(
                    "vapor cards",
                    true,
                    "vs_light_puff",
                    "fs_light_puff",
                    Some(kind),
                );
                (kind, p)
            })
            .collect();
        // The big vapour bodies, each marched at half size into its quarter of their picture.
        let puff_half = |only: Option<u8>| {
            job!(
                jobs,
                [gpu, forward_layout, forward_module],
                gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                    label: Some("puffs at half size"),
                    layout: Some(&forward_layout),
                    vertex: wgpu::VertexState {
                        module: &forward_module,
                        entry_point: Some("vs_puff"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &forward_module,
                        entry_point: Some("fs_puff_half"),
                        compilation_options: wgpu::PipelineCompilationOptions {
                            constants: &puff_constants(only),
                            ..Default::default()
                        },
                        targets: &[Some(HDR.into())],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            )
        };
        let marched = crate::diagnose::get().marched;
        // Dust is the sum's main look, its grains laid over each body ([`crate::light_vapour`]).
        let dust_main = !crate::diagnose::get().dust_summed;
        let dust_grains = (dust_main && !marched).then(|| {
            puff_with(
                "dust grains",
                true,
                "vs_dust_grains",
                "fs_dust_grains",
                None,
            )
        });
        let vapour_pass = |label: &'static str,
                           vertex: &'static str,
                           fragment: &'static str,
                           blend: Option<wgpu::BlendState>| {
            job!(
                jobs,
                [gpu, forward_layout, forward_module],
                gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&forward_layout),
                    vertex: wgpu::VertexState {
                        module: &forward_module,
                        entry_point: Some(vertex),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &forward_module,
                        entry_point: Some(fragment),
                        compilation_options: wgpu::PipelineCompilationOptions {
                            constants: &[("VAPOUR_DUST_MAIN", f64::from(u8::from(dust_main)))],
                            ..Default::default()
                        },
                        targets: &[Some(wgpu::ColorTargetState {
                            format: HDR,
                            blend,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            )
        };
        let mut vapour_pipelines: Vec<_> = if marched {
            Vec::new()
        } else {
            vec![
                vapour_pass(
                    "vapor balls' light",
                    "vs_vapour_light",
                    "fs_vapour_light",
                    None,
                ),
                vapour_pass("vapor summed", "vs_vapour", "fs_vapour", None),
                puff_with("vapor laid", true, "vs_vapour", "fs_vapour_laid", None),
            ]
        };
        // A creature's smoke and a Shadow's crown as lit cards ([`crate::smoke_cards`]).
        if !marched {
            vapour_pipelines.push(vapour_pass(
                "smoke cards",
                "vs_smoke_card",
                "fs_smoke_card",
                Some(crate::smoke_cards::BLEND),
            ));
            vapour_pipelines.push(puff_with(
                "smoke cards laid",
                true,
                "vs_vapour",
                "fs_smoke_cards_laid",
                None,
            ));
            vapour_pipelines.push(puff_with(
                "crown cards",
                true,
                "vs_crown_card",
                "fs_crown_card",
                None,
            ));
        }
        let puff_cards = (!marched).then(|| {
            job!(
                jobs,
                [gpu, forward_layout, forward_module],
                crate::puff_cards::pipeline(&gpu, &forward_layout, &forward_module, HDR)
            )
        });
        let lobes_pipeline =
            (!marched).then(|| puff_with("snow light", true, "vs_lobes", "fs_lobes", None));
        // The fogs read it on every path.
        let baked = true;
        let vapour_noise = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vapor noise"),
            size: wgpu::Extent3d {
                width: if baked { crate::vapour::NOISE.0 } else { 1 },
                height: if baked { crate::vapour::NOISE.1 } else { 1 },
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        if baked {
            gpu.queue.write_texture(
                vapour_noise.as_image_copy(),
                &crate::vapour::noise(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(crate::vapour::NOISE.0 * 8),
                    rows_per_image: None,
                },
                vapour_noise.size(),
            );
        }
        let puff_half_alone: Vec<_> = if marched {
            crate::puffs::kinds()
                .map(|kind| crate::puffs::halves(kind).then(|| puff_half(Some(kind))))
                .collect()
        } else {
            Vec::new()
        };
        // The lamps' rays: the G-buffer's depth and normals, the world's top level, the
        // shadows out, the lamps and the slots they are traced for.
        let ray_slots = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("lamp ray slots"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ray_pipeline = gpu.rays().then(|| {
            let compute_tex = |binding, sample_type| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: S::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            };
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("lamp rays"),
                entries: &[
                    compute_tex(0, wgpu::TextureSampleType::Depth),
                    compute_tex(1, wgpu::TextureSampleType::Float { filterable: false }),
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: S::COMPUTE,
                        ty: wgpu::BindingType::AccelerationStructure {
                            vertex_return: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: S::COMPUTE,
                        ty: wgpu::BindingType::StorageTexture {
                            access: wgpu::StorageTextureAccess::WriteOnly,
                            format: wgpu::TextureFormat::Rgba8Unorm,
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                    storage(4, true, S::COMPUTE),
                    uniform(5, S::COMPUTE),
                    #[cfg(feature = "natural-edges")]
                    storage(6, true, S::COMPUTE),
                    #[cfg(feature = "natural-edges")]
                    storage(7, true, S::COMPUTE),
                    #[cfg(feature = "natural-edges")]
                    storage(8, true, S::COMPUTE),
                    #[cfg(feature = "natural-edges")]
                    storage(9, true, S::COMPUTE),
                ],
            });
            let pipeline = compute(
                "lamp rays",
                source::lamp_rays(),
                "trace",
                &[&frame_layout, &layout],
            );
            (pipeline, layout)
        });

        // The ground's depth prepass: the terrain's own vertices, depth alone.
        let depth_pipeline = job!(
            jobs,
            [gpu, vertex_layout, mesh_layout, gbuffer_module],
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("ground depth"),
                layout: Some(&mesh_layout),
                vertex: wgpu::VertexState {
                    module: &gbuffer_module,
                    entry_point: Some("vs_depth"),
                    compilation_options: Default::default(),
                    buffers: &[Some(vertex_layout.clone())],
                },
                primitive: wgpu::PrimitiveState {
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: Some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &gbuffer_module,
                    entry_point: Some("fs_depth"),
                    compilation_options: Default::default(),
                    targets: &[],
                }),
                multiview_mask: None,
                cache: None,
            })
        );

        // The full-screen passes.
        let unfilterable = wgpu::TextureSampleType::Float { filterable: false };
        let split_lamps = splits_lamps(gpu);
        let mut lighting_entries = vec![
            texture(0, unfilterable),
            texture(1, unfilterable),
            texture(2, unfilterable),
            texture(3, wgpu::TextureSampleType::Depth),
            texture(4, wgpu::TextureSampleType::Float { filterable: true }),
            texture(5, wgpu::TextureSampleType::Float { filterable: true }),
            texture(6, wgpu::TextureSampleType::Uint),
            // What the mirrors showed last frame.
            texture(7, wgpu::TextureSampleType::Float { filterable: true }),
            texture(8, unfilterable),
        ];
        if split_lamps {
            // The lamps' light from their own pass.
            lighting_entries.extend([9, 10, 11].map(|k| texture(k, unfilterable)));
        }
        let lighting_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("lighting"),
            entries: &lighting_entries,
        });
        let tonemap_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tonemap"),
            entries: &[
                texture(0, unfilterable),
                texture(1, wgpu::TextureSampleType::Float { filterable: true }),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: S::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                storage(3, true, S::FRAGMENT),
                texture(4, wgpu::TextureSampleType::Depth),
                texture(5, wgpu::TextureSampleType::Uint),
                texture(6, unfilterable),
                texture(7, wgpu::TextureSampleType::Uint),
            ],
        });
        // A full-screen pass of its own module, made on the pool.
        let fullscreen = |label: &'static str,
                          src: String,
                          fs: &'static str,
                          layouts: &[&wgpu::BindGroupLayout],
                          targets: Vec<Option<wgpu::ColorTargetState>>| {
            let layouts: Vec<wgpu::BindGroupLayout> = std::iter::once(&frame_layout)
                .chain(layouts.iter().copied())
                .cloned()
                .collect();
            job!(jobs, [gpu], {
                let module = gpu.shader(label, &src);
                let groups: Vec<Option<&wgpu::BindGroupLayout>> =
                    layouts.iter().map(Some).collect();
                gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&gpu.device.create_pipeline_layout(
                        &wgpu::PipelineLayoutDescriptor {
                            label: Some(label),
                            bind_group_layouts: &groups,
                            immediate_size: 0,
                        },
                    )),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs_fullscreen"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some(fs),
                        compilation_options: Default::default(),
                        targets: &targets,
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            })
        };
        // The lamps' light apart, where the device needs it so.
        let lamps_pipelines = split_lamps.then(|| {
            [
                ("lamp light", true, false),
                ("dry lamp light", false, false),
                ("room lamp light", false, true),
            ]
            .map(|(label, rains, indoors)| {
                fullscreen(
                    label,
                    source::lamps(rains, indoors),
                    "fs_lamps",
                    &[&lighting_layout, &materials.layout, &light_layout],
                    vec![Some(LAMPS.into()); 3],
                )
            })
        });
        let lit = |rains: bool| match (split_lamps, rains) {
            (true, _) => source::split(rains),
            (false, true) => source::lighting(),
            (false, false) => source::lighting_dry(),
        };
        // The lit picture, and the reactive mask it begins: the drops' rings on wet ground.
        let [lighting_pipeline, lighting_dry_pipeline] =
            [("lighting", true), ("dry lighting", false)].map(|(label, rains)| {
                fullscreen(
                    label,
                    lit(rains),
                    "fs_lighting",
                    &[&lighting_layout, &materials.layout, &light_layout],
                    vec![
                        Some(HDR.into()),
                        Some(wgpu::ColorTargetState {
                            format: wgpu::TextureFormat::R8Unorm,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        }),
                    ],
                )
            });
        // What the mirrors mirror, laid over the lit picture (its alpha, the puddles', kept), and
        // kept for the next frame.
        let mirrors_pipeline = fullscreen(
            "mirrors",
            lit(true),
            "fs_mirrors",
            &[&lighting_layout, &materials.layout, &light_layout],
            vec![
                Some(wgpu::ColorTargetState {
                    format: HDR,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Zero,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                }),
                Some(wgpu::ColorTargetState {
                    format: MIRROR_HISTORY,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                }),
            ],
        );
        let tonemap_pipeline = fullscreen(
            "tonemap",
            source::tonemap(),
            "fs_tonemap",
            &[&tonemap_layout],
            vec![Some(crate::temporal::LDR.into())],
        );
        let oit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("oit"),
            entries: &[
                texture(0, unfilterable),
                texture(1, unfilterable),
                texture(2, unfilterable),
            ],
        });
        let oit_module = gpu.shader("oit", &source::oit());
        let oit_pipeline = job!(
            jobs,
            [gpu, frame_layout, oit_module, oit_layout, device],
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("oit"),
                layout: Some(
                    &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("oit"),
                        bind_group_layouts: &[Some(&frame_layout), Some(&oit_layout)],
                        immediate_size: 0,
                    }),
                ),
                vertex: wgpu::VertexState {
                    module: &oit_module,
                    entry_point: Some("vs_fullscreen"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &oit_module,
                    entry_point: Some("fs_oit"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        );
        let sky_motion_pipeline = job!(
            jobs,
            [gpu, device, frame_layout, gbuffer_targets, gbuffer_module],
            {
                let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("sky motion"),
                    bind_group_layouts: &[Some(&frame_layout)],
                    immediate_size: 0,
                });
                // Only the motion target, by place: the normals share its format.
                let mut targets = gbuffer_targets.clone();
                for (i, t) in targets.iter_mut().enumerate() {
                    if let Some(t) = t.as_mut().filter(|_| i != T_MOTION) {
                        t.write_mask = wgpu::ColorWrites::empty();
                    }
                }
                gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                    label: Some("sky motion"),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &gbuffer_module,
                        entry_point: Some("vs_sky_motion"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: Default::default(),
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: DEPTH,
                        depth_write_enabled: Some(false),
                        depth_compare: Some(wgpu::CompareFunction::Equal),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &gbuffer_module,
                        entry_point: Some("fs_sky_motion"),
                        compilation_options: Default::default(),
                        targets: &targets,
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            }
        );
        let cover_pipelines = cover_pipelines.wait();
        let cover_module = gpu.shader("cover draws", &source::cover_draw());
        let cover_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cover draws"),
            bind_group_layouts: &[
                Some(&frame_layout),
                Some(&scene_layout),
                Some(&materials.layout),
                Some(&cover_pipelines.draw_layout),
            ],
            immediate_size: 0,
        });
        // The cover leaves the objects target alone, so a corpse or an item in the grass is picked
        // through it, as retail's ray never tests scenery.
        let mut cover_targets = gbuffer_targets.clone();
        if let Some(Some(objects)) = cover_targets.last_mut() {
            objects.write_mask = wgpu::ColorWrites::empty();
        }
        // The cover's plants from the pool's vertices; the grass under it from nothing.
        let cover_pipeline = |label: &'static str,
                              vs: &'static str,
                              fs: &'static str,
                              buffers: Vec<Option<wgpu::VertexBufferLayout<'static>>>,
                              shader: ObjectShader| {
            job!(
                jobs,
                [gpu, cover_layout, cover_module, cover_targets],
                gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&cover_layout),
                    vertex: wgpu::VertexState {
                        module: &cover_module,
                        entry_point: Some(vs),
                        compilation_options: Default::default(),
                        buffers: &buffers,
                    },
                    primitive: wgpu::PrimitiveState {
                        front_face: wgpu::FrontFace::Ccw,
                        cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: DEPTH,
                        depth_write_enabled: Some(true),
                        depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &cover_module,
                        entry_point: Some(fs),
                        compilation_options: wgpu::PipelineCompilationOptions {
                            constants: &shader.cover_constants(),
                            ..Default::default()
                        },
                        targets: &cover_targets,
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            )
        };
        let cover_draw_pipelines = ObjectShader::ALL.map(|s| {
            let vertices = vec![Some(vertex_layout.clone())];
            cover_pipeline("cover draws", "vs_cover", "fs_cover", vertices, s)
        });
        let grown = |label, vs, fs| cover_pipeline(label, vs, fs, Vec::new(), ObjectShader::Whole);
        let blade_draw_pipeline = grown("cover grass", "vs_blade", "fs_blade");
        let flower_draw_pipeline = grown("cover flowers", "vs_flower", "fs_flower");
        let stone_draw_pipeline = grown("cover stones", "vs_stone", "fs_stone");
        let filtered_frag = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: S::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let sampler_frag = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: S::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let water_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("water"),
            entries: &[
                filtered_frag(0),
                sampler_frag(1),
                texture(2, unfilterable),
                texture(3, wgpu::TextureSampleType::Depth),
                filtered_frag(4),
                sampler_frag(5),
                storage(6, true, S::VERTEX_FRAGMENT),
                texture(7, wgpu::TextureSampleType::Uint),
                wgpu::BindGroupLayoutEntry {
                    binding: 8,
                    visibility: S::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                storage(9, true, S::VERTEX),
                texture(10, wgpu::TextureSampleType::Depth),
                storage(11, true, S::VERTEX_FRAGMENT),
            ],
        });
        let water_module = gpu.shader("water", &source::water());
        let water_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("water"),
                bind_group_layouts: &[
                    Some(&frame_layout),
                    Some(&water_layout),
                    Some(&materials.layout),
                    Some(&light_layout),
                ],
                immediate_size: 0,
            });
        // The water's colour and reactive mask; the far water's colour alone.
        let water_targets = |all: bool| {
            [
                Some(HDR.into()),
                Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::R8Unorm,
                    blend: None,
                    write_mask: if all {
                        wgpu::ColorWrites::ALL
                    } else {
                        wgpu::ColorWrites::empty()
                    },
                }),
            ]
        };
        // The patches into the water's own depth (tested by hand against the world's, the bed
        // let through) and their motion.
        let water_depth_pipeline = job!(
            jobs,
            [gpu, water_pipeline_layout, water_module],
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("water depth"),
                layout: Some(&water_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &water_module,
                    entry_point: Some("vs_water"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &water_module,
                    entry_point: Some("fs_water_depth"),
                    compilation_options: Default::default(),
                    targets: &[Some(MOTION.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        );
        // The water shaded from that depth, once a pixel however fine its triangles.
        let water_pipeline = job!(
            jobs,
            [gpu, water_pipeline_layout, water_module],
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("water"),
                layout: Some(&water_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &water_module,
                    entry_point: Some("vs_fullscreen"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &water_module,
                    entry_point: Some("fs_water"),
                    compilation_options: Default::default(),
                    targets: &water_targets(true),
                }),
                multiview_mask: None,
                cache: None,
            })
        );
        // The water's depth laid into the world's.
        let water_merge_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("water merge"),
                entries: &[texture(0, wgpu::TextureSampleType::Depth)],
            });
        let merge_module = gpu.shader("water merge", &source::water_merge());
        let water_merge_pipeline = job!(
            jobs,
            [gpu, merge_module, water_merge_layout, device],
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("water merge"),
                layout: Some(
                    &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("water merge"),
                        bind_group_layouts: &[Some(&water_merge_layout)],
                        immediate_size: 0,
                    }),
                ),
                vertex: wgpu::VertexState {
                    module: &merge_module,
                    entry_point: Some("vs_fullscreen"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &merge_module,
                    entry_point: Some("fs_water_merge"),
                    compilation_options: Default::default(),
                    targets: &[],
                }),
                multiview_mask: None,
                cache: None,
            })
        );
        // The far rings' water, shaded over the lit far ground as the near water is.
        let far_water_pipeline = job!(
            jobs,
            [
                gpu,
                water_module,
                water_layout,
                frame_layout,
                light_layout,
                device,
                materials_layout
            ],
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("far water"),
                layout: Some(
                    &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("far water"),
                        bind_group_layouts: &[
                            Some(&frame_layout),
                            Some(&water_layout),
                            Some(&materials_layout),
                            Some(&light_layout),
                        ],
                        immediate_size: 0,
                    }),
                ),
                vertex: wgpu::VertexState {
                    module: &water_module,
                    entry_point: Some("vs_fullscreen"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &water_module,
                    entry_point: Some("fs_far_water"),
                    compilation_options: Default::default(),
                    targets: &water_targets(false),
                }),
                multiview_mask: None,
                cache: None,
            })
        );
        // The rain's puddles: their mirror laid over the lit ground, as far as each mirrors.
        let puddle_pipeline = job!(
            jobs,
            [
                gpu,
                water_module,
                water_layout,
                frame_layout,
                light_layout,
                device,
                materials_layout
            ],
            gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
                label: Some("puddles"),
                layout: Some(
                    &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("puddles"),
                        bind_group_layouts: &[
                            Some(&frame_layout),
                            Some(&water_layout),
                            Some(&materials_layout),
                            Some(&light_layout),
                        ],
                        immediate_size: 0,
                    }),
                ),
                vertex: wgpu::VertexState {
                    module: &water_module,
                    entry_point: Some("vs_fullscreen"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &water_module,
                    entry_point: Some("fs_puddles"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::SrcAlpha,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent::OVER,
                        }),
                        write_mask: wgpu::ColorWrites::COLOR,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        );
        // Everything made on the pool, waited for: the frame's group, which reads the exposure's
        // and the air's resources, last.
        let (post, atmosphere) = (post.wait(), atmosphere.wait());
        let frame_group = frame_group(
            gpu,
            &frame_layout,
            &frame_buffer,
            &post,
            &atmosphere,
            &land_texture,
            &shore_texture,
            (&no_far.0, &no_far.1),
        );
        let pipelines: Vec<(PipelineKind, wgpu::RenderPipeline)> =
            pipelines.into_iter().map(|(k, p)| (k, p.wait())).collect();
        let object_pipelines =
            object_pipelines.map(|p| p.into_iter().map(crate::jobs::Pending::wait).collect());
        let shadow_pipelines = shadow_pipelines.map(crate::jobs::Pending::wait);
        let shadow_wipe_pipeline = shadow_wipe_pipeline.wait();
        let oit_pipelines = oit_pipelines.map(crate::jobs::Pending::wait);
        let faded_depth_pipelines = faded_depth_pipelines.map(crate::jobs::Pending::wait);
        let faded_pipelines = faded_pipelines.map(crate::jobs::Pending::wait);
        let particle_pipelines = particle_pipelines.map(crate::jobs::Pending::wait);
        let particle_oit_pipelines = particle_oit_pipelines.map(crate::jobs::Pending::wait);
        let web_pipelines = web_pipelines.map(crate::jobs::Pending::wait);
        let flame_pipelines = flame_pipelines.map(crate::jobs::Pending::wait);
        let fire_card_pipelines = fire_card_pipelines.map(crate::jobs::Pending::wait);
        let fall_pipelines = fall_pipelines.map(crate::jobs::Pending::wait);
        let bolt_pipelines = bolt_pipelines.map(crate::jobs::Pending::wait);
        let surge_pipelines = surge_pipelines.map(crate::jobs::Pending::wait);
        let (probe_pipeline, mirror_pipeline) = probe_pipeline
            .map(|(p, l, (f, m), ml)| ((p.wait(), l), (f.wait(), m.wait(), ml)))
            .unzip();
        // The mirrors' pixels to trace, and the trace's dispatch ([`MIRROR_ARGS_RESET`]).
        let mirror_list = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mirror pixels"),
            size: if full { MIRROR_PIXELS * 4 } else { 4 },
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let mirror_args = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mirror dispatch"),
            size: 16,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::INDIRECT
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        // The dispatch as found, read by the trace, which cannot write what it is dispatched by.
        let mirror_found = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mirror pixels found"),
            size: 16,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ray_pipeline = ray_pipeline.map(|(p, l)| (p.wait(), l));
        let (clouds, cloud_dome) = clouds.wait();
        Ok(Self {
            output_format,
            clock: 0.0,
            calibration: Calibration::Physical,
            exposure: Exposure::default(),
            ambience: None,
            rooms: None,
            mist_floor: 0.0,
            bloom: crate::post::BLOOM_STRENGTH,
            frame_seconds: None,
            clouds_over_frames: false,
            last_frame: None,
            last_clock: None,
            last_time: None,
            time_cut: 0,
            last_rooms: None,
            post,
            atmosphere,
            shadows: true,
            shadow_distance: crate::shadows::SHADOW_DISTANCE,
            cascades: None,
            shadow_atlas,
            shadow_turns: crate::shadows::Turns::default(),
            shadow_wipe_pipeline,
            shadow_params,
            shadow_cull_groups,
            shadow_pipelines,
            shadow_cmp,
            shelter: None,
            shelter_kept: None,
            shelter_pipeline: shelter_pipeline.wait(),
            light_layout,
            rays: crate::rt::RayScene::default(),
            lamp_rays: true,
            ray_pipeline,
            ray_slots,
            ambient_occlusion: true,
            bounce: true,
            mirror_rays: true,
            wet_ground_pipeline: wet_ground_pipeline.wait(),
            wet_ground_layout,
            gtao_pipeline: gtao_pipeline.wait(),
            gtao_layout,
            ao_gather_pipeline: ao_gather_pipeline.wait(),
            ao_gather_layout,
            ao_blur_pipeline: ao_blur_pipeline.wait(),
            ao_blur_layout,
            ao_params,
            ao_frames: 0,
            mirror_turn: 0,
            last_frame_ok: false,
            clouds,
            cloud_dome,
            probe_buffer,
            probe_grid,
            probe_lamps,
            probe_pipeline,
            mirror_pipeline,
            mirror_list,
            mirror_args,
            mirror_found,
            probe_frames: 0,
            lamps: true,
            lamps_lit: 0,
            lamps_drawn: Vec::new(),
            cluster_tiles: (0, 0),
            lamp_buffer,
            flame_buffer,
            flames_drawn: 0,
            fire_cards_from: 0,
            fall_buffer,
            fall_room,
            falls_drawn: 0,
            jet_buffer,
            jets_drawn: 0,
            cluster_counts,
            cluster_lamps,
            cluster_layout,
            cluster_capacity,
            cluster_pipeline: cluster_pipeline.wait(),
            cluster_group,
            tone: ToneCurve::Neutral,
            land_texture,
            land: [0.0; 4],
            shore_texture,
            shore_of: None,
            far_water: no_far.clone(),
            no_far,
            far_bound: 0,
            terrain_material: u32::MAX,
            air: air.wait(),
            weather: weather.wait(),
            deck_overcast: 0.0,
            trails: trails.wait(),
            lamp_reach: crate::lamps::LAMP_DISTANCE,
            flicker: true,
            foliage_wind: 1.0,
            webs: crate::webs::Stir::new(device),
            headroom: 1.0,
            water: water.wait(),
            backdrop: None,
            water_on: true,
            fountains_on: true,
            magma_on: true,
            effects: crate::effects::Method::default(),
            cover: None,
            land_footprints: None,
            cover_on: true,
            cover_reach: 1.0,
            cover_height: 1.0,
            surfaces: Surfaces::ALL,
            cover_pipelines,
            cover_draw_pipelines: cover_draw_pipelines
                .into_iter()
                .map(crate::jobs::Pending::wait)
                .collect(),
            blade_draw_pipeline: blade_draw_pipeline.wait(),
            flower_draw_pipeline: flower_draw_pipeline.wait(),
            stone_draw_pipeline: stone_draw_pipeline.wait(),
            sky_motion_pipeline: sky_motion_pipeline.wait(),
            world_origin: glam::Vec2::ZERO,
            water_layout,
            water_depth_pipeline: water_depth_pipeline.wait(),
            water_pipeline: water_pipeline.wait(),
            water_merge_layout,
            water_merge_pipeline: water_merge_pipeline.wait(),
            far_water_pipeline: far_water_pipeline.wait(),
            puddle_pipeline: puddle_pipeline.wait(),
            cut_ground: true,
            graph,
            frame_layout,
            frame_buffer,
            frame_group,
            scene_group,
            cull_pipeline: cull_pipeline.wait(),
            cull_group,
            cull_hiz_layout,
            depth_pipeline: depth_pipeline.wait(),
            hiz_first_pipeline: hiz_first_pipeline.wait(),
            hiz_down_pipeline: hiz_down_pipeline.wait(),
            hiz_first_layout,
            hiz_down_layout,
            hiz: true,
            lod_bias: 1.0,
            lod_pixels: LOD_PIXELS,
            caster_cull: true,
            skip_empty: true,
            caster_marks: Vec::new(),
            particles_lit_once: true,
            card_edge: 0.0,
            sorted_draws: 0,
            selected_drawn: false,
            cull_params,
            stats,
            pipelines,
            object_pipelines,
            only_object_shader: None,
            #[cfg(target_os = "android")]
            ground_bake: None,
            #[cfg(target_os = "android")]
            ground_bake_pipeline,
            passes_apart: false,
            scale_held: false,
            bulk_draws: crate::bulk::wanted(
                gpu.adapter.get_info().backend,
                crate::diagnose::get().no_bulk,
                crate::gpu_reset::lately(),
            ) && gpu.bulk_right(),
            object_draws: (0, 0),
            lighting_layout,
            lighting_pipeline: lighting_pipeline.wait(),
            lamps_pipelines: lamps_pipelines.map(|p| p.map(|p| p.wait())),
            lighting_dry_pipeline: lighting_dry_pipeline.wait(),
            mirrors_pipeline: mirrors_pipeline.wait(),
            tonemap_layout,
            tonemap_pipeline: tonemap_pipeline.wait(),
            targets: None,
            prev_view_proj: None,
            prev_jitter: glam::Vec2::ZERO,
            cloud_history: 0,
            timed_seen: 0,
            temporal,
            anti_aliasing: true,
            upscaler: crate::temporal::Upscaler::MetalFx,
            render_scale: 1.0,
            dynamic: None,
            ui: None,
            internal: (0, 0),
            output_size: (0, 0),
            selection: Selection::default(),
            waypoint: None,
            beacon: None,
            tele: None,
            range: None,
            nav: NavMarks::default(),
            land_shade: LandShade::default(),
            bed: None,
            cliff_rock: None,
            weathering: [(0, 0.0, 1.0, 0); 4],
            wear_slots: None,
            oit: false,
            pick_from: 0,
            translucent_object_pipeline: translucent_object_pipeline.wait(),
            particles_drawn: 0,
            particle_draws: 0,
            particle_buffer,
            card_indices,
            particle_pipelines,
            particle_oit_pipelines,
            web_pipelines,
            flame_pipelines,
            fire_card_pipelines,
            fall_pipelines,
            bolt_pipelines,
            surge_pipelines,
            ice_pipeline: ice_pipeline.wait(),
            see_through_pipeline: see_through_pipeline.wait(),
            pool_pipeline: pool_pipeline.wait(),
            jet_pipeline: jet_pipeline.wait(),
            blob_pipeline: blob_pipeline.wait(),
            haze_pipeline: haze_pipeline.wait(),
            puff_pipeline: puff_pipeline.wait(),
            puff_half_alone: puff_half_alone
                .into_iter()
                .map(|p| p.map(|p| p.wait()))
                .collect(),
            vapour_pipelines: vapour_pipelines.into_iter().map(|p| p.wait()).collect(),
            lobes_pipeline: lobes_pipeline.map(|p| p.wait()),
            vapour_noise,
            puff_cards: puff_cards.map(|p| p.wait()),
            puff_sorted_alone: puff_sorted_alone.into_iter().map(|p| p.wait()).collect(),
            acid_cards: acid_cards.wait(),
            fog_pipelines: fog_pipelines
                .into_iter()
                .map(|p| p.map(|p| p.wait()))
                .collect(),
            puff_light: puff_light.into_iter().map(|(k, p)| (k, p.wait())).collect(),
            dust_grains: dust_grains.map(|p| p.wait()),
            oit_pipelines,
            faded_depth_pipelines,
            faded_pipelines,
            oit_layout,
            oit_pipeline: oit_pipeline.wait(),
            pick_pending: None,
            pick_view: None,
            pick_layout,
            pick_pipeline: pick_pipeline.wait(),
        })
    }

    /// Puts the land field on the GPU: the frame's group takes it, and the water its surface.
    /// Takes `cover`, which keeps off the buildings of the land field last given, however late
    /// it comes (a stream's first land can come before its cover, as after a pack is switched).
    pub fn set_cover(&mut self, gpu: &Gpu, mut cover: crate::cover::Cover) {
        if let Some(field) = self.land_footprints.as_ref() {
            cover.set_footprints(gpu, field);
        }
        self.cover = Some(cover);
    }

    pub fn set_land(&mut self, gpu: &Gpu, field: &crate::land::LandField) {
        let (w, h) = (
            u32::try_from(field.side.0).unwrap_or(1),
            u32::try_from(field.side.1).unwrap_or(1),
        );
        self.land_texture = land_texture(gpu, w, h, &field.texels());
        let same = match (&field.shore, &self.shore_of) {
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.shore_of.clone_from(&field.shore);
            self.shore_texture = match field.shore.as_deref() {
                Some(s) => shore_texture(
                    gpu,
                    u32::try_from(s.side.0).unwrap_or(1),
                    u32::try_from(s.side.1).unwrap_or(1),
                    &s.texels(),
                ),
                None => shore_texture(gpu, 1, 1, &[0u8; 8]),
            };
        }
        #[allow(clippy::cast_precision_loss)]
        {
            self.land = [field.origin.x, field.origin.y, w as f32, h as f32];
        }
        self.frame_group = frame_group(
            gpu,
            &self.frame_layout,
            &self.frame_buffer,
            &self.post,
            &self.atmosphere,
            &self.land_texture,
            &self.shore_texture,
            (&self.far_water.0, &self.far_water.1),
        );
        self.water.set_field(field);
        if let Some(c) = self.cover.as_mut() {
            c.set_footprints(gpu, field);
        }
        self.land_footprints = Some(field.clone());
    }

    /// Binds `far`'s water to the frame's group, when it is not the far terrain bound already.
    fn bind_far(&mut self, gpu: &Gpu, far: Option<&crate::far::FarTerrain>) {
        let id = far.map_or(0, |f| f.id);
        if id == self.far_bound {
            return;
        }
        self.far_bound = id;
        self.far_water = far.map_or_else(
            || self.no_far.clone(),
            |f| {
                let (v, b) = f.water_bindings();
                (v.clone(), b.clone())
            },
        );
        self.frame_group = frame_group(
            gpu,
            &self.frame_layout,
            &self.frame_buffer,
            &self.post,
            &self.atmosphere,
            &self.land_texture,
            &self.shore_texture,
            (&self.far_water.0, &self.far_water.1),
        );
    }

    /// The cluster buffers grown to hold a `width` by `height` target's tiles, before the light
    /// groups that read them are made.
    fn fit_clusters(&mut self, gpu: &Gpu, width: u32, height: u32) {
        let (x, y) = cluster_tiles_for(width, height);
        let tiles = x * y;
        if tiles <= self.cluster_capacity {
            return;
        }
        let (counts, lamps) = cluster_buffers(&gpu.device, tiles);
        self.cluster_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("clusters"),
            layout: &self.cluster_layout,
            entries: &[
                entire(0, &self.lamp_buffer),
                entire(1, &counts),
                entire(2, &lamps),
            ],
        });
        self.cluster_counts = counts;
        self.cluster_lamps = lamps;
        self.cluster_capacity = tiles;
    }

    /// Grows the falls' buffer to hold `room` pieces, and has the frame's bindings made anew.
    fn fit_falls(&mut self, gpu: &Gpu, room: usize) {
        if room <= self.fall_room {
            return;
        }
        self.fall_buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame falls"),
            size: crate::falls::FALL_SIZE * room as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.fall_room = room;
        self.targets = None;
    }

    fn targets(&mut self, gpu: &Gpu, width: u32, height: u32) -> &Targets {
        let stale = self
            .targets
            .as_ref()
            .is_none_or(|t| t.width != width || t.height != height);
        if stale {
            self.last_frame_ok = false;
            self.fit_clusters(gpu, width, height);
            let make = |label, format| {
                gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
            };
            let textures = vec![
                make("albedo", ALBEDO),
                make("normal", NORMAL),
                make("surface", MATERIAL),
                make("motion", MOTION),
                make("ids", IDS),
                make("depth", DEPTH),
                make("hdr", HDR),
                make("objects", IDS),
            ];
            let views: [wgpu::TextureView; 8] =
                std::array::from_fn(|i| textures[i].create_view(&Default::default()));
            let clouds_size = (
                (width * 2).div_ceil(3).max(1),
                (height * 2).div_ceil(3).max(1),
            );
            let cloud_picture = |label| {
                gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: clouds_size.0,
                        height: clouds_size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: crate::clouds::FORMAT,
                    usage: wgpu::TextureUsages::STORAGE_BINDING
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
            };
            let clouds = cloud_picture("clouds");
            let clouds_marched = cloud_picture("clouds marched");
            let clouds_history = cloud_picture("clouds history");
            let clouds_view = clouds.create_view(&Default::default());
            let marched_view = clouds_marched.create_view(&Default::default());
            let history_view = clouds_history.create_view(&Default::default());
            let clouds_group = self.clouds.group(gpu, &views[T_DEPTH], &marched_view);
            let clouds_resolve_group =
                self.clouds
                    .resolve_group(gpu, &marched_view, &history_view, &clouds_view);
            let clouds_keep_group =
                self.clouds
                    .resolve_group(gpu, &clouds_view, &clouds_view, &history_view);
            self.cloud_history = 0;
            let mirror_textures =
                [0, 1].map(|_| plain_target(gpu, "mirror history", MIRROR_HISTORY, width, height));
            let mirror_history = mirror_textures
                .each_ref()
                .map(|t| t.create_view(&Default::default()));
            let half = |label, format| {
                gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: width.div_ceil(2).max(1),
                        height: height.div_ceil(2).max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::STORAGE_BINDING
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
            };
            let wet_ground = half("wet ground", wgpu::TextureFormat::Rgba8Unorm);
            let wet_ground_view = wet_ground.create_view(&Default::default());
            let wet_ground_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("wet ground"),
                layout: &self.wet_ground_layout,
                entries: &[
                    view(0, &views[T_DEPTH]),
                    view(1, &views[T_NORMAL]),
                    view(2, &views[T_SURFACE]),
                    view(3, self.weather.shelter_map().1),
                    view(4, self.weather.roofs()),
                    view(5, &wet_ground_view),
                ],
            });
            let lighting_group = |before: usize, lamps: Option<&[wgpu::TextureView; 3]>| {
                let mut entries = vec![
                    view(0, &views[T_ALBEDO]),
                    view(1, &views[T_NORMAL]),
                    view(2, &views[T_SURFACE]),
                    view(3, &views[T_DEPTH]),
                    view(4, &clouds_view),
                    view(5, &self.clouds.shadow),
                    view(6, &views[T_IDS]),
                    view(7, &mirror_history[before]),
                    view(8, &wet_ground_view),
                ];
                if let Some([diffuse, specular, glow]) = lamps {
                    entries.extend([view(9, diffuse), view(10, specular), view(11, glow)]);
                }
                gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("lighting"),
                    layout: &self.lighting_layout,
                    entries: &entries,
                })
            };
            let lamps = self.lamps_pipelines.is_some().then(|| {
                let target = |w, h| {
                    ["lamp diffuse", "lamp specular", "lamp glow"].map(|label| {
                        plain_target(gpu, label, LAMPS, w, h).create_view(&Default::default())
                    })
                };
                let nothing = lighting_group(0, Some(&target(1, 1)));
                (target(width, height), nothing)
            });
            let lighting_groups =
                [1, 0].map(|before| lighting_group(before, lamps.as_ref().map(|(views, _)| views)));
            let added = plain_target(gpu, "added light", ADDED, width, height);
            let added_view = added.create_view(&Default::default());
            self.post.resize(
                gpu,
                &views[T_HDR],
                &views[T_DEPTH],
                &views[T_SURFACE],
                &added_view,
                (width, height),
            );
            let bloom = self
                .post
                .bloom_view()
                .unwrap_or_else(|| unreachable!("made by resize"));
            let tonemap_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("tonemap"),
                layout: &self.tonemap_layout,
                entries: &[
                    view(0, &views[T_HDR]),
                    view(1, bloom),
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.post.sampler),
                    },
                    entire(3, &self.post.state),
                    view(4, &views[T_DEPTH]),
                    view(5, &views[T_OBJECTS]),
                    view(6, &views[T_SURFACE]),
                    view(7, &views[T_IDS]),
                ],
            });
            let hiz_size = (width.div_ceil(2).max(1), height.div_ceil(2).max(1));
            let hiz_levels = 32 - hiz_size.0.max(hiz_size.1).leading_zeros();
            let hiz = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("depth pyramid"),
                size: wgpu::Extent3d {
                    width: hiz_size.0,
                    height: hiz_size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: hiz_levels,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R32Float,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let level = |k| {
                hiz.create_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: k,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            };
            let levels: Vec<wgpu::TextureView> = (0..hiz_levels).map(level).collect();
            let mut hiz_groups = vec![gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("pyramid level 0"),
                layout: &self.hiz_first_layout,
                entries: &[view(0, &views[T_DEPTH]), view(1, &levels[0])],
            })];
            for k in 1..levels.len() {
                hiz_groups.push(gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("pyramid level"),
                    layout: &self.hiz_down_layout,
                    entries: &[view(0, &levels[k - 1]), view(1, &levels[k])],
                }));
            }
            let whole = hiz.create_view(&Default::default());
            let cull_hiz_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("cull pyramid"),
                layout: &self.cull_hiz_layout,
                entries: &[view(0, &whole)],
            });
            let lamp_shadow = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("lamp shadows"),
                size: wgpu::Extent3d {
                    width: width.div_ceil(2).max(1),
                    height: (height * 2).div_ceil(3).max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let lamp_shadow_view = lamp_shadow.create_view(&Default::default());
            let mirror_rays = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("mirror rays"),
                size: wgpu::Extent3d {
                    width: width.max(1),
                    height: height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let mirror_rays_view = mirror_rays.create_view(&Default::default());
            let ao = half("ambient occlusion", wgpu::TextureFormat::Rgba8Unorm);
            let ao_raw = half("ambient occlusion search", wgpu::TextureFormat::Rgba16Float);
            let ao_gathered = [
                half(
                    "ambient occlusion gathered",
                    wgpu::TextureFormat::Rgba16Float,
                ),
                half(
                    "ambient occlusion gathered",
                    wgpu::TextureFormat::Rgba16Float,
                ),
            ];
            let ao_view = ao.create_view(&Default::default());
            let ao_raw_view = ao_raw.create_view(&Default::default());
            let gathered_views = ao_gathered
                .each_ref()
                .map(|t| t.create_view(&Default::default()));
            let gtao_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("gtao"),
                layout: &self.gtao_layout,
                entries: &[
                    view(0, &views[T_DEPTH]),
                    view(1, &ao_raw_view),
                    entire(2, &self.ao_params),
                ],
            });
            let ao_gather_groups = [0, 1].map(|k| {
                gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("ao gather"),
                    layout: &self.ao_gather_layout,
                    entries: &[
                        view(0, &ao_raw_view),
                        view(1, &gathered_views[1 - k]),
                        view(2, &views[T_MOTION]),
                        view(3, &views[T_DEPTH]),
                        view(4, &gathered_views[k]),
                        entire(5, &self.ao_params),
                    ],
                })
            });
            let ao_blur_groups = [0, 1].map(|k| {
                gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("ao blur"),
                    layout: &self.ao_blur_layout,
                    entries: &[view(0, &gathered_views[k]), view(1, &ao_view)],
                })
            });
            self.ao_frames = 0;
            let scene = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("scene before the water"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let scene_view = scene.create_view(&Default::default());
            // The water's own depth, then the depth behind the ice.
            let depth_behind = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("depth behind the ice"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_DST
                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let behind_view = depth_behind.create_view(&Default::default());
            let water_merge_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("water merge"),
                layout: &self.water_merge_layout,
                entries: &[view(0, &behind_view)],
            });
            // The summed vapour's small picture, or the big bodies' quarters where it is marched, at
            // frames large enough to march them at half size.
            let marched = crate::diagnose::get().marched;
            let (vw, vh) = if !marched {
                crate::vapour::size(width, height)
            } else if width * height >= crate::puffs::HALF_PIXELS {
                crate::puffs::half_size(width, height)
            } else {
                (2, 2)
            };
            let vapour = plain_target(gpu, "vapor at half size", HDR, vw, vh);
            let vapour_bytes = crate::memory::texture_bytes(&vapour);
            let vapour_view = vapour.create_view(&Default::default());
            let vapour_none = plain_target(gpu, "no vapor", HDR, 1, 1);
            let vapour_none_view = vapour_none.create_view(&Default::default());
            #[allow(clippy::cast_possible_truncation)] // a few thousand
            let (bw, bh) = if marched {
                (1, 1)
            } else {
                (crate::vapour::BALLS as u32, crate::vapour::ROWS)
            };
            let ball_light = plain_target(gpu, "vapor balls' light", HDR, bw, bh);
            let ball_light_view = ball_light.create_view(&Default::default());
            let noise_view = self.vapour_noise.create_view(&Default::default());
            // The ice's lights read the depth behind it, as it writes its own; the vapour marched
            // at half size, the frame's depth with no picture of itself.
            let light_groups = [
                (&views[T_DEPTH], &vapour_view, &ball_light_view),
                (&behind_view, &vapour_view, &ball_light_view),
                (&views[T_DEPTH], &vapour_none_view, &ball_light_view),
                (&views[T_DEPTH], &vapour_none_view, &vapour_none_view),
            ]
            .map(|(depth, vapour, balls)| {
                gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("light"),
                    layout: &self.light_layout,
                    entries: &[
                        view(0, &self.shadow_atlas.create_view(&Default::default())),
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&self.shadow_cmp),
                        },
                        entire(2, &self.lamp_buffer),
                        entire(3, &self.cluster_counts),
                        entire(4, &self.cluster_lamps),
                        view(5, &lamp_shadow_view),
                        view(6, &ao_view),
                        entire(7, &self.probe_buffer),
                        entire(8, &self.probe_grid),
                        view(9, depth),
                        view(10, self.weather.shelter_map().1),
                        entire(11, self.webs.buffer()),
                        entire(12, &self.flame_buffer),
                        view(13, &scene_view),
                        view(14, self.trails.view()),
                        entire(15, &self.fall_buffer),
                        entire(16, &self.jet_buffer),
                        view(17, &self.water.sim_views[0]),
                        view(18, &self.water.sim_views[1]),
                        view(19, vapour),
                        view(20, &mirror_rays_view),
                        view(21, balls),
                        view(22, &noise_view),
                        view(23, self.weather.roofs()),
                    ],
                })
            });
            let [light_group, ice_group, vapour_light_group, ball_light_group] = light_groups;
            let oit_targets = [
                plain_target(gpu, "oit sum", OIT_ACCUM, width, height),
                plain_target(gpu, "oit revealage", OIT_REVEAL, width, height),
                plain_target(gpu, "oit additive", HDR, width, height),
            ];
            let oit_views = oit_targets
                .each_ref()
                .map(|t| t.create_view(&Default::default()));
            let oit_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("oit"),
                layout: &self.oit_layout,
                entries: &[
                    view(0, &oit_views[0]),
                    view(1, &oit_views[1]),
                    view(2, &oit_views[2]),
                ],
            });
            let clamp = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("water clamp"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            });
            let repeat = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("water repeat"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            });
            // The depth pass's groups hold a stand-in for the water's depth it draws into.
            let no_depth = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("no water depth"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let no_depth_view = no_depth.create_view(&Default::default());
            let water_group = |k: usize, water_depth: &wgpu::TextureView| {
                gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("water"),
                    layout: &self.water_layout,
                    entries: &[
                        view(0, &scene_view),
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&clamp),
                        },
                        view(2, &views[T_SURFACE]),
                        view(3, &views[T_DEPTH]),
                        view(4, &self.water.sim_views[k]),
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::Sampler(&repeat),
                        },
                        entire(6, &self.water.looks),
                        view(7, &views[T_IDS]),
                        entire(8, &self.water.waves),
                        entire(9, &self.water.nodes),
                        view(10, water_depth),
                        entire(11, &self.water.shore_gain),
                    ],
                })
            };
            let water_groups = [0, 1].map(|k| water_group(k, &behind_view));
            let water_depth_groups = [0, 1].map(|k| water_group(k, &no_depth_view));
            let plain = |label, format, usage| {
                gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
            };
            let ldr = plain(
                "tone mapped",
                crate::temporal::LDR,
                wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
            );
            let prev_ids = plain(
                "last frame's materials",
                IDS,
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            );
            let reactive = plain(
                "reactive mask",
                wgpu::TextureFormat::R8Unorm,
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            );
            let mut textures = textures;
            textures.push(hiz);
            textures.push(lamp_shadow);
            textures.push(mirror_rays);
            textures.extend(mirror_textures);
            textures.push(ao);
            textures.push(wet_ground);
            textures.push(ao_raw);
            textures.extend(ao_gathered);
            textures.push(clouds);
            textures.push(clouds_marched);
            textures.push(clouds_history);
            textures.push(vapour);
            textures.push(vapour_none);
            textures.push(ball_light);
            textures.push(added);
            let bytes = textures
                .iter()
                .chain(&oit_targets)
                .chain([&scene, &depth_behind, &no_depth, &ldr, &prev_ids, &reactive])
                .map(crate::memory::texture_bytes)
                .sum();
            self.targets = Some(Targets {
                width,
                height,
                views,
                lighting_groups,
                lamps,
                mirror_history,
                tonemap_group,
                hiz_size,
                hiz_levels,
                hiz_groups,
                cull_hiz_group,
                light_group,
                lamp_shadow: lamp_shadow_view,
                mirror_rays: mirror_rays_view,
                gtao_group,
                wet_ground_group,
                ao_gather_groups,
                ao_blur_groups,
                clouds_group,
                clouds_resolve_group,
                clouds_keep_group,
                clouds_size,
                scene,
                water_groups,
                water_depth_groups,
                depth_behind,
                behind_view,
                water_merge_group,
                ice_group,
                vapour_view,
                vapour_light_group,
                ball_light_view,
                ball_light_group,
                oit_views,
                oit_group,
                ldr,
                prev_ids,
                reactive_view: reactive.create_view(&Default::default()),
                reactive,
                added_view,
                textures,
                bytes,
                vapour_bytes,
            });
            // The temporal history stays: it is the output's size, and a render scale's step keeps it.
        }
        self.targets
            .as_ref()
            .unwrap_or_else(|| unreachable!("made above"))
    }

    /// Whether fountains and basins are drawn as water this frame.
    #[must_use]
    pub fn fountains_drawn(&self) -> bool {
        self.calibration == Calibration::Physical && self.water_on && self.fountains_on
    }

    /// Whether the rain's wet ground is drawn, its puddles, sheen and rings: while the water is
    /// drawn as water (Water Detail).
    #[must_use]
    pub fn wet_ground(&self) -> bool {
        self.calibration == Calibration::Physical && self.water_on
    }

    /// Draws one frame of `scene` seen by `camera` in `light` to `output`, `width` by `height`.
    ///
    /// # Errors
    /// The scene's layout does not fit its pools, or the material table has no bind group.
    #[allow(clippy::too_many_lines, clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        gpu: &Gpu,
        scene: &Scene,
        materials: &MaterialTable,
        view: &View<'_>,
        output: &wgpu::TextureView,
        output_size: (u32, u32),
    ) -> Result<(), EngineError> {
        let (camera, light) = (view.camera, view.light);
        self.selected_drawn = false;
        if self.last_time.is_some_and(|t| {
            let d = (light.time - t).abs();
            d.min(1.0 - d) > TIME_CUT
        }) {
            self.time_cut = TIME_CUT_FRAMES;
            self.probe_frames = 0;
            self.cloud_history = 0;
            self.temporal.reset();
        }
        self.last_time = Some(light.time);
        if self.time_cut > 0 {
            self.time_cut -= 1;
            self.post.snap = true;
        }
        // The size the world is drawn at: the render scale's, or the budget's.
        if let Some(d) = self.dynamic.as_mut() {
            self.graph.collect(gpu, false);
            if self.graph.timed() != self.timed_seen {
                self.timed_seen = self.graph.timed();
                if !self.scale_held {
                    d.observe(self.graph.span_ms());
                }
            }
        }
        let scale = self.dynamic.map_or(self.render_scale, |d| d.scale());
        let (width, height) = crate::temporal::scaled(output_size, scale);
        self.internal = (width, height);
        self.output_size = output_size;
        // A tablet's: the temporal resolve is some 5 ms a frame more on an Adreno 750, for little that
        // shows on its screen.
        #[cfg(target_os = "android")]
        let asked = crate::temporal::Upscaler::Plain;
        #[cfg(not(target_os = "android"))]
        let asked = self.upscaler;
        let how =
            self.temporal
                .choose(gpu, asked, self.anti_aliasing, (width, height), output_size);
        let jitter = if how.temporal() {
            let phases = crate::temporal::jitter_phases(how, (width, height), output_size);
            crate::temporal::jitter_over(self.temporal.frame, phases, (width, height))
        } else {
            glam::Vec2::ZERO
        };
        let mip_bias = crate::temporal::mip_bias(how, (width, height), output_size);
        let material_group = materials
            .group()
            .ok_or_else(|| EngineError::Device("the material table is not uploaded".into()))?
            .clone();
        #[allow(clippy::cast_precision_loss)]
        let aspect = output_size.0 as f32 / output_size.1.max(1) as f32;
        // Drawn through the jittered projection; culled, sorted and followed through the plain one.
        let plain = camera.view_projection(aspect);
        let view_proj = crate::temporal::jitter_matrix(jitter) * plain;
        let prev = self.prev_view_proj.unwrap_or(plain);
        self.prev_view_proj = Some(plain);
        self.pick_view = Some((plain.inverse(), camera.position));
        let reproject = prev * plain.inverse();

        self.weather
            .step(self.clock, crate::wind::wind(light.time, self.clock));
        // An ambience's own clouds, which stand in for the weather's, and the overcast of the day
        // or asked for.
        let veiled = self.ambience.map_or(0.0, |a| a.frame_words()[3][3]);
        let (cover, own) = self
            .ambience
            .and_then(|a| a.own_clouds())
            .unwrap_or_default();
        let asked = self.atmosphere.storm;
        let overcast = (self.deck_overcast * 0.5).max(asked);
        let heavy = self.weather.heavy().max(asked);
        let base = crate::clouds::base_over_eye(
            &self.atmosphere.cloud_knobs,
            heavy + (cover - heavy) * own,
        );
        self.weather.prepare_bolts(gpu, base);
        self.atmosphere.snowfall = self.weather.snow * (0.7 + 1.3 * self.weather.storminess());
        self.trails.on = self.weather.on;
        self.trails.prepare(
            gpu,
            camera.position,
            self.weather.snowfall,
            view.outside && self.weather.snow_share > 0.0 && self.weather.snowy_types != 0,
        );
        let mut frame = Vec::with_capacity(320);
        f32s(&mut frame, &view_proj.to_cols_array());
        f32s(&mut frame, &prev.to_cols_array());
        f32s(&mut frame, &view_proj.inverse().to_cols_array());
        let p = camera.position;
        #[allow(clippy::cast_precision_loss)]
        let size = [width as f32, height as f32];
        let (fog_start, fog_end) = if self.backdrop.is_some() {
            // Retail's look: the day's fog as the dats give it.
            (light.fog_start, light.fog_end)
        } else if self.atmosphere.fog_density > 0.0 {
            let end = crate::atmosphere::fog_end_for(light.fog_end, camera.far).min(camera.far);
            let start = light.fog_start.min(end * 0.6);
            crate::atmosphere::toward_held(
                (
                    start,
                    start + (end - start) / self.atmosphere.fog_density.max(1.0),
                ),
                crate::atmosphere::held_range(light, camera.far),
                light.air().held,
            )
        } else {
            (1.0e9, 2.0e9)
        };
        let physical = self.calibration == Calibration::Physical;
        let bloom = if physical { self.bloom } else { 0.0 };
        let indoor = if physical && view.sealed && light.floor != glam::Vec3::ZERO {
            let flat = crate::ambience::room_words(self.rooms)[0][0];
            view.indoor.max(floored_room(flat, light.floor))
        } else {
            view.indoor
        };
        self.bind_far(gpu, view.far);
        // Room for the frame's own pieces too, should it ever be given more.
        let pieces =
            usize::try_from(view.falls.len() as u64 / crate::falls::FALL_SIZE).unwrap_or(0);
        self.fit_falls(gpu, view.fall_room.max(pieces));
        self.targets(gpu, width, height);
        let (sun, ambient) = outdoor_light(
            (light.sun, light.ambient),
            view.indoor,
            view.outside,
            view.sealed,
        );
        for v in [
            [p.x, p.y, p.z, self.tone.word()],
            light.sun_dir.extend(light.daylight).to_array(),
            sun.extend(0.0).to_array(),
            ambient.extend(light.sun_strength).to_array(),
            light.fog.extend(fog_start).to_array(),
            [fog_end, bloom, size[0], size[1]],
            indoor
                .extend(if view.sealed { 1.0 } else { 0.0 })
                .to_array(),
        ] {
            f32s(&mut frame, &v);
        }
        let mut features = 0;
        // The clouds' dome: the physical sky seen with a deck over it, Cloud Detail on and the
        // Effects Method not Original.
        let clouds_on = physical
            && view.outside
            && self.atmosphere.clouds() > 0
            && view.heavens.is_some_and(|h| {
                h.deck
                    .is_some_and(|d| d.texture != crate::asset::material::NO_TEXTURE)
            });
        if physical {
            features |= flags::PHYSICAL | flags::ATMOSPHERE;
            let clouds = crate::clouds::CloudFrame {
                on: clouds_on,
                world_origin: self.world_origin,
                closed: self.weather.closed.max(crate::clouds::shut(asked)),
                storm: heavy,
                overcast,
                flash: self.weather.flash,
                struck: camera.position.truncate()
                    + self.weather.strike.map_or(glam::Vec2::ZERO, |s| s.origin),
                close: self.weather.thickened,
                own: 0.0,
                eye: glam::Vec2::ZERO,
                height: (height * 2).div_ceil(3).max(1),
                // The dome's clouds are laid into the frame's picture as they are; the screen's
                // march, which kept a history (`cloud_history`), is no longer drawn.
                history: 0,
            }
            .under(
                cover,
                own,
                self.ambience
                    .map_or(glam::Vec2::ZERO, |a| a.centre - self.world_origin),
            );
            self.cloud_history = if clouds_on {
                self.cloud_history.wrapping_add(1).max(1)
            } else {
                0
            };
            self.atmosphere
                .write(gpu, light, camera, view.heavens, self.clock, &clouds);
        }
        let cascades = (physical && self.shadows && view.outside).then(|| {
            crate::shadows::cascades(
                camera,
                aspect,
                light.sun_dir,
                self.shadow_distance.min(camera.far),
            )
        });
        let mut cascades = cascades;
        let cascades_due = if let Some(cs) = &mut cascades {
            self.shadow_turns.take(cs, camera, light.sun_dir)
        } else {
            self.shadow_turns.restart();
            [true; crate::shadows::CASCADES]
        };
        self.cascades = cascades;
        if cascades.is_some() {
            features |= flags::SHADOWS;
        }
        if self.particles_lit_once {
            features |= flags::PARTICLES_ONCE;
        }
        if crate::diagnose::get().no_mirrors {
            features |= flags::NO_MIRRORS;
        }
        if crate::diagnose::get().no_lamps {
            features |= flags::VAPOUR_DARK;
        }
        // What stands over the ground round the eye, while anything falls or the ground is wet.
        let shelter = (view.outside && self.weather.sheltering(self.wet_ground()))
            .then(|| crate::weather::Shelter::around(camera.position));
        // It holds what stands still alone, so it changes only with where the eye stands: the last
        // one is kept while the eye stays well inside it, drawn again each second for what streams in.
        let (shelter, draw_shelter) = match (shelter, self.shelter_kept) {
            (Some(s), Some((kept, frames)))
                if frames < 60
                    && kept.centre.distance(s.centre) < 16.0
                    && (kept.top - s.top).abs() < 16.0 =>
            {
                self.shelter_kept = Some((kept, frames + 1));
                (Some(kept), false)
            }
            (s, _) => {
                self.shelter_kept = s.map(|s| (s, 0));
                (s, s.is_some())
            }
        };
        self.shelter = shelter;
        let ground_wets = self.wet_ground() && self.weather.wets();
        let puddles_on = ground_wets && shelter.is_some() && self.weather.puddles > 0.001;
        let near_water = self.water.layout.is_some() && self.land[2] > 0.0;
        let far_water = view.far.is_some_and(crate::far::FarTerrain::has_water);
        if physical {
            features |= self.surfaces.flags();
        }
        if physical && self.water_on && view.outside && (near_water || far_water) {
            features |= flags::WATER;
        }
        if physical && self.magma_on {
            features |= flags::OOZE;
        }
        // The nearest few shadowed lamps whose light reaches near the eye get ray-traced slots.
        let mut slots = [u32::MAX; 4];
        // The client's lamps cast no shadows: the physical light alone traces them.
        if physical && self.lamps && self.lamp_rays && self.ray_pipeline.is_some() {
            let mut k = 0;
            for (i, l) in view
                .lamps
                .iter()
                .enumerate()
                .take(crate::lamps::MAX_FRAME_LAMPS)
            {
                if k < 4
                    && l.shadows
                    && l.position.distance(camera.position) - l.reach() < RAY_SHADOW_REACH
                {
                    slots[k] = u32::try_from(i).unwrap_or(u32::MAX);
                    k += 1;
                }
            }
        }
        if self.lamps && !view.lamps.is_empty() {
            features |= flags::LAMPS;
            let count = view.lamps.len().min(crate::lamps::MAX_FRAME_LAMPS);
            let first = u32::try_from(count).unwrap_or(0);
            let mut bytes: Vec<u8> = view
                .lamps
                .iter()
                .take(crate::lamps::MAX_FRAME_LAMPS)
                .enumerate()
                .flat_map(|(k, l)| {
                    let i = u32::try_from(k).unwrap_or(0);
                    let slot = slots
                        .iter()
                        .position(|&s| s == i)
                        .map_or(255, |s| u32::try_from(s).unwrap_or(255));
                    let seed = if l.seed == 0 {
                        crate::flames::seed_of(l.position)
                    } else {
                        l.seed
                    };
                    let rooms = view
                        .lamp_rooms
                        .get(k)
                        .filter(|r| r.1 > 0)
                        .map_or((0, 0), |r| (first + r.0, r.1));
                    crate::lamps::lamp_bytes_in(l, slot, seed, rooms)
                })
                .collect();
            for (lo, hi) in view.room_boxes.iter().take(crate::lamps::MAX_ROOM_BOXES) {
                bytes.extend_from_slice(&crate::lamps::room_box_bytes(*lo, *hi));
            }
            gpu.queue.write_buffer(&self.lamp_buffer, 0, &bytes);
            if slots[0] != u32::MAX {
                features |= flags::LAMP_RAYS;
                let b: Vec<u8> = slots.iter().flat_map(|s| s.to_le_bytes()).collect();
                gpu.queue.write_buffer(&self.ray_slots, 0, &b);
            }
        }
        self.flames_drawn = 0;
        if self.lamps && !view.flames.is_empty() {
            let bytes: Vec<u8> = view
                .flames
                .iter()
                .take(crate::flames::MAX_FRAME_FLAMES)
                .flat_map(|f| crate::flames::flame_bytes(f, self.flicker))
                .collect();
            gpu.queue.write_buffer(&self.flame_buffer, 0, &bytes);
            self.flames_drawn =
                u32::try_from(bytes.len() as u64 / crate::flames::FLAME_SIZE).unwrap_or(0);
            self.fire_cards_from = u32::try_from(crate::fire_cards::first(view.flames))
                .map_or(self.flames_drawn, |f| f.min(self.flames_drawn));
        }
        self.jets_drawn = 0;
        if view.jets.len() as u64 >= crate::fountains::JET_HEAD {
            gpu.queue.write_buffer(&self.jet_buffer, 0, view.jets);
            self.jets_drawn = u32::try_from(
                (view.jets.len() as u64 - crate::fountains::JET_HEAD) / crate::fountains::JET_SIZE,
            )
            .unwrap_or(0);
        }
        self.falls_drawn = 0;
        if !view.falls.is_empty() {
            gpu.queue.write_buffer(&self.fall_buffer, 0, view.falls);
            self.falls_drawn =
                u32::try_from(view.falls.len() as u64 / crate::falls::FALL_SIZE).unwrap_or(0);
        }
        if self.webs.on {
            features |= flags::WEBS;
            self.webs
                .update(&gpu.queue, view.bodies, camera.position, self.clock);
        }
        for v in [
            u32::from(view.outside),
            u32::from(self.cut_ground),
            room_scale(camera, self.lod_bias).to_bits(),
            features,
        ] {
            frame.extend_from_slice(&v.to_le_bytes());
        }
        #[allow(clippy::cast_possible_truncation)]
        let clock = (self.clock % 86_400.0) as f32;
        // Under the rain's closed sky the sun is mostly hidden; a storm's darkens the sky too.
        let storm = self.weather.brooding();
        let close = self.weather.gathered;
        // Falling snow's cloud is thicker still: the sun's shadows all but go.
        // An ambience's closed cloud hides the sun as a storm's does.
        let sun_light = light.sun_light
            * (1.0 - 0.55 * close)
            * (1.0 - 0.35 * storm)
            * (1.0 - 0.35 * self.weather.snowy_cloud())
            * (1.0 - 0.8 * veiled);
        let sky_light = light.sky_light * (1.0 - 0.2 * close) * (1.0 - 0.25 * storm);
        let sky_light = sky_light
            + crate::weather::FLASH_HUE
                * (crate::ambience::luma(sky_light)
                    * crate::weather::FLASH_SKY
                    * self.weather.flash);
        let ceiling = lamp_ceiling(light, sun_light, sky_light);
        let (seen_sun, seen_sky) = outdoor_light(
            (sun_light, sky_light),
            view.indoor_physical,
            view.outside,
            view.sealed,
        );
        for v in [
            seen_sun.extend(clock).to_array(),
            seen_sky.extend(light.sky_scale()).to_array(),
            view.indoor_physical
                .extend(room_lamp_scale(view.light, !view.sealed))
                .to_array(),
        ] {
            f32s(&mut frame, &v);
        }
        f32s(&mut frame, &camera.view().to_cols_array());
        let cs = cascades.unwrap_or(
            [crate::shadows::Cascade {
                view_proj: Mat4::IDENTITY,
                far: 0.0,
                texel: 1.0,
                depth: 1.0,
                planes: [glam::Vec4::ZERO; 6],
            }; crate::shadows::CASCADES],
        );
        for c in &cs {
            f32s(&mut frame, &c.view_proj.to_cols_array());
        }
        f32s(&mut frame, &cs.map(|c| c.far));
        #[allow(clippy::cast_precision_loss)]
        let texel_uv = 1.0 / crate::shadows::ATLAS as f32;
        f32s(
            &mut frame,
            &[
                texel_uv,
                crate::shadows::FADE,
                crate::shadows::BLEND,
                crate::shadows::PENUMBRA,
            ],
        );
        // The clusters: tiles, slices and lamps; their depths and the view's tangents.
        let tiles = cluster_tiles_for(width, height);
        let lamp_count = if self.lamps {
            view.lamps.len().min(crate::lamps::MAX_FRAME_LAMPS)
        } else {
            0
        };
        self.lamps_lit = lamp_count;
        self.cluster_tiles = tiles;
        // None of the lists is taken yet.
        gpu.queue.write_buffer(&self.cluster_counts, 0, &[0; 4]);
        self.lamps_drawn.clear();
        self.lamps_drawn
            .extend_from_slice(&view.lamps[..lamp_count]);
        for v in [
            tiles.0,
            tiles.1,
            CLUSTER_SLICES,
            u32::try_from(lamp_count).unwrap_or(0),
        ] {
            frame.extend_from_slice(&v.to_le_bytes());
        }
        let ty = pyreal_primitives::num::math::tanf(camera.fov_y * 0.5);
        f32s(
            &mut frame,
            &[
                CLUSTER_NEAR,
                self.lamp_reach.max(CLUSTER_NEAR * 2.0),
                ty * aspect,
                ty,
            ],
        );
        f32s(&mut frame, &cs.map(|c| c.texel));
        f32s(&mut frame, &cs.map(|c| c.depth));
        let stride = u32::try_from(scene.sizes.visible).unwrap_or(u32::MAX);
        for v in [
            stride,
            CLUSTER_TILE,
            self.terrain_material,
            self.headroom.max(1.0).to_bits(),
        ] {
            frame.extend_from_slice(&v.to_le_bytes());
        }
        f32s(&mut frame, &self.land);
        // A storm's gale sways the trees and cover twice as hard and more, gusting high.
        let storm = self.weather.storminess();
        let wind = crate::wind::wind(light.time, self.clock);
        let sway = self.foliage_wind * (1.0 + 1.3 * storm);
        // In a storm the growth leans steadily the way the rain is driven.
        let gale_way = self
            .weather
            .blown_way()
            .filter(|_| storm > 0.0)
            .unwrap_or(glam::Vec2::ZERO);
        let gale = [self.foliage_wind * storm, gale_way.x, gale_way.y, ceiling];
        #[allow(clippy::cast_possible_truncation)]
        let last_clock = (self.last_clock.unwrap_or(self.clock) % 86_400.0) as f32;
        #[allow(clippy::cast_possible_truncation)]
        let last_lap = (self.last_clock.unwrap_or(self.clock) % 600.0) as f32;
        let gust = wind.z + (1.0 - wind.z) * storm * 0.6;
        self.water.gust = gust;
        f32s(
            &mut frame,
            &[wind.x * sway, wind.y * sway, gust, last_clock],
        );
        self.last_clock = Some(self.clock);
        // A model's water near the eye stirs too, with no land water about it.
        let eye = camera.position.truncate();
        let pools_near = view
            .model_water
            .iter()
            .any(|w| (eye.clamp(w.min, w.max) - eye).length() < POOLS_NEAR);
        let water_on =
            physical && self.water_on && view.outside && (near_water || far_water || pools_near);
        if water_on && near_water {
            self.water
                .update(gpu, camera.position, &camera.frustum(aspect));
        } else {
            self.water.node_count = 0;
        }
        let ripple_steps = if water_on {
            self.water.prepare(
                gpu,
                self.clock,
                self.world_origin,
                camera.position,
                view.bodies,
                view.body_water,
                self.weather.rain,
                near_water || pools_near,
                view.model_water,
            )
        } else {
            0
        };
        // Its w says which of the simulation's two pictures this frame's steps leave current:
        // 1 the first, 2 the second.
        #[allow(clippy::cast_precision_loss)]
        let current = ((self.water.current + ripple_steps) % 2) as f32;
        let ripples = match (water_on, self.water.area) {
            (true, Some(a)) => [a[0], a[1], a[2], 1.0 + current],
            _ => [0.0; 4],
        };
        f32s(&mut frame, &ripples);
        // The surfaces' depth, and the nearest lamps their relief is shaded toward.
        // Render space's origin block, which what is laid on the world is laid from.
        let block =
            |m: f32| f32::from_bits(pyreal_primitives::num::to_i32(m / 192.0).cast_unsigned());
        f32s(
            &mut frame,
            &[
                self.surfaces.relief_level()[0],
                DETAIL_REACH,
                block(self.world_origin.x),
                block(self.world_origin.y),
            ],
        );
        let mut power = [0.0; KEY_LAMPS];
        let mut keys = [[0.0f32; 4]; KEY_LAMPS];
        if self.lamps {
            for (k, l) in view
                .lamps
                .iter()
                .filter(|l| l.range > 0.0 && l.candela > 0.0)
                .take(KEY_LAMPS)
                .enumerate()
            {
                keys[k] = l.position.extend(l.range).to_array();
                power[k] = l.candela * f32::from(l.copies.max(1));
            }
        }
        for k in &keys {
            f32s(&mut frame, k);
        }
        f32s(&mut frame, &power);
        // zw: how wet the ground is, and the lightning.
        f32s(
            &mut frame,
            &[jitter.x, jitter.y, self.weather.wet, self.weather.flash],
        );
        let sel = self.selection;
        let marked = sel.selected.filter(|_| !sel.unmarked);
        let plus_one = |o: Option<u32>| o.map_or(0, |o| o.wrapping_add(1));
        for v in [
            plus_one(marked),
            plus_one(sel.hovered),
            u32::from(sel.ring.is_some() && marked.is_some()),
            sel.colour,
        ] {
            frame.extend_from_slice(&v.to_le_bytes());
        }
        let (at, r) = sel.ring.unwrap_or((glam::Vec3::ZERO, 0.0));
        f32s(&mut frame, &at.extend(r).to_array());
        #[allow(clippy::cast_possible_truncation)] // a fraction in [0, 1), and seconds
        let (lap, lap_seconds) = (
            ((self.clock % 600.0) / 600.0) as f32,
            (self.clock % 600.0) as f32,
        );
        f32s(
            &mut frame,
            &[
                crate::water::surf_phase(self.clock),
                lap,
                lap_seconds,
                last_lap,
            ],
        );
        // The shelter map's place, and the rain on the ground.
        let (shelter_at, span) = shelter.map_or(([0.0; 4], 0.0), |s| {
            (
                [s.centre.x, s.centre.y, crate::weather::SHELTER_REACH, s.top],
                2.0 * crate::weather::SHELTER_DEPTH,
            )
        });
        f32s(&mut frame, &shelter_at);
        #[allow(clippy::cast_possible_truncation)]
        let ripple_clock = (self.clock % crate::weather::RIPPLE_WRAP) as f32;
        f32s(
            &mut frame,
            &[span, ripple_clock, self.weather.rain, self.weather.puddles],
        );
        let relief = self.surfaces.relief_level();
        // w: the terrain types the drawn cover grows on, whose ground the relief only bends.
        let covered = match &self.cover {
            Some(c) if self.cover_on => c.kinds.iter().fold(0, |m, k| m | k.grounds),
            _ => 0,
        };
        f32s(
            &mut frame,
            &[relief[1], relief[2], relief[3], f32::from_bits(covered)],
        );
        // The snow: its terrain types, the fresh cover, how hard it snows, and where the
        // instance pool's dynamic slots start (what moves takes no snow).
        f32s(
            &mut frame,
            &[
                // None while no snowy land is near or loaded: the lighting asks nothing of the land
                // then.
                f32::from_bits(
                    if self.weather.on && (self.weather.snow_share > 0.0 || self.weather.lie > 0.0)
                    {
                        self.weather.snowy_types
                    } else {
                        0
                    },
                ),
                self.weather.cover,
                self.weather.snow,
                f32::from_bits(scene.dynamic_base()),
            ],
        );
        f32s(
            &mut frame,
            &self.trails.frame_words(self.weather.soft_types),
        );
        // The shadows' pools of darkness, under the enhanced lighting.
        if physical {
            for u in view.umbrae.iter().take(UMBRAE) {
                f32s(&mut frame, &u.extend(UMBRA_RADIUS).to_array());
            }
        }
        // The waypoint's ring: its middle and radius (0: none), the way its arrow points and the
        // object it rings plus one.
        frame.resize(WAYPOINT_AT, 0);
        let (ring, way) = self.waypoint.map_or(([0.0; 4], [0.0; 4]), |w| {
            (
                w.at.extend(w.radius).to_array(),
                [
                    w.way.x,
                    w.way.y,
                    f32::from_bits(w.around.map_or(0, |o| o.wrapping_add(1))),
                    0.0,
                ],
            )
        });
        f32s(&mut frame, &ring);
        f32s(&mut frame, &way);
        // The bed's mud picture and the cliffs' rock: their slots and repeats a metre.
        let (bed_slot, bed_per_m) = self.bed.unwrap_or((0, 0.0));
        let (stone_slot, stone_per_m) = self.cliff_rock.unwrap_or((0, 0.0));
        f32s(
            &mut frame,
            &[
                f32::from_bits(bed_slot),
                bed_per_m,
                f32::from_bits(stone_slot),
                stone_per_m,
            ],
        );
        f32s(&mut frame, &gale);
        // The teleport aim's mark: where it lands and its ring's radius (0: none), then its
        // pillar's radius and height.
        let (tele, beam) = self.tele.map_or(([0.0; 4], [0.0; 4]), |m| {
            let (ring, radius, tall) =
                tele_mark_sizes(m.at.distance(camera.position), camera.fov_y, height);
            (m.at.extend(ring).to_array(), [radius, tall, 0.0, 0.0])
        });
        f32s(&mut frame, &tele);
        f32s(&mut frame, &beam);
        // The ambience the eye stands in: its sky, grade and clouds.
        let words = self
            .ambience
            .map_or_else(crate::ambience::Now::none_words, |a| a.frame_words());
        for row in words {
            f32s(&mut frame, &row);
        }
        let fog = self.ambience.map_or([0.0; 4], |a| a.fog_row(light));
        f32s(&mut frame, &fog);
        // The hard ground the rain wets most, and the snow lying on what stands on snowy land.
        f32s(
            &mut frame,
            &[
                f32::from_bits(self.weather.hard_types),
                self.weather.lie,
                f32::from_bits(self.backdrop.map_or(0, |slot| slot + 1)),
                0.0,
            ],
        );
        // How the rooms are lit.
        let mut rooms = crate::ambience::room_words(self.rooms);
        if view.sealed && light.floor != glam::Vec3::ZERO {
            let own = SkyLight {
                floor: glam::Vec3::ZERO,
                ..*light
            };
            rooms[1][2] = 0.5 * indoor_physical(&own, false, view.lamps_lit).x;
        }
        for row in rooms {
            f32s(&mut frame, &row);
        }
        // The pictures' mip bias, and on Android the baked ground's first slot,
        // 0 for none ([`crate::ground_bake`]).
        #[cfg(target_os = "android")]
        let bake_word = match (&self.ground_bake, &self.ground_bake_pipeline) {
            (Some(b), Some(_)) => f32::from_bits(b.first_slot),
            _ => 0.0,
        };
        #[cfg(not(target_os = "android"))]
        let bake_word = 0.0;
        f32s(
            &mut frame,
            &[mip_bias, bake_word, self.prev_jitter.x, self.prev_jitter.y],
        );
        self.prev_jitter = jitter;
        // The navigation marks: how many, each one's middle and radius, then each one's colour,
        // picture, flags and a jump's way.
        let (count, places, styles) = self.nav.frame_rows(camera.position, camera.fov_y, height);
        frame.resize(NAV_AT, 0);
        for word in count {
            frame.extend_from_slice(&word.to_le_bytes());
        }
        for row in places {
            f32s(&mut frame, &row);
        }
        for word in styles.iter().flatten() {
            frame.extend_from_slice(&word.to_le_bytes());
        }
        for row in self.nav.groups(&places) {
            f32s(&mut frame, &row);
        }
        // The land's passability: where its grid lies, its colours, its cells.
        let (place, colours, cells) = self.land_shade.frame_rows();
        frame.resize(LAND_AT, 0);
        f32s(&mut frame, &place);
        for word in colours.iter().chain(cells.iter().flatten()) {
            frame.extend_from_slice(&word.to_le_bytes());
        }
        // Wear Patterns' stains: each its picture's slot, strength, metres between stamps, flags.
        for (slot, strength, metres, flags) in self.weathering {
            f32s(
                &mut frame,
                &[
                    f32::from_bits(slot),
                    strength,
                    metres,
                    f32::from_bits(flags),
                ],
            );
        }
        // The land's trap zones: each one's middle and radius, then the hazard floors' boxes.
        for row in self.land_shade.trap_rows() {
            f32s(&mut frame, &row);
        }
        for row in self.land_shade.floor_rows() {
            f32s(&mut frame, &row);
        }
        // The waypoint's beacon: its foot and glow, then its height, strength and light.
        let beacon = self.beacon.map_or([[0.0; 4]; 2], |b| {
            b.frame_rows(camera.position, camera.fov_y)
        });
        for row in beacon {
            f32s(&mut frame, &row);
        }
        // The range rings: their middle and radii (0: none), then how strong they are.
        let range = self.range.map_or([0.0; 8], |r| {
            let [near, far] = r.radii;
            [r.at.x, r.at.y, near, far, r.strength, 0.0, 0.0, 0.0]
        });
        f32s(&mut frame, &range);
        // How round stone's outside corners are, where its depth is drawn.
        #[cfg(feature = "natural-edges")]
        let round = self.surfaces.corner_radius();
        #[cfg(feature = "natural-edges")]
        f32s(
            &mut frame,
            &[
                round,
                f32::from(u8::from(self.surfaces.corner_outline)),
                0.0,
                0.0,
            ],
        );
        frame.resize(usize::try_from(FRAME_SIZE).unwrap_or(0), 0);
        gpu.queue.write_buffer(&self.frame_buffer, 0, &frame);
        #[cfg(target_os = "android")]
        let bake_frame = frame.clone();

        let dt = self.frame_seconds.unwrap_or_else(|| {
            self.last_frame
                .map_or(0.0, |t| t.elapsed().as_secs_f32().min(0.25))
        });
        self.last_frame = Some(std::time::Instant::now());
        let exposure = match (physical, self.exposure) {
            (false, Exposure::Auto { .. }) => Exposure::Manual(1.0),
            // The eye does not wholly adapt to a storm's gloom: it reads darker than rain.
            // Falling snow's bright overcast reads white, not grey.
            // An ambience darkens what the eye adapts to by its own stops.
            (true, Exposure::Auto { compensation }) if view.outside => Exposure::Auto {
                compensation: compensation - 0.6 * self.weather.brooding()
                    + 0.5 * self.weather.snowy_cloud()
                    + self.ambience.map_or(0.0, |a| a.stops()),
            },
            (_, e) => e,
        };
        let Some(t) = self.targets.as_ref() else {
            return Ok(());
        };
        // The ground hides things only when the outside is seen and drawn first.
        let ground = view.outside && self.hiz;
        let mut params = Vec::with_capacity(208);
        for plane in camera.frustum(aspect) {
            f32s(&mut params, &plane.to_array());
        }
        f32s(&mut params, &plain.to_cols_array());
        let range = scene.cull_range();
        for v in [
            range.static_count,
            u32::from(ground),
            t.hiz_levels,
            range.dynamic_count,
        ] {
            params.extend_from_slice(&v.to_le_bytes());
        }
        // Screen size: the same object at the same distance looks larger through a narrower view.
        let lod_scale = lod_scale(camera, self.lod_bias);
        #[allow(clippy::cast_precision_loss)]
        f32s(
            &mut params,
            &[
                t.hiz_size.0 as f32,
                t.hiz_size.1 as f32,
                lod_scale,
                f32::from_bits(range.dynamic_base),
            ],
        );
        f32s(
            &mut params,
            &camera.position.extend(self.card_edge).to_array(),
        );
        params.extend_from_slice(&[0u8; 16]);
        let pixel = self.pixel_limit(camera);
        f32s(&mut params, &[pixel, self.lod_bias.max(1.0), 0.0, 0.0]);
        params.resize(usize::try_from(CULL_PARAMS_SIZE).unwrap_or(336), 0);
        gpu.queue.write_buffer(&self.cull_params, 0, &params);
        // Each cascade's: its box, the eye's degrade, its own arguments and list.
        let bucket_count = u32::try_from(scene.buckets().len()).unwrap_or(0);
        let list = u32::try_from(scene.sizes.visible).unwrap_or(u32::MAX);
        let view_planes = camera.frustum(aspect);
        let fall = -light.sun_dir.normalize_or(glam::Vec3::Z);
        if let Some(cs) = self.cascades.as_ref() {
            let mut bytes =
                vec![0u8; usize::try_from(SHADOW_PARAMS_STRIDE).unwrap_or(256) * cs.len()];
            let mut tests = Vec::with_capacity(cs.len());
            for (c, cascade) in cs.iter().enumerate() {
                let mut p = Vec::with_capacity(336);
                for plane in cascade.planes {
                    f32s(&mut p, &plane.to_array());
                }
                f32s(&mut p, &cascade.view_proj.to_cols_array());
                for v in [range.static_count, 0, t.hiz_levels, range.dynamic_count] {
                    p.extend_from_slice(&v.to_le_bytes());
                }
                #[allow(clippy::cast_precision_loss)]
                f32s(
                    &mut p,
                    &[
                        t.hiz_size.0 as f32,
                        t.hiz_size.1 as f32,
                        lod_scale,
                        f32::from_bits(range.dynamic_base),
                    ],
                );
                // A caster wholly past its receivers, toward the sun, may be a picture.
                let reach = crate::shadows::CASTER_REACH;
                f32s(&mut p, &camera.position.extend(reach).to_array());
                let k = u32::try_from(c).unwrap_or(0);
                let coarser = caster_degrade(c, self.lod_bias).to_bits();
                for v in [1, k * bucket_count, (k + 1) * list, coarser] {
                    p.extend_from_slice(&v.to_le_bytes());
                }
                f32s(&mut p, &[pixel, self.lod_bias.max(1.0), 0.0, 0.0]);
                let end = |i: usize| cs.get(i).map_or(camera.near, |x| x.far);
                // One drawn in turns shades the next frame's view too.
                let spare = crate::shadows::spare(if c > 0 { end(c - 1) } else { 0.0 });
                // What its casters must be able to shade: the view's sides and the cascade's
                // slice of it, from where the last cascade's blend band begins; and its depth
                // along the sun, as far as any caster in it can throw a shadow on a receiver.
                let mut sides = [glam::Vec4::ZERO; 4];
                for (plane, side) in view_planes[..4].iter().zip(&mut sides) {
                    // A side no caster lies past keeps them all.
                    let plane = if self.caster_cull {
                        *plane + glam::Vec4::W * spare
                    } else {
                        glam::Vec4::ZERO
                    };
                    *side = plane;
                    f32s(&mut p, &plane.to_array());
                }
                let start = match c {
                    0 => camera.near,
                    _ => {
                        let before = if c > 1 { end(c - 2) } else { camera.near };
                        end(c - 1) - crate::shadows::BLEND * (end(c - 1) - before)
                    }
                };
                let (start, far) = if self.caster_cull {
                    (start - spare, cascade.far + spare)
                } else {
                    (f32::MIN, f32::MAX)
                };
                f32s(&mut p, &camera.forward().extend(start).to_array());
                f32s(&mut p, &(fall * cascade.depth).extend(far).to_array());
                if cascades_due[c] {
                    tests.push(crate::scene::CasterTest {
                        cascade: c,
                        planes: cascade.planes,
                        sides,
                        fall: fall * cascade.depth,
                        forward: camera.forward(),
                        start,
                        far,
                        coarser: caster_degrade(c, self.lod_bias),
                    });
                }
                let at = c * usize::try_from(SHADOW_PARAMS_STRIDE).unwrap_or(256);
                bytes[at..at + p.len()].copy_from_slice(&p);
            }
            gpu.queue.write_buffer(&self.shadow_params, 0, &bytes);
            if self.skip_empty {
                scene.casters(
                    &tests,
                    camera.position,
                    lod_scale,
                    self.lod_bias,
                    &mut self.caster_marks,
                );
            }
        }
        // The shelter map's: straight down over its square, the world's statics alone (what walks
        // about shelters nothing), the rooms too, each at the eye's degrade.
        if let (Some(s), true) = (shelter, draw_shelter) {
            let view_proj = s.view_proj();
            let mut p = Vec::with_capacity(224);
            for plane in crate::shadows::planes(&view_proj) {
                f32s(&mut p, &plane.to_array());
            }
            f32s(&mut p, &view_proj.to_cols_array());
            for v in [range.static_count, 0, t.hiz_levels, 0] {
                p.extend_from_slice(&v.to_le_bytes());
            }
            #[allow(clippy::cast_precision_loss)]
            f32s(
                &mut p,
                &[
                    t.hiz_size.0 as f32,
                    t.hiz_size.1 as f32,
                    lod_scale,
                    f32::from_bits(range.dynamic_base),
                ],
            );
            f32s(&mut p, &camera.position.extend(0.0).to_array());
            let k = u32::try_from(crate::scene::SHADOW_LISTS - 1).unwrap_or(0);
            for v in [2, k * bucket_count, (k + 1) * list, 1.0f32.to_bits()] {
                p.extend_from_slice(&v.to_le_bytes());
            }
            p.resize(usize::try_from(CULL_PARAMS_SIZE).unwrap_or(336), 0);
            gpu.queue
                .write_buffer(&self.shadow_params, u64::from(k) * SHADOW_PARAMS_STRIDE, &p);
        }
        // Translucent draws far to near, each object whole, from the visible list's tail.
        let sorted = scene.sorted_translucent(
            camera.position,
            &camera.frustum(aspect),
            view.rects,
            &plain,
            lod_scale,
        );
        let sorted_base = scene.sorted_base();
        self.sorted_draws = sorted.len();
        self.selected_drawn = self.selection.selected.is_some_and(|o| {
            scene.object_drawn(
                o,
                camera.position,
                &camera.frustum(aspect),
                view.rects,
                &plain,
                lod_scale,
            )
        });
        // Faded objects' own surfaces, after the translucent in the visible list's tail.
        let faded = scene.sorted_faded(
            camera.position,
            &camera.frustum(aspect),
            view.rects,
            &plain,
            lod_scale,
            usize::try_from(crate::scene::SORTED_ENTRIES).unwrap_or(0) - sorted.len(),
        );
        let faded_base = sorted_base + u32::try_from(sorted.len()).unwrap_or(0);
        if !faded.is_empty() {
            let bytes: Vec<u8> = faded
                .iter()
                .flat_map(|(i, d)| [*i, d.material])
                .flat_map(u32::to_le_bytes)
                .collect();
            gpu.queue
                .write_buffer(&scene.visible, u64::from(faded_base) * 8, &bytes);
        }
        // Runs of the same draw, each one instanced draw: its pipeline's side, indices and entries.
        let mut faded_runs: Vec<(usize, std::ops::Range<u32>, std::ops::Range<u32>)> = Vec::new();
        for (k, (_, d)) in faded.iter().enumerate() {
            let entry = faded_base + u32::try_from(k).unwrap_or(0);
            let side = usize::from(d.pipeline == PipelineKind::TwoSided);
            let indices = d.first_index..d.first_index + d.index_count;
            match faded_runs.last_mut() {
                Some(r) if r.0 == side && r.1 == indices => r.2.end = entry + 1,
                _ => faded_runs.push((side, indices, entry..entry + 1)),
            }
        }
        let blobs = view.particles.map_or((0, 0), |p| p.blobs);
        let hazes = view.particles.map_or((0, 0), |p| p.hazes);
        let puffs = view.particles.map_or((0, 0), |p| p.puffs);
        let puff_runs: &[crate::particles::PuffRun] = view.particles.map_or(&[], |p| &p.puff_runs);
        let bolts = view.particles.map_or((0, 0), |p| p.bolts);
        let surges = view.particles.map_or((0, 0), |p| p.surges.range);
        // A basin's water is drawn as water while water is drawn as water.
        let pools_on = self.fountains_drawn();
        let pools_drawn = pools_on
            && sorted
                .iter()
                .any(|(_, d, _)| d.pipeline == PipelineKind::Pool);
        let ice_drawn = blobs.1 > 0
            || self.oit && puffs.1 > 0
            || pools_drawn
            || self.jets_drawn > 0
            || sorted
                .iter()
                .any(|(_, d, _)| d.pipeline == PipelineKind::Ice);
        if !sorted.is_empty() {
            let bytes: Vec<u8> = sorted
                .iter()
                .flat_map(|(i, d, _)| [*i, d.material])
                .flat_map(u32::to_le_bytes)
                .collect();
            gpu.queue
                .write_buffer(&scene.visible, u64::from(sorted_base) * 8, &bytes);
        }
        // Under `oit` nothing is drawn among them.
        let mut between: Vec<f32> = Vec::new();
        if !self.oit {
            between.extend(sorted.iter().map(|s| s.2));
            between.extend(puff_runs.iter().map(|r| r.2));
            between.extend(view.fall_distances);
        }
        let (batches, moved) =
            crate::particles::joined(view.particles.map_or(&[], |p| &p.batches), &mut between);
        let batches = batches.as_slice();
        // Each translucent draw named in Direct3D's removal record ([`crate::gpu::labelled`]).
        let labelled = crate::gpu::labelled();
        self.particle_draws = batches.len();
        self.particles_drawn = view.particles.map_or(0, |p| p.drawn.len());
        // The big vapour bodies round the eye, marched at half size (not under order-independent
        // translucency, which draws the vapour with the ice), each run's word marked with its
        // quarter.
        let half_runs: Vec<(crate::particles::PuffRun, u32)> =
            match (view.particles, self.targets.as_ref()) {
                (Some(p), Some(t))
                    if !self.oit
                        && self.vapour_pipelines.is_empty()
                        && !puff_runs.is_empty()
                        && !crate::diagnose::get().no_half =>
                {
                    // A body lit by a strike stays whole: its flash marks the upscaler's mask.
                    let bodies: Vec<(u8, Vec<(glam::Vec3, f32)>)> = puff_runs
                        .iter()
                        .map(|&r| {
                            let balls = p.run_balls(r);
                            let struck = balls.len() < r.1 as usize;
                            let whole = struck || crate::fogs::drawn(p.run_kind(r), self.effects);
                            (if whole { u8::MAX } else { p.run_kind(r) }, balls)
                        })
                        .collect();
                    crate::puffs::half_bodies(&bodies, camera.position, plain, t.width * t.height)
                        .into_iter()
                        .map(|(k, quarter)| (puff_runs[k], quarter))
                        .collect()
                }
                _ => Vec::new(),
            };
        // The soft bodies summed, not marched: each run's group, and each group's columns.
        let mut soft_runs: Vec<Option<usize>> = vec![None; puff_runs.len()];
        let mut soft_draws: Vec<(u32, u32)> = Vec::new();
        let mut soft_cards = usize::MAX;
        // Where each group's steam cards begin, after its summed bodies ([`crate::puff_cards`]).
        let mut steam_from: Vec<u32> = Vec::new();
        if let Some(p) = view
            .particles
            .filter(|_| !self.oit && !self.vapour_pipelines.is_empty())
        {
            let mut others: Vec<f32> = batches.iter().map(|b| b.distance).collect();
            others.extend(sorted.iter().map(|s| s.2));
            // A body lit by a strike is summed as any other: its strike is a lamp to it. Its
            // strike lines trail its balls in its run, and only the balls go in the table.
            let counts: Vec<u32> = puff_runs
                .iter()
                .map(|&run| u32::try_from(p.run_balls(run).len()).unwrap_or(0))
                .collect();
            let balls: Vec<u32> = puff_runs
                .iter()
                .zip(&counts)
                .map(|(&run, &n)| {
                    let summed = !crate::fogs::drawn(p.run_kind(run), self.effects)
                        && (crate::vapour::soft(p.run_kind(run)) || p.run_eased(run));
                    if summed {
                        n
                    } else {
                        0
                    }
                })
                .collect();
            // A creature's smoke as cards, in groups after the summed ([`crate::smoke_cards`]),
            // and steam as cards over its group's summed bodies ([`crate::puff_cards`]).
            let carded = self.vapour_pipelines.len() > 5;
            let cards: Vec<bool> = puff_runs
                .iter()
                .map(|&run| carded && crate::smoke_cards::drawn(p.run_kind(run)))
                .collect();
            let inner: Vec<bool> = puff_runs
                .iter()
                .map(|&run| self.puff_cards.is_some() && crate::puff_cards::carded(p.run_kind(run)))
                .collect();
            let held = crate::vapour::held(&balls);
            // Dust with grains is a group of its own, so they lie under what is nearer.
            if self.dust_grains.is_some() {
                for (k, &run) in puff_runs.iter().enumerate() {
                    if held[k] && p.run_kind(run) == crate::puffs::DUST {
                        others.extend([run.2 + 1e-3, run.2 - 1e-3]);
                    }
                }
            }
            let plan = crate::smoke_cards::plan(puff_runs, &counts, &held, &cards, &inner, &others);
            let mapped = plan.mapped;
            soft_runs = plan.runs;
            soft_draws = plan.draws;
            soft_cards = plan.cards_from;
            steam_from = plan.inner_from;
            if !soft_draws.is_empty() {
                let mut map = crate::vapour::map(&mapped);
                // A steam body's cards far to near ([`crate::puff_cards::sort`]).
                let mut first = 0;
                for (&k, &(_, count)) in plan.order.iter().zip(&mapped) {
                    if inner[k] {
                        let balls = p.run_balls(puff_runs[k]);
                        crate::puff_cards::sort(&mut map, first, &balls, camera.position);
                    }
                    first += count as usize;
                }
                let (y, width, height) = crate::vapour::map_place(&map);
                gpu.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        origin: wgpu::Origin3d { x: 0, y, z: 0 },
                        ..self.vapour_noise.as_image_copy()
                    },
                    &map,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(width * 8),
                        rows_per_image: None,
                    },
                    wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        if let Some(p) = view.particles.filter(|_| {
            !batches.is_empty()
                || blobs.1 > 0
                || hazes.1 > 0
                || puffs.1 > 0
                || bolts.1 > 0
                || surges.1 > 0
        }) {
            let mut bytes = p.bytes();
            crate::particles::mark_cards(&mut bytes, &p.batches);
            crate::particles::move_joined(&mut bytes, &moved);
            crate::particles::mark_halves(&mut bytes, &half_runs);
            gpu.queue.write_buffer(&self.particle_buffer, 0, &bytes);
            if !p.card_corners.is_empty() {
                gpu.queue
                    .write_buffer(&self.particle_buffer, CARDS_AT, &p.card_corners);
            }
        }
        let buckets = scene.buckets();
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        enc.clear_buffer(&self.stats, 0, None);
        // The ground baked where the camera moved and where ground was placed.
        #[cfg(target_os = "android")]
        if let (Some(mut bake), Some(pipeline)) =
            (self.ground_bake.take(), self.ground_bake_pipeline.clone())
        {
            let make_group = |buffer: &wgpu::Buffer| {
                frame_group(
                    gpu,
                    &self.frame_layout,
                    buffer,
                    &self.post,
                    &self.atmosphere,
                    &self.land_texture,
                    &self.shore_texture,
                    (&self.far_water.0, &self.far_water.1),
                )
            };
            bake.update(
                gpu,
                &mut enc,
                &pipeline,
                &bake_frame,
                &make_group,
                &self.scene_group,
                materials.bake_group().unwrap_or(&material_group),
                scene,
                camera.position,
                self.world_origin,
            );
            self.ground_bake = Some(bake);
        }
        if let Some(c) = self.cover.as_mut() {
            let detail = if self.lod_bias > 0.0 {
                self.lod_bias
            } else {
                4.0
            };
            c.fit(gpu, &self.cover_pipelines, self.cover_reach, detail);
            c.height = self.cover_height;
            c.set_objects(gpu, view.clearings);
            c.set_model_ground(gpu, view.model_ground);
        }
        let cover = self
            .cover
            .as_ref()
            .filter(|_| self.cover_on && view.outside && self.land[2] > 0.0);
        if let Some(c) = cover {
            c.prepare(
                gpu,
                &mut enc,
                &camera.frustum(aspect),
                camera.position,
                self.world_origin,
                view.bodies,
            );
        }
        let most = if view.sealed {
            crate::post::ROOM_EXPOSURE
        } else {
            f32::MAX
        };
        let light_in = rooms_luma(light, !view.sealed, self.rooms);
        let carry = self
            .last_rooms
            .replace((view.sealed, light_in))
            .filter(|&(sealed, _)| sealed != view.sealed && !self.post.snap)
            .map(|(_, before)| before / light_in.max(1e-9));
        self.post
            .prepare(gpu, &mut enc, &self.frame_group, exposure, most, carry, dt);
        let wants_bounce = physical && self.bounce && self.probe_pipeline.is_some();
        let rays_ready = (features & flags::LAMP_RAYS != 0 || wants_bounce)
            && self
                .rays
                .update(gpu, scene, materials, camera.position, &mut enc);
        if physical && self.ambient_occlusion {
            features |= flags::AO;
        }
        let ao_slot = (self.ao_frames % 2) as usize;
        if features & flags::AO != 0 {
            let words = [self.ao_frames, u32::from(self.ao_frames == 0), 0, 0];
            let b: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
            gpu.queue.write_buffer(&self.ao_params, 0, &b);
            self.ao_frames = self.ao_frames.wrapping_add(1).max(1);
        } else {
            self.ao_frames = 0;
        }
        let bouncing = wants_bounce && rays_ready;
        if bouncing {
            // The grid round the eye, a cell at a time; the first frames trace every probe.
            let cell = |v: f32, s: f32| pyreal_primitives::num::floor_to_i32(v / s);
            let half = |d: u32| i32::try_from(d / 2).unwrap_or(0);
            let lit: Vec<u8> = view
                .probe_lamps
                .iter()
                .take(crate::lamps::PROBE_LAMPS)
                .flat_map(|l| crate::lamps::lamp_bytes(l, 255, 0))
                .collect();
            if self.lamps && !lit.is_empty() {
                gpu.queue.write_buffer(&self.probe_lamps, 0, &lit);
            }
            let base = [
                cell(camera.position.x, PROBE_SPACING.0) - half(PROBE_DIMS.0),
                cell(camera.position.y, PROBE_SPACING.1) - half(PROBE_DIMS.1),
                cell(camera.position.z, PROBE_SPACING.2) - half(PROBE_DIMS.2),
                if self.lamps {
                    i32::try_from(lit.len() / 64).unwrap_or(0)
                } else {
                    0
                },
            ];
            let share = if self.probe_frames < 8 {
                1
            } else {
                PROBE_SHARE
            };
            let mut g = Vec::with_capacity(64);
            for v in base {
                g.extend_from_slice(&v.to_le_bytes());
            }
            for v in [
                PROBE_DIMS.0,
                PROBE_DIMS.1,
                PROBE_DIMS.2,
                share | (self.probe_frames << 8),
            ] {
                g.extend_from_slice(&v.to_le_bytes());
            }
            let open = if view.sealed { 0.0 } else { 1.0 };
            f32s(
                &mut g,
                &[
                    PROBE_SPACING.0,
                    PROBE_SPACING.1,
                    PROBE_SPACING.2,
                    PROBE_BLEND,
                ],
            );
            f32s(&mut g, &sun_light.extend(open).to_array());
            gpu.queue.write_buffer(&self.probe_grid, 0, &g);
            // Traced before the lighting: the first frame's every probe is ready for it.
            features |= flags::GI;
        }
        let mut probe_share = 0;
        if bouncing {
            probe_share = if self.probe_frames < 8 {
                1
            } else {
                PROBE_SHARE
            };
            self.probe_frames += 1;
        }
        // Mirrors' rays are lit as the probes' are, so traced only with them.
        if bouncing
            && self.mirror_rays
            && self.mirror_pipeline.is_some()
            && !crate::diagnose::get().no_mirrors
        {
            features |= flags::MIRROR_RAYS;
        }
        if self.last_frame_ok {
            features |= flags::LAST_FRAME;
        }
        let lamp_rays_ready = rays_ready && features & flags::LAMP_RAYS != 0;
        {
            let w = usize::try_from(FRAME_WORD_FLAGS).unwrap_or(0);
            if !lamp_rays_ready {
                features &= !flags::LAMP_RAYS;
            }
            frame[w..w + 4].copy_from_slice(&features.to_le_bytes());
            gpu.queue.write_buffer(&self.frame_buffer, 0, &frame);
        }
        if !buckets.is_empty() {
            enc.copy_buffer_to_buffer(
                &scene.args_template,
                0,
                &scene.args,
                0,
                buckets.len() as u64 * ARGS_SIZE,
            );
            if self.cascades.is_some() || draw_shelter {
                enc.copy_buffer_to_buffer(
                    &scene.shadow_args_template,
                    0,
                    &scene.shadow_args,
                    0,
                    buckets.len() as u64 * ARGS_SIZE * crate::scene::SHADOW_LISTS,
                );
            }
        }
        let mut rec = self.graph.begin(&mut enc, self.passes_apart.then_some(gpu));
        {
            let mut pass = rec.compute("atmosphere");
            if physical {
                self.atmosphere.encode(&mut pass);
            }
        }
        {
            // The ground alone into depth: the near cells (rooms cut out) and the far rings.
            let mut pass = rec.render(
                "prepass",
                &[],
                Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.views[T_DEPTH],
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
            );
            if ground {
                pass.set_pipeline(&self.depth_pipeline);
                pass.set_bind_group(0, &self.frame_group, &[]);
                pass.set_bind_group(1, &self.scene_group, &[]);
                pass.set_bind_group(2, &material_group, &[]);
                pass.set_vertex_buffer(0, scene.vertices.buffer.slice(..));
                pass.set_index_buffer(scene.indices.buffer.slice(..), wgpu::IndexFormat::Uint32);
                for g in scene.ground() {
                    pass.draw_indexed(
                        g.first_index..g.first_index + g.index_count,
                        0,
                        g.instance..g.instance + 1,
                    );
                }
                if let Some(far) = view.far {
                    far.draw_depth(&mut pass, &self.frame_group, &material_group);
                }
            }
        }
        {
            let mut pass = rec.compute("hiz");
            if ground {
                for (k, group) in t.hiz_groups.iter().enumerate() {
                    let pipeline = if k == 0 {
                        &self.hiz_first_pipeline
                    } else {
                        &self.hiz_down_pipeline
                    };
                    let shift = u32::try_from(k).unwrap_or(0);
                    let (w, h) = (
                        (t.hiz_size.0 >> shift).max(1),
                        (t.hiz_size.1 >> shift).max(1),
                    );
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, group, &[]);
                    pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
                }
            }
        }
        {
            let mut pass = rec.compute("cull");
            pass.set_pipeline(&self.cull_pipeline);
            pass.set_bind_group(0, &self.cull_group, &[]);
            pass.set_bind_group(1, &t.cull_hiz_group, &[]);
            pass.dispatch_workgroups(range.total().div_ceil(64), 1, 1);
        }
        {
            let mut pass = rec.compute("cover");
            if let Some(c) = cover {
                c.encode(&mut pass, &self.cover_pipelines, &self.frame_group);
            }
        }
        // The shader that draws a surface of `material` with its polygons' `marks`.
        #[cfg(feature = "natural-edges")]
        let round = self.surfaces.corner_radius() > 0.0;
        let shader_of = |material: u32, marks: Effects| {
            #[cfg(feature = "natural-edges")]
            let marks = if round { marks } else { marks.but(CORNERS) };
            self.only_object_shader
                .unwrap_or_else(|| ObjectShader::for_needs(materials.needs(material).and(marks)))
        };
        let draw = |pass: &mut wgpu::RenderPass<'_>, deferred: bool| {
            pass.set_bind_group(0, &self.frame_group, &[]);
            pass.set_bind_group(1, &self.scene_group, &[]);
            pass.set_bind_group(2, &material_group, &[]);
            pass.set_vertex_buffer(0, scene.vertices.buffer.slice(..));
            pass.set_index_buffer(scene.indices.buffer.slice(..), wgpu::IndexFormat::Uint32);
            let mut current = None;
            let mut sender = Sender::new(&scene.args, self.bulk_draws);
            for (k, b) in buckets.iter().enumerate() {
                // Translucent buckets are filled but drawn from the sorted list instead.
                if !deferred || !b.draw.pipeline.deferred() {
                    continue;
                }
                let shader = shader_of(b.draw.material, b.draw.marks);
                if current != Some((b.draw.pipeline, shader)) {
                    sender.end(pass);
                    current = Some((b.draw.pipeline, shader));
                    let objects = match b.draw.pipeline {
                        PipelineKind::Opaque => self.object_pipelines[0].get(shader as usize),
                        PipelineKind::TwoSided => self.object_pipelines[1].get(shader as usize),
                        _ => None,
                    };
                    let other = || self.pipelines.iter().find(|(k, _)| *k == b.draw.pipeline);
                    if let Some(p) = objects.or_else(|| other().map(|(_, p)| p)) {
                        pass.set_pipeline(p);
                    }
                }
                sender.add(pass, k as u64);
            }
            sender.end(pass);
            (sender.draws, sender.calls)
        };
        fn clear(
            v: &wgpu::TextureView,
            c: wgpu::Color,
        ) -> Option<wgpu::RenderPassColorAttachment<'_>> {
            Some(wgpu::RenderPassColorAttachment {
                view: v,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(c),
                    store: wgpu::StoreOp::Store,
                },
            })
        }
        let black = wgpu::Color::TRANSPARENT;
        let mut object_draws;
        {
            let mut pass = rec.render(
                "gbuffer",
                &[
                    clear(&t.views[T_ALBEDO], black),
                    clear(&t.views[T_NORMAL], black),
                    clear(&t.views[T_SURFACE], black),
                    clear(&t.views[T_MOTION], black),
                    clear(&t.views[T_IDS], black),
                    clear(&t.views[T_OBJECTS], black),
                ],
                Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.views[T_DEPTH],
                    // Cleared: the prepass drew all the ground, some of which the cull set
                    // leaves out (outside a doorway's rectangle).
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
            );
            object_draws = draw(&mut pass, true);
            if let Some(c) = cover {
                pass.set_bind_group(3, &c.draw_group, &[]);
                let mut current = None;
                for (k, &material) in (0u64..).zip(&c.materials) {
                    // A plant's polygons carry no marks (`vs_cover`).
                    let shader = shader_of(material, Effects::NONE);
                    if current != Some(shader) {
                        current = Some(shader);
                        if let Some(p) = self.cover_draw_pipelines.get(shader as usize) {
                            pass.set_pipeline(p);
                        }
                    }
                    pass.draw_indexed_indirect(&c.args, k * ARGS_SIZE);
                }
                c.draw_grass(
                    &mut pass,
                    &self.blade_draw_pipeline,
                    &self.flower_draw_pipeline,
                    &self.stone_draw_pipeline,
                );
            }
            if let (Some(far), true) = (view.far, view.outside) {
                far.draw(&mut pass, &self.frame_group, &material_group);
            }
            pass.set_pipeline(&self.sky_motion_pipeline);
            pass.set_bind_group(0, &self.frame_group, &[]);
            pass.draw(0..3, 0..1);
        }
        {
            let mut pass = rec.compute("shadow-cull");
            if self.cascades.is_some() || draw_shelter {
                pass.set_pipeline(&self.cull_pipeline);
                pass.set_bind_group(1, &t.cull_hiz_group, &[]);
                let (suns, last) = self.shadow_cull_groups.split_at(crate::shadows::CASCADES);
                if self.cascades.is_some() {
                    for (group, _) in suns.iter().zip(cascades_due).filter(|(_, due)| *due) {
                        pass.set_bind_group(0, group, &[]);
                        pass.dispatch_workgroups(range.total().div_ceil(64), 1, 1);
                    }
                }
                if let (Some(group), true) = (last.first(), draw_shelter) {
                    pass.set_bind_group(0, group, &[]);
                    pass.dispatch_workgroups(range.static_count.div_ceil(64), 1, 1);
                }
            }
        }
        {
            let atlas = self.shadow_atlas.create_view(&Default::default());
            // With every cascade due the atlas starts clear; else each due clears its own quarter.
            let whole = cascades_due.iter().all(|due| *due);
            let mut pass = rec.render(
                "shadows",
                &[],
                Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &atlas,
                    depth_ops: Some(wgpu::Operations {
                        load: if whole {
                            wgpu::LoadOp::Clear(1.0)
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
            );
            if self.cascades.is_some() {
                pass.set_bind_group(0, &self.frame_group, &[]);
                pass.set_bind_group(1, &self.scene_group, &[]);
                pass.set_bind_group(2, &material_group, &[]);
                pass.set_vertex_buffer(0, scene.vertices.buffer.slice(..));
                pass.set_index_buffer(scene.indices.buffer.slice(..), wgpu::IndexFormat::Uint32);
                #[allow(clippy::cast_precision_loss)]
                let half = (crate::shadows::ATLAS / 2) as f32;
                let n = buckets.len() as u64;
                let mut sender = Sender::new(&scene.shadow_args, self.bulk_draws);
                for (c, _) in (0u64..).zip(cascades_due).filter(|(_, due)| *due) {
                    #[allow(clippy::cast_precision_loss)]
                    let (x, y) = ((c & 1) as f32 * half, (c >> 1) as f32 * half);
                    pass.set_viewport(x, y, half, half, 0.0, 1.0);
                    if !whole {
                        pass.set_pipeline(&self.shadow_wipe_pipeline);
                        pass.draw(0..3, 0..1);
                    }
                    // Corners are rounded where the cascade is fine enough to show it.
                    #[cfg(feature = "natural-edges")]
                    let round = self
                        .cascades
                        .as_ref()
                        .and_then(|cs| cs.get(usize::try_from(c).unwrap_or(0)))
                        .is_some_and(|cascade| {
                            self.surfaces.corner_outline
                                && cascade.texel < self.surfaces.corner_radius()
                        });
                    let mut current = None;
                    for (k, b) in buckets.iter().enumerate() {
                        if !b.draw.pipeline.deferred() && b.draw.pipeline != PipelineKind::Ice {
                            continue;
                        }
                        // A draw no caster can fill.
                        let mark = self.caster_marks.get(b.mesh.0 as usize);
                        if self.skip_empty && mark.is_some_and(|m| m >> c & 1 == 0) {
                            continue;
                        }
                        let which = usize::from(b.draw.pipeline == PipelineKind::Terrain);
                        #[cfg(feature = "natural-edges")]
                        let which = if round && which == 0 && b.draw.marks.holds(CORNERS) {
                            2
                        } else {
                            which
                        };
                        if current != Some(which) {
                            sender.end(&mut pass);
                            current = Some(which);
                            pass.set_pipeline(&self.shadow_pipelines[which]);
                        }
                        sender.add(&mut pass, c * n + k as u64);
                    }
                    // The next cascade has its own viewport.
                    sender.end(&mut pass);
                }
                object_draws.0 += sender.draws;
                object_draws.1 += sender.calls;
            }
        }
        {
            // The shelter map; on a frame without it, or keeping the last, a texel stood in its
            // place.
            let (_, map, none) = self.weather.shelter_map();
            let mut pass = rec.render(
                "shelter",
                &[],
                Some(wgpu::RenderPassDepthStencilAttachment {
                    view: if draw_shelter { map } else { none },
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: if draw_shelter {
                            wgpu::StoreOp::Store
                        } else {
                            wgpu::StoreOp::Discard
                        },
                    }),
                    stencil_ops: None,
                }),
            );
            if draw_shelter {
                pass.set_pipeline(&self.shelter_pipeline);
                pass.set_bind_group(0, &self.frame_group, &[]);
                pass.set_bind_group(1, &self.scene_group, &[]);
                pass.set_bind_group(2, &material_group, &[]);
                pass.set_vertex_buffer(0, scene.vertices.buffer.slice(..));
                pass.set_index_buffer(scene.indices.buffer.slice(..), wgpu::IndexFormat::Uint32);
                let n = buckets.len() as u64;
                let c = crate::scene::SHADOW_LISTS - 1;
                let mut sender = Sender::new(&scene.shadow_args, self.bulk_draws);
                for (k, b) in buckets.iter().enumerate() {
                    // The ground is what the rain falls on, not what shelters it.
                    if !b.draw.pipeline.deferred() || b.draw.pipeline == PipelineKind::Terrain {
                        continue;
                    }
                    sender.add(&mut pass, c * n + k as u64);
                }
                sender.end(&mut pass);
                object_draws.0 += sender.draws;
                object_draws.1 += sender.calls;
            }
        }
        if draw_shelter {
            self.weather.encode_roofs(&mut rec.compute("roofs"));
        } else {
            rec.skip("roofs", PassKind::Compute);
        }
        {
            // The prints in the snow, stamped afresh.
            let drawn = self.trails.drawn();
            let mut pass = rec.render(
                "trails",
                &[Some(wgpu::RenderPassColorAttachment {
                    view: self.trails.view(),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: if drawn {
                            wgpu::StoreOp::Store
                        } else {
                            wgpu::StoreOp::Discard
                        },
                    },
                })],
                None,
            );
            self.trails.draw(&mut pass);
        }
        {
            let mut pass = rec.compute("clusters");
            if features & flags::LAMPS != 0 {
                pass.set_pipeline(&self.cluster_pipeline);
                pass.set_bind_group(0, &self.frame_group, &[]);
                pass.set_bind_group(1, &self.cluster_group, &[]);
                let tiles = cluster_tiles_for(width, height);
                pass.dispatch_workgroups(tiles.0, tiles.1, CLUSTER_SLICES);
            }
        }
        {
            let mut pass = rec.compute("lamp-shadows");
            #[cfg(feature = "natural-edges")]
            let tables = self
                .rays
                .instance_table
                .as_ref()
                .zip(self.rays.draws.as_ref());
            #[cfg(not(feature = "natural-edges"))]
            let tables = Some(());
            if let (true, Some((pipeline, layout)), Some(tlas), Some(tables)) = (
                lamp_rays_ready,
                self.ray_pipeline.as_ref(),
                self.rays.tlas(),
                tables,
            ) {
                #[cfg(feature = "natural-edges")]
                let (instances, draws) = tables;
                #[cfg(not(feature = "natural-edges"))]
                let () = tables;
                let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("lamp rays"),
                    layout,
                    entries: &[
                        self::view(0, &t.views[T_DEPTH]),
                        self::view(1, &t.views[T_NORMAL]),
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::AccelerationStructure(tlas),
                        },
                        self::view(3, &t.lamp_shadow),
                        entire(4, &self.lamp_buffer),
                        entire(5, &self.ray_slots),
                        #[cfg(feature = "natural-edges")]
                        entire(6, &scene.vertices.buffer),
                        #[cfg(feature = "natural-edges")]
                        entire(7, &scene.indices.buffer),
                        #[cfg(feature = "natural-edges")]
                        entire(8, instances),
                        #[cfg(feature = "natural-edges")]
                        entire(9, draws),
                    ],
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &self.frame_group, &[]);
                pass.set_bind_group(1, &group, &[]);
                pass.dispatch_workgroups(
                    width.div_ceil(2).div_ceil(8),
                    height.div_ceil(2).div_ceil(8),
                    1,
                );
            }
        }
        if ground_wets {
            let mut pass = rec.compute("wet ground");
            pass.set_pipeline(&self.wet_ground_pipeline);
            pass.set_bind_group(0, &self.frame_group, &[]);
            pass.set_bind_group(1, &t.wet_ground_group, &[]);
            pass.dispatch_workgroups(
                width.div_ceil(2).div_ceil(8),
                height.div_ceil(2).div_ceil(8),
                1,
            );
        } else {
            rec.skip("wet ground", PassKind::Compute);
        }
        {
            let mut pass = rec.compute("gtao");
            if features & flags::AO != 0 {
                pass.set_pipeline(&self.gtao_pipeline);
                pass.set_bind_group(0, &self.frame_group, &[]);
                pass.set_bind_group(1, &t.gtao_group, &[]);
                pass.dispatch_workgroups(
                    width.div_ceil(2).div_ceil(8),
                    height.div_ceil(2).div_ceil(8),
                    1,
                );
            }
        }
        for (name, pipeline, groups) in [
            ("ao gather", &self.ao_gather_pipeline, &t.ao_gather_groups),
            ("ao blur", &self.ao_blur_pipeline, &t.ao_blur_groups),
        ] {
            let mut pass = rec.compute(name);
            if features & flags::AO != 0 {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &self.frame_group, &[]);
                pass.set_bind_group(1, &groups[ao_slot], &[]);
                pass.dispatch_workgroups(
                    width.div_ceil(2).div_ceil(8),
                    height.div_ceil(2).div_ceil(8),
                    1,
                );
            }
        }
        // The probes' rays and the mirrors' share the world's structures and the probes.
        let probe_group = match (
            self.probe_pipeline.as_ref(),
            self.rays.tlas(),
            self.rays.instance_table.as_ref(),
            self.rays.draws.as_ref(),
        ) {
            (Some((_, layout)), Some(tlas), Some(table), Some(draws)) if probe_share > 0 => {
                Some(gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("probes"),
                    layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::AccelerationStructure(tlas),
                        },
                        entire(1, &self.probe_buffer),
                        entire(2, &scene.vertices.buffer),
                        entire(3, &scene.indices.buffer),
                        entire(4, table),
                        entire(5, draws),
                        entire(6, &self.probe_grid),
                        entire(7, &self.probe_lamps),
                    ],
                }))
            }
            _ => None,
        };
        {
            let mut pass = rec.compute("probes");
            if let (Some(group), Some((pipeline, _))) =
                (probe_group.as_ref(), self.probe_pipeline.as_ref())
            {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &self.frame_group, &[]);
                pass.set_bind_group(1, group, &[]);
                pass.set_bind_group(2, &material_group, &[]);
                let total = PROBE_DIMS.0 * PROBE_DIMS.1 * PROBE_DIMS.2;
                pass.dispatch_workgroups(total.div_ceil(probe_share) + PROBE_NEAR, 1, 1);
            }
        }
        {
            if features & flags::MIRROR_RAYS != 0 {
                let b: Vec<u8> = MIRROR_ARGS_RESET
                    .iter()
                    .flat_map(|w| w.to_le_bytes())
                    .collect();
                gpu.queue.write_buffer(&self.mirror_args, 0, &b);
            }
            let ready = features & flags::MIRROR_RAYS != 0;
            let groups = match (ready, probe_group.as_ref(), self.mirror_pipeline.as_ref()) {
                (true, Some(group), Some((find, pipeline, layout))) => {
                    let seen = |count: &wgpu::Buffer| {
                        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("mirror rays"),
                            layout,
                            entries: &[
                                self::view(0, &t.views[T_DEPTH]),
                                self::view(1, &t.views[T_NORMAL]),
                                self::view(2, &t.views[T_SURFACE]),
                                self::view(3, &t.views[T_IDS]),
                                self::view(4, &t.mirror_rays),
                                entire(5, &self.mirror_list),
                                entire(6, count),
                            ],
                        })
                    };
                    Some((
                        group,
                        find,
                        pipeline,
                        seen(&self.mirror_args),
                        seen(&self.mirror_found),
                    ))
                }
                _ => None,
            };
            {
                let mut pass = rec.compute("mirror find");
                if let Some((group, find, _, finding, _)) = groups.as_ref() {
                    pass.set_pipeline(find);
                    pass.set_bind_group(0, &self.frame_group, &[]);
                    pass.set_bind_group(1, *group, &[]);
                    pass.set_bind_group(2, &material_group, &[]);
                    pass.set_bind_group(3, finding, &[]);
                    pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
                }
            }
            if groups.is_some() {
                rec.encoder().copy_buffer_to_buffer(
                    &self.mirror_args,
                    0,
                    &self.mirror_found,
                    0,
                    16,
                );
            }
            let mut pass = rec.compute("mirror rays");
            if let Some((group, _, pipeline, _, tracing)) = groups.as_ref() {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &self.frame_group, &[]);
                pass.set_bind_group(1, *group, &[]);
                pass.set_bind_group(2, &material_group, &[]);
                pass.set_bind_group(3, tracing, &[]);
                pass.dispatch_workgroups_indirect(&self.mirror_args, 0);
            }
        }
        {
            let mut pass = rec.compute("ripples");
            if ripple_steps > 0 {
                self.water
                    .encode(&mut pass, &self.frame_group, ripple_steps);
            }
        }
        {
            let mut pass = rec.compute("clouds");
            if clouds_on {
                pass.set_bind_group(0, &self.frame_group, &[]);
                pass.set_bind_group(1, &t.clouds_group, &[]);
                pass.set_bind_group(2, &material_group, &[]);
                let (x, y) = (t.clouds_size.0.div_ceil(8), t.clouds_size.1.div_ceil(8));
                // The dome's slice and the frame's clouds read from it. The screen's own march
                // (`Clouds::pipeline`, `keep_pipeline`, `clouds_keep_group`) is retired: nothing
                // dispatches it.
                let rows = &self.atmosphere.cloud_rows;
                let sky = camera.pitch + 0.5 * camera.fov_y > crate::cloud_dome::NO_SKY;
                let eye = (camera.position.truncate(), self.world_origin, sky);
                self.cloud_dome.over_frames = self.clouds_over_frames;
                self.cloud_dome
                    .encode(gpu, &mut pass, rows, eye, self.clock, (x, y));
                pass.set_pipeline(&self.clouds.resolve_pipeline);
                pass.set_bind_group(1, &t.clouds_resolve_group, &[]);
                pass.dispatch_workgroups(x, y, 1);
                pass.set_pipeline(&self.clouds.shadow_pipeline);
                pass.set_bind_group(1, &t.clouds_group, &[]);
                let side = crate::clouds::SHADOW_SIZE.div_ceil(8);
                pass.dispatch_workgroups(side, side, 1);
            }
        }
        match (&self.lamps_pipelines, &t.lamps) {
            (Some([wet, dry, rooms]), Some((views, group))) if features & flags::LAMPS != 0 => {
                let mut pass = rec.render(
                    "lamp light",
                    &views.each_ref().map(|v| clear(v, wgpu::Color::TRANSPARENT)),
                    None,
                );
                pass.set_pipeline(rooms);
                pass.set_bind_group(0, &self.frame_group, &[]);
                pass.set_bind_group(1, group, &[]);
                pass.set_bind_group(2, &material_group, &[]);
                pass.set_bind_group(3, &t.light_group, &[]);
                pass.draw(0..3, 0..1);
                pass.set_pipeline(if ground_wets { wet } else { dry });
                pass.draw(0..3, 0..1);
            }
            _ => rec.skip("lamp light", PassKind::Render),
        }
        {
            // The reactive mask begins here, the drops' rings on wet ground marking it first.
            let mut pass = rec.render(
                "lighting",
                &[
                    clear(&t.views[T_HDR], black),
                    clear(&t.reactive_view, wgpu::Color::TRANSPARENT),
                ],
                None,
            );
            pass.set_pipeline(if ground_wets {
                &self.lighting_pipeline
            } else {
                &self.lighting_dry_pipeline
            });
            pass.set_bind_group(0, &self.frame_group, &[]);
            pass.set_bind_group(1, &t.lighting_groups[self.mirror_turn], &[]);
            pass.set_bind_group(2, &material_group, &[]);
            pass.set_bind_group(3, &t.light_group, &[]);
            pass.draw(0..3, 0..1);
        }
        if physical {
            let mut pass = rec.render(
                "mirrors",
                &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &t.views[T_HDR],
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    clear(
                        &t.mirror_history[self.mirror_turn],
                        wgpu::Color::TRANSPARENT,
                    ),
                ],
                None,
            );
            pass.set_pipeline(&self.mirrors_pipeline);
            pass.set_bind_group(0, &self.frame_group, &[]);
            pass.set_bind_group(1, &t.lighting_groups[self.mirror_turn], &[]);
            pass.set_bind_group(2, &material_group, &[]);
            pass.set_bind_group(3, &t.light_group, &[]);
            pass.draw(0..3, 0..1);
        } else {
            rec.skip("mirrors", PassKind::Render);
        }
        self.mirror_turn = 1 - self.mirror_turn;
        // The water reads this frame's picture, the mirrors next frame's lighting last frame's.
        if features & flags::WATER != 0 || puddles_on || physical {
            rec.encoder().copy_texture_to_texture(
                t.textures[T_HDR].as_image_copy(),
                t.scene.as_image_copy(),
                t.scene.size(),
            );
        }
        self.last_frame_ok = physical;
        let water_patches = features & flags::WATER != 0 && self.water.node_count > 0;
        if features & flags::WATER != 0 {
            // The water's own depth and its motion, the world's depth read beside it.
            let mut pass = rec.render(
                "water depth",
                &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.views[T_MOTION],
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.behind_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
            );
            if water_patches {
                pass.set_pipeline(&self.water_depth_pipeline);
                pass.set_bind_group(0, &self.frame_group, &[]);
                pass.set_bind_group(1, &t.water_depth_groups[self.water.current], &[]);
                pass.set_bind_group(2, &material_group, &[]);
                pass.set_bind_group(3, &t.light_group, &[]);
                self.water.draw(&mut pass);
            }
        } else {
            rec.skip("water depth", PassKind::Render);
        }
        if features & flags::WATER != 0 {
            let keep = |v| {
                Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })
            };
            // The water marks the reactive mask the lighting began.
            let mut pass = rec.render(
                "water",
                &[keep(&t.views[T_HDR]), keep(&t.reactive_view)],
                None,
            );
            if water_patches {
                pass.set_pipeline(&self.water_pipeline);
                pass.set_bind_group(0, &self.frame_group, &[]);
                pass.set_bind_group(1, &t.water_groups[self.water.current], &[]);
                pass.set_bind_group(2, &material_group, &[]);
                pass.set_bind_group(3, &t.light_group, &[]);
                pass.draw(0..3, 0..1);
            }
            if features & flags::WATER != 0
                && view.far.is_some_and(crate::far::FarTerrain::has_water)
            {
                pass.set_pipeline(&self.far_water_pipeline);
                pass.set_bind_group(0, &self.frame_group, &[]);
                pass.set_bind_group(1, &t.water_groups[self.water.current], &[]);
                pass.set_bind_group(2, &material_group, &[]);
                pass.set_bind_group(3, &t.light_group, &[]);
                pass.draw(0..3, 0..1);
            }
        } else {
            rec.skip("water", PassKind::Render);
        }
        if water_patches {
            let mut pass = rec.render(
                "water merge",
                &[],
                Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.views[T_DEPTH],
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
            );
            pass.set_pipeline(&self.water_merge_pipeline);
            pass.set_bind_group(0, &t.water_merge_group, &[]);
            pass.draw(0..3, 0..1);
        } else {
            rec.skip("water merge", PassKind::Render);
        }
        if puddles_on {
            let mut pass = rec.render(
                "puddles",
                &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.views[T_HDR],
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                None,
            );
            pass.set_pipeline(&self.puddle_pipeline);
            pass.set_bind_group(0, &self.frame_group, &[]);
            pass.set_bind_group(1, &t.water_groups[self.water.current], &[]);
            pass.set_bind_group(2, &material_group, &[]);
            pass.set_bind_group(3, &t.light_group, &[]);
            pass.draw(0..3, 0..1);
        } else {
            rec.skip("puddles", PassKind::Render);
        }
        // The ice reads the frame and the depth behind it, then writes its own depth; the
        // waterfalls read the frame behind them too.
        if ice_drawn || self.falls_drawn > 0 {
            rec.encoder().copy_texture_to_texture(
                t.textures[T_HDR].as_image_copy(),
                t.scene.as_image_copy(),
                t.scene.size(),
            );
            rec.encoder().copy_texture_to_texture(
                t.textures[T_DEPTH].as_image_copy(),
                t.depth_behind.as_image_copy(),
                t.depth_behind.size(),
            );
        }
        if ice_drawn {
            let mut pass = rec.render(
                "ice",
                &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &t.views[T_HDR],
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    // The vapour marks the reactive mask the water began.
                    Some(wgpu::RenderPassColorAttachment {
                        view: &t.reactive_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                ],
                Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.views[T_DEPTH],
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
            );
            draw(&mut pass, false);
            pass.set_bind_group(3, &t.ice_group, &[]);
            let mut see_now = None;
            for (k, (_, d, _)) in sorted.iter().enumerate() {
                if d.pipeline == PipelineKind::Ice {
                    // The record's index is the word's low 24 bits.
                    let see = materials
                        .material(d.material & 0x00FF_FFFF)
                        .is_some_and(|m| m.flags & crate::asset::material::flags::SEE_THROUGH != 0);
                    if see_now != Some(see) {
                        see_now = Some(see);
                        pass.set_pipeline(if see {
                            &self.see_through_pipeline
                        } else {
                            &self.ice_pipeline
                        });
                    }
                    let entry = sorted_base + u32::try_from(k).unwrap_or(0);
                    pass.draw_indexed(
                        d.first_index..d.first_index + d.index_count,
                        0,
                        entry..entry + 1,
                    );
                }
            }
            // A basin's water, then the jets falling into it.
            if pools_drawn {
                pass.set_pipeline(&self.pool_pipeline);
                for (k, (_, d, _)) in sorted.iter().enumerate() {
                    if d.pipeline == PipelineKind::Pool {
                        let entry = sorted_base + u32::try_from(k).unwrap_or(0);
                        pass.draw_indexed(
                            d.first_index..d.first_index + d.index_count,
                            0,
                            entry..entry + 1,
                        );
                    }
                }
            }
            if self.jets_drawn > 0 {
                if labelled {
                    pass.insert_debug_marker(&format!("jets x{}", self.jets_drawn));
                }
                pass.set_pipeline(&self.jet_pipeline);
                pass.draw(0..crate::fountains::JET_VERTICES, 0..self.jets_drawn);
            }
            // Liquid: each ball a card the merged surface is found on.
            if blobs.1 > 0 {
                if labelled {
                    pass.insert_debug_marker(&format!("liquid x{}", blobs.1));
                }
                pass.set_pipeline(&self.blob_pipeline);
                pass.draw(0..6, blobs.0..blobs.0 + blobs.1);
            }
            // Vapour: each ball a card, each body marched by the first ball the view crosses.
            // Out of order-independent blending it is sorted among the translucent.
            if self.oit && puffs.1 > 0 {
                if labelled {
                    pass.insert_debug_marker(&format!("vapor x{}", puffs.1));
                }
                pass.set_pipeline(&self.puff_pipeline);
                pass.draw(0..6, puffs.0..puffs.0 + puffs.1);
            }
        } else {
            rec.skip("ice", PassKind::Render);
        }
        if hazes.1 > 0 {
            // Heat haze, after the ice: each a card over its ball, bending a copy of the frame
            // taken now, so a crystal or ice body drawn with the ice stays behind it.
            rec.encoder().copy_texture_to_texture(
                t.textures[T_HDR].as_image_copy(),
                t.scene.as_image_copy(),
                t.scene.size(),
            );
            let mut pass = rec.render(
                "haze",
                &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &t.views[T_HDR],
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &t.reactive_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                ],
                Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.views[T_DEPTH],
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
            );
            if labelled {
                pass.insert_debug_marker(&format!("heat haze x{}", hazes.1));
            }
            pass.set_bind_group(0, &self.frame_group, &[]);
            pass.set_bind_group(1, &self.scene_group, &[]);
            pass.set_bind_group(2, &material_group, &[]);
            pass.set_bind_group(3, &t.ice_group, &[]);
            pass.set_pipeline(&self.haze_pipeline);
            pass.draw(0..6, hazes.0..hazes.0 + hazes.1);
        } else {
            rec.skip("haze", PassKind::Render);
        }
        // The balls' columns `from`..`to` and slot, as `vs_vapour` reads them.
        let soft_word = |g: usize| {
            let (from, to) = soft_draws[g];
            from | to << 12 | u32::try_from(g).unwrap_or(0) << 24
        };
        if soft_draws.is_empty() {
            rec.skip("vapor light", PassKind::Render);
        } else {
            let mut pass = rec.render(
                "vapor light",
                &[clear(&t.ball_light_view, wgpu::Color::TRANSPARENT)],
                None,
            );
            pass.set_bind_group(0, &self.frame_group, &[]);
            pass.set_bind_group(1, &self.scene_group, &[]);
            pass.set_bind_group(2, &material_group, &[]);
            pass.set_bind_group(3, &t.ball_light_group, &[]);
            pass.set_pipeline(&self.vapour_pipelines[0]);
            let columns = soft_draws.last().map_or(1, |d| d.1);
            pass.set_scissor_rect(0, 0, columns, crate::vapour::ROWS);
            pass.draw(0..3, 0..1);
            drop(pass);
            let mut pass = rec.render(
                "vapor half",
                &[clear(&t.vapour_view, wgpu::Color::BLACK)],
                None,
            );
            pass.set_bind_group(0, &self.frame_group, &[]);
            pass.set_bind_group(1, &self.scene_group, &[]);
            pass.set_bind_group(2, &material_group, &[]);
            pass.set_bind_group(3, &t.vapour_light_group, &[]);
            for (g, &(from, to)) in soft_draws.iter().enumerate() {
                let (x, y, w, h) = crate::vapour::slot(t.width, t.height, g);
                pass.set_viewport(x, y, w, h, 0.0, 1.0);
                let v = soft_word(g);
                if g >= soft_cards {
                    // A card a column, its slot above ([`crate::smoke_cards`]).
                    let slot = v & 0xFF00_0000;
                    pass.set_pipeline(&self.vapour_pipelines[3]);
                    pass.draw(0..6, slot | from..slot | to);
                } else {
                    let cards = steam_from[g];
                    if cards > from {
                        pass.set_pipeline(&self.vapour_pipelines[1]);
                        let v = from | cards << 12 | (v & 0xFF00_0000);
                        pass.draw(0..6, v..v + 1);
                    }
                    // A card a ball, by its column, over the group's sum ([`crate::puff_cards`]).
                    if let Some(pipeline) = self.puff_cards.as_ref().filter(|_| to > cards) {
                        pass.set_pipeline(pipeline);
                        pass.draw(0..6, cards..to);
                    }
                }
            }
        }
        if half_runs.is_empty() && soft_draws.is_empty() {
            rec.skip("vapor half", PassKind::Render);
        }
        if !half_runs.is_empty() {
            // The big vapour bodies, each marched at half size into its quarter (the rest cleared
            // to show nothing), then laid in from it in their place among the translucent.
            let mut pass = rec.render(
                "vapor half",
                &[clear(
                    &t.vapour_view,
                    wgpu::Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 1.0,
                    },
                )],
                None,
            );
            pass.set_bind_group(0, &self.frame_group, &[]);
            pass.set_bind_group(1, &self.scene_group, &[]);
            pass.set_bind_group(2, &material_group, &[]);
            pass.set_bind_group(3, &t.vapour_light_group, &[]);
            let (w, h) = (t.width.div_ceil(2).max(1), t.height.div_ceil(2).max(1));
            #[allow(clippy::cast_precision_loss)] // a frame's size
            for &(run, quarter) in &half_runs {
                let (first, count, _) = run;
                if let Some(p) = view.particles.filter(|_| labelled) {
                    pass.insert_debug_marker(&format!("half {}", p.run_label(run)));
                }
                let alone = view
                    .particles
                    .and_then(|p| self.puff_half_alone.get(usize::from(p.run_kind(run))))
                    .and_then(Option::as_ref);
                let Some(alone) = alone else {
                    continue;
                };
                pass.set_pipeline(alone);
                let (x, y) = crate::puffs::half_slot(t.width, t.height, quarter);
                pass.set_viewport(x as f32, y as f32, w as f32, h as f32, 0.0, 1.0);
                pass.draw(0..6, first..first + count);
            }
        }
        {
            // The picture (and the order-independent sum and revealage); the depth read-only, so
            // the lamps and the particles' soft edges read it beside the test.
            let oit = self.oit;
            let keep = |v| {
                Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })
            };
            let color = if oit {
                vec![
                    clear(&t.oit_views[2], wgpu::Color::TRANSPARENT),
                    clear(&t.oit_views[0], wgpu::Color::TRANSPARENT),
                    clear(&t.oit_views[1], wgpu::Color::WHITE),
                    clear(&t.added_view, wgpu::Color::TRANSPARENT),
                ]
            } else {
                vec![
                    keep(&t.views[T_HDR]),
                    keep(&t.reactive_view),
                    clear(&t.added_view, wgpu::Color::TRANSPARENT),
                ]
            };
            let mut pass = rec.render(
                "translucent",
                &color,
                Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.views[T_DEPTH],
                    depth_ops: None,
                    stencil_ops: None,
                }),
            );
            draw(&mut pass, false);
            pass.set_bind_group(3, &t.light_group, &[]);
            // Objects, runs of particles, vapour and the waterfalls' pieces merged far to near (in
            // any order under `oit`, the vapour drawn with the ice).
            let mut current: Option<(bool, bool, bool)> = None;
            let runs = if oit { &[] } else { puff_runs };
            let (mut i, mut j, mut r) = (0, 0, 0);
            let falls_drawn = self.falls_drawn as usize;
            let mut fall = 0;
            while i < sorted.len() || j < batches.len() || r < runs.len() {
                let o = sorted.get(i).map_or(f32::MIN, |s| s.2);
                let b = batches.get(j).map_or(f32::MIN, |b| b.distance);
                let v = runs.get(r).map_or(f32::MIN, |v| v.2);
                let vapour = r < runs.len() && v >= o && v >= b;
                let object = !vapour
                    && (j >= batches.len()
                        || (i < sorted.len() && sorted[i].2 >= batches[j].distance));
                if !oit {
                    let next = o.max(b).max(v);
                    let farther = crate::falls::drawn_before(
                        &view.fall_distances[..falls_drawn.min(view.fall_distances.len())],
                        fall,
                        next,
                    );
                    if farther > fall {
                        if labelled {
                            pass.insert_debug_marker(&format!("falls {fall}..{farther}"));
                        }
                        pass.set_pipeline(&self.fall_pipelines[0]);
                        pass.draw(
                            0..6,
                            u32::try_from(fall).unwrap_or(0)..u32::try_from(farther).unwrap_or(0),
                        );
                        fall = farther;
                        current = None;
                    }
                }
                if let Some(g) = soft_runs.get(r).copied().flatten().filter(|_| vapour) {
                    // Its whole group, in the place of the farthest.
                    if r == 0 || !soft_runs[..r].contains(&Some(g)) {
                        let laid = if g >= soft_cards { 4 } else { 2 };
                        pass.set_pipeline(&self.vapour_pipelines[laid]);
                        let v = soft_word(g);
                        pass.draw(0..6, v..v + 1);
                    }
                    // Dust's grains over its summed body, by its first ball and its group's slot.
                    if let (Some(grains), Some(p)) = (&self.dust_grains, view.particles) {
                        if p.run_kind(runs[r]) == crate::puffs::DUST {
                            pass.set_pipeline(grains);
                            let v = runs[r].0 | u32::try_from(g).unwrap_or(0) << 24;
                            pass.draw(0..6, v..v + 1);
                        }
                    }
                    r += 1;
                    current = None;
                    continue;
                }
                if vapour {
                    let (first, count, _) = runs[r];
                    if let Some(p) = view.particles.filter(|_| labelled) {
                        pass.insert_debug_marker(&p.run_label(runs[r]));
                    }
                    r += 1;
                    // Snow's light look: one card a body, by its first ball.
                    let light = view
                        .particles
                        .is_some_and(|p| crate::lobes::light(p.run_kind(runs[r - 1])));
                    if let Some(lobes) = self.lobes_pipeline.as_ref().filter(|_| light) {
                        pass.set_pipeline(lobes);
                        pass.draw(0..6, first..first + 1);
                        current = None;
                        continue;
                    }
                    let alone = view.particles.and_then(|p| {
                        // A crown as cards, where they are drawn ([`crate::smoke_cards`]); a fog
                        // where its kind is one ([`crate::fogs`]); dust and whirls as cards
                        // where `diagnose.txt` asks ([`crate::light_vapour`]).
                        let run = runs[r - 1];
                        let kind = p.run_kind(run);
                        match self.vapour_pipelines.get(5) {
                            Some(cards) if kind == crate::puffs::CROWN => Some(cards),
                            _ => self
                                .fog_pipelines
                                .get(usize::from(kind))
                                .and_then(Option::as_ref)
                                .filter(|_| crate::fogs::drawn(kind, self.effects))
                                .or_else(|| {
                                    self.puff_light
                                        .iter()
                                        .find(|(k, _)| {
                                            *k == kind && p.run_balls(run).len() == run.1 as usize
                                        })
                                        .map(|(_, light)| light)
                                })
                                .or_else(|| self.puff_sorted_alone.get(usize::from(kind))),
                        }
                    });
                    if let Some(alone) = alone {
                        let acid = view
                            .particles
                            .is_some_and(|p| p.run_kind(runs[r - 1]) == crate::puffs::ACID);
                        let cards = acid && crate::acid_cards::drawn(self.effects);
                        let vertices = crate::acid_cards::vertices(acid, cards);
                        pass.set_pipeline(if cards { &self.acid_cards } else { alone });
                        pass.draw(0..vertices, first..first + count);
                    }
                    current = None;
                    continue;
                }
                let (d, instances, card) = if object {
                    let entry = sorted_base + u32::try_from(i).unwrap_or(0);
                    i += 1;
                    (sorted[i - 1].1, entry..entry + 1, false)
                } else {
                    let b = batches[j];
                    j += 1;
                    (b.draw, b.first..b.first + b.count, b.card.is_some())
                };
                if object
                    && (d.pipeline == PipelineKind::Ice
                        || pools_on && d.pipeline == PipelineKind::Pool
                        || scene.is_pick_only(sorted[i - 1].0))
                {
                    continue;
                }
                // Out of the water pass, a basin's water is its picture, seen through.
                let d = if d.pipeline == PipelineKind::Pool {
                    crate::scene::Draw {
                        pipeline: PipelineKind::Translucent,
                        ..d
                    }
                } else {
                    d
                };
                // A particle's says how its corners are read, as its shader does either blend.
                let additive = d.pipeline == PipelineKind::Additive;
                let which = if object { additive } else { card };
                let web = d.pipeline == PipelineKind::Web;
                if web && !self.webs.on {
                    continue;
                }
                if current != Some((object, which, web)) {
                    current = Some((object, which, web));
                    let k = usize::from(which);
                    let p = match (object, oit) {
                        _ if web => Some(&self.web_pipelines[usize::from(oit)]),
                        (true, false) => self
                            .pipelines
                            .iter()
                            .find(|(kind, _)| *kind == d.pipeline)
                            .map(|(_, p)| p),
                        (true, true) => Some(&self.oit_pipelines[k]),
                        (false, false) => Some(&self.particle_pipelines[k]),
                        (false, true) => Some(&self.particle_oit_pipelines[k]),
                    };
                    if let Some(p) = p {
                        pass.set_pipeline(p);
                    }
                    if card {
                        pass.set_index_buffer(
                            self.card_indices.slice(..),
                            wgpu::IndexFormat::Uint16,
                        );
                    } else {
                        pass.set_index_buffer(
                            scene.indices.buffer.slice(..),
                            wgpu::IndexFormat::Uint32,
                        );
                    }
                }
                if labelled {
                    let what = if object { "object" } else { "particles" };
                    pass.insert_debug_marker(&format!(
                        "{what} material {:#X} x{}",
                        d.material,
                        instances.len()
                    ));
                }
                if card {
                    #[allow(clippy::cast_possible_truncation)] // 6
                    pass.draw_indexed(0..crate::particles::CARD_INDICES.len() as u32, 0, instances);
                } else {
                    pass.draw_indexed(d.first_index..d.first_index + d.index_count, 0, instances);
                }
            }
            // The waterfalls' pieces nearer than all of it.
            if fall < falls_drawn {
                if labelled {
                    pass.insert_debug_marker(&format!("falls {fall}..{falls_drawn}"));
                }
                pass.set_pipeline(&self.fall_pipelines[usize::from(oit)]);
                pass.draw(0..6, u32::try_from(fall).unwrap_or(0)..self.falls_drawn);
            }
            // The flames, added over all of it.
            if self.flames_drawn > 0 {
                if labelled {
                    pass.insert_debug_marker(&format!("flames x{}", self.flames_drawn));
                }
                pass.set_pipeline(&self.flame_pipelines[usize::from(oit)]);
                pass.draw(0..6, 0..self.fire_cards_from.min(self.flames_drawn));
                // The bodies of fire as cards, a hearth's sparks a quad each after its own.
                if self.fire_cards_from < self.flames_drawn {
                    pass.set_pipeline(&self.fire_card_pipelines[usize::from(oit)]);
                    pass.draw(
                        0..6 * (1 + crate::fire_cards::SPARKS),
                        self.fire_cards_from..self.flames_drawn,
                    );
                }
            }
            // The lightning's channels, added over it all ([`crate::bolts`]).
            if bolts.1 > 0 {
                if labelled {
                    pass.insert_debug_marker(&format!("lightning x{}", bolts.1));
                }
                pass.set_pipeline(&self.bolt_pipelines[usize::from(oit)]);
                pass.draw(0..6, bolts.0..bolts.0 + bolts.1);
            }
            // The fonts of energy's bursts, added ([`crate::surge`]).
            if surges.1 > 0 {
                pass.set_pipeline(&self.surge_pipelines[usize::from(oit)]);
                pass.draw(0..6, surges.0..surges.0 + surges.1);
            }
        }
        // The translucent objects the pick names, by their place in `sorted`.
        let picked: Vec<usize> = sorted
            .iter()
            .enumerate()
            .filter(|(_, (i, d, _))| {
                d.pipeline != PipelineKind::Web
                    && scene
                        .instance(*i)
                        .is_some_and(|inst| inst.object >= self.pick_from)
            })
            .map(|(k, _)| k)
            .collect();
        if picked.is_empty() {
            rec.skip("translucent objects", PassKind::Render);
        } else {
            // The translucent objects the pick names (far to near, so the nearest is left), as
            // retail's ray tests a part's polygons whatever their translucency.
            let mut pass = rec.render(
                "translucent objects",
                &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.views[T_OBJECTS],
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.views[T_DEPTH],
                    depth_ops: None,
                    stencil_ops: None,
                }),
            );
            draw(&mut pass, false);
            pass.set_bind_group(3, &t.light_group, &[]);
            pass.set_pipeline(&self.translucent_object_pipeline);
            for k in picked {
                let d = &sorted[k].1;
                let entry = sorted_base + u32::try_from(k).unwrap_or(0);
                pass.draw_indexed(
                    d.first_index..d.first_index + d.index_count,
                    0,
                    entry..entry + 1,
                );
            }
        }
        if self.oit {
            let mut pass = rec.render(
                "oit",
                &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.views[T_HDR],
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                None,
            );
            pass.set_pipeline(&self.oit_pipeline);
            pass.set_bind_group(0, &self.frame_group, &[]);
            pass.set_bind_group(1, &t.oit_group, &[]);
            pass.draw(0..3, 0..1);
        } else {
            rec.skip("oit", PassKind::Render);
        }
        if view.outside && !view.sealed && self.weather.falling() {
            // The drops mark the reactive mask, which the water began.
            let reactive = wgpu::LoadOp::Load;
            let mut pass = rec.render(
                "weather",
                &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &t.views[T_HDR],
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &t.reactive_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: reactive,
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                ],
                Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.views[T_DEPTH],
                    depth_ops: None,
                    stencil_ops: None,
                }),
            );
            self.weather.encode(
                gpu,
                &mut pass,
                &self.frame_group,
                self.clock,
                (width, height),
                view.eye_room,
            );
        } else {
            rec.skip("weather", PassKind::Render);
        }
        self.air.weather = self
            .weather
            .rain
            .max(self.weather.snow * (0.6 + 0.4 * self.weather.storminess()));
        let air = self.air.drawn(physical, view.sealed);
        if air {
            self.air.prepare(
                gpu,
                camera.near,
                camera.position.z,
                self.ambience.and_then(|a| a.mist()),
                self.mist_floor,
                view.eye_room.is_some() && self.cascades.is_none(),
            );
        } else {
            self.air.rest();
        }
        {
            let mut pass = rec.compute("air");
            if air {
                let atlas = self.shadow_atlas.create_view(&Default::default());
                self.air.encode_froxels(
                    gpu,
                    &mut pass,
                    &self.frame_group,
                    &atlas,
                    &self.shadow_cmp,
                    &t.views[T_DEPTH],
                );
            }
        }
        if air {
            let mut pass = rec.render(
                "air apply",
                &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.views[T_HDR],
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                None,
            );
            self.air
                .encode_apply(gpu, &mut pass, &self.frame_group, &t.views[T_DEPTH]);
        } else {
            rec.skip("air apply", PassKind::Render);
        }
        if faded_runs.is_empty() {
            rec.skip("faded depth", PassKind::Render);
            rec.skip("faded", PassKind::Render);
        } else {
            // Faded objects, over the air laid on what is behind them (they take their own): their
            // nearest layer's depth over the frame's, in the depth behind the ice (done with).
            rec.encoder().copy_texture_to_texture(
                t.textures[T_DEPTH].as_image_copy(),
                t.depth_behind.as_image_copy(),
                t.depth_behind.size(),
            );
            // And the frame behind them, which they are laid over as the screen shows it.
            rec.encoder().copy_texture_to_texture(
                t.textures[T_HDR].as_image_copy(),
                t.scene.as_image_copy(),
                t.scene.size(),
            );
            let layer = |load| {
                Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.behind_view,
                    depth_ops: Some(wgpu::Operations {
                        load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                })
            };
            {
                let mut pass = rec.render("faded depth", &[], layer(wgpu::LoadOp::Load));
                draw(&mut pass, false);
                pass.set_bind_group(3, &t.light_group, &[]);
                for (side, indices, entries) in &faded_runs {
                    pass.set_pipeline(&self.faded_depth_pipelines[*side]);
                    pass.draw_indexed(indices.clone(), 0, entries.clone());
                }
            }
            let keep = |v| {
                Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })
            };
            // Their objects into the objects target too, for the pick.
            let color = [
                keep(&t.views[T_HDR]),
                keep(&t.reactive_view),
                keep(&t.views[T_MOTION]),
                keep(&t.views[T_OBJECTS]),
            ];
            let mut pass = rec.render("faded", &color, layer(wgpu::LoadOp::Load));
            draw(&mut pass, false);
            pass.set_bind_group(3, &t.light_group, &[]);
            for (side, indices, entries) in &faded_runs {
                pass.set_pipeline(&self.faded_pipelines[*side]);
                pass.draw_indexed(indices.clone(), 0, entries.clone());
            }
        }
        {
            let mut pass = rec.compute("exposure");
            self.post.encode_exposure(&mut pass, &self.frame_group);
        }
        {
            let mut pass = rec.compute("bloom");
            if bloom > 0.0 {
                self.post.encode_bloom(&mut pass);
            }
        }
        {
            let ldr = t.ldr.create_view(&Default::default());
            let mut pass = rec.render("tonemap", &[clear(&ldr, wgpu::Color::BLACK)], None);
            pass.set_pipeline(&self.tonemap_pipeline);
            pass.set_bind_group(0, &self.frame_group, &[]);
            pass.set_bind_group(1, &t.tonemap_group, &[]);
            pass.draw(0..3, 0..1);
        }
        {
            // The interface's marks in the world, under it, against the world's depth.
            let marks = view
                .overlay
                .filter(|o| o.has_world() && self.ui.is_some())
                .and_then(|o| Some((o, o.view()?)));
            if let Some((o, target)) = marks {
                let mut pass = rec.render(
                    "world marks",
                    &[Some(wgpu::RenderPassColorAttachment {
                        view: target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    None,
                );
                #[allow(clippy::cast_precision_loss)]
                let scale = (
                    width as f32 / output_size.0.max(1) as f32,
                    height as f32 / output_size.1.max(1) as f32,
                );
                let depth = t.textures[T_DEPTH].create_view(&wgpu::TextureViewDescriptor {
                    aspect: wgpu::TextureAspect::DepthOnly,
                    ..Default::default()
                });
                o.draw_world(gpu, &mut pass, &depth, scale, camera.near);
            } else {
                rec.skip("world marks", PassKind::Render);
            }
        }
        self.temporal.record(
            gpu,
            &mut rec,
            how,
            &crate::temporal::Drawn {
                size: (width, height),
                ldr: &t.ldr,
                depth: &t.textures[T_DEPTH],
                motion: &t.textures[T_MOTION],
                ids: &t.textures[T_IDS],
                prev_ids: &t.prev_ids,
                reactive: &t.reactive,
                jitter,
                reproject,
                near: camera.near,
                far: camera.far,
                fov_y: camera.fov_y,
            },
            output,
            output_size,
            self.ui.as_ref(),
        );
        rec.finish();
        gpu.queue.submit([enc.finish()]);
        self.graph.submitted(gpu);
        self.object_draws = object_draws;
        Ok(())
    }

    /// Reads back the last frame's pass timings; `wait` blocks until they are in.
    pub fn collect_timings(&mut self, gpu: &Gpu, wait: bool) -> &[PassTiming] {
        self.graph.collect(gpu, wait);
        self.graph.timings()
    }

    /// The pass timings last read back ([`Self::collect_timings`]).
    #[must_use]
    pub fn timings(&self) -> &[PassTiming] {
        self.graph.timings()
    }

    /// The cull's pixel limit: a drawn pixel's angle at this view's drawn size times
    /// [`Self::lod_pixels`]; zero with no limit, or while every mesh is kept at its near level.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn pixel_limit(&self, camera: &Camera) -> f32 {
        if self.lod_pixels <= 0.0 || self.lod_bias <= 0.0 || self.internal.1 == 0 {
            return 0.0;
        }
        let tan = pyreal_primitives::num::math::tanf(camera.fov_y * 0.5);
        2.0 * tan / self.internal.1 as f32 * self.lod_pixels
    }

    /// The last timed frame's GPU time, first pass's start to last pass's end, ms.
    #[must_use]
    pub fn frame_span_ms(&self) -> f64 {
        self.graph.span_ms()
    }

    /// The frame graph's declaration.
    #[must_use]
    pub fn graph(&self) -> &GraphDecl {
        self.graph.decl()
    }

    /// What the cull pass kept last frame, read back (blocking).
    pub fn read_cull_stats(&self, gpu: &Gpu) -> CullStats {
        let b = gpu.read_buffer(&self.stats, 0, 16);
        let w = |i: usize| {
            b.get(i * 4..i * 4 + 4)
                .map_or(0, |c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        };
        CullStats {
            visible_instances: w(0),
            visible_triangles: w(1),
            occluded: w(2),
            degraded: w(3),
        }
    }

    /// Each cluster's lamp count and lamp list (indices into [`Self::lamps_drawn`]), read back
    /// (blocking): `x + y * tiles.0 + slice * tiles.0 * tiles.1`.
    pub fn read_clusters(&self, gpu: &Gpu) -> (Vec<u32>, Vec<Vec<u32>>) {
        let n = u64::from(self.cluster_tiles.0 * self.cluster_tiles.1 * CLUSTER_SLICES);
        let words = |b: Vec<u8>| -> Vec<u32> {
            b.as_chunks::<4>()
                .0
                .iter()
                .map(|c| u32::from_le_bytes(*c))
                .collect()
        };
        let spans = words(gpu.read_buffer(&self.cluster_counts, 0, (n * 2 + 1) * 4));
        let now = crate::lamps::MAX_FRAME_LAMPS as u64 * LAMP_NOW_SIZE;
        let all = words(gpu.read_buffer(&self.cluster_lamps, now, self.cluster_lamps.size() - now));
        spans[1..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[at, k]| (k, all[at as usize..(at + k) as usize].to_vec()))
            .unzip()
    }

    /// The object and depth under output pixel `at`, read into a fresh readback buffer by a
    /// submission of its own, and the eye ray's place there.
    fn copy_pick(&self, gpu: &Gpu, at: (u32, u32)) -> Option<PickCopy> {
        let t = self.targets.as_ref()?;
        let (ow, oh) = (self.output_size.0.max(1), self.output_size.1.max(1));
        let map = |v: u32, out: u32, size: u32| {
            u32::try_from(u64::from(v) * u64::from(size) / u64::from(out))
                .unwrap_or(0)
                .min(size.saturating_sub(1))
        };
        let (x, y) = (map(at.0, ow, t.width), map(at.1, oh, t.height));
        let words = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pick words"),
            size: 16,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let at_bytes: Vec<u8> = [x, y, 0, 0].iter().flat_map(|w| w.to_le_bytes()).collect();
        gpu.queue.write_buffer(&words, 0, &at_bytes);
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pick"),
            layout: &self.pick_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&t.views[T_OBJECTS]),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&t.views[T_DEPTH]),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: words.as_entire_binding(),
                },
            ],
        });
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pick"),
            size: 16,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("pick"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pick_pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        enc.copy_buffer_to_buffer(&words, 0, &buffer, 0, 16);
        gpu.queue.submit([enc.finish()]);
        #[allow(clippy::cast_precision_loss)] // target sizes are a few thousand
        let ndc = glam::Vec2::new(
            (x as f32 + 0.5) / t.width as f32 * 2.0 - 1.0,
            1.0 - (y as f32 + 0.5) / t.height as f32 * 2.0,
        );
        Some(PickCopy {
            buffer,
            ndc,
            view: self.pick_view,
        })
    }

    /// The object number and the drawn surface's distance in a mapped pick buffer.
    fn read_pick(copy: &PickCopy) -> Picked {
        let slice = copy.buffer.slice(..);
        let words = slice.get_mapped_range().ok().map(|v| {
            (
                u32::from_le_bytes([v[8], v[9], v[10], v[11]]),
                f32::from_le_bytes([v[12], v[13], v[14], v[15]]),
            )
        });
        copy.buffer.unmap();
        let Some((word, depth)) = words else {
            return Picked::default();
        };
        // Reverse Z: zero is the sky, as far as anything goes.
        let hit = copy.view.filter(|_| depth > 0.0).map(|(inverse, eye)| {
            let p = inverse * glam::Vec4::new(copy.ndc.x, copy.ndc.y, depth, 1.0);
            let p = p.truncate() / p.w;
            (p.distance(eye), p)
        });
        Picked {
            object: word.checked_sub(1),
            distance: hit.map(|h| h.0),
            point: hit.map(|h| h.1),
        }
    }

    /// The object (its number) under output pixel `at` last frame, `None` for the ground, the sky
    /// or a draw with no object. Reads one texel back (blocking).
    #[must_use]
    pub fn pick(&self, gpu: &Gpu, at: (u32, u32)) -> Option<u32> {
        self.pick_texel(gpu, at).object
    }

    /// The object and the drawn surface's distance under output pixel `at` last frame (blocking).
    #[must_use]
    pub fn pick_texel(&self, gpu: &Gpu, at: (u32, u32)) -> Picked {
        let Some(copy) = self.copy_pick(gpu, at) else {
            return Picked::default();
        };
        copy.buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        gpu.wait();
        Self::read_pick(&copy)
    }

    /// Whether a pick asked for is still on its way back.
    #[must_use]
    pub fn pick_in_flight(&self) -> bool {
        self.pick_pending.is_some()
    }

    /// Asks for the object under output pixel `at` in the last frame drawn, without waiting:
    /// [`Self::take_pick`] answers once the texel is back (a frame or so later). A request
    /// replaces one still on its way, which is then never answered ([`Self::pick_in_flight`]).
    pub fn request_pick(&mut self, gpu: &Gpu, at: (u32, u32)) {
        let Some(copy) = self.copy_pick(gpu, at) else {
            return;
        };
        let ready = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = std::sync::Arc::clone(&ready);
        copy.buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |r| {
                if r.is_ok() {
                    flag.store(true, std::sync::atomic::Ordering::Release);
                }
            });
        self.pick_pending = Some((copy, ready));
    }

    /// The answer to the last [`Self::request_pick`] once it is back. `None` while it is on its
    /// way or none was asked for.
    pub fn take_pick(&mut self, gpu: &Gpu) -> Option<Picked> {
        let ready = self.pick_pending.as_ref()?.1.clone();
        if !ready.load(std::sync::atomic::Ordering::Acquire) {
            let _ = gpu.device.poll(wgpu::PollType::Poll);
        }
        if !ready.load(std::sync::atomic::Ordering::Acquire) {
            return None;
        }
        let (copy, _) = self.pick_pending.take()?;
        Some(Self::read_pick(&copy))
    }

    /// The world's last picture, tone mapped and without the interface, at the drawn size.
    #[must_use]
    pub fn world_picture(&self) -> Option<&wgpu::Texture> {
        self.targets.as_ref().map(|t| &t.ldr)
    }

    /// The depth target, for a test that checks what was drawn.
    #[must_use]
    pub fn depth_texture(&self) -> Option<&wgpu::Texture> {
        self.targets.as_ref().and_then(|t| t.textures.get(T_DEPTH))
    }

    /// The material id of each pixel (`u32`), for a test that checks what was drawn.
    #[must_use]
    pub fn ids_texture(&self) -> Option<&wgpu::Texture> {
        self.targets.as_ref().and_then(|t| t.textures.get(T_IDS))
    }

    /// Each pixel's motion since last frame (two halves: x and y, in texture coordinates), for a
    /// test that checks what moved.
    #[must_use]
    pub fn motion_texture(&self) -> Option<&wgpu::Texture> {
        self.targets.as_ref().and_then(|t| t.textures.get(T_MOTION))
    }

    /// Each pixel's object plus one (`u32`, 0 none), for a test that checks what was drawn.
    #[must_use]
    pub fn objects_texture(&self) -> Option<&wgpu::Texture> {
        self.targets
            .as_ref()
            .and_then(|t| t.textures.get(T_OBJECTS))
    }

    /// Each pixel's normal (two halves: octahedral x and y), for a test that checks how a
    /// surface faces.
    #[must_use]
    pub fn normal_texture(&self) -> Option<&wgpu::Texture> {
        self.targets.as_ref().and_then(|t| t.textures.get(T_NORMAL))
    }
}

/// The cluster counts and lamp lists for `tiles` tiles.
fn cluster_buffers(device: &wgpu::Device, tiles: u32) -> (wgpu::Buffer, wgpu::Buffer) {
    let (counts, lamps) = cluster_bytes(tiles);
    let make = |label, size| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    };
    (make("cluster counts", counts), make("cluster lamps", lamps))
}
