//! Dirty Fighting's marks: retail holds each debuff's picture (a sword, a broken shield, a cross,
//! each with a falling arrow) at a hand's width inside its target's head or body, where none shows.
//! Pyreal floats it above the target, larger and glowing, side by side when more than one holds.

use glam::Vec3;

use crate::spell_sigil::Shape;

/// The marks' pictures: Blinding (attack), Unbalancing (defense) and Traumatic (healing).
const MARKS: [u32; 3] = [0x0100_491F, 0x0100_4920, 0x0100_4921];

/// How much larger than retail a mark is drawn; how far above its target's top it floats, and
/// how far apart side by side (metres); its light's colour; the share of its life it takes to
/// show and to fade.
pub const GROW: f32 = 3.5;
pub const LIFT: f32 = 0.3;
pub const SPACING: f32 = 0.75;
pub const LIGHT: Vec3 = Vec3::new(1.0, 0.06, 0.02);
const SHOW: f32 = 0.03;
const FADE: f32 = 0.1;

/// A mark is drawn as a sigil of its own picture's shape.
pub const SHAPE: Shape = Shape::Picture;

/// How opaque a mark is at `t` (its age over its life).
#[must_use]
pub fn shows(t: f32) -> f32 {
    ((t / SHOW).min((1.0 - t) / FADE)).clamp(0.0, 1.0)
}

/// Which of the marks picture `id` is (its place in the row), if it is one.
#[must_use]
pub fn mark(id: u32) -> Option<usize> {
    MARKS.iter().position(|&m| m == id)
}

/// Where the `slot`th of `count` marks floats over a target whose base is `base` and top
/// `height` above it, seen from `eye`: side by side across the view, centred over it.
#[must_use]
pub fn place(slot: usize, count: usize, base: Vec3, height: f32, eye: Vec3) -> Vec3 {
    let top = base + Vec3::Z * (height + LIFT);
    let across = Vec3::Z.cross(eye - top).normalize_or_zero();
    #[allow(clippy::cast_precision_loss)] // three marks at most
    let side = slot as f32 - (count.max(1) - 1) as f32 * 0.5;
    top + across * side * SPACING
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_marks_float_apart_above_the_head() {
        assert_eq!(mark(0x0100_4921), Some(2));
        assert_eq!(mark(0x0100_10B2), None);
        let eye = Vec3::new(0.0, -5.0, 1.7);
        let at: Vec<Vec3> = (0..3).map(|k| place(k, 3, Vec3::ZERO, 1.8, eye)).collect();
        assert!(at.iter().all(|p| (p.z - 1.8 - LIFT).abs() < 1e-4));
        assert!((at[0].x + SPACING).abs() < 1e-4 && (at[2].x - SPACING).abs() < 1e-4);
        assert!(at[1].x.abs() < 1e-4);
        // One alone is centred.
        assert!(place(0, 1, Vec3::ZERO, 1.8, eye).x.abs() < 1e-4);
        assert!(shows(0.0) < 1e-6 && (shows(0.5) - 1.0).abs() < 1e-6 && shows(1.0) < 1e-6);
    }
}
