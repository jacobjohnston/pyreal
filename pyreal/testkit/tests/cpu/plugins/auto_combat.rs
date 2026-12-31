//! Auto-Combat through the real client over a scripted world that fights back: the fights' events
//! from the server's own messages, targets by the monster rules and by id, a cleave's three kills
//! looted, debuffs from a wand before the sword, the gate, the rules file and the
//! Test button, and a Luau plugin hearing the events.

use pyreal_automation::{MonsterRule, MonsterRules};
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::Ask;
use pyreal_rules::weenie::{bitfield, item_type};
use pyreal_testkit::plugins::{PluginRun, ScriptedObject, SCRIPTED_PLAYER};
use pyreal_testkit::scripted_fights::ScriptedFights;

/// Where the character stands (a hundredth of a map unit is 2.4 m).
const HERE: (f64, f64) = (42.10, 33.60);
const SWORD: u32 = 0x5000_0301;
const WAND: u32 = 0x5000_0302;
/// The equip masks: a melee weapon's and a held caster's.
const MELEE: u32 = 0x0010_0000;
const HELD: u32 = 0x0100_0000;
const LAUNCHER: u32 = 0x0040_0000;

/// A creature of `name` with `hp` health, `off` from the character.
fn monster(id: u32, name: &str, off: (f64, f64), hp: u32) -> ScriptedObject {
    ScriptedObject {
        id,
        name: name.into(),
        obj_type: item_type::CREATURE,
        bitfield: bitfield::ATTACKABLE,
        place: Some((HERE.0 + off.0, HERE.1 + off.1)),
        health: Some((hp, hp)),
        ..ScriptedObject::default()
    }
}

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
        name: "Ivory Wand".into(),
        obj_type: item_type::CASTER,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(HELD),
        value: 50,
        ..ScriptedObject::default()
    }
}

/// A scripted character holding the sword, with `files` in its automation folder, fighting
/// back with `fights`.
fn rig(
    name: &str,
    files: &[(&str, &str)],
    objects: Vec<ScriptedObject>,
    fights: ScriptedFights,
) -> (PluginRun, pyreal_dat::testing::ScratchDir) {
    rig_on(PluginRun::new(), name, files, objects, fights)
}

/// [`rig`] on a run of its own.
fn rig_on(
    run: PluginRun,
    name: &str,
    files: &[(&str, &str)],
    objects: Vec<ScriptedObject>,
    fights: ScriptedFights,
) -> (PluginRun, pyreal_dat::testing::ScratchDir) {
    let dir = pyreal_dat::testing::ScratchDir::new(name).expect("a scratch folder");
    let auto = dir.path().join("automation");
    std::fs::create_dir_all(&auto).expect("the automation folder");
    for (f, text) in files {
        std::fs::write(auto.join(f), text).expect("a settings file");
    }
    // The scenes are laid out for a 20 metre range, the nearest monster first and a fixed 85
    // percent aimed high: those go in ahead of what a scene's own file says.
    let own = files
        .iter()
        .find(|(f, _)| *f == "auto-combat.toml")
        .map_or("", |(_, text)| text);
    let mut laid = String::new();
    for line in [
        "range = 20",
        "ranking = \"nearest\"",
        "power = 85",
        "height = \"high\"",
    ] {
        let key = line.split(' ').next().unwrap_or(line);
        if !own.lines().any(|l| l.trim_start().starts_with(key)) {
            laid.push_str(line);
            laid.push('\n');
        }
    }
    std::fs::write(auto.join("auto-combat.toml"), laid + own).expect("the combat settings");
    let mut run = run.with_fights(fights);
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    let mut all = vec![sword()];
    all.extend(objects);
    run.scripted_world("Alba", all);
    run.place_player(HERE.0, HERE.1);
    run.set_vitals((400, 400), (400, 400), (400, 400));
    run.advance(0.5);
    (run, dir)
}

fn switch(run: &mut PluginRun, f: BotFeature) {
    run.host().ask_automation(Ask::Switch(f, true));
    run.advance(0.2);
}

/// The creatures attacked, by id, in the order the client sent the attacks.
fn attacked(run: &PluginRun) -> Vec<u32> {
    run.sent()
        .into_iter()
        .filter_map(|s| {
            let id = s.strip_prefix("melee_attack ")?;
            u32::from_str_radix(id.trim_start_matches("0x"), 16).ok()
        })
        .collect()
}

fn killed(run: &mut PluginRun) -> Vec<u32> {
    run.host()
        .automation()
        .expect("an engine for the character")
        .combat
        .killed()
}

