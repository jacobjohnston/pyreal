//! Snow's light look (`pyreal_engine::lobes`): what it takes, what its shader gathers, and that a
//! crowd of snow is never held to the vapour's budget.

use glam::{Affine3A, Quat, Vec3};
use pyreal_engine::lobes::{light, pictured};
use pyreal_engine::particles::{Drawn, Look, Particles};
use pyreal_engine::puffs::{kinds, DUST, FROST, SNOW};
use pyreal_engine::renderer::source;

/// Snow alone is drawn light, and frost alone stays retail's pictures.
#[test]
fn snow_is_drawn_light_and_a_crystals_stars_stay_pictures() {
    assert_eq!(kinds().filter(|&k| light(k)).collect::<Vec<_>>(), [SNOW]);
    assert_eq!(
        kinds().filter(|&k| pictured(k)).collect::<Vec<_>>(),
        [FROST]
    );
}

/// The light look has its own entry points in the forward shader, and loops over its lobes alone
/// in a pixel: never over the body's balls.
#[test]
fn a_pixel_of_the_light_look_never_loops_over_the_balls() {
    let forward = source::forward();
    assert!(forward.contains("fn vs_lobes(") && forward.contains("fn fs_lobes("));
    let pixel = &forward[forward.find("fn fs_lobes(").expect("its fragment stage")..];
    assert!(!pixel.contains("puff_ball(") && !pixel.contains("puff_weight("));
    assert!(pixel.contains("l < LOBES") && forward.contains("const LOBES: u32 = 3u;"));
}

/// How many of `bodies` bodies of `kind`, 8 m off and 2 m apart, a crowded frame sums.
fn summed(kind: u8, bodies: u32) -> usize {
    #[allow(clippy::cast_precision_loss)] // a few
    let ball = |group: u32| Drawn {
        sprite: 0x0100_0FC3,
        transform: Affine3A::from_scale_rotation_translation(
            Vec3::splat(2.0),
            Quat::IDENTITY,
            Vec3::new(0.0, 8.0 + 2.0 * group as f32, 0.0),
        ),
        alpha: 0.5,
        cell: 0,
        distance: 8.0 + 2.0 * group as f32,
        light: false,
        look: Look::Puff(kind),
        age: 0.5,
        seed: 0,
        group,
    };
    let mut p = Particles {
        external: (0..bodies)
            .flat_map(|g| (0..6).map(move |_| ball(g)))
            .collect(),
        crowd_view: Some(
            glam::Mat4::perspective_infinite_reverse_rh(1.0, 1.6, 0.1)
                * glam::Mat4::look_at_rh(Vec3::ZERO, Vec3::Y, Vec3::Z),
        ),
        ..Particles::default()
    };
    p.collect(Vec3::ZERO, &[], |_| true);
    assert_eq!(p.puff_runs.len(), bodies as usize);
    p.puff_runs.iter().filter(|r| p.run_eased(**r)).count()
}

/// A crowd that sums its farther dust sums none of its snow.
#[test]
fn a_crowd_of_snow_is_never_summed() {
    assert!(summed(DUST, 30) > 0);
    assert_eq!(summed(SNOW, 30), 0);
}
