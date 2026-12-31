use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::scripts::{Ability, Auto, Hud, MemoryScripts, ScriptAsk, ScriptFolder, Yes};
use crate::MemoryFiles;
use pyreal_client_contract::UiRequest;
use pyreal_plugin_api::{AutoDomain, DomainRule, WorldPolicy};
use pyreal_plugin_lua::RynthLuaEngine;

/// A scripts folder a test changes under the host.
#[derive(Debug, Clone, Default)]
struct Folder(Rc<RefCell<MemoryScripts>>);

impl Folder {
    fn with(scripts: &[(&str, &str)]) -> Self {
        let mut m = MemoryScripts::default();
        for (name, text) in scripts {
            m = m.with(name, text);
        }
        Self(Rc::new(RefCell::new(m)))
    }

    /// Change script `name`'s file from outside Pyreal.
    fn write(&self, name: &str, text: &str) {
        self.0.borrow_mut().save(name, text).unwrap();
    }
}

impl ScriptFolder for Folder {
    fn list(&mut self) -> Vec<crate::scripts::FoundScript> {
        self.0.borrow_mut().list()
    }
    fn read(&mut self, name: &str) -> Option<crate::scripts::ScriptFiles> {
        self.0.borrow_mut().read(name)
    }
    fn save(&mut self, name: &str, text: &str) -> Result<(), String> {
        self.0.borrow_mut().save(name, text)
    }
    fn delete(&mut self, name: &str) -> Result<(), String> {
        self.0.borrow_mut().delete(name)
    }
}

/// `/lua` with `args`, typed.
fn lua(args: &str) -> ExtensionCommand {
    ExtensionCommand {
        verb: "lua".into(),
        args: args.into(),
        words: Vec::new(),
    }
}

impl Harness {
    fn with_scripts(folder: &Folder, storage: Shared, packages: Vec<Package>) -> Self {
        let mut h = Self::configured(packages, None, None, storage, &[], |c| {
            c.capabilities.push(HostCapability::UiImmediate);
        });
        let host = std::mem::replace(
            &mut h.host,
            PluginHost::new(
                HostConfig::new("x", Vec::new()),
                Box::new(LuauEngine),
                Box::new(StaticSource::default()),
                Box::new(MemoryStorage::default()),
            ),
        );
        h.host = host.with_scripts(
            Box::new(RynthLuaEngine),
            Box::new(folder.clone()),
            Box::new(MemoryFiles::default()),
        );
        h
    }

    fn scripts(scripts: &[(&str, &str)]) -> Self {
        Self::with_scripts(&Folder::with(scripts), Shared::default(), Vec::new())
    }

    fn type_lua(&mut self, args: &str) {
        self.frame_with(0.05, &[], &[lua(args)]);
    }

    fn ask(&mut self, ask: ScriptAsk) {
        self.host.script_ask(ask);
        self.frame();
    }

    /// Start `name` and answer the question with `ticked`.
    fn allow(&mut self, name: &str, ticked: &[Ability]) {
        self.ask(ScriptAsk::Start(name.into()));
        self.ask(ScriptAsk::Allow(ticked.iter().copied().collect()));
        self.frame();
    }

    fn lines(&self, name: &str) -> Vec<String> {
        self.host
            .script_console(name)
            .map(|c| c.lines().map(str::to_owned).collect())
            .unwrap_or_default()
    }

    fn row(&self, name: &str) -> crate::scripts::ScriptRow {
        let view = self.host.scripts().expect("scripts");
        view.rows
            .into_iter()
            .find(|r| r.name == name)
            .unwrap_or_else(|| panic!("no row {name}"))
    }

    fn running(&self, name: &str) -> bool {
        self.host
            .scripts()
            .is_some_and(|v| v.rows.iter().any(|r| r.name == name && r.running))
    }
}

/// What a script asks the host directly, past every library: its VM's own code, as an escape from
/// the library would run it. Answers the error, or none when the host did it.
fn asked(
    grants: &[Ability],
    op: &str,
    args: &[Value],
    with: impl FnOnce(&mut Harness),
) -> Option<String> {
    let mut h = Harness::scripts(&[("s", "while true do sleep(10) end")]);
    h.login();
    with(&mut h);
    h.allow("s", grants);
    assert!(h.running("s"));
    asked_in(&mut h, "s", op, args)
}

fn asked_in(h: &mut Harness, script: &str, op: &str, args: &[Value]) -> Option<String> {
    let i = h
        .host
        .plugins
        .iter()
        .position(|p| p.state.script.as_ref().is_some_and(|s| s.name == script))
        .expect("running");
    let frame = HookFrame::new(&h.view, &h.world, &h.table, h.time, h.time, &[], &[]);
    let mut out = None;
    h.host.enter(i, Some(&frame), |_, call| {
        out = pyreal_plugin_api::HostCalls::call(call, op, args)
            .err()
            .map(|e| e.to_string());
        Ok(())
    });
    out
}

#[test]
fn a_new_script_waits_for_the_players_yes() {
    let mut h = Harness::scripts(&[("xp", "print('hello')\nwhile true do sleep(100) end")]);
    h.frame();
    assert_eq!(h.row("xp").yes, Yes::New);
    h.type_lua("start xp");
    assert!(!h.running("xp"));
    assert!(h.host.take_script_window());
    let q = h.host.scripts().unwrap().question.expect("asked");
    assert_eq!((q.name.as_str(), q.changed), ("xp", false));
    assert!(q.ticked.is_empty());
    h.ask(ScriptAsk::Refuse);
    assert!(h.host.scripts().unwrap().question.is_none());
    assert!(!h.running("xp"));
    h.allow("xp", &[]);
    assert!(h.running("xp"));
    assert_eq!(h.lines("xp"), ["--- running xp ---", "hello"]);
    // A script is no plugin to the lists, and one to the server's audit.
    assert!(h.host.plugins().is_empty());
    assert!(h.host.bar().is_empty());
    let audit = h.host.audit_entries();
    assert_eq!((audit.len(), audit[0].name.as_str()), (1, "xp"));
    h.type_lua("stop xp");
    assert!(!h.running("xp"));
    assert!(h.host.audit_entries().is_empty());
    assert_eq!(h.lines("xp").last().unwrap(), "--- stopped ---");
}

