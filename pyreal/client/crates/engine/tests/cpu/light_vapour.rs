//! Light vapour ([`pyreal_engine::light_vapour`]): its closed form, and its shaders' pipelines.

use pyreal_engine::light_vapour::{run, thickness, KINDS};
use pyreal_engine::renderer::source;

/// A ball's thickness in closed form is its density summed along the view in small steps.
#[test]
fn a_balls_thickness_is_its_density_summed_along_the_view() {
    for (a, eye, wall) in [
        (1.0f32, -3.0f32, 99.0f32),
        (0.6, -3.0, 99.0),
        (1.0, 0.0, 99.0),
        (0.8, -0.3, 0.5),
        (0.5, -2.0, 1.6),
    ] {
        let h = a.sqrt();
        let (from, to) = (eye.max(-h), (eye + wall).min(h));
        let steps = 4000;
        #[allow(clippy::cast_precision_loss)] // a few thousand
        let summed: f32 = (0..steps)
            .map(|k| {
                let v = from + (to - from) * (k as f32 + 0.5) / steps as f32;
                (a - v * v) * (a - v * v) * (to - from) / steps as f32
            })
            .sum();
        assert!(
            (thickness(a, eye, wall) - summed).abs() < 1e-3,
            "{a} {eye} {wall}"
        );
    }
    // Through its middle, whole: 16/15 of its reach; from its middle out, half of that.
    assert!((thickness(1.0, -9.0, 99.0) - 16.0 / 15.0).abs() < 1e-5);
    assert!((thickness(1.0, 0.0, 99.0) - 8.0 / 15.0).abs() < 1e-5);
    assert_eq!(run(1.0, 0.0), 0.0);
}

/// Nothing of a ball the view misses, one behind the eye, or one behind the wall.
#[test]
fn a_ball_missed_or_hidden_is_not_drawn() {
    assert_eq!(thickness(0.0, -3.0, 99.0), 0.0);
    assert_eq!(thickness(-0.2, -3.0, 99.0), 0.0);
    assert_eq!(thickness(1.0, 1.5, 99.0), 0.0);
    assert_eq!(thickness(1.0, -3.0, 1.5), 0.0);
}

/// Each kind drawn as cards has a pipeline of its own, and the forward module holds together
/// with each.
#[test]
fn each_kind_drawn_as_cards_has_a_shader_of_its_own() {
    let wgsl = source::forward();
    let module = naga::front::wgsl::parse_str(&wgsl).expect("the forward module");
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .expect("valid");
    for kind in KINDS {
        let only: naga::back::PipelineConstants = [("PUFF_ONLY".to_owned(), f64::from(kind))]
            .into_iter()
            .collect();
        for (stage, entry) in [
            (naga::ShaderStage::Vertex, "vs_light_puff"),
            (naga::ShaderStage::Fragment, "fs_light_puff"),
        ] {
            naga::back::pipeline_constants::process_overrides(
                &module,
                &info,
                Some((stage, entry)),
                &only,
            )
            .unwrap_or_else(|e| panic!("{entry} for kind {kind}: {e:?}"));
        }
    } // Dust's grains over its summed body, and the summed pass told dust is its main look.
    let main: naga::back::PipelineConstants =
        [("VAPOUR_DUST_MAIN".to_owned(), 1.0)].into_iter().collect();
    for (stage, entry) in [
        (naga::ShaderStage::Vertex, "vs_dust_grains"),
        (naga::ShaderStage::Fragment, "fs_dust_grains"),
        (naga::ShaderStage::Fragment, "fs_vapour"),
    ] {
        naga::back::pipeline_constants::process_overrides(
            &module,
            &info,
            Some((stage, entry)),
            &main,
        )
        .unwrap_or_else(|e| panic!("{entry}: {e:?}"));
    }
}
