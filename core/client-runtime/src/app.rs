//! The application state machine and the frame loop.
//!
//! The application follows the startup routine's twelve steps and fatal-failure rules, the main
//! loop's exit behavior, and the window class, style, and size used by the device.
//!
//! The main loop is 58 bytes: connect once, then run the per-frame step until it returns false.
//! `App::run` is that loop and `App::frame` is that per-frame step.
//!
//! **What plugs in.** `App` owns everything the frame needs that is not drawing, a device, a UI
//! or an OS window: the session, the object tables, the HUD model, the interaction layer, the
//! body and the camera, the sound mixer and the frame's own event log. Three things are handed
//! to it:
//!
//! * a `Platform` -- the window, the clock, the frame pacer and the error box;
//! * a presentation, [`crate::present::Presentation`] -- the device, or
//!   [`crate::present::NullPresentation`], which draws nothing and counts what it was asked;
//! * a front end, `Shell` -- the modern UI, the cursor, the clipboard and whatever else draws
//!   over the world. `NullShell` is the front end with no UI at all, which is what a headless
//!   run or a client started without its UI has.
//!
//! The frame's order is decided here and nowhere else: every step the front end takes part in is
//! a `Shell` call made at the point in the frame where the retail client makes it, so a front
//! end supplies behaviour and never sequence.

#[cfg(any(test, feature = "test-support"))]
mod probe;
pub mod published_records;
#[cfg(any(test, feature = "test-support"))]
pub use probe::{AppProbe, AppProbeMut};

mod access;
mod display;
mod explore;
mod frame;
mod hitch;
mod hook;
pub use hook::PlaceMark;
mod hud;
mod input;
mod interaction;
mod lifecycle;
mod low_power;
mod motion;
mod movement;
mod report;
mod scripted;
mod session;
mod shutdown;
mod startup;
mod teleport;
mod ui;
mod world;

use motion::command_interpreter_control_transfer_with_finish;
pub use motion::{
    body_motion_in, complete_player_blip_at, complete_player_teleport_at, player_timestamps,
    raw_motion_state_to_wire_in,
};
#[cfg(any(test, feature = "test-support"))]
mod testing;
pub use session::{
    character_set_from_login, chargen_result_to_wire, ddd_interrogation_response, PRODUCT_HIGHRES,
};
#[cfg(any(test, feature = "test-support"))]
pub use testing::{
    apply_player_teleport, body_jump, body_motion, command_interpreter_control_transfer,
    complete_player_blip, complete_player_teleport, jump_edge_sample, raw_motion_state_to_wire,
};

use pyreal_client_contract::window_proc::style;

use pyreal_primitives::{AssetSource, DataId};

pub use crate::shell::{NullShell, Shell, UiNotices};
use crate::ui_context::UiContext;
use crate::{
    camera::CameraInput,
    config::Config,
    frame::{FrameRecorder, FrameStep},
    frame_events::{
        ActionRoute, ControlLossSite, FrameEvent, FrameEventKind, FrameEvents, NoBodyReason,
        StreamStage,
    },
    net::NetLink,
    platform::window::{HostEvent, NullWindow, WindowHost},
    present::Presentation,
    pump::Pump,
};
pub use lifecycle::SessionStart;

// -------------------------------------------------------------------------------------------
// The shell seam: the host's URL launch
// -------------------------------------------------------------------------------------------

thread_local! {
    /// `Some` once a test has called `record_shell_calls`: the two host calls are then recorded
    /// instead of performed, so a station can assert that the request reached the shell without a
    /// browser window or a modal dialog appearing on the desktop. The `i32` is what the recorder
    /// answers `ShellExecuteA` with, and the list every URL it was handed, in order.
    static SHELL_LOG: std::cell::RefCell<Option<(i32, Vec<String>)>> =
        const { std::cell::RefCell::new(None) };
}

/// Record shell calls on this thread instead of making them, answering the URL launch with `33`,
/// the smallest value that the signed `result > 32` test accepts as success.
///
/// **A test that drives the support buttons must call this first**, or it opens a browser.
#[cfg(any(test, feature = "test-support"))]
pub fn record_shell_calls() {
    record_shell_calls_answering(33);
}

/// `record_shell_calls` with a chosen launch result, so a test can drive the failure leg
/// (`result <= 32`) and inspect the requested error dialog.
#[cfg(any(test, feature = "test-support"))]
pub fn record_shell_calls_answering(result: i32) {
    SHELL_LOG.with(|l| *l.borrow_mut() = Some((result, Vec::new())));
}

/// Every URL handed to the host's launch on this thread since recording was armed, in order.
#[cfg(any(test, feature = "test-support"))]
#[must_use]
pub fn recorded_launches() -> Vec<String> {
    SHELL_LOG.with(|l| {
        l.borrow()
            .as_ref()
            .map(|(_, urls)| urls.clone())
            .unwrap_or_default()
    })
}

/// The armed `ShellExecuteA` answer for `url`, which is recorded, or `None` when recording is
/// not armed and the real host call must be made.
fn armed_shell_answer(url: &str) -> Option<i32> {
    SHELL_LOG.with(|l| {
        l.borrow_mut().as_mut().map(|(result, urls)| {
            urls.push(url.to_owned());
            *result
        })
    })
}

/// One `--set-at` setting, `Section.Name=value`, as the preference it names and the value the
/// preferences file's spelling stands for. The landscape options read every spelling they read
/// from the file; any other registered option is read through the option store's own load, as the
/// file would be. `None` for a name no option has, or a value it cannot take.
fn scripted_preference(setting: &str) -> Option<(&'static str, pyreal_client_contract::PrefValue)> {
    use pyreal_client_contract::options::{performance, preferences, store};
    let (key, value) = setting.split_once('=')?;
    let key = key.trim();
    // The high-fidelity presentation's options take a number, which may ask an effect
    // for a quality level past the boxes' on.
    if let Some(name) = pyreal_client_contract::options::names::fidelity::NAMES
        .iter()
        .find(|n| n.eq_ignore_ascii_case(key))
    {
        let v = value.trim().parse::<i32>().ok()?;
        // A box takes its number as on or off; the store refuses an integer for it.
        let value = if store::is_registered_as(name, store::DataType::Bool) {
            pyreal_client_contract::PrefValue::Bool(v != 0)
        } else {
            pyreal_client_contract::PrefValue::Int(v)
        };
        return Some((name, value));
    }
    let name: &'static str = preferences::UI_PREFERENCES
        .iter()
        .map(|p| p.name)
        .chain([
            performance::PERFORMANCE_PANEL,
            performance::DETAILED,
            crate::render_prefs::WIDE_SCREEN_VIEW,
            pyreal_client_contract::options::names::EFFECTS_METHOD,
        ])
        .find(|n| n.eq_ignore_ascii_case(key))?;
    let (section, bare) = name.rsplit_once('.')?;
    let ini = pyreal_client_contract::persist::preferences::UserPreferences::parse(&format!(
        "[{section}]\n{bare}={}\n",
        value.trim()
    ))
    .ok()?;
    let (applied, _) = store::load(&ini);
    (applied == 1)
        .then(|| store::inq_value(name))
        .flatten()
        .map(|v| (name, v))
}

/// `cfg` with the drawing, camera and mouse-look options the option store holds: every option a
/// world or a body is built from, where the store has a value for it.
#[must_use]
pub fn with_stored_options(mut cfg: crate::scene::SceneConfig) -> crate::scene::SceneConfig {
    use crate::actions::camera::MouseLookPreferences as Look;
    use crate::camera::CameraPreferences as Camera;
    use pyreal_client_contract::options::{preferences, store};
    use pyreal_client_contract::PrefValue;
    for name in preferences::UI_PREFERENCES
        .iter()
        .map(|p| p.name)
        .chain([crate::render_prefs::WIDE_SCREEN_VIEW])
    {
        let Some(v) = store::inq_value(name) else {
            continue;
        };
        cfg.render.set_named(name, &v);
        match (name, v) {
            (Camera::ALIGN_TO_SLOPE, PrefValue::Bool(b)) => cfg.camera.align_to_slope = b,
            (Camera::STIFFNESS, PrefValue::Float(f)) => cfg.camera.stiffness = f,
            (Camera::ADJUSTMENT_SPEED, PrefValue::Float(f)) => cfg.camera.adjustment_speed = f,
            (Look::SENSITIVITY, PrefValue::Float(f)) => cfg.mouse_look.sensitivity = f,
            (Look::SMOOTHING, PrefValue::Float(f)) => cfg.mouse_look.smoothing = f,
            (Look::INVERT_Y, PrefValue::Bool(b)) => cfg.mouse_look.invert_y = b,
            (Look::USE_MOUSE_TURNING, PrefValue::Bool(b)) => cfg.mouse_look.use_mouse_turning = b,
            _ => {}
        }
    }
    cfg
}

/// Whether a preference set while playing is also the next world's, recorded in the scene that
/// will be loaded: the landscape options, and the high-fidelity presentation's, which the
/// option store does not hold and [`with_stored_options`] therefore cannot read back.
pub(crate) fn kept_for_the_next_world(name: &str) -> bool {
    pyreal_client_contract::options::landscape::Landscape::of(name).is_some()
        || pyreal_client_contract::options::names::fidelity::NAMES.contains(&name)
}

/// `ShellExecuteA(NULL, "open", url, NULL, NULL, SW_SHOWNORMAL)`'s answer, through the seam.
fn shell_execute_open(url: &str) -> i32 {
    if let Some(answer) = armed_shell_answer(url) {
        return answer;
    }
    crate::platform::shell::launch_uri(url)
}

/// Hand a chat link the player agreed to open to the host's launch, through the same seam the
/// browser seam uses, and answer its result: greater than 32 when the browser was started.
pub(crate) fn launch_link(url: &str) -> i32 {
    shell_execute_open(url)
}

/// Open `url` in the system's browser, through the shell seam: whether the
/// browser was started.
#[must_use]
pub fn open_in_browser(url: &str) -> bool {
    shell_execute_open(url) > 32
}

/// The application phases, deliberately smaller than the client's UI flow to begin with.
///
/// The UI flow has eight modes, which live in the front end; this is the outer shell they live
/// inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppState {
    /// Startup is still running.
    Startup,
    /// Initialised, no frame drawn yet.
    Idle,
    /// Inside the main frame loop.
    Running,
    /// Shutdown has been requested; the next frame exits.
    ShuttingDown,
}

