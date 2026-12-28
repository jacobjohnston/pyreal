//! Liquid the light way: [`crate::particles::Look::Blob`] drawn without a march, on every
//! Effects Method that draws liquid ([`crate::effects`]). `blobs.wgsl`'s marched stages are
//! drawn by none.
//!
//! `shaders/blobs_light.wgsl` draws a card a ball as `blobs.wgsl` does. A card finds the eight
//! balls of its body that shape the most of its face once (four for an acid spell's, which
//! barely merge), in its corners, and a pixel finds the
//! merged face of those nine alone in four fixed steps and a fifth drawn out along the line of
//! the last two, lit as the marched liquid is. A pixel is lit only by the cards of the balls its
//! view enters first.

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

    #[test]
    fn the_light_stages_test_depth_early_only_where_asked() {
        let early = with("", true);
        assert!(early.contains("@early_depth_test(less_equal)\nfn fs_blob_light("));
        assert!(!with("", false).contains("early_depth_test"));
        assert!(early.contains(&format!("fn {}(", STAGES.0)));
    }
}
