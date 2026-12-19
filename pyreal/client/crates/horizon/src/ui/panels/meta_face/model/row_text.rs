//! How the Meta panel's rule list reads a rule, RynthCore's `MetaRowText`. Words are in one tone,
//! the values typed in another, state names in the state heads' tone, and a problem such as an empty
//! chat command or a Set State to a missing state in the warning tone.
//!
//! ```text
//!   Count  Prismatic Taper ≤ 50
//!   Expr  getcharintprop[25]<30
//!   and not Spell 512 ≥ 305 s left       an All of two, a line each joined by "and"
//!   /vt opt set enablecombat true        a Do All, a line for each action in order
//!   → ReBuff
//! ```
//!
//! The full form is a list of lines, with a nested All or Any indented under an "all of" or "any of"
//! line. The compact form is one line, "a and (b or c)", with the actions joined by " · ". An All or
//! Any of one condition reads as that condition, as RynthAi runs it. The drawing code turns the tones
//! into colours.

use std::fmt;

use super::dto::MetaRuleDto;
use super::{same_ignoring_case, upper_invariant};

/// What a piece of rule text is, for its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MetaTone {
    /// Words such as "Count", "Spell" and "s left".
    Label,
    /// What was typed, an item name or a number or a chat command.
    Value,
    /// A state name, in Set or Call Meta State and the Watchdog.
    State,
    /// An expression or a regex.
    Code,
    /// "and", "or" and "not".
    Join,
    /// Never, None and "(nothing)".
    Dim,
    /// Something that won't work as written, such as "(empty)" or a missing state.
    Warn,
}

/// A piece of rule text in one tone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MetaSeg {
    pub(crate) text: String,
    pub(crate) tone: MetaTone,
}

impl MetaSeg {
    #[must_use]
    pub(crate) fn new(text: impl Into<String>, tone: MetaTone) -> Self {
        Self {
            text: text.into(),
            tone,
        }
    }
}

impl fmt::Display for MetaSeg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// One line of a rule's condition or action column in the full form.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct MetaLine {
    /// How many slots in the line starts. A guide line is drawn in each.
    pub(crate) depth: usize,
    /// The line is an item of an "and" or "or" list. Its join word sits in a slot before it, so the
    /// items' text lines up whether or not they have one.
    pub(crate) slot: bool,
    /// "and" or "or" on a list's second and later items, and empty otherwise.
    pub(crate) join: String,
    pub(crate) segs: Vec<MetaSeg>,
}

impl MetaLine {
    /// The line's text with its join word.
    #[must_use]
    pub(crate) fn plain(&self) -> String {
        let mut s = String::new();
        if !self.join.is_empty() {
            s.push_str(&self.join);
            s.push(' ');
        }
        for seg in &self.segs {
            s.push_str(&seg.text);
        }
        s
    }
}

/// What the text needs from outside, the spell names and which states exist.
#[derive(Default)]
pub(crate) struct MetaTextContext<'a> {
    /// A spell's name, or none when it is unknown. The spell table may still be loading.
    pub(crate) spell_name: Option<&'a dyn Fn(u32) -> Option<String>>,
    /// The meta's states in any case. Without them the missing-state check is skipped.
    pub(crate) states: Option<&'a [String]>,
    /// Whether the meta or NavProfiles has a route of this name. When one is called Patrol, a
    /// "Patrol" route is that route and not the dungeon patrol.
    pub(crate) route_exists: Option<&'a dyn Fn(&str) -> bool>,
    /// Set when a spell id was shown as a number for want of a name.
    pub(crate) missed_spell_name: bool,
}

impl fmt::Debug for MetaTextContext<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MetaTextContext")
            .field("spell_name", &self.spell_name.is_some())
            .field("states", &self.states)
            .field("route_exists", &self.route_exists.is_some())
            .field("missed_spell_name", &self.missed_spell_name)
            .finish()
    }
}

impl MetaTextContext<'_> {
    /// Whether the meta has the state `s`, in any case. True when the states aren't known.
    #[must_use]
    pub(crate) fn state_exists(&self, s: &str) -> bool {
        self.states
            .is_none_or(|states| states.iter().any(|x| same_ignoring_case(x, s)))
    }
}

/// How a rule reads in the list.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MetaRowText;

/// The editor nests four levels, and a hand-written file could go deeper.
const MAX_LEVELS: usize = 8;

use MetaTone::{Code, Dim, Join, Label, State, Value, Warn};

