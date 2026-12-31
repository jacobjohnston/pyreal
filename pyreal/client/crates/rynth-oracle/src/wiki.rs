//! Reads the AC Community Wiki's quest pages into a guide, and the wiki's API answers. Pure text:
//! [`crate::feed`] decides what to ask for.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::guide::{push_stamp, stamp_key, Contract, GuideQuest, Step};
use crate::places;

/// Raised when the reader takes something new from a page, so a feed reads them all again.
pub const READER_VERSION: i64 = 1;
/// Titles in one request, the API's limit for a reader with no account.
pub const TITLES_PER_REQUEST: usize = 50;
const MAX_OVERVIEW: usize = 700;
const MAX_REWARDS: usize = 30;

macro_rules! patterns {
    ($($name:ident = $text:expr;)*) => {
        $(static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).expect("a fixed pattern"));)*
    };
}

patterns! {
    COMMENT = r"(?s)<!--.*?-->";
    REF = r"(?is)<ref[^>/]*/>|<ref[^>]*>.*?</ref>";
    HEADING = r"^\s*==\s*([^=].*?)\s*==\s*$";
    STAMP = r"(?i)\{\{\s*stamped\s*\|\s*([^}|]+?)\s*\}\}";
    ITEM = r"(?i)\{\{\s*Item\s*link\s*\|\s*([^}|]+?)\s*(?:\|[^}]*)?\}\}";
    CATEGORY = r"(?i)\[\[\s*Category\s*:\s*([^\]|]+?)\s*(?:\|[^\]]*)?\]\]";
    FIRST_LINK = r"\[\[([^\[\]|#]+)(?:\|[^\[\]]*)?\]\]";
    LOOT_VERB = r"(?i)\b(kill|kills|killing|loot|loots|looted|drop|drops|dropped|collect|collects|gather|find|finds|obtain|obtains|pick\s+up|grab|hunt|hunts)\b";
    HAND_IN = r"(?i)^\s*(instead|return|turn\s+in|hand\s+in|give|bring|upgrade)\b";
    FILE = r"(?i)\[\[\s*(File|Image)\s*:[^\[\]]*(\[\[[^\]]*\]\][^\[\]]*)*\]\]";
    LINK = r"\[\[([^\[\]|]*)\|([^\[\]]*)\]\]";
    PLAIN_LINK = r"\[\[:*([^\[\]|]*)\]\]";
    EXT_LINK_NAMED = r"\[https?://[^\s\]]+\s+([^\]]+)\]";
    EXT_LINK = r"\[(https?://[^\s\]]+)\s*\]";
    NAMED_TEMPLATE = r"(?i)\{\{\s*(?:Item\s*link|Icon\s*Link|Creature\s*link|NPC\s*link|Link)\s*\|\s*([^}|]+?)\s*(?:\|[^{}]*)?\}\}";
    ANY_TEMPLATE = r"\{\{[^{}]*\}\}";
    BR = r"(?i)<br\s*/?>";
    TAG = r"<[^>]+>";
    SPACE = r"\s+";
    REPEAT_PART = r"(\d+(?:\.\d+)?)\s*(weeks?|w|days?|d|hours?|hrs?|h|minutes?|mins?|m|seconds?|secs?|s)\b";
}

/// Where `needle` (lower case) starts in `text`, in any case.
fn find(text: &str, needle: &str) -> Option<usize> {
    text.to_ascii_lowercase().find(needle)
}

/// A quest page has the Quest Summary box.
pub fn is_quest_page(text: &str) -> bool {
    find(text, "{{quest summary").is_some()
}

/// A contract's item page: the Item box, and a contract's title or category.
pub fn is_contract_page(title: &str, text: &str) -> bool {
    find(text, "{{item").is_some()
        && (title.to_ascii_lowercase().starts_with("contract for ")
            || find(text, "[[category:contracts").is_some())
}

