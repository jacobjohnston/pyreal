//! The character's recalls learned from what the player does without a journey: where a recall
//! the player sets off lands the character, a portal tie's recall from the destination of the
//! portal tied to, Lifestone Recall's from the lifestone tied to, the lifestone recall's from
//! where the character stood when a lifestone took its spirit, and the positions the server keeps
//! for the character. Each is kept in this world's portal store for the character, as a
//! journey's own recalls are, so a journey can start with any of them.

use std::collections::BTreeMap;
use std::sync::Arc;

use pyreal_navigation::{global_distance, EdgeSource, PortalSighting, Recall, RecallPlace};
use pyreal_primitives::{ObjectId, Position};

use super::{unix_now, PortalSeen, Travel, PORTAL_RECALL};

/// The spell that sends a character to the lifestone it tied to.
pub const LIFESTONE_RECALL: u32 = 1635;

/// The linking spells and the recall each sets the landing of: Primary Portal Tie to Primary
/// Portal Recall, Secondary Portal Tie to Secondary Portal Recall, Lifestone Tie to Lifestone
/// Recall.
pub const TIES: [(u32, u32); 3] = [(47, 48), (2646, 2647), (2644, LIFESTONE_RECALL)];

/// The spells whose tooltip says where a recall leads, by the recall: the tie, which says what it
/// is tied to, then the recall itself and the spells that summon a portal to the same place.
const SPELLS: [(Recall, Option<u32>, &[u32]); 5] = [
    (Recall::Spell(48), Some(47), &[48, 157, 158, 1637]),
    (Recall::Spell(2647), Some(2646), &[2647, 2648, 2649, 2650]),
    (
        Recall::Spell(LIFESTONE_RECALL),
        Some(2644),
        &[LIFESTONE_RECALL],
    ),
    (Recall::Spell(PORTAL_RECALL), None, &[PORTAL_RECALL]),
    // Lifestone Sending, to the lifestone last used.
    (Recall::Lifestone, None, &[1636]),
];

/// What a spell's tooltip says of a place: what a tie spell is tied to now, or where a recall or
/// a summoned portal leads.
#[derive(Debug, Clone, PartialEq)]
pub struct SpellPlace {
    pub ties: bool,
    pub place: RecallPlace,
}

/// The spells whose place is known, by spell.
pub type SpellPlaces = BTreeMap<u32, SpellPlace>;

/// The spells' places as last worked out, for a character, a world and its store's revision.
#[derive(Debug, Default)]
pub(super) struct ToldPlaces {
    of: (String, String, u64),
    places: Arc<SpellPlaces>,
}

/// The bit of a portal's restrictions (its appraisal's `PortalBitmask`) that says Portal Recall
/// does not return to it.
pub const NO_RECALL: i32 = 0x20;
/// How near a portal the body stands when walking into it takes it, metres.
pub const WALKED_INTO: f32 = 4.0;

/// The `Communication_WeenieError` codes that say a tie took: to a portal, to a lifestone.
const TOOK_PORTAL: u32 = 0x04A1;
const TOOK_LIFESTONE: u32 = 0x049D;
/// The codes that say a recall has no tie to go by.
const NO_PORTAL_TIE: u32 = 0x04A3;
const NO_LIFESTONE_TIE: u32 = 0x049E;
/// What ACE's server says in chat, in place of those codes, when a tie took.
const TOOK_PORTAL_LINE: &str = "You have successfully linked with the portal.";
const TOOK_LIFESTONE_LINE: &str = "You have successfully linked with the life stone.";

/// A chat line of the magic kind, which a lifestone's word to the character who used it is.
const MAGIC_LINE: u8 = pyreal_client_contract::chat::failure::MAGIC_CHAT_TYPE;

