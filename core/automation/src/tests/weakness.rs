//! The weakness tables: the file read back equal, the shipped tables against numbers worked by
//! hand, the order the tables are asked in, learned rows, the choice of type, weapon, bomb and
//! vulnerability, and Auto-Combat fighting by them.

use pyreal_plugin_api::combat::DamageType;

use crate::combat::{
    Arm, CombatSettings, Debuff, Monster, MonsterRule, MonsterRules, Weaknesses, Weapon,
    WeaponChoice,
};
use crate::sample_combat::{monster, weapon, Fight, AXE, BOW, SWORD};
use crate::weakness::choose::{self, best_type, best_weapon, fixed_order, weapon_worth};
use crate::weakness::{
    shipped, weak_to, words, Learned, LearnedRow, Origin, Row, Shares, Table, Tally, Weakness,
};
use crate::Command;
use pyreal_plugin_api::BotFeature;

use DamageType::{Acid, Cold, Fire, Lightning, Nether, Pierce, Slash};

/// A row from blow shares (the spell's the same unless given).
fn row(wcid: Option<u32>, name: &str, species: Option<u32>, hit: [f32; 8]) -> Row {
    Row {
        wcid,
        name: name.into(),
        species,
        shares: Shares::known(hit, hit),
    }
}

fn table(world: &str, rows: Vec<Row>) -> Table {
    Table::new(world, "eor", "2026-12-01", "made by hand for a test", rows)
}

/// The share of `t` in a row, rounded to the table's three decimals.
fn at(s: &Shares, t: DamageType) -> f32 {
    s.hit(t).expect("known")
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.0005
}

fn mon(id: u32, name: &str, wcid: Option<u32>, species: Option<u32>) -> Monster {
    Monster {
        wcid,
        species,
        ..monster(id, name, 5.0)
    }
}

#[test]
fn a_table_written_reads_back_equal_and_each_shipped_table_too() {
    let mut r = row(
        Some(7),
        "Drudge Skulker",
        Some(3),
        [0.801, 0.693, 0.605, 1.353, 1.353, 0.693, 1.379, 0.924],
    );
    r.shares.spell = [0.86, 0.75, 0.66, 1.42, 1.42, 0.75, 1.42, 1.0].map(Some);
    let mut odd = row(None, "A Name\twith a tab", None, [1.0; 8]);
    odd.shares.hit[7] = None;
    let t = table("Test World", vec![r, odd]);
    let back = Table::read(&t.write()).expect("reads");
    assert_eq!(back.rows[0], t.rows[0]);
    assert_eq!(back.rows[1].name, "A Name with a tab");
    assert_eq!(back.rows[1].shares.hit[7], None);
    assert_eq!(back.write(), Table::read(&back.write()).unwrap().write());
    for era in ["launch", "infiltration", "eor"] {
        let s = shipped(era).expect("shipped");
        assert!(s.rows.len() > 200, "{era}: {} rows", s.rows.len());
        assert_eq!(s.era, era);
        assert_eq!(s.world, "Stock creatures");
        assert_eq!(s.made, "2026-12-20");
        assert!(s.source.contains("always wears"), "{}", s.source);
        assert!(
            s.source.contains("database") || s.source.contains("world base"),
            "{}",
            s.source
        );
        let again = Table::read(&s.write()).expect("reads");
        assert_eq!(&again, s, "{era} read back equal");
    }
    assert!(shipped("1998").is_none());
}

#[test]
fn the_shipped_tables_hold_each_eras_creatures_with_the_numbers_worked_by_hand() {
    // Drudge Skulker (wcid 7): base armour 3 on the head, 7 and 5 elsewhere; fire resistance
    // 1.42 and ArmorModVsFire 0.6, so ALs of 1.8, 4.2 and 3.0 let through 0.9737, 0.9407 and
    // 0.9569; high 0.9553, middle 0.9466, low 0.9569, mean 0.9530, times 1.42 is 1.353.
    let eor = shipped("eor").unwrap();
    let s = eor.exact(Some(7), "Drudge Skulker").expect("the skulker");
    assert!(close(at(&s, Fire), 1.353));
    // Slash: resistance 0.86, ArmorModVsSlash 0.9: 0.9311 through, 0.801.
    assert!(close(at(&s, Slash), 0.801));
    // Lightning: ArmorModVsElectric 0.36, 0.9712 through, times 1.42 is 1.379.
    assert!(close(at(&s, Lightning), 1.379));
    assert!(
        close(s.spell(Fire).unwrap(), 1.42),
        "a spell's share is the resistance alone"
    );
    // 2005's is the same; at launch its electric armour was 0.6, as for fire: 1.353.
    let s = shipped("infiltration")
        .unwrap()
        .exact(Some(7), "Drudge Skulker")
        .unwrap();
    assert!(close(at(&s, Lightning), 1.379));
    let s = shipped("launch")
        .unwrap()
        .exact(Some(7), "Drudge Skulker")
        .unwrap();
    assert!(close(at(&s, Lightning), 1.353));
    // The Ice Golem cannot be hurt by cold, and fire gets through best.
    for era in ["infiltration", "eor"] {
        let s = shipped(era).unwrap().exact(Some(196), "Ice Golem").unwrap();
        assert_eq!(at(&s, Cold), 0.0, "{era}");
        assert_eq!(weak_to(&s), vec![Fire], "{era}");
    }
    // A Cultist always wears a Dho Vest and Robe (armour level 220): blows count it, spells pass it.
    let s = shipped("eor")
        .unwrap()
        .exact(Some(11501), "Cultist")
        .unwrap();
    assert!(close(at(&s, Fire), 0.17));
    assert!(close(s.spell(Fire).unwrap(), 1.0));
    // Launch's Banderling Scout wore less armour than 2005's.
    let launch = shipped("launch")
        .unwrap()
        .exact(Some(6), "Banderling Scout")
        .unwrap();
    let later = shipped("infiltration")
        .unwrap()
        .exact(Some(6), "Banderling Scout")
        .unwrap();
    assert!(close(at(&launch, Slash), 0.529));
    assert!(close(at(&later, Slash), 0.674));
    // Nether is in every table, and only the end of retail had creatures resisting it.
    assert!(eor
        .rows
        .iter()
        .any(|r| r.shares.spell(Nether).is_some_and(|v| v < 1.0)));
}

