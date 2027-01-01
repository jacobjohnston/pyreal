use super::*;

/// A weapon's Use text in the shape the live server sends: its own line, a details block with
/// two knot traits, then the weapon mods in the server's alphabetical order.
const WAND: &str = "Use this item to cast spells.\n\n\
Property Details:\n\
- Overpowering Intent [90%]: +9% War, Void and Life Magic skill against monster resistance\n\
- Harbinger's Guard [70%]: +84 shield armor\n\
\n\
Weapon Mods:\n\
- Ambush [61%]: +18.42% damage against a full-health target\n\
- Bloodthirst [83%]: +5 damage rating\n\
- Devastation [67%]: +4 critical damage rating\n\
- Precision [88%]: +21.9% critical chance";

/// A summoner's caster: a named line, two sentences, and mods tagged with who gets them.
const FOCUS: &str = "Property Details:\n\
- Summoner Focus: your summons deal +48% damage while this is wielded\n\
- Your own damage, except Drain Health, is 75% lower while this is wielded\n\
- Your summons share this focus's Crippling Blow\n\
\n\
Weapon Mods:\n\
- Attunement [91%]: +25.5% elemental damage mod\n\
- Defensive Weapon (You + Summon) [95%]: +190 shield armor level against frontal blows\n\
- Precision (Summon) [72%]: +18.03% critical chance\n\
- Recovery [60%]: +30.1% natural regeneration";

/// Armor as the server's source writes it since 2026-11-27: each gear mod says whether it works
/// without its ability, and the capacity closes the block.
const HELM: &str = "Property Details:\n\
- Deadeye [83%]: +2.32% missile damage (Works without the ability)\n\
- Splitshot [40%]: +3.5% extra-arrow damage multiplier (Requires Multishot trained)\n\
- Mod Capacity: 2";

fn names(lines: &[Line]) -> Vec<(&str, Kind)> {
    lines.iter().map(|l| (l.name.as_str(), l.kind)).collect()
}

#[test]
fn a_weapon_s_two_blocks_read_into_traits_and_weapon_mods() {
    let lines = read(WAND);
    assert_eq!(
        names(&lines),
        [
            ("Overpowering Intent", Kind::Trait),
            ("Harbinger's Guard", Kind::Trait),
            ("Ambush", Kind::WeaponMod),
            ("Bloodthirst", Kind::WeaponMod),
            ("Devastation", Kind::WeaponMod),
            ("Precision", Kind::WeaponMod),
        ]
    );
    assert!(lines[..2].iter().all(|l| l.block == Block::Details));
    assert!(lines[2..].iter().all(|l| l.block == Block::WeaponMods));
    let precision = &lines[5];
    assert_eq!(precision.roll, Some(88));
    assert_eq!(precision.effect, "+21.9% critical chance");
    assert_eq!(precision.value, Some(21.9));
    assert_eq!(precision.unit, "%");
    assert_eq!(precision.shown_value(), "+21.9%");
    // A whole number with no unit, and the brackets' place in the line.
    let guard = &lines[1];
    assert_eq!((guard.value, guard.unit.as_str()), (Some(84.0), ""));
    let (from, to) = guard.roll_at.expect("a roll");
    assert_eq!(&guard.text[from..to], "[70%]");
    assert_eq!(weapon_rolls(&lines), Some(61 + 83 + 67 + 88));
}

#[test]
fn text_with_no_block_reads_as_nothing() {
    assert!(read("Use this item to drink it.").is_empty());
    assert!(read("").is_empty());
    // The heading alone, and lines after a block's end, add nothing.
    assert!(read("Property Details:").is_empty());
    assert_eq!(
        read("Weapon Mods:\n- Heft [62%]: +13.6 damage\n\nA note.").len(),
        1
    );
}

#[test]
fn a_summoner_s_caster_keeps_its_tags_and_sentences() {
    let lines = read(FOCUS);
    assert_eq!(
        names(&lines),
        [
            ("Summoner Focus", Kind::Bonus),
            ("", Kind::Note),
            ("", Kind::Note),
            ("Attunement", Kind::WeaponMod),
            ("Defensive Weapon", Kind::WeaponMod),
            ("Precision", Kind::WeaponMod),
            ("Recovery", Kind::WeaponMod),
        ]
    );
    assert_eq!(lines[0].value, Some(48.0));
    assert_eq!(
        lines[1].effect,
        "Your own damage, except Drain Health, is 75% lower while this is wielded"
    );
    assert_eq!(lines[4].tag.as_deref(), Some("You + Summon"));
    assert_eq!(lines[4].roll, Some(95));
    assert_eq!(lines[5].tag.as_deref(), Some("Summon"));
    // A share below the whole is in the tag too.
    let shared = line(
        Block::WeaponMods,
        "- Precision (Summon 50%) [72%]: +18.03% critical chance",
    );
    assert_eq!(shared.name, "Precision");
    assert_eq!(shared.tag.as_deref(), Some("Summon 50%"));
    assert_eq!(shared.roll, Some(72));
}