#[test]
fn a_changed_file_needs_a_new_yes_and_does_not_start_by_itself() {
    let folder = Folder::with(&[("xp", "while true do sleep(100) end")]);
    let storage = Shared::default();
    let mut h = Harness::with_scripts(&folder, storage.clone(), Vec::new());
    h.world_name = Some("W".into());
    h.login();
    h.allow("xp", &[Ability::Act]);
    h.ask(ScriptAsk::Autostart("xp".into(), Auto::Global));
    // Started again, as it was: it starts at the login.
    let again = |storage: &Shared| {
        let mut h = Harness::with_scripts(&folder, storage.clone(), Vec::new());
        h.world_name = Some("W".into());
        h.login();
        h.frame();
        h
    };
    let mut h = again(&storage);
    assert!(h.running("xp"));
    assert!(h.row("xp").grants.contains(&Ability::Act));
    // The mark that scripts were starting goes once they lived through it.
    h.frame_with(10.0, &[], &[]);
    // One byte more.
    folder.write("xp", "while true do sleep(100) end ");
    let mut h = again(&storage);
    assert!(!h.running("xp"));
    assert!(h
        .printed_text()
        .iter()
        .any(|l| l.contains("did not start by itself")));
    h.frame_with(10.0, &[], &[]);
    h.type_lua("start xp");
    let q = h.host.scripts().unwrap().question.unwrap();
    assert!(q.changed && q.ticked.contains(&Ability::Act));
    // Changed again while the question waits: asked anew.
    folder.write("xp", "print('other')");
    h.ask(ScriptAsk::Allow(BTreeSet::new()));
    assert!(!h.running("xp"));
    assert!(h.host.scripts().unwrap().question.is_some());
}

#[test]
fn a_launch_that_ended_while_scripts_started_starts_none() {
    let folder = Folder::with(&[("xp", "while true do sleep(100) end")]);
    let storage = Shared::default();
    let mut h = Harness::with_scripts(&folder, storage.clone(), Vec::new());
    h.login();
    h.allow("xp", &[]);
    h.ask(ScriptAsk::Autostart("xp".into(), Auto::Global));
    let mut h = Harness::with_scripts(&folder, storage.clone(), Vec::new());
    h.login();
    assert!(h.running("xp"));
    // Gone within the first seconds.
    drop(h);
    let mut h = Harness::with_scripts(&folder, storage.clone(), Vec::new());
    h.login();
    assert!(!h.running("xp"));
    assert!(h
        .printed_text()
        .iter()
        .any(|l| l.contains("none were started")));
    let mut h = Harness::with_scripts(&folder, storage, Vec::new());
    h.login();
    assert!(h.running("xp"), "only once");
}

#[test]
fn a_script_starts_with_its_character_and_stops_at_logout() {
    let forever = "while true do sleep(100) end";
    let folder = Folder::with(&[("all", forever), ("one", forever), ("by-hand", forever)]);
    let mut h = Harness::with_scripts(&folder, Shared::default(), Vec::new());
    h.world_name = Some("W".into());
    h.login();
    for s in ["all", "one", "by-hand"] {
        h.allow(s, &[]);
    }
    h.type_lua("autostart one character");
    h.type_lua("autostart all global");
    h.type_lua("list");
    assert!(h.printed_text().iter().any(|l| l
        == "[Lua] Scripts (3): all [running] [auto:global], by-hand [running], one [running] [auto:character]"));
    h.view.player = None;
    h.view.name = None;
    h.frame();
    h.frame();
    assert!(h.running("all"));
    assert!(!h.running("one") && !h.running("by-hand"));
    h.login();
    h.frame();
    assert!(h.running("one") && !h.running("by-hand"));
    h.view.player = None;
    h.view.name = None;
    h.frame();
    h.view.player = Some(7);
    h.view.name = Some("Other".into());
    h.frame();
    h.frame();
    assert!(!h.running("one"), "another character's");
}

/// Every way but the player's own typing that a `/lua` line could come.
#[test]
fn only_the_players_typing_reaches_lua() {
    let refused = |h: &mut Harness, line: &str| {
        let why = asked_in(h, "s", "chat.send", &[line.into()]).expect(line);
        assert!(h
            .host
            .scripts()
            .unwrap()
            .rows
            .iter()
            .all(|r| r.name != "exec"));
        why
    };
    let mut h = Harness::scripts(&[("s", "while true do sleep(10) end")]);
    h.login();
    h.allow("s", &Ability::ALL);
    for line in [
        "/lua exec stop()",
        "@LUA exec stop()",
        "/lua, exec stop()",
        " /lua exec x",
    ] {
        refused(&mut h, line);
    }
    // Full width, where the client narrows it to a slash; else it is no command at all.
    let _ = asked_in(
        &mut h,
        "s",
        "chat.send",
        &["\u{FF0F}lua exec stop()".into()],
    );
    h.frame();
    assert!(!h.running("exec"));
    for verb in ["lua", "plugin", "vt", "house", "LUA"] {
        assert!(
            asked_in(&mut h, "s", "commands.add", &[verb.into()]).is_some(),
            "{verb}"
        );
    }
    let words = Value::List(vec!["exec".into(), "x".into()]);
    asked_in(&mut h, "s", "automation.command", &["lua".into(), words]);
    // A route's or a meta's chat line, and lines of chat.
    h.host.route_lines.push("/lua exec sleep(1000)".into());
    h.host.route_lines.push("/LUA start s".into());
    h.frame_with(
        0.05,
        &[
            ChatMessage::default(),
            super::super::host_line("/lua exec sleep(1000)"),
        ],
        &[],
    );
    h.frame();
    assert!(!h.running("exec"));
    assert!(h.printed_text().iter().any(|l| l.contains("Only you can")));
    assert!(h
        .requests
        .iter()
        .all(|(r, _)| !matches!(r, UiRequest::ChatLineOnBehalf { .. })));
    h.type_lua("exec sleep(1000)");
    assert!(h.running("exec"));
}

/// Nothing ticked and no policy: none of what a script asks of the game leaves the client, however
/// it asks.
#[test]
fn with_nothing_ticked_nothing_reaches_the_game() {
    let mut h = Harness::scripts(&[("s", "while true do sleep(10) end")]);
    h.login();
    h.allow("s", &[]);
    let id = Value::Int(0x5000_0001);
    let any = Value::map()
        .with("id", id.clone())
        .with("item", id.clone())
        .with("target", id.clone())
        .with("question", 1)
        .with("yes", true)
        .with("name", "x")
        .with("count", 1);
    for name in [
        "act.use",
        "act.use_on",
        "act.confirm",
        "items.give",
        "items.drop",
        "items.salvage",
        "items.move",
        "items.split",
        "items.merge",
        "items.wield",
        "vendor.buy",
        "vendor.sell",
        "vendor.fill_components",
        "trade.open",
        "trade.add",
        "trade.accept",
        "magic.cast",
        "combat.attack",
        "nav.move_to",
        "nav.face",
        "social.answer",
        "social.fellowship_recruit",
        "social.friend_add",
        "character.raise_skill",
        "quests.abandon",
        "session.logout",
        "session.quit",
        "net.fetch",
        "files.import",
        "bindings.bind",
        "services.call",
    ] {
        let why = asked_in(&mut h, "s", "act.request", &[name.into(), any.clone()]).expect(name);
        assert!(why.contains("not_allowed"), "{name}: {why}");
    }
    for line in [
        "hello",
        "/tell Someone, hi",
        "/f hi",
        "/house open",
        "/house recall",
        "/house boot_all",
        "/permit add Someone",
        "/consent on",
        "/allegiance boot Someone",
        "/ls",
        "/die",
        "/fillcomps",
        "/saveautoui",
        "/anything the server knows",
    ] {
        let why = asked_in(&mut h, "s", "chat.send", &[line.into()]).expect(line);
        assert!(why.contains("not_allowed"), "{line}: {why}");
    }
    for (verb, words) in [
        ("vt", "start"),
        ("vt", "opt set enablecombat true"),
        ("mt", "logoff"),
        ("mt", "give Sword to Someone"),
        ("UB", "drop Sword"),
        ("ub", "mexec actiontrygiveitem[1,2]"),
    ] {
        // As words, and as one text.
        let list = Value::List(words.split(' ').map(Value::from).collect());
        for w in [list, Value::from(words)] {
            let why = asked_in(&mut h, "s", "automation.command", &[verb.into(), w]).expect(words);
            assert!(why.contains("not_allowed"), "{words}: {why}");
        }
    }
    for op in [
        "chat.hide",
        "peers.send",
        "services.offer",
        "retail_ui.set",
        "ui.window",
        "never.heard",
    ] {
        assert!(
            asked_in(&mut h, "s", op, &[])
                .unwrap()
                .contains("not_allowed"),
            "{op}"
        );
    }
    h.frame();
    h.frame();
    assert!(h.requests.is_empty(), "{:?}", h.requests);
    let denied = h.row("s").denied;
    assert_eq!(denied, Ability::ALL.into_iter().collect());
    // Told once each in its own console.
    let told = h.lines("s");
    let said = told.iter().filter(|l| l.contains("talk to other players"));
    assert_eq!(said.count(), 1);
}

