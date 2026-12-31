//! The client with no UI, no device and no window: the application state machine, its frame loop
//! and everything the frame needs that is not drawing or an OS call.
//!
//! **Depends on** the shared data and engine crates (`pyreal-primitives`, `pyreal-dat`,
//! `pyreal-assets`, `pyreal-world-data`, `pyreal-landscape`, `pyreal-terrain`, `pyreal-physics`,
//! `pyreal-animation`, `pyreal-navigation`),
//! the wire (`pyreal-transport`, `pyreal-protocol`, `pyreal-client-net`, and `pyreal-wire1999` for
//! 1999 worlds), the object model and
//! contract (`pyreal-client-model`, `pyreal-client-contract`), shared rules (`pyreal-rules`),
//! display formatting (`pyreal-presentation`) and the sound engine
//! (`pyreal-audio`). **Used by** the client (`pyreal-client`) and
//! its test kit (`pyreal-testkit`).
//!
//! **Must never** reach drawing implementations, a device or a platform: its production tree holds no crate
//! under `pyreal/client/crates/` and none of `winit`, `windows`, `cpal` or `ash`, and its code
//! names no drawing or UI crate (`cargo xtask seams`, `seam: client-runtime deps`, `seam:
//! client-runtime code`). Nor does it name a key, a key map, an input map or a device message
//! (`seam: action seam code`): what the player does arrives as actions. A module that cannot
//! compile without one of those belongs in `pyreal-client`. It never prints and installs no log
//! subscriber: its progress and problems are `tracing` events, and the frame loop's spans, for
//! whichever subscriber the binary running it has installed (`seam: library logging`).
//!
//! What draws and what answers the player plugs in: a platform ([`app::Platform`]: the window, the
//! clock, the frame pacer), a presentation ([`present::Presentation`]: the device) and a front end
//! ([`shell::Shell`]: the UI and whatever else draws over the world). The runtime decides the
//! frame's order and calls each piece at its step; a test, a replay harness or a headless client
//! runs it with the null version of all three. [`actions`] is the input seam: an action id with a
//! phase, injected by a script or handed on by a front end's device input, run through the
//! movement, camera, combat and emote handlers here.

/// A bug report's content: the recent log lines, the scrubber, the details and the sent list.
pub mod bug_report;

/// The core string table: its numbered strings, and the display names the client composes from
/// them.
pub mod corestrings;

/// The client's ordered teardown list, as plain state.
pub mod shutdown;

/// A rate limit for the console's state lines.
pub mod report_gate;

/// Measurements accumulated by the HUD and interaction owners.
pub mod stats;

/// `ClientNetwork`: the UDP socket handed to `pyreal_client_net::client_session`, and nothing else.
pub mod net;

/// What the player is shown when the first connection fails, and the exit that follows it.
pub mod connect_failure;

/// The device-free half of the client's platform seam: the window, the clock, the text
/// conversion, the error box, the audio endpoint and the other host answers.
pub mod platform;

/// The frame's step list: what `App::frame` did, in order.
pub mod frame;
/// `@report`'s frame cost: what share of the frame each part of the picture takes.
pub mod frame_cost;
/// The frame's event log. `App`'s ~30 test-only counters are one-line reads over it, and a
/// replay harness's golden event log is built on it.
pub mod frame_events;
/// Hitch reports: the last thirty seconds of frames, saved when one is slow or when asked.
pub mod hitch;
/// Low-Power Mode: the card in place of the world, the frame's rate and what wakes it.
pub mod low_power;
/// The Client Monitor: the client's own CPU, memory, frames and power.
pub mod monitor;
pub mod perf;
/// `@perfcapture`: every frame's time for a few seconds, saved to a file.
pub mod perf_capture;
/// The interface's, the plugins' and RynthSuite's share of a frame.
pub mod perf_parts;
/// `@report`: one line saying where the camera is and how the frame is drawn.
pub mod report;

/// Opening the four retail dats: the seam every other module reads assets through.
pub mod assets;

/// The setup / gfxobj model cache and the placement-frame ids.
pub mod models;

/// Which records two eras' portal files share by id are the same object in both.
pub mod object_identity;

/// What DreamWeave says of the account's characters at character select.
pub mod dreamweave_characters;

/// The dropped-opcode ledger.
pub mod dropped;

/// The live diagnostic trace targets (`pyreal::trace::*`) and their filter checks. The two
/// functions that read a live UI tree stay in `pyreal_client_shell::trace`.
pub mod trace;

/// `send_request`: the one place a `pyreal_client_model::Request` becomes bytes on a session.
pub mod requests;

/// `StartsTrue`, the named `bool` whose zero value is `true`.
pub mod flags;

// The object / character / physics chain.

