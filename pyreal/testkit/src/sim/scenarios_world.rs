//! Scenarios of the world's newer things: stance timing and the server's combat mode, spell
//! components in the pack, potions' cooldowns, wield requirements and the off hand, chests with
//! keys, resets and house storage, doors and levers that take a moment, lava, and other players
//! hunting the same camp.

use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::hunt::WhereToHunt;
use pyreal_rules::weenie::item_type;

use super::kit::{
    all_dead, brute, carrying, count, drudge, fighter, first, junk, loot_files, mage, nav, potions,
    ring, shield, wieldable, UNIT,
};
use super::scenario::{Activity, Pace, Scenario};
use super::world::{damage, slot, Drop, MobSpec};
use super::{Report, Sim};
use crate::plugins::{ScriptedDoor, ScriptedObject, SCRIPTED_PLAYER};

use Activity as A;
use BotFeature as F;

/// Where the character stands.
const HERE: (f64, f64) = (42.10, 33.60);

/// The world scenarios.
pub const ALL: &[Scenario] = &[
    Scenario {
        name: "corpse-behind-a-wall-is-walked-round",
        about: "A corpse lies 10 m off behind a short wall: Auto-Loot walks round the wall to it, as Auto-Combat walks, opens it and loots it, with no open timing out.",
        features: &[F::Loot],
        activities: &[A::AutoLoot],
        rows: &[],
        gap: None,
        run: corpse_behind_a_wall_is_walked_round,
    },
    Scenario {
        name: "corpse-beyond-a-portal-is-not-walked-into-it",
        about: "A portal stands on the straight line to a corpse 12 m off: the walk keeps clear of the portal's ring and the corpse is looted.",
        features: &[F::Loot],
        activities: &[A::AutoLoot],
        rows: &[],
        gap: None,
        run: corpse_beyond_a_portal_is_not_walked_into_it,
    },
    Scenario {
        name: "archer-holds-looting",
        about: "An archer 15 m off keeps shooting the character beside a corpse: nothing is opened until the archer is dead, and the corpse is looted a few seconds after the last arrow.",
        features: &[F::Loot],
        activities: &[A::AutoLoot],
        rows: &[],
        gap: None,
        run: archer_holds_looting,
    },
    Scenario {
        name: "stance-before-the-first-swing",
        about: "The server holds the character to its combat mode and takes a second to change it: the melee stance is asked for before the first swing, and the drudges die.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: stance_before_the_first_swing,
    },
    Scenario {
        name: "casts-in-magic-mode",
        about: "The server refuses casts out of magic mode without a word, as ACE does: Auto-Buff enters it and its buffs land.",
        features: &[F::SelfBuff],
        activities: &[A::AutoBuff],
        rows: &[],
        gap: None,
        run: casts_in_magic_mode,
    },
    Scenario {
        name: "components-run-out",
        about: "Each cast burns a taper from the pack until none are left: Auto-Buff stops asking within three refusals and says why.",
        features: &[F::SelfBuff],
        activities: &[A::AutoBuff],
        rows: &["buffheal:122", "combatmanager:163"],
        gap: None,
        run: components_run_out,
    },
    Scenario {
        name: "potions-on-cooldown",
        about: "Health potions share a 15 s cooldown: under fire the character drinks one when it may, never more than twice too early, and lives.",
        features: &[F::Vitals, F::Combat],
        activities: &[A::AutoHeal],
        rows: &[],
        gap: None,
        run: potions_on_cooldown,
    },
    Scenario {
        name: "unmet-weapon-never-wielded",
        about: "A fire axe the character lacks the skill for would suit the drudges better: it is never asked for, and the sword kills them.",
        features: &[F::Combat],
        activities: &[],
        rows: &["combatparts:165", "combatmanager:97"],
        gap: None,
        run: unmet_weapon_never_wielded,
    },
    Scenario {
        name: "shield-off-for-the-two-hander",
        about: "A shield is worn and a two-handed fire axe suits the drudges: the shield goes to the pack before the axe is wielded, so the server never refuses it.",
        features: &[F::Combat],
        activities: &[],
        rows: &["combatmanager:193", "combatparts:170"],
        gap: None,
        run: shield_off_for_the_two_hander,
    },
    Scenario {
        name: "chest-opened-with-its-key",
        about: "A locked chest stands near with its key in the pack: the key opens it and what is in it is looted.",
        features: &[F::Loot],
        activities: &[A::AutoLoot],
        rows: &["loot:559", "loot:542"],
        gap: None,
        run: chest_opened_with_its_key,
    },
    Scenario {
        name: "chest-looted-again-after-its-reset",
        about: "A chest refills a minute after it is first opened: it is looted again after its reset.",
        features: &[F::Loot],
        activities: &[A::AutoLoot],
        rows: &["loot:581", "loot:518"],
        gap: None,
        run: chest_looted_again_after_its_reset,
    },
    Scenario {
        name: "house-storage-left-alone",
        about: "The character's house storage stands beside a chest: the chest is looted and the storage never opened.",
        features: &[F::Loot],
        activities: &[A::AutoLoot],
        rows: &["loot:515", "loot:516"],
        gap: None,
        run: house_storage_left_alone,
    },
    Scenario {
        name: "lever-door-takes-a-moment",
        about: "A locked door on the route opens two seconds after its lever is pulled and shuts again after 30 s: the route goes through it.",
        features: &[F::CombatRoute],
        activities: &[],
        rows: &["nav:526", "nav:337"],
        gap: None,
        run: lever_door_takes_a_moment,
    },
    Scenario {
        name: "lava-on-the-way",
        about: "A patch of lava lies across the route: the character gets out, spends at most 3 s on it and lives.",
        features: &[F::CombatRoute],
        activities: &[],
        rows: &["nav:203", "nav:432"],
        gap: Some("nav:203: a route laid across lava walks back into it after each escape, as RynthAi's route does"),
        run: lava_on_the_way,
    },
    Scenario {
        name: "strangers-hunt-the-camp",
        about: "Two other players hunt the same drudge camp: their kills are never opened, the character's own are looted, and no fight stalls 10 s.",
        features: &[F::Loot, F::Combat],
        activities: &[A::AutoLoot],
        rows: &["loot:19", "loot:23"],
        gap: None,
        run: strangers_hunt_the_camp,
    },
];

