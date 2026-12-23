//! RynthAi's `AfFileParser`: `.af` text into rules and embedded routes, step for step, so a meta
//! reads into what RynthAi reads it into, its slips included. One follows the runner's reader:
//! a Create View whose XML runs over several lines keeps them all, so a save loses no view.

use super::{ci_eq, clean_nav_name, Act, Cond, LoadedMeta, MetaRule, Navs};
use crate::automation::files::metaf::whole_lines;
use crate::automation::files::nav::dotnet_number;

/// The name the writer gives an Embedded Nav Route with no route; read back as none.
pub const EMPTY_NAV: &str = "empty";

/// How deep conditions may nest. A meta's rules nest a few levels.
const MAX_DEPTH: usize = 64;

/// `text` read as RynthAi reads a `.af`.
#[must_use]
pub fn read(text: &str) -> LoadedMeta {
    let text = text.trim_start_matches('\u{feff}');
    let norm = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = whole_lines(&norm).into_iter().map(|(_, l)| l).collect();
    let mut out = LoadedMeta::default();
    let mut idx = 0;
    while idx < lines.len() {
        let trimmed = lines[idx].trim_start();
        if trimmed.trim().is_empty() || trimmed.starts_with("~~") {
            idx += 1;
            continue;
        }
        if trimmed.starts_with("STATE:") {
            out.declared_states.push(brace(lines[idx]).0);
            parse_state(&lines, &mut idx, &mut out);
        } else if trimmed.starts_with("NAVDATA:") {
            parse_nav_data(&lines, &mut idx, &mut out.navs);
        } else if trimmed.starts_with("NAV:") {
            parse_nav_section(&lines, &mut idx, &mut out.navs);
        } else {
            idx += 1;
        }
    }
    prune_navs(&mut out.rules, &mut out.navs);
    out
}

fn blank_or_comment(t: &str) -> bool {
    t.trim().is_empty() || t.starts_with("~~")
}

fn tabs(line: &str) -> usize {
    line.chars().take_while(|c| *c == '\t').count()
}

fn parse_state(lines: &[&str], idx: &mut usize, out: &mut LoadedMeta) {
    let state = brace(lines[*idx]).0;
    *idx += 1;
    let mut disabled = false;
    let mut name = String::new();
    while *idx < lines.len() {
        let trimmed = lines[*idx].trim_start();
        if trimmed == "~~ }" || trimmed.starts_with("STATE:") || trimmed.starts_with("NAV:") {
            if trimmed == "~~ }" {
                *idx += 1;
            }
            return;
        }
        if blank_or_comment(trimmed) {
            if ci_eq(trimmed, "~~ @disabled") {
                disabled = true;
            } else if let Some(n) = rule_name(trimmed) {
                name = n;
            }
            *idx += 1;
            continue;
        }
        if trimmed.starts_with("IF:") {
            let mut rule = MetaRule {
                state: state.clone(),
                enabled: !disabled,
                name: std::mem::take(&mut name),
                ..MetaRule::default()
            };
            disabled = false;
            let indent = tabs(lines[*idx]);
            let before = out.warnings.len();
            parse_if(lines, idx, &mut rule, indent, &mut out.warnings);
            // Each word that did not read names its rule by its place in the state.
            let nth = 1 + out.rules.iter().filter(|r| r.state == state).count();
            for w in &mut out.warnings[before..] {
                *w = format!("Rule {nth} of state {state} has {w}.");
            }
            out.rules.push(rule);
        } else {
            *idx += 1;
        }
    }
}

/// "~~ @name Rebuff when low": the name. "~~ @names" and an empty "~~ @name" are comments.
#[must_use]
pub fn rule_name(trimmed: &str) -> Option<String> {
    const MARK: &str = "~~ @name";
    if !ci_eq(trimmed.get(..MARK.len())?, MARK) {
        return None;
    }
    let rest = &trimmed[MARK.len()..];
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let n = rest.trim();
    (!n.is_empty()).then(|| n.to_owned())
}

