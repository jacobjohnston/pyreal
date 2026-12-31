//! The sorting rules: which items a rule takes and which one an item follows.

use std::cmp::Ordering;

use super::kinds::{self, Class};
use super::packs::{Packs, SortItem};

/// The most kinds, names and letters of a name one rule holds.
pub const MAX_CLASSES: usize = 32;
pub const MAX_NAMES: usize = 16;
pub const MAX_NAME_LEN: usize = 64;
/// The most rules a character keeps, and the highest pack number.
pub const MAX_RULES: usize = 64;
pub const MAX_PACK: usize = 32;

/// Items of these kinds, or with one of these texts in their name, go to one side pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortRule {
    /// Tells rules apart while the game runs; a file never holds it.
    pub uid: u32,
    pub on: bool,
    pub classes: Vec<Class>,
    pub names: Vec<String>,
    /// The pack's number (1 is the top side pack), used while the pack itself is not carried.
    pub pack: usize,
    /// The pack's object id; 0 until it is known.
    pub pack_id: u32,
    /// What the pack was when it was picked ("Sack - Salvage, Gems").
    pub pack_note: String,
}

impl SortRule {
    /// An empty rule for pack `pack`.
    #[must_use]
    pub fn new(pack: usize) -> Self {
        use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
        static NEXT: AtomicU32 = AtomicU32::new(1);
        Self {
            uid: NEXT.fetch_add(1, Relaxed),
            on: true,
            classes: Vec::new(),
            names: Vec::new(),
            pack,
            pack_id: 0,
            pack_note: String::new(),
        }
    }

    /// A rule for these kinds and names.
    #[must_use]
    pub fn of(pack: usize, classes: &[Class], names: &[&str]) -> Self {
        let mut r = Self::new(pack);
        for c in classes {
            r.add_class(*c);
        }
        for n in names {
            r.add_name(n);
        }
        r
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.classes.is_empty() && self.names.is_empty()
    }

    #[must_use]
    pub fn has_class(&self, class: Class) -> bool {
        self.classes.contains(&class)
    }

    #[must_use]
    pub fn has_name(&self, text: &str) -> bool {
        self.names.iter().any(|n| same_text(n, text))
    }

    /// `false` when it is there already or the rule is full.
    pub fn add_class(&mut self, class: Class) -> bool {
        if self.has_class(class) || self.classes.len() >= MAX_CLASSES {
            return false;
        }
        self.classes.push(class);
        true
    }

    /// `false` when it was not there.
    pub fn remove_class(&mut self, class: Class) -> bool {
        let before = self.classes.len();
        self.classes.retain(|c| *c != class);
        self.classes.len() != before
    }

    /// `false` when it is blank, there already or the rule is full.
    pub fn add_name(&mut self, text: &str) -> bool {
        let t = clean(text);
        if t.is_empty() || self.has_name(&t) || self.names.len() >= MAX_NAMES {
            return false;
        }
        self.names.push(t);
        true
    }

    /// `false` when it was not there.
    pub fn remove_name(&mut self, text: &str) -> bool {
        let before = self.names.len();
        self.names.retain(|n| !same_text(n, text));
        self.names.len() != before
    }

    /// The same kinds, names and pack number.
    #[must_use]
    pub fn same_as(&self, o: &Self) -> bool {
        self.pack == o.pack
            && self.classes.len() == o.classes.len()
            && self.names.len() == o.names.len()
            && self.classes.iter().all(|c| o.has_class(*c))
            && self.names.iter().all(|n| o.has_name(n))
    }

    #[must_use]
    pub fn matches_name(&self, item: &SortItem) -> bool {
        self.matched_name(item).is_some()
    }

    /// The first of its names that is part of the item's.
    #[must_use]
    pub fn matched_name(&self, item: &SortItem) -> Option<&str> {
        self.names
            .iter()
            .find(|n| holds(&item.name, n))
            .map(String::as_str)
    }

    #[must_use]
    pub fn matches(&self, item: &SortItem) -> bool {
        self.on && (self.matches_name(item) || self.has_class(item.class))
    }

