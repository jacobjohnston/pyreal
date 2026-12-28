//! Fogs (`pyreal_engine::fogs`): which kinds each Effects Method draws so, the one cloud fitted
//! to a body's balls, and its shader holding together a kind at a time.

use glam::Vec3;
use pyreal_engine::diagnose::Diagnose;
use pyreal_engine::effects::Method;
use pyreal_engine::fogs::{drawn_by, fit, light, mass, Ball, KINDS, RETIRED};
use pyreal_engine::puffs::{kinds, FUME, GAS, HAZE, KIND_NAMES, STEAM, WISP};
use pyreal_engine::renderer::source;

/// Haze and fume are fogs on every method, gas and wisps unless the method keeps their sum and
/// march, and `diagnose.txt` can force all four; no other kind is ever drawn so.
#[test]
fn each_method_draws_its_kinds_as_fogs() {
    assert_eq!(RETIRED, [HAZE, FUME]);
    for m in Method::ALL {
        assert!(drawn_by(HAZE, m, false) && drawn_by(FUME, m, false));
        assert_eq!(drawn_by(GAS, m, false), !m.marched());
        assert_eq!(drawn_by(WISP, m, false), !m.marched());
        assert!(KINDS.iter().all(|&k| drawn_by(k, m, true)));
        assert!(!drawn_by(STEAM, m, true));
    }
    assert!(!Diagnose::parse("").fogs);
    assert!(!Diagnose::parse("marched haze").fogs);
    let d = Diagnose::parse("Fogs");
    assert!(d.fogs);
    assert_eq!(d.words(), ["fogs"]);
    assert_eq!(KINDS, [HAZE, GAS, FUME, WISP]);
    let named: Vec<&str> = kinds()
        .filter(|&k| light(k))
        .map(|k| KIND_NAMES[usize::from(k)])
        .collect();
    assert_eq!(named, ["haze", "gas", "fume", "wisp"]);
    assert!(!light(STEAM));
}

fn ball(x: f32, z: f32, across: f32, up: f32, thick: f32) -> Ball {
    Ball {
        middle: Vec3::new(x, 0.0, z),
        across,
        up,
        thick,
    }
}

/// One ball's cloud is the ball, and no balls or weightless ones make none.
#[test]
fn one_balls_cloud_is_the_ball() {
    let b = ball(3.0, 1.0, 0.5, 0.2, 1.5);
    let f = fit(&[b]).expect("a cloud");
    assert!((f.middle - b.middle).length() < 1e-5);
    assert!((f.across - 0.5).abs() < 1e-5 && (f.up - 0.2).abs() < 1e-5);
    assert!((f.thick - 1.5).abs() < 1e-4);
    assert!(fit(&[]).is_none());
    assert!(fit(&[ball(0.0, 0.0, 1.0, 1.0, 0.0)]).is_none());
}

/// A body's cloud is as heavy as its balls together, stands at their middle by weight, and is
/// wider and taller than any of them where they stand apart.
#[test]
fn a_bodys_cloud_is_as_heavy_as_its_balls() {
    let balls = [
        ball(0.0, 0.0, 0.3, 0.3, 2.0),
        ball(1.0, 0.2, 0.6, 0.4, 0.8),
        ball(-0.5, 1.5, 1.0, 0.5, 0.3),
    ];
    let f = fit(&balls).expect("a cloud");
    let total: f32 = balls.iter().map(mass).sum();
    assert!((mass(&f) - total).abs() < 1e-4 * total);
    let middle = balls.iter().map(|b| b.middle * mass(b)).sum::<Vec3>() / total;
    assert!((f.middle - middle).length() < 1e-5);
    assert!(f.up > 0.5 && f.across > 0.6, "{f:?}");
    // Thinner than its thickest ball: the same weight in more room.
    assert!(f.thick < 2.0);
}

/// The forward module holds together with each of the kinds' own fog shader, and the shader
/// neither marches nor raises a number that may be negative to a power.
#[test]
fn each_kind_of_fog_has_a_shader_of_its_own() {
    let own = include_str!("../../src/shaders/fogs.wgsl");
    // The only powers: the sun's and the sky's colours, each held at nought or more first.
    assert_eq!(own.matches("pow(").count(), 2);
    assert!(!own.contains("puff_field") && !own.contains("puff_seen"));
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
        naga::back::pipeline_constants::process_overrides(
            &module,
            &info,
            Some((naga::ShaderStage::Fragment, "fs_fog")),
            &only,
        )
        .unwrap_or_else(|e| panic!("fs_fog for kind {kind}: {e:?}"));
    }
    let none = naga::back::PipelineConstants::default();
    naga::back::pipeline_constants::process_overrides(
        &module,
        &info,
        Some((naga::ShaderStage::Vertex, "vs_fog")),
        &none,
    )
    .expect("vs_fog");
}