/// Anything that stops the client before `Run`.
#[derive(Debug, thiserror::Error)]
pub enum StartupError {
    /// Opening or validating the required data files failed; displayed with corestrings 201.
    #[error(transparent)]
    DataFiles(#[from] crate::assets::DataFilesError),
    /// Creating the presentation or window failed; displayed with corestrings 127.
    #[error("{}", crate::corestrings::display_string(crate::corestrings::ID_FATAL_WINDOWS_API, &[]))]
    Device {
        /// What actually failed, for a log line rather than for the dialog.
        cause: String,
    },
    /// Network initialization failed.
    ///
    /// Network startup failure is fatal: startup returns the error and the process displays it
    /// before exiting.
    #[error(transparent)]
    Net(#[from] crate::net::ClientNetworkError),
    /// `--connect` with no `-a` or no `-h`.
    #[error("{0}")]
    CommandLine(String),
}

impl StartupError {
    /// What actually failed, which the dialog sentence deliberately does not name: the
    /// [`StartupError::Device`] or [`StartupError::DataFiles`] cause.
    ///
    /// Corestrings 127 says only "a fatal Windows API issue" and 201 only that the data files
    /// would not open; the string carried beside each is what actually failed.
    #[must_use]
    pub fn cause(&self) -> Option<&str> {
        match self {
            Self::Device { cause } => Some(cause.as_str()),
            Self::DataFiles(e) => Some(e.cause.as_str()),
            _ => None,
        }
    }
}

/// `Timer`, the clock and its frame pacer, and the headless step, reachable from here because
/// that is where the suite and the rest of the crate look for them: `Clock` is the retail `Timer`
/// and is what [`App::clock`] hands back.
pub use crate::platform::clock::{
    Clock as ClockSource, FixedStepClock, Pacer, SystemClock, Timer as Clock,
    EXTERNAL_TIME_EPSILON, HEADLESS_STEP,
};
pub use crate::platform::window::STANDARD_DISPLAY_MODES;

/// What the screens read out of globals, rebuilt each frame from the session: the pre-game
/// view the character screens and the data-patch screen are handed.
pub use pyreal_client_contract::pregame::PregameView as HostState;

// ---------------------------------------------------------------------------------------------
// The diagnostic log throttles.
// ---------------------------------------------------------------------------------------------
//
// Four of `App`'s log lines print once per *change* rather than once per frame, which is right:
// these are the instruments this project debugs a running client with, and a line per frame
// destroys a log as thoroughly as silence does. Each of the four was gated on a **projection** of
// the line it prints — one term out of seven, or a bool over a value — so the numbers beside it
// could move and the line never go out.
//
// **A diagnostic that can go quiet is worse than none, because its silence reads as absence of
// the condition.** `ObjectPhysics::report_key` follows the same rule. A key can also be a
// superset of its line until the thing it summarises begins changing underneath it, which is
// what `last_viewer_block` guards against.
//
// The repair is the same each time and it is structural rather than an audit: a small `Copy`
// struct that holds **exactly the values the line prints**, the line formatted out of that struct
// and nothing else, and the struct itself as the key. The line and the key cannot then drift
// apart, because there is only one of them — which is the property an enumerated key does not
// have. Where a printed value climbs at message rate, it enters the key by
// [`magnitude`] and the *raw* value is still what gets printed.

/// `64 - leading_zeros`: 0 -> 0, 1 -> 1, 2..3 -> 2, 4..7 -> 3, … (the same idiom as
/// `ObjectPhysics::report_key`).
///
/// A counter that climbs on a retry or at message rate cannot be in a log key raw — the line would
/// print every frame. Announced at its first occurrence and again at 2, 4, 8, 16 …, it is bounded
/// at 64 lines apiece for the life of a session, never silent and never a flood.
const fn magnitude(n: u64) -> u64 {
    (u64::BITS - n.leading_zeros()) as u64
}

/// The net-error line's gate.
///
/// # What this key is a superset OF
///
/// The line prints one thing: `NetErrorCode::id_string()`. The key is the code itself, so it is
/// exactly a superset — a second **distinct** error prints, a repeat of the same one does not, and
/// a code cannot move underneath a held key.
///
/// A `bool` latch would be the smallest projection there is: the first error printed and every
/// distinct error after it silent, so a session that timed out
/// (`ID_ConnectionError_ClientTimedOutServer`) and then failed to log back in
/// (`ID_ConnectionError_PlayerAlreadyLoggedOn`) would report only the timeout — and the second one
/// is the interesting one, because it is what the *reconnection* did.
/// The network error code is a *value*, so the gate has to be one too.
///
/// It is a free function rather than an inline compare so that the decision has a station: the one
/// production call site holds a live [`crate::net::NetLink`], which a test cannot build, and a gate
/// no test can drive can become inert unnoticed. This is the whole decision, and the test drives it.
fn should_report_net_error(
    last: Option<pyreal_transport::conn::NetErrorCode>,
    code: pyreal_transport::conn::NetErrorCode,
) -> bool {
    last != Some(code)
}

/// Everything the landblock-crossing line prints, and the key it is gated on.
///
/// # What this key is a superset OF
///
/// The line reads the viewer's block and **six** of the drawn world's scene statistics' counters:
/// `blocks_meshed`, `terrain_surfaces`, `scenery_objects`, `buildings`, `static_objects` and
/// `object_triangles`. All seven values are in here and the line is formatted from this struct
/// alone, so it is a superset **by construction** and cannot become a projection by an edit to the
/// line: a value that is not in this struct cannot be printed.
///
/// Keying on the **block alone** would be cell-manager-shaped reasoning that does not hold here:
/// only in a build where the landblocks around you are already there can the six counters change
/// only when the block changes. `WorldScene::stream` meshes them asynchronously, so a player who
/// logs in and stands still watches `blocks_meshed`, `terrain_surfaces` and `object_triangles`
/// climb for several seconds with the block held still — and a block-only key would never print
/// the line that says so.
///
/// # What is deliberately excluded, and why it is not the same defect again
///
/// `SceneStats` carries **82** fields and this key holds seven of them. That is not an
/// oversight and a whole-struct key here would be wrong, not merely wider: `held_without_holding_
/// location` is *"counted once per frame per object"*, `remote_sticks_pulled` counts frames, and
/// `character_batches` is a per-frame draw cost. Keyed on those, this line would print on every
/// frame of any session in which one of them is non-zero. They are also not in the line, so their
/// movement is not a silence — they have their own readers on `SceneStats`. The rule this key
/// follows is *superset of what the line prints*, and the line is printed from this struct.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ViewerBlockReport {
    /// `WorldScene::viewer_block()`.
    block: (i32, i32),
    blocks_meshed: usize,
    terrain_surfaces: usize,
    scenery_objects: usize,
    buildings: usize,
    static_objects: usize,
    object_triangles: usize,
}

impl ViewerBlockReport {
    fn new(block: (i32, i32), s: &crate::present::SceneCensus) -> Self {
        Self {
            block,
            blocks_meshed: s.blocks_meshed,
            terrain_surfaces: s.terrain_surfaces,
            scenery_objects: s.scenery_objects,
            buildings: s.buildings,
            static_objects: s.static_objects,
            object_triangles: s.object_triangles,
        }
    }
}

/// Everything the viewer-cell line prints, and the key it is gated on.
///
/// # What this key is a superset OF
///
/// The line reads the cell id, `is_outdoors(cell)` and the **second** half of
/// `WorldScene::env_cell_counts()` — how many interior batches the viewer's own cell carries. All
/// three are here and the line is formatted from this struct alone.
///
/// The **cell alone** would not do, because `inside` is not a function of the cell in this build
/// for two independent reasons. It streams: `env_cell_counts` walks `blocks`, so an interior cell
/// whose block is still meshing answers 0 and answers its real count a second later, with the cell
/// held still. And it is asked of a *different* cell from the one in the key — `env_cell_counts`
/// uses `viewer_cell()`, the **camera's** cell, while the key's `cell` is `viewer_cell_id()`, the
/// **body's**, so a camera pushed through a doorway behind a standing body moves one and not the
/// other.
///
/// `resident` — `env_cell_counts()`'s first half — is deliberately **not** here, because the line
/// does not print it. `main.rs`'s own summary prints it, so its movement is not a silence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ViewerCellReport {
    cell: pyreal_primitives::CellId,
    /// `pyreal_physics::landdefs::is_outdoors(cell)` — the word the line prints.
    outdoors: bool,
    /// `env_cell_counts().1`.
    inside: usize,
}

impl ViewerCellReport {
    fn new(cell: pyreal_primitives::CellId, inside: usize) -> Self {
        Self {
            cell,
            outdoors: pyreal_physics::landdefs::is_outdoors(cell),
            inside,
        }
    }
}

/// Everything the object-census line prints, and the key it is gated on.
///
/// # What this key is a superset OF
///
/// The line reads the drawn-object count, **four** of the drawn world's scene statistics' counters and
/// **eight** of `ObjectStream`'s. All thirteen are here and the line is formatted from this struct
/// alone.
///
/// The eighth, `container_exits_offered`, belongs on this line: when a dropped item does not
/// appear in the world, the number that separates *"the drop never reached the
/// client"* from *"the drop reached the client and was not drawn"* is how many objects have left a
/// container. It is an **event** counter, not a rate one -- a drop is a deliberate act -- so it
/// enters the key raw, like `creates` and `parent_events` and unlike the two below.
///
/// `server_object_count()` **alone** would be a projection of eleven other numbers:
/// `creates` and `removes` moving together in one sync hold the count still, `merges` and
/// `recreates` do not change it at all, and `parent_events` changes what is *drawn on whom* rather
/// than how many there are. So the count could move underneath the line and the line stay silent —
/// and this is the line somebody debugging *"objects are arriving and nothing appears"* reads.
///
/// # The two counters that enter by magnitude, and why that is not a projection
///
/// `position_updates` and `movement_updates` climb at **message rate**: a `0xF748` for anything
/// that walks lands several times a second, so keyed raw this line would print on most frames of
/// any session with a mobile creature in it. They therefore enter the key through [`magnitude`],
/// so the condition is announced at 1, 2, 4, 8 … and is bounded at 64 lines apiece for a session.
/// **Every print carries the raw value**, so the number a reader sees is never the rounded one.
/// `ObjectPhysics::report_key` treats `moved` and `unplaced` the same way, and it is the reason a
/// whole-struct key is not the right answer here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct ObjectReport {
    drawn: usize,
    animated: usize,
    held: usize,
    setups: usize,
    triangles: usize,
    creates: u64,
    merges: u64,
    recreates: u64,
    removes: u64,
    position_updates: u64,
    movement_updates: u64,
    parent_events: u64,
    container_exits_offered: u64,
}

