//! Which row each item bought from a player's own storage came from.
//!
//! DreamWeave's Mule lists what it holds under ids of the list's own, and an item taken out comes
//! under another. The server hands the items over in the order the rows were asked for, so what
//! was known of a row can go on with its item.

use std::collections::{BTreeSet, VecDeque};

use pyreal_primitives::ObjectId;
use pyreal_rules::vendor::split_vault_count;

use super::CountedBuy;

/// How many deliveries are kept for an interface to read.
const KEPT: usize = 512;

/// How many answered purchases wait for their items' descriptions.
const WAITING: usize = 16;

/// An item bought, and the row it came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Delivery {
    pub row: ObjectId,
    pub item: ObjectId,
}

/// The purchases of counted stock delivered since the character came in, open shop or not.
#[derive(Debug, Clone, Default)]
pub struct Deliveries {
    waiting: Vec<CountedBuy>,
    done: VecDeque<Delivery>,
}

/// A received item as its description has it.
struct Came {
    id: ObjectId,
    wcid: u32,
    name: String,
    stack: i64,
}

/// A row's name without the count DreamWeave writes in it.
pub(super) fn bare(name: &str) -> &str {
    split_vault_count(name).map_or(name, |(base, _)| base)
}

/// The row of `buy` each of `came` is from: one of its class with some of what was asked still to
/// come, by name where rows share a class. One that is none's came from somewhere else.
fn matched(buy: &CountedBuy, came: &[Came]) -> Vec<Delivery> {
    let mut left: Vec<i64> = buy.rows.iter().map(|r| i64::from(r.amount)).collect();
    let mut out = Vec::new();
    for c in came {
        let of_class = |i: &usize| buy.rows[*i].wcid == c.wcid;
        let named = (0..left.len())
            .filter(of_class)
            .any(|i| buy.rows[i].name == c.name);
        let row = (0..left.len())
            .filter(of_class)
            .find(|&i| left[i] > 0 && (!named || buy.rows[i].name == c.name));
        if let Some(i) = row {
            // A row of whole stacks kept apart counts stacks.
            left[i] -= if c.stack > left[i] { 1 } else { c.stack };
            out.push(Delivery {
                row: buy.rows[i].item,
                item: c.id,
            });
        }
    }
    out
}

impl crate::World {
    /// The items bought from counted rows since the character came in, oldest first.
    #[must_use]
    pub fn deliveries(&self) -> Vec<Delivery> {
        self.deliveries.done.iter().copied().collect()
    }

    /// Every item the player has now, which a purchase made now does not bring.
    pub(super) fn owned_items(&self) -> BTreeSet<ObjectId> {
        self.tables
            .weenies
            .iter()
            .map(|(id, _)| id)
            .filter(|id| self.is_owned_by_player(*id))
            .collect()
    }

    /// The server answered `buy`: its items are matched to its rows once they are described.
    pub(super) fn deliver(&mut self, buy: CountedBuy) {
        if buy.received.is_empty() {
            return;
        }
        if self.deliveries.waiting.len() == WAITING {
            self.deliveries.waiting.remove(0);
        }
        self.deliveries.waiting.push(buy);
        self.settle_deliveries();
    }

    pub(super) fn settle_deliveries(&mut self) {
        for buy in std::mem::take(&mut self.deliveries.waiting) {
            let came: Option<Vec<Came>> = buy
                .received
                .iter()
                .enumerate()
                .filter(|(i, id)| !buy.received[..*i].contains(id))
                .map(|(_, id)| id)
                .filter(|id| !buy.owned.contains(id))
                .map(|id| {
                    let pwd = &self.weenie(*id)?.pwd;
                    Some(Came {
                        id: *id,
                        wcid: pwd.wcid,
                        name: pwd.name.clone(),
                        stack: i64::from(pwd.stack_size.unwrap_or(1).max(1)),
                    })
                })
                .collect();
            match came {
                Some(came) => self.deliveries.done.extend(matched(&buy, &came)),
                None => self.deliveries.waiting.push(buy),
            }
        }
        let over = self.deliveries.done.len().saturating_sub(KEPT);
        self.deliveries.done.drain(..over);
    }
}
