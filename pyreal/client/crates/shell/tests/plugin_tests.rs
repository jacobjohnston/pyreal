//! The plugins in the Horizon interface. A plugin's hotkey, its marks in the world, its windows,
//! HUDs and commands work there; a file a plugin asks for is asked in a dialog of the interface's
//! own, answered by its buttons; a press on the interface's map reaches the plugins; and a door the
//! server opens by its motion alone reads open to a plugin once the client's body of it stands
//! open.
//!
//! Fixture: the client at the Horizon interface's game screen (with no art) on the retail dats,
//! on a device-free presentation that builds the world, with a body loaded, and a plugin host
//! with the Luau engine installed as the frame hook. Input is the window's: events queued as the
//! window queues them.

use super::*;
use crate::{app::CoreApp, platform::host::NullHost};
use pyreal_input::host::HostEvent;
use pyreal_input::keys::{Key, MouseButton};
use pyreal_plugin_host::{HostConfig, MemoryStorage, Package, PluginHook, PluginHost};

const CTRL: Key = Key::new(0x11, 0x1D);
const F5: Key = Key::new(0x74, 0x3F);
const ESCAPE: Key = Key::new(0x1B, 0x01);

/// A plugin with a hotkey (Ctrl+F5 runs its `/hk`, which says so) and a marker in the world.
const KEYS: &str = r#"
commands.add("hk", "run by a hotkey", function() print("hotkey") end)
ui.window({ id = "main", title = "Keys", ui.hotkey({ id = "go", command = "hk", key = "Ctrl+F5" }) })
markers.world:add({ position = { ns = 42.25, ew = 33.8 }, label = "Here" })
"#;

/// A plugin with a window holding a button (a click says so) and a HUD with a line, which opens
/// as the player opens the window.
const WINDOWED: &str = r#"
ui.window({ id = "main", title = "Windowed", ui.button({ id = "go", text = "Go" }) })
local hud = ui.hud({ id = "hud", anchor = "bottom_right", ui.label({ text = "On the HUD" }) })
on("ui.clicked", function(e) print("clicked " .. e.id) end)
on("ui.opened", function(e) hud:show() end)
"#;

/// A plugin that asks the player for a file as it loads, and says what it was given.
const PICKER: &str = r#"
task.spawn(function() print("file", pawait(files.import({ prompt = "a meta to run" }))) end)
"#;
const READS: &str = "[permissions]\n\"files.import\" = \"Reads a meta.\"\n";

