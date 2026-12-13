//! Auto-Heal in the client over the scripted world: kits used on the character, potions and food
//! drunk and eaten, heal spells cast, each only when the character can use it; the hold, the
//! gate, its place before Auto-Buff, and the list following a new skill and a new item.

use pyreal_automation::LineKind;
use pyreal_plugin_api::{BotFeature, BotRule, PolicyOrigin, PolicySource, WorldPolicy};
use pyreal_plugin_host::automation::Ask;
use pyreal_rules::weenie::{bitfield, item_type};
use pyreal_testkit::plugins::{PluginRun, ScriptedObject, SCRIPTED_PLAYER};

const WAND: u32 = 0x5000_0101;
const KIT: u32 = 0x5000_0201;
const POTION: u32 = 0x5000_0202;
const APPLE: u32 = 0x5000_0203;
const RATIONS: u32 = 0x5000_0204;
const HELD: u32 = 0x0100_0000;

/// The scripted table's Heal Self I, Revitalize Self I and Stamina to Mana Self I as the game
/// files them.
const HEAL_SPELLS: &[(u32, u32, &str, i32)] = &[
    (15, 3, "Restores 8-15 points of the caster's Health.", 1),
    (1177, 3, "Restores 11-20 points of the caster's Stamina.", 1),
    (
        1676,
        4,
        "Drains one-half of the caster's Stamina and gives 75% of that to his/her Mana.",
        1,
    ),
];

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

/// A healing kit in the pack: used from the pack on oneself or another, its bonus to Healing 40
/// (the scripted server restores that much health).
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
        // From the pack, on oneself or someone near.
        useability: Some(0x0008 | (0x0022 << 16)),
        target_type: Some(item_type::CREATURE),
        ..ScriptedObject::default()
    }
}

fn potion() -> ScriptedObject {
    ScriptedObject {
        id: POTION,
        name: "Health Potion".into(),
        obj_type: item_type::FOOD,
        container: Some(SCRIPTED_PLAYER),
        ints: vec![(89, 2), (90, 50)],
        stack: Some(5),
        value: 20,
        useability: Some(0x0002),
        ..ScriptedObject::default()
    }
}

fn apple() -> ScriptedObject {
    ScriptedObject {
        id: APPLE,
        name: "Apple".into(),
        obj_type: item_type::FOOD,
        container: Some(SCRIPTED_PLAYER),
        ints: vec![(89, 4), (90, 10)],
        stack: Some(12),
        value: 2,
        useability: Some(0x0002),
        ..ScriptedObject::default()
    }
}

/// Food whose name says it restores stamina.
fn rations() -> ScriptedObject {
    ScriptedObject {
        id: RATIONS,
        name: "Field Rations".into(),
        class: 9_999,
        ..apple()
    }
}

/// A scripted character with `objects`, its heals and casts landing, health 100 of 400.
fn run_with(objects: Vec<ScriptedObject>, heal_spells: bool) -> PluginRun {
    let mut run = if heal_spells {
        PluginRun::new().with_heal_spells(HEAL_SPELLS)
    } else {
        PluginRun::new()
    };
    run.casts_land(true);
    run.heals_land(true);
    run.scripted_world("Alba", objects);
    run.set_vitals((100, 400), (400, 400), (400, 400));
    run
}

fn on(run: &mut PluginRun) {
    run.host()
        .ask_automation(Ask::Switch(BotFeature::Vitals, true));
}

fn health(run: &mut PluginRun) -> u32 {
    run.world_mut()
        .player_qualities()
        .and_then(|q| q.attributes.as_ref())
        .and_then(|a| a.health)
        .map_or(0, |h| h.current_level)
}

fn row(run: &mut PluginRun) -> pyreal_automation::Report {
    run.host()
        .automation()
        .expect("engine")
        .status()
        .feature(BotFeature::Vitals)
        .expect("Auto-Heal's row")
        .report
        .clone()
}

fn notes(run: &mut PluginRun) -> Vec<String> {
    run.host()
        .automation()
        .expect("engine")
        .engine
        .log()
        .lines()
        .filter(|l| l.kind == LineKind::Note)
        .map(|l| l.text.clone())
        .collect()
}

fn kit_uses(run: &PluginRun) -> usize {
    let me = format!("use_with_target {KIT:#x} {SCRIPTED_PLAYER:#x}");
    run.sent().iter().filter(|s| **s == me).count()
}

fn potion_uses(run: &PluginRun) -> usize {
    let me = format!("use {POTION:#x}");
    run.sent().iter().filter(|s| **s == me).count()
}

