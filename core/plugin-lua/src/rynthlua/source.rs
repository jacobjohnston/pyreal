//! What a script's source has that Luau's grammar lacks, written the way Luau has it: `goto` to
//! the end of a loop's body (`goto continue`), MoonSharp's short functions (`|x| x + 1`),
//! statements of a `;` alone, and more locals than Luau takes.

use std::borrow::Cow;
use std::collections::HashSet;

mod locals;

/// The longest source read, in bytes.
pub const MAX_SOURCE: usize = 1024 * 1024;

/// How many tokens may be looked at for the ends of short functions, over the whole source.
const MAX_LOOK: usize = 20_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Name,
    Number,
    Text,
    Op,
}

#[derive(Debug, Clone, Copy)]
struct Token<'a> {
    kind: Kind,
    text: &'a str,
    at: usize,
}

impl Token<'_> {
    fn end(&self) -> usize {
        self.at + self.text.len()
    }
}

/// A block being read: whether it is a loop's body, and its place among the blocks opened.
#[derive(Debug, Clone, Copy)]
struct Block {
    id: usize,
    looped: bool,
    /// The innermost loop of the same function, itself among them.
    within: Option<usize>,
}

/// `source` as Luau reads it, its lines unmoved. An error is the line and why.
///
/// # Errors
/// A `goto` that does more than skip to the end of its loop, an `_ENV` of the script's own, or a
/// source too long to read.
pub fn translate(source: &str) -> Result<Cow<'_, str>, (usize, String)> {
    grammar(source).map(locals::moved)
}

fn grammar(source: &str) -> Result<Cow<'_, str>, (usize, String)> {
    if source.len() > MAX_SOURCE {
        return Err((1, "the file is longer than 1 MB".to_owned()));
    }
    if !["goto", "|", ";", "_ENV"]
        .iter()
        .any(|t| source.contains(t))
    {
        return Ok(Cow::Borrowed(source));
    }
    let tokens = tokens(source);
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    gotos(source, &tokens, &mut edits)?;
    empty_statements(&tokens, &mut edits);
    environment(source, &tokens)?;
    let mut look = MAX_LOOK;
    for (i, t) in tokens.iter().enumerate() {
        lambda(&tokens, i, &mut look, &mut edits);
        if look == 0 {
            return Err((
                line_of(source, t.at),
                "too many short functions inside each other".to_owned(),
            ));
        }
    }
    if edits.is_empty() {
        return Ok(Cow::Borrowed(source));
    }
    // Text put in at one place goes in the order it was found, a nested function's end first.
    edits.sort_by_key(|e| e.0);
    let mut out = String::with_capacity(source.len() + edits.len() * 16);
    let mut from = 0;
    for (start, end, text) in edits {
        out.push_str(&source[from..start.max(from)]);
        out.push_str(&text);
        from = end.max(from);
    }
    out.push_str(&source[from..]);
    Ok(Cow::Owned(out))
}

fn line_of(source: &str, at: usize) -> usize {
    source.as_bytes()[..at]
        .iter()
        .filter(|b| **b == b'\n')
        .count()
        + 1
}

