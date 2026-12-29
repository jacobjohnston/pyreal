//! A market listing as the game assesses an item: the website's lines (written by DreamWeave's
//! `MarketAppraisal`, one property each) read back into the assessment ([`AppraisalView`]) the
//! inventory's hover is drawn from, so a listing reads as the same item does in a pack. Lines
//! the game has no place for follow as written, so nothing the website says is lost.

use std::collections::HashMap;

use pyreal_client_contract::view::{
    AppraisalSpellView, AppraisalView, WeaponView, WieldRequirementView,
};
use pyreal_presentation::appraisal as ex;

use super::market::{item_type, Detail, Listing};
use crate::ui::panels::item_tip::Lines;

/// One spell of the game's spell table.
#[derive(Debug, Clone)]
struct Spell {
    id: u32,
    name: String,
    description: String,
    category: u32,
    level: u32,
}

/// The game's spells by name, for the spells a listing names.
#[derive(Debug, Default)]
pub struct Spells {
    by_name: HashMap<String, Spell>,
}

impl Spells {
    /// The spell table of `store`'s data.
    #[must_use]
    pub fn of(store: &pyreal_dat::RetailDatStore) -> Option<Self> {
        use pyreal_assets::Decode as _;
        use pyreal_primitives::AssetSource as _;
        let id = pyreal_client_runtime::hud::SPELL_TABLE;
        let bytes = store.read(id).ok()?;
        let table =
            pyreal_assets::tables::SpellTable::decode_payload_in(store.era_of(id), id, &bytes)
                .ok()?;
        let by_name = table
            .spells
            .iter()
            .map(|(id, b)| {
                let power = pyreal_rules::magic::scarab_power_level(
                    pyreal_client_contract::spellbook::power_component(b.raw_comps[0], b.comp_key),
                );
                let spell = Spell {
                    id: *id,
                    name: b.name.clone(),
                    description: b.description.clone(),
                    category: b.category,
                    level: pyreal_rules::magic::spell_level_by_rough_heuristic(power),
                };
                (b.name.to_lowercase(), spell)
            })
            .collect();
        Some(Self { by_name })
    }

    fn find(&self, name: &str) -> Option<&Spell> {
        self.by_name.get(&name.to_lowercase())
    }
}

/// The game's gem materials from Agate (10) to Zircon (50), as the website spaces them.
const GEMS: [&str; 41] = [
    "Agate",
    "Amber",
    "Amethyst",
    "Aquamarine",
    "Azurite",
    "Black Garnet",
    "Black Opal",
    "Bloodstone",
    "Carnelian",
    "Citrine",
    "Diamond",
    "Emerald",
    "Fire Opal",
    "Green Garnet",
    "Green Jade",
    "Hematite",
    "Imperial Topaz",
    "Jet",
    "Lapis Lazuli",
    "Lavender Jade",
    "Malachite",
    "Moonstone",
    "Onyx",
    "Opal",
    "Peridot",
    "Red Garnet",
    "Red Jade",
    "Rose Quartz",
    "Ruby",
    "Sapphire",
    "Smokey Quartz",
    "Sunstone",
    "Tiger Eye",
    "Tourmaline",
    "Turquoise",
    "White Jade",
    "White Quartz",
    "White Sapphire",
    "Yellow Garnet",
    "Yellow Topaz",
    "Zircon",
];

/// The gear ratings as the website names them, in the order of [`AppraisalView::gear_ratings`].
const RATINGS: [&str; 14] = [
    "Damage",
    "Damage Reduction",
    "Critical",
    "Critical Damage",
    "Critical Resistance",
    "Critical Damage Reduction",
    "Overpower",
    "Overpower Resistance",
    "PK Damage",
    "PK Damage Reduction",
    "Healing Boost",
    "Nether Resistance",
    "Life Resistance",
    "Maximum Health",
];

/// Letters and digits only, lower case: for matching names written two ways.
fn key(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .flat_map(char::to_lowercase)
        .collect()
}

