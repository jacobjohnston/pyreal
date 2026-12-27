//! The merged view of every character's file (RynthInventory's `InventoryIndex`): a row per item
//! carried, worn or in storage. A character appears once, from its newest file (this client's
//! own record always wins); a storage container appears once per server, from whichever
//! character saw it open last. Searching works as the inventory's own search does.

use std::collections::{BTreeMap, BTreeSet};

use super::rating;
use super::record::{self, Category, ItemRecord, Place, Snapshot, StorageRecord};

/// One character in the merged view.
#[derive(Debug, Clone, Default)]
pub struct Character {
    pub snapshot: Snapshot,
    /// The file it came from; empty for this client's own record.
    pub file: String,
    pub here_server: bool,
    pub here: bool,
    pub items: usize,
    pub storage: Vec<StorageRecord>,
}

impl Character {
    #[must_use]
    pub fn key(&self) -> String {
        self.snapshot.key()
    }
}

/// One item in the merged view.
#[derive(Debug, Clone)]
pub struct Row {
    /// Its character, by its place in [`Index::characters`].
    pub owner: usize,
    pub item: ItemRecord,
    /// The storage it is in, by id, or `None` when carried.
    pub storage: Option<u32>,
    /// "Main pack > Sack", "Equipped: Head", "Storage near 42.1N, 33.6E".
    pub place: String,
    /// When it was seen, in seconds since 1970.
    pub seen: u64,
    /// The name's words, and with them the material, spells and mod names, lower case.
    name_words: Vec<String>,
    wide_words: Vec<String>,
}

/// What the search asks for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Query {
    pub text: String,
    /// A server's key, or `None` for every server.
    pub server: Option<String>,
    /// A character's key, or `None` for every character.
    pub character: Option<String>,
    pub category: Option<Category>,
    pub storage: bool,
    pub equipped: bool,
    /// Also match the material and the spells.
    pub wide: bool,
    pub sort: Sort,
    pub descending: bool,
}

/// What the results are sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Name,
    Character,
    Count,
    Value,
    Burden,
    Category,
    Seen,
}

impl Sort {
    pub const ALL: [Self; 7] = [
        Self::Name,
        Self::Character,
        Self::Count,
        Self::Value,
        Self::Burden,
        Self::Category,
        Self::Seen,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Character => "Character",
            Self::Count => "Count",
            Self::Value => "Value",
            Self::Burden => "Burden",
            Self::Category => "Category",
            Self::Seen => "Last seen",
        }
    }
}

/// A total for one name over the results: "Pyreal: 12,345 across 4 characters".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Total {
    pub name: String,
    pub count: u64,
    pub characters: usize,
    pub servers: usize,
    /// The rows it totals, by their place in [`Found::rows`].
    pub rows: Vec<usize>,
}

/// A search's answer.
#[derive(Debug, Clone, Default)]
pub struct Found {
    /// Rows, by their place in [`Index::rows`].
    pub rows: Vec<usize>,
    /// By name, the largest count first.
    pub totals: Vec<Total>,
    pub count: u64,
    pub characters: usize,
}

/// The merged view.
#[derive(Debug, Clone, Default)]
pub struct Index {
    pub characters: Vec<Character>,
    pub rows: Vec<Row>,
    /// Each server's name, this one first.
    pub servers: Vec<String>,
}

