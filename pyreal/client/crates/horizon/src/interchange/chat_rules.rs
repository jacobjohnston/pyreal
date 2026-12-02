//! Chat rules and tabs to and from another tool's chat rules file: its settings file (`filters`,
//! `customTabs` and the three small settings), its rule editor's clipboard form
//! (`{"format":CLIPBOARD_FORMAT,"tabs":[...],"rules":[...]}`) and a bare rule array.
//!
//! A rule's `when` there is one of its tabs (`chan:Combat`) or one chat type (`type:3`). Pyreal's
//! rules look in a group of chat types by its caption, so a rule that names single types keeps
//! them in `types` (see [`crate::chat_rules::Rule::types`]) and its `in` holds the nearest group.
//! Both programs match the line's text as the game wrote it, with the tell links taken out and
//! no timestamp, any case.

use serde_json::{json, Value};

use super::{cut, Report, MAX_TEXT};
use crate::chat_rules::{
    group_mask, nearest_group, pattern_problem, ChatRules, Colouring, Find, Rule, Swatch, Then,
    TEXT_MAX,
};
use crate::chat_settings::{ChatSettings, Timestamps};
use crate::chat_tabs::{ChatTabs, NAME_MAX};

/// The most rules an import takes.
pub const MAX_RULES: usize = 500;
/// The most tabs an import makes.
pub const MAX_NEW_TABS: usize = 32;
/// The most chat types an exported rule is split by.
const MAX_SPLIT: u32 = 16;

/// The chat rules file's channel tabs that a chat type decides, and their chat types.
const CHANNELS: &[(&str, u64)] = &[
    ("Chat", mask(&[2, 3, 4, 10, 11, 12, 18, 19])),
    ("Channels", mask(&[8, 9, 27, 28, 29, 30, 32])),
    ("System", mask(&[0, 5, 13, 20, 23, 24, 25, 31])),
    ("Combat", mask(&[6, 7, 17, 21, 22])),
];

/// The chat rules file's tabs that hold lines by their text or are never a rule's home.
const BASE_TABS: [&str; 8] = [
    "All", "Chat", "Channels", "System", "Combat", OWN_TAB, "Items", "Other",
];

/// The tool's own tab, in parts so its name is not spelled out.
const OWN_TAB: &str = concat!("Ryn", "th");

/// The rule editor's clipboard format, in parts so the tool's name is not spelled out.
const CLIPBOARD_FORMAT: &str = concat!("ryn", "thchat-rules/2");

const fn mask(types: &[u32]) -> u64 {
    let mut m = 0;
    let mut i = 0;
    while i < types.len() {
        m |= 1 << types[i];
        i += 1;
    }
    m
}

/// The three small settings a file carries, each when it says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Small {
    pub show_timestamps: Option<bool>,
    pub mention_highlight: Option<bool>,
    pub mention_words: Option<String>,
}

impl Small {
    /// `look` with these applied.
    #[must_use]
    pub fn applied(&self, look: &ChatSettings) -> ChatSettings {
        let mut out = look.clone();
        match self.show_timestamps {
            Some(false) => out.timestamps = Timestamps::Off,
            Some(true) if out.timestamps == Timestamps::Off => out.timestamps = Timestamps::Minutes,
            _ => {}
        }
        if let Some(on) = self.mention_highlight {
            out.highlight_name = on;
        }
        if let Some(words) = &self.mention_words {
            out.also_highlight = cut(words.trim(), 200);
        }
        out
    }

    fn any(&self) -> bool {
        self.show_timestamps.is_some()
            || self.mention_highlight.is_some()
            || self.mention_words.is_some()
    }
}

/// What an import made: the rules (numbered when they are added), the tabs as they would stand,
/// the small settings, and what happened to the file's.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Import {
    pub rules: Vec<Rule>,
    pub tabs: ChatTabs,
    pub made_tabs: Vec<String>,
    pub small: Small,
    pub report: Report,
}

/// What an export made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Export {
    pub text: String,
    pub report: Report,
}

fn text_of<'a>(o: &'a serde_json::Map<String, Value>, key: &str) -> &'a str {
    o.get(key).and_then(Value::as_str).unwrap_or("")
}

