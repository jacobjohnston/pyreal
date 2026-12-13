//! A pet essence's stats as RynthAi's Pets tab shows them in three lines (`MiniRemote/
//! PetStats.cs`, after UtilityBelt's Pets tab). The first line holds its name, bond, level and
//! craft. The second holds its sex, growth, mutations, potency, mastery and damage type. The
//! third holds its ratings, its uses and its breeding. The properties are ACECustom's pet
//! qualities, and most of them come with the essence's appraisal.

/// Property numbers, as the client keeps them.
pub mod props {
    pub const DAMAGE_TYPE: u32 = 45;
    pub const MAX_STRUCTURE: u32 = 91;
    pub const STRUCTURE: u32 = 92;
    pub const WORKMANSHIP: u32 = 105;
    pub const SUMMONING_MASTERY: u32 = 362;
    pub const USE_LEVEL_REQUIREMENT: u32 = 364;
    pub const USE_REQUIRES_LEVEL: u32 = 369;
    pub const GEAR_DAMAGE: u32 = 370;
    pub const GEAR_DAMAGE_RESIST: u32 = 371;
    pub const GEAR_CRIT: u32 = 372;
    pub const GEAR_CRIT_RESIST: u32 = 373;
    pub const GEAR_CRIT_DAMAGE: u32 = 374;
    pub const GEAR_CRIT_DAMAGE_RESIST: u32 = 375;
    pub const DAMAGE_RATING: u32 = 307;
    pub const DAMAGE_RESIST_RATING: u32 = 308;
    pub const CRIT_RATING: u32 = 313;
    pub const CRIT_DAMAGE_RATING: u32 = 314;
    pub const CRIT_RESIST_RATING: u32 = 315;
    pub const CRIT_DAMAGE_RESIST_RATING: u32 = 316;
    pub const BOND_LEVEL: u32 = 9053;
    pub const CAPTURED_DAMAGE_TYPE: u32 = 9054;
    pub const POTENCY_STORED: u32 = 9056;
    pub const MALE_BREEDING_CHARGES: u32 = 9057;
    pub const MUT_DAMAGE: u32 = 9070;
    pub const MUT_DAMAGE_RESIST: u32 = 9071;
    pub const MUT_CRIT: u32 = 9072;
    pub const MUT_VITALITY: u32 = 9073;
    pub const MUT_POTENCY: u32 = 9074;
    pub const MUTATION_COUNT: u32 = 9075;
    pub const MATURITY_KILLS: u32 = 9077;
    /// A float.
    pub const NEXT_BREEDING_TIME: u32 = 9056;
    /// Bools.
    pub const NEUTERED: u32 = 9051;
    pub const MALE_OVERRIDE: u32 = 50053;
    pub const JUVENILE: u32 = 50054;
}

/// Potency's ACE defaults: the most active, the bond each point takes, and the damage a point
/// gives in percent.
const POTENCY_CAP: i32 = 150;
const POTENCY_BOND: i32 = 10;
const POTENCY_DAMAGE: f64 = 2.0;
/// A male's most breeding charges, ACE's default.
const MALE_CHARGES: i32 = 10;

/// What the client was sent of one essence.
#[derive(Debug, Clone, Default)]
pub struct PetReads {
    pub id: u32,
    pub name: String,
    pub appraised: bool,
    /// Its int properties, by number.
    pub ints: Vec<(u32, i32)>,
    pub male: Option<bool>,
    pub neutered: bool,
    pub juvenile: bool,
    /// When it may breed again, in seconds since 1970.
    pub next_breeding: Option<f64>,
    /// Its pet's element where the server sent no damage type ("Fire", or "Fire+Cold").
    pub element: String,
}

impl PetReads {
    fn int(&self, k: u32) -> Option<i32> {
        self.ints.iter().find(|(n, _)| *n == k).map(|(_, v)| *v)
    }

    fn int_or(&self, k: u32, or: i32) -> i32 {
        self.int(k).unwrap_or(or)
    }
}

/// One essence's stats.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PetStats {
    pub appraised: bool,
    pub bond: i32,
    pub level: i32,
    pub craft: i32,
    pub sex: String,
    pub growth: String,
    pub mutations: i32,
    pub stored_potency: i32,
    pub active_potency: i32,
    pub damage_bonus: i32,
    pub mastery: &'static str,
    pub damage_type: String,
    pub ratings: [i32; 6],
    pub uses: i32,
    pub most_uses: i32,
    pub breed: String,
    pub breed_ready: bool,
    pub lines: [String; 3],
}