/// `goto name` to a label that ends the loop's body it is in, as `continue`; the label goes.
fn gotos(
    source: &str,
    tokens: &[Token<'_>],
    edits: &mut Vec<(usize, usize, String)>,
) -> Result<(), (usize, String)> {
    let mut open: Vec<Block> = Vec::new();
    let mut next = 0;
    let mut wants_do = false;
    // Each jump with the loop it is in; each label with the loop whose body it ends.
    let mut jumps: Vec<(usize, &str, Option<usize>)> = Vec::new();
    let mut labels: HashSet<(&str, usize)> = HashSet::new();
    let mut i = 0;
    while let Some(t) = tokens.get(i) {
        let mut push = |looped: bool, function: bool| {
            next += 1;
            let outer = open
                .last()
                .filter(|_| !function)
                .and_then(|b: &Block| b.within);
            open.push(Block {
                id: next,
                looped,
                within: if looped { Some(next) } else { outer },
            });
        };
        let member = i > 0 && matches!(tokens[i - 1].text, "." | ":");
        match (t.kind, t.text) {
            (Kind::Name, _) if member => {}
            (Kind::Name, "function") => push(false, true),
            (Kind::Name, "if") => push(false, false),
            (Kind::Name, "for" | "while") => wants_do = true,
            (Kind::Name, "do") => push(std::mem::take(&mut wants_do), false),
            (Kind::Name, "repeat") => push(true, false),
            (Kind::Name, "end" | "until") => {
                open.pop();
            }
            (Kind::Name, "goto")
                if tokens.get(i + 1).is_some_and(|n| {
                    n.kind == Kind::Name
                        && !matches!(n.text, "end" | "until" | "else" | "elseif" | "return")
                }) =>
            {
                let within = open.last().and_then(|b| b.within);
                jumps.push((i, tokens[i + 1].text, within));
                i += 1;
            }
            (Kind::Op, "::")
                if tokens.get(i + 2).is_some_and(|c| c.text == "::")
                    && tokens[i + 1].kind == Kind::Name =>
            {
                let mut after = i + 3;
                while tokens.get(after).is_some_and(|t| t.text == ";") {
                    after += 1;
                }
                let ends = tokens
                    .get(after)
                    .is_some_and(|n| matches!(n.text, "end" | "until"));
                if let Some(b) = open.last().filter(|b| ends && b.looped) {
                    labels.insert((tokens[i + 1].text, b.id));
                }
                edits.push((t.at, tokens[i + 2].end(), String::new()));
                i += 2;
            }
            _ => {}
        }
        i += 1;
    }
    for (at, name, within) in jumps {
        if !within.is_some_and(|w| labels.contains(&(name, w))) {
            return Err((
                line_of(source, tokens[at].at),
                format!("goto {name}: a goto can only skip to the end of the loop it is in"),
            ));
        }
        edits.push((
            tokens[at].at,
            tokens[at + 1].end(),
            "do continue end".to_owned(),
        ));
    }
    Ok(())
}

/// Each `;` that ends no statement goes: a second one, and one that begins a block.
fn empty_statements(tokens: &[Token<'_>], edits: &mut Vec<(usize, usize, String)>) {
    // The brackets open, each whether it holds a function's parameters.
    let mut open: Vec<bool> = Vec::new();
    let mut header = false;
    let mut begins = true;
    for t in tokens {
        let began = std::mem::take(&mut begins);
        match (t.kind, t.text) {
            (Kind::Op, ";") => {
                begins = true;
                if began {
                    edits.push((t.at, t.end(), " ".to_owned()));
                }
            }
            (Kind::Op, "::") => begins = true,
            (Kind::Op, "(") => open.push(std::mem::take(&mut header)),
            (Kind::Op, "{" | "[") => open.push(false),
            (Kind::Op, ")" | "}" | "]") => begins = open.pop() == Some(true),
            (Kind::Name, "function") => header = true,
            (Kind::Name, "then" | "do" | "else" | "repeat") => begins = true,
            _ => {}
        }
    }
}

/// `_ENV` is the script's globals to read and write; one of the script's own is refused.
fn environment(source: &str, tokens: &[Token<'_>]) -> Result<(), (usize, String)> {
    for (i, t) in tokens.iter().enumerate() {
        let at = |k: usize| tokens.get(k).map(|t| t.text);
        let before = i.checked_sub(1).and_then(at);
        if t.kind == Kind::Name
            && t.text == "_ENV"
            && !matches!(before, Some("." | ":"))
            && (before == Some("local") || at(i + 1) == Some("="))
        {
            return Err((
                line_of(source, t.at),
                "_ENV can't be replaced; it is the script's globals".to_owned(),
            ));
        }
    }
    Ok(())
}

/// The short function that begins at token `i`, if one does, as a function.
fn lambda(
    tokens: &[Token<'_>],
    i: usize,
    look: &mut usize,
    edits: &mut Vec<(usize, usize, String)>,
) -> Option<()> {
    if tokens.get(i)?.text != "|" || (i > 0 && ends_operand(&tokens[i - 1])) {
        return None;
    }
    let close = bar(tokens, i, look)?;
    if !tokens[i + 1..close]
        .iter()
        .all(|t| t.kind == Kind::Name || matches!(t.text, "," | "..."))
    {
        return None;
    }
    let after = expression(tokens, close + 1, look)?;
    edits.push((tokens[i].at, tokens[i].end(), "function(".to_owned()));
    edits.push((
        tokens[close].at,
        tokens[close].end(),
        ") return ".to_owned(),
    ));
    let end = tokens[after - 1].end();
    edits.push((end, end, " end".to_owned()));
    Some(())
}

fn ends_operand(t: &Token<'_>) -> bool {
    match t.kind {
        Kind::Number | Kind::Text => true,
        Kind::Name => !matches!(
            t.text,
            "return"
                | "and"
                | "or"
                | "not"
                | "in"
                | "then"
                | "do"
                | "else"
                | "if"
                | "while"
                | "until"
                | "elseif"
        ),
        Kind::Op => matches!(t.text, ")" | "]" | "}" | "..."),
    }
}

/// One more token looked at, while any may be.
fn step(look: &mut usize) -> Option<()> {
    *look = look.saturating_sub(1);
    (*look > 0).then_some(())
}

/// The `|` after the one at `i`.
fn bar(tokens: &[Token<'_>], i: usize, look: &mut usize) -> Option<usize> {
    for (k, t) in tokens.iter().enumerate().skip(i + 1) {
        step(look)?;
        if t.text == "|" {
            return Some(k);
        }
    }
    None
}

/// The token after the expression that begins at `i`.
fn expression(tokens: &[Token<'_>], mut i: usize, look: &mut usize) -> Option<usize> {
    loop {
        step(look)?;
        // The operand, its signs first.
        while matches!(tokens.get(i)?.text, "-" | "#" | "not") {
            step(look)?;
            i += 1;
        }
        let t = tokens.get(i)?;
        i = match t.text {
            "(" | "{" => closed(tokens, i, look)?,
            "function" => {
                let (mut depth, mut k) = (0, i);
                loop {
                    step(look)?;
                    match tokens.get(k)?.text {
                        "function" | "if" | "do" | "repeat" => depth += 1,
                        "end" | "until" => depth -= 1,
                        _ => {}
                    }
                    k += 1;
                    if depth == 0 {
                        break k;
                    }
                }
            }
            "|" => {
                // Its body is the rest of this expression.
                i = bar(tokens, i, look)? + 1;
                continue;
            }
            _ => i + 1,
        };
        // Its fields, indexes and calls.
        while let Some(t) = tokens.get(i) {
            i = match (t.kind, t.text) {
                (_, "." | ":") => i + 2,
                (_, "(" | "[" | "{") => closed(tokens, i, look)?,
                (Kind::Text, _) => i + 1,
                _ => break,
            };
        }
        match tokens.get(i).map(|t| t.text) {
            Some(
                "+" | "-" | "*" | "/" | "%" | "^" | ".." | "==" | "~=" | "<" | ">" | "<=" | ">="
                | "and" | "or",
            ) => i += 1,
            _ => return Some(i),
        }
    }
}

/// The token after the bracket that closes the one at `i`.
fn closed(tokens: &[Token<'_>], i: usize, look: &mut usize) -> Option<usize> {
    let mut depth = 0;
    for (k, t) in tokens.iter().enumerate().skip(i) {
        step(look)?;
        if t.kind != Kind::Op {
            continue;
        }
        match t.text {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Some(k + 1);
        }
    }
    None
}

fn tokens(source: &str) -> Vec<Token<'_>> {
    let b = source.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let start = i;
        let kind = if c.is_ascii_whitespace() {
            i += 1;
            continue;
        } else if b[i..].starts_with(b"--") {
            i = long(b, i + 2).unwrap_or_else(|| {
                b[i..]
                    .iter()
                    .position(|c| *c == b'\n')
                    .map_or(b.len(), |n| i + n)
            });
            continue;
        } else if c.is_ascii_alphabetic() || c == b'_' || c >= 0x80 {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] >= 0x80) {
                i += 1;
            }
            Kind::Name
        } else if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            while i < b.len()
                && (b[i].is_ascii_alphanumeric()
                    || (b[i] == b'.' && b.get(i + 1) != Some(&b'.'))
                    || (matches!(b[i], b'+' | b'-') && matches!(b[i - 1], b'e' | b'E' | b'p')))
            {
                i += 1;
            }
            Kind::Number
        } else if matches!(c, b'"' | b'\'') {
            i += 1;
            while i < b.len() && b[i] != c && b[i] != b'\n' {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i = (i + 1).min(b.len());
            while !source.is_char_boundary(i) {
                i += 1;
            }
            Kind::Text
        } else if let Some(end) = long(b, i) {
            i = end;
            Kind::Text
        } else {
            let two = ["...", "..", "==", "~=", "<=", ">=", "::"];
            i += two
                .iter()
                .find(|o| b[i..].starts_with(o.as_bytes()))
                .map_or(1, |o| o.len());
            Kind::Op
        };
        out.push(Token {
            kind,
            text: &source[start..i],
            at: start,
        });
    }
    out
}

/// The end of the long string (or comment's body) that begins at `i`, if one does.
fn long(b: &[u8], i: usize) -> Option<usize> {
    if b.get(i) != Some(&b'[') {
        return None;
    }
    let level = b[i + 1..].iter().take_while(|c| **c == b'=').count();
    if b.get(i + 1 + level) != Some(&b'[') {
        return None;
    }
    let mut close = vec![b']'];
    close.extend(std::iter::repeat_n(b'=', level));
    close.push(b']');
    let from = i + 2 + level;
    Some(
        b[from..]
            .windows(close.len())
            .position(|w| w == close)
            .map_or(b.len(), |n| from + n + close.len()),
    )
}
