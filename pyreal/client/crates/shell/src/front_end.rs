//! The executable's front end: the Horizon interface, the cursor, the clipboard and the overlay,
//! as [`ClientShell`], the [`Shell`] the executable supplies.
//!
//! It never holds the application. Each step of the frame it takes part in hands it a
//! [`UiContext`](pyreal_client_runtime::ui_context::UiContext), and that is all of the game it
//! reaches. The application it plugs into is assembled in [`crate::app`].

use pyreal_client_runtime::app::StartupError;
use pyreal_client_runtime::perf_parts::{time, Part};
use pyreal_client_runtime::shell::{Shell, UiNotices};

use crate::platform::host::Host;
use crate::present::ClientPresentation;

mod automation;
mod horizon;
mod horizon_keys;
mod loot_editor;
pub mod low_power;
mod meta_edit;
mod nav_marks;
mod navigation;
mod plugin_bindings;
mod plugin_drag;
mod plugin_immediate;
mod plugins;
mod scripted_run;
mod scripts;
mod vision;

/// The executable's front end: the Horizon interface, once it is up, and the host services it
/// draws on.
pub struct ClientShell<H: Host> {
    pub(crate) host_overlay: Vec<pyreal_client_contract::overlay::OverlayItem>,
    pub(crate) host_hides_ui: bool,
    pub(crate) shared: FrontEndServices<H>,
    pub(crate) horizon: horizon::HorizonFace,
    /// The plugins' share of the interface.
    pub(crate) plugins: plugins::PluginSurface,
    /// The Automation window's and the Automation tab's view of the engine.
    pub(crate) automation: automation::AutomationSurface,
    pub(crate) scripts: scripts::ScriptSurface,
    /// The navigation marks' route, last read.
    pub(crate) nav_marks: nav_marks::NavMarksSurface,
    pub(crate) vision: vision::VisionSurface,
    /// Whether the interface was asked for at start-up: it comes up once its art is in.
    ui_started: bool,
}

/// The host services the interface draws on.
pub(crate) struct FrontEndServices<H: Host> {
    /// The game's cursors over the world. See [`crate::cursor`].
    pub(crate) cursor: crate::cursor::CursorSystem,
    /// The host's clipboard.
    host_clipboard: H::Clipboard,
    /// The host's pad, read once a frame; none without a window.
    gamepad: Box<dyn crate::gamepad::HostGamepad>,
    /// The pointer, held by the host during a camera drag.
    pub(crate) pointer: crate::pointer::PointerHold,
    /// A pad state set by an in-process driver, read in place of the host's pad while it is set.
    pub(crate) scripted_pad: Option<crate::gamepad::PadState>,
    /// The device input: the input manager and the registrations the client's systems make.
    pub(crate) input: Option<crate::input::InputShell>,
    /// The device half of the message mapping: the Alt state and the pointer position the button
    /// messages carry.
    devices: pyreal_input::pump::DeviceMessages,
    /// The window's queue of events, routed at the event-loop step.
    window_events: crate::platform::window::WindowEvents,
    /// The reopen of the data files the interface last read them at
    /// ([`pyreal_client_runtime::ui_context::UiContext::store_generation`]).
    files_read: u64,
    /// The reopen of the data files device input last tried to start on.
    input_files: u64,
}

impl<H: Host> std::fmt::Debug for ClientShell<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientShell")
            .field("ui", &self.horizon.ui.is_some())
            .finish_non_exhaustive()
    }
}

impl<H: Host> ClientShell<H> {
    /// A front end whose cursor is installed on `hwnd` by host `H`, with no interface up yet.
    #[must_use]
    pub fn new(hwnd: Option<isize>) -> Self {
        Self::with_window_events(hwnd, crate::platform::window::WindowEvents::default())
    }

    /// Queue a host event as the window would, to be routed with the next frame's: the way an
    /// in-process driver gives the client real input.
    pub fn queue_window_event(&self, event: pyreal_input::host::HostEvent) {
        self.shared.window_events.borrow_mut().push(event);
    }

    /// A front end that routes the events the window queues on `window_events`.
    #[must_use]
    pub fn with_window_events(
        hwnd: Option<isize>,
        window_events: crate::platform::window::WindowEvents,
    ) -> Self {
        Self {
            shared: FrontEndServices {
                input: None,
                devices: pyreal_input::pump::DeviceMessages::default(),
                window_events,
                cursor: crate::cursor::CursorSystem::with_images(H::cursor_images(hwnd)),
                host_clipboard: H::clipboard(),
                // A run with no window has no one at it to hold a pad, and opens none.
                gamepad: if hwnd.is_some() {
                    H::gamepad()
                } else {
                    Box::new(crate::gamepad::NoGamepad)
                },
                pointer: crate::pointer::PointerHold::new(H::pointer(hwnd)),
                scripted_pad: None,
                files_read: 0,
                input_files: 0,
            },
            host_overlay: Vec::new(),
            host_hides_ui: false,
            horizon: horizon::HorizonFace::default(),
            plugins: plugins::PluginSurface::default(),
            automation: automation::AutomationSurface::default(),
            scripts: scripts::ScriptSurface::default(),
            nav_marks: nav_marks::NavMarksSurface::default(),
            vision: vision::VisionSurface::default(),
            ui_started: false,
        }
    }

    /// The Horizon interface, once it is up.
    #[must_use]
    pub fn horizon(&self) -> Option<&pyreal_horizon::runtime::HorizonFrontEnd> {
        self.horizon.ui.as_ref()
    }