impl MetaRowText {
    pub(crate) const ALL: i32 = 2;
    pub(crate) const ANY: i32 = 3;
    pub(crate) const NOT: i32 = 20;
    pub(crate) const DO_ALL: i32 = 4;

    pub(crate) const LE: &'static str = "≤";
    pub(crate) const GE: &'static str = "≥";
    pub(crate) const ARROW: &'static str = "→";
    pub(crate) const DOT: &'static str = "·";

    // Conditions.

    /// The condition column's lines. An All or Any of two or more at the top lists its conditions a
    /// line each, the second and later ones starting "and" or "or".
    #[must_use]
    pub(crate) fn condition_lines(
        rule: &MetaRuleDto,
        ctx: &mut MetaTextContext<'_>,
    ) -> Vec<MetaLine> {
        let mut lines = Vec::new();
        cond(rule, 0, false, "", None, &mut lines, ctx, 0);
        lines
    }

    /// The condition on one line, such as "a and (b or c)" or "not (a and b)".
    #[must_use]
    pub(crate) fn condition_compact(
        rule: &MetaRuleDto,
        ctx: &mut MetaTextContext<'_>,
    ) -> Vec<MetaSeg> {
        let mut segs = Vec::new();
        cond_compact(rule, &mut segs, false, ctx, 0);
        segs
    }

    /// One plain condition. An All, Any or Not reads through the condition lines.
    #[must_use]
    pub(crate) fn leaf(c: &MetaRuleDto, ctx: &mut MetaTextContext<'_>) -> Vec<MetaSeg> {
        let d = c.condition_data.trim();
        let (le, ge) = (Self::LE, Self::GE);
        match c.condition {
            0 => one("Never", Dim),
            1 => one("Always", Label),
            4 => typed("Chat matches ", d, Code),
            27 => typed("Chat captures ", d, Code),
            26 => typed("Expr ", d, Code),
            5 => typed(&format!("Free pack slots {le} "), d, Value),
            6 => seconds(&format!("In state {ge} "), d),
            21 => seconds(&format!("In state (P) {ge} "), d),
            7 => one("Character death", Label),
            8 => one("Vendor open", Label),
            9 => one("Vendor closed", Label),
            10 => item_count(d, le),
            11 => item_count(d, ge),
            12 => mobs_named(d),
            13 => priority_mobs(d),
            14 => one("Need to buff", Label),
            15 => {
                if d.is_empty() {
                    vec![
                        MetaSeg::new("No mobs within ", Label),
                        MetaSeg::new("20", Value),
                        MetaSeg::new(" (default)", Dim),
                    ]
                } else {
                    vec![
                        MetaSeg::new("No mobs within ", Label),
                        MetaSeg::new(d, Value),
                    ]
                }
            }
            16 => typed("Landblock ", &upper_invariant(d), Value),
            17 => typed("Landcell ", &upper_invariant(d), Value),
            18 => one("Entered portal space", Label),
            19 => one("Left portal space", Label),
            22 => spell_left(d, ge, ctx),
            23 => spell_left(d, le, ctx),
            24 => unit(&format!("Burden {ge} "), d, "%"),
            25 => typed(&format!("Off route {ge} "), d, Value),
            28 => one("Nav route empty", Label),
            29 => typed(&format!("Health {le} "), d, Value),
            30 => unit(&format!("Health {ge} "), d, "%"),
            31 => typed(&format!("Mana {le} "), d, Value),
            32 => unit(&format!("Mana {ge} "), d, "%"),
            33 => typed(&format!("Stamina {le} "), d, Value),
            34 => unit(&format!("Vitae {ge} "), d, "%"),
            35 => unit("No kill for ", d, " min"),
            n => {
                // A condition this engine doesn't know yet, from a newer RynthAi, shows its number and data.
                let name = format!("Condition {n}");
                if d.is_empty() {
                    one(&name, Label)
                } else {
                    vec![
                        MetaSeg::new(format!("{name} "), Label),
                        MetaSeg::new(d, Value),
                    ]
                }
            }
        }
    }

    // Actions.

    /// The action column's lines, one for each action and a Do All's in order.
    #[must_use]
    pub(crate) fn action_lines(rule: &MetaRuleDto, ctx: &mut MetaTextContext<'_>) -> Vec<MetaLine> {
        let mut lines = Vec::new();
        act(rule, &mut lines, ctx, 0);
        lines
    }