impl PetStats {
    /// The stats of the essence `r`, its lines made, as of `unix_now` seconds since 1970.
    #[must_use]
    pub fn read(r: &PetReads, unix_now: i64) -> Self {
        use props as p;
        let id = r.id;
        let male = r.male.unwrap_or_else(|| male_by_id(id));
        let sex = format!(
            "{}{}",
            if male { "M" } else { "F" },
            if r.neutered {
                "n"
            } else if r.juvenile {
                "j"
            } else {
                ""
            }
        );
        let growth = match r.int(p::MATURITY_KILLS) {
            None => String::new(),
            Some(_) if !r.juvenile => "Adult".into(),
            Some(k) if k > 0 => format!("Juv {k}"),
            Some(_) => "Juv".into(),
        };
        let total = r.int_or(p::MUTATION_COUNT, 0);
        let mutations = if total > 0 {
            total
        } else {
            [
                p::MUT_DAMAGE,
                p::MUT_DAMAGE_RESIST,
                p::MUT_CRIT,
                p::MUT_VITALITY,
                p::MUT_POTENCY,
            ]
            .iter()
            .map(|k| r.int_or(*k, 0))
            .sum()
        };
        let bond = r.int_or(p::BOND_LEVEL, 0);
        let stored_potency = r.int_or(p::POTENCY_STORED, 0).max(0);
        let active_potency = active_potency(stored_potency, bond);
        #[allow(clippy::cast_possible_truncation)]
        // LINT-OK: at most 300.
        let damage_bonus = (f64::from(active_potency) * POTENCY_DAMAGE).round() as i32;
        let mastery = match r.int_or(p::SUMMONING_MASTERY, 0) {
            1 => "Primalist",
            2 => "Necromancer",
            3 => "Naturalist",
            _ => "",
        };
        let captured = r.int_or(p::CAPTURED_DAMAGE_TYPE, 0);
        let damage = if captured > 0 {
            captured
        } else {
            r.int_or(p::DAMAGE_TYPE, 0)
        };
        let mut damage_type = damage_name(damage).to_owned();
        if damage_type.is_empty() {
            damage_type.clone_from(&r.element);
        }
        let gear = [
            p::GEAR_DAMAGE,
            p::GEAR_DAMAGE_RESIST,
            p::GEAR_CRIT,
            p::GEAR_CRIT_DAMAGE,
            p::GEAR_CRIT_RESIST,
            p::GEAR_CRIT_DAMAGE_RESIST,
        ]
        .map(|k| r.int_or(k, 0));
        let ratings = if gear.iter().any(|v| *v > 0) {
            gear
        } else {
            [
                p::DAMAGE_RATING,
                p::DAMAGE_RESIST_RATING,
                p::CRIT_RATING,
                p::CRIT_DAMAGE_RATING,
                p::CRIT_RESIST_RATING,
                p::CRIT_DAMAGE_RESIST_RATING,
            ]
            .map(|k| r.int_or(k, 0))
        };
        let level = match r.int_or(p::USE_REQUIRES_LEVEL, 0) {
            l if l > 0 => l,
            _ => r.int_or(p::USE_LEVEL_REQUIREMENT, 0),
        };
        let (breed, breed_ready) = breeding(
            male,
            r.neutered,
            r.juvenile,
            r.int_or(p::MALE_BREEDING_CHARGES, 0),
            r.next_breeding.unwrap_or(0.0),
            unix_now,
        );
        let mut s = Self {
            appraised: r.appraised,
            bond,
            level,
            craft: r.int_or(p::WORKMANSHIP, 0),
            sex,
            growth,
            mutations,
            stored_potency,
            active_potency,
            damage_bonus,
            mastery,
            damage_type,
            ratings,
            uses: r.int_or(p::STRUCTURE, 0),
            most_uses: r.int_or(p::MAX_STRUCTURE, 0),
            breed,
            breed_ready,
            lines: Default::default(),
        };
        s.lines = s.make_lines(&r.name);
        s
    }

    /// It is spent: it has a most and none are left.
    #[must_use]
    pub const fn empty(&self) -> bool {
        self.most_uses > 0 && self.uses == 0
    }

