//! What goes in and out of Claude as text: a player's line made one short line of data, and an
//! answer made safe to tell (no command, no link, no control or format character), split into
//! chat lines at sentence ends, then clause marks, then spaces, never inside a word.

/// The longest line of a player's sent, in characters.
pub const LONGEST_HEARD: usize = 300;
/// The longest chat line of an answer, in characters.
pub const LINE_WIDTH: usize = 200;

/// Characters that change how text shows without being seen: zero-width marks and joiners,
/// direction overrides and isolates, the byte order mark and the soft hyphen.
fn invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{115F}'
            | '\u{1160}'
            | '\u{17B4}'
            | '\u{17B5}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{E0000}'..='\u{E007F}'
    )
}

/// `text` with control characters as spaces and invisible ones gone.
fn visible(text: &str) -> String {
    text.chars()
        .filter(|c| !invisible(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// A player's words as sent: one line, nothing invisible, spaces run together, at most
/// [`LONGEST_HEARD`] characters.
#[must_use]
pub fn heard(text: &str) -> String {
    let line = visible(text);
    let words: Vec<&str> = line.split_whitespace().collect();
    words.join(" ").chars().take(LONGEST_HEARD).collect()
}

/// Whether a word reads as a link.
fn link(word: &str) -> bool {
    let w = word.to_lowercase();
    w.contains("://") || w.contains("www.") || w.contains("http:") || w.contains("https:")
}

/// Marks that start a command in chat, in their plain and wide forms.
fn command_mark(c: char) -> bool {
    matches!(
        c,
        '@' | '/' | '\\' | '!' | '\u{FF20}' | '\u{FF0F}' | '\u{FF3C}' | '\u{FF01}'
    )
}

/// An answer's words as safe to tell: one line, nothing invisible, no word that reads as a link
/// (unless `links`), and no leading command mark or space.
#[must_use]
pub fn reply(text: &str, links: bool) -> String {
    let line = visible(text);
    let words: Vec<&str> = line
        .split_whitespace()
        .filter(|w| links || !link(w))
        .collect();
    words
        .join(" ")
        .trim_start_matches(|c: char| command_mark(c) || c.is_whitespace())
        .trim_end()
        .to_owned()
}

/// Whether `text` holds one of `banned` as a whole word, letters compared without case.
#[must_use]
pub fn banned(text: &str, banned: &[String]) -> bool {
    let plain: String = text
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let words: Vec<&str> = plain.split_whitespace().collect();
    let squeezed: String = words.concat();
    banned.iter().any(|b| {
        let b = b.trim().to_lowercase();
        if b.is_empty() {
            return false;
        }
        // A banned word spelled out a letter at a time ("s c a m") is still found.
        words.contains(&b.as_str()) || (b.chars().count() > 3 && squeezed.contains(&b))
    })
}

/// `text` in lines of at most `width` characters: whole sentences where they fit, else broken at
/// a clause mark, else at a space, never inside a word; at most `most` lines, the rest dropped. A
/// single word longer than a line is dropped.
#[must_use]
pub fn split(text: &str, width: usize, most: usize) -> Vec<String> {
    let len = |s: &str| s.chars().count();
    let chars: Vec<char> = text.chars().collect();
    let mut sentences: Vec<String> = Vec::new();
    let mut cur = String::new();
    for (i, c) in chars.iter().enumerate() {
        cur.push(*c);
        let end =
            matches!(c, '.' | '!' | '?') && chars.get(i + 1).is_none_or(|n| n.is_whitespace());
        if end {
            sentences.push(cur.trim().to_owned());
            cur.clear();
        }
    }
    if !cur.trim().is_empty() {
        sentences.push(cur.trim().to_owned());
    }
    // A sentence too long for a line, in pieces: at clause marks, then at spaces.
    let mut pieces: Vec<String> = Vec::new();
    for s in sentences {
        if len(&s) <= width {
            pieces.push(s);
            continue;
        }
        let mut rest: String = s;
        while len(&rest) > width {
            let head: String = rest.chars().take(width).collect();
            let head_chars = len(&head);
            let at_clause = head
                .char_indices()
                .filter(|(_, c)| matches!(c, ',' | ';' | ':'))
                .map(|(i, c)| i + c.len_utf8())
                .rfind(|i| len(&head[..*i]) > head_chars / 3);
            let at_space = head.rfind(' ').filter(|i| *i > 0);
            let cut = match at_clause.or(at_space) {
                Some(c) => c,
                None => {
                    // One word longer than a line: dropped, never cut.
                    let skip = rest.find(' ').unwrap_or(rest.len());
                    rest = rest[skip..].trim_start().to_owned();
                    continue;
                }
            };
            pieces.push(rest[..cut].trim().to_owned());
            rest = rest[cut..].trim_start().to_owned();
        }
        if !rest.is_empty() {
            pieces.push(rest);
        }
    }
    let mut lines: Vec<String> = Vec::new();
    for p in pieces.into_iter().filter(|p| !p.is_empty()) {
        match lines.last_mut() {
            Some(l) if len(l) + 1 + len(&p) <= width => {
                l.push(' ');
                l.push_str(&p);
            }
            _ => lines.push(p),
        }
    }
    lines.truncate(most);
    lines
}

/// An answer as the lines told: cleaned, nothing when empty or banned, split into at most `most`
/// lines each cleaned again (a line the split starts with a command mark loses it).
#[must_use]
pub fn tell_lines(text: &str, most: usize, links: bool, words: &[String]) -> Vec<String> {
    let text = reply(text, links);
    if text.is_empty() || banned(&text, words) {
        return Vec::new();
    }
    split(&text, LINE_WIDTH, most)
        .into_iter()
        .map(|l| reply(&l, links))
        .filter(|l| !l.is_empty())
        .collect()
}