    /// The actions on one line, joined by " · ".
    #[must_use]
    pub(crate) fn action_compact(
        rule: &MetaRuleDto,
        ctx: &mut MetaTextContext<'_>,
    ) -> Vec<MetaSeg> {
        let mut segs = Vec::new();
        for line in Self::action_lines(rule, ctx) {
            if !segs.is_empty() {
                segs.push(MetaSeg::new(format!("  {}  ", Self::DOT), Dim));
            }
            segs.extend(line.segs);
        }
        segs
    }

    /// One action other than a Do All.
    #[must_use]
    pub(crate) fn action_leaf(a: &MetaRuleDto, ctx: &mut MetaTextContext<'_>) -> Vec<MetaSeg> {
        let d = a.action_data.trim();
        let arrow = Self::ARROW;
        match a.action {
            0 => {
                if d.is_empty() {
                    one("None", Dim)
                } else {
                    typed("None ", d, Value)
                }
            }
            1 => {
                // A command reads as itself, and plain text is said in chat.
                if d.is_empty() {
                    vec![MetaSeg::new("Chat ", Label), MetaSeg::new("(empty)", Warn)]
                } else if d.starts_with('/') {
                    vec![val(d)]
                } else {
                    vec![MetaSeg::new("Chat ", Label), val(d)]
                }
            }
            2 => state_ref(&format!("{arrow} "), d, ctx),
            5 => state_ref(&format!("Call {arrow} "), d, ctx),
            6 => one("Return from call", Label),
            3 => {
                let route = d.find(';').map_or(d, |semi| d[..semi].trim());
                // "Patrol" with no route of that name is RynthAi's dungeon patrol.
                if same_ignoring_case(route, "Patrol")
                    && ctx.route_exists.map(|f| f(route)) != Some(true)
                {
                    vec![
                        MetaSeg::new("Nav ", Label),
                        MetaSeg::new(route, Value),
                        MetaSeg::new(" (dungeon patrol)", Dim),
                    ]
                } else {
                    typed("Nav ", route, Value)
                }
            }
            7 => typed("Expr ", d, Code),
            8 => typed("Chat expr ", d, Code),
            9 => watchdog(d, ctx),
            10 => one("Clear watchdog", Label),
            11 => {
                // RynthAi keeps metaf's GetOpt {Option} {Variable} as "variable;option".
                match d.find(';') {
                    None => typed("Get option ", d, Value),
                    Some(semi) => vec![
                        MetaSeg::new("Get option ", Label),
                        val(d[semi + 1..].trim()),
                        MetaSeg::new(format!(" {arrow} "), Label),
                        MetaSeg::new(d[..semi].trim(), Code),
                    ],
                }
            }
            12 => match d.find(';') {
                None => typed("Set option ", d, Value),
                Some(semi) => vec![
                    MetaSeg::new("Set ", Label),
                    val(d[..semi].trim()),
                    MetaSeg::new(" = ", Label),
                    val(d[semi + 1..].trim()),
                ],
            },
            13 => typed(
                "Create view ",
                d.find(';').map_or(d, |semi| d[..semi].trim()),
                Value,
            ),
            14 => typed("Destroy view ", d, Value),
            15 => one("Destroy all views", Label),
            n => {
                let name = format!("Action {n}");
                if d.is_empty() {
                    one(&name, Label)
                } else {
                    vec![
                        MetaSeg::new(format!("{name} "), Label),
                        MetaSeg::new(d, Value),
                    ]
                }
            }
        }
    }

    // Helpers.

    /// The text of segments, for search and tips.
    #[must_use]
    pub(crate) fn plain(segs: &[MetaSeg]) -> String {
        segs.iter().map(|s| s.text.as_str()).collect()
    }
}

