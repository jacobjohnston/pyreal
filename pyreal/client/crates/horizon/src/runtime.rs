//! The Horizon front end: everything the shared runtime's frame hands the Horizon interface, and the
//! state it keeps across frames. It reaches the game through the front-end context alone: it
//! reads the model, and asks for everything it wants done.
//!
//! The client's shell owns the device input and the window; it hands each raw event to
//! [`HorizonFrontEnd::host_event`] first, which keeps what lands on the interface (presses over a
//! window, keys while a text box has the keyboard) and says whether the rest goes on to the input
//! manager. The actions the input manager makes reach [`HorizonFrontEnd::frame`], which keeps the ones
//! the interface answers itself (the shortcut and window keys, logging out) and the mouse actions
//! that began over the world, and gives the rest back.

use crate::art::AcArt as _;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use pyreal_client_contract::requests::Outbox;
use pyreal_client_contract::view::GameView;
use pyreal_client_contract::UiRequest;
use pyreal_client_runtime::interaction::UiMouseEvent;
use pyreal_client_runtime::perf_parts::{self, Part};
use pyreal_client_runtime::present::Presentation as _;
use pyreal_client_runtime::shell::{Shell, UiNotices};
use pyreal_input::host::HostEvent;
use pyreal_input::keys::MouseButton;
use pyreal_primitives::{LocalTime, ObjectId};

use crate::art::Art;
use crate::dialogs::{HorizonDialogs, Presenter};
use crate::draw::{DrawList, Overlay};
use crate::options::HorizonOptions;
use crate::state::Projections;
use crate::ui::input::InputFrame;
use crate::ui::HorizonUi;

/// The game's pages a plugin may open (`retail_ui.open`), by the Horizon window each is.
const RETAIL_PAGES: &[(&str, crate::ui::panels::WindowId)] = &[
    ("inventory", crate::ui::panels::WindowId::Inventory),
    ("character", crate::ui::panels::WindowId::Character),
    ("map", crate::ui::panels::WindowId::Map),
    ("social", crate::ui::panels::WindowId::Social),
    ("quests", crate::ui::panels::WindowId::Journal),
    ("options", crate::ui::panels::WindowId::Options),
];

mod pad_mode;
#[cfg(feature = "tablet")]
mod touch_mode;
#[cfg(feature = "tablet")]
pub use touch_mode::{REACH as THUMB_REACH, STICK_SIDE};
mod popouts;
pub use popouts::SCRIPT_PANES;

/// The front-end context the shared runtime hands the Horizon interface at each step.
pub type Cx<'a, S> = pyreal_client_runtime::ui_context::UiContext<'a, S>;

/// The string table the panels' messages are words of.
const PANEL_STRING_TABLE: u32 = 0x2300_0001;

/// The string table the disconnection notices are words of.
const DISCONNECT_TABLE: u32 = pyreal_client_contract::disconnect::STRING_TABLE_ENUM;

/// The input manager's mouse actions: the wheel (5, 6), the buttons (7 left, 8 right, 9 middle),
/// the double-clicks (10 to 12) and the taps (13 to 15).
const MOUSE_ACTIONS: std::ops::RangeInclusive<u32> = 5..=15;
/// The left and right buttons' clicks on the world (`SelectLeft`, `SelectRight`).
const SELECT_LEFT: u32 = 7;
const SELECT_RIGHT: u32 = 8;
/// The left and right buttons' double-clicks on the world, which use what is under the pointer.
const DOUBLE_CLICKS: std::ops::RangeInclusive<u32> = 10..=11;

/// The player's own input since the shell last read it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlayerInput {
    /// Any key or button.
    pub pressed: bool,
    /// A click on the world, not a drag that turns the camera.
    pub world_click: bool,
    /// A deed in the game: an attack, a cast, a use or a target chosen, by a key, a double-click on
    /// the world or a window. Presses on the interface and keys typed in a text box are not.
    pub deed: bool,
}

/// Whether the action `a` is the player acting in the game (an attack, a cast, a use, a target).
fn player_deed(a: u32) -> bool {
    pyreal_client_runtime::actions::is_deed(pyreal_client_runtime::actions::ActionId(a))
}

/// What a mouse action `a` over the world says of the player: a button let go that ended no drag
/// (`dragged`, left and right) is a click there, and a double-click uses what is under it.
fn world_mouse(a: u32, start: bool, dragged: [bool; 2]) -> PlayerInput {
    PlayerInput {
        pressed: false,
        world_click: !start
            && ((a == SELECT_LEFT && !dragged[0]) || (a == SELECT_RIGHT && !dragged[1])),
        deed: start && DOUBLE_CLICKS.contains(&a),
    }
}

/// Whether the interface's `request` is the player acting in the game, rather than looking at a
/// window or tidying the pack.
fn is_deed(request: &UiRequest) -> bool {
    use pyreal_client_contract::view::{DropTarget, InventoryIntent, ItemRunKind};
    match request {
        UiRequest::Select(id) => id.0 != 0,
        UiRequest::DragDrop { target, .. } => matches!(
            target,
            DropTarget::World
                | DropTarget::Object(_)
                | DropTarget::EquipCanvas
                | DropTarget::EquipLocation { .. }
        ),
        UiRequest::Inventory(i) => matches!(
            i,
            InventoryIntent::Wield { .. }
                | InventoryIntent::Drop { .. }
                | InventoryIntent::Give { .. }
        ),
        UiRequest::Use(_)
        | UiRequest::ExecuteTargetItem(_)
        | UiRequest::UseOn { .. }
        | UiRequest::LootAll(_)
        | UiRequest::ItemRun {
            kind: ItemRunKind::Deposit,
            ..
        }
        | UiRequest::CastSpell { .. }
        | UiRequest::PutInWorld(_)
        | UiRequest::GiveTo { .. }
        | UiRequest::CombatSetAttackHeight { .. }
        | UiRequest::CombatEndAttack { .. }
        | UiRequest::ToggleCombatMode => true,
        _ => false,
    }
}

/// The Horizon interface's receivers for what the HUD model offers: every line goes to the chat, where
/// the log window takes the game's floating feedback out for itself, and the abuse log's answer
/// is kept for the report form.
#[derive(Debug, Default)]
pub struct HorizonHudPanels {
    pub abuse: Option<u32>,
}

impl pyreal_client_runtime::hud::HudPanels for HorizonHudPanels {
    fn spew_offer(
        &mut self,
        _ty: u8,
        _body: &str,
        _feedback: pyreal_client_contract::feedback::Feedback,
    ) -> bool {
        false
    }
    fn spew_trace(&self) -> (bool, usize, u64) {
        (false, 0, 0)
    }
    fn spew_clear_pending(&mut self) {}
    fn abuse_response(&mut self, code: u32) {
        self.abuse = Some(code);
    }
}

/// What became of one raw window event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Routed {
    /// It goes on to the input manager and the world.
    pub forward: bool,
}

/// How much further back than the other interfaces' the doll's camera stands.
const DOLL_DISTANCE: f32 = 1.15;
/// How much higher the doll's camera stands, in metres, so the figure sits in the middle of its
/// column rather than towards the top.
const DOLL_RAISE: f32 = 0.12;
/// How much higher the doll's camera stands in the Character window, in metres: lower than on
/// character select, so the figure stands higher in its frame, the feet clear of its foot.
const WINDOW_DOLL_RAISE: f32 = -0.03;

/// The creation preview's vertical field of view, in radians: a figure of two metres fills it
/// from the shared creation camera's distance.
const CREATION_FOV: f32 = 0.75;
/// How much further back than the shared creation camera the model is seen from.
const CREATION_DISTANCE: f32 = 1.45;
/// How much further back than the shared face camera the close camera stands, so the shoulders
/// show with the face.
const CREATION_FACE_DISTANCE: f32 = 2.6;

/// How often the link is timed, in seconds.
const PING_SECONDS: f64 = 10.0;

/// The Horizon front end.
#[derive(Debug)]
pub struct HorizonFrontEnd {
    pub ui: HorizonUi,
    pub frame_input: InputFrame,
    /// An item to put in the player's hand at the next frame, as though picked up from its tile.
    carry_asked: Option<pyreal_primitives::ObjectId>,
    list: DrawList,
    overlay: Overlay,
    /// The requests no step of the interface took, for the runtime's own owners.
    pub outbox: Outbox,
    last_time: Option<f64>,
    /// When the previews last moved, in the runtime's seconds.
    preview_clock: Option<f64>,
    /// What the player did to the scripts' windows out of the game's, by the window's number.
    script_pane_events: Vec<(u32, pyreal_client_contract::window::PopoutEvent)>,
    /// Whether each pointer button went down over the world, so its release goes there too.
    world_press: [bool; 2],
    /// Where each drop on the world waiting in the outbox was let go, in order.
    drops_at: std::collections::VecDeque<(f32, f32)>,
    /// The player's input since [`Self::take_player_input`] last read it.
    player_input: PlayerInput,
    /// Whether each pointer button's last release ended a drag, as the front end says.
    release_dragged: [bool; 2],
    /// Enter is held: the keyboard's repeats of it are no new presses.
    enter_down: bool,
    /// The Admin window's teleport over the world: the pointer's window pixel, and a left or right
    /// click on the world since the last frame.
    tele_pointer: (i32, i32),
    tele_clicks: (bool, bool),
    /// The game's string tables, read as they are needed.
    strings: crate::strings::Strings,
    /// The game's questions and messages on screen.
    pub dialogs: HorizonDialogs,
    /// The plugin host's question on screen, and the player's answer to it not yet taken.
    host_question: Option<pyreal_client_runtime::dialogs::HostQuestion>,
    host_reply: Option<pyreal_client_runtime::dialogs::HostReply>,
    /// The object the examine window shows, and the last examine request seen.
    examining: Option<ObjectId>,
    examine_serial: u64,
    /// The game asked for the examine window to close.
    examine_close: bool,
    /// Whether the examine window is on screen.
    examine_open: bool,
    /// The chest or corpse open on the ground.
    ground: Option<ObjectId>,
    /// The game asked for the vendor's buying tab.
    shop_buying: bool,
    /// The spell the spellbook shows the details of.
    spell_detail: Option<u32>,
    /// The spell the spell information window shows.
    spell_identify: Option<u32>,
    /// The objects whose appraisals the interface watches, and each one's last read.
    appraisal_watch: Vec<ObjectId>,
    appraised: BTreeMap<ObjectId, crate::ui::appraisals::Appraised>,
    /// `@clear` was asked for since the last frame.
    chat_cleared: bool,
    /// The link: when the last ping went, how many answers had come by then, and the last
    /// round trip.
    ping_sent: Option<(f64, u64)>,
    ping_ms: Option<f64>,
    /// When the last ping went.
    ping_last: Option<f64>,
    /// The book opening the player closed or walked away from, which stays closed.
    book_closed: Option<u64>,
    /// The power bar: the mode it was begun in, its level, and whether it is up.
    power_mode: pyreal_client_contract::powerbar::PowerBarMode,
    power_level: f32,
    power_up: bool,
    /// The data update's progress, followed across frames.
    patch: crate::state::PatchProgress,
    /// Chat lines that arrived while the player was entering the world, before the game screen
    /// was up to show them.
    early_chat: Vec<pyreal_client_contract::chat::interface::ChatMessage>,
    /// The world's policy, as its world entry published it: which of the client's own features
    /// it turns off.
    world_policy: Arc<pyreal_plugin_api::WorldPolicy>,
    policy_origin: Arc<pyreal_plugin_api::PolicyOrigin>,
    /// The trip the interface asked for, as the travel has told it.
    travel: crate::ui::travel::TravelState,
    /// The selection the ring lies under, kept from the frame, and the time it was kept at.
    ring_target: Option<(ObjectId, crate::ui::game::Relation)>,
    /// The selection is marked in the world, by the player's Selection Highlight.
    selection_marked: bool,
    ring_time: f64,
    /// What the selection asks the server about what is selected, as every interface asks.
    selection_asks: pyreal_client_runtime::ui_context::SelectionAsks,
    /// Whether the ring's picture is uploaded.
    ring_uploaded: bool,
    /// Whether the art gives the ring an inner layer, which turns against the outer one.
    ring_inner: bool,
    /// Whether the game screen was up last frame, for its entry and exit edges.
    was_gameplay: Option<bool>,
    /// Where the objects whose names may show are on screen, as the shell projected them.
    pub projections: Projections,
    /// Where each object's own origin stands on screen, raised to its middle: the point names
    /// and the selection marker centre on, which does not swing as the object turns.
    pub origins: std::collections::BTreeMap<ObjectId, (i32, i32)>,
    /// Where the point over each object's body that its name stands on is on screen.
    pub tops: crate::state::Tops,
    /// The rings the radar draws, metres out ([`Self::radar_rings`]).
    radar_rings: &'static [f32],
    /// The objects the shell is asked to project for the next frame.
    pub wanted_projections: Vec<ObjectId>,
    /// The objects the last world draw could see, as the shell reports them: `None` before a
    /// draw.
    pub in_sight: Option<std::collections::BTreeSet<ObjectId>>,
    /// The interface's settings file.
    settings_path: Option<PathBuf>,
    /// When the player last zoomed the camera, until its distance is saved.
    zoomed_at: Option<f64>,
    /// The runtime placed the portal space this frame: the swirl is drawn under everything.
    pub portal: bool,
    /// The key bindings as the input manager holds them, which the shell keeps up to date.
    pub keys: Option<crate::ui::game::KeyBindingsView>,
    /// What the key bindings page asked of the input manager, for the shell to carry out.
    pub key_requests: Vec<crate::ui::game::KeyRequest>,
    /// The abuse log's last answer, by its code, until it is put in words.
    abuse_code: Option<u32>,
    /// The abuse log's last answer, in the game's words.
    abuse_answer: Option<String>,
    /// What the creation model in its preview space was dressed from, and how it is turned.
    creation_built: Option<(
        pyreal_primitives::DataId,
        pyreal_animation::parts::ObjDesc,
        u32,
    )>,
    /// The palette sets the creation model is coloured from, read once each.
    creation_palettes: pyreal_scene::preview::PaletteSetCache,
    /// What the paper doll was dressed from: the player's setup and look.
    doll_built: Option<(pyreal_primitives::DataId, pyreal_animation::parts::ObjDesc)>,
    /// How each character looked when it last stood in the world, for character select.
    looks: crate::looks::Looks,
    /// The look of the character selected on character select, when one is remembered.
    lobby_look: Option<crate::looks::Look>,
    /// The mule's body as the Forms view's preview space was last built.
    mule_built: Option<crate::looks::Look>,
    /// How far that body reaches, which its view is framed from.
    mule_reach: Option<pyreal_client_contract::overlay::PreviewReach>,
    /// What went wrong, for the shell to log.
    pub errors: Vec<String>,
    /// The chat windows' titles the game has set, by window id.
    chat_titles: std::collections::BTreeMap<u32, String>,
    /// The destinations' labels and the floating windows' first titles, in the game's words.
    chat_words: Option<(Vec<String>, Vec<Option<String>>)>,
    /// Which talk-focus destinations could be picked as of the last frame, for the notices that
    /// switch one off.
    focus_enabled: [bool; 14],
    /// Gamepad mode's state.
    pub pad_mode: pad_mode::PadMode,
    /// The fingers on a touch screen.
    #[cfg(feature = "tablet")]
    touch_mode: touch_mode::TouchMode,
    /// The creation tables the shell last handed over, kept across a session's end.
    chargen: Option<std::rc::Rc<pyreal_ui_logic::chargen::CharGenTables>>,
}

/// Seconds after the camera was last zoomed before its distance is saved.
const ZOOM_SAVED_AFTER: f64 = 1.0;

impl HorizonFrontEnd {
    /// The front end over `art`, started with `options`; its settings are saved to
    /// `settings_path` when it has one.
    #[must_use]
    pub fn new(art: Arc<Art>, options: HorizonOptions, settings_path: Option<PathBuf>) -> Self {
        let looks = crate::looks::Looks::load(
            settings_path
                .as_ref()
                .and_then(|p| p.parent())
                .map(|d| d.join(crate::looks::FILE_NAME)),
        );
        Self {
            ui: HorizonUi::new(art, options),
            frame_input: InputFrame::default(),
            list: DrawList::default(),
            overlay: Overlay::default(),
            outbox: Outbox::owned(),
            last_time: None,
            preview_clock: None,
            script_pane_events: Vec::new(),
            world_press: [false; 2],
            drops_at: std::collections::VecDeque::new(),
            player_input: PlayerInput::default(),
            release_dragged: [false; 2],
            enter_down: false,
            tele_pointer: (0, 0),
            tele_clicks: (false, false),
            strings: crate::strings::Strings::default(),
            dialogs: HorizonDialogs::default(),
            host_question: None,
            host_reply: None,
            examining: None,
            examine_serial: 0,
            examine_close: false,
            examine_open: false,
            ground: None,
            shop_buying: false,
            spell_detail: None,
            spell_identify: None,
            appraisal_watch: Vec::new(),
            appraised: BTreeMap::new(),
            chat_cleared: false,
            ping_sent: None,
            ping_ms: None,
            ping_last: None,
            book_closed: None,
            power_mode: pyreal_client_contract::powerbar::PowerBarMode::Undef,
            power_level: 0.0,
            power_up: false,
            early_chat: Vec::new(),
            world_policy: Arc::default(),
            policy_origin: Arc::default(),
            travel: crate::ui::travel::TravelState::default(),
            patch: crate::state::PatchProgress::default(),
            ring_target: None,
            selection_marked: true,
            ring_time: 0.0,
            selection_asks: Default::default(),
            ring_uploaded: false,
            ring_inner: false,
            was_gameplay: None,
            projections: Projections::new(),
            origins: std::collections::BTreeMap::new(),
            tops: crate::state::Tops::new(),
            radar_rings: &[],
            wanted_projections: Vec::new(),
            in_sight: None,
            settings_path,
            zoomed_at: None,
            portal: false,
            creation_built: None,
            creation_palettes: pyreal_scene::preview::PaletteSetCache::default(),
            doll_built: None,
            looks,
            lobby_look: None,
            mule_built: None,
            mule_reach: None,
            keys: None,
            key_requests: Vec::new(),
            abuse_code: None,
            abuse_answer: None,
            errors: Vec::new(),
            chat_titles: std::collections::BTreeMap::new(),
            chat_words: None,
            focus_enabled: [true; 14],
            pad_mode: pad_mode::PadMode::default(),
            #[cfg(feature = "tablet")]
            touch_mode: touch_mode::TouchMode::default(),
            chargen: None,
            carry_asked: None,
        }
    }

    /// Bring the interface up: the game's own data for its icons and words, and the option rows
    /// System Configuration lists.
    pub fn start<S: Shell>(&mut self, cx: &mut Cx<'_, S>) {
        let store = Arc::clone(cx.store());
        self.ui.art.set_ac_store(Arc::clone(&store));
        self.ui.hud.settings_dir = cx
            .config()
            .preferences_file
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .map(std::path::Path::to_path_buf);
        self.ui
            .hud
            .log
            .settings_dir
            .clone_from(&self.ui.hud.settings_dir);
        self.ui
            .windows
            .options_page
            .settings_dir
            .clone_from(&self.ui.hud.settings_dir);
        // The hotkeys are the PC's, kept beside the interface's settings.
        let hotkeys = self
            .ui
            .hud
            .settings_dir
            .as_ref()
            .map(|d| d.join(crate::ui::hotkeys::FILE_NAME));
        self.ui.windows.hotkeys.load(hotkeys);
        self.ui.hud.log_out_text = self.strings.text(
            &store,
            pyreal_ui_logic::panels::logout::STRING_TABLE_ENUM,
            pyreal_ui_logic::panels::logout::END_SESSION_CONFIRM,
        );
        self.reread_option_rows(cx);
    }

