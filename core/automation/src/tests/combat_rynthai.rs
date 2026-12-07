//! The Monsters window's RynthAi controls Auto-Combat now carries out, over the sample fight:
//! pulling a monster away (Kite), combat pets (Summons), match expressions, debuffs of the
//! player's own and a named off-hand item.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::combat::DamageType;
use pyreal_plugin_api::BotFeature;

use crate::character::{Aim, Catalogue, FamilyKey, School, Skill, Spell, Spellbook};
use crate::combat::expression::{holds, Matching};
use crate::combat::{CombatSettings, Monster, MonsterRule, MonsterRules, PetDevice, SUMMONING};
use crate::sample_combat::{monster, shield, Fight, PET_OUT, SWORD};
use crate::{Command, Place};

fn rules(rs: Vec<MonsterRule>) -> CombatSettings {
    CombatSettings {
        rules: MonsterRules::new(rs),
        ..CombatSettings::default()
    }
}

fn named(name: &str) -> MonsterRule {
    MonsterRule {
        name: name.into(),
        ..MonsterRule::default()
    }
}

fn on(f: &mut Fight) {
    f.switch(BotFeature::Combat, true).expect("allowed");
}

fn moves(cmds: &[Command]) -> usize {
    cmds.iter()
        .filter(|c| matches!(c, Command::MoveTo { .. }))
        .count()
}

/// The monster `id` keeps `behind` metres east of the character, as one chasing it does.
fn follow(f: &mut Fight, id: u32, behind: f32) {
    let here = f.world.obs.position.expect("placed");
    if let Some(m) = f.field.monsters.iter_mut().find(|m| m.id == id) {
        m.place = Some(Place {
            x: here.x + behind,
            ..here
        });
        m.distance = behind;
    }
}

// ---- Kite ----

#[test]
fn a_pulled_monster_is_tagged_then_run_from_until_dragged_the_set_metres_then_fought() {
    let mut f = Fight::new(
        CombatSettings {
            kite_metres: 12.0,
            ..rules(vec![MonsterRule {
                kite: Some(true),
                ..named("Drudge Skulker")
            }])
        },
        vec![monster(1, "Drudge Skulker", 1.5)],
    );
    f.tough(1, 100_000);
    let origin = f.field.monsters[0].place.expect("placed");
    on(&mut f);
    let mut attacks_after_pull = 0;
    for _ in 0..120 {
        f.run(1);
        follow(&mut f, 1, 1.5);
        let cmds = f.commands();
        let first_move = cmds
            .iter()
            .position(|c| matches!(c, Command::MoveTo { .. }));
        let last_move = cmds
            .iter()
            .rposition(|c| matches!(c, Command::MoveTo { .. }));
        if let (Some(a), Some(b)) = (first_move, last_move) {
            attacks_after_pull = cmds[b..]
                .iter()
                .filter(|c| matches!(c, Command::Attack { .. }))
                .count();
            let between = cmds[a..b]
                .iter()
                .filter(|c| matches!(c, Command::Attack { .. }))
                .count();
            assert_eq!(between, 0, "no blow while running: {cmds:?}");
            assert!(
                cmds[..a]
                    .iter()
                    .any(|c| matches!(c, Command::Attack { target: 1, .. })),
                "the tag's blow comes first: {cmds:?}"
            );
        }
        if attacks_after_pull >= 3 {
            break;
        }
    }
    let cmds = f.commands();
    assert!(moves(&cmds) >= 2, "it ran: {cmds:?}");
    assert!(attacks_after_pull >= 3, "fought once pulled: {cmds:?}");
    let at = f.field.monsters[0].place.expect("placed");
    assert!(
        origin.across(&at) >= 12.0,
        "dragged {} metres",
        origin.across(&at)
    );
    // Once pulled it is fought where it stands: no more running.
    let before = moves(&f.commands());
    for _ in 0..30 {
        f.run(1);
        follow(&mut f, 1, 1.5);
    }
    assert_eq!(moves(&f.commands()), before);
}

