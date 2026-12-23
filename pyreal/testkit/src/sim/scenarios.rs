//! The scenarios: one or more for every bot feature and every activity, each asserting outcomes.
//! A scenario whose `gap` is set fails on today's engine for the inventory rows it names; the
//! lane that closes them clears the gap.

use pyreal_client_model::Request;
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::Package;
use pyreal_primitives::num::math;
use pyreal_rules::weenie::{bitfield, item_type};

use super::scenario::{Activity, Pace, Scenario};
use super::world::{damage, Drop, MobKind, MobSpec};
use super::{Net, Report, Room, Sim, Spec, Who};
use crate::plugins::{PluginRun, ScriptedObject, ScriptedVendor, SCRIPTED_PLAYER};

use Activity as A;
use BotFeature as F;

/// Every scenario.
pub const ALL: &[Scenario] = &[
    // Auto-Combat
    Scenario {
        name: "drudges-melee",
        about: "A swordsman clears a camp of six drudges that fight back: every one dies by its hand, it lives, and no fight stalls 10 s.",
        features: &[F::Combat],
        activities: &[],
        rows: &["combatmanager:1", "combatmanager:47", "combatparts:7"],
        gap: None,
        run: drudges_melee,
    },
    Scenario {
        name: "poor-network-fight",
        about: "The same camp over a slow, uneven line that loses one answer in fifty: every drudge still dies and no fight stalls 15 s.",
        features: &[F::Combat, F::Vitals],
        activities: &[A::AutoHeal],
        rows: &["combatparts:7", "combatparts:10"],
        gap: None,
        run: poor_network_fight,
    },
    Scenario {
        name: "ghost-is-left-quickly",
        about: "A monster the client sees but the server ignores stands nearest: it is left within 10 s of the first swing, and the real drudge beyond it dies.",
        features: &[F::Combat],
        activities: &[],
        rows: &["combatparts:25", "combatmanager:63"],
        gap: None,
        run: ghost_is_left_quickly,
    },
    Scenario {
        name: "monster-on-another-floor",
        about: "In a dungeon a drudge stands on the floor above: it is never attacked (the server would answer target not acquired), and the drudge on the character's floor dies. A caster on a ramp 3 m below a drudge bolting it fights that drudge.",
        features: &[F::Combat],
        activities: &[],
        rows: &["combatmanager:67", "nav:375"],
        gap: None,
        run: monster_on_another_floor,
    },
    Scenario {
        name: "bow-wields-its-arrows",
        about: "An archer holds a bow with its arrows still in the pack: it wields them and kills the drudges.",
        features: &[F::Combat],
        activities: &[],
        rows: &["combatmanager:132", "combatmanager:133", "combatmanager:186"],
        gap: None,
        run: bow_wields_its_arrows,
    },
    Scenario {
        name: "player-takes-the-controls",
        about: "The player moves the character for 6 s in the middle of a fight: the engine holds while they do and fights on after.",
        features: &[F::Combat],
        activities: &[],
        rows: &["session:57"],
        gap: None,
        run: player_takes_the_controls,
    },
    // Auto-Heal
    Scenario {
        name: "heal-kit-under-fire",
        about: "A hard-hitting mosswart wears the character down while it fights: a healing kit starts within 2 s of health crossing the line and lands within 5 s, and it never dies.",
        features: &[F::Vitals, F::Combat],
        activities: &[A::AutoHeal],
        rows: &["buffheal:37"],
        gap: None,
        run: heal_kit_under_fire,
    },
    Scenario {
        name: "failed-kits-are-used-again",
        about: "A healer of middling skill fails kits under heavy blows, as the game says: it goes on using the kit and never says nothing can restore health while one is in the pack.",
        features: &[F::Vitals],
        activities: &[A::AutoHeal],
        rows: &["buffheal:37"],
        gap: None,
        run: failed_kits_are_used_again,
    },
    Scenario {
        name: "potions-without-healing",
        about: "A character without the Healing skill drinks its health potions under fire and lives.",
        features: &[F::Vitals],
        activities: &[A::AutoHeal],
        rows: &[],
        gap: None,
        run: potions_without_healing,
    },
    Scenario {
        name: "heal-spells-through-fizzles",
        about: "A Life mage of modest skill casts Heal Self through its fizzles: heals land, and the fizzles never set the spell aside.",
        features: &[F::Vitals],
        activities: &[A::AutoHeal],
        rows: &["buffheal:154"],
        gap: None,
        run: heal_spells_through_fizzles,
    },
    Scenario {
        name: "no-step-back-from-a-fight",
        about: "A brute takes health down fast: the fight goes on where the fighter stands, with no step back, as in RynthAi.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: no_step_back_from_a_fight,
    },
    // Auto-Buff
    Scenario {
        name: "self-buff-round",
        about: "A creature mage buffs itself, its buffs wear off after two minutes, and each is on again within a minute.",
        features: &[F::SelfBuff],
        activities: &[A::AutoBuff],
        rows: &[],
        gap: None,
        run: self_buff_round,
    },
    Scenario {
        name: "armor-banes-cast-on-oneself",
        about: "A mage in an Unenchantable Covenant breastplate and leather leggings: Impenetrability and Piercing Bane are cast on oneself, once each, and land on the leggings; nothing is cast at the breastplate and nothing is refused.",
        features: &[F::SelfBuff],
        activities: &[A::AutoBuff],
        rows: &[],
        gap: None,
        run: armor_banes_cast_on_oneself,
    },
    Scenario {
        name: "buffs-go-in-the-fight",
        about: "Buffs end in the middle of a fight with drudges and health stays over Heal At: the buffs due are cast in the fight, as RynthAi's BuffsWaitForFight holds them only under Heal At, and the drudges still die.",
        features: &[F::SelfBuff, F::Combat],
        activities: &[A::AutoBuff],
        rows: &["buffheal:132"],
        gap: None,
        run: buffs_go_in_the_fight,
    },
    // Auto-Loot
    Scenario {
        name: "loot-own-kills-only",
        about: "The character's kills are looted by the profile; a stranger's kill beside them, \"Killed by\" the stranger, is left alone.",
        features: &[F::Loot, F::Combat],
        activities: &[A::AutoLoot],
        rows: &["loot:19", "loot:118"],
        gap: None,
        run: loot_own_kills_only,
    },
    Scenario {
        name: "fellowship-kills-are-looted",
        about: "With fellowship kills allowed, a fellow's kill beside the character is looted too.",
        features: &[F::Loot],
        activities: &[A::AutoLoot],
        rows: &["loot:18", "loot:23"],
        gap: None,
        run: fellowship_kills_are_looted,
    },
    Scenario {
        name: "rares-are-kept",
        about: "A rare worth little drops: it is kept ahead of the loot profile.",
        features: &[F::Loot, F::Combat],
        activities: &[A::AutoLoot],
        rows: &["loot:103", "loot:180", "loot:667"],
        gap: None,
        run: rares_are_kept,
    },
    Scenario {
        name: "unknown-scrolls-are-read",
        about: "A scroll of a spell the character doesn't know drops: it is looted to be read.",
        features: &[F::Loot, F::Combat],
        activities: &[A::AutoLoot],
        rows: &["loot:338", "loot:339", "loot:352"],
        gap: None,
        run: unknown_scrolls_are_read,
    },
    Scenario {
        name: "full-pack-stops-looting-not-the-run",
        about: "The pack fills while Auto-Sell is off: looting stops with a line, and the fight goes on.",
        features: &[F::Loot, F::Combat],
        activities: &[A::AutoLoot],
        rows: &["session:94"],
        gap: None,
        run: full_pack_stops_looting_not_the_run,
    },
    // Auto-Sell
    Scenario {
        name: "vendor-trip",
        about: "With a full pack the character walks to the vendor, sells what the profile sells, keeps what it keeps, and walks back.",
        features: &[F::VendorTrip, F::Loot],
        activities: &[A::AutoSell],
        rows: &["loot:677", "loot:793"],
        gap: None,
        run: vendor_trip,
    },
    Scenario {
        name: "never-sells-a-rare",
        about: "The profile would sell a rare, a tinkered sword and an imbued ring by their value: none of them is sold.",
        features: &[F::VendorTrip],
        activities: &[A::AutoSell],
        rows: &["loot:741", "loot:745", "loot:746", "loot:714"],
        gap: None,
        run: never_sells_a_rare,
    },
    // Follow and Assist, several clients
    Scenario {
        name: "follow-the-leader",
        about: "A follower on the same machine keeps within 6 m of a leader that walks off twice.",
        features: &[F::Follow],
        activities: &[A::FollowAndAssist],
        rows: &["nav:62"],
        gap: None,
        run: follow_the_leader,
    },
    Scenario {
        name: "four-clients",
        about: "Four clients on one machine each hear the other three on the Clients list.",
        features: &[F::MultiClient],
        activities: &[],
        rows: &[],
        gap: None,
        run: four_clients,
    },
    // Metas
    Scenario {
        name: "repeating-commands-keep-their-own-meaning",
        about: "Repeating commands is not a meta's switch: turning it on starts no meta, and turning it off leaves a meta that is on running.",
        features: &[F::Macros],
        activities: &[A::Metas],
        rows: &[],
        gap: None,
        run: super::scenarios_metas::repeating_commands_keep_their_own_meaning,
    },
    Scenario {
        name: "metas-skip-disabled-rules",
        about: "A meta's rule marked disabled never runs, and the rule after it does.",
        features: &[],
        activities: &[A::Metas],
        rows: &["session:213"],
        gap: None,
        run: metas_skip_disabled_rules,
    },
    Scenario {
        name: "metas-keep-vt-lines-off-chat",
        about: "A meta's /vt and /ra lines are handled or dropped, never sent to the server as chat.",
        features: &[],
        activities: &[A::Metas],
        rows: &["session:191", "session:297"],
        gap: None,
        run: metas_keep_vt_lines_off_chat,
    },
    // Hunting
    Scenario {
        name: "hunt-a-route",
        about: "A route of four points is walked lap after lap, and the drudges on the way are fought.",
        features: &[F::CombatRoute, F::Combat],
        activities: &[],
        rows: &["nav:1", "nav:14", "nav:50", "nav:511"],
        gap: None,
        run: hunt_a_route,
    },
    Scenario {
        name: "patrol-covers-every-room",
        about: "A patrol of a five-room dungeon walks into every room and kills the guard in the far one.",
        features: &[F::CombatRoam, F::Combat],
        activities: &[],
        rows: &["nav:253", "nav:499", "nav:160"],
        gap: None,
        run: patrol_covers_every_room,
    },
    // Keep Hunting While I Am Away and death recovery
    Scenario {
        name: "death-recovery-walks-back",
        about: "Killed by a brute while away, the character comes back at the lifestone with vitae, walks back and takes its items from its corpse.",
        features: &[F::CombatUnattended, F::Combat],
        activities: &[A::KeepHunting, A::DeathRecovery],
        rows: &["loot:634", "session:66"],
        gap: None,
        run: death_recovery_walks_back,
    },
    Scenario {
        name: "dead-character-holds",
        about: "From the character's death until 5 s after it is out of portal space, automation sends nothing.",
        features: &[F::Combat, F::SelfBuff],
        activities: &[A::DeathRecovery],
        rows: &["session:68", "session:66"],
        gap: None,
        run: dead_character_holds,
    },
    Scenario {
        name: "keep-hunting-hour",
        about: "An hour away over a drudge camp that keeps coming back: the run never stops, kills keep coming, and no fight stalls 10 s.",
        features: &[F::CombatUnattended, F::Combat, F::Loot, F::Vitals],
        activities: &[A::KeepHunting, A::AutoLoot, A::AutoHeal],
        rows: &["session:3", "session:26"],
        gap: None,
        run: keep_hunting_hour,
    },
    Scenario {
        name: "keep-hunting-8h-soak",
        about: "Eight hours away over the same camp, which finishes in minutes: the run never stops and kills keep coming.",
        features: &[F::CombatUnattended, F::Combat, F::Loot, F::Vitals],
        activities: &[A::KeepHunting],
        rows: &[],
        gap: None,
        run: keep_hunting_8h_soak,
    },
];

