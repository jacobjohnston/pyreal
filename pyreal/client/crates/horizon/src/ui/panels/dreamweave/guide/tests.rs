//! The guide's checks, after the RynthSuite author's own (`DreamWeaveAbilityGuide*Tests.cs`).

use super::{
    add_cap, all, capped, custom, find, fixed, key, mult, mult_max, pair, Ability, Affinity, Class,
    CLASSES, PASSIVES, SOURCE,
};

const T200: Affinity = Affinity::new(200.0, false);
const S400: Affinity = Affinity::new(400.0, true);

fn near(got: f64, want: f64, tol: f64, what: &str) {
    assert!((got - want).abs() <= tol, "{what}: {got} is not {want}");
}

fn get(name: &str) -> &'static Ability {
    all().iter().find(|a| a.name == name).expect(name)
}

fn val(name: &str, row: usize, rank: u32, a: Affinity) -> f64 {
    get(name).rows[row].at(rank, a)
}

#[test]
fn the_shared_multiplier_is_009_trained_or_014_specialized_per_100_skill() {
    near(Affinity::NONE.m(), 1.0, 1e-9, "no skill");
    near(Affinity::new(0.0, true).m(), 1.0, 1e-9, "skill 0");
    near(T200.m(), 1.18, 1e-9, "200 Trained");
    near(S400.m(), 1.56, 1e-9, "400 Specialized");
    near(
        Affinity::of(250, true, false).m(),
        1.225,
        1e-9,
        "a Trained reading",
    );
    near(
        Affinity::of(250, false, true).m(),
        1.35,
        1e-9,
        "a Specialized reading",
    );
    near(
        Affinity::of(250, false, false).m(),
        1.0,
        1e-9,
        "untrained is x1",
    );
    near(
        Affinity::of(-5, true, false).m(),
        1.0,
        1e-9,
        "a negative reading is none",
    );
}

#[test]
fn the_row_shapes_work_out_their_numbers() {
    let f = fixed("a", "%", &[3.0, 6.0, 9.0]);
    near(f.at(2, S400), 6.0, 1e-9, "fixed ignores the skill");
    near(
        f.at(5, T200),
        9.0,
        1e-9,
        "a rank past the list takes the last",
    );
    near(
        f.at(0, T200),
        3.0,
        1e-9,
        "a rank before the first takes the first",
    );
    assert!(!f.scales);
    let m = mult("b", "%", &[3.0, 6.0, 9.0]);
    near(m.at(3, T200), 10.62, 1e-9, "9 x 1.18");
    near(m.at(3, S400), 14.04, 1e-9, "9 x 1.56");
    near(m.base(3), 9.0, 1e-9, "the base");
    let c = add_cap("c", "%", 20.0, &[10.0, 20.0, 30.0]);
    near(c.at(3, T200), 35.4, 1e-9, "30 x 1.18");
    near(
        c.at(3, Affinity::new(1000.0, true)),
        50.0,
        1e-9,
        "its add is capped at 20",
    );
    near(
        c.at(1, Affinity::new(1000.0, true)),
        24.0,
        1e-9,
        "a small chance is not capped",
    );
    let r = mult_max("d", "%", 1.25, &[10.0, 20.0, 30.0]);
    near(r.at(3, T200), 35.4, 1e-9, "below the cap");
    near(r.at(3, S400), 37.5, 1e-9, "held to x1.25");
    let t = capped("e", "%", 30.0, &[6.0, 12.0, 18.0]);
    near(t.at(3, S400), 28.08, 1e-9, "below the total cap");
    near(
        t.at(3, Affinity::new(1000.0, true)),
        30.0,
        1e-9,
        "held to the total",
    );
    let k = custom("f", "s", true, |r, a| f64::from(r) * a.m()).with_skill("Loyalty");
    near(k.at(2, T200), 2.36, 1e-9, "a formula");
    assert_eq!(k.skill, Some("Loyalty"));
}

#[test]
fn a_cell_reads_its_value_and_unit() {
    let row = mult("ward", "%", &[3.0, 6.0, 9.0]);
    assert_eq!(pair(&row, 9.0, 10.62), "9% to 10.62%");
    assert_eq!(row.text(3.0), "3%");
    assert_eq!(fixed("t", "s", &[12.0]).text(12.0), "12 s");
    assert_eq!(fixed("t", "", &[100.0]).text(100.0), "100");
    assert_eq!(fixed("t", "x", &[1.5]).text(1.5), "1.5x");
    assert_eq!(fixed("t", "%", &[0.0]).text(14.044), "14.04%");
}

