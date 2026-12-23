//! What the summoner knows of an essence, a pet out and the server's lines about them, as
//! RynthAi's `PetDeviceKind.cs`, `LegacyWeaponsUi.IsPetEssenceName` and the chat lines
//! `PetManager.OnChatWindowText` reads. A combat pet's essence is told from a passive one by what
//! the client is sent of it, never by its name alone.

use pyreal_plugin_api::combat::DamageType;

/// The game's Summoning skill.
pub const SUMMONING: u32 = 54;

/// The ACECustom combat essences' weenie classes.
const ACE_CUSTOM: std::ops::RangeInclusive<u32> = 787_801_001..=787_801_072;
/// The summoning gem's picture under an essence's icon, without the picture table's top byte.
const SUMMON_GEM_UNDERLAY: u32 = 0x0000_7420;

/// Whether an essence summons a combat pet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PetKind {
    /// Nothing about it says yet, as its appraisal has not come.
    #[default]
    Unknown,
    /// It carries a charge count, asks for Summoning, wears the summoning gem or is one of
    /// ACECustom's essences.
    Combat,
    /// It was appraised and shows none of those signs. A passive pet's essence, never used here.
    NotCombat,
}

/// What the client is sent of an item that tells a combat pet's essence. Every combat essence of
/// the ACE world data carries a charge count, a Summoning use requirement and the summoning gem
/// under its icon, and none of the passive ones carries any of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PetSigns {
    /// Its weenie class.
    pub wcid: u32,
    /// It carries charges (Structure) or a most (MaxStructure).
    pub charges: bool,
    /// The skill its use asks trained (int 366) or specialized (int 368).
    pub requires: Option<u32>,
    pub requires_spec: Option<u32>,
    /// ACECustom's bond level (int 9053) and stored potency (int 9056).
    pub bond_level: Option<u32>,
    pub potency: bool,
    /// The picture under its icon (data id 52).
    pub underlay: Option<u32>,
    /// Its appraisal has come.
    pub appraised: bool,
}

impl PetKind {
    /// The kind `signs` tell, as RynthAi's `PetDeviceKind.Judge`.
    #[must_use]
    pub fn judge(signs: &PetSigns) -> Self {
        let summoning = |s: Option<u32>| s == Some(SUMMONING);
        if ACE_CUSTOM.contains(&signs.wcid)
            || signs.charges
            || summoning(signs.requires)
            || summoning(signs.requires_spec)
            || signs.bond_level.is_some_and(|b| b > 0)
            || signs.potency
            || signs
                .underlay
                .is_some_and(|d| d & 0x00FF_FFFF == SUMMON_GEM_UNDERLAY)
        {
            return Self::Combat;
        }
        if signs.appraised {
            Self::NotCombat
        } else {
            Self::Unknown
        }
    }
}

/// Whether `name` is a pet essence's. It ends in "Essence" (or "Essense"), or in "Essence (50)"
/// with its level. An item that only has the word in it ("Essence of ...", "Scroll of Gift of Essence")
/// is none.
#[must_use]
pub fn is_essence_name(name: &str) -> bool {
    let mut n = name.trim();
    if n.ends_with(')') {
        if let Some(open) = n.rfind(" (") {
            let inner = &n[open + 2..n.len() - 1];
            if !inner.is_empty() && inner.parse::<i64>().is_ok() {
                n = n[..open].trim_end();
            }
        }
    }
    let lower = n.to_ascii_lowercase();
    ENDINGS.iter().any(|e| lower.ends_with(e)) && !lower.starts_with("scroll of ")
}

/// The endings of a pet essence's name: " Essence", and " Essense" as Conquest spells it.
const ENDINGS: [&str; 2] = [" essence", " essense"];

/// The part of an essence's name before its ending, the part its pet is named after: "Fire
/// Banshee" of "Fire Banshee Essence (250)", "Coal Fist" of "Coal Fist Essense".
pub(crate) fn essence_base(name: &str) -> &str {
    let lower = name.to_ascii_lowercase();
    ENDINGS
        .iter()
        .find_map(|e| lower.find(e).filter(|i| *i > 0))
        .map_or(name, |i| &name[..i])
        .trim()
}

/// A pet essence the character carries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PetDevice {
    pub id: u32,
    pub name: String,
    /// Its weenie class, 0 where unknown.
    pub wcid: u32,
    /// Its charges (the game's Structure), where known.
    pub charges: Option<u32>,
    /// Whether it summons a combat pet.
    pub kind: PetKind,
    /// The element its pet deals, where its effects or its name tell.
    pub element: Option<DamageType>,
}

/// One of the character's own pets out. It is a creature named "`<name>'s ...`", or one the server
/// says the character owns, and never a corpse.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PetOut {
    pub id: u32,
    pub name: String,
}

/// What the server said of a summon or a refill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PetLine {
    /// "Fire K'nath is already active": a combat pet is out.
    AlreadyActive,
    /// "You have used this item too recently": the summon cooldown every essence shares runs.
    TooRecently,
    /// "Your summoning device does not have enough charges to function!"
    NoCharges,
    /// "The ... cannot be used", the whole line, for the summoner to match the essence's name.
    CannotBeUsed(String),
    /// "Your Summoning is too low to use that item's magic", or the essence asks for Summoning
    /// specialized or a higher level.
    TooHigh,
    /// "You add the spirit to the essence."
    SpiritAdded,
    /// "This essence is already full."
    AlreadyFull,
    /// "`<pet> casts Heal Other ... and restores N points of your health`": a healing pet's heal
    /// landed on the character.
    HealLanded,
}