/// The recall request `r` sets off, if any: the lifestone or marketplace command, a hub's command
/// typed, a spell cast on oneself that `recall_spell` says is a recall, or an item used whose
/// spell (`item_spell`, for an item used from the pack) is one, or that is a `gem` to a hub.
#[must_use]
pub fn recall_set_off(
    r: &pyreal_client_model::Request,
    recall_spell: &dyn Fn(u32) -> bool,
    item_spell: &dyn Fn(ObjectId) -> Option<u32>,
    gem: &dyn Fn(ObjectId) -> Option<Recall>,
) -> Option<Recall> {
    use pyreal_client_model::Request as R;
    match r {
        R::TeleToLifestone(_) => Some(Recall::Lifestone),
        R::TeleToMarketplace(_) => Some(Recall::Marketplace),
        R::CastUntargetedSpell(m) if recall_spell(m.spell_id) => Some(Recall::Spell(m.spell_id)),
        R::UseEvent(u) => item_spell(u.object)
            .filter(|s| recall_spell(*s))
            .map(Recall::Spell)
            .or_else(|| gem(u.object)),
        R::Talk(t) => Recall::of_command(&t.message).filter(|r| matches!(r, Recall::Hub(_))),
        _ => None,
    }
}

/// What a tie spell was cast at.
#[derive(Debug, Clone, PartialEq)]
pub enum TieTarget {
    /// A lifestone, standing here.
    Lifestone(Position),
    /// A portal.
    Portal(PortalSighting),
}

/// A tie cast: the recall it sets, where that recall will land when known, the portal tied to,
/// and when.
#[derive(Debug, Clone, PartialEq)]
struct TieCast {
    recall: Recall,
    to: Option<Position>,
    portal: Option<String>,
    when: f64,
}

/// The recall the player set off, a tie cast and a lifestone used, each until what follows from
/// it has been seen or its time is up.
#[derive(Debug, Default)]
pub(super) struct RecallWatch {
    /// The recall used and when, wall seconds.
    used: Option<(Recall, f64)>,
    /// The recall whose teleport is under way, and where the body stood as it began.
    going: Option<(Recall, Position)>,
    tie: Option<TieCast>,
    /// A lifestone used, and when.
    attune: Option<(Position, f64)>,
    /// When a teleport that is no recall and no portal was last asked for (to a house, say).
    elsewhere: Option<f64>,
    /// Where the body last stood out of portal space, and whether it was in portal space.
    stood: Option<Position>,
    in_space: bool,
    /// The portal the body stood at as portal space began with nothing else to explain it.
    walked: Option<PortalSeen>,
}

impl RecallWatch {
    /// How long after a recall is set off its teleport may begin, seconds: a spell is cast, a
    /// command's recall played out, first.
    pub const WAIT: f64 = 30.0;
    /// How far the body must land from where it stood, metres, for the teleport to have taken it.
    pub const MOVED: f32 = 15.0;
    /// How long after a tie is cast or a lifestone used the server's word of it may come, seconds.
    pub const ANSWER: f64 = 15.0;
    /// How near a lifestone the body stands when it takes the character's spirit, metres.
    pub const NEAR: f32 = 10.0;
    /// How near one another two landings of one portal are, metres.
    pub const SAME_LANDING: f32 = 10.0;

    fn used(&mut self, recall: Recall, now: f64) {
        self.used = Some((recall, now));
        self.going = None;
    }

    /// The server's word at `now` that a tie took, to a lifestone or to a portal: the tie cast,
    /// when it was of that kind and in time.
    fn took(&mut self, lifestone: bool, now: f64) -> Option<TieCast> {
        if self
            .tie
            .as_ref()
            .is_some_and(|t| now - t.when > Self::ANSWER)
        {
            self.tie = None;
        }
        self.tie
            .take_if(|t| lifestone == (t.recall == Recall::Spell(LIFESTONE_RECALL)))
    }

    /// The server's word at `now` that a recall has no tie, to a lifestone or to a portal: the
    /// recall set off, when it goes by such a tie.
    fn untied(&mut self, lifestone: bool, now: f64) -> Option<Recall> {
        let by_tie = |r: Recall| {
            r == Recall::Spell(PORTAL_RECALL)
                || TIES.iter().any(|(_, recall)| r == Recall::Spell(*recall))
        };
        self.used
            .take_if(|(r, when)| {
                now - *when <= Self::WAIT
                    && by_tie(*r)
                    && lifestone == (*r == Recall::Spell(LIFESTONE_RECALL))
            })
            .map(|(r, _)| r)
    }

