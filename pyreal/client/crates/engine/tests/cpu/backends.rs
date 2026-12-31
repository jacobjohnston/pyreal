//! Every shader module translates for Vulkan (SPIR-V) and DX12 (HLSL at shader models 5.1 and
//! 6.0, or 6.5 with ray queries) as wgpu translates it on Linux and Windows, without a device.

use pyreal_engine::gpu::tables_by_reference;
use pyreal_engine::renderer::source;

#[path = "../../../../../../third_party/wgpu-hal/src/vulkan/demote.rs"]
mod demote;
#[path = "../../../../../../third_party/wgpu-hal/src/vulkan/non_uniform.rs"]
mod non_uniform;
#[path = "../../../../../../third_party/wgpu-hal/src/vulkan/records.rs"]
mod records;

fn modules() -> Vec<(&'static str, String)> {
    let [overlay, whole] = pyreal_engine::overlay::sources();
    let [tunnel, tunnel_post] = pyreal_engine::portal::sources();
    let [tunnel_light, tunnel_rings] = pyreal_engine::portal_light::sources();
    vec![
        ("cull", source::cull()),
        ("gbuffer", source::gbuffer()),
        ("forward", source::forward()),
        (
            "forward with the light liquid",
            pyreal_engine::blobs_light::with(&source::forward(), false),
        ),
        (
            "forward with the acid cards",
            pyreal_engine::acid_cards::with(&source::forward()),
        ),
        (
            "forward with the light liquid and the acid cards",
            pyreal_engine::acid_cards::with(&pyreal_engine::blobs_light::with(
                &source::forward(),
                false,
            )),
        ),
        ("lighting", source::lighting()),
        ("dry lighting", source::lighting_dry()),
        ("split lighting", source::split(true)),
        ("lamp light in rooms", source::lamps(false, true)),
        ("lamp light", source::lamps(true, false)),
        ("dry lamp light", source::lamps(false, false)),
        ("roofs", source::roofs()),
        ("wet ground", source::wet_ground()),
        ("tonemap", source::tonemap()),
        ("exposure", source::exposure()),
        ("bloom", source::bloom()),
        ("air_tables", source::air_tables()),
        ("shadow_cast", source::shadow_cast()),
        ("bulk check", pyreal_engine::bulk::check_source().to_owned()),
        ("clusters", source::clusters()),
        ("clusters by room", source::clusters_by_room()),
        ("lamp_rays", source::lamp_rays()),
        ("gtao", source::gtao()),
        ("ao_filter", source::ao_filter()),
        ("ao_blur", source::ao_blur()),
        ("clouds", source::clouds()),
        ("cloud_resolve", source::cloud_resolve()),
        ("cloud dome", pyreal_engine::cloud_dome::source()),
        ("probes", source::probes()),
        ("far", source::far()),
        ("hiz_first", source::hiz_first()),
        ("hiz_down", source::hiz_down()),
        ("water", source::water()),
        ("water merge", source::water_merge()),
        ("water_sim", source::water_sim()),
        ("cover", source::cover()),
        ("cover_draw", source::cover_draw()),
        ("oit", source::oit()),
        ("resolve", pyreal_engine::temporal::resolve_source()),
        ("composite", pyreal_engine::temporal::composite_source()),
        ("ui blur", pyreal_engine::frost::source().to_owned()),
        ("overlay", overlay.to_owned()),
        ("whole picture", whole.to_owned()),
        ("preview", pyreal_engine::preview::source()),
        ("preview fire", pyreal_engine::preview::fire_source()),
        ("preview crown", pyreal_engine::preview::crown_source()),
        ("air froxels", source::air_froxels()),
        ("air apply", source::air_apply()),
        ("light air gather", source::air_light_gather()),
        ("light air apply", source::air_light_apply()),
        ("precipitation", source::precipitation()),
        ("sky bolts", source::sky_bolts()),
        ("portal space", tunnel.to_owned()),
        ("portal space post", tunnel_post.to_owned()),
        ("portal space light", tunnel_light),
        ("portal space rings", tunnel_rings),
        ("portal lights", pyreal_engine::drift::source().to_owned()),
        (
            "trail map",
            include_str!("../../src/shaders/trail.wgsl").to_owned(),
        ),
    ]
}

