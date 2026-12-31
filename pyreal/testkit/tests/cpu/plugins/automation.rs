//! The automation engine in the client: the host runs it each frame over a scripted world, its
//! requests reach it once each, the player's input holds its casting, its log opens for each
//! character, and Auto-Buff and Recharge Items work through the host's own actions.

use pyreal_automation::controller::Hold;
use pyreal_automation::{InputKind, LineKind, Phase};
use pyreal_plugin_api::{BotFeature, BotRule, PolicyOrigin, PolicySource, WorldPolicy};
use pyreal_plugin_host::automation::Ask;
use pyreal_rules::weenie::item_type;
use pyreal_testkit::plugins::{PluginRun, ScriptedObject, ScriptedPregame, SCRIPTED_PLAYER};

const WAND: u32 = 0x5000_0101;
const CHARGE: u32 = 0x5000_0102;
/// Where a caster is held.
const HELD: u32 = 0x0100_0000;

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

/// A scripted character holding a wand, with Creature Enchantment at 400, its casts landing.
fn caster_run() -> PluginRun {
    let mut run = PluginRun::new();
    run.casts_land(true);
    run.scripted_world("Alba", vec![wand()]);
    run.set_skill("Creature Enchantment", 400);
    run
}

fn casts(run: &PluginRun) -> Vec<String> {
    run.sent()
        .into_iter()
        .filter(|s| s.starts_with("cast "))
        .collect()
}

fn lines(run: &mut PluginRun, kind: LineKind) -> Vec<String> {
    run.host()
        .automation()
        .expect("an engine for the character")
        .engine
        .log()
        .lines()
        .filter(|l| l.kind == kind)
        .map(|l| l.text.clone())
        .collect()
}

fn count(run: &mut PluginRun, kind: LineKind, text: &str) -> usize {
    lines(run, kind).iter().filter(|l| *l == text).count()
}

#[test]
fn auto_buff_switched_on_casts_the_standard_profile_and_its_row_says_so() {
    let mut run = caster_run();
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(30.0);
    // Strength Self at its best, Might of the Lugians (difficulty 300), then Armor Self and
    // Blade Protection Self, each once.
    let me = format!("{SCRIPTED_PLAYER:#x}");
    assert_eq!(
        casts(&run),
        [
            format!("cast 2087 {me}"),
            format!("cast 1133 {me}"),
            format!("cast 2215 {me}")
        ]
    );
    let sent = run.sent();
    assert!(
        sent.iter().any(|s| s.starts_with("ChangeCombatMode")),
        "into magic mode first: {sent:?}"
    );
    let status = run.host().automation().expect("engine").status();
    let row = status.feature(BotFeature::SelfBuff).expect("row");
    assert!(row.on);
    assert_eq!(
        row.report.settings.as_deref(),
        Some("Profile Standard. Rebuff 5 minutes before a buff ends.")
    );
    assert_eq!(
        row.report.doing.as_deref(),
        Some("Next is Might of the Lugians in 20 minutes.")
    );
    assert_eq!(status.phase, Phase::Running);
    // Back to peace once the round is done.
    assert!(lines(&mut run, LineKind::Decision)
        .contains(&"Auto-Buff finished: 3 buffs were cast.".to_owned()));
}

#[test]
fn each_request_reaches_the_engine_exactly_once() {
    let mut run = caster_run();
    let ask = |run: &mut PluginRun, a: Ask| {
        run.host().ask_automation(a);
        run.advance(2.0);
    };
    ask(&mut run, Ask::Switch(BotFeature::SelfBuff, true));
    ask(&mut run, Ask::Pause);
    ask(&mut run, Ask::Resume);
    ask(&mut run, Ask::StopAll);
    ask(&mut run, Ask::Switch(BotFeature::SelfBuff, true));
    ask(&mut run, Ask::Panic);
    run.advance(5.0);
    assert_eq!(
        count(
            &mut run,
            LineKind::Note,
            "Auto-Buff was turned on, with Auto-Heal."
        ),
        2
    );
    assert_eq!(count(&mut run, LineKind::Stop, "Paused by you."), 1);
    assert_eq!(count(&mut run, LineKind::Note, "Resumed by you."), 1);
    assert_eq!(count(&mut run, LineKind::Stop, "Stopped by you."), 1);
    assert_eq!(
        count(
            &mut run,
            LineKind::Stop,
            "Stopped by the panic key. Peace mode was asked for."
        ),
        1
    );
    let status = run.host().automation().expect("engine").status();
    assert!(!status.feature(BotFeature::SelfBuff).expect("row").on);
}

