//! Imported metas and the bots' command words through the real client over a scripted world: a
//! rule RynthAi marked disabled never runs, a bot's command line is never sent to the world,
//! RynthAi's own conditions on the vitals, vitae and kills hold, and `/vt`, `/ra` typed or in a
//! meta work the client's automation.

use pyreal_client_model::Request;
use pyreal_plugin_host::Package;
use pyreal_rules::weenie::{bitfield, item_type};
use pyreal_testkit::plugins::{PluginRun, ScriptedObject, SCRIPTED_PLAYER};

const ID: &str = "test.metas";

/// Where the character stands.
const HERE: (f64, f64) = (42.10, 33.60);

/// A run of a plugin whose `main.lua` is `main`, logged in at [`HERE`] with `objects` about.
fn meta_run(main: &str, objects: Vec<ScriptedObject>) -> PluginRun {
    let manifest = format!(
        "id = \"{ID}\"\nname = \"Metas\"\nversion = \"1.0.0\"\napi = \"0.7\"\n\
         [permissions]\n\"chat.send\" = \"says what its meta says\"\n"
    );
    let package = Package {
        origin: ID.into(),
        files: [
            ("plugin.toml".to_owned(), manifest.into_bytes()),
            ("main.lua".to_owned(), main.as_bytes().to_vec()),
        ]
        .into(),
    };
    let mut run = PluginRun::new();
    run.load(package);
    run.scripted_world("Alba", objects);
    run.place_player(HERE.0, HERE.1);
    run
}

/// The states the meta has entered, from its `state` lines.
fn states(run: &PluginRun) -> Vec<String> {
    run.console(ID)
        .iter()
        .filter_map(|l| l.strip_prefix("state\t").map(str::to_owned))
        .collect()
}

