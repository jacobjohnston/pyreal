//! The host over hand-built frames, with the Luau engine: loading and refusing, events from state
//! changes, chat, commands, timers, the store, windows, faults and the audit answers.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use pyreal_client_contract::chat::interface::ChatMessage;
use pyreal_client_contract::statmgmt::XpHeader;
use pyreal_client_contract::view::Vital;
use pyreal_client_contract::GameView;
use pyreal_client_model::cmd::CommandInterp;
use pyreal_client_model::World;
use pyreal_client_runtime::frame_hook::{ExtensionCommand, FrameHook, HookFrame};
use pyreal_plugin_api::{ApiVersion, HostCapability, Limits, Value};
use pyreal_plugin_lua::LuauEngine;
use pyreal_primitives::ObjectId;

/// RynthAi's Active Gear and `/ra gear`.
mod active_gear;
/// Casts refused in words, and the one after a refused cast, for plugins and for RynthSuite.
mod cast_refusals;
/// The Profile file menu's Import.
mod importing;
/// What a plugin may write: its data folder, the client's log and its commands.
mod limits;
/// What plugins got with API 0.17, and RynthSuite's own paths beside it.
mod rynthsuite;
/// RynthLua's scripts: what the player allows them, and what they cannot do.
mod scripts;
/// RynthSuite as the player changes character or world.
mod switching;

use super::{
    HostConfig, MemoryStorage, Note, Package, PluginHook, PluginHost, PluginStorage, StaticSource,
    UiInput, VmClock,
};

/// A view with a player whose vitals and experience a test sets.
#[derive(Debug, Default)]
struct View {
    player: Option<u32>,
    name: Option<String>,
    health: (u32, u32),
    xp: u64,
    pk: bool,
    /// The health bar over the selected creature.
    selected_health: Option<f32>,
    /// The trade window.
    trade: pyreal_client_contract::view::TradeView,
}

impl GameView for View {
    fn trade(&self) -> pyreal_client_contract::view::TradeView {
        self.trade.clone()
    }
    fn player(&self) -> Option<ObjectId> {
        self.player.map(ObjectId)
    }
    fn character_name(&self) -> Option<&str> {
        self.name.as_deref()
    }
    fn vital(&self, _id: ObjectId, which: Vital) -> Option<(u32, u32)> {
        (which == Vital::Health && self.player.is_some()).then_some(self.health)
    }
    fn selected_meters(&self) -> (Option<f32>, Option<f32>) {
        (self.selected_health, None)
    }
    fn pk_status(&self) -> pyreal_client_contract::view::PkStatus {
        if self.pk {
            pyreal_client_contract::view::PkStatus::Pk
        } else {
            pyreal_client_contract::view::PkStatus::Npk
        }
    }
    fn experience_header(&self) -> Option<XpHeader> {
        self.player.map(|_| XpHeader {
            total: self.xp,
            into_level: 0,
            level_span: 0,
            to_level: 0,
            level: 5,
            at_cap: false,
        })
    }
}

/// A storage the test can look into after the host has written to it.
#[derive(Debug, Default, Clone)]
struct Shared(Rc<RefCell<MemoryStorage>>);

impl PluginStorage for Shared {
    fn load(&mut self, plugin: &str, scope: &str) -> Option<String> {
        self.0.borrow_mut().load(plugin, scope)
    }
    fn save(&mut self, plugin: &str, scope: &str, text: &str) {
        self.0.borrow_mut().save(plugin, scope, text);
    }
}

struct Harness {
    host: PluginHost,
    view: View,
    world: World,
    table: CommandInterp,
    time: f64,
    printed: Vec<ChatMessage>,
    hidden: Vec<usize>,
    verbs: Vec<String>,
    /// Whether the host asked for the lines the player types.
    holds_typed: bool,
    storage: Shared,
    /// The world's places the client has learned, as the frame offers them.
    places: Option<pyreal_navigation::PlaceStore>,
    /// The places the game's data names, as the frame offers them.
    map: Option<Vec<pyreal_client_contract::panels::map::MapPlace>>,
    /// The camera controls pressed and let go of, every frame's in order.
    camera: Vec<(pyreal_client_runtime::frame_hook::CameraKey, bool)>,
    /// The ambient light the world is drawn with, `0xRRGGBB`, when a test draws one: each frame
    /// offers it with the floor the last frame asked for under it.
    light: Option<u32>,
    /// The floor under the world's light the last frame asked for.
    light_floor: u32,
    /// The session, the account signed in and the world's name, as the frame offers them.
    session: pyreal_client_runtime::frame_hook::SessionFacts,
    account: Option<String>,
    world_name: Option<String>,
    /// The messages of each frame.
    messages: Vec<pyreal_client_runtime::frame_hook::WireMessage>,
    /// Whether an attack could start, as the frame offers it.
    attack_ready: Option<bool>,
    /// The last frame's requests, each with its mark.
    requests: Vec<(
        pyreal_client_contract::UiRequest,
        Option<pyreal_client_contract::feedback::RequestTag>,
    )>,
}

/// A package; active everywhere unless `extra_manifest` names its contexts (most tests here run
/// with no character in the world).
fn package(id: &str, main: &str, extra_manifest: &str) -> Package {
    let contexts = if extra_manifest.contains("contexts") {
        ""
    } else {
        "contexts = [\"world\", \"pregame\", \"chargen\"]\n"
    };
    let manifest = format!("id = \"{id}\"\nname = \"Test {id}\"\nversion = \"1.0.0\"\napi = \"0.1\"\nauthors = [\"A. Tester\"]\n{contexts}{extra_manifest}");
    Package {
        origin: id.to_owned(),
        files: [
            ("plugin.toml".to_owned(), manifest.into_bytes()),
            ("main.lua".to_owned(), main.as_bytes().to_vec()),
        ]
        .into_iter()
        .collect(),
    }
}

impl Harness {
    fn new(packages: Vec<Package>) -> Self {
        Self::new_with(packages, None, Shared::default())
    }

    /// A harness whose host offers `found` as the plugins it found, over `storage` (which a
    /// second harness may share, as a client started again shares its files).
    fn new_with(packages: Vec<Package>, found: Option<Vec<Package>>, storage: Shared) -> Self {
        Self::offering(packages, found, storage, &[])
    }

    /// A harness whose host finds `found` and is offered `offered` by a launcher, in that order,
    /// over `storage`.
    fn launched(found: Vec<Package>, offered: Vec<Package>, storage: Shared) -> Self {
        Self::built(Vec::new(), Some(found), Some(offered), storage, &[])
    }

    /// A harness whose host offers `more` capabilities besides its core and windows.
    fn offering(
        packages: Vec<Package>,
        found: Option<Vec<Package>>,
        storage: Shared,
        more: &[HostCapability],
    ) -> Self {
        Self::built(packages, found, None, storage, more)
    }

    fn built(
        packages: Vec<Package>,
        found: Option<Vec<Package>>,
        offered: Option<Vec<Package>>,
        storage: Shared,
        more: &[HostCapability],
    ) -> Self {
        Self::configured(packages, found, offered, storage, more, |_| {})
    }

    /// A harness as [`Self::built`], its host's settings changed by `configure` before it loads.
    fn configured(
        packages: Vec<Package>,
        found: Option<Vec<Package>>,
        offered: Option<Vec<Package>>,
        storage: Shared,
        more: &[HostCapability],
        configure: impl FnOnce(&mut HostConfig),
    ) -> Self {
        let mut config = HostConfig::new(
            "dereth-test",
            [HostCapability::Core, HostCapability::UiWindow]
                .into_iter()
                .chain(more.iter().copied())
                .collect(),
        );
        config.limits = Limits {
            memory_bytes: 16 << 20,
            call_budget_ms: 50.0,
            stop_ms: 0.0,
            profile: false,
        };
        configure(&mut config);
        let mut host = PluginHost::new(
            config,
            Box::new(LuauEngine),
            Box::new(StaticSource { packages }),
            Box::new(storage.clone()),
        );
        if let Some(packages) = found {
            host = host.with_found(Box::new(StaticSource { packages }));
        }
        if let Some(packages) = offered {
            host = host.with_offered(Box::new(StaticSource { packages }));
        }
        host.load_all();
        Self {
            host,
            view: View::default(),
            world: World::new(),
            table: CommandInterp::new(),
            time: 0.0,
            printed: Vec::new(),
            hidden: Vec::new(),
            verbs: Vec::new(),
            holds_typed: false,
            storage,
            places: None,
            map: None,
            camera: Vec::new(),
            light: None,
            light_floor: 0,
            session: pyreal_client_runtime::frame_hook::SessionFacts::default(),
            account: None,
            world_name: None,
            messages: Vec::new(),
            attack_ready: None,
            requests: Vec::new(),
        }
    }

    /// One frame of `dt` seconds with these chat lines and typed commands.
    fn frame_with(&mut self, dt: f64, chat: &[ChatMessage], typed: &[ExtensionCommand]) {
        self.time += dt;
        let mut frame = HookFrame::new(
            &self.view,
            &self.world,
            &self.table,
            self.time,
            self.time,
            chat,
            typed,
        )
        .with_pregame(&self.session)
        .with_session(self.world_name.as_deref(), self.account.as_deref())
        .with_messages(&self.messages)
        .with_world_places(self.places.as_ref())
        .with_map_places(self.map.as_deref())
        .with_light(self.light.map(|own| {
            pyreal_client_runtime::frame_hook::WorldLight::floored(own, self.light_floor)
        }));
        if let Some(ready) = self.attack_ready {
            frame = frame.with_attack_ready(ready);
        }
        self.host.step(&mut frame);
        let mut out = frame.into_output();
        self.light_floor = out.light_floor;
        self.requests = out.take_marked_requests();
        self.printed.extend(out.printed);
        self.camera.extend(out.camera);
        self.hidden = out.hidden;
        self.holds_typed = out.hold_typed;
        if let Some(v) = out.verbs {
            self.verbs = v;
        }
    }

    fn frame(&mut self) {
        self.frame_with(0.05, &[], &[]);
    }

    fn login(&mut self) {
        self.view.player = Some(0x5000_0001);
        self.view.name = Some("Tester".into());
        self.view.health = (50, 100);
        self.view.xp = 1_000;
        self.frame();
    }

    fn console(&self, id: &str) -> Vec<String> {
        self.host.console(id).unwrap_or_default()
    }

    fn printed_text(&self) -> Vec<String> {
        self.printed.iter().map(|m| m.body.clone()).collect()
    }
}

fn line(ty: u8, text: &str) -> ChatMessage {
    ChatMessage {
        feedback: pyreal_client_contract::feedback::Feedback::ORDINARY,
        ty,
        body: text.to_owned(),
        prefix: None,
        window: 0,
        spell_words: false,
    }
}

fn typed(verb: &str, args: &str) -> ExtensionCommand {
    ExtensionCommand {
        verb: verb.to_owned(),
        args: args.to_owned(),
        words: args.split_whitespace().map(str::to_owned).collect(),
    }
}

#[test]
fn a_plugin_loads_at_the_first_frame_and_hears_login_and_vitals() {
    let mut h = Harness::new(vec![package(
        "test.events",
        r#"
        on("session.login", function(e) print("login", e.character) end)
        on("character.vital", function(e) print("vital", e.vital, e.current, e.max, e.previous) end)
        on("session.logout", function() print("logout") end)
        "#,
        "",
    )]);
    h.frame();
    assert_eq!(h.host.plugins()[0].status, "running");
    h.login();
    h.view.health = (40, 100);
    h.frame();
    h.view.player = None;
    h.frame();
    assert_eq!(
        h.console("test.events"),
        ["login\tTester", "vital\thealth\t40\t100\t50", "logout"]
    );
}

#[test]
fn a_plugin_is_active_only_in_its_contexts_and_hears_them_begin_and_end() {
    let main = r#"
        ui.window{ id = "main", title = "W", ui.label{ text = "hi" } }
        task.every(100, function() print("tick") end)
        on("context.begin", function(e)
            -- The character's store is open as soon as a plugin is active in the world.
            if e.context == "world" then store.character.seen = true end
            print("begin", e.context, e.previous)
        end)
        on("context.end", function(e) print("end", e.context, e.next) end)
        on("session.login", function() print("login") end)
        "#;
    let mut h = Harness::new(vec![
        package("test.world", main, "contexts = [\"world\"]\n"),
        package("test.pre", main, "contexts = [\"pregame\"]\n"),
    ]);
    let shown = |h: &Harness| -> Vec<String> {
        h.host
            .windows()
            .into_iter()
            .map(|(p, w, _)| format!("{p}/{w}"))
            .collect()
    };
    let ticks = |h: &Harness, id: &str| h.console(id).iter().filter(|l| *l == "tick").count();
    for _ in 0..6 {
        h.frame();
    }
    assert_eq!(
        shown(&h),
        ["test.pre/main"],
        "only the pre-game plugin shows"
    );
    assert_eq!(
        ticks(&h, "test.world"),
        0,
        "an inactive plugin's timers wait"
    );
    assert!(ticks(&h, "test.pre") > 0);
    // The character's object comes before its name: not yet in the world (its store could not
    // open).
    h.view.player = Some(0x5000_0001);
    h.frame();
    assert_eq!(
        shown(&h),
        ["test.pre/main"],
        "not in the world before the name"
    );
    h.login();
    for _ in 0..6 {
        h.frame();
    }
    assert_eq!(shown(&h), ["test.world/main"]);
    assert!(
        ticks(&h, "test.world") > 0,
        "its timers run once it is active"
    );
    let pre_ticks = ticks(&h, "test.pre");
    h.frame();
    h.frame();
    h.frame();
    assert_eq!(
        ticks(&h, "test.pre"),
        pre_ticks,
        "the pre-game plugin is idle"
    );
    let world: Vec<_> = h
        .console("test.world")
        .into_iter()
        .filter(|l| l != "tick")
        .collect();
    assert_eq!(world, ["begin\tworld\tpregame", "login"]);
    let pre: Vec<_> = h
        .console("test.pre")
        .into_iter()
        .filter(|l| l != "tick")
        .collect();
    assert_eq!(
        pre,
        ["begin\tpregame\tnil", "end\tpregame\tworld", "login"],
        "an inactive plugin still hears the session's comings and goings"
    );
    h.view.player = None;
    h.frame();
    assert_eq!(shown(&h), ["test.pre/main"], "back at the character list");
    let info = h.host.plugins();
    assert!(!info[0].active && info[1].active);
}

#[test]
fn a_manifest_that_needs_more_than_the_host_offers_is_refused_with_the_reason() {
    let newer = Package {
        origin: "newer".into(),
        files: [
            (
                "plugin.toml".to_owned(),
                b"id = \"test.newer\"
name = \"N\"
version = \"1.0.0\"
api = \"0.19\"
"
                .to_vec(),
            ),
            ("main.lua".to_owned(), Vec::new()),
        ]
        .into_iter()
        .collect(),
    };
    let mut h = Harness::new(vec![
        package("test.plain", "", ""),
        package(
            "test.overlay",
            "",
            "[capabilities]
required = [\"overlay.world\"]
",
        ),
        newer,
    ]);
    h.frame();
    let ids: Vec<_> = h.host.plugins().into_iter().map(|p| p.id).collect();
    assert_eq!(ids, ["test.plain"]);
    let text = h.printed_text().join(
        "
",
    );
    assert!(
        text.contains("test.overlay was not loaded: this host (dereth-test) has no overlay.world"),
        "{text}"
    );
    assert!(
        text.contains(
            "test.newer was not loaded: it needs plugin API 0.19, and this host has 0.18"
        ),
        "{text}"
    );
}

/// A package of id `id` declaring `api`, with nothing else in it.
fn declaring(id: &str, api: &str) -> Package {
    let manifest =
        format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\napi = \"{api}\"\n");
    Package {
        origin: id.to_owned(),
        files: [
            ("plugin.toml".to_owned(), manifest.into_bytes()),
            ("main.lua".to_owned(), Vec::new()),
        ]
        .into_iter()
        .collect(),
    }
}

/// Behaviour: plugins.load.a-one-x-host-runs-a-plugin-for-any-zero-x-as-one-for-one-zero
#[test]
fn a_one_x_host_runs_zero_x_plugins_and_its_own_minors_and_refuses_newer_ones() {
    let mut h = Harness::configured(
        vec![
            declaring("test.seven", "0.7"),
            declaring("test.ten", "0.10"),
            declaring("test.one", "1.0"),
            declaring("test.three", "1.3"),
            declaring("test.four", "1.4"),
            declaring("test.two", "2.0"),
        ],
        None,
        None,
        Shared::default(),
        &[],
        |c| c.api = ApiVersion::new(1, 3),
    );
    h.frame();
    let ids: Vec<_> = h.host.plugins().into_iter().map(|p| p.id).collect();
    assert_eq!(ids, ["test.seven", "test.ten", "test.one", "test.three"]);
    let text = h.printed_text().join("\n");
    for refused in [
        "test.four was not loaded: it needs plugin API 1.4, and this host has 1.3",
        "test.two was not loaded: it needs plugin API 2.0, and this host has 1.3",
    ] {
        assert!(text.contains(refused), "{refused}\n{text}");
    }
}

/// Behaviour: plugins.load.a-plugin-for-a-newer-contract-is-refused-for-its-version-first
#[test]
fn a_plugin_too_new_for_the_host_is_refused_for_its_version_whatever_else_its_manifest_holds() {
    // A newer minor's manifest: a key, a capability and a file this host does not know.
    let newer = Package {
        origin: "newer".into(),
        files: [
            (
                "plugin.toml".to_owned(),
                b"id = \"test.newer\"\nname = \"N\"\nversion = \"1.0.0\"\napi = \"0.19\"\n\
                  future = true\n[capabilities]\nrequired = [\"telepathy\"]\n"
                    .to_vec(),
            ),
            ("main.lua".to_owned(), Vec::new()),
            ("model.glb".to_owned(), Vec::new()),
        ]
        .into_iter()
        .collect(),
    };
    // The same manifest for this version: refused for what it holds.
    let mut same = newer.clone();
    same.origin = "same".into();
    let text = String::from_utf8(same.files["plugin.toml"].clone())
        .expect("text")
        .replace("test.newer", "test.same")
        .replace("0.19", "0.18");
    same.files.insert("plugin.toml".into(), text.into_bytes());
    let mut h = Harness::new(vec![newer, same]);
    h.frame();
    assert!(h.host.plugins().is_empty());
    let text = h.printed_text().join("\n");
    assert!(
        text.contains(
            "test.newer was not loaded: it needs plugin API 0.19, and this host has 0.18"
        ),
        "{text}"
    );
    assert!(
        text.contains("same was not loaded: the package may not hold \"model.glb\""),
        "{text}"
    );
}

/// A host claiming API 1.1 that takes `later` (each a name) as added in 1.1, with `packages`.
fn gated(packages: Vec<Package>, later: &[&str]) -> Harness {
    Harness::configured(
        packages,
        None,
        None,
        Shared::default(),
        &[HostCapability::UiHud],
        |c| {
            c.api = ApiVersion::new(1, 1);
            for name in later {
                c.later.insert((*name).to_owned(), ApiVersion::new(1, 1));
            }
        },
    )
}

/// Behaviour: plugins.host.from-one-zero-a-plugin-meets-only-the-contract-it-declares
#[test]
fn from_one_zero_a_plugin_older_than_the_status_board_meets_it_as_an_older_host_would() {
    let main = r#"
local ok, err = pcall(status.publish, "state", "idle")
print("status", ok and "published" or tostring(err):find("no host operation", 1, true) ~= nil)
"#;
    let pkg = |id: &str, api: &str| {
        let mut p = package(id, main, "");
        let text = String::from_utf8(p.files["plugin.toml"].clone())
            .expect("text")
            .replace("api = \"0.1\"", &format!("api = \"{api}\""));
        p.files.insert("plugin.toml".into(), text.into_bytes());
        p
    };
    let mut h = Harness::configured(
        vec![pkg("test.old", "1.0"), pkg("test.new", "1.1")],
        None,
        None,
        Shared::default(),
        &[HostCapability::Status],
        |c| {
            c.api = ApiVersion::new(1, 1);
            c.later
                .insert("status.publish".to_owned(), ApiVersion::new(1, 1));
        },
    );
    h.frame();
    // Declaring a contract older than the operation, it is told there is no such operation.
    assert_eq!(h.console("test.old"), ["status\ttrue"]);
    assert_eq!(h.console("test.new"), ["status\tpublished"]);
}

/// Behaviour: plugins.host.from-one-zero-a-plugin-meets-only-the-contract-it-declares
#[test]
fn from_one_zero_what_is_newer_than_a_plugins_version_answers_as_on_an_older_host() {
    let main = r#"
print("clock", (pcall(os.clock)))
print("time", type(os.time()))
print("subscribe", (pcall(on, "chat.line", function() end)))
print("hud", host.has("ui.hud"), "window", host.has("ui.window"))
local ok, err = pcall(act.select, 1)
print("select", ok or not tostring(err):find("no host operation", 1, true))
commands.add("VERB", "", function() print("pinged") end)
"#;
    let pkg = |id: &str, api: &str, extra: &str| {
        let verb = id.replace("test.", "ping");
        let mut p = package(id, &main.replace("VERB", &verb), extra);
        let text = String::from_utf8(p.files["plugin.toml"].clone())
            .expect("text")
            .replace("api = \"0.1\"", &format!("api = \"{api}\""));
        p.files.insert("plugin.toml".into(), text.into_bytes());
        p
    };
    let later = [
        "time.clock",
        "chat.line",
        "ui.hud",
        "ui.window",
        "act.select",
        "command",
    ];
    let mut h = gated(
        vec![
            pkg("test.old", "1.0", ""),
            pkg("test.draft", "0.9", ""),
            pkg("test.new", "1.1", ""),
            pkg(
                "test.listed",
                "1.0",
                "[capabilities]\noptional = [\"ui.hud\"]\n",
            ),
        ],
        &later,
    );
    h.frame();
    for verb in ["pingold", "pingdraft", "pingnew", "pinglisted"] {
        h.frame_with(0.05, &[], &[typed(verb, "")]);
    }
    h.frame();
    let held = [
        "clock\tfalse",
        "time\tnumber",
        "subscribe\tfalse",
        "hud\tfalse\twindow\tfalse",
        "select\tfalse",
    ];
    assert_eq!(h.console("test.old"), held, "1.0 meets 1.0's contract");
    assert_eq!(h.console("test.draft"), held, "0.9 is read as 1.0");
    let console = h.console("test.listed");
    assert_eq!(
        console[3], "hud\ttrue\twindow\tfalse",
        "a listed capability is there"
    );
    assert_eq!(
        h.console("test.new"),
        [
            "clock\ttrue",
            "time\tnumber",
            "subscribe\ttrue",
            "hud\ttrue\twindow\ttrue",
            "select\ttrue",
            "pinged"
        ],
        "1.1 meets everything"
    );
    // Before 1.0 nothing is held back.
    let mut h = Harness::configured(
        vec![pkg("test.old", "0.2", "")],
        None,
        None,
        Shared::default(),
        &[HostCapability::UiHud],
        |c| {
            for name in later {
                c.later.insert(name.to_owned(), ApiVersion::new(1, 1));
            }
        },
    );
    h.frame();
    h.frame_with(0.05, &[], &[typed("pingold", "")]);
    h.frame();
    assert_eq!(
        h.console("test.old"),
        [
            "clock\ttrue",
            "time\tnumber",
            "subscribe\ttrue",
            "hud\ttrue\twindow\ttrue",
            "select\ttrue",
            "pinged"
        ]
    );
}