    fn make_lines(&self, name: &str) -> [String; 3] {
        let mut l1 = name.to_owned();
        for (label, v) in [
            ("Bond", self.bond),
            ("Lvl", self.level),
            ("Craft", self.craft),
        ] {
            if v > 0 {
                l1.push_str(&format!(", {label} {v}"));
            }
        }
        let mut l2 = self.sex.clone();
        if !self.growth.is_empty() {
            l2.push_str(&format!(", Growth {}", self.growth));
        }
        l2.push_str(&format!(
            ", Mut {}, Potency {}",
            self.mutations, self.stored_potency
        ));
        if self.stored_potency > 0 {
            l2.push_str(&format!(
                " ({} act +{}%)",
                self.active_potency, self.damage_bonus
            ));
        }
        for part in [self.mastery, self.damage_type.as_str()] {
            if !part.is_empty() {
                l2.push_str(&format!(", {part}"));
            }
        }
        let mut parts: Vec<String> = Vec::new();
        let rated: Vec<String> = ["D", "DR", "C", "CD", "CR", "CDR"]
            .iter()
            .zip(self.ratings)
            .filter(|(_, v)| *v > 0)
            .map(|(l, v)| format!("{l} {v}"))
            .collect();
        if !rated.is_empty() {
            parts.push(format!("[{}]", rated.join(", ")));
        }
        if self.most_uses > 0 {
            parts.push(format!("Uses {}/{}", self.uses, self.most_uses));
        } else if self.uses > 0 {
            parts.push(format!("Uses {}", self.uses));
        }
        if self.breed != "-" {
            parts.push(format!("Breed {}", self.breed));
        }
        if !self.appraised {
            parts.push("ID pending".into());
        }
        let l3 = if parts.is_empty() {
            "-".to_owned()
        } else {
            parts.join("  ")
        };
        [l1, l2, l3]
    }
}

/// ACE's active potency: the stored, at most one for each ten of bond (at least one with any)
/// and at most 150.
fn active_potency(stored: i32, bond: i32) -> i32 {
    if stored <= 0 || bond <= 0 {
        return 0;
    }
    let cap = ((bond + POTENCY_BOND - 1) / POTENCY_BOND).max(1);
    stored.min(cap.min(POTENCY_CAP))
}

/// ACE's sex of a pet with none set, from its object id.
const fn male_by_id(id: u32) -> bool {
    let mut h = id;
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    h & 1 == 0
}

/// The breeding cell: neutered, juvenile, a male's charges, or when a female may breed again.
fn breeding(
    male: bool,
    neutered: bool,
    juvenile: bool,
    charges: i32,
    next: f64,
    now: i64,
) -> (String, bool) {
    if neutered {
        return ("Neut".into(), false);
    }
    if juvenile {
        return ("Juv".into(), false);
    }
    if male {
        let n = charges.max(0);
        return (format!("{n}/{MALE_CHARGES}"), n > 0);
    }
    #[allow(clippy::cast_possible_truncation)]
    // LINT-OK: a time in seconds since 1970.
    let next = next as i64;
    if next > 0 && now < next {
        let left = next - now;
        let hours = left / 3600;
        let text = if hours > 0 {
            format!("Rec {hours}h")
        } else {
            format!("Rec {}m", left % 3600 / 60)
        };
        return (text, false);
    }
    ("Ready".into(), true)
}

/// A single damage type's name, none for a mix.
const fn damage_name(flags: i32) -> &'static str {
    match flags {
        1 => "Slash",
        2 => "Pierce",
        4 => "Bludgeon",
        8 => "Cold",
        16 => "Fire",
        32 => "Acid",
        64 => "Lightning",
        1024 => "Nether",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_lines_say_an_appraised_essence_and_an_unappraised_one_waits() {
        let r = PetReads {
            id: 0x8000_1234,
            name: "Fire Banshee Essence (250)".into(),
            appraised: true,
            ints: vec![
                (props::BOND_LEVEL, 25),
                (props::USE_REQUIRES_LEVEL, 250),
                (props::WORKMANSHIP, 7),
                (props::POTENCY_STORED, 5),
                (props::MUTATION_COUNT, 2),
                (props::SUMMONING_MASTERY, 2),
                (props::DAMAGE_TYPE, 16),
                (props::GEAR_DAMAGE, 3),
                (props::GEAR_CRIT, 1),
                (props::STRUCTURE, 0),
                (props::MAX_STRUCTURE, 50),
            ],
            male: Some(false),
            next_breeding: Some(10_000.0 + 7300.0),
            ..PetReads::default()
        };
        let s = PetStats::read(&r, 10_000);
        assert_eq!(
            s.lines[0],
            "Fire Banshee Essence (250), Bond 25, Lvl 250, Craft 7"
        );
        assert_eq!(
            s.lines[1],
            "F, Mut 2, Potency 5 (3 act +6%), Necromancer, Fire"
        );
        assert_eq!(s.lines[2], "[D 3, C 1]  Uses 0/50  Breed Rec 2h");
        assert!(s.empty());
        let fresh = PetStats::read(
            &PetReads {
                id: 7,
                name: "Frost K'nath Essence".into(),
                male: Some(true),
                ints: vec![(props::MALE_BREEDING_CHARGES, 4)],
                element: "Cold".into(),
                ..PetReads::default()
            },
            0,
        );
        assert_eq!(fresh.lines[1], "M, Mut 0, Potency 0, Cold");
        assert_eq!(fresh.lines[2], "Breed 4/10  ID pending");
        assert!(fresh.breed_ready && !fresh.empty());
    }
}
