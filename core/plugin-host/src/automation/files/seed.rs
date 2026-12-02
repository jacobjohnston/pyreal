//! RynthSuite's damage seed (`ub-mob-seed.json`): UtilityBelt's damage records, converted by
//! RynthSuite's Monster Editor into each creature's elements ranked by the damage players dealt
//! it. Read into learned rows for the weakness table, each marked with where it came from.
//!
//! ```text
//! { "Version": 1, "World": "…", "Entries": [
//!   { "Wcid": 3, "Name": "Olthoi Worker", "Source": "ub", "TotalHits": 812,
//!     "Elements": [ { "Element": "Fire", "Hits": 120, "AvgDamage": 41.5, "MaxHit": 90,
//!                     "Score": 1.0 }, … ] }, … ] }
//! ```
//!
//! The rows are kept in `automation/<world>/damage-seed.toml` ([`SeedFile`], through
//! [`LearnedRows`]), each with its blow count and damage total per damage type in the weakness
//! table's learned-row shape ([`SeedRow::tallies`]). The weakness table reads the file at login and
//! after each import or undo ([`learned_rows`]) as a seed beside the rows the character's own blows
//! teach.

use std::path::PathBuf;

use pyreal_plugin_api::combat::DamageType;
use serde_json::Value as Json;

/// The newest seed version read.
pub const VERSION: i64 = 1;
/// The most creatures read.
pub const MAX_ENTRIES: usize = 200_000;
/// The most elements a creature's row keeps (there are eight).
pub const MAX_ELEMENTS: usize = 8;

/// One element of a creature's row.
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    pub damage: DamageType,
    pub hits: u32,
    pub average: f64,
    /// 0 to 1: how well this element did beside the creature's best.
    pub score: f64,
}

/// One creature's learned row.
#[derive(Debug, Clone, PartialEq)]
pub struct SeedRow {
    /// The creature's weenie class id; none for a row known by name only.
    pub wcid: Option<u32>,
    pub name: String,
    /// Best first.
    pub elements: Vec<Element>,
    pub hits: u64,
    /// Where it came from, for the table: "seed: RynthSuite damage data (UtilityBelt)".
    pub source: String,
}

/// The damage types in the weakness table's order.
pub const TYPES: [DamageType; 8] = [
    DamageType::Slash,
    DamageType::Pierce,
    DamageType::Bludgeon,
    DamageType::Fire,
    DamageType::Cold,
    DamageType::Acid,
    DamageType::Lightning,
    DamageType::Nether,
];

impl SeedRow {
    /// Each damage type's blows and damage total, in [`TYPES`]' order: the seed's hits, and its
    /// average damage times them.
    #[must_use]
    pub fn tallies(&self) -> [(u32, u64); 8] {
        TYPES.map(|t| {
            self.elements
                .iter()
                .find(|e| e.damage == t)
                .map_or((0, 0), |e| {
                    let total = (e.average.max(0.0) * f64::from(e.hits)).round().min(9.0e15);
                    (
                        e.hits,
                        u64::try_from(pyreal_primitives::num::to_i64_f64(total)).unwrap_or(0),
                    )
                })
        })
    }
}

/// Where learned rows go.
pub trait LearnedRows {
    /// Take `rows`, replacing any earlier rows from the same source: how many were kept.
    ///
    /// # Errors
    /// They could not be kept.
    fn learn(&mut self, rows: &[SeedRow]) -> Result<usize, String>;
}

/// The seed's rows, best element first, and the world it was made on.
///
/// # Errors
/// Not a seed, a newer version, or nested deeper than a seed.
pub fn read(text: &str) -> Result<(Vec<SeedRow>, String), String> {
    let (_, v) = super::rynth::read(text)?;
    let o = v.as_object().ok_or("a damage seed is an object")?;
    let get = |k: &str| {
        o.iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(k))
            .map(|(_, v)| v)
    };
    let version = get("Version")
        .and_then(Json::as_i64)
        .ok_or("it has no Version")?;
    if version > VERSION {
        return Err(format!(
            "it is seed version {version}; this version reads {VERSION}"
        ));
    }
    let world = get("World")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_owned();
    let entries = get("Entries")
        .and_then(Json::as_array)
        .ok_or("it has no Entries")?;
    let mut rows = Vec::new();
    for e in entries.iter().take(MAX_ENTRIES).filter_map(Json::as_object) {
        let f = |k: &str| {
            e.iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(k))
                .map(|(_, v)| v)
        };
        let name = f("Name")
            .and_then(Json::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        if name.is_empty() {
            continue;
        }
        let wcid = f("Wcid")
            .and_then(Json::as_u64)
            .and_then(|w| u32::try_from(w).ok())
            .filter(|w| *w > 1);
        let mut elements: Vec<Element> = f("Elements")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .filter_map(Json::as_object)
            .filter_map(|x| {
                let g = |k: &str| {
                    x.iter()
                        .find(|(n, _)| n.eq_ignore_ascii_case(k))
                        .map(|(_, v)| v)
                };
                let damage = DamageType::from_key(g("Element")?.as_str()?)?;
                Some(Element {
                    damage,
                    hits: g("Hits")
                        .and_then(Json::as_u64)
                        .and_then(|h| u32::try_from(h).ok())
                        .unwrap_or(0),
                    average: g("AvgDamage")
                        .and_then(Json::as_f64)
                        .filter(|a| a.is_finite())
                        .unwrap_or(0.0),
                    score: g("Score")
                        .and_then(Json::as_f64)
                        .filter(|s| s.is_finite())
                        .unwrap_or(0.0)
                        .clamp(0.0, 1.0),
                })
            })
            .take(MAX_ELEMENTS)
            .collect();
        // Two elements at least, as the seed's own reader asks, ranked by score then hits.
        if elements.len() < 2 {
            continue;
        }
        elements.sort_by(|a, b| b.score.total_cmp(&a.score).then(b.hits.cmp(&a.hits)));
        let source = match f("Source").and_then(Json::as_str) {
            Some("magtools") => "seed: RynthSuite damage data (Mag-Tools)",
            _ => "seed: RynthSuite damage data (UtilityBelt)",
        };
        rows.push(SeedRow {
            wcid,
            name,
            elements,
            hits: f("TotalHits").and_then(Json::as_u64).unwrap_or(0),
            source: source.to_owned(),
        });
    }
    Ok((rows, world))
}