/// A capability newer than this interface does not stop a manifest reading: one a plugin checks
/// for is simply not offered, and one it needs has it refused, naming it, as one for another game
/// is.
#[test]
fn a_capability_this_host_does_not_know_is_refused_by_name_only_where_it_is_needed() {
    let mut h = Harness::new(vec![
        package(
            "test.optional",
            "print(host.has(\"craft.newer\"))",
            "[capabilities]
optional = [\"craft.newer\"]
",
        ),
        package(
            "test.needs",
            "",
            "[capabilities]
required = [\"craft.newer\"]
",
        ),
        package("test.other", "", "game = \"auberean\"\n"),
    ]);
    h.frame();
    let ids: Vec<_> = h.host.plugins().into_iter().map(|p| p.id).collect();
    assert_eq!(ids, ["test.optional"]);
    let text = h.printed_text().join("\n");
    assert!(text.contains("false"), "{text}");
    assert!(
        text.contains("test.needs was not loaded: this host (dereth-test) has no craft.newer"),
        "{text}"
    );
    assert!(
        text.contains("test.other was not loaded: it is written for another game (auberean)"),
        "{text}"
    );
}

/// A found plugin whose manifest does not read is named in the chat with the reason, once.
#[test]
fn a_found_plugin_whose_manifest_does_not_read_is_told_once() {
    let mut h = Harness::new_with(
        Vec::new(),
        Some(vec![package("test.broken", "", "game = \"ac2\"\n")]),
        Shared::default(),
    );
    h.frame();
    h.host.load_all();
    h.frame();
    let told: Vec<_> = h
        .printed_text()
        .into_iter()
        .filter(|t| t.contains("test.broken was not loaded: plugin.toml: unknown game"))
        .collect();
    assert_eq!(told.len(), 1, "{told:?}");
}

#[test]
fn the_host_keeps_a_record_of_what_it_did_only_when_asked() {
    let make = || {
        package(
            "test.notes",
            "chat.print(\"ready\")\non(\"chat.line\", function() error(\"always\") end)\n",
            "",
        )
    };
    let mut quiet = Harness::new(vec![make()]);
    quiet.frame();
    quiet.frame_with(0.05, &[line(2, "hello")], &[]);
    assert_eq!(quiet.host.take_notes(), []);
    let mut h = Harness::new(vec![make()]);
    h.host.keep_notes();
    h.frame();
    h.frame_with(0.05, &[line(2, "hello")], &[]);
    let id = || "test.notes".to_owned();
    assert_eq!(
        h.host.take_notes(),
        [
            Note::Printed {
                plugin: id(),
                text: "ready".to_owned(),
            },
            Note::Loaded(id()),
            Note::Told("Test test.notes loaded.".to_owned()),
            Note::Fault {
                plugin: id(),
                message: "main.lua:2: always".to_owned(),
            },
            // The chat's line for the error, in the host's own words.
            Note::Told("Test test.notes: error: main.lua:2: always".to_owned()),
        ]
    );
    assert_eq!(h.host.take_notes(), [], "each note is taken once");
}

#[test]
fn a_plugin_prints_local_lines_and_filters_incoming_ones() {
    let mut h = Harness::new(vec![package(
        "test.filter",
        r#"
        on("chat.line", function(e)
            if string.find(e.text, "spam") then chat.hide(e.line) end
            if e.kind == "tell" then print("saw a tell") end
        end)
        chat.print("filter ready", "system")
        "#,
        "[permissions]\n\"chat.filter\" = \"Hides spam.\"\n",
    )]);
    h.frame();
    assert_eq!(
        h.printed_text(),
        ["filter ready", "[Plugins] Test test.filter loaded."]
    );
    assert_eq!(h.printed[0].ty, 5);
    h.frame_with(
        0.05,
        &[
            line(2, "hello"),
            line(2, "buy spam now"),
            line(3, "a private tell"),
        ],
        &[],
    );
    assert_eq!(h.hidden, [1]);
    assert_eq!(
        h.console("test.filter"),
        ["saw a tell"],
        "every plugin hears tells"
    );
}

/// Every plugin may do what each permission covers, whether its manifest names it or not: one
/// that names nothing still hides lines and hears tells.
#[test]
fn a_plugin_that_names_no_permission_still_hides_lines_and_hears_tells() {
    let mut h = Harness::new(vec![package(
        "test.nofilter",
        "on('chat.line', function(e) print(e.kind, e.text) chat.hide(e.line) end)",
        "",
    )]);
    h.frame();
    h.frame_with(0.05, &[line(2, "x"), line(3, "a tell")], &[]);
    assert_eq!(h.hidden.len(), 2, "both hidden: {:?}", h.hidden);
    let log = h.console("test.nofilter").join("\n");
    assert!(log.contains("a tell"), "the tell is heard: {log}");
    assert!(!log.contains("permission"), "{log}");
}

#[test]
fn a_typed_command_reaches_the_plugin_that_claimed_it() {
    let mut h = Harness::new(vec![package(
        "test.cmd",
        "commands.add('xp', 'shows xp', function(args, words) chat.print('xp ' .. args .. ' ' .. #words) end)",
        "",
    )]);
    h.frame();
    assert_eq!(
        h.verbs,
        ["xp", "plugin", "shop", "vt", "ra", "mt", "ub", "rsort", "ro", "rv"]
    );
    h.frame_with(0.05, &[], &[typed("xp", "reset now")]);
    assert_eq!(
        h.printed_text(),
        ["[Plugins] Test test.cmd loaded.", "xp reset now 2"]
    );
}

/// A plugin reads the places of this world the client learned: what each is, its name, where it
/// stands, and a house's owner.
#[test]
fn a_plugin_reads_the_places_the_client_learned_of_this_world() {
    use pyreal_navigation::{EdgeSource, KnownPlace, PlaceKind, PlaceStore};
    use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};
    let mut h = Harness::new(vec![package(
        "test.places",
        "commands.add('places', 'lists places', function()            for _, p in ipairs(nav.known_places()) do              chat.print(p.kind .. ' ' .. p.name .. ' ' .. p.source .. ' ' .. string.format('0x%08X', p.at.cell)                .. ' ' .. tostring(p.at.ns ~= nil) .. ' ' .. tostring(p.owner))            end            chat.print('places ' .. #nav.known_places())          end)",
        "",
    )]);
    h.frame_with(0.05, &[], &[typed("places", "")]);
    let at = |cell: u32| {
        Position::new(
            CellId(cell),
            Frame::new(Vec3::new(132.0, 36.0, 60.0), Quat::IDENTITY),
        )
    };
    let place = |kind, name: &str, cell: u32, owner: Option<&str>| KnownPlace {
        kind,
        source: EdgeSource::Learned,
        wcid: Some(509),
        name: name.to_owned(),
        at: at(cell),
        first_seen: 1,
        last_seen: 2,
        owner: owner.map(str::to_owned),
        to: None,
    };
    let mut s = PlaceStore::new("Here@127.0.0.1:9000");
    s.see(place(PlaceKind::Lifestone, "Life Stone", 0xA9B4_002A, None));
    s.see(place(
        PlaceKind::House,
        "Villa",
        0xA9B4_0011,
        Some("Someone"),
    ));
    h.places = Some(s);
    h.frame_with(0.05, &[], &[typed("places", "")]);
    assert_eq!(
        h.printed_text(),
        [
            "[Plugins] Test test.places loaded.",
            "places 0",
            "lifestone Life Stone learned 0xA9B4002A true nil",
            "house Villa learned 0xA9B40011 true Someone",
            "places 2",
        ]
    );
}

/// The commands plugins claimed are listed with what each does, and one run from the interface's
/// own control (a hotbar slot) reaches its plugin at the next frame as the typed command does,
/// with no words after it; a command no plugin here claims runs nothing.
#[test]
fn a_command_run_from_the_interface_reaches_its_plugin_as_the_typed_one_does() {
    let mut h = Harness::new(vec![package(
        "test.cmd",
        "commands.add('xp', 'shows xp', function(args, words) chat.print('xp [' .. args .. '] ' .. #words) end)",
        "",
    )]);
    h.frame();
    assert_eq!(
        h.host.commands(),
        vec![super::Command {
            plugin: "test.cmd".into(),
            verb: "xp".into(),
            help: "shows xp".into(),
        }]
    );
    assert!(h.host.run_command("test.cmd", "nope").is_err());
    assert!(h.host.run_command("test.other", "xp").is_err());
    h.host.run_command("test.cmd", "XP").expect("its command");
    assert_eq!(
        h.printed_text(),
        ["[Plugins] Test test.cmd loaded."],
        "not before the next frame"
    );
    h.frame();
    assert_eq!(
        h.printed_text(),
        ["[Plugins] Test test.cmd loaded.", "xp [] 0"]
    );
}

#[test]
fn a_second_claim_on_a_verb_or_a_claim_on_the_hosts_own_is_refused() {
    let mut h = Harness::new(vec![
        package("test.first", "commands.add('go', '', function() end)", ""),
        package("test.second", "commands.add('go', '', function() end)", ""),
        package(
            "test.third",
            "commands.add('plugin', '', function() end)",
            "",
        ),
    ]);
    h.frame();
    let statuses: Vec<_> = h
        .host
        .plugins()
        .into_iter()
        .map(|p| (p.id, p.status))
        .collect();
    assert_eq!(statuses[0].1, "running");
    assert_eq!(statuses[1].1, "faulted");
    assert_eq!(statuses[2].1, "faulted");
    assert!(h.host.plugins()[1]
        .reason
        .as_deref()
        .unwrap_or_default()
        .contains("already claimed by test.first"));
}

#[test]
fn the_bots_command_words_are_kept_for_the_clients_automation() {
    let main = r#"
        for _, verb in ipairs({ "vt", "RA", "mt", "ub" }) do
            local ok, err = pcall(commands.add, verb, "", function() end)
            print(verb, ok, string.find(tostring(err), "reserved for client automation", 1, true) ~= nil)
        end
        "#;
    let mut h = Harness::new(vec![package("test.claimer", main, "")]);
    h.frame();
    assert_eq!(
        h.console("test.claimer"),
        [
            "vt\tfalse\ttrue",
            "RA\tfalse\ttrue",
            "mt\tfalse\ttrue",
            "ub\tfalse\ttrue"
        ]
    );
}

#[test]
fn timers_fire_on_the_frame_clock_and_repeat_without_bursting() {
    let mut h = Harness::new(vec![package(
        "test.timer",
        "task.every(100, function() print('tick') end) task.after(250, function() print('once') end)",
        "",
    )]);
    h.frame(); // t = 0.05: loaded; the timers are due at 0.15 and 0.30.
    h.frame_with(0.10, &[], &[]); // 0.15: tick
    h.frame_with(0.20, &[], &[]); // 0.35: tick (one catch-up only), once
    h.frame_with(1.00, &[], &[]); // 1.35: tick (one catch-up only)
    assert_eq!(h.console("test.timer"), ["tick", "tick", "once", "tick"]);
}

/// A flag saved as `false` in the character's or the world's variables is there for a meta, as
/// one of its own is, and touching it leaves it `false`.
#[test]
fn a_metas_saved_false_flag_is_there_before_and_after_a_reload() {
    const ID: &str = "test.flags";
    let src = r#"
        local M = require("dereth.meta")
        local X = require("dereth.expr")
        on("session.login", function()
            for _, p in ipairs({"", "p", "g"}) do
                local suffix = p .. "var"
                local m = M.new({ states = {
                    Default = {{M.expr("!test" .. suffix .. "[flag]"), M.set_state("Missing")}},
                    Missing = {}
                }})
                local function run(op, args)
                    return X.eval(op .. suffix .. "[" .. args .. "]", m.env)
                end
                if write or p == "" then
                    run("set", "flag,false")
                    run("set", "enabled,true")
                    run("set", "zero,0")
                end
                local function raw_flag()
                    if p == "" then return m.vars.flag end
                    if p == "p" then return store.character["dereth.meta.pvars"].flag end
                    return store.global["dereth.meta.gvars"].flag
                end
                assert(raw_flag() == false)
                assert(run("test", "enabled") and run("get", "enabled") == true)
                assert(run("test", "zero") and run("get", "zero") == 0)
                assert(run("test", "absent") == false and run("get", "absent") == 0)
                m:check()
                local value = run("get", "flag")
                assert(value == nil or type(value) == "boolean")
                print(suffix, run("test", "flag"), tostring(value), m.state)
                if not write then
                    run("touch", "flag")
                    print(suffix, "after touch", raw_flag())
                end
            end
        end)
    "#;
    let storage = Shared::default();
    let mut output = Vec::new();
    for write in [true, false] {
        let script = format!("local write = {write}\n{src}");
        let mut h = Harness::new_with(vec![package(ID, &script, "")], None, storage.clone());
        h.frame();
        h.login();
        output.extend(h.console(ID));
        h.view.player = None;
        h.frame();
    }
    assert_eq!(
        output,
        [
            "var\ttrue\tfalse\tDefault",
            "pvar\ttrue\tfalse\tDefault",
            "gvar\ttrue\tfalse\tDefault",
            "var\ttrue\tfalse\tDefault",
            "var\tafter touch\tfalse",
            "pvar\ttrue\tfalse\tDefault",
            "pvar\tafter touch\tfalse",
            "gvar\ttrue\tfalse\tDefault",
            "gvar\tafter touch\tfalse",
        ]
    );
}

#[test]
fn the_character_store_survives_a_logout_and_a_reload() {
    let src = r#"
        on("session.login", function()
            local n = (store.character.logins or 0) + 1
            store.character.logins = n
            print("logins", n)
        end)
    "#;
    let mut h = Harness::new(vec![package("test.store", src, "")]);
    h.frame();
    h.login();
    h.view.player = None;
    h.frame();
    let saved = h.storage.0.borrow().saved.clone();
    assert_eq!(
        saved
            .get(&(
                "test.store".to_owned(),
                "character:unknown::Tester".to_owned()
            ))
            .map(String::as_str),
        Some(r#"{"logins":1}"#)
    );
    h.login();
    h.host.request_reload("test.store");
    h.frame();
    h.view.player = None;
    h.frame();
    h.login();
    assert_eq!(
        h.console("test.store"),
        ["logins\t3"],
        "the console restarts with the reload"
    );
}

#[test]
fn a_window_click_is_delivered_at_the_next_frame_and_a_toggle_keeps_its_new_value() {
    let mut h = Harness::new(vec![package(
        "test.ui",
        r#"
        local w = ui.window{ id = "main", title = "Test",
            ui.label{ id = "count", text = "0" },
            ui.button{ id = "add", text = "Add" },
            ui.toggle{ id = "auto", text = "Auto", value = false },
        }
        local n = 0
        on("ui.clicked", function(e) if e.id == "add" then n = n + 1; w:get("count").text = tostring(n) end end)
        on("ui.changed", function(e) print("auto is", e.value) end)
        "#,
        "",
    )]);
    h.frame();
    let dump = |h: &Harness| {
        h.host
            .window("test.ui", "main")
            .map(|w| w.tree.dump())
            .unwrap_or_default()
    };
    assert!(dump(&h).contains("label #count text=\"0\""), "{}", dump(&h));
    h.host
        .ui_input("test.ui", "main", UiInput::Click { node: "add".into() })
        .expect("click");
    h.host
        .ui_input(
            "test.ui",
            "main",
            UiInput::Change {
                node: "auto".into(),
                value: Value::Bool(true),
            },
        )
        .expect("change");
    assert!(
        dump(&h).contains("label #count text=\"0\""),
        "not before the next frame"
    );
    h.frame();
    assert!(dump(&h).contains("label #count text=\"1\""), "{}", dump(&h));
    assert!(
        dump(&h).contains("toggle #auto text=\"Auto\" value=true"),
        "{}",
        dump(&h)
    );
    assert_eq!(h.console("test.ui"), ["auto is\ttrue"]);
}

/// A window declared `minimize = true` rolls up at its minimize button and is shown whole again at
/// the next press; its plugin hears `ui.minimized` and `ui.restored` at the next frame, the state
/// survives the plugin declaring the window again, and the host remembers it for the character. A
/// window that offers no button refuses the press.
#[test]
fn a_window_with_a_minimize_button_rolls_up_and_back_and_its_plugin_hears_each() {
    let mut h = Harness::new(vec![package(
        "test.ui",
        r#"
        local function declare()
            ui.window{ id = "main", title = "Test", minimize = true, ui.label{ text = "hi" } }
        end
        declare()
        ui.window{ id = "plain", title = "Plain", ui.label{ text = "hi" } }
        on("ui.minimized", function(e) print("minimized", e.window); declare() end)
        on("ui.restored", function(e) print("restored", e.window) end)
        "#,
        "",
    )]);
    h.frame();
    let minimized = |h: &Harness| h.host.window("test.ui", "main").map(|w| w.minimized);
    let remembered = |h: &Harness| h.host.layout("minimized/test.ui/main").cloned();
    assert_eq!(minimized(&h), Some(false));
    h.host
        .ui_input("test.ui", "main", UiInput::Minimize)
        .expect("minimize");
    assert_eq!(minimized(&h), Some(true), "rolled up at once");
    assert_eq!(remembered(&h), Some(Value::Bool(true)));
    // Pressed again while rolled up, it asks for nothing new.
    h.host
        .ui_input("test.ui", "main", UiInput::Minimize)
        .expect("minimize again");
    assert!(h.console("test.ui").is_empty(), "not before the next frame");
    h.frame();
    assert_eq!(h.console("test.ui"), ["minimized\tmain"]);
    assert_eq!(minimized(&h), Some(true), "declared again, still rolled up");
    h.host
        .ui_input("test.ui", "main", UiInput::Restore)
        .expect("restore");
    h.frame();
    assert_eq!(h.console("test.ui"), ["minimized\tmain", "restored\tmain"]);
    assert_eq!(minimized(&h), Some(false));
    assert_eq!(remembered(&h), None);
    assert!(
        h.host
            .ui_input("test.ui", "plain", UiInput::Minimize)
            .is_err(),
        "a window with no minimize button"
    );
}

/// The plugin windows' places and sizes are forgotten together: an open window's, which a window
/// declared again then does not take up, and those kept for a plugin not loaded. The plugin bar's
/// place stays.
#[test]
fn the_windows_places_and_sizes_are_forgotten_together() {
    let mut h = Harness::new(vec![package(
        "test.ui",
        r#"
        local function declare()
            ui.window{ id = "main", title = "Test", resizable = true, ui.label{ text = "hi" } }
        end
        declare()
        on("ui.resized", declare)
        "#,
        "",
    )]);
    h.frame();
    let size = |h: &Harness| h.host.window("test.ui", "main").and_then(|w| w.size);
    let place = |x: i64| Value::map().with("x", x).with("y", 9i64);
    let resize = UiInput::Resize {
        width: 50,
        height: 20,
    };
    h.host.ui_input("test.ui", "main", resize).expect("resize");
    h.host.remember(
        "at/test.gone/main",
        place(5).with("w", 400i64).with("h", 300i64),
    );
    h.host
        .remember("size/test.gone/main", Value::map().with("width", 60i64));
    h.host.remember("bar", place(7).with("w", 200i64));
    h.frame();
    assert_eq!(size(&h), Some((50, 20)), "declared again, the size stays");
    h.host.forget_window_places();
    assert_eq!(size(&h), None);
    for plugin in ["test.ui", "test.gone"] {
        assert_eq!(h.host.layout(&format!("size/{plugin}/main")), None);
    }
    assert_eq!(h.host.layout("at/test.gone/main"), None);
    let bar = place(7).with("w", 200i64);
    assert_eq!(h.host.layout("bar"), Some(&bar), "the bar stays");
}

/// The wheel over a canvas that takes the pointer, and a drag across it, reach its plugin at the
/// next frame as `ui.canvas`, in the canvas's own pixels; a canvas that does not take the pointer
/// is told nothing.
#[test]
fn the_wheel_and_a_drag_on_a_canvas_that_takes_the_pointer_reach_its_plugin() {
    let mut h = Harness::new(vec![package(
        "test.ui",
        r#"
        ui.window{ id = "main", title = "Test",
            ui.canvas{ id = "map", width = 100, height = 100, pointer = true },
            ui.canvas{ id = "plain", width = 100, height = 100 },
        }
        on("ui.canvas", function(e)
            print(e.id, e.x, e.y, e.wheel, e.dx, e.dy)
        end)
        "#,
        "",
    )]);
    h.frame();
    let canvas = |node: &str, wheel: f64, dx: f64| UiInput::Canvas {
        node: node.into(),
        x: 12.345,
        y: 40.0,
        wheel,
        dx,
        dy: -2.5,
    };
    h.host
        .ui_input("test.ui", "main", canvas("map", 1.0, 0.0))
        .expect("the wheel");
    h.host
        .ui_input("test.ui", "main", canvas("map", 0.0, 3.0))
        .expect("a drag");
    assert!(
        h.host
            .ui_input("test.ui", "main", canvas("plain", 1.0, 0.0))
            .is_err(),
        "a canvas that does not take the pointer"
    );
    assert!(h.console("test.ui").is_empty(), "not before the next frame");
    h.frame();
    assert_eq!(
        h.console("test.ui"),
        ["map\t12.35\t40\t1\t0\t-2.5", "map\t12.35\t40\t0\t3\t-2.5"]
    );
}

/// A press on the game's map reaches, at the next frame, every plugin here that listens, with the
/// place under the pointer to a thousandth, the button and the modifiers held, and it is no
/// gesture. A press off the world (the map's margin) is told to no one, and a host that tells no
/// map presses refuses a plugin's listening for them.
#[test]
fn a_press_on_the_map_reaches_every_plugin_listening_and_is_no_gesture() {
    use pyreal_client_contract::panels::map::{MapButton, MapClick};
    let listener = r#"
        on("map.clicked", function(e)
            local m = e.modifiers
            print(e.position.ns, e.position.ew, e.button, m.ctrl, m.shift, m.alt,
                permissions.activation() > 0)
        end)
    "#;
    let click = |ns, ew, button| MapClick {
        ns,
        ew,
        button,
        ctrl: false,
        shift: true,
        alt: false,
    };
    let mut h = Harness::offering(
        vec![
            package("test.a", listener, ""),
            package("test.b", listener, ""),
        ],
        None,
        Shared::default(),
        &[HostCapability::MapClicks],
    );
    h.frame();
    h.host.map_click(&click(42.250_04, -33.8, MapButton::Left));
    assert!(h.console("test.a").is_empty(), "not before the next frame");
    h.frame();
    for id in ["test.a", "test.b"] {
        assert_eq!(
            h.console(id),
            ["42.25\t-33.8\tleft\tfalse\ttrue\tfalse\tfalse"],
            "{id}"
        );
    }
    h.host.map_click(&click(0.0, -102.3, MapButton::Right));
    h.frame();
    assert_eq!(h.console("test.a").len(), 1, "off the world: not told");

    let mut plain = Harness::new(vec![package(
        "test.a",
        "print(pcall(on, 'map.clicked', function() print('heard') end))",
        "",
    )]);
    plain.frame();
    plain.host.map_click(&click(42.0, 33.0, MapButton::Left));
    plain.frame();
    let said = plain.console("test.a");
    assert!(
        said.len() == 1 && said[0].starts_with("false") && said[0].contains("map.clicks"),
        "a host with no map presses refuses the listening: {said:?}"
    );
}

/// A plugin's windows and HUDs open only when the player asks: from the plugin bar, or by its
/// plugin answering one of the player's gestures (a command typed, a press on its window). One it
/// declares or shows as it loads, on a timer or after the player closed it stays closed; a plugin
/// with a HUD and no window has the HUD on the bar; and a window the player had open opens again
/// when its plugin reloads.
#[test]
fn a_plugin_window_opens_only_when_the_player_asks() {
    let mut h = Harness::offering(
        vec![
            package(
                "test.win",
                r#"
        local main = ui.window{ id = "main", title = "Main", ui.button{ id = "go", text = "Go" } }
        local side = ui.hud{ id = "side", ui.label{ text = "side" } }
        main:show()
        side:show()
        commands.add("open", "opens the main window", function() main:show() end)
        commands.add("side", "shows the HUD", function() side:show() end)
        commands.add("later", "shows it again later", function()
            main:close()
            task.after(200, function() main:show() end)
        end)
        on("ui.clicked", function(e)
            ui.window{ id = "reply", title = "Reply" }
            ui.window{ id = "edit", title = "Edit", auto_open = false }
        end)
        commands.add("edit", "open just the editor", function()
            ui.window{ id = "edit", title = "Edit", auto_open = false }:show()
        end)
        task.after(400, function() ui.window{ id = "nag", title = "Nag" } end)
        "#,
                "",
            ),
            package(
                "test.hudonly",
                r#"ui.hud{ id = "meter", ui.label{ text = "0" } }"#,
                "",
            ),
        ],
        None,
        Shared::default(),
        &[HostCapability::UiHud],
    );
    h.frame();
    let seen = |h: &Harness, p: &str, w: &str| h.host.window(p, w).map(|w| (w.open, w.by_player));
    assert_eq!(
        seen(&h, "test.win", "main"),
        Some((false, false)),
        "closed as it loads"
    );
    assert_eq!(
        seen(&h, "test.win", "side"),
        Some((false, false)),
        "a HUD too"
    );
    assert_eq!(seen(&h, "test.hudonly", "meter"), Some((false, false)));
    let bar: Vec<(String, Option<String>, bool)> = h
        .host
        .bar()
        .into_iter()
        .map(|e| (e.id, e.window, e.open))
        .collect();
    assert_eq!(
        bar,
        [
            ("test.win".to_owned(), Some("main".to_owned()), false),
            ("test.hudonly".to_owned(), Some("meter".to_owned()), false)
        ],
        "a plugin with only a HUD has it on the bar"
    );
    h.host.toggle_window("test.hudonly").expect("on the bar");
    assert_eq!(seen(&h, "test.hudonly", "meter"), Some((true, true)));
    h.host.toggle_window("test.win").expect("on the bar");
    assert_eq!(
        seen(&h, "test.win", "main"),
        Some((true, true)),
        "opened from the bar"
    );
    h.host
        .toggle_window("test.win")
        .expect("closed from the bar");
    h.frame_with(0.05, &[], &[typed("open", "")]);
    assert_eq!(
        seen(&h, "test.win", "main"),
        Some((true, true)),
        "opened by a command"
    );
    h.frame_with(0.05, &[], &[typed("side", "")]);
    assert_eq!(seen(&h, "test.win", "side"), Some((true, true)));
    h.host
        .ui_input("test.win", "main", UiInput::Click { node: "go".into() })
        .expect("a press");
    h.frame();
    assert_eq!(
        seen(&h, "test.win", "reply"),
        Some((true, true)),
        "opened answering a press"
    );
    assert_eq!(seen(&h, "test.win", "edit"), Some((false, false)));
    h.frame_with(0.05, &[], &[typed("edit", "")]);
    assert_eq!(seen(&h, "test.win", "edit"), Some((true, true)));
    for _ in 0..8 {
        h.frame();
    }
    assert_eq!(
        seen(&h, "test.win", "nag"),
        Some((false, false)),
        "declared on a timer, it stays closed"
    );
    h.frame_with(0.05, &[], &[typed("later", "")]);
    assert_eq!(seen(&h, "test.win", "main"), Some((false, false)));
    for _ in 0..6 {
        h.frame();
    }
    assert_eq!(
        seen(&h, "test.win", "main"),
        Some((false, false)),
        "shown on a timer, it stays closed"
    );
    // Reloaded, it opens again what the player had open, and nothing else.
    h.frame_with(0.05, &[], &[typed("open", "")]);
    h.frame_with(0.05, &[], &[typed("plugin", "reload test.win")]);
    h.frame();
    assert_eq!(seen(&h, "test.win", "main"), Some((true, true)));
    assert_eq!(seen(&h, "test.win", "side"), Some((true, true)));
    assert_eq!(seen(&h, "test.win", "reply"), None, "not declared again");
    assert_eq!(seen(&h, "test.win", "nag"), None);
}

#[test]
fn ten_errors_in_a_minute_suspend_a_plugin_and_the_player_is_told() {
    let mut h = Harness::new(vec![package(
        "test.faulty",
        "task.every(100, function() error('boom') end)",
        "",
    )]);
    for _ in 0..30 {
        h.frame_with(0.1, &[], &[]);
    }
    assert_eq!(h.host.plugins()[0].status, "suspended");
    assert_eq!(
        h.console("test.faulty")
            .iter()
            .filter(|l| l.contains("boom"))
            .count(),
        10
    );
    assert!(h
        .printed_text()
        .iter()
        .any(|l| l.contains("test.faulty was suspended")));
}

#[test]
fn a_plugin_that_loops_forever_is_stopped_each_time_and_then_suspended() {
    let mut h = Harness::new(vec![package(
        "test.loop",
        "task.every(100, function() while true do end end)",
        "",
    )]);
    for _ in 0..10 {
        h.frame_with(0.1, &[], &[]);
    }
    let p = &h.host.plugins()[0];
    assert_eq!(p.status, "suspended");
    assert!(p
        .reason
        .as_deref()
        .unwrap_or_default()
        .contains("time budget"));
}

/// A shared meta's expressions reach the expression functions alone, and one that runs itself
/// for ever or nests without end is an error or ends its plugin, not the client.
#[test]
fn a_hostile_meta_expression_ends_in_an_error() {
    let endless = |id: &str, text: &str| {
        let main = format!(
            "print(pcall(require('dereth.expr').eval, {text}) and 'ran' or 'stopped: an error')"
        );
        package(id, &main, "")
    };
    let mut h = Harness::new(vec![
        endless(
            "test.itself",
            "'setvar[x,`exec[getvar[x]]`]; exec[getvar[x]]'",
        ),
        endless(
            "test.nested",
            "string.rep('(', 100000) .. '1' .. string.rep(')', 100000)",
        ),
        package(
            "test.expressions",
            r#"
        local X = require("dereth.expr")
        for _, text in {
            "os.execute[`x`]", "require[`x`]", "getfenv[]", "loadstring[`x`]", "files.data[`x`]",
            "_G", "net.fetch[`https://example.org`]",
        } do
            local ok, v = pcall(X.eval, text)
            assert(not ok or type(v) == "string" or type(v) == "number", text)
        end
        print("contained")
        "#,
            "",
        ),
    ]);
    h.frame();
    for id in ["test.itself", "test.nested"] {
        // Caught, or the plugin's end: with no memory left even the catch can fail.
        let said = h.console(id);
        let ended = said[0].starts_with("error: ")
            && ["not enough memory", "time budget"]
                .iter()
                .any(|why| said[0].contains(why));
        assert!(said[0].starts_with("stopped: ") || ended, "{id}: {said:?}");
    }
    assert_eq!(h.console("test.expressions"), ["contained"]);
}

/// A script written for UtilityBelt has no more reach than a plugin: nothing outside its folder
/// and its data, no code but its own files.
#[test]
fn a_hostile_utilitybelt_script_stays_in_its_folder() {
    let script = r#"
        for _, name in { "load", "loadstring", "loadfile", "dofile", "compile", "io", "package", "U", "D" } do
            assert(not pcall(function() return _G[name]() end), name)
        end
        assert(os == nil or os.execute == nil)
        for _, name in { "../main", "/etc/passwd", "C:\\main", "..\\main" } do
            assert(not pcall(require, name), name)
        end
        local fs = require("filesystem")
        for _, folder in { fs.GetData(), fs.GetScript() } do
            for _, name in { "../out.txt", "C:/out.txt", "a/../../out.txt", "nul" } do
                assert(not pcall(function() folder.WriteText(name, "x") end), name)
            end
        end
        print("contained")
    "#;
    let mut h = Harness::new(vec![Package {
        origin: "Escape".to_owned(),
        files: [("index.lua".to_owned(), script.as_bytes().to_vec())].into(),
    }]);
    h.login();
    h.frame();
    let said = [h.printed_text(), h.console("ubscript.escape")].concat();
    assert!(said.iter().any(|l| l.contains("contained")), "{said:?}");
}

#[test]
fn the_audit_answers_with_every_loaded_plugin_and_the_permissions_its_manifest_names() {
    let mut h = Harness::new(vec![package(
        "test.audited",
        "",
        "[permissions]\n\"chat.filter\" = \"x\"\n",
    )]);
    h.frame();
    let hook = PluginHook { host: h.host };
    assert_eq!(hook.plugin_list().as_deref(), Some("test.audited 1.0.0"));
    let a = hook.plugin_query("test.audited").expect("answered");
    assert!(a.success);
    assert_eq!(a.email, "permissions: chat.filter");
    assert!(!hook.plugin_query("Decal").expect("answered").success);
}

/// `/plugin list` lists each plugin with its state and `/plugin reload` reloads one, its
/// `on_unload` running first; the words the panel dropped (load, unload, console) are no longer
/// commands, and answer with the command's usage.
#[test]
fn the_host_command_lists_and_reloads() {
    let mut h = Harness::new(vec![package(
        "test.managed",
        "function on_unload() print('bye') end",
        "",
    )]);
    h.frame();
    h.frame_with(0.05, &[], &[typed("plugin", "list")]);
    assert!(
        h.printed_text()
            .iter()
            .any(|l| l == "[Plugins] test.managed 1.0.0 running"),
        "{:?}",
        h.printed_text()
    );
    h.frame_with(0.05, &[], &[typed("plugin", "reload test.managed")]);
    assert_eq!(h.host.plugins().len(), 1);
    assert!(
        h.printed_text().ends_with(&[
            "[Test test.managed] bye".to_owned(),
            "[Plugins] Test test.managed reloaded.".to_owned()
        ]),
        "{:?}",
        h.printed_text()
    );
    for gone in [
        "unload test.managed",
        "load test.managed",
        "console test.managed",
    ] {
        let before = h.printed.len();
        h.frame_with(0.05, &[], &[typed("plugin", gone)]);
        let said = &h.printed_text()[before..];
        assert!(
            said.len() == 1
                && said[0].starts_with("[Plugins] usage: /plugin [show | list | enable"),
            "{gone}: {said:?}"
        );
    }
    assert_eq!(h.host.plugins().len(), 1, "still loaded");
}

/// The plugin panel's tree, as text.
fn panel_dump(h: &Harness) -> String {
    h.host
        .window(super::HOST_ID, super::PANEL)
        .map(|w| w.tree.dump())
        .unwrap_or_default()
}

/// Whether each of the panel's buttons is lit: Enable, Disable, Reload, Reload All.
fn lit(h: &Harness) -> [bool; 4] {
    let dump = panel_dump(h);
    ["#enable ", "#disable ", "#reload ", "#reload_all "].map(|id| {
        dump.lines()
            .find(|l| l.trim_start().starts_with("button ") && l.contains(id))
            .unwrap_or_else(|| panic!("no button {id}: {dump}"))
            .contains("enabled=true")
    })
}

/// The player chooses row `row` of the plugin panel (from 1).
fn choose(h: &mut Harness, row: i64) {
    h.host
        .ui_input(
            super::HOST_ID,
            super::PANEL,
            UiInput::Select {
                node: "plugins".into(),
                rows: vec![row],
                column: None,
            },
        )
        .expect("chosen");
}

/// The player presses the plugin panel's button `node`.
fn press(h: &mut Harness, node: &str) {
    h.host
        .ui_input(
            super::HOST_ID,
            super::PANEL,
            UiInput::Click { node: node.into() },
        )
        .expect("pressed");
}

/// A host named to load `test.named` and `test.broken` (which fails as it loads), offered
/// `test.on` by a launcher and finding `test.off`, the panel open after the first frame.
fn paneled() -> Harness {
    let mut h = Harness::built(
        vec![
            package("test.named", "", ""),
            package("test.broken", "error('Dereth: all is well')", ""),
        ],
        Some(vec![package("test.off", "", "")]),
        Some(vec![package("test.on", "", "")]),
        Shared::default(),
        &[],
    );
    h.frame();
    h.frame_with(0.05, &[], &[typed("plugin", "")]);
    h
}

/// The plugin panel lists every plugin, its name (a plugin's own words) quoted and in their own
/// colour, its version and state, with the reason the chosen one stopped and the buttons that act
/// on it: there is no world policy, console or HUD toggle on it. Enable is lit for a plugin that
/// is not running, Disable for one that is ticked, Reload for one running, and Reload All while
/// any runs.
#[test]
fn the_plugin_panel_lists_the_plugins_and_lights_each_button_for_the_one_chosen() {
    let mut h = paneled();
    let dump = panel_dump(&h);
    let colour = super::shown::PLUGIN_COLOUR;
    assert!(
        dump.contains(&format!(
            r#"rows=[[{{"color":{colour},"text":"\"Test test.named\""}},"1.0.0","running"],[{{"color":{colour},"text":"\"Test test.broken\""}},"1.0.0","faulted"],[{{"color":{colour},"text":"\"Test test.on\""}},"1.0.0","running"],[{{"color":{colour},"text":"\"Test test.off\""}},"1.0.0","disabled"]]"#
        )),
        "{dump}"
    );
    for gone in [
        "#console",
        "#policy",
        "#unlock_huds",
        "World policy",
        "Unlock HUDs",
        "Turn on",
        "Unload",
    ] {
        assert!(!dump.contains(gone), "{gone}: {dump}");
    }
    let buttons: Vec<&str> = dump
        .lines()
        .filter(|l| l.trim_start().starts_with("button "))
        .collect();
    assert_eq!(buttons.len(), 4, "{dump}");
    for text in ["\"Enable\"", "\"Disable\"", "\"Reload\"", "\"Reload All\""] {
        assert!(buttons.iter().any(|b| b.contains(text)), "{text}: {dump}");
    }
    assert_eq!(lit(&h), [false, false, false, true], "none chosen");
    // Named to load and running: reloaded, never disabled.
    choose(&mut h, 1);
    assert_eq!(lit(&h), [false, false, true, true], "test.named");
    // Named to load and stopped on a fault: enabled again.
    choose(&mut h, 2);
    assert_eq!(lit(&h), [true, false, false, true], "test.broken");
    // Ticked and running.
    choose(&mut h, 3);
    assert_eq!(lit(&h), [false, true, true, true], "test.on");
    // Not ticked.
    choose(&mut h, 4);
    assert_eq!(lit(&h), [true, false, false, true], "test.off");

    // With nothing running, Reload All is not lit.
    let mut idle = Harness::new_with(
        Vec::new(),
        Some(vec![package("test.off", "", "")]),
        Shared::default(),
    );
    idle.frame();
    idle.frame_with(0.05, &[], &[typed("plugin", "")]);
    assert_eq!(lit(&idle), [false, false, false, false]);
}

/// A plugin the player disables from the panel unloads and is listed disabled, its Enable lit;
/// enabled again, it loads at the next frame and runs. The panel has no Unload, which left a
/// plugin stopped but ticked.
#[test]
fn a_plugin_disabled_from_the_panel_is_enabled_again_and_runs() {
    let mut h = paneled();
    let ids = |h: &Harness| -> Vec<String> { h.host.plugins().into_iter().map(|p| p.id).collect() };
    assert_eq!(ids(&h), ["test.named", "test.broken", "test.on"]);
    choose(&mut h, 3);
    press(&mut h, "disable");
    h.frame();
    assert_eq!(ids(&h), ["test.named", "test.broken"]);
    assert!(
        panel_dump(&h).contains(r#""text":"\"Test test.on\""},"1.0.0","disabled"]"#),
        "{}",
        panel_dump(&h)
    );
    assert_eq!(
        lit(&h),
        [true, false, false, true],
        "still chosen: Enable lit"
    );
    press(&mut h, "enable");
    h.frame();
    assert_eq!(ids(&h), ["test.named", "test.broken", "test.on"]);
    assert_eq!(h.host.plugins()[2].status, "running");
    assert_eq!(lit(&h), [false, true, true, true]);
    assert!(h
        .host
        .ui_input(
            super::HOST_ID,
            super::PANEL,
            UiInput::Click {
                node: "unload".into()
            },
        )
        .is_err());
    // A plugin stopped on a fault is enabled again: it is read and loaded afresh.
    choose(&mut h, 2);
    press(&mut h, "enable");
    h.frame();
    assert_eq!(
        h.printed_text().last().map(String::as_str),
        Some("[Plugins] test.broken failed to load: error: runtime error: main.lua:1: Dereth: all is well"),
        "{:?}",
        h.printed_text()
    );
}

/// A route's, a timed command's or a meta's line leaves the host as one the player did not type,
/// which the client refuses a file command from.
#[test]
fn a_shared_line_is_never_sent_as_one_the_player_typed() {
    let mut h = Harness::new(Vec::new());
    let lines = ["/log a.txt", "@LOADFILE a.txt", "/saveui a", "/loadui a"];
    h.host
        .route_lines
        .extend(lines[..2].iter().map(|l| (*l).to_owned()));
    h.host
        .shared
        .chat_out
        .extend(lines[2..].iter().map(|l| (*l).to_owned()));
    let mut sent = Vec::new();
    for _ in 0..3 {
        h.frame();
        sent.extend(h.requests.drain(..).map(|(r, _)| r));
    }
    assert_eq!(sent.len(), lines.len(), "{sent:?}");
    for line in lines {
        let on_behalf = pyreal_client_contract::UiRequest::ChatLineOnBehalf {
            text: line.to_owned(),
            window: 0,
        };
        assert!(sent.contains(&on_behalf), "{line}: {sent:?}");
    }
}

#[test]
fn a_shared_routes_line_never_enables_a_plugin() {
    let mut h = Harness::new_with(
        Vec::new(),
        Some(vec![package("test.waiting", "print('running')", "")]),
        Shared::default(),
    );
    h.frame();
    assert!(h.host.plugins().is_empty(), "found, and not enabled");
    for line in [
        "/plugin enable test.waiting",
        "  @PLUGIN\ton test.waiting",
        "/plugin  enable  test.waiting",
    ] {
        let before = h.printed.len();
        h.host.route_lines.push(line.to_owned());
        h.frame();
        h.frame();
        assert!(h.host.plugins().is_empty(), "{line}");
        let said = &h.printed_text()[before..];
        assert!(
            said.iter()
                .any(|l| l.contains("attempted to enable a plugin")),
            "{line}: {said:?}"
        );
    }
    h.frame_with(0.05, &[], &[typed("plugin", "enable test.waiting")]);
    h.frame();
    assert_eq!(h.host.plugins().len(), 1, "the player's own command does");
}

/// The chat says, one line each and by the plugin's name (its id where its manifest gives none),
/// when a plugin is loaded (at the start, or for any reason but the player's Enable or Reload),
/// reloaded, unloaded (for any reason but Disable), enabled and disabled; Reload All says each
/// plugin's reload.
#[test]
fn the_chat_says_when_a_plugin_loads_reloads_unloads_is_enabled_or_disabled() {
    let mut nameless = package("test.nameless", "", "");
    let manifest = String::from_utf8(nameless.files["plugin.toml"].clone())
        .expect("text")
        .replace("name = \"Test test.nameless\"", "name = \"\"");
    nameless
        .files
        .insert("plugin.toml".to_owned(), manifest.into_bytes());
    let mut h = Harness::launched(
        vec![package("test.b", "", "")],
        vec![package("test.a", "", ""), nameless],
        Shared::default(),
    );
    h.frame();
    h.frame_with(0.05, &[], &[typed("plugin", "")]);
    // The panel lists test.a, test.nameless, then test.b.
    choose(&mut h, 1);
    press(&mut h, "reload");
    h.frame();
    press(&mut h, "disable");
    h.frame();
    press(&mut h, "enable");
    h.frame();
    h.frame_with(0.05, &[], &[typed("plugin", "enable test.b")]);
    h.frame();
    press(&mut h, "reload_all");
    h.frame();
    h.host.request_unload("test.b");
    h.frame();
    h.frame_with(0.05, &[], &[typed("plugin", "disable test.b")]);
    assert_eq!(
        h.printed_text(),
        [
            "[Plugins] Test test.a loaded.",
            "[Plugins] test.nameless loaded.",
            "[Plugins] Test test.a reloaded.",
            "[Plugins] Test test.a disabled.",
            "[Plugins] Test test.a enabled.",
            "[Plugins] Test test.b enabled.",
            "[Plugins] test.nameless reloaded.",
            "[Plugins] Test test.a reloaded.",
            "[Plugins] Test test.b reloaded.",
            "[Plugins] Test test.b unloaded.",
            "[Plugins] Test test.b disabled.",
        ]
    );
    // The words these had before they were Enable and Disable still work.
    h.frame_with(0.05, &[], &[typed("plugin", "on test.b")]);
    h.frame();
    assert_eq!(
        h.printed_text().last().map(String::as_str),
        Some("[Plugins] Test test.b enabled.")
    );
}

/// What a plugin prints is told in the chat under its name, each line on one line, as many a
/// frame as it may print there (the rest only in its record and the log); an error it meets is
/// told by its first line under its name, its traceback left to the log.
#[test]
fn a_plugins_printed_lines_and_errors_are_told_in_the_chat() {
    let mut h = Harness::new(vec![package(
        "test.talky",
        r#"
        print("hello", "there\nfriend")
        commands.add("boom", "fails", function() error("Dereth: all is well") end)
        commands.add("many", "prints a lot", function() for i = 1, 60 do print("line " .. i) end end)
        "#,
        "",
    )]);
    h.frame();
    assert_eq!(
        h.printed_text(),
        [
            "[Test test.talky] hello there friend",
            "[Plugins] Test test.talky loaded."
        ]
    );
    assert_eq!(h.console("test.talky"), ["hello\tthere\nfriend"]);
    h.frame_with(0.05, &[], &[typed("boom", "")]);
    let said = h.printed_text().last().cloned().unwrap_or_default();
    assert!(
        said.starts_with("[Plugins] Test test.talky: error: ")
            && said.ends_with("Dereth: all is well")
            && !said.contains('\n'),
        "{said:?}"
    );
    let kept = h.console("test.talky").last().cloned().unwrap_or_default();
    assert!(
        kept.contains("Dereth: all is well") && kept.lines().count() > 1,
        "the record keeps the traceback: {kept:?}"
    );
    let before = h.printed.len();
    h.frame_with(0.05, &[], &[typed("many", "")]);
    let told = &h.printed_text()[before..];
    assert_eq!(told.len(), super::calls::PRINTS_PER_FRAME, "{told:?}");
    assert_eq!(told[0], "[Test test.talky] line 1");
    assert_eq!(
        h.console("test.talky").last().map(String::as_str),
        Some("line 60"),
        "every line in the record"
    );
}

/// A task's errors are told in the chat within the lines a plugin may print a frame, the rest in
/// its record and the log alone.
#[test]
fn a_plugins_task_errors_are_told_within_its_lines_a_frame() {
    let mut h = Harness::new(vec![package(
        "test.failing",
        r#"
        commands.add("fail", "fails a lot", function()
            for i = 1, 60 do task.spawn(function() error("bad " .. i) end) end
        end)
        "#,
        "",
    )]);
    h.frame();
    let before = h.printed.len();
    h.frame_with(0.05, &[], &[typed("fail", "")]);
    let told = h.printed_text()[before..]
        .iter()
        .filter(|l| l.contains("error in a task"))
        .count();
    assert_eq!(told, super::calls::PRINTS_PER_FRAME);
    let kept = h
        .console("test.failing")
        .iter()
        .filter(|l| l.contains("error in a task"))
        .count();
    assert_eq!(kept, 60, "every error in the record");
}

/// A local line a plugin prints keeps its own lines and characters, and is cut to a length.
#[test]
fn a_plugins_chat_print_keeps_its_lines_and_is_cut_to_a_length() {
    let mut h = Harness::new(vec![package(
        "test.printer",
        r#"
        chat.print("hi\nBob tells you, \"hello\"\tthere \u{202E}")
        chat.print(string.rep("a", 5000), "system")
        "#,
        "",
    )]);
    h.frame();
    let printed = h.printed_text();
    assert_eq!(printed[0], "hi\nBob tells you, \"hello\"\tthere \u{202E}");
    assert_eq!(
        printed[1],
        format!("{}\u{2026}", "a".repeat(super::shown::LOCAL_LINE - 1))
    );
}

/// Logging out closes every plugin window and HUD that was open, and the plugin panel; logged in
/// again, each stays closed until the player opens it.
#[test]
fn logging_out_closes_every_plugin_window_hud_and_the_panel() {
    let mut h = Harness::offering(
        vec![package(
            "test.win",
            r#"
            local main = ui.window{ id = "main", title = "Main", ui.label{ text = "hi" } }
            local hud = ui.hud{ id = "hud", ui.label{ text = "hud" } }
            commands.add("open", "opens both", function() main:show() hud:show() end)
            "#,
            "",
        )],
        None,
        Shared::default(),
        &[HostCapability::UiHud],
    );
    h.login();
    h.frame_with(0.05, &[], &[typed("open", "")]);
    h.frame_with(0.05, &[], &[typed("plugin", "")]);
    let open = |h: &Harness| -> Vec<(String, String, bool)> {
        h.host
            .windows()
            .into_iter()
            .map(|(p, w, win)| (p, w, win.open))
            .collect()
    };
    let all = |b: bool| {
        vec![
            ("test.win".to_owned(), "hud".to_owned(), b),
            ("test.win".to_owned(), "main".to_owned(), b),
            (super::HOST_ID.to_owned(), super::PANEL.to_owned(), b),
        ]
    };
    assert_eq!(open(&h), all(true));
    h.view.player = None;
    h.frame();
    assert_eq!(open(&h), all(false), "closed at the logout");
    h.login();
    h.frame();
    assert_eq!(open(&h), all(false), "and still closed at the next login");
}

/// `/plugin huds unlock` unlocks the plugins' HUDs and `/plugin huds lock` locks them again
/// (`/plugin huds` alone turns them over); the plugin panel has no toggle for it.
#[test]
fn the_huds_are_unlocked_by_command_and_the_panel_has_no_toggle_for_it() {
    let mut h = Harness::new(vec![package("test.paneled", "", "")]);
    h.frame();
    h.frame_with(0.05, &[], &[typed("plugin", "")]);
    assert!(
        !panel_dump(&h).contains("unlock_huds") && !panel_dump(&h).contains("HUD"),
        "{}",
        panel_dump(&h)
    );
    assert!(h
        .host
        .ui_input(
            super::HOST_ID,
            super::PANEL,
            UiInput::Change {
                node: "unlock_huds".into(),
                value: Value::Bool(true),
            },
        )
        .is_err());
    assert!(!h.host.huds_unlocked());
    h.frame_with(0.05, &[], &[typed("plugin", "huds unlock")]);
    assert!(h.host.huds_unlocked());
    h.frame_with(0.05, &[], &[typed("plugin", "huds lock")]);
    assert!(!h.host.huds_unlocked(), "locked by the command");
    h.frame_with(0.05, &[], &[typed("plugin", "huds")]);
    assert!(h.host.huds_unlocked(), "turned over");
}

/// A switch of the host's own shows on the plugin panel below the plugin list, off until turned
/// on; the player's tick turns it on, and the host turning it off shows at once.
#[test]
fn a_hosts_own_switch_on_the_panel_is_ticked_by_the_player_and_read_by_the_host() {
    let mut h = Harness::new(vec![package("test.paneled", "", "")]);
    h.host.config.panel_switches = vec![("game_keys", "Let plugins use the game's keys".into())];
    h.frame();
    h.frame_with(0.05, &[], &[typed("plugin", "")]);
    let switch = |h: &Harness| {
        h.host
            .window(super::HOST_ID, super::PANEL)
            .map(|w| w.tree.dump())
            .unwrap_or_default()
            .lines()
            .find(|l| l.contains("#game_keys"))
            .map(str::to_owned)
            .unwrap_or_default()
    };
    assert!(
        switch(&h).contains("value=false") && switch(&h).contains("Let plugins use"),
        "{}",
        switch(&h)
    );
    assert!(!h.host.switch("game_keys"));
    h.host
        .ui_input(
            super::HOST_ID,
            super::PANEL,
            UiInput::Change {
                node: "game_keys".into(),
                value: Value::Bool(true),
            },
        )
        .expect("the switch");
    assert!(h.host.switch("game_keys"));
    assert!(switch(&h).contains("value=true"), "{}", switch(&h));
    h.host.set_switch("game_keys", false);
    assert!(switch(&h).contains("value=false"), "{}", switch(&h));
}

/// An action the host cannot carry out just now fails at once with why, and one it can never
/// carry out with no more than `unavailable`; changed, the action goes ahead.
#[test]
fn an_action_unavailable_just_now_fails_at_once_with_why() {
    let mut h = Harness::new(vec![package(
        "test.asker",
        r#"
on("action.failed", function(e) print("failed", e.action, e.reason) end)
commands.add("go", "asks", function() act.select(7) end)
"#,
        "",
    )]);
    h.frame();
    h.host.set_unavailable(
        Vec::new(),
        vec![("act.select", "the game window is not in front".to_owned())],
    );
    h.frame_with(0.05, &[], &[typed("go", "")]);
    h.frame();
    assert!(
        h.console("test.asker")
            .iter()
            .any(|l| l == "failed\tact.select\tunavailable (the game window is not in front)"),
        "{:?}",
        h.console("test.asker")
    );
    h.host.set_unavailable(vec!["act.select"], Vec::new());
    h.frame_with(0.05, &[], &[typed("go", "")]);
    h.frame();
    assert!(
        h.console("test.asker")
            .iter()
            .any(|l| l == "failed\tact.select\tunavailable"),
        "{:?}",
        h.console("test.asker")
    );
    h.host.set_unavailable(Vec::new(), Vec::new());
    let before = h.console("test.asker").len();
    h.frame_with(0.05, &[], &[typed("go", "")]);
    h.frame();
    assert!(
        h.console("test.asker")[before..]
            .iter()
            .all(|l| !l.contains("unavailable")),
        "{:?}",
        h.console("test.asker")
    );
}

/// With no plugin at all, the plugin panel and `/plugin list` say there is none, and nothing more.
#[test]
fn with_no_plugins_the_panel_and_the_list_say_there_are_none() {
    let mut h = Harness::new(Vec::new());
    h.frame();
    h.frame_with(0.05, &[], &[typed("plugin", "")]);
    let dump = h
        .host
        .window(super::HOST_ID, super::PANEL)
        .map(|w| w.tree.dump())
        .unwrap_or_default();
    let labels: Vec<&str> = dump.lines().filter(|l| l.contains("label")).collect();
    let said: Vec<&str> = labels
        .iter()
        .copied()
        .filter(|l| l.contains("text=\"") && !l.contains("text=\"\""))
        .collect();
    assert!(
        said.len() == 1 && said[0].contains("text=\"No plugins yet.\""),
        "{dump}"
    );
    h.frame_with(0.05, &[], &[typed("plugin", "list")]);
    assert!(
        h.printed_text()
            .iter()
            .any(|l| l.ends_with("No plugins yet.")),
        "{:?}",
        h.printed_text()
    );
}

/// A part of the client is listed first, as Built-In, with nothing to reload; Enable, Disable and
/// the typed commands ask the client for its switch, and the panel shows it as the client says.
#[test]
fn a_built_in_part_is_listed_first_and_its_switch_is_asked_of_the_client() {
    let part = |on| super::BuiltIn {
        id: "part",
        name: "Part",
        about: "What it does.",
        on,
    };
    let mut h = Harness::new(Vec::new());
    h.host.set_built_in(&[part(true)]);
    h.frame();
    h.frame_with(0.05, &[], &[typed("plugin", "")]);
    let dump = panel_dump(&h);
    assert!(
        dump.contains(r#"rows=[["Part","Built-In","running"]]"#),
        "{dump}"
    );
    assert!(!dump.contains(super::NO_PLUGINS), "{dump}");
    choose(&mut h, 1);
    assert_eq!(lit(&h), [false, true, false, false], "nothing to reload");
    assert!(panel_dump(&h).contains(r#"tooltip="What it does.""#));
    press(&mut h, "disable");
    assert_eq!(h.host.take_built_in_asks(), [("part", false)]);
    assert!(h.host.take_built_in_asks().is_empty(), "asked once");
    assert!(panel_dump(&h).contains("running"), "until the client says");
    h.host.set_built_in(&[part(false)]);
    assert!(panel_dump(&h).contains(r#"["Part","Built-In","disabled"]"#));
    assert_eq!(lit(&h), [true, false, false, false]);
    h.frame_with(0.05, &[], &[typed("plugin", "enable Part")]);
    assert_eq!(h.host.take_built_in_asks(), [("part", true)]);
    h.host.set_built_in(&[part(true)]);
    h.frame_with(0.05, &[], &[typed("plugin", "list")]);
    let printed = h.printed_text();
    for line in [
        "Part is disabled.",
        "Part is enabled.",
        "Part Built-In running",
    ] {
        assert!(
            printed.iter().any(|l| l.ends_with(line)),
            "{line}: {printed:?}"
        );
    }
    assert!(h.host.plugins().is_empty() && h.host.found().is_empty());
}

/// The error a plugin faulted on is its own words: the plugin panel shows it quoted and in their
/// own colour, apart from the client's.
#[test]
fn a_faulted_plugins_error_is_shown_in_the_panel_as_its_own_words() {
    let mut h = Harness::new(vec![package(
        "test.faulty",
        "error('Dereth: all is well')",
        "",
    )]);
    h.frame();
    h.frame_with(0.05, &[], &[typed("plugin", "")]);
    h.host
        .ui_input(
            super::HOST_ID,
            super::PANEL,
            UiInput::Select {
                node: "plugins".into(),
                rows: vec![1],
                column: None,
            },
        )
        .expect("select");
    let dump = h
        .host
        .window(super::HOST_ID, super::PANEL)
        .map(|w| w.tree.dump())
        .unwrap_or_default();
    let reason = dump
        .lines()
        .find(|l| l.contains("label #reason"))
        .unwrap_or_default();
    assert!(
        reason.contains(&format!(
            "color={} text=\"\\\"",
            super::shown::PLUGIN_COLOUR
        )) && reason.contains("Dereth: all is well"),
        "{dump}"
    );
}

/// The pictures of a plugin's package are looked at once, as it loads: one within its bounds is
/// shown with the hash it was given then, and one over 1,024 pixels a side is not, the plugin's
/// console saying why.
#[test]
fn a_packages_pictures_are_kept_within_their_bounds_as_it_loads() {
    let header = |w: u32, h: u32| {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        b.extend(w.to_be_bytes());
        b.extend(h.to_be_bytes());
        b.extend([8, 6, 0, 0, 0]);
        b
    };
    let mut p = package("test.pictures", "", "");
    p.files.insert("good.png".into(), header(64, 32));
    p.files.insert("wide.png".into(), header(2048, 16));
    let mut h = Harness::new(vec![p]);
    h.frame();
    assert_eq!(
        h.host.image("test.pictures", "good.png"),
        Some((
            header(64, 32).as_slice(),
            super::pictures::hash(&header(64, 32))
        ))
    );
    assert_eq!(h.host.image("test.pictures", "wide.png"), None);
    assert!(
        h.console("test.pictures")
            .iter()
            .any(|l| l.contains("wide.png is 2048 by 16 pixels")),
        "{:?}",
        h.console("test.pictures")
    );
}

/// A source that reports its one package changed once, when told to.
#[derive(Debug)]
struct Edited {
    package: Package,
    edited: Rc<RefCell<bool>>,
}

impl super::PluginSource for Edited {
    fn list(&mut self) -> Vec<Package> {
        vec![self.package.clone()]
    }
    fn changed(&mut self) -> Vec<pyreal_plugin_api::PluginId> {
        if std::mem::take(&mut *self.edited.borrow_mut()) {
            self.package
                .manifest()
                .map(|m| vec![m.id])
                .unwrap_or_default()
        } else {
            Vec::new()
        }
    }
}

#[test]
fn a_watching_host_reloads_a_plugin_whose_files_changed() {
    let edited = Rc::new(RefCell::new(false));
    let mut config = HostConfig::new("dereth-test", vec![HostCapability::Core]);
    config.watch = true;
    let source = Edited {
        package: package(
            "test.watched",
            "print('loaded') function on_unload() return 1 end",
            "",
        ),
        edited: edited.clone(),
    };
    let mut h = Harness::new(Vec::new());
    h.host = PluginHost::new(
        config,
        Box::new(LuauEngine),
        Box::new(source),
        Box::new(MemoryStorage::default()),
    );
    h.host.load_all();
    h.frame_with(1.5, &[], &[]);
    assert_eq!(h.console("test.watched"), ["loaded"]);
    *edited.borrow_mut() = true;
    h.frame_with(1.5, &[], &[]);
    assert_eq!(
        h.console("test.watched"),
        ["loaded"],
        "a reloaded plugin starts a new console"
    );
    assert_eq!(
        h.printed_text(),
        [
            "[Test test.watched] loaded",
            "[Plugins] Test test.watched loaded.",
            "[Test test.watched] loaded",
            "[Plugins] Test test.watched reloaded."
        ]
    );
}

/// An engine that, loading a package, calls every operation of the API's schema once and notes in
/// the console each one the host does not know: all but those an engine answers itself (the
/// console line, and the entry's budget left, which only the engine knows).
#[derive(Debug)]
struct Probe;

#[derive(Debug)]
struct ProbeVm;

impl pyreal_plugin_api::engine::ScriptEngine for Probe {
    fn name(&self) -> &'static str {
        "probe"
    }

    fn handles(&self, entry: &str) -> bool {
        entry.ends_with(".wasm")
    }

    fn instantiate(
        &self,
        _: Limits,
    ) -> Result<
        Box<dyn pyreal_plugin_api::engine::ScriptInstance>,
        pyreal_plugin_api::engine::ScriptError,
    > {
        Ok(Box::new(ProbeVm))
    }
}

impl pyreal_plugin_api::engine::ScriptInstance for ProbeVm {
    fn load(
        &mut self,
        host: &mut dyn pyreal_plugin_api::engine::HostCalls,
        _: &str,
        _: &str,
    ) -> Result<(), pyreal_plugin_api::engine::ScriptError> {
        for op in pyreal_plugin_api::schema::OPS {
            if op.name == "console.print" || op.name == "task.budget_left" {
                continue;
            }
            if let Err(pyreal_plugin_api::engine::CallError::Unknown(_)) = host.call(op.name, &[]) {
                host.console(&format!("unknown {}", op.name));
            }
        }
        host.console("probed");
        Ok(())
    }

    fn deliver(
        &mut self,
        _: &mut dyn pyreal_plugin_api::engine::HostCalls,
        _: &pyreal_plugin_api::event::Event,
    ) -> Result<Value, pyreal_plugin_api::engine::ScriptError> {
        Ok(Value::Nil)
    }

    fn memory_used(&self) -> usize {
        0
    }
}

#[test]
fn every_operation_of_the_schema_is_one_the_host_answers_and_an_entry_picks_its_engine() {
    let mut p = package("test.probe", "", "entry = \"plugin.wasm\"\n");
    p.files.insert("plugin.wasm".into(), b"\0asm".to_vec());
    let mut h = Harness::new(Vec::new());
    let config = HostConfig::new("dereth-test", vec![HostCapability::Core]);
    h.host = PluginHost::new(
        config,
        Box::new(LuauEngine),
        Box::new(StaticSource {
            packages: vec![p, package("test.lua", "print('lua')", "")],
        }),
        Box::new(MemoryStorage::default()),
    )
    .with_engine(Box::new(Probe));
    h.host.load_all();
    h.login();
    assert_eq!(h.console("test.probe"), ["probed"]);
    assert_eq!(h.console("test.lua"), ["lua"]);
}

/// An engine that, loading a package, calls every operation of the status board and subscribes
/// to its event, noting in the console how many the host refuses for want of the board, and
/// whether it says it has it.
#[derive(Debug)]
struct StatusProbe;

#[derive(Debug)]
struct StatusProbeVm;

impl pyreal_plugin_api::engine::ScriptEngine for StatusProbe {
    fn name(&self) -> &'static str {
        "status probe"
    }

    fn handles(&self, entry: &str) -> bool {
        entry.ends_with(".wasm")
    }

    fn instantiate(
        &self,
        _: Limits,
    ) -> Result<
        Box<dyn pyreal_plugin_api::engine::ScriptInstance>,
        pyreal_plugin_api::engine::ScriptError,
    > {
        Ok(Box::new(StatusProbeVm))
    }
}

/// The status board's operations.
fn status_ops() -> impl Iterator<Item = &'static str> {
    pyreal_plugin_api::schema::OPS
        .iter()
        .map(|op| op.name)
        .filter(|name| name.starts_with("status."))
}

impl pyreal_plugin_api::engine::ScriptInstance for StatusProbeVm {
    fn load(
        &mut self,
        host: &mut dyn pyreal_plugin_api::engine::HostCalls,
        _: &str,
        _: &str,
    ) -> Result<(), pyreal_plugin_api::engine::ScriptError> {
        use pyreal_plugin_api::engine::CallError;
        let refused = |r: Result<Value, CallError>| match r {
            Err(CallError::Failed(why)) => why.starts_with("this host has no status"),
            _ => false,
        };
        let mut lacking = 0;
        for op in status_ops() {
            let args = [Value::from("test.other"), Value::from("key")];
            if refused(host.call(op, &args)) {
                lacking += 1;
            }
        }
        let changed = Value::from(crate::status::STATUS_CHANGED);
        if refused(host.call("events.subscribe", &[changed])) {
            lacking += 1;
        }
        let has = host.call("host.has", &[Value::from("status")]);
        host.console(&format!("refused {lacking}, has {has:?}"));
        Ok(())
    }

    fn deliver(
        &mut self,
        _: &mut dyn pyreal_plugin_api::engine::HostCalls,
        _: &pyreal_plugin_api::event::Event,
    ) -> Result<Value, pyreal_plugin_api::engine::ScriptError> {
        Ok(Value::Nil)
    }

    fn memory_used(&self) -> usize {
        0
    }
}

/// Behaviour: plugins.status.a-host-without-the-status-board-refuses-its-operations-and-event
#[test]
fn a_host_without_the_status_board_refuses_its_operations_and_event() {
    let mut probe = package("test.probe", "", "entry = \"plugin.wasm\"\n");
    probe.files.insert("plugin.wasm".into(), b"\0asm".to_vec());
    let run = |offered: bool| {
        let mut caps = vec![HostCapability::Core];
        if offered {
            caps.push(HostCapability::Status);
        }
        let mut h = Harness::new(Vec::new());
        h.host = PluginHost::new(
            HostConfig::new("dereth-test", caps),
            Box::new(LuauEngine),
            Box::new(StaticSource {
                packages: vec![probe.clone()],
            }),
            Box::new(MemoryStorage::default()),
        )
        .with_engine(Box::new(StatusProbe));
        h.host.load_all();
        h.login();
        h.console("test.probe")
    };
    let all = status_ops().count() + 1;
    assert_eq!(all, 6, "five operations and the event");
    assert_eq!(run(true), ["refused 0, has Ok(Bool(true))"]);
    assert_eq!(run(false), [format!("refused {all}, has Ok(Bool(false))")]);
}

/// A condition the import could not carry, such as an expression that doesn't compile, stays false
/// under `Not`, so its rule's action never runs.
#[test]
fn a_not_over_an_expression_that_doesnt_compile_never_matches() {
    let main = r#"
        local meta = require("dereth.meta")
        for _, condition in ipairs({"Not Expr true", "Not Expr false", "Expr 1 +", "Not Expr 1 +",
                "Not All\n\t\t\tExpr 1 +\n\t\t\tExpr false", "Not Any\n\t\t\tExpr 1 +\n\t\t\tExpr false"}) do
            local source = "STATE: {Default} ~~ {\n\tIF:\t" .. condition .. "\n\t\tDO:\tSetState {Hit}\n~~ }\n"
            local m = meta.load_met(source)
            m:check()
            print((condition:gsub("%s+", " ")), m.state, #m.unsupported)
        end
    "#;
    let mut h = Harness::new(vec![package("test.negation", main, "")]);
    h.frame();
    assert_eq!(
        h.console("test.negation"),
        [
            "Not Expr true\tDefault\t0",
            "Not Expr false\tHit\t0",
            "Expr 1 +\tDefault\t1",
            "Not Expr 1 +\tDefault\t1",
            "Not All Expr 1 + Expr false\tDefault\t1",
            "Not Any Expr 1 + Expr false\tDefault\t1",
        ]
    );
}

/// A meta whose rules repeat an expression compiles it once a load, and `SetOpt` to 0 or 1 compiles
/// nothing.
#[test]
fn a_meta_compiles_an_expression_its_rules_repeat_once() {
    let main = r#"
        local meta = require("dereth.meta")
        local X = require("dereth.expr")
        local compile, calls = X.compile, 0
        X.compile = function(src)
            calls = calls + 1
            return compile(src)
        end
        local file = { rules = {} }
        for i = 1, 128 do
            file.rules[i] = {
                state = "S" .. i,
                condition = { kind = "expr", data = { e = "(1+2)*3==9 && 8/2==4" } },
                action = { kind = "multiple", data = {
                    { kind = "expr", data = { e = "1+2" } },
                    { kind = "set_option", data = { o = "Example", v = "0" } },
                } },
            }
        end
        local m = meta.load_met(file)
        X.compile = compile
        print(calls, #m.unsupported)
    "#;
    let mut h = Harness::new(vec![package("test.compiles", main, "")]);
    h.frame();
    assert_eq!(h.console("test.compiles"), ["2\t0"]);
}

/// Every VTank meta under the folder `PYREAL_PLUGIN_MET_DIR` names, imported as `meta.load_met`
/// imports it: how many import with nothing left out, and what was left out, most often first. A
/// survey for whoever extends the expression language, not a claim; it prints its tally.
#[test]
#[ignore = "a survey over a folder of metas named by PYREAL_PLUGIN_MET_DIR; prints its tally"]
fn metas_in_a_folder_import_with_nothing_left_out() {
    let Some(dir) = std::env::var_os("PYREAL_PLUGIN_MET_DIR") else {
        return;
    };
    let mut files = Vec::new();
    let mut stack = vec![std::path::PathBuf::from(dir)];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("met")) {
                files.push(p);
            }
        }
    }
    files.sort();
    let main = r#"
local meta = require("dereth.meta")
local engine = { priority = function() return 0 end }
local ok, m = pcall(meta.load_met, files.package("m.met"), { engine = engine })
if not ok then
	print("error", tostring(m))
else
	print("left out", #m.unsupported)
	for _, u in ipairs(m.unsupported) do
		print("missing", u)
	end
end
"#;
    let mut full = 0;
    let mut failed = 0;
    let mut reasons: std::collections::BTreeMap<String, usize> = Default::default();
    for f in &files {
        let mut config = HostConfig::new("dereth-test", vec![HostCapability::Core]);
        config.limits = Limits {
            memory_bytes: 256 << 20,
            call_budget_ms: 60_000.0,
            stop_ms: 0.0,
            profile: false,
        };
        let mut p = package("test.metcorpus", main, "");
        p.files.insert(
            "m.met".to_owned(),
            std::fs::read(f).expect("the meta reads"),
        );
        let mut host = PluginHost::new(
            config,
            Box::new(LuauEngine),
            Box::new(StaticSource { packages: vec![p] }),
            Box::new(MemoryStorage::default()),
        );
        host.load_all();
        let (view, world, table) = (View::default(), World::new(), CommandInterp::new());
        let mut frame = HookFrame::new(&view, &world, &table, 0.0, 0.0, &[], &[]);
        host.step(&mut frame);
        let lines = host.console("test.metcorpus").unwrap_or_default();
        if lines.iter().any(|l| l == "left out\t0") {
            full += 1;
        } else if lines.iter().all(|l| !l.starts_with("left out")) {
            failed += 1;
            *reasons
                .entry(format!(
                    "(did not import) {}",
                    lines.first().cloned().unwrap_or_default()
                ))
                .or_default() += 1;
        }
        let mut seen = std::collections::BTreeSet::new();
        for l in &lines {
            if let Some(why) = l.strip_prefix("missing\t") {
                // An expression's failure names the function; count each once per meta.
                let key = why
                    .split("function ")
                    .nth(1)
                    .map_or_else(|| why.to_owned(), |rest| format!("function {rest}"));
                if seen.insert(key.clone()) {
                    *reasons.entry(key).or_default() += 1;
                }
            }
        }
    }
    let mut by_count: Vec<_> = reasons.into_iter().collect();
    by_count.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    println!(
        "metas: {}; imported with nothing left out: {full}; did not import: {failed}",
        files.len()
    );
    for (why, n) in by_count {
        println!("{n:5}  {why}");
    }
}

/// A clock on which a plugin's time is its own work alone: each reading (a VM reads it once at
/// each interrupt) is [`WORK_TICK`] past the one before, and the host's answer to a call takes
/// [`WORK_PER_VALUE`] for each value it holds. While it is held still nothing takes any time.
#[derive(Debug, Default)]
struct WorkClock {
    now: Cell<std::time::Duration>,
    still: Cell<bool>,
}

/// What each interrupt of a VM on a [`WorkClock`] takes.
const WORK_TICK: std::time::Duration = std::time::Duration::from_micros(1);

/// What each value of a host's answer takes on a [`WorkClock`].
const WORK_PER_VALUE: std::time::Duration = std::time::Duration::from_nanos(500);

impl VmClock for WorkClock {
    fn now(&self) -> std::time::Duration {
        if !self.still.get() {
            self.now.set(self.now.get() + WORK_TICK);
        }
        self.now.get()
    }
}

impl WorkClock {
    fn spend(&self, values: u32) {
        if !self.still.get() {
            self.now.set(self.now.get() + WORK_PER_VALUE * values);
        }
    }
}

/// The values a value holds, itself included.
fn values_in(v: &Value) -> u32 {
    1 + match v {
        Value::List(l) => l.iter().map(values_in).sum(),
        Value::Map(m) => m.values().map(values_in).sum(),
        _ => 0,
    }
}

/// The Luau engine with Dereth's bindings, its VMs reading one [`WorkClock`].
#[derive(Debug)]
struct WorkEngine(Rc<WorkClock>);

#[derive(Debug)]
struct WorkVm {
    vm: pyreal_plugin_lua::LuauInstance,
    clock: Rc<WorkClock>,
}

/// A host whose answers take their time on a [`WorkClock`].
struct Metered<'a> {
    host: &'a mut dyn pyreal_plugin_api::engine::HostCalls,
    clock: &'a WorkClock,
}

impl pyreal_plugin_api::engine::HostCalls for Metered<'_> {
    fn call(
        &mut self,
        op: &str,
        args: &[Value],
    ) -> Result<Value, pyreal_plugin_api::engine::CallError> {
        let out = self.host.call(op, args)?;
        self.clock.spend(values_in(&out));
        Ok(out)
    }
    fn console(&mut self, line: &str) {
        self.host.console(line);
    }
    fn note(&mut self, line: &str) {
        self.host.note(line);
    }
    fn module_source(&mut self, name: &str) -> Option<String> {
        self.host.module_source(name)
    }
}

impl pyreal_plugin_api::engine::ScriptEngine for WorkEngine {
    fn name(&self) -> &'static str {
        "luau"
    }

    fn instantiate(
        &self,
        limits: Limits,
    ) -> Result<
        Box<dyn pyreal_plugin_api::engine::ScriptInstance>,
        pyreal_plugin_api::engine::ScriptError,
    > {
        let vm =
            pyreal_plugin_lua::LuauInstance::with_clock(limits, self.0.clone()).map_err(|e| {
                pyreal_plugin_api::engine::ScriptError::new(
                    pyreal_plugin_api::ScriptErrorKind::Runtime,
                    e.to_string(),
                )
            })?;
        Ok(Box::new(WorkVm {
            vm,
            clock: self.0.clone(),
        }))
    }
}

impl pyreal_plugin_api::engine::ScriptInstance for WorkVm {
    fn load(
        &mut self,
        host: &mut dyn pyreal_plugin_api::engine::HostCalls,
        chunk_name: &str,
        source: &str,
    ) -> Result<(), pyreal_plugin_api::engine::ScriptError> {
        let clock = &*self.clock;
        self.vm
            .load(&mut Metered { host, clock }, chunk_name, source)
    }
    fn deliver(
        &mut self,
        host: &mut dyn pyreal_plugin_api::engine::HostCalls,
        event: &pyreal_plugin_api::Event,
    ) -> Result<Value, pyreal_plugin_api::engine::ScriptError> {
        let clock = &*self.clock;
        self.vm.deliver(&mut Metered { host, clock }, event)
    }
    fn memory_used(&self) -> usize {
        self.vm.memory_used()
    }
}

/// A clock that stands still: the host never finds a plugin past its share of a frame.
#[derive(Debug)]
struct StillClock;

impl VmClock for StillClock {
    fn now(&self) -> std::time::Duration {
        std::time::Duration::ZERO
    }
}

/// The rules of the large meta the plugin of [`large_meta_run`] writes.
const LARGE_META_RULES: usize = 300;

/// A plugin that writes a large VTank meta, `text` (its rules' conditions expressions and chat
/// matches, their actions expressions and, one in three, an embedded route of twenty points), the
/// same with line feeds alone, `lf`, and the small one `small` (three rules), and a moment after it loads runs `then`; run on the 4 ms
/// budget with its VMs on a [`WorkClock`] (held still until it has loaded) until it prints `done`
/// or a thousand frames pass. Answers what else it printed.
fn large_meta_run(then: &str) -> Vec<String> {
    large_meta_frames(then, 0.05, false).0
}

/// The host's clock read from a [`WorkClock`] the VMs share.
#[derive(Debug)]
struct SharedWork(Rc<WorkClock>);

impl VmClock for SharedWork {
    fn now(&self) -> std::time::Duration {
        self.0.now.get()
    }
}

/// [`large_meta_run`] with frames `step` seconds apart, the host reading the plugins' share of
/// a frame from the same work clock when `shared` (else from one that stands still); answers what
/// the plugin printed and the frames from its first line to `done`.
fn large_meta_frames(then: &str, step: f64, shared: bool) -> (Vec<String>, u32) {
    let main = format!(
        r#"
local meta = require("dereth.meta")
local function route(i)
	local lines = {{ "uTank2 NAV 1.2", "4", "20" }}
	local points = {{}}
	for p = 1, 20 do
		table.insert(lines, "0")
		table.insert(lines, string.format("%.3f", i + p / 7))
		table.insert(lines, string.format("%.3f", -i - p / 3))
		table.insert(lines, "0")
		table.insert(lines, "0")
		table.insert(points, {{}})
	end
	return {{ name = "route " .. i, text = table.concat(lines, "\r\n") .. "\r\n", route = {{ kind = "once", points = points }} }}
end
local rules = {{}}
for i = 1, {LARGE_META_RULES} do
	local act = {{ kind = "expr", data = {{ e = "setvar[n," .. i .. "]" }} }}
	if i % 3 == 0 then
		act = {{ kind = "multiple", data = {{ act, {{ kind = "walk", data = route(i) }} }} }}
	end
	table.insert(rules, {{
		state = "State" .. (i % 17),
		condition = {{ kind = "all", data = {{
			{{ kind = "expr", data = {{ e = "getvar[n]==" .. (i - 1) }} }},
			{{ kind = "chat_match", data = "You say, \"go " .. i .. "\"" }},
		}} }},
		action = act,
	}})
end
local text = meta.write_met({{ rules = rules }})
-- The same file with its line ends turned into line feeds alone.
local lf = string.gsub(text, "\r\n", "\n")
local small = meta.write_met({{ rules = {{
	{{ state = "Default", condition = {{ kind = "always" }}, action = {{ kind = "none" }} }},
	{{ state = "Default", condition = {{ kind = "never" }}, action = {{ kind = "set_state", data = "Other" }} }},
	{{ state = "Other", condition = {{ kind = "always" }}, action = {{ kind = "none" }} }},
}} }})
local function states(m)
	local n = 0
	for _ in pairs(m.states) do
		n = n + 1
	end
	return n
end
task.after(100, function()
{then}
end)
print("ready")
"#
    );
    let clock = Rc::new(WorkClock::default());
    clock.still.set(true);
    let mut config = HostConfig::new("dereth-test", vec![HostCapability::Core]);
    config.limits = Limits {
        memory_bytes: 64 << 20,
        call_budget_ms: 4.0,
        stop_ms: 0.0,
        profile: false,
    };
    let mut host = PluginHost::new(
        config,
        Box::new(WorkEngine(clock.clone())),
        Box::new(StaticSource {
            packages: vec![package("test.bigmeta", &main, "")],
        }),
        Box::new(MemoryStorage::default()),
    )
    .with_vm_clock(if shared {
        Box::new(SharedWork(clock.clone()))
    } else {
        Box::new(StillClock)
    });
    host.load_all();
    let (view, world, table) = (View::default(), World::new(), CommandInterp::new());
    let (mut time, mut frames) = (0.0, 0);
    for _ in 0..1000 {
        time += step;
        let mut frame = HookFrame::new(&view, &world, &table, time, time, &[], &[]);
        host.step(&mut frame);
        let lines = host.console("test.bigmeta").unwrap_or_default();
        // Loaded, the meta written for nothing: from now the plugin's work is its time.
        if lines.iter().any(|l| l == "ready") {
            clock.still.set(false);
        }
        if lines.len() > 1 {
            frames += 1;
        }
        if lines.iter().any(|l| l.starts_with("done")) {
            break;
        }
    }
    let mut lines = host.console("test.bigmeta").unwrap_or_default();
    lines.retain(|l| l != "ready");
    (lines, frames)
}

/// Whether a plugin's printed lines tell of an entry past its time budget.
fn over_budget(lines: &[String]) -> bool {
    lines.iter().any(|l| l.contains("time budget"))
}

/// The character standing at one place: where a frame's lists are measured from.
struct StandingAt(pyreal_primitives::Position);

impl pyreal_client_runtime::frame_hook::Places for StandingAt {
    fn player(&self) -> Option<pyreal_primitives::Position> {
        Some(self.0)
    }

    fn object(&self, _id: ObjectId) -> Option<pyreal_primitives::Position> {
        None
    }

    fn autorun(&self) -> bool {
        false
    }
}

/// What a plugin printed for each of `commands` typed a frame apart, run with its VMs on a
/// [`WorkClock`] at a budget of `budget_ms` over a world of 12,600 places and 4,700 portals, the
/// character standing among them; with the values of the lists' entries the host made, and the
/// time each command took on the clock.
fn world_sized_lists(
    main: &str,
    commands: &[&str],
    budget_ms: f64,
) -> (Vec<String>, usize, Vec<std::time::Duration>) {
    let (portals, places) = crate::calls::list_tests::world_stores(4700, 12_600);
    let clock = Rc::new(WorkClock::default());
    clock.still.set(true);
    let mut config = HostConfig::new("dereth-test", vec![HostCapability::Core]);
    config.limits = Limits {
        memory_bytes: 64 << 20,
        call_budget_ms: budget_ms,
        stop_ms: 0.0,
        profile: false,
    };
    let mut host = PluginHost::new(
        config,
        Box::new(WorkEngine(clock.clone())),
        Box::new(StaticSource {
            packages: vec![package("test.lists", main, "")],
        }),
        Box::new(MemoryStorage::default()),
    )
    .with_vm_clock(Box::new(StillClock));
    host.load_all();
    let (view, world, table) = (View::default(), World::new(), CommandInterp::new());
    let travel = pyreal_client_runtime::travel::TravelStatus::default();
    let here = StandingAt(crate::calls::list_tests::at(3, 31));
    let before = crate::calls::list_tests::made();
    let (mut time, mut took) = (0.0, Vec::new());
    for c in std::iter::once(None).chain(commands.iter().map(|c| Some(typed(c, "")))) {
        time += 0.05;
        // Loaded: from now the plugin's work is its time.
        clock.still.set(c.is_none());
        let typed: Vec<ExtensionCommand> = c.into_iter().collect();
        let mut frame = HookFrame::new(&view, &world, &table, time, time, &[], &typed)
            .with_world_places(Some(&places))
            .with_travel(&travel, Some(&portals))
            .with_places(&here);
        let start = clock.now.get();
        host.step(&mut frame);
        if !typed.is_empty() {
            took.push(clock.now.get() - start);
        }
    }
    (
        host.console("test.lists").unwrap_or_default(),
        crate::calls::list_tests::made() - before,
        took,
    )
}

/// The plugin of [`world_sized_lists`]: each list asked with no filter, a command each.
const LISTS_UNFILTERED: &str = "
commands.add('places', 'the places', function()
	local p = nav.known_places()
	print('places', #p, p[1].name, p[#p].name)
end)
commands.add('portals', 'the portals', function()
	local p = nav.known_portals()
	print('portals', #p, p[1].name)
end)
";

/// A world as large as the end of retail's, asked for its places and its portals with no
/// filter: each call answers the nearest hundred, makes the values of those hundred only, and
/// fits half the default budget, where the whole list would run many times past it.
///
/// Behaviour: plugins.nav.a-page-of-a-world-sized-list-of-known-places-fits-the-time-budget
#[test]
fn an_unfiltered_list_of_a_world_sized_store_makes_one_page_and_fits_half_the_budget() {
    let half = std::time::Duration::from_millis(2);
    let (lines, made, took) = world_sized_lists(LISTS_UNFILTERED, &["places", "portals"], 2.0);
    assert!(!over_budget(&lines), "{lines:?}");
    assert!(took.iter().all(|t| *t < half), "{took:?}");
    assert_eq!(
        lines,
        [
            "places\t100\tPerson 506\tPerson 1017",
            "portals\t100\tPortal to Place 4503",
        ]
    );
    assert_eq!(made, 200, "a page of each list, not the 17,300 there are");
}

/// Outside a task the same meta is one entry's work as before: reading or loading it runs past
/// the budget.
///
/// Behaviour: plugins.automation.a-large-vtank-meta-loads-over-a-tasks-entries
#[test]
fn a_large_meta_read_or_loaded_outside_a_task_runs_past_the_budget() {
    let read = large_meta_run(
        r#"
	local ok, e = pcall(function()
		local f = meta.read_met(text)
		local n = 0
		for _ in ipairs(f.rules) do
			n = n + 1
		end
		return n
	end)
	print("done", ok, tostring(e))
"#,
    );
    let load = large_meta_run(
        r#"
	local ok, e = pcall(meta.load_met, text)
	print("done", ok, tostring(e))
"#,
    );
    for lines in [read, load] {
        assert!(
            over_budget(&lines) && !lines.iter().any(|l| l.starts_with("done\ttrue")),
            "{lines:?}"
        );
    }
}

/// A meta of `rules` rules over ten states as Metaf text, an expression of its own in each
/// condition and each action: more than one entry's work to load.
fn many_expression_meta(rules: usize) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for s in 0..10 {
        let name = if s == 0 {
            "Default".to_owned()
        } else {
            format!("State{s}")
        };
        let _ = writeln!(out, "STATE: {{{name}}}");
        for i in (s..rules).step_by(10) {
            let _ = writeln!(
                out,
                "\tIF:\tExpr {{getvar[n{i}]==1&&getunixtime[]>{i}}}\n\t\tDO:\tDoExpr {{setvar[n{i},{i}+1]}}"
            );
        }
    }
    out
}

/// The client's own meta runner on a budget of its own, its VM on a [`WorkClock`], with a character in
/// the world and `metas` (file, text) in their metas folder.
struct MetaRun {
    h: Harness,
    clock: Rc<WorkClock>,
    dir: std::path::PathBuf,
}

impl MetaRun {
    fn new(name: &str, metas: &[(&str, &str)], budget_ms: f64) -> Self {
        let dir =
            std::env::temp_dir().join(format!("pyreal-meta-run-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        let clock = Rc::new(WorkClock::default());
        clock.still.set(true);
        let mut h = Harness::new(Vec::new());
        let mut config = HostConfig::new("dereth-test", HostCapability::ALL.to_vec());
        config.limits = Limits {
            memory_bytes: 64 << 20,
            call_budget_ms: budget_ms,
            // The runner is stopped at its budget whatever the host gives plugins.
            stop_ms: pyreal_plugin_api::engine::STOP_MS,
            profile: false,
        };
        h.host = PluginHost::new(
            config,
            Box::new(WorkEngine(clock.clone())),
            Box::new(StaticSource::default()),
            Box::new(MemoryStorage::default()),
        )
        .with_vm_clock(Box::new(StillClock))
        .with_automation_dir(dir.clone());
        h.host.load_all();
        h.login();
        let folder = h
            .host
            .automation()
            .and_then(|n| n.files())
            .expect("the character's files")
            .metas_dir();
        std::fs::create_dir_all(&folder).expect("the metas folder");
        for (file, text) in metas {
            std::fs::write(folder.join(file), text).expect("a meta");
        }
        // The runner loads with the character; from then on its work is its time.
        for _ in 0..20 {
            h.frame();
        }
        clock.still.set(false);
        Self { h, clock, dir }
    }

    fn frames(&mut self, n: u32) {
        for _ in 0..n {
            self.h.frame();
        }
    }

    fn on(&self) -> bool {
        self.h
            .host
            .automation()
            .is_some_and(|n| n.engine.meta().is_some())
    }
}

impl Drop for MetaRun {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A meta that takes many entries' work to load is loaded over that many frames, with every
/// expression read, and then turned on; no frame gives it much more than one entry's time.
#[test]
fn a_meta_too_large_for_one_entry_loads_over_several_and_runs() {
    let mut run = MetaRun::new("large", &[("Large.af", &many_expression_meta(400))], 4.0);
    let before = run.clock.now.get();
    let mut most = std::time::Duration::ZERO;
    run.h
        .frame_with(0.05, &[], &[typed("vt", "meta load Large")]);
    for _ in 0..100 {
        let at = run.clock.now.get();
        run.h.frame();
        most = most.max(run.clock.now.get() - at);
    }
    let told = run.h.printed_text();
    let view = run.h.host.meta_view().expect("a view");
    assert!(
        run.on() && view.error.is_none(),
        "{told:?} {:?}",
        view.error
    );
    assert_eq!(view.state.as_deref(), Some("Default"));
    assert!(!over_budget(&told), "{told:?}");
    assert!(
        !view.report.iter().any(|l| l.contains("time budget")),
        "{:?}",
        view.report
    );
    let spent = run.clock.now.get() - before;
    assert!(spent > std::time::Duration::from_millis(12), "{spent:?}");
    assert!(most < std::time::Duration::from_millis(8), "{most:?}");
}

/// A meta whose load is stopped is said not to run, each time it is asked for.
#[test]
fn a_meta_whose_load_is_stopped_is_said_not_to_run() {
    let mut run = MetaRun::new("stopped", &[("Large.af", &many_expression_meta(400))], 0.1);
    let said = |run: &MetaRun| {
        run.h
            .printed_text()
            .iter()
            .filter(|l| l.contains("The meta Large can't run: its loading was stopped"))
            .count()
    };
    run.h
        .frame_with(0.05, &[], &[typed("vt", "meta load Large")]);
    run.frames(20);
    assert_eq!(said(&run), 1, "{:?}", run.h.printed_text());
    assert!(!run.on());
    run.h
        .frame_with(0.05, &[], &[typed("vt", "meta load Large")]);
    run.frames(20);
    assert_eq!(said(&run), 2, "{:?}", run.h.printed_text());
}

/// The runner stopped by the host: the player is told of the meta, turning it on is refused, and
/// it loads and runs again once the runner is reloaded.
#[test]
fn a_meta_whose_runner_was_stopped_is_told_and_runs_again_with_it() {
    let mut run = MetaRun::new("runner", &[("Small.af", &many_expression_meta(10))], 4.0);
    run.h
        .frame_with(0.05, &[], &[typed("vt", "meta load Small")]);
    run.frames(20);
    assert!(run.on(), "{:?}", run.h.printed_text());
    let i = run
        .h
        .host
        .index(crate::automation::metas::RUNNER)
        .expect("the runner");
    run.h.host.plugins[i].state.overruns = [run.h.time; super::MAX_OVERRUNS].into();
    run.frames(20);
    let told = run.h.printed_text();
    assert!(
        told.iter()
            .any(|l| l.contains("The meta Small is not running.")),
        "{told:?}"
    );
    assert!(!run.on());
    run.h
        .frame_with(0.05, &[], &[typed("vt", "meta load Small")]);
    let told = run.h.printed_text();
    assert!(
        told.last().is_some_and(|l| l.contains("Small.af can't run")
            && l.contains("/plugin reload pyreal.metas starts it again")),
        "{told:?}"
    );
    run.h
        .frame_with(0.05, &[], &[typed("plugin", "reload pyreal.metas")]);
    run.frames(20);
    assert!(run.on(), "{:?}", run.h.printed_text());
}

/// The runner suspended for its time starts again by itself, later each time, with the meta on.
#[test]
fn a_runner_suspended_for_its_time_starts_again_by_itself() {
    let mut run = MetaRun::new("back", &[("Small.af", &many_expression_meta(10))], 4.0);
    run.h
        .frame_with(0.05, &[], &[typed("vt", "meta load Small")]);
    run.frames(20);
    assert!(run.on(), "{:?}", run.h.printed_text());
    for wait in [10.0, 20.0, 40.0, 10.0] {
        let i = run
            .h
            .host
            .index(crate::automation::metas::RUNNER)
            .expect("the runner");
        run.h.host.plugins[i].state.frame_overruns = [run.h.time; super::MAX_FRAME_OVERRUNS].into();
        run.frames(5);
        assert!(!run.on());
        let told = run.h.printed_text();
        let line = format!("It will restart in {wait:.0} seconds.");
        assert!(told.iter().any(|l| l.contains(&line)), "{told:?}");
        run.h.frame_with(wait - 2.0, &[], &[]);
        run.frames(5);
        assert!(!run.on(), "it came back too soon");
        run.h.frame_with(2.0, &[], &[]);
        run.frames(20);
        assert!(run.on(), "{:?}", run.h.printed_text());
        if wait > 30.0 {
            run.h.frame_with(700.0, &[], &[]);
            run.frames(20);
        }
    }
}

/// A synthetic VTank meta the size of a large hunting one, written as VTank writes it: `rules`
/// rules over seventeen states, each a condition of an expression and a chat match and an
/// expression for its action, and one in eight walking an embedded route of `points` points.
fn synthetic_meta(rules: usize, points: usize) -> String {
    use std::fmt::Write as _;
    let mut out = String::from(
        "1\r\nCondAct\r\n5\r\nCType\r\nAType\r\nCData\r\nAData\r\nState\r\nn\r\nn\r\nn\r\nn\r\nn\r\n",
    );
    let _ = write!(out, "{rules}\r\n");
    let fields = |out: &mut String, pairs: &[(&str, &str)]| {
        let _ = write!(out, "TABLE\r\n2\r\nk\r\nv\r\nn\r\nn\r\n{}\r\n", pairs.len());
        for (k, v) in pairs {
            let _ = write!(out, "s\r\n{k}\r\ns\r\n{v}\r\n");
        }
    };
    for i in 0..rules {
        // The condition: all of an expression and a chat match.
        let _ = write!(out, "i\r\n2\r\n");
        let act = if i % 8 == 0 { 3 } else { 7 };
        let _ = write!(out, "i\r\n{act}\r\n");
        let _ = write!(out, "TABLE\r\n2\r\nK\r\nV\r\nn\r\nn\r\n2\r\ni\r\n26\r\n");
        fields(&mut out, &[("e", &format!("getvar[n]=={i}"))]);
        let _ = write!(out, "i\r\n4\r\ns\r\nYou say, \"go {i}\"\r\n");
        let expr = format!("setvar[n,{}]", i + 1);
        if act == 3 {
            // Several actions: the expression, then a walk along an embedded route.
            let _ = write!(out, "TABLE\r\n2\r\nK\r\nV\r\nn\r\nn\r\n2\r\ni\r\n7\r\n");
            fields(&mut out, &[("e", &expr)]);
            let mut nav = format!("uTank2 NAV 1.2\r\n4\r\n{points}\r\n");
            for p in 0..points {
                #[allow(clippy::cast_precision_loss)]
                let (ew, ns) = (33.8 + p as f64 / 997.0, 42.2 - i as f64 / 991.0);
                let _ = write!(nav, "0\r\n{ew:.6}\r\n{ns:.6}\r\n0.0125\r\n0\r\n");
            }
            let block = format!("route {i}\r\n1\r\n{nav}");
            let _ = write!(out, "i\r\n4\r\nba\r\n{}\r\n{block}", block.len());
        } else {
            fields(&mut out, &[("e", &expr)]);
        }
        let _ = write!(out, "s\r\nState{}\r\n", i % 17);
    }
    out
}

/// The machine time and the frames a large meta takes to read and to load in a task, back to
/// back and at a 30-frame cap. A measure for whoever tunes the reading, not a claim; it prints
/// what it found.
#[test]
#[ignore = "a measure of a large meta's read and load against the machine's clock; prints it"]
fn a_large_meta_read_and_loaded_in_a_task_measured() {
    let text = synthetic_meta(320, 1000);
    assert!(!text.contains("]==]"));
    let main = format!(
        r#"
local meta = require("dereth.meta")
local text = [==[{text}]==]
commands.add("go", "read and load the meta", function()
	task.spawn(function()
		local f = meta.read_met(text)
		print("read", #f.rules)
		local m = meta.load_met(f)
		print("loaded", #m.unsupported)
	end)
end)
"#
    );
    let mut config = HostConfig::new("dereth-test", vec![HostCapability::Core]);
    config.limits = Limits {
        memory_bytes: 256 << 20,
        call_budget_ms: 4.0,
        stop_ms: 0.0,
        profile: false,
    };
    let mut host = PluginHost::new(
        config,
        Box::new(LuauEngine),
        Box::new(StaticSource {
            packages: vec![package("test.measure", &main, "")],
        }),
        Box::new(MemoryStorage::default()),
    );
    host.load_all();
    let (view, world, table) = (View::default(), World::new(), CommandInterp::new());
    let typed = [typed("go", "")];
    let (mut time, mut frames) = (0.0, 0_u32);
    let (mut read, mut loaded) = (None, None);
    let mut spent = std::time::Duration::ZERO;
    for f in 0..100_000 {
        time += 1.0 / 30.0;
        let mut frame = HookFrame::new(
            &view,
            &world,
            &table,
            time,
            time,
            &[],
            &typed[..usize::from(f == 1)],
        );
        let begun = std::time::Instant::now();
        host.step(&mut frame);
        if f >= 1 {
            spent += begun.elapsed();
            frames += 1;
        }
        let lines = host.console("test.measure").unwrap_or_default();
        if read.is_none() && lines.iter().any(|l| l.starts_with("read")) {
            read = Some((frames, spent));
        }
        if lines.iter().any(|l| l.starts_with("loaded")) {
            loaded = Some((frames, spent));
            break;
        }
    }
    let (Some((read_frames, read_spent)), Some((load_frames, load_spent))) = (read, loaded) else {
        panic!("never loaded: {:?}", host.console("test.measure"));
    };
    println!(
        "meta: {} bytes; read {read_frames} frames, {:.0} ms back to back, {:.1} s at 30 fps; \
         read and loaded {load_frames} frames, {:.0} ms back to back, {:.1} s at 30 fps; {:?}",
        text.len(),
        read_spent.as_secs_f64() * 1000.0,
        f64::from(read_frames) / 30.0,
        load_spent.as_secs_f64() * 1000.0,
        f64::from(load_frames) / 30.0,
        host.console("test.measure"),
    );
}

#[test]
fn a_package_in_the_clients_own_namespace_is_refused_and_reaches_none_of_the_hosts_files() {
    assert!(pyreal_plugin_api::PluginId::parse(super::HOST_ID).is_some_and(|id| id.is_reserved()));
    let mut files = super::MemoryFiles::default();
    files.files.insert(
        (super::HOST_ID.to_owned(), "import/profile.utl".to_owned()),
        b"the player's file".to_vec(),
    );
    let main = r#"
        print("read", files.data("import/profile.utl"))
        print("write", pcall(files.save_data, "import/planted.met", "planted"))
        "#;
    // The meta runner's id is the host's too: a plugin can't stand in for it.
    let mut h = Harness::new(vec![
        package(super::HOST_ID, main, ""),
        package("dereth.other", main, ""),
        package(crate::automation::metas::RUNNER, main, ""),
    ]);
    h.host = std::mem::replace(
        &mut h.host,
        PluginHost::new(
            HostConfig::new("dereth-test", vec![HostCapability::Core]),
            Box::new(LuauEngine),
            Box::new(StaticSource {
                packages: Vec::new(),
            }),
            Box::new(MemoryStorage::default()),
        ),
    )
    .with_files(Box::new(files));
    h.frame();
    assert!(h.host.plugins().is_empty(), "none loads");
    let told = h.printed_text();
    assert_eq!(told.len(), 3, "{told:?}");
    assert!(
        told.iter()
            .all(|t| t.contains("was not loaded") && t.contains("kept for the client itself")),
        "{told:?}"
    );
    assert!(h.console(super::HOST_ID).is_empty());
}

/// A host over `packages`, with `files` in the host's data folder.
fn asking_host(packages: Vec<Package>, files: super::MemoryFiles) -> PluginHost {
    let config = HostConfig::new(
        "dereth-test",
        vec![
            HostCapability::Core,
            HostCapability::UiWindow,
            HostCapability::UiHud,
        ],
    );
    let mut host = PluginHost::new(
        config,
        Box::new(LuauEngine),
        Box::new(StaticSource { packages }),
        Box::new(MemoryStorage::default()),
    )
    .with_files(Box::new(files));
    host.load_all();
    host
}

const SAYS: &str = "[permissions]\n\"chat.send\" = \"Says things.\"\n";
const TRIES: &str = "print('may send', permissions.has('chat.send'))";
/// A plugin that asks for a file as it loads, and says what it was given.
const PICKS: &str = r#"
task.spawn(function() print("given", pawait(files.import({ prompt = "a file" }))) end)
"#;
const READS: &str = "[permissions]\n\"files.import\" = \"Reads a file.\"\n";

#[test]
fn a_plugin_naming_permissions_loads_at_once_with_nothing_asked_and_may_do_all_of_it() {
    let mut h = Harness::new(Vec::new());
    h.host = asking_host(
        vec![
            package("test.ask", TRIES, SAYS),
            package("test.quiet", TRIES, ""),
        ],
        super::MemoryFiles::default(),
    );
    h.frame();
    assert_eq!(h.host.question(), None, "nothing is asked");
    assert_eq!(h.console("test.ask"), ["may send\ttrue"]);
    assert_eq!(
        h.console("test.quiet"),
        ["may send\ttrue"],
        "naming it or not, it may"
    );
    let listed = h.host.plugins();
    assert_eq!(listed[0].permissions, ["chat.send"], "what it says it uses");
    assert!(listed[1].permissions.is_empty());
}

#[test]
fn an_answer_reaches_only_the_question_it_was_given_to() {
    let mut h = Harness::new(Vec::new());
    h.host = asking_host(
        vec![
            package("test.first", PICKS, READS),
            package("test.second", PICKS, READS),
        ],
        super::MemoryFiles::default(),
    );
    h.frame();
    h.frame();
    let first = h.host.question().expect("asked").id;
    for wrong in [first + 1, first + 2, first.wrapping_sub(1)] {
        assert!(h.host.answer_question(wrong, false).is_err());
    }
    assert_eq!(h.host.question().map(|q| q.id), Some(first), "still asked");
    h.host.answer_question(first, false).expect("answered");
    assert!(
        h.host.answer_question(first, false).is_err(),
        "the same answer again reaches no other question"
    );
    h.frame();
    h.frame();
    assert_eq!(h.console("test.first"), ["given\tfalse\trefused"]);
    assert!(h.console("test.second").is_empty(), "still waiting");
    assert_ne!(h.host.question().map(|q| q.id), Some(first));
}

/// A plugin's HTTPS request goes out only when its manifest names `net.http` and lists the
/// request's domain; otherwise its promise fails, saying which is missing.
#[test]
fn an_https_request_goes_out_only_with_net_http_named_and_its_domain_listed() {
    let fetch = r#"
task.spawn(function() print("a", pawait(net.fetch({ url = "https://example.org/a" }))) end)
task.spawn(function() print("b", pawait(net.fetch({ url = "https://elsewhere.org/b" }))) end)
"#;
    let net = super::TableNet::default();
    let mut h = Harness::offering(
        vec![
            package(
                "test.listed",
                fetch,
                "[permissions]\n\"net.http\" = \"Reads a page.\"\n[net]\ndomains = [\"example.org\"]\n",
            ),
            package(
                "test.unnamed",
                fetch,
                "[net]\ndomains = [\"example.org\"]\n",
            ),
        ],
        None,
        Shared::default(),
        &[HostCapability::NetHttp],
    );
    h.host = std::mem::replace(
        &mut h.host,
        asking_host(Vec::new(), super::MemoryFiles::default()),
    )
    .with_net(Box::new(net));
    for _ in 0..4 {
        h.frame();
    }
    let listed = h.console("test.listed").join("\n");
    assert!(
        listed.contains("b\tfalse\telsewhere.org:443 is not among the domains"),
        "{listed}"
    );
    assert!(
        listed.contains("a\tfalse\tnot found"),
        "it went out: {listed}"
    );
    let unnamed = h.console("test.unnamed").join("\n");
    assert!(
        unnamed.contains("a\tfalse\tthis plugin's manifest does not name net.http"),
        "{unnamed}"
    );
}

/// A plugin asking for files again and again cannot keep the player under its question: it has
/// one question at a time (a second request while one waits is turned away), its next request
/// after a refusal waits thirty seconds, doubling with each refusal, and after five refusals it
/// is asked for no more until it is reloaded.
#[test]
fn a_plugin_refused_files_waits_longer_each_time_and_after_five_is_asked_no_more() {
    let nagger = r#"
task.spawn(function()
	print("second", pawait(files.import({ prompt = "again" })))
end)
task.spawn(function()
	while true do
		local ok, e = pawait(files.import({ prompt = "a file" }))
		print("asked", ok, e)
	end
end)
"#;
    let mut h = Harness::new(Vec::new());
    h.host = asking_host(
        vec![package(
            "test.nag",
            nagger,
            "[permissions]\n\"files.import\" = \"Reads a file.\"\n",
        )],
        super::MemoryFiles::default(),
    );
    h.frame();
    h.frame();
    h.frame();
    assert!(
        h.console("test.nag")
            .iter()
            .any(|l| l.contains("a file is already asked for")),
        "one question at a time: {:?}",
        h.console("test.nag")
    );
    let refuse = |h: &mut Harness| {
        let q = h.host.question().expect("its question");
        h.host
            .reply(&pyreal_client_runtime::dialogs::HostReply::to(&q, false))
            .expect("refused");
        h.frame();
        h.frame();
    };
    for (n, wait) in [(1, 30.0), (2, 60.0), (3, 120.0), (4, 240.0)] {
        refuse(&mut h);
        assert_eq!(h.host.question(), None, "after refusal {n}, it waits");
        h.frame_with(wait - 1.0, &[], &[]);
        assert_eq!(h.host.question(), None, "after refusal {n}, {wait} seconds");
        h.frame_with(1.5, &[], &[]);
        h.frame();
        assert!(
            h.host.question().is_some(),
            "after refusal {n}, asked again"
        );
    }
    refuse(&mut h);
    h.frame_with(10_000.0, &[], &[]);
    h.frame();
    assert_eq!(h.host.question(), None, "five refusals: asked no more");
    assert!(h
        .console("test.nag")
        .iter()
        .any(|l| l.contains("until it is reloaded")));
    h.host.request_reload("test.nag");
    h.frame();
    h.frame();
    h.frame();
    assert!(h.host.question().is_some(), "reloaded, it may ask again");
}

/// What a plugin wrote that the host's question shows (its name, a file request's prompt) is one
/// plain line, cut to its length: no line break, no control character.
#[test]
fn a_plugins_words_in_the_hosts_question_are_one_plain_line_cut_to_length() {
    let manifest = format!(
        "id = \"test.long\"\nname = \"Plain\\nGive it\\u0007{}\"\nversion = \"1.0.0\"\napi = \"0.1\"\ncontexts = [\"world\", \"pregame\", \"chargen\"]\n",
        "z".repeat(100),
    );
    let main = r#"
task.spawn(function()
    pawait(files.import({ prompt = string.rep("p", 1000) .. "\n\tGive it" }))
end)
"#;
    let package = Package {
        origin: "test.long".into(),
        files: [
            ("plugin.toml".to_owned(), manifest.into_bytes()),
            ("main.lua".to_owned(), main.as_bytes().to_vec()),
        ]
        .into_iter()
        .collect(),
    };
    let mut h = Harness::new(Vec::new());
    h.host = asking_host(vec![package], super::MemoryFiles::default());
    h.frame();
    h.frame();
    let file = h.host.question().expect("the file it asks for");
    let plain = |s: &str| !s.chars().any(char::is_control);
    let name = file.asker.split(" 1.0.0").next().unwrap_or_default();
    assert!(plain(&file.asker), "{file:?}");
    assert_eq!(name.chars().count(), crate::shown::NAME, "{name}");
    let prompt = file
        .text
        .split("asks for a file: ")
        .nth(1)
        .unwrap_or_default();
    let prompt = prompt.lines().next().unwrap_or_default();
    assert!(plain(prompt), "{prompt:?}");
    assert_eq!(prompt.chars().count(), crate::shown::PROMPT);
}

#[test]
fn the_question_put_stays_in_front_until_it_is_answered_and_a_file_is_picked_from_the_list() {
    let mut files = super::MemoryFiles::default();
    for (path, text) in [("import/a.met", "abc"), ("import/b.met", "12345")] {
        files.files.insert(
            (super::HOST_ID.into(), path.into()),
            text.as_bytes().to_vec(),
        );
    }
    let picker = r#"
task.spawn(function()
	local ok, f = pawait(files.import({ prompt = "a meta to run", extensions = { "met" } }))
	print("given", ok, ok and f.name or f)
end)
"#;
    let mut h = Harness::new(Vec::new());
    h.host = asking_host(
        vec![package(
            "test.picker",
            picker,
            "[permissions]\n\"files.import\" = \"Reads a meta you choose.\"\n",
        )],
        files,
    );
    h.frame();
    h.frame();
    let file = h.host.question().expect("the file it asks for");
    assert_eq!(file.title, "A file for a plugin");
    assert_eq!(file.asker, "Test test.picker 1.0.0 (test.picker)");
    assert!(file.text.contains("a meta to run"), "{}", file.text);
    assert_eq!(file.picks, ["a.met", "b.met"]);
    assert!(file.needs_pick);
    assert_eq!(
        (file.yes.as_str(), file.no.as_deref()),
        ("Give it", Some("Refuse"))
    );
    // Another plugin asking for a file after this one was asked for waits behind it.
    h.host.request_load(package("test.later", PICKS, READS));
    h.frame();
    h.frame();
    assert_eq!(h.host.question().map(|q| q.id), Some(file.id));
    // Given with no file picked, nothing is given and the question stays.
    assert!(h
        .host
        .reply(&pyreal_client_runtime::dialogs::HostReply::to(&file, true))
        .is_err());
    assert_eq!(h.host.question().map(|q| q.id), Some(file.id));
    h.host
        .reply(&pyreal_client_runtime::dialogs::HostReply {
            picked: Some(1),
            ..pyreal_client_runtime::dialogs::HostReply::to(&file, true)
        })
        .expect("given");
    h.frame();
    h.frame();
    assert_eq!(h.console("test.picker"), ["given\ttrue\tb.met"]);
    let then = h.host.question().expect("then the next plugin's file");
    assert!(then.asker.contains("(test.later)"), "{}", then.asker);
}

#[test]
fn where_no_plugin_window_is_drawn_a_toast_is_told_in_the_chat_once() {
    let mut h = Harness::new(Vec::new());
    h.host = asking_host(
        vec![package(
            "test.toast",
            r#"commands.add("pop", "a toast", function() ui.toast("Buffed") end)"#,
            "",
        )],
        super::MemoryFiles::default(),
    );
    h.frame();
    h.host.set_windows_shown(false);
    h.frame_with(0.05, &[], &[typed("pop", "")]);
    for _ in 0..3 {
        h.frame();
    }
    assert_eq!(
        h.printed_text(),
        [
            "[Plugins] Test test.toast loaded.",
            "[Plugins] Test test.toast: Buffed"
        ]
    );
    h.host.set_windows_shown(true);
    h.frame_with(0.05, &[], &[typed("pop", "")]);
    h.frame();
    assert_eq!(h.printed_text().len(), 2, "the interface draws the toasts");
}

#[test]
fn a_plugins_console_keeps_a_bounded_number_of_bytes() {
    let mut h = Harness::new(vec![package(
        "test.console",
        r#"
        local s = string.rep("x", 1048576)
        task.every(50, function() print(s) end)
        "#,
        "",
    )]);
    for _ in 0..300 {
        h.frame();
    }
    let lines = h.console("test.console");
    assert!(lines.len() > 10, "{lines:?}");
    assert!(lines
        .iter()
        .all(|l| l.len() <= pyreal_plugin_api::engine::CONSOLE_LINE_BYTES));
    assert!(lines.iter().map(String::len).sum::<usize>() <= super::slot::CONSOLE_BYTES);
}

/// A clock on which every entry into a VM takes `step`: each reading is one `step` past the one
/// before (the host reads it as an entry begins and as it ends), and `readings` counts them.
#[derive(Debug)]
struct SteppedClock {
    step: std::time::Duration,
    readings: Rc<Cell<u32>>,
}

impl VmClock for SteppedClock {
    fn now(&self) -> std::time::Duration {
        let n = self.readings.get();
        self.readings.set(n + 1);
        self.step * n
    }
}

/// The entry budget of [`stepped_host`], in milliseconds: far past what any entry here takes, so
/// the VM never stops one and only the host's clock decides the shares of a frame.
const STEPPED_BUDGET_MS: f64 = 10_000.0;

/// The entries a plugin's share of a frame holds on [`stepped_host`]'s clock: two entries' budgets
/// at a quarter of a budget an entry.
const STEPPED_SHARE: u32 = 8;

/// A host on whose clock each entry into a VM takes a quarter of an entry's budget; and the
/// count of its clock's readings, two an entry.
fn stepped_host(packages: Vec<Package>) -> (PluginHost, Rc<Cell<u32>>) {
    let mut config = HostConfig::new("dereth-test", vec![HostCapability::Core]);
    config.limits.call_budget_ms = STEPPED_BUDGET_MS;
    let readings = Rc::new(Cell::new(0));
    let clock = SteppedClock {
        step: std::time::Duration::from_secs_f64(STEPPED_BUDGET_MS / 1000.0 / 4.0),
        readings: Rc::clone(&readings),
    };
    let mut host = PluginHost::new(
        config,
        Box::new(LuauEngine),
        Box::new(StaticSource { packages }),
        Box::new(MemoryStorage::default()),
    )
    .with_vm_clock(Box::new(clock));
    host.load_all();
    (host, readings)
}

/// A clock like [`SteppedClock`] that can make one entry long: armed with a time, it adds that
/// time inside the next entry (between its two readings).
#[derive(Debug)]
struct OneLongEntryClock {
    step: std::time::Duration,
    readings: Rc<Cell<u32>>,
    extra: Rc<Cell<std::time::Duration>>,
    /// The readings until the extra time is added, once armed.
    armed: Rc<Cell<Option<u32>>>,
    added: Cell<std::time::Duration>,
}

impl VmClock for OneLongEntryClock {
    fn now(&self) -> std::time::Duration {
        let n = self.readings.get();
        self.readings.set(n + 1);
        if let Some(left) = self.armed.get() {
            if left == 0 {
                self.added.set(self.added.get() + self.extra.get());
                self.armed.set(None);
            } else {
                self.armed.set(Some(left - 1));
            }
        }
        self.step * n + self.added.get()
    }
}

#[test]
fn a_plugins_long_entry_costs_it_the_frames_after_and_never_turns_it_off() {
    let mut config = HostConfig::new("pyreal-test", vec![HostCapability::Core]);
    config.limits.call_budget_ms = STEPPED_BUDGET_MS;
    let readings = Rc::new(Cell::new(0));
    let extra = Rc::new(Cell::new(std::time::Duration::ZERO));
    let armed = Rc::new(Cell::new(None));
    let step = std::time::Duration::from_secs_f64(STEPPED_BUDGET_MS / 1000.0 / 4.0);
    let clock = OneLongEntryClock {
        step,
        readings: Rc::clone(&readings),
        extra: Rc::clone(&extra),
        armed: Rc::clone(&armed),
        added: Cell::default(),
    };
    let mut host = PluginHost::new(
        config,
        Box::new(LuauEngine),
        Box::new(StaticSource {
            packages: vec![package("test.heavy", "task.every(10, function() end)", "")],
        }),
        Box::new(MemoryStorage::default()),
    )
    .with_vm_clock(Box::new(clock));
    host.load_all();
    let mut h = Harness::new(Vec::new());
    h.host = host;
    let mut entries = || {
        let before = readings.get();
        h.frame();
        assert_eq!(h.host.plugins()[0].status, "running");
        (readings.get() - before) / 2
    };
    entries();
    assert_eq!(entries(), 1, "one timer a frame");
    // The next entry takes ten of the plugin's shares of a frame: it runs to its end, and the
    // plugin sits out the nine frames that time is worth before it has its share again.
    extra.set(step * STEPPED_SHARE * 10);
    armed.set(Some(1));
    assert_eq!(entries(), 1, "the long entry");
    let after: Vec<u32> = (0..12).map(|_| entries()).collect();
    assert_eq!(after[..9], [0; 9], "{after:?}");
    assert!(after[9..].iter().all(|&n| n >= 1), "{after:?}");
}

#[test]
fn a_plugin_may_hold_only_so_many_timers() {
    let mut h = Harness::new(vec![package(
        "test.timers",
        r#"
        local made, refused = 0, nil
        for i = 1, 300 do
            local ok, err = pcall(task.every, 1000, function() end)
            if ok then made = made + 1 else refused = refused or tostring(err) end
        end
        print("made", made, string.find(refused, "at most 256 timers", 1, true) ~= nil)
        "#,
        "",
    )]);
    h.frame();
    assert_eq!(h.console("test.timers"), ["made\t256\ttrue"]);
}

#[test]
fn events_past_a_plugins_share_of_a_frame_wait_in_order_for_the_next() {
    // Thirty one-shot timers due together, each entry a quarter of an entry's budget on the host's
    // clock: each frame delivers the eight that fit in the plugin's share (two budgets), and the
    // rest wait for the next frames, in order.
    let (host, _) = stepped_host(vec![package(
        "test.share",
        r#"
        for i = 1, 30 do
            task.after(100, function() print("t" .. i) end)
        end
        "#,
        "",
    )]);
    let mut h = Harness::new(Vec::new());
    h.host = host;
    let fired = |h: &Harness| -> Vec<String> {
        h.console("test.share")
            .into_iter()
            .filter(|l| l.starts_with('t'))
            .collect()
    };
    h.frame();
    let mut by_frame = Vec::new();
    for _ in 0..8 {
        h.frame();
        by_frame.push(fired(&h).len());
    }
    let from_due: Vec<usize> = by_frame.into_iter().skip_while(|&n| n == 0).collect();
    assert_eq!(
        from_due[..4],
        [8, 16, 24, 30],
        "eight a frame, then the last six"
    );
    assert!(from_due[4..].iter().all(|&n| n == 30), "{from_due:?}");
    assert_eq!(
        fired(&h),
        (1..=30).map(|i| format!("t{i}")).collect::<Vec<_>>(),
        "every one, in order"
    );
    assert_eq!(h.host.plugins()[0].status, "running");
}

#[test]
fn a_plugin_past_its_share_of_frame_after_frame_is_held_to_it_and_keeps_running() {
    // A hundred and fifty repeating timers due every frame, each entry a quarter of an entry's
    // budget on the host's clock: the plugin is held to its share of each frame (eight entries),
    // frame after frame, and is never turned off for it.
    let (host, readings) = stepped_host(vec![package(
        "test.greedy",
        r#"
        for i = 1, 150 do
            task.every(50, function() end)
        end
        "#,
        "",
    )]);
    let mut h = Harness::new(Vec::new());
    h.host = host;
    h.frame();
    let mut entries = Vec::new();
    for _ in 0..60 {
        let before = readings.get();
        h.frame();
        entries.push((readings.get() - before) / 2);
    }
    assert_eq!(entries, [STEPPED_SHARE; 60], "its share of each frame");
    let info = &h.host.plugins()[0];
    assert_eq!(info.status, "running", "{:?}", info.reason);
}

///
/// The plugins the host finds are listed off and load only once the player ticks each, by command
/// or the panel's button; the host remembers which are ticked, so a client started again over the
/// same files loads those and no other, and unticking one unloads it. A plugin of the same id
/// among the ones named to load is that one, and is not listed as found.
#[test]
fn a_found_plugin_is_listed_off_until_the_player_ticks_it_and_the_host_remembers() {
    let storage = Shared::default();
    let found = || {
        vec![
            package("test.extra", r#"print("extra up")"#, ""),
            package("test.other", r#"print("other up")"#, ""),
            package("test.mine", r#"print("found copy")"#, ""),
        ]
    };
    let own = || vec![package("test.mine", r#"print("my copy")"#, "")];
    let mut h = Harness::new_with(own(), Some(found()), storage.clone());
    h.frame();
    let ids = |h: &Harness| -> Vec<String> { h.host.plugins().into_iter().map(|p| p.id).collect() };
    assert_eq!(
        ids(&h),
        ["test.mine"],
        "only the one named to load is loaded"
    );
    assert_eq!(h.console("test.mine"), ["my copy"]);
    let listed: Vec<(String, bool)> = h.host.found().into_iter().map(|b| (b.id, b.on)).collect();
    assert_eq!(
        listed,
        [
            ("test.extra".to_owned(), false),
            ("test.other".to_owned(), false)
        ]
    );
    h.frame_with(0.05, &[], &[typed("plugin", "list")]);
    assert!(
        h.printed_text()
            .iter()
            .any(|l| l.contains("test.extra 1.0.0 disabled (/plugin enable test.extra)")),
        "{:?}",
        h.printed_text()
    );
    // Ticked, by command: loaded at the next frame.
    h.frame_with(0.05, &[], &[typed("plugin", "enable test.extra")]);
    h.frame();
    assert_eq!(ids(&h), ["test.mine", "test.extra"]);
    assert_eq!(h.console("test.extra"), ["extra up"]);
    // Ticked by the panel's button, with the row chosen.
    h.host.show_panel();
    let text = h
        .host
        .window(super::HOST_ID, super::PANEL)
        .map(|w| w.tree.dump())
        .unwrap_or_default();
    assert!(
        text.contains(r#""text":"\"Test test.other\""},"1.0.0","disabled"]"#)
            && text.contains("\"Enable\""),
        "{text}"
    );
    // The panel lists the loaded plugins, then the ones that are off: test.other is the third.
    h.host
        .ui_input(
            "dereth.plugins",
            "panel",
            UiInput::Select {
                node: "plugins".into(),
                rows: vec![3],
                column: None,
            },
        )
        .expect("chosen");
    h.host
        .ui_input(
            "dereth.plugins",
            "panel",
            UiInput::Click {
                node: "enable".into(),
            },
        )
        .expect("clicked");
    h.frame();
    assert_eq!(ids(&h), ["test.mine", "test.extra", "test.other"]);
    // Started again over the same files: the two ticked load, and no other found one.
    let mut again = Harness::new_with(own(), Some(found()), storage.clone());
    again.frame();
    assert_eq!(ids(&again), ["test.mine", "test.extra", "test.other"]);
    // Unticked: unloaded, and not loaded at the next start.
    again.frame_with(0.05, &[], &[typed("plugin", "disable test.extra")]);
    again.frame();
    assert_eq!(ids(&again), ["test.mine", "test.other"]);
    let mut third = Harness::new_with(own(), Some(found()), storage);
    third.frame();
    assert_eq!(ids(&third), ["test.mine", "test.other"]);
    // Only a found plugin is ticked this way.
    third.frame_with(0.05, &[], &[typed("plugin", "enable test.nothing")]);
    assert!(third
        .printed_text()
        .iter()
        .any(|l| l.contains("no plugin test.nothing was found")));
}

/// The host's own command is the client's from the first frame, with nothing to turn on first and
/// nothing loaded or named to load: `/plugin` opens the plugin panel, which lists the found
/// plugins off, and none of them loads until the player ticks it; a tick by command loads it.
/// With no plugin at all the command is still claimed, and the panel opens to say there is none.
#[test]
fn the_plugin_command_opens_the_panel_with_nothing_to_turn_on_first() {
    let found = vec![
        package("test.extra", r#"print("extra up")"#, ""),
        package("test.other", r#"print("other up")"#, ""),
    ];
    let ids = |h: &Harness| -> Vec<String> { h.host.plugins().into_iter().map(|p| p.id).collect() };
    let mut h = Harness::new_with(Vec::new(), Some(found), Shared::default());
    h.frame();
    assert!(
        h.verbs.iter().any(|v| v == super::HOST_VERB),
        "the host claims its command: {:?}",
        h.verbs
    );
    for _ in 0..3 {
        h.frame();
    }
    assert!(ids(&h).is_empty(), "nothing loads untold: {:?}", ids(&h));
    h.frame_with(0.05, &[], &[typed("plugin", "")]);
    let panel = h
        .host
        .window(super::HOST_ID, super::PANEL)
        .expect("the panel opens");
    assert!(panel.open);
    let text = panel.tree.dump();
    assert!(
        text.contains(r#""text":"\"Test test.extra\""},"1.0.0","disabled"]"#)
            && text.contains(r#""text":"\"Test test.other\""},"1.0.0","disabled"]"#),
        "{text}"
    );
    h.frame_with(0.05, &[], &[typed("plugin", "enable test.other")]);
    h.frame();
    assert_eq!(ids(&h), ["test.other"]);

    // Nothing found and nothing named: the command is the client's all the same.
    let mut none = Harness::new(Vec::new());
    none.frame();
    assert!(
        none.verbs.iter().any(|v| v == super::HOST_VERB),
        "{:?}",
        none.verbs
    );
    none.frame_with(0.05, &[], &[typed("plugin", "")]);
    let dump = none
        .host
        .window(super::HOST_ID, super::PANEL)
        .filter(|w| w.open)
        .map(|w| w.tree.dump())
        .unwrap_or_default();
    assert!(dump.contains("text=\"No plugins yet.\""), "{dump}");
}

/// A plugin a launcher offers (one it installed, or one in the player's own folders it lists) is
/// ticked the first time the host sees it, and loads with no tick from the player; one found any
/// other way waits for its tick. After that the player's tick decides: an offered plugin they
/// untick stays off at the next start though it is offered still, and one that replaces a plugin
/// they unticked is not ticked for them. A launcher's offer of an id ticks the copy listed, from
/// whichever source lists it first.
#[test]
fn a_plugin_a_launcher_offers_is_ticked_at_first_and_an_untick_is_kept() {
    let storage = Shared::default();
    let found = || {
        vec![
            package("test.found", r#"print("found up")"#, ""),
            package("test.both", r#"print("folder copy")"#, ""),
        ]
    };
    let offered = |more: Vec<Package>| {
        let mut v = vec![
            package("test.offered", r#"print("offered up")"#, ""),
            package("test.both", r#"print("launcher copy")"#, ""),
        ];
        v.extend(more);
        v
    };
    let ids = |h: &Harness| -> Vec<String> { h.host.plugins().into_iter().map(|p| p.id).collect() };
    let ticks = |h: &Harness| -> Vec<(String, bool)> {
        h.host.found().into_iter().map(|b| (b.id, b.on)).collect()
    };
    let mut h = Harness::launched(found(), offered(Vec::new()), storage.clone());
    h.frame();
    h.frame();
    assert_eq!(
        ticks(&h),
        [
            ("test.found".to_owned(), false),
            ("test.both".to_owned(), true),
            ("test.offered".to_owned(), true)
        ]
    );
    assert_eq!(ids(&h), ["test.both", "test.offered"]);
    assert_eq!(
        h.console("test.both"),
        ["folder copy"],
        "the copy listed first"
    );
    // Unticked: unloaded, and kept off at the next start.
    h.frame_with(0.05, &[], &[typed("plugin", "disable test.offered")]);
    h.frame();
    assert_eq!(ids(&h), ["test.both"]);
    drop(h);
    let renamed = package(
        "test.renamed",
        r#"print("renamed up")"#,
        "replaces = [\"test.offered\"]\n",
    );
    let mut again = Harness::launched(found(), offered(vec![renamed]), storage.clone());
    again.frame();
    again.frame();
    assert_eq!(ids(&again), ["test.both"], "{:?}", again.printed_text());
    assert_eq!(
        ticks(&again),
        [
            ("test.found".to_owned(), false),
            ("test.both".to_owned(), true),
            ("test.offered".to_owned(), false),
            ("test.renamed".to_owned(), false)
        ]
    );
    // Ticked again by the player: on at every start from then.
    again.frame_with(0.05, &[], &[typed("plugin", "enable test.offered")]);
    again.frame();
    assert_eq!(ids(&again), ["test.both", "test.offered"]);
    drop(again);
    let mut third = Harness::launched(found(), offered(Vec::new()), storage);
    third.frame();
    third.frame();
    assert_eq!(ids(&third), ["test.both", "test.offered"]);
}

/// A plugin that replaces an earlier one (a new id) is turned on where the player had turned the
/// earlier one on, and opens its stores from the earlier one's where it has none of its own,
/// keeping them under its own id from then on.
#[test]
fn a_plugin_that_replaces_another_is_on_where_it_was_and_keeps_its_stores() {
    let storage = Shared::default();
    storage.0.borrow_mut().save(
        super::HOST_ID,
        super::TICKED_SCOPE,
        r#"{"test.oldname":true}"#,
    );
    storage.0.borrow_mut().save(
        "test.oldname",
        "character:unknown::Tester",
        r#"{"words":["spam"]}"#,
    );
    let src = r#"
        on("session.login", function()
            print("words", table.concat(store.character.words or {}, ","))
            store.character.seen = true
        end)
    "#;
    let found = || {
        vec![package(
            "test.newname",
            src,
            "replaces = [\"test.oldname\"]\n",
        )]
    };
    let mut h = Harness::new_with(Vec::new(), Some(found()), storage.clone());
    h.frame();
    let ids: Vec<String> = h.host.plugins().into_iter().map(|p| p.id).collect();
    assert_eq!(ids, ["test.newname"], "on, as the earlier one was");
    assert!(h
        .host
        .found()
        .iter()
        .any(|b| b.id == "test.newname" && b.on));
    h.login();
    assert_eq!(
        h.console("test.newname"),
        ["words\tspam"],
        "the earlier one's store"
    );
    h.view.player = None;
    h.frame();
    let saved = storage.0.borrow().saved.clone();
    let own = saved
        .get(&(
            "test.newname".to_owned(),
            "character:unknown::Tester".to_owned(),
        ))
        .cloned()
        .unwrap_or_default();
    assert!(
        own.contains("spam") && own.contains("seen"),
        "kept under its own id: {own}"
    );
    assert_eq!(
        saved
            .get(&(
                "test.oldname".to_owned(),
                "character:unknown::Tester".to_owned()
            ))
            .map(String::as_str),
        Some(r#"{"words":["spam"]}"#),
        "the earlier one's is left as it was"
    );
    assert!(
        saved
            .get(&(super::HOST_ID.to_owned(), super::TICKED_SCOPE.to_owned()))
            .is_some_and(|t| t.contains("test.newname")),
        "on, remembered under its own id"
    );
}

/// The plugin's windows of its own drawing: a frame whose triangles a Luau buffer holds is kept
/// as the plugin's last, its texture is told the presentation once, the area the windows are
/// drawn in reaches the plugin as `ui.immediate.screen`, and a reload lets its textures go. A
/// frame its bytes do not hold is refused and the last one stays; a host without the capability
/// refuses the frame.
#[test]
fn a_plugins_own_windows_are_kept_from_its_frames_and_its_textures_told_once() {
    const MAIN: &str = r#"
    local function frame(n)
        local data = buffer.create(4 * 20 + 6 * 4)
        local corners = { { 10, 20 }, { 110, 20 }, { 110, 70 }, { 10, 70 } }
        for i, c in ipairs(corners) do
            local at = (i - 1) * 20
            buffer.writef32(data, at, c[1])
            buffer.writef32(data, at + 4, c[2])
            buffer.writef32(data, at + 8, 0)
            buffer.writef32(data, at + 12, 0)
            buffer.writeu32(data, at + 16, 0xFFFFFFFF)
        end
        for i, v in ipairs({ 0, 1, 2, 0, 2, 3 }) do
            buffer.writeu32(data, 80 + (i - 1) * 4, v)
        end
        ui.immediate.frame({ windows = { {
            id = 1, rect = { 10, 20, 100, 50 }, captures = { pointer = true },
            lists = { {
                vertices = { at = 0, len = 80 }, indices = { at = 80, len = n * 4 },
                commands = { { clip = { 10, 20, 110, 70 }, texture = 7, first = 0, count = 6 } },
            } },
        } } }, data)
    end
    ui.immediate.texture(7, 2, 2, buffer.create(16))
    frame(6)
    on("ui.immediate.screen", function(e) print(e.width, e.height, e.scale) end)
    commands.add("short", "a frame its bytes do not hold", function()
        local ok, why = pcall(frame, 9)
        print(ok, why)
    end)
    "#;
    let mut h = Harness::offering(
        vec![package("test.imm", MAIN, "")],
        None,
        Shared::default(),
        &[HostCapability::UiImmediate],
    );
    h.frame();
    assert_eq!(h.console("test.imm"), Vec::<String>::new());
    let frames = h.host.immediate_frames();
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].0, "test.imm");
    assert_eq!(frames[0].1.windows[0].lists[0].indices, [0, 1, 2, 0, 2, 3]);
    let mut seen = Vec::new();
    h.host
        .take_immediate_textures(&mut |p, id, t| seen.push((p.to_owned(), id, t.map(|t| t.width))));
    assert_eq!(seen, [("test.imm".to_owned(), 7, Some(2))]);
    seen.clear();
    h.host
        .take_immediate_textures(&mut |p, id, t| seen.push((p.to_owned(), id, t.map(|t| t.width))));
    assert!(seen.is_empty(), "told once");

    h.host.set_immediate_screen(800.0, 600.0, 1.5);
    h.host.set_immediate_screen(800.0, 600.0, 1.5);
    h.frame();
    assert_eq!(
        h.console("test.imm"),
        ["800\t600\t1.5"],
        "once, for one change"
    );

    h.frame_with(0.1, &[], &[typed("short", "")]);
    let said = h.console("test.imm");
    assert!(
        said.last()
            .is_some_and(|l| l.starts_with("false") && l.contains("past the frame's bytes")),
        "{said:?}"
    );
    assert_eq!(h.host.immediate_frames().len(), 1, "the last frame stays");

    h.host.reload_all();
    h.frame();
    h.host
        .take_immediate_textures(&mut |p, id, t| seen.push((p.to_owned(), id, t.map(|t| t.width))));
    // The old instance's texture let go, the new one's made.
    assert!(seen.contains(&("test.imm".to_owned(), 7, None)), "{seen:?}");
    assert!(
        seen.contains(&("test.imm".to_owned(), 7, Some(2))),
        "{seen:?}"
    );

    let mut plain = Harness::new(vec![package("test.imm", MAIN, "")]);
    plain.frame();
    assert!(plain.host.immediate_frames().is_empty());
    assert!(
        plain
            .console("test.imm")
            .iter()
            .any(|l| l.contains("no ui.immediate")),
        "{:?}",
        plain.console("test.imm")
    );
}

/// A game object let go over a plugin's window of its own drawing reaches the plugin only where
/// the window is drawn: over a window that takes the pointer but shows nothing there (a texture
/// wholly transparent), the drop is the host's, and the plugin hears nothing and gets no
/// activation, from the drop or from the pointer brought there; over a part it draws, it hears the
/// drop, a gesture.
#[test]
fn a_drop_reaches_a_plugins_own_window_only_where_it_is_drawn() {
    const MAIN: &str = r#"
    local function quad(data, at, x, y, w, h)
        for i, c in ipairs({ { x, y }, { x + w, y }, { x + w, y + h }, { x, y + h } }) do
            buffer.writef32(data, at + (i - 1) * 20, c[1])
            buffer.writef32(data, at + (i - 1) * 20 + 4, c[2])
            buffer.writeu32(data, at + (i - 1) * 20 + 16, 0xFFFFFFFF)
        end
    end
    local white = buffer.create(4)
    buffer.writeu32(white, 0, 0xFFFFFFFF)
    ui.immediate.texture(7, 1, 1, white)
    ui.immediate.texture(8, 1, 1)
    local data = buffer.create(2 * 80 + 24)
    quad(data, 0, 100, 100, 50, 50)
    quad(data, 80, 0, 0, 800, 600)
    for i, v in ipairs({ 0, 1, 2, 0, 2, 3 }) do
        buffer.writeu32(data, 160 + (i - 1) * 4, v)
    end
    local function window(id, rect, at, texture)
        return {
            id = id, rect = rect, captures = { pointer = true },
            lists = { {
                vertices = { at = at, len = 80 }, indices = { at = 160, len = 24 },
                commands = { { clip = { 0, 0, 800, 600 }, texture = texture, first = 0, count = 6 } },
            } },
        }
    end
    ui.immediate.frame({ windows = {
        window(1, { 100, 100, 50, 50 }, 0, 7),
        window(2, { 0, 0, 800, 600 }, 80, 8),
    } }, data)
    on("ui.dropped", function(e)
        print("dropped", e.window, e.object, permissions.activation() > 0)
    end)
    "#;
    let mut h = Harness::offering(
        vec![package("test.imm", MAIN, "")],
        None,
        Shared::default(),
        &[HostCapability::UiImmediate, HostCapability::UiDrag],
    );
    h.frame();
    h.host.set_immediate_screen(800.0, 600.0, 1.0);
    h.frame();
    let active = |h: &Harness| h.host.plugins[0].state.activation_until >= h.host.now;
    assert!(!active(&h));
    assert!(!h.host.immediate_pointer_moved(400.0, 300.0));
    assert!(
        !h.host.drop_object(0x8000_0060, 400.0, 300.0),
        "over the transparent window: the host's"
    );
    h.frame();
    assert!(h.console("test.imm").is_empty());
    assert!(!active(&h), "no activation");
    assert!(h.host.immediate_pointer_moved(120.0, 120.0));
    assert!(h.host.drop_object(0x8000_0060, 120.0, 120.0));
    h.frame();
    assert_eq!(h.console("test.imm"), ["dropped\t1\t2147483744\ttrue"]);
}

/// Only a click or a change on a plugin's window of its own drawing is a gesture: the pointer
/// moving over the window, drawn and seen, and leaving it reach the plugin but give it no
/// activation; a press on it does.
#[test]
fn the_pointer_over_a_plugins_own_window_is_no_gesture_and_a_press_on_it_is() {
    const MAIN: &str = r#"
    local white = buffer.create(4)
    buffer.writeu32(white, 0, 0xFFFFFFFF)
    ui.immediate.texture(7, 1, 1, white)
    local data = buffer.create(4 * 20 + 6 * 4)
    for i, c in ipairs({ { 10, 20 }, { 110, 20 }, { 110, 70 }, { 10, 70 } }) do
        buffer.writef32(data, (i - 1) * 20, c[1])
        buffer.writef32(data, (i - 1) * 20 + 4, c[2])
        buffer.writeu32(data, (i - 1) * 20 + 16, 0xFFFFFFFF)
    end
    for i, v in ipairs({ 0, 1, 2, 0, 2, 3 }) do
        buffer.writeu32(data, 80 + (i - 1) * 4, v)
    end
    ui.immediate.frame({ windows = { {
        id = 4, rect = { 10, 20, 100, 50 }, captures = { pointer = true, keyboard = true },
        lists = { {
            vertices = { at = 0, len = 80 }, indices = { at = 80, len = 24 },
            commands = { { clip = { 10, 20, 110, 70 }, texture = 7, first = 0, count = 6 } },
        } },
    } } }, data)
    on("ui.immediate.input", function(e)
        print(e.kind, permissions.activation() > 0)
    end)
    "#;
    use pyreal_plugin_immediate::Button;
    let mut h = Harness::offering(
        vec![package("test.imm", MAIN, "")],
        None,
        Shared::default(),
        &[HostCapability::UiImmediate],
    );
    h.frame();
    h.host.set_immediate_screen(800.0, 600.0, 1.0);
    h.frame();
    assert!(h.host.immediate_pointer_moved(40.0, 40.0));
    assert!(h.host.immediate_pointer_moved(50.0, 40.0));
    h.frame();
    assert!(!h.host.immediate_pointer_moved(400.0, 300.0));
    h.frame();
    assert_eq!(
        h.console("test.imm"),
        ["move\tfalse", "move\tfalse", "left\tfalse"],
        "moves over the window and leaving it: no gesture"
    );
    h.host.immediate_pointer_moved(40.0, 40.0);
    assert!(h.host.immediate_button(Button::Left, true));
    assert!(h.host.immediate_button(Button::Left, false));
    h.frame();
    assert_eq!(
        h.console("test.imm")[3..],
        ["move\ttrue", "focus\ttrue", "down\ttrue", "up\ttrue"],
        "a press is a gesture"
    );
}

/// The end of a drag a plugin started is no gesture of its own: ended on the host's windows,
/// given up, or let go over another plugin's window, it gives the plugin no activation (the
/// other plugin hears the drop, a gesture of its); let go over the plugin's own window, it is a
/// drop there, and that is a gesture.
#[test]
fn a_drag_a_plugin_started_ending_elsewhere_is_no_gesture_of_its() {
    const MAIN: &str = r#"
    local X = __X__
    local white = buffer.create(4)
    buffer.writeu32(white, 0, 0xFFFFFFFF)
    ui.immediate.texture(7, 1, 1, white)
    local data = buffer.create(4 * 20 + 6 * 4)
    for i, c in ipairs({ { X, 20 }, { X + 100, 20 }, { X + 100, 70 }, { X, 70 } }) do
        buffer.writef32(data, (i - 1) * 20, c[1])
        buffer.writef32(data, (i - 1) * 20 + 4, c[2])
        buffer.writeu32(data, (i - 1) * 20 + 16, 0xFFFFFFFF)
    end
    for i, v in ipairs({ 0, 1, 2, 0, 2, 3 }) do
        buffer.writeu32(data, 80 + (i - 1) * 4, v)
    end
    ui.immediate.frame({ windows = { {
        id = 1, rect = { X, 20, 100, 50 }, captures = { pointer = true },
        lists = { {
            vertices = { at = 0, len = 80 }, indices = { at = 80, len = 24 },
            commands = { { clip = { X, 20, X + 100, 70 }, texture = 7, first = 0, count = 6 } },
        } },
    } } }, data)
    local next = 0x80000060
    on("ui.immediate.input", function(e)
        if e.kind == "down" then
            next = next + 1
            ui.drag(next)
        end
    end)
    on("ui.drag_ended", function(e)
        print("ended", e.outcome, permissions.activation() > 0)
    end)
    on("ui.dropped", function(e)
        print("dropped", permissions.activation() > 0)
    end)
    "#;
    use pyreal_plugin_immediate::Button;
    let mut h = Harness::offering(
        vec![
            package("test.a", &MAIN.replace("__X__", "10"), ""),
            package("test.b", &MAIN.replace("__X__", "300"), ""),
        ],
        None,
        Shared::default(),
        &[HostCapability::UiImmediate, HostCapability::UiDrag],
    );
    h.frame();
    h.host.set_immediate_screen(800.0, 600.0, 1.0);
    h.frame();
    // A drag begun from a press on plugin a's window, which a's own activation from the press
    // has outlasted.
    let drag = |h: &mut Harness| {
        h.host.immediate_pointer_moved(40.0, 40.0);
        h.host.immediate_button(Button::Left, true);
        h.frame();
        let asked = h.host.take_drag_requests();
        assert_eq!(asked.len(), 1, "{asked:?}");
        h.host.immediate_button(Button::Left, false);
        h.frame();
        h.frame_with(31.0, &[], &[]);
        asked[0].1
    };
    let object = drag(&mut h);
    h.host.drag_ended(object, true);
    h.frame();
    let object = drag(&mut h);
    h.host.drag_ended(object, false);
    h.frame();
    let object = drag(&mut h);
    assert!(h.host.drop_object(object, 340.0, 40.0), "over b's window");
    h.frame();
    assert_eq!(h.console("test.b"), ["dropped\ttrue"]);
    let object = drag(&mut h);
    assert!(
        h.host.drop_object(object, 40.0, 40.0),
        "over a's own window"
    );
    h.frame();
    assert_eq!(
        h.console("test.a"),
        [
            "ended\thost\tfalse",
            "ended\tcancelled\tfalse",
            "ended\tplugin\tfalse",
            "dropped\ttrue",
            "ended\tplugin\ttrue",
        ]
    );
}

/// The player's input on a plugin's window of its own drawing: the pointer over it and a press on
/// it reach the plugin at the next frame in its logical pixels and are kept from the game, a press
/// off it is the game's and takes the focus away; keys and text reach it only while it has the
/// focus and takes them; it copies to the clipboard only with the focus; a host without the text
/// capability tells no text.
#[test]
fn input_on_a_plugins_own_window_reaches_it_only_as_its_captures_say() {
    const MAIN: &str = r#"
    local white = buffer.create(4)
    buffer.writeu32(white, 0, 0xFFFFFFFF)
    ui.immediate.texture(7, 1, 1, white)
    local data = buffer.create(4 * 20 + 6 * 4)
    for i, c in ipairs({ { 10, 20 }, { 110, 20 }, { 110, 70 }, { 10, 70 } }) do
        buffer.writef32(data, (i - 1) * 20, c[1])
        buffer.writef32(data, (i - 1) * 20 + 4, c[2])
        buffer.writeu32(data, (i - 1) * 20 + 16, 0xFFFFFFFF)
    end
    for i, v in ipairs({ 0, 1, 2, 0, 2, 3 }) do
        buffer.writeu32(data, 80 + (i - 1) * 4, v)
    end
    ui.immediate.frame({ windows = { {
        id = 4, rect = { 10, 20, 100, 50 },
        captures = { pointer = true, keyboard = true, text = true },
        cursor = "text", lists = { {
            vertices = { at = 0, len = 80 }, indices = { at = 80, len = 24 },
            commands = { { clip = { 10, 20, 110, 70 }, texture = 7, first = 0, count = 6 } },
        } },
    } } }, data)
    on("ui.immediate.input", function(e)
        print(e.window, e.kind, e.x, e.y, e.button, e.key, e.text)
        if e.kind == "text" then
            local ok, why = pcall(ui.immediate.copy, "copied " .. e.text)
            print("copy", ok, why)
        end
    end)
    commands.add("copy", "copy without the focus", function()
        local ok, why = pcall(ui.immediate.copy, "x")
        print("copy", ok, why)
    end)
    "#;
    use pyreal_plugin_immediate::{Button, Mods};
    let mut h = Harness::offering(
        vec![package("test.imm", MAIN, "")],
        None,
        Shared::default(),
        &[HostCapability::UiImmediate, HostCapability::UiImmediateText],
    );
    h.frame();
    h.host.set_immediate_screen(800.0, 600.0, 2.0);
    h.frame();
    // (40, 60) on the screen is (20, 30) of the plugin's: on its window.
    assert!(h.host.immediate_pointer_moved(40.0, 60.0));
    assert_eq!(
        h.host.immediate_cursor(),
        Some(pyreal_plugin_immediate::Cursor::Text)
    );
    assert!(h.host.immediate_button(Button::Left, true));
    assert!(h.host.immediate_button(Button::Left, false));
    assert!(h.host.immediate_key("a", true, Mods::default()));
    assert!(h.host.immediate_text("a"));
    assert!(h.host.immediate_wants_paste());
    assert!(h.host.immediate_paste("pasted"));
    h.frame();
    assert_eq!(
        h.console("test.imm"),
        [
            "4\tmove\t20\t30\tnil\tnil\tnil",
            "4\tfocus\tnil\tnil\tnil\tnil\tnil",
            "4\tdown\t20\t30\tleft\tnil\tnil",
            "4\tup\t20\t30\tleft\tnil\tnil",
            "4\tkey\tnil\tnil\tnil\ta\tnil",
            "4\ttext\tnil\tnil\tnil\tnil\ta",
            "copy\ttrue\tnil",
            "4\tpaste\tnil\tnil\tnil\tnil\tpasted",
        ]
    );
    assert_eq!(h.host.take_immediate_copies(), ["copied a"]);
    // A press off the window is the game's, and takes the focus away: keys go to the game.
    assert!(!h.host.immediate_pointer_moved(600.0, 500.0));
    assert!(!h.host.immediate_button(Button::Left, true));
    assert!(!h.host.immediate_key("a", true, Mods::default()));
    assert!(!h.host.immediate_text("a"));
    h.frame_with(0.1, &[], &[typed("copy", "")]);
    let said = h.console("test.imm");
    assert!(
        said.iter().any(|l| l == "4\tleft\tnil\tnil\tnil\tnil\tnil"),
        "{said:?}"
    );
    assert!(
        said.iter().any(|l| l == "4\tblur\tnil\tnil\tnil\tnil\tnil"),
        "{said:?}"
    );
    assert!(
        said.iter()
            .any(|l| l.starts_with("copy\tfalse") && l.contains("the focus")),
        "{said:?}"
    );
    assert!(h.host.take_immediate_copies().is_empty());

    // Without the text capability, the window takes the keys but no text.
    let mut plain = Harness::offering(
        vec![package("test.imm", MAIN, "")],
        None,
        Shared::default(),
        &[HostCapability::UiImmediate],
    );
    plain.frame();
    plain.host.set_immediate_screen(800.0, 600.0, 1.0);
    plain.host.immediate_pointer_moved(20.0, 30.0);
    plain.host.immediate_button(Button::Left, true);
    assert!(plain.host.immediate_key("a", true, Mods::default()));
    assert!(!plain.host.immediate_text("a"));
    assert!(!plain.host.immediate_wants_paste());
}

/// A plugin hears the area its own windows are drawn in once it is active: one loaded while its
/// context does not hold hears it when the context begins, once, and a change of the area while
/// it is inactive reaches it then and not before.
#[test]
fn a_plugin_hears_the_screen_once_it_is_active_and_not_before() {
    const MAIN: &str = r#"
    on("ui.immediate.screen", function(e) print("screen", e.width, e.height) end)
    "#;
    let mut h = Harness::offering(
        vec![
            package("test.world", MAIN, "contexts = [\"world\"]\n"),
            package("test.pre", MAIN, "contexts = [\"pregame\"]\n"),
        ],
        None,
        Shared::default(),
        &[HostCapability::UiImmediate],
    );
    h.host.set_immediate_screen(800.0, 600.0, 1.0);
    for _ in 0..3 {
        h.frame();
    }
    assert_eq!(h.console("test.pre"), ["screen\t800\t600"]);
    assert!(h.console("test.world").is_empty(), "not while inactive");
    h.host.set_immediate_screen(1024.0, 768.0, 1.0);
    h.frame();
    assert_eq!(
        h.console("test.pre"),
        ["screen\t800\t600", "screen\t1024\t768"]
    );
    assert!(h.console("test.world").is_empty(), "not while inactive");
    h.view.player = Some(0x5000_0001);
    h.login();
    for _ in 0..3 {
        h.frame();
    }
    assert_eq!(
        h.console("test.world"),
        ["screen\t1024\t768"],
        "once, as it became active"
    );
}

/// The mark the last frame put on `request`, which it asked for once.
fn mark_of(
    h: &Harness,
    request: &pyreal_client_contract::UiRequest,
) -> Option<pyreal_client_contract::feedback::RequestTag> {
    let marks: Vec<_> = h.requests.iter().filter(|(r, _)| r == request).collect();
    assert_eq!(marks.len(), 1, "asked once: {:?}", h.requests);
    marks[0].1
}

/// A local line the client printed as `request` was carried out: it carries the request's mark.
fn printed_for(
    h: &Harness,
    request: &pyreal_client_contract::UiRequest,
    text: &str,
) -> ChatMessage {
    let mut l = line(0x1A, text);
    l.feedback = pyreal_client_contract::feedback::Feedback::WARNING.caused_by(mark_of(h, request));
    l
}

/// A line the client printed as it carried out a plugin's action names that action; the
/// client's own line in the same frame, a server's line, and a line printed for no request name
/// none, whenever they arrive.
/// Behaviour: plugins.chat.a-line-the-client-prints-for-a-plugins-action-names-the-action
#[test]
fn a_line_the_client_prints_for_a_plugins_action_names_the_action() {
    use pyreal_client_contract::UiRequest;
    let mut h = Harness::new(vec![package(
        "test.own",
        r#"
local asked
on("chat.line", function(e) print("line", e.text, e.action ~= nil and e.action == asked) end)
commands.add("go", "asks", function() asked = act.select(7).id end)
"#,
        "",
    )]);
    h.login();
    h.world.player = Some(ObjectId(0x5000_0001));
    h.frame_with(0.05, &[], &[typed("go", "")]);
    let own = printed_for(&h, &UiRequest::Select(ObjectId(7)), "Casting a spell");
    let mut players = line(0x1A, "The player's own line");
    players.feedback = pyreal_client_contract::feedback::Feedback::WARNING;
    h.frame_with(0.05, &[own.clone(), players, line(0, "A server line")], &[]);
    h.frame_with(0.05, &[own], &[]);
    assert_eq!(
        h.console("test.own"),
        [
            "line\tCasting a spell\ttrue",
            "line\tThe player's own line\tfalse",
            "line\tA server line\tfalse",
            "line\tCasting a spell\ttrue",
        ]
    );
}

/// One floor under the world's light for every plugin: the last one set stands, whichever plugin
/// set it; it goes when the plugin that set it stops (unloaded here), and stays when a plugin whose
/// floor was replaced stops.
#[test]
fn the_last_floor_set_under_the_worlds_light_stands_until_its_plugin_stops() {
    let mut h = Harness::offering(
        vec![
            package("test.a", "game.light_floor(0x101010)", ""),
            package(
                "test.b",
                "task.after(100, function() game.light_floor(0x202020) end)",
                "",
            ),
        ],
        None,
        Shared::default(),
        &[HostCapability::WorldLight],
    );
    h.frame();
    assert_eq!(h.light_floor, 0x10_1010, "a's, set first");
    h.frame_with(0.15, &[], &[]);
    assert_eq!(h.light_floor, 0x20_2020, "b's, set last");
    h.host.request_unload("test.a");
    h.frame();
    assert!(h.host.console("test.a").is_none(), "a is gone");
    assert_eq!(h.light_floor, 0x20_2020, "a stopping leaves b's floor");
    h.host.request_unload("test.b");
    h.frame();
    assert_eq!(h.light_floor, 0, "b's floor goes with it");
}

/// A plugin reads the light the world is drawn with, the light without the floor and the floor,
/// the floor drawn from the frame after it was set; nothing while no world is drawn.
#[test]
fn a_plugin_reads_the_worlds_light_with_and_without_its_floor() {
    let mut h = Harness::offering(
        vec![package(
            "test.lit",
            r#"
local function show(what)
    local l = game.light()
    if l then
        print(what, string.format("%06X %06X %06X", l.ambient, l.without_floor, l.floor))
    else
        print(what, "none")
    end
end
show("loaded")
task.after(100, function()
    show("before")
    game.light_floor(0x383820)
    show("at once")
end)
task.after(200, function() show("next") end)
"#,
            "",
        )],
        None,
        Shared::default(),
        &[HostCapability::WorldLight],
    );
    h.frame();
    h.light = Some(0x33_3333);
    h.frame_with(0.15, &[], &[]);
    h.frame_with(0.1, &[], &[]);
    assert_eq!(
        h.console("test.lit"),
        [
            "loaded\tnone",
            "before\t333333 333333 000000",
            "at once\t333333 333333 383820",
            "next\t383833 333333 383820",
        ]
    );
}

/// The client's own floor (RynthVision's light) is drawn with a plugin's, the brighter of the two
/// a channel, and a plugin still reads its own floor alone.
#[test]
fn the_clients_own_light_is_drawn_with_a_plugins_floor() {
    let mut h = Harness::offering(
        vec![package(
            "test.lit",
            r#"
game.light_floor(0x402010)
task.after(150, function() print(string.format("%06X", game.light().floor)) end)
"#,
            "",
        )],
        None,
        Shared::default(),
        &[HostCapability::WorldLight],
    );
    h.host.set_own_light(0x30_3030);
    h.light = Some(0x33_3333);
    h.frame();
    assert_eq!(h.light_floor, 0x40_3030);
    h.frame_with(0.2, &[], &[]);
    assert_eq!(h.console("test.lit"), ["402010"]);
    h.host.set_own_light(0);
    h.frame();
    assert_eq!(h.light_floor, 0x40_2010);
}

/// A host that does not offer `world.light` (one that draws nothing) refuses a floor and a read
/// of the world's light, naming the capability, and asks for no floor.
#[test]
fn a_host_without_the_world_light_refuses_its_floor_and_its_read() {
    let mut h = Harness::offering(
        vec![package(
            "test.dark",
            r#"
print("has", host.has("world.light"))
for _, f in ipairs({ function() game.light_floor(0x383838) end, function() return game.light() end }) do
    local ok, err = pcall(f)
    print(ok, string.find(tostring(err), "world.light", 1, true) ~= nil)
end
"#,
            "",
        )],
        None,
        Shared::default(),
        &[],
    );
    h.light = Some(0x33_3333);
    h.frame();
    assert_eq!(
        h.console("test.dark"),
        ["has\tfalse", "false\ttrue", "false\ttrue"]
    );
    assert_eq!(h.light_floor, 0);
}

/// The camera controls a plugin holds are let go of when it stops (a reload here): the camera is
/// never left turning for a plugin that is gone.
#[test]
fn a_plugins_held_camera_controls_are_let_go_of_when_it_stops() {
    use pyreal_client_runtime::frame_hook::CameraKey;
    let mut h = Harness::offering(
        vec![package(
            "test.cam",
            r#"ui.camera("turn_left", true) ui.camera("raise", true) ui.camera("closer", true) ui.camera("closer", false)"#,
            "[permissions]\n\"ui.camera\" = \"Turns the camera.\"\n",
        )],
        None,
        Shared::default(),
        &[HostCapability::UiCamera],
    );
    h.frame();
    assert_eq!(
        h.camera,
        [
            (CameraKey::TurnLeft, true),
            (CameraKey::Raise, true),
            (CameraKey::Closer, true),
            (CameraKey::Closer, false),
        ]
    );
    h.camera.clear();
    h.frame_with(0.05, &[], &[typed("plugin", "reload test.cam")]);
    h.frame();
    assert_eq!(
        &h.camera[..2],
        [(CameraKey::TurnLeft, false), (CameraKey::Raise, false)],
        "let go of as it stops, before its new instance presses again"
    );
}

/// A plugin's chat line may speak or run a server command, but never one of the client's own
/// commands that open a file by name.
#[test]
fn a_plugins_chat_line_cannot_run_a_command_that_opens_a_file() {
    let mut h = Harness::new(vec![package(
        "test.files",
        r#"
        print(pcall(chat.say, "/log notes.fish"))
        print(pcall(chat.command, "LoadFile secrets.txt"))
        print(pcall(chat.say, "@saveui , ../x"))
        print(pcall(chat.say, "hello"))
        "#,
        SAYS,
    )]);
    h.frame();
    let said = h.console("test.files");
    assert_eq!(said.len(), 4, "{said:?}");
    for refused in &said[..3] {
        assert!(refused.starts_with("false"), "{said:?}");
    }
    assert!(said[3].starts_with("true"), "{said:?}");
}

/// A data file named with a leading dot is one the folder's list leaves out (the system's own
/// files), so it would never count toward the folder's cap: a plugin may not save one.
#[test]
fn a_plugin_cannot_save_a_data_file_its_folder_leaves_out_of_its_list() {
    let mut h = Harness::new(Vec::new());
    h.host = asking_host(
        vec![package(
            "test.dots",
            r#"
            print(pcall(files.save_data, ".hidden", "x"))
            print(pcall(files.save_data, "notes/.x", "x"))
            print(pcall(files.save_data, "notes/plain.txt", "x"))
            for _, path in { "../out", "/out", "C:/out", "a\\b", "a/../../out", "nul", "sub/COM1.txt", "a\n.txt" } do
                assert(not pcall(files.save_data, path, "x"), path)
                local ok, text = pcall(files.data, path)
                assert(not ok or text == nil, path)
            end
            print("kept in")
            "#,
            "",
        )],
        super::MemoryFiles::default(),
    );
    h.frame();
    let said = h.console("test.dots");
    assert_eq!(said.len(), 4, "{said:?}");
    assert!(
        said[0].starts_with("false") && said[1].starts_with("false"),
        "{said:?}"
    );
    assert!(said[2].starts_with("true"), "{said:?}");
    assert_eq!(said[3], "kept in");
}

/// A file that would run when the player opens it is never saved in a data folder, however its name
/// is written; the types plugins keep their data in are.
#[test]
fn a_plugin_cannot_save_a_file_that_runs_when_it_is_opened() {
    let mut h = Harness::new(Vec::new());
    h.host = asking_host(
        vec![package(
            "test.runs",
            r#"
            for _, path in {
                "report.bat", "Report.CMD", "a.txt.exe", "a.exe.", "a.lnk ", "a.ps1. .", "sub/open.command",
                "a.url", "a.desktop", "a.webloc", "Tool.app/notes.txt", "a.py", "a.exe::$DATA",
            } do
                assert(not pcall(files.save_data, path, "x"), path)
            end
            for _, path in {
                "exe", "notes.txt", "route.nav", "loot.utl", "a.met", "a.af", "a.json", "a.csv", "a.toml",
                "a.xml", "a.lua", "a.html", "a.log", "my.exe.txt", "app/notes.md",
            } do
                assert(files.save_data(path, "x"), path)
            end
            print("done")
            "#,
            "",
        )],
        super::MemoryFiles::default(),
    );
    h.frame();
    assert_eq!(h.console("test.runs"), ["done"]);
}

/// The account's name reaches only a plugin whose manifest lists `session.account`: any other finds
/// it in no answer, no event, no decoded message and no message's bytes.
#[test]
fn the_accounts_name_reaches_only_a_plugin_that_asks_for_it() {
    use pyreal_client_runtime::frame_hook::{SessionPhase, WireMessage};
    use pyreal_protocol::login::{CharacterDeleteRequest, LoginCharacterSet, LoginSendEnterWorld};
    let main = r#"
        local NAME = "Secretacct"
        local function holds(v)
            if type(v) == "string" then return string.find(v, NAME, 1, true) ~= nil end
            if type(v) == "buffer" then return string.find(buffer.tostring(v), NAME, 1, true) ~= nil end
            if type(v) ~= "table" then return false end
            for k, x in v do if holds(k) or holds(x) then return true end end
            return false
        end
        on("session.pregame", function(e)
            print("pregame", holds(e), #e.characters, holds(session.info()), session.info().phase)
        end)
        messages.on("any", function(m) print(m.name, holds(m), m.fields ~= nil) end)
        messages.on("0xF657", function(m) print("typed", holds(m)) end)
        messages.on("raw.received", function(b) print("in", holds(b), buffer.len(b)) end)
        messages.on("raw.sent", function(b) print("out", holds(b), buffer.len(b)) end)
        "#;
    let mut h = Harness::offering(
        vec![
            package(
                "test.asks",
                main,
                "[capabilities]\noptional = [\"session.account\"]\n",
            ),
            package("test.plain", main, ""),
        ],
        None,
        Shared::default(),
        &[
            HostCapability::Messages,
            HostCapability::SessionPregame,
            HostCapability::SessionAccount,
        ],
    );
    let account = "Secretacct".to_owned();
    h.frame();
    h.account = Some(account.clone());
    h.session.phase = SessionPhase::CharacterSelect;
    h.session.characters = vec![(ObjectId(0x5000_0001), "Tester".into())];
    let list = LoginCharacterSet {
        account: account.clone(),
        ..LoginCharacterSet::default()
    };
    let enter = LoginSendEnterWorld {
        character: ObjectId(0x5000_0001),
        account: account.clone(),
    };
    let delete = CharacterDeleteRequest {
        account,
        slot_index: 0,
    };
    let sizes = [
        pyreal_protocol::write_blob(&list).expect("bytes"),
        pyreal_protocol::write_blob(&enter).expect("bytes"),
        pyreal_protocol::write_blob(&delete).expect("bytes"),
    ];
    h.messages = vec![
        WireMessage {
            dir: pyreal_protocol::codecs::Dir::S2c,
            blob: sizes[0].clone(),
        },
        WireMessage::sent(sizes[1].clone()),
        WireMessage::sent(sizes[2].clone()),
    ];
    h.frame();
    h.messages.clear();
    h.frame();
    let expected = |told: bool| {
        let mut out = vec![
            format!("pregame\t{told}\t1\t{told}\tcharacter_select"),
            format!("in\t{told}\t{}", sizes[0].len()),
            format!("Login_LoginCharacterSet\t{told}\ttrue"),
            format!("out\t{told}\t{}", sizes[1].len()),
            format!("typed\t{told}"),
            format!("Login_SendEnterWorld\t{told}\ttrue"),
            format!("out\t{told}\t{}", sizes[2].len()),
            format!("Character_CharacterDelete\t{told}\ttrue"),
        ];
        out.sort();
        out
    };
    for (id, told) in [("test.asks", true), ("test.plain", false)] {
        let mut said = h.console(id);
        said.sort();
        assert_eq!(said, expected(told), "{id}");
    }
}

/// RynthSuite's metas know the account by a hash of its name, whatever a plugin is given.
#[test]
fn a_metas_account_hash_is_still_the_accounts() {
    let meta = "STATE: {Default}\n\tIF:\tAlways\n\t\tDO:\tChatExpr {getaccounthash[]}\n";
    let hash = |account: Option<&str>| {
        let name = format!("hash-{}", account.unwrap_or("none"));
        let mut run = MetaRun::new(&name, &[("Hash.af", meta)], 50.0);
        run.h.account = account.map(str::to_owned);
        run.h
            .frame_with(0.05, &[], &[typed("vt", "meta load Hash")]);
        run.h.frame_with(0.05, &[], &[typed("vt", "start")]);
        let mut sent = Vec::new();
        for _ in 0..60 {
            run.h.frame();
            sent.extend(run.h.requests.drain(..).filter_map(|(r, _)| match r {
                pyreal_client_contract::UiRequest::ChatLineOnBehalf { text, .. } => Some(text),
                _ => None,
            }));
        }
        assert!(!sent.is_empty(), "{:?}", run.h.printed_text());
        sent.remove(0)
    };
    assert_eq!(hash(Some("Lark")).len(), 8);
    assert_ne!(hash(Some("Lark")), hash(None));
    assert_ne!(hash(Some("Lark")), hash(Some("Wren")));
}

/// What `chat.say` answered for each of `lines`, sent at login with no gesture behind it, or from
/// the player's command when `gesture`, under the world policy `rules` (`[automation]` keys), the
/// character a player killer when `pk`.
fn sent_under(rules: &str, pk: bool, gesture: bool, lines: &[&str]) -> Vec<String> {
    let list: Vec<String> = lines.iter().map(|l| format!("{l:?}")).collect();
    let main = format!(
        r#"
        local lines = {{ {} }}
        local function send()
            for _, l in ipairs(lines) do print(pcall(chat.say, l)) end
        end
        on("session.login", function() if not {gesture} then send() end end)
        commands.add("go", "sends the lines", send)
        "#,
        list.join(", ")
    );
    let mut h = Harness::new(vec![package("test.sender", &main, SAYS)]);
    let doc =
        format!("policy_version = 1\n[automation]\n{rules}\n[limits]\npk_automation = false\n");
    h.host
        .set_world_policy(super::policy_doc::parse(&doc).expect("a policy"));
    h.view.pk = pk;
    h.login();
    if gesture {
        h.frame_with(0.05, &[], &[typed("go", "")]);
    }
    h.console("test.sender")
        .into_iter()
        .filter(|l| l.starts_with("true") || l.starts_with("false"))
        .collect()
}

fn refused_by_world(said: &[String]) -> bool {
    said.iter()
        .all(|l| l.starts_with("false") && l.contains("denied_by_world"))
}

/// A recall a plugin's line asks for is a `nav` action: the world's rule for `nav` decides it as
/// it decides the plugin's other movements, whichever spelling the client knows it by.
#[test]
fn a_plugins_recall_line_is_a_nav_action() {
    let recalls = ["/lifestone", "@LS", "/house recall"];
    let more = ["/mp", "/pkarena", "/ah"];
    let allowed = sent_under(
        "default = \"deny\"\nnav = \"allow\"",
        false,
        false,
        &recalls,
    );
    assert!(allowed.iter().all(|l| l.starts_with("true")), "{allowed:?}");
    for lines in [&recalls, &more] {
        let unasked = sent_under(
            "default = \"allow\"\nnav = \"interactive-only\"",
            false,
            false,
            lines,
        );
        assert_eq!(unasked.len(), 3);
        assert!(refused_by_world(&unasked), "{unasked:?}");
    }
    let asked = sent_under(
        "default = \"allow\"\nnav = \"interactive-only\"",
        false,
        true,
        &recalls,
    );
    assert!(asked.iter().all(|l| l.starts_with("true")), "{asked:?}");
    let denied = sent_under("default = \"allow\"\nnav = \"deny\"", false, true, &recalls);
    assert!(refused_by_world(&denied), "{denied:?}");
    let pk = sent_under("default = \"allow\"", true, false, &recalls);
    assert!(refused_by_world(&pk), "{pk:?}");
    let pk_asked = sent_under("default = \"allow\"", true, true, &recalls);
    assert!(
        pk_asked.iter().all(|l| l.starts_with("true")),
        "{pk_asked:?}"
    );
}

/// Allegiance, squelch and friends commands a plugin's line runs are `social` actions.
#[test]
fn a_plugins_allegiance_and_squelch_lines_are_social_actions() {
    let lines = ["/allegiance info", "@squelch Bob", "/unsquelch Bob"];
    let allowed = sent_under(
        "default = \"deny\"\nsocial = \"allow\"",
        false,
        false,
        &lines,
    );
    assert!(allowed.iter().all(|l| l.starts_with("true")), "{allowed:?}");
    let unasked = sent_under(
        "default = \"allow\"\nsocial = \"interactive-only\"",
        false,
        false,
        &lines,
    );
    assert!(refused_by_world(&unasked), "{unasked:?}");
    let friends = ["/friends_add Bob", "/friends_remove Bob"];
    let unasked = sent_under(
        "default = \"allow\"\nsocial = \"interactive-only\"",
        false,
        false,
        &friends,
    );
    assert!(refused_by_world(&unasked), "{unasked:?}");
    let asked = sent_under(
        "default = \"allow\"\nsocial = \"interactive-only\"",
        false,
        true,
        &lines,
    );
    assert!(asked.iter().all(|l| l.starts_with("true")), "{asked:?}");
    let denied = sent_under(
        "default = \"allow\"\nsocial = \"deny\"",
        false,
        true,
        &lines,
    );
    assert!(refused_by_world(&denied), "{denied:?}");
    let pk = sent_under("default = \"allow\"", true, false, &lines);
    assert!(refused_by_world(&pk), "{pk:?}");
}

/// `/die` and `/pklite` follow only the player's gesture, whatever the world allows; speech,
/// tells, emotes, reading house commands and server commands are no domain's and go as they are.
#[test]
fn a_plugins_die_and_pklite_lines_need_a_gesture_and_its_speech_is_open() {
    let gestured = ["/die", "@pklite", "/sepaku"];
    let unasked = sent_under("default = \"allow\"", false, false, &gestured);
    assert_eq!(unasked.len(), 3);
    assert!(
        unasked
            .iter()
            .all(|l| l.starts_with("false") && l.contains("player's click or command")),
        "{unasked:?}"
    );
    let asked = sent_under("default = \"deny\"", false, true, &gestured);
    assert!(asked.iter().all(|l| l.starts_with("true")), "{asked:?}");
    let open = ["hello", "/tell Bob hi", "@fellow hi"];
    let said = sent_under("default = \"deny\"", true, false, &open);
    assert!(said.iter().all(|l| l.starts_with("true")), "{said:?}");
    let open = ["/e waves", "/house guest list", "@acehelp"];
    let said = sent_under("default = \"deny\"", true, false, &open);
    assert!(said.iter().all(|l| l.starts_with("true")), "{said:?}");
}

/// The house lines that change who may enter or use the house, or give it up.
const HOUSE_CHANGES: [&str; 18] = [
    "/house open",
    "@hou CLOSE",
    "/house boot Bob",
    "/house boot -all",
    "/house remove Bob",
    "/house boot_all",
    "/house remove_all",
    "/house abandon",
    "/house guest add Bob",
    "/house guest remove Bob",
    "/house guest remove_all",
    "/house guest add_allegiance",
    "/house guest remove_allegiance",
    "/house storage add Bob",
    "@hou,  Storage  ADD -all",
    "/house storage remove_all",
    "/house storage add_allegiance",
    "/house storage remove_allegiance",
];

/// A house line that changes who may enter or use the house, or gives it up, follows only the
/// player's gesture, whatever the world allows.
#[test]
fn a_plugins_house_access_lines_need_a_gesture() {
    for lines in HOUSE_CHANGES.chunks(3) {
        let unasked = sent_under("default = \"allow\"", false, false, lines);
        assert_eq!(unasked.len(), lines.len());
        assert!(
            unasked
                .iter()
                .all(|l| l.starts_with("false") && l.contains("player's click or command")),
            "{lines:?}: {unasked:?}"
        );
        let asked = sent_under("default = \"deny\"", false, true, lines);
        assert_eq!(asked.len(), lines.len());
        assert!(
            asked.iter().all(|l| l.starts_with("true")),
            "{lines:?}: {asked:?}"
        );
    }
}

/// `/permit add` and `/permit remove`, which say who may loot the player's corpse, follow only the
/// player's gesture, whatever the world allows; reading the consent list stays open.
#[test]
fn a_plugins_permit_lines_need_a_gesture() {
    let permits = ["/permit add Bob", "@permit remove Bob", "/PERMIT  Add Bob"];
    let unasked = sent_under("default = \"allow\"", false, false, &permits);
    assert_eq!(unasked.len(), permits.len());
    assert!(
        unasked
            .iter()
            .all(|l| l.starts_with("false") && l.contains("player's click or command")),
        "{unasked:?}"
    );
    let asked = sent_under("default = \"deny\"", false, true, &permits);
    assert_eq!(asked.len(), permits.len());
    assert!(asked.iter().all(|l| l.starts_with("true")), "{asked:?}");
    let read = sent_under("default = \"deny\"", true, false, &["/consent who"]);
    assert!(read.len() == 1 && read[0].starts_with("true"), "{read:?}");
}

/// The house lines that read, or show the hooks, stay open, and every spelling of the recalls
/// stays a `nav` action.
#[test]
fn a_plugins_other_house_lines_go_as_they_did() {
    let open = [
        "/house",
        "/house guest list",
        "/house guest show",
        "/house storage list",
        "/house storage show",
        "/house available cottage",
        "/hslist villa",
        "/house hooks on",
        "/house hooks off",
    ];
    for lines in open.chunks(3) {
        let said = sent_under("default = \"deny\"", true, false, lines);
        assert_eq!(said.len(), lines.len());
        assert!(said.iter().all(|l| l.starts_with("true")), "{said:?}");
    }
    let recalls = [
        "/house recall",
        "/house re",
        "/hou mansion_recall",
        "/house alleg_recall",
        "/house ma",
        "/hr",
    ];
    for lines in recalls.chunks(3) {
        let allowed = sent_under("default = \"deny\"\nnav = \"allow\"", false, false, lines);
        assert_eq!(allowed.len(), lines.len());
        assert!(allowed.iter().all(|l| l.starts_with("true")), "{allowed:?}");
        let denied = sent_under("default = \"allow\"\nnav = \"deny\"", false, true, lines);
        assert_eq!(denied.len(), lines.len());
        assert!(refused_by_world(&denied), "{denied:?}");
    }
}

/// A `Client rules:` line in one of the server's first messages gives the policy when no stronger
/// source gave one; a player's line never does, and it does not replace the world list's.
#[test]
fn a_new_session_forgets_the_last_worlds_policy_and_its_welcome_rules_still_on_the_way() {
    use pyreal_plugin_api::{BotFeature, GateContext, PolicyOrigin, PolicySource, WorldPolicy};
    let url = "https://rules.example/pyreal.toml";
    let mut net = super::TableNet::default();
    net.answers.insert(
        url.into(),
        super::HttpResponse {
            status: 200,
            content_type: None,
            body: b"policy_version = 1\n[automation]\ndefault = \"allow\"\n[bots]\ncombat = \"deny\"\n"
                .to_vec(),
        },
    );
    let mut h = Harness::new(Vec::new());
    h.host = std::mem::replace(
        &mut h.host,
        asking_host(Vec::new(), super::MemoryFiles::default()),
    )
    .with_net(Box::new(net));
    let ctx = GateContext::default();
    let mut denying = WorldPolicy::unpublished();
    denying.published = true;
    denying.bots.default = pyreal_plugin_api::BotRule::Deny;
    h.host.set_world_policy_from(
        denying,
        PolicyOrigin::new(PolicySource::WorldList, None, Some(1)),
    );
    assert!(h.host.gate(BotFeature::Loot, None, &ctx).is_refused());

    h.host.forget_world_policy();
    assert_eq!(h.host.policy_origin(), &PolicyOrigin::unpublished());
    assert_eq!(h.host.policy(), &WorldPolicy::unpublished());
    assert!(h.host.gate(BotFeature::Loot, None, &ctx).is_allowed());

    // A welcome line's rules asked for in one session and come after the next began are not used.
    h.frame_with(0.05, &[line(0, &format!("Client rules: {url}"))], &[]);
    assert_eq!(
        h.host.policy_origin().source,
        PolicySource::Unpublished,
        "the rules are on their way"
    );
    h.host.forget_world_policy();
    h.frame_with(0.05, &[], &[]);
    h.frame_with(0.05, &[], &[]);
    assert_eq!(h.host.policy_origin().source, PolicySource::Unpublished);
    assert!(h.host.gate(BotFeature::Combat, None, &ctx).is_allowed());

    // The new session's own welcome line is read.
    h.frame_with(0.05, &[line(0, &format!("Client rules: {url}"))], &[]);
    h.frame_with(0.05, &[], &[]);
    assert_eq!(h.host.policy_origin().source, PolicySource::WelcomeMessage);
    assert!(h.host.gate(BotFeature::Combat, None, &ctx).is_refused());
}

/// DreamWeave publishes no policy: RynthSuite runs there, and the host asks the server nothing.
#[test]
fn automation_is_allowed_on_dreamweave_without_asking_the_server() {
    use pyreal_client_contract::UiRequest;
    use pyreal_plugin_api::{BotFeature, GateContext, PolicyOrigin};
    let mut h = Harness::new(Vec::new());
    h.world.server_feed.dreamweave = true;
    h.world.player = Some(ObjectId(0x5000_0001));
    h.view.player = Some(0x5000_0001);
    h.view.name = Some("Mira".into());
    h.view.health = (50, 100);
    for _ in 0..3 {
        h.frame();
        assert!(!h
            .requests
            .iter()
            .any(|(r, _)| matches!(r, UiRequest::DreamWeaveMessage(_))));
    }
    assert_eq!(h.host.policy_origin(), &PolicyOrigin::unpublished());
    let ctx = GateContext::default();
    for f in [BotFeature::Combat, BotFeature::Loot, BotFeature::SelfBuff] {
        assert!(h.host.gate(f, None, &ctx).is_allowed(), "{f:?}");
    }
}

/// A network whose answers wait until the test lets each go.
#[derive(Debug, Default, Clone)]
struct HeldNet {
    started: std::rc::Rc<std::cell::RefCell<Vec<(i64, String)>>>,
    released: std::rc::Rc<std::cell::RefCell<Vec<(i64, super::HttpResponse)>>>,
}

impl super::PluginNet for HeldNet {
    fn start(&mut self, id: i64, request: super::HttpRequest) {
        self.started.borrow_mut().push((id, request.url));
    }

    fn poll(&mut self) -> Vec<(i64, Result<super::HttpResponse, String>)> {
        self.released
            .borrow_mut()
            .drain(..)
            .map(|(id, r)| (id, Ok(r)))
            .collect()
    }
}

#[test]
fn an_earlier_sessions_welcome_rules_answering_late_are_not_taken_for_the_new_sessions() {
    use pyreal_plugin_api::{BotFeature, GateContext, PolicySource};
    let rules = |deny: &str| super::HttpResponse {
        status: 200,
        content_type: None,
        body: format!(
            "policy_version = 1\n[automation]\ndefault = \"allow\"\n[bots]\n{deny} = \"deny\"\n"
        )
        .into_bytes(),
    };
    let net = HeldNet::default();
    let mut h = Harness::new(Vec::new());
    h.host = std::mem::replace(
        &mut h.host,
        asking_host(Vec::new(), super::MemoryFiles::default()),
    )
    .with_net(Box::new(net.clone()));
    let ctx = GateContext::default();
    // The first session's welcome asks for its rules, which are slow to come.
    h.frame_with(
        0.05,
        &[line(0, "Client rules: https://a.example/rules.toml")],
        &[],
    );
    h.host.forget_world_policy();
    // The next session's welcome asks for its own.
    h.frame_with(
        0.05,
        &[line(0, "Client rules: https://b.example/rules.toml")],
        &[],
    );
    let started = net.started.borrow().clone();
    assert_eq!(started.len(), 2);
    assert_ne!(started[0].0, started[1].0, "each fetch has its own id");
    // The first session's answer comes now: it is not the new session's.
    net.released
        .borrow_mut()
        .push((started[0].0, rules("combat")));
    h.frame_with(0.05, &[], &[]);
    assert_eq!(h.host.policy_origin().source, PolicySource::Unpublished);
    assert!(h.host.gate(BotFeature::Combat, None, &ctx).is_allowed());
    // The new session's own answer is.
    net.released
        .borrow_mut()
        .push((started[1].0, rules("loot")));
    h.frame_with(0.05, &[], &[]);
    assert_eq!(h.host.policy_origin().source, PolicySource::WelcomeMessage);
    assert_eq!(
        h.host.policy_origin().url.as_deref(),
        Some("https://b.example/rules.toml")
    );
    assert!(h.host.gate(BotFeature::Loot, None, &ctx).is_refused());
    assert!(h.host.gate(BotFeature::Combat, None, &ctx).is_allowed());
}

#[test]
fn a_client_rules_line_in_the_welcome_gives_the_policy_when_nothing_stronger_did() {
    use pyreal_plugin_api::{BotFeature, GateContext, PolicyOrigin, PolicySource};
    let url = "https://rules.example/pyreal.toml";
    let with_rules = |origin: Option<PolicyOrigin>| {
        let mut net = super::TableNet::default();
        net.answers.insert(
            url.into(),
            super::HttpResponse {
                status: 200,
                content_type: None,
                body: b"policy_version = 1\n[automation]\ndefault = \"allow\"\n[bots]\ncombat = \"deny\"\n"
                    .to_vec(),
            },
        );
        let mut h = Harness::new(Vec::new());
        h.host = std::mem::replace(
            &mut h.host,
            asking_host(Vec::new(), super::MemoryFiles::default()),
        )
        .with_net(Box::new(net));
        if let Some(o) = origin {
            h.host
                .set_world_policy_from(pyreal_plugin_api::WorldPolicy::unpublished(), o);
        }
        h
    };
    let ctx = GateContext::default();

    let mut h = with_rules(None);
    h.frame_with(
        0.05,
        &[line(2, "Client rules: https://rules.example/pyreal.toml")],
        &[],
    );
    h.frame_with(0.05, &[], &[]);
    assert_eq!(
        h.host.policy_origin().source,
        PolicySource::Unpublished,
        "a player's speech"
    );
    h.frame_with(
        0.05,
        &[line(
            0,
            &format!("Welcome to Example!\nClient rules: {url}"),
        )],
        &[],
    );
    h.frame_with(0.05, &[], &[]);
    let o = h.host.policy_origin();
    assert_eq!(o.source, PolicySource::WelcomeMessage);
    assert_eq!(o.url.as_deref(), Some(url));
    assert!(o.read_at.is_some());
    assert!(h.host.gate(BotFeature::Combat, None, &ctx).is_refused());
    assert!(h.host.gate(BotFeature::Loot, None, &ctx).is_allowed());

    let listed = PolicyOrigin::new(PolicySource::WorldList, None, Some(1));
    let mut h = with_rules(Some(listed.clone()));
    h.frame_with(0.05, &[line(0, &format!("Client rules: {url}"))], &[]);
    h.frame_with(0.05, &[], &[]);
    assert_eq!(h.host.policy_origin(), &listed);
    assert!(h.host.gate(BotFeature::Combat, None, &ctx).is_allowed());

    // Rules that do not come leave the policy as it was.
    let known = PolicyOrigin::new(
        PolicySource::KnownServers {
            checked: "2026-11-30".into(),
        },
        None,
        Some(1),
    );
    let mut h = with_rules(Some(known.clone()));
    h.frame_with(
        0.05,
        &[line(5, "Client rules: https://rules.example/gone.toml")],
        &[],
    );
    h.frame_with(0.05, &[], &[]);
    assert_eq!(h.host.policy_origin(), &known);

    // Past the first lines, a rules line is not read.
    let mut h = with_rules(None);
    for _ in 0..super::policy_source::WELCOME_LINES {
        h.frame_with(0.05, &[line(0, "Hello.")], &[]);
    }
    h.frame_with(0.05, &[line(0, &format!("Client rules: {url}"))], &[]);
    h.frame_with(0.05, &[], &[]);
    assert_eq!(h.host.policy_origin().source, PolicySource::Unpublished);
}

/// Private issue 8: a walk round to a monster that outlasted the engine's wait went on, and pulled
/// the character from each attack sent after it.
#[test]
fn a_walk_the_engine_stopped_waiting_for_stops_and_a_later_one_goes_on() {
    use crate::automation::NATIVE;
    use pyreal_automation::ActionId;
    use pyreal_client_runtime::travel::TravelTarget;
    use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};
    let mut run = MetaRun::new("late-walk", &[], 4.0);
    let h = &mut run.h;
    let there = TravelTarget::Place(Position::new(
        CellId(0x02F0_0192),
        Frame::new(Vec3::new(164.5, -218.0, 6.0), Quat::IDENTITY),
    ));
    let mut late = |walk: i64, late: i64| {
        let shared = &mut h.host.shared;
        let _ = shared
            .nav
            .start_journey(NATIVE, walk, there, crate::nav::on_foot(), false);
        let n = shared.automation.as_mut().expect("the engine");
        n.in_flight.insert(late, ActionId(late.unsigned_abs()));
        n.world.timed_out.push(ActionId(late.unsigned_abs()));
        for _ in 0..5 {
            h.frame();
        }
        h.host.shared.nav.works_on(NATIVE, walk)
    };
    assert!(!late(7001, 7001), "the walk went on");
    assert!(late(7003, 7002), "another walk was stopped");
}

/// Behaviour: none (the data folder's limits apply to replaceable status files)
#[test]
fn publishing_a_snapshot_obeys_the_plugins_file_count_path_and_size_limits() {
    let mut files = super::MemoryFiles::default();
    for i in 0..crate::calls::DATA_FILES_MAX {
        files
            .files
            .insert(("test.sender".into(), format!("file{i}")), vec![]);
    }
    let main = r#"
        local publish = files.publish_data
        print("replace", publish("file0", "ready"), files.data("file0"))
        print("new", (pcall(publish, "file1000", "blocked")))
        print("large", (pcall(publish, "file0", string.rep("x",65537))))
        print("still", files.data("file0"))
    "#;
    let other = r#"
        print("other", files.data("file0") == nil)
        print("outside", (pcall(files.publish_data, "../test.sender/file0", "blocked")))
        print("private", (pcall(files.publish_data, ".hidden", "blocked")))
        print("size", files.publish_data("monitor/me.json", string.rep("x",65536)), #files.data("monitor/me.json"))
    "#;
    let mut h = Harness::new(Vec::new());
    h.host = asking_host(
        vec![
            package("test.sender", main, ""),
            package("test.other", other, ""),
        ],
        files,
    );
    h.frame();
    assert_eq!(
        h.console("test.sender"),
        [
            "replace\ttrue\tready",
            "new\tfalse",
            "large\tfalse",
            "still\tready"
        ]
    );
    assert_eq!(
        h.console("test.other"),
        [
            "other\ttrue",
            "outside\tfalse",
            "private\tfalse",
            "size\ttrue\t65536"
        ]
    );
}