impl ObjectReport {
    fn new(drawn: usize, w: &crate::present::SceneCensus, s: &crate::objects::ObjectStats) -> Self {
        Self {
            drawn,
            animated: w.server_objects_animated,
            held: w.server_objects_held,
            setups: w.server_object_setups,
            triangles: w.server_object_triangles,
            creates: s.creates,
            merges: s.merges,
            recreates: s.recreates,
            removes: s.removes,
            position_updates: s.position_updates,
            movement_updates: s.movement_updates,
            parent_events: s.parent_events,
            container_exits_offered: s.container_exits_offered,
        }
    }

    /// The gate. Identical to `self` except for the two message-rate counters; see this type's note.
    fn key(self) -> Self {
        Self {
            position_updates: magnitude(self.position_updates),
            movement_updates: magnitude(self.movement_updates),
            ..self
        }
    }
}

/// The three platform seams an `App` is built on: the window, the time source and the frame
/// pacer.
///
/// [`Platform::headless`] is *the* headless configuration; the windowed one is opened by the
/// executable, which owns the window system. `App::with_platform` takes one, which is how a test builds a real
/// `App` with no window system and no graphics device at all.
pub struct Platform {
    /// The application window and the event-loop state owned by it.
    pub window: Box<dyn WindowHost>,
    /// What [`Clock::update_time`] samples once a frame.
    pub clock: Box<dyn ClockSource>,
    /// The frame pacer used after each completed frame.
    pub pacer: Box<dyn Pacer>,
    /// The modal error box a failed first connection is shown in: the OS message box on the
    /// windowed path, nothing at all under `--headless`.
    pub dialog: Box<dyn crate::platform::dialog::ErrorDialogHost>,
}

impl std::fmt::Debug for Platform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Platform")
            .field("has_window", &self.window.has_window())
            .field("fixed_step", &self.clock.fixed_step())
            .finish_non_exhaustive()
    }
}

impl Platform {
    /// No window, and a simulated clock.
    ///
    /// `--headless` is a regression harness, not a session: it steps the simulated clock so the
    /// capture is reproducible. See [`FixedStepClock`].
    ///
    /// The **pacer** is still the system one, because the frame pacer's active arm is `Sleep(0)` —
    /// a bare yield — and a headless run is always the foreground application, so there is
    /// nothing to simulate.
    #[must_use]
    pub fn headless(width: u32, height: u32) -> Self {
        Self {
            window: Box::new(NullWindow::new(width, height)),
            clock: Box::new(FixedStepClock::new(HEADLESS_STEP)),
            pacer: Box::new(SystemClock::new()),
            dialog: Box::new(crate::platform::dialog::NoDialog),
        }
    }

    /// No window, and the system's clock: a headless run connected to a server, which is a
    /// session. Its simulation, timers and timeouts must keep the server's time, which a
    /// simulated clock stepping a thirtieth of a second each frame does not when frames come
    /// faster than that.
    #[must_use]
    pub fn headless_live(width: u32, height: u32) -> Self {
        Self {
            window: Box::new(NullWindow::new(width, height)),
            clock: Box::new(SystemClock::new()),
            pacer: Box::new(SystemClock::new()),
            dialog: Box::new(crate::platform::dialog::NoDialog),
        }
    }
}

/// A patch record waiting for its frame's share ([`App::waiting_records`]): the record, and whether
/// it was joined from parts, which told the patch screen their bytes as they came.
#[derive(Debug)]
pub struct WaitingRecord {
    pub record: Box<pyreal_protocol::admin::DddData>,
    pub joined: bool,
}

