//! The recalls the client's automation makes by itself, through the real client over a scripted
//! world: Recall On Death by a spell once the character is back, and Recall When Low On
//! Components stopping the run and recalling to the lifestone.

use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::Ask;
use pyreal_rules::weenie::item_type;
use pyreal_testkit::plugins::{PluginRun, ScriptedObject, SCRIPTED_PLAYER, START_EW, START_NS};

const SCARABS: u32 = 0x5000_0201;

fn wand() -> ScriptedObject {
    ScriptedObject {
        id: 0x5000_0101,
        name: "Bone Wand".into(),
        obj_type: item_type::CASTER,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(0x0100_0000),
        worn: true,
        value: 50,
        ..ScriptedObject::default()
    }
}

fn component(id: u32, name: &str, stack: u16) -> ScriptedObject {
    ScriptedObject {
        id,
        name: name.into(),
        obj_type: item_type::SPELL_COMPONENTS,
        container: Some(SCRIPTED_PLAYER),
        stack: Some(stack),
        max_stack: Some(1000),
        value: 1,
        ..ScriptedObject::default()
    }
}

/// A caster whose `[keep_hunting]` settings are `keep_hunting`, Auto-Buff on.
fn rig(
    name: &str,
    keep_hunting: &str,
    objects: Vec<ScriptedObject>,
) -> (PluginRun, pyreal_dat::testing::ScratchDir) {
    let dir = pyreal_dat::testing::ScratchDir::new(name).expect("a scratch folder");
    let auto = dir.path().join("automation");
    std::fs::create_dir_all(&auto).expect("the automation folder");
    std::fs::write(auto.join("keep-hunting.toml"), keep_hunting).expect("the settings");
    let mut run = PluginRun::new().with_spells(&[(48, "Primary Portal Recall", 3)], true);
    run.casts_land(true);
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    run.scripted_world("Alba", objects);
    run.set_skill("Creature Enchantment", 400);
    run.set_skill("Item Enchantment", 400);
    run.set_vitals((100, 100), (100, 100), (100, 100));
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(1.0);
    (run, dir)
}

fn recalls(run: &PluginRun) -> usize {
    run.sent()
        .iter()
        .filter(|s| s.starts_with("cast 48"))
        .count()
}

#[test]
fn recall_on_death_casts_the_chosen_spell_once_back_and_stops_when_it_lands() {
    let (mut run, _dir) = rig(
        "recall-on-death",
        "recall_after_death = \"spell\"\nrecall_spell = 48\n",
        vec![wand()],
    );
    assert!(run
        .host()
        .automation()
        .expect("engine")
        .engine
        .is_on(BotFeature::SelfBuff));
    assert_eq!(recalls(&run), 0);
    run.set_vitals((0, 100), (100, 100), (100, 100));
    run.die();
    run.advance(1.0);
    run.come_back(START_NS, START_EW, 0.95);
    run.advance(3.0);
    assert_eq!(recalls(&run), 0, "five seconds back first");
    run.advance(3.0);
    assert_eq!(recalls(&run), 1, "{:?}", run.sent());
    run.advance(4.5);
    assert_eq!(recalls(&run), 2, "tried again after 4 s");
    // The recall lands: a new landblock, three seconds out of portal space.
    run.teleport(START_NS + 10.0, START_EW + 10.0);
    run.advance(4.0);
    assert_eq!(recalls(&run), 2);
    assert!(
        run.printed()
            .iter()
            .any(|l| l.contains("Recalled after the death.")),
        "{:?}",
        run.printed()
    );
    run.advance(10.0);
    assert_eq!(recalls(&run), 2);
}

#[test]
fn with_no_recall_chosen_a_death_never_recalls() {
    let (mut run, _dir) = rig("no-recall", "after_death = \"go_back\"\n", vec![wand()]);
    run.set_vitals((0, 100), (100, 100), (100, 100));
    run.die();
    run.advance(1.0);
    run.come_back(START_NS, START_EW, 0.95);
    run.advance(20.0);
    assert_eq!(recalls(&run), 0);
}

#[test]
fn low_components_stop_the_run_and_recall_to_the_lifestone_until_it_lands() {
    let (mut run, _dir) = rig(
        "low-components",
        "recall_low_components = true\nlow_scarabs = 2\nlow_tapers = 10\n",
        vec![
            wand(),
            component(SCARABS, "Lead Scarab", 5),
            component(0x5000_0202, "Prismatic Taper", 40),
        ],
    );
    run.advance(6.0);
    let said = |run: &PluginRun| {
        run.sent()
            .iter()
            .filter(|s| *s == "TeleToLifestone")
            .count()
    };
    let lines = |run: &mut PluginRun| -> Vec<String> {
        run.host()
            .automation()
            .expect("engine")
            .engine
            .log()
            .lines()
            .map(|l| l.text.clone())
            .collect()
    };
    assert!(!lines(&mut run)
        .iter()
        .any(|l| l.starts_with("Low components")));
    if let Some(w) = run
        .world_mut()
        .weenie_mut(pyreal_primitives::ObjectId(SCARABS))
    {
        w.pwd.stack_size = Some(2);
    }
    run.advance(2.0);
    let log = lines(&mut run);
    assert!(
        log.contains(
            &"Low components (Lead Scarab 2). Macro stopped, recalling to the lifestone."
                .to_owned()
        ),
        "{log:?}"
    );
    // Stopped as RynthAi stops the macro, not paused: off until the player starts it again.
    let phase = run.host().automation().expect("engine").engine.phase();
    assert!(
        matches!(phase, pyreal_automation::Phase::Stopped(_)),
        "{phase:?}"
    );
    assert_eq!(said(&run), 1, "{:?}", run.sent());
    // Refused (too busy with a cast, say), it is tried again 8 s on.
    run.advance(7.0);
    assert_eq!(said(&run), 2, "{:?}", run.sent());
    // It lands: no more tries, and the run doesn't fire again.
    run.teleport(START_NS + 10.0, START_EW + 10.0);
    run.advance(30.0);
    assert_eq!(said(&run), 2, "once a run");
}