fn package(id: &str, main: &str, extra: &str) -> Package {
    let manifest = format!(
        "id = \"{id}\"\nname = \"Test {id}\"\nversion = \"1.0.0\"\napi = \"0.6\"\ncontexts = [\"pregame\", \"world\"]\n{extra}"
    );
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

/// A desktop's plugin host over `packages`.
fn plugin_host(packages: Vec<Package>) -> PluginHost {
    use pyreal_plugin_api::HostCapability as C;
    let config = HostConfig::new(
        "dereth-desktop",
        vec![
            C::Core,
            C::UiWindow,
            C::UiHud,
            C::OverlayWorld,
            C::MapClicks,
            C::RetailUi,
        ],
    );
    let mut host = PluginHost::new(
        config,
        Box::new(pyreal_plugin_lua::LuauEngine),
        Box::new(pyreal_plugin_host::StaticSource { packages }),
        Box::new(MemoryStorage::default()),
    );
    host.load_all();
    host
}

struct Client {
    app: CoreApp<NullHost>,
    shell: ClientShell<NullHost>,
    state: std::path::PathBuf,
}

impl Client {
    /// The client at the Horizon interface's game screen with a body in the world.
    fn new(tag: &str) -> Self {
        let state =
            std::env::temp_dir().join(format!("pyreal-plugins-{tag}-{}", std::process::id()));
        let cfg = pyreal_client_runtime::config::Config {
            headless: true,
            connect: false,
            sound: false,
            world: false,
            width: 800,
            height: 600,
            dat_dir: pyreal_dat::testing::dat_dir(),
            preferences_file: state.join("prefs.ini"),
            ..Default::default()
        };
        let mut app = CoreApp::<NullHost>::bring_up_with_store(
            cfg,
            None,
            |_| Ok(pyreal_client_runtime::app::Platform::headless(800, 600)),
            |_, _, _, _| {
                Ok(Box::new(
                    pyreal_client_runtime::sim_present::SimPresentation::new(800, 600),
                ))
            },
        )
        .expect("real tables and a device-free presentation");
        let mut shell =
            ClientShell::with_window_events(app.window.raw_handle(), Default::default());
        app.start_shell(&mut shell).expect("real input and UI");
        for _ in 0..2 {
            assert!(app.frame(&mut shell));
        }
        let mut c = Self { app, shell, state };
        c.install_horizon();
        let files = std::sync::Arc::clone(c.app.probe().dat_store());
        let cfg = pyreal_client_runtime::scene::SceneConfig {
            land_radius: 0,
            scenery_radius: 0,
            ..Default::default()
        };
        c.app
            .probe_mut()
            .load_world(&files, cfg)
            .expect("a world with the player's body");
        c.frame();
        c
    }

    /// The Horizon interface brought up again at its game screen, with no art behind it.
    fn install_horizon(&mut self) {
        let mut cx = self.app.ui_context();
        let mut ui = pyreal_horizon::runtime::HorizonFrontEnd::new(
            std::sync::Arc::new(pyreal_horizon::art::Art::empty()),
            pyreal_horizon::options::HorizonOptions {
                screen: pyreal_horizon::options::StartScreen::Game,
                rynthsuite: true,
                ..Default::default()
            },
            None,
        );
        ui.start(&mut cx);
        self.shell.horizon.ui = Some(ui);
        self.shell.enter_horizon(&mut cx);
    }

    fn install(&mut self, host: PluginHost) {
        self.app.install_frame_hook(Box::new(PluginHook { host }));
    }

    fn host(&mut self) -> &mut PluginHost {
        &mut self
            .app
            .frame_hook_mut()
            .and_then(|h| h.as_any_mut().downcast_mut::<PluginHook>())
            .expect("the plugin host")
            .host
    }

    fn console(&mut self, id: &str) -> Vec<String> {
        self.host().console(id).unwrap_or_default()
    }

    fn frame(&mut self) {
        assert!(self.app.frame(&mut self.shell));
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame();
        }
    }

    /// The player opens plugin `id`'s main window from the plugin bar: a plugin's window opens
    /// only when the player asks.
    fn open(&mut self, id: &str) {
        self.host().toggle_window(id).expect("on the plugin bar");
        self.frames(2);
    }

    fn event(&mut self, event: HostEvent) {
        self.shell.queue_window_event(event);
    }

    fn key(&mut self, key: Key, pressed: bool) {
        self.event(HostEvent::KeyboardInput {
            key,
            pressed,
            text: None,
        });
    }

    /// Ctrl+F5, pressed and let go, one frame for each.
    fn ctrl_f5(&mut self) {
        self.key(CTRL, true);
        self.key(F5, true);
        self.frame();
        self.key(F5, false);
        self.key(CTRL, false);
        self.frames(2);
    }

    /// A press and a release of the left button at `(x, y)`.
    fn click(&mut self, (x, y): (f64, f64)) {
        self.event(HostEvent::CursorMoved { x, y });
        self.frame();
        for pressed in [true, false] {
            self.event(HostEvent::MouseInput {
                button: MouseButton::Left,
                pressed,
            });
            self.frame();
        }
    }

    /// How many marks the world was last given to draw.
    fn marks(&self) -> u64 {
        self.app
            .present
            .as_any()
            .downcast_ref::<pyreal_client_runtime::sim_present::SimPresentation>()
            .expect("the device-free presentation")
            .device()
            .counts()
            .world_marks
    }

    /// Where the plugin host's question is drawn: Horizon's own top tier.
    fn asking(&self) -> &pyreal_plugin_ui::host::Asking {
        &self
            .shell
            .horizon
            .ui
            .as_ref()
            .expect("Horizon")
            .ui
            .windows
            .plugins
            .host
            .asking
    }

    /// The id of the host's question the interface draws.
    fn question_shown(&self) -> Option<u64> {
        self.asking().id()
    }

    /// The player's press on the first (`yes`) or the last button of the host's question.
    fn answer(&mut self, yes: bool) {
        let buttons = &self.asking().drawn.buttons;
        let r = if yes {
            buttons[0]
        } else {
            buttons[buttons.len() - 1]
        };
        self.click((f64::from(r.x + r.w / 2.0), f64::from(r.y + r.h / 2.0)));
        self.frames(3);
    }

    /// The controls the interface noted last frame for the pointer and the pad, with the panels
    /// they are in.
    fn controls(
        &self,
    ) -> (
        Vec<pyreal_ui_kit::nav::Target>,
        Vec<pyreal_ui_kit::nav::Layer>,
    ) {
        let snap = &self
            .shell
            .horizon
            .ui
            .as_ref()
            .expect("Horizon")
            .frame_input
            .nav
            .last;
        (snap.targets.clone(), snap.layers.clone())
    }

    /// Where the plugin window's button is: the control in the window's panel.
    fn plugin_button(&self) -> pyreal_ui_kit::draw::Rect {
        let (targets, layers) = self.controls();
        let at = 1 + layers
            .iter()
            .position(|l| l.name == "Windowed" || l.name.starts_with("Plugin"))
            .expect("the plugin's window is drawn");
        targets
            .iter()
            .find(|t| t.layer == at)
            .map(|t| t.rect)
            .expect("its button is noted")
    }

    /// Plugin `plugin`'s command `verb`, run as the player would, and three frames for it.
    fn run(&mut self, plugin: &str, verb: &str) {
        self.host().run_command(plugin, verb).expect("claimed");
        self.frames(3);
    }

    fn finish(self) {
        let Self {
            app,
            mut shell,
            state,
        } = self;
        app.shutdown(&mut shell);
        let _ = std::fs::remove_dir_all(&state);
    }
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_plugins_hotkey_runs_its_command_and_its_mark_is_drawn_in_the_world() {
    let mut c = Client::new("keys");
    c.install(plugin_host(vec![package("test.keys", KEYS, "")]));
    c.frames(5);
    assert_eq!(c.marks(), 1, "the plugin's marker is drawn in the world");
    let before = c.console("test.keys").len();
    c.ctrl_f5();
    assert_eq!(
        c.console("test.keys")[before..],
        ["hotkey"],
        "Ctrl+F5 ran the plugin's command once"
    );
    c.finish();
}

/// Beside the host's question a plugin's marks in the world are still drawn.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn beside_the_hosts_question_a_plugins_marks_in_the_world_are_still_drawn() {
    let mut c = Client::new("beside");
    c.install(plugin_host(vec![
        package("test.keys", KEYS, ""),
        package("test.picker", PICKER, READS),
    ]));
    c.frames(4);
    let q = c.host().question().expect("test.picker's file");
    assert_eq!(c.marks(), 1, "the mark beside the question");
    c.host().answer_question(q.id, false).expect("answered");
    c.frames(3);
    assert_eq!(c.marks(), 1, "and after it");
    c.finish();
}

/// The game's panels a plugin hides or moves are hidden and moved in Horizon, as it has them.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_plugins_hidden_and_moved_panels_reach_horizon() {
    let mut c = Client::new("retail-ui");
    c.install(plugin_host(vec![package(
        "test.panels",
        "retail_ui.hide('chat') retail_ui.move('radar', 100, 200)",
        "[permissions]
\"retail_ui\" = \"Tidies the screen.\"
",
    )]));
    c.frames(5);
    let ui = &c.shell.horizon.ui.as_ref().expect("Horizon").ui;
    assert!(
        ui.hud.retail_hidden.contains("chat"),
        "Horizon's log window"
    );
    assert_eq!(ui.hud.layout.pinned.get("minimap"), Some(&(100.0, 200.0)));
    c.finish();
}