#[test]
fn a_row_blows_cannot_tell_apart_is_read_by_what_spells_get_through() {
    // A Gotrok's armour leaves lightning only a little ahead for a blow, but it takes all of a
    // lightning spell and little of fire, cold or acid: lightning, and not the nether that
    // every row says 1.0 of.
    let s = shipped("eor")
        .unwrap()
        .exact(Some(24942), "Gotrok Lithos")
        .unwrap();
    assert_eq!(weak_to(&s), vec![Lightning]);
    // A K'nath takes all of fire, acid and lightning and less of cold: those three, tied.
    let s = shipped("eor")
        .unwrap()
        .exact(Some(2570), "K'nath S'tath")
        .unwrap();
    assert_eq!(weak_to(&s), vec![Fire, Acid, Lightning]);
}

#[test]
fn a_bad_table_says_where_it_stopped_and_a_newer_format_is_refused() {
    let head = "format = 1\nworld = W\nera = eor\nmade = 2026-12-01\nsource = s\n---\n";
    assert!(Table::read(head).unwrap().rows.is_empty());
    let e = Table::read("format = 2\n---\n").unwrap_err();
    assert!(e.contains("newer"), "{e}");
    assert!(Table::read("world = W\n---\n")
        .unwrap_err()
        .contains("format"));
    assert!(Table::read("format = 1\nworld = W\n")
        .unwrap_err()
        .contains("---"));
    let short = format!("{head}7\tDrudge\t3\t1\t1\n");
    assert!(Table::read(&short).unwrap_err().starts_with("line 7:"));
    let cells = vec!["1"; 16].join("\t");
    let big = format!("{head}7\tDrudge\t3\t{}\n", cells.replacen('1', "1001", 1));
    assert!(Table::read(&big).unwrap_err().contains("from 0 to 1000"));
    let nan = format!("{head}7\tDrudge\t3\t{}\n", cells.replacen('1', "NaN", 1));
    assert!(Table::read(&nan).is_err());
    let noname = format!("{head}7\t \t3\t{cells}\n");
    assert!(Table::read(&noname).unwrap_err().contains("no name"));
    let ok = format!("{head}-\tWorld's Own\t-\t{cells}\n");
    let t = Table::read(&ok).unwrap();
    assert_eq!(t.rows[0].wcid, None);
    assert!(t.exact(Some(99), "world's own").is_some());
}

#[test]
fn a_creature_is_found_by_its_id_with_its_name_else_its_name_else_its_species() {
    let t = table(
        "W",
        vec![
            row(Some(7), "Drudge Skulker", Some(3), [1.0; 8]),
            row(Some(8), "Drudge Sneaker", Some(3), [0.5; 8]),
            row(Some(9), "Drudge Sneaker", Some(3), [0.7; 8]),
        ],
    );
    assert!(close(
        at(&t.exact(Some(7), "drudge skulker").unwrap(), Fire),
        1.0
    ));
    // A world that numbers its creatures otherwise: wcid 7 is not this creature, so its name decides.
    assert!(
        close(at(&t.exact(Some(7), "Drudge Sneaker").unwrap(), Fire), 0.6),
        "the mean of its name's rows"
    );
    assert!(close(
        at(&t.exact(Some(9), "Drudge Sneaker").unwrap(), Fire),
        0.7
    ));
    assert!(t.exact(Some(7), "Drudge Slinker").is_none());
    assert!(close(
        at(&t.species(3).unwrap(), Fire),
        (1.0 + 0.5 + 0.7) / 3.0
    ));
    let w = Weakness {
        pyreal: Some(Box::leak(Box::new(t))),
        ..Weakness::default()
    };
    assert_eq!(
        w.row(Some(500), "Drudge Slinker", Some(3)).map(|r| r.1),
        Some(Origin::Species)
    );
    assert!(w.row(Some(500), "Drudge Slinker", None).is_none());
    assert!(w.row(None, "Mattekar", Some(4)).is_none());
}

#[test]
fn the_worlds_table_outranks_pyreals_and_learned_rows_fill_only_what_neither_has() {
    let pyreal: &'static Table = Box::leak(Box::new(table(
        "Stock creatures",
        vec![
            row(Some(7), "Drudge Skulker", Some(3), [1.0; 8]),
            row(Some(10), "Mattekar", Some(4), [0.8; 8]),
        ],
    )));
    let mut learned = Learned::new("W");
    for name in ["Drudge Skulker", "Ethangar's Pet", "Other"] {
        for _ in 0..5 {
            learned.note(None, name, Fire, 20);
        }
    }
    let mut w = Weakness {
        world: Some(table(
            "W",
            vec![row(Some(7), "Drudge Skulker", Some(3), [0.3; 8])],
        )),
        pyreal: Some(pyreal),
        learned,
    };
    let (s, o) = w.row(Some(7), "Drudge Skulker", Some(3)).unwrap();
    assert_eq!(o, Origin::World);
    assert!(close(at(&s, Fire), 0.3));
    assert_eq!(w.row(Some(10), "Mattekar", None).unwrap().1, Origin::Pyreal);
    // A custom creature no table has: what the blows taught.
    let (s, o) = w.row(Some(90_001), "Ethangar's Pet", Some(3)).unwrap();
    assert_eq!(o, Origin::Learned);
    assert!(close(at(&s, Fire), 1.0));
    assert_eq!(s.hit(Cold), None);
    // The world's table gone, Pyreal's row wins over what was learned of the skulker.
    w.world = None;
    assert_eq!(
        w.row(Some(7), "Drudge Skulker", None).unwrap().1,
        Origin::Pyreal
    );
    // A learned row outranks a species mean.
    assert_eq!(
        w.row(None, "Ethangar's Pet", Some(4)).unwrap().1,
        Origin::Learned
    );
    assert_eq!(w.row(None, "Nobody", Some(4)).unwrap().1, Origin::Species);
    let m = mon(1, "Ethangar's Pet", None, None);
    assert!(w.share(&m, Fire).is_some());
    assert_eq!(w.spell_share(&m, Cold), None);
}

