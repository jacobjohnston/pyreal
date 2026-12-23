//! The sun's cascades: their splits, their reach, and how they hold still.

use glam::{Vec3, Vec4};
use pyreal_engine::shadows::{cascades, splits, Cascade, Turns, ATLAS, CASCADES, SHADOW_DISTANCE};
use pyreal_engine::Camera;

/// The splits grow, the last at the shadows' reach, the first a few tens of metres out.
#[test]
fn splits_grow_to_the_shadows_reach() {
    let s = splits(0.1, SHADOW_DISTANCE);
    assert!(s.windows(2).all(|w| w[0] < w[1]), "{s:?}");
    assert!((s[CASCADES - 1] - SHADOW_DISTANCE).abs() < 1e-3);
    assert!(s[0] > 5.0 && s[0] < 40.0, "{s:?}");
}

/// Every point of a cascade's slice of the view lies inside its box, and the cascades' texels
/// coarsen outward.
#[test]
fn each_cascade_holds_its_slice() {
    let camera = Camera {
        position: Vec3::new(10.0, 20.0, 30.0),
        yaw: 0.7,
        pitch: -0.3,
        ..Camera::default()
    };
    let sun = Vec3::new(0.4, 0.2, 0.9).normalize();
    let cs = cascades(&camera, 16.0 / 9.0, sun, SHADOW_DISTANCE);
    let mut start = camera.near;
    for c in &cs {
        // Points along the slice's middle and toward its far corners.
        for t in [0.0f32, 0.5, 1.0] {
            let d = start + (c.far - start) * t;
            let p = camera.position + camera.forward() * d + camera.right() * d * 0.5;
            let q = c.view_proj * p.extend(1.0);
            assert!(
                q.x.abs() <= 1.0 && q.y.abs() <= 1.0 && (0.0..=1.0).contains(&q.z),
                "{p} outside its cascade: {q}"
            );
            assert!(c
                .planes
                .iter()
                .all(|pl: &Vec4| pl.dot(p.extend(1.0)) >= -1e-3));
        }
        start = c.far;
    }
    assert!(cs.windows(2).all(|w| w[0].texel < w[1].texel));
}

/// Moving the eye a little moves each cascade by whole texels, so its shadows hold still.
#[test]
fn cascades_move_by_whole_texels() {
    let sun = Vec3::new(0.3, -0.5, 0.8).normalize();
    let a = Camera {
        position: Vec3::new(100.0, 50.0, 20.0),
        ..Camera::default()
    };
    let b = Camera {
        position: a.position + Vec3::new(0.37, -0.21, 0.0),
        ..a
    };
    let (ca, cb) = (
        cascades(&a, 1.5, sun, SHADOW_DISTANCE),
        cascades(&b, 1.5, sun, SHADOW_DISTANCE),
    );
    #[allow(clippy::cast_precision_loss)]
    let half = (ATLAS / 2) as f32;
    for (x, y) in ca.iter().zip(&cb) {
        // A fixed world point's place in both, in texels.
        let p = Vec3::new(90.0, 60.0, 15.0).extend(1.0);
        let (qa, qb) = (x.view_proj * p, y.view_proj * p);
        let shift = (qa - qb).truncate().truncate() * half * 0.5;
        assert!(
            (shift.x - shift.x.round()).abs() < 0.02 && (shift.y - shift.y.round()).abs() < 0.02,
            "a shift of {shift} texels"
        );
    }
}

/// The view from `position`, turned by `yaw`, and its cascades out to 320 m.
fn seen_from(position: Vec3, yaw: f32) -> (Camera, [Cascade; CASCADES]) {
    let camera = Camera {
        position,
        yaw,
        ..Camera::default()
    };
    (camera, cascades(&camera, 16.0 / 9.0, SUN, 320.0))
}

const SUN: Vec3 = Vec3::new(0.4, 0.2, 0.9);

/// Standing or walking, the near cascades are drawn every frame and each far one every other, and
/// one left out keeps what it was drawn as.
#[test]
fn far_cascades_are_drawn_in_turns() {
    let mut turns = Turns::default();
    let mut drawn = [0; CASCADES];
    let mut last = None;
    for frame in 0..11u8 {
        let (camera, mut cs) = seen_from(Vec3::X * 0.1 * f32::from(frame), 0.3);
        let due = turns.take(&mut cs, &camera, SUN);
        if let Some(last) = last.replace(cs) {
            for c in (0..CASCADES).filter(|&c| !due[c]) {
                assert_eq!(cs[c], last[c]);
            }
            for (n, due) in drawn.iter_mut().zip(due) {
                *n += usize::from(due);
            }
        } else {
            assert_eq!(due, [true; CASCADES]);
        }
    }
    assert_eq!(drawn, [10, 10, 5, 5]);
}

/// A fast turn, a jump, another reach or another sun draws every cascade at once.
#[test]
fn a_changed_view_draws_every_cascade() {
    let at = Vec3::new(5.0, 6.0, 7.0);
    let changed = |change: &dyn Fn(&mut Turns) -> [bool; CASCADES]| {
        for before in 1..3 {
            let mut turns = Turns::default();
            for _ in 0..before {
                let (camera, mut cs) = seen_from(at, 0.0);
                turns.take(&mut cs, &camera, SUN);
            }
            assert_eq!(change(&mut turns), [true; CASCADES]);
        }
    };
    let view = |position: Vec3, yaw: f32| {
        move |t: &mut Turns| {
            let (camera, mut cs) = seen_from(position, yaw);
            t.take(&mut cs, &camera, SUN)
        }
    };
    changed(&view(at, 0.05));
    changed(&view(at + Vec3::X * 3.0, 0.0));
    changed(&|t| {
        let (camera, _) = seen_from(at, 0.0);
        let mut cs = cascades(&camera, 16.0 / 9.0, SUN, 200.0);
        t.take(&mut cs, &camera, SUN)
    });
    changed(&|t| {
        let (camera, mut cs) = seen_from(at, 0.0);
        t.take(&mut cs, &camera, Vec3::X)
    });
}

/// A cascade left out still holds all of its slice of the view it is used for.
#[test]
fn a_kept_cascade_holds_the_next_view() {
    let mut turns = Turns::default();
    let mut kept = 0;
    for frame in 0..40u8 {
        let t = f32::from(frame);
        let (camera, mut cs) = seen_from(Vec3::new(0.2 * t, -0.1 * t, 0.0), 0.0008 * t);
        let due = turns.take(&mut cs, &camera, SUN);
        kept += due.iter().filter(|d| !**d).count();
        let (ty, up) = (
            pyreal_primitives::num::math::tanf(camera.fov_y * 0.5),
            camera.right().cross(camera.forward()),
        );
        for c in 1..CASCADES {
            for d in [cs[c - 1].far, cs[c].far] {
                for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    let across = camera.right() * x * 16.0 / 9.0 + up * y;
                    let p = camera.position + (camera.forward() + across * ty) * d;
                    let q = cs[c].view_proj * p.extend(1.0);
                    assert!(q.x.abs() <= 1.001 && q.y.abs() <= 1.001, "{c}: {q}");
                }
            }
        }
    }
    assert!(kept > 20, "{kept}");
}
