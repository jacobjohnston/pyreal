//! rynth-sim: the real client with RynthSuite, against the real server, headless and on one virtual
//! clock, as fast as the two can go.
//!
//! The server is `empyrean-sim` from the Dereth fork, a child process: a whole Empyrean world on a
//! virtual clock with no socket and no database files. This side is a real [`App`] on
//! `SimPresentation` (the world and the character's body, no device) with the plugin host and
//! RynthSuite installed as the desktop installs them. The client's network is the real
//! `ClientNetwork` with no socket: each step its datagrams go down the pipe and the server's come
//! back, the retail wire as it is.
//!
//! One step is a client frame (1/30 s) and two server ticks. The server works on step N while the
//! client draws the same step from what the server sent in the step before, so each way takes one
//! step.
//! Nothing reads the wall clock for anything that changes what happens.
//!
//! A run's scenario ([`scenario::Scenario`]) names the character backup, where it begins, the
//! RynthSuite features to turn on and for how long. What it writes is [`report`]'s.

pub mod analysis;
pub mod chat;
pub mod clock;
pub mod party;
pub mod pipe;
pub mod report;
pub mod scenario;
pub mod settings;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Instant;

use pyreal_client::app::App;
use pyreal_client_runtime::config::Config;
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::Ask;
use pyreal_primitives::time::LocalTime;

pub use scenario::Scenario;

/// One step: a client frame.
pub const FRAME: f64 = 1.0 / 30.0;
/// The server's ticks in a step, each 1/60 s.
pub const TICKS_PER_FRAME: u32 = 2;

/// Where the files of a run are, and the server it runs.
#[derive(Debug, Clone)]
pub struct RunPaths {
    /// The `empyrean-sim` binary.
    pub server: PathBuf,
    /// The End of Retail data files, for both sides.
    pub dats: PathBuf,
    /// The End of Retail files beside an older set, for the client, as a player has them.
    pub later: Option<PathBuf>,
    /// The era the server names, as one of an older world does; `None`: told by the data files.
    pub era: Option<pyreal_primitives::EraId>,
    /// The world pack the server plays.
    pub pack: PathBuf,
    /// The run's own folder: its settings, the logs, the results.
    pub out: PathBuf,
    /// The player's Pyreal settings folder and RynthSuite folder, read for the character's
    /// settings, never written.
    pub player_settings: PathBuf,
    pub player_suite: PathBuf,
}

