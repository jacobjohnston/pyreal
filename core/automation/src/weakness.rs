//! The weakness tables: for each creature, the share of a blow of each damage type that gets
//! through its resistance and armour, and the share of a spell, which armour does not stop.
//!
//! A [`Table`] is one world's rows for one era, with where they came from and the day they were
//! made, read from and written as text ([`Table::read`], [`Table::write`]). Pyreal ships one for
//! each era ([`shipped`]); a world may publish its own; [`Learned`] keeps what the character's own
//! blows taught. [`Weakness`] asks them in order: the world's table, Pyreal's, the learned rows,
//! then each table's rows of the creature's species. [`choose`] picks a damage type, a weapon or a
//! bomb from a row, and [`words`] says the row in a sentence.

pub mod choose;
pub mod learned;

use std::collections::HashMap;
use std::sync::OnceLock;

use pyreal_plugin_api::combat::DamageType;

use crate::combat::{Monster, Weaknesses};

pub use learned::{Learned, LearnedRow, Tally};

/// The damage types a row holds, in its order.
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

/// The table file's format number.
pub const FORMAT: u32 = 1;

/// The largest share a table may hold: some quest creatures let 500 times a blow through.
pub const MAX_SHARE: f32 = 1000.0;

/// Where in a row `damage` is.
#[must_use]
pub fn slot(damage: DamageType) -> Option<usize> {
    TYPES.iter().position(|t| *t == damage)
}

/// What gets through to one creature: a blow's share and a spell's, by type, where known.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Shares {
    pub hit: [Option<f32>; 8],
    pub spell: [Option<f32>; 8],
}

impl Shares {
    /// A row with every type known.
    #[must_use]
    pub fn known(hit: [f32; 8], spell: [f32; 8]) -> Self {
        Self {
            hit: hit.map(Some),
            spell: spell.map(Some),
        }
    }

    #[must_use]
    pub fn hit(&self, damage: DamageType) -> Option<f32> {
        slot(damage).and_then(|i| self.hit[i])
    }

    #[must_use]
    pub fn spell(&self, damage: DamageType) -> Option<f32> {
        slot(damage).and_then(|i| self.spell[i])
    }

    /// The type by type mean of `rows`.
    fn mean<'a>(rows: impl Iterator<Item = &'a Self>) -> Self {
        let mut sum = [[0.0f64; 8]; 2];
        let mut n = [[0u32; 8]; 2];
        for r in rows {
            for (k, side) in [r.hit, r.spell].into_iter().enumerate() {
                for (i, v) in side.into_iter().enumerate() {
                    if let Some(v) = v {
                        sum[k][i] += f64::from(v);
                        n[k][i] += 1;
                    }
                }
            }
        }
        #[allow(clippy::cast_possible_truncation)]
        let side = |k: usize| {
            std::array::from_fn(|i| (n[k][i] > 0).then(|| (sum[k][i] / f64::from(n[k][i])) as f32))
        };
        Self {
            hit: side(0),
            spell: side(1),
        }
    }
}

/// One creature's row.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// Its weenie class id, where the table knows it.
    pub wcid: Option<u32>,
    pub name: String,
    /// Its species (the game's creature type number), where known.
    pub species: Option<u32>,
    pub shares: Shares,
}

/// Where the row Auto-Combat used came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// The world's own table.
    World,
    /// The table Pyreal ships for the era.
    Pyreal,
    /// The character's own blows, with any imported seed.
    Learned,
    /// Damage records imported from another tool, with no blow of the character's.
    Seeded,
    /// A table's mean for the creature's species, as no row names it.
    Species,
}

/// One world's rows for one era.
#[derive(Debug, Clone, Default)]
pub struct Table {
    /// The world the rows describe.
    pub world: String,
    /// `launch`, `infiltration` or `eor`.
    pub era: String,
    /// The day it was made, `YYYY-MM-DD`.
    pub made: String,
    /// Where the creature data came from.
    pub source: String,
    pub rows: Vec<Row>,
    by_wcid: HashMap<u32, usize>,
    by_name: HashMap<String, Shares>,
    by_species: HashMap<u32, Shares>,
}

impl PartialEq for Table {
    fn eq(&self, o: &Self) -> bool {
        self.world == o.world
            && self.era == o.era
            && self.made == o.made
            && self.source == o.source
            && self.rows == o.rows
    }
}

/// A share written as text: at most three decimals, no trailing zeros.
fn number(v: f32) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    format!("{r}")
}

impl Table {
    /// The table of `rows`, its lookups built.
    #[must_use]
    pub fn new(world: &str, era: &str, made: &str, source: &str, rows: Vec<Row>) -> Self {
        let mut t = Self {
            world: world.to_owned(),
            era: era.to_owned(),
            made: made.to_owned(),
            source: source.to_owned(),
            rows,
            ..Self::default()
        };
        t.index();
        t
    }