#[test]
fn a_gear_mod_says_whether_it_needs_its_ability() {
    let lines = read(HELM);
    assert_eq!(
        names(&lines),
        [
            ("Deadeye", Kind::GearMod),
            ("Splitshot", Kind::GearMod),
            ("Mod Capacity", Kind::Fact),
        ]
    );
    assert_eq!(lines[0].ability, Ability::Free);
    assert_eq!(lines[0].effect, "+2.32% missile damage");
    assert_eq!(lines[1].ability, Ability::Requires("Multishot".into()));
    assert_eq!(lines[1].effect, "+3.5% extra-arrow damage multiplier");
    let (from, to) = lines[1].ability_at.expect("a note");
    assert_eq!(&lines[1].text[from..to], "(Requires Multishot trained)");
    assert_eq!(lines[2].value, Some(2.0));
    assert!(!lines[2].compared());
}

#[test]
fn the_units_and_signs_of_the_server_s_effects_read() {
    for (text, value, unit, lowers, shown) in [
        ("- Fast Aim [50%]: +1.5pp missile accuracy low end", 1.5, "pp", false, "+1.5pp"),
        ("- Lingering Fury [50%]: +2s Frenzy stack window", 2.0, "s", false, "+2s"),
        ("- Bloodletting [50%]: +1.25m Crimson Harvest radius", 1.25, "m", false, "+1.25m"),
        ("- Sanguinate [50%]: +0.125x Exsanguinate burst multiplier", 0.125, "x", false, "+0.125x"),
        ("- Efficiency [70%]: -4.2% attack stamina or spell mana cost", 4.2, "%", true, "-4.2%"),
        ("- Frugal Hand [40%]: -3.5% stamina and mana usage", 3.5, "%", true, "-3.5%"),
        ("- Shield Bypass [80%]: 12.5% of a shield ignored", 12.5, "%", false, "+12.5%"),
        ("- Second Wind [80%]: restores 3% of your maximum vitals on a killing blow", 3.0, "%", false, "+3%"),
        ("- Mana Well [80%]: restores 40 mana to every equipped item on a killing blow", 40.0, "", false, "+40"),
        ("- Rose's Bargain [55%]: +60 shield armor, -12 maximum health", 60.0, "", false, "+60"),
        (
            "- Glass Turtle [50%]: left wrist +3 damage resist rating, -2 damage rating; right wrist +3 damage rating, -2 damage resist rating",
            3.0,
            "",
            false,
            "+3",
        ),
        ("- Harbinger's Celerity [50%]: +4.5% attack speed, +9% cast speed", 4.5, "%", false, "+4.5%"),
    ] {
        let l = line(Block::Details, text);
        assert_eq!(l.value, Some(value), "{text}");
        assert_eq!((l.unit.as_str(), l.lowers), (unit, lowers), "{text}");
        assert_eq!(l.shown_value(), shown, "{text}");
        assert_eq!(l.roll.is_some(), l.is_mod(), "{text}");
    }
}