fn words_of(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn merge_storage(into: &mut Vec<StorageRecord>, from: &[StorageRecord]) {
    for st in from {
        match into.iter_mut().find(|x| x.id == st.id) {
            Some(have) if st.seen > have.seen => *have = st.clone(),
            Some(_) => {}
            None => into.push(st.clone()),
        }
    }
}

impl Index {
    /// The view of `files` (each with the path it was read from) and this client's own record
    /// `live`, on the server `here`.
    #[must_use]
    pub fn build(files: Vec<(String, Snapshot)>, live: Option<&Snapshot>, here: &str) -> Self {
        let here_key = record::server_key(here);
        let live_key = live.map(Snapshot::key);
        let mut by_key: BTreeMap<String, Character> = BTreeMap::new();
        let all = files
            .into_iter()
            .map(|(f, s)| (f, s, false))
            .chain(live.map(|s| (String::new(), s.clone(), true)));
        for (file, s, is_live) in all {
            if s.character.trim().is_empty() {
                continue;
            }
            let k = s.key();
            if let Some(have) = by_key.get_mut(&k) {
                let have_live = have.file.is_empty();
                let replace = is_live || (!have_live && s.scanned > have.snapshot.scanned);
                merge_storage(&mut have.storage, &s.storage);
                if replace {
                    have.snapshot = s;
                    have.file = file;
                }
                continue;
            }
            let mut c = Character {
                file,
                ..Character::default()
            };
            merge_storage(&mut c.storage, &s.storage);
            c.snapshot = s;
            by_key.insert(k, c);
        }
        let mut characters: Vec<Character> = by_key.into_values().collect();
        for c in &mut characters {
            c.here_server = record::server_key(&c.snapshot.server) == here_key;
            c.here = live_key.as_deref() == Some(c.key().as_str());
            c.items = c.snapshot.items.len();
        }
        characters.sort_by(|a, b| {
            b.here_server
                .cmp(&a.here_server)
                .then_with(|| cmp_text(&a.snapshot.server, &b.snapshot.server))
                .then_with(|| cmp_text(&a.snapshot.character, &b.snapshot.character))
        });
        let mut index = Self {
            characters,
            ..Self::default()
        };
        // One copy of a storage container per server: the one seen open last.
        let mut storage: BTreeMap<(String, u32), (usize, StorageRecord)> = BTreeMap::new();
        for (i, c) in index.characters.iter().enumerate() {
            let server = record::server_key(&c.snapshot.server);
            for st in &c.storage {
                let k = (server.clone(), st.id);
                if storage.get(&k).is_none_or(|(_, have)| st.seen > have.seen) {
                    storage.insert(k, (i, st.clone()));
                }
            }
        }
        for (i, c) in index.characters.iter().enumerate() {
            for it in &c.snapshot.items {
                index.rows.push(row(i, it, None, c.snapshot.scanned));
            }
            if !index
                .servers
                .iter()
                .any(|s| record::server_key(s) == record::server_key(&c.snapshot.server))
            {
                index.servers.push(c.snapshot.server.clone());
            }
        }
        for (owner, st) in storage.into_values() {
            for it in &st.items {
                index.rows.push(row(owner, it, Some(&st), st.seen));
            }
        }
        index
    }

    /// The rows `q` asks for, sorted, and the totals by name.
    #[must_use]
    pub fn query(&self, q: &Query) -> Found {
        let (text, ratings) = rating::split(&terms(&q.text));
        let mut found = Found::default();
        for (i, r) in self.rows.iter().enumerate() {
            let owner = &self.characters[r.owner];
            if q.server
                .as_ref()
                .is_some_and(|s| *s != record::server_key(&owner.snapshot.server))
                || q.character.as_ref().is_some_and(|k| *k != owner.key())
                || q.category
                    .is_some_and(|c| c != Category::of(r.item.item_type))
                || (!q.storage && r.storage.is_some())
                || (!q.equipped && r.item.place == Place::Equipped)
            {
                continue;
            }
            let hay = if q.wide { &r.wide_words } else { &r.name_words };
            let item_type = r.item.item_type;
            let word_hit = |w: &str| {
                if w.contains(' ') {
                    // A quoted phrase: in that order, anywhere.
                    hay.join(" ").contains(w)
                } else {
                    hay.iter().any(|h| h.starts_with(w))
                        || crate::ui::panels::pack_search::names_kind(w, item_type)
                }
            };
            if !text.iter().all(|w| word_hit(w))
                || !ratings
                    .iter()
                    .all(|t| rating::matches(t, &r.item) || (t.bare && word_hit(&t.text)))
            {
                continue;
            }
            found.rows.push(i);
        }
        let by = |a: &Row, b: &Row| -> std::cmp::Ordering {
            let name = || cmp_text(&record::shown_name(&a.item), &record::shown_name(&b.item));
            let (oa, ob) = (&self.characters[a.owner], &self.characters[b.owner]);
            match q.sort {
                Sort::Name => name(),
                Sort::Character => {
                    cmp_text(&oa.snapshot.character, &ob.snapshot.character).then_with(name)
                }
                Sort::Count => a.item.stack.cmp(&b.item.stack).then_with(name),
                Sort::Value => a.item.value.cmp(&b.item.value).then_with(name),
                Sort::Burden => a.item.burden.cmp(&b.item.burden).then_with(name),
                Sort::Category => Category::of(a.item.item_type)
                    .label()
                    .cmp(Category::of(b.item.item_type).label())
                    .then_with(name),
                Sort::Seen => b.seen.cmp(&a.seen).then_with(name),
            }
        };
        found.rows.sort_by(|&i, &j| {
            let (a, b) = (&self.rows[i], &self.rows[j]);
            let (oa, ob) = (&self.characters[a.owner], &self.characters[b.owner]);
            // The server you're on comes first, whatever the sort.
            ob.here_server.cmp(&oa.here_server).then_with(|| {
                let c = by(a, b);
                let c = if q.descending { c.reverse() } else { c };
                c.then_with(|| cmp_text(&oa.snapshot.character, &ob.snapshot.character))
                    .then_with(|| a.item.id.cmp(&b.item.id))
            })
        });
        let mut totals: BTreeMap<String, Total> = BTreeMap::new();
        let mut characters = BTreeSet::new();
        for (n, &i) in found.rows.iter().enumerate() {
            let r = &self.rows[i];
            let shown = record::shown_name(&r.item);
            let t = totals.entry(shown.to_lowercase()).or_insert_with(|| Total {
                name: shown,
                ..Total::default()
            });
            let count = u64::from(r.item.stack.max(1));
            t.count += count;
            t.rows.push(n);
            found.count += count;
            characters.insert(self.characters[r.owner].key());
        }
        found.characters = characters.len();
        let mut totals: Vec<Total> = totals.into_values().collect();
        for t in &mut totals {
            let (mut cs, mut ss) = (BTreeSet::new(), BTreeSet::new());
            for &n in &t.rows {
                let o = &self.characters[self.rows[found.rows[n]].owner];
                cs.insert(o.key());
                ss.insert(record::server_key(&o.snapshot.server));
            }
            t.characters = cs.len();
            t.servers = ss.len();
        }
        totals.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then_with(|| cmp_text(&a.name, &b.name))
        });
        found.totals = totals;
        found
    }
}

