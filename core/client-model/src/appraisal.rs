//! The assess profile and its highlight bitfields.
//!
//! `AppraisalProfile` is a **second, transient** property bag holding only what the server chose to
//! reveal. The protocol crate decodes it ([`pyreal_protocol::types::AppraisalProfile`]); this
//! module owns the highlight lookup, the assess round trip and the two polling rules.

use crate::world::World;
use crate::{Notice, NoticeSink, RequestSink};
use pyreal_primitives::{LocalTime, ObjectId};
use pyreal_protocol::types::AppraisalProfile;
use std::collections::BTreeMap;

/// The re-assess interval **while in combat mode** with a creature or character panel active:
/// re-sends `Item_Appraise` every **0.75 s**. Out of combat
/// it does not poll at all.
pub const COMBAT_REASSESS_INTERVAL: f64 = 0.75;

/// How long after the last request for an item a look at it (a selection or an examine) asks
/// again, in seconds. A look sooner shows the answer in hand.
pub const LOOK_GAP: f64 = 2.0;

/// How long a request is waited on before a look may ask again, in seconds: until then a look at
/// the same item waits on the request already sent.
pub const LOOK_WAIT: f64 = 5.0;

/// Which of the three highlight bitfields a property is drawn from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighlightField {
    Armor,
    Weapon,
    Resist,
}

/// One row of the profile's integer and float enchantment-mod queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Highlight {
    pub field: HighlightField,
    /// The low bit: "this stat is enchanted, draw it highlighted".
    pub low: u32,
    /// The high bit: "the enchantment is beneficial (green) rather than harmful (red)".
    pub high: u32,
}

/// Behavior: the three **int** properties with a highlight.
#[must_use]
pub fn int_highlight(property: u32) -> Option<Highlight> {
    use HighlightField::{Armor, Weapon};
    Some(match property {
        // ArmorLevel
        0x1C => Highlight {
            field: Armor,
            low: 0x1,
            high: 0x1_0000,
        },
        // Damage
        0x2C => Highlight {
            field: Weapon,
            low: 0x8,
            high: 0x8_0000,
        },
        // WeaponSkill
        0x31 => Highlight {
            field: Weapon,
            low: 0x4,
            high: 0x4_0000,
        },
        _ => return None,
    })
}

/// Behavior: the 27 **float** properties with a highlight.
///
/// The names for the weapon bits do not line up with the property the client maps them to;
/// this table is what the client *does* (the property names are not what the bits highlight).
#[must_use]
pub fn float_highlight(property: u32) -> Option<Highlight> {
    use HighlightField::{Armor, Resist, Weapon};
    let (field, low) = match property {
        0x0D => (Armor, 0x2),     // ArmorModVsSlash
        0x0E => (Armor, 0x4),     // ArmorModVsPierce
        0x0F => (Armor, 0x8),     // ArmorModVsBludgeon
        0x10 => (Armor, 0x10),    // ArmorModVsCold
        0x11 => (Armor, 0x20),    // ArmorModVsFire
        0x12 => (Armor, 0x40),    // ArmorModVsAcid
        0x13 => (Armor, 0x80),    // ArmorModVsElectric
        0xA5 => (Armor, 0x100),   // ArmorModVsNether
        0x16 => (Weapon, 0x10),   // DamageVariance
        0x1D => (Weapon, 0x2),    // DamageMod
        0x3E => (Weapon, 0x1),    // WeaponDefense
        0x3F => (Weapon, 0x20),   // WeaponMagicDefense
        0x40 => (Resist, 0x1),    // ResistSlash
        0x41 => (Resist, 0x2),    // ResistPierce
        0x42 => (Resist, 0x4),    // ResistBludgeon
        0x43 => (Resist, 0x8),    // ResistFire
        0x44 => (Resist, 0x10),   // ResistCold
        0x45 => (Resist, 0x20),   // ResistAcid
        0x46 => (Resist, 0x40),   // ResistElectric
        0x47 => (Resist, 0x80),   // ResistHealthBoost
        0x48 => (Resist, 0x100),  // ResistStaminaDrain
        0x49 => (Resist, 0x200),  // ResistStaminaBoost
        0x4A => (Resist, 0x400),  // ResistManaDrain
        0x4B => (Resist, 0x800),  // ResistManaBoost
        0x90 => (Resist, 0x1000), // ManaConversionMod
        0x98 => (Resist, 0x2000), // ElementalDamageMod
        0xA6 => (Resist, 0x4000), // ResistNether
        _ => return None,
    };
    Some(Highlight {
        field,
        low,
        high: low << 16,
    })
}

/// How a highlighted stat is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighlightState {
    /// Not enchanted; draw plainly.
    Plain,
    /// Enchanted and beneficial — green.
    Beneficial,
    /// Enchanted and harmful — red.
    Harmful,
}

/// The hook appraisal bitfield: what a hooked item can be used as.
pub mod hook_appraisal {
    pub const INSCRIBABLE: u32 = 0x1;
    pub const HEALER: u32 = 0x2;
    pub const FOOD: u32 = 0x4;
    pub const LOCKPICK: u32 = 0x8;
}

/// The enchantment bit index — the creature profile's nine attribute bits.
pub mod creature_enchantment {
    pub const STRENGTH: u32 = 0x1;
    pub const ENDURANCE: u32 = 0x2;
    pub const QUICKNESS: u32 = 0x4;
    pub const COORDINATION: u32 = 0x8;
    pub const FOCUS: u32 = 0x10;
    pub const SELF: u32 = 0x20;
    pub const MAX_HEALTH: u32 = 0x40;
    pub const MAX_STAMINA: u32 = 0x80;
    pub const MAX_MANA: u32 = 0x100;
}

/// `AppraisalLongDescDecorations` — the int property of the same name.
pub mod long_desc_decoration {
    pub const PREPEND_WORKMANSHIP: u32 = 0x1;
    pub const PREPEND_MATERIAL: u32 = 0x2;
    pub const APPEND_GEM_INFO: u32 = 0x4;
}

