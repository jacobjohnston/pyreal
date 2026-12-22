//! A buyer's tell as the Trade Shop reads it: who sent it and what they asked, and the item a
//! `!price` or `!buy` names (RynthAi's `TradeShopTellParse`).

/// The longest tell body the shop reads; a longer one is passed over.
pub const MAX_MESSAGE_CHARS: usize = 200;

/// A tell to the character from its chat line, `Name tells you, "words"`, with or without the
/// client's clickable name: who sent it and the words. The name is the first speaker's, so a
/// quoted "X tells you" in the words can't change who sent it; one that is no character's name,
/// or words past [`MAX_MESSAGE_CHARS`], read as nothing.
#[must_use]
pub fn tell(line: &str) -> Option<(String, String)> {
    const SAYS: &str = " tells you";
    let line = line.trim();
    if line.is_empty() || line.chars().count() > 400 {
        return None;
    }
    let (from, rest) = if let Some(rest) = line.strip_prefix("<Tell:IIDString:") {
        let (id, rest) = rest.split_once(':')?;
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let (name, rest) = rest.split_once('>')?;
        let (_, rest) = rest.split_once("<\\Tell>")?;
        (name.trim(), rest.trim_start())
    } else {
        let at = line.find(SAYS)?;
        let name = &line[..at];
        if name.contains(['"', '<', '>']) {
            return None;
        }
        (name.trim(), line[at..].trim_start())
    };
    let rest = rest.strip_prefix(SAYS.trim_start())?;
    let rest = rest.strip_prefix(',').unwrap_or(rest).trim_start();
    let words = rest.strip_prefix('"')?.trim_end().strip_suffix('"')?;
    (safe_name(from) && words.chars().count() <= MAX_MESSAGE_CHARS)
        .then(|| (from.to_owned(), words.to_owned()))
}

/// Whether `name` is a character's name a tell may go to: a letter first, then letters, spaces,
/// apostrophes and hyphens, 32 at most.
#[must_use]
pub fn safe_name(name: &str) -> bool {
    let mut chars = name.chars();
    name.chars().count() <= 32
        && chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphabetic() || matches!(c, ' ' | '\'' | '-'))
}

/// What a selector names: a listing's number (`#N`, `slot:N`, a bare number under 1,000), a
/// price (`value:N`, `py:N`, a bare number of 1,000 or more), or a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selector {
    None,
    Slot(usize),
    Price(u64),
    Name(String),
}

fn number(s: &str) -> Option<u64> {
    s.trim()
        .replace(',', "")
        .parse::<u64>()
        .ok()
        .filter(|n| *n > 0)
}

/// The item `raw` names.
#[must_use]
pub fn selector(raw: &str) -> Selector {
    let mut text = raw.trim();
    if text.len() > 1
        && ((text.starts_with('"') && text.ends_with('"'))
            || (text.starts_with('\'') && text.ends_with('\'')))
    {
        text = text[1..text.len() - 1].trim();
    }
    if text.is_empty() {
        return Selector::None;
    }
    let slot = |s: &str| {
        number(s)
            .and_then(|n| usize::try_from(n).ok())
            .map(Selector::Slot)
    };
    if let Some(s) = text.strip_prefix('#').and_then(slot) {
        return s;
    }
    let lower = text.to_ascii_lowercase();
    for p in ["slot:", "id:"] {
        if let Some(s) = lower.strip_prefix(p).and_then(slot) {
            return s;
        }
    }
    for p in ["value:", "py:", "price:"] {
        if let Some(n) = lower.strip_prefix(p).and_then(number) {
            return Selector::Price(n);
        }
    }
    match number(text) {
        Some(n) if n < 1000 => Selector::Slot(usize::try_from(n).unwrap_or(0)),
        Some(n) => Selector::Price(n),
        None => Selector::Name(text.to_owned()),
    }
}

/// A shop command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    Help,
    Rates,
    List,
    Price,
    Buy,
}

/// The command and its argument in a tell (`!buy #2` is Buy and `#2`); none for a tell that is
/// no shop command. Without the `!` only a greeting alone counts, so chat gets no answer.
#[must_use]
pub fn command(body: &str) -> Option<(Verb, String)> {
    let raw = body.trim();
    let bang = raw.starts_with('!');
    let raw = raw.strip_prefix('!').unwrap_or(raw).trim();
    let (verb, arg) = raw
        .split_once(char::is_whitespace)
        .map_or((raw, ""), |(v, a)| (v, a.trim()));
    let verb = match verb.to_ascii_lowercase().as_str() {
        "help" | "hi" | "hello" | "shop" => Verb::Help,
        "rates" | "rate" => Verb::Rates,
        "list" | "sheet" | "catalog" | "menu" => Verb::List,
        "price" | "cost" => Verb::Price,
        "buy" => Verb::Buy,
        _ => return None,
    };
    if !bang && (verb != Verb::Help || !arg.is_empty()) {
        return None;
    }
    Some((verb, arg.to_owned()))
}