#[test]
fn kite_left_to_the_default_row_follows_it_and_a_rule_of_its_own_says_otherwise() {
    let pulled = |rs: Vec<MonsterRule>| {
        let mut f = Fight::new(rules(rs), vec![monster(1, "Drudge Skulker", 1.5)]);
        f.tough(1, 100_000);
        on(&mut f);
        for _ in 0..40 {
            f.run(1);
            follow(&mut f, 1, 1.5);
        }
        moves(&f.commands()) > 0
    };
    assert!(!pulled(vec![]), "the default row's Default is off");
    let any_pulls = MonsterRule {
        kite: Some(true),
        ..MonsterRule::anything_else()
    };
    assert!(pulled(vec![any_pulls.clone()]), "the default row pulls");
    assert!(
        pulled(vec![any_pulls.clone(), named("Drudge Skulker")]),
        "a rule leaving it to the default row pulls"
    );
    assert!(
        !pulled(vec![
            any_pulls,
            MonsterRule {
                kite: Some(false),
                ..named("Drudge Skulker")
            }
        ]),
        "a rule's own Off fights in place"
    );
}

#[test]
fn a_pull_that_gains_no_ground_ends_and_the_monster_is_fought_where_it_stands() {
    let mut f = Fight::new(
        CombatSettings {
            kite_tag_first: false,
            ..rules(vec![MonsterRule {
                kite: Some(true),
                ..named("Drudge Skulker")
            }])
        },
        vec![monster(1, "Drudge Skulker", 1.5)],
    );
    f.tough(1, 100_000);
    on(&mut f);
    // It never moves: the character runs, then waits, then gives the pull up.
    f.run(100);
    let cmds = f.commands();
    let first_move = cmds
        .iter()
        .position(|c| matches!(c, Command::MoveTo { .. }))
        .expect("it ran");
    assert!(
        !cmds[..first_move]
            .iter()
            .any(|c| matches!(c, Command::Attack { .. })),
        "no tag with Tag first off: {cmds:?}"
    );
    let last_move = cmds
        .iter()
        .rposition(|c| matches!(c, Command::MoveTo { .. }))
        .expect("it ran");
    assert!(
        cmds[last_move..]
            .iter()
            .any(|c| matches!(c, Command::Attack { target: 1, .. })),
        "fought where it stands: {cmds:?}"
    );
    // It ran no farther than the fight keeps a monster, so the monster is still fought.
    let kept = f.handle.kept_range();
    assert!(f.field.monsters[0].distance <= kept, "{cmds:?}");
}

// ---- Summons ----

const ESSENCE: u32 = 0x5000_3001;
const COLD_ESSENCE: u32 = 0x5000_3002;
const SPIRIT: u32 = 0x5000_3003;

fn essence(id: u32, name: &str, charges: u32, element: DamageType) -> PetDevice {
    PetDevice {
        id,
        name: name.into(),
        charges: Some(charges),
        combat: true,
        element: Some(element),
    }
}

fn summoner(settings: CombatSettings) -> Fight {
    let mut f = Fight::new(
        CombatSettings {
            summon: true,
            ..settings
        },
        vec![monster(1, "Drudge Skulker", 2.0)],
    );
    f.tough(1, 100_000);
    f.character.skills.insert(
        SUMMONING,
        Skill {
            name: "Summoning".into(),
            current: 300,
            trained: true,
        },
    );
    f.field.pets = vec![essence(
        ESSENCE,
        "Fire K'nath Essence (50)",
        10,
        DamageType::Fire,
    )];
    f
}

fn uses(f: &Fight, id: u32) -> usize {
    f.commands()
        .iter()
        .filter(|c| **c == Command::Use(id))
        .count()
}

#[test]
fn a_pet_is_summoned_once_with_monsters_near_and_again_only_after_the_shared_cooldown() {
    let mut f = summoner(CombatSettings::default());
    on(&mut f);
    f.run(30);
    assert_eq!(uses(&f, ESSENCE), 1, "{:?}", f.commands());
    assert_eq!(f.field.pets_out, vec![PET_OUT + ESSENCE]);
    assert!(f.struck().contains(&1), "and the fight goes on");
    // The pet dies: no essence is used until the game's 45 seconds are over.
    f.field.pets_out.clear();
    f.run(50);
    assert_eq!(uses(&f, ESSENCE), 1);
    f.after(40.0);
    f.run(10);
    assert_eq!(uses(&f, ESSENCE), 2, "{:?}", f.commands());
}