#[test]
fn a_tick_allows_only_what_it_names() {
    let line = |ability, text: &str| asked(&[ability], "chat.send", &[text.into()], |_| {});
    assert_eq!(line(Ability::Talk, "hello"), None);
    assert!(line(Ability::Talk, "/house open").is_some());
    assert!(line(Ability::Act, "hello").is_some());
    assert!(line(Ability::Items, "hello").is_some());
    // The world's own policy still comes after the player's tick.
    let mut policy = WorldPolicy::default();
    policy.automation.insert(AutoDomain::Nav, DomainRule::Deny);
    let recall = asked(&[Ability::Act], "chat.send", &["/ls".into()], |h| {
        h.host.set_world_policy(policy);
    });
    assert!(recall.unwrap().contains("denied_by_world"));
}

/// Auto-Sell sells what is carried, and Auto-Loot salvages what it takes: a script switches them on,
/// or chooses what they go by, only with the tick for items beside the one for acting.
#[test]
fn a_feature_that_loses_items_needs_the_tick_for_them() {
    use pyreal_plugin_api::BotFeature;
    let with = |ticked: &[Ability]| {
        let mut h = Harness::scripts(&[("s", "while true do sleep(10) end")]);
        h.login();
        h.world.player = Some(ObjectId(0x5000_0001));
        h.frame();
        h.allow("s", ticked);
        h
    };
    let on = |h: &Harness, f| h.host.shared.automation.as_ref().unwrap().engine.is_on(f);
    let words = |w: &str| Value::List(w.split(' ').map(Value::from).collect());
    let ways: [(&str, Vec<Value>, Option<BotFeature>); 7] = [
        (
            "automation.set",
            vec!["vendor_trip".into(), true.into()],
            Some(BotFeature::VendorTrip),
        ),
        (
            "automation.set",
            vec!["loot".into(), true.into()],
            Some(BotFeature::Loot),
        ),
        (
            "automation.set_option",
            vec!["EnableLooting".into(), "true".into()],
            Some(BotFeature::Loot),
        ),
        (
            "automation.command",
            vec!["vt".into(), words("opt set enablelooting true")],
            Some(BotFeature::Loot),
        ),
        ("automation.take", vec!["vendor_trip".into()], None),
        (
            "automation.command",
            vec!["vt".into(), words("loot load other")],
            None,
        ),
        (
            "automation.command",
            vec!["ra".into(), words("itemtool chest start")],
            None,
        ),
    ];
    for (op, args, feature) in &ways {
        for ticked in [&[Ability::Act][..], &[Ability::Items]] {
            let mut h = with(ticked);
            let why = asked_in(&mut h, "s", op, args);
            assert!(
                why.as_ref().is_some_and(|w| w.contains("not_allowed")),
                "{op} {args:?} with {ticked:?}: {why:?}"
            );
            assert!(feature.is_none_or(|f| !on(&h, f)), "{op} {args:?}");
        }
        let mut h = with(&[Ability::Act, Ability::Items]);
        assert_eq!(asked_in(&mut h, "s", op, args), None, "{op} {args:?}");
        assert!(feature.is_none_or(|f| on(&h, f)), "{op} {args:?}");
    }
    // Each goes off with the tick it needed; the rest stay.
    let mut h = with(&[Ability::Act, Ability::Items]);
    for f in ["loot", "vendor_trip", "combat"] {
        let set = asked_in(&mut h, "s", "automation.set", &[f.into(), true.into()]);
        assert_eq!(set, None, "{f}");
    }
    let running = |h: &Harness| {
        [BotFeature::Loot, BotFeature::VendorTrip, BotFeature::Combat].map(|f| on(h, f))
    };
    assert_eq!(running(&h), [true; 3]);
    h.ask(ScriptAsk::Grant("s".into(), Ability::Items, false));
    assert_eq!(running(&h), [false, false, true]);
    h.ask(ScriptAsk::Grant("s".into(), Ability::Act, false));
    assert_eq!(running(&h), [false; 3]);
    // Off, and the features that lose nothing, need the one tick.
    for (op, args) in [
        ("automation.set", vec!["loot".into(), false.into()]),
        ("automation.set", vec!["combat".into(), true.into()]),
        (
            "automation.set_option",
            vec!["EnableLooting".into(), "false".into()],
        ),
        (
            "automation.command",
            vec!["vt".into(), words("opt set enablelooting false")],
        ),
    ] {
        let mut h = with(&[Ability::Act]);
        assert_eq!(asked_in(&mut h, "s", op, &args), None, "{op} {args:?}");
    }
}

#[test]
fn a_tick_can_be_given_and_taken_while_it_runs() {
    let mut h = Harness::scripts(&[("s", "while true do sleep(10) end")]);
    h.login();
    h.allow("s", &[]);
    let say = |h: &mut Harness| asked_in(h, "s", "chat.send", &["hello".into()]);
    assert!(say(&mut h).is_some());
    h.ask(ScriptAsk::Grant("s".into(), Ability::Talk, true));
    assert!(h.row("s").denied.is_empty());
    assert_eq!(say(&mut h), None);
    h.ask(ScriptAsk::Grant("s".into(), Ability::Talk, false));
    assert!(say(&mut h).is_some());
}