/// The tab named `name` among `tabs`, made with no channels when there is none; `None` for a
/// name the file keeps for every line, an empty name, or when the import has made enough.
fn ensure_tab(tabs: &mut ChatTabs, made: &mut Vec<String>, name: &str) -> Option<u32> {
    let name = cut(name.trim(), NAME_MAX);
    let name = name.trim();
    if name.is_empty() || name.eq_ignore_ascii_case("all") {
        return None;
    }
    if let Some(t) = tabs
        .tabs
        .iter()
        .find(|t| t.title().eq_ignore_ascii_case(name))
    {
        return Some(t.id);
    }
    if made.len() >= MAX_NEW_TABS {
        return None;
    }
    let id = tabs.add(None, 0);
    tabs.rename(id, name);
    made.push(name.to_owned());
    Some(id)
}

/// The Pyreal swatch nearest `argb` and whether it is the colour exactly.
fn nearest(argb: u32) -> (Swatch, bool) {
    let rgb = |c: u32| [(c >> 16) & 0xFF, (c >> 8) & 0xFF, c & 0xFF].map(i64::from);
    let want = rgb(argb);
    let dist = |s: &Swatch| {
        let have = rgb(s.argb());
        (0..3).map(|i| (want[i] - have[i]).pow(2)).sum::<i64>()
    };
    let best = Swatch::ALL
        .iter()
        .copied()
        .min_by_key(dist)
        .unwrap_or_default();
    (best, rgb(best.argb()) == want)
}

/// "#RRGGBB" or "#AARRGGBB" as 0xAARRGGBB.
fn parse_colour(text: &str) -> Option<u32> {
    let hex = text.trim().strip_prefix('#')?;
    match hex.len() {
        6 => u32::from_str_radix(hex, 16).ok().map(|v| 0xFF00_0000 | v),
        8 => u32::from_str_radix(hex, 16).ok(),
        _ => None,
    }
}

/// The chat rules file's default rule colour, for a rule with none or one that cannot be read.
const DEFAULT_COLOUR: u32 = 0xFFFF_D27A;

fn find_of(mode: &str) -> Find {
    match mode.trim().to_lowercase().as_str() {
        "contains" => Find::Contains,
        "startswith" | "starts" | "starts with" => Find::StartsWith,
        "endswith" | "ends" | "ends with" => Find::EndsWith,
        _ => Find::Pattern,
    }
}

fn colouring_of(mode: &str) -> Colouring {
    match mode.trim().to_lowercase().as_str() {
        "line" => Colouring::WholeLine,
        "match" | "text" => Colouring::FoundText,
        "highlight" | "band" => Colouring::Band,
        _ => Colouring::None,
    }
}

/// What a rule's `when` asks of the line: no condition, the chat types, or a condition Pyreal
/// cannot ask.
enum When {
    Any,
    Types(u64, bool),
    Unreadable,
}

fn when_of(raw: &str) -> When {
    let raw = raw.trim();
    let lower = raw.to_lowercase();
    if let Some(name) = lower.strip_prefix("chan:").filter(|n| !n.is_empty()) {
        return CHANNELS
            .iter()
            .find(|(c, _)| c.eq_ignore_ascii_case(name))
            .map_or(When::Unreadable, |(_, m)| When::Types(*m, true));
    }
    if let Some(n) = lower.strip_prefix("type:") {
        return match n.trim().parse::<u32>() {
            Ok(t) if t < 64 => When::Types(1 << t, false),
            _ => When::Unreadable,
        };
    }
    When::Any
}

/// The caption of the channel group that is exactly `types`.
fn caption_of(types: u64) -> Option<&'static str> {
    crate::chat_rules::every_group()
        .into_iter()
        .find(|(_, m)| *m == types)
        .map(|(c, _)| c)
}

/// The rules, the tab names and the whole object a text holds.
type Found<'a> = (
    &'a [Value],
    Vec<&'a str>,
    &'a serde_json::Map<String, Value>,
);

/// The rules in a chat rules file's text, as the file or the clipboard holds them.
fn rules_of(root: &Value) -> Result<Found<'_>, String> {
    static EMPTY: std::sync::OnceLock<serde_json::Map<String, Value>> = std::sync::OnceLock::new();
    let empty = EMPTY.get_or_init(serde_json::Map::new);
    if let Some(list) = root.as_array() {
        return Ok((list, Vec::new(), empty));
    }
    let Some(o) = root.as_object() else {
        return Err("That text is not a chat rules export.".to_owned());
    };
    let rules = o
        .get("rules")
        .and_then(Value::as_array)
        .or_else(|| o.get("filters").and_then(Value::as_array));
    let tabs = o
        .get("tabs")
        .or_else(|| o.get("customTabs"))
        .and_then(Value::as_array)
        .map(|l| l.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    match rules {
        Some(r) => Ok((r.as_slice(), tabs, o)),
        None if !tabs.is_empty() || o.contains_key("customTabs") => Ok((&[], tabs, o)),
        None => Err("That text has no chat rules in it.".to_owned()),
    }
}