    /// The Horizon interface, once it is up, mutably.
    pub fn horizon_mut(&mut self) -> Option<&mut pyreal_horizon::runtime::HorizonFrontEnd> {
        self.horizon.ui.as_mut()
    }
}

/// What this executable's front end is handed at each step of the frame.
type Cx<'a, H> = pyreal_client_runtime::ui_context::UiContext<'a, ClientShell<H>>;

/// The preferences, as the interface comes up: the store registered and loaded from the file,
/// and the renderer's live sampler over the file's.
fn start_preferences<H: Host>(cx: &mut Cx<'_, H>) {
    pyreal_client_contract::options::store::init();
    cx.start_preferences();
}

/// **The journal-path builder's three inputs**: the preferences file's directory, the world's
/// name from `0xF7E1 Login_WorldInfo` and the character entered. `None` while any of the three is
/// missing, which writes no journal at all rather than one at a guessed path.
fn journal_identity<H: Host>(cx: &Cx<'_, H>) -> Option<pyreal_client_contract::JournalIdentity> {
    let dir = cx.config().preferences_file.parent()?;
    let world = cx
        .pregame()
        .world_name
        .as_deref()
        .filter(|s| !s.is_empty())?;
    let character = cx
        .pregame()
        .entered_character
        .as_deref()
        .filter(|s| !s.is_empty())?;
    Some(pyreal_client_contract::JournalIdentity {
        directory: dir.to_path_buf(),
        world: world.to_owned(),
        character: character.to_owned(),
    })
}