    /// The session ended in process: the interface as it came up, before any world, with the
    /// player's settings, their remembered looks, the screens before the world and the map's world
    /// kept.
    pub fn session_ended<S: Shell>(&mut self, cx: &mut Cx<'_, S>) {
        let art = Arc::clone(&self.ui.art);
        let options = self.ui.options.clone();
        let front_door = self.ui.front_door.take();
        let keys = self.keys.take();
        let pad_mode = std::mem::take(&mut self.pad_mode);
        let chargen = self.chargen.take();
        let map_world = std::mem::take(&mut self.ui.windows.map_view.world);
        *self = Self::new(art, options, self.settings_path.take());
        self.ui.windows.map_view.world = map_world;
        self.ui.front_door = front_door;
        self.keys = keys;
        self.pad_mode = pad_mode;
        // The shell hands the tables over again only when the files reopen.
        self.set_chargen_tables(chargen);
        self.start(cx);
    }

    /// The option rows System Configuration lists, read again from the store and the data.
    pub fn reread_option_rows<S: Shell>(&mut self, cx: &mut Cx<'_, S>) {
        let store = Arc::clone(cx.store());
        self.ui.windows.options = crate::state::option_rows(&store, &mut self.strings);
        self.ui.windows.character_options =
            crate::state::character_options(&store, &mut self.strings);
    }

    /// Read the data files again, as a data patch left them.
    pub fn reread_files<S: Shell>(&mut self, cx: &mut Cx<'_, S>) {
        self.strings = crate::strings::Strings::default();
        self.chat_words = None;
        let art = Arc::new(self.ui.art.reopened());
        art.set_ac_store(Arc::clone(cx.store()));
        self.set_art(cx, art);
        self.reread_option_rows(cx);
    }

    /// Draw in the colour scheme the settings name, when the art is in another: before the
    /// frame is drawn, so no frame mixes the two.
    fn follow_colour_scheme<S: Shell>(&mut self, cx: &mut Cx<'_, S>) {
        let chosen = self.ui.options.colour_scheme;
        let scheme = chosen.scheme();
        if self.ui.art.scheme() != scheme.as_ref() {
            let art = Arc::new(self.ui.art.with_scheme(scheme));
            self.set_art(cx, art);
            self.ui.colours = chosen.colours();
        }
    }

    /// Draw from `art` from now on, letting go of every picture drawn from the old.
    pub fn set_art<S: Shell>(&mut self, cx: &mut Cx<'_, S>, art: Arc<Art>) {
        self.overlay.release(cx.present_mut());
        // This frame's list names the old art's pictures: none of it is drawn from the new art.
        self.list.clear();
        for pane in self.ui.panes.by_id.values_mut() {
            pane.list.clear();
        }
        self.ui.art = art;
    }

    /// Whether the game screen is up.
    #[must_use]
    pub fn in_gameplay(&self) -> bool {
        self.ui.screen == crate::ui::Screen::Game
    }

    /// Whether explore mode's screen is up.
    #[must_use]
    pub fn exploring(&self) -> bool {
        self.ui.screen == crate::ui::Screen::Explore
    }

    /// Whether the examine window is on screen.
    #[must_use]
    pub fn examine_panel_open(&self) -> bool {
        self.examine_open
    }

    /// The game asks for the examine window to close.
    pub fn close_examine_panel(&mut self) {
        self.examine_close = true;
    }

    /// A typed `@way`, carried out on the waypoint the interface keeps; the line to print.
    pub fn waypoint_command(
        &mut self,
        command: pyreal_client_model::cmd::waypoint::WaypointCommand,
    ) -> String {
        use pyreal_client_model::cmd::waypoint::WaypointCommand;
        match command {
            WaypointCommand::Travel(to) => self.ui.windows.travel_command(&to),
            other => self.ui.windows.waypoints.command(other),
        }
    }

    /// A typed `@sense`, carried out on the interface's Sense list; the line to print.
    pub fn sense_command(&mut self, name: &str) -> String {
        let refusal =
            crate::ui::game::feature_refusal(&self.world_policy, crate::ui::sense::FEATURE);
        let dir = self.ui.hud.settings_dir.clone();
        self.ui.windows.sense.load(dir.as_deref());
        let now = self.ui.time;
        self.ui.windows.sense_command(name, refusal, now)
    }

    /// The game asks for the vendor's buying tab.
    pub fn open_vendor_buying(&mut self) {
        self.shop_buying = true;
    }

    /// `@clear`: the log empties.
    pub fn clear_chat(&mut self) {
        self.chat_cleared = true;
    }

    /// The abuse log's answer to a report, by its code.
    pub fn abuse_response(&mut self, code: u32) {
        self.abuse_code = Some(code);
    }

    /// Whether the key bindings page is waiting for a key: every key and button then goes on to
    /// the input manager, which hands it to the page.
    #[must_use]
    pub fn capturing_key(&self) -> bool {
        self.keys.as_ref().is_some_and(|k| k.capture.is_some())
    }

    /// Whether the key going down now (a virtual key) pastes into the text being edited:
    /// Control-V or Shift-Insert while a text box has the keyboard. The host then reads its
    /// clipboard and offers the text with [`Self::offer_paste`].
    #[must_use]
    pub fn wants_paste(&self, virtual_key: usize) -> bool {
        let f = &self.frame_input;
        self.ui.typing() && ((virtual_key == 0x56 && f.ctrl) || (virtual_key == 0x2D && f.shift))
    }

    /// The window lost the focus: Control, Shift and Alt are no longer held as far as it can tell.
    pub fn focus_lost(&mut self) {
        let f = &mut self.frame_input;
        (f.ctrl, f.shift, f.alt) = (false, false, false);
        // No key-ups come for the keys still down.
        self.ui.windows.hotkeys.tracker.reset();
    }

    /// The clipboard's text, for this frame's paste key.
    pub fn offer_paste(&mut self, text: Option<String>) {
        match self.ui.panes.typing_pane() {
            Some(pane) => pane.input.paste = text,
            None => self.frame_input.paste = text,
        }
    }

    /// Text copied or cut since the last call, for the host's clipboard.
    pub fn take_copied(&mut self) -> Option<String> {
        self.frame_input
            .copied
            .take()
            .or_else(|| self.ui.panes.take_copied())
    }

    /// The destinations' labels and the floating chat windows' first titles, as the game's
    /// caption strings word them, read once.
    fn chat_words<S: Shell>(&mut self, cx: &Cx<'_, S>) -> &(Vec<String>, Vec<Option<String>>) {
        const MENU: [&str; 14] = [
            "",
            "ID_Chat_ChatTargetMenu",
            "ID_Chat_ChatTargetMenuSelected",
            "ID_Chat_ChatTargetMenuFellows",
            "ID_Chat_ChatTargetMenuPatron",
            "ID_Chat_ChatTargetMenuMonarch",
            "ID_Chat_ChatTargetMenuVassals",
            "ID_Chat_ChatTargetMenuAllegiance",
            "ID_Chat_ChatTargetMenuGeneral",
            "ID_Chat_ChatTargetMenuTrade",
            "ID_Chat_ChatTargetMenuLFG",
            "ID_Chat_ChatTargetMenuRoleplay",
            "ID_Chat_ChatTargetMenuSociety",
            "ID_Chat_ChatTargetMenuOlthoi",
        ];
        if self.chat_words.is_none() {
            let store = std::sync::Arc::clone(cx.store());
            let mut word = |token: &str| {
                (!token.is_empty())
                    .then(|| self.strings.fill(&store, PANEL_STRING_TABLE, token, &[]))
                    .flatten()
            };
            let labels = MENU.iter().map(|t| word(t).unwrap_or_default()).collect();
            let titles = std::iter::once(None)
                .chain((1..=4).map(|n| word(&format!("ID_Chat_Chat{n}_DefaultTitle"))))
                .collect();
            self.chat_words = Some((labels, titles));
        }
        self.chat_words.get_or_insert_with(Default::default)
    }

    /// One talk-focus notice, a destination switched on or off: true when the destination the
    /// player has is the one switched off, and talk falls back to All, as the shared rule says.
    pub fn talk_focus_notice(
        &mut self,
        focus: pyreal_client_model::chat::TalkFocus,
        notice: pyreal_client_model::chat::TalkFocusNotice,
    ) -> bool {
        let row = notice.focus as usize;
        let previous = self.focus_enabled.get(row).copied().unwrap_or(false);
        let (enabled, fall_back) = pyreal_client_contract::chat::mainchat::focus_enable_transition(
            previous,
            focus as u32,
            notice.focus as u32,
            notice.enabled,
            notice.is_olthoi,
        );
        if let Some(slot) = self.focus_enabled.get_mut(row) {
            *slot = enabled;
        }
        fall_back
    }

    /// The magic notices, for the spellbook.
    pub fn emit_magic_notices(&mut self, notices: Vec<pyreal_client_contract::view::MagicNotice>) {
        self.ui.magic_notices.extend(notices);
    }

    /// Whether the player is in the air, for the log-out question.
    pub fn before_ui_input(&mut self, player_airborne: bool) {
        self.ui.airborne = player_airborne;
    }

    /// The power bar's charge as the HUD draws it, while it is up.
    #[must_use]
    pub fn power(&self) -> Option<f32> {
        self.power_up.then_some(self.power_level)
    }

    /// The power bar's notices, in the order the game raised them: begun in a mode, levels for
    /// that mode, and finished in it.
    pub fn deliver_power_bar_notices(
        &mut self,
        notices: Vec<pyreal_client_model::combat::PowerBarNotice>,
    ) {
        use pyreal_client_model::combat::PowerBarNotice as N;
        for n in notices {
            match n {
                N::Begin { mode, .. } => {
                    self.power_mode = mode;
                    self.power_level = 0.0;
                    self.power_up = true;
                }
                // The attack's bar is never begun or finished: its levels alone fill it, and a
                // zero empties it.
                N::SetLevel {
                    mode: mode @ pyreal_client_contract::powerbar::PowerBarMode::Combat,
                    level,
                } => {
                    self.power_mode = mode;
                    self.power_level = level.clamp(0.0, 1.0);
                    self.power_up = level > 0.0;
                }
                N::SetLevel { mode, level } if mode == self.power_mode => {
                    self.power_level = level.clamp(0.0, 1.0);
                }
                N::Finish { mode } if mode == self.power_mode => self.power_up = false,
                N::SetLevel { .. } | N::Finish { .. } => {}
            }
        }
    }

    /// The game's questions: shown, and answered as the dialog service's rules say.
    pub fn service_dialogs<S: Shell>(&mut self, cx: &mut Cx<'_, S>, now: LocalTime) {
        let store = Arc::clone(cx.store());
        let strings = &mut self.strings;
        let mut panel = |token: &str, name: &str| {
            strings
                .fill(&store, PANEL_STRING_TABLE, token, &[("PLAYER", name)])
                .unwrap_or_else(|| name.to_owned())
        };
        let mut presenter = Presenter {
            dialogs: &mut self.dialogs,
            accepting: self.ui.screen == crate::ui::Screen::Game,
            panel: &mut panel,
        };
        cx.service_dialogs(Some(&mut presenter), now);
        for request in self.dialogs.delivered.drain(..) {
            // A house payment question's answer is the housing window's to act on.
            if let UiRequest::HousePaymentConfirmationAnswer { rent, confirmed } = request {
                self.ui.windows.world.answers.push((rent, confirmed));
            } else {
                self.outbox.emit(request);
            }
        }
    }

    /// The character-creation tables the barber's appearance rules read.
    pub fn set_chargen_tables(
        &mut self,
        tables: Option<std::rc::Rc<pyreal_ui_logic::chargen::CharGenTables>>,
    ) {
        self.ui.pregame.creation_source = tables.as_ref().map(|t| {
            (
                std::rc::Rc::clone(&t.world),
                std::rc::Rc::new(t.texts.clone()),
            )
        });
        if let Some(tables) = &tables {
            self.ui
                .windows
                .world
                .barber
                .set_tables(std::rc::Rc::clone(tables));
        }
        self.chargen = tables;
    }

    /// One raw window event, a device event (lifecycle events are the shell's): the interface
    /// keeps presses over it and keys while a text box has the keyboard, and says whether the rest
    /// goes on.
    pub fn host_event(&mut self, event: &HostEvent, time_ms: u32) -> Routed {
        self.pad_mode.note_event(event);
        // While the HUD is being laid out the pointer, the wheel and the keys are the layout's:
        // nothing goes on to the game but a release, so nothing stays held.
        let laying_out = self.ui.windows.is_open(crate::ui::panels::WindowId::Layout);
        // A key a hotkey takes, or the hotkeys editor's capture, goes nowhere else: neither to
        // the game's key map nor to the interface. The key bindings page's capture comes first.
        // Hotkeys are RynthSuite's, so none fires while Enable RynthSuite is off.
        if let HostEvent::KeyboardInput { key, pressed, .. } = event {
            if !self.capturing_key() {
                let may_fire = !laying_out && self.ui.options.rynthsuite;
                let f = &self.frame_input;
                let mods = crate::ui::hotkeys::Mods::held(f.ctrl, f.alt, f.shift);
                let typing = self.ui.text_focus || self.ui.panes.typing();
                let in_world = self.in_gameplay();
                if self.ui.windows.hotkeys.key(
                    key.virtual_key,
                    key.scan_code,
                    *pressed,
                    mods,
                    in_world,
                    typing,
                    may_fire,
                ) {
                    self.player_input.pressed = true;
                    return Routed { forward: false };
                }
            }
        }
        // A held Enter's repeats neither send the line it opened nor open it again.
        if let HostEvent::KeyboardInput { key, pressed, .. } = event {
            if key.virtual_key == crate::ui::input::vk::ENTER && !self.frame_input.alt {
                let repeat = *pressed && self.enter_down;
                self.enter_down = *pressed;
                if repeat {
                    return Routed { forward: false };
                }
            }
        }
        // A key typed in a popped-out window is that window's while a text box of it has the
        // keyboard, its step list's own keys while the list has it, and Escape is always its own;
        // the key bindings page takes any key.
        let mut pane = match event {
            HostEvent::KeyboardInput { key, .. } if !laying_out && !self.capturing_key() => self
                .ui
                .panes
                .takes_key(key.virtual_key, self.frame_input.ctrl),
            _ => None,
        };
        // Low-Power's card takes the presses, the wheel and the keys: nothing reaches the hidden
        // game but a release.
        let card = self.ui.low_power.showing;
        let f = &mut self.frame_input;
        let mut forward = true;
        match event {
            HostEvent::CursorMoved { x, y } => {
                #[allow(clippy::cast_possible_truncation)]
                {
                    f.mouse = (*x as f32, *y as f32);
                }
            }
            HostEvent::MouseInput { button, pressed } => {
                let i = match button {
                    MouseButton::Left => Some(0),
                    MouseButton::Right => Some(1),
                    MouseButton::Middle => Some(2),
                    _ => None,
                };
                if let Some(i) = i {
                    f.down[i] = *pressed;
                    if *pressed && i == 0 {
                        f.note_left_press(time_ms);
                    }
                    if *pressed {
                        f.pressed[i] = true;
                    } else {
                        f.released[i] = true;
                    }
                    // A press over the interface stays with it; a release goes wherever its press
                    // went.
                    if i < 2 {
                        if *pressed {
                            self.world_press[i] = !self.ui.pointer_over_ui && !laying_out && !card;
                            self.player_input.pressed = true;
                        }
                        forward = self.world_press[i];
                    }
                }
            }
            HostEvent::MouseWheel { notches } => {
                f.wheel += notches;
                // Over the world it goes on to the key map, which binds it to the camera's zoom;
                // over a window it scrolls that window.
                forward = !self.ui.pointer_over_ui && !laying_out && !card;
            }
            HostEvent::ModifiersChanged { alt } => f.alt = *alt,
            HostEvent::KeyboardInput { key, pressed, text } => {
                // Alt and Enter together switch full screen, which the window's own loop does:
                // the Enter is not the interface's, and the keys go on to the loop even while a
                // text box has the keyboard.
                let switch = f.alt && key.virtual_key == crate::ui::input::vk::ENTER;
                if *pressed {
                    self.player_input.pressed = true;
                }
                if *pressed && !switch {
                    let to = match pane.as_deref_mut() {
                        Some(pane) => &mut pane.input,
                        None => &mut *f,
                    };
                    to.keys.push(key.virtual_key);
                    if let Some(t) = text {
                        to.chars
                            .extend(t.chars().filter(|c| crate::ui::input::is_typed(*c)));
                    }
                }
                if matches!(key.virtual_key, 0x10 | 0xA0 | 0xA1) {
                    f.shift = *pressed;
                }
                if matches!(key.virtual_key, 0x11 | 0xA2 | 0xA3) {
                    f.ctrl = *pressed;
                }
                // Keys go to the text box that has the keyboard, and the step list's own keys to
                // it, and never on to the world; a release is still forwarded so no action stays
                // held.
                let kept = self.ui.text_focus || self.ui.windows.keeps_key(key.virtual_key, f.ctrl);
                if (kept || laying_out || card || pane.is_some()) && *pressed && !switch {
                    forward = false;
                }
                // Control-C or Control-Insert copying the log's selection is the interface's: the
                // game's C key does not see it.
                if *pressed
                    && f.ctrl
                    && matches!(key.virtual_key, 0x43 | 0x2D)
                    && self.ui.hud.log.has_selection()
                {
                    forward = false;
                }
                // Escape is the interface's while it has something to close or let go of, and
                // otherwise the game's (cancel a use, let a power bar go).
                if *pressed && key.virtual_key == 0x1B && self.ui.wants_escape {
                    forward = false;
                }
            }
            _ => {}
        }
        // A key or button the key bindings page is waiting for goes on to the input manager,
        // which hands it to the page and fires nothing with it.
        if self.capturing_key()
            && matches!(
                event,
                HostEvent::KeyboardInput { .. } | HostEvent::MouseInput { .. }
            )
        {
            forward = true;
        }
        Routed { forward }
    }

    /// The left (`0`) or right (`1`) button came up, ending a drag when `dragged`: said by the
    /// front end before the release is routed, as the runtime is told.
    pub fn note_release(&mut self, button: usize, dragged: bool) {
        if let Some(d) = self.release_dragged.get_mut(button) {
            *d = dragged;
        }
    }

    /// Whether the Admin window's teleport aims over the world: armed, in the game, with the
    /// pointer on the world.
    fn aiming_over_world(&self) -> bool {
        self.ui.windows.admin.map_armed
            && self.in_gameplay()
            && !self.ui.pointer_over_ui
            && !self.ui.windows.is_open(crate::ui::panels::WindowId::Layout)
    }

    /// The actions the input manager made this frame: the interface keeps its own and the mouse
    /// actions over the world, and gives the rest back. `mouse` is where the input manager has the
    /// pointer.
    pub fn take_actions<S: Shell>(
        &mut self,
        cx: &mut Cx<'_, S>,
        events: Vec<pyreal_input::InputEvent>,
        mouse: (i32, i32),
        now: LocalTime,
    ) -> Vec<pyreal_input::InputEvent> {
        let gameplay = self.in_gameplay();
        let exploring = self.exploring();
        let mut rest = Vec::with_capacity(events.len());
        for e in events {
            let a = e.action.0;
            // A key shown on an open item menu's row chooses that row, on the menu's own item.
            if gameplay
                && self.ui.windows.item_menu.is_some()
                && self.ui.windows.menu_keys.contains(&a)
            {
                if e.start {
                    self.ui.windows.menu_key_pressed = Some(a);
                }
                continue;
            }
            // The actions the interface answers itself: shortcut and window keys, and logging
            // out. Taken on the press; the release goes nowhere. Explore mode keeps its map and
            // Settings keys.
            if (gameplay || exploring) && crate::ui::takes_action(a) {
                if e.start {
                    self.frame_input.actions.push(a);
                    self.player_input.deed |= gameplay && player_deed(a);
                }
                continue;
            }
            if MOUSE_ACTIONS.contains(&a) {
                // While the Admin window's teleport is armed, a click on the world goes there and
                // a right-click lets it go; a drag still turns the camera.
                if gameplay && self.ui.windows.admin.map_armed {
                    if !e.start && a == SELECT_LEFT && !self.release_dragged[0] {
                        self.tele_clicks.0 = true;
                    }
                    if !e.start && a == SELECT_RIGHT && !self.release_dragged[1] {
                        self.tele_clicks.1 = true;
                    }
                    continue;
                }
                // A press over the interface never reaches the input manager, so every one here
                // began over the world: a click, double-click or right-click there, which the
                // world's own handler picks and acts on. A drag turns the camera and is no click.
                if gameplay {
                    let m = world_mouse(a, e.start, self.release_dragged);
                    self.player_input.world_click |= m.world_click;
                    self.player_input.deed |= m.deed;
                    cx.pointer(UiMouseEvent {
                        action: a,
                        start: e.start,
                        x: mouse.0,
                        y: mouse.1,
                        over: None,
                    });
                }
                continue;
            }
            self.player_input.deed |= gameplay && e.start && player_deed(a);
            rest.push(e);
        }
        let laying_out = self.ui.windows.is_open(crate::ui::panels::WindowId::Layout);
        self.tele_pointer = mouse;
        // An item carried over the world hovers too, so what a drop would reach is lit, as
        // retail named it while dragging.
        let over_world = !self.ui.pointer_over_ui || self.ui.drag_over_world;
        if gameplay && over_world && !laying_out && !self.ui.windows.admin.map_armed {
            cx.hover(mouse, None, true, now);
        }
        rest
    }