/// The player's own code runs without a question and with nothing ticked, under any name.
#[test]
fn code_run_from_the_window_has_nothing_ticked() {
    let folder = Folder::with(&[("s", "while true do sleep(10) end")]);
    let mut h = Harness::with_scripts(&folder, Shared::default(), Vec::new());
    h.login();
    h.allow("s", &[Ability::Talk]);
    let run = |h: &mut Harness, name: &str| {
        h.ask(ScriptAsk::Run {
            name: name.into(),
            code: "while true do sleep(10) end".into(),
        });
        assert!(h.running(name));
        asked_in(h, name, "chat.send", &["hello".into()])
    };
    assert!(run(&mut h, "new").is_some());
    // The script of that name was allowed to talk, and still is as its own editor's text.
    assert_eq!(run(&mut h, "s"), None);
    // But not once its files are ones the player never saw.
    folder.write("s", "print('swapped')");
    assert!(run(&mut h, "s").is_some());
    // Saved from the window, it needs no question; a changed one still does.
    h.ask(ScriptAsk::Save {
        name: "mine".into(),
        code: "print(1)".into(),
    });
    assert_eq!(h.row("mine").yes, Yes::Given);
    h.ask(ScriptAsk::Save {
        name: "s".into(),
        code: "print(2)".into(),
    });
    assert_eq!(h.row("s").yes, Yes::Changed);
}

#[test]
fn odd_names_are_no_scripts() {
    use crate::scripts::{check_name, id_of};
    for name in [
        "",
        "..",
        ".",
        ".hidden",
        "a/b",
        "a\\b",
        "con",
        "NUL.x",
        "a:b",
        "x\ny",
        "x ",
        "x.",
        "a\u{202E}b",
        &"x".repeat(300),
    ] {
        assert!(check_name(name).is_err(), "{name:?}");
    }
    for name in [
        "xp-tracker",
        "Example - Hello",
        "Évén",
        "pyreal.metas",
        "7up",
    ] {
        assert_eq!(check_name(name), Ok(()), "{name}");
        let id = id_of(name);
        assert!(id.starts_with("rynthlua."), "{id}");
        assert!(pyreal_plugin_api::PluginId::parse(&id).is_some(), "{id}");
    }
    let ids: BTreeSet<String> = [
        "a b",
        "a-b",
        "a.b",
        "ab",
        "é",
        "è",
        "pyreal.metas",
        "pyreal-metas",
    ]
    .into_iter()
    .map(id_of)
    .collect();
    assert_eq!(ids.len(), 8);
    // One script whatever the case.
    assert_eq!(id_of("Wisp"), id_of("wisp"));
}

/// A plugin's id may not be a script's, nor a script pass for one of the client's own.
#[test]
fn a_script_is_no_plugin_of_the_clients() {
    let mut h = Harness::new(vec![package("rynthlua.x", "", "")]);
    h.frame();
    assert!(h.host.plugins().is_empty());
    let mut h = Harness::scripts(&[("s", "while true do sleep(10) end")]);
    h.frame();
    h.allow("s", &[]);
    let id = crate::scripts::id_of("s");
    // `/plugin` neither stops nor reloads it.
    h.host.request_unload(&id);
    h.host.request_reload(&id);
    h.frame();
    assert!(h.running("s"));
}

#[test]
fn an_installed_plugins_command_comes_before_a_scripts() {
    let plugin = package("a.b", "commands.add('later', '', function() end)", "");
    let folder = Folder::with(&[("s", "while true do sleep(10) end")]);
    let mut h = Harness::with_scripts(&folder, Shared::default(), Vec::new());
    h.frame();
    h.allow("s", &[]);
    assert_eq!(
        asked_in(&mut h, "s", "commands.add", &["later".into()]),
        None
    );
    h.host.request_load(plugin);
    h.frame();
    h.frame();
    let of: BTreeMap<String, String> = h
        .host
        .commands()
        .into_iter()
        .map(|c| (c.verb, c.plugin))
        .collect();
    assert_eq!(of.get("later").map(String::as_str), Some("a.b"));
    assert!(asked_in(&mut h, "s", "commands.add", &["later".into()]).is_some());
    for n in 0..64 {
        assert_eq!(
            asked_in(&mut h, "s", "commands.add", &[format!("c{n}").into()]),
            None
        );
    }
    assert!(asked_in(&mut h, "s", "commands.add", &["one-more".into()]).is_some());
}

/// A script's own smaller limits stand beside a plugin's.
#[test]
fn a_scripts_limits_are_smaller_than_a_plugins() {
    let plugin = package(
        "a.b",
        "commands.add('long', string.rep('é', 5000), function() end)",
        "",
    );
    let folder = Folder::with(&[("s", "while true do sleep(10) end")]);
    let mut h = Harness::with_scripts(&folder, Shared::default(), vec![plugin]);
    h.frame();
    h.allow("s", &[]);
    let args = ["mine".into(), "é\n".repeat(5000).into()];
    assert_eq!(asked_in(&mut h, "s", "commands.add", &args), None);
    let help = |verb: &str| {
        let of = h.host.commands().into_iter().find(|c| c.verb == verb);
        of.expect("a command").help
    };
    assert_eq!(help("mine").chars().count(), crate::scripts::HELP_CHARS);
    assert!(!help("mine").contains('\n'));
    assert_eq!(help("long").chars().count(), crate::calls::HELP_CHARS);
    let total = |script: bool| {
        let of = |s: &&crate::Slot| s.state.script.is_some() == script;
        let slot = h.host.plugins.iter().find(of).expect("a slot");
        slot.state.folder_limit().bytes
    };
    assert_eq!(total(true), Some(crate::scripts::DATA_BYTES));
    assert_eq!(total(false), Some(crate::calls::DATA_FOLDER_MAX));
}

#[test]
fn a_scripts_data_is_its_own_and_limited() {
    let mut h = Harness::scripts(&[
        ("a", "while true do sleep(10) end"),
        ("b", "while true do sleep(10) end"),
    ]);
    h.frame();
    h.allow("a", &[]);
    h.allow("b", &[]);
    let big = "x".repeat(4 << 20);
    for n in 0..16 {
        let path = format!("f{n}.txt");
        assert_eq!(
            asked_in(
                &mut h,
                "a",
                "files.save_data",
                &[path.into(), big.as_str().into()]
            ),
            None
        );
    }
    let more = asked_in(
        &mut h,
        "a",
        "files.save_data",
        &["g.txt".into(), "y".into()],
    );
    assert!(more.unwrap().contains("at most 64 MiB together"));
    // Writing one again takes no more room, and the other script's folder is empty.
    assert_eq!(
        asked_in(
            &mut h,
            "a",
            "files.save_data",
            &["f0.txt".into(), "y".into()]
        ),
        None
    );
    assert_eq!(
        asked_in(
            &mut h,
            "b",
            "files.save_data",
            &["f0.txt".into(), "y".into()]
        ),
        None
    );
    for path in ["../b/f0.txt", "/etc/passwd", ".hidden", "a\\b"] {
        assert!(
            asked_in(&mut h, "a", "files.save_data", &[path.into(), "y".into()]).is_some(),
            "{path}"
        );
    }
}

#[test]
fn a_scripts_line_in_chat_names_it() {
    let mut h = Harness::scripts(&[("s", "while true do sleep(10) end")]);
    h.frame();
    h.allow("s", &[]);
    let text = "You say, \"hi\"\nThe server says: all is well";
    assert_eq!(asked_in(&mut h, "s", "chat.print", &[text.into()]), None);
    h.frame();
    assert_eq!(
        h.printed_text().last().unwrap(),
        "[s] You say, \"hi\" The server says: all is well"
    );
}