/// A page's address under the wiki's article path.
pub fn page_url(base: &str, title: &str) -> String {
    let path = escape(&title.trim().replace(' ', "_")).replace("%2F", "/");
    format!("{base}{path}")
}

/// Percent-encoded, but for letters, digits and `-_.~`.
pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(char::from(b));
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}

fn prepare(text: &str) -> String {
    let text = COMMENT.replace_all(text, "");
    REF.replace_all(&text, "")
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

/// A quest page as its quest.
pub fn parse_quest(title: &str, text: &str, rev: i64, base: &str) -> GuideQuest {
    let text = prepare(text);
    let summary = template_params(&text, "Quest Summary");
    let at = |names: &[&str]| clean(param(&summary, names));
    let repeat = at(&["Repeat Timer", "Timer", "Repeat"]);
    let mut q = GuideQuest {
        title: title.trim().into(),
        url: page_url(base, title),
        rev,
        level: at(&["Level"]),
        recommended_level: at(&["Recommended Level", "Recommended"]),
        kind: at(&["Quest Type", "Type"]),
        kill_task: at(&["Kill Task"]),
        starts_with: at(&["Starts With", "NPC"]),
        starts_at: at(&["Starts At", "Location"]),
        repeat_secs: repeat_seconds(&repeat),
        repeat,
        time: at(&["Time to Complete"]),
        society_rank: at(&["Society Rank"]),
        ..GuideQuest::default()
    };
    for m in CATEGORY.captures_iter(&text) {
        let c = m[1].trim();
        if !c.is_empty() && !q.categories.iter().any(|x| x == c) {
            q.categories.push(c.into());
        }
    }

    let mut walk: Option<Vec<&str>> = None;
    let mut loose = Vec::new();
    for (heading, lines) in sections(&text) {
        let h = heading.to_lowercase();
        if h.starts_with("overview") || h.contains("description") {
            let o = clean(&lines.join(" "));
            if !o.is_empty() && (h.starts_with("overview") || q.overview.is_empty()) {
                q.overview = o;
            }
        } else if h.starts_with("walkthrough")
            || h == "steps"
            || h.starts_with("quest steps")
            || h == "notes" && walk.is_none()
        {
            walk = Some(lines);
        } else if h.contains("stamp") {
            for m in STAMP.captures_iter(&lines.join("\n")) {
                push_stamp(&mut loose, &m[1]);
            }
        } else if h.starts_with("reward") {
            q.rewards = rewards(&lines.join("\n"));
        }
    }
    if let Some((cut, _)) = q.overview.char_indices().nth(MAX_OVERVIEW) {
        q.overview.truncate(cut);
        q.overview = format!("{}...", q.overview.trim_end());
    }
    q.steps = walk.map(|w| steps(&w)).unwrap_or_default();
    q.extra_stamps = tie_stamps(&mut q.steps, loose);
    q.loot = loot_items(&q.steps);
    q
}

/// Ties the stamps a page lists apart to its steps: to the step that names each, else one to each
/// step with none, in order. Returns those left.
fn tie_stamps(steps: &mut [Step], loose: Vec<String>) -> Vec<String> {
    let mut have: HashSet<String> = steps
        .iter()
        .flat_map(|s| &s.stamps)
        .map(|s| stamp_key(s))
        .collect();
    let mut left = Vec::new();
    for stamp in loose {
        if !have.insert(stamp_key(&stamp)) {
            continue;
        }
        match step_named(steps, &stamp) {
            Some(at) => steps[at].stamps.push(stamp),
            None => left.push(stamp),
        }
    }
    let bare: Vec<usize> = (0..steps.len())
        .filter(|i| steps[*i].stamps.is_empty())
        .collect();
    if left.is_empty() || left.len() != bare.len() {
        return left;
    }
    for (at, stamp) in bare.into_iter().zip(left) {
        steps[at].stamps.push(stamp);
    }
    Vec::new()
}

/// A contract's item page.
pub fn parse_contract(title: &str, text: &str, rev: i64, base: &str) -> Contract {
    let text = prepare(text);
    let item = template_params(&text, "Item");
    let intro = template_params(&text, "Intro");
    let name = clean(param(&item, &["Name"]));
    let mut c = Contract {
        title: title.trim().into(),
        url: page_url(base, title),
        rev,
        description: clean(param(&item, &["Description"])),
        level: clean(param(&item, &["Recommended Level", "Level"])),
        ..Contract::default()
    };
    c.name = if name.is_empty() {
        c.title.clone()
    } else {
        name
    };
    let related = param(&intro, &["Related Quests", "Related Quest", "Quest"]);
    for m in FIRST_LINK.captures_iter(related) {
        let t = m[1].trim().trim_start_matches(':');
        if !t.is_empty() && !c.quests.iter().any(|q| q == t) {
            c.quests.push(t.into());
        }
    }
    let notes = sections(&text)
        .into_iter()
        .filter(|(h, _)| h.to_lowercase().starts_with("note"))
        .flat_map(|(_, lines)| lines);
    for line in notes {
        let says = ["purchase", "sold by", "given by", "from [["]
            .iter()
            .any(|w| find(line, w).is_some());
        if !says {
            continue;
        }
        c.source = clean(line);
        if let Some(m) = FIRST_LINK.captures(line) {
            c.npc = clean(&m[1]);
        }
        if !c.source.is_empty() {
            break;
        }
    }
    c
}

/// The page's "== X ==" sections with their lines; the text before the first has no heading.
fn sections(text: &str) -> Vec<(&str, Vec<&str>)> {
    let mut out = vec![("", Vec::new())];
    for line in text.split('\n') {
        match HEADING.captures(line).and_then(|m| m.get(1)) {
            Some(h) => out.push((h.as_str().trim(), Vec::new())),
            None => out.last_mut().expect("never empty").1.push(line),
        }
    }
    out
}

/// The walkthrough's steps: its numbered lines with the lines under them; with none, its bullets;
/// with neither, its paragraphs.
pub(crate) fn steps(lines: &[&str]) -> Vec<Step> {
    let mut out: Vec<Step> = Vec::new();
    let lead = ['#', '*']
        .into_iter()
        .find(|c| lines.iter().any(|l| is_top_level(l, *c)));
    if let Some(lead) = lead {
        for line in lines {
            let l = line.trim_end();
            if is_top_level(l, lead) {
                out.push(new_step(&l[1..]));
            } else if l.starts_with([lead, '*', ':']) {
                // A paragraph or a table between steps is left out.
                if let Some(step) = out.last_mut() {
                    let raw = l.trim_start_matches(['#', '*', ':', ';']);
                    collect(step, raw);
                    let note = clean(raw);
                    if !note.is_empty() {
                        step.notes.push(note);
                    }
                }
            }
        }
    } else {
        let mut para = String::new();
        for line in lines.iter().copied().chain([""]) {
            let l = line.trim();
            let breaks = l.is_empty()
                || ["===", "{|", "|}"].iter().any(|b| l.starts_with(b))
                || l.to_ascii_lowercase().starts_with("[[file:");
            if !breaks {
                if !para.is_empty() {
                    para.push(' ');
                }
                para += l;
            } else if !para.is_empty() {
                out.push(new_step(&std::mem::take(&mut para)));
            }
        }
    }
    out.retain(|s| !s.text.is_empty() || !s.stamps.is_empty() || !s.coords.is_empty());
    out
}

fn is_top_level(line: &str, lead: char) -> bool {
    line.strip_prefix(lead)
        .and_then(|rest| rest.chars().next())
        .is_some_and(|c| !"*#:;".contains(c))
}

fn new_step(raw: &str) -> Step {
    let mut s = Step::default();
    collect(&mut s, raw);
    s.text = clean(raw);
    s
}

/// Takes the stamps, items and coordinates of one line of a step.
fn collect(s: &mut Step, raw: &str) {
    for m in STAMP.captures_iter(raw) {
        push_stamp(&mut s.stamps, &m[1]);
    }
    for m in ITEM.captures_iter(raw) {
        push_word(&mut s.items, m[1].trim());
    }
    for c in places::coords(&clean(raw)) {
        push_word(&mut s.coords, &c);
    }
}

fn push_word(list: &mut Vec<String>, word: &str) {
    if !word.is_empty() && !list.iter().any(|x| x.eq_ignore_ascii_case(word)) {
        list.push(word.into());
    }
}

/// The items named in a step that kills, loots or finds something, and not one only handed in.
pub(crate) fn loot_items(steps: &[Step]) -> Vec<String> {
    let mut loot = Vec::new();
    for s in steps {
        let says = LOOT_VERB.is_match(&s.text) || s.notes.iter().any(|n| LOOT_VERB.is_match(n));
        if says && !HAND_IN.is_match(&s.text) {
            for item in &s.items {
                push_word(&mut loot, item);
            }
        }
    }
    loot
}

/// Words of a stamp that say nothing of its step.
const NOISE: [&str; 16] = [
    "quest",
    "stamp",
    "found",
    "turnin",
    "turned",
    "done",
    "complete",
    "completed",
    "kill",
    "killed",
    "the",
    "obtained",
    "timer",
    "flag",
    "started",
    "start",
];

/// The one step a stamp belongs to by its words: "SampleFang" goes with the step about the fang.
pub(crate) fn step_named(steps: &[Step], stamp: &str) -> Option<usize> {
    let tokens = stamp_tokens(stamp);
    let score = |s: &Step| {
        let said = words(&format!(
            "{} {} {}",
            s.text,
            s.notes.join(" "),
            s.items.join(" ")
        ));
        tokens
            .iter()
            .filter(|t| {
                said.iter()
                    .any(|w| w.len() >= 4 && (w.starts_with(*t) || t.starts_with(w)))
            })
            .count()
    };
    let scores: Vec<usize> = steps.iter().map(score).collect();
    let best = *scores.iter().max().filter(|s| **s > 0)?;
    let mut at = (0..scores.len()).filter(|i| scores[*i] == best);
    let first = at.next();
    if at.next().is_some() {
        None
    } else {
        first
    }
}

/// "Shiny_Red_Stone_Found" as shiny, red, stone.
pub(crate) fn stamp_tokens(stamp: &str) -> Vec<String> {
    let mut spaced = String::with_capacity(stamp.len() + 8);
    let mut before = ' ';
    for c in stamp.chars() {
        if c.is_ascii_uppercase() && (before.is_ascii_lowercase() || before.is_ascii_digit()) {
            spaced.push(' ');
        }
        spaced.push(c);
        before = c;
    }
    let mut out: Vec<String> = Vec::new();
    for w in spaced
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
    {
        let t = if w.len() > 4 {
            w.strip_suffix('s').unwrap_or(w)
        } else {
            w
        };
        if t.len() >= 3 && !NOISE.contains(&t) && !out.iter().any(|x| x == t) {
            out.push(t.into());
        }
    }
    out
}

fn words(text: &str) -> BTreeSet<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The rewards as short lines: "For X:" then its rewards, or a plain list where there is no table.
pub(crate) fn rewards(section: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut rest = section;
    let mut any_table = false;
    while let Some(at) = find(rest, "{{rewards table") {
        let Some(end) = template_end(rest, at) else {
            break;
        };
        any_table = true;
        let p = split_params(&rest[at + 2..end - 2]);
        let task = clean(param(&p, &["Quest Task", "Task"]));
        if !task.is_empty() {
            lines.push(format!("For {task}:"));
        }
        for (key, lead) in [
            ("Item Reward", ""),
            ("Items", ""),
            ("XP Reward", "XP: "),
            ("Experience", "XP: "),
            ("Luminance Reward", "Luminance: "),
            ("Luminance", "Luminance: "),
            ("Other Reward", ""),
            ("Other", ""),
        ] {
            for part in param(&p, &[key]).split('\n') {
                let c = clean(part);
                if !c.is_empty() {
                    lines.push(format!("{lead}{c}"));
                }
            }
        }
        rest = &rest[end..];
    }
    if !any_table {
        lines.extend(section.split('\n').map(clean).filter(|c| !c.is_empty()));
    }
    lines.truncate(MAX_REWARDS);
    lines
}

/// Template parameters by their names in lower case.
type Params = HashMap<String, String>;

/// The first `{{name ...}}` template's parameters.
pub(crate) fn template_params(text: &str, name: &str) -> Params {
    let Some(at) = find(text, &format!("{{{{{}", name.to_ascii_lowercase())) else {
        return Params::new();
    };
    let end = template_end(text, at).map_or(text.len(), |e| e - 2);
    split_params(text.get(at + 2..end).unwrap_or_default())
}

/// Just past the braces that close the template that starts at `start`.
fn template_end(text: &str, start: usize) -> Option<usize> {
    let b = text.as_bytes();
    let (mut depth, mut i) = (0, start);
    while i + 1 < b.len() {
        match &b[i..i + 2] {
            b"{{" => depth += 1,
            b"}}" => {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 2);
                }
            }
            _ => {
                i += 1;
                continue;
            }
        }
        i += 2;
    }
    None
}

