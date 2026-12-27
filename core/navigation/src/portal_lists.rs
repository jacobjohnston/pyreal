//! Every portal each kind of server's world places or spawns, with what it asks and what it is
//! ([`crate::traits`]), as [`EdgeSource::Hint`](crate::EdgeSource::Hint) edges. A journey goes by a
//! list on a world whose server publishes no portal table of its own, and each list says what a
//! published or learned portal is ([`crate::PortalStore::fill_known`]) on every world of its kind.
//!
//! The lists in `data/portals-*.tsv` are written by `tools/portal-lists` from each server's world
//! with Dereth's own portal table code, each naming its world in its header. Empyrean's end of
//! retail world and ACE's give the same list, so one serves both; Empyrean's February 2005 and
//! launch worlds and the AC1999 server have their own.
//!
//! The people who send a character on when talked to ([`crate::Trait::Sender`]) are lists of their
//! own, `data/senders-*.tsv`, written by `tools/sender-lists`. A journey goes by them on every
//! world, as no server's portal table tells of them all.

use std::sync::OnceLock;

use pyreal_primitives::EraId;

use crate::portals::{PortalEdge, PortalStore};

/// Which list a world's server places its portals by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PortalWorld {
    Launch,
    Infiltration,
    /// The end of retail (Empyrean's and ACE's), and a world of unknown era.
    #[default]
    Eor,
    /// The AC1999 server, which speaks the November 1999 client's protocol.
    Ac1999,
}

impl PortalWorld {
    /// The list for a world of `era`, or AC1999's when it speaks the 1999 protocol.
    #[must_use]
    pub fn of(era: EraId, wire_1999: bool) -> Self {
        match era {
            _ if wire_1999 => Self::Ac1999,
            EraId::Launch => Self::Launch,
            EraId::Infiltration => Self::Infiltration,
            EraId::Eor => Self::Eor,
        }
    }
}

/// The edges of one list.
fn parse(text: &str) -> Vec<PortalEdge> {
    PortalStore::from_text(text)
        .map(|s| s.portals().to_vec())
        .unwrap_or_default()
}

/// Every portal `world`'s server places or spawns.
#[must_use]
pub fn portal_list(world: PortalWorld) -> &'static [PortalEdge] {
    static LAUNCH: OnceLock<Vec<PortalEdge>> = OnceLock::new();
    static INFILTRATION: OnceLock<Vec<PortalEdge>> = OnceLock::new();
    static EOR: OnceLock<Vec<PortalEdge>> = OnceLock::new();
    static AC1999: OnceLock<Vec<PortalEdge>> = OnceLock::new();
    match world {
        PortalWorld::Launch => {
            LAUNCH.get_or_init(|| parse(include_str!("../data/portals-launch.tsv")))
        }
        PortalWorld::Infiltration => {
            INFILTRATION.get_or_init(|| parse(include_str!("../data/portals-infiltration.tsv")))
        }
        PortalWorld::Eor => EOR.get_or_init(|| parse(include_str!("../data/portals-eor.tsv"))),
        PortalWorld::Ac1999 => {
            AC1999.get_or_init(|| parse(include_str!("../data/portals-ac1999.tsv")))
        }
    }
}

/// The people and things of `world` that send a character on when talked to or used. The 1999
/// worlds have none.
#[must_use]
pub fn sender_list(world: PortalWorld) -> &'static [PortalEdge] {
    static INFILTRATION: OnceLock<Vec<PortalEdge>> = OnceLock::new();
    static EOR: OnceLock<Vec<PortalEdge>> = OnceLock::new();
    match world {
        PortalWorld::Launch | PortalWorld::Ac1999 => &[],
        PortalWorld::Infiltration => {
            INFILTRATION.get_or_init(|| parse(include_str!("../data/senders-infiltration.tsv")))
        }
        PortalWorld::Eor => EOR.get_or_init(|| parse(include_str!("../data/senders-eor.tsv"))),
    }
}

#[cfg(test)]
#[path = "portal_lists_tests.rs"]
mod tests;
