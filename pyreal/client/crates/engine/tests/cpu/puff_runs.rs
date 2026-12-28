//! Vapour is drawn among the translucent: each body's run of balls with its distance, far to near.

use glam::{Affine3A, Vec3};
use pyreal_engine::particles::{Drawn, Look, Particles, BLOB_RUN, MAX_PARTICLES};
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
        .as_chunks::<64>()
        .0
        .iter()
        .skip(run.0 as usize)
        .take(run.1 as usize)
        .map(|c| u32::from_le_bytes([c[60], c[61], c[62], c[63]]))
        .collect()
}

/// Strikes body `group` `lines` times this frame.
fn strike(p: &mut Particles, group: u32, lines: u32) {
    for seed in 0..lines {
        p.strikes.insert(
            seed,
            pyreal_engine::bolts::Strike {
                pieces: Vec::new(),
                chord: (Vec3::ZERO, Vec3::Z),
                colour: Vec3::ONE,
                born: 0.0,
                life: 1.0,
                body: 0,
                strength: 1.0,
                crackle: false,
            },
        );
        p.struck.push((group, Vec3::ZERO, seed, 1.0, 0, 1.0));
    }
}

/// How many strike lines a run's last entry says trail it, as `puff_count` in `bolts.wgsl` reads it
/// (the shader's own is run by the `gpu` tests).
fn trailing(flags: &[u32]) -> u32 {
    let last = flags[flags.len() - 1];
    if last & 1 != 0 {
        last >> 1
    } else {
        0
    }
}

#[test]
fn a_run_cut_short_still_says_how_many_of_it_are_balls() {
    // By the longest a run may be, and by the room left in the list (bodies of one ball before it).
    for (others, balls, lines, kept) in [
        (0, BLOB_RUN - 1, 3, 1),
        (0, BLOB_RUN, 3, 0),
        (MAX_PARTICLES - 4, 2, 3, 2),
        (MAX_PARTICLES - 2, 2, 3, 0),
        (MAX_PARTICLES - 1, 2, 3, 0),
    ] {
        let struck = u32::try_from(others + 1).unwrap();
        let mut external: Vec<Drawn> = (1..struck).map(|g| ball(g, 8.0)).collect();
        external.extend((0..balls).map(|_| ball(struck, 8.0)));
        let mut p = Particles {
            external,
            ..Particles::default()
        };
        strike(&mut p, struck, lines);
        p.collect(Vec3::ZERO, &[], |_| true);
        let bytes = p.bytes();
        assert!(bytes.len() <= MAX_PARTICLES * 64);
        let mut seen = 0;
        for &run in &p.puff_runs {
            // The word the shaders read says the run's length as it was laid.
            let at = run.0 as usize * 64 + 48;
            let word = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
            assert_eq!((word & 0x7FFF, word >> 15 & 0xFF), (run.0, run.1));
            let flags: Vec<u32> = (run.0..run.0 + run.1)
                .map(|i| {
                    let at = i as usize * 64 + 60;
                    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
                })
                .collect();
            let marked = flags.iter().filter(|f| *f & 1 != 0).count();
            assert_eq!(trailing(&flags) as usize, marked);
            seen += marked;
        }
        assert_eq!(seen, kept, "{others} others, {balls} balls");
    }
}

#[test]
fn a_runs_strike_lines_are_numbered_so_its_last_entry_says_how_many_are_balls() {
    // Two balls, one standing for a lamp's light, whose flag is the strike lines' own.
    for lines in 0..3u32 {
        let lamp = Drawn {
            light: true,
            ..ball(1, 8.0)
        };
        let mut p = Particles {
            external: vec![ball(1, 8.0), lamp],
            ..Particles::default()
        };
        strike(&mut p, 1, lines);
        p.collect(Vec3::ZERO, &[], |_| true);
        let flags = run_flags(&p, p.puff_runs[0]);
        assert_eq!(flags.len(), 2 + lines as usize);
        assert_eq!(trailing(&flags), lines);
        assert!(flags[..2].iter().all(|f| f & 1 == 0));
    }
}

#[test]
fn an_acid_stream_is_retails_on_original_or_with_the_spell_looks_off() {
    use pyreal_engine::effects::Method;
    let liquid = |method, spells, smoke| {
        Particles {
            method,
            spells,
            smoke,
            ..Particles::default()
        }
        .acid_bolts()
    };
    assert!(liquid(Method::Enhanced, true, true));
    assert!(liquid(Method::Volumetric, true, true));
    assert!(!liquid(Method::Original, true, true));
    assert!(!liquid(Method::Enhanced, false, true));
    assert!(!liquid(Method::Enhanced, true, false));
}

#[test]
fn an_acid_streams_wake_is_marched_on_volumetric_alone() {
    use pyreal_engine::effects::Method;
    for (method, kind) in [(Method::Enhanced, "wake"), (Method::Volumetric, "acid")] {
        let mut p = Particles {
            method,
            ..Particles::default()
        };
        // A bolt flying across 20 m off, seen each sixtieth of a second.
        for frame in 0..30_u8 {
            let seconds = f32::from(frame) / 60.0;
            let at = Vec3::new(14.0 * seconds, 20.0, 0.0);
            p.wakes.shed(1, at, f64::from(seconds), 0, 0.7, 200.0);
        }
        p.clock = 0.5;
        p.collect(Vec3::ZERO, &[], |_| true);
        let bodies = p.vapour_bodies();
        assert!(!bodies.is_empty(), "{method:?}");
        assert!(bodies.iter().all(|b| b.0 == kind), "{method:?}: {bodies:?}");
    }
}
