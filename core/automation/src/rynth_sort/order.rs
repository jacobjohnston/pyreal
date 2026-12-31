//! The order items keep inside a pack, and the moves that get a pack there.
//!
//! By name A to Z, then by class id and object id, so a pack has one order however its items got
//! there; optionally by kind first. One item moves at a time, to a slot counted without it. The
//! longest run of items already in order stays, and each move makes it longer.

use std::cmp::Ordering;

use super::handy::Handy;
use super::kinds;
use super::packs::SortItem;
use super::rules::cmp_text;

/// How a pack is ordered.
#[derive(Debug, Clone, Copy, Default)]
pub struct Order<'a> {
    /// By kind first, then by name.
    pub kind_first: bool,
    /// Handy items before the rest (the main pack).
    pub handy: Option<&'a Handy>,
}

impl Order<'_> {
    #[must_use]
    pub fn cmp(&self, a: &SortItem, b: &SortItem) -> Ordering {
        if let Some(h) = self.handy {
            let front = h.takes(b).cmp(&h.takes(a));
            if front != Ordering::Equal {
                return front;
            }
        }
        if self.kind_first && a.class != b.class {
            return cmp_text(&kinds::label(a.class), &kinds::label(b.class))
                .then(a.class.cmp(&b.class));
        }
        cmp_text(&a.name, &b.name)
            .then_with(|| a.name.cmp(&b.name))
            .then(a.wcid.cmp(&b.wcid))
            .then(a.id.cmp(&b.id))
    }

    /// Each item's place in the order.
    fn ranks(&self, items: &[SortItem]) -> Vec<usize> {
        let mut by_order: Vec<usize> = (0..items.len()).collect();
        by_order.sort_by(|a, b| self.cmp(&items[*a], &items[*b]));
        let mut rank = vec![0; items.len()];
        for (r, i) in by_order.into_iter().enumerate() {
            rank[i] = r;
        }
        rank
    }

    /// How many items are out of place.
    #[must_use]
    pub fn out_of_place(&self, items: &[SortItem]) -> usize {
        kept(&self.ranks(items)).into_iter().filter(|k| !k).count()
    }

    /// The next move that puts the pack in order: which item, and the slot it goes to.
    #[must_use]
    pub fn next_move(
        &self,
        items: &[SortItem],
        movable: impl Fn(&SortItem) -> bool,
    ) -> Option<(usize, usize)> {
        let rank = self.ranks(items);
        let kept = kept(&rank);
        let pick = (0..items.len())
            .filter(|i| !kept[*i] && movable(&items[*i]))
            .min_by_key(|i| rank[*i])?;
        // Right after the last kept item that comes before it.
        let after = (0..items.len()).rfind(|i| kept[*i] && rank[*i] < rank[pick]);
        let place = match after {
            None => 0,
            Some(a) if a > pick => a,
            Some(a) => a + 1,
        };
        Some((pick, place))
    }

    /// The slot an arriving item takes to land in its place.
    #[must_use]
    pub fn insert_at(&self, items: &[SortItem], arriving: &SortItem) -> usize {
        items
            .iter()
            .rposition(|i| self.cmp(i, arriving) == Ordering::Less)
            .map_or(0, |i| i + 1)
    }
}

/// Which places hold a longest rising run of ranks: they stay put.
fn kept(rank: &[usize]) -> Vec<bool> {
    let n = rank.len();
    let mut len = vec![1usize; n];
    let mut prev = vec![None; n];
    let mut best: Option<usize> = None;
    for i in 0..n {
        for j in 0..i {
            if rank[j] < rank[i] && len[j] + 1 > len[i] {
                len[i] = len[j] + 1;
                prev[i] = Some(j);
            }
        }
        if best.is_none_or(|b| len[i] > len[b]) {
            best = Some(i);
        }
    }
    let mut kept = vec![false; n];
    while let Some(i) = best {
        kept[i] = true;
        best = prev[i];
    }
    kept
}

/// Whether the client has named each item: one it has not would sort first and move again later.
#[must_use]
pub fn all_named(items: &[SortItem]) -> bool {
    items.iter().all(|i| !i.name.is_empty())
}

/// How many slots at the front hold handy items, or items that can't move now.
#[must_use]
pub fn front_run(items: &[SortItem], handy: &Handy, movable: impl Fn(&SortItem) -> bool) -> usize {
    items
        .iter()
        .position(|i| !handy.takes(i) && movable(i))
        .unwrap_or(items.len())
}

/// The next handy item that goes to the front, leaving the others in their order.
#[must_use]
pub fn front_move(
    items: &[SortItem],
    handy: &Handy,
    movable: impl Fn(&SortItem) -> bool,
) -> Option<(usize, usize)> {
    let front = front_run(items, handy, &movable);
    (front..items.len())
        .find(|i| handy.takes(&items[*i]) && movable(&items[*i]))
        .map(|i| (i, front))
}

/// Handy items that can move and are not at the front yet.
#[must_use]
pub fn handy_behind(
    items: &[SortItem],
    handy: &Handy,
    movable: impl Fn(&SortItem) -> bool,
) -> usize {
    let front = front_run(items, handy, &movable);
    items[front..]
        .iter()
        .filter(|i| handy.takes(i) && movable(i))
        .count()
}