/// The application: everything the frame needs that is not drawing, a device, a UI or an OS
/// window, and the frame loop over it.
///
/// `S` is the front end that plugs in (`Shell`); its presentation is `S::Present` and its HUD
/// `S::Hud`. The fields are public so that a front end's `Shell` calls can act on the state
/// they are handed, exactly as the frame's own steps do.
pub struct App<S: Shell> {
    pub cfg: Config,
    pub state: AppState,
    pub pump: Pump,
    /// The timer's state — the retail clock's arithmetic, which is all it is, because
    /// the time source is [`Self::clock`].
    pub timer: Clock,
    /// Where the time comes from: [`crate::platform::clock::SystemClock`] on the windowed path,
    /// [`crate::platform::clock::FixedStepClock`] under `--headless`.
    pub clock: Box<dyn ClockSource>,
    /// The sole frame limiter.
    pub pacer: Box<dyn Pacer>,
    /// Everything the frame did, in order, and the frame totals. Every counter accessor below is a
    /// one-line read over it and [`Self::last_frame_steps`] is [`FrameRecorder`]'s view of its step
    /// order.
    pub events: FrameEvents,
    /// The presentation. `App` owns a seam, not a device, which is what lets this
    /// struct -- and every test that builds one -- exist without one. See [`crate::present`].
    pub present: Box<S::Present>,
    /// The world's simulation and residency -- the body, every server object's
    /// simulation record, the landblock window, the camera, the clock -- which the application
    /// owns. The presentation builds it when it loads the world (and a presentation with no device
    /// leaves it `None`, as a headless run always has had no scene), draws from it, and is handed
    /// it by every world method.
    pub world: Option<crate::world_state::WorldState>,
    /// The dat store.
    ///
    /// The seam every asset consumer takes is [`AssetSource`], and [`App::assets`] hands it over as
    /// one. It is held **concretely** because the world path needs `read_typed`: a cell-dat id
    /// carries no type of its own: the top 16 bits are the landblock, the low 16 are the cell index,
    /// and the container decides the type. `DivineType` can and does collide with the portal ranges, so `AssetSource::read`
    /// cannot address a landblock unambiguously.
    pub store: std::sync::Arc<pyreal_dat::RetailDatStore>,
    /// The taboo table selected by type `0x11`, enum `2`, and id `0x14`.
    /// Retained by the app because session reset replaces the game world and its scroll.
    pub taboo_table: Option<std::sync::Arc<pyreal_assets::TabooTable>>,
    /// The window, its event loop and its display: a
    /// [`crate::platform::window::WindowHost`], so a headless `App` holds a
    /// [`crate::platform::window::NullWindow`] rather than a `None` every caller had to test.
    pub window: Box<dyn WindowHost>,
    /// The free camera controls. Written by [`App::apply_input_actions`] from the camera
    /// action set, plus the two residual flycam keys of [`App::note_flycam_input`].
    pub input: CameraInput,
    /// The character controls. **Written only by [`App::apply_input_actions`]**, which is
    /// downstream of `walk_input_maps` and therefore of the typing barrier.
    ///
    /// **It is a projection of [`Self::movement`]'s three command lists**, recomputed
    /// after every command rather than latched per key.
    pub char_input: crate::character::CharacterInput,
    /// The command interpreter's three command
    /// lists, the run lock and the two hold keys. The only writer of [`Self::char_input`]'s six
    /// direction slots.
    pub movement: crate::character::MovementCommands,
    /// Right button held: the cursor drives the look direction.
    pub mouse_look: bool,
    /// The alternate camera's key held: the cursor turns the orbit camera as with a button held.
    pub look_key: bool,
    /// The orbit camera an interface asked for in place of the game's own, with its movement
    /// scheme and pointer directions; `None` is the game's camera.
    pub orbit: Option<crate::orbit::OrbitSettings>,
    /// The movement keys and mouse buttons as the orbit camera's movement reads them.
    pub orbit_keys: crate::orbit::MovementKeys,
    /// What the orbit camera's mouse buttons asked of the game since the last dispatch.
    pub orbit_pending: Vec<pyreal_client_contract::actions::Action>,
    /// A look stick's push, each axis from -1 to 1, which turns the orbit camera every frame.
    pub orbit_look: (f32, f32),
    /// Whether a `--report` run has put its body where the report says.
    pub report_placed: bool,
    /// A press of an attack key or an attack height button is the whole attack, which repeats
    /// until it is interrupted, and the advanced combat interface is never used, as an interface
    /// asked
    /// ([`crate::ui_context::UiContext::set_press_attacks`]); the combat system takes it each
    /// frame (`crate::interaction::Interaction::note_press_attacks`).
    pub press_attacks: bool,
    /// Dual wield repeats stay in the main hand, as an interface asked
    /// ([`crate::ui_context::UiContext::set_dual_wield_main_hand`]).
    pub dual_wield_main_hand: bool,
    /// When the cursor last moved under mouse look, for the input poll's 0.2 s idle tick.
    last_mouse_move: f64,
    pub last_cursor: Option<(f64, f64)>,
    /// The places the game's map names, for the frame hook, as the interface gave them.
    pub(crate) hook_map_places:
        Option<std::sync::Arc<[pyreal_client_contract::panels::map::MapPlace]>>,
    /// Time at the previous frame, used to compute the camera timestep.
    pub last_time: f64,
    /// The three inputs target tracking reads,
    /// as they were the last time it ran: `(tracking_target, combat_mode, selected_id)`.
    ///
    /// Retail re-runs target tracking from exactly three places, and each is a change in one
    /// of these three: the `ViewCombatTarget` option (acting only when the new value differs
    /// from the current tracking flag), the selection-changed notice and the combat-mode
    /// change. This build has no
    /// notice bus that reaches a UI element — the same deferred delivery
    /// `pyreal_client_model::combat`'s `set_combat_mode` header records for the combat-mode notice — so
    /// the three edges are detected here instead of being delivered. An edge detector over exactly
    /// these three words reproduces exactly those three call sites and no fourth: it is deliberately
    /// **not** a per-frame re-run, because that would also re-track when a target stopped being
    /// attackable without the selection changing, which retail does not do until the next edge.
    pub last_target_tracking: Option<(
        bool,
        pyreal_client_model::combat::CombatMode,
        Option<pyreal_primitives::ObjectId>,
    )>,
    /// `PersistentAtDay` as [`Self::apply_player_option_effects`] last applied it.
    ///
    /// The same reason as [`Self::last_target_tracking`]: this build has no notice bus that
    /// reaches the landscape, so a change to the option and its initialization copy is detected as
    /// an edge instead of being delivered. `None` until the first scene exists.
    pub last_option_environment: Option<bool>,
    /// The landscape environment-override globals written by visual `Admin_Environs`. The scene owns
    /// a clone of this handle so landscape replacement preserves an in-flight transition.
    pub environment_override: crate::environment::EnvironmentOverrideState,
    /// The network link, present only with `--connect`.
    pub link: Option<NetLink>,
    /// The server's stand-in, which answers what a server always answers. Present on a headless
    /// client built with no connection, and taken away when a relay links it to a real server.
    /// A run that is about waiting for an answer turns it, or one of its answers, off. See
    /// [`crate::server_stub`].
    pub server_stub: Option<crate::server_stub::ServerStub>,
    /// `--enter-world`'s script: which step it is on.
    pub script: EnterWorldScript,
    /// `--nav-proof`'s driver, while it runs.
    pub nav_proof: Option<crate::nav_proof::NavProof>,
    /// The travel: journeys for the player's character, asked for by the frame hook or
    /// `--nav-proof`, and this world's portal knowledge.
    pub travel: crate::travel::Travel,
    /// What the travel told at its last step, for the frame hook, the interface and `--nav-proof`.
    pub travel_status: crate::travel::TravelStatus,
    /// How many journeys the interface has asked for: their ids are this with
    /// [`crate::travel::NATIVE_TRIP`] set, apart from the plugins'.
    native_trips: u64,
    /// The lava and acid floors Show Terrain Passability colours, worked out for a landblock and
    /// list once its cells are loaded.
    land_floors: Option<(
        u16,
        pyreal_navigation::dungeon::known_hazards::HazardWorld,
        Vec<pyreal_client_contract::overlay::LandFloor>,
    )>,
    /// The spell table, read for the travel once a world is entered: which spells are recalls.
    nav_spells: Option<std::sync::Arc<pyreal_assets::tables::SpellTable>>,
    /// The Training Academy's landblocks, read for the travel once a world is entered.
    nav_academies: Option<Vec<u16>>,
    /// Spells that fizzled since the travel's last step.
    travel_fizzles: usize,
    /// Whether a portal was refused as too soon after a teleport since the travel's last step.
    travel_too_recent: bool,
    /// Messages held while portal space comes up, then fed in a few at a time: the destination
    /// loads behind a portal already on screen. See [`Self::deliver_session_events`].
    held_events: std::collections::VecDeque<pyreal_client_net::client_session::SessionEvent>,
    /// When a teleport began holding messages: the frames drawn then, and the moment.
    teleport_hold: Option<(u64, std::time::Instant)>,
    /// When this frame's first message was taken, for the time messages may take in a teleport.
    messages_began: Option<std::time::Instant>,
    /// Messages a paced portal frame takes in place of the clock's milliseconds, and how many this
    /// frame has taken; `None` is the clock. See [`Self::pace_portal_by_messages`].
    portal_messages: Option<(u32, u32)>,
    /// Session messages taken since the start.
    session_events_taken: u64,
    /// The server's published portal table, when a host fetched it (`--nav-published`, else the
    /// `/portals` the world's status names), taken into the travel at the next frame.
    pub published_portals: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    /// The world's places for the map, once fetched from the `/places` its status names (a place
    /// store, [`crate::published`]), handed to the interface at the next frame.
    pub published_places: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    /// The world's weenie list, for the Admin window's Find and Spawn.
    pub weenie_lists: crate::weenie_list::WeenieLists,
    /// The art pack the world last started serves ([`crate::served_pack`]), for the host to draw.
    pub served_pack: std::sync::Arc<std::sync::Mutex<crate::served_pack::WorldPack>>,
    /// The host's way to fetch a world's art pack; with none, no pack is fetched.
    pub fetch_bytes: Option<crate::served_pack::FetchBytes>,
    /// The host's way to fetch a world's published records ([`crate::ac_overlay`]); with none,
    /// what is kept of them is drawn and nothing is fetched.
    pub fetch_body: Option<crate::ac_overlay::sync::FetchBody>,
    /// The published records of the world this session is on, when it publishes any.
    pub published: Option<published_records::PublishedRecords>,
    /// How many times a batch of published records has been laid over the files since start-up
    /// ([`Self::published_lays`]).
    published_lays: u64,
    /// The art pack asked about this session, by its hash.
    art_pack_asked: Option<String>,
    /// The player accepted the pack being fetched, and is told if it is refused.
    art_pack_accepted: bool,
    /// The art packs the player declined since Pyreal opened, by their hashes.
    art_packs_declined: std::collections::BTreeSet<String>,
    /// How many times the movement stage has moved the character for the player (a key, a stick
    /// or a mouse button, under any interface), and how many of those the frame hook and the
    /// travel had heard of when each last ran.
    player_moves: u64,
    hook_player_moves: u64,
    travel_player_moves: u64,
    /// The movement controls the player holds down that moved the character, and whether the
    /// run lock on is the player's.
    player_held: Vec<pyreal_client_contract::actions::ActionId>,
    player_run_lock: bool,
    /// The first time the player moved the character since the frame hook last ran, or else the
    /// camera.
    player_took: Option<crate::frame_hook::PlayerControl>,
    /// The player turned or tilted the view since the orbit camera last faced the character.
    player_looked: bool,
    /// The heading the orbit camera left the character on last, at their eyes: one they have since
    /// left was not the view's doing.
    eyes_faced: Option<f32>,
    /// Where the pointer was when mouse look began: it turns the camera for the player once it
    /// has gone a drag's distance from there.
    look_from: Option<(f64, f64)>,
    /// When the server was last told of a heading the client's own steering set.
    steered_heading_sent: f64,
    /// When the client's own steering (a journey's or a plugin's) last set a heading: the orbit
    /// camera follows that turn as it follows the game's.
    steered_heading_at: f64,
    /// The last reported, so a transition is logged once.
    pub last_link_status: Option<crate::net::LinkStatus>,
    /// The bad-packets-received counter, reported when it moves.
    pub last_rejected: u32,
    /// Which has already been logged.
    ///
    /// With a UI up the script does not end on a net error (the disconnected screen does), so the
    /// latch is its own field rather than `script == Done`.
    ///
    /// **The line prints a *code*, so the latch holds one.** A `bool` latch over a printed value is
    /// the smallest possible projection: the first error would print and every subsequent
    /// **distinct** error would be silent, so a session that timed out and then failed
    /// authentication would report only the timeout. Keyed on the code, a second distinct error
    /// prints and a repeat of the same one does not.
    pub last_net_error: Option<pyreal_transport::conn::NetErrorCode>,
    /// Where a failed first connection's error box is shown. See [`Platform::dialog`].
    pub dialog: Box<dyn crate::platform::dialog::ErrorDialogHost>,
    /// The first connection's failure, once the login has ended before the link was up: the box
    /// that was shown, after which the loop ends and the process exits.
    pub connect_failure: Option<crate::connect_failure::ConnectFailure>,
    /// The object tables and the render facts that go with them.
    pub objects: crate::objects::ObjectStream,
    /// Whether the client is blocking for the cells round the player: from a portal trip's
    /// landing until they are in. Object maintenance and the physics step wait meanwhile.
    pub(crate) blocking_for_cells: bool,
    /// A scene waiting for the player's position.
    ///
    /// With `--connect` the landscape is not built at startup, because the block to build it
    /// around is the one the *server* puts the player in and nothing knows that until `0xF745` for
    /// the player arrives. The retail client is the same shape: the landscape has no landblocks until
    /// the object stream supplies it with the player's position.
    pub pending_scene: Option<crate::scene::SceneConfig>,
    /// The switches [`App::pending_scene`] was *armed* from, kept so it can be armed again.
    ///
    /// `pending_scene` is consumed by [`App::load_pending_scene`], and `App::defer_static_scene`
    /// has exactly one caller, in `main`, before the loop. Without this field nothing would refill
    /// it, so the landscape, the resident blocks, the interior cells, the viewer cell and the body
    /// would be built **once per process**, and a second login would inherit the first one's —
    /// including the `Character::teleport` to the server's position, which lives inside
    /// `load_pending_scene`. A second login would then have incorrect positions and misplaced item
    /// drops: the rendered body would stay at session 1's frame, the movement command reporter
    /// would report that frame, and the shard would place the drop against it.
    ///
    /// `None` is a build with no landscape at all (`--no-world`, the char-gen and intro slices);
    /// there is nothing to rebuild and the teardown is a no-op.
    pub scene_config: Option<crate::scene::SceneConfig>,
    /// What the landblock line last printed, so a crossing is logged once rather than
    /// every frame. Not the block alone; see [`ViewerBlockReport`].
    last_viewer_block: Option<ViewerBlockReport>,
    /// What the viewer-cell line last printed. Not the cell alone; see [`ViewerCellReport`].
    last_viewer_cell: Option<ViewerCellReport>,
    /// What the object-census line last printed, keyed. Not the drawn count alone, which eleven
    /// other printed numbers can move underneath; see [`ObjectReport`].
    last_object_report: Option<ObjectReport>,
    /// The landblock, object and unowned-request lines each go out at most once per
    /// [`crate::report_gate::REPORT_INTERVAL`], with the latest state.
    pub viewer_block_gate: crate::report_gate::ReportGate,
    pub object_report_gate: crate::report_gate::ReportGate,
    pub unowned_gate: crate::report_gate::ReportGate,
    /// Unowned requests not printed because the gate was shut, reported with the next one.
    pub unowned_suppressed: u64,
    /// Preferences `--set-at` set this frame, handed to their owners with the options page's.
    scripted_preferences: Vec<(&'static str, pyreal_client_contract::PrefValue)>,
    /// Actions `--action-at` presses this frame, for the front end to press as its keys would.
    pub(crate) scripted_actions: Vec<pyreal_client_contract::actions::ActionId>,
    /// Captures `--perf-capture-at` begins this frame: its frame, how many frames each records and
    /// how they are drawn for it.
    scripted_perf_captures: Vec<(u64, u32, crate::perf_capture::Timing)>,
    /// How many frames [`Self::frame`] has begun, which is what `--set-at` and `--capture-at`
    /// count.
    frames_begun: u64,
    /// The last frames' times, for the performance panel.
    pub perf: crate::perf::FramePerf,
    /// How long each step of the last whole frame took.
    perf_steps: [f32; crate::frame::STEPS],
    /// How long each part of it took ([`crate::perf_parts`]).
    perf_parts: [f32; crate::perf_parts::PARTS],
    /// Whether the performance panel's font is on the device.
    perf_font: bool,
    /// The video memory the panel shows, and when it was asked for (monotonic seconds).
    video_memory: Option<(f64, Option<crate::perf::VideoMemory>)>,
    /// The world list, character select or character creation is up: frames are spaced to about
    /// sixty a second.
    screens_before_world: bool,
    /// The host's last size for the window had no extent: it is minimized, where a display shows
    /// nothing and some renderers can't tell.
    window_has_no_extent: bool,
    /// Low-Power Mode: whether it shows, its rate and its counts ([`crate::low_power`]).
    pub low_power: crate::low_power::LowPower,
    /// The watch that wakes a Low-Power frame when a datagram arrives, while it shows, or a
    /// background frame slowed while automation runs.
    packet_watch: Option<pyreal_client_net::watch::PacketWatch>,
    /// A background frame is slowed while automation runs, and the watch was asked for.
    slowed_watch: bool,
    /// The Client Monitor's samples ([`crate::monitor`]).
    pub monitor: crate::monitor::Monitor,
    /// The hold on sleep while automation runs.
    pub kept_awake: crate::platform::keep_awake::KeptAwake,
    /// The performance capture `@perfcapture` started, while it records.
    pub perf_capture: Option<crate::perf_capture::PerfCapture>,
    /// The frame cost being measured for the report copied last, that report and the chat window it
    /// was asked for in; `None` for Explore's.
    frame_cost: Option<(crate::frame_cost::FrameCost, String, Option<u32>)>,
    /// The last thirty seconds of frames, and the hitch reports waiting ([`crate::hitch`]).
    pub hitches: crate::hitch::HitchLog,
    /// When the hitch log's clock started, and whether there was a world last frame.
    hitch_epoch: std::time::Instant,
    hitch_world: bool,
    /// The commit the program was built from, as its host names it, for `@report`.
    pub build_commit: &'static str,
    /// The build hash as its host names it, for the performance panel; empty without one.
    pub build_hash: &'static str,
    /// Time when `0x0013` made the session playable, used by `--linger`.
    pub playable_at: Option<f64>,
    /// Movement-command position reporting: `0xF753` on the client's own 1.0 s schedule and
    /// `0xF61C` on a movement-state change. Without it **nothing tells the server where the player
    /// is**, and ACE's copy of `Player.Location` stays at the login position for the whole
    /// session. See [`pyreal_client_net::client_session::position`] and
    /// [`App::position_use_time`].
    pub position: pyreal_client_net::client_session::PositionReporter,
    /// Last successful release's actual request, before transport; never used to drive motion.
    pub last_jump_request: Option<pyreal_protocol::movement::MovementJump>,
    /// The world-object pick, the world-view wrapper's search-reason machine and the
    /// one place a `pyreal_client_model::Request` becomes bytes. See [`crate::interaction`].
    pub interaction: crate::interaction::Interaction,
    /// The questions the game has asked the player and not had answered. See [`crate::dialogs`].
    pub dialogs: crate::dialogs::DialogService,
    /// This frame's actions, from the front end's device input or injected by a script, on
    /// their way through the frame's handler stages. See [`crate::actions`].
    pub actions: crate::actions::ActionQueue,
    /// The sound manager's globals and the output device.
    pub audio: Option<crate::audio::Audio>,
    /// What the screens read out of globals, rebuilt each frame from the session.
    pub host_state: HostState,
    /// Whether the character's backups are kept, and when it came into the world.
    pub backup: crate::character_backup::Backup,
    /// The saves of the kept assessments being written.
    pub kept_saves: crate::background::Queue<pyreal_client_model::appraisal_store::Save>,
    /// DDD events seen since the last `build_host_state`, waiting for the screen.
    pub pending_ddd: Vec<pyreal_client_contract::pregame::DddEvent>,
    /// The patch stream being read, when the server offered one (CD-044).
    pub bulk: Option<crate::bulk_patch::BulkDownload>,
    /// How long a frame may spend applying the patch stream's records
    /// ([`crate::bulk_patch::FRAME_SHARE`]).
    pub patch_share: std::time::Duration,
    /// The clock [`Self::patch_share`] is measured by.
    pub patch_clock: crate::bulk_patch::WorkClock,
    /// The patch's `0xF7E2` records received and not yet applied, oldest first, a record joined
    /// from parts among them in its turn: each frame applies them for its share of the frame, as
    /// the stream's ([`Self::patch_share`]).
    pub waiting_records: std::collections::VecDeque<WaitingRecord>,
    /// A log-on asked for while the patch was still running, and whether it is a new character's:
    /// sent once the patch has ended, as retail's patch screen holds the player until then.
    pub held_log_on: Option<(pyreal_primitives::ObjectId, bool)>,
    /// The shared asset cache's DDD patch state, and the writers it patches through.
    ///
    /// Aimed at [`crate::config::Config::dat_dir`], which in a normal run is the retail
    /// client directory — and `DatWriter::open` refuses to write there. So the
    /// production posture is *"a server cannot patch the installed dats"*, and every refusal is in
    /// [`crate::ddd::DddPatcher::notices`] rather than swallowed. See [`crate::ddd`].
    pub ddd: crate::ddd::DddPatcher,
    /// Set by the `0xF7EA` arm; drained by [`Self::invalidate_after_ddd`] once the `link` borrow
    /// the event loop holds has ended.
    pub ddd_invalidation: Option<crate::ddd::DddSummary>,
    /// How many times the data files have been reopened since start-up ([`Self::adopt_store`]):
    /// a front end that keeps anything read from them compares it with the count it last saw and
    /// reads again when it has moved.
    store_generation: u64,
    /// How many sessions have begun since start-up ([`Self::sessions_begun`]).
    sessions_begun: u64,
    /// The data files as the platform opened them, when it opened them itself
    /// ([`Self::bring_up_with_store`]): the base a reopen lays the world's overlay over again, in
    /// place of opening [`crate::config::Config::dat_dir`].
    base_store: Option<std::sync::Arc<pyreal_dat::RetailDatStore>>,
    /// The presentation the window is *currently* wearing, against which
    /// full-screen preference (`self.pump.state.full_screen`) is compared once a frame. A
    /// difference triggers presentation replacement.
    pub applied_full_screen: bool,
    /// The resolution shadow used by presentation-change polling.
    ///
    /// The client polls resolution, full-screen mode, refresh rate, vertical sync, and
    /// antialiasing, raising one change flag if any differs from its applied shadow.
    /// Triple buffering is the one display-preference field that this poll does not watch. This
    /// build represents presentation size as the client rectangle, so this field stores the
    /// resolution currently applied to the swap chain.
    pub applied_resolution: (u32, u32),
    /// The `Display.SyncToRefresh` value the presentation currently wears.
    ///
    /// Presentation polling compares this with the saved vertical-sync preference alongside the
    /// resolution and full-screen shadows. Logical full-screen mode still gates the effective
    /// swap-chain interval.
    pub applied_sync_to_refresh: bool,
    /// Whether presentation loading substitutes [`Self::forced_resolution`].
    ///
    /// The flag is read after decoding the saved resolution. When set, it replaces the decoded
    /// width and height, so every presentation consumer observes the forced dimensions.
    ///
    /// It starts **true**, because client initialization first installs
    /// the forced `800x600` display resolution, before presentation setup has
    /// loaded a single preference. See [`App::force_display_resolution`].
    pub use_forced_resolution: bool,
    /// The forced width and height.
    pub forced_resolution: (u32, u32),
    /// The presentation to return to when the force is lifted.
    ///
    /// In retail this is simply the display preferences' resolution, and the restore arm reads it
    /// back through the display-preference load. Here it is latched instead, and the divergence is
    /// declared: `Config::width`/`height` is also this build's **headless render extent**, set
    /// directly by forty test files and by `--capture` runs, so restoring the *registered default*
    /// (`0x04000300` = 1024x768) would drag every such run to a size nobody asked for.
    /// [`App::bring_up`] latches the size the client was configured to run at and
    /// [`App::set_display_resolution`] moves it when the drop-down writes a legal one, which is
    /// the same "only when it was authored" rule the start-up read follows.
    pub unforced_resolution: (u32, u32),
    /// `GetSystemMetrics(SM_CXDLGFRAME, SM_CYCAPTION, SM_CYDLGFRAME)`, measured off the decorated
    /// window at start-up; see [`App::bring_up`]. `(0, 0, 0)` headless or when the window came up
    /// borderless, in which case the windowed placement is recomputed from the frame the host gives
    /// it back.
    pub frame_metrics: (i32, i32, i32),
    /// The **outer** rectangle the window last occupied, in the process's own coordinate space —
    /// Read from the host window whenever presentation changes.
    ///
    /// This is the input to the declared divergence in
    /// [`pyreal_client_contract::window_proc::change_presentation_placement`]: a size change keeps this
    /// rectangle's top-left instead of re-centring. With a window it is read back off the window
    /// on every presentation change and is therefore the truth; headless it is *maintained* —
    /// seeded by [`App::bring_up`]'s own creation placement over
    /// `headless_screen_metrics` and moved by each [`App::change_presentation`] — so the rule is
    /// observable without a monitor. `None` is `GetWindowRect` failing, which falls
    /// back to the screen centre.
    pub window_rect: Option<pyreal_client_contract::window_proc::Rect>,
    /// The windowed rectangle the window had when it last went full screen, remembered so that
    /// leaving full screen puts the window back where it was rather than centring it (client
    /// divergence CD-001). Taken, and so cleared, when full screen is left. `None` when the window
    /// is windowed, or when it went full screen with no rectangle to remember.
    pub windowed_rect_before_full_screen: Option<pyreal_client_contract::window_proc::Rect>,
    /// The window's last windowed size with the login size not forced, saved at exit as
    /// [`crate::config::DISPLAY_WINDOW_SIZE`]. `None` until the window has reported one.
    pub windowed_size: Option<(u32, u32)>,
    /// The UI button-press sound (`0x72`) proof, played once. See `App::start_shell`.
    pub startup_sound_played: bool,
    /// UI sound-table id, resolved and cached once per session.
    pub ui_sound_table: Option<pyreal_primitives::DataId>,

    /// The player system's player module, the player's description and the chat stream, applied to
    /// the gameplay screen's windows once per frame. See [`crate::hud`].
    pub hud: S::Hud,

    /// The world-object system's three teleport flags and the world-controller UI's animation. Driven at the
    /// `WorldViewStep` step and read by the teleport overlay. See [`crate::teleport`].
    pub teleport: crate::teleport::Teleport,

    /// The `AnimAssets` a preview space builds its objects through. One per process, because it
    /// memoises every setup record and animation record it decodes.
    pub anim_assets: std::sync::Arc<pyreal_world_data::anim_assets::DatAnimAssets>,

    /// The step a product installed into the frame, run before the UI step. See
    /// [`crate::frame_hook`].
    frame_hook: Option<Box<dyn crate::frame_hook::FrameHook>>,
    /// Told how many players a world says it has, each time it says so at login
    /// ([`Self::on_world_players`]).
    world_players: Option<Box<dyn FnMut(u32)>>,
    /// The chat lines this frame's messages produced, gathered for the frame hook. Kept only while
    /// a hook is installed.
    hook_chat: Vec<pyreal_client_contract::chat::interface::ChatMessage>,
    /// What the server said this frame about the player's own requests, gathered for the frame
    /// hook. Kept only while a hook is installed.
    hook_outcomes: Vec<crate::frame_hook::Outcome>,
    /// The messages received since the hook last ran, while it asks for them.
    hook_messages: Vec<crate::frame_hook::WireMessage>,
    /// The server's takings of control the frame hook has been told about.
    hook_control_losses: u64,
    /// A hook asked to quit while a character was in the world: the client ends once the log-off
    /// has taken the character out.
    hook_quit_pending: bool,

    /// The object identity verdicts, worked out a few milliseconds a frame from start-up when
    /// another era's files are beside the world and the scene waits for them
    /// ([`crate::scene::SceneConfig::object_identity_budget`]). `None` otherwise.
    pub object_identity: Option<ObjectIdentityPrep>,

    /// Which of the game's own per-frame duties have run this frame. See [`FrameDuties`].
    duties: FrameDuties,

    /// Why the last session in process ended without the player asking, for the screens before
    /// the world to say ([`Self::take_session_end_reason`]).
    session_end_reason: Option<String>,
    /// The error that refused the login behind [`Self::session_end_reason`], read once.
    session_end_refusal: Option<pyreal_transport::conn::NetErrorCode>,
    /// The session failed and is ended at the end of this frame.
    session_end_owed: bool,
    /// The server's last line about a session's end, and when it came
    /// ([`pyreal_client_contract::disconnect::about_session_end`]).
    last_server_line: Option<(f64, String)>,

    /// Explore mode while it runs, and the scene the world was to be built from before it.
    explore: Option<crate::explore::Explore>,
    scene_before_explore: Option<crate::scene::SceneConfig>,
}

/// How long a frame of a connected client gives the object identity verdicts while nothing waits
/// on them ([`crate::scene::SceneConfig::object_identity_budget`]).
pub const IDENTITY_BACKGROUND_BUDGET: std::time::Duration = std::time::Duration::from_millis(3);

/// How long a frame gives them, at least, while no world is drawn.
pub const IDENTITY_WAITING_BUDGET: std::time::Duration = std::time::Duration::from_millis(8);

/// [`App::object_identity`]: the verdicts being worked out for the store, and what the frames
/// have spent on them.
#[derive(Debug)]
pub struct ObjectIdentityPrep {
    /// The work.
    pub build: crate::object_identity::IdentityBuild,
    /// How long a frame gives it while nothing waits on it.
    budget: std::time::Duration,
    /// The files it is for: a store reopened after a patch starts it again.
    store: std::sync::Arc<pyreal_dat::RetailDatStore>,
    /// When it started.
    started: std::time::Instant,
    /// The longest a frame spent on it.
    pub longest_step: std::time::Duration,
    /// Whether the presentation has been handed the verdicts.
    pub offered: bool,
}

impl ObjectIdentityPrep {
    /// Start working out the verdicts for `store`, `budget` a frame, kept in the host's cache
    /// folder when `cache`. `None` when no other era's files are beside the world.
    #[must_use]
    pub fn start(
        store: &std::sync::Arc<pyreal_dat::RetailDatStore>,
        budget: std::time::Duration,
        cache: bool,
    ) -> Option<Self> {
        let dir = if cache {
            crate::object_identity::default_cache_dir()
        } else {
            None
        };
        let build = crate::object_identity::IdentityBuild::for_store(store, dir)?;
        Some(Self {
            build,
            budget,
            store: std::sync::Arc::clone(store),
            started: std::time::Instant::now(),
            longest_step: std::time::Duration::ZERO,
            offered: false,
        })
    }
}

/// The game's own per-frame duties inside the UI step, and which of them have run.
///
/// The teleport tick (and the portal space it drives), the HUD model's sync and following the game
/// screen's size are the game's,
/// not the UI's: skip the teleport tick and the server is never told the character arrived, and
/// it keeps the player in portal space. Each runs once a frame. A front end whose timing matters
/// runs one at its own point in its UI step ([`App::teleport_use_time`], [`App::sync_hud`],
/// [`App::follow_screen_forced_resolution`]); whatever it did not run, the runtime runs at the
/// foot of the UI step, so a front end that never heard of them still has a working game.
#[derive(Debug, Default)]
struct FrameDuties {
    /// [`App::teleport_use_time`] ran this frame.
    teleport_ticked: bool,
    /// [`App::sync_hud`] ran this frame.
    hud_synced: bool,
    /// The game-screen answer the screen size last followed; `None` before the first.
    gameplay_followed: Option<bool>,
    /// Whether the interface the screen size last followed keeps the login size before the
    /// world; `None` before the first.
    login_size_followed: Option<bool>,
    /// Whether full screen was allowed where the full-screen state last followed the screen
    /// ([`App::follow_gameplay_full_screen`]); `None` before the first.
    full_screen_followed: Option<bool>,
    /// [`App::start_preferences`] has run.
    preferences_started: bool,
    /// [`App::portal_space_use_time`] ran this frame.
    portal_driven: bool,
    /// The time of the portal space's last step, which it advances by.
    portal_last_time: f64,
    /// The UI has the character-creation wizard up (`UiRequest::CharacterCreation`).
    creating_character: bool,
    /// The character has asked to leave the world and is still in it.
    leaving_world: bool,
    /// A quit has logged the character off and stops the loop once the log-off has gone out.
    quit_owed: bool,
}

/// An object notice offered to the front end's panels, and the requests they raised on the way
/// answered in order: the toolbar's queries here, at once, and the rest back to the front end.
fn object_panel_notice<S: Shell>(
    shell: &mut S,
    hud: &mut S::Hud,
    inter: &mut crate::interaction::Interaction,
    world: &mut pyreal_client_model::World,
    notice: &pyreal_client_model::Notice,
) {
    hud.on_object_notice(world, notice);
    for request in shell.object_panel_notice(hud, world, notice) {
        if !inter.dispatch_toolbar_query(world, &request) {
            if let Some(outbox) = shell.ui_requests() {
                outbox.emit(request);
            }
        }
    }
}

/// The scripted enter-world run `--enter-world` drives, in place of the player's clicks.
///
/// Injected keystrokes do not prove application behavior, so the sequence runs through the
/// application's own update path and reports what it reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EnterWorldScript {
    /// Waiting for `0xF658 Login_LoginCharacterSet`.
    #[default]
    AwaitingCharacterSet,
    /// `0xF7C8` has gone out; waiting for `0xF7DF` and then `0x0013`.
    Entering,
    /// `0x0013` arrived: the client is in world. A log-off request has been
    /// sent, because killing the process leaves the account logged in on the server until its own
    /// timeout, which makes the next run fail to enter the world.
    LoggingOff,
    /// `0xF653 Login_ExecuteLogOff` came back. The loop may end.
    Done,
}