/// A world's records published over HTTP, as the AC Overlay client patch reads them.
pub mod ac_overlay;
pub mod between_ticks;
/// The top of a body as it is drawn this frame, where an interface puts a name over it.
pub mod body_top;
pub mod bulk_patch;
/// The free camera and the character camera.
pub mod camera;
/// The embodied character.
pub mod character;
/// The DDD data-cache patch path: receive a patch, validate it, put it in the world's overlay.
pub mod ddd;
/// Explore mode: the world with no server, flown through with the free camera.
pub mod explore;
/// Combat input's jump callbacks: the charge and its release.
pub mod jump;
/// The objects the server puts in the world, made solid.
pub mod object_physics;
/// Player-object range checks, client half.
pub mod object_range;
/// The objects the server puts in the world.
pub mod objects;
/// The orbit camera an interface may choose in place of the game's own, and the camera-based
/// movement that goes with it.
pub mod orbit;
/// `WorldObjects`'s pick, and the geometry it sweeps. `impl PickScene for WorldScene` stays in
/// the scene crate's `pick_scene` implementation, because `WorldScene` is `pyreal-scene`'s.
pub mod pick;
/// The pick's geometry: the pick ray, the sphere and polygon tests, and the sweep over the parts
/// a frame draws.
pub mod pick_geometry;
/// Per-object selection geometry, client half.
pub mod selection_geometry;
/// The art pack a world's server serves: checked, kept for that world, fetched again when it changes.
pub mod served_pack;
/// The world's overlay folder: where it is, the blocklist, and laying it over the store.
pub mod world_overlay;

/// The teleport / portal animation, wired to the smart box. The model it drives is
/// `pyreal_client_contract::teleport`.
pub mod teleport;

// The client's own preference state. The store is `pyreal_client_contract::options` and the
// backend *selection* is `pyreal_client_contract::RendererChoice`, so neither file needs the UI or
// the device.

/// The command line and the preferences file. `Config` is what `main` builds and
/// `App` is constructed from; `Preferences` is the `UserPreferences.ini` it reads.
pub mod config;
/// Which community server a session is on, by host or world name.
pub mod known_servers;
/// The fourteen `Render.*` preference names and their choice decodes.
pub mod render_prefs;

/// `SoundTrigger` alone. The rest of `pyreal_desktop::audio` holds the `cpal` stream, so it stays
/// in `pyreal-client`.
pub mod audio;

// The simulation, kept apart from the render scene: the per-object physics/animation step and the
// movement interpretation. The three modules are in name order.

/// The animation-hook drain and its counters.
pub mod anim_hooks;

/// Lines of sight: whether a straight line between two places is clear of the world.
pub mod flight;
/// The wire's movement buffer as the motion runtime calls it.
pub mod movement;
/// `--nav-proof`: the player walked along a planned route, a developer run.
pub mod nav_proof;
/// The travel's planning, off the frame: on a thread of its own, or a slice of each frame.
pub mod planning;
pub mod sight;
/// Journeys for the player's character: planned over walking, portals and recalls, and carried
/// out as a player would.
pub mod travel;

/// The per-object physics / animation step, and the simulation half of a scene object.
pub mod object_step;

/// The game model: the HUD model and its `GameView` provider, the interaction layer (selection, combat, use, the
/// `UiRequest` router), the shop/trade/allegiance projections, and the cursor decision's item-use
/// predicates.
pub mod allegiance_log;
pub mod allegiance_view;
pub mod background;
pub mod character_backup;
pub mod cursor;
/// The questions the game asks the player, whatever UI shows them.
pub mod dialogs;
/// The frame's one extension point, which a product installs and the runtime runs once per frame.
pub mod frame_hook;
mod ghost_log;
pub mod hud;
pub mod interaction;
mod kept_appraisals;
pub mod scroll_learning;
pub mod trade_view;
pub mod vendor_view;

/// The landscape residency window and normal-render viewpoint, exposed through the `WorldStreamer` the
/// scene owns and drives.
pub mod world_stream;

/// `@clouds` carried out on the world's clouds.
pub mod clouds;
/// The Dereth calendar clock.
pub mod game_clock;
/// `@moon` carried out on the moons' phases.
pub mod moon;
pub mod police_box;
/// What a world's server publishes beside its status: its places and its portal table.
pub mod published;
/// `@tod` carried out on the world's sky clock.
pub mod time_of_day;
/// `@weather` carried out on the world's weather.
pub mod weather;
pub mod weenie_list;
/// The simulation and residency half of the scene.
pub mod world_state;

/// A presentation with no device that still builds and drives the world.
pub mod sim_present;
/// Building the world with no device: the starting state, each landblock's simulation content and
/// its physics registration.
pub mod world_build;
/// The server's objects entering, changing and leaving the world, with no device.
pub mod world_objects;
/// One frame of the world's simulation with no device.
pub mod world_step;

/// The player system's process-owned landscape presets.
/// `EnvironmentOverrideState` is the shared handle used by both simulation and rendering.
pub mod environment;

/// The presentation seam: the device the frame draws through, the headless presentation, and the
/// drawn world as the frame reads and writes it.
pub mod present;

/// What the drawn world is built from.
pub mod scene;

/// The window procedure's state and the lifecycle messages that drive it.
pub mod pump;

/// The front end that plugs into the frame: the UI, the cursor, the clipboard, and whatever draws
/// over the world.
pub mod shell;

/// What a front end is handed at each step it takes part in.
pub mod ui_context;

/// The answers a headless client with no server gives itself, in the server's place.
pub mod server_stub;

/// The action seam: the actions the frame's handlers take, and the queue that carries them from
/// one stage of the frame to the next.
pub mod actions;

/// The application state machine and the frame loop.
pub mod app;