#[test]
fn learned_rows_come_from_blows_need_five_of_a_type_and_read_back_equal() {
    let mut l = Learned::new("Local");
    // Fire does 40 a blow to the wisp and 20 a blow elsewhere; acid 10 to both.
    for _ in 0..4 {
        l.note(Some(3001), "Wisp", Fire, 40);
    }
    assert!(
        l.shares(Some(3001), "Wisp").is_none(),
        "four blows are not enough"
    );
    l.note(Some(3001), "Wisp", Fire, 40);
    for _ in 0..5 {
        l.note(Some(3001), "Wisp", Acid, 10);
        l.note(Some(12), "Rat", Fire, 20);
        l.note(Some(12), "Rat", Acid, 10);
    }
    l.note(None, "Rat", Slash, 7);
    l.note(Some(12), "Rat", DamageType::Drain, 7);
    let s = l.shares(Some(3001), "Wisp").unwrap();
    // The book's fire is 300 over 10 blows, 30 a blow: the wisp's 40 is 1.333 of it.
    assert!(close(at(&s, Fire), 40.0 / 30.0));
    assert!(close(at(&s, Acid), 1.0));
    assert_eq!(s.hit(Slash), None);
    assert!(l.changed());
    let r = l.row(Some(12), "rat").unwrap();
    assert_eq!(
        r.tallies[0],
        Tally { hits: 1, total: 7 },
        "a blow by name joins the row of the id"
    );
    let back = Learned::read(&l.write()).unwrap();
    assert_eq!(back, l);
    assert!(!back.changed());
    // A seed's row joins the book with its source.
    let mut seed = [Tally::default(); 8];
    seed[3] = Tally {
        hits: 10,
        total: 500,
    };
    l.add(LearnedRow {
        wcid: Some(3001),
        name: "Wisp".into(),
        source: "seed: RynthSuite damage data".into(),
        tallies: seed,
    });
    assert_eq!(
        l.row(Some(3001), "Wisp").unwrap().source,
        "seed: RynthSuite damage data"
    );
    assert_eq!(l.row(Some(3001), "Wisp").unwrap().tallies[3].hits, 15);
    assert!(Learned::read("format = 9\n---\n")
        .unwrap_err()
        .contains("newer"));
    assert!(Learned::read("format = 1\n---\n7\tRat\tplay\t1:2\n")
        .unwrap_err()
        .contains("line 3"));
    assert!(
        Learned::read("format = 1\n---\n-\tRat\tplay\tx\t0:0\t0:0\t0:0\t0:0\t0:0\t0:0\t0:0\n")
            .unwrap_err()
            .contains("hits:damage")
    );
}

#[test]
fn an_imported_seed_is_a_layer_of_its_own_marked_as_seeded_and_never_written() {
    let mut l = Learned::new("Local");
    for _ in 0..5 {
        l.note(Some(12), "Rat", Fire, 20);
    }
    let seed = |name: &str, wcid: Option<u32>, fire: (u32, u64), acid: (u32, u64)| {
        let mut tallies = [Tally::default(); 8];
        tallies[3] = Tally {
            hits: fire.0,
            total: fire.1,
        };
        tallies[5] = Tally {
            hits: acid.0,
            total: acid.1,
        };
        LearnedRow {
            wcid,
            name: name.into(),
            source: "seed: RynthSuite damage data (UtilityBelt)".into(),
            tallies,
        }
    };
    l.saved();
    l.set_seed(vec![
        seed("Olthoi Worker", Some(3), (120, 4980), (40, 400)),
        seed("Rat", Some(12), (10, 200), (0, 0)),
        seed("Acid Wisp", None, (0, 0), (40, 1600)),
    ]);
    assert!(!l.changed(), "a seed is not the book's own");
    assert!(l.knows("olthoi worker") && l.knows("Rat") && !l.knows("Wisp"));
    // The worker's acid is 10 a blow against 25 on every creature, its fire about 1.06 times.
    assert!(l.seeded_only(Some(3), "Olthoi Worker"));
    assert!(
        !l.seeded_only(Some(12), "Rat"),
        "the rat has the character's own blows"
    );
    // The rat's fire: 5 of its own at 20 and 10 seeded at 20, against every fire blow
    // (5 x 20 + 10 x 20 + 120 x 41.5).
    let s = l.shares(Some(12), "Rat").unwrap();
    assert!(close(at(&s, Fire), 20.0 / (5280.0 / 135.0)));
    let w = Weakness {
        learned: l.clone(),
        ..Weakness::default()
    };
    let (shares, o) = w.row(Some(3), "Olthoi Worker", None).unwrap();
    assert_eq!(o, Origin::Seeded);
    assert_eq!(
        words(&shares, o),
        "Weak to fire. From the damage records you imported."
    );
    assert_eq!(w.row(Some(12), "Rat", None).unwrap().1, Origin::Learned);
    // Never written into the book's file, and replaced whole.
    let text = l.write();
    assert!(!text.contains("Olthoi Worker"), "{text}");
    assert_eq!(Learned::read(&text).unwrap().seed().len(), 0);
    l.set_seed(vec![seed("Wisp", None, (5, 50), (5, 50))]);
    assert!(!l.knows("Olthoi Worker") && l.knows("Wisp"));
    l.set_seed(Vec::new());
    assert!(l.shares(None, "Wisp").is_none());
}