/// The transient appraisal cache: one profile per object the player has assessed.
#[derive(Debug, Clone, Default)]
pub struct AppraisalCache {
    profiles: BTreeMap<ObjectId, AppraisalProfile>,
    /// Which delivery each cached profile came in on.
    ///
    /// The client needs no such thing: its set-appraise-info path is
    /// *called by* the reply, so "a reply arrived" is the call itself. This build's panel is driven
    /// by a per-frame pull off `GameView` (the retired retail UI's `panels::examination`), and a pull
    /// cannot otherwise tell a second `0x00C9` carrying an identical profile -- which is exactly
    /// what the client's 0.75-second combat re-poll produces -- from the
    /// same profile being offered again on the next frame. This counter is that difference and
    /// nothing else; it is a seam artefact, declared rather than smuggled.
    deliveries: BTreeMap<ObjectId, u64>,
    /// How many `0x00C9` this cache has taken, in total.
    pub delivered: u64,
    /// The id the player has just asked about and whose reply is still outstanding. Written only
    /// by the examine-object path.
    pub examining: Option<ObjectId>,
    /// How many examine-object requests have started, in total.
    ///
    /// The client needs no such counter: it raises notice `0x5100013` synchronously, so the notice
    /// itself is the call. This
    /// build's identify panel is driven by a per-frame pull off
    /// `GameView`, and a pull comparing `Option<ObjectId>` cannot see **the same object examined
    /// twice** — which is the case that matters, because the examine-object notice handler
    /// clears the current appraisal id, and that is what re-opens a panel the player closed on a second
    /// look at the same thing.
    ///
    /// It is the same seam artefact as [`Self::deliveries`], for the same reason and in the other
    /// direction, and it is declared rather than smuggled.
    pub examine_serial: u64,
    /// When the combat poll last fired.
    last_poll: Option<LocalTime>,
    /// The examined id whose answer has not arrived yet: set by the examine-object path, and
    /// cleared by that object's `0x00C9` or by a cancel. Raising it from none puts the busy
    /// cursor up and clearing it takes it down, so it is the busy cursor's half of an examine.
    pub awaiting_answer: Option<ObjectId>,
    /// Where each cached profile came from and whether its object has changed since.
    origins: BTreeMap<ObjectId, Origin>,
    /// The ids a kept answer was offered for this session: each is offered once.
    offered: std::collections::BTreeSet<ObjectId>,
    /// When each answer was last marked out of date, by [`Self::clock`].
    marked: BTreeMap<ObjectId, f64>,
    /// Each answer's object description as it was when the answer came.
    stamps: BTreeMap<ObjectId, crate::appraisal_store::Stamp>,
    /// The answers kept between sessions.
    pub kept: crate::appraisal_store::AppraisalStore,
    /// The answers about the account's own storage, kept for every character of the account
    /// while an interface asks ([`Self::account_storage`]).
    pub account: crate::appraisal_store::AppraisalStore,
    /// An interface keeps the account's storage's answers, and the vendor open now that is it.
    pub account_kept: bool,
    pub account_storage: Option<ObjectId>,
    /// The local clock, in seconds, as of the last world tick: what the look limit is timed by.
    pub clock: f64,
    /// When each item was last asked about, and whether that request has been answered.
    asks: BTreeMap<ObjectId, Ask>,
    /// How many experience updates the server has sent for each item.
    xp_updates: BTreeMap<ObjectId, u64>,
    /// The item the player selected, to be looked at on the next tick.
    pub look_pending: Option<ObjectId>,
}

/// The last request sent for an object.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Ask {
    at: f64,
    answered: bool,
}

/// Int64 `ItemTotalXp`, an item's own experience.
pub const ITEM_TOTAL_XP: u32 = 4;

/// How long an item that changed is left before it is asked about unprompted, in seconds: a run
/// of changes (a round of spells, a salvage run) is asked about once.
pub const SETTLE: f64 = 2.5;

/// Where a cached profile came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Origin {
    /// It was kept from an earlier session and has not been asked about since.
    pub remembered: bool,
    /// When the answer came, in seconds since 1970 (0 when the clock was not known).
    pub assessed: u64,
    /// The object changed after the answer came: a property, its stack, its owner, a spell cast
    /// on it.
    pub changed: bool,
    /// The next look should ask again: a kept answer old enough
    /// ([`crate::appraisal_store::Kept::worth_asking_again`]), or an item that has been out of
    /// the character's hands since.
    pub ask_again: bool,
}

impl AppraisalCache {
    #[must_use]
    pub fn get(&self, id: ObjectId) -> Option<&AppraisalProfile> {
        self.profiles.get(&id)
    }

    /// The objects with an answer.
    pub fn answered(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.profiles.keys().copied()
    }

    /// `Item_SetAppraiseInfo` (0x00C9) arrived. Whether `p` is now the answer in hand: one with
    /// nothing in it never takes a successful one's place, which is asked about again instead.
    pub fn set(&mut self, id: ObjectId, p: AppraisalProfile) -> bool {
        if let Some(a) = self.asks.get_mut(&id) {
            a.answered = true;
        }
        self.delivered += 1;
        self.deliveries.insert(id, self.delivered);
        if holds_nothing(&p) && self.get(id).is_some_and(|k| k.success_flag != 0) {
            self.doubt(id);
            return false;
        }
        self.profiles.insert(id, p);
        self.marked.remove(&id);
        self.origins.insert(
            id,
            Origin {
                assessed: self.kept.wall,
                ..Origin::default()
            },
        );
        true
    }

    /// `id` was where its changes are not told of: its answer is asked about again when it is
    /// next looked at.
    pub fn doubt(&mut self, id: ObjectId) {
        if let Some(o) = self.origins.get_mut(&id) {
            o.ask_again = true;
            self.marked.insert(id, self.clock);
        }
    }

    /// The answers from this session, or about what changed in it, that have been out of date for
    /// [`SETTLE`] with no further change.
    pub(crate) fn settled_out_of_date(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.marked.iter().filter_map(|(id, at)| {
            let o = self.origins.get(id)?;
            let due = o.changed || (o.ask_again && !o.remembered);
            (due && self.clock - at >= SETTLE).then_some(*id)
        })
    }

