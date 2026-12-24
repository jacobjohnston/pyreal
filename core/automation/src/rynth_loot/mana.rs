//! Mana stones (RynthAi's `ManaStoneManager`, the looting and draining side): stones are looted
//! up to the keep count, an item that matches no rule but holds enough mana is taken to be
//! drained into an empty stone, and only an item taken that way is ever drained. Refilling worn
//! gear from the stones is the client's own Recharge Items.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use pyreal_plugin_api::AutoDomain;

use super::{Extra, Job, Kind, RynthLoot};
use crate::action::ActionKind;
use crate::activity::{Answer, View};
use crate::command::Command;
use crate::inventory::{Inventory, Mark, Thing, Verdict};

const STONES: [&str; 6] = [
    "Minor Mana Stone",
    "Lesser Mana Stone",
    "Moderate Mana Stone",
    "Mana Stone",
    "Greater Mana Stone",
    "Major Mana Stone",
];
/// A drain that has not destroyed its item by then did not work (`ActionTimeoutMs`).
const DRAIN_TIMEOUT: Duration = Duration::from_secs(8);
/// How long an item's arrival in the pack settles before it is drained (`TapArrivalSettleMs`).
const SETTLE: Duration = Duration::from_millis(500);
/// An item whose arrival was never seen counts as arrived this long after its pickup went out
/// (`TapArrivalFallbackMs`).
const ARRIVAL_FALLBACK: Duration = Duration::from_secs(5);
/// Between a drain and the next (`ThinkIntervalMs`).
const GAP: Duration = Duration::from_millis(600);
/// An item gets this many drains, this far apart (`TapTargetMaxTries`, `TapTargetRetryMs`).
const ITEM_TRIES: u32 = 3;
const ITEM_AGAIN: Duration = Duration::from_secs(20);
/// A stone that failed once, and one that failed twice (`StoneTapCooldownMs`,
/// `StoneTapLongCooldownMs`).
const STONE_AGAIN: Duration = Duration::from_secs(30);
const STONE_PARKED: Duration = Duration::from_secs(30 * 60);
/// A pickup recorded may still be on its way this long (`LootedForTapGraceMs`).
const ARRIVING: Duration = Duration::from_secs(30);

/// Attuned, bonded, retained, rare, tinkered, imbued or inscribed: never drained.
fn guarded(t: &Thing) -> bool {
    t.attuned || t.bonded || t.extra.retained || t.extra.rare || t.never_sell.is_some()
}

/// A rule or the player's Keep mark keeps it: a drain destroys the item, so it is never drained.
fn kept(t: &Thing) -> bool {
    guarded(t)
        || t.mark == Some(Mark::Keep)
        || t.extra.listed
        || t.judged
            .as_ref()
            .is_some_and(|j| !matches!(j.verdict, Verdict::Leave | Verdict::Appraise))
}

/// The player has chosen to keep it: put it on, listed it, or marked it Keep. It is no longer
/// to be drained, for good.
fn kept_by_player(t: &Thing) -> bool {
    t.worn || t.extra.listed || t.mark == Some(Mark::Keep)
}

fn is_charge(name: &str) -> bool {
    name.to_ascii_lowercase().contains("mana charge")
}

/// An Eternal Mana Charge is never used up: with one carried, nothing is drained.
fn is_eternal(name: &str) -> bool {
    name.to_ascii_lowercase().starts_with("eternal mana")
}

/// A mana stone or a charge, by its name.
#[must_use]
pub fn is_stone(name: &str) -> bool {
    is_eternal(name) || is_charge(name) || STONES.iter().any(|s| s.eq_ignore_ascii_case(name))
}

#[derive(Debug)]
struct Drain {
    stone: u32,
    item: u32,
    at: Duration,
}

