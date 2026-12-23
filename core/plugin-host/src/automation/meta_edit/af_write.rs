//! RynthAi's `AfFileWriter`: rules and embedded routes into `.af` text, byte for byte as RynthAi
//! writes it (Windows line ends, states in .NET's string order, the routes the rules name as
//! `NAVDATA` blocks after them).

use super::af_read::EMPTY_NAV;
use super::{ci_eq, clean_nav_name, culture_order, route_names, Act, Cond, MetaRule, Navs};

const NL: &str = "\r\n";

/// The state a blank meta has.
pub const BLANK_STATE: &str = "Default";

/// A blank meta: one state, Default, with no rules.
#[must_use]
pub fn blank_meta_text() -> String {
    format!("STATE: {{{BLANK_STATE}}} ~~ {{{NL}~~ }}{NL}")
}

/// The rules and the routes they name, as RynthAi writes a `.af`.
#[must_use]
pub fn write(rules: &[MetaRule], navs: &Navs) -> String {
    let mut groups: Vec<(&str, Vec<&MetaRule>)> = Vec::new();
    for r in rules {
        match groups.iter_mut().find(|(k, _)| *k == r.state) {
            Some(g) => g.1.push(r),
            None => groups.push((&r.state, vec![r])),
        }
    }
    if groups.is_empty() {
        return blank_meta_text();
    }
    groups.sort_by(|a, b| culture_order(a.0, b.0));
    let mut w = String::new();
    for (state, rs) in &groups {
        w += &format!("STATE: {{{state}}} ~~ {{{NL}");
        for r in rs {
            write_rule(&mut w, r);
        }
        w += &format!("~~ }}{NL}");
    }
    for name in route_names(rules) {
        if let Some(lines) = navs.get(&name) {
            nav_section(&mut w, &name, lines);
        } else if let Some((_, lines)) = navs
            .0
            .iter()
            .find(|(k, _)| ci_eq(&clean_nav_name(k), &name))
        {
            nav_section(&mut w, &name, lines);
        }
    }
    w
}

/// A rule's name on one line.
#[must_use]
pub fn one_line(text: &str) -> String {
    text.replace(['\r', '\n', '\t'], " ").trim().to_owned()
}

fn write_rule(w: &mut String, r: &MetaRule) {
    let name = one_line(&r.name);
    if !name.is_empty() {
        *w += &format!("\t~~ @name {name}{NL}");
    }
    if !r.enabled {
        *w += &format!("\t~~ @disabled{NL}");
    }
    *w += "\tIF:\t";
    condition(w, r, "\t\t\t\t");
    *w += NL;
    *w += "\t\tDO:\t";
    action(w, r, "\t\t\t\t\t");
    *w += NL;
}

/// Whether each brace in `text` is closed, so it can stand in a brace group.
fn closed(text: &str) -> bool {
    let mut depth = 0i32;
    text.bytes().all(|b| {
        depth += i32::from(b == b'{') - i32::from(b == b'}');
        depth >= 0
    }) && depth == 0
}

fn part<'a>(parts: &[&'a str], i: usize, or: &'a str) -> &'a str {
    parts.get(i).copied().unwrap_or(or)
}

fn condition(w: &mut String, r: &MetaRule, indent: &str) {
    let kw = r.condition.keyword();
    if r.condition == Cond::Not && r.children.len() == 1 {
        *w += kw;
        w.push(' ');
        condition(w, &r.children[0], indent);
        return;
    }
    if r.condition.is_group() {
        *w += kw;
        let deeper = format!("{indent}\t");
        for c in &r.children {
            *w += NL;
            *w += indent;
            condition(w, c, &deeper);
        }
        return;
    }
    let data = r.condition_data.as_str();
    // A name may hold commas itself: what follows it is counted from the end.
    let named = match r.condition {
        Cond::ItemCountLe | Cond::ItemCountGe => 2,
        Cond::MobsByName => 3,
        _ => usize::MAX,
    };
    let mut parts: Vec<&str> = data.rsplitn(named, ',').collect();
    parts.reverse();
    match r.condition {
        // Spaces at the ends of the text are part of it, and braces or a comment mark in it are
        // read as text only inside braces.
        Cond::ChatMessage | Cond::Expression
            if closed(data)
                && (data != data.trim() || data.contains(['{', '}']) || data.contains("~~")) =>
        {
            *w += &format!("{kw} {{{data}}}");
        }
        Cond::ChatMessage
        | Cond::Expression
        | Cond::PackSlotsLe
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
        | Cond::NoKillsInMinutes => *w += &format!("{kw} {data}"),
        Cond::ChatCapture => *w += &format!("{kw} {{{data}}} {{{}}}", r.chat_colors),
        Cond::ItemCountLe | Cond::ItemCountGe => {
            *w += &format!("{kw} {} {{{}}}", part(&parts, 1, "0"), part(&parts, 0, ""));
        }
        Cond::MobsByName => {
            *w += &format!(
                "{kw} {} {} {{{}}}",
                part(&parts, 2, "0"),
                part(&parts, 1, "0"),
                part(&parts, 0, "")
            );
        }
        Cond::MobsByPriority | Cond::SpellTimeGe | Cond::SpellTimeLe => {
            *w += &format!("{kw} {} {}", part(&parts, 0, "0"), part(&parts, 1, "0"));
        }
        _ => *w += kw,
    }
}

fn action(w: &mut String, r: &MetaRule, indent: &str) {
    let kw = r.action.keyword();
    if r.action == Act::DoAll {
        *w += kw;
        let deeper = format!("{indent}\t");
        for c in &r.action_children {
            *w += NL;
            *w += indent;
            action(w, c, &deeper);
        }
        return;
    }
    let data = r.action_data.as_str();
    let parts: Vec<&str> = data.split(';').collect();
    match r.action {
        Act::SetState | Act::Chat | Act::Expression | Act::ChatExpression | Act::DestroyView => {
            *w += &format!("{kw} {{{data}}}");
        }
        Act::CallState => {
            let ret = if r.call_return_state.is_empty() {
                &r.state
            } else {
                &r.call_return_state
            };
            *w += &format!("{kw} {{{data}}} {{{ret}}}");
        }
        Act::EmbedNav => {
            let name = if data.is_empty() { EMPTY_NAV } else { parts[0] };
            *w += &format!("{kw} {name} {{[none]}}");
        }
        Act::SetWatchdog => {
            *w += &format!(
                "{kw} {} {} {{{}}}",
                part(&parts, 1, "10"),
                part(&parts, 2, "60"),
                part(&parts, 0, "Default")
            );
        }
        Act::SetOption => {
            let (option, value) = data.split_once(';').unwrap_or((data, ""));
            *w += &format!("{kw} {{{option}}} {{{value}}}");
        }
        Act::GetOption => {
            let (variable, option) = data.split_once(';').unwrap_or((data, ""));
            *w += &format!("{kw} {{{option}}} {{{variable}}}");
        }
        Act::CreateView => {
            let (name, xml) = data.split_once(';').unwrap_or((data, ""));
            *w += &format!("{kw} {{{name}}} {{{xml}}}");
        }
        _ => *w += kw,
    }
}

fn nav_section(w: &mut String, name: &str, lines: &[String]) {
    if lines.len() < 3 {
        return;
    }
    *w += &format!("NAVDATA: {name} {} ~~ {{{NL}", lines.len());
    for l in lines {
        *w += l;
        *w += NL;
    }
    *w += &format!("~~ }}{NL}");
}
