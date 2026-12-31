//! Every shader module parses and validates, without a device.

use pyreal_engine::materials::MAX_TEXTURES;
use pyreal_engine::renderer::source;

fn validate(name: &str, wgsl: &str) {
    let module = naga::front::wgsl::parse_str(wgsl)
        .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(wgsl)));
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("{name}: {e:?}"));
}

#[test]
fn every_module_validates() {
    validate("cull", &source::cull());
    validate("gbuffer", &source::gbuffer());
    validate("forward", &source::forward());
    let early = source::forward_early();
    assert!(early.contains("@early_depth_test(less_equal)\nfn fs_blob("));
    validate("forward with early depth", &early);
    validate(
        "forward with the acid cards",
        &pyreal_engine::acid_cards::with(&source::forward()),
    );
    for early in [false, true] {
        let light = pyreal_engine::blobs_light::with(&source::forward(), early);
        validate("forward with the light liquid", &light);
        // As the renderer builds it.
        let both = pyreal_engine::acid_cards::with(&light);
        validate("forward with the light liquid and the acid cards", &both);
    }
    validate("lighting", &source::lighting());
    validate("dry lighting", &source::lighting_dry());
    for rains in [true, false] {
        validate(
            &format!("split lighting, rains {rains}"),
            &source::split(rains),
        );
        for indoors in [true, false] {
            let lamps = source::lamps(rains, indoors);
            assert!(lamps.contains(&format!("let indoor = {indoors};")));
            assert!(lamps.contains("const LAMPS_ONLY: bool = true;"));
            assert!(lamps.contains("const SPLIT_LAMPS: bool = false;"));
            validate(
                &format!("lamp light, rains {rains}, indoors {indoors}"),
                &lamps,
            );
        }
    }
    validate("roofs", &source::roofs());
    validate("wet ground", &source::wet_ground());
    validate("tonemap", &source::tonemap());
    validate("exposure", &source::exposure());
    validate("bloom", &source::bloom());
    validate("air_tables", &source::air_tables());
    validate("shadow_cast", &source::shadow_cast());
    #[cfg(feature = "natural-edges")]
    for (entry, wgsl) in [
        ("less_equal)\nfn fs_corner(", source::gbuffer()),
        (
            "greater_equal)\nfn fs_shadow_corner(",
            source::shadow_cast(),
        ),
    ] {
        let early = source::corners_early(&wgsl);
        assert!(early.contains(&format!("@early_depth_test({entry}")));
        validate("corners with early depth", &early);
    }
    validate("clusters", &source::clusters());
    validate("clusters by room", &source::clusters_by_room());
    validate("lamp_rays", &source::lamp_rays());
    validate("gtao", &source::gtao());
    validate("clouds", &source::clouds());
    validate("cloud dome", &pyreal_engine::cloud_dome::source());
    validate("probes", &source::probes());
    validate("far", &source::far());
    validate("hiz_first", &source::hiz_first());
    validate("hiz_down", &source::hiz_down());
    validate("water", &source::water());
    validate("water merge", &source::water_merge());
    validate("water_sim", &source::water_sim());
    validate("cover", &source::cover());
    validate("cover_draw", &source::cover_draw());
    validate("oit", &source::oit());
    validate("resolve", &pyreal_engine::temporal::resolve_source());
    validate("composite", &pyreal_engine::temporal::composite_source());
    validate("ui blur", pyreal_engine::frost::source());
    let [overlay, whole] = pyreal_engine::overlay::sources();
    validate("overlay", overlay);
    validate("whole picture", whole);
    validate("preview", &pyreal_engine::preview::source());
    validate("preview fire", &pyreal_engine::preview::fire_source());
    validate("preview crown", &pyreal_engine::preview::crown_source());
    validate("air froxels", &source::air_froxels());
    validate("air apply", &source::air_apply());
    validate("light air gather", &source::air_light_gather());
    validate("light air apply", &source::air_light_apply());
    validate("precipitation", &source::precipitation());
    validate("sky bolts", &source::sky_bolts());
    validate("bulk check", pyreal_engine::bulk::check_source());
}