/// The lines of `c`. The depth, slot and join place its first line, and an item of the parent's
/// list gets the slot. The lead goes before its text on that line, such as "not ".
#[allow(clippy::too_many_arguments)]
fn cond(
    c: &MetaRuleDto,
    depth: usize,
    slot: bool,
    join: &str,
    lead: Option<&[MetaSeg]>,
    lines: &mut Vec<MetaLine>,
    ctx: &mut MetaTextContext<'_>,
    level: usize,
) {
    if level > MAX_LEVELS {
        lines.push(line(depth, slot, join, lead, vec![MetaSeg::new("…", Dim)]));
        return;
    }
    if c.condition == MetaRowText::ALL || c.condition == MetaRowText::ANY {
        let kids = &c.children;
        let what = if c.condition == MetaRowText::ALL {
            "all of"
        } else {
            "any of"
        };
        if kids.is_empty() {
            lines.push(line(
                depth,
                slot,
                join,
                lead,
                vec![MetaSeg::new(what, Label), MetaSeg::new(" (nothing)", Warn)],
            ));
            return;
        }
        if kids.len() == 1 {
            // The same as the one condition.
            cond(&kids[0], depth, slot, join, lead, lines, ctx, level + 1);
            return;
        }
        let word = if c.condition == MetaRowText::ALL {
            "and"
        } else {
            "or"
        };
        let mut kid_depth = depth;
        if slot || lead.is_some() {
            // An item of a list, or after "not", gets an "all of" or "any of" line with the
            // conditions under it.
            lines.push(line(
                depth,
                slot,
                join,
                lead,
                vec![MetaSeg::new(what, Label)],
            ));
            kid_depth = depth + 1;
        }
        for (i, kid) in kids.iter().enumerate() {
            let join = if i == 0 { "" } else { word };
            cond(kid, kid_depth, true, join, None, lines, ctx, level + 1);
        }
        return;
    }
    if c.condition == MetaRowText::NOT {
        let mut not_lead: Vec<MetaSeg> = lead.map(<[MetaSeg]>::to_vec).unwrap_or_default();
        not_lead.push(MetaSeg::new("not ", Join));
        if c.children.is_empty() {
            not_lead.push(MetaSeg::new("(nothing)", Warn));
            lines.push(MetaLine {
                depth,
                slot,
                join: join.to_owned(),
                segs: not_lead,
            });
            return;
        }
        cond(
            &c.children[0],
            depth,
            slot,
            join,
            Some(&not_lead),
            lines,
            ctx,
            level + 1,
        );
        return;
    }
    let segs = MetaRowText::leaf(c, ctx);
    lines.push(line(depth, slot, join, lead, segs));
}

fn cond_compact(
    c: &MetaRuleDto,
    o: &mut Vec<MetaSeg>,
    nested: bool,
    ctx: &mut MetaTextContext<'_>,
    level: usize,
) {
    if level > MAX_LEVELS {
        o.push(MetaSeg::new("…", Dim));
        return;
    }
    if c.condition == MetaRowText::ALL || c.condition == MetaRowText::ANY {
        let kids = &c.children;
        if kids.is_empty() {
            let what = if c.condition == MetaRowText::ALL {
                "all of"
            } else {
                "any of"
            };
            o.push(MetaSeg::new(what, Label));
            o.push(MetaSeg::new(" (nothing)", Warn));
            return;
        }
        if kids.len() == 1 {
            cond_compact(&kids[0], o, nested, ctx, level + 1);
            return;
        }
        let word = if c.condition == MetaRowText::ALL {
            " and "
        } else {
            " or "
        };
        if nested {
            o.push(MetaSeg::new("(", Join));
        }
        for (i, kid) in kids.iter().enumerate() {
            if i > 0 {
                o.push(MetaSeg::new(word, Join));
            }
            cond_compact(kid, o, true, ctx, level + 1);
        }
        if nested {
            o.push(MetaSeg::new(")", Join));
        }
        return;
    }
    if c.condition == MetaRowText::NOT {
        o.push(MetaSeg::new("not ", Join));
        match c.children.first() {
            None => o.push(MetaSeg::new("(nothing)", Warn)),
            Some(first) => cond_compact(first, o, true, ctx, level + 1),
        }
        return;
    }
    o.extend(MetaRowText::leaf(c, ctx));
}

fn act(a: &MetaRuleDto, lines: &mut Vec<MetaLine>, ctx: &mut MetaTextContext<'_>, level: usize) {
    if a.action == MetaRowText::DO_ALL && level <= MAX_LEVELS {
        if a.action_children.is_empty() {
            lines.push(line(
                0,
                false,
                "",
                None,
                vec![
                    MetaSeg::new("do all", Label),
                    MetaSeg::new(" (nothing)", Warn),
                ],
            ));
            return;
        }
        for kid in &a.action_children {
            act(kid, lines, ctx, level + 1);
        }
        return;
    }
    let segs = MetaRowText::action_leaf(a, ctx);
    lines.push(line(0, false, "", None, segs));
}