#[test]
fn auto_combat_fights_by_its_rules_and_tells_each_kill_by_id_through_the_client() {
    let rules = "[[monster]]\nname = \"Drudge Skulker\"\npriority = 3\n[[monster]]\nname = \"Mattekar\"\npriority = -1\n";
    let (mut run, mut dir) = rig(
        "auto-combat-rules",
        &[("auto-combat.toml", rules)],
        vec![
            monster(0x8000_0501, "Mattekar", (0.0, 0.01), 60),
            monster(0x8000_0502, "Banderling Scout", (0.0, 0.02), 60),
            monster(0x8000_0503, "Drudge Skulker", (0.0, 0.04), 60),
        ],
        ScriptedFights::new(30),
    );
    switch(&mut run, BotFeature::Combat);
    run.advance(25.0);
    let a = attacked(&run);
    assert_eq!(a.first(), Some(&0x8000_0503), "the drudge first: {a:x?}");
    assert!(
        !a.contains(&0x8000_0501),
        "the mattekar is left alone: {a:x?}"
    );
    assert!(a.contains(&0x8000_0502), "then the banderling: {a:x?}");
    assert_eq!(killed(&mut run), vec![0x8000_0503, 0x8000_0502]);
    let sent = run.sent();
    assert!(
        sent.iter().any(|s| s.starts_with("ChangeCombatMode")),
        "into the stance: {sent:?}"
    );
    dir.cleanup().expect("cleaned up");
}

#[test]
fn two_drudges_of_one_name_the_first_dies_and_the_second_is_fought_by_its_own_id() {
    let (mut run, mut dir) = rig(
        "auto-combat-twins",
        &[],
        vec![
            monster(0x8000_0511, "Drudge Skulker", (0.0, 0.01), 60),
            monster(0x8000_0512, "Drudge Skulker", (0.01, 0.01), 60),
        ],
        ScriptedFights::new(30),
    );
    switch(&mut run, BotFeature::Combat);
    run.advance(20.0);
    assert_eq!(killed(&mut run), vec![0x8000_0511, 0x8000_0512]);
    let a = attacked(&run);
    let first_twin = a
        .iter()
        .position(|id| *id == 0x8000_0512)
        .expect("the twin fought");
    assert!(
        a[first_twin..].iter().all(|id| *id == 0x8000_0512),
        "{a:x?}"
    );
    dir.cleanup().expect("cleaned up");
}

/// A version-1 loot profile keeping anything worth 5,000 or more.
fn keep_valuables() -> String {
    let body = "5000\r\n19\r\n";
    format!(
        "UTL\r\n1\r\n1\r\nValuable\r\n\r\n0;1;3\r\n{}\r\n{body}",
        body.len()
    )
}

#[test]
fn a_cleave_killing_three_ends_three_fights_and_auto_loot_loots_three_corpses() {
    let mut fights = ScriptedFights::new(100);
    fights.cleave = 6.0;
    fights.loot = Some(("Mattekar Hide".into(), 9000));
    let (mut run, mut dir) = rig(
        "auto-combat-cleave",
        &[
            ("auto-loot.toml", "profile = \"Loot.utl\"\n"),
            ("Loot.utl", &keep_valuables()),
        ],
        vec![
            monster(0x8000_0521, "Mattekar", (0.0, 0.01), 80),
            monster(0x8000_0522, "Mattekar", (0.01, 0.01), 80),
            monster(0x8000_0523, "Mattekar", (0.0, 0.02), 80),
            // A fourth, far off: never struck, never looted.
            monster(0x8000_0529, "Mattekar", (0.2, 0.0), 80),
        ],
        fights,
    );
    switch(&mut run, BotFeature::Loot);
    switch(&mut run, BotFeature::Combat);
    run.advance(4.0);
    let a = attacked(&run);
    assert_eq!(a.len(), 1, "one swing: {a:x?}");
    let mut k = killed(&mut run);
    k.sort_unstable();
    assert_eq!(k, vec![0x8000_0521, 0x8000_0522, 0x8000_0523]);
    run.advance(40.0);
    let hides: Vec<(u32, String, u32)> = run
        .held_items()
        .into_iter()
        .filter(|(_, n, _)| n == "Mattekar Hide")
        .collect();
    assert_eq!(hides.len(), 3, "three corpses looted: {:?}", run.sent());
    let uses = run
        .sent()
        .into_iter()
        .filter(|s| s.starts_with("use "))
        .count();
    // Each corpse is opened once, and the last one closed.
    assert_eq!(uses, 4);
    dir.cleanup().expect("cleaned up");
}