/// The journal's pages at `path`, none when there is no file yet, and whether the file was read.
/// One that can't be read is copied beside itself as `.bad`, since the next save replaces it.
fn read_journal(
    path: &std::path::Path,
) -> (
    bool,
    Result<Vec<pyreal_client_contract::journal::JournalPage>, ()>,
) {
    use pyreal_client_runtime::platform::files;
    let read = files::read_to_string(path);
    let opened = read.is_ok();
    let pages = match read {
        Ok(text) => pyreal_presentation::journal::parse_pages(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(()),
    };
    if pages.is_err() {
        let mut bad = path.as_os_str().to_owned();
        bad.push(".bad");
        let kept = files::read(path).and_then(|bytes| files::write(bad.as_ref(), bytes));
        if let Err(error) = kept {
            tracing::warn!(%error, "the unreadable journal could not be copied");
        }
    }
    (opened, pages)
}

/// The journal's file reads and writes the session owes.
fn service_journal<H: Host>(cx: &mut Cx<'_, H>) {
    use pyreal_client_contract::journal::JournalIo;
    use pyreal_client_runtime::platform::files;
    use pyreal_presentation::journal::{save_pages_text, LOAD_COMPLAINT, LOAD_COMPLAINT_CHANNEL};
    let identity = journal_identity(cx);
    cx.prepare_journal(identity);
    cx.tick_journal();
    for io in cx.take_journal_io() {
        match io {
            JournalIo::Load {
                identity,
                generation,
                revision,
            } => {
                let (opened, pages) = read_journal(&identity.client_path());
                cx.record_journal_io(&identity, generation, true, opened);
                if cx.complete_journal_load(identity, generation, revision, pages) {
                    cx.add_scroll_line(LOAD_COMPLAINT, LOAD_COMPLAINT_CHANNEL);
                }
            }
            JournalIo::Save {
                identity,
                generation,
                pages,
            } => {
                let path = identity.client_path();
                let saved = files::make_dirs(&identity.directory)
                    .and_then(|()| files::write(&path, save_pages_text(&pages)));
                cx.record_journal_io(&identity, generation, false, saved.is_ok());
                if let Err(error) = saved {
                    tracing::warn!(%error, "the journal could not be saved");
                }
            }
        }
    }
}

impl<H: Host> ClientShell<H> {
    /// After the data files are reopened (a data patch), the interface reads them again.
    fn reread_files_when_patched(&mut self, cx: &mut Cx<'_, H>) {
        let now = cx.store_generation();
        if now == self.shared.files_read {
            return;
        }
        self.shared.files_read = now;
        if let Some(ui) = self.horizon.ui.as_mut() {
            ui.reread_files(cx);
            ui.set_chargen_tables(pyreal_ui_logic::chargen::load(cx.store()));
        }
    }

    /// Device input that could not start on the files open at start-up (a first run starts on
    /// none, before the player chooses a data folder) starts once other files are open.
    fn start_input_on_new_files(&mut self, cx: &mut Cx<'_, H>) {
        if self.shared.input.is_some() || cx.store_generation() == self.shared.input_files {
            return;
        }
        self.start_input(cx);
        let Some(input) = self.shared.input.as_mut() else {
            return;
        };
        tracing::info!("device input started on the newly opened data files");
        if let Some(ui) = self.horizon.ui.as_mut() {
            lay_horizon_keys(input, ui);
            self.horizon.keys.invalidate();
            ui.reread_option_rows(cx);
        }
    }

    /// Bring the interface up, once the UI has started.
    fn bring_up(&mut self, cx: &mut Cx<'_, H>) {
        if self.horizon.ui.is_some() || !self.ui_started {
            return;
        }
        let mut ui = horizon::build_horizon(cx);
        ui.set_chargen_tables(pyreal_ui_logic::chargen::load(cx.store()));
        self.horizon.ui = Some(ui);
        self.shared.files_read = cx.store_generation();
        self.enter_horizon(cx);
    }

    /// The interface's own keys and camera, now that it is up.
    fn enter_horizon(&mut self, cx: &mut Cx<'_, H>) {
        if let Some(input) = self.shared.input.as_mut() {
            match self.horizon.ui.as_mut() {
                Some(ui) => lay_horizon_keys(input, ui),
                None => input.activate_horizon(true),
            }
        }
        if let Some(ui) = self.horizon.ui.as_ref() {
            cx.set_orbit_camera(Some(ui.ui.options.orbit));
        }
        self.horizon.keys.invalidate();
        if let Some(ui) = self.horizon.ui.as_mut() {
            ui.reread_option_rows(cx);
        }
        tracing::info!("the Horizon interface is shown");
    }

    /// Say in the chat that a key the player or a plugin changed could not be saved, once.
    fn tell_of_unsaved_keys(&mut self, cx: &mut Cx<'_, H>) {
        let input = self.shared.input.as_mut();
        if let Some(text) = input.and_then(crate::input::InputShell::take_unsaved_keys_notice) {
            cx.add_scroll_line(&text, pyreal_client_model::chat::text_type::SYSTEM);
        }
    }

    /// The interface's share of the input manager's actions this frame: its own keys and the mouse
    /// actions over the world; the rest go on to the game. Then where the objects whose names it
    /// shows are on screen, for its frame.
    fn horizon_input(&mut self, cx: &mut Cx<'_, H>, now: pyreal_primitives::LocalTime) {
        let Some(ui) = self.horizon.ui.as_mut() else {
            return;
        };
        if let Some(code) = cx.hud_mut().horizon.abuse.take() {
            ui.abuse_response(code);
        }
        if let Some(input) = self.shared.input.as_mut() {
            // The key layout chosen in Settings, or by a new player's answer.
            if input.set_horizon_layout(ui.ui.options.key_layout_in_effect()) {
                self.horizon.keys.invalidate();
            }
            if input.set_inverted_camera_keys(ui.ui.options.inverted_camera_keys) {
                self.horizon.keys.invalidate();
            }
            // The key bindings page: what it asked last frame, the key it waits for, and the
            // bindings as they are now.
            self.horizon
                .keys
                .serve(input, std::mem::take(&mut ui.key_requests));
            for text in self.horizon.keys.lines.drain(..) {
                ui.outbox
                    .emit(pyreal_client_contract::UiRequest::DisplayChatText {
                        feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                        channel: pyreal_ui_logic::panels::MOUSE_TURNING_CHANNEL,
                        text: text.to_owned(),
                    });
            }
            self.horizon.keys.set_era(cx.hud().era.features());
            if let Some(view) = self.horizon.keys.view(input, cx.store()) {
                ui.keys = Some(view);
            }
            // The input maps the interface's state calls for: the character session's while its
            // game screen is up, the pre-game screen's otherwise, the text box's while one has
            // the keyboard, and the target map while a use waits for its target.
            let game = ui.in_gameplay();
            input.set_character_session_input_maps(game);
            input.set_explore_input_maps(ui.exploring());
            input.set_mode_input_maps(if game { &[] } else { &[9] });
            follow_text_focus(input, ui.ui.text_focus);
            input.set_target_input_map(
                cx.target_mode() != pyreal_client_runtime::interaction::TargetMode::None,
            );
            input.finish_session_retirement(|released| cx.accept_actions(released));
            input.use_time(now);
            let events = input.take_events();
            let rest = ui.take_actions(cx, events, input.mouse_pos(), now);
            input.put_back_unconsumed(rest);
        }
        let wanted = std::mem::take(&mut ui.wanted_projections);
        let (present, world) = cx.present_with_world();
        ui.origins = wanted
            .iter()
            .filter_map(|&id| Some((id, present.target_origin(id, world)?)))
            .collect();
        ui.tops = wanted
            .iter()
            .filter_map(|&id| Some((id, present.target_top(id, world)?)))
            .collect();
        ui.projections = wanted
            .into_iter()
            .filter_map(|id| Some((id, present.target_projection(id, world)?)))
            .collect();
        ui.in_sight = present.drawn_objects();
    }

    /// The camera drag after one of the window's events: the pointer is held once the drag has
    /// moved it far enough, and shown again where the drag began when the camera stops turning
    /// with it, which the interface is told as the pointer moving there. Gamepad mode holds
    /// nothing.
    fn follow_pointer_drag(&mut self, cx: &mut Cx<'_, H>, time_ms: u32) {
        let gamepad_mode = self
            .horizon
            .ui
            .as_ref()
            .is_some_and(|ui| ui.ui.options.pad.enabled);
        self.shared.pointer.follow(cx.mouse_look(), !gamepad_mode);
        if let Some((x, y)) = self.shared.pointer.take_returned() {
            let back = pyreal_input::host::HostEvent::CursorMoved { x, y };
            route_host_event(cx, self, &back, time_ms);
        }
    }
}

/// The interface's own keys put in use, as its settings have them. A Classic player who had
/// Inverted Camera Keys on for the original game's directions has them now with it off.
fn lay_horizon_keys(
    input: &mut crate::input::InputShell,
    ui: &mut pyreal_horizon::runtime::HorizonFrontEnd,
) {
    input.set_horizon_layout(ui.ui.options.key_layout_in_effect());
    input.set_inverted_camera_keys(ui.ui.options.inverted_camera_keys);
    input.activate_horizon(true);
    if ui.keep_classic_camera_directions() {
        input.set_inverted_camera_keys(ui.ui.options.inverted_camera_keys);
    }
}

/// The text box's input maps and the text mode while the interface's text box has the keyboard,
/// and neither while none does.
fn follow_text_focus(input: &mut crate::input::InputShell, text_focus: bool) {
    // Android: the on-screen keyboard up while a text box has the keyboard.
    #[cfg(target_os = "android")]
    {
        use std::sync::atomic::{AtomicBool, Ordering};
        static SHOWN: AtomicBool = AtomicBool::new(false);
        if SHOWN.swap(text_focus, Ordering::Relaxed) != text_focus {
            if let Some(show) = pyreal_input::SOFT_KEYBOARD.get() {
                show(text_focus);
            }
        }
    }
    input.set_focused_input_maps(if text_focus {
        &crate::input::FOCUSED_TEXT_MAP_REGISTRATIONS
    } else {
        &[]
    });
    if input.manager.text.text_mode != text_focus {
        input.set_text_mode(text_focus);
    }
}

impl<H: Host> Shell for ClientShell<H> {
    type Hud = crate::hud::Hud;
    type Present = dyn ClientPresentation;

    /// The keymap first: the user's `.keymap` is merged **first** so a rebound key wins over both
    /// shipped defaults, and the merged map is written back on exit. Not fatal: a client with no
    /// key bindings is useless but can still draw, and saying so is better than refusing to start.
    /// Input that does not start here is tried again when other data files open.
    fn start_input(&mut self, cx: &mut Cx<'_, H>) {
        let preferences_file = cx.config().preferences_file.clone();
        let keymap_file = pyreal_client_runtime::platform::files::read_to_string(&preferences_file)
            .ok()
            .and_then(|text| {
                pyreal_client_contract::persist::preferences::UserPreferences::parse(&text).ok()
            })
            .and_then(|prefs| {
                prefs
                    .get(pyreal_client_contract::persist::preferences::keys::KEYMAP_FILE)
                    .map(str::to_owned)
            });
        let keymap = crate::input::keymap_path_for(&preferences_file, keymap_file.as_deref());
        self.shared.input_files = cx.store_generation();
        match crate::input::InputShell::new(&**cx.store(), keymap.as_ref()) {
            Ok(i) => self.shared.input = Some(i),
            Err(e) => tracing::warn!("no input: {e}"),
        }
    }

    /// The window's queued events, in arrival order, then the pad.
    ///
    /// Each event passes the pointer's hold first ([`crate::pointer`]): while a camera drag holds
    /// the pointer, the mouse's own movement turns the camera alone and the pointer's reports are
    /// not routed, and when the drag ends the interface is told the pointer is back where the
    /// drag began. A drag is never a click: before a button's release after a drag is routed,
    /// the device input forgets the press, so the next is no second click of a double-click, and
    /// a right button's release is said to end a drag, so it examines nothing.
    fn window_input(&mut self, cx: &mut Cx<'_, H>, time_ms: u32) {
        let events: Vec<_> = self.shared.window_events.borrow_mut().drain(..).collect();
        let pad = self.shared.gamepad.poll();
        let pad = self.shared.scripted_pad.or(pad);
        // The keys are walked with the text box's maps as the keyboard stands now, so the first
        // Enter after a box lets go is the game's.
        if let (Some(input), Some(ui)) = (self.shared.input.as_mut(), self.horizon.ui.as_ref()) {
            follow_text_focus(input, ui.ui.text_focus);
        }
        // Fingers become what they do, among the pointer's events.
        #[cfg(feature = "tablet")]
        let events = match self.horizon.ui.as_mut() {
            Some(ui) => ui.touch_input(cx, events),
            None => events,
        };
        // A drag that ended after the last frame's events.
        self.follow_pointer_drag(cx, time_ms);
        for event in &events {
            let gate = self.shared.pointer.gate(event);
            if let Some((button, dragged)) = self.shared.pointer.take_release() {
                if dragged {
                    if let Some(input) = self.shared.input.as_mut() {
                        input.manager.forget_mouse_press(button);
                    }
                }
                if button == pyreal_input::keys::MouseButton::Right {
                    cx.note_right_release(dragged);
                }
                let index = match button {
                    pyreal_input::keys::MouseButton::Left => Some(0),
                    pyreal_input::keys::MouseButton::Right => Some(1),
                    _ => None,
                };
                if let (Some(ui), Some(i)) = (self.horizon.ui.as_mut(), index) {
                    ui.note_release(i, dragged);
                }
            }
            match gate {
                crate::pointer::Gate::Route => route_host_event(cx, self, event, time_ms),
                crate::pointer::Gate::Camera(x, y) => cx.cursor_moved(x, y),
                crate::pointer::Gate::Drop => {}
            }
            self.follow_pointer_drag(cx, time_ms);
        }
        // The pad, after the window's events, so in gamepad mode the pad's pointer is the one
        // the interface sees.
        let keys = self
            .horizon
            .ui
            .as_mut()
            .map(|ui| ui.pad_input(cx, pad))
            .unwrap_or_default();
        for event in &keys {
            route_host_event(cx, self, event, time_ms);
        }
    }

    fn input_use_time(&mut self, _cx: &mut Cx<'_, H>, now: pyreal_primitives::LocalTime) {
        if let Some(input) = self.shared.input.as_mut() {
            input.use_time(now);
        }
    }

    fn hand_on_actions(&mut self, actions: &mut pyreal_client_runtime::actions::ActionQueue) {
        if let Some(input) = self.shared.input.as_mut() {
            input.hand_on(actions);
        }
    }

    fn control_notice(&mut self, notice: pyreal_client_runtime::shell::ControlNotice) {
        if let Some(input) = self.shared.input.as_mut() {
            input.apply_notice(notice);
        }
    }

    /// The key maps, when they were loaded and their configured filename is non-empty: the full
    /// merged map is written, defaults included, and the next run merges it back first so it
    /// wins. `Nothing` is the client's own skip when that filename is empty.
    fn save_bindings(&mut self) -> pyreal_client_runtime::shutdown::Outcome {
        use pyreal_client_runtime::shutdown::Outcome;
        if let Some(input) = self.shared.input.as_mut() {
            if let Err(e) = input.save_horizon_keymap() {
                tracing::warn!("the Horizon key map was not saved: {e}");
            }
        }
        match self
            .shared
            .input
            .as_ref()
            .map(crate::input::InputShell::save_keymap)
        {
            Some(Ok(true)) => Outcome::Ran,
            Some(Ok(false)) | None => Outcome::Nothing,
            Some(Err(e)) => {
                tracing::warn!("the keymap was not saved: {e}");
                Outcome::Nothing
            }
        }
    }

    /// The preferences, then the interface itself, after input and sound. The interface comes up
    /// now when its art is in, else on the first frame it is.
    fn start_ui(&mut self, cx: &mut Cx<'_, H>) -> Result<(), StartupError> {
        start_preferences(cx);
        self.ui_started = true;
        // The interface comes up on a pre-game screen, where no character session exists yet, so
        // the session's maps go now: a key pressed before its first frame must not reach them.
        if let Some(input) = self.shared.input.as_mut() {
            input.set_character_session_input_maps(false);
        }
        self.bring_up(cx);
        Ok(())
    }

    fn has_ui(&self) -> bool {
        self.ui_started
    }

    /// Whether the interface is on its game screen, which means "the player is in the world".
    fn in_gameplay(&self) -> bool {
        self.horizon
            .ui
            .as_ref()
            .is_some_and(pyreal_horizon::runtime::HorizonFrontEnd::in_gameplay)
    }

    /// The interface draws its screens before the world at the player's own size.
    fn keeps_login_size(&self) -> bool {
        false
    }

    fn hides_world(&self) -> bool {
        false
    }

    /// A chat line raised for the game screen is the game screen's while it is up.
    fn chat_generation(&self) -> Option<u64> {
        self.in_gameplay().then_some(1)
    }

    fn clear_chat_history(&mut self) {
        if let Some(ui) = self.horizon.ui.as_mut() {
            ui.clear_chat();
        }
    }

    fn ui_requests(&mut self) -> Option<&mut pyreal_client_contract::requests::Outbox> {
        self.horizon.ui.as_mut().map(|ui| &mut ui.outbox)
    }

    /// The interface draws over the whole window: the scene owns the whole back buffer.
    fn game_viewport(&self) -> Option<pyreal_primitives::Viewport> {
        None
    }

    /// Is the pointer over the world, rather than over the interface? `true` with no interface.
    fn pointer_over_game_view(&self, _cursor: (i32, i32)) -> bool {
        self.horizon
            .ui
            .as_ref()
            .is_none_or(|ui| !ui.ui.pointer_over_ui)
    }

    fn examine_panel_open(&mut self) -> bool {
        self.horizon
            .ui
            .as_mut()
            .is_some_and(|ui| ui.examine_panel_open())
    }

    fn close_examine_panel(&mut self) {
        if let Some(ui) = self.horizon.ui.as_mut() {
            ui.close_examine_panel();
        }
    }

    fn service_dialogs(&mut self, cx: &mut Cx<'_, H>, now: pyreal_primitives::LocalTime) {
        if let Some(ui) = self.horizon.ui.as_mut() {
            ui.service_dialogs(cx, now);
        }
    }

    fn before_ui_input(&mut self, player_airborne: bool) {
        if let Some(ui) = self.horizon.ui.as_mut() {
            ui.before_ui_input(player_airborne);
        }
    }

    fn drive_world_script(&mut self, cx: &mut Cx<'_, H>, _now: pyreal_primitives::LocalTime) {
        self.scripted_world(cx);
    }

    /// The swirl goes under the whole interface, over the whole window.
    fn place_portal_space(&mut self, present: &mut Self::Present) {
        let own = present.draws_portal_space();
        if let Some(ui) = self.horizon.ui.as_mut() {
            ui.portal = !own;
        }
    }

    /// The interface carries `--enter-world` once it is up; until then the runtime does.
    fn drives_scripted_entry(&self) -> bool {
        self.horizon.ui.is_some()
    }

    fn ui_frame(
        &mut self,
        cx: &mut Cx<'_, H>,
        now: pyreal_primitives::LocalTime,
        notices: UiNotices,
    ) {
        service_journal(cx);
        let backup = self
            .horizon
            .ui
            .as_ref()
            .is_none_or(|h| h.ui.options.character_backup);
        cx.service_character_backup(backup);
        self.bring_up(cx);
        self.reread_files_when_patched(cx);
        self.start_input_on_new_files(cx);
        time(Part::PluginWindows, || self.follow_plugins(cx));
        self.horizon_input(cx, now);
        let changed = self
            .horizon
            .ui
            .as_mut()
            .is_some_and(|ui| ui.frame(cx, now, notices));
        if let Some(input) = self.shared.input.as_mut() {
            input.finish_session_retirement(|released| cx.accept_actions(released));
        }
        if changed {
            cx.follow_screen_change(self);
        }
        cx.teleport_use_time(self);
        cx.portal_space_use_time(self);
        service_journal(cx);
    }

    fn talk_focus_notice(
        &mut self,
        talk_focus: pyreal_client_model::chat::TalkFocus,
        notice: pyreal_client_model::chat::TalkFocusNotice,
    ) -> bool {
        self.horizon
            .ui
            .as_mut()
            .is_some_and(|ui| ui.talk_focus_notice(talk_focus, notice))
    }

    /// Jump's notices are synchronous with their input/control-loss owner. An absent subscriber
    /// leaves no retained notice history.
    fn deliver_power_bar_notices(
        &mut self,
        _hud: &mut crate::hud::Hud,
        notices: Vec<pyreal_client_model::combat::PowerBarNotice>,
    ) {
        if let Some(ui) = self.horizon.ui.as_mut() {
            ui.deliver_power_bar_notices(notices);
        }
    }

    fn emit_magic_notices(&mut self, notices: Vec<pyreal_client_contract::view::MagicNotice>) {
        if let Some(ui) = self.horizon.ui.as_mut() {
            ui.emit_magic_notices(notices);
        }
    }

    fn waypoint_command(
        &mut self,
        command: pyreal_client_model::cmd::waypoint::WaypointCommand,
    ) -> Option<String> {
        self.horizon
            .ui
            .as_mut()
            .map(|ui| ui.waypoint_command(command))
    }

    fn sense_command(&mut self, name: &str) -> Option<String> {
        self.horizon.ui.as_mut().map(|ui| ui.sense_command(name))
    }

    fn open_vendor_buying(&mut self, _hud: &mut crate::hud::Hud) {
        if let Some(ui) = self.horizon.ui.as_mut() {
            ui.open_vendor_buying();
        }
    }

    fn update_cursor(&mut self, cx: &mut Cx<'_, H>) {
        // The game's own cursors over the world only: over the interface the pointer is the
        // plain arrow.
        let over_world = self
            .horizon
            .ui
            .as_ref()
            .is_none_or(|ui| !ui.ui.pointer_over_ui);
        let found = cx.found_object();
        let inputs = crate::cursor::CursorInputs {
            busy: cx.busy_count(),
            target_mode: cx.target_mode().into(),
            combat_mode: cx.model().combat.combat_mode,
            hovering: over_world && found.0 != 0,
            target_compatible: over_world
                && crate::cursor::is_target_compatible_with_targeting_object(
                    cx.model(),
                    cx.model().targeting_object,
                    found,
                ),
        };
        // The cursor is drawn at the interface's scale, or at the player's Cursor Size.
        if let Some(ui) = self.horizon.ui.as_ref() {
            let (w, h) = cx.present().size();
            #[allow(clippy::cast_precision_loss)]
            let screen = (w as f32, h as f32);
            self.shared
                .cursor
                .set_scale(ui.ui.layout_scale(screen), ui.ui.options.cursor_size);
        }
        self.shared
            .pointer
            .keep_on_screen(pyreal_client_contract::options::pointer_fence::keeps_pointer());
        let store = std::sync::Arc::clone(cx.store());
        self.shared.cursor.update_cursor(&store, inputs);
    }

    /// What the interface copied this frame goes to the host's clipboard.
    fn sync_clipboard(&mut self) {
        if let Some(text) = self
            .horizon
            .ui
            .as_mut()
            .and_then(pyreal_horizon::runtime::HorizonFrontEnd::take_copied)
        {
            use crate::clipboard::HostClipboard;
            if let Err(e) = self.shared.host_clipboard.set_text(&text) {
                tracing::warn!("clipboard write failed: {e:?}");
            }
        }
    }

    fn copy_text(&mut self, text: &str) -> bool {
        use crate::clipboard::HostClipboard;
        match self.shared.host_clipboard.set_text(text) {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!("clipboard write failed: {e:?}");
                false
            }
        }
    }

    fn compose_ui(&mut self, cx: &mut Cx<'_, H>) {
        self.tell_of_unsaved_keys(cx);
        if let Some(ui) = self.horizon.ui.as_mut() {
            horizon::compose(ui, cx);
            let strips = ui.compose_script_strips(cx);
            self.plugins.immediate.lay_strips(strips);
        }
        self.vision_marks(cx);
        self.plugin_world_marks(cx);
        self.follow_nav_marks(cx);
    }

    /// The interface's overlay, then the host's own controls over the whole window.
    fn draw_ui(
        &mut self,
        present: &mut Self::Present,
    ) -> Result<(), pyreal_client_runtime::present::PresentError> {
        if !self.host_hides_ui {
            if let Some(ui) = self.horizon.ui.as_ref() {
                ui.draw(present)?;
                // The plugins' own drawing over Horizon's windows.
                if !self.plugins.immediate.items.is_empty() {
                    present.draw_overlay(&self.plugins.immediate.items)?;
                }
            }
        }
        // The host's own controls go over its whole window, whatever part of it the game drew in.
        let region = present.inset();
        if region.is_some() {
            present.set_inset(None);
        }
        let drawn = present.draw_overlay(&self.host_overlay);
        if region.is_some() {
            present.set_inset(region);
        }
        drawn
    }

    /// The interface lets go of what it holds; a pointer held for a camera drag is shown again
    /// before the window goes.
    fn cleanup_ui(&mut self, cx: &mut Cx<'_, H>) {
        self.shared.pointer.let_go();
        if let Some(ui) = self.horizon.ui.as_mut() {
            ui.close_popouts(cx);
        }
        self.horizon.ui = None;
    }

    /// Back to the screens before any world: the interface's session state, the plugins' windows
    /// and a held pointer go.
    fn session_ended(&mut self, cx: &mut Cx<'_, H>) {
        self.shared.pointer.let_go();
        self.plugins = plugins::PluginSurface::default();
        if let Some(ui) = self.horizon.ui.as_mut() {
            ui.session_ended(cx);
        }
    }
}

