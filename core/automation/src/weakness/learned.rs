//! Rows learned in play: the damage of each type the character's blows did to each creature,
//! kept per world. A type's share is the creature's damage per blow over the character's damage
//! per blow of that type on every creature in the book, once enough blows have landed. A seed of
//! damage records imported from another tool is a layer of its own beside them: counted with
//! them, never written into the book's file, and replaced whole when the seed changes.

use std::collections::HashMap;

use pyreal_plugin_api::combat::DamageType;

use super::{slot, Shares, FORMAT};

/// Blows of a type before its share is used.
pub const MIN_BLOWS: u32 = 5;

/// Where a row learned from the character's own blows comes from.
pub const PLAY: &str = "play";

/// Blows of one type and the damage they did in all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tally {
    pub hits: u32,
    pub total: u64,
}

impl Tally {
    fn add(&mut self, o: Self) {
        self.hits = self.hits.saturating_add(o.hits);
        self.total = self.total.saturating_add(o.total);
    }

    #[allow(clippy::cast_precision_loss)]
    fn mean(self) -> Option<f64> {
        (self.hits > 0).then(|| self.total as f64 / f64::from(self.hits))
    }
}

/// What the book holds of one creature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnedRow {
    pub wcid: Option<u32>,
    pub name: String,
    /// [`PLAY`], or where a seed came from.
    pub source: String,
    /// By [`super::TYPES`].
    pub tallies: [Tally; 8],
}

/// One world's learned rows.
#[derive(Debug, Clone, Default)]
pub struct Learned {
    pub world: String,
    rows: Vec<LearnedRow>,
    by_wcid: HashMap<u32, usize>,
    by_name: HashMap<String, usize>,
    /// Every row's blows by type, what a row's are measured against.
    all: [Tally; 8],
    changed: bool,
    /// The imported seed's rows, kept apart.
    seed: Vec<LearnedRow>,
    seed_by_wcid: HashMap<u32, usize>,
    seed_by_name: HashMap<String, usize>,
    seed_all: [Tally; 8],
}

impl PartialEq for Learned {
    fn eq(&self, o: &Self) -> bool {
        self.world == o.world && self.rows == o.rows
    }
}