    /// One frame of the interface over the game's state, and what the player asked for handed to
    /// the runtime. True when the game screen came or went this frame.
    pub fn frame<S: Shell>(
        &mut self,
        cx: &mut Cx<'_, S>,
        now: LocalTime,
        mut notices: UiNotices,
    ) -> bool {
        self.keep_zoom(cx.take_orbit_zoom(), now);
        // This interface's own camera, with the movement scheme and pointer directions chosen,
        // and its bodies drawn between keyframes and between ticks when those are chosen.
        #[cfg_attr(not(feature = "tablet"), allow(unused_mut))]
        let mut orbit = self.ui.options.orbit_in_effect();
        // A thumbstick runs the way it points, as a pad's does.
        #[cfg(feature = "tablet")]
        if self.ui.touch.on {
            orbit.movement = self.ui.options.pad.movement;
        }
        cx.set_orbit_camera(Some(orbit));
        self.follow_colour_scheme(cx);
        // A press of an attack key or height button is the whole attack here, repeating until it
        // is interrupted: no hold to charge, no advanced combat interface and no Repeat Attacks
        // option.
        cx.set_press_attacks(true);
        cx.set_dual_wield_main_hand(self.ui.options.dual_wield_main_hand);
        // A right-click on something in the world other than a creature opens what can be done
        // with it.
        cx.set_right_click_menu(true);
        // Under a finger so does a creature or the bare ground, for their wheels.
        cx.set_touch_menus(crate::scale::touch());
        // The shortcut slots holding command buttons are not empty to the runtime, while
        // RynthSuite is on.
        cx.set_held_shortcut_slots(self.ui.windows.bar_button_slots());
        cx.show_shortcut_slots(self.ui.hud.action_slots());
        if let Some(id) = cx.take_world_menu() {
            #[cfg(feature = "tablet")]
            if id == ObjectId(0) {
                self.ui.windows.wheel_asked = Some(crate::ui::wheel::Held::Ground);
            }
            if id != ObjectId(0) {
                self.ui.windows.ask_world_menu(id);
            }
        }
        self.deliver_power_bar_notices(std::mem::take(&mut notices.power_bar));
        let dt = self
            .last_time
            .map_or(1.0 / 60.0, |t| (now.0 - t).clamp(0.0, 0.25));
        self.last_time = Some(now.0);
        let screen = cx.present().size();
        self.ring_time = now.0;
        cx.deliver_selection_notices(now);
        // The selected object's blink steps once a frame in the game, and the lighting it and
        // this frame's clicks asked for goes onto the world's bodies before the world draws.
        if self.in_gameplay() {
            cx.selection_blink(now);
        }
        cx.apply_selection_lighting();
        // The game's view reads time (a cooldown's seconds left, an enchantment's) against the
        // clock the interface stamps each frame, as the other interfaces do; unstamped it moves
        // only when a message arrives, and what counts down stalls and jumps.
        cx.hud_mut().now = now;
        cx.sync_hud();
        // The selection's health and mana, asked of the server as every interface asks: a
        // creature, a player or a pet for its health, something of the player's own for its mana,
        // and a thing of no one's for neither.
        self.selection_asks.frame(cx);
        let chat = cx.hud_mut().take_chat_lines(u64::from(self.in_gameplay()));
        let entering = cx.pregame().in_world
            || cx.pregame().phase == pyreal_client_contract::pregame::GamePhase::EnteringWorld;
        let in_game = self.in_gameplay();
        let chat = hold_early_chat(&mut self.early_chat, in_game, entering, chat);
        let combat = cx.hud_mut().take_combat_lines();
        let damage_hits = cx.take_damage_hits();
        let proc_scripts = cx.take_proc_scripts();
        let own_deaths = cx.hud_mut().take_own_deaths();
        let began = std::time::Instant::now();
        let mut state = crate::state::snapshot(cx, chat);
        self.keep_shortcuts(cx, &state);
        if let Some(item) = self.carry_asked.take() {
            self.carry_now(&state, item);
        }
        if in_game {
            state.combat_lines = combat
                .into_iter()
                .map(crate::ui::game::ChatLine::from_message)
                .collect();
            let world = cx.model();
            state.own_pets = damage_hits
                .iter()
                .flat_map(|h| [h.attacker, h.target])
                .map(pyreal_primitives::ObjectId)
                .filter(|id| {
                    world.player.is_some()
                        && world
                            .weenie(*id)
                            .is_some_and(|w| w.pwd.pet_owner == world.player)
                })
                .collect();
            state.damage_hits = damage_hits;
            state.proc_scripts = proc_scripts;
            state.damage_feed = world.damage_feed.sent;
            state.own_deaths = own_deaths;
        }
        if self.ui.windows.admin_wants_weenies() {
            state.weenies = Some(cx.weenie_list());
        }
        let (clicked, cancelled) = std::mem::take(&mut self.tele_clicks);
        state.world_aim = self.aiming_over_world().then(|| crate::ui::game::WorldAim {
            place: cx
                .present()
                .tele_aimed()
                .map(|a| pyreal_client_model::dereth_extensions::map_place(a.cell, a.x, a.y)),
            clicked,
            cancelled,
        });
        state.full_screen = cx.full_screen_offered().then(|| cx.full_screen());
        state.window_sizes = Some(cx.window_sizes());
        state.hifi = cx.hifi_availability();
        state.options_known = pyreal_client_runtime::hud::character_option(
            &cx.objects().world,
            pyreal_client_contract::view::PlayerOption::HearGeneralChat,
        )
        .is_some();
        state.low_power_for = cx.low_power_for();
        state.monitor = cx.monitor_figures();
        state.world_policy = Arc::clone(&self.world_policy);
        state.policy_origin = Arc::clone(&self.policy_origin);
        state.graphics_adapter = cx.graphics_adapter();
        state.camera_heading = cx.camera_heading().unwrap_or(state.heading);
        self.patch.follow(&cx.pregame().ddd);
        state.patch_progress = self
            .patch
            .shown()
            .filter(|_| state.connect_phase == crate::ui::game::ConnectPhase::Updating);
        state.chat_entry = cx.take_chat_entry_updates();
        self.chat_titles.extend(cx.take_chat_window_titles());
        let (labels, titles) = self.chat_words(cx).clone();
        state.chat_focus_labels = labels;
        for (n, w) in state.chat_windows.iter_mut().enumerate() {
            w.title = self
                .chat_titles
                .get(&w.id)
                .cloned()
                .or_else(|| titles.get(n).cloned().flatten());
        }
        self.focus_enabled = state.chat_focus.enabled;
        state.teleporting = cx.teleporting();
        self.radar_rings = self.ui.options.awareness.rings(&state);
        {
            let places: std::collections::BTreeMap<_, _> =
                crate::state::nameplate_candidates(&state)
                    .into_iter()
                    .filter_map(|id| Some((id, cx.object_place(id)?)))
                    .collect();
            let view = cx.hud().view(cx.objects());
            state.nameplates = crate::state::nameplates(
                &view,
                &state,
                &self.projections,
                &self.origins,
                &self.tops,
                &places,
            );
        }
        {
            let view = cx.hud().view(cx.objects());
            state.assessed = crate::state::assessed(&view, &state);
            crate::state::take_healths(&mut state, cx.model());
            let feed = &cx.model().server_feed.debuffs;
            state.debuff_feed = feed.sent().then(|| {
                state
                    .nameplates
                    .iter()
                    .map(|n| n.id)
                    .chain(state.target.as_ref().map(|t| t.id))
                    .chain(self.ui.hud.alt)
                    .map(|id| (id, feed.on(id, cx.now()).collect::<Vec<_>>()))
                    .filter(|(_, debuffs)| !debuffs.is_empty())
                    .collect()
            });
            state.in_thread = cx.model().server_feed.zone.in_thread;
            let givers = &cx.model().server_feed.quest_givers;
            state.quest_givers = state
                .nameplates
                .iter()
                .map(|n| n.id)
                .chain(state.target.as_ref().map(|t| t.id))
                .filter_map(|id| Some((id, givers.on(id, cx.now())?)))
                .collect();
            state.quest_giver_wcids = state
                .quest_givers
                .keys()
                .map(|id| (*id, view.item_wcid(*id)))
                .collect();
            let magic = &cx.model().magic;
            state.spell_table.clone_from(&magic.spell_table);
            state.cast_at = magic.cast_at.map(|(count, on, spell)| {
                let spell = magic
                    .spell_table
                    .as_ref()
                    .and_then(|t| t.spells.get(&spell));
                crate::ui::game::CastAt {
                    count,
                    on,
                    name: view.name(on).unwrap_or_default().to_owned(),
                    spell: spell.map(|s| s.name.clone()).unwrap_or_default(),
                }
            });
        }
        self.travel.follow(cx.travel_status());
        state.travel.clone_from(&self.travel);
        state.spell_places = std::sync::Arc::clone(cx.spell_places());
        self.wanted_projections = crate::state::nameplate_candidates(&state);
        // Where each thing the pad can select stands on screen, and which can be seen: the
        // alternate selection goes across the screen, and a thing on the ground is chosen only
        // where it can be seen.
        if self.ui.options.pad.enabled {
            for t in &state.targets {
                let at = self.origins.get(&t.id).copied().or_else(|| {
                    match self.projections.get(&t.id)? {
                        pyreal_client_contract::target::Projection::OnScreen((x0, y0, x1, y1)) => {
                            Some(((x0 + x1) / 2, (y0 + y1) / 2))
                        }
                        _ => None,
                    }
                });
                let on = matches!(
                    self.projections.get(&t.id),
                    Some(pyreal_client_contract::target::Projection::OnScreen(_))
                );
                if let (true, Some((x, y))) = (on, at) {
                    #[allow(clippy::cast_precision_loss)]
                    state.on_screen.insert(t.id, (x as f32, y as f32));
                }
                self.wanted_projections.push(t.id);
            }
            state.in_sight.clone_from(&self.in_sight);
            state.look_by_camera = self.ui.options.orbit_in_effect().movement
                == pyreal_client_runtime::orbit::MovementMode::Camera;
        }
        // Sense's nearest finds, where they stand on screen or the way to them, and their pictures.
        if self.ui.windows.sense.in_world {
            use crate::ui::sense::{Marked, Spot};
            use pyreal_client_contract::target::Projection;
            let view = cx.hud().view(cx.objects());
            let found = self.ui.windows.sense.found(&state);
            for f in found.iter().take(crate::ui::sense::MARKED) {
                self.wanted_projections.push(f.id);
                #[allow(clippy::cast_precision_loss)]
                let spot = match self.projections.get(&f.id) {
                    Some(Projection::OnScreen((x0, y0, x1, y1))) => {
                        let (x, y) = self
                            .origins
                            .get(&f.id)
                            .copied()
                            .unwrap_or(((x0 + x1) / 2, (y0 + y1) / 2));
                        Some(Spot::At(x as f32, y as f32))
                    }
                    Some(Projection::OffScreen(degrees)) => Some(Spot::Off(*degrees)),
                    None => None,
                };
                let t = crate::state::target_of(&view, f.id);
                state.sense_marked.push(Marked {
                    id: f.id,
                    spot,
                    look: t.look,
                    icon: t.icon,
                });
            }
        }
        // The pad's alternate selection, where it stands on screen for its ring, and as the target
        // bar shows it: its health is known only when it is the selection.
        if let Some(alt) = self.ui.hud.alt {
            #[allow(clippy::cast_precision_loss)]
            {
                state.alt_at = self.origins.get(&alt).map(|(x, y)| (*x as f32, *y as f32));
            }
            self.wanted_projections.push(alt);
            let view = cx.hud().view(cx.objects());
            state.alt_target = Some(crate::ui::game::Target {
                health: state
                    .target
                    .as_ref()
                    .filter(|t| t.id == alt)
                    .and_then(|t| t.health),
                ..crate::state::target_of(&view, alt)
            });
        }
        let target = state.target.as_ref();
        self.selection_marked = self
            .ui
            .options
            .selection_highlight
            .marks(target.map(|t| t.id), state.player_id);
        self.ring_target = target
            .filter(|t| self.selection_marked && crate::ring::ringed(t.relation))
            .map(|t| (t.id, t.relation));
        self.remember_look(cx, &state);
        self.remember_mule_look(cx, &state);
        // In the world the player's own look is the one kept.
        if !state.in_world && !served_looks(&mut self.looks, &state, &cx.pregame().served_looks) {
            self.errors
                .push("the characters' looks could not be saved".to_owned());
        }
        if !listed_looks(&mut self.looks, &mut state) {
            self.errors
                .push("the characters' looks could not be saved".to_owned());
        }
        served_details(&mut state, &cx.pregame().served_details);
        self.examine_and_containers(cx, &mut state, notices);
        self.info_words(cx, &mut state);
        state.shop_buying = std::mem::take(&mut self.shop_buying);
        state.power = self.power();
        state.power_jump = self.power_mode == pyreal_client_contract::powerbar::PowerBarMode::Jump;
        state.chat_cleared = std::mem::take(&mut self.chat_cleared);
        self.ping(cx, now);
        state.ping_ms = self.ping_ms;
        state.host_question.clone_from(&self.host_question);
        let shown = self.dialogs.shown();
        let waiting = shown
            .iter()
            .filter(|d| !d.message && d.offer.is_none())
            .count()
            .saturating_sub(1);
        state.prompts = shown
            .iter()
            .map(|d| crate::ui::game::Prompt {
                id: d.id,
                question: !d.message,
                modal: d.modal,
                waiting: if d.message || d.offer.is_some() {
                    0
                } else {
                    waiting
                },
                text: d.text.clone(),
                offer: d.offer.clone(),
            })
            .collect();
        // A refusal of a character sent, in the creation wizard's own words.
        state.chargen_refusal = cx.pregame().chargen_response.and_then(|code| {
            let token = pyreal_chargen::CgVerification::from_code(code).error_string_id()?;
            Some(self.strings.text(
                cx.store(),
                crate::ui::creation::CREATION_STRING_TABLE,
                token,
            ))
        });
        if let Some(code) = self.abuse_code.take() {
            use pyreal_ui_logic::panels::abuse;
            self.abuse_answer = abuse::token(code)
                .and_then(|t| self.strings.lookup(cx.store(), abuse::STRING_TABLE_ENUM, t));
        }
        state.abuse_answer.clone_from(&self.abuse_answer);
        state.key_bindings.clone_from(&self.keys);
        let dreamweave = state.in_world && self.ui.windows.dreamweave_shown(&state);
        if let Some(keys) = state.key_bindings.as_mut() {
            crate::ui::panels::admin::offer_admin_key(keys, state.is_admin);
            crate::ui::hud::offer_rynthsuite_keys(keys, self.ui.options.rynthsuite);
            let server = self.ui.windows.server_window.name();
            crate::ui::hud::offer_dreamweave_key(keys, dreamweave || server.is_some());
            crate::ui::hud::name_server_key(keys, server);
        }
        state.spell_tab_keys = spell_tab_keys(self.keys.as_ref());
        // A disconnection's notice, in the game's words: a token of the disconnect table, or the
        // sentence itself for the two notices that carry their own.
        if let Some(notice) = cx.pregame().error.clone() {
            let text = self
                .strings
                .lookup(cx.store(), DISCONNECT_TABLE, &notice)
                .unwrap_or(notice);
            state.failure = Some(text);
            state.disconnected = true;
            state.failure_line.clone_from(&cx.pregame().disconnect_line);
        }
        state.server_log_offs = cx.pregame().server_log_offs;
        state
            .server_log_off_line
            .clone_from(&cx.pregame().server_log_off_line);
        {
            let view = cx.hud().view(cx.objects());
            state.game_time = view.game_date_time();
            state.day_clock = view.day_clock();
        }
        // The barber's special option, in the game's words.
        if let Some((token, _)) = self.ui.windows.world.barber.special_option() {
            if self.ui.windows.world.barber_caption.is_none() {
                self.ui.windows.world.barber_caption = self.strings.fill(
                    cx.store(),
                    pyreal_ui_logic::barber::CAPTION_STRING_TABLE.0,
                    token,
                    &[],
                );
            }
        } else {
            self.ui.windows.world.barber_caption = None;
        }
        #[allow(clippy::cast_precision_loss)]
        let screen_f = (screen.0 as f32, screen.1 as f32);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: a clock in milliseconds, wrapping as the host's press times do.
        self.popout_input(cx, (now.0 * 1000.0) as u64 as u32);
        perf_parts::add(Part::UiState, began);
        let out = perf_parts::time(Part::UiLayout, || {
            self.ui
                .frame(&mut self.list, screen_f, dt, &state, &mut self.frame_input)
        });
        let began = std::time::Instant::now();
        self.examine_open = self
            .ui
            .windows
            .is_open(crate::ui::panels::WindowId::Examine);
        self.frame_input.next_frame();
        self.lobby_look = (self.ui.screen == crate::ui::Screen::Lobby)
            .then(|| state.characters.get(self.ui.pregame.selected))
            .flatten()
            .and_then(|c| {
                self.looks
                    .get(&crate::looks::key(&state.address, &c.name))
                    .cloned()
            });
        self.backdrop(cx);
        let gameplay = self.in_gameplay();
        let changed = self.was_gameplay.is_some_and(|was| was != gameplay);
        self.was_gameplay = Some(gameplay);
        self.carry_out(cx, out);
        self.hand_on_requests(cx, now);
        perf_parts::add(Part::UiActions, began);
        changed
    }

    /// Keep the player's look while they stand in the world, so character select can show them:
    /// by the world's address and the character's name.
    fn remember_look<S: Shell>(&mut self, cx: &mut Cx<'_, S>, state: &crate::ui::game::GameState) {
        if !state.in_world || state.name.is_empty() {
            return;
        }
        let Some(presence) = cx.model().player.and_then(|p| cx.objects().presence(p)) else {
            return;
        };
        let Some(setup) = presence.setup_id else {
            return;
        };
        let desc = pyreal_client_runtime::movement::to_anim_objdesc(&presence.objdesc);
        let scale = presence.scale;
        let heritage = cx.hud().player_desc(cx.model()).map_or(0, |q| {
            q.inq_int(pyreal_client_contract::panels::inventory::HERITAGE_GROUP_PROPERTY)
        });
        let look = crate::looks::Look {
            setup,
            desc,
            heritage: u32::try_from(heritage).unwrap_or(0),
            scale,
            level: state.level,
            motion_table: presence.mtable_id.unwrap_or(pyreal_primitives::DataId(0)),
        };
        if !self
            .looks
            .remember(&crate::looks::key(&state.address, &state.name), look)
        {
            self.errors
                .push("the characters' looks could not be saved".to_owned());
        }
    }

    /// The portal lights behind the screens before the world, their frame rate cap, and the world
    /// list itself.
    fn backdrop<S: Shell>(&mut self, cx: &mut Cx<'_, S>) {
        use crate::ui::Screen;
        cx.show_backdrop(matches!(
            self.ui.screen,
            Screen::Worlds | Screen::Lobby | Screen::Creation
        ));
        cx.cap_frame_rate(matches!(
            self.ui.screen,
            Screen::Worlds | Screen::Lobby | Screen::Creation
        ));
        cx.show_world_list(self.ui.screen == Screen::Worlds);
    }