/// Run `s` and write its results; the results' summary.
///
/// # Errors
/// A server that does not start or answer, or a client that does not come up.
pub fn run(
    s: &Scenario,
    paths: &RunPaths,
    seed: u64,
    quiet: bool,
) -> Result<report::Results, String> {
    let wall = Instant::now();
    // The run makes its settings and RynthSuite folders new inside its own: never over the
    // player's.
    let out = paths
        .out
        .canonicalize()
        .unwrap_or_else(|_| paths.out.clone());
    for theirs in [&paths.player_settings, &paths.player_suite] {
        let theirs = theirs.canonicalize().unwrap_or_else(|_| theirs.clone());
        if theirs.starts_with(&out) || out.starts_with(&theirs) {
            return Err(format!(
                "{} holds or is inside the player's folders; give the run a folder of its own",
                paths.out.display()
            ));
        }
    }
    std::fs::create_dir_all(&paths.out).map_err(|e| e.to_string())?;
    let settings = paths.out.join("settings");
    let backup = settings::backup_json(&s.character_path(), &paths.out)?;
    let world_name = "Sim";
    settings::copy_character_settings(
        &paths.player_settings,
        &paths.player_suite,
        &settings,
        &s.settings_world,
        &s.settings_host,
        world_name,
        SIM_HOST_KEY,
    )?;

    let mut server_args: Vec<String> = s
        .what_if
        .iter()
        .flat_map(|w| ["--what-if".to_owned(), w.clone()])
        .collect();
    server_args.extend([
        "--dats".into(),
        paths.dats.display().to_string(),
        "--pack".into(),
        paths.pack.display().to_string(),
        "--character".into(),
        backup.display().to_string(),
        "--at".into(),
        s.at.clone(),
        "--seed".into(),
        seed.to_string(),
        "--world-name".into(),
        world_name.into(),
        "--log".into(),
        paths.out.join("server.log").display().to_string(),
    ]);
    let mut server = pipe::Server::start(&paths.server, &server_args, &s.console)?;
    let hello = server.hello.clone();
    let mut rec_settings_note: Option<String> = None;
    let character = hello
        .get("character")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if !quiet {
        eprintln!(
            "rynth-sim: {} at level {} on the sim server, {} items",
            character,
            hello
                .get("level")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0),
            hello
                .get("items")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0),
        );
    }

    settings::change_character_settings(&settings, world_name, &character, &s.settings)?;
    settings::change_monster_rules(&settings, world_name, &s.monster_rules)?;
    if !s.settings.is_empty() || !s.monster_rules.is_empty() {
        rec_settings_note = Some(format!(
            "{}{}",
            toml::to_string(&s.settings).unwrap_or_default(),
            if s.monster_rules.is_empty() {
                String::new()
            } else {
                format!(
                    "[every monster rule]\n{}",
                    toml::to_string(&s.monster_rules).unwrap_or_default()
                )
            }
        ));
    }
    let time = clock::SharedTime::default();
    let mut app = build_app(
        paths,
        &settings,
        &character,
        "sim",
        None,
        &time,
        s.interface,
    )?;
    // The chat the client shows, copied for the run's record.
    let chat_lines: std::rc::Rc<std::cell::RefCell<Vec<String>>> = std::rc::Rc::default();
    if let Some(host) = app.install_frame_hook(Box::new(chat::NoHook)) {
        app.install_frame_hook(Box::new(chat::ChatTap::new(host, chat_lines.clone())));
    }
    let net = pyreal_client_runtime::net::ClientNetwork::new(
        &format!("{SIM_HOST}:{SIM_PORT}"),
        SIM_PORT,
        "sim",
        "sim",
        // The connection's sequence number is the server's to ignore; the seed's, not the clock's.
        u32::try_from(seed & 0xFFFF_FFFF).unwrap_or(1),
    )
    .map_err(|e| format!("{e:?}"))?;
    app.attach_relay_network(net)
        .map_err(|_| "the client already has a network".to_owned())?;

    for step in &s.steps {
        Scenario::features(&step.on)?;
        Scenario::features(&step.off)?;
    }
    let mut rec = report::Recorder::new(s, seed, &paths.out, &hello)?;
    if let Some(changed) = rec_settings_note {
        rec.note(
            0.0,
            "client",
            &format!("Settings changed for this run: {}", changed.trim()),
        );
    }
    let end = s.minutes * 60.0;
    let mut entered_at: Option<f64> = None;
    // The next step, and since when it has been waited for.
    let mut next_step = 0;
    let mut step_from = 0.0_f64;
    let mut console: Vec<String> = Vec::new();
    // A death is a failure: the run ends a little after it, once its last lines are in.
    let mut ends_at = end;
    let mut inbox: Vec<(u8, Vec<u8>)> = Vec::new();
    let mut outbox: Vec<(u8, Vec<u8>)> = Vec::new();
    // The client's own place over the last 3 s (time, x, y, z, heading, move-to-states and
    // position reports sent so far), put beside the server's trail on a trap.
    let mut client_trail: std::collections::VecDeque<[f64; 7]> = std::collections::VecDeque::new();
    let mut t = 0.0_f64;
    let mut next_note = 60.0;
    loop {
        server.send_step(TICKS_PER_FRAME, &outbox, &console)?;
        console.clear();
        t += FRAME;
        time.set(t);
        if let Some(net) = app.network_mut() {
            for (port, bytes) in inbox.drain(..) {
                net.feed(&bytes, server_addr(port), LocalTime(t));
            }
        }
        if !app.frame() {
            rec.note(t, "client", "The client shut itself down.");
            break;
        }
        if let Some(c) = app.world.as_ref().and_then(|w| w.character.as_ref()) {
            let p = c.position();
            client_trail.push_back([
                t,
                f64::from(p.frame.origin.x),
                f64::from(p.frame.origin.y),
                f64::from(p.frame.origin.z),
                f64::from(pyreal_primitives::frame::get_heading(&p.frame)),
                app.position.stats.movement_events as f64,
                app.position.stats.position_events as f64,
            ]);
            while client_trail.front().is_some_and(|f| t - f[0] > 3.0) {
                client_trail.pop_front();
            }
        }
        outbox = app
            .network_mut()
            .map(|n| n.take_outgoing())
            .unwrap_or_default()
            .into_iter()
            .map(|(bytes, to)| (u8::from(to.port() == SIM_PORT + 1), bytes))
            .collect();
        for line in trace::LINES
            .lock()
            .map(|mut l| std::mem::take(&mut *l))
            .unwrap_or_default()
        {
            rec.note(t, "trace", &line);
        }
        for line in chat_lines.borrow_mut().drain(..) {
            rec.chat(t, &line);
        }
        if let Some((total, unassigned)) = experience(&app) {
            rec.experience(t, total, unassigned);
        }
        if let Some(n) = pyreal_client::plugins::host_mut(&mut app).and_then(|h| h.automation()) {
            rec.rynth(n.engine.log().lines());
        }
        let reply = server.read_reply()?;
        inbox = reply.datagrams;
        for f in &reply.facts {
            if f.get("kind").and_then(serde_json::Value::as_str) == Some("trap") {
                // Whether the client knew the plate was there: what a patrol could keep off.
                let plate = f
                    .get("plate")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0);
                let knew = u32::try_from(plate).is_ok_and(|p| {
                    app.objects
                        .world
                        .weenie(pyreal_primitives::ObjectId(p))
                        .is_some()
                });
                let mut f = f.clone();
                f["client_knew"] = serde_json::Value::Bool(knew);
                f["client_trail"] = serde_json::json!(client_trail.iter().collect::<Vec<_>>());
                rec.fact(&f);
            } else {
                rec.fact(f);
            }
        }
        if entered_at.is_none() && rec.in_world() {
            entered_at = Some(t);
            step_from = t;
            rec.note(t, "client", "In the world.");
        }
        if rec.deaths() > 0 && ends_at >= end {
            ends_at = t + AFTER_DEATH;
            rec.moving(t, false);
            rec.note(
                t,
                "client",
                "The character died, so the run ends: a death is a failure.",
            );
        }
        if entered_at.is_some() {
            if let Some(step) = s.steps.get(next_step) {
                if let Some(why) = step_due(&mut app, step, step_from, t - step_from) {
                    let mut why = why;
                    if let Some(host) = pyreal_client::plugins::host_mut(&mut app) {
                        why = format!("{why}; before: {}", key_state(host));
                        if step.stop_all {
                            host.ask_automation(Ask::StopAll);
                            why = format!("{why}; Stop All");
                        }
                        if step.panic {
                            host.ask_automation(Ask::Panic);
                            why = format!("{why}; the panic key");
                        }
                        if !step.ra.is_empty() {
                            host.automation_word(step.ra.clone());
                            why = format!("{why}; /ra {}", step.ra.join(" "));
                        }
                        if step.patrol_key {
                            why = format!("{why}; {}", press_patrol_key(host));
                        }
                        if step.hunt_key {
                            why = format!("{why}; {}", press_hunt_key(host));
                        }
                    }
                    rec.note(t, "step", &format!("{} ({why})", step.say));
                    if let Some(host) = pyreal_client::plugins::host_mut(&mut app) {
                        if !step.on.is_empty() {
                            host.ask_automation(Ask::Resume);
                        }
                        for f in Scenario::features(&step.on)? {
                            host.ask_automation(Ask::Switch(f, true));
                        }
                        for f in Scenario::features(&step.off)? {
                            host.ask_automation(Ask::Switch(f, false));
                        }
                        // The Patrol key lays the patrol and turns on what walks it.
                        if step.patrol {
                            if let Some(mut w) = host.automation().map(|n| n.where_to_hunt.clone())
                            {
                                w.patrol = true;
                                host.set_where_to_hunt(w);
                            }
                        }
                    }
                    console.extend(
                        step.console
                            .iter()
                            .map(|l| l.replace("{character}", &character)),
                    );
                    if step.patrol || step.hunt_key || Scenario::moves(&step.on) {
                        rec.moving(t, true);
                    }
                    if Scenario::moves(&step.off) {
                        rec.moving(t, false);
                    }
                    next_step += 1;
                    step_from = t;
                }
            }
        }
        if !quiet && t >= next_note {
            next_note += 60.0;
            eprintln!("{}", rec.progress(t, wall.elapsed().as_secs_f64()));
        }
        if t >= ends_at + 1e-9 || (entered_at.is_none() && t > 120.0) {
            break;
        }
    }
    if entered_at.is_none() {
        rec.note(
            t,
            "client",
            "The character never entered the world in two minutes.",
        );
    }
    pyreal_client::plugins::flush(&mut app);
    server.quit();
    let wall_secs = wall.elapsed().as_secs_f64();
    rec.finish(t, wall_secs)
}