impl<S: Shell> std::fmt::Debug for App<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("state", &self.state)
            .field("frames_drawn", &self.frames_drawn())
            .field("headless", &self.cfg.headless)
            .field("device_state", &self.pump.state)
            .finish_non_exhaustive()
    }
}

/// How long the mouse stays still under mouse look before the input poll's idle tick, in
/// seconds.
const MOUSE_LOOK_IDLE: f64 = 0.2;

/// The window class name, exported so a driving harness can find the window the way it finds the
/// retail one, by class. The window system names the class itself, so this is the value to match
/// rather than the value in use.
pub const RETAIL_WINDOW_CLASS: &str = style::CLASS_NAME;

#[cfg(test)]
mod move_source_tests;
#[cfg(test)]
mod tests;

/// Spell kinds that teleport the caster from anywhere: a recall, and a sending to a fixed place.
const NAV_RECALL_KINDS: [u32; 2] = [6, 8];

/// How fast the character's full-power jump leaves the ground, metres a second, as the jump
/// itself works it out (burden, jump skill and the world's jump scale): how high a drop a journey
/// may take. `None` while its qualities or the skill table are not known, or it is too burdened
/// to jump.
fn nav_jump_speed(
    qualities: Option<&pyreal_client_model::Qualities>,
    skills: Option<&pyreal_assets::tables::SkillTable>,
    filter: Option<&pyreal_assets::tables::QualityFilter>,
    rules: &pyreal_primitives::WorldRules,
) -> Option<f32> {
    let qualities = qualities?;
    let load = pyreal_rules::burden::inq_load_in(qualities, rules);
    if load >= 2.0 {
        return None;
    }
    let skill = pyreal_rules::skills::inq_jump_skill(qualities, skills?, filter)?;
    Some(pyreal_rules::movement::jump_velocity(
        load,
        skill,
        1.0,
        rules.jump_scale,
    ))
}