    /// The vitae and burden windows' explanations, in the game's own words, while each is open.
    fn info_words<S: Shell>(&mut self, cx: &mut Cx<'_, S>, state: &mut crate::ui::game::GameState) {
        use crate::ui::panels::{info, WindowId};
        let windows = &self.ui.windows;
        let (vitae, burden) = (
            windows.is_open(WindowId::Vitae),
            windows.is_open(WindowId::Burden),
        );
        if !vitae && !burden {
            return;
        }
        let store = Arc::clone(cx.store());
        let strings = &mut self.strings;
        let mut fill = |token: &str, values: &[(&str, &str)]| {
            strings.fill(&store, info::STRING_TABLE, token, values)
        };
        if vitae {
            state.vitae_words = state
                .vitae_display
                .and_then(|d| info::vitae_words(d, &mut fill));
        }
        if burden {
            state.burden_words = state
                .character_info
                .as_ref()
                .and_then(|c| info::burden_words(c, &mut fill));
        }
    }

    /// The examine window, a chest or corpse on the ground, salvage, books, the vendor, trade,
    /// spell details and the combat bar, as the game's notices and views say.
    fn examine_and_containers<S: Shell>(
        &mut self,
        cx: &mut Cx<'_, S>,
        state: &mut crate::ui::game::GameState,
        notices: UiNotices,
    ) {
        let mut open_container = None;
        {
            let view = cx.hud().view(cx.objects());
            if let Some((id, serial)) = view.examine_request() {
                if serial != self.examine_serial {
                    self.examine_serial = serial;
                    self.examining = Some(id);
                    state.examine_opened = true;
                }
            }
            state.examined = self
                .examining
                .and_then(|id| crate::state::examined(&view, id));
            state.examine_closed = std::mem::take(&mut self.examine_close);
            state.book_session = view.book_session();
            let book = view.open_book();
            if let Some(b) = &book {
                if notices.book_range_exits.contains(&b.book_id) {
                    self.book_closed = Some(b.opening);
                }
            }
            state.book = book.filter(|b| Some(b.opening) != self.book_closed);
            // The game's salvage session: the tool and what is gathered, while it is up.
            let salvage = view.salvage_list();
            state.salvage = salvage.tool.filter(|_| salvage.visible).map(|tool| {
                (
                    tool,
                    salvage
                        .items
                        .iter()
                        .map(|id| crate::state::item_of(&view, *id))
                        .collect(),
                )
            });
            for notice in notices.external_container {
                use pyreal_client_contract::panels::external_container::ExternalContainerNotice as N;
                if let N::SetGroundObject(id) = notice {
                    self.ground = (id.0 != 0).then_some(id);
                    let container = view.slot_decoration(id).is_some_and(|d| d.is_container);
                    if self.ground.is_some() && container {
                        open_container = Some(id);
                    }
                }
            }
            if let Some(id) = self.ground {
                state.loot = crate::state::loot(&view, id);
                state.loot_on_behalf = view.used_on_behalf() == Some(id);
                state.loot_packs = crate::state::loot_packs(&view, id);
                state.loot_look = state
                    .loot
                    .is_some()
                    .then(|| crate::state::item_of(&view, id));
                state.loot_capacity = view.items_capacity(id).filter(|c| *c > 0);
                state.loot_stores = view.stores_items(id);
                state.deposits = view.deposits();
            }
            state.looting_all = view.loot_all_running();
            state.item_run = view.item_run();
            state.unknown_scrolls = view.unknown_scrolls();
            state.learnable_scrolls = view.learnable_scrolls();
            // How many of each item on Item Counts the character carries.
            state.item_counts = self
                .ui
                .windows
                .item_counts
                .names()
                .map(|name| {
                    let by = pyreal_client_contract::view::CountBy::Name(name.to_owned());
                    (name.to_owned(), view.carried_count(&by))
                })
                .collect();
            // The components kept listed though none are carried, and those running low.
            state.desired_components = view.desired_components();
            state.mana_stones_wanted = view.mana_stones_wanted();
            state.player_desc_serial = view.player_desc_serial();
            let watch = &self.ui.windows.component_watch;
            let carried = |wcid: u32| {
                state
                    .components
                    .iter()
                    .any(|c| c.rows.iter().any(|r| r.wcid == wcid))
            };
            let mut kept: Vec<u32> = watch
                .kept()
                .chain(state.desired_components.iter().map(|(w, _)| *w))
                .filter(|w| !carried(*w))
                .collect();
            kept.sort_unstable();
            kept.dedup();
            state.components_kept = kept
                .into_iter()
                .filter_map(|w| view.spell_component(w))
                .collect();
            state.low_components = crate::ui::panels::component_watch::low(
                &crate::ui::panels::component_watch::with_kept(
                    &state.components,
                    &state.components_kept,
                ),
                &state.mana_stones,
                watch,
            );
            let shop = view.shop();
            state.shop_on_behalf = shop.vendor.is_some() && view.used_on_behalf() == shop.vendor;
            state.shop = shop.open.then_some(shop);
            let bought = cx.objects().world.deliveries();
            state.bought = bought.iter().map(|d| (d.row, d.item)).collect();
            let trade = view.trade();
            state.trade = trade.open.then_some(trade);
            // The pictures of what the vendor and trade windows list, composed as tiles are.
            let mut listed: Vec<ObjectId> = Vec::new();
            if let Some(shop) = &state.shop {
                listed.extend(
                    [&shop.stock, &shop.buy_list, &shop.sell_list]
                        .into_iter()
                        .flatten()
                        .map(|r| r.item),
                );
            }
            if let Some(trade) = &state.trade {
                listed.extend(
                    trade
                        .self_rows
                        .iter()
                        .chain(&trade.partner_rows)
                        .map(|r| r.item),
                );
            }
            listed.sort_unstable();
            listed.dedup();
            state.looks = listed
                .into_iter()
                .map(|id| crate::state::item_of(&view, id))
                .collect();
            state.spell_detail = self
                .spell_detail
                .and_then(|id| view.spell_examine(id).map(|d| (id, d)));
            state.spell_identify = self
                .spell_identify
                .and_then(|id| view.spell_examine(id).map(|d| (id, d)));
            state.combat_bar = view.combat_bar();
            state.appraised = watched_appraisals(&view, &self.appraisal_watch, &mut self.appraised);
            state.changed_items = cx.objects().world.items_to_ask_again();
        }
        if let Some(id) = open_container {
            self.outbox.emit(UiRequest::NewParentContainer(id));
        }
    }

    /// The ping: one every ten seconds in the world, its round trip timed from the send to the
    /// frame its answer is counted.
    fn ping<S: Shell>(&mut self, cx: &mut Cx<'_, S>, now: LocalTime) {
        if !self.in_gameplay() {
            return;
        }
        let answers = cx.hud().view(cx.objects()).ping_returns();
        if let Some((at, before)) = self.ping_sent {
            if answers > before {
                self.ping_ms = Some((now.0 - at) * 1000.0);
                self.ping_sent = None;
            }
        }
        // One ping every ten seconds, answered or not.
        if self.ping_last.is_none_or(|at| now.0 - at >= PING_SECONDS) {
            self.outbox.emit(UiRequest::RequestPing);
            self.ping_sent = Some((now.0, answers));
            self.ping_last = Some(now.0);
        }
    }

    /// Every request waiting in the outbox handed to the runtime, as the other interfaces hand
    /// theirs: each to the runtime's owners at once, with the talk-focus notices it raises answered
    /// on the way, and what no owner took queued for the interaction step. A request one raises
    /// is handed on in the same pass.
    pub fn hand_on_requests<S: Shell>(&mut self, cx: &mut Cx<'_, S>, now: LocalTime) {
        let mut unowned = Vec::new();
        loop {
            let pending = self.outbox.take();
            if pending.is_empty() {
                break;
            }
            for request in pending {
                // A drop on the world picks what is under the pointer where the item was let go,
                // which for one a Keep question held is not where the pointer is now.
                if matches!(
                    request,
                    UiRequest::DragDrop {
                        target: pyreal_client_contract::view::DropTarget::World,
                        ..
                    }
                ) {
                    let (x, y) = self.drops_at.pop_front().unwrap_or(self.frame_input.mouse);
                    cx.note_pointer(
                        pyreal_primitives::num::to_i32(x.round()),
                        pyreal_primitives::num::to_i32(y.round()),
                    );
                }
                // A use the cursor was waiting for is done once its target is given: the cursor
                // goes, after the target mode has been read, as the game's own shortcut keys end it.
                let ends_target_mode = matches!(request, UiRequest::ExecuteTargetItem(_));
                let mut answer = |focus, notice| self.talk_focus_notice(focus, notice);
                unowned.extend(cx.run_request(request, now, &mut answer));
                if ends_target_mode {
                    unowned.extend(cx.run_request(
                        UiRequest::SetTargetMode(pyreal_client_contract::view::TargetMode::None),
                        now,
                        &mut answer,
                    ));
                }
            }
            cx.deliver_selection_notices(now);
        }
        self.drops_at.clear();
        if !unowned.is_empty() {
            cx.queue(Vec::new(), unowned);
        }
    }

    /// Put the plugin host's question to the player in this interface's own dialog, or take it
    /// down (`None`). A question with another id replaces the one shown.
    pub fn set_host_question(
        &mut self,
        question: Option<pyreal_client_runtime::dialogs::HostQuestion>,
    ) {
        if self.host_question.as_ref().map(|q| q.id) != question.as_ref().map(|q| q.id) {
            self.host_reply = None;
        }
        self.host_question = question;
    }

    /// The plugin host's question this interface shows.
    #[must_use]
    pub fn host_question(&self) -> Option<&pyreal_client_runtime::dialogs::HostQuestion> {
        self.host_question.as_ref()
    }

    /// The player's answer to the plugin host's question since the last call, with its id. Only
    /// the player's press on the question's own buttons (or its keys) gives one.
    pub fn take_host_reply(&mut self) -> Option<pyreal_client_runtime::dialogs::HostReply> {
        self.host_reply.take()
    }

    /// What the player asked for this frame, handed to the runtime.
    fn carry_out<S: Shell>(&mut self, cx: &mut Cx<'_, S>, mut out: crate::ui::Outcome) {
        if out.leave_low_power {
            cx.leave_low_power();
        }
        if let Some(reply) = out.host_reply {
            self.host_reply = Some(reply);
        }
        for (id, yes) in out.answers {
            self.dialogs.answer(id, yes);
        }
        if out.examine_spell.is_some() {
            self.spell_detail = out.examine_spell;
        }
        self.spell_identify = out.identify_spell;
        self.appraisal_watch = std::mem::take(&mut out.watch_appraisals);
        {
            let view = cx.hud().view(cx.objects());
            if out.book_closed {
                self.book_closed = view.open_book().map(|b| b.opening);
            }
        }
        if let Some((action, target, token, who)) = out.allegiance_question.clone() {
            let mut prompt = self
                .strings
                .fill(
                    cx.store(),
                    PANEL_STRING_TABLE,
                    token,
                    &[("PLAYER", who.as_str())],
                )
                .unwrap_or(who);
            // A world that charges experience for an oath says what this one costs.
            if action == pyreal_client_contract::view::AllegianceAction::Swear {
                let view = cx.hud().view(cx.objects());
                prompt.push_str(
                    &pyreal_ui_logic::panels::allegiance::oath_cost_line(&view).unwrap_or_default(),
                );
            }
            self.outbox.emit(UiRequest::AllegianceConfirmation {
                action,
                target,
                prompt,
            });
        }
        if out
            .requests
            .iter()
            .any(|r| matches!(r, UiRequest::CloseExternalContainer(_)))
        {
            self.ground = None;
        }
        for name in &out.select {
            let view = cx.hud().view(cx.objects());
            let found = view
                .radar_objects()
                .iter()
                .filter(|r| {
                    view.name(r.id)
                        .is_some_and(|n| n.eq_ignore_ascii_case(name))
                })
                .min_by(|a, b| {
                    let d = |r: &&pyreal_client_contract::view::RadarEntry| {
                        r.player_space.0 * r.player_space.0 + r.player_space.1 * r.player_space.1
                    };
                    d(a).total_cmp(&d(b))
                })
                .map(|r| r.id);
            match found {
                Some(id) => self.outbox.emit(UiRequest::Select(id)),
                None => self
                    .errors
                    .push(format!("nothing called {name:?} on the radar")),
            }
        }
        self.player_input.deed |= out.requests.iter().any(is_deed)
            || out
                .actions
                .iter()
                .chain(&out.action_taps)
                .any(|&a| player_deed(a));
        self.drops_at.extend(out.drops_at);
        for request in out.requests {
            self.outbox.emit(request);
        }
        for line in out.chat {
            self.outbox.emit(UiRequest::ChatLine {
                text: line,
                window: pyreal_client_contract::chat::interface::window::MAIN,
            });
        }
        for id in out.action_taps {
            let id = pyreal_client_runtime::actions::ActionId(id);
            cx.inject_action(pyreal_client_runtime::actions::Action::begin(id));
            cx.inject_action(pyreal_client_runtime::actions::Action::end(id));
        }
        for id in out.actions {
            cx.inject_action(pyreal_client_runtime::actions::Action::begin(
                pyreal_client_runtime::actions::ActionId(id),
            ));
        }
        self.key_requests.extend(out.key_requests);
        if !out.settings.is_empty() {
            self.apply_settings(&out.settings);
        }
        if out.log_off {
            cx.log_off_character();
        }
        if !out.character_actions.is_empty() {
            cx.run_character_actions(out.character_actions);
        }
        if !out.chargen_actions.is_empty() {
            cx.run_chargen_actions(out.chargen_actions);
        }
        for ask in std::mem::take(&mut out.explore) {
            if ask == pyreal_client_runtime::explore::Ask::Leave {
                if self.ui.front_door.is_some() {
                    self.ui
                        .front_door_requests
                        .push(crate::front_door::FrontDoorRequest::EndExplore);
                } else {
                    cx.quit_game();
                }
            } else {
                cx.explore_ask(ask);
            }
        }
        if out.log_out_session {
            self.ui
                .front_door_requests
                .push(crate::front_door::FrontDoorRequest::LogOut);
        }
        if out.quit {
            cx.quit_game();
        }
    }

    /// The camera's distance as the player zoomed it, kept in the settings at once and saved once
    /// they have stopped zooming.
    fn keep_zoom(&mut self, zoomed: Option<f32>, now: LocalTime) {
        if let Some(distance) = zoomed {
            self.ui.options.orbit.distance = distance;
            self.zoomed_at = Some(now.0);
        }
        if self
            .zoomed_at
            .is_some_and(|at| now.0 - at >= ZOOM_SAVED_AFTER)
        {
            self.zoomed_at = None;
            if let Some(path) = &self.settings_path {
                if let Err(e) = self.ui.options.save_distance(path) {
                    self.errors.push(format!("{}: {e}", path.display()));
                }
            }
        }
    }

    /// Turn Inverted Camera Keys off for a Classic player who had it on for the original game's
    /// directions ([`crate::options::HorizonOptions::earlier_classic_inversion`]), and save it.
    /// Returns whether it was turned off.
    pub fn keep_classic_camera_directions(&mut self) -> bool {
        let options = &mut self.ui.options;
        if !std::mem::take(&mut options.earlier_classic_inversion) {
            return false;
        }
        options.inverted_camera_keys = false;
        if let Some(path) = &self.settings_path {
            if let Err(e) = options.save(path) {
                self.errors.push(format!("{}: {e}", path.display()));
            }
        }
        true
    }

    /// The interface's own settings, changed in System Configuration: applied live and saved.
    pub fn apply_settings(&mut self, settings: &[(String, String)]) {
        let mut options = self.ui.options.clone();
        for (name, value) in settings {
            match name.as_str() {
                // `auto` lets the window choose again.
                "scale" => options.scale = value.parse::<f32>().ok().map(|s| s.clamp(0.5, 3.0)),
                crate::options::CURSOR_SIZE_KEY => {
                    options.cursor_size = crate::options::parse_cursor_size(value);
                }
                "movement" => {
                    if let Some(m) = crate::options::parse_movement(value) {
                        options.orbit = options.orbit.choosing(m);
                    }
                }
                "reverse-x" => options.orbit.reverse_x = value == "true",
                "reverse-y" => options.orbit.reverse_y = value == "true",
                "sidestep" => options.orbit.sidestep = value == "true",
                "first-person" => options.orbit.first_person = value == "true",
                "gamepad" => options.pad.enabled = value == "true",
                "gamepad-movement" => {
                    if let Some(m) = crate::options::parse_movement(value) {
                        options.pad.movement = m;
                    }
                }
                "gamepad-dead-zone" => {
                    if let Some(v) = crate::options::parse_in(value, crate::pad::DEAD_ZONE_RANGE) {
                        options.pad.dead_zone = v;
                    }
                }
                "gamepad-camera-speed" => {
                    if let Some(v) = crate::options::parse_in(value, crate::pad::CAMERA_SPEED_RANGE)
                    {
                        options.pad.camera_speed = v;
                    }
                }
                "minimap-rotates" => options.minimap_rotates = value == "true",
                "assess-on-hover" => options.assess_on_hover = value == "true",
                "assess-looted" => options.assess_looted = value == "true",
                crate::options::CHARACTER_BACKUP_KEY => {
                    options.character_backup = value == "true";
                }
                crate::options::RECONNECT_KEY => options.reconnect = value == "true",
                crate::options::PREVIEW_UPDATES_KEY => options.preview_updates = value == "true",
                "spell-dimming" => options.spell_dimming = value == "true",
                "combat-ammo" => options.combat_ammo = value == "true",
                crate::options::BARS_LOCKED_KEY | crate::options::SPELL_BARS_LOCKED_KEY => {
                    options.bars_locked = value == "true";
                }
                "dual-wield-main-hand" => options.dual_wield_main_hand = value == "true",
                crate::ui::panels::xp_tracker::ON_KEY => {
                    options.experience_tracker = value == "true";
                }
                crate::ui::panels::xp_tracker::HIDDEN_KEY => {
                    options.experience_tracker_hidden = value.trim().to_owned();
                }
                crate::ui::panels::tracker::NOTICES_ALL_KEY => {
                    options.quest_notices_all = value == "true";
                }
                "compare-worn" => options.compare_worn = value == "true",
                crate::options::SKILL_FORMULAS_KEY => options.skill_formulas = value == "true",
                crate::options::RARITY_COLOURS_KEY => options.rarity_colours = value == "true",
                crate::options::EQUIPMENT_SETS_KEY => options.equipment_sets = value == "true",
                crate::options::SERVER_INTERFACES_KEY => {
                    options.server_interfaces = value == "true";
                }
                crate::options::ANNOUNCE_PLACES_KEY => options.announce_places = value == "true",
                crate::options::VENDOR_TERMS_KEY => options.vendor_terms = value == "true",
                crate::options::MONSTER_WEAKNESSES_KEY => {
                    options.monster_weaknesses = value == "true";
                }
                crate::options::CORPSE_LOOT_KEY => options.corpse_loot = value == "true",
                crate::options::LEARNED_SPELL_OPENS_KEY => {
                    options.learned_spell_opens = value == "true";
                }
                crate::options::SHOP_OPENS_INVENTORY_KEY => {
                    options.shop_opens_inventory = value == "true";
                }
                crate::options::POPOUTS_KEY => options.allow_popouts = value == "true",
                crate::options::REMEMBER_WINDOWS_KEY => {
                    options.remember_windows = value == "true";
                }
                crate::options::TRACK_MONSTERS_KEY => {
                    options.track_monster_places = value == "true";
                }
                "item-counts" => options.item_counts = value == "true",
                "sort-loot" => options.sort_loot = value == "true",
                "effects-ending" => {
                    if let Some(s) = crate::ui::hud::effects_ending::EndingSoon::from_word(value) {
                        options.effects_ending = s;
                    }
                }
                key if options.combat_numbers.set(key, value) => {}
                key if options.awareness.set(key, value) => {}
                key if options.server_windows.set(key, value) => {}
                key if options.nav_marks.set(key, value) => {}
                key if options.rynth_colours.set(key, value) => {}
                key if options.land_view.set(key, value) => {}
                key if options.vision.set(key, value) => {}
                "low-health" => {
                    if let Some(at) = crate::ui::low_health::LowHealthAt::from_word(value) {
                        options.low_health = at;
                    }
                }
                crate::ui::death_recap::OPENS_KEY => options.death_recap_opens = value == "true",
                crate::options::RYNTHSUITE_KEY | "automation-menu" => {
                    options.rynthsuite = value == "true";
                }
                crate::options::RYNTHSORT_BAGS_KEY => options.rynthsort_bags = value == "true",
                "spell-rows" => {
                    if let Some(n) = crate::options::parse_rows(value) {
                        options.spell_rows = n;
                    }
                }
                "action-rows" => {
                    if let Some(n) = crate::options::parse_action_rows(value) {
                        options.action_rows = n;
                    }
                }
                "status-bar-style" => {
                    if let Some(s) = crate::ui::hud::StatusStyle::from_word(value) {
                        options.status_style = s;
                    }
                }
                crate::ring::HIGHLIGHT_KEY => {
                    if let Some(s) = crate::ring::SelectionHighlight::from_word(value) {
                        options.selection_highlight = s;
                    }
                }
                "party-list-size" => {
                    if let Some(s) = crate::ui::hud::party::PartySize::from_word(value) {
                        options.party_size = s;
                    }
                }
                "colour-scheme" => {
                    if let Some(s) = crate::ui::scheme::ColourScheme::from_word(value) {
                        options.colour_scheme = s;
                    }
                }
                "key-layout" => {
                    if let Some(l) = crate::options::KeyLayout::from_word(value) {
                        options.key_layout = Some(l);
                    }
                }
                crate::options::INVERTED_CAMERA_KEYS => {
                    options.inverted_camera_keys = value == "true";
                }
                "chat-left" => options.chat_left = crate::ui::channels::parse(value),
                "waypoints" => {
                    if let Some(s) = crate::ui::waypoint::WaypointStyle::from_word(value) {
                        options.waypoint_style = s;
                    }
                }
                crate::options::WAYPOINT_BEACON_KEY => {
                    if let Some(s) = crate::ui::waypoint::BeaconStyle::from_word(value) {
                        options.waypoint_beacon = s;
                    }
                }
                crate::ui::waypoint::UNITS_KEY => {
                    if let Some(u) = crate::ui::waypoint::Units::from_word(value) {
                        options.distance_units = u;
                    }
                }
                "mouse-turn"
                | "key-turn"
                | "tilt-min"
                | "tilt-max"
                | "camera-height"
                | "camera-recentre"
                | crate::options::CAMERA_DISTANCE_KEY => {
                    if let Ok(v) = value.parse::<f32>() {
                        let o = &mut options.orbit;
                        *match name.as_str() {
                            "mouse-turn" => &mut o.mouse_turn,
                            "key-turn" => &mut o.key_turn,
                            "tilt-min" => &mut o.pitch_min,
                            "tilt-max" => &mut o.pitch_max,
                            "camera-recentre" => &mut o.recentre,
                            crate::options::CAMERA_DISTANCE_KEY => &mut o.distance,
                            _ => &mut o.height,
                        } = v;
                        options.orbit = options.orbit.held_to_ranges();
                    }
                }
                other => {
                    if !options.chat_look.set(other, value) && !options.chat_rules.set(other, value)
                    {
                        options.chat.set(other, value);
                    }
                }
            }
        }
        // The tabs are held to their rules once the whole change is in.
        options.chat.fix();
        if options == self.ui.options {
            return;
        }
        self.ui.options = options.clone();
        // Gamepad mode switched off for this run only (no pad at the start) is saved as it was
        // set, unless the player has set it since.
        if settings.iter().any(|(n, _)| n == "gamepad") {
            self.pad_mode.off_for_session = false;
        } else if self.pad_mode.off_for_session {
            options.pad.enabled = true;
        }
        if let Some(path) = &self.settings_path {
            if let Err(e) = options.save(path) {
                self.errors.push(format!("{}: {e}", path.display()));
            }
        }
    }