/// What the Patrol and Hunt keys show, and the switches and flag behind them, for a step's note.
fn key_state(host: &mut pyreal_plugin_host::PluginHost) -> String {
    let Some(n) = host.automation() else {
        return "no RynthSuite".to_owned();
    };
    let route = n.engine.is_on(BotFeature::CombatRoute);
    let onoff = |on: bool| if on { "on" } else { "off" };
    format!(
        "Patrol key shows {}, Hunt key shows {}, Hunting a route {}, Hunting an area {}, \
         Auto-Combat {}, Patrol flag {}",
        onoff(n.where_to_hunt.patrol && route),
        onoff(hunt_key_shown(n)),
        onoff(route),
        onoff(n.engine.is_on(BotFeature::CombatRoam)),
        onoff(n.engine.is_on(BotFeature::Combat)),
        n.where_to_hunt.patrol
    )
}

/// Whether the Hunt key shows on, as the RynthAi panel shows it: Hunting an area on, or in a
/// dungeon the patrol running. An inside cell is taken for a dungeon.
fn hunt_key_shown(n: &pyreal_plugin_host::automation::Native) -> bool {
    let patrolling = n.where_to_hunt.patrol && n.engine.is_on(BotFeature::CombatRoute);
    if patrolling {
        n.nav_in_dungeon()
    } else {
        n.engine.is_on(BotFeature::CombatRoam)
    }
}

