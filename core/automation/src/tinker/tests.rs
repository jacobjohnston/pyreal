use super::*;

fn trained(buffed: u32) -> Skill {
    Skill {
        known: true,
        buffed,
        trained: true,
    }
}

fn row(bench: Bench, material: u32) -> Salvage {
    *bench
        .salvage()
        .iter()
        .find(|s| s.material == material)
        .expect("the bench has the salvage")
}

fn bag(id: u32, material: u32, workmanship: f64) -> Bag {
    Bag {
        id,
        material,
        workmanship,
        foolproof: false,
    }
}

fn armor(tinks: u32) -> Item {
    Item {
        id: 1,
        name: "Steel Breastplate".into(),
        item_type: 0x2,
        workmanship: 7.0,
        tinks: Some(tinks),
        imbued: Some(false),
        ..Item::default()
    }
}

#[test]
fn the_difficulty_is_aces_formula() {
    // Steel (12) on an item of 7 from a bag of 8: 60 + 168 - 38.4, floored.
    assert_eq!(difficulty(m::STEEL, 7.0, 8.0, 0), Some(189));
    // The fourth tink is 1.6 times as hard.
    assert_eq!(difficulty(m::STEEL, 7.0, 8.0, 3), Some(303));
    // A bag worse than the item counts its workmanship once, not twice.
    assert_eq!(difficulty(m::STEEL, 7.0, 6.0, 0), Some(213));
    assert_eq!(difficulty(m::BLACK_OPAL, 10.0, 10.0, 0), Some(420));
    assert_eq!(difficulty(m::GOLD, 1.0, 10.0, 9), Some(135));
    assert_eq!(difficulty(m::STEEL, 7.0, 8.0, 10), None);
}

#[test]
fn the_chance_follows_the_skill_curve_and_an_imbue_is_a_third() {
    let steel = row(Bench::Armor, m::STEEL);
    let c = chance(
        &steel,
        m::STEEL,
        trained(250),
        7.0,
        8.0,
        0,
        Bonus::default(),
        false,
    );
    assert_eq!(c.map(percent), Some(86));
    let c = chance(
        &steel,
        m::STEEL,
        trained(250),
        7.0,
        8.0,
        3,
        Bonus::default(),
        false,
    );
    assert_eq!(c.map(percent), Some(17));
    let opal = row(Bench::Melee, m::BLACK_OPAL);
    let c = chance(
        &opal,
        m::BLACK_OPAL,
        trained(420),
        10.0,
        10.0,
        0,
        Bonus::default(),
        false,
    );
    assert_eq!(c.map(percent), Some(17));
    // Charmed Smith adds 5 percent to the third.
    let smith = Bonus { craft: 0, imbue: 1 };
    let c = chance(
        &opal,
        m::BLACK_OPAL,
        trained(420),
        10.0,
        10.0,
        0,
        smith,
        false,
    );
    assert_eq!(c.map(percent), Some(22));
    // The Craftsman augmentation adds to the skill.
    let craft = Bonus {
        craft: 50,
        imbue: 0,
    };
    let c = chance(&steel, m::STEEL, trained(250), 7.0, 6.0, 0, craft, false);
    assert_eq!(c.map(percent), Some(93));
}

#[test]
fn foolproof_bags_and_skill_free_salvage_never_fail() {
    let opal = row(Bench::Melee, m::BLACK_OPAL);
    let c = chance(
        &opal,
        m::BLACK_OPAL,
        trained(1),
        10.0,
        1.0,
        9,
        Bonus::default(),
        true,
    );
    assert_eq!(c, Some(1.0));
    for material in [m::SILK, m::IVORY, m::LEATHER, m::SANDSTONE] {
        let s = row(Bench::Items, material);
        let c = chance(
            &s,
            material,
            Skill::default(),
            5.0,
            1.0,
            0,
            Bonus::default(),
            false,
        );
        assert_eq!(c, Some(1.0), "{}", s.name);
    }
}

