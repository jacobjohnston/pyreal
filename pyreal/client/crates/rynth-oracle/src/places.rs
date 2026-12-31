//! The coordinates in Oracle's texts, as places to go. The lists write them in many ways:
//! "59.6S 88.0W", "8.8S, 53.1E", "42.6n 62.4e".

use std::sync::LazyLock;

use regex::{Captures, Regex};

static COORDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?P<ns>\d+(?:\.\d+)?)\s*(?P<nsc>[NnSs])[\s,]*(?P<ew>\d+(?:\.\d+)?)\s*(?P<ewc>[EeWw])\b",
    )
    .expect("a fixed pattern")
});
static SMALL_WORDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(at|in|near|to)\s+|\s+(at|in|near|to)$").expect("a fixed pattern")
});

/// One place to go: what the text calls it, and its coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Stop {
    /// Empty when the text has no words for it.
    pub label: String,
    /// "59.6S, 88.0W"; empty for a place known by its name alone.
    pub coords: String,
}

impl Stop {
    /// A named place whose text gives no coordinates.
    pub fn place(name: &str) -> Self {
        Self {
            label: name.trim().into(),
            coords: String::new(),
        }
    }

    /// "Kill Mukkir Progenitor - 86.5N, 57.3E".
    pub fn display(&self) -> String {
        match (self.label.is_empty(), self.coords.is_empty()) {
            (true, _) => self.coords.clone(),
            (_, true) => self.label.clone(),
            _ => format!("{} - {}", self.label, self.coords),
        }
    }

    /// Its coordinates: degrees north and degrees east.
    pub fn position(&self) -> Option<(f32, f32)> {
        position(&self.coords)
    }
}

/// The first coordinates in a text: degrees north and degrees east.
pub fn position(text: &str) -> Option<(f32, f32)> {
    let m = COORDS.captures(text)?;
    let degrees = |n: &str, side: &str, back: char| {
        let v: f32 = m[n].parse().ok()?;
        Some(if m[side].eq_ignore_ascii_case(&back.to_string()) {
            -v
        } else {
            v
        })
    };
    Some((degrees("ns", "nsc", 's')?, degrees("ew", "ewc", 'w')?))
}

fn written(m: &Captures) -> String {
    format!(
        "{}{}, {}{}",
        &m["ns"],
        m["nsc"].to_uppercase(),
        &m["ew"],
        m["ewc"].to_uppercase()
    )
}

/// The coordinates in a text, written "12.3N, 45.6E", in order, each once.
pub(crate) fn coords(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for m in COORDS.captures_iter(text) {
        let c = written(&m);
        if !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

/// The places in a text, in order, each with the words just before it in its step.
pub fn stops(text: &str) -> Vec<Stop> {
    let mut out: Vec<Stop> = Vec::new();
    let mut last_end = 0;
    for m in COORDS.captures_iter(text) {
        let whole = m.get(0).expect("the match itself");
        let coords = written(&m);
        if !out.iter().any(|s| s.coords == coords) {
            out.push(Stop {
                label: label_before(&text[last_end..whole.start()]),
                coords,
            });
        }
        last_end = whole.end();
    }
    out
}

/// The words after the last step break in the text between two places.
fn label_before(text: &str) -> String {
    let from = [" - ", ". ", "; ", "|", "("]
        .iter()
        .filter_map(|sep| text.rfind(sep).map(|i| i + sep.len()))
        .max()
        .unwrap_or(0);
    let trimmed = text[from..].trim_matches([' ', ',', ':', '-', '.', '(', ')']);
    let label = SMALL_WORDS.replace_all(trimmed, "");
    let label = label.trim();
    match label.char_indices().nth(60) {
        Some((at, _)) => label[..at].trim_end().into(),
        None => label.into(),
    }
}