/// Under Horizon the plugins' commands are handed to the interface for its cross hotbars, and one
/// run from a slot reaches its plugin as the player's own.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn under_horizon_a_plugins_command_is_offered_to_the_cross_hotbars_and_one_run_from_a_slot_reaches_it(
) {
    let mut c = Client::new("slots");
    c.install(plugin_host(vec![package("test.keys", KEYS, "")]));
    c.frames(5);
    fn seat(c: &mut Client) -> &mut pyreal_horizon::ui::plugins::PluginSeat {
        &mut c
            .shell
            .horizon
            .ui
            .as_mut()
            .expect("Horizon")
            .ui
            .windows
            .plugins
    }
    let offered: Vec<(String, String)> = seat(&mut c)
        .frame
        .commands
        .iter()
        .map(|e| (e.plugin.clone(), e.verb.clone()))
        .collect();
    assert_eq!(offered, [("test.keys".to_owned(), "hk".to_owned())]);
    let before = c.console("test.keys").len();
    seat(&mut c).push_input(pyreal_plugin_ui::Input::Command {
        plugin: "test.keys".into(),
        verb: "hk".into(),
    });
    c.frames(3);
    assert_eq!(c.console("test.keys")[before..], ["hotkey"], "it ran once");
    c.finish();
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_plugins_file_is_asked_for_in_a_dialog_its_buttons_and_escape_answer() {
    let mut c = Client::new("ask");
    c.install(plugin_host(vec![
        package("test.first", PICKER, READS),
        package("test.second", PICKER, READS),
    ]));
    c.frames(4);
    let first = c.host().question().expect("the host asks");
    assert_eq!(first.asker, "Test test.first 1.0.0 (test.first)");
    assert_eq!(c.question_shown(), Some(first.id), "the question is drawn");
    c.answer(true);
    assert_eq!(
        c.question_shown(),
        Some(first.id),
        "with no file to give, Give it answers nothing"
    );
    c.answer(false);
    assert_eq!(c.console("test.first"), ["file\tfalse\trefused"], "refused");
    c.frames(2);
    let second = c.host().question().expect("the next plugin's question");
    assert_ne!(second.id, first.id);
    assert_eq!(c.question_shown(), Some(second.id));
    // Escape refuses it.
    c.key(ESCAPE, true);
    c.key(ESCAPE, false);
    c.frames(3);
    assert_eq!(
        c.console("test.second"),
        ["file\tfalse\trefused"],
        "refused by Escape"
    );
    assert_eq!(c.host().question(), None);
    assert_eq!(c.question_shown(), None, "the question is gone");
    c.finish();
}

/// A window's tree changing faster than 30 times a second is shown afresh at most that often, the
/// latest change each time; a window opened or closed is shown at once.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_windows_changes_are_shown_at_most_thirty_times_a_second() {
    use pyreal_plugin_host::UiInput;
    let mut c = Client::new("coalesce");
    c.install(plugin_host(vec![package(
        "test.toggled",
        r#"ui.window({ id = "main", title = "Toggled", ui.toggle({ id = "t", text = "On" }) })"#,
        "",
    )]));
    c.frames(3);
    c.open("test.toggled");
    let mut cache = super::plugins::ViewCache::default();
    let seen = |views: Vec<pyreal_plugin_ui::WindowView>| {
        views
            .iter()
            .find(|v| v.window == "main")
            .map(|v| (v.revision, v.open))
            .expect("the window")
    };
    let (first, _) = seen(cache.refresh(c.host(), 10.0));
    let flip = |c: &mut Client, on: bool| {
        c.host()
            .ui_input(
                "test.toggled",
                "main",
                UiInput::Change {
                    node: "t".into(),
                    value: pyreal_plugin_api::Value::Bool(on),
                },
            )
            .expect("a change");
    };
    flip(&mut c, true);
    assert_eq!(
        seen(cache.refresh(c.host(), 10.01)),
        (first, true),
        "a hundredth of a second on, the tree shown is the last"
    );
    flip(&mut c, false);
    assert_eq!(
        seen(cache.refresh(c.host(), 10.04)),
        (first + 2, true),
        "a thirtieth on, the latest"
    );
    flip(&mut c, true);
    c.host().toggle_window("test.toggled").expect("closed");
    assert_eq!(
        seen(cache.refresh(c.host(), 10.05)),
        (first + 4, false),
        "closed: shown at once"
    );
    c.finish();
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_plugins_window_and_hud_are_drawn_and_a_click_on_its_button_reaches_it() {
    let mut c = Client::new("windows");
    c.install(plugin_host(vec![package("test.win", WINDOWED, "")]));
    c.frames(3);
    c.open("test.win");
    c.frames(2);
    let ui = &c.shell.horizon.ui.as_ref().expect("Horizon").ui;
    assert!(
        ui.windows
            .is_open(pyreal_horizon::ui::panels::WindowId::Plugin(0)),
        "Horizon seats the window among its own"
    );
    assert!(
        ui.windows
            .plugins
            .frame
            .views
            .iter()
            .any(|v| v.window == "main" && v.by_player),
        "opened by the player from the plugin bar"
    );
    assert!(
        !ui.windows.plugins.hits.is_empty(),
        "and the HUD and the bar among its HUD's elements"
    );
    let go = c.plugin_button();
    let before = c.console("test.win").len();
    c.click((f64::from(go.x + go.w / 2.0), f64::from(go.y + go.h / 2.0)));
    c.frames(2);
    assert_eq!(
        c.console("test.win")[before..],
        ["clicked go"],
        "the click reached the plugin, once"
    );
    c.finish();
}

/// A plugin that says each press on the game's map: the button and where it fell.
const MAPPED: &str = r#"
on("map.clicked", function(e) print(e.button, e.position.ns, e.position.ew) end)
"#;

/// The screen pixel a mark at `ns`, `ew` is drawn on, on Horizon's map picture as the open map
/// window shows it, shaped as its picture.
#[allow(clippy::cast_possible_truncation)]
fn map_pixel(c: &Client, ns: f64, ew: f64) -> (i32, i32) {
    let windows = &c.shell.horizon.ui.as_ref().expect("Horizon").ui.windows;
    let area = windows.map_picture.expect("the map window is open");
    let (x, y) = windows
        .map_view
        .on_screen(area, pyreal_horizon::ui::panels::map::map_pixel(ns, ew));
    (x as i32, y as i32)
}

/// A press on Horizon's world map reaches the plugin with the place under the pointer: pressed on
/// the pixel Holtburg's mark is drawn on, it reads back Holtburg to within a pixel, and the
/// interface draws a mark at the place told on the pixel pressed.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_press_on_the_map_reaches_the_plugins_with_the_place_under_the_pointer() {
    use pyreal_horizon::ui::panels::WindowId;
    let mut c = Client::new("map");
    c.install(plugin_host(vec![package("test.map", MAPPED, "")]));
    c.frames(3);
    let ui = c.shell.horizon.ui.as_mut().expect("Horizon");
    ui.ui.windows.open(WindowId::Map, 0.0);
    c.frames(3);
    let pixel = map_pixel(&c, 42.2, 33.8);
    let before = c.console("test.map").len();
    c.click((f64::from(pixel.0) + 0.5, f64::from(pixel.1) + 0.5));
    c.frames(2);
    let said = c.console("test.map")[before..].to_vec();
    let told: Vec<&str> = said
        .first()
        .map(|l| l.split('\t').collect())
        .unwrap_or_default();
    let place = |i: usize| told.get(i).and_then(|v| v.parse::<f64>().ok());
    let (Some(ns), Some(ew)) = (place(1), place(2)) else {
        panic!("the press told, with a place: {said:?}");
    };
    assert_eq!(
        (said.len(), told[0]),
        (1, "left"),
        "one left press: {said:?}"
    );
    assert!(
        (ns - 42.2).abs() < 0.85 && (ew - 33.8).abs() < 0.85,
        "Holtburg to within a pixel: {ns}, {ew}"
    );
    assert_eq!(
        map_pixel(&c, ns, ew),
        pixel,
        "a mark at {ns}, {ew} is drawn on the pixel pressed"
    );
    c.finish();
}