impl Learned {
    #[must_use]
    pub fn new(world: &str) -> Self {
        Self {
            world: world.to_owned(),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn rows(&self) -> &[LearnedRow] {
        &self.rows
    }

    /// Changed since [`Self::saved`].
    #[must_use]
    pub fn changed(&self) -> bool {
        self.changed
    }

    pub fn saved(&mut self) {
        self.changed = false;
    }

    fn find(&self, wcid: Option<u32>, name: &str) -> Option<usize> {
        wcid.and_then(|w| self.by_wcid.get(&w))
            .copied()
            .filter(|i| self.rows[*i].name.eq_ignore_ascii_case(name))
            .or_else(|| self.by_name.get(&name.to_lowercase()).copied())
    }

    /// The row for a creature, by its weenie class id with its name, else by its name.
    #[must_use]
    pub fn row(&self, wcid: Option<u32>, name: &str) -> Option<&LearnedRow> {
        self.find(wcid, name).map(|i| &self.rows[i])
    }

    /// One blow of `damage` the character landed on the creature, for `amount`.
    pub fn note(&mut self, wcid: Option<u32>, name: &str, damage: DamageType, amount: u32) {
        let Some(k) = slot(damage) else {
            return;
        };
        let mut tallies = [Tally::default(); 8];
        tallies[k] = Tally {
            hits: 1,
            total: u64::from(amount),
        };
        self.add(LearnedRow {
            wcid,
            name: name.to_owned(),
            source: PLAY.to_owned(),
            tallies,
        });
    }

    /// Merge `row` into the book: its blows are added to the creature's, and a row learned in
    /// play takes a seed's source.
    pub fn add(&mut self, row: LearnedRow) {
        if row.name.trim().is_empty() {
            return;
        }
        for (a, t) in self.all.iter_mut().zip(row.tallies) {
            a.add(t);
        }
        self.changed = true;
        if let Some(i) = self.find(row.wcid, &row.name) {
            let r = &mut self.rows[i];
            for (a, t) in r.tallies.iter_mut().zip(row.tallies) {
                a.add(t);
            }
            if r.wcid.is_none() {
                r.wcid = row.wcid;
                if let Some(w) = row.wcid {
                    self.by_wcid.entry(w).or_insert(i);
                }
            }
            if r.source == PLAY && row.source != PLAY {
                r.source = row.source;
            }
            return;
        }
        let i = self.rows.len();
        if let Some(w) = row.wcid {
            self.by_wcid.entry(w).or_insert(i);
        }
        self.by_name.entry(row.name.to_lowercase()).or_insert(i);
        self.rows.push(row);
    }

    /// The seed's rows: replaces the last seed's, and is never written into the book's file.
    pub fn set_seed(&mut self, rows: Vec<LearnedRow>) {
        self.seed.clear();
        self.seed_by_wcid.clear();
        self.seed_by_name.clear();
        self.seed_all = [Tally::default(); 8];
        for r in rows {
            if r.name.trim().is_empty() {
                continue;
            }
            for (a, t) in self.seed_all.iter_mut().zip(r.tallies) {
                a.add(t);
            }
            let i = self.seed.len();
            if let Some(w) = r.wcid {
                self.seed_by_wcid.entry(w).or_insert(i);
            }
            self.seed_by_name.entry(r.name.to_lowercase()).or_insert(i);
            self.seed.push(r);
        }
    }

    /// The seed's rows.
    #[must_use]
    pub fn seed(&self) -> &[LearnedRow] {
        &self.seed
    }

    fn seed_row(&self, wcid: Option<u32>, name: &str) -> Option<&LearnedRow> {
        wcid.and_then(|w| self.seed_by_wcid.get(&w))
            .copied()
            .filter(|i| self.seed[*i].name.eq_ignore_ascii_case(name))
            .or_else(|| self.seed_by_name.get(&name.to_lowercase()).copied())
            .map(|i| &self.seed[i])
    }

    /// Whether the book or the seed has a creature named `name`.
    #[must_use]
    pub fn knows(&self, name: &str) -> bool {
        self.row(None, name).is_some() || self.seed_row(None, name).is_some()
    }

    /// Whether a creature's row comes from the seed alone, with no blow of the character's.
    #[must_use]
    pub fn seeded_only(&self, wcid: Option<u32>, name: &str) -> bool {
        self.row(wcid, name).is_none() && self.seed_row(wcid, name).is_some()
    }

    /// The shares the book and the seed give a creature together: each type with [`MIN_BLOWS`]
    /// blows, against the blows of that type on every creature. `None` with no type learned.
    #[must_use]
    pub fn shares(&self, wcid: Option<u32>, name: &str) -> Option<Shares> {
        let own = self.row(wcid, name).map(|r| r.tallies);
        let seeded = self.seed_row(wcid, name).map(|r| r.tallies);
        if own.is_none() && seeded.is_none() {
            return None;
        }
        let mut s = Shares::default();
        let mut any = false;
        for i in 0..8 {
            let mut t = own.map_or_else(Tally::default, |o| o[i]);
            t.add(seeded.map_or_else(Tally::default, |o| o[i]));
            if t.hits < MIN_BLOWS {
                continue;
            }
            let mut every = self.all[i];
            every.add(self.seed_all[i]);
            let (Some(mine), Some(every)) = (t.mean(), every.mean()) else {
                continue;
            };
            if every <= 0.0 {
                continue;
            }
            #[allow(clippy::cast_possible_truncation)]
            let v = Some((mine / every) as f32);
            s.hit[i] = v;
            s.spell[i] = v;
            any = true;
        }
        any.then_some(s)
    }

    /// The book as its file holds it, which [`Self::read`] reads back the same.
    #[must_use]
    pub fn write(&self) -> String {
        let mut out = String::from(
            "# Weakness rows learned in play: the blows of each type landed on each creature and\n\
             # the damage they did in all, as hits:damage.\n",
        );
        out.push_str(&format!("format = {FORMAT}\n"));
        out.push_str(&format!("world = {}\n", self.world.replace('\n', " ")));
        out.push_str("---\n");
        out.push_str(
            "# wcid\tname\tsource\tslash pierce bludgeon fire cold acid lightning nether\n",
        );
        for r in &self.rows {
            out.push_str(&r.wcid.map_or_else(|| "-".to_owned(), |w| w.to_string()));
            for v in [&r.name, &r.source] {
                out.push('\t');
                out.push_str(&v.replace(['\t', '\n'], " "));
            }
            for t in r.tallies {
                out.push_str(&format!("\t{}:{}", t.hits, t.total));
            }
            out.push('\n');
        }
        out
    }

    /// A book from its file.
    ///
    /// # Errors
    /// What is wrong and on which line.
    pub fn read(text: &str) -> Result<Self, String> {
        let mut book = Self::default();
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
                } else if let Some((k, v)) = line.split_once('=') {
                    match k.trim() {
                        "format" => {
                            let f: u32 = v
                                .trim()
                                .parse()
                                .map_err(|_| format!("line {n}: the format is not a number"))?;
                            if f > FORMAT {
                                return Err(format!(
                                    "the file is format {f}, newer than this Pyreal reads ({FORMAT})"
                                ));
                            }
                            format = Some(f);
                        }
                        "world" => v.trim().clone_into(&mut book.world),
                        _ => {}
                    }
                } else {
                    return Err(format!("line {n}: expected a key = value line or ---"));
                }
                continue;
            }
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() != 11 {
                return Err(format!("line {n}: {} values, not 11", f.len()));
            }
            let wcid =
                match f[0].trim() {
                    "-" | "" => None,
                    v => Some(v.parse().map_err(|_| {
                        format!("line {n}: the weenie class id {v:?} is not a number")
                    })?),
                };
            let mut tallies = [Tally::default(); 8];
            for (i, t) in tallies.iter_mut().enumerate() {
                let cell = f[3 + i].trim();
                let (h, d) = cell
                    .split_once(':')
                    .and_then(|(h, d)| Some((h.parse().ok()?, d.parse().ok()?)))
                    .ok_or_else(|| format!("line {n}: {cell:?} is not hits:damage"))?;
                *t = Tally { hits: h, total: d };
            }
            book.add(LearnedRow {
                wcid,
                name: f[1].trim().to_owned(),
                source: f[2].trim().to_owned(),
                tallies,
            });
        }
        if format.is_none() {
            return Err("the file has no format line".into());
        }
        book.changed = false;
        Ok(book)
    }
}