/// Nothing of the lamps' own pass is in the shaders of a GPU without one.
#[test]
fn only_a_split_gpus_shaders_hold_the_lamps_pass() {
    const PARTS: [&str; 6] = [
        "//@",
        "fs_lamps",
        "lamps_diffuse",
        "SPLIT_LAMPS",
        "LAMPS_ONLY",
        "min(l.rooms_count",
    ];
    let clusters = source::clusters();
    for wgsl in [
        &source::lighting(),
        &source::lighting_dry(),
        &source::forward(),
        &clusters,
    ] {
        for part in PARTS {
            assert!(!wgsl.contains(part), "{part}");
        }
    }
    assert!(!clusters.contains("lamp_enters") && !clusters.contains("world_lo"));
    let split = source::split(true);
    for part in &PARTS[1..] {
        assert!(split.contains(part), "{part}");
    }
    assert!(!split.contains("//@") && !source::clusters_by_room().contains("//@"));
}

/// The lamps have their own pass on the one GPU measured to need it, under Qualcomm's own driver.
#[test]
fn the_lamps_pass_is_an_adreno_750s_alone() {
    use pyreal_engine::renderer::slow_at_lamps;
    use wgpu::Backend::{Dx12, Gl, Metal, Vulkan};
    let own = "Qualcomm Technologies Inc. Adreno Vulkan Driver";
    let gpu = |name: &str, vendor, driver: &str, backend| wgpu::AdapterInfo {
        name: name.to_owned(),
        vendor,
        driver: driver.to_owned(),
        ..wgpu::AdapterInfo::new(wgpu::DeviceType::IntegratedGpu, backend)
    };
    assert!(slow_at_lamps(&gpu("Adreno (TM) 750", 0x5143, own, Vulkan)));
    for (name, vendor, driver, backend) in [
        ("Adreno (TM) 740", 0x5143, own, Vulkan),
        ("Adreno (TM) 830", 0x5143, own, Vulkan),
        ("Qualcomm(R) Adreno(TM) X1-85 GPU", 0x5143, own, Vulkan),
        (
            "Turnip Adreno (TM) 750",
            0x5143,
            "turnip Mesa driver",
            Vulkan,
        ),
        ("Adreno (TM) 750", 0x5143, own, Gl),
        (
            "Qualcomm(R) Adreno(TM) X1-85 GPU",
            0x5143,
            "31.0.170.0",
            Dx12,
        ),
        ("NVIDIA GeForce GTX 750 Ti", 0x10DE, "NVIDIA", Vulkan),
        (
            "Intel(R) Arc(TM) 140V GPU",
            0x8086,
            "Intel Corporation",
            Vulkan,
        ),
        ("Apple M4 Max", 0, "", Metal),
    ] {
        assert!(
            !slow_at_lamps(&gpu(name, vendor, driver, backend)),
            "{name}"
        );
    }
}

/// The particles' and translucency's entry points are in the forward module, and the frame
/// uniform's size is what the renderer writes.
#[test]
fn the_forward_module_draws_particles_both_ways() {
    let f = source::forward();
    for entry in [
        "fn vs_particle(",
        "fn fs_particle(",
        "fn fs_particle_oit(",
        "fn fs_translucent_oit(",
    ] {
        assert!(f.contains(entry), "{entry}");
    }
    let module = naga::front::wgsl::parse_str(&source::gbuffer()).expect("the G-buffer module");
    let frame = module
        .types
        .iter()
        .find(|(_, t)| t.name.as_deref() == Some("Frame"))
        .map(|(_, t)| t.inner.size(module.to_ctx()))
        .expect("the frame uniform");
    assert_eq!(u64::from(frame), pyreal_engine::renderer::FRAME_SIZE);
}

/// The binding array the shaders declare is the one the material table binds.
#[test]
fn the_texture_array_is_the_tables_size() {
    assert!(source::gbuffer().contains(&format!("binding_array<texture_2d<f32>, {MAX_TEXTURES}>")));
}

/// The ground's slope threshold the shader stands its pictures up at is the renderer's.
#[test]
fn the_shader_stands_steep_ground_up_at_the_renderers_slope() {
    use pyreal_engine::renderer::{TRIPLANAR_FROM, TRIPLANAR_WHOLE};
    let g = source::gbuffer();
    assert!(g.contains(&format!("const TRIPLANAR_FROM: f32 = {TRIPLANAR_FROM:?};")));
    assert!(g.contains(&format!(
        "const TRIPLANAR_WHOLE: f32 = {TRIPLANAR_WHOLE:?};"
    )));
    const { assert!(TRIPLANAR_WHOLE < TRIPLANAR_FROM && TRIPLANAR_FROM < 1.0) };
}