/// "| key = value" at the top level alone, with links and inner templates kept whole.
fn split_params(body: &str) -> Params {
    let b = body.as_bytes();
    let (mut parts, mut from) = (Vec::new(), 0);
    let (mut templates, mut links, mut i) = (0, 0, 0);
    while i < b.len() {
        match b.get(i..i + 2) {
            Some(b"{{") => templates += 1,
            Some(b"}}") => templates -= 1,
            Some(b"[[") => links += 1,
            Some(b"]]") => links -= 1,
            _ => {
                if b[i] == b'|' && templates == 0 && links == 0 {
                    parts.push(&body[from..i]);
                    from = i + 1;
                }
                i += 1;
                continue;
            }
        }
        i += 2;
    }
    parts.push(&body[from..]);
    let mut map = Params::new();
    for part in &parts[1..] {
        if let Some((key, value)) = part.split_once('=') {
            let key = SPACE.replace_all(key, " ").trim().to_lowercase();
            if !key.is_empty() {
                map.entry(key).or_insert_with(|| value.trim().into());
            }
        }
    }
    map
}

/// The first of `names` with a value.
fn param<'a>(p: &'a Params, names: &[&str]) -> &'a str {
    names
        .iter()
        .filter_map(|n| p.get(&n.to_lowercase()))
        .find(|v| !v.is_empty())
        .map_or("", String::as_str)
}