/// An object and its distance card read their picture at one place in the shader: with a place each,
/// an RX 6800 faulted on the cover's plants (`cover_plants_do_not_lose_the_device` draws them).
#[test]
fn an_object_and_its_card_read_their_picture_at_one_place() {
    let wgsl = source::gbuffer();
    let body = |name: &str| {
        let from = wgsl.find(&format!("\nfn {name}(")).expect(name);
        let to = wgsl[from..].find("\n}").expect("its end") + from;
        &wgsl[from..to]
    };
    assert_eq!(body("impostor").matches("tex_base").count(), 0);
    let surface = body("object_surface");
    assert_eq!(surface.matches("pic_grad(m.tex_base").count(), 1);
    // The other is untextured stone's, which the cover leaves out (`cover_constants`).
    assert_eq!(surface.matches("(m.tex_base").count(), 2);
    assert_eq!(surface.matches("textures[m.tex_base]").count(), 0);
}

/// No shader squares with `pow`: its base may be negative, and a power of that is undefined in SPIR-V
/// and HLSL, where a driver may answer with not a number (`squared`).
#[test]
fn no_shader_squares_with_a_power() {
    use naga::{Expression, Literal, MathFunction};
    let mut found = Vec::new();
    for (name, wgsl) in modules() {
        let module = naga::front::wgsl::parse_str(&wgsl).expect(name);
        let functions = module.functions.iter().map(|(_, f)| f);
        for f in functions.chain(module.entry_points.iter().map(|e| &e.function)) {
            for (_, e) in f.expressions.iter() {
                let Expression::Math {
                    fun: MathFunction::Pow,
                    arg1: Some(power),
                    ..
                } = e
                else {
                    continue;
                };
                if matches!(f.expressions[*power], Expression::Literal(Literal::F32(p)) if p == 2.0)
                {
                    found.push(format!("{name}: {}", f.name.as_deref().unwrap_or("?")));
                }
            }
        }
    }
    assert!(
        found.is_empty(),
        "squared with `pow`:\n{}",
        found.join("\n")
    );
}

