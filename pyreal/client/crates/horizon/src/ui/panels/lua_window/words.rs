//! Lua as the Lua window's editor reads it: a line's pieces in One Dark's colours, and what can be
//! typed at the caret.

use std::collections::HashMap;
use std::sync::OnceLock;

use pyreal_rynthai_panel::code::{one_dark, Span};

/// What RynthLua's scripts can name, a line each: the name with its owner, a tab, what it is.
/// Written by `tools/lua-names/names.py` from RynthLua's editor definitions (MIT).
const NAMES: &str = include_str!("names.tsv");

/// [`NAMES`] by owner; those with none are under the empty name.
fn names() -> &'static HashMap<&'static str, Vec<Offer>> {
    static READ: OnceLock<HashMap<&str, Vec<Offer>>> = OnceLock::new();
    READ.get_or_init(|| {
        let mut out: HashMap<&str, Vec<Offer>> = HashMap::new();
        for (name, kind) in NAMES.lines().filter_map(|l| l.split_once('\t')) {
            let (table, word) = name.rsplit_once('.').unwrap_or(("", name));
            out.entry(table).or_default().push(Offer { word, kind });
        }
        out
    })
}

const KEYWORDS: [&str; 19] = [
    "and", "break", "do", "else", "elseif", "end", "for", "function", "goto", "if", "in", "local",
    "not", "or", "repeat", "return", "then", "until", "while",
];
const VALUES: [&str; 3] = ["true", "false", "nil"];

/// What a line starts inside of: a long comment or string of this many `=`, or neither.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Inside {
    #[default]
    Code,
    Comment(usize),
    Text(usize),
}

/// The `=` of a long bracket opening at `s`: `[[` is 0, `[=[` 1.
fn long_open(s: &str) -> Option<usize> {
    let rest = s.strip_prefix('[')?;
    let level = rest.bytes().take_while(|b| *b == b'=').count();
    rest[level..].starts_with('[').then_some(level)
}

/// How many bytes of `s` a long bracket of `level` takes, its close with it, and whether it closes.
fn long_len(s: &str, level: usize) -> (usize, bool) {
    let close = format!("]{}]", "=".repeat(level));
    s.find(&close)
        .map_or((s.len(), false), |at| (at + close.len(), true))
}

fn is_word(c: char) -> bool {
    c == '_' || c.is_ascii_alphanumeric()
}

/// `line`'s coloured pieces, begun inside `from`, and what the next line begins inside.
pub(super) fn spans(line: &str, from: Inside) -> (Vec<Span>, Inside) {
    let mut out = Vec::new();
    let mut at = 0;
    match from {
        Inside::Code => {}
        Inside::Comment(level) | Inside::Text(level) => {
            let (n, closed) = long_len(line, level);
            let colour = if matches!(from, Inside::Comment(_)) {
                one_dark::COMMENT
            } else {
                one_dark::GREEN
            };
            out.push((0, n, colour));
            if !closed {
                return (out, from);
            }
            at = n;
        }
    }
    while let Some(c) = line[at..].chars().next() {
        let rest = &line[at..];
        if let Some(after) = rest.strip_prefix("--") {
            if let Some(level) = long_open(after) {
                let (n, closed) = long_len(after, level);
                out.push((at, at + 2 + n, one_dark::COMMENT));
                if !closed {
                    return (out, Inside::Comment(level));
                }
                at += 2 + n;
                continue;
            }
            out.push((at, line.len(), one_dark::COMMENT));
            break;
        }
        if let Some(level) = long_open(rest) {
            let (n, closed) = long_len(rest, level);
            out.push((at, at + n, one_dark::GREEN));
            if !closed {
                return (out, Inside::Text(level));
            }
            at += n;
            continue;
        }
        if c == '"' || c == '\'' {
            let mut end = rest.len();
            let mut escaped = false;
            for (i, ch) in rest.char_indices().skip(1) {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == c {
                    end = i + 1;
                    break;
                }
            }
            out.push((at, at + end, one_dark::GREEN));
            at += end;
            continue;
        }
        if c.is_ascii_digit() {
            let mut n = 0;
            let mut last = ' ';
            for ch in rest.chars() {
                let sign = matches!(ch, '+' | '-') && matches!(last, 'e' | 'E');
                // `1..2` is a number, the two dots and a number.
                let dot = ch == '.' && !rest[n..].starts_with("..");
                if !(is_word(ch) || dot || sign && !rest.starts_with("0x")) {
                    break;
                }
                last = ch;
                n += ch.len_utf8();
            }
            out.push((at, at + n, one_dark::ORANGE));
            at += n;
            continue;
        }
        if is_word(c) {
            let n = rest.find(|ch| !is_word(ch)).unwrap_or(rest.len());
            let word = &rest[..n];
            let next = rest[n..].trim_start().chars().next();
            let member = line[..at].ends_with(['.', ':']) && !line[..at].ends_with("..");
            let colour = if member {
                matches!(next, Some('(' | '"' | '\'' | '{')).then_some(one_dark::BLUE)
            } else if KEYWORDS.contains(&word) {
                Some(one_dark::PURPLE)
            } else if VALUES.contains(&word) {
                Some(one_dark::ORANGE)
            } else if matches!(next, Some('(')) {
                Some(one_dark::BLUE)
            } else if owner(word) {
                Some(one_dark::YELLOW)
            } else {
                None
            };
            if let Some(colour) = colour {
                out.push((at, at + n, colour));
            }
            at += n;
            continue;
        }
        if "+-*/%^#=~<>.".contains(c) {
            out.push((at, at + 1, one_dark::CYAN));
        }
        at += c.len_utf8();
    }
    (out, Inside::Code)
}