#[test]
fn a_character_with_healing_uses_its_kit_on_itself_until_health_is_over_its_line() {
    let mut run = run_with(vec![kit(), potion()], false);
    run.set_skill("Healing", 400);
    // 180 missing: (400 + 40) * 1.1 against 360, a sure use.
    run.set_vitals((220, 400), (400, 400), (400, 400));
    on(&mut run);
    run.advance(20.0);
    // 220 to 240 or more: one use of 40.
    assert!(kit_uses(&run) >= 1, "{:?}", run.sent());
    assert_eq!(potion_uses(&run), 0, "the kit is first: {:?}", run.sent());
    assert!(health(&mut run) >= 240, "{}", health(&mut run));
    let r = row(&mut run);
    assert_eq!(
        r.doing.as_deref(),
        Some("Every vital it watches is above its line.")
    );
    let s = r.settings.expect("settings");
    assert!(
        s.starts_with("When health is under 60 percent in a fight or 95 percent between fights: Gifted Healing Kit ("),
        "{s}"
    );
}

#[test]
fn a_character_without_healing_drinks_its_potion_and_never_uses_the_kit() {
    let mut run = run_with(vec![kit(), potion()], false);
    run.untrain_skill("Healing");
    on(&mut run);
    run.advance(20.0);
    assert_eq!(kit_uses(&run), 0, "{:?}", run.sent());
    assert!(potion_uses(&run) >= 3, "{:?}", run.sent());
    assert!(health(&mut run) >= 240);
    let r = row(&mut run);
    assert!(r.notes.contains(
        &"Healing Kits need the Healing skill, which this character hasn't trained.".to_owned()
    ));
    assert!(notes(&mut run).contains(
        &"Auto-Heal: Healing Kits need the Healing skill, which this character hasn't trained."
            .to_owned()
    ));
}

#[test]
fn life_magic_casts_heal_self_and_moves_stamina_into_mana() {
    let mut run = run_with(vec![wand()], true);
    run.set_skill("Life Magic", 300);
    on(&mut run);
    run.advance(30.0);
    let me = format!("{SCRIPTED_PLAYER:#x}");
    let heals = run
        .sent()
        .iter()
        .filter(|s| **s == format!("cast 15 {me}") || **s == "cast 15")
        .count();
    assert!(heals >= 10, "Heal Self I's 15 at a time: {:?}", run.sent());
    assert!(health(&mut run) >= 240);
    // Mana low, stamina full: Stamina to Mana Self.
    run.set_vitals((400, 400), (400, 400), (50, 400));
    run.advance(5.0);
    assert!(
        run.sent().iter().any(|s| s.starts_with("cast 1676")),
        "{:?}",
        run.sent()
    );
}

#[test]
fn a_character_without_life_magic_never_casts_a_heal() {
    let mut run = run_with(vec![wand(), potion()], true);
    run.untrain_skill("Life Magic");
    on(&mut run);
    run.advance(20.0);
    assert!(
        run.sent().iter().all(|s| !s.starts_with("cast ")),
        "{:?}",
        run.sent()
    );
    assert!(potion_uses(&run) >= 3);
    assert!(row(&mut run).notes.contains(
        &"Life Magic spells need the Life Magic skill, which this character hasn't trained."
            .to_owned()
    ));
}

#[test]
fn a_vital_nothing_can_restore_says_so_on_the_row_and_in_the_log() {
    let mut run = run_with(vec![potion()], true);
    run.untrain_skill("Life Magic");
    run.untrain_skill("Healing");
    on(&mut run);
    run.advance(3.0);
    let want = "Nothing can restore stamina: no Healing, no stamina spells, no potions or food.";
    assert!(row(&mut run).notes.contains(&want.to_owned()));
    assert!(notes(&mut run).contains(&format!("Auto-Heal: {want}")));
}

#[test]
fn food_restores_stamina_when_its_name_says_so() {
    let mut run = run_with(vec![apple(), rations()], false);
    run.set_vitals((400, 400), (50, 400), (400, 400));
    on(&mut run);
    // Between fights stamina is refilled only under Top Off Stamina.
    run.host()
        .set_automation_option(BotFeature::Vitals, "stamina_idle_below", "95");
    run.advance(10.0);
    let rations = format!("use {RATIONS:#x}");
    assert!(run.sent().contains(&rations), "{:?}", run.sent());
    // An apple's name says nothing of stamina, so it is never eaten for it.
    let apple = format!("use {APPLE:#x}");
    assert!(!run.sent().contains(&apple), "{:?}", run.sent());
}