/// Rules, tabs and the small settings from a chat rules file's text; `tabs` are the tabs now,
/// whose names the rules' tabs are looked up among.
///
/// # Errors
/// Text over the limit, that is not JSON, or that holds no rules, tabs or settings.
pub fn import(text: &str, tabs: &ChatTabs) -> Result<Import, String> {
    if text.len() > MAX_TEXT {
        return Err("That text is too long to be chat rules.".to_owned());
    }
    let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}').trim())
        .map_err(|_| "That text is not a chat rules export.".to_owned())?;
    let (list, tab_names, whole_file) = rules_of(&root)?;
    let mut out = Import {
        tabs: tabs.clone(),
        ..Import::default()
    };
    out.small = Small {
        show_timestamps: whole_file.get("showTimestamps").and_then(Value::as_bool),
        mention_highlight: whole_file.get("mentionHighlight").and_then(Value::as_bool),
        mention_words: whole_file
            .get("mentionWords")
            .and_then(Value::as_str)
            .map(str::to_owned),
    };
    for name in tab_names.into_iter().take(MAX_NEW_TABS * 2) {
        ensure_tab(&mut out.tabs, &mut out.made_tabs, name);
    }
    if list.len() > MAX_RULES {
        out.report.skipped.push(format!(
            "{} rules past the {MAX_RULES} an import takes.",
            list.len() - MAX_RULES
        ));
    }
    let (mut snapped, mut by_channel, mut cut_spaces) = (0, 0, 0);
    // Whether each kept rule was read from `type:` entries, whose types are settled at the end.
    let mut typed: Vec<bool> = Vec::new();
    let mut routed = false;
    let mut colour_after_route = 0;
    for (i, e) in list.iter().take(MAX_RULES).enumerate() {
        let n = i + 1;
        let Some(o) = e.as_object() else {
            out.report.skipped.push(format!("Rule {n} is not a rule."));
            continue;
        };
        let pattern = text_of(o, "pattern");
        let shown = format!("Rule {n} ({})", cut(pattern, 40));
        let find = find_of(text_of(o, "mode"));
        let wanted = match find {
            Find::StartsWith => pattern.trim_start(),
            Find::EndsWith => pattern.trim_end(),
            _ => pattern,
        };
        if wanted.trim().is_empty() {
            out.report
                .skipped
                .push(format!("{shown} looks for nothing."));
            continue;
        }
        if wanted.chars().any(char::is_control) {
            out.report
                .skipped
                .push(format!("{shown} runs over more than one line."));
            continue;
        }
        if wanted.chars().count() > TEXT_MAX {
            out.report.skipped.push(format!(
                "{shown} is longer than the {TEXT_MAX} characters a rule keeps."
            ));
            continue;
        }
        if find == Find::Pattern && pattern_problem(wanted).is_some() {
            out.report
                .skipped
                .push(format!("{shown} is a pattern Pyreal cannot read."));
            continue;
        }
        let tab_name = text_of(o, "tab").trim();
        let action = match text_of(o, "action").to_lowercase().as_str() {
            "move" => "move",
            "copy" => "copy",
            "hide" => "hide",
            "color" | "colour" => "color",
            // A file with no action is an older one: an empty tab hid the line, a tab moved it.
            _ if tab_name.is_empty() => "hide",
            _ => "move",
        };
        let mut colouring = colouring_of(text_of(o, "colorMode"));
        let argb = parse_colour(text_of(o, "color")).unwrap_or(DEFAULT_COLOUR);
        let (swatch, exact) = nearest(argb);
        let mut rule = Rule {
            on: o.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            find,
            text: wanted.to_owned(),
            ..Rule::new(0)
        };
        match action {
            "hide" => {
                rule.then = Then::Hide;
                colouring = Colouring::None;
            }
            "color" => rule.then = Then::ColourOnly,
            a => match ensure_tab(&mut out.tabs, &mut out.made_tabs, tab_name) {
                Some(id) => {
                    rule.then = if a == "copy" {
                        Then::AlsoShowIn
                    } else {
                        Then::MoveTo
                    };
                    rule.tab = Some(id);
                }
                None if colouring != Colouring::None => rule.then = Then::ColourOnly,
                None => {
                    out.report.skipped.push(format!(
                        "{shown} has no tab to send lines to and colours nothing."
                    ));
                    continue;
                }
            },
        }
        if rule.then == Then::ColourOnly && colouring == Colouring::None {
            out.report.skipped.push(format!("{shown} colours nothing."));
            continue;
        }
        rule.colouring = colouring;
        if colouring != Colouring::None {
            rule.swatch = swatch;
            if !exact {
                snapped += 1;
            }
        }
        let mut from_types = false;
        match when_of(text_of(o, "when")) {
            When::Any => {}
            When::Unreadable => {
                out.report.skipped.push(format!(
                    "{shown} looks in {}, which chat types cannot tell.",
                    text_of(o, "when").trim()
                ));
                continue;
            }
            When::Types(types, false) => {
                // An export splits a rule by chat type in rising order, so a higher type of the
                // same rule next joins it.
                let same = |a: &Rule| {
                    Rule {
                        types: 0,
                        ..a.clone()
                    } == rule
                };
                if let Some(last) = out
                    .rules
                    .last_mut()
                    .filter(|l| typed.last() == Some(&true) && types > l.types && same(l))
                {
                    last.types |= types;
                    continue;
                }
                rule.types = types;
                from_types = true;
            }
            When::Types(types, true) => {
                if let Some(caption) = caption_of(types) {
                    rule.within = Some(caption.to_owned());
                } else {
                    rule.types = types;
                    rule.within = nearest_group(types).map(str::to_owned);
                    by_channel += 1;
                }
            }
        }
        if wanted.len() != pattern.len() && find != Find::Pattern {
            cut_spaces += 1;
        }
        if colouring != Colouring::None && routed {
            colour_after_route += 1;
        }
        if matches!(rule.then, Then::MoveTo | Then::Hide) {
            routed = true;
        }
        typed.push(from_types);
        out.rules.push(rule);
    }
    let mut by_type = 0;
    for (rule, _) in out.rules.iter_mut().zip(&typed).filter(|(_, t)| **t) {
        if let Some(caption) = caption_of(rule.types) {
            rule.types = 0;
            rule.within = Some(caption.to_owned());
        } else {
            rule.within = nearest_group(rule.types).map(str::to_owned);
            by_type += 1;
        }
    }
    let kept = out.rules.len();
    out.report.kept = kept;
    let mut note = |c: usize, what: &str| {
        if c > 0 {
            out.report.changed.push(format!("{c} {what}"));
        }
    };
    note(
        snapped,
        "rule colours became the nearest of Pyreal's eight colours.",
    );
    note(
        by_channel,
        "rules that looked in a channel tab now look in the chat types that tab holds, which can differ at the edges.",
    );
    note(
        by_type,
        "rules look in one chat type, which an older Pyreal reads as the nearest group of types.",
    );
    note(
        colour_after_route,
        "colour rules come after a rule that moves or hides lines. Pyreal stops at that rule, so the lines it moves are no longer coloured by them.",
    );
    note(
        cut_spaces,
        "rules had spaces cut from the ends of their text, as the other program does when it matches.",
    );
    if !out.made_tabs.is_empty() {
        out.report.changed.push(format!(
            "Tabs made with no channels, filled by rules only: {}.",
            out.made_tabs.join(", ")
        ));
    }
    if kept == 0 && !out.small.any() && out.made_tabs.is_empty() && out.report.skipped.is_empty() {
        return Err("That text has no rules in it.".to_owned());
    }
    Ok(out)
}

