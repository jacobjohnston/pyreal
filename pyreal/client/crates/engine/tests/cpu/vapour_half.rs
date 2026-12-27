//! A body of vapour is marched over the rectangle round its balls' outlines, and the bodies that
//! cover much of a large frame are marched at half size, each in its own quarter.

use glam::{Affine3A, Vec3};
use pyreal_engine::particles::{mark_halves, Drawn, Look, Particles, PARTICLE_SIZE};
use pyreal_engine::puffs::{
    half_bodies, half_size, half_slot, screen_share, ACID, DUST, GAS, HALF_BODIES, HALF_COLUMNS,
    HALF_FROM, HALF_PIXELS, HALF_SHIFT, OUTLINE_WIDEN, SMOKE, SNOW, STEAM, VORTEX, WISP,
};
use pyreal_engine::puffs::{marched_alone, KIND_NAMES, MARCHED_ALONE};
use pyreal_engine::renderer::source;
use pyreal_engine::Camera;
use pyreal_primitives::num::math;

/// A camera at the origin looking north, a square frame, 90 degrees across.
fn view() -> glam::Mat4 {
    Camera {
        fov_y: 90f32.to_radians(),
        ..Camera::default()
    }
    .view_projection(1.0)
}

const FRAME: u32 = 3840 * 2160;

#[test]
fn a_bodys_rectangle_holds_its_balls_outline_and_little_more() {
    let vp = view();
    // A ball straight ahead: its outline is a circle tan(a) across, a its angle from the eye, the
    // rectangle the octagon round it.
    for (d, r) in [(10.0f32, 1.0f32), (4.0, 2.0), (30.0, 0.5)] {
        let share = screen_share(&[(Vec3::new(0.0, d, 0.0), r)], Vec3::ZERO, vp);
        let half = math::tanf(math::asinf(r / d));
        assert!(
            share >= half * half,
            "{d} m off, {r} m: {share} holds the ball's {}",
            half * half
        );
        let octagon = half * OUTLINE_WIDEN;
        assert!(
            (share - octagon * octagon).abs() < 1e-3 * octagon * octagon + 1e-6,
            "{d} m off, {r} m: {share} against {}",
            octagon * octagon
        );
    }
    // A ball round the eye, or one whose outline reaches behind it, covers all; one behind none.
    assert!((screen_share(&[(Vec3::new(0.0, 1.0, 0.0), 2.0)], Vec3::ZERO, vp) - 1.0).abs() < 1e-6);
    assert!((screen_share(&[(Vec3::new(3.0, 0.5, 0.0), 2.9)], Vec3::ZERO, vp) - 1.0).abs() < 1e-6);
    assert!(screen_share(&[(Vec3::new(0.0, -10.0, 0.0), 1.0)], Vec3::ZERO, vp) < 1e-6);
    // Two balls apart: the rectangle round both.
    let left = screen_share(&[(Vec3::new(-3.0, 10.0, 0.0), 1.0)], Vec3::ZERO, vp);
    let both = screen_share(
        &[
            (Vec3::new(-3.0, 10.0, 0.0), 1.0),
            (Vec3::new(3.0, 10.0, 0.0), 1.0),
        ],
        Vec3::ZERO,
        vp,
    );
    assert!(both > 2.0 * left, "{both} against {left}");
}

#[test]
fn the_widest_soft_bodies_of_a_large_frame_are_marched_at_half_size() {
    let vp = view();
    let near = |d: f32| vec![(Vec3::new(0.0, d, 0.0), 1.5)];
    let bodies = vec![
        (GAS, near(30.0)),
        (GAS, near(3.0)),
        (STEAM, near(4.0)),
        (ACID, near(2.0)),
        (SNOW, near(2.0)),
        (WISP, near(2.0)),
        (GAS, near(5.0)),
        (GAS, near(6.0)),
        (GAS, near(2.5)),
        (DUST, near(2.0)),
        (VORTEX, near(2.0)),
        (SMOKE, near(3.5)),
        // A body a strike lights (the renderer's mark).
        (u8::MAX, near(1.8)),
    ];
    let picked = half_bodies(&bodies, Vec3::ZERO, vp, FRAME);
    // The six near gas, steam and smoke bodies are wide, nearest first, each its own slot. Acid,
    // snow, wisps, dust, a whirl and a struck body never; the far body is narrow.
    assert_eq!(
        picked,
        vec![(8, 0), (1, 1), (11, 2), (2, 3), (6, 4), (7, 5)]
    );
    // Of many wide bodies, the widest as many as there are slots.
    let many: Vec<_> = (0..20).map(|k| (GAS, near(2.0 + 0.1 * k as f32))).collect();
    let picked = half_bodies(&many, Vec3::ZERO, vp, FRAME);
    assert_eq!(picked.len(), HALF_BODIES);
    assert!(picked
        .iter()
        .enumerate()
        .all(|(k, &(i, slot))| i == k && slot as usize == k));
    assert!(screen_share(&bodies[0].1, Vec3::ZERO, vp) < HALF_FROM);
    assert!(screen_share(&bodies[7].1, Vec3::ZERO, vp) >= HALF_FROM);
    // A smaller frame marches them all whole.
    assert!(half_bodies(&bodies, Vec3::ZERO, vp, HALF_PIXELS - 1).is_empty());
    // Slots half the frame, rounded up, in rows of four.
    assert_eq!(half_size(3840, 2160), (1920 * HALF_COLUMNS, 1080 * 2));
    assert_eq!(half_size(2561, 1441), (1281 * HALF_COLUMNS, 721 * 2));
    assert_eq!(half_slot(3840, 2160, 0), (0, 0));
    assert_eq!(half_slot(3840, 2160, 5), (1920, 1080));
}