#[test]
fn auto_buff_casts_while_the_player_moves() {
    let mut run = caster_run();
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    // The player keeps moving the whole time.
    for _ in 0..130 {
        run.player_moves();
        run.advance(0.1);
    }
    assert_eq!(casts(&run).len(), 3, "every buff: {:?}", run.sent());
    let status = run.host().automation().expect("engine").status();
    assert_eq!(status.held, Some(pyreal_automation::Held::Controls));
    run.advance(3.1);
    let status = run.host().automation().expect("engine").status();
    assert_eq!(status.held, None);
    // A click on the world from the interface moves nothing and takes no controls.
    run.host().note_automation_input(InputKind::WorldClick);
    run.advance(0.1);
    let status = run.host().automation().expect("engine").status();
    assert_eq!(status.held, None);
}

#[test]
fn a_player_who_attacks_casts_or_turns_the_camera_standing_still_takes_no_controls() {
    let mut run = caster_run();
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    // An attack or a cast every two seconds for twenty seconds, without a step.
    for _ in 0..10 {
        run.host().note_automation_input(InputKind::Action);
        run.advance(2.0);
        let status = run.host().automation().expect("engine").status();
        assert_eq!(status.held, None);
    }
    assert!(!casts(&run).is_empty(), "casting went on: {:?}", run.sent());
    // Nor does the player turning the camera.
    run.host().note_automation_input(InputKind::Camera);
    run.advance(0.1);
    let status = run.host().automation().expect("engine").status();
    assert_eq!(status.held, None);
}

#[test]
fn a_spell_the_player_casts_by_hand_holds_automations_casts_for_three_seconds() {
    let mut run = caster_run();
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    for _ in 0..200 {
        run.advance(0.1);
        if !casts(&run).is_empty() {
            break;
        }
    }
    assert_eq!(casts(&run).len(), 1, "{:?}", run.sent());
    let engine_hold = |run: &mut PluginRun| run.host().automation().expect("engine").engine.hold();
    // The first of three buffs is its own and starts no wait; the player casts after it.
    assert_ne!(engine_hold(&mut run), Some(Hold::HandCast));
    run.player_casts(2);
    assert_eq!(casts(&run).len(), 2, "{:?}", run.sent());
    run.advance(2.8);
    assert_eq!(casts(&run).len(), 2, "{:?}", run.sent());
    assert_eq!(engine_hold(&mut run), Some(Hold::HandCast));
    run.advance(8.0);
    assert_eq!(casts(&run).len(), 4, "the other two: {:?}", run.sent());
}

#[test]
fn a_player_who_keeps_moving_keeps_the_hold_until_three_seconds_after_stopping() {
    let mut run = caster_run();
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    // A key held, or the run lock on, for twenty seconds: pressed once, never again.
    run.player_moves();
    run.player_keeps_moving(true);
    for _ in 0..20 {
        run.advance(1.0);
        let status = run.host().automation().expect("engine").status();
        assert_eq!(status.held, Some(pyreal_automation::Held::Controls));
    }
    // The hold is 3 seconds from the last movement.
    run.player_keeps_moving(false);
    run.advance(2.5);
    let held = |run: &mut PluginRun| run.host().automation().expect("engine").status().held;
    assert_eq!(
        held(&mut run),
        Some(pyreal_automation::Held::Controls),
        "2.5 s after"
    );
    run.advance(1.0);
    assert_eq!(held(&mut run), None, "3.5 s after");
}

