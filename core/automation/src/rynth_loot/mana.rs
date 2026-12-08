//! Mana stones (RynthAi's `ManaStoneManager`, the looting and draining side): stones are looted
//! up to the keep count, an item that matches no rule but holds enough mana is taken to be
//! drained into an empty stone, and only an item taken that way is ever drained. Refilling worn
//! gear from the stones is the client's own Recharge Items.

use std::collections::BTreeMap;
use std::time::Duration;

use pyreal_plugin_api::AutoDomain;

use super::{Extra, Job, Kind, RynthLoot};
use crate::action::ActionKind;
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
/// A drain that has not destroyed its item by then did not work.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(8);
/// How long an item's pickup settles before it is drained.
const SETTLE: Duration = Duration::from_millis(500);
/// Between a drain and the next.
const GAP: Duration = Duration::from_millis(600);
/// An item gets this many drains, this far apart.
const ITEM_TRIES: u32 = 3;
const ITEM_AGAIN: Duration = Duration::from_secs(20);
/// A stone that failed once, and one that failed twice.
const STONE_AGAIN: Duration = Duration::from_secs(30);
const STONE_PARKED: Duration = Duration::from_secs(30 * 60);
/// A pickup recorded may still be on its way this long.
const ARRIVING: Duration = Duration::from_secs(30);

/// The player has since said to keep it: a Keep mark, a place on the weapons or items list, or a
/// rule that now takes it.
fn kept(t: &Thing) -> bool {
    t.mark == Some(Mark::Keep)
        || t.extra.listed
        || t.judged
            .as_ref()
            .is_some_and(|j| !matches!(j.verdict, Verdict::Leave | Verdict::Appraise))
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
    /// Items taken only to be drained, and when. Session memory: nothing else is drained.
    tap: BTreeMap<u32, Duration>,
    drain: Option<Drain>,
    item_failed: BTreeMap<u32, (u32, Duration)>,
    stone_failed: BTreeMap<u32, (u32, Duration)>,
    last_end: Duration,
}

impl Mana {
    pub(super) fn looted(&mut self, id: u32, now: Duration) {
        self.tap.insert(id, now);
    }

    pub(super) fn stop(&mut self) {
        self.drain = None;
    }

    fn empty_stone(&self, inv: &Inventory, now: Duration) -> Option<u32> {
        inv.carried()
            .find(|t| {
                is_stone(&t.name)
                    && !is_charge(&t.name)
                    && !is_eternal(&t.name)
                    && !t.extra.magic
                    && self.stone_failed.get(&t.id).is_none_or(|(_, u)| now >= *u)
            })
            .map(|t| t.id)
    }

    /// The drain to send now: an empty stone and an item taken for it.
    fn due(&self, inv: &Inventory, threshold: u32, now: Duration) -> Option<(u32, u32)> {
        if self.drain.is_some() || now.saturating_sub(self.last_end) < GAP {
            return None;
        }
        // With no profile read, nothing says what is to be kept.
        if inv.profile.is_none() || inv.carried().any(|t| is_eternal(&t.name)) {
            return None;
        }
        let item = self.tap.iter().find_map(|(id, noted)| {
            let t = inv.carried().find(|t| t.id == *id)?;
            let ready = now.saturating_sub(*noted) >= SETTLE
                && t.extra.mana >= threshold
                && !kept(t)
                && t.judged
                    .as_ref()
                    .is_some_and(|j| j.verdict == Verdict::Leave)
                && !is_stone(&t.name)
                && self.item_failed.get(id).is_none_or(|(_, u)| now >= *u);
            ready.then_some(*id)
        })?;
        Some((self.empty_stone(inv, now)?, item))
    }

    pub(super) fn tick(&mut self, inv: &Inventory, now: Duration, notes: &mut Vec<String>) {
        // What left the pack, or was put on, is no longer to be drained.
        self.tap.retain(|id, noted| match inv.items.get(id) {
            Some(t) if t.worn => false,
            Some(t) if inv.is_pack(t.container) => !kept(t),
            _ => now.saturating_sub(*noted) < ARRIVING,
        });
        let Some(d) = &self.drain else {
            return;
        };
        let (stone, item) = (d.stone, d.item);
        if !inv.items.contains_key(&item) {
            self.tap.remove(&item);
            self.drain = None;
            self.last_end = now;
            return;
        }
        if now.saturating_sub(d.at) < DRAIN_TIMEOUT {
            return;
        }
        self.drain = None;
        self.last_end = now;
        let failed = self.stone_failed.entry(stone).or_insert((0, now));
        failed.0 += 1;
        failed.1 = now
            + if failed.0 >= 2 {
                STONE_PARKED
            } else {
                STONE_AGAIN
            };
        let tries = self.item_failed.entry(item).or_insert((0, now));
        tries.0 += 1;
        tries.1 = now + ITEM_AGAIN;
        if tries.0 >= ITEM_TRIES {
            self.tap.remove(&item);
            let name = inv.items.get(&item).map_or("item", |t| t.name.as_str());
            notes.push(format!(
                "The {name} would not drain after {ITEM_TRIES} tries, so it stays in your pack."
            ));
        }
    }
}

impl RynthLoot {
    /// A mana stone on a corpse: taken up to the keep count. `None` when the stone rule does
    /// not apply and the item is judged as any other.
    pub(super) fn stone_wanted(&self, inv: &Inventory, t: &Thing) -> Option<bool> {
        if !self.settings.mana_tapping || !is_stone(&t.name) {
            return None;
        }
        if inv.carried().any(|o| is_eternal(&o.name)) && !is_eternal(&t.name) {
            return Some(false);
        }
        let held = inv.carried().filter(|o| is_stone(&o.name)).count();
        Some(held < self.settings.mana_stones_keep as usize)
    }

    /// An item no rule matched, taken to be drained: one at a time, with an empty stone ready.
    pub(super) fn tap_wanted(&self, inv: &Inventory, t: &Thing, now: Duration) -> Option<Kind> {
        let wanted = self.settings.mana_tapping
            && self.settings.mana_tap_min > 0
            && inv.profile.is_some()
            && t.extra.mana >= self.settings.mana_tap_min
            && !inv.carried().any(|o| is_eternal(&o.name))
            && self.mana.tap.is_empty()
            && self.mana.empty_stone(inv, now).is_some();
        wanted.then_some(Kind::Tap)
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

    pub(super) fn drain_sent(&mut self, stone: u32, item: u32, now: Duration) {
        self.mana.drain = Some(Drain {
            stone,
            item,
            at: now,
        });
    }
}
