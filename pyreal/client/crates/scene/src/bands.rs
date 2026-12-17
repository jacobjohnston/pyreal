//! The bands and ground marks a front end asks the world to draw (a plugin's path, a journey's
//! trail and its end), as tinted, textured triangles in render space for the overlay's world
//! batches.

use glam::Vec3;

/// How many cells a ground mark's square is cut into on each side: each corner takes the height
/// of the ground under it, so the picture follows a slope as it lies.
pub const MARK_GRID: usize = 8;

/// How far over the ground a ground mark lies, metres.
pub const MARK_LIFT: f32 = 0.04;

/// One corner of a band's or a mark's triangles: where it is, its tint (`0xAARRGGBB`) and its
/// picture's coordinate there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corner {
    pub position: Vec3,
    pub tint: u32,
    pub uv: [f32; 2],
}

/// One point of a band as it is held in render space: its place, how far it reaches to each
/// side, its tint and its picture's `u`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Held {
    pub at: Vec3,
    pub half_width: f32,
    pub tint: u32,
    pub u: f32,
}

/// The triangles of a band through `points`, turned about its line to face a camera at `eye`,
/// its picture's `v` running from one edge to the other; both windings, so it shows whichever
/// way round it is seen.
#[must_use]
pub fn band_corners(points: &[Held], eye: Vec3) -> Vec<Corner> {
    let n = points.len();
    if n < 2 {
        return Vec::new();
    }
    let side = |i: usize| {
        let (a, b) = (
            points[i.saturating_sub(1)].at,
            points[(i + 1).min(n - 1)].at,
        );
        let s = (b - a).cross(eye - points[i].at);
        let len = s.length();
        if len > f32::EPSILON {
            s / len
        } else {
            Vec3::Z
        }
    };
    let edge = |i: usize, v: f32| {
        let p = &points[i];
        Corner {
            position: p.at + side(i) * p.half_width * (2.0 * v - 1.0),
            tint: p.tint,
            uv: [p.u, v],
        }
    };
    let mut out = Vec::with_capacity((n - 1) * 12);
    for i in 0..n - 1 {
        let (a, b, c, d) = (
            edge(i, 0.0),
            edge(i, 1.0),
            edge(i + 1, 1.0),
            edge(i + 1, 0.0),
        );
        out.extend([a, b, c, a, c, d, a, c, b, a, d, c]);
    }
    out
}

/// The triangles of a picture of `radius` metres laid at `centre`, turned by `turn` radians
/// (counter-clockwise seen from above), showing the `uv` part (`[left, top, right, bottom]`) of
/// its picture in `tint`. `ground(dx, dy)` is how far the ground `(dx, dy)` metres from the centre
/// stands above it; a point with none lies level with the centre.
#[must_use]
pub fn mark_corners(
    centre: Vec3,
    radius: f32,
    turn: f32,
    uv: [f32; 4],
    tint: u32,
    ground: &dyn Fn(f32, f32) -> Option<f32>,
) -> Vec<Corner> {
    let n = MARK_GRID;
    let (sin, cos) = pyreal_primitives::num::math::sin_cosf(turn);
    #[allow(clippy::cast_precision_loss)] // a few cells
    let step = 2.0 * radius / n as f32;
    let corner = |i: usize, j: usize| {
        #[allow(clippy::cast_precision_loss)] // a few cells
        let (dx, dy) = (-radius + i as f32 * step, -radius + j as f32 * step);
        let dz = ground(dx, dy).unwrap_or(0.0);
        // The picture turns about the centre; the mesh under it stays square to the world.
        let (u, v) = (dx / radius, dy / radius);
        let (u, v) = (u * cos + v * sin, -u * sin + v * cos);
        let (u, v) = (u * 0.5 + 0.5, 0.5 - v * 0.5);
        Corner {
            position: centre + Vec3::new(dx, dy, dz + MARK_LIFT),
            tint,
            uv: [uv[0] + u * (uv[2] - uv[0]), uv[1] + v * (uv[3] - uv[1])],
        }
    };
    let mut out = Vec::with_capacity(n * n * 6);
    for j in 0..n {
        for i in 0..n {
            let (a, b, c, d) = (
                corner(i, j),
                corner(i + 1, j),
                corner(i + 1, j + 1),
                corner(i, j + 1),
            );
            out.extend([a, b, c, a, c, d]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    //! Behaviour: none (how a front end's bands and ground marks are laid; not a behaviour of the
    //! retail client)
    use super::*;

    fn held(x: f32) -> Held {
        Held {
            at: Vec3::new(x, 0.0, 1.0),
            half_width: 0.25,
            tint: 0xFF00_0000 | u32::from(x > 0.5),
            u: x,
        }
    }

    #[test]
    fn a_band_faces_the_camera_and_shows_from_both_sides() {
        let points = [held(0.0), held(1.0), held(2.0)];
        // Seen from straight above, the band lies flat: its edges east-west of its line.
        let above = band_corners(&points, Vec3::new(1.0, 0.0, 50.0));
        assert_eq!(above.len(), 2 * 12);
        assert!(above.iter().all(|c| (c.position.z - 1.0).abs() < 1e-3));
        assert!(above
            .iter()
            .all(|c| (c.position.y.abs() - 0.25).abs() < 1e-3));
        // Seen from the side, it stands up across its line.
        let beside = band_corners(&points, Vec3::new(1.0, -50.0, 1.0));
        assert!(beside
            .iter()
            .all(|c| c.position.y.abs() < 1e-3 && (c.position.z - 1.0).abs() > 0.24));
        // Each quad comes twice, once each way round.
        assert_eq!(above[0], above[6]);
        assert_eq!(above[1], above[8]);
        assert_eq!(above[2], above[7]);
        assert_eq!(band_corners(&points[..1], Vec3::ZERO), Vec::new());
    }

    #[test]
    fn a_mark_follows_the_ground_under_it_and_turns_its_picture() {
        let slope = |dx: f32, _dy: f32| Some(dx * 0.5);
        let c = mark_corners(Vec3::ZERO, 1.0, 0.0, [0.0, 0.0, 1.0, 1.0], 7, &slope);
        assert_eq!(c.len(), MARK_GRID * MARK_GRID * 6);
        for k in &c {
            assert!((k.position.z - (k.position.x * 0.5 + MARK_LIFT)).abs() < 1e-4);
            assert_eq!(k.tint, 7);
        }
        // Unturned, north is the picture's top; turned a quarter, the west is.
        let top = |turn: f32| {
            mark_corners(Vec3::ZERO, 1.0, turn, [0.0, 0.0, 1.0, 1.0], 7, &|_, _| None)
                .into_iter()
                .find(|k| k.uv[1] < 1e-4 && (k.uv[0] - 0.5).abs() < 1e-4)
                .map(|k| (k.position.x, k.position.y))
        };
        let (x, y) = top(0.0).expect("the top's middle");
        assert!(x.abs() < 1e-4 && (y - 1.0).abs() < 1e-4, "{x} {y}");
        let (x, y) = top(std::f32::consts::FRAC_PI_2).expect("the top's middle");
        assert!((x + 1.0).abs() < 1e-4 && y.abs() < 1e-4, "{x} {y}");
    }
}
