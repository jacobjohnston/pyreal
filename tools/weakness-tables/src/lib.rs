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
//!
//! Armour a creature always wears (its create list's wielded items that are not rolled) adds to the
//! parts it covers, as `Creature_BodyPart.GetEffectiveArmorVsType` does: each piece's `ArmorLevel`
//! times its own `ArmorModVs*`, clamped to -2..2. The pieces are chosen as `SelectWieldedClothing`
//! and `SelectWieldedArmor` choose them. Rolled armour and wielded treasure are left out.

pub mod sql;

use std::collections::{BTreeMap, HashMap};

use pyreal_automation::weakness::{Row, Shares, Table};

use sql::{Reader, Statement, Value};

/// The tables a creature's shares are read from.
pub const TABLES: [&str; 7] = [
    "weenie",
    "weenie_properties_create_list",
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

/// The weenie type of armour and clothing.
pub const CLOTHING: u32 = 2;
/// Int property: the body it covers (`CoverageMask`).
pub const CLOTHING_PRIORITY: u32 = 4;
/// Int property: where it is worn (`EquipMask`).
pub const VALID_LOCATIONS: u32 = 9;
/// Int property: its armour level.
pub const ARMOR_LEVEL: u32 = 28;

/// Create list destinations: wielded, and rolled when the shade is not 0.
const WIELD: u32 = 2;
const TREASURE: u32 = 8;

/// `CoverageMask` groups.
const UNDERWEAR: u32 = 0x7E;
const UNDERWEAR_PANTS: u32 = 0x06;
const UNDERWEAR_SHIRT: u32 = 0x68;
const OUTERWEAR: u32 = 0x1_FF00;
/// `EquipMask::Cloak`.
const CLOAK: u32 = 0x0800_0000;
/// `SelectWieldedArmor`'s slots in its order (head, chest, upper arms, lower arms, hands, upper
/// legs, abdomen, lower legs, feet), as `EquipMask` bits.
const ARMOR_SLOTS: [u32; 9] = [
    0x1, 0x202, 0x808, 0x1010, 0x20, 0x2040, 0x400, 0x4080, 0x100,
];

/// `Resist*` for slash, pierce, bludgeon, fire, cold, acid, lightning, nether.
pub const RESIST: [u32; 8] = [64, 65, 66, 67, 68, 69, 70, 166];
/// `ArmorModVs*` in the same order (the game numbers cold before fire here).
pub const ARMOR_VS: [u32; 8] = [13, 14, 15, 17, 16, 18, 19, 165];

/// Which server's rules a table is for. They differ in one place: a worn piece with no
/// `ArmorModVsNether` counts 0 against nether on ACE and 1 on Empyrean (its V273).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Server {
    #[default]
    Empyrean,
    Ace,
}

/// The body a combat body part's armour covers (`BodyParts.GetCoverageMask`), by part key.
#[must_use]
pub fn coverage(part: u32) -> u32 {
    match part {
        0 => 0x4000,
        1 => 0x408,
        2 => 0x810,
        3 => 0x1020,
        4 => 0x2040,
        5 => 0x8000,
        6 => 0x102,
        7 => 0x204,
        8 => 0x1_0000,
        _ => 0,
    }
}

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
    /// As armour: `ClothingPriority`, `ValidLocations` and `ArmorLevel`.
    pub clothing_priority: u32,
    pub valid_locations: u32,
    pub armor_level: f64,
    /// The create list's wielded items that are always made, in its order.
    pub wield_list: Vec<u32>,
}

impl Creature {
    fn float(&self, key: u32) -> f64 {
        self.floats.get(&key).copied().unwrap_or(1.0)
    }

    /// The shares of a blow and of a spell, by `pyreal_automation::weakness::TYPES`, wearing
    /// nothing.
    #[must_use]
    pub fn shares(&self) -> ([f64; 8], [f64; 8]) {
        self.shares_wearing(&[], Server::default())
    }

    /// What a worn piece adds to a part's armour against type `t`.
    fn worn_armor(&self, t: usize, server: Server) -> f64 {
        let none = if t == 7 && server == Server::Empyrean {
            1.0
        } else {
            0.0
        };
        let vs = self.floats.get(&ARMOR_VS[t]).copied().unwrap_or(none);
        self.armor_level * vs.clamp(-2.0, 2.0)
    }