/// The scenarios too long for the test tier, run with `cargo xtask sim`.
pub const SLOW: &[&str] = &["keep-hunting-8h-soak"];

// Items
// -------------------------------------------------------------------------------------------------

/// The equip masks: a melee weapon, a held caster, a missile launcher, ammunition.
const MELEE: u32 = 0x0010_0000;
const HELD: u32 = 0x0100_0000;
const LAUNCHER: u32 = 0x0040_0000;
const AMMO: u32 = 0x0080_0000;

const SWORD: u32 = 0x5000_0301;
const WAND: u32 = 0x5000_0302;
const BOW: u32 = 0x5000_0303;
const ARROWS: u32 = 0x5000_0304;
const KIT: u32 = 0x5000_0201;
const POTIONS: u32 = 0x5000_0202;

/// Metres to map units.
const UNIT: f64 = 1.0 / 240.0;

fn sword() -> ScriptedObject {
    ScriptedObject {
        id: SWORD,
        name: "Jagged Sword".into(),
        obj_type: item_type::MELEE_WEAPON,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(MELEE),
        worn: true,
        value: 50,
        ..ScriptedObject::default()
    }
}

fn wand() -> ScriptedObject {
    ScriptedObject {
        id: WAND,
        name: "Bone Wand".into(),
        obj_type: item_type::CASTER,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(HELD),
        worn: true,
        value: 50,
        ..ScriptedObject::default()
    }
}

/// A healing kit: Healing bonus 40, its heal modifier 1.0.
fn kit() -> ScriptedObject {
    ScriptedObject {
        id: KIT,
        name: "Gifted Healing Kit".into(),
        obj_type: item_type::MISC,
        bitfield: bitfield::HEALER,
        container: Some(SCRIPTED_PLAYER),
        ints: vec![(89, 2), (90, 40)],
        floats: vec![(0x64, 1.0)],
        value: 120,
        useability: Some(0x0008 | (0x0022 << 16)),
        target_type: Some(item_type::CREATURE),
        ..ScriptedObject::default()
    }
}

fn potions(n: u16) -> ScriptedObject {
    ScriptedObject {
        id: POTIONS,
        name: "Health Potion".into(),
        obj_type: item_type::FOOD,
        container: Some(SCRIPTED_PLAYER),
        ints: vec![(89, 2), (90, 60)],
        stack: Some(n),
        value: 20,
        useability: Some(0x0002),
        ..ScriptedObject::default()
    }
}

/// A trinket worth `value`, for a monster's drops.
fn junk(name: &str, value: u32) -> ScriptedObject {
    ScriptedObject {
        name: name.into(),
        obj_type: item_type::MISC,
        value,
        burden: Some(10),
        ..ScriptedObject::default()
    }
}

/// An item in the pack, with object id `id`.
fn carried(id: u32, name: &str, value: u32, obj_type: u32) -> ScriptedObject {
    ScriptedObject {
        id,
        name: name.into(),
        obj_type,
        container: Some(SCRIPTED_PLAYER),
        value,
        class: id & 0xFFFF,
        burden: Some(50),
        ..ScriptedObject::default()
    }
}

/// A version-1 loot profile: value at least 1,000 sold, at least 100 kept.
fn profile() -> String {
    let rule = |name: &str, action: i32, ty: i32, lines: &[&str]| {
        let body: String = lines.iter().map(|l| format!("{l}\r\n")).collect();
        format!("{name}\r\n\r\n0;{action};{ty}\r\n{}\r\n{body}", body.len())
    };
    format!(
        "UTL\r\n1\r\n2\r\n{}{}",
        rule("Sell", 3, 3, &["1000", "19"]),
        rule("Valuable", 1, 3, &["100", "19"]),
    )
}

/// The loot profile's files.
fn loot_files() -> Vec<(String, String)> {
    vec![
        ("auto-loot.toml".into(), "profile = \"Loot.utl\"\n".into()),
        ("Loot.utl".into(), profile()),
    ]
}

/// A fighter: Heavy Weapons 250, defences 200, Healing 400.
fn fighter(name: &str) -> Spec {
    let mut spec = Spec::new(name);
    for (s, v) in [
        ("Heavy Weapons", 250.0),
        ("Melee Defense", 200.0),
        ("Missile Defense", 150.0),
        ("Magic Defense", 150.0),
        ("Healing", 400.0),
    ] {
        spec.me.skills.insert(s.to_owned(), v);
    }
    spec.objects.push(sword());
    spec
}

/// A mage with a wand: Creature, Life, War and Item Magic at `level`.
fn mage(name: &str, level: f64) -> Spec {
    let mut spec = Spec::new(name);
    for s in [
        "Creature Enchantment",
        "Life Magic",
        "War Magic",
        "Item Enchantment",
        "Magic Defense",
    ] {
        spec.me.skills.insert(s.to_owned(), level);
    }
    spec.me.skills.insert("Melee Defense".into(), 150.0);
    spec.objects.push(wand());
    spec
}

/// A drudge that drops a mote half the time.
fn drudge() -> MobSpec {
    MobSpec {
        drops: vec![Drop {
            chance: 0.5,
            item: junk("Pyreal Mote", 200),
        }],
        ..MobSpec::drudge()
    }
}

/// A ring of `n` monsters of `spec` round the character, `r` metres off.
fn ring(sim: &mut Sim, spec: &MobSpec, n: usize, r: f64) -> Vec<u32> {
    (0..n)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            sim.spawn_near(spec, math::cos(a) * r, math::sin(a) * r)
        })
        .collect()
}

