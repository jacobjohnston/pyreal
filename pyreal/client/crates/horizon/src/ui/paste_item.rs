//! Paste to Chat: an item's name and main numbers as one line of plain text on the chat line,
//! read from its appraisal ([`crate::ui::appraisals`]). Live item links need the server; this
//! is text any client reads.
//!
//! Each kind of item has its own numbers: a weapon's damage, speed, attack bonus and
//! workmanship; armour's armor level and what it covers; a caster's bonuses; jewellery's and
//! clothing's spells; a gem's or salvage's material and workmanship. An item not assessed is
//! its name alone. The line is cut whole parts at a time to fit what room the chat line has.

use pyreal_client_contract::view::AppraisalView;
use pyreal_rules::weenie::item_type;

use crate::ui::appraisals::{BodyPart, Status};
use crate::ui::game::Item;

/// The longest line a paste makes, in characters, however much room the chat line has.
pub const LONGEST: usize = 160;

/// How long a paste waits for an item's assess to come back before it goes without, in seconds.
pub const WAIT: f64 = 1.5;

/// Whether a click now pastes the item it lands on: Alt is held. The pad has the item menu's row.
#[must_use]
pub fn on_click(input: &crate::ui::input::InputFrame) -> bool {
    input.pad.mode.is_none() && input.alt
}

/// What kind of item a line is made for, which picks its numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Other,
    /// A melee weapon, or a thrown one.
    Weapon,
    /// A bow, crossbow or atlatl.
    Launcher,
    Caster,
    Armor,
    Jewelry,
    Clothing,
    Gem,
    Salvage,
}

/// The numbers a line can carry, as the examine window shows them (spells on the item counted).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Summary {
    pub kind: Kind,
    /// Damage at its low and high end.
    pub damage: Option<(f64, i32)>,
    pub speed: Option<i32>,
    /// Bonuses in percent.
    pub attack: Option<f64>,
    pub damage_mod: Option<f64>,
    pub mana_conversion: Option<f64>,
    pub spell_damage: Option<f64>,
    /// Extra elemental damage.
    pub elemental_bonus: Option<i32>,
    pub armor_level: Option<i32>,
    /// The places on the body it covers.
    pub covers: u32,
    /// A salvage bag's is the average of what it was salvaged from.
    pub workmanship: Option<f64>,
    pub material: Option<String>,
    /// The spells it casts, in the order the game lists them.
    pub spells: Vec<String>,
}

impl Summary {
    /// The numbers of an appraisal. A failed assess gives none.
    #[must_use]
    pub fn of(p: &AppraisalView) -> Self {
        use pyreal_presentation::appraisal::equip;
        let kind = kind_of(p);
        let mut s = Self {
            kind,
            ..Self::default()
        };
        if !p.success {
            return s;
        }
        let bonus = |m: f64| ((m - 1.0) * 100.0).round();
        if let Some(w) = p.weapon {
            if kind == Kind::Launcher {
                s.damage_mod = Some(bonus(w.damage_mod)).filter(|b| *b != 0.0);
            } else if w.weapon_damage > 0 {
                let high = f64::from(w.weapon_damage);
                s.damage = Some(((1.0 - w.damage_variance) * high, w.weapon_damage));
            }
            if p.valid_locations & equip::SPEED_SHOWN != 0 && w.weapon_time >= 0 {
                s.speed = Some(w.weapon_time);
            }
            if kind != Kind::Launcher && (w.weapon_offense - 1.0).abs() > f64::EPSILON {
                s.attack = Some(bonus(w.weapon_offense));
            }
        }
        s.elemental_bonus = p.elemental_damage_bonus.filter(|n| *n > 0);
        s.mana_conversion = p
            .mana_conversion_mod
            .filter(|m| *m != 0.0)
            .map(|m| (m * 100.0).round());
        s.spell_damage = p
            .elemental_damage_mod
            .filter(|m| (m - 1.0).abs() > f64::EPSILON && p.caster_damage_type.is_some())
            .map(bonus);
        s.armor_level = p.armor_level.filter(|l| *l > 0);
        s.covers = p.valid_locations & BodyPart::PLACES;
        s.workmanship = p.workmanship.filter(|w| *w > 0).map(|w| {
            p.num_items_in_material
                .filter(|n| *n > 0)
                .map_or(f64::from(w), |n| f64::from(w) / f64::from(n))
        });
        s.material = p.description_material.clone().filter(|m| !m.is_empty());
        for spell in p.magic.spells.iter().flatten() {
            if !spell.enchantment && !spell.name.is_empty() && !s.spells.contains(&spell.name) {
                s.spells.push(spell.name.clone());
            }
        }
        s
    }
}

