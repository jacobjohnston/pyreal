//! Auto Cram and Auto Stack (RynthAi's `InventoryManager`): loose items of the main pack go into
//! side packs, and part stacks of one thing are put together. One move at a time, seen to land
//! before it counts as failed, with a growing pause for one that does not.

use std::collections::BTreeMap;
use std::time::Duration;

use pyreal_plugin_api::AutoDomain;

use super::{Extra, Job, RynthLoot};
use crate::action::ActionKind;
use crate::command::Command;
use crate::inventory::{Inventory, Thing};

/// How long a move has to show.
const CONFIRM: Duration = Duration::from_secs(10);
/// Between moves.
const GAP: Duration = Duration::from_millis(500);
/// The pause after a failed move: doubled each time, to the most.
const BACKOFF: Duration = Duration::from_secs(5);
const MOST_BACKOFF: Duration = Duration::from_secs(5 * 60);
/// How long a pass asked for by hand lasts at most.
const MANUAL: Duration = Duration::from_secs(60);
/// A side pack takes a crammed item only with this many slots free.
const ROOM: u32 = 2;

/// One move: the item, and what it is moved onto or into.
type Key = (u32, u32);

#[derive(Debug)]
struct Move {
    sent: Duration,
    /// The stacks as they were, for a merge.
    stacks: (u32, u32),
}

#[derive(Debug, Default)]
pub(super) struct Packs {
    out: BTreeMap<Key, Move>,
    failed: BTreeMap<Key, (u32, Duration)>,
    last: Duration,
    cram_until: Option<Duration>,
    stack_until: Option<Duration>,
}

impl Packs {
    pub(super) fn cram_now(&mut self, now: Duration) {
        self.cram_until = Some(now + MANUAL);
    }

    pub(super) fn stack_now(&mut self, now: Duration) {
        self.stack_until = Some(now + MANUAL);
    }

    /// The passes asked for by hand are over.
    pub(super) fn cancel(&mut self) {
        self.out.clear();
        self.cram_until = None;
        self.stack_until = None;
    }

    fn may(&self, key: Key, now: Duration) -> bool {
        !self.out.contains_key(&key) && self.failed.get(&key).is_none_or(|(_, u)| now >= *u)
    }

    /// Judge the moves out: landed, or failed after their time.
    pub(super) fn tick(&mut self, inv: &Inventory, now: Duration) {
        let mut done = Vec::new();
        for (key, m) in &self.out {
            let (item, onto) = *key;
            let landed = match inv.items.get(&item) {
                None => true,
                Some(t) if m.stacks == (0, 0) => t.container == onto,
                Some(t) => {
                    t.stack < m.stacks.0
                        || inv.items.get(&onto).is_some_and(|o| o.stack > m.stacks.1)
                }
            };
            if landed {
                done.push((*key, true));
            } else if now.saturating_sub(m.sent) >= CONFIRM {
                done.push((*key, false));
            }
        }
        for (key, landed) in done {
            self.out.remove(&key);
            if landed {
                self.failed.remove(&key);
            } else {
                let f = self.failed.entry(key).or_insert((0, now));
                f.0 += 1;
                let pause = BACKOFF * (1 << (f.0 - 1).min(6));
                f.1 = now + pause.min(MOST_BACKOFF);
            }
        }
    }
}

/// A loose item of the main pack, and a side pack with room for it.
fn cram(p: &Packs, inv: &Inventory, now: Duration) -> Option<Key> {
    let main = inv.packs.first()?.id;
    let side = inv.packs.iter().skip(1).find(|s| s.free() >= ROOM)?.id;
    inv.carried()
        .find(|t| {
            t.container == main && !t.pack && !t.name.contains("Foci") && p.may((t.id, side), now)
        })
        .map(|t| (t.id, side))
}

/// The smallest part stack to put onto the largest of its kind, and how much of it fits.
fn stack(p: &Packs, inv: &Inventory, now: Duration) -> Option<(Key, u32, (u32, u32))> {
    let mut kinds: BTreeMap<(u32, &str), Vec<&Thing>> = BTreeMap::new();
    for t in inv.carried() {
        if t.max_stack > 1 && t.stack < t.max_stack && !t.pack {
            kinds.entry((t.class, t.name.as_str())).or_default().push(t);
        }
    }
    for parts in kinds.values_mut().filter(|v| v.len() > 1) {
        parts.sort_by(|a, b| b.stack.cmp(&a.stack).then(a.id.cmp(&b.id)));
        for (i, target) in parts.iter().enumerate() {
            for source in parts.iter().skip(i + 1).rev() {
                let key = (source.id, target.id);
                if p.may(key, now) {
                    let count = source.stack.min(target.max_stack - target.stack);
                    return Some((key, count, (source.stack, target.stack)));
                }
            }
        }
    }
    None
}

impl RynthLoot {
    pub(super) fn packs_job(&self, inv: &Inventory, now: Duration) -> Option<Job> {
        let p = &self.packs;
        if !inv.ready || inv.busy || !p.out.is_empty() || now.saturating_sub(p.last) < GAP {
            return None;
        }
        let by_hand = |until: Option<Duration>| until.is_some_and(|u| now < u);
        // Cramming first: room in the main pack matters more than tidy stacks.
        if self.settings.auto_cram || by_hand(p.cram_until) {
            if let Some((item, container)) = cram(p, inv, now) {
                let name = inv.items.get(&item).map_or("item", |t| t.name.as_str());
                return Some(Job {
                    command: Command::Take { item, container },
                    kind: ActionKind::PickUp,
                    domain: AutoDomain::Loot,
                    what: format!("putting the {name} in a side pack"),
                    extra: Extra::Pack {
                        key: (item, container),
                        stacks: (0, 0),
                    },
                });
            }
        }
        if self.settings.auto_stack || by_hand(p.stack_until) {
            if let Some((key, count, stacks)) = stack(p, inv, now) {
                let name = inv.items.get(&key.0).map_or("item", |t| t.name.as_str());
                return Some(Job {
                    command: Command::JoinSome {
                        item: key.0,
                        target: key.1,
                        count,
                    },
                    kind: ActionKind::PickUp,
                    domain: AutoDomain::Loot,
                    what: format!("stacking the {name}"),
                    extra: Extra::Pack { key, stacks },
                });
            }
        }
        None
    }

    pub(super) fn pack_sent(&mut self, key: Key, stacks: (u32, u32), now: Duration) {
        self.packs.last = now;
        self.packs.out.insert(key, Move { sent: now, stacks });
    }
}