/// The requests sent so far whose line starts with `prefix`.
fn count(sim: &Sim, prefix: &str) -> usize {
    sim.sent_at
        .iter()
        .filter(|(_, l)| l.starts_with(prefix))
        .count()
}

/// The objects sold to vendors so far.
fn sold(sim: &Sim) -> Vec<u32> {
    sim.run
        .requests()
        .iter()
        .filter_map(|r| match r {
            Request::VendorSell(m) => Some(m.items.iter().map(|i| i.iid.0).collect::<Vec<_>>()),
            _ => None,
        })
        .flatten()
        .collect()
}

/// A plugin of `main.lua` with `permissions`.
fn plugin(id: &str, main: &str, permissions: &str) -> Package {
    let manifest = format!(
        "id = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\napi = \"0.7\"\n[permissions]\n{permissions}"
    );
    Package {
        origin: id.into(),
        files: [
            ("plugin.toml".to_owned(), manifest.into_bytes()),
            ("main.lua".to_owned(), main.as_bytes().to_vec()),
        ]
        .into(),
    }
}

/// A plugin running the Metaf meta `af`, started at login, driving the engine.
fn meta_plugin(af: &str) -> Package {
    let main = format!(
        "local meta = require(\"dereth.meta\")\n\
         local m = meta.load_met([==[{af}]==], {{ engine = automation.engine() }})\n\
         on(\"session.login\", function() m:start() end)\n"
    );
    plugin("sim.meta", &main, "\"auto.buff\" = \"buffs\"\n")
}

// Auto-Combat
// -------------------------------------------------------------------------------------------------

fn drudges_melee(pace: &Pace) -> Report {
    let mut sim = Sim::new(pace, fighter("drudges-melee"));
    let ids = ring(&mut sim, &drudge(), 6, 14.0);
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    let all_dead = sim.run_until(300.0, |s| {
        ids.iter().all(|id| !s.world.mobs.contains_key(id))
    });
    let left = sim.world.alive().count();
    sim.check(
        "every drudge dies",
        all_dead,
        format!("{left} left: {}", sim.log_tail(8)),
    );
    let deaths = sim.metrics.deaths;
    sim.check(
        "the character lives",
        deaths == 0,
        format!("{deaths} deaths"),
    );
    let stall = sim.metrics.longest_stall;
    sim.check(
        "no fight stalls 10 s",
        stall < 10.0,
        format!("{stall:.1} s from {:.1}", sim.metrics.longest_stall_at),
    );
    let kills = sim.metrics.kills;
    sim.check(
        "all six kills are the character's",
        kills == 6,
        format!("{kills}"),
    );
    sim.finish()
}

fn poor_network_fight(pace: &Pace) -> Report {
    let mut spec = fighter("poor-network-fight");
    spec.net = Net::POOR;
    spec.objects.push(kit());
    let mut sim = Sim::new(pace, spec);
    let ids = ring(&mut sim, &drudge(), 6, 14.0);
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.switch(F::Vitals, true);
    let all_dead = sim.run_until(400.0, |s| {
        ids.iter().all(|id| !s.world.mobs.contains_key(id))
    });
    let left = sim.world.alive().count();
    sim.check(
        "every drudge dies",
        all_dead,
        format!("{left} left: {}", sim.log_tail(8)),
    );
    let deaths = sim.metrics.deaths;
    sim.check(
        "the character lives",
        deaths == 0,
        format!("{deaths} deaths"),
    );
    let stall = sim.metrics.longest_stall;
    sim.check(
        "no fight stalls 15 s",
        stall < 15.0,
        format!("{stall:.1} s from {:.1}", sim.metrics.longest_stall_at),
    );
    sim.finish()
}

/// When the client first attacked `id`, if it did.
fn first_attack(sim: &Sim, id: u32) -> Option<f64> {
    let tail = format!("{id:#x}");
    sim.sent_at
        .iter()
        .find(|(_, l)| l.contains("attack") && l.contains(&tail))
        .map(|(t, _)| *t)
}

fn ghost_is_left_quickly(pace: &Pace) -> Report {
    let mut sim = Sim::new(pace, fighter("ghost-is-left-quickly"));
    let ghost = sim.spawn_near(
        &MobSpec {
            kind: MobKind::Ghost,
            ..drudge()
        },
        4.0,
        0.0,
    );
    let real = sim.spawn_near(
        &MobSpec {
            aggro_range: 0.0,
            ..drudge()
        },
        0.0,
        15.0,
    );
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.run_until(120.0, |s| !s.world.mobs.contains_key(&real));
    let first = first_attack(&sim, ghost);
    let moved_on = first_attack(&sim, real);
    sim.check("the ghost was swung at", first.is_some(), sim.log_tail(6));
    let took = match (first, moved_on) {
        (Some(a), Some(b)) => b - a,
        _ => f64::INFINITY,
    };
    sim.check(
        "the ghost is left within 10 s of the first swing",
        took <= 10.0,
        format!("{took:.1} s: {}", sim.log_tail(6)),
    );
    let dead = !sim.world.mobs.contains_key(&real);
    sim.check("the real drudge dies", dead, sim.log_tail(6));
    sim.finish()
}

fn monster_on_another_floor(pace: &Pace) -> Report {
    use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};
    // A dungeon cell: indoors, a monster 2.5 m above or below stands on another floor.
    let at = |x: f32, y: f32, z: f32| {
        Position::new(
            CellId(0x01E3_0100),
            Frame::new(Vec3::new(x, y, z), Quat::IDENTITY),
        )
    };
    let mut spec = fighter("monster-on-another-floor");
    spec.start = Some(at(20.0, -20.0, 0.0));
    let mut sim = Sim::new(pace, spec);
    // The floor above is another cell.
    let mut upstairs = at(20.0, -17.0, 0.0);
    upstairs.cell = CellId(0x01E3_0101);
    let above = sim.world.spawn_mob_at(
        &mut sim.run,
        &MobSpec {
            z: 6.0,
            aggro_range: 0.0,
            ..drudge()
        },
        upstairs,
    );
    let level = sim.world.spawn_mob_at(
        &mut sim.run,
        &MobSpec {
            aggro_range: 0.0,
            ..drudge()
        },
        at(30.0, -20.0, 0.0),
    );
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.run_until(120.0, |s| !s.world.mobs.contains_key(&level));
    let tail = format!("{above:#x}");
    let at_above: Vec<f64> = sim
        .sent_at
        .iter()
        .filter(|(_, l)| l.contains("attack") && l.ends_with(&tail))
        .map(|(t, _)| *t)
        .collect();
    let spread = at_above
        .last()
        .zip(at_above.first())
        .map_or(0.0, |(b, a)| b - a);
    sim.check(
        "the drudge above is left within 3 s of the server's first refusal",
        spread <= 3.0,
        format!("{spread:.1} s"),
    );
    sim.check(
        "the drudge above is never attacked",
        at_above.is_empty(),
        format!("{} attacks: {}", at_above.len(), sim.log_tail(6)),
    );
    let dead = !sim.world.mobs.contains_key(&level);
    sim.check(
        "the drudge on the character's floor dies",
        dead,
        sim.log_tail(6),
    );
    for c in caster_below_a_bolter(pace) {
        sim.metrics.checks.push(c);
    }
    sim.finish()
}

/// A caster on a ramp 3 m below a drudge in the next cell that bolts it: the caster fights it,
/// as a bolt reaches another floor. The checks it made.
fn caster_below_a_bolter(pace: &Pace) -> Vec<super::Check> {
    use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};
    let at = |cell: u32, x: f32, y: f32| {
        Position::new(
            CellId(cell),
            Frame::new(Vec3::new(x, y, 0.0), Quat::IDENTITY),
        )
    };
    let mut spec = mage("monster-on-another-floor-caster", 300.0);
    spec.start = Some(at(0x01E3_0100, 20.0, -20.0));
    let mut sim = Sim::new(pace, spec);
    let bolter = sim.world.spawn_mob_at(
        &mut sim.run,
        &MobSpec {
            z: 3.0,
            hp: 150,
            attack: 400.0,
            style: super::Style::Spell,
            damage: (2, 5),
            damage_type: damage::FIRE,
            wander: 0.0,
            ..drudge()
        },
        at(0x01E3_0101, 24.0, -20.0),
    );
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.run_until(120.0, |s| !s.world.mobs.contains_key(&bolter));
    let hits = sim.metrics.hits_taken;
    sim.check(
        "caster: the drudge above bolts it",
        hits > 0,
        sim.log_tail(6),
    );
    let tail = format!("{bolter:#x}");
    let casts = sim
        .sent_at
        .iter()
        .filter(|(_, l)| l.starts_with("cast ") && l.ends_with(&tail))
        .count();
    sim.check(
        "caster: it fights the drudge above",
        casts > 0,
        format!("no cast at it: {}", sim.log_tail(8)),
    );
    let dead = !sim.world.mobs.contains_key(&bolter);
    sim.check("caster: the drudge above dies", dead, sim.log_tail(6));
    sim.finish().metrics.checks
}

