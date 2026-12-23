//! What the newer scenario files share: the items, characters and monsters they are made of.

use pyreal_plugin_host::Package;
use pyreal_primitives::num::math;
use pyreal_rules::weenie::{bitfield, item_type};

use super::world::{damage, slot, Drop, MobSpec};
use super::{Sim, Spec};
use crate::plugins::{ScriptedObject, SCRIPTED_PLAYER};

/// Metres to map units.
pub const UNIT: f64 = 1.0 / 240.0;

pub const SWORD: u32 = 0x5000_0301;
pub const WAND: u32 = 0x5000_0302;
pub const KIT: u32 = 0x5000_0201;
pub const POTIONS: u32 = 0x5000_0202;
pub const SHIELD: u32 = 0x5000_0305;

/// An item in the pack, with object id `id`.
pub fn carried(id: u32, name: &str, value: u32, obj_type: u32) -> ScriptedObject {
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

/// A weapon or caster in the pack that wields at `at`; worn from the start when `worn`.
pub fn wieldable(id: u32, name: &str, obj_type: u32, at: u32, worn: bool) -> ScriptedObject {
    ScriptedObject {
        locations: Some(at),
        worn,
        ..carried(id, name, 50, obj_type)
    }
}

pub fn sword() -> ScriptedObject {
    wieldable(
        SWORD,
        "Jagged Sword",
        item_type::MELEE_WEAPON,
        slot::MELEE,
        true,
    )
}

pub fn wand(worn: bool) -> ScriptedObject {
    wieldable(WAND, "Bone Wand", item_type::CASTER, slot::HELD, worn)
}

pub fn shield() -> ScriptedObject {
    wieldable(SHIELD, "Kite Shield", item_type::ARMOR, slot::SHIELD, true)
}

/// A healing kit: Healing bonus 40, its heal modifier 1.0.
pub fn kit() -> ScriptedObject {
    ScriptedObject {
        bitfield: bitfield::HEALER,
        ints: vec![(89, 2), (90, 40)],
        floats: vec![(0x64, 1.0)],
        useability: Some(0x0008 | (0x0022 << 16)),
        target_type: Some(item_type::CREATURE),
        ..carried(KIT, "Gifted Healing Kit", 120, item_type::MISC)
    }
}

/// Health potions, `n` of them.
pub fn potions(n: u16) -> ScriptedObject {
    ScriptedObject {
        ints: vec![(89, 2), (90, 60)],
        stack: Some(n),
        max_stack: Some(100),
        value: 20 * u32::from(n),
        useability: Some(0x0002),
        ..carried(POTIONS, "Health Potion", 20, item_type::FOOD)
    }
}

/// A trinket worth `value`, for a monster's drops.
pub fn junk(name: &str, value: u32) -> ScriptedObject {
    ScriptedObject {
        name: name.into(),
        obj_type: item_type::MISC,
        value,
        burden: Some(10),
        ..ScriptedObject::default()
    }
}

/// A version-1 loot profile: value at least 1,000 sold, at least 100 kept.
pub fn profile() -> String {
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

/// The loot profile's files, `more` added to `auto-loot.toml`. The looter reaches 20 metres, as
/// the scenarios are laid out: RynthAi's own default is 10 yards.
pub fn loot_files(more: &str) -> Vec<(String, String)> {
    vec![
        (
            "auto-loot.toml".into(),
            format!("profile = \"Loot.utl\"\nrynth_range_max_yards = 22\n{more}"),
        ),
        ("Loot.utl".into(), profile()),
    ]
}

/// The top of an `auto-combat.toml` for a scenario laid out for a 20 metre range, the nearest
/// monster first and a fixed 85 percent aimed high, where the settings RynthAi starts with would
/// make it another scene.
pub const LAID_OUT_FOR: &str = "range = 20\nranking = \"nearest\"\npower = 85\nheight = \"high\"\n";

/// A fighter: Heavy Weapons 250, defences 200, Healing 400, with a sword.
pub fn fighter(name: &str) -> Spec {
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

/// A mage holding a wand: Creature, Life, War and Item Magic at `level`.
pub fn mage(name: &str, level: f64) -> Spec {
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
    spec.objects.push(wand(true));
    spec
}

/// A drudge that drops a mote half the time.
pub fn drudge() -> MobSpec {
    MobSpec {
        drops: vec![Drop {
            chance: 0.5,
            item: junk("Pyreal Mote", 200),
        }],
        ..MobSpec::drudge()
    }
}

/// A drudge that always drops `item` and never comes to the character.
pub fn carrying(item: ScriptedObject) -> MobSpec {
    MobSpec {
        drops: vec![Drop { chance: 1.0, item }],
        aggro_range: 0.0,
        ..MobSpec::drudge()
    }
}

/// A mosswart that hits hard and takes a while to kill.
pub fn brute() -> MobSpec {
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

/// A ring of `n` monsters of `spec` round the character, `r` metres off.
pub fn ring(sim: &mut Sim, spec: &MobSpec, n: usize, r: f64) -> Vec<u32> {
    (0..n)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            sim.spawn_near(spec, math::cos(a) * r, math::sin(a) * r)
        })
        .collect()
}

/// The requests sent so far whose line starts with `prefix`.
pub fn count(sim: &Sim, prefix: &str) -> usize {
    sim.sent_at
        .iter()
        .filter(|(_, l)| l.starts_with(prefix))
        .count()
}

/// The time of the first request whose line starts with `prefix` and holds `has`.
pub fn first(sim: &Sim, prefix: &str, has: &str) -> Option<f64> {
    sim.sent_at
        .iter()
        .find(|(_, l)| l.starts_with(prefix) && l.contains(has))
        .map(|(t, _)| *t)
}

/// All the monsters in `ids` are dead.
pub fn all_dead(sim: &Sim, ids: &[u32]) -> bool {
    ids.iter().all(|id| !sim.world.mobs.contains_key(id))
}

/// A plugin of `main.lua` with `permissions`.
pub fn plugin(id: &str, main: &str, permissions: &str) -> Package {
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
pub fn meta_plugin(af: &str) -> Package {
    let main = format!(
        "local meta = require(\"dereth.meta\")\n\
         local m = meta.load_met([==[{af}]==], {{ engine = automation.engine() }})\n\
         on(\"session.login\", function() m:start() end)\n"
    );
    plugin(
        "sim.meta",
        &main,
        "\"auto.buff\" = \"buffs\"\n\"auto.combat\" = \"combat\"\n\"auto.heal\" = \"heals\"\n\"auto.nav\" = \"walks\"\n",
    )
}

/// A route file of `points` (each `(ns, ew)`), of VTank's `kind` (1 circular, 4 once).
pub fn nav(kind: u32, points: &[(f64, f64)]) -> String {
    let mut out = format!("uTank2 NAV 1.2\n{kind}\n{}\n", points.len());
    for (ns, ew) in points {
        out.push_str(&format!("0\n{ew}\n{ns}\n0\n0\n"));
    }
    out
}

/// One point of a route file.
#[derive(Debug, Clone)]
pub enum Point {
    /// Walk here: map coordinates.
    At(f64, f64),
    /// Cast the recall spell `spell` here.
    Recall(f64, f64, u32),
    /// Use the portal named `name` (object class `class`) here; it lets out at `exit`.
    Portal(f64, f64, &'static str, u32, (f64, f64)),
}

/// A route file of `points`, of VTank's `kind` (1 circular, 4 once).
pub fn route(kind: u32, points: &[Point]) -> String {
    let mut out = format!("uTank2 NAV 1.2\n{kind}\n{}\n", points.len());
    for p in points {
        match p {
            Point::At(ns, ew) => out.push_str(&format!("0\n{ew}\n{ns}\n0\n0\n")),
            Point::Recall(ns, ew, spell) => {
                out.push_str(&format!("2\n{ew}\n{ns}\n0\n0\n{spell}\n"));
            }
            Point::Portal(ns, ew, name, class, (xns, xew)) => out.push_str(&format!(
                "6\n{ew}\n{ns}\n0\n0\n{name}\n{class}\n0\n{xns}\n{xew}\n0\n"
            )),
        }
    }
    out
}
