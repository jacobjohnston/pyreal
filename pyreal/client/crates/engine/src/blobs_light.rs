//! Liquid the light way: [`crate::particles::Look::Blob`] drawn without a march, on every
//! Effects Method that draws liquid ([`crate::effects`]). `blobs.wgsl`'s marched stages are
//! drawn by none.
//!
//! `shaders/blobs_light.wgsl` draws a card a ball as `blobs.wgsl` does. A card finds the eight
//! balls of its body that shape the most of its face once (four for an acid spell's, which
//! barely merge), in its corners, and a pixel finds the
//! merged face of those nine alone in five fixed steps along the face's slope, lit as the marched
//! liquid is. A pixel is lit only by the cards of the balls whose reach its view enters before
//! any of their neighbours.

/// The shader, read after the forward module's.
const SHADER: &str = include_str!("shaders/blobs_light.wgsl");

/// The liquid's vertex and fragment stages.
pub const STAGES: (&str, &str) = ("vs_blob_light", "fs_blob_light");

/// The forward module `forward` with the light liquid's stages after it; its fragment stage tests
/// depth early where `early` (a ball's face is never nearer than its card).
#[must_use]
pub fn with(forward: &str, early: bool) -> String {
    let shader = if early {
        SHADER.replace(
            "@fragment\nfn fs_blob_light(",
            "@fragment @early_depth_test(less_equal)\nfn fs_blob_light(",
        )
    } else {
        SHADER.to_owned()
    };
    format!("{forward}\n{shader}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Vec3, Vec4};

    /// The shader's constant `name`.
    fn constant(shader: &str, name: &str) -> f32 {
        let rest = &shader[shader.find(&format!("const {name}:")).expect(name)..];
        let value = &rest[rest.find('=').expect(name) + 1..rest.find(';').expect(name)];
        value.trim().parse().expect(name)
    }

    /// `blob_light_field`: the merged field of `balls` (centre and radius) at `x`, and its slope.
    fn field(balls: &[Vec4], x: Vec3, merge: f32) -> (f32, Vec3) {
        let mut so = (f32::MAX, Vec3::ZERO);
        for (k, c) in balls.iter().enumerate() {
            let to = x - c.truncate();
            let l = to.length().max(1e-5);
            let f = l - c.w;
            if k == 0 {
                so = (f, to / l);
                continue;
            }
            let h = (0.5 + 0.5 * (f - so.0) / merge).clamp(0.0, 1.0);
            so = (
                f + (so.0 - f) * h - merge * h * (1.0 - h),
                (to / l).lerp(so.1, h),
            );
        }
        so
    }

    /// Where the view enters and leaves a ball at `c` of radius `r`.
    fn crosses(c: Vec4, r: f32, eye: Vec3, dir: Vec3) -> Option<(f32, f32)> {
        let oc = eye - c.truncate();
        let b = oc.dot(dir);
        let disc = r * r - (oc.length_squared() - b * b);
        (disc > 0.0).then(|| (-b - disc.sqrt(), -b + disc.sqrt()))
    }

    /// `fs_blob_light`: how far along the view the card of `balls[0]` draws its face, if it does.
    fn drawn(balls: &[Vec4], eye: Vec3, dir: Vec3) -> Option<f32> {
        let blobs = include_str!("shaders/blobs.wgsl");
        let merge = constant(blobs, "BLOB_MERGE");
        let (steps, graze, miss) = (
            constant(SHADER, "BLOB_LIGHT_STEPS"),
            constant(SHADER, "BLOB_LIGHT_GRAZE"),
            constant(SHADER, "BLOB_LIGHT_MISS"),
        );
        let (enters, leaves) = crosses(balls[0], balls[0].w + merge, eye, dir)?;
        let mut t = enters.max(0.0);
        let mut near = balls[1..].iter().filter_map(|c| crosses(*c, c.w, eye, dir));
        if near.any(|(first, _)| first < t) {
            return None;
        }
        let mut at = field(balls, eye + dir * t, merge);
        let mut step = 0.0;
        while step < steps {
            t += at.0 / (-at.1.dot(dir)).max(graze);
            at = field(balls, eye + dir * t, merge);
            step += 1.0;
        }
        (at.0.abs() <= miss && t <= leaves).then_some(t)
    }

    /// Where the view meets the merged face of `balls`, in fine steps.
    fn met(balls: &[Vec4], eye: Vec3, dir: Vec3) -> Option<f32> {
        let merge = constant(include_str!("shaders/blobs.wgsl"), "BLOB_MERGE");
        let mut t = 0.0;
        while t < 20.0 {
            let f = field(balls, eye + dir * t, merge).0;
            if f <= 0.0 {
                return Some(t);
            }
            t += (f * 0.5).max(2e-5);
        }
        None
    }

    /// A drop on a larger one draws the face that joins them beside its own outline too: the
    /// larger drop's card may not hold it (a pale sliver with a hard edge showed there).
    #[test]
    fn a_drops_card_draws_its_join_beside_its_outline() {
        let (large, small) = (
            Vec4::new(0.0, 0.0, 0.0, 0.5),
            Vec4::new(0.0, 0.0, 0.5, 0.15),
        );
        let dir = Vec3::NEG_Z;
        for beside in [0.16f32, 0.18, 0.2, 0.22, 0.25] {
            let eye = Vec3::new(beside, 0.0, 5.0);
            let face = met(&[large, small], eye, dir).expect("the join");
            let bare = crosses(large, large.w, eye, dir)
                .expect("the larger drop")
                .0;
            assert!(
                face < bare,
                "{beside}: the join stands proud of the larger drop"
            );
            let t = drawn(&[small, large], eye, dir).expect("the smaller drop's card draws");
            assert!((t - face).abs() < 1e-3, "{beside}: {t} for {face}");
        }
        // Past the reach of the smaller drop the face is the larger drop's alone.
        assert_eq!(drawn(&[small, large], Vec3::new(0.3, 0.0, 5.0), dir), None);
    }

    /// A view that grazes a drop is drawn right up to its outline, and no further out than a
    /// miss allows: the steps close on a face seen edge on.
    #[test]
    fn a_view_that_grazes_a_drop_is_drawn_to_its_outline() {
        let ball = Vec4::new(0.0, 0.0, 0.0, 0.5);
        let miss = constant(SHADER, "BLOB_LIGHT_MISS");
        for k in 0..2000u16 {
            let out = 0.45 + 0.06 * f32::from(k) / 2000.0;
            let t = drawn(&[ball], Vec3::new(out, 0.0, 5.0), Vec3::NEG_Z);
            if out < ball.w - 1e-4 {
                assert!(t.is_some(), "{out} is on the drop");
            } else if out > ball.w + miss {
                assert_eq!(t, None, "{out} is past the drop");
            }
        }
    }

    #[test]
    fn the_light_stages_test_depth_early_only_where_asked() {
        let early = with("", true);
        assert!(early.contains("@early_depth_test(less_equal)\nfn fs_blob_light("));
        assert!(!with("", false).contains("early_depth_test"));
        assert!(early.contains(&format!("fn {}(", STAGES.0)));
    }
}
