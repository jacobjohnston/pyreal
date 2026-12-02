//! The weakness table generator: reads a world database in ACE's SQL form and writes, for each
//! creature, the share of a blow and of a spell of each damage type that gets through its
//! resistance and armour.
//!
//! **Depends on** `pyreal-automation` (the table and its file). **Used by** nothing: it is run by
//! hand to make the tables Pyreal ships (`core/automation/src/weakness/tables/`), and a world's
//! operator can run it over the world's own database to publish its table.
//!
//! **Must never** be depended on by the client: it reads world databases, which never ship.
//!
//! [`sql`] reads the dump's statements, [`World`] keeps what they say of each creature, and
//! [`World::rows`] works the shares as the server does: a blow's damage is multiplied by the
//! creature's resistance to the type (`Resist*`, float properties 64 to 70 and 166) and by what
//! the armour of the body part it lands on lets through, `200/3 / (200/3 + AL)` for an armour level
//! `AL` above 0 and `1 - AL / (200/3)` below, where `AL` is the part's base armour times the
//! creature's `ArmorModVs*` (float properties 13 to 19 and 165). The part is drawn by the hit
//! chances of the quadrant struck; the share averages over the twelve quadrants that have parts. A
//! war or void spell is not stopped by armour, so its share is the resistance alone.

pub mod sql;

use std::collections::{BTreeMap, HashMap};

use pyreal_automation::weakness::{Row, Shares, Table};

use sql::{Reader, Statement, Value};

/// The tables a creature's shares are read from.
pub const TABLES: [&str; 6] = [
    "weenie",
    "weenie_properties_int",
    "weenie_properties_float",
    "weenie_properties_string",
    "weenie_properties_bool",
    "weenie_properties_body_part",
];

/// The weenie type of a creature.
pub const CREATURE: u32 = 10;
/// Int property: the creature type (species).
pub const CREATURE_TYPE: u32 = 2;
/// String property: the name.
pub const NAME: u32 = 1;
/// Bool property: it can be attacked.
pub const ATTACKABLE: u32 = 19;

/// `Resist*` for slash, pierce, bludgeon, fire, cold, acid, lightning, nether.
pub const RESIST: [u32; 8] = [64, 65, 66, 67, 68, 69, 70, 166];
/// `ArmorModVs*` in the same order (the game numbers cold before fire here).
pub const ARMOR_VS: [u32; 8] = [13, 14, 15, 17, 16, 18, 19, 165];

/// The server's armour constant.
const ARMOR_MOD: f64 = 200.0 / 3.0;

/// The share of a blow an armour level lets through.
#[must_use]
pub fn armor_mod(level: f64) -> f64 {
    if level > 0.0 {
        ARMOR_MOD / (level + ARMOR_MOD)
    } else if level < 0.0 {
        1.0 - level / ARMOR_MOD
    } else {
        1.0
    }
}

/// One body part: its base armour and its hit chance from each quadrant (high, middle, low;
/// left then right; front then back, as the database lists them).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Part {
    pub base_armor: f64,
    pub chance: [f64; 12],
}

/// What the dump says of one weenie.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Creature {
    pub wcid: u32,
    pub kind: u32,
    pub name: Option<String>,
    pub species: Option<u32>,
    pub attackable: Option<bool>,
    pub floats: BTreeMap<u32, f64>,
    /// By part key.
    pub parts: BTreeMap<u32, Part>,
}

impl Creature {
    fn float(&self, key: u32) -> f64 {
        self.floats.get(&key).copied().unwrap_or(1.0)
    }

    /// The shares of a blow and of a spell, by `pyreal_automation::weakness::TYPES`.
    #[must_use]
    pub fn shares(&self) -> ([f64; 8], [f64; 8]) {
        let mut hit = [0.0; 8];
        let mut spell = [0.0; 8];
        for t in 0..8 {
            let resist = self.float(RESIST[t]).max(0.0);
            let vs = self.float(ARMOR_VS[t]);
            let mut sum = 0.0;
            let mut quadrants = 0u32;
            for q in 0..12 {
                let total: f64 = self.parts.values().map(|p| p.chance[q].max(0.0)).sum();
                if total <= 0.0 {
                    continue;
                }
                quadrants += 1;
                sum += self
                    .parts
                    .values()
                    .map(|p| p.chance[q].max(0.0) / total * armor_mod(p.base_armor * vs))
                    .sum::<f64>();
            }
            let through = if quadrants == 0 {
                1.0
            } else {
                sum / f64::from(quadrants)
            };
            hit[t] = resist * through;
            spell[t] = resist;
        }
        (hit, spell)
    }
}

/// Every weenie the dumps described, as they stand after each statement.
#[derive(Debug, Default)]
pub struct World {
    pub weenies: HashMap<u32, Creature>,
    columns: HashMap<String, Vec<String>>,
    /// Statements read, for the report.
    pub statements: usize,
}

fn column(cols: &[String], name: &str) -> Option<usize> {
    cols.iter().position(|c| c.eq_ignore_ascii_case(name))
}