#[test]
fn a_world_has_a_creature_its_tables_or_learned_rows_know() {
    let mut w = Weakness::default();
    assert_eq!(w.has_creature("Drudge Skulker"), None, "no table to ask");
    w.pyreal = shipped("eor");
    assert_eq!(w.has_creature("drudge skulker"), Some(true));
    assert_eq!(
        w.has_creature("Olthoi Queen of the Hidden Isle"),
        Some(false)
    );
    w.world = Some(table(
        "Alba",
        vec![row(None, "Ethangar's Pet", None, [1.0; 8])],
    ));
    assert_eq!(w.has_creature("Ethangar's Pet"), Some(true));
    w.learned.note(None, "Hollow Golem", Fire, 10);
    assert_eq!(
        w.has_creature("Hollow Golem"),
        Some(true),
        "one blow is enough to know it"
    );
}

#[test]
fn the_best_type_ties_go_to_the_fixed_order_and_clearly_better_needs_a_quarter_more() {
    let order = fixed_order(false);
    let shares = |v: [(DamageType, f32); 3]| {
        move |t: DamageType| v.iter().find(|(x, _)| *x == t).map(|(_, s)| *s)
    };
    let all = [Slash, Fire, Acid];
    // Acid and fire within a hundredth tie: fire comes first in the fixed order.
    let p = best_type(
        &all,
        &shares([(Slash, 0.5), (Fire, 0.9), (Acid, 0.905)]),
        &order,
    )
    .unwrap();
    assert_eq!(p.damage, Fire);
    assert!(!p.clearly);
    let p = best_type(
        &all,
        &shares([(Slash, 0.5), (Fire, 0.9), (Acid, 0.95)]),
        &order,
    )
    .unwrap();
    assert_eq!(p.damage, Acid);
    assert!(!p.clearly, "0.95 is not a quarter more than 0.9");
    let p = best_type(
        &all,
        &shares([(Slash, 0.5), (Fire, 0.71), (Acid, 0.9)]),
        &order,
    )
    .unwrap();
    assert!(p.clearly, "0.9 is over a quarter more than 0.71");
    let p = best_type(
        &all,
        &shares([(Slash, 0.5), (Fire, 0.73), (Acid, 0.9)]),
        &order,
    )
    .unwrap();
    assert!(!p.clearly);
    // Nether first for a void caster, on a tie.
    let p = best_type(&[Fire, Nether], &|_| Some(1.0), &fixed_order(true)).unwrap();
    assert_eq!(p.damage, Nether);
    // One type to strike with: clearly better against the rest of the row.
    let p = best_type(
        &[Fire],
        &shares([(Slash, 0.5), (Fire, 1.0), (Acid, 0.6)]),
        &order,
    )
    .unwrap();
    assert!(p.clearly);
    assert!(best_type(
        &[Cold],
        &shares([(Slash, 0.5), (Fire, 1.0), (Acid, 0.6)]),
        &order
    )
    .is_none());
}

#[test]
fn a_weapon_is_worth_its_best_type_and_rending_counts_half_again_and_ties_go_to_the_one_held() {
    let share = |t: DamageType| match t {
        Fire => Some(0.9),
        Slash => Some(0.7),
        Pierce => Some(0.6),
        _ => Some(0.4),
    };
    let mut sword = weapon(1, "Sword", Arm::Melee, Slash, true);
    let axe = weapon(2, "Axe", Arm::Melee, Fire, false);
    let mut spear = weapon(3, "Spear", Arm::Melee, Pierce, false);
    spear.damage |= Slash.mask();
    assert_eq!(
        weapon_worth(&spear, &share),
        Some((Slash, 0.7)),
        "its better type"
    );
    let ws = [sword.clone(), axe.clone()];
    assert_eq!(best_weapon(ws.iter(), &share).unwrap().0.id, 2);
    sword.imbued = Slash.mask();
    assert!(close(
        weapon_worth(&sword, &share).unwrap().1,
        0.7 * choose::RENDING
    ));
    let ws = [sword.clone(), axe.clone()];
    assert_eq!(best_weapon(ws.iter(), &share).unwrap().0.id, 1, "rending");
    // Two of one worth: the one held, else the lower id.
    let a = weapon(5, "Axe A", Arm::Melee, Fire, false);
    let b = weapon(4, "Axe B", Arm::Melee, Fire, false);
    let c = weapon(6, "Axe C", Arm::Melee, Fire, true);
    assert_eq!(
        best_weapon([a.clone(), b.clone()].iter(), &share)
            .unwrap()
            .0
            .id,
        4
    );
    assert_eq!(best_weapon([a, b, c].iter(), &share).unwrap().0.id, 6);
    let bombs = [
        weapon(7, "Acid Grenade", Arm::Thrown, Acid, false),
        weapon(8, "Fire Grenade", Arm::Thrown, Fire, false),
        axe,
    ];
    assert_eq!(
        choose::best_bomb(&bombs, &share).unwrap().0.name,
        "Fire Grenade"
    );
    assert!(best_weapon(
        [weapon(9, "Wand", Arm::Caster, DamageType::Other(0), true)].iter(),
        &share
    )
    .is_none());
}

#[test]
fn the_row_in_words_names_up_to_three_weak_types_and_says_where_it_came_from() {
    let r = |v: [f32; 8]| Shares::known(v, v);
    let fire_acid = r([0.5, 0.5, 0.5, 1.2, 0.5, 1.15, 0.5, 0.5]);
    assert_eq!(words(&fire_acid, Origin::Pyreal), "Weak to fire and acid.");
    assert_eq!(words(&r([1.0; 8]), Origin::World), "No clear weakness.");
    let three = r([0.5, 0.5, 1.0, 1.0, 1.0, 1.0, 0.5, 0.5]);
    assert_eq!(
        words(&three, Origin::Pyreal),
        "Weak to bludgeoning, fire and cold."
    );
    assert_eq!(
        words(&fire_acid, Origin::Learned),
        "Weak to fire and acid. Learned from your own fights."
    );
    assert_eq!(
        words(&fire_acid, Origin::Species),
        "Weak to fire and acid. Judged from others of its kind."
    );
    let mut one = Shares::default();
    one.hit[3] = Some(2.0);
    assert_eq!(
        words(&one, Origin::Learned),
        "No clear weakness. Learned from your own fights."
    );
}

