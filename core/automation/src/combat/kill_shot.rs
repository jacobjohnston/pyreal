//! What the character's attack spells do to each kind of monster, kept across sessions, for the
//! kill shot: as RynthAi's MonsterDamageStore, the damage one cast of a spell from a caster does
//! to a monster and how many of those casts it takes to kill one, both running averages. A cast
//! seen to be the killing one lets the fight turn to the next monster while it is in the air.

use std::collections::BTreeMap;

/// How much each new sample moves an average (RynthAi's `Alpha`).
const ALPHA: f32 = 0.25;

/// What the averages are kept by: the caster, the monster (its weenie class where known, else its
/// name) and the spell.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub weapon: u32,
    pub monster: String,
    pub spell: u32,
}

impl Key {
    /// The key for a monster of weenie class `wcid`, else of `name`.
    #[must_use]
    pub fn new(weapon: u32, wcid: Option<u32>, name: &str, spell: u32) -> Self {
        let monster = match wcid {
            Some(w) => format!("#{w}"),
            None => name.trim().to_lowercase(),
        };
        Self {
            weapon,
            monster,
            spell,
        }
    }
}

/// One caster, monster and spell.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    /// The monster's name as last seen, for the file.
    pub name: String,
    /// The damage of one cast, and how many casts taught it.
    pub damage: f32,
    pub hits: u32,
    /// The casts it takes to kill one, and how many kills taught it.
    pub casts: f32,
    pub kills: u32,
}

/// The damage book.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DamageBook {
    rows: BTreeMap<Key, Row>,
    changed: bool,
}

fn average(old: f32, samples: u32, new: f32) -> f32 {
    if samples == 0 {
        new
    } else {
        old + ALPHA * (new - old)
    }
}

impl DamageBook {
    /// A cast that did `amount` damage.
    pub fn hit(&mut self, key: Key, name: &str, amount: f32) {
        let r = self.rows.entry(key).or_default();
        r.name = name.to_owned();
        r.damage = average(r.damage, r.hits, amount);
        r.hits = r.hits.saturating_add(1);
        self.changed = true;
    }

    /// A kill that took `casts` casts of the key's spell.
    pub fn kill(&mut self, key: Key, name: &str, casts: u32) {
        if casts == 0 {
            return;
        }
        let r = self.rows.entry(key).or_default();
        r.name = name.to_owned();
        #[allow(clippy::cast_precision_loss)]
        let n = casts as f32;
        r.casts = average(r.casts, r.kills, n);
        r.kills = r.kills.saturating_add(1);
        self.changed = true;
    }

    #[must_use]
    pub fn row(&self, key: &Key) -> Option<&Row> {
        self.rows.get(key)
    }

    /// Whether anything was learned since it was last written.
    #[must_use]
    pub fn changed(&self) -> bool {
        self.changed
    }

    pub fn saved(&mut self) {
        self.changed = false;
    }

    /// The book as lines, `D|weapon|monster|name|spell|damage|hits|casts|kills`.
    #[must_use]
    pub fn write(&self) -> String {
        let mut out = String::from("# What this character's attack spells do to each monster.\n");
        for (k, r) in &self.rows {
            out.push_str(&format!(
                "D|{}|{}|{}|{}|{:.1}|{}|{:.2}|{}\n",
                k.weapon,
                k.monster.replace('|', " "),
                r.name.replace('|', " "),
                k.spell,
                r.damage,
                r.hits,
                r.casts,
                r.kills
            ));
        }
        out
    }

    /// The book from its lines; a line it can't read is passed over.
    #[must_use]
    pub fn read(text: &str) -> Self {
        let mut rows = BTreeMap::new();
        for line in text.lines() {
            let f: Vec<&str> = line.trim().split('|').collect();
            let [tag, weapon, monster, name, spell, damage, hits, casts, kills] = f[..] else {
                continue;
            };
            if tag != "D" {
                continue;
            }
            let (Ok(weapon), Ok(spell), Ok(damage), Ok(hits), Ok(casts), Ok(kills)) = (
                weapon.parse(),
                spell.parse(),
                damage.parse(),
                hits.parse(),
                casts.parse(),
                kills.parse(),
            ) else {
                continue;
            };
            rows.insert(
                Key {
                    weapon,
                    monster: monster.to_owned(),
                    spell,
                },
                Row {
                    name: name.to_owned(),
                    damage,
                    hits,
                    casts,
                    kills,
                },
            );
        }
        Self {
            rows,
            changed: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn averages_move_a_quarter_of_the_way_and_the_book_reads_back() {
        let mut b = DamageBook::default();
        let k = Key::new(7, Some(1234), "Drudge Skulker", 99);
        b.hit(k.clone(), "Drudge Skulker", 100.0);
        b.hit(k.clone(), "Drudge Skulker", 200.0);
        b.kill(k.clone(), "Drudge Skulker", 3);
        let r = b.row(&k).expect("a row");
        assert!((r.damage - 125.0).abs() < 0.01);
        assert_eq!((r.hits, r.kills), (2, 1));
        assert!((r.casts - 3.0).abs() < 0.01);
        assert!(b.changed());
        let back = DamageBook::read(&b.write());
        assert_eq!(back.row(&k), Some(r));
        assert!(!back.changed());
        // A monster of no known class goes by its name.
        assert_eq!(
            Key::new(7, None, " Drudge Skulker", 99).monster,
            "drudge skulker"
        );
    }
}