/// What `--nav-proof` needs of the player for choosing teleports: name, level, mana, the
/// recall-type spells in its spellbook and the recall items it carries.
fn nav_character(
    world: &pyreal_client_model::world::World,
    spells: Option<&pyreal_assets::tables::SpellTable>,
    features: pyreal_primitives::era::EraFeatures,
    now: f64,
) -> pyreal_navigation::CharacterState {
    /// The character's level.
    const LEVEL: u32 = 25;
    /// Current health.
    const HEALTH: u32 = 2;
    /// Current mana.
    const MANA: u32 = 6;
    let mut out = pyreal_navigation::CharacterState::default();
    let Some(player) = world.player else {
        return out;
    };
    if let Some(w) = world.weenie(player) {
        out.name.clone_from(&w.pwd.name);
        out.pk = Some(match (w.is_pk(), w.is_pk_lite()) {
            (true, _) => pyreal_navigation::PkStatus::Pk,
            (false, true) => pyreal_navigation::PkStatus::PkLite,
            (false, false) => pyreal_navigation::PkStatus::Npk,
        });
    }
    // The object model's copy of the spell table, or the travel's own before it has one.
    let table = world.magic.spell_table.as_deref().or(spells);
    let recall = |spell: u32| -> Option<&pyreal_assets::tables::SpellBase> {
        table?
            .spells
            .get(&spell)
            .filter(|b| NAV_RECALL_KINDS.contains(&b.meta_spell_type))
    };
    if let Some(q) = world.player_qualities() {
        out.level = q.ints.as_ref().and_then(|i| i.get(&LEVEL).copied());
        out.mana = q.attribute_2nd(MANA).map(|a| a.current_level);
        out.health = q.attribute_2nd(HEALTH).map(|a| a.current_level);
        for spell in q.spell_book.iter().flat_map(|b| b.keys()) {
            if let Some(b) = recall(*spell) {
                out.recall_spells.push((
                    *spell,
                    b.name.clone(),
                    u32::try_from(b.base_mana).unwrap_or(0),
                ));
            }
        }
    }
    // The pack and the side packs in it.
    let mut containers = vec![player];
    if let Some(inv) = world.inventory(player) {
        containers.extend(inv.containers.iter().copied());
    }
    let dreamweave = world.server_feed.dreamweave;
    for c in containers {
        let Some(inv) = world.inventory(c) else {
            continue;
        };
        for item in &inv.items {
            let Some(w) = world.weenie(*item) else {
                continue;
            };
            let gem = pyreal_navigation::hubs::gem(&w.pwd.name).filter(|_| dreamweave);
            if let Some(recall) = gem {
                out.recall_gems.push(pyreal_navigation::RecallGem {
                    item: *item,
                    recall,
                    name: w.pwd.name.clone(),
                    wait: nav_cooldown(world, w.pwd.cooldown_id, now),
                });
                continue;
            }
            if let Some(spell) = w.pwd.spell_id.map(u32::from) {
                if recall(spell).is_some() {
                    out.recall_items.push((*item, spell, w.pwd.name.clone()));
                }
            }
        }
    }
    // A route may use only the recall commands the world has: `@lifestone` recalls only where
    // it is not a death, and `@marketplace` only where the world has the Marketplace recall.
    out.recall_commands = Vec::new();
    if features.lifestone_recall {
        out.recall_commands.push((
            pyreal_navigation::Recall::Lifestone,
            String::from("lifestone"),
        ));
    }
    if features.marketplace_recall {
        out.recall_commands.push((
            pyreal_navigation::Recall::Marketplace,
            String::from("marketplace"),
        ));
    }
    if dreamweave {
        let hubs = pyreal_navigation::hubs::COMMANDS.iter();
        out.recall_commands
            .extend(hubs.map(|(r, name)| (*r, String::from(*name))));
        out.landings = pyreal_navigation::hubs::landings();
    }
    // Casting needs the magic stance, which needs a caster in hand or in the pack to take up.
    // (Being busy is a moment's matter: the cast waits it out.)
    let stance = nav_stance(world);
    out.can_cast = stance.magic || stance.caster_wielded || stance.caster_carried.is_some();
    out
}