fn stance_before_the_first_swing(pace: &Pace) -> Report {
    let mut sim = Sim::new(pace, fighter("stance-before-the-first-swing"));
    sim.world.strict_stance = true;
    let ids = ring(&mut sim, &drudge(), 3, 10.0);
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.run_until(180.0, |s| all_dead(s, &ids));
    let stance = first(&sim, "ChangeCombatMode", "");
    let swing = first(&sim, "melee_attack", "");
    sim.check(
        "the stance is asked for before the first swing",
        matches!((stance, swing), (Some(a), Some(b)) if a <= b),
        format!("stance {stance:?}, swing {swing:?}"),
    );
    let kills = sim.metrics.kills;
    sim.check(
        "the drudges die",
        kills == 3,
        format!("{kills}: {}", sim.log_tail(6)),
    );
    sim.finish()
}

fn casts_in_magic_mode(pace: &Pace) -> Report {
    let mut sim = Sim::new(pace, mage("casts-in-magic-mode", 300.0));
    sim.world.strict_stance = true;
    sim.run_for(0.5);
    sim.switch(F::SelfBuff, true);
    sim.run_for(90.0);
    let on = sim.world.buffs.len();
    sim.check(
        "buffs land",
        on >= 2,
        format!("{on} on: {}", sim.log_tail(6)),
    );
    sim.finish()
}