#[test]
fn the_other_lines_of_the_details_block_read_by_their_shape() {
    for (text, name, kind, value) in [
        ("- Uses remaining: 7 of 10", "Uses remaining", Kind::Fact, Some(7.0)),
        ("- Multi Shot: Fires 2 additional arrows in a 30° arc.", "Multi Shot", Kind::Bonus, Some(2.0)),
        ("- Resistance Cleaving: Life", "Resistance Cleaving", Kind::Fact, None),
        ("- Life Rending", "", Kind::Note, None),
        (
            "- Damage bonus for Life: +7% vs. monsters, +3.5% vs. players (includes +2% from enchantments)",
            "Damage bonus for Life",
            Kind::Bonus,
            Some(7.0),
        ),
        (
            "- Aspects: Attack 1 / Defense 2 / Utility 0 (3 of 10)",
            "Aspects",
            Kind::Fact,
            Some(1.0),
        ),
        ("- Fortitude: 2% less damage taken", "Fortitude", Kind::Bonus, Some(2.0)),
        (
            "- Penetration: +0.4% elemental damage, or 0.8% of elemental resistance ignored if that is greater",
            "Penetration",
            Kind::Bonus,
            Some(0.4),
        ),
        ("- Resolve: +2% chance on kill to remove a debuff", "Resolve", Kind::Bonus, Some(2.0)),
        (
            "- Rear Guard: 60 armor vs attacks from behind (cloak level 3)",
            "Rear Guard",
            Kind::Bonus,
            Some(60.0),
        ),
        ("- Proc Amplifier: +12%", "Proc Amplifier", Kind::Bonus, Some(12.0)),
        (
            "- Armor Tinkering 420: 3 bags (Steel, Alabaster)",
            "Armor Tinkering 420",
            Kind::Fact,
            Some(3.0),
        ),
        (
            "- Your worn armor: 3 of 5 dyeable pieces can take this colour.",
            "Your worn armor",
            Kind::Fact,
            Some(3.0),
        ),
        (
            "- Wear your armor and appraise this again to see which pieces it will take.",
            "",
            Kind::Note,
            None,
        ),
    ] {
        let l = line(Block::Details, text);
        assert_eq!((l.name.as_str(), l.kind, l.value), (name, kind, value), "{text}");
        assert!(l.roll.is_none() && l.ability == Ability::Unsaid, "{text}");
    }
    // The notes the reader does not know stay in the effect.
    let cloak = line(
        Block::Details,
        "- Rear Guard: 60 armor vs attacks from behind (cloak level 3)",
    );
    assert_eq!(
        cloak.effect,
        "60 armor vs attacks from behind (cloak level 3)"
    );
}

#[test]
fn a_paragon_weapon_s_notes_and_summary_read() {
    let text = "Weapon Mods:\n\
- Devastation [92%]: +6 critical damage rating (rolled 80% + Paragon 10%)\n\
- Heft [100%]: +22 damage (rolled 95% + Paragon 20%, capped)\n\
- Quickening [10%]: +1.2% attack speed (Paragon)\n\
- Weak Point: +1 critical chance rating\n\
- Paragon 53/55: Devastation x1, Heft x2\n\
- Tinkers: 4 Iron, 3 Brass, 3 Granite";
    let lines = read(text);
    assert_eq!(
        names(&lines),
        [
            ("Devastation", Kind::WeaponMod),
            ("Heft", Kind::WeaponMod),
            ("Quickening", Kind::WeaponMod),
            ("Weak Point", Kind::WeaponMod),
            ("Paragon 53/55", Kind::Fact),
            ("Tinkers", Kind::Fact),
        ]
    );
    assert_eq!(lines[0].effect, "+6 critical damage rating");
    assert_eq!(
        lines[0].paragon.as_deref(),
        Some("rolled 80% + Paragon 10%")
    );
    assert_eq!((lines[0].roll, lines[0].own_roll()), (Some(92), Some(80)));
    assert_eq!(lines[1].own_roll(), Some(95));
    assert_eq!((lines[2].roll, lines[2].own_roll()), (Some(10), None));
    // A mod whose roll the server could not work out keeps its place without one.
    assert_eq!((lines[3].roll, lines[3].value), (None, Some(1.0)));
    // The aura counts the weapon's own rolls, not its gems.
    assert_eq!(weapon_rolls(&lines), Some(80 + 95));
    assert_eq!(weapon_rolls(&read(HELM)), None);
}

#[test]
fn a_drift_lock_s_note_hides_no_note_before_it() {
    let heft = line(
        Block::WeaponMods,
        "- Heft [92%]: +22 damage (rolled 80% + Paragon 10%) (Locked)",
    );
    assert!(heft.locked);
    assert_eq!(
        (heft.effect.as_str(), heft.own_roll()),
        ("+22 damage", Some(80))
    );
    let deadeye = line(
        Block::Details,
        "- Deadeye [40%]: +3% missile damage (Requires Sharpshooter trained) (Locked)",
    );
    assert_eq!(deadeye.kind, Kind::GearMod);
    assert_eq!(deadeye.ability, Ability::Requires("Sharpshooter".into()));
    assert_eq!(
        (deadeye.effect.as_str(), deadeye.locked),
        ("+3% missile damage", true)
    );
    // A lock on one of a line's several counts is none of the whole line's.
    let aspects = line(Block::Details, "- Aspects: Attack 3 (Locked) / Defense 2");
    assert_eq!(
        (aspects.effect.as_str(), aspects.locked),
        ("Attack 3 (Locked) / Defense 2", false)
    );
}

#[test]
fn summed_rolls_earn_the_auras_at_300_350_and_375() {
    assert_eq!(aura(299), None);
    assert_eq!(aura(300), Some("Exceptional"));
    assert_eq!(aura(349), Some("Exceptional"));
    assert_eq!(aura(350), Some("Elite"));
    assert_eq!(aura(375), Some("God"));
    assert_eq!(aura(400), Some("God"));
}

