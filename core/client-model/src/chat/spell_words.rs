//! The words a caster speaks aloud, as the data files spell them.
//!
//! The later servers mark spoken spell words with the `Spellcasting` chat type (17). The 1999 wire
//! has no chat type on speech, so there the only mark is the words themselves: each spell's
//! formula joined from the component table's words of power. [`SpellWords`] holds every line a
//! cast can speak, and a line is spell words only when it is one of them exactly.
//!
//! The words are joined as both servers do it: the herb's word, then the powdered gem's word with
//! the alchemical substance's word lower-cased onto its end. A research cast speaks any herb,
//! gem and substance, so every such triple is held too.

use std::collections::BTreeSet;

use pyreal_assets::tables::{SpellComponentTable, SpellTable};

/// The component types whose words a cast speaks.
pub mod component_type {
    /// The first word.
    pub const HERB: u32 = 2;
    /// The start of the second word.
    pub const POWDERED_GEM: u32 = 3;
    /// The end of the second word.
    pub const ALCHEMICAL_SUBSTANCE: u32 = 4;
}

/// Every line a cast can speak in one world's data files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpellWords {
    lines: BTreeSet<String>,
}

impl SpellWords {
    /// The lines the spells of `spells` speak, and every research triple of `components`.
    #[must_use]
    pub fn from_tables(components: &SpellComponentTable, spells: &SpellTable) -> Self {
        let word = |scid: &u32| {
            components
                .components
                .get(scid)
                .map(|c| (c.component_type, c.text.as_str()))
        };
        let of_type = |ty: u32| -> Vec<&str> {
            components
                .components
                .values()
                .filter(|c| c.component_type == ty && !c.text.is_empty())
                .map(|c| c.text.as_str())
                .collect()
        };
        let mut lines = BTreeSet::new();
        for spell in spells.spells.values() {
            let parts: Vec<(u32, &str)> = spell.comps.iter().filter_map(word).collect();
            lines.insert(joined(&parts));
            lines.insert(joined_in_order(&parts));
        }
        let herbs = of_type(component_type::HERB);
        let gems = of_type(component_type::POWDERED_GEM);
        let substances = of_type(component_type::ALCHEMICAL_SUBSTANCE);
        for h in &herbs {
            for g in &gems {
                for s in &substances {
                    lines.insert(joined(&[
                        (component_type::HERB, h),
                        (component_type::POWDERED_GEM, g),
                        (component_type::ALCHEMICAL_SUBSTANCE, s),
                    ]));
                }
            }
        }
        lines.remove("");
        Self { lines }
    }

    /// A table holding exactly `lines`.
    #[must_use]
    pub fn from_lines<S: Into<String>>(lines: impl IntoIterator<Item = S>) -> Self {
        Self {
            lines: lines.into_iter().map(Into::into).collect(),
        }
    }

    /// Whether `line` is a line a cast speaks, exactly.
    #[must_use]
    pub fn contains(&self, line: &str) -> bool {
        self.lines.contains(line)
    }

    /// How many lines it holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// Whether it holds none: the tables are not read yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

/// The later server's join: the herb's word, then the gem's word and the lower-cased substance's
/// word as one word with a capital first letter.
#[must_use]
pub fn joined(parts: &[(u32, &str)]) -> String {
    let last = |ty: u32| {
        parts
            .iter()
            .rev()
            .find(|(t, _)| *t == ty)
            .map_or("", |(_, w)| *w)
    };
    let second = format!(
        "{}{}",
        last(component_type::POWDERED_GEM),
        last(component_type::ALCHEMICAL_SUBSTANCE).to_lowercase()
    );
    let mut chars = second.chars();
    let second: String = chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default();
    format!("{} {second}", last(component_type::HERB))
        .trim()
        .to_owned()
}

/// The 1999 server's join, in formula order: a substance after a gem or another substance joins
/// that word with its first letter lower-cased; every other word starts a new one.
#[must_use]
pub fn joined_in_order(parts: &[(u32, &str)]) -> String {
    let mut out = String::new();
    let mut last = 0;
    for &(ty, w) in parts {
        if w.is_empty() {
            continue;
        }
        let joins = ty == component_type::ALCHEMICAL_SUBSTANCE
            && matches!(
                last,
                component_type::POWDERED_GEM | component_type::ALCHEMICAL_SUBSTANCE
            );
        if joins {
            let mut chars = w.chars();
            if let Some(c) = chars.next() {
                out.extend(c.to_lowercase());
                out.push_str(chars.as_str());
            }
        } else {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(w);
        }
        last = ty;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::component_type::{ALCHEMICAL_SUBSTANCE as S, HERB as H, POWDERED_GEM as G};
    use super::*;

    #[test]
    fn both_joins_give_the_same_words_for_a_herb_gem_substance_formula() {
        let parts = [(1, ""), (H, "Zojak"), (G, "Quaz"), (S, "El"), (5, "")];
        assert_eq!(joined(&parts), "Zojak Quazel");
        assert_eq!(joined_in_order(&parts), "Zojak Quazel");
    }

    #[test]
    fn a_formula_in_another_order_joins_by_type_or_by_place() {
        let parts = [(G, "Quaz"), (H, "Zojak"), (S, "El")];
        assert_eq!(joined(&parts), "Zojak Quazel");
        assert_eq!(joined_in_order(&parts), "Quaz Zojak El");
    }

    #[test]
    fn a_formula_without_a_herb_speaks_one_word() {
        assert_eq!(joined(&[(G, "quaz"), (S, "El")]), "Quazel");
        assert_eq!(joined(&[]), "");
    }
}