#[derive(Debug, Default)]
pub(super) struct Mana {
    /// The mana stones and charges the Items list names: where it names any, only these are mana
    /// stones to the looter, as to Recharge Items (`IsManaStone`).
    pub(super) named: Vec<String>,
    /// Items taken only to be drained, and when their pickup went out or came in. Session memory:
    /// nothing else is drained.
    tap: BTreeMap<u32, Duration>,
    /// When each one's pickup was seen in the pack.
    arrived: BTreeMap<u32, Duration>,
    drain: Option<Drain>,
    /// Drains of an item that never completed, and when it may be tried again.
    item_tries: BTreeMap<u32, u32>,
    item_park: BTreeMap<u32, Duration>,
    /// Everything the character has worn or wielded this session, which is never drained wherever
    /// it turns up, a death corpse included (Pyreal's own guard).
    worn_seen: BTreeSet<u32>,
    /// The same for the stones.
    stone_tries: BTreeMap<u32, u32>,
    stone_park: BTreeMap<u32, Duration>,
    /// Stones the server called charged since their mana was read: a drain filled one, or it was
    /// full already.
    known_charged: BTreeSet<u32>,
    /// Stones the server said gave their mana away, with the mana read then. A different read
    /// later is a newer appraisal, and it wins.
    known_empty: BTreeMap<u32, u32>,
    last_end: Duration,
}

impl Mana {
    /// A pickup to drain went out: it holds the stone's place from now (`MarkLootedForTap`, not
    /// arrived).
    pub(super) fn sent(&mut self, id: u32, now: Duration) {
        self.tap.insert(id, now);
    }

    /// It is in the pack: the drain may go once it settles.
    pub(super) fn looted(&mut self, id: u32, now: Duration) {
        self.tap.insert(id, now);
        self.arrived.insert(id, now);
    }

    pub(super) fn stop(&mut self) {
        self.drain = None;
    }

    /// A drain is out, its answer not in yet.
    pub(super) const fn draining(&self) -> bool {
        self.drain.is_some()
    }

    /// Items taken to drain are waiting, or a drain is out.
    pub(super) fn waiting(&self) -> bool {
        !self.tap.is_empty() || self.drain.is_some()
    }

    fn forget(&mut self, id: u32) {
        self.tap.remove(&id);
        self.arrived.remove(&id);
        self.item_tries.remove(&id);
        self.item_park.remove(&id);
    }

    fn end(&mut self, now: Duration) {
        self.drain = None;
        self.last_end = now;
    }

    /// Its pickup is in and has settled, or its arrival was never seen and it went out long ago
    /// (`TapItemArrived`).
    fn has_arrived(&self, id: u32, now: Duration) -> bool {
        match self.arrived.get(&id) {
            Some(at) => now.saturating_sub(*at) >= SETTLE,
            None => self
                .tap
                .get(&id)
                .is_some_and(|sent| now.saturating_sub(*sent) >= ARRIVAL_FALLBACK),
        }
    }

    fn known_empty(&self, t: &Thing) -> bool {
        self.known_empty.get(&t.id) == Some(&t.extra.mana)
    }

    /// The stone sits out its time after a drain that never completed. The short time after one
    /// failure ends early when the stone shows empty; the long one after two never does
    /// (`StoneParkedForTap`).
    fn stone_parked(&self, id: u32, shows_empty: bool, now: Duration) -> bool {
        let long = self.stone_tries.get(&id).is_some_and(|n| *n >= 2);
        if shows_empty && !long {
            return false;
        }
        self.stone_park.get(&id).is_some_and(|until| now < *until)
    }

    /// A stone that may be drained into: a named one, or with none named, any ordinary one.
    fn is_tap_stone(&self, name: &str) -> bool {
        if self.named.is_empty() {
            is_stone(name)
        } else {
            self.named
                .iter()
                .any(|n| n.eq_ignore_ascii_case(name.trim()))
        }
    }