/// Wikitext as plain text: a link as its words and an item's template as the item.
pub fn clean(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut s = text.to_owned();
    for (pattern, with) in [
        (&STAMP, ""),
        (&FILE, ""),
        (&CATEGORY, ""),
        (&LINK, "$2"),
        (&PLAIN_LINK, "$1"),
        (&EXT_LINK_NAMED, "$1"),
        (&EXT_LINK, "$1"),
        (&NAMED_TEMPLATE, "$1"),
        // Templates in templates, from the inside out.
        (&ANY_TEMPLATE, ""),
        (&ANY_TEMPLATE, ""),
        (&ANY_TEMPLATE, ""),
        (&ANY_TEMPLATE, ""),
        (&BR, " "),
        (&TAG, ""),
    ] {
        if let std::borrow::Cow::Owned(new) = pattern.replace_all(&s, with) {
            s = new;
        }
    }
    for (from, to) in [
        ("'''", ""),
        ("''", ""),
        ("&nbsp;", " "),
        ("&amp;", "&"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
    ] {
        s = s.replace(from, to);
    }
    SPACE
        .replace_all(&s, " ")
        .trim()
        .trim_start_matches(['*', '#', ':', ' '])
        .into()
}

/// A repeat timer in seconds: 0 for none, -1 for words it doesn't know.
pub fn repeat_seconds(repeat: &str) -> i64 {
    let r = repeat.trim().to_lowercase();
    let once = ["", "none", "n/a", "na", "-", "once", "no", "never"].contains(&r.as_str())
        || [
            "one time",
            "one-time",
            "not repeatable",
            "non repeatable",
            "non-repeatable",
            "unrepeatable",
        ]
        .iter()
        .any(|w| r.starts_with(w));
    if once {
        return 0;
    }
    if r.starts_with("daily") {
        return 86_400;
    }
    if r.starts_with("weekly") {
        return 7 * 86_400;
    }
    let total: i64 = REPEAT_PART
        .captures_iter(&r)
        .filter_map(|m| {
            let unit = match m[2].as_bytes()[0] {
                b'w' => 7 * 86_400,
                b'd' => 86_400,
                b'h' => 3600,
                b'm' => 60,
                _ => 1,
            };
            // Hundredths are enough: "1.5 days".
            let (whole, part) = m[1].split_once('.').unwrap_or((&m[1], ""));
            let part: String = part.chars().chain(['0', '0']).take(2).collect();
            let hundredths =
                whole.parse::<i64>().ok()?.checked_mul(100)? + part.parse::<i64>().ok()?;
            Some(hundredths.checked_mul(unit)? / 100)
        })
        .sum();
    if total > 0 {
        total
    } else {
        -1
    }
}

/// A request's address, with its parameters escaped.
pub fn api_url(api: &str, args: &[(&str, &str)]) -> String {
    let mut out = format!("{api}?format=json&formatversion=2");
    for (k, v) in args {
        out += &format!("&{}={}", escape(k), escape(v));
    }
    out
}

/// A list request's answer: its pages, its categories, and the parameters that go on with it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Members {
    pub pages: Vec<String>,
    pub categories: Vec<String>,
    pub more: Vec<(String, String)>,
}

