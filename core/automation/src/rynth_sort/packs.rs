//! The character's packs as one read found them.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::kinds::{self, Class};
use super::rules::same_text;

/// How many items a pack holds when the client does not say.
pub const SIDE_CAPACITY: usize = 24;
pub const MAIN_CAPACITY: usize = 102;

/// What a sentence calls the main pack.
pub const MAIN_NAME: &str = "main pack";

/// One loose item in a pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortItem {
    pub id: u32,
    pub name: Arc<str>,
    pub class: Class,
    pub wcid: u32,
    pub stack: u32,
    pub max_stack: u32,
}

impl SortItem {
    /// Packs and foci never move.
    #[must_use]
    pub const fn sortable(&self) -> bool {
        !matches!(self.class, kinds::CONTAINER | kinds::FOCI)
    }

    /// Its name, or its number while the client has none.
    #[must_use]
    pub fn called(&self) -> String {
        if self.name.is_empty() {
            format!("0x{:08X}", self.id)
        } else {
            self.name.to_string()
        }
    }

    /// The same kind of thing: the same class id, or the same name when one is not known.
    #[must_use]
    pub fn same_kind(&self, o: &Self) -> bool {
        if self.wcid != 0 && o.wcid != 0 {
            self.wcid == o.wcid
        } else {
            self.name == o.name && !self.name.is_empty()
        }
    }

    /// A stack that could take more.
    #[must_use]
    pub const fn has_room(&self) -> bool {
        self.max_stack > 1 && self.stack < self.max_stack
    }
}

/// The main pack or a side pack, its items in slot order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SortPack {
    pub id: u32,
    pub name: Arc<str>,
    /// 0 when the client has not said.
    pub capacity: usize,
    pub items: Vec<SortItem>,
    /// Its place in the pack column, 1 at the top, foci counted; 0 when not known.
    pub column: usize,
}

impl SortPack {
    /// The commonest kinds in it ("Salvage, Gems").
    #[must_use]
    pub fn summary(&self) -> String {
        if self.items.is_empty() {
            return "empty".to_owned();
        }
        let mut counts: Vec<(String, usize)> = Vec::new();
        for it in &self.items {
            let kind = summary_kind(it);
            if kind.is_empty() {
                continue;
            }
            match counts.iter_mut().find(|(k, _)| *k == kind) {
                Some((_, n)) => *n += 1,
                None => counts.push((kind, 1)),
            }
        }
        if counts.is_empty() {
            return "unknown items".to_owned();
        }
        counts.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        counts.truncate(3);
        let kinds: Vec<String> = counts.into_iter().map(|(k, _)| k).collect();
        kinds.join(", ")
    }

    /// "Sack - Salvage, Gems": what a rule remembers of its pack.
    #[must_use]
    pub fn note(&self) -> String {
        format!("{} - {}", self.called(), self.summary())
    }

    /// Its name, or "Pack" while the client has none.
    #[must_use]
    pub fn called(&self) -> &str {
        if self.name.is_empty() {
            "Pack"
        } else {
            &self.name
        }
    }
}

/// The kind an item counts as in a pack's summary: its name where the kind says little.
fn summary_kind(it: &SortItem) -> String {
    if !matches!(it.class, kinds::MISC | kinds::UNKNOWN | kinds::BUNDLE) {
        return kinds::plural(it.class);
    }
    let n = it.name.trim();
    if n.chars().count() <= 24 {
        return n.to_owned();
    }
    n.chars().take(23).chain(['~']).collect()
}

/// A side pack or a focus in the main pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortSlot {
    pub id: u32,
    /// How many items it holds: 0 for a focus, `None` when not known yet.
    pub capacity: Option<usize>,
}

impl SortSlot {
    #[must_use]
    pub fn is_pack(&self) -> bool {
        self.capacity.is_some_and(|c| c > 0)
    }
}

/// The main pack and the side packs, the top one of the pack column first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Packs {
    pub main: SortPack,
    pub sides: Vec<SortPack>,
    /// Every side pack and focus, by object id: how RynthSort's first version numbered packs.
    pub slots: Vec<SortSlot>,
    /// What is worn or wielded.
    pub worn: BTreeSet<u32>,
}

impl Packs {
    /// Side pack `id`'s number, from 1; 0 when it is not carried.
    #[must_use]
    pub fn number_of(&self, id: u32) -> usize {
        self.sides
            .iter()
            .position(|p| p.id == id && id != 0)
            .map_or(0, |i| i + 1)
    }

    /// Pack `number`: 0 is the main pack.
    #[must_use]
    pub fn pack(&self, number: usize) -> Option<&SortPack> {
        match number {
            0 => Some(&self.main),
            n => self.sides.get(n - 1),
        }
    }

    /// How many items pack `number` holds.
    #[must_use]
    pub fn capacity(&self, number: usize) -> usize {
        let fallback = if number == 0 {
            MAIN_CAPACITY
        } else {
            SIDE_CAPACITY
        };
        match self.pack(number).map_or(0, |p| p.capacity) {
            0 => fallback,
            c => c,
        }
    }

    /// Each pack with its number, the main pack first.
    pub fn all(&self) -> impl Iterator<Item = (usize, &SortPack)> {
        std::iter::once(&self.main).chain(&self.sides).enumerate()
    }

    /// Where an item is: its pack's number and the item.
    #[must_use]
    pub fn find(&self, id: u32) -> Option<(usize, &SortItem)> {
        self.all()
            .find_map(|(n, p)| p.items.iter().find(|i| i.id == id).map(|i| (n, i)))
    }

    /// What a sentence calls pack `number`: "main pack", "Satchel", or "Satchel (2)" when two
    /// carried packs share the name.
    #[must_use]
    pub fn label(&self, number: usize) -> String {
        if number == 0 {
            return MAIN_NAME.to_owned();
        }
        let Some(name) = self.sides.get(number - 1).map(|p| p.name.trim()) else {
            return format!("pack {number}");
        };
        if name.is_empty() {
            return format!("pack {number}");
        }
        let shared = self
            .sides
            .iter()
            .enumerate()
            .any(|(i, p)| i != number - 1 && same_text(p.name.trim(), name));
        if shared {
            format!("{name} ({number})")
        } else {
            name.to_owned()
        }
    }

    /// Puts the side packs in the pack column's order. A pack the column does not list goes last.
    pub fn order_by_column(&mut self, column: &[u32]) {
        let place: BTreeMap<u32, usize> = column
            .iter()
            .rev()
            .zip((1..=column.len()).rev())
            .map(|(id, i)| (*id, i))
            .collect();
        for p in &mut self.sides {
            p.column = place.get(&p.id).copied().unwrap_or(0);
        }
        self.sides
            .sort_by_key(|p| if p.column == 0 { usize::MAX } else { p.column });
    }
}