/// A table holding one creature with `hit` and `spell` shares.
fn weakness(name: &str, hit: [f32; 8], spell: [f32; 8]) -> Box<Weakness> {
    let t = Table::new(
        "Stock creatures",
        "eor",
        "2026-12-01",
        "test",
        vec![Row {
            wcid: Some(500),
            name: name.into(),
            species: None,
            shares: Shares::known(hit, spell),
        }],
    );
    Box::new(Weakness {
        pyreal: Some(Box::leak(Box::new(t))),
        ..Weakness::default()
    })
}

fn rule(name: &str) -> MonsterRule {
    MonsterRule {
        name: name.into(),
        priority: 1,
        ..MonsterRule::default()
    }
}

fn settings(rules: Vec<MonsterRule>) -> CombatSettings {
    CombatSettings {
        rules: MonsterRules::new(rules),
        ..crate::sample_combat::settings()
    }
}

fn casts(f: &Fight) -> Vec<u32> {
    f.commands()
        .iter()
        .filter_map(|c| match c {
            Command::Cast { spell, .. } => Some(*spell),
            _ => None,
        })
        .collect()
}

fn go(f: &mut Fight, ticks: usize) {
    f.switch(BotFeature::Combat, true).expect("allowed");
    f.run(ticks);
}

const GOLEM: [f32; 8] = [0.52, 0.52, 0.62, 0.93, 0.0, 0.52, 0.68, 0.57];

#[test]
fn an_auto_rule_casts_the_element_that_gets_through_best_by_the_spells_share() {
    let wand = |r: MonsterRule| CombatSettings {
        weapon: Some("Ivory Wand".into()),
        ..settings(vec![r])
    };
    // Its armour makes fire the best blow, but a spell meets only its resistance: lightning.
    let hit = [0.5, 0.5, 0.5, 1.2, 0.5, 0.5, 0.6, 0.5];
    let spell = [1.0, 1.0, 1.0, 0.8, 1.0, 1.0, 1.3, 1.0];
    let mut f = Fight::new(
        wand(rule("Spark Golem")),
        vec![mon(1, "Spark Golem", Some(500), None)],
    );
    f.handle.set_weaknesses(weakness("Spark Golem", hit, spell));
    go(&mut f, 8);
    assert!(casts(&f).contains(&0x1003), "lightning: {:?}", f.commands());
    assert!(!casts(&f).contains(&0x1001));
    // The Ice Golem: fire.
    let mut g = Fight::new(
        wand(rule("Ice Golem")),
        vec![mon(1, "Ice Golem", Some(500), None)],
    );
    g.handle.set_weaknesses(weakness("Ice Golem", GOLEM, GOLEM));
    go(&mut g, 8);
    assert!(casts(&g).contains(&0x1001));
}

#[test]
fn the_default_rows_auto_weapon_keeps_a_held_caster_when_no_weapon_is_listed() {
    // The rules a player plays by: the row for anything else picks the best weapon.
    let play = || CombatSettings {
        rules: MonsterRules::for_play(Vec::new()),
        ..crate::sample_combat::settings()
    };
    let wand_held = |f: &mut Fight| {
        for w in &mut f.field.weapons {
            w.held = w.id == crate::sample_combat::WAND;
        }
    };
    // A mage with the wand in hand and a fire axe in the pack: bolts, not the axe.
    let mut f = Fight::new(play(), vec![mon(1, "Ice Golem", Some(500), None)]);
    wand_held(&mut f);
    f.handle.set_weaknesses(weakness("Ice Golem", GOLEM, GOLEM));
    go(&mut f, 10);
    assert!(
        !f.commands().iter().any(|c| matches!(c, Command::Wield(_))),
        "{:?}",
        f.commands()
    );
    assert!(casts(&f).contains(&0x1001), "fire: {:?}", f.commands());
    // A weapon listed is still taken up from the caster.
    let mut g = Fight::new(
        CombatSettings {
            weapons: vec!["Fire Axe".into()],
            ..play()
        },
        vec![mon(1, "Ice Golem", Some(500), None)],
    );
    wand_held(&mut g);
    g.handle.set_weaknesses(weakness("Ice Golem", GOLEM, GOLEM));
    go(&mut g, 10);
    assert_eq!(
        g.commands().first(),
        Some(&Command::Wield(AXE)),
        "{:?}",
        g.commands()
    );
}

#[test]
fn an_auto_rule_takes_up_the_listed_weapon_that_gets_through_best_rending_counted() {
    let mut auto = rule("Ice Golem");
    auto.weapon = WeaponChoice::Auto;
    let mut f = Fight::new(
        settings(vec![auto.clone()]),
        vec![mon(1, "Ice Golem", Some(500), None)],
    );
    f.handle.set_weaknesses(weakness("Ice Golem", GOLEM, GOLEM));
    go(&mut f, 10);
    assert_eq!(
        f.commands().first(),
        Some(&Command::Wield(AXE)),
        "the fire axe"
    );
    let lines = f.handle.test(
        &f.field.monsters[0].clone(),
        &f.field.clone(),
        Some(&f.character),
    );
    assert!(
        lines
            .iter()
            .any(|l| l == "Damage: fire, as the weakness table says."),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l == "The weakness table: Weak to fire."),
        "{lines:?}"
    );
    // A sword rending slash: 0.68 a blow by the row would be 1.02 with it, over the axe's 0.93.
    let mut rend = GOLEM;
    rend[0] = 0.68;
    let mut g = Fight::new(
        settings(vec![auto.clone()]),
        vec![mon(1, "Ice Golem", Some(500), None)],
    );
    g.field
        .weapons
        .iter_mut()
        .find(|w| w.id == SWORD)
        .unwrap()
        .imbued = Slash.mask();
    g.handle.set_weaknesses(weakness("Ice Golem", rend, rend));
    go(&mut g, 10);
    assert!(
        !g.commands().contains(&Command::Wield(AXE)),
        "{:?}",
        g.commands()
    );
    assert!(g
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Attack { target: 1, .. })));
    // Only the listed weapons: the bow and the sword, so the bow's pierce loses to the sword.
    let mut h = Fight::new(
        CombatSettings {
            weapons: vec!["Longbow".into(), "Jagged Sword".into()],
            ..settings(vec![auto])
        },
        vec![mon(1, "Ice Golem", Some(500), None)],
    );
    let mut pierce = GOLEM;
    pierce[1] = 0.8;
    h.handle
        .set_weaknesses(weakness("Ice Golem", pierce, pierce));
    go(&mut h, 10);
    assert_eq!(
        h.commands().first(),
        Some(&Command::Wield(BOW)),
        "the bow, not the unlisted axe"
    );
}