/// One host event: a lifecycle event to the runtime's window procedure (and its messages on to
/// the input manager, which releases every held control on a focus loss); a device event to the
/// interface first, and on to the latches, the window procedure and the input manager only when
/// the interface does not keep it.
///
/// A close request is always honoured, Alt+F4's included.
pub(crate) fn route_host_event<H: Host>(
    cx: &mut Cx<'_, H>,
    shell: &mut ClientShell<H>,
    event: &pyreal_input::host::HostEvent,
    time_ms: u32,
) {
    use pyreal_input::host::HostEvent;
    if let Some(lifecycle) = crate::platform::window::lifecycle(event) {
        // The modifiers' own copies go with the focus, whatever releases the host sent first.
        if matches!(event, HostEvent::Focused(false)) {
            shell.plugins.modifiers = (false, false, false);
            shell.shared.devices.alt_down = false;
            if let Some(ui) = shell.horizon.ui.as_mut() {
                ui.focus_lost();
            }
        }
        cx.window_event(shell, &lifecycle, time_ms);
        if let Some(input) = shell.shared.input.as_mut() {
            for m in pyreal_client_runtime::pump::Pump::map_window_event(&lifecycle) {
                input.on_message(crate::pump::from_window(m, time_ms));
            }
        }
        return;
    }
    if let HostEvent::KeyboardInput { key, pressed, .. } = event {
        if plugins::plugin_hotkey(cx, shell, *key, *pressed) {
            return;
        }
        // The key as the keyboard named it, for a key a plugin asks the player for.
        if *pressed {
            let (ctrl, shift, alt) = shell.plugins.modifiers;
            shell.plugins.keys.last_key = Some((
                u32::try_from(key.virtual_key).unwrap_or(0),
                ctrl,
                shift,
                alt,
            ));
        }
    }
    // The plugins' own windows stand over Horizon's.
    if plugin_immediate::route(cx, shell, event) {
        return;
    }
    // A paste key in a text box reads the clipboard on the keystroke.
    if let HostEvent::KeyboardInput {
        key, pressed: true, ..
    } = event
    {
        if let Some(ui) = shell.horizon.ui.as_mut() {
            if ui.wants_paste(key.virtual_key) {
                use crate::clipboard::HostClipboard;
                let text = shell.shared.host_clipboard.get_text().ok().flatten();
                ui.offer_paste(text);
            }
        }
    }
    let forward = shell
        .horizon
        .ui
        .as_mut()
        .is_none_or(|ui| ui.host_event(event, time_ms).forward);
    if cx.exploring() && explore_event(cx, event, forward) {
        return;
    }
    match event {
        HostEvent::CursorMoved { x, y } => cx.cursor_moved(*x, *y),
        // Either button held over the world turns the camera with the pointer, and both together
        // run forward; letting go ends it wherever the pointer is.
        HostEvent::MouseInput {
            button:
                button
                @ (pyreal_input::keys::MouseButton::Left | pyreal_input::keys::MouseButton::Right),
            pressed,
        } if forward || !*pressed => {
            cx.orbit_button(*button == pyreal_input::keys::MouseButton::Right, *pressed);
        }
        // The middle button over the world locks or frees the run: one edge, since each edge of the
        // run lock turns it over.
        HostEvent::MouseInput {
            button: pyreal_input::keys::MouseButton::Middle,
            pressed: true,
        } if forward => {
            use pyreal_client_runtime::actions::{Action, ActionId};
            const AUTORUN: ActionId = pyreal_client_contract::actions::movement::AUTORUN;
            cx.inject_action(Action::begin(AUTORUN));
        }
        HostEvent::KeyboardInput { key, pressed, .. } if forward => {
            flycam_key(cx, shell, *key, *pressed);
        }
        _ => {}
    }
    if !forward {
        return;
    }
    for m in shell.shared.devices.map_device_event(event, time_ms) {
        cx.window_message(crate::pump::window_message(m), m.time_ms);
        if let Some(input) = shell.shared.input.as_mut() {
            input.on_message(m);
        }
    }
}