/// The rule the indented condition lines under `rule` go into: an All or Any, a bare Not, or
/// the All or Any a one-line Not holds.
fn child_box(rule: &mut MetaRule) -> Option<&mut MetaRule> {
    let mut r = rule;
    while r.condition == Cond::Not && r.children.len() == 1 {
        r = &mut r.children[0];
    }
    r.condition.is_group().then_some(r)
}

fn is_box(rule: &MetaRule) -> bool {
    let mut r = rule;
    while r.condition == Cond::Not && r.children.len() == 1 {
        r = &r.children[0];
    }
    r.condition.is_group()
}

fn parse_if(
    lines: &[&str],
    idx: &mut usize,
    rule: &mut MetaRule,
    if_indent: usize,
    warn: &mut Vec<String>,
) {
    let after = strip_prefix(lines[*idx].trim_start(), "IF:");
    condition_line(&after, rule, warn, 0);
    *idx += 1;
    let state = rule.state.clone();
    if is_box(rule) {
        while *idx < lines.len() {
            let trimmed = lines[*idx].trim_start();
            if blank_or_comment(trimmed) {
                if trimmed == "~~ }" {
                    break;
                }
                *idx += 1;
                continue;
            }
            let indent = tabs(lines[*idx]);
            if trimmed.starts_with("DO:") && indent <= if_indent + 1 {
                break;
            }
            if trimmed.starts_with("IF:") && indent <= if_indent {
                break;
            }
            if trimmed.starts_with("STATE:") || trimmed.starts_with("NAV:") {
                break;
            }
            let mut child = MetaRule::in_state(&state);
            let depth = condition_line(trimmed, &mut child, warn, 1);
            *idx += 1;
            if is_box(&child) {
                let child_indent = indent;
                while *idx < lines.len() {
                    let ct = lines[*idx].trim_start();
                    if blank_or_comment(ct) {
                        if ct == "~~ }" {
                            break;
                        }
                        *idx += 1;
                        continue;
                    }
                    let ci = tabs(lines[*idx]);
                    if ci <= child_indent {
                        break;
                    }
                    if ct.starts_with("DO:")
                        || ct.starts_with("IF:")
                        || ct.starts_with("STATE:")
                        || ct.starts_with("NAV:")
                    {
                        break;
                    }
                    let mut grand = MetaRule::in_state(&state);
                    let depth = condition_line(ct, &mut grand, warn, depth + 1);
                    *idx += 1;
                    if let Some(gb) = child_box(&mut grand) {
                        nested_conditions(lines, idx, gb, ci, warn, depth);
                    }
                    if let Some(cb) = child_box(&mut child) {
                        cb.children.push(grand);
                    }
                }
            }
            if let Some(b) = child_box(rule) {
                b.children.push(child);
            }
        }
    }

    while *idx < lines.len() {
        let trimmed = lines[*idx].trim_start();
        if blank_or_comment(trimmed) {
            if trimmed == "~~ }" {
                return;
            }
            *idx += 1;
            continue;
        }
        if trimmed.starts_with("DO:") {
            let after = strip_prefix(trimmed, "DO:");
            action_line(&after, rule, warn);
            let do_indent = tabs(lines[*idx]);
            *idx += 1;
            if rule.action == Act::DoAll {
                rule.action_children = Vec::new();
                while *idx < lines.len() {
                    let ct = lines[*idx].trim_start();
                    if blank_or_comment(ct) {
                        if ct == "~~ }" {
                            break;
                        }
                        *idx += 1;
                        continue;
                    }
                    let ci = tabs(lines[*idx]);
                    if ci <= do_indent {
                        break;
                    }
                    if ct.starts_with("IF:") || ct.starts_with("STATE:") || ct.starts_with("NAV:") {
                        break;
                    }
                    let mut child = MetaRule::in_state(&state);
                    action_line(ct, &mut child, warn);
                    *idx += 1;
                    if child.action == Act::DoAll {
                        child.action_children = Vec::new();
                        while *idx < lines.len() {
                            let ct2 = lines[*idx].trim_start();
                            if blank_or_comment(ct2) {
                                if ct2 == "~~ }" {
                                    break;
                                }
                                *idx += 1;
                                continue;
                            }
                            let ci2 = tabs(lines[*idx]);
                            if ci2 <= ci {
                                break;
                            }
                            if ct2.starts_with("IF:")
                                || ct2.starts_with("STATE:")
                                || ct2.starts_with("NAV:")
                            {
                                break;
                            }
                            let mut grand = MetaRule::in_state(&state);
                            action_line(ct2, &mut grand, warn);
                            *idx += 1;
                            child.action_children.push(grand);
                        }
                    }
                    rule.action_children.push(child);
                }
            }
            return;
        }
        if trimmed.starts_with("IF:")
            || trimmed.starts_with("STATE:")
            || trimmed.starts_with("NAV:")
        {
            return;
        }
        *idx += 1;
    }
}