/// Each ray query is started once, outside any loop: Direct3D 12 never traces a query started a
/// second time (gfx-rs/wgpu#11156), so lamp shadows went missing there.
#[test]
fn no_ray_query_is_started_twice() {
    use naga::{Block, Expression, Function, RayQueryFunction, Statement};
    fn walk(f: &Function, block: &Block, in_loop: bool, starts: &mut Vec<(String, bool)>) {
        for s in block.iter() {
            match s {
                Statement::Block(b) => walk(f, b, in_loop, starts),
                Statement::If { accept, reject, .. } => {
                    walk(f, accept, in_loop, starts);
                    walk(f, reject, in_loop, starts);
                }
                Statement::Switch { cases, .. } => {
                    for c in cases {
                        walk(f, &c.body, in_loop, starts);
                    }
                }
                Statement::Loop {
                    body, continuing, ..
                } => {
                    walk(f, body, true, starts);
                    walk(f, continuing, true, starts);
                }
                Statement::RayQuery {
                    query,
                    fun: RayQueryFunction::Initialize { .. },
                } => {
                    let name = match f.expressions[*query] {
                        Expression::LocalVariable(v) => f.local_variables[v].name.clone(),
                        _ => None,
                    };
                    starts.push((name.unwrap_or_else(|| "?".into()), in_loop));
                }
                _ => {}
            }
        }
    }
    let mut failures = Vec::new();
    for (name, wgsl) in modules() {
        let module = naga::front::wgsl::parse_str(&wgsl).expect(name);
        let functions = module.functions.iter().map(|(_, f)| f);
        for f in functions.chain(module.entry_points.iter().map(|e| &e.function)) {
            let mut starts = Vec::new();
            walk(f, &f.body, false, &mut starts);
            let fname = f.name.as_deref().unwrap_or("?");
            for (q, in_loop) in &starts {
                if *in_loop || starts.iter().filter(|(o, _)| o == q).count() > 1 {
                    failures.push(format!("{name}: {fname}: `{q}`"));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "started more than once:\n{}",
        failures.join("\n")
    );
}

#[test]
fn every_module_translates_for_vulkan_and_dx12() {
    use naga::back::{hlsl, spv};
    use naga::valid::{Capabilities, ValidationFlags, Validator};
    let mut failures = Vec::new();
    for (name, wgsl) in modules() {
        let parsed = naga::front::wgsl::parse_str(&wgsl).expect(name);
        let parsed_info = Validator::new(ValidationFlags::all(), Capabilities::all())
            .validate(&parsed)
            .expect(name);
        // A module with overrides is translated as wgpu translates each of its pipelines: with
        // the overrides at their defaults, and with every one a pipeline sets to off.
        let mut settings = vec![naga::back::PipelineConstants::default()];
        if !parsed.overrides.is_empty() {
            let mut off = naga::back::PipelineConstants::default();
            for (_, o) in parsed.overrides.iter() {
                if let Some(n) = &o.name {
                    off.insert(n.clone(), 0.0);
                }
            }
            settings.push(off);
        }
        for constants in &settings {
            let (module, info) = naga::back::pipeline_constants::process_overrides(
                &parsed,
                &parsed_info,
                None,
                constants,
            )
            .expect(name);
            let (module, info) = (module.as_ref(), info.as_ref());
            let rays = wgsl.contains("wgpu_ray_query");
            let spv_opts = spv::Options {
                lang_version: if rays { (1, 4) } else { (1, 3) },
                ..Default::default()
            };
            if let Err(e) = spv::write_vec(module, info, &spv_opts, None) {
                failures.push(format!("{name}: SPIR-V: {e}"));
            }
            let models: &[hlsl::ShaderModel] = if rays {
                &[hlsl::ShaderModel::V6_5]
            } else {
                &[hlsl::ShaderModel::V5_1, hlsl::ShaderModel::V6_0]
            };
            for &sm in models {
                let opts = hlsl::Options {
                    shader_model: sm,
                    ..Default::default()
                };
                let pipe = hlsl::PipelineOptions::default();
                let mut out = String::new();
                let mut w = hlsl::Writer::new(&mut out, &opts, &pipe);
                if let Err(e) = w.write(module, info, None) {
                    failures.push(format!("{name}: HLSL {sm:?}: {e}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// On Vulkan a sampler's pair with a texture picked pixel by pixel must carry the texture's mark.
/// naga leaves it off, so wgpu-hal adds it; when this fails naga does it, and that change can go.
#[test]
fn a_texture_picked_by_the_pixel_stays_marked_with_its_sampler() {
    use naga::back::spv;
    use naga::valid::{Capabilities, ValidationFlags, Validator};
    let wgsl = source::gbuffer();
    let module = naga::front::wgsl::parse_str(&wgsl).expect("gbuffer");
    let info = Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&module)
        .expect("gbuffer");
    let none = naga::back::PipelineConstants::default();
    let (module, info) =
        naga::back::pipeline_constants::process_overrides(&module, &info, None, &none)
            .expect("gbuffer");
    let opts = spv::Options {
        lang_version: (1, 3),
        ..Default::default()
    };
    let mut words = spv::write_vec(&module, &info, &opts, None).expect("gbuffer");
    let before = words.len();
    let marked = non_uniform::mark_sampled_images(&mut words);
    assert!(marked > 0);
    assert_eq!(words.len(), before + marked * 3);
    assert_eq!(non_uniform::mark_sampled_images(&mut words), 0);
}

/// Records are split only on the GPUs seen to misread them (wgpu-hal's `records`), which its adapter
/// asks of Qualcomm's own driver alone.
#[test]
fn records_are_split_only_where_they_are_misread() {
    for name in [
        "Adreno (TM) 650",
        "Adreno (TM) 750",
        "Adreno (TM) 830",
        "Qualcomm(R) Adreno(TM) X1-85 GPU",
    ] {
        assert!(records::misread(name), "{name}");
    }
    for name in ["Adreno (TM) 740", "Adreno (TM) 730", "Adreno (TM) 840", "?"] {
        assert!(!records::misread(name), "{name}");
    }
}

/// On a GPU that misreads them no record is read whole from a buffer (wgpu-hal's `records`), which its driver
/// gets wrong: every load of one becomes loads of its members.
#[test]
fn no_record_is_read_whole_from_a_buffer_once_split() {
    use naga::back::spv;
    use naga::valid::{Capabilities, ValidationFlags, Validator};
    let mut all = 0;
    for (name, wgsl) in modules() {
        let module = naga::front::wgsl::parse_str(&wgsl).expect(name);
        let info = Validator::new(ValidationFlags::all(), Capabilities::all())
            .validate(&module)
            .expect(name);
        let none = naga::back::PipelineConstants::default();
        let (module, info) =
            naga::back::pipeline_constants::process_overrides(&module, &info, None, &none)
                .expect(name);
        let opts = spv::Options {
            lang_version: (1, 4),
            ..Default::default()
        };
        let mut words = spv::write_vec(&module, &info, &opts, None).expect(name);
        let before = words.len();
        let split = records::split_record_loads(&mut words);
        assert_eq!(split > 0, words.len() > before, "{name}");
        // Every instruction still ends where the next begins, and none is left to split.
        let mut at = 5;
        while at < words.len() {
            let len = (words[at] >> 16) as usize;
            assert!(len > 0, "{name}: an instruction of no length at {at}");
            at += len;
        }
        assert_eq!(at, words.len(), "{name}");
        assert_eq!(records::split_record_loads(&mut words), 0, "{name}");
        all += split;
    }
    assert!(
        all > 0,
        "naga reads records member by member itself: the change can go"
    );
}

/// On Vulkan every discard is a demotion (wgpu-hal's `demote`): naga's own stops the pixel at once,
/// and what the pixels beside it measure against it afterwards is garbage.
#[test]
fn no_discard_stops_a_pixel_on_vulkan() {
    use naga::back::spv;
    use naga::valid::{Capabilities, ValidationFlags, Validator};
    let opcodes = |words: &[u32], op: u32| {
        let (mut at, mut n) = (5, 0);
        while at < words.len() {
            n += usize::from(words[at] & 0xFFFF == op);
            at += (words[at] >> 16) as usize;
        }
        assert_eq!(at, words.len());
        n
    };
    let (mut all, mut failures) = (0, Vec::new());
    for (name, wgsl) in modules() {
        let module = naga::front::wgsl::parse_str(&wgsl).expect(name);
        let info = Validator::new(ValidationFlags::all(), Capabilities::all())
            .validate(&module)
            .expect(name);
        let none = naga::back::PipelineConstants::default();
        let (module, info) =
            naga::back::pipeline_constants::process_overrides(&module, &info, None, &none)
                .expect(name);
        let opts = spv::Options {
            lang_version: (1, 4),
            ..Default::default()
        };
        let mut words = spv::write_vec(&module, &info, &opts, None).expect(name);
        let kills = opcodes(&words, 252);
        let (turned, left) = demote::demote_kills(&mut words);
        assert_eq!(
            (turned + left, opcodes(&words, 252)),
            (kills, left),
            "{name}"
        );
        assert_eq!(opcodes(&words, 5380), turned, "{name}");
        all += kills;
        if left > 0 {
            failures.push(format!("{name}: {left} of {kills} stop the pixel"));
        }
    }
    assert!(
        all > 0,
        "naga no longer writes OpKill: wgpu-hal's demote can go"
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// On Vulkan no table is read as a constant at a varying index, which naga does by writing the
/// whole table into a temporary first (`tables_by_reference`), and every shader still translates.
#[test]
fn vulkan_reads_no_table_by_copying_it() {
    use naga::back::spv;
    use naga::valid::{Capabilities, ValidationFlags, Validator};
    use naga::Expression;
    // The name of the table each such read copies.
    let copied = |module: &naga::Module| -> Vec<String> {
        let entries = module.entry_points.iter().map(|e| &e.function);
        let functions = module.functions.iter().map(|(_, f)| f).chain(entries);
        let named = |f: &naga::Function, e: &Expression| match *e {
            Expression::Access { base, .. } => match f.expressions[base] {
                Expression::Constant(c)
                    if matches!(
                        module.types[module.constants[c].ty].inner,
                        naga::TypeInner::Array { .. }
                    ) =>
                {
                    Some(module.constants[c].name.clone())
                }
                _ => None,
            },
            _ => None,
        };
        functions
            .flat_map(|f| f.expressions.iter().filter_map(move |(_, e)| named(f, e)))
            .map(|n| n.unwrap_or_default())
            .collect()
    };
    let (mut before, mut failures) = (0, Vec::new());
    for (name, wgsl) in modules() {
        before += copied(&naga::front::wgsl::parse_str(&wgsl).expect(name)).len();
        let module = naga::front::wgsl::parse_str(&tables_by_reference(&wgsl)).expect(name);
        let left = copied(&module);
        if !left.is_empty() {
            failures.push(format!("{name}: {left:?}"));
        }
        let info = Validator::new(ValidationFlags::all(), Capabilities::all())
            .validate(&module)
            .expect(name);
        let none = naga::back::PipelineConstants::default();
        let (module, info) =
            naga::back::pipeline_constants::process_overrides(&module, &info, None, &none)
                .expect(name);
        let opts = spv::Options {
            lang_version: (1, 4),
            ..Default::default()
        };
        if let Err(e) = spv::write_vec(&module, &info, &opts, None) {
            failures.push(format!("{name}: {e}"));
        }
    }
    assert!(before > 0, "no shader reads a table");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