#[test]
fn no_pet_without_summoning_trained_with_summons_off_or_with_too_few_monsters_near() {
    let mut f = summoner(CombatSettings::default());
    f.character.skills.remove(&SUMMONING);
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 0, "Summoning untrained");

    let mut f = summoner(CombatSettings::default());
    f.handle.set_settings(CombatSettings {
        summon: false,
        ..f.handle.settings()
    });
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 0, "Summon Pets off");

    let mut f = summoner(CombatSettings {
        pet_monsters: 2,
        ..CombatSettings::default()
    });
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 0, "one monster of the two asked for");
    f.field.monsters.push(monster(2, "Drudge Skulker", 4.0));
    f.tough(2, 100_000);
    f.run(10);
    assert_eq!(uses(&f, ESSENCE), 1, "two near");

    let mut f = summoner(CombatSettings {
        pet_range: 1.0,
        ..CombatSettings::default()
    });
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 0, "none within the pet range");
}

#[test]
fn an_empty_essence_is_refilled_from_a_spirit_then_summoned_from() {
    let mut f = summoner(CombatSettings::default());
    f.field.pets[0].charges = Some(0);
    f.field.spirits = vec![SPIRIT];
    on(&mut f);
    f.run(20);
    let cmds = f.commands();
    let refill = cmds
        .iter()
        .position(|c| {
            *c == Command::UseOn {
                item: SPIRIT,
                target: ESSENCE,
            }
        })
        .expect("refilled");
    let summon = cmds
        .iter()
        .position(|c| *c == Command::Use(ESSENCE))
        .expect("summoned");
    assert!(refill < summon, "{cmds:?}");

    // Refill off: an empty essence is passed over.
    let mut f = summoner(CombatSettings {
        pet_refill: false,
        ..CombatSettings::default()
    });
    f.field.pets[0].charges = Some(0);
    f.field.spirits = vec![SPIRIT];
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 0, "{:?}", f.commands());
    assert!(!f
        .commands()
        .iter()
        .any(|c| matches!(c, Command::UseOn { .. })));
}

#[test]
fn the_rules_pet_element_then_the_settings_choose_the_essence() {
    let cold = essence(
        COLD_ESSENCE,
        "Frost K'nath Essence (50)",
        10,
        DamageType::Cold,
    );
    // The monster's rule names cold: the cold essence first, though listed second.
    let mut f = summoner(rules(vec![MonsterRule {
        pet_damage: Some(DamageType::Cold),
        ..named("Drudge Skulker")
    }]));
    f.field.pets.push(cold.clone());
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, COLD_ESSENCE), 1, "{:?}", f.commands());
    assert_eq!(uses(&f, ESSENCE), 0);

    // No rule of its own: the settings' element.
    let mut f = summoner(CombatSettings {
        pet_element: Some(DamageType::Cold),
        ..CombatSettings::default()
    });
    f.field.pets.push(cold.clone());
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, COLD_ESSENCE), 1);

    // The essences the settings name, and no other.
    let mut f = summoner(CombatSettings {
        pets: vec!["Frost K'nath Essence (50)".into()],
        ..CombatSettings::default()
    });
    f.field.pets.push(cold);
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, COLD_ESSENCE), 1);
    assert_eq!(uses(&f, ESSENCE), 0);
}

#[test]
fn a_passive_pets_essence_is_never_used_for_a_fight() {
    let mut f = summoner(CombatSettings::default());
    f.field.pets[0].combat = false;
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 0);
}

// ---- Match expressions ----

fn drudge(id: u32, metres: f32) -> Monster {
    Monster {
        max_health: Some(120),
        wcid: Some(7),
        species: Some(3),
        ..monster(id, "Drudge Skulker", metres)
    }
}