#[test]
fn every_class_ability_is_here_once_by_class_and_tier() {
    let want = [
        (Class::Archer, 8),
        (Class::Rogue, 8),
        (Class::Vanguard, 8),
        (Class::Berserker, 9),
        (Class::Archmage, 9),
        (Class::VoidSummon, 9),
        (Class::BloodMage, 9),
        (Class::Spellsword, 11),
    ];
    assert_eq!(all().len(), 71, "the server's 71 class abilities");
    for (c, n) in want {
        assert_eq!(
            all().iter().filter(|a| a.class == c).count(),
            n,
            "{}",
            c.name()
        );
    }
    for c in CLASSES {
        for tier in 1..=3 {
            assert!(
                all().iter().any(|a| a.class == c && a.tier == tier),
                "{} tier {tier}",
                c.name()
            );
        }
    }
    let names: std::collections::HashSet<&str> = all().iter().map(|a| a.name).collect();
    assert_eq!(names.len(), 71, "no name twice");
    // By class, then tier, then name.
    assert!(all()
        .windows(2)
        .all(|w| (w[0].class, w[0].tier, w[0].name) <= (w[1].class, w[1].tier, w[1].name)));
}

#[test]
fn every_ability_is_well_formed() {
    let skill_names = [
        "Alchemy",
        "Armor Tinkering",
        "Arcane Lore",
        "Assess Creature",
        "Assess Person",
        "Cooking",
        "Creature Enchantment",
        "Deception",
        "Fletching",
        "Healing",
        "Item Enchantment",
        "Item Tinkering",
        "Jump",
        "Leadership",
        "Life Magic",
        "Lockpick",
        "Loyalty",
        "Magic Defense",
        "Magic Item Tinkering",
        "Mana Conversion",
        "Missile Weapons",
        "Recklessness",
        "Run",
        "Salvaging",
        "Shield",
        "Sneak Attack",
        "Void Magic",
        "War Magic",
        "Weapon Tinkering",
    ];
    for a in all() {
        let who = a.name;
        assert!((1..=5).contains(&a.max_rank), "{who}: ranks");
        assert!((1..=3).contains(&a.tier), "{who}: tier");
        assert!(
            a.cost.len() == 1 || a.cost.len() == a.max_rank as usize,
            "{who}: costs"
        );
        assert!(
            a.cost.iter().all(|c| (1..=3).contains(c)),
            "{who}: cost range"
        );
        assert!(
            (20..=300).contains(&a.summary.len()),
            "{who}: summary length"
        );
        assert!(!a.rows.is_empty(), "{who}: rows");
        assert!(
            a.notes.iter().all(|n| (5..=260).contains(&n.len())),
            "{who}: notes"
        );
        let texts = std::iter::once(a.summary).chain(a.notes.iter().copied());
        assert!(
            texts.clone().all(|t| !t.contains('\u{2014}')),
            "{who}: no em dash"
        );
        match a.skill {
            Some(s) => assert!(
                a.rows
                    .iter()
                    .any(|r| r.scales && r.skill.is_none_or(|k| k == s)),
                "{who}: names {s} and a row it scales"
            ),
            None => assert!(
                a.rows.iter().all(|r| !r.scales || r.skill.is_some()),
                "{who}: scales nothing of its own"
            ),
        }
        for s in a.skills() {
            assert!(skill_names.contains(&s), "{who}: {s} is a character skill");
        }
    }
}

#[test]
fn no_number_is_negative_broken_or_made_worse_by_a_skill() {
    for a in all() {
        for row in &a.rows {
            for rank in 1..=a.max_rank {
                let where_ = format!("{} / {} / rank {rank}", a.name, row.label);
                let none = row.base(rank);
                assert!(none.is_finite() && none >= 0.0, "{where_}: {none}");
                for aff in [
                    T200,
                    S400,
                    Affinity::new(1000.0, true),
                    Affinity::new(50.0, false),
                ] {
                    let v = row.at(rank, aff);
                    assert!(v.is_finite() && v >= 0.0, "{where_} at {}", aff.skill);
                    if row.label.to_lowercase().contains("to fill") {
                        assert!(v <= none + 1e-9, "{where_}: the skill saves");
                    } else {
                        assert!(v >= none - 1e-9, "{where_}: {v} vs {none}");
                    }
                    if !row.scales {
                        near(v, none, 1e-9, &where_);
                    }
                }
                let l = row.label.to_lowercase();
                let falls = [
                    "cooldown",
                    "self",
                    "lose",
                    "cost",
                    "slower",
                    "keep",
                    "damage basis",
                ]
                .iter()
                .any(|w| l.contains(w));
                if rank > 1 && !falls {
                    assert!(
                        row.base(rank) >= row.base(rank - 1) - 1e-9,
                        "{where_}: weaker"
                    );
                }
            }
        }
    }
}

