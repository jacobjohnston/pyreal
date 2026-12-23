//! Loot profiles (`.utl`) kept line for line, so a profile edited in Pyreal is written back as
//! VTClassic and the tools after it read it, holding what Pyreal does not match too (colours, a
//! rule's custom expression, blocks it does not read). Matching is [`crate::loot`]'s; this reads
//! and writes the same layout.
//!
//! ```text
//! UTL                   (version 1 profiles; version 0 starts with the rule count)
//! 1                     version
//! 2                     rules
//! Keep Gold             a rule's name
//!                       its custom expression (version 1)
//! 0;1;7                 its priority, action and requirement types
//! 2                     each requirement's length in characters, CR LF counted (version 1)
//! 7                     then its lines
//! SalvageCombine        blocks after the rules: name, length, lines
//! ```

/// The most rules and requirements a profile read here may hold.
pub const MAX_RULES: usize = 100_000;
pub const MAX_REQS: usize = 1_000;

/// One rule, as written.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Rule {
    pub name: String,
    /// The custom expression line (version 1).
    pub expr: Option<String>,
    /// Priority, action, then each requirement's type.
    pub head: Vec<i64>,
    /// The count kept, for the Keep Up To action.
    pub keep_count: Option<i64>,
    /// Each requirement's lines.
    pub reqs: Vec<Vec<String>>,
}

/// A block after the rules.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Block {
    pub name: String,
    pub lines: Vec<String>,
}

/// A profile, as written.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Utl {
    /// 0 for the older layout, 1 for `UTL` profiles.
    pub version: i64,
    pub rules: Vec<Rule>,
    pub blocks: Vec<Block>,
}

/// How many lines a requirement of type `ty` has, for the types the matcher knows.
#[must_use]
pub fn req_lines(ty: i64) -> Option<usize> {
    Some(match ty {
        0 | 6 | 7 | 8 | 10 | 1001..=1003 | 9999 => 1,
        1..=5 | 11..=13 | 17 | 1000 => 2,
        9 | 1004 => 3,
        14 => 5,
        15 | 16 => 6,
        _ => return None,
    })
}

struct Lines<'a> {
    text: &'a str,
    at: usize,
    line: usize,
}

impl<'a> Lines<'a> {
    fn eof(&self) -> bool {
        self.at >= self.text.len()
    }

    fn next(&mut self) -> Result<&'a str, String> {
        if self.eof() {
            return Err(format!("it ends early (line {})", self.line + 1));
        }
        let rest = &self.text[self.at..];
        let (l, used) = match rest.find('\n') {
            Some(i) => (&rest[..i], i + 1),
            None => (rest, rest.len()),
        };
        self.at += used;
        self.line += 1;
        Ok(l.strip_suffix('\r').unwrap_or(l))
    }

    fn int(&mut self) -> Result<i64, String> {
        let l = self.next()?;
        l.trim()
            .parse()
            .map_err(|_| format!("line {}: {l:?} is not a whole number", self.line))
    }

    /// The lines up to `end`.
    fn until(&mut self, end: usize) -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        while self.at < end {
            out.push(self.next()?.to_owned());
        }
        Ok(out)
    }
}

/// The salvage combining block's name.
pub const SALVAGE_BLOCK: &str = "SalvageCombine";

/// The most lines an unknown requirement's length is followed over.
const MOST_BODY: usize = 1_000;

/// The most materials a salvage combining block may name.
pub const MOST_MATERIALS: i64 = 1_000;

/// The lines of `text` from `at`, each with where the line after it starts.
fn lines_from(text: &str, at: usize) -> impl Iterator<Item = (&str, usize)> {
    let mut end = at;
    text[at..].split_inclusive('\n').map(move |l| {
        end += l.len();
        let l = l.strip_suffix('\n').unwrap_or(l);
        (l.strip_suffix('\r').unwrap_or(l), end)
    })
}

/// A line's length as VTank counts it: its characters and CR LF.
fn units(l: &str) -> usize {
    l.encode_utf16().count() + 2
}

/// Where the lines from `at` add up to `len` exactly, counted in characters or in UTF-8 bytes
/// (RynthAi's `TryReadByLengthCode`), and where they first cover it.
fn by_length(text: &str, at: usize, len: usize, most: usize) -> (Option<usize>, usize) {
    let (mut chars, mut bytes, mut end) = (0, 0, at);
    for (l, next) in lines_from(text, at).take(most) {
        if chars >= len {
            break;
        }
        chars += units(l);
        bytes += l.len() + 2;
        end = next;
        if chars == len || bytes == len {
            return (Some(end), end);
        }
    }
    ((len == 0).then_some(at), end)
}