/// The Hunt key pressed as the RynthAi panel presses it (Horizon's `rynthai_request`): in a
/// dungeon it starts the Dungeon Patrol, which the client says, and stops the one running;
/// elsewhere it switches Hunting an area. Says what it showed.
pub fn press_hunt_key(host: &mut pyreal_plugin_host::PluginHost) -> String {
    let Some(n) = host.automation() else {
        return "no RynthSuite".to_owned();
    };
    let shown = hunt_key_shown(n);
    let dungeon = n.nav_in_dungeon();
    let route = n.engine.is_on(BotFeature::CombatRoute);
    let patrolling = n.where_to_hunt.patrol && route;
    let mut w = n.where_to_hunt.clone();
    w.patrol = false;
    match (dungeon, shown) {
        (true, false) => {
            host.hunt_patrol();
            "the Hunt key showed off in a dungeon: pressed on, for the Dungeon Patrol".to_owned()
        }
        (true, true) if patrolling => {
            host.set_where_to_hunt(w);
            host.ask_automation(Ask::Switch(BotFeature::CombatRoute, false));
            host.ask_automation(Ask::Switch(BotFeature::CombatRoam, false));
            "the Hunt key showed on in a dungeon: pressed off, and the Dungeon Patrol with it"
                .to_owned()
        }
        (_, true) => {
            host.ask_automation(Ask::Switch(BotFeature::CombatRoam, false));
            "the Hunt key showed on: pressed off".to_owned()
        }
        (false, false) => {
            // An area is hunted with no patrol and no route.
            w.route = None;
            host.set_where_to_hunt(w);
            host.drop_route();
            if route {
                host.ask_automation(Ask::Switch(BotFeature::CombatRoute, false));
            }
            host.ask_automation(Ask::Switch(BotFeature::CombatRoam, true));
            "the Hunt key showed off: pressed on".to_owned()
        }
    }
}