#[test]
fn a_second_login_opens_the_log_for_the_new_character() {
    let mut dir = pyreal_dat::testing::ScratchDir::new("automation-log").expect("a scratch folder");
    let mut run = PluginRun::new();
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    run.scripted_pregame(ScriptedPregame {
        characters: vec![(0x5000_0001, "Alba".into()), (0x5000_0002, "Bryn".into())],
        still_in_world: Vec::new(),
        objects: vec![wand()],
    });
    run.log_on("Alba");
    run.advance(1.0);
    assert_eq!(run.host().automation().expect("engine").character, "Alba");
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(1.0);
    let alba = dir.path().join("automation").join("Alba.log");
    let text = std::fs::read_to_string(&alba).expect("Alba's log");
    assert!(
        text.contains("Auto-Buff was turned on, with Auto-Heal."),
        "{text}"
    );
    run.log_off();
    run.advance(1.0);
    assert!(
        run.host().automation().is_none(),
        "no engine at the character list"
    );
    run.log_on("Bryn");
    run.advance(1.0);
    let n = run.host().automation().expect("engine");
    assert_eq!(n.character, "Bryn");
    assert!(
        !n.status().feature(BotFeature::SelfBuff).expect("row").on,
        "the last character's switches stay with it"
    );
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(1.0);
    let bryn = std::fs::read_to_string(dir.path().join("automation").join("Bryn.log"))
        .expect("Bryn's log");
    assert!(bryn.contains("Auto-Buff was turned on, with Auto-Heal."));
    let alba_after = std::fs::read_to_string(&alba).expect("Alba's log");
    assert_eq!(alba_after, text, "nothing of Bryn's in Alba's log");
    dir.cleanup().expect("cleaned up");
}

#[test]
fn the_gate_refuses_auto_buff_then_allows_it_then_at_the_keyboard_waits_while_the_player_is_away() {
    let mut run = caster_run();
    let policy = |rule: BotRule, minutes: u32| {
        let mut p = WorldPolicy::unpublished();
        p.published = true;
        p.default = pyreal_plugin_api::DomainRule::Allow;
        p.bots
            .rules
            .insert(BotFeature::SelfBuff.key().to_owned(), rule);
        p.bots.attended_minutes = minutes;
        p
    };
    let origin = PolicyOrigin::new(PolicySource::Server, None, Some(1));
    run.host()
        .set_world_policy_from(policy(BotRule::Deny, 10), origin.clone());
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(3.0);
    assert!(casts(&run).is_empty());
    assert!(run
        .printed()
        .iter()
        .any(|l| l.contains("This server blocks Auto-Buff.")));
    run.host()
        .set_world_policy_from(policy(BotRule::Allow, 10), origin.clone());
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(3.0);
    assert!(!casts(&run).is_empty(), "allowed: casting");
    // At the keyboard for a minute: after a minute with no key or click, it waits.
    run.host()
        .set_world_policy_from(policy(BotRule::Attended, 1), origin);
    run.advance(70.0);
    let before = casts(&run).len();
    let status = run.host().automation().expect("engine").status();
    // Auto-Heal came with Auto-Buff and the world lets it run, so the line is Auto-Heal's.
    assert!(status.feature(BotFeature::SelfBuff).expect("row").away);
    run.advance(30.0);
    assert_eq!(casts(&run).len(), before, "nothing cast while away");
    run.host().note_automation_input(InputKind::Other);
    run.advance(1.0);
    let status = run.host().automation().expect("engine").status();
    assert!(!status.feature(BotFeature::SelfBuff).expect("row").away);
}

#[test]
fn recharge_items_reads_the_wands_mana_and_refills_it_from_a_charge_in_the_pack() {
    let mut run = PluginRun::new();
    run.casts_land(true);
    run.scripted_world(
        "Alba",
        vec![
            ScriptedObject {
                ints: vec![(107, 100), (108, 1000)],
                ..wand()
            },
            ScriptedObject {
                id: CHARGE,
                name: "Moderate Mana Charge".into(),
                obj_type: item_type::MANASTONE,
                container: Some(SCRIPTED_PLAYER),
                ints: vec![(107, 5000)],
                value: 10,
                // Used from the pack on oneself or on an item in the pack, as a retail stone is.
                useability: Some(0x0008 | ((0x0002 | 0x0008) << 16)),
                target_type: Some(
                    item_type::REDIRECTABLE_ITEM_ENCHANTMENT_TARGET | item_type::CREATURE,
                ),
                ..ScriptedObject::default()
            },
        ],
    );
    run.set_skill("Creature Enchantment", 400);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    // Reads go beside the turn, the first a few seconds in and the next 5 s after.
    run.advance(20.0);
    let sent = run.sent();
    let read = sent
        .iter()
        .position(|s| *s == format!("appraise {WAND:#x}"))
        .unwrap_or_else(|| panic!("the wand's mana read: {sent:?}"));
    let refill = sent
        .iter()
        .position(|s| *s == format!("use_with_target {CHARGE:#x} {SCRIPTED_PLAYER:#x}"))
        .unwrap_or_else(|| panic!("the charge used on the character: {sent:?}"));
    assert!(read < refill);
    // The scripted wand's mana does not rise: the charge is set aside after one refill, and the
    // row says no source is left.
    let refills = sent
        .iter()
        .filter(|s| s.starts_with("use_with_target"))
        .count();
    assert_eq!(refills, 1, "{sent:?}");
    let notes = lines(&mut run, LineKind::Note).join("\n");
    assert!(
        notes.contains("Auto-Buff: Moderate Mana Charge did not refill Bone Wand."),
        "{notes}"
    );
    let status = run.host().automation().expect("engine").status();
    let row = status.feature(BotFeature::SelfBuff).expect("row");
    assert!(
        row.report.notes.contains(
            &"Bone Wand is low on mana and no charged mana stone or Mana Charge is in the pack."
                .to_owned()
        ),
        "{:?}",
        row.report.notes
    );
}