/// Whether the lines from `at` look like a rule: two whole numbers and a `;` where its head goes
/// (RynthAi's `IsStartOfNextRule`).
#[must_use]
pub fn starts_rule(text: &str, at: usize, version: i64) -> bool {
    let head = lines_from(text, at).nth(if version >= 1 { 2 } else { 1 });
    head.is_some_and(|(l, _)| {
        let mut p = l.split(';').map(|n| n.trim().parse::<i32>().is_ok());
        p.next() == Some(true) && p.next() == Some(true)
    })
}

/// Where the body of a requirement no reader knows ends: by its length, or when that fits no
/// line's end, at the next rule or block.
#[must_use]
pub fn body_end(text: &str, at: usize, len: usize, version: i64) -> usize {
    if let (Some(end), _) = by_length(text, at, len, MOST_BODY) {
        if len > 0 {
            return end;
        }
    }
    let mut from = at;
    for (l, next) in lines_from(text, at) {
        let l = l.trim();
        if l == SALVAGE_BLOCK || l == PER_DAY_BLOCK || starts_rule(text, from, version) {
            return from;
        }
        from = next;
    }
    from
}

/// Where the body of the block `name` ends. The two blocks known are read by what they hold, for
/// RynthAi gives salvage combining no length; any other by its length.
#[must_use]
pub fn block_end(text: &str, at: usize, name: &str, len: usize) -> usize {
    let held = match name {
        SALVAGE_BLOCK => salvage_end(text, at),
        PER_DAY_BLOCK => per_day_end(text, at),
        _ => None,
    };
    held.unwrap_or_else(|| {
        let (exact, covers) = by_length(text, at, len, usize::MAX);
        exact.unwrap_or(covers)
    })
}

/// A salvage combining block's end: a version, the ranges, a count and two lines for each
/// material, then the 0 RynthAi ends it with.
fn salvage_end(text: &str, at: usize) -> Option<usize> {
    let int = |l: Option<(&str, usize)>| l.and_then(|(l, _)| l.trim().parse::<i64>().ok());
    let mut lines = lines_from(text, at);
    int(lines.next())?;
    lines.next()?;
    let (count, mut end) = lines.next()?;
    let count = count.trim().parse::<i64>().ok()?.max(0);
    if count > MOST_MATERIALS {
        return None;
    }
    for _ in 0..count {
        int(lines.next())?;
        end = lines.next()?.1;
    }
    match lines.next() {
        Some((l, after)) if l.trim() == "0" => Some(after),
        _ => Some(end),
    }
}

/// A Keep # per day block's end: its format, a count and three lines for each rule.
fn per_day_end(text: &str, at: usize) -> Option<usize> {
    let mut lines = lines_from(text, at);
    if lines.next()?.0.trim() != "1" {
        return None;
    }
    let (n, mut end) = lines.next()?;
    let n: usize = n.trim().parse().ok()?;
    for _ in 0..n {
        lines.next()?.0.trim().parse::<i64>().ok()?;
        lines.next()?;
        let (hours, after) = lines.next()?;
        hours.trim().parse::<i64>().ok()?;
        end = after;
    }
    Some(end)
}

/// The next rule.
fn rule(l: &mut Lines<'_>, version: i64) -> Result<Rule, String> {
    let name = l.next()?.to_owned();
    let expr = if version >= 1 {
        Some(l.next()?.to_owned())
    } else {
        None
    };
    let big = l.next()?;
    let head: Vec<i64> = big
        .split(';')
        .map(|p| p.trim().parse())
        .collect::<Result<_, _>>()
        .map_err(|_| format!("line {}: rule {name:?}: {big:?}", l.line))?;
    if head.len() < 2 || head.len() > MAX_REQS + 2 {
        return Err(format!("line {}: rule {name:?} has no action", l.line));
    }
    let keep_count = if head[1] == 10 { Some(l.int()?) } else { None };
    let mut reqs = Vec::new();
    for &ty in &head[2..] {
        if version >= 1 {
            let len = usize::try_from(l.int()?)
                .map_err(|_| format!("line {}: rule {name:?}: a negative length", l.line))?;
            match req_lines(ty) {
                Some(n) => reqs.push(
                    (0..n)
                        .map(|_| l.next().map(str::to_owned))
                        .collect::<Result<_, _>>()?,
                ),
                None => reqs.push(l.until(body_end(l.text, l.at, len, version))?),
            }
        } else {
            let n = req_lines(ty)
                .ok_or_else(|| format!("line {}: requirement type {ty} has no reader", l.line))?;
            reqs.push(
                (0..n)
                    .map(|_| l.next().map(str::to_owned))
                    .collect::<Result<_, _>>()?,
            );
        }
    }
    Ok(Rule {
        name,
        expr,
        head,
        keep_count,
        reqs,
    })
}