/// The Patrol key pressed as the RynthAi panel presses it (Horizon's `rynthai_patrol`): it shows
/// on while the patrol is the mode and Hunting a route is on. Says what it showed.
pub fn press_patrol_key(host: &mut pyreal_plugin_host::PluginHost) -> String {
    let Some(n) = host.automation() else {
        return "no RynthSuite".to_owned();
    };
    let shown = n.where_to_hunt.patrol && n.engine.is_on(BotFeature::CombatRoute);
    let mut w = n.where_to_hunt.clone();
    w.patrol = !shown;
    if shown {
        host.set_where_to_hunt(w);
        host.ask_automation(Ask::Switch(BotFeature::CombatRoute, false));
        "the Patrol key showed on: pressed off".to_owned()
    } else {
        host.ask_automation(Ask::Switch(BotFeature::CombatRoam, false));
        host.set_where_to_hunt(w);
        "the Patrol key showed off: pressed on".to_owned()
    }
}

/// Whether `step` is due, `waited` seconds after the step before began at `from`; why, when it
/// is.
fn step_due(app: &mut App, step: &scenario::Step, from: f64, waited: f64) -> Option<String> {
    if waited < step.after {
        return None;
    }
    let Some(text) = &step.until_log else {
        return Some(format!("after {:.0} s", step.after));
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let since = clock::START_UNIX_MS + (from * 1000.0) as u64;
    let says = pyreal_client::plugins::host_mut(app)
        .and_then(|h| h.automation())
        .is_some_and(|n| {
            n.engine
                .log()
                .lines()
                .any(|l| l.at.unix_ms >= since && l.text.contains(text.as_str()))
        });
    if says {
        Some(format!("RynthSuite logged \"{text}\""))
    } else if waited >= step.after + step.max_wait {
        Some(format!("{:.0} s without \"{text}\"", step.max_wait))
    } else {
        None
    }
}

/// The character's total and unassigned experience, as the server last reported them.
fn experience(app: &App) -> Option<(i64, i64)> {
    use pyreal_client_model::{StatKey, StatType, StatValue};
    let world = &app.objects.world;
    let q = world.weenie(world.player?)?.qualities.as_ref()?;
    let int64 = |id| match q.get(StatKey::new(StatType::Int64, id)) {
        Some(StatValue::Int64(n)) => Some(n),
        _ => None,
    };
    Some((int64(1)?, int64(2).unwrap_or(0)))
}

/// Seconds a run goes on after a death, for the lines that follow it.
const AFTER_DEATH: f64 = 2.0;

/// Messages taken a frame in portal space.
const PORTAL_MESSAGES_A_FRAME: u32 = 50;

/// The sim server's address on the client's side.
pub const SIM_HOST: &str = "10.0.0.1";
pub const SIM_PORT: u16 = 9000;
/// How the client's files name that server (`<host>_<port>`, dots as underscores).
pub const SIM_HOST_KEY: &str = "10_0_0_1_9000";

fn server_addr(port: u8) -> SocketAddr {
    SocketAddr::new(
        IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)),
        SIM_PORT + u16::from(port),
    )
}