    /// Put what this frame's interface draws over things in the world (their names, the ring
    /// round the pad's other choice) over them where the world is drawn this frame, as `now` says
    /// each stands on screen, and give a name the depth of the point it stands on. The
    /// interface's frame is drawn before the world moves for the frame, from where the last frame
    /// drew it; this is called once it has moved, before [`Self::compose`], so a name stands on
    /// its body as it is drawn, not a frame behind it.
    pub fn follow_drawn_world(
        &mut self,
        now: impl Fn(ObjectId, crate::draw::Anchor) -> Option<crate::draw::Spot>,
    ) {
        self.list.follow(now);
    }

    /// Turn this frame's draw list into the overlay, uploading what it newly needs. Outside the
    /// frame bracket.
    pub fn compose<S: Shell>(&mut self, cx: &mut Cx<'_, S>) {
        self.ground_ring(cx);
        let art = Arc::clone(&self.ui.art);
        // The Low-Power card is drawn alone, with no swirl under it.
        let portal = std::mem::take(&mut self.portal) && cx.low_power_for().is_none();
        // The previews' bodies move by the time that passed, so they play at one pace at any
        // frame rate.
        let dt = preview_dt(&mut self.preview_clock, cx.now());
        // With the Character window popped out, the paper doll is that window's to show.
        let lent = self
            .ui
            .panes
            .doll()
            .filter(|_| self.ui.windows.doll.is_none() && self.ui.pregame.doll.is_none());
        if let Some((_, rect, at)) = lent {
            self.ui.windows.doll = Some((rect, at));
        }
        let doll = self.doll_preview(cx, dt);
        let (here, there) = match lent {
            Some((id, ..)) => (None, doll.map(|d| (id, d))),
            None => (doll, None),
        };
        let mule = self.mule_preview(cx, dt);
        let spaces: Vec<_> = [self.creation_preview(cx, dt), here, mule]
            .into_iter()
            .flatten()
            .collect();
        self.overlay
            .compose(cx.present_mut(), &art, &self.list, portal, &spaces);
        self.popout_pictures(cx, there);
    }

    /// The ring under the selection, on the game screen: its picture uploaded once, and the
    /// marker asked for each frame (none with nothing selected, off the game screen, with the
    /// interface hidden, or where Selection Highlight leaves the selection unmarked).
    fn ground_ring<S: Shell>(&mut self, cx: &mut Cx<'_, S>) {
        let shown = self.ui.hidden.is_none();
        let target = self.ring_target.filter(|_| self.in_gameplay() && shown);
        if target.is_some() && !self.ring_uploaded {
            self.ring_uploaded = true;
            let (ring, inner) = crate::ring::pictures(&self.ui.art);
            self.ring_inner = inner.is_some();
            let pictures = std::iter::once((crate::ring::RING_TEXTURE, ring))
                .chain(inner.map(|p| (crate::ring::RING_INNER_TEXTURE, p)));
            for (texture, picture) in pictures {
                if let Err(e) = cx.present_mut().overlay_upload(texture, &picture) {
                    self.ring_uploaded = false;
                    self.errors.push(format!("the selection ring: {e}"));
                }
            }
        }
        cx.present_mut()
            .set_waypoint_ring(self.ui.waypoint_ring.filter(|_| shown));
        cx.present_mut()
            .set_waypoint_beacon(self.ui.waypoint_beacon.filter(|_| shown));
        let awake: &[_] = if self.in_gameplay() {
            self.ui.windows.exploration.awake()
        } else {
            &[]
        };
        cx.present_mut().set_awake(awake);
        #[allow(clippy::cast_precision_loss)] // window pixels
        let pointer = (self.tele_pointer.0 as f32, self.tele_pointer.1 as f32);
        cx.present_mut()
            .set_tele_aim(self.aiming_over_world().then_some(pointer));
        cx.present_mut().set_selection_marked(self.selection_marked);
        cx.present_mut().set_ground_markers(&crate::ring::markers(
            target,
            self.ring_time,
            self.ring_inner,
        ));
    }

    /// The character being made, in the creation preview space where the creation screen shows
    /// it: dressed from the creation model as the other interfaces dress it, turning slowly.
    fn creation_preview<S: Shell>(
        &mut self,
        cx: &mut Cx<'_, S>,
        dt: f64,
    ) -> Option<(
        pyreal_client_contract::overlay::PreviewSpace,
        crate::draw::Rect,
        usize,
    )> {
        use pyreal_client_contract::overlay::{PreviewLight, PreviewSpace};
        let id = PreviewSpace::CharGen;
        let Some((rect, creation)) = self
            .ui
            .pregame
            .creation_preview()
            .filter(|_| self.ui.screen == crate::ui::Screen::Creation)
        else {
            if self.creation_built.take().is_some() {
                cx.present_mut().preview_remove_all_objects(id);
            }
            return None;
        };
        let tables = creation.tables();
        let state = &creation.state;
        let setup = state.get_setup_id(&tables.chargen);
        let environment = tables
            .chargen
            .heritage_groups
            .get(&state.heritage_group)
            .map_or(0, |h| h.environment_setup.0);
        let heritage = state.heritage_group;
        // The heritage's standing pose, still.
        let rest = pyreal_ui_logic::chargen::rest_animation_enum(state.heritage_group);
        let heading = creation.turn.heading(crate::ui::creation::HEADING);
        let store = Arc::clone(cx.store());
        let assets = Arc::clone(cx.anim_assets());
        let palettes = &mut self.creation_palettes;
        // Unclothed until the clothes are come to.
        let shown = undressed(state, creation.dressed());
        let (objdesc, _) = pyreal_scene::preview::chargen_objdesc(
            &tables.chargen,
            &shown,
            &tables.clothing,
            setup,
            &mut |pal| palettes.palettes(&store, pal),
        );
        // The model stands before the world rather than in its heritage's room.
        let _ = environment;
        // The sex's own motion table: a change of sex changes the body's motions with it.
        let motions = state
            .sex(&tables.chargen)
            .map_or(pyreal_primitives::DataId(0), |sex| sex.motion_table);
        let built = (setup, objdesc, motions.0);
        let present = cx.present_mut();
        if present.preview_ensure(id, &assets) {
            self.creation_built = None;
        }
        if self.creation_built.as_ref() != Some(&built) {
            // The same body in another look is dressed where it stands.
            let same_body = self
                .creation_built
                .as_ref()
                .is_some_and(|b| (b.0, b.2) == (built.0, built.2));
            if !same_body || !present.preview_redress(id, 0, &built.1) {
                present.preview_remove_all_objects(id);
                let dressed =
                    present.preview_add_object_dressed(id, &store, built.0, Some(&built.1));
                if !matches!(dressed, Ok(Some(_))) {
                    self.errors.push(format!(
                        "the creation model {:08X} did not load",
                        built.0 .0
                    ));
                }
                // The body's own idle, from its sex's motion table; the still standing pose where
                // the table has none.
                let idle = idle_cycle(&*assets, motions);
                present.preview_clear_sequence_anims(id, 0);
                if idle.is_empty() {
                    if let Some(a) = pyreal_client_runtime::assets::enum_did(
                        &*store,
                        pyreal_scene::preview::UIASSET_GROUP,
                        rest,
                    ) {
                        present.preview_set_sequence_animation(id, 0, a, true, 0, 0.0);
                    }
                } else {
                    for (n, anim) in idle.iter().enumerate() {
                        present.preview_set_sequence_animation(
                            id,
                            0,
                            anim.anim_id,
                            n == 0,
                            anim.low_frame,
                            anim.framerate,
                        );
                    }
                }
            }
            self.creation_built = Some(built);
        }
        // The figure at its sex's size, as the character made stands in the world.
        let scale = creation_scale(state.sex(&tables.chargen).map(|s| s.scale));
        present.preview_set_scale(id, 0, scale);
        // While the face is chosen, the camera comes in on the face and shoulders.
        let close = creation.close_up();
        let camera = creation_camera(heritage, close, scale);
        // A lens of its own, framing a whole figure from the camera's distance whatever the
        // world camera's field of view.
        present.preview_set_fov(id, CREATION_FOV);
        present.preview_set_camera_position(id, camera);
        present
            .preview_set_camera_direction_degrees(id, pyreal_primitives::Vec3::new(-5.0, 0.0, 0.0));
        present.preview_set_heading(id, 0, heading);
        present.preview_set_light(
            id,
            PreviewLight::Directional,
            2.0,
            pyreal_primitives::Vec3::new(0.3, 1.9, 0.65),
        );
        present.preview_use_time(id, dt);
        Some((id, rect, 0))
    }

    /// The player in the paper doll's preview space where the Character window shows it, over the
    /// window and under anything drawn after it, wearing what they wear, as the other interfaces
    /// dress their dolls.
    fn doll_preview<S: Shell>(
        &mut self,
        cx: &mut Cx<'_, S>,
        dt: f64,
    ) -> Option<(
        pyreal_client_contract::overlay::PreviewSpace,
        crate::draw::Rect,
        usize,
    )> {
        use pyreal_client_contract::overlay::{PreviewLight, PreviewSpace};
        let id = PreviewSpace::PaperDoll;
        use pyreal_ui_logic::paper_doll as pd;
        let in_world = self.ui.screen == crate::ui::Screen::Game;
        let window = self.ui.windows.doll.take();
        let lobby = self.ui.pregame.doll.take();
        let turn = if in_world {
            self.ui.windows.doll_turn
        } else {
            self.ui.pregame.doll_turn
        };
        // In the world, the player as they stand; on character select, the selected character
        // as they stood when they were last in the world.
        let (placed, look, heritage, scale, motion_table) = if in_world {
            let presence = cx.model().player.and_then(|p| cx.objects().presence(p));
            let look = presence.and_then(|p| {
                Some((
                    p.setup_id?,
                    pyreal_client_runtime::movement::to_anim_objdesc(&p.objdesc),
                ))
            });
            let scale = presence.map_or(1.0, |p| p.scale);
            let heritage = cx.hud().player_desc(cx.model()).map_or(0, |q| {
                q.inq_int(pyreal_client_contract::panels::inventory::HERITAGE_GROUP_PROPERTY)
            });
            (
                window,
                look,
                u32::try_from(heritage).unwrap_or(0),
                scale,
                pyreal_primitives::DataId(0),
            )
        } else if let (Some(placed), Some(l)) = (lobby, self.lobby_look.as_ref()) {
            (
                Some(placed),
                Some((l.setup, l.desc.clone())),
                l.heritage,
                l.scale,
                l.motion_table,
            )
        } else {
            (None, None, 0, 1.0, pyreal_primitives::DataId(0))
        };
        let (Some((rect, at)), Some(look)) = (placed, look) else {
            if self.doll_built.take().is_some() {
                cx.present_mut().preview_remove_all_objects(id);
            }
            return None;
        };
        // The doll as the other interfaces pose it: the heritage's camera and pose, the paper
        // doll's lens and light.
        let race = pd::for_race(heritage);
        // The heritage's camera, centred on the figure and stood further back, so the whole doll
        // stands in the middle of its column with room around it.
        let camera = race.map_or(pd::CAMERA_POSITION, |(c, _)| c);
        let raise = if in_world {
            WINDOW_DOLL_RAISE
        } else {
            DOLL_RAISE
        };
        let camera = (0.0, camera.1 * DOLL_DISTANCE, camera.2 + raise);
        let animation = race.and_then(|(_, a)| a).unwrap_or(pd::ANIMATION_ENUM);
        let store = Arc::clone(cx.store());
        let assets = Arc::clone(cx.anim_assets());
        let present = cx.present_mut();
        if present.preview_ensure(id, &assets) {
            self.doll_built = None;
            present.preview_set_light(
                id,
                PreviewLight::Directional,
                pd::LIGHT_INTENSITY,
                pyreal_primitives::Vec3::new(
                    pd::LIGHT_DIRECTION.0,
                    pd::LIGHT_DIRECTION.1,
                    pd::LIGHT_DIRECTION.2,
                ),
            );
        }
        // The paper doll's own 45-degree lens, whatever the world camera's zoom.
        present.preview_set_fov(id, std::f32::consts::FRAC_PI_4);
        if self.doll_built.as_ref() != Some(&look) {
            present.preview_remove_all_objects(id);
            if !matches!(
                present.preview_add_object_dressed(id, &store, look.0, Some(&look.1)),
                Ok(Some(_))
            ) {
                self.errors
                    .push(format!("the paper doll {:08X} did not load", look.0 .0));
            }
            // On character select the body plays its own idle, from its setup's motion table;
            // the Character window, and a body without one, holds the paper doll's pose.
            let idle = if in_world {
                Vec::new()
            } else {
                // The motion table the character had in the world, else its setup's own.
                let motions = Some(motion_table).filter(|m| m.0 != 0).or_else(|| {
                    pyreal_animation::data::AnimAssets::setup(&*assets, look.0)
                        .and_then(|s| s.default_motion_table)
                });
                motions.map_or_else(Vec::new, |m| idle_cycle(&*assets, m))
            };
            if idle.is_empty() {
                if let Some(a) = pyreal_client_runtime::assets::enum_did(
                    &*store,
                    pyreal_scene::preview::UIASSET_GROUP,
                    animation,
                ) {
                    present.preview_set_sequence_animation(
                        id,
                        0,
                        a,
                        true,
                        pd::LOW_FRAME,
                        pd::FRAMERATE,
                    );
                }
            } else {
                present.preview_clear_sequence_anims(id, 0);
                for (n, anim) in idle.iter().enumerate() {
                    present.preview_set_sequence_animation(
                        id,
                        0,
                        anim.anim_id,
                        n == 0,
                        anim.low_frame,
                        anim.framerate,
                    );
                }
            }
            self.doll_built = Some(look);
        }
        // It faces as the player last turned it.
        present.preview_set_heading(id, 0, turn.heading(pd::HEADING_DEGREES));
        present.preview_set_scale(id, 0, scale);
        present.preview_set_camera_position(
            id,
            pyreal_primitives::Vec3::new(camera.0, camera.1, camera.2),
        );
        present.preview_set_camera_direction(
            id,
            pyreal_primitives::Vec3::new(
                pd::CAMERA_TARGET.0,
                pd::CAMERA_TARGET.1,
                pd::CAMERA_TARGET.2,
            ),
        );
        present.preview_use_time(id, dt);
        Some((id, rect, at))
    }

    /// Keep the mule's look while it stands near on DreamWeave, under the form it wears, so the
    /// Form view can show it when it is away.
    fn remember_mule_look<S: Shell>(
        &mut self,
        cx: &mut Cx<'_, S>,
        state: &crate::ui::game::GameState,
    ) {
        if !state.in_world || state.name.is_empty() {
            return;
        }
        let Some(look) = state
            .mule_near
            .and_then(|id| creature_look(cx.objects().presence(id)?))
        else {
            return;
        };
        let mule = &self.ui.windows.dreamweave.mule;
        // Between two forms, whose body it is isn't known.
        if !mule.look_known() {
            return;
        }
        let key = mule.look_key(&state.address, &state.name);
        if !self.looks.remember(&key, look) {
            self.errors
                .push("the mule's look could not be saved".to_owned());
        }
    }

