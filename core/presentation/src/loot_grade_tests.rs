use super::*;
use pyreal_client_contract::{AppraisalSpellView, WeaponView};

const TACHI: u32 = 353;
const YUMI: u32 = 363;
const HAUBERK: u32 = 71;
const TOWER_SHIELD: u32 = 95;
const WAND: u32 = 2472;

fn tachi(damage: i32, offense: f64) -> AppraisalView {
    AppraisalView {
        valid_locations: 0x0010_0000,
        weapon: Some(WeaponView {
            weapon_skill: HEAVY_WEAPONS,
            weapon_damage: damage,
            damage_variance: 0.5,
            weapon_time: 35,
            weapon_offense: offense,
            damage_mod: 1.0,
            ..WeaponView::default()
        }),
        ..AppraisalView::default()
    }
}

#[test]
fn eor_heavy_sword_damage_grades_against_every_tier() {
    let grade = |d| grade_item(&tachi(d, 1.0), EraId::Eor, TACHI, &[]).damage;
    assert_eq!(grade(30), None);
    assert_eq!(grade(48), Some(1));
    assert_eq!(grade(66), Some(2));
    assert_eq!(grade(67), Some(3));
    assert_eq!(grade(70), Some(4));
}

#[test]
fn anything_past_the_best_roll_is_legendary() {
    assert_eq!(
        grade_item(&tachi(90, 1.0), EraId::Eor, TACHI, &[]).damage,
        Some(4)
    );
    assert_eq!(
        grade_item(&tachi(10, 1.3), EraId::Eor, TACHI, &[]).offense,
        Some(4)
    );
}

#[test]
fn eor_attack_bonus_uses_the_sword_script() {
    let g = |o| grade_item(&tachi(40, o), EraId::Eor, TACHI, &[]).offense;
    assert_eq!(g(1.05), None);
    assert_eq!(g(1.11), Some(1));
    assert_eq!(g(1.18), Some(3));
}

#[test]
fn items_outside_the_loot_tables_are_graded_by_their_own_properties() {
    let mut p = tachi(70, 1.2);
    p.weapon_type = Some(2);
    let g = grade_item(&p, EraId::Eor, 999_999, &[]);
    assert_eq!(g.damage, Some(4));
    assert_eq!(g.offense, Some(4));
    // Speed needs the item's own speed, which no table has for it.
    assert_eq!(g.speed, None);
    // On Launch, damage is the part added to the item's own, so it stays plain.
    assert_eq!(grade_item(&p, EraId::Launch, 999_999, &[]).damage, None);
}

#[test]
fn launch_grades_damage_above_the_base() {
    let g = |d| grade_item(&tachi(d, 1.0), EraId::Launch, TACHI, &[]).damage;
    assert_eq!(g(10), None);
    assert_eq!(g(12), Some(1));
    assert_eq!(g(16), Some(4));
}

#[test]
fn infiltration_grades_damage_above_the_base() {
    let g = |d| grade_item(&tachi(d, 1.0), EraId::Infiltration, TACHI, &[]).damage;
    assert_eq!(g(20), None);
    assert_eq!(g(37), Some(1));
    assert_eq!(g(53), Some(4));
}

#[test]
fn speed_is_graded_as_percent_faster_than_the_base() {
    let mut p = tachi(40, 1.0);
    if let Some(w) = p.weapon.as_mut() {
        w.weapon_time = 25;
    }
    assert_eq!(grade_item(&p, EraId::Eor, TACHI, &[]).speed, Some(3));
}

#[test]
fn eor_launcher_damage_modifier() {
    let p = AppraisalView {
        valid_locations: 0x0040_0000,
        weapon: Some(WeaponView {
            weapon_skill: 47,
            damage_mod: 2.4,
            weapon_time: 45,
            ..WeaponView::default()
        }),
        ..AppraisalView::default()
    };
    assert_eq!(grade_item(&p, EraId::Eor, YUMI, &[]).damage_mod, Some(2));
}

#[test]
fn a_launchers_elemental_bonus_is_graded_on_its_own_line() {
    let mut p = AppraisalView {
        success: true,
        valid_locations: 0x0040_0000,
        ammo_type: 1,
        elemental_damage_bonus: Some(22),
        weapon: Some(WeaponView {
            damage_type: 0x10,
            weapon_skill: 47,
            weapon_time: 45,
            weapon_offense: 1.0,
            ..WeaponView::default()
        }),
        ..AppraisalView::default()
    };
    for era in [EraId::Eor, EraId::Infiltration] {
        p.loot_grades = grade_item(&p, era, YUMI, &[]);
        let runs = crate::appraisal::item_description_runs(&p);
        let colour = |start: &str| {
            runs.iter()
                .find(|r| r.text.starts_with(start))
                .map(|r| r.color)
        };
        assert_eq!(colour("Elemental Damage Bonus: 22, Fire."), Some(9));
        assert_eq!(colour("Damage Bonus: 0"), Some(0));
    }
}