/// A skill as the game numbers it, from its name.
fn skill_id(name: &str) -> Option<u32> {
    let k = key(name);
    (1..=54).find(|i| ex::skill_to_string(*i).is_some_and(|n| key(n) == k))
}

/// The damage types a list of names writes, as the game's bits.
fn damage_types(text: &str) -> u32 {
    text.split(|c: char| !c.is_ascii_alphabetic())
        .map(|w| match w.to_ascii_lowercase().as_str() {
            "slash" | "slashing" => 0x01,
            "pierce" | "piercing" => 0x02,
            "bludgeon" | "bludgeoning" => 0x04,
            "cold" => 0x08,
            "fire" => 0x10,
            "acid" => 0x20,
            "electric" | "electrical" | "lightning" => 0x40,
            "nether" => 0x400,
            _ => 0,
        })
        .fold(0, |a, b| a | b)
}

/// The imbues a list of names writes, as the game's bits.
fn imbues(text: &str) -> u32 {
    text.split(',')
        .map(|w| {
            let k = key(w).replace("electric", "lightning");
            ex::IMBUE_NAMES
                .iter()
                .find(|(_, n)| {
                    let n = key(n);
                    n == k || n.trim_start_matches('1') == k
                })
                .map_or(0, |(b, _)| *b)
        })
        .fold(0, |a, b| a | b)
}

/// A whole number, with its sign and commas.
fn int(text: &str) -> Option<i32> {
    text.trim()
        .trim_start_matches('+')
        .replace(',', "")
        .parse()
        .ok()
}

fn float(text: &str) -> Option<f64> {
    text.trim()
        .trim_start_matches('+')
        .replace(',', "")
        .parse()
        .ok()
}

/// A percentage as a fraction: `+18%` is 0.18.
fn pct(text: &str) -> Option<f64> {
    float(text.trim().trim_end_matches('%')).map(|p| p / 100.0)
}

/// The item's equip places, as the appraisal branches on them, from its kind and name; a
/// weapon of Two Handed Combat is wielded in both hands.
fn places(kind: &str, name: &str) -> u32 {
    use ex::equip;
    match kind {
        "MeleeWeapon" => equip::MELEE_WEAPON,
        "MissileWeapon" => equip::MISSILE_WEAPON,
        // Held.
        "Caster" => 0x0100_0000,
        "Armor" if name.contains("Shield") || name.contains("Buckler") => equip::SHIELD,
        // Where armor goes is not on the page: only a name that says so is taken, for the
        // extremities the game grades on their own scale.
        "Armor" | "Clothing" => {
            let has = |words: &[&str]| {
                name.split_whitespace()
                    .any(|w| words.iter().any(|x| w.eq_ignore_ascii_case(x)))
            };
            if has(&[
                "Helm", "Helmet", "Cap", "Coif", "Basinet", "Kabuton", "Crown", "Circlet", "Hood",
                "Mask",
            ]) {
                0x0000_0001
            } else if has(&["Gauntlets", "Gloves"]) {
                0x0000_0020
            } else if has(&["Boots", "Sollerets", "Shoes", "Sandals", "Slippers"]) {
                0x0000_0100
            } else {
                0
            }
        }
        _ => 0,
    }
}

/// The wield requirements the card's `Wield` fact names: `Melee Defense 300, Level 180`.
fn wield(fact: &str) -> Vec<WieldRequirementView> {
    fact.split(", ")
        .filter_map(|part| {
            let (subject, n) = part.trim().rsplit_once(' ')?;
            let difficulty = int(n)?;
            let (requirement, skill) = if subject == "Level" {
                (7, 0)
            } else if let Some(s) = skill_id(subject) {
                (2, i32::try_from(s).unwrap_or(0))
            } else {
                (4, 0)
            };
            Some(WieldRequirementView {
                requirement,
                difficulty,
                skill,
                subject: Some(subject.to_owned()),
            })
        })
        .collect()
}