fn bow_wields_its_arrows(pace: &Pace) -> Report {
    let mut spec = Spec::new("bow-wields-its-arrows");
    spec.me.skills.insert("Missile Weapons".into(), 250.0);
    spec.me.skills.insert("Melee Defense".into(), 200.0);
    spec.me.blow = (20, 32, damage::PIERCE);
    spec.objects.push(ScriptedObject {
        id: BOW,
        name: "Yew Longbow".into(),
        obj_type: item_type::MISSILE_WEAPON,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(LAUNCHER),
        combat_use: Some(2),
        ammo_type: Some(1),
        worn: true,
        value: 80,
        ..ScriptedObject::default()
    });
    spec.objects.push(ScriptedObject {
        id: ARROWS,
        name: "Arrow".into(),
        obj_type: item_type::MISSILE_WEAPON,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(AMMO),
        combat_use: Some(3),
        ammo_type: Some(1),
        stack: Some(200),
        max_stack: Some(250),
        value: 200,
        ..ScriptedObject::default()
    });
    let mut sim = Sim::new(pace, spec);
    let ids = ring(&mut sim, &drudge(), 3, 20.0);
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.run_until(120.0, |s| {
        ids.iter().all(|id| !s.world.mobs.contains_key(id))
    });
    let wield = sim.world.wielded.contains_key(&ARROWS);
    sim.check("the arrows are wielded", wield, sim.log_tail(6));
    let kills = sim.metrics.kills;
    sim.check(
        "the drudges die",
        kills == 3,
        format!("{kills} kills: {}", sim.log_tail(6)),
    );
    sim.finish()
}

fn player_takes_the_controls(pace: &Pace) -> Report {
    let mut spec = fighter("player-takes-the-controls");
    spec.files
        .push(("auto-combat.toml".into(), super::kit::LAID_OUT_FOR.into()));
    let mut sim = Sim::new(pace, spec);
    let ids = ring(&mut sim, &drudge(), 4, 14.0);
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.run_for(15.0);
    let before = count(&sim, "melee_attack");
    sim.run.player_keeps_moving(true);
    sim.run_for(6.0);
    let during = count(&sim, "melee_attack") - before;
    sim.run.player_keeps_moving(false);
    sim.run_until(240.0, |s| {
        ids.iter().all(|id| !s.world.mobs.contains_key(id))
    });
    let held = sim.metrics.held;
    sim.check(
        "the engine held while the player moved",
        held >= 5.0,
        format!("{held:.1} s held"),
    );
    sim.check(
        "no attack went out while the player moved",
        during == 0,
        format!("{during} attacks"),
    );
    let kills = sim.metrics.kills;
    sim.check(
        "the fight went on after",
        kills == 4,
        format!("{kills} kills: {}", sim.log_tail(6)),
    );
    sim.finish()
}

// Auto-Heal
// -------------------------------------------------------------------------------------------------

/// A mosswart that hits hard and takes a while to kill.
fn brute() -> MobSpec {
    MobSpec {
        hp: 250,
        attack: 260.0,
        defense: 150.0,
        damage: (20, 35),
        damage_type: damage::BLUDGEON,
        interval: 2.5,
        regen: 0.0,
        ..MobSpec::drudge().named("Mudlurk Mosswart", Some(211))
    }
}

fn heal_kit_under_fire(pace: &Pace) -> Report {
    let mut spec = fighter("heal-kit-under-fire");
    spec.objects.push(kit());
    let mut sim = Sim::new(pace, spec);
    sim.spawn_near(&brute(), 6.0, 0.0);
    sim.run_for(0.5);
    sim.switch(F::Vitals, true);
    sim.switch(F::Combat, true);
    sim.run_until(240.0, |s| s.world.alive().count() == 0);
    let (worst, _) = sim.metrics.heal_latency();
    let (landed, _) = sim.metrics.heal_landed();
    let heals = sim.metrics.heal_latencies.len();
    sim.check(
        "health crossed the line at least once",
        heals > 0,
        "never under the line",
    );
    sim.check(
        "a heal starts within 2 s of the line",
        worst <= 2.0,
        format!("worst {worst:.2} s over {heals}"),
    );
    sim.check(
        "a heal lands within 5 s of the line",
        landed <= 5.0 && !sim.metrics.heal_landed.is_empty(),
        format!("worst {landed:.2} s over {}", sim.metrics.heal_landed.len()),
    );
    let deaths = sim.metrics.deaths;
    sim.check(
        "the character never dies",
        deaths == 0,
        format!("{deaths} deaths"),
    );
    sim.finish()
}

fn failed_kits_are_used_again(pace: &Pace) -> Report {
    let mut spec = fighter("failed-kits-are-used-again");
    spec.me.skills.insert("Healing".into(), 260.0);
    spec.objects.push(kit());
    let mut sim = Sim::new(pace, spec);
    sim.spawn_near(
        &MobSpec {
            hp: 2000,
            defense: 400.0,
            damage: (12, 20),
            ..brute()
        },
        3.0,
        0.0,
    );
    sim.run_for(0.5);
    sim.switch(F::Vitals, true);
    sim.run_for(90.0);
    let gave_up = sim
        .metrics
        .first("Nothing can restore health")
        .map(|l| l.at());
    sim.check(
        "never says nothing can restore health with a kit in the pack",
        gave_up.is_none(),
        format!("at {gave_up:?} s"),
    );
    let uses = count(&sim, &format!("use_with_target {KIT:#x}"));
    sim.check(
        "the kit is used again and again",
        uses >= 8,
        format!("{uses} uses"),
    );
    sim.finish()
}

fn potions_without_healing(pace: &Pace) -> Report {
    let mut spec = fighter("potions-without-healing");
    spec.me.skills.remove("Healing");
    spec.objects.push(potions(20));
    let mut sim = Sim::new(pace, spec);
    sim.spawn_near(&brute(), 6.0, 0.0);
    sim.run_for(0.5);
    sim.switch(F::Vitals, true);
    sim.switch(F::Combat, true);
    sim.run_until(240.0, |s| s.world.alive().count() == 0);
    let drunk = count(&sim, &format!("use {POTIONS:#x}"));
    sim.check(
        "potions are drunk",
        drunk >= 1,
        format!("{drunk}: {}", sim.log_tail(6)),
    );
    let deaths = sim.metrics.deaths;
    sim.check(
        "the character never dies",
        deaths == 0,
        format!("{deaths} deaths"),
    );
    sim.finish()
}

/// Heal Self I, Revitalize Self I and Stamina to Mana Self I as the game files them, Heal Self at
/// difficulty 150.
fn with_heal_spells(run: PluginRun) -> PluginRun {
    run.with_heal_spells(&[
        (15, 3, "Restores 40-60 points of the caster's Health.", 150),
        (
            1177,
            3,
            "Restores 40-60 points of the caster's Stamina.",
            50,
        ),
        (
            1676,
            4,
            "Drains one-half of the caster's Stamina and gives 75% of that to his/her Mana.",
            50,
        ),
    ])
}

fn heal_spells_through_fizzles(pace: &Pace) -> Report {
    let mut spec = mage("heal-spells-through-fizzles", 160.0);
    spec.prepare = Some(with_heal_spells);
    let mut sim = Sim::new(pace, spec);
    sim.spawn_near(
        &MobSpec {
            hp: 3000,
            defense: 500.0,
            damage: (8, 16),
            ..brute()
        },
        3.0,
        0.0,
    );
    sim.run_for(0.5);
    sim.switch(F::Vitals, true);
    // With Auto-Combat off Top Off HP holds in the fight too: at 60 the heals start where the
    // landing is measured.
    sim.client(Who::Me)
        .host()
        .set_automation_option(F::Vitals, "health_idle_below", "60");
    sim.run_for(150.0);
    let fizzles = sim.metrics.fizzles;
    let landed = sim.metrics.heal_landed.len();
    sim.check("some casts fizzled", fizzles > 0, "none fizzled");
    sim.check(
        "heals landed",
        landed >= 2,
        format!("{landed}: {}", sim.log_tail(6)),
    );
    let set_aside = sim.logged("Nothing can restore health");
    sim.check("the spell was never set aside", !set_aside, sim.log_tail(6));
    let deaths = sim.metrics.deaths;
    sim.check(
        "the character never dies",
        deaths == 0,
        format!("{deaths} deaths"),
    );
    sim.finish()
}

