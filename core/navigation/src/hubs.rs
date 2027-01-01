//! `DreamWeave`'s ways to its hubs and a character's own places: the stamped gems and the commands,
//! told by a gem's exact name and a command's line, and where each lands until the character has
//! used it. The facts are the server's public wiki's ("Quest Stamps", "Custom commands") and its
//! published source's.

use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};

use crate::portals::Recall;

/// A hub no other world has. (The Marketplace is every world's: [`Recall::Marketplace`].)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Hub {
    TownNetwork,
    DriftNetwork,
    AbandonedMines,
    Plateau,
}

impl Hub {
    const ALL: [(Self, &'static str); 4] = [
        (Self::TownNetwork, "town-network"),
        (Self::DriftNetwork, "drift-network"),
        (Self::AbandonedMines, "abandoned-mines"),
        (Self::Plateau, "plateau"),
    ];

    /// The hub as the store writes it.
    #[must_use]
    pub fn word(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(h, _)| *h == self)
            .map_or("", |(_, w)| w)
    }

    /// Read [`Self::word`].
    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, w)| *w == word).map(|(h, _)| *h)
    }
}

/// The landblock of both the Town Network's hall and the Drift Network's, one in each copy.
const HALLS: u16 = 0x0007;
/// The Marketplace's landblock, which Aerfalle's Keep shares in the ordinary world.
const MARKETPLACE: u16 = 0x01F5;

/// Whether `cell` is in a hub's landblock, which is a different place in each copy of the world.
#[must_use]
pub const fn is_hub(cell: CellId) -> bool {
    matches!(cell.0 >> 16, 0x0007 | 0x01F5)
}

/// The gems by name, and where each goes.
const GEMS: [(&str, Recall); 7] = [
    ("Stamped Marketplace Gem", Recall::Marketplace),
    ("Stamped Town Network Gem", Recall::Hub(Hub::TownNetwork)),
    ("Stamped Drift Gem", Recall::Hub(Hub::DriftNetwork)),
    ("Stamped Mines Gem", Recall::Hub(Hub::AbandonedMines)),
    ("Stamped Plateau Gem", Recall::Hub(Hub::Plateau)),
    ("Stamped Lifestone Gem", Recall::Lifestone),
    ("Stamped Allegiance Mansion Gem", Recall::Mansion),
];

/// The hub commands, by name.
pub const COMMANDS: [(Recall, &str); 2] = [
    (Recall::Hub(Hub::TownNetwork), "Town Network"),
    (Recall::Hub(Hub::DriftNetwork), "Drift Network"),
];

/// Where the gem named `name` goes, if it is one.
#[must_use]
pub fn gem(name: &str) -> Option<Recall> {
    GEMS.iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name.trim()))
        .map(|(_, r)| *r)
}

/// Where the hubs with a command land, and in which copy of the world.
#[must_use]
pub fn landings() -> Vec<(Recall, Position, u32)> {
    let at = |cell: u32, x: f32, y: f32| {
        Position::new(
            CellId(cell),
            Frame::new(Vec3::new(x, y, 0.005), Quat::IDENTITY),
        )
    };
    vec![
        (
            Recall::Hub(Hub::TownNetwork),
            at(0x0007_0145, 70.0, -80.0),
            0,
        ),
        (
            Recall::Hub(Hub::DriftNetwork),
            at(0x0007_0145, 70.0, -85.0),
            1,
        ),
        (Recall::Marketplace, at(0x01F5_0224, 50.0, -132.619), 1),
    ]
}

/// The landblock `recall` is refused in, in any copy of the world.
#[must_use]
pub const fn refused_in(recall: Recall) -> Option<u16> {
    match recall {
        Recall::Hub(_) => Some(HALLS),
        Recall::Marketplace => Some(MARKETPLACE),
        Recall::Spell(_) | Recall::Lifestone | Recall::Mansion => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gem_is_told_by_its_whole_name_and_every_hub_reads_back() {
        assert_eq!(
            gem("Stamped Town Network Gem"),
            Some(Recall::Hub(Hub::TownNetwork))
        );
        assert_eq!(gem("Stamped Lifestone Gem"), Some(Recall::Lifestone));
        let mansion = gem("Stamped Allegiance Mansion Gem");
        assert_eq!(mansion, Some(Recall::Mansion));
        assert_eq!(Recall::parse(&Recall::Mansion.word()), mansion);
        assert_eq!(gem("Town Network Gem"), None);
        assert_eq!(gem("Facility Hub Portal Gem"), None);
        for (h, w) in Hub::ALL {
            assert_eq!(Hub::parse(w), Some(h));
            let r = Recall::Hub(h);
            assert_eq!(Recall::parse(&r.word()), Some(r));
        }
        for (r, _) in COMMANDS {
            assert_eq!(r.command().and_then(Recall::of_command), Some(r));
        }
        assert_eq!(Recall::of_command("/tn please"), None);
    }
}