    /// A line from the server (`ty` its kind) at `now`, the body at `body`: a lifestone's word
    /// after it was used answers the lifestone recall, landing where the body stands.
    fn line(&mut self, ty: u8, body: Option<&Position>, now: f64) -> Option<(Recall, Position)> {
        if self
            .attune
            .as_ref()
            .is_some_and(|(_, when)| now - when > Self::ANSWER)
        {
            self.attune = None;
        }
        if ty != MAGIC_LINE {
            return None;
        }
        let (stone, _) = self.attune.as_ref()?;
        let body = body?;
        if global_distance(body, stone) > Self::NEAR {
            return None;
        }
        self.attune = None;
        Some((Recall::Lifestone, *body))
    }

    /// The body at `at` at `now`, in portal space or not: the recall set off and where it landed
    /// the character, once it has.
    fn frame(
        &mut self,
        at: &Position,
        in_portal_space: bool,
        now: f64,
    ) -> Option<(Recall, Position)> {
        if let Some((_, before)) = &self.going {
            if in_portal_space {
                return None;
            }
            let landed = global_distance(at, before) > Self::MOVED;
            let (recall, _) = self.going.take()?;
            return landed.then_some((recall, *at));
        }
        let (_, when) = self.used.as_ref()?;
        if now - when > Self::WAIT {
            self.used = None;
            return None;
        }
        if in_portal_space {
            let (recall, _) = self.used.take()?;
            self.going = Some((recall, *at));
        }
        None
    }
}

impl Travel {
    /// The player set off `recall` (a command typed, a spell cast, an item that casts one used)
    /// at `now`, wall seconds: where it lands the character is learned once it has.
    pub fn recall_used(&mut self, recall: Recall, now: f64) {
        self.recall_watch.used(recall, now);
        // The next portal space is the recall's, not that of a portal used and not yet reached.
        self.outside_use.take_if(|u| !u.in_space);
    }

    /// The player asked at `now` for a teleport whose landing no recall shares: to a house, a
    /// mansion, the allegiance's hometown or an arena.
    pub fn sent_elsewhere(&mut self, now: f64) {
        self.recall_watch.elsewhere = Some(now);
    }

    /// The player cast `spell` at `target` at `now`: a portal tie at a portal, or the lifestone
    /// tie at a lifestone, sets the recall it ties once the server says it took. A portal this
    /// world's store knows no destination of leaves the landing unknown.
    pub fn spell_cast_at(&mut self, spell: u32, target: &TieTarget, now: f64) {
        let Some(&(_, recall)) = TIES.iter().find(|(tie, _)| *tie == spell) else {
            return;
        };
        let (to, portal) = match target {
            TieTarget::Lifestone(at) if recall == LIFESTONE_RECALL => (Some(*at), None),
            TieTarget::Portal(p) if recall != LIFESTONE_RECALL => (
                self.portals.portal_destination(p).map(|(_, to)| to),
                Some(p.name.clone()),
            ),
            _ => return,
        };
        self.recall_watch.tie = Some(TieCast {
            recall: Recall::Spell(recall),
            to,
            portal,
            when: now,
        });
    }

    /// The server said at `now` that a tie of `character`'s took, to a lifestone or to a portal.
    fn tie_took(&mut self, lifestone: bool, now: f64, character: &str) {
        let Some(t) = self.recall_watch.took(lifestone, now) else {
            return;
        };
        if character.is_empty() || self.portals.world.is_empty() {
            return;
        }
        tracing::info!(
            target: "travel",
            "{} tied to {:?}, landing at {:?}; learned",
            t.recall.word(),
            t.portal.as_deref().unwrap_or("a lifestone"),
            t.to
        );
        self.portals.tie_recall(
            character,
            t.recall,
            t.portal.as_deref(),
            t.to.as_ref(),
            unix_now(),
        );
        self.save_store();
    }

