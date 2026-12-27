//! A crowded frame's particles: draws joined, the farthest dropped past the most, and the volumes
//! past a crowd's budget summed in place of marched.

use glam::{Affine3A, Quat, Vec3};
use pyreal_engine::object_shaders::Effects;
use pyreal_engine::particles::{
    joined, move_joined, Batch, Drawn, Look, Particles, MAX_PARTICLES, PARTICLE_SIZE,
};
use pyreal_engine::puffs::{DUST, STEAM};
use pyreal_engine::scene::{Draw, PipelineKind};

fn batch(card: u32, pipeline: PipelineKind, first: u32, count: u32, distance: f32) -> Batch {
    Batch {
        draw: Draw {
            first_index: card * 6,
            index_count: 6,
            material: 0,
            pipeline,
            marks: Effects::default(),
        },
        first,
        count,
        distance,
    }
}

/// Each batch's card, first and count.
fn cards(batches: &[Batch]) -> Vec<(u32, u32, u32)> {
    batches
        .iter()
        .map(|b| (b.draw.first_index / 6, b.first, b.count))
        .collect()
}

#[test]
fn light_of_one_card_is_one_draw_and_laid_pictures_keep_their_order() {
    let glow = PipelineKind::Additive;
    let (out, from) = joined(
        &[
            batch(1, glow, 0, 2, 9.0),
            batch(2, glow, 2, 1, 8.0),
            batch(1, glow, 3, 3, 7.0),
        ],
        &mut [],
    );
    assert_eq!(cards(&out), [(1, 0, 5), (2, 5, 1)]);
    assert_eq!(from, [(0, 2), (3, 3), (2, 1)]);
    let laid = PipelineKind::Translucent;
    let (out, from) = joined(
        &[
            batch(1, laid, 0, 2, 9.0),
            batch(1, laid, 2, 1, 8.0),
            batch(2, laid, 3, 1, 7.0),
            batch(1, laid, 4, 1, 6.0),
        ],
        &mut [],
    );
    assert_eq!(cards(&out), [(1, 0, 3), (2, 3, 1), (1, 4, 1)]);
    assert_eq!(from, [(0, 2), (2, 1), (3, 1), (4, 1)]);
}

#[test]
fn nothing_is_joined_past_what_is_drawn_between() {
    let glow = PipelineKind::Additive;
    let run = [batch(1, glow, 0, 1, 9.0), batch(1, glow, 1, 1, 7.0)];
    assert_eq!(joined(&run, &mut [3.0, 12.0]).0.len(), 1);
    assert_eq!(joined(&run, &mut [3.0, 8.0, 12.0]).0.len(), 2);
    assert_eq!(joined(&run, &mut [7.0]).0.len(), 2);
}

#[test]
fn the_instances_move_with_their_draws() {
    let size = usize::try_from(PARTICLE_SIZE).expect("small");
    let mut bytes: Vec<u8> = (0..5u8).flat_map(|k| vec![k; size]).collect();
    move_joined(&mut bytes, &[(0, 1), (2, 2), (1, 1)]);
    let order: Vec<u8> = bytes.chunks(size).map(|c| c[0]).collect();
    // What the draws do not cover stays.
    assert_eq!(order, [0, 2, 3, 1, 4]);
}

fn ball(kind: u8, group: u32, distance: f32) -> Drawn {
    Drawn {
        sprite: 0x0100_0FC3,
        transform: Affine3A::from_scale_rotation_translation(
            Vec3::splat(2.0),
            Quat::IDENTITY,
            Vec3::new(0.0, distance, 0.0),
        ),
        alpha: 0.5,
        cell: 0,
        distance,
        light: false,
        look: Look::Puff(kind),
        age: 0.5,
        seed: 0,
        group,
    }
}

#[test]
fn past_the_most_particles_the_farthest_go() {
    #[allow(clippy::cast_precision_loss)] // a distance
    let mut p = Particles {
        external: (0..MAX_PARTICLES + 100)
            .map(|k| ball(STEAM, 1, 1.0 + k as f32 * 0.01))
            .collect(),
        ..Particles::default()
    };
    p.collect(Vec3::ZERO, &[], |_| true);
    assert_eq!(p.drawn.len(), MAX_PARTICLES);
    #[allow(clippy::cast_precision_loss)] // a distance
    let most = 1.0 + MAX_PARTICLES as f32 * 0.01;
    assert!(p.drawn.iter().all(|d| d.distance < most));
}

/// A frame of `bodies` of dust, 8 m off and 2 m apart, seen along them; each run's distance and
/// whether it is summed, and every ball drawn.
fn dust(view: bool, bodies: u32) -> (Vec<(f32, bool)>, u32) {
    #[allow(clippy::cast_precision_loss)] // a few
    let mut p = Particles {
        external: (0..bodies)
            .flat_map(|g| (0..6).map(move |_| ball(DUST, g, 8.0 + 2.0 * g as f32)))
            .collect(),
        crowd_view: view.then(|| {
            glam::Mat4::perspective_infinite_reverse_rh(1.0, 1.6, 0.1)
                * glam::Mat4::look_at_rh(Vec3::ZERO, Vec3::Y, Vec3::Z)
        }),
        ..Particles::default()
    };
    p.collect(Vec3::ZERO, &[], |_| true);
    let runs = p.puff_runs.clone();
    (
        runs.iter().map(|r| (r.2, p.run_eased(*r))).collect(),
        p.puffs.1,
    )
}

#[test]
fn a_crowds_farther_dust_is_summed_and_a_few_bodies_never_are() {
    assert!(dust(true, 2).0.iter().all(|r| !r.1));
    assert!(dust(false, 30).0.iter().all(|r| !r.1));
    let (runs, balls) = dust(true, 30);
    assert_eq!((runs.len(), balls), (30, 180), "every body is still drawn");
    let summed = runs.iter().filter(|r| r.1).count();
    assert!(summed > 0 && summed < 30, "{runs:?}");
    assert!(!runs[29].1, "the nearest is drawn whole");
}