fn nested_conditions(
    lines: &[&str],
    idx: &mut usize,
    parent: &mut MetaRule,
    parent_indent: usize,
    warn: &mut Vec<String>,
    depth: usize,
) {
    while *idx < lines.len() {
        let ct = lines[*idx].trim_start();
        if blank_or_comment(ct) {
            if ct == "~~ }" {
                break;
            }
            *idx += 1;
            continue;
        }
        let ci = tabs(lines[*idx]);
        if ci <= parent_indent {
            break;
        }
        if ct.starts_with("DO:")
            || ct.starts_with("IF:")
            || ct.starts_with("STATE:")
            || ct.starts_with("NAV:")
        {
            break;
        }
        let mut child = MetaRule::in_state(&parent.state);
        let depth = condition_line(ct, &mut child, warn, depth + 1);
        *idx += 1;
        if let Some(b) = child_box(&mut child) {
            nested_conditions(lines, idx, b, ci, warn, depth);
        }
        parent.children.push(child);
    }
}

/// The line without a `~~` comment after it, unless the `~~` is inside braces; then its keyword
/// and the rest.
fn split_keyword(text: &str) -> (String, String) {
    let mut text = text.trim().to_owned();
    if let Some(at) = text.find("~~").filter(|a| *a > 0) {
        let depth: i32 = text[..at]
            .chars()
            .map(|c| match c {
                '{' => 1,
                '}' => -1,
                _ => 0,
            })
            .sum();
        if depth == 0 {
            text = text[..at].trim_end().to_owned();
        }
    }
    let space = text.find(' ');
    let brace = text.find('{');
    let mut end = text.len();
    match (space, brace) {
        (Some(s), b) if s > 0 && b.is_none_or(|b| s < b) => end = s,
        (_, Some(b)) if b > 0 => end = b,
        _ => {}
    }
    let keyword = text[..end].trim().to_owned();
    let rest = text[end..].trim().to_owned();
    (keyword, rest)
}