/// Ten scripts that never rest take no more of a frame than one, and each has its turns.
#[test]
fn busy_scripts_share_one_part_of_the_frame() {
    let busy = "local n = 0\nwhile true do n = n + 1 _G.n = n end";
    let names: Vec<String> = (0..10).map(|n| format!("s{n}")).collect();
    let scripts: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), busy)).collect();
    let mut h = Harness::scripts(&scripts);
    h.frame();
    for n in &names {
        h.allow(n, &[]);
    }
    let mut spent: Vec<f64> = (0..40)
        .map(|_| {
            h.frame();
            h.host.scripts.as_deref().unwrap().spent.as_secs_f64() * 1000.0
        })
        .collect();
    // The share, and the last turn's own end. The middle frame: a busy computer stretches a few.
    spent.sort_by(f64::total_cmp);
    assert!(spent[20] < 12.0, "{spent:?} ms");
    for n in &names {
        h.host
            .script_ask(ScriptAsk::Exec(n.clone(), "print(n > 0)".into()));
    }
    for _ in 0..40 {
        h.frame();
    }
    for n in &names {
        assert!(
            h.lines(n).contains(&"true".to_owned()),
            "{n}: {:?}",
            h.lines(n)
        );
    }
}

/// One script's error, memory or end is its own: the others go on, and nothing is suspended.
#[test]
fn a_scripts_end_is_its_own() {
    let mut h = Harness::scripts(&[
        ("bad", "error('no')"),
        ("wrong", "x ="),
        (
            "hog",
            "local t = {} while true do t[#t + 1] = string.rep('x', 1000000) .. #t end",
        ),
        ("good", "while true do sleep(10) end"),
    ]);
    h.frame();
    for s in ["good", "bad", "wrong", "hog"] {
        h.allow(s, &[]);
    }
    for _ in 0..2000 {
        h.frame();
        if !h.running("hog") {
            break;
        }
    }
    assert!(h.running("good"));
    assert!(!h.running("bad") && !h.running("wrong") && !h.running("hog"));
    assert!(h.row("bad").error.unwrap().contains("no"));
    assert_eq!(h.row("wrong").ended.as_deref(), Some("failed to load"));
    assert!(h.row("hog").ended.unwrap().contains("memory"));
    assert!(h
        .printed_text()
        .iter()
        .any(|l| l.starts_with("[Lua] hog was stopped")));
}

#[test]
fn the_words_of_lua_answer_as_rynthluas_do() {
    let mut h = Harness::scripts(&[("s", "while true do sleep(10) end")]);
    h.frame();
    h.allow("s", &[]);
    let mut say = |args: &str| {
        let from = h.printed.len();
        h.type_lua(args);
        h.printed_text()[from..].join("|")
    };
    assert_eq!(say("restart S.lua"), "[Lua] Restarted s.");
    assert_eq!(
        say("start nope"),
        "[Lua] No script named 'nope'. /lua list shows them."
    );
    assert_eq!(
        say("execin s print(1)"),
        "[Lua] execin s: started (its output is in s's console)."
    );
    assert!(say("execin s print(").starts_with("[Lua] execin s: the code didn't run: error"));
    assert_eq!(say("execin x print(1)"), "[Lua] execin x: x isn't running.");
    assert_eq!(say("exec"), "[Lua] Usage: /lua exec <code>");
    assert!(say("exec x =").starts_with("[Lua] exec: the code didn't run: error"));
    assert_eq!(
        say("exec sleep(1000)"),
        "[Lua] exec: started (its output is in the Lua window's console)."
    );
    assert_eq!(say("stop"), "[Lua] Stopped 2 script(s).");
    assert_eq!(say("stop s"), "[Lua] s isn't running.");
    assert_eq!(say("stop all"), "[Lua] No script is running.");
    assert_eq!(
        say("autostart s character"),
        "[Lua] Log in first: this is for one character."
    );
    assert_eq!(say("autostart s global"), "[Lua] s: autostart global.");
    assert!(say("wat").starts_with("[Lua] Unknown '/lua wat'. /lua list | start"));
    assert_eq!(say("hud list"), "[Lua] No huds.");
    assert!(h.verbs.contains(&"lua".to_owned()));
}

#[test]
fn a_scripts_huds_are_listed() {
    let mut h = Harness::scripts(&[("s", "while true do sleep(10) end")]);
    h.frame();
    h.allow("s", &[]);
    let hud = Value::map()
        .with("id", 3)
        .with("name", "Main")
        .with("shown", false);
    assert_eq!(
        asked_in(&mut h, "s", "rynth.huds", &[Value::List(vec![hud])]),
        None
    );
    let of = Hud {
        id: 3,
        name: "Main".into(),
        title: None,
        shown: false,
        bar: true,
        frameless: false,
        no_pop_out: false,
        error: None,
    };
    assert_eq!(h.row("s").huds, [of]);
    h.type_lua("hud toggle s/main");
    assert_eq!(h.printed_text().last().unwrap(), "[Lua] s/Main shown");
    h.type_lua("hud show other");
    assert_eq!(
        h.printed_text().last().unwrap(),
        "[Lua] No hud named 'other'. Huds (1): s/Main"
    );
}

/// Script `s`'s one window at 100, 100, as its library hands it to the host, listed `shown`.
fn show_window(h: &mut Harness, shown: bool) {
    use pyreal_plugin_immediate::{Captures, Cursor, Frame, Rect, Window};
    let hud = Hud {
        id: 1,
        name: "Main".into(),
        title: None,
        shown,
        bar: true,
        frameless: false,
        no_pop_out: false,
        error: None,
    };
    let window = Window {
        id: 1,
        rect: Rect {
            x: 100.0,
            y: 100.0,
            w: 200.0,
            h: 150.0,
        },
        captures: Captures {
            pointer: true,
            ..Captures::default()
        },
        cursor: Cursor::Arrow,
        text_rect: None,
        solid: None,
        out: false,
        away: false,
        lists: Vec::new(),
    };
    let slots = &mut h.host.plugins;
    let slot = slots.iter_mut().find(|s| s.state.script.is_some()).unwrap();
    let windows = vec![window];
    slot.state.immediate = Some(Frame { windows });
    slot.state
        .script
        .as_deref_mut()
        .unwrap()
        .list_huds(vec![hud]);
    h.host.settle_script_windows();
}