    /// The server sent `id`'s property `property`, one that counts down (its mana, its lifespan):
    /// its answer says so from now on.
    pub fn counted_down(&mut self, id: ObjectId, property: u32, value: i32) {
        let kept = self.kept.entries.get_mut(&id).map(|k| &mut k.profile);
        for p in self.profiles.get_mut(&id).into_iter().chain(kept) {
            let Some(ints) = p.tables.ints.as_mut() else {
                continue;
            };
            match ints.entries.iter_mut().find(|(k, _)| *k == property) {
                Some((_, v)) => *v = value,
                None => ints.entries.push((property, value)),
            }
        }
    }

    /// Where the cached profile for `id` came from.
    #[must_use]
    pub fn origin(&self, id: ObjectId) -> Option<Origin> {
        self.origins.get(&id).copied()
    }

    /// A kept answer for `id`, whose description is now `stamp`: cached as a delivery of its own
    /// when it is about this same item, and dropped when it is not. Each id is offered once a
    /// session, and never over an answer that came this session. Whether it was cached.
    /// An answer about the account's storage is asked again at its first look each session.
    pub fn offer_kept(&mut self, id: ObjectId, stamp: &crate::appraisal_store::Stamp) -> bool {
        let account = !self.kept.entries.contains_key(&id);
        let store = if account { &self.account } else { &self.kept };
        if self.profiles.contains_key(&id) || !store.entries.contains_key(&id) {
            return false;
        }
        if !self.offered.insert(id) {
            return false;
        }
        let store = if account {
            &mut self.account
        } else {
            &mut self.kept
        };
        let Some(k) = store.entries.get(&id) else {
            return false;
        };
        if k.stamp != *stamp {
            store.forget(id);
            return false;
        }
        let origin = Origin {
            remembered: true,
            assessed: k.assessed,
            changed: false,
            ask_again: account || k.worth_asking_again(store.wall),
        };
        let p = k.profile.clone();
        self.stamps.insert(id, stamp.clone());
        self.profiles.insert(id, p);
        self.delivered += 1;
        self.deliveries.insert(id, self.delivered);
        self.origins.insert(id, origin);
        true
    }

    /// `id` changed after its answer came: the answer is marked so, and is no longer kept for
    /// the next session until it is asked about again.
    pub fn changed(&mut self, id: ObjectId) {
        if let Some(o) = self.origins.get_mut(&id) {
            o.changed = true;
            self.marked.insert(id, self.clock);
        }
        self.kept.forget(id);
        self.account.forget(id);
    }

    /// A request for `id` was sent at `now`.
    pub fn asked(&mut self, id: ObjectId, now: f64) {
        self.asks.insert(
            id,
            Ask {
                at: now,
                answered: false,
            },
        );
    }

    /// The server sent `id`'s new item experience (int64 `ItemTotalXp`): its answer says so from
    /// now on. A level gained is told of in chat.
    pub fn xp_updated(&mut self, id: ObjectId, total: i64) {
        *self.xp_updates.entry(id).or_default() += 1;
        let kept = self.kept.entries.get_mut(&id).map(|k| &mut k.profile);
        for p in self.profiles.get_mut(&id).into_iter().chain(kept) {
            let xp = p.tables.int64s.as_mut();
            let xp = xp.and_then(|t| t.entries.iter_mut().find(|(k, _)| *k == ITEM_TOTAL_XP));
            if let Some((_, v)) = xp {
                *v = total;
            }
        }
    }

    /// How many experience updates the server has sent for `id`.
    #[must_use]
    pub fn xp_updates(&self, id: ObjectId) -> u64 {
        self.xp_updates.get(&id).copied().unwrap_or(0)
    }

    /// Seconds since the last request for `id` was sent, if one was.
    #[must_use]
    pub fn asked_ago(&self, id: ObjectId) -> Option<f64> {
        self.asks.get(&id).map(|a| (self.clock - a.at).max(0.0))
    }

    /// A request for `id` is out and waited on at `now`.
    #[must_use]
    pub fn in_flight(&self, id: ObjectId, now: f64) -> bool {
        self.asks
            .get(&id)
            .is_some_and(|a| !a.answered && now - a.at < LOOK_WAIT)
    }

    /// Whether a look at `id` at `now` sends a request: none is out for it, and the last went at
    /// least [`LOOK_GAP`] ago, or nothing is known of it.
    #[must_use]
    pub fn may_look(&self, id: ObjectId, now: f64) -> bool {
        if self.in_flight(id, now) {
            return false;
        }
        !self.profiles.contains_key(&id)
            || self.asks.get(&id).is_none_or(|a| now - a.at >= LOOK_GAP)
    }

    /// Which delivery the cached profile for `id` came in on, or 0 for an object never appraised.
    /// See the field.
    #[must_use]
    pub fn delivery(&self, id: ObjectId) -> u64 {
        self.deliveries.get(&id).copied().unwrap_or(0)
    }

    pub fn clear(&mut self, id: ObjectId) {
        self.asks.remove(&id);
        self.profiles.remove(&id);
        self.deliveries.remove(&id);
        self.origins.remove(&id);
        self.marked.remove(&id);
        self.stamps.remove(&id);
    }

    /// The examination window's per-frame poll: while in combat mode and with a creature or character
    /// panel active, re-send `Item_Appraise` for the current target every **0.75 s**. Out of combat
    /// it does not poll.
    #[must_use]
    pub fn should_repoll(&mut self, in_combat: bool, creature_panel: bool, now: LocalTime) -> bool {
        if !in_combat || !creature_panel || self.examining.is_none() {
            return false;
        }
        match self.last_poll {
            Some(t) if now.0 - t.0 < COMBAT_REASSESS_INTERVAL => false,
            _ => {
                self.last_poll = Some(now);
                true
            }
        }
    }
}

/// Whether an answer has nothing in it, which is how the server says it has no such object where
/// it looked: an item in a corpse closed since, say.
#[must_use]
pub fn holds_nothing(p: &AppraisalProfile) -> bool {
    p.flags == 0 && p.success_flag == 0
}

