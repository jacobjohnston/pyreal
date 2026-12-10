//! Vapour is drawn among the translucent: each body's run of balls with its distance, far to near.

use glam::{Affine3A, Vec3};
use pyreal_engine::particles::{Drawn, Look, Particles};
use pyreal_engine::puffs::STEAM;

fn ball(group: u32, distance: f32) -> Drawn {
    Drawn {
        sprite: 0x0100_0FC3,
        transform: Affine3A::from_translation(Vec3::new(0.0, distance, 0.0)),
        alpha: 0.5,
        cell: 0,
        distance,
        light: false,
        look: Look::Puff(STEAM),
        age: 0.5,
        seed: 0,
        group,
    }
}

#[test]
fn each_body_of_vapour_is_a_run_at_its_balls_mean_distance_far_to_near() {
    // A near body and a far one, the near one's balls spread round 10 m.
    let mut p = Particles {
        external: vec![ball(1, 8.0), ball(2, 30.0), ball(1, 12.0), ball(2, 34.0)],
        ..Particles::default()
    };
    p.collect(Vec3::ZERO, &[], |_| true);
    let (first, count) = p.puffs;
    assert_eq!(count, 4);
    let runs = p.puff_runs.clone();
    assert_eq!(runs.len(), 2, "{runs:?}");
    assert!(
        (runs[0].2 - 32.0).abs() < 1e-4 && (runs[1].2 - 10.0).abs() < 1e-4,
        "{runs:?}"
    );
    // The runs are the vapour's instances, each body's two.
    let mut covered: Vec<u32> = runs.iter().flat_map(|r| r.0..r.0 + r.1).collect();
    covered.sort_unstable();
    assert_eq!(covered, (first..first + count).collect::<Vec<_>>());
}

#[test]
fn a_frames_vapour_bodies_are_named_by_kind_and_picture() {
    let mut p = Particles {
        external: vec![ball(1, 8.0), ball(2, 30.0), ball(1, 12.0)],
        ..Particles::default()
    };
    p.collect(Vec3::ZERO, &[], |_| true);
    assert_eq!(p.vapour_bodies(), vec![("steam", 0x0100_0FC3, 3)]);
}

#[test]
fn what_a_frame_behind_portal_space_gathered_is_not_piled_into_the_next() {
    // Hundreds of syncs behind portal space, each gathering one body's ball, and none drawn.
    let mut p = Particles::default();
    for _ in 0..900 {
        p.external.push(ball(1, 10.0));
        p.forget_gathered();
    }
    p.external.push(ball(1, 10.0));
    p.collect(Vec3::ZERO, &[], |_| true);
    assert_eq!(p.puffs.1, 1);
    assert_eq!(p.puff_runs.len(), 1);
}

/// The flags word of each instance in `run`, as the GPU reads them.
fn run_flags(p: &Particles, run: (u32, u32, f32)) -> Vec<u32> {
    p.bytes()
        .chunks_exact(64)
        .skip(run.0 as usize)
        .take(run.1 as usize)
        .map(|c| u32::from_le_bytes([c[60], c[61], c[62], c[63]]))
        .collect()
}

#[test]
fn a_runs_strike_lines_are_numbered_so_its_last_entry_says_how_many_are_balls() {
    // Two balls, one standing for a lamp's light, whose flag is the strike lines' own.
    let strike = || pyreal_engine::bolts::Strike {
        pieces: Vec::new(),
        chord: (Vec3::ZERO, Vec3::Z),
        colour: Vec3::ONE,
        born: 0.0,
        life: 1.0,
        body: 0,
        strength: 1.0,
        crackle: false,
    };
    for lines in 0..3u32 {
        let lamp = Drawn {
            light: true,
            ..ball(1, 8.0)
        };
        let mut p = Particles {
            external: vec![ball(1, 8.0), lamp],
            ..Particles::default()
        };
        for seed in 0..lines {
            p.strikes.insert(seed, strike());
            p.struck.push((1, Vec3::ZERO, seed, 1.0, 0, 1.0));
        }
        p.collect(Vec3::ZERO, &[], |_| true);
        let flags = run_flags(&p, p.puff_runs[0]);
        assert_eq!(flags.len() as u32, 2 + lines);
        // `puff_count` in `bolts.wgsl`.
        let last = flags[flags.len() - 1];
        let trailing = if last & 1 != 0 { last >> 1 } else { 0 };
        assert_eq!(trailing, lines);
        assert!(flags[..2].iter().all(|f| f & 1 == 0));
    }
}