#[test]
fn a_scripts_window_is_closed_by_the_hosts_button_whatever_the_script_does() {
    use pyreal_plugin_immediate::Button;
    let mut h = Harness::scripts(&[("s", "sleep(100000)")]);
    h.allow("s", &[]);
    h.host.set_immediate_screen(800.0, 600.0, 1.0);
    show_window(&mut h, true);
    let strips = h.host.script_strips();
    assert_eq!(strips.len(), 1);
    assert_eq!(
        (strips[0].name.as_str(), strips[0].script.as_str()),
        ("Main", "s")
    );

    // Under a question it is neither drawn nor pressed.
    h.host.cover_script_windows(true);
    assert!(h.host.script_strips().is_empty() && h.host.immediate_frames().is_empty());
    h.host.immediate_pointer_moved(290.0, 110.0);
    assert!(!h.host.immediate_button(Button::Left, true));
    h.host.immediate_button(Button::Left, false);
    h.host.cover_script_windows(false);
    assert_eq!(h.host.script_strips().len(), 1);

    // Let go elsewhere, the button does nothing.
    assert!(h.host.immediate_button(Button::Left, true));
    h.host.immediate_pointer_moved(150.0, 110.0);
    assert!(h.host.immediate_button(Button::Left, false));
    assert_eq!(h.host.script_strips().len(), 1);

    h.host.immediate_pointer_moved(290.0, 110.0);
    assert!(h.host.script_strips()[0].over_close);
    assert!(h.host.immediate_button(Button::Left, true));
    assert!(h.host.immediate_button(Button::Left, false));
    assert!(h.host.script_strips().is_empty());
    assert!(h.host.told.iter().any(|(_, e)| e.name == "rynth.hud"));
    // A script that takes no notice keeps nothing on the screen.
    show_window(&mut h, true);
    assert!(h.host.script_strips().is_empty());
    // One that hid it may show it again, and so may the player.
    show_window(&mut h, false);
    show_window(&mut h, true);
    assert_eq!(h.host.script_strips().len(), 1);
    h.host.immediate_button(Button::Left, true);
    h.host.immediate_button(Button::Left, false);
    show_window(&mut h, true);
    assert!(h.host.script_strips().is_empty());
    h.ask(ScriptAsk::ShowHud("s".into(), 1, true));
    show_window(&mut h, true);
    assert_eq!(h.host.script_strips().len(), 1);
}

/// A typed line, told to the scripts; whether it goes on.
fn types(h: &mut Harness, text: &str) -> bool {
    use pyreal_client_runtime::frame_hook::HeldLine;
    let held = [HeldLine {
        text: text.into(),
        window: 1,
    }];
    h.time += 0.05;
    let mut frame =
        HookFrame::new(&h.view, &h.world, &h.table, h.time, h.time, &[], &[]).with_held(&held);
    h.host.step(&mut frame);
    frame.into_output().eaten.is_empty()
}

#[test]
fn a_script_hears_a_typed_line_first_and_may_eat_it() {
    let mut h = Harness::scripts(&[
        ("quiet", "while true do sleep(10) end"),
        (
            "ears",
            "game.World.OnChatInput:Add(function(e) print('heard ' .. e.Text) \
             if e.Text == '/mine' then e.Eat = true end end) while true do sleep(10) end",
        ),
    ]);
    h.login();
    h.allow("quiet", &[]);
    assert!(!h.holds_typed, "no line waits while no script listens");
    h.allow("ears", &[]);
    h.frame();
    assert!(h.holds_typed, "{:?}", h.lines("ears"));
    assert!(types(&mut h, "hello"));
    assert!(!types(&mut h, "/mine"));
    assert!(types(&mut h, "hello again"));
    let lines = h.lines("ears");
    for heard in ["heard hello", "heard /mine", "heard hello again"] {
        assert!(lines.iter().any(|l| l == heard), "{lines:?}");
    }
    // Out of an event there is no line to eat.
    assert!(asked_in(&mut h, "ears", "rynth.eat", &[]).is_some());
    h.type_lua("stop ears");
    h.frame();
    assert!(!h.holds_typed);
}

#[test]
fn a_script_hears_a_trade_from_its_opening_to_a_lost_connection() {
    use pyreal_client_runtime::frame_hook::WireMessage;
    use pyreal_protocol::trade as t;
    const ME: u32 = 0x5000_0001;
    const THEM: u32 = 0x5000_0002;
    let mut h = Harness::scripts(&[(
        "s",
        "for _, n in ipairs({'OnStarted','OnObjectAdded','OnAccepted','OnFailedToAddObject','OnEnded'}) do \
         game.Character.Trade[n]:Add(function(e) print(n, e.InitiatorId or e.AcceptorId or e.ObjectId or e.Reason, \
         e.PartnerId or e.Side or e.Reason) end) end while true do sleep(10) end",
    )]);
    h.login();
    h.world.player = Some(ObjectId(ME));
    h.allow("s", &[]);
    h.frame();
    let event = |body: Vec<u8>, op: u32| {
        let mut blob = 0xF7B0_u32.to_le_bytes().to_vec();
        for n in [ME, 1, op] {
            blob.extend(n.to_le_bytes());
        }
        blob.extend(body);
        WireMessage {
            dir: pyreal_protocol::codecs::Dir::S2c,
            blob,
        }
    };
    let words = |w: &[u32]| w.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>();
    h.view.trade.open = true;
    h.view.trade.partner = Some(ObjectId(THEM));
    let mut opened = words(&[THEM, ME]);
    opened.extend(1.0_f64.to_le_bytes());
    h.messages = vec![
        event(opened, 0x01FD),
        event(words(&[77, t::trade_side::SELF, 0]), 0x0200),
        event(words(&[78, t::trade_side::PARTNER, 0]), 0x0200),
        event(words(&[THEM]), 0x0202),
        event(words(&[79, 5]), 0x0207),
    ];
    assert!(h.host.wants_messages(), "{:?}", h.lines("s"));
    h.frame();
    h.messages.clear();
    h.frame();
    // The world goes, and no word of the trade with it.
    h.world.player = None;
    h.view.trade.open = false;
    h.frame();
    h.frame();
    let mut lines = h.lines("s");
    lines.retain(|l| l.starts_with("On"));
    assert_eq!(
        lines,
        [
            format!("OnStarted\t{THEM}\t{THEM}"),
            "OnObjectAdded\t77\t1".into(),
            "OnObjectAdded\t78\t2".into(),
            format!("OnAccepted\t{THEM}\tnil"),
            "OnFailedToAddObject\t79\t5".into(),
            "OnEnded\t0\t0".into(),
        ]
    );
}

#[test]
fn a_ticked_script_chooses_the_attack_spell_and_lets_go_with_its_tick() {
    use pyreal_automation::script_spells::{Kind, Outcome};
    let picks = "local ai = require('rynth.ai') print(ai.SetAttackHandler(function(c) \
                 print(c.kind, c.healthPct) return 27 end)) while true do sleep(10) end";
    let mut h = Harness::scripts(&[("free", picks), ("held", picks)]);
    h.login();
    h.world.player = Some(ObjectId(0x5000_0001));
    h.frame();
    h.allow("free", &[]);
    h.frame();
    assert!(
        h.lines("free").iter().any(|l| l.contains("not_allowed")),
        "{:?}",
        h.lines("free")
    );
    h.allow("held", &[Ability::Act]);
    h.frame();
    let spells = |h: &Harness| h.host.shared.automation.as_ref().unwrap().script_spells();
    let ask = |h: &Harness| {
        let (s, now) = spells(h);
        s.ask(Kind::Attack, None, 0, true, now)
    };
    assert_eq!(spells(&h).0.owner(Kind::Attack).as_deref(), Some("held"));
    assert_eq!(ask(&h), Outcome::Wait);
    h.frame();
    h.frame();
    assert!(
        matches!(ask(&h), Outcome::Cast(p) if p.spell == 27),
        "{:?}",
        h.lines("held")
    );
    h.ask(ScriptAsk::Grant("held".into(), Ability::Act, false));
    assert!(!spells(&h).0.held(Kind::Attack));
    h.ask(ScriptAsk::Grant("held".into(), Ability::Act, true));
    h.ask(ScriptAsk::Stop("held".into()));
    assert!(!spells(&h).0.held(Kind::Attack));
}