fn components_run_out(pace: &Pace) -> Report {
    let mut spec = mage("components-run-out", 300.0);
    spec.me.components_in_pack = true;
    spec.me.component_burn = 1.0;
    spec.objects.push(ScriptedObject {
        stack: Some(3),
        max_stack: Some(100),
        class: super::TAPER.1,
        ..super::kit::carried(
            0x5000_0401,
            "Prismatic Taper",
            30,
            item_type::SPELL_COMPONENTS,
        )
    });
    let mut sim = Sim::new(pace, spec);
    sim.run_for(0.5);
    sim.switch(F::SelfBuff, true);
    sim.run_for(180.0);
    let left = sim.world.pack_components_left(&sim.run);
    sim.check("the tapers are used up", left == 0, format!("{left} left"));
    let refused = sim
        .world
        .refusals
        .iter()
        .filter(|c| **c == super::world::refusal::NO_COMPONENTS)
        .count();
    sim.check(
        "no more than three casts are refused for components",
        refused <= 3,
        format!("{refused} refused"),
    );
    let said = sim
        .metrics
        .log
        .iter()
        .any(|l| l.text.to_ascii_lowercase().contains("component"));
    sim.check("the log says components ran out", said, sim.log_tail(6));
    sim.finish()
}

fn potions_on_cooldown(pace: &Pace) -> Report {
    let mut spec = fighter("potions-on-cooldown");
    spec.me.skills.remove("Healing");
    let mut p = potions(20);
    p.ints.push((280, 1));
    p.floats.push((167, 15.0));
    spec.objects.push(p);
    let mut sim = Sim::new(pace, spec);
    sim.spawn_near(
        &MobSpec {
            damage: (12, 22),
            ..brute()
        },
        6.0,
        0.0,
    );
    sim.run_for(0.5);
    sim.switch(F::Vitals, true);
    sim.switch(F::Combat, true);
    sim.run_until(240.0, |s| s.world.alive().count() == 0);
    let uses: Vec<f64> = sim
        .sent_at
        .iter()
        .filter(|(_, l)| l == &format!("use {:#x}", super::kit::POTIONS))
        .map(|(t, _)| *t)
        .collect();
    let mut last_ok = f64::MIN;
    let mut early = 0;
    for t in &uses {
        if t - last_ok < 15.0 {
            early += 1;
        } else {
            last_ok = *t;
        }
    }
    sim.check("potions are drunk", !uses.is_empty(), sim.log_tail(6));
    sim.check(
        "no more than two potions are asked for too early",
        early <= 2,
        format!("{early} of {} too early", uses.len()),
    );
    let deaths = sim.metrics.deaths;
    sim.check(
        "the character lives",
        deaths == 0,
        format!("{deaths} deaths"),
    );
    sim.finish()
}

/// A fire axe that suits drudges better than the sword.
fn fire_axe(id: u32, at: u32) -> ScriptedObject {
    let mut axe = wieldable(id, "Fire Axe", item_type::MELEE_WEAPON, at, false);
    axe.ints
        .push((45, i32::try_from(damage::FIRE).unwrap_or(0)));
    axe.ints.push((44, 30));
    axe
}

fn unmet_weapon_never_wielded(pace: &Pace) -> Report {
    let mut spec = fighter("unmet-weapon-never-wielded");
    let mut axe = fire_axe(0x5000_0310, slot::MELEE);
    axe.ints.extend([(158, 2), (159, 44), (160, 400)]);
    spec.objects.push(axe);
    let mut sim = Sim::new(pace, spec);
    let ids = ring(&mut sim, &drudge(), 3, 10.0);
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.run_until(180.0, |s| all_dead(s, &ids));
    let asked = count(&sim, "wield 0x50000310");
    sim.check(
        "the unmet axe is never asked for",
        asked == 0,
        format!("{asked} wields"),
    );
    let kills = sim.metrics.kills;
    sim.check(
        "the drudges die",
        kills == 3,
        format!("{kills}: {}", sim.log_tail(6)),
    );
    sim.finish()
}