/// The rows kept as a file in the settings, `format = 1` first, until the weakness table takes
/// them.
#[derive(Debug, Clone)]
pub struct SeedFile {
    pub path: PathBuf,
}

impl SeedFile {
    /// The file for `world` in the settings' `automation/` folder.
    #[must_use]
    pub fn for_world(automation: &std::path::Path, world: &str) -> Self {
        Self {
            path: automation
                .join(super::layout::safe_name(world))
                .join(crate::automation::weakness::SEED_FILE),
        }
    }

    /// The rows as the file keeps them.
    #[must_use]
    pub fn text(rows: &[SeedRow]) -> String {
        let list: Vec<toml::Value> = rows
            .iter()
            .map(|r| {
                let mut t = toml::Table::new();
                t.insert("name".into(), r.name.clone().into());
                if let Some(w) = r.wcid {
                    t.insert("wcid".into(), i64::from(w).into());
                }
                t.insert("source".into(), r.source.clone().into());
                t.insert(
                    "hits".into(),
                    i64::try_from(r.hits).unwrap_or(i64::MAX).into(),
                );
                let els: Vec<toml::Value> = r
                    .elements
                    .iter()
                    .map(|e| {
                        let mut x = toml::Table::new();
                        x.insert(
                            "element".into(),
                            e.damage.name().to_ascii_lowercase().into(),
                        );
                        x.insert("score".into(), e.score.into());
                        x.insert("hits".into(), i64::from(e.hits).into());
                        x.insert("average".into(), e.average.into());
                        x.into()
                    })
                    .collect();
                t.insert("elements".into(), els.into());
                let tallies: Vec<toml::Value> = r
                    .tallies()
                    .iter()
                    .map(|(h, d)| format!("{h}:{d}").into())
                    .collect();
                t.insert("tallies".into(), tallies.into());
                t.into()
            })
            .collect();
        let mut doc = toml::Table::new();
        doc.insert("row".into(), list.into());
        super::layout::write_doc(&doc)
    }
}

impl LearnedRows for SeedFile {
    fn learn(&mut self, rows: &[SeedRow]) -> Result<usize, String> {
        super::layout::write_file(&self.path, Self::text(rows).as_bytes())?;
        Ok(rows.len())
    }
}

impl SeedRow {
    /// The row in the weakness table's learned-row shape.
    #[must_use]
    pub fn learned(&self) -> pyreal_automation::weakness::LearnedRow {
        use pyreal_automation::weakness::{LearnedRow, Tally};
        LearnedRow {
            wcid: self.wcid,
            name: self.name.clone(),
            source: self.source.clone(),
            tallies: self.tallies().map(|(hits, total)| Tally { hits, total }),
        }
    }
}

/// The rows a kept seed file holds, in the weakness table's learned-row shape: each row's
/// `tallies` (`hits:damage` by damage type, in [`TYPES`]' order).
///
/// # Errors
/// The file does not read, or was written by a newer Pyreal.
pub fn learned_rows(text: &str) -> Result<Vec<pyreal_automation::weakness::LearnedRow>, String> {
    use pyreal_automation::weakness::{LearnedRow, Tally};
    let doc = super::layout::read_doc(text)?;
    let rows = doc
        .get("row")
        .and_then(toml::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut out = Vec::new();
    for r in rows.iter().filter_map(toml::Value::as_table) {
        let name = r
            .get("name")
            .and_then(toml::Value::as_str)
            .unwrap_or_default()
            .trim();
        if name.is_empty() {
            continue;
        }
        let mut tallies = [Tally::default(); 8];
        let cells = r
            .get("tallies")
            .and_then(toml::Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        for (t, c) in tallies.iter_mut().zip(cells) {
            if let Some((h, d)) = c.as_str().and_then(|c| c.split_once(':')) {
                *t = Tally {
                    hits: h.trim().parse().unwrap_or(0),
                    total: d.trim().parse().unwrap_or(0),
                };
            }
        }
        out.push(LearnedRow {
            wcid: r
                .get("wcid")
                .and_then(toml::Value::as_integer)
                .and_then(|w| u32::try_from(w).ok()),
            name: name.to_owned(),
            source: r
                .get("source")
                .and_then(toml::Value::as_str)
                .unwrap_or("seed")
                .to_owned(),
            tallies,
        });
    }
    Ok(out)
}