/// The lines the client sent the world to say.
fn talk(run: &PluginRun) -> Vec<String> {
    run.requests()
        .iter()
        .filter_map(|r| match r {
            Request::Talk(t) => Some(t.message.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_meta_rule_marked_disabled_never_runs_and_is_not_written_to_a_met() {
    let main = r#"
local meta = require("dereth.meta")
local af = "STATE: {Default} ~~ {\n\t~~ @disabled\n\tIF:\tAlways\n\t\tDO:\tSetState {Bad}\n" ..
	"\tIF:\tSecsInStateGE 1\n\t\tDO:\tSetState {Good}\n~~ }\n" ..
	"STATE: {Bad} ~~ {\n\tIF:\tNever\n\t\tDO:\tNone\n~~ }\n" ..
	"STATE: {Good} ~~ {\n\tIF:\tNever\n\t\tDO:\tNone\n~~ }\n"
print("rules", #meta.read_met(af).rules, #meta.read_met(meta.write_met(meta.read_met(af))).rules)
local m = meta.load_met(af)
m:on_state(function(new) print("state", new) end)
on("session.login", function() m:start() end)
"#;
    let mut run = meta_run(main, Vec::new());
    run.advance(3.0);
    let out = run.console(ID);
    assert!(out.contains(&"rules\t4\t3".to_owned()), "{out:?}");
    assert_eq!(states(&run), ["Good"], "{out:?}");
}

#[test]
fn a_metas_bot_command_lines_are_never_sent_to_the_world() {
    let main = r#"
local meta = require("dereth.meta")
local af = "STATE: {Default} ~~ {\n\tIF:\tAlways\n\t\tDO:\tDoAll\n" ..
	"\t\t\tChat {/vt opt set EnableCombat true}\n" ..
	"\t\t\tChat {/vt start}\n" ..
	"\t\t\tChat {/RA stop}\n" ..
	"\t\t\tChat {@mt jump}\n" ..
	"\t\t\tChat {／ub follow Bob}\n" ..
	"\t\t\tChatExpr {`/vt nav load x`}\n" ..
	"\t\t\tChat {/vtank hello}\n" ..
	"\t\t\tSetState {Done}\n~~ }\n" ..
	"STATE: {Done} ~~ {\n\tIF:\tNever\n\t\tDO:\tNone\n~~ }\n"
local engine = {
	command = function(line)
		if line == "/vt opt set EnableCombat true" then
			print("engine", line)
			return true
		end
		return false
	end,
}
local m = meta.load_met(af, { engine = engine })
m:on_state(function(new) print("state", new) end)
on("session.login", function() m:start() end)
"#;
    let mut run = meta_run(main, Vec::new());
    run.advance(3.0);
    let out = run.console(ID);
    assert_eq!(states(&run), ["Done"], "{out:?}");
    assert!(
        out.contains(&"engine\t/vt opt set EnableCombat true".to_owned()),
        "{out:?}"
    );
    for line in [
        "/vt start",
        "/RA stop",
        "@mt jump",
        "／ub follow Bob",
        "/vt nav load x",
    ] {
        assert!(
            out.contains(&format!("Not sent to the world: {line}")),
            "{line} in {out:?}"
        );
    }
    // Only the line that is no bot's command word reaches the world.
    assert_eq!(talk(&run), ["@vtank hello"]);
}

#[test]
fn rynthais_own_meta_conditions_hold_on_the_vitals_vitae_and_kills() {
    let main = r#"
local meta = require("dereth.meta")
local af = "STATE: {Default} ~~ {\n\tIF:\tMainHealthLE 50\n\t\tDO:\tSetState {Low}\n~~ }\n" ..
	"STATE: {Low} ~~ {\n\tIF:\tMainManaPHE 90\n\t\tDO:\tSetState {Mana}\n~~ }\n" ..
	"STATE: {Mana} ~~ {\n\tIF:\tVitaePHE 10\n\t\tDO:\tSetState {Vitae}\n~~ }\n" ..
	"STATE: {Vitae} ~~ {\n\tIF:\tNoKillsInMins 0.05\n\t\tDO:\tSetState {Quiet}\n~~ }\n" ..
	"STATE: {Quiet} ~~ {\n\tIF:\tNever\n\t\tDO:\tNone\n~~ }\n"
local m = meta.load_met(af)
for _, u in ipairs(m.unsupported) do print("unsupported", u) end
m:on_state(function(new) print("state", new) end)
on("session.login", function() m:start() end)
on("combat.kill", function(e) print("kill", e.name, tostring(e.own)) end)
"#;
    let drudge = ScriptedObject {
        id: 0x8000_0501,
        name: "Drudge Skulker".into(),
        obj_type: item_type::CREATURE,
        bitfield: bitfield::ATTACKABLE,
        place: Some((HERE.0, HERE.1 + 0.01)),
        ..ScriptedObject::default()
    };
    let mut run = meta_run(main, vec![drudge]);
    run.set_vitals((100, 100), (100, 100), (50, 100));
    run.advance(1.0);
    assert!(states(&run).is_empty(), "{:?}", run.console(ID));
    run.set_vitals((40, 100), (100, 100), (50, 100));
    run.advance(1.0);
    assert_eq!(states(&run), ["Low"]);
    run.set_vitals((40, 100), (100, 100), (95, 100));
    run.advance(1.0);
    assert_eq!(states(&run), ["Low", "Mana"]);
    run.come_back(HERE.0, HERE.1, 0.95);
    run.advance(1.0);
    assert_eq!(states(&run), ["Low", "Mana"], "5 percent vitae is under 10");
    // An own kill just now: no kill for three seconds counts from it.
    run.server_says(&[
        pyreal_testkit::plugins::ui_event(&pyreal_protocol::combat::VictimNotificationOther {
            message: "You killed Drudge Skulker!".into(),
        }),
        pyreal_testkit::scripted_fights::death_motion(0x8000_0501),
    ]);
    run.advance(0.5);
    assert!(run
        .console(ID)
        .contains(&"kill\tDrudge Skulker\ttrue".to_owned()));
    run.come_back(HERE.0, HERE.1, 0.9);
    run.advance(1.0);
    assert_eq!(
        states(&run),
        ["Low", "Mana", "Vitae"],
        "{:?}",
        run.console(ID)
    );
    run.advance(0.5);
    assert_eq!(
        states(&run),
        ["Low", "Mana", "Vitae"],
        "too soon after the kill"
    );
    run.advance(2.0);
    assert_eq!(states(&run), ["Low", "Mana", "Vitae", "Quiet"]);
    assert!(
        !run.console(ID).iter().any(|l| l.starts_with("unsupported")),
        "{:?}",
        run.console(ID)
    );
}

/// A scripted character holding a wand, Creature Enchantment at 400, its casts landing.
fn caster_run() -> PluginRun {
    let wand = ScriptedObject {
        id: 0x5000_0101,
        name: "Bone Wand".into(),
        obj_type: item_type::CASTER,
        container: Some(pyreal_testkit::plugins::SCRIPTED_PLAYER),
        locations: Some(0x0100_0000),
        worn: true,
        value: 50,
        ..ScriptedObject::default()
    };
    let mut run = PluginRun::new();
    run.casts_land(true);
    run.scripted_world("Alba", vec![wand]);
    run.set_skill("Creature Enchantment", 400);
    run
}

fn engine_lines(run: &mut PluginRun) -> Vec<String> {
    run.host()
        .automation()
        .expect("an engine")
        .engine
        .log()
        .lines()
        .map(|l| l.text.clone())
        .collect()
}

#[test]
fn the_bots_command_words_typed_switch_stop_pause_and_start_the_automation() {
    use pyreal_plugin_api::BotFeature;
    let mut run = caster_run();
    let on = |run: &mut PluginRun| {
        run.host()
            .automation()
            .expect("an engine")
            .engine
            .is_on(BotFeature::SelfBuff)
    };
    run.type_line("/vt start");
    run.advance(0.5);
    assert!(
        run.printed()
            .iter()
            .any(|l| l.contains("Nothing is switched on.")),
        "{:?}",
        run.printed()
    );
    run.type_line("/vt opt set EnableBuffing true");
    run.advance(0.5);
    assert!(on(&mut run));
    run.type_line("/vt opt get EnableBuffing");
    run.type_line("/ra stop");
    run.advance(0.5);
    run.type_line("/RA start");
    run.advance(0.5);
    run.type_line("/ra pause 30");
    run.advance(0.5);
    run.type_line("/ub mexec 1");
    run.advance(0.5);
    let lines = engine_lines(&mut run);
    // RynthAi's MacroStopWho names a typed stop for what it was.
    assert!(
        lines.contains(&"Paused by a typed stop command.".to_owned()),
        "{lines:?}"
    );
    assert!(lines.contains(&"Resumed by you.".to_owned()), "{lines:?}");
    assert!(
        lines.iter().any(|l| l.starts_with("Paused by you for")),
        "{lines:?}"
    );
    let printed = run.printed();
    for said in [
        "Auto-Buff is switched on.",
        "Auto-Buff is on.",
        "Automation is stopped until /ra start.",
        "Automation carries on.",
        "Automation is paused for 30 seconds.",
    ] {
        assert!(
            printed.iter().any(|l| l.contains(said)),
            "{said} in {printed:?}"
        );
    }
    assert!(printed.iter().any(|l| l.contains("1 = 1")), "{printed:?}");
    // None of it went to the world.
    assert!(talk(&run).is_empty(), "{:?}", talk(&run));
    assert!(on(&mut run), "a stop leaves what is switched on");
}

#[test]
fn a_metas_vt_opt_set_line_switches_the_clients_feature() {
    let manifest = "id = \"test.vtopt\"\nname = \"Meta\"\nversion = \"1.0.0\"\napi = \"0.7\"\n\
                    [permissions]\n\"auto.buff\" = \"buffs\"\n";
    let main = r#"
local meta = require("dereth.meta")
local af = "STATE: {Default} ~~ {\n\tIF:\tAlways\n\t\tDO:\tDoAll\n" ..
	"\t\t\tChat {/vt opt set EnableBuffing true}\n" ..
	"\t\t\tChat {/vt opt set EnableFlying true}\n" ..
	"\t\t\tSetState {Done}\n~~ }\n" ..
	"STATE: {Done} ~~ {\n\tIF:\tNever\n\t\tDO:\tNone\n~~ }\n"
local m = meta.load_met(af, { engine = automation.engine() })
on("session.login", function() m:start() end)
"#;
    let package = Package {
        origin: "test.vtopt".into(),
        files: [
            ("plugin.toml".to_owned(), manifest.as_bytes().to_vec()),
            ("main.lua".to_owned(), main.as_bytes().to_vec()),
        ]
        .into(),
    };
    let mut run = PluginRun::new();
    run.load(package);
    run.scripted_world("Alba", Vec::new());
    run.advance(3.0);
    let n = run.host().automation().expect("engine");
    assert!(n.engine.is_on(pyreal_plugin_api::BotFeature::SelfBuff));
    let out = run.console("test.vtopt");
    assert!(
        out.contains(
            &"/vt opt set EnableFlying true: EnableFlying is not an option this client's automation has."
                .to_owned()
        ),
        "{out:?}"
    );
    assert!(talk(&run).is_empty());
}

/// A plugin with the client's meta runner's permissions playing `af` on `automation.engine()`.
fn engine_meta_run(af_lines: &str, objects: Vec<ScriptedObject>) -> PluginRun {
    let id = "test.metawords";
    let manifest = format!(
        "id = \"{id}\"\nname = \"Meta\"\nversion = \"1.0.0\"\napi = \"0.7\"\n\
         [permissions]\n\"auto.buff\" = \"m\"\n\"auto.combat\" = \"m\"\n\"auto.heal\" = \"m\"\n\
         \"auto.nav\" = \"m\"\n\"auto.loot\" = \"m\"\n\"auto.craft\" = \"m\"\n\
         \"auto.support\" = \"m\"\n\"auto.vendor\" = \"m\"\n"
    );
    let main = format!(
        "local meta = require(\"dereth.meta\")\n\
         local m = meta.load_met([==[{af_lines}]==], {{ engine = automation.engine() }})\n\
         m:on_state(function(new) print(\"state\", new) end)\n\
         on(\"session.login\", function() m:start() end)\n"
    );
    let package = Package {
        origin: id.into(),
        files: [
            ("plugin.toml".to_owned(), manifest.into_bytes()),
            ("main.lua".to_owned(), main.into_bytes()),
        ]
        .into(),
    };
    let mut run = PluginRun::new();
    run.load(package);
    run.scripted_world("Alba", objects);
    run.place_player(HERE.0, HERE.1);
    run
}

#[test]
fn a_metas_command_words_and_options_reach_the_automation_and_the_world() {
    const GATEWAY: u32 = 0x8000_0601;
    let gateway = ScriptedObject {
        id: GATEWAY,
        name: "Gateway".into(),
        obj_type: item_type::PORTAL,
        bitfield: bitfield::STUCK,
        place: Some((HERE.0, HERE.1 + 0.005)),
        ..ScriptedObject::default()
    };
    // An unbraced Chat line is read whole; a SetOpt's value is an expression.
    let af = "STATE: {Default} ~~ {\n\tIF:\tAlways\n\t\tDO:\tDoAll\n\
              \t\t\tChat /mt usep gate\n\
              \t\t\tChat {/vt opt set AttackDistance .05}\n\
              \t\t\tDoExpr {setvar[pets, 1]}\n\
              \t\t\tSetOpt {SummonPets} {getvar[pets]==1}\n\
              \t\t\tChat {/vt opt set OpenDoors true}\n\
              \t\t\tChat {/vt opt set AutoStack true}\n\
              \t\t\tChat {/vt opt set DoorIDRange .05}\n\
              \t\t\tChat {/vt nav load Nowhere}\n\
              \t\t\tSetState {Done}\n~~ }\n\
              STATE: {Done} ~~ {\n\tIF:\tNever\n\t\tDO:\tNone\n~~ }\n";
    let mut run = engine_meta_run(af, vec![gateway]);
    run.advance(3.0);
    let out = run.console("test.metawords");
    assert!(out.contains(&"state\tDone".to_owned()), "{out:?}");
    // The world word went to the world as a use of the gateway.
    assert!(
        run.requests()
            .iter()
            .any(|r| matches!(r, Request::UseEvent(m) if m.object.0 == GATEWAY)),
        "{:?}",
        run.requests()
    );
    // The options reached Auto-Combat: .05 map units are 12 metres.
    let s = run.host().automation().expect("engine").combat.settings();
    assert!((s.range - 12.0).abs() < 0.01, "{}", s.range);
    assert!(s.summon, "SetOpt's value was evaluated");
    let hunt = &run.host().automation().expect("engine").where_to_hunt;
    assert!(hunt.open_doors, "OpenDoors turned opening doors on");
    let said = "/vt opt set DoorIDRange .05: DoorIDRange is not available here: Pyreal knows every door near without a range.";
    assert!(out.contains(&said.to_owned()), "{said} in {out:?}");
    assert!(!out.iter().any(|l| l.contains("AutoStack is")), "{out:?}");
    assert!(
        out.iter()
            .any(|l| l.starts_with("/vt nav load Nowhere: No route called Nowhere")),
        "{out:?}"
    );
    assert!(
        !out.iter().any(|l| l.starts_with("Not sent to the world")),
        "{out:?}"
    );
    assert!(talk(&run).is_empty(), "{:?}", talk(&run));
}

#[test]
fn a_metas_need_to_buff_follows_auto_buff_and_holds_while_buffing_rests() {
    use pyreal_plugin_api::BotFeature;
    let main = r#"
task.every(250, function() print("need", tostring(automation.engine().need_to_buff())) end)
"#;
    let mut run = caster_run();
    let manifest = "id = \"test.need\"\nname = \"Need\"\nversion = \"1.0.0\"\napi = \"0.7\"\n";
    run.load(Package {
        origin: "test.need".into(),
        files: [
            ("plugin.toml".to_owned(), manifest.as_bytes().to_vec()),
            ("main.lua".to_owned(), main.as_bytes().to_vec()),
        ]
        .into(),
    });
    run.advance(1.0);
    let last = |run: &PluginRun| run.console("test.need").last().cloned().unwrap_or_default();
    // Auto-Buff off: read from its settings, every buff is due on a character with none on.
    assert_eq!(last(&run), "need\ttrue", "{:?}", run.console("test.need"));
    run.type_line("/vt opt set EnableBuffing true");
    run.advance(1.0);
    assert!(run
        .host()
        .automation()
        .expect("an engine")
        .engine
        .is_on(BotFeature::SelfBuff));
    assert_eq!(last(&run), "need\ttrue");
    // Its casts land: nothing is due any more.
    run.advance(60.0);
    assert_eq!(last(&run), "need\tfalse", "{:?}", engine_lines(&mut run));
}

#[test]
fn with_rynthsuite_off_the_bots_start_words_say_so_and_start_nothing() {
    use pyreal_plugin_api::BotFeature;
    let mut run = caster_run();
    run.advance(0.5);
    run.host().set_automations_allowed(false);
    run.type_line("/vt opt set EnableBuffing true");
    run.advance(0.5);
    run.type_line("/vt start");
    run.advance(0.5);
    let printed = run.printed();
    let said = printed
        .iter()
        .filter(|l| l.contains("RynthSuite is turned off in Options."))
        .count();
    assert_eq!(said, 2, "{printed:?}");
    assert!(!printed.iter().any(|l| l.contains("carries on")));
    assert!(!printed.iter().any(|l| l.contains("is switched on")));
    assert!(!run
        .host()
        .automation()
        .expect("an engine")
        .engine
        .is_on(BotFeature::SelfBuff));
    // A word that stops still answers as before.
    run.type_line("/ra stop");
    run.advance(0.5);
    assert!(run
        .printed()
        .iter()
        .any(|l| l.contains("Automation is stopped until /ra start.")));
    assert!(talk(&run).is_empty(), "{:?}", talk(&run));
}

/// A place in a dungeon's cell, `x` metres along its room.
fn in_dungeon(x: f32) -> pyreal_primitives::Position {
    use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};
    Position::new(
        CellId(0x01E3_0100),
        Frame::new(Vec3::new(x, -20.0, 0.0), Quat::IDENTITY),
    )
}

#[test]
fn a_metas_watchdog_counts_walking_in_a_dungeon_and_calls_its_state_when_still() {
    // RynthAi measures between the places in their cells, so walking indoors, where there are no
    // map coordinates, is moving. Still, the watchdog calls its state, and a return there comes
    // back.
    let main = r#"
local meta = require("dereth.meta")
local af = "STATE: {Walking} ~~ {\n\tIF:\tAlways\n\t\tDO:\tSetWatchdog 5 3 {Stuck}\n~~ }\n" ..
	"STATE: {Stuck} ~~ {\n\tIF:\tAlways\n\t\tDO:\tReturn\n~~ }\n"
local m = meta.load_met(af)
m:on_state(function(new) print("state", new) end)
on("session.login", function() m:start() end)
"#;
    let mut run = meta_run(main, Vec::new());
    run.place_player_at(in_dungeon(20.0));
    run.advance(1.0);
    for k in 1..=4_u8 {
        run.place_player_at(in_dungeon(20.0 + 10.0 * f32::from(k)));
        run.advance(2.0);
    }
    let out = run.console(ID);
    assert!(states(&run).is_empty(), "walking is moving: {out:?}");
    run.advance(4.0);
    let out = run.console(ID);
    assert_eq!(states(&run)[..2], ["Stuck", "Walking"], "{out:?}");
}

const TRAINER: u32 = 0x8000_0701;

/// The client's own runner playing `af` as the chosen meta, a trainer near the character, who
/// carries `held`.
fn chosen_meta_run(
    name: &str,
    af: &str,
    held: Vec<ScriptedObject>,
) -> (PluginRun, pyreal_dat::testing::ScratchDir) {
    chosen_meta_run_with(name, af, held, &[])
}

/// As [`chosen_meta_run`], with `files` in the settings folder first.
fn chosen_meta_run_with(
    name: &str,
    af: &str,
    held: Vec<ScriptedObject>,
    files: &[(&str, &str)],
) -> (PluginRun, pyreal_dat::testing::ScratchDir) {
    let dir = pyreal_dat::testing::ScratchDir::new(name).expect("a scratch folder");
    let auto = dir.path().join("automation");
    std::fs::create_dir_all(&auto).expect("the automation folder");
    for (f, text) in files {
        std::fs::write(auto.join(f), text).expect("a settings file");
    }
    let mut run = PluginRun::new();
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    run.host().set_automation_wall(Some(1_796_076_000_000));
    run.host().set_automation_steady(true);
    let trainer = ScriptedObject {
        id: TRAINER,
        name: "Trainer".into(),
        obj_type: item_type::CREATURE,
        place: Some((HERE.0 + 0.01, HERE.1)),
        ..ScriptedObject::default()
    };
    run.scripted_world("Alba", std::iter::once(trainer).chain(held).collect());
    run.place_player(HERE.0, HERE.1);
    run.set_vitals((400, 400), (400, 400), (400, 400));
    run.advance(0.5);
    let n = run.host().automation().expect("an engine");
    let folder = n.files().expect("files").metas_dir();
    std::fs::create_dir_all(&folder).expect("the metas folder");
    std::fs::write(folder.join("Walk.af"), af).expect("a meta");
    run.advance(1.1);
    run.type_line("/vt meta load Walk");
    run.type_line("/vt start");
    (run, dir)
}

/// A meta that walks a route once, each time its state is entered, and goes on when it is done.
fn walks_then_rests() -> String {
    let (ns, ew) = (HERE.0, HERE.1 + 0.05);
    format!(
        "STATE: {{Default}} ~~ {{\n\tIF:\tAlways\n\t\tDO:\tEmbedNav nav0 {{East}}\n\
         \tIF:\tNavEmpty\n\t\tDO:\tSetState {{Rest}}\n~~ }}\n\
         STATE: {{Rest}} ~~ {{\n\tIF:\tSecsInStateGE 3\n\t\tDO:\tSetState {{Default}}\n~~ }}\n\
         NAV: nav0 once ~~ {{\n\tpnt {ew} {ns} 0\n\tcht {ew} {ns} 0 {{/mt select Trainer}}\n~~ }}\n"
    )
}

/// The places in the log of the lines holding `text`.
fn at(lines: &[String], text: &str) -> Vec<usize> {
    (0..lines.len())
        .filter(|i| lines[*i].contains(text))
        .collect()
}

#[test]
fn a_metas_route_is_walked_to_its_end_before_nav_empty_holds() {
    let (mut run, mut dir) = chosen_meta_run("meta-nav-empty", &walks_then_rests(), Vec::new());
    run.advance(40.0);
    let lines = engine_lines(&mut run);
    let ends = at(&lines, "Hunting a route finished");
    let rests = at(&lines, "Went to state Rest because the route was done");
    // Each stay in the state walks the route from its start again.
    assert!(ends.len() >= 2 && rests.len() >= 2, "{lines:#?}");
    assert!(
        ends[0] < rests[0] && rests[0] < ends[1] && ends[1] < rests[1],
        "{lines:#?}"
    );
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_metas_route_speaks_the_words_its_lines_answer() {
    let (mut run, mut dir) = chosen_meta_run("meta-route-words", &walks_then_rests(), Vec::new());
    run.advance(20.0);
    assert_eq!(run.selected(), Some(TRAINER), "{:#?}", run.printed());
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_metas_get_option_reads_what_its_set_option_set() {
    let af = "STATE: {Default} ~~ {\n\tIF:\tAlways\n\t\tDO:\tDoAll\n\
              \t\t\tSetOpt {EnableCombat} {True}\n\t\t\tGetOpt {EnableCombat} {on}\n\
              \t\t\tSetOpt {EnableCombat} {False}\n\t\t\tGetOpt {EnableCombat} {off}\n\
              \t\t\tSetOpt {AttackDistance} {0.1}\n\t\t\tGetOpt {AttackDistance} {far}\n\
              \t\t\tChatExpr {`/vt echo got `+$on+` `+$off+` `+$far}\n~~ }\n";
    let (mut run, mut dir) = chosen_meta_run("meta-get-option", af, Vec::new());
    run.advance(3.0);
    let said = run.printed();
    assert!(
        said.iter().any(|l| l.ends_with("got True False 0.1")),
        "{said:#?}"
    );
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_meta_that_loads_itself_begins_again_with_its_variables() {
    let af = "STATE: {Default} ~~ {\n\tIF:\tAlways\n\t\tDO:\tDoAll\n\
              \t\t\tDoExpr {setvar[runs,$runs+1]}\n\t\t\tChatExpr {`/vt echo run `+$runs}\n\
              \t\t\tSetState {Again}\n~~ }\n\
              STATE: {Again} ~~ {\n\tIF:\tExpr $runs<3\n\t\tDO:\tChat {/vt meta load Walk}\n\
              \tIF:\tExpr $runs==3\n\t\tDO:\tChat {/vt echo done}\n~~ }\n";
    let (mut run, mut dir) = chosen_meta_run("meta-again", af, Vec::new());
    run.advance(10.0);
    let said = run.printed();
    for line in ["run 1", "run 2", "run 3", "done"] {
        let n = said.iter().filter(|l| l.ends_with(line)).count();
        assert_eq!(n, 1, "{line}: {said:#?}");
    }
    dir.cleanup().expect("cleaned up");
}

#[test]
fn an_empty_line_a_meta_says_is_nothing_said() {
    let af = "STATE: {Default} ~~ {\n\tIF:\tAlways\n\t\tDO:\tDoAll\n\
              \t\t\tChatExpr {$unset+``}\n\t\t\tDoExpr {chatbox[``]}\n\
              \t\t\tChat {/vt mexec chatbox[``]}\n\t\t\tChat {/vt mexec 1+}\n\
              \t\t\tChatExpr {``}\n\t\t\tChat {/vt echo done}\n~~ }\n";
    let (mut run, mut dir) = chosen_meta_run("meta-empty-line", af, Vec::new());
    run.advance(3.0);
    let lines = engine_lines(&mut run);
    assert!(
        run.printed().iter().any(|l| l.ends_with("done")),
        "{lines:#?}"
    );
    assert!(
        !lines
            .iter()
            .any(|l| l.contains("400 characters") || l.contains("traceback")),
        "{lines:#?}"
    );
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_route_a_meta_loads_by_name_keeps_its_place_over_a_stop_and_start() {
    let af = "STATE: {Default} ~~ {\n\tIF:\tAlways\n\t\tDO:\tChat {/vt nav load East}\n\
              \tIF:\tNavEmpty\n\t\tDO:\tChat {/vt echo done}\n~~ }\n";
    let (mut run, mut dir) = chosen_meta_run("meta-nav-load", af, Vec::new());
    let (ns, ew) = HERE;
    let points = [0.05, 0.0, 0.05].map(|e| format!("0\n{}\n{ns}\n0\n0\n", ew + e));
    let route = format!("uTank2 NAV 1.2\n4\n3\n{}", points.concat());
    let folder = run.host().automation().expect("an engine");
    let folder = folder.files().expect("files").routes_dir();
    std::fs::create_dir_all(&folder).expect("the routes folder");
    std::fs::write(folder.join("East.nav"), route).expect("a route");
    run.type_line("/vt meta load Walk");
    run.advance(60.0);
    let walks = |run: &mut PluginRun| at(&engine_lines(run), "Following East").len();
    let first = walks(&mut run);
    let lines = engine_lines(&mut run);
    assert_eq!(at(&lines, "the end of East").len(), 1, "{lines:#?}");
    run.type_line("/ra stop");
    run.advance(2.0);
    run.type_line("/ra start");
    run.advance(30.0);
    // Walked to its end before the stop, it isn't walked again.
    assert_eq!(walks(&mut run), first, "{:#?}", engine_lines(&mut run));
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_meta_that_pauses_goes_on_when_its_pause_ends() {
    let af = "STATE: {Default} ~~ {\n\tIF:\tAlways\n\t\tDO:\tChat {/ra pause 5}\n\
              \tIF:\tSecsInStateGE 3\n\t\tDO:\tChat {/vt echo after}\n~~ }\n";
    let (mut run, mut dir) = chosen_meta_run("meta-pause", af, Vec::new());
    run.advance(25.0);
    let lines = engine_lines(&mut run);
    assert_eq!(at(&lines, "The timed pause ended").len(), 1, "{lines:#?}");
    assert_eq!(at(&run.printed(), "after").len(), 1, "{:#?}", run.printed());
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_meta_with_no_rule_in_default_begins_in_its_first_rules_state() {
    let af = "STATE: {Zeal} ~~ {\n\tIF:\tAlways\n\t\tDO:\tChat {/vt echo zeal}\n~~ }\n\
              STATE: {Alpha} ~~ {\n\tIF:\tAlways\n\t\tDO:\tDoAll\n\
              \t\t\tChat {/vt echo alpha}\n\t\t\tSetState {Default}\n~~ }\n";
    let (mut run, mut dir) = chosen_meta_run("meta-first-state", af, Vec::new());
    run.advance(3.0);
    let said = run.printed();
    assert!(said.iter().any(|l| l.ends_with("zeal")), "{said:#?}");
    assert!(!said.iter().any(|l| l.ends_with("alpha")), "{said:#?}");
    dir.cleanup().expect("cleaned up");
}

fn carried(id: u32, name: &str, stack: u16) -> ScriptedObject {
    ScriptedObject {
        id,
        name: name.into(),
        obj_type: item_type::MISC,
        container: Some(SCRIPTED_PLAYER),
        stack: Some(stack),
        ..ScriptedObject::default()
    }
}

/// The gives a meta saying `lines` in one go sends, as (item, how many).
fn gives(name: &str, lines: &[&str], held: Vec<ScriptedObject>) -> Vec<(u32, u32)> {
    gives_with(name, lines, held, &[])
}

/// As [`gives`], with `files` in the settings folder first.
fn gives_with(
    name: &str,
    lines: &[&str],
    held: Vec<ScriptedObject>,
    files: &[(&str, &str)],
) -> Vec<(u32, u32)> {
    let mut af = "STATE: {Default} ~~ {\n\tIF:\tSecsInStateGE 1\n\t\tDO:\tDoAll\n".to_owned();
    for l in lines {
        af.push_str(&format!("\t\t\tChat {{{l}}}\n"));
    }
    af.push_str("~~ }\n");
    let (mut run, mut dir) = chosen_meta_run_with(name, &af, held, files);
    run.advance(20.0);
    let sent = run
        .requests()
        .iter()
        .filter_map(|r| match r {
            Request::GiveObjectRequest(g) if g.target.0 == TRAINER => Some((g.item.0, g.amount)),
            _ => None,
        })
        .collect();
    dir.cleanup().expect("cleaned up");
    sent
}

fn caps() -> Vec<ScriptedObject> {
    let mut worn = carried(1, "Leather Cap", 1);
    (worn.worn, worn.locations) = (true, Some(1));
    vec![
        worn,
        carried(2, "Leather Cap", 1),
        carried(3, "Leather Cap", 1),
        carried(4, "Leather Cap", 1),
        carried(5, "Arrow", 100),
        carried(6, "Arrow", 40),
    ]
}

#[test]
fn a_name_holding_on_is_used_and_selected_whole() {
    const TREATISE: u32 = 0x8000_0711;
    let af = "STATE: {Default} ~~ {\n\tIF:\tAlways\n\t\tDO:\tDoAll\n\
              \t\t\tChat {/mt select Treatise on Locks}\n\
              \t\t\tChat {/mt use Treatise on Locks}\n~~ }\n";
    let held = vec![carried(TREATISE, "Treatise on Locks", 1)];
    let (mut run, mut dir) = chosen_meta_run("words-on", af, held);
    run.advance(3.0);
    assert_eq!(run.selected(), Some(TREATISE), "{:#?}", run.printed());
    let used = |r: &Request| matches!(r, Request::UseEvent(m) if m.object.0 == TREATISE);
    assert!(run.requests().iter().any(used), "{:?}", run.requests());
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_counted_give_takes_from_as_many_items_as_it_needs() {
    // Each line after the first starts from what the one before left.
    let sent = gives(
        "give-count",
        &[
            "/mt give Leather Cap to Trainer",
            "/ub give 2 Leather Cap to Train",
        ],
        caps(),
    );
    assert_eq!(sent, [(2, 1), (3, 1), (4, 1)]);
    let sent = gives("give-more", &["/ub give 9999 Arrow to Trainer"], caps());
    assert_eq!(sent, [(5, 100), (6, 40)]);
    let sent = gives("give-some", &["/ub give 120 Arrow to Trainer"], caps());
    assert_eq!(sent, [(5, 100), (6, 20)]);
}

#[test]
fn a_give_of_every_match_leaves_what_is_worn() {
    let sent = gives("give-all", &["/ub givep cap to Trainer"], caps());
    assert_eq!(sent, [(2, 1), (3, 1), (4, 1)]);
    let sent = gives("give-one", &["/mt give Leather Cap to Trainer"], caps());
    assert_eq!(sent, [(2, 1)]);
}

#[test]
fn a_metas_give_of_every_match_leaves_what_the_loot_profile_keeps() {
    // Keep: worth 5000, or of workmanship 8, which only an appraisal tells.
    let profile = "UTL\r\n1\r\n2\r\nValuable\r\n\r\n0;1;3\r\n10\r\n5000\r\n19\r\n\
                   Good work\r\n\r\n0;1;3\r\n8\r\n8\r\n105\r\n";
    let files = [
        ("auto-loot.toml", "profile = \"Loot.utl\"\n"),
        ("Loot.utl", profile),
    ];
    let held = || {
        let mut caps = caps();
        caps[1].ints = vec![(105, 9)];
        caps[2].ints = vec![(105, 5)];
        caps[3].value = 9000;
        caps
    };
    let all = ["/ub givep cap to Trainer"];
    let sent = gives_with("give-loot", &all, held(), &files);
    assert_eq!(sent, [(3, 1)]);
    // One counted, and one of the first match, go by the name alone.
    let counted = ["/ub givep 3 cap to Trainer"];
    let sent = gives_with("give-loot-count", &counted, held(), &files);
    assert_eq!(sent, [(2, 1), (3, 1), (4, 1)]);
    let first = ["/mt give Leather Cap to Trainer"];
    let sent = gives_with("give-loot-first", &first, held(), &files);
    assert_eq!(sent, [(2, 1)]);
}

#[test]
fn a_meta_finds_by_a_pattern_and_reads_a_property_only_an_appraisal_tells() {
    let af = "STATE: {Default} ~~ {\n\tIF:\tSecsInStateGE 1\n\t\tDO:\tDoAll\n\
              \t\t\tDoExpr {setvar[t,wobjectfindnearestbynameandobjectclass[\
              37,`^TRAI`]]}\n\
              \t\t\tChatExpr {`/vt echo found `+wobjectgetname[$t]}\n\
              \t\t\tSetState {Read}\n~~ }\n\
              STATE: {Read} ~~ {\n\tIF:\tExpr {wobjectgetintprop[\
              wobjectfindininventorybyname[`Leather Cap`],105]==9}\n\
              \t\tDO:\tDoAll\n\t\t\tChat {/vt echo read}\n\t\t\tSetState {Done}\n~~ }\n\
              STATE: {Done} ~~ {\n\tIF:\tNever\n\t\tDO:\tNone\n~~ }\n";
    let mut cap = carried(2, "Leather Cap", 1);
    cap.ints = vec![(105, 9)];
    let (mut run, mut dir) = chosen_meta_run("meta-reads", af, vec![cap]);
    run.advance(10.0);
    let said = run.printed();
    for text in ["found Trainer", "read"] {
        assert!(said.iter().any(|l| l.ends_with(text)), "{text}: {said:#?}");
    }
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_metas_equip_any_wand_is_true_only_once_one_is_held() {
    let af = "STATE: {Default} ~~ {\n\tIF:\tExpr {actiontryequipanywand[]==0}\n\
              \t\tDO:\tChat {/vt echo not yet}\n\
              \tIF:\tExpr {actiontryequipanywand[]}\n\t\tDO:\tDoAll\n\
              \t\t\tChat {/vt echo held}\n\t\t\tSetState {Done}\n~~ }\n\
              STATE: {Done} ~~ {\n\tIF:\tNever\n\t\tDO:\tNone\n~~ }\n";
    let mut wand = carried(0x5000_0101, "Bone Wand", 1);
    (wand.obj_type, wand.locations) = (item_type::CASTER, Some(0x0100_0000));
    let (mut run, mut dir) = chosen_meta_run("meta-wand", af, vec![wand]);
    run.advance(10.0);
    let said = run.printed();
    let (not_yet, held) = (at(&said, "not yet"), at(&said, "held"));
    assert!(!not_yet.is_empty() && not_yet < held, "{said:#?}");
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_metas_first_quest_question_asks_for_a_list_never_read() {
    let af = "STATE: {Default} ~~ {\n\tIF:\tExpr {testquestflag[arantah]}\n\
              \t\tDO:\tNone\n~~ }\n";
    let (mut run, mut dir) = chosen_meta_run("meta-quests", af, Vec::new());
    run.advance(6.0);
    let asks = talk(&run).iter().filter(|l| *l == "@myquests").count();
    assert_eq!(asks, 1, "{:#?}", talk(&run));
    dir.cleanup().expect("cleaned up");
}
