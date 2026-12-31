//! Find a Feature's catalogue, ported from RynthAi's `FeatureCatalog.cs` and `FeatureSearch.cs`.
//!
//! The entries are the RynthSuite author's own files (`features/<area>.json`, the files his
//! website's search reads), kept as he sends them, with Pyreal's overlay (`features/pyreal.json`)
//! laid over them: an entry Pyreal has no counterpart for is hidden, one Pyreal has in another
//! place or way gets Pyreal's fields, and Pyreal's own features are added. A file that doesn't
//! read is left out. Their text is shown with American spelling ([`american`]).
//!
//! The search is RynthAi's: every typed word must match somewhere in the entry, as the start of
//! one of its words after light stemming, and the results are ranked by where each word hit.

use std::sync::LazyLock;

use serde::Deserialize;

/// One thing a player would look for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct FeatureEntry {
    pub id: String,
    pub name: String,
    pub plugin: String,
    pub group: String,
    pub summary: String,
    /// The ways to it, ">" between the steps.
    #[serde(rename = "where")]
    pub where_: Vec<String>,
    /// The typed command with its arguments, or empty.
    pub command: String,
    /// What the window's Open does: `window:<name>`, `rsettings:<row id>`, `settings:<tab>`,
    /// `ra:<words>`, or empty for none.
    pub open: String,
    pub settings: Vec<String>,
    pub keywords: Vec<String>,
    /// The one server it is on, by its id (`dreamweave`), or empty for any.
    pub server: String,
    /// It is there only while that server's interface is shown.
    pub under_server: bool,
}