#[test]
fn the_vulnerability_goes_first_when_the_best_type_is_clearly_better_and_waits_its_turn_when_not() {
    let mut r = rule("Ice Golem");
    r.weapon = WeaponChoice::Auto;
    r.debuffs = vec![Debuff::Imperil, Debuff::Vulnerability];
    let mut f = Fight::new(
        settings(vec![r.clone()]),
        vec![mon(1, "Ice Golem", Some(500), None)],
    );
    f.handle.set_weaknesses(weakness("Ice Golem", GOLEM, GOLEM));
    go(&mut f, 30);
    assert_eq!(
        casts(&f)[..2],
        [0x1005, 0x1004],
        "fire's vulnerability first: {:?}",
        f.commands()
    );
    // Fire barely ahead of slash and pierce: the rule's own order.
    let close_row = [0.85, 0.85, 0.5, 0.9, 0.5, 0.5, 0.5, 0.5];
    let mut g = Fight::new(
        settings(vec![r.clone()]),
        vec![mon(1, "Ice Golem", Some(500), None)],
    );
    g.handle
        .set_weaknesses(weakness("Ice Golem", close_row, close_row));
    go(&mut g, 30);
    assert_eq!(casts(&g)[..2], [0x1004, 0x1005], "{:?}", g.commands());
    // A rule that casts no vulnerability is not given one.
    let mut plain = r;
    plain.debuffs = vec![Debuff::Imperil];
    let mut h = Fight::new(
        settings(vec![plain]),
        vec![mon(1, "Ice Golem", Some(500), None)],
    );
    h.handle.set_weaknesses(weakness("Ice Golem", GOLEM, GOLEM));
    go(&mut h, 30);
    assert!(!casts(&h).contains(&0x1005));
}

#[test]
fn a_listed_weapon_whose_damage_is_unknown_is_appraised_once_before_the_table_chooses() {
    let mut auto = rule("Ice Golem");
    auto.weapon = WeaponChoice::Auto;
    let mut f = Fight::new(
        settings(vec![auto]),
        vec![mon(1, "Ice Golem", Some(500), None)],
    );
    f.field
        .weapons
        .iter_mut()
        .find(|w| w.id == AXE)
        .unwrap()
        .damage = 0;
    f.handle.set_weaknesses(weakness("Ice Golem", GOLEM, GOLEM));
    go(&mut f, 2);
    assert_eq!(f.commands().first(), Some(&Command::Appraise(AXE)));
    // The appraisal told fire.
    f.field
        .weapons
        .iter_mut()
        .find(|w| w.id == AXE)
        .unwrap()
        .damage = Fire.mask();
    f.run(10);
    let cmds = f.commands();
    assert_eq!(
        cmds.iter()
            .filter(|c| matches!(c, Command::Appraise(_)))
            .count(),
        1,
        "{cmds:?}"
    );
    assert!(cmds.contains(&Command::Wield(AXE)), "{cmds:?}");
    // With no row nothing is appraised.
    let mut g = Fight::new(
        settings(vec![rule("Mattekar")]),
        vec![mon(1, "Mattekar", None, None)],
    );
    g.field
        .weapons
        .iter_mut()
        .find(|w| w.id == AXE)
        .unwrap()
        .damage = 0;
    g.handle.set_weaknesses(weakness("Ice Golem", GOLEM, GOLEM));
    go(&mut g, 5);
    assert!(!g
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Appraise(_))));
}

#[test]
fn a_monster_rules_own_damage_and_weapon_win_over_the_table() {
    let mut r = rule("Ice Golem");
    r.damage = Some(Slash);
    r.weapon = WeaponChoice::Auto;
    r.debuffs = vec![Debuff::Imperil, Debuff::Vulnerability];
    let mut f = Fight::new(
        settings(vec![r]),
        vec![mon(1, "Ice Golem", Some(500), None)],
    );
    f.handle.set_weaknesses(weakness("Ice Golem", GOLEM, GOLEM));
    go(&mut f, 30);
    assert!(
        !f.commands().contains(&Command::Wield(AXE)),
        "{:?}",
        f.commands()
    );
    assert_eq!(
        casts(&f)[..2],
        [0x1004, 0x1006],
        "the blade vulnerability, in the rule's order"
    );
    let lines = f.handle.test(
        &f.field.monsters[0].clone(),
        &f.field.clone(),
        Some(&f.character),
    );
    assert!(
        lines
            .iter()
            .any(|l| l == "Damage: slashing, as the rule says."),
        "{lines:?}"
    );
    let mut named = rule("Ice Golem");
    named.weapon = WeaponChoice::Named("Longbow".into());
    let mut g = Fight::new(
        settings(vec![named]),
        vec![mon(1, "Ice Golem", Some(500), None)],
    );
    g.handle.set_weaknesses(weakness("Ice Golem", GOLEM, GOLEM));
    go(&mut g, 10);
    assert_eq!(g.commands().first(), Some(&Command::Wield(BOW)));
}