    /// The mule in the examination preview space where the DreamWeave window's Forms view shows
    /// it: as it stands near the player, else as it last stood in that form.
    fn mule_preview<S: Shell>(
        &mut self,
        cx: &mut Cx<'_, S>,
        dt: f64,
    ) -> Option<(
        pyreal_client_contract::overlay::PreviewSpace,
        crate::draw::Rect,
        usize,
    )> {
        use pyreal_client_contract::overlay::{PreviewLight, PreviewSpace};
        use pyreal_ui_logic::paper_doll as pd;
        let id = PreviewSpace::Examine;
        let placed = self.ui.windows.dreamweave.mule_figure.take();
        let known = self.ui.windows.dreamweave.mule.look_known();
        let look = placed.as_ref().and_then(|(_, _, near, key)| {
            let live = near.and_then(|n| creature_look(cx.objects().presence(n)?));
            match live {
                Some(l) => {
                    if known && !self.looks.remember(key, l.clone()) {
                        self.errors
                            .push("the mule's look could not be saved".to_owned());
                    }
                    Some(l)
                }
                None => self.looks.get(key).cloned(),
            }
        });
        self.ui.windows.dreamweave.mule_figure_shown = look.is_some();
        let (Some((rect, at, ..)), Some(look)) = (placed, look) else {
            if self.mule_built.take().is_some() {
                cx.present_mut().preview_remove_all_objects(id);
            }
            return None;
        };
        let store = Arc::clone(cx.store());
        let assets = Arc::clone(cx.anim_assets());
        let setup = pyreal_animation::data::AnimAssets::setup(&*assets, look.setup);
        let present = cx.present_mut();
        if present.preview_ensure(id, &assets) {
            self.mule_built = None;
            present.preview_set_light(
                id,
                PreviewLight::Directional,
                pd::LIGHT_INTENSITY,
                pyreal_primitives::Vec3::new(
                    pd::LIGHT_DIRECTION.0,
                    pd::LIGHT_DIRECTION.1,
                    pd::LIGHT_DIRECTION.2,
                ),
            );
        }
        present.preview_set_fov(id, pyreal_client_contract::overlay::PreviewReach::FOV);
        if self.mule_built.as_ref() != Some(&look) {
            present.preview_remove_all_objects(id);
            if !matches!(
                present.preview_add_object_dressed(id, &store, look.setup, Some(&look.desc)),
                Ok(Some(_))
            ) {
                self.errors
                    .push(format!("the mule's body {:08X} did not load", look.setup.0));
            }
            // Its own idle, from the motion table it had in the world, else its setup's.
            let motions = Some(look.motion_table)
                .filter(|m| m.0 != 0)
                .or_else(|| setup.as_ref().and_then(|s| s.default_motion_table));
            present.preview_clear_sequence_anims(id, 0);
            let idle = motions.map_or_else(Vec::new, |m| idle_cycle(&*assets, m));
            for (n, anim) in idle.iter().enumerate() {
                present.preview_set_sequence_animation(
                    id,
                    0,
                    anim.anim_id,
                    n == 0,
                    anim.low_frame,
                    anim.framerate,
                );
            }
            // How far it reaches over that idle, at its own size, is what the view is framed
            // from: measured once, so the view holds still while the body sways and turns.
            present.preview_set_scale(id, 0, look.scale);
            self.mule_reach = present.preview_reach(id, 0, &store);
            self.mule_built = Some(look.clone());
        }
        let turn = self.ui.windows.dreamweave.mule_turn;
        present.preview_set_heading(id, 0, turn.heading(MULE_HEADING));
        present.preview_set_scale(id, 0, look.scale);
        // The camera stands level with the body's middle, far enough back for the whole of it
        // however it is turned.
        use pyreal_client_contract::overlay::PreviewReach;
        let reach = self.mule_reach.unwrap_or_else(|| {
            let (centre, radius) = setup.as_ref().map_or((0.9, 1.0), |s| body_sphere(s));
            // Nothing measured it: the round its setup names, as a body that wide all the way up.
            let (low, high) = (centre - radius, centre + radius);
            PreviewReach::of(&[
                (radius * look.scale, low * look.scale),
                (radius * look.scale, high * look.scale),
            ])
        });
        let aspect = if rect.h > 0.0 { rect.w / rect.h } else { 1.0 };
        let (back, up) = reach.camera(PreviewReach::FOV, aspect, PreviewReach::ROOM);
        present.preview_set_camera_position(id, pyreal_primitives::Vec3::new(0.0, -back, up));
        present.preview_set_camera_direction(
            id,
            pyreal_primitives::Vec3::new(
                pd::CAMERA_TARGET.0,
                pd::CAMERA_TARGET.1,
                pd::CAMERA_TARGET.2,
            ),
        );
        present.preview_use_time(id, dt);
        Some((id, rect, at))
    }

    /// Draw the overlay [`Self::compose`] built, inside the frame bracket.
    ///
    /// # Errors
    /// Whatever the device answers.
    pub fn draw<P: pyreal_client_runtime::present::Presentation + ?Sized>(
        &self,
        present: &mut P,
    ) -> Result<(), pyreal_client_runtime::present::PresentError> {
        self.overlay.draw(present)
    }

    /// This frame's overlay.
    #[must_use]
    pub fn overlay_items(&self) -> &[pyreal_client_contract::overlay::OverlayItem] {
        self.overlay.items()
    }

    /// Whether the Enable RynthSuite switch in Options is on; off, the engine runs nothing.
    #[must_use]
    pub fn automations_allowed(&self) -> bool {
        self.ui.options.rynthsuite
    }

    /// The world's policy, for the client's own features it turns off
    /// ([`crate::ui::game::GameState::allows_feature`]).
    pub fn set_world_policy(&mut self, policy: &pyreal_plugin_api::WorldPolicy) {
        if *self.world_policy != *policy {
            self.world_policy = Arc::new(policy.clone());
        }
    }

    /// Where the world's policy came from and when it was read, for the Automation window.
    pub fn set_policy_origin(&mut self, origin: &pyreal_plugin_api::PolicyOrigin) {
        if *self.policy_origin != *origin {
            self.policy_origin = Arc::new(origin.clone());
        }
    }

    /// The selected creature's weakness table row in a sentence, for its tooltip on the target
    /// bar.
    pub fn set_target_weakness(&mut self, row: Option<(u32, &str)>) {
        let row = row.map(|(id, w)| (pyreal_primitives::ObjectId(id), w));
        if self
            .ui
            .hud
            .target_weakness
            .as_ref()
            .map(|(i, w)| (*i, w.as_str()))
            != row
        {
            self.ui.hud.target_weakness = row.map(|(i, w)| (i, w.to_owned()));
        }
    }

    /// The creature chosen on the Journal's Spawns tab, for its weakness table row.
    #[must_use]
    pub fn chosen_monster(&self) -> Option<&str> {
        self.ui.windows.chosen_monster()
    }

    /// The weakness table's row for the creatures named `name`, in a sentence.
    pub fn set_monster_weakness(&mut self, name: &str, words: Option<String>) {
        self.ui.windows.set_monster_weakness(name, words);
    }

    /// How the navigation marks are drawn this frame: the player's settings on the game screen with
    /// the interface shown (as the selection's ring is), and `None` otherwise.
    #[must_use]
    pub fn nav_marks_shown(&self) -> Option<crate::nav_marks::Settings> {
        let s = self.ui.options.nav_marks;
        (self.in_gameplay() && self.ui.hidden.is_none()).then_some(s)
    }

    /// What of the land a character can't cross RynthSuite colours on the ground: none while
    /// RynthSuite is off, its views are off, or the game isn't being played.
    pub fn land_shade_shown(&self) -> Option<pyreal_client_contract::overlay::LandShade> {
        let o = &self.ui.options;
        if !o.rynthsuite || !self.in_gameplay() || self.ui.hidden.is_some() {
            return None;
        }
        o.land_view.shade()
    }

    /// The text over a route's points this frame, each with where it falls on screen.
    pub fn set_nav_labels(&mut self, labels: Vec<(f32, f32, String)>) {
        self.ui.hud.nav_labels = labels;
    }

    /// The Navigation card's route lines this frame. `None` leaves the card to the waypoint.
    pub fn set_nav_card(&mut self, card: Option<crate::nav_marks::NavCard>) {
        self.ui.hud.nav_card = card;
    }

    /// What the run controller says for the automation windows this frame.
    pub fn set_automation(&mut self, view: crate::ui::panels::automation::AutomationView) {
        self.ui.windows.automation.view = view;
    }

    /// What the Lua window asks of the scripts, since the last call.
    pub fn take_lua_requests(&mut self) -> Vec<crate::ui::panels::lua_window::LuaRequest> {
        self.ui.windows.lua.take_requests()
    }

    /// Whether the Lua window is open.
    #[must_use]
    pub fn lua_shown(&self) -> bool {
        let windows = &self.ui.windows;
        windows.is_open(crate::ui::panels::WindowId::Lua)
    }

    /// The script whose console the Lua window shows.
    #[must_use]
    pub fn lua_console_wanted(&self) -> String {
        self.ui.windows.lua.wanted_console().to_owned()
    }

    /// The scripts as the host has them.
    pub fn set_lua(&mut self, view: crate::ui::panels::lua_window::LuaView) {
        self.ui.windows.lua.view = view;
    }

    /// The running scripts' own windows, for the dashboard's tab of them.
    pub fn set_script_windows(
        &mut self,
        windows: Vec<crate::ui::panels::lua_window::ScriptWindow>,
    ) {
        self.ui.windows.lua.windows = windows;
    }

    /// The text of a script the Lua window's editor asked for.
    pub fn lua_loaded(&mut self, name: &str, text: Option<String>) {
        self.ui.windows.lua.loaded(name, text);
    }

    /// Whether a question of the game's or Pyreal's is on the screen.
    #[must_use]
    pub fn asks_player(&self) -> bool {
        self.ui.asks_player
    }

    /// The strips over the scripts' own windows, for the frame about to be drawn.
    pub fn set_script_strips(
        &mut self,
        strips: Vec<crate::ui::panels::lua_window::ScriptStripView>,
    ) {
        self.ui.windows.lua.strips = strips;
    }

    /// The scripts' windows out of the game's, for the frame about to be drawn.
    pub fn set_script_panes(&mut self, panes: Vec<crate::ui::panels::lua_window::ScriptPane>) {
        self.ui.windows.lua.panes = panes;
    }

    /// Whether a script's window can go out of the game's now.
    #[must_use]
    pub fn script_popouts_offered(&self) -> bool {
        self.ui.windows.popouts_offered
    }

    /// What the player did to the scripts' windows out of the game's since the last call.
    pub fn take_script_pane_events(
        &mut self,
    ) -> Vec<(u32, pyreal_client_contract::window::PopoutEvent)> {
        std::mem::take(&mut self.script_pane_events)
    }

    /// Those strips' batches, in the order given, once [`Self::compose`] has run.
    pub fn compose_script_strips<S: Shell>(
        &mut self,
        cx: &mut Cx<'_, S>,
    ) -> Vec<Vec<pyreal_client_contract::overlay::OverlayItem>> {
        let lists = std::mem::take(&mut self.ui.windows.lua.strip_lists);
        let art = Arc::clone(&self.ui.art);
        let size = cx.present().size();
        lists
            .iter()
            .map(|l| {
                self.overlay
                    .compose_popout(cx.present_mut(), &art, l, size, &[])
            })
            .collect()
    }

    /// Opens the Lua window for a script's question.
    pub fn show_lua_question(&mut self) {
        let now = self.ui.time;
        self.ui.windows.show_lua_question(now);
    }

    /// The buyer's Player Shop window as the host has it, at `now` (seconds): it opens when one
    /// first comes and closes when it goes.
    pub fn set_player_shop(
        &mut self,
        view: Option<crate::ui::panels::shop::PlayerShopView>,
        now: f64,
    ) {
        if self.ui.windows.player_shop != view {
            self.ui.windows.set_player_shop(view, now);
        }
    }

    /// What the player asked of the Player Shop window since the last call.
    pub fn take_player_shop_requests(&mut self) -> Vec<crate::ui::panels::shop::PlayerShopRequest> {
        self.ui.windows.take_player_shop_requests()
    }

    /// The Keep and Junk marks of the items carried, by item id, and a count that moves whenever
    /// they change.
    #[must_use]
    pub fn automation_marks(
        &self,
    ) -> (
        u64,
        &std::collections::BTreeMap<u32, crate::ui::panels::marks::Mark>,
    ) {
        let (n, m) = &self.ui.windows.automation_marks;
        (*n, m)
    }

    /// Items automation sent out of the main pack: the Sort Into rules still apply to them.
    pub fn note_automation_moved(&mut self, items: &[u32]) {
        let now = self.ui.time;
        self.ui.windows.sorter.note_moved(items, now);
    }

    /// Items Auto-Loot picked up by a Sell rule: marked Junk where they have no mark.
    pub fn mark_junk(&mut self, items: &[u32]) {
        self.ui.windows.to_junk.extend(items);
    }

    /// Tidy the main pack as its Tidy button does, for Auto-Loot.
    pub fn ask_tidy(&mut self) {
        self.ui.windows.auto_tidy = true;
    }

    /// The player's input since the last call: what keeps automation that needs the player at the
    /// keyboard going, and what holds automation's movement and casting.
    pub fn take_player_input(&mut self) -> PlayerInput {
        std::mem::take(&mut self.player_input)
    }

    /// What the player asked of the run controller since the last call: Pause, Resume, Stop All,
    /// Panic and the features' switches.
    pub fn take_automation_requests(
        &mut self,
    ) -> Vec<crate::ui::panels::automation::AutomationRequest> {
        self.ui.windows.automation.take_requests()
    }

    /// The HUD's placements (`[dx, dy, scale]` by element) and the RynthAi panel's prefs (by
    /// their names in its file) as they are: what a named layout keeps.
    #[must_use]
    pub fn layout_now(
        &self,
    ) -> (
        std::collections::BTreeMap<String, [f32; 3]>,
        std::collections::BTreeMap<String, String>,
    ) {
        let hud = self
            .ui
            .hud
            .layout
            .placements
            .iter()
            .filter(|(_, p)| !p.is_default())
            .map(|(n, p)| (n.clone(), [p.dx, p.dy, p.scale]))
            .collect();
        (hud, self.ui.windows.rynthai.prefs_lines())
    }

    /// Put a named layout in force: the HUD's placements (an element it doesn't name goes back
    /// where it starts) and the RynthAi panel's prefs it names, each kept in its own file.
    pub fn set_layout(
        &mut self,
        hud: &std::collections::BTreeMap<String, [f32; 3]>,
        panel: &std::collections::BTreeMap<String, String>,
    ) {
        let layout = &mut self.ui.hud.layout;
        layout.placements = hud
            .iter()
            .map(|(n, [dx, dy, scale])| {
                let scale = scale.clamp(
                    crate::ui::layout::SCALE_RANGE.0,
                    crate::ui::layout::SCALE_RANGE.1,
                );
                (
                    n.clone(),
                    crate::ui::layout::Placement {
                        dx: *dx,
                        dy: *dy,
                        scale,
                    },
                )
            })
            .collect();
        if let Err(e) = layout.save() {
            tracing::warn!("the HUD layout loaded was not kept: {e}");
        }
        self.ui.windows.rynthai.set_prefs_lines(panel);
    }

    /// The marks an imported profile set, by RynthAi's names, to keep as this computer's settings.
    pub fn set_imported_marks(&mut self, marks: Vec<(&'static str, f64)>) {
        self.ui.windows.rynthai.imported_marks.extend(marks);
    }

    /// Show the While You Were Away report (none says there is no run yet) and open its window.
    pub fn show_away_report(
        &mut self,
        report: Option<crate::ui::panels::away_report::AwayReportView>,
    ) {
        self.ui.windows.automation.show_report(report);
    }

    /// The changes to Auto-Combat's rules and the Test presses since the last call.
    pub fn take_combat_requests(&mut self) -> Vec<crate::ui::panels::automation::CombatRequest> {
        self.ui.windows.automation.take_combat_requests()
    }

    /// Whether the Monsters or Items window is open: each shows the weapons carried.
    #[must_use]
    pub fn automation_combat_shown(&self) -> bool {
        let windows = &self.ui.windows;
        windows.is_open(crate::ui::panels::WindowId::Monsters)
            || windows.is_open(crate::ui::panels::WindowId::Items)
    }

    /// Whether the Items window wants the lists now, while it is open.
    pub fn items_wanted(&mut self) -> bool {
        let windows = &mut self.ui.windows;
        windows.is_open(crate::ui::panels::WindowId::Items) && windows.item_rules.view_wanted()
    }

    /// RynthAi's `/ra pets`: `show`, `hide` or `toggle` the Items window at its Pets section.
    pub fn pets_window(&mut self, how: &str) {
        let now = self.ui.time;
        self.ui.windows.pets_window(how, now);
    }

    /// RynthAi's `/ra tradeshop` opens the Trade Shop window, and `/ra tradeshop hide` closes it.
    pub fn trade_shop_window(&mut self, open: bool) {
        let now = self.ui.time;
        let id = crate::ui::panels::WindowId::TradeShop;
        if open {
            self.ui.windows.open(id, now);
        } else {
            self.ui.windows.close(id);
        }
    }

    /// RynthAi's `/ra gear`: the Active Gear window open or closed.
    pub fn gear_window(&mut self, open: bool) {
        let now = self.ui.time;
        let id = crate::ui::panels::WindowId::ActiveGear;
        if open {
            self.ui.windows.open(id, now);
        } else {
            self.ui.windows.close(id);
        }
    }

    /// `/rsort` opens or closes RynthSort's window; `toggle` false only opens it.
    pub fn rynth_sort_window(&mut self, toggle: bool) {
        let now = self.ui.time;
        let id = crate::ui::panels::WindowId::RynthSort;
        if toggle {
            self.ui.windows.toggle(id, now);
        } else {
            self.ui.windows.open(id, now);
        }
    }

    /// Whether RynthSort's window is open.
    #[must_use]
    pub fn rynth_sort_shown(&self) -> bool {
        self.ui
            .windows
            .is_open(crate::ui::panels::WindowId::RynthSort)
    }

    /// `/ro` with the words after it, and the folder RynthOracle keeps its files in.
    pub fn rynth_oracle(&mut self, words: Vec<String>, suite: Option<&std::path::Path>) {
        let oracle = &mut self.ui.windows.rynth_oracle;
        if let Some(dir) = suite {
            oracle.state.set_folder(dir);
        }
        oracle.commands.extend(words);
    }

    /// `/rv` with the words after it, the folder RynthVision keeps its markers in and where the
    /// character is.
    pub fn rynth_vision(
        &mut self,
        words: Vec<String>,
        suite: Option<&std::path::Path>,
        here: crate::ui::panels::rynth_vision::Here,
    ) {
        let vision = &mut self.ui.windows.vision;
        if let Some(dir) = suite {
            vision.set_folder(dir);
        }
        vision.commands.extend(words);
        vision.here = here;
    }

    /// The floor RynthVision's light puts under the world's ambient light at `place`,
    /// `0xRRGGBB`; 0 for none.
    #[must_use]
    pub fn vision_light(&self, place: crate::rynth_vision::light::Place) -> u32 {
        let o = &self.ui.options;
        if o.rynthsuite {
            o.vision.light.floor(place)
        } else {
            0
        }
    }

    /// The rings the radar draws, metres out.
    #[must_use]
    pub const fn radar_rings(&self) -> &'static [f32] {
        self.radar_rings
    }

    /// RynthVision's settings and the markers near the character, nearest first; `None` while
    /// RynthSuite is off or the game isn't being played.
    #[must_use]
    pub fn vision_shown(
        &self,
    ) -> Option<(
        crate::rynth_vision::Settings,
        Vec<(crate::rynth_vision::markers::Marker, f32)>,
    )> {
        let o = &self.ui.options;
        if !o.rynthsuite || !self.in_gameplay() || self.ui.hidden.is_some() {
            return None;
        }
        Some((o.vision, self.ui.windows.vision.near(&o.vision)))
    }

    /// RynthAi's `/ra ammo show` opens the Settings window at its Combat tab, where Make ammo is.
    pub fn ammo_window(&mut self) {
        let now = self.ui.time;
        let w = &mut self.ui.windows;
        w.rynth_settings.show_tab("Combat");
        w.open(crate::ui::panels::WindowId::RynthSettings, now);
    }

    /// The Items window's lists as the client has them.
    pub fn set_items_view(&mut self, view: crate::ui::panels::item_rules::ItemsView) {
        self.ui.windows.item_rules.set_view(view);
    }

    /// The monsters the Monsters window asks about now, while it is open.
    pub fn monster_facts_wanted(&mut self) -> Option<Vec<String>> {
        let windows = &mut self.ui.windows;
        if !windows.is_open(crate::ui::panels::WindowId::Monsters) {
            return None;
        }
        windows.monster_rules.facts_wanted()
    }