#[test]
fn the_wiki_decides_the_skill_of_each_salvage() {
    for bench in [Bench::Melee, Bench::Missile, Bench::Caster] {
        for material in [m::BLACK_OPAL, m::FIRE_OPAL, m::SUNSTONE] {
            assert_eq!(row(bench, material).skill, Some(MAGIC_ITEM_TINKERING));
        }
        assert_eq!(row(bench, REND).skill, Some(WEAPON_TINKERING));
        assert_eq!(row(bench, m::BRASS).skill, Some(WEAPON_TINKERING));
    }
    assert_eq!(row(Bench::Armor, m::PERIDOT).skill, Some(ARMOR_TINKERING));
    assert_eq!(row(Bench::Armor, m::COPPER).skill, Some(ITEM_TINKERING));
    assert_eq!(
        row(Bench::Jewelry, m::AGATE).skill,
        Some(MAGIC_ITEM_TINKERING)
    );
    assert_eq!(
        row(Bench::Caster, m::OPAL).skill,
        Some(MAGIC_ITEM_TINKERING)
    );
    assert!(!row(Bench::Items, m::LEATHER).slot);
}

#[test]
fn an_untrained_or_unread_skill_has_no_chance() {
    let steel = row(Bench::Armor, m::STEEL);
    let untrained = Skill {
        known: true,
        buffed: 200,
        trained: false,
    };
    assert_eq!(
        chance(
            &steel,
            m::STEEL,
            untrained,
            7.0,
            8.0,
            0,
            Bonus::default(),
            false
        ),
        None
    );
    assert_eq!(
        chance(
            &steel,
            m::STEEL,
            Skill::default(),
            7.0,
            8.0,
            0,
            Bonus::default(),
            false
        ),
        None
    );
}

#[test]
fn a_plan_imbues_first_cuts_tinks_to_the_free_slots_and_takes_one_bag_a_step() {
    let counts = BTreeMap::from([(m::PERIDOT, 1), (m::ZIRCON, 1), (m::STEEL, 5)]);
    let bags = [
        bag(10, m::PERIDOT, 10.0),
        bag(11, m::ZIRCON, 10.0),
        bag(20, m::STEEL, 8.0),
        bag(21, m::STEEL, 10.0),
        bag(22, m::STEEL, 7.0),
    ];
    let skill = |_| trained(300);
    let steps = plan(
        Bench::Armor,
        &armor(7),
        &counts,
        &skill,
        &bags,
        Bonus::default(),
    );
    // One imbue, then the three free slots.
    let names: Vec<&str> = steps.iter().map(Step::name).collect();
    assert_eq!(names, ["Peridot", "Steel", "Steel"]);
    assert_eq!(steps.iter().map(|s| s.tinks).collect::<Vec<_>>(), [7, 8, 9]);
    // Each Steel step has its own bag, the best chance first.
    let bags_used: Vec<u32> = steps[1..]
        .iter()
        .filter_map(|s| s.bag.map(|b| b.0))
        .collect();
    assert_eq!(bags_used, [21, 20]);
    assert!(all_work(&steps).is_some_and(|c| c < steps[0].chance.unwrap_or(0.0)));
}

#[test]
fn equal_chances_keep_the_better_bag() {
    // Gold at 5000 skill is 100% from either bag, so the worse bag is used.
    let counts = BTreeMap::from([(m::GOLD, 1)]);
    let bags = [bag(1, m::GOLD, 10.0), bag(2, m::GOLD, 3.0)];
    let item = Item {
        workmanship: 2.0,
        tinks: Some(0),
        item_type: 0x80,
        ..Item::default()
    };
    let steps = plan(
        Bench::Items,
        &item,
        &counts,
        &|_| trained(5000),
        &bags,
        Bonus::default(),
    );
    assert_eq!(steps[0].bag, Some((2, 3.0)));
}