/// The shaders' roughness for each surface kind is the kind's own, in `SurfaceKind::ALL`'s order.
#[test]
fn the_shaders_know_each_kinds_roughness() {
    use pyreal_engine::asset::material::SurfaceKind;
    let rough = SurfaceKind::ALL
        .iter()
        .map(|k| format!("{:?}", k.roughness_metal().0))
        .collect::<Vec<_>>()
        .join(", ");
    let n = SurfaceKind::ALL.len();
    assert!(
        source::gbuffer().contains(&format!("const KIND_ROUGHNESS = array<f32, {n}>({rough});"))
    );
}

/// The shaders' wet share for each surface kind is the kind's own, in `SurfaceKind::ALL`'s order.
#[test]
fn the_shaders_know_each_kinds_wet_share() {
    use pyreal_engine::asset::material::SurfaceKind;
    let share = SurfaceKind::ALL
        .iter()
        .map(|k| format!("{:?}", k.wet_share()))
        .collect::<Vec<_>>()
        .join(", ");
    let n = SurfaceKind::ALL.len();
    assert!(source::lighting().contains(&format!("const KIND_WET = array<f32, {n}>({share});")));
}

/// The shaders take the lightning out of the sky's light as the renderer puts it in.
#[test]
fn the_shaders_know_the_lightnings_light() {
    use pyreal_engine::weather::{FLASH_HUE, FLASH_SKY};
    let lighting = source::lighting();
    assert!(lighting.contains(&format!("const FLASH_SKY: f32 = {FLASH_SKY:?};")));
    let [r, g, b] = FLASH_HUE.to_array();
    assert!(lighting.contains(&format!(
        "const FLASH_HUE: vec3<f32> = vec3<f32>({r:?}, {g:?}, {b:?});"
    )));
}

/// Only the lighting tells the lamps a surface is wet: outdoors nothing else mirrors them.
#[test]
fn only_the_lighting_wets_what_the_lamps_light() {
    assert!(source::lighting().contains("lamp_wet = film * lamp_day_share();"));
    // The forward module is the lamps' other reader: translucent surfaces, particles, falls.
    let forward = source::forward();
    assert!(forward.contains("var<private> lamp_wet"));
    assert!(
        !forward.contains("lamp_wet = "),
        "the forward module leaves the lamps dry"
    );
}

/// The teleport mark stays a few pixels wide however far off it is, and never smaller than a
/// person near by.
#[test]
fn the_teleport_mark_keeps_its_size_on_screen() {
    use pyreal_engine::renderer::tele_mark_sizes;
    let fov = 60f32.to_radians();
    let (ring, beam, tall) = tele_mark_sizes(2.0, fov, 1080);
    assert_eq!((ring, beam, tall), (1.2, 0.12, 6.0));
    let (near, _, _) = tele_mark_sizes(500.0, fov, 1080);
    let (far, far_beam, far_tall) = tele_mark_sizes(4000.0, fov, 1080);
    assert!((far / near - 8.0).abs() < 1e-3, "{near} {far}");
    let per_px = 4000.0 * 2.0 * pyreal_primitives::num::math::tanf(fov * 0.5) / 1080.0;
    assert!((far / per_px - 16.0).abs() < 1e-2 && (far_beam / per_px - 2.5).abs() < 1e-2);
    assert!(far_tall > 500.0, "{far_tall}");
}

/// A navigation mark keeps its radius near by and grows far off to stay a few pixels wide.
#[test]
fn a_navigation_mark_keeps_its_size_on_screen() {
    use pyreal_engine::renderer::{nav_mark_radius, NAV_MARK_PIXELS};
    let fov = 60f32.to_radians();
    assert!((nav_mark_radius(0.9, 5.0, fov, 1080) - 0.9).abs() < 1e-6);
    let far = nav_mark_radius(0.9, 3000.0, fov, 1080);
    let per_px = 3000.0 * 2.0 * pyreal_primitives::num::math::tanf(fov * 0.5) / 1080.0;
    assert!((far / per_px - NAV_MARK_PIXELS).abs() < 1e-2, "{far}");
}