#[test]
fn an_item_buff_goes_on_the_worn_armour_through_the_clients_targeted_cast() {
    const COAT: u32 = 0x5000_0103;
    const IMPENETRABILITY: u32 = 51;
    let mut run = PluginRun::new().with_item_spells(&[(IMPENETRABILITY, "Impenetrability I")]);
    run.casts_land(true);
    run.scripted_world(
        "Alba",
        vec![
            wand(),
            ScriptedObject {
                id: COAT,
                name: "Chainmail Coat".into(),
                obj_type: item_type::ARMOR,
                // As a worn item's description has it: a spell may be cast at it.
                bitfield: pyreal_rules::weenie::bitfield::ATTACKABLE,
                container: Some(SCRIPTED_PLAYER),
                locations: Some(0x0000_0200),
                worn: true,
                value: 100,
                ..ScriptedObject::default()
            },
        ],
    );
    run.set_skill("Creature Enchantment", 400);
    run.set_skill("Item Enchantment", 400);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(30.0);
    let on_coat = format!("cast {IMPENETRABILITY} {COAT:#x}");
    assert_eq!(
        casts(&run).iter().filter(|c| **c == on_coat).count(),
        1,
        "{:?}",
        run.sent()
    );
    assert!(lines(&mut run, LineKind::Decision)
        .contains(&"Auto-Buff: casting Impenetrability I on Chainmail Coat.".to_owned()));
}

/// A run on a server that answers as GDLE does, its character in two pieces of armor and knowing
/// two armor spells that land on all of it.
fn on_gdle() -> PluginRun {
    let mut run =
        PluginRun::new().with_armor_spells(&[(51, "Impenetrability I"), (1481, "Acid Bane I")]);
    run.casts_land(true);
    run.answers_as_gdle();
    let piece = |id: u32, name: &str, at: u32| ScriptedObject {
        id,
        name: name.into(),
        obj_type: item_type::ARMOR,
        bitfield: pyreal_rules::weenie::bitfield::ATTACKABLE,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(at),
        worn: true,
        value: 100,
        ..ScriptedObject::default()
    };
    run.scripted_world(
        "Alba",
        vec![
            wand(),
            piece(0x5000_0103, "Chainmail Coat", 0x0000_0200),
            piece(0x5000_0104, "Chainmail Leggings", 0x0000_2000),
        ],
    );
    run.set_skill("Creature Enchantment", 400);
    run.set_skill("Item Enchantment", 400);
    run
}

fn armor_casts(run: &PluginRun) -> Vec<String> {
    let me = format!("{SCRIPTED_PLAYER:#x}");
    casts(run)
        .into_iter()
        .filter(|c| *c == format!("cast 51 {me}") || *c == format!("cast 1481 {me}"))
        .collect()
}

#[test]
fn banes_are_cast_once_on_a_server_whose_appraisals_leave_out_what_is_cast_on_an_item() {
    let mut run = on_gdle();
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(120.0);
    assert!(
        run.sent().iter().any(|s| s == "appraise 0x50000103"),
        "the coat is read again after the cast"
    );
    let me = format!("{SCRIPTED_PLAYER:#x}");
    assert_eq!(
        armor_casts(&run),
        [format!("cast 51 {me}"), format!("cast 1481 {me}")]
    );
}