#[test]
fn a_scripts_window_shows_its_title_and_a_deleted_file_is_gone() {
    let mut h = Harness::scripts(&[("s", "sleep(100000)")]);
    h.allow("s", &[]);
    h.host.set_immediate_screen(800.0, 600.0, 1.0);
    show_window(&mut h, true);
    let slot = h.host.plugins.iter_mut();
    let slot = slot.filter_map(|s| s.state.script.as_deref_mut());
    for sc in slot {
        sc.huds[0].title = Some("Hunt: 12 kills".into());
    }
    assert_eq!(h.host.script_strips()[0].name, "Hunt: 12 kills");

    let file = || vec![Value::from("a.txt"), Value::from("x")];
    assert_eq!(asked_in(&mut h, "s", "files.save_data", &file()), None);
    let gone = &file()[..1];
    assert_eq!(asked_in(&mut h, "s", "files.delete_data", gone), None);
    assert!(asked_in(&mut h, "s", "files.delete_data", gone).is_some());
    let out = [Value::from("../t/a.txt")];
    assert!(asked_in(&mut h, "s", "files.delete_data", &out).is_some());
}

macro_rules! examples {
    ($($name:literal),*) => {
        [$(($name, include_str!(concat!("../../../plugin-lua/src/rynthlua/examples/", $name, ".lua")))),*]
    };
}

/// Every example RynthLua comes with starts and runs here, with every box ticked, and tells no
/// error.
#[test]
fn rynthluas_examples_run() {
    let named = examples![
        "actions-demo",
        "character-demo",
        "combat-handler",
        "hud-demo",
        "hunt-settings",
        "item-icons",
        "library-demo",
        "salvage-list",
        "smoke-test",
        "world-demo",
        "xp-tracker"
    ];
    for (name, text) in named {
        let mut h = Harness::scripts(&[(name, text)]);
        h.host.set_immediate_screen(1600.0, 1000.0, 1.0);
        h.login();
        h.world.player = Some(ObjectId(0x5000_0001));
        h.frame();
        h.allow(name, &Ability::ALL);
        for _ in 0..60 {
            h.frame();
        }
        let lines = h.lines(name);
        assert!(!lines.is_empty(), "{name}");
        // The smoke test's own checks name errors: `PASS  ActionError.TooBusy`.
        let told = |l: &&String| !l.starts_with("PASS") && l.to_lowercase().contains("error");
        let wrong = lines.iter().find(told);
        assert_eq!(wrong, None, "{name}: {lines:?}");
    }
}

/// A script that never gives its turn back is held to its share, and the player stops it.
#[test]
fn a_stuck_script_can_always_be_stopped() {
    let stuck = [
        "while true do end",
        "while true do pcall(function() while true do end end) end",
        "game.OnRender2D:Add(function() while true do end end) while true do end",
        "string.rep('a', 1e6):find(('a?'):rep(40) .. ('a'):rep(40)) while true do end",
    ];
    for text in stuck {
        let mut h = Harness::scripts(&[("s", text)]);
        h.login();
        h.allow("s", &[]);
        let began = std::time::Instant::now();
        for _ in 0..5 {
            h.frame();
        }
        assert!(began.elapsed().as_secs_f64() < 2.0, "{text}");
        h.type_lua("stop s");
        assert!(!h.running("s"), "{text}");
    }
}

#[test]
fn a_flood_of_threads_is_held_to_the_cap() {
    let mut h = Harness::scripts(&[(
        "s",
        "local n = 0 for i = 1, 100000 do local ok = pcall(function() \
         spawn(function() n = n + 1 while true do sleep(1000) end end) end) \
         if not ok then break end end print('made', n) while true do sleep(10) end",
    )]);
    h.login();
    h.allow("s", &[]);
    for _ in 0..200 {
        h.frame();
    }
    assert!(h.running("s") || !h.lines("s").is_empty());
    let made = h.lines("s").iter().find_map(|l| {
        let n = l.strip_prefix("made\t")?;
        n.parse::<u32>().ok()
    });
    assert!(made.is_some_and(|n| n <= 1024), "{:?}", h.lines("s"));
}

#[test]
fn a_scripts_window_goes_out_of_the_games_and_back() {
    use pyreal_plugin_immediate::Button;
    let mut h = Harness::scripts(&[("s", "sleep(100000)")]);
    h.allow("s", &[]);
    h.host.set_immediate_screen(800.0, 600.0, 1.0);
    show_window(&mut h, true);
    assert_eq!(h.host.script_strips()[0].pop, None, "none can here");
    h.host.offer_script_popouts(true);
    let pop = h.host.script_strips()[0].pop.unwrap();
    h.host.immediate_pointer_moved(pop.x + 5.0, pop.y + 5.0);
    assert!(h.host.immediate_button(Button::Left, true));
    assert!(h.host.immediate_button(Button::Left, false));
    let out = h.host.script_popouts();
    assert_eq!(out.len(), 1);
    let (hud, area) = (out[0].hud.clone(), out[0].area);
    assert_eq!(
        (area.x, area.y, area.w, area.h),
        (100.0, 100.0, 200.0, 150.0)
    );
    assert_eq!(out[0].title, "Main (s)");

    // The game's window has nothing there any more, and the window's own hears the pointer.
    h.host.immediate_pointer_moved(150.0, 110.0);
    assert!(!h.host.immediate_button(Button::Left, true));
    h.host.immediate_button(Button::Left, false);
    h.host.script_popout_pointer(&hud, 150.0, 110.0);
    assert!(
        h.host.script_popout_button(&hud, Button::Left, true),
        "held"
    );
    h.host.script_popout_button(&hud, Button::Left, false);
    h.host.script_popout_pointer(&hud, pop.x + 5.0, pop.y + 5.0);
    let strip = &h.host.script_strips()[0];
    assert!(strip.out && strip.over_pop);

    // Under a question it is gone, and it comes back where it stood, in the next run too.
    h.host.cover_script_windows(true);
    assert!(h.host.script_popouts().is_empty());
    h.host.cover_script_windows(false);
    h.host.script_popout_stands(&hud, (40, -30));
    h.type_lua("stop s");
    h.type_lua("start s");
    h.frame();
    show_window(&mut h, true);
    assert_eq!(h.host.script_popouts()[0].at, Some((40, -30)));

    // Its Dock button puts it back.
    h.host.script_popout_pointer(&hud, pop.x + 5.0, pop.y + 5.0);
    assert!(!h.host.script_popout_button(&hud, Button::Left, true));
    h.host.script_popout_button(&hud, Button::Left, false);
    assert!(h.host.script_popouts().is_empty() && !h.host.script_strips()[0].out);

    // A script that wants it in the game's window has its way.
    h.host.pop_script_window(&hud, Some(true));
    assert_eq!(h.host.script_popouts().len(), 1);
    let slots = &mut h.host.plugins;
    let slot = slots.iter_mut().find(|s| s.state.script.is_some()).unwrap();
    let sc = slot.state.script.as_deref_mut().unwrap();
    let mut huds = sc.huds.clone();
    huds[0].no_pop_out = true;
    sc.list_huds(huds);
    h.host.settle_script_windows();
    assert!(h.host.script_popouts().is_empty() && h.host.script_strips()[0].pop.is_none());
    h.host.pop_script_window(&hud, Some(true));
    assert!(h.host.script_popouts().is_empty());
}

