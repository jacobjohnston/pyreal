//! What the player sets in the Automation window, kept over a relog through the real client: every
//! switch, the rows' toggles and the pause, the window's options, a feature the world refuses at
//! the next login, an older file, Stop All and Panic, the watchdog's stops coming back paused, Test
//! Mode, and each character on each world with its own file.

use pyreal_automation::ai::Model;
use pyreal_automation::{MonsterRule, MonsterRules, Phase};
use pyreal_plugin_api::{BotFeature, BotRule, WorldPolicy};
use pyreal_plugin_host::automation::away::{AfterDeath, StaySafe};
use pyreal_plugin_host::automation::hunt::WhereToHunt;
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
        .join("automation")
        .join(world)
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
        BotFeature::Follow,
        BotFeature::CombatRoute,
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
    // Resumed, the fighting off with its ways of hunting, then an area in place of the route.
    ask(&mut run, Ask::Resume);
    ask(&mut run, Ask::Switch(BotFeature::Combat, false));
    ask(&mut run, Ask::Switch(BotFeature::CombatRoam, true));
    ask(&mut run, Ask::Toggle(BotFeature::Vitals, 0, false));
    relog(&mut run, "Alba");
    let now = on(&mut run);
    assert!(
        now.contains(&BotFeature::CombatRoam) && now.contains(&BotFeature::Combat),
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
        .join("automation")
        .join("Conformance")
        .join("Alba.toml");
    std::fs::write(
        &own,
        "format = 1\n[auto_buff]\nprofile = \"Fight\"\nrebuff_minutes = 12\n\
         [auto_loot]\nprofile = \"Salvage.utl\"\n",
    )
    .expect("the character's file");
    relog(&mut run, "Alba");
    ask(&mut run, Ask::Switch(BotFeature::BuffBot, true));
    for (f, k, v) in [
        (BotFeature::BuffBot, "post", "here"),
        (BotFeature::BuffBot, "cooldown_minutes", "7"),
        (BotFeature::BuffBot, "line_max", "4"),
        (BotFeature::BuffBot, "friends_first", "yes"),
        (BotFeature::BuffBotAi, "ai_model", Model::Sonnet.id()),
        (BotFeature::BuffBotAi, "ai_daily_cents", "75"),
        (BotFeature::BuffBotAi, "ai_per_player_hour", "3"),
    ] {
        run.host().set_automation_option(f, k, v);
    }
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
        deaths: 2,
        within_minutes: 60,
        hours: 3,
        log_out_minutes: 5,
    };
    run.host().set_stay_safe(safe);
    run.place_player(START_NS + 0.01, START_EW);
    run.host().set_where_to_hunt(WhereToHunt {
        route: Some("Square.nav".into()),
        radius: 90,
        revisit_minutes: 25,
        ..WhereToHunt::default()
    });
    run.host().centre_hunt_here();
    run.advance(0.5);
    let set = run
        .host()
        .automation()
        .expect("an engine")
        .where_to_hunt
        .clone();
    assert!(set.centre.is_some(), "the area's middle set");
    let ai = run.host().automation().expect("an engine").ai_settings();
    relog(&mut run, "Alba");
    let n = run.host().automation().expect("an engine");
    assert!(n.engine.is_on(BotFeature::BuffBot));
    match n
        .status()
        .feature(BotFeature::BuffBot)
        .and_then(|f| f.report.page.clone())
    {
        Some(pyreal_automation::Page::BuffOthers(d)) => {
            assert_eq!(
                (d.cooldown_minutes, d.line_max, d.friends_first),
                (7, 4, true)
            );
            assert!(d.post_place.is_some(), "the post");
        }
        _ => panic!("Buff Others' page"),
    }
    let back = n.ai_settings();
    assert_eq!(ai.model, Model::Sonnet);
    assert_eq!(
        (back.model, back.daily_limit, back.per_player_hour),
        (ai.model, ai.daily_limit, 3)
    );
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
    // Auto-Combat comes back with Auto-Buff, which it keeps on.
    assert_eq!(
        on(&mut run),
        [BotFeature::SelfBuff, BotFeature::Vitals, BotFeature::Combat]
    );
    dir.cleanup().expect("cleaned up");
}