/// Reads the condition on a line `depth` conditions deep; how deep the last Not on it goes.
fn condition_line(text: &str, rule: &mut MetaRule, warn: &mut Vec<String>, depth: usize) -> usize {
    if depth > MAX_DEPTH {
        rule.condition = Cond::Never;
        warn.push(format!(
            "a condition nested more than {MAX_DEPTH} deep, which never matches"
        ));
        return depth;
    }
    let (keyword, rest) = split_keyword(text);
    let Some(cond) = Cond::of_keyword(&keyword) else {
        rule.condition = Cond::Never;
        warn.push(format!(
            "the unknown condition word '{keyword}', which never matches"
        ));
        return depth;
    };
    rule.condition = cond;
    if cond == Cond::Not {
        if !rest.is_empty() {
            let mut operand = MetaRule::in_state(&rule.state);
            let deepest = condition_line(&rest, &mut operand, warn, depth + 1);
            rule.children = vec![operand];
            return deepest;
        }
        return depth;
    }
    match cond {
        // Text with no braces round it is the rest of the line, as the runner reads it.
        Cond::ChatMessage | Cond::Expression if !rest.starts_with('{') => {
            rule.condition_data = rest;
        }
        Cond::ChatMessage | Cond::Expression => rule.condition_data = brace(&rest).0,
        Cond::ChatCapture => {
            let (pattern, end) = brace(&rest);
            rule.condition_data = pattern;
            let r1 = if end > 0 && end < rest.len() {
                rest[end..].trim()
            } else {
                ""
            };
            rule.chat_colors = if r1.starts_with('{') {
                brace(r1).0.trim().to_owned()
            } else {
                String::new()
            };
        }
        Cond::ItemCountLe | Cond::ItemCountGe => {
            let (count, name) = bare_and_brace(&rest);
            rule.condition_data = format!("{name},{count}");
        }
        Cond::MobsByName => {
            let (bare, name) = bare_and_brace(&rest);
            let bp: Vec<&str> = bare.split(' ').filter(|s| !s.is_empty()).collect();
            let count = bp.first().copied().unwrap_or("0");
            let dist = bp.get(1).copied().unwrap_or("0");
            rule.condition_data = format!("{name},{dist},{count}");
        }
        Cond::MobsByPriority => {
            let bp: Vec<&str> = rest.split([' ', '\t']).filter(|s| !s.is_empty()).collect();
            rule.condition_data = format!(
                "{},{}",
                bp.first().copied().unwrap_or("0"),
                bp.get(1).copied().unwrap_or("0")
            );
        }
        Cond::SpellTimeGe | Cond::SpellTimeLe => {
            let bp: Vec<&str> = rest.split([' ', '\t']).filter(|s| !s.is_empty()).collect();
            rule.condition_data = format!(
                "{},{}",
                bp.first().copied().unwrap_or("0"),
                bp.get(1).copied().unwrap_or("0")
            );
        }
        Cond::PackSlotsLe
        | Cond::SecondsInStateGe
        | Cond::SecondsInStatePGe
        | Cond::BurdenGe
        | Cond::RouteDistGe
        | Cond::NoMobsWithin
        | Cond::LandblockEq
        | Cond::LandcellEq
        | Cond::HealthLe
        | Cond::HealthPercentGe
        | Cond::ManaLe
        | Cond::ManaPercentGe
        | Cond::StaminaLe
        | Cond::VitaeGe
        | Cond::NoKillsInMinutes => rule.condition_data = bare_or_brace(&rest),
        _ => {}
    }
    depth
}

fn action_line(text: &str, rule: &mut MetaRule, warn: &mut Vec<String>) {
    let (keyword, rest) = split_keyword(text);
    let Some(act) = Act::of_keyword(&keyword) else {
        rule.action = Act::None;
        warn.push(format!(
            "the unknown action word '{keyword}', which does nothing"
        ));
        return;
    };
    rule.action = act;
    let two = |rest: &str| {
        let (a, e1) = brace(rest);
        let r1 = if e1 < rest.len() {
            rest[e1..].trim()
        } else {
            ""
        };
        (a, r1.to_owned())
    };
    match act {
        Act::CallState => {
            let (a, r1) = two(&rest);
            rule.action_data = a;
            rule.call_return_state = if r1.starts_with('{') {
                brace(&r1).0
            } else {
                String::new()
            };
        }
        Act::SetState | Act::Chat | Act::Expression | Act::ChatExpression | Act::DestroyView => {
            rule.action_data = brace(&rest).0;
        }
        Act::EmbedNav => {
            let name = rest.find('{').map_or(rest.as_str(), |b| &rest[..b]);
            rule.action_data = clean_nav_name(name);
        }
        Act::SetWatchdog => {
            let (bare, state) = bare_and_brace(&rest);
            let bp: Vec<&str> = bare.split(' ').filter(|s| !s.is_empty()).collect();
            rule.action_data = format!(
                "{state};{};{}",
                bp.first().copied().unwrap_or("10"),
                bp.get(1).copied().unwrap_or("60")
            );
        }
        Act::SetOption => {
            let (option, r1) = two(&rest);
            rule.action_data = format!("{option};{}", brace(&r1).0);
        }
        Act::GetOption => {
            let (option, r1) = two(&rest);
            rule.action_data = format!("{};{option}", brace(&r1).0);
        }
        Act::CreateView => {
            let (name, r1) = two(&rest);
            rule.action_data = format!("{name};{}", brace(&r1).0);
        }
        _ => {}
    }
}