#[test]
fn worn_mods_add_up_by_name() {
    let helm = read(HELM);
    let coat = read(
        "Property Details:\n\
- Deadeye [50%]: +1.4% missile damage (Works without the ability)\n\
- Bulwark [75%]: +1.5% damage reduction (Works without the ability)",
    );
    let wand = read(WAND);
    let all = totals(&[&helm, &coat, &wand]);
    let deadeye = &all[0];
    assert_eq!(deadeye.name, "Deadeye");
    assert_eq!(deadeye.rolls, 133);
    assert_eq!(deadeye.shown_value(), "+3.72%");
    assert_eq!(deadeye.shown_effect(), "+3.72% missile damage");
    assert_eq!(
        deadeye.items.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
        [0, 1]
    );
    let splitshot = &all[1];
    assert_eq!(splitshot.ability, Ability::Requires("Multishot".into()));
    assert_eq!(splitshot.items.len(), 1);
    // The capacity is no mod, and the weapon's mods follow the armor's.
    assert!(all.iter().all(|t| t.name != "Mod Capacity"));
    assert_eq!(
        all.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
        [
            "Deadeye",
            "Splitshot",
            "Bulwark",
            "Overpowering Intent",
            "Harbinger's Guard",
            "Ambush",
            "Bloodthirst",
            "Devastation",
            "Precision",
        ]
    );
    // An effect with no sign keeps none when added up.
    let a =
        read("Property Details:\n- Rear Guard: 60 armor vs attacks from behind (cloak level 3)");
    let b =
        read("Property Details:\n- Rear Guard: 40 armor vs attacks from behind (cloak level 2)");
    assert_eq!(
        totals(&[&a, &b])[0].shown_effect(),
        "100 armor vs attacks from behind (cloak level 3)"
    );
}

#[test]
fn an_item_s_mods_compare_with_what_is_worn() {
    let item = read(WAND);
    let worn = read(
        "Weapon Mods:\n\
- Devastation [83%]: +5 critical damage rating\n\
- Execution [85%]: +42.5% critical damage\n\
- Precision [84%]: +20.9% critical chance",
    );
    let rows = compare(&item, &[&worn]);
    let row = |name: &str| rows.iter().find(|d| d.name == name).expect(name);
    // More, less, and a mod only one of them has.
    assert_eq!(row("Precision").better, Some(true));
    assert_eq!(row("Precision").shown_item(), "+21.9%");
    assert_eq!(row("Precision").shown_by(), "+1%");
    assert_eq!(row("Devastation").better, Some(false));
    assert_eq!(row("Devastation").shown_by(), "-1");
    assert_eq!(row("Ambush").worn, 0.0);
    assert_eq!(row("Ambush").better, Some(true));
    assert_eq!(row("Execution").item, 0.0);
    assert_eq!(row("Execution").shown_by(), "-42.5%");
    // The item's own come first in its order, then what only the worn one has.
    assert_eq!(
        rows.first().map(|d| d.name.as_str()),
        Some("Overpowering Intent")
    );
    assert_eq!(rows.last().map(|d| d.name.as_str()), Some("Execution"));
    // A mod that lowers a cost is better with more of it, and is written with its sign.
    let a = read("Weapon Mods:\n- Efficiency [70%]: -4.2% attack stamina or spell mana cost");
    let b = read("Weapon Mods:\n- Efficiency [50%]: -3% attack stamina or spell mana cost");
    let d = &compare(&a, &[&b])[0];
    assert_eq!((d.better, d.shown_by().as_str()), (Some(true), "-1.2%"));
    // Two worn pieces count together, and the same on both sides is no difference.
    let helm = read(HELM);
    let same = compare(&helm, &[&helm]);
    assert!(same.iter().all(|d| d.better.is_none()));
    let both = compare(&helm, &[&helm, &helm]);
    assert_eq!(both[0].worn, 4.64);
    assert_eq!(both[0].better, Some(false));
}

#[test]
fn a_search_names_a_mod_and_its_least_roll() {
    let lines = read(WAND);
    for (words, hit) in [
        ("precision", true),
        ("prec", true),
        ("PRECISION 88", true),
        ("precision 89", false),
        ("harb guard", true),
        ("guard 70%", true),
        ("deadeye", false),
        ("85", true),
        ("95", false),
        ("intent guard", false),
    ] {
        assert_eq!(named(&lines, words), hit, "{words}");
    }
    // A fact is no mod to search for.
    assert!(!named(&read(HELM), "capacity"));
    assert!(named(&read(HELM), "split 40"));
}