/// How a property is highlighted, given the profile's three bitfields.
#[must_use]
pub fn highlight_state(p: &AppraisalProfile, h: Highlight) -> HighlightState {
    let field = match h.field {
        HighlightField::Armor => p.armor_enchantment,
        HighlightField::Weapon => p.weapon_enchantment,
        HighlightField::Resist => p.resist_enchantment,
    };
    let Some(bits) = field else {
        return HighlightState::Plain;
    };
    if bits & h.low == 0 {
        return HighlightState::Plain;
    }
    if bits & h.high == 0 {
        HighlightState::Harmful
    } else {
        HighlightState::Beneficial
    }
}

/// The assess panel's *strings* — the weapon-speed, clothing-priority and material-name
/// formatters and the rest of the appraisal system's formatting table — are **not** here.
///
/// Two of them are: [`crate::combat::weapon_time_to_string`] and
/// [`crate::combat::damage_type_to_string`], because their tables are known.
/// For the others only the function is known, not its table, so there is nothing to transcribe
/// and nothing is invented in their place; the panel belongs to the presentation layer and needs
/// the tables observed from retail first. What this module owns is the *data*: which properties
/// the profile carries and how each is highlighted.
impl World {
    /// The examine-object notice — store the id and send
    /// `Item_Appraise` (0x00C8).
    ///
    /// Examination is **not** an inventory request and is not gated by the request lock.
    ///
    /// ```text
    /// the examine-object notice:
    ///   if (id == 0) return;
    ///   if (awaiting_appraisal == 0) increment the UI busy count;
    ///   awaiting_appraisal = id;
    ///   send the appraise request for id;
    ///   current_appraisal = 0;
    /// ```
    ///
    /// All four examine routes come through here rather than sending the appraisal request
    /// directly; otherwise `examining` is never written and the request goes out with nothing
    /// waiting for the answer. This and `attempt_appraise` are otherwise **identical**:
    /// `attempt_appraise` is the single line
    /// `req.send(Request::Appraise(ItemAppraise { target }))` and neither is gated by the inventory
    /// lock, so this is that one line plus the two the client's notice handler adds.
    ///
    /// The `id == 0` guard is the client's first line and matters: `ObjectId(0)` is what a pick
    /// that found nothing carries.
    ///
    /// Unlike retail, the answer in hand is kept and shown while the new one is on its way, and
    /// the request is held back by [`AppraisalCache::may_look`]: one out per item, and none within
    /// [`LOOK_GAP`] of the last.
    pub fn examine_object(&mut self, req: &mut dyn RequestSink, id: ObjectId) {
        if id.0 == 0 {
            return;
        }
        self.appraisal.examining = Some(id);
        self.appraisal.examine_serial += 1;
        let now = self.appraisal.clock;
        let send = self.appraisal.may_look(id, now);
        if !send && !self.appraisal.in_flight(id, now) {
            return;
        }
        // The busy cursor goes up for the first outstanding examine only; a second look before
        // the first is answered replaces the id it waits for.
        if self.appraisal.awaiting_answer.is_none() {
            self.magic.raise_busy();
        }
        self.appraisal.awaiting_answer = Some(id);
        if send {
            self.attempt_appraise(req, id);
        }
    }

    /// The player looked at `id` by selecting it: an item is asked about again, with the answer in
    /// hand shown until the new one comes, as [`AppraisalCache::may_look`] allows. Creatures and
    /// what cannot be picked up are left alone. Whether a request was sent.
    pub fn look_at(&mut self, req: &mut dyn RequestSink, id: ObjectId) -> bool {
        use pyreal_rules::weenie::{bitfield, item_type};
        let item = self.tables.weenies.get(id).is_some_and(|w| {
            w.pwd.obj_type & item_type::CREATURE == 0 && w.pwd.bitfield & bitfield::STUCK == 0
        });
        if !item || !self.appraisal.may_look(id, self.appraisal.clock) {
            return false;
        }
        self.attempt_appraise(req, id);
        true
    }

    /// The examine-spell's first block — an appraise request for object `0`,
    /// the **cancel**. It clears the current appraisal id and sends an
    /// appraise request for `0`.
    ///
    /// Retail raises the appraise request from exactly **three** places, and this is the only one
    /// that passes a literal zero: the per-frame poll guards `current_appraisal != 0` and
    /// the examine-object notice returns on a zero id before it gets there. So
    /// `Request::Appraise(0)` has one producer, and this is its game half.
    ///
    /// **It is not [`Self::examine_object`] with a zero id, and it must not become it.** The two
    /// zero-id meanings are different functions in retail: the UI system's examine-object
    /// reads a zero as *arm the examine target mode* and never reaches
    /// the appraise packer at all, while the examine-spell path calls the packer **directly**,
    /// bypassing the examine-object notice.
    ///
    /// ACE answers it as a real cancel and sends nothing back:
    /// `Player::HandleActionIdentifyObject`'s `if (objectGuid == 0)` arm drops both
    /// `RequestedAppraisalTarget` and `CurrentAppraisalTarget` and returns, which also resets the
    /// 5 s repeat-appraisal rate limit for the next look.
    ///
    /// The caller decides *whether* to cancel — that guard is the panel's, and it is
    /// about the **panel's** two ids, which live on the far side of the `GameView` seam
    /// (the retired retail UI's `panels::examination::ExaminationPanel`). This function is the
    /// unconditional half, exactly as [`Self::attempt_appraise`] is.
    pub fn cancel_appraisal(&mut self, req: &mut dyn RequestSink) {
        // `awaiting_appraisal = 0`, the client's own line. Here it also stops
        // `AppraisalCache::should_repoll` — the examination panel's 0.75 s combat re-poll —
        // from asking again about the object the player just walked away from.
        self.appraisal.examining = None;
        // An outstanding examine is given up on, so its busy cursor comes down.
        if self.appraisal.awaiting_answer.take().is_some() {
            self.magic.busy_count = self.magic.busy_count.saturating_sub(1);
        }
        self.attempt_appraise(req, ObjectId(0));
    }

