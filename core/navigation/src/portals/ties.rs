//! What a character's recalls are tied to, and what to call the place each one lands: the name of
//! the portal a recall was tied to, and when its landing was last in doubt, beside the landings
//! the store keeps ([`RecallEdge`]). A place is named only by what this world showed: a portal
//! the character used or its server published, or its own marketplace. A seeded table names
//! nothing, as a custom world may have made another place of the same dungeon.

use pyreal_primitives::Position;

use super::{EdgeSource, PortalEdge, PortalSighting, PortalStore, Recall, RecallEdge};
use crate::path::global_distance;
use crate::traits::Trait;

/// How far apart two landings are, metres, for a recall to lead somewhere else than it did.
const SAME_LANDING: f32 = 10.0;
/// How near one another two landings out of doors are, metres, to be one place.
const SAME_SPOT: f32 = 20.0;
/// What a portal someone summoned is called: many stand at one spot in turn, each to its own place.
const SUMMONED: &str = "Gateway";

/// What set a recall last: the portal it was tied to, or nothing known when the tie or landing
/// kept for it was found wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecallTie {
    pub character: String,
    pub recall: Recall,
    /// The portal's name, when the tie was to one whose name says something.
    pub portal: Option<String>,
    /// A landing learned before this, in seconds since 1970, no longer holds.
    pub since: u64,
}

/// What is known of where a recall leads.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RecallPlace {
    /// Where it lands, when known.
    pub to: Option<Position>,
    /// The place's name, as this world's own portals name it.
    pub name: Option<String>,
    /// The portal it was tied to.
    pub portal: Option<String>,
}

/// The place a portal's name says it leads to: `Portal to Arwic` and `Arwic Portal` both say
/// Arwic. `None` for a name that says no place (`Gateway`, `Surface Portal`, `Dungeon Exit`).
#[must_use]
pub fn portal_place(name: &str) -> Option<&str> {
    let name = name.trim();
    let place = name
        .strip_prefix("Portal to ")
        .or_else(|| name.strip_suffix(" Portal"))
        .unwrap_or(name)
        .trim();
    let last = place.rsplit(' ').next().unwrap_or("").to_lowercase();
    let whole = place.to_lowercase();
    let none = whole.is_empty()
        || last == "exit"
        || ["portal", "surface", "the surface", "gateway", "entrance"].contains(&whole.as_str());
    (!none).then_some(place)
}

const fn indoors(at: &Position) -> bool {
    at.cell.0 & 0xFFFF >= 0x100
}

/// Whether two landings are in one place: one dungeon, or one spot out of doors.
fn same_place(a: &Position, b: &Position) -> bool {
    match (indoors(a), indoors(b)) {
        (true, true) => a.cell.0 >> 16 == b.cell.0 >> 16,
        (false, false) => global_distance(a, b) < SAME_SPOT,
        _ => false,
    }
}

impl PortalStore {
    /// What `character`'s recalls are tied to.
    #[must_use]
    pub fn ties(&self) -> &[RecallTie] {
        &self.ties
    }

    fn tie(&self, character: &str, recall: Recall) -> Option<&RecallTie> {
        self.ties
            .iter()
            .find(|t| t.character == character && t.recall == recall)
    }

    /// `character`'s `recall` was set at `now`: by the portal named `portal`, if one, to land at
    /// `to`, if known. What was known of it before no longer holds.
    pub fn tie_recall(
        &mut self,
        character: &str,
        recall: Recall,
        portal: Option<&str>,
        to: Option<&Position>,
        now: u64,
    ) {
        // A landing learned in this same second goes too.
        let last = self
            .recalls
            .iter()
            .find(|r| r.character == character && r.recall == recall)
            .map_or(0, |r| r.verified);
        let tie = RecallTie {
            character: character.to_owned(),
            recall,
            portal: portal
                .filter(|p| portal_place(p).is_some())
                .map(str::to_owned),
            since: now.max(last + 1),
        };
        self.revision.0 += 1;
        match self
            .ties
            .iter_mut()
            .find(|t| t.character == character && t.recall == recall)
        {
            Some(t) => *t = tie,
            None => self.ties.push(tie),
        }
        if let Some(to) = to {
            self.set_landing(character, recall, to, now);
        }
        self.drop_doubted();
    }

    /// Where `character`'s `recall` leads is no longer known, as of `now`; whether anything was
    /// known of it.
    pub fn forget_recall(&mut self, character: &str, recall: Recall, now: u64) -> bool {
        let known = self.recall_destination(character, recall).is_some()
            || self
                .tie(character, recall)
                .is_some_and(|t| t.portal.is_some());
        if known {
            self.tie_recall(character, recall, None, None, now);
        }
        known
    }