fn cmp_text(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}

fn row(owner: usize, it: &ItemRecord, st: Option<&StorageRecord>, seen: u64) -> Row {
    let path = it.path.join(" > ");
    let place = match st {
        Some(st) => {
            let label = if !st.label.is_empty() {
                st.label.clone()
            } else if !st.name.is_empty() {
                st.name.clone()
            } else {
                "Storage".to_owned()
            };
            if path.is_empty() {
                label
            } else {
                format!("{label} > {path}")
            }
        }
        None if it.place == Place::Equipped => {
            let slot = record::slot_names(it.slot);
            if slot.is_empty() {
                "Equipped".to_owned()
            } else {
                format!("Equipped: {slot}")
            }
        }
        None if path.is_empty() => "Main pack".to_owned(),
        None => path,
    };
    let name_words = words_of(&record::shown_name(it));
    let mut wide_words = name_words.clone();
    wide_words.extend(words_of(&it.material));
    for s in &it.spells {
        wide_words.extend(words_of(s));
    }
    for m in &it.mods {
        wide_words.extend(words_of(record::mod_name(m)));
    }
    Row {
        owner,
        item: it.clone(),
        storage: st.map(|s| s.id),
        place,
        seen,
        name_words,
        wide_words,
    }
}

/// The search's words, lower case: split on spaces, a "quoted phrase" one word.
#[must_use]
pub fn terms(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let t = text.trim().to_lowercase();
    let mut rest = t.as_str();
    while !rest.is_empty() {
        rest = rest.trim_start();
        if let Some(q) = rest.strip_prefix('"') {
            let end = q.find('"').unwrap_or(q.len());
            let phrase = q[..end].trim();
            if !phrase.is_empty() {
                out.push(phrase.to_owned());
            }
            rest = q.get(end + 1..).unwrap_or("");
        } else {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            if end > 0 {
                out.push(rest[..end].to_owned());
            }
            rest = &rest[end..];
        }
    }
    out
}

/// "Pyreal: 12,345 across 4 characters", with "on 2 servers" when more than one.
#[must_use]
pub fn total_text(t: &Total) -> String {
    let mut s = format!(
        "{}: {} across {} character{}",
        t.name,
        thousands(t.count),
        t.characters,
        if t.characters == 1 { "" } else { "s" }
    );
    if t.servers > 1 {
        s.push_str(&format!(" on {} servers", t.servers));
    }
    s
}

