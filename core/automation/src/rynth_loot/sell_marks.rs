//! Mark Sell Loot As Junk, Pyreal's own: what a Sell rule of the loot profile picked up gets the
//! Junk mark once it is in the packs. The looter notes each such pickup as it goes, and the host,
//! which shares the notes, asks what has arrived and hands it to the interface, which keeps the
//! marks. Each pickup marks once, so a mark the player takes off stays off.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::inventory::{Inventory, Thing, Verdict};

/// How long a pickup may take to show in the packs.
const ARRIVAL: Duration = Duration::from_secs(60);

/// Whether the rule that decides `t` is a Sell rule that surely matched.
pub(super) fn sold(t: &Thing) -> bool {
    t.judged
        .as_ref()
        .is_some_and(|j| j.verdict == Verdict::Sell && j.certain)
}

fn rule(t: &Thing) -> Option<&str> {
    t.judged.as_ref().and_then(|j| j.rule.as_deref())
}

/// A pickup by a Sell rule on its way.
#[derive(Debug, Clone)]
struct Pickup {
    rule: Option<String>,
    /// The carried stack it joins, and how many that held.
    onto: Option<(u32, u32)>,
    sent: Duration,
}

/// The pickups on their way, and what was marked already.
#[derive(Debug, Default)]
pub struct SellMarks {
    waiting: BTreeMap<u32, Pickup>,
    marked: BTreeSet<u32>,
}

/// Shared between the looter and its host.
pub type SellMarksShared = Arc<Mutex<SellMarks>>;

impl SellMarks {
    /// The pickup of `t` is sent, onto the stack `onto` when it joins one.
    pub(super) fn sent(&mut self, t: &Thing, onto: Option<&Thing>, now: Duration) {
        let pickup = Pickup {
            rule: rule(t).map(str::to_owned),
            onto: onto.map(|s| (s.id, s.stack)),
            sent: now,
        };
        self.waiting.insert(t.id, pickup);
    }

    /// The pickup of `id` was refused or given up.
    pub(super) fn forget(&mut self, id: u32) {
        self.waiting.remove(&id);
    }

    /// Whether a pickup is still on its way.
    #[must_use]
    pub fn waits(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// The items to mark Junk now, by id: what arrived with no mark on it. A stack it joined is
    /// marked only where the same rule sells that too.
    pub fn arrived(&mut self, inv: &Inventory, now: Duration) -> Vec<u32> {
        let carried = |id: u32| {
            inv.items
                .get(&id)
                .filter(|t| inv.is_pack(t.container) || t.worn)
        };
        let mut ready = Vec::new();
        self.waiting.retain(|id, p| {
            if let Some(t) = carried(*id) {
                ready.extend(markable(t).then_some(*id));
                return false;
            }
            if let Some((stack, had)) = p.onto {
                let joined = !inv.items.contains_key(id);
                if let Some(t) = carried(stack).filter(|t| joined && t.stack > had) {
                    // Its new size is judged in a moment.
                    if t.judged.is_some() {
                        let same = sold(t) && rule(t) == p.rule.as_deref();
                        ready.extend((same && markable(t)).then_some(stack));
                        return false;
                    }
                }
            }
            now.saturating_sub(p.sent) < ARRIVAL
        });
        ready.retain(|id| self.marked.insert(*id));
        ready
    }
}

/// Whether `t` may take the mark: it has none, and is no rare, worn item or pack.
fn markable(t: &Thing) -> bool {
    t.mark.is_none() && !super::take::is_rare(t) && !t.worn && !t.pack
}
