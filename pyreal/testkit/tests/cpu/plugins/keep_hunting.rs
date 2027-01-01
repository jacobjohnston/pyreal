//! Keep Hunting While I Am Away through the real client over a scripted world: a death, the
//! respawn at the lifestone with vitae, the way back by the client's own journeys (walking, a
//! portal, a recall, whichever is cheapest), the corpse taken back where looting is allowed, the
//! hard stops, and an unattended hour with two deaths read back as its report.

use pyreal_automation::{AwayReport, Phase};
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::Ask;
use pyreal_rules::weenie::{bitfield, item_type};
use pyreal_testkit::plugins::{PluginRun, ScriptedObject, SCRIPTED_PLAYER};
use pyreal_testkit::scripted_fights::ScriptedFights;

/// Where the hunt is.
const HERE: (f64, f64) = (42.10, 33.60);
/// The lifestone, half a map unit (120 metres) south.
const LIFESTONE: (f64, f64) = (41.60, 33.60);
const SWORD: u32 = 0x5000_0301;
const MELEE: u32 = 0x0010_0000;

fn monster(id: u32, off: (f64, f64)) -> ScriptedObject {
    ScriptedObject {
        id,
        name: "Drudge Skulker".into(),
        obj_type: item_type::CREATURE,
        bitfield: bitfield::ATTACKABLE,
        place: Some((HERE.0 + off.0, HERE.1 + off.1)),
        health: Some((60, 60)),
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

fn mote(id: u32) -> ScriptedObject {
    ScriptedObject {
        id,
        name: "Pyreal Mote".into(),
        obj_type: item_type::MISC,
        value: 200,
        burden: Some(5),
        class: 0x2EE7,
        ..ScriptedObject::default()
    }
}

/// The scripted character at the hunt with Keep Hunting's `settings` file, Travel Back To My
/// Corpse on.
fn rig(name: &str, settings: &str) -> (PluginRun, pyreal_dat::testing::ScratchDir) {
    let dir = pyreal_dat::testing::ScratchDir::new(name).expect("a scratch folder");
    let auto = dir.path().join("automation");
    std::fs::create_dir_all(&auto).expect("the automation folder");
    let back = if settings.contains("after_death") {
        ""
    } else {
        "after_death = \"go_back\"\n"
    };
    let settings = format!("{back}{settings}");
    std::fs::write(auto.join("keep-hunting.toml"), settings).expect("the settings file");
    let mut run = PluginRun::new().with_fights(ScriptedFights::new(30));
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    // The log's times follow the simulated frames: 2026-11-30 22:00:00 UTC at frame time 0.
    run.host().set_automation_wall(Some(1_796_076_000_000));
    // The engine reads the frame time alone, so the machine's load never moves its clock.
    run.host().set_automation_steady(true);
    run.scripted_world("Alba", vec![sword(), monster(0x8000_0501, (0.0, 0.02))]);
    run.place_player(HERE.0, HERE.1);
    run.set_vitals((400, 400), (400, 400), (400, 400));
    run.advance(0.5);
    (run, dir)
}

fn log(run: &mut PluginRun) -> Vec<String> {
    run.host()
        .automation()
        .expect("an engine for the character")
        .engine
        .log()
        .lines()
        .map(|l| l.text.clone())
        .collect()
}

fn on(run: &mut PluginRun) {
    run.host()
        .ask_automation(Ask::Switch(BotFeature::CombatUnattended, true));
    run.advance(0.2);
}

fn has(run: &mut PluginRun, text: &str) -> bool {
    log(run).iter().any(|l| l.contains(text))
}

fn phase(run: &mut PluginRun) -> Phase {
    run.host().automation().expect("an engine").engine.phase()
}

/// The world's journeys: `portals` and `recalls` of the scripted travel.
fn portal(at: (f64, f64), to: (f64, f64)) -> pyreal_testkit::scripted_travel::ScriptedPortal {
    pyreal_testkit::scripted_travel::ScriptedPortal {
        name: "Portal to the Hunt".into(),
        class: 0x1234,
        at: pyreal_plugin_host::places::from_coords(at.0, at.1, 0.0).expect("on the map"),
        to: pyreal_plugin_host::places::from_coords(to.0, to.1, 0.0).expect("on the map"),
        source: pyreal_navigation::EdgeSource::Learned,
        refuses: false,
    }
}

/// Dead by a drudge with two motes on the character; back at `stone` 8 seconds later.
fn die_and_come_back(run: &mut PluginRun, stone: (f64, f64), vitae: f32, items: [u32; 2]) {
    run.killed_by("Drudge Skulker", vec![mote(items[0]), mote(items[1])]);
    run.advance(8.0);
    run.come_back(stone.0, stone.1, vitae);
}

#[test]
fn a_death_through_the_client_comes_back_with_vitae_walks_back_and_takes_the_corpse() {
    let (mut run, mut dir) = rig("keep-hunting-death", "hours = 1\n");
    on(&mut run);
    assert!(run
        .host()
        .automation()
        .expect("an engine")
        .engine
        .is_on(BotFeature::Combat));
    run.advance(20.0);
    die_and_come_back(&mut run, LIFESTONE, 0.95, [0x8000_0901, 0x8000_0902]);
    run.advance(120.0);
    let l = log(&mut run);
    let at = |t: &str| {
        l.iter()
            .position(|x| x.contains(t))
            .unwrap_or_else(|| panic!("no {t:?} in {l:#?}"))
    };
    let order = [
        at("Death recovery: Died around 42.1N 33.6E to a Drudge Skulker."),
        at("Death recovery: Came back to life with 5 percent vitae."),
        at("Death recovery: Walked 120 meters back to the location of death."),
        at("Corpse recovery: Took 2 items back from the corpse."),
        at("Death recovery: Back where the hunt began"),
    ];
    assert!(order.windows(2).all(|w| w[0] < w[1]), "{order:?}");
    // The motes are back in the pack, and the character is back where it hunted.
    for id in [0x8000_0901, 0x8000_0902] {
        assert_eq!(run.container_of(id), Some(SCRIPTED_PLAYER), "{id:x}");
    }
    let (ns, ew, _) = run.player_place().expect("in the world");
    assert!(
        (ns - HERE.0).abs() < 0.03 && (ew - HERE.1).abs() < 0.03,
        "{ns} {ew}"
    );
    // The way back went out as a journey of the client's travel, shown on the radar and map.
    assert!(matches!(phase(&mut run), Phase::Running));
    dir.cleanup().expect("cleaned up");
}

#[test]
fn the_way_back_is_the_clients_cheapest_journey_walking_a_portal_or_a_recall() {
    let far = (30.0, 20.0);
    let near_hunt = (HERE.0 - 0.02, HERE.1);
    for (name, stone, portals, recalls, line) in [
        (
            "walking",
            LIFESTONE,
            vec![],
            vec![],
            "Walked 120 meters back",
        ),
        (
            "a portal",
            far,
            vec![portal((far.0, far.1 + 0.02), near_hunt)],
            vec![],
            "Returned to the location of death via 1 portal, including",
        ),
        (
            "a recall",
            far,
            vec![],
            vec![pyreal_testkit::scripted_travel::ScriptedRecall {
                recall: pyreal_navigation::Recall::Marketplace,
                to: pyreal_plugin_host::places::from_coords(near_hunt.0, near_hunt.1, 0.0)
                    .expect("on the map"),
            }],
            "Returned to the location of death via 1 recall",
        ),
    ] {
        let (mut run, mut dir) = rig(&format!("keep-hunting-way-{}", name.replace(' ', "-")), "");
        run.scripted_portals(&portals, recalls);
        on(&mut run);
        run.advance(10.0);
        die_and_come_back(&mut run, stone, 0.95, [0x8000_0911, 0x8000_0912]);
        run.advance(240.0);
        assert!(has(&mut run, line), "{name}: {:#?}", log(&mut run));
        assert!(
            has(&mut run, "Death recovery: Back where the hunt began"),
            "{name}: {:#?}",
            log(&mut run)
        );
        assert!(
            has(&mut run, "Corpse recovery: Took 2 items back"),
            "{name}"
        );
        dir.cleanup().expect("cleaned up");
    }
}

#[test]
fn the_corpse_is_left_where_the_world_does_not_allow_looting_through_the_client() {
    let (mut run, mut dir) = rig("keep-hunting-no-loot", "");
    let mut p = pyreal_plugin_api::WorldPolicy::published(std::collections::BTreeMap::new());
    p.default = pyreal_plugin_api::DomainRule::Allow;
    for (k, r) in [
        ("combat", pyreal_plugin_api::BotRule::Allow),
        ("combat_unattended", pyreal_plugin_api::BotRule::Allow),
        ("loot", pyreal_plugin_api::BotRule::Deny),
    ] {
        p.bots.rules.insert(k.into(), r);
    }
    run.host().set_world_policy(p);
    run.advance(0.2);
    on(&mut run);
    run.advance(10.0);
    die_and_come_back(&mut run, LIFESTONE, 0.95, [0x8000_0921, 0x8000_0922]);
    run.advance(120.0);
    assert!(has(
        &mut run,
        "Corpse recovery: The corpse was left because this server blocks Auto-Loot."
    ));
    assert_ne!(run.container_of(0x8000_0921), Some(SCRIPTED_PLAYER));
    assert!(
        !run.sent().iter().any(|s| s.starts_with("use ")),
        "the corpse is not opened"
    );
    assert!(has(&mut run, "Death recovery: Back where the hunt began"));
    dir.cleanup().expect("cleaned up");
}

/// Lag and a dropped session reach the watchdog from the client, and each stop says why and
/// leaves the character at peace.
#[test]
fn the_clients_lag_and_disconnect_stop_the_run_with_their_reasons() {
    for (what, said) in [
        (
            "lag",
            "Automation stopped because the game lagged for a minute.",
        ),
        (
            "disconnect",
            "Automation stopped because you were disconnected.",
        ),
    ] {
        let (mut run, mut dir) = rig(&format!("keep-hunting-{what}"), "");
        on(&mut run);
        run.advance(5.0);
        if what == "lag" {
            run.set_link_quiet(Some(30_000));
            run.advance(2.0);
            assert!(
                matches!(phase(&mut run), Phase::Running),
                "half a minute is fine"
            );
            run.set_link_quiet(Some(61_000));
        } else {
            run.disconnect();
        }
        run.advance(2.0);
        assert_eq!(phase(&mut run), Phase::Stopped(said.into()), "{what}");
        assert!(run.printed().iter().any(|l| l.contains(said)), "{what}");
        dir.cleanup().expect("cleaned up");
    }
}

/// The real client hunts an hour on its fake clock with nobody at the keyboard: two deaths, each
/// recovered from, monsters coming as they die, and the server's limit of an hour stopping it.
/// The report opens by itself and reads the same from the files.
#[test]
fn an_unattended_hour_with_two_deaths_through_the_client_reads_back_as_its_report() {
    use pyreal_client_model::{StatKey, StatType, StatValue};
    let started = std::time::Instant::now();
    let (mut run, mut dir) = rig("keep-hunting-hour", "log_out_minutes = 5\n");
    let mut policy = pyreal_plugin_api::WorldPolicy::unpublished();
    policy.bots.max_session_hours = 1;
    run.host().set_world_policy(policy);
    on(&mut run);
    let mut next = 0x8000_0600_u32;
    let mut alive = vec![0x8000_0501_u32];
    let mut deaths = 0;
    let mut second = 0.0;
    while second < 4_000.0 {
        // Two deaths, at 20 and 45 minutes.
        if (second == 1_200.0 || second == 2_700.0) && deaths < 2 {
            deaths += 1;
            let vitae = if deaths == 1 { 0.95 } else { 0.90 };
            die_and_come_back(
                &mut run,
                LIFESTONE,
                vitae,
                [0x8000_0A00 + deaths * 2, 0x8000_0A01 + deaths * 2],
            );
        }
        // The dead leave, and others come.
        let dead: Vec<u32> = alive
            .iter()
            .copied()
            .filter(|id| {
                run.fights()
                    .and_then(|f| f.hp(*id))
                    .is_some_and(|(h, _)| h <= 0)
            })
            .collect();
        for id in dead {
            alive.retain(|a| *a != id);
            run.remove(id);
        }
        while alive.len() < 2 {
            next += 1;
            let off = if next.is_multiple_of(2) { 0.02 } else { -0.02 };
            run.spawn(vec![monster(next, (0.0, off))]);
            alive.push(next);
        }
        let kills = run.host().automation().map_or(0, |n| n.away.kills());
        if let Some(q) = run.world_mut().player_qualities_mut() {
            q.set(
                StatKey::new(StatType::Int64, 1),
                StatValue::Int64(i64::from(kills) * 1_500),
            );
        }
        run.advance(10.0);
        second += 10.0;
        if matches!(phase(&mut run), Phase::Stopped(_)) {
            break;
        }
    }
    let said = "Automation stopped because this server allows it for at most 1 hour at a time.";
    assert_eq!(phase(&mut run), Phase::Stopped(said.into()));
    assert!(run
        .sent()
        .iter()
        .any(|s| s.contains("peace") || s.contains("ChangeCombatMode")));
    // The report the window is handed, and the same read from the files.
    let shown = run
        .host()
        .take_away_report()
        .expect("the report is handed over");
    let filed = AwayReport::from_files(dir.path(), "Alba").expect("a run in the files");
    assert_eq!(shown.headline(), filed.headline());
    let r = filed;
    assert_eq!(
        r.why().as_deref(),
        Some("this server allows it for at most 1 hour at a time")
    );
    assert!(
        r.lasted().as_secs().abs_diff(3_600) <= 1,
        "{:?}",
        r.lasted()
    );
    assert_eq!(r.deaths.len(), 2);
    assert_eq!(r.deaths[0].vitae, Some(5));
    assert_eq!(r.deaths[1].vitae, Some(10));
    assert!(r.deaths.iter().all(|d| d.back), "{:#?}", r.deaths);
    assert!(r
        .deaths
        .iter()
        .all(|d| d.corpse.as_deref() == Some("Took 2 items back from the corpse.")));
    let kills = run.host().automation().map_or(0, |n| n.away.kills());
    assert_eq!(r.kills, kills);
    assert!(r.kills > 30, "{}", r.kills);
    assert_eq!(r.experience, u64::from(r.kills) * 1_500);
    assert_eq!(r.by_hour, [r.experience]);
    // The logout five minutes after the stop: the session goes back to the character list, and
    // the character's log file says so.
    run.advance(280.0);
    assert!(run.host().automation().is_some(), "still in the world");
    run.advance(30.0);
    assert_ne!(
        run.phase(),
        pyreal_client_runtime::frame_hook::SessionPhase::InWorld
    );
    let file =
        pyreal_automation::log::read_lines(&pyreal_automation::log::log_path(dir.path(), "Alba"))
            .expect("the log file");
    assert!(file
        .iter()
        .any(|l| l.text == "Logged out after the stop, as set."));
    let again = AwayReport::from_files(dir.path(), "Alba").expect("a run in the files");
    assert!(again.logged_out.is_some());
    assert!(
        again.headline().ends_with("It logged out at 11:05 PM."),
        "{}",
        again.headline()
    );
    eprintln!(
        "an unattended hour through the client took {:.1} s",
        started.elapsed().as_secs_f64()
    );
    dir.cleanup().expect("cleaned up");
}

/// Leave Game On Death: a death stops the run, and a minute later Log out goes back to the
/// character list while Exit the game logs out and closes the game.
#[test]
fn a_death_logs_out_or_closes_the_game_as_leave_game_on_death_says() {
    for (close, sent, not_sent) in [(false, "log_off", "quit"), (true, "quit", "log_off")] {
        let settings =
            format!("after_death = \"stop\"\nlog_out_minutes = 1\nclose_game = {close}\n");
        let (mut run, mut dir) = rig(&format!("leave-on-death-{close}"), &settings);
        on(&mut run);
        run.advance(10.0);
        die_and_come_back(&mut run, LIFESTONE, 0.95, [0x8000_0B01, 0x8000_0B02]);
        run.advance(5.0);
        assert!(
            matches!(phase(&mut run), Phase::Stopped(_)),
            "close_game {close}: the death stops the run"
        );
        assert!(
            !run.moves().iter().any(|m| m == sent),
            "not before the minute"
        );
        run.advance(60.0);
        let moves = run.moves();
        assert!(
            moves.iter().any(|m| m == sent),
            "close_game {close}: {moves:?}"
        );
        assert!(
            !moves.iter().any(|m| m == not_sent),
            "close_game {close}: {moves:?}"
        );
        // RynthSuite's own log-out leaves nothing on the character screen.
        assert!(!moves.iter().any(|m| m.starts_with("notice ")), "{moves:?}");
        dir.cleanup().expect("cleaned up");
    }
}

const COAT: u32 = 0x8000_0931;
const RING: u32 = 0x8000_0932;
const BAND: u32 = 0x8000_0933;

/// A coat over the chest and arms, and a ring on each hand.
fn worn_things() -> [ScriptedObject; 3] {
    let worn = |id, name: &str, obj_type, locations, at| ScriptedObject {
        id,
        name: name.into(),
        obj_type,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(locations),
        worn: true,
        worn_at: at,
        ..ScriptedObject::default()
    };
    let fingers = 0x000C_0000;
    [
        worn(COAT, "Leather Coat", item_type::ARMOR, 0x0000_1A00, None),
        worn(
            RING,
            "Gold Ring",
            item_type::JEWELRY,
            fingers,
            Some(0x0008_0000),
        ),
        worn(
            BAND,
            "Silver Ring",
            item_type::JEWELRY,
            fingers,
            Some(0x0004_0000),
        ),
    ]
}

/// What was worn at a death is put back on once the corpse gave it back, the coat over all it
/// covers and each ring on its own hand.
#[test]
fn what_was_worn_at_a_death_is_put_on_again_through_the_client() {
    let (mut run, mut dir) = rig("keep-hunting-rewear", "");
    run.spawn(worn_things().to_vec());
    on(&mut run);
    run.advance(10.0);
    // The server takes each off and into the corpse.
    for id in [COAT, RING, BAND] {
        run.server_says(&[super::ui_event(
            &pyreal_protocol::objects::ItemServerSaysContainId {
                item: pyreal_primitives::ObjectId(id),
                container: pyreal_primitives::ObjectId(0x8000_0999),
                slot: 0,
                container_properties: 0,
            },
        )]);
        run.remove(id);
    }
    let in_corpse = worn_things().map(|o| ScriptedObject {
        worn: false,
        worn_at: None,
        ..o
    });
    run.killed_by("Drudge Skulker", in_corpse.to_vec());
    run.advance(8.0);
    run.come_back(LIFESTONE.0, LIFESTONE.1, 0.95);
    let before = run.sent().len();
    run.advance(120.0);
    let sent: Vec<String> = run.sent()[before..].to_vec();
    let l = log(&mut run);
    let wields: Vec<&str> = sent
        .iter()
        .map(String::as_str)
        .filter(|s| s.starts_with("wield 0x80"))
        .collect();
    let all = [
        "wield 0x80000931 0x1a00",
        "wield 0x80000933 0x40000",
        "wield 0x80000932 0x80000",
    ];
    assert_eq!(wields, all, "{sent:#?} {l:#?}");
    let line = "Death recovery: Re-equipped 3 items worn before death.";
    assert!(l.iter().any(|x| x == line), "{l:#?}");
    dir.cleanup().expect("cleaned up");
}
