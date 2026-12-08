//! RynthAi's spell difficulty: the buffed skill each spell level asks for before it is cast.
//!
//! The highest level whose number the skill meets is the most the character casts, and level I is
//! always open to a trained skill. Auto-Combat has its own numbers; Auto-Buff's are also what the
//! heals and the other vital spells go by.

use std::ops::RangeInclusive;

/// The skill each level asks for, level I first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpellLevels(pub [u32; 8]);

impl Default for SpellLevels {
    /// RynthAi's numbers: the game's own difficulties and room above them against fizzles.
    fn default() -> Self {
        Self([35, 85, 135, 185, 235, 285, 335, 435])
    }
}

impl SpellLevels {
    /// What a level's number may be.
    pub const RANGE: RangeInclusive<u32> = 1..=500;

    /// The highest level a skill of `skill` casts, never under I.
    #[must_use]
    pub fn highest(&self, skill: u32) -> u32 {
        (2..=8_u32)
            .rev()
            .find(|level| skill >= self.of(*level))
            .unwrap_or(1)
    }

    /// Whether a skill of `skill` casts a spell of `level`.
    #[must_use]
    pub fn allows(&self, skill: u32, level: u32) -> bool {
        level <= self.highest(skill)
    }

    /// The least skill that casts a spell of `level`: a higher level's smaller number opens the
    /// lower ones too.
    #[must_use]
    pub fn needs(&self, level: u32) -> u32 {
        if level <= 1 {
            return 0;
        }
        (level..=8).map(|l| self.of(l)).min().unwrap_or(self.0[7])
    }

    /// The number of `level`, I to VIII.
    #[must_use]
    pub fn of(&self, level: u32) -> u32 {
        let at = usize::try_from(level.clamp(1, 8) - 1).unwrap_or(0);
        self.0[at]
    }

    /// The eight numbers as one setting's value, spaces between.
    #[must_use]
    pub fn text(&self) -> String {
        self.0.map(|n| n.to_string()).join(" ")
    }

    /// The numbers [`Self::text`] writes.
    ///
    /// # Errors
    /// Not eight whole numbers.
    pub fn parse(value: &str) -> Result<Self, String> {
        let numbers: Vec<u32> = value
            .split_whitespace()
            .map(str::parse)
            .collect::<Result<_, _>>()
            .map_err(|_| "Spell levels take eight whole numbers.".to_owned())?;
        let eight: [u32; 8] = numbers
            .try_into()
            .map_err(|_| "Spell levels take eight whole numbers.".to_owned())?;
        Ok(Self(eight.map(|n| {
            n.clamp(*Self::RANGE.start(), *Self::RANGE.end())
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_highest_level_whose_number_is_met_is_the_most_cast() {
        let l = SpellLevels::default();
        for (skill, level) in [
            (0, 1),
            (84, 1),
            (85, 2),
            (334, 6),
            (335, 7),
            (434, 7),
            (435, 8),
        ] {
            assert_eq!(l.highest(skill), level, "skill {skill}");
        }
        assert!(l.allows(10, 1), "level I is always open");
        assert!(l.allows(335, 7) && !l.allows(334, 7));
        assert_eq!((l.needs(1), l.needs(7), l.needs(8)), (0, 335, 435));
    }

    #[test]
    fn a_higher_levels_smaller_number_opens_the_lower_ones() {
        let mut l = SpellLevels::default();
        l.0[7] = 300;
        assert_eq!(l.highest(300), 8);
        assert!(l.allows(300, 7));
        assert_eq!(l.needs(7), 300);
    }

    #[test]
    fn the_numbers_are_read_back_as_written_and_kept_in_range() {
        let l = SpellLevels::default();
        assert_eq!(SpellLevels::parse(&l.text()), Ok(l));
        assert_eq!(
            SpellLevels::parse("0 2 3 4 5 6 7 9000").map(|l| (l.0[0], l.0[7])),
            Ok((1, 500))
        );
        assert!(SpellLevels::parse("1 2 3").is_err());
        assert!(SpellLevels::parse("a b c d e f g h").is_err());
    }
}