fn no_step_back_from_a_fight(pace: &Pace) -> Report {
    let mut spec = fighter("no-step-back-from-a-fight");
    spec.me.skills.insert("Melee Defense".into(), 50.0);
    let mut sim = Sim::new(pace, spec);
    sim.spawn_near(
        &MobSpec {
            damage: (40, 60),
            interval: 1.5,
            speed: 2.0,
            ..brute()
        },
        4.0,
        0.0,
    );
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.run_for(20.0);
    let before = count(&sim, "melee_attack");
    sim.run_for(40.0);
    let stepped = sim.logged("stepping back");
    sim.check("no step back is made", !stepped, sim.log_tail(8));
    let after = count(&sim, "melee_attack");
    sim.check(
        "the fight goes on while it lives",
        after > before || sim.metrics.deaths > 0,
        format!("{before} then {after} attacks: {}", sim.log_tail(8)),
    );
    sim.finish()
}

// Auto-Buff
// -------------------------------------------------------------------------------------------------

fn self_buff_round(pace: &Pace) -> Report {
    let mut spec = mage("self-buff-round", 300.0);
    spec.buff_secs = Some(120.0);
    let mut sim = Sim::new(pace, spec);
    sim.run_for(0.5);
    sim.switch(F::SelfBuff, true);
    sim.run_for(60.0);
    let first: Vec<u32> = sim.world.buffs.iter().map(|(s, _)| *s).collect();
    sim.check("buffs land", !first.is_empty(), sim.log_tail(8));
    sim.run_for(180.0);
    let now: Vec<u32> = sim.world.buffs.iter().map(|(s, _)| *s).collect();
    let missing: Vec<&u32> = first.iter().filter(|s| !now.contains(s)).collect();
    sim.check(
        "every buff that wore off is on again",
        missing.is_empty(),
        format!("{missing:?} not on: {}", sim.log_tail(8)),
    );
    sim.finish()
}

const COVENANT: u32 = 0x5000_0311;
const LEGGINGS: u32 = 0x5000_0312;
const ARMOR_SPELLS: [(u32, &str); 2] = [(0x0E31, "Impenetrability I"), (0x0E32, "Piercing Bane I")];

fn with_armor_spells(run: PluginRun) -> PluginRun {
    run.with_armor_spells(&ARMOR_SPELLS)
}

fn armor_banes_cast_on_oneself(pace: &Pace) -> Report {
    let mut spec = mage("armor-banes-cast-on-oneself", 300.0);
    spec.prepare = Some(with_armor_spells);
    spec.files = vec![(
        "auto-buff.toml".into(),
        "profile = \"Armor\"\n[[profiles]]\nname = \"Armor\"\nfamilies = [\"Impenetrability\", \"Piercing Bane\"]\n".into(),
    )];
    // The Covenant piece is Unenchantable (ResistMagic 9999) and takes no spell; the leggings do.
    spec.objects.push(ScriptedObject {
        id: COVENANT,
        name: "Covenant Breastplate".into(),
        obj_type: item_type::ARMOR,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(0x200),
        worn: true,
        ints: vec![(0x24, 9999)],
        ..ScriptedObject::default()
    });
    spec.objects.push(ScriptedObject {
        id: LEGGINGS,
        name: "Leather Leggings".into(),
        obj_type: item_type::ARMOR,
        bitfield: bitfield::ATTACKABLE,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(0x2000),
        worn: true,
        ..ScriptedObject::default()
    });
    let mut sim = Sim::new(pace, spec);
    sim.run_for(0.5);
    sim.switch(F::SelfBuff, true);
    sim.run_for(90.0);
    let me = format!("{SCRIPTED_PLAYER:#x}");
    for (id, name) in ARMOR_SPELLS {
        let casts: Vec<String> = sim
            .sent_at
            .iter()
            .filter(|(_, l)| l.starts_with(&format!("cast {id} ")))
            .map(|(_, l)| l.clone())
            .collect();
        sim.check(
            &format!("{name} is cast once, on oneself"),
            casts.len() == 1 && casts[0].ends_with(&me),
            format!("{casts:?}: {}", sim.log_tail(8)),
        );
    }
    let refused: Vec<String> = sim
        .metrics
        .log
        .iter()
        .filter(|l| l.text.contains("cannot be cast on") || l.text.contains("can't be cast on"))
        .map(|l| l.text.clone())
        .collect();
    sim.check(
        "nothing is refused",
        refused.is_empty(),
        format!("{refused:?}"),
    );
    let on = |id: u32| {
        sim.run
            .scripted_objects()
            .iter()
            .find(|o| o.id == id)
            .map_or(0, |o| o.spells.len())
    };
    sim.check(
        "the leggings carry both, the breastplate neither",
        on(LEGGINGS) == 2 && on(COVENANT) == 0,
        format!("{} and {}", on(LEGGINGS), on(COVENANT)),
    );
    sim.finish()
}

fn buffs_go_in_the_fight(pace: &Pace) -> Report {
    let mut spec = mage("buffs-go-in-the-fight", 300.0);
    spec.me.skills.insert("Heavy Weapons".into(), 250.0);
    spec.objects.push(ScriptedObject {
        worn: false,
        ..sword()
    });
    spec.buff_secs = Some(90.0);
    let mut sim = Sim::new(pace, spec);
    sim.run_for(0.5);
    sim.switch(F::SelfBuff, true);
    sim.run_for(60.0);
    // Buffs on; drudges come while they wear off.
    let ids = ring(
        &mut sim,
        &MobSpec {
            hp: 200,
            ..drudge()
        },
        4,
        8.0,
    );
    sim.switch(F::Combat, true);
    // Health stays over Heal At, so the buffs due go in the fight. The casts take some of the
    // fight's time, so the drudges are given four minutes.
    let mut casts_in_fight = 0;
    let mut seen = sim.sent_at.len();
    let on_me = format!(" {SCRIPTED_PLAYER:#x}");
    sim.run_until(240.0, |s| {
        let chasing = s.world.alive().any(|m| m.aggro);
        for (_, l) in &s.sent_at[seen..] {
            if chasing
                && l.starts_with("cast ")
                && (l.ends_with(&on_me) || l.split(' ').count() == 2)
            {
                casts_in_fight += 1;
            }
        }
        seen = s.sent_at.len();
        ids.iter().all(|id| !s.world.mobs.contains_key(id))
    });
    sim.check(
        "the buffs due are cast while a monster chases the character",
        casts_in_fight > 0,
        format!("{casts_in_fight} casts"),
    );
    let dead = ids
        .iter()
        .filter(|id| !sim.world.mobs.contains_key(id))
        .count();
    sim.check(
        "the drudges die within four minutes",
        dead == ids.len(),
        format!("{dead} of {}: {}", ids.len(), sim.log_tail(6)),
    );
    sim.finish()
}

// Auto-Loot
// -------------------------------------------------------------------------------------------------

/// A drudge that always drops `item` and never comes to the character.
fn carrying(item: ScriptedObject) -> MobSpec {
    MobSpec {
        drops: vec![Drop { chance: 1.0, item }],
        aggro_range: 0.0,
        ..MobSpec::drudge()
    }
}

fn loot_own_kills_only(pace: &Pace) -> Report {
    let mut spec = fighter("loot-own-kills-only");
    spec.files = loot_files();
    let mut sim = Sim::new(pace, spec);
    let rich = carrying(junk("Pyreal Mote", 300));
    let mine = ring(
        &mut sim,
        &MobSpec {
            aggro_range: 20.0,
            ..rich.clone()
        },
        3,
        10.0,
    );
    let theirs = sim.spawn_near(&rich, -6.0, -6.0);
    sim.run_for(0.5);
    let now = sim.now();
    sim.world
        .killed_by_other(&mut sim.run, theirs, "Stranger", now);
    sim.run_for(4.0);
    let corpse = sim
        .run
        .scripted_objects()
        .iter()
        .find(|o| o.strings.iter().any(|(_, s)| s == "Killed by Stranger."))
        .map(|o| o.id);
    sim.switch(F::Loot, true);
    sim.switch(F::Combat, true);
    sim.run_until(180.0, |s| {
        mine.iter().all(|id| !s.world.mobs.contains_key(id)) && s.metrics.kept >= 3
    });
    sim.run_for(20.0);
    let kept = sim.metrics.kept;
    sim.check(
        "the three motes of its own kills are kept",
        kept >= 3,
        format!("{kept}: {}", sim.log_tail(6)),
    );
    let opened =
        corpse.is_some_and(|c| sim.sent_at.iter().any(|(_, l)| l == &format!("use {c:#x}")));
    sim.check("the stranger's corpse is never opened", !opened, "opened");
    sim.finish()
}

fn fellowship_kills_are_looted(pace: &Pace) -> Report {
    let mut spec = fighter("fellowship-kills-are-looted");
    spec.files = loot_files();
    spec.files[0]
        .1
        .push_str("rynth_loot_from = \"fellowship\"\n");
    let mut sim = Sim::new(pace, spec);
    sim.fellowship("Hunters", &[(0x5000_2002, "Kaelis")]);
    let theirs = sim.spawn_near(&carrying(junk("Pyreal Mote", 300)), 6.0, 0.0);
    sim.run_for(0.5);
    let now = sim.now();
    sim.world
        .killed_by_other(&mut sim.run, theirs, "Kaelis", now);
    sim.switch(F::Loot, true);
    sim.run_for(60.0);
    let kept = sim.metrics.kept;
    sim.check(
        "the fellow's kill is looted",
        kept >= 1,
        format!("{kept}: {}", sim.log_tail(6)),
    );
    sim.finish()
}