/// A count with thousands marked: 12,345.
#[must_use]
pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// "just now", "12 minutes ago", "5 hours ago", "3 days ago"; "never" for 0.
#[must_use]
pub fn age(at: u64, now: u64) -> String {
    if at == 0 {
        return "never".to_owned();
    }
    let d = now.saturating_sub(at);
    let plural = |n: u64, one: &str| format!("{n} {one}{} ago", if n == 1 { "" } else { "s" });
    if d < 60 {
        "just now".to_owned()
    } else if d < 3600 {
        plural(d / 60, "minute")
    } else if d < 86_400 {
        plural(d / 3600, "hour")
    } else {
        plural(d / 86_400, "day")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_rules::weenie::item_type as t;

    fn item(id: u32, name: &str, stack: u32) -> ItemRecord {
        ItemRecord {
            id,
            name: name.into(),
            stack,
            ..ItemRecord::default()
        }
    }

    fn snap(server: &str, who: &str, scanned: u64, items: Vec<ItemRecord>) -> Snapshot {
        Snapshot {
            server: server.into(),
            character: who.into(),
            scanned,
            items,
            ..Snapshot::default()
        }
    }

    #[test]
    fn a_character_shows_once_from_its_newest_file_and_the_live_one_wins() {
        let old = snap("Thistledown", "Bob", 10, vec![item(1, "Pyreal", 5)]);
        let new = snap("Thistledown", "bob", 20, vec![item(1, "Pyreal", 9)]);
        let index = Index::build(
            vec![("a".into(), old.clone()), ("b".into(), new)],
            None,
            "Thistledown",
        );
        assert_eq!(index.characters.len(), 1);
        assert_eq!(index.rows[0].item.stack, 9);
        let live = snap("Thistledown", "Bob", 1, vec![item(1, "Pyreal", 2)]);
        let index = Index::build(vec![("a".into(), old)], Some(&live), "Thistledown");
        assert_eq!(index.rows[0].item.stack, 2);
        assert!(index.characters[0].here && index.characters[0].here_server);
    }

    #[test]
    fn storage_shows_once_from_whoever_saw_it_last() {
        let st = |seen, n| StorageRecord {
            id: 7,
            name: "Storage".into(),
            seen,
            items: vec![item(100, "Steel Salvage", n)],
            ..StorageRecord::default()
        };
        let mut a = snap("Srv", "A", 1, vec![]);
        a.storage = vec![st(5, 1)];
        let mut b = snap("Srv", "B", 1, vec![]);
        b.storage = vec![st(9, 3)];
        let index = Index::build(vec![("a".into(), a), ("b".into(), b)], None, "Srv");
        assert_eq!(index.rows.len(), 1);
        assert_eq!(index.rows[0].item.stack, 3);
        assert_eq!(
            index.characters[index.rows[0].owner].snapshot.character,
            "B"
        );
        assert_eq!(index.rows[0].place, "Storage");
    }

    #[test]
    fn the_search_matches_as_the_inventory_does_and_totals_by_name() {
        let mut gem = item(3, "Rare Gem of Power", 1);
        gem.item_type = t::GEM;
        gem.spells = vec!["Legendary Strength".into()];
        let a = snap("Srv", "A", 1, vec![item(1, "Pyreal", 100), gem]);
        let b = snap("Other", "B", 1, vec![item(2, "Pyreal", 50)]);
        let index = Index::build(vec![("a".into(), a), ("b".into(), b)], None, "Srv");
        let all = Query {
            storage: true,
            equipped: true,
            ..Query::default()
        };
        let found = index.query(&Query {
            text: "pyr".into(),
            ..all.clone()
        });
        assert_eq!(found.rows.len(), 2);
        assert_eq!(
            total_text(&found.totals[0]),
            "Pyreal: 150 across 2 characters on 2 servers"
        );
        // This server first, whatever the sort.
        assert_eq!(index.rows[found.rows[0]].item.stack, 100);
        assert_eq!(
            index
                .query(&Query {
                    text: "gems".into(),
                    ..all.clone()
                })
                .rows
                .len(),
            1
        );
        assert!(index
            .query(&Query {
                text: "strength".into(),
                ..all.clone()
            })
            .rows
            .is_empty());
        assert_eq!(
            index
                .query(&Query {
                    text: "strength".into(),
                    wide: true,
                    ..all.clone()
                })
                .rows
                .len(),
            1
        );
        assert_eq!(
            index
                .query(&Query {
                    text: "\"gem of\"".into(),
                    ..all
                })
                .rows
                .len(),
            1
        );
        // A DreamWeave mod is found by its name, with the materials and spells.
        let mut bow = item(4, "Yew Bow", 1);
        bow.mods = vec![
            "Heft [70%]: +15.4 damage".into(),
            "Harbinger's Guard [72%]: +86 shield armor".into(),
        ];
        let modded = Index::build(
            vec![("c".into(), snap("Srv", "C", 1, vec![bow]))],
            None,
            "Srv",
        );
        let search = |text: &str, wide| {
            let q = Query {
                text: text.into(),
                wide,
                storage: true,
                equipped: true,
                ..Query::default()
            };
            modded.query(&q).rows.len()
        };
        assert_eq!((search("heft", false), search("heft", true)), (0, 1));
        assert_eq!(search("harb guard", true), 1);
        assert_eq!(search("damage", true), 0, "what a mod does is not its name");
        assert_eq!(terms(r#"a "b c" d"#), ["a", "b c", "d"]);
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(age(100, 100 + 7200), "2 hours ago");
    }
}