    /// `Item_SetAppraiseInfo` (0x00C9) arrived; `Item_AppraiseDone` (0x01CB) follows.
    pub fn set_appraise_info(
        &mut self,
        id: ObjectId,
        p: AppraisalProfile,
        out: &mut dyn NoticeSink,
    ) {
        // The answer to the outstanding examine takes the busy cursor down; an answer about
        // anything else leaves it.
        if id.0 != 0 && self.appraisal.awaiting_answer == Some(id) {
            self.appraisal.awaiting_answer = None;
            self.magic.busy_count = self.magic.busy_count.saturating_sub(1);
        }
        let stamp = self
            .tables
            .weenies
            .get(id)
            .map(|w| crate::appraisal_store::Stamp::of(&w.pwd));
        if let Some(stamp) = &stamp {
            if self.in_account_storage(id) {
                let place = crate::appraisal_store::Place::Carried;
                self.appraisal.account.keep(id, stamp.clone(), place, &p);
            } else {
                let place = self.keeping_place(id);
                self.appraisal.kept.keep(id, stamp.clone(), place, &p);
            }
        }
        if holds_nothing(&p) && stamp.is_some() && self.player != Some(id) {
            self.disowned.push(id);
        }
        if self.appraisal.set(id, p) {
            match stamp {
                Some(s) => self.appraisal.stamps.insert(id, s),
                None => self.appraisal.stamps.remove(&id),
            };
        }
        out.emit(Notice::AppraisalReady(id));
    }

    /// The kept answers of the character now in the world, from its file's `bytes` (`None` for no
    /// file yet), to be written back to `file`. Each is offered to the objects already known.
    pub fn load_kept_appraisals(
        &mut self,
        file: std::path::PathBuf,
        bytes: Option<&[u8]>,
        wall: u64,
        now: f64,
    ) {
        let kept = &mut self.appraisal.kept;
        kept.file = Some(file);
        kept.wall = wall;
        kept.now = now;
        kept.entries = bytes
            .map(crate::appraisal_store::AppraisalStore::parse)
            .unwrap_or_default();
        kept.unsaved_since = None;
        if kept.prune(wall) {
            kept.unsaved_since = Some(now);
        }
        let known: Vec<(ObjectId, crate::appraisal_store::Stamp)> = self
            .tables
            .weenies
            .iter()
            .map(|(id, w)| (id, crate::appraisal_store::Stamp::of(&w.pwd)))
            .collect();
        for (id, stamp) in known {
            self.appraisal.offer_kept(id, &stamp);
        }
    }

    /// Whether `id` is in the stock of the account's own storage, open now as a vendor.
    #[must_use]
    pub fn in_account_storage(&self, id: ObjectId) -> bool {
        self.appraisal.account_kept
            && self.appraisal.account_storage.is_some()
            && self.appraisal.account_storage == self.shop.vendor_id
            && self.shop.stock.iter().any(|s| s.iid == id)
    }

    /// The account's storage open now as the vendor `vendor`, or none: its items' answers are
    /// kept with the account's, and the ones kept are offered to it at once.
    pub fn set_account_storage(&mut self, vendor: Option<ObjectId>) {
        self.appraisal.account_storage = vendor;
        if vendor.is_some() {
            self.offer_account_answers();
            self.gather_account_answers();
        }
    }

    /// This session's answers about the storage's stock (one stored since it came, say) kept
    /// with the account's.
    fn gather_account_answers(&mut self) {
        if self.appraisal.account.file.is_none() {
            return;
        }
        let ids: Vec<ObjectId> = self
            .shop
            .stock
            .iter()
            .map(|s| s.iid)
            .filter(|id| self.in_account_storage(*id))
            .collect();
        for id in ids {
            let Some(origin) = self.appraisal.origin(id).filter(|o| !o.changed) else {
                continue;
            };
            let known = self.appraisal.account.entries.get(&id);
            if known.is_some_and(|k| k.assessed >= origin.assessed) {
                continue;
            }
            let (Some(p), Some(w)) = (self.appraisal.get(id), self.tables.weenies.get(id)) else {
                continue;
            };
            let (p, stamp) = (p.clone(), crate::appraisal_store::Stamp::of(&w.pwd));
            let place = crate::appraisal_store::Place::Carried;
            self.appraisal.account.keep(id, stamp, place, &p);
            if let Some(k) = self.appraisal.account.entries.get_mut(&id) {
                k.assessed = origin.assessed;
            }
        }
    }

    fn offer_account_answers(&mut self) {
        let known: Vec<(ObjectId, crate::appraisal_store::Stamp)> = self
            .tables
            .weenies
            .iter()
            .filter(|(id, _)| self.appraisal.account.entries.contains_key(id))
            .map(|(id, w)| (id, crate::appraisal_store::Stamp::of(&w.pwd)))
            .collect();
        for (id, stamp) in known {
            self.appraisal.offer_kept(id, &stamp);
        }
    }

    /// The answers about the account's storage from its file's `bytes` (`None` for no file yet),
    /// to be written back to `file`; each is offered to the objects already known.
    pub fn load_account_appraisals(
        &mut self,
        file: std::path::PathBuf,
        bytes: Option<&[u8]>,
        wall: u64,
        now: f64,
    ) {
        let kept = &mut self.appraisal.account;
        kept.file = Some(file);
        kept.wall = wall;
        kept.now = now;
        kept.entries = bytes
            .map(crate::appraisal_store::AppraisalStore::parse)
            .unwrap_or_default();
        kept.unsaved_since = None;
        if kept.prune(wall) {
            kept.unsaved_since = Some(now);
        }
        self.offer_account_answers();
    }

    /// The account's storage's answers' file bytes, the objects in view marked seen.
    pub fn account_appraisals_bytes(&mut self) -> Vec<u8> {
        self.gather_account_answers();
        let wall = self.appraisal.account.wall;
        let ids: Vec<ObjectId> = self.appraisal.account.entries.keys().copied().collect();
        for id in ids {
            if !self.tables.weenies.contains_key(id) {
                continue;
            }
            if let Some(k) = self.appraisal.account.entries.get_mut(&id) {
                k.seen = wall;
            }
        }
        self.appraisal.account.prune(wall);
        self.appraisal.account.unsaved_since = None;
        self.appraisal.account.to_bytes()
    }