    /// The shares wearing `worn`, each piece adding to the parts its `ClothingPriority` covers.
    #[must_use]
    pub fn shares_wearing(&self, worn: &[&Creature], server: Server) -> ([f64; 8], [f64; 8]) {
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
                    .iter()
                    .map(|(&k, p)| {
                        let layers: f64 = worn
                            .iter()
                            .filter(|w| w.clothing_priority & coverage(k) != 0)
                            .map(|w| w.worn_armor(t, server))
                            .sum();
                        p.chance[q].max(0.0) / total * armor_mod(p.base_armor * vs + layers)
                    })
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
    /// Whose rules worn armour follows.
    pub server: Server,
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
                            "weenie_properties_int" => {
                                w.species = None;
                                w.clothing_priority = 0;
                                w.valid_locations = 0;
                                w.armor_level = 0.0;
                            }
                            "weenie_properties_create_list" => w.wield_list.clear(),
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
            if table == "weenie_properties_create_list" {
                let n = |c: &str| at(row, c).and_then(|v| v.number()).unwrap_or(0.0);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let (dest, wcid) = (n("destination_Type") as u32, n("weenie_Class_Id") as u32);
                let rolled = dest & TREASURE != 0 && n("shade") != 0.0;
                if dest & WIELD != 0 && !rolled && wcid != 0 {
                    w.wield_list.push(wcid);
                }
                continue;
            }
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
                "weenie_properties_int" if key == ARMOR_LEVEL => {
                    w.armor_level = value.number().unwrap_or(0.0);
                }
                "weenie_properties_int" if key == CLOTHING_PRIORITY || key == VALID_LOCATIONS => {
                    // Masks a signed int column may hold with the top bit set.
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let bits = value.number().unwrap_or(0.0) as i64 as u32;
                    if key == CLOTHING_PRIORITY {
                        w.clothing_priority = bits;
                    } else {
                        w.valid_locations = bits;
                    }
                }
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

    /// The pieces of its wield list a creature wears, chosen as `SelectWieldedClothing` (pants,
    /// shirt, cloak) and then `SelectWieldedArmor` (outerwear by armour level, then by the places
    /// it fits, slot by slot) choose them; a piece is refused when it covers what a worn piece
    /// covers. Ties fall as a stable sort leaves them.
    #[must_use]
    pub fn worn(&self, c: &Creature) -> Vec<&Creature> {
        let items: Vec<&Creature> = c
            .wield_list
            .iter()
            .filter_map(|id| self.weenies.get(id))
            .filter(|w| w.kind == CLOTHING)
            .collect();
        let mut worn: Vec<usize> = Vec::new();
        let wear = |i: usize, worn: &mut Vec<usize>| {
            let cp = items[i].clothing_priority;
            if !worn.contains(&i) && worn.iter().all(|&e| items[e].clothing_priority & cp == 0) {
                worn.push(i);
            }
        };
        let by_places = |list: &mut Vec<usize>| {
            list.sort_by_key(|&i| items[i].valid_locations.count_ones());
            list.reverse();
        };

        let mut clothing: Vec<usize> = (0..items.len())
            .filter(|&i| {
                items[i].clothing_priority & UNDERWEAR != 0 || items[i].valid_locations & CLOAK != 0
            })
            .collect();
        by_places(&mut clothing);
        let first = |mask: u32, of: fn(&Creature) -> u32| {
            clothing.iter().copied().find(|&i| of(items[i]) & mask != 0)
        };
        let pants = first(UNDERWEAR_PANTS, |w| w.clothing_priority);
        let shirt = first(UNDERWEAR_SHIRT, |w| w.clothing_priority);
        let cloak = first(CLOAK, |w| w.valid_locations);
        for i in [pants, shirt, cloak].into_iter().flatten() {
            wear(i, &mut worn);
        }

        let mut armor: Vec<usize> = (0..items.len())
            .filter(|&i| items[i].clothing_priority & OUTERWEAR != 0)
            .collect();
        by_places(&mut armor);
        armor.sort_by(|&a, &b| items[a].armor_level.total_cmp(&items[b].armor_level));
        armor.reverse();
        for slot in ARMOR_SLOTS {
            for &i in armor
                .iter()
                .filter(|&&i| items[i].valid_locations & slot != 0)
            {
                wear(i, &mut worn);
            }
        }
        worn.into_iter().map(|i| items[i]).collect()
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
                let (hit, spell) = c.shares_wearing(&self.worn(c), self.server);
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