#[test]
fn match_expressions_read_as_vtank_and_rynthai_read_them() {
    let m = drudge(1, 4.0);
    let with = Matching::default();
    let yes = |e: &str| holds(e, &m, &with);
    assert!(yes("range<5"));
    assert!(!yes("range>5"));
    assert!(yes("maxhp>=120 && typeid==7"));
    assert!(yes("species==3 || false"));
    assert!(!yes("species==4 || false"));
    assert!(
        yes("name#drudge"),
        "without regular expressions, a part of the name"
    );
    assert!(yes("name==\"drudge skulker\""), "a quoted text, case aside");
    assert!(yes("metastate==default"), "no meta: Default");
    assert!(yes("(range+2)*2 == 12"));
    assert!(yes("10%4==2"));
    assert!(yes("hasshield==0"));
    assert!(!yes(""), "an empty expression holds for nothing");
    assert!(!yes("false"));
    assert!(yes("true"));
    // Regular expressions as the host gives them.
    let with = Matching {
        meta_state: "Hunting".into(),
        patterns: Some(Arc::new(|text: &str, pattern: &str| {
            Some(match pattern {
                "^drudge" => text.to_lowercase().starts_with("drudge"),
                _ => false,
            })
        })),
    };
    assert!(holds("name#^drudge && metastate==hunting", &m, &with));
    assert!(!holds("name#skulker$", &m, &with));
}

#[test]
fn a_rule_with_an_expression_decides_the_monsters_it_holds_for_ahead_of_the_name_rules() {
    let rs = MonsterRules::new(vec![
        MonsterRule {
            priority: 7,
            ..named("Drudge Skulker")
        },
        MonsterRule {
            expression: "range<3".into(),
            priority: -1,
            ..MonsterRule::default()
        },
        MonsterRule {
            name: "Skulker".into(),
            part: true,
            expression: "maxhp>100".into(),
            priority: 4,
            ..MonsterRule::default()
        },
    ]);
    let with = Matching::default();
    assert!(rs.rule_of(&drudge(1, 2.0), &with).ignores());
    assert_eq!(rs.rule_of(&drudge(1, 6.0), &with).priority, 4);
    let small = Monster {
        max_health: Some(50),
        ..drudge(1, 6.0)
    };
    assert_eq!(rs.rule_of(&small, &with).priority, 7, "by its name");
    // By name alone an expression rule decides nothing.
    assert_eq!(rs.rule_for("Drudge Skulker").priority, 7);
    assert!(
        !rs.rules[1].is_default(),
        "an expression is no rule for anything else"
    );
}

#[test]
fn a_monster_an_expression_rule_leaves_alone_is_not_fought() {
    let mut f = Fight::new(
        rules(vec![MonsterRule {
            expression: "range<3".into(),
            priority: -1,
            ..MonsterRule::default()
        }]),
        vec![
            monster(1, "Drudge Skulker", 2.0),
            monster(2, "Drudge Skulker", 6.0),
        ],
    );
    assert_eq!(f.handle.hunt_priority(&f.field.monsters[0]), None);
    assert!(f.handle.hunt_priority(&f.field.monsters[1]).is_some());
    on(&mut f);
    f.run(30);
    let struck = f.struck();
    assert!(struck.contains(&2), "{struck:?}");
    assert!(!struck.contains(&1), "{struck:?}");
}

#[test]
fn the_meta_state_reaches_the_expressions() {
    let mut f = Fight::new(
        rules(vec![MonsterRule {
            expression: "metastate==resting".into(),
            priority: -1,
            ..MonsterRule::default()
        }]),
        vec![monster(1, "Drudge Skulker", 2.0)],
    );
    f.handle.set_meta_state("Resting");
    on(&mut f);
    f.run(20);
    assert!(f.struck().is_empty(), "left alone while resting");
    f.handle.set_meta_state("Hunting");
    f.run(20);
    assert!(f.struck().contains(&1));
}

// ---- Debuffs of the player's own ----

const CLUMSY_V: u32 = 0x0900;
const CLUMSY_VI: u32 = 0x0901;
const CLUMSY_VII: u32 = 0x0902;

fn clumsiness(id: u32, level: u32, numeral: &str) -> Spell {
    Spell {
        id,
        name: format!("Clumsiness Other {numeral}"),
        family: FamilyKey {
            category: 40,
            school: School::Creature,
            aim: Aim::Other,
            stem: CLUMSY_V,
        },
        level,
        difficulty: level * 50,
        duration: Some(Duration::from_secs(240)),
        item_types: 0,
        mana: level * 10,
        component_loss: 0,
        on_all_armor: false,
    }
}

/// A fighter knowing Clumsiness Other V and VI; VII is in the spell table, not known.
fn knows_clumsiness(f: &mut Fight) {
    let cat = Catalogue::new(
        vec![
            clumsiness(CLUMSY_V, 5, "V"),
            clumsiness(CLUMSY_VI, 6, "VI"),
            clumsiness(CLUMSY_VII, 7, "VII"),
        ],
        BTreeMap::new(),
    );
    f.character.book = Arc::new(Spellbook {
        catalogue: Arc::new(cat),
        known: BTreeSet::from([CLUMSY_V, CLUMSY_VI]),
        formulas: BTreeMap::new(),
    });
}