/// The client: headless on `SimPresentation` and the run's clock, entering the world as
/// `character` of `account`, with the plugin host installed, the world's `policy` file and the
/// interface when `interface`.
fn build_app(
    paths: &RunPaths,
    settings: &Path,
    character: &str,
    account: &str,
    policy: Option<String>,
    time: &clock::SharedTime,
    interface: bool,
) -> Result<App, String> {
    let cfg = Config {
        headless: true,
        connect: false,
        sound: false,
        ui: interface,
        width: 800,
        height: 600,
        dat_dir: paths.later.as_ref().unwrap_or(&paths.dats).clone(),
        classic_dat_dir: paths.later.is_some().then(|| paths.dats.clone()),
        era: paths.era,
        preferences_file: settings.join("UserPreferences.ini"),
        preferences_named: true,
        account: account.into(),
        account_as_typed: account.into(),
        vg_password: "sim".into(),
        host: SIM_HOST.into(),
        port: u32::from(SIM_PORT),
        enter_world: true,
        start_char: character.into(),
        linger: f64::MAX,
        plugins: true,
        simulated_time: true,
        ..Config::default()
    };
    let present = Box::new(pyreal_client_runtime::sim_present::SimPresentation::new(
        800, 600,
    ));
    let mut app = App::with_platform(cfg, present, clock::platform(time))
        .map_err(|e| format!("the client did not come up: {e}"))?;
    app.start_shell()
        .map_err(|e| format!("the client's shell did not come up: {e}"))?;
    // The client's two switches for a client stepped faster than the clock: each frame waits for
    // the plans it asked for, and portal space is paced by messages and frames, not milliseconds.
    app.travel.wait_for_plans = true;
    app.pace_portal_by_messages(Some(PORTAL_MESSAGES_A_FRAME));
    app.defer_static_scene(pyreal_client_runtime::scene::SceneConfig {
        character: true,
        ..pyreal_client_runtime::scene::SceneConfig::default()
    });
    let plugins = pyreal_client::plugins::DesktopPlugins {
        settings_dir: Some(settings.to_path_buf()),
        extra_dirs: Vec::new(),
        offered_dirs: Vec::new(),
        bundled_dir: None,
        watch: false,
        policy,
        policy_source: None,
        server_host: Some(SIM_HOST.into()),
        weakness_table: None,
    };
    plugins.install(&mut app);
    if let Some(host) = pyreal_client::plugins::host_mut(&mut app) {
        host.set_automation_steady(true);
        host.set_automation_wall(Some(clock::START_UNIX_MS));
    }
    Ok(app)
}

/// The client's log lines, taken into the run's events when `PYREAL_SIM_TRACE` is set.
pub mod trace {
    use std::sync::Mutex;
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    /// The lines taken since the last frame.
    pub static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());
    struct Capture;
    struct Msg(String);
    impl tracing::field::Visit for Msg {
        fn record_debug(&mut self, f: &tracing::field::Field, v: &dyn std::fmt::Debug) {
            use std::fmt::Write;
            if f.name() == "message" {
                let _ = write!(self.0, "{v:?}");
            } else {
                let _ = write!(self.0, " {}={v:?}", f.name());
            }
        }
    }
    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Capture {
        fn on_event(&self, e: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
            if *e.metadata().level() > tracing::Level::INFO {
                return;
            }
            let mut m = Msg(format!("[{}] ", e.metadata().target()));
            e.record(&mut m);
            if let Ok(mut l) = LINES.lock() {
                l.push(m.0);
            }
        }
    }
    /// Takes the client's log lines from here on, when `PYREAL_SIM_TRACE` is set.
    pub fn install() {
        if std::env::var_os("PYREAL_SIM_TRACE").is_some() {
            let _ = tracing_subscriber::registry().with(Capture).try_init();
        }
    }
}