/// Explore mode's keys and the wheel's speed steps, taken whole: `true` when the event was one.
fn explore_event<H: Host>(
    cx: &mut Cx<'_, H>,
    event: &pyreal_input::host::HostEvent,
    forward: bool,
) -> bool {
    use pyreal_client_runtime::explore::Key;
    use pyreal_input::host::HostEvent;
    match event {
        HostEvent::KeyboardInput { key, pressed, .. } => {
            let Some(k) = explore_key_of(key.virtual_key) else {
                return false;
            };
            if forward || !*pressed {
                cx.explore_key(k, *pressed);
            }
            true
        }
        HostEvent::MouseWheel { notches } if forward => {
            let k = if *notches > 0.0 {
                Key::Faster
            } else {
                Key::Slower
            };
            if *notches != 0.0 {
                cx.explore_key(k, true);
            }
            true
        }
        _ => false,
    }
}

/// The explore key a virtual key is: WASD or the arrows fly, E or Space rise, Q sinks, plus and
/// minus step the speed, C copies the place and R the report line.
fn explore_key_of(virtual_key: usize) -> Option<pyreal_client_runtime::explore::Key> {
    use pyreal_client_runtime::explore::Key;
    Some(match virtual_key {
        0x57 | 0x26 => Key::Forward,
        0x53 | 0x28 => Key::Back,
        0x41 | 0x25 => Key::Left,
        0x44 | 0x27 => Key::Right,
        0x45 | 0x20 => Key::Up,
        0x51 => Key::Down,
        0xBB | 0x6B => Key::Faster,
        0xBD | 0x6D => Key::Slower,
        0x43 => Key::CopyPlace,
        0x52 => Key::CopyReport,
        _ => return None,
    })
}