impl World {
    /// Read a dump into the world: a base database, then any patches in order.
    pub fn read(&mut self, dump: &[u8]) {
        let mut r = Reader::new(dump, &TABLES, std::mem::take(&mut self.columns));
        for s in r.by_ref() {
            self.statements += 1;
            self.apply(s);
        }
        self.columns = r.into_columns();
    }

    fn apply(&mut self, s: Statement) {
        match s {
            Statement::Delete {
                table,
                column,
                value,
            } => {
                let Some(id) = value.id() else { return };
                if table == "weenie" && column.eq_ignore_ascii_case("class_Id") {
                    self.weenies.remove(&id);
                } else if column.eq_ignore_ascii_case("object_Id") {
                    if let Some(w) = self.weenies.get_mut(&id) {
                        match table.as_str() {
                            "weenie_properties_body_part" => w.parts.clear(),
                            "weenie_properties_float" => w.floats.clear(),
                            "weenie_properties_string" => w.name = None,
                            "weenie_properties_int" => w.species = None,
                            "weenie_properties_bool" => w.attackable = None,
                            _ => {}
                        }
                    }
                }
            }
            Statement::Insert {
                table,
                columns,
                rows,
            } => self.insert(&table, &columns, &rows),
        }
    }

    fn insert(&mut self, table: &str, cols: &[String], rows: &[Vec<Value>]) {
        let at = |row: &[Value], name: &str| column(cols, name).and_then(|i| row.get(i).cloned());
        for row in rows {
            if table == "weenie" {
                let (Some(id), Some(kind)) = (
                    at(row, "class_Id").and_then(|v| v.id()),
                    at(row, "type").and_then(|v| v.id()),
                ) else {
                    continue;
                };
                let w = self.weenies.entry(id).or_default();
                w.wcid = id;
                w.kind = kind;
                continue;
            }
            let Some(id) = at(row, "object_Id").and_then(|v| v.id()) else {
                continue;
            };
            let w = self.weenies.entry(id).or_insert_with(|| Creature {
                wcid: id,
                ..Creature::default()
            });
            if table == "weenie_properties_body_part" {
                let n = |c: &str| at(row, c).and_then(|v| v.number()).unwrap_or(0.0);
                let key = at(row, "key").and_then(|v| v.id()).unwrap_or(0);
                let names = [
                    "h_l_f", "m_l_f", "l_l_f", "h_r_f", "m_r_f", "l_r_f", "h_l_b", "m_l_b",
                    "l_l_b", "h_r_b", "m_r_b", "l_r_b",
                ];
                w.parts.insert(
                    key,
                    Part {
                        base_armor: n("base_Armor"),
                        chance: names.map(n),
                    },
                );
                continue;
            }
            let (Some(key), Some(value)) = (at(row, "type").and_then(|v| v.id()), at(row, "value"))
            else {
                continue;
            };
            match table {
                "weenie_properties_int" if key == CREATURE_TYPE => w.species = value.id(),
                "weenie_properties_string" if key == NAME => w.name = Some(value.text()),
                "weenie_properties_bool" if key == ATTACKABLE => w.attackable = Some(value.truth()),
                "weenie_properties_float" if RESIST.contains(&key) || ARMOR_VS.contains(&key) => {
                    if let Some(v) = value.number() {
                        w.floats.insert(key, v);
                    }
                }
                _ => {}
            }
        }
    }

    /// The creatures a player can fight: weenies of the creature type, named, with a species or
    /// body parts, and not marked as not attackable. By weenie class id.
    #[must_use]
    pub fn creatures(&self) -> Vec<&Creature> {
        let mut out: Vec<&Creature> = self
            .weenies
            .values()
            .filter(|w| {
                w.kind == CREATURE
                    && w.attackable != Some(false)
                    && w.name.as_deref().is_some_and(|n| !n.trim().is_empty())
                    && (w.species.is_some() || !w.parts.is_empty())
            })
            .collect();
        out.sort_by_key(|w| w.wcid);
        out
    }

    /// The table rows: each creature's shares, to three decimals.
    #[must_use]
    pub fn rows(&self) -> Vec<Row> {
        // Rounded as the file writes them, so a table reads back as it was made.
        #[allow(clippy::cast_possible_truncation)]
        let f = |a: [f64; 8]| a.map(|v| ((v * 1000.0).round() / 1000.0) as f32);
        self.creatures()
            .into_iter()
            .map(|c| {
                let (hit, spell) = c.shares();
                Row {
                    wcid: Some(c.wcid),
                    name: c.name.clone().unwrap_or_default().trim().to_owned(),
                    species: c.species,
                    shares: Shares::known(f(hit), f(spell)),
                }
            })
            .collect()
    }

    /// The world as a table.
    #[must_use]
    pub fn table(&self, world: &str, era: &str, made: &str, source: &str) -> Table {
        Table::new(world, era, made, source, self.rows())
    }
}

#[cfg(test)]
mod tests;