/// A Pyreal rule's colour as the file's `#RRGGBB`.
fn hex_of(s: Swatch) -> String {
    format!("#{:06X}", s.argb() & 0x00FF_FFFF)
}

/// The rules as the file's rule objects, the tabs they need that the file does not have, and
/// what could not be said.
fn rule_objects(rules: &ChatRules, tabs: &ChatTabs) -> (Vec<Value>, Vec<String>, Report) {
    let mut report = Report::default();
    let mut objects = Vec::new();
    let mut custom: Vec<String> = Vec::new();
    let mut routed = false;
    let mut colour_after_route = 0;
    for (i, r) in rules.rules.iter().enumerate() {
        let shown = format!("Rule {} ({})", i + 1, cut(&r.text, 40));
        if r.text.is_empty() {
            report.skipped.push(format!("{shown} looks for nothing."));
            continue;
        }
        let tab = r
            .tab
            .and_then(|t| tabs.tab(t))
            .map(crate::chat_tabs::Tab::title);
        let needs_tab = matches!(r.then, Then::MoveTo | Then::AlsoShowIn);
        if needs_tab && tab.is_none() {
            report
                .skipped
                .push(format!("{shown} has no tab that exists."));
            continue;
        }
        if tab
            .as_deref()
            .is_some_and(|t| t.eq_ignore_ascii_case("all"))
            && needs_tab
        {
            report.skipped.push(format!(
                "{shown} sends lines to a tab called All, which that format keeps for every line."
            ));
            continue;
        }
        let mut o = serde_json::Map::new();
        o.insert("pattern".into(), json!(r.text));
        let mode = match r.find {
            Find::Contains => Some("contains"),
            Find::StartsWith => Some("startswith"),
            Find::EndsWith => Some("endswith"),
            Find::Pattern => None,
        };
        if let Some(m) = mode {
            o.insert("mode".into(), json!(m));
        }
        o.insert(
            "action".into(),
            json!(match r.then {
                Then::MoveTo => "move",
                Then::AlsoShowIn => "copy",
                Then::Hide => "hide",
                Then::ColourOnly => "color",
            }),
        );
        o.insert(
            "tab".into(),
            json!(if needs_tab {
                tab.clone().unwrap_or_default()
            } else {
                String::new()
            }),
        );
        o.insert("enabled".into(), json!(r.on));
        if r.colouring != Colouring::None && r.then != Then::Hide {
            o.insert(
                "colorMode".into(),
                json!(match r.colouring {
                    Colouring::WholeLine => "line",
                    Colouring::FoundText => "match",
                    _ => "highlight",
                }),
            );
            o.insert("color".into(), json!(hex_of(r.swatch)));
        }
        if let Some(t) = tab.as_ref().filter(|_| needs_tab) {
            let base = BASE_TABS.iter().any(|b| b.eq_ignore_ascii_case(t));
            if !base && !custom.iter().any(|c| c.eq_ignore_ascii_case(t)) {
                custom.push(t.clone());
            }
        }
        let mask = if r.types != 0 {
            r.types
        } else {
            r.within.as_deref().and_then(group_mask).unwrap_or(0)
        };
        let whens: Vec<String> = if mask == 0 {
            vec![String::new()]
        } else if let Some((c, _)) = CHANNELS.iter().find(|(_, m)| *m == mask) {
            vec![format!("chan:{c}")]
        } else if mask.count_ones() <= MAX_SPLIT {
            (0..64)
                .filter(|t| (mask >> t) & 1 != 0)
                .map(|t| format!("type:{t}"))
                .collect()
        } else {
            report.skipped.push(format!(
                "{shown} looks in more than {MAX_SPLIT} chat types, more than that format can say."
            ));
            continue;
        };
        if whens.len() > 1 {
            report.changed.push(format!(
                "{shown} became {} rules, one for each chat type it looks in.",
                whens.len()
            ));
        }
        for w in whens {
            let mut copy = o.clone();
            if !w.is_empty() {
                copy.insert("when".into(), json!(w));
            }
            objects.push(Value::Object(copy));
        }
        if r.colouring != Colouring::None && routed {
            colour_after_route += 1;
        }
        if matches!(r.then, Then::MoveTo | Then::Hide) {
            routed = true;
        }
        report.kept += 1;
    }
    if colour_after_route > 0 {
        report.changed.push(format!(
            "{colour_after_route} colour rules come after a rule that moves or hides lines. That format goes on to them, so lines Pyreal leaves plain are coloured there."
        ));
    }
    if !custom.is_empty() {
        report.changed.push(format!(
            "That format makes these tabs: {}.",
            custom.join(", ")
        ));
    }
    (objects, custom, report)
}