    /// What the client knows of the monsters the Monsters window asked about.
    pub fn set_monster_facts(&mut self, facts: crate::ui::panels::monster_rules::MonsterFacts) {
        self.ui.windows.monster_rules.set_facts(facts);
    }

    /// Whether the Navigation window or the Dungeon Map is open, and so wants the route open in
    /// them.
    #[must_use]
    pub fn navigation_shown(&self) -> bool {
        use crate::ui::panels::WindowId;
        let windows = &self.ui.windows;
        windows.is_open(WindowId::Navigation) || windows.is_open(WindowId::DungeonMap)
    }

    /// Whether the Meta window or the Edit Meta Rule window is open, which read the meta open
    /// for editing.
    #[must_use]
    pub fn meta_shown(&self) -> bool {
        use crate::ui::panels::WindowId;
        let windows = &self.ui.windows;
        windows.is_open(WindowId::Meta) || windows.is_open(WindowId::MetaRule)
    }

    /// Whether the Active Gear window is open, which has the worn items read.
    #[must_use]
    pub fn gear_shown(&self) -> bool {
        let id = crate::ui::panels::WindowId::ActiveGear;
        self.ui.windows.is_open(id)
    }

    /// Whether the Dirty Fighting window is open, which has its line written.
    #[must_use]
    pub fn dirty_fighting_shown(&self) -> bool {
        let id = crate::ui::panels::WindowId::DirtyFighting;
        self.ui.windows.is_open(id)
    }

    /// Whether the Camp window is open, which has its spots looked for and learned.
    #[must_use]
    pub fn camp_shown(&self) -> bool {
        self.ui.windows.is_open(crate::ui::panels::WindowId::Camp)
    }

    /// RynthAi's `/ra camp panel`: the Camp window opened, or closed again.
    pub fn camp_window(&mut self) {
        let now = self.ui.time;
        self.ui
            .windows
            .toggle(crate::ui::panels::WindowId::Camp, now);
    }

    /// The route open in the Navigation window, as the client holds it.
    pub fn set_navigation(&mut self, view: crate::ui::panels::navigation::NavView) {
        self.ui.windows.navigation.set_view(view);
    }

    /// The Loot Editor's requests of the loot profiles' files, and its tests, since the last call.
    pub fn take_loot_editor_requests(
        &mut self,
    ) -> Vec<crate::ui::panels::loot_editor::LootEditRequest> {
        self.ui.windows.loot_editor.take_requests()
    }

    /// What came of a Loot Editor file request.
    pub fn loot_editor_answer(&mut self, a: crate::ui::panels::loot_editor::LootEditAnswer) {
        self.ui.windows.loot_editor.answer(a);
    }

    /// What the Loot Editor's test of the profile as edited found.
    pub fn set_loot_tested(&mut self, t: crate::ui::panels::loot_editor::LootTestView) {
        self.ui.windows.loot_editor.set_tested(t);
    }

    /// Opens the Loot Editor, on profile `profile` when one is named: RynthAi's dashboard's
    /// Loot row opens it here.
    pub fn open_loot_editor(&mut self, profile: Option<&str>) {
        self.ui.windows.open_loot_editor(profile);
    }

    /// Whether the Low-Power switch is ticked for the character.
    #[must_use]
    pub fn automation_low_power_switch(&self) -> bool {
        self.ui.windows.automation.low_power_switch
    }

    /// The plugins this frame, as the host has them: their windows, HUDs, bar and marks.
    pub fn set_plugins(&mut self, frame: crate::ui::plugins::PluginFrame) {
        self.ui.windows.plugins.frame = frame;
    }

    /// The game's panels the plugins hide or move this frame ([`crate::retail_ui`]).
    pub fn set_retail_ui(&mut self, asked: &[crate::retail_ui::Ask]) {
        crate::retail_ui::follow(&mut self.ui, asked);
    }

    /// The item the player carries in hand, picked up from a tile and dragged, or asked for with
    /// [`Self::carry`]; none while a shortcut, a spell, a control, a command or a button is
    /// dragged.
    #[must_use]
    pub fn carried(&self) -> Option<pyreal_primitives::ObjectId> {
        self.carry_asked.or_else(|| {
            self.ui
                .drag
                .as_ref()
                .filter(|d| {
                    d.active
                        && d.from_shortcut.is_none()
                        && d.spell.is_none()
                        && d.stance.is_none()
                        && d.command.is_none()
                        && d.button.is_none()
                })
                .map(|d| d.item)
        })
    }

    /// Put `item` in the player's hand at the next frame, lifted as a drag of its tile is, with
    /// the button held: the release drops it where it lands. An item not among the player's own
    /// (in a pack or worn) is not taken.
    pub fn carry(&mut self, item: pyreal_primitives::ObjectId) {
        self.carry_asked = Some(item);
    }

    /// Put back the shortcuts this computer keeps for the character once the server has sent
    /// theirs, and keep each change after that.
    fn keep_shortcuts<S: Shell>(&mut self, cx: &mut Cx<'_, S>, state: &crate::ui::game::GameState) {
        let hud = &mut self.ui.hud;
        if cx.wants_kept_shortcuts() {
            if state.in_world && !state.name.is_empty() {
                let dir = hud.settings_dir.as_deref();
                let kept = hud.kept_shortcuts.load(dir, &state.address, &state.name);
                cx.restore_shortcuts(kept);
            }
        } else if let Some(now) = cx.kept_shortcuts() {
            hud.kept_shortcuts.follow(now);
        }
    }

    fn carry_now(&mut self, state: &crate::ui::game::GameState, item: pyreal_primitives::ObjectId) {
        let Some(it) = state
            .pack
            .iter()
            .chain(state.equipped.iter())
            .chain(
                state
                    .side_packs
                    .iter()
                    .flat_map(|(pack, items)| std::iter::once(pack).chain(items.iter())),
            )
            .find(|i| i.id == item)
        else {
            return;
        };
        self.ui.drag = Some(crate::ui::Drag {
            item,
            from_shortcut: None,
            icon: it.ac_icon,
            look: Some(it.clone()),
            spell_look: None,
            origin: self.frame_input.mouse,
            active: true,
            on_click: None,
            spell: None,
            from_spell_slot: None,
            component: false,
            stance: None,
            command: None,
            button: None,
        });
        self.frame_input.down[0] = true;
    }

    /// Something outside the interface took the item in hand as the button was let go: it drops
    /// nowhere.
    pub fn carried_taken(&mut self) {
        if self.carried().is_some() {
            self.carry_asked = None;
            self.ui.drag = None;
        }
    }

    /// The game's pages a plugin may open or close (`retail_ui.open`) that Horizon has a window
    /// for, and whether each is open.
    #[must_use]
    pub fn retail_pages(&self) -> Vec<(String, bool)> {
        RETAIL_PAGES
            .iter()
            .map(|(page, id)| ((*page).to_owned(), self.ui.windows.is_open(*id)))
            .collect()
    }

    /// A plugin opens or closes one of the game's pages, as its window's key would; a page
    /// already as asked, or one Horizon has no window for, is left alone.
    pub fn set_retail_page(&mut self, page: &str, open: bool) {
        let Some((_, id)) = RETAIL_PAGES.iter().find(|(p, _)| *p == page) else {
            return;
        };
        if self.ui.windows.is_open(*id) != open {
            self.ui.windows.toggle(*id, self.ui.time);
        }
    }

    /// What the player did on the plugins' windows, HUDs and bar since the last call.
    pub fn take_plugin_inputs(&mut self) -> Vec<pyreal_plugin_ui::Input> {
        self.ui.windows.plugins.take_inputs()
    }

    /// Where each plugin window stands (screen pixels) and the size the player gave it, and the
    /// plugin bar, for the host to remember.
    #[must_use]
    pub fn plugin_places(
        &self,
    ) -> (
        pyreal_plugin_ui::Places,
        pyreal_plugin_ui::Sizes,
        Option<pyreal_plugin_ui::BarPlace>,
    ) {
        (
            self.ui.windows.plugin_places(),
            self.ui.windows.plugins.ui.sizes(),
            self.ui.windows.plugins.bar_place(),
        )
    }

    /// Whether the player reset the layout since the last call: the host forgets the places and
    /// sizes it remembers for the plugin windows.
    pub fn take_plugin_places_forgotten(&mut self) -> bool {
        std::mem::take(&mut self.ui.windows.plugins.places_forgotten)
    }

    /// Where plugin window `(plugin, window)` opens, where the player last left it.
    pub fn plugin_place_hint(&mut self, plugin: &str, window: &str, x: f32, y: f32) {
        self.ui.windows.plugins.ui.place_hint(plugin, window, x, y);
    }

    /// The size plugin window `(plugin, window)` opens at, as the player last left it (layout
    /// units, frame and all).
    pub fn plugin_size_hint(&mut self, plugin: &str, window: &str, width: f32, height: f32) {
        self.ui
            .windows
            .plugins
            .ui
            .size_hint(plugin, window, width, height);
    }
}

/// The chat lines the game screen shows this frame. A line that arrives while the player is
/// entering the world, before the game screen is up (the world's welcome, sent as they enter),
/// waits in `early` for it; one that arrives anywhere else before the game screen is let go.
fn hold_early_chat(
    early: &mut Vec<pyreal_client_contract::chat::interface::ChatMessage>,
    in_game: bool,
    entering: bool,
    mut chat: Vec<pyreal_client_contract::chat::interface::ChatMessage>,
) -> Vec<pyreal_client_contract::chat::interface::ChatMessage> {
    if in_game {
        let mut lines = std::mem::take(early);
        lines.append(&mut chat);
        lines
    } else {
        if entering {
            early.append(&mut chat);
        } else {
            early.clear();
        }
        Vec::new()
    }
}

/// Keep the looks the world described at character select, each under its listed character, as a
/// look seen in the world is kept. False when one could not be saved.
fn served_looks(
    looks: &mut crate::looks::Looks,
    state: &crate::ui::game::GameState,
    served: &[pyreal_client_contract::pregame::ServedLook],
) -> bool {
    use pyreal_animation::parts::{AnimPartChange, ObjDesc, PaletteRange, TextureMapChange};
    let mut saved = true;
    for s in served {
        let Some(c) = state.characters.iter().find(|c| c.id == s.id) else {
            continue;
        };
        let look = crate::looks::Look {
            setup: s.setup,
            desc: ObjDesc {
                part_changes: s
                    .part_changes
                    .iter()
                    .map(|&(part_index, part_id)| AnimPartChange {
                        part_index,
                        part_id,
                    })
                    .collect(),
                texture_changes: s
                    .texture_changes
                    .iter()
                    .map(|&(part_index, old_texture, new_texture)| TextureMapChange {
                        part_index,
                        old_texture,
                        new_texture,
                    })
                    .collect(),
                palette_id: s.palette,
                subpalettes: s
                    .subpalettes
                    .iter()
                    .map(|&(palette_set, offset, length)| PaletteRange {
                        palette_set,
                        offset,
                        length,
                    })
                    .collect(),
            },
            heritage: s.heritage,
            scale: f32::from_bits(s.scale_bits),
            level: s.level,
            motion_table: s.motion_table,
        };
        saved &= looks.remember(&crate::looks::key(&state.address, &c.name), look);
    }
    saved
}

/// What character select shows of the listed characters from their remembered looks: which have
/// one, and their heritages and levels, each read by the world's address and the character's
/// name. A look kept by the world's host alone, as looks once were, is carried over to the
/// address first. It is left under the host too, for another world on that host that has not
/// carried it over yet. False when a look carried over could not be saved.
fn listed_looks(looks: &mut crate::looks::Looks, state: &mut crate::ui::game::GameState) -> bool {
    use crate::looks::key;
    let mut saved = true;
    for c in &state.characters {
        saved &= looks.carry_over(&key(&state.address, &c.name), &key(&state.host, &c.name));
    }
    let listed: Vec<(ObjectId, &crate::looks::Look)> = state
        .characters
        .iter()
        .filter_map(|c| Some((c.id, looks.get(&key(&state.address, &c.name))?)))
        .collect();
    state.known_looks = listed.iter().map(|(id, _)| *id).collect();
    state.heritages = listed.iter().map(|(id, l)| (*id, l.heritage)).collect();
    state.levels = listed
        .iter()
        .filter(|(_, l)| l.level != 0)
        .map(|(id, l)| (*id, l.level))
        .collect();
    saved
}

/// What the world says of the listed characters, over what was remembered of them.
fn served_details(
    state: &mut crate::ui::game::GameState,
    served: &[pyreal_client_contract::pregame::ServedDetails],
) {
    for d in served {
        if !state.characters.iter().any(|c| c.id == d.id) {
            continue;
        }
        state.levels.insert(d.id, d.level);
        state.heritages.insert(d.id, d.heritage);
        state.character_details.insert(d.id, d.clone());
    }
}

/// The animations of a body's idle: `motion_table`'s default stance and that stance's default
/// motion, as a body standing in the world plays them. Empty when there is no such table or
/// cycle.
#[must_use]
pub fn idle_cycle(
    assets: &dyn pyreal_animation::data::AnimAssets,
    motion_table: pyreal_primitives::DataId,
) -> Vec<pyreal_primitives::records::AnimData> {
    let Some(table) = assets.motion_table(motion_table) else {
        return Vec::new();
    };
    let table = pyreal_animation::table::MotionTable::new(table);
    let style = table.default_style();
    table
        .style_default(style)
        .and_then(|motion| table.cycle(style, motion))
        .map(|cycle| cycle.anims.clone())
        .unwrap_or_default()
}

/// The size the creation model stands at from its sex's scale in percent: 1 where the table gives
/// none.
fn creation_scale(percent: Option<u32>) -> f32 {
    #[allow(clippy::cast_precision_loss)] // a percentage
    percent.filter(|p| *p > 0).map_or(1.0, |p| p as f32 / 100.0)
}

/// Where the creation camera stands for `heritage`, on the face while `close`: further back than
/// the shared camera, so the whole figure stands in its frame, and moved out by the figure's
/// `scale`, so a bigger figure is framed as the others are.
fn creation_camera(heritage: u32, close: bool, scale: f32) -> pyreal_primitives::Vec3 {
    let camera = pyreal_presentation::creation::camera(
        heritage,
        close,
        pyreal_presentation::DisplayVariant::Modern,
    );
    let distance = if close {
        CREATION_FACE_DISTANCE
    } else {
        CREATION_DISTANCE
    };
    pyreal_primitives::Vec3::new(
        camera[0] * scale,
        camera[1] * distance * scale,
        camera[2] * scale,
    )
}

/// `state` as the creation model shows it: with its clothes while `dressed`, and with none of the
/// four garments otherwise.
fn undressed(state: &pyreal_chargen::CharGenState, dressed: bool) -> pyreal_chargen::CharGenState {
    let mut shown = state.clone();
    if !dressed {
        shown.headgear_style = -1;
        shown.shirt_style = -1;
        shown.trousers_style = -1;
        shown.footwear_style = -1;
    }
    shown
}

/// A creature's look as it stands in the world; none while its setup is not known.
fn creature_look(p: &pyreal_client_runtime::objects::Presence) -> Option<crate::looks::Look> {
    Some(crate::looks::Look {
        setup: p.setup_id?,
        desc: pyreal_client_runtime::movement::to_anim_objdesc(&p.objdesc),
        heritage: 0,
        scale: p.scale,
        level: 0,
        motion_table: p.mtable_id.unwrap_or(pyreal_primitives::DataId(0)),
    })
}

/// The way the mule's body faces in its preview, in degrees: turned a little from the camera.
const MULE_HEADING: f32 = 205.0;
/// The height of a body's middle and how far it reaches from there, from its setup: its
/// selection sphere, else its sorting sphere, else its height and radius.
fn body_sphere(setup: &pyreal_animation::data::SetupData) -> (f32, f32) {
    [setup.selection_sphere, setup.sorting_sphere]
        .into_iter()
        .find(|s| s.radius > 0.0)
        .map_or_else(
            || {
                let half = (setup.height / 2.0).max(0.5);
                (half, half.max(setup.radius))
            },
            |s| (s.center.z, s.radius),
        )
}

/// The seconds since the previews last moved, read from the runtime's clock `now` and
/// remembered in `clock`: none on the first frame, and at most a quarter of a second, so a stall
/// does not throw a body through its motions.
fn preview_dt(clock: &mut Option<f64>, now: f64) -> f64 {
    let dt = clock.map_or(0.0, |then| (now - then).clamp(0.0, 0.25));
    *clock = Some(now);
    dt
}

/// The keys that turn the spell bar to the previous and the next tab, as the key map names them:
/// each action's first key, or nothing while the map is not known or the action is unbound.
fn spell_tab_keys(keys: Option<&crate::ui::game::KeyBindingsView>) -> (String, String) {
    use pyreal_client_contract::actions::mapped::{COMBAT_NEXT_SPELL_TAB, COMBAT_PREV_SPELL_TAB};
    let first = |action: pyreal_client_contract::actions::ActionId| {
        keys.and_then(|k| k.rows.iter().find(|r| r.action == action.0))
            .and_then(|r| r.keys.first().cloned())
            .unwrap_or_default()
    };
    (first(COMBAT_PREV_SPELL_TAB), first(COMBAT_NEXT_SPELL_TAB))
}