fn shield_off_for_the_two_hander(pace: &Pace) -> Report {
    let mut spec = fighter("shield-off-for-the-two-hander");
    spec.me.skills.insert("Two Handed Combat".into(), 250.0);
    spec.objects.push(shield());
    spec.objects
        .push(fire_axe(0x5000_0311, slot::MELEE | slot::TWO_HANDED));
    let mut sim = Sim::new(pace, spec);
    let ids = ring(&mut sim, &drudge(), 3, 10.0);
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.run_until(180.0, |s| all_dead(s, &ids));
    let conflicts = sim.world.refusals.iter().filter(|c| **c == 0x03F3).count();
    sim.check(
        "the server never refuses a wield for the shield",
        conflicts == 0,
        format!("{conflicts} refused"),
    );
    let kills = sim.metrics.kills;
    sim.check(
        "the drudges die",
        kills == 3,
        format!("{kills}: {}", sim.log_tail(6)),
    );
    sim.finish()
}

/// Two motes in a chest.
fn chest_loot() -> Vec<Drop> {
    vec![
        Drop {
            chance: 1.0,
            item: junk("Pyreal Mote", 300),
        },
        Drop {
            chance: 1.0,
            item: junk("Pyreal Mote", 300),
        },
    ]
}

fn chest_opened_with_its_key(pace: &Pace) -> Report {
    let mut spec = fighter("chest-opened-with-its-key");
    spec.files = loot_files("chests = true\n");
    spec.objects.push(ScriptedObject {
        strings: vec![(13, "glenden".into())],
        // Used from the pack on a lockable thing, as the server's keys are.
        useability: Some(0x0020_0008),
        target_type: Some(item_type::LOCKABLE_MAGIC_TARGET),
        ..super::kit::carried(0x5000_0501, "Glenden Key", 10, item_type::KEY)
    });
    let mut sim = Sim::new(pace, spec);
    let chest = sim.world.add_chest(
        &mut sim.run,
        "Chest",
        (HERE.0 + 6.0 * UNIT, HERE.1),
        Some("glenden"),
        600.0,
        chest_loot(),
    );
    sim.run_for(0.5);
    sim.switch(F::Loot, true);
    sim.run_for(90.0);
    let used = first(&sim, "use_with_target 0x50000501", &format!("{chest:#x}")).is_some();
    sim.check("the key is used on the chest", used, sim.log_tail(6));
    let kept = sim.metrics.kept_from_containers;
    sim.check(
        "the chest's motes are looted",
        kept >= 2,
        format!("{kept}: {}", sim.log_tail(6)),
    );
    sim.finish()
}

fn chest_looted_again_after_its_reset(pace: &Pace) -> Report {
    let mut spec = fighter("chest-looted-again-after-its-reset");
    spec.files = loot_files("chests = true\n");
    let mut sim = Sim::new(pace, spec);
    let chest = sim.world.add_chest(
        &mut sim.run,
        "Chest",
        (HERE.0 + 6.0 * UNIT, HERE.1),
        None,
        60.0,
        chest_loot(),
    );
    sim.run_for(0.5);
    sim.switch(F::Loot, true);
    sim.run_for(240.0);
    let resets = sim.world.chests.get(&chest).map_or(0, |c| c.resets);
    sim.check("the chest reset", resets >= 1, format!("{resets}"));
    let kept = sim.metrics.kept_from_containers;
    sim.check(
        "it is looted again after its reset",
        kept >= 4,
        format!("{kept} taken: {}", sim.log_tail(6)),
    );
    sim.finish()
}