#[test]
fn with_no_row_the_weapon_in_hand_is_kept_and_a_caster_casts_the_first_it_can() {
    let wand = CombatSettings {
        weapon: Some("Ivory Wand".into()),
        ..settings(vec![rule("Mattekar")])
    };
    let mut f = Fight::new(wand.clone(), vec![mon(1, "Mattekar", Some(77), None)]);
    f.handle.set_weaknesses(weakness("Ice Golem", GOLEM, GOLEM));
    go(&mut f, 8);
    assert!(
        casts(&f).contains(&0x1001),
        "fire first: {:?}",
        f.commands()
    );
    let lines = f.handle.test(
        &f.field.monsters[0].clone(),
        &f.field.clone(),
        Some(&f.character),
    );
    assert!(
        lines
            .iter()
            .any(|l| l == "Damage: fire, the first of the fixed order you can strike with."),
        "{lines:?}"
    );
    assert!(!lines.iter().any(|l| l.starts_with("The weakness table")));
    // An Auto rule with no row keeps the sword in hand and strikes with its slash, as RynthAi
    // does, though the axe's fire comes first of the order.
    let mut auto = rule("Mattekar");
    auto.weapon = WeaponChoice::Auto;
    let mut g = Fight::new(
        settings(vec![auto]),
        vec![mon(1, "Mattekar", Some(77), None)],
    );
    g.handle.set_weaknesses(weakness("Ice Golem", GOLEM, GOLEM));
    go(&mut g, 10);
    assert!(
        !g.commands().iter().any(|c| matches!(c, Command::Wield(_))),
        "{:?}",
        g.commands()
    );
    assert!(g
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Attack { target: 1, .. })));
    let lines = g.handle.test(
        &g.field.monsters[0].clone(),
        &g.field.clone(),
        Some(&g.character),
    );
    assert!(
        lines
            .iter()
            .any(|l| l == "Damage: slashing, the weapon's own, with nothing known of the monster."),
        "{lines:?}"
    );
}

#[test]
fn a_bomb_is_chosen_by_the_row_and_test_names_it() {
    let mut auto = rule("Ice Golem");
    auto.weapon = WeaponChoice::Auto;
    let mut f = Fight::new(
        settings(vec![auto]),
        vec![mon(1, "Ice Golem", Some(500), None)],
    );
    f.field.weapons.push(weapon(
        0x5000_2010,
        "Acid Grenade",
        Arm::Thrown,
        Acid,
        false,
    ));
    f.field.weapons.push(weapon(
        0x5000_2011,
        "Fire Grenade",
        Arm::Thrown,
        Fire,
        false,
    ));
    let mut acid = GOLEM;
    acid[5] = 1.4;
    f.handle.set_weaknesses(weakness("Ice Golem", acid, acid));
    let lines = f.handle.test(
        &f.field.monsters[0].clone(),
        &f.field.clone(),
        Some(&f.character),
    );
    assert!(
        lines
            .iter()
            .any(|l| l == "Its best bomb is the Acid Grenade."),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l == "It would be fought with the Acid Grenade, high at 85 percent power."),
        "{lines:?}"
    );
    go(&mut f, 10);
    assert_eq!(f.commands().first(), Some(&Command::Wield(0x5000_2010)));
}

#[test]
fn learned_rows_steer_the_fight_when_neither_table_has_the_creature() {
    let mut learned = Learned::new("Local");
    for _ in 0..5 {
        learned.note(None, "Ethangar's Pet", Fire, 60);
        learned.note(None, "Ethangar's Pet", Slash, 10);
        learned.note(None, "Rat", Fire, 20);
        learned.note(None, "Rat", Slash, 20);
    }
    let mut auto = rule("Ethangar's Pet");
    auto.weapon = WeaponChoice::Auto;
    let mut f = Fight::new(
        settings(vec![auto]),
        vec![mon(1, "Ethangar's Pet", Some(90_001), None)],
    );
    f.handle.set_weaknesses(Box::new(Weakness {
        pyreal: shipped("eor"),
        learned,
        ..Weakness::default()
    }));
    let lines = f.handle.test(
        &f.field.monsters[0].clone(),
        &f.field.clone(),
        Some(&f.character),
    );
    assert!(
        lines
            .iter()
            .any(|l| l == "The weakness table: Weak to fire. Learned from your own fights."),
        "{lines:?}"
    );
    go(&mut f, 10);
    assert_eq!(f.commands().first(), Some(&Command::Wield(AXE)));
}

/// `cargo xtask lock --quiet -- cargo test --release -p pyreal-automation --features
/// test-support -- --ignored timing_a_lookup_and_loading_the_tables --nocapture`
#[test]
#[ignore = "a timing, run in release under the quiet lock"]
fn timing_a_lookup_and_loading_the_tables() {
    use std::time::Instant;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/weakness/tables");
    for era in ["launch", "infiltration", "eor"] {
        let text = std::fs::read_to_string(dir.join(format!("{era}.tsv"))).unwrap();
        let mut best = f64::MAX;
        let mut rows = 0;
        for _ in 0..10 {
            let t0 = Instant::now();
            let t = Table::read(&text).unwrap();
            best = best.min(t0.elapsed().as_secs_f64());
            rows = t.rows.len();
        }
        println!(
            "load {era}: {rows} rows, {} bytes, best of 10 {:.2} ms",
            text.len(),
            best * 1000.0
        );
    }
    let eor = shipped("eor").unwrap();
    let mut learned = Learned::new("Local");
    for i in 0..500u32 {
        for _ in 0..5 {
            learned.note(Some(100_000 + i), &format!("Custom {i}"), Fire, 30);
        }
    }
    let w = Weakness {
        world: Some(eor.clone()),
        pyreal: Some(eor),
        learned,
    };
    let names: Vec<(Option<u32>, String)> = eor
        .rows
        .iter()
        .map(|r| (r.wcid, r.name.clone()))
        .chain((0..500).map(|i| (Some(100_000 + i), format!("Custom {i}"))))
        .collect();
    let n = 1_000_000;
    let t0 = Instant::now();
    let mut found = 0u32;
    for i in 0..n {
        let (w_id, name) = &names[i % names.len()];
        if w.row(*w_id, name, None).is_some() {
            found += 1;
        }
    }
    let per = t0.elapsed().as_secs_f64() / f64::from(u32::try_from(n).unwrap());
    println!(
        "lookup: {n} lookups over {} creatures, {:.0} ns each, {found} found",
        names.len(),
        per * 1e9
    );
    assert_eq!(found as usize, n);
}

