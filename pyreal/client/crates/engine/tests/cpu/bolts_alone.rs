//! A strike's channel is drawn whatever draws its body's cloud.

use glam::{Affine3A, Vec3};
use pyreal_engine::bolts::Strike;
use pyreal_engine::particles::{Drawn, Look, Particles};
use pyreal_engine::puffs::SMOKE;

/// Strikes body `group` once, 10 m off, and gathers the frame: how many pieces the strike has.
fn struck(p: &mut Particles, group: u32) -> u32 {
    let mut s = Strike::grow(7, Vec3::ZERO, 4.0, Vec3::ONE);
    (s.born, s.life, s.strength) = (0.0, 1.0, 1.0);
    let pieces = u32::try_from(s.pieces.len()).unwrap();
    p.strikes.insert(7, s);
    p.struck
        .push((group, Vec3::new(0.0, 10.0, 0.0), 7, 1.0, 0, 1.0));
    p.collect(Vec3::ZERO, &[], |_| true);
    pieces
}

/// The run word of each of the frame's bolt pieces, as the GPU reads them.
fn words(p: &Particles) -> Vec<u32> {
    p.bytes()
        .as_chunks::<64>()
        .0
        .iter()
        .skip(p.bolts.0 as usize)
        .take(p.bolts.1 as usize)
        .map(|c| u32::from_le_bytes([c[48], c[49], c[50], c[51]]))
        .collect()
}

#[test]
fn a_strike_in_a_body_with_no_volume_is_drawn_undimmed_with_its_lamp() {
    let mut p = Particles::default();
    let pieces = struck(&mut p, 3);
    assert!(pieces > 0);
    assert!(p.puff_runs.is_empty());
    assert_eq!(p.bolts.1, pieces);
    assert!(words(&p).iter().all(|&w| w == u32::MAX), "{:?}", words(&p));
    assert_eq!(p.flashes.len(), 1);
}

#[test]
fn a_strike_in_a_volume_names_the_run_that_dims_it() {
    let mut p = Particles {
        external: vec![Drawn {
            sprite: 0x0100_0FC3,
            transform: Affine3A::from_translation(Vec3::new(0.0, 10.0, 0.0)),
            alpha: 0.5,
            cell: 0,
            distance: 10.0,
            light: false,
            look: Look::Puff(SMOKE),
            age: 0.5,
            seed: 0,
            group: 3,
        }],
        ..Particles::default()
    };
    let pieces = struck(&mut p, 3);
    assert_eq!(p.bolts.1, pieces);
    let run = p.puff_runs[0];
    assert!(
        words(&p).iter().all(|&w| w & 0x7FFF == run.0),
        "{:?} {run:?}",
        words(&p)
    );
    assert_eq!(p.flashes.len(), 1);
}

/// A struck body's strike lines trail its balls in its run. The balls' table holds the balls
/// alone: a line taken for a ball would be one at the render origin.
#[test]
fn a_struck_bodys_lines_are_no_balls_in_the_table() {
    let puff = |seed: u32| Drawn {
        sprite: 0x0100_0FC3,
        transform: Affine3A::from_translation(Vec3::new(0.0, 10.0, 0.0)),
        alpha: 0.5,
        cell: 0,
        distance: 10.0,
        light: false,
        look: Look::Puff(SMOKE),
        age: 0.5,
        seed,
        group: 3,
    };
    let mut p = Particles {
        external: vec![puff(0), puff(1), puff(2)],
        ..Particles::default()
    };
    struck(&mut p, 3);
    let run = p.puff_runs[0];
    let balls = u32::try_from(p.run_balls(run).len()).unwrap();
    assert_eq!(balls, 3);
    assert!(balls < run.1, "the lines trail the balls: {run:?}");
    let plan =
        pyreal_engine::smoke_cards::plan(&p.puff_runs, &[balls], &[true], &[false], &[false], &[]);
    assert_eq!(plan.mapped, [(run.0, balls)]);
    assert_eq!(plan.draws, [(0, balls)]);
}