/// What each line of `text` begins inside.
pub(super) fn begins(text: &str) -> Vec<Inside> {
    let mut now = Inside::Code;
    text.split('\n')
        .map(|line| {
            let at = now;
            now = spans(line, now).1;
            at
        })
        .collect()
}

/// Whether `word` is one of the script's own tables.
fn owner(word: &str) -> bool {
    !word.is_empty() && names().contains_key(word)
}

/// One thing that can be typed: the word, and what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Offer {
    pub word: &'static str,
    pub kind: &'static str,
}

/// The start of the word being typed at the end of `prefix`.
pub(super) fn word_start(prefix: &str) -> usize {
    prefix.rfind(|c| !is_word(c)).map_or(0, |i| {
        i + prefix[i..].chars().next().map_or(1, char::len_utf8)
    })
}

/// What can follow `prefix`, a line up to the caret: the members of the table named before the
/// dot, or the names a script begins with.
pub(super) fn offers(prefix: &str) -> Vec<Offer> {
    let start = word_start(prefix);
    let before = &prefix[..start];
    let typed = prefix[start..].to_lowercase();
    let path: String = before
        .strip_suffix(['.', ':'])
        .map(|p| {
            let from = p
                .rfind(|c| !is_word(c) && c != '.')
                .map_or(0, |i| i + p[i..].chars().next().map_or(1, char::len_utf8));
            p[from..].to_owned()
        })
        .unwrap_or_default();
    let of_table = before.ends_with(['.', ':']);
    if (of_table && path.is_empty()) || in_text(before) {
        return Vec::new();
    }
    let mut out = names().get(path.as_str()).cloned().unwrap_or_default();
    if !of_table {
        out.extend(KEYWORDS.iter().chain(&VALUES).map(|word| Offer {
            word,
            kind: "keyword",
        }));
    }
    out.retain(|o| o.word.to_lowercase().starts_with(&typed) && o.word != &prefix[start..]);
    out
}

/// Whether `prefix` ends inside a string or a comment.
fn in_text(prefix: &str) -> bool {
    let (pieces, after) = spans(prefix, Inside::Code);
    after != Inside::Code
        || pieces.last().is_some_and(|(from, to, colour)| {
            let piece = &prefix[*from..*to];
            let open = piece.len() < 2 || !piece.ends_with(&piece[..1]);
            *to == prefix.len()
                && (*colour == one_dark::COMMENT || (*colour == one_dark::GREEN && open))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colours(line: &str) -> Vec<(&str, u32)> {
        spans(line, Inside::Code)
            .0
            .into_iter()
            .map(|(a, b, c)| (&line[a..b], c))
            .collect()
    }

    #[test]
    fn a_line_is_coloured_by_what_it_says() {
        assert_eq!(
            colours("local x = game.Character -- who"),
            [
                ("local", one_dark::PURPLE),
                ("=", one_dark::CYAN),
                ("game", one_dark::YELLOW),
                (".", one_dark::CYAN),
                ("-- who", one_dark::COMMENT),
            ]
        );
        assert_eq!(
            colours(r#"print("a\"b", 0x1F, 1e-3)"#),
            [
                ("print", one_dark::BLUE),
                (r#""a\"b""#, one_dark::GREEN),
                ("0x1F", one_dark::ORANGE),
                ("1e-3", one_dark::ORANGE),
            ]
        );
        // Not ended yet, and letters of more than one byte.
        assert_eq!(colours("\"né"), [("\"né", one_dark::GREEN)]);
        assert_eq!(
            colours("é = nil"),
            [("=", one_dark::CYAN), ("nil", one_dark::ORANGE)]
        );
        assert_eq!(colours("1..2").len(), 4);
    }

    #[test]
    fn long_comments_and_strings_run_over_lines() {
        let text = "--[[ one\ntwo ]] x()\ny = [=[ a\n]] b\n]=] z";
        assert_eq!(
            begins(text),
            [
                Inside::Code,
                Inside::Comment(0),
                Inside::Code,
                Inside::Text(1),
                Inside::Text(1)
            ]
        );
    }

    #[test]
    fn what_is_offered_follows_the_dot() {
        let words = |p: &str| -> Vec<&str> { offers(p).iter().map(|o| o.word).collect() };
        assert!(words("game.Char").contains(&"Character"));
        assert!(words("  local w = pri").contains(&"print"));
        assert!(!words("game.").contains(&"print"));
        assert!(words("whatever().").is_empty());
        assert!(words("-- game.").is_empty());
        assert!(words("\"game.").is_empty());
        assert!(!words("f(\"a\", pr").is_empty());
    }
}
