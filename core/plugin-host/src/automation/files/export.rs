//! Exporting a character's settings to the settings folder's `export/`: as a VTank settings
//! profile (`.usd`) for the Tank or VTank, or as Pyreal settings (`.toml`) for another Pyreal
//! player, holding the parts the player ticks.
//!
//! Which features are switched on is never exported. Nor is anything that names other players or
//! what they said: the export is built only from the feature tables, without the keys of
//! [`super::bundle::is_private`], and the Shop's stock carries only each item's name, count and price. The AI
//! key is in the system keychain and the Shop's ledger in its own file, so neither can be in it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pyreal_client_runtime::platform::files;

use super::bundle::{strip_private, Part, WorldNames, SECTIONS};
use super::layout::{safe_name, write_doc, write_file, Doc};

/// The folder exports go to, in the settings folder.
pub const FOLDER: &str = "export";

/// The kinds of export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportKind {
    #[default]
    Usd,
    Pyreal,
}

impl ExportKind {
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::Usd => "A Virindi Tank settings profile",
            Self::Pyreal => "Pyreal settings",
        }
    }

    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Usd => "usd",
            Self::Pyreal => "toml",
        }
    }

    /// The parts this kind of file has a place for.
    #[must_use]
    pub fn parts(self) -> Vec<Part> {
        match self {
            Self::Usd => vec![
                Part::Monsters,
                Part::BuffChanges,
                Part::BuffedItems,
                Part::Heal,
                Part::ItemLists,
                Part::Options,
            ],
            Self::Pyreal => Part::ALL.to_vec(),
        }
    }
}

/// The Shop's stock fields an export carries: a price's coin with it, never the seller's own item.
const STOCK_FIELDS: [&str; 4] = ["name", "count", "price", "coin"];

/// The character's feature tables, as an export may carry them.
#[must_use]
pub fn sections(doc: &Doc) -> BTreeMap<String, toml::Table> {
    let mut out = BTreeMap::new();
    for (s, _) in SECTIONS {
        let mut t = doc.section(s);
        strip_private(&mut t);
        if let Some(toml::Value::Array(rows)) = t.get_mut("stock") {
            for r in rows.iter_mut() {
                if let Some(r) = r.as_table_mut() {
                    r.retain(|k, _| STOCK_FIELDS.contains(&k));
                }
            }
        }
        if !t.is_empty() {
            out.insert(s.to_owned(), t);
        }
    }
    out
}

/// How many of `part` the character's settings hold.
#[must_use]
pub fn count(sections: &BTreeMap<String, toml::Table>, part: Part) -> usize {
    if part == Part::Options {
        return sections
            .iter()
            .flat_map(|(s, t)| t.iter().map(move |(k, v)| (s, k, v)))
            .filter(|(s, k, _)| Part::of(s, k) == Part::Options)
            .map(|(_, _, v)| match v {
                toml::Value::Table(t) => t.len(),
                _ => 1,
            })
            .sum();
    }
    part.keys()
        .iter()
        .filter_map(|(s, k)| sections.get(*s).and_then(|t| t.get(*k)))
        .map(|v| v.as_array().map_or(1, Vec::len))
        .sum()
}

/// The parts ticked to begin with: all but the Shop's stock and prices.
#[must_use]
pub fn ticked_at_first(kind: ExportKind) -> BTreeSet<Part> {
    kind.parts()
        .into_iter()
        .filter(|p| *p != Part::Shop)
        .collect()
}

/// `sections` with only the parts in `ticks`.
#[must_use]
pub fn chosen(
    sections: &BTreeMap<String, toml::Table>,
    ticks: &BTreeSet<Part>,
) -> BTreeMap<String, toml::Table> {
    let mut out = BTreeMap::new();
    for (s, t) in sections {
        let kept: toml::Table = t
            .iter()
            .filter(|(k, _)| ticks.contains(&Part::of(s, k)))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if !kept.is_empty() {
            out.insert(s.clone(), kept);
        }
    }
    out
}

/// The export's text.
#[must_use]
pub fn text(doc: &Doc, kind: ExportKind, ticks: &BTreeSet<Part>, names: &dyn WorldNames) -> String {
    let allowed: BTreeSet<Part> = ticks
        .iter()
        .copied()
        .filter(|p| kind.parts().contains(p))
        .collect();
    let picked = chosen(&sections(doc), &allowed);
    match kind {
        ExportKind::Usd => super::usd::write(&super::usd::from_sections(&picked, names)),
        ExportKind::Pyreal => {
            let mut t = toml::Table::new();
            let mut about = toml::Table::new();
            about.insert("kind".into(), "Pyreal settings".into());
            t.insert("exported".into(), about.into());
            for (s, v) in picked {
                t.insert(s, v.into());
            }
            write_doc(&t)
        }
    }
}

/// The lines saying what this kind of file leaves out.
#[must_use]
pub fn left_out(kind: ExportKind, character: &str) -> Vec<String> {
    let mut out = match kind {
        ExportKind::Usd => vec![
            "Shop stock and Buff Others profiles have no place in a Virindi Tank profile. Pyreal settings can carry them.".to_owned(),
        ],
        ExportKind::Pyreal => vec![format!(
            "Which features are switched on stays with {character}. The player who imports this chooses that for their own character."
        )],
    };
    out.push("Loot profiles and routes are already files other tools read.".into());
    out
}

/// What an export never holds, as the window says it.
pub const NEVER: &str =
    "An export never holds your Claude key, the Shop ledger, buyers' names, tells or chat.";

/// The file name an export is offered under: the character's name.
#[must_use]
pub fn offered_name(character: &str, kind: ExportKind) -> String {
    format!("{}.{}", safe_name(character), kind.extension())
}

/// Write `text` to `name` in `dir`, made safe and given the kind's extension, beside any file of
/// that name rather than over it: where it was written.
///
/// # Errors
/// It could not be written.
pub fn save(dir: &Path, name: &str, kind: ExportKind, text: &str) -> Result<PathBuf, String> {
    let stem = name
        .trim()
        .strip_suffix(&format!(".{}", kind.extension()))
        .unwrap_or(name.trim());
    let stem = safe_name(stem);
    let mut path = dir.join(format!("{stem}.{}", kind.extension()));
    let mut n = 2;
    while files::exists(&path) {
        path = dir.join(format!("{stem} ({n}).{}", kind.extension()));
        n += 1;
        if n > 999 {
            return Err("too many exports of that name".into());
        }
    }
    write_file(&path, text.as_bytes())?;
    Ok(path)
}