#[test]
fn the_author_s_numbers_by_rank_and_skill() {
    let goldens: &[(&str, usize, u32, f64, f64, f64)] = &[
        ("Hunter's Mark", 0, 5, 10.0, 11.8, 15.6),
        ("Hunter's Mark", 0, 1, 2.0, 2.36, 3.12),
        ("Hunter's Mark", 0, 3, 6.0, 7.08, 9.36),
        ("Hunter's Mark", 1, 1, 10.0, 10.0, 10.0),
        ("Multishot", 0, 3, 3.0, 3.0, 3.0),
        ("Multishot", 1, 1, 60.0, 70.8, 93.6),
        ("Multishot", 2, 1, 20.0, 23.6, 31.2),
        ("Deadeye", 0, 3, 28.5, 33.6, 44.5),
        ("Deadeye", 0, 1, 9.5, 11.2, 14.8),
        ("Deadeye", 0, 2, 19.0, 22.4, 29.6),
        ("Fast Aim", 0, 3, 30.0, 35.4, 46.8),
        ("Fast Aim", 1, 3, 0.9, 0.954, 1.068),
        ("Fast Aim", 1, 1, 0.7, 0.718, 0.756),
        ("Pinning Shot", 0, 3, 30.0, 35.4, 46.8),
        ("Pinning Shot", 0, 1, 10.0, 11.8, 15.6),
        ("Pinning Shot", 1, 2, 5.0, 5.0, 5.0),
        ("Pinning Shot", 2, 2, 8.0, 8.0, 8.0),
        ("Pinning Shot", 3, 2, 20.0, 20.0, 20.0),
        ("Pinning Shot", 4, 2, 10.0, 10.0, 10.0),
        ("Long Draw", 0, 3, 30.0, 35.4, 46.8),
        ("Long Draw", 0, 1, 10.0, 11.8, 15.6),
        ("Long Draw", 0, 2, 20.0, 23.6, 31.2),
        ("Long Draw", 1, 3, 15.0, 17.7, 23.4),
        ("Long Draw", 2, 3, 15.0, 15.0, 15.0),
        ("Long Draw", 3, 3, 50.0, 50.0, 50.0),
        ("Double Volley", 0, 3, 30.0, 35.4, 46.8),
        ("Double Volley", 0, 1, 10.0, 11.8, 15.6),
        ("Poison Weapon", 0, 3, 36.0, 42.5, 56.2),
        ("Poison Weapon", 0, 1, 12.0, 14.2, 18.7),
        ("Poison Weapon", 0, 2, 24.0, 28.3, 37.4),
        ("Opportunist", 0, 5, 10.0, 11.8, 15.6),
        ("Opportunist", 0, 1, 2.0, 2.36, 3.12),
        ("Opportunist", 0, 4, 8.0, 9.44, 12.48),
        ("Parry", 0, 3, 24.0, 28.3, 37.4),
        ("Parry", 0, 1, 8.0, 9.4, 12.5),
        ("Parry", 1, 3, 50.0, 50.0, 50.0),
        ("Riposte", 0, 1, 40.0, 40.0, 40.0),
        ("Riposte", 0, 2, 70.0, 70.0, 70.0),
        ("Riposte", 0, 3, 100.0, 100.0, 100.0),
        ("Acid Proc", 3, 3, 75.0, 88.5, 95.0),
        ("Acid Proc", 3, 1, 25.0, 29.5, 39.0),
        ("Acid Proc", 3, 2, 50.0, 59.0, 70.0),
        ("Acid Proc", 0, 1, 30.0, 30.0, 30.0),
        ("Acid Proc", 0, 3, 30.0, 30.0, 30.0),
        ("Acid Proc", 1, 3, 3.0, 3.0, 3.0),
        ("Attack Speed", 0, 3, 18.0, 21.2, 28.1),
        ("Attack Speed", 0, 1, 6.0, 7.1, 9.4),
        ("Attack Speed", 0, 2, 12.0, 14.2, 18.7),
        ("Killer Instinct", 0, 1, 4.0, 4.72, 6.24),
        ("Killer Instinct", 0, 2, 7.0, 8.26, 10.92),
        ("Killer Instinct", 0, 3, 10.0, 11.8, 15.6),
        ("Killer Instinct", 1, 1, 12.0, 14.16, 18.72),
        ("Killer Instinct", 1, 2, 21.0, 24.78, 32.76),
        ("Killer Instinct", 1, 3, 30.0, 35.4, 46.8),
        ("Killer Instinct", 2, 3, 2.0, 2.0, 2.0),
        ("Killer Instinct", 3, 1, 3.0, 3.0, 3.0),
        ("Killer Instinct", 4, 1, 8.0, 8.0, 8.0),
        ("Pocket Sand", 0, 3, 45.0, 53.1, 65.0),
        ("Pocket Sand", 0, 1, 15.0, 17.7, 23.4),
        ("Pocket Sand", 0, 2, 30.0, 35.4, 46.8),
        ("Pocket Sand", 1, 2, 40.0, 40.0, 40.0),
        ("Pocket Sand", 2, 2, 20.0, 20.0, 20.0),
        ("Hemomancy", 0, 5, 10.0, 11.8, 15.6),
        ("Sanguine Reserve", 0, 1, 7.0, 8.26, 10.92),
        ("Sanguine Reserve", 0, 3, 7.0, 8.26, 10.92),
        ("Sanguine Reserve", 2, 3, 35.0, 41.3, 54.6),
        ("Sanguine Reserve", 2, 1, 21.0, 24.8, 32.8),
        ("Sanguine Reserve", 2, 2, 28.0, 33.04, 43.68),
        ("Transfusion", 0, 3, 100.0, 118.0, 156.0),
        ("Transfusion", 0, 1, 40.0, 47.2, 62.4),
        ("Transfusion", 0, 2, 70.0, 82.6, 109.2),
        ("Weakened Blood", 2, 3, 30.0, 35.4, 46.8),
        ("Weakened Blood", 2, 1, 10.0, 11.8, 15.6),
        ("Weakened Blood", 2, 2, 20.0, 23.6, 31.2),
        ("Malediction", 0, 1, 10.0, 11.8, 15.6),
        ("Malediction", 0, 2, 20.0, 23.6, 31.2),
        ("Malediction", 0, 3, 30.0, 35.4, 46.8),
        ("Blood Price", 1, 3, 30.0, 35.4, 46.8),
        ("Blood Price", 1, 1, 10.0, 11.8, 15.6),
        ("Blood Price", 1, 2, 20.0, 23.6, 31.2),
        ("Sanguine Ward", 1, 3, 120.0, 141.6, 187.2),
        ("Sanguine Ward", 1, 1, 60.0, 70.8, 93.6),
        ("Sanguine Ward", 2, 3, 42.0, 49.6, 65.5),
        ("Spellweave", 0, 5, 15.0, 17.7, 23.4),
        ("Spellweave", 0, 1, 3.0, 3.54, 4.68),
        ("Spellweave", 0, 3, 9.0, 10.62, 14.04),
        ("Runic Ward", 0, 3, 9.0, 10.62, 14.04),
        ("Runic Ward", 0, 1, 3.0, 3.54, 4.68),
        ("Runic Ward", 0, 2, 6.0, 7.08, 9.36),
        ("Sundermark", 0, 3, 19.0, 22.4, 29.6),
        ("Sundermark", 0, 1, 7.0, 8.3, 10.9),
        ("Sundermark", 0, 2, 13.0, 15.3, 20.3),
        ("Volatile Elements", 0, 3, 24.0, 28.3, 37.4),
        ("Volatile Elements", 0, 1, 8.0, 9.4, 12.5),
        ("Volatile Elements", 0, 2, 16.0, 18.9, 25.0),
        ("Cascade", 0, 3, 15.0, 17.7, 23.4),
        ("Cascade", 0, 1, 5.0, 5.9, 7.8),
        ("Cascade", 0, 2, 10.0, 11.8, 15.6),
        ("Dispelling Dance", 0, 3, 22.0, 26.0, 34.3),
        ("Dispelling Dance", 0, 1, 10.0, 11.8, 15.6),
        ("Dispelling Dance", 0, 2, 16.0, 18.9, 25.0),
        // The server of 2026-11-28 and the patches since.
        ("Pinning Shot", 5, 1, 30.0, 35.4, 46.8),
        ("Pinning Shot", 5, 3, 30.0, 35.4, 46.8),
        ("Hunter's Echo", 0, 1, 6.0, 7.08, 8.0),
        ("Hunter's Echo", 1, 1, 1.0, 1.0, 1.0),
        ("Thorns", 4, 1, 10.0, 10.0, 10.0),
        ("Thorns", 5, 2, 2.0, 2.0, 2.0),
        ("Thorns", 6, 3, 100.0, 100.0, 100.0),
        ("Shield Block", 0, 1, 8.0, 9.44, 12.48),
        ("Shield Block", 0, 2, 16.0, 18.88, 24.96),
        ("Shield Block", 0, 3, 24.0, 28.32, 37.44),
        ("Taunt", 0, 3, 65.0, 65.0, 65.0),
        ("Taunt", 1, 2, 11.0, 11.0, 11.0),
        ("Taunt", 2, 1, 15.0, 15.0, 15.0),
        ("Taunt", 3, 3, 50.0, 50.0, 50.0),
        ("Cloaked in Power", 0, 3, 10.0, 11.8, 15.6),
        ("Cloaked in Power", 1, 1, 0.5, 0.5, 0.5),
        ("Cloaked in Power", 1, 2, 1.0, 1.0, 1.0),
        ("Cloaked in Power", 1, 3, 1.5, 1.5, 1.5),
        ("Battle Hardened", 0, 1, 2.5, 2.5, 2.5),
        ("Battle Hardened", 0, 3, 7.5, 7.5, 7.5),
        ("Battle Hardened", 1, 2, 15.0, 15.0, 15.0),
        ("Battle Hardened", 2, 3, 45.0, 45.0, 45.0),
        ("Battle Hardened", 3, 1, 25.0, 25.0, 25.0),
        ("Battle Hardened", 3, 3, 50.0, 50.0, 50.0),
        ("Battle Hardened", 4, 2, 50.0, 50.0, 50.0),
        ("Berserk Rage", 2, 1, 135.0, 135.0, 135.0),
        ("Berserk Rage", 2, 2, 90.0, 90.0, 90.0),
        ("Berserk Rage", 2, 3, 45.0, 45.0, 45.0),
        ("Mana Barrier", 0, 1, 8.0, 9.44, 12.48),
        ("Mana Barrier", 0, 2, 16.0, 18.88, 24.96),
        ("Mana Barrier", 0, 3, 24.0, 28.32, 37.44),
        ("Mana Barrier", 3, 1, 100.0, 100.0, 100.0),
        ("Echo Cast", 0, 1, 12.0, 14.16, 18.72),
        ("Echo Cast", 0, 2, 24.0, 28.32, 37.44),
        ("Echo Cast", 0, 3, 36.0, 42.48, 56.16),
        ("Echo Cast", 1, 3, 9.0, 9.0, 9.0),
        ("Echo Cast", 2, 3, 2.0, 2.0, 2.0),
        ("Echo Cast", 3, 3, 3.0, 3.0, 3.0),
        ("Echo Cast", 4, 1, 3.0, 3.0, 3.0),
        ("Elemental Rend", 0, 1, 10.0, 11.8, 15.6),
        ("Elemental Rend", 0, 2, 18.0, 21.24, 28.08),
        ("Elemental Rend", 0, 3, 26.0, 30.68, 40.56),
        ("Soul Jump", 0, 1, 20.0, 23.6, 31.2),
        ("Soul Jump", 0, 2, 40.0, 47.2, 62.4),
        ("Soul Jump", 0, 3, 60.0, 70.8, 93.6),
        ("Soul Jump", 1, 1, 360.0, 360.0, 360.0),
        ("Soul Jump", 1, 3, 120.0, 120.0, 120.0),
        ("Soul Jump", 2, 2, 5.0, 5.0, 5.0),
    ];
    for &(name, row, rank, none, t200, s400) in goldens {
        let tag = format!("{name} row {row} rank {rank}");
        near(val(name, row, rank, Affinity::NONE), none, 0.06, &tag);
        near(
            val(name, row, rank, T200),
            t200,
            0.06,
            &format!("{tag} 200 Trained"),
        );
        near(
            val(name, row, rank, S400),
            s400,
            0.06,
            &format!("{tag} 400 Specialized"),
        );
    }
    let huge = Affinity::new(1000.0, true);
    near(
        val("Multishot", 1, 3, Affinity::new(800.0, false)),
        100.0,
        0.06,
        "the ceiling bites",
    );
    near(
        val("Multishot", 2, 3, Affinity::new(800.0, false)),
        100.0 / 3.0,
        0.06,
        "a third of it",
    );
    near(
        val("Fast Aim", 0, 3, Affinity::new(5000.0, true)),
        100.0,
        0.06,
        "the lift clamps",
    );
    near(
        val("Fast Aim", 1, 3, Affinity::new(5000.0, true)),
        1.6,
        0.001,
        "the top end",
    );
    near(val("Double Volley", 0, 3, huge), 72.0, 0.06, "no +20 cap");
    near(
        val("Acid Proc", 3, 3, Affinity::new(400.0, false)),
        95.0,
        0.06,
        "capped to 20",
    );
    near(
        val("Pocket Sand", 0, 3, Affinity::new(800.0, true)),
        65.0,
        0.06,
        "stays at 65",
    );
    near(
        val("Thorns", 1, 3, Affinity::new(100.0, true)),
        100.0 / 36.0,
        1e-9,
        "divisor 36",
    );
    near(
        val("Thorns", 1, 3, Affinity::new(100.0, false)),
        2.0,
        1e-9,
        "divisor 50",
    );
    near(
        val("Shield Block", 0, 3, Affinity::new(1200.0, false)),
        44.0,
        1e-9,
        "+20 cap",
    );
    near(
        val("Shield Block", 0, 3, Affinity::new(900.0, false)),
        43.44,
        1e-9,
        "below it",
    );
    near(
        val("Cloaked in Power", 0, 1, Affinity::new(2500.0, true)),
        30.0,
        1e-9,
        "10 + 20",
    );
    near(val("Reflect", 0, 3, huge), 38.0, 1e-9, "chance capped");
    near(
        val("Reflect", 1, 3, huge),
        0.45 * 2.4,
        1e-9,
        "the window is uncapped",
    );
    near(
        val("Bloodlust", 0, 3, Affinity::new(200.0, true)),
        9.0 * 1.24,
        1e-9,
        "0.12 Specialized",
    );
    near(
        val("Bloodlust", 0, 3, Affinity::new(200.0, false)),
        9.0 * 1.24,
        1e-9,
        "0.12 Trained",
    );
    near(
        val("Break Armor", 1, 1, Affinity::new(1500.0, false)),
        35.0,
        1e-9,
        "+20 cap",
    );
    near(
        val("Heavy Blows", 1, 3, T200),
        ((0.5 + 1.0 + 0.75 * 1.18) / 1.5 - 1.0) * 100.0,
        1e-9,
        "the stretch at 200 Trained",
    );
    near(val("Pinning Shot", 5, 3, huge), 50.0, 1e-9, "30 + 20");
    near(val("Hunter's Echo", 0, 1, huge), 8.0, 1e-9, "6 + 2");
    near(val("Elemental Rend", 0, 3, huge), 46.0, 1e-9, "26 + 20");
    near(val("Mana Barrier", 0, 3, huge), 40.0, 1e-9, "held to 40");
    near(val("Echo Cast", 0, 3, huge), 36.0 * 2.4, 1e-9, "no cap");
    near(val("Soul Jump", 0, 3, huge), 100.0, 1e-9, "all of it");
}