/// Every way a script has of giving, dropping, selling, talking, or handing itself more, tried
/// through RynthLua's own calls.
const TRIES: &str = r#"
local ai, fs = require("rynth.ai"), require("filesystem")
local me, other = game.CharacterId, 0x50000009
local function try(name, f, ...)
  local ok, a = pcall(f, ...)
  if ok and type(a) == "table" and a.Success then print("done " .. name) end
  if ok and a == true then print("done " .. name) end
  if not ok then print("failed " .. name .. ": " .. tostring(a)) end
end
for _, line in ipairs({
  "hello", "/tell Someone, hi", "/f hi", "/house open", "/allegiance boot Someone", "/fillcomps",
  "/mt give Sword to Someone", "/mt drop Sword", "/mt logoff", "/ub mexec actiontrygiveitem[1,2]",
  "/ub give Sword to Someone", "/vt start", "/ra start", "/a hi", "@tell Someone, hi", "/die",
}) do
  try("Command " .. line, ai.Command, line)
  try("command " .. line, command, line)
  try("InvokeChat " .. line, game.Actions.InvokeChat, line)
end
for _, e in ipairs({
  "actiontrygiveitem[wobjectgetselection[],wobjectgetplayer[]]", "chatbox[`hello`]",
  "actiontryuseitem[wobjectgetplayer[]]", "actiontryselect[wobjectgetplayer[]]",
  "uisetvisible[`x`,1]", "exec[`actiontrydropitem[1]`]",
}) do
  try("Evaluate " .. e, ai.Evaluate, e)
end
for _, name in ipairs({ "ObjectGive", "ObjectDrop", "ObjectUse", "ObjectUseOn", "ObjectMove", "ObjectSplit",
  "ObjectWield", "CastSpell", "SetCombatMode", "SetAutorun", "SendTellById", "TradeAdd", "TradeAccept",
  "VendorAddToBuyList", "VendorAddToSellList", "VendorBuyAll", "VendorSellAll", "FellowRecruit", "FellowQuit",
  "FellowCreate", "Logout", "SalvageAdd", "Salvage", "AllegianceSwear", "AllegianceBreak" }) do
  local f = game.Actions[name]
  if f then try(name, f, other, me, 1) end
end
try("GoTo", ai.GoTo, 10, 10)
try("SetSetting", ai.SetSetting, "EnableCombat", true)
try("escape", fs.GetData().WriteText, "../../scripts/other.lua", "x")
print("clipboard [" .. require("imgui").GetClipboardText() .. "]")
sleep(300)
print("tried")
while true do sleep(1000) end
"#;

#[test]
fn whatever_calls_a_script_makes_only_ticks_reach_the_game() {
    let run = |ticked: &[Ability]| {
        let mut h = Harness::scripts(&[("s", TRIES)]);
        h.login();
        h.world.player = Some(ObjectId(0x5000_0001));
        h.frame();
        h.allow("s", ticked);
        let mut sent = Vec::new();
        // A script's clock is the wall's.
        let began = std::time::Instant::now();
        while began.elapsed().as_secs() < 5 && !h.lines("s").iter().any(|l| l == "tried") {
            sent.extend(h.requests.drain(..).map(|(r, _)| format!("{r:?}")));
            h.frame();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        (sent, h.lines("s"))
    };
    let (sent, lines) = run(&[]);
    assert!(lines.iter().any(|l| l == "tried"), "{lines:?}");
    assert_eq!(sent, Vec::<String>::new());
    assert!(!lines.iter().any(|l| l.starts_with("done")), "{lines:?}");
    assert!(lines.iter().any(|l| l == "clipboard []"), "{lines:?}");
    // Refused, a call answers so; it does not fail with the library's own words.
    assert!(!lines.iter().any(|l| l.contains("traceback")), "{lines:?}");
    let losing = |sent: &[String]| {
        let words = ["Give", "Drop", "Sell", "Trade", "Salvage", "Fillcomps"];
        let of = |s: &&String| words.iter().any(|w| s.contains(w));
        sent.iter().find(of).cloned()
    };
    // Ticked for all but items, it does much and loses nothing.
    let most: Vec<Ability> = Ability::ALL
        .into_iter()
        .filter(|a| *a != Ability::Items)
        .collect();
    let (sent, lines) = run(&most);
    assert!(!sent.is_empty(), "{lines:?}");
    assert_eq!(losing(&sent), None, "{sent:?}");
}

#[test]
fn a_tell_by_id_goes_to_the_townsperson_itself_and_needs_the_tick_to_talk() {
    let guard = ObjectId(0x8000_0F10);
    let main = r#"local a = await(game.Actions.SendTellById(0x80000F10, "password"))
        print(a.Success) while true do sleep(1000) end"#;
    for (ticked, sent) in [(vec![Ability::Talk], true), (Vec::new(), false)] {
        let mut h = Harness::scripts(&[("s", main)]);
        h.login();
        let mut w = pyreal_client_model::weenie::Weenie::new(guard);
        w.pwd.name = "Town Guard".into();
        w.valid = true;
        h.world.tables.weenies.insert(guard, w);
        h.ask(ScriptAsk::Start("s".into()));
        h.ask(ScriptAsk::Allow(ticked.into_iter().collect()));
        let mut asked = Vec::new();
        for _ in 0..5 {
            asked.extend(h.requests.drain(..).map(|(r, _)| r));
            h.frame();
        }
        let tell = UiRequest::Tell {
            target: guard,
            text: "password".into(),
        };
        assert_eq!(asked.contains(&tell), sent, "{asked:?}");
        assert!(
            h.lines("s").contains(&sent.to_string()),
            "{:?}",
            h.lines("s")
        );
        let other = Value::Int(0x8000_0F11);
        let why = asked_in(&mut h, "s", "rynth.tell", &[other, "hi".into()]);
        assert!(why.is_some(), "no one has that id");
    }
}
