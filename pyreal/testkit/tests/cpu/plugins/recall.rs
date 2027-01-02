//! The recalls the client's automation makes by itself, through the real client over a scripted
//! world: Recall On Death by a spell once the character is back, Recall When Low On Components
//! stopping the run and recalling to the lifestone, and the recall chosen after the other stops.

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
    rig_of(PluginRun::new(), name, keep_hunting, objects)
}

/// [`rig`] of `run`.
fn rig_of(
    run: PluginRun,
    name: &str,
    keep_hunting: &str,
    objects: Vec<ScriptedObject>,
) -> (PluginRun, pyreal_dat::testing::ScratchDir) {
    let dir = pyreal_dat::testing::ScratchDir::new(name).expect("a scratch folder");
    let auto = dir.path().join("automation");
    std::fs::create_dir_all(&auto).expect("the automation folder");
    std::fs::write(auto.join("keep-hunting.toml"), keep_hunting).expect("the settings");
    let mut run = run.with_spells(&[(48, "Primary Portal Recall", 3)], true);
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

/// The first stack of tapers to come at sign-in read as all of them.
#[test]
fn a_pack_still_arriving_at_sign_in_is_not_low_on_components() {
    const SIDE_PACK: u32 = 0x8000_0011;
    let (mut run, _dir) = rig_of(
        PluginRun::new().packs_to_come(&[SIDE_PACK]),
        "low-at-sign-in",
        "recall_low_components = true\nlow_scarabs = 2\nlow_tapers = 10\n",
        vec![
            wand(),
            component(SCARABS, "Lead Scarab", 5),
            component(0x5000_0202, "Prismatic Taper", 4),
        ],
    );
    run.advance(3.0);
    assert!(!stopped(&mut run), "the side pack is still to come");
    run.pack_comes(SIDE_PACK, 136, 24, &[]);
    run.advance(3.0);
    assert!(stopped(&mut run), "4 tapers are all there are");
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
    // And it comes back paused at the next login, saying so.
    let kept = run
        .host()
        .automation()
        .expect("engine")
        .doc()
        .kept("automation");
    assert_eq!(kept["paused"].as_bool(), Some(true));
    assert!(
        kept["paused_why"]
            .as_str()
            .is_some_and(|w| w.contains("Low components (Lead Scarab 2)")),
        "{kept:?}"
    );
    assert_eq!(said(&run), 1, "{:?}", run.sent());
    // Refused (too busy with a cast, say), it is tried again 8 s on.
    run.advance(7.0);
    assert_eq!(said(&run), 2, "{:?}", run.sent());
    // It lands: no more tries, and the run doesn't fire again.
    run.teleport(START_NS + 10.0, START_EW + 10.0);
    run.advance(30.0);
    assert_eq!(said(&run), 2, "once it lands, no more");
    // Started again while still low: it goes on and says so once.
    let restart = |run: &mut PluginRun| {
        run.host()
            .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
        run.advance(20.0);
    };
    let still = |run: &PluginRun| {
        run.printed()
            .iter()
            .filter(|l| l.contains("Components remain low (Lead Scarab 2)."))
            .count()
    };
    restart(&mut run);
    assert!(!stopped(&mut run));
    assert_eq!((said(&run), still(&run)), (2, 1), "{:?}", run.printed());
    // Restocked and low again, it stops and recalls again.
    for n in [5, 1] {
        if let Some(w) = run
            .world_mut()
            .weenie_mut(pyreal_primitives::ObjectId(SCARABS))
        {
            w.pwd.stack_size = Some(n);
        }
        run.advance(2.0);
    }
    assert!(stopped(&mut run));
    assert_eq!(said(&run), 3, "{:?}", run.sent());
}

/// Int property 5, the burden carried.
const BURDEN: u32 = 5;

fn stopped(run: &mut PluginRun) -> bool {
    matches!(
        run.host().automation().expect("engine").engine.phase(),
        pyreal_automation::Phase::Stopped(_)
    )
}

fn said(run: &PluginRun, text: &str) -> usize {
    run.printed().iter().filter(|l| l.contains(text)).count()
}

/// A character with nothing carried whose burden then goes far over what it can carry.
fn overburden(run: &mut PluginRun) {
    run.set_player_int(BURDEN, 0);
    run.advance(2.0);
    run.set_player_int(BURDEN, 1_000_000);
    run.advance(4.0);
}

const ENCUMBERED: &str = "stop_encumbered = true\nencumbered_at = 150\n";

#[test]
fn too_encumbered_stops_the_run_and_casts_the_chosen_recall_until_it_lands() {
    let (mut run, _dir) = rig(
        "encumbered-recall",
        &format!("{ENCUMBERED}encumbered_recall = \"48\"\n"),
        vec![wand()],
    );
    overburden(&mut run);
    assert!(stopped(&mut run));
    assert_eq!(
        said(&run, "Macro stopped, casting Primary Portal Recall."),
        1,
        "{:?}",
        run.printed()
    );
    // Peace from the stop first, then magic mode again and the cast.
    run.advance(2.0);
    let first = recalls(&run);
    assert!(first >= 1, "{:?}", run.sent());
    run.advance(5.0);
    assert!(recalls(&run) > first, "tried again");
    run.teleport(START_NS + 10.0, START_EW + 10.0);
    run.advance(4.0);
    let landed = recalls(&run);
    run.advance(30.0);
    assert_eq!(recalls(&run), landed, "once it lands, no more");
    // Started again as encumbered as before: it goes on, with no second recall.
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(20.0);
    assert!(!stopped(&mut run));
    assert_eq!(recalls(&run), landed);
}

#[test]
fn a_stop_with_no_recall_and_no_stop_at_all_cast_nothing() {
    let (mut run, _dir) = rig("encumbered-stop", ENCUMBERED, vec![wand()]);
    overburden(&mut run);
    assert!(stopped(&mut run));
    run.advance(20.0);
    assert_eq!(recalls(&run), 0);
    let (mut run, _dir) = rig("encumbered-off", "", vec![wand()]);
    overburden(&mut run);
    run.advance(20.0);
    assert!(!stopped(&mut run), "off until the player turns it on");
    assert_eq!(recalls(&run), 0);
}

#[test]
fn a_recall_not_known_or_not_allowed_says_so_and_the_run_stays_stopped() {
    let (mut run, _dir) = rig(
        "encumbered-unknown",
        &format!("{ENCUMBERED}encumbered_recall = \"2647\"\n"),
        vec![wand()],
    );
    overburden(&mut run);
    assert!(stopped(&mut run));
    assert_eq!(
        said(&run, "You have not learned Secondary Portal Recall."),
        1
    );
    let (mut run, _dir) = rig(
        "encumbered-denied",
        &format!("{ENCUMBERED}encumbered_recall = \"lifestone\"\n"),
        vec![wand()],
    );
    let mut p = pyreal_plugin_api::WorldPolicy::unpublished();
    p.published = true;
    p.default = pyreal_plugin_api::DomainRule::Allow;
    p.automation.insert(
        pyreal_plugin_api::AutoDomain::Nav,
        pyreal_plugin_api::DomainRule::Deny,
    );
    run.host().set_world_policy(p);
    overburden(&mut run);
    assert!(stopped(&mut run));
    assert_eq!(said(&run, "This server does not allow automated travel"), 1);
    run.advance(20.0);
    assert!(!run.sent().iter().any(|s| s == "TeleToLifestone"));
}

#[test]
fn stop_calls_a_recall_under_way_off() {
    let (mut run, _dir) = rig(
        "encumbered-called-off",
        &format!("{ENCUMBERED}encumbered_recall = \"lifestone\"\n"),
        vec![wand()],
    );
    overburden(&mut run);
    let sent = |run: &PluginRun| {
        run.sent()
            .iter()
            .filter(|s| *s == "TeleToLifestone")
            .count()
    };
    assert_eq!(sent(&run), 1);
    run.host().ask_automation(Ask::StopAll);
    run.advance(30.0);
    assert_eq!(sent(&run), 1);
    assert_eq!(said(&run, "Recall canceled."), 1);
}

#[test]
fn low_kits_and_high_vitae_stop_the_run_and_recall() {
    let kit = |id: u32| ScriptedObject {
        id,
        name: "Plain Healing Kit".into(),
        obj_type: item_type::MISC,
        bitfield: pyreal_rules::weenie::bitfield::HEALER,
        container: Some(SCRIPTED_PLAYER),
        ints: vec![(89, 2), (90, 40)],
        value: 20,
        useability: Some(0x0008 | (0x0022 << 16)),
        target_type: Some(item_type::CREATURE),
        ..ScriptedObject::default()
    };
    let home = |run: &PluginRun| run.sent().iter().any(|s| s == "TeleToLifestone");
    let (mut run, _dir) = rig(
        "low-kits",
        "stop_low_kits = true\nlow_kits = 1\nlow_kits_recall = \"lifestone\"\n",
        vec![wand(), kit(0x5000_0301), kit(0x5000_0302)],
    );
    run.set_skill("Healing", 200);
    run.advance(6.0);
    assert!(!stopped(&mut run), "two kits are over the line");
    run.remove(0x5000_0302);
    run.advance(6.0);
    assert!(stopped(&mut run));
    assert!(home(&run), "{:?}", run.sent());

    let (mut run, _dir) = rig(
        "high-vitae",
        "stop_vitae = true\nvitae_at = 10\nvitae_recall = \"lifestone\"\n",
        vec![wand()],
    );
    run.advance(6.0);
    run.come_back(START_NS, START_EW, 0.95);
    run.advance(20.0);
    assert!(!stopped(&mut run), "5 percent is under the line");
    run.come_back(START_NS, START_EW, 0.90);
    run.advance(20.0);
    assert!(stopped(&mut run));
    assert!(home(&run), "{:?}", run.sent());
}