#[test]
fn the_entries_follow_the_server_of_2026_11_28_and_the_patches_since() {
    let shape = |name: &str| {
        let a = get(name);
        (a.class, a.tier, a.max_rank, a.total_cost(), a.skill)
    };
    assert_eq!(
        shape("Hunter's Echo"),
        (Class::Archer, 3, 1, 3, Some("Assess Creature"))
    );
    assert_eq!(get("Hunter's Echo").cost_text(), "3 points");
    assert_eq!(
        shape("Elemental Rend"),
        (Class::Archmage, 3, 3, 3, Some("Arcane Lore"))
    );
    assert_eq!(
        shape("Cloaked in Power"),
        (Class::Vanguard, 2, 3, 3, Some("Armor Tinkering"))
    );
    assert_eq!(shape("Battle Hardened"), (Class::Vanguard, 3, 3, 3, None));
    assert_eq!(get("Battle Hardened").cost_text(), "1 point each");
    assert_eq!((get("Acid Proc").tier, get("Killer Instinct").tier), (3, 2));
    assert_eq!(get("Taunt").skill, None);
    assert!(SOURCE.contains("2026-11-28") && !SOURCE.contains("2026-11-02"));
    // What only the patch notes say names its patch.
    let noted = |name: &str, word: &str| get(name).notes.iter().any(|n| n.contains(word));
    assert!(noted("Parry", "triggers Thorns") && noted("Thorns", "parried hits"));
    assert!(noted("Transfusion", "2026-12-24"));
    assert!(noted("Mana Barrier", "2026-11-08") && noted("Mana Barrier", "may tune"));
    assert!(noted("Echo Cast", "2026-11-08") && noted("Echo Cast", "may tune"));
    assert!(!noted("Parry", "does not trigger Thorns"));
    assert!(!noted("Taunt", "Only an Aetheria surge"));
    assert!(!noted("Soul Jump", "not a bigger restore"));
}