#[test]
fn debuffs_go_on_from_the_wand_then_the_sword_comes_back_through_the_client() {
    let rules = "[[monster]]\nname = \"Drudge Skulker\"\ndebuffs = [\"imperil\"]\n";
    let (mut run, mut dir) = rig(
        "auto-combat-debuff",
        &[("auto-combat.toml", rules)],
        vec![
            wand(),
            monster(0x8000_0531, "Drudge Skulker", (0.0, 0.01), 200),
        ],
        ScriptedFights::new(30),
    );
    run.set_skill("Life Magic", 300);
    run.set_skill("Item Enchantment", 300);
    switch(&mut run, BotFeature::Combat);
    run.advance(15.0);
    let sent = run.sent();
    let wield_wand = sent
        .iter()
        .position(|s| s.contains(&format!("{WAND:#x}")) && s.contains("wield"))
        .or_else(|| sent.iter().position(|s| s.contains(&format!("{WAND:#x}"))))
        .expect("the wand taken up");
    let cast = sent
        .iter()
        .position(|s| s.starts_with("cast 23"))
        .expect("Imperil cast");
    let swing = sent
        .iter()
        .position(|s| s.starts_with("melee_attack"))
        .expect("the sword swung");
    assert!(wield_wand < cast && cast < swing, "{sent:#?}");
    let back = sent[cast..]
        .iter()
        .any(|s| s.contains(&format!("{SWORD:#x}")));
    assert!(back, "the sword taken up again: {sent:#?}");
    dir.cleanup().expect("cleaned up");
}

#[test]
fn the_items_windows_wand_is_the_one_taken_up_for_the_debuffs_through_the_client() {
    use pyreal_plugin_host::automation::items::ItemsChange;
    const BONE: u32 = 0x5000_0303;
    let rules = "[[monster]]\nname = \"Drudge Skulker\"\ndebuffs = [\"imperil\"]\n";
    let bone = ScriptedObject {
        id: BONE,
        name: "Bone Wand".into(),
        ..wand()
    };
    let (mut run, mut dir) = rig(
        "auto-combat-items-wand",
        &[("auto-combat.toml", rules)],
        vec![
            wand(),
            bone,
            monster(0x8000_0541, "Drudge Skulker", (0.0, 0.01), 200),
        ],
        ScriptedFights::new(30),
    );
    run.set_skill("Life Magic", 300);
    run.set_skill("Item Enchantment", 300);
    // The Items window lists the Bone Wand and a sword sold long ago.
    run.host().set_item_lists(ItemsChange::Weapons(vec![
        "Bone Wand".into(),
        "Sword Sold Long Ago".into(),
    ]));
    switch(&mut run, BotFeature::Combat);
    run.advance(15.0);
    let sent = run.sent();
    assert!(
        sent.iter().any(|s| s.contains(&format!("{BONE:#x}"))),
        "the listed wand taken up: {sent:#?}"
    );
    assert!(
        !sent.iter().any(|s| s.contains(&format!("{WAND:#x}"))),
        "the other wand left in the pack: {sent:#?}"
    );
    assert!(
        sent.iter().any(|s| s.starts_with("cast 23")),
        "Imperil cast: {sent:#?}"
    );
    assert!(
        sent.iter().any(|s| s.starts_with("melee_attack")),
        "the sword, missing from the list, still swung: {sent:#?}"
    );
    dir.cleanup().expect("cleaned up");
}