/// The navigation marks go into the frame in their order with their flags, at most the frame's
/// number, and the tone map reads as many.
#[test]
fn the_navigation_marks_fill_the_frame_rows_the_tone_map_reads() {
    use pyreal_engine::renderer::{
        nav_glyph, NavMarkDraw, NavMarks, NAV_DASH, NAV_GROUP, NAV_MARKS,
    };
    let mut marks = NavMarks::default();
    let fov = 60f32.to_radians();
    assert_eq!(marks.frame_rows(glam::Vec3::ZERO, fov, 1080).0[0], 0);
    let jump = NavMarkDraw {
        at: glam::Vec3::new(3.0, 4.0, 5.0),
        radius: 1.0,
        colour: 0xFF00_FF00,
        glyph: nav_glyph::JUMP,
        heading: 1.5,
        next: true,
        joined: false,
        draped: false,
        along: 0.0,
        ring_weight: 0.0,
        trail_weight: 0.0,
    };
    assert!(marks.push(jump));
    assert!(marks.push(NavMarkDraw {
        joined: true,
        next: false,
        glyph: nav_glyph::PORTAL,
        ..jump
    }));
    assert!(marks.push(NavMarkDraw {
        joined: true,
        draped: true,
        // Two dashes and a quarter on.
        along: NAV_DASH * 2.25,
        next: false,
        glyph: nav_glyph::POINT,
        ..jump
    }));
    let (count, places, styles) = marks.frame_rows(glam::Vec3::new(3.0, 0.0, 5.0), fov, 1080);
    assert_eq!(count[0], 3);
    assert_eq!(places[0], [3.0, 4.0, 5.0, 1.0]);
    assert_eq!(
        styles[0],
        [0xFF00_FF00, nav_glyph::JUMP | 0x100, 1.5f32.to_bits(), 0]
    );
    assert_eq!(styles[1][1], nav_glyph::PORTAL | 0x200);
    assert_eq!(styles[2][1], nav_glyph::POINT | 0x200 | 0x400 | 64 << 16);
    assert_eq!(places[3], [0.0; 4], "nothing past those laid");
    while marks.push(jump) {}
    assert_eq!(marks.laid().len(), NAV_MARKS);
    marks.clear();
    assert!(marks.laid().is_empty());
    assert!(source::tonemap().contains(&format!("const NAV_MARKS: u32 = {NAV_MARKS}u;")));
    assert!(source::tonemap().contains("const NAV_DRAPED: u32 = 0x400u;"));
    assert!(source::tonemap().contains(&format!("const NAV_DASH: f32 = {NAV_DASH};")));
    assert!(source::gbuffer().contains(&format!("nav: array<vec4<f32>, {NAV_MARKS}>")));
    assert!(source::gbuffer().contains(&format!("nav_style: array<vec4<u32>, {NAV_MARKS}>")));
    let groups = NAV_MARKS / NAV_GROUP;
    assert!(source::gbuffer().contains(&format!("nav_groups: array<vec4<f32>, {groups}>")));
    assert!(source::tonemap().contains(&format!("const NAV_GROUP: u32 = {NAV_GROUP}u;")));
}

/// Every mark, and the trail to it from the group before, lies in its group's circle.
#[test]
fn the_navigation_marks_groups_hold_their_marks_and_trails() {
    use pyreal_engine::renderer::{NavMarkDraw, NavMarks, NAV_GROUP};
    let mut marks = NavMarks::default();
    for i in 0..NAV_GROUP * 2 + 3 {
        let along = i as f32;
        marks.push(NavMarkDraw {
            at: glam::Vec3::new(along * 9.0, (i % 5) as f32 * 7.0, along),
            radius: 0.5 + along * 0.1,
            joined: i != NAV_GROUP,
            ..NavMarkDraw::default()
        });
    }
    let (_, places, _) = marks.frame_rows(glam::Vec3::ZERO, 1.0, 1080);
    let groups = marks.groups(&places);
    let holds = |g: usize, i: usize| {
        let ([x, y, out, widest], p) = (groups[g], places[i]);
        glam::Vec2::new(p[0] - x, p[1] - y).length() <= out + 1e-3 && p[3] <= widest
    };
    for (i, m) in marks.laid().iter().enumerate() {
        assert!(holds(i / NAV_GROUP, i), "mark {i}");
        assert!(
            !m.joined || i == 0 || holds(i / NAV_GROUP, i - 1),
            "trail {i}"
        );
    }
    assert!(
        !holds(1, NAV_GROUP - 1),
        "no trail runs into the second group"
    );
    assert_eq!(groups[3], [0.0; 4]);
}

