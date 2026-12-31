//! The Ask tab's search: a question matched against the quest list and the guide with BM25, where
//! a note's name counts more than its text. Nothing leaves the client.

use std::collections::{HashMap, HashSet};

use crate::catalog::Catalog;
use crate::guide::Guide;

const K1: f64 = 1.2;
const B: f64 = 0.75;
const TITLE_WEIGHT: f64 = 3.0;
const SNIPPET_MAX: usize = 260;
/// Hits shown for a question, and the most from one quest.
pub const TOP: usize = 5;
const PER_TITLE: usize = 2;

/// What a note opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opens {
    /// A quest flag on the Quests tab.
    Quest(String),
    /// A quest of the Guide tab, by its title.
    Guide(String),
    /// A contract of the Guide tab, by its title.
    Contract(String),
}

/// One searchable note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub title: String,
    /// Where it is: "Quest list", "Guide: Walkthrough".
    pub section: String,
    pub text: String,
    pub opens: Opens,
}

/// A note that matched, with the sentence that matched best.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub note: Note,
    pub score: f64,
    pub snippet: String,
}

const STOP: &str = " a an the of to in on for and or is are was were be been how do does did what \
    where who whom which when why i my me you your can could with at by from it its this that \
    these those get there here some any about into as if so but not no will would should has have \
    had he she they them his her their we us our tell please find need want know ";

/// A text's search words, in order and with repeats.
pub(crate) fn tokenize(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    for c in text.chars().chain([' ']) {
        if c.is_alphanumeric() {
            cur.extend(c.to_lowercase());
        } else if (c == '\'' || c == '\u{2019}') && !cur.is_empty() {
            // "Asheron's" is one word.
        } else if !cur.is_empty() {
            let w = stem(&std::mem::take(&mut cur));
            let short = w.chars().count() < 2 && !w.starts_with(|c: char| c.is_ascii_digit());
            if !short && !STOP.contains(&format!(" {w} ")) {
                words.push(w);
            }
        }
    }
    words
}

/// "keys" and "key" are one word, and "bodies" and "body"; "glass" stays.
pub(crate) fn stem(w: &str) -> String {
    if w.len() > 4 {
        if let Some(base) = w.strip_suffix("ies") {
            return format!("{base}y");
        }
    }
    if w.len() > 3 && !w.ends_with("ss") && !w.ends_with("us") {
        return w.strip_suffix('s').unwrap_or(w).into();
    }
    w.into()
}

/// The notes, indexed.
#[derive(Debug, Default)]
pub struct Index {
    notes: Vec<Note>,
    counts: Vec<HashMap<String, f64>>,
    lengths: Vec<f64>,
    /// How many notes hold each word.
    holding: HashMap<String, usize>,
    average: f64,
}

impl Index {
    pub fn new(notes: Vec<Note>) -> Self {
        let mut out = Self {
            average: 1.0,
            ..Self::default()
        };
        for note in &notes {
            let mut counts: HashMap<String, f64> = HashMap::new();
            let mut length = 0.0;
            for (text, weight) in [(&note.title, TITLE_WEIGHT), (&note.text, 1.0)] {
                for w in tokenize(text) {
                    *counts.entry(w).or_default() += weight;
                    length += weight;
                }
            }
            for w in counts.keys() {
                *out.holding.entry(w.clone()).or_default() += 1;
            }
            out.counts.push(counts);
            out.lengths.push(length);
        }
        if !notes.is_empty() {
            out.average = (out.lengths.iter().sum::<f64>() / notes.len() as f64).max(1.0);
        }
        out.notes = notes;
        out
    }

    pub fn len(&self) -> usize {
        self.notes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.notes.is_empty()
    }

    /// How rare a word is across the notes.
    #[allow(clippy::disallowed_methods)] // A ranking on one machine: no other host sees it.
    fn rarity(&self, word: &str) -> f64 {
        let holding = self.holding.get(word).copied().unwrap_or(0) as f64;
        let all = self.notes.len() as f64;
        (1.0 + (all - holding + 0.5) / (holding + 0.5)).ln()
    }

    /// The best notes for a question, best first, with ties by name.
    pub fn search(&self, question: &str) -> Vec<Hit> {
        let mut terms: Vec<String> = Vec::new();
        for w in tokenize(question) {
            if !terms.contains(&w) {
                terms.push(w);
            }
        }
        let rarity: Vec<f64> = terms.iter().map(|t| self.rarity(t)).collect();
        let mut scored: Vec<(usize, f64)> = Vec::new();
        for (at, counts) in self.counts.iter().enumerate() {
            let norm = K1 * (1.0 - B + B * self.lengths[at] / self.average);
            let score: f64 = terms
                .iter()
                .zip(&rarity)
                .filter_map(|(t, r)| counts.get(t).map(|f| r * f * (K1 + 1.0) / (f + norm)))
                .sum();
            if score > 0.0 {
                scored.push((at, score));
            }
        }
        let name = |at: usize| self.notes[at].title.to_lowercase();
        scored.sort_by(|a, b| {
            b.1.total_cmp(&a.1)
                .then_with(|| name(a.0).cmp(&name(b.0)))
                .then(a.0.cmp(&b.0))
        });
        let mut from_one: HashMap<String, usize> = HashMap::new();
        scored
            .into_iter()
            .filter(|(at, _)| {
                let n = from_one.entry(name(*at)).or_default();
                *n += 1;
                *n <= PER_TITLE
            })
            .take(TOP)
            .map(|(at, score)| Hit {
                snippet: snippet(&self.notes[at].text, &terms),
                note: self.notes[at].clone(),
                score,
            })
            .collect()
    }
}