    /// The account's storage's answers are no longer kept: left to be written.
    pub fn close_account_appraisals(&mut self) {
        let Some(file) = self.appraisal.account.file.clone() else {
            return;
        };
        let bytes = self.account_appraisals_bytes();
        let kept = &mut self.appraisal.account;
        kept.pending = Some((file, bytes));
        kept.file = None;
        kept.entries.clear();
    }

    /// The kept answers' file bytes, once the objects in view are marked seen and the answers past
    /// their time dropped.
    pub fn kept_appraisals_bytes(&mut self) -> Vec<u8> {
        let wall = self.appraisal.kept.wall;
        let ids: Vec<ObjectId> = self.appraisal.kept.entries.keys().copied().collect();
        for id in ids {
            if !self.tables.weenies.contains_key(id) {
                continue;
            }
            let place = self.keeping_place(id);
            if let Some(k) = self.appraisal.kept.entries.get_mut(&id) {
                k.seen = wall;
                k.place = place;
            }
        }
        self.appraisal.kept.prune(wall);
        self.appraisal.kept.unsaved_since = None;
        self.appraisal.kept.to_bytes()
    }

    /// The character is leaving the world: its kept answers are left to be written, with the
    /// objects in view marked seen, and nothing more is kept until the next character's are read.
    pub fn close_kept_appraisals(&mut self) {
        let Some(file) = self.appraisal.kept.file.clone() else {
            return;
        };
        let bytes = self.kept_appraisals_bytes();
        let kept = &mut self.appraisal.kept;
        kept.pending = Some((file, bytes));
        kept.file = None;
        kept.entries.clear();
    }

    /// Where `id` is, for how long its answer is kept: carried by the character, somewhere it
    /// comes back to (a chest, storage, a hook, another character), or passing by (a corpse, the
    /// ground, a vendor's stock, a monster).
    #[must_use]
    pub fn keeping_place(&self, id: ObjectId) -> crate::appraisal_store::Place {
        use crate::appraisal_store::Place;
        let top = self.top_owner(id);
        if self.player.is_some_and(|p| p == top) {
            return Place::Carried;
        }
        if top == id || self.shop.vendor_id == Some(top) {
            return Place::Passing;
        }
        match self.tables.weenies.get(top) {
            Some(w) if w.is_corpse() => Place::Passing,
            Some(w) if w.is_creature() && !w.is_player() => Place::Passing,
            Some(_) => Place::Kept,
            None => Place::Passing,
        }
    }

    /// `id` came to a new owner (picked up, looted, given, traded): its answer still holds, and is
    /// kept for its new place, except that an item leaving the character's inventory is no longer
    /// kept, and is asked about again: another may tinker it before it comes back.
    pub(crate) fn appraised_object_moved(&mut self, id: ObjectId, owner_before: ObjectId) {
        if self.player.is_some_and(|p| p == owner_before) {
            self.appraisal.kept.forget(id);
            self.appraisal.doubt(id);
            return;
        }
        let place = self.keeping_place(id);
        let wall = self.appraisal.kept.wall;
        if let Some(k) = self.appraisal.kept.entries.get_mut(&id) {
            k.place = place;
            k.seen = wall;
        }
    }

    /// The server removed `id`: an item the character carried has left its inventory (sold,
    /// used up, merged into a stack), so its answer is no longer kept.
    pub(crate) fn appraised_object_removed(&mut self, id: ObjectId) {
        if Some(id) != self.player && self.is_owned_by_player(id) {
            self.appraisal.kept.forget(id);
            self.appraisal.doubt(id);
            let pack = self.tables.weenies.get(id).and_then(|w| w.pwd.container_id);
            self.pack_contents_changed(pack.unwrap_or_default());
        }
    }

    /// The object at the top of `id`'s chain of containers and wielders.
    #[must_use]
    pub fn top_owner(&self, id: ObjectId) -> ObjectId {
        let mut cur = id;
        for _ in 0..32 {
            let Some(w) = self.tables.weenies.get(cur) else {
                break;
            };
            match (w.pwd.container_id, w.pwd.wielder_id) {
                (Some(c), _) if c.0 != 0 => cur = c,
                (_, Some(x)) if x.0 != 0 => cur = x,
                _ => break,
            }
        }
        cur
    }

    /// `id`'s description came: an answer about it is marked changed when the description is not
    /// the one it had when the answer came, and a kept answer is offered when there is none. An
    /// answer with nothing in it, or about another thing the id named before, is dropped.
    pub(crate) fn follow_appraisal_desc(&mut self, id: ObjectId) {
        let Some(stamp) = self
            .tables
            .weenies
            .get(id)
            .map(|w| crate::appraisal_store::Stamp::of(&w.pwd))
        else {
            return;
        };
        let another = self
            .appraisal
            .stamps
            .get(&id)
            .is_some_and(|s| !s.same_thing(&stamp));
        if another || self.appraisal.get(id).is_some_and(holds_nothing) {
            self.appraisal.clear(id);
        }
        if self.appraisal.get(id).is_none() {
            self.appraisal.offer_kept(id, &stamp);
        } else if self.appraisal.stamps.get(&id).is_some_and(|s| *s != stamp) {
            self.appraisal.changed(id);
        }
    }

