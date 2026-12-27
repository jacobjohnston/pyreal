//! What the player sets in the Automation window, kept over a relog through the real client: every
//! switch, the rows' toggles and the pause, the window's options, a feature the world refuses at
//! the next login, an older file, Stop All and Panic, the watchdog's stops coming back paused, Test
//! Mode, each character on each world with its own file, and a named settings profile switched to
//! while running.

use pyreal_automation::{MonsterRule, MonsterRules, Phase};
use pyreal_plugin_api::{BotFeature, BotRule, WorldPolicy};
use pyreal_plugin_host::automation::away::{AfterDeath, StaySafe};
use pyreal_plugin_host::automation::files::named::{Act, Kind};
use pyreal_plugin_host::automation::hunt::WhereToHunt;
use pyreal_plugin_host::automation::metas::MetaAsk;
use pyreal_plugin_host::automation::Ask;
use pyreal_rules::weenie::item_type;
use pyreal_testkit::plugins::{
    PluginRun, ScriptedObject, ScriptedPregame, SCRIPTED_PLAYER, START_EW, START_NS,
};

const BRYN: u32 = 0x5000_0002;
const MELEE: u32 = 0x0010_0000;

fn sword() -> ScriptedObject {
    ScriptedObject {
        id: 0x5000_0301,
        name: "Jagged Sword".into(),
        obj_type: item_type::MELEE_WEAPON,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(MELEE),
        worn: true,
        value: 50,
        ..ScriptedObject::default()
    }
}

/// Alba and Bryn at the character list, a route in the settings folder.
fn rig(name: &str) -> (PluginRun, pyreal_dat::testing::ScratchDir) {
    let dir = pyreal_dat::testing::ScratchDir::new(name).expect("a scratch folder");
    let routes = dir.path().join("automation").join("routes");
    std::fs::create_dir_all(&routes).expect("the routes folder");
    std::fs::write(
        routes.join("Square.nav"),
        "uTank2 NAV 1.2\n1\n2\n0\n33.6\n42.1\n0\n0\n0\n33.7\n42.2\n0\n0\n",
    )
    .expect("a route");
    let mut run = PluginRun::new();
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    run.scripted_pregame(ScriptedPregame {
        characters: vec![(SCRIPTED_PLAYER, "Alba".into()), (BRYN, "Bryn".into())],
        still_in_world: Vec::new(),
        objects: vec![sword()],
    });
    run.log_on("Alba");
    run.advance(1.0);
    (run, dir)
}

fn ask(run: &mut PluginRun, a: Ask) {
    run.host().ask_automation(a);
    run.advance(0.2);
}

fn relog(run: &mut PluginRun, name: &str) {
    run.log_off();
    run.advance(1.0);
    run.log_on(name);
    run.advance(1.0);
}

fn on(run: &mut PluginRun) -> Vec<BotFeature> {
    let n = run.host().automation().expect("an engine");
    BotFeature::ALL
        .into_iter()
        .filter(|f| n.engine.is_on(*f))
        .collect()
}

fn phase(run: &mut PluginRun) -> Phase {
    run.host().automation().expect("an engine").engine.phase()
}

fn log(run: &mut PluginRun) -> Vec<String> {
    run.host()
        .automation()
        .expect("an engine")
        .engine
        .log()
        .lines()
        .map(|l| l.text.clone())
        .collect()
}

/// Auto-Heal's row's toggles, pressed in or not.
fn held(run: &mut PluginRun) -> Vec<bool> {
    run.host()
        .automation()
        .expect("an engine")
        .status()
        .feature(BotFeature::Vitals)
        .map(|f| f.report.toggles.iter().map(|t| t.on).collect())
        .unwrap_or_default()
}

/// The character's file on `world`.
fn file(dir: &pyreal_dat::testing::ScratchDir, world: &str, name: &str) -> toml::Table {
    let p = dir
        .path()
        .join("RynthSuite")
        .join(world)
        .join("Character")
        .join(format!("{name}.toml"));
    std::fs::read_to_string(&p)
        .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
        .parse()
        .expect("toml")
}