/// Read a profile's text line for line.
///
/// # Errors
/// Not a profile; the error says the line where it stopped making sense.
pub fn read(text: &str) -> Result<Utl, String> {
    let mut l = Lines {
        text,
        at: 0,
        line: 0,
    };
    let first = l.next()?;
    let (version, count) = if first.trim() == "UTL" {
        let v = l.int()?;
        if v > 1 {
            return Err(format!("file version {v} is newer than 1"));
        }
        (v, l.int()?)
    } else {
        let n = first
            .trim()
            .parse::<i64>()
            .map_err(|_| "it starts with neither UTL nor a rule count".to_owned())?;
        (0, n)
    };
    let count = usize::try_from(count)
        .ok()
        .filter(|c| *c <= MAX_RULES)
        .ok_or_else(|| format!("{count} rules is not a loot profile"))?;
    let mut rules = Vec::new();
    for _ in 0..count {
        rules.push(rule(&mut l, version)?);
    }
    // A count too small loses no rule: what still reads as one is one, as in RynthAi.
    while rules.len() < MAX_RULES && starts_rule(text, l.at, version) {
        let (at, line) = (l.at, l.line);
        let Ok(r) = rule(&mut l, version) else {
            (l.at, l.line) = (at, line);
            break;
        };
        rules.push(r);
    }
    let mut blocks = Vec::new();
    while !l.eof() {
        let name = l.next()?.trim().to_owned();
        // A line with no length after it is no block's name, and is passed over.
        let Some((len, _)) = lines_from(text, l.at).next() else {
            break;
        };
        let (false, Ok(len)) = (name.is_empty(), len.trim().parse::<usize>()) else {
            continue;
        };
        l.next()?;
        let lines = l.until(block_end(text, l.at, &name, len))?;
        blocks.push(Block { name, lines });
    }
    Ok(Utl {
        version,
        rules,
        blocks,
    })
}

/// RynthAi's Keep # per day block (`LootPerDay`): its format line, the count, then each rule's
/// index, name and hours.
pub const PER_DAY_BLOCK: &str = "RynthKeepPerDay";

/// Each rule's Keep # per day window in hours, from the block. An entry whose rule is not a
/// Keep # of that name at that index is not applied.
#[must_use]
pub fn per_day_hours(u: &Utl) -> Vec<Option<u32>> {
    let mut out = vec![None; u.rules.len()];
    let Some(b) = u.blocks.iter().find(|b| b.name == PER_DAY_BLOCK) else {
        return out;
    };
    if b.lines.first().map(|l| l.trim()) != Some("1") {
        return out;
    }
    for e in b.lines.get(2..).unwrap_or_default().as_chunks::<3>().0 {
        let (Ok(at), Ok(hours)) = (e[0].trim().parse::<usize>(), e[2].trim().parse::<i64>()) else {
            continue;
        };
        if let Some(r) = u.rules.get(at) {
            if r.head.get(1) == Some(&10) && r.name == e[1] {
                let h = pyreal_automation::rynth_loot::per_day::clamp(hours);
                out[at] = (h > 0).then_some(h);
            }
        }
    }
    out
}

/// The block for these rules' Keep # per day windows; none when no Keep # rule has one.
#[must_use]
pub fn per_day_block(rules: &[Rule], hours: &[Option<u32>]) -> Option<Block> {
    let mut data = Vec::new();
    for (i, (r, h)) in rules.iter().zip(hours).enumerate() {
        if let Some(h) = h.filter(|h| *h > 0 && r.head.get(1) == Some(&10)) {
            data.extend([i.to_string(), r.name.clone(), h.to_string()]);
        }
    }
    if data.is_empty() {
        return None;
    }
    let mut lines = vec!["1".to_owned(), (data.len() / 3).to_string()];
    lines.extend(data);
    Some(Block {
        name: PER_DAY_BLOCK.into(),
        lines,
    })
}

/// A profile's text, line ends `\r\n`.
#[must_use]
pub fn write(u: &Utl) -> String {
    let mut out: Vec<String> = Vec::new();
    if u.version >= 1 {
        out.push("UTL".into());
        out.push(u.version.to_string());
    }
    out.push(u.rules.len().to_string());
    let len = |lines: &[String]| lines.iter().map(|l| units(l)).sum::<usize>();
    for r in &u.rules {
        out.push(r.name.clone());
        if u.version >= 1 {
            out.push(r.expr.clone().unwrap_or_default());
        }
        out.push(
            r.head
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(";"),
        );
        if let Some(c) = r.keep_count {
            out.push(c.to_string());
        }
        for body in &r.reqs {
            if u.version >= 1 {
                out.push(len(body).to_string());
            }
            out.extend(body.iter().cloned());
        }
    }
    for b in &u.blocks {
        out.push(b.name.clone());
        out.push(len(&b.lines).to_string());
        out.extend(b.lines.iter().cloned());
    }
    let mut s = out.join("\r\n");
    s.push_str("\r\n");
    s
}