const W: Key = Key::new(0x57, 0x11);
const R: Key = Key::new(0x52, 0x13);
const X: Key = Key::new(0x58, 0x2D);
const LEFT_ARROW: Key = Key::new(0x25, 0xCB);
const SHIFT: Key = Key::new(0x10, 0x2A);
/// Frames in a second of the headless clock.
const SECOND: usize = 30;

impl Client {
    /// The client with a named character in the world, a plugin host and Auto-Buff on, so the
    /// automation engine runs.
    fn automating(tag: &str) -> Self {
        use pyreal_client_model::weenie::Weenie;
        const PLAYER: pyreal_primitives::ObjectId = pyreal_primitives::ObjectId(0x5000_0001);
        let mut c = Self::new(tag);
        let world = &mut c.app.probe_mut().objects_mut().world;
        world.player = Some(PLAYER);
        let mut me = Weenie::new(PLAYER);
        me.pwd.name = "Alba".to_owned();
        world.tables.weenies.insert(PLAYER, me);
        c.install(plugin_host(Vec::new()));
        // The engine reads the frame time alone, so the machine's load never moves its clock.
        c.host().set_automation_steady(true);
        c.frames(2);
        c.host()
            .ask_automation(pyreal_plugin_host::automation::Ask::Switch(
                pyreal_plugin_api::BotFeature::SelfBuff,
                true,
            ));
        c.frames(2);
        assert_eq!(c.status().phase, pyreal_automation::Phase::Running);
        assert_eq!(c.status().held, None, "nothing pressed yet");
        c
    }

    fn status(&mut self) -> pyreal_automation::Status {
        self.host().automation().expect("an engine").status()
    }

    /// Whether automation waits for the player, and since when the player last acted.
    fn hold(&mut self) -> (bool, Option<std::time::Duration>) {
        let s = self.status();
        (
            s.held == Some(pyreal_automation::Held::Controls),
            s.controls_since,
        )
    }

    /// A press and a release of `key`, one frame for each, and a frame for the plugin host to hear
    /// of it.
    fn tap(&mut self, key: Key) {
        self.key(key, true);
        self.frame();
        self.key(key, false);
        self.frames(2);
    }