/// The residual flycam's two keys. See [`App::flycam_key`](crate::app::App::flycam_key).
pub(crate) fn flycam_key<H: Host>(
    cx: &mut Cx<'_, H>,
    shell: &ClientShell<H>,
    key: pyreal_input::keys::Key,
    down: bool,
) {
    use pyreal_input::keys::Key;
    if shell
        .shared
        .input
        .as_ref()
        .is_some_and(crate::input::InputShell::keyboard_blocked)
    {
        return;
    }
    if key == Key::SPACE {
        cx.flycam_rise(down);
    } else if key == Key::KEY_C {
        cx.flycam_sink(down);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pad with its south button held, whenever it is read.
    struct HeldPad;

    impl crate::gamepad::HostGamepad for HeldPad {
        fn poll(&mut self) -> Option<crate::gamepad::PadState> {
            let mut s = crate::gamepad::PadState::default();
            s.set(pyreal_input::pad::PadButton::South, true);
            Some(s)
        }
    }

    /// A host whose pad is [`HeldPad`], and nothing else under it.
    struct PadHost;

    impl Host for PadHost {
        const BUILD_ID: &'static str = "pad-test";
        type Clipboard = crate::clipboard::NoClipboard;
        fn open_platform(
            cfg: &pyreal_client_runtime::config::Config,
            events: crate::platform::window::WindowEvents,
        ) -> Result<pyreal_client_runtime::app::Platform, pyreal_client_runtime::app::StartupError>
        {
            crate::platform::host::NullHost::open_platform(cfg, events)
        }
        fn local_utc_offset_secs(_: i64) -> i32 {
            0
        }
        fn launch_uri(_: &str) -> i32 {
            0
        }
        fn install_default_output() {}
        fn clipboard() -> Self::Clipboard {
            crate::clipboard::NoClipboard
        }
        fn cursor_images(window: Option<isize>) -> Box<dyn crate::cursor::CursorImages> {
            crate::platform::host::NullHost::cursor_images(window)
        }
        fn gamepad() -> Box<dyn crate::gamepad::HostGamepad> {
            Box::new(HeldPad)
        }
    }

    /// A journal that can't be read is kept as `.bad`; no file yet is an empty journal.
    #[test]
    fn a_journal_that_cannot_be_read_is_kept_before_a_save_replaces_it() {
        let dir =
            std::env::temp_dir().join(format!("pyreal-unread-journal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the test's folder");
        let (path, bad) = (dir.join("journal.txt"), dir.join("journal.txt.bad"));
        assert_eq!(read_journal(&path), (false, Ok(Vec::new())));
        assert!(!bad.exists());
        for (bytes, opened) in [(&b"torn page"[..], true), (&b"<NEWP>\n\xFF\xFE"[..], false)] {
            std::fs::write(&path, bytes).expect("a damaged journal");
            assert_eq!(read_journal(&path), (opened, Err(())));
            assert_eq!(std::fs::read(&bad).expect("the copy"), bytes);
        }
        std::fs::remove_dir_all(&dir).expect("remove the test's folder");
    }

    /// A front end on a window reads the host's pad; one with no window, as a headless run has,
    /// reads none, so the pads plugged into the machine never reach a run nobody plays.
    #[test]
    fn a_front_end_reads_the_hosts_pad_on_a_window_and_none_without_one() {
        let mut windowed = ClientShell::<PadHost>::new(Some(1));
        let held = windowed.shared.gamepad.poll().expect("the host's pad");
        assert!(held.held(pyreal_input::pad::PadButton::South));
        let mut headless = ClientShell::<PadHost>::new(None);
        assert_eq!(headless.shared.gamepad.poll(), None);
    }
}

#[cfg(test)]
#[path = "../tests/horizon_tests.rs"]
mod horizon_tests;

#[cfg(test)]
#[path = "../tests/patch_reread_tests.rs"]
mod patch_reread_tests;

#[cfg(test)]
#[path = "../tests/pointer_hold_tests.rs"]
mod pointer_hold_tests;

#[cfg(test)]
#[path = "../tests/report_command_tests.rs"]
mod report_command_tests;

#[cfg(test)]
#[path = "../tests/plugin_tests.rs"]
mod plugin_tests;