/// "Count Prismatic Taper ≤ 50" from "Prismatic Taper,50", the count after the last comma.
fn item_count(d: &str, op: &str) -> Vec<MetaSeg> {
    let Some(comma) = d.rfind(',') else {
        return typed("Count ", d, Value);
    };
    let (name, count) = (d[..comma].trim(), d[comma + 1..].trim());
    vec![
        MetaSeg::new("Count ", Label),
        val(name),
        MetaSeg::new(format!(" {op} "), Label),
        val(count),
    ]
}

/// "Mobs Drudge ≥ 3 within 20" from "Drudge,20,3", the name regex, distance and count. The regex
/// may hold commas.
fn mobs_named(d: &str) -> Vec<MetaSeg> {
    let c2 = d.rfind(',');
    let c1 = match c2 {
        Some(c2) if c2 > 0 => d[..c2].rfind(','),
        _ => None,
    };
    let (Some(c1), Some(c2)) = (c1, c2) else {
        return typed("Mobs named ", d, Code);
    };
    let name = d[..c1].trim();
    let dist = d[c1 + 1..c2].trim();
    let count = d[c2 + 1..].trim();
    vec![
        MetaSeg::new("Mobs ", Label),
        if name.is_empty() {
            MetaSeg::new("(any name)", Warn)
        } else {
            MetaSeg::new(name, Code)
        },
        MetaSeg::new(format!(" {} ", MetaRowText::GE), Label),
        val(count),
        MetaSeg::new(" within ", Label),
        val(dist),
    ]
}

/// "Priority mobs ≥ 1 within 20" from "1,20", the count and distance.
fn priority_mobs(d: &str) -> Vec<MetaSeg> {
    let Some(comma) = d.find(',') else {
        return typed("Priority mobs ", d, Value);
    };
    vec![
        MetaSeg::new(format!("Priority mobs {} ", MetaRowText::GE), Label),
        val(d[..comma].trim()),
        MetaSeg::new(" within ", Label),
        val(d[comma + 1..].trim()),
    ]
}

/// "Spell Strength Other VI ≥ 300 s left" from "2293,300", the spell id and seconds.
fn spell_left(d: &str, op: &str, ctx: &mut MetaTextContext<'_>) -> Vec<MetaSeg> {
    let comma = d.find(',');
    let id = comma.map_or(d, |c| &d[..c]).trim();
    let secs = comma.map_or("", |c| d[c + 1..].trim());
    let mut shown = id.to_owned();
    // .NET's NumberStyles.None takes digits only, with no sign or spaces.
    if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
        if let Ok(sid) = id.parse::<u32>() {
            match ctx
                .spell_name
                .and_then(|f| f(sid))
                .filter(|n| !n.is_empty())
            {
                Some(name) => shown = name,
                None => ctx.missed_spell_name = true,
            }
        }
    }
    vec![
        MetaSeg::new("Spell ", Label),
        if id.is_empty() {
            MetaSeg::new("(not set)", Warn)
        } else {
            val(&shown)
        },
        MetaSeg::new(format!(" {op} "), Label),
        val(secs),
        MetaSeg::new(" s left", Label),
    ]
}

fn seconds(label: &str, d: &str) -> Vec<MetaSeg> {
    unit(label, d, " s")
}

fn unit(label: &str, d: &str, unit: &str) -> Vec<MetaSeg> {
    if d.is_empty() {
        vec![MetaSeg::new(label, Label), MetaSeg::new("(not set)", Warn)]
    } else {
        vec![
            MetaSeg::new(label, Label),
            val(d),
            MetaSeg::new(unit, Label),
        ]
    }
}

fn state_ref(label: &str, state: &str, ctx: &MetaTextContext<'_>) -> Vec<MetaSeg> {
    if state.is_empty() {
        return vec![MetaSeg::new(label, Label), MetaSeg::new("(no state)", Warn)];
    }
    if !ctx.state_exists(state) {
        return vec![
            MetaSeg::new(label, Label),
            MetaSeg::new(state, Warn),
            MetaSeg::new(" (no such state)", Warn),
        ];
    }
    vec![MetaSeg::new(label, Label), MetaSeg::new(state, State)]
}