#[test]
fn a_bane_refused_with_an_acknowledgement_of_0_is_cast_again() {
    let mut run = on_gdle();
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    while armor_casts(&run).is_empty() {
        run.advance(0.05);
    }
    // The first bane landed; the next is refused as too busy.
    run.advance(0.05);
    run.fail_casts([0x001D]);
    run.advance(60.0);
    let me = format!("{SCRIPTED_PLAYER:#x}");
    let sent = armor_casts(&run);
    assert_eq!(sent.len(), 3, "{sent:?}");
    assert_eq!(
        sent[1..],
        [format!("cast 1481 {me}"), format!("cast 1481 {me}")]
    );
}

/// Low-Power Mode follows the running engine as the shell does each frame: with RynthSuite's
/// Low-Power Background Mode on and the window in the background it is on with nothing running, at
/// once a second, and at a buff bot's rate once Auto-Buff runs; it goes off when the player leaves
/// it or with the switch unticked, and the window coming to the front leaves it on. The keep-awake hold is taken while Auto-Buff runs,
/// paused too, and given back the moment it stops.
#[test]
fn low_power_turns_on_and_off_with_the_running_engine() {
    use pyreal_client_runtime::low_power::{Change, LowPower};
    use pyreal_client_runtime::platform::keep_awake::{KeepAwake, KeptAwake};
    use pyreal_client_shell::front_end::low_power::running;
    use std::sync::{Arc, Mutex};

    #[derive(Debug, Clone, Default)]
    struct Held(Arc<Mutex<Vec<&'static str>>>);
    impl KeepAwake for Held {
        fn hold(&mut self) {
            self.0.lock().unwrap().push("hold");
        }
        fn release(&mut self) {
            self.0.lock().unwrap().push("release");
        }
    }

    let mut run = caster_run();
    let held = Held::default();
    let mut kept = KeptAwake::new(Box::new(held.clone()));
    // Shared with the closure, so the player can leave it between seconds.
    let lp = std::cell::RefCell::new(LowPower::default());
    let mut now = 0.0;
    // A second of the client, as the shell follows it: what changed, the rate, whether it shows.
    let mut second = |run: &mut PluginRun, switch: bool, active: bool| {
        run.advance(1.0);
        now += 1.0;
        let status = run.host().automation().expect("engine").status();
        let r = running(&status);
        kept.follow(r.any(), now);
        let mut lp = lp.borrow_mut();
        lp.set_automatic(switch, r);
        let change = lp.follow(active, now);
        (change, lp.tick_ms(), lp.showing())
    };

    // Nothing runs: Low-Power once a second, and no hold.
    assert_eq!(
        second(&mut run, true, false),
        (Some(Change::Began), 1_000, true)
    );
    assert!(held.0.lock().unwrap().is_empty());

    // Auto-Buff runs in the background: twice a second, the computer kept awake.
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    assert_eq!(second(&mut run, true, false), (None, 500, true));
    assert_eq!(*held.0.lock().unwrap(), ["hold"]);
    for _ in 0..5 {
        assert_eq!(second(&mut run, true, false).0, None);
    }

    // The window comes to the front: still on, until the player leaves it. In the background
    // again it begins again.
    assert_eq!(second(&mut run, true, true).0, None);
    lp.borrow_mut().leave();
    assert_eq!(second(&mut run, true, true).0, Some(Change::Ended));
    assert_eq!(second(&mut run, true, false).0, Some(Change::Began));

    // A pause still runs; Stop All gives the hold back and leaves Low-Power at once a second.
    run.host().ask_automation(Ask::Pause);
    assert_eq!(second(&mut run, true, false), (None, 500, true));
    run.host().ask_automation(Ask::StopAll);
    assert_eq!(second(&mut run, true, false), (None, 1_000, true));
    assert_eq!(*held.0.lock().unwrap(), ["hold", "release"]);

    // With the switch unticked Auto-Buff runs at full view, the computer still kept awake.
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    assert_eq!(second(&mut run, false, false).0, Some(Change::Ended));
    for _ in 0..3 {
        assert_eq!(second(&mut run, false, false).0, None);
    }
    assert!(!second(&mut run, false, false).2);
    assert_eq!(*held.0.lock().unwrap(), ["hold", "release", "hold"]);
}

// Buffs given by worn items and buffs already on items
// ---------------------------------------------------------------------------------------------

const RING: u32 = 0x5000_0104;
const COAT: u32 = 0x5000_0103;
const IMPENETRABILITY: u32 = 51;
/// Might of the Lugians: Strength Self's level 7 in the scripted table.
const MIGHT: u32 = 2087;

/// A settings folder whose Auto-Buff profile keeps only `families` up.
fn profile_dir(name: &str, families: &[&str]) -> pyreal_dat::testing::ScratchDir {
    let dir = pyreal_dat::testing::ScratchDir::new(name).expect("a scratch folder");
    let list: Vec<String> = families.iter().map(|f| format!("\"{f}\"")).collect();
    std::fs::create_dir_all(dir.path().join("automation")).expect("a folder");
    std::fs::write(
        dir.path().join("automation").join("auto-buff.toml"),
        format!(
            "profile = \"Test\"\n[[profiles]]\nname = \"Test\"\nfamilies = [{}]\n",
            list.join(", ")
        ),
    )
    .expect("the settings");
    dir
}

fn worn(id: u32, name: &str, obj_type: u32, locations: u32) -> ScriptedObject {
    ScriptedObject {
        id,
        name: name.into(),
        obj_type,
        bitfield: pyreal_rules::weenie::bitfield::ATTACKABLE,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(locations),
        worn: true,
        value: 100,
        ..ScriptedObject::default()
    }
}

fn row_notes(run: &mut PluginRun) -> Vec<String> {
    run.host()
        .automation()
        .expect("engine")
        .status()
        .feature(BotFeature::SelfBuff)
        .map(|f| f.report.notes.clone())
        .unwrap_or_default()
}

#[test]
fn a_strength_spell_from_a_worn_ring_covers_auto_buffs_strength_and_its_row_names_the_ring() {
    let mut dir = profile_dir("item-given", &["Strength Self"]);
    let mut run = PluginRun::new();
    run.casts_land(true);
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    run.scripted_world(
        "Alba",
        vec![
            wand(),
            worn(RING, "Gold Ring", item_type::JEWELRY, 0x0004_0000),
        ],
    );
    run.set_skill("Creature Enchantment", 400);
    // The ring casts Might of the Lugians on its wearer while worn: the strongest Strength there is.
    let category = run
        .world_mut()
        .magic
        .spell_table
        .as_ref()
        .and_then(|t| t.spells.get(&MIGHT))
        .map_or(0, |b| b.category);
    run.server_says(&[pyreal_testkit::plugins::ui_event(
        &pyreal_protocol::qualities::MagicUpdateEnchantment(
            pyreal_protocol::types::qualities::Enchantment {
                id: MIGHT,
                category_word: category,
                power_level: 300,
                duration: -1.0,
                caster: pyreal_primitives::ObjectId(RING),
                smod: pyreal_protocol::types::qualities::StatMod {
                    kind: 0x0200_8001,
                    key: 1,
                    value: 40.0,
                },
                ..Default::default()
            },
        ),
    )]);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(10.0);
    assert!(
        casts(&run).is_empty(),
        "nothing over the ring's spell: {:?}",
        run.sent()
    );
    assert!(
        row_notes(&mut run).contains(&"Your Gold Ring covers Strength.".to_owned()),
        "{:?}",
        row_notes(&mut run)
    );
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_weapon_with_the_same_spell_put_away_for_a_wand_leaves_auto_buffs_own_cast_on() {
    let mut dir = profile_dir("weapon-given", &["Strength Self"]);
    let mut run = PluginRun::new();
    run.casts_land(true);
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    run.scripted_world("Alba", vec![wand()]);
    run.set_skill("Creature Enchantment", 400);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(10.0);
    let own = [format!("cast {MIGHT} {SCRIPTED_PLAYER:#x}")];
    assert_eq!(casts(&run), own);
    let category = run
        .world_mut()
        .magic
        .spell_table
        .as_ref()
        .and_then(|t| t.spells.get(&MIGHT))
        .map_or(0, |b| b.category);
    // The weapon's own spell is the same one, on its next layer, for as long as it is held.
    let layer = 2;
    for _ in 0..3 {
        run.server_says(&[pyreal_testkit::plugins::ui_event(
            &pyreal_protocol::qualities::MagicUpdateEnchantment(
                pyreal_protocol::types::qualities::Enchantment {
                    id: layer << 16 | MIGHT,
                    category_word: category,
                    duration: -1.0,
                    caster: pyreal_primitives::ObjectId(RING),
                    smod: pyreal_protocol::types::qualities::StatMod {
                        kind: 0x0200_8001,
                        key: 1,
                        value: 10.0,
                    },
                    ..Default::default()
                },
            ),
        )]);
        run.advance(10.0);
        run.server_says(&[pyreal_testkit::plugins::ui_event(
            &pyreal_protocol::qualities::MagicDispelEnchantment {
                layered_spell_id: layer << 16 | MIGHT,
            },
        )]);
        run.advance(10.0);
    }
    let chosen = lines(&mut run, LineKind::Decision);
    assert_eq!(casts(&run), own, "cast once: {chosen:#?}");
    dir.cleanup().expect("cleaned up");
}

#[test]
fn impenetrability_on_the_coat_is_read_first_and_never_cast_over_a_stronger_one() {
    let coat = |spells: Vec<u32>| ScriptedObject {
        spells,
        ..worn(COAT, "Chainmail Coat", item_type::ARMOR, 0x0000_0200)
    };
    // A stronger Impenetrability on the coat already: read, and left alone.
    let mut dir = profile_dir("item-stronger", &["Impenetrability"]);
    let mut run = PluginRun::new()
        .with_item_spells(&[(IMPENETRABILITY, "Impenetrability I")])
        .with_categories(&[(MIGHT, IMPENETRABILITY)]);
    run.casts_land(true);
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    run.scripted_world("Alba", vec![wand(), coat(vec![MIGHT | 0x8000_0000])]);
    run.set_skill("Item Enchantment", 400);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(15.0);
    assert!(
        run.sent().contains(&format!("appraise {COAT:#x}")),
        "the coat is read first: {:?}",
        run.sent()
    );
    assert!(casts(&run).is_empty(), "{:?}", run.sent());
    assert!(
        row_notes(&mut run).contains(
            &"Impenetrability on Chainmail Coat is already on at a higher level.".to_owned()
        ),
        "{:?}",
        row_notes(&mut run)
    );
    dir.cleanup().expect("cleaned up");
    // Nothing on it: read, cast once, and the next read shows it, so it is not cast again.
    let mut dir = profile_dir("item-bare", &["Impenetrability"]);
    let mut run = PluginRun::new().with_item_spells(&[(IMPENETRABILITY, "Impenetrability I")]);
    run.casts_land(true);
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    run.scripted_world("Alba", vec![wand(), coat(Vec::new())]);
    run.set_skill("Item Enchantment", 400);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(300.0);
    let on_coat = format!("cast {IMPENETRABILITY} {COAT:#x}");
    assert_eq!(
        casts(&run).iter().filter(|c| **c == on_coat).count(),
        1,
        "{:?}",
        run.sent()
    );
    assert!(run.sent().contains(&format!("appraise {COAT:#x}")));
    dir.cleanup().expect("cleaned up");
}

#[test]
fn turning_rynthsuite_off_stops_the_run_and_a_hotkey_or_button_then_starts_nothing() {
    let mut run = caster_run();
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(2.0);
    assert!(run.host().automation().expect("engine").engine.any_on());
    run.host().set_automations_allowed(false);
    run.advance(2.0);
    let sentence = "Stopped because RynthSuite was turned off.";
    assert_eq!(count(&mut run, LineKind::Stop, sentence), 1);
    assert!(!run.host().automation().expect("engine").engine.any_on());
    // A key or a Command Button asks the same switch; the engine refuses it.
    let sent = casts(&run).len();
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.host().ask_automation(Ask::Resume);
    run.advance(30.0);
    assert!(!run.host().automation().expect("engine").engine.any_on());
    assert_eq!(casts(&run).len(), sent, "nothing was cast");
    // Turning it on starts nothing by itself.
    run.host().set_automations_allowed(true);
    run.advance(30.0);
    assert!(!run.host().automation().expect("engine").engine.any_on());
    assert_eq!(casts(&run).len(), sent);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(2.0);
    assert!(run.host().automation().expect("engine").engine.any_on());
}

/// Where a weapon, a shield or second weapon, and a melee weapon are wielded.
const MAIN_HAND: u32 = 0x0010_0000;
const OFF_HAND: u32 = 0x0020_0000;

fn in_hand(id: u32, name: &str, obj_type: u32, locations: u32) -> ScriptedObject {
    ScriptedObject {
        id,
        name: name.into(),
        obj_type,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(locations),
        worn: true,
        value: 20,
        ..ScriptedObject::default()
    }
}

/// The wields a round of buffs sends for a fighter with `off` in the off hand and the wand in
/// the pack.
fn wields_of_a_round(off: ScriptedObject) -> Vec<String> {
    let mut run = PluginRun::new();
    run.casts_land(true);
    run.scripted_world(
        "Alba",
        vec![
            ScriptedObject {
                worn: false,
                ..wand()
            },
            in_hand(SWORD, "Iron Sword", item_type::MELEE_WEAPON, MAIN_HAND),
            off,
        ],
    );
    run.set_skill("Creature Enchantment", 400);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(90.0);
    run.sent()
        .into_iter()
        .filter(|s| s.starts_with("wield "))
        .collect()
}

const SWORD: u32 = 0x5000_0103;
const OFF: u32 = 0x5000_0104;

#[test]
fn a_round_of_buffs_puts_the_sword_and_shield_back_in_their_hands() {
    let shield = ScriptedObject {
        combat_use: Some(4),
        ..in_hand(OFF, "Round Shield", item_type::ARMOR, OFF_HAND)
    };
    assert_eq!(
        wields_of_a_round(shield),
        [
            format!("wield {WAND:#x} {HELD:#x}"),
            format!("wield {SWORD:#x} {MAIN_HAND:#x}"),
            format!("wield {OFF:#x} {OFF_HAND:#x}"),
        ]
    );
}

#[test]
fn a_round_of_buffs_puts_a_second_weapon_back_in_the_off_hand() {
    // Its description allows the main hand; it is the off hand it came from.
    let dagger = ScriptedObject {
        worn_at: Some(OFF_HAND),
        ..in_hand(OFF, "Iron Dagger", item_type::MELEE_WEAPON, MAIN_HAND)
    };
    let wields = wields_of_a_round(dagger);
    assert_eq!(
        wields.last(),
        Some(&format!("wield {OFF:#x} {OFF_HAND:#x}")),
        "{wields:?}"
    );
}

/// How many jumps the character made.
fn leaps(run: &PluginRun) -> usize {
    run.moves().iter().filter(|m| m.starts_with("leap")).count()
}

/// Run until the first cast has gone out.
fn until_a_cast(run: &mut PluginRun) {
    for _ in 0..200 {
        run.advance(0.1);
        if !casts(run).is_empty() {
            return;
        }
    }
    panic!("no cast: {:?}", run.sent());
}

#[test]
fn a_cast_the_server_never_finishes_is_broken_by_a_jump_and_buffing_goes_on() {
    let mut run = caster_run();
    run.stick_casts(1, true);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    until_a_cast(&mut run);
    run.advance(4.5);
    assert_eq!(
        (leaps(&run), casts(&run).len()),
        (0, 1),
        "{:?}",
        run.moves()
    );
    run.advance(1.5);
    assert_eq!(leaps(&run), 1, "{:?}", run.moves());
    run.advance(30.0);
    assert_eq!(leaps(&run), 1, "{:?}", run.moves());
    // The broken cast again, and the other two buffs.
    assert_eq!(casts(&run).len(), 4, "{:?}", run.sent());
    assert!(lines(&mut run, LineKind::Note)
        .iter()
        .any(|l| l.contains("Jumping to interrupt the cast")));
}

#[test]
fn a_cast_no_jump_breaks_is_ended_by_peace_and_buffing_goes_on() {
    let mut run = caster_run();
    run.stick_casts(1, false);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    until_a_cast(&mut run);
    run.advance(40.0);
    assert_eq!(leaps(&run), 1, "{:?}", run.moves());
    assert_eq!(casts(&run).len(), 4, "{:?}", run.sent());
    assert!(lines(&mut run, LineKind::Note)
        .iter()
        .any(|l| l.contains("Switching to peace mode")));
}

#[test]
fn casts_that_are_answered_and_one_too_busy_answer_start_no_jump() {
    let mut run = caster_run();
    run.fail_casts([0x001D]);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(40.0);
    assert_eq!(casts(&run).len(), 4, "{:?}", run.sent());
    assert_eq!(leaps(&run), 0, "{:?}", run.moves());
    assert!(!lines(&mut run, LineKind::Note)
        .iter()
        .any(|l| l.contains("No cast response") || l.contains("was busy")));
}