/// Seconds until the player can use an item with cooldown `id` again.
fn nav_cooldown(world: &pyreal_client_model::world::World, id: Option<u32>, now: f64) -> f32 {
    let left = id.filter(|id| *id != 0).and_then(|id| {
        world
            .player_qualities()?
            .enchantments
            .cooldown_held(id + 0x8000, pyreal_primitives::LocalTime(now))
    });
    #[allow(clippy::cast_possible_truncation)]
    left.map_or(0.0, |s| s.max(0.0) as f32)
}

/// The character's stance and caster, for the travel's casting.
fn nav_stance(world: &pyreal_client_model::world::World) -> crate::travel::Stance {
    use pyreal_rules::weenie::item_type::CASTER;
    let mut out = crate::travel::Stance {
        magic: world.combat.combat_mode == pyreal_client_model::combat::CombatMode::Magic,
        combat: !matches!(
            world.combat.combat_mode,
            pyreal_client_model::combat::CombatMode::Undef
                | pyreal_client_model::combat::CombatMode::NonCombat
        ),
        busy: world.magic.busy_count != 0,
        ..crate::travel::Stance::default()
    };
    let Some(player) = world.player else {
        return out;
    };
    let is_caster = |id: pyreal_primitives::ObjectId| {
        world
            .weenie(id)
            .is_some_and(|w| w.pwd.obj_type & CASTER != 0)
    };
    let Some(inv) = world.inventory(player) else {
        return out;
    };
    // In hand: among what the character wields.
    out.caster_wielded = inv.placements.iter().any(|p| is_caster(p.iid))
        || world
            .tables
            .weenies
            .iter()
            .any(|(id, w)| w.pwd.wielder_id == Some(player) && is_caster(id));
    // In the pack or a side pack, to take up.
    let mut containers = vec![player];
    containers.extend(inv.containers.iter().copied());
    out.caster_carried = containers
        .iter()
        .filter_map(|c| world.inventory(*c))
        .flat_map(|i| i.items.iter().copied())
        .find(|i| is_caster(*i));
    out
}

/// The Training Academy's exit person, who gives a new character a token and, handed it back,
/// sends it on to its town for good; the token; and what the player is asked before a journey
/// hands it back.
const ACADEMY_EXIT_PERSON: &str = "Jonathan";
const ACADEMY_EXIT_TOKEN: &str = "Academy Exit Token";
const ACADEMY_EXIT_QUESTION: &str = "Leave the Training Academy? Jonathan sends you on to your \
     town once you hand his Academy Exit Token back to him, and you can never come back to the \
     Academy.";