    /// An empty stone in the pack (`FindEmptyStone`). A charge is never one. A stone is empty when
    /// the server said it gave its mana away, or when it reads no mana and shows no magical glow
    /// (the server lights it when a drain fills it), unless the server called it charged.
    fn empty_stone(&self, inv: &Inventory, now: Duration) -> Option<u32> {
        inv.carried()
            .find(|t| {
                if !self.is_tap_stone(&t.name)
                    || is_charge(&t.name)
                    || is_eternal(&t.name)
                    || self.known_charged.contains(&t.id)
                {
                    return false;
                }
                let known_empty = self.known_empty(t);
                let empty = known_empty || (t.extra.mana == 0 && !t.extra.magic);
                empty && !self.stone_parked(t.id, known_empty || t.extra.mana == 0, now)
            })
            .map(|t| t.id)
    }

    /// The next item to drain (`FindTapTarget`): one taken for it, in the pack, arrived, still
    /// holding enough mana, and kept by nothing. With `settling`, one still settling after its
    /// arrival counts too.
    fn target(
        &self,
        inv: &Inventory,
        threshold: u32,
        now: Duration,
        settling: bool,
    ) -> Option<u32> {
        self.tap.keys().copied().find(|id| {
            inv.carried().any(|t| {
                t.id == *id
                    && !is_stone(&t.name)
                    && !self.worn_seen.contains(id)
                    && (self.has_arrived(*id, now) || (settling && self.arrived.contains_key(id)))
                    && self.item_park.get(id).is_none_or(|until| now >= *until)
                    && t.extra.mana >= threshold
                    && !kept(t)
                    && t.judged
                        .as_ref()
                        .is_some_and(|j| j.verdict == Verdict::Leave)
            })
        })
    }

    /// An empty stone and an item for it, whatever the time since the last drain.
    fn pair(
        &self,
        inv: &Inventory,
        threshold: u32,
        now: Duration,
        settling: bool,
    ) -> Option<(u32, u32)> {
        // With no profile read, nothing says what is to be kept.
        if inv.profile.is_none() || inv.carried().any(|t| is_eternal(&t.name)) {
            return None;
        }
        let stone = self.empty_stone(inv, now)?;
        Some((stone, self.target(inv, threshold, now, settling)?))
    }

    /// The drain to send now.
    fn due(&self, inv: &Inventory, threshold: u32, now: Duration) -> Option<(u32, u32)> {
        if self.drain.is_some() || now.saturating_sub(self.last_end) < GAP {
            return None;
        }
        self.pair(inv, threshold, now, false)
    }

    /// The server's word on a drain under way.
    pub(super) fn line(&mut self, inv: &Inventory, text: &str, now: Duration) {
        let Some(d) = &self.drain else {
            return;
        };
        let (stone, item) = (d.stone, d.item);
        if text.contains("The Mana Stone drains")
            || text.contains("is destroyed")
            || text.contains("has been destroyed")
        {
            // The stone is charged now; its read shows it empty until it is appraised again.
            if text.contains("The Mana Stone drains") {
                self.known_empty.remove(&stone);
                self.known_charged.insert(stone);
                self.stone_tries.remove(&stone);
            }
            self.forget(item);
            self.end(now);
        } else if text.contains("The Mana Stone gives") {
            // It was charged after all and poured its mana into the item: it is empty now. One of
            // a stack gave its mana, and the rest are still charged.
            if inv.items.get(&stone).is_none_or(|t| t.stack <= 1) {
                self.known_charged.remove(&stone);
                let read = inv.items.get(&stone).map_or(0, |t| t.extra.mana);
                self.known_empty.insert(stone, read);
            }
            self.end(now);
        } else if text.contains("is already full of mana") {
            self.known_empty.remove(&stone);
            self.known_charged.insert(stone);
            self.stone_park.remove(&stone);
            self.end(now);
        }
    }