impl FeatureEntry {
    /// Whether it is on `server`, the one the session is on, with its interface shown or not.
    #[must_use]
    pub fn on(&self, server: Option<&str>, shown: bool) -> bool {
        self.server.is_empty()
            || (server == Some(self.server.as_str()) && (shown || !self.under_server))
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct FeatureFile {
    features: Vec<FeatureEntry>,
}

/// One of Pyreal's changes to an entry: only the fields given replace the author's.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Change {
    id: String,
    /// Why Pyreal leaves it out; the entry is not shown.
    hide: Option<String>,
    name: Option<String>,
    plugin: Option<String>,
    summary: Option<String>,
    #[serde(rename = "where")]
    where_: Option<Vec<String>>,
    command: Option<String>,
    open: Option<String>,
    server: Option<String>,
    keywords_add: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Overlay {
    changes: Vec<Change>,
    extras: Vec<FeatureEntry>,
}

/// The author's files, by name.
const FILES: [(&str, &str); 12] = [
    ("rynthai", include_str!("../../../../features/rynthai.json")),
    (
        "rynthchat",
        include_str!("../../../../features/rynthchat.json"),
    ),
    (
        "rynthcore",
        include_str!("../../../../features/rynthcore.json"),
    ),
    (
        "rynthdefective",
        include_str!("../../../../features/rynthdefective.json"),
    ),
    (
        "rynthinventory",
        include_str!("../../../../features/rynthinventory.json"),
    ),
    (
        "rynthlua",
        include_str!("../../../../features/rynthlua.json"),
    ),
    (
        "rynthnav",
        include_str!("../../../../features/rynthnav.json"),
    ),
    (
        "rynthnet",
        include_str!("../../../../features/rynthnet.json"),
    ),
    (
        "rynthoracle",
        include_str!("../../../../features/rynthoracle.json"),
    ),
    (
        "rynthsort",
        include_str!("../../../../features/rynthsort.json"),
    ),
    (
        "rynthtracker",
        include_str!("../../../../features/rynthtracker.json"),
    ),
    (
        "rynthvision",
        include_str!("../../../../features/rynthvision.json"),
    ),
];

/// Pyreal's overlay.
const OVERLAY: &str = include_str!("../../../../features/pyreal.json");

/// The author's entries, Pyreal's overlay laid over them, and Pyreal's own; read once.
pub static CATALOG: LazyLock<Vec<FeatureEntry>> = LazyLock::new(|| build(&FILES, OVERLAY));

/// The catalogue of `files` with `overlay` laid over it. An entry with no id or name is dropped.
#[must_use]
pub fn build(files: &[(&str, &str)], overlay: &str) -> Vec<FeatureEntry> {
    let overlay: Overlay = serde_json::from_str(overlay).unwrap_or_default();
    let mut out = Vec::new();
    for (_, text) in files {
        let Ok(file) = serde_json::from_str::<FeatureFile>(text) else {
            continue;
        };
        for mut e in file.features {
            if e.id.trim().is_empty() || e.name.trim().is_empty() {
                continue;
            }
            match overlay.changes.iter().find(|c| c.id == e.id) {
                Some(c) if c.hide.is_some() => continue,
                Some(c) => apply(&mut e, c),
                None => {}
            }
            // The author's own Open is a command of RynthCore's, which Pyreal doesn't run.
            if !opens_in_pyreal(&e.open) {
                e.open.clear();
            }
            plain_words(&mut e);
            out.push(e);
        }
    }
    out.extend(
        overlay
            .extras
            .into_iter()
            .filter(|e| !e.id.trim().is_empty() && !e.name.trim().is_empty())
            .map(|mut e| {
                plain_words(&mut e);
                e
            }),
    );
    out
}

/// The dashboard's ⋯ and ⚙ keys by name, and … as dots: the window's font has none of them.
fn plain_words(e: &mut FeatureEntry) {
    let plain = |s: &str| {
        s.replace(" \u{22ef} >", " > Options >")
            .replace(" > \u{2699} >", " >")
            .replace('\u{22ef}', "Options")
            .replace('\u{2699}', "Settings")
            .replace('\u{2026}', "...")
            .replace("Chat command (no button)", "Chat command only")
    };
    let plain = |s: &str| american(&plain(s));
    e.name = plain(&e.name);
    e.summary = plain(&e.summary);
    for w in &mut e.where_ {
        *w = plain(w);
    }
}

/// `text` with the author's British words spelled the American way.
fn american(text: &str) -> String {
    [
        ("olou", "olo"),
        ("avou", "avo"),
        ("centred", "centered"),
        ("centre", "center"),
        ("grey", "gray"),
        ("Grey", "Gray"),
    ]
    .iter()
    .fold(text.to_owned(), |t, (from, to)| t.replace(from, to))
}

/// Whether `open` is one of the targets the window's Open takes.
#[must_use]
pub fn opens_in_pyreal(open: &str) -> bool {
    open.split_once(':').is_some_and(|(k, v)| {
        matches!(k, "window" | "rsettings" | "settings" | "ra") && !v.is_empty()
    })
}

fn apply(e: &mut FeatureEntry, c: &Change) {
    let set = |field: &mut String, v: &Option<String>| {
        if let Some(v) = v {
            v.clone_into(field);
        }
    };
    set(&mut e.name, &c.name);
    set(&mut e.plugin, &c.plugin);
    set(&mut e.summary, &c.summary);
    set(&mut e.command, &c.command);
    set(&mut e.open, &c.open);
    set(&mut e.server, &c.server);
    if let Some(w) = &c.where_ {
        e.where_.clone_from(w);
    }
    e.keywords.extend(c.keywords_add.iter().cloned());
}

/// Weights for the field a word hit in; the best one counts for that word.
pub const NAME_WEIGHT: u32 = 100;
pub const KEYWORD_WEIGHT: u32 = 60;
pub const COMMAND_WEIGHT: u32 = 45;
pub const GROUP_WEIGHT: u32 = 40;
pub const SUMMARY_WEIGHT: u32 = 30;
pub const WHERE_WEIGHT: u32 = 25;
pub const PLUGIN_WEIGHT: u32 = 20;
/// A word that is a whole word of the field, not only its start, scores this much more.
pub const WHOLE_WORD_BONUS: u32 = 10;

/// The groups in the order the browse view shows them; others follow by name.
pub const GROUP_ORDER: [&str; 21] = [
    "Help",
    "Windows",
    "Combat",
    "Buffs",
    "Hunting",
    "Navigation",
    "Looting",
    "Vendors",
    "Inventory",
    "Crafting",
    "Metas",
    "Character",
    "Quests",
    "Chat",
    "HUD",
    "Death",
    "Fellowship",
    "Pets",
    "Scripts",
    "Server",
    "Settings",
];

/// The words of `text`, lower case and without punctuation: "/ra hunt" is "ra" and "hunt", and
/// "don't" is "dont". British spellings are read as American ones, so either finds an entry.
#[must_use]
pub fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut w = String::new();
    for ch in american(text).chars() {
        if ch.is_alphanumeric() {
            w.extend(ch.to_lowercase());
        } else if ch == '\'' || ch == '\u{2019}' {
            continue;
        } else if !w.is_empty() {
            out.push(std::mem::take(&mut w));
        }
    }
    if !w.is_empty() {
        out.push(w);
    }
    out
}

/// Light stemming: a plural s ("vendors"), -ies, -ing ("looting"), -ed ("looted"), and a doubled
/// last letter after them ("stopped").
#[must_use]
pub fn stem(word: &str) -> String {
    let n = word.chars().count();
    let cut = |k: usize| word.chars().take(n - k).collect::<String>();
    if n > 5 && word.ends_with("ing") {
        undouble(cut(3))
    } else if n > 4 && word.ends_with("ed") {
        undouble(cut(2))
    } else if n > 4 && word.ends_with("ies") {
        cut(3) + "y"
    } else if n > 3 && word.ends_with('s') && !word.ends_with("ss") && !word.ends_with("us") {
        cut(1)
    } else {
        word.to_owned()
    }
}

/// "stopp" is "stop"; "kill", "pass" and "buzz" keep their double letter.
fn undouble(w: String) -> String {
    let c: Vec<char> = w.chars().collect();
    let n = c.len();
    if n >= 3
        && c[n - 1] == c[n - 2]
        && !matches!(c[n - 1], 'a' | 'e' | 'i' | 'o' | 'u' | 'l' | 's' | 'z')
    {
        c[..n - 1].iter().collect()
    } else {
        w
    }
}

/// How well typed word `q` matches field word `w`: 0 not at all, 1 as its start, 2 the whole
/// word after stemming.
#[must_use]
pub fn word_match(q: &str, w: &str) -> u32 {
    if q.is_empty() || w.is_empty() {
        return 0;
    }
    let (sq, sw) = (stem(q), stem(w));
    if sq == sw || q == w {
        2
    } else if sw.starts_with(&sq) || w.starts_with(q) {
        1
    } else {
        0
    }
}

fn field_match(q: &str, field: &[String]) -> u32 {
    field.iter().map(|w| word_match(q, w)).max().unwrap_or(0)
}

const fn weigh(m: u32, weight: u32) -> u32 {
    match m {
        0 => 0,
        2 => weight + WHOLE_WORD_BONUS,
        _ => weight,
    }
}

/// An entry's words, by field.
struct Fields {
    name: Vec<String>,
    keywords: Vec<String>,
    command: Vec<String>,
    group: Vec<String>,
    summary: Vec<String>,
    where_: Vec<String>,
    plugin: Vec<String>,
}

impl Fields {
    fn of(e: &FeatureEntry) -> Self {
        let mut command = words(&e.command);
        command.extend(words(&e.open));
        Self {
            name: words(&e.name),
            keywords: e.keywords.iter().flat_map(|k| words(k)).collect(),
            command,
            group: words(&e.group),
            summary: words(&e.summary),
            where_: e.where_.iter().flat_map(|w| words(w)).collect(),
            plugin: words(&e.plugin),
        }
    }
}

/// `e`'s score for `query_words`, 0 when a word matches nowhere.
#[must_use]
pub fn score(e: &FeatureEntry, query_words: &[String]) -> u32 {
    let f = Fields::of(e);
    let mut total = 0;
    for q in query_words {
        let best = [
            weigh(field_match(q, &f.name), NAME_WEIGHT),
            weigh(field_match(q, &f.keywords), KEYWORD_WEIGHT),
            weigh(field_match(q, &f.command), COMMAND_WEIGHT),
            weigh(field_match(q, &f.group), GROUP_WEIGHT),
            weigh(field_match(q, &f.summary), SUMMARY_WEIGHT),
            weigh(field_match(q, &f.where_), WHERE_WEIGHT),
            weigh(field_match(q, &f.plugin), PLUGIN_WEIGHT),
        ]
        .into_iter()
        .max()
        .unwrap_or(0);
        if best == 0 {
            return 0;
        }
        total += best;
    }
    total
}

fn compare_names(a: &FeatureEntry, b: &FeatureEntry) -> std::cmp::Ordering {
    a.name
        .to_lowercase()
        .cmp(&b.name.to_lowercase())
        .then_with(|| a.plugin.to_lowercase().cmp(&b.plugin.to_lowercase()))
}

/// The entries every word of `query` matches, best first, ties by name. With no words, every
/// entry in browse order with a score of 0.
#[must_use]
pub fn search<'a>(all: &'a [FeatureEntry], query: &str) -> Vec<(&'a FeatureEntry, u32)> {
    let q = words(query);
    if q.is_empty() {
        return grouped(all)
            .into_iter()
            .flat_map(|(_, es)| es.into_iter().map(|e| (e, 0)))
            .collect();
    }
    let mut hits: Vec<(&FeatureEntry, u32)> = all
        .iter()
        .map(|e| (e, score(e, &q)))
        .filter(|(_, s)| *s > 0)
        .collect();
    hits.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| compare_names(a.0, b.0)));
    hits
}