/// The cover's plants, the grass, its flowers and stones carry the ids bit the navigation marks
/// show through and not the bit of what moves, and the lighting looks a material up without either.
#[test]
fn the_grass_carries_the_id_bit_the_navigation_marks_show_through() {
    let draw = source::cover_draw();
    let id = |name: &str| -> u32 {
        let key = format!("const {name}: u32 = 0x");
        let at = draw.find(&key).expect(name) + key.len();
        u32::from_str_radix(&draw[at..at + 8], 16).expect(name)
    };
    let (growth, moves) = (id("ID_GROWTH"), id("ID_MOVES"));
    assert_eq!(id("ID_MATERIAL") & (growth | moves), 0);
    for name in ["BLADE_ID", "FLOWER_ID", "STONE_ID"] {
        assert_ne!(id(name) & growth, 0, "{name} lacks the bit");
        assert_eq!(id(name) & moves, 0, "{name} is drawn as what moves");
        assert_eq!(
            id(name) & !(growth | moves | id("ID_MATERIAL")),
            0,
            "{name} is lit as a rounded corner"
        );
    }
    assert!(source::gbuffer().contains("g.id |= select(0u, ID_MOVES, (bits & G_MOVES) != 0u);"));
    let resolve = pyreal_engine::temporal::resolve_source();
    assert!(resolve.contains(&format!("const MOVES: u32 = 0x{moves:08x}u;")));
    let at = draw.find("fn fs_cover(").expect("the cover's plants");
    let body = &draw[at..at + draw[at..].find("\n}").expect("its end")];
    assert!(
        body.contains("g.id |= ID_GROWTH;"),
        "the cover's plants lack the bit"
    );
    let lighting = source::lighting();
    assert_eq!(
        lighting
            .matches("materials[textureLoad(g_ids, px, 0).r]")
            .count(),
        0
    );
    assert_eq!(
        lighting
            .matches("materials[textureLoad(g_ids, px, 0).r & ID_MATERIAL]")
            .count(),
        5
    );
    assert!(source::tonemap().contains("(textureLoad(t_ids, px, 0).r & ID_GROWTH) != 0u"));
}

/// The land's passability fills the frame rows the tone map reads: its grid's place, its colours
/// and rim, each cell's word as the shader takes it apart, and the trap zones.
#[test]
fn the_land_shade_fills_the_frame_rows_the_tone_map_reads() {
    use pyreal_engine::renderer::{
        land_cell, land_kind, LandShade, LAND_FLOORS, LAND_SIDE, LAND_TRAPS,
    };
    let off = LandShade::default();
    assert_eq!(off.frame_rows().0[2], 0.0, "off draws nothing");
    assert_eq!(off.frame_rows().1[7], 0, "and no trap zones");
    let mut shade = LandShade {
        origin: glam::Vec2::new(-24.0, 48.0),
        colours: [0x6020_FF20, 0, 0x6020_20FF, 0x60FF_6000],
        outline: 0.8,
        dots: 1.5,
        on: true,
        trap: 0x60FF_40B0,
        trap_count: 2,
        floor_count: 3,
        ..LandShade::default()
    };
    shade.traps[1] = glam::Vec4::new(3.0, -4.0, -12.0, 1.87);
    shade.floors[2] = (
        glam::Vec3::new(10.0, -20.0, -6.0),
        glam::Vec3::new(20.0, -10.0, -5.5),
    );
    let word = land_cell(true, [land_kind::STEEP, land_kind::FLOOR], [0b101, 0b010]);
    assert_eq!(word, 1 | 3 << 1 | 1 << 4 | 0b101 << 7 | 0b010 << 10);
    shade.cells[5 * LAND_SIDE + 6] = word;
    let (place, colours, cells) = shade.frame_rows();
    #[allow(clippy::cast_precision_loss)]
    let side = LAND_SIDE as f32;
    assert_eq!(place, [-24.0, 48.0, 24.0, side]);
    assert_eq!(colours[2], 0x6020_20FF);
    assert_eq!(f32::from_bits(colours[4]), 0.8);
    assert_eq!(f32::from_bits(colours[5]), 1.5);
    assert_eq!((colours[6], colours[7]), (0x60FF_40B0, 2 | 3 << 16));
    assert_eq!(shade.trap_rows()[1], [3.0, -4.0, -12.0, 1.87]);
    let floors = shade.floor_rows();
    assert_eq!(
        (floors[4], floors[5]),
        ([10.0, -20.0, -6.0, 0.0], [20.0, -10.0, -5.5, 0.0])
    );
    shade.trap_count = LAND_TRAPS + 5;
    shade.floor_count = LAND_FLOORS + 5;
    #[allow(clippy::cast_possible_truncation)]
    let most = LAND_TRAPS as u32 | (LAND_FLOORS as u32) << 16;
    assert_eq!(shade.frame_rows().1[7], most, "never past the rows laid");
    let i = 5 * LAND_SIDE + 6;
    assert_eq!(cells[i / 4][i % 4], word);
    let tonemap = source::tonemap();
    assert!(tonemap.contains("let kind = (word >> (1u + 3u * t)) & 7u;"));
    assert!(tonemap.contains("let walls = (word >> (7u + 3u * t)) & 7u;"));
    assert!(tonemap.contains("let dots = bitcast<f32>(land_colour(5u));"));
    assert!(tonemap.contains(&format!("const LAND_STEEP: u32 = {}u;", land_kind::STEEP)));
    assert!(tonemap.contains("let colour = land_colour(6u);"));
    assert!(tonemap.contains(&format!(
        "let circles = min(counts & 0xFFFFu, {LAND_TRAPS}u);"
    )));
    assert!(tonemap.contains(&format!(
        "let n = circles + min(counts >> 16u, {LAND_FLOORS}u);"
    )));
    assert!(source::gbuffer().contains(&format!("passing_traps: array<vec4<f32>, {LAND_TRAPS}>")));
    assert!(source::gbuffer().contains(&format!(
        "passing_floors: array<vec4<f32>, {}>",
        LAND_FLOORS * 2
    )));
    assert!(source::gbuffer().contains(&format!(
        "passing_cells: array<vec4<u32>, {}>",
        LAND_SIDE * LAND_SIDE / 4
    )));
}