/// "Watchdog 5 m in 30 s → Default" from "Default;5;30", the state, metres and seconds. If you
/// haven't moved that far in that long, the meta goes to the state.
fn watchdog(d: &str, ctx: &MetaTextContext<'_>) -> Vec<MetaSeg> {
    let p: Vec<&str> = d.split(';').collect();
    if p.len() < 3 {
        return typed("Watchdog ", d, Value);
    }
    let mut segs = vec![
        MetaSeg::new("Watchdog ", Label),
        val(p[1].trim()),
        MetaSeg::new(" m in ", Label),
        val(p[2].trim()),
        MetaSeg::new(" s ", Label),
    ];
    segs.extend(state_ref(
        &format!("{} ", MetaRowText::ARROW),
        p[0].trim(),
        ctx,
    ));
    segs
}

fn val(text: &str) -> MetaSeg {
    if text.is_empty() {
        MetaSeg::new("(not set)", Warn)
    } else {
        MetaSeg::new(text, Value)
    }
}

fn one(text: &str, tone: MetaTone) -> Vec<MetaSeg> {
    vec![MetaSeg::new(text, tone)]
}

/// "Label value", or "(not set)" for an empty value.
fn typed(label: &str, value: &str, tone: MetaTone) -> Vec<MetaSeg> {
    vec![
        MetaSeg::new(label, Label),
        if value.is_empty() {
            MetaSeg::new("(not set)", Warn)
        } else {
            MetaSeg::new(value, tone)
        },
    ]
}