fn strip_prefix(text: &str, prefix: &str) -> String {
    let t = text.trim();
    let t = t.strip_prefix(prefix).unwrap_or(t);
    t.trim_start_matches(['\t', ' ']).to_owned()
}

/// The bare words before the first brace, and what the braces hold.
fn bare_and_brace(text: &str) -> (String, String) {
    match text.find('{') {
        None => (text.trim().to_owned(), String::new()),
        Some(b) => (text[..b].trim().to_owned(), brace(&text[b..]).0),
    }
}

/// What braces hold, or the first word when there are none.
fn bare_or_brace(text: &str) -> String {
    let t = text.trim();
    if t.starts_with('{') {
        return brace(t).0;
    }
    match t.find(' ') {
        Some(s) if s > 0 => t[..s].trim().to_owned(),
        _ => t.to_owned(),
    }
}

/// What the first brace group holds, and where the text after it starts; text with no brace is
/// itself, trimmed, ending at 0.
fn brace(text: &str) -> (String, usize) {
    let Some(start) = text.find('{') else {
        return (text.trim().to_owned(), 0);
    };
    let mut depth = 0;
    for (i, c) in text.char_indices().skip_while(|(i, _)| *i < start) {
        if c == '{' {
            depth += 1;
        } else if c == '}' {
            depth -= 1;
            if depth == 0 {
                return (text[start + 1..i].to_owned(), i + 1);
            }
        }
    }
    (text[start + 1..].to_owned(), text.len())
}

fn parse_nav_data(lines: &[&str], idx: &mut usize, navs: &mut Navs) {
    let mut body = strip_prefix(lines[*idx].trim_start(), "NAVDATA:");
    if let Some(c) = body.find("~~") {
        body = body[..c].trim_end().to_owned();
    }
    let sp = body.rfind(' ').filter(|s| *s > 0);
    let name = sp.map_or(body.trim(), |s| body[..s].trim()).to_owned();
    let count: usize = sp
        .and_then(|s| body[s + 1..].trim().parse::<i32>().ok())
        .map_or(0, |c| usize::try_from(c).unwrap_or(0));
    *idx += 1;
    let mut nav = Vec::new();
    while nav.len() < count && *idx < lines.len() {
        nav.push(lines[*idx].to_owned());
        *idx += 1;
    }
    if *idx < lines.len() && lines[*idx].trim() == "~~ }" {
        *idx += 1;
    }
    let name = clean_nav_name(&name);
    if !name.is_empty() && nav.len() >= 3 {
        navs.set(&name, nav);
    }
}