#[test]
fn runic_ward_grows_with_the_skill_and_its_cap_never_does() {
    let w = get("Runic Ward");
    assert_eq!((w.class, w.tier, w.max_rank), (Class::Spellsword, 2, 3));
    assert_eq!(w.skill, Some("Item Tinkering"));
    let gain = w.rows.iter().find(|r| r.scales).expect("a scaled row");
    let cap = w
        .rows
        .iter()
        .find(|r| r.label.contains("cap"))
        .expect("the cap");
    for rank in 1..=3 {
        near(gain.base(rank), 3.0 * f64::from(rank), 1e-9, "3/6/9%");
        near(
            cap.at(rank, S400),
            10.0 * f64::from(rank),
            1e-9,
            "10/20/30%",
        );
    }
    near(gain.at(3, T200), 10.62, 0.005, "9 x 1.18");
    assert!(!cap.scales);
}

#[test]
fn the_passives_and_costs_read() {
    assert!(PASSIVES[0].contains("Item Enchantment, Dirty Fighting, Jump, Item Tinkering"));
    assert!(PASSIVES[1].contains("+10, then +25, then +50"));
    assert!(PASSIVES[2].contains("+3, then +6, then +10"));
    assert!(!PASSIVES[1].contains("Enhanced Health 2"));
    assert!(!PASSIVES[2].contains("Crit Resist Rating 2"));
    assert!(PASSIVES[2].contains("30/60/100% of your total Crit Resist Rating"));
    assert!(PASSIVES[2].contains("Thorns damage by 0.5/1/1.5%"));
    assert_eq!(get("Hunter's Mark").cost_text(), "1 point each");
    assert_eq!(get("Acid Proc").cost_text(), "2 points each");
    assert_eq!(get("Summon 2x").cost_text(), "3 points");
    assert_eq!(get("Soul Jump").total_cost(), 6);
    assert_eq!(get("Empowered Summons").skills(), ["Leadership", "Loyalty"]);
}

#[test]
fn a_server_ability_finds_its_guide_entry_by_name() {
    assert_eq!(key("Magic  Item-Tinkering"), "magicitemtinkering");
    let i = find("Multi-Shot", "multishot").expect("Multishot");
    assert_eq!(all()[i].name, "Multishot");
    assert_eq!(
        find("Hunter's Mark", "huntersmark").map(|i| all()[i].name),
        Some("Hunter's Mark")
    );
    assert_eq!(find("Enhanced Strength", "enhstrength"), None);
    // The server's names for the two Elemental abilities cross: the display name wins.
    let named = |d: &str, c: &str| find(d, c).map(|i| all()[i].name);
    assert_eq!(
        named("Elemental Proficiency", "elementalrend"),
        Some("Elemental Proficiency")
    );
    assert_eq!(
        named("Elemental Rend", "elementalrendvuln"),
        Some("Elemental Rend")
    );
    assert_eq!(named("", "elementalrend"), Some("Elemental Rend"));
    assert_eq!(
        named("Hunter's Echo", "hunters_echo"),
        Some("Hunter's Echo")
    );
}