/// The dry day's lighting is the lighting with the rain's work left out.
#[test]
fn the_dry_lighting_leaves_the_rain_out() {
    let (wet, dry) = (source::lighting(), source::lighting_dry());
    assert!(wet.contains("const RAINS: bool = true;"));
    assert!(dry.contains("const RAINS: bool = false;"));
    assert!(wet.contains("if (RAINS && (frame.jitter.z > 0.0 || frame.rain.w > 0.0))"));
}

/// The object shader reads a brew as `MaterialRecord::brews` does, so a face is never one.
#[test]
fn the_shader_never_brews_a_face() {
    assert!(source::gbuffer()
        .contains("(m.views & VIEWS_BREW) != 0u && (m.flags & (M_IMPOSTOR | M_FACE)) == 0u"));
}

/// `shade`'s kinds (a baked shade from 0, a ground's copy from 2, a flipped copy from 4, an
/// overlay from 6) are told apart mid-gap, so a bare overlay interpolated a hair under 6 stays bare.
#[test]
fn the_shade_kinds_are_told_apart_mid_gap() {
    let g = source::gbuffer();
    for c in [
        "SHADE_COPY: f32 = 1.5",
        "SHADE_FLIP: f32 = 3.5",
        "SHADE_OVERLAY: f32 = 5.5",
    ] {
        assert!(g.contains(&format!("const {c};")), "{c}");
    }
    for edge in [
        "shade >= 2.0",
        "shade >= 4.0",
        "shade >= 6.0",
        "shade < 2.0",
    ] {
        assert!(!g.contains(edge), "{edge}");
    }
}

/// A Water Golem's glow stays under white where a glow is drawn brightest (a dark room), and
/// thins to a ball's rim, so its water still shows its shading there.
#[test]
fn the_waters_glow_leaves_room_for_its_shading() {
    let f = source::forward();
    let after = |key: &str| {
        let at = f.find(key).unwrap_or_else(|| panic!("{key}")) + key.len();
        let end = f[at..].find([',', ')', ';']).unwrap();
        f[at..at + end].trim().parse::<f32>().unwrap()
    };
    let most = after("const GLOW_SCREEN: vec2<f32> = vec2<f32>(1.6,");
    let glow = after("const BLOB_WATER_LUMINOSITY: f32 =");
    assert!(
        glow * most < 0.6,
        "the glow at its brightest: {}",
        glow * most
    );
    assert!(f.contains("let deep = min(2.0 * radius * cos_v, thick);"));
    assert!(f.contains("(1.0 - exp(-BLOB_WATER_FILL * deep))"));
}