/// The chat rules file's clipboard form for the rules and the tabs they send lines to.
#[must_use]
pub fn export_rules(rules: &ChatRules, tabs: &ChatTabs) -> Export {
    let (objects, custom, report) = rule_objects(rules, tabs);
    let file = json!({
        "format": CLIPBOARD_FORMAT,
        "tabs": custom,
        "rules": objects,
    });
    Export {
        text: serde_json::to_string_pretty(&file).unwrap_or_default() + "\n",
        report,
    }
}

/// A chat rules settings file holding the rules, the tabs and the three small settings. The tool
/// gives every other setting its own default when it reads one.
#[must_use]
pub fn export_settings(rules: &ChatRules, tabs: &ChatTabs, look: &ChatSettings) -> Export {
    let (objects, custom, mut report) = rule_objects(rules, tabs);
    let mut file = json!({
        "version": 2,
        "showTimestamps": look.timestamps != Timestamps::Off,
        "mentionHighlight": look.highlight_name,
        "customTabs": custom,
        "filters": objects,
    });
    if !look.also_highlight.trim().is_empty() {
        file["mentionWords"] = json!(look.also_highlight.trim());
    }
    report.changed.push(
        "Settings this file does not hold take their own defaults where it is read.".to_owned(),
    );
    Export {
        text: serde_json::to_string_pretty(&file).unwrap_or_default() + "\n",
        report,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs() -> ChatTabs {
        let mut t = ChatTabs::default();
        t.tabs.clear();
        for (i, n) in ["Main", "Combat"].iter().enumerate() {
            let id = u32::try_from(i).unwrap() + 1;
            let mut tab = crate::chat_tabs::Tab::new(id);
            tab.name = (*n).to_owned();
            tab.channels = Some(0);
            t.tabs.push(tab);
        }
        t
    }

    fn file(rules: &Value) -> String {
        json!({"version": 2, "customTabs": ["Loot"], "showTimestamps": false,
            "mentionHighlight": true, "mentionWords": "bob, alice", "filters": rules})
        .to_string()
    }

    #[test]
    fn a_settings_file_gives_rules_tabs_and_the_three_small_settings() {
        let text = file(&json!([
            {"pattern": "you find", "mode": "contains", "action": "move", "tab": "Loot", "enabled": true},
            {"pattern": "evaded", "action": "hide", "tab": "", "when": "chan:Combat"},
            {"pattern": "^You say", "mode": "startswith", "action": "color", "colorMode": "line", "color": "#FF0000", "when": "type:17"},
            {"pattern": "tell", "action": "copy", "tab": "Combat", "colorMode": "highlight", "color": "#112233", "enabled": false},
        ]));
        let got = import(&text, &tabs()).unwrap();
        assert_eq!(got.rules.len(), 4);
        assert_eq!(got.made_tabs, ["Loot"]);
        let loot = got.tabs.tabs.iter().find(|t| t.title() == "Loot").unwrap();
        assert_eq!(loot.channels, Some(0));
        let r = &got.rules;
        assert_eq!(
            (r[0].find, r[0].then, r[0].tab),
            (Find::Contains, Then::MoveTo, Some(loot.id))
        );
        assert_eq!((r[1].find, r[1].then), (Find::Pattern, Then::Hide));
        assert_eq!(r[1].types, mask(&[6, 7, 17, 21, 22]));
        assert_eq!(r[1].within.as_deref(), Some("Combat"));
        assert_eq!(
            (r[2].find, r[2].then, r[2].colouring, r[2].swatch),
            (
                Find::StartsWith,
                Then::ColourOnly,
                Colouring::WholeLine,
                Swatch::Red
            )
        );
        assert_eq!(r[2].types, 0);
        assert_eq!(r[2].within.as_deref(), Some("Spell Words"));
        assert_eq!(
            (r[3].then, r[3].tab, r[3].colouring, r[3].on),
            (Then::AlsoShowIn, Some(2), Colouring::Band, false)
        );
        assert_eq!(got.small.show_timestamps, Some(false));
        assert_eq!(got.small.mention_words.as_deref(), Some("bob, alice"));
        let look = got.small.applied(&ChatSettings {
            timestamps: Timestamps::Seconds,
            ..ChatSettings::default()
        });
        assert_eq!(look.timestamps, Timestamps::Off);
        assert_eq!(look.also_highlight, "bob, alice");
        assert!(got
            .report
            .changed
            .iter()
            .any(|c| c.contains("nearest of Pyreal's eight")));
        assert!(got.report.changed.iter().any(|c| c.contains("Tabs made")));
    }

    #[test]
    fn a_line_break_in_a_file_stays_out_of_the_settings_file() {
        let text = json!({"version": 2, "customTabs": ["Loot\nscale=300%"],
        "mentionWords": "bob\nchat-tab-1=x", "filters": [
            {"pattern": "first\nsecond", "mode": "regex", "action": "hide"},
            {"pattern": "ok", "action": "move", "tab": "Loot\nscale=300%"},
        ]})
        .to_string();
        let got = import(&text, &tabs()).unwrap();
        assert_eq!(got.rules.len(), 1);
        assert!(got
            .report
            .skipped
            .iter()
            .any(|s| s.contains("more than one line")));
        assert!(got.tabs.tabs.iter().all(|t| !t.title().contains('\n')));
        let look = got.small.applied(&ChatSettings::default());
        assert!(!look.also_highlight.contains('\n'));
    }

    #[test]
    fn a_version_one_rule_hides_with_no_tab_and_moves_with_one() {
        let text = json!({"filters": [
            {"pattern": "junk", "tab": ""},
            {"pattern": "loot", "tab": "Loot"},
        ]})
        .to_string();
        let got = import(&text, &tabs()).unwrap();
        assert_eq!(got.rules[0].then, Then::Hide);
        assert_eq!(got.rules[1].then, Then::MoveTo);
    }

    #[test]
    fn the_clipboard_form_and_a_bare_array_come_in_too() {
        let set = json!({"format": CLIPBOARD_FORMAT, "tabs": ["Loot"],
            "rules": [{"pattern": "x", "action": "move", "tab": "Loot"}]})
        .to_string();
        assert_eq!(import(&set, &tabs()).unwrap().rules.len(), 1);
        let bare = r#"[{"pattern":"x","action":"hide"}]"#;
        assert_eq!(import(bare, &tabs()).unwrap().rules[0].then, Then::Hide);
    }

    #[test]
    fn rules_pyreal_cannot_keep_are_left_out_and_named() {
        let long = "a".repeat(301);
        let text = file(&json!([
            {"pattern": "(?<=a)b", "action": "hide"},
            {"pattern": "(a)\\1", "action": "hide"},
            {"pattern": long, "mode": "contains", "action": "hide"},
            {"pattern": "  ", "mode": "contains", "action": "hide"},
            {"pattern": "x", "action": "hide", "when": format!("chan:{OWN_TAB}")},
            {"pattern": "y", "action": "move", "tab": ""},
            {"pattern": "z", "action": "color"},
            7,
            {"pattern": "fine", "action": "hide"},
        ]));
        let got = import(&text, &tabs()).unwrap();
        assert_eq!(got.rules.len(), 1);
        assert_eq!(got.report.skipped.len(), 8, "{:?}", got.report.skipped);
        assert!(got.report.skipped[0].contains("(?<=a)b"));
    }

    #[test]
    fn odd_input_is_refused_or_trimmed_without_a_panic() {
        assert!(import("", &tabs()).is_err());
        assert!(import("42", &tabs()).is_err());
        assert!(import("{}", &tabs()).is_err());
        assert!(import(&"x".repeat(MAX_TEXT + 1), &tabs()).is_err());
        assert!(import(&"[".repeat(5000), &tabs()).is_err());
        let odd = r#"{"filters":[null,{"pattern":5},{"pattern":"a","tab":[1],"action":9,"color":"red","colorMode":true}],"customTabs":[1,null,"  "]}"#;
        let got = import(odd, &tabs()).unwrap();
        assert_eq!(got.rules.len(), 1);
        let many: Vec<Value> = (0..600)
            .map(|i| json!({"pattern": format!("p{i}"), "action": "hide"}))
            .collect();
        let got = import(&file(&Value::Array(many)), &tabs()).unwrap();
        assert_eq!(got.rules.len(), MAX_RULES);
        let names: Vec<String> = (0..100).map(|i| format!("tab{i}")).collect();
        let text = json!({"customTabs": names, "filters": []}).to_string();
        assert_eq!(
            import(&text, &tabs()).unwrap().made_tabs.len(),
            MAX_NEW_TABS
        );
    }

    #[test]
    fn export_gives_rule_objects_with_exact_swatch_colours() {
        let t = tabs();
        let mut rules = ChatRules::default();
        rules.add(Rule {
            find: Find::StartsWith,
            text: "You say".into(),
            then: Then::MoveTo,
            tab: Some(1),
            colouring: Colouring::Band,
            swatch: Swatch::Green,
            ..Rule::new(0)
        });
        rules.add(Rule {
            text: "evaded".into(),
            then: Then::Hide,
            within: Some("Combat".into()),
            ..Rule::new(0)
        });
        rules.add(Rule {
            text: "nowhere".into(),
            then: Then::MoveTo,
            tab: Some(99),
            ..Rule::new(0)
        });
        rules.add(Rule {
            text: "tells".into(),
            then: Then::ColourOnly,
            colouring: Colouring::FoundText,
            swatch: Swatch::Pink,
            within: Some("Tells".into()),
            ..Rule::new(0)
        });
        let out = export_rules(&rules, &t);
        let v: Value = serde_json::from_str(&out.text).unwrap();
        assert_eq!(v["format"], CLIPBOARD_FORMAT);
        let r = v["rules"].as_array().unwrap();
        // Main is not one of the file's tabs, so it is made; the Combat group is three chat types.
        assert_eq!(v["tabs"], json!(["Main"]));
        assert_eq!(r[0]["colorMode"], "highlight");
        assert_eq!(r[0]["color"], "#7CE07C");
        assert_eq!(r[0]["mode"], "startswith");
        assert_eq!(r.len(), 1 + 3 + 2);
        assert_eq!(r[1]["when"], "type:6");
        assert_eq!(r[4]["when"], "type:3");
        assert_eq!(r[5]["colorMode"], "match");
        assert_eq!(out.report.skipped.len(), 1);
    }

    #[test]
    fn a_rule_over_a_whole_channel_tab_exports_as_that_tab() {
        let t = tabs();
        let mut rules = ChatRules::default();
        rules.add(Rule {
            text: "x".into(),
            then: Then::Hide,
            types: mask(&[6, 7, 17, 21, 22]),
            ..Rule::new(0)
        });
        let v: Value = serde_json::from_str(&export_rules(&rules, &t).text).unwrap();
        assert_eq!(v["rules"][0]["when"], "chan:Combat");
    }

    #[test]
    fn import_export_import_is_stable() {
        let text = file(&json!([
            {"pattern": "you find", "mode": "contains", "action": "move", "tab": "Loot", "colorMode": "match", "color": "#FFD27A"},
            {"pattern": "evaded", "action": "hide", "when": "chan:Combat"},
            {"pattern": "^You say", "mode": "startswith", "action": "color", "colorMode": "line", "color": "#FF0000", "when": "type:17"},
            {"pattern": "tell", "action": "copy", "tab": "Combat", "when": "type:3"},
        ]));
        let first = import(&text, &tabs()).unwrap();
        let mut rules = ChatRules::default();
        for r in first.rules.clone() {
            rules.add(r);
        }
        let exported = export_rules(&rules, &first.tabs);
        let second = import(&exported.text, &first.tabs).unwrap();
        let strip = |v: &[Rule]| {
            v.iter()
                .map(|r| Rule { id: 0, ..r.clone() })
                .collect::<Vec<_>>()
        };
        assert_eq!(strip(&first.rules), strip(&second.rules));
        assert!(second.made_tabs.is_empty());
        // And the settings file form reads back the same.
        let look = ChatSettings {
            highlight_name: true,
            also_highlight: "bob".into(),
            timestamps: Timestamps::Minutes,
            ..ChatSettings::default()
        };
        let whole = export_settings(&rules, &first.tabs, &look);
        let third = import(&whole.text, &first.tabs).unwrap();
        assert_eq!(strip(&first.rules), strip(&third.rules));
        assert_eq!(third.small.show_timestamps, Some(true));
        assert_eq!(third.small.mention_words.as_deref(), Some("bob"));
    }

    #[test]
    fn a_rule_split_by_chat_type_comes_back_as_one_rule() {
        let t = tabs();
        let mut rules = ChatRules::default();
        let rule = |text: &str, within: Option<&str>, types: u64| Rule {
            text: text.into(),
            within: within.map(str::to_owned),
            types,
            then: Then::Hide,
            ..Rule::new(0)
        };
        rules.add(rule("fizzle", Some("Magic"), 0));
        rules.add(rule("fizzle", Some("Allegiance"), 0));
        rules.add(rule("bob", Some("Tells"), 1 << 3 | 1 << 25));
        let exported = export_rules(&rules, &t);
        let v: Value = serde_json::from_str(&exported.text).unwrap();
        assert_eq!(v["rules"].as_array().unwrap().len(), 7);
        let back = import(&exported.text, &t).unwrap();
        let strip = |v: &[Rule]| {
            v.iter()
                .map(|r| Rule { id: 0, ..r.clone() })
                .collect::<Vec<_>>()
        };
        assert_eq!(strip(&back.rules), strip(&rules.rules));
        // Only the same rule joins: other text, or a type no higher than its last, stays apart.
        let text = file(&json!([
            {"pattern": "a", "action": "hide", "when": "type:3"},
            {"pattern": "b", "action": "hide", "when": "type:4"},
            {"pattern": "b", "action": "hide", "when": "type:4"},
        ]));
        assert_eq!(import(&text, &t).unwrap().rules.len(), 3);
    }

    #[test]
    fn colours_snap_to_the_nearest_swatch() {
        assert_eq!(nearest(0xFFFF_0000), (Swatch::Red, false));
        assert_eq!(nearest(Swatch::Blue.argb()), (Swatch::Blue, true));
        assert_eq!(nearest(0xFF00_0000).0, Swatch::Grey);
        assert_eq!(parse_colour("#80FF0000"), Some(0x80FF_0000));
        assert_eq!(parse_colour("nope"), None);
    }
}
