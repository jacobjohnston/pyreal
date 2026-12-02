//! Where the eyes are for the camera at the character's eyes: the game's own in-head spot, 1.5 m
//! above the feet and 0.18 m ahead, the same for every heritage, size and posture.

use pyreal_primitives::num::math::{cosf, sinf};
use pyreal_primitives::Vec3;

/// How far above the feet the eyes are, in metres: the game camera's pivot.
pub const EYE_HEIGHT: f32 = 1.5;
/// How far ahead of the pivot they are, along the way the body faces: the in-head offset.
pub const EYE_AHEAD: f32 = 0.18;

/// The eyes of a body whose feet are at `feet`, facing `heading` (degrees clockwise from north).
#[must_use]
pub fn eye_point(feet: Vec3, heading: f32) -> Vec3 {
    let h = heading.to_radians();
    Vec3::new(
        feet.x + EYE_AHEAD * sinf(h),
        feet.y + EYE_AHEAD * cosf(h),
        feet.z + EYE_HEIGHT,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_eyes_are_the_game_cameras_in_head_spot_ahead_the_way_the_body_faces() {
        let feet = Vec3::new(10.0, 20.0, 5.0);
        let north = eye_point(feet, 0.0);
        assert!(
            (north.x - 10.0).abs() < 1e-5 && (north.y - 20.18).abs() < 1e-5,
            "{north:?}"
        );
        assert!((north.z - 6.5).abs() < 1e-5, "{north:?}");
        let east = eye_point(feet, 90.0);
        assert!(
            (east.x - 10.18).abs() < 1e-5 && (east.y - 20.0).abs() < 1e-5,
            "{east:?}"
        );
    }
}