fn rares_are_kept(pace: &Pace) -> Report {
    let mut spec = fighter("rares-are-kept");
    spec.files = loot_files();
    let mut sim = Sim::new(pace, spec);
    let rare = ScriptedObject {
        ints: vec![(17, 30_001)],
        icon_underlay: Some(0x0600_5B0C),
        ..junk("Pearl of Spirit Drinking", 10)
    };
    let id = sim.spawn_near(&carrying(rare), 6.0, 0.0);
    sim.run_for(0.5);
    sim.switch(F::Loot, true);
    sim.switch(F::Combat, true);
    sim.run_until(90.0, |s| !s.world.mobs.contains_key(&id));
    sim.run_for(30.0);
    let kept = sim.metrics.kept;
    sim.check(
        "the rare is kept",
        kept >= 1,
        format!("{kept}: {}", sim.log_tail(6)),
    );
    sim.finish()
}

/// A War spell the character doesn't know.
fn with_unknown_spell(run: PluginRun) -> PluginRun {
    run.with_spells(&[(3001, "Frost Bolt II", 1)], false)
}

fn unknown_scrolls_are_read(pace: &Pace) -> Report {
    let mut spec = fighter("unknown-scrolls-are-read");
    spec.files = loot_files();
    spec.me.skills.insert("War Magic".to_owned(), 100.0);
    spec.prepare = Some(with_unknown_spell);
    let mut sim = Sim::new(pace, spec);
    let scroll = ScriptedObject {
        obj_type: item_type::WRITABLE,
        spell_id: Some(3001),
        ..junk("Scroll of Frost Bolt II", 10)
    };
    let id = sim.spawn_near(&carrying(scroll), 6.0, 0.0);
    sim.run_for(0.5);
    sim.switch(F::Loot, true);
    sim.switch(F::Combat, true);
    sim.run_until(90.0, |s| !s.world.mobs.contains_key(&id));
    sim.run_for(30.0);
    let kept = sim.metrics.kept;
    sim.check(
        "the scroll is looted",
        kept >= 1,
        format!("{kept}: {}", sim.log_tail(6)),
    );
    sim.finish()
}

fn full_pack_stops_looting_not_the_run(pace: &Pace) -> Report {
    let mut spec = fighter("full-pack-stops-looting-not-the-run");
    spec.files = loot_files();
    for i in 0..99 {
        spec.objects
            .push(carried(0x5000_1000 + i, "Iron Ingot", 5, item_type::MISC));
    }
    let mut sim = Sim::new(pace, spec);
    let d = MobSpec {
        drops: vec![Drop {
            chance: 1.0,
            item: junk("Pyreal Mote", 300),
        }],
        ..MobSpec::drudge()
    };
    let ids = ring(&mut sim, &d, 6, 12.0);
    sim.run_for(0.5);
    sim.switch(F::Loot, true);
    sim.switch(F::Combat, true);
    sim.run_until(300.0, |s| {
        ids.iter().all(|id| !s.world.mobs.contains_key(id))
    });
    let stopped = sim
        .metrics
        .log
        .iter()
        .find(|l| l.kind == "stop")
        .map(|l| l.text.clone());
    sim.check(
        "the run doesn't stop",
        stopped.is_none(),
        stopped.unwrap_or_default(),
    );
    let kills = sim.metrics.kills;
    sim.check("every drudge dies", kills == 6, format!("{kills} kills"));
    sim.finish()
}

// Auto-Sell
// -------------------------------------------------------------------------------------------------

const VENDOR: u32 = 0x8000_0901;

fn vendor(off_ns: f64) -> ScriptedObject {
    ScriptedObject {
        id: VENDOR,
        name: "Thomas the Shopkeeper".into(),
        obj_type: item_type::CREATURE,
        place: Some((42.10 + off_ns, 33.60)),
        vendor: Some(ScriptedVendor {
            buys: u32::MAX,
            sell_rate: None,
            buy_rate: None,
            currency: None,
        }),
        ..ScriptedObject::default()
    }
}

/// A version-1 loot profile for selling: value at least 1,000 sold, 100 to 999 kept, so no Keep
/// rule overlaps the Sell rule (Auto-Sell keeps an item any Keep rule matches).
fn sell_profile() -> String {
    let body = |lines: &[&str]| {
        let b: String = lines.iter().map(|l| format!("{l}\r\n")).collect();
        format!("{}\r\n{b}", b.len())
    };
    format!(
        "UTL\r\n1\r\n2\r\nSell\r\n\r\n0;3;3\r\n{}Valuable\r\n\r\n0;1;3;2\r\n{}{}",
        body(&["1000", "19"]),
        body(&["100", "19"]),
        body(&["999", "19"]),
    )
}

fn sell_files() -> Vec<(String, String)> {
    vec![
        ("auto-loot.toml".into(), "profile = \"Loot.utl\"\n".into()),
        ("Loot.utl".into(), sell_profile()),
    ]
}

/// Pebbles worth 1 pyreal each, which no rule sells, up to 101 carried: the pack of 102 then has
/// Auto-Sell's 2 free slots or fewer, so the trip starts.
fn nearly_full(spec: &mut Spec) {
    let carried_now = spec
        .objects
        .iter()
        .filter(|o| o.container == Some(SCRIPTED_PLAYER))
        .count();
    for i in 0..101_usize.saturating_sub(carried_now) {
        let id = 0x5000_3000 + u32::try_from(i).unwrap_or(0);
        spec.objects.push(carried(id, "Pebble", 1, item_type::MISC));
    }
}

fn vendor_trip(pace: &Pace) -> Report {
    let mut spec = fighter("vendor-trip");
    spec.files = sell_files();
    spec.objects.push(vendor(0.05));
    spec.objects.push(carried(
        0x5000_0501,
        "Gold Bracelet",
        1500,
        item_type::JEWELRY,
    ));
    spec.objects.push(carried(
        0x5000_0502,
        "Silver Bracelet",
        1200,
        item_type::JEWELRY,
    ));
    spec.objects
        .push(carried(0x5000_0503, "Copper Ring", 300, item_type::JEWELRY));
    nearly_full(&mut spec);
    let mut sim = Sim::new(pace, spec);
    let start = sim.run.player_place().expect("a place");
    sim.run_for(0.5);
    sim.switch(F::VendorTrip, true);
    sim.run_until(120.0, |s| s.logged("Auto-Sell finished"));
    sim.run_for(30.0);
    let sold = sold(&sim);
    sim.check(
        "the two bracelets are sold",
        sold.contains(&0x5000_0501) && sold.contains(&0x5000_0502),
        format!("{sold:x?}: {}", sim.log_tail(6)),
    );
    sim.check(
        "the ring is kept",
        !sold.contains(&0x5000_0503),
        format!("{sold:x?}"),
    );
    let end = sim.run.player_place().expect("a place");
    let d = ((end.0 - start.0).powi(2) + (end.1 - start.1).powi(2)).sqrt() / UNIT;
    sim.check(
        "it walked back",
        d < 6.0,
        format!("{d:.1} m from where it began"),
    );
    sim.finish()
}

fn never_sells_a_rare(pace: &Pace) -> Report {
    let mut spec = fighter("never-sells-a-rare");
    spec.files = sell_files();
    spec.objects.push(vendor(0.05));
    spec.objects.push(ScriptedObject {
        ints: vec![(17, 30_001)],
        ..carried(
            0x5000_0511,
            "Pearl of Spirit Drinking",
            5000,
            item_type::GEM,
        )
    });
    spec.objects.push(ScriptedObject {
        ints: vec![(171, 3)],
        ..carried(
            0x5000_0512,
            "Tinkered Broadsword",
            4000,
            item_type::MELEE_WEAPON,
        )
    });
    spec.objects.push(ScriptedObject {
        ints: vec![(179, 1)],
        ..carried(0x5000_0513, "Imbued Ring", 3000, item_type::JEWELRY)
    });
    spec.objects.push(carried(
        0x5000_0514,
        "Gold Bracelet",
        1500,
        item_type::JEWELRY,
    ));
    nearly_full(&mut spec);
    let mut sim = Sim::new(pace, spec);
    sim.run_for(0.5);
    sim.switch(F::VendorTrip, true);
    sim.run_until(120.0, |s| s.logged("Auto-Sell finished"));
    let sold = sold(&sim);
    for (id, what) in [
        (0x5000_0511, "the rare"),
        (0x5000_0512, "the tinkered sword"),
        (0x5000_0513, "the imbued ring"),
    ] {
        sim.check(
            &format!("{what} is never sold"),
            !sold.contains(&id),
            format!("{sold:x?}"),
        );
    }
    sim.check(
        "the plain bracelet is sold",
        sold.contains(&0x5000_0514),
        format!("{sold:x?}: {}", sim.log_tail(6)),
    );
    sim.finish()
}