impl PetLine {
    /// What a chat line says of a summon or a refill, if anything.
    #[must_use]
    pub fn read(line: &str) -> Option<Self> {
        let l = line.trim().to_ascii_lowercase();
        if l.contains("casts")
            && l.contains("heal other")
            && l.contains("restores")
            && l.contains("points of your health")
        {
            Some(Self::HealLanded)
        } else if l.contains("is already active") {
            Some(Self::AlreadyActive)
        } else if l.contains("used this item too recently") {
            Some(Self::TooRecently)
        } else if l.contains("enough charges") {
            Some(Self::NoCharges)
        } else if l.contains("summoning is too low to use")
            || l.contains("must specialize summoning")
            || l.contains("not high enough level to use that")
        {
            Some(Self::TooHigh)
        } else if l.contains("add the spirit to the essence") {
            Some(Self::SpiritAdded)
        } else if l.contains("essence is already full") {
            Some(Self::AlreadyFull)
        } else if l.contains("cannot be used") {
            Some(Self::CannotBeUsed(line.trim().to_owned()))
        } else {
            None
        }
    }
}

/// A pick of the pet for one kind of monster, as RynthAi's Damage panel keeps it by its weenie
/// class. Pyreal has no window for it yet, and the summoner reads any it is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PetPick {
    /// The essence of this name.
    Essence(String),
    /// An essence of this element.
    Element(DamageType),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_names_that_end_in_essence_are_pet_essences() {
        assert!(is_essence_name("Fire K'nath Essence"));
        assert!(is_essence_name("Fire K'nath Essence (50)"));
        assert!(is_essence_name("  Common Golem Essence  "));
        assert!(!is_essence_name("Essence of the Lugian"));
        assert!(!is_essence_name("Scroll of Gift of Essence"));
        assert!(!is_essence_name("Duo Summon Gem"));
        assert!(!is_essence_name("Fire Essence (fifty)"));
        assert!(!is_essence_name(""));
        assert!(is_essence_name("Coal Fist Essense"));
        assert!(is_essence_name("Coal Fist ESSENSE (50)"));
    }

    #[test]
    fn the_base_name_is_cut_at_either_spelling_of_essence() {
        assert_eq!(essence_base("Fire Banshee Essence (250)"), "Fire Banshee");
        assert_eq!(essence_base("Coal Fist Essense"), "Coal Fist");
        assert_eq!(essence_base("  Common Golem essence  "), "Common Golem");
        assert_eq!(essence_base("Duo Summon Gem"), "Duo Summon Gem");
    }

    #[test]
    fn a_combat_essence_shows_one_sign_and_a_passive_one_none_once_appraised() {
        let none = PetSigns::default();
        assert_eq!(PetKind::judge(&none), PetKind::Unknown, "nothing yet");
        let appraised = PetSigns {
            appraised: true,
            ..none
        };
        assert_eq!(PetKind::judge(&appraised), PetKind::NotCombat);
        for signs in [
            PetSigns {
                charges: true,
                ..none
            },
            PetSigns {
                requires: Some(SUMMONING),
                ..none
            },
            PetSigns {
                requires_spec: Some(SUMMONING),
                ..none
            },
            PetSigns {
                underlay: Some(0x0600_7420),
                ..none
            },
            PetSigns {
                wcid: 787_801_010,
                ..none
            },
            PetSigns {
                bond_level: Some(2),
                ..appraised
            },
        ] {
            assert_eq!(PetKind::judge(&signs), PetKind::Combat, "{signs:?}");
        }
        let other_skill = PetSigns {
            requires: Some(6),
            ..appraised
        };
        assert_eq!(PetKind::judge(&other_skill), PetKind::NotCombat);
    }

    #[test]
    fn the_servers_lines_about_summons_and_refills_are_read() {
        assert_eq!(
            PetLine::read("Fire K'nath is already active"),
            Some(PetLine::AlreadyActive)
        );
        assert_eq!(
            PetLine::read("You have used this item too recently"),
            Some(PetLine::TooRecently)
        );
        assert_eq!(
            PetLine::read("Your summoning device does not have enough charges to function!"),
            Some(PetLine::NoCharges)
        );
        assert_eq!(
            PetLine::read("Your Summoning is too low to use that item's magic."),
            Some(PetLine::TooHigh)
        );
        assert_eq!(
            PetLine::read("Your Arcane Lore is too low to use that item's magic."),
            None
        );
        assert_eq!(
            PetLine::read("You add the spirit to the essence."),
            Some(PetLine::SpiritAdded)
        );
        assert_eq!(
            PetLine::read("This essence is already full."),
            Some(PetLine::AlreadyFull)
        );
        assert_eq!(
            PetLine::read("The Essence of the Lugian cannot be used"),
            Some(PetLine::CannotBeUsed(
                "The Essence of the Lugian cannot be used".into()
            ))
        );
        assert_eq!(
            PetLine::read(
                "Healing Buddy casts Heal Other VI on you and restores 120 points of your health."
            ),
            Some(PetLine::HealLanded)
        );
        assert_eq!(PetLine::read("You say, \"hello\""), None);
    }
}