fn house_storage_left_alone(pace: &Pace) -> Report {
    let mut spec = fighter("house-storage-left-alone");
    spec.files = loot_files("chests = true\n");
    let mut sim = Sim::new(pace, spec);
    let storage = sim.world.add_storage(
        &mut sim.run,
        (HERE.0 + 4.0 * UNIT, HERE.1 + 2.0 * UNIT),
        vec![
            junk("Shard of the Herald", 50_000),
            junk("Pyreal Mote", 300),
        ],
    );
    sim.world.add_chest(
        &mut sim.run,
        "Chest",
        (HERE.0 - 6.0 * UNIT, HERE.1),
        None,
        600.0,
        chest_loot(),
    );
    sim.run_for(0.5);
    sim.switch(F::Loot, true);
    sim.run_for(90.0);
    let opened = first(&sim, &format!("use {storage:#x}"), "").is_some();
    sim.check("the storage is never opened", !opened, sim.log_tail(6));
    let from_storage = sim
        .run
        .scripted_objects()
        .iter()
        .filter(|o| o.container == Some(storage))
        .count();
    sim.check(
        "nothing leaves the storage",
        from_storage == 2,
        format!("{from_storage} left"),
    );
    let kept = sim.metrics.kept_from_containers;
    sim.check(
        "the chest is looted",
        kept >= 2,
        format!("{kept}: {}", sim.log_tail(6)),
    );
    sim.finish()
}