    /// Automation waits all of 2 s more and is done waiting 2 s after that (RynthAi's 3 s hold).
    fn hold_ends_after_three_seconds(&mut self, what: &str) {
        self.frames(2 * SECOND);
        assert!(self.hold().0, "{what}: 2 s after");
        self.frames(2 * SECOND);
        assert_eq!(self.hold(), (false, None), "{what}: 4 s after");
    }
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_run_key_held_for_twenty_seconds_keeps_automation_waiting_until_three_seconds_after_it_is_let_go(
) {
    use pyreal_client_runtime::orbit::MovementMode;
    for movement in [MovementMode::Camera, MovementMode::Character] {
        let mut c = Client::automating(&format!("held-{movement:?}"));
        c.shell
            .horizon
            .ui
            .as_mut()
            .expect("Horizon")
            .ui
            .options
            .orbit
            .movement = movement;
        c.frames(2);
        c.key(W, true);
        let mut last = None;
        for second in 1..=20 {
            c.frames(SECOND);
            assert!(
                c.app.ui_context().movement_controls().forward,
                "{movement:?}: running"
            );
            let (held, since) = c.hold();
            assert!(
                held && since > last,
                "{movement:?}: {second} s into the run, held {held} since {since:?} after {last:?}"
            );
            last = since;
        }
        c.key(W, false);
        c.frame();
        c.hold_ends_after_three_seconds(&format!("{movement:?}: the key let go"));
        c.finish();
    }
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_players_run_lock_keeps_automation_waiting_until_three_seconds_after_it_stops() {
    let mut c = Client::automating("run-lock");
    c.tap(R);
    let mut last = None;
    for second in 1..=20 {
        c.frames(SECOND);
        assert!(
            c.app.ui_context().movement_controls().auto_run,
            "{second} s: the run lock on"
        );
        let (held, since) = c.hold();
        assert!(
            held && since > last,
            "{second} s into the run, held {held} since {since:?} after {last:?}"
        );
        last = since;
    }
    c.tap(X);
    assert!(!c.app.ui_context().movement_controls().auto_run);
    c.hold_ends_after_three_seconds("stopped");
    c.finish();
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn one_middle_click_on_the_world_turns_the_run_lock_on_and_the_next_turns_it_off() {
    let mut c = Client::automating("middle");
    let world = (400.0, 250.0);
    let middle = |c: &mut Client| {
        c.event(HostEvent::CursorMoved {
            x: world.0,
            y: world.1,
        });
        c.frame();
        for pressed in [true, false] {
            c.event(HostEvent::MouseInput {
                button: MouseButton::Middle,
                pressed,
            });
            c.frame();
        }
        c.frames(2);
    };
    c.frames(2);
    assert!(
        !c.horizon().ui.pointer_over_ui,
        "the pointer is on the world"
    );
    middle(&mut c);
    let mut last = None;
    for second in 1..=5 {
        c.frames(SECOND);
        assert!(
            c.app.ui_context().movement_controls().auto_run,
            "{second} s: the run lock on"
        );
        let (held, since) = c.hold();
        assert!(
            held && since > last,
            "{second} s of running: held {held} since {since:?} after {last:?}"
        );
        last = since;
    }
    middle(&mut c);
    assert!(
        !c.app.ui_context().movement_controls().auto_run,
        "the second click turns it off"
    );
    c.hold_ends_after_three_seconds("the run lock off");
    c.finish();
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn keys_that_move_nothing_and_the_camera_keys_take_no_controls_and_the_movement_keys_do() {
    let mut c = Client::automating("keys");
    // G examines, I and C open windows, 1 is the first shortcut and F uses.
    let keys = [
        Key::new(0x47, 0x22),
        Key::new(0x49, 0x17),
        Key::new(0x43, 0x2E),
        Key::new(0x31, 0x02),
        Key::new(0x46, 0x21),
    ];
    for (i, key) in keys.iter().cycle().take(10).enumerate() {
        c.tap(*key);
        c.frames(SECOND);
        assert_eq!(c.hold(), (false, None), "press {i}");
    }
    // The walk key held alone moves nothing.
    c.key(SHIFT, true);
    c.frames(3 * SECOND);
    c.key(SHIFT, false);
    c.frames(2);
    assert_eq!(c.hold(), (false, None), "the walk key held");
    // The arrows turn the camera alone, however long they are held.
    c.key(LEFT_ARROW, true);
    for second in 1..=3 {
        c.frames(SECOND);
        assert_eq!(c.hold(), (false, None), "{second} s of turning the camera");
    }
    c.key(LEFT_ARROW, false);
    c.frames(2);
    assert_eq!(c.hold(), (false, None), "the camera key let go");
    // A movement key moves the character, and that takes the controls.
    c.tap(W);
    assert!(c.hold().0, "the step forward");
    c.hold_ends_after_three_seconds("the step forward");
    c.finish();
}

const ENTER: Key = Key::new(0x0D, 0x1C);
const I_KEY: Key = Key::new(0x49, 0x17);

impl Client {
    fn horizon(&self) -> &pyreal_horizon::runtime::HorizonFrontEnd {
        self.shell.horizon.ui.as_ref().expect("Horizon")
    }

    /// Where the log window's control `name` was drawn.
    fn log_control(&self, name: &str) -> pyreal_ui_kit::draw::Rect {
        self.horizon()
            .ui
            .hud
            .log
            .control(name)
            .unwrap_or_else(|| panic!("{name} is drawn"))
    }

    /// A press and a release at the middle of `r`.
    fn click_on(&mut self, r: pyreal_ui_kit::draw::Rect) {
        self.click((f64::from(r.x + r.w / 2.0), f64::from(r.y + r.h / 2.0)));
        self.frame();
    }
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_click_in_a_window_on_the_hotbar_or_on_the_chat_takes_no_controls() {
    let mut c = Client::automating("window-clicks");
    c.tap(I_KEY);
    c.frames(3);
    assert_eq!(c.hold(), (false, None), "the inventory opened");
    let (targets, layers) = c.controls();
    let at = 1 + layers
        .iter()
        .position(|l| l.name == "Inventory")
        .expect("the inventory is open");
    let slot = targets
        .iter()
        .find(|t| t.layer == at)
        .map(|t| t.rect)
        .expect("a slot");
    c.click_on(slot);
    c.frames(SECOND);
    assert_eq!(c.hold(), (false, None), "a click in the inventory");
    let bars = c
        .horizon()
        .ui
        .hud
        .layout
        .outlines
        .iter()
        .find(|(name, _)| name == "hotbars")
        .map(|(_, r)| *r)
        .expect("the hotbars are drawn");
    c.click_on(bars);
    c.frames(SECOND);
    assert_eq!(c.hold(), (false, None), "a click on the hotbar");
    let main = c.log_control("Main");
    c.click_on(main);
    c.frames(SECOND);
    assert_eq!(c.hold(), (false, None), "a click on the chat's tab");
    c.finish();
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn w_typed_in_the_chat_box_takes_no_controls_and_w_in_the_world_does_once_the_character_runs() {
    let mut c = Client::automating("typing");
    c.tap(ENTER);
    assert!(c.horizon().ui.hud.log.typing(), "the chat box is open");
    for i in 0..10 {
        c.event(HostEvent::KeyboardInput {
            key: W,
            pressed: true,
            text: Some("w".into()),
        });
        c.frames(SECOND / 2);
        assert!(
            !c.app.ui_context().movement_controls().forward,
            "key {i}: W typed ran the character"
        );
        c.key(W, false);
        c.frames(2);
        assert_eq!(c.hold(), (false, None), "key {i}: W typed");
    }
    assert!(c.horizon().ui.hud.log.typing(), "still typing");
    c.tap(ENTER);
    assert!(!c.horizon().ui.hud.log.typing(), "the line sent");
    c.frames(SECOND);
    assert_eq!(c.hold(), (false, None), "the line sent");
    // W in the world runs the character, and that takes the controls.
    c.key(W, true);
    c.frames(SECOND);
    assert!(c.app.ui_context().movement_controls().forward, "running");
    assert!(c.hold().0, "W in the world");
    let took: Vec<String> = c
        .host()
        .automation()
        .expect("an engine")
        .engine
        .log()
        .lines()
        .filter(|l| l.text.starts_with("You took the controls"))
        .map(|l| l.text.clone())
        .collect();
    assert_eq!(took, ["You took the controls: you moved forward."]);
    c.key(W, false);
    c.frame();
    c.hold_ends_after_three_seconds("W let go");
    c.finish();
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_left_drag_or_the_wheel_on_the_world_moves_only_the_camera_and_a_right_drag_steers_the_character_and_takes_the_controls(
) {
    let mut c = Client::automating("world-clicks");
    let world = (400.0, 250.0);
    c.event(HostEvent::CursorMoved {
        x: world.0,
        y: world.1,
    });
    c.frames(2);
    assert!(
        !c.horizon().ui.pointer_over_ui,
        "the pointer is on the world"
    );
    c.click(world);
    c.frames(SECOND);
    assert_eq!(c.hold(), (false, None), "a click on the world");
    // Either button dragged turns the camera; the right one also steers the character, under
    // the default character-based movement.
    for button in [MouseButton::Left, MouseButton::Right] {
        c.event(HostEvent::CursorMoved {
            x: world.0,
            y: world.1,
        });
        c.frame();
        c.event(HostEvent::MouseInput {
            button,
            pressed: true,
        });
        c.frame();
        for step in 1..=10 {
            c.event(HostEvent::CursorMoved {
                x: world.0 + f64::from(step) * 15.0,
                y: world.1,
            });
            c.frame();
            if button == MouseButton::Left {
                assert_eq!(c.hold(), (false, None), "{step} steps of the Left drag");
            }
        }
        c.event(HostEvent::MouseInput {
            button,
            pressed: false,
        });
        c.frames(3);
        if button == MouseButton::Left {
            assert_eq!(c.hold(), (false, None), "the Left drag let go");
        }
    }
    // The Right drag turned the character, and that takes the controls.
    assert!(c.hold().0, "Right steered the character");
    let took: Vec<String> = c
        .host()
        .automation()
        .expect("an engine")
        .engine
        .log()
        .lines()
        .filter(|l| l.text.starts_with("You took the controls"))
        .map(|l| l.text.clone())
        .collect();
    assert_eq!(
        took,
        ["You took the controls: you turned your character with the mouse."]
    );
    c.hold_ends_after_three_seconds("Right steered");
    // The wheel over the world zooms the camera alone.
    c.event(HostEvent::CursorMoved {
        x: world.0,
        y: world.1,
    });
    c.frame();
    c.event(HostEvent::MouseWheel { notches: 1.0 });
    c.frames(SECOND);
    assert_eq!(c.hold(), (false, None), "the wheel on the world");
    // Over a window it scrolls the window.
    c.tap(I_KEY);
    c.frames(3);
    let (targets, layers) = c.controls();
    let at = 1 + layers
        .iter()
        .position(|l| l.name == "Inventory")
        .expect("the inventory is open");
    let slot = targets
        .iter()
        .find(|t| t.layer == at)
        .map(|t| t.rect)
        .expect("a slot");
    c.event(HostEvent::CursorMoved {
        x: f64::from(slot.x + slot.w / 2.0),
        y: f64::from(slot.y + slot.h / 2.0),
    });
    c.frame();
    assert!(c.horizon().ui.pointer_over_ui, "over the inventory");
    c.event(HostEvent::MouseWheel { notches: -1.0 });
    c.frames(SECOND);
    assert_eq!(c.hold(), (false, None), "the wheel over a window");
    c.finish();
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_engines_hold_runs_down_and_starts_again_with_each_step_while_held() {
    let mut c = Client::automating("bar");
    c.tap(W);
    assert!(c.hold().0, "the step forward");
    let left = |c: &mut Client| c.status().hold_left.expect("the hold").as_secs_f32();
    let full = left(&mut c);
    assert!(full > 2.5, "{full}");
    for second in 1..=2u8 {
        c.frames(SECOND);
        let now = left(&mut c);
        let want = full - f32::from(second);
        assert!((now - want).abs() < 0.3, "{second} s: {now}, not {want}");
    }
    // A step while it is held: the engine's hold starts again.
    c.tap(W);
    assert!(left(&mut c) > 2.5, "full again");
    c.finish();
}

#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn the_rynthsuite_switch_in_options_stops_the_run_and_a_start_is_refused_while_it_is_off() {
    let off =
        pyreal_automation::Phase::Stopped("Stopped because RynthSuite was turned off.".into());
    let mut c = Client::automating("switch");
    let set = |c: &mut Client, on: bool| {
        let ui = c.shell.horizon.ui.as_mut().expect("Horizon");
        ui.apply_settings(&[("rynthsuite".to_owned(), on.to_string())]);
    };
    set(&mut c, false);
    c.frames(3);
    assert_eq!(c.status().phase, off);
    c.host()
        .ask_automation(pyreal_plugin_host::automation::Ask::Switch(
            pyreal_plugin_api::BotFeature::SelfBuff,
            true,
        ));
    c.frames(3);
    assert_eq!(c.status().phase, off, "a key or a button starts nothing");
    set(&mut c, true);
    c.frames(3);
    assert_eq!(c.status().phase, off, "turning it on starts nothing");
    c.finish();
}

/// RynthSuite on the plugin panel is the Enable RynthSuite option: each shows the other's change,
/// and either stops the run.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn rynthsuite_on_the_plugin_panel_is_the_switch_in_options() {
    use pyreal_plugin_host::UiInput;
    let mut c = Client::automating("panel-switch");
    c.host().show_panel();
    c.frames(2);
    let state = |c: &mut Client| {
        let dump = c
            .host()
            .window("dereth.plugins", "panel")
            .map(|w| w.tree.dump())
            .unwrap_or_default();
        ["running", "disabled"]
            .into_iter()
            .find(|s| dump.contains(&format!(r#"["RynthSuite","Built-In","{s}"]"#)))
            .expect("RynthSuite's row, first")
    };
    let on_panel = |c: &mut Client, input: UiInput| {
        c.host()
            .ui_input("dereth.plugins", "panel", input)
            .expect("taken");
        c.frames(3);
    };
    let button = |node: &str| UiInput::Click { node: node.into() };
    assert_eq!(state(&mut c), "running");
    on_panel(
        &mut c,
        UiInput::Select {
            node: "plugins".into(),
            rows: vec![1],
            column: None,
        },
    );
    on_panel(&mut c, button("disable"));
    assert!(!c.horizon().ui.options.rynthsuite, "the option");
    assert_eq!(state(&mut c), "disabled");
    assert_eq!(
        c.status().phase,
        pyreal_automation::Phase::Stopped("Stopped because RynthSuite was turned off.".into())
    );
    on_panel(&mut c, button("enable"));
    assert!(c.horizon().ui.options.rynthsuite, "the option");
    let ui = c.shell.horizon.ui.as_mut().expect("Horizon");
    ui.apply_settings(&[("rynthsuite".to_owned(), "false".to_owned())]);
    c.frames(3);
    assert_eq!(state(&mut c), "disabled", "the panel follows the option");
    c.finish();
}

/// A plugin that says, on its command, whether the door stands open.
const DOOR_READER: &str = r#"
commands.add("door", "is the door open", function()
	local o = game.world:get(0x70001801)
	print("open", o and o.open)
end)
"#;

/// A door the server opens and closes by its motion alone, as the retail servers and Empyrean do,
/// is open to a plugin once the client's animation of it has made its body ethereal, and shut again
/// once the close has made it solid; the server's description of it says solid throughout.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_door_the_server_opens_by_its_motion_is_open_to_a_plugin_while_its_body_is() {
    use pyreal_client_net::client_session::SessionEvent;
    use pyreal_primitives::{LocalTime, ObjectId};
    use pyreal_protocol::movement::{
        InterpretedMotionState, MovementBody, MovementBuffer, MovementSetObjectMovement,
    };
    use pyreal_protocol::objects::{ItemCreateObject, ObjectCreatePayload};
    use pyreal_protocol::types::physicsdesc;
    use pyreal_protocol::Opcode;
    const DOOR: ObjectId = ObjectId(0x7000_1801);
    /// The physics state's bit for a body everything passes through.
    const ETHEREAL: u32 = 0x4;
    /// The most frames the door's animation is given to open or close it: ten seconds.
    const FRAMES: usize = 300;

    let mut c = Client::new("door");
    c.install(plugin_host(vec![package("test.doors", DOOR_READER, "")]));
    c.frames(3);

    let at = c
        .app
        .world_state()
        .and_then(|w| w.character.as_ref())
        .map(pyreal_client_runtime::character::Character::position)
        .expect("the player's body");
    let apply = |c: &mut Client, opcode: Opcode, body: Vec<u8>| {
        let now = LocalTime(c.app.clock().local_time);
        c.app
            .probe_mut()
            .objects_mut()
            .apply_event(&SessionEvent::WorldObject { opcode, body }, now);
    };
    // A door ten metres from the body, shut: the Training Academy's door as a recorded session
    // describes it.
    let mut create = ObjectCreatePayload {
        id: DOOR,
        ..ObjectCreatePayload::default()
    };
    create.physicsdesc.bitfield |=
        physicsdesc::flags::SETUP | physicsdesc::flags::MTABLE | physicsdesc::flags::POSITION;
    create.physicsdesc.setup_id = Some(0x0200_05DA);
    create.physicsdesc.mtable_id = Some(0x0900_0086);
    create.physicsdesc.state = 0x0001_0018;
    create.physicsdesc.position = Some(pyreal_protocol::types::PositionWire {
        objcell_id: at.cell.0,
        frame: pyreal_protocol::types::Frame {
            origin: pyreal_protocol::types::Vec3 {
                x: at.frame.origin.x + 10.0,
                y: at.frame.origin.y,
                z: at.frame.origin.z,
            },
            orientation: pyreal_protocol::types::Quat::default(),
        },
    });
    create.physicsdesc.timestamps.instance = 1;
    create.wdesc.name = "Door".to_owned();
    create.wdesc.bitfield = 0x0000_1000;
    let body = pyreal_protocol::write_body(&ItemCreateObject(create)).expect("the create encodes");
    apply(&mut c, Opcode::ITEM_CREATE_OBJECT, body);
    c.frames(3);

    let body_open = |c: &Client| {
        let ch = c.app.world_state()?.character.as_ref()?;
        let h = ch.world.by_object_id(DOOR)?;
        ch.world.get(h).map(|o| o.state.is_ethereal())
    };
    let server_says_open = |c: &Client| {
        c.app
            .objects()
            .physics_state(DOOR)
            .map(|s| s & ETHEREAL != 0)
    };
    let read = |c: &mut Client| {
        c.run("test.doors", "door");
        c.console("test.doors").last().cloned().unwrap_or_default()
    };
    assert_eq!(body_open(&c), Some(false), "the door's body stands shut");
    assert_eq!(read(&mut c), "open\tfalse");

    // The server's motion for the door, as it opens and closes one: no state of its own.
    let mut stamp = 0u16;
    let mut motion = |c: &mut Client, command: pyreal_animation::MotionCommand| {
        stamp += 1;
        let p = c.app.objects().presence(DOOR).expect("the door");
        let movement = MovementSetObjectMovement::encode_movement(&MovementBuffer {
            movement_timestamp: p.movement_ts.wrapping_add(stamp),
            server_control_timestamp: p.server_control_ts.wrapping_add(stamp),
            autonomous: false,
            body: MovementBody {
                current_style: 61, // NonCombat in the retail command_ids table.
                interpreted: Some(InterpretedMotionState {
                    current_style: Some(61),
                    forward_command: command.to_index(),
                    ..InterpretedMotionState::default()
                }),
                ..MovementBody::default()
            },
        })
        .expect("the movement encodes");
        let m = MovementSetObjectMovement {
            id: DOOR,
            instance_sequence: p.instance,
            movement,
        };
        let body = pyreal_protocol::write_body(&m).expect("the motion encodes");
        apply(c, Opcode::MOVEMENT_SET_OBJECT_MOVEMENT, body);
    };
    let until = |c: &mut Client, open: bool| {
        for _ in 0..FRAMES {
            if body_open(c) == Some(open) {
                return;
            }
            c.frame();
        }
        panic!("the door's body never came to open = {open}");
    };

    motion(&mut c, pyreal_animation::MotionCommand::ON);
    until(&mut c, true);
    assert_eq!(server_says_open(&c), Some(false), "the server said nothing");
    assert_eq!(read(&mut c), "open\ttrue", "open as its body is");

    motion(&mut c, pyreal_animation::MotionCommand::OFF);
    until(&mut c, false);
    assert_eq!(read(&mut c), "open\tfalse", "shut as its body is");
    c.finish();
}

/// A desktop that makes each window asked for, `2` of its pixels to one of the game's.
#[derive(Debug, Default)]
struct Desktop {
    wanted: std::sync::Mutex<Vec<pyreal_client_contract::window::PopoutRequest>>,
    events: std::sync::Mutex<Vec<(u32, pyreal_client_contract::window::PopoutEvent)>>,
}

/// The game's window on it.
#[derive(Debug)]
struct OnDesktop(std::sync::Arc<Desktop>);

/// A window nothing can be drawn on.
#[derive(Debug)]
struct Nowhere;

mod desktop {
    use super::{Nowhere, OnDesktop};
    use pyreal_client_contract::window::{
        PopoutEvent, PopoutRequest, PopoutWindow, RawDisplayHandle, RawWindowHandle, ScreenMetrics,
        WindowHandles,
    };
    use raw_window_handle::{
        DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WebDisplayHandle,
        WebWindowHandle, WindowHandle,
    };
    use std::sync::Arc;

    impl HasWindowHandle for Nowhere {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            Err(HandleError::Unavailable)
        }
    }

    impl HasDisplayHandle for Nowhere {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            Err(HandleError::Unavailable)
        }
    }

    impl pyreal_client_runtime::platform::window::WindowHost for OnDesktop {
        fn client_size(&self) -> (u32, u32) {
            (800, 600)
        }

        fn screen_metrics(&self, _: (i32, i32, i32)) -> ScreenMetrics {
            pyreal_client_runtime::platform::window::headless_screen_metrics()
        }

        fn offers_popouts(&self) -> bool {
            true
        }

        fn set_popouts(&self, wanted: &[PopoutRequest]) {
            *self.0.wanted.lock().unwrap() = wanted.to_vec();
        }

        fn popouts(&self) -> Vec<PopoutWindow> {
            let wanted = self.0.wanted.lock().unwrap();
            let made = wanted.iter().map(|w| PopoutWindow {
                id: w.id,
                handles: WindowHandles {
                    display: RawDisplayHandle::Web(WebDisplayHandle::new()),
                    window: RawWindowHandle::Web(WebWindowHandle::new(1)),
                },
                target: Arc::new(Nowhere),
                size: (w.size.0 * 2, w.size.1 * 2),
                pixels_per_unit: 2.0,
                shown: true,
                at: Some((40, 50)),
                origin: None,
                screen: None,
                in_front: false,
            });
            made.collect()
        }

        fn take_popout_events(&self) -> Vec<(u32, PopoutEvent)> {
            std::mem::take(&mut self.0.events.lock().unwrap())
        }
    }
}

/// A RynthLua script's window goes out of the game's by its strip's button: a press where its
/// button is drawn there reaches the script, a list opened over its edge makes room for itself,
/// its strip moves it, and the window system's close takes it away.
#[test]
#[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
fn a_scripts_window_works_in_a_window_of_its_own() {
    use pyreal_client_contract::window::PopoutEvent;
    use pyreal_plugin_host::scripts::{MemoryScripts, ScriptAsk};
    const SCRIPT: &str = r#"
local views, ImGui = require("views"), require("imgui")
local h = views.Huds.CreateHud("Out")
h.DefaultSize = {200, 90}
h.Visible = true
local n = 0
h.OnRender.Add(function()
  if ImGui.Button("Go", {80, 20}) then print("pressed") end
  _, n = ImGui.Combo("Kind", n, {"a", "b", "c", "d", "e", "f"})
end)
"#;
    let config = HostConfig::new(
        "dereth-desktop",
        vec![
            pyreal_plugin_api::HostCapability::Core,
            pyreal_plugin_api::HostCapability::UiImmediate,
        ],
    );
    let host = PluginHost::new(
        config,
        Box::new(pyreal_plugin_lua::LuauEngine),
        Box::new(pyreal_plugin_host::StaticSource { packages: vec![] }),
        Box::new(MemoryStorage::default()),
    )
    .with_scripts(
        Box::new(pyreal_plugin_lua::RynthLuaEngine),
        Box::new(MemoryScripts::default().with("out", SCRIPT)),
        Box::new(pyreal_plugin_host::storage::MemoryFiles::default()),
    );
    let mut c = Client::new("script-popout");
    let desktop = std::sync::Arc::new(Desktop::default());
    c.app.window = Box::new(OnDesktop(std::sync::Arc::clone(&desktop)));
    let ui = c.shell.horizon.ui.as_mut().expect("Horizon");
    ui.ui.options.allow_popouts = true;
    c.install(host);
    c.frames(2);
    c.host().script_ask(ScriptAsk::Start("out".into()));
    c.frames(2);
    c.host().script_ask(ScriptAsk::Allow(Default::default()));
    c.shell
        .horizon
        .ui
        .as_mut()
        .unwrap()
        .ui
        .windows
        .close(pyreal_horizon::ui::panels::WindowId::Lua);
    // A script's clock is the wall's.
    let wait = |c: &mut Client, done: &dyn Fn(&mut Client) -> bool| {
        let began = std::time::Instant::now();
        while !done(c) {
            assert!(
                began.elapsed().as_secs() < 5,
                "{:?}",
                c.host().script_strips()
            );
            c.frame();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    wait(&mut c, &|c| !c.host().script_strips().is_empty());
    let strip = c.host().script_strips()[0].clone();
    let pop = strip.pop.expect("windows go out here");
    let middle = |r: pyreal_plugin_host::immediate::Rect| {
        (f64::from(r.x + r.w / 2.0), f64::from(r.y + r.h / 2.0))
    };
    c.click(middle(pop));
    c.frames(3);
    let wanted = || desktop.wanted.lock().unwrap().clone();
    let w = wanted();
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!((w[0].title.as_str(), w[0].size), ("Out", (200, 90)));

    // The game's window has nothing there now; its own does, at its own scale.
    let id = w[0].id;
    let tell = |c: &mut Client, events: &[PopoutEvent]| {
        for e in events {
            desktop.events.lock().unwrap().push((id, *e));
            c.frames(2);
        }
    };
    let press = |c: &mut Client, x: f64, y: f64| {
        let button = |pressed| PopoutEvent::Button { button: 0, pressed };
        let to = PopoutEvent::PointerMoved { x, y };
        tell(c, &[to, button(true), button(false)]);
    };
    let (gx, gy) = (
        f64::from(strip.rect.x) + 40.0,
        f64::from(strip.rect.y) + 42.0,
    );
    c.click((gx, gy));
    std::thread::sleep(std::time::Duration::from_millis(120));
    c.frames(5);
    let said = |c: &mut Client| {
        let console = c.host().script_console("out").expect("it runs");
        console.lines().filter(|l| *l == "pressed").count()
    };
    assert_eq!(said(&mut c), 0);
    press(&mut c, 80.0, 84.0);
    wait(&mut c, &|c| said(c) == 1);

    // Its list opens past its lower edge, and the window grows to show it.
    press(&mut c, 80.0, 144.0);
    wait(&mut c, &|_| wanted()[0].size.1 > 100);
    press(&mut c, 380.0, 60.0);
    wait(&mut c, &|_| wanted()[0].size == (200, 90));

    // Its strip holds the window; where it stands is kept.
    let to = PopoutEvent::PointerMoved { x: 40.0, y: 20.0 };
    desktop.events.lock().unwrap().extend([
        (id, to),
        (
            id,
            PopoutEvent::Button {
                button: 0,
                pressed: true,
            },
        ),
    ]);
    let mut held = false;
    for _ in 0..3 {
        c.frame();
        held |= wanted()[0].moving;
    }
    assert!(held);
    assert_eq!(wanted()[0].at, Some((40, 50)));
    tell(
        &mut c,
        &[PopoutEvent::Button {
            button: 0,
            pressed: false,
        }],
    );

    tell(&mut c, &[PopoutEvent::CloseRequested]);
    c.frames(3);
    assert!(wanted().is_empty() && c.host().script_strips().is_empty());
    c.finish();
}