/// Step 9's busy fight with the End of Retail's table deciding every rule's damage, weapon and
/// first vulnerability, over 40 of the table's creatures by id.
/// `cargo xtask lock --quiet -- cargo test --release -p pyreal-automation --features
/// test-support -- --ignored timing_a_busy_fight_by_the_eor_table --nocapture`
#[test]
#[ignore = "a timing, run in release under the quiet lock"]
fn timing_a_busy_fight_by_the_eor_table() {
    use std::time::{Duration, Instant};
    let eor = shipped("eor").unwrap();
    let picked: Vec<&Row> = eor
        .rows
        .iter()
        .step_by(eor.rows.len() / 25)
        .take(25)
        .collect();
    let rs: Vec<MonsterRule> = picked
        .iter()
        .take(20)
        .map(|r| MonsterRule {
            name: r.name.clone(),
            priority: 1,
            debuffs: vec![Debuff::Imperil, Debuff::Vulnerability],
            weapon: WeaponChoice::Auto,
            ..MonsterRule::default()
        })
        .collect();
    let monsters: Vec<Monster> = (0..40_u32)
        .map(|i| {
            let r = picked[i as usize % picked.len()];
            #[allow(clippy::cast_precision_loss)]
            let at = 2.0 + (i as f32) * 0.45;
            Monster {
                wcid: r.wcid,
                species: r.species,
                ..monster(100 + i, &r.name, at)
            }
        })
        .collect();
    let mut f = Fight::new(settings(rs), monsters);
    for i in 0..20 {
        f.field.weapons.push(weapon(
            0x5000_3000 + i,
            &format!("Blade {i}"),
            Arm::Melee,
            DamageType::ELEMENTS[i as usize % 8],
            false,
        ));
    }
    let mut id = 0x2000;
    for t in DamageType::ELEMENTS {
        for level in 1..=8 {
            id += 1;
            f.field.spells.push(crate::sample_combat::spell(
                id,
                &format!("{} Bolt {level}", t.name()),
                crate::combat::SpellKind::Attack(crate::combat::Shape::Bolt, t),
                level,
            ));
        }
    }
    f.handle.set_weaknesses(Box::new(Weakness {
        pyreal: Some(eor),
        ..Weakness::default()
    }));
    f.cleaves = vec![SWORD];
    f.blow = 15;
    f.character.mana = (100_000, 100_000);
    f.switch(BotFeature::Combat, true).expect("allowed");
    let mut ticks: Vec<Duration> = Vec::new();
    for n in 0..7200 {
        f.clock.advance(Duration::from_secs_f64(1.0 / 60.0));
        f.set();
        let t = Instant::now();
        f.engine.tick(&mut f.world);
        ticks.push(t.elapsed());
        f.world.obs.combat.clear();
        f.serve();
        if n % 600 == 0 {
            f.bury();
        }
    }
    ticks.sort();
    #[allow(clippy::cast_precision_loss)]
    let mean = ticks.iter().sum::<Duration>().as_secs_f64() / ticks.len() as f64;
    println!(
        "busy fight by the table: {} ticks, mean {:.1} us, p99 {:.1} us, slowest {:.1} us; {} kills, {} wields",
        ticks.len(),
        mean * 1e6,
        ticks[ticks.len() * 99 / 100].as_secs_f64() * 1e6,
        ticks[ticks.len() - 1].as_secs_f64() * 1e6,
        f.handle.killed().len(),
        f.commands().iter().filter(|c| matches!(c, Command::Wield(_))).count()
    );
}

#[test]
fn a_casters_bonus_and_rending_count_for_its_own_element_and_never_lift_a_share_of_0() {
    let fire = Weapon {
        elemental: Some(1.16),
        imbued: DamageType::Fire.mask(),
        ..weapon(9, "Fire Baton", Arm::Caster, DamageType::Fire, true)
    };
    let close = |a: f32, b: f32| (a - b).abs() < 1e-4;
    assert!(close(
        choose::cast_worth(Some(&fire), DamageType::Fire, 0.75),
        0.75 * 1.16 * choose::RENDING
    ));
    assert!(close(
        choose::cast_worth(Some(&fire), DamageType::Lightning, 0.5),
        0.5
    ));
    assert!(close(
        choose::cast_worth(Some(&fire), DamageType::Fire, 0.0),
        0.0
    ));
    assert!(close(
        choose::cast_worth(None, DamageType::Fire, 0.75),
        0.75
    ));
    // A sword's bonus is no caster's.
    let sword = Weapon {
        elemental: Some(1.16),
        ..weapon(10, "Sword", Arm::Melee, DamageType::Fire, false)
    };
    assert!(close(
        choose::cast_worth(Some(&sword), DamageType::Fire, 0.75),
        0.75
    ));
}

#[test]
fn slayer_type_40_from_the_tables() {
    // A creature not appraised, or recorded as 40 "Unknown", takes its table row's species.
    let hit = [1.0; 8];
    let world = table(
        "Test World",
        vec![
            row(Some(10), "Drudge Ravener", Some(3), hit),
            row(Some(11), "Lag Beast", Some(40), hit),
        ],
    );
    let w = Weakness {
        world: Some(world),
        ..Weakness::default()
    };
    assert_eq!(w.species_of(Some(10), "Drudge Ravener", None), Some(3));
    assert_eq!(w.species_of(Some(10), "Drudge Ravener", Some(40)), Some(3));
    assert_eq!(w.species_of(None, "Drudge Ravener", Some(0)), Some(3));
    // The live type wins; a row of another name is not this creature's.
    assert_eq!(w.species_of(Some(10), "Drudge Ravener", Some(14)), Some(14));
    assert_eq!(w.species_of(Some(10), "Gromnie", None), None);
    assert_eq!(w.species_of(Some(11), "Lag Beast", None), Some(40));
    assert_eq!(w.species_of(Some(99), "Banderling", Some(40)), Some(40));
}