fn parse_nav_section(lines: &[&str], idx: &mut usize, navs: &mut Navs) {
    let mut after = strip_prefix(lines[*idx].trim_start(), "NAV:");
    if let Some(c) = after.find("~~").filter(|c| *c > 0) {
        after = after[..c].trim_end().to_owned();
    }
    let parts: Vec<&str> = after.trim().split(' ').filter(|s| !s.is_empty()).collect();
    let name = clean_nav_name(parts.first().copied().unwrap_or(""));
    let kind = parts.get(1).copied().unwrap_or("circular");
    *idx += 1;
    let route_type = match kind.to_lowercase().as_str() {
        "linear" => 2,
        "follow" => 3,
        "once" => 4,
        _ => 1,
    };
    let mut points = Vec::new();
    while *idx < lines.len() {
        let t = lines[*idx].trim_start();
        if t == "~~ }" || t.starts_with("STATE:") || t.starts_with("NAV:") {
            if t == "~~ }" {
                *idx += 1;
            }
            break;
        }
        if !blank_or_comment(t) {
            points.push(t.to_owned());
        }
        *idx += 1;
    }
    let mut out: Vec<String> = Vec::new();
    let s = |x: &str| x.to_owned();
    for p in &points {
        let tk = nav_tokens(p);
        let Some(kind) = tk.first() else { continue };
        match kind.as_str() {
            "pnt" if tk.len() >= 4 => {
                out.extend([s("0"), tk[1].clone(), tk[2].clone(), tk[3].clone(), s("0")]);
            }
            "rcl" if tk.len() >= 4 => {
                out.extend([s("2"), tk[1].clone(), tk[2].clone(), tk[3].clone(), s("0")]);
                let name = tk.get(4).map_or("", String::as_str);
                out.push(recall_spell(name).to_string());
            }
            "pau" if tk.len() >= 5 => {
                out.extend([s("3"), tk[1].clone(), tk[2].clone(), tk[3].clone(), s("0")]);
                out.push(dotnet_int(tk[4].trim().parse::<f64>().unwrap_or(0.0)).to_string());
            }
            "pau" if tk.len() >= 2 => {
                out.extend([s("3"), s("0"), s("0"), s("0"), s("0")]);
                let secs = tk[1].trim().parse::<f64>().unwrap_or(0.0);
                out.push(dotnet_int(secs * 1000.0).to_string());
            }
            "cht" if tk.len() >= 5 => {
                out.extend([s("4"), tk[1].clone(), tk[2].clone(), tk[3].clone(), s("0")]);
                out.push(tk[4].clone());
            }
            "ptl" | "tlk" if tk.len() >= 8 => {
                out.extend([s("6"), tk[1].clone(), tk[2].clone(), tk[3].clone(), s("0")]);
                let target = if tk.len() >= 9 { &tk[8] } else { &tk[7] };
                let class = tk[7]
                    .parse::<i32>()
                    .unwrap_or(if kind == "tlk" { 37 } else { 14 });
                out.extend([target.clone(), class.to_string(), s("False")]);
                out.extend([tk[4].clone(), tk[5].clone(), tk[6].clone()]);
            }
            "tlk" if tk.len() >= 5 => {
                out.extend([s("6"), tk[1].clone(), tk[2].clone(), tk[3].clone(), s("0")]);
                out.push(tk.get(5).cloned().unwrap_or_else(|| s("NPC")));
                out.extend([
                    s("37"),
                    s("False"),
                    tk[1].clone(),
                    tk[2].clone(),
                    tk[3].clone(),
                ]);
            }
            "vnd" if tk.len() >= 5 => {
                out.extend([s("6"), tk[1].clone(), tk[2].clone(), tk[3].clone(), s("0")]);
                out.push(tk.get(5).cloned().unwrap_or_else(|| s("Vendor")));
                out.extend([
                    s("12"),
                    s("False"),
                    tk[1].clone(),
                    tk[2].clone(),
                    tk[3].clone(),
                ]);
            }
            _ => {}
        }
    }
    let mut nav = vec![s("uTank2 NAV 1.2"), route_type.to_string()];
    nav.push(count_points(&out).to_string());
    nav.extend(out);
    if !name.is_empty() {
        navs.set(&name, nav);
    }
}

/// `(int)d` as .NET casts it, saturating.
#[allow(clippy::cast_possible_truncation)]
fn dotnet_int(d: f64) -> i32 {
    d as i32 // LINT-OK: .NET's cast.
}