fn line(
    depth: usize,
    slot: bool,
    join: &str,
    lead: Option<&[MetaSeg]>,
    segs: Vec<MetaSeg>,
) -> MetaLine {
    let segs = match lead {
        Some(lead) if !lead.is_empty() => lead.iter().cloned().chain(segs).collect(),
        _ => segs,
    };
    MetaLine {
        depth,
        slot,
        join: join.to_owned(),
        segs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cond_rule(condition: i32, data: &str) -> MetaRuleDto {
        MetaRuleDto {
            condition,
            condition_data: data.to_owned(),
            ..MetaRuleDto::default()
        }
    }

    fn act_rule(action: i32, data: &str) -> MetaRuleDto {
        MetaRuleDto {
            action,
            action_data: data.to_owned(),
            ..MetaRuleDto::default()
        }
    }

    fn leaf_text(condition: i32, data: &str) -> String {
        let mut ctx = MetaTextContext::default();
        MetaRowText::plain(&MetaRowText::leaf(&cond_rule(condition, data), &mut ctx))
    }

    fn act_text(action: i32, data: &str, ctx: &mut MetaTextContext<'_>) -> String {
        MetaRowText::plain(&MetaRowText::action_leaf(&act_rule(action, data), ctx))
    }

    #[test]
    fn plain_conditions_read_in_short_words() {
        assert_eq!(leaf_text(0, ""), "Never");
        assert_eq!(leaf_text(5, " 3 "), "Free pack slots ≤ 3");
        assert_eq!(leaf_text(6, "300"), "In state ≥ 300 s");
        assert_eq!(leaf_text(6, ""), "In state ≥ (not set)");
        assert_eq!(
            leaf_text(10, "Prismatic Taper, 50"),
            "Count Prismatic Taper ≤ 50"
        );
        assert_eq!(leaf_text(11, "Mana Stone"), "Count Mana Stone");
        assert_eq!(leaf_text(12, "Drudge,20,3"), "Mobs Drudge ≥ 3 within 20");
        assert_eq!(leaf_text(12, "a,b,20,3"), "Mobs a,b ≥ 3 within 20");
        assert_eq!(leaf_text(12, ",20,3"), "Mobs (any name) ≥ 3 within 20");
        assert_eq!(leaf_text(12, "Drudge,20"), "Mobs named Drudge,20");
        assert_eq!(leaf_text(13, "1,20"), "Priority mobs ≥ 1 within 20");
        assert_eq!(leaf_text(15, ""), "No mobs within 20 (default)");
        assert_eq!(leaf_text(16, "a9b40000"), "Landblock A9B40000");
        assert_eq!(leaf_text(24, "80"), "Burden ≥ 80%");
        assert_eq!(leaf_text(35, "2.5"), "No kill for 2.5 min");
        assert_eq!(leaf_text(40, "x"), "Condition 40 x");
        assert_eq!(leaf_text(40, ""), "Condition 40");
    }

    #[test]
    fn values_and_words_have_their_tones() {
        let mut ctx = MetaTextContext::default();
        let segs = MetaRowText::leaf(&cond_rule(10, "Taper,"), &mut ctx);
        let tones: Vec<MetaTone> = segs.iter().map(|s| s.tone).collect();
        assert_eq!(tones, [Label, Value, Label, Warn]);
        assert_eq!(segs[3].text, "(not set)");
        let segs = MetaRowText::leaf(&cond_rule(26, "x>1"), &mut ctx);
        assert_eq!(segs[1].tone, Code);
    }

    #[test]
    fn a_spell_reads_by_name_or_says_it_missed_one() {
        let names = |id: u32| (id == 2293).then(|| "Strength Other VI".to_owned());
        let mut ctx = MetaTextContext {
            spell_name: Some(&names),
            ..MetaTextContext::default()
        };
        let segs = MetaRowText::leaf(&cond_rule(22, "2293,300"), &mut ctx);
        assert_eq!(
            MetaRowText::plain(&segs),
            "Spell Strength Other VI ≥ 300 s left"
        );
        assert!(!ctx.missed_spell_name);
        let segs = MetaRowText::leaf(&cond_rule(23, "512"), &mut ctx);
        assert_eq!(MetaRowText::plain(&segs), "Spell 512 ≤ (not set) s left");
        assert!(ctx.missed_spell_name);
        let mut ctx = MetaTextContext::default();
        let segs = MetaRowText::leaf(&cond_rule(22, "+5,1"), &mut ctx);
        assert_eq!(MetaRowText::plain(&segs), "Spell +5 ≥ 1 s left");
        assert!(!ctx.missed_spell_name);
        let segs = MetaRowText::leaf(&cond_rule(22, ""), &mut ctx);
        assert_eq!(segs[1], MetaSeg::new("(not set)", Warn));
    }

    #[test]
    fn an_all_of_two_lists_each_with_and() {
        let mut all = cond_rule(2, "");
        all.children.push(cond_rule(26, "getcharintprop[25]<30"));
        let mut not = cond_rule(20, "");
        not.children.push(cond_rule(22, "512,305"));
        all.children.push(not);
        let mut ctx = MetaTextContext::default();
        let lines = MetaRowText::condition_lines(&all, &mut ctx);
        let plain: Vec<String> = lines.iter().map(MetaLine::plain).collect();
        assert_eq!(
            plain,
            [
                "Expr getcharintprop[25]<30",
                "and not Spell 512 ≥ 305 s left"
            ]
        );
        assert!(lines.iter().all(|l| l.slot && l.depth == 0));
        let compact = MetaRowText::condition_compact(&all, &mut ctx);
        assert_eq!(
            MetaRowText::plain(&compact),
            "Expr getcharintprop[25]<30 and not Spell 512 ≥ 305 s left"
        );
    }

    #[test]
    fn a_nested_any_gets_its_own_line_and_brackets() {
        let mut any = cond_rule(3, "");
        any.children.push(cond_rule(7, ""));
        any.children.push(cond_rule(28, ""));
        let mut all = cond_rule(2, "");
        all.children.push(cond_rule(1, ""));
        all.children.push(any);
        let mut ctx = MetaTextContext::default();
        let lines = MetaRowText::condition_lines(&all, &mut ctx);
        let shape: Vec<(usize, bool, String)> =
            lines.iter().map(|l| (l.depth, l.slot, l.plain())).collect();
        assert_eq!(
            shape,
            [
                (0, true, "Always".to_owned()),
                (0, true, "and any of".to_owned()),
                (1, true, "Character death".to_owned()),
                (1, true, "or Nav route empty".to_owned()),
            ]
        );
        let compact = MetaRowText::condition_compact(&all, &mut ctx);
        assert_eq!(
            MetaRowText::plain(&compact),
            "Always and (Character death or Nav route empty)"
        );
    }

    #[test]
    fn an_all_of_one_reads_as_that_one_and_empty_ones_say_nothing() {
        let mut all = cond_rule(2, "");
        all.children.push(cond_rule(14, ""));
        let mut ctx = MetaTextContext::default();
        let lines = MetaRowText::condition_lines(&all, &mut ctx);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].plain(), "Need to buff");
        assert!(!lines[0].slot);
        let empty = cond_rule(3, "");
        let lines = MetaRowText::condition_lines(&empty, &mut ctx);
        assert_eq!(lines[0].plain(), "any of (nothing)");
        let not = cond_rule(20, "");
        let lines = MetaRowText::condition_lines(&not, &mut ctx);
        assert_eq!(lines[0].plain(), "not (nothing)");
        assert_eq!(
            MetaRowText::plain(&MetaRowText::condition_compact(&not, &mut ctx)),
            "not (nothing)"
        );
    }

    #[test]
    fn not_over_an_all_leads_its_line() {
        let mut all = cond_rule(2, "");
        all.children.push(cond_rule(8, ""));
        all.children.push(cond_rule(9, ""));
        let mut not = cond_rule(20, "");
        not.children.push(all);
        let mut ctx = MetaTextContext::default();
        let plain: Vec<String> = MetaRowText::condition_lines(&not, &mut ctx)
            .iter()
            .map(MetaLine::plain)
            .collect();
        assert_eq!(plain, ["not all of", "Vendor open", "and Vendor closed"]);
        assert_eq!(
            MetaRowText::plain(&MetaRowText::condition_compact(&not, &mut ctx)),
            "not (Vendor open and Vendor closed)"
        );
    }

    #[test]
    fn too_deep_a_condition_ends_in_an_ellipsis() {
        let mut c = cond_rule(1, "");
        for _ in 0..10 {
            let mut not = cond_rule(20, "");
            not.children.push(c);
            c = not;
        }
        let mut ctx = MetaTextContext::default();
        let lines = MetaRowText::condition_lines(&c, &mut ctx);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].plain().ends_with("not …"));
    }

    #[test]
    fn actions_read_with_their_states_checked() {
        let states = ["Hunt".to_owned(), "Sell".to_owned()];
        let mut ctx = MetaTextContext {
            states: Some(&states),
            ..MetaTextContext::default()
        };
        assert_eq!(act_text(0, "", &mut ctx), "None");
        assert_eq!(act_text(1, "", &mut ctx), "Chat (empty)");
        assert_eq!(
            act_text(1, "/vt opt set enablecombat true", &mut ctx),
            "/vt opt set enablecombat true"
        );
        assert_eq!(act_text(1, "hello", &mut ctx), "Chat hello");
        assert_eq!(act_text(2, "sell", &mut ctx), "→ sell");
        let segs = MetaRowText::action_leaf(&act_rule(2, "Bank"), &mut ctx);
        assert_eq!(MetaRowText::plain(&segs), "→ Bank (no such state)");
        assert_eq!(segs[1].tone, Warn);
        assert_eq!(act_text(5, "", &mut ctx), "Call → (no state)");
        assert_eq!(
            act_text(9, "Hunt;5;30", &mut ctx),
            "Watchdog 5 m in 30 s → Hunt"
        );
        assert_eq!(act_text(9, "Hunt;5", &mut ctx), "Watchdog Hunt;5");
        assert_eq!(act_text(11, "v;Option", &mut ctx), "Get option Option → v");
        assert_eq!(act_text(12, "Opt;true", &mut ctx), "Set Opt = true");
        assert_eq!(act_text(13, "Main;<view/>", &mut ctx), "Create view Main");
        assert_eq!(act_text(15, "", &mut ctx), "Destroy all views");
        assert_eq!(act_text(20, "", &mut ctx), "Action 20");
    }

    #[test]
    fn patrol_is_the_dungeon_patrol_unless_a_route_has_that_name() {
        let mut ctx = MetaTextContext::default();
        assert_eq!(
            act_text(3, "patrol;loaded", &mut ctx),
            "Nav patrol (dungeon patrol)"
        );
        let has = |r: &str| r == "patrol";
        let mut ctx = MetaTextContext {
            route_exists: Some(&has),
            ..MetaTextContext::default()
        };
        assert_eq!(act_text(3, "patrol", &mut ctx), "Nav patrol");
        assert_eq!(act_text(3, "", &mut ctx), "Nav (not set)");
    }

    #[test]
    fn a_do_all_gives_a_line_for_each_action() {
        let mut all = act_rule(4, "");
        all.action_children
            .push(act_rule(1, "/vt opt set enablecombat true"));
        all.action_children.push(act_rule(2, "ReBuff"));
        let mut ctx = MetaTextContext::default();
        let lines = MetaRowText::action_lines(&all, &mut ctx);
        let plain: Vec<String> = lines.iter().map(MetaLine::plain).collect();
        assert_eq!(plain, ["/vt opt set enablecombat true", "→ ReBuff"]);
        assert_eq!(
            MetaRowText::plain(&MetaRowText::action_compact(&all, &mut ctx)),
            "/vt opt set enablecombat true  ·  → ReBuff"
        );
        let empty = act_rule(4, "");
        assert_eq!(
            MetaRowText::action_lines(&empty, &mut ctx)[0].plain(),
            "do all (nothing)"
        );
    }
}
