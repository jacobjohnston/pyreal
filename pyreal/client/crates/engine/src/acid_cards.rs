//! An acid cloud the Enhanced way: [`crate::puffs::ACID`] drawn without its march on every
//! Effects Method but Volumetric ([`crate::effects`]), and on that too where `diagnose.txt` says
//! `acidcards` ([`crate::diagnose`]).
//!
//! `shaders/acid_cards.wgsl` draws a card a ball and a second for its drop, in the place of the
//! acid's marched pipeline among the sorted translucent draws. A card finds its body's strength
//! round it and its light once, in its corners; a pixel crosses its one ball in closed form with
//! one or two looks into the baked noise ([`crate::vapour`]'s) and glows as the march's acid does.
//! Under order-independent translucency the acid is marched as before.

/// The shader, read after the forward module's.
const SHADER: &str = include_str!("shaders/acid_cards.wgsl");

/// The cards' vertex and fragment stages.
pub const STAGES: (&str, &str) = ("vs_acid_card", "fs_acid_card");

/// Whether an acid cloud is drawn as cards under `method`: where its march is not, or the word
/// asks.
#[must_use]
pub fn drawn(method: crate::effects::Method) -> bool {
    !method.marched() || crate::diagnose::get().acid_cards
}

/// The forward module `forward` with the cards' stages after it.
#[must_use]
pub fn with(forward: &str) -> String {
    format!("{forward}\n{SHADER}")
}

/// The vertices a ball of a vapour run is drawn with: a second card for an acid ball's drop where
/// the cards draw it (`on`).
#[must_use]
pub fn vertices(acid: bool, on: bool) -> u32 {
    if acid && on {
        12
    } else {
        6
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_acid_ball_drawn_as_cards_has_a_second_card() {
        assert_eq!(vertices(true, true), 12);
        assert_eq!(vertices(true, false), 6);
        assert_eq!(vertices(false, true), 6);
        assert!(with("").contains("fn fs_acid_card("));
    }
}