/// The assessment the listing's lines describe, and the lines the game has no place for.
#[must_use]
pub fn appraisal(
    d: &Detail,
    l: Option<&Listing>,
    spells: Option<&Spells>,
) -> (AppraisalView, Vec<String>) {
    let kind = d
        .fact("Type")
        .map(str::to_owned)
        .or_else(|| l.map(|l| l.kind.clone()))
        .unwrap_or_default();
    let mut p = AppraisalView {
        success: true,
        obj_type: item_type(&kind),
        valid_locations: places(&kind, &d.title),
        long_desc: d.desc.clone(),
        ..AppraisalView::default()
    };
    let mut weapon = WeaponView {
        weapon_offense: 1.0,
        damage_mod: 1.0,
        ..WeaponView::default()
    };
    let mut armed = false;
    let mut mods = [None::<f32>; 8];
    let mut rest = Vec::new();
    let mut gems = None;
    for line in &d.props {
        let Some((label, v)) = line.split_once(": ") else {
            match line.as_str() {
                "Attuned" => p.special.attuned = Some(1),
                "Bonded" => p.special.bonded = Some(1),
                "Retained" => p.special.retained = Some(true),
                "Dyable" => p.special.dyeable = Some(true),
                "Ivoryable" => p.special.ivoryable = Some(true),
                "Unlimited use" => p.unlimited_use = true,
                "Cannot be sold to a vendor" => p.cannot_be_sold = true,
                _ => rest.push(line.clone()),
            }
            continue;
        };
        let used = match label {
            "Value" => int(v).map(|n| p.value = Some(n)),
            "Burden" => int(v).map(|n| p.burden = Some(n)),
            "Material" => {
                p.description_material = Some(v.to_owned());
                Some(())
            }
            "Workmanship" => float(v).map(|w| {
                if w.fract().abs() < 0.005 {
                    p.workmanship = Some(pyreal_primitives::num::to_i32_f64(w.round()));
                } else {
                    p.workmanship = Some(pyreal_primitives::num::to_i32_f64((w * 100.0).round()));
                    p.num_items_in_material = Some(100);
                }
            }),
            "Number of Times Tinkered" => int(v).map(|n| p.num_times_tinkered = Some(n)),
            "Tinkerer" => {
                p.tinker_name = Some(v.to_owned());
                Some(())
            }
            "Imbuer" => {
                p.imbuer_name = Some(v.to_owned());
                Some(())
            }
            "Craftsman" => {
                p.craftsman_name = Some(v.to_owned());
                Some(())
            }
            "Imbued Effect" => {
                let bits = imbues(v);
                (bits != 0).then(|| p.special.imbued = Some(bits))
            }
            "Gems" => v.split_once(' ').and_then(|(n, name)| {
                let n = int(n)?;
                gems = Some((n, name.to_owned()));
                Some(())
            }),
            "Set" => (1..=400)
                .find(|i| ex::equipment_set_name(*i).is_some_and(|s| key(s) == key(v)))
                .map(|i| p.equipment_set_id = Some(i)),
            "Gear Plating" => {
                p.gear_plating_name = Some(v.to_owned());
                Some(())
            }
            "Inscription" => {
                p.inscription = Some(v.to_owned());
                Some(())
            }
            "Scribe" => {
                p.scribe_name = Some(v.to_owned());
                Some(())
            }
            "Armor Level" => int(v).map(|n| p.armor_level = Some(n)),
            "Damage" => v.split_once(" - ").and_then(|(lo, hi)| {
                let (lo, hi) = (float(lo)?, int(hi)?);
                weapon.weapon_damage = hi;
                weapon.damage_variance = if hi > 0 {
                    1.0 - lo / f64::from(hi)
                } else {
                    0.0
                };
                armed = true;
                Some(())
            }),
            "Damage Type" => {
                weapon.damage_type = damage_types(v);
                if kind == "Caster" {
                    p.caster_damage_type = i32::try_from(weapon.damage_type).ok();
                }
                Some(())
            }
            "Damage Modifier" => pct(v).map(|m| weapon.damage_mod = 1.0 + m),
            "Attack Bonus" => pct(v).map(|m| weapon.weapon_offense = 1.0 + m),
            "Speed" => int(v).map(|n| {
                weapon.weapon_time = n;
                armed = true;
            }),
            "Skill" => skill_id(v).map(|s| weapon.weapon_skill = s),
            "Ammunition Type" => {
                let t = v.to_ascii_lowercase();
                p.ammo_type = if t.contains("arrow") {
                    1
                } else if t.contains("bolt") || t.contains("quarrel") {
                    2
                } else if t.contains("atlatl") || t.contains("dart") {
                    4
                } else {
                    0
                };
                Some(())
            }
            "Missile Velocity" => float(v).map(|m| weapon.max_velocity = m),
            "Elemental Damage Bonus" => int(v).map(|n| p.elemental_damage_bonus = Some(n)),
            "Melee Defense Bonus" => pct(v).map(|m| p.defense_mods[0] = Some(1.0 + m)),
            "Missile Defense Bonus" => pct(v).map(|m| p.defense_mods[1] = Some(1.0 + m)),
            "Magic Defense Bonus" => pct(v).map(|m| p.defense_mods[2] = Some(1.0 + m)),
            "Elemental Damage Modifier" => pct(v).map(|m| p.elemental_damage_mod = Some(1.0 + m)),
            "Mana Conversion Bonus" => pct(v).map(|m| p.mana_conversion_mod = Some(m)),
            "Critical Chance" => {
                p.special.critical_frequency = true;
                Some(())
            }
            "Critical Damage Bonus" => {
                p.special.critical_multiplier = true;
                Some(())
            }
            "Armor Cleaving" => {
                p.special.ignore_armor = true;
                Some(())
            }
            "Magic Damage Absorption" => {
                p.special.absorb_magic_damage = true;
                Some(())
            }
            // The whole multiplier: a kit that heals as the skill does is +100%.
            "Healing Kit Bonus" => pct(v).map(|m| {
                p.healkit_mod = Some(m);
                p.weenie_is_healer = true;
            }),
            "Cooldown" => {
                float(v.trim_end_matches(" seconds")).map(|s| p.special.cooldown_duration = Some(s))
            }
            "Cleaving" => int(v).map(|n| p.special.cleave = Some(n)),
            "Slayer" => {
                p.special.slayer = Some((0, v.to_owned()));
                Some(())
            }
            "Resistance Cleaving" => {
                let bits = damage_types(v);
                (bits != 0).then(|| p.special.resistance_cleaving = Some(bits))
            }
            "Surge" => {
                p.special.proc_spell = true;
                Some(())
            }
            "Skill Required" => v.rsplit_once(' ').and_then(|(name, n)| {
                p.use_requires_skill = Some((Some(name.to_owned()), int(n)?));
                Some(())
            }),
            "Difficulty" => int(v).map(|n| p.item_difficulty = Some(n)),
            "Spellcraft" => int(v).map(|n| {
                p.magic.spellcraft = Some(n);
                p.special.item_spellcraft = Some(n);
            }),
            "Mana" => v.split_once(" / ").and_then(|(c, m)| {
                p.magic.cur_mana = Some(int(c)?);
                p.magic.max_mana = Some(int(m)?);
                Some(())
            }),
            "Mana Cost" => int(v).map(|n| p.magic.mana_cost = Some(n)),
            "Mana Rate" => v
                .strip_prefix("1 point every ")
                .and_then(|s| float(s.trim_end_matches(" seconds")))
                .filter(|s| *s > 0.0)
                .map(|s| p.magic.mana_rate = Some(-1.0 / s)),
            "Allegiance Rank Required" => int(v).map(|n| p.allegiance_rank_limit = Some(n)),
            "Lifespan" => {
                int(v.trim_end_matches(" seconds")).map(|n| p.remaining_lifespan = Some(n))
            }
            "Unique" => int(v).map(|n| p.special.unique_limit = Some(n)),
            _ => None,
        };
        if used.is_none() {
            rest.push(line.clone());
        }
        // The protections, in the order of the armor's modifiers.
        if let Some(name) = label.strip_suffix(" Protection") {
            let slot = match name {
                "Slashing" => Some(0),
                "Piercing" => Some(1),
                "Bludgeoning" => Some(2),
                "Cold" => Some(3),
                "Fire" => Some(4),
                "Acid" => Some(5),
                "Nether" => Some(6),
                "Lightning" => Some(7),
                _ => None,
            };
            if let (Some(i), Some(m)) = (slot, float(v)) {
                #[allow(clippy::cast_possible_truncation)]
                let m = m as f32;
                mods[i] = Some(m);
                rest.pop();
            }
        }
    }
    if mods.iter().any(Option::is_some) {
        p.armor_mods = Some(mods.map(|m| m.unwrap_or(0.0)));
        // Clothing has no armor level of its own, but the game shows its protections under one.
        p.armor_level.get_or_insert(0);
    } else if let Some(n) = p.armor_level {
        // The game shows an armor level only with its protections.
        rest.push(format!("Armor Level: {n}"));
    }
    if weapon.weapon_skill == 41 && p.valid_locations == ex::equip::MELEE_WEAPON {
        p.valid_locations = ex::equip::WAND;
    }
    // A caster's element is in the website's summary of it: `+11% (Fire)`.
    if kind == "Caster" && p.caster_damage_type.is_none() {
        let bits = l.map_or(0, |l| damage_types(&l.summary));
        p.caster_damage_type = (bits != 0).then(|| i32::try_from(bits).unwrap_or(0));
    }
    // Lines taken above that the game's text leaves out for this item follow as written.
    let mut unsaid: Vec<&str> = Vec::new();
    if p.elemental_damage_mod.is_some() && p.caster_damage_type.is_none() {
        unsaid.push("Elemental Damage Modifier");
    }
    if armed || p.valid_locations & ex::equip::ANY_WEAPON != 0 && weapon.weapon_skill != 0 {
        p.weapon = Some(weapon);
    }
    if let Some((n, name)) = gems {
        let material = GEMS
            .iter()
            .position(|g| key(g) == key(&name))
            .and_then(|i| u32::try_from(i + 10).ok());
        let shown = match material {
            Some(m) if n != 1 => ex::pluralized_gem_name(m, &name),
            _ => name,
        };
        p.description_gems = Some((n, shown));
    }
    if p.long_desc.is_some() && (p.description_material.is_some() || p.description_gems.is_some()) {
        p.long_desc_decoration = Some(2 | 4);
    }
    // The description names the material and the gems.
    if p.long_desc.is_none() {
        unsaid.extend(["Material", "Gems"]);
    }
    // A bow names its element with its elemental bonus alone, and a caster with its modifier.
    let launcher = p.valid_locations & ex::equip::MISSILE_WEAPON != 0 && p.ammo_type != 0;
    let element_said = kind == "Caster" && p.elemental_damage_mod.is_some()
        || p.weapon.is_some()
            && p.valid_locations & ex::equip::ANY_WEAPON != 0
            && (!launcher || p.elemental_damage_bonus.is_some_and(|n| n > 0));
    if !element_said || weapon.damage_type == 0 {
        unsaid.push("Damage Type");
    }
    // The spellcraft and the mana stand with the spells.
    if d.spells.is_empty() {
        unsaid.extend(["Spellcraft", "Mana", "Mana Cost", "Mana Rate"]);
    }
    // An inscription is shown with who wrote it.
    p.inscribable = p.inscription.is_some() && p.scribe_name.is_some();
    if !p.inscribable {
        unsaid.extend(["Inscription", "Scribe"]);
    }
    for line in &d.props {
        let label = line.split_once(": ").map(|(label, _)| label);
        if label.is_some_and(|l| unsaid.contains(&l)) && !rest.contains(line) {
            rest.push(line.clone());
        }
    }
    if let Some(w) = d.fact("Wield") {
        p.wield_requirements = wield(w);
    }
    for r in &d.ratings {
        let Some((name, v)) = r.rsplit_once(' ') else {
            rest.push(r.clone());
            continue;
        };
        match (RATINGS.iter().position(|n| key(n) == key(name)), int(v)) {
            (Some(i), Some(n)) => p.gear_ratings[i] = Some(n),
            _ => rest.push(r.clone()),
        }
    }
    let mut levels = Vec::new();
    if !d.spells.is_empty() {
        let list = d
            .spells
            .iter()
            .map(|name| match spells.and_then(|s| s.find(name)) {
                Some(s) => {
                    levels.push((s.id, s.level));
                    AppraisalSpellView {
                        resolved: true,
                        raw_id: s.id,
                        enchantment: false,
                        name: s.name.clone(),
                        description: s.description.clone(),
                        category: s.category,
                    }
                }
                None => AppraisalSpellView {
                    name: name.clone(),
                    ..AppraisalSpellView::default()
                },
            })
            .collect();
        p.magic.spells = Some(list);
    }
    p.loot_grades =
        pyreal_presentation::loot_grade::grade_item(&p, pyreal_primitives::EraId::Eor, 0, &levels);
    (p, rest)
}