/// RynthAi has no step back from a fight: the character stays and fights on.
#[test]
fn a_vital_falling_fast_makes_no_step_back_through_the_client() {
    let (mut run, mut dir) = rig(
        "auto-combat-no-step-back",
        &[],
        vec![monster(0x8000_0541, "Drudge Skulker", (0.0, 0.01), 100_000)],
        ScriptedFights::new(1),
    );
    switch(&mut run, BotFeature::Combat);
    run.advance(3.0);
    let before = attacked(&run).len();
    assert!(before > 0);
    let start = run.player_place().expect("placed");
    run.set_vitals((150, 400), (400, 400), (400, 400));
    run.advance(8.0);
    let now = run.player_place().expect("placed");
    let moved = ((now.0 - start.0).powi(2) + (now.1 - start.1).powi(2)).sqrt();
    assert!(moved < 0.005, "it stayed: {start:?} to {now:?}");
    assert!(attacked(&run).len() > before, "the fight went on");
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_plugin_without_a_lease_waits_while_auto_combat_fights_and_moves() {
    let (mut run, mut dir) = rig(
        "auto-combat-plugin-waits",
        &[],
        vec![monster(0x8000_0545, "Drudge Skulker", (0.0, 0.01), 100_000)],
        ScriptedFights::new(1),
    );
    let manifest = "id = \"test.tank\"\nname = \"Tank\"\nversion = \"1.0.0\"\napi = \"0.7\"\n\
                    [permissions]\n\"auto.nav\" = \"moves\"\n\"auto.combat\" = \"fights\"\n";
    let main = r#"
local moved, peace = false, false
task.every(100, function()
	if not peace and automation.state("combat").on then
		peace = true
		task.spawn(function() print("peace", pawait(combat.set_mode("peace"))) end)
	end
	if not moved and nav.owner() == "native automation" then
		moved = true
		task.spawn(function() print("move", pawait(nav.move_to({ ns = 42.3, ew = 33.6 }, 2))) end)
	end
end)
"#;
    run.load(pyreal_plugin_host::Package {
        origin: "test.tank".into(),
        files: [
            ("plugin.toml".to_owned(), manifest.as_bytes().to_vec()),
            ("main.lua".to_owned(), main.as_bytes().to_vec()),
        ]
        .into(),
    });
    switch(&mut run, BotFeature::Combat);
    run.advance(3.0);
    assert_eq!(
        run.console("test.tank"),
        ["peace\tfalse\tautomation_running"]
    );
    // The monster gone, the hunt roams with the character: the plugin's movement waits too.
    run.remove(0x8000_0545);
    let centre = run
        .player_position()
        .map(|p| pyreal_plugin_host::automation::inventory::place_of(&p));
    run.host()
        .set_where_to_hunt(pyreal_plugin_host::automation::hunt::WhereToHunt {
            centre,
            radius: 30,
            ..Default::default()
        });
    switch(&mut run, BotFeature::CombatRoam);
    run.advance(6.0);
    assert_eq!(
        run.console("test.tank"),
        [
            "peace\tfalse\tautomation_running",
            "move\tfalse\tautomation_running"
        ]
    );
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_world_that_refuses_auto_combat_leaves_it_off_and_says_why() {
    let (mut run, mut dir) = rig(
        "auto-combat-refused",
        &[],
        vec![monster(0x8000_0551, "Drudge Skulker", (0.0, 0.01), 60)],
        ScriptedFights::new(30),
    );
    let mut p = pyreal_plugin_api::WorldPolicy::published(std::collections::BTreeMap::new());
    p.default = pyreal_plugin_api::DomainRule::Allow;
    p.bots
        .rules
        .insert("combat".into(), pyreal_plugin_api::BotRule::Deny);
    run.host().set_world_policy(p);
    run.advance(0.2);
    switch(&mut run, BotFeature::Combat);
    run.advance(5.0);
    assert!(attacked(&run).is_empty());
    assert!(!run
        .host()
        .automation()
        .expect("engine")
        .engine
        .is_on(BotFeature::Combat));
    let printed = run.printed();
    assert!(
        printed.iter().any(|l| l.contains("blocks Auto-Combat")),
        "{printed:?}"
    );
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_rule_changed_in_the_window_is_kept_in_the_file_and_test_says_what_it_would_do() {
    let (mut run, mut dir) = rig(
        "auto-combat-edit",
        &[],
        vec![monster(0x8000_0561, "Drudge Skulker", (0.0, 0.01), 60)],
        ScriptedFights::new(30),
    );
    run.host().show_combat_page(true);
    run.select(0x8000_0561);
    run.advance(0.5);
    run.host()
        .set_combat_rules(MonsterRules::new(vec![MonsterRule {
            name: "Drudge Skulker".into(),
            priority: -1,
            ..MonsterRule::default()
        }]));
    let file = std::fs::read_to_string(super::suite::file(
        dir.path(),
        "Character/Lists/monsters/default.toml",
    ))
    .expect("kept in the monster rules list");
    assert!(
        file.contains("name = \"Drudge Skulker\"") && file.contains("priority = -1"),
        "{file}"
    );
    let lines = run.host().test_combat(0x8000_0561);
    assert_eq!(
        lines,
        vec!["Drudge Skulker: the rule for Drudge Skulker decides. Leave it alone.".to_owned()]
    );
    switch(&mut run, BotFeature::Combat);
    run.advance(5.0);
    assert!(attacked(&run).is_empty(), "left alone by the rule");
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_luau_plugin_hears_the_fights_events_by_id() {
    let mut fights = ScriptedFights::new(30);
    fights.cleave = 6.0;
    let (mut run, mut dir) = rig(
        "auto-combat-plugin",
        &[],
        vec![
            monster(0x8000_0571, "Drudge Skulker", (0.0, 0.01), 60),
            monster(0x8000_0572, "Drudge Skulker", (0.01, 0.01), 60),
        ],
        fights,
    );
    let manifest =
        "id = \"test.listener\"\nname = \"Listener\"\nversion = \"1.0.0\"\napi = \"0.7\"\n";
    let main = r#"
on("combat.damage", function(e) print("damage", e.side, e.id, e.name, e.amount, e.type) end)
on("combat.kill", function(e) print("kill", e.id, e.name, e.own) end)
on("combat.attack", function(e) print("attack", e.target, e.kind, e.height) end)
"#;
    run.load(pyreal_plugin_host::Package {
        origin: "test.listener".into(),
        files: [
            ("plugin.toml".to_owned(), manifest.as_bytes().to_vec()),
            ("main.lua".to_owned(), main.as_bytes().to_vec()),
        ]
        .into(),
    });
    run.advance(0.5);
    switch(&mut run, BotFeature::Combat);
    run.advance(8.0);
    let console = run.console("test.listener");
    let a = format!("{}", 0x8000_0571_u32);
    let b = format!("{}", 0x8000_0572_u32);
    assert!(
        console
            .iter()
            .any(|l| l.starts_with("attack\t") && l.contains("melee")),
        "{console:#?}"
    );
    for id in [&a, &b] {
        assert!(
            console
                .iter()
                .any(|l| l.starts_with(&format!("damage\tdealt\t{id}\tDrudge Skulker\t30\tslash"))),
            "{id}: {console:#?}"
        );
        assert!(
            console
                .iter()
                .any(|l| *l == format!("kill\t{id}\tDrudge Skulker\ttrue")),
            "{id}: {console:#?}"
        );
    }
    dir.cleanup().expect("cleaned up");
}

#[test]
#[ignore = "a timing: run in release under the quiet machine lock"]
fn auto_combat_timings_over_a_busy_fight() {
    // 40 creatures about, the sword cleaving, Auto-Loot on: 60 seconds at the testkit's frames.
    let mut fights = ScriptedFights::new(25);
    fights.cleave = 4.0;
    fights.loot = Some(("Mattekar Hide".into(), 9000));
    let objects: Vec<ScriptedObject> = (0..40_u32)
        .map(|i| {
            let off = (f64::from(i % 8) * 0.004, f64::from(i / 8) * 0.004);
            monster(0x8000_0700 + i, &format!("Mattekar {}", i % 5), off, 100)
        })
        .collect();
    let (mut run, mut dir) = rig(
        "auto-combat-timings",
        &[
            ("auto-loot.toml", "profile = \"Loot.utl\"\n"),
            ("Loot.utl", &keep_valuables()),
        ],
        objects,
        fights,
    );
    switch(&mut run, BotFeature::Loot);
    switch(&mut run, BotFeature::Combat);
    let mut builds: Vec<std::time::Duration> = Vec::new();
    let mut last = 0;
    let started = std::time::Instant::now();
    for _ in 0..600 {
        run.advance(0.1);
        let n = run.host().automation().expect("engine");
        if n.fighting.builds != last {
            last = n.fighting.builds;
            builds.push(n.fighting.took);
        }
    }
    let wall = started.elapsed();
    builds.sort();
    #[allow(clippy::cast_precision_loss)]
    let mean =
        builds.iter().sum::<std::time::Duration>().as_secs_f64() / builds.len().max(1) as f64;
    let kills = killed(&mut run).len();
    println!(
        "field builds: {}, mean {:.1} us, slowest {:.1} us; {kills} kills, {} attacks; 60 s of play in {:.2} s",
        builds.len(),
        mean * 1e6,
        builds.last().map_or(0.0, |d| d.as_secs_f64() * 1e6),
        attacked(&run).len(),
        wall.as_secs_f64()
    );
    assert!(kills > 10);
    dir.cleanup().expect("cleaned up");
}

#[test]
fn the_client_is_asked_for_the_frames_messages_while_auto_combat_or_auto_loot_is_on() {
    let (mut run, mut dir) = rig(
        "auto-combat-messages",
        &[],
        vec![monster(0x8000_0581, "Drudge Skulker", (0.0, 0.01), 60)],
        ScriptedFights::new(30),
    );
    assert!(!run.host().wants_messages(), "nothing listens yet");
    switch(&mut run, BotFeature::Combat);
    assert!(run.host().wants_messages(), "Auto-Combat reads the fights");
    run.host()
        .ask_automation(Ask::Switch(BotFeature::Combat, false));
    run.advance(0.2);
    assert!(!run.host().wants_messages());
    switch(&mut run, BotFeature::Loot);
    assert!(run.host().wants_messages(), "Auto-Loot reads the kills");
    dir.cleanup().expect("cleaned up");
}

#[test]
fn an_area_hunt_sees_monsters_out_to_175_metres_and_auto_combat_fights_only_within_its_range() {
    // 120 metres north: past the 60 metres Auto-Combat looks alone, within an area hunt's look.
    let far = monster(0x8000_0901, "Drudge Skulker", (0.5, 0.0), 60);
    let (mut run, mut dir) = rig("combat-far", &[], vec![far], ScriptedFights::new(30));
    let fielded = |run: &mut PluginRun| {
        run.host()
            .automation()
            .and_then(|n| {
                n.field()
                    .map(|f| f.monster(0x8000_0901).map(|m| m.distance))
            })
            .flatten()
    };
    switch(&mut run, BotFeature::Combat);
    run.advance(2.0);
    assert_eq!(fielded(&mut run), None, "Auto-Combat alone looks 60 metres");
    let centre = run
        .player_position()
        .map(|p| pyreal_plugin_host::automation::inventory::place_of(&p));
    run.host()
        .set_where_to_hunt(pyreal_plugin_host::automation::hunt::WhereToHunt {
            centre,
            radius: 200,
            ..Default::default()
        });
    switch(&mut run, BotFeature::CombatRoam);
    run.advance(2.0);
    let d = fielded(&mut run).expect("the area hunt sees it");
    assert!((100.0..140.0).contains(&d), "{d}");
    assert!(
        !attacked(&run).contains(&0x8000_0901) || d <= 20.0,
        "never attacked from afar"
    );
    dir.cleanup().expect("cleaned up");
}

/// Every line the automation log holds.
fn log_lines(run: &mut PluginRun) -> Vec<String> {
    run.host()
        .automation()
        .expect("engine")
        .engine
        .log()
        .lines()
        .map(|l| l.text.clone())
        .collect()
}

#[test]
fn a_blow_from_a_creature_the_client_has_no_place_for_says_why_it_is_not_fought() {
    let mut lost = monster(0x8000_0A01, "Tusker Slave", (0.0, 0.0), 60);
    lost.place = None;
    let (mut run, mut dir) = rig("combat-unplaced", &[], vec![lost], ScriptedFights::new(30));
    switch(&mut run, BotFeature::Combat);
    run.advance(1.0);
    run.reply_after(
        0.0,
        pyreal_testkit::plugins::ui_event(&pyreal_protocol::combat::DefenderNotification {
            attacker_name: "Tusker Slave".into(),
            damage_type: 0x1,
            percent: 0.05,
            damage: 10,
            ..Default::default()
        }),
    );
    run.advance(1.0);
    let unlisted = run
        .host()
        .automation()
        .and_then(|n| n.field().map(|f| f.unlisted.clone()))
        .unwrap_or_default();
    assert!(
        unlisted
            .iter()
            .any(|u| u.id == 0x8000_0A01 && u.why == pyreal_automation::Unlist::Unplaced),
        "{unlisted:?}"
    );
    let log = log_lines(&mut run);
    assert!(
        log.iter().any(|l| l
            == "Auto-Combat: Tusker Slave hit you, and the Tusker Slave it was put down to is not among the monsters about: the client has no place for it."),
        "{log:?}"
    );
    assert!(
        log.iter().any(|l| l
            == "Auto-Combat: Tusker Slave is hitting you but can't be seen, so automation stands still."),
        "{log:?}"
    );
    assert!(attacked(&run).is_empty());
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_bow_has_no_shot_where_its_arrow_would_meet_something_a_straight_line_passes_under() {
    let drudge = 0x8000_05F1;
    let seen = |name: &str, bow: bool, low: bool| {
        let longbow = ScriptedObject {
            id: 0x5000_03F0,
            name: "Longbow".into(),
            obj_type: item_type::MISSILE_WEAPON,
            container: Some(SCRIPTED_PLAYER),
            locations: Some(LAUNCHER),
            worn: bow,
            value: 50,
            ..ScriptedObject::default()
        };
        let (mut run, mut dir) = rig(
            name,
            &[],
            vec![longbow, monster(drudge, "Drudge Skulker", (0.1, 0.0), 60)],
            ScriptedFights::new(30),
        );
        if low {
            run.lintel(
                (HERE.0 + 0.05, HERE.1 - 0.05),
                (HERE.0 + 0.05, HERE.1 + 0.05),
            );
        }
        switch(&mut run, BotFeature::Combat);
        run.advance(2.0);
        let seen = run.host().automation().and_then(|n| {
            n.field()
                .and_then(|f| f.monster(drudge).map(|m| m.in_sight))
        });
        dir.cleanup().expect("cleaned up");
        seen
    };
    assert_eq!(seen("bow-open", true, false), Some(Some(true)));
    assert_eq!(seen("bow-low", true, true), Some(Some(false)));
    assert_eq!(seen("sword-low", false, true), Some(Some(true)));
}

#[test]
fn past_its_arcs_length_a_bow_has_no_shot_and_an_arc_spell_is_not_thrown() {
    let drudge = 0x8000_05F3;
    // The drudge stands 24 metres off. What the field says of it: in sight, and whether an arc
    // spell would fly to it.
    let seen = |name: &str, weapon: ScriptedObject, settings: &str| {
        let dir = pyreal_dat::testing::ScratchDir::new(name).expect("a scratch folder");
        let auto = dir.path().join("automation");
        std::fs::create_dir_all(&auto).expect("the automation folder");
        std::fs::write(auto.join("auto-combat.toml"), settings).expect("a settings file");
        let mut run = PluginRun::new()
            .with_fights(ScriptedFights::new(30))
            .with_spells(&[(4423, "Incantation of Acid Arc", 1)], true);
        run.host().set_automation_dir(Some(dir.path().to_owned()));
        run.scripted_world(
            "Alba",
            vec![weapon, monster(drudge, "Drudge Skulker", (0.1, 0.0), 60)],
        );
        run.place_player(HERE.0, HERE.1);
        run.set_vitals((400, 400), (400, 400), (400, 400));
        run.advance(0.5);
        switch(&mut run, BotFeature::Combat);
        run.advance(2.0);
        let seen = run.host().automation().and_then(|n| {
            n.field()
                .and_then(|f| f.monster(drudge).map(|m| (m.in_sight, m.lob)))
        });
        let mut dir = dir;
        dir.cleanup().expect("cleaned up");
        seen.expect("the drudge is on the field")
    };
    let bow = || ScriptedObject {
        id: 0x5000_03F1,
        name: "Longbow".into(),
        obj_type: item_type::MISSILE_WEAPON,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(LAUNCHER),
        worn: true,
        value: 50,
        ..ScriptedObject::default()
    };
    let held = || ScriptedObject {
        worn: true,
        ..wand()
    };
    let short = "[sight]
arrow_length = 10
spell_length = 10
";
    let long = "[sight]
arrow_length = 60
spell_length = 60
";
    assert_eq!(seen("arc-bow-short", bow(), short).0, Some(false));
    assert_eq!(seen("arc-bow-long", bow(), long).0, Some(true));
    assert_eq!(
        seen("arc-spell-short", held(), short),
        (Some(true), Some(false))
    );
    assert_eq!(
        seen("arc-spell-long", held(), long),
        (Some(true), Some(true))
    );
}

#[test]
fn a_dirty_fighting_line_in_the_chat_moves_the_swings_to_the_attack_height() {
    let drudge = 0x8000_05F2;
    let (mut run, mut dir) = rig(
        "auto-combat-dirty-fighting",
        &[(
            "auto-combat.toml",
            "dirty_fighting = true
dirty_fighting_order = \"L\"
dirty_fighting_then = \"medium\"
",
        )],
        vec![monster(drudge, "Drudge Skulker", (0.0, 0.01), 100_000)],
        ScriptedFights::new(1),
    );
    run.set_skill("Dirty Fighting", 200);
    switch(&mut run, BotFeature::Combat);
    run.advance(6.0);
    let last = |run: &mut PluginRun| {
        log_lines(run)
            .into_iter()
            .rfind(|l| l.starts_with("Auto-Combat: attacking Drudge Skulker"))
    };
    assert_eq!(
        last(&mut run).as_deref(),
        Some("Auto-Combat: attacking Drudge Skulker low at 85 percent.")
    );
    let stands = |run: &mut PluginRun| {
        let n = run.host().automation().expect("the engine");
        n.dirty_fighting_line("The rotation").expect("skills read")
    };
    let said = stands(&mut run);
    assert!(
        said.ends_with("Nothing has landed on Drudge Skulker yet. The next attack aims low."),
        "{said}"
    );
    run.reply_after(
        0.0,
        pyreal_testkit::plugins::ui_event(&pyreal_protocol::comms::CommunicationTextboxString {
            text: "Dirty Fighting! Alba delivers a Unbalancing Blow to Drudge Skulker!".into(),
            text_type: 6,
        }),
    );
    run.advance(6.0);
    assert_eq!(
        last(&mut run).as_deref(),
        Some("Auto-Combat: attacking Drudge Skulker medium at 85 percent.")
    );
    let said = stands(&mut run);
    assert!(
        said.contains("Drudge Skulker: Low 1") && said.ends_with("The next attack aims medium."),
        "{said}"
    );
    dir.cleanup().expect("cleaned up");
}

/// Stop on the RynthSuite window ends the attack Auto-Combat started, which repeats after its
/// answer, whether the last swing was answered or not; Resume fights on. An attack that is not
/// automation's goes on.
#[test]
fn stop_ends_the_repeating_attack_auto_combat_started_and_no_other() {
    use pyreal_client_model::Request;
    let drudge = 0x8000_05F2;
    let cancels = |run: &PluginRun| {
        run.requests()
            .iter()
            .filter(|r| matches!(r, Request::CancelAttack(_)))
            .count()
    };
    let stances = |run: &PluginRun| {
        run.requests()
            .iter()
            .filter(|r| matches!(r, Request::ChangeCombatMode(_)))
            .count()
    };
    // Paused in a swing, and in the moment after its answer.
    for (name, more) in [("stop-in-swing", 0.0), ("stop-after-swing", 0.55)] {
        let (mut run, mut dir) = rig_on(
            PluginRun::new().with_repeating_attacks(),
            name,
            &[],
            vec![monster(drudge, "Training Dummy", (0.005, 0.0), 1_000_000)],
            ScriptedFights::new(1),
        );
        run.world_mut().always_repeat_attacks(true);
        switch(&mut run, BotFeature::Combat);
        let mut waited = 0;
        while attacked(&run).len() < 3 {
            run.advance(0.05);
            waited += 1;
            assert!(waited < 400, "{name}: it attacks: {:?}", run.sent());
        }
        run.advance(more);
        let (cancelled, stance) = (cancels(&run), stances(&run));
        run.host().ask_automation(Ask::Pause);
        run.advance(0.2);
        let swings = attacked(&run).len();
        assert_eq!(cancels(&run), cancelled + 1, "{name}: one abort");
        run.advance(8.0);
        assert_eq!(attacked(&run).len(), swings, "{name}: no swing after");
        assert_eq!(cancels(&run), cancelled + 1, "{name}: and no other abort");
        assert_eq!(stances(&run), stance, "{name}: the stance is left alone");
        run.host().ask_automation(Ask::Resume);
        run.advance(3.0);
        assert!(attacked(&run).len() > swings, "{name}: it fights on");
        dir.cleanup().expect("cleaned up");
    }
    // The player's own attack under way, with nothing for Auto-Combat to fight.
    let (mut run, mut dir) = rig("stop-players-own", &[], Vec::new(), ScriptedFights::new(1));
    switch(&mut run, BotFeature::Combat);
    run.advance(1.0);
    run.world_mut().combat.repeat_attacking = true;
    run.host().ask_automation(Ask::Pause);
    run.advance(0.2);
    assert_eq!(cancels(&run), 0, "the player's attack is left alone");
    dir.cleanup().expect("cleaned up");
}

/// A monster that runs off past the range is not run after: the client's own repeat, which has no
/// range, ends with the fight's hold on it. So with a range about as far as the client looks.
#[test]
fn a_monster_that_ran_past_the_range_is_attacked_no_more_by_the_clients_own_repeat() {
    use pyreal_client_model::{player::option::AUTO_REPEAT_ATTACK, Request};
    let drudge = 0x8000_05F3;
    // 36 metres off, past 20 and the 3 a monster is kept past it; and 65, past 58 and the 3.
    for (range, off) in [("range = 20", 0.15), ("range = 58", 0.27)] {
        let (mut run, mut dir) = rig(
            "past-range",
            &[("auto-combat.toml", range)],
            vec![monster(drudge, "Training Dummy", (0.005, 0.0), 1_000_000)],
            ScriptedFights::new(1),
        );
        let w = run.world_mut();
        let _ = w.player_system.options.set(AUTO_REPEAT_ATTACK, false);
        w.always_repeat_attacks(true);
        assert!(
            run.world().repeats_attacks_itself(),
            "rig: the option is off"
        );
        switch(&mut run, BotFeature::Combat);
        let mut waited = 0;
        while attacked(&run).len() < 3 {
            run.advance(0.05);
            waited += 1;
            assert!(waited < 400, "{range}: it attacks: {:?}", run.sent());
        }
        run.move_object(drudge, HERE.0 + off, HERE.1);
        run.advance(0.3);
        let swings = attacked(&run).len();
        run.advance(8.0);
        assert_eq!(attacked(&run).len(), swings, "{range}: no attack past it");
        let cancels = run
            .requests()
            .iter()
            .filter(|r| matches!(r, Request::CancelAttack(_)))
            .count();
        assert_eq!(cancels, 1, "{range}: one abort");
        run.move_object(drudge, HERE.0 + 0.005, HERE.1);
        run.advance(5.0);
        assert!(attacked(&run).len() > swings, "{range}: it fights on");
        dir.cleanup().expect("cleaned up");
    }
}