/// The kind of item an appraisal is of, by its type.
fn kind_of(p: &AppraisalView) -> Kind {
    let t = p.obj_type;
    let has = |bits: u32| t & bits != 0;
    if has(item_type::TINKERING_MATERIAL) {
        Kind::Salvage
    } else if has(item_type::GEM) {
        Kind::Gem
    } else if has(item_type::CASTER) {
        Kind::Caster
    } else if has(item_type::MISSILE_WEAPON) && p.ammo_type != 0 {
        Kind::Launcher
    } else if has(item_type::WEAPON) {
        Kind::Weapon
    } else if has(item_type::ARMOR) {
        Kind::Armor
    } else if has(item_type::JEWELRY) {
        Kind::Jewelry
    } else if has(item_type::CLOTHING) {
        Kind::Clothing
    } else {
        Kind::Other
    }
}

/// One part of a line after the name.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Text(String),
    /// The spells, which shorten to the first few and how many more.
    Spells(Vec<String>),
}

/// An item's line, before it is cut to the room on the chat line.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Line {
    name: String,
    parts: Vec<Part>,
}

impl Line {
    /// The line for `item` from what is known of its appraisal: its name and stack, and its
    /// numbers when its assess succeeded.
    #[must_use]
    pub fn of(item: &Item, status: Status<'_>) -> Self {
        let mut parts = Vec::new();
        if let Some(n) = item.stack.filter(|n| *n > 1) {
            parts.push(Part::Text(format!(
                "stack of {}",
                crate::ui::hud::grouped(u64::from(n))
            )));
        }
        if let Status::Ready(a) = status {
            parts.extend(numbers(&item.name, &a.summary));
        }
        Self {
            name: item.name.trim().to_owned(),
            parts,
        }
    }

    /// The line in at most `room` characters (and [`LONGEST`]): the name, then as many of the
    /// parts as fit whole, in order. A name longer than the room is cut at a space.
    #[must_use]
    pub fn fit(&self, room: usize) -> String {
        let room = room.min(LONGEST);
        let mut out = cut_words(&self.name, room);
        if out.chars().count() < self.name.chars().count() {
            return out;
        }
        for part in &self.parts {
            let left = room.saturating_sub(out.chars().count() + 2);
            let Some(text) = part.text(left) else {
                break;
            };
            out.push_str(", ");
            out.push_str(&text);
        }
        out
    }
}

impl Part {
    /// The part in at most `room` characters, or `None` when it does not fit.
    fn text(&self, room: usize) -> Option<String> {
        match self {
            Self::Text(t) => (t.chars().count() <= room).then(|| t.clone()),
            Self::Spells(names) => (1..=names.len()).rev().find_map(|shown| {
                let t = spells_text(names, shown);
                (t.chars().count() <= room).then_some(t)
            }),
        }
    }
}

/// `names` as a line lists them, the first `shown` by name and the rest counted.
fn spells_text(names: &[String], shown: usize) -> String {
    let word = if names.len() == 1 { "spell" } else { "spells" };
    let more = names.len() - shown;
    let mut listed: Vec<String> = names[..shown].to_vec();
    if more > 0 {
        listed.push(format!("{more} more"));
    }
    format!("{word} {}", and_list(&listed))
}

/// "A", "A and B", "A, B and C".
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// `s` in at most `room` characters, cut at the last space that fits.
fn cut_words(s: &str, room: usize) -> String {
    if s.chars().count() <= room {
        return s.to_owned();
    }
    let head: String = s.chars().take(room).collect();
    if s.chars().nth(room) == Some(' ') {
        return head.trim_end().to_owned();
    }
    head.rfind(' ')
        .map_or(head.clone(), |i| head[..i].trim_end().to_owned())
}