#[test]
fn eor_armor_level_and_element_protection() {
    let mut mods = [1.2f32, 1.0, 0.8, 0.6, 1.5, 0.5, 0.0, 0.4];
    let p = |mods| AppraisalView {
        valid_locations: 0x1E00,
        armor_level: Some(304),
        armor_mods: Some(mods),
        ..AppraisalView::default()
    };
    let g = grade_item(&p(mods), EraId::Eor, HAUBERK, &[]);
    assert_eq!(g.armor_level, Some(4));
    // Fire 1.5 over a base of 0.6.
    assert_eq!(g.armor_mods[4], Some(4));
    assert_eq!(g.armor_mods[3], None);
    mods[4] = 0.8;
    assert_eq!(
        grade_item(&p(mods), EraId::Eor, HAUBERK, &[]).armor_mods[4],
        Some(1)
    );
}

#[test]
fn shields_use_the_shield_table() {
    let p = AppraisalView {
        valid_locations: 0x0020_0000,
        armor_level: Some(205),
        ..AppraisalView::default()
    };
    assert_eq!(
        grade_item(&p, EraId::Eor, TOWER_SHIELD, &[]).armor_level,
        Some(4)
    );
}

#[test]
fn caster_mana_conversion() {
    let p = AppraisalView {
        valid_locations: 0x0100_0000,
        mana_conversion_mod: Some(0.09),
        ..AppraisalView::default()
    };
    assert_eq!(
        grade_item(&p, EraId::Eor, WAND, &[]).mana_conversion,
        Some(2)
    );
}

#[test]
fn cantrips_by_name_and_spells_by_level() {
    let spell = |raw_id, name: &str| AppraisalSpellView {
        resolved: true,
        raw_id,
        name: name.to_owned(),
        ..AppraisalSpellView::default()
    };
    let mut p = tachi(40, 1.0);
    p.magic.spells = Some(vec![
        spell(1, "Blood Drinker VII"),
        spell(2, "Legendary Heavy Weapon Aptitude"),
        spell(3, "Minor Strength"),
        spell(4, "Blood Drinker V"),
    ]);
    let g = grade_item(&p, EraId::Eor, TACHI, &[(1, 7), (4, 5)]);
    assert_eq!(g.spells, vec![(1, 1), (2, 4), (3, 1)]);
}

#[test]
fn an_enchanted_value_keeps_its_enchantment_colour() {
    assert_eq!(graded_colour(1, Some(4)), 1);
    assert_eq!(graded_colour(0, Some(4)), 9);
    assert_eq!(graded_colour(0, None), 0);
}

#[test]
fn the_appraisal_text_carries_the_grades() {
    let spell = |raw_id, name: &str| AppraisalSpellView {
        resolved: true,
        raw_id,
        name: name.to_owned(),
        ..AppraisalSpellView::default()
    };
    let mut p = tachi(66, 1.18);
    p.success = true;
    p.weapon = p.weapon.map(|w| WeaponView {
        damage_type: 0x10,
        ..w
    });
    p.magic.spells = Some(vec![
        spell(1, "Blood Drinker VII"),
        spell(2, "Legendary Heavy Weapon Aptitude"),
    ]);
    p.loot_grades = grade_item(&p, EraId::Eor, TACHI, &[(1, 7)]);
    let runs = crate::appraisal::item_description_runs(&p);
    let colour = |start: &str| {
        runs.iter()
            .find(|r| r.text.starts_with(start))
            .map(|r| r.color)
    };
    assert_eq!(colour("Damage: "), Some(7));
    assert_eq!(colour("Bonus to Attack Skill"), Some(8));
    let spells = runs
        .iter()
        .find(|r| r.text.starts_with("Spells: "))
        .expect("spell line");
    assert_eq!(spells.color, 0);
    assert_eq!(
        spells.pieces,
        vec![vec![
            ("Spells: ".to_owned(), 0),
            ("Blood Drinker VII".to_owned(), 6),
            (", ".to_owned(), 0),
            ("Legendary Heavy Weapon Aptitude".to_owned(), 9),
        ]]
    );
    // The spell descriptions name them too.
    let described = runs.iter().flat_map(|r| r.pieces.iter()).any(|ps| {
        ps.len() > 1
            && ps[0].0 == "~ "
            && ps[1] == ("Legendary Heavy Weapon Aptitude".to_owned(), 9)
    });
    assert!(described);
}

#[test]
fn a_spell_name_inside_a_longer_one_is_not_coloured() {
    let pieces = crate::appraisal::spell_name_pieces_for_test(
        "Spells: Strength Self VII, Strength Self VI",
        &[("Strength Self VI", 6)],
    );
    assert_eq!(
        pieces,
        vec![
            ("Spells: Strength Self VII, ".to_owned(), 0),
            ("Strength Self VI".to_owned(), 6),
        ]
    );
}