    fn index(&mut self) {
        let mut names: HashMap<String, Vec<usize>> = HashMap::new();
        let mut kinds: HashMap<u32, Vec<usize>> = HashMap::new();
        for (i, r) in self.rows.iter().enumerate() {
            if let Some(w) = r.wcid {
                self.by_wcid.entry(w).or_insert(i);
            }
            names.entry(r.name.to_lowercase()).or_default().push(i);
            if let Some(s) = r.species {
                kinds.entry(s).or_default().push(i);
            }
        }
        let rows = &self.rows;
        self.by_name = names
            .into_iter()
            .map(|(k, v)| (k, Shares::mean(v.iter().map(|i| &rows[*i].shares))))
            .collect();
        self.by_species = kinds
            .into_iter()
            .map(|(k, v)| (k, Shares::mean(v.iter().map(|i| &rows[*i].shares))))
            .collect();
    }

    /// The row for a creature: by its weenie class id when the row there bears its name, else
    /// the mean of the rows of its name.
    #[must_use]
    pub fn exact(&self, wcid: Option<u32>, name: &str) -> Option<Shares> {
        if let Some(r) = wcid
            .and_then(|w| self.by_wcid.get(&w))
            .map(|i| &self.rows[*i])
            .filter(|r| r.name.eq_ignore_ascii_case(name))
        {
            return Some(r.shares);
        }
        self.by_name.get(&name.to_lowercase()).copied()
    }

    /// The species of a creature's row: by its weenie class id when the row there bears its
    /// name, else the first row of its name.
    #[must_use]
    pub fn species_of(&self, wcid: Option<u32>, name: &str) -> Option<u32> {
        let row = match wcid {
            Some(w) => self.by_wcid.get(&w).map(|i| &self.rows[*i]),
            None => self.rows.iter().find(|r| r.name.eq_ignore_ascii_case(name)),
        };
        row.filter(|r| r.name.eq_ignore_ascii_case(name))
            .and_then(|r| r.species)
            .filter(|s| *s > 0)
    }

    /// The mean of the rows of `species`.
    #[must_use]
    pub fn species(&self, species: u32) -> Option<Shares> {
        self.by_species.get(&species).copied()
    }

    /// The table as its file holds it, which [`Self::read`] reads back the same.
    #[must_use]
    pub fn write(&self) -> String {
        let mut out = String::with_capacity(64 + self.rows.len() * 96);
        out.push_str(
            "# Weakness table: for each creature, the share of a blow of each damage type that gets\n\
             # through its resistance and armour (averaged over the body parts a blow lands on), and\n\
             # the share of a spell, which armour does not stop.\n",
        );
        out.push_str(&format!("format = {FORMAT}\n"));
        for (k, v) in [
            ("world", &self.world),
            ("era", &self.era),
            ("made", &self.made),
            ("source", &self.source),
        ] {
            out.push_str(&format!("{k} = {}\n", v.replace('\n', " ")));
        }
        out.push_str("---\n");
        out.push_str(
            "# wcid\tname\tspecies\tblow: slash pierce bludgeon fire cold acid lightning nether\tspell: the same\n",
        );
        let cell = |v: Option<f32>| v.map_or_else(|| "-".to_owned(), number);
        for r in &self.rows {
            out.push_str(&r.wcid.map_or_else(|| "-".to_owned(), |w| w.to_string()));
            out.push('\t');
            out.push_str(&r.name.replace(['\t', '\n'], " "));
            out.push('\t');
            out.push_str(&r.species.map_or_else(|| "-".to_owned(), |s| s.to_string()));
            for v in r.shares.hit.iter().chain(&r.shares.spell) {
                out.push('\t');
                out.push_str(&cell(*v));
            }
            out.push('\n');
        }
        out
    }

    /// A table from its file. A world's own file is read the same way.
    ///
    /// # Errors
    /// What is wrong and on which line: a newer format, a missing `---`, a row without its
    /// eighteen values, or a share that is not a number from 0 to [`MAX_SHARE`].
    pub fn read(text: &str) -> Result<Self, String> {
        let mut t = Self::default();
        let mut rows = false;
        let mut format = None;
        for (n, line) in text.lines().enumerate() {
            let n = n + 1;
            let line = line.trim_end_matches('\r');
            if line.trim_start().starts_with('#') || line.trim().is_empty() {
                continue;
            }
            if !rows {
                if line.trim() == "---" {
                    rows = true;
                    continue;
                }
                let Some((k, v)) = line.split_once('=') else {
                    return Err(format!("line {n}: expected a key = value line or ---"));
                };
                let v = v.trim().to_owned();
                match k.trim() {
                    "format" => {
                        let f: u32 = v
                            .parse()
                            .map_err(|_| format!("line {n}: the format is not a number"))?;
                        if f > FORMAT {
                            return Err(format!(
                                "the table is format {f}, newer than this Pyreal reads ({FORMAT})"
                            ));
                        }
                        format = Some(f);
                    }
                    "world" => t.world = v,
                    "era" => t.era = v,
                    "made" => t.made = v,
                    "source" => t.source = v,
                    _ => {}
                }
                continue;
            }
            t.rows
                .push(row(line).map_err(|e| format!("line {n}: {e}"))?);
        }
        if format.is_none() {
            return Err("the table has no format line".into());
        }
        if !rows {
            return Err("the table has no --- line before its rows".into());
        }
        t.index();
        Ok(t)
    }
}