/// The sentence with the most of the question's words; the first of those that tie.
fn snippet(text: &str, terms: &[String]) -> String {
    let mut best: Option<(usize, &str)> = None;
    for part in sentences(text) {
        let words: HashSet<String> = tokenize(part).into_iter().collect();
        let n = terms.iter().filter(|t| words.contains(*t)).count();
        if best.is_none_or(|(most, _)| n > most) {
            best = Some((n, part));
        }
    }
    cut(best.map_or("", |(_, part)| part), SNIPPET_MAX)
}

/// At most `max` characters, with "..." where it was cut.
pub(crate) fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.into();
    }
    let short: String = text.chars().take(max - 3).collect();
    format!("{}...", short.trim_end())
}

fn sentences(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut from = 0;
    for (i, c) in b.iter().enumerate() {
        let next = b.get(i + 1);
        let stop = b".!?;".contains(c) && next.is_none_or(|n| *n == b' ');
        let dash = *c == b'-' && i > 0 && b[i - 1] == b' ' && next == Some(&b' ');
        if stop || dash || *c == b'\n' {
            out.push(text[from..i + usize::from(stop)].trim());
            from = i + 1;
        }
    }
    out.push(text[from..].trim());
    out.retain(|s| !s.is_empty());
    out
}

/// Sentences, one a line.
#[derive(Default)]
struct Lines(String);

impl Lines {
    fn say(&mut self, text: &str) {
        let text = text.trim();
        if !text.is_empty() {
            if !self.0.is_empty() {
                self.0.push('\n');
            }
            self.0 += text;
        }
    }

    fn label(&mut self, label: &str, value: &str) {
        let value = value.trim();
        if !value.is_empty() {
            self.say(&format!("{label}: {value}."));
        }
    }
}

/// The notes of the quest list and the guide.
pub fn corpus(catalog: &Catalog, guide: &Guide) -> Vec<Note> {
    let mut notes = quest_list(catalog);
    for q in &guide.quests {
        let mut summary = Lines::default();
        summary.say(&q.overview);
        for (label, value) in [
            ("Level", q.level.as_str()),
            ("Recommended level", &q.recommended_level),
            ("Type", &q.kind),
            ("Starts with", &q.starts_with),
            ("Starts at", &q.starts_at),
            ("Repeat", &q.repeat),
            ("Time to complete", &q.time),
            ("Society rank", guide.society_rank(q)),
            ("Kill task", &q.kill_task),
            ("Categories", &q.categories.join(", ")),
        ] {
            summary.label(label, value);
        }
        let mut walk = Lines::default();
        for s in &q.steps {
            walk.say(&s.text);
            for n in &s.notes {
                walk.say(n);
            }
            walk.label("At", &s.coords.join(", "));
            walk.label("Items", &s.items.join(", "));
            walk.label("Stamps", &s.stamps.join(", "));
        }
        let mut rewards = Lines::default();
        rewards.label("Rewards", &q.rewards.join(", "));
        rewards.label("Loot", &q.loot.join(", "));
        for (section, text) in [
            ("Summary", summary),
            ("Walkthrough", walk),
            ("Rewards", rewards),
        ] {
            if !text.0.is_empty() {
                notes.push(Note {
                    title: q.title.clone(),
                    section: format!("Guide: {section}"),
                    text: text.0,
                    opens: Opens::Guide(q.title.clone()),
                });
            }
        }
    }
    for c in &guide.contracts {
        let mut text = Lines::default();
        text.say(&c.description);
        text.label("Level", &c.level);
        text.label("Comes from", &c.source);
        text.label("For", &c.quests.join(", "));
        if !text.0.is_empty() {
            notes.push(Note {
                title: c.name.clone(),
                section: "Guide: Contract".into(),
                text: text.0,
                opens: Opens::Contract(c.title.clone()),
            });
        }
    }
    notes
}

/// One note for each quest name, its rows' texts together; it opens the first row.
fn quest_list(catalog: &Catalog) -> Vec<Note> {
    let mut notes: Vec<Note> = Vec::new();
    let mut by_name: HashMap<(String, String), (usize, HashSet<String>)> = HashMap::new();
    for q in catalog.quests() {
        if q.is_new || q.name.is_empty() {
            continue;
        }
        let key = (q.server.clone(), q.name.to_lowercase());
        let (at, seen) = by_name.entry(key).or_insert_with(|| {
            notes.push(Note {
                title: q.name.clone(),
                section: if q.server.is_empty() {
                    "Quest list".into()
                } else {
                    format!("Quest list ({})", q.server)
                },
                text: String::new(),
                opens: Opens::Quest(q.flag.clone()),
            });
            (notes.len() - 1, HashSet::new())
        });
        let details = q.details();
        if seen.insert(details.to_lowercase()) {
            let mut text = Lines(std::mem::take(&mut notes[*at].text));
            text.say(&details);
            notes[*at].text = text.0;
        }
    }
    notes
}