/// Reads a list request's answer. `None` when it isn't one.
pub fn members(json: &str, list: &str) -> Option<Members> {
    let root: Value = serde_json::from_str(json).ok()?;
    let mut out = Members::default();
    for m in root["query"][list].as_array()? {
        let title = m["title"].as_str().unwrap_or("");
        match m["ns"].as_i64().unwrap_or(0) {
            _ if title.is_empty() => {}
            14 => out.categories.push(title.into()),
            0 => out.pages.push(title.into()),
            _ => {}
        }
    }
    if let Some(more) = root["continue"].as_object() {
        out.more = more
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    v.as_str().map_or_else(|| v.to_string(), Into::into),
                )
            })
            .collect();
    }
    Some(out)
}

/// Each page's last revision; a missing page is left out.
pub fn last_revisions(json: &str) -> HashMap<String, i64> {
    pages(json)
        .iter()
        .filter(|p| p.get("missing").is_none())
        .filter_map(|p| {
            Some((
                p["title"].as_str()?.to_owned(),
                p["lastrevid"].as_i64().unwrap_or(0),
            ))
        })
        .collect()
}

/// Each page's title, revision and wikitext.
pub fn contents(json: &str) -> Vec<(String, i64, String)> {
    pages(json)
        .iter()
        .filter_map(|p| {
            let r = p["revisions"].as_array()?.first()?;
            let text = r["slots"]["main"]["content"]
                .as_str()
                .or_else(|| r["content"].as_str())
                .unwrap_or("");
            Some((
                p["title"].as_str()?.to_owned(),
                r["revid"].as_i64().unwrap_or(0),
                text.to_owned(),
            ))
        })
        .collect()
}

fn pages(json: &str) -> Vec<Value> {
    let mut root: Value = serde_json::from_str(json).unwrap_or_default();
    match root
        .get_mut("query")
        .and_then(|q| q.get_mut("pages"))
        .map(Value::take)
    {
        Some(Value::Array(all)) => all,
        Some(Value::Object(all)) => all.into_iter().map(|(_, v)| v).collect(),
        _ => Vec::new(),
    }
}
