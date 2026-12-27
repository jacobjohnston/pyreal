//! The Syrup Elemental (0x020016CA), with the enhanced looks a body of maple syrup, liquid as a
//! Water Golem's is (kind [`KIND`] of [`crate::particles::Look::Blob`]): balls running down inside
//! each of its boulders' bounds, so it keeps retail's size, in place of the see-through boulders
//! and their sprites.

use glam::{Affine3A, Vec3};
use pyreal_animation::MotionDriver;
use pyreal_primitives::num::math::{cosf, sinf};

/// The Syrup Elemental's default script, which no other setup has.
const SCRIPT: u32 = 0x3300_111E;
/// Its syrup drop's picture, which the script's emitters stream.
pub const DROP: u32 = 0x0100_3F98;
/// The liquid kind `blobs.wgsl` draws syrup as: after water (0), blood (1) and acid (2).
pub const KIND: u8 = 3;

/// Each boulder of retail's: the part it is of, and its bounds' middle and half size in that
/// part's space, metres.
const BOULDERS: [(usize, [f32; 3], [f32; 3]); 16] = [
    (0, [0.01, -0.04, 0.29], [0.45, 0.41, 0.56]),
    (1, [0.05, 0.16, -0.41], [0.09, 0.06, 0.09]),
    (1, [0.20, -0.13, -0.51], [0.13, 0.13, 0.15]),
    (1, [0.23, 0.05, -0.10], [0.28, 0.28, 0.31]),
    (2, [0.12, -0.19, -0.82], [0.11, 0.13, 0.22]),
    (2, [0.06, 0.01, -0.44], [0.22, 0.20, 0.41]),
    (4, [-0.21, 0.02, -0.22], [0.17, 0.17, 0.23]),
    (5, [-0.20, 0.09, -0.12], [0.16, 0.16, 0.22]),
    (5, [-0.11, 0.0, -0.63], [0.26, 0.25, 0.29]),
    (7, [-0.02, 0.07, 0.18], [0.24, 0.24, 0.22]),
    (8, [0.14, 0.01, -0.23], [0.07, 0.11, 0.11]),
    (9, [0.30, -0.19, -0.41], [0.11, 0.12, 0.27]),
    (9, [0.06, 0.0, -0.25], [0.22, 0.23, 0.40]),
    (11, [-0.16, 0.02, -0.23], [0.18, 0.17, 0.21]),
    (12, [-0.28, -0.30, -0.40], [0.09, 0.11, 0.28]),
    (12, [-0.11, -0.03, -0.29], [0.27, 0.27, 0.38]),
];
/// How many balls run down a boulder at once, how fast (m/s) and the least seconds one takes.
const COUNT: u32 = 7;
const RUN: f32 = 0.3;
const LEAST: f32 = 1.2;
/// A ball's radius where it is widest, as a share of its boulder's least half size.
const WIDE: f32 = 0.89;

/// One ball of syrup, its radius in metres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ball {
    pub at: Vec3,
    pub radius: f32,
    pub age: f32,
    pub seed: u32,
}

/// Whether `driver` is a Syrup Elemental.
#[must_use]
pub fn is_syrup(driver: &MotionDriver) -> bool {
    driver
        .part_array
        .setup
        .as_ref()
        .and_then(|s| s.default_script)
        .is_some_and(|s| s.0 == SCRIPT)
}

/// The balls running down `parts` (its parts' transforms, `None` for one not drawn) at `clock`.
#[must_use]
pub fn balls(parts: &[Option<Affine3A>], clock: f64) -> Vec<Ball> {
    let mut out = Vec::new();
    for (n, &(part, middle, half)) in BOULDERS.iter().enumerate() {
        let Some(Some(frame)) = parts.get(part) else {
            continue;
        };
        let (middle, half) = (Vec3::from(middle), Vec3::from(half));
        let widest = half.min_element() * WIDE;
        let grown = frame.matrix3.x_axis.length();
        let life = f64::from((2.0 * half.z / RUN).max(LEAST));
        for k in 0..COUNT {
            // Its turn, and how far through it: each ball is born again at the top as it ends.
            let turns = clock / life + f64::from(k) / f64::from(COUNT);
            #[allow(clippy::cast_possible_truncation)] // 0 to 1
            let age = turns.rem_euclid(1.0) as f32;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a seed
            let turn = turns.floor().rem_euclid(65536.0) as u32;
            let seed = u32::try_from(n).unwrap_or(0) << 24 | k << 16 | turn;
            // Small at the top and the bottom and widest between, always inside the bounds.
            let down = 2.0 * age - 1.0;
            let radius = widest * (1.0 - down * down).max(0.0).sqrt();
            let round = std::f32::consts::TAU * crate::particles::unit(seed);
            let room = (half - Vec3::splat(radius)).max(Vec3::ZERO);
            // Out to the sides only as it is wide, so the ends stay round.
            let out_by = radius / widest;
            let at = Vec3::new(
                room.x * cosf(round) * out_by,
                room.y * sinf(round) * out_by,
                -down * room.z,
            );
            out.push(Ball {
                at: frame.transform_point3(middle + at),
                radius: radius * grown,
                age,
                seed,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts() -> Vec<Option<Affine3A>> {
        vec![Some(Affine3A::IDENTITY); 21]
    }

    #[test]
    fn syrup_fills_each_boulders_bounds_and_never_leaves_them() {
        for step in 0..200 {
            let all = balls(&parts(), f64::from(step) * 0.05);
            for (n, run) in all.chunks(COUNT as usize).enumerate() {
                let (_, middle, half) = BOULDERS[n];
                let (low, high) = run.iter().fold((f32::MAX, f32::MIN), |(l, h), b| {
                    (l.min(b.at.z - b.radius), h.max(b.at.z + b.radius))
                });
                assert!(low >= middle[2] - half[2] - 1e-3 && high <= middle[2] + half[2] + 1e-3);
                assert!(high - low > 1.6 * half[2], "boulder {n} is filled");
            }
        }
    }

    #[test]
    fn a_ball_never_jumps_and_a_hidden_part_has_none() {
        let mut parts = parts();
        for (a, b) in balls(&parts, 1234.5)
            .iter()
            .zip(balls(&parts, 1234.5 + 1.0 / 60.0))
        {
            assert!(a.seed != b.seed || a.at.distance(b.at) < 0.05);
        }
        parts[0] = None;
        assert_eq!(balls(&parts, 1234.5).len(), 15 * COUNT as usize);
    }
}