/// One row line.
fn row(line: &str) -> Result<Row, String> {
    let f: Vec<&str> = line.split('\t').collect();
    if f.len() != 19 {
        return Err(format!("{} values, not 19", f.len()));
    }
    let id = |s: &str, what: &str| -> Result<Option<u32>, String> {
        match s.trim() {
            "-" | "" => Ok(None),
            v => v
                .parse()
                .map(Some)
                .map_err(|_| format!("the {what} {v:?} is not a number")),
        }
    };
    let share = |s: &str| -> Result<Option<f32>, String> {
        match s.trim() {
            "-" => Ok(None),
            v => v
                .parse::<f32>()
                .ok()
                .filter(|x| x.is_finite() && (0.0..=MAX_SHARE).contains(x))
                .map(Some)
                .ok_or_else(|| format!("the share {v:?} is not a number from 0 to {MAX_SHARE}")),
        }
    };
    let name = f[1].trim();
    if name.is_empty() {
        return Err("a row with no name".into());
    }
    let mut shares = Shares::default();
    for i in 0..8 {
        shares.hit[i] = share(f[3 + i])?;
        shares.spell[i] = share(f[11 + i])?;
    }
    Ok(Row {
        wcid: id(f[0], "weenie class id")?,
        name: name.to_owned(),
        species: id(f[2], "species")?,
        shares,
    })
}

/// The table Pyreal ships for the era named `era` (`launch`, `infiltration` or `eor`).
#[must_use]
pub fn shipped(era: &str) -> Option<&'static Table> {
    static LAUNCH: OnceLock<Table> = OnceLock::new();
    static INFILTRATION: OnceLock<Table> = OnceLock::new();
    static EOR: OnceLock<Table> = OnceLock::new();
    let (cell, text) = match era.trim().to_ascii_lowercase().as_str() {
        "launch" => (&LAUNCH, include_str!("weakness/tables/launch.tsv")),
        "infiltration" => (
            &INFILTRATION,
            include_str!("weakness/tables/infiltration.tsv"),
        ),
        "eor" => (&EOR, include_str!("weakness/tables/eor.tsv")),
        _ => return None,
    };
    Some(cell.get_or_init(|| Table::read(text).unwrap_or_default()))
}

/// Every table Auto-Combat asks, in order.
#[derive(Debug, Default)]
pub struct Weakness {
    /// The world's own table.
    pub world: Option<Table>,
    /// Pyreal's table for the world's era.
    pub pyreal: Option<&'static Table>,
    pub learned: Learned,
}

impl Weakness {
    /// The row for a creature and where it came from: the world's table, Pyreal's, the learned
    /// rows, then the world's and Pyreal's means for its species.
    #[must_use]
    pub fn row(
        &self,
        wcid: Option<u32>,
        name: &str,
        species: Option<u32>,
    ) -> Option<(Shares, Origin)> {
        if let Some(s) = self.world.as_ref().and_then(|t| t.exact(wcid, name)) {
            return Some((s, Origin::World));
        }
        if let Some(s) = self.pyreal.and_then(|t| t.exact(wcid, name)) {
            return Some((s, Origin::Pyreal));
        }
        if let Some(s) = self.learned.shares(wcid, name) {
            let o = if self.learned.seeded_only(wcid, name) {
                Origin::Seeded
            } else {
                Origin::Learned
            };
            return Some((s, o));
        }
        let species = species?;
        self.world
            .as_ref()
            .and_then(|t| t.species(species))
            .or_else(|| self.pyreal.and_then(|t| t.species(species)))
            .map(|s| (s, Origin::Species))
    }

    /// A creature's species: `live` where it is a real type, else the world's or Pyreal's table's
    /// (a creature recorded as 40 "Unknown" or not yet appraised), as RynthAi's.
    #[must_use]
    pub fn species_of(&self, wcid: Option<u32>, name: &str, live: Option<u32>) -> Option<u32> {
        let live = live.filter(|s| *s > 0);
        if live.is_some_and(|s| s != crate::combat::creature_type::UNKNOWN) {
            return live;
        }
        self.world
            .as_ref()
            .and_then(|t| t.species_of(wcid, name))
            .or_else(|| self.pyreal.and_then(|t| t.species_of(wcid, name)))
            .or(live)
    }