/// The lines after a point's type, place and flag, for each type RynthAi knows
/// (`NavRouteParser.TrailerLineCount`); `None` for a type it does not.
#[must_use]
pub const fn trailer_lines(kind: i32) -> Option<usize> {
    match kind {
        9 => Some(3),
        2..=4 => Some(1),
        5 => Some(2),
        6 | 7 => Some(6),
        0 | 8 => Some(0),
        _ => None,
    }
}

fn count_points(lines: &[String]) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < lines.len() {
        let Ok(kind) = lines[i].trim().parse::<i32>() else {
            break;
        };
        let Some(trailer) = trailer_lines(kind) else {
            break;
        };
        n += 1;
        i += 5 + trailer;
    }
    n
}

/// Words of a route point's line, a brace group being one word.
fn nav_tokens(line: &str) -> Vec<String> {
    let b: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && (b[i] == ' ' || b[i] == '\t') {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        if b[i] == '{' {
            let mut depth = 0;
            let start = i + 1;
            while i < b.len() {
                if b[i] == '{' {
                    depth += 1;
                } else if b[i] == '}' {
                    depth -= 1;
                    if depth == 0 {
                        i += 1;
                        break;
                    }
                }
                i += 1;
            }
            let end = i.saturating_sub(1).max(start);
            out.push(b[start..end.min(b.len())].iter().collect());
        } else {
            let start = i;
            while i < b.len() && b[i] != ' ' && b[i] != '\t' && b[i] != '{' {
                i += 1;
            }
            out.push(b[start..i].iter().collect());
        }
    }
    out
}

fn recall_spell(name: &str) -> u32 {
    match name.to_lowercase().as_str() {
        "recall aphus lassel" | "aphus lassel recall" => 2931,
        "lifestone recall" | "lifestone" | "lifestone sending" | "lifestone tie" => 1635,
        "primary portal recall" | "primary portal" => 48,
        "secondary portal recall" | "secondary portal" => 2647,
        "portal recall" => 2645,
        "recall the sanctuary" | "sanctuary recall" => 2023,
        "call of the mhoire forge" | "mhoire forge" => 4213,
        "glenden wood recall" | "glenden wood" => 3865,
        "aerlinthe recall" | "aerlinthe" => 2041,
        "colosseum recall" | "colosseum" => 4084,
        "facility hub recall" | "facility hub" => 5541,
        "gear knight recall" | "gear knight" => 5542,
        "neftet recall" | "neftet" => 5543,
        "rynthid recall" | "rynthid" => 6321,
        "viridian rise recall" | "viridian rise" => 6322,
        _ => 0,
    }
}

/// Drops routes with no points and clears the Embedded Nav Route actions that named them; the
/// writer's "empty" stands for no route unless the meta has a route of that name.
fn prune_navs(rules: &mut [MetaRule], navs: &mut Navs) {
    if navs.is_empty() {
        return;
    }
    if navs.get(EMPTY_NAV).is_none() {
        clear_placeholders(rules);
    }
    let gone: Vec<String> = navs
        .0
        .iter()
        .filter(|(_, v)| v.len() <= 3 || v[2] == "0")
        .map(|(k, _)| k.clone())
        .collect();
    for k in &gone {
        navs.remove(k);
    }
    if !gone.is_empty() {
        clear_empty(rules, &gone);
    }
}

fn clear_placeholders(rules: &mut [MetaRule]) {
    for r in rules {
        if r.action == Act::EmbedNav && r.action_data == EMPTY_NAV {
            r.action_data.clear();
        }
        clear_placeholders(&mut r.action_children);
    }
}

fn clear_empty(rules: &mut [MetaRule], gone: &[String]) {
    for r in rules {
        if r.action == Act::EmbedNav
            && !r.action_data.is_empty()
            && gone.iter().any(|g| ci_eq(g, &r.action_data))
        {
            r.action_data.clear();
        }
        clear_empty(&mut r.action_children, gone);
    }
}

/// A number as RynthAi writes one it read as a double.
#[must_use]
pub fn number(d: f64) -> String {
    dotnet_number(d)
}
