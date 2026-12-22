//! Creature types (int property 2) by name, and RynthAi's name keywords for a monster recorded as
//! 40 "Unknown" (`CreatureWeakness.TypeFromName`, `CreatureTypeNames`).

/// ACE's creature type 40 "Unknown": what a weenie holds when it was given no real type.
pub const UNKNOWN: u32 = 40;

/// The types' names, in the game's order, as RynthAi spells them.
const NAMES: [&str; 102] = [
    "Invalid",
    "Olthoi",
    "Banderling",
    "Drudge",
    "Mosswart",
    "Lugian",
    "Tumerok",
    "Mite",
    "Tusker",
    "Phyntos Wasp",
    "Rat",
    "Auroch",
    "Cow",
    "Golem",
    "Undead",
    "Gromnie",
    "Reedshark",
    "Armoredillo",
    "Fae",
    "Virindi",
    "Wisp",
    "Knathtead",
    "Shadow",
    "Mattekar",
    "Mumiyah",
    "Rabbit",
    "Sclavus",
    "Shallows Shark",
    "Monouga",
    "Zefir",
    "Skeleton",
    "Human",
    "Shreth",
    "Chittick",
    "Moarsman",
    "Olthoi Larvae",
    "Slithis",
    "Deru",
    "Fire Elemental",
    "Snowman",
    "Unknown",
    "Bunny",
    "Lightning Elemental",
    "Rockslide",
    "Grievver",
    "Niffis",
    "Ursuin",
    "Crystal",
    "Hollow Minion",
    "Scarecrow",
    "Idol",
    "Empyrean",
    "Hopeslayer",
    "Doll",
    "Marionette",
    "Carenzi",
    "Siraluun",
    "Aun Tumerok",
    "Hea Tumerok",
    "Simulacrum",
    "Acid Elemental",
    "Frost Elemental",
    "Elemental",
    "Statue",
    "Wall",
    "Altered Human",
    "Device",
    "Harbinger",
    "Dark Sarcophagus",
    "Chicken",
    "Gotrok Lugian",
    "Margul",
    "Bleached Rabbit",
    "Nasty Rabbit",
    "Grimacing Rabbit",
    "Burun",
    "Target",
    "Ghost",
    "Fiun",
    "Eater",
    "Penguin",
    "Ruschk",
    "Thrungus",
    "Viamontian Knight",
    "Remoran",
    "Swarm",
    "Moar",
    "Enchanted Arms",
    "Sleech",
    "Mukkir",
    "Merwart",
    "Food",
    "Paradox Olthoi",
    "Harvest",
    "Energy",
    "Apparition",
    "Aerbax",
    "Touched",
    "Blighted Moarsman",
    "Gear Knight",
    "Gurog",
    "Anekshay",
];

/// RynthAi's name keywords (`creature_types.txt`), in its order: whole words of a monster's name.
const KEYWORDS: [(&str, u32); 67] = [
    ("Olthoi", 1),
    ("Banderling", 2),
    ("Drudge", 3),
    ("Mosswart", 4),
    ("Lugian", 5),
    ("Tumerok", 6),
    ("Mite", 7),
    ("Tusker", 8),
    ("Phyntos", 9),
    ("Wasp", 9),
    ("Golem", 13),
    ("Undead", 14),
    ("Gromnie", 15),
    ("Reedshark", 16),
    ("Armoredillo", 17),
    ("Virindi", 19),
    ("K'nath", 21),
    ("Shadow", 22),
    ("Mattekar", 23),
    ("Sclavus", 26),
    ("Shallows", 27),
    ("Monouga", 28),
    ("Zefir", 29),
    ("Skeleton", 30),
    ("Human", 31),
    ("Shreth", 32),
    ("Chittick", 33),
    ("Larvae", 35),
    ("Slithis", 36),
    ("Snowman", 39),
    ("Bunny", 41),
    ("Grievver", 44),
    ("Niffis", 45),
    ("Ursuin", 46),
    ("Crystal", 47),
    ("Hollow", 48),
    ("Scarecrow", 49),
    ("Doll", 53),
    ("Marionette", 54),
    ("Carenzi", 55),
    ("Siraluun", 56),
    ("Simulacrum", 59),
    ("Statue", 63),
    ("Wall", 64),
    ("Martine", 65),
    ("Chicken", 69),
    ("Chick", 69),
    ("Gotrok", 70),
    ("Margul", 71),
    ("Burun", 75),
    ("Spectral", 77),
    ("Fiun", 78),
    ("Eater", 79),
    ("Penguin", 80),
    ("Ruschk", 81),
    ("Thrungus", 82),
    ("Viamontian", 83),
    ("Remoran", 84),
    ("Moar", 86),
    ("Mukkir", 89),
    ("Touched", 92),
    ("Paradox", 92),
    ("Pumpkin", 93),
    ("Aerbax's", 96),
    ("Gear", 99),
    ("Gearknight", 99),
    ("Gurog", 100),
];

/// The type's name, "type N" for one the table doesn't know.
#[must_use]
pub fn name(kind: u32) -> String {
    usize::try_from(kind)
        .ok()
        .filter(|k| (1..NAMES.len()).contains(k))
        .map_or_else(|| format!("type {kind}"), |k| NAMES[k].to_owned())
}

/// The type a name keyword gives, longest keyword first; `None` when none is a whole word of it.
#[must_use]
pub fn from_name(monster: &str) -> Option<u32> {
    let mut keys = KEYWORDS;
    keys.sort_by_key(|(k, _)| std::cmp::Reverse(k.len()));
    keys.iter()
        .find(|(k, _)| has_word(monster, k))
        .map(|(_, t)| *t)
}

/// The type to match slayers and rules against: the recorded type, except that 40 "Unknown" takes
/// a name keyword's type where one matches. No type recorded is never guessed from the name.
#[must_use]
pub fn of(recorded: Option<u32>, monster: &str) -> Option<u32> {
    match recorded.filter(|t| *t > 0)? {
        UNKNOWN => from_name(monster).or(Some(UNKNOWN)),
        t => Some(t),
    }
}

/// Whether `word` is in `text` as a whole word, without case.
fn has_word(text: &str, word: &str) -> bool {
    let (text, word) = (text.to_lowercase(), word.to_lowercase());
    let letter = |c: Option<char>| c.is_some_and(char::is_alphabetic);
    text.match_indices(&word).any(|(i, w)| {
        !letter(text[..i].chars().next_back()) && !letter(text[i + w.len()..].chars().next())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_keywords() {
        assert_eq!(name(3), "Drudge");
        assert_eq!(name(9), "Phyntos Wasp");
        assert_eq!(name(0), "type 0");
        assert_eq!(name(500), "type 500");
        assert_eq!(from_name("Drudge Skulker"), Some(3));
        assert_eq!(from_name("Great Phyntos Wasp"), Some(9));
        assert_eq!(from_name("Gearknight Invader"), Some(99));
        assert_eq!(from_name("Mitey Grub"), None, "whole words only");
        assert_eq!(from_name("Lag Beast"), None);
        assert_eq!(of(Some(40), "Drudge Ravener"), Some(3));
        assert_eq!(of(Some(40), "Lag Beast"), Some(40));
        assert_eq!(of(Some(14), "Drudge Ghost"), Some(14), "a real type wins");
        assert_eq!(of(None, "Drudge Skulker"), None, "no type is not guessed");
        assert_eq!(of(Some(0), "Drudge Skulker"), None);
    }
}