    /// Whether this world has a creature named `name`, as its tables and learned rows know:
    /// `None` with no table to ask.
    #[must_use]
    pub fn has_creature(&self, name: &str) -> Option<bool> {
        if self.world.is_none() && self.pyreal.is_none() {
            return None;
        }
        Some(
            self.world
                .as_ref()
                .is_some_and(|t| t.exact(None, name).is_some())
                || self.pyreal.is_some_and(|t| t.exact(None, name).is_some())
                || self.learned.knows(name),
        )
    }

    /// The row for `monster`.
    #[must_use]
    pub fn of(&self, monster: &Monster) -> Option<(Shares, Origin)> {
        self.row(monster.wcid, &monster.name, monster.kind())
    }
}

impl Weaknesses for Weakness {
    fn share(&self, monster: &Monster, damage: DamageType) -> Option<f32> {
        self.of(monster).and_then(|(s, _)| s.hit(damage))
    }

    fn spell_share(&self, monster: &Monster, damage: DamageType) -> Option<f32> {
        self.of(monster).and_then(|(s, _)| s.spell(damage))
    }

    fn says(&self, monster: &Monster) -> Option<String> {
        self.of(monster).map(|(s, o)| words(&s, o))
    }
}

/// The types a row says the creature is weak to, best first: those within a tenth of the best
/// blow's share, when the best is clearly better than the middle of the row. At most three.
#[must_use]
pub fn weak_to(shares: &Shares) -> Vec<DamageType> {
    let mut known: Vec<(DamageType, f32)> = TYPES
        .iter()
        .filter_map(|t| shares.hit(*t).map(|s| (*t, s)))
        .collect();
    if known.len() < 2 {
        return Vec::new();
    }
    known.sort_by(|a, b| b.1.total_cmp(&a.1));
    let best = known[0].1;
    let middle = known[known.len() / 2].1;
    if best < middle * choose::CLEARLY_BETTER {
        // Armour hides what a spell would do: a creature that takes all of a few elements and
        // less of the rest is weak to those, whatever its armour does to a blow.
        return weak_to_spells(shares);
    }
    known
        .into_iter()
        .take_while(|(_, s)| *s >= best * 0.9)
        .take(3)
        .map(|(t, _)| t)
        .collect()
}

/// The elements a row's resistances alone say the creature is weak to: those that get through
/// as well as the best does, when it is clearly more than the worst. Nether is left out unless
/// it gets through better than the rest, as nearly every row says 1.0 of it for want of a
/// resistance. At most three.
fn weak_to_spells(shares: &Shares) -> Vec<DamageType> {
    use DamageType::{Acid, Cold, Fire, Lightning, Nether};
    let mut known: Vec<(DamageType, f32)> = [Fire, Cold, Acid, Lightning, Nether]
        .into_iter()
        .filter_map(|t| shares.spell(t).map(|s| (t, s)))
        .collect();
    let elements = known.iter().filter(|(t, _)| *t != Nether);
    let worst = elements
        .clone()
        .map(|(_, s)| *s)
        .fold(f32::INFINITY, f32::min);
    let best_element = elements.map(|(_, s)| *s).fold(0.0, f32::max);
    if known.iter().filter(|(t, _)| *t != Nether).count() < 2
        || best_element < worst * choose::CLEARLY_BETTER
    {
        return Vec::new();
    }
    let nether_leads = known
        .iter()
        .any(|(t, s)| *t == Nether && *s > best_element + 0.02);
    if !nether_leads {
        known.retain(|(t, _)| *t != Nether);
    }
    known.sort_by(|a, b| b.1.total_cmp(&a.1));
    let best = known[0].1;
    known
        .into_iter()
        .take_while(|(_, s)| *s >= best * 0.97)
        .take(3)
        .map(|(t, _)| t)
        .collect()
}

/// The row in a sentence for the Monsters tab and the monster's tooltip: "Weak to fire and
/// acid." A learned row says so.
#[must_use]
pub fn words(shares: &Shares, origin: Origin) -> String {
    let weak = weak_to(shares);
    let names: Vec<String> = weak.iter().map(|t| t.name().to_lowercase()).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let line = if refs.is_empty() {
        "No clear weakness.".to_owned()
    } else {
        format!("Weak to {}.", crate::combat::and_list(&refs))
    };
    match origin {
        Origin::Learned => format!("{line} Learned from your own fights."),
        Origin::Seeded => format!("{line} From the damage records you imported."),
        Origin::Species => format!("{line} Judged from others of its kind."),
        Origin::World | Origin::Pyreal => line,
    }
}