#[test]
fn a_plan_says_why_a_step_has_no_chance() {
    let counts = BTreeMap::from([(m::STEEL, 1)]);
    let steps = plan(
        Bench::Armor,
        &armor(0),
        &counts,
        &|_| trained(300),
        &[],
        Bonus::default(),
    );
    assert_eq!(
        steps[0].why,
        "no full salvage bag is available in your packs"
    );
    let untrained = |_| Skill {
        known: true,
        buffed: 10,
        trained: false,
    };
    let bags = [bag(1, m::STEEL, 9.0)];
    let steps = plan(
        Bench::Armor,
        &armor(0),
        &counts,
        &untrained,
        &bags,
        Bonus::default(),
    );
    assert_eq!(steps[0].why, "Armor Tinkering is not trained");
    assert_eq!(all_work(&steps), None);
}

#[test]
fn the_rend_follows_the_damage_type_and_an_imbued_item_takes_no_other() {
    let counts = BTreeMap::from([(REND, 1), (m::IRON, 1)]);
    let mut sword = Item {
        workmanship: 6.0,
        item_type: 0x1,
        tinks: Some(0),
        imbued: Some(false),
        damage_type: 3,
        ..Item::default()
    };
    let bags = [bag(1, m::IMPERIAL_TOPAZ, 9.0), bag(2, m::IRON, 9.0)];
    let steps = plan(
        Bench::Melee,
        &sword,
        &counts,
        &|_| trained(400),
        &bags,
        Bonus::default(),
    );
    assert_eq!(
        steps.iter().map(Step::name).collect::<Vec<_>>(),
        ["Imperial Topaz", "Iron"]
    );
    assert_eq!(steps[1].tinks, 1);
    sword.imbued = Some(true);
    let steps = plan(
        Bench::Melee,
        &sword,
        &counts,
        &|_| trained(400),
        &bags,
        Bonus::default(),
    );
    assert_eq!(steps.iter().map(Step::name).collect::<Vec<_>>(), ["Iron"]);
    // Nether has no rend.
    assert_eq!(rend_for(0x400), None);
}

#[test]
fn retained_and_mana_decide_the_one_time_salvage() {
    let counts = BTreeMap::from([(m::LEATHER, 1), (m::SANDSTONE, 1), (m::MOONSTONE, 2)]);
    let bags = [bag(1, m::LEATHER, 5.0), bag(2, m::SANDSTONE, 5.0)];
    let item = Item {
        workmanship: 5.0,
        tinks: Some(10),
        item_type: 0x8,
        ..Item::default()
    };
    let steps = plan(
        Bench::Items,
        &item,
        &counts,
        &|_| trained(300),
        &bags,
        Bonus::default(),
    );
    // No mana, no Moonstone; not retained, so Leather and not Sandstone. Leather takes no slot,
    // so a full item still takes it.
    assert_eq!(
        steps.iter().map(Step::name).collect::<Vec<_>>(),
        ["Leather"]
    );
    assert_eq!(steps[0].chance, Some(1.0));
}

#[test]
fn the_benches_take_their_items() {
    assert!(Bench::Armor.takes(0x4));
    assert!(Bench::Missile.takes(0x100));
    assert!(Bench::Caster.takes(0x8000));
    assert!(!Bench::Melee.takes(0x100));
    assert!(Bench::Items.takes(0x8));
    assert!(!Bench::Items.takes(0x4000_0000));
    assert_eq!(Bench::from_word("Jewelry"), Some(Bench::Jewelry));
    assert!(is_foolproof("Foolproof Black Opal"));
}

#[test]
fn covenant_armor_takes_no_steel() {
    let counts = BTreeMap::from([(m::STEEL, 2), (m::BRONZE, 1)]);
    let bags = [bag(1, m::STEEL, 10.0), bag(2, m::BRONZE, 10.0)];
    let cov = Item {
        name: "Covenant Breastplate".into(),
        ..armor(0)
    };
    let steps = plan(
        Bench::Armor,
        &cov,
        &counts,
        &|_| trained(400),
        &bags,
        Bonus::default(),
    );
    assert_eq!(steps.iter().map(Step::name).collect::<Vec<_>>(), ["Bronze"]);
}