fn lever_door_takes_a_moment(pace: &Pace) -> Report {
    let door = ScriptedObject {
        id: 0x7A00_0001,
        name: "Iron Door".into(),
        door: Some(ScriptedDoor { locked: true }),
        place: Some((HERE.0, HERE.1 + 0.04)),
        ..ScriptedObject::default()
    };
    let lever = ScriptedObject {
        id: 0x7A00_0002,
        name: "Lever".into(),
        obj_type: item_type::MISC,
        opens: Some(0x7A00_0001),
        place: Some((HERE.0 + 0.01, HERE.1 + 0.03)),
        ..ScriptedObject::default()
    };
    let beyond = (HERE.0, HERE.1 + 0.08);
    let mut spec = fighter("lever-door-takes-a-moment");
    spec.files = vec![(
        "routes/Door.nav".into(),
        nav(4, &[(HERE.0, HERE.1 + 0.01), beyond]),
    )];
    spec.objects.extend([door, lever]);
    let mut sim = Sim::new(pace, spec);
    sim.run.door_timing(1.5, 2.0, Some(30.0));
    sim.run.wall(
        (HERE.0 - 0.2, HERE.1 + 0.04),
        (HERE.0 - 0.004, HERE.1 + 0.04),
    );
    sim.run.wall(
        (HERE.0 + 0.004, HERE.1 + 0.04),
        (HERE.0 + 0.2, HERE.1 + 0.04),
    );
    sim.run.host().set_where_to_hunt(WhereToHunt {
        route: Some("Door.nav".into()),
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::CombatRoute, true);
    let through = sim.run_until(120.0, |s| {
        s.run.player_place().is_some_and(|(ns, ew, _)| {
            ((ns - beyond.0).powi(2) + (ew - beyond.1).powi(2)).sqrt() / UNIT <= 4.0
        })
    });
    sim.check("it comes through the door", through, sim.log_tail(8));
    sim.finish()
}

fn lava_on_the_way(pace: &Pace) -> Report {
    let end = (HERE.0, HERE.1 + 40.0 * UNIT);
    let mut spec = fighter("lava-on-the-way");
    spec.files = vec![("routes/Lava.nav".into(), nav(4, &[HERE, end]))];
    let mut sim = Sim::new(pace, spec);
    sim.world
        .add_hazard("lava", (HERE.0, HERE.1 + 20.0 * UNIT), 4.0, (20, 40));
    sim.run.host().set_where_to_hunt(WhereToHunt {
        route: Some("Lava.nav".into()),
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::CombatRoute, true);
    let arrived = sim.run_until(120.0, |s| {
        s.run.player_place().is_some_and(|(ns, ew, _)| {
            ((ns - end.0).powi(2) + (ew - end.1).powi(2)).sqrt() / UNIT <= 4.0
        })
    });
    sim.check("it reaches the route's end", arrived, sim.log_tail(6));
    let on = sim.world.on_hazard;
    // Two blows are the most a character can take before it knows the floor: lava is told only
    // by its blows until floors are read by their texture.
    sim.check(
        "at most 3 s on the lava",
        on <= 3.0,
        format!("{on:.0} s on the lava"),
    );
    let deaths = sim.metrics.deaths;
    sim.check(
        "the character lives",
        deaths == 0,
        format!("{deaths} deaths"),
    );
    sim.finish()
}

fn strangers_hunt_the_camp(pace: &Pace) -> Report {
    let mut spec = fighter("strangers-hunt-the-camp");
    spec.files = loot_files("");
    let mut sim = Sim::new(pace, spec);
    let d = MobSpec {
        respawn: Some(45.0),
        drops: vec![Drop {
            chance: 1.0,
            item: junk("Pyreal Mote", 300),
        }],
        ..MobSpec::drudge()
    };
    ring(&mut sim, &d, 6, 15.0);
    let loop_of = |r: f64| -> Vec<(f64, f64)> {
        (0..8)
            .map(|i| {
                let a = std::f64::consts::TAU * f64::from(i) / 8.0;
                (
                    HERE.0 + pyreal_primitives::num::math::cos(a) * r * UNIT,
                    HERE.1 + pyreal_primitives::num::math::sin(a) * r * UNIT,
                )
            })
            .collect()
    };
    sim.world
        .add_walker(&mut sim.run, "Kaelis", loop_of(18.0), 3.0, true);
    sim.world
        .add_walker(&mut sim.run, "Borin", loop_of(12.0), 2.0, true);
    sim.run_for(0.5);
    sim.switch(F::Loot, true);
    sim.switch(F::Combat, true);
    sim.run_for(600.0);
    let theirs: Vec<u32> = sim
        .run
        .scripted_objects()
        .iter()
        .filter(|o| {
            o.strings
                .iter()
                .any(|(_, s)| s == "Killed by Kaelis." || s == "Killed by Borin.")
        })
        .map(|o| o.id)
        .collect();
    let opened = sim
        .sent_at
        .iter()
        .filter(|(_, l)| theirs.iter().any(|c| *l == format!("use {c:#x}")))
        .count();
    let others = sim.metrics.kills_by_others;
    sim.check("the strangers kill some", others > 0, "none");
    sim.check(
        "a stranger's kill is never opened",
        opened == 0,
        format!("{opened} opened"),
    );
    let kept = sim.metrics.kept;
    sim.check(
        "its own kills are looted",
        kept >= 3,
        format!("{kept}: {}", sim.log_tail(6)),
    );
    let stall = sim.metrics.longest_stall;
    sim.check(
        "no fight stalls 10 s",
        stall < 10.0,
        format!("{stall:.1} s"),
    );
    let _ = SCRIPTED_PLAYER;
    sim.finish()
}

/// A stranger's kill `north` metres off carrying a mote, with every corpse looted.
fn stranger_corpse(sim: &mut Sim, north: f64) -> u32 {
    let id = sim.spawn_near(&carrying(junk("Pyreal Mote", 300)), north, 0.0);
    sim.run_for(0.2);
    let now = sim.now();
    sim.world.killed_by_other(&mut sim.run, id, "Stranger", now);
    id
}

/// Auto-Loot's lines that tell an open or a walk to a corpse came to nothing.
fn open_troubles(sim: &Sim) -> usize {
    sim.metrics
        .log
        .iter()
        .filter(|l| l.text.contains("could not be opened") || l.text.contains("had no answer"))
        .count()
}

fn corpse_behind_a_wall_is_walked_round(pace: &Pace) -> Report {
    let mut spec = fighter("corpse-behind-a-wall-is-walked-round");
    spec.files = loot_files("loot_from = \"all corpses\"\n");
    let mut sim = Sim::new(pace, spec);
    sim.run.wall(
        (HERE.0 + 5.0 * UNIT, HERE.1 - 3.0 * UNIT),
        (HERE.0 + 5.0 * UNIT, HERE.1 + 3.0 * UNIT),
    );
    stranger_corpse(&mut sim, 10.0);
    sim.run_for(0.5);
    sim.switch(F::Loot, true);
    sim.run_until(90.0, |s| s.metrics.kept_from_containers >= 1);
    let kept = sim.metrics.kept_from_containers;
    sim.check(
        "the corpse behind the wall is looted",
        kept >= 1,
        format!("{kept}: {}", sim.log_tail(8)),
    );
    sim.check(
        "it was walked to",
        sim.logged("walking to the Corpse"),
        sim.log_tail(8),
    );
    let troubles = open_troubles(&sim);
    sim.check("no open timed out", troubles == 0, sim.log_tail(8));
    sim.finish()
}

fn corpse_beyond_a_portal_is_not_walked_into_it(pace: &Pace) -> Report {
    let mut spec = fighter("corpse-beyond-a-portal-is-not-walked-into-it");
    spec.files = loot_files("loot_from = \"all corpses\"\n");
    let mut sim = Sim::new(pace, spec);
    let portal = (HERE.0 + 6.0 * UNIT, HERE.1);
    sim.world.add_portal(
        &mut sim.run,
        "Portal to the Lifestone",
        portal,
        (HERE.0 - 400.0 * UNIT, HERE.1),
    );
    stranger_corpse(&mut sim, 12.0);
    sim.run_for(0.5);
    sim.switch(F::Loot, true);
    let mut nearest = f64::MAX;
    sim.run_until(90.0, |s| {
        if let Some((ns, ew, _)) = s.run.player_place() {
            let d = ((ns - portal.0).powi(2) + (ew - portal.1).powi(2)).sqrt() / UNIT;
            nearest = nearest.min(d);
        }
        s.metrics.kept_from_containers >= 1
    });
    let kept = sim.metrics.kept_from_containers;
    sim.check(
        "the corpse beyond the portal is looted",
        kept >= 1,
        format!("{kept}: {}", sim.log_tail(8)),
    );
    sim.check(
        "the walk keeps out of the portal's ring",
        nearest >= 2.5,
        format!("came within {nearest:.1} m: {}", sim.log_tail(8)),
    );
    sim.finish()
}

fn archer_holds_looting(pace: &Pace) -> Report {
    let mut spec = fighter("archer-holds-looting");
    spec.files = loot_files("loot_from = \"all corpses\"\n");
    let mut sim = Sim::new(pace, spec);
    stranger_corpse(&mut sim, 2.0);
    let archer = sim.spawn_near(
        &MobSpec {
            style: super::world::Style::Missile,
            damage: (1, 3),
            interval: 2.0,
            aggro_range: 30.0,
            speed: 0.0,
            wander: 0.0,
            ..drudge().named("Tusker Archer", None)
        },
        -15.0,
        0.0,
    );
    sim.run_for(0.5);
    sim.switch(F::Loot, true);
    // A minute of arrows, Auto-Combat off: only the blows tell.
    sim.run_for(60.0);
    let early = sim.sent_at.iter().any(|(_, l)| l.starts_with("use 0x"));
    sim.check(
        "nothing is opened while the archer shoots",
        !early,
        sim.log_tail(8),
    );
    let now = sim.now();
    sim.world
        .killed_by_other(&mut sim.run, archer, "Stranger", now);
    let dead = sim.now();
    sim.run_until(60.0, |s| s.metrics.kept_from_containers >= 1);
    let opened = sim
        .sent_at
        .iter()
        .find(|(_, l)| l.starts_with("use 0x"))
        .map(|(t, _)| *t);
    sim.check(
        "the corpse is looted once the archer is dead",
        sim.metrics.kept_from_containers >= 1 && opened.is_some_and(|t| t > dead),
        format!(
            "opened at {opened:?}, archer dead at {dead:.1}: {}",
            sim.log_tail(8)
        ),
    );
    sim.finish()
}
