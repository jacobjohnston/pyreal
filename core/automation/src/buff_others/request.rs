//! What a player's tell asks of Buff Others, by keyword: a profile's name, help, list, cancel or
//! where they are in the line. Anything else is not understood; the bot never says a player's
//! words back.

/// What a tell asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// A profile's buffs, by the profile's name as the bot keeps it.
    Profile(String),
    Help,
    /// Each profile and its spells.
    List,
    /// Leave the line, or stop the buffs under way.
    Cancel,
    /// Their place in the line.
    Place,
    /// Words the bot does not understand.
    Unknown,
}

/// The longest tell read for a keyword: a longer one is not a keyword request.
pub const LONGEST: usize = 80;

/// Words that change nothing in a request ("mage pls", "buffs please thanks").
const POLITE: &[&str] = &[
    "pls", "plz", "please", "thanks", "thank", "you", "ty", "thx", "hi", "hello", "hey", "yo",
    "me", "for", "some", "the", "my", "a", "can", "i", "get", "have", "may", "could", "would",
    "id", "like", "want", "need", "buff", "buffs", "kthx", "sir", "madam", "friend", "again",
];

const HELP: &[&str] = &["help", "?", "commands", "info", "how"];
const LIST: &[&str] = &["list", "profiles", "spells", "menu"];
const CANCEL: &[&str] = &["cancel", "stop", "leave", "nevermind", "nvm", "quit"];
const PLACE: &[&str] = &[
    "place", "line", "queue", "status", "position", "where", "wait",
];

/// The words of a tell: lower case, split at anything but letters, digits, an apostrophe and a
/// question mark, which stands alone.
fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut w = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() || ch == '\'' {
            w.extend(ch.to_lowercase());
        } else {
            if !w.is_empty() {
                out.push(std::mem::take(&mut w));
            }
            if ch == '?' {
                out.push("?".to_owned());
            }
        }
    }
    if !w.is_empty() {
        out.push(w);
    }
    out
}

/// What `text` asks, with `profiles` the profiles' names.
///
/// A request is one keyword with only polite words around it: "mage", "Mage pls", "buffs
/// please!". A profile named like a polite word ("buffs") still counts when it is the only word.
#[must_use]
pub fn read(text: &str, profiles: &[String]) -> Asked {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > LONGEST || text.chars().any(char::is_control) {
        return Asked::Unknown;
    }
    let all = words(text);
    let profile_of = |w: &str| {
        profiles
            .iter()
            .find(|p| p.eq_ignore_ascii_case(w))
            .map(|p| p.to_lowercase())
    };
    // A single word, whatever it is.
    if let [only] = all.as_slice() {
        if let Some(p) = profile_of(only) {
            return Asked::Profile(p);
        }
    }
    let key: Vec<&String> = all
        .iter()
        .filter(|w| !POLITE.contains(&w.as_str()) && *w != "?")
        .collect();
    match key.as_slice() {
        [] => {
            // Only polite words: a profile among them, else a question mark asks for help.
            if let Some(p) = all.iter().find_map(|w| profile_of(w)) {
                return Asked::Profile(p);
            }
            if all.iter().any(|w| w == "?" || HELP.contains(&w.as_str())) {
                return Asked::Help;
            }
            Asked::Unknown
        }
        [one] => {
            let one = one.as_str();
            if let Some(p) = profile_of(one) {
                Asked::Profile(p)
            } else if HELP.contains(&one) {
                Asked::Help
            } else if LIST.contains(&one) {
                Asked::List
            } else if CANCEL.contains(&one) {
                Asked::Cancel
            } else if PLACE.contains(&one) {
                Asked::Place
            } else {
                Asked::Unknown
            }
        }
        _ => Asked::Unknown,
    }
}

/// Whether `name` can be told: a character's name of letters, spaces, apostrophes and hyphens
/// (an admin's leading `+` too), as the game allows them, so a tell line can't carry anything
/// else.
#[must_use]
pub fn tellable(name: &str) -> bool {
    let n = name.strip_prefix('+').unwrap_or(name);
    !n.is_empty()
        && n.chars().count() <= 32
        && n.chars().next().is_some_and(char::is_alphabetic)
        && n.chars()
            .all(|c| c.is_alphabetic() || c == ' ' || c == '\'' || c == '-')
        && !n.contains("  ")
}

/// A number as a place in line: "1st", "2nd", "3rd", "4th", "11th".
#[must_use]
pub fn ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}