fn kept_on(t: &toml::Table) -> Vec<String> {
    t["kept"]["automation"]["on"]
        .as_array()
        .expect("the switches")
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

#[test]
fn every_switch_the_rows_toggles_and_the_pause_come_back_after_a_relog() {
    let (mut run, mut dir) = rig("kept-switches");
    let first = [
        BotFeature::SelfBuff,
        BotFeature::Vitals,
        BotFeature::Loot,
        BotFeature::VendorTrip,
        BotFeature::CombatRoute,
        // Last, as a route turned on after it ends it.
        BotFeature::Follow,
        BotFeature::CombatUnattended,
    ];
    for f in first {
        ask(&mut run, Ask::Switch(f, true));
    }
    ask(&mut run, Ask::Toggle(BotFeature::Vitals, 0, true));
    ask(&mut run, Ask::Toggle(BotFeature::Vitals, 2, true));
    ask(&mut run, Ask::Toggle(BotFeature::Vitals, 1, true));
    ask(&mut run, Ask::Toggle(BotFeature::Vitals, 2, false));
    ask(&mut run, Ask::Pause);
    let mut want: Vec<BotFeature> = first.to_vec();
    want.push(BotFeature::Combat);
    want.sort();
    assert_eq!(on(&mut run), want);
    let t = file(&dir, "Conformance", "Alba");
    let mut keys = kept_on(&t);
    keys.sort();
    let mut want_keys: Vec<String> = want.iter().map(|f| f.key().to_owned()).collect();
    want_keys.sort();
    assert_eq!(keys, want_keys, "{t:#?}");
    assert_eq!(t["kept"]["automation"]["paused"].as_bool(), Some(true));
    assert_eq!(
        t["kept"]["automation"]["toggles"]["vitals"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    relog(&mut run, "Alba");
    assert_eq!(on(&mut run), want, "every switch on again");
    assert_eq!(phase(&mut run), Phase::Paused { until: None });
    assert_eq!(
        held(&mut run),
        [true, true, false],
        "Hold health and stamina"
    );
    // Resumed, the fighting off, then an area in place of the route.
    ask(&mut run, Ask::Resume);
    starts_on_login(&mut run);
    ask(&mut run, Ask::Switch(BotFeature::Combat, false));
    ask(&mut run, Ask::Switch(BotFeature::CombatRoute, false));
    ask(&mut run, Ask::Switch(BotFeature::CombatRoam, true));
    ask(&mut run, Ask::Toggle(BotFeature::Vitals, 0, false));
    relog(&mut run, "Alba");
    let now = on(&mut run);
    assert!(
        now.contains(&BotFeature::CombatRoam) && !now.contains(&BotFeature::Combat),
        "{now:?}"
    );
    assert!(
        !now.contains(&BotFeature::CombatRoute) && !now.contains(&BotFeature::CombatUnattended),
        "{now:?}"
    );
    assert_eq!(phase(&mut run), Phase::Running);
    assert_eq!(held(&mut run), [false, true, false]);
    dir.cleanup().expect("cleaned up");
}

#[test]
fn the_windows_options_come_back_after_a_relog_with_the_files_own_settings() {
    let (mut run, mut dir) = rig("kept-options");
    // Settings only a file or an import sets: Auto-Buff's profile and rebuff time, the loot profile.
    let own = dir
        .path()
        .join("RynthSuite")
        .join("Conformance")
        .join("Character")
        .join("Alba.toml");
    std::fs::write(
        &own,
        "format = 1\n[auto_buff]\nprofile = \"Fight\"\nrebuff_minutes = 12\n\
         [auto_loot]\nprofile = \"Salvage.utl\"\n",
    )
    .expect("the character's file");
    relog(&mut run, "Alba");
    run.advance(0.5);
    let rule = MonsterRule {
        name: "Drudge Skulker".into(),
        priority: 5,
        ..MonsterRule::default()
    };
    let rules = run
        .host()
        .automation()
        .expect("an engine")
        .combat
        .settings()
        .rules;
    let mut list = rules.rules.clone();
    list.insert(0, rule.clone());
    run.host().set_combat_rules(MonsterRules::new(list));
    let safe = StaySafe {
        after_death: AfterDeath::LeaveCorpse,
        log_out_minutes: 5,
        ..StaySafe::default()
    };
    run.host().set_stay_safe(safe);
    run.place_player(START_NS + 0.01, START_EW);
    run.host().set_where_to_hunt(WhereToHunt {
        route: Some("Square.nav".into()),
        radius: 90,
        ..WhereToHunt::default()
    });
    run.advance(0.5);
    let set = run
        .host()
        .automation()
        .expect("an engine")
        .where_to_hunt
        .clone();
    relog(&mut run, "Alba");
    let n = run.host().automation().expect("an engine");
    assert_eq!(n.combat.settings().rules.rules.first(), Some(&rule));
    assert_eq!(n.away_host.stay_safe, safe);
    assert_eq!(n.where_to_hunt, set);
    assert_eq!(n.where_to_hunt.route.as_deref(), Some("Square.nav"));
    let doc = n.doc();
    assert_eq!(doc.section("auto_buff")["profile"].as_str(), Some("Fight"));
    assert_eq!(
        doc.section("auto_buff")["rebuff_minutes"].as_integer(),
        Some(12)
    );
    assert_eq!(
        doc.section("auto_loot")["profile"].as_str(),
        Some("Salvage.utl")
    );
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_feature_the_world_refuses_at_the_next_login_stays_off_and_says_why() {
    let (mut run, mut dir) = rig("kept-refused");
    ask(&mut run, Ask::Switch(BotFeature::Vitals, true));
    ask(&mut run, Ask::Switch(BotFeature::Combat, true));
    run.log_off();
    run.advance(1.0);
    let mut p = WorldPolicy::unpublished();
    p.published = true;
    p.bots
        .rules
        .insert(BotFeature::Combat.key().to_owned(), BotRule::Deny);
    run.host().set_world_policy(p);
    run.log_on("Alba");
    run.advance(1.0);
    assert_eq!(on(&mut run), [BotFeature::Vitals]);
    let lines = log(&mut run);
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("Auto-Combat was not turned on.")),
        "{lines:#?}"
    );
    // Still asked for: on a login the world allows it, it comes back.
    let t = file(&dir, "Conformance", "Alba");
    assert!(kept_on(&t).contains(&"combat".to_owned()), "{t:#?}");
    run.log_off();
    run.advance(1.0);
    run.host().set_world_policy(WorldPolicy::unpublished());
    run.log_on("Alba");
    run.advance(1.0);
    assert_eq!(on(&mut run), [BotFeature::Vitals, BotFeature::Combat]);
    dir.cleanup().expect("cleaned up");
}

#[test]
fn an_older_file_without_the_new_keys_loads_as_before() {
    let (mut run, mut dir) = rig("kept-older");
    let own = dir
        .path()
        .join("RynthSuite")
        .join("Conformance")
        .join("Character")
        .join("Bryn.toml");
    let older = "format = 1\n\n[auto_heal]\nhealth_below = 50\n\n[kept.buff_others]\non = false\n";
    std::fs::write(&own, older).expect("an older file");
    relog(&mut run, "Bryn");
    run.advance(1.0);
    assert!(on(&mut run).is_empty());
    assert_eq!(phase(&mut run), Phase::Off);
    assert_eq!(
        std::fs::read_to_string(&own).expect("the file"),
        older,
        "read, not written"
    );
    ask(&mut run, Ask::Switch(BotFeature::Vitals, true));
    let t = file(&dir, "Conformance", "Bryn");
    assert_eq!(kept_on(&t), ["vitals"]);
    assert_eq!(t["auto_heal"]["health_below"].as_integer(), Some(50));
    // Buff Others' old switch is left in the file, unread.
    assert_eq!(t["kept"]["buff_others"]["on"].as_bool(), Some(false));
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_damaged_settings_file_goes_back_to_its_backup_copy_and_chat_says_so() {
    let (mut run, dir) = rig("automation-kept-damaged");
    for feature in [BotFeature::Vitals, BotFeature::Loot] {
        ask(&mut run, Ask::Switch(feature, true));
    }
    run.log_off();
    run.advance(1.0);
    let world = std::fs::read_dir(dir.path().join("RynthSuite"))
        .expect("the suite's folder")
        .filter_map(Result::ok)
        .find(|e| e.path().join("Character/Alba.toml").exists())
        .expect("the world's folder");
    let path = world.path().join("Character/Alba.toml");
    std::fs::write(&path, "").expect("emptied");
    run.log_on("Alba");
    run.advance(1.0);
    let said = "Pyreal could not read Alba.toml and restored the backup.";
    let printed = run.printed();
    assert!(printed.iter().any(|l| l.contains(said)), "{printed:?}");
    assert!(on(&mut run).contains(&BotFeature::Vitals));
}

#[test]
fn stop_all_and_panic_leave_everything_off_at_the_next_login() {
    let (mut run, mut dir) = rig("kept-stop-all");
    for stop in [Ask::StopAll, Ask::Panic] {
        ask(&mut run, Ask::Switch(BotFeature::Vitals, true));
        ask(&mut run, Ask::Switch(BotFeature::Combat, true));
        ask(&mut run, Ask::Toggle(BotFeature::Vitals, 1, true));
        ask(&mut run, Ask::Pause);
        ask(&mut run, stop);
        let t = file(&dir, "Conformance", "Alba");
        assert!(kept_on(&t).is_empty(), "{stop:?}: {t:#?}");
        assert_eq!(t["kept"]["automation"]["paused"].as_bool(), Some(false));
        relog(&mut run, "Alba");
        assert!(on(&mut run).is_empty(), "{stop:?}");
        assert_eq!(phase(&mut run), Phase::Off, "{stop:?}");
        // A toggle is a setting, kept through a stop.
        assert_eq!(held(&mut run).get(1), Some(&true), "{stop:?}");
    }
    dir.cleanup().expect("cleaned up");
}

/// The switches on at a watchdog's stop.
const STOPPED: [BotFeature; 2] = [BotFeature::Vitals, BotFeature::Combat];

/// Auto-Heal and Auto-Combat on, Hold stamina pressed in.
fn running(run: &mut PluginRun) {
    for f in STOPPED {
        ask(run, Ask::Switch(f, true));
    }
    ask(run, Ask::Toggle(BotFeature::Vitals, 1, true));
    run.advance(1.0);
}

/// Stop Macro After Deaths at 3.
fn stop_after_three_deaths(run: &mut PluginRun) {
    run.host().set_stay_safe(StaySafe {
        stop_after_deaths: 3,
        ..StaySafe::default()
    });
}

/// Start Macro On Login on, whatever else is set.
fn starts_on_login(run: &mut PluginRun) {
    let safe = run
        .host()
        .automation()
        .expect("an engine")
        .away_host
        .stay_safe;
    run.host().set_stay_safe(StaySafe {
        start_on_login: true,
        ..safe
    });
}

const AT_LOGIN: &str =
    "Automation is paused at login. Select Start to resume or enable Start Macro On Login for future sessions.";

#[test]
fn a_character_logs_in_with_its_features_on_and_the_macro_paused_until_start() {
    let (mut run, mut dir) = rig("kept-login-paused");
    running(&mut run);
    assert_eq!(phase(&mut run), Phase::Running);
    relog(&mut run, "Alba");
    back_paused(&mut run, AT_LOGIN);
    // One press of Start goes on with all of it.
    ask(&mut run, Ask::Resume);
    assert_eq!(phase(&mut run), Phase::Running);
    assert_eq!(on(&mut run), STOPPED.to_vec());
    // A settings profile loaded is no login.
    two_profiles(&mut run);
    choose(&mut run, "Main");
    assert_eq!(phase(&mut run), Phase::Running);
    // Nor is one loaded before Start a start.
    relog(&mut run, "Alba");
    choose(&mut run, "Tank");
    assert_eq!(phase(&mut run), Phase::Paused { until: None });
    dir.cleanup().expect("cleaned up");
}

/// As RynthAi's, whatever the macro was doing when the character left.
#[test]
fn start_macro_on_login_starts_after_a_pause_and_a_lost_link() {
    let (mut run, mut dir) = rig("kept-login-start");
    starts_on_login(&mut run);
    running(&mut run);
    relog(&mut run, "Alba");
    assert_eq!(phase(&mut run), Phase::Running);
    ask(&mut run, Ask::Pause);
    relog(&mut run, "Alba");
    assert_eq!(phase(&mut run), Phase::Running);
    run.disconnect();
    run.advance(2.0);
    relog(&mut run, "Alba");
    assert_eq!(phase(&mut run), Phase::Running);
    assert_eq!(on(&mut run), STOPPED.to_vec());
    dir.cleanup().expect("cleaned up");
}

/// A stop for a lag, for one, whatever Start Macro On Login says.
#[test]
fn a_run_a_safety_stop_ended_waits_for_start_with_start_macro_on_login_too() {
    let (mut run, mut dir) = rig("kept-login-safety");
    starts_on_login(&mut run);
    running(&mut run);
    run.set_link_quiet(Some(61_000));
    run.advance(2.0);
    run.set_link_quiet(None);
    let t = file(&dir, "Conformance", "Alba");
    let line = t["kept"]["automation"]["paused_why"]
        .as_str()
        .expect("why")
        .to_owned();
    kept_paused(&mut run, &dir, &line);
    relog(&mut run, "Alba");
    back_paused(&mut run, &line);
    // The link lost meanwhile changes nothing.
    run.disconnect();
    run.advance(2.0);
    relog(&mut run, "Alba");
    back_paused(&mut run, &line);
    ask(&mut run, Ask::Resume);
    relog(&mut run, "Alba");
    assert_eq!(phase(&mut run), Phase::Running);
    dir.cleanup().expect("cleaned up");
}

/// Just after the watchdog's stop: the file keeps the switches and says paused, and why.
fn kept_paused(run: &mut PluginRun, dir: &pyreal_dat::testing::ScratchDir, line: &str) {
    assert!(matches!(phase(run), Phase::Stopped(_)), "{:?}", phase(run));
    let t = file(dir, "Conformance", "Alba");
    assert_eq!(kept_on(&t), ["vitals", "combat"], "{t:#?}");
    assert_eq!(t["kept"]["automation"]["paused"].as_bool(), Some(true));
    assert_eq!(t["kept"]["automation"]["paused_why"].as_str(), Some(line));
}

/// At the login after: the switches on again through the gate, paused, with `line` in the log.
fn back_paused(run: &mut PluginRun, line: &str) {
    assert_eq!(on(run), STOPPED.to_vec());
    assert_eq!(phase(run), Phase::Paused { until: None });
    assert_eq!(held(run).get(1), Some(&true));
    let lines = log(run);
    assert!(lines.iter().any(|l| l == line), "{lines:#?}");
    assert!(!lines.iter().any(|l| l == "Paused by you."), "{lines:#?}");
    // A line the chat's Automation tab shows, not routine detail.
    let n = run.host().automation().expect("an engine");
    assert!(
        n.engine.log().lines().any(|l| l.text == line && !l.routine),
        "{lines:#?}"
    );
}

#[test]
fn a_watchdog_stop_keeps_the_switches_and_the_next_login_comes_back_paused_saying_why() {
    let (mut run, mut dir) = rig("kept-deaths");
    stop_after_three_deaths(&mut run);
    starts_on_login(&mut run);
    running(&mut run);
    for _ in 0..3 {
        run.die();
        run.advance(2.0);
    }
    let deaths =
        "Automation is paused because it stopped after 3 deaths in an hour (Stop Macro After Deaths).";
    kept_paused(&mut run, &dir, deaths);
    relog(&mut run, "Alba");
    back_paused(&mut run, deaths);
    // Still paused at the login after, saying the same.
    relog(&mut run, "Alba");
    assert_eq!(phase(&mut run), Phase::Paused { until: None });
    // Resumed: the next login runs.
    ask(&mut run, Ask::Resume);
    relog(&mut run, "Alba");
    assert_eq!(phase(&mut run), Phase::Running);
    dir.cleanup().expect("cleaned up");
}

/// With no limit set, deaths stop nothing.
#[test]
fn deaths_end_no_run_until_a_limit_is_set() {
    let (mut run, mut dir) = rig("kept-no-limit");
    running(&mut run);
    for _ in 0..5 {
        run.die();
        run.advance(2.0);
    }
    assert_eq!(phase(&mut run), Phase::Running);
    stop_after_three_deaths(&mut run);
    run.advance(2.0);
    assert!(matches!(phase(&mut run), Phase::Stopped(_)));
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_disconnect_keeps_the_switches_and_the_next_login_comes_back_paused() {
    let (mut run, mut dir) = rig("kept-disconnect");
    running(&mut run);
    run.disconnect();
    run.advance(2.0);
    let line = "Automation is paused because it stopped when you were disconnected.";
    kept_paused(&mut run, &dir, line);
    // Back at the character list, the world gone, and in again.
    relog(&mut run, "Alba");
    back_paused(&mut run, line);
    dir.cleanup().expect("cleaned up");
}

/// The link lost after a safety stop leaves the run waiting for what it waited for.
#[test]
fn a_link_lost_after_a_safety_stop_keeps_the_stops_own_line() {
    let (mut run, mut dir) = rig("kept-lag-then-link");
    running(&mut run);
    lag_stops(&mut run);
    let t = file(&dir, "Conformance", "Alba");
    let line = t["kept"]["automation"]["paused_why"]
        .as_str()
        .expect("why")
        .to_owned();
    run.disconnect();
    run.advance(2.0);
    relog(&mut run, "Alba");
    back_paused(&mut run, &line);
    dir.cleanup().expect("cleaned up");
}

/// The watchdog's stop for a lag, and the link well again.
fn lag_stops(run: &mut PluginRun) {
    run.set_link_quiet(Some(61_000));
    run.advance(2.0);
    run.set_link_quiet(None);
    run.advance(1.0);
    assert!(matches!(phase(run), Phase::Stopped(_)), "{:?}", phase(run));
    assert!(on(run).is_empty());
}

fn waiting(run: &mut PluginRun) -> Vec<BotFeature> {
    let n = run.host().automation().expect("an engine");
    n.waiting().into_iter().collect()
}

#[test]
fn start_after_automations_own_stop_goes_on_with_what_it_turned_off() {
    let (mut run, mut dir) = rig("kept-start-again");
    running(&mut run);
    for start in ["/ra start", "/vt start"] {
        lag_stops(&mut run);
        assert_eq!(waiting(&mut run), STOPPED);
        run.type_line(start);
        run.advance(0.5);
        assert_eq!(on(&mut run), STOPPED, "{start}");
        assert_eq!(phase(&mut run), Phase::Running);
        assert!(waiting(&mut run).is_empty());
    }
    let t = file(&dir, "Conformance", "Alba");
    assert_eq!(t["kept"]["automation"]["paused"].as_bool(), Some(false));
    // Paused by hand after the stop, Start is what goes on with it.
    lag_stops(&mut run);
    run.type_line("/ra pause");
    run.advance(0.5);
    run.type_line("/ra start");
    run.advance(0.5);
    assert_eq!(on(&mut run), STOPPED);
    assert_eq!(phase(&mut run), Phase::Running);
    // Stopped by the player, Start has nothing to go on with.
    ask(&mut run, Ask::StopAll);
    assert!(waiting(&mut run).is_empty());
    ask(&mut run, Ask::Resume);
    assert!(on(&mut run).is_empty());
    dir.cleanup().expect("cleaned up");
}

/// One left out goes on without it, one added runs at once, and the rest waits for Start.
#[test]
fn a_feature_switched_after_automations_own_stop_changes_what_start_goes_on_with() {
    let (mut run, mut dir) = rig("kept-start-changed");
    running(&mut run);
    lag_stops(&mut run);
    ask(&mut run, Ask::Switch(BotFeature::Combat, false));
    assert_eq!(waiting(&mut run), [BotFeature::Vitals]);
    ask(&mut run, Ask::Switch(BotFeature::Follow, true));
    assert_eq!(on(&mut run), [BotFeature::Follow]);
    assert_eq!(waiting(&mut run), [BotFeature::Vitals]);
    ask(&mut run, Ask::Resume);
    assert_eq!(on(&mut run), [BotFeature::Vitals, BotFeature::Follow]);
    let t = file(&dir, "Conformance", "Alba");
    assert_eq!(kept_on(&t), ["vitals", "follow"], "{t:#?}");
    assert_eq!(t["kept"]["automation"]["paused"].as_bool(), Some(false));
    // All of it switched off by the player: nothing is left to go on with.
    lag_stops(&mut run);
    ask(&mut run, Ask::Switch(BotFeature::Vitals, false));
    ask(&mut run, Ask::Switch(BotFeature::Follow, false));
    let t = file(&dir, "Conformance", "Alba");
    assert!(kept_on(&t).is_empty(), "{t:#?}");
    assert_eq!(t["kept"]["automation"]["paused"].as_bool(), Some(false));
    ask(&mut run, Ask::Resume);
    assert!(on(&mut run).is_empty());
    dir.cleanup().expect("cleaned up");
}

#[test]
fn start_at_the_login_after_automations_own_stop_goes_on_with_it() {
    let (mut run, mut dir) = rig("kept-start-relog");
    running(&mut run);
    lag_stops(&mut run);
    ask(&mut run, Ask::Switch(BotFeature::Combat, false));
    relog(&mut run, "Alba");
    assert_eq!(phase(&mut run), Phase::Paused { until: None });
    assert_eq!(on(&mut run), [BotFeature::Vitals]);
    run.type_line("/ra start");
    run.advance(0.5);
    assert_eq!(on(&mut run), [BotFeature::Vitals]);
    assert_eq!(phase(&mut run), Phase::Running);
    dir.cleanup().expect("cleaned up");
}

#[test]
fn each_character_on_each_world_keeps_its_own() {
    let (mut run, mut dir) = rig("kept-per-world");
    ask(&mut run, Ask::Switch(BotFeature::Vitals, true));
    relog(&mut run, "Bryn");
    assert!(on(&mut run).is_empty(), "Bryn has a file of its own");
    ask(&mut run, Ask::Switch(BotFeature::SelfBuff, true));
    run.log_off();
    run.advance(1.0);
    run.set_world_name("Elsewhere");
    run.log_on("Alba");
    run.advance(1.0);
    assert!(
        on(&mut run).is_empty(),
        "Alba on another world starts afresh"
    );
    ask(&mut run, Ask::Switch(BotFeature::Combat, true));
    run.log_off();
    run.advance(1.0);
    run.set_world_name("Conformance");
    run.log_on("Alba");
    run.advance(1.0);
    assert_eq!(on(&mut run), [BotFeature::Vitals]);
    relog(&mut run, "Bryn");
    // Auto-Heal came with Auto-Buff.
    assert_eq!(on(&mut run), [BotFeature::SelfBuff, BotFeature::Vitals]);
    assert_eq!(
        kept_on(&file(&dir, "Elsewhere", "Alba")),
        ["vitals", "combat"]
    );
    dir.cleanup().expect("cleaned up");
}

/// Auto-Heal's health line in the character's settings as the engine has them.
fn health_below(run: &mut PluginRun) -> Option<i64> {
    run.host()
        .automation()
        .expect("an engine")
        .doc()
        .section("auto_heal")
        .get("health_below")
        .and_then(toml::Value::as_integer)
}

fn profile_in_use(run: &mut PluginRun) -> Option<String> {
    run.host().named_list(Kind::Profile).and_then(|(_, c)| c)
}

#[test]
fn a_named_profile_switch_changes_the_settings_while_running_and_survives_a_relog() {
    let (mut run, mut dir) = rig("kept-named-profile");
    ask(&mut run, Ask::Switch(BotFeature::Vitals, true));
    run.host().set_automation_heal("health_below", "70");
    run.advance(0.2);
    let save_as = |name: &str| Act::SaveAs {
        name: name.into(),
        replace: false,
    };
    run.host().named_file(Kind::Profile, save_as("Main"), None);
    run.host().set_automation_heal("health_below", "40");
    run.advance(0.2);
    run.host().named_file(Kind::Profile, save_as("Tank"), None);
    run.advance(0.2);
    assert_eq!(profile_in_use(&mut run).as_deref(), Some("Tank"));
    assert_eq!(health_below(&mut run), Some(40));
    // Main loaded while Auto-Heal runs: its settings in force, the switch still on.
    run.host()
        .named_file(Kind::Profile, Act::Choose("Main".into()), None);
    run.advance(0.5);
    assert_eq!(health_below(&mut run), Some(70));
    assert_eq!(profile_in_use(&mut run).as_deref(), Some("Main"));
    assert!(on(&mut run).contains(&BotFeature::Vitals), "still on");
    // The profile files start with their format and keep what each was saved with.
    let tank = dir
        .path()
        .join("RynthSuite")
        .join("Conformance")
        .join("Character")
        .join("Profiles")
        .join("Tank.toml");
    let text = std::fs::read_to_string(&tank).expect("Tank's file");
    assert!(text.starts_with("format = 1"), "{text}");
    let t: toml::Table = text.parse().expect("toml");
    assert_eq!(t["auto_heal"]["health_below"].as_integer(), Some(40));
    // At the next login the character is still on Main, with Main's settings.
    relog(&mut run, "Alba");
    assert_eq!(profile_in_use(&mut run).as_deref(), Some("Main"));
    assert_eq!(health_below(&mut run), Some(70));
    assert!(on(&mut run).contains(&BotFeature::Vitals));
    // Bryn has no profile in use, and sees the same profiles to choose from.
    relog(&mut run, "Bryn");
    assert_eq!(profile_in_use(&mut run), None);
    let (names, _) = run.host().named_list(Kind::Profile).expect("a list");
    assert_eq!(names, ["Main", "Tank"]);
    dir.cleanup().expect("cleaned up");
}

#[test]
fn hunt_on_login_turns_on_auto_combat_and_hunting_an_area_at_the_next_login() {
    let (mut run, mut dir) = rig("kept-hunt-on-login");
    run.host().set_where_to_hunt(WhereToHunt {
        on_login: true,
        ..WhereToHunt::default()
    });
    run.advance(0.5);
    assert!(on(&mut run).is_empty(), "nothing goes on until the login");
    relog(&mut run, "Alba");
    let now = on(&mut run);
    assert!(
        now.contains(&BotFeature::Combat) && now.contains(&BotFeature::CombatRoam),
        "{now:?}: {:?}",
        log(&mut run)
    );
    // It starts the macro itself, whatever Start Macro On Login says.
    assert_eq!(phase(&mut run), Phase::Running);
    relog(&mut run, "Alba");
    assert_eq!(phase(&mut run), Phase::Running, "with features kept on");
    // Off again: the next login keeps what was on when the character left, as before.
    run.host().set_where_to_hunt(WhereToHunt::default());
    ask(&mut run, Ask::Switch(BotFeature::CombatRoam, false));
    relog(&mut run, "Alba");
    let now = on(&mut run);
    assert!(
        now.contains(&BotFeature::Combat) && !now.contains(&BotFeature::CombatRoam),
        "{now:?}"
    );
    assert_eq!(phase(&mut run), Phase::Paused { until: None });
    // Bryn has a file of its own, with Hunt On Login off.
    relog(&mut run, "Bryn");
    assert!(on(&mut run).is_empty());
    dir.cleanup().expect("cleaned up");
}

/// Main and Tank to choose from, Tank in use, with Auto-Heal on.
fn two_profiles(run: &mut PluginRun) {
    for name in ["Main", "Tank"] {
        let act = Act::SaveAs {
            name: name.into(),
            replace: false,
        };
        run.host().named_file(Kind::Profile, act, None);
        run.advance(0.2);
    }
    ask(run, Ask::Switch(BotFeature::Vitals, true));
}

fn choose(run: &mut PluginRun, name: &str) {
    run.host()
        .named_file(Kind::Profile, Act::Choose(name.into()), None);
    run.advance(0.5);
    assert_eq!(profile_in_use(run).as_deref(), Some(name));
}

#[test]
fn hunt_on_login_waits_for_a_login_and_not_for_a_profile() {
    let (mut run, mut dir) = rig("kept-hunt-profile");
    run.host().set_where_to_hunt(WhereToHunt {
        on_login: true,
        ..WhereToHunt::default()
    });
    run.advance(0.2);
    two_profiles(&mut run);
    choose(&mut run, "Main");
    assert_eq!(on(&mut run), [BotFeature::Vitals], "only what was on");
    relog(&mut run, "Alba");
    assert!(on(&mut run).contains(&BotFeature::CombatRoam));
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_timed_pause_goes_on_through_a_profile_loaded_and_ends_when_it_would_have() {
    let (mut run, mut dir) = rig("kept-timed-pause");
    two_profiles(&mut run);
    ask(&mut run, Ask::PauseFor(20));
    run.advance(5.0);
    choose(&mut run, "Main");
    assert!(
        matches!(phase(&mut run), Phase::Paused { until: Some(_) }),
        "{:?}",
        phase(&mut run)
    );
    run.advance(10.0);
    assert!(matches!(phase(&mut run), Phase::Paused { .. }));
    run.advance(6.0);
    assert_eq!(phase(&mut run), Phase::Running);
    dir.cleanup().expect("cleaned up");
}

/// Its next run is still a full interval after it was added.
#[test]
fn a_timed_command_keeps_its_time_through_a_profile_loaded() {
    let (mut run, mut dir) = rig("kept-timed-command");
    two_profiles(&mut run);
    run.type_line("/ra timed add 30 /e waves");
    run.advance(20.0);
    let waved = |run: &PluginRun| run.sent().iter().filter(|l| l.contains("waves")).count();
    choose(&mut run, "Main");
    assert_eq!(waved(&run), 0);
    run.advance(12.0);
    assert_eq!(waved(&run), 1);
    dir.cleanup().expect("cleaned up");
}

/// Auto-Heal comes on with Auto-Combat, and is turned off by its own switch.
#[test]
fn auto_heal_turned_off_beside_auto_combat_stays_off_at_the_next_login() {
    let (mut run, mut dir) = rig("kept-heal-off");
    two_profiles(&mut run);
    ask(&mut run, Ask::Switch(BotFeature::Combat, true));
    ask(&mut run, Ask::Switch(BotFeature::Vitals, false));
    choose(&mut run, "Main");
    assert_eq!(on(&mut run), [BotFeature::Combat], "a profile loaded");
    relog(&mut run, "Alba");
    assert_eq!(on(&mut run), [BotFeature::Combat], "a login");
    assert_eq!(kept_on(&file(&dir, "Conformance", "Alba")), ["combat"]);
    dir.cleanup().expect("cleaned up");
}

/// A meta that says `words` again and again.
fn saying(words: &str) -> String {
    format!(
        "STATE: {{Default}}\n\tIF:\tAlways\n\t\tDO:\tChat {{/e {words}}}\n\tIF:\tAlways\n\t\tDO:\tSetState {{Again}}\n\
         STATE: {{Again}}\n\tIF:\tAlways\n\t\tDO:\tSetState {{Default}}\n"
    )
}

/// Alba with a meta on that sings again and again.
fn singing(run: &mut PluginRun) {
    let folder = run
        .host()
        .automation()
        .and_then(|n| n.files())
        .expect("files")
        .metas_dir();
    std::fs::create_dir_all(&folder).expect("the metas folder");
    std::fs::write(folder.join("Alba.af"), saying("sings")).expect("a meta");
    run.advance(1.0);
    for a in [MetaAsk::Choose("Alba.af".into()), MetaAsk::Switch(true)] {
        run.host().meta_ask(a).expect("asked");
        run.advance(1.0);
    }
    assert!(sung(run) > 0, "{:?}", run.sent());
}

fn sung(run: &PluginRun) -> usize {
    run.sent().iter().filter(|l| l.contains("sings")).count()
}

#[test]
fn start_after_automations_own_stop_goes_on_with_the_meta() {
    let (mut run, mut dir) = rig("kept-meta-start");
    singing(&mut run);
    ask(&mut run, Ask::Switch(BotFeature::Vitals, true));
    lag_stops(&mut run);
    let before = sung(&run);
    run.advance(2.0);
    assert_eq!(sung(&run), before, "stopped");
    ask(&mut run, Ask::Resume);
    run.advance(2.0);
    assert_eq!(on(&mut run), [BotFeature::Vitals]);
    assert!(sung(&run) > before, "goes on");
    // The meta alone, switched off by the player: Start leaves it off.
    lag_stops(&mut run);
    run.host().meta_ask(MetaAsk::Switch(false)).expect("asked");
    run.advance(0.2);
    ask(&mut run, Ask::Resume);
    let before = sung(&run);
    run.advance(2.0);
    assert_eq!(sung(&run), before, "off");
    dir.cleanup().expect("cleaned up");
}

/// The watchdog's stop leaves the switches as they were, the meta's among them.
#[test]
fn a_meta_on_at_a_disconnect_is_on_and_paused_at_the_next_login() {
    let (mut run, mut dir) = rig("kept-meta-disconnect");
    singing(&mut run);
    ask(&mut run, Ask::Switch(BotFeature::Vitals, true));
    run.disconnect();
    run.advance(2.0);
    let before = sung(&run);
    relog(&mut run, "Alba");
    assert_eq!(phase(&mut run), Phase::Paused { until: None });
    run.advance(2.0);
    assert_eq!(sung(&run), before, "paused");
    ask(&mut run, Ask::Resume);
    run.advance(2.0);
    assert!(sung(&run) > before, "goes on when resumed");
    // Turned off by the player after a stop, it stays off.
    run.disconnect();
    run.advance(2.0);
    run.host().meta_ask(MetaAsk::Switch(false)).expect("asked");
    run.advance(0.2);
    relog(&mut run, "Alba");
    ask(&mut run, Ask::Resume);
    let before = sung(&run);
    run.advance(2.0);
    assert_eq!(sung(&run), before, "off");
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_timed_pause_in_place_of_a_pause_is_not_kept() {
    let (mut run, mut dir) = rig("kept-timed-over");
    ask(&mut run, Ask::Switch(BotFeature::Vitals, true));
    ask(&mut run, Ask::Pause);
    ask(&mut run, Ask::PauseFor(1));
    run.advance(3.0);
    assert_eq!(phase(&mut run), Phase::Running);
    let t = file(&dir, "Conformance", "Alba");
    assert_eq!(t["kept"]["automation"]["paused"].as_bool(), Some(false));
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_timed_pause_cut_by_a_disconnect_comes_back_paused() {
    let (mut run, mut dir) = rig("kept-timed-disconnect");
    ask(&mut run, Ask::Switch(BotFeature::Vitals, true));
    ask(&mut run, Ask::PauseFor(60));
    run.disconnect();
    run.advance(2.0);
    relog(&mut run, "Alba");
    assert_eq!(phase(&mut run), Phase::Paused { until: None });
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_characters_meta_says_nothing_for_the_next_who_logs_in() {
    let (mut run, mut dir) = rig("kept-meta");
    starts_on_login(&mut run);
    singing(&mut run);
    // Off, and on again as soon as the character list is there.
    let switch = |run: &mut PluginRun, to: &str, wait: f64| {
        run.log_off();
        while run.host().automation().is_some() {
            run.advance(0.05);
        }
        run.advance(wait);
        let before = sung(run);
        run.log_on(to);
        run.advance(3.0);
        let n = run.host().automation().expect("an engine");
        assert_eq!(n.character, to);
        sung(run) - before
    };
    for wait in [0.0, 0.1, 0.2, 0.3, 1.0] {
        assert_eq!(switch(&mut run, "Bryn", wait), 0, "after {wait} s");
        assert!(switch(&mut run, "Alba", 0.0) > 0, "Alba's goes on");
    }
    dir.cleanup().expect("cleaned up");
}

/// A recording writes its file every ten points, and what it took since as the character leaves.
#[test]
fn a_recording_under_way_is_saved_at_logout() {
    use pyreal_plugin_host::automation::route_edit::NavAsk;
    let (mut run, mut dir) = rig("kept-recording");
    run.place_player(42.10, 33.60);
    run.advance(0.5);
    run.host().nav_ask(NavAsk::New);
    run.host().nav_ask(NavAsk::SaveAs("Walked".into()));
    run.host().nav_ask(NavAsk::Record(true));
    for i in 1..=4 {
        run.place_player(42.10 + f64::from(i) * 0.03, 33.60);
        run.advance(0.3);
    }
    let points = |run: &mut PluginRun| {
        let n = run.host().automation().expect("an engine");
        n.route_edit.points().len()
    };
    let taken = points(&mut run);
    assert!(taken >= 3, "{taken}");
    relog(&mut run, "Alba");
    assert_eq!(points(&mut run), taken);
    dir.cleanup().expect("cleaned up");
}

/// What was sent, without the appraisals that fill a new character's Items lists.
fn done(sent: &[String]) -> Vec<String> {
    let of_the_pack = |s: &&String| !s.starts_with("appraise ");
    sent.iter().filter(of_the_pack).cloned().collect()
}

/// A meta's variables and those it keeps are its character's, on its world.
#[test]
fn a_metas_variables_are_each_characters_on_each_world() {
    let (mut run, mut dir) = rig("kept-variables");
    let counts = |run: &mut PluginRun| {
        let folder = run
            .host()
            .automation()
            .and_then(|n| n.files().map(|f| f.metas_dir()))
            .expect("files");
        std::fs::create_dir_all(&folder).expect("the metas folder");
        std::fs::write(
            folder.join("Count.af"),
            "STATE: {Default}\n\tIF:\tAlways\n\t\tDO:\tChatExpr {`/e kept `+cstr[setpvar[n,getpvar[n]+1]]+` new `+cstr[setvar[m,getvar[m]+1]]}\n",
        )
        .expect("a meta");
        run.advance(1.1);
        let from = run.sent().len();
        for a in [MetaAsk::Choose("Count.af".into()), MetaAsk::Switch(true)] {
            run.host().meta_ask(a).expect("asked");
            run.advance(1.0);
        }
        run.host().meta_ask(MetaAsk::Switch(false)).expect("off");
        run.advance(0.5);
        done(&run.sent()[from..])
    };
    let said = |kept: u32| vec![format!("emote kept {kept} new 1")];
    assert_eq!(counts(&mut run), said(1));
    relog(&mut run, "Bryn");
    assert_eq!(counts(&mut run), said(1), "Bryn's own");
    relog(&mut run, "Alba");
    assert_eq!(counts(&mut run), said(2), "Alba's goes on");
    run.log_off();
    run.advance(1.0);
    run.set_world_name("Elsewhere");
    run.log_on("Alba");
    run.advance(1.0);
    assert_eq!(counts(&mut run), said(1), "another world's Alba");
    dir.cleanup().expect("cleaned up");
}

/// What the server said of one character's quests is not read for the next.
#[test]
fn a_metas_quest_flags_are_its_characters_own() {
    let (mut run, mut dir) = rig("kept-quests");
    let flag = |run: &mut PluginRun| {
        let n = run.host().automation().expect("an engine");
        let folder = n.files().expect("files").metas_dir();
        std::fs::create_dir_all(&folder).expect("the metas folder");
        std::fs::write(
            folder.join("Quest.af"),
            "STATE: {Default}\n\tIF:\tAlways\n\t\tDO:\tChatExpr {`/e done `+cstr[testquestflag[stipend]]}\n",
        )
        .expect("a meta");
        run.advance(1.1);
        for a in [MetaAsk::Choose("Quest.af".into()), MetaAsk::Switch(true)] {
            run.host().meta_ask(a).expect("asked");
            run.advance(1.0);
        }
        run.server_says(&[pyreal_testkit::plugins::ui_event(
            &pyreal_protocol::comms::CommunicationTextboxString {
                text: "stipend - 1 solves (1764200000)\"Stipend\" 5 60".into(),
                text_type: 0,
            },
        )]);
        // The list the meta's question asked for ends unbounded, so it is taken in later.
        let said = done(&run.sent()).pop();
        run.advance(11.0);
        said
    };
    assert_eq!(flag(&mut run).as_deref(), Some("emote done False"));
    assert_eq!(flag(&mut run).as_deref(), Some("emote done True"));
    relog(&mut run, "Bryn");
    assert_eq!(flag(&mut run).as_deref(), Some("emote done False"));
    dir.cleanup().expect("cleaned up");
}

/// A settings profile loaded after a safety stop starts nothing, and the next login still comes
/// back as the stop left it.
#[test]
fn a_profile_loaded_after_a_safety_stop_starts_nothing() {
    let (mut run, mut dir) = rig("kept-stop-profile");
    singing(&mut run);
    for n in ["One", "Two"] {
        let act = Act::SaveAs {
            name: n.into(),
            replace: true,
        };
        run.host().named_file(Kind::Profile, act, None);
    }
    ask(&mut run, Ask::Switch(BotFeature::Vitals, true));
    run.set_link_quiet(Some(61_000));
    run.advance(2.0);
    run.set_link_quiet(None);
    run.advance(1.0);
    assert!(on(&mut run).is_empty());
    let before = sung(&run);
    run.host()
        .named_file(Kind::Profile, Act::Choose("One".into()), None);
    run.advance(3.0);
    for _ in 0..2 {
        assert_eq!(phase(&mut run), Phase::Paused { until: None });
        assert_eq!(on(&mut run), [BotFeature::Vitals]);
        assert_eq!(sung(&run), before);
        relog(&mut run, "Alba");
    }
    ask(&mut run, Ask::Resume);
    run.advance(2.0);
    assert!(sung(&run) > before, "goes on when resumed");
    dir.cleanup().expect("cleaned up");
}

/// The deaths before a settings profile was loaded count with those after it.
#[test]
fn a_runs_deaths_are_counted_on_when_a_settings_profile_loads() {
    let (mut run, mut dir) = rig("kept-deaths");
    stop_after_three_deaths(&mut run);
    singing(&mut run);
    for n in ["One", "Two"] {
        let act = Act::SaveAs {
            name: n.into(),
            replace: true,
        };
        run.host().named_file(Kind::Profile, act, None);
    }
    ask(&mut run, Ask::Switch(BotFeature::Vitals, true));
    for _ in 0..2 {
        run.die();
        run.advance(3.0);
        assert_eq!(phase(&mut run), Phase::Running);
    }
    run.host()
        .named_file(Kind::Profile, Act::Choose("One".into()), None);
    run.advance(3.0);
    assert_eq!(phase(&mut run), Phase::Running);
    run.die();
    run.advance(3.0);
    assert_eq!(
        phase(&mut run),
        Phase::Stopped(
            "Automation stopped because you died 3 times within an hour (Stop Macro After Deaths)."
                .into()
        )
    );
    dir.cleanup().expect("cleaned up");
}

/// What a meta put off with delayexec is not done once another character plays.
#[test]
fn what_a_meta_put_off_is_not_done_by_the_next_character() {
    for away in [0.5, 1.0, 1.5, 2.0, 2.5, 3.0] {
        let (mut run, mut dir) = rig("kept-delay");
        let n = run.host().automation().expect("an engine");
        let folder = n.files().expect("files").metas_dir();
        std::fs::create_dir_all(&folder).expect("the metas folder");
        std::fs::write(
            folder.join("Late.af"),
            "STATE: {Default}\n\tIF:\tAlways\n\t\tDO:\tDoAll\n\
             \t\t\tDoExpr {delayexec[4000,`chatbox[\\/e late]`]}\n\t\t\tSetState {Rest}\n\
             STATE: {Rest}\n\tIF:\tNever\n\t\tDO:\tNone\n",
        )
        .expect("a meta");
        run.advance(1.1);
        for a in [MetaAsk::Choose("Late.af".into()), MetaAsk::Switch(true)] {
            run.host().meta_ask(a).expect("asked");
        }
        run.advance(0.7);
        run.log_off();
        run.advance(away);
        run.log_on("Bryn");
        run.advance(4.0);
        let sent = done(&run.sent());
        assert!(sent.is_empty(), "{away}: {sent:?}");
        dir.cleanup().expect("cleaned up");
    }
}

/// Scrolls being made or a plan being applied, cut short by Stop All, the panic key, RynthSuite
/// off, a settings profile or a logout: nothing more is used up, and the run paused for the
/// scrolls goes on by itself where it was not stopped.
#[test]
fn crafting_cut_short_uses_nothing_more() {
    use pyreal_automation::scribe::{name_of, recipes};
    use pyreal_automation::tinker::material::STEEL;
    let recipe = recipes()
        .iter()
        .find(|r| r.name == "Focus Self")
        .expect("the recipe");
    let piece = |id: u32, name: &str| ScriptedObject {
        id,
        name: name.into(),
        obj_type: item_type::MISC,
        container: Some(SCRIPTED_PLAYER),
        stack: Some(1),
        useability: Some(0x08 | (0x08 << 16)),
        target_type: Some(item_type::MISC),
        ..ScriptedObject::default()
    };
    let bag = |id: u32| ScriptedObject {
        obj_type: item_type::TINKERING_MATERIAL,
        material: Some(STEEL),
        workmanship: Some(8.0),
        structure: Some(100),
        target_type: Some(item_type::ARMOR),
        ..piece(id, "Foolproof Steel")
    };
    for tinker in [false, true] {
        for how in 0..5 {
            let (mut run, mut dir) = rig("kept-crafting");
            two_profiles(&mut run);
            if tinker {
                run.spawn(vec![
                    ScriptedObject {
                        obj_type: item_type::ARMOR,
                        workmanship: Some(5.0),
                        material: Some(52),
                        ints: vec![(105, 5)],
                        ..piece(0x5000_0F01, "Leather Cap")
                    },
                    bag(0x5000_0F11),
                    bag(0x5000_0F12),
                ]);
                run.advance(1.5);
                run.type_line("/ra tinker count steel 2");
                run.type_line("/ra tinker assess");
                run.advance(2.0);
                run.type_line("/ra tinker apply");
            } else {
                ask(&mut run, Ask::Switch(BotFeature::Loot, true));
                run.spawn(vec![
                    piece(0x5000_0F11, name_of(recipe.base)),
                    piece(0x5000_0F12, "Mana Scarab"),
                    piece(0x5000_0F13, name_of(recipe.ink)),
                    piece(0x5000_0F14, name_of(recipe.glyph)),
                ]);
                run.advance(0.5);
                run.type_line("/ra scribe make focus self");
            }
            run.advance(0.5);
            let used = |run: &PluginRun| {
                run.sent()
                    .iter()
                    .filter(|l| l.starts_with("use_with_target"))
                    .count()
            };
            assert_eq!(
                used(&run),
                1,
                "{tinker} {:?} {:#?}",
                run.sent(),
                run.printed()
            );
            match how {
                0 => ask(&mut run, Ask::StopAll),
                1 => ask(&mut run, Ask::Panic),
                2 => {
                    run.host().set_automations_allowed(false);
                }
                3 => choose(&mut run, "Main"),
                _ => relog(&mut run, "Alba"),
            }
            run.remove(0x5000_0F11);
            if tinker {
                run.server_says(&[pyreal_testkit::plugins::ui_event(
                    &pyreal_protocol::comms::CommunicationTextboxString {
                        text: "Alba successfully applies the Steel Salvage (workmanship 8.00) to the Leather Cap.".into(),
                        text_type: 0,
                    },
                )]);
            } else {
                run.remove(0x5000_0F12);
                run.spawn(vec![piece(0x5000_0F15, name_of(recipe.infused))]);
            }
            run.advance(8.0);
            assert_eq!(used(&run), 1, "{tinker} {how}: {:?}", run.sent());
            let running = phase(&mut run) == Phase::Running;
            assert_eq!(running, how == 3, "{tinker} {how}: {:?}", phase(&mut run));
            dir.cleanup().expect("cleaned up");
        }
    }
}

/// A reconnect's hold, for the one login: whatever starts by itself waits for Start.
#[test]
fn a_hold_at_login_waits_for_start_whatever_starts_by_itself() {
    const HELD: &str = "Held for the test.";
    let (mut run, mut dir) = rig("kept-login-hold");
    starts_on_login(&mut run);
    running(&mut run);
    run.host().hold_automation_at_login(Some(HELD.to_owned()));
    relog(&mut run, "Alba");
    back_paused(&mut run, HELD);
    // Start goes on with all of it, and the next login starts by itself again.
    ask(&mut run, Ask::Resume);
    assert_eq!(phase(&mut run), Phase::Running);
    relog(&mut run, "Alba");
    assert_eq!(phase(&mut run), Phase::Running);
    // Hunt On Login is held too.
    run.host().set_where_to_hunt(WhereToHunt {
        on_login: true,
        ..WhereToHunt::default()
    });
    run.host().hold_automation_at_login(Some(HELD.to_owned()));
    relog(&mut run, "Alba");
    assert_eq!(phase(&mut run), Phase::Paused { until: None });
    assert!(!on(&mut run).contains(&BotFeature::CombatRoam));
    // A hold taken back holds nothing.
    run.host().hold_automation_at_login(Some(HELD.to_owned()));
    run.host().hold_automation_at_login(None);
    relog(&mut run, "Alba");
    assert_eq!(phase(&mut run), Phase::Running);
    dir.cleanup().expect("cleaned up");
}