/// The listing's details as an item's in a pack: its title, its lines and its lines in pieces,
/// with what the game has no place for after them.
#[must_use]
pub fn details(
    id: u32,
    d: &Detail,
    l: Option<&Listing>,
    spells: Option<&Spells>,
) -> (String, Lines, Vec<Lines>) {
    use crate::ui::game::{ExaminePane, Examined};
    let (p, rest) = appraisal(d, l, spells);
    let runs = ex::item_description_runs(&p);
    let display = p
        .gear_plating_name
        .clone()
        .unwrap_or_else(|| d.title.clone());
    let detail = Examined {
        id: pyreal_primitives::ObjectId(id),
        pane: ExaminePane::Item,
        title: ex::title_text(&display, 1),
        icon: l.and_then(|l| l.icon),
        look: l.map(Listing::item),
        pieces: runs.iter().flat_map(|r| r.pieces.iter().cloned()).collect(),
        runs: runs
            .into_iter()
            .map(|r| (r.text, r.same_line, r.color))
            .collect(),
        inscription: ex::inscription_text(
            p.inscribable,
            p.scribe_name.as_deref(),
            p.inscription.as_deref(),
        )
        .map(|t| {
            let sig = ex::inscription_signature(
                p.inscribable,
                p.scribe_name.as_deref(),
                p.inscription.as_deref(),
            );
            (t, sig)
        }),
        ..Examined::default()
    };
    let a = crate::ui::appraisals::Appraised::of(pyreal_primitives::ObjectId(id), &p, detail);
    let (title, mut lines, pieces) = crate::ui::panels::item_tip::kept_detail(&a);
    if !rest.is_empty() {
        lines.push((String::new(), 0));
        lines.extend(rest.into_iter().map(|l| (l, 0)));
    }
    for (head, mods) in &d.mods {
        lines.push((String::new(), 0));
        lines.push((format!("{head}:"), 0));
        lines.extend(mods.iter().map(|m| (m.clone(), 0)));
    }
    (title, lines, pieces)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::panels::dreamweave::market::listing_page;

    const LISTING: &str = include_str!("../../../../tests/cpu/windows/market-listing.html");

    fn text(lines: &Lines) -> Vec<&str> {
        lines.iter().map(|(t, _)| t.as_str()).collect()
    }

    #[test]
    fn a_listing_reads_as_the_game_s_own_assessment() {
        let d = listing_page(LISTING).expect("a Listing page");
        let (p, rest) = appraisal(&d, None, None);
        assert_eq!((p.value, p.armor_level), (Some(26_401), Some(281)));
        assert_eq!(p.gear_ratings[5], Some(1), "Critical Damage Reduction");
        assert_eq!(p.special.dyeable, Some(true));
        assert!(rest.is_empty(), "{rest:?}");
        let (title, lines, _) = details(7558, &d, None, None);
        assert_eq!(title, "Haebrean Greaves");
        let lines = text(&lines);
        assert!(lines.contains(&"Value: 26,401"), "{lines:?}");
        assert!(
            lines.iter().any(|l| l.starts_with("Workmanship: ")),
            "{lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("Ratings: Crit Dam Resist 1")),
            "{lines:?}"
        );
        assert!(lines.iter().any(|l| l.contains("Dyeable")), "{lines:?}");
        assert!(lines.contains(&"Armor Level: 281"), "{lines:?}");
    }

    #[test]
    fn a_listing_s_values_are_graded_as_loot_in_a_pack_is() {
        let d = listing_page(LISTING).expect("a Listing page");
        let (_, lines, _) = details(7558, &d, None, None);
        let colour = |start: &str| {
            lines
                .iter()
                .find(|(l, _)| l.starts_with(start))
                .map(|(_, c)| *c)
        };
        // 5 plus a grade from 1 to 4, as the inventory's hover colours them.
        assert!(
            colour("Ratings: ").is_some_and(|c| (6..=9).contains(&c)),
            "{lines:?}"
        );
        assert!(
            colour("Armor Level: ").is_some_and(|c| (6..=9).contains(&c)),
            "{lines:?}"
        );
        assert_eq!(places("Armor", "Gauntlets of the Leviathan"), 0x20);
        assert_eq!(places("Armor", "Haebrean Greaves"), 0, "not said");
    }

    #[test]
    fn a_weapon_s_lines_become_its_damage_speed_and_bonuses() {
        let props = [
            "Damage: 30 - 47",
            "Damage Type: Electric",
            "Attack Bonus: +18%",
            "Speed: 41",
            "Skill: Two Handed Combat",
            "Melee Defense Bonus: +12%",
            "Imbued Effect: Crippling Blow",
            "Gems: 4 White Sapphire",
            "Cleaving: 2",
            "Skill Required: Two Handed Combat 299",
            "Something New: 7",
        ];
        let d = Detail {
            title: "Lightning Shashqa".into(),
            desc: Some("Lightning Shashqa".into()),
            props: props.iter().map(|s| (*s).to_owned()).collect(),
            facts: vec![
                ("Type".into(), "MeleeWeapon".into()),
                ("Wield".into(), "Two Handed Combat 420".into()),
            ],
            ..Detail::default()
        };
        let (p, rest) = appraisal(&d, None, None);
        let w = p.weapon.expect("a weapon");
        assert_eq!(
            (w.weapon_damage, w.weapon_time, w.damage_type),
            (47, 41, 0x40)
        );
        assert_eq!(w.weapon_skill, 41, "Two Handed Combat");
        assert!((w.weapon_offense - 1.18).abs() < 1e-9);
        assert_eq!(p.special.imbued, Some(0x2));
        assert_eq!(p.description_gems, Some((4, "White Sapphires".into())));
        assert_eq!(p.wield_requirements[0].difficulty, 420);
        assert_eq!(rest, ["Something New: 7"], "kept as written");
        let (_, lines, _) = details(7541, &d, None, None);
        let lines = text(&lines);
        assert!(lines.contains(&"Damage: 30 - 47, Electrical"), "{lines:?}");
        assert!(lines.contains(&"Bonus to Attack Skill: +18%."), "{lines:?}");
        assert!(
            lines.contains(&"Bonus to Melee Defense: +12.0%."),
            "{lines:?}"
        );
        assert!(
            lines.contains(&"Wield requires Two Handed Combat 420"),
            "{lines:?}"
        );
        assert!(lines.contains(&"Something New: 7"), "{lines:?}");
    }

    #[test]
    fn a_launcher_s_elemental_bonus_is_said_once() {
        let props = [
            "Damage Type: Piercing",
            "Damage Modifier: +155%",
            "Elemental Damage Bonus: 12",
            "Speed: 50",
            "Skill: Missile Weapons",
            "Ammunition Type: Bolt",
        ];
        let d = Detail {
            title: "Crossbow".into(),
            props: props.iter().map(|s| (*s).to_owned()).collect(),
            facts: vec![("Type".into(), "MissileWeapon".into())],
            ..Detail::default()
        };
        let (_, lines, _) = details(7542, &d, None, None);
        let said: Vec<_> = text(&lines)
            .into_iter()
            .filter(|l| l.contains("Elemental"))
            .collect();
        assert_eq!(said, ["Elemental Damage Bonus: 12, Piercing."]);
    }

    /// What a listing of `kind` with `props` says, described or not.
    fn said(kind: &str, desc: Option<&str>, spells: &[&str], props: &[&str]) -> Vec<String> {
        let d = Detail {
            title: "Listed".into(),
            desc: desc.map(str::to_owned),
            props: props.iter().map(|s| (*s).to_owned()).collect(),
            spells: spells.iter().map(|s| (*s).to_owned()).collect(),
            facts: vec![("Type".into(), kind.into())],
            ..Detail::default()
        };
        let (_, lines, _) = details(7543, &d, None, None);
        lines.into_iter().map(|(l, _)| l).collect()
    }

    fn count(lines: &[String], what: &str) -> usize {
        lines.iter().filter(|l| l.contains(what)).count()
    }

    #[test]
    fn a_listing_s_inscription_is_shown_with_its_scribe() {
        let both = ["Inscription: For the Queen", "Scribe: Asheron"];
        let lines = said("Misc", None, &[], &both);
        assert!(lines.ends_with(&["For the Queen".into(), "--Asheron".into()]));
        assert_eq!(count(&lines, "Queen"), 1, "{lines:?}");
        // Without who wrote it, as written.
        let lines = said("Misc", None, &[], &both[..1]);
        assert_eq!(lines.last().map(String::as_str), Some(both[0]));
    }

    #[test]
    fn a_listed_healing_kit_s_bonus_is_its_whole_multiplier() {
        let lines = said("Misc", None, &[], &["Healing Kit Bonus: +175%"]);
        assert!(
            lines.contains(&"Restoration Bonus: 175%".to_owned()),
            "{lines:?}"
        );
    }

    #[test]
    fn a_weapon_s_element_is_said_once_whatever_the_weapon() {
        let bow = [
            "Damage Type: Fire",
            "Damage Modifier: +140%",
            "Speed: 40",
            "Skill: Missile Weapons",
            "Ammunition Type: Arrow",
        ];
        let lines = said("MissileWeapon", None, &[], &bow);
        assert_eq!(count(&lines, "Damage Type: Fire"), 1, "{lines:?}");
        assert_eq!(count(&lines, "Fire"), 1, "{lines:?}");
        let sword = ["Damage: 10 - 20", "Damage Type: Fire", "Speed: 40"];
        let lines = said("MeleeWeapon", None, &[], &sword);
        assert_eq!(count(&lines, "Fire"), 1, "{lines:?}");
        for wand in [
            &["Damage Type: Fire", "Elemental Damage Modifier: +11%"][..],
            &["Damage Type: Fire"],
            &["Damage Type: Fire", "Speed: 40"],
        ] {
            let lines = said("Caster", None, &[], wand);
            assert_eq!(count(&lines, "Fire"), 1, "{lines:?}");
        }
    }

    #[test]
    fn material_gems_and_mana_follow_as_written_where_the_text_has_no_place_for_them() {
        let props = [
            "Material: Gold",
            "Gems: 4 White Sapphire",
            "Spellcraft: 210",
            "Mana: 900 / 1200",
            "Mana Rate: 1 point every 20 seconds",
        ];
        let bare = said("Jewelry", None, &[], &props);
        for p in props {
            assert_eq!(bare.iter().filter(|l| *l == p).count(), 1, "{p}: {bare:?}");
        }
        let full = said("Jewelry", Some("Ring"), &["Strength Self I"], &props);
        for p in props {
            assert!(!full.iter().any(|l| l == p), "{p}: {full:?}");
        }
        for told in [
            "Gold Ring, set with 4 White Sapphires",
            "Spellcraft: 210.",
            "Mana: 900 / 1200.",
            "Mana Cost: 1 point per 20 seconds.",
        ] {
            assert_eq!(count(&full, told), 1, "{told}: {full:?}");
        }
    }
}