// Follow and several clients
// -------------------------------------------------------------------------------------------------

const LEADER: u32 = 0x5000_0A01;
const FOLLOWER: u32 = 0x5000_0A02;

fn follow_the_leader(pace: &Pace) -> Report {
    let mut spec = Spec::new("follow-the-leader");
    spec.bus = true;
    spec.player_id = FOLLOWER;
    spec.me.name = "Follower".into();
    spec.files = vec![("follow.toml".into(), "lead = false\nbuffs = []\n".into())];
    let mut sim = Sim::new(pace, spec);
    let leader = sim.add_peer(
        "Leader",
        LEADER,
        (42.10 + 25.0 * UNIT, 33.60),
        &[("follow.toml", "lead = true\nbuffs = []\n".into())],
    );
    sim.mirror(Who::Peer(leader), Who::Me, LEADER);
    sim.run_for(0.5);
    sim.switch(F::Follow, true);
    let apart = |s: &Sim| {
        let a = s.run.player_place().expect("a place");
        let b = s.peers[0].run.player_place().expect("a place");
        ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt() / UNIT
    };
    sim.run_for(12.0);
    let d = apart(&sim);
    sim.check(
        "caught up with the leader",
        d <= 6.0,
        format!("{d:.1} m apart: {}", sim.log_tail(4)),
    );
    for (n, e) in [(25.0, 30.0), (-10.0, 40.0)] {
        sim.peers[0].run.places_mut().player =
            pyreal_plugin_host::places::from_coords(42.10 + n * UNIT, 33.60 + e * UNIT, 0.0);
        sim.run_for(20.0);
        let d = apart(&sim);
        sim.check(
            "kept up as the leader walked off",
            d <= 6.0,
            format!("{d:.1} m apart"),
        );
    }
    sim.finish()
}

fn four_clients(pace: &Pace) -> Report {
    use pyreal_plugin_host::clients::{ClientRecord, Phase};
    let mut spec = Spec::new("four-clients");
    spec.bus = true;
    let mut sim = Sim::new(pace, spec);
    for (i, name) in ["Borin", "Kaelis", "Mira"].iter().enumerate() {
        let id = 0x5000_0B01 + u32::try_from(i).unwrap_or(0);
        sim.add_peer(name, id, (42.10, 33.60), &[]);
    }
    let record = |pid: u32, name: &str| ClientRecord {
        character: name.into(),
        world: "Leafcull".into(),
        world_slug: "custom-1".into(),
        address: "127.0.0.1:9000".into(),
        account: format!("acct-{pid}"),
        phase: Phase::InWorld,
        doing: "Playing".into(),
        ..ClientRecord::default()
    };
    sim.run.host().set_client_id(1);
    for (i, p) in sim.peers.iter_mut().enumerate() {
        p.run
            .host()
            .set_client_id(2 + u32::try_from(i).unwrap_or(0));
    }
    let names = ["Alba", "Borin", "Kaelis", "Mira"];
    sim.switch(F::MultiClient, true);
    sim.run_until(5.0, |s| {
        let r = record(1, names[0]);
        s.run.host().tell_clients(&r);
        for (i, p) in s.peers.iter_mut().enumerate() {
            let pid = 2 + u32::try_from(i).unwrap_or(0);
            let r = record(pid, names[i + 1]);
            p.run.host().tell_clients(&r);
        }
        false
    });
    let mut seen: Vec<String> = sim
        .run
        .host()
        .clients()
        .into_iter()
        .map(|r| r.character)
        .collect();
    seen.sort();
    sim.check(
        "this client hears the other three",
        seen == ["Borin", "Kaelis", "Mira"],
        format!("{seen:?}"),
    );
    let others: Vec<usize> = sim
        .peers
        .iter_mut()
        .map(|p| p.run.host().clients().len())
        .collect();
    sim.check(
        "each other client hears three",
        others.iter().all(|n| *n == 3),
        format!("{others:?}"),
    );
    sim.finish()
}

// Metas and repeating commands
// -------------------------------------------------------------------------------------------------

fn metas_skip_disabled_rules(pace: &Pace) -> Report {
    let mut spec = Spec::new("metas-skip-disabled-rules");
    spec.packages.push(meta_plugin(
        "STATE: {Default}\n\
         \t~~ @disabled\n\
         \tIF:\tAlways\n\
         \t\tDO:\tChat {/say a disabled rule ran}\n\
         \tIF:\tSecsInStateGE 2\n\
         \t\tDO:\tChat {/say an enabled rule ran}\n",
    ));
    let mut sim = Sim::new(pace, spec);
    sim.run_for(10.0);
    let lines: Vec<String> = sim
        .sent_at
        .iter()
        .map(|(_, l)| l.clone())
        .filter(|l| l.starts_with("say "))
        .collect();
    sim.check(
        "the enabled rule runs",
        lines.iter().any(|l| l.contains("an enabled rule")),
        format!(
            "{lines:?}: {:?} {:?}",
            sim.run.console("sim.meta"),
            sim.run.printed()
        ),
    );
    sim.check(
        "the disabled rule never runs",
        !lines.iter().any(|l| l.contains("a disabled rule")),
        format!("{lines:?}"),
    );
    sim.finish()
}

fn metas_keep_vt_lines_off_chat(pace: &Pace) -> Report {
    let mut spec = Spec::new("metas-keep-vt-lines-off-chat");
    spec.packages.push(meta_plugin(
        "STATE: {Default}\n\
         \tIF:\tAlways\n\
         \t\tDO:\tDoAll\n\
         \t\t\tChat {/vt opt set enablebuffing true}\n\
         \t\t\tChat {/ra loot on}\n\
         \t\t\tSetState {Done}\n\
         STATE: {Done}\n\
         \tIF:\tNever\n\
         \t\tDO:\tChat {/say never}\n",
    ));
    let mut sim = Sim::new(pace, spec);
    sim.run_for(5.0);
    let leaked: Vec<String> = sim
        .sent_at
        .iter()
        .map(|(_, l)| l.clone())
        .filter(|l| l.contains("/vt") || l.contains("/ra") || l.contains("opt set"))
        .collect();
    let buffing = sim
        .run
        .host()
        .automation()
        .is_some_and(|n| n.engine.is_on(F::SelfBuff));
    sim.check(
        "the meta's /vt opt set switched Auto-Buff on",
        buffing,
        format!("{:?}", sim.run.printed()),
    );
    let dropped = sim
        .run
        .console("sim.meta")
        .iter()
        .any(|l| l == "/ra loot on: no corpse or chest is open.");
    sim.check(
        "the /ra line was answered with a line, not sent",
        dropped,
        format!("{:?}", sim.run.console("sim.meta")),
    );
    sim.check(
        "no /vt or /ra line reaches the server",
        leaked.is_empty(),
        format!("{leaked:?}"),
    );
    sim.finish()
}

// Hunting
// -------------------------------------------------------------------------------------------------

/// A route file of `points` (each `(ns, ew)`), of VTank's `kind` (1 circular).
fn nav(kind: u32, points: &[(f64, f64)]) -> String {
    let mut out = format!("uTank2 NAV 1.2\n{kind}\n{}\n", points.len());
    for (ns, ew) in points {
        out.push_str(&format!("0\n{ew}\n{ns}\n0\n0\n"));
    }
    out
}