    /// `character`'s `recall` sent it to `arrival` at `now`. Landing somewhere else than the
    /// store said, it is no longer tied to the portal the store named.
    pub fn learn_recall(&mut self, character: &str, recall: Recall, arrival: &Position, now: u64) {
        self.revision.0 += 1;
        let elsewhere = self
            .recall_destination(character, recall)
            .is_some_and(|to| global_distance(&to, arrival) > SAME_LANDING);
        if elsewhere {
            for t in &mut self.ties {
                if t.character == character && t.recall == recall {
                    t.portal = None;
                }
            }
        }
        self.set_landing(character, recall, arrival, now);
    }

    fn set_landing(&mut self, character: &str, recall: Recall, to: &Position, now: u64) {
        let verified = self
            .tie(character, recall)
            .map_or(now, |t| now.max(t.since));
        if let Some(r) = self
            .recalls
            .iter_mut()
            .find(|r| r.character == character && r.recall == recall)
        {
            if global_distance(&r.to, to) > SAME_LANDING {
                r.copy = 0;
            }
            r.to = *to;
            r.verified = verified;
            r.uses += 1;
            return;
        }
        self.recalls.push(RecallEdge {
            character: character.to_owned(),
            recall,
            to: *to,
            copy: 0,
            verified,
            uses: 1,
        });
    }

    /// Let go of the landings learned before their recall was last tied.
    pub(super) fn drop_doubted(&mut self) {
        let ties = &self.ties;
        self.recalls.retain(|r| {
            !ties
                .iter()
                .any(|t| t.character == r.character && t.recall == r.recall && t.since > r.verified)
        });
    }

    /// Take in another copy's ties: of one both know, the later is kept.
    pub(super) fn take_in_ties(&mut self, other: &Self) {
        for t in &other.ties {
            match self
                .ties
                .iter_mut()
                .find(|o| o.character == t.character && o.recall == t.recall)
            {
                Some(o) if t.since > o.since => *o = t.clone(),
                Some(_) => {}
                None => self.ties.push(t.clone()),
            }
        }
        self.drop_doubted();
    }

    /// Whether Portal Recall returns to `portal` once it is used, as far as any edge of its class
    /// says; `true` for one nothing is known of.
    #[must_use]
    pub fn recallable(&self, portal: &PortalSighting) -> bool {
        !self.portals.iter().any(|e| {
            e.traits.contains(&Trait::NoRecall)
                && match (e.wcid, portal.wcid) {
                    (Some(a), Some(b)) => a == b,
                    _ => e.same_portal(portal.wcid, &portal.position),
                }
        })
    }

    /// Where `portal` sends, by the most trusted edge that says. `None` for a summoned portal: the
    /// one that stood at its spot before may have led elsewhere.
    #[must_use]
    pub fn portal_destination(&self, portal: &PortalSighting) -> Option<(EdgeSource, Position)> {
        if portal.name == SUMMONED {
            return None;
        }
        self.portals
            .iter()
            .filter(|e| e.retired.is_none() && e.same_portal(portal.wcid, &portal.position))
            .filter_map(|e| Some((e, e.to?)))
            .max_by_key(|(e, _)| (e.source, e.verified))
            .map(|(e, to)| (e.source, to))
    }

    /// The name this world's own portals give the place at `at`: the marketplace where a
    /// character's marketplace recall landed there, else the place the portals leading there name.
    /// A portal within the same dungeon names nothing.
    #[must_use]
    pub fn place_name(&self, at: &Position) -> Option<String> {
        let market = |r: &RecallEdge| r.recall == Recall::Marketplace && same_place(&r.to, at);
        if indoors(at) && self.recalls.iter().any(market) {
            return Some(String::from("Marketplace"));
        }
        // A name made of a place's (`Portal to Arwic`) before one that may be the portal's own.
        let says_where =
            |e: &PortalEdge| e.name.starts_with("Portal to ") || e.name.ends_with(" Portal");
        self.portals
            .iter()
            .filter(|e| e.source != EdgeSource::Hint)
            .filter(|e| e.to.is_some_and(|to| same_place(&to, at)) && !same_place(&e.from, at))
            .filter_map(|e| Some((e, portal_place(&e.name)?)))
            .max_by_key(|(e, _)| (says_where(e), e.source, e.verified))
            .map(|(_, name)| name.to_owned())
    }

    /// What is known of where `character`'s `recall` leads; `None` for nothing.
    #[must_use]
    pub fn recall_place(&self, character: &str, recall: Recall) -> Option<RecallPlace> {
        let to = self.recall_destination(character, recall);
        let portal = self.tie(character, recall).and_then(|t| t.portal.clone());
        if to.is_none() && portal.is_none() {
            return None;
        }
        let name = portal
            .as_deref()
            .and_then(portal_place)
            .map(str::to_owned)
            .or_else(|| self.place_name(&to?));
        Some(RecallPlace { to, name, portal })
    }
}

#[cfg(test)]
#[path = "ties_tests.rs"]
mod tests;