fn ball(group: u32, at: f32, scale: f32) -> Drawn {
    Drawn {
        sprite: 0x0100_0FF9,
        transform: Affine3A::from_scale_rotation_translation(
            Vec3::splat(scale),
            glam::Quat::IDENTITY,
            Vec3::new(0.0, at, 0.0),
        ),
        alpha: 0.5,
        cell: 0,
        distance: at,
        light: false,
        look: Look::Puff(GAS),
        age: 0.5,
        seed: 0,
        group,
    }
}

#[test]
fn a_body_marched_at_half_size_marks_its_runs_words_with_its_quarter() {
    let mut p = Particles {
        external: vec![ball(1, 8.0, 1.0), ball(2, 30.0, 2.0), ball(1, 9.0, 1.0)],
        ..Particles::default()
    };
    p.collect(Vec3::ZERO, &[], |_| true);
    assert_eq!(p.puff_runs.len(), 2);
    let (far, near) = (p.puff_runs[0], p.puff_runs[1]);
    assert_eq!((far.1, near.1), (1, 2));
    assert_eq!(p.run_kind(near), GAS);
    let balls = p.run_balls(near);
    assert_eq!(balls.len(), 2);
    assert!(balls
        .iter()
        .all(|&(at, r)| at.x == 0.0 && (r - pyreal_engine::puffs::PUFF_SIZE).abs() < 1e-6));

    let mut bytes = p.bytes();
    let before = bytes.clone();
    mark_halves(&mut bytes, &[(near, 2)]);
    let word = |b: &[u8], i: u32| {
        let at = i as usize * usize::try_from(PARTICLE_SIZE).unwrap_or(64) + 48;
        u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
    };
    for i in near.0..near.0 + near.1 {
        assert_eq!(word(&bytes, i), word(&before, i) | 3 << HALF_SHIFT);
        assert_eq!(word(&bytes, i) & ((1 << HALF_SHIFT) - 1), word(&before, i));
    }
    assert_eq!(
        word(&bytes, far.0),
        word(&before, far.0),
        "the far body is marched whole"
    );
    // Only the words changed.
    let changed = bytes.iter().zip(&before).filter(|(a, b)| a != b).count();
    assert!(changed <= 2, "{changed} bytes");
}

/// The shader reads the quarter where the engine writes it, and draws the outline as the engine
/// reckons it.
#[test]
fn the_vapour_shader_knows_the_quarters_mark_and_the_outlines_octagon() {
    let wgsl = source::forward();
    assert!(wgsl.contains(&format!("const PUFF_HALF_SHIFT: u32 = {HALF_SHIFT}u;")));
    assert!(wgsl.contains(&format!("const PUFF_HALF_COLUMNS: u32 = {HALF_COLUMNS}u;")));
    assert!(wgsl.contains(&format!("const PUFF_OUTLINE_WIDEN: f32 = {OUTLINE_WIDEN};")));
    assert!((OUTLINE_WIDEN - 1.0 / math::cosf(std::f32::consts::PI / 8.0)).abs() < 1e-6);
}

/// Each kind marched by a pipeline of its own is one the shader's `PUFF_ONLY` names (its default
/// marches every kind), and the forward module holds together with each.
#[test]
fn each_kind_marched_alone_has_a_shader_of_its_own() {
    let wgsl = source::forward();
    assert!(wgsl.contains("const PUFF_KINDS: u32 = 31u;"));
    assert!(wgsl.contains("override PUFF_ONLY: u32 = 31u;"));
    let module = naga::front::wgsl::parse_str(&wgsl).expect("the forward module");
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .expect("valid");
    for (k, &kind) in MARCHED_ALONE.iter().enumerate() {
        assert_eq!(marched_alone(kind), Some(k));
        assert!(u32::from(kind) < 31, "{kind}");
        let only: naga::back::PipelineConstants = [("PUFF_ONLY".to_owned(), f64::from(kind))]
            .into_iter()
            .collect();
        for entry in ["fs_puff", "fs_puff_half"] {
            naga::back::pipeline_constants::process_overrides(
                &module,
                &info,
                Some((naga::ShaderStage::Fragment, entry)),
                &only,
            )
            .unwrap_or_else(|e| panic!("{entry} for kind {kind}: {e:?}"));
        }
    }
}

/// No kind is left to a shader that holds them all, which hung Radeon cards: every kind has its
/// own, at its own number.
#[test]
fn every_kind_is_marched_alone() {
    for (k, name) in KIND_NAMES.iter().enumerate() {
        let kind = u8::try_from(k).expect("a few kinds");
        assert_eq!(marched_alone(kind), Some(k), "{name}");
    }
    assert_eq!(MARCHED_ALONE.len(), KIND_NAMES.len());
}