#[test]
fn the_hold_on_health_stops_healing_it_until_let_go() {
    let mut run = run_with(vec![potion()], false);
    on(&mut run);
    run.host()
        .ask_automation(Ask::Toggle(BotFeature::Vitals, 0, true));
    run.advance(10.0);
    assert_eq!(potion_uses(&run), 0, "{:?}", run.sent());
    let r = row(&mut run);
    assert!(r.toggles[0].on);
    assert!(r
        .settings
        .expect("settings")
        .contains("Health is held for now."));
    run.host()
        .ask_automation(Ask::Toggle(BotFeature::Vitals, 0, false));
    run.advance(10.0);
    assert!(potion_uses(&run) >= 1);
    assert!(!row(&mut run).toggles[0].on);
}

#[test]
fn the_gate_refuses_auto_heal_and_a_refusal_after_switching_on_stops_it() {
    let mut run = run_with(vec![potion()], false);
    let policy = |rule: BotRule| {
        let mut p = WorldPolicy::unpublished();
        p.published = true;
        p.default = pyreal_plugin_api::DomainRule::Allow;
        p.bots
            .rules
            .insert(BotFeature::Vitals.key().to_owned(), rule);
        p
    };
    let origin = PolicyOrigin::new(PolicySource::Server, None, Some(1));
    run.host()
        .set_world_policy_from(policy(BotRule::Deny), origin.clone());
    on(&mut run);
    run.advance(5.0);
    assert_eq!(potion_uses(&run), 0);
    assert!(run
        .printed()
        .iter()
        .any(|l| l.contains("This server does not allow Auto-Heal.")));
    run.host()
        .set_world_policy_from(policy(BotRule::Allow), origin.clone());
    on(&mut run);
    run.advance(3.0);
    let used = potion_uses(&run);
    assert!(used >= 1);
    // The heal domain denied while on: it stops before its next use.
    let mut p = policy(BotRule::Allow);
    p.automation.insert(
        pyreal_plugin_api::AutoDomain::Heal,
        pyreal_plugin_api::DomainRule::Deny,
    );
    run.host().set_world_policy_from(p, origin);
    run.set_vitals((100, 400), (400, 400), (400, 400));
    run.advance(10.0);
    assert!(potion_uses(&run) <= used + 1, "{:?}", run.sent());
    let status = run.host().automation().expect("engine").status();
    assert!(!status.feature(BotFeature::Vitals).expect("row").on);
}

#[test]
fn auto_heal_goes_before_auto_buff_in_the_client() {
    let mut run = run_with(vec![wand(), potion()], false);
    run.set_skill("Creature Enchantment", 400);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    on(&mut run);
    run.advance(15.0);
    let sent = run.sent();
    let drink = sent
        .iter()
        .position(|s| *s == format!("use {POTION:#x}"))
        .unwrap_or_else(|| panic!("a potion drunk: {sent:?}"));
    let cast = sent
        .iter()
        .position(|s| s.starts_with("cast "))
        .unwrap_or_else(|| panic!("a buff cast: {sent:?}"));
    assert!(drink < cast, "{sent:?}");
}

#[test]
fn the_list_follows_a_skill_trained_and_an_item_coming_into_the_pack() {
    let mut run = run_with(vec![], false);
    run.set_vitals((400, 400), (400, 400), (400, 400));
    on(&mut run);
    run.advance(2.0);
    let s = row(&mut run).settings.expect("settings");
    assert!(
        s.contains(
            "When health is under 60 percent in a fight or 95 percent between fights: nothing."
        ),
        "{s}"
    );
    run.spawn(vec![kit()]);
    run.advance(2.0);
    let s = row(&mut run).settings.expect("settings");
    assert!(!s.contains("Gifted Healing Kit"), "untrained: {s}");
    run.set_skill("Healing", 400);
    run.advance(2.0);
    let s = row(&mut run).settings.expect("settings");
    assert!(
        s.contains("When health is under 60 percent in a fight or 95 percent between fights: Gifted Healing Kit ("),
        "{s}"
    );
}

#[test]
fn the_games_line_for_a_failed_kit_has_it_used_again_and_never_set_aside() {
    use pyreal_testkit::plugins::ui_event;
    let mut run = run_with(vec![kit()], false);
    run.set_skill("Healing", 400);
    run.set_vitals((220, 400), (400, 400), (400, 400));
    // The kit never heals: the server says so in its line after each use.
    run.heals_land(false);
    on(&mut run);
    let mut said = 0;
    for _ in 0..80 {
        run.advance(0.25);
        while said < kit_uses(&run) {
            said += 1;
            run.server_says(&[ui_event(
                &pyreal_protocol::comms::CommunicationTextboxString {
                    text: "You fail to heal yourself. Your Gifted Healing Kit has 9 uses left."
                        .into(),
                    text_type: 0,
                },
            )]);
        }
    }
    assert!(kit_uses(&run) > 5, "{:?}", run.sent());
    assert!(
        !notes(&mut run)
            .iter()
            .any(|n| n.contains("did not restore")),
        "{:?}",
        notes(&mut run)
    );
}