    /// The server's error codes this frame, at `now`: the tie they say took is learned for
    /// `character`, and a recall they say has no tie is forgotten.
    pub fn server_errors(&mut self, codes: &[u32], now: f64, character: &str) {
        for code in codes {
            match *code {
                TOOK_PORTAL | TOOK_LIFESTONE => {
                    self.tie_took(*code == TOOK_LIFESTONE, now, character);
                }
                NO_PORTAL_TIE | NO_LIFESTONE_TIE => {
                    let untied = self.recall_watch.untied(*code == NO_LIFESTONE_TIE, now);
                    if let Some(recall) = untied {
                        self.forget_recall_for(character, recall);
                    }
                }
                _ => {}
            }
        }
    }

    /// The player used the lifestone standing at `at`, at `now`: the lifestone recall lands
    /// where the character stands when the lifestone takes its spirit.
    pub fn lifestone_used(&mut self, at: Position, now: f64) {
        self.recall_watch.attune = Some((at, now));
    }

    /// The server's lines this frame, each its kind and words, at `now`, the body at `body`: what
    /// a lifestone or a tie said took is learned for `character`.
    pub fn server_lines(
        &mut self,
        lines: &[(u8, &str)],
        body: Option<&Position>,
        now: f64,
        character: &str,
    ) {
        for (ty, text) in lines {
            let text = &text.trim();
            if self.told_copy(text, now) {
                continue;
            }
            if *ty == MAGIC_LINE && [TOOK_PORTAL_LINE, TOOK_LIFESTONE_LINE].contains(text) {
                self.tie_took(*text == TOOK_LIFESTONE_LINE, now, character);
                continue;
            }
            if let Some((recall, landing)) = self.recall_watch.line(*ty, body, now) {
                self.learn_recall_for(character, recall, &landing);
            }
        }
    }

    /// The body at `at` at `now`, in portal space or not: where the recall the player set off
    /// landed `character` is learned once it has.
    pub fn recall_landing(&mut self, at: &Position, portal_space: bool, now: f64, character: &str) {
        if let Some((recall, landing)) = self.recall_watch.frame(at, portal_space, now) {
            self.learn_recall_for(character, recall, &landing);
        }
    }

    /// The positions the server keeps for the character, by type, as its qualities carry them:
    /// the lifestone it last used (`Sanctuary`, 4) is where the lifestone command lands it, the
    /// lifestone it tied to (`LinkedLifestone`, 15) Lifestone Recall's, and the last portal it
    /// took (`LastPortal`, 9) Portal Recall's. Learned for `character` where they differ from
    /// what the store holds.
    pub fn recall_positions(&mut self, character: &str, positions: &[(u32, Position)]) {
        /// The position types and the recall each is the landing of.
        const LANDINGS: [(u32, Recall); 3] = [
            (4, Recall::Lifestone),
            (15, Recall::Spell(LIFESTONE_RECALL)),
            (9, Recall::Spell(PORTAL_RECALL)),
        ];
        for (kind, at) in positions {
            let Some((_, recall)) = LANDINGS.iter().find(|(k, _)| k == kind) else {
                continue;
            };
            if self.portals.recall_destination(character, *recall) != Some(*at) {
                self.learn_recall_for(character, *recall, at);
            }
        }
    }

    /// `character` used `portal` and it sent them to `to`: Portal Recall goes there from now on,
    /// unless the portal is one that spell does not return to, as `no_recall` (its own
    /// description) or the world's portal list says.
    pub(super) fn learn_last_portal(
        &mut self,
        character: &str,
        portal: &PortalSighting,
        no_recall: bool,
        to: &Position,
    ) {
        if character.is_empty() || no_recall || !self.portals.recallable(portal) {
            return;
        }
        self.portals.tie_recall(
            character,
            Recall::Spell(PORTAL_RECALL),
            Some(&portal.name),
            Some(to),
            unix_now(),
        );
    }