fn group_rank(g: &str) -> usize {
    GROUP_ORDER
        .iter()
        .position(|x| x.eq_ignore_ascii_case(g))
        .unwrap_or(GROUP_ORDER.len())
}

/// The entries by group, in [`GROUP_ORDER`] then by name; an entry with no group is in "Other".
/// Each group's entries are by name.
#[must_use]
pub fn grouped(all: &[FeatureEntry]) -> Vec<(String, Vec<&FeatureEntry>)> {
    let mut groups: Vec<(String, Vec<&FeatureEntry>)> = Vec::new();
    for e in all {
        let g = if e.group.trim().is_empty() {
            "Other"
        } else {
            e.group.trim()
        };
        match groups.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(g)) {
            Some((_, es)) => es.push(e),
            None => groups.push((g.to_owned(), vec![e])),
        }
    }
    groups.sort_by(|a, b| {
        group_rank(&a.0)
            .cmp(&group_rank(&b.0))
            .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    });
    for (_, es) in &mut groups {
        es.sort_by(|a, b| compare_names(a, b));
    }
    groups
}

/// "12 features match 'death'", "1 feature matches 'death'", "No feature matches 'xyz'", or
/// "40 features" with no words.
#[must_use]
pub fn count_line(count: usize, query: &str) -> String {
    let q = query.trim();
    if words(q).is_empty() {
        return if count == 1 {
            "1 feature".into()
        } else {
            format!("{count} features")
        };
    }
    match count {
        0 => format!("No feature matches '{q}'"),
        1 => format!("1 feature matches '{q}'"),
        n => format!("{n} features match '{q}'"),
    }
}

#[cfg(test)]
mod tests;