fn hunt_a_route(pace: &Pace) -> Report {
    use pyreal_plugin_host::automation::hunt::WhereToHunt;
    let here = (42.10, 33.60);
    let step = 0.1;
    let square = [
        (here.0, here.1 + step),
        (here.0 + step, here.1 + step),
        (here.0 + step, here.1 - step),
        (here.0, here.1 - step),
    ];
    let mut spec = fighter("hunt-a-route");
    spec.files = vec![("routes/Square.nav".into(), nav(1, &square))];
    let mut sim = Sim::new(pace, spec);
    let on_the_way = MobSpec {
        aggro_range: 12.0,
        wander: 0.0,
        ..drudge()
    };
    let a = sim.spawn_near(&on_the_way, 28.0, 24.0);
    let b = sim.spawn_near(&on_the_way, 12.0, -28.0);
    sim.run.host().set_where_to_hunt(WhereToHunt {
        route: Some("Square.nav".into()),
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.switch(F::CombatRoute, true);
    let mut reached = [false; 4];
    sim.run_until(400.0, |s| {
        if let Some((ns, ew, _)) = s.run.player_place() {
            for (i, p) in square.iter().enumerate() {
                if ((ns - p.0).powi(2) + (ew - p.1).powi(2)).sqrt() / UNIT <= 4.0 {
                    reached[i] = true;
                }
            }
        }
        reached.iter().all(|r| *r)
            && !s.world.mobs.contains_key(&a)
            && !s.world.mobs.contains_key(&b)
    });
    sim.check(
        "every point is reached",
        reached.iter().all(|r| *r),
        format!("{reached:?}: {}", sim.log_tail(6)),
    );
    let kills = sim.metrics.kills;
    sim.check(
        "both drudges on the way die",
        kills == 2,
        format!("{kills}"),
    );
    sim.finish()
}

fn patrol_covers_every_room(pace: &Pace) -> Report {
    use pyreal_plugin_host::automation::hunt::WhereToHunt;
    use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};
    let at = |i: u32| {
        Position::new(
            CellId(0x01E3_0100 + i),
            Frame::new(
                Vec3::new(
                    20.0 + 20.0 * f32::from(u16::try_from(i).unwrap_or(0)),
                    -20.0,
                    0.0,
                ),
                Quat::IDENTITY,
            ),
        )
    };
    let centres: Vec<Position> = (0..5).map(at).collect();
    let mut spec = fighter("patrol-covers-every-room");
    spec.start = Some(centres[2]);
    spec.rooms = centres
        .iter()
        .enumerate()
        .map(|(i, c)| Room {
            name: format!("room {}", i + 1),
            centre: *c,
            radius: 3.5,
        })
        .collect();
    let mut sim = Sim::new(pace, spec);
    let rooms = (0..5_u32)
        .map(|i| pyreal_navigation::Room {
            centre: at(i),
            cells: vec![CellId(0x01E3_0100 + i)],
            area: 100.0,
            rise: 0.0,
            neighbours: [i.checked_sub(1), (i < 4).then_some(i + 1)]
                .into_iter()
                .flatten()
                .collect(),
        })
        .collect();
    sim.run
        .scripted_rooms(Ok(pyreal_navigation::RoomGraph { rooms, start: 2 }));
    let guard = MobSpec {
        aggro_range: 6.0,
        wander: 0.0,
        ..drudge()
    };
    let g = sim.world.spawn_mob_at(&mut sim.run, &guard, centres[4]);
    sim.run.host().set_where_to_hunt(WhereToHunt {
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.switch(F::CombatRoam, true);
    sim.run_until(300.0, |s| {
        s.metrics.rooms_seen.len() == 5 && !s.world.mobs.contains_key(&g)
    });
    let seen = sim.metrics.rooms_seen.len();
    sim.check(
        "every room is covered",
        seen == 5,
        format!("{seen} of 5: {}", sim.log_tail(6)),
    );
    let dead = !sim.world.mobs.contains_key(&g);
    sim.check("the guard in the far room dies", dead, sim.log_tail(4));
    sim.finish()
}

// Keep Hunting While I Am Away and death recovery
// -------------------------------------------------------------------------------------------------

/// A mosswart no fighter can stand against.
fn killer() -> MobSpec {
    MobSpec {
        damage: (150, 200),
        interval: 2.0,
        hp: 5000,
        defense: 600.0,
        regen: 50.0,
        ..brute()
    }
}

fn death_recovery_walks_back(pace: &Pace) -> Report {
    let mut spec = fighter("death-recovery-walks-back");
    spec.files = vec![("keep-hunting.toml".into(), "hours = 1\n".into())];
    spec.me.lifestone = (41.60, 33.60);
    spec.me.drops_at_death = 2;
    spec.objects
        .push(carried(0x5000_0701, "Pyreal Mote", 200, item_type::MISC));
    spec.objects
        .push(carried(0x5000_0702, "Pyreal Mote", 200, item_type::MISC));
    let here = spec.at;
    let mut sim = Sim::new(pace, spec);
    let k = sim.spawn_near(&killer(), 3.0, 0.0);
    sim.run_for(0.5);
    sim.switch(F::CombatUnattended, true);
    sim.run_until(60.0, |s| s.metrics.deaths >= 1);
    // The killer leaves before the character is back.
    sim.run.remove(k);
    sim.world.mobs.remove(&k);
    sim.run_for(240.0);
    let back = sim.logged("Back where the hunt began");
    sim.check("it comes back to where it hunted", back, sim.log_tail(8));
    let (ns, ew, _) = sim.run.player_place().unwrap_or_default();
    let d = ((ns - here.0).powi(2) + (ew - here.1).powi(2)).sqrt() / UNIT;
    sim.check(
        "it stands where it hunted",
        d < 8.0,
        format!("{d:.1} m off"),
    );
    let recovered = [0x5000_0701, 0x5000_0702]
        .iter()
        .all(|id| sim.run.container_of(*id) == Some(SCRIPTED_PLAYER));
    sim.check(
        "its items are back from the corpse",
        recovered,
        sim.log_tail(8),
    );
    let vitae = sim.logged("vitae");
    sim.check("its vitae is noted", vitae, "no vitae line");
    sim.finish()
}

fn dead_character_holds(pace: &Pace) -> Report {
    let mut spec = mage("dead-character-holds", 300.0);
    spec.me.skills.insert("Heavy Weapons".into(), 250.0);
    spec.me.lifestone = (42.12, 33.60);
    spec.buff_secs = Some(60.0);
    let mut sim = Sim::new(pace, spec);
    sim.spawn_near(&killer(), 3.0, 0.0);
    sim.run_for(0.5);
    sim.switch(F::SelfBuff, true);
    sim.switch(F::Combat, true);
    sim.run_until(90.0, |s| s.world.dead_spans.iter().any(|d| d.1.is_some()));
    sim.run_for(20.0);
    let spans = sim.world.dead_spans.clone();
    let acted: Vec<(f64, String)> = sim
        .sent_at
        .iter()
        .filter(|(t, l)| {
            !l.starts_with("appraise")
                && spans
                    .iter()
                    .any(|(a, b)| *t >= *a && *t < b.map_or(f64::INFINITY, |b| b + 5.0))
        })
        .cloned()
        .collect();
    sim.check(
        "the character died and came back",
        spans.iter().any(|d| d.1.is_some()),
        format!("{spans:?}"),
    );
    sim.check(
        "nothing is sent while dead or within 5 s of coming back",
        acted.is_empty(),
        format!("{:?}", acted.iter().take(6).collect::<Vec<_>>()),
    );
    sim.finish()
}

/// A camp of drudges that come back a minute after each dies, and a mosswart.
fn camp(sim: &mut Sim) {
    let d = MobSpec {
        respawn: Some(60.0),
        drops: vec![Drop {
            chance: 0.03,
            item: junk("Pyreal Mote", 200),
        }],
        ..MobSpec::drudge()
    };
    ring(sim, &d, 5, 16.0);
    let m = MobSpec {
        respawn: Some(120.0),
        hp: 120,
        damage: (12, 24),
        drops: vec![Drop {
            chance: 0.05,
            item: junk("Mosswart Mask", 150),
        }],
        ..MobSpec::drudge().named("Mudlurk Mosswart", Some(211))
    };
    sim.spawn_near(&m, -20.0, 5.0);
}

fn keep_hunting(name: &str, pace: &Pace, hours: f64) -> Report {
    let mut spec = fighter(name);
    let mut files = loot_files();
    files.push((
        "keep-hunting.toml".into(),
        format!("hours = {}\n", hours.ceil() + 1.0),
    ));
    spec.files = files;
    spec.objects.push(kit());
    let mut sim = Sim::new(pace, spec);
    camp(&mut sim);
    sim.run_for(0.5);
    sim.switch(F::Vitals, true);
    sim.switch(F::Loot, true);
    sim.switch(F::CombatUnattended, true);
    let mut kills_by_quarter = Vec::new();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    for _ in 0..(hours * 4.0).round() as u32 {
        sim.run_for(900.0);
        kills_by_quarter.push(sim.metrics.kills);
    }
    let stopped = sim
        .metrics
        .log
        .iter()
        .find(|l| l.kind == "stop")
        .map(|l| format!("{:.0} s: {}", l.at(), l.text));
    sim.check(
        "the run never stops",
        stopped.is_none(),
        stopped.unwrap_or_default(),
    );
    let flat = kills_by_quarter.windows(2).any(|w| w[1] == w[0]);
    sim.check(
        "kills keep coming every quarter hour",
        !flat,
        format!("{kills_by_quarter:?}"),
    );
    let stall = sim.metrics.longest_stall;
    sim.check(
        "no fight stalls 10 s",
        stall < 10.0,
        format!("{stall:.1} s from {:.0}", sim.metrics.longest_stall_at),
    );
    let on = sim.is_on(F::CombatUnattended);
    sim.check("Keep Hunting is still on", on, "off");
    sim.finish()
}

fn keep_hunting_hour(pace: &Pace) -> Report {
    keep_hunting("keep-hunting-hour", pace, 1.0)
}

fn keep_hunting_8h_soak(pace: &Pace) -> Report {
    keep_hunting("keep-hunting-8h-soak", pace, 8.0)
}