    /// `Gem, Key, name has "Opal"`: its kinds, then its names, each A to Z.
    #[must_use]
    pub fn describe(&self) -> String {
        if self.is_empty() {
            return "(empty: add a class or a name)".to_owned();
        }
        self.sorted_classes()
            .into_iter()
            .map(kinds::label)
            .chain(
                self.sorted_names()
                    .into_iter()
                    .map(|n| format!("name has \"{n}\"")),
            )
            .collect::<Vec<_>>()
            .join(", ")
    }

    #[must_use]
    pub fn sorted_classes(&self) -> Vec<Class> {
        let mut list = self.classes.clone();
        list.sort_by(|a, b| cmp_text(&kinds::label(*a), &kinds::label(*b)));
        list
    }

    #[must_use]
    pub fn sorted_names(&self) -> Vec<&str> {
        let mut list: Vec<&str> = self.names.iter().map(String::as_str).collect();
        list.sort_by(|a, b| cmp_text(a, b));
        list
    }

    /// The side pack it sends to (from 1; 0: none), and whether that is only because its own pack
    /// is not carried.
    #[must_use]
    pub fn resolve(&self, packs: &Packs) -> (usize, bool) {
        self.resolve_in(packs.sides.iter().map(|p| p.id))
    }

    /// As [`Self::resolve`], among the side packs with these ids.
    #[must_use]
    pub fn resolve_in(&self, ids: impl ExactSizeIterator<Item = u32>) -> (usize, bool) {
        let carried = ids.len();
        if self.pack_id != 0 {
            for (i, id) in ids.enumerate() {
                if id == self.pack_id {
                    return (i + 1, false);
                }
            }
        }
        if (1..=carried).contains(&self.pack) {
            (self.pack, self.pack_id != 0)
        } else {
            (0, false)
        }
    }
}

/// A name as a rule keeps it: trimmed, and cut to the longest a rule holds.
#[must_use]
pub fn clean(text: &str) -> String {
    let t = text.trim();
    t.chars()
        .take(MAX_NAME_LEN)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

/// Whether `part` is in `text`, whatever the case; an empty part is in nothing.
#[must_use]
pub fn holds(text: &str, part: &str) -> bool {
    if part.is_empty() || part.len() > text.len() {
        return false;
    }
    if text.is_ascii() && part.is_ascii() {
        return text
            .as_bytes()
            .windows(part.len())
            .any(|w| w.eq_ignore_ascii_case(part.as_bytes()));
    }
    text.to_lowercase().contains(&part.to_lowercase())
}

/// The same text, whatever the case.
#[must_use]
pub fn same_text(a: &str, b: &str) -> bool {
    cmp_text(a, b) == Ordering::Equal
}

/// A to Z, whatever the case.
#[must_use]
pub fn cmp_text(a: &str, b: &str) -> Ordering {
    a.chars()
        .flat_map(char::to_uppercase)
        .cmp(b.chars().flat_map(char::to_uppercase))
}

/// The rules that are on and take the item, the one it follows first: by name, then by kind, each
/// in the order they were saved. The others name the packs it may overflow into.
pub fn rules_for<'a>(
    rules: &'a [SortRule],
    item: &'a SortItem,
) -> impl Iterator<Item = &'a SortRule> {
    let on = move || rules.iter().filter(|r| r.on);
    on().filter(move |r| r.matches_name(item))
        .chain(on().filter(move |r| r.has_class(item.class) && !r.matches_name(item)))
}

/// The rule an item follows.
#[must_use]
pub fn rule_for<'a>(rules: &'a [SortRule], item: &'a SortItem) -> Option<&'a SortRule> {
    rules_for(rules, item).next()
}

/// The order a pack's rules are listed in: A to Z, empty ones last.
#[must_use]
pub fn cmp_listed(a: &SortRule, b: &SortRule) -> Ordering {
    a.is_empty()
        .cmp(&b.is_empty())
        .then_with(|| cmp_text(&a.describe(), &b.describe()))
        .then_with(|| a.uid.cmp(&b.uid))
}