    pub(super) fn tick(&mut self, inv: &Inventory, now: Duration, notes: &mut Vec<String>) {
        self.worn_seen
            .extend(inv.items.values().filter(|t| t.worn).map(|t| t.id));
        // What the server said of a stone that left the pack is forgotten, as ids are used again.
        // A newer read of a stone marked empty wins over the mark.
        let active = self.drain.as_ref().map(|d| d.stone);
        self.known_empty.retain(|id, read| {
            Some(*id) == active || inv.items.get(id).is_some_and(|t| t.extra.mana == *read)
        });
        self.known_charged
            .retain(|id| Some(*id) == active || inv.items.contains_key(id));
        // What left the pack, or the player kept, is no longer to be drained (`PruneLootedForTap`).
        let gone: Vec<u32> = self
            .tap
            .iter()
            .filter(|(id, noted)| match inv.items.get(id) {
                Some(t) if kept_by_player(t) => true,
                Some(t) if inv.is_pack(t.container) => false,
                _ => now.saturating_sub(**noted) >= ARRIVING,
            })
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            self.forget(id);
        }
        let Some(d) = &self.drain else {
            return;
        };
        let (stone, item) = (d.stone, d.item);
        // Gone from the world: it was drained and destroyed, or the stone was used up.
        if !inv.items.contains_key(&item) {
            self.forget(item);
            self.end(now);
            return;
        }
        if !inv.items.contains_key(&stone) {
            self.end(now);
            return;
        }
        if now.saturating_sub(d.at) < DRAIN_TIMEOUT {
            return;
        }
        self.end(now);
        // The stone is the likelier cause: one that reads empty but is charged fails every drain.
        let fails = self.stone_tries.entry(stone).or_insert(0);
        *fails += 1;
        let park = if *fails >= 2 {
            STONE_PARKED
        } else {
            STONE_AGAIN
        };
        self.stone_park.insert(stone, now + park);
        // The item keeps its place against the stones while it waits, so no other is taken.
        let tries = self.item_tries.entry(item).or_insert(0);
        *tries += 1;
        if *tries >= ITEM_TRIES {
            self.forget(item);
            let name = inv.items.get(&item).map_or("item", |t| t.name.as_str());
            notes.push(format!(
                "The {name} would not drain after {ITEM_TRIES} tries, so it stays in your pack."
            ));
        } else {
            self.item_park.insert(item, now + ITEM_AGAIN);
        }
    }
}

impl RynthLoot {
    /// A mana stone on a corpse: taken up to the keep count. `None` when the stone rule does
    /// not apply and the item is judged as any other. Where the Items list names stones, only
    /// those count and are taken, with Mana Stone Tapping off too (`IsManaStone`).
    pub(super) fn stone_wanted(&self, inv: &Inventory, t: &Thing) -> Option<bool> {
        let named = &self.mana.named;
        if (!self.settings.mana_tapping && named.is_empty()) || !self.counts_as_stone(&t.name) {
            return None;
        }
        if inv.carried().any(|o| is_eternal(&o.name)) && !is_eternal(&t.name) {
            return Some(false);
        }
        let held = inv
            .carried()
            .filter(|o| self.counts_as_stone(&o.name))
            .count();
        Some(held < self.settings.mana_stones_keep as usize)
    }

    /// A mana stone to the looter: an Eternal charge always; else one the Items list names, or
    /// with none named, any stone or charge.
    fn counts_as_stone(&self, name: &str) -> bool {
        if self.mana.named.is_empty() {
            is_stone(name)
        } else {
            is_eternal(name)
                || self
                    .mana
                    .named
                    .iter()
                    .any(|n| n.eq_ignore_ascii_case(name.trim()))
        }
    }

    /// An item no rule matched, taken to be drained: one at a time, with an empty stone ready.
    pub(super) fn tap_wanted(&self, inv: &Inventory, t: &Thing, now: Duration) -> Option<Kind> {
        let wanted = self.settings.mana_tapping
            && self.settings.mana_tap_min > 0
            && inv.profile.is_some()
            && t.extra.mana >= self.settings.mana_tap_min
            && !self.mana.worn_seen.contains(&t.id)
            && !guarded(t)
            && !inv.carried().any(|o| is_eternal(&o.name))
            && self.mana.tap.is_empty()
            && self.mana.empty_stone(inv, now).is_some();
        wanted.then_some(Kind::Tap)
    }