#[test]
fn an_older_file_without_the_new_keys_loads_as_before() {
    let (mut run, mut dir) = rig("kept-older");
    let own = dir
        .path()
        .join("automation")
        .join("Conformance")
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
    assert_eq!(t["kept"]["buff_others"]["on"].as_bool(), Some(false));
    dir.cleanup().expect("cleaned up");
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

/// The switches on at a watchdog's stop, Buff Others' among them.
const STOPPED: [BotFeature; 3] = [BotFeature::Vitals, BotFeature::BuffBot, BotFeature::Combat];

/// Auto-Heal, Buff Others and Auto-Combat on, Hold stamina pressed in.
fn running(run: &mut PluginRun) {
    for f in STOPPED {
        ask(run, Ask::Switch(f, true));
    }
    ask(run, Ask::Toggle(BotFeature::Vitals, 1, true));
    run.advance(1.0);
}

/// Just after the watchdog's stop: the file keeps the switches and says paused, and why.
fn kept_paused(run: &mut PluginRun, dir: &pyreal_dat::testing::ScratchDir, line: &str) {
    assert!(matches!(phase(run), Phase::Stopped(_)), "{:?}", phase(run));
    let t = file(dir, "Conformance", "Alba");
    assert_eq!(kept_on(&t), ["vitals", "combat"], "{t:#?}");
    assert_eq!(t["kept"]["buff_others"]["on"].as_bool(), Some(true));
    assert_eq!(t["kept"]["automation"]["paused"].as_bool(), Some(true));
    assert_eq!(t["kept"]["automation"]["paused_why"].as_str(), Some(line));
}

/// At the login after: the switches on again through the gate, paused, with `line` in the log.
fn back_paused(run: &mut PluginRun, line: &str) {
    // Auto-Combat comes back with Auto-Buff, which it keeps on.
    let mut with: Vec<BotFeature> = STOPPED.to_vec();
    with.insert(0, BotFeature::SelfBuff);
    assert_eq!(on(run), with);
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
    run.host().set_stay_safe(StaySafe {
        deaths: 2,
        within_minutes: 60,
        ..StaySafe::default()
    });
    running(&mut run);
    run.die();
    run.advance(2.0);
    run.die();
    run.advance(2.0);
    let deaths = "Automation is paused because it stopped after 2 deaths in an hour.";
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
    // A new run after a stop is kept as it is: only what is on now, running.
    ask(&mut run, Ask::StopAll);
    running(&mut run);
    run.set_link_quiet(Some(61_000));
    run.advance(2.0);
    run.set_link_quiet(None);
    ask(&mut run, Ask::Switch(BotFeature::Vitals, true));
    let t = file(&dir, "Conformance", "Alba");
    assert_eq!(kept_on(&t), ["vitals"], "{t:#?}");
    assert_eq!(t["kept"]["automation"]["paused"].as_bool(), Some(false));
    assert_eq!(t["kept"]["buff_others"]["on"].as_bool(), Some(false));
    dir.cleanup().expect("cleaned up");
}

#[test]
fn test_mode_is_not_kept() {
    let (mut run, mut dir) = rig("kept-test-mode");
    ask(&mut run, Ask::Switch(BotFeature::Vitals, true));
    run.host().set_where_to_hunt(WhereToHunt {
        route: Some("Square.nav".into()),
        ..WhereToHunt::default()
    });
    run.host().set_hunt_test(true);
    run.advance(0.5);
    assert!(on(&mut run).contains(&BotFeature::CombatRoute));
    assert_eq!(kept_on(&file(&dir, "Conformance", "Alba")), ["vitals"]);
    relog(&mut run, "Alba");
    assert_eq!(on(&mut run), [BotFeature::Vitals]);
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
    assert_eq!(on(&mut run), [BotFeature::SelfBuff]);
    assert_eq!(kept_on(&file(&dir, "Elsewhere", "Alba")), ["combat"]);
    dir.cleanup().expect("cleaned up");
}
