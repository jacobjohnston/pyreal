//! What a portal is beyond what it asks ([`crate::requirement`]): hidden from the interface, made
//! by a spawner, or standing in or leading into a dungeon with creatures in it.
//!
//! In the store each is a term, and a portal's terms are one field, separated by `;`:
//!
//! | Term | The portal… |
//! |---|---|
//! | `hidden` | is hidden from the interface (a trap's, or a dungeon's own way between its rooms) |
//! | `spawned` | is made by a spawner, so it may not be standing |
//! | `no-recall` | is one Portal Recall does not return to once it is used |
//! | `stands-among-monsters <low> <high>` | stands in a dungeon where creatures of these levels spawn |
//! | `leads-among-monsters <low> <high>` | leads into one |
//! | `sender` | is a person, or a thing used like one, that sends the character on when talked to |
//! | `stands-in-copy <n>` | stands in copy `n` of the world, one the server keeps beside the ordinary one |
//! | `leads-to-copy <n>` | leads into one |
//!
//! A level of `0` is one not known. A reader keeps a term it does not know as [`Trait::Other`].

use std::fmt;

/// One thing a portal is.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Trait {
    /// Its weenie hides it from the interface.
    Hidden,
    /// A spawner makes it.
    Spawned,
    /// Portal Recall does not return to it: using it leaves that spell's landing as it was.
    NoRecall,
    /// It stands in a dungeon where creatures of these levels spawn.
    StandsAmongMonsters { low: i32, high: i32 },
    /// It leads into a dungeon where creatures of these levels spawn.
    LeadsAmongMonsters { low: i32, high: i32 },
    /// It stands in this copy of the world: `DreamWeave` keeps several, in which one cell id is
    /// different places. One with no such trait stands in the ordinary world, `0`.
    StandsInCopy(u32),
    /// It is a person, or a thing used like one, that sends the character on when talked to.
    Sender,
    /// It leads into this copy of the world.
    LeadsToCopy(u32),
    /// A term this reader does not know, as written.
    Other(String),
}

impl Trait {
    /// Reads one term.
    #[must_use]
    pub fn parse(term: &str) -> Self {
        let mut words = term.split(' ');
        let levels = |w: &mut std::str::Split<'_, char>| {
            let low = w.next()?.parse().ok()?;
            let high = w.next()?.parse().ok()?;
            w.next().is_none().then_some((low, high))
        };
        let copy = |w: &mut std::str::Split<'_, char>| {
            let n = w.next()?.parse().ok()?;
            w.next().is_none().then_some(n)
        };
        match words.next() {
            Some("stands-in-copy") => {
                copy(&mut words).map_or_else(|| Self::Other(term.to_owned()), Self::StandsInCopy)
            }
            Some("leads-to-copy") => {
                copy(&mut words).map_or_else(|| Self::Other(term.to_owned()), Self::LeadsToCopy)
            }
            Some("hidden") if term == "hidden" => Self::Hidden,
            Some("spawned") if term == "spawned" => Self::Spawned,
            Some("no-recall") if term == "no-recall" => Self::NoRecall,
            Some("sender") if term == "sender" => Self::Sender,
            Some("stands-among-monsters") => levels(&mut words).map_or_else(
                || Self::Other(term.to_owned()),
                |(low, high)| Self::StandsAmongMonsters { low, high },
            ),
            Some("leads-among-monsters") => levels(&mut words).map_or_else(
                || Self::Other(term.to_owned()),
                |(low, high)| Self::LeadsAmongMonsters { low, high },
            ),
            _ => Self::Other(term.to_owned()),
        }
    }
}

impl fmt::Display for Trait {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Hidden => f.write_str("hidden"),
            Self::Spawned => f.write_str("spawned"),
            Self::NoRecall => f.write_str("no-recall"),
            Self::Sender => f.write_str("sender"),
            Self::StandsAmongMonsters { low, high } => {
                write!(f, "stands-among-monsters {low} {high}")
            }
            Self::LeadsAmongMonsters { low, high } => {
                write!(f, "leads-among-monsters {low} {high}")
            }
            Self::StandsInCopy(n) => write!(f, "stands-in-copy {n}"),
            Self::LeadsToCopy(n) => write!(f, "leads-to-copy {n}"),
            Self::Other(term) => f.write_str(term),
        }
    }
}

/// The field of `traits`: `-` for none, else the terms separated by `;`.
#[must_use]
pub fn write_field(traits: &[Trait]) -> String {
    if traits.is_empty() {
        return "-".to_owned();
    }
    let terms: Vec<String> = traits.iter().map(ToString::to_string).collect();
    terms.join(";")
}

/// Reads a field [`write_field`] wrote.
#[must_use]
pub fn read_field(field: &str) -> Vec<Trait> {
    if field == "-" || field.is_empty() {
        return Vec::new();
    }
    field.split(';').map(Trait::parse).collect()
}

#[cfg(test)]
mod tests {
    //! Behaviour: none (the store's traits field, written and read back).
    use super::*;

    #[test]
    fn every_trait_reads_back_as_written_and_an_unknown_one_is_kept() {
        let all = vec![
            Trait::Hidden,
            Trait::Spawned,
            Trait::NoRecall,
            Trait::Sender,
            Trait::StandsAmongMonsters { low: 5, high: 30 },
            Trait::LeadsAmongMonsters { low: 0, high: 0 },
            Trait::StandsInCopy(1),
            Trait::LeadsToCopy(9),
            Trait::Other("tidal".into()),
        ];
        let field = write_field(&all);
        assert_eq!(read_field(&field), all);
        assert_eq!(write_field(&[]), "-");
        assert!(read_field("-").is_empty());
        assert_eq!(
            read_field("leads-among-monsters 5"),
            vec![Trait::Other("leads-among-monsters 5".into())]
        );
    }
}