fn casts(f: &Fight) -> Vec<u32> {
    f.commands()
        .iter()
        .filter_map(|c| match c {
            Command::Cast {
                spell,
                target: Some(1),
            } => Some(*spell),
            _ => None,
        })
        .collect()
}

#[test]
fn a_debuff_of_your_own_casts_the_best_known_of_its_family_or_the_spell_named() {
    let fight = |own: &str| {
        let mut f = Fight::new(
            rules(vec![MonsterRule {
                custom_debuffs: vec![own.into()],
                ..named("Drudge Skulker")
            }]),
            vec![monster(1, "Drudge Skulker", 2.0)],
        );
        knows_clumsiness(&mut f);
        on(&mut f);
        f.run(30);
        f
    };
    let f = fight("Clumsiness Other");
    assert_eq!(casts(&f).first(), Some(&CLUMSY_VI), "{:?}", f.commands());
    let first_attack = f
        .commands()
        .iter()
        .position(|c| matches!(c, Command::Attack { .. }));
    let first_cast = f
        .commands()
        .iter()
        .position(|c| matches!(c, Command::Cast { .. }));
    assert!(first_cast < first_attack.or(Some(usize::MAX)));
    let f = fight("Clumsiness Other V");
    assert_eq!(casts(&f).first(), Some(&CLUMSY_V));
    let f = fight("Imperil Other IX");
    assert!(casts(&f).is_empty(), "a spell not known is not cast");
    assert!(f.struck().contains(&1), "and the fight goes on");
}

#[test]
fn a_rules_own_debuffs_are_said_and_tested() {
    let mut f = Fight::new(
        rules(vec![MonsterRule {
            custom_debuffs: vec!["Clumsiness Other".into(), " ".into()],
            ..named("Drudge Skulker")
        }]),
        vec![monster(1, "Drudge Skulker", 2.0)],
    );
    knows_clumsiness(&mut f);
    let r = f.handle.settings().rules.rule_for("Drudge Skulker").clone();
    assert!(
        r.sentence().contains("Debuff with Clumsiness Other first"),
        "{}",
        r.sentence()
    );
    let said = f
        .handle
        .test(&f.field.monsters[0], &f.field, Some(&f.character));
    assert!(
        said.iter().any(|l| l.contains("Clumsiness Other VI")),
        "{said:?}"
    );
}

// ---- A named off hand ----

#[test]
fn the_shield_a_rule_names_goes_in_the_off_hand_in_place_of_the_one_there() {
    const BUCKLER: u32 = 0x5000_4001;
    const KITE_SHIELD: u32 = 0x5000_4002;
    let mut f = Fight::new(
        rules(vec![MonsterRule {
            off_hand_item: Some("Kite Shield".into()),
            ..named("Drudge Skulker")
        }]),
        vec![monster(1, "Drudge Skulker", 2.0)],
    );
    f.tough(1, 100_000);
    f.field.shields = vec![
        shield(BUCKLER, "Buckler", true),
        shield(KITE_SHIELD, "Kite Shield", false),
    ];
    on(&mut f);
    f.run(30);
    let cmds = f.commands();
    let stow = cmds
        .iter()
        .position(|c| matches!(c, Command::Take { item: BUCKLER, .. }))
        .expect("the buckler put away");
    let wield = cmds
        .iter()
        .position(|c| *c == Command::Wield(KITE_SHIELD))
        .expect("the kite shield on");
    assert!(stow < wield, "{cmds:?}");
    assert_eq!(f.field.off_hand().map(|(id, _)| id), Some(KITE_SHIELD));
    assert!(f.struck().contains(&1));
    assert_eq!(
        f.field.held().map(|w| w.id),
        Some(SWORD),
        "the main hand kept"
    );
    // On it stays: nothing more is put on or off.
    let n = f.commands().len();
    f.run(10);
    assert!(f.commands()[n..]
        .iter()
        .all(|c| !matches!(c, Command::Take { .. } | Command::Wield(_))));
}
