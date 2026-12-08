//! The audit of the port: for every tab, every row with its RynthAi type and default, whether it
//! is ported, and the Pyreal setting behind it or what is missing; then what to build next, by
//! feature. It is written from the same tables the window draws from ([`super::schema`] and
//! [`super::ports`]), so it can't drift: a test compares it with the file kept in the repository.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::ports::{self, Status};
use super::{tabs, Kind, Row, Tab, Val};

/// A cell of a table: no bars, no line breaks.
fn cell(s: &str) -> String {
    s.replace('|', "/").replace('\n', " ").trim().to_owned()
}

fn num(n: f64) -> String {
    let s = format!("{n:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// A row's RynthAi type, range and default, in a few words.
#[must_use]
pub fn type_of(row: &Row) -> String {
    match row.kind {
        Kind::Bool { default } => format!("On/off, default {}", if default { "on" } else { "off" }),
        Kind::Int {
            default, min, max, ..
        } => format!("Whole number {min} to {max}, default {default}"),
        Kind::Float {
            default, min, max, ..
        } => {
            format!(
                "Number {} to {}, default {}",
                num(f64::from(min)),
                num(f64::from(max)),
                num(f64::from(default))
            )
        }
        Kind::Combo { default, items } => {
            let list = items
                .iter()
                .map(|s| s.trim())
                .collect::<Vec<_>>()
                .join(", ");
            let list = if list.len() > 90 {
                format!("{} choices", items.len())
            } else {
                list
            };
            let d = items.get(default).map_or("", |s| s.trim());
            format!("Choice of {list}, default {d}")
        }
        Kind::Text { default, .. } => {
            if default.is_empty() {
                "Text, default empty".to_owned()
            } else {
                format!("Text, default {default}")
            }
        }
        Kind::Colour { default } => format!("Color, default #{:06X}", default & 0x00FF_FFFF),
        Kind::Button { caption } => format!("Button \"{caption}\""),
        Kind::Hotkeys => "Hotkeys editor".to_owned(),
        Kind::Server => "Server list".to_owned(),
        Kind::Trace => "Trace categories".to_owned(),
        Kind::Section | Kind::Spacer | Kind::Note | Kind::Status => String::new(),
    }
}

/// The table of one tab.
fn tab_table(out: &mut String, tab: &Tab) {
    let (p, t) = ports::counts(tab);
    let _ = writeln!(out, "## {} ({p} of {t} ported)\n", tab.name);
    out.push_str(
        "| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |\n",
    );
    out.push_str("| --- | --- | --- | --- |\n");
    let mut section = String::new();
    for row in tab.rows {
        if matches!(row.kind, Kind::Section) {
            section = row.label.to_owned();
            continue;
        }
        if !row.is_setting() {
            continue;
        }
        let name = if section.is_empty() {
            cell(row.label)
        } else {
            format!("{}: {}", cell(&section), cell(row.label))
        };
        let (flag, says) = match ports::status(row.id) {
            Some(Status::Ported(port)) => {
                let mut says = port.bind.says();
                if !port.note.is_empty() {
                    says.push_str(". ");
                    says.push_str(port.note);
                }
                if !matches!(port.looter, ports::Looter::Either) && !says.ends_with('.') {
                    says.push('.');
                }
                match port.looter {
                    ports::Looter::Either => {}
                    ports::Looter::Instead { key, note, .. } => {
                        let _ = write!(says, " With the Rynth looter: {key}.");
                        if !note.is_empty() {
                            says.push(' ');
                            says.push_str(note);
                        }
                    }
                    ports::Looter::Pyreal(why) => {
                        let _ = write!(says, " Pyreal's looter only. {why}");
                    }
                    ports::Looter::Rynth => says.push_str(" The Rynth looter only."),
                }
                for (i, why) in port.greyed_items {
                    // Pyreal's own choices where the row has them, else RynthAi's.
                    let item = match row.kind {
                        _ if !port.items.is_empty() => port.items.get(*i).copied().unwrap_or(""),
                        Kind::Combo { items, .. } => items.get(*i).copied().unwrap_or(""),
                        _ => "",
                    };
                    let _ = write!(says, " Greyed choice {}: {why}", item.trim());
                }
                ("yes", says)
            }
            Some(Status::Missing(g)) => ("no", g.missing.to_owned()),
            None => ("no", "unmapped".to_owned()),
        };
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} |",
            name,
            cell(&type_of(row)),
            flag,
            cell(&says)
        );
    }
    out.push('\n');
}

/// The audit, as markdown.
#[must_use]
pub fn markdown() -> String {
    let mut out = String::new();
    let (ported, total) = ports::totals();
    out.push_str("# RynthAi's Settings in Pyreal\n\n");
    out.push_str(
        "Written by the `rynth_settings` window's audit from the tables the window draws from, so it \
         matches the window: do not edit it by hand. A row is ported when it is bound to a Pyreal \
         setting that the window reads and writes live. Every other row is drawn greyed with Not \
         ported yet, and the sentence below says what Pyreal is missing.\n\n",
    );
    let _ = writeln!(
        out,
        "{ported} of {total} settings are ported; {} are not.\n",
        total - ported
    );
    out.push_str("| Tab | Ported | Settings |\n| --- | --- | --- |\n");
    for tab in tabs() {
        let (p, t) = ports::counts(tab);
        let _ = writeln!(out, "| {} | {p} | {t} |", tab.name);
    }
    out.push('\n');
    for tab in tabs() {
        tab_table(&mut out, tab);
    }
    out.push_str("## What to build next\n\nGrouped by feature, the largest first. Each says what the rows need.\n\n");
    // Each group's sentences (one for each way its rows fall short) and its rows.
    let mut groups: BTreeMap<&str, (Vec<&str>, Vec<String>)> = BTreeMap::new();
    for tab in tabs() {
        for row in tab.rows.iter().filter(|r| r.is_setting()) {
            if let Some(Status::Missing(g)) = ports::status(row.id) {
                let group = groups.entry(g.group).or_default();
                if !group.0.contains(&g.missing) {
                    group.0.push(g.missing);
                }
                group.1.push(format!("{}: {}", tab.name, row.label.trim()));
            }
        }
    }
    let mut ordered: Vec<_> = groups.into_iter().collect();
    ordered.sort_by(|a, b| b.1 .1.len().cmp(&a.1 .1.len()).then(a.0.cmp(b.0)));
    for (group, (missing, rows)) in ordered {
        let _ = writeln!(out, "### {group} ({} rows)\n", rows.len());
        let _ = writeln!(out, "{}\n", cell(&missing.join(" ")));
        let shown: Vec<&str> = rows.iter().take(12).map(String::as_str).collect();
        let _ = write!(out, "Rows: {}", shown.join("; "));
        if rows.len() > shown.len() {
            let _ = write!(out, "; and {} more", rows.len() - shown.len());
        }
        out.push_str(".\n\n");
    }
    out
}

/// The default of a row as the window shows it before anything is set, for the tests.
#[must_use]
pub fn default_of(row: &Row) -> Val {
    row.default_value()
}