/// A whole number, or one with up to two places where it has a fraction (a salvage bag's
/// workmanship).
fn number(v: f64) -> String {
    // Halves round up, as the examine window's two places do.
    let t = format!("{:.2}", (v * 100.0).round() / 100.0);
    t.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// A bonus in percent, signed.
fn percent(v: f64) -> String {
    format!("{v:+.0}%")
}

/// The parts of a line after the name and stack, by the kind of item.
fn numbers(name: &str, s: &Summary) -> Vec<Part> {
    let mut v = Vec::new();
    let mut text = |t: String| v.push(Part::Text(t));
    let workmanship = s.workmanship.map(|w| format!("workmanship {}", number(w)));
    let material = s
        .material
        .as_ref()
        .filter(|m| !name.to_lowercase().contains(&m.to_lowercase()))
        .map(|m| format!("material {}", m.to_lowercase()));
    match s.kind {
        Kind::Weapon | Kind::Launcher => {
            if let Some((low, high)) = s.damage {
                text(format!("damage {} to {high}", low.round()));
            }
            if let Some(m) = s.damage_mod {
                text(format!("damage {}", percent(m)));
            }
            if let Some(n) = s.elemental_bonus {
                text(format!("elemental damage +{n}"));
            }
            if let Some(t) = s.speed {
                let word = pyreal_presentation::appraisal::weapon_time_to_string(t);
                text(format!("speed {word} ({t})"));
            }
            if let Some(a) = s.attack {
                text(format!("attack {}", percent(a)));
            }
            text_opt(&mut text, workmanship);
        }
        Kind::Caster => {
            if let Some(d) = s.spell_damage {
                text(format!("spell damage {}", percent(d)));
            }
            if let Some(m) = s.mana_conversion {
                text(format!("mana conversion {}", percent(m)));
            }
            text_opt(&mut text, workmanship);
        }
        Kind::Armor | Kind::Clothing => {
            if let Some(l) = s.armor_level {
                text(format!("armor level {l}"));
            }
            let parts: Vec<String> = BodyPart::of(s.covers)
                .map(|p| p.name().to_lowercase())
                .collect();
            if !parts.is_empty() && (s.kind == Kind::Armor || s.armor_level.is_some()) {
                text(format!("covers {}", and_list(&parts)));
            }
        }
        Kind::Gem | Kind::Salvage => {
            text_opt(&mut text, material);
            text_opt(&mut text, workmanship);
        }
        Kind::Jewelry | Kind::Other => {}
    }
    if !s.spells.is_empty() {
        v.push(Part::Spells(s.spells.clone()));
    }
    v
}

fn text_opt(text: &mut impl FnMut(String), t: Option<String>) {
    if let Some(t) = t {
        text(t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::appraisals::Appraised;
    use pyreal_client_contract::view::{AppraisalSpellView, MagicInfoView, WeaponView};

    fn item(name: &str, stack: Option<u32>) -> Item {
        Item {
            name: name.into(),
            stack,
            ..Item::default()
        }
    }

    fn ready(view: &AppraisalView) -> Appraised {
        Appraised {
            success: view.success,
            summary: Summary::of(view),
            ..Appraised::default()
        }
    }

    fn spells(names: &[&str]) -> MagicInfoView {
        MagicInfoView {
            spells: Some(
                names
                    .iter()
                    .map(|n| AppraisalSpellView {
                        resolved: true,
                        name: (*n).into(),
                        ..AppraisalSpellView::default()
                    })
                    .collect(),
            ),
            ..MagicInfoView::default()
        }
    }

    fn line(it: &Item, view: &AppraisalView) -> String {
        let a = ready(view);
        Line::of(it, Status::Ready(&a)).fit(250)
    }

    #[test]
    fn a_weapon_gives_its_damage_speed_attack_bonus_and_workmanship() {
        let view = AppraisalView {
            success: true,
            obj_type: item_type::MELEE_WEAPON,
            valid_locations: pyreal_presentation::appraisal::equip::SPEED_SHOWN,
            weapon: Some(WeaponView {
                weapon_damage: 44,
                damage_variance: 0.5,
                weapon_time: 30,
                weapon_offense: 1.05,
                ..WeaponView::default()
            }),
            workmanship: Some(7),
            ..AppraisalView::default()
        };
        assert_eq!(
            line(&item("Steel Yaoji", None), &view),
            "Steel Yaoji, damage 22 to 44, speed Fast (30), attack +5%, workmanship 7"
        );
    }

    #[test]
    fn armour_gives_its_armor_level_and_what_it_covers() {
        let view = AppraisalView {
            success: true,
            obj_type: item_type::ARMOR,
            valid_locations: 0x200 | 0x400 | 0x800,
            armor_level: Some(220),
            workmanship: Some(6),
            ..AppraisalView::default()
        };
        assert_eq!(
            line(&item("Platemail Hauberk", None), &view),
            "Platemail Hauberk, armor level 220, covers chest, abdomen and upper arms"
        );
    }

    #[test]
    fn jewellery_gives_its_spells() {
        let view = AppraisalView {
            success: true,
            obj_type: item_type::JEWELRY,
            workmanship: Some(5),
            magic: spells(&["Major Strength", "Epic Focus"]),
            ..AppraisalView::default()
        };
        assert_eq!(
            line(&item("Gold Ring", None), &view),
            "Gold Ring, spells Major Strength and Epic Focus"
        );
    }

    #[test]
    fn clothing_gives_its_spell() {
        let view = AppraisalView {
            success: true,
            obj_type: item_type::CLOTHING,
            valid_locations: 0x2 | 0x4,
            magic: spells(&["Major Coordination"]),
            ..AppraisalView::default()
        };
        assert_eq!(
            line(&item("Flared Shirt", None), &view),
            "Flared Shirt, spell Major Coordination"
        );
    }

    #[test]
    fn a_stack_gives_how_many_are_in_it() {
        let view = AppraisalView {
            success: true,
            obj_type: item_type::SPELL_COMPONENTS,
            ..AppraisalView::default()
        };
        assert_eq!(
            line(&item("Prismatic Taper", Some(1250)), &view),
            "Prismatic Taper, stack of 1,250"
        );
    }

    #[test]
    fn salvage_gives_its_material_and_average_workmanship() {
        let view = AppraisalView {
            success: true,
            obj_type: item_type::TINKERING_MATERIAL,
            workmanship: Some(45),
            num_items_in_material: Some(8),
            description_material: Some("Steel".into()),
            ..AppraisalView::default()
        };
        assert_eq!(
            line(&item("Salvage", None), &view),
            "Salvage, material steel, workmanship 5.63"
        );
        // A name that says its material is not told it again.
        assert_eq!(
            line(&item("Salvaged Steel", None), &view),
            "Salvaged Steel, workmanship 5.63"
        );
    }

    #[test]
    fn a_gem_gives_its_workmanship_and_spell() {
        let view = AppraisalView {
            success: true,
            obj_type: item_type::GEM,
            workmanship: Some(4),
            description_material: Some("Ruby".into()),
            magic: spells(&["Heal Self VI"]),
            ..AppraisalView::default()
        };
        assert_eq!(
            line(&item("Ruby", None), &view),
            "Ruby, workmanship 4, spell Heal Self VI"
        );
    }

    #[test]
    fn an_item_not_assessed_gives_its_name_alone() {
        let it = item("Steel Yaoji", None);
        for status in [Status::Unknown, Status::Waiting, Status::NoReply] {
            assert_eq!(Line::of(&it, status).fit(250), "Steel Yaoji");
        }
        // A failed assess knows nothing worth pasting, but a stack still says how many.
        let failed = Appraised::default();
        assert_eq!(
            Line::of(&item("Pyreal Mote", Some(3)), Status::Failed(&failed)).fit(250),
            "Pyreal Mote, stack of 3"
        );
    }

    #[test]
    fn a_long_line_is_cut_at_whole_parts_and_spells_shorten_to_a_count() {
        let names: Vec<&str> = vec![
            "Epic Strength",
            "Epic Endurance",
            "Epic Coordination",
            "Legendary Quickness",
            "Major Focus",
        ];
        let view = AppraisalView {
            success: true,
            obj_type: item_type::JEWELRY,
            magic: spells(&names),
            ..AppraisalView::default()
        };
        let a = ready(&view);
        let l = Line::of(&item("Bracelet", None), Status::Ready(&a));
        assert_eq!(
            l.fit(60),
            "Bracelet, spells Epic Strength, Epic Endurance and 3 more"
        );
        assert_eq!(l.fit(20), "Bracelet");
        assert!(l.fit(500).chars().count() <= LONGEST);
        // A name longer than the room is cut at a space.
        let long = Line::of(
            &item("Ancient Mhoire Armor Breastplate", None),
            Status::Unknown,
        );
        assert_eq!(long.fit(20), "Ancient Mhoire Armor");
    }
}