    /// The body at `at` at `now`, in portal space or not: where it last stood out of portal space,
    /// when portal space begins now and no journey, portal used, recall or other teleport asked
    /// for explains it. A portal there may have been walked into ([`Self::walked_into`]).
    pub fn left_unexplained(
        &mut self,
        at: &Position,
        portal_space: bool,
        now: f64,
    ) -> Option<Position> {
        let w = &mut self.recall_watch;
        let was_in = std::mem::replace(&mut w.in_space, portal_space);
        let began = portal_space && !was_in;
        let stood = if portal_space {
            w.stood
        } else {
            w.stood.replace(*at)
        };
        let recent = |when: f64| now - when <= RecallWatch::WAIT;
        let asked = w.used.as_ref().is_some_and(|(_, when)| recent(*when))
            || w.going.is_some()
            || w.elsewhere.is_some_and(recent);
        let free = began && !asked && self.trip.is_none() && self.outside_use.is_none();
        stood.filter(|_| free)
    }

    /// The body stood at `portal` as portal space began with nothing else to explain it.
    pub fn walked_into(&mut self, portal: PortalSeen) {
        self.recall_watch.walked = Some(portal);
    }

    /// The body is at `at`, in portal space or not: once out of it after [`Self::walked_into`], a
    /// landing where the portal is known to send says it took the character, and is learned as a
    /// use. Anywhere else, a portal whose destination this world showed took no part; one with
    /// none leaves where Portal Recall goes in doubt, so it is forgotten.
    pub fn walked_landing(&mut self, at: &Position, portal_space: bool, character: &str) {
        if portal_space {
            return;
        }
        let Some(seen) = self.recall_watch.walked.take() else {
            return;
        };
        let portal = &seen.sighting;
        let known = self.portals.portal_destination(portal);
        if known.is_some_and(|(_, to)| global_distance(&to, at) <= RecallWatch::SAME_LANDING) {
            tracing::info!(target: "travel", "walked into portal {:?}; learned", portal.name);
            self.portals.learn_use(portal, at, unix_now());
            self.landed_by(super::copies::By::Portal(portal.clone()));
            self.learn_last_portal(character, portal, seen.no_recall, at);
            self.save_store();
        } else if known.is_none_or(|(source, _)| source == EdgeSource::Hint)
            && !seen.no_recall
            && self.portals.recallable(portal)
        {
            self.forget_recall_for(character, Recall::Spell(PORTAL_RECALL));
        }
    }

    /// The spells whose tooltip can say where they lead `character`, or what they are tied to.
    #[must_use]
    pub fn spell_places(&self, character: &str) -> SpellPlaces {
        let mut out = SpellPlaces::new();
        for (recall, tie, spells) in SPELLS {
            let Some(place) = self.portals.recall_place(character, recall) else {
                continue;
            };
            let said = |ties| SpellPlace {
                ties,
                place: place.clone(),
            };
            out.extend(tie.map(|s| (s, said(true))));
            out.extend(spells.iter().map(|s| (*s, said(false))));
        }
        out
    }

    /// Work [`Self::spell_places`] out again for `character` where the store has changed.
    pub fn note_spell_places(&mut self, character: &str) {
        let revision = self.portals.revision();
        let (name, world, at) = &self.told_places.of;
        if name == character && *world == self.portals.world && *at == revision {
            return;
        }
        self.told_places = ToldPlaces {
            of: (character.to_owned(), self.portals.world.clone(), revision),
            places: Arc::new(self.spell_places(character)),
        };
    }

    /// The spells' places as last noted ([`Self::note_spell_places`]).
    #[must_use]
    pub const fn told_spell_places(&self) -> &Arc<SpellPlaces> {
        &self.told_places.places
    }

    fn forget_recall_for(&mut self, character: &str, recall: Recall) {
        if self.portals.forget_recall(character, recall, unix_now()) {
            tracing::info!(target: "travel", "{} leads nowhere known; forgotten", recall.word());
            self.save_store();
        }
    }

    fn learn_recall_for(&mut self, character: &str, recall: Recall, landing: &Position) {
        if character.is_empty() || self.portals.world.is_empty() {
            return;
        }
        tracing::info!(
            target: "travel",
            "{} lands at {:08X} {:?}; learned",
            recall.word(),
            landing.cell.0,
            landing.frame.origin
        );
        self.portals
            .learn_recall(character, recall, landing, unix_now());
        self.save_store();
    }
}

#[cfg(test)]
#[path = "recalls_tests.rs"]
mod tests;
