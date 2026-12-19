//! The Meta window's rules and words, with no drawing. Each module is one of RynthCore's MetaFace
//! helper files in Rust, kept 1:1 with it. They hold the rule as the panel sees it, the names of
//! the conditions and actions, how a rule reads in the list, the editor's rules, the state clock,
//! the position text, the Classic look's rule draft, and the Source view's colours and completion.
//!
//! Times come in as seconds where RynthCore read a clock, so each piece can be tested on its own.

// The panel that uses these is written alongside them.
#![allow(dead_code)]

pub(crate) mod clock;
pub(crate) mod draft;
pub(crate) mod dto;
pub(crate) mod editing;
pub(crate) mod location;
pub(crate) mod row_text;
pub(crate) mod source;
pub(crate) mod vocab;

/// A character as .NET's ordinal case-insensitive comparison sees it. A character whose upper case
/// is one character becomes that, and any other stays as it is.
fn fold(c: char) -> char {
    let mut up = c.to_uppercase();
    match (up.next(), up.next()) {
        (Some(u), None) => u,
        _ => c,
    }
}

/// Whether two strings are the same, ignoring case, as `StringComparison.OrdinalIgnoreCase` has it.
fn same_ignoring_case(a: &str, b: &str) -> bool {
    a.chars().map(fold).eq(b.chars().map(fold))
}

/// What follows `prefix` at the start of `text` when `text` starts with it, ignoring case.
fn after_ignoring_case<'t>(text: &'t str, prefix: &str) -> Option<&'t str> {
    let mut rest = text.char_indices();
    for p in prefix.chars() {
        let (_, c) = rest.next()?;
        if fold(c) != fold(p) {
            return None;
        }
    }
    Some(rest.next().map_or("", |(at, _)| &text[at..]))
}

/// What comes before `suffix` at the end of `text` when `text` ends with it, ignoring case.
fn before_ignoring_case<'t>(text: &'t str, suffix: &str) -> Option<&'t str> {
    let mut rest = text.char_indices().rev();
    let mut cut = text.len();
    for s in suffix.chars().rev() {
        let (at, c) = rest.next()?;
        if fold(c) != fold(s) {
            return None;
        }
        cut = at;
    }
    Some(&text[..cut])
}

/// The string in upper case as .NET's `ToUpperInvariant` writes it, one character for one.
fn upper_invariant(s: &str) -> String {
    s.chars().map(fold).collect()
}

/// How long a string is in .NET's count, which is UTF-16 code units.
fn net_len(s: &str) -> usize {
    s.encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_is_ignored_as_dotnet_ignores_it() {
        assert!(same_ignoring_case("Combat", "COMBAT"));
        assert!(!same_ignoring_case("Combat", "Combats"));
        assert_eq!(after_ignoring_case("if: Always", "IF:"), Some(" Always"));
        assert_eq!(after_ignoring_case("IF:", "IF:"), Some(""));
        assert_eq!(after_ignoring_case("I", "IF:"), None);
        assert_eq!(
            before_ignoring_case("Route;LOADED", ";loaded"),
            Some("Route")
        );
        assert_eq!(before_ignoring_case("aded", ";loaded"), None);
        assert_eq!(upper_invariant("a9b4ß"), "A9B4ß");
        assert_eq!(net_len("ab😀"), 4);
    }
}