    /// A message changed `id` (a property, its stack, its owner, a spell cast at it): an answer
    /// about it is marked changed.
    pub(crate) fn appraised_object_changed(&mut self, id: ObjectId) {
        if Some(id) != self.player && self.appraisal.get(id).is_some() {
            self.appraisal.changed(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Oracle: `02-qualities-and-properties.md` §10's highlight table, all 30 rows.
    #[test]
    fn every_documented_property_has_its_bit_pair() {
        // The three ints.
        assert_eq!(
            int_highlight(0x1C),
            Some(Highlight {
                field: HighlightField::Armor,
                low: 0x1,
                high: 0x1_0000
            })
        );
        assert_eq!(
            int_highlight(0x2C),
            Some(Highlight {
                field: HighlightField::Weapon,
                low: 0x8,
                high: 0x8_0000
            })
        );
        assert_eq!(
            int_highlight(0x31),
            Some(Highlight {
                field: HighlightField::Weapon,
                low: 0x4,
                high: 0x4_0000
            })
        );
        assert_eq!(int_highlight(0x99), None);

        // 27 floats, and the high bit is always the low bit shifted 16.
        let floats: Vec<u32> = (0..=0xFFu32)
            .filter(|p| float_highlight(*p).is_some())
            .collect();
        assert_eq!(floats.len(), 27, "{floats:?}");
        for p in floats {
            let h = float_highlight(p).unwrap();
            assert_eq!(h.high, h.low << 16, "property 0x{p:X}");
        }

        // Spot-check the three fields against the document.
        assert_eq!(float_highlight(0x0D).unwrap().field, HighlightField::Armor);
        assert_eq!(
            float_highlight(0xA5).unwrap(),
            Highlight {
                field: HighlightField::Armor,
                low: 0x100,
                high: 0x100_0000
            }
        );
        assert_eq!(
            float_highlight(0x3E).unwrap(),
            Highlight {
                field: HighlightField::Weapon,
                low: 0x1,
                high: 0x1_0000
            }
        );
        assert_eq!(
            float_highlight(0xA6).unwrap(),
            Highlight {
                field: HighlightField::Resist,
                low: 0x4000,
                high: 0x4000_0000
            }
        );
    }

    /// Oracle: §10 — the **low** 16 bits say "highlighted", the **high** 16 say "beneficial".
    #[test]
    fn the_two_halves_of_a_bitfield_mean_highlight_and_beneficial() {
        let h = float_highlight(0x40).unwrap(); // ResistSlash
        let mut p = AppraisalProfile::default();
        assert_eq!(
            highlight_state(&p, h),
            HighlightState::Plain,
            "no bitfield at all"
        );

        p.resist_enchantment = Some(0);
        assert_eq!(highlight_state(&p, h), HighlightState::Plain);
        p.resist_enchantment = Some(h.low);
        assert_eq!(highlight_state(&p, h), HighlightState::Harmful);
        p.resist_enchantment = Some(h.low | h.high);
        assert_eq!(highlight_state(&p, h), HighlightState::Beneficial);
        // The high bit alone does not highlight.
        p.resist_enchantment = Some(h.high);
        assert_eq!(highlight_state(&p, h), HighlightState::Plain);
        // A neighbouring bit does not leak.
        p.resist_enchantment = Some(float_highlight(0x41).unwrap().low);
        assert_eq!(highlight_state(&p, h), HighlightState::Plain);
    }

    /// Oracle: the assess poll — it runs every 0.75 s, in combat mode only.
    #[test]
    fn the_assess_poll_runs_only_in_combat_and_only_every_three_quarters_of_a_second() {
        let mut c = AppraisalCache {
            examining: Some(ObjectId(5)),
            ..Default::default()
        };
        assert!(
            !c.should_repoll(false, true, LocalTime(0.0)),
            "out of combat it does not poll"
        );
        assert!(
            !c.should_repoll(true, false, LocalTime(0.0)),
            "no creature panel, no poll"
        );
        assert!(c.should_repoll(true, true, LocalTime(0.0)));
        assert!(!c.should_repoll(true, true, LocalTime(0.74)));
        assert!(c.should_repoll(true, true, LocalTime(0.75)));
        c.examining = None;
        assert!(!c.should_repoll(true, true, LocalTime(10.0)));
    }

    /// Oracle: §10's sub-profile bit lists.
    #[test]
    fn the_sub_profile_bit_names_match() {
        assert_eq!(hook_appraisal::LOCKPICK, 0x8);
        assert_eq!(creature_enchantment::MAX_MANA, 0x100);
        assert_eq!(long_desc_decoration::APPEND_GEM_INFO, 0x4);
    }

    /// Oracle: the examine-object notice raises the busy count only when no examine is waiting;
    /// the set-appraise-info handler lowers it for the awaited id alone; the examine-spell cancel
    /// lowers it when one is waiting.
    ///
    /// **The busy cursor is up while an examine waits for its answer**, once however many looks
    /// pile up, and an answer about something else leaves it up.
    #[test]
    fn an_examine_holds_the_busy_count_until_its_own_answer_or_a_cancel() {
        let mut w = World::new();
        let mut req = crate::RecordingRequests::default();
        let mut out = crate::RecordingSink::default();
        let (a, b) = (ObjectId(0x8000_0001), ObjectId(0x8000_0002));
        w.examine_object(&mut req, ObjectId(0));
        assert_eq!(w.magic.busy_count, 0, "a look at nothing asks nothing");
        w.examine_object(&mut req, a);
        assert_eq!(w.magic.busy_count, 1);
        w.examine_object(&mut req, b);
        assert_eq!(
            w.magic.busy_count, 1,
            "a second look waits on the same raise"
        );
        w.set_appraise_info(a, AppraisalProfile::default(), &mut out);
        assert_eq!(
            w.magic.busy_count, 1,
            "the answer about the first look is not awaited"
        );
        w.set_appraise_info(b, AppraisalProfile::default(), &mut out);
        assert_eq!(w.magic.busy_count, 0, "the awaited answer takes it down");
        w.examine_object(&mut req, a);
        w.cancel_appraisal(&mut req);
        assert_eq!(w.magic.busy_count, 0, "a cancel gives the wait up");
        w.cancel_appraisal(&mut req);
        assert_eq!(
            w.magic.busy_count, 0,
            "and a second cancel has nothing to give up"
        );
    }

    /// The appraise requests `req` holds, by target.
    fn appraises(req: &crate::RecordingRequests) -> Vec<ObjectId> {
        req.0
            .iter()
            .filter_map(|r| match r {
                crate::Request::Appraise(a) => Some(a.target),
                _ => None,
            })
            .collect()
    }

    /// An item, a creature and a door in the world.
    fn a_world_with_things() -> (World, ObjectId, ObjectId, ObjectId) {
        use pyreal_rules::weenie::{bitfield, item_type};
        let mut w = World::new();
        let (ring, rat, door) = (
            ObjectId(0x8000_0001),
            ObjectId(0x8000_0002),
            ObjectId(0x8000_0003),
        );
        let mut r = crate::weenie::Weenie::new(ring);
        r.pwd.obj_type = item_type::JEWELRY;
        let mut c = crate::weenie::Weenie::new(rat);
        c.pwd.obj_type = item_type::CREATURE;
        let mut d = crate::weenie::Weenie::new(door);
        d.pwd.obj_type = item_type::MISC;
        d.pwd.bitfield = bitfield::STUCK;
        w.tables.weenies.insert(ring, r);
        w.tables.weenies.insert(rat, c);
        w.tables.weenies.insert(door, d);
        (w, ring, rat, door)
    }

    /// Examining an item asks again every time, and the answer in hand stays shown until the new
    /// one replaces it.
    #[test]
    fn an_examine_asks_again_and_keeps_the_old_answer_until_the_new_one_comes() {
        let (mut w, ring, _, _) = a_world_with_things();
        let mut req = crate::RecordingRequests::default();
        let mut out = crate::RecordingSink::default();
        w.examine_object(&mut req, ring);
        let old = AppraisalProfile {
            success_flag: 1,
            ..AppraisalProfile::default()
        };
        w.set_appraise_info(ring, old.clone(), &mut out);
        let first = w.appraisal.delivery(ring);
        w.appraisal.clock = 10.0;
        w.examine_object(&mut req, ring);
        assert_eq!(
            appraises(&req),
            vec![ring, ring],
            "the second look asks again"
        );
        assert_eq!(
            w.appraisal.get(ring),
            Some(&old),
            "the old answer shows while it waits"
        );
        assert_eq!(w.appraisal.delivery(ring), first);
        assert_eq!(w.magic.busy_count, 1, "the look waits on its answer");
        let new = AppraisalProfile {
            success_flag: 1,
            spell_book: Some(vec![0x0A2B]),
            ..AppraisalProfile::default()
        };
        w.set_appraise_info(ring, new.clone(), &mut out);
        assert_eq!(
            w.appraisal.get(ring),
            Some(&new),
            "the new answer takes its place"
        );
        assert!(w.appraisal.delivery(ring) > first, "as a newer delivery");
        assert_eq!(w.magic.busy_count, 0);
    }

    /// One request is out per item, and a look within [`LOOK_GAP`] of the last request shows the
    /// answer in hand. A request with no answer is given up on after [`LOOK_WAIT`].
    #[test]
    fn looks_at_one_item_send_one_request_at_a_time_and_none_within_the_gap() {
        let (mut w, ring, _, _) = a_world_with_things();
        let mut req = crate::RecordingRequests::default();
        let mut out = crate::RecordingSink::default();
        w.appraisal.clock = 100.0;
        assert!(w.look_at(&mut req, ring));
        w.appraisal.clock = 101.0;
        assert!(!w.look_at(&mut req, ring), "one out already");
        w.examine_object(&mut req, ring);
        assert_eq!(
            appraises(&req),
            vec![ring],
            "the examine waits on the one out"
        );
        assert_eq!(w.appraisal.awaiting_answer, Some(ring));
        w.set_appraise_info(ring, AppraisalProfile::default(), &mut out);
        w.appraisal.clock = 101.5;
        assert!(!w.look_at(&mut req, ring), "answered, but within the gap");
        w.examine_object(&mut req, ring);
        assert_eq!(w.magic.busy_count, 0, "nothing sent, so nothing waited on");
        assert_eq!(w.appraisal.examine_serial, 2, "the window still opens");
        w.appraisal.clock = 100.0 + LOOK_GAP;
        assert!(w.look_at(&mut req, ring), "past the gap it asks again");
        w.appraisal.clock = 100.0 + LOOK_GAP + LOOK_WAIT - 0.1;
        assert!(!w.look_at(&mut req, ring), "still waiting");
        w.appraisal.clock = 100.0 + LOOK_GAP + LOOK_WAIT;
        assert!(w.look_at(&mut req, ring), "no answer came: asked again");
        assert_eq!(appraises(&req).len(), 3);
    }

    /// Every request sent for an item, from anything, starts the count the interface reads.
    #[test]
    fn the_time_since_the_last_request_counts_every_sender() {
        let (mut w, ring, _, _) = a_world_with_things();
        let mut req = crate::RecordingRequests::default();
        assert_eq!(w.appraisal.asked_ago(ring), None);
        w.appraisal.clock = 10.0;
        w.attempt_appraise(&mut req, ring);
        w.appraisal.clock = 11.5;
        assert_eq!(w.appraisal.asked_ago(ring), Some(1.5));
        w.appraisal.clock = 20.0;
        assert!(w.look_at(&mut req, ring));
        assert_eq!(w.appraisal.asked_ago(ring), Some(0.0));
    }

    /// Selecting an item asks about it on the next tick. A creature, a door and the same item
    /// selected again within the gap ask nothing.
    #[test]
    fn selecting_an_item_asks_about_it_on_the_next_tick() {
        use pyreal_primitives::ServerTime;
        let (mut w, ring, rat, door) = a_world_with_things();
        let mut req = crate::RecordingRequests::default();
        let mut out = crate::RecordingSink::default();
        w.set_selected_object(Some(ring), false, &mut out);
        assert!(appraises(&req).is_empty(), "nothing before the tick");
        w.use_time(ServerTime(50.0), &mut out, &mut req);
        assert_eq!(appraises(&req), vec![ring]);
        w.set_appraise_info(ring, AppraisalProfile::default(), &mut out);
        for id in [rat, door] {
            w.set_selected_object(Some(id), false, &mut out);
            w.use_time(ServerTime(50.5), &mut out, &mut req);
        }
        w.set_selected_object(Some(ring), false, &mut out);
        w.use_time(ServerTime(51.0), &mut out, &mut req);
        assert_eq!(
            appraises(&req),
            vec![ring],
            "creatures, doors and a quick reselect ask nothing"
        );
        w.set_selected_object(None, false, &mut out);
        w.set_selected_object(Some(ring), false, &mut out);
        w.use_time(ServerTime(50.0 + LOOK_GAP), &mut out, &mut req);
        assert_eq!(
            appraises(&req),
            vec![ring, ring],
            "past the gap it asks again"
        );
    }
}