/// The appraisals of the objects the interface watches, read again only when a new reply came,
/// a scroll's spell was learned or forgotten, or the character came to meet a requirement or
/// stopped meeting it.
pub fn watched_appraisals(
    view: &dyn pyreal_client_contract::view::GameView,
    watch: &[ObjectId],
    last: &mut BTreeMap<ObjectId, crate::ui::appraisals::Appraised>,
) -> Vec<crate::ui::appraisals::Appraised> {
    use crate::ui::appraisals::Appraised;
    last.retain(|id, _| watch.contains(id));
    watch
        .iter()
        .filter_map(|&id| {
            let p = view.appraisal(id)?;
            if let Some(a) = last.get_mut(&id).filter(|a| {
                a.delivery == p.delivery
                    && a.counted == crate::ui::appraisals::counted(&p)
                    && a.spell_known == p.spell_known
                    && a.spell_untrained_school == p.spell_untrained_school
                    && a.unmet == pyreal_presentation::equip::unmet(&p)
            }) {
                a.follow(&p);
                return Some(a.clone());
            }
            let a = Appraised::of(id, &p, crate::state::examined(view, id)?);
            last.insert(id, a.clone());
            Some(a)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_client_model::chat::{TalkFocus, TalkFocusNotice};

    #[test]
    fn a_creation_model_stands_at_its_sexs_scale() {
        // The End of Retail Empyrean male and female, and a sex with no scale given.
        assert!((creation_scale(Some(120)) - 1.2).abs() < 1e-6);
        assert!((creation_scale(Some(115)) - 1.15).abs() < 1e-6);
        assert_eq!(creation_scale(Some(100)), 1.0);
        assert_eq!(creation_scale(Some(0)), 1.0);
        assert_eq!(creation_scale(None), 1.0);
    }

    #[test]
    fn a_bigger_creation_model_is_framed_from_further_back_by_its_scale() {
        for close in [false, true] {
            let plain = creation_camera(9, close, 1.0);
            let big = creation_camera(9, close, 1.2);
            for (b, p) in [(big.x, plain.x), (big.y, plain.y), (big.z, plain.z)] {
                assert!(
                    (b - p * 1.2).abs() < 1e-5,
                    "the camera moves out along its line by the scale (close {close})"
                );
            }
            assert!(
                plain.y < 0.0 && plain.z > 0.0,
                "in front of the figure, above its feet"
            );
        }
    }

    #[test]
    fn a_click_on_the_world_counts_and_a_drag_of_the_camera_does_not() {
        let none = [false, false];
        assert!(world_mouse(SELECT_LEFT, false, none).world_click);
        assert!(world_mouse(SELECT_RIGHT, false, none).world_click);
        assert!(
            !world_mouse(SELECT_LEFT, true, none).world_click,
            "the press"
        );
        assert_eq!(
            world_mouse(SELECT_LEFT, false, [true, false]),
            PlayerInput::default(),
            "a left drag"
        );
        assert_eq!(
            world_mouse(SELECT_RIGHT, false, [false, true]),
            PlayerInput::default(),
            "a right drag"
        );
        assert!(world_mouse(10, true, none).deed, "a double-click uses");
        for wheel in [5, 6] {
            assert_eq!(world_mouse(wheel, true, none), PlayerInput::default());
        }
    }

    #[test]
    fn only_deed_keys_are_deeds_and_moving_looking_or_opening_windows_is_not() {
        use pyreal_client_contract::actions::{camera, mapped, movement, pyreal};
        for a in [
            mapped::COMBAT_HIGH_ATTACK,
            mapped::USE,
            pyreal::USE_SPELL_SLOT_13,
        ] {
            assert!(player_deed(a.0), "{a:?}");
        }
        for a in [
            movement::MOVE_FORWARD,
            movement::AUTORUN,
            camera::ROTATE_LEFT,
            camera::ZOOM_IN,
            mapped::TOGGLE_RADAR_PANEL,
            pyreal::LOOK_AT_FRONT,
        ] {
            assert!(!player_deed(a.0), "{a:?}");
        }
    }

    #[test]
    fn the_players_actions_count_and_looking_at_windows_or_tidying_do_not() {
        use pyreal_client_contract::view::{DropTarget, InventoryIntent, ItemRunKind, ItemStep};
        let id = ObjectId(0x5000_0001);
        let run = |kind, step| UiRequest::ItemRun {
            kind,
            steps: vec![step],
        };
        for r in [
            run(ItemRunKind::Deposit, ItemStep::Deposit { item: id }),
            UiRequest::Select(id),
            UiRequest::Use(id),
            UiRequest::CastSpell { spell_id: 2 },
            UiRequest::CombatSetAttackHeight { height: 1 },
            UiRequest::ToggleCombatMode,
            UiRequest::Inventory(InventoryIntent::Wield {
                item: id,
                wear_armor: false,
            }),
            UiRequest::DragDrop {
                item: id,
                target: DropTarget::EquipCanvas,
            },
            UiRequest::GiveTo {
                item: id,
                target: id,
                amount: 1,
            },
        ] {
            assert!(is_deed(&r), "{r:?}");
        }
        for r in [
            run(
                ItemRunKind::TidyChest,
                ItemStep::Arrange {
                    item: id,
                    container: id,
                },
            ),
            UiRequest::Select(ObjectId(0)),
            UiRequest::Appraise(id),
            UiRequest::QueryHealth(id),
            UiRequest::DragDrop {
                item: id,
                target: DropTarget::Container(id),
            },
            UiRequest::ChatLine {
                text: "@age".into(),
                window: 0,
            },
        ] {
            assert!(!is_deed(&r), "{r:?}");
        }
    }

    #[test]
    fn a_scroll_s_watched_details_change_when_its_spell_is_learned_with_no_new_reply() {
        use pyreal_client_contract::view::{AppraisalView, GameView};
        #[derive(Debug)]
        struct View(Option<bool>, Option<u32>);
        impl GameView for View {
            fn name(&self, _: ObjectId) -> Option<&str> {
                Some("Scroll of Revitalize Other I")
            }
            fn appraisal(&self, _: ObjectId) -> Option<AppraisalView> {
                Some(AppraisalView {
                    success: true,
                    delivery: 1,
                    spell_known: self.0,
                    spell_untrained_school: self.1,
                    ..AppraisalView::default()
                })
            }
        }
        let id = ObjectId(2);
        let mut last = BTreeMap::new();
        let notes = |v: &View, last: &mut BTreeMap<_, _>| {
            watched_appraisals(v, &[id], last)[0].detail.notes.clone()
        };
        let unknown = ("You do not know this spell yet.".to_owned(), 0);
        assert_eq!(
            notes(&View(Some(false), None), &mut last),
            std::slice::from_ref(&unknown)
        );
        assert_eq!(
            notes(&View(Some(true), None), &mut last),
            [("You already know this spell.".to_owned(), 2)]
        );
        // Untraining the school at the same reply adds the red line, and training it removes it.
        assert_eq!(
            notes(&View(Some(false), Some(2)), &mut last),
            [
                unknown.clone(),
                ("You are not trained in Life Magic.".to_owned(), 2)
            ]
        );
        assert_eq!(notes(&View(Some(false), None), &mut last), [unknown]);
    }

    /// The server's updates change what is known of an item with no new reply.
    #[test]
    fn an_item_s_watched_details_follow_its_changes_between_replies() {
        use pyreal_client_contract::view::{AppraisalView, GameView};
        #[derive(Debug)]
        struct View(AppraisalView);
        impl GameView for View {
            fn name(&self, _: ObjectId) -> Option<&str> {
                Some("Iron Mace")
            }
            fn appraisal(&self, _: ObjectId) -> Option<AppraisalView> {
                Some(self.0.clone())
            }
        }
        let id = ObjectId(3);
        let mut last = BTreeMap::new();
        let mut v = View(AppraisalView {
            success: true,
            delivery: 1,
            stored_mana: Some(500),
            asked_ago: Some(0.1),
            ..AppraisalView::default()
        });
        let first = watched_appraisals(&v, &[id], &mut last).remove(0);
        assert!(!first.changed);
        v.0.asked_ago = Some(9.0);
        v.0.changed = true;
        v.0.xp_updates = 2;
        let next = watched_appraisals(&v, &[id], &mut last).remove(0);
        assert!(next.changed);
        assert_eq!((next.asked_ago, next.xp_updates), (Some(9.0), 2));
        v.0.stored_mana = Some(100);
        let built = watched_appraisals(&v, &[id], &mut last).remove(0);
        assert_ne!(built.counted, next.counted, "the details are built again");
    }

    #[test]
    fn an_item_s_watched_details_say_it_cannot_be_equipped_until_the_character_meets_it() {
        use pyreal_client_contract::view::{
            AppraisalView, GameView, WieldRequirementView, WielderSkill, WielderView,
        };
        #[derive(Debug)]
        struct View(i32);
        impl GameView for View {
            fn name(&self, _: ObjectId) -> Option<&str> {
                Some("Iron Mace")
            }
            fn appraisal(&self, _: ObjectId) -> Option<AppraisalView> {
                Some(AppraisalView {
                    success: true,
                    delivery: 1,
                    valid_locations: 0x0010_0000,
                    wield_requirements: vec![WieldRequirementView {
                        requirement: 1,
                        difficulty: 200,
                        skill: 44,
                        subject: Some("Heavy Weapons".into()),
                    }],
                    wielder: Some(WielderView {
                        skills: vec![WielderSkill {
                            id: 44,
                            sac: 2,
                            base: self.0,
                            buffed: self.0,
                        }],
                        ..WielderView::default()
                    }),
                    ..AppraisalView::default()
                })
            }
        }
        let id = ObjectId(3);
        let mut last = BTreeMap::new();
        let note = |v: &View, last: &mut BTreeMap<_, _>| {
            watched_appraisals(v, &[id], last)[0]
                .detail
                .notes
                .first()
                .cloned()
        };
        assert_eq!(
            note(&View(150), &mut last),
            Some(("This item cannot be equipped.".into(), 2))
        );
        // The same reply, with the skill raised past the requirement.
        assert_eq!(note(&View(200), &mut last), None);
    }

    #[test]
    fn the_creation_model_wears_nothing_until_dressed_and_what_is_made_keeps_its_clothes() {
        let mut made = pyreal_chargen::CharGenState::default();
        made.headgear_style = 1;
        made.shirt_style = 2;
        made.trousers_style = 3;
        made.footwear_style = 0;
        let bare = undressed(&made, false);
        assert_eq!(
            [
                bare.headgear_style,
                bare.shirt_style,
                bare.trousers_style,
                bare.footwear_style
            ],
            [-1; 4]
        );
        let worn = undressed(&made, true);
        assert_eq!(
            [
                worn.headgear_style,
                worn.shirt_style,
                worn.trousers_style,
                worn.footwear_style
            ],
            [1, 2, 3, 0]
        );
        assert_eq!(made.shirt_style, 2, "the choice itself is kept");
    }

    #[test]
    fn a_preview_moves_by_the_time_that_passed_whatever_the_frame_rate() {
        let moved = |fps: u32| {
            let mut clock = None;
            (0..=fps)
                .map(|n| preview_dt(&mut clock, 10.0 + f64::from(n) / f64::from(fps)))
                .sum::<f64>()
        };
        assert!((moved(60) - 1.0).abs() < 1e-9);
        assert!(
            (moved(240) - 1.0).abs() < 1e-9,
            "four times the frames, the same second"
        );
    }

    fn line(body: &str) -> pyreal_client_contract::chat::interface::ChatMessage {
        pyreal_client_contract::chat::interface::ChatMessage {
            body: body.into(),
            ..Default::default()
        }
    }

    #[test]
    fn the_spell_bar_names_the_keys_of_its_tab_actions() {
        use crate::ui::game::{KeyBindingsView, KeyRow};
        let row = |action: u32, key: &str| KeyRow {
            map: 0,
            action,
            group: 0,
            caption: String::new(),
            keys: vec![key.into()],
            changed: false,
        };
        let view = KeyBindingsView {
            rows: vec![row(0x1000_0064, "Page Up"), row(0x1000_0063, "Insert")],
            capture: None,
            refused: None,
        };
        assert_eq!(
            spell_tab_keys(Some(&view)),
            ("Insert".to_owned(), "Page Up".to_owned())
        );
        assert_eq!(spell_tab_keys(None), (String::new(), String::new()));
    }

    #[test]
    fn the_welcome_sent_while_entering_the_world_is_shown_when_the_game_screen_comes_up() {
        let mut early = Vec::new();
        assert!(
            hold_early_chat(&mut early, false, true, vec![line("Welcome to Dereth")]).is_empty()
        );
        let shown = hold_early_chat(&mut early, true, true, vec![line("You have entered")]);
        let bodies: Vec<&str> = shown.iter().map(|m| m.body.as_str()).collect();
        assert_eq!(bodies, ["Welcome to Dereth", "You have entered"]);
        // A line from before entering, at character select, is not kept for the next session.
        assert!(hold_early_chat(&mut early, false, false, vec![line("stale")]).is_empty());
        assert!(hold_early_chat(&mut early, true, true, Vec::new()).is_empty());
    }

    /// A look of heritage `heritage` last seen at `level`.
    fn look(heritage: u32, level: u32) -> crate::looks::Look {
        crate::looks::Look {
            setup: pyreal_primitives::DataId(0x0200_0001),
            desc: pyreal_animation::parts::ObjDesc::default(),
            heritage,
            scale: 1.0,
            level,
            motion_table: pyreal_primitives::DataId(0x0900_0001),
        }
    }

    const CORA: ObjectId = ObjectId(0x5000_0001);

    /// Character select on the world at `host`, given port `port`, listing Cora.
    fn listing(host: &str, port: u32) -> crate::ui::game::GameState {
        crate::ui::game::GameState {
            host: host.to_owned(),
            address: crate::state::world_address(host, port),
            characters: vec![crate::ui::game::CharacterEntry {
                id: CORA,
                name: "Cora".into(),
                delete_seconds: 0,
            }],
            ..Default::default()
        }
    }

    /// The looks file in a fresh folder of its own.
    fn looks_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pyreal-horizon-listed-looks-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(crate::looks::FILE_NAME)
    }

    #[test]
    fn two_worlds_on_one_host_keep_their_own_looks_for_characters_of_one_name() {
        use crate::looks::{key, Looks};
        let file = looks_file("worlds");
        let mut looks = Looks::load(Some(file.clone()));
        let (mut one, mut two) = (
            listing("retail.dereth.network", 19000),
            listing("retail.dereth.network", 29000),
        );
        assert!(looks.remember(&key(&one.address, "Cora"), look(1, 30)));
        assert!(listed_looks(&mut looks, &mut one));
        assert!(listed_looks(&mut looks, &mut two));
        assert_eq!(one.known_looks, [CORA]);
        assert_eq!(one.levels.get(&CORA), Some(&30));
        assert!(
            two.known_looks.is_empty(),
            "the other world's Cora is unseen"
        );
        assert!(two.heritages.is_empty() && two.levels.is_empty());
        // Each world's Cora keeps her own look, and saving one leaves the other's.
        assert!(looks.remember(&key(&two.address, "Cora"), look(3, 80)));
        let mut looks = Looks::load(Some(file.clone()));
        assert!(listed_looks(&mut looks, &mut one));
        assert!(listed_looks(&mut looks, &mut two));
        assert_eq!(
            (one.heritages.get(&CORA), one.levels.get(&CORA)),
            (Some(&1), Some(&30))
        );
        assert_eq!(
            (two.heritages.get(&CORA), two.levels.get(&CORA)),
            (Some(&3), Some(&80))
        );
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn a_look_the_world_describes_shows_a_character_never_seen_and_is_kept() {
        use crate::looks::{key, Looks};
        use pyreal_client_contract::pregame::ServedLook;
        use pyreal_primitives::DataId;
        let file = looks_file("served");
        let mut looks = Looks::load(Some(file.clone()));
        let mut one = listing("127.0.0.1", 9000);
        assert!(listed_looks(&mut looks, &mut one));
        assert!(one.known_looks.is_empty(), "never seen in the world");
        let served = [
            ServedLook {
                id: CORA,
                setup: DataId(0x0200_0001),
                motion_table: DataId(0x0900_0001),
                heritage: 2,
                level: 47,
                scale_bits: 1.0f32.to_bits(),
                palette: DataId(0x0400_007E),
                subpalettes: vec![(DataId(0x0400_1234), 3, 2)],
                texture_changes: vec![(16, DataId(0x0500_0001), DataId(0x0500_0002))],
                part_changes: vec![(16, DataId(0x0100_0003))],
            },
            // A character not in this list is left alone.
            ServedLook {
                id: ObjectId(0x5000_0009),
                ..ServedLook::default()
            },
        ];
        assert!(served_looks(&mut looks, &one, &served));
        assert!(listed_looks(&mut looks, &mut one));
        assert_eq!(one.known_looks, [CORA]);
        assert_eq!(
            (one.heritages.get(&CORA), one.levels.get(&CORA)),
            (Some(&2), Some(&47))
        );
        let kept = Looks::load(Some(file.clone()));
        let cora = kept.get(&key(&one.address, "Cora")).unwrap();
        assert_eq!(cora.desc.part_changes[0].part_id, DataId(0x0100_0003));
        assert_eq!(
            cora.desc.texture_changes[0].new_texture,
            DataId(0x0500_0002)
        );
        assert_eq!(cora.desc.subpalettes[0].palette_set, DataId(0x0400_1234));
        assert_eq!(cora.desc.palette_id, DataId(0x0400_007E));
        assert_eq!(kept.get(&key(&one.address, "")), None);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn a_world_s_word_on_a_listed_character_goes_over_the_remembered_one() {
        use pyreal_client_contract::pregame::ServedDetails;
        let mut one = listing("127.0.0.1", 9000);
        one.levels.insert(CORA, 30);
        let cora = ServedDetails {
            id: CORA,
            heritage: 2,
            level: 47,
            ..ServedDetails::default()
        };
        let other = ServedDetails {
            id: ObjectId(0x5000_0009),
            ..cora.clone()
        };
        super::served_details(&mut one, &[cora.clone(), other]);
        assert_eq!(one.levels, [(CORA, 47)].into());
        assert_eq!(one.heritages, [(CORA, 2)].into());
        assert_eq!(one.character_details, [(CORA, cora)].into());
    }

    #[test]
    fn a_look_kept_by_the_host_alone_is_carried_over_to_each_world_and_left_in_place() {
        use crate::looks::{encode, key, Looks};
        let file = looks_file("carried");
        let earlier = key("retail.dereth.network", "Cora");
        std::fs::write(&file, format!("{earlier}\t{}\n", encode(&look(2, 55)))).unwrap();
        let mut looks = Looks::load(Some(file.clone()));
        let mut one = listing("retail.dereth.network", 19000);
        assert!(listed_looks(&mut looks, &mut one));
        assert_eq!(one.known_looks, [CORA]);
        assert_eq!(
            (one.heritages.get(&CORA), one.levels.get(&CORA)),
            (Some(&2), Some(&55))
        );
        let kept = Looks::load(Some(file.clone()));
        assert_eq!(
            kept.get(&key("retail.dereth.network:19000", "Cora")),
            Some(&look(2, 55)),
            "kept by the world's address"
        );
        assert_eq!(
            kept.get(&earlier),
            Some(&look(2, 55)),
            "and left under the host"
        );
        // The other world on the host carries it over too; a world that has its own keeps it.
        let mut looks = kept;
        assert!(looks.remember(&key("retail.dereth.network:19000", "Cora"), look(2, 60)));
        let mut two = listing("retail.dereth.network", 29000);
        assert!(listed_looks(&mut looks, &mut one));
        assert!(listed_looks(&mut looks, &mut two));
        assert_eq!(one.levels.get(&CORA), Some(&60));
        assert_eq!(two.levels.get(&CORA), Some(&55));
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn the_destination_switched_off_under_the_player_falls_back_and_another_does_not() {
        let mut front =
            HorizonFrontEnd::new(Arc::new(Art::empty()), HorizonOptions::default(), None);
        let off = |focus| TalkFocusNotice {
            focus,
            enabled: false,
            is_olthoi: false,
        };
        assert!(!front.talk_focus_notice(TalkFocus::All, off(TalkFocus::Patron)));
        assert!(front.talk_focus_notice(TalkFocus::Monarch, off(TalkFocus::Monarch)));
        assert!(
            !front.talk_focus_notice(TalkFocus::Monarch, off(TalkFocus::Monarch)),
            "a destination already off is no edge"
        );
    }

    #[test]
    fn a_zoom_is_kept_at_once_and_saved_when_the_player_has_stopped_zooming() {
        let dir = std::env::temp_dir().join(format!("pyreal-kept-zoom-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(crate::options::FILE_NAME);
        HorizonOptions::default().save(&path).unwrap();
        let mut front = HorizonFrontEnd::new(
            Arc::new(Art::empty()),
            HorizonOptions::default(),
            Some(path.clone()),
        );
        let saved = || HorizonOptions::load(&path).orbit.distance;
        front.keep_zoom(Some(4.5), LocalTime(10.0));
        front.keep_zoom(Some(5.5), LocalTime(10.8));
        assert!((front.ui.options.orbit.distance - 5.5).abs() < 1e-6);
        front.keep_zoom(None, LocalTime(11.5));
        assert!((saved() - 3.5).abs() < 1e-6, "still zooming a moment ago");
        front.keep_zoom(None, LocalTime(11.9));
        assert!((saved() - 5.5).abs() < 1e-6);
        assert!(front.errors.is_empty(), "{:?}", front.errors);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn how_quickly_the_camera_comes_round_set_on_the_controls_page_is_taken_within_its_range() {
        use pyreal_client_runtime::orbit::{limits, RECENTRE};
        let mut front =
            HorizonFrontEnd::new(Arc::new(Art::empty()), HorizonOptions::default(), None);
        let recentre = |front: &HorizonFrontEnd| front.ui.options.orbit.recentre;
        assert!((recentre(&front) - RECENTRE).abs() < 1e-6);
        for (value, taken) in [("0.5", 0.5), ("0", 0.0), ("7", limits::RECENTRE.1)] {
            front.apply_settings(&[("camera-recentre".to_owned(), value.to_owned())]);
            assert!(
                (recentre(&front) - taken).abs() < 1e-6,
                "{value}: {}",
                recentre(&front)
            );
        }
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn a_creation_model_idles_in_its_motion_table_s_standing_cycle() {
        let store =
            std::sync::Arc::new(pyreal_dat::testing::open_store().expect("the retail dats"));
        let assets = pyreal_world_data::anim_assets::DatAnimAssets::new(store);
        // The human motion table's standing cycle, and nothing for a table that is not there.
        let idle = super::idle_cycle(&assets, pyreal_primitives::DataId(0x0900_0001));
        assert!(!idle.is_empty());
        assert!(idle.iter().all(|a| a.anim_id.0 != 0 && a.framerate > 0.0));
        assert!(super::idle_cycle(&assets, pyreal_primitives::DataId(0)).is_empty());
    }
}