/// The Training Academy's landblocks: those of the character-creation table's starts that are
/// inside (the Academies new characters begin in; an era whose characters begin in towns has
/// none).
fn academy_blocks(store: &pyreal_dat::RetailDatStore) -> Vec<u16> {
    use pyreal_assets::Decode;
    let id = pyreal_primitives::DataId(0x0E00_0002);
    let Some(cg) = store
        .read(id)
        .ok()
        .and_then(|b| pyreal_assets::tables::CharGen::decode_payload(id, &b).ok())
    else {
        return Vec::new();
    };
    let mut out: Vec<u16> = cg
        .starter_areas
        .iter()
        .flat_map(|a| a.locations.iter())
        .filter(|l| l.cell.0 & 0xFFFF >= 0x0100)
        .filter_map(|l| u16::try_from(l.cell.0 >> 16).ok())
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The people in sight who send the character on for a token handed back: in a Training Academy,
/// its exit person, where the world shows them standing.
fn nav_hand_backs(
    world: &pyreal_client_model::world::World,
    character: Option<&crate::character::Character>,
    academies: &[u16],
) -> Vec<crate::travel::HandBackSeen> {
    let Some(character) = character else {
        return Vec::new();
    };
    let block = |cell: pyreal_primitives::CellId| u16::try_from(cell.0 >> 16).ok();
    let here = block(character.position().cell);
    if !here.is_some_and(|b| academies.contains(&b)) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (id, _) in world.tables.physics.iter() {
        let Some(w) = world.weenie(id) else { continue };
        if w.pwd.name != ACADEMY_EXIT_PERSON
            || w.pwd.obj_type & pyreal_rules::weenie::item_type::CREATURE == 0
        {
            continue;
        }
        let Some(o) = character
            .world
            .by_object_id(id)
            .and_then(|h| character.world.get(h))
        else {
            continue;
        };
        if block(o.position.cell) != here {
            continue;
        }
        out.push(crate::travel::HandBackSeen {
            object: id,
            name: w.pwd.name.clone(),
            at: o.position,
            token: String::from(ACADEMY_EXIT_TOKEN),
            question: String::from(ACADEMY_EXIT_QUESTION),
        });
    }
    out
}

/// An item of this name the character holds, in the pack or a side pack.
fn nav_held(
    world: &pyreal_client_model::world::World,
    name: &str,
) -> Option<pyreal_primitives::ObjectId> {
    let player = world.player?;
    let mut containers = vec![player];
    if let Some(inv) = world.inventory(player) {
        containers.extend(inv.containers.iter().copied());
    }
    containers
        .iter()
        .filter_map(|c| world.inventory(*c))
        .flat_map(|i| i.items.iter().copied())
        .find(|i| world.weenie(*i).is_some_and(|w| w.pwd.name == name))
}

/// The portals in sight, for the travel; an object of class `also` counts as one whatever its
/// kind, and so do the people of `senders`.
fn nav_portals(
    world: &pyreal_client_model::world::World,
    character: Option<&crate::character::Character>,
    also: Option<u32>,
    senders: &[&pyreal_navigation::PortalEdge],
) -> Vec<crate::travel::PortalSeen> {
    let Some(character) = character else {
        return Vec::new();
    };
    world
        .tables
        .physics
        .iter()
        .filter_map(|(id, _)| nav_portal(world, character, id, also, senders))
        .collect()
}

/// Object `id` as a portal the character can see, when it is one ([`counts_as_portal`]) or one of
/// `senders`: the one of its name listed nearest where it stands. A world may number its people its
/// own way, so the sighting has the listed one's class and place.
fn nav_portal(
    world: &pyreal_client_model::world::World,
    character: &crate::character::Character,
    id: pyreal_primitives::ObjectId,
    also: Option<u32>,
    senders: &[&pyreal_navigation::PortalEdge],
) -> Option<crate::travel::PortalSeen> {
    let w = world.weenie(id)?;
    let portal = counts_as_portal(w.pwd.bitfield, w.pwd.wcid, also);
    if !portal && senders.is_empty() {
        return None;
    }
    let o = character
        .world
        .by_object_id(id)
        .and_then(|h| character.world.get(h))?;
    if let Some(e) = crate::travel::sender_at(senders, &w.pwd.name, &o.position) {
        return Some(crate::travel::PortalSeen {
            id,
            no_recall: true,
            sender: true,
            sighting: pyreal_navigation::PortalSighting {
                wcid: e.wcid,
                name: e.name.clone(),
                position: e.from,
            },
        });
    }
    if !portal {
        return None;
    }
    let no_recall = world.appraisal.get(id).is_some_and(|p| {
        pyreal_client_model::appraisal_model::inq::int(
            p,
            pyreal_client_contract::panels::examination::PORTAL_BITMASK,
        )
        .is_some_and(|bits| bits & crate::travel::NO_RECALL != 0)
    });
    Some(crate::travel::PortalSeen {
        id,
        no_recall,
        sender: false,
        sighting: pyreal_navigation::PortalSighting {
            wcid: (w.pwd.wcid != 0).then_some(w.pwd.wcid),
            name: w.pwd.name.clone(),
            position: o.position,
        },
    })
}

/// The doors in sight that open by talking to someone in sight ([`pyreal_navigation::door_opener`]),
/// each with the person.
fn nav_door_openers(
    world: &pyreal_client_model::world::World,
    character: &crate::character::Character,
) -> std::collections::BTreeMap<u32, pyreal_primitives::ObjectId> {
    let objects = || world.tables.physics.iter().map(|(id, _)| id);
    objects()
        .filter(|id| world.is_door_not_used(*id))
        .filter_map(|door| {
            let at = character
                .world
                .by_object_id(door)
                .and_then(|h| character.world.get(h))?
                .position;
            let name = pyreal_navigation::door_opener(&at)?;
            let person = objects().find(|id| world.weenie(*id).is_some_and(|w| w.pwd.name == name));
            Some((door.0, person?))
        })
        .collect()
}

/// The first object id the server's listed traps are given as obstacles: far above any the server
/// hands out.
const TRAP_IDS: u32 = 0xFE00_0000;

/// The harmful spots the server of `world` places in the landblock the character stands in (the
/// list the patrol keeps out of, [`pyreal_navigation::dungeon::known_hazards`]), as obstacles the
/// travel's routes go round: the server never shows them, so they are not among the objects.
fn nav_traps(
    world: pyreal_navigation::dungeon::known_hazards::HazardWorld,
    at: Option<&pyreal_primitives::Position>,
) -> Vec<crate::travel::WorldObstacle> {
    use pyreal_navigation::{Obstacle, ObstacleKind};
    use pyreal_primitives::{CellId, Frame, ObjectId, Position, Quat, Vec3};
    let Some(at) = at else { return Vec::new() };
    let block = u16::try_from(at.cell.0 >> 16).unwrap_or(0);
    pyreal_navigation::dungeon::known_hazards::spots(world, &[], block)
        .into_iter()
        .zip(0u32..)
        .map(|(spot, i)| {
            // A spot's listed radius is where the body's middle sets it off (the simulator saw a
            // plate fire 1.86 m off its 1.87, never further); the planner adds the body's
            // clearance round the column, and its sway round that.
            let nav = pyreal_navigation::NavConfig::default();
            let own = spot.radius - f64::from(nav.agent.radius + nav.margin);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let reach = (own * 100.0).round().clamp(0.0, f64::from(u16::MAX)) as u16;
            #[allow(clippy::cast_possible_truncation)]
            let place = Vec3::new(spot.x as f32, spot.y as f32, spot.z as f32);
            crate::travel::WorldObstacle {
                obstacle: Obstacle {
                    id: ObjectId(TRAP_IDS + i),
                    position: Position::new(CellId(spot.cell), Frame::new(place, Quat::IDENTITY)),
                    setup: std::sync::Arc::default(),
                    scale: 1.0,
                    kind: ObstacleKind::Trap(reach),
                },
                name: spot.name,
            }
        })
        .collect()
}

/// The trap zones Show Terrain Passability colours: the traps [`nav_traps`] hands the travel,
/// nearest `at` first, each as far round as the body's middle sets it off (its reach, and the
/// clearance and sway the planner adds round it).
fn land_traps(
    world: pyreal_navigation::dungeon::known_hazards::HazardWorld,
    at: Option<&pyreal_primitives::Position>,
) -> [Option<pyreal_client_contract::overlay::LandTrap>; pyreal_client_contract::overlay::LAND_TRAPS]
{
    use pyreal_client_contract::overlay::LandTrap;
    let mut out = [None; pyreal_client_contract::overlay::LAND_TRAPS];
    let Some(here) = at else { return out };
    let nav = pyreal_navigation::NavConfig::default();
    let mut traps: Vec<LandTrap> = nav_traps(world, at)
        .into_iter()
        .filter_map(|t| {
            let pyreal_navigation::ObstacleKind::Trap(reach) = t.obstacle.kind else {
                return None;
            };
            Some(LandTrap {
                at: t.obstacle.position,
                radius: f32::from(reach) / 100.0 + nav.agent.radius + nav.margin,
            })
        })
        .collect();
    // The traps are all in the character's landblock, whose space their places share.
    let far = |t: &LandTrap| {
        let (a, b) = (t.at.frame.origin, here.frame.origin);
        (a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)
    };
    traps.sort_by(|a, b| far(a).total_cmp(&far(b)));
    for (slot, t) in out.iter_mut().zip(traps) {
        *slot = Some(t);
    }
    out
}

/// Whether an object of description flags `bitfield` and class `wcid` is a portal to the travel:
/// one the server marks as a portal, or one of class `also`, the portal a journey goes through,
/// whatever its kind (an object that sends by a spell when used, such as the Resonant Portal).
fn counts_as_portal(bitfield: u32, wcid: u32, also: Option<u32>) -> bool {
    /// `ObjectDescriptionFlag` bit 18: the object is a portal.
    const PORTAL: u32 = 0x0004_0000;
    bitfield & PORTAL != 0 || also.is_some_and(|c| c != 0 && c == wcid)
}

/// Whether a route takes no notice of a body in `state`: one passed through, unless it is a `way`
/// (a door or a portal), and a missile in flight, gone before a way round it is walked.
fn passes_by(state: pyreal_physics::PhysicsState, way: bool) -> bool {
    state.is_missile() || (state.is_ethereal() && !way)
}

/// The world's objects as `--nav-proof` obstacles: every door, open when its body is ethereal,
/// every portal (which the driver keeps off unless the walk starts or ends at it), every other
/// solid body, and every creature (which the driver keeps only while it stands or ambles near the
/// route).
fn nav_obstacles(
    world: &pyreal_client_model::world::World,
    character: &crate::character::Character,
) -> Vec<crate::travel::WorldObstacle> {
    use pyreal_navigation::{DoorState, Obstacle, ObstacleKind};
    /// `ObjectDescriptionFlag` bit 12: the object is a door.
    const DOOR: u32 = 0x0000_1000;
    /// `ObjectDescriptionFlag` bit 18: the object is a portal.
    const PORTAL: u32 = 0x0004_0000;
    let mut out = Vec::new();
    for (id, _) in world.tables.physics.iter() {
        if world.player == Some(id) {
            continue;
        }
        let Some(w) = world.weenie(id) else { continue };
        let Some(o) = character
            .world
            .by_object_id(id)
            .and_then(|h| character.world.get(h))
        else {
            continue;
        };
        let creature = w.pwd.obj_type & pyreal_rules::weenie::item_type::CREATURE != 0;
        let door = w.pwd.bitfield & DOOR != 0;
        let portal = w.pwd.bitfield & PORTAL != 0;
        let open = o.state.is_ethereal();
        if passes_by(o.state, door || portal) {
            continue;
        }
        let kind = if portal {
            ObstacleKind::Portal
        } else if creature {
            ObstacleKind::Creature
        } else if door {
            ObstacleKind::Door(if open {
                DoorState::Open
            } else {
                DoorState::Closed
            })
        } else {
            ObstacleKind::Solid
        };
        out.push(crate::travel::WorldObstacle {
            obstacle: Obstacle {
                id,
                position: o.position,
                setup: std::sync::Arc::clone(&o.geometry),
                scale: o.scale,
                kind,
            },
            name: w.pwd.name.clone(),
        });
    }
    out
}

#[cfg(test)]
#[path = "resolution_app_tests.rs"]
mod resolution_app_tests;

#[cfg(test)]
mod passes_by_tests {
    use super::passes_by;
    use pyreal_physics::PhysicsState;

    /// Private issue 8: each rock an Obsidian Hurler threw sent the walk round it by a new route.
    #[test]
    fn a_rock_in_flight_is_no_obstacle_and_one_lying_there_is() {
        assert!(passes_by(PhysicsState(0x0002_0648), false));
        assert!(!passes_by(PhysicsState(0x0002_0408), false));
        assert!(passes_by(PhysicsState(0x0000_0004), false));
        assert!(!passes_by(PhysicsState(0x0000_0004), true));
    }
}

#[cfg(test)]
mod nav_traps_tests {
    use pyreal_navigation::dungeon::known_hazards::HazardWorld;
    use pyreal_navigation::ObstacleKind;
    use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};

    fn in_cell(cell: u32) -> Position {
        Position::new(
            CellId(cell),
            Frame::new(Vec3::new(326.0, -99.6, 0.0), Quat::IDENTITY),
        )
    }

    /// In the Tusker Holding the travel is handed its 18 Tusker's Friend plates as traps, each its
    /// own reach of 1.12 m and 0.1 m for the walk's sway; nowhere, or in a landblock with none,
    /// nothing.
    #[test]
    fn the_travel_is_handed_the_listed_traps_of_the_characters_landblock() {
        let traps = super::nav_traps(HazardWorld::Eor, Some(&in_cell(0x5B48_0384)));
        assert_eq!(traps.len(), 18);
        assert!(traps
            .iter()
            .all(|t| t.obstacle.kind == ObstacleKind::Trap(132) && t.name == "Tusker's Friend"));
        assert!(traps.iter().all(|t| t.obstacle.id.0 >= super::TRAP_IDS));
        assert!(super::nav_traps(HazardWorld::Eor, None).is_empty());
        assert!(super::nav_traps(HazardWorld::Eor, Some(&in_cell(0xA9B4_0001))).is_empty());
    }

    /// Show Terrain Passability colours the same plates, nearest first, each as far round as the
    /// simulator saw one fire (1.87 m); nowhere, or in a landblock with none, nothing.
    #[test]
    fn the_overlay_colours_the_traps_the_travel_is_handed_nearest_first() {
        let here = in_cell(0x5B48_0384);
        let traps = super::land_traps(HazardWorld::Eor, Some(&here));
        let laid: Vec<_> = traps.iter().flatten().collect();
        assert_eq!(laid.len(), 18);
        let handed = super::nav_traps(HazardWorld::Eor, Some(&here));
        for t in &laid {
            assert!(handed.iter().any(|h| h.obstacle.position == t.at));
            assert!((t.radius - 1.87).abs() < 0.01, "{}", t.radius);
        }
        let far: Vec<f32> = laid
            .iter()
            .map(|t| {
                let (a, b) = (t.at.frame.origin, here.frame.origin);
                (a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)
            })
            .collect();
        assert!(far.windows(2).all(|w| w[0] <= w[1]), "{far:?}");
        assert!(super::land_traps(HazardWorld::Eor, None)
            .iter()
            .all(Option::is_none));
        assert!(
            super::land_traps(HazardWorld::Eor, Some(&in_cell(0xA9B4_0001)))
                .iter()
                .all(Option::is_none)
        );
    }
}