    /// Mana Tap reads an item's mana, which only its appraisal carries, so with tapping on every
    /// corpse item waits for its appraisal before it is judged (`ItemNeedsAppraisalForLoot`).
    pub(super) fn tap_needs_id(&self, inv: &Inventory, t: &Thing) -> bool {
        self.settings.mana_tapping
            && self.settings.mana_tap_min > 0
            && inv.profile.is_some()
            && !t.appraised
    }

    /// While a drain is out, or an item taken to drain is in the pack with an empty stone for it,
    /// the looter takes no next item and opens no next corpse: the drain goes first
    /// (`HoldsLootForDrain`). Not in a fight, where the drain waits, and not while a pickup is on
    /// its way, as its arrival is what lets the drain go. An item that arrived and is still
    /// settling holds the looter too, as RynthAi's slower pickups never reach the next item in
    /// that time. `Some(None)` holds with nothing to send.
    pub(super) fn drain_holds(
        &self,
        inv: &Inventory,
        fight: bool,
        now: Duration,
    ) -> Option<Option<Job>> {
        if !self.settings.mana_tapping || fight || self.side_held(now) {
            return None;
        }
        if self.mana.draining() {
            return Some(None);
        }
        if self.claim.as_ref().is_some_and(|c| c.taking.is_some()) {
            return None;
        }
        self.mana.pair(inv, self.settings.mana_tap_min, now, true)?;
        Some(self.drain_job(inv, now))
    }

    pub(super) fn drain_job(&self, inv: &Inventory, now: Duration) -> Option<Job> {
        if !self.settings.mana_tapping || !inv.ready || inv.busy {
            return None;
        }
        let (stone, item) = self.mana.due(inv, self.settings.mana_tap_min, now)?;
        let name = inv.items.get(&item).map_or("item", |t| t.name.as_str());
        Some(Job {
            command: Command::UseOn {
                item: stone,
                target: item,
            },
            kind: ActionKind::Use,
            domain: AutoDomain::Craft,
            what: format!("draining the {name} into a mana stone"),
            extra: Extra::Drain { stone, item },
        })
    }

    /// Mana tap with macro off: whether items taken to drain are drained with Auto-Loot off.
    pub(super) fn drains_while_off(&self) -> bool {
        self.settings.mana_tapping && self.settings.mana_tap_macro_off && self.mana.waiting()
    }

    /// With Auto-Loot off, RynthAi's ManaStoneManager still drains what the looter took to drain
    /// (`ManaTapMacroOff`). Only those items, never anything else in the pack, with every guard of
    /// the drain while looting. It waits out a fight and the player's own casts.
    pub(super) fn drain_while_off(&mut self, view: &View<'_>) -> Option<Job> {
        if !self.drains_while_off() {
            return None;
        }
        let inv = std::sync::Arc::clone(view.world.inventory.as_ref()?);
        let now = view.now;
        for line in &view.world.loot_lines {
            self.mana.line(&inv, line, now);
        }
        self.mana.tick(&inv, now, &mut self.notes);
        if view.world.fight.on()
            || view.world.threat.fight_is_on()
            || self.side_held(now)
            || Self::player_casting(view)
            || Self::char_busy(view)
        {
            return None;
        }
        let job = self.drain_job(&inv, now)?;
        if let Extra::Drain { stone, item } = job.extra {
            self.drain_sent(stone, item, now);
        }
        Some(job)
    }

    /// The answer to a drain sent with Auto-Loot off. A refusal holds drains for a minute, as one
    /// while looting does. A failure is the drain's timeout's to judge.
    pub(super) fn drain_off_answered(&mut self, answer: &Answer, now: Duration) {
        if let Answer::Refused(why) = answer {
            self.mana.stop();
            self.side_hold = Some(now + super::REFUSED_HOLD);
            self.say_once(format!("Mana tap with macro off waits a minute: {why}"));
        }
    }

    pub(super) fn drain_sent(&mut self, stone: u32, item: u32, now: Duration) {
        self.mana.drain = Some(Drain {
            stone,
            item,
            at: now,
        });
    }
}
